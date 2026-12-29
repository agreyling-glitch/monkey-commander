//! Transactional edits to the standard 1541 directory and 35-track BAM.
use super::{
    Directory, DirectoryEntry, SECTOR_BYTES, encode_field, is_prologic, parse_directory, petscii,
    sector_index, sector_payload, sectors_on_track,
};
use std::collections::{HashMap, HashSet, VecDeque};

/// 664 ordinary data sectors, each with a two-byte link.
pub const MAX_IMPORT_BYTES: usize = 664 * 254;
const BAM: usize = 357 * SECTOR_BYTES;
type Address = (u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportType {
    Prg,
    Seq,
}

pub struct ImportFile<'a> {
    /// Destination name, without its host file-type suffix.
    pub name: &'a str,
    pub file_type: ImportType,
    pub data: &'a [u8],
}

#[derive(Debug)]
pub struct ImportResult {
    pub image: Vec<u8>,
    pub inserted: usize,
    pub replaced: usize,
    pub skipped: usize,
}

fn encode_name(name: &str) -> Result<[u8; 16], String> {
    encode_field(
        name,
        monkey_commander_domain::tr!("Имя файла D64", "D64 filename"),
    )
}

enum Target {
    Insert,
    Replace(usize),
    Skip,
}

fn unpadded(field: &[u8]) -> &[u8] {
    let length = field
        .iter()
        .rposition(|&byte| byte != 0 && byte != 0xa0)
        .map_or(0, |i| i + 1);
    &field[..length]
}

fn targets(
    image: &[u8],
    directory: &Directory,
    names: &[&str],
    overwrite: bool,
) -> Result<Vec<([u8; 16], Target)>, String> {
    let mut incoming = HashSet::new();
    let mut plans = Vec::with_capacity(names.len());
    for name in names {
        let field = encode_name(name)?;
        let canonical = petscii(&field);
        if !incoming.insert(field) {
            return Err(format!(
                "Several source files map to the same D64 filename “{canonical}”."
            ));
        }
        // The display may escape a control byte as "[0D]". That raw name and
        // the ordinary four-character filename are distinct on a 1541.
        let mut matches = directory.entries.iter().filter(|e| {
            let offset = e.slot * 32 + 5;
            unpadded(&image[offset..offset + 16]) == unpadded(&field)
        });
        let entry = matches.next();
        if matches.next().is_some() {
            return Err(format!(
                "The D64 contains several entries named “{canonical}”."
            ));
        }
        let target = match entry {
            None => Target::Insert,
            Some(_) if !overwrite => Target::Skip,
            Some(e) if e.locked => return Err(format!("D64 entry “{canonical}” is locked.")),
            Some(e) if !e.can_extract() || !matches!(e.file_type, "PRG" | "SEQ") => {
                return Err(format!(
                    "Only closed ordinary PRG and SEQ entries can be replaced (“{canonical}”)."
                ));
            }
            Some(e) => Target::Replace(e.slot),
        };
        plans.push((field, target));
    }
    Ok(plans)
}

/// Which source payloads need to be loaded: true for insertion or replacement.
pub fn plan_imports(image: &[u8], names: &[&str], overwrite: bool) -> Result<Vec<bool>, String> {
    Ok(targets(image, &parse_directory(image)?, names, overwrite)?
        .into_iter()
        .map(|(_, target)| !matches!(target, Target::Skip))
        .collect())
}

fn bam_bit(address: Address) -> (usize, usize, u8) {
    let (track, sector) = address;
    let count = BAM + usize::from(track) * 4;
    (
        count,
        count + 1 + usize::from(sector / 8),
        1 << (sector % 8),
    )
}

fn is_free(image: &[u8], address: Address) -> bool {
    let (_, byte, bit) = bam_bit(address);
    image[byte] & bit != 0
}

pub(super) fn set_free(image: &mut [u8], address: Address, free: bool) {
    let (count, byte, bit) = bam_bit(address);
    debug_assert_ne!(image[byte] & bit != 0, free);
    if free {
        image[byte] |= bit;
        image[count] += 1;
    } else {
        image[byte] &= !bit;
        image[count] -= 1;
    }
}

struct Audit<'a> {
    image: &'a [u8],
    tracks: u8,
    errors: &'a [u8],
    claimed: HashSet<Address>,
    vacant: VecDeque<usize>,
    last_directory: Address,
    chains: HashMap<usize, Vec<Address>>,
}

/// Dedicated backup disks have no hidden allocations or cosmetic block counts.
pub(crate) fn audit_checkpoint(image: &[u8], directory: &Directory) -> Result<(), String> {
    let audit = Audit::new(image, directory)?;
    let last = audit.last_directory;
    let offset = sector_index(directory.tracks, last.0, last.1)? * SECTOR_BYTES;
    if image[BAM..BAM + 3] != [18, 1, b'A'] || directory.tracks != 35 || image[offset + 1] != 0xff {
        return Err("Invalid checkpoint disk header.".into());
    }
    for entry in &directory.entries {
        let chain = &audit.chains[&entry.slot];
        if chain.len() != usize::from(entry.blocks) || chain.iter().any(|a| a.0 == 18) {
            return Err(format!("Invalid checkpoint chain for {}.", entry.name));
        }
    }
    for t in 1..=35 {
        for s in 0..sectors_on_track(t) {
            if !is_free(image, (t, s)) && !audit.claimed.contains(&(t, s)) {
                return Err(format!("Unaccounted allocation at track {t}, sector {s}."));
            }
        }
    }
    Ok(())
}

impl<'a> Audit<'a> {
    fn new(image: &'a [u8], directory: &Directory) -> Result<Self, String> {
        let tracks = directory.tracks;
        let header = &image[BAM..BAM + SECTOR_BYTES];
        // A 1541 always begins the directory at 18/1. The displayed DOS type
        // and nominal directory pointer can be customized independently.
        let prologic = is_prologic(tracks, header);
        if !matches!(header[2], 0 | b'A') && !prologic {
            return Err(
                "This D64 DOS version is write-protected or uses a nonstandard format.".into(),
            );
        }
        // GEOS has additional file and disk structures outside the DOS data chains.
        if !prologic && header[0xad..0xb8].eq_ignore_ascii_case(b"GEOS format") {
            return Err("GEOS disk images cannot be edited as ordinary 1541 disks.".into());
        }
        for track in 1..=35 {
            let i = usize::from(track) * 4;
            let bits = u32::from_le_bytes([header[i + 1], header[i + 2], header[i + 3], 0]);
            let valid_bits = (1 << sectors_on_track(track)) - 1;
            if (bits & valid_bits).count_ones() != u32::from(header[i]) {
                return Err(format!("Inconsistent D64 allocation map on track {track}."));
            }
        }
        let sectors = sector_index(tracks, tracks, sectors_on_track(tracks) - 1)? + 1;
        let mut audit = Self {
            image,
            tracks,
            errors: &image[sectors * SECTOR_BYTES..],
            claimed: HashSet::new(),
            vacant: VecDeque::new(),
            last_directory: (18, 1),
            chains: HashMap::new(),
        };
        audit.claim((18, 0))?;
        let mut next = (18, 1);
        loop {
            if next.0 != 18 {
                return Err("Writing requires the 1541 directory to stay on track 18.".into());
            }
            let index = audit.claim(next)?;
            let block = &image[index * SECTOR_BYTES..(index + 1) * SECTOR_BYTES];
            audit.vacant.extend(
                (0..8)
                    .filter(|s| block[s * 32 + 2] == 0)
                    .map(|s| index * 8 + s),
            );
            if block[0] == 0 {
                audit.last_directory = next;
                break;
            }
            next = (block[0], block[1]);
        }
        for entry in &directory.entries {
            audit.file(entry)?;
        }
        Ok(audit)
    }

    fn claim(&mut self, address: Address) -> Result<usize, String> {
        let (track, sector) = address;
        let index = sector_index(self.tracks, track, sector)?;
        if self.errors.get(index).is_some_and(|&code| code != 1) {
            return Err(format!(
                "D64 error table marks track {track}, sector {sector} as damaged."
            ));
        }
        if track <= 35 && is_free(self.image, address) {
            return Err(format!(
                "The D64 allocation map marks used track {track}, sector {sector} as free."
            ));
        }
        if !self.claimed.insert(address) {
            return Err(format!(
                "D64 chains overlap or loop at track {track}, sector {sector}."
            ));
        }
        Ok(index)
    }

    fn file(&mut self, entry: &DirectoryEntry) -> Result<(), String> {
        let slot = &self.image[entry.slot * 32..(entry.slot + 1) * 32];
        if slot[2] & 0xb0 != 0x80
            || !matches!(entry.file_type, "SEQ" | "PRG" | "USR" | "REL" | "DEL")
            || (entry.file_type != "REL" && (slot[21] != 0 || slot[22] != 0))
        {
            return Err(format!(
                "The allocation of unusual or unclosed D64 entry “{}” cannot be safely edited.",
                entry.name
            ));
        }
        let mut next = entry.start;
        let mut data = Vec::new();
        while next.0 != 0 {
            let i = self.claim(next)?;
            let block = &self.image[i * SECTOR_BYTES..(i + 1) * SECTOR_BYTES];
            sector_payload(block)
                .ok_or_else(|| format!("Invalid final sector length for “{}”.", entry.name))?;
            data.push(next);
            next = (block[0], block[1]);
        }
        if data.is_empty() && (entry.start.1 != 0 || entry.blocks != 0) {
            return Err(format!(
                "Invalid empty chain for D64 entry “{}”.",
                entry.name
            ));
        }
        if entry.file_type == "REL" {
            self.relative_index((slot[21], slot[22]), &data)?;
        }
        self.chains.insert(entry.slot, data);
        Ok(())
    }

    fn relative_index(&mut self, mut next: Address, data: &[Address]) -> Result<(), String> {
        // A 1541 side sector indexes 120 data sectors and up to six side sectors.
        let mut sides = Vec::new();
        let mut sector_tables = Vec::new();
        let mut pointers = Vec::new();
        while next.0 != 0 {
            let index = self.claim(next)?;
            let block = &self.image[index * SECTOR_BYTES..(index + 1) * SECTOR_BYTES];
            sides.push(next);
            sector_tables.push(&block[4..16]);
            for pair in block[16..].chunks_exact(2).take_while(|p| p[0] != 0) {
                pointers.push((pair[0], pair[1]));
            }
            next = (block[0], block[1]);
        }
        if sides.len() > 6
            || pointers != data
            || sector_tables.iter().any(|t| {
                !t.chunks_exact(2)
                    .take_while(|p| p[0] != 0)
                    .map(|p| (p[0], p[1]))
                    .eq(sides.iter().copied())
            })
        {
            return Err("A D64 REL index disagrees with its allocated sector chains.".into());
        }
        Ok(())
    }
}

/// Order free sectors with the interleave used by a 1541 (10 for data, 3 for
/// the directory). Tracks whose length shares a factor with the step need a
/// one-sector adjustment when the series first reaches a sector already used.
fn sector_order(track: u8, start: u8, step: u8) -> Vec<u8> {
    let count = sectors_on_track(track);
    let mut seen = [false; 21];
    let mut order = Vec::with_capacity(usize::from(count));
    let mut next = start;
    for _ in 0..count {
        while seen[usize::from(next)] {
            next = (next + 1) % count;
        }
        seen[usize::from(next)] = true;
        order.push(next);
        next = (next + step) % count;
    }
    order
}

/// Construct a detached image. Allocation, directory links and payloads change
/// together; callers can atomically publish the result after their own checks.
pub fn import_files(
    image: &[u8],
    files: &[ImportFile<'_>],
    overwrite: bool,
) -> Result<ImportResult, String> {
    let directory = parse_directory(image)?;
    let names: Vec<_> = files.iter().map(|file| file.name).collect();
    let plans = targets(image, &directory, &names, overwrite)?;
    let skipped = plans
        .iter()
        .filter(|(_, t)| matches!(t, Target::Skip))
        .count();
    let mut result = ImportResult {
        image: image.to_vec(),
        inserted: 0,
        replaced: 0,
        skipped,
    };
    if skipped == files.len() {
        return Ok(result);
    }
    let mut audit = Audit::new(image, &directory)?;
    let bytes = &mut result.image;
    // Release all replacement chains together so capacity never depends on the
    // order of a batch. The audit proved that each sector has exactly one owner.
    for (_, target) in &plans {
        if let Target::Replace(slot) = target {
            for &address in &audit.chains[slot] {
                if address.0 > 35 || address.0 == 18 {
                    return Err("Cannot replace a file using reserved or extended tracks.".into());
                }
                set_free(bytes, address, true);
            }
        }
    }
    let usable = |address: Address| {
        let i = sector_index(directory.tracks, address.0, address.1)
            .expect("valid allocation candidate");
        audit.errors.get(i).is_none_or(|&code| code == 1)
    };
    let mut free_data = VecDeque::new();
    // Start near the directory as on the 1541. Consume only standard BAM tracks;
    // extended track formats disagree on where their extra bits are kept.
    for distance in 1..=17 {
        for track in [18 - distance, 18 + distance] {
            for sector in sector_order(track, 0, 10) {
                if is_free(bytes, (track, sector)) && usable((track, sector)) {
                    free_data.push_back((track, sector));
                }
            }
        }
    }
    let mut free_dir: VecDeque<_> = sector_order(18, audit.last_directory.1, 3)
        .into_iter()
        .map(|s| (18, s))
        .filter(|&addr| is_free(bytes, addr) && usable(addr))
        .collect();
    for (file, (name, target)) in files.iter().zip(plans) {
        let slot = match target {
            Target::Skip => continue,
            Target::Replace(slot) => {
                result.replaced += 1;
                slot
            }
            Target::Insert => {
                if audit.vacant.is_empty() {
                    let next = free_dir.pop_front().ok_or("The D64 directory is full.")?;
                    let prev = sector_index(
                        directory.tracks,
                        audit.last_directory.0,
                        audit.last_directory.1,
                    )? * SECTOR_BYTES;
                    let index = sector_index(directory.tracks, next.0, next.1)?;
                    set_free(bytes, next, false);
                    bytes[prev..prev + 2].copy_from_slice(&[next.0, next.1]);
                    let block = &mut bytes[index * SECTOR_BYTES..(index + 1) * SECTOR_BYTES];
                    block.fill(0);
                    block[1] = 0xff;
                    audit.vacant.extend(index * 8..index * 8 + 8);
                    audit.last_directory = next;
                }
                result.inserted += 1;
                audit.vacant.pop_front().expect("directory has a free slot")
            }
        };
        let count = file.data.len().div_ceil(254).max(1);
        if count > free_data.len() {
            return Err(format!(
                "The D64 does not have enough free blocks for “{}”.",
                file.name
            ));
        }
        let chain: Vec<_> = free_data.drain(..count).collect();
        for (n, &address) in chain.iter().enumerate() {
            set_free(bytes, address, false);
            let i = sector_index(directory.tracks, address.0, address.1)?;
            let block = &mut bytes[i * SECTOR_BYTES..(i + 1) * SECTOR_BYTES];
            let chunk = &file.data[n * 254..file.data.len().min((n + 1) * 254)];
            let (track, sector) = chain
                .get(n + 1)
                .copied()
                .unwrap_or((0, (chunk.len() + 1) as u8));
            block.fill(0);
            block[..2].copy_from_slice(&[track, sector]);
            block[2..2 + chunk.len()].copy_from_slice(chunk);
        }
        let entry = &mut bytes[slot * 32..(slot + 1) * 32];
        entry[2..].fill(0);
        entry[2] = match file.file_type {
            ImportType::Prg => 0x82,
            ImportType::Seq => 0x81,
        };
        entry[3..5].copy_from_slice(&[chain[0].0, chain[0].1]);
        entry[5..21].copy_from_slice(&name);
        entry[30..32].copy_from_slice(&(count as u16).to_le_bytes());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::{extract_file, tests::blank_image};
    use super::*;

    const FIRST: usize = BAM + 256;
    fn seq<'a>(name: &'a str, data: &'a [u8]) -> ImportFile<'a> {
        ImportFile {
            name,
            file_type: ImportType::Seq,
            data,
        }
    }

    fn blank() -> Vec<u8> {
        blank_image(35, 683)
    }

    #[test]
    fn payloads_cover_zero_exact_and_partial_sectors_and_petscii() {
        let blank = blank();
        let data = [0x42; 509];
        let files = [
            ImportFile {
                name: "game £←",
                file_type: ImportType::Prg,
                data: &data,
            },
            seq("one", &[0xff; 254]),
            seq("empty", &[]),
        ];
        let result = import_files(&blank, &files, false).unwrap();
        assert_eq!(
            (result.inserted, result.replaced, result.skipped),
            (3, 0, 0)
        );
        let directory = parse_directory(&result.image).unwrap();
        assert_eq!(directory.free_blocks, Some(659));
        for (file, entry) in files.iter().zip(&directory.entries) {
            assert_eq!(extract_file(&result.image, entry.slot).unwrap(), file.data);
        }
        assert_eq!(directory.entries[0].name, "GAME £←");
        assert_eq!(directory.entries[0].file_type, "PRG");
        assert_eq!(directory.entries[2].blocks, 1);
        assert_eq!(parse_directory(&blank).unwrap().free_blocks, Some(664));
        assert_eq!(&result.image[FIRST + 5..FIRST + 12], b"GAME \x5c\x5f");
    }

    #[test]
    fn grows_directory_reuses_scratched_slots_and_rejects_full_directory() {
        let blank = blank();
        let names: Vec<_> = (0..144).map(|i| format!("F{i}")).collect();
        let files: Vec<_> = names.iter().map(|name| seq(name, b"!")).collect();
        let mut image = import_files(&blank, &files, false).unwrap().image;
        let directory = parse_directory(&image).unwrap();
        assert_eq!(directory.entries.len(), 144);
        assert_eq!(directory.free_blocks, Some(664 - 144));
        assert_eq!(&image[FIRST..FIRST + 2], &[18, 4]);
        assert_eq!(image[BAM + 18 * 4], 0);
        assert!(
            import_files(&image, &[seq("another", &[])], false)
                .unwrap_err()
                .contains("directory is full")
        );
        let slot = directory.entries[1].slot;
        image[slot * 32 + 2] = 0;
        let result = import_files(&image, &[seq("another", &[])], false).unwrap();
        assert_eq!(
            parse_directory(&result.image).unwrap().entries[1].slot,
            slot
        );
        assert_eq!(result.image[BAM + 18 * 4], 0);
    }

    #[test]
    fn overwrites_use_batch_capacity_and_preserve_unrelated_entries() {
        let blank = blank();
        let large = vec![7; MAX_IMPORT_BYTES - 508];
        let image = import_files(
            &blank,
            &[seq("a", b"A"), seq("b", &large), seq("keep", b"KEEP")],
            false,
        )
        .unwrap()
        .image;
        assert_eq!(parse_directory(&image).unwrap().free_blocks, Some(0));
        let files = [seq("A", &large), seq("B", b"small")];
        assert_eq!(
            plan_imports(&image, &["a", "b"], false).unwrap(),
            [false, false]
        );
        let skipped = import_files(&image, &files, false).unwrap();
        assert_eq!(skipped.image, image);
        assert_eq!(
            (skipped.inserted, skipped.replaced, skipped.skipped),
            (0, 0, 2)
        );
        let result = import_files(&image, &files, true).unwrap();
        assert_eq!(result.replaced, 2);
        let directory = parse_directory(&result.image).unwrap();
        assert_eq!(directory.free_blocks, Some(0));
        assert_eq!(
            extract_file(&result.image, directory.entries[0].slot).unwrap(),
            large
        );
        assert_eq!(
            extract_file(&result.image, directory.entries[1].slot).unwrap(),
            b"small"
        );
        let keep = &directory.entries[2];
        assert_eq!(extract_file(&result.image, keep.slot).unwrap(), b"KEEP");
        let sector = sector_index(35, keep.start.0, keep.start.1).unwrap() * SECTOR_BYTES;
        assert_eq!(
            &image[sector..sector + 256],
            &result.image[sector..sector + 256]
        );
        assert_eq!(
            &image[keep.slot * 32..(keep.slot + 1) * 32],
            &result.image[keep.slot * 32..(keep.slot + 1) * 32]
        );
        assert!(import_files(&image, &[seq("overflow", &[])], false).is_err());
    }

    #[test]
    fn matches_raw_names_and_rejects_locked_ambiguous_or_unrepresentable_names() {
        let mut image = import_files(&blank(), &[seq("orig", b"x")], false)
            .unwrap()
            .image;
        image[FIRST + 5..FIRST + 21].fill(0);
        image[FIRST + 5] = 0x0d;
        let image = import_files(&image, &[seq("[0d]", b"literal")], true)
            .unwrap()
            .image;
        let entries = parse_directory(&image).unwrap().entries;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, entries[1].name);
        assert_eq!(extract_file(&image, entries[0].slot).unwrap(), b"x");
        assert_eq!(extract_file(&image, entries[1].slot).unwrap(), b"literal");
        for name in ["", "this name exceeds 16", "unencodable 😀"] {
            assert!(plan_imports(&image, &[name], false).is_err());
        }
        assert!(plan_imports(&image, &["abc", "ABC"], true).is_err());
        let mut image = image;
        image[FIRST + 32 + 2] |= 0x40;
        assert_eq!(plan_imports(&image, &["[0D]"], false).unwrap(), [false]);
        assert!(
            plan_imports(&image, &["[0D]"], true)
                .unwrap_err()
                .contains("locked")
        );
        image[FIRST + 5..FIRST + 9].copy_from_slice(b"[0D]");
        assert!(
            plan_imports(&image, &["[0d]"], false)
                .unwrap_err()
                .contains("several entries")
        );
    }

    #[test]
    fn verifies_bam_crosslinks_reserved_sectors_and_read_errors_before_replacement() {
        let valid = import_files(&blank(), &[seq("one", b"one"), seq("two", b"two")], false)
            .unwrap()
            .image;
        let replace = [seq("one", b"changed")];
        for problem in [
            "free",
            "overlap",
            "bam",
            "directory",
            "count",
            "damaged",
            "splat",
            "format",
            "GEOS",
        ] {
            let mut image = valid.clone();
            let first = (image[FIRST + 3], image[FIRST + 4]);
            match problem {
                "free" => set_free(&mut image, first, true),
                "overlap" => image[FIRST + 35..FIRST + 37].copy_from_slice(&[first.0, first.1]),
                "bam" => image[FIRST + 3..FIRST + 5].copy_from_slice(&[18, 0]),
                "directory" => image[FIRST + 3..FIRST + 5].copy_from_slice(&[18, 1]),
                "count" => image[BAM + 4] -= 1,
                "damaged" => {
                    image.extend([1; 683]);
                    image[683 * 256 + 358] = 2;
                }
                "splat" => image[FIRST + 32 + 2] &= !0x80,
                "format" => image[BAM + 2] = b'Z',
                "GEOS" => image[BAM + 0xad..BAM + 0xb8].copy_from_slice(b"geos FORMAT"),
                _ => unreachable!(),
            }
            let original = image.clone();
            assert!(import_files(&image, &replace, true).is_err(), "{problem}");
            assert_eq!(image, original);
        }
    }

    #[test]
    fn preserves_existing_rel_indices_and_rejects_inconsistent_or_shared_side_sectors() {
        let mut image = import_files(&blank(), &[seq("record", b"one")], false)
            .unwrap()
            .image;
        let data = [image[FIRST + 3], image[FIRST + 4]];
        let side = (19, 1);
        let start = sector_index(35, side.0, side.1).unwrap() * SECTOR_BYTES;
        image[FIRST + 2] = 0x84;
        image[FIRST + 21..FIRST + 24].copy_from_slice(&[side.0, side.1, 3]);
        image[FIRST + 30] = 2;
        set_free(&mut image, side, false);
        image[start..start + 6].copy_from_slice(&[0, 17, 0, 3, side.0, side.1]);
        image[start + 16..start + 18].copy_from_slice(&data);
        let file = [seq("more", b"new")];
        let result = import_files(&image, &file, false).unwrap();
        assert_eq!(
            &result.image[start..start + SECTOR_BYTES],
            &image[start..start + SECTOR_BYTES]
        );
        assert_eq!(extract_file(&result.image, FIRST / 32).unwrap(), b"one");
        assert!(import_files(&image, &[seq("record", b"bad")], true).is_err());
        image[start + 17] += 1;
        assert!(
            import_files(&image, &file, false)
                .unwrap_err()
                .contains("REL index")
        );
        image[FIRST + 21..FIRST + 23].copy_from_slice(&data);
        assert!(
            import_files(&image, &file, false)
                .unwrap_err()
                .contains("overlap")
        );
    }

    #[test]
    fn prologic_import_uses_only_the_base_bam_and_preserves_the_shifted_disk_label() {
        let mut original = blank_image(40, 768);
        original[BAM + 2] = b'P';
        for entry in original[BAM + 0x90..BAM + 0xa4].chunks_exact_mut(4) {
            entry.copy_from_slice(&[17, 0xff, 0xff, 1]);
        }
        original[BAM + 0xa4..BAM + 0xbb].fill(0xa0);
        original[BAM + 0xa4..BAM + 0xad].copy_from_slice(b"FORTY TRK");
        original[BAM + 0xb6..BAM + 0xb8].copy_from_slice(b"ID");
        original[BAM + 0xb9..BAM + 0xbb].copy_from_slice(b"2P");
        original[683 * SECTOR_BYTES..].fill(0xa5);
        let files = [seq("new", b"DATA")];
        let result = import_files(&original, &files, false).unwrap();
        let parsed = parse_directory(&result.image).unwrap();
        assert_eq!(parsed.title, "FORTY TRK");
        assert_eq!(parsed.id, "ID");
        assert_eq!(parsed.free_blocks, Some(664 + 85 - 1));
        assert_eq!(
            &original[BAM + 0x90..BAM + 256],
            &result.image[BAM + 0x90..BAM + 256]
        );
        assert_eq!(
            &original[683 * SECTOR_BYTES..],
            &result.image[683 * SECTOR_BYTES..]
        );
        assert_eq!(
            extract_file(&result.image, parsed.entries[0].slot).unwrap(),
            b"DATA"
        );
        assert!(import_files(&original[..683 * SECTOR_BYTES], &files, false).is_err());
        original[BAM + 0xba] = b'X';
        assert!(import_files(&original, &files, false).is_err());
    }

    #[test]
    fn keeps_error_table_extended_tracks_cosmetic_header_and_unused_bam_bits() {
        let sectors = 802;
        let mut extended = blank_image(42, sectors);
        extended[683 * SECTOR_BYTES..].fill(0x77);
        extended[BAM + 0xac..BAM + 0xc0].fill(0xee);
        extended[BAM..BAM + 3].copy_from_slice(&[0, 0, 0]);
        extended[BAM + 0xa5..BAM + 0xa7].copy_from_slice(b"XX");
        extended[BAM + 17 * 4 + 3] |= 0xe0;
        extended.extend(vec![1; sectors]);
        let first = sector_index(42, 17, 0).unwrap();
        extended[sectors * SECTOR_BYTES + first] = 7;
        let image = import_files(&extended, &[seq("notes", b"DATA")], false)
            .unwrap()
            .image;
        assert_eq!(
            &image[683 * SECTOR_BYTES..],
            &extended[683 * SECTOR_BYTES..]
        );
        assert_eq!(
            &image[BAM + 0x90..BAM + 256],
            &extended[BAM + 0x90..BAM + 256]
        );
        assert_eq!(image[BAM + 17 * 4 + 3] & 0xe0, 0xe0);
        assert_eq!(&image[FIRST + 3..FIRST + 5], &[17, 10]);
        assert!(is_free(&image, (17, 0)));
        assert!(!is_free(&image, (17, 10)));
    }
}
