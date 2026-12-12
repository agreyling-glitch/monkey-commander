use super::protected::{ProtectedReader, Protection, protection};
use monkey_commander_core::Waker;
use monkey_commander_domain::{ops::ArchivePassword, tr};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime},
};

pub struct PasswordRequest {
    pub path: PathBuf,
    pub retry: bool,
    active: Arc<AtomicBool>,
    reply: mpsc::Sender<ArchivePassword>,
}

impl PasswordRequest {
    pub fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn submit(&self, password: &str) {
        let _ = self.reply.send(ArchivePassword::new(password));
    }
}

type Stamp = (u64, SystemTime);
type Secrets = HashMap<PathBuf, (Stamp, ArchivePassword)>;
static SECRETS: LazyLock<Mutex<Secrets>> = LazyLock::new(Default::default);
static PROMPTS: Mutex<Option<(mpsc::Sender<PasswordRequest>, Waker)>> = Mutex::new(None);

pub fn install(waker: Waker) -> mpsc::Receiver<PasswordRequest> {
    let (tx, rx) = mpsc::channel();
    *PROMPTS.lock().unwrap() = Some((tx, waker));
    rx
}

fn identity(path: &Path) -> io::Result<(PathBuf, Stamp)> {
    let path = path.canonicalize()?;
    let m = fs::metadata(&path)?;
    Ok((path, (m.len(), m.modified()?)))
}

pub(super) fn cached(path: &Path) -> Option<ArchivePassword> {
    let mut cache = SECRETS.lock().unwrap();
    if cache.is_empty() {
        return None;
    }
    let (key, stamp) = identity(path).ok()?;
    if let Some((old, password)) = cache.get(&key) {
        if *old == stamp {
            return Some(password.clone());
        }
        cache.remove(&key);
    }
    None
}

pub(crate) fn locked(path: &Path) -> io::Result<bool> {
    Ok(cached(path).is_none() && protection(path)?.is_some())
}

fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, tr!("Отменено", "Cancelled"))
}

// Only listing and extraction workers can wait for the interactive prompt.
pub(crate) fn unlock(path: &Path, cancel: &AtomicBool) -> io::Result<()> {
    if cached(path).is_some() {
        return Ok(());
    }
    let Some(protection) = protection(path)? else {
        return Ok(());
    };
    let (key, stamp) = identity(path)?;
    let mut retry = false;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        let (tx, rx) = mpsc::channel();
        let active = Arc::new(AtomicBool::new(true));
        let (prompts, wake) = PROMPTS.lock().unwrap().clone().ok_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "Archive password required")
        })?;
        prompts
            .send(PasswordRequest {
                path: path.into(),
                retry,
                active: active.clone(),
                reply: tx,
            })
            .map_err(|_| cancelled())?;
        wake.wake();
        let password = loop {
            if cancel.load(Ordering::Relaxed) || cached(path).is_some() {
                active.store(false, Ordering::Release);
                wake.wake();
                return if cancel.load(Ordering::Relaxed) {
                    Err(cancelled())
                } else {
                    Ok(())
                };
            }
            match rx.recv_timeout(Duration::from_millis(150)) {
                Ok(p) => break p,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(cancelled()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        active.store(false, Ordering::Release);
        let result = ProtectedReader::open(path, password.clone()).and_then(|(mut r, _)| {
            if let Protection::Zip(i) | Protection::Seven(Some(i)) = protection {
                r.extract(i, &mut io::sink(), |_| {
                    if cancel.load(Ordering::Relaxed) {
                        Err(cancelled())
                    } else {
                        Ok(())
                    }
                })?;
            }
            Ok(())
        });
        if identity(path)? != (key.clone(), stamp) {
            return Err(io::Error::other("Archive changed while unlocking"));
        }
        match result {
            Ok(()) => {
                SECRETS.lock().unwrap().insert(key, (stamp, password));
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
            Err(_) => retry = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{archive, fsops::StdFileOps, stdfs::StdFs};
    use monkey_commander_core::ports::{FileOps, FileSystem};
    use monkey_commander_domain::OpSpec;
    use std::process::Command;

    // Exercises both user entry points against archives produced independently of our writer.
    #[test]
    #[ignore = "set SEVEN_ZIP to the 7-Zip CLI"]
    fn password_prompts_browse_extract_retry_cancel() {
        let cli = std::env::var_os("SEVEN_ZIP").unwrap();
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("src");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("first.txt"), b"first").unwrap();
        fs::write(src.join("second.txt"), b"second").unwrap();
        let prompts = install(Waker::noop());
        let next = || prompts.recv_timeout(Duration::from_secs(10)).unwrap();
        for (id, ext, method) in [
            (0, "zip", "-mem=AES128"),
            (1, "zip", "-mem=AES192"),
            (2, "zip", "-mem=AES256"),
            (3, "7z", "-mhe=off"),
            (4, "7z", "-mhe=on"),
        ] {
            let path = root.path().join(format!("fixture{id}.{ext}"));
            let output = Command::new(&cli)
                .current_dir(root.path())
                .args(["a", "-psecret", method])
                .arg(&path)
                .arg("src")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let cancel = AtomicBool::new(false);
            assert!(locked(&path).unwrap(), "{method}");
            let dest = root.path().join(format!("out{id}"));
            let extract = || {
                StdFileOps.start(
                    &OpSpec::Unzip {
                        archive: path.clone(),
                        dest: dest.clone(),
                        overwrite: false,
                    },
                    Waker::noop(),
                )
            };
            let mut job = extract();
            drop(next());
            loop {
                job.poll();
                if let Some(r) = job.finished.take() {
                    assert!(r.is_err());
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!dest.exists());

            // For alternate fixtures let either the panel or full extraction request the first password.
            std::thread::scope(|scope| {
                let opening = scope.spawn(|| {
                    if id % 2 == 0 {
                        let items = StdFs.read_panel_dir(&path, &cancel, false).unwrap();
                        assert!(items.iter().any(|e| e.name == "src"));
                    } else {
                        let mut job = extract();
                        loop {
                            job.poll();
                            if let Some(r) = job.finished.take() {
                                r.unwrap();
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                });
                next().submit("incorrect");
                let retry = next();
                assert!(retry.retry);
                retry.submit("secret");
                opening.join().unwrap();
            });
            if id % 2 == 0 {
                let mut job = extract();
                loop {
                    job.poll();
                    if let Some(r) = job.finished.take() {
                        r.unwrap();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            assert_eq!(fs::read(dest.join("src/second.txt")).unwrap(), b"second");
            assert_eq!(
                archive::read(&path.join("src/second.txt"), 1024, false, &cancel)
                    .unwrap()
                    .0,
                b"second"
            );
            assert_eq!(
                archive::read(&path.join("src/second.txt"), 2, true, &cancel)
                    .unwrap()
                    .0,
                b"se"
            );
            assert!(prompts.try_recv().is_err());
        }
    }
}
