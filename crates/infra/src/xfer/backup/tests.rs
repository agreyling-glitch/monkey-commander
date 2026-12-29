use super::*;
use monkey_commander_core::{
    Waker,
    job::{FileStatus, Job},
};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    thread,
    time::Duration,
};

// Real loopback FTP data and control connections, plus a read-only Ultimate
// endpoint. Any attempt to configure or start a machine fails the fixture.
pub(in crate::xfer) struct Machine {
    pub volume: PathBuf,
    site: remote::Site,
    port: u16,
    id: Arc<Mutex<String>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Machine {
    pub fn new(tag: &str) -> Self {
        let (root, site) = crate::ftp_test_server::served(tag);
        let volume = root.join("SD");
        fs::create_dir(&volume).unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let id = Arc::new(Mutex::new(tag.to_string()));
        let identity = id.clone();
        let worker = thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let Some(first) = lines.next() else { break };
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let body=match first.unwrap().as_str(){
                    "GET /v1/info HTTP/1.1"=>json!({"product":"C64 Ultimate","unique_id":identity.lock().unwrap().clone(),"errors":[]}),
                    "GET /v1/drives HTTP/1.1"=>json!({"drives":[{"a":{"image_file":"In use.d71","image_path":"/SD/"}},{"b":{"image_file":"","image_path":""}}],"errors":[]}),
                    "GET /v1/configs HTTP/1.1"=>json!({"categories":["Network","Drive A Settings","SID Sockets"],"errors":[]}),
                    "GET /v1/configs/Drive%20A%20Settings/* HTTP/1.1"=>json!({"Drive A Settings":{"Drive enabled":{"current":true},"WiFi Password":{"current":"should-never-be-archived"}},"errors":[]}),
                    other=>panic!("Unexpected machine request: {other}"),
                }.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        Self {
            volume,
            site,
            port,
            id,
            worker: Some(worker),
        }
    }
    pub fn login(&self) -> Device {
        let client = UltimateClient::new("127.0.0.1", self.port, "").unwrap();
        let info = serde_json::from_value(
            json!({"product":"C64 Ultimate","unique_id":self.id.lock().unwrap().clone()}),
        )
        .unwrap();
        client
            .prepare_protection(Some("127.0.0.1"), None, self.port, false, Some(&info), None)
            .unwrap();
        Device::new(
            self.site.clone(),
            ftp::register_ultimate(&self.site, client).unwrap(),
            "Desk".to_string(),
        )
        .unwrap()
    }
    pub fn change_id(&self, id: &str) {
        *self.id.lock().unwrap() = id.to_string();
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

fn run(plan: Plan) -> Job {
    backup_job(move |rep| plan.run(rep))
}

fn backup_job(
    work: impl FnOnce(&mut Reporter) -> Result<Snapshot, String> + Send + 'static,
) -> Job {
    let mut job = Job::spawn("Back up to PC".into(), true, Waker::noop(), move |rep| {
        work(rep).map(|s| s.date)
    });
    for _ in 0..3000 {
        job.poll();
        if job.finished.is_some() {
            return job;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("Backup worker timed out")
}

#[test]
fn automatic_scan_verifies_utf8_names_and_rejects_unavailable_sources_before_writing() {
    let machine = Machine::new("direct-scan");
    let dev = machine.login();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("automatic");
    let start = |folder: &str| {
        let (dev, root, folder) = (dev.clone(), root.clone(), folder.to_owned());
        backup_job(move |rep| automatic(dev, root, vec![folder], false, true, rep))
    };
    assert!(start("/SD/Missing").finished.unwrap().is_err());
    assert!(!root.exists());
    let saves = machine.volume.join("Skår");
    fs::create_dir(&saves).unwrap();
    fs::write(saves.join("Æble.prg"), b"score").unwrap();
    fs::write(saves.join("debug.log"), b"skip").unwrap();
    let job = start("/SD/Skår");
    assert!(matches!(job.finished, Some(Ok(_))), "{:?}", job.finished);
    assert_eq!(job.files.len(), 1);
    assert_eq!(job.files[0].status, FileStatus::Verified);
    let saved = list(&root).unwrap().pop().unwrap();
    saved.verify(&AtomicBool::new(false)).unwrap();
    assert_eq!(saved.files[0].path, "/SD/Skår/Æble.prg");
    assert_eq!(fs::read(saved.object(0).unwrap()).unwrap(), b"score");
}

#[test]
fn sd_placeholder_requires_exact_epoch_and_a_single_empty_directory_entry() {
    let mut rows = vec![ftp::backup_names::Row {
        name: "SD".into(),
        wire: "SD".into(),
        stat: net::Stat {
            is_dir: true,
            modified: Some(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(315_532_800)),
            ..Default::default()
        },
    }];
    assert!(placeholder(&rows));
    rows[0].stat.is_link = true;
    assert!(!placeholder(&rows));
    rows[0].stat.is_link = false;
    rows[0].stat.modified = None;
    assert!(!placeholder(&rows));
    rows[0].stat.modified =
        Some(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(315_532_800));
    rows.push(ftp::backup_names::Row {
        name: "Saves".into(),
        wire: "Saves".into(),
        stat: Default::default(),
    });
    assert!(!placeholder(&rows));
    assert!(!placeholder(&[]));
}

#[test]
fn storage_is_limited_to_portable_unambiguous_names() {
    for path in [
        "/SD",
        "/SD/Folder/Disk.d64",
        "/USB1/Games",
        "/Temp/check.prg",
    ] {
        assert!(storage_path(path), "{path}");
    }
    for path in [
        "",
        "/",
        "SD/A",
        "/SD/",
        "/SD/../Saves",
        "/USB../A",
        "/Flash/Firmware",
        "/SD//File",
        "/SD/CON",
        "/USB1/x:y",
        "/USB1/x\\y",
        "/SD/*.prg",
    ] {
        assert!(!storage_path(path), "{path}");
    }
}

#[test]
fn even_checksum_valid_manifests_reject_aliases_traversal_and_fake_rollbacks() {
    let dir = tempfile::tempdir().unwrap();
    let snapshots = dir.path().join("snapshots");
    fs::create_dir(&snapshots).unwrap();
    let date = "2026-12-27T12:00:00Z";
    let valid = json!({"path":"/SD/Saves/game.prg","size":4,"config":false,"hash":"A".repeat(64)});
    let open = |files: Vec<serde_json::Value>, rollback: bool| {
        let bytes=serde_json::to_vec(&json!({"version":1,"snapshot":{"device":"Desk","id":"machine","date":date,"files":files,"rollback":rollback}})).unwrap();
        let hash = hash_stream(&mut bytes.as_slice(), &AtomicBool::new(false)).unwrap();
        let path = snapshots.join(format!("mc-2026-12-27T120000Z-{hash}.json"));
        fs::write(&path, bytes).unwrap();
        load(&path)
    };
    let snapshot = open(vec![valid.clone()], false).unwrap();
    assert!(snapshot.verify(&AtomicBool::new(false)).is_err());
    assert!(open(vec![valid.clone()], true).is_err());
    let set = |path: &str| {
        let mut row = valid.clone();
        row["path"] = json!(path);
        row
    };
    for path in [
        "/SD/../file",
        "/Flash/rom.bin",
        "/SD/C:/windows",
        "/USB1/PRN",
        "/SD/.ssh/id_rsa",
    ] {
        assert!(open(vec![set(path)], false).is_err(), "{path}");
    }
    for path in [
        "/sd/saves/GAME.PRG",
        "/SD/saves",
        "/SD/Saves/game.prg/inside",
    ] {
        assert!(
            open(vec![valid.clone(), set(path)], false).is_err(),
            "{path}"
        );
    }
    let mut malicious = valid.clone();
    malicious["hash"] = json!("../sensitive");
    assert!(open(vec![malicious], false).is_err());
    let mut spoofed = valid.clone();
    spoofed["config"] = json!(true);
    assert!(open(vec![spoofed], false).is_err());
    let mut forged = valid;
    forged["rollback_for"] = json!("ABCD");
    assert!(open(vec![forged], true).is_err());
}

#[test]
fn incremental_capture_preserves_removed_files_and_excludes_secrets() {
    let machine = Machine::new("vault-incremental");
    let dev = machine.login();
    let cancel = AtomicBool::new(false);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Not created in preview");
    let saves = machine.volume.join("Saves");
    fs::create_dir_all(saves.join("Slot 1")).unwrap();
    for (name, data) in [
        ("A.prg", "old"),
        ("Slot 1/save.prg", "keep"),
        ("Scratch.log", "log"),
        ("passwords.txt", "secret"),
        ("Old.txt", "later removed"),
    ] {
        fs::write(saves.join(name), data).unwrap();
    }
    let inspect = || {
        plan(
            dev.clone(),
            root.clone(),
            vec!["/SD/Saves".into()],
            false,
            true,
            &cancel,
        )
        .unwrap()
    };
    assert_eq!(dev.folders("/", &cancel).unwrap(), vec!["SD"]);
    assert_eq!(dev.folders("/SD", &cancel).unwrap(), vec!["Saves"]);
    let first = inspect();
    assert!(!root.exists());
    assert_eq!(first.changes, vec![Change::New; 3]);
    assert_eq!(first.skipped.len(), 2);
    let job = run(first);
    assert!(matches!(job.finished, Some(Ok(_))), "{:?}", job.finished);
    assert!(job.files.iter().all(|f| f.status == FileStatus::Verified));
    let old = list(&root).unwrap().pop().unwrap();
    old.verify(&cancel).unwrap();
    assert_eq!(old.root(), root);
    fs::write(saves.join("A.prg"), b"new").unwrap();
    fs::remove_file(saves.join("Old.txt")).unwrap();
    let second = inspect();
    assert_eq!(second.changes, vec![Change::Changed, Change::Reused]);
    assert_eq!(second.previous.as_ref(), Some(&old.date));
    assert!(run(second).finished.unwrap().is_ok());
    let all = list(&root).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[1], old);
    assert_eq!(fs::read(old.object(0).unwrap()).unwrap(), b"old");
    assert_eq!(fs::read(all[0].object(0).unwrap()).unwrap(), b"new");
    assert_eq!(old.object(2).unwrap(), all[0].object(1).unwrap());
    assert_eq!(fs::read_dir(root.join("objects")).unwrap().count(), 4);
    old.verify(&cancel).unwrap();
    fs::write(old.object(0).unwrap(), b"bad").unwrap();
    assert!(old.verify(&cancel).is_err());
    all[0].verify(&cancel).unwrap();
    fs::write(&old.path, b"{}").unwrap();
    assert!(load(&old.path).is_err());
    let (valid, bad) = list_checked(&root).unwrap();
    assert_eq!(valid, all[..1]);
    assert_eq!(bad, 1);
}

#[test]
fn same_size_changes_cancellation_and_device_reassignment_cannot_publish() {
    let machine = Machine::new("vault-race");
    let dev = machine.login();
    let cancel = AtomicBool::new(false);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src = machine.volume.join("Save.prg");
    fs::write(&src, b"aaa").unwrap();
    let inspect = || {
        plan(
            dev.clone(),
            root.to_owned(),
            vec!["/SD".into()],
            false,
            false,
            &cancel,
        )
    };
    let initial = inspect().unwrap();
    fs::write(&src, b"bbb").unwrap();
    assert!(run(initial).finished.unwrap().is_err());
    assert!(list(root).unwrap().is_empty());
    assert!(
        plan(
            dev.clone(),
            root.to_owned(),
            vec!["/USB1".into()],
            false,
            false,
            &cancel
        )
        .is_err()
    );
    cancel.store(true, Ordering::Relaxed);
    assert!(inspect().is_err());
    cancel.store(false, Ordering::Relaxed);
    let next = inspect().unwrap();
    machine.change_id("other-ultimate");
    assert!(run(next).finished.unwrap().is_err());
    assert!(list(root).unwrap().is_empty());
}

#[test]
fn configuration_is_a_separate_portable_sanitized_profile() {
    let machine = Machine::new("vault-config");
    let dev = machine.login();
    let dir = tempfile::tempdir().unwrap();
    let inspect = || {
        plan(
            dev.clone(),
            dir.path().to_owned(),
            vec![],
            true,
            false,
            &AtomicBool::new(false),
        )
        .unwrap()
    };
    assert!(run(inspect()).finished.unwrap().is_ok());
    let snapshot = list(dir.path()).unwrap().pop().unwrap();
    assert_eq!(snapshot.files.len(), 1);
    assert!(snapshot.files[0].config);
    let data = fs::read_to_string(snapshot.object(0).unwrap()).unwrap();
    assert!(data.contains("Drive enabled"));
    for token in [
        "should-never-be-archived",
        "WiFi Password",
        "SID Sockets",
        "Network",
        "vault-config",
    ] {
        assert!(!data.contains(token));
    }
    assert_eq!(inspect().changes, vec![Change::Reused]);
}
