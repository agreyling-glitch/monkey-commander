//! SMB connections use Windows networking or the Linux desktop's GVfs mounts.
//! Below a share root the ordinary filesystem adapter handles file I/O.

use crate::net::ConnectError;
use monkey_commander_domain::{entry::Entry, remote::Site, tr};
use std::io;
use std::path::Path;
#[cfg(not(target_os = "linux"))]
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{SmbLease, connect_smb};

/// Only release temporary connections we established. Existing mappings and
/// implicit Windows sign-ins remain under the control of the logon session.
#[cfg(not(target_os = "linux"))]
pub struct SmbLease(Vec<u16>);

#[cfg(not(target_os = "linux"))]
impl SmbLease {
    pub fn release(&self) -> io::Result<()> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{ERROR_NOT_CONNECTED, NO_ERROR};
            use windows_sys::Win32::NetworkManagement::WNet::WNetCancelConnection2W;
            // No profile changes and never force a share with open files closed.
            let code = unsafe { WNetCancelConnection2W(self.0.as_ptr(), 0, 0) };
            if !matches!(code, NO_ERROR | ERROR_NOT_CONNECTED) {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
pub fn connect_smb(site: &Site, password: Option<String>) -> Result<(PathBuf, Option<SmbLease>), ConnectError> {
    use windows_sys::Win32::NetworkManagement::WNet::{RESOURCETYPE_ANY, RESOURCETYPE_DISK};
    use zeroize::Zeroizing;

    let password = password.map(Zeroizing::new);
    if password.as_ref().is_some_and(|s| s.contains('\0')) {
        return Err(ConnectError::Failed(
            tr!(
                "Пароль содержит недопустимый символ",
                "The password contains an invalid character"
            )
            .into(),
        ));
    }
    let site = Site::smb(&site.host, &site.user).map_err(ConnectError::Failed)?;
    let folder = PathBuf::from(&site.host);
    let secret = password.as_ref().map(|s| s.as_str());
    let failure = |e: io::Error| ConnectError::Failed(format!("{}: {e}", folder.display()));
    let mut lease = None;
    if let Some(root) = site.smb_share_root() {
        lease = authenticate(&root, RESOURCETYPE_DISK, &site.user, secret)?;
        std::fs::read_dir(&folder).map_err(failure)?;
    } else {
        // The share enumeration RPC uses IPC$. Only establish an explicit session
        // when the caller supplied credentials; otherwise Windows selects the logon.
        if !site.user.is_empty() || secret.is_some() {
            lease = authenticate(
                &format!(r"{}\IPC$", site.host),
                RESOURCETYPE_ANY,
                &site.user,
                secret,
            )?;
        }
        list_shares(&folder, &AtomicBool::new(false)).map_err(failure)?;
    }
    Ok((folder, lease))
}

#[cfg(windows)]
fn authenticate(
    resource: &str,
    kind: u32,
    account: &str,
    password: Option<&str>,
) -> Result<Option<SmbLease>, ConnectError> {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::NO_ERROR;
    use windows_sys::Win32::NetworkManagement::WNet::{
        CONNECT_TEMPORARY, NETRESOURCEW, WNetAddConnection2W,
    };
    use zeroize::Zeroizing;

    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let mut remote = wide(resource);
    let mut account_buf = [0u16; 512];
    let mut len = account_buf.len() as u32;
    let existing = unsafe {
        windows_sys::Win32::NetworkManagement::WNet::WNetGetUserW(
            remote.as_ptr(), account_buf.as_mut_ptr(), &mut len,
        )
    };
    let user = (!account.is_empty()).then(|| wide(account));
    let secret = password.map(|s| Zeroizing::new(wide(s)));
    let mut provider = smb_provider()?;
    let resource = NETRESOURCEW {
        dwType: kind,
        lpRemoteName: remote.as_mut_ptr(),
        lpProvider: provider.as_mut_ptr(),
        ..Default::default()
    };
    // Null credentials select the current Windows logon. Only accept a successful
    // provider authentication, even if Explorer can already read the same path.
    let status = unsafe {
        WNetAddConnection2W(
            &resource,
            secret.as_ref().map_or(null(), |s| s.as_ptr()),
            user.as_ref().map_or(null(), |s| s.as_ptr()),
            CONNECT_TEMPORARY,
        )
    };
    if status != NO_ERROR {
        return Err(connection_error(status));
    }
    Ok((existing == windows_sys::Win32::Foundation::ERROR_NOT_CONNECTED)
        .then_some(SmbLease(remote)))
}

#[cfg(windows)]
fn share_entry(server: &Path, name: &str, share_type: u32) -> Option<Entry> {
    use windows_sys::Win32::Storage::FileSystem::{STYPE_DISKTREE, STYPE_MASK, STYPE_SPECIAL};
    if share_type & STYPE_MASK != STYPE_DISKTREE
        || monkey_commander_domain::rename::validate_name(name).is_some()
    {
        return None;
    }
    let mut entry = Entry::drive(name.to_owned(), server.join(name), 0);
    entry.type_name = tr!("Сетевая папка", "Network Share").into();
    entry.hidden = share_type & STYPE_SPECIAL != 0 || name.ends_with('$');
    Some(entry)
}

#[cfg(windows)]
pub(crate) fn list_shares(server: &Path, cancel: &AtomicBool) -> io::Result<Vec<Entry>> {
    use std::ptr::null_mut;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, NO_ERROR};
    use windows_sys::Win32::Globalization::lstrlenW;
    use windows_sys::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
    use windows_sys::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1};

    struct Page(*mut u8);
    impl Drop for Page {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { NetApiBufferFree(self.0.cast()) };
            }
        }
    }

    let host =
        monkey_commander_domain::remote::smb_server(server).ok_or(io::ErrorKind::InvalidInput)?;
    let server = PathBuf::from(format!(r"\\{host}"));
    let wide: Vec<u16> = host.encode_utf16().chain(Some(0)).collect();
    let mut entries = Vec::new();
    let mut resume = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut page = Page(null_mut());
        let (mut count, mut total) = (0, 0);
        let before = resume;
        // Level 1 returns names and types without requesting share security descriptors.
        let status = unsafe {
            NetShareEnum(
                wide.as_ptr(),
                1,
                &mut page.0,
                64 * 1024,
                &mut count,
                &mut total,
                &mut resume,
            )
        };
        if !matches!(status, NO_ERROR | ERROR_MORE_DATA) {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        if count != 0 {
            if page.0.is_null() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // The NetAPI buffer owns the count level-1 records and their terminated names.
            let records = unsafe {
                std::slice::from_raw_parts(page.0.cast::<SHARE_INFO_1>(), count as usize)
            };
            for record in records {
                if record.shi1_netname.is_null() {
                    continue;
                }
                let name = unsafe {
                    std::slice::from_raw_parts(
                        record.shi1_netname,
                        lstrlenW(record.shi1_netname) as usize,
                    )
                };
                if let Ok(name) = String::from_utf16(name)
                    && let Some(entry) = share_entry(&server, &name, record.shi1_type)
                {
                    entries.push(entry);
                }
            }
        }
        if status == NO_ERROR {
            return Ok(entries);
        }
        if resume == before {
            return Err(io::Error::other(tr!(
                "Сервер не вернул следующую страницу",
                "Server did not advance the share listing"
            )));
        }
    }
}

#[cfg(windows)]
fn smb_provider() -> Result<Vec<u16>, ConnectError> {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::WNet::WNetGetProviderNameW;
    const WNNC_NET_SMB: u32 = 0x0002_0000; // Windows SDK wnnc.h
    let mut name = vec![0u16; 256];
    let mut len = name.len() as u32;
    loop {
        let code = unsafe { WNetGetProviderNameW(WNNC_NET_SMB, name.as_mut_ptr(), &mut len) };
        match code {
            NO_ERROR => return Ok(name),
            ERROR_MORE_DATA if len as usize > name.len() => name.resize(len as usize, 0),
            _ => return Err(connection_error(code)),
        }
    }
}

#[cfg(windows)]
fn connection_error(code: u32) -> ConnectError {
    use windows_sys::Win32::Foundation::{
        ERROR_BAD_USERNAME, ERROR_INVALID_PASSWORD, ERROR_LOGON_FAILURE,
        ERROR_SESSION_CREDENTIAL_CONFLICT,
    };
    match code {
        ERROR_SESSION_CREDENTIAL_CONFLICT => ConnectError::Failed(tr!(
            "Windows уже подключена к этому серверу под другой учётной записью. Выберите ту же учётную запись или отключите существующее подключение в Windows.",
            "Windows is already connected to this server with a different account. Use that account or disconnect the existing connection in Windows."
        ).into()),
        ERROR_BAD_USERNAME | ERROR_INVALID_PASSWORD | ERROR_LOGON_FAILURE => ConnectError::AuthFailed,
        _ => ConnectError::Failed(std::io::Error::from_raw_os_error(code as i32).to_string()),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn connect_smb(_site: &Site, _password: Option<String>) -> Result<(PathBuf, Option<SmbLease>), ConnectError> {
    Err(ConnectError::Failed(
        tr!(
            "Подключения SMB недоступны на этой платформе",
            "SMB sign-in is unavailable on this platform"
        )
        .into(),
    ))
}

#[cfg(not(windows))]
pub(crate) fn list_shares(_server: &Path, _cancel: &AtomicBool) -> io::Result<Vec<Entry>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    use crate::net::{self, Login};

    #[test]
    fn listed_disk_shares_are_navigable_roots_and_respect_hidden_status() {
        use windows_sys::Win32::Storage::FileSystem::{
            STYPE_DISKTREE, STYPE_IPC, STYPE_PRINTQ, STYPE_SPECIAL, STYPE_TEMPORARY,
        };
        let server = Path::new(r"\\nas");
        let photos = share_entry(server, "Фото и видео", STYPE_DISKTREE | STYPE_TEMPORARY).unwrap();
        assert_eq!(photos.name, "Фото и видео");
        assert_eq!(photos.path, Path::new(r"\\nas\Фото и видео"));
        assert!(photos.is_drive && photos.is_dir && !photos.hidden);
        assert!(share_entry(server, "Team$", STYPE_DISKTREE).unwrap().hidden);
        assert!(
            share_entry(server, "C$", STYPE_DISKTREE | STYPE_SPECIAL)
                .unwrap()
                .hidden
        );
        assert!(share_entry(server, "IPC$", STYPE_IPC | STYPE_SPECIAL).is_none());
        assert!(share_entry(server, "Printer", STYPE_PRINTQ).is_none());
        assert!(share_entry(server, r"..\another", STYPE_DISKTREE).is_none());
    }

    #[test]
    #[ignore = "set MONKEY_COMMANDER_SMB_TEST_PATH to a workspace checkout on an accessible share"]
    fn opens_server_and_finds_workspace_share() {
        use monkey_commander_core::{Waker, panel::Panel};
        let unc =
            std::env::var("MONKEY_COMMANDER_SMB_TEST_PATH").expect("a workspace on an SMB share");
        let workspace = Site::smb(&unc, "").unwrap();
        let root = workspace.smb_share_root().unwrap();
        let (server, _) = root.rsplit_once('\\').unwrap();
        let site = Site::smb(server, "").unwrap();
        let server_path = net::connect(&site, Login::default(), None).unwrap();
        assert_eq!(server_path, Path::new(server));

        // Include hidden rows so the test also works with a workspace under D$.
        let mut panel = Panel::new(server_path.clone(), true, crate::services(Waker::noop()));
        panel.wait_loaded();
        assert!(panel.error.is_none(), "{:?}", panel.error);
        let share = panel
            .all
            .iter()
            .find(|e| e.path == Path::new(&root))
            .expect("share in server listing");
        assert!(share.is_drive && share.is_dir);
        let folder = share.path.clone();
        panel.navigate(folder.clone()).unwrap();
        panel.wait_loaded();
        assert!(panel.error.is_none(), "{:?}", panel.error);
        assert_eq!(panel.path, folder);
        let suffix = Path::new(&workspace.host).strip_prefix(&root).unwrap();
        assert!(
            std::fs::read_to_string(folder.join(suffix).join("Cargo.toml"))
                .unwrap()
                .contains("[workspace]")
        );

        panel.go_up().unwrap();
        panel.wait_loaded();
        assert_eq!(panel.path, server_path);
        assert!(panel.all.iter().any(|e| e.path == folder));
    }

    #[test]
    fn smb_reports_account_conflicts_separately_from_invalid_credentials() {
        use windows_sys::Win32::Foundation::{
            ERROR_LOGON_FAILURE, ERROR_SESSION_CREDENTIAL_CONFLICT,
        };
        assert!(matches!(
            connection_error(ERROR_SESSION_CREDENTIAL_CONFLICT),
            ConnectError::Failed(_)
        ));
        assert_eq!(
            connection_error(ERROR_LOGON_FAILURE),
            ConnectError::AuthFailed
        );
    }

    #[test]
    #[ignore = "set MONKEY_COMMANDER_SMB_TEST_PATH to a workspace checkout on an accessible share"]
    fn connects_to_workspace_share() {
        let unc = std::env::var("MONKEY_COMMANDER_SMB_TEST_PATH")
            .expect("a share path containing the workspace");
        let site = Site::smb(&unc, "").unwrap();
        let path = net::connect(&site, Login::default(), None).unwrap();
        assert_eq!(path, PathBuf::from(&site.host));
        assert!(
            std::fs::read_dir(&path)
                .unwrap()
                .any(|e| e.unwrap().file_name() == "Cargo.toml")
        );
        assert!(
            std::fs::read_to_string(path.join("Cargo.toml"))
                .unwrap()
                .contains("[workspace]")
        );
    }
}
