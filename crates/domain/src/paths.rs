//! Path rules shared by navigation and the UI.

use std::path::{Path, PathBuf};

/// A bare UNC server names the Windows share browser, not a filesystem directory.
pub fn is_smb_server(path: &Path) -> bool {
    cfg!(windows) && crate::remote::smb_server(path).is_some()
}

/// The directory containing all of this session's GVfs mounts.
#[cfg(target_os = "linux")]
pub fn linux_gvfs_dir(path: &Path) -> bool {
    if path.file_name().is_none_or(|name| name != "gvfs") {
        return false;
    }
    let Some(runtime) = path.parent().filter(|p| p.is_absolute()) else { return false };
    (runtime.parent() == Some(Path::new("/run/user"))
        && runtime.file_name().is_some_and(|uid| uid.as_encoded_bytes().iter().all(u8::is_ascii_digit)))
        || std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|dir| runtime == Path::new(&dir))
}

#[cfg(target_os = "linux")]
fn linux_smb_share(path: &Path) -> Option<&str> {
    let fields = path.file_name()?.to_str()?.strip_prefix("smb-share:")?;
    if !linux_gvfs_dir(path.parent()?) { return None; }
    let value = |key| fields.split(',').find_map(|field| {
        let (name, value) = field.split_once('=')?;
        (name == key && !value.is_empty()).then_some(value)
    });
    value("server")?;
    value("share")
}

/// Keep the exact FUSE path, including escaped fields and any login/domain.
/// This is lexical so disconnected shares can also be identified in sessions.
#[cfg(target_os = "linux")]
pub fn linux_smb_root(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| linux_smb_share(p).is_some())
}

#[cfg(windows)]
fn unc_share_root(path: &Path) -> Option<(&std::ffi::OsStr, &std::ffi::OsStr)> {
    use std::path::{Component, Prefix};
    if path.parent().is_some() { return None; }
    let Component::Prefix(prefix) = path.components().next()? else { return None };
    match prefix.kind() {
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share)
            if !server.is_empty() && !share.is_empty() => Some((server, share)),
        _ => None,
    }
}

/// The server above an exact UNC share root. Native Windows Path::parent stops at the share.
pub fn smb_share_server(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let (host, _) = unc_share_root(path)?;
        let mut server = std::ffi::OsString::from(r"\\");
        server.push(host);
        Some(PathBuf::from(server))
    }
    #[cfg(not(windows))]
    { let _ = path; None }
}

/// Short label for a root such as `C:\` → `C:`.
pub fn root_label(p: &Path) -> String {
    #[cfg(target_os = "linux")]
    if let Some(share) = linux_smb_share(p) {
        return percent_encoding::percent_decode_str(share).decode_utf8_lossy().into_owned();
    }
    #[cfg(windows)]
    if let Some((_, share)) = unc_share_root(p) {
        return share.to_string_lossy().into_owned();
    }
    if crate::remote::is_device(p) {
        if let Some((site, _)) = crate::remote::split(p) {
            return site.host;
        }
    }
    let s = p.display().to_string();
    let t = s.trim_end_matches(['\\', '/']);
    if t.is_empty() {
        s
    } else {
        t.to_string()
    }
}

pub fn is_tapecart(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tcrt"))
}

// Remote and nested volumes need a distinct view path: their backing files
// must remain readable through their original filesystem or archive.
pub fn tapecart_view(source: &Path) -> PathBuf {
    let mut view = std::ffi::OsString::from("tcrt:");
    view.push(source);
    PathBuf::from(view)
}

pub fn tapecart_parts(view: &Path) -> Option<(PathBuf, PathBuf)> {
    let raw = Path::new(view.to_str()?.strip_prefix("tcrt:")?);
    if is_tapecart(raw) { return Some((raw.to_owned(), PathBuf::new())); }
    let volume = raw.parent()?;
    is_tapecart(volume).then(|| (volume.to_owned(), PathBuf::from(raw.file_name().unwrap_or_default())))
}

/// Parent of a path; the parent of a drive root is "This PC" (empty path) on Windows.
pub fn parent_of(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    #[cfg(target_os = "linux")]
    if linux_smb_share(path).is_some() {
        return Some(PathBuf::new());
    }
    if let Some((volume, member)) = tapecart_parts(path) {
        return if member.as_os_str().is_empty() { parent_of(&volume) } else { Some(tapecart_view(&volume)) };
    }
    if is_smb_server(path) {
        return Some(PathBuf::new());
    }
    if let Some(server) = smb_share_server(path) {
        return Some(server);
    }
    if let Some(parent) = crate::remote::parent(path) {
        return Some(parent);
    }
    if crate::remote::is_remote(path) {
        // Above the server root is "This PC", like above a drive.
        return Some(PathBuf::new());
    }
    match path.parent() {
        Some(p) => Some(p.to_path_buf()),
        None if cfg!(windows) => Some(PathBuf::new()),
        None => None,
    }
}

#[cfg(all(target_os = "linux", test))]
mod linux_tests {
    use super::*;

    #[test]
    fn gvfs_share_is_a_root_and_preserves_escaped_fields() {
        let root = Path::new("/run/user/1000/gvfs/smb-share:share=Team%20files%2C%20A%3DB,domain=HOME,user=Joe%40work,server=nas4");
        let file = root.join("Music/Track 01.flac");
        assert_eq!(linux_smb_root(root), Some(root));
        assert_eq!(linux_smb_root(&file), Some(root));
        assert_eq!(root_label(root), "Team files, A=B");
        assert_eq!(parent_of(&root.join("Music")).as_deref(), Some(root));
        assert_eq!(parent_of(root), Some(PathBuf::new()));
        assert!(!is_smb_server(root));
        assert_eq!(smb_share_server(root), None);
        let basic = Path::new("/run/user/42/gvfs/smb-share:server=nas,share=docs");
        assert_eq!(linux_smb_root(basic), Some(basic));
    }

    #[test]
    fn only_gvfs_smb_share_mounts_are_recognized() {
        for path in [
            "/run/user/1000/gvfs/smb-server:server=nas",
            "/run/user/1000/gvfs/smb-share:server=nas,share=",
            "/run/user/1000/gvfs/smb-share:share=docs",
            "/run/user/1000/gvfs/folder/smb-share:server=nas,share=docs",
            "/run/user/1000/other/smb-share:server=nas,share=docs",
            "gvfs/smb-share:server=nas,share=docs",
            "/home/alice/gvfs/smb-share:server=nas,share=docs",
        ] {
            assert_eq!(linux_smb_root(Path::new(path)), None, "{path}");
        }
    }
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;

    #[test]
    fn unc_share_navigation_has_a_server_between_the_share_and_this_pc() {
        let host = Path::new(r"\\nas4");
        let share = Path::new(r"\\nas4\Team files");
        assert_eq!(parent_of(share), Some(host.to_owned()));
        assert_eq!(parent_of(host), Some(PathBuf::new()));
        assert_eq!(parent_of(&share.join("folder")).as_deref(), Some(share));
        assert_eq!(root_label(share), "Team files");
        assert_eq!(smb_share_server(Path::new(r"\\?\UNC\nas4\Team files")), Some(host.to_owned()));
        assert!(smb_share_server(&share.join("folder")).is_none());
        assert!(smb_share_server(Path::new(r"C:\")).is_none());
    }
}
