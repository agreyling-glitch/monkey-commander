//! The desktop owns Trash, including mount policy, duplicate names and .trashinfo.
//! Use native GIO paths. Parsing the output of `gio trash --list` loses filename bytes.
use libloading::Library;
use monkey_commander_core::job::Reporter;
use monkey_commander_domain::{ops::TrashedItem, tr};
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_void};
use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::{fs, io};

pub(crate) fn is_trash_path(path: &Path) -> bool {
    static HOME_TRASH: OnceLock<Option<PathBuf>> = OnceLock::new();
    let home = HOME_TRASH.get_or_init(|| {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|p| p.join("Trash"))
    });
    home.as_ref().is_some_and(|dir| path.starts_with(dir))
        || path.iter().any(|part| {
            let name = part.as_bytes();
            name == b".Trash"
                || name
                    .strip_prefix(b".Trash-")
                    .is_some_and(|uid| !uid.is_empty() && uid.iter().all(u8::is_ascii_digit))
        })
}

pub(crate) fn trash(path: &Path) -> io::Result<()> {
    recycle(path).map(drop)
}

pub(super) fn recycle(path: &Path) -> io::Result<TrashedItem> {
    super::linux_smb::check_trash(path)?;
    // Resolve the parent only. A link, including a dangling one, is itself the item.
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let original = parent.canonicalize()?.join(name);
    // Duplicate cleanup and paths through a local alias also come through here.
    super::linux_smb::check_trash(&original)?;
    if is_trash_path(&original) {
        return Err(io::Error::other(tr!(
            "Этот объект уже в корзине.",
            "This item is already in Trash."
        )));
    }
    let meta = fs::symlink_metadata(&original)?;
    let api = Api::get()?;
    let file = api.file(&original)?;
    let mut error = null_mut();
    // SAFETY: file owns the GFile reference for the call. No cancellable is passed.
    if unsafe { (api.trash)(file.ptr, null_mut(), &mut error) } == 0 {
        return Err(api.error(
            error,
            tr!(
                "Не удалось переместить в корзину",
                "Could not move to Trash"
            ),
        ));
    }
    Ok(TrashedItem {
        original,
        device: meta.dev(),
        inode: meta.ino(),
    })
}

const NOFOLLOW: c_int = 1; // G_FILE_QUERY_INFO_NOFOLLOW_SYMLINKS
const MOVE_FLAGS: c_int = (1 << 2) | (1 << 4); // NOFOLLOW_SYMLINKS | NO_FALLBACK_FOR_MOVE, never OVERWRITE
const ATTRS: &CStr = c"standard::name,trash::orig-path,unix::device,unix::inode";

type Identity = (u64, u64, PathBuf);

/// Index just the requested items in one pass, even for a batch of thousands.
pub(super) struct TrashIndex(HashMap<Identity, Option<Object>>);

impl TrashIndex {
    pub(super) fn load(items: &[TrashedItem], rep: &Reporter) -> io::Result<Self> {
        let api = Api::get()?;
        let wanted: HashSet<_> = items.iter().map(|i| (i.device, i.inode)).collect();
        let mut found = HashMap::new();
        let mut error = null_mut();
        let hint = tr!(
            "Откройте корзину в файловом менеджере.",
            "Open Trash in your desktop file manager to restore these items."
        );
        // SAFETY: all objects below are owned references. next_file returns null
        // without an error at end of stream. The enumerator closes on final unref.
        unsafe {
            let root = api.owned((api.uri)(c"trash:///".as_ptr()))?;
            let raw = (api.enumerate)(root.ptr, ATTRS.as_ptr(), NOFOLLOW, null_mut(), &mut error);
            if raw.is_null() {
                return Err(api.error(error, hint));
            }
            let entries = api.owned(raw)?;
            loop {
                rep.check()?;
                let raw = (api.next)(entries.ptr, null_mut(), &mut error);
                if raw.is_null() {
                    if !error.is_null() {
                        return Err(api.error(error, hint));
                    }
                    break;
                }
                let info = api.owned(raw)?;
                let Some(key) = info.identity() else { continue };
                if !wanted.contains(&(key.0, key.1)) {
                    continue;
                }
                let child = api.owned((api.child)(entries.ptr, info.ptr))?;
                // Two indistinguishable entries require a manual choice.
                found
                    .entry(key)
                    .and_modify(|e| *e = None)
                    .or_insert(Some(child));
            }
        }
        Ok(Self(found))
    }

    pub(super) fn restore(&self, item: &TrashedItem) -> io::Result<()> {
        let original = &item.original;
        super::linux_smb::check_trash(original)?;
        let key = (item.device, item.inode, original.clone());
        let missing = || {
            io::Error::other(tr!(
                "Проверьте исходный объект в корзине.",
                "Could not identify the exact item. Check the desktop Trash."
            ))
        };
        let source = self
            .0
            .get(&key)
            .and_then(Option::as_ref)
            .ok_or_else(missing)?;
        if fs::symlink_metadata(original).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                tr!(
                    "Исходное имя уже занято.",
                    "The original name is already in use."
                ),
            ));
        }
        let parent = original.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if parent.canonicalize()? != parent {
            return Err(io::Error::other(tr!(
                "Исходная папка изменилась.",
                "The original folder has changed."
            )));
        }
        let api = source.api;
        let target = api.file(original)?;
        let mut error = null_mut();
        let hint = tr!(
            "Не удалось восстановить из корзины",
            "Could not restore from Trash"
        );
        // SAFETY: re-query the still-owned child just before moving it. Pass the
        // actual original path, not the display name, and no progress callback.
        unsafe {
            let raw = (api.query)(source.ptr, ATTRS.as_ptr(), NOFOLLOW, null_mut(), &mut error);
            if raw.is_null() {
                return Err(api.error(error, hint));
            }
            let info = api.owned(raw)?;
            if info.identity().as_ref() != Some(&key) {
                return Err(missing());
            }
            if (api.move_file)(
                source.ptr,
                target.ptr,
                MOVE_FLAGS,
                null_mut(),
                None,
                null_mut(),
                &mut error,
            ) == 0
            {
                return Err(api.error(error, hint));
            }
        }
        Ok(())
    }
}

// GIO is optional at runtime. Keep the library loaded as long as GLib may own
// worker threads. No GLib headers or extra desktop packages are needed to build.
type Ptr = *mut c_void;
type Str = *const c_char;
#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: Str,
}
type ErrorOut = *mut *mut GError;
type Query = unsafe extern "C" fn(Ptr, Str, c_int, Ptr, ErrorOut) -> Ptr;
type Progress = unsafe extern "C" fn(i64, i64, Ptr);
struct Api {
    _library: Library,
    path: unsafe extern "C" fn(Str) -> Ptr,
    uri: unsafe extern "C" fn(Str) -> Ptr,
    trash: unsafe extern "C" fn(Ptr, Ptr, ErrorOut) -> c_int,
    enumerate: Query,
    next: unsafe extern "C" fn(Ptr, Ptr, ErrorOut) -> Ptr,
    child: unsafe extern "C" fn(Ptr, Ptr) -> Ptr,
    query: Query,
    bytes: unsafe extern "C" fn(Ptr, Str) -> Str,
    uint32: unsafe extern "C" fn(Ptr, Str) -> u32,
    uint64: unsafe extern "C" fn(Ptr, Str) -> u64,
    move_file: unsafe extern "C" fn(Ptr, Ptr, c_int, Ptr, Option<Progress>, Ptr, ErrorOut) -> c_int,
    unref: unsafe extern "C" fn(Ptr),
    free_error: unsafe extern "C" fn(*mut GError),
}

impl Api {
    fn get() -> io::Result<&'static Self> {
        static GIO: OnceLock<Result<Api, libloading::Error>> = OnceLock::new();
        GIO.get_or_init(Self::load).as_ref().map_err(|e| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "{} ({e})",
                    tr!(
                        "Корзина недоступна. Установите GIO.",
                        "Trash is unavailable. Install the GIO runtime."
                    )
                ),
            )
        })
    }

    fn load() -> Result<Self, libloading::Error> {
        // SAFETY: these signatures match the stable GIO 2.0 C ABI. GLib and
        // GObject are dependencies of libgio and share the same library lifetime.
        unsafe {
            let lib = Library::new("libgio-2.0.so.0")?;
            Ok(Self {
                path: *lib.get(b"g_file_new_for_path")?,
                uri: *lib.get(b"g_file_new_for_uri")?,
                trash: *lib.get(b"g_file_trash")?,
                enumerate: *lib.get(b"g_file_enumerate_children")?,
                next: *lib.get(b"g_file_enumerator_next_file")?,
                child: *lib.get(b"g_file_enumerator_get_child")?,
                query: *lib.get(b"g_file_query_info")?,
                bytes: *lib.get(b"g_file_info_get_attribute_byte_string")?,
                uint32: *lib.get(b"g_file_info_get_attribute_uint32")?,
                uint64: *lib.get(b"g_file_info_get_attribute_uint64")?,
                move_file: *lib.get(b"g_file_move")?,
                unref: *lib.get(b"g_object_unref")?,
                free_error: *lib.get(b"g_error_free")?,
                _library: lib,
            })
        }
    }

    fn file(&'static self, path: &Path) -> io::Result<Object> {
        let path = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: the path is NUL-terminated and copied by GIO.
        self.owned(unsafe { (self.path)(path.as_ptr()) })
    }

    fn owned(&'static self, ptr: Ptr) -> io::Result<Object> {
        if ptr.is_null() {
            return Err(io::Error::other("GIO returned no object"));
        }
        Ok(Object { api: self, ptr })
    }

    fn error(&self, error: *mut GError, hint: &str) -> io::Error {
        if error.is_null() {
            return io::Error::other(hint.to_owned());
        }
        // SAFETY: a failing GIO call handed us this GError and its message.
        unsafe {
            let msg = format!(
                "{hint} ({})",
                CStr::from_ptr((*error).message).to_string_lossy()
            );
            (self.free_error)(error);
            io::Error::other(msg)
        }
    }
}

struct Object {
    api: &'static Api,
    ptr: Ptr,
}

impl Object {
    fn identity(&self) -> Option<Identity> {
        // SAFETY: only GFileInfo instances from the two queries above are used
        // here. The byte string is borrowed until unref, so copy it immediately.
        unsafe {
            let path = (self.api.bytes)(self.ptr, c"trash::orig-path".as_ptr());
            if path.is_null() {
                return None;
            }
            let dev = (self.api.uint32)(self.ptr, c"unix::device".as_ptr()) as u64;
            let ino = (self.api.uint64)(self.ptr, c"unix::inode".as_ptr());
            let path = OsStr::from_bytes(CStr::from_ptr(path).to_bytes());
            Some((dev, ino, PathBuf::from(path)))
        }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: an Object wraps one owned, non-null GObject reference.
        unsafe { (self.api.unref)(self.ptr) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsops::{start_recycle, start_unrecycle};
    use monkey_commander_core::{Waker, job::Job};
    use std::os::unix::fs::symlink;
    use std::time::{Duration, Instant};

    fn complete(mut job: Job, success: bool) -> Vec<TrashedItem> {
        let start = Instant::now();
        while job.finished.is_none() && start.elapsed() < Duration::from_secs(20) {
            job.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        let result = job.finished.expect("Trash job did not complete");
        assert_eq!(result.is_ok(), success, "{result:?}");
        job.recycled
    }

    #[test]
    fn trash_guards_preserve_items_and_recognize_volume_bins() {
        assert!(is_trash_path(Path::new("/mnt/disk/.Trash/1000/files/file")));
        assert!(!is_trash_path(Path::new("/my/.Trash-Notes/file")));
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join(".Trash-1000");
        fs::create_dir(&bin).unwrap();
        let source = bin.join("untouched");
        fs::write(&source, b"still here").unwrap();
        let receipts = complete(start_recycle(vec![source.clone()], Waker::noop()), false);
        assert!(receipts.is_empty());
        assert_eq!(fs::read(source).unwrap(), b"still here");
    }

    #[test]
    #[ignore = "run under dbus-run-session with a disposable HOME and isolated GVfs Trash"]
    fn desktop_round_trip() {
        let home =
            PathBuf::from(std::env::var_os("MC_TRASH_TEST_HOME").expect("isolated test home"));
        assert_eq!(std::env::var_os("HOME").as_deref(), Some(home.as_os_str()));
        assert_eq!(
            std::env::var_os("XDG_DATA_HOME").as_deref(),
            Some(home.join("data").as_os_str())
        );
        let tmp = tempfile::tempdir_in(&home).unwrap();
        let file = tmp.path().join("-Café + #.txt");
        let folder = tmp.path().join("folder");
        let link = tmp.path().join(".broken");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("child"), b"nested").unwrap();
        symlink("nowhere", &link).unwrap();
        fs::write(&file, b"first").unwrap();
        let older = complete(start_recycle(vec![file.clone()], Waker::noop()), true);
        fs::write(&file, b"second").unwrap();
        let batch = vec![
            file.clone(),
            folder.clone(),
            link.clone(),
            tmp.path().join("missing"),
        ];
        let items = complete(start_recycle(batch, Waker::noop()), false);
        assert_eq!(items.len(), 3);
        for item in &items {
            assert!(fs::symlink_metadata(&item.original).is_err());
        }
        assert!(home.join("data/Trash/files").is_dir());
        fs::write(&file, b"replacement").unwrap();
        complete(start_unrecycle(items.clone(), Waker::noop()), false);
        assert_eq!(fs::read(&file).unwrap(), b"replacement");
        assert_eq!(fs::read(folder.join("child")).unwrap(), b"nested");
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("nowhere"));
        fs::remove_file(&file).unwrap();
        complete(start_unrecycle(items[..1].to_vec(), Waker::noop()), true);
        assert_eq!(fs::read(&file).unwrap(), b"second");
        fs::remove_file(&file).unwrap();
        complete(start_unrecycle(items[..1].to_vec(), Waker::noop()), false);
        assert!(!file.exists());
        complete(start_unrecycle(older, Waker::noop()), true);
        assert_eq!(fs::read(&file).unwrap(), b"first");
    }
}
