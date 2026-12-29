//! Publish only new local files, after reading the staged file back under the
//! same handle. Both the caller's preconditions and Safe Mode can change.
use super::editor::local_path;
use crate::{safe_write, safety};
use monkey_commander_domain::rename::validate_name;
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read, Seek, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) fn new_path(path: &Path) -> Result<(), String> {
    local_path(path)?;
    safety::check_file(path, false)?;
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("This name already exists. Choose a new name or folder.".into());
    }
    if !path.parent().is_some_and(Path::is_dir) {
        return Err("Choose an existing local PC folder.".into());
    }
    Ok(())
}
pub(super) fn filename(name: &str, ext: &str) -> Result<(), String> {
    if name.trim() != name
        || name.starts_with('.')
        || !name.to_ascii_lowercase().ends_with(ext)
        || name.len() <= ext.len()
        || name.contains(['/', '\\', ':'])
        || validate_name(name).is_some()
        || Path::new(name).file_name() != Some(name.as_ref())
    {
        return Err(format!("Enter a valid PC filename ending in {ext}."));
    }
    Ok(())
}

pub(super) fn poll(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err("Cancelled. No new file saved.".into())
    } else {
        Ok(())
    }
}

pub(super) fn publish(
    target: &Path,
    bytes: &[u8],
    stop: &AtomicBool,
    validate: impl FnOnce(&[u8]) -> Result<(), String>,
    recheck: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    new_path(target)?;
    poll(stop)?;
    let expected = Sha256::digest(bytes);
    safe_write::create_staged_checked(
        target,
        |file, _| {
            file.write_all(bytes)?;
            file.sync_all()?;
            file.rewind()?;
            let mut data = Vec::new();
            file.take(bytes.len() as u64 + 1).read_to_end(&mut data)?;
            validate(&data).map_err(io::Error::other)?;
            if Sha256::digest(&data) != expected {
                return Err(io::Error::other("SHA-256 readback mismatch."));
            }
            Ok(())
        },
        || {
            recheck()
                .and_then(|()| new_path(target))
                .and_then(|()| poll(stop))
                .map_err(io::Error::other)
        },
    )
    .map_err(|e| e.to_string())
}
