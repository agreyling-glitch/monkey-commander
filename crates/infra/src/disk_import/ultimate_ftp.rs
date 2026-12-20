//! Verified F5 publication on a session explicitly connected as a C64 Ultimate.
//! Ultimate FileManager::rename_impl serializes renames and rejects an occupied destination:
//! <https://github.com/GideonZ/1541ultimate/blob/master/software/filemanager/filemanager.cc>.
use crate::{d64, ftp, net, ultimate::UltimateClient};
use monkey_commander_core::job::Reporter;
use monkey_commander_domain::remote::{self, Site};
use monkey_commander_domain::{tr, trf};
use sha2::{Digest, Sha256};
use std::{
    hash::{BuildHasher, RandomState},
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
};

const CONNECT: &str =
    "Connect via Ctrl+K → Ultimate so the mounted drives can be checked before editing this D64.";

pub(super) fn destination(view: &Path) -> Result<(Site, String), String> {
    let (raw, member) = remote::d64_parts(view).or_else(|| monkey_commander_domain::paths::tapecart_parts(view)).ok_or("Invalid remote D64 location.")?;
    if remote::is_d64_view(view) && d64::DiskFormat::for_path(&raw) != Some(d64::DiskFormat::D64) {
        return Err("D71 and D81 images are read-only.".into());
    }
    if !member.as_os_str().is_empty() {
        return Err("Choose the remote D64 itself as the destination.".into());
    }
    let (site, path) = remote::split(&raw).ok_or("Invalid remote D64 location.")?;
    if !ftp::is_ultimate(&site) {
        return Err(CONNECT.into());
    }
    for part in path.split('/').filter(|p| !p.is_empty()) {
        net::check_entry_name(part).map_err(|e| e.to_string())?;
        if part.contains(['?', '*']) {
            return Err("The destination contains an ambiguous wildcard.".into());
        }
    }
    Ok((site, path))
}

fn read_image(file: &ftp::Remote, limit: usize) -> io::Result<Vec<u8>> {
    let item = file.entry()?.ok_or(io::ErrorKind::NotFound)?;
    if item.is_dir || item.is_link {
        return Err(io::Error::other("The FTP image must be a regular file."));
    }
    if item.len > limit as u64 {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let mut data = Vec::new();
    file.reader()?
        .take((limit + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    if item.len != 0 && item.len != data.len() as u64 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(data)
}

pub(super) struct Snapshot {
    target: ftp::Remote,
    client: Arc<UltimateClient>,
    pub(super) data: Vec<u8>,
}

impl Snapshot {
    pub(super) fn open(view: &Path) -> Result<Self, String> {
        let (site, path) = destination(view)?;
        let target = ftp::Remote::open(site, path).map_err(|e| e.to_string())?;
        let client = target.current_ultimate().ok_or(CONNECT)?;
        let is_disk = remote::is_d64_view(view);
        if is_disk { client.ensure_image_unmounted(&target.path)?; }
        let limit = if is_disk { d64::MAX_IMAGE_BYTES } else { crate::tapecart::MAX_IMAGE_BYTES };
        let data = read_image(&target, limit).map_err(|e| format!("{}: {e}", target.path))?;
        Ok(Self {
            target,
            client,
            data,
        })
    }

    fn check_session(&self) -> io::Result<()> {
        if !self
            .target
            .current_ultimate()
            .is_some_and(|c| Arc::ptr_eq(&c, &self.client))
        {
            return Err(io::Error::new(io::ErrorKind::NotConnected, CONNECT));
        }
        Ok(())
    }

    pub(super) fn commit(&self, edited: &[u8], rep: &Reporter) -> Result<(), String> {
        rep.check().map_err(|e| e.to_string())?;
        self.check_session().map_err(|e| e.to_string())?;
        let workspace = Workspace::reserve(&self.target)?;
        let mut _mount_guard = None;
        let result = (|| -> io::Result<()> {
            let mut writer = workspace.staged.writer()?;
            for chunk in edited.chunks(32 * 1024) {
                rep.check()?;
                writer.write_all(chunk)?;
            }
            writer.finish()?;
            verify(
                &workspace.staged,
                edited,
                "FTP verification failed for the staged image.",
            )?;
            verify(
                &self.target,
                &self.data,
                "The original image changed during the import. Retry the operation.",
            )?;
            // Keep mounts from this app out of both publication and any rollback.
            _mount_guard = Some(self.client.lock_mount_changes().map_err(io::Error::other)?);
            self.check_session()?;
            if !monkey_commander_domain::paths::is_tapecart(Path::new(&self.target.path)) {
                self.client.ensure_image_unmounted(&self.target.path).map_err(io::Error::other)?;
            }
            self.check_session()?;
            rep.check()?;
            // Cancellation stops here. Once a rename begins, finish or recover the transaction.
            self.target.rename_once(&workspace.backup)?;
            verify(
                &workspace.backup,
                &self.data,
                "The image changed before publication.",
            )?;
            if self.target.entry()?.is_some() {
                return Err(io::Error::other(
                    "Another file appeared at the image destination.",
                ));
            }
            workspace.staged.rename_once(&self.target)?;
            verify(
                &self.target,
                edited,
                "The updated image could not be verified at its final path.",
            )?;
            Ok(())
        })();
        if let Err(error) = result {
            return Err(match workspace.recover(&self.target) {
                Ok(()) if error.kind() == io::ErrorKind::Interrupted => error.to_string(),
                Ok(()) => format!("{}: {error}", self.target.path),
                Err(recovery) => format!("{}: {error}. {recovery}", self.target.path),
            });
        }
        workspace
            .backup
            .unlink_once()
            .and_then(|()| workspace.dir.release_dir())
            .map_err(|e| {
                format!(
                    "The updated image was verified. Could not clean up {}: {e}",
                    workspace.dir.path
                )
            })
    }
}

fn verify(file: &ftp::Remote, expected: &[u8], message: &str) -> io::Result<()> {
    if read_image(file, expected.len())? != expected {
        return Err(io::Error::other(message.to_owned()));
    }
    Ok(())
}

/// Use the same private staging reservation as the editor. Ultimate firmware
/// serializes RNTO and refuses an existing destination, including one created
/// between the last directory check and the rename.
pub(crate) fn create_blank_on_ultimate(
    site: Site,
    folder: String,
    filename: &str,
    bytes: &[u8],
) -> Result<std::path::PathBuf, String> {
    let connect = tr!(
        "Подключитесь через Ctrl+K → Ultimate.",
        "Connect via Ctrl+K → Ultimate."
    );
    if !ftp::is_ultimate(&site) {
        return Err(connect.into());
    }
    if folder == "/" {
        return Err(tr!(
            "Сначала откройте том Ultimate.",
            "Open a storage volume on the Ultimate first."
        )
        .into());
    }
    for part in folder.trim_start_matches('/').split('/') {
        net::check_entry_name(part).map_err(|e| e.to_string())?;
        if part.contains(['?', '*']) {
            return Err(tr!("Недопустимый путь FTP.", "Invalid FTP folder path.").into());
        }
    }
    let parent = ftp::Remote::open(site, folder).map_err(|e| e.to_string())?;
    let client = parent.current_ultimate().ok_or(connect)?;
    let target = parent.child(filename);
    let ensure_absent = || -> io::Result<()> {
        if target.entry()?.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                trf!(
                    "Имя «{filename}» уже занято.",
                    "A file or folder named “{filename}” already exists."
                ),
            ));
        }
        Ok(())
    };
    ensure_absent().map_err(|e| e.to_string())?;
    let work = Workspace::reserve(&target)?;
    let operation = (|| -> io::Result<()> {
        let mut output = work.staged.writer()?;
        output.write_all(bytes)?;
        output.finish()?;
        verify(
            &work.staged,
            bytes,
            tr!(
                "Проверка загруженного образа не удалась.",
                "The staged disk image did not match the upload."
            ),
        )?;
        ensure_absent()?;
        if !target
            .current_ultimate()
            .is_some_and(|c| Arc::ptr_eq(&c, &client))
        {
            return Err(io::Error::new(io::ErrorKind::NotConnected, connect));
        }
        work.staged.rename_once(&target)?;
        verify(
            &target,
            bytes,
            tr!(
                "Не удалось подтвердить создание образа.",
                "Could not confirm the new disk image at its final path."
            ),
        )
    })();
    // Even when the RNTO reply was lost, the final path can belong to
    // someone else. Only clean up our staging file and directory.
    let cleanup = work.discard_stage();
    if let Err(e) = cleanup {
        let reason = trf!(
            "Не удалось удалить временную папку {}: {e}",
            "Could not remove the staging folder {}: {e}",
            work.dir.path
        );
        return Err(match operation {
            Ok(()) => reason,
            Err(source) => format!("{source}. {reason}"),
        });
    }
    operation.map_err(|e| format!("{}: {e}", target.path))?;
    Ok(target.site.path(&target.path))
}

struct Workspace {
    dir: ftp::Remote,
    staged: ftp::Remote,
    backup: ftp::Remote,
}

impl Workspace {
    fn reserve(target: &ftp::Remote) -> Result<Self, String> {
        let (_, name) = target.path.rsplit_once('/').ok_or("Invalid FTP target.")?;
        let parent = target.parent();
        // MKD reserves this disk for the duration of the edit, even across app instances.
        // An existing folder may contain a previous interrupted edit; leave it intact.
        let digest = Sha256::digest(name.to_ascii_uppercase().as_bytes());
        let stamp = u64::from_be_bytes(digest[..8].try_into().unwrap());
        let dir = parent.child(&format!("mc-d64-{stamp:016x}"));
        if dir.entry().map_err(|e| e.to_string())?.is_some() {
            return Err(format!(
                "Another import or a recovery folder already exists at {}.",
                dir.path
            ));
        }
        dir.reserve_dir()
            .map_err(|e| format!("Could not reserve {}: {e}", dir.path))?;
        let nonce = RandomState::new().hash_one(name);
        let staged = dir.child(&format!("new-{nonce:016x}.tmp"));
        let backup = dir.child(&format!("original-{nonce:016x}.bak"));
        Ok(Self {
            dir,
            staged,
            backup,
        })
    }

    /// A lost RNTO reply can mean the rename succeeded. Never delete or replace
    /// an occupied destination during recovery, even if its bytes look familiar.
    fn recover(&self, target: &ftp::Remote) -> Result<(), String> {
        let recovery_name = |e: io::Error| {
            format!(
                "Check {} for the original D64. Recovery error: {e}",
                self.backup.path
            )
        };
        if self.backup.entry().map_err(recovery_name)?.is_some() {
            if target.entry().map_err(recovery_name)?.is_some() {
                return Err(format!(
                    "Kept the current destination and the previous image at {}.",
                    self.backup.path
                ));
            }
            self.backup.rename_once(target).map_err(recovery_name)?;
        }
        self.discard_stage().map_err(recovery_name)
    }

    fn discard_stage(&self) -> io::Result<()> {
        if self.staged.entry()?.is_some() {
            self.staged.unlink_once()?;
        }
        self.dir.release_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_core::{Waker, ports::FileOps};
    use monkey_commander_domain::OpSpec;
    use std::{
        fs,
        io::{BufRead, BufReader},
        net::TcpListener,
        path::PathBuf,
        thread,
        time::Duration,
    };

    const EMPTY: &str =
        r#"{"drives":[{"a":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#;
    const MOUNTED: &str = r#"{"drives":[{"a":{"enabled":true,"image_file":"user.d64","image_path":"/home/"}}],"errors":[]}"#;

    fn status(
        site: &Site,
        count: usize,
        mut response: impl FnMut(usize) -> &'static str + Send + 'static,
    ) -> thread::JoinHandle<()> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client =
            UltimateClient::new("127.0.0.1", listener.local_addr().unwrap().port(), "").unwrap();
        ftp::register_ultimate(site, client).unwrap();
        thread::spawn(move || {
            for index in 0..count {
                let (mut stream, _) = listener.accept().unwrap();
                let mut header = BufReader::new(&stream).lines().map(Result::unwrap);
                assert_eq!(header.next().unwrap(), "GET /v1/drives HTTP/1.1");
                for line in header {
                    if line.is_empty() {
                        break;
                    }
                }
                let body = response(index);
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        })
    }

    fn import(sources: &[PathBuf], dest: &Path, overwrite: bool) -> Result<String, String> {
        let op = OpSpec::ImportDiskImage {
            sources: sources.to_owned(),
            dest: dest.to_owned(),
            overwrite,
        };
        let mut job = crate::fsops::StdFileOps.start(&op, Waker::noop());
        for _ in 0..1500 {
            job.poll();
            if let Some(done) = job.finished.take() {
                return done;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("The FTP import did not finish")
    }

    #[test]
    fn tapecart_local_and_ultimate_ftp_create_import_and_overwrite() {
        let (storage, site) = crate::ftp_test_server::served("tapecart-import");
        status(&site, 0, |_| EMPTY).join().unwrap();
        let local = tempfile::tempdir().unwrap();
        let sources = [local.path().join("Game.prg"), local.path().join("Other.prg")];
        let cancel = Default::default();
        for folder in [local.path().to_owned(), site.path("/home")] {
            let path = crate::tapecart::create_blank(&folder, "Demo", "DEMO").unwrap();
            assert!(crate::tapecart::create_blank(&folder, "Demo", "OTHER").is_err());
            let view = if remote::is_remote(&path) { monkey_commander_domain::paths::tapecart_view(&path) } else { path.clone() };
            assert!(crate::archive::read_dir(&view, &cancel).unwrap().is_empty());
            fs::write(&sources[0], [1, 8, 42]).unwrap();
            fs::write(&sources[1], [0, 16, 99]).unwrap();
            import(&sources, &view, false).unwrap();
            fs::write(&sources[0], [1, 8, 55]).unwrap();
            import(&sources[..1], &view, false).unwrap();
            let read = |name: &str| crate::archive::read(&view.join(name), 100, false, &cancel).unwrap().0;
            assert_eq!(read("Game.prg"), [1, 8, 42]);
            fs::write(&sources[1], [0]).unwrap();
            assert!(import(&sources, &view, true).is_err());
            assert_eq!(read("Game.prg"), [1, 8, 42]);
            import(&sources[..1], &view, true).unwrap();
            assert_eq!(read("Game.prg"), [1, 8, 55]);
            assert_eq!(read("Other.prg"), [0, 16, 99]);
        }
        assert_eq!(fs::read_dir(storage.join("home")).unwrap().count(), 1);
    }

    #[test]
    fn ultimate_ftp_import_roundtrip_rejects_mount_conflicts_and_unrelated_profiles() {
        let (storage, site) = crate::ftp_test_server::served("ultimate-import");
        let folder = storage.join("home");
        let disk = folder.join("user.d64");
        let blank = crate::archive::blank::blank_d64();
        fs::write(&disk, &blank).unwrap();
        let local = tempfile::tempdir().unwrap();
        let sources = [
            local.path().join("game.prg"),
            local.path().join("notes.seq"),
        ];
        fs::write(&sources[0], [1, 8, 0, 99]).unwrap();
        fs::write(&sources[1], b"TEST\r").unwrap();
        let dest = remote::d64_view(&site.path("/home/user.d64")).unwrap();
        assert!(
            import(&sources, &dest, false)
                .unwrap_err()
                .contains("Ctrl+K")
        );
        let server = status(&site, 1, |_| MOUNTED);
        assert!(import(&sources, &dest, false).is_err());
        server.join().unwrap();
        assert_eq!(fs::read(&disk).unwrap(), blank);
        let server = status(&site, 2, |i| if i == 0 { EMPTY } else { MOUNTED });
        assert!(import(&sources, &dest, false).is_err());
        server.join().unwrap();
        assert_eq!(fs::read(&disk).unwrap(), blank);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        // A different writer changes this same-length D64 during the final device poll.
        // After the rename, the backup check detects it and restores that writer's bytes.
        let mut different = blank.clone();
        different[357 * 256 + 0x90] = b'X';
        let replacement = different.clone();
        let target = disk.clone();
        let server = status(&site, 2, move |i| {
            if i == 1 {
                fs::write(&target, &replacement).unwrap();
            }
            EMPTY
        });
        assert!(import(&sources, &dest, false).is_err());
        server.join().unwrap();
        assert_eq!(fs::read(&disk).unwrap(), different);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        let reconnect = site.clone();
        let server = status(&site, 2, move |i| {
            if i == 1 {
                let login = net::Login {
                    password: Some("pw".into()),
                    ..Default::default()
                };
                ftp::connect(&reconnect, login).unwrap();
            }
            EMPTY
        });
        assert!(
            import(&sources, &dest, false)
                .unwrap_err()
                .contains("Ctrl+K")
        );
        server.join().unwrap();
        assert!(!ftp::is_ultimate(&site));
        assert_eq!(fs::read(&disk).unwrap(), different);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        let server = status(&site, 3, |_| EMPTY);
        import(&sources, &dest, false).unwrap();
        let bytes = fs::read(&disk).unwrap();
        let dir = d64::parse_directory(&bytes).unwrap();
        for (entry, source) in dir.entries.iter().zip(&sources) {
            assert_eq!(
                d64::extract_file(&bytes, entry.slot).unwrap(),
                fs::read(source).unwrap()
            );
        }
        assert_eq!(dir.entries.len(), 2);
        assert_eq!(dir.entries[0].name, "GAME");
        assert_eq!(dir.entries[1].file_type, "SEQ");
        import(&sources, &dest, false).unwrap(); // no second mount check or FTP write for skip
        server.join().unwrap();
        assert_eq!(fs::read(&disk).unwrap(), bytes);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        ftp::disconnect(&site);
        assert!(!ftp::is_ultimate(&site));
        fs::remove_dir_all(storage).unwrap();
    }

    #[test]
    fn ultimate_ftp_recovery_keeps_competing_files_and_an_existing_workspace() {
        let (storage, site) = crate::ftp_test_server::served("ultimate-recovery");
        let file = ftp::Remote::open(site.clone(), "/home/original.d64".into()).unwrap();
        let local = storage.join("home/original.d64");
        fs::write(&local, b"original").unwrap();
        let work = Workspace::reserve(&file).unwrap();
        assert!(Workspace::reserve(&file).is_err());
        file.rename_once(&work.backup).unwrap();
        fs::write(&local, b"competing bytes").unwrap();
        assert!(work.recover(&file).unwrap_err().contains(&work.backup.path));
        assert_eq!(fs::read(&local).unwrap(), b"competing bytes");
        assert_eq!(read_image(&work.backup, 100).unwrap(), b"original");
        fs::remove_file(&local).unwrap();
        work.recover(&file).unwrap();
        assert_eq!(fs::read(&local).unwrap(), b"original");
        assert_eq!(fs::read_dir(storage.join("home")).unwrap().count(), 1);
        ftp::disconnect(&site);
        fs::remove_dir_all(storage).unwrap();
    }
}
