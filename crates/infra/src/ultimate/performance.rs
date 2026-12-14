//! Runtime turbo settings. Keep firmware enum strings verbatim (even " 1").
use super::{Deserialize, UltimateClient, read_response};
use serde_json::{Value, json};

const CATEGORY: &str = "U64 Specific Settings";
const CONTROL: &str = "Turbo Control";
const SPEED: &str = "CPU Speed";
const BADLINES: &str = "Badline Timing";
const DETECT: &str = "SuperCPU Detect (D0BC)";

#[derive(Deserialize, Debug)]
pub struct PerformanceOption {
    pub current: String,
    pub values: Vec<String>,
    #[serde(default)]
    pub default: Option<String>,
}

#[derive(Deserialize, Debug)]
pub struct Performance {
    #[serde(rename = "Turbo Control")]
    pub control: PerformanceOption,
    #[serde(rename = "CPU Speed")]
    pub speed: PerformanceOption,
    #[serde(rename = "Badline Timing")]
    pub badlines: Option<PerformanceOption>,
    #[serde(rename = "SuperCPU Detect (D0BC)")]
    pub detect: Option<PerformanceOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerformanceChange {
    Speed(u16),
    Control(String),
    Badlines(bool),
    Detect(bool),
    Defaults,
}

impl Performance {
    fn options(&self) -> [(&'static str, Option<&PerformanceOption>); 4] {
        [
            (CONTROL, Some(&self.control)),
            (SPEED, Some(&self.speed)),
            (BADLINES, self.badlines.as_ref()),
            (DETECT, self.detect.as_ref()),
        ]
    }

    fn changes(&self, change: PerformanceChange) -> Result<Value, String> {
        let mut body = json!({});
        let mut set = |key: &str, value: &str| -> Result<(), String> {
            let option = self
                .options()
                .into_iter()
                .find(|(name, _)| *name == key)
                .and_then(|(_, setting)| setting)
                .ok_or_else(|| format!("{key} is unavailable."))?;
            let exact = option
                .values
                .iter()
                .find(|v| v.trim() == value.trim())
                .ok_or_else(|| format!("Unsupported {key} value: {value}"))?;
            if &option.current != exact {
                body[key] = json!(exact);
            }
            Ok(())
        };
        let toggle = |enabled| if enabled { "Enabled" } else { "Disabled" };
        match change {
            PerformanceChange::Speed(speed) => {
                set(SPEED, &speed.to_string())?;
                set(CONTROL, if speed == 1 { "Off" } else { "Manual" })?;
            }
            PerformanceChange::Control(mode) => set(CONTROL, &mode)?,
            PerformanceChange::Badlines(on) => set(BADLINES, toggle(on))?,
            PerformanceChange::Detect(on) => set(DETECT, toggle(on))?,
            PerformanceChange::Defaults => {
                for (key, option) in self.options() {
                    if let Some(option) = option {
                        set(
                            key,
                            option
                                .default
                                .as_deref()
                                .ok_or_else(|| format!("No default for {key}"))?,
                        )?;
                    }
                }
            }
        }
        Ok(body)
    }
}

impl UltimateClient {
    pub fn performance(&self) -> Result<Performance, String> {
        let mut config: Value = self.get("configs/U64%20Specific%20Settings/*")?;
        serde_json::from_value(config[CATEGORY].take())
            .map_err(|_| "CPU speed settings are unavailable on this firmware.".to_string())
    }

    pub fn set_performance(&self, change: PerformanceChange) -> Result<Performance, String> {
        let _guard = self.lock_mount_changes()?;
        let before = self.performance()?;
        let changes = before.changes(change)?;
        if changes == json!({}) {
            return Ok(before);
        }
        let request = self
            .headers(self.agent.post(format!("{}/configs", self.base)))
            .header("Content-Type", "application/json");
        let body = json!({(CATEGORY):changes}).to_string();
        read_response::<serde::de::IgnoredAny>(request.send(body.as_bytes()))
            .map_err(|e| format!("{e} Check Performance for partial changes."))?;
        let after = self.performance()?;
        for (key, option) in after.options() {
            if let Some(expected) = changes.get(key)
                && option.map(|o| o.current.trim()) != expected.as_str().map(str::trim)
            {
                return Err(format!(
                    "The Ultimate did not confirm {key}. Reopen Performance to check."
                ));
            }
        }
        Ok(after)
    }
}
