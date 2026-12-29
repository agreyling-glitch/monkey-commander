//! Exercise the real FTP adapter against the loopback server. Intercept only
//! control lines so faults happen at known transaction boundaries without sleeps.
use super::{copy, copy_with_verification, move_items, tests::run};
use crate::{fsops::StdFileOps, ftp_test_server, net, sftp};
use monkey_commander_core::{
    Waker,
    job::FileStatus::{self, *},
    queue::{OpSpec, Queue},
};
use monkey_commander_domain::remote::{Protocol, Site};
use std::{
    fs, io,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

const FINAL: &str = "/home/Game.prg";

#[derive(Default)]
enum Fault {
    #[default]
    None,
    CorruptRead,
    AcknowledgeWithoutCreating,
    RejectUpload,
    RejectRead,
    LoseRenameReply,
    ChangeSource(PathBuf),
}

enum Reply {
    Pass,
    RejectTransfer,
    DropRename,
}

#[derive(Default)]
struct Trace {
    fault: Fault,
    uploads: Vec<String>,
    readbacks: usize,
    publishes: usize,
}

impl Trace {
    fn command(&mut self, line: &str) -> io::Result<(String, Reply)> {
        let mut reply = Reply::Pass;
        if let Some(path) = line.strip_prefix("STOR ") {
            self.uploads.push(path.to_owned());
            // Forward the real 226 reply, but leave no file at the requested name.
            if matches!(self.fault, Fault::AcknowledgeWithoutCreating) {
                return Ok(("STOR /discarded.bin".into(), Reply::Pass));
            }
            if matches!(self.fault, Fault::RejectUpload) {
                reply = Reply::RejectTransfer;
            }
        }
        if let Some(path) = line.strip_prefix("RETR ")
            && self.uploads.iter().any(|p| p == path)
        {
            self.readbacks += 1;
            match &self.fault {
                Fault::CorruptRead => return Ok(("RETR /damaged.bin".into(), Reply::Pass)),
                Fault::RejectRead => reply = Reply::RejectTransfer,
                Fault::ChangeSource(source) => fs::write(source, b"other")?,
                _ => {}
            }
        }
        if line.strip_prefix("RNTO ") == Some(FINAL) {
            self.publishes += 1;
            if matches!(self.fault, Fault::LoseRenameReply) {
                reply = Reply::DropRename;
            }
        }
        Ok((line.to_owned(), reply))
    }
}

async fn relay(client: TcpStream, server_port: u16, trace: Arc<Mutex<Trace>>) -> io::Result<()> {
    let server = TcpStream::connect(("127.0.0.1", server_port)).await?;
    let (commands, mut to_client) = client.into_split();
    let (replies, mut to_server) = server.into_split();
    let mut commands = BufReader::new(commands).lines();
    let mut replies = BufReader::new(replies).lines();
    let mut reply = Reply::Pass;
    loop {
        tokio::select! {
            line = commands.next_line() => {
                let Some(line) = line? else { return Ok(()) };
                let (cmd, action) = trace.lock().unwrap().command(&line)?;
                reply = action;
                to_server.write_all(format!("{cmd}\r\n").as_bytes()).await?;
            }
            line = replies.next_line() => {
                let Some(mut line) = line? else { return Ok(()) };
                if matches!(reply, Reply::DropRename) && line.starts_with("250 ") {
                    return Ok(());
                }
                if matches!(reply, Reply::RejectTransfer) && line.starts_with("226 ") {
                    line = "426 Transfer aborted".into();
                }
                to_client.write_all(format!("{line}\r\n").as_bytes()).await?;
            }
        }
    }
}

struct Fixture {
    site: Site,
    trace: Arc<Mutex<Trace>>,
    proxy: tokio::task::JoinHandle<()>,
    root: tempfile::TempDir,
    source: PathBuf,
    target: PathBuf,
}

impl Fixture {
    fn new(fault: Fault) -> Self {
        let root = tempfile::tempdir().unwrap();
        let storage = root.path().join("storage");
        let source = root.path().join("Game.prg");
        let target = storage.join("home/Game.prg");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&source, b"fresh").unwrap();
        fs::write(storage.join("damaged.bin"), b"wrong").unwrap();
        let port = ftp_test_server::start(storage);
        let rt = sftp::test_runtime();
        let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let site = Site {
            protocol: Protocol::Ftp,
            user: "tester".into(),
            host: "127.0.0.1".into(),
            port: listener.local_addr().unwrap().port(),
        };
        let trace = Arc::new(Mutex::new(Trace {
            fault,
            ..Trace::default()
        }));
        let shared = trace.clone();
        let proxy = rt.spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                tokio::spawn(relay(client, port, shared.clone()));
            }
        });
        let login = net::Login {
            password: Some("pw".into()),
            ..Default::default()
        };
        net::connect(&site, login, None).unwrap();
        Self {
            site,
            trace,
            proxy,
            root,
            source,
            target,
        }
    }

    fn copy(&self, overwrite: bool, verify: bool) -> Result<String, String> {
        let (src, dst) = (self.source.clone(), self.site.path(FINAL));
        run(move |rep| {
            if verify {
                copy(&[src], &dst, overwrite, rep)
            } else {
                copy_with_verification(&[src], &dst, overwrite, false, rep)
            }
        })
    }

    fn move_file(&self) -> Result<String, String> {
        let (src, dst) = (self.source.clone(), self.site.path(FINAL));
        run(move |rep| move_items(&[src], &dst, true, rep))
    }

    fn assert_only_target(&self, expected: &[u8]) {
        assert_eq!(fs::read(&self.target).unwrap(), expected);
        assert_eq!(
            fs::read_dir(self.target.parent().unwrap()).unwrap().count(),
            1
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        net::disconnect(&self.site);
        self.proxy.abort();
    }
}

#[test]
fn new_copies_default_to_readback_but_allow_opt_out() {
    for verify in [true, false] {
        let f = Fixture::new(Fault::None);
        f.copy(false, verify).unwrap();
        f.assert_only_target(b"fresh");
        let trace = f.trace.lock().unwrap();
        assert_eq!(trace.readbacks > 0, verify);
        assert_eq!(trace.publishes, 1);
        assert!(!trace.uploads.iter().any(|path| path == FINAL));
    }
}

#[test]
fn missing_zero_byte_upload_reports_the_cause_and_preserves_both_originals() {
    for (moving, verify) in [(false, true), (false, false), (true, true)] {
        let f = Fixture::new(Fault::AcknowledgeWithoutCreating);
        fs::write(&f.source, b"").unwrap();
        let sources = vec![f.source.clone()];
        let dest = f.site.path(FINAL);
        let spec = if moving {
            fs::write(&f.target, b"older").unwrap();
            OpSpec::Move {
                sources,
                dest,
                overwrite: true,
            }
        } else {
            OpSpec::Copy {
                sources,
                dest,
                overwrite: false,
            }
        };
        let mut q = Queue::default();
        q.push_transfer(spec, verify);
        assert_eq!(finish(&mut q), [Failed]);
        let message = &q.tasks[0].results()[0].detail;
        assert!(
            message.contains("FTP") && message.contains('0'),
            "{message}"
        );
        assert!(
            !message.contains("550") && !message.contains("450"),
            "{message}"
        );
        assert_eq!(fs::read(&f.source).unwrap(), b"");
        if moving {
            f.assert_only_target(b"older");
        } else {
            assert_eq!(fs::read_dir(f.target.parent().unwrap()).unwrap().count(), 0);
        }
        let trace = f.trace.lock().unwrap();
        assert_eq!(trace.uploads.len(), 1);
        assert_eq!(trace.readbacks, 0);
        assert_eq!(trace.publishes, 0);
    }
}

#[test]
fn zero_byte_copy_succeeds_when_the_ftp_server_creates_the_file() {
    for verify in [true, false] {
        let f = Fixture::new(Fault::None);
        fs::write(&f.source, b"").unwrap();
        f.copy(false, verify).unwrap();
        f.assert_only_target(b"");
        let trace = f.trace.lock().unwrap();
        assert_eq!(trace.readbacks > 0, verify);
        assert_eq!(trace.publishes, 1);
    }
}

#[test]
fn skip_does_no_upload_and_replacement_always_verifies() {
    let f = Fixture::new(Fault::CorruptRead);
    fs::write(&f.target, b"older").unwrap();
    f.copy(false, true).unwrap();
    assert!(f.trace.lock().unwrap().uploads.is_empty());
    assert!(f.copy(true, false).is_err());
    assert!(f.trace.lock().unwrap().readbacks > 0);
    f.assert_only_target(b"older");
    f.trace.lock().unwrap().fault = Fault::None;
    f.copy(true, false).unwrap();
    f.assert_only_target(b"fresh");
}

#[test]
fn failed_move_preserves_both_originals() {
    for fault in [Fault::CorruptRead, Fault::RejectUpload, Fault::RejectRead] {
        let f = Fixture::new(fault);
        fs::write(&f.target, b"older").unwrap();
        assert!(f.move_file().is_err());
        assert_eq!(fs::read(&f.source).unwrap(), b"fresh");
        assert_eq!(f.trace.lock().unwrap().uploads.len(), 1);
        f.assert_only_target(b"older");
    }
}

#[test]
fn move_preserves_source_changed_during_verification_even_at_same_length() {
    let studio = Fixture::new(Fault::None);
    fs::write(&studio.target, b"fresh").unwrap();
    let den = Fixture::new(Fault::ChangeSource(studio.target.clone()));
    let src = studio.site.path(FINAL);
    let dst = den.site.path(FINAL);
    assert!(run(move |rep| move_items(&[src], &dst, false, rep)).is_err());
    studio.assert_only_target(b"other");
}

#[test]
fn ftp_case_aliases_cannot_replace_the_source_or_move_a_folder_inside_itself() {
    let f = Fixture::new(Fault::None);
    fs::write(&f.target, b"older").unwrap();
    for (from, to) in [(FINAL, "/home/GAME.PRG"), ("/home", "/HOME/nested")] {
        let source = f.site.path(from);
        let target = f.site.path(to);
        assert!(run(move |rep| move_items(&[source], &target, true, rep)).is_err());
    }
    f.assert_only_target(b"older");
    assert!(f.trace.lock().unwrap().uploads.is_empty());
}

#[test]
fn duplicate_move_targets_fail_before_writing_or_deleting_either_source() {
    let f = Fixture::new(Fault::None);
    let second = f.source.with_file_name("other").join("GAME.PRG");
    fs::create_dir(second.parent().unwrap()).unwrap();
    fs::write(&second, b"other").unwrap();
    let sources = [f.source.clone(), second.clone()];
    let target = f.site.path("/home");
    assert!(run(move |rep| move_items(&sources, &target, true, rep)).is_err());
    assert_eq!(fs::read(&f.source).unwrap(), b"fresh");
    assert_eq!(fs::read(&second).unwrap(), b"other");
    assert!(!f.target.exists());
    assert!(f.trace.lock().unwrap().uploads.is_empty());
}

#[test]
fn folder_moves_across_volumes_or_servers_verify_files_and_keep_empty_folders() {
    for same_site in [true, false] {
        let studio = Fixture::new(Fault::None);
        let other = (!same_site).then(|| Fixture::new(Fault::None));
        let den = other.as_ref().unwrap_or(&studio);
        let source = studio.root.path().join("storage/SD/Library");
        let target = den.root.path().join("storage/USB0");
        fs::create_dir_all(source.join("Empty")).unwrap();
        fs::write(source.join("First.prg"), b"fresh").unwrap();
        fs::create_dir(&target).unwrap();
        let from = studio.site.path("/SD/Library");
        let to = den.site.path("/USB0");
        run(move |rep| move_items(&[from], &to, false, rep)).unwrap();
        assert_eq!(
            fs::read(target.join("Library/First.prg")).unwrap(),
            b"fresh"
        );
        assert!(target.join("Library/Empty").is_dir());
        assert!(!source.exists());
        assert_eq!(den.trace.lock().unwrap().uploads.len(), 1);
        assert!(den.trace.lock().unwrap().readbacks > 0);
    }
}

#[test]
fn lost_publish_reply_never_replays_rename_or_deletes_source() {
    let f = Fixture::new(Fault::LoseRenameReply);
    fs::write(&f.target, b"older").unwrap();
    let error = f.move_file().unwrap_err();
    assert_eq!(fs::read(&f.source).unwrap(), b"fresh");
    assert_eq!(fs::read(&f.target).unwrap(), b"fresh");
    assert_eq!(f.trace.lock().unwrap().publishes, 1);
    // The replacement arrived, but its acknowledgement didn't. The error must
    // identify the recovery copy rather than discarding the previous contents.
    let backup = fs::read_dir(f.target.parent().unwrap())
        .unwrap()
        .map(|item| item.unwrap().path())
        .find(|path| path.is_dir())
        .and_then(|dir| fs::read_dir(dir).unwrap().next())
        .expect("missing recovery copy")
        .unwrap()
        .path();
    assert_eq!(fs::read(&backup).unwrap(), b"older");
    assert!(
        error.contains(backup.file_name().unwrap().to_str().unwrap()),
        "{error}"
    );
}

// Exercise the queue, not just the suggestion function. This server is
// ordinarily generic FTP; register it as an Ultimate only in these cases.
fn register_ultimate(f: &Fixture) {
    crate::ftp::register_ultimate(
        &f.site,
        crate::ultimate::UltimateClient::new("127.0.0.1", 80, "").unwrap(),
    )
    .unwrap();
}

fn answer(q: &mut Queue, expected_error: bool, name: Option<&str>) {
    use monkey_commander_core::queue::State;
    for _ in 0..1500 {
        let done = q.poll(&StdFileOps, &Waker::noop());
        if let Some(f) = done.first() {
            panic!("ended before review: {:?}", f.result);
        }
        if let State::Running(job) = &mut q.tasks[0].state
            && let Some(review) = job.name_review.as_ref()
        {
            assert_eq!(review.error.is_some(), expected_error, "{:?}", review.error);
            assert_eq!(review.changes.len(), 1);
            job.answer_names(name.map(|s| vec![s.into()]));
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("No review requested");
}

#[test]
fn compatibility_review_blocks_aliases_and_existing_files_before_any_write() {
    let f = Fixture::new(Fault::None);
    register_ultimate(&f);
    let odd = f.root.path().join("Gåme.prg");
    fs::write(&odd, b"special").unwrap();
    let dir = f.target.parent().unwrap();
    fs::write(dir.join("Taken.prg"), b"keep").unwrap();
    let mut q = Queue::default();
    q.push_transfer(
        OpSpec::Copy {
            sources: vec![f.source.clone(), odd.clone()],
            dest: f.site.path("/home"),
            overwrite: true,
        },
        true,
    );
    answer(&mut q, false, Some("GAME.PRG"));
    answer(&mut q, true, Some("taken.prg"));
    answer(&mut q, true, Some("../bad"));
    answer(&mut q, true, Some("Another.prg"));
    assert_eq!(finish(&mut q), [Verified, Verified]);
    assert_eq!(fs::read(dir.join("Taken.prg")).unwrap(), b"keep");
    assert_eq!(fs::read(dir.join("Another.prg")).unwrap(), b"special");
    assert_eq!(fs::read(odd).unwrap(), b"special");
    assert_eq!(f.trace.lock().unwrap().uploads.len(), 2);
}

#[test]
fn cancelling_folder_merge_or_changing_the_device_keeps_all_sources() {
    let f = Fixture::new(Fault::None);
    register_ultimate(&f);
    let inputs = ["Set ø", "set o"].map(|s| f.root.path().join(s));
    for (i, p) in inputs.iter().enumerate() {
        fs::create_dir(p).unwrap();
        fs::write(p.join(format!("{i}.prg")), b"safe").unwrap();
    }
    let mut q = Queue::default();
    let id = q.push_transfer(
        OpSpec::Copy {
            sources: inputs.to_vec(),
            dest: f.site.path("/home"),
            overwrite: true,
        },
        true,
    );
    answer(&mut q, false, Some("Set o"));
    answer(&mut q, true, None);
    assert!(finish(&mut q).is_empty());
    assert!(matches!(
        q.tasks[0].state,
        monkey_commander_core::queue::State::Cancelled
    ));
    q.retry(id);
    answer(&mut q, false, Some("set o"));
    // Wait for the conflict and switch to another client before approving.
    for _ in 0..1500 {
        q.poll(&StdFileOps, &Waker::noop());
        if let monkey_commander_core::queue::State::Running(j) = &mut q.tasks[0].state
            && j.name_review.is_some()
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    register_ultimate(&f);
    answer(&mut q, true, Some("Separate"));
    assert!(finish(&mut q).is_empty());
    assert!(matches!(
        q.tasks[0].state,
        monkey_commander_core::queue::State::Failed(_)
    ));
    assert_eq!(fs::read_dir(f.target.parent().unwrap()).unwrap().count(), 0);
    assert!(f.trace.lock().unwrap().uploads.is_empty());
    assert!(inputs.iter().all(|p| p.exists()));
}

#[test]
fn selected_replacement_is_retained_for_retry_and_unattended_copy_does_not_guess() {
    let f = Fixture::new(Fault::RejectUpload);
    register_ultimate(&f);
    let odd = f.root.path().join("Gåme.prg");
    fs::write(&odd, b"special").unwrap();
    let src = odd.clone();
    let dest = f.site.path("/home");
    assert!(run(move |rep| copy(&[src], &dest, false, rep)).is_err());
    assert!(f.trace.lock().unwrap().uploads.is_empty());
    let mut q = Queue::default();
    let id = q.push_transfer(
        OpSpec::Copy {
            sources: vec![odd.clone()],
            dest: f.site.path("/home"),
            overwrite: false,
        },
        true,
    );
    answer(&mut q, false, Some("My game.prg"));
    assert_eq!(finish(&mut q), [Failed]);
    let row = &q.tasks[0].results()[0];
    assert_eq!(row.target, f.site.path("/home/My game.prg"));
    assert_eq!(row.source, odd);
    f.trace.lock().unwrap().fault = Fault::None;
    q.retry_files(id, vec![0]);
    assert_eq!(finish(&mut q), [Verified]);
    assert_eq!(
        fs::read(f.target.with_file_name("My game.prg")).unwrap(),
        b"special"
    );
}

#[test]
fn review_covers_new_parents_but_never_rewrites_ordinary_ftp_names() {
    let f = Fixture::new(Fault::None);
    let original = f.source.clone();
    let plain = f.site.path("/home/Ø.prg");
    run(move |rep| copy(&[original], &plain, false, rep)).unwrap();
    let home = f.target.parent().unwrap();
    assert_eq!(fs::read(home.join("Ø.prg")).unwrap(), b"fresh");
    register_ultimate(&f);
    let mut q = Queue::default();
    q.push_transfer(
        OpSpec::Copy {
            sources: vec![f.source.clone()],
            dest: f.site.path("/home/Nøw/side/Other.prg"),
            overwrite: false,
        },
        true,
    );
    answer(&mut q, false, Some("Now"));
    assert_eq!(finish(&mut q), [Verified]);
    assert_eq!(fs::read(home.join("Now/side/Other.prg")).unwrap(), b"fresh");
    assert!(!home.join("Nøw").exists());
}

#[test]
fn reviewed_move_only_removes_the_original_after_confirmation() {
    let f = Fixture::new(Fault::None);
    register_ultimate(&f);
    let odd = f.root.path().join("Ø.prg");
    fs::write(&odd, b"source").unwrap();
    let mut q = Queue::default();
    let id = q.push_transfer(
        OpSpec::Move {
            sources: vec![odd.clone()],
            dest: f.site.path("/home"),
            overwrite: false,
        },
        false,
    );
    answer(&mut q, false, None);
    assert!(finish(&mut q).is_empty());
    assert_eq!(fs::read(&odd).unwrap(), b"source");
    assert!(f.trace.lock().unwrap().uploads.is_empty());
    q.retry(id);
    answer(&mut q, false, Some("O.prg"));
    assert_eq!(finish(&mut q), [Moved]);
    assert!(!odd.exists());
    assert_eq!(
        fs::read(f.target.with_file_name("O.prg")).unwrap(),
        b"source"
    );
}

fn finish(queue: &mut Queue) -> Vec<FileStatus> {
    for _ in 0..1500 {
        if !queue.poll(&StdFileOps, &Waker::noop()).is_empty() {
            return queue.tasks[0].results().iter().map(|r| r.status).collect();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("transfer did not finish")
}

#[test]
fn retry_rechecks_the_lost_reply_and_only_uploads_selected_missing_files() {
    let f = Fixture::new(Fault::LoseRenameReply);
    let remote = f.target.parent().unwrap();
    fs::write(remote.join("Existing.prg"), b"older").unwrap();
    let sources = [
        "First.prg",
        "Existing.prg",
        "Game.prg",
        "Next.prg",
        "Last.prg",
    ]
    .map(|name| f.source.with_file_name(name));
    for path in &sources {
        fs::write(path, b"fresh").unwrap();
    }
    let mut q = Queue::default();
    let id = q.push(OpSpec::Copy {
        sources: sources.to_vec(),
        dest: f.site.path("/home"),
        overwrite: false,
    });
    assert_eq!(
        finish(&mut q),
        [Verified, Skipped, Unconfirmed, Waiting, Waiting]
    );
    assert_eq!(f.trace.lock().unwrap().uploads.len(), 2);
    // Supply stale completed and duplicate selections as well as an uncertain result.
    f.trace.lock().unwrap().fault = Fault::None;
    q.retry_files(id, vec![0, 1, 2, 4, 4]);
    assert_eq!(
        finish(&mut q),
        [Verified, Skipped, Verified, Waiting, Verified]
    );
    assert_eq!(f.trace.lock().unwrap().uploads.len(), 3);
    assert_eq!(fs::read(remote.join("Existing.prg")).unwrap(), b"older");
    assert_eq!(fs::read(remote.join("Last.prg")).unwrap(), b"fresh");
    assert!(!remote.join("Next.prg").exists());
    q.retry_files(id, vec![3]);
    assert_eq!(
        finish(&mut q),
        [Verified, Skipped, Verified, Verified, Verified]
    );
    assert_eq!(fs::read(remote.join("Next.prg")).unwrap(), b"fresh");
    assert_eq!(f.trace.lock().unwrap().uploads.len(), 4);
}
