//! Path rules shared by navigation and the UI.

use std::path::{Path, PathBuf};

/// A bare UNC server names the Windows share browser, not a filesystem directory.
pub fn is_smb_server(path: &Path) -> bool {
    cfg!(windows) && crate::remote::smb_server(path).is_some()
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
