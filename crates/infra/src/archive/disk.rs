//! D64, D71 and D81 images presented as flat folders. Disk names are PETSCII and
//! need not be unique or valid filenames on the destination filesystem.
use super::{Entry, Meta, Reporter, missing};
use crate::d64::{self, DirectoryEntry};
use monkey_commander_domain::{rename::validate_name, trf};
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn interrupted(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn invalid(detail: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail)
}

fn safe_name(entry: &DirectoryEntry) -> (String, String) {
    let extension = match entry.file_type {
        "PRG" => "prg",
        "SEQ" => "seq",
        "USR" => "usr",
        "REL" => "rel",
        "DEL" => "del",
        _ => "cbm",
    };
    let replaced: String = entry
        .name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = replaced.trim_matches(['.', ' ']);
    let stem = cleaned
        .rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case(extension))
        .map_or(cleaned, |(stem, _)| stem)
        .trim_end_matches(['.', ' ']);
    let mut stem = if stem.is_empty() {
        "unnamed".to_owned()
    } else {
        stem.to_owned()
    };
    if validate_name(&format!("{stem}.{extension}")).is_some() {
        stem.insert(0, '_');
    }
    (stem, extension.into())
}

pub(crate) struct Image {
    format: d64::DiskFormat,
    data: Vec<u8>,
    entries: Vec<(String, DirectoryEntry)>,
}

/// One parsed FTP image per worker. This covers the usual multi-file selection
/// and bounds memory even if a caller supplies paths from many different disks.
#[derive(Default)]
pub(crate) struct RemoteImages(Option<(PathBuf, Arc<Image>)>);

impl RemoteImages {
    pub(crate) fn member(
        &mut self,
        path: &Path,
        cancel: &AtomicBool,
    ) -> io::Result<Option<(Arc<Image>, PathBuf)>> {
        let Some((source, member)) = monkey_commander_domain::remote::d64_parts(path) else {
            return Ok(None);
        };
        if member.as_os_str().is_empty() {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        if self
            .0
            .as_ref()
            .is_none_or(|(current, _)| current != &source)
        {
            let image = Image::open(&source, cancel)?;
            self.0 = Some((source, Arc::new(image)));
        }
        Ok(Some((Arc::clone(&self.0.as_ref().unwrap().1), member)))
    }
}

impl Image {
    pub(crate) fn open(path: &Path, cancel: &AtomicBool) -> io::Result<Self> {
        interrupted(cancel)?;
        let remote = monkey_commander_domain::remote::is_remote(path);
        let format = d64::DiskFormat::for_path(path).ok_or_else(missing)?;
        let max = format.max_bytes();
        let (data, reported) = if remote {
            crate::xfer::read_limited(path, max + 1)?
        } else {
            super::read(path, max + 1, false, cancel)?
        };
        interrupted(cancel)?;
        if data.len() > max || reported > max as u64 {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        if reported != data.len() as u64 && !(remote && reported == 0) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let directory = format.directory(&data).map_err(invalid)?;
        let mut used = HashSet::new();
        let mut counters = HashMap::<(String, String), usize>::new();
        let mut entries = Vec::with_capacity(directory.entries.len());
        for entry in directory.entries {
            interrupted(cancel)?;
            let (stem, extension) = safe_name(&entry);
            let mut name = format!("{stem}.{extension}");
            if !used.insert(name.to_lowercase()) {
                let next = counters
                    .entry((stem.to_lowercase(), extension.clone()))
                    .or_insert(2);
                loop {
                    name = format!("{stem} ({}).{extension}", *next);
                    *next += 1;
                    if used.insert(name.to_lowercase()) {
                        break;
                    }
                }
            }
            entries.push((name, entry));
        }
        Ok(Self { format, data, entries })
    }

    fn member(&self, path: &Path) -> io::Result<&DirectoryEntry> {
        self.entries
            .iter()
            .find(|(name, _)| Path::new(name) == path)
            .map(|(_, entry)| entry)
            .ok_or_else(missing)
    }

    pub(crate) fn size(&self, member: &Path) -> io::Result<u64> {
        Ok(self.member(member)?.data_size.unwrap_or(0))
    }

    pub(crate) fn extract(&self, member: &Path) -> io::Result<Vec<u8>> {
        self.format.extract_file(&self.data, self.member(member)?.slot).map_err(invalid)
    }
}

/// Resolve the browser's sanitized, disambiguated filename against the same
/// snapshot that will be mounted. Never fall back to the first program.
pub fn disk_program(path: &Path) -> io::Result<(PathBuf, Arc<[u8]>, usize)> {
    let (archive, member) = super::location(path).ok_or_else(missing)?;
    let (image, member) = super::disk_location(&archive, &member)?.ok_or_else(missing)?;
    let disk = Image::open(&image, &AtomicBool::new(false))?;
    let entry = disk.member(&member)?;
    if !entry.runnable_prg() {
        return Err(invalid("The selected disk entry is not a readable PRG.".into()));
    }
    let slot = entry.slot;
    Ok((image, disk.data.into(), slot))
}

fn metadata(entry: &DirectoryEntry) -> Meta {
    Meta {
        size: entry.data_size.unwrap_or(0),
        attributes: Some("R".into()),
        ..Meta::default()
    }
}

pub(super) fn list(image: &Path, folder: &Path, cancel: &AtomicBool) -> io::Result<Vec<Entry>> {
    let disk = Image::open(image, cancel)?;
    Ok(disk
        .entries
        .into_iter()
        .map(|(name, entry)| {
            let mut row = Entry::item(name.clone(), &name, folder.join(&name), metadata(&entry));
            let kind = if entry.data_size.is_some() {
                format!("C64 {}", entry.file_type)
            } else {
                trf!(
                    "C64 {} · недоступно",
                    "C64 {} · unavailable",
                    entry.file_type
                )
            };
            row.type_name = kind.into();
            row
        })
        .collect())
}

pub(super) fn stat(image: &Path, member: &Path) -> io::Result<Meta> {
    let disk = Image::open(image, &AtomicBool::new(false))?;
    disk.member(member).map(metadata)
}

pub(super) fn extract(image: &Path, member: &Path, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
    let disk = Image::open(image, cancel)?;
    interrupted(cancel)?;
    disk.extract(member)
}

pub(super) fn extract_to(
    image: &Path,
    member: &Path,
    dest: &Path,
    overwrite: bool,
    rep: &mut Reporter,
) -> io::Result<()> {
    rep.check()?;
    rep.current = member.display().to_string();
    // Finish checking the source before opening a destination, even on overwrite.
    let data = extract(image, member, &rep.cancel)?;
    crate::safe_write::check_target(dest)?;
    if !overwrite && dest.try_exists()? {
        rep.skipped += 1;
    } else {
        let result = crate::safe_write::write_staged(dest, overwrite, |output, _| {
            rep.check()?;
            output.write_all(&data)?;
            rep.check()
        });
        if !overwrite
            && result
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists)
        {
            rep.skipped += 1;
        } else {
            result?;
        }
    }
    rep.done += data.len() as u64;
    rep.tick(false);
    Ok(())
}
