use super::*;
use crate::d64::{
    self, ImportFile, ImportType,
    editor::{Draft, Edit},
};
use std::sync::atomic::Ordering;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const SLOT: usize = 358 * 256;
fn sample() -> Test<Vec<u8>> {
    let mut data = d64::checkpoint_image()?;
    let row = &mut data[SLOT..SLOT + 32];
    row[3..5].copy_from_slice(&[1, 0]);
    row[5..13].copy_from_slice(b"STAR MAP");
    row[30] = 3;
    data[..768].fill(42);
    data[..2].copy_from_slice(&[1, 1]);
    data[256..258].copy_from_slice(&[1, 2]);
    data[512..514].copy_from_slice(&[0, 127]);
    Ok(data)
}
#[test]
fn intact_export_exact_length_cancel_rename_and_changed_source() -> Test {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let path = dir.join("Demo.d64");
    let data = sample()?;
    fs::write(&path, &data)?;
    let scan = Scan::open(&path, data.clone().into())?;
    let c = &scan.candidates()[0];
    assert_eq!(
        (c.name.as_str(), c.slot, c.size, c.issue),
        ("STAR MAP", 1, 634, None)
    );
    for bad in ["run.prg", "../run.bin", "old.d64", "a/b.bin", ".bin"] {
        assert!(scan.destination(0, dir, bad).is_err());
    }
    let file = scan.destination(0, dir, &c.suggested_name())?;
    let stop = AtomicBool::new(false);
    assert!(
        scan.export(0, &file, &stop, |i| if i == 3 {
            stop.store(true, Ordering::Release)
        })
        .is_err()
    );
    assert!(!file.parent().unwrap().exists());
    let stop = AtomicBool::new(false);
    scan.export(0, &file, &stop, |_| {})?;
    assert_eq!(fs::read(&file)?, vec![42u8; 634]);
    assert_eq!(fs::read(&path)?, data);
    assert!(scan.export(0, &file, &stop, |_| {}).is_err());
    let next = scan.destination(0, dir, "New.bin")?;
    assert_ne!(file.parent(), next.parent());
    let mut changed = data;
    changed[9] ^= 1;
    fs::write(&path, changed)?;
    assert!(scan.export(0, &next, &stop, |_| {}).is_err());
    assert!(!next.exists());
    Ok(())
}
#[test]
fn single_sided_padding_is_not_a_second_side() -> Test {
    let root = tempfile::tempdir()?;
    let path = root.path().join("Disk.d64");
    let mut data = sample()?;
    data[357 * 256 + 3] = 1;
    data[357 * 256 + 0xab..358 * 256].fill(1);
    assert_eq!(
        Scan::open(&path, data.clone().into())?.candidates()[0].size,
        634
    );
    data[357 * 256 + 3] = 0x81;
    assert!(Scan::open(&path, data.into()).is_err());
    Ok(())
}
#[test]
fn blocked_links_never_expose_or_export_bytes() -> Test {
    let root = tempfile::tempdir()?;
    let path = root.path().join("Demo.d64");
    for kind in [
        "Loop",
        "System sector",
        "Read error",
        "Length mismatch",
        "Invalid end",
        "Invalid link",
        "Shared sector",
        "Special layout",
    ] {
        let mut data = sample()?;
        match kind {
            "Loop" => data[256..258].copy_from_slice(&[1, 0]),
            "System sector" => data[..2].copy_from_slice(&[18, 0]),
            "Read error" => {
                data.resize(175531, 1);
                data[174849] = 2;
            }
            "Length mismatch" => data[SLOT + 30] = 2,
            "Invalid end" => data[513] = 0,
            "Invalid link" => data[0] = 40,
            "Shared sector" => data.copy_within(SLOT + 2..SLOT + 32, SLOT + 34),
            _ => data[SLOT + 21] = 1,
        }
        let scan = Scan::open(&path, data.into())?;
        for (i, c) in scan.candidates().iter().enumerate() {
            assert_eq!(c.issue, Some(kind));
            assert!(scan.preview(i).is_none());
            assert!(scan.destination(i, root.path(), "test.bin").is_err());
        }
    }
    Ok(())
}
#[test]
fn editor_scratch_round_trip_reuse_and_bad_bam() -> Test {
    let root = tempfile::tempdir()?;
    let path = root.path().join("Demo.d64");
    let live = d64::import_files(
        &d64::checkpoint_image()?,
        &[ImportFile {
            name: "LIVE",
            file_type: ImportType::Prg,
            data: &[9; 521],
        }],
        false,
    )?
    .image;
    fs::write(&path, &live)?;
    let mut d = Draft::open(&path, live.clone().into())?;
    d.apply(Edit::Scratch(d.current().rows[0].slot))?;
    let stop = AtomicBool::new(false);
    let copy = d.save(root.path(), "copy.d64", &stop, |_| {})?;
    let scan = Scan::open(&copy, fs::read(&copy)?.into())?;
    let target = scan.destination(0, root.path(), "raw.bin")?;
    assert_eq!(fs::read(scan.export(0, &target, &stop, |_| {})?)?, [9; 521]);
    let mut reused = live;
    reused.copy_within(SLOT + 3..SLOT + 32, SLOT + 35);
    let scan = Scan::open(&path, reused.clone().into())?;
    assert_eq!(scan.candidates()[0].issue, Some("Reused sector"));
    reused[357 * 256 + 4] ^= 1;
    assert!(Scan::open(&path, reused.into()).is_err());
    Ok(())
}
