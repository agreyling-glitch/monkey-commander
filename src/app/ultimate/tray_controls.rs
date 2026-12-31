//! Snapshot the session identities for the Windows notification area. The tray
//! never needs to lock the application or run a network request on its thread.
use super::*;
use crate::config::Connection;
use crate::tray::{
    self,
    popup::{self, Item, button},
};
use monkey_commander_infra::ultimate::{
    configuration::Values,
    sound::{self, Preset, Section},
};
use std::sync::{Mutex, Weak};

#[derive(Clone, Default)]
pub(super) struct Device {
    pub label: String,
    pub(super) wake: Option<(remote::WakeTarget, u16)>,
    pub(super) disk_set: bool,
    pub(super) sets: Arc<[DiskSet]>,
    pub(super) client: Weak<UltimateClient>,
}

// Hold only the connection identity. Read fresh status and active sets on the
// app thread, using the same renderer and command dispatcher as the C64 pane.
pub(in crate::app) struct DrivePanel(pub(in crate::app) Weak<UltimateClient>);

impl DrivePanel {
    pub(in crate::app) fn show(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        esc: bool,
    ) -> bool {
        let Some(target) = app
            .ultimate_sessions
            .iter()
            .find(|t| self.0.as_ptr() == Arc::as_ptr(&t.client))
        else {
            app.toast("This Ultimate is no longer connected.", true);
            return false;
        };
        if esc {
            return false;
        }
        let mut close = false;
        let mut switch = None;
        let width = (ctx.content_rect().width() - 66.).clamp(drives::WIDTH, 480.);
        let cmd = dialog(ctx, "tray-ultimate-drives", width, |ui| {
            let details = target.client.protection_details();
            let mut subtitle = target.name.clone();
            if let Some(status) = transfer_dialog::device_status(&details) {
                subtitle.push_str(&format!(" · {status}"));
            }
            if target.client.protected() {
                subtitle.push_str(tr!(" · Защищено", " · Locked"));
            }
            dialog_header(
                ui,
                Glyph::Drive,
                BLUE(),
                tr!("Диски", "Drives"),
                Some(&subtitle),
            );
            let cmd = egui::ScrollArea::vertical()
                .id_salt(("drives", self.0.as_ptr()))
                .max_height((ctx.content_rect().height() - 212.).max(100.))
                .show(ui, |ui| {
                    if app.ultimate_sessions.len() > 1 {
                        for pair in app.ultimate_sessions.chunks(2) {
                            ui.horizontal(|ui| {
                                let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                                for other in pair {
                                    let active = Arc::ptr_eq(&other.client, &target.client);
                                    let color = other.accent
                                        .map(|[r, g, b]| identity::ink(Color32::from_rgb(r, g, b)))
                                        .unwrap_or(BLUE());
                                    if drives::tab(ui, width, &other.name, Glyph::Microchip, color, active)
                                        .on_hover_text(target_label(other)).clicked() && !active
                                    {
                                        switch = Some(Arc::downgrade(&other.client));
                                    }
                                }
                            });
                        }
                    }
                    drives::panel(ui, target, &app.ultimate_disk_sets)
                })
                .inner;
            ui.separator();
            buttons_row(ui, |ui| {
                close = ui.button(tr!("Закрыть", "Close")).clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if ui.button(RichText::new(tr!("Блокировки устройств", "Device locks")).color(BLUE())).clicked() {
                        menubar::protection::request_device_details(ctx, target);
                        close = true;
                    }
                });
            });
            cmd
        });
        if let Some(client) = switch {
            self.0 = client;
            ctx.request_repaint();
            return true;
        }
        if let Some(cmd) = cmd {
            let machine = target_label(target);
            let prompt = match cmd {
                PaneCommand::Eject(drive) => {
                    let name = drive_name(drive);
                    Some(trf!(
                        "Извлечь диск из {name} на {machine}? Временные изменения будут потеряны.",
                        "Eject the disk from {name} on {machine}? Temporary writes will be lost."
                    ))
                }
                PaneCommand::DriveCommand(drive, control) => {
                    let name = drive_name(drive);
                    match control {
                        DriveControl::Power(true) => None,
                        DriveControl::Power(false) => Some(trf!(
                            "Отключить {name} на {machine}?",
                            "Disable {name} on {machine}?"
                        )),
                        DriveControl::Reset => Some(trf!(
                            "Сбросить {name} на {machine}?",
                            "Reset {name} on {machine}?"
                        )),
                        DriveControl::Model(model) => Some(trf!(
                            "Изменить тип {name} на {} на {machine}?",
                            "Change {name} to {} on {machine}?",
                            model.name()
                        )),
                    }
                }
                _ => None,
            };
            if prompt.is_some_and(|question| !popup::confirm(&question)) {
                return true;
            }
            app.run_ultimate_target(ctx, target.clone(), cmd);
            return false;
        }
        !close
    }
}

struct TrayDevices {
    connected: Vec<Device>,
    profiles: Vec<(Connection, bool)>,
}

static DEVICES: Mutex<TrayDevices> = Mutex::new(TrayDevices {
    connected: Vec::new(),
    profiles: Vec::new(),
});

fn saved_ultimates(saved: &[Connection]) -> impl Iterator<Item = &Connection> {
    saved.iter().filter(|p| p.ultimate_http_port.is_some())
}

fn disconnected(profile: &Connection, targets: &[UltimateTarget]) -> bool {
    !targets.iter().any(|t| remote::matches_ultimate(profile, t))
}

pub(in crate::app) fn publish(app: &MonkeyCommanderApp) {
    let targets = &app.ultimate_sessions;
    let active = |t: &UltimateTarget| {
        let id = Arc::as_ptr(&t.client);
        app.ultimate_disk_sets
            .iter()
            .filter(move |s| s.confirmed.is_some() && s.owner.as_ptr() == id)
    };
    let mut list = DEVICES.lock().unwrap();
    let profiles = saved_ultimates(&app.settings.connections);
    if list.connected.len() == targets.len()
        && list.connected.iter().zip(targets).all(|(d, t)| {
            d.client.as_ptr() == Arc::as_ptr(&t.client)
                && d.sets.iter().eq(active(t))
                && d.disk_set == marked_panel(app, t).is_some()
        })
        && list.profiles.iter().map(|(p, _)| p).eq(profiles)
    {
        return;
    }
    list.profiles = saved_ultimates(&app.settings.connections)
        .map(|p| (p.clone(), disconnected(p, targets)))
        .collect();
    list.connected = targets
        .iter()
        .map(|t| Device {
            label: target_label(t),
            wake: t.wake.clone().map(|wake| (wake, t.http_port)),
            sets: active(t).cloned().collect(),
            disk_set: marked_panel(app, t).is_some(),
            client: Arc::downgrade(&t.client),
        })
        .collect();
}

impl Device {
    pub(super) fn client(&self) -> Result<Arc<UltimateClient>, String> {
        self.client
            .upgrade()
            .filter(|_| {
                DEVICES
                    .lock()
                    .unwrap()
                    .connected
                    .iter()
                    .any(|d| d.client.ptr_eq(&self.client))
            })
            .ok_or_else(|| "This Ultimate is no longer connected.".into())
    }

    fn open(
        &self,
        action: impl FnOnce(&mut MonkeyCommanderApp, &egui::Context, usize) + Send + 'static,
    ) {
        let id = self.client.clone();
        tray::open(move |app, ctx| {
            if let Some(i) = app
                .ultimate_sessions
                .iter()
                .position(|t| Arc::as_ptr(&t.client) == id.as_ptr())
            {
                action(app, ctx, i)
            } else {
                app.toast("This Ultimate is no longer connected.", true);
            }
        });
    }

    pub(super) fn window(&self, label: &str, command: PaneCommand) -> Item {
        let d = self.clone();
        button(label, move || {
            d.open(move |app, ctx, i| {
                if !matches!(app.modal, Modal::None) {
                    app.toast("Finish the current dialog before using this command.", true);
                    return;
                }
                let target = app.ultimate_sessions[i].clone();
                app.run_ultimate_target(ctx, target, command);
            })
        })
    }

    fn control(
        &self,
        label: &str,
        confirm: bool,
        run: impl FnOnce(&UltimateClient) -> Result<(), String> + Send + 'static,
    ) -> Item {
        let d = self.clone();
        let prompt = format!("{} on {}?", label.trim_end_matches('…'), self.label);
        button(label, move || {
            if !confirm || popup::confirm(&prompt) {
                popup::background(move || {
                    let client = d.client()?;
                    run(&client).map_err(|e| format!("{}\n{e}", d.label))?;
                    Ok(Vec::new())
                });
            }
        })
    }

    fn library(&self) -> Item {
        let d = self.clone();
        let recent = self.clone();
        Item::Group(
            "Game Library".into(),
            vec![
                button("Open Game Library…", move || {
                    d.open(|app, _, i| app.games.tray_open(&app.ultimate_sessions[i], None))
                }),
                button("Recently played…", move || {
                    popup::background(move || {
                        let mut rows = vec![Item::Heading(
                            "Recently played · open in Game Library".into(),
                        )];
                        for (name, key) in games::recent_games()? {
                            let d = recent.clone();
                            rows.push(button(name, move || {
                                d.open(move |app, _, i| app.games.tray_open(&app.ultimate_sessions[i], Some(key)))
                            }));
                        }
                        if rows.len() == 1 {
                            rows.push(Item::Heading("No recently played titles".into()));
                        }
                        Ok(rows)
                    })
                }),
            ],
        )
    }

    fn lights(&self) -> Item {
        let mut rows = vec![self.window("Lighting controls…", PaneCommand::Lighting)];
        let device = self.clone();
        rows.push(button("Saved presets…", move || {
            popup::background(move || {
                let mut choices = vec![Item::Heading(format!("Lighting · {}", device.label))];
                for (name, values) in games::lighting_choices()? {
                    choices.push(
                        device.control(&name, false, move |c| c.apply_lighting(&values).map(drop)),
                    );
                }
                if choices.len() == 1 {
                    choices.push(Item::Heading("No saved presets".into()));
                }
                choices.push(device.window("Lighting controls…", PaneCommand::Lighting));
                Ok(choices)
            })
        }));
        rows.push(Item::Divider);
        for mode in [
            "Off",
            "Default",
            "Fixed Color",
            "Rainbow",
            "Rainbow Sparkle",
            "SID Music",
        ] {
            rows.push(self.control(mode, false, move |client| {
                let state = client.lighting()?;
                let mut values = Values::new();
                if mode == "Off" {
                    values = state.lights_off();
                } else {
                    for (zone, fields) in state.current {
                        if fields.contains_key("LedStrip Mode") {
                            values
                                .entry(zone)
                                .or_default()
                                .insert("LedStrip Mode".into(), mode.into());
                        }
                    }
                }
                if values.is_empty() {
                    return Err("No lighting modes available.".into());
                }
                client.apply_lighting(&values).map(drop)
            }));
        }
        Item::Group("Lighting".into(), rows)
    }

    fn audio(&self) -> Item {
        let mut rows = vec![Item::Heading("Audio mixer presets".into())];
        for (label, p) in [
            ("Stereo", Preset::Stereo),
            ("Mono", Preset::Mono),
            ("Mute drives and tape", Preset::Music),
            ("Real SID", Preset::Real),
            ("Emulated SID", Preset::Emulated),
            ("Mixer defaults…", Preset::Defaults),
        ] {
            rows.push(self.control(label, p == Preset::Defaults, move |c| {
                let settings = c.sound_settings(Section::Mixer)?;
                let changes = sound::preset(&settings, p)?;
                if !changes.is_empty() {
                    c.change_sound(Section::Mixer, &changes)?;
                }
                Ok(())
            }));
        }
        Item::Group("Audio".into(), rows)
    }

    fn disk_set_item(&self) -> Item {
        let label = tr!("Создать набор дисков…", "Create disk set…");
        if !self.disk_set {
            return Item::Heading(label.into());
        }
        let device = self.clone();
        button(label, move || {
            device.open(|app, _, i| {
                if !app.idle() {
                    app.toast(
                        "Finish the current dialog before creating a disk set.",
                        true,
                    );
                    return;
                }
                let images = marked_panel(app, &app.ultimate_sessions[i])
                    .and_then(|p| selected_disk_set(&p.path, &p.all, &p.marked));
                if let Some(images) = images {
                    app.open_ultimate_disk_set(images);
                } else {
                    app.toast(
                        "Mark two or more disk images in this Ultimate’s pane.",
                        true,
                    );
                }
            })
        })
    }

    // Query only the selected machine after a click. Never block the tray thread.
    fn choices(
        &self,
        label: &'static str,
        feature: Option<Feature>,
        load: fn(&Device, &UltimateClient) -> Result<Vec<Item>, String>,
    ) -> Item {
        if let Some(c) = self.client.upgrade()
            && let Some(feature) = feature
            && (c.unsupported(feature).is_some()
                || (feature == Feature::Video && c.video_standard_busy()))
        {
            return Item::Heading(label.into());
        }
        let d = self.clone();
        button(label, move || {
            popup::background(move || {
                let client = d.client()?;
                let mut items = vec![Item::Heading(format!("{label} · {}", d.label))];
                items.extend(load(&d, &client).map_err(|e| format!("{}\n{e}", d.label))?);
                Ok(items)
            })
        })
    }

    fn modes(&self, c: &UltimateClient, video: bool) -> Result<Vec<Item>, String> {
        let mut rows = Vec::new();
        let (setting, labels): (_, &[&'static str]) = if video {
            rows.push(Item::Heading(
                "Changes C64 timing and may interrupt a running game.".into(),
            ));
            (c.video_standard()?, &UltimateClient::VIDEO_STANDARDS)
        } else {
            (c.joystick_mode()?, &UltimateClient::JOYSTICK_MODES)
        };
        if !labels.contains(&setting.current.as_str()) {
            rows.push(Item::Heading(setting.current.clone()));
        }
        for &label in labels {
            let cmd = if video {
                PaneCommand::VideoStandard(label)
            } else {
                PaneCommand::Joystick(label)
            };
            rows.push(if setting.current == label {
                Item::Heading(format!("✓ {label}"))
            } else if !setting.values.iter().any(|value| value == label) {
                Item::Heading(label.into())
            } else {
                self.window(label, cmd)
            });
        }
        Ok(rows)
    }

    fn cpu(&self, c: &UltimateClient) -> Result<Vec<Item>, String> {
        use PerformanceChange::*;
        let settings = c.performance()?;
        let mut rows = vec![Item::Heading(performance::summary(&settings))];
        let change =
            |name: &str, op| self.control(name, false, move |c| c.set_performance(op).map(drop));
        let mode = settings.control.current.as_str();
        for speed in settings
            .speed
            .values
            .iter()
            .filter_map(|v| v.trim().parse::<u16>().ok())
        {
            let required = if speed == 1 { "Off" } else { "Manual" };
            let active = mode == required
                && (speed == 1 || settings.speed.current.trim().parse() == Ok(speed));
            let label = format!("{speed}×");
            rows.push(if active {
                Item::Heading(format!("✓ {label}"))
            } else if settings.control.values.iter().any(|v| v == required) {
                change(&label, Speed(speed))
            } else {
                Item::Heading(label)
            });
        }
        rows.push(Item::Heading("Turbo control".into()));
        for option in &settings.control.values {
            rows.push(if option == mode {
                Item::Heading(format!("✓ {option}"))
            } else {
                change(option, Control(option.clone()))
            });
        }
        rows.push(Item::Heading("Compatibility".into()));
        for (label, option, toggle) in [
            (
                "Badline timing",
                settings.badlines,
                Badlines as fn(bool) -> PerformanceChange,
            ),
            ("SuperCPU detection ($D0BC)", settings.detect, Detect),
        ] {
            let Some(option) = option else { continue };
            let on = option.current == "Enabled";
            let next = if on { "Disabled" } else { "Enabled" };
            let text = format!("{label} · {}", option.current);
            rows.push(
                if matches!(option.current.as_str(), "Enabled" | "Disabled")
                    && option.values.iter().any(|v| v == next)
                {
                    change(&text, toggle(!on))
                } else {
                    Item::Heading(text)
                },
            );
        }
        rows.push(change("Restore CPU defaults", Defaults));
        Ok(rows)
    }

    fn drives(&self) -> Item {
        let device = self.clone();
        button(tr!("Диски", "Drives"), move || {
            device.open(|app, _, i| {
                if !matches!(app.modal, Modal::None) {
                    app.toast("Finish the current dialog before using this command.", true);
                    return;
                }
                app.modal =
                    Modal::TrayDrives(DrivePanel(Arc::downgrade(&app.ultimate_sessions[i].client)));
            })
        })
    }

    fn controls(&self) -> Vec<Item> {
        use PaneCommand::*;
        let library = self.clone();
        let controls = self.clone();
        let queue = self.clone();
        let mut rows = vec![
            Item::Heading(tr!("Игры и носители", "Games & media").into()),
            button("Game Library…", move || {
                library.open(|app, _, i| app.games.tray_open(&app.ultimate_sessions[i], None))
            }),
            button("SID controls…", move || {
                controls.open(|app, _, i| app.sid_tray(&app.ultimate_sessions[i].clone(), true))
            }),
            button("Open SID queue…", move || {
                queue.open(|app, _, i| app.sid_tray(&app.ultimate_sessions[i].clone(), false))
            }),
            self.window(tr!("Наборы дисков…", "Disk sets…"), DiskSets),
            self.disk_set_item(),
        ];
        if let Some(client) = self.client.upgrade() {
            let details = client.protection_details();
            if let Some(reason) = drives::history_warning(details.state) {
                rows.push(Item::Heading(reason.into()));
            } else {
                for drive in [Drive::A, Drive::B] {
                    let recent = client.recent(drive);
                    if recent.is_empty() { continue; }
                    let mut entries = Vec::new();
                    if let Some(status) = transfer_dialog::device_status(&details) {
                        entries.push(Item::Heading(status));
                    }
                    entries.extend(recent.into_iter().map(|item| {
                        let label = format!("{}   ·   {}", item.label(), item.path().display());
                        self.window(&label, Recent(drive, item))
                    }));
                    rows.push(Item::Group(format!("{} · {}", drive_name(drive),
                        tr!("Недавние · только чтение", "Recent mounts · read-only")), entries));
                }
            }
        }
        for set in self.sets.iter() {
            let entries = set
                .menu_items()
                .map(|(label, cmd)| match cmd {
                    Some(cmd) => self.window(&label, cmd),
                    None => Item::Heading(format!("✓ {label}")),
                })
                .collect();
            rows.push(Item::Group(
                format!("{} · {}", drive_name(set.drive), set.name),
                entries,
            ));
        }
        rows.push(Item::Heading(tr!("Экран и меню", "Screen & menus").into()));
        let sid = self.client.upgrade().is_some_and(|c| c.sid_loaded());
        for (command, label, _) in pane_menu::commands() {
            match command {
                Configure => rows.push(Item::Heading(tr!("Оборудование", "Hardware").into())),
                Machine(MachineAction::Pause) => rows.extend([
                    self.choices(
                        tr!("Производительность", "Performance"),
                        Some(Feature::Performance),
                        Self::cpu,
                    ),
                    self.drives(),
                    self.choices(
                        tr!("Порты джойстиков", "Swap joystick ports"),
                        Some(Feature::Joystick),
                        |d, c| d.modes(c, false),
                    ),
                    self.choices(
                        tr!("Видеостандарт", "Video standard"),
                        Some(Feature::Video),
                        |d, c| d.modes(c, true),
                    ),
                    Item::Heading(tr!("Управление C64", "Machine controls").into()),
                ]),
                Sid(SidControl::Previous) => rows.push(Item::Heading(
                    tr!("Воспроизведение SID", "SID playback").into(),
                )),
                Information => rows.push(Item::Divider),
                _ => {}
            }
            rows.push(match command {
                Machine(action) => self.control(label, needs_confirmation(action), move |c| {
                    if c.machine(action)? == MachineReply::Unconfirmed {
                        return Err(
                            "Connection closed before the device confirmed the command.".into()
                        );
                    }
                    Ok(())
                }),
                Wake => match self.wake.clone() {
                    Some((wake, port)) => self.control(label, false, move |_| wake.run(port)),
                    None => Item::Heading(label.into()),
                },
                Sid(op) if sid => {
                    self.control(label, op == SidControl::Stop, move |c| c.control_sid(op))
                }
                Sid(_) => Item::Heading(label.into()),
                _ => self.window(label, command),
            });
        }
        rows.push(Item::Group(
            "Tray shortcuts".into(),
            vec![
                menu_viewer::native::entry(self),
                self.library(),
                self.lights(),
                self.audio(),
            ],
        ));
        rows
    }
}

pub(crate) fn items() -> Vec<Item> {
    let list = DEVICES.lock().unwrap();
    let devices = list.connected.clone();
    let offline: Vec<_> = list
        .profiles
        .iter()
        .filter(|(_, offline)| *offline)
        .map(|(profile, _)| profile.clone())
        .collect();
    drop(list);
    menu_for(&devices, &offline)
}

// Native menus can outlive the order of the saved profiles. Resolve the exact
// profile again on the UI thread before using the normal sidebar login flow.
fn offline_menu(profile: &Connection) -> Item {
    let action = |label: &str, wake: Option<bool>| {
        let profile = profile.clone();
        button(label, move || {
            tray::open(move |app, _| {
                let Some(index) = app.settings.connections.iter().position(|p| p == &profile)
                else {
                    app.toast("This connection changed. Open the tray menu again.", true);
                    return;
                };
                if !app.idle() {
                    app.toast("Finish the current dialog first.", true);
                } else if let Some(wake) = wake {
                    if disconnected(&profile, &app.ultimate_sessions) {
                        app.connect_saved(index, wake);
                    } else {
                        app.toast("This Ultimate is already connected.", false);
                    }
                } else {
                    app.edit_connection(index);
                }
            })
        })
    };
    Item::Group(
        format!("{} · {}", profile.title(), tr!("Отключено", "Disconnected")),
        vec![
            action(tr!("Подключиться", "Connect"), Some(false)),
            action(remote::wake_label(profile), Some(true)),
            action(tr!("Изменить подключение…", "Edit connection…"), None),
        ],
    )
}

fn menu_for(devices: &[Device], offline: &[Connection]) -> Vec<Item> {
    if !offline.is_empty() {
        let mut rows: Vec<_> = devices
            .iter()
            .map(|d| Item::Group(d.label.clone(), d.controls()))
            .chain(offline.iter().map(offline_menu))
            .collect();
        if devices.is_empty() {
            rows.push(Item::Divider);
            rows.push(button("Game Library…", || {
                tray::open(|app, _| app.games.open())
            }));
        }
        return rows;
    }
    match devices {
        [] => vec![
            Item::Heading("No Ultimate connected".into()),
            button("Game Library…", || tray::open(|app, _| app.games.open())),
        ],
        [d] => {
            let mut rows = vec![Item::Heading(d.label.clone())];
            rows.extend(d.controls());
            rows
        }
        many => many
            .iter()
            .map(|d| Item::Group(d.label.clone(), d.controls()))
            .collect(),
    }
}

#[test]
fn saved_ultimates_are_available_offline_and_wifi_fallback_is_not_duplicated() {
    let first = Connection {
        name: "Studio".into(),
        url: "ftp://anonymous@wired".into(),
        ultimate_wifi: "wireless".into(),
        ultimate_http_port: Some(80),
        wake_mac: "02:00:00:00:00:01".into(),
        ..Default::default()
    };
    let second = Connection {
        name: "Desk".into(),
        url: "ftp://anonymous@desk".into(),
        ultimate_http_port: Some(80),
        ..Default::default()
    };
    let saved = [Connection::default(), first.clone(), second.clone()];
    let offline: Vec<_> = saved_ultimates(&saved).cloned().collect();
    assert_eq!(offline.len(), 2);
    let rows = menu_for(&[], &offline);
    for (row, profile) in rows.iter().zip(&offline) {
        let Item::Group(title, actions) = row else {
            panic!()
        };
        assert!(title.starts_with(&profile.name));
        assert!(
            matches!(&actions[1], Item::Button(label, _) if label == remote::wake_label(profile))
        );
        assert_eq!(actions.len(), 3);
    }
    assert_ne!(remote::wake_label(&first), remote::wake_label(&second));
    let online = [UltimateTarget {
        accent: None,
        site: Site::parse_url("ftp://anonymous@wireless").unwrap(),
        http_port: 80,
        name: first.name.clone(),
        wake: None,
        live: Default::default(),
        client: Arc::new(UltimateClient::new("127.0.0.1", 80, "").unwrap()),
    }];
    let remaining: Vec<_> = offline
        .into_iter()
        .filter(|p| disconnected(p, &online))
        .collect();
    assert_eq!(remaining, [second]);
    let rows = menu_for(
        &[Device {
            label: "Studio".into(),
            ..Default::default()
        }],
        &remaining,
    );
    assert_eq!(rows.len(), 2);
    assert!(matches!(&rows[0], Item::Group(label, _) if label == "Studio"));
    assert!(matches!(&rows[1], Item::Group(label, _) if label.starts_with("Desk")));
}

#[test]
fn tray_device_menus_are_passive_and_separate() {
    let first = Arc::new(UltimateClient::new("127.0.0.1", 7001, "").unwrap());
    let second = Arc::new(UltimateClient::new("127.0.0.1", 7002, "").unwrap());
    let _recording = first.hold_video_standard().unwrap();
    let devices = [
        Device {
            label: "Living room".into(),
            client: Arc::downgrade(&first),
            disk_set: true,
            sets: Arc::default(),
            wake: None,
        },
        Device {
            label: "Desk".into(),
            client: Arc::downgrade(&second),
            ..Default::default()
        },
    ];
    let rows = menu_for(&devices, &[]);
    assert_eq!(rows.len(), 2);
    for (row, d) in rows.into_iter().zip(devices) {
        let Item::Group(title, entries) = row else {
            panic!()
        };
        assert_eq!(title, d.label);
        let labels: Vec<_> = entries
            .iter()
            .filter_map(|row| match row {
                Item::Heading(s) | Item::Button(s, _) | Item::Group(s, _) => Some(s.as_str()),
                Item::Divider => None,
            })
            .collect();
        let mut ordered = labels.iter();
        for (_, name, _) in pane_menu::commands() {
            assert!(
                ordered.any(|&label| label == name),
                "missing or misplaced {name}"
            );
        }
        let enabled = |name: &str| {
            entries
                .iter()
                .any(|e| matches!(e,Item::Button(n,_) if n == name))
        };
        assert!(enabled("Game Library…"));
        assert!(enabled("SID controls…"));
        assert!(enabled("Open SID queue…"));
        assert_eq!(
            enabled(tr!("Создать набор дисков…", "Create disk set…")),
            d.disk_set
        );
        assert!(enabled(tr!("Производительность", "Performance")));
        assert!(enabled(tr!("Диски", "Drives")));
        assert!(enabled(tr!("Порты джойстиков", "Swap joystick ports")));
        assert_eq!(
            enabled(tr!("Видеостандарт", "Video standard")),
            title == "Desk"
        );
        assert!(!enabled(tr!("Разбудить C64", "Wake C64")));
        assert!(!enabled(tr!("Следующая подмелодия", "Next subtune")));
        let Some(Item::Group(_, extras)) = entries.last() else {
            panic!()
        };
        for name in ["Ultimate Menu", "Game Library", "Lighting", "Audio"] {
            assert!(
                extras
                    .iter()
                    .any(|e| matches!(e,Item::Group(n,_) if n == name))
            );
        }
        // A menu whose device has since been removed cannot dispatch to another session.
        assert!(d.client().is_err());
    }
    assert!(matches!(&menu_for(&[], &[])[0], Item::Heading(_)));
}
