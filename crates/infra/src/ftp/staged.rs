//! Publish regular FTP uploads only after the sender has finished (and, for
//! replacements, verified) the staged bytes. No fallback to STOR on the target.
use super::{Remote, parent_and_name};
use crate::{duplicates::hash_stream, net, safety};
use monkey_commander_core::job::Reporter;
use monkey_commander_domain::{tr, trf};
use sha2::{Digest, Sha256};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Debug)]
struct Unconfirmed(String);

impl std::fmt::Display for Unconfirmed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Unconfirmed {}

/// If RNTO's reply went missing, recheck the final name before any retry.
pub(crate) fn publication_uncertain(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<Unconfirmed>())
}

struct Workspace {
    dir: Remote,
    staged: Remote,
    backup: Remote,
}

impl Workspace {
    fn new(target: &Remote, name: &str) -> Self {
        // Reserve one workspace per target even across app instances. A
        // leftover folder may contain a user's original, so never reuse it.
        let stamp = Sha256::digest(name.to_ascii_uppercase().as_bytes());
        let id = u64::from_be_bytes(stamp[..8].try_into().unwrap());
        let dir = target.parent().child(&format!("mc-xfer-{id:016x}"));
        let nonce = RandomState::new().hash_one(name);
        Self {
            staged: dir.child(&format!("new-{nonce:016x}.tmp")),
            backup: dir.child(&format!("original-{nonce:016x}.bak")),
            dir,
        }
    }

    /// A failed rename can have succeeded on the server. Never delete or
    /// replace an occupied final path while trying to put the old file back.
    fn recover(&self, target: &Remote, backup_attempted: bool) -> io::Result<()> {
        if backup_attempted && self.backup.entry()?.is_some() {
            if target.entry()?.is_some() {
                return Err(io::Error::other(tr!(
                    "Файл назначения уже существует. Сохранены обе версии.",
                    "The destination is occupied. Both versions were kept."
                )));
            }
            self.backup.rename_once(target)?;
        }
        if self.staged.entry()?.is_some() {
            self.staged.unlink_once()?;
        }
        self.dir.release_dir()
    }
}

impl Remote {
    /// The callback receives the digest of the original, if any. It must finish
    /// its writer and verify staged bytes for every replacement before returning.
    pub(crate) fn write_staged(
        &self,
        overwrite: bool,
        rep: &mut Reporter,
        write: impl FnOnce(&Remote, Option<&str>, &mut Reporter) -> io::Result<()>,
    ) -> io::Result<()> {
        rep.check()?;
        for part in self.path.trim_start_matches('/').split('/') {
            net::check_entry_name(part)?;
            if part.contains(['*', '?']) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    tr!("Недопустимый путь FTP.", "Invalid FTP destination path."),
                ));
            }
        }
        let client = self.current_ultimate();
        let check_access = || {
            self.check_session()?;
            match (client.as_ref(), self.current_ultimate()) {
                (None, None) => {}
                (Some(old), Some(now)) if Arc::ptr_eq(old, &now) => {}
                _ => return Err(net::not_connected(&self.site)),
            }
            safety::check_file(&self.site.path(&self.path), overwrite).map_err(io::Error::other)
        };
        check_access()?;
        let (dir, name) = parent_and_name(&self.path);
        let work = Workspace::new(self, &name);
        let rows = self.read_listing(&dir, true)?;
        let initial = Self::find_entry(&rows, &name)?;
        if initial.is_some() && !overwrite {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if initial.as_ref().is_some_and(|s| s.is_dir || s.is_link) {
            return Err(io::Error::other(tr!(
                "Нельзя заменить папку или ссылку FTP.",
                "Cannot replace an FTP folder or link."
            )));
        }
        if Self::find_entry(&rows, &parent_and_name(&work.dir.path).1)?.is_some() {
            return Err(io::Error::other(trf!(
                "Проверьте незавершённую передачу или резервную копию в {}.",
                "Check for a transfer in progress or a recovery copy in {}.",
                work.dir.path
            )));
        }
        drop(rows);
        let original = if let Some(before) = initial {
            Some((before, hash_stream(&mut self.reader()?, &rep.cancel)?))
        } else {
            None
        };
        rep.check()?;
        check_access()?;
        work.dir.reserve_dir().map_err(|e| {
            io::Error::other(trf!(
                "Не удалось создать временную папку {}: {e}",
                "Could not reserve the staging folder {}: {e}",
                work.dir.path
            ))
        })?;
        let mut backup_attempted = false;
        let mut publication_attempted = false;
        let operation = (|| -> io::Result<()> {
            write(
                &work.staged,
                original.as_ref().map(|(_, digest)| digest.as_str()),
                rep,
            )?;
            rep.check()?;
            let now = self.entry()?;
            let changed = || {
                io::Error::other(tr!(
                    "Файл назначения изменился во время передачи.",
                    "The destination changed during the transfer."
                ))
            };
            if let Some((before, digest)) = original {
                let after = now.ok_or_else(changed)?;
                if after.is_dir
                    || after.is_link
                    || before.len != after.len
                    || before.modified != after.modified
                {
                    return Err(changed());
                }
                check_access()?;
                rep.check()?;
                // Once the first rename starts, finish publication or recover.
                // Do not let a late Cancel strand the original in a backup.
                backup_attempted = true;
                self.rename_once(&work.backup)?;
                if hash_stream(&mut work.backup.reader()?, &AtomicBool::new(false))? != digest
                    || self.entry()?.is_some()
                {
                    return Err(changed());
                }
            } else if now.is_some() {
                return Err(if overwrite {
                    changed()
                } else {
                    io::ErrorKind::AlreadyExists.into()
                });
            } else {
                rep.check()?;
            }
            check_access()?;
            publication_attempted = true;
            work.staged.rename_once(self)
        })();
        if let Err(error) = operation {
            let error = match work.recover(self, backup_attempted) {
                Ok(()) => error,
                Err(recovery) => {
                    let path = if backup_attempted {
                        &work.backup.path
                    } else {
                        &work.dir.path
                    };
                    io::Error::other(trf!(
                        "{error}. Проверьте {path}. Ошибка восстановления: {recovery}",
                        "{error}. Check {path}. Recovery failed: {recovery}"
                    ))
                }
            };
            return Err(if publication_attempted {
                io::Error::other(Unconfirmed(error.to_string()))
            } else {
                error
            });
        }
        let cleanup = if backup_attempted {
            work.backup.unlink_once()
        } else {
            Ok(())
        };
        cleanup.and_then(|()| work.dir.release_dir()).map_err(|e| {
            io::Error::other(Unconfirmed(trf!(
                "Файл опубликован. Не удалось очистить {}: {e}",
                "The file was published. Could not clean up {}: {e}",
                work.dir.path
            )))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_core::{Waker, job::Job};
    use std::{fs, io::Write, path::Path, sync::atomic::Ordering, thread, time::Duration};

    fn with_target(tag: &str, test: impl FnOnce(&Remote, &Path, &mut Reporter) + Send + 'static) {
        let (storage, site) = crate::ftp_test_server::served(tag);
        let target = Remote::open(site.clone(), "/home/game.prg".into()).unwrap();
        let local = storage.join("home/game.prg");
        let mut job = Job::spawn(tag.into(), true, Waker::noop(), move |rep| {
            test(&target, &local, rep);
            Ok(String::new())
        });
        for _ in 0..2000 {
            job.poll();
            if job.finished.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        super::super::disconnect(&site);
        fs::remove_dir_all(storage).unwrap();
        job.finished.expect("staged transfer timed out").unwrap();
    }

    fn upload(file: &Remote) -> io::Result<()> {
        let mut writer = file.writer()?;
        writer.write_all(b"new")?;
        writer.finish()
    }

    #[test]
    fn cancellation_and_late_collision_discard_only_the_stage() {
        with_target("xfer-stage-cancel", |target, local, rep| {
            let late = target.write_staged(false, rep, |file, replacing, _| {
                assert!(replacing.is_none());
                upload(file)?;
                fs::write(local, b"arrived")
            });
            assert_eq!(late.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(local).unwrap(), b"arrived");
            let cancelled = target.write_staged(true, rep, |file, replacing, rep| {
                assert!(replacing.is_some());
                upload(file)?;
                rep.cancel.store(true, Ordering::Relaxed);
                Ok(())
            });
            assert_eq!(cancelled.unwrap_err().kind(), io::ErrorKind::Interrupted);
            assert_eq!(fs::read(local).unwrap(), b"arrived");
            assert_eq!(fs::read_dir(local.parent().unwrap()).unwrap().count(), 1);
        });
    }

    #[test]
    fn concurrent_edit_is_preserved_even_if_length_is_unchanged() {
        with_target("xfer-stage-change", |target, local, rep| {
            fs::write(local, b"old").unwrap();
            let changed = target.write_staged(true, rep, |file, replacing, _| {
                assert!(replacing.is_some());
                upload(file)?;
                fs::write(local, b"alt")
            });
            assert!(changed.is_err());
            assert_eq!(fs::read(local).unwrap(), b"alt");
            assert_eq!(fs::read_dir(local.parent().unwrap()).unwrap().count(), 1);
        });
    }

    #[test]
    fn a_new_login_during_upload_blocks_publication() {
        with_target("xfer-stage-login", |target, local, rep| {
            fs::write(local, b"old").unwrap();
            let result = target.write_staged(true, rep, |file, _, _| {
                upload(file)?;
                let login = net::Login {
                    password: Some("pw".into()),
                    ..Default::default()
                };
                net::connect(&target.site, login, None).unwrap();
                Ok(())
            });
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
            assert_eq!(fs::read(local).unwrap(), b"old");
            assert_eq!(fs::read_dir(local.parent().unwrap()).unwrap().count(), 1);
        });
    }

    #[test]
    fn competing_file_prevents_rollback_and_workspace_reuse() {
        with_target("xfer-stage-backup", |target, local, rep| {
            fs::write(local, b"original").unwrap();
            let work = Workspace::new(target, "game.prg");
            work.dir.reserve_dir().unwrap();
            upload(&work.staged).unwrap();
            target.rename_once(&work.backup).unwrap();
            fs::write(local, b"other").unwrap();
            assert!(work.recover(target, true).is_err());
            let clash =
                target.write_staged(true, rep, |_, _, _| panic!("reused a recovery folder"));
            assert!(clash.unwrap_err().to_string().contains(&work.dir.path));
            assert_eq!(fs::read(local).unwrap(), b"other");
            fs::remove_file(local).unwrap();
            work.recover(target, true).unwrap();
            assert_eq!(fs::read(local).unwrap(), b"original");
            assert_eq!(fs::read_dir(local.parent().unwrap()).unwrap().count(), 1);
        });
    }
}
