use super::*;
use monkey_commander_infra::ultimate::sound::{self, AUTO, Changes, Preset, Section, Setting, Settings};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Device(Section),
    Flash,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Device(Section::Mixer) => tr!("Аудиомикшер", "Audio mixer"),
            Self::Device(Section::UltiSid) => tr!("Настройки UltiSID", "UltiSID settings"),
            Self::Device(Section::Auto) => tr!("Автонастройка SID", "Automatic SID configuration"),
            Self::Device(Section::Address) => tr!("Адреса SID", "SID addressing"),
            Self::Device(Section::Sockets) => tr!("Информация о разъёмах SID", "SID socket information"),
            Self::Flash => tr!("Записать настройки во флеш-память", "Save configuration to flash"),
        }
    }
}

impl LiveScreen {
    pub(super) fn audio_menu(&mut self, ui: &mut Ui, running: bool, ready: bool) {
        if live_option(ui, Glyph::Performance, tr!("Визуализатор SID", "SID visualiser"),
            self.music.visible, true, "").clicked() {
            self.music.visible = !self.music.visible;
            ui.close();
        }
        let native = self.native_sid_active();
        if live_option(ui, Glyph::Music, tr!("Прямой эфир SID", "Native SID music"),
            native, running, "").on_hover_text(music::native_hint()).clicked() {
            if let Ok(session) = &self.session {
                if native { self.music.studio = false; session.native_sid(false); } else { self.music.start_native(session); }
            }
            ui.close();
        }
        if live_option(ui, Glyph::Brightness, tr!("Свет в такт музыке", "Audio-reactive lighting"),
            self.music.lighting(), true, "").clicked() {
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
                        egui::Slider::new(&mut playback.balance, -100..=100).custom_formatter(|v, _| {
                            if v < 0. {
                                format!("L {:.0}", -v)
                            } else if v > 0. {
                                format!("R {v:.0}")
                            } else {
                                "0".into()
                            }
                        }),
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
            && menubar::context_item(ui, Glyph::Refresh,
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
        if menubar::context_item(ui, Glyph::Refresh,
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
        for page in [
            Page::Device(Section::Mixer),
            Page::Device(Section::UltiSid),
            Page::Device(Section::Auto),
            Page::Device(Section::Address),
            Page::Device(Section::Sockets),
            Page::Flash,
        ] {
            let icon = if page == Page::Flash {
                Glyph::Drive
            } else {
                Glyph::Microchip
            };
            let reason = match page {
                Page::Flash => None,
                Page::Device(section) => self.control_target.client.unsupported(match section {
                    Section::Auto => Feature::AutoSid,
                    Section::Mixer => Feature::Mixer,
                    Section::UltiSid => Feature::UltiSid,
                    Section::Address => Feature::Address,
                    Section::Sockets => Feature::Sockets,
                }),
            };
            let enabled=ready && reason.is_none();
            let row=menubar::context_item(ui, icon, &format!("{}…", page.title()), "", enabled, false);
            if let Some(reason)=reason {
                row.on_hover_text(reason).on_disabled_hover_text(reason);
            } else if enabled && row.clicked() {
                self.sound.open(ui.ctx(), &self.control_target.client, page);
                ui.close();
            }
        }
    }
}

#[derive(Default)]
struct ResponseData {
    settings: Settings,
    automatic: Option<String>,
}

#[derive(Default)]
pub(super) struct Panel {
    page: Option<Page>,
    pending: Option<Receiver<Result<ResponseData, String>>>,
    data: ResponseData,
    error: Option<String>,
    saved: bool,
    unmute: Changes,
}

impl Panel {
    pub(super) fn is_open(&self) -> bool {
        self.page.is_some()
    }

    fn open(&mut self, ctx: &egui::Context, client: &Arc<UltimateClient>, page: Page) {
        self.page = Some(page);
        self.error = None;
        self.saved = false;
        self.data = Default::default();
        if let Page::Device(_) = page {
            self.request(ctx, client, None);
        }
    }

    // The only call with Page::Flash comes from the explicit confirmation button.
    fn request(&mut self, ctx: &egui::Context, client: &Arc<UltimateClient>, changes: Option<Changes>) {
        let Some(page) = self.page else { return };
        if self.pending.is_some() {
            return;
        }
        let client = client.clone();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        let (tx, rx) = mpsc::channel();
        self.error = None;
        let worker = std::thread::Builder::new()
            .name("ultimate-sound".into())
            .spawn(move || {
                let result = (|| {
                    let Page::Device(section) = page else {
                        client.save_configuration_to_flash()?;
                        return Ok(ResponseData::default());
                    };
                    let settings = if let Some(changes) = changes {
                        client.change_sound(section, &changes)?
                    } else {
                        client.sound_settings(section)?
                    };
                    let automatic = if matches!(section, Section::Mixer | Section::Address | Section::UltiSid)
                    {
                        client
                            .sound_settings(Section::Auto)
                            .ok()
                            .and_then(|mut s| s.remove(AUTO))
                            .map(|s| s.current)
                    } else {
                        None
                    };
                    Ok(ResponseData { settings, automatic })
                })();
                let _ = tx.send(result);
                ctx.request_repaint_of(viewport);
            });
        match worker {
            Ok(_) => self.pending = Some(rx),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        client: &Arc<UltimateClient>,
        levels: [f32; 2],
        ready: bool,
    ) {
        let Some(page) = self.page else { return };
        if let Some(rx) = &self.pending {
            let reply = match rx.try_recv() {
                Ok(reply) => Some(reply),
                Err(TryRecvError::Empty) => None,
                Err(_) => Some(Err(tr!("Нет ответа от устройства", "No device response").into())),
            };
            if let Some(reply) = reply {
                self.pending = None;
                match reply {
                    Ok(data) => {
                        self.data = data;
                        self.saved = page == Page::Flash;
                    }
                    Err(e) => {
                        self.error = Some(e);
                        self.data = Default::default();
                    }
                }
            }
        }
        let busy = self.pending.is_some();
        let mut close = false;
        let mut refresh = false;
        let mut changes = Changes::new();
        let mut save = false;
        let modal = egui::Modal::new(Id::unique("ultimate-audio-panel")).show(ctx, |ui| {
            let size = ctx.content_rect().size();
            let width = if page == Page::Device(Section::Mixer) { 590.0 } else { 490.0 };
            ui.set_width((size.x - 48.).clamp(260., width));
            ui.spacing_mut().item_spacing = vec2(8., 7.);
            ui.heading(page.title());
            if page == Page::Device(Section::Mixer) {
                meters(ui, levels);
                ctx.request_repaint_after(Duration::from_millis(40));
            }
            let reserved = if page == Page::Device(Section::Mixer) { 190. } else { 110. };
            ui.add_enabled_ui(ready && !busy, |ui| {
                egui::ScrollArea::both().id_salt(page.title()).max_height((size.y - reserved).max(65.)).show(ui, |ui| {
                    ui.set_max_width((size.x - 48.).clamp(260., width));
                    if let Some(mode) = &self.data.automatic {
                        ui.weak(trf!("Автонастройка SID: {mode}", "SID autoconfig: {mode}"));
                        if mode.trim().eq_ignore_ascii_case("enabled") {
                            ui.weak(tr!("Плеер может изменить настройки.", "The SID player can override manual settings."));
                        }
                    }
                    if let Some(error) = &self.error { ui.colored_label(RED, error); }
                    let settings = &self.data.settings;
                    match page {
                        Page::Flash if self.saved => { ui.colored_label(GREEN, tr!("Настройки записаны.", "Configuration saved.")); }
                        Page::Flash => {
                            ui.label(tr!("Записать все текущие настройки Ultimate во флеш-память, включая изменения, не связанные со звуком?",
                                "Save all current Ultimate settings to flash, including changes outside Audio?"));
                            save = ui.button(tr!("Записать все настройки", "Save all settings to flash")).clicked();
                        }
                        _ if settings.is_empty() => {}
                        Page::Device(Section::Mixer) => {
                            if let Err(e) = mixer(ui, settings, &mut changes, &mut self.unmute) { self.error = Some(e); }
                        }
                        Page::Device(Section::UltiSid) => filters(ui, settings, &mut changes),
                        Page::Device(section) => {
                            if section == Section::Auto {
                                ui.label(tr!("Плеер SID может менять адреса и панораму для каждой мелодии.",
                                    "The SID player can select chips, addresses and panning for each tune."));
                            }
                            if section == Section::Sockets { ui.weak(tr!("Только чтение", "Read only")); }
                            egui::Grid::new("sid-settings").striped(true).show(ui, |ui| {
                                for (key, option) in settings {
                                    ui.label(key);
                                    if section == Section::Sockets { ui.label(&option.current); }
                                    else { choice(ui, key, option, &mut changes); }
                                    ui.end_row();
                                }
                            });
                        }
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if busy { ui.spinner(); }
                else if page != Page::Flash {
                    refresh = ui.add_enabled(ready, egui::Button::new(tr!("Обновить", "Refresh"))).clicked();
                }
                close = ui.add_enabled(!busy, egui::Button::new(tr!("Закрыть", "Close"))).clicked();
            });
        });
        if !busy && (close || modal.should_close()) {
            self.page = None;
        } else if ready && (refresh || save || !changes.is_empty()) {
            self.request(ctx, client, (!changes.is_empty()).then_some(changes));
        }
    }
}

fn meters(ui: &mut Ui, levels: [f32; 2]) {
    ui.weak(tr!(
        "Сигнал Ultimate до регулировки на ПК",
        "Ultimate mix before PC playback controls"
    ));
    for (channel, level) in ["L", "R"].into_iter().zip(levels) {
        ui.horizontal(|ui| {
            ui.monospace(channel);
            let db = 20. * level.max(0.001).log10();
            let (rect, _) =
                ui.allocate_exact_size(vec2((ui.available_width() - 86.).max(90.), 9.), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 3., SLATE());
            for (start, stop, color) in [(-60., -12., GREEN), (-12., -3., YELLOW), (-3., 0., RED)] {
                if db > start {
                    let mut bar = rect;
                    bar.min.x = rect.left() + rect.width() * (start + 60.) / 60.;
                    bar.max.x = rect.left() + rect.width() * (db.min(stop) + 60.) / 60.;
                    painter.rect_filled(bar, 1., color);
                }
            }
            ui.monospace(if db <= -60. {
                "−∞ dB".into()
            } else {
                format!("{db:.1} dB")
            });
        });
    }
}

fn choice(ui: &mut Ui, key: &str, option: &Setting, changes: &mut Changes) {
    if option.values.is_empty() {
        ui.weak(&option.current);
        return;
    }
    egui::ComboBox::from_id_salt(key)
        .width(130.)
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

fn filters(ui: &mut Ui, settings: &Settings, changes: &mut Changes) {
    egui::Grid::new("ultisid-pair").striped(true).show(ui, |ui| {
        ui.label("");
        ui.strong("UltiSID 1");
        ui.strong("UltiSID 2");
        ui.end_row();
        for name in sound::FILTERS {
            ui.label(if name == "Digis Level" {
                tr!("Уровень сэмплов", "Digital sample level")
            } else {
                name
            });
            for n in 1..=2 {
                let key = format!("UltiSID {n} {name}");
                if let Some(option) = settings.get(&key) {
                    choice(ui, &key, option, changes);
                } else {
                    ui.weak("—");
                }
            }
            ui.end_row();
        }
    });
}

fn mixer(
    ui: &mut Ui,
    settings: &Settings,
    changes: &mut Changes,
    memory: &mut Changes,
) -> Result<(), String> {
    let mut selected = None;
    ui.horizontal_wrapped(|ui| {
        for (preset, label) in [
            (Preset::Defaults, tr!("По умолчанию", "Default")),
            (Preset::Stereo, "Stereo SID"),
            (Preset::Mono, "Mono SID"),
            (Preset::Music, tr!("Только музыка", "Music only")),
            (Preset::Real, tr!("Только реальные SID", "Real SID only")),
            (Preset::Emulated, tr!("Только UltiSID", "UltiSID only")),
        ] {
            if ui.button(label).clicked() {
                selected = Some(preset);
            }
        }
    });
    if let Some(preset) = selected {
        *changes = sound::preset(settings, preset)?;
    }
    egui::Grid::new("mixer")
        .striped(true)
        .spacing(vec2(12., 5.))
        .show(ui, |ui| {
            for label in [
                tr!("Источник", "Source"),
                tr!("Громкость", "Volume"),
                tr!("Панорама", "Pan"),
                tr!("Без звука", "Mute"),
            ] {
                ui.strong(label);
            }
            ui.end_row();
            for name in sound::SOURCES {
                let find = |prefix: &str| {
                    let key = format!("{prefix} {name}");
                    settings.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key))
                };
                let volume = find("Vol");
                let pan = find("Pan");
                if volume.is_none() && pan.is_none() {
                    continue;
                }
                ui.label(name);
                for item in [volume, pan] {
                    if let Some((key, option)) = item {
                        choice(ui, key, option, changes);
                    } else {
                        ui.weak("—");
                    }
                }
                if let Some((key, option)) = volume
                    && let Some(off) = option
                        .values
                        .iter()
                        .find(|s| s.trim().eq_ignore_ascii_case("off"))
                {
                    let mut muted = option.current == *off;
                    let on = memory
                        .get(key)
                        .filter(|v| option.values.contains(v))
                        .or_else(|| {
                            option
                                .default
                                .as_ref()
                                .filter(|v| *v != off && option.values.contains(v))
                        })
                        .or_else(|| option.values.iter().find(|s| s.trim() == "0 dB"))
                        .or_else(|| option.values.iter().find(|v| *v != off))
                        .cloned();
                    if ui
                        .add_enabled(on.is_some(), egui::Checkbox::without_text(&mut muted))
                        .changed()
                    {
                        let value = if muted {
                            memory.insert(key.clone(), option.current.clone());
                            off.clone()
                        } else {
                            on.unwrap()
                        };
                        changes.insert(key.clone(), value);
                    }
                } else {
                    ui.weak("—");
                }
                ui.end_row();
            }
        });
    Ok(())
}
