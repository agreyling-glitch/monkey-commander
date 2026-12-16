use super::*;
use crate::app::menubar::{action_menu, bar, settings_menu};

impl LiveScreen {
    pub(super) fn joystick_controls(&self, ui: &mut Ui, ready: bool, chosen: &mut Option<PaneCommand>) {
        ui.set_width((ui.ctx().content_rect().width() - 50.).clamp(310., 376.));
        ui.spacing_mut().item_spacing = vec2(7., 6.);
        ui.add_space(2.);
        egui::Frame::NONE.fill(INPUT_BG()).inner_margin(Margin::symmetric(10, 7))
            .corner_radius(rad(7.)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(19., 19.), Sense::hover());
                    icons::glyph(ui.painter(), rect, Glyph::Joystick, BLUE());
                    self.joystick_mode.controls(ui, ready, chosen);
                });
            });
        self.keyboard().joystick_menu(ui);
    }

    pub(super) fn menus(
        &mut self,
        ui: &mut Ui,
        status: &VideoStatus,
        close: bool,
        powering_off: bool,
        native: [usize; 2],
        prefs: &mut config::LiveCapture,
        machine_ready: bool,
        chosen: &mut Option<PaneCommand>,
    ) -> bool {
        let running = matches!(status, VideoStatus::Waiting);
        let finished = matches!(status, VideoStatus::Stopped | VideoStatus::Failed(_));
        let available = !close && !self.closing && self.folder_picker.is_none();
        let mut restart = false;
        bar(ui, "ultimate-live-menubar", |ui| {
            let width = ui.ctx().content_rect().width();
            let compact = width < 535.0;
            // Keep the complete set of labels when there isn't room for all nine icons.
            let show_icons = width >= tr!(950., 830.);
            let icon = |glyph| show_icons.then_some(glyph);
            if show_icons && width < tr!(1040., 940.) {
                ui.spacing_mut().button_padding.x = 5.;
            }
            if !show_icons {
                ui.spacing_mut().button_padding.x = 5.;
            }
            if compact {
                ui.spacing_mut().button_padding.x = if width < 400. { 1. } else { 2. };
                ui.spacing_mut().item_spacing.x = 2.;
            }
            action_menu(ui, icon(Glyph::Video), tr!("Поток", "Stream"), 220.0, |ui| {
                if finished {
                    if menu_item_icon(
                        ui,
                        Some(Glyph::Video),
                        tr!("Запустить поток", "Start stream"),
                        "",
                        available && self.keyboard().idle() && !powering_off,
                        false,
                    )
                    .clicked()
                    {
                        restart = true;
                        ui.close();
                    }
                } else if menu_item_icon(
                    ui,
                    Some(Glyph::StopPlayback),
                    tr!("Остановить поток", "Stop stream"),
                    "",
                    available && !matches!(status, VideoStatus::Stopping),
                    false,
                )
                .clicked()
                    && let Ok(session) = &self.session
                {
                    self.keyboard().release();
                    session.stop();
                    ui.close();
                }
                menu_sep(ui);
                #[cfg(windows)]
                if menu_item_icon(ui, Some(Glyph::Gear), tr!("Настроить брандмауэр…", "Configure firewall…"), "", available, false).clicked() {
                    self.release_keyboard();
                    if let Err(err) = crate::live_firewall::open(&self.target.site.host) {
                        self.keyboard().error = Some(err.to_string());
                    }
                    ui.close();
                }
                if let Ok(session) = &self.session {
                    if running && self.texture.is_some() {
                        let standard = if native[1] == 240 { "NTSC" } else { "PAL" };
                        menu_sep(ui);
                        menu_title(ui, &format!("{standard}  ·  {} × {}", native[0], native[1]));
                    }
                    if running && session.is_multicast() {
                        menu_title(ui, tr!("Групповая рассылка в LAN", "LAN multicast"));
                    }
                }
            });
            settings_menu(ui, icon(Glyph::Camera), tr!("Захват", "Capture"), 245.0, |ui| {
                if menu_item_icon(ui, Some(Glyph::Camera), tr!("Снимок экрана", "Screen shot"), "Alt+F2", available && self.texture.is_some(), false).clicked() {
                    self.screenshot_requested = true;
                    ui.close();
                    ui.ctx().request_repaint();
                }
                if self.keyboard().checkpoint_linked {
                    ui.separator();
                    ui.strong("Game save states");
                    let mut keys = self.keyboard();
                    ui.checkbox(&mut keys.checkpoint_keys, "Use F6 / F8 for save states")
                        .on_hover_text("While enabled these keys are reserved for quick save and load.");
                    for (load, label, key) in [(false, "Quick save", "F6"), (true, "Quick load", "F8")] {
                        if menu_item_icon(ui, Some(Glyph::Game), label, if keys.checkpoint_keys { key } else { "" },
                            machine_ready && available && !powering_off && (load || keys.freeze.enabled()), false).clicked() {
                            keys.checkpoint_load = Some(load);
                            ui.close();
                            ui.ctx().request_repaint();
                        }
                    }
                    ui.separator();
                }
                let recording = self.recording.is_some();
                let ready = running && available && !powering_off && self.texture.is_some()
                    && self.session.as_ref().is_ok_and(|s| s.audio_status() == AudioStatus::Playing);
                let label = if recording { tr!("Остановить запись", "Stop recording") } else { tr!("Начать запись…", "Start recording…") };
                let can_start = ready && machine_ready && self.finishing.is_none() && !self.control_target.client.video_standard_busy();
                if menu_item_icon(ui, Some(Glyph::Video), label, "", recording || can_start, false).clicked() {
                    ui.close();
                    if recording { self.finish_recording(); } else { self.start_recording(ui.ctx(), prefs, native); }
                }
                ui.add_enabled_ui(available && !recording, |ui| {
                    let row = ui.menu_button(tr!("Параметры записи", "Recording settings"), |ui| {
                        menu_scroll(ui, |ui| capture::settings(ui, prefs));
                    }).response;
                    super::super::pane_menu::submenu_icon(ui, row, Glyph::Gear);
                });
                let armed = self.replay.buffer.is_some();
                if live_option(ui, Glyph::Video, tr!("Буфер повтора (30 с)", "Keep last 30 seconds"), armed, ready || armed, "").clicked() {
                    ui.close();
                    if armed {
                        self.disable_replay();
                    } else if prefs.folder.is_some() {
                        self.enable_replay();
                    } else {
                        self.choose_capture_folder(ui.ctx(), prefs, capture::FolderPurpose::Replay);
                    }
                }
                if menu_item_icon(ui, Some(Glyph::Video), tr!("Сохранить последние 30 секунд", "Save last 30 seconds"), "Alt+F3", available && armed && self.replay.worker.is_none(), false).clicked() {
                    ui.close();
                    self.replay.requested = true;
                }
                if live_option(ui, Glyph::Folder, tr!("Снимок в папку", "Capture to folder"), prefs.enabled, available, "").clicked() {
                    self.toggle_capture_folder(ui.ctx(), prefs);
                    ui.close();
                    ui.ctx().request_repaint();
                }
            });
            settings_menu(ui, icon(Glyph::Image), if compact { tr!("Вид", "View") } else { tr!("Изображение", "Picture") }, 280.0, |ui| {
                if menu_item_icon(ui, Some(Glyph::Fullscreen), tr!("Полный экран", "Full screen"), "F11", available, false).clicked() {
                    ui.close();
                    self.toggle_fullscreen(ui.ctx());
                }
                menu_sep(ui);
                if picture::controls(ui, &mut self.picture) {
                    self.release_keyboard();
                    #[cfg(windows)]
                    let owner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() as isize };
                    #[cfg(not(windows))]
                    let owner = 0;
                    if let Some(path) = monkey_commander_infra::pick::palette_open(owner) {
                        match config::palette::load(&path) {
                            Ok(rgb) => {
                                self.picture.custom_palette = Some(rgb);
                                self.picture.palette = config::palette::ColourPalette::Custom;
                                self.capture_message = None;
                            }
                            Err(e) => self.capture_message = Some(trf!("Ошибка палитры: {e}", "Palette error: {e}")),
                        }
                    }
                }
            });
            settings_menu(ui, icon(Glyph::Music), tr!("Звук", "Audio"), 280., |ui| {
                self.audio_menu(ui, running && available && !powering_off, available && machine_ready && !powering_off);
            });
            ui.add_enabled_ui(running && available && !powering_off, |ui| {
                settings_menu(ui, icon(Glyph::Keyboard), if compact { tr!("Клав.", "Keys") } else { tr!("Клавиатура", "Keyboard") }, 252.0, |ui| {
                    self.keyboard().controls(ui, &self.target.client);
                });
                settings_menu(ui, icon(Glyph::Joystick), tr!("Джойстик", "Joystick"), if compact { 310. } else { 376. }, |ui| {
                    self.joystick_controls(ui, machine_ready, chosen);
                });
            });
            let drives_visible = width >= 540.;
            let performance_visible = width >= tr!(760., 650.);
            if drives_visible {
                settings_menu(ui, icon(Glyph::Drive), tr!("Диски", "Drives"), 318., |ui| {
                    if let Some(cmd) = super::super::drives::menu(ui, &self.control_target, available && machine_ready && !powering_off) {
                        *chosen = Some(cmd);
                        ui.close();
                    }
                });
            }
            if performance_visible {
                super::super::firmware_control(ui, &self.control_target, Feature::Performance, |ui| {
                    settings_menu(ui, icon(Glyph::Performance), tr!("Производительность", "Performance"), 314., |ui| {
                        if let Some(cmd) = super::super::performance::menu(ui, &self.control_target, available && machine_ready && !powering_off) {
                            *chosen = Some(cmd);
                            ui.close();
                        }
                    });
                });
            }
            ui.add_enabled_ui(available, |ui| action_menu(ui, icon(Glyph::Microchip), "C64", 186.0, |ui| {
                let command = super::super::pane_menu::command_rows(
                    ui, &self.control_target, machine_ready && !powering_off, !drives_visible, !performance_visible, self.keyboard().freeze,
                );
                if command == Some(PaneCommand::Live) && finished && self.keyboard().idle() {
                    restart = true;
                } else if command.is_some() {
                    *chosen = command;
                }
            }));
        });
        restart
    }

    pub(super) fn show_status(&mut self, ui: &mut Ui, status: &VideoStatus) {
        if self.folder_picker.is_some() {
            ui.spinner();
            ui.label(tr!("Выбор папки…", "Choosing folder…"));
            if ui.button(tr!("Отмена", "Cancel")).clicked() { self.folder_picker = None; }
        }
        if self.replay.worker.is_some() { ui.label(tr!("Сохранение повтора…", "Saving replay…")); }
        else if self.replay.buffer.is_some() { ui.weak(tr!("Буфер повтора включён", "Replay buffer on")); }
        if let Some((_, recording)) = &self.finishing {
            ui.spinner();
            ui.label(tr!("Сохранение записи…", "Saving recording…"));
            if let Some(percent) = recording.progress() { ui.label(format!("{percent}%")); }
        }
        if self.recording.is_some() { ui.colored_label(RED, tr!("● Запись", "● Recording")); }
        if let Some(message) = &self.capture_message { ui.label(message); }
        match status {
            VideoStatus::Starting => {
                ui.weak(tr!("Запуск трансляции…", "Starting stream…"));
            }
            VideoStatus::Stopping => {
                ui.weak(tr!("Остановка трансляции…", "Stopping stream…"));
            }
            VideoStatus::Stopped => {
                ui.weak(tr!("Трансляция остановлена.", "Stream stopped."));
            }
            VideoStatus::Failed(error) => {
                ui.colored_label(RED, error);
            }
            VideoStatus::Waiting => {
                if self.last_frame.unwrap_or(self.started).elapsed() >= Duration::from_secs(4) {
                    ui.colored_label(YELLOW, tr!(
                        "Нет новых кадров. Проверьте Ethernet-подключение Ultimate и разрешите Monkey Commander получать UDP в локальной сети.",
                        "No new frames. Check the Ultimate’s Ethernet connection and allow Monkey Commander to receive UDP on your local network."));
                } else if self.texture.is_none() {
                    ui.weak(tr!(
                        "Ожидание первого кадра…",
                        "Waiting for the first frame…"
                    ));
                }
                if let Ok(session) = &self.session {
                    match session.audio_status() {
                        AudioStatus::Waiting => {
                            ui.weak(tr!("Ожидание звука…", "Waiting for audio…"));
                        }
                        AudioStatus::Playing => {
                            if self.playback.muted || self.playback.volume == 0 {
                                ui.weak(tr!("Звук на ПК выключен", "PC audio muted"));
                            }
                        }
                        AudioStatus::Stalled => {
                            ui.colored_label(
                                YELLOW,
                                tr!(
                                    "Аудиопакеты не поступают. Звук переподключится автоматически.",
                                    "No audio packets. Audio will reconnect automatically."
                                ),
                            );
                        }
                        AudioStatus::Failed(error) => {
                            ui.colored_label(
                                YELLOW,
                                trf!("Аудио недоступно: {error}", "Audio unavailable: {error}"),
                            );
                        }
                    }
                }
            }
        }
        let keyboard = self.keyboard();
        if let Some(error) = &keyboard.error {
            ui.colored_label(
                YELLOW,
                trf!("Клавиатура C64: {error}", "C64 keyboard: {error}"),
            );
        }
        if keyboard.mouse_assigned() {
            ui.weak(if keyboard.mouse_active() { tr!("Мышь захвачена", "Mouse captured") }
                else { tr!("Щёлкните по экрану для захвата", "Click picture to capture mouse") });
        }
        if keyboard.host_captured() {
            ui.weak(tr!("Esc — отпустить ввод", "Esc to release input"));
        } else if keyboard.error.is_none() && !keyboard.idle() {
            ui.weak(tr!("Щёлкните по экрану для захвата клавиатуры", "Click display to capture keyboard"));
        }
    }
}
