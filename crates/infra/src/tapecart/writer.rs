//! TCRT v1 images using the P1X3Lnet browser's 4 KiB allocation blocks.
use super::{DIRECTORY, HEADER, MAX_FLASH, Volume};
use crate::{d64::ImportResult, disk_import, safe_write};
use monkey_commander_domain::{paths, remote, rename};
use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
};

const BLOCK: usize = 4096;
const FIRST_GAME: usize = 5 * BLOCK;
const BROWSER: &[u8] = include_bytes!("../../../../assets/tapecart-browser-v1.5.bin");

fn field(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.len() > 16 || !text.bytes().all(|b| (32..=126).contains(&b)) {
        return Err(format!(
            "“{text}” must fit in 1–16 printable ASCII characters."
        ));
    }
    Ok(())
}

fn set_length(image: &mut [u8]) {
    let length = (image.len() - HEADER) as u32;
    image[212..216].copy_from_slice(&length.to_le_bytes());
}

fn blank(label: &str) -> Result<Vec<u8>, String> {
    field(label)?;
    let mut image = vec![0; HEADER + FIRST_GAME];
    image[..18].copy_from_slice(b"tapecartImage\r\n\x1a\x01\0");
    image[20..22].copy_from_slice(&((BLOCK + BROWSER.len()) as u16).to_le_bytes());
    image[22..24].copy_from_slice(&0x2800u16.to_le_bytes());
    image[24..40].fill(b' ');
    image[24..24 + label.len()].copy_from_slice(label.as_bytes());
    let flash = &mut image[HEADER..];
    flash.fill(0xff);
    flash[..31].copy_from_slice(b"\x02\x10TapcrtFileSysBrowser-P1X3Lnet");
    flash[31..DIRECTORY]
        .copy_from_slice(&[0xfe, 16, 0, 0, 64, 0, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    flash[BLOCK..BLOCK + BROWSER.len()].copy_from_slice(BROWSER);
    // Keep the browser redistribution notice with the image, in its reserved
    // system-file blocks beyond the executable bytes loaded by the C64.
    let notice = include_bytes!("../../../../assets/tapecart-browser-LICENSE.txt");
    let offset = BLOCK + BROWSER.len();
    flash[offset..offset + notice.len()].copy_from_slice(notice);
    set_length(&mut image);
    Ok(image)
}

pub fn create_blank(folder: &Path, filename: &str, label: &str) -> Result<PathBuf, String> {
    if let Some(reason) = rename::validate_name(filename) {
        return Err(format!("Filename: {reason}"));
    }
    if filename.eq_ignore_ascii_case(".tcrt") {
        return Err("Enter a filename before .tcrt.".into());
    }
    let filename = if paths::is_tapecart(Path::new(filename)) {
        filename.to_owned()
    } else {
        format!("{filename}.tcrt")
    };
    if let Some(reason) = rename::validate_name(&filename) {
        return Err(format!("Filename: {reason}"));
    }
    let image = blank(label)?;
    if let Some((site, directory)) = remote::split(folder) {
        return disk_import::create_blank_on_ultimate(site, directory, &filename, &image);
    }
    if !folder.is_dir() {
        return Err("Choose an existing folder.".into());
    }
    let dest = folder.join(filename);
    safe_write::create_staged(&dest, |out, _| {
        out.write_all(&image)?;
        out.sync_all()
    })
    .map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(dest)
}

pub(crate) fn import(
    original: &[u8],
    files: &[(String, Vec<u8>)],
    overwrite: bool,
) -> Result<ImportResult, String> {
    let volume = Volume::parse(original.to_vec()).map_err(|e| e.to_string())?;
    let flash = &original[HEADER..];
    if flash.len() < FIRST_GAME || flash[31..37] != [0xfe, 16, 0, 0, 64, 0] {
        return Err("Unsupported Tapecart browser layout.".into());
    }
    // Repack only a standard contiguous bundle. Preserve the existing boot program and
    // all original file records, including PETSCII names that differ from their display names.
    let mut entries = Vec::new();
    let mut next = FIRST_GAME;
    for (i, game) in volume.games.iter().enumerate() {
        if game.data.start != HEADER + next {
            return Err("Unsupported Tapecart allocation layout.".into());
        }
        next += game.data.len().next_multiple_of(BLOCK);
        let start = HEADER + DIRECTORY + i * 32;
        let record: [u8; 32] = original[start..start + 32].try_into().unwrap();
        entries.push((game.filename.clone(), record, &original[game.data.clone()]));
    }
    let directory_end = DIRECTORY + entries.len() * 32;
    if directory_end > BLOCK || flash[directory_end..BLOCK].iter().any(|&b| b != 0xff) {
        return Err("Unsupported data after the Tapecart directory.".into());
    }
    if next != flash.len() {
        return Err("Unsupported trailing Tapecart data.".into());
    }
    let mut result = ImportResult {
        image: Vec::new(),
        inserted: 0,
        replaced: 0,
        skipped: 0,
    };
    let mut names = HashSet::new();
    for (name, prg) in files {
        field(name)?;
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(format!("Duplicate selection: {name}.prg"));
        }
        let filename = format!("{name}.prg");
        let existing = entries
            .iter()
            .position(|(n, _, _)| n.eq_ignore_ascii_case(&filename));
        if existing.is_some() && !overwrite {
            result.skipped += 1;
            continue;
        }
        if prg.len() < 3 || u16::from_le_bytes([prg[0], prg[1]]) as usize + prg.len() - 2 > 65536 {
            return Err(format!(
                "{filename}: invalid C64 load address or program length."
            ));
        }
        let mut record = [0; 32];
        for (out, b) in record.iter_mut().zip(name.bytes()) {
            *out = if b.is_ascii_alphabetic() { b ^ 32 } else { b };
        }
        record[16] = 1;
        record[19..22].copy_from_slice(&((prg.len() - 2) as u32).to_le_bytes()[..3]);
        record[22..24].copy_from_slice(&prg[..2]);
        let entry = (filename, record, &prg[2..]);
        if let Some(i) = existing {
            entries[i] = entry;
            result.replaced += 1;
        } else {
            entries.push(entry);
            result.inserted += 1;
        }
    }
    if entries.len() > 126 {
        return Err("A Tapecart volume holds up to 126 PRGs.".into());
    }
    let mut image = original[..HEADER + FIRST_GAME].to_vec();
    image[HEADER + DIRECTORY..HEADER + BLOCK].fill(0xff);
    for (i, (_, mut record, data)) in entries.into_iter().enumerate() {
        let offset = image.len() - HEADER;
        let end = offset + data.len().next_multiple_of(BLOCK);
        if end > MAX_FLASH {
            return Err("The PRGs exceed the 2 MiB Tapecart capacity.".into());
        }
        record[17..19].copy_from_slice(&((offset / 256) as u16).to_le_bytes());
        let start = HEADER + DIRECTORY + i * 32;
        image[start..start + 32].copy_from_slice(&record);
        image.extend_from_slice(data);
        image.resize(HEADER + end, 0xff);
    }
    set_length(&mut image);
    result.image = image;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_and_flash_capacity() {
        let empty = blank("TEST").unwrap();
        let files: Vec<_> = (0..126)
            .map(|i| (format!("Game{i}"), vec![1, 8, 42]))
            .collect();
        let full = import(&empty, &files, false).unwrap().image;
        assert_eq!(Volume::parse(full.clone()).unwrap().games.len(), 126);
        assert!(import(&full, &[("Extra".into(), vec![1, 8, 1])], false).is_err());
        assert!(
            import(
                &empty,
                &(0..33)
                    .map(|i| (format!("Big{i}"), vec![0; 65538]))
                    .collect::<Vec<_>>(),
                false
            )
            .is_err()
        );
        assert!(
            import(
                &empty,
                &[("name-too-long-for-volume".into(), vec![1, 8, 0])],
                false
            )
            .is_err()
        );
        assert!(import(&empty, &[("invalid".into(), vec![255, 255, 1, 2])], false).is_err());
    }
}
