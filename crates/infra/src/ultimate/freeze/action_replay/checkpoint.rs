use super::*;

const BASIC: &[u8] = b"\x01\x08\x0b\x08\x0a\x00\x9e2061\0\0\0";
const SPLIT: &[u8] = b"\x78\xe6\x01\xa2";
const COPY: &[u8] =
    b"\xa0\x00\xb9\x47\x08\x99\x00\xd0\xc8\xd0\xf7\xee\x16\x08\xee\x19\x08\xca\xd0\xee\xc6\x01";
const DISK_CALL: &[u8] = b"\x20\x38\x08\xc8\x84\xb9\xa9\x08\x48\xa9\x0c\x48\x8a\x4c\xd5\xff\xa5\xbb\xd0\x02\xc6\xbc\xc6\xbb\xe6\xb7\xa9\x31\x91\xbb\x60";
const RESTORE: &[u8] = b"\x78\xa9\x7f\x8d\x0d\xdd\xa9\x34\x85\x01\xa2\x0c\xa0";
const FULL: usize = 0xd000 - 0x0801 + 2;

// The v5 backwards copy starts at LDA abs,Y. Its operands give the
// high-water mark even when DOS has closed a prematurely ended chain.
fn end(data: &[u8]) -> Result<usize, String> {
    if data.len() < 50
        || !data.starts_with(BASIC)
        || !data[14..].starts_with(RESTORE)
        || data[28] != 0xb9
        || data[31] != 0x99
        || data[32] != !data[27]
        || !data[33..]
            .starts_with(b"\xff\x88\xc0\xff\xd0\xf5\xce\x20\x08\xce\x1d\x08\xec\x1d\x08\xd0\xea")
    {
        return Err("Unexpected Action Replay v5 restore loader.".into());
    }
    Ok(usize::from(u16::from_le_bytes([data[29], data[30]])) + usize::from(data[27]))
}

pub fn validate_save(data: &[u8]) -> Result<(), String> {
    if data
        .strip_prefix(BASIC)
        .is_some_and(|b| b.starts_with(SPLIT))
    {
        return Err("This save needs 1MCSAVE. Import the complete two-part D64.".into());
    }
    if data.len() > FULL || data.len() + 0x800 != end(data)? + 2 {
        return Err("Incomplete or split Action Replay backup. Check the original disk.".into());
    }
    Ok(())
}

// Standalone extraction for diagnostic disks which can also contain the game.
pub fn extract(disk: &[u8], name: &str) -> Result<Vec<u8>, String> {
    if disk.len() != DISK_SIZE || name.trim().is_empty() {
        return Err("Expected a named PRG on a standard D64.".into());
    }
    let dir = d64::parse_directory(disk)?;
    let mut entries = dir
        .entries
        .iter()
        .filter(|e| e.name.eq_ignore_ascii_case(name));
    let e = entries.next().ok_or("Backup missing from disk")?;
    if entries.next().is_some() || !e.runnable_prg() {
        return Err("Incomplete or ambiguous backup.".into());
    }
    let data = d64::extract_file(disk, e.slot)?;
    validate_save(&data)?;
    Ok(data)
}

enum Save {
    Single(Vec<u8>),
    Pair(Vec<u8>, Vec<u8>),
}

fn parse(disk: &[u8]) -> Result<Save, String> {
    if disk.len() != DISK_SIZE {
        return Err("Expected a complete 35-track Action Replay D64.".into());
    }
    let dir = d64::parse_directory(disk)?;
    if dir.entries.iter().any(|e| !e.runnable_prg()) {
        return Err("The checkpoint disk contains an unfinished or non-program file.".into());
    }
    d64::audit_checkpoint(disk, &dir)?;
    let (mut first, mut second) = (None, None);
    for entry in dir.entries {
        let dest = match entry.name.as_str() {
            NAME if first.is_none() => &mut first,
            "1MCSAVE" if second.is_none() => &mut second,
            _ => return Err("Duplicate or unexpected checkpoint file.".into()),
        };
        *dest = Some(d64::extract_file(disk, entry.slot)?);
    }
    let first = first.ok_or("Missing MCSAVE.")?;
    let Some(second) = second else {
        validate_save(&first)?;
        return Ok(Save::Single(first));
    };
    if second.len() != FULL {
        return Err("Incomplete 1MCSAVE. Expected RAM through $CFFF.".into());
    }
    let top = end(&second)?;
    // Part one copies bytes from $0847 (file offset 72) under I/O at
    // $D000. The split writer includes eight trailing bytes.
    if !(0xd000..0xe000).contains(&top)
        || first.len() != top - 0xd000 + 72 + 2 + 8
        || !first.starts_with(BASIC)
        || !first[14..].starts_with(SPLIT)
        || usize::from(first[18]) != (first.len() - 72).div_ceil(256)
        || first[19..41] != *COPY
        || first[41..72] != *DISK_CALL
    {
        return Err("Incomplete MCSAVE or mismatched Action Replay v5 parts.".into());
    }
    Ok(Save::Pair(first, second))
}

pub(super) fn backup(disk: &[u8], expect_pair: bool) -> Result<Vec<u8>, String> {
    match parse(disk)? {
        Save::Single(prg) if !expect_pair => Ok(prg),
        Save::Single(_) => Err("Missing 1MCSAVE.".into()),
        Save::Pair(..) => Ok(disk.to_vec()),
    }
}

pub fn validate_disk(disk: &[u8]) -> Result<(), String> {
    pair(disk).map(drop)
}

fn pair(disk: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    match parse(disk)? {
        Save::Pair(a, b) => Ok((a, b)),
        Save::Single(_) => Err("Expected a two-part Action Replay disk.".into()),
    }
}

fn basic(s: &str) -> bool {
    s.contains("COMMODORE 64 BASIC") && s.contains("READY.") && !s.contains("ERROR")
}

impl UltimateClient {
    fn load_part(&self, prg: &[u8]) -> Result<(), String> {
        let data = &prg[2..];
        for (i, chunk) in data.chunks(4096).enumerate() {
            self.freeze_write(0x801 + (i * 4096) as u16, chunk)?;
        }
        // Writes reach RAM under BASIC, reads there return ROM.
        let read = self.freeze_read(0x801, data.len())?;
        let lo = data.len().min(0xa000 - 0x801);
        let hi = data.len().min(0xc000 - 0x801);
        if read[..lo] != data[..lo] || read[hi..] != data[hi..] {
            return Err("Action Replay RAM verification failed.".into());
        }
        self.ar_type(b"SYS2061\r")
    }

    pub fn restore_action_replay_disk(&self, disk: &[u8]) -> Result<(), String> {
        let (mut first, second) = pair(disk)?;
        // Replace JSR $0838 only in this RAM copy. CLI / RTS lets BASIC
        // acknowledge the relocation before we supply part two directly.
        first[41..43].copy_from_slice(&[0x58, 0x60]);
        let _guard = self.lock_mount_changes()?;
        self.check_freeze_menu()?;
        if self.video_standard()?.current != "PAL" {
            return Err("Action Replay restore requires PAL.".into());
        }
        self.put_machine_or_drive_command("machine:reset", false)?;
        self.clear_sid();
        thread::sleep(Duration::from_secs(2));
        let startup = |s: &str| {
            visible_cartridge(s) == Some(Detection::Startup) && s.contains("F3 - NORMAL RESET")
        };
        self.ar_wait(8, "BASIC or Action Replay startup", |s| {
            basic(s) || startup(s)
        })?;
        if startup(&self.ar_screen()?) {
            if self.freeze_read(0x28d, 1)?[0] & 1 != 0 {
                return Err("Release Shift Lock and retry the restore.".into());
            }
            self.menu_tap(vec!["f3"])?;
        }
        self.ar_wait(8, "fresh BASIC", |s| basic(s) && !s.contains("SYS2061"))?;
        self.load_part(&first)?;
        self.ar_wait(8, "part one to return to BASIC", |s| {
            basic(s)
                && s.split_once("SYS2061")
                    .is_some_and(|(_, tail)| tail.contains("READY."))
        })?;
        self.load_part(&second)?;
        self.ar_wait(8, "part two to leave BASIC", |s| {
            !s.contains("COMMODORE 64 BASIC") && !s.contains("READY.")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn disk(files: &[(&str, &[u8])]) -> Vec<u8> {
        let files: Vec<_> = files
            .iter()
            .map(|&(name, data)| d64::ImportFile {
                name,
                data,
                file_type: d64::ImportType::Prg,
            })
            .collect();
        d64::import_files(&d64::checkpoint_image().unwrap(), &files, false)
            .unwrap()
            .image
    }
    fn loader(high: u8) -> Vec<u8> {
        let mut b = [
            BASIC,
            RESTORE,
            b"\xc8\xb9\xaa",
            &[high],
            b"\x99\x37\xff\x88\xc0\xff\xd0\xf5\xce\x20\x08\xce\x1d\x08\xec\x1d\x08\xd0\xea",
        ]
        .concat();
        b.resize((end(&b).unwrap() + 2 - 0x800).min(FULL), 0);
        b
    }
    #[test]
    fn restore_pair_in_order() {
        let mut first = [BASIC, SPLIT, &[14], COPY, DISK_CALL].concat();
        first.resize(3524, 0);
        let second = loader(0xdc);
        let image = disk(&[(NAME, &first), ("1MCSAVE", &second)]);
        let (client, server) = crate::ultimate::tests::replay_machine(first, second);
        assert!(client.restore_action_replay_disk(&image[..100]).is_err());
        client.restore_action_replay_disk(&image).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn validate_whole_checkpoint() {
        let single = loader(0x70);
        let one = disk(&[(NAME, &single)]);
        assert_eq!(backup(&one, false).unwrap(), single);
        assert!(backup(&one, true).is_err());
        assert!(validate_save(&single[..single.len() - 1]).is_err());
        let mut a = [BASIC, SPLIT, &[14], COPY, DISK_CALL].concat();
        a.resize(3524, 0);
        let b = loader(0xdc);
        let good = disk(&[("1MCSAVE", &b), (NAME, &a)]);
        assert_eq!(backup(&good, false).unwrap(), good);
        assert!(validate_save(&a).is_err() && validate_save(&b).is_err());
        for bad in [
            disk(&[(NAME, &a)]),
            disk(&[("1MCSAVE", &b)]),
            disk(&[(NAME, &a[..2826]), ("1MCSAVE", &b)]),
            disk(&[(NAME, &a), ("1MCSAVE", &b[..12827])]),
            disk(&[(NAME, &a), ("1MCSAVE", &b), ("OTHER", &a)]),
        ] {
            assert!(backup(&bad, false).is_err());
        }
        let offset = d64::parse_directory(&good).unwrap().entries[0].slot * 32;
        for index in [offset + 2, offset + 30, 357 * 256 + 4, 358 * 256 + 1] {
            let mut damaged = good.clone();
            damaged[index] ^= if index == offset + 2 { 128 } else { 1 };
            assert!(validate_disk(&damaged).is_err());
        }
        let mut overlap = good.clone();
        overlap.copy_within(offset + 3..offset + 5, offset + 35);
        assert!(validate_disk(&overlap).is_err());
    }
}
