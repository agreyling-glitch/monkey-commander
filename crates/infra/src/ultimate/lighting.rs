//! Lighting is volatile until the separate configuration save is confirmed.
use super::{UltimateClient, configuration::Values, read_response};
use serde_json::Value;

pub const ZONES: [&str; 2] = ["LED Strip Settings", "Keyboard Lighting"];
pub const FIELDS: [(&str, &str); 7] = [
    ("LedStrip Mode", "Effect"),
    ("Strip Intensity", "Brightness"),
    ("Fixed Color", "Colour"),
    ("Color tint", "Tint"),
    ("LedStrip Pattern", "Pattern"),
    ("LedStrip Auto SID Mode", "Auto SID"),
    ("LedStrip SID Select", "SID source"),
];

#[derive(Default)]
pub struct Lighting {
    pub specs: Values,
    pub current: Values,
}

pub fn accepts(spec: &Value, value: &Value) -> bool {
    if let Some(n) = value.as_i64() {
        matches!((spec["min"].as_i64(), spec["max"].as_i64()), (Some(a), Some(b)) if (a..=b).contains(&n))
    } else {
        value.is_string() && spec["values"].as_array().is_some_and(|v| v.contains(value))
    }
}

impl Lighting {
    /// Auto SID can still drive the physical LEDs when the base effect is Off.
    pub fn lights_off(&self) -> Values {
        let mut off = Values::new();
        for (zone, specs) in &self.specs {
            for (key, value) in [
                ("LedStrip Mode", "Off"),
                ("LedStrip Auto SID Mode", "Disabled"),
            ] {
                let value = Value::from(value);
                if specs.get(key).is_some_and(|spec| accepts(spec, &value)) {
                    off.entry(zone.clone())
                        .or_default()
                        .insert(key.into(), value);
                }
            }
        }
        off
    }

    fn add(&mut self, zone: &str, report: &Value) -> Result<(), String> {
        let fields = report[zone]
            .as_object()
            .ok_or_else(|| format!("Missing {zone}."))?;
        for (key, _) in FIELDS {
            let Some(spec) = fields.get(key) else {
                continue;
            };
            if ["read_only", "readonly", "readOnly"]
                .iter()
                .any(|k| spec[*k] == true)
                || spec["writable"] == false
                || !accepts(spec, &spec["current"])
            {
                continue;
            }
            self.specs
                .entry(zone.into())
                .or_default()
                .insert(key.into(), spec.clone());
            self.current
                .entry(zone.into())
                .or_default()
                .insert(key.into(), spec["current"].clone());
        }
        Ok(())
    }

    pub fn validate(&self, changes: &Values) -> Result<(), String> {
        for (zone, values) in changes {
            for (key, value) in values {
                if !self
                    .specs
                    .get(zone)
                    .and_then(|m| m.get(key))
                    .is_some_and(|s| accepts(s, value))
                {
                    return Err(format!("Unsupported lighting setting: {zone} / {key}"));
                }
            }
        }
        Ok(())
    }

    pub fn changes(&self, desired: &Values) -> Result<Values, String> {
        self.validate(desired)?;
        let mut changes = desired.clone();
        changes.retain(|zone, fields| {
            fields.retain(|key, v| self.current[zone][key] != *v);
            !fields.is_empty()
        });
        Ok(changes)
    }
}

impl UltimateClient {
    pub fn lighting(&self) -> Result<Lighting, String> {
        let index: Value = self.get("configs")?;
        let groups = index["categories"]
            .as_array()
            .ok_or("Missing configuration categories.")?;
        let mut state = Lighting::default();
        for zone in ZONES {
            if groups.iter().any(|g| g == zone) {
                let report = self.get(&format!("configs/{}/*", zone.replace(' ', "%20")))?;
                state.add(zone, &report)?;
            }
        }
        if state.current.is_empty() {
            return Err("No supported lighting controls on this device.".into());
        }
        Ok(state)
    }

    pub fn apply_lighting(&self, desired: &Values) -> Result<Lighting, String> {
        let _guard = self.lock_mount_changes()?;
        let before = self.lighting()?;
        let changes = before.changes(desired)?;
        if changes.is_empty() {
            return Ok(before);
        }
        let body = serde_json::to_vec(&changes).map_err(|e| e.to_string())?;
        let req = self
            .headers(self.agent.post(format!("{}/configs", self.base)))
            .header("Content-Type", "application/json");
        read_response::<serde::de::IgnoredAny>(req.send(body.as_slice()))?;
        let after = self.lighting()?;
        if !after.changes(desired)?.is_empty() {
            return Err("Could not verify lighting changes. Refresh to check the device.".into());
        }
        Ok(after)
    }
}
