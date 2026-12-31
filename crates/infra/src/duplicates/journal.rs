//! DupeHarbor-compatible batches. Commit the move plan before touching any copy.

use super::{
    DuplicateGroup, JOURNAL_DIR, LEGACY_ARCHIVE_DIR, check_archive_name, check_path, hash_stream,
    reserved_directory, same_name,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;

const MANIFEST: &str = "moves.json";
const ARCHIVE_FOLDERS: &str = "archive-folders.json";

#[derive(Default, Debug)]
pub struct Outcome {
    pub count: usize,
    pub issues: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    source: PathBuf,
    destination: PathBuf,
    keeper: PathBuf,
    hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archive_folder: Option<String>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn clean_absolute(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || path.components().any(|component| match component {
            Component::ParentDir => true,
            #[cfg(windows)]
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                name.contains(':') || name.ends_with(['.', ' '])
            }
            _ => false,
        })
    {
        return Err(invalid(
            "Expected an absolute file path without traversal or alternate streams",
        ));
    }
    Ok(())
}

// Gate untrusted journal strings on their spelling before any filesystem operation,
// so a manifest from a share cannot request a lookup on a different server.
#[cfg(windows)]
fn scope_key(path: &Path) -> PathBuf {
    let path = path.to_string_lossy().replace('/', "\\").to_lowercase();
    if let Some(network) = path.strip_prefix(r"\\?\unc\") {
        return PathBuf::from(format!(r"\\{network}"));
    }
    PathBuf::from(path.strip_prefix(r"\\?\").unwrap_or(&path))
}

#[cfg(not(windows))]
fn scope_key(path: &Path) -> PathBuf {
    path.to_owned()
}

fn check_scope(path: &Path, parent: &Path) -> io::Result<()> {
    clean_absolute(path)?;
    let path = scope_key(path);
    let parent = scope_key(parent);
    if path != parent && path.starts_with(parent) {
        Ok(())
    } else {
        Err(invalid("Path is outside the expected folder"))
    }
}

/// Open each directory without following reparse points. On Windows keeping these
/// handles open without delete sharing pins its name until the operation is complete.
fn pin_dir(path: &Path, create: bool) -> io::Result<Vec<File>> {
    let mut guards = Vec::new();
    let parents: Vec<_> = path.ancestors().collect();
    for parent in parents.into_iter().rev() {
        #[cfg(windows)]
        let open = || {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ, FILE_SHARE_WRITE,
            };
            OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(parent)
        };
        #[cfg(not(windows))]
        let open = || {
            check_path(parent)?;
            File::open(parent)
        };
        let guard = match open() {
            Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                if let Err(e) = fs::create_dir(parent)
                    && e.kind() != io::ErrorKind::AlreadyExists
                {
                    return Err(e);
                }
                open()?
            }
            result => result?,
        };
        let meta = guard.metadata()?;
        if !meta.is_dir() || crate::stdfs::is_link(&meta) {
            return Err(invalid("Expected a directory without links"));
        }
        guards.push(guard);
    }
    Ok(guards)
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent()
        .ok_or_else(|| invalid("Expected a file inside a directory"))
}

/// Names are registered per scan root, separately from file paths in individual move journals.
/// This keeps old custom archives out of new scans, including scans started higher in the tree.
pub(super) fn archive_folders(root: &Path) -> io::Result<Vec<String>> {
    let journal = root.join(JOURNAL_DIR);
    match fs::symlink_metadata(&journal) {
        Ok(meta) if crate::stdfs::is_link(&meta) => return Err(invalid("Linked journal folder")),
        Ok(meta) if !meta.is_dir() => return Ok(Vec::new()),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    }
    let registry = journal.join(ARCHIVE_FOLDERS);
    check_path(&registry)?;
    let file = match File::open(&registry) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let names: Vec<String> = serde_json::from_reader(BufReader::new(file))
        .map_err(|e| invalid(&format!("{}: {e}", registry.display())))?;
    for name in &names {
        check_archive_name(name)?;
    }
    Ok(names)
}

pub(super) fn check_media_folder(path: &Path) -> io::Result<()> {
    for child in path.ancestors() {
        let (Some(name), Some(root)) = (child.file_name(), child.parent()) else {
            continue;
        };
        if reserved_directory(name)
            || archive_folders(root)?
                .iter()
                .any(|old| same_name(name, old))
        {
            return Err(invalid("The duplicates archive and journal are excluded"));
        }
    }
    Ok(())
}

/// Resolve the existing part of a path, including short DOS names. Undo can restore
/// into a folder that has since been removed, so the tail is allowed to be missing.
fn resolved(path: &Path) -> io::Result<PathBuf> {
    clean_absolute(path)?;
    check_path(path)?;
    let mut tail = Vec::new();
    for parent in path.ancestors() {
        match fs::canonicalize(parent) {
            Ok(mut result) => {
                result.extend(tail.into_iter().rev());
                return Ok(result);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && parent.file_name().is_some() => {
                tail.push(parent.file_name().unwrap());
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

struct Tree<'a> {
    root: PathBuf,
    scanned: PathBuf,
    archive: PathBuf,
    journal: PathBuf,
    archive_name: &'a str,
}

impl<'a> Tree<'a> {
    fn open(root: &Path, archive_name: &'a str) -> io::Result<Self> {
        check_archive_name(archive_name)?;
        let abs = std::path::absolute(root)?;
        let canonical = resolved(&abs)?;
        if !canonical.is_dir() {
            return Err(invalid("Choose a media folder"));
        }
        check_media_folder(&canonical)?;
        Ok(Self {
            archive: abs.join(archive_name),
            journal: abs.join(JOURNAL_DIR),
            root: canonical,
            scanned: abs,
            archive_name,
        })
    }

    fn original(&self, path: &Path, batch_archive: &str) -> io::Result<()> {
        check_scope(path, &self.scanned)?;
        let full = resolved(path)?;
        let rel = full
            .strip_prefix(&self.root)
            .map_err(|_| invalid("Original path is outside the scanned folder"))?;
        if rel.as_os_str().is_empty()
            || rel.components().any(|c| reserved_directory(c.as_os_str()))
            || rel
                .iter()
                .next()
                .is_some_and(|name| same_name(name, batch_archive))
            || !(super::is_photo(&full) || super::has_extension(&full, super::VIDEOS))
        {
            return Err(invalid("Original path is outside the scanned media"));
        }
        Ok(())
    }

    fn source(&self, path: &Path) -> io::Result<()> {
        self.original(path, self.archive_name)?;
        check_media_folder(parent(path)?)
    }

    // Called with the existing per-root batch lock, before committing a move plan.
    fn register_archive(&self) -> io::Result<()> {
        let mut known = archive_folders(&self.scanned)?;
        if known
            .iter()
            .any(|old| same_name(self.archive_name.as_ref(), old))
        {
            return Ok(());
        }
        known.push(self.archive_name.to_owned());
        crate::safe_write::write_staged(&self.journal.join(ARCHIVE_FOLDERS), true, |file, _| {
            serde_json::to_writer(&mut *file, &known)?;
            file.sync_all()
        })
    }

    fn lock(&self) -> io::Result<(Vec<File>, File)> {
        check_path(&self.journal)?;
        let dirs = pin_dir(&self.journal, true)?;
        let lock = self.journal.join("batch.lock");
        check_path(&lock)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            // Also excludes a concurrent batch from the standalone DupeHarbor app.
            options
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let handle = options.open(lock)?;
        let meta = handle.metadata()?;
        if !meta.is_file() || crate::stdfs::is_link(&meta) {
            return Err(invalid("Invalid journal lock"));
        }
        #[cfg(not(windows))]
        fs2::FileExt::try_lock_exclusive(&handle)?;
        Ok((dirs, handle))
    }
}

fn plan(tree: &Tree, groups: &[DuplicateGroup], keepers: &[usize]) -> io::Result<Vec<Entry>> {
    if keepers.len() != groups.len() {
        return Err(invalid("Select a keeper for every duplicate group"));
    }
    let mut paths = HashSet::new();
    let mut entries = Vec::new();
    for (group, index) in groups.iter().zip(keepers) {
        let keeper = group
            .files
            .get(*index)
            .ok_or_else(|| invalid("Invalid keeper selection"))?;
        for (i, file) in group.files.iter().enumerate() {
            check_scope(&file.path, &tree.scanned)?;
            if !paths.insert(scope_key(&file.path)) {
                return Err(invalid("A path appears more than once in the selection"));
            }
            if i != *index {
                entries.push(Entry {
                    source: file.path.clone(),
                    destination: PathBuf::new(),
                    keeper: keeper.path.clone(),
                    hash: group.hash.clone(),
                    archive_folder: Some(tree.archive_name.to_owned()),
                });
            }
        }
    }
    Ok(entries)
}

fn read_entries(batch: &Path) -> io::Result<Vec<Entry>> {
    let manifest = batch.join(MANIFEST);
    check_path(&manifest)?;
    match File::open(&manifest) {
        Ok(file) => serde_json::from_reader(BufReader::new(file))
            .map_err(|e| invalid(&format!("{}: {e}", manifest.display()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn write_entries(batch: &Path, entries: &[Entry], overwrite: bool) -> io::Result<()> {
    crate::safe_write::write_staged(&batch.join(MANIFEST), overwrite, |file, _| {
        serde_json::to_writer(&mut *file, entries)?;
        file.sync_all()
    })
}

fn batch_dirs(parent: &Path) -> io::Result<Vec<PathBuf>> {
    check_path(parent)?;
    let mut dirs = Vec::new();
    for item in fs::read_dir(parent)? {
        let path = item?.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() && !crate::stdfs::is_link(&meta) {
            dirs.push(path);
        }
    }
    Ok(dirs)
}

fn reserve(archive: &Path, source: &Path, reserved: &mut HashSet<String>) -> io::Result<PathBuf> {
    let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut candidate = name.to_owned();
    for number in 2.. {
        let path = archive.join(&candidate);
        let key = candidate.to_string_lossy().to_lowercase();
        if !path.try_exists()? && reserved.insert(key) {
            return Ok(path);
        }
        candidate = source.file_stem().unwrap_or(name).to_owned();
        candidate.push(format!(" ({number})"));
        if let Some(extension) = source.extension() {
            candidate.push(".");
            candidate.push(extension);
        }
    }
    unreachable!()
}

#[derive(Clone, Copy)]
enum Access {
    Keep,
    Rename,
    Recycle,
}

/// On Windows the keeper stays open with write and delete sharing denied.
/// Rename obtains delete access on the handle whose contents we hash.
fn verified(path: &Path, expected: &str, access: Access) -> io::Result<File> {
    check_path(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Foundation::GENERIC_READ;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        };
        options
            .access_mode(
                GENERIC_READ
                    | if matches!(access, Access::Rename) {
                        DELETE
                    } else {
                        0
                    },
            )
            .share_mode(
                FILE_SHARE_READ
                    | if matches!(access, Access::Recycle) {
                        FILE_SHARE_DELETE
                    } else {
                        0
                    },
            )
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(windows))]
    let _ = access;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || crate::stdfs::is_link(&metadata) || metadata.len() == 0 {
        return Err(invalid("Expected an ordinary nonempty file"));
    }
    if !hash_stream(&mut file, &AtomicBool::new(false))?.eq_ignore_ascii_case(expected) {
        return Err(invalid("File contents changed since the scan"));
    }
    Ok(file)
}

#[cfg(windows)]
fn rename_verified(file: File, _source: &Path, destination: &Path) -> io::Result<()> {
    use std::mem::{offset_of, size_of};
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle,
    };
    check_path(destination)?;
    // The native rename API needs a Windows path, including when a journal
    // used forward slashes or the original folder exceeds MAX_PATH.
    let mut target = fs::canonicalize(parent(destination)?)?;
    target.push(destination.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    let name: Vec<_> = target.as_os_str().encode_wide().collect();
    // Win32's path conversion also reads a terminating NUL. FileNameLength
    // excludes the terminator, while the allocation and buffer length include it.
    let length = offset_of!(FILE_RENAME_INFO, FileName) + (name.len() + 1) * 2;
    // Use an aligned allocation for the header followed by its variable-length name.
    let mut buffer = vec![
        0usize;
        length
            .max(size_of::<FILE_RENAME_INFO>())
            .div_ceil(size_of::<usize>())
    ];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe {
        (*info).FileNameLength = (name.len() * 2)
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            std::ptr::addr_of_mut!((*info).FileName).cast::<u16>(),
            name.len(),
        );
        // ReplaceIfExists remains false, including when another writer wins a race.
        if SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            info.cast(),
            length as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn rename_verified(_file: File, source: &Path, destination: &Path) -> io::Result<()> {
    check_path(destination)?;
    // Both paths belong to the same volume. link() fails atomically if the target exists.
    fs::hard_link(source, destination)?;
    fs::remove_file(source)
}

#[cfg(windows)]
fn recycle_file(path: &Path, verified_copy: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{
        BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
        SHCreateItemFromParsingName, SHGetKnownFolderItem, TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows::core::HSTRING;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    fn identity(file: &File) -> io::Result<(u32, u32, u32)> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    let recycle = || -> io::Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let _apartment = Apartment;
            let source: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let transfer: ITransferSource =
                source.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
            let bin: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
            // The shell accepts a named item. Ensure that spelling still designates
            // the verified file after its shell item, parent and bin have been bound.
            if identity(verified_copy)? != identity(&File::open(path)?)? {
                return Err(invalid("File was replaced"));
            }
            // This method specifically moves the item into the supplied Recycle Bin.
            // An unsupported volume fails; neither RemoveItem nor DeleteFile is called.
            transfer.RecycleItem(&source, &bin, TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32)?;
            Ok(())
        }
    };
    recycle()
        .map_err(|e| io::Error::other(format!("Could not move to the Windows Recycle Bin: {e}")))
}

#[cfg(target_os = "linux")]
fn check_trash_pair(entry: &Entry, keeper: &File, copy: &File) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    // Linux permits renaming an open file. Recheck both names after hashing,
    // immediately before giving the desktop the path of the extra copy.
    fn identity(path: &Path, verified: &File) -> io::Result<(u64, u64)> {
        check_path(path)?;
        let current = fs::symlink_metadata(path)?;
        let opened = verified.metadata()?;
        let id = (opened.dev(), opened.ino());
        if !current.is_file() || (current.dev(), current.ino()) != id {
            return Err(invalid("File was replaced"));
        }
        Ok(id)
    }

    crate::safety::check_file(&entry.source, true).map_err(io::Error::other)?;
    if identity(&entry.keeper, keeper)? == identity(&entry.source, copy)? {
        return Err(invalid(
            "The keeper and the extra copy refer to the same file",
        ));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn recycle_file(_: &Path, _: &File) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Trash is unavailable on this platform",
    ))
}

/// Archive every extra copy in a flat folder, retaining the full original path in the journal.
pub fn archive(
    root: &Path,
    archive_name: &str,
    groups: &[DuplicateGroup],
    keepers: &[usize],
) -> io::Result<Outcome> {
    let tree = Tree::open(root, archive_name)?;
    crate::safety::check_file(root, true).map_err(io::Error::other)?;
    let mut entries = plan(&tree, groups, keepers)?;
    let mut result = Outcome::default();
    if entries.is_empty() {
        return Ok(result);
    }
    let _lock = tree.lock()?;
    check_path(&tree.archive)?;
    let _archive = pin_dir(&tree.archive, true)?;
    tree.register_archive()?;
    let mut reserved = HashSet::new();
    for batch in batch_dirs(&tree.journal)? {
        for entry in read_entries(&batch)? {
            if entry
                .destination
                .parent()
                .is_some_and(|p| scope_key(p) == scope_key(&tree.archive))
                && let Some(name) = entry.destination.file_name()
            {
                reserved.insert(name.to_string_lossy().to_lowercase());
            }
        }
    }
    for entry in &mut entries {
        entry.destination = reserve(&tree.archive, &entry.source, &mut reserved)?;
    }
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S-%9f-").to_string();
    let batch = tempfile::Builder::new()
        .prefix(&stamp)
        .tempdir_in(&tree.journal)?
        .keep();
    write_entries(&batch, &entries, false)?;
    let mut moved = Vec::new();
    for entry in entries {
        let attempt = (|| {
            tree.source(&entry.keeper)?;
            tree.source(&entry.source)?;
            let _keeper_dir = pin_dir(parent(&entry.keeper)?, false)?;
            let _copy_dir = pin_dir(parent(&entry.source)?, false)?;
            let _keeper = verified(&entry.keeper, &entry.hash, Access::Keep)?;
            let copy = verified(&entry.source, &entry.hash, Access::Rename)?;
            rename_verified(copy, &entry.source, &entry.destination)
        })();
        match attempt {
            Ok(()) => {
                result.count += 1;
                moved.push(entry);
            }
            Err(e) => result
                .issues
                .push(format!("{}: {e}", entry.source.display())),
        }
    }
    if !result.issues.is_empty() {
        // Keep the durable pre-move plan if an interrupted disk write cannot commit this edit.
        if let Err(e) = write_entries(&batch, &moved, true) {
            result.issues.push(format!("{}: {e}", batch.display()));
        }
    }
    Ok(result)
}

/// Send reviewed extras to the desktop's Trash or Recycle Bin.
pub fn recycle(
    root: &Path,
    archive_name: &str,
    groups: &[DuplicateGroup],
    keepers: &[usize],
) -> io::Result<Outcome> {
    let tree = Tree::open(root, archive_name)?;
    crate::safety::check_file(root, true).map_err(io::Error::other)?;
    let mut result = Outcome::default();
    for entry in plan(&tree, groups, keepers)? {
        let attempt = (|| {
            tree.source(&entry.keeper)?;
            tree.source(&entry.source)?;
            let _keeper_dir = pin_dir(parent(&entry.keeper)?, false)?;
            let _copy_dir = pin_dir(parent(&entry.source)?, false)?;
            let _keeper = verified(&entry.keeper, &entry.hash, Access::Keep)?;
            let copy = verified(&entry.source, &entry.hash, Access::Recycle)?;
            #[cfg(target_os = "linux")]
            {
                check_trash_pair(&entry, &_keeper, &copy)?;
                crate::fsops::linux_trash::trash(&entry.source)
            }
            #[cfg(not(target_os = "linux"))]
            recycle_file(&entry.source, &copy)
        })();
        match attempt {
            Ok(()) => result.count += 1,
            Err(e) => result
                .issues
                .push(format!("{}: {e}", entry.source.display())),
        }
    }
    Ok(result)
}

/// Restore the most recent batch with archived files. An occupied or changed item stays
/// in the journal for the next attempt; successfully restored rows are retired.
pub fn undo(root: &Path, archive_name: &str) -> io::Result<Outcome> {
    let tree = Tree::open(root, archive_name)?;
    crate::safety::check_file(root, true).map_err(io::Error::other)?;
    let mut result = Outcome::default();
    let legacy_archive = tree.scanned.join(LEGACY_ARCHIVE_DIR);
    check_path(&legacy_archive)?;
    check_path(&tree.journal)?;
    let has_legacy = legacy_archive.is_dir();
    if !has_legacy && !tree.journal.try_exists()? {
        return Ok(result);
    }
    let _lock = tree.lock()?;
    let mut known = archive_folders(&tree.scanned)?;
    known.push(LEGACY_ARCHIVE_DIR.to_owned());
    let mut batches = Vec::new();
    for (parent, legacy) in [(&tree.journal, false), (&legacy_archive, true)] {
        if legacy && !has_legacy {
            continue;
        }
        for path in batch_dirs(parent)? {
            let metadata = fs::metadata(&path)?;
            batches.push((
                metadata.created().or_else(|_| metadata.modified())?,
                path,
                legacy,
            ));
        }
    }
    batches.sort_unstable_by(|a, b| b.cmp(a));
    for (_, batch, legacy) in batches {
        let mut remaining = Vec::new();
        for entry in read_entries(&batch)? {
            let restore = (|| {
                // A manifest alone cannot designate a new archive or redirect a lookup outside this tree.
                let name = if legacy {
                    LEGACY_ARCHIVE_DIR
                } else {
                    let name = entry
                        .archive_folder
                        .as_deref()
                        .unwrap_or(LEGACY_ARCHIVE_DIR);
                    known
                        .iter()
                        .find(|old| same_name(name.as_ref(), old))
                        .map(String::as_str)
                        .ok_or_else(|| invalid("Unrecognized archive in move journal"))?
                };
                let archive = tree.scanned.join(name);
                check_scope(&entry.destination, &archive)?;
                let destination = resolved(&entry.destination)?;
                let inside_archive = if legacy {
                    destination.starts_with(resolved(&batch.join("files"))?)
                } else {
                    destination.parent() == Some(resolved(&archive)?.as_path())
                };
                if !inside_archive {
                    return Err(invalid("Journal destination is outside its archive"));
                }
                if !entry.destination.try_exists()? {
                    return Ok(false);
                }
                tree.original(&entry.source, name)?;
                if entry.source.try_exists()? {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                let _archive_dir = pin_dir(parent(&entry.destination)?, false)?;
                let _original_dir = pin_dir(parent(&entry.source)?, true)?;
                let copy = verified(&entry.destination, &entry.hash, Access::Rename)?;
                rename_verified(copy, &entry.destination, &entry.source)?;
                Ok(true)
            })();
            match restore {
                Ok(true) => result.count += 1,
                Ok(false) => {}
                Err(e) => {
                    result
                        .issues
                        .push(format!("{}: {e}", entry.source.display()));
                    remaining.push(entry);
                }
            }
        }
        if result.count > 0 {
            if let Err(e) = write_entries(&batch, &remaining, true) {
                result.issues.push(format!("{}: {e}", batch.display()));
            }
        }
        if result.count > 0 || !result.issues.is_empty() {
            break;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplicates::{ARCHIVE_DIR, scan};

    fn media(root: &Path, name: &str, contents: &[u8]) -> PathBuf {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    fn groups(root: &Path) -> Vec<DuplicateGroup> {
        scan(
            root,
            ARCHIVE_DIR,
            true,
            true,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap()
        .groups
    }

    #[test]
    fn changing_the_archive_name_preserves_prior_batches_and_nested_media() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("2024");
        let file = media(&root, "a.jpg", b"match");
        let other = media(&root, "trips/2024/extra.jpg", b"match");
        let first = scan(&root, "2024", true, true, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(
            archive(&root, "2024", &first.groups, &[0]).unwrap().count,
            1
        );
        assert!(root.join("2024").join("extra.jpg").is_file() && !other.exists());

        // Scanning the original tree, one of its ancestors, or the archive itself
        // must all respect the old registered name, even with a different setting.
        assert!(groups(&root).is_empty() && groups(temp.path()).is_empty());
        assert!(
            scan(
                &root.join("2024"),
                ARCHIVE_DIR,
                true,
                true,
                &AtomicBool::new(false),
                |_| {}
            )
            .is_err()
        );

        let second = media(&root, "second.jpg", b"match");
        assert_eq!(
            archive(&root, ARCHIVE_DIR, &groups(&root), &[0])
                .unwrap()
                .count,
            1
        );
        assert!(root.join(ARCHIVE_DIR).join("second.jpg").is_file());
        let restored = undo(&root, "new location").unwrap();
        assert_eq!(restored.count, 1, "{restored:?}");
        assert!(second.is_file() && !other.exists());
        // Changing the setting to the name of an original parent doesn't prevent restore.
        let restored = undo(&root, "trips").unwrap();
        assert_eq!(restored.count, 1, "{restored:?}");
        assert!(other.is_file() && file.is_file());
    }

    #[test]
    fn flat_dupeharbor_journal_works_without_a_new_archive_and_rejects_unregistered_folders() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let copy = media(root, &format!("{LEGACY_ARCHIVE_DIR}/extra.jpg"), b"match");
        let ordinary = media(root, "ordinary/extra.jpg", b"match");
        let source = root.join("trips/extra.jpg");
        let batch = root.join(JOURNAL_DIR).join("standalone");
        fs::create_dir_all(&batch).unwrap();
        let mut entry = Entry {
            source: source.clone(),
            destination: ordinary.clone(),
            keeper: root.join("keep.jpg"),
            hash: hash_stream(&mut &b"match"[..], &AtomicBool::new(false)).unwrap(),
            archive_folder: None,
        };
        write_entries(&batch, std::slice::from_ref(&entry), false).unwrap();
        // Even setting the current archive name to that of an ordinary folder cannot
        // authorize a rewritten historical journal to take its files.
        assert_eq!(undo(root, "ordinary").unwrap().issues.len(), 1);
        assert!(ordinary.is_file() && !source.exists());
        entry.destination = copy.clone();
        write_entries(&batch, &[entry], true).unwrap();
        let restored = undo(root, ARCHIVE_DIR).unwrap();
        assert_eq!(restored.count, 1, "{restored:?}");
        assert!(source.is_file() && !copy.exists() && !root.join(ARCHIVE_DIR).exists());
    }

    #[test]
    fn flat_archive_numbers_collisions_and_retries_occupied_restore() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let keeper = media(root, "0/image.heic", b"same");
        let first = media(root, "1/image.heic", b"same");
        let second = media(root, "2/image.heic", b"same");
        let unrelated = media(root, &format!("{ARCHIVE_DIR}/image.heic"), b"unrelated");
        let original = groups(root);
        let moved = archive(root, ARCHIVE_DIR, &original, &[0]).unwrap();
        assert!(moved.issues.is_empty(), "{moved:?}");
        assert_eq!(moved.count, 2);
        assert_eq!(fs::read(&keeper).unwrap(), b"same");
        assert!(!first.exists() && !second.exists());
        assert_eq!(
            fs::read(root.join(ARCHIVE_DIR).join("image (2).heic")).unwrap(),
            b"same"
        );
        assert_eq!(
            fs::read(root.join(ARCHIVE_DIR).join("image (3).heic")).unwrap(),
            b"same"
        );
        fs::write(&first, b"new occupant").unwrap();
        let restored = undo(root, ARCHIVE_DIR).unwrap();
        assert_eq!(
            (restored.count, restored.issues.len()),
            (1, 1),
            "{restored:?}"
        );
        assert_eq!(fs::read(&second).unwrap(), b"same");
        assert_eq!(fs::read(&first).unwrap(), b"new occupant");
        fs::remove_file(&first).unwrap();
        fs::remove_dir(first.parent().unwrap()).unwrap();
        assert_eq!(undo(root, ARCHIVE_DIR).unwrap().count, 1);
        assert_eq!(fs::read(first).unwrap(), b"same");
        assert_eq!(undo(root, ARCHIVE_DIR).unwrap().count, 0);
        assert_eq!(fs::read(unrelated).unwrap(), b"unrelated");
    }

    #[test]
    fn changed_keeper_and_changed_or_missing_copies_are_skipped() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let keeper = media(root, "1.mov", b"abcd");
        let one = media(root, "2.mov", b"abcd");
        let two = media(root, "3.mov", b"abcd");
        let third = media(root, "4.mov", b"abcd");
        let original = groups(root);
        fs::write(&keeper, b"efgh").unwrap();
        assert_eq!(
            archive(root, ARCHIVE_DIR, &original, &[0])
                .unwrap()
                .issues
                .len(),
            3
        );
        assert_eq!(
            recycle(root, ARCHIVE_DIR, &original, &[0])
                .unwrap()
                .issues
                .len(),
            3
        );
        assert!(one.is_file() && two.is_file() && third.is_file());
        fs::write(keeper, b"abcd").unwrap();
        fs::write(&one, b"efgh").unwrap();
        fs::remove_file(&two).unwrap();
        let moved = archive(root, ARCHIVE_DIR, &original, &[0]).unwrap();
        assert_eq!((moved.count, moved.issues.len()), (1, 2), "{moved:?}");
        let archived = root.join(ARCHIVE_DIR).join("4.mov");
        fs::write(&archived, b"edit").unwrap();
        assert_eq!(undo(root, ARCHIVE_DIR).unwrap().issues.len(), 1);
        assert!(!third.exists());
        assert_eq!(fs::read(archived).unwrap(), b"edit");
    }

    #[test]
    fn reads_legacy_journal_and_confines_its_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("photos");
        let other = media(temp.path(), "outside.jpg", b"keep");
        let batch = root.join(LEGACY_ARCHIVE_DIR).join("old-batch");
        let archive = media(&batch, "files/nested/copy.jpg", b"copy");
        let source = root.join("missing/nested/copy.jpg");
        let hash = hash_stream(&mut &b"copy"[..], &AtomicBool::new(false)).unwrap();
        let manifest = batch.join(MANIFEST);
        let legacy = |source: &Path, dest: &Path| {
            serde_json::json!([{
                "Source":source, "Destination":dest, "Keeper":root.join("keeper.jpg"), "Hash":hash
            }])
        };
        for (src, dst) in [
            (&other, &archive),
            (&source, &other),
            (&root.join("../outside.jpg"), &archive),
        ] {
            fs::write(&manifest, serde_json::to_vec(&legacy(src, dst)).unwrap()).unwrap();
            assert_eq!(undo(&root, ARCHIVE_DIR).unwrap().issues.len(), 1);
            assert!(archive.is_file());
            assert_eq!(fs::read(&other).unwrap(), b"keep");
        }
        fs::write(
            &manifest,
            serde_json::to_vec(&legacy(&source, &archive)).unwrap(),
        )
        .unwrap();
        let restored = undo(&root, ARCHIVE_DIR).unwrap();
        assert_eq!(restored.count, 1, "{restored:?}");
        assert_eq!(fs::read(source).unwrap(), b"copy");
        assert!(!archive.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn trash_is_never_a_scan_root_or_a_keeper() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        media(root, "album/picture.jpg", b"same");
        let old = media(root, ".Trash-1000/files/picture.jpg", b"same");
        let scan_photos = |path: &Path| {
            scan(path, ARCHIVE_DIR, true, false, &AtomicBool::new(false), |_| {})
        };
        let result = scan_photos(root).unwrap();
        assert!(result.issues.is_empty() && result.groups.is_empty());
        assert_eq!(result.unique, 1);
        assert!(scan_photos(old.parent().unwrap()).is_err());
        let tree = Tree::open(root, ARCHIVE_DIR).unwrap();
        assert!(tree.source(&old).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn trash_rechecks_both_names_after_hashing() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let first = media(root, "a.jpg", b"same");
        let second = media(root, "b.jpg", b"same");
        let tree = Tree::open(root, ARCHIVE_DIR).unwrap();
        let entry = plan(&tree, &groups(root), &[0]).unwrap().pop().unwrap();
        let keeper = verified(&first, &entry.hash, Access::Keep).unwrap();
        let copy = verified(&second, &entry.hash, Access::Recycle).unwrap();
        check_trash_pair(&entry, &keeper, &copy).unwrap();
        for path in [&first, &second] {
            let saved = root.join("saved");
            fs::rename(path, &saved).unwrap();
            fs::write(path, b"same").unwrap();
            assert!(check_trash_pair(&entry, &keeper, &copy).is_err());
            fs::rename(saved, path).unwrap();
        }
        fs::remove_file(&second).unwrap();
        fs::hard_link(&first, &second).unwrap();
        let alias = verified(&second, &entry.hash, Access::Recycle).unwrap();
        assert!(check_trash_pair(&entry, &keeper, &alias).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires desktop Trash support and uses an isolated temporary home"]
    fn linux_trash_moves_only_the_reviewed_extra() {
        // Set the desktop's data folder in a child to avoid changing the real
        // Trash or the environment of other tests in this process.
        const CHILD: &str = "MONKEY_COMMANDER_DUPLICATE_TRASH_HOME";
        let Some(home) = std::env::var_os(CHILD) else {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "duplicates::journal::tests::linux_trash_moves_only_the_reviewed_extra",
                ])
                .env(CHILD, home.path())
                .env("HOME", home.path())
                .env("XDG_DATA_HOME", home.path())
                .env("GIO_USE_VFS", "local")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            let trashed = home.path().join("Trash/files/image Copy.jpg");
            assert_eq!(fs::read(trashed).unwrap(), b"photo");
            return;
        };
        let temp = tempfile::tempdir_in(home).unwrap();
        let root = temp.path();
        let keeper = media(root, "image.jpg", b"photo");
        let extra = media(root, "image Copy.jpg", b"photo");
        let matches = groups(root);
        let keepers = [matches[0].default_keeper()];
        let result = recycle(root, ARCHIVE_DIR, &matches, &keepers).unwrap();
        assert_eq!(result.count, 1, "{result:?}");
        assert_eq!(fs::read(keeper).unwrap(), b"photo");
        assert!(!extra.exists());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "exercise the current user's Windows Recycle Bin with temporary media"]
    fn recycled_copy_can_be_restored_from_windows() {
        use monkey_commander_core::Waker;
        use std::time::{Duration, Instant};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let keeper = media(root, "keeper.jpg", b"recycle test");
        let copy = media(root, "keeper Copy.jpg", b"recycle test");
        let matches = groups(root);
        let keepers = [matches[0].default_keeper()];
        let result = recycle(root, ARCHIVE_DIR, &matches, &keepers).unwrap();
        assert_eq!(result.count, 1, "{result:?}");
        assert!(keeper.is_file() && !copy.exists());
        let item = monkey_commander_domain::ops::TrashedItem { original: copy.clone() };
        let mut job = crate::fsops::start_unrecycle(vec![item], Waker::noop());
        let started = Instant::now();
        while job.finished.is_none() && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
            job.poll();
        }
        assert!(matches!(job.finished, Some(Ok(_))), "{:?}", job.finished);
        assert_eq!(fs::read(copy).unwrap(), b"recycle test");
    }
}
