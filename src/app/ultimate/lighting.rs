use super::*;
use monkey_commander_infra::ultimate::{
    configuration::Values,
    lighting::{FIELDS, Lighting, ZONES, accepts},
};
use serde_json::Value;
use std::time::{Duration, Instant};

enum Job {
    Read,
    Apply(Values),
    Flash,
}
enum Confirm {
    Flash,
    Replace(String),
    Delete(String),
}

pub(in crate::app) struct Panel {
    target: UltimateTarget,
    state: Lighting,
    draft: Values,
    pending: Option<Receiver<Result<Lighting, String>>>,
    preview: bool,
    changed: Instant,
    linked: bool,
    focus: bool,
    name: String,
    message: String,
    confirm: Option<Confirm>,
    previous: Values,
}

impl MonkeyCommanderApp {
    pub(super) fn open_lighting(&mut self, target: UltimateTarget) {
        if let Some(p) = &mut self.ultimate_lighting {
            p.focus = true;
            if !Arc::ptr_eq(&p.target.client, &target.client) {
                self.toast("Close the other Lighting window first.", true);
            }
            return;
        }
        let mut p = Panel {
            target,
            state: Lighting::default(),
            draft: Values::new(),
            pending: None,
            preview: false,
            changed: Instant::now(),
            linked: false,
            focus: true,
            name: String::new(),
            message: String::new(),
            confirm: None,
            previous: Values::new(),
        };
        p.start(Job::Read);
        self.ultimate_lighting = Some(p);
    }

    pub(in crate::app) fn lighting_ui(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.ultimate_lighting.take() else {
            return;
        };
        if !self
            .ultimate_sessions
            .iter()
            .any(|s| Arc::ptr_eq(&s.client, &p.target.client))
        {
            return;
        }
        p.poll(ctx);
        let title = format!("Lighting — {}", target_label(&p.target));
        let mut keep = true;
        let size = vec2(780., 584.);
        if ctx.embed_viewports() {
            egui::Window::new(title)
                .open(&mut keep)
                .collapsible(false)
                .default_size(size)
                .show_with_grip(ctx, |ui| p.show(ui, &mut self.games));
        } else {
            let builder = egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size(size)
                .with_min_inner_size(vec2(400., 350.))
                .with_visible(!crate::tray::window_hidden());
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("ultimate-lighting"),
                builder,
                |ui, _| {
                    if ui.input(|i| i.viewport().close_requested()) {
                        if p.pending.is_some() {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::CancelClose)
                        } else {
                            keep = false;
                            return;
                        }
                    }
                    if std::mem::take(&mut p.focus) {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    resizable_viewport(ui, |ui| p.show(ui, &mut self.games));
                },
            );
        }
        if keep || p.pending.is_some() {
            self.ultimate_lighting = Some(p)
        }
    }
}

impl Panel {
    fn start(&mut self, job: Job) {
        let client = self.target.client.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.message = match job {
            Job::Read => "Reading lighting…",
            Job::Apply(_) => "Applying lighting…",
            Job::Flash => "Saving configuration…",
        }
        .into();
        std::thread::spawn(move || {
            let result = match job {
                Job::Read => client.lighting(),
                Job::Apply(v) => client.apply_lighting(&v),
                Job::Flash => client
                    .save_configuration_to_flash()
                    .and_then(|_| client.lighting()),
            };
            let _ = tx.send(result);
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else { return };
        let reply = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
                return;
            }
            Err(_) => Err("Lighting worker stopped.".into()),
        };
        self.pending = None;
        match reply {
            Ok(state) => {
                self.draft = state.current.clone();
                self.state = state;
                self.message = "Up to date".into();
            }
            Err(e) => {
                self.preview = false;
                self.state = Lighting::default();
                self.draft.clear();
                self.message = format!("{e} · Refresh to retry.");
            }
        }
    }

    fn preset_bar(&mut self, ui: &mut Ui, games: &mut games::Library) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("Presets");
            let presets = &games.lighting_presets().names;
            egui::ComboBox::from_id_salt("lighting-presets")
                .selected_text("Load preset")
                .show_ui(ui, |ui| {
                    if presets.is_empty() {
                        ui.weak("No saved presets");
                    }
                    for (name, v) in presets {
                        if ui.selectable_label(false, name).clicked() {
                            match self.state.validate(v) {
                                Err(e) => self.message = e,
                                Ok(()) => {
                                    self.draft = self.state.current.clone();
                                    for (zone, fields) in v {
                                        if let Some(d) = self.draft.get_mut(zone) {
                                            d.extend(fields.clone());
                                        }
                                    }
                                    self.name = name.clone();
                                    self.message = "Preset loaded".into();
                                }
                            }
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .desired_width(145.)
                    .char_limit(48)
                    .hint_text("Preset name"),
            );
            let name = self.name.trim().to_owned();
            let exists = presets.contains_key(&name);
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new("Save preset"))
                .clicked()
            {
                if exists {
                    self.confirm = Some(Confirm::Replace(name.clone()))
                } else {
                    self.save(games, name.clone());
                }
            }
            if ui
                .add_enabled(exists, egui::Button::new("Delete…"))
                .clicked()
            {
                self.confirm = Some(Confirm::Delete(name))
            }
        });
    }

    fn save(&mut self, games: &mut games::Library, name: String) {
        self.message = games
            .edit_lighting(|p| {
                p.names.insert(name, self.draft.clone());
            })
            .map_or_else(|e| e, |_| "Preset saved on this PC".into());
    }

    fn confirm(&mut self, ui: &mut Ui, games: &mut games::Library) {
        let Some(action) = self.confirm.take() else {
            return;
        };
        ui.label(match &action {
            Confirm::Flash => {
                "Save ALL current Ultimate settings to flash, including changes outside Lighting?"
                    .into()
            }
            Confirm::Replace(name) => format!("Replace “{name}” for all linked games?"),
            Confirm::Delete(name) => format!("Delete “{name}” and remove its game links?"),
        });
        ui.horizontal(|ui| {
            if ui.button("Confirm").clicked() {
                match action {
                    Confirm::Flash => self.start(Job::Flash),
                    Confirm::Replace(name) => self.save(games, name),
                    Confirm::Delete(name) => {
                        self.message = games
                            .delete_lighting(&name)
                            .map_or_else(|e| e, |_| "Preset deleted".into());
                    }
                }
            } else if !ui.button("Cancel").clicked() {
                self.confirm = Some(action)
            }
        });
    }

    fn show(&mut self, ui: &mut Ui, games: &mut games::Library) {
        egui::ScrollArea::vertical().show(ui, |ui| self.controls(ui, games));
        if self.pending.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
    }

    fn controls(&mut self, ui: &mut Ui, games: &mut games::Library) {
        if self.confirm.is_some() {
            self.confirm(ui, games);
            return;
        }
        let busy = self.pending.is_some();
        ui.horizontal_wrapped(|ui| {
            if busy {
                ui.spinner();
            }
            if ui
                .add_enabled(!busy, egui::Button::new("Refresh"))
                .on_hover_text("Discard pending edits and read both zones")
                .clicked()
            {
                self.previous.clear();
                self.start(Job::Read);
            }
            ui.label(&self.message);
        });
        if self.draft.is_empty() {
            return;
        }
        ui.separator();
        if self.pending.is_some() {
            ui.disable();
        }
        let before = self.draft.clone();
        let off = self.state.lights_off();
        self.preset_bar(ui, games);
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.draft.len() > 1, |ui| {
                ui.checkbox(&mut self.linked, "Link zones")
                    .on_hover_text("Copy compatible edits to the other zone");
            });
            ui.checkbox(&mut self.preview, "Live preview")
                .on_hover_text("Apply edits automatically. Closing the window keeps them active.");
            let restore = !self.previous.is_empty()
                && off.iter().all(|(zone, settings)| {
                    settings.iter().all(|(key, value)| {
                        self.draft.get(zone).and_then(|m| m.get(key)) == Some(value)
                    })
                });
            if ui
                .add_enabled(
                    !off.is_empty(),
                    egui::Button::new(if restore {
                        "Restore lights"
                    } else {
                        "Lights off"
                    }),
                )
                .on_disabled_hover_text(if busy {
                    "Wait for the current lighting request to finish."
                } else {
                    "This firmware offers no writable Off or Auto SID switch."
                })
                .on_hover_text(if restore {
                    "Restore the previous effect and Auto SID settings for each zone."
                } else {
                    "Turn off effects and disable Auto SID for both lighting zones."
                })
                .clicked()
            {
                if restore {
                    set_lights(&mut self.draft, std::mem::take(&mut self.previous));
                } else {
                    self.previous = set_lights(&mut self.draft, off.clone());
                }
            }
            if ui
                .button("Defaults")
                .on_hover_text("Load firmware defaults for lighting only")
                .clicked()
            {
                for (zone, fields) in &mut self.draft {
                    for (k, v) in fields {
                        let s = &self.state.specs[zone][k];
                        if accepts(s, &s["default"]) {
                            *v = s["default"].clone();
                        }
                    }
                }
            }
        });
        ui.add_space(6.);
        let mut edit = None;
        let zones: Vec<_> = ZONES
            .into_iter()
            .filter(|z| self.draft.contains_key(*z))
            .collect();
        let mut draw = |ui: &mut Ui, zone: &str| {
            ui.push_id(zone, |ui| {
                if let Some((k, v)) = zone_ui(ui, zone, &self.state.specs, &self.draft) {
                    edit = Some((zone.to_owned(), k, v));
                }
            });
        };
        if ui.available_width() > 680. && zones.len() == 2 {
            ui.columns(2, |cols| {
                draw(&mut cols[0], zones[0]);
                draw(&mut cols[1], zones[1]);
            });
        } else {
            for z in zones {
                draw(ui, z);
            }
        }
        if let Some((zone, k, v)) = edit {
            for (z, fields) in &mut self.draft {
                if (self.linked || z == &zone)
                    && let Some(s) = self.state.specs[z].get(k)
                {
                    let value = linked_value(s, &v);
                    if let Some(value) = value {
                        if k == "LedStrip Mode"
                            && value == "Off"
                            && let Some(settings) = off.get(z)
                        {
                            fields.extend(settings.clone());
                        }
                        fields.insert(k.into(), value);
                    } else {
                        self.message =
                            format!("{z} does not support that choice. Only one zone changed.");
                    }
                }
            }
        }
        if self.draft != before {
            self.changed = Instant::now();
        }
        let dirty = self.state.current != self.draft;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let apply = ui.add_enabled(dirty, egui::Button::new("Apply")).clicked();
            if ui
                .add_enabled(!dirty, egui::Button::new("Save to flash…"))
                .clicked()
            {
                self.confirm = Some(Confirm::Flash);
            }
            if dirty {
                ui.weak("Pending changes");
            } else {
                ui.weak("Flash saves all device settings.");
            }
            if self.pending.is_none() && self.confirm.is_none() && dirty {
                let wait = Duration::from_millis(350).saturating_sub(self.changed.elapsed());
                if apply || (self.preview && wait.is_zero()) {
                    match self.state.changes(&self.draft) {
                        Ok(v) => self.start(Job::Apply(v)),
                        Err(e) => self.message = e,
                    }
                } else if self.preview {
                    ui.ctx().request_repaint_after(wait);
                }
            }
        });
    }
}

// Remember only what the button changed, so later brightness and colour edits survive.
fn set_lights(draft: &mut Values, changes: Values) -> Values {
    let mut previous = Values::new();
    for (zone, settings) in changes {
        if let Some(fields) = draft.get_mut(&zone) {
            for (key, value) in settings {
                if let Some(current) = fields.get_mut(&key)
                    && *current != value
                {
                    previous
                        .entry(zone.clone())
                        .or_default()
                        .insert(key, std::mem::replace(current, value));
                }
            }
        }
    }
    previous
}

fn linked_value(spec: &Value, v: &Value) -> Option<Value> {
    if accepts(spec, v) {
        return Some(v.clone());
    }
    let single = match v.as_str()? {
        "SingleColor" => "Single Color",
        "Single Color" => "SingleColor",
        _ => return None,
    };
    let other = Value::from(single);
    accepts(spec, &other).then_some(other)
}

fn zone_ui(
    ui: &mut Ui,
    zone: &str,
    specs: &Values,
    draft: &Values,
) -> Option<(&'static str, Value)> {
    let mut edit = None;
    egui::Frame::group(ui.style())
        .inner_margin(12)
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading(if zone == ZONES[0] {
                "Case LEDs"
            } else {
                "Keyboard"
            });
            ui.add_space(5.);
            egui::Grid::new(("fields", zone))
                .spacing(vec2(12., 8.))
                .show(ui, |ui| {
                    for (key, label) in FIELDS {
                        let Some(spec) = specs[zone].get(key) else {
                            continue;
                        };
                        let current = &draft[zone][key];
                        ui.label(label);
                        if let Some(mut n) = current.as_i64() {
                            let range =
                                spec["min"].as_i64().unwrap()..=spec["max"].as_i64().unwrap();
                            if ui.add(egui::Slider::new(&mut n, range)).changed() {
                                edit = Some((key, n.into()));
                            }
                        } else if let Some(options) = spec["values"].as_array() {
                            egui::ComboBox::from_id_salt((zone, key))
                                .width(178.)
                                .selected_text(current.as_str().unwrap_or_default())
                                .show_ui(ui, |ui| {
                                    for v in options {
                                        if let Some(text) = v.as_str()
                                            && ui.selectable_label(v == current, text).clicked()
                                        {
                                            edit = Some((key, v.clone()));
                                        }
                                    }
                                });
                        }
                        ui.end_row();
                    }
                });
            if let Some(choices) = specs[zone]
                .get("Fixed Color")
                .and_then(|s| s["values"].as_array())
            {
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4., 5.);
                    for v in choices {
                        let Some(name) = v.as_str() else { continue };
                        let Some(colour) = swatch(name) else { continue };
                        let selected = v == &draft[zone]["Fixed Color"];
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(21., 21.), Sense::click());
                        let response = response.on_hover_text(name);
                        if selected || response.hovered() {
                            ui.painter().circle_stroke(
                                rect.center(),
                                10.,
                                egui::Stroke::new(1.5, ui.visuals().text_color()),
                            );
                        }
                        ui.painter().circle_filled(rect.center(), 8., colour);
                        if response.clicked() {
                            edit = Some(("Fixed Color", v.clone()));
                        }
                    }
                });
                ui.weak("Choose Fixed Color to see this colour.");
            }
        });
    edit
}

// Approximate PC swatches for the firmware's named palette.
fn swatch(name: &str) -> Option<Color32> {
    let rgb: u32 = match name {
        "Red" => 0xff0000,
        "Scarlet" => 0xff4000,
        "Orange" => 0xff8000,
        "Amber" => 0xffbf00,
        "Yellow" => 0xffff00,
        "Lemon-Lime" => 0xbfff00,
        "Chartreuse" => 0x80ff00,
        "Lime" => 0x40ff00,
        "Green" => 0x00ff00,
        "Jade" => 0x00ff40,
        "Spring Green" => 0x00ff80,
        "Aquamarine" => 0x00ffbf,
        "Cyan" => 0x00ffff,
        "Deep Sky Blue" => 0x00bfff,
        "Azure" => 0x0080ff,
        "Royal Blue" => 0x0040ff,
        "Blue" => 0x0000ff,
        "Indigo" => 0x4000ff,
        "Violet" => 0x8000ff,
        "Purple" => 0xbf00ff,
        "Magenta" => 0xff00ff,
        "Fuchsia" => 0xff00bf,
        "Rose" => 0xff0080,
        "Cerise" => 0xff0040,
        "White" => 0xffffff,
        _ => return None,
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    Some(Color32::from_rgb(r, g, b))
}

#[test]
fn lights_off_suppresses_auto_sid_even_when_the_effect_is_already_off() {
    use serde_json::json;
    let [case, keyboard] = ZONES;
    let effect = "LedStrip Mode";
    let auto = "LedStrip Auto SID Mode";
    let mut state = Lighting::default();
    for (zone, mode) in [(case, "Off"), (keyboard, "Rainbow")] {
        let specs = state.specs.entry(zone.into()).or_default();
        specs.insert(effect.into(), json!({"values": ["Off", "Rainbow"]}));
        specs.insert(auto.into(), json!({"values": ["Enabled", "Disabled"]}));
        let fields = state.current.entry(zone.into()).or_default();
        fields.insert(effect.into(), json!(mode));
        fields.insert(auto.into(), json!("Enabled"));
    }
    let mut draft = state.current.clone();
    let previous = set_lights(&mut draft, state.lights_off());
    for zone in ZONES {
        assert_eq!(draft[zone][effect], "Off");
        assert_eq!(draft[zone][auto], "Disabled");
    }
    assert_eq!(state.changes(&draft).unwrap()[case].len(), 1);
    draft
        .get_mut(case)
        .unwrap()
        .insert("Strip Intensity".into(), json!(7));
    set_lights(&mut draft, previous);
    assert_eq!(draft[case]["Strip Intensity"], 7);
    assert_eq!(draft[case][effect], "Off");
    assert_eq!(draft[case][auto], "Enabled");
    assert_eq!(draft[keyboard], state.current[keyboard]);
}

#[test]
fn lights_off_ignores_unavailable_auto_sid_settings() {
    let mut state = Lighting::default();
    for zone in ZONES {
        state.specs.entry(zone.into()).or_default().insert(
            "LedStrip Mode".into(),
            serde_json::json!({"values":["Off","Rainbow"]}),
        );
    }
    state.specs.get_mut(ZONES[0]).unwrap().insert(
        "LedStrip Auto SID Mode".into(),
        serde_json::json!({"values":["Enabled"]}),
    );
    let off = state.lights_off();
    state.validate(&off).unwrap();
    for zone in ZONES {
        assert_eq!(off[zone].len(), 1);
        assert_eq!(off[zone]["LedStrip Mode"], "Off");
    }
}

#[test]
fn lighting_link_respects_different_pattern_lists() {
    let keys = serde_json::json!({"values":["Single Color","Circular","Outward"]});
    assert_eq!(
        linked_value(&keys, &Value::from("SingleColor")),
        Some(Value::from("Single Color"))
    );
    assert_eq!(linked_value(&keys, &Value::from("Serpentine")), None);
    assert_eq!(
        linked_value(&keys, &Value::from("Outward")),
        Some(Value::from("Outward"))
    );
}
