//! The commit point is one immutable manifest. Blobs from a stopped job
//! may be reused by a later verified run but do not appear as a backup.
use super::*;
use crate::safe_write::{check_target, write_staged_checked};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    path::Component,
};

const MAX_MANIFEST: u64 = 64 * 1024 * 1024;
const MANIFESTS: &str = "snapshots";
const OBJECTS: &str = "objects";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub hash: String,
    pub config: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback_for: Option<String>,
}

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'A'..=b'F'))
}

impl Entry {
    fn validate(&self) -> Result<(), String> {
        if !digest(&self.hash) || self.rollback_for.as_deref().is_some_and(|h| !digest(h)) {
            return Err("Invalid SHA-256 in backup manifest.".into());
        }
        if self.config {
            if self.path != PROFILE || self.rollback_for.is_some() || self.size > 2 * 1024 * 1024 {
                return Err("Invalid configuration entry.".into());
            }
        } else {
            validate_path(&self.path)?;
            if self.path.matches('/').count() < 2 || self.path.split('/').any(sensitive) {
                return Err("Invalid or protected file in backup.".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    #[serde(skip)]
    pub path: PathBuf,
    pub device: String,
    pub id: String,
    pub date: String,
    pub files: Vec<Entry>,
    pub rollback: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    snapshot: Snapshot,
}

pub(super) fn validate_local(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || remote::is_remote(path)
        || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return Err("Choose an absolute folder on the PC without parent references.".into());
    }
    #[cfg(windows)]
    if path.components().any(|c| match c {
        Component::Prefix(p) => !matches!(
            p.kind(),
            std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
        ),
        Component::Normal(n) => n.to_str().is_none_or(|part| validate_name(part).is_some()),
        _ => false,
    }) {
        return Err("Choose a local drive and a valid Windows path.".into());
    }
    check_target(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) fn file_reader(path: &Path) -> Result<File, String> {
    validate_local(path)?;
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() || crate::stdfs::is_link(&meta) {
        return Err("Expected a regular backup file.".into());
    }
    let mut opts = File::options();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        opts.share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = opts
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let opened = f.metadata().map_err(|e| e.to_string())?;
    if !opened.is_file() || crate::stdfs::is_link(&opened) {
        return Err("The backup file changed.".into());
    }
    Ok(f)
}

fn object_path(root: &Path, f: &Entry) -> Result<PathBuf, String> {
    f.validate()?;
    let path = root.join(OBJECTS).join(&f.hash);
    validate_local(&path)?;
    Ok(path)
}

pub(super) fn verify_object(root: &Path, f: &Entry, cancel: &AtomicBool) -> Result<(), String> {
    check_cancel(cancel)?;
    let path = object_path(root, f)?;
    let mut reader =
        file_reader(&path).map_err(|e| format!("Cannot read backup of {}: {e}", f.path))?;
    if reader.metadata().map_err(|e| e.to_string())?.len() != f.size
        || hash_stream(&mut reader, cancel).map_err(|e| e.to_string())? != f.hash
    {
        return Err(format!(
            "SHA-256 verification failed for {}. Keep the original backup and use another destination.",
            f.path
        ));
    }
    if f.config {
        crate::ultimate::configuration::Snapshot::load(&path)?;
    }
    Ok(())
}

// Validate the logical filename as well as the digest filename. This keeps
// disk protection effective even though objects have no file extension.
pub(super) fn check_write(root: &Path, f: &Entry) -> Result<(), String> {
    let path = object_path(root, f)?;
    safety::check_file(&root.join(f.path.trim_start_matches('/')), false)?;
    safety::check_file(&path, false)
}

struct Mirror<'a, R> {
    stream: R,
    output: Option<&'a mut File>,
    seen: u64,
}
impl<R: Read> Read for Mirror<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.stream.read(buf)?;
        if let Some(file) = self.output.as_deref_mut() {
            file.write_all(&buf[..n])?;
        }
        self.seen += n as u64;
        Ok(n)
    }
}

/// Stream exactly the reviewed byte count and hash. The staging file is
/// never published if the source changed or the operation was cancelled.
pub(super) fn store_object(
    root: &Path,
    f: &Entry,
    reader: impl Read,
    cancel: &AtomicBool,
) -> Result<(), String> {
    check_cancel(cancel)?;
    check_write(root, f)?;
    let path = object_path(root, f)?;
    let consume = |out: Option<&mut File>| -> io::Result<()> {
        let mut source = Mirror {
            stream: reader.take(f.size.saturating_add(1)),
            output: out,
            seen: 0,
        };
        let actual = hash_stream(&mut source, cancel)?;
        if source.seen != f.size || actual != f.hash {
            return Err(io::Error::other(
                "The source changed. Review the files again.",
            ));
        }
        Ok(())
    };
    if path.try_exists().map_err(|e| e.to_string())? {
        consume(None).map_err(|e| format!("{}: {e}", f.path))?;
    } else {
        write_staged_checked(
            &path,
            false,
            |file, _| {
                consume(Some(file))?;
                file.sync_all()?;
                file.rewind()?;
                if hash_stream(file, cancel)? != f.hash {
                    return Err(io::Error::other("Staged backup failed verification."));
                }
                Ok(())
            },
            || {
                check_cancel(cancel)
                    .and_then(|_| check_write(root, f))
                    .map_err(io::Error::other)
            },
        )
        .map_err(|e| format!("{}: {e}", f.path))?;
    }
    verify_object(root, f, cancel)
}

impl Snapshot {
    pub fn root(&self) -> &Path {
        self.path
            .parent()
            .and_then(Path::parent)
            .unwrap_or(Path::new(""))
    }
    pub fn object(&self, index: usize) -> Result<PathBuf, String> {
        object_path(
            self.root(),
            self.files.get(index).ok_or("Unknown backup entry.")?,
        )
    }
    fn validate(&self) -> Result<(), String> {
        if !valid_text(&self.device)
            || !valid_text(&self.id)
            || DateTime::parse_from_rfc3339(&self.date).is_err()
            || self.files.is_empty()
            || self.files.len() > MAX_ITEMS
        {
            return Err("Invalid or empty backup manifest.".into());
        }
        let mut paths = HashSet::new();
        let mut total = 0u64;
        for file in &self.files {
            file.validate()?;
            total = total
                .checked_add(file.size)
                .ok_or("Backup size exceeds supported range.")?;
            if !paths.insert(file.path.to_uppercase())
                || file.rollback_for.is_some() != self.rollback
            {
                return Err("Conflicting files or rollback records in the manifest.".into());
            }
        }
        for path in &paths {
            let mut part = path.as_str();
            while let Some((parent, _)) = part.rsplit_once('/') {
                if paths.contains(parent) {
                    return Err("A file conflicts with a parent folder.".into());
                }
                part = parent;
            }
        }
        Ok(())
    }
    pub fn verify(&self, cancel: &AtomicBool) -> Result<(), String> {
        check_cancel(cancel)?;
        if load(&self.path)? != *self {
            return Err("The backup manifest changed. Open it again.".into());
        }
        for file in &self.files {
            verify_object(self.root(), file, cancel)?;
        }
        Ok(())
    }
}

fn filename(date: &str, hash: &str) -> String {
    format!("mc-{}-{hash}.json", date.replace([':', '.'], ""))
}

pub fn load(path: &Path) -> Result<Snapshot, String> {
    if path.parent().and_then(Path::file_name) != Some(MANIFESTS.as_ref()) {
        return Err("Open a manifest from the snapshots folder.".into());
    }
    let mut bytes = Vec::new();
    file_reader(path)?
        .take(MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err("Backup manifest is too large.".into());
    }
    let digest =
        hash_stream(&mut bytes.as_slice(), &AtomicBool::new(false)).map_err(|e| e.to_string())?;
    let Manifest {
        version,
        mut snapshot,
    } = serde_json::from_slice(&bytes).map_err(|e| format!("Invalid backup manifest: {e}"))?;
    if version != 1 || path.file_name() != Some(filename(&snapshot.date, &digest).as_ref()) {
        return Err("Unknown format or damaged backup manifest.".into());
    }
    snapshot.path = path.to_owned();
    snapshot.validate()?;
    Ok(snapshot)
}

pub fn list_checked(root: &Path) -> Result<(Vec<Snapshot>, usize), String> {
    let dir = root.join(MANIFESTS);
    validate_local(&dir)?;
    let mut result = Vec::new();
    let mut invalid = 0;
    if !dir.try_exists().map_err(|e| e.to_string())? {
        return Ok((result, 0));
    }
    for child in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let child = child.map_err(|e| e.to_string())?;
        if child
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with("mc-") && n.ends_with(".json"))
        {
            match load(&child.path()) {
                Ok(snapshot) => result.push(snapshot),
                Err(_) => invalid += 1,
            }
        }
    }
    result.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.path.cmp(&a.path)));
    Ok((result, invalid))
}
pub fn list(root: &Path) -> Result<Vec<Snapshot>, String> {
    let (result, invalid) = list_checked(root)?;
    if result.is_empty() && invalid != 0 {
        return Err("No valid backup manifests were found.".into());
    }
    Ok(result)
}

pub(super) fn publish(
    root: &Path,
    device: &Device,
    files: Vec<Entry>,
    rollback: bool,
    cancel: &AtomicBool,
) -> Result<Snapshot, String> {
    let snapshot = Snapshot {
        path: PathBuf::new(),
        device: device.name.clone(),
        id: device.id.clone(),
        date: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
        files,
        rollback,
    };
    snapshot.validate()?;
    for (i, f) in snapshot.files.iter().enumerate() {
        device.pc_step("Verifying PC files", f, root, i, snapshot.files.len());
        check_write(root, f)?;
        verify_object(root, f, cancel)?;
    }
    device.monitor.update(
        "Saving verified backup",
        "",
        0,
        0,
        Some((root.to_owned(), None)),
    );
    device.probe(rollback)?;
    let manifest = Manifest {
        version: 1,
        snapshot,
    };
    let data = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_MANIFEST {
        return Err("Backup manifest exceeds 64 MiB.".into());
    }
    let hash = hash_stream(&mut data.as_slice(), cancel).map_err(|e| e.to_string())?;
    let path = root
        .join(MANIFESTS)
        .join(filename(&manifest.snapshot.date, &hash));
    validate_local(&path)?;
    check_cancel(cancel)?;
    safety::check_file(&path, false)?;
    write_staged_checked(
        &path,
        false,
        |file, _| {
            file.write_all(&data)?;
            file.sync_all()?;
            file.rewind()?;
            if hash_stream(file, cancel)? != hash {
                return Err(io::Error::other("Manifest verification failed."));
            }
            Ok(())
        },
        || {
            check_cancel(cancel)
                .and_then(|_| device.check())
                .and_then(|_| safety::check_file(&path, false))
                .map_err(io::Error::other)
        },
    )
    .map_err(|e| e.to_string())?;
    load(&path)
}
