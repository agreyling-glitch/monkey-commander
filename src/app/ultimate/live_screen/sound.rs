//! Live View playback and the selected Ultimate's audio settings.
use super::*;
use monkey_commander_infra::ultimate::sound::{self, AUTO, Changes, Section, Setting, Settings};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};

mod mixer;
mod routing;
mod view;

impl LiveScreen {
    pub(super) fn audio_menu(&mut self, ui: &mut Ui, running: bool, ready: bool) {
        if live_option(
            ui,
            Glyph::Performance,
            tr!("Визуализатор SID", "SID visualiser"),
            self.music.visible,
            true,
            "",
        )
        .clicked()
        {
            self.music.visible = !self.music.visible;
            ui.close();
        }
        let native = self.native_sid_active();
        if live_option(
            ui,
            Glyph::Music,
            tr!("Прямой эфир SID", "Native SID music"),
            native,
            running,
            "",
        )
        .on_hover_text(music::native_hint())
        .clicked()
        {
            if let Ok(session) = &self.session {
                if native {
                    self.music.studio = false;
                    session.native_sid(false);
                } else {
                    self.music.start_native(session);
                }
            }
            ui.close();
        }
        if live_option(
            ui,
            Glyph::Brightness,
            tr!("Свет в такт музыке", "Audio-reactive lighting"),
            self.music.lighting(),
            true,
            "",
        )
        .clicked()
        {
            self.music.toggle_lighting();
        }
        let playback = &mut self.playback;
        menubar::group_heading(ui, tr!("Воспроизведение на ПК", "PC playback"));
        if live_option(
            ui,
            Glyph::Mute,
            tr!("Без звука", "Mute"),
            playback.muted,
            true,
            "",
        )
        .clicked()
        {
            playback.muted = !playback.muted;
        }
        ui.scope(|ui| {
            let style = ui.style_mut();
            style.visuals.widgets.inactive.bg_fill = SLATE();
            style.visuals.selection.bg_fill = BLUE();
            style.spacing.slider_width = 100.;
            style.spacing.slider_rail_height = 5.;
            style.spacing.button_padding = vec2(3., 2.);
            egui::Grid::new("pc-levels")
                .spacing(vec2(10., 4.))
                .show(ui, |ui| {
                    ui.label(tr!("Громкость", "Volume"));
                    ui.add(
                        egui::Slider::new(&mut playback.volume, 0..=100)
                            .suffix("%")
                            .trailing_fill(true),
                    );
                    ui.end_row();
                    ui.label(tr!("Баланс", "Balance"));
                    ui.add(
                        egui::Slider::new(&mut playback.balance, -100..=100).custom_formatter(
                            |v, _| {
                                if v < 0. {
                                    format!("L {:.0}", -v)
                                } else if v > 0. {
                                    format!("R {v:.0}")
                                } else {
                                    "0".into()
                                }
                            },
                        ),
                    );
                    ui.end_row();
                });
        });
        for (flag, label) in [
            (
                &mut playback.swap,
                tr!("Поменять каналы местами", "Swap left/right channels"),
            ),
            (&mut playback.mono, tr!("Моно", "Mono playback")),
        ] {
            if live_option(ui, Glyph::Music, label, *flag, true, "").clicked() {
                *flag = !*flag;
            }
        }
        if let Ok(session) = &self.session
            && menubar::context_item(
                ui,
                Glyph::Refresh,
                tr!("Перезапустить звук", "Restart audio"),
                "",
                running && session.audio_status() != AudioStatus::Waiting,
                false,
            )
            .clicked()
        {
            session.restart_audio();
            ui.close();
        }
        if menubar::context_item(
            ui,
            Glyph::Refresh,
            tr!("Сбросить настройки звука ПК", "Reset playback settings"),
            "",
            true,
            false,
        )
        .clicked()
        {
            *playback = Default::default();
        }
        menu_sep(ui);
        menubar::group_heading(ui, "C64 Ultimate");
        if menubar::context_item(
            ui,
            Glyph::Microchip,
            tr!("Настройки звука и SID…", "Audio & SID settings…"),
            "",
            ready,
            false,
        )
        .clicked()
        {
            self.sound.open(ui.ctx(), &self.control_target.client);
            ui.close();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    Mixer,
    UltiSid,
    Routing,
}

impl Tab {
    const ALL: [Self; 3] = [Self::Mixer, Self::UltiSid, Self::Routing];

    fn sections(self) -> &'static [Section] {
        match self {
            Self::Mixer => &[Section::Mixer],
            Self::UltiSid => &[Section::UltiSid],
            Self::Routing => &[Section::Auto, Section::Address, Section::Sockets],
        }
    }
}

fn feature(section: Section) -> Feature {
    match section {
        Section::Auto => Feature::AutoSid,
        Section::Mixer => Feature::Mixer,
        Section::UltiSid => Feature::UltiSid,
        Section::Address => Feature::Address,
        Section::Sockets => Feature::Sockets,
    }
}

enum Request {
    Read,
    Edit(Section, Changes),
    SaveAll,
}

enum Reply {
    Settings(Section, Result<Settings, String>),
    Saved(Result<(), String>),
    Done,
}

struct Pending {
    events: Receiver<Reply>,
    reading: bool,
}

#[derive(Default)]
pub(super) struct Panel {
    tab: Option<Tab>,
    pending: Option<Pending>,
    settings: BTreeMap<Section, Settings>,
    errors: BTreeMap<Section, String>,
    error: Option<String>,
    saved: bool,
    confirming: bool,
    other_sources: bool,
    advanced: bool,
    unmute: Changes,
}

impl Panel {
    pub(super) fn is_open(&self) -> bool {
        self.tab.is_some()
    }

    pub(super) fn open(&mut self, ctx: &egui::Context, client: &Arc<UltimateClient>) {
        self.tab = Tab::ALL
            .into_iter()
            .find(|tab| {
                tab.sections()
                    .iter()
                    .any(|&section| client.unsupported(feature(section)).is_none())
            })
            .or(Some(Tab::Mixer));
        self.other_sources = false;
        self.advanced = false;
        self.confirming = false;
        self.request(ctx, client, Request::Read);
    }

    // Read each supported category once. Replies belong to their category even
    // when the user moves to another tab before the worker finishes.
    fn request(&mut self, ctx: &egui::Context, client: &Arc<UltimateClient>, request: Request) {
        if self.pending.is_some() {
            return;
        }
        let reading = matches!(request, Request::Read);
        if reading {
            self.settings.clear();
            self.errors.clear();
        }
        self.error = None;
        self.saved = false;
        let client = client.clone();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        let (tx, events) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("ultimate-sound".into())
            .spawn(move || {
                match request {
                    Request::Read => {
                        for section in [
                            Section::Mixer,
                            Section::Auto,
                            Section::UltiSid,
                            Section::Address,
                            Section::Sockets,
                        ] {
                            let result = match client.unsupported(feature(section)) {
                                Some(reason) => Err(reason.to_owned()),
                                None => client.sound_settings(section),
                            };
                            if tx.send(Reply::Settings(section, result)).is_err() {
                                return;
                            }
                            ctx.request_repaint_of(viewport);
                        }
                    }
                    Request::Edit(section, changes) => {
                        let result = client.change_sound(section, &changes);
                        let _ = tx.send(Reply::Settings(section, result));
                    }
                    Request::SaveAll => {
                        let _ = tx.send(Reply::Saved(client.save_configuration_to_flash()));
                    }
                }
                let _ = tx.send(Reply::Done);
                ctx.request_repaint_of(viewport);
            });
        match worker {
            Ok(_) => self.pending = Some(Pending { events, reading }),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn poll(&mut self) {
        let Some(task) = &self.pending else { return };
        loop {
            match task.events.try_recv() {
                Ok(Reply::Settings(section, Ok(values))) => {
                    self.errors.remove(&section);
                    self.settings.insert(section, values);
                }
                Ok(Reply::Settings(section, Err(error))) => {
                    // A write can fail during readback. Do not show stale controls.
                    self.settings.remove(&section);
                    self.errors.insert(section, error);
                }
                Ok(Reply::Saved(Ok(()))) => self.saved = true,
                Ok(Reply::Saved(Err(error))) => self.error = Some(error),
                Ok(Reply::Done) => break,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(tr!("Нет ответа от устройства", "No device response").into());
                    break;
                }
            }
        }
        self.pending = None;
    }
}

fn choice(ui: &mut Ui, key: &str, option: &Setting, changes: &mut Changes) {
    if option.values.is_empty() {
        ui.weak(&option.current);
        return;
    }
    egui::ComboBox::from_id_salt(key)
        .width(ui.available_width())
        .truncate()
        .selected_text(option.current.trim())
        .show_ui(ui, |ui| {
            for value in &option.values {
                if ui
                    .selectable_label(value == &option.current, value.trim())
                    .clicked()
                    && value != &option.current
                {
                    changes.insert(key.into(), value.clone());
                }
            }
        });
}
