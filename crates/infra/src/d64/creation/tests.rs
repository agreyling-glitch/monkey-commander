use super::*;
use std::{fs, sync::atomic::Ordering};
type Test = Result<(), Box<dyn std::error::Error>>;
#[test]
fn all_blank_formats_reopen_with_exact_geometry_and_no_overwrite() -> Test {
    let root = tempfile::tempdir()?;
    for (format, sectors, tracks, capacity) in [
        (DiskFormat::D64, 683, 35, 664),
        (DiskFormat::D71, 1366, 70, 1328),
        (DiskFormat::D81, 3200, 80, 3160),
    ] {
        let blank = Blank {
            format,
            ..Default::default()
        };
        let target = blank.save(root.path(), &AtomicBool::new(false), |_| {})?;
        let data = fs::read(&target)?;
        assert_eq!(data.len(), sectors * 256);
        let d = format.directory(&data)?;
        assert_eq!(
            (d.title.as_str(), d.id.as_str(), d.tracks, d.free_blocks),
            ("WORK DISK", "01", tracks, Some(capacity))
        );
        assert!(d.entries.is_empty());
        assert!(
            blank
                .save(root.path(), &AtomicBool::new(false), |_| {})
                .is_err()
        );
        assert_eq!(fs::read(target)?, data);
        let mut bad = data;
        let offset = match format {
            DiskFormat::D64 => HEADER + 5,
            DiskFormat::D71 => SIDE_TWO + 51,
            DiskFormat::D81 => HEADER_81 + 256 + 16 + 6 * 39 + 1,
        };
        bad[offset] ^= 1;
        assert!(blank.validate(&bad).is_err());
    }
    Ok(())
}
#[test]
fn blank_rejects_invalid_fields_cancel_and_late_collision() -> Test {
    let root = tempfile::tempdir()?;
    let parent = root.path();
    let mut blank = Blank::default();
    for name in ["", "..", "bad/escape", "bad\\escape", "work.d71", "hidden."] {
        blank.name = name.into();
        assert!(blank.destination(parent).is_err(), "{name}");
    }
    blank.name = "Good".into();
    blank.id = "A?".into();
    assert!(blank.destination(parent).is_err());
    blank.id = "01".into();
    blank.label = "0123456789abcdefg".into();
    assert!(blank.destination(parent).is_err());
    let blank = Blank::default();
    let stop = AtomicBool::new(false);
    assert!(
        blank
            .save(parent, &stop, |s| if s == 3 {
                stop.store(true, Ordering::Release)
            })
            .is_err()
    );
    assert_eq!(fs::read_dir(parent)?.count(), 0);
    let path = blank.destination(parent)?;
    let result = blank.save(parent, &AtomicBool::new(false), |s| {
        if s == 3 {
            fs::write(&path, b"other").unwrap()
        }
    });
    assert!(result.is_err());
    assert_eq!(fs::read(path)?, b"other");
    Ok(())
}
