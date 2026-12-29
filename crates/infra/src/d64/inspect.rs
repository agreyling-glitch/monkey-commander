//! Diagnostics over immutable snapshots. No filesystem, drive or repair operations.
use super::*;
use std::collections::{BTreeMap, HashSet};

const HEADER: usize = 17 * 21;
const N: usize = 683;
const END: usize = N * SECTOR_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Directory,
    Chains,
    Allocation,
    Media,
}

pub struct Issue {
    pub area: Area,
    pub index: Option<usize>,
    pub message: String,
}

pub struct Sector {
    pub track: u8,
    pub number: u8,
    pub free: bool,
    pub system: bool,
    pub owner: Option<usize>,
    pub problem: bool,
}

pub struct Report {
    pub directory: Result<Directory, String>,
    pub issues: Vec<Issue>,
    /// A special layout limits coverage without implying a damaged sector.
    pub not_checked: Vec<String>,
    /// Empty for directory-only inspections.
    pub sectors: Vec<Sector>,
    uncertain: HashSet<usize>,
    // Revisited sector -> the sector containing the backward link.
    loop_sources: BTreeMap<usize, usize>,
    complete: bool,
}

fn block(data: &[u8], index: usize) -> &[u8] {
    &data[index * SECTOR_BYTES..(index + 1) * SECTOR_BYTES]
}

/// The normal viewer can recover a partial directory. A catalogue needs all
/// of it, even when the unreadable sector happens to contain no entries.
pub fn catalogue(format: DiskFormat, bytes: &[u8]) -> Result<Directory, String> {
    let dir = format.directory(bytes)?;
    if directory_error(format, bytes, dir.tracks) {
        return Err("Directory has a recorded read error. Entries may be missing.".into());
    }
    Ok(dir)
}

fn directory_error(format: DiskFormat, bytes: &[u8], tracks: u8) -> bool {
    let (count, root, first) = match format {
        DiskFormat::D64 => (N + usize::from(tracks - 35) * 17, 18, 1),
        DiskFormat::D71 => (1366, 18, 1),
        DiskFormat::D81 => (3200, 40, 3),
    };
    let errors = &bytes[count * 256..];
    if errors.is_empty() {
        return false;
    }
    let mut link = (root, 0);
    for _ in 0..count {
        let Ok(i) = format.index(tracks, link.0, link.1) else {
            return true;
        };
        if matches!(errors[i], 2..=5 | 9 | 11 | 15) {
            return true;
        }
        let b = block(bytes, i);
        link = if link == (root, 0) {
            (root, first)
        } else {
            (b[0], b[1])
        };
        if link.0 == 0 {
            return false;
        }
    }
    true
}

impl Report {
    pub fn loop_source(&self, index: usize) -> Option<usize> {
        self.loop_sources.get(&index).copied()
    }

    fn issue(&mut self, area: Area, index: Option<usize>, message: impl Into<String>) {
        if let Some(i) = index {
            self.sectors[i].problem = true;
        }
        self.issues.push(Issue {
            area,
            index,
            message: message.into(),
        });
    }

    pub fn directory_ok(&self) -> bool {
        self.directory.is_ok() && !self.issues.iter().any(|p| p.area == Area::Directory)
    }

    pub fn trusted(&self, slot: usize) -> bool {
        self.directory_ok() && !self.sectors.is_empty() && !self.uncertain.contains(&slot)
    }

    pub fn read(format: DiskFormat, data: &[u8]) -> Self {
        let dir = format.directory(data);
        let mut r = Self {
            directory: Err(String::new()),
            issues: vec![],
            not_checked: vec![],
            sectors: vec![],
            uncertain: HashSet::new(),
            loop_sources: BTreeMap::new(),
            complete: true,
        };
        if let Err(e) = &dir {
            r.issue(Area::Directory, None, e.clone());
        }
        if format == DiskFormat::D64 && (data.len() == END || data.len() == END + N) {
            r.audit(data, dir.as_ref().ok());
        } else if dir
            .as_ref()
            .is_ok_and(|d| directory_error(format, data, d.tracks))
        {
            r.issue(
                Area::Directory,
                None,
                "The directory contains a recorded read error. Names may be incomplete.",
            );
        }
        r.directory = dir;
        r
    }

    fn audit(&mut self, data: &[u8], dir: Option<&Directory>) {
        let bam = block(data, HEADER);
        let errors = &data[END..];
        let mut bad_counts = Vec::new();
        for track in 1..=35 {
            let p = usize::from(track) * 4;
            let bits = u32::from_le_bytes([bam[p + 1], bam[p + 2], bam[p + 3], 0]);
            let first = self.sectors.len();
            for number in 0..sectors_on_track(track) {
                self.sectors.push(Sector {
                    track,
                    number,
                    free: bits & (1 << number) != 0,
                    system: false,
                    owner: None,
                    problem: false,
                });
            }
            let count = self.sectors[first..].iter().filter(|s| s.free).count();
            if count != usize::from(bam[p]) || bits >> sectors_on_track(track) != 0 {
                bad_counts.push(format!("Track {track}: BAM reports {} free blocks. Its bitmap has {count} valid free sectors.",bam[p]));
            }
        }
        self.sectors[HEADER].system = true;
        for problem in bad_counts {
            self.issue(Area::Allocation, Some(HEADER), problem);
        }
        if bam[..3] != [18, 1, b'A'] {
            self.issue(
                Area::Directory,
                Some(HEADER),
                "Nonstandard header. Expected a 1541 directory at track 18, sector 1.",
            );
        }
        for (i, &e) in errors.iter().enumerate() {
            if e != 1 {
                self.issue(
                    if i == HEADER {
                        Area::Directory
                    } else {
                        Area::Media
                    },
                    Some(i),
                    format!("The image records drive status 0x{e:02X} here."),
                );
            }
        }
        let mut i = HEADER + 1;
        loop {
            if self.sectors[i].system {
                self.issue(
                    Area::Directory,
                    Some(i),
                    "Directory loop or link back to the header.",
                );
                break;
            }
            self.sectors[i].system = true;
            if errors.get(i).is_some_and(|&e| e != 1) {
                self.issue(
                    Area::Directory,
                    Some(i),
                    "Directory sector has a recorded error. Later entries are uncertain.",
                );
                break;
            }
            let b = block(data, i);
            if b[0] == 0 {
                break;
            }
            match sector_index(35, b[0], b[1]) {
                Ok(next) => i = next,
                Err(e) => {
                    self.issue(Area::Directory, Some(i), e);
                    break;
                }
            }
        }
        // Don't invent hundreds of orphan warnings for a missing or incomplete directory.
        let Some(dir) = dir else {
            self.complete = false;
            return;
        };
        self.complete = !self.issues.iter().any(|p| p.area == Area::Directory);
        for e in &dir.entries {
            self.chain(data, e, dir);
        }
        for i in 0..N {
            let s = &self.sectors[i];
            if s.free && (s.system || s.owner.is_some()) {
                if let Some(slot) = s.owner {
                    self.uncertain.insert(slot);
                }
                self.issue(
                    Area::Allocation,
                    Some(i),
                    "In use but marked free in the block allocation map.",
                );
            } else if self.complete && !s.free && !s.system && s.owner.is_none() {
                self.issue(
                    Area::Allocation,
                    Some(i),
                    "Allocated without a directory or file owner. May be reserved or custom data.",
                );
            }
        }
    }

    fn chain(&mut self, data: &[u8], e: &DirectoryEntry, dir: &Directory) {
        let slot = e.slot;
        let name = &e.name;
        let mut previous = slot / 8;
        let mut count = 0;
        let (mut t, mut s) = e.start;
        if !e.splat && !e.directory_read_error {
            let special = if e.file_type == "REL" {
                Some("REL side sectors")
            } else if e.vlir {
                Some("GEOS VLIR records")
            } else if data[slot * 32 + 21] != 0 {
                Some("GEOS or other extended entry")
            } else if !e.can_extract() {
                Some("unsupported entry type")
            } else {
                None
            };
            if let Some(reason) = special {
                self.complete = false;
                self.uncertain.insert(slot);
                self.not_checked.push(format!("{name} · {reason}"));
                return;
            }
        }
        let reason = loop {
            if e.directory_read_error {
                break "unreadable directory sector".to_owned();
            }
            if e.splat {
                break "unclosed file (splat)".to_owned();
            }
            if t == 0 {
                if count == 0 && s != 0 {
                    break "invalid empty file pointer".into();
                }
                if count != e.blocks {
                    break format!("{} blocks recorded, {count} in the chain", e.blocks);
                }
                return;
            }
            let i = match sector_index(35, t, s) {
                Ok(i) => i,
                Err(err) => break err,
            };
            let from = previous;
            previous = i;
            if self.sectors[i].system {
                break "file points into the directory or BAM".into();
            }
            if let Some(other) = self.sectors[i].owner {
                if other == slot {
                    self.loop_sources.insert(i, from);
                    self.sectors[from].problem = true;
                    let origin = &self.sectors[from];
                    break format!(
                        "Track {}, sector {} points back to track {t}, sector {s} (loop). The end of the file cannot be verified.",
                        origin.track, origin.number
                    );
                }
                self.uncertain.insert(other);
                let other_name = dir
                    .entries
                    .iter()
                    .find(|f| f.slot == other)
                    .map_or("another file", |f| f.name.as_str());
                break format!("cross-link with {other_name} at track {t}, sector {s}");
            }
            self.sectors[i].owner = Some(slot);
            if self.sectors[i].problem {
                break "sector has a recorded error".into();
            }
            count += 1;
            let b = block(data, i);
            if sector_payload(b).is_none() {
                break "invalid end of file (zero final length)".into();
            }
            (t, s) = (b[0], b[1]);
        };
        self.complete = false;
        self.uncertain.insert(slot);
        self.issue(Area::Chains, Some(previous), format!("{name} · {reason}"));
    }
}

mod compare;
pub use compare::{Difference, Kind, compare};
#[cfg(test)]
mod tests;
