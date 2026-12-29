//! Recover only the surviving bytes of an unambiguous scratched directory
//! entry. Never reconstruct a type or follow a pointer through live data.
use super::{
    DiskFormat,
    editor::{local_image, lock_source},
    inspect::{Area, Report},
    petscii, sector_index, sector_payload, verified,
};
use monkey_commander_domain::rename::validate_name;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

pub const STEPS: [&str; 4] = [
    "Recheck the scratched directory slot",
    "Confirm all sectors are still free",
    "Read the chain into a temporary file",
    "Compare SHA-256 with the recovered bytes",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub name: String,
    pub slot: usize,
    pub blocks: u16,
    pub chain: Vec<(u8, u8)>,
    pub issue: Option<&'static str>,
    pub reason: String,
    pub bad: Option<usize>,
    pub size: usize,
}
impl Candidate {
    pub fn suggested_name(&self) -> String {
        let name = format!("{}.bin", self.name.trim());
        if verified::filename(&name, ".bin").is_ok() {
            name
        } else {
            format!("Slot {}.bin", self.slot)
        }
    }
    fn block(&mut self, issue: &'static str, reason: impl Into<String>, index: Option<usize>) {
        self.issue = Some(issue);
        self.reason = reason.into();
        self.bad = index;
        self.size = 0;
    }
    fn trace(&mut self, mut ptr: (u8, u8), bytes: &[u8], report: &Report) {
        let mut seen = [false; 683];
        loop {
            let (t, s) = ptr;
            let at = Some(self.chain.len());
            self.chain.push(ptr);
            let Ok(i) = sector_index(35, t, s) else {
                return self.block(
                    "Invalid link",
                    format!("Track {t}, sector {s} is outside the disk."),
                    at,
                );
            };
            let sec = &report.sectors[i];
            if t == 18 || sec.system {
                return self.block(
                    "System sector",
                    format!("Track {t}, sector {s} is reserved for disk metadata."),
                    at,
                );
            }
            if seen[i] {
                return self.block("Loop",format!("The chain loops back to track {t}, sector {s}. There is no reliable end marker."),at);
            }
            if let Some(slot) = sec.owner {
                let owner = report
                    .directory
                    .as_ref()
                    .ok()
                    .and_then(|d| d.entries.iter().find(|e| e.slot == slot))
                    .map_or("a live file", |e| e.name.as_str());
                return self.block("Reused sector",format!("Track {t}, sector {s} now belongs to {owner}. Reading stops before its data."),at);
            }
            if !sec.free {
                return self.block(
                    "Allocated sector",
                    format!("Track {t}, sector {s} is no longer free."),
                    at,
                );
            }
            if sec.problem {
                return self.block("Read error",format!("A read error is recorded at track {t}, sector {s}. The original bytes cannot be confirmed."),at);
            }
            if self.chain.len() > usize::from(self.blocks) {
                return self.block(
                    "Length mismatch",
                    "The chain continues beyond the recorded block count.",
                    at,
                );
            }
            seen[i] = true;
            let b = &bytes[i * 256..i * 256 + 256];
            let Some(payload) = sector_payload(b) else {
                return self.block("Invalid end", "The final sector has an invalid length.", at);
            };
            self.size += payload.len();
            if b[0] == 0 {
                if self.chain.len() != usize::from(self.blocks) || self.size == 0 {
                    return self.block(
                        "Length mismatch",
                        "The surviving chain is empty or shorter than the recorded block count.",
                        at,
                    );
                }
                self.reason = format!(
                    "{} free {}. The chain ends at the recorded length.",
                    self.blocks,
                    if self.blocks == 1 {
                        "sector"
                    } else {
                        "sectors"
                    }
                );
                return;
            }
            ptr = (b[0], b[1]);
        }
    }
}

#[derive(Clone)]
pub struct Scan {
    path: PathBuf,
    bytes: Arc<[u8]>,
    candidates: Vec<Candidate>,
}
impl Scan {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }
    pub fn open(path: &Path, bytes: Arc<[u8]>) -> Result<Self, String> {
        local_image(path)?;
        if !matches!(bytes.len(), 174848 | 175531) {
            return Err("Recovery requires a standard 35-track D64.".into());
        }
        let report = Report::read(DiskFormat::D64, &bytes);
        report.directory.as_ref().map_err(Clone::clone)?;
        let header = &bytes[357 * 256..358 * 256];
        // Only the high bit signals a second side. Some 1541 disks leave
        // 0x01 padding in byte 3 and in the unused tail of the header.
        if header[3] & 0x80 != 0
            || header[0xad..0xb8].eq_ignore_ascii_case(b"GEOS format")
            || !report.not_checked.is_empty()
        {
            return Err(
                "This disk uses an unsupported layout. Sector ownership cannot be confirmed."
                    .into(),
            );
        }
        // A recorded error on an unrelated free sector does not invalidate
        // other entries. Errors on the directory, allocation map or any live
        // chain make ownership uncertain for the whole scan.
        if let Some(issue) = report.issues.iter().find(|issue| issue.area != Area::Media) {
            return Err(format!(
                "Cannot confirm sector ownership. {}",
                issue.message
            ));
        }
        let mut candidates = Vec::new();
        let mut next = (18, 1);
        let mut ordinal = 0;
        while next.0 != 0 {
            if next.0 != 18 || next.1 == 0 || ordinal >= 144 {
                return Err("Nonstandard directory link. Use Check disk.".into());
            }
            let i = sector_index(35, next.0, next.1)?;
            let sector = &bytes[i * 256..i * 256 + 256];
            next = (sector[0], sector[1]);
            if next.0 == 0 && next.1 != 255 {
                return Err("The directory end marker is invalid. Use Check disk.".into());
            }
            for slot in sector.chunks_exact(32) {
                ordinal += 1;
                if slot[2] != 0 || slot[3..].iter().all(|b| matches!(b, 0 | 0xa0)) {
                    continue;
                }
                let name = petscii(&slot[5..21]);
                let blocks = u16::from_le_bytes([slot[30], slot[31]]);
                let mut c = Candidate {
                    name,
                    slot: ordinal,
                    blocks,
                    chain: vec![],
                    issue: None,
                    reason: String::new(),
                    bad: None,
                    size: 0,
                };
                if c.name.trim().is_empty() || slot[3] == 0 || !(1..=664).contains(&blocks) {
                    c.block(
                        "Incomplete slot",
                        "The name, start sector or recorded block count is missing or invalid.",
                        None,
                    )
                } else if slot[21..24].iter().any(|&v| v != 0) {
                    c.block(
                        "Special layout",
                        "Side sectors or record metadata remain. The data layout is uncertain.",
                        None,
                    )
                } else {
                    c.trace((slot[3], slot[4]), &bytes, &report);
                }
                candidates.push(c);
            }
        }
        // Count distinct slots, not visits within a looping chain.
        let mut claims = [0u8; 683];
        for c in &candidates {
            let mut seen = [false; 683];
            for &(t, s) in &c.chain {
                if let Ok(i) = sector_index(35, t, s)
                    && !seen[i]
                {
                    claims[i] += 1;
                    seen[i] = true;
                }
            }
        }
        for c in &mut candidates {
            if c.issue.is_none()
                && let Some((n, &(t, s))) = c
                    .chain
                    .iter()
                    .enumerate()
                    .find(|&(_, &(t, s))| sector_index(35, t, s).is_ok_and(|i| claims[i] > 1))
            {
                c.block(
                    "Shared sector",
                    format!("Another scratched entry also points to track {t}, sector {s}."),
                    Some(n),
                );
            }
        }
        Ok(Self {
            path: path.into(),
            bytes,
            candidates,
        })
    }
    fn candidate(&self, index: usize) -> Result<&Candidate, String> {
        let c = self
            .candidates
            .get(index)
            .ok_or("Choose a scratched entry.")?;
        if c.issue.is_some() {
            return Err(c.reason.clone());
        }
        Ok(c)
    }
    fn payload(&self, ptr: (u8, u8)) -> Result<&[u8], String> {
        let i = sector_index(35, ptr.0, ptr.1)?;
        sector_payload(&self.bytes[i * 256..i * 256 + 256])
            .ok_or_else(|| "Invalid end marker.".into())
    }
    pub fn preview(&self, index: usize) -> Option<&[u8]> {
        let first = self.candidate(index).ok()?.chain.first()?;
        let data = self.payload(*first).ok()?;
        Some(&data[..data.len().min(12)])
    }
    pub fn destination(
        &self,
        index: usize,
        parent: &Path,
        filename: &str,
    ) -> Result<PathBuf, String> {
        self.candidate(index)?;
        verified::filename(filename, ".bin")?;
        let stem = self
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Disk");
        let stem = if validate_name(stem).is_none() {
            stem
        } else {
            "Disk"
        };
        super::editor::local_path(parent)?;
        if !parent.is_dir() {
            return Err("Choose an existing PC folder.".into());
        }
        for num in 1..=999 {
            let dir = parent.join(if num == 1 {
                format!("{stem} - recovery")
            } else {
                format!("{stem} - recovery ({num})")
            });
            if !dir.try_exists().map_err(|e| e.to_string())? {
                let out = dir.join(filename);
                super::editor::local_path(&out)?;
                crate::safety::check_file(&out, false)?;
                return Ok(out);
            }
        }
        Err("Choose another parent folder for recovery.".into())
    }
    // Require the exact destination the user reviewed, even if a different
    // numbered folder has become available since the review.
    pub fn export(
        &self,
        index: usize,
        target: &Path,
        stop: &AtomicBool,
        step: impl Fn(usize),
    ) -> Result<PathBuf, String> {
        step(0);
        verified::poll(stop)?;
        let c = self.candidate(index)?;
        let folder = target.parent().ok_or("Missing recovery folder.")?;
        let parent = folder.parent().ok_or("Missing parent folder.")?;
        let name = target
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("Missing filename.")?;
        if target != self.destination(index, parent, name)? {
            return Err("The recovery folder changed. Review the new path.".into());
        }
        let _guard = lock_source(&self.path, &self.bytes)?;
        step(1);
        let fresh = Self::open(&self.path, self.bytes.clone())?;
        if fresh.candidate(index)? != c {
            return Err("The scratched entry changed. Scan again.".into());
        }
        verified::poll(stop)?;
        step(2);
        let mut data = Vec::with_capacity(c.size);
        for &ptr in &c.chain {
            data.extend_from_slice(fresh.payload(ptr)?);
        }
        if data.len() != c.size {
            return Err("The chain length changed.".into());
        }
        verified::poll(stop)?;
        verified::new_path(folder)?;
        fs::create_dir(folder)
            .map_err(|e| format!("Could not create a new recovery folder. {e}"))?;
        let result = verified::publish(
            target,
            &data,
            stop,
            |_| {
                step(3);
                Ok(())
            },
            || lock_source(&self.path, &self.bytes).map(drop),
        );
        if let Err(e) = result {
            // Only our own empty folder. Never recursively remove its contents.
            if super::editor::local_path(folder).is_ok() {
                let _ = fs::remove_dir(folder);
            }
            return Err(e);
        }
        Ok(target.to_owned())
    }
}
#[cfg(test)]
mod tests;
