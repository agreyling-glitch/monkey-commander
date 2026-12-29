//! Explicit hardware test. A fresh local profile owns these two logins.
//! Only test data in a newly created directory on each Ultimate may be changed.
use super::{UltimateTarget, safety};
use monkey_commander_core::{
    Waker,
    job::{Job, Reporter},
};
use monkey_commander_infra::{
    d64::create_blank,
    net,
    safety::Mode,
    xfer::{
        self,
        backup::{
            self, Change, Device, Snapshot,
            restore::{self, Status},
        },
    },
};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
const NAMES: [&str; 3] = ["Save.d64", "Scores.txt", "Scratch.log"];

fn fixtures(save: &[u8]) -> [&[u8]; 3] {
    [save, b"SCORE 123", b"Skip me"]
}

fn exact(path: &Path, expected: &[u8]) -> Check {
    let (contents, len) = xfer::read_limited(path, expected.len() + 1)?;
    if len != expected.len() as u64 || contents != expected {
        return Err(format!("Unexpected contents at {}", path.display()).into());
    }
    Ok(())
}

fn pin(t: &UltimateTarget) -> Check<String> {
    let device = Device::new(t.site.clone(), t.client.clone(), t.name.clone())?;
    device.probe(false)?;
    Ok(device.id)
}

fn entry(snapshot: &Snapshot, folder: &str, name: &str) -> Check<usize> {
    let path = format!("{folder}/{name}");
    Ok(snapshot
        .files
        .iter()
        .position(|f| !f.config && f.path == path)
        .ok_or_else(|| format!("Expected a backup entry for {path}"))?)
}

fn roundtrip(
    t: &UltimateTarget,
    folder: &str,
    parent: &Path,
    images: &[Vec<u8>; 2],
    rep: &mut Reporter,
) -> Check {
    let values = fixtures(&images[0]);
    let updated = images[1].as_slice();
    let device = Device::new(t.site.clone(), t.client.clone(), t.name.clone())?;
    let paths = NAMES.map(|name| t.site.path(&format!("{folder}/{name}")));
    for (path, bytes) in paths.iter().zip(values) {
        if net::resolve(path)?.lstat()?.is_some() {
            return Err("Unexpected existing test file".into());
        }
        xfer::write_all(path, bytes)?;
        exact(path, bytes)?;
    }

    let vault = parent.join("Vault");
    fs::create_dir(&vault)?;
    let plan = |rep: &Reporter| {
        backup::plan(
            device.clone(),
            vault.clone(),
            vec![folder.into()],
            false,
            true,
            &rep.cancel,
        )
    };
    safety::set_mode(Mode::Ultimate);
    let first = backup::automatic(
        device.clone(),
        vault.clone(),
        vec![folder.into()],
        false,
        true,
        rep,
    )?;
    if device.monitor.current().fraction() != Some(1.0) {
        return Err("Backup did not report verified completion".into());
    }
    if first.id != pin(t)? || first.files.len() != 2 {
        return Err("Backup identity, count or log exclusion failed".into());
    }
    first.verify(&rep.cancel)?;
    let save = entry(&first, folder, NAMES[0])?;
    let scores = entry(&first, folder, NAMES[1])?;
    let selected = [save, scores];
    let trial = restore::test_restore(&first, &selected, parent, rep)?;
    if !trial.starts_with(parent) || trial == parent {
        return Err("Expected a fresh test restore folder".into());
    }
    for i in 0..2 {
        let restored = trial.join(folder.trim_start_matches('/')).join(NAMES[i]);
        if fs::read(restored)? != values[i] {
            return Err("Test restore bytes differ".into());
        }
    }
    println!("Protected backup, log exclusion, SHA-256 and PC rehearsal passed");

    safety::set_mode(Mode::Normal);
    exact(&paths[0], values[0])?;
    xfer::write_all(&paths[0], updated)?;
    exact(&paths[0], updated)?;
    safety::set_mode(Mode::Ultimate);
    let update = plan(rep)?;
    if update
        .changes
        .iter()
        .filter(|v| matches!(v, Change::Changed))
        .count()
        != 1
        || update
            .changes
            .iter()
            .filter(|v| matches!(v, Change::Reused))
            .count()
            != 1
    {
        return Err("Expected one same-size change and one reused file".into());
    }
    let next = update.run(rep)?;
    next.verify(&rep.cancel)?;
    let first = backup::load(&first.path)?;
    first.verify(&rep.cancel)?;
    if backup::list(&vault)?.len() != 2
        || next.path == first.path
        || first.object(scores)? != next.object(entry(&next, folder, NAMES[1])?)?
        || first.object(save)? == next.object(entry(&next, folder, NAMES[0])?)?
    {
        return Err(
            "Dated snapshots did not retain both versions and reuse the unchanged file".into(),
        );
    }
    println!("Same-size change, incremental reuse and prior backup verified");

    safety::set_mode(Mode::Normal);
    exact(&paths[1], values[1])?;
    net::resolve(&paths[1])?.remove_file()?;
    let tentative = restore::compare(&first, &device, false, &rep.cancel)?;
    if !matches!(tentative[save], Status::Uncertain) {
        return Err(format!(
            "A same-size disk needs a hash check, got {:?}",
            tentative[save]
        )
        .into());
    }
    let compared = restore::compare(&first, &device, true, &rep.cancel)?;
    if !matches!(compared[save], Status::Different(_))
        || !matches!(compared[scores], Status::Missing)
    {
        return Err(
            format!("Expected one replacement and one missing file, got {compared:?}").into(),
        );
    }
    safety::set_mode(Mode::Ultimate);
    if restore::restore(&first, &device, &compared, &selected, rep).is_ok() {
        return Err("Protect Ultimate failed to stop a restore".into());
    }
    safety::set_mode(Mode::Normal);
    t.client.protect(true);
    let blocked = restore::restore(&first, &device, &compared, &selected, rep).is_err();
    t.client.protect(false);
    if !blocked || net::resolve(&paths[1])?.lstat()?.is_some() {
        return Err("Protection did not block the restore".into());
    }
    exact(&paths[0], updated)?;
    safety::set_mode(Mode::Originals);
    if restore::restore(&first, &device, &compared, &[save], rep).is_ok() {
        return Err("Protect originals allowed a replacement".into());
    }
    exact(&paths[0], updated)?;
    if restore::restore(&first, &device, &compared, &[scores], rep)?.is_some() {
        return Err("Creating the missing file unexpectedly displaced an original".into());
    }
    exact(&paths[1], values[1])?;
    println!("Protect originals allowed the missing file and blocked the replacement");
    safety::set_mode(Mode::Normal);
    let compared = restore::compare(&first, &device, true, &rep.cancel)?;
    let recovery = restore::restore(&first, &device, &compared, &[save], rep)?
        .ok_or("Missing rollback backup")?;
    recovery.verify(&rep.cancel)?;
    let original = entry(&recovery, folder, NAMES[0])?;
    if !recovery.rollback
        || recovery.files.len() != 1
        || fs::read(recovery.object(original)?)? != updated
    {
        return Err("Invalid rollback contents".into());
    }
    for (path, bytes) in paths.iter().zip(values) {
        exact(path, bytes)?;
    }
    println!("Global and device locks, missing file restore and verified replacement passed");

    let recovery = backup::load(&recovery.path)?;
    let checked = restore::compare(&recovery, &device, true, &rep.cancel)?;
    restore::restore(&recovery, &device, &checked, &[original], rep)?;
    exact(&paths[0], updated)?;
    exact(&paths[1], values[1])?;
    exact(&paths[2], values[2])?;
    println!("Rollback replaced only the displaced file and kept the recovered file");
    Ok(())
}

pub(super) fn exercise(targets: &[UltimateTarget; 2], local: &Path) -> Check {
    let ids = [pin(&targets[0])?, pin(&targets[1])?];
    if ids[0] == ids[1] {
        return Err("Two distinct Ultimates required".into());
    }
    let before = [targets[0].client.drives()?, targets[1].client.drives()?];
    if std::env::var("MC_EMPTY_SD").as_deref() == Ok("SECOND") {
        safety::set_mode(Mode::Ultimate);
        for (i, t) in targets.iter().enumerate() {
            let device = Device::new(t.site.clone(), t.client.clone(), t.name.clone())?;
            let choices = device.folder_choices("/", &Default::default())?;
            println!(
                "{} · SD unavailable = {}",
                t.site.host, choices.sd_unavailable
            );
            if !choices.names.iter().any(|n| n == "SD") || choices.sd_unavailable != (i == 1) {
                return Err("Unexpected SD availability".into());
            }
            if i == 1 {
                let err = device.folders("/SD/SD", &Default::default()).unwrap_err();
                println!("SD diagnostic · {err}");
                if !err.contains("451") || !err.contains("/SD") {
                    return Err("Expected an SD-specific 451 error".into());
                }
            }
        }
    }
    // Optional read-only diagnostic for a known folder with a placeholder
    // name. Inventory must stop before hashing or publishing any files.
    if let Ok(folder) = std::env::var("MC_UNNAMED_FOLDER") {
        let t = &targets[1];
        let device = Device::new(t.site.clone(), t.client.clone(), t.name.clone())?;
        let root = local.join("unpublished");
        let monitor = device.monitor.clone();
        safety::set_mode(Mode::Ultimate);
        let result = backup::plan(
            device,
            root.clone(),
            vec![folder.clone()],
            false,
            true,
            &Default::default(),
        );
        let error = result.err().ok_or("Expected a blocked preview")?;
        println!("Blocked preview · {error}");
        if root.exists()
            || monitor.current().location != Some((t.site.path(&folder), None))
            || !error.contains(&folder)
            || !error.contains("“?”")
            || !error.contains("bytes")
        {
            return Err("Missing folder or file information for the unnamed entry".into());
        }
    }
    for (t, id) in targets.iter().zip(ids) {
        let tag = format!("MC-{:016X}", getrandom::u64()?);
        let folder = format!("/Temp/{tag}");
        let parent = local.join(&tag);
        fs::create_dir(&parent)?;
        let images = [
            fs::read(create_blank(&parent, "Initial.d64", "MC SAVE A", "04")?)?,
            fs::read(create_blank(&parent, "Updated.d64", "MC SAVE B", "04")?)?,
        ];
        let versions = images.clone();
        let dir = net::resolve(&t.site.path(&folder))?;
        if dir.lstat()?.is_some() {
            return Err("Remote test folder already exists".into());
        }
        safety::set_mode(Mode::Normal);
        dir.mkdir()?;
        println!("{} · disposable files in {folder}", t.site.host);
        let (machine, source, destination) = (t.clone(), folder.clone(), parent.clone());
        let mut job = Job::spawn(
            "Backup hardware test".into(),
            true,
            Waker::noop(),
            move |rep| {
                roundtrip(&machine, &source, &destination, &versions, rep)
                    .map(|_| String::new())
                    .map_err(|e| e.to_string())
            },
        );
        let started = Instant::now();
        let result = loop {
            job.poll();
            if let Some(done) = job.finished.take() {
                break done;
            }
            if started.elapsed() > Duration::from_secs(180) {
                job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        safety::set_mode(Mode::Normal);
        if pin(t)? != id {
            return Err("Device changed. Cleanup stopped.".into());
        }
        for (i, (name, bytes)) in NAMES.iter().zip(fixtures(&images[0])).enumerate() {
            let path = t.site.path(&format!("{folder}/{name}"));
            let file = net::resolve(&path)?;
            if file.lstat()?.is_none() {
                continue;
            }
            if i != 0 || exact(&path, &images[1]).is_err() {
                exact(&path, bytes)?;
            }
            file.remove_file()?;
        }
        dir.remove_dir()?;
        if dir.lstat()?.is_some() {
            return Err("Temporary folder still present".into());
        }
        fs::remove_dir_all(&parent)?;
        println!("Temporary fixture and PC backup removed");
        result?;
        if before != [targets[0].client.drives()?, targets[1].client.drives()?] {
            return Err("Drive state changed during test".into());
        }
        println!("Drive states unchanged on both devices");
    }
    Ok(())
}
