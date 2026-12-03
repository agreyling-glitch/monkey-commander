use super::{Drive, DriveList, DriveStatus, MediaAction, MediaSource, MountMode, UltimateClient};
use std::path::Path;

/// Device disk sets accept existing, literal paths from the Ultimate FTP pane.
pub fn is_disk_set_image(path: &str) -> bool {
    path.strip_prefix('/').is_some_and(|rest| {
        rest.split('/').all(|part| {
            crate::net::check_entry_name(part).is_ok()
                && !part.contains(['*', '?'])
                && !part.ends_with(['.', ' '])
        })
    }) && matches!(
        MediaAction::for_path(Path::new(path)),
        Some(MediaAction::Mount { .. })
    )
}

impl DriveStatus {
    /// Compare the complete device path. Two disks in different directories
    /// may share a name; a bare filename from firmware cannot identify one.
    pub fn matches_image(&self, device_path: &str) -> bool {
        if !self.enabled || !is_disk_set_image(device_path) {
            return false;
        }
        let (parent, name) = device_path.rsplit_once('/').expect("absolute image");
        let directory = self.image_path.trim_end_matches('/');
        if self.image_file.starts_with('/') {
            return self.image_file.eq_ignore_ascii_case(device_path)
                && (directory.is_empty()
                    || directory.eq_ignore_ascii_case(parent)
                    || directory.eq_ignore_ascii_case(device_path));
        }
        self.image_path.starts_with('/')
            && directory.eq_ignore_ascii_case(parent)
            && self.image_file.eq_ignore_ascii_case(name)
    }
}

impl UltimateClient {
    /// Unlike the display-only drive listing, swapping requires explicit
    /// image fields so a missing field cannot look like an empty drive.
    fn disk_set_drive(&self, drive: Drive) -> Result<DriveStatus, String> {
        let report: DriveList = self.get("drives")?;
        let mut selected = report.drives.into_iter().filter_map(|slot| match drive {
            Drive::A => slot.a,
            Drive::B => slot.b,
        });
        let data = selected
            .next()
            .ok_or("The Ultimate did not report the selected drive.")?;
        if selected.next().is_some() || data.image_file.is_none() || data.image_path.is_none() {
            return Err(
                "The Ultimate did not uniquely identify the disk in the selected drive.".into(),
            );
        }
        if !data.enabled {
            return Err("The selected Ultimate drive is disabled.".into());
        }
        Ok(data.into_status(drive))
    }

    /// Start a set in an empty drive or replace a previously confirmed disk.
    /// The mount command itself changes disks and keeps the C64 running.
    pub fn mount_disk_in_set(
        &self,
        drive: Drive,
        expected: Option<&str>,
        image: &str,
    ) -> Result<(), String> {
        if !is_disk_set_image(image) {
            return Err("Select a disk image by its absolute path on the Ultimate.".into());
        }
        let _guard = self.lock_mount_changes()?;
        let current = self.disk_set_drive(drive)?;
        let ready = match expected {
            Some(path) => current.matches_image(path),
            None => current.image_file.is_empty() && current.image_path.is_empty(),
        };
        if !ready {
            return Err(
                "The disk in the selected drive has changed. Refresh its status before continuing."
                    .into(),
            );
        }
        self.perform_media(
            MediaAction::Mount {
                drive,
                mode: MountMode::ReadOnly,
            },
            &MediaSource::Device(image.to_owned()),
        )?;
        if !self.disk_set_drive(drive)?.matches_image(image) {
            return Err("The Ultimate accepted the mount but did not confirm the requested disk in the selected drive.".into());
        }
        Ok(())
    }
}
