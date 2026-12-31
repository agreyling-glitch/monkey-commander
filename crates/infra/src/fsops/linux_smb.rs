//! GVfs presents SMB as a local filesystem. Keep mount points out of recursive
//! operations and use the verified transfer worker for files inside a share.
use monkey_commander_domain::{OpSpec, paths::{linux_gvfs_dir, linux_smb_root}, tr};
use std::io;
use std::path::Path;

pub(crate) fn on_share(path: &Path) -> bool {
    linux_smb_root(path).is_some()
}

pub(crate) fn check_item(path: &Path) -> Result<(), String> {
    if linux_gvfs_dir(path) || linux_smb_root(path) == Some(path) {
        return Err(tr!(
            "Сначала откройте общую папку и выберите файлы внутри неё.",
            "Open a share and select the files inside it first."
        ).into());
    }
    Ok(())
}

pub(super) fn check_trash(path: &Path) -> io::Result<()> {
    if linux_gvfs_dir(path) || on_share(path) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, tr!(
            "Корзина недоступна для сетевых папок SMB.",
            "The desktop Trash is unavailable on SMB shares."
        )));
    }
    Ok(())
}

/// Lexical checks only. This also runs on the UI thread.
pub(super) fn validate(spec: &OpSpec) -> Result<(), String> {
    for path in spec.paths() {
        if linux_gvfs_dir(path) { check_item(path)?; }
        if !on_share(path) { continue; }
        if path.components().any(|part| part == std::path::Component::ParentDir) {
            return Err(tr!("Выберите папку без «..» в пути.", "Choose a folder without “..” in the path.").into());
        }
        match spec {
            // The share root itself is a valid destination folder only.
            OpSpec::Copy { sources, dest, .. } | OpSpec::Move { sources, dest, .. }
                if path == dest && !sources.iter().any(|s| s == path) => {}
            OpSpec::Unzip { dest, archive, .. } if path == dest && path != archive => {}
            OpSpec::ConvertImages { sources, dest: Some(dest), .. }
                if path == dest && !sources.iter().any(|s| s == path) => {}
            OpSpec::Recycle { .. } | OpSpec::Restore { .. } => {
                check_trash(path).map_err(|e| e.to_string())?;
            }
            _ => check_item(path)?,
        }
    }
    Ok(())
}

/// A stale session must never recreate a disconnected mount as a local folder.
/// Check on the worker, including when a queued transfer is retried or undone.
pub(crate) fn check_mount(path: &Path) -> io::Result<()> {
    if let Some(root) = linux_smb_root(path) {
        if path.components().any(|part| part == std::path::Component::ParentDir) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if !root.symlink_metadata()?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
    }
    Ok(())
}

/// A network filesystem may report a delayed write error only on close.
/// File's normal Drop discards it. Linux consumes the descriptor even on
/// failure, so never retry close against a possibly reused descriptor.
pub(crate) fn finish_write(file: std::fs::File) -> io::Result<()> {
    use std::os::fd::IntoRawFd;
    if let Err(e) = file.sync_all()
        && !matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP))
    {
        return Err(e);
    }
    let fd = file.into_raw_fd();
    // SAFETY: ownership was transferred from File and close is called once.
    if unsafe { libc::close(fd) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
