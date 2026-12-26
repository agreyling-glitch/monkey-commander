use super::{JoystickSource, LiveCapture, LivePicture, Playback, Settings};
use monkey_commander_infra::ultimate::configuration::Local;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Preferences {
    pub picture: LivePicture,
    pub audio: Playback,
    pub ports: [JoystickSource; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Profile {
    pub label: String,
    pub endpoint: String,
    pub prefs: Preferences,
    pub window: Option<Placement>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Profiles(pub BTreeMap<String, Profile>);

#[derive(serde::Serialize, serde::Deserialize)]
struct Record {
    key: String,
    label: String,
    endpoint: String,
    window: Option<Placement>,
    values: Local,
}

impl Profiles {
    pub fn key(&self, endpoint: &str, id: Option<&str>) -> String {
        if let Some(id) = id {
            return format!("id:{id}");
        }
        // While discovery is pending, reuse an unambiguous last known address.
        let mut matches = self.0.iter().filter(|(_, p)| p.endpoint == endpoint);
        if let Some((key, _)) = matches.next()
            && matches.next().is_none()
        {
            return key.clone();
        }
        endpoint.to_owned()
    }

    pub fn resolve(
        &mut self,
        endpoint: &str,
        id: Option<&str>,
        label: &str,
        defaults: Preferences,
    ) -> (String, bool) {
        let key = self.key(endpoint, id);
        let mut changed = false;
        if id.is_some()
            && let Some(fallback) = self.0.remove(endpoint)
        {
            self.0.entry(key.clone()).or_insert(fallback);
            changed = true;
        }
        // Merely opening a viewer inherits defaults. Its first settled window
        // bounds or control change will persist the new record.
        let profile = self.0.entry(key.clone()).or_insert_with(|| Profile {
            label: label.to_owned(),
            endpoint: endpoint.to_owned(),
            prefs: defaults,
            window: None,
        });
        if profile.endpoint != endpoint || profile.label != label {
            profile.endpoint = endpoint.to_owned();
            profile.label = label.to_owned();
            changed = true;
        }
        (key, changed)
    }

    pub(super) fn write(&self, out: &mut String) {
        for (key, p) in &self.0 {
            let mut values = Settings::profile_values(p.prefs, &LiveCapture::default());
            values.remove("live_recording");
            values.remove("live_lossless_audio");
            let record = Record {
                key: key.clone(),
                label: p.label.clone(),
                endpoint: p.endpoint.clone(),
                window: p.window,
                values,
            };
            out.push_str("live_device\t");
            out.push_str(&serde_json::to_string(&record).unwrap());
            out.push('\n');
        }
    }

    pub(super) fn read(&mut self, line: &str) {
        let Ok(r) = serde_json::from_str::<Record>(line) else {
            return;
        };
        if !r.endpoint.starts_with("endpoint:")
            || !(r.key == r.endpoint || r.key.starts_with("id:"))
        {
            return;
        }
        // Use the same validation and ranges as imported configuration profiles.
        let mut decoded = Settings::default();
        if decoded.apply_live_profile(&r.values).is_err() {
            return;
        }
        let window = r
            .window
            .filter(|w| (360..=32768).contains(&w.width) && (280..=32768).contains(&w.height));
        self.0.insert(
            r.key,
            Profile {
                label: r.label,
                endpoint: r.endpoint,
                prefs: decoded.live_defaults(),
                window,
            },
        );
    }
}

impl Settings {
    pub(crate) fn live_defaults(&self) -> Preferences {
        Preferences {
            picture: self.live_picture,
            audio: self.live_audio,
            ports: self.live_joysticks,
        }
    }

    pub(crate) fn apply_device_profile(
        &mut self,
        key: &str,
        values: &Local,
    ) -> Result<Preferences, String> {
        let profile = self
            .live_profiles
            .0
            .get_mut(key)
            .ok_or("Missing C64 profile")?;
        let prefs = profile.prefs;
        let mut decoded = Settings {
            live_picture: prefs.picture,
            live_audio: prefs.audio,
            live_joysticks: prefs.ports,
            live_capture: self.live_capture.clone(),
            ..Default::default()
        };
        decoded.apply_live_profile(values)?;
        profile.prefs = decoded.live_defaults();
        self.live_capture = decoded.live_capture;
        Ok(profile.prefs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_profiles_preserve_legacy_defaults_and_follow_hardware() {
        let mut s = Settings::from_text("live_audio\t55\t10\t0\t0\t0\nlive_hide_border\t1\n");
        let defaults = s.live_defaults();
        assert_eq!(defaults.audio.volume, 55);
        assert!(defaults.picture.hide_border);
        let (a, _) = s
            .live_profiles
            .resolve("endpoint:a:80", None, "Goldie", defaults);
        let p = s.live_profiles.0.get_mut(&a).unwrap();
        p.prefs.audio.volume = 27;
        p.prefs.picture.crt = true;
        p.prefs.ports[1] = JoystickSource::Pad(2);
        p.window = Some(Placement {
            x: -900,
            y: 50,
            width: 720,
            height: 600,
        });
        let first = p.clone();
        let (a, _) = s
            .live_profiles
            .resolve("endpoint:a:80", Some("123"), "Goldie", defaults);
        assert_eq!(s.live_profiles.0.len(), 1);
        assert_eq!(s.live_profiles.key("endpoint:a:80", None), a);
        let (b, _) = s
            .live_profiles
            .resolve("endpoint:b:80", Some("456"), "Desk", defaults);
        assert_eq!(s.live_profiles.0[&b].prefs, defaults);
        let mut s = Settings::from_text(&s.to_text());
        assert_eq!(s.live_profiles.0[&a], first);
        let (moved, _) = s
            .live_profiles
            .resolve("endpoint:c:80", Some("123"), "Goldie", defaults);
        assert_eq!(a, moved);
        assert_eq!(s.live_profiles.0[&a].prefs, first.prefs);
        assert_eq!(s.live_profiles.0[&a].window, first.window);
        let update = Local::from([
            ("live_audio".into(), "12\t0\t1\t0\t0".into()),
            ("live_lossless_audio".into(), "1".into()),
        ]);
        let prefs = s.apply_device_profile(&b, &update).unwrap();
        assert_eq!(prefs.audio.volume, 12);
        assert!(s.live_capture.lossless_audio);
        assert_eq!(s.live_profiles.0[&a].prefs, first.prefs);
        assert_eq!(s.live_defaults(), defaults);
        assert!(
            s.apply_device_profile(&b, &Local::from([("live_audio".into(), "bad".into())]))
                .is_err()
        );
        assert_eq!(s.live_profiles.0[&b].prefs, prefs);
    }
}
