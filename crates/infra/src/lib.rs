//! Infrastructure layer of Monkey Commander: adapters that implement the core ports on top of
//! `std::fs`, `notify` and the Windows shell, plus OS services the UI uses directly
//! (clipboard, drag and drop, icons) and engines with their own I/O (ZIP, search).

pub mod archive;
pub mod assembly64;
pub mod game_metadata;
pub mod clipboard;
#[cfg(windows)]
pub mod codec_preview;
pub mod d64;
mod disk_import;
pub mod drives;
pub mod duplicates;
pub mod creds;
pub mod fsops;
pub mod safety;
pub mod ftp;
pub mod heif;
pub mod hvsc;
pub mod iconsrc;
pub mod net;
pub mod pick;
pub mod imgconv;
pub mod lynx;
pub mod mtp;
pub mod rename;
mod safe_write;
pub mod search;
pub mod sftp;
#[cfg(test)]
mod sftp_test_server;
#[cfg(test)]
mod ftp_test_server;
pub mod shell_dnd;
pub mod shell_menu;
pub mod shell_new;
pub mod shell_props;
mod smb;
pub mod ssh_term;
pub mod stdfs;
pub mod tapecart;
pub mod ultimate;
pub mod watcher;
pub mod xfer;
pub mod zip;

use monkey_commander_core::ports::Services;
use monkey_commander_core::Waker;
use std::sync::Arc;

/// Publish complete settings and backup files while retaining existing file permissions.
pub fn write_settings_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    safe_write::write_staged(path, true, |file, _| {
        file.write_all(bytes)?;
        file.sync_all()
    })
}

/// Publish a new file only after its contents are complete.
pub fn write_new_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    safety::check_file(path, false).map_err(std::io::Error::other)?;
    use std::io::Write;
    safe_write::create_staged(path, |file, _| file.write_all(bytes))
}

/// The production adapters, ready to hand to tabs.
pub fn services(waker: Waker) -> Services {
    Services {
        fs: Arc::new(stdfs::StdFs),
        watcher: Some(Arc::new(watcher::NotifyWatcher)),
        waker,
    }
}
