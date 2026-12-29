//! Read-only Commodore Lynx archives. Never execute the BASIC stub or treat an
//! entry as a path. A review is tied to the complete file we actually parsed.
use crate::{
    d64::{editor::local_path, petscii},
    safe_write, safety,
};
use monkey_commander_domain::rename::validate_name;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const BLOCK: usize = 254;
const LIMIT: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;
type Result<T> = std::result::Result<T, String>;

#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub kind: &'static str,
    pub filename: String,
    range: Range<usize>,
}
impl Entry {
    pub fn size(&self) -> usize {
        self.range.len()
    }
}
#[derive(Debug)]
pub struct Archive {
    path: PathBuf,
    bytes: Vec<u8>,
    entries: Vec<Entry>,
    issue: Option<String>,
}

pub fn matches(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("lnx"))
}
pub fn local_folder(path: &Path) -> Result<()> {
    local_path(path)?;
    if !path.is_dir() {
        return Err("Choose an existing folder on this PC.".into());
    }
    Ok(())
}
fn read(path: &Path) -> Result<(File, Vec<u8>)> {
    if !matches(path) {
        return Err("Choose a local .lnx archive.".into());
    }
    local_path(path).map_err(
        |_| "Open a local .lnx file on this PC. Copy remote archives to a local folder first.",
    )?;
    if !path.is_file() {
        return Err("The local archive is no longer available.".into());
    }
    let mut opts = File::options();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    let mut file = opts.open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT {
        return Err("This archive exceeds the 16 MiB limit.".into());
    }
    Ok((file, bytes))
}
fn field<'a>(data: &mut &'a [u8]) -> Result<&'a [u8]> {
    let end = data
        .iter()
        .position(|b| *b == 13)
        .ok_or("Incomplete LNX directory. A field is missing.")?;
    let (line, rest) = data.split_at(end);
    *data = &rest[1..];
    Ok(line)
}
fn number(data: &[u8], max: usize, what: &str) -> Result<usize> {
    let input = data.trim_ascii();
    std::str::from_utf8(input)
        .ok()
        .filter(|_| input.iter().all(u8::is_ascii_digit))
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=max).contains(n))
        .ok_or_else(|| format!("Invalid LNX {what}. Expected 1 to {max}."))
}
fn pc_name(name: &str, kind: &str, index: usize) -> String {
    let safe = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let stem = safe.trim_matches([' ', '.']);
    let stem = if validate_name(stem).is_some() {
        format!("Entry {index}")
    } else {
        stem.to_owned()
    };
    format!("{stem}.{}", kind.to_ascii_lowercase())
}

impl Archive {
    pub fn open(path: &Path) -> Result<Arc<Self>> {
        let (_, bytes) = read(path)?;
        Self::parse(path.to_owned(), bytes).map(Arc::new)
    }
    fn parse(path: PathBuf, bytes: Vec<u8>) -> Result<Self> {
        // Variable length BASIC loader, followed by the directory block count
        // and signature. Search only the first block for the BASIC terminator.
        let head = &bytes[..bytes.len().min(BLOCK)];
        let start = head
            .windows(4)
            .position(|s| s == b"\0\0\0\r")
            .map(|i| i + 4)
            .ok_or("Unrecognized LNX header. Choose a complete Commodore Lynx archive.")?;
        let mut first = &head[start..];
        let header = field(&mut first)?.trim_ascii();
        let end = header
            .iter()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(header.len());
        if !header[end..]
            .windows(4)
            .any(|s| s.eq_ignore_ascii_case(b"lynx"))
        {
            return Err("Missing LYNX signature. This archive type is unsupported.".into());
        }
        let mut offset = number(&header[..end], LIMIT / BLOCK, "directory block count")? * BLOCK;
        let mut directory = bytes
            .get(head.len() - first.len()..offset)
            .ok_or("Incomplete LNX directory.")?;
        let count = number(field(&mut directory)?, MAX_ENTRIES, "file count")?;
        let mut entries = Vec::with_capacity(count);
        let mut issue = None;
        for index in 1..=count {
            let raw = field(&mut directory)?;
            if raw.is_empty() || raw.len() > 16 {
                return Err(format!("Invalid LNX filename at entry {index}."));
            }
            let name = petscii(raw);
            let blocks = number(field(&mut directory)?, LIMIT / BLOCK, "file block count")?;
            let kind = match field(&mut directory)?.trim_ascii() {
                b"P" => "PRG",
                b"S" => "SEQ",
                _ => {
                    return Err(format!(
                        "Entry {index} ({name}) uses an unsupported type. Open a PRG/SEQ archive."
                    ));
                }
            };
            // Commodore's terminal sector link encodes payload length + 1.
            // The next member always begins on a 254-byte boundary.
            let last = number(field(&mut directory)?, 255, "last-block marker")?;
            let size = (blocks - 1) * BLOCK + last - 1;
            if kind == "PRG" && size < 2 {
                return Err(format!("Entry {index} has no complete PRG load address."));
            }
            let range = offset..offset + size;
            if range.end > bytes.len() && issue.is_none() {
                issue = Some(format!(
                    "Incomplete archive. Entry {index} ({name}) ends early. Only the directory can be shown."
                ));
            }
            let filename = pc_name(&name, kind, index);
            entries.push(Entry {
                name,
                kind,
                filename,
                range,
            });
            offset = offset
                .checked_add(blocks * BLOCK)
                .filter(|n| *n <= LIMIT + BLOCK)
                .ok_or("LNX data exceeds the 16 MiB limit.")?;
        }
        if bytes.len() > offset {
            return Err(
                "Unexpected data after the last LNX block. Check this archive before copying."
                    .into(),
            );
        }
        Ok(Self {
            path,
            bytes,
            entries,
            issue,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn issue(&self) -> Option<&str> {
        self.issue.as_deref()
    }
    pub fn data(&self, index: usize) -> Option<&[u8]> {
        if self.issue.is_some() {
            return None;
        }
        self.bytes.get(self.entries.get(index)?.range.clone())
    }
    fn recheck(&self) -> Result<File> {
        let (guard, current) = read(&self.path)?;
        if self.bytes != current {
            return Err("The archive changed. Reopen it and review the files again.".into());
        }
        Ok(guard)
    }
    pub fn review(
        self: &Arc<Self>,
        dest: &Path,
        selection: &[usize],
        skip_existing: bool,
    ) -> Result<Plan> {
        if let Some(issue) = self.issue() {
            return Err(issue.to_owned());
        }
        local_folder(dest)?;
        if selection.is_empty() {
            return Err("Select at least one file.".into());
        }
        let mut seen = HashSet::new();
        let mut taken = HashSet::new();
        let mut rows = Vec::new();
        for &index in selection {
            let entry = self
                .entries
                .get(index)
                .ok_or("Invalid archive selection.")?;
            if !seen.insert(index) {
                return Err("Duplicate archive selection.".into());
            }
            let mut filename = entry.filename.clone();
            let stem = filename[..filename.len() - 4].to_owned();
            let mut next = 2;
            let mut skip = false;
            loop {
                let target = dest.join(&filename);
                if validate_name(&filename).is_some() || target.parent() != Some(dest) {
                    return Err("Unsafe PC filename.".into());
                }
                let key = filename.to_lowercase();
                if !taken.contains(&key) && !exists(&target)? {
                    taken.insert(key);
                    break;
                }
                if skip_existing {
                    skip = true;
                    break;
                }
                if next > 10000 {
                    return Err("Too many duplicate names. Choose a different folder.".into());
                }
                filename = format!("{stem} ({next}).{}", entry.kind.to_ascii_lowercase());
                next += 1;
            }
            rows.push(Row {
                index,
                conflict: skip || filename != entry.filename,
                filename,
                skip,
            });
        }
        Ok(Plan {
            source: self.clone(),
            dest: dest.to_owned(),
            rows,
        })
    }
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}
#[derive(Debug)]
pub struct Row {
    pub index: usize,
    pub filename: String,
    pub conflict: bool,
    pub skip: bool,
}
#[derive(Debug)]
pub struct Plan {
    source: Arc<Archive>,
    dest: PathBuf,
    rows: Vec<Row>,
}
#[derive(Default, Debug)]
pub struct Outcome {
    pub saved: Vec<String>,
    pub error: Option<String>,
}
fn poll(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err("Copy cancelled.".into());
    }
    Ok(())
}
fn check_new(path: &Path) -> Result<()> {
    safety::check_file(path, false)?;
    safe_write::check_target(path).map_err(|e| e.to_string())?;
    if exists(path)? {
        return Err(format!(
            "{} appeared after review. Review the destination again.",
            path.display()
        ));
    }
    Ok(())
}
fn stage(folder: &Path, bytes: &[u8], stop: &AtomicBool) -> Result<tempfile::NamedTempFile> {
    let mut temp = safe_write::staging_file(folder, true).map_err(|e| e.to_string())?;
    let file = temp.as_file_mut();
    let mut expected = Sha256::new();
    for chunk in bytes.chunks(65536) {
        poll(stop)?;
        file.write_all(chunk).map_err(|e| e.to_string())?;
        expected.update(chunk);
    }
    file.sync_all()
        .and_then(|()| file.rewind())
        .map_err(|e| e.to_string())?;
    let mut actual = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        poll(stop)?;
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        actual.update(&buffer[..n]);
    }
    if expected.finalize() != actual.finalize() {
        return Err("SHA-256 readback mismatch.".into());
    }
    Ok(temp)
}
impl Plan {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn ready(&self) -> usize {
        self.rows.iter().filter(|r| !r.skip).count()
    }
    pub fn extract(&self, stop: &AtomicBool, mut progress: impl FnMut(usize, &str)) -> Outcome {
        let mut saved = Vec::new();
        let result = self.run(stop, &mut progress, &mut saved);
        Outcome {
            saved,
            error: result.err(),
        }
    }
    fn run(
        &self,
        stop: &AtomicBool,
        progress: &mut impl FnMut(usize, &str),
        saved: &mut Vec<String>,
    ) -> Result<()> {
        poll(stop)?;
        if self.ready() == 0 {
            return Err("All files would be skipped.".into());
        }
        let _source = self.source.recheck()?;
        local_folder(&self.dest)?;
        let mut staged = Vec::new();
        for row in self.rows.iter().filter(|r| !r.skip) {
            poll(stop)?;
            let target = self.dest.join(&row.filename);
            check_new(&target)?;
            progress(staged.len(), &row.filename);
            let bytes = self.source.data(row.index).ok_or("Missing entry data.")?;
            let temp =
                stage(&self.dest, bytes, stop).map_err(|e| format!("{} — {e}", row.filename))?;
            staged.push((target, temp, &row.filename));
        }
        progress(staged.len(), "Saving verified files");
        poll(stop)?;
        let _final_check = self.source.recheck()?;
        local_folder(&self.dest)?;
        for (path, _, _) in &staged {
            check_new(path)?
        }
        for (target, temp, name) in staged {
            poll(stop)?;
            check_new(&target)?;
            temp.persist_noclobber(&target)
                .map_err(|e| format!("{name} — {}", e.error))?;
            saved.push(name.clone());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
