//! 1541 disk images. See the VICE manual, "The D64 disk image format":
//! <https://vice-emu.sourceforge.io/vice_17.html>.

use monkey_commander_domain::petscii::petscii_char;
use std::fmt::Write;

mod blank;
pub(crate) fn checkpoint_image() -> Result<Vec<u8>, String> { blank::scratch_image() }
mod directory_view;
pub mod editor;
pub mod inspect;
pub mod creation;
pub mod recovery;
mod verified;
pub use directory_view::DiskFormat;
mod writer;
pub(crate) use writer::audit_checkpoint;
pub use blank::{create_blank, validate_blank_fields};
pub use writer::{
    ImportFile, ImportResult, ImportType, MAX_IMPORT_BYTES, import_files, plan_imports,
};

const SECTOR_BYTES: usize = 256;
pub const MAX_IMAGE_BYTES: usize = 802 * (SECTOR_BYTES + 1);

#[derive(Debug, PartialEq, Eq)]
pub struct Directory {
    pub title: String,
    pub id: String,
    pub dos_type: String,
    pub tracks: u8,
    /// Absent for an unknown extended layout or an inconsistent allocation map.
    pub free_blocks: Option<u16>,
    pub entries: Vec<DirectoryEntry>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DirectoryEntry {
    /// Physical directory slot. Names on a disk do not have to be unique.
    pub slot: usize,
    pub name: String,
    pub file_type: &'static str,
    pub locked: bool,
    pub splat: bool,
    pub blocks: u16,
    /// Exact payload size, independent of the block count recorded in the directory.
    pub data_size: Option<u64>,
    start: (u8, u8),
    directory_read_error: bool,
    vlir: bool,
}

impl DirectoryEntry {
    /// PRGs need a two-byte load address followed by at least one byte.
    pub fn runnable_prg(&self) -> bool {
        self.file_type == "PRG" && self.can_extract() && matches!(self.data_size, Some(3..=65538))
    }

    /// REL entries expose their sequential record data. Their random-access
    /// side sectors are a drive index, not part of the payload.
    pub fn can_extract(&self) -> bool {
        !self.directory_read_error
            && !self.splat
            && !self.vlir
            && matches!(self.file_type, "PRG" | "SEQ" | "USR" | "REL")
    }
}

pub fn parse_directory(bytes: &[u8]) -> Result<Directory, String> {
    // The optional tail has one error-status byte per sector. It is metadata,
    // never part of the directory chain or the recorded sector contents.
    let (tracks, sectors) = (35u8..=42)
        .map(|tracks| (tracks, 683 + 17 * usize::from(tracks - 35)))
        .find(|&(_, n)| bytes.len() == n * SECTOR_BYTES || bytes.len() == n * (SECTOR_BYTES + 1))
        .ok_or_else(|| {
            format!(
                "Unsupported or incomplete D64 image ({} bytes).",
                bytes.len()
            )
        })?;
    let (data, error_map) = bytes.split_at(sectors * SECTOR_BYTES);
    // Write-only errors, such as write protection, still permit a read.
    let read_error = |index: usize| matches!(error_map.get(index), Some(2..=5 | 9 | 11 | 15));
    let bam_sector = sector_index(tracks, 18, 0)?;
    let bam = &data[bam_sector * SECTOR_BYTES..(bam_sector + 1) * SECTOR_BYTES];
    if bam.iter().all(|&b| b == 0) {
        return Err("Missing D64 disk header and allocation map.".into());
    }
    // PrologicDOS places five extra BAM entries where the label normally starts.
    let prologic = is_prologic(tracks, bam);
    let label = if prologic { 0xa4 } else { 0x90 };
    let mut directory = directory_header(bam, label, tracks, free_blocks(bam, tracks, prologic));
    let mut visited = vec![false; sectors];
    visited[bam_sector] = true;
    // DOS starts at 18/1 even when a disk repurposes the header's first link.
    directory.entries = directory_chain(
        data, &mut visited, (18, 1), DiskFormat::D64,
        |track, sector| sector_index(tracks, track, sector),
        read_error,
    )?;
    Ok(directory)
}

fn directory_header(bam: &[u8], label: usize, tracks: u8, free_blocks: Option<u16>) -> Directory {
    Directory {
        title: petscii(&bam[label..label + 16]),
        id: petscii(&bam[label + 18..label + 20]),
        dos_type: petscii(&bam[label + 21..label + 23]),
        tracks,
        free_blocks,
        entries: Vec::new(),
    }
}

fn directory_chain(
    data: &[u8],
    visited: &mut [bool],
    (mut track, mut sector): (u8, u8),
    format: DiskFormat,
    index_of: impl Fn(u8, u8) -> Result<usize, String>,
    read_error: impl Fn(usize) -> bool,
) -> Result<Vec<DirectoryEntry>, String> {
    let mut entries = Vec::new();
    while track != 0 {
        let index = index_of(track, sector)?;
        if visited[index] {
            return Err(format!(
                "Invalid {format} directory chain at track {track}, sector {sector}."
            ));
        }
        visited[index] = true;
        let directory_read_error = read_error(index);
        let directory_sector = &data[index * SECTOR_BYTES..(index + 1) * SECTOR_BYTES];
        for (slot_number, slot) in directory_sector.chunks_exact(32).enumerate() {
            let flags = slot[2];
            if flags == 0 {
                continue; // A scratched entry can still contain its old name and block count.
            }
            let file_type = match flags & 0x0f {
                0 => "DEL",
                1 => "SEQ",
                2 => "PRG",
                3 => "USR",
                4 => "REL",
                5 if format == DiskFormat::D81 => "CBM",
                _ => "???",
            };
            entries.push(DirectoryEntry {
                slot: index * 8 + slot_number,
                name: petscii(&slot[5..21]),
                file_type,
                locked: flags & 0x40 != 0,
                splat: flags & 0x80 == 0,
                blocks: u16::from_le_bytes([slot[30], slot[31]]),
                data_size: None,
                start: (slot[3], slot[4]),
                directory_read_error,
                // GEOS VLIR entries point to a record index, not sequential data.
                vlir: file_type != "REL" && slot[21] != 0 && slot[23] == 1 && slot[24] != 0,
            });
        }
        // Show the recovered names, but neither a file pointer nor the next
        // directory link in a sector with a recorded read error is reliable.
        if directory_read_error {
            break;
        }
        (track, sector) = (directory_sector[0], directory_sector[1]);
    }
    // All formats use CBM linked sectors. Validate file chains only after
    // reserving the full directory, header and allocation map.
    let mut sizes = vec![SectorSize::Unknown; visited.len()];
    for (i, &reserved) in visited.iter().enumerate() {
        if reserved || read_error(i) {
            sizes[i] = SectorSize::Unavailable;
        }
    }
    for entry in &mut entries {
        if entry.can_extract() {
            entry.data_size = chain_size(data, &index_of, entry, &mut sizes);
        }
    }
    Ok(entries)
}

/// Read the ordinary CBM data stream from a directory slot, including the
/// two-byte load address of a PRG. REL side-sector indexes and GEOS VLIR
/// containers require separate formats to represent on a host filesystem.
pub fn extract_file(bytes: &[u8], slot: usize) -> Result<Vec<u8>, String> {
    DiskFormat::D64.extract_file(bytes, slot)
}

fn extract_slot(format: DiskFormat, bytes: &[u8], slot: usize) -> Result<Vec<u8>, String> {
    let directory = format.directory(bytes)?;
    let entry = directory
        .entries
        .iter()
        .find(|entry| entry.slot == slot)
        .ok_or_else(|| format!("The file is no longer in this {format} directory slot."))?;
    if entry.directory_read_error {
        return Err(
            format!("The {format} error map reports a read error in this file's directory sector."),
        );
    }
    if entry.splat {
        return Err(format!("This {format} entry is unclosed (splat)."));
    }
    if entry.vlir {
        return Err("GEOS VLIR record containers cannot be extracted as a sequential file.".into());
    }
    if !entry.can_extract() {
        return Err(format!(
            "{format} entries of type {} cannot be extracted.",
            entry.file_type
        ));
    }
    let size = entry
        .data_size
        .ok_or_else(|| format!("The file has an invalid or unreadable {format} sector chain."))?;
    let mut result = Vec::with_capacity(size as usize);
    // The directory parser validated this exact chain against these immutable bytes.
    let (mut track, mut sector) = entry.start;
    while track != 0 {
        let index = format.index(directory.tracks, track, sector)?;
        let block = &bytes[index * SECTOR_BYTES..(index + 1) * SECTOR_BYTES];
        result.extend_from_slice(sector_payload(block).ok_or("Invalid final sector length.")?);
        (track, sector) = (block[0], block[1]);
    }
    Ok(result)
}

#[derive(Clone, Copy)]
enum SectorSize {
    Unknown,
    Unavailable,
    Known(u64),
}

fn sector_payload(block: &[u8]) -> Option<&[u8]> {
    // On the last sector byte 1 points to the last used byte inclusively.
    // 1 means no payload; 255 means all 254 bytes. 0 is not a valid endpoint.
    let end = if block[0] == 0 {
        usize::from(block[1]) + 1
    } else {
        SECTOR_BYTES
    };
    block.get(2..end)
}

fn chain_size(
    data: &[u8],
    index_of: impl Fn(u8, u8) -> Result<usize, String>,
    entry: &DirectoryEntry,
    sizes: &mut [SectorSize],
) -> Option<u64> {
    let (mut track, mut sector) = entry.start;
    if track == 0 {
        return (sector == 0 && entry.blocks == 0).then_some(0);
    }
    // Resolve each sector once, even for aliases or damaged chains that merge.
    let mut path = Vec::new();
    let mut suffix = loop {
        let Ok(i) = index_of(track, sector) else {
            break None;
        };
        match sizes[i] {
            SectorSize::Known(size) => break Some(size),
            SectorSize::Unavailable => break None,
            SectorSize::Unknown => {}
        }
        // Also detects a cycle before any of its sectors receive a known size.
        sizes[i] = SectorSize::Unavailable;
        let block = &data[i * SECTOR_BYTES..(i + 1) * SECTOR_BYTES];
        let Some(payload) = sector_payload(block) else {
            break None;
        };
        path.push((i, payload.len()));
        (track, sector) = (block[0], block[1]);
        if track == 0 {
            break Some(0);
        }
    }?;
    for (index, length) in path.into_iter().rev() {
        suffix += length as u64;
        sizes[index] = SectorSize::Known(suffix);
    }
    Some(suffix)
}

fn sectors_on_track(track: u8) -> u8 {
    match track {
        1..=17 => 21,
        18..=24 => 19,
        25..=30 => 18,
        _ => 17,
    }
}

fn sector_index(tracks: u8, track: u8, sector: u8) -> Result<usize, String> {
    if !(1..=tracks).contains(&track) || sector >= sectors_on_track(track) {
        return Err(format!(
            "Invalid D64 track {track}, sector {sector} ({tracks}-track image)."
        ));
    }
    let before: usize = (1..track).map(|t| usize::from(sectors_on_track(t))).sum();
    Ok(before + usize::from(sector))
}

fn is_prologic(tracks: u8, bam: &[u8]) -> bool {
    tracks == 40 && bam[2] == b'P' && &bam[0xb9..0xbb] == b"2P"
}

fn free_blocks(bam: &[u8], tracks: u8, prologic: bool) -> Option<u16> {
    let mut total = 0u16;
    for track in 1..=35 {
        if track == 18 {
            continue;
        } // The 1541 reserves the entire directory track.
        let count = bam[usize::from(track) * 4];
        if count > sectors_on_track(track) {
            return None;
        }
        total += u16::from(count);
    }
    match tracks {
        35 => Some(total),
        40 if prologic => extended_count(&bam[0x90..0xa4]).map(|extra| total + extra),
        40 => {
            // DolphinDOS and SpeedDOS lack a distinguishing signature. Look for a
            // populated map with counts matching the bitmap of the 17 real sectors.
            let dolphin = extended_count(&bam[0xac..0xc0]).filter(|&n| n != 0);
            let speed = extended_count(&bam[0xc0..0xd4]).filter(|&n| n != 0);
            match (dolphin, speed) {
                (Some(n), None) | (None, Some(n)) => Some(total + n),
                (Some(a), Some(b)) if a == b => Some(total + a),
                _ => None,
            }
        }
        _ => None, // No standard extended BAM is known for this geometry.
    }
}

fn extended_count(entries: &[u8]) -> Option<u16> {
    let mut total = 0;
    for entry in entries.chunks_exact(4) {
        let bits = u32::from_le_bytes([entry[1], entry[2], entry[3], 0]);
        if bits >> 17 != 0 || bits.count_ones() != u32::from(entry[0]) {
            return None;
        }
        total += u16::from(entry[0]);
    }
    Some(total)
}

/// Use the same PETSCII alphabet for imported files and new disk headers.
fn encode_field<const N: usize>(text: &str, field: &str) -> Result<[u8; N], String> {
    if text.is_empty() {
        return Err(monkey_commander_domain::trf!(
            "Поле «{field}» не может быть пустым.",
            "{field} cannot be empty."
        ));
    }
    let mut out = [0xa0; N];
    for (i, ch) in text.chars().enumerate() {
        let byte = out.get_mut(i).ok_or_else(|| {
            monkey_commander_domain::trf!(
                "Поле «{field}» вмещает не более {N} символов PETSCII.",
                "{field} can contain up to {N} PETSCII characters."
            )
        })?;
        *byte = (0x20..=0xff)
            .find(|&b| petscii_char(b) == Some(ch.to_ascii_uppercase()))
            .ok_or_else(|| {
                monkey_commander_domain::trf!(
                    "Символ «{ch}» нельзя записать в PETSCII.",
                    "Character “{ch}” cannot be represented in PETSCII."
                )
            })?;
    }
    Ok(out)
}

pub(crate) fn petscii(field: &[u8]) -> String {
    let end = field
        .iter()
        .rposition(|b| !matches!(b, 0 | 0xa0))
        .map_or(0, |i| i + 1);
    let mut text = String::new();
    for &byte in &field[..end] {
        if let Some(character) = petscii_char(byte) {
            text.push(character);
        } else {
            write!(text, "[{byte:02X}]").expect("writing to a String cannot fail");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAM: usize = 357 * 256;
    const FIRST: usize = BAM + 256;

    pub(super) fn blank_image(tracks: u8, sectors: usize) -> Vec<u8> {
        let mut image = vec![0; sectors * 256];
        let bam = &mut image[BAM..FIRST];
        bam[..3].copy_from_slice(&[18, 1, b'A']);
        for track in 1..=tracks.min(35) {
            let pos = usize::from(track) * 4;
            let count = sectors_on_track(track);
            let mut bitmap = (1u32 << count) - 1;
            if track == 18 {
                bitmap &= !3;
            }
            bam[pos] = bitmap.count_ones() as u8;
            bam[pos + 1..pos + 4].copy_from_slice(&bitmap.to_le_bytes()[..3]);
        }
        bam[0x90..0xab].fill(0xa0);
        bam[0x90..0x94].copy_from_slice(b"DISK");
        bam[0xa2..0xa4].copy_from_slice(b"42");
        bam[0xa5..0xa7].copy_from_slice(b"2A");
        image[FIRST + 1] = 0xff;
        image
    }

    fn slot(sector: &mut [u8], number: usize, kind: u8, name: &[u8], blocks: u16) {
        let offset = number * 32;
        sector[offset + 2] = kind;
        sector[offset + 5..offset + 21].fill(0xa0);
        sector[offset + 5..offset + 5 + name.len()].copy_from_slice(name);
        sector[offset + 30..offset + 32].copy_from_slice(&blocks.to_le_bytes());
    }

    #[test]
    fn reads_the_dos_directory_chain_and_preserves_flags_and_order() {
        let mut image = blank_image(35, 683);
        image[BAM..BAM + 2].copy_from_slice(&[1, 0]); // Ignored by DOS.
        image[FIRST..FIRST + 2].copy_from_slice(&[35, 16]); // Can leave track 18.
        slot(&mut image[FIRST..], 0, 0xc2, b"GAME", 258);
        slot(&mut image[FIRST..], 1, 0x00, b"SCRATCHED", 7);
        slot(
            &mut image[FIRST..],
            7,
            0x03,
            &[b'A', 0xc1, 0x5c, 0x0d, 0xff],
            4,
        );
        slot(&mut image[682 * 256..], 7, 0x80, b"SEPARATOR", 0);
        image[682 * 256 + 1] = 0; // Last sector's second link byte is immaterial.

        let directory = parse_directory(&image).unwrap();
        assert_eq!(directory.title, "DISK");
        assert_eq!(directory.id, "42");
        assert_eq!(directory.dos_type, "2A");
        assert_eq!(directory.free_blocks, Some(664));
        assert_eq!(directory.entries.len(), 3);
        let entry = &directory.entries[0];
        assert_eq!(
            (&*entry.name, entry.file_type, entry.blocks),
            ("GAME", "PRG", 258)
        );
        assert!(entry.locked);
        assert!(!entry.splat);
        let entry = &directory.entries[1];
        assert_eq!((&*entry.name, entry.file_type), ("A♠£[0D]π", "USR"));
        assert!(entry.splat);
        assert_eq!(directory.entries[2].file_type, "DEL");
    }

    #[test]
    fn accepts_standard_geometries_with_and_without_the_error_table() {
        for (tracks, sectors) in (35u8..=42).zip((683..=802).step_by(17)) {
            let mut image = blank_image(tracks, sectors);
            let expected = parse_directory(&image).unwrap();
            assert_eq!(expected.tracks, tracks);
            assert_eq!(expected.free_blocks, (tracks == 35).then_some(664));
            image.extend(std::iter::repeat_n(1, sectors));
            assert_eq!(parse_directory(&image).unwrap(), expected);
            image.pop();
            assert!(parse_directory(&image).is_err());
        }
        assert!(parse_directory(&[]).is_err());
    }

    #[test]
    fn extended_free_space_requires_a_recognizable_allocation_map() {
        let mut image = blank_image(40, 768);
        for location in [0xac, 0xc0] {
            image[BAM + location..BAM + location + 4].copy_from_slice(&[2, 5, 0, 0]);
            assert_eq!(parse_directory(&image).unwrap().free_blocks, Some(666));
            image[BAM + location..BAM + location + 4].fill(0);
        }
        image[BAM + 0xac..BAM + 0xb0].copy_from_slice(&[1, 1, 0, 0]);
        image[BAM + 0xc0..BAM + 0xc4].copy_from_slice(&[2, 3, 0, 0]);
        assert_eq!(parse_directory(&image).unwrap().free_blocks, None);
        image[BAM + 0xac..BAM + 0xc4].fill(0);
        image[BAM + 0xc0..BAM + 0xc4].copy_from_slice(&[17, 0, 0, 0]);
        assert_eq!(parse_directory(&image).unwrap().free_blocks, None);
    }

    #[test]
    fn prologic_uses_its_shifted_label_and_contiguous_bam() {
        let mut image = blank_image(40, 768);
        let bam = &mut image[BAM..FIRST];
        bam.copy_within(0x90..0xab, 0xa4);
        bam[2] = b'P';
        bam[0xba] = b'P';
        for entry in bam[0x90..0xa4].chunks_exact_mut(4) {
            entry.copy_from_slice(&[17, 0xff, 0xff, 1]);
        }
        let dir = parse_directory(&image).unwrap();
        assert_eq!(
            (dir.title.as_str(), dir.id.as_str(), dir.dos_type.as_str()),
            ("DISK", "42", "2P")
        );
        assert_eq!(dir.free_blocks, Some(749));
    }

    #[test]
    fn rejects_invalid_or_looping_directory_links_even_with_error_bytes() {
        let mut image = blank_image(35, 683);
        image.extend(std::iter::repeat_n(1, 683));
        for link in [[18, 0], [18, 1], [18, 19], [36, 0], [255, 255]] {
            image[FIRST..FIRST + 2].copy_from_slice(&link);
            assert!(parse_directory(&image).is_err(), "accepted link {link:?}");
        }
        image[FIRST..FIRST + 2].copy_from_slice(&[18, 4]);
        image[BAM + 4 * 256..BAM + 4 * 256 + 2].copy_from_slice(&[18, 1]);
        assert!(parse_directory(&image).is_err());
    }

    #[test]
    fn extracts_named_duplicates_by_slot_and_keeps_exact_program_bytes() {
        let mut image = blank_image(35, 683);
        slot(&mut image[FIRST..], 0, 0x82, b"SAME", 99);
        slot(&mut image[FIRST..], 5, 0xc2, b"SAME", 0);
        image[FIRST + 3..FIRST + 5].copy_from_slice(&[1, 0]);
        image[FIRST + 5 * 32 + 3..FIRST + 5 * 32 + 5].copy_from_slice(&[35, 16]);
        image[0..2].copy_from_slice(&[35, 16]);
        image[2..256].fill(0x55);
        image[2..4].copy_from_slice(&[0x01, 0x08]); // PRG load address.
        let last = 682 * 256;
        image[last..last + 7].copy_from_slice(&[0, 4, 0xaa, 0, 0xbb, 0xcc, 0xdd]);
        let entries = parse_directory(&image).unwrap().entries;
        assert_eq!(entries[0].data_size, Some(257));
        assert_eq!(entries[1].data_size, Some(3));
        assert_ne!(entries[0].slot, entries[1].slot);
        let payload = extract_file(&image, entries[0].slot).unwrap();
        assert_eq!(payload.len(), 257);
        assert_eq!(&payload[..254], &image[2..256]);
        assert_eq!(&payload[254..], &[0xaa, 0, 0xbb]);
        assert_eq!(
            extract_file(&image, entries[1].slot).unwrap(),
            [0xaa, 0, 0xbb]
        );
        assert!(extract_file(&image, usize::MAX).is_err());
    }

    #[test]
    fn accepts_unallocated_empty_and_exact_final_sector_lengths() {
        let mut image = blank_image(35, 683);
        slot(&mut image[FIRST..], 0, 0x81, b"EMPTY", 0);
        let slot_id = parse_directory(&image).unwrap().entries[0].slot;
        assert!(extract_file(&image, slot_id).unwrap().is_empty());
        image[FIRST + 4] = 5; // Null track must also have a null sector.
        assert!(extract_file(&image, slot_id).is_err());
        image[FIRST + 3..FIRST + 5].copy_from_slice(&[1, 0]);
        for (marker, expected) in [(1, 0), (2, 1), (254, 253), (255, 254)] {
            image[1] = marker;
            let bytes = extract_file(&image, slot_id).unwrap();
            assert_eq!(bytes.len(), expected);
            assert_eq!(
                parse_directory(&image).unwrap().entries[0].data_size,
                Some(expected as u64)
            );
        }
        image[1] = 0;
        assert!(extract_file(&image, slot_id).is_err());
    }

    #[test]
    fn damaged_file_chains_do_not_hide_healthy_files() {
        let mut image = blank_image(35, 683);
        image.extend(std::iter::repeat_n(1, 683));
        image[FIRST..FIRST + 2].copy_from_slice(&[18, 4]);
        slot(&mut image[FIRST..], 0, 0x83, b"BAD", 2);
        slot(&mut image[FIRST..], 1, 0x83, b"GOOD", 1);
        image[FIRST + 3..FIRST + 5].copy_from_slice(&[1, 0]);
        image[FIRST + 32 + 3..FIRST + 32 + 5].copy_from_slice(&[1, 1]);
        image[256..259].copy_from_slice(&[0, 2, 0x42]);
        image[512..514].copy_from_slice(&[1, 0]);
        image[683 * 256 + 3] = 5; // Captured sector at 1/3 has a read checksum error.
        for bad_link in [[1, 2], [1, 21], [36, 0], [18, 0], [18, 1], [18, 4], [1, 3]] {
            image[0..2].copy_from_slice(&bad_link);
            let entries = parse_directory(&image).unwrap().entries;
            assert_eq!(entries[0].data_size, None, "{bad_link:?}");
            assert!(
                extract_file(&image, entries[0].slot).is_err(),
                "{bad_link:?}"
            );
            assert_eq!(extract_file(&image, entries[1].slot).unwrap(), [0x42]);
        }
    }

    #[test]
    fn entries_in_a_damaged_directory_sector_never_follow_its_links() {
        let mut image = blank_image(35, 683);
        image.extend(std::iter::repeat_n(1, 683));
        let second = BAM + 4 * 256;
        image[FIRST..FIRST + 2].copy_from_slice(&[18, 4]);
        slot(&mut image[FIRST..], 0, 0x82, b"HEALTHY", 1);
        slot(&mut image[second..], 0, 0x82, b"DAMAGED", 1);
        // Even a pointer to a confirmed healthy data sector cannot be trusted here.
        for dir_sector in [FIRST, second] {
            image[dir_sector + 3..dir_sector + 5].copy_from_slice(&[1, 0]);
        }
        image[..3].copy_from_slice(&[0, 2, 42]);
        image[second..second + 2].copy_from_slice(&[200, 200]);
        let error_byte = 683 * 256 + second / 256;
        image[error_byte] = 9;
        let entries = parse_directory(&image).unwrap().entries;
        assert_eq!(entries.len(), 2);
        assert_eq!(extract_file(&image, entries[0].slot).unwrap(), [42]);
        assert_eq!(entries[1].name, "DAMAGED");
        assert_eq!(entries[1].data_size, None);
        assert!(!entries[1].can_extract());
        assert!(
            extract_file(&image, entries[1].slot)
                .unwrap_err()
                .contains("directory sector")
        );

        image[second..second + 2].copy_from_slice(&[0, 255]);
        image[error_byte] = 8; // Write protection leaves directory data readable.
        assert_eq!(extract_file(&image, entries[1].slot).unwrap(), [42]);
    }

    #[test]
    fn exports_rel_data_only_and_keeps_nonsequential_entries_inspectable() {
        let mut image = blank_image(35, 683);
        slot(&mut image[FIRST..], 0, 0x84, b"RECORDS", 2);
        image[FIRST + 3..FIRST + 5].copy_from_slice(&[1, 0]);
        image[FIRST + 21..FIRST + 24].copy_from_slice(&[1, 1, 2]);
        image[..6].copy_from_slice(&[0, 5, 0x31, 0, 0x32, 0]);
        image[256..512].fill(0x99);
        slot(&mut image[FIRST..], 1, 0x83, b"GEOS", 2);
        image[FIRST + 32 + 21..FIRST + 32 + 25].copy_from_slice(&[1, 1, 1, 3]);
        slot(&mut image[FIRST..], 2, 0x02, b"OPEN", 1);
        slot(&mut image[FIRST..], 3, 0x80, b"DEL", 0);
        slot(&mut image[FIRST..], 4, 0x86, b"OTHER", 0);
        let entries = parse_directory(&image).unwrap().entries;
        assert!(entries[0].can_extract());
        assert_eq!(entries[0].data_size, Some(4));
        assert_eq!(
            extract_file(&image, entries[0].slot).unwrap(),
            [0x31, 0, 0x32, 0]
        );
        for entry in &entries[1..] {
            assert!(!entry.can_extract());
            assert_eq!(entry.data_size, None);
            assert!(extract_file(&image, entry.slot).is_err());
        }
        assert!(
            extract_file(&image, entries[2].slot)
                .unwrap_err()
                .contains("unclosed")
        );
    }
}
