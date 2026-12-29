//! Explicit hardware regression. The caller isolates Safe Mode and the FTP sessions.
use super::{UltimateTarget, safety};
use crate::app::ultimate::configuration::ProfileComparison;
use monkey_commander_core::{
    Waker,
    job::{FileStatus, Job},
};
use monkey_commander_infra::{
    net,
    safety::Mode,
    ultimate::configuration::Snapshot,
    xfer::{
        self,
        backup::Device,
        repeat::{self, Options, Status},
    },
};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
const SOURCE: &str = "Lønningdal.txt";
const ALIAS: &str = "Lonningdal.txt";
const KEEP: &str = "Keep.txt";
const FIRST: &[u8] = b"Disposable A";
const SECOND: &[u8] = b"Disposable B";
const UNTOUCHED: &[u8] = b"Target only";

fn exact(path: &Path, expected: &[u8]) -> Check {
    let (bytes, len) = xfer::read_limited(path, expected.len() + 1)?;
    if len != expected.len() as u64 || bytes != expected {
        return Err(format!("Unexpected file at {}", path.display()).into());
    }
    Ok(())
}

fn run(copy: repeat::Copy, count: usize) -> Check {
    let mut job = Job::spawn("Repeat copy".into(), true, Waker::noop(), move |rep| {
        copy.run(rep)
    });
    let started = Instant::now();
    loop {
        job.poll();
        if let Some(result) = job.finished.take() {
            result?;
            break;
        }
        if started.elapsed() > Duration::from_secs(120) {
            job.cancel.store(true, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if job.files.len() != count || job.files.iter().any(|f| f.status != FileStatus::Verified) {
        return Err("Expected a verified result for each approved file".into());
    }
    Ok(())
}

fn roundtrip(device: &Device, local: &Path, folder: &str) -> Check {
    let dest = device.site.path(folder);
    let alias = device.site.path(&format!("{folder}/{ALIAS}"));
    let keep = device.site.path(&format!("{folder}/{KEEP}"));
    let cancel = AtomicBool::new(false);
    let scan = |options: &Options| {
        repeat::compare(
            local.to_owned(),
            None,
            dest.clone(),
            Some(device.id.clone()),
            options.clone(),
            true,
            &cancel,
        )
    };
    let mut options = Options::default();
    let blocked = scan(&options)?;
    if blocked.issues.len() != 1
        || blocked.issues[0].source != SOURCE
        || blocked.issues[0].suggested != ALIAS
        || blocked.prepare(&[0], &cancel).is_ok()
    {
        return Err("Expected the incompatible name to require review".into());
    }
    options.names.insert(SOURCE.into(), ALIAS.into());
    let initial = scan(&options)?;
    if !initial.issues.is_empty()
        || initial.rows.len() != 2
        || initial.rows.iter().any(|r| r.status != Status::New)
    {
        return Err("Expected two new files after name approval".into());
    }
    safety::set_mode(Mode::Ultimate);
    if initial.prepare(&[0, 1], &cancel).is_ok() || !net::resolve(&dest)?.list(&cancel)?.is_empty()
    {
        return Err("Protect Ultimate failed to prevent repeat copy".into());
    }
    safety::set_mode(Mode::Normal);
    let copy = initial.prepare(&[0, 1], &cancel)?;
    let hashes = copy.hashes();
    run(copy, 2)?;
    options.approved = hashes;
    exact(&alias, FIRST)?;
    exact(&keep, UNTOUCHED)?;
    let equal = scan(&options)?;
    if equal.hashes() != options.approved
        || equal.rows.len() != 2
        || equal.rows.iter().any(|r| r.status != Status::Identical)
    {
        return Err("Hash comparison failed after the initial copy".into());
    }

    // Change the source bytes without changing the file length. The other
    // source is removed locally so it becomes a destination-only file.
    exact(&local.join(KEEP), UNTOUCHED)?;
    fs::remove_file(local.join(KEEP))?;
    exact(&local.join(SOURCE), FIRST)?;
    fs::write(local.join(SOURCE), SECOND)?;
    let changed = scan(&options)?;
    let replacement = changed
        .rows
        .iter()
        .position(|r| r.source == SOURCE && r.target == ALIAS && r.status == Status::Different)
        .ok_or("Expected a same-length change at the approved alias")?;
    let protected = changed
        .rows
        .iter()
        .position(|r| r.target == KEEP && r.status == Status::TargetOnly)
        .ok_or("Expected the destination-only file to be protected")?;
    if changed.rows.len() != 2 || changed.prepare(&[protected], &cancel).is_ok() {
        return Err("A destination-only file was selectable".into());
    }
    exact(&alias, FIRST)?;
    let copy = changed.prepare(&[replacement], &cancel)?;
    let hashes = copy.hashes();
    run(copy, 1)?;
    options.approved = hashes;
    let final_plan = scan(&options)?;
    if final_plan.hashes() != options.approved
        || final_plan.rows.len() != 2
        || !final_plan.issues.is_empty()
    {
        return Err("SHA-256 did not confirm the replacement".into());
    }
    exact(&alias, SECOND)?;
    exact(&keep, UNTOUCHED)?;
    exact(&local.join(SOURCE), SECOND)?;
    if local.join(ALIAS).exists() || local.join(KEEP).exists() {
        return Err("Repeat copy unexpectedly changed the source folder".into());
    }
    Ok(())
}

fn between_ultimates(source: &Device, folder: &str, target: &Device) -> Check {
    source.probe(false)?;
    target.probe(true)?;
    let to = format!("/Temp/MC-{:016X}", getrandom::u64()?);
    let dest = net::resolve(&target.site.path(&to))?;
    if dest.lstat()?.is_some() {
        return Err("Peer fixture path already exists".into());
    }
    let cancel = AtomicBool::new(false);
    let scan = || {
        repeat::compare(
            source.site.path(folder),
            Some(source.id.clone()),
            target.site.path(&to),
            Some(target.id.clone()),
            Options::default(),
            true,
            &cancel,
        )
    };
    let path = target.site.path(&format!("{to}/{ALIAS}"));
    let file = net::resolve(&path)?;
    dest.mkdir()?;
    println!(
        "{} → {} · selective repeat copy to {to}",
        source.site.host, target.site.host
    );
    let result = (|| -> Check {
        let plan = scan()?;
        let selected = plan
            .rows
            .iter()
            .position(|r| r.source == ALIAS && r.target == ALIAS && r.status == Status::New)
            .ok_or("Expected a new file on the peer")?;
        let copy = plan.prepare(&[selected], &cancel)?;
        let hashes = copy.hashes();
        run(copy, 1)?;
        exact(&path, SECOND)?;
        exact(&source.site.path(&format!("{folder}/{ALIAS}")), SECOND)?;
        let after = scan()?;
        if after.hashes() != hashes
            || after.rows.len() != 2
            || !after
                .rows
                .iter()
                .any(|r| r.source == KEEP && r.status == Status::New)
        {
            return Err("Unexpected peer contents or a skipped item was copied".into());
        }
        Ok(())
    })();
    target.probe(true)?;
    if file.lstat()?.is_some() {
        exact(&path, SECOND)?;
        file.remove_file()?;
    }
    if !dest.list(&cancel)?.is_empty() {
        return Err("Unexpected data in peer folder. Cleanup stopped.".into());
    }
    dest.remove_dir()?;
    if dest.lstat()?.is_some() {
        return Err("Temporary peer folder still present".into());
    }
    result
}

fn exercise_device(device: &Device, peer: &Device, parent: &Path) -> Check {
    safety::set_mode(Mode::Normal);
    device.probe(true)?;
    let tag = format!("MC-{:016X}", getrandom::u64()?);
    let folder = format!("/Temp/{tag}");
    let dest = net::resolve(&device.site.path(&folder))?;
    if dest.lstat()?.is_some() {
        return Err("Remote fixture path already exists".into());
    }
    let local = parent.join(tag);
    fs::create_dir(&local)?;
    fs::write(local.join(SOURCE), FIRST)?;
    fs::write(local.join(KEEP), UNTOUCHED)?;
    dest.mkdir()?;
    println!(
        "{} · disposable repeat copies in {folder}",
        device.site.host
    );
    let result =
        roundtrip(device, &local, &folder).and_then(|()| between_ultimates(device, &folder, peer));
    safety::set_mode(Mode::Normal);
    device.probe(true)?;
    for (source, target, expected) in [(SOURCE, ALIAS, FIRST), (KEEP, KEEP, UNTOUCHED)] {
        let path = device.site.path(&format!("{folder}/{target}"));
        let node = net::resolve(&path)?;
        if node.lstat()?.is_some() {
            if target != ALIAS || exact(&path, SECOND).is_err() {
                exact(&path, expected)?;
            }
            node.remove_file()?;
        }
        let path = local.join(source);
        if path.try_exists()? {
            if source != SOURCE || exact(&path, SECOND).is_err() {
                exact(&path, expected)?;
            }
            fs::remove_file(path)?;
        }
    }
    if !dest.list(&Default::default())?.is_empty() {
        return Err("Unexpected data left in test folder. Cleanup stopped.".into());
    }
    dest.remove_dir()?;
    if dest.lstat()?.is_some() {
        return Err("Temporary folder still present".into());
    }
    fs::remove_dir(local)?;
    result?;
    println!(
        "Verified new files, alias, protection block, replacement, target-only preservation and cleanup"
    );
    Ok(())
}

pub(super) fn exercise(targets: &[UltimateTarget; 2], local: &Path) -> Check {
    safety::set_mode(Mode::Ultimate);
    let pin = |t: &UltimateTarget| Device::new(t.site.clone(), t.client.clone(), t.name.clone());
    let devices = [pin(&targets[0])?, pin(&targets[1])?];
    if devices[0].id == devices[1].id {
        return Err("Two distinct verified Ultimates required".into());
    }
    let before = [devices[0].client.drives()?, devices[1].client.drives()?];
    // Round-trip only the portable JSON fields in memory. No user profile is created.
    let capture = |device: &Device| -> Check<Snapshot> {
        device.probe(false)?;
        let snapshot = device.client.configuration()?.snapshot;
        Ok(serde_json::from_slice(&serde_json::to_vec(&snapshot)?)?)
    };
    let a = capture(&devices[0])?;
    let b = capture(&devices[1])?;
    crate::app::games::exercise_portable(&a, &b)?;
    ProfileComparison::exercise_pair(a, b)?;
    exercise_device(&devices[0], &devices[1], local)?;
    exercise_device(&devices[1], &devices[0], local)?;
    if before != [devices[0].client.drives()?, devices[1].client.drives()?] {
        return Err("Drive state changed during the test".into());
    }
    println!("Both drive states unchanged");
    Ok(())
}
