//! Stage edits against an immutable 1541 snapshot. Slot identities always refer
//! to the source, even after an entry has moved or its name has changed.
use super::{
    Directory, DiskFormat, SECTOR_BYTES, audit_checkpoint, encode_field, extract_file,
    inspect::Report, writer,
};
use crate::{safe_write, safety};
use monkey_commander_domain::{remote, rename::validate_name};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const HEADER: usize = 357 * SECTOR_BYTES;
pub const LIMIT: usize = 64;
pub const STEPS: [&str; 4] = [
    "Recheck source and destination",
    "Build the working copy in staging",
    "Check directory, chains and free blocks",
    "Compare retained files and SHA-256 readback",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub slot: usize,
    pub name: String,
    pub kind: &'static str,
    pub blocks: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub label: String,
    pub id: String,
    pub rows: Vec<Entry>,
}
impl Version {
    pub fn free(&self) -> u16 {
        664 - self.rows.iter().map(|e| e.blocks).sum::<u16>()
    }
    pub fn first(&self) -> &str {
        self.rows.first().map_or("Empty directory", |r| &r.name)
    }
    pub fn index(&self, slot: usize) -> Option<usize> {
        self.rows.iter().position(|r| r.slot == slot)
    }
    fn from_directory(dir: &Directory) -> Self {
        Self {
            label: dir.title.clone(),
            id: dir.id.clone(),
            rows: dir
                .entries
                .iter()
                .map(|e| Entry {
                    slot: e.slot,
                    name: e.name.clone(),
                    kind: e.file_type,
                    blocks: e.blocks,
                })
                .collect(),
        }
    }
}
#[derive(Clone)]
pub enum Edit {
    Move(usize, usize),
    Rename(usize, String),
    Header(String, String),
    Scratch(usize),
}
#[derive(Clone)]
pub struct Draft {
    path: PathBuf,
    bytes: Arc<[u8]>,
    versions: Vec<(Version, String)>,
    position: usize,
}
fn checked(image: &[u8]) -> Result<Report, String> {
    if !matches!(image.len(), 174848 | 175531) {
        return Err("Editing requires a standard 35-track D64.".into());
    }
    let report = Report::read(DiskFormat::D64, image);
    let dir = report.directory.as_ref().map_err(Clone::clone)?;
    if let Some(problem) = report.not_checked.first() {
        return Err(format!("{problem}. Block ownership cannot be confirmed."));
    }
    if let Some(issue) = report.issues.first() {
        return Err(issue.message.clone());
    }
    if let Some(e) = dir
        .entries
        .iter()
        .find(|e| e.locked || !e.can_extract() || !matches!(e.file_type, "PRG" | "SEQ" | "USR"))
    {
        return Err(format!(
            "{} is locked or uses an unsupported file type. Keep this disk read-only.",
            e.name
        ));
    }
    // Stronger than a normal import: require canonical directory links,
    // exact sizes and ownership for every allocated sector.
    audit_checkpoint(image, dir).map_err(|e| e.replace("checkpoint", "D64"))?;
    Ok(report)
}

pub fn local_image(path: &Path) -> Result<(), String> {
    if DiskFormat::for_path(path) != Some(DiskFormat::D64) {
        return Err("Choose a standalone D64 on this PC.".into());
    }
    local_path(path)
}
pub(crate) fn local_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || remote::is_remote(path)
        || remote::is_d64_view(path)
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(
            "Choose a local PC folder. Copy remote or archived images to the PC first.".into(),
        );
    }
    #[cfg(windows)]
    {
        use crate::drives::{self, DriveKind};
        use std::path::Prefix;
        if path.components().any(|c| match c {
            Component::Prefix(p) => !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
            Component::Normal(n) => n.to_str().is_none_or(|s| validate_name(s).is_some()),
            _ => false,
        }) || !matches!(
            drives::kind(path.ancestors().last().unwrap()),
            DriveKind::Fixed | DriveKind::Removable | DriveKind::Ram
        ) {
            return Err("Choose a folder on a local PC drive.".into());
        }
    }
    safe_write::check_target(path).map_err(|e| e.to_string())
}
fn name(text: &str) -> Result<String, String> {
    let value = text.trim().to_ascii_uppercase();
    encode_field::<16>(&value, "Name")?;
    if !value
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b" ._+()!-".contains(&c))
    {
        return Err("Use letters, numbers, spaces or . _ + ( ) ! -.".into());
    }
    Ok(value)
}

impl Draft {
    pub fn open(path: &Path, bytes: Arc<[u8]>) -> Result<Self, String> {
        local_image(path)?;
        let report = checked(&bytes)?;
        let original = Version::from_directory(&report.directory?);
        Ok(Self {
            path: path.into(),
            bytes,
            versions: vec![(original, String::new())],
            position: 0,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn original(&self) -> &Version {
        &self.versions[0].0
    }
    pub fn current(&self) -> &Version {
        &self.versions[self.position].0
    }
    pub fn position(&self) -> usize {
        self.position
    }
    pub fn can_redo(&self) -> bool {
        self.position + 1 < self.versions.len()
    }
    pub fn history(&self) -> impl DoubleEndedIterator<Item = (usize, &str)> + ExactSizeIterator {
        self.versions[..=self.position]
            .iter()
            .enumerate()
            .skip(1)
            .map(|(n, (_, msg))| (n, msg.as_str()))
    }
    pub fn rewind(&mut self, n: usize) {
        self.position = n.min(self.versions.len() - 1)
    }
    pub fn reset(&mut self) {
        self.versions.truncate(1);
        self.position = 0
    }
    pub fn changed(&self) -> bool {
        self.current() != self.original()
    }
    fn stage(&self, edit: Edit) -> Result<(Version, String), String> {
        if self.position >= LIMIT {
            return Err("Undo a step or review the 64 staged changes first.".into());
        }
        let mut next = self.current().clone();
        let idx = |slot| {
            self.current()
                .index(slot)
                .ok_or("Select a directory entry first.")
        };
        let msg = match edit {
            Edit::Move(slot, to) => {
                let from = idx(slot)?;
                if to >= next.rows.len() || to == from {
                    return Err("Choose a different directory position.".into());
                }
                let row = next.rows.remove(from);
                let msg = format!("{} → #{}", row.name, to + 1);
                next.rows.insert(to, row);
                msg
            }
            Edit::Rename(slot, value) => {
                let i = idx(slot)?;
                let new = name(&value)?;
                if next
                    .rows
                    .iter()
                    .any(|r| r.slot != slot && r.name.eq_ignore_ascii_case(&new))
                {
                    return Err(
                        "That directory name is already in use. Choose a unique name.".into(),
                    );
                }
                let old = std::mem::replace(&mut next.rows[i].name, new.clone());
                format!("{old} → {new}")
            }
            Edit::Header(label, id) => {
                next.label = name(&label)?;
                if id.len() != 2 || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
                    return Err("Use exactly two letters or digits for the disk ID.".into());
                }
                next.id = id.to_ascii_uppercase();
                format!("Label & ID · {} / {}", next.label, next.id)
            }
            Edit::Scratch(slot) => {
                let row = next.rows.remove(idx(slot)?);
                format!("Scratch {}", row.name)
            }
        };
        if &next == self.current() {
            return Err("Change the value first.".into());
        }
        Ok((next, msg))
    }
    pub fn validate(&self, edit: Edit) -> Result<(), String> {
        self.stage(edit).map(|_| ())
    }
    pub fn apply(&mut self, edit: Edit) -> Result<(), String> {
        let next = self.stage(edit)?;
        self.position += 1;
        self.versions.truncate(self.position);
        self.versions.push(next);
        Ok(())
    }
    fn build(&self) -> Result<Vec<u8>, String> {
        let before = self.original();
        let after = self.current();
        let mut out = self.bytes.to_vec();
        if before.label != after.label {
            out[HEADER + 0x90..HEADER + 0xa0]
                .copy_from_slice(&encode_field::<16>(&after.label, "Disk label")?)
        }
        if before.id != after.id {
            out[HEADER + 0xa2..HEADER + 0xa4]
                .copy_from_slice(&encode_field::<2>(&after.id, "Disk ID")?)
        }
        let report = checked(&self.bytes)?;
        let mut rows = after.rows.iter();
        for old in &before.rows {
            let dest = old.slot * 32;
            if after.index(old.slot).is_none() {
                out[dest + 2] = 0;
                for sec in report.sectors.iter().filter(|s| s.owner == Some(old.slot)) {
                    writer::set_free(&mut out, (sec.track, sec.number), true);
                }
                continue;
            }
            // Follow directory chain order, leaving holes and the two bytes
            // containing the sector link at each physical slot untouched.
            let row = rows.next().ok_or("The draft order changed.")?;
            let src = row.slot * 32;
            out[dest + 2..dest + 32].copy_from_slice(&self.bytes[src + 2..src + 32]);
            if before.rows[before.index(row.slot).ok_or("Missing source entry.")?].name != row.name
            {
                out[dest + 5..dest + 21]
                    .copy_from_slice(&encode_field::<16>(&row.name, "Filename")?);
            }
        }
        Ok(out)
    }
    fn verify(&self, image: &[u8], dir: &Directory) -> Result<(), String> {
        let expected = self.current();
        if dir.title != expected.label
            || dir.id != expected.id
            || dir.free_blocks != Some(expected.free())
            || dir.entries.len() != expected.rows.len()
        {
            return Err("The staged directory or block count does not match the review.".into());
        }
        for (actual, row) in dir.entries.iter().zip(&expected.rows) {
            if actual.name != row.name
                || actual.file_type != row.kind
                || actual.blocks != row.blocks
                || extract_file(image, actual.slot)? != extract_file(&self.bytes, row.slot)?
            {
                return Err(format!("Verification failed for {}.", row.name));
            }
        }
        Ok(())
    }
    pub fn destination(&self, dir: &Path, filename: &str) -> Result<PathBuf, String> {
        if !self.changed() {
            return Err("There are no changes to save.".into());
        }
        if validate_name(filename).is_some()
            || filename.trim() != filename
            || Path::new(filename).file_name() != Some(filename.as_ref())
            || !filename.to_ascii_lowercase().ends_with(".d64")
            || filename.len() <= 4
        {
            return Err("Enter a new PC filename ending in .d64.".into());
        }
        let path = dir.join(filename);
        local_image(&path)?;
        safety::check_file(&path, false)?;
        if path == self.path {
            return Err("That is the original image. Give the copy a different name.".into());
        }
        if path.try_exists().map_err(|e| e.to_string())? {
            return Err("This name is already taken. Existing images cannot be replaced.".into());
        }
        if !dir.is_dir() {
            return Err("Choose an existing PC folder.".into());
        }
        Ok(path)
    }
    fn source(&self) -> Result<File, String> {
        lock_source(&self.path, &self.bytes)
    }
}
pub(super) fn lock_source(path: &Path, bytes: &[u8]) -> Result<File, String> {
    local_image(path)?;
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
    let file = opts
        .open(path)
        .map_err(|e| format!("Cannot recheck the source. {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    if !meta.is_file()
        || crate::stdfs::is_link(&meta)
        || meta.len() != bytes.len() as u64
        || (&file).take(meta.len() + 1).read_to_end(&mut data).is_err()
        || data != bytes
    {
        return Err("The source changed after you opened it. Reopen the image and review its new directory.".into());
    }
    Ok(file)
}
impl Draft {
    pub fn recheck(&self) -> Result<(), String> {
        self.source().map(drop)
    }
    pub fn save(
        &self,
        folder: &Path,
        filename: &str,
        stop: &AtomicBool,
        step: impl Fn(usize),
    ) -> Result<PathBuf, String> {
        let poll = || {
            if stop.load(Ordering::Acquire) {
                Err(io::Error::other("Cancelled. No image saved."))
            } else {
                Ok(())
            }
        };
        step(0);
        let target = self.destination(folder, filename)?;
        let _guard = self.source()?;
        step(1);
        let bytes = self.build()?;
        let hash = Sha256::digest(&bytes);
        safe_write::create_staged_checked(
            &target,
            |file, _| {
                poll()?;
                file.write_all(&bytes)?;
                file.sync_all()?;
                step(2);
                poll()?;
                file.rewind()?;
                let mut readback = Vec::new();
                file.take(bytes.len() as u64 + 1)
                    .read_to_end(&mut readback)?;
                let dir = checked(&readback)
                    .and_then(|r| r.directory)
                    .map_err(io::Error::other)?;
                step(3);
                self.verify(&readback, &dir).map_err(io::Error::other)?;
                if Sha256::digest(&readback) != hash {
                    return Err(io::Error::other("SHA-256 readback mismatch."));
                }
                Ok(())
            },
            || {
                self.recheck().map_err(io::Error::other)?;
                self.destination(folder, filename)
                    .map_err(io::Error::other)?;
                poll()
            },
        )
        .map_err(|e| e.to_string())?;
        Ok(target)
    }
}

#[cfg(test)]
mod tests;
