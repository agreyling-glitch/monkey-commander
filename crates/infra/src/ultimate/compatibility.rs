//! Capabilities are observed from read-only configuration replies, never inferred
//! from product-specific firmware version numbering.
use super::{
    UltimateClient,
    configuration::{Current, Snapshot},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

#[derive(Default)]
pub(super) struct Compatibility {
    pub directory: OnceLock<PathBuf>,
    pub scan: Mutex<()>,
    status: Mutex<Status>,
}
#[derive(Default)]
struct Status {
    mixer: Option<bool>,
    unsupported: BTreeSet<Feature>,
    previous: Option<Arc<Snapshot>>,
    notice: Option<String>,
    issue: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Feature {
    Performance,
    Joystick,
    Video,
    Mixer,
    UltiSid,
    Address,
    AutoSid,
    Sockets,
}

#[cfg(any(windows, target_os = "linux"))]
impl Compatibility {
    pub(super) fn live_features(&self) -> (Option<bool>, BTreeSet<Feature>) {
        let status = self.status.lock().unwrap();
        (status.mixer, status.unsupported.clone())
    }
    pub(super) fn set_live_features(&self, features: (Option<bool>, BTreeSet<Feature>)) {
        let mut status = self.status.lock().unwrap();
        (status.mixer, status.unsupported) = features;
    }
}

impl Feature {
    fn required(self) -> (&'static str, &'static [&'static str]) {
        let u64 = "U64 Specific Settings";
        match self {
            Self::Performance => (u64, &["Turbo Control", "CPU Speed"]),
            Self::Joystick => (u64, &["Joystick Swapper"]),
            Self::Video => (u64, &["System Mode"]),
            Self::AutoSid => (u64, &[super::sound::AUTO]),
            Self::Mixer => ("Audio Mixer", &[]),
            Self::UltiSid => ("UltiSID Configuration", &[]),
            Self::Address => ("SID Addressing", &[]),
            Self::Sockets => ("SID Sockets Configuration", &[]),
        }
    }
    fn missing(self, current: &Current, categories: &[String]) -> bool {
        let (category, keys) = self.required();
        if !categories.iter().any(|s| s.eq_ignore_ascii_case(category)) {
            return true;
        }
        if keys.is_empty() {
            return false;
        }
        let Some(items) = current.snapshot.settings.get(category) else {
            return false;
        };
        keys.iter().any(|key| !items.contains_key(*key))
    }
}

#[derive(Serialize, Deserialize)]
struct History {
    latest: Snapshot,
    previous: Option<Snapshot>,
}

fn remember(dir: &Path, id: &str, now: &Snapshot) -> Result<(History, Option<String>), String> {
    if now.firmware.trim().is_empty() {
        return Err("Firmware version unavailable. History was left unchanged.".into());
    }
    // A fixed-width key keeps device identifiers out of paths and portable files.
    let path = dir.join(format!("{:x}.json", md5::compute(id.as_bytes())));
    let mut notice = None;
    let previous = match std::fs::File::open(&path) {
        Ok(file) => {
            let mut bytes = vec![];
            file.take(5 * 1024 * 1024)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            let old: History = serde_json::from_slice(&bytes)
                .map_err(|_| "Cannot read firmware history. Existing file preserved.")?;
            old.latest.validate()?;
            if let Some(p) = &old.previous {
                p.validate()?;
            }
            if old.latest.firmware != now.firmware {
                let mut saved = old.latest;
                notice = Some(format!(
                    "Firmware changed from {} to {}. Open C64 → Configuration to review changes.",
                    saved.firmware, now.firmware
                ));
                saved.name = format!("Before firmware {} · {}", now.firmware, saved.created);
                Some(saved)
            } else {
                old.previous
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let history = History {
        latest: now.clone(),
        previous,
    };
    let bytes = serde_json::to_vec(&history).map_err(|e| e.to_string())?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("Firmware history too large.".into());
    }
    crate::safe_write::write_staged(&path, true, |f, _| {
        f.write_all(&bytes)?;
        f.sync_all()
    })
    .map_err(|e| e.to_string())?;
    Ok((history, notice))
}

impl UltimateClient {
    /// Start once per connection. Never hold the media command lock during discovery.
    pub fn watch_firmware(self: &Arc<Self>, dir: PathBuf, wake: impl FnOnce() + Send + 'static) {
        if self.compatibility.directory.set(dir).is_err() {
            return;
        }
        let client = self.clone();
        std::thread::spawn(move || {
            if let Err(e) = client.read_configuration() {
                client.compatibility.status.lock().unwrap().issue =
                    Some(format!("Firmware discovery failed. {e}"));
            }
            wake();
        });
    }

    pub(super) fn observe(
        &self,
        current: &Current,
        categories: &[String],
        unique_id: Option<&str>,
        complete: bool,
    ) {
        use Feature::*;
        let unsupported = [
            Performance,
            Joystick,
            Video,
            Mixer,
            UltiSid,
            Address,
            AutoSid,
            Sockets,
        ]
        .into_iter()
        .filter(|f| f.missing(current, categories))
        .collect();
        if !complete {
            let mut status = self.compatibility.status.lock().unwrap();
            status.mixer=None;
            status.unsupported = unsupported;
            status.issue=Some("Some firmware categories could not be read. History has not been replaced. Refresh to retry.".into());
            return;
        }
        let mut issue = None;
        let mut previous = None;
        let mut notice = None;
        if let Some(dir) = self.compatibility.directory.get() {
            let id = match unique_id
                .map(str::trim)
                .filter(|id| !id.is_empty() && *id != "0")
            {
                Some(id) => format!("id:{id}"),
                None => format!("endpoint:{}:{}", self.base, current.snapshot.product),
            };
            match remember(dir, &id, &current.snapshot) {
                Ok((history, message)) => {
                    previous = history.previous.map(Arc::new);
                    notice = message;
                }
                Err(e) => issue = Some(format!("Firmware history unavailable. {e}")),
            }
        }
        let mut status = self.compatibility.status.lock().unwrap();
        status.mixer=Some(!Feature::Mixer.missing(current,categories));
        status.unsupported = unsupported;
        status.issue = issue;
        status.previous = previous;
        if notice.is_some() {
            status.notice = notice;
        }
    }

    pub fn mixer_reported(&self)->Option<bool> {
        self.compatibility.status.lock().unwrap().mixer
    }

    /// Information needs only the category names, never a settings export.
    pub fn refresh_mixer_evidence(&self) {
        let observed = self.get::<serde_json::Value>("configs").ok().and_then(|report|{
            let groups=report.get("categories")?.as_array()?;
            if groups.is_empty() || groups.iter().any(|s|s.as_str().is_none_or(|name|name.trim().is_empty())){return None}
            Some(groups.iter().any(|s|s.as_str().is_some_and(|name|name.eq_ignore_ascii_case("Audio Mixer"))))
        });
        self.compatibility.status.lock().unwrap().mixer=observed;
    }

    pub fn unsupported(&self, feature: Feature) -> Option<&'static str> {
        self.compatibility.status.lock().unwrap().unsupported.contains(&feature)
            .then_some("This firmware does not report the required settings. Refresh in C64 → Configuration after an update.")
    }
    pub fn firmware_notice(&self) -> Option<String> {
        self.compatibility.status.lock().unwrap().notice.take()
    }
    pub fn firmware_issue(&self) -> Option<String> {
        self.compatibility.status.lock().unwrap().issue.clone()
    }
    pub fn previous_firmware(&self) -> Option<Arc<Snapshot>> {
        self.compatibility.status.lock().unwrap().previous.clone()
    }
}

/// Unambiguous spelling changes only. Never match different units or port numbers.
fn spelling(key: &str) -> String {
    key.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-'))
        .flat_map(char::to_lowercase)
        .collect()
}

impl Current {
    pub fn renamed_settings(&self, old: &Snapshot) -> Vec<(String, String, String)> {
        let mut found = Vec::new();
        for (cat, items) in &old.settings {
            let Some(current) = self.snapshot.settings.get(cat) else {
                continue;
            };
            let mut index = std::collections::BTreeMap::new();
            for name in current.keys() {
                index
                    .entry(spelling(name))
                    .or_insert_with(Vec::new)
                    .push(name);
            }
            let mut seen = BTreeSet::new();
            let mut ambiguous = BTreeSet::new();
            for name in items.keys() {
                if !seen.insert(spelling(name)) {
                    ambiguous.insert(spelling(name));
                }
            }
            for (name, value) in items {
                if current.contains_key(name) {
                    continue;
                }
                let k = spelling(name);
                if k.is_empty() || ambiguous.contains(&k) {
                    continue;
                }
                if let Some([next]) = index.get(&k).map(Vec::as_slice)
                    && !items.contains_key(*next)
                    && self.accepts(cat, next, value)
                {
                    found.push((cat.clone(), name.clone(), (*next).clone()));
                }
            }
        }
        found
    }

    pub fn migrated_copy(&self, old: &Snapshot) -> Snapshot {
        let mut copy = old.clone();
        for (cat, key, next) in self.renamed_settings(old) {
            if let Some(items) = copy.settings.get_mut(&cat)
                && let Some(value) = items.remove(&key)
            {
                items.insert(next, value);
            }
        }
        copy.name = format!(
            "{} (migrated)",
            old.name.chars().take(80).collect::<String>()
        );
        copy
    }
}
