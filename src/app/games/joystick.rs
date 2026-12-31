//! Per-library-title hardware preferences. PC input bindings are independent.
use super::*;
use monkey_commander_infra::ultimate::JoystickSetting;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::app) enum Mode {
    Normal,
    Swapped,
}

impl Mode {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Swapped => "Swapped",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        match name {
            "Normal" => Some(Self::Normal),
            "Swapped" => Some(Self::Swapped),
            _ => None,
        }
    }
}

pub(super) fn choices(ui: &mut Ui, mode: &mut Option<Mode>) -> bool {
    let mut changed = false;
    for choice in [None, Some(Mode::Normal), Some(Mode::Swapped)] {
        if ui
            .selectable_value(mode, choice, choice.map_or("Learn on launch", Mode::name))
            .clicked()
        {
            changed = true;
            ui.close();
        }
    }
    ui.small("Shared by all versions. Swapping ports while playing updates this preference.");
    changed
}

pub(super) fn selector(ui: &mut Ui, mode: &mut Option<Mode>) -> bool {
    let label = mode.map_or("Auto", Mode::name);
    let (r, response) = ui.allocate_exact_size(vec2(106., 30.), Sense::click());
    let popup = egui::Popup::menu(&response);
    let selected = popup.is_open() || *mode == Some(Mode::Swapped);
    let ink = if selected {
        BLUE()
    } else {
        ui.visuals().text_color()
    };
    let fill = if selected {
        BLUE_SOFT()
    } else if response.hovered() {
        TRACK()
    } else {
        INPUT_BG()
    };
    let p = ui.painter();
    p.rect_filled(r, 6., fill);
    let at = |x| pos2(r.left() + x, r.center().y);
    icons::glyph(
        p,
        Rect::from_center_size(at(15.), vec2(16., 16.)),
        Glyph::Joystick,
        ink,
    );
    p.text(at(26.), Align2::LEFT_CENTER, label, regular(12.), ink);
    icons::glyph(
        p,
        Rect::from_center_size(at(96.), vec2(11., 11.)),
        Glyph::ChevronDown,
        ink,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Joystick ports · {label}"),
        )
    });
    if !popup.is_open() {
        response.on_hover_text(if mode.is_some() {
            "Saved joystick ports · Click to change"
        } else {
            "Joystick ports · Learn the Ultimate’s setting on launch"
        });
    }
    popup
        .show(|ui| {
            ui.set_width(210.);
            ui.strong("Joystick ports");
            choices(ui, mode)
        })
        .is_some_and(|r| r.inner)
}

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::app) struct Preference {
    pub(super) key: String,
    pub(super) mode: Option<Mode>,
}

pub(in crate::app) enum Event {
    Started(String, Result<Option<Mode>, String>),
    Changed(&'static str),
}

impl Preference {
    #[cfg(test)]
    pub(in crate::app) fn test_swapped() -> Self {
        Self {
            key: "test".into(),
            mode: Some(Mode::Swapped),
        }
    }

    // Never replace a WASD configuration or guess when the device cannot report its mode.
    fn reconcile(
        &self,
        current: JoystickSetting,
        change: impl FnOnce(&str) -> Result<String, String>,
    ) -> Result<Option<Mode>, String> {
        let Some(actual) = Mode::parse(&current.current) else {
            return Ok(None);
        };
        let Some(wanted) = self.mode else {
            return Ok(Some(actual));
        };
        if wanted != actual {
            if !current.values.iter().any(|value| value == wanted.name()) {
                return Err(format!("{} unavailable", wanted.name()));
            }
            let readback = change(wanted.name())?;
            if readback != wanted.name() {
                return Err(format!(
                    "Expected {}, Ultimate reports {readback}",
                    wanted.name()
                ));
            }
        }
        Ok(Some(wanted))
    }

    pub(in crate::app) fn apply(self, target: &UltimateTarget) -> Event {
        let client = &target.client;
        let result = client.joystick_mode().and_then(|current| {
            self.reconcile(current, |mode| {
                client.set_joystick_mode(mode)?;
                Ok(client.joystick_mode()?.current)
            })
        });
        Event::Started(self.key, result)
    }
}

impl Library {
    pub(super) fn port_preference(&self, i: usize) -> Preference {
        let key = self.index.title(i).key.clone();
        Preference {
            mode: self.db.joystick_ports.get(&key).copied(),
            key,
        }
    }

    pub(in crate::app) fn refresh_ports(&self, ports: &mut Preference) {
        ports.mode = self.db.joystick_ports.get(&ports.key).copied();
    }

    pub(in crate::app) fn port_event(
        &mut self,
        target: &UltimateTarget,
        event: Event,
    ) -> Result<(), String> {
        let host = states::device(target);
        let (key, mode) = match event {
            Event::Started(key, result) => {
                self.playing.insert(host, key.clone());
                (
                    key,
                    result.map_err(|e| format!("Joystick ports unchanged or unverified · {e}"))?,
                )
            }
            Event::Changed(name) => {
                let Some(key) = self.playing.get(&host) else {
                    return Ok(());
                };
                (key.clone(), Mode::parse(name))
            }
        };
        let Some(mode) = mode else { return Ok(()) };
        self.set_ports(key, Some(mode))
    }

    // A port preference cannot affect title grouping or save discovery. Persist
    // directly so the current previews remain available during the change.
    pub(super) fn set_ports(&mut self, key: String, mode: Option<Mode>) -> Result<(), String> {
        if self.db.joystick_ports.get(&key).copied() == mode {
            return Ok(());
        }
        let previous = if let Some(value) = mode {
            self.db.joystick_ports.insert(key.clone(), value)
        } else {
            self.db.joystick_ports.remove(&key)
        };
        if let Some(path) = &self.path
            && let Err(e) = self.db.save(path)
        {
            if let Some(value) = previous {
                self.db.joystick_ports.insert(key, value);
            } else {
                self.db.joystick_ports.remove(&key);
            }
            return Err(format!("Could not save joystick preference · {e}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_domain::remote::{Protocol, Site};
    use monkey_commander_infra::ultimate::UltimateClient;

    #[test]
    fn joystick_verifies_changes_and_preserves_special_modes() {
        let setting = |s: &str| JoystickSetting {
            current: s.into(),
            values: vec!["Normal".into(), "Swapped".into()],
        };
        let mut pref = Preference {
            key: "game".into(),
            mode: None,
        };
        assert_eq!(
            pref.reconcile(setting("Normal"), |_| panic!()).unwrap(),
            Some(Mode::Normal)
        );
        pref.mode = Some(Mode::Swapped);
        assert_eq!(
            pref.reconcile(setting("Normal"), |requested| Ok(requested.into()))
                .unwrap(),
            Some(Mode::Swapped)
        );
        assert_eq!(
            pref.reconcile(setting("Swapped"), |_| panic!()).unwrap(),
            Some(Mode::Swapped)
        );
        assert_eq!(
            pref.reconcile(setting("WASD Port 1"), |_| panic!())
                .unwrap(),
            None
        );
        assert!(
            pref.reconcile(setting("Normal"), |_| Ok("Normal".into()))
                .is_err()
        );
        let mut unsupported = setting("Normal");
        unsupported.values.pop();
        assert!(pref.reconcile(unsupported, |_| panic!()).is_err());
    }

    #[test]
    fn joystick_follows_title_across_versions_and_only_learns_from_active_device() {
        let target = |host: &str| UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse(Protocol::Ftp, &format!("anonymous@{host}")).unwrap(),
            name: host.into(),
            http_port: 80,
            client: Arc::new(UltimateClient::new(host, 80, "").unwrap()),
        };
        let a = target("one");
        let b = target("two");
        let mut library = Library::default();
        library.db.games = ["Game.prg", "Game.crt", "Other.prg"]
            .into_iter()
            .flat_map(|p| group(vec![p.into()]))
            .collect();
        library.rebuild();
        let mut pref = library.port_preference(0);
        library
            .port_event(&a, Event::Started(pref.key.clone(), Ok(Some(Mode::Normal))))
            .unwrap();
        library.port_event(&b, Event::Changed("Swapped")).unwrap();
        assert_eq!(library.port_preference(0).mode, Some(Mode::Normal));
        library.port_event(&a, Event::Changed("Swapped")).unwrap();
        library.refresh_ports(&mut pref);
        assert_eq!(pref.mode, Some(Mode::Swapped));
        library.end_game(&a);
        library.port_event(&a, Event::Changed("Normal")).unwrap();
        let json = serde_json::to_vec(&library.db).unwrap();
        library.db = serde_json::from_slice(&json).unwrap();
        assert_eq!(library.port_preference(1).mode, Some(Mode::Swapped));
        assert_eq!(
            library
                .launch_info(Some(Path::new("Game.prg")), None)
                .ports
                .unwrap()
                .mode,
            Some(Mode::Swapped)
        );
        assert_eq!(library.port_preference(2).mode, None);
    }
}
