use super::{
    Drive, DriveControl, DriveList, DriveStatus, MediaAction, MediaSource, MountMode,
    UltimateClient,
};
use std::path::Path;

mod library;
pub use library::LibraryDiskAction;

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
    // A local upload may only report its basename. This is for display only,
    // never sufficient evidence for a device file operation.
    pub(super) fn matches_mount_record(&self, name: &str) -> bool {
        self.matches_image(name)
            || (self.enabled
                && self.image_path.is_empty()
                && !name.contains('/')
                && self.image_file.eq_ignore_ascii_case(name))
    }

    pub fn device_image(&self) -> Option<String> {
        let path = if self.image_file.starts_with('/') {
            self.image_file.clone()
        } else {
            format!(
                "{}/{}",
                self.image_path.trim_end_matches('/'),
                self.image_file
            )
        };
        self.matches_image(&path).then_some(path)
    }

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

    pub fn control_drive(&self, drive: Drive, action: DriveControl) -> Result<(), String> {
        if let DriveControl::Power(enabled) = action {
            return self.set_drive_enabled(drive, enabled);
        }
        let _guard = self.lock_mount_changes()?;
        let current = self.disk_set_drive(drive)?;
        let id = drive.id();
        if let DriveControl::Model(model) = action {
            if !current.image_file.is_empty() || !current.image_path.is_empty() {
                return Err("Eject the mounted disk before changing drive type.".into());
            }
            let name = model.name();
            if current.model.as_deref() == Some(name) {
                return Ok(());
            }
            self.put_machine_or_drive_command(&format!("drives/{id}:set_mode?mode={name}"), false)?;
            if self.disk_set_drive(drive)?.model.as_deref() != Some(name) {
                return Err("The Ultimate did not confirm the new drive type.".into());
            }
        } else {
            self.put_machine_or_drive_command(&format!("drives/{id}:reset"), false)?;
        }
        Ok(())
    }

    pub fn set_drive_enabled(&self, drive: Drive, enabled: bool) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        let lookup = || {
            let mut drives = self.drives()?.into_iter().filter(|d| d.drive == drive);
            let d = drives.next().ok_or("Drive not reported.")?;
            if drives.next().is_some() {
                return Err("Ambiguous drive status.".to_string());
            }
            Ok(d)
        };
        let before = lookup()?;
        if before.enabled == enabled {
            return Ok(());
        }
        if !enabled && (!before.image_file.is_empty() || !before.image_path.is_empty()) {
            return Err("Eject the mounted disk before disabling this drive.".into());
        }
        let operation = if enabled { "on" } else { "off" };
        self.put_machine_or_drive_command(&format!("drives/{}:{operation}", drive.id()), false)?;
        if lookup()?.enabled != enabled {
            return Err("The Ultimate did not confirm the drive power change.".into());
        }
        Ok(())
    }

    /// Create a new verified device copy, then mount it only if the drive has not changed.
    pub fn copy_and_mount(
        &self,
        site: &monkey_commander_domain::remote::Site,
        source: &Path,
        destination: &str,
        expected: &DriveStatus,
    ) -> Result<(), String> {
        use std::io::Read;
        self.check_storage(true, true)?;
        let connected =
            || crate::ftp::ultimate_client(site).is_some_and(|c| std::ptr::eq(c.as_ref(), self));
        if !connected() {
            return Err("Reconnect to the Ultimate before uploading.".into());
        }
        let (folder, name) = destination
            .rsplit_once('/')
            .ok_or("Choose an Ultimate folder.")?;
        if !is_disk_set_image(destination)
            || folder.is_empty()
            || !source
                .extension()
                .zip(Path::new(name).extension())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            || folder
                .split('/')
                .nth(1)
                .is_some_and(|volume| volume.eq_ignore_ascii_case("Temp"))
        {
            return Err(
                "Choose permanent Ultimate storage and keep the original disk image extension."
                    .into(),
            );
        }
        let volume = folder.split('/').nth(1).unwrap();
        let root = crate::ftp::Remote::open(site.clone(), format!("/{volume}"))
            .map_err(|e| e.to_string())?;
        if !root
            .entry()
            .map_err(|e| e.to_string())?
            .is_some_and(|s| s.is_dir && !s.is_link)
        {
            return Err(
                "Storage volume unavailable. Browse to an existing Ultimate volume.".into(),
            );
        }
        let file = std::fs::File::open(source).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        const MAX: u64 = 16 * 1024 * 1024;
        file.take(MAX + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.is_empty() || bytes.len() as u64 > MAX {
            return Err("Invalid disk image size.".into());
        }
        if self.disk_set_drive(expected.drive)? != *expected {
            return Err("Drive changed. Refresh before copying.".into());
        }
        crate::xfer::mkdir_all(&site.path(folder)).map_err(|e| e.to_string())?;
        crate::disk_import::create_blank_on_ultimate(
            site.clone(),
            folder.to_owned(),
            name,
            &bytes,
        )?;
        let mount = || -> Result<(), String> {
            let _guard = self.lock_mount_changes()?;
            if !connected() || self.disk_set_drive(expected.drive)? != *expected {
                return Err("The connection or mounted disk changed.".into());
            }
            self.perform_with_policy(
                MediaAction::Mount {
                    drive: expected.drive,
                    mode: MountMode::ReadWrite,
                },
                &MediaSource::Device(destination.to_owned()), None, true,
            )?;
            if !self
                .disk_set_drive(expected.drive)?
                .matches_image(destination)
            {
                return Err("The Ultimate did not confirm the requested image.".into());
            }
            self.remember_disk(expected.drive, &MediaSource::Device(destination.to_owned()));
            Ok(())
        };
        mount().map_err(|e| format!("Copied to {destination}. Mount not confirmed: {e}"))
    }

    /// Start a set in an empty drive or replace a previously confirmed disk.
    /// The mount command itself changes disks and keeps the C64 running.
    pub fn mount_disk_in_set(
        &self,
        drive: Drive,
        expected: Option<&str>,
        image: &str,
    ) -> Result<(), String> {
        self.checked_mount(drive, expected, image, MountMode::ReadOnly)
    }

    /// Recent mounts never inherit writable mode. Check the current disk while
    /// holding the same lock used by eject, disk-set swaps and FTP publication.
    pub fn mount_recent(&self, drive: Drive, item: &crate::safety::Recent) -> Result<(), String> {
        self.check_reconnect(false)?;
        let _guard = self.lock_mount_changes()?;
        if !self.recent(drive).contains(item) {
            return Err("This recent disk is no longer listed for this drive.".into());
        }
        let source = item.source()?;
        let current = self.disk_set_drive(drive)?;
        if (!current.image_file.is_empty() || !current.image_path.is_empty())
            && self.last_mount_mode(&current) != Some(MountMode::ReadOnly) {
            return Err("Save any changes and eject the current disk before mounting a recent disk.".into());
        }
        self.perform_media(MediaAction::Mount { drive, mode: MountMode::ReadOnly }, &source)
    }

    pub fn remount_image(&self, drive: Drive, image: &str, mode: MountMode) -> Result<(), String> {
        self.checked_mount(drive, Some(image), image, mode)
    }

    fn checked_mount(
        &self,
        drive: Drive,
        expected: Option<&str>,
        image: &str,
        mode: MountMode,
    ) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        self.checked_mount_locked(drive, expected, image, mode)
    }

    // Keep the real device path mounted for later swaps. Uploading the entire
    // image as a temporary disk would lose the identity checked by checked_mount.
    pub fn mount_and_run_set_disk(
        &self,
        site: &monkey_commander_domain::remote::Site,
        drive: Drive,
        expected: Option<&str>,
        image: &str,
    ) -> Result<String, String> {
        self.mount_and_run_set_program(site, drive, expected, image, None)
    }

    /// A reviewed program is pinned to its directory slot and exact disk bytes.
    /// Callers without a review retain the original first-program behavior.
    pub fn mount_and_run_set_program(
        &self,
        site: &monkey_commander_domain::remote::Site,
        drive: Drive,
        expected: Option<&str>,
        image: &str,
        reviewed: Option<(usize, &[u8])>,
    ) -> Result<String, String> {
        if !is_disk_set_image(image) {
            return Err("Choose an image on this Ultimate.".into());
        }
        let path = site.path(image);
        let format = crate::d64::DiskFormat::for_path(&path)
            .ok_or("Mount & Run requires D64, D71 or D81.")?;
        let (bytes, size) =
            crate::xfer::read_limited(&path, format.max_bytes() + 1).map_err(|e| e.to_string())?;
        if bytes.len() > format.max_bytes() || (size != 0 && size != bytes.len() as u64) {
            return Err("Incomplete or oversized disk image.".into());
        }
        if reviewed.is_some_and(|(_, original)| original != bytes.as_slice()) {
            return Err("The disk changed. Refresh and review the program again.".into());
        }
        let (name, program) = Self::disk_start_program(&path, &bytes, reviewed.map(|(slot, _)| slot))?;
        let _guard = self.lock_mount_changes()?;
        if reviewed.is_some()
            && !crate::ftp::ultimate_client(site).is_some_and(|c| std::ptr::eq(c.as_ref(), self))
        {
            return Err("Reconnect to the original Ultimate and review the disk again.".into());
        }
        self.checked_mount_locked(drive, expected, image, MountMode::ReadOnly)?;
        self.run_disk_program(name, program)
    }

    fn checked_mount_locked(
        &self,
        drive: Drive,
        expected: Option<&str>,
        image: &str,
        mode: MountMode,
    ) -> Result<(), String> {
        if !is_disk_set_image(image) {
            return Err("Select a disk image by its absolute path on the Ultimate.".into());
        }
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
        self.mount_device_locked(drive, image, mode)
    }

    fn mount_device_locked(&self, drive: Drive, image: &str, mode: MountMode) -> Result<(), String> {
        let source = MediaSource::Device(image.to_owned());
        self.perform_with_policy(MediaAction::Mount { drive, mode }, &source, None, false)?;
        if !self.disk_set_drive(drive)?.matches_image(image) {
            return Err("The Ultimate accepted the mount but did not confirm the requested disk in the selected drive.".into());
        }
        self.remember_disk(drive, &source);
        Ok(())
    }
}
