use super::*;
use crate::app::menubar::{bar, settings_menu, top_menu};

impl LiveScreen {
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
        let available = !close && !self.closing;
        let mut restart = false;
        bar(ui, "ultimate-live-menubar", |ui| {
            if ui.available_width() < 480.0 {
                ui.spacing_mut().button_padding.x = 3.0;
            }
            top_menu(ui, tr!("Поток", "Stream"), 220.0, |ui| {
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
                    if live_option(
                        ui,
                        Glyph::Mute,
                        tr!("Без звука", "Mute"),
                        self.muted,
                        running && available,
                        "",
                    )
                    .clicked()
                    {
                        self.muted = !self.muted;
                        session.set_muted(self.muted);
                        ui.close();
                    }
                    if menu_item_icon(
                        ui,
                        Some(Glyph::Refresh),
                        tr!("Перезапустить звук", "Restart audio"),
                        "",
                        running
                            && available
                            && !powering_off
                            && session.audio_status() != AudioStatus::Waiting,
                        false,
                    )
                    .clicked()
                    {
                        session.restart_audio();
                        ui.close();
                    }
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
            top_menu(ui, tr!("Захват", "Capture"), 245.0, |ui| {
                if menu_item_icon(ui, Some(Glyph::Camera), tr!("Снимок экрана", "Screen shot"), "Alt+F2", available && self.texture.is_some(), false).clicked() {
                    self.screenshot_requested = true;
                    ui.close();
                    ui.ctx().request_repaint();
                }
                let recording = self.recording.is_some();
                let ready = running && available && !powering_off && self.texture.is_some()
                    && self.session.as_ref().is_ok_and(|s| s.audio_status() == AudioStatus::Playing);
                let label = if recording { tr!("Остановить запись", "Stop recording") } else { tr!("Начать запись…", "Start recording…") };
                if menu_item_icon(ui, Some(Glyph::Video), label, "", recording || ready, false).clicked() {
                    ui.close();
                    if recording { self.finish_recording(); } else { self.start_recording(prefs, native); }
                }
                if live_option(ui, Glyph::Music, tr!("Сохранять стерео WAV без потерь", "Save lossless stereo WAV"), prefs.lossless_audio, available, "")
                    .on_hover_text(tr!("Сохранять исходный 16-битный звук рядом с новыми записями и повторами", "Save original 16-bit audio beside new recordings and replays")).clicked() {
                    prefs.lossless_audio = !prefs.lossless_audio;
                    ui.close();
                }
                let armed = self.replay.buffer.is_some();
                if live_option(ui, Glyph::Video, tr!("Буфер повтора (30 с)", "Keep last 30 seconds"), armed, ready || armed, "").clicked() {
                    ui.close();
                    if armed { self.disable_replay(); } else { self.enable_replay(prefs); }
                }
                if menu_item_icon(ui, Some(Glyph::Video), tr!("Сохранить последние 30 секунд", "Save last 30 seconds"), "Alt+F3", available && armed && self.replay.worker.is_none(), false).clicked() {
                    ui.close();
                    self.replay.requested = true;
                }
                if live_option(ui, Glyph::Folder, tr!("Снимок в папку", "Capture to folder"), prefs.enabled, available, "").clicked() {
                    Self::toggle_capture_folder(prefs);
                    ui.close();
                    ui.ctx().request_repaint();
                }
            });
            settings_menu(ui, tr!("Изображение", "Picture"), 280.0, |ui| {
                if menu_item_icon(ui, Some(Glyph::Fullscreen), tr!("Полный экран", "Full screen"), "F11", available, false).clicked() {
                    ui.close();
                    self.toggle_fullscreen(ui.ctx());
                }
                menu_sep(ui);
                picture::controls(ui, &mut self.picture);
            });
            ui.add_enabled_ui(running && available && !powering_off, |ui| {
                settings_menu(ui, tr!("Клавиатура", "Keyboard"), 252.0, |ui| {
                    self.keyboard().controls(ui, &self.target.client);
                });
            });
            ui.add_enabled_ui(available, |ui| top_menu(ui, "C64", 186.0, |ui| {
                let command = super::super::pane_menu::command_rows(ui, self.target.client.sid_loaded(), machine_ready && !powering_off);
                if command == Some(PaneCommand::Live) && finished && self.keyboard().idle() {
                    restart = true;
                } else if command.is_some() {
                    *chosen = command;
                }
            }));
        });
        restart
    }

    pub(super) fn show_status(&self, ui: &mut Ui, status: &VideoStatus) {
        if self.replay.worker.is_some() { ui.label(tr!("Сохранение повтора…", "Saving replay…")); }
        else if self.replay.buffer.is_some() { ui.weak(tr!("Буфер повтора включён", "Replay buffer on")); }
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
                        AudioStatus::Playing => {}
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
        if keyboard.host_captured() {
            ui.weak(tr!("Esc — отпустить клавиатуру", "Esc to release keyboard"));
        }
    }
}
