//! Runtime audio and SID options. Preserve exact firmware labels, including leading spaces.
use super::{UltimateClient, read_response};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Mixer,
    UltiSid,
    Address,
    Sockets,
    Auto,
}

pub const SOURCES: [&str; 11] = [
    "Master",
    "UltiSID 1",
    "UltiSID 2",
    "Socket 1",
    "Socket 2",
    "Sampler L",
    "Sampler R",
    "Drive 1",
    "Drive 2",
    "Tape Read",
    "Tape Write",
];
pub const FILTERS: [&str; 4] = [
    "Filter Curve",
    "Filter Resonance",
    "Combined Waveforms",
    "Digis Level",
];
pub const AUTO: &str = "SID Player Autoconfig";

impl Section {
    fn category(self) -> &'static str {
        match self {
            Self::Mixer => "Audio Mixer",
            Self::UltiSid => "UltiSID Configuration",
            Self::Address => "SID Addressing",
            Self::Sockets => "SID Sockets Configuration",
            Self::Auto => "U64 Specific Settings",
        }
    }

    fn accepts(self, key: &str) -> bool {
        match self {
            Self::Auto => key == AUTO,
            Self::Mixer => key.split_once(' ').is_some_and(|(kind, source)| {
                matches!(kind, "Vol" | "Pan") && SOURCES.iter().any(|s| source.eq_ignore_ascii_case(s))
            }),
            Self::UltiSid => FILTERS
                .iter()
                .any(|name| key == format!("UltiSID 1 {name}") || key == format!("UltiSID 2 {name}")),
            Self::Address => matches!(
                key,
                "SID Socket 1 Address"
                    | "SID Socket 2 Address"
                    | "UltiSID 1 Address"
                    | "UltiSID 2 Address"
                    | "Ext DualSID Range Split"
                    | "UltiSID Range Split"
                    | "Auto Address Mirroring"
            ),
            Self::Sockets => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Setting {
    pub current: String,
    pub values: Vec<String>,
    pub default: Option<String>,
}
pub type Settings = BTreeMap<String, Setting>;
pub type Changes = BTreeMap<String, String>;

fn parse(section: Section, config: &Value) -> Result<Settings, String> {
    let mut settings = Settings::new();
    if let Some(items) = config[section.category()].as_object() {
        for (key, item) in items {
            if !section.accepts(key) {
                continue;
            }
            let Some(current) = item["current"].as_str() else {
                continue;
            };
            let values = item["values"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            settings.insert(
                key.clone(),
                Setting {
                    current: current.into(),
                    values,
                    default: item["default"].as_str().map(String::from),
                },
            );
        }
    }
    if settings.is_empty() {
        return Err(format!("{} is unavailable on this firmware.", section.category()));
    }
    Ok(settings)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Defaults,
    Stereo,
    Mono,
    Music,
    Real,
    Emulated,
}

pub fn preset(settings: &Settings, preset: Preset) -> Result<Changes, String> {
    let mut changes = Changes::new();
    if matches!(preset, Preset::Real | Preset::Emulated) {
        let prefix = if preset == Preset::Real {
            "vol socket "
        } else {
            "vol ultisid "
        };
        if !settings
            .keys()
            .any(|k| k.to_ascii_lowercase().starts_with(prefix))
        {
            return Err("The selected SID source is unavailable.".into());
        }
    }
    let mut applicable = false;
    for (key, option) in settings {
        let Some((kind, source)) = key.split_once(' ') else {
            continue;
        };
        let source = source.to_ascii_lowercase();
        let real = source.starts_with("socket ");
        let sid = real || source.starts_with("ultisid ");
        let requested = match preset {
            Preset::Defaults => option.default.as_deref(),
            Preset::Music
                if kind == "Vol" && (source.starts_with("drive ") || source.starts_with("tape ")) =>
            {
                Some("OFF")
            }
            Preset::Stereo if sid && kind == "Pan" => Some(if source.ends_with('1') {
                "Left 5"
            } else {
                "Right 5"
            }),
            Preset::Mono if sid && kind == "Pan" => Some("Center"),
            Preset::Real | Preset::Emulated if sid && kind == "Vol" => {
                Some(if real == (preset == Preset::Real) {
                    "0 dB"
                } else {
                    "OFF"
                })
            }
            _ => None,
        };
        if let Some(value) = requested {
            applicable = true;
            let exact = option
                .values
                .iter()
                .find(|s| s.trim().eq_ignore_ascii_case(value.trim()))
                .ok_or_else(|| format!("{key} does not support {value}."))?;
            if exact != &option.current {
                changes.insert(key.clone(), exact.clone());
            }
        }
    }
    if !applicable {
        return Err("Preset unavailable on this firmware.".into());
    }
    Ok(changes)
}

impl UltimateClient {
    pub fn sound_settings(&self, section: Section) -> Result<Settings, String> {
        let item = if section == Section::Auto {
            "SID%20Player%20Autoconfig"
        } else {
            "*"
        };
        let category = section.category().replace(' ', "%20");
        let config: Value = self.get(&format!("configs/{category}/{item}"))?;
        parse(section, &config)
    }

    pub fn change_sound(&self, section: Section, changes: &Changes) -> Result<Settings, String> {
        if section == Section::Sockets {
            return Err("SID socket settings are read-only.".into());
        }
        let _guard = self.lock_mount_changes()?;
        let before = self.sound_settings(section)?;
        for (key, value) in changes {
            if !before.get(key).is_some_and(|s| s.values.contains(value)) {
                return Err(format!("Unsupported setting: {key} = {value}"));
            }
        }
        if changes.iter().all(|(key, value)| before[key].current == *value) {
            return Ok(before);
        }
        let body = json!({(section.category()): changes}).to_string();
        let request = self
            .headers(self.agent.post(format!("{}/configs", self.base)))
            .header("Content-Type", "application/json");
        read_response::<serde::de::IgnoredAny>(request.send(body.as_bytes()))?;
        let after = self.sound_settings(section)?;
        for (key, value) in changes {
            if after.get(key).is_none_or(|s| s.current.trim() != value.trim()) {
                return Err(format!("Could not verify {key}. Refresh to check the device."));
            }
        }
        Ok(after)
    }

    /// Explicitly saves every category, including non-audio settings.
    pub fn save_configuration_to_flash(&self) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        self.check_storage(false, false)?;
        self.put_machine_or_drive_command("configs:save_to_flash", false)
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_presets_preserve_firmware_spacing_and_unrelated_channels() {
        let settings = parse(
            Section::Mixer,
            &json!({"Audio Mixer":{
                "Vol UltiSid 1":{"current":"OFF","values":["OFF"," 0 dB"],"default":" 0 dB"},
                "Vol Socket 1":{"current":" 0 dB","values":["OFF"," 0 dB"]},
                "Pan UltiSID 1":{"current":"Center","values":["Left 5","Center"]},
                "Pan UltiSID 2":{"current":"Right 5","values":["Center","Right 5"]},
                "Vol Tape Write":{"current":"-36 dB","values":["OFF","-36 dB"]},
                "Vol Master":{"current":" 0 dB","values":["OFF"," 0 dB"]},
                "Unknown":{"current":"foo"}
            }}),
        )
        .unwrap();
        assert_eq!(settings.len(), 6);
        let emulated = preset(&settings, Preset::Emulated).unwrap();
        assert_eq!(emulated.len(), 2);
        assert_eq!(emulated["Vol UltiSid 1"], " 0 dB");
        assert_eq!(emulated["Vol Socket 1"], "OFF");
        assert!(preset(&settings, Preset::Real).unwrap().is_empty());
        assert_eq!(
            preset(&settings, Preset::Stereo).unwrap()["Pan UltiSID 1"],
            "Left 5"
        );
        assert_eq!(
            preset(&settings, Preset::Mono).unwrap()["Pan UltiSID 2"],
            "Center"
        );
        assert_eq!(
            preset(&settings, Preset::Defaults).unwrap()["Vol UltiSid 1"],
            " 0 dB"
        );
        let music = preset(&settings, Preset::Music).unwrap();
        assert_eq!(music.len(), 1);
        assert_eq!(music["Vol Tape Write"], "OFF");
    }

    #[test]
    fn sid_sections_limit_changes_to_supported_controls() {
        for name in FILTERS {
            for n in 1..=2 {
                assert!(Section::UltiSid.accepts(&format!("UltiSID {n} {name}")));
            }
        }
        assert!(Section::Address.accepts("SID Socket 1 Address"));
        assert!(!Section::Address.accepts("Visual SID Address Editor"));
        assert!(!Section::Auto.accepts("System Mode"));
        assert!(!Section::Mixer.accepts("Vol FutureDevice"));
    }
}
