use super::native::{system_library, with_utf8, EntryMode};
use crate::zip::ZipWriter;
use libloading::Library;
use monkey_commander_domain::ops::{ArchiveEncryption, ArchiveFormat};
use super::encrypted::EncryptedWriter;
use std::{
    ffi::{CStr, c_char, c_int, c_long, c_void},
    fs::File,
    io::{self, Read, Write},
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

// The system archive DLL uses stdcall on 32-bit Windows.
type Handle = *mut c_void;
type Configure = unsafe extern "system" fn(Handle) -> c_int;
type WriteCallback = unsafe extern "system" fn(Handle, Handle, *const c_void, usize) -> isize;

struct Api {
    _lib: Library,
    new: unsafe extern "system" fn() -> Handle,
    free: Configure,
    close: Configure,
    seven_zip: Configure,
    zip: Configure,
    options: unsafe extern "system" fn(Handle, *const c_char) -> c_int,
    tar: Configure,
    gzip: Configure,
    open: unsafe extern "system" fn(
        Handle,
        Handle,
        Option<ConfigureCallback>,
        WriteCallback,
        Option<ConfigureCallback>,
    ) -> c_int,
    entry_new: unsafe extern "system" fn() -> Handle,
    entry_free: unsafe extern "system" fn(Handle),
    #[cfg(windows)]
    entry_path: unsafe extern "system" fn(Handle, *const u16),
    #[cfg(not(windows))]
    entry_path: unsafe extern "system" fn(Handle, *const c_char),
    entry_type: unsafe extern "system" fn(Handle, EntryMode),
    #[cfg(windows)]
    entry_perm: unsafe extern "system" fn(Handle, u16),
    #[cfg(not(windows))]
    entry_perm: unsafe extern "system" fn(Handle, u32),
    size: unsafe extern "system" fn(Handle, i64),
    time: unsafe extern "system" fn(Handle, i64, c_long),
    header: unsafe extern "system" fn(Handle, Handle) -> c_int,
    data: unsafe extern "system" fn(Handle, *const c_void, usize) -> isize,
    error: unsafe extern "system" fn(Handle) -> *const c_char,
}

type ConfigureCallback = unsafe extern "system" fn(Handle, Handle) -> c_int;

impl Api {
    fn load() -> Result<Self, libloading::Error> {
        let lib = system_library()?;
        unsafe {
            Ok(Self {
                new: *lib.get(b"archive_write_new")?,
                free: *lib.get(b"archive_write_free")?,
                close: *lib.get(b"archive_write_close")?,
                seven_zip: *lib.get(b"archive_write_set_format_7zip")?,
                options: *lib.get(b"archive_write_set_options")?,
                zip: *lib.get(b"archive_write_set_format_zip")?,
                tar: *lib.get(b"archive_write_set_format_pax_restricted")?,
                gzip: *lib.get(b"archive_write_add_filter_gzip")?,
                open: *lib.get(b"archive_write_open")?,
                entry_new: *lib.get(b"archive_entry_new")?,
                entry_free: *lib.get(b"archive_entry_free")?,
                #[cfg(windows)]
                entry_path: *lib.get(b"archive_entry_copy_pathname_w")?,
                #[cfg(not(windows))]
                entry_path: *lib.get(b"archive_entry_set_pathname_utf8")?,
                entry_type: *lib.get(b"archive_entry_set_filetype")?,
                entry_perm: *lib.get(b"archive_entry_set_perm")?,
                size: *lib.get(b"archive_entry_set_size")?,
                time: *lib.get(b"archive_entry_set_mtime")?,
                header: *lib.get(b"archive_write_header")?,
                data: *lib.get(b"archive_write_data")?,
                error: *lib.get(b"archive_error_string")?,
                _lib: lib,
            })
        }
    }
}

// libarchive retains this pointer until the writer is freed. The box keeps the
// file and any underlying I/O error at a stable address during callbacks.
struct Output {
    file: File,
    error: Option<io::Error>,
}
unsafe extern "system" fn write_block(
    _: Handle,
    opaque: Handle,
    bytes: *const c_void,
    len: usize,
) -> isize {
    if len == 0 {
        return 0;
    }
    let output = unsafe { &mut *opaque.cast::<Output>() };
    match output
        .file
        .write_all(unsafe { std::slice::from_raw_parts(bytes.cast(), len) })
    {
        Ok(()) => len as isize,
        Err(e) => {
            output.error = Some(e);
            -1
        }
    }
}

pub(crate) struct NativeWriter {
    api: &'static Api,
    handle: Handle,
    output: Box<Output>,
}

impl Drop for NativeWriter {
    fn drop(&mut self) {
        unsafe {
            (self.api.free)(self.handle);
        }
    }
}

impl NativeWriter {
    pub(super) fn new(file: File, format: ArchiveFormat) -> io::Result<Self> {
        with_utf8(|| Self::open(file, format))
    }

    fn open(file: File, format: ArchiveFormat) -> io::Result<Self> {
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let api = API
            .get_or_init(|| Api::load().map_err(|e| e.to_string()))
            .as_ref()
            .map_err(|e| io::Error::other(e.clone()))?;
        unsafe {
            let handle = (api.new)();
            if handle.is_null() {
                return Err(io::ErrorKind::OutOfMemory.into());
            }
            let mut writer = Self {
                api,
                handle,
                output: Box::new(Output { file, error: None }),
            };
            match format {
                ArchiveFormat::SevenZip => writer.check((api.seven_zip)(handle))?,
                ArchiveFormat::TarGz => {
                    writer.check((api.tar)(handle))?;
                    writer.check((api.gzip)(handle))?;
                }
                ArchiveFormat::Zip => {
                    writer.check((api.zip)(handle))?;
                    writer.check((api.options)(handle, c"zip:hdrcharset=UTF-8".as_ptr()))?;
                }
            }
            let result = (api.open)(
                handle,
                (&mut *writer.output as *mut Output).cast(),
                None,
                write_block,
                None,
            );
            writer.check(result)?;
            Ok(writer)
        }
    }

    pub(super) unsafe fn copy_header(&mut self, entry: Handle) -> io::Result<()> {
        self.check(unsafe { (self.api.header)(self.handle, entry) })
    }

    pub(super) fn copy_data(&mut self, data: &[u8]) -> io::Result<()> {
        let n = unsafe { (self.api.data)(self.handle, data.as_ptr().cast(), data.len()) };
        if n == data.len() as isize { Ok(()) } else { self.check(-1) }
    }

    fn check(&mut self, status: c_int) -> io::Result<()> {
        if status == 0 {
            return Ok(());
        }
        if let Some(e) = self.output.error.take() {
            return Err(e);
        }
        let ptr = unsafe { (self.api.error)(self.handle) };
        Err(io::Error::other(if ptr.is_null() {
            "Archive write failed".into()
        } else {
            unsafe { CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned()
        }))
    }

    fn header(
        &mut self,
        name: &str,
        size: Option<u64>,
        modified: Option<SystemTime>,
    ) -> io::Result<()> {
        let length = i64::try_from(size.unwrap_or(0)).map_err(|_| io::ErrorKind::FileTooLarge)?;
        #[cfg(windows)]
        let path: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        #[cfg(not(windows))]
        let path = std::ffi::CString::new(name)?;
        let api = self.api;
        unsafe {
            let entry = (api.entry_new)();
            if entry.is_null() {
                return Err(io::ErrorKind::OutOfMemory.into());
            }
            (api.entry_path)(entry, path.as_ptr());
            (api.entry_type)(entry, if size.is_some() { 0o100000 } else { 0o040000 });
            (api.entry_perm)(entry, if size.is_some() { 0o644 } else { 0o755 });
            (api.size)(entry, length);
            if let Some(t) = modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok()) {
                (api.time)(entry, t.as_secs() as i64, t.subsec_nanos() as c_long);
            }
            let status = (api.header)(self.handle, entry);
            (api.entry_free)(entry);
            self.check(status)
        }
    }
}

pub(crate) enum Writer {
    Encrypted(Box<EncryptedWriter>),
    Zip(ZipWriter),
    Native(NativeWriter),
}
impl Writer {
    pub fn for_pack(file: File, format: ArchiveFormat, encryption: Option<ArchiveEncryption>) -> io::Result<Self> {
        if let Some(options) = encryption {
            return Ok(Self::Encrypted(Box::new(EncryptedWriter::new(file, format, options)?)));
        }
        match format {
            ArchiveFormat::Zip => Ok(Self::Zip(ZipWriter::from_file(file))),
            other => NativeWriter::new(file, other).map(Self::Native),
        }
    }
    pub fn add_dir(&mut self, name: &str, time: Option<SystemTime>) -> io::Result<()> {
        match self {
            Self::Encrypted(writer) => writer.add_dir(name, time),
            Self::Zip(z) => z.add_dir(name, time),
            Self::Native(n) => with_utf8(|| n.header(name, None, time)),
        }
    }
    pub fn add_file(
        &mut self,
        name: &str,
        file: &mut File,
        time: Option<SystemTime>,
        mut progress: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<()> {
        let n = match self {
            Self::Encrypted(writer) => return writer.add_file(name, file, time, progress),
            Self::Zip(zip) => return zip.add_file(name, file, time, progress),
            Self::Native(native) => native,
        };
        let mut left = file.metadata()?.len();
        with_utf8(|| n.header(name, Some(left), time))?;
        let mut buffer = [0u8; 65536];
        while left > 0 {
            let limit = left.min(buffer.len() as u64) as usize;
            let count = file.read(&mut buffer[..limit])?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let written = unsafe { (n.api.data)(n.handle, buffer.as_ptr().cast(), count) };
            if written != count as isize {
                return n.check(-1);
            }
            left -= count as u64;
            progress(count as u64)?;
        }
        if file.read(&mut buffer[..1])? != 0 {
            return Err(io::Error::other("File grew during archiving"));
        }
        Ok(())
    }

    pub fn finish(self) -> io::Result<()> {
        match self {
            Self::Encrypted(writer) => writer.finish(),
            Self::Zip(z) => z.finish(),
            Self::Native(mut n) => with_utf8(|| n.check(unsafe { (n.api.close)(n.handle) })),
        }
    }
}
