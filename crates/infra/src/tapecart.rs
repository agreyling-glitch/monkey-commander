mod writer;
pub use writer::create_blank;
pub use crate::disk_import::tapecart_destination as is_destination;
pub(crate) use writer::import;
pub(crate) const MAX_IMAGE_BYTES: usize = HEADER + MAX_FLASH;
use monkey_commander_domain::remote::is_remote;
use std::{io, path::Path};

// OneLoad64 v5 uses the P1X3Lnet browser directory inside a v1 Tapecart flash image.
const HEADER: usize = 216;
const MAX_FLASH: usize = 2 * 1024 * 1024;
const DIRECTORY: usize = 47;

pub struct Game {
    pub(crate) filename: String,
    load: [u8; 2],
    data: std::ops::Range<usize>,
}

impl Game {
    pub fn filename(&self) -> &str {
        &self.filename
    }

    pub fn load_address(&self) -> u16 {
        u16::from_le_bytes(self.load)
    }

    pub fn prg_size(&self) -> u64 {
        self.data.len() as u64 + 2
    }
}

pub fn is_game(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("prg"))
        && path
            .parent()
            .is_some_and(monkey_commander_domain::paths::is_tapecart)
        && crate::archive::location(path).is_some_and(|(volume, member)| {
            monkey_commander_domain::paths::is_tapecart(&volume) && !member.as_os_str().is_empty()
        })
}

pub struct Volume {
    bytes: Vec<u8>,
    pub games: Vec<Game>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl Volume {
    pub fn open(path: &Path) -> io::Result<Self> {
        let limit = HEADER + MAX_FLASH;
        let (bytes, size) = if is_remote(path) {
            crate::xfer::read_limited(path, limit + 1)?
        } else {
            crate::archive::read(path, limit, false, &Default::default())?
        };
        if size != bytes.len() as u64 || bytes.len() > limit {
            return Err(invalid("Invalid Tapecart image size"));
        }
        Self::parse(bytes)
    }

    fn parse(bytes: Vec<u8>) -> io::Result<Self> {
        if bytes.len() < HEADER || &bytes[..18] != b"tapecartImage\r\n\x1a\x01\0" {
            return Err(invalid("Expected a version 1 Tapecart image"));
        }
        let flash = &bytes[HEADER..];
        let declared = u32::from_le_bytes(bytes[212..216].try_into().unwrap()) as usize;
        if declared != flash.len() || declared > MAX_FLASH {
            return Err(invalid("Invalid Tapecart flash length"));
        }
        if flash.get(2..31) != Some(b"TapcrtFileSysBrowser-P1X3Lnet") {
            return Err(invalid(
                "This Tapecart image does not contain a OneLoad64 browser directory",
            ));
        }
        let mut games = Vec::new();
        let mut filenames = std::collections::HashSet::new();
        let mut pos = DIRECTORY;
        let mut directory_limit = flash.len();
        loop {
            // The final end-marker can occupy just the last 17 bytes of the directory block.
            if flash.get(pos..pos + 17).is_some_and(|marker| marker.iter().all(|&b| b == 0xff)) { break; }
            let record = flash
                .get(..directory_limit)
                .and_then(|area| area.get(pos..pos + 32))
                .ok_or_else(|| invalid("Truncated Tapecart game directory"))?;
            if record[16] != 1 {
                return Err(invalid("Unsupported Tapecart directory entry"));
            }
            let offset = usize::from(u16::from_le_bytes([record[17], record[18]])) * 256;
            let length = u32::from_le_bytes([record[19], record[20], record[21], 0]) as usize;
            let load = [record[22], record[23]];
            if offset < pos + 32
                || length == 0
                || offset + length > flash.len()
                || usize::from(u16::from_le_bytes(load)) + length > 65536
            {
                return Err(invalid("Invalid Tapecart program range"));
            }
            let name: String = record[..16]
                .iter()
                .copied()
                .take_while(|&b| b != 0)
                .map(|b| match b {
                    b'A'..=b'Z' => char::from(b.to_ascii_lowercase()),
                    b'a'..=b'z' => char::from(b.to_ascii_uppercase()),
                    0x20..=0x7e => char::from(b),
                    0xa0 => ' ',
                    _ => '�',
                })
                .collect();
            let mut stem = name
                .trim_end()
                .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
            if stem.is_empty() {
                stem.push_str("Game");
            }
            if monkey_commander_domain::rename::validate_name(&format!("{stem}.prg")).is_some() {
                stem.insert(0, '_');
            }
            let mut filename = format!("{stem}.prg");
            let mut suffix = 2;
            while !filenames.insert(filename.to_lowercase()) {
                filename = format!("{stem} ({suffix}).prg");
                suffix += 1;
            }
            games.push(Game {
                filename,
                load,
                data: HEADER + offset..HEADER + offset + length,
            });
            directory_limit = directory_limit.min(offset);
            pos += 32;
        }
        Ok(Self { bytes, games })
    }

    pub fn program(&self, index: usize) -> Option<Vec<u8>> {
        let game = self.games.get(index)?;
        let mut prg = Vec::with_capacity(2 + game.data.len());
        prg.extend_from_slice(&game.load);
        prg.extend_from_slice(&self.bytes[game.data.clone()]);
        Some(prg)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn fixture() -> Vec<u8> {
        let mut bytes = vec![0xff; HEADER + 1024];
        bytes[..18].copy_from_slice(b"tapecartImage\r\n\x1a\x01\0");
        bytes[212..216].copy_from_slice(&1024u32.to_le_bytes());
        bytes[HEADER + 2..HEADER + 31].copy_from_slice(b"TapcrtFileSysBrowser-P1X3Lnet");
        let start = HEADER + DIRECTORY;
        bytes[start..start + 32].fill(0);
        bytes[start..start + 4].copy_from_slice(b"gAME");
        bytes[start + 16..start + 24].copy_from_slice(&[1, 2, 0, 3, 0, 0, 1, 8]);
        bytes[HEADER + 512..HEADER + 515].copy_from_slice(&[11, 22, 33]);
        bytes
    }

    #[test]
    fn reads_game_and_rejects_damaged_ranges() {
        let volume = Volume::parse(fixture()).unwrap();
        assert_eq!(volume.games[0].filename, "Game.prg");
        assert_eq!(volume.program(0).unwrap(), [1, 8, 11, 22, 33]);
        assert!(volume.program(1).is_none());
        for (offset, value) in [
            (0, 0),
            (212, 42),
            (HEADER + 2, 0),
            (HEADER + DIRECTORY + 17, 0),
            (HEADER + DIRECTORY + 19 + 2, 1),
            (HEADER + DIRECTORY + 32, 0),
        ] {
            let mut bad = fixture();
            bad[offset] = value;
            assert!(Volume::parse(bad).is_err());
        }
    }

    #[test]
    #[ignore = "set ONELOAD64_ROOT to the OneLoad64 v5 collection"]
    fn oneload64_collection_matches_reference_programs() {
        use sha2::{Digest, Sha256};
        use std::{collections::HashSet, fs};
        let base = std::path::PathBuf::from(std::env::var_os("ONELOAD64_ROOT").unwrap())
            .join("AlternativeFormats");
        let files = |dir: &str, ext: &str| {
            fs::read_dir(base.join(dir))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext)))
                .collect::<Vec<_>>()
        };
        let reference: HashSet<_> = files("PRGs/Crunched", "prg")
            .into_iter()
            .map(|p| Sha256::digest(fs::read(p).unwrap()))
            .collect();
        let volumes = files("Tapecart", "tcrt");
        assert_eq!(volumes.len(), 26);
        let mut count = 0;
        for path in volumes {
            let volume = Volume::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            // A no-op repack must preserve the collection, including its own browser.
            assert_eq!(import(&volume.bytes, &[], false).unwrap().image, volume.bytes);
            let cancel = Default::default();
            let entries = crate::archive::read_dir(&path, &cancel).unwrap();
            assert_eq!(entries.len(), volume.games.len());
            let selected = &entries[entries.len() / 2];
            assert!(is_game(&selected.path));
            let (program, size) = crate::archive::read(&selected.path, 65538, false, &cancel).unwrap();
            assert_eq!(size, selected.size);
            assert!(reference.contains(&Sha256::digest(program)));
            for (index, game) in volume.games.iter().enumerate() {
                assert!(
                    reference.contains(&Sha256::digest(volume.program(index).unwrap())),
                    "{}",
                    game.filename
                );
                count += 1;
            }
        }
        assert_eq!(count, 2145);
    }
}
