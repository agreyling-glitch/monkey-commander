//! Opt-in upload test with a fresh desktop profile and a new /Temp folder per device.
use super::{UltimateTarget, safety};
use monkey_commander_core::{
    Waker,
    job::{FileStatus, Job},
};
use monkey_commander_infra::{
    net,
    xfer::{self, backup::Device},
};
use std::{
    fs,
    path::Path,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

type Check = Result<(), Box<dyn std::error::Error>>;
const FILES: [(&str, &str, &[u8]); 2] = [
    ("Plain.txt", "Plain.txt", b"compatible"),
    (
        "Set ø/Lønningdal.crt",
        "Set o/Lonningdal.crt",
        b"disposable bytes",
    ),
];

fn copy(local: &Path, remote: &Path, approve: bool) -> Check {
    let sources = [local.join("Plain.txt"), local.join("Set ø")];
    let dest = remote.to_owned();
    let mut job = Job::spawn("Review filenames".into(), true, Waker::noop(), move |rep| {
        rep.enable_name_review();
        xfer::copy_with_verification(&sources, &dest, false, true, rep)
    });
    let started = Instant::now();
    let mut reviewed = false;
    let outcome = loop {
        job.poll();
        if let Some(result) = job.finished.take() {
            break result;
        }
        if started.elapsed() > Duration::from_secs(90) {
            job.cancel.store(true, Ordering::Relaxed);
            job.answer_names(None);
            if started.elapsed() > Duration::from_secs(120) {
                return Err("Filename review worker timed out".into());
            }
        } else if let Some(review) = &job.name_review {
            let changes = &review.changes;
            let expected = |old: &str, new: &str, folder: bool| {
                changes
                    .iter()
                    .any(|c| c.original == old && c.suggested == new && c.folder == folder)
            };
            if reviewed
                || changes.len() != 2
                || !expected("Set ø", "Set o", true)
                || !expected("Lønningdal.crt", "Lonningdal.crt", false)
                || !net::resolve(remote)?.list(&Default::default())?.is_empty()
            {
                job.answer_names(None);
                return Err("Unexpected filename suggestions or writes before approval".into());
            }
            reviewed = true;
            let answer = approve.then(|| changes.iter().map(|c| c.suggested.clone()).collect());
            job.answer_names(answer);
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if !reviewed || started.elapsed() > Duration::from_secs(90) {
        return Err(format!("Expected filename review, got {outcome:?}").into());
    }
    if approve {
        outcome?;
        if job.files.len() != FILES.len()
            || job.files.iter().any(|f| f.status != FileStatus::Verified)
        {
            return Err("Expected both files to verify".into());
        }
    } else if outcome.is_ok() || !net::resolve(remote)?.list(&Default::default())?.is_empty() {
        return Err("Cancellation did not stop the entire upload".into());
    }
    Ok(())
}

fn roundtrip(t: &UltimateTarget, local: &Path, folder: &str) -> Check {
    let dest = t.site.path(folder);
    copy(local, &dest, false)?;
    copy(local, &dest, true)?;
    // Read the server's listing, not just the paths retained by the worker.
    for (dir, expected) in [
        ("", vec!["Plain.txt", "Set o"]),
        ("/Set o", vec!["Lonningdal.crt"]),
    ] {
        let node = net::resolve(&t.site.path(&format!("{folder}{dir}")))?;
        let mut actual: Vec<_> = node
            .list(&Default::default())?
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        actual.sort();
        if actual != expected {
            return Err(format!("Unexpected names on the Ultimate: {actual:?}").into());
        }
    }
    for (original, renamed, bytes) in FILES {
        let remote = t.site.path(&format!("{folder}/{renamed}"));
        let (read, len) = xfer::read_limited(&remote, bytes.len() + 1)?;
        if read != bytes || len != bytes.len() as u64 || fs::read(local.join(original))? != bytes {
            return Err("File contents changed or PC original missing".into());
        }
    }
    if local.join("Set o").exists() {
        return Err("Renamed folder also appeared locally".into());
    }
    Ok(())
}

pub(super) fn exercise(targets: &[UltimateTarget; 2], local: &Path) -> Check {
    let pin = |t: &UltimateTarget| Device::new(t.site.clone(), t.client.clone(), t.name.clone());
    let devices = [pin(&targets[0])?, pin(&targets[1])?];
    if devices[0].id == devices[1].id {
        return Err("Two distinct Ultimates required".into());
    }
    safety::set_mode(safety::Mode::Normal);
    for (t, device) in targets.iter().zip(devices) {
        device.probe(true)?;
        let tag = format!("MC-{:016X}", getrandom::u64()?);
        let folder = format!("/Temp/{tag}");
        let dest = net::resolve(&t.site.path(&folder))?;
        if dest.lstat()?.is_some() {
            return Err("Test destination already exists".into());
        }
        let source = local.join(&tag);
        fs::create_dir(&source)?;
        fs::create_dir(source.join("Set ø"))?;
        for (original, _, bytes) in FILES {
            fs::write(source.join(original), bytes)?;
        }
        dest.mkdir()?;
        println!("{} · disposable filename test in {folder}", t.site.host);
        let result = roundtrip(t, &source, &folder);
        fs::remove_dir_all(&source)?;
        // Never remove an unknown item or a file with unexpected bytes.
        device.probe(true)?;
        let nested = net::resolve(&t.site.path(&format!("{folder}/Set o")))?;
        let has_set = nested.lstat()?.is_some();
        for (_, name, bytes) in FILES {
            if name.contains('/') && !has_set {
                continue;
            }
            let path = t.site.path(&format!("{folder}/{name}"));
            let node = net::resolve(&path)?;
            if node.lstat()?.is_some() {
                if xfer::read_limited(&path, bytes.len() + 1)?.0 != bytes {
                    return Err("Unexpected data. Cleanup stopped.".into());
                }
                node.remove_file()?;
            }
        }
        if has_set {
            nested.remove_dir()?;
        }
        dest.remove_dir()?;
        if dest.lstat()?.is_some() {
            return Err("Temporary folder still present".into());
        }
        result?;
        println!(
            "Cancelled before writes, approved names, verified both files and removed fixtures"
        );
    }
    Ok(())
}
