//! Sequential, read-only libarchive access. Only regular files and directories enter the
//! virtual tree; libarchive never writes paths or creates links on the filesystem.
use super::reader::Member;
use libloading::Library;
#[cfg(target_os = "linux")]
mod locale;
#[cfg(target_os = "linux")]
pub(super) use locale::with_utf8;
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    io::{self, Write},
    path::{Path, PathBuf},
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};

#[cfg(not(target_os = "linux"))]
pub(super) fn with_utf8<T>(operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    operation()
}

// The system archive DLL uses stdcall on 32-bit Windows.
#[cfg(windows)]
pub(super) type EntryMode = u16;
#[cfg(not(windows))]
pub(super) type EntryMode = u32;

type Handle = *mut c_void;
struct Api {
    _library: Library,
    new: unsafe extern "system" fn() -> Handle,
    free: unsafe extern "system" fn(Handle) -> c_int,
    encrypted: unsafe extern "system" fn(Handle) -> c_int,
    set_name: unsafe extern "system" fn(Handle, *const c_char) -> c_int,
    utf8: unsafe extern "system" fn(Handle) -> *const c_char,
    zip: unsafe extern "system" fn(Handle) -> c_int,
    seven_zip: unsafe extern "system" fn(Handle) -> c_int,
    rar: unsafe extern "system" fn(Handle) -> c_int,
    rar5: unsafe extern "system" fn(Handle) -> c_int,
    tar: unsafe extern "system" fn(Handle) -> c_int,
    gzip: unsafe extern "system" fn(Handle) -> c_int,
    #[cfg(windows)]
    open: unsafe extern "system" fn(Handle, *const u16, usize) -> c_int,
    #[cfg(not(windows))]
    open: unsafe extern "system" fn(Handle, *const c_char, usize) -> c_int,
    next: unsafe extern "system" fn(Handle, *mut Handle) -> c_int,
    data: unsafe extern "system" fn(Handle, *mut c_void, usize) -> isize,
    error: unsafe extern "system" fn(Handle) -> *const c_char,
    #[cfg(windows)]
    name: unsafe extern "system" fn(Handle) -> *const u16,
    #[cfg(not(windows))]
    name: unsafe extern "system" fn(Handle) -> *const c_char,
    kind: unsafe extern "system" fn(Handle) -> EntryMode,
    hardlink: unsafe extern "system" fn(Handle) -> *const c_void,
    size: unsafe extern "system" fn(Handle) -> i64,
    mtime: unsafe extern "system" fn(Handle) -> i64,
}

pub(super) fn system_library() -> Result<Library, libloading::Error> {
    // Load only from System32 on Windows, never from the archive's directory.
    unsafe {
        #[cfg(windows)]
        let lib: Library =
            libloading::os::windows::Library::load_with_flags("archiveint.dll", 0x800)?.into();
        #[cfg(target_os = "macos")]
        let lib = Library::new("/usr/lib/libarchive.2.dylib")?;
        #[cfg(all(unix, not(target_os = "macos")))]
        let lib = Library::new("libarchive.so.13")?;
        Ok(lib)
    }
}

impl Api {
    fn load() -> Result<Self, libloading::Error> {
        let lib = system_library()?;
        unsafe {
            Ok(Self {
                new: *lib.get(b"archive_read_new")?,
                free: *lib.get(b"archive_read_free")?,
                encrypted: *lib.get(b"archive_entry_is_encrypted")?,
                set_name: *lib.get(b"archive_entry_update_pathname_utf8")?,
                utf8: *lib.get(b"archive_entry_pathname_utf8")?,
                zip: *lib.get(b"archive_read_support_format_zip")?,
                seven_zip: *lib.get(b"archive_read_support_format_7zip")?,
                rar: *lib.get(b"archive_read_support_format_rar")?,
                rar5: *lib.get(b"archive_read_support_format_rar5")?,
                tar: *lib.get(b"archive_read_support_format_tar")?,
                gzip: *lib.get(b"archive_read_support_filter_gzip")?,
                #[cfg(windows)]
                open: *lib.get(b"archive_read_open_filename_w")?,
                #[cfg(not(windows))]
                open: *lib.get(b"archive_read_open_filename")?,
                next: *lib.get(b"archive_read_next_header")?,
                data: *lib.get(b"archive_read_data")?,
                error: *lib.get(b"archive_error_string")?,
                #[cfg(windows)]
                name: *lib.get(b"archive_entry_pathname_w")?,
                #[cfg(not(windows))]
                name: *lib.get(b"archive_entry_pathname_utf8")?,
                kind: *lib.get(b"archive_entry_filetype")?,
                hardlink: *lib.get(b"archive_entry_hardlink_w")?,
                size: *lib.get(b"archive_entry_size")?,
                mtime: *lib.get(b"archive_entry_mtime")?,
                _library: lib,
            })
        }
    }
}

struct Stream {
    api: &'static Api,
    handle: Handle,
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            (self.api.free)(self.handle);
        }
    }
}

impl Stream {
    fn open(path: &Path) -> io::Result<Self> {
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let api = API
            .get_or_init(|| {
                Api::load().map_err(|e| format!("Cannot load the system archive reader: {e}"))
            })
            .as_ref()
            .map_err(|message| io::Error::other(message.clone()))?;
        #[cfg(windows)]
        let name = {
            use std::os::windows::ffi::OsStrExt;
            path.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        #[cfg(not(windows))]
        let name = {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::CString::new(path.as_os_str().as_bytes())?
        };
        unsafe {
            let handle = (api.new)();
            if handle.is_null() {
                return Err(io::ErrorKind::OutOfMemory.into());
            }
            let stream = Self { api, handle };
            let ext = path.extension().unwrap_or_default();
            let ok = if ext.eq_ignore_ascii_case("zip") { (api.zip)(handle) == 0 } else if ext.eq_ignore_ascii_case("7z") {
                (api.seven_zip)(handle) == 0
            } else if ext.eq_ignore_ascii_case("rar") {
                (api.rar)(handle) == 0 && (api.rar5)(handle) == 0
            } else {
                (api.gzip)(handle) == 0 && (api.tar)(handle) == 0
            };
            if !ok {
                return Err(stream.error());
            }

            if (api.open)(handle, name.as_ptr(), 65536) != 0 {
                return Err(stream.error());
            }
            Ok(stream)
        }
    }

    fn error(&self) -> io::Error {
        let message = unsafe {
            (self.api.error)(self.handle)
                .as_ref()
                .map(|p| CStr::from_ptr(p).to_string_lossy().into_owned())
        };
        io::Error::other(message.unwrap_or_else(|| "Archive read failed".into()))
    }

    fn next(&mut self, mut check: impl FnMut() -> io::Result<()>) -> io::Result<Option<Member>> {
        loop {
            check()?;
            unsafe {
                let mut entry = ptr::null_mut();
                match (self.api.next)(self.handle, &mut entry) {
                    1 => return Ok(None), // ARCHIVE_EOF
                    0 => (),
                    _ => return Err(self.error()),
                }
                let kind = (self.api.kind)(entry);
                if !matches!(kind, 0o100000 | 0o040000) || !(self.api.hardlink)(entry).is_null() {
                    continue;
                }
                let ptr = (self.api.name)(entry);
                if ptr.is_null() {
                    continue;
                }
                #[cfg(windows)]
                let name = {
                    let mut n = 0;
                    while *ptr.add(n) != 0 {
                        n += 1;
                    }
                    let Ok(s) = String::from_utf16(std::slice::from_raw_parts(ptr, n)) else {
                        continue;
                    };
                    s
                };
                #[cfg(not(windows))]
                let name = {
                    let Ok(s) = CStr::from_ptr(ptr).to_str() else {
                        continue;
                    };
                    s.to_owned()
                };
                let seconds = (self.api.mtime)(entry);
                let time = if seconds >= 0 {
                    UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))
                } else {
                    UNIX_EPOCH.checked_sub(Duration::from_secs(seconds.unsigned_abs()))
                };
                return Ok(Some(Member {
                    name,
                    dir: kind == 0o040000,
                    size: (self.api.size)(entry).max(0) as u64,
                    time,
                }));
            }
        }
    }
}

pub(super) fn copy_entries(path: &Path, writer: &mut super::writer::NativeWriter,
    mut retain: impl FnMut(&str, bool) -> io::Result<bool>, check: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    transform_entries(path, writer, |name, dir| Ok(if retain(name, dir)? { Change::Keep } else { Change::Skip }), check)
}

pub(super) enum Change { Keep, Skip, Rename(String) }

pub(super) fn transform_entries(path: &Path, writer: &mut super::writer::NativeWriter,
    transform: impl FnMut(&str, bool) -> io::Result<Change>, check: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    with_utf8(|| transform_stream(path, writer, transform, check))
}

fn transform_stream(path: &Path, writer: &mut super::writer::NativeWriter,
    mut transform: impl FnMut(&str, bool) -> io::Result<Change>, mut check: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let stream = Stream::open(path)?;
    let mut buffer = [0u8; 65536];
    let api = stream.api;
    loop {
        check()?;
        unsafe {
            let mut entry = ptr::null_mut();
            match (api.next)(stream.handle, &mut entry) {
                1 => return Ok(()),
                0 => (),
                _ => return Err(stream.error()),
            }
            if (api.encrypted)(entry) != 0 { return Err(io::Error::other("Cannot update encrypted archives")); }
            let name = (api.utf8)(entry);
            if name.is_null() { return Err(io::Error::other("Unreadable archive member name")); }
            let name = CStr::from_ptr(name).to_str().map_err(io::Error::other)?;
            match transform(name, (api.kind)(entry) == 0o040000)? {
                Change::Keep => (),
                Change::Skip => continue,
                Change::Rename(path) => {
                    let path = std::ffi::CString::new(path)?;
                    if (api.set_name)(entry, path.as_ptr()) == 0 { return Err(io::Error::other("Cannot encode archive member name")); }
                }
            }
            writer.copy_header(entry)?;
            loop {
                check()?;
                let count = (api.data)(stream.handle, buffer.as_mut_ptr().cast(), buffer.len());
                if count < 0 { return Err(stream.error()); }
                if count == 0 { break; }
                writer.copy_data(&buffer[..count as usize])?;
            }
        }
    }
}

pub(super) struct Reader {
    path: PathBuf,
    stream: Option<Stream>,
    next_index: usize,
}

impl Reader {
    pub fn index(path: &Path, cancel: &AtomicBool) -> io::Result<(Self, Vec<Member>)> {
        let mut stream = Stream::open(path)?;
        let mut members = Vec::new();
        while let Some(member) = stream.next(|| {
            if cancel.load(Ordering::Relaxed) {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                Ok(())
            }
        })? {
            members.push(member);
        }
        Ok((
            Self {
                path: path.to_owned(),
                stream: None,
                next_index: 0,
            },
            members,
        ))
    }

    pub fn extract(
        &mut self,
        index: usize,
        expected: &Member,
        out: &mut impl Write,
        mut progress: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.stream.is_none() || index < self.next_index {
            self.stream = Some(Stream::open(&self.path)?);
            self.next_index = 0;
        }
        let stream = self.stream.as_mut().unwrap();
        while self.next_index <= index {
            let item = stream
                .next(|| progress(0))?
                .ok_or(io::ErrorKind::UnexpectedEof)?;
            self.next_index += 1;
            if self.next_index == index + 1 && &item != expected {
                return Err(io::Error::other("Archive changed during extraction"));
            }
        }
        let mut buffer = [0u8; 65536];
        let mut total = 0u64;
        loop {
            let count = unsafe {
                (stream.api.data)(stream.handle, buffer.as_mut_ptr().cast(), buffer.len())
            };
            if count < 0 {
                return Err(stream.error());
            }
            if count == 0 {
                break;
            }
            total += count as u64;
            if total > expected.size {
                return Err(io::Error::other("Invalid archive member size"));
            }
            out.write_all(&buffer[..count as usize])?;
            progress(count as u64)?;
        }
        if total != expected.size {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }
}
