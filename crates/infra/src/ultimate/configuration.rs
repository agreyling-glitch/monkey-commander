//! Portable Ultimate configuration. Only explicitly supported groups cross the file boundary.
use super::{UltimateClient, read_response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub type Values = BTreeMap<String, BTreeMap<String, Value>>;
pub type Local = BTreeMap<String, String>;
const LIMIT: u64 = 2 * 1024 * 1024;
const GROUPS: &[&str] = &[
    "Audio Mixer",
    "Speaker Mixer",
    "UltiSID Configuration",
    "SID Addressing",
    "C64 and Cartridge Settings",
    "U64 Specific Settings",
    "Clock Settings",
    "LED Strip Settings",
    "Software IEC Settings",
    "User Interface Settings",
    "Tape Settings",
    "Drive A Settings",
    "Drive B Settings",
    "Printer Settings",
    "Video Settings",
    "Audio Settings",
    "REU Settings",
    "C64 Settings",
];

fn known(name: &str) -> bool {
    GROUPS.iter().any(|g| g.eq_ignore_ascii_case(name))
}
// Unknown groups are opt-in by shape. Do not query sensitive categories or
// let firmware strings add URL components or wildcards to configuration reads.
fn group(name: &str) -> bool {
    known(name)
        || (safe(name)
            && name.trim() == name
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" _-().".contains(&c))
            && name.bytes().any(|c| c.is_ascii_alphabetic()))
}

fn discoverable(spec: &Value) -> bool {
    let v = &spec["current"];
    v.is_boolean()
        || (v.is_i64() && spec["min"].is_i64() && spec["max"].is_i64())
        || (v.is_string()
            && spec["values"].as_array().is_some_and(|choices| {
                choices.len() >= 2
                    && choices.contains(v)
                    && choices
                        .iter()
                        .all(|c| c.as_str().is_some_and(|s| s.len() <= 80))
            }))
}

pub(super) fn safe(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let compact = lower.replace([' ', '-', '_'], "");
    if [
        "apikey",
        "privatekey",
        "accesskey",
        "securitykey",
        "passphrase",
        "password",
        "wifi",
        "datastreams",
        "pincode",
        "secret",
        "token",
        "network",
        "ssid",
        "credential",
    ]
    .iter()
    .any(|s| compact.contains(s))
    {
        return false;
    }
    !key.is_empty()
        && key.len() <= 160
        && !key.contains(['*', '?', '\0'])
        && ![
            "password",
            "passwd",
            "passcode",
            "pin code",
            "pass phrase",
            "username",
            "login",
            "wireless",
            "ethernet",
            "modem",
            "auth",
            "ftp",
            "server",
            "certificate",
            "proxy",
            "encryption",
            "access key",
            "data streams",
            "wlan",
            "router",
            "key material",
            "vpn",
            "tcp/ip",
            "bluetooth",
            "account",
            "psk",
            "secret",
            "token",
            "ssid",
            "wifi",
            "wi-fi",
            "network",
            "credential",
            "passphrase",
            "private key",
            "socket",
            "voltage",
            "api key",
            "security key",
        ]
        .iter()
        .any(|s| lower.contains(s))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    // Bind live transfers to the device without adding identifiers to portable files.
    #[serde(skip)]
    pub(super) device_id: Option<String>,
    version: u8,
    pub product: String,
    pub firmware: String,
    pub created: String,
    pub name: String,
    pub description: String,
    pub settings: Values,
    #[serde(default)]
    pub live_view: Local,
}

impl Snapshot {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1
            || self.settings.is_empty()
            || self.name.len() > 400
            || self.description.len() > 2048
            || self.live_view.len() > 12
            || self
                .live_view
                .values()
                .any(|s| s.len() > 512 || s.contains(['\n', '\r', '\0']))
            || self.settings.iter().any(|(cat, items)| {
                !group(cat)
                    || items.len() > 1024
                    || items.iter().any(|(key, v)| {
                        !safe(key)
                            || !(v.is_number()
                                || v.is_boolean()
                                || v.as_str().is_some_and(|s| s.len() <= 1024))
                    })
            })
        {
            return Err("Unsupported or invalid Ultimate configuration file.".into());
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let mut data = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut data))
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > LIMIT {
            return Err("Configuration file exceeds 2 MiB.".into());
        }
        let snapshot: Self =
            serde_json::from_slice(&data).map_err(|e| format!("Invalid configuration: {e}"))?;
        snapshot.validate()?;
        Ok(snapshot)
    }

    pub fn save(&self, path: &Path, replace: bool) -> Result<(), String> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > LIMIT {
            return Err("Configuration exceeds 2 MiB.".into());
        }
        crate::safe_write::write_staged(path, replace, |file, _| {
            file.write_all(&bytes)?;
            file.sync_all()
        })
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))
    }

    pub fn store(&self, dir: &Path) -> Result<PathBuf, String> {
        let path = dir.join(format!(
            "profile-{}-{}.json",
            chrono::Utc::now().format("%Y%m%d-%H%M%S-%f"),
            std::process::id()
        ));
        self.save(&path, false)?;
        Ok(path)
    }
}

#[derive(Clone)]
pub struct Current {
    pub snapshot: Snapshot,
    schema: Values,
    pub excluded: Vec<String>,
}

pub fn valid_reu_image(path: &str) -> bool {
    valid_expansion_image(path, "reu")
}

pub(super) fn valid_expansion_image(path: &str, extension: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 1024
        && !path.contains(['\\', '*', '?', ':'])
        && !path.chars().any(char::is_control)
        && path[1..].split('/').all(|part| !matches!(part, "" | "." | ".."))
        && path.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension))
}

impl Current {
    pub fn writable_spec(&self, cat: &str, key: &str) -> Option<&Value> {
        let spec = self.schema.get(cat)?.get(key)?;
        (!["read_only", "readonly", "readOnly"].iter().any(|k| spec[*k] == true)
            && spec["writable"] != false).then_some(spec)
    }

    pub fn accepts(&self, cat: &str, key: &str, value: &Value) -> bool {
        let Some(spec) = self.writable_spec(cat, key) else {
            return false;
        };
        if matches!(cat, "C64 and Cartridge Settings" | "REU Settings")
            && key == "REU Preload Image"
        {
            return spec["current"].is_string() && value.as_str().is_some_and(valid_reu_image);
        }
        if let Some(options) = spec["values"]
            .as_array()
            .or_else(|| spec["options"].as_array())
        {
            return options.contains(value);
        }
        if let (Some(n), Some(lo), Some(hi)) =
            (value.as_i64(), spec["min"].as_i64(), spec["max"].as_i64())
        {
            return (lo..=hi).contains(&n);
        }
        value.is_boolean() && spec["current"].is_boolean()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Apply,
    SaveFlash,
    ReloadFlash,
    Defaults,
}

impl UltimateClient {
    pub fn configuration(&self) -> Result<Current, String> {
        let _lock = self.lock_mount_changes()?;
        self.read_configuration()
    }

    pub(super) fn read_configuration(&self) -> Result<Current, String> {
        let _scan = self
            .compatibility
            .scan
            .lock()
            .map_err(|_| "Firmware discovery interrupted.")?;
        let info = self.info()?;
        let list: Value = self.get("configs")?;
        let mut settings = Values::new();
        let mut schema = Values::new();
        let mut excluded = vec![];
        let mut categories = vec![];
        let mut incomplete = vec![];
        for entry in list["categories"]
            .as_array()
            .ok_or("Missing configuration categories.")?
        {
            let name = entry.as_str().ok_or("Invalid configuration category.")?;
            categories.push(name.to_owned());
            if !group(name) {
                excluded.push(name.to_owned());
                continue;
            }
            let report: Value = match self.get(&format!("configs/{}/*", name.replace(' ', "%20"))) {
                Ok(report) => report,
                Err(_) if !known(name) => {
                    incomplete.push(name.to_owned());
                    continue;
                }
                Err(e) => return Err(e),
            };
            let Some(items) = report[name].as_object() else {
                if known(name) {
                    return Err(format!("Missing {name} settings."));
                }
                incomplete.push(name.to_owned());
                continue;
            };
            for (key, spec) in items {
                let value = &spec["current"];
                if !safe(key)
                    || (!known(name) && !discoverable(spec))
                    || !(value.is_string() || value.is_boolean() || value.is_number())
                {
                    continue;
                }
                schema
                    .entry(name.into())
                    .or_default()
                    .insert(key.clone(), spec.clone());
                settings
                    .entry(name.into())
                    .or_default()
                    .insert(key.clone(), value.clone());
            }
        }
        let snapshot = Snapshot {
            device_id: info.unique_id.clone(),
            version: 1,
            product: info.product,
            firmware: info.firmware_version,
            created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            name: String::new(),
            description: String::new(),
            settings,
            live_view: Local::new(),
        };
        snapshot.validate()?;
        let complete = incomplete.is_empty();
        excluded.extend(incomplete);
        let current = Current {
            snapshot,
            schema,
            excluded,
        };
        self.observe(&current, &categories, info.unique_id.as_deref(), complete);
        Ok(current)
    }

    pub fn change_configuration(
        &self,
        action: Action,
        expected: &Snapshot,
        changes: &Values,
        dir: &Path,
    ) -> Result<(Current, PathBuf), String> {
        if matches!(action, Action::SaveFlash) { self.check_storage(false, false)?; }
        let _video = self.hold_video_standard()?;
        let _lock = self.lock_mount_changes()?;
        let mut before = self.read_configuration()?;
        if before.snapshot.product != expected.product
            || before.snapshot.firmware != expected.firmware
            || before.snapshot.settings != expected.settings
        {
            return Err("Device settings changed. Refresh and review the comparison again.".into());
        }
        for (cat, items) in changes {
            for (k, v) in items {
                if !before.accepts(cat, k, v) {
                    return Err(format!("Unsupported choice for {cat} / {k}"));
                }
            }
            if action == Action::Apply
                && (cat.eq_ignore_ascii_case("Drive A Settings")
                    || cat.eq_ignore_ascii_case("Drive B Settings"))
            {
                let drive = if cat.eq_ignore_ascii_case("Drive A Settings") {
                    super::Drive::A
                } else {
                    super::Drive::B
                };
                let report: super::DriveList = self.get("drives")?;
                let mut slots = report.drives.into_iter().filter_map(|slot| match drive {
                    super::Drive::A => slot.a,
                    super::Drive::B => slot.b,
                });
                let data = slots.next().ok_or("Drive not reported.")?;
                if slots.next().is_some()
                    || (data.enabled
                        && (data.image_file.as_deref() != Some("")
                            || data.image_path.as_deref() != Some("")))
                {
                    return Err(format!("Eject the disk before applying {cat}."));
                }
            }
        }
        before.snapshot.live_view = expected.live_view.clone();
        before.snapshot.name = format!("Recovery · {}", before.snapshot.created);
        before.snapshot.description = format!("Automatic backup before {action:?}");
        let backup = before.snapshot.store(dir)?;
        let apply = || -> Result<Current, String> {
            match action {
                Action::Apply if !changes.is_empty() => {
                    let body = serde_json::to_vec(changes).map_err(|e| e.to_string())?;
                    let req = self
                        .headers(self.agent.post(format!("{}/configs", self.base)))
                        .header("Content-Type", "application/json");
                    read_response::<serde::de::IgnoredAny>(req.send(body.as_slice()))?;
                }
                Action::Apply => return Ok(before),
                other => {
                    let route = match other {
                        Action::SaveFlash => "configs:save_to_flash",
                        Action::ReloadFlash => "configs:load_from_flash",
                        Action::Defaults => "configs:reset_to_default",
                        Action::Apply => unreachable!(),
                    };
                    self.put_machine_or_drive_command(route, false)?;
                }
            }
            let after = self.read_configuration()?;
            for (cat, items) in changes {
                for (k, v) in items {
                    if after.snapshot.settings.get(cat).and_then(|m| m.get(k)) != Some(v) {
                        return Err(format!("Could not verify {cat} / {k}."));
                    }
                }
            }
            Ok(after)
        };
        apply().map(|state| (state, backup.clone())).map_err(|e| {
            format!(
                "{e} Settings may have changed. Refresh before continuing. Recovery file: {}",
                backup.display()
            )
        })
    }
}
