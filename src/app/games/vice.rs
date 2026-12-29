//! One-time target selection. No VICE settings belong in a portable catalogue.
use super::*;
use crate::app::{media_window::*, remote::LiveRoute};
use monkey_commander_infra::ultimate::access;
mod launch;
use actions::GameDialog;
use launch::{Mode, Review};

pub(super) fn eligible(path: &Path) -> bool {
    matches!(ext(path).as_str(), "D64" | "PRG")
}
#[derive(Clone)]
struct Version {
    index: usize,
    disk: usize,
    path: PathBuf,
    source: String,
    local: bool,
}
impl Version {
    fn name(&self) -> String {
        format!(
            "{} · {}",
            self.source,
            self.path.file_name().unwrap_or_default().to_string_lossy()
        )
    }
    fn location(&self) -> String {
        if let Some((_, s)) = url::split(&self.path) {
            format!("{} · {s}", self.source)
        } else {
            self.path.display().to_string()
        }
    }
}
pub(super) struct Picker {
    versions: Vec<Version>,
    selected: usize,
    hardware: Option<UltimateTarget>,
    exe: Option<PathBuf>,
    choosing: Option<PathBuf>,
    run: bool,
    review: Option<Review>,
    trust: bool,
    error: String,
    launched: bool,
}
impl Library {
    pub(super) fn open_vice(&mut self) {
        let mut versions = vec![];
        for &i in &self.index.title(self.selected).members {
            let game = &self.db.games[i];
            for (disk, path) in game.files.iter().enumerate().filter(|(_, p)| eligible(p)) {
                let local = game.release.is_none() && !is_remote(path);
                versions.push(Version {
                    index: i,
                    disk,
                    path: path.clone(),
                    source: if local {
                        "Local PC".into()
                    } else {
                        self.source_names.label(game).to_string()
                    },
                    local,
                });
            }
        }
        let Some(selected) = versions
            .iter()
            .position(|v| v.index == self.selected && v.disk == self.disk)
        else {
            return;
        };
        self.game_dialog = Some(GameDialog::Vice(Box::new(Picker {
            versions,
            selected,
            hardware: None,
            exe: launch::configured(),
            choosing: None,
            run: false,
            review: None,
            trust: false,
            error: String::new(),
            launched: false,
        })));
    }
}
impl Picker {
    fn reset(&mut self) {
        self.review = None;
        self.trust = false;
        self.choosing = None;
        self.error.clear();
        self.launched = false;
    }
    fn blocked(&self, v: &Version) -> Option<String> {
        if !v.local {
            return Some(
                "VICE needs a local file. Choose a PC version or copy it to this PC first.".into(),
            );
        }
        if let Err(e) = launch::writable() {
            return Some(e);
        }
        let Some(exe) = &self.exe else {
            return Some(
                "Choose a trusted local VICE executable before reviewing the launch.".into(),
            );
        };
        if let Err(e) = launch::application(exe) {
            return Some(format!("Choose VICE again. {e}"));
        }
        if let Err(e) = portable::check_local(&v.path) {
            return Some(e);
        }
        if !v.path.is_file() {
            return Some("The local file is missing. Locate a replacement in the library.".into());
        }
        None
    }
    fn source(&mut self, ui: &mut Ui, v: &Version) {
        sub(ui, "Version & source");
        egui::ComboBox::from_id_salt("local-version")
            .width(ui.available_width())
            .selected_text(v.name())
            .show_ui(ui, |ui| {
                for (i, choice) in self.versions.iter().enumerate() {
                    if ui
                        .selectable_value(&mut self.selected, i, choice.name())
                        .on_hover_text(choice.location())
                        .changed()
                    {
                        self.run = false;
                        self.error.clear();
                        self.trust = false;
                    }
                }
            });
        ui.add(
            egui::Label::new(
                RichText::new(v.location())
                    .font(regular(12.))
                    .color(TEXT_SOFT()),
            )
            .truncate(),
        )
        .on_hover_text(v.location());
    }
    fn options(&mut self, ui: &mut Ui, v: &Version) {
        let prg = ext(&v.path) == "PRG";
        layout::heading(
            ui,
            Glyph::Desktop,
            "Play on VICE",
            if prg {
                "This PC · One launch · PRG"
            } else {
                "This PC · One launch · D64"
            },
        );
        self.source(ui, v);
        if self.versions[self.selected].path != v.path {
            return;
        }
        sub(ui, "VICE application");
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 119.).max(50.);
            let text = self.exe.as_ref().map_or_else(
                || "Application not found".into(),
                |p| p.display().to_string(),
            );
            egui::Frame::new()
                .fill(INPUT_BG())
                .inner_margin(9)
                .corner_radius(5)
                .show(ui, |ui| {
                    ui.set_width((width - 18.).max(30.));
                    ui.add(egui::Label::new(&text).truncate())
                        .on_hover_text(&text);
                });
            if action(
                ui,
                Glyph::Folder,
                "Browse…",
                Secondary,
                launch::writable().err().as_deref(),
            ) && let Some(p) = pick::vice_application(self.exe.as_deref().and_then(Path::parent))
            {
                self.error.clear();
                self.choosing = Some(p);
            }
        });
        ui.separator();
        if prg {
            sub(ui, "Program action");
            line(
                ui,
                Glyph::Resume,
                TEXT_SOFT(),
                "Start this local program in VICE.",
            );
        } else {
            sub(ui, "Disk action · Drive 8");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.run, false, "Attach only");
                ui.radio_value(&mut self.run, true, "Attach & start");
            });
            sub(
                ui,
                if self.run {
                    "Start the disk loader in the emulator."
                } else {
                    "Start VICE with the disk attached. Wait for manual input."
                },
            );
        }
        let why = self.blocked(v);
        if let Some(s) = &why {
            layout::notice(ui, Glyph::Info, YELLOW, s);
        } else {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "VICE uses a temporary copy. The original stays untouched. No commands go to your Ultimates.",
            );
        }
        bottom(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if action(
                ui,
                Glyph::ArrowRight,
                "Review launch…",
                Main,
                why.as_deref(),
            ) && let Some(exe) = &self.exe
            {
                self.trust = false;
                match Mode::for_media(&v.path, self.run)
                    .and_then(|mode| Review::read(exe, &v.path, mode))
                {
                    Ok(review) => {
                        self.review = Some(review);
                        self.error.clear();
                    }
                    Err(e) => self.error = e,
                }
            }
        });
    }
    fn setup(&mut self, ui: &mut Ui, exe: &Path) {
        layout::heading(
            ui,
            Glyph::Folder,
            "Choose VICE",
            "This PC · Local applications",
        );
        fields(
            ui,
            &[
                (
                    "Folder",
                    &exe.parent().unwrap_or(Path::new("")).display().to_string(),
                ),
                (
                    "Selected file",
                    &exe.file_name().unwrap_or_default().to_string_lossy(),
                ),
                ("Use", "Launch C64 media in a new process"),
            ],
        );
        let why = launch::writable()
            .and_then(|_| launch::application(exe))
            .err();
        layout::notice(ui,Glyph::Info,if why.is_some(){YELLOW}else{TEAL},why.as_deref().unwrap_or("Choose a trusted local installation. Monkey Commander will remember the path on this PC. No download or test launch."));
        bottom(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if action(
                ui,
                Glyph::Check,
                "Use this executable",
                Main,
                why.as_deref(),
            ) {
                match launch::remember(exe) {
                    Ok(()) => {
                        self.exe = Some(exe.into());
                        self.reset()
                    }
                    Err(e) => self.error = e,
                }
            }
            if action(ui, Glyph::Close, "Cancel", Secondary, None) {
                self.reset();
            }
        });
    }
    fn confirm(&mut self, ui: &mut Ui) {
        let review = self.review.as_ref().unwrap();
        let done = self.launched;
        layout::heading(
            ui,
            if done { Glyph::Check } else { Glyph::Desktop },
            if done {
                "VICE launched"
            } else {
                "Review VICE launch"
            },
            "This PC · Use once",
        );
        fields(
            ui,
            &[
                ("Application", &review.exe.display().to_string()),
                ("Source", &review.source.display().to_string()),
                ("Media", "Temporary local working copy"),
                ("Action", review.mode.label()),
                ("Hardware", "No requests to either Ultimate"),
            ],
        );
        if done {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "VICE started. Close the emulator before leaving Monkey Commander to discard its working copy.",
            );
        } else {
            layout::notice(
                ui,
                Glyph::Info,
                YELLOW,
                "VICE runs outside Monkey Commander’s Safe Mode. Changes to the temporary copy will be discarded when the session ends.",
            );
            layout::option(
                ui,
                &mut self.trust,
                "I trust this application and the selected file.",
            );
        }
        bottom(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !done {
                let why = launch::writable().err().or_else(|| {
                    (!self.trust).then(|| {
                        "Confirm that you trust the application and file first.".to_owned()
                    })
                });
                if action(ui, Glyph::Resume, "Open in VICE", Main, why.as_deref()) {
                    let result = self.review.as_ref().unwrap().launch(self.trust);
                    self.trust = false;
                    match result {
                        Ok(()) => {
                            self.launched = true;
                            self.error.clear();
                        }
                        Err(e) => {
                            self.reset();
                            self.error = e;
                        }
                    }
                }
            }
            if action(
                ui,
                Glyph::ArrowLeft,
                if done { "Back to Play on" } else { "Cancel" },
                Secondary,
                None,
            ) {
                self.reset();
            }
        });
    }
    fn side(
        &mut self,
        ui: &mut Ui,
        lib: &mut Library,
        targets: &[UltimateTarget],
        v: &Version,
        default: Option<&UltimateTarget>,
    ) {
        let h = (ui.available_height() - 287.).clamp(84., 227.);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        lib.cover(
            ui,
            v.index,
            Rect::from_center_size(r.center(), vec2((h * 0.82).min(r.width()), h)),
            false,
        );
        ui.add_space(5.);
        caption(ui, "USE ONCE FOR THIS LAUNCH");
        for t in targets {
            let active = self
                .hardware
                .as_ref()
                .is_some_and(|a| Arc::ptr_eq(&a.client, &t.client));
            let why = actions::blocked(
                &lib.db.games[v.index],
                v.disk,
                Some(t),
                &lib.freezer,
                &lib.media,
                lib.frozen,
                lib.job.is_some() || lib.states.busy(),
            );
            let mut note = if matches!(t.live, LiveRoute::Current) {
                "Ethernet"
            } else {
                "Wi-Fi"
            }
            .to_string();
            if default.is_some_and(|a| Arc::ptr_eq(&a.client, &t.client)) {
                note.push_str(" · Default C64");
            }
            let resp = ui
                .add_enabled_ui(why.is_none(), |ui| {
                    item(
                        ui,
                        active,
                        Glyph::Microchip,
                        t.accent
                            .map(identity::rgb)
                            .unwrap_or_else(|| identity::automatic(&t.site.host)),
                        &t.name,
                        &note,
                    )
                })
                .inner;
            if resp
                .on_disabled_hover_text(why.unwrap_or_default())
                .on_hover_text(ultimate::target_label(t))
                .clicked()
            {
                self.reset();
                self.hardware = Some(t.clone());
            }
        }
        for (name, tone) in &lib.vice_disconnected {
            ui.add_enabled_ui(false, |ui| {
                item(ui, false, Glyph::Microchip, *tone, name, "Disconnected")
            })
            .inner
            .on_disabled_hover_text("Reconnect this Ultimate in the file manager to choose it.");
        }
        let detail = self
            .exe
            .as_ref()
            .and_then(|x| x.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Setup needed");
        if item(
            ui,
            self.hardware.is_none(),
            Glyph::Desktop,
            BLUE(),
            "VICE",
            &format!("This PC · {detail}"),
        )
        .clicked()
            && self.hardware.is_some()
        {
            self.hardware = None;
            self.reset();
        }
        ui.add_space((ui.available_height() - 58.).max(0.));
        ui.separator();
        line(
            ui,
            Glyph::Check,
            TEXT_SOFT(),
            &default.map_or_else(
                || "Hardware default stays unchanged.".to_owned(),
                |t| format!("Hardware default stays on {}.", t.name),
            ),
        );
    }
    fn body(
        &mut self,
        ui: &mut Ui,
        lib: &Library,
        targets: &[UltimateTarget],
        v: &Version,
        hardware_request: &mut Option<UltimateTarget>,
    ) {
        if !self.error.is_empty() {
            layout::notice(ui, Glyph::Info, RED, &self.error);
        }
        if let Some(t) = self.hardware.clone() {
            layout::heading(
                ui,
                Glyph::Microchip,
                &format!("Play on {}", t.name),
                "Game Library · Hardware destination",
            );
            self.source(ui, v);
            let prg = ext(&v.path) == "PRG";
            fields(
                ui,
                &[
                    ("Device", &t.name),
                    (
                        "Route",
                        if matches!(t.live, LiveRoute::Current) {
                            "Ethernet"
                        } else {
                            "Wi-Fi"
                        },
                    ),
                    ("Source", &v.location()),
                    (
                        "Next step",
                        if prg {
                            "Existing program launch review"
                        } else {
                            "Existing drive and disk review"
                        },
                    ),
                ],
            );
            let why = if !targets.iter().any(|a| Arc::ptr_eq(&a.client, &t.client)) {
                Some("This session ended. Reconnect the machine and choose it again.")
            } else {
                actions::blocked(
                    &lib.db.games[v.index],
                    v.disk,
                    Some(&t),
                    &lib.freezer,
                    &lib.media,
                    lib.frozen,
                    lib.job.is_some() || lib.states.busy(),
                )
            };
            layout::notice(
                ui,
                Glyph::Info,
                TEAL,
                "The next screen uses the existing C64 launch controls. Nothing is sent until you confirm.",
            );
            bottom(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, Glyph::ArrowRight, "Review on C64…", Main, why)
                    && self.selected < self.versions.len()
                    && self.versions[self.selected].path == v.path
                {
                    *hardware_request = Some(t);
                }
                if action(ui, Glyph::Desktop, "Choose VICE instead", Plain, None) {
                    self.hardware = None;
                    self.reset();
                }
            });
        } else if let Some(p) = self.choosing.clone() {
            self.setup(ui, &p)
        } else if self.review.is_some() {
            self.confirm(ui)
        } else {
            self.options(ui, v)
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        lib: &mut Library,
        targets: &[UltimateTarget],
    ) -> bool {
        let saved = lib.db.default_ultimate.clone();
        let def = saved.as_ref();
        let default = targets.iter().find(|t| Some(&states::device(t)) == def);
        let badge = if launch::writable().is_err() {
            "Read only".to_string()
        } else if access::offline() {
            "Ultimates offline".into()
        } else if let Some(t) = default {
            format!("Default · {}", t.name)
        } else if def.is_some() {
            "Default C64 disconnected".into()
        } else {
            "Use once".into()
        };
        let v = self.versions[self.selected].clone();
        if lib.db.games.get(v.index).and_then(|g| g.files.get(v.disk)) != Some(&v.path) {
            lib.status = "Library changed. Choose the version again.".into();
            return true;
        }
        let mut hardware_request = None;
        let frame = Frame {
            key: "vice-launch",
            parent: "Game Library",
            title: "Play on…",
            glyph: Glyph::Game,
            badge: &badge,
            badge_color: if access::offline() || launch::writable().is_err() {
                YELLOW
            } else {
                TEAL
            },
            footer: if self.hardware.is_none() {
                "Local session only"
            } else {
                "Hardware selection"
            },
            height: 630.,
        };
        let close = frame.show(ctx, |ui, area| match area {
            Area::Footer => {
                sub(ui, "No automatic fallback");
                backup::icon(ui, Glyph::Check, TEXT_SOFT());
            }
            Area::Side => self.side(ui, lib, targets, &v, default),
            Area::Body => self.body(ui, lib, targets, &v, &mut hardware_request),
        });
        if !close && let Some(t) = hardware_request {
            lib.select_version(v.index);
            lib.disk = v.disk;
            lib.open_disk_review(t, false, ext(&v.path) == "D64");
            return true;
        }
        close
    }
}
