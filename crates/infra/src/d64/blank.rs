use super::{SECTOR_BYTES, encode_field, sectors_on_track};
use monkey_commander_domain::{paths, remote, rename, tr, trf};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(super) struct BlankDisk {
    filename: String,
    label: [u8; 16],
    id: [u8; 2],
}

impl BlankDisk {
    pub(super) fn new(filename: &str, label: &str, id: &str) -> Result<Self, String> {
        let check_name = |name: &str| match rename::validate_name(name) {
            Some(reason) => Err(trf!("Имя файла: {reason}", "Filename: {reason}")),
            None => Ok(()),
        };
        check_name(filename)?;
        if filename.eq_ignore_ascii_case(".d64") {
            return Err(tr!(
                "Введите имя файла перед .d64.",
                "Enter a filename before .d64."
            )
            .into());
        }
        let filename = if Path::new(filename)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("d64"))
        {
            filename.to_owned()
        } else {
            let with_suffix = format!("{filename}.d64");
            check_name(&with_suffix)?;
            with_suffix
        };
        if id.chars().count() != 2 {
            return Err(tr!(
                "Идентификатор диска должен содержать два символа PETSCII.",
                "The disk ID must contain exactly two PETSCII characters."
            )
            .into());
        }
        Ok(Self {
            filename,
            label: encode_field(label, tr!("Метка диска", "Disk label"))?,
            id: encode_field(id, tr!("Идентификатор диска", "Disk ID"))?,
        })
    }

    pub(super) fn image(&self) -> Vec<u8> {
        let mut bytes = vec![0u8; 683 * SECTOR_BYTES];
        let bam_offset = 17 * 21 * SECTOR_BYTES;
        let bam = &mut bytes[bam_offset..bam_offset + SECTOR_BYTES];
        bam[..3].copy_from_slice(&[18, 1, b'A']);
        for track in 1..=35 {
            let sectors = sectors_on_track(track);
            let mut free = (1u32 << sectors) - 1;
            if track == 18 {
                free &= !3; // The BAM at 18/0 and the empty directory at 18/1.
            }
            let offset = usize::from(track) * 4;
            bam[offset] = free.count_ones() as u8;
            bam[offset + 1..offset + 4].copy_from_slice(&free.to_le_bytes()[..3]);
        }
        bam[0x90..0xab].fill(0xa0);
        bam[0x90..0xa0].copy_from_slice(&self.label);
        bam[0xa2..0xa4].copy_from_slice(&self.id);
        bam[0xa5..0xa7].copy_from_slice(b"2A");
        bytes[bam_offset + SECTOR_BYTES + 1] = 0xff;
        bytes
    }
}

pub fn validate_blank_fields(filename: &str, label: &str, id: &str) -> Result<(), String> {
    BlankDisk::new(filename, label, id).map(|_| ())
}

pub(super) fn scratch_image() -> Result<Vec<u8>, String> {
    Ok(BlankDisk::new("checkpoint.d64", "MC SAVE", "MC")?.image())
}

/// Publish one new 35-track image in an existing native or Ultimate folder.
pub fn create_blank(
    folder: &Path,
    filename: &str,
    label: &str,
    id: &str,
) -> Result<PathBuf, String> {
    let disk = BlankDisk::new(filename, label, id)?;
    if let Some((site, path)) = remote::split(folder) {
        return crate::disk_import::create_blank_on_ultimate(
            site,
            path,
            &disk.filename,
            &disk.image(),
        );
    }
    if folder.as_os_str().is_empty()
        || remote::is_remote(folder)
        || remote::is_d64_view(folder)
        || paths::is_smb_server(folder)
        || !folder.is_dir()
    {
        return Err(tr!(
            "Откройте обычную папку или папку FTP на Ultimate.",
            "Open a local folder or an Ultimate FTP folder first."
        )
        .into());
    }
    let dest = folder.join(&disk.filename);
    let image = disk.image();
    crate::safe_write::create_staged(&dest, |out, _| {
        out.write_all(&image)?;
        out.sync_all()
    })
    .map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            trf!(
                "Имя «{}» уже занято.",
                "A file or folder named “{}” already exists.",
                disk.filename
            )
        } else {
            format!("{}: {e}", dest.display())
        }
    })?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d64::{ImportFile, ImportType, import_files, parse_directory};
    use std::fs;

    /// Two competing creators must not both succeed or leave partial data.
    fn create_race(folder: &Path, native: &Path) {
        let gate = std::sync::Barrier::new(2);
        let winners = std::thread::scope(|scope| {
            let gate = &gate;
            ["FIRST", "SECOND"]
                .map(|label| {
                    scope.spawn(move || {
                        gate.wait();
                        create_blank(folder, "race.d64", label, "01")
                            .ok()
                            .map(|_| label)
                    })
                })
                .map(|job| job.join().unwrap())
        });
        let winners: Vec<_> = winners.into_iter().flatten().collect();
        assert_eq!(winners.len(), 1);
        let bytes = fs::read(native.join("race.d64")).unwrap();
        assert_eq!(parse_directory(&bytes).unwrap().title, winners[0]);
    }

    #[test]
    fn new_disk_has_a_complete_1541_bam_and_accepts_a_program() {
        let dir = tempfile::tempdir().unwrap();
        let path = create_blank(dir.path(), "my disk", "test £", "a9").unwrap();
        assert_eq!(path, dir.path().join("my disk.d64"));
        let image = fs::read(path).unwrap();
        let header = parse_directory(&image).unwrap();
        assert_eq!(
            (image.len(), header.tracks, header.free_blocks),
            (174_848, 35, Some(664))
        );
        assert_eq!(
            (
                header.title.as_str(),
                header.id.as_str(),
                header.dos_type.as_str()
            ),
            ("TEST £", "A9", "2A")
        );
        assert!(header.entries.is_empty());
        // The independent hardware fixture includes the canonical per-zone bitmaps,
        // reserved directory sectors, PETSCII padding, and final directory link.
        assert_eq!(
            BlankDisk::new("reference", "MC PROBE", "MC")
                .unwrap()
                .image(),
            crate::archive::blank::blank_d64()
        );
        let program = ImportFile {
            name: "HELLO",
            file_type: ImportType::Prg,
            data: &[1, 8, 0, 0],
        };
        let updated = import_files(&image, &[program], false).unwrap();
        assert_eq!(
            parse_directory(&updated.image).unwrap().free_blocks,
            Some(663)
        );
    }

    #[test]
    fn invalid_fields_missing_folders_and_collisions_never_overwrite_or_create_parents() {
        let dir = tempfile::tempdir().unwrap();
        for (name, label, id) in [
            ("", "LABEL", "01"),
            ("../a", "LABEL", "01"),
            ("x.", "LABEL", "01"),
            ("CON", "LABEL", "01"),
            (".d64", "LABEL", "01"),
            ("save", "", "01"),
            ("save", "12345678901234567", "01"),
            ("save", "snow☃", "01"),
            ("save", "label", "A"),
            ("save", "label", "123"),
            ("save", "label", "A☃"),
        ] {
            assert!(
                create_blank(dir.path(), name, label, id).is_err(),
                "{name}/{label}/{id}"
            );
        }
        let missing = dir.path().join("missing");
        assert!(create_blank(&missing, "test", "LABEL", "01").is_err());
        assert!(!missing.exists());
        let existing = dir.path().join("SAVE.D64");
        fs::write(&existing, b"existing").unwrap();
        assert!(create_blank(dir.path(), "SAVE.D64", "LABEL", "01").is_err());
        assert_eq!(fs::read(existing).unwrap(), b"existing");
        create_race(dir.path(), dir.path());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn blank_ultimate_disk_is_verified_and_duplicate_or_generic_ftp_creation_is_refused() {
        let (storage, site) = crate::ftp_test_server::served("create-blank");
        let folder = site.path("/home");
        assert!(create_blank(&folder, "SAVE", "games", "id").is_err());
        assert_eq!(fs::read_dir(storage.join("home")).unwrap().count(), 0);
        let client = crate::ultimate::UltimateClient::new("127.0.0.1", 80, "").unwrap();
        crate::ftp::register_ultimate(&site, client).unwrap();
        let first = create_blank(&folder, "SAVE.D64", "games", "id").unwrap();
        assert_eq!(first, site.path("/home/SAVE.D64"));
        let native = storage.join("home/SAVE.D64");
        let bytes = fs::read(&native).unwrap();
        let disk = parse_directory(&bytes).unwrap();
        assert_eq!(
            (disk.title.as_str(), disk.id.as_str(), disk.free_blocks),
            ("GAMES", "ID", Some(664))
        );
        assert!(create_blank(&folder, "save.d64", "OTHER", "ZZ").is_err());
        assert_eq!(fs::read(native).unwrap(), bytes);
        create_race(&folder, &storage.join("home"));
        assert_eq!(fs::read_dir(storage.join("home")).unwrap().count(), 2);
        crate::ftp::disconnect(&site);
        fs::remove_dir_all(storage).unwrap();
    }
}
