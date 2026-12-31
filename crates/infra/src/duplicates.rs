//! Find exact photo and video copies within a single directory tree.

use crate::stdfs::is_link;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fmt::Write;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub mod journal;

pub const ARCHIVE_DIR: &str = "Duplicates";
const LEGACY_ARCHIVE_DIR: &str = "DupeHarbor Duplicates";
pub const JOURNAL_DIR: &str = ".dupeharbor-journal";

/// A configured archive is one Windows directory name directly below the scanned folder.
pub fn validate_archive_name(name: &str) -> Result<(), String> {
    use monkey_commander_domain::{rename, tr};
    if let Some(problem) = rename::validate_name(name) {
        return Err(problem.to_string());
    }
    if name.eq_ignore_ascii_case(JOURNAL_DIR) || dos_device_name(OsStr::new(name)) {
        return Err(tr!("Это имя зарезервировано", "This name is reserved").into());
    }
    Ok(())
}

fn check_archive_name(name: &str) -> io::Result<()> {
    validate_archive_name(name).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
}

fn same_name(name: &OsStr, other: &str) -> bool {
    if name.eq_ignore_ascii_case(other) {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
        if other.is_ascii() && name.as_encoded_bytes().is_ascii() {
            return false;
        }
        let left: Vec<_> = name.encode_wide().collect();
        let right: Vec<_> = other.encode_utf16().collect();
        unsafe {
            CompareStringOrdinal(
                left.as_ptr(),
                left.len() as i32,
                right.as_ptr(),
                right.len() as i32,
                1,
            ) == CSTR_EQUAL
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[derive(Clone, Debug)]
pub struct MediaFile {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    pub hash: String,
    pub files: Vec<MediaFile>,
}

impl DuplicateGroup {
    /// The scanner sorts the files by path. Prefer the first without a standalone "Copy".
    pub fn default_keeper(&self) -> usize {
        static COPY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bcopy\b").unwrap());
        self.files
            .iter()
            .position(|file| {
                let stem = file.path.file_stem().unwrap_or_default().to_string_lossy();
                !COPY.is_match(&stem)
            })
            .unwrap_or(0)
    }
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub groups: Vec<DuplicateGroup>,
    pub unique: usize,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ScanProgress {
    pub found: usize,
    pub checked: usize,
    /// None during enumeration, then the number of files that need hashing.
    pub total: Option<usize>,
    pub path: PathBuf,
    pub groups: usize,
    /// Up to eight recent groups, represented by one path and the number of copies.
    pub recent: Vec<(PathBuf, usize)>,
}

const PHOTOS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif", "hif", "avif",
    "dng", "cr2", "cr3", "nef", "arw",
];
const VIDEOS: &[&str] = &[
    "mp4", "mov", "mkv", "avi", "wmv", "webm", "m4v", "mts", "m2ts", "mpg", "mpeg", "3gp", "flv",
    "ts",
];

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        extensions
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    })
}

pub fn is_photo(path: &Path) -> bool {
    has_extension(path, PHOTOS)
}

fn reserved_directory(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(LEGACY_ARCHIVE_DIR) || name.eq_ignore_ascii_case(JOURNAL_DIR)
}

#[cfg(windows)]
fn disk_or_share(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => true,
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            !server.is_empty()
                && server != "."
                && server != "?"
                && !share.is_empty()
                && !["IPC$", "pipe", "mailslot"]
                    .iter()
                    .any(|name| share.eq_ignore_ascii_case(name))
        }
        _ => false,
    }
}

fn dos_device_name(component: &OsStr) -> bool {
    // Win32 recognizes these names even with a file extension or space before the dot.
    let name = component.to_string_lossy();
    let base = name
        .split(['.', ':'])
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "NUL" | "CON" | "CONIN$" | "CONOUT$" | "PRN" | "AUX" | "CLOCK$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|port| {
            matches!(
                port,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

/// Check existing components without following links. Journal targets may not exist yet.
pub(crate) fn check_path(path: &Path) -> io::Result<()> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected an absolute path",
        ));
    }
    // A trashed file must never be treated as the copy to keep. Check explicit
    // scan roots and reviewed paths as well as the directories skipped by scan.
    #[cfg(target_os = "linux")]
    if crate::fsops::linux_trash::is_trash_path(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Trash is excluded from duplicate searches",
        ));
    }
    #[cfg(windows)]
    if !disk_or_share(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a drive or an SMB disk share",
        ));
    }
    #[cfg(windows)]
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::Normal(name) if dos_device_name(name)))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Windows device names are excluded",
        ));
    }
    // Inspect the parent before accessing its child, including when a junction
    // would otherwise cause a metadata lookup on an unrelated network share.
    let ancestors: Vec<_> = path.ancestors().collect();
    for ancestor in ancestors.into_iter().rev() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if is_link(&metadata) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Linked paths are skipped: {}", ancestor.display()),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "Scan canceled"));
    }
    Ok(())
}

/// Hash incrementally so that memory usage and cancellation latency do not grow with file size.
pub(crate) fn hash_stream(file: &mut impl Read, cancel: &AtomicBool) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        check_cancel(cancel)?;
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => hash.update(&buffer[..count]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    let mut hex = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(hex, "{byte:02X}").unwrap();
    }
    Ok(hex)
}

fn hash_candidate(candidate: &MediaFile, cancel: &AtomicBool) -> io::Result<String> {
    check_path(&candidate.path)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options.open(&candidate.path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_link(&meta) || meta.len() != candidate.size {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File changed during the scan",
        ));
    }
    hash_stream(&mut file, cancel)
}

/// Hash only equal-size candidates. Canceled scans return Interrupted and no actionable results.
pub fn scan(
    root: &Path,
    archive_name: &str,
    photos: bool,
    videos: bool,
    cancel: &AtomicBool,
    mut progress: impl FnMut(ScanProgress),
) -> io::Result<ScanResult> {
    check_cancel(cancel)?;
    let root = std::path::absolute(root)?;
    if !photos && !videos {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Select photos or videos",
        ));
    }
    check_archive_name(archive_name)?;
    check_path(&root)?;
    journal::check_media_folder(&root)?;
    let mut result = ScanResult::default();
    let mut status = ScanProgress::default();
    let mut next_update = Instant::now();
    let mut publish = |status: &mut ScanProgress, path: &Path, force: bool| {
        if force || Instant::now() >= next_update {
            status.path = path.to_owned();
            progress(status.clone());
            next_update = Instant::now() + Duration::from_millis(150);
        }
    };
    let mut by_size = BTreeMap::<u64, Vec<MediaFile>>::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        check_cancel(cancel)?;
        publish(&mut status, &folder, false);
        let entries = match check_path(&folder).and_then(|_| fs::read_dir(&folder)) {
            Ok(contents) => contents,
            Err(error) if folder == root => return Err(error),
            Err(error) => {
                result.issues.push(format!("{}: {error}", folder.display()));
                continue;
            }
        };
        let children_start = folders.len();
        let mut has_journal = false;
        for entry in entries {
            check_cancel(cancel)?;
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    result.issues.push(format!("{}: {error}", folder.display()));
                    continue;
                }
            };
            let path = entry.path();
            let name = entry.file_name();
            if name.eq_ignore_ascii_case(JOURNAL_DIR) {
                has_journal = true;
                continue;
            }
            publish(&mut status, &path, false);
            // DirEntry::metadata does not traverse symlinks.
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(error) => {
                    result.issues.push(format!("{}: {error}", path.display()));
                    continue;
                }
            };
            if is_link(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                #[cfg(target_os = "linux")]
                if crate::fsops::linux_trash::is_trash_path(&path) {
                    continue;
                }
                if !(reserved_directory(&name)
                    || (folder == root && same_name(&name, archive_name)))
                {
                    folders.push(path);
                }
                continue;
            }
            if !metadata.is_file()
                || !(photos && is_photo(&path) || videos && has_extension(&path, VIDEOS))
            {
                continue;
            }
            let size = metadata.len();
            if size == 0 {
                result
                    .issues
                    .push(format!("{}: Empty file (0 bytes)", path.display()));
                continue;
            }
            by_size
                .entry(size)
                .or_default()
                .push(MediaFile { path, size });
            status.found += 1;
        }
        // Look up the archive registry only when found during enumeration.
        // This avoids an extra round trip for every directory on a share.
        if has_journal {
            match journal::archive_folders(&folder) {
                Ok(archived) => {
                    let children = folders.split_off(children_start);
                    folders.extend(children.into_iter().filter(|path| {
                        !archived
                            .iter()
                            .any(|old| same_name(path.file_name().unwrap(), old))
                    }));
                }
                Err(error) if folder == root => return Err(error),
                Err(error) => {
                    result.issues.push(format!("{}: {error}", folder.display()));
                    folders.truncate(children_start);
                }
            }
        }
    }
    status.total = Some(
        by_size
            .values()
            .filter(|files| files.len() > 1)
            .map(Vec::len)
            .sum(),
    );
    publish(&mut status, Path::new(""), true);
    for candidates in by_size.into_values().rev() {
        check_cancel(cancel)?;
        if candidates.len() == 1 {
            result.unique += 1;
            continue;
        }
        let mut matches = HashMap::<String, Vec<MediaFile>>::new();
        for candidate in candidates {
            check_cancel(cancel)?;
            let first_candidate = status.checked == 0;
            publish(&mut status, &candidate.path, first_candidate);
            let hash = hash_candidate(&candidate, cancel);
            status.checked += 1;
            match hash {
                Ok(hash) => {
                    let copies = matches.entry(hash).or_default();
                    copies.push(candidate);
                    if copies.len() == 2 {
                        status.groups += 1;
                    }
                    if copies.len() >= 2 {
                        let first = &copies[0].path;
                        status.recent.retain(|(path, _)| path != first);
                        status.recent.insert(0, (first.clone(), copies.len()));
                        status.recent.truncate(8);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return Err(error),
                Err(error) => result
                    .issues
                    .push(format!("{}: {error}", candidate.path.display())),
            }
        }
        let previous = result.groups.len();
        for (hash, mut files) in matches {
            if files.len() == 1 {
                result.unique += 1;
            } else {
                files.sort_by_cached_key(|file| {
                    (
                        file.path.to_string_lossy().to_lowercase(),
                        file.path.clone(),
                    )
                });
                result.groups.push(DuplicateGroup { hash, files });
            }
        }
        // Size groups arrive largest first. Also make equally large groups deterministic.
        result.groups[previous..]
            .sort_by_cached_key(|group| group.files[0].path.to_string_lossy().to_lowercase());
    }
    publish(&mut status, Path::new(""), true);
    check_cancel(cancel)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_folder_is_one_valid_windows_name() {
        for bad in [
            "",
            ".",
            "..",
            r"elsewhere\copies",
            "../copies",
            r"C:\files",
            "photos:stream",
            "NUL",
            "CLOCK$.jpg",
            "Photos.",
            "Photos ",
            ".DupeHarbor-Journal",
            "a\nb",
        ] {
            assert!(validate_archive_name(bad).is_err(), "{bad:?}");
        }
        for good in [ARCHIVE_DIR, LEGACY_ARCHIVE_DIR, "2024", "Копии 旅行"] {
            assert!(validate_archive_name(good).is_ok(), "{good:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn restrict_windows_paths_to_drives_and_disk_shares() {
        for path in [
            r"C:\photos",
            r"\\?\C:\photos",
            r"\\nas4\photos",
            r"\\?\UNC\nas4\photos",
        ] {
            assert!(disk_or_share(Path::new(path)), "{path}");
        }
        for path in [
            r"\\.\pipe\images",
            r"\\?\GLOBALROOT\Device\example",
            r"\\nas4\IPC$",
            r"\\nas4\pipe\images",
        ] {
            assert!(!disk_or_share(Path::new(path)), "{path}");
            assert_eq!(
                check_path(Path::new(path)).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        for name in [
            "nul.jpg",
            "AuX .mp4",
            "conout$",
            "LPT1",
            "com².png",
            "foo/NUL.avi",
        ] {
            assert_eq!(
                check_path(&Path::new(r"C:\photos").join(name))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidInput
            );
        }
        for name in ["null.jpg", "Console.jpg", "com10.jpg", "lpt_image.png"] {
            assert!(!dos_device_name(OsStr::new(name)));
        }
    }

    #[test]
    fn scan_hashes_equal_sizes_and_keeps_ordered_content_matches() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::create_dir(root.join("album")).unwrap();
        fs::create_dir(root.join(ARCHIVE_DIR)).unwrap();
        fs::create_dir(root.join(LEGACY_ARCHIVE_DIR)).unwrap();
        fs::create_dir(root.join("album").join(JOURNAL_DIR)).unwrap();
        for (name, contents) in [
            ("000 Copy.JPG", &b"large photo"[..]),
            ("album/IMG.HIF", b"large photo"),
            ("not_equal.PNG", b"other photo"),
            ("alone.dng", b"only"),
            ("a.mp4", b"abc"),
            ("B.MOV", b"abc"),
            ("unrelated.txt", b"abc"),
            ("empty.tif", b""),
        ] {
            fs::write(root.join(name), contents).unwrap();
        }
        fs::write(root.join(ARCHIVE_DIR).join("stashed.jpg"), b"large photo").unwrap();
        fs::write(
            root.join(LEGACY_ARCHIVE_DIR).join("old-photo.jpg"),
            b"large photo",
        )
        .unwrap();
        fs::write(
            root.join("album").join(JOURNAL_DIR).join("stray.jpg"),
            b"large photo",
        )
        .unwrap();

        let mut progress = Vec::new();
        let cancel = AtomicBool::new(false);
        let all = scan(root, ARCHIVE_DIR, true, true, &cancel, |update| {
            progress.push(update)
        })
        .unwrap();
        assert_eq!(all.groups.len(), 2);
        assert_eq!(all.unique, 2);
        assert_eq!(all.issues.len(), 1);
        assert!(all.issues[0].contains("empty.tif"));
        assert_eq!(all.groups[0].files.len(), 2);
        assert_eq!(all.groups[0].files[0].path, root.join("000 Copy.JPG"));
        assert_eq!(all.groups[0].default_keeper(), 1);
        assert_eq!(all.groups[1].files[0].path, root.join("a.mp4"));
        assert_eq!(
            all.groups[1].hash,
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
        assert!(progress.first().unwrap().total.is_none());
        let last = progress.last().unwrap();
        assert_eq!(
            (last.found, last.checked, last.total, last.groups),
            (6, 5, Some(5), 2)
        );
        assert_eq!(last.recent.len(), 2);
        assert_eq!(
            scan(root, ARCHIVE_DIR, true, false, &cancel, |_| {})
                .unwrap()
                .groups
                .len(),
            1
        );
        let videos = scan(root, ARCHIVE_DIR, false, true, &cancel, |_| {}).unwrap();
        assert_eq!(videos.groups[0].files.len(), 2);
        assert_eq!(videos.unique, 0);
        assert!(videos.issues.is_empty());
        assert!(
            scan(
                &root.join(LEGACY_ARCHIVE_DIR),
                ARCHIVE_DIR,
                true,
                true,
                &cancel,
                |_| {}
            )
            .is_err()
        );
    }

    #[test]
    fn keeper_ignores_only_standalone_copy_in_filename() {
        let group = |names: &[&str]| DuplicateGroup {
            hash: String::new(),
            files: names
                .iter()
                .map(|name| MediaFile {
                    path: PathBuf::from(name),
                    size: 1,
                })
                .collect(),
        };
        assert_eq!(
            group(&["IMG (cOpY).heic", "Copy/IMG_001.heic"]).default_keeper(),
            1
        );
        assert_eq!(group(&["copy.AVI", "copycat.AVI"]).default_keeper(), 1);
        assert_eq!(
            group(&["IMG Copy.HEIF", "IMG_copy_1.HEIF"]).default_keeper(),
            1
        );
        assert_eq!(group(&["(Copy).jpg", "Copy - 2.jpg"]).default_keeper(), 0);
    }

    #[test]
    fn changed_candidate_is_reported_and_partial_scan_can_be_canceled() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::write(root.join("a.mp4"), b"abc").unwrap();
        fs::write(root.join("b.mp4"), b"abc").unwrap();
        let cancel = AtomicBool::new(false);
        let result = scan(root, ARCHIVE_DIR, false, true, &cancel, |update| {
            if update.total == Some(2) && update.checked == 0 && update.path.as_os_str().is_empty()
            {
                fs::write(root.join("b.mp4"), b"longer").unwrap();
            }
        })
        .unwrap();
        assert!(result.groups.is_empty());
        assert_eq!(result.unique, 1);
        assert_eq!(result.issues.len(), 1);
        assert!(result.issues[0].contains("b.mp4"));
        assert_eq!(
            scan(root, ARCHIVE_DIR, false, true, &cancel, |_| cancel
                .store(true, Ordering::Relaxed))
            .unwrap_err()
            .kind(),
            io::ErrorKind::Interrupted,
        );
    }

    #[test]
    fn hashing_checks_for_cancellation_between_reads() {
        struct CancelAfterRead<'a>(&'a AtomicBool);
        impl Read for CancelAfterRead<'_> {
            fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
                assert!(
                    !self.0.swap(true, Ordering::Relaxed),
                    "read after cancellation"
                );
                target[0] = b'A';
                Ok(1)
            }
        }
        let cancel = AtomicBool::new(false);
        assert_eq!(
            hash_stream(&mut CancelAfterRead(&cancel), &cancel)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn scan_skips_linked_folders_and_rejects_linked_roots() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let other = t.path().join("other");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&other).unwrap();
        fs::write(root.join("original.mov"), b"abc").unwrap();
        fs::write(other.join("external.mov"), b"abc").unwrap();
        let alias = root.join("alias");
        #[cfg(windows)]
        if let Err(err) = std::os::windows::fs::symlink_dir(&other, &alias) {
            // Windows requires developer mode or the symlink privilege.
            if err.raw_os_error() == Some(1314) {
                return;
            }
            panic!("could not create test link: {err}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&other, &alias).unwrap();
        let cancel = AtomicBool::new(false);
        let result = scan(&root, ARCHIVE_DIR, true, true, &cancel, |_| {}).unwrap();
        assert!(result.groups.is_empty());
        assert_eq!(result.unique, 1);
        assert!(scan(&alias, ARCHIVE_DIR, true, true, &cancel, |_| {}).is_err());
        assert!(check_path(&alias.join("future.jpg")).is_err());
    }
}
