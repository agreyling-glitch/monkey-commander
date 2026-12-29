use super::{
    Drive, DriveStatus, MediaAction, MediaSource, MountMode, UltimateClient, is_disk_set_image,
};
use crate::{ftp::Remote, safety::Identity};
use monkey_commander_domain::remote::{Site, is_remote};
use std::io::Read;
use std::path::Path;

/// Starting or swapping a set only mounts a disk. Joining is observation only.
/// A run always identifies a specific directory slot in the reviewed image.
#[derive(Clone, Copy)]
pub enum LibraryDiskAction<'a> {
    Mount,
    Join,
    Run { slot: usize, preview: &'a [u8] },
}

const CHANGED: &str = "The disk image changed. Refresh the program list before running.";
const MAX_IMAGE: usize = 16 * 1024 * 1024;

fn read_image(reader: impl Read, size: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_IMAGE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE || (size != 0 && bytes.len() as u64 != size) {
        return Err("Empty, incomplete or oversized disk image.".into());
    }
    Ok(bytes)
}

impl UltimateClient {
    /// Strict drive lookup for the library preview. An absent image field is
    /// not evidence of an empty drive. Observe upload aliases just as drives() does.
    pub fn library_drive(&self, drive: Drive) -> Result<DriveStatus, String> {
        let _guard = self.lock_mount_changes()?;
        self.library_drive_locked(drive)
    }

    fn library_drive_locked(&self, drive: Drive) -> Result<DriveStatus, String> {
        let current = self.disk_set_drive(drive)?;
        let mut history = self.mount_history.lock().unwrap();
        let last = &mut history[drive as usize];
        if let Some(record) = last
            && !record.observe(&current)
        {
            *last = None;
        }
        Ok(current)
    }

    /// No network access. The worker repeats this check against a fresh status.
    pub fn library_disk_ready(&self, expected: &DriveStatus) -> Result<(), String> {
        if !expected.enabled {
            return Err("The selected Ultimate drive is disabled.".into());
        }
        if (!expected.image_file.is_empty() || !expected.image_path.is_empty())
            && self.last_mount_mode(expected) != Some(MountMode::ReadOnly)
        {
            return Err("Save any changes and eject the current disk first. Its mount mode is writable, temporary or unknown.".into());
        }
        Ok(())
    }

    pub fn check_library_session(&self, session: &Remote) -> Result<(), String> {
        if !session
            .current_ultimate()
            .is_some_and(|c| std::ptr::eq(c.as_ref(), self))
        {
            return Err("The Ultimate connection changed. Reopen the disk selection.".into());
        }
        let details = self.protection_details();
        let route = if details.wifi {
            details.wireless
        } else {
            details.ethernet
        };
        if !matches!(details.state, Identity::Verified | Identity::AddressOnly)
            || details.id.is_none()
            || !route.is_some_and(|r| r.online && r.host.eq_ignore_ascii_case(&session.site.host))
            || (session.path != "/" && details.state != Identity::Verified)
        {
            return Err("Check the Ultimate identity in Safe Mode before continuing.".into());
        }
        Ok(())
    }

    /// Call on a worker. Keep the device path for later side changes. Local
    /// disks are frozen before mounting so the upload matches the selected PRG.
    pub fn library_disk(
        &self,
        site: &Site,
        expected: &DriveStatus,
        source: &MediaSource,
        action: LibraryDiskAction<'_>,
    ) -> Result<(), String> {
        self.library_disk_ready(expected)?;
        let (path, remote) = match source {
            MediaSource::Device(image) if is_disk_set_image(image) => {
                (Path::new(image), image.as_str())
            }
            MediaSource::Local(path) if !is_remote(path) => (path.as_path(), "/"),
            MediaSource::Memory { path, .. } => (path.as_path(), "/"),
            _ => return Err("Select a disk image on this Ultimate or a local disk image.".into()),
        };
        if !matches!(MediaAction::for_path(path), Some(MediaAction::Mount { .. })) {
            return Err("Select a supported disk image.".into());
        }
        if matches!(action, LibraryDiskAction::Join) && !expected.matches_image(remote) {
            return Err("Join requires the exact read-only device path in this drive.".into());
        }
        let session = Remote::open(site.clone(), remote.to_owned()).map_err(|e| e.to_string())?;
        self.check_library_session(&session)?;
        let program = match action {
            LibraryDiskAction::Run { slot, preview } => {
                Some(Self::disk_start_program(path, preview, Some(slot))?)
            }
            _ => None,
        };
        let upload = match source {
            MediaSource::Local(path) => {
                let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
                let size = file.metadata().map_err(|e| e.to_string())?.len();
                Some(read_image(file, size)?.into())
            }
            MediaSource::Memory { bytes, .. } => {
                if bytes.is_empty() || bytes.len() > MAX_IMAGE {
                    return Err("Empty or oversized disk image.".into());
                }
                Some(bytes.clone())
            }
            _ => None,
        };
        // Serialize the final on-device comparison with FTP publication and
        // hold the guard through confirmation and the optional PRG upload.
        let _guard = self.lock_mount_changes()?;
        self.check_library_session(&session)?;
        if let Some(bytes) = &upload {
            if let LibraryDiskAction::Run { preview, .. } = action
                && bytes.as_ref() != preview
            {
                return Err(CHANGED.into());
            }
        } else {
            let entry = session
                .entry()
                .map_err(|e| e.to_string())?
                .filter(|s| !s.is_dir && !s.is_link)
                .ok_or("The selected image is no longer a file on this Ultimate.")?;
            if let LibraryDiskAction::Run { preview, .. } = action {
                let reader = session.reader().map_err(|e| e.to_string())?;
                if read_image(reader, entry.len)? != preview {
                    return Err(CHANGED.into());
                }
            }
        }
        self.check_reconnect(false)?;
        let drive = expected.drive;
        let current = self.library_drive_locked(drive)?;
        self.check_library_session(&session)?;
        if current != *expected {
            return Err("The drive or mounted disk changed. Refresh the disk selection.".into());
        }
        self.library_disk_ready(&current)?;
        if matches!(action, LibraryDiskAction::Join) {
            return Ok(());
        }
        let mode = MountMode::ReadOnly;
        if let Some(bytes) = upload {
            self.perform_with_policy(
                MediaAction::Mount { drive, mode },
                &MediaSource::Memory {
                    path: path.to_owned(),
                    bytes,
                },
                None,
                false,
            )?;
            if self.last_mount_mode(&self.library_drive_locked(drive)?) != Some(mode) {
                return Err(
                    "The Ultimate did not confirm the uploaded disk in the selected drive.".into(),
                );
            }
            self.remember_disk(drive, source);
        } else {
            self.mount_device_locked(drive, remote, mode)?;
        }
        if let Some((name, bytes)) = program {
            self.check_library_session(&session)?;
            self.run_disk_program(name, bytes)?;
        }
        Ok(())
    }
}
