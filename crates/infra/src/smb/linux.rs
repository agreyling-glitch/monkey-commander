//! Use the desktop SMB backend for authentication and its FUSE view for I/O.
use super::{ConnectError, Site, tr};
use monkey_commander_domain::{paths::linux_smb_root, remote::Protocol};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const HELPER: &str = include_str!("mount.py");
const LIMIT: usize = 4096;

// A path can be reused after a desktop disconnect. The D-Bus instance,
// unique backend name and mount object identify the operation we own.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Identity {
    bus: String,
    owner: String,
    object: String,
}

#[derive(Deserialize)]
struct Mounted {
    root: PathBuf,
    created: Option<Identity>,
}

// Keep only desktop mount identifiers, never account secrets.
static GUESTS: std::sync::Mutex<Vec<(String, Identity)>> = std::sync::Mutex::new(Vec::new());

pub struct SmbLease {
    site: Site,
    identity: Identity,
}

impl Drop for SmbLease {
    fn drop(&mut self) {
        if self.site.user.is_empty()
            && let Ok(mut guests) = GUESTS.lock()
        {
            guests.retain(|(_, token)| token != &self.identity);
        }
    }
}

impl SmbLease {
    pub fn release(&self) -> io::Result<()> {
        let release = || {
            let request = Request::new(&self.site, None, Some(&self.identity))?;
            run(&request).map(drop)
        };
        release().map_err(|e| io::Error::other(e.to_string()))
    }
}

#[derive(Serialize)]
struct Request<'a> {
    server: &'a str,
    share: &'a str,
    folder: Vec<&'a str>,
    domain: &'a str,
    user: &'a str,
    password: &'a str,
    release: Option<&'a Identity>,
    known_guest: Option<Identity>,
}

impl<'a> Request<'a> {
    // Site::smb has already decoded URL components exactly once and checked
    // every UNC component. Never interpret a subfolder as another URI.
    fn new(
        site: &'a Site,
        password: Option<&'a str>,
        release: Option<&'a Identity>,
    ) -> Result<Self, ConnectError> {
        let mut parts = site.host.trim_start_matches('\\').split('\\');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        if server.len() > 253
            || server.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
            })
            || share.is_empty()
            || share.eq_ignore_ascii_case("IPC$")
        {
            return Err(ConnectError::Failed(
                tr!(
                    "Укажите сетевую папку, например \\\\nas\\photos.",
                    "Enter a disk share such as \\\\nas\\photos."
                )
                .into(),
            ));
        }
        let password = password.unwrap_or_default();
        let (domain, user) = site.user.split_once('\\').unwrap_or(("", &site.user));
        if password.contains('\0')
            || site.user.contains(';')
            || user.contains('\\')
            || (!site.user.is_empty() && (site.user.starts_with('\\') || user.is_empty()))
            || (user.is_empty() && !password.is_empty())
            || domain.trim() != domain
            || user.trim() != user
            || [domain, user, password]
                .iter()
                .any(|part| part.len() >= 256)
        {
            return Err(ConnectError::Failed(tr!(
                "Проверьте имя пользователя и пароль SMB. Для гостевого входа оставьте оба поля пустыми.",
                "Check the SMB account and password. For guest access leave both fields blank."
            ).into()));
        }
        Ok(Self {
            server,
            share,
            folder: if release.is_some() {
                Vec::new()
            } else {
                parts.collect()
            },
            domain,
            user,
            password,
            release,
            known_guest: if user.is_empty() && release.is_none() {
                let key = site.smb_share_root().unwrap_or_default().to_lowercase();
                GUESTS.lock().ok().and_then(|guests| {
                    guests
                        .iter()
                        .rev()
                        .find(|(share, _)| *share == key)
                        .map(|(_, id)| id.clone())
                })
            } else {
                None
            },
        })
    }
}

pub fn connect_smb(
    site: &Site,
    password: Option<String>,
) -> Result<(PathBuf, Option<SmbLease>), ConnectError> {
    let password = password.map(Zeroizing::new);
    if site.protocol != Protocol::Smb || site.port != 445 {
        return Err(failure(1));
    }
    let site = Site::smb(&site.host, &site.user).map_err(ConnectError::Failed)?;
    let request = Request::new(&site, password.as_ref().map(|s| s.as_str()), None)?;
    let mounted: Mounted = serde_json::from_slice(&run(&request)?).map_err(|_| failure(6))?;
    if linux_smb_root(&mounted.root) != Some(mounted.root.as_path()) {
        return Err(failure(6));
    }
    let mut folder = mounted.root;
    folder.extend(request.folder);
    let lease = mounted.created.map(|identity| {
        if site.user.is_empty()
            && let Ok(mut guests) = GUESTS.lock()
        {
            guests.push((
                site.smb_share_root().unwrap_or_default().to_lowercase(),
                identity.clone(),
            ));
        }
        SmbLease { site, identity }
    });
    Ok((folder, lease))
}

fn failure(code: i32) -> ConnectError {
    let message = match code {
        2 => tr!(
            "Для SMB нужен сеанс рабочего стола с python3-gi, gvfs-backends и gvfs-fuse.",
            "SMB needs a desktop session with python3-gi, gvfs-backends and gvfs-fuse."
        ),
        3 => return ConnectError::AuthFailed,
        4 => tr!(
            "Не удалось подтвердить учётную запись SMB. Проверьте подключение в файловом менеджере.",
            "Could not verify the SMB account. Check the connection in your desktop file manager."
        ),
        5 => tr!(
            "Не удалось открыть папку SMB. Проверьте путь и права доступа.",
            "Cannot open the SMB folder. Check the path and access permissions."
        ),
        6 => tr!(
            "Не удалось открыть папку через GVfs. Проверьте gvfs-fuse и войдите в систему заново.",
            "Cannot access the GVfs mount. Check gvfs-fuse and sign in to your desktop again."
        ),
        7 => tr!(
            "Сетевой ресурс SMB не ответил вовремя.",
            "The SMB share did not respond in time."
        ),
        8 => tr!(
            "Не удалось отключить SMB. Закройте открытые файлы и повторите попытку.",
            "Could not disconnect the SMB share. Close any open files and try again."
        ),
        _ => tr!(
            "Не удалось подключиться к SMB. Проверьте сервер и имя общей папки.",
            "Could not connect to SMB. Check the server and share name."
        ),
    };
    ConnectError::Failed(message.into())
}

fn run(request: &Request<'_>) -> Result<Vec<u8>, ConnectError> {
    // One Linux PIPE_BUF or less, including JSON escaping. Never put a secret
    // on a command line or in the environment, or echo helper diagnostics.
    let mut input = Zeroizing::new([0u8; LIMIT]);
    let mut remaining = &mut input[..];
    serde_json::to_writer(&mut remaining, request).map_err(|_| {
        ConnectError::Failed(
            tr!(
                "Слишком длинные параметры SMB.",
                "SMB connection details are too long."
            )
            .into(),
        )
    })?;
    let size = LIMIT - remaining.len();
    let mut child = Command::new("/usr/bin/python3")
        .args(["-I", "-B", "-c", HELPER])
        .env_remove("G_DBUS_DEBUG")
        .env_remove("G_MESSAGES_DEBUG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failure(2))?;
    let sent = child.stdin.take().unwrap().write_all(&input[..size]);
    drop(input);
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < Duration::from_secs(40) => {
                std::thread::sleep(Duration::from_millis(30));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failure(7));
            }
        }
    };
    if !status.success() || sent.is_err() {
        return Err(failure(status.code().unwrap_or(1)));
    }
    let mut output = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .take(LIMIT as u64)
        .read_to_end(&mut output)
        .map_err(|_| failure(6))?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_and_starting_folder_are_separate() {
        let site = Site::smb(
            "smb://nas/Team%20Files/news%20%23%201/100%25",
            r"DOMAIN\alice",
        )
        .unwrap();
        let request = Request::new(&site, Some("password"), None).unwrap();
        assert_eq!((request.server, request.share), ("nas", "Team Files"));
        assert_eq!(request.folder, ["news # 1", "100%"]);
        assert_eq!((request.domain, request.user), ("DOMAIN", "alice"));

        let site = Site::smb(r"\\files.example.org\C$\literal%2F", "alice@example.org").unwrap();
        let request = Request::new(&site, None, None).unwrap();
        assert_eq!((request.domain, request.user), ("", "alice@example.org"));
        assert_eq!(request.folder, ["literal%2F"]);
        let guest = Site::smb("//nas/Images", "").unwrap();
        let request = Request::new(&guest, None, None).unwrap();
        assert!(request.user.is_empty() && request.password.is_empty());
        assert!(Request::new(&guest, Some("not a guest"), None).is_err());
    }

    #[test]
    fn ambiguous_requests_fail_before_starting_a_helper() {
        for (address, user) in [
            (r"\\nas", "alice"),
            (r"\\nas\IPC$", ""),
            (r"\\nas#fragment\photos", "ann"),
            (r"\\nas%40other\photos", "ann"),
            (r"\\host..example\photos", "ann"),
            (r"\\nas\photos", r"domain\ user"),
            (r"\\nas\photos", r"one\two\user"),
            (r"\\nas\photos", r"\user"),
            (r"\\nas\photos", r"domain\"),
            (r"\\nas\photos", "anonymous;admin"),
        ] {
            if let Ok(site) = Site::smb(address, user) {
                assert!(Request::new(&site, None, None).is_err());
            }
        }
        for address in [
            r"\\nas\photos\..\outside",
            "smb://nas/photos/%2e%2e",
            "smb://nas/photos/%2Fabs",
        ] {
            assert!(Site::smb(address, "").is_err());
        }
        let site = Site::smb("//nas/share", "usr").unwrap();
        assert!(Request::new(&site, Some("malformed\0input"), None).is_err());
    }

    #[test]
    #[ignore = "set MONKEY_COMMANDER_SMB_TEST_PATH to an authorized Linux guest test share"]
    fn guest_mount_reuse_and_release() {
        let path = std::env::var("MONKEY_COMMANDER_SMB_TEST_PATH").unwrap();
        let site = Site::smb(&path, "").unwrap();
        let (opened, owner) = connect_smb(&site, None).unwrap();
        let reused = connect_smb(&site, None);
        if let Some(lease) = owner {
            lease.release().unwrap();
            lease.release().unwrap();
        }
        let (again, second) = reused.unwrap();
        assert_eq!(opened, again);
        assert!(linux_smb_root(&again).is_some());
        assert!(second.is_none());
    }
}
