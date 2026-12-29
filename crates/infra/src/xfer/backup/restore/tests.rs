use super::*;
use crate::xfer::backup::tests::Machine;
use monkey_commander_core::{Waker, job::Job};
use std::{fs, thread, time::Duration};

const PROFILE_BYTES:&[u8] = br#"{"version":1,"product":"C64 Ultimate","firmware":"1","created":"2026-12-27","name":"Test","description":"","settings":{"Drive A Settings":{"Drive enabled":true}}}"#;

fn snapshot(device: &Device, root: &Path, rows: &[(&str, &[u8])]) -> Snapshot {
    let cancel = AtomicBool::new(false);
    let files = rows
        .iter()
        .map(|&(name, bytes)| {
            let file = entry(name, bytes);
            store_object(root, &file, bytes, &cancel).unwrap();
            file
        })
        .collect();
    publish(root, device, files, false, &cancel).unwrap()
}

fn work(callback: impl FnOnce(&mut Reporter) -> Result<(), String> + Send + 'static) -> Job {
    let mut job = Job::spawn("Restore".into(), true, Waker::noop(), move |rep| {
        callback(rep).map(|_| String::new())
    });
    for _ in 0..3000 {
        job.poll();
        if let Some(result) = job.finished.as_ref() {
            assert!(result.is_ok(), "{result:?}");
            return job;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("Restore test timed out");
}

#[test]
fn rehearsal_is_selective_offline_and_requires_undamaged_objects() {
    let vault = tempfile::tempdir().unwrap();
    let archive = {
        let machine = Machine::new("restore-offline");
        snapshot(
            &machine.login(),
            vault.path(),
            &[
                ("/SD/Set/Game.d64", b"disk"),
                ("/SD/Skip.prg", b"no"),
                (PROFILE, PROFILE_BYTES),
            ],
        )
    };
    let output = tempfile::tempdir().unwrap();
    let job = work(move |rep| {
        let a = test_restore(&archive, &[0, 2], output.path(), rep)?;
        let b = test_restore(&archive, &[0, 2], output.path(), rep)?;
        assert_ne!(a, b);
        assert_eq!(fs::read(a.join("SD/Set/Game.d64")).unwrap(), b"disk");
        assert_eq!(fs::read(b.join(PROFILE)).unwrap(), PROFILE_BYTES);
        assert!(!b.join("SD/Skip.prg").exists());
        fs::write(archive.object(0)?, b"edit").unwrap();
        assert!(test_restore(&archive, &[0], output.path(), rep).is_err());
        assert_eq!(fs::read_dir(output.path()).unwrap().count(), 2);
        Ok(())
    });
    assert_eq!(job.files.len(), 2);
    assert!(job.files.iter().all(|r| r.status == FileStatus::Verified));
}

#[test]
fn restore_then_rollback_is_bound_to_the_original_device_and_restored_content() {
    let vault = tempfile::tempdir().unwrap();
    let source = Machine::new("restore-source");
    let dest = Machine::new("restore-target");
    let a = source.login();
    let b = dest.login();
    let archive = snapshot(
        &a,
        vault.path(),
        &[
            ("/SD/Save.prg", b"back"),
            ("/SD/Sub/Score.txt", b"fresh"),
            ("/SD/Other.txt", b"untouched"),
        ],
    );
    let original = dest.volume.join("Save.prg");
    let added = dest.volume.join("Sub/Score.txt");
    fs::write(&original, b"live").unwrap();
    let cancel = AtomicBool::new(false);
    assert_eq!(
        compare(&archive, &b, false, &cancel).unwrap(),
        [Status::Uncertain, Status::Missing, Status::Missing]
    );
    let mut rows = compare(&archive, &b, true, &cancel).unwrap();
    assert!(matches!(rows[0], Status::Different(_)));
    let job = work(move |rep| {
        let rollback = restore(&archive, &b, &rows, &[0, 1], rep)?.unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"back");
        assert_eq!(fs::read(&added).unwrap(), b"fresh");
        assert!(
            !added
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("Other.txt")
                .exists()
        );
        assert!(rollback.rollback && rollback.files.len() == 1);
        assert_eq!(rollback.id, b.id);
        assert_eq!(fs::read(rollback.object(0)?).unwrap(), b"live");
        assert!(compare(&rollback, &a, true, &cancel).is_err());
        rows = compare(&rollback, &b, true, &cancel)?;
        fs::write(&original, b"edit").unwrap();
        assert!(matches!(
            compare(&rollback, &b, true, &cancel)?[0],
            Status::Blocked(_)
        ));
        assert!(restore(&rollback, &b, &rows, &[0], rep).is_err());
        assert_eq!(fs::read(&original).unwrap(), b"edit");
        fs::write(&original, b"back").unwrap();
        restore(&rollback, &b, &rows, &[0], rep)?;
        assert_eq!(fs::read(&original).unwrap(), b"live");
        assert_eq!(fs::read(&added).unwrap(), b"fresh");
        Ok(())
    });
    assert_eq!(job.files[0].status, FileStatus::Verified);
}

#[test]
fn stale_review_lock_and_failed_rollback_capture_prevent_any_publication() {
    let vault = tempfile::tempdir().unwrap();
    let machine = Machine::new("restore-protection");
    let device = machine.login();
    let archive = snapshot(
        &device,
        vault.path(),
        &[("/SD/New.prg", b"new"), ("/SD/Save.prg", b"backed")],
    );
    let new = machine.volume.join("New.prg");
    let original = machine.volume.join("Save.prg");
    fs::write(&original, b"live").unwrap();
    let rows = compare(&archive, &device, true, &AtomicBool::new(false)).unwrap();
    work(move |rep| {
        device.client.protect(true);
        let blocked = restore(&archive, &device, &rows, &[0, 1], rep);
        device.client.protect(false);
        assert!(blocked.is_err());
        assert!(!new.exists());
        fs::write(&original, b"edit").unwrap();
        assert!(restore(&archive, &device, &rows, &[0, 1], rep).is_err());
        assert!(!new.exists());
        fs::write(&original, b"live").unwrap();
        // The pre-existing local object has the right name but corrupt bytes.
        let Status::Different(hash) = &rows[1] else {
            panic!("Expected mismatch")
        };
        fs::write(archive.root().join("objects").join(hash), b"bad").unwrap();
        assert!(restore(&archive, &device, &rows, &[0, 1], rep).is_err());
        assert!(!new.exists());
        assert_eq!(fs::read(&original).unwrap(), b"live");
        Ok(())
    });
}

#[test]
fn changed_source_or_destination_after_preflight_cannot_be_published() {
    let vault = tempfile::tempdir().unwrap();
    let machine = Machine::new("restore-staging");
    let device = machine.login();
    let archive = snapshot(&device, vault.path(), &[("/SD/Save.prg", b"back")]);
    let original = machine.volume.join("Save.prg");
    let before = entry("/SD/Save.prg", b"live").hash;
    fs::write(&original, b"edit").unwrap();
    work(move |rep| {
        let rows = plan(&archive, &[0], rep, |file| Ok(device.site.path(&file.path)))?;
        let mut attempt = || {
            restore_one(
                &archive,
                &device,
                &archive.files[0],
                &rows[0],
                Some(&before),
                0,
                rep,
            )
        };
        assert!(attempt().unwrap_err().contains("changed after review"));
        assert_eq!(fs::read(&original).unwrap(), b"edit");
        fs::write(&original, b"live").unwrap();
        fs::write(&rows[0].source, b"oops").unwrap();
        assert!(attempt().is_err());
        assert_eq!(fs::read(&original).unwrap(), b"live");
        Ok(())
    });
}

#[test]
fn missing_volume_mounted_image_and_profiles_are_blocked() {
    let vault = tempfile::tempdir().unwrap();
    let machine = Machine::new("restore-mounted");
    let device = machine.login();
    let archive = snapshot(
        &device,
        vault.path(),
        &[
            ("/USB1/Saves/file.txt", b"save"),
            ("/SD/In use.d71", b"new"),
            (PROFILE, PROFILE_BYTES),
            ("/SD/Empty.txt", b"new"),
        ],
    );
    fs::write(machine.volume.join("In use.d71"), b"old").unwrap();
    fs::write(machine.volume.join("Empty.txt"), b"").unwrap();
    let rows = compare(&archive, &device, true, &AtomicBool::new(false)).unwrap();
    assert!(
        matches!(&rows[0],Status::Blocked(e) if e.contains("unavailable")),
        "{rows:?}"
    );
    assert!(
        matches!(&rows[1],Status::Blocked(e) if e.contains("mounted")),
        "{rows:?}"
    );
    assert!(
        matches!(&rows[2],Status::Blocked(e) if e.contains("Configuration")),
        "{rows:?}"
    );
    assert!(matches!(&rows[3], Status::Blocked(e) if e.contains("empty")));
}

fn entry(path: &str, data: &[u8]) -> Entry {
    Entry {
        path: path.into(),
        size: data.len() as u64,
        hash: hash_stream(&mut &data[..], &AtomicBool::new(false)).unwrap(),
        config: path == PROFILE,
        rollback_for: None,
    }
}

#[test]
fn backup_content_never_authorizes_system_targets() {
    for bad in [
        "Configuration.json",
        "/SD/Configuration.json",
        "/SD/Roms/Load.prg",
        "/SD/Cartridge/game.CrT",
        "/SD/boot.ROm",
        "/SD/FW/update.cfw",
        "/USB1/flash.ue2",
        "/USB1/Data/REU.reu",
        "/Temp/X.GeoRAM",
        "/SD/Saves/state.mcreu",
        "/SD/Saves/state.MCGEO",
        "/SD/Saves/Slot1.mfreeze",
        "/SD/Disk.d64/Program.prg",
        "/USB/Network.cfg",
        "/SD/folder/../save.prg",
        "/SD/.ssh/file",
        "/Temp/mc-xfer-0001/original-file.bak",
        "/SD",
        "/Flash/backup.prg",
    ] {
        assert!(storage_file(&entry(bad, b"content")).is_err(), "{bad}");
    }
    assert!(storage_file(&entry("/SD/empty.prg", b"")).is_err());
    assert_eq!(local_name(&entry(PROFILE, b"{}")).unwrap(), PROFILE);
    for good in [
        "/SD/Save/Scores.prg",
        "/USB1/Disk.d71",
        "/Temp/MCTest/Score.prg",
    ] {
        assert!(storage_file(&entry(good, b"content")).is_ok());
    }
}

#[test]
fn selecting_a_missing_or_duplicated_index_is_rejected() {
    let snapshot = Snapshot {
        path: PathBuf::new(),
        id: "abc".into(),
        device: "test".into(),
        date: String::new(),
        files: vec![entry("/SD/Save.prg", b"hello")],
        rollback: false,
    };
    assert!(selection(&snapshot, &[]).is_err());
    assert!(selection(&snapshot, &[0, 0]).is_err());
    assert!(selection(&snapshot, &[1]).is_err());
    assert!(selection(&snapshot, &[0]).is_ok());
}
