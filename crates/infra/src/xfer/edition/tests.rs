use super::*;
use monkey_commander_core::{Waker, job::Job};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

// Use the normal FTP adapter. The only HTTP request this companion accepts is
// a device identity probe. A mount, run or reset would fail the test.
struct Machine {
    home: PathBuf,
    site: remote::Site,
    port: u16,
    identity: Arc<Mutex<String>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Machine {
    fn new(tag: &str) -> Self {
        let (root, site) = crate::ftp_test_server::served(tag);
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let identity = Arc::new(Mutex::new(tag.to_string()));
        let reported = identity.clone();
        let worker = thread::spawn(move || {
            loop {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let Some(first) = lines.next() else {
                    break;
                };
                assert_eq!(first.unwrap(), "GET /v1/info HTTP/1.1");
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let id = reported.lock().unwrap().clone();
                let body = serde_json::json!({"product":"C64 Ultimate","unique_id":id,"errors":[]})
                    .to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        Self {
            home: root.join("home"),
            site,
            port,
            identity,
            worker: Some(worker),
        }
    }

    fn login(&self) -> Arc<UltimateClient> {
        let client = UltimateClient::new("127.0.0.1", self.port, "").unwrap();
        let id = self.identity.lock().unwrap().clone();
        let info =
            serde_json::from_value(serde_json::json!({"product":"C64 Ultimate","unique_id":id}))
                .unwrap();
        client
            .prepare_protection(Some("127.0.0.1"), None, self.port, false, Some(&info), None)
            .unwrap();
        ftp::register_ultimate(&self.site, client).unwrap()
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        ftp::disconnect(&self.site);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        let result = self.worker.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

fn job(
    edition: &Edition,
    work: impl FnOnce(Edition, &mut Reporter) -> Result<String, String> + Send + 'static,
) -> Job {
    let edition = edition.clone();
    let mut job = Job::spawn("Copy edition".into(), true, Waker::noop(), move |rep| {
        work(edition, rep)
    });
    for _ in 0..3000 {
        job.poll();
        if job.finished.is_some() {
            return job;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("Edition transfer timed out");
}

#[test]
fn two_ultimates_retry_only_missing_files_and_recheck_the_whole_set() {
    let a = Machine::new("edition-source");
    let b = Machine::new("edition-target");
    let items = ["A", "B"].map(|side| {
        (
            Source::File(a.site.path(&format!("/home/{side}.d64"))),
            format!("Disk {side}.d64"),
        )
    });
    let edition = Edition::new(
        b.site.path("/home/Game"),
        b.login(),
        Some(a.login()),
        items.into(),
    )
    .unwrap()
    .with_sizes([3, 3])
    .unwrap();
    fs::write(a.home.join("A.d64"), b"one").unwrap();
    let partial = job(&edition, |e, r| e.copy(None, r));
    assert!(matches!(partial.finished, Some(Err(_))));
    assert_eq!(
        partial.files[0].status,
        Status::Verified,
        "{:?}",
        partial.files
    );
    assert_eq!(partial.files[1].status, Status::Failed);
    assert!(!edition.verified(&partial.files));
    assert!(edition.check_launch().is_err());
    fs::write(a.home.join("B.d64"), b"two").unwrap();
    // The completed file must not be re-sent, even when selected for retry.
    fs::write(a.home.join("A.d64"), b"new").unwrap();
    let files = partial.files;
    let reviewed = job(&edition, move |e, r| e.review(files, r));
    assert_eq!(reviewed.finished, Some(Ok(String::new())));
    let retry = RetryPlan {
        files: reviewed.files,
        selected: vec![0, 1, 1],
    };
    let complete = job(&edition, move |e, r| e.copy(Some(retry), r));
    assert!(edition.verified(&complete.files), "{:?}", complete.finished);
    assert_eq!(fs::read(b.home.join("Game/Disk A.d64")).unwrap(), b"one");
    assert_eq!(fs::read(b.home.join("Game/Disk B.d64")).unwrap(), b"two");
    ftp::unregister_ultimate(&a.site);
    // A device lock added after the copy blocks writes, never read-only review.
    edition.0.target.client.protect(true);
    let path = &edition.targets()[0];
    assert!(safety::check_file(path, false).is_err());
    edition.check_launch().unwrap();
    assert_eq!(edition.launch_bytes(path).unwrap().as_ref(), b"one");
    edition.0.target.client.protect(false);
    fs::write(b.home.join("Game/Disk B.d64"), b"bad").unwrap();
    assert!(edition.check_launch().is_err());
    assert!(edition.launch_bytes(&edition.targets()[1]).is_err());
}

#[test]
fn queued_copy_rechecks_locks_and_reconciles_only_the_original_digest() {
    let dest = Machine::new("edition-locked");
    let client = dest.login();
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Game.prg");
    fs::write(&source, b"first").unwrap();
    let edition = Edition::new(
        dest.site.path("/home/Game"),
        client.clone(),
        None,
        vec![(Source::File(source.clone()), "Game.prg".into())],
    )
    .unwrap()
    .with_sizes([5])
    .unwrap();
    client.protect(true);
    let blocked = job(&edition, |e, r| e.copy(None, r));
    assert!(matches!(blocked.finished, Some(Err(_))));
    assert!(!dest.home.join("Game").exists());
    client.protect(false);
    let retry = RetryPlan {
        files: blocked.files,
        selected: vec![0],
    };
    let copied = job(&edition, move |e, r| e.copy(Some(retry), r));
    let mut rows = copied.files;
    assert!(edition.verified(&rows), "{:?}", copied.finished);
    // Model a lost rename acknowledgement. Changing both sides must never
    // let new, matching bytes be substituted for the originally sent file.
    rows[0].status = Status::Unconfirmed;
    edition.0.receipts.lock().unwrap()[0].verified = false;
    let target = dest.home.join("Game/Game.prg");
    fs::write(&source, b"other").unwrap();
    fs::write(&target, b"other").unwrap();
    let changed = rows.clone();
    let mismatch = job(&edition, move |e, r| e.review(changed, r));
    assert!(matches!(mismatch.finished, Some(Err(_))));
    assert!(edition.check_launch().is_err());
    fs::write(&target, b"first").unwrap();
    let matched = job(&edition, move |e, r| e.review(rows, r));
    assert!(edition.verified(&matched.files), "{:?}", matched.finished);
}

#[test]
fn local_copy_rejects_replaced_login_changed_identity_and_forged_results() {
    let dest = Machine::new("edition-identity");
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Original.prg");
    fs::write(&source, b"program").unwrap();
    let edition = Edition::new(
        dest.site.path("/home/Game"),
        dest.login(),
        None,
        vec![(Source::File(source), "Renamed.prg".into())],
    )
    .unwrap();
    let copied = job(&edition, |e, r| e.copy(None, r));
    let mut rows = copied.files;
    assert!(edition.verified(&rows), "{:?}", copied.finished);
    let path = dest.site.path("/home/Game/Renamed.prg");
    assert_eq!(edition.launch_bytes(&path).unwrap().as_ref(), b"program");
    assert!(
        edition
            .launch_bytes(&dest.site.path("/home/Other.prg"))
            .is_err()
    );
    assert!(!edition.verified(&[]));
    for status in [Status::Skipped, Status::Copied, Status::Unconfirmed] {
        rows[0].status = status;
        assert!(!edition.verified(&rows));
    }
    rows[0].status = Status::Verified;
    rows[0].target = dest.site.path("/home/Other.prg");
    assert!(!edition.verified(&rows));
    let replacement = dest.login();
    assert!(edition.check_launch().is_err());
    let rechecked = edition.reconnect(replacement).unwrap();
    rechecked.check_launch().unwrap();
    assert!(matches!(
        job(&rechecked, |e, r| e.copy(None, r)).finished,
        Some(Err(_))
    ));
    *dest.identity.lock().unwrap() = "different-machine".into();
    assert!(rechecked.check_launch().is_err());
    assert!(edition.reconnect(dest.login()).is_err());
}

#[test]
fn no_adoption_of_existing_folders_or_occupied_retry_targets() {
    let dest = Machine::new("edition-collision");
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("Game.prg");
    fs::write(&local, b"main").unwrap();
    let client = dest.login();
    let plan = |folder: &str| {
        Edition::new(
            dest.site.path(folder),
            client.clone(),
            None,
            vec![(Source::File(local.clone()), "Game.prg".into())],
        )
        .unwrap()
        .with_sizes([5])
        .unwrap()
    };
    let edition = plan("/home/Existing");
    fs::create_dir(dest.home.join("Existing")).unwrap();
    let refused = job(&edition, |e, r| e.copy(None, r));
    assert!(matches!(refused.finished, Some(Err(_))));
    assert!(
        fs::read_dir(dest.home.join("Existing"))
            .unwrap()
            .next()
            .is_none()
    );
    let edition = plan("/home/Fresh");
    let changed = job(&edition, |e, r| e.copy(None, r));
    assert_eq!(changed.files[0].status, Status::Failed);
    fs::write(&local, b"fixed").unwrap();
    let occupied = dest.home.join("Fresh/Game.prg");
    fs::write(&occupied, b"other").unwrap();
    let retry = RetryPlan {
        files: changed.files,
        selected: vec![0],
    };
    let closed = job(&edition, move |e, r| e.copy(Some(retry), r));
    assert!(matches!(closed.finished, Some(Err(_))));
    assert_eq!(fs::read(occupied).unwrap(), b"other");
    assert!(edition.check_launch().is_err());
}

#[test]
fn assembly_labels_cannot_change_paths_or_mix_releases() {
    let dest = Machine::new("edition-online");
    let client = dest.login();
    let make = |id: u64, key: &str, name: &str| {
        (
            Source::Online(
                assembly64::Release {
                    id: key.into(),
                    ..Default::default()
                },
                assembly64::File {
                    id,
                    path: "dir/content.d64".into(),
                    size: 100,
                },
            ),
            name.to_string(),
        )
    };
    let plan = |items| Edition::new(dest.site.path("/home/Game"), client.clone(), None, items);
    let a = make(1, "release", "A.d64");
    for b in [
        make(1, "release", "B.d64"),
        make(2, "other", "B.d64"),
        make(2, "release", "a.d64"),
        make(2, "release", "../B.d64"),
        make(2, "release", "B.prg"),
    ] {
        assert!(plan(vec![a.clone(), b]).is_err());
    }
    let edition = plan(vec![a, make(2, "release", "B.d64")]).unwrap();
    let OpSpec::Copy {
        sources, overwrite, ..
    } = edition.spec()
    else {
        panic!()
    };
    assert!(!overwrite);
    assert_eq!(
        sources[1],
        PathBuf::from("Assembly64").join("2").join("content.d64")
    );
    assert_eq!(edition.targets()[1], dest.site.path("/home/Game/B.d64"));
    assert!(!dest.home.join("Game").exists());
}
