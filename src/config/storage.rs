use super::{Connection, Settings, config_path, config_root};
use monkey_commander_domain::tr;
use monkey_commander_infra::write_settings_file;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::time::Duration;

/// Credentials never belong in a connection URL, including keyring labels.
pub(crate) fn has_password(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '\\']).next().unwrap_or_default();
    authority.rsplit_once('@').is_some_and(|(user, _)| {
        user.contains(':')
            || user.as_bytes().windows(3).any(|s| s.eq_ignore_ascii_case(b"%3a"))
    })
}

/// Each open window remembers the connections it actually saw, including edits and removals.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct DiskState {
    original: Vec<Connection>,
    unreadable: bool,
}

fn retry<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..29 {
        match attempt() {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock
                ) || matches!(e.raw_os_error(), Some(32 | 33)) =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
    attempt()
}

fn read_settings(path: &Path) -> io::Result<Option<(Settings, Vec<u8>)>> {
    let bytes = match retry(|| fs::read(path)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&bytes);
    if text.trim().is_empty() {
        return Ok(None);
    }
    let (settings, recognized) = Settings::parse_text(&text);
    if !recognized {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            tr!(
                "Формат файла настроек не распознан",
                "Unrecognized settings file format"
            ),
        ));
    }
    Ok(Some((settings, bytes)))
}

impl Settings {
    pub fn load() -> Self {
        config_root()
            .map(|root| Self::load_from(&root))
            .unwrap_or_default()
    }

    pub(super) fn load_from(root: &Path) -> Self {
        let path = config_path(root);
        let mut unreadable = false;
        let mut read = |path: &Path| match read_settings(path) {
            Ok(settings) => settings.map(|(s, _)| s),
            Err(_) => {
                unreadable = true;
                None
            }
        };
        let mut settings = read(&path)
            .or_else(|| read(&path.with_extension("bak")))
            .or_else(|| {
                // Migrate Quokka's preferences only if Monkey Commander has no settings file.
                if path.try_exists().ok()? {
                    return None;
                }
                let mut legacy = read(&root.join("Quokka").join("settings.txt"))?;
                for c in &mut legacy.connections {
                    c.save_password = false;
                }
                Some(legacy)
            })
            .unwrap_or_default();
        settings.disk = DiskState {
            original: settings.connections.clone(),
            unreadable,
        };
        settings
    }

    pub fn import(&mut self, path: &Path) -> Result<(), String> {
        let (mut imported, _) =
            read_settings(path)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| {
                    tr!(
                        "Файл настроек пуст или отсутствует",
                        "Settings file is empty or missing"
                    )
                    .to_owned()
                })?;
        imported.check_transfer_urls()?;
        // The vault belongs to this computer. Reuse a local credential only for an
        // already configured, identical account and key, never just for a matching label.
        for c in &mut imported.connections {
            c.save_password &= self.connections.iter().any(|local| {
                local.save_password && local.same_profile(c) && local.key_file == c.key_file
            });
        }
        imported.session = std::mem::take(&mut self.session);
        imported.disk = std::mem::take(&mut self.disk);
        *self = imported;
        Ok(())
    }

    pub fn export(&self, path: &Path) -> Result<(), String> {
        self.check_transfer_urls()?;
        if let Some(live) = config_root().map(|root| config_path(&root)) {
            let same = path == live
                || fs::canonicalize(path)
                    .ok()
                    .zip(fs::canonicalize(&live).ok())
                    .is_some_and(|(a, b)| a == b);
            if same {
                return self.clone().save_to(&live).map_err(|e| e.to_string());
            }
        }
        let bytes = self.to_text();
        retry(|| write_settings_file(path, bytes.as_bytes())).map_err(|e| e.to_string())
    }

    fn check_transfer_urls(&self) -> Result<(), String> {
        let paths = self
            .places
            .iter()
            .map(|p| &p.path)
            .chain(self.session.tabs.iter().flatten());
        if self.connections.iter().any(|c| has_password(&c.url))
            || paths.filter_map(|p| p.to_str()).any(has_password)
        {
            return Err(tr!(
                "Удалите пароль из адреса сервера перед переносом настроек.",
                "Remove the password from the server address before transferring settings."
            )
            .to_owned());
        }
        Ok(())
    }

    fn merge_connections(&mut self, disk: Vec<Connection>) {
        let original = &self.disk.original;
        self.connections.retain_mut(|local| {
            if !original.contains(local) {
                return true; // Locally added or edited.
            }
            match disk.iter().find(|remote| remote.same_profile(local)) {
                Some(remote) => {
                    local.clone_from(remote);
                    true
                }
                None => false, // Removed by another window.
            }
        });
        for remote in disk {
            if !original.iter().any(|c| c.same_profile(&remote))
                && !self.connections.iter().any(|c| c.same_profile(&remote))
            {
                self.connections.push(remote);
            }
        }
    }

    pub fn save(&mut self) -> Result<(), String> {
        let Some(root) = config_root() else {
            return Err(tr!("Не найдена папка настроек", "Settings folder not found").to_owned());
        };
        self.save_to(&config_path(&root)).map_err(|e| e.to_string())
    }

    /// Do not change keyring entries if we already know settings cannot be saved.
    pub(crate) fn check_connection_save(&self) -> Result<(), String> {
        if config_root().is_none() {
            return Err(tr!("Не найдена папка настроек", "Settings folder not found").to_owned());
        }
        self.check_readable().map_err(|e| e.to_string())
    }

    fn check_readable(&self) -> io::Result<()> {
        if self.disk.unreadable {
            return Err(io::Error::other(tr!(
                "Не удалось прочитать настройки при запуске. Проверьте файл и перезапустите Monkey Commander.",
                "The settings could not be read at startup. Check the file and restart Monkey Commander."
            )));
        }
        Ok(())
    }

    fn save_to(&mut self, path: &Path) -> io::Result<()> {
        self.check_readable()?;
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        // Serialize the complete read/merge/backup/publish transaction across windows.
        // Keep the lock file between saves so all writers always lock the same file.
        let lock = retry(|| {
            File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path.with_extension("lock"))
        })?;
        retry(|| lock.try_lock().map_err(io::Error::from))?;
        let mut next = self.clone();
        let previous = read_settings(path)?;
        if let Some((other, _)) = &previous {
            next.merge_connections(other.connections.clone());
        }
        let output = next.to_text();
        let bytes = output.as_bytes();
        if previous.as_ref().is_none_or(|(_, old)| old != bytes) {
            if let Some((_, old)) = previous {
                retry(|| write_settings_file(&path.with_extension("bak"), &old))?;
            }
            retry(|| write_settings_file(path, bytes))?;
        }
        next.disk.original.clone_from(&next.connections);
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let id = NEXT.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "monkey-commander-settings-{}-{id}",
                    std::process::id()
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("{e}"),
                }
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn connection(user: &str) -> Connection {
        Connection {
            name: user.into(),
            url: format!("sftp://{user}@server"),
            ..Default::default()
        }
    }

    #[test]
    fn simultaneous_windows_preserve_new_edited_and_deleted_connections() {
        let dir = Fixture::new();
        let path = config_path(&dir.0);
        let mut seed = Settings::load_from(&dir.0);
        seed.connections = vec![connection("removed"), connection("renamed")];
        seed.save_to(&path).unwrap();
        let mut first = Settings::load_from(&dir.0);
        let mut second = Settings::load_from(&dir.0);
        first.connections.remove(0);
        first.connections[0].name = "Updated".into();
        first.connections.push(connection("first"));
        second.connections.push(connection("second"));
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                first.save_to(&path).unwrap();
            });
            scope.spawn(|| {
                start.wait();
                second.save_to(&path).unwrap();
            });
        });
        let final_settings = Settings::load_from(&dir.0);
        let mut names: Vec<_> = final_settings
            .connections
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        names.sort();
        assert_eq!(names, ["Updated", "first", "second"]);
    }

    #[test]
    fn windows_merge_ftp_and_ultimate_profiles_at_the_same_file_server() {
        let dir = Fixture::new();
        let path = config_path(&dir.0);
        let ftp = Connection { name: "Files".into(), url: "ftp://guest@c64".into(), save_password: true, ..Default::default() };
        let device = Connection { name: "Ultimate".into(), ultimate_http_port: Some(80), ..ftp.clone() };
        let alternate = Connection { ultimate_http_port: Some(8080), ..device.clone() };

        let mut first = Settings::load_from(&dir.0);
        let mut second = Settings::load_from(&dir.0);
        first.connections.push(ftp.clone());
        second.connections.extend([device.clone(), alternate.clone()]);
        first.save_to(&path).unwrap();
        second.save_to(&path).unwrap();
        let mut first = Settings::load_from(&dir.0);
        assert_eq!(first.connections.len(), 3);
        assert!([&ftp, &device, &alternate].into_iter().all(|c| first.connections.contains(c)));

        first.connections.retain(|c| !c.same_profile(&device));
        first.save_to(&path).unwrap();
        second.connections.iter_mut().find(|c| c.same_profile(&ftp)).unwrap().name = "Ordinary FTP".into();
        second.save_to(&path).unwrap();
        let final_profiles = Settings::load_from(&dir.0).connections;
        assert_eq!(final_profiles.len(), 2);
        assert!(final_profiles.contains(&alternate));
        assert!(final_profiles.contains(&Connection { name: "Ordinary FTP".into(), ..ftp }));
    }

    #[test]
    fn backup_recovers_empty_or_missing_main_and_survives_recovery() {
        let dir = Fixture::new();
        let path = config_path(&dir.0);
        let mut settings = Settings::load_from(&dir.0);
        settings.connections.push(connection("previous"));
        settings.save_to(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        settings.duplicate_folder_name = "Revisions".into();
        settings.connections.clear();
        settings.save_to(&path).unwrap();
        assert_eq!(fs::read(path.with_extension("bak")).unwrap(), bytes);
        fs::write(&path, "").unwrap();
        let mut recovered = Settings::load_from(&dir.0);
        assert_eq!(recovered.connections, [connection("previous")]);
        recovered.save_to(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(fs::read(path.with_extension("bak")).unwrap(), bytes);
        fs::remove_file(&path).unwrap();
        assert_eq!(
            Settings::load_from(&dir.0).connections,
            [connection("previous")]
        );
    }

    #[cfg(windows)]
    #[test]
    fn unreadable_at_startup_remains_protected_after_unlock_and_import() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = Fixture::new();
        let path = config_path(&dir.0);
        let mut source = Settings::load_from(&dir.0);
        source.connections.push(connection("kept"));
        source.save_to(&path).unwrap();
        let original = fs::read(&path).unwrap();
        let exclusive = File::options()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let mut blocked = Settings::load_from(&dir.0);
        drop(exclusive);
        let export = dir.0.join("transfer.txt");
        fs::write(&export, "dual\t0\n").unwrap();
        blocked.import(&export).unwrap();
        assert!(blocked.save_to(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        let mut recovered = Settings::load_from(&dir.0);
        recovered.show_hidden = true;
        recovered.save_to(&path).unwrap();
        assert_eq!(recovered.connections, [connection("kept")]);
    }

    #[test]
    fn transfer_preserves_local_tabs_and_only_reuses_matching_local_credentials() {
        let dir = Fixture::new();
        let path = dir.0.join("transfer.txt");
        let mut local = Settings::default();
        local.session.tabs[0].push(PathBuf::from(r"D:\Pictures"));
        let mut existing = connection("old");
        existing.save_password = true;
        local.connections.push(existing.clone());
        let original_session = local.session.clone();
        let new = Connection {
            name: existing.name.clone(),
            url: "smb://new@nas/Photo".into(),
            ..existing.clone()
        };
        let mut exported = Settings::default();
        exported.connections = vec![existing.clone(), new];
        exported.duplicate_folder_name = "Photo duplicates".into();
        exported.session.tabs[1].push(PathBuf::from(r"C:\Elsewhere"));
        exported.export(&path).unwrap();
        local.import(&path).unwrap();
        assert_eq!(local.duplicate_folder_name, "Photo duplicates");
        assert_eq!(local.connections[0], existing);
        assert!(!local.connections[1].save_password);
        assert_eq!(local.session, original_session);
        let mut bytes = vec![0xff, b'\n'];
        bytes.extend_from_slice(&fs::read(&path).unwrap());
        fs::write(&path, bytes).unwrap();
        local.import(&path).unwrap();
        assert_eq!(local.duplicate_folder_name, "Photo duplicates");
        let before = local.clone();
        for content in [
            "hello\nworld",
            "connection\tlabel\tftp://a:example@host\t\t1\n",
        ] {
            fs::write(&path, content).unwrap();
            assert!(local.import(&path).is_err());
            assert_eq!(local, before);
        }
        exported.connections[1].url = "smb://a%3Aexample@server/share".into();
        assert!(exported.export(&path).is_err());
    }
}
