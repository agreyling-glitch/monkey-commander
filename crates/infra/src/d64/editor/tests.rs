use super::*;
use crate::d64::{self, ImportFile, ImportType};
use std::fs;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
fn fixture(dir: &Path) -> Test<Draft> {
    let path = d64::create_blank(dir, "Original.d64", "NIGHT RIDE", "NR")?;
    let names = (0..12).map(|n| format!("FILE {n}")).collect::<Vec<_>>();
    let data = (0..12)
        .map(|n| vec![n; 510 + n as usize])
        .collect::<Vec<_>>();
    let files = names
        .iter()
        .zip(&data)
        .map(|(name, data)| ImportFile {
            name,
            file_type: ImportType::Prg,
            data,
        })
        .collect::<Vec<_>>();
    let img = d64::import_files(&fs::read(&path)?, &files, false)?.image;
    fs::write(&path, &img)?;
    Ok(Draft::open(&path, img.into())?)
}
#[test]
fn move_across_sectors_scratch_rename_and_verify_copy() -> Test {
    let root = tempfile::tempdir()?;
    let mut d = fixture(root.path())?;
    let first = d.current().rows[0].slot;
    let last = d.current().rows[11].slot;
    d.apply(Edit::Move(last, 0))?;
    d.apply(Edit::Rename(last, "Start".into()))?;
    d.apply(Edit::Scratch(first))?;
    d.apply(Edit::Header("Arcade Mix".into(), "a1".into()))?;
    let dst = d.save(root.path(), "Copy.d64", &AtomicBool::new(false), |_| {})?;
    let bytes = fs::read(&dst)?;
    assert_eq!(&*d.bytes, fs::read(&d.path)?);
    assert_eq!(bytes[first * 32 + 2], 0);
    assert_eq!(
        &bytes[first * 32..first * 32 + 2],
        &d.bytes[first * 32..first * 32 + 2]
    );
    let dir = d64::parse_directory(&bytes)?;
    assert_eq!((dir.title.as_str(), dir.id.as_str()), ("ARCADE MIX", "A1"));
    assert_eq!(dir.entries[0].name, "START");
    assert_eq!(dir.free_blocks, Some(664 - 33));
    assert_eq!(extract_file(&bytes, dir.entries[0].slot)?, vec![11; 521]);
    let mut bad = bytes;
    let owner = checked(&bad)?
        .sectors
        .iter()
        .position(|s| s.owner == Some(dir.entries[0].slot))
        .unwrap();
    bad[owner * 256 + 2] ^= 1;
    assert!(d.verify(&bad, &dir).is_err());
    Ok(())
}
#[test]
fn history_and_validation_use_source_slot_identity() -> Test {
    let root = tempfile::tempdir()?;
    let mut d = fixture(root.path())?;
    let slot = d.original().rows[3].slot;
    for bad in ["file 2", "*", "", "12345678901234567"] {
        assert!(d.apply(Edit::Rename(slot, bad.into())).is_err());
    }
    assert!(d.apply(Edit::Header("A".into(), "X".into())).is_err());
    d.apply(Edit::Rename(slot, "menu".into()))?;
    d.apply(Edit::Move(slot, 0))?;
    d.rewind(1);
    assert_eq!(d.current().rows[3].name, "MENU");
    assert!(d.can_redo());
    d.rewind(2);
    assert_eq!(d.current().first(), "MENU");
    d.rewind(0);
    d.apply(Edit::Scratch(slot))?;
    assert!(!d.can_redo());
    assert_eq!(d.current().rows.len(), 11);
    for e in d.current().rows.clone() {
        d.apply(Edit::Scratch(e.slot))?
    }
    let empty = d.build()?;
    d.verify(&empty, &checked(&empty)?.directory?)?;
    Ok(())
}
#[test]
fn cancellation_original_change_collision_and_late_create_publish_nothing() -> Test {
    let root = tempfile::tempdir()?;
    let mut d = fixture(root.path())?;
    d.apply(Edit::Move(d.original().rows[2].slot, 0))?;
    let dst = root.path().join("Copy.d64");
    for bad in [
        "Original.d64",
        "..",
        "../escape.d64",
        "/file.d64",
        "X.txt",
        "x.d64:alt",
    ] {
        assert!(d.destination(root.path(), bad).is_err());
    }
    for n in 0..4 {
        let stop = AtomicBool::new(false);
        assert!(
            d.save(root.path(), "Copy.d64", &stop, |idx| if idx == n {
                stop.store(true, Ordering::Release)
            })
            .is_err()
        );
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
    }
    let stop = AtomicBool::new(false);
    assert!(
        d.save(root.path(), "Copy.d64", &stop, |i| if i == 3 {
            fs::write(&dst, "other").unwrap()
        })
        .is_err()
    );
    assert_eq!(fs::read(&dst)?, b"other");
    let mut data = d.bytes.to_vec();
    data[100] ^= 1;
    fs::write(d.path(), data)?;
    assert!(d.save(root.path(), "Other.d64", &stop, |_| {}).is_err());
    assert_eq!(fs::read_dir(root.path())?.count(), 2);
    Ok(())
}
#[test]
fn unsupported_and_ambiguous_sources_stay_read_only() -> Test {
    let root = tempfile::tempdir()?;
    let d = fixture(root.path())?;
    let slot = d.original().rows[0].slot * 32;
    let mut bad = d.bytes.to_vec();
    bad.copy_within(slot + 3..slot + 5, slot + 35);
    assert!(checked(&bad).is_err());
    for i in [slot + 2, slot + 21, HEADER + 4, HEADER, slot + 30] {
        let mut bad = d.bytes.to_vec();
        bad[i] ^= 0x40;
        assert!(checked(&bad).is_err());
    }
    let mut geos = d.bytes.to_vec();
    geos[HEADER + 0xad..HEADER + 0xb8].copy_from_slice(b"GEOS format");
    assert!(checked(&geos).is_err());
    let mut map = d.bytes.to_vec();
    map.extend([1; 683]);
    assert!(checked(&map).is_ok());
    map[174848] = 5;
    assert!(checked(&map).is_err());
    for path in ["ftp://host/disk.d64", "file.d64", "disk.d71"] {
        assert!(local_image(Path::new(path)).is_err())
    }
    Ok(())
}
