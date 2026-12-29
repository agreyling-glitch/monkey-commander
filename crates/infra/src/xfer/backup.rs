//! User-selected Ultimate folders, content-addressed PC backups and selective recovery.
//! Device paths in the manifest are storage paths only. No FTP profiles or logins are saved.

use super::Reporter;
use crate::{duplicates::hash_stream, ftp, net, safety, ultimate::UltimateClient};
use monkey_commander_domain::{remote, rename::validate_name};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod media;
mod progress;
pub use media::MediaNode;
pub mod restore;
pub use progress::{Activity, Monitor};
mod scan;
mod store;
#[cfg(test)]
pub(super) mod tests;

pub use scan::{Change, Plan, automatic, plan};
pub use store::{Entry, Snapshot, list, list_checked, load};
use store::{publish, store_object, validate_local};

const PROFILE: &str = "Configuration.json";
const CHANGED: &str =
    "The Ultimate connection or device ID changed. Reconnect the original device and review again.";
const MAX_ITEMS: usize = 100_000;

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(monkey_commander_domain::tr!("Отменено", "Cancelled").into());
    }
    Ok(())
}

fn valid_text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

/// Restrict even imported backups to ordinary storage volumes, never system or flash paths.
pub fn storage_path(path: &str) -> bool {
    let Some(raw) = path.strip_prefix('/') else {
        return false;
    };
    let mut parts = raw.split('/');
    let volume = parts.next().unwrap_or_default().to_ascii_uppercase();
    let allowed = matches!(volume.as_str(), "SD" | "TEMP")
        || volume
            .strip_prefix("USB")
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    allowed
        && path.len() <= 4096
        && parts.clone().count() <= 128
        && parts.all(|name| {
            net::check_entry_name(name).is_ok()
                && validate_name(name).is_none()
                && !name.contains(char::REPLACEMENT_CHARACTER)
        })
}

fn validate_path(path: &str) -> Result<(), String> {
    if storage_path(path) {
        Ok(())
    } else {
        Err(
            "Unsupported or unsafe storage path. Choose a folder on the SD card or a USB drive."
                .into(),
        )
    }
}

// Recheck the exact login as well as the hardware ID. Two logins may have
// different root folders even if they reach the same physical device.
#[derive(Clone)]
pub struct Device {
    pub site: remote::Site,
    pub client: Arc<UltimateClient>,
    pub name: String,
    pub id: String,
    pub monitor: Monitor,
}

#[derive(Default)]
pub struct Folders {
    pub names: Vec<String>,
    pub sd_unavailable: bool,
}

// An Ultimate can advertise /SD and even a child called SD with a FAT epoch
// timestamp when the slot is empty. A real folder called SD is not evidence
// of this. Only probe the child when the complete placeholder pattern matches.
fn placeholder(rows: &[ftp::backup_names::Row]) -> bool {
    matches!(rows, [row] if row.name == "SD" && row.stat.is_dir && !row.stat.is_link
        && row.stat.len == 0
        && row.stat.modified == Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(315_532_800)))
}

impl Device {
    pub fn new(
        site: remote::Site,
        client: Arc<UltimateClient>,
        name: String,
    ) -> Result<Self, String> {
        let id = client.protection_details().id.ok_or(CHANGED)?;
        let device = Self {
            site,
            client,
            name,
            id,
            monitor: Monitor::default(),
        };
        device.check()?;
        Ok(device)
    }
    pub fn check(&self) -> Result<(), String> {
        let details = self.client.protection_details();
        let route = if details.wifi {
            details.wireless
        } else {
            details.ethernet
        };
        if self.site.protocol != remote::Protocol::Ftp
            || !valid_text(&self.name)
            || !valid_text(&self.id)
            || details.state != safety::Identity::Verified
            || details.id.as_ref() != Some(&self.id)
            || !route.is_some_and(|r| r.online && r.host.eq_ignore_ascii_case(&self.site.host))
            || !ftp::ultimate_client(&self.site).is_some_and(|c| Arc::ptr_eq(&c, &self.client))
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    pub fn probe(&self, write: bool) -> Result<(), String> {
        self.check()?;
        self.client.check_reconnect(write)?;
        self.check()
    }
    pub fn open(&self, path: &str) -> Result<ftp::Remote, String> {
        if path != "/" {
            validate_path(path)?;
        }
        self.check()?;
        let file = ftp::Remote::open(self.site.clone(), path.to_string())
            .map_err(|e| format!("Cannot open {path}: {e}"))?;
        if !file
            .current_ultimate()
            .is_some_and(|c| Arc::ptr_eq(&c, &self.client))
        {
            return Err(CHANGED.into());
        }
        Ok(file)
    }
    fn directory(&self, path: &str, cancel: &AtomicBool) -> Result<(), String> {
        check_cancel(cancel)?;
        if path == "/" {
            return Ok(());
        }
        validate_path(path)?;
        let mut parent = String::new();
        for part in path[1..].split('/') {
            check_cancel(cancel)?;
            parent.push('/');
            parent.push_str(part);
            if !self
                .open(&parent)?
                .entry()
                .map_err(|e| format!("Cannot check {parent}: {e}"))?
                .is_some_and(|s| s.is_dir && !s.is_link)
            {
                return Err(format!(
                    "{parent} is unavailable or linked. Check the original storage volume."
                ));
            }
        }
        Ok(())
    }
    fn listing(&self, path: &str, cancel: &AtomicBool) -> Result<Vec<(String, net::Stat)>, String> {
        check_cancel(cancel)?;
        let mut files = self
            .open(path)?
            .verified_list()
            .map_err(|e| format!("Cannot list {path}: {e}"))?;
        self.check()?;
        let mut seen = HashSet::new();
        for (name, _) in &files {
            check_cancel(cancel)?;
            if !seen.insert(name.to_uppercase()) || net::check_entry_name(name).is_err() {
                return Err(format!("Ambiguous or invalid names in {path}."));
            }
        }
        files.sort_by_cached_key(|(name, _)| name.to_uppercase());
        Ok(files)
    }
    /// Resolve each component from the actual FTP listing. A legacy local
    /// character set and UTF-8 can coexist on the same storage device.
    fn backup_dir(&self, path: &str, cancel: &AtomicBool) -> Result<String, String> {
        self.storage_dir(path, cancel, true)
    }

    fn storage_dir(&self, path: &str, cancel: &AtomicBool, backup: bool) -> Result<String, String> {
        if path == "/" {
            return Ok("/".into());
        }
        validate_path(path)?;
        let mut display = String::from("/");
        let mut wire = String::from("/");
        for part in path[1..].split('/') {
            let child = self
                .storage_rows(&display, &wire, cancel, backup)?
                .into_iter()
                .find(|r| r.name == part && r.stat.is_dir && !r.stat.is_link)
                .ok_or_else(|| {
                    format!(
                        "Cannot confirm {path}. Check the storage volume and exact folder name."
                    )
                })?;
            display = format!("{}/{part}", display.trim_end_matches('/'));
            wire = format!("{}/{}", wire.trim_end_matches('/'), child.wire);
        }
        Ok(wire)
    }
    fn backup_rows(
        &self,
        path: &str,
        wire: &str,
        cancel: &AtomicBool,
    ) -> Result<Vec<ftp::backup_names::Row>, String> {
        self.storage_rows(path, wire, cancel, true)
    }

    fn storage_rows(
        &self,
        path: &str,
        wire: &str,
        cancel: &AtomicBool,
        backup: bool,
    ) -> Result<Vec<ftp::backup_names::Row>, String> {
        check_cancel(cancel)?;
        let mut rows = self.open(path)?.storage_list(wire, backup).map_err(|e| {
            if ftp::is_451(&e) && matches!(path, "/SD" | "/SD/SD") {
                self.source_step("Checking SD", "/SD", 0, 0);
                e.to_string()
            } else {
                format!("Cannot list {path}: {e}")
            }
        })?;
        self.check()?;
        check_cancel(cancel)?;
        rows.sort_by_cached_key(|r| r.name.to_uppercase());
        Ok(rows)
    }
    pub fn folders(&self, path: &str, cancel: &AtomicBool) -> Result<Vec<String>, String> {
        self.probe(false)?;
        let wire = self.backup_dir(path, cancel)?;
        Ok(self
            .backup_rows(path, &wire, cancel)?
            .into_iter()
            .filter_map(|r| {
                let (n, s) = (r.name, r.stat);
                let child = format!("{}/{n}", path.trim_end_matches('/'));
                (s.is_dir && !s.is_link && storage_path(&child) && !sensitive(&n)).then_some(n)
            })
            .collect())
    }

    /// Probe before selection only. Never filter the user's reviewed inventory
    /// or treat an inaccessible directory as an empty successful listing.
    pub fn folder_choices(&self, path: &str, cancel: &AtomicBool) -> Result<Folders, String> {
        let names = self.folders(path, cancel)?;
        let mut sd_unavailable = false;
        if path == "/" && names.iter().any(|n| n == "SD") {
            check_cancel(cancel)?;
            let result = self.open("/SD")?.backup_list("/SD");
            if result.as_ref().is_ok_and(|rows| placeholder(rows)) {
                check_cancel(cancel)?;
                sd_unavailable = self
                    .open("/SD/SD")?
                    .backup_list("/SD/SD")
                    .is_err_and(|e| ftp::is_451(&e));
            } else if let Err(e) = result {
                sd_unavailable = ftp::is_451(&e);
            }
            check_cancel(cancel)?;
            self.check()?;
        }
        Ok(Folders {
            names,
            sd_unavailable,
        })
    }
}

// These known credential files are never useful as game or setting backups.
// This is a filename filter, not a scanner for secrets embedded in user media.
fn sensitive(name: &str) -> bool {
    let s = name.to_ascii_lowercase();
    let compact = s.replace([' ', '-', '_'], "");
    matches!(
        s.as_str(),
        ".ssh"
            | ".aws"
            | ".gnupg"
            | ".netrc"
            | "_netrc"
            | ".env"
            | "id_rsa"
            | "id_dsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "safety.json"
            | "settings.json"
            | "connections.json"
            | "secrets"
            | "credentials"
    ) || s.starts_with(".env.")
        || s.ends_with(".key")
        || s.ends_with(".pem")
        || s.ends_with(".pfx")
        || s.ends_with(".p12")
        || s.starts_with("secrets.")
        || s.starts_with("secret.")
        || s.starts_with("token.")
        || s.starts_with("tokens.")
        || s.starts_with("wifi.")
        || s.starts_with("network.")
        || [
            "password",
            "passwd",
            "credential",
            "apikey",
            "privatekey",
            "accesstoken",
            "refreshtoken",
            "clientsecret",
            "wificonfig",
        ]
        .iter()
        .any(|key| compact.contains(key))
}
