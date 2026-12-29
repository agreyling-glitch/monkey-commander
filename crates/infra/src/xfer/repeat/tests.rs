use super::*;
use crate::safety;
use crate::xfer::backup::tests::Machine;
use monkey_commander_core::{
    Waker,
    job::{FileStatus, Job},
};
use std::{
    fs, thread,
    time::{Duration, SystemTime},
};

static RUNNING: AtomicBool = AtomicBool::new(false);

// Internal PC fixtures exercise the real staging and queue paths without a
// network. The public entry point always requires at least one verified device.
struct Folders {
    source: tempfile::TempDir,
    target: tempfile::TempDir,
}
impl Folders {
    fn new() -> Self {
        Self {
            source: tempfile::tempdir().unwrap(),
            target: tempfile::tempdir().unwrap(),
        }
    }
    fn scan(&self, options: Options, hashes: bool) -> Plan {
        let (pair, excluded) = Pair::scan(
            Endpoint::Pc(self.source.path().into()),
            Endpoint::Pc(self.target.path().into()),
            options,
            &RUNNING,
            &mut |_, _| {},
            &mut None,
        )
        .unwrap();
        pair.plan(excluded, hashes, &RUNNING, &mut |_, _| {})
            .unwrap()
    }
}

fn run(copy: Copy) -> Job {
    let mut job = Job::spawn("Repeat".into(), true, Waker::noop(), move |rep| {
        copy.run(rep)
    });
    for _ in 0..3000 {
        job.poll();
        if job.finished.is_some() {
            return job;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("Repeat copy timed out");
}

#[test]
fn require_verified_endpoint_and_ordinary_paths() {
    let f = Folders::new();
    assert!(
        compare(
            f.source.path().into(),
            None,
            f.target.path().into(),
            None,
            Options::default(),
            false,
            &RUNNING
        )
        .is_err()
    );
    assert!(Endpoint::new(f.source.path().into(), Some("unknown".into())).is_err());
    assert!(Endpoint::new(f.source.path().join("../here"), None).is_err());
    for name in [
        "?",
        "bad*name",
        "../parent",
        "aux.txt",
        r"bad\leaf",
        "C:volume",
        "a\u{fffd}b",
    ] {
        assert!(invalid_name(name));
    }
}

#[test]
fn metadata_match_is_tentative_until_checked_and_differences_are_opt_in() {
    let f = Folders::new();
    let time = SystemTime::now() - Duration::from_secs(30);
    for (root, data) in [(&f.source, b"AAA"), (&f.target, b"BBB")] {
        let path = root.path().join("same.prg");
        fs::write(&path, data).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }
    let plan = f.scan(Options::default(), false);
    assert_eq!(plan.rows[0].status, Status::Tentative);
    assert!(plan.prepare(&[0], &RUNNING).is_err());
    let checked = f.scan(Options::default(), true);
    assert_eq!(checked.rows[0].status, Status::Different);
    assert!(checked.prepare(&[], &RUNNING).is_err());
    assert!(checked.prepare(&[0, 0], &RUNNING).is_err());
    let job = run(checked.prepare(&[0], &RUNNING).unwrap());
    assert!(job.finished.as_ref().unwrap().is_ok(), "{:?}", job.finished);
    assert_eq!(job.files[0].status, FileStatus::Verified);
    assert_eq!(
        f.scan(Options::default(), true).rows[0].status,
        Status::Identical
    );
}

#[test]
fn nested_names_and_exclusions_preserve_source_and_target_only() {
    let f = Folders::new();
    let folder = f.source.path().join("Démos");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("Lønningdal.crt"), b"cart").unwrap();
    fs::write(folder.join("Notes.TXT"), b"notes").unwrap();
    fs::write(folder.join("saved.Tmp"), b"temp").unwrap();
    fs::write(f.target.path().join("scores"), b"keep").unwrap();
    let opts = Options {
        skip_tmp: true,
        skip_txt: true,
        names: BTreeMap::from([
            ("Démos".into(), "Demos".into()),
            ("Démos/Lønningdal.crt".into(), "Lonningdal.crt".into()),
        ]),
        ..Default::default()
    };
    let plan = f.scan(opts.clone(), false);
    assert_eq!(plan.excluded, 2);
    assert_eq!(plan.rows.len(), 2);
    assert_eq!(plan.rows[0].target, "Demos/Lonningdal.crt");
    assert_eq!(plan.rows[1].status, Status::TargetOnly);
    assert!(plan.prepare(&[1], &RUNNING).is_err());
    let copy = plan.prepare(&[0], &RUNNING).unwrap();
    let hashes = copy.hashes();
    let job = run(copy);
    assert!(job.finished.as_ref().unwrap().is_ok(), "{:?}", job.finished);
    assert_eq!(
        fs::read(f.target.path().join("Demos/Lonningdal.crt")).unwrap(),
        b"cart"
    );
    assert_eq!(fs::read(f.target.path().join("scores")).unwrap(), b"keep");
    assert!(folder.join("Lønningdal.crt").exists());
    assert_eq!(f.scan(opts, false).hashes(), hashes);
}

#[test]
fn alias_occupant_needs_approval_and_changed_occupant_blocks_again() {
    let f = Folders::new();
    let source = f.source.path().join("Démo.prg");
    let target = f.target.path().join("Demo.prg");
    let mut options = Options::default();
    options.names.insert("Démo.prg".into(), "Demo.prg".into());
    fs::write(&source, b"one").unwrap();
    fs::write(&target, b"one").unwrap();
    options.approved = f.scan(options.clone(), false).hashes();
    fs::write(&source, b"two").unwrap();
    assert_eq!(
        f.scan(options.clone(), false).rows[0].status,
        Status::Different
    );
    fs::write(&target, b"new").unwrap();
    let plan = f.scan(options, false);
    assert_eq!(plan.issues.len(), 1);
    assert_eq!(plan.issues[0].source, "Démo.prg");
    assert_eq!(plan.issues[0].suggested, "Demo 2.prg");
    assert!(plan.prepare(&[0], &RUNNING).is_err());
    assert_eq!(fs::read(target).unwrap(), b"new");
}

#[test]
fn malformed_and_colliding_mappings_never_authorize_a_write() {
    let f = Folders::new();
    fs::write(f.source.path().join("aa"), b"one").unwrap();
    fs::write(f.source.path().join("bb"), b"two").unwrap();
    for name in ["AA", "../other", "?", "CON", "bad*name", "A/B"] {
        let mut opts = Options::default();
        opts.names.insert("bb".into(), name.into());
        let mut plan = f.scan(opts, false);
        assert_eq!(plan.issues.len(), 1);
        plan.issues.clear();
        assert!(plan.prepare(&[0], &RUNNING).is_err());
    }
    let mut plan = f.scan(Options::default(), false);
    plan.rows[0].target = "changed".into();
    assert!(plan.prepare(&[0], &RUNNING).is_err());
    assert_eq!(fs::read_dir(f.target.path()).unwrap().count(), 0);
}

#[test]
fn saved_alias_cannot_hide_a_later_natural_name() {
    let f = Folders::new();
    fs::write(f.source.path().join("Aé.prg"), b"alias").unwrap();
    fs::write(f.source.path().join("zulu.PRG"), b"separate").unwrap();
    fs::write(f.target.path().join("Zulu.prg"), b"alias").unwrap();
    let mut opts = Options::default();
    opts.names.insert("Aé.prg".into(), "Zulu.prg".into());
    let plan = f.scan(opts, true);
    assert_eq!(plan.issues.len(), 1);
    assert_eq!(plan.issues[0].source, "Aé.prg");
    assert_eq!(plan.issues[0].suggested, "Zulu 2.prg");
    assert_eq!(plan.rows[0].source, "zulu.PRG");
    assert!(plan.prepare(&[0], &RUNNING).is_err());
}

#[test]
fn changed_or_new_destination_is_never_an_implicit_replacement() {
    let f = Folders::new();
    fs::write(f.source.path().join("one"), b"first").unwrap();
    fs::write(f.source.path().join("two"), b"second").unwrap();
    let plan = f.scan(Options::default(), false);
    let copy = plan.prepare(&[0, 1], &RUNNING).unwrap();
    fs::write(f.target.path().join("two"), b"keep").unwrap();
    assert!(plan.prepare(&[0, 1], &RUNNING).is_err());
    assert!(run(copy).finished.unwrap().is_err());
    assert!(!f.target.path().join("one").exists());
    assert_eq!(fs::read(f.target.path().join("two")).unwrap(), b"keep");
}

#[test]
fn frozen_hash_rejects_same_size_edits_with_preserved_times_before_any_write() {
    for edit_original in [false, true] {
        let f = Folders::new();
        fs::write(f.source.path().join("a"), b"first").unwrap();
        fs::write(f.source.path().join("b"), b"game").unwrap();
        fs::write(f.target.path().join("b"), b"orig").unwrap();
        let plan = f.scan(Options::default(), true);
        let copy = plan.prepare(&[0, 1], &RUNNING).unwrap();
        let path = if edit_original {
            f.target.path()
        } else {
            f.source.path()
        }
        .join("b");
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, b"edit").unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert!(plan.prepare(&[0, 1], &RUNNING).is_err());
        assert!(run(copy).finished.unwrap().is_err());
        assert!(!f.target.path().join("a").exists());
    }
}

#[test]
fn cancellation_stops_during_inventory_and_before_review() {
    let f = Folders::new();
    fs::write(f.source.path().join("data"), b"one").unwrap();
    let plan = f.scan(Options::default(), false);
    let cancel = AtomicBool::new(false);
    let result = plan.prepare_with_progress(&[0], &cancel, &mut |_, _| {
        cancel.store(true, Ordering::Relaxed)
    });
    assert!(result.is_err());
    assert!(plan.prepare(&[0], &cancel).is_err());
    assert_eq!(fs::read_dir(f.target.path()).unwrap().count(), 0);
}

#[test]
fn new_protection_after_review_stops_queue() {
    // Safe Mode is process-wide. Isolate this check from parallel tests and
    // never initialize a user preference path in the child.
    const CHILD: &str = "MONKEY_COMMANDER_REPEAT_PROTECTION_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("xfer::repeat::tests::new_protection_after_review_stops_queue")
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return;
    }
    safety::initialize(None);
    let f = Folders::new();
    fs::write(f.source.path().join("a"), b"first").unwrap();
    let plan = f.scan(Options::default(), false);
    let copy = plan.prepare(&[0], &RUNNING).unwrap();
    safety::set_mode(safety::Mode::ReadOnly);
    assert!(
        f.scan(Options::default(), true)
            .prepare(&[0], &RUNNING)
            .is_err()
    );
    assert!(run(copy).finished.unwrap().is_err());
    assert!(!f.target.path().join("a").exists());
}

#[test]
fn verified_ftp_pair_keeps_target_only_and_obeys_lock_and_identity() {
    let source = Machine::new("repeat-source");
    let target = Machine::new("repeat-target");
    let a = source.login();
    let b = target.login();
    fs::create_dir(source.volume.join("Games")).unwrap();
    fs::write(source.volume.join("Games/Add.prg"), b"demo").unwrap();
    fs::write(source.volume.join("Score.sav"), b"new").unwrap();
    fs::write(target.volume.join("Score.sav"), b"old").unwrap();
    fs::write(target.volume.join("Extra.prg"), b"keep").unwrap();
    let scan = || {
        compare(
            a.site.path("/SD"),
            Some(a.id.clone()),
            b.site.path("/SD"),
            Some(b.id.clone()),
            Options::default(),
            true,
            &RUNNING,
        )
        .unwrap()
    };
    let plan = scan();
    assert_eq!(
        plan.rows.iter().map(|r| r.status).collect::<Vec<_>>(),
        [Status::New, Status::Different, Status::TargetOnly]
    );
    let copy = plan.prepare(&[0, 1], &RUNNING).unwrap();
    b.client.protect(true);
    let locked = scan().prepare(&[0], &RUNNING);
    let job = run(copy.clone());
    b.client.protect(false);
    assert!(locked.is_err() && job.finished.unwrap().is_err());
    assert!(!target.volume.join("Games").exists());
    let job = run(copy);
    assert!(job.finished.as_ref().unwrap().is_ok(), "{:?}", job.finished);
    assert!(job.files.iter().all(|f| f.status == FileStatus::Verified));
    assert_eq!(
        fs::read(target.volume.join("Games/Add.prg")).unwrap(),
        b"demo"
    );
    assert_eq!(fs::read(target.volume.join("Score.sav")).unwrap(), b"new");
    assert_eq!(fs::read(target.volume.join("Extra.prg")).unwrap(), b"keep");
    fs::write(source.volume.join("Later.prg"), b"next").unwrap();
    let copy = scan().prepare(&[1], &RUNNING).unwrap();
    source.change_id("repeat-another");
    assert!(run(copy).finished.unwrap().is_err());
    assert!(!target.volume.join("Later.prg").exists());
}

#[test]
fn unsafe_ftp_names_point_to_exact_folder_and_pc_names_need_approval() {
    let target = Machine::new("repeat-names");
    let device = target.login();
    let pc = tempfile::tempdir().unwrap();
    fs::write(pc.path().join("Démo.crt"), b"cart").unwrap();
    let mut problem = None;
    let scan = |options, problem: &mut Option<PathBuf>| {
        compare_with_location(
            pc.path().into(),
            None,
            device.site.path("/SD"),
            Some(device.id.clone()),
            options,
            false,
            &RUNNING,
            &mut |_, _| {},
            problem,
        )
    };
    let plan = scan(Options::default(), &mut problem).unwrap();
    assert!(problem.is_none());
    assert_eq!(plan.issues[0].suggested, "Demo.crt");
    let mut options = Options::default();
    options.names.insert("Démo.crt".into(), "Demo.crt".into());
    let plan = scan(options, &mut problem).unwrap();
    let copy = plan.prepare(&[0], &RUNNING).unwrap();
    let job = run(copy);
    assert!(job.finished.as_ref().unwrap().is_ok(), "{:?}", job.finished);
    assert_eq!(fs::read(target.volume.join("Demo.crt")).unwrap(), b"cart");
    fs::create_dir(target.volume.join("Extras")).unwrap();
    fs::write(target.volume.join("Extras/Æble.crt"), b"bad").unwrap();
    let error = scan(Options::default(), &mut problem).err().unwrap();
    assert!(
        error.contains("ASCII") && error.contains("Æble.crt"),
        "{error}"
    );
    assert_eq!(problem, Some(device.site.path("/SD/Extras")));
    let mut problem = None;
    assert!(
        plan.prepare_with_location(&[0], &RUNNING, &mut |_, _| {}, &mut problem)
            .is_err()
    );
    assert_eq!(problem, Some(device.site.path("/SD/Extras")));
}
