use super::*;
use crate::app::menubar::{action_menu, bar, settings_menu};

// Keep related settings in one popup, including on displays too narrow for flyouts.
fn pages(ui: &mut Ui, id: &str, labels: &[&str]) -> usize {
    // The popup may add or remove its scroll area when the selected page changes height.
    // Keep the selection on the viewport, independent of that temporary child UI.
    let key = egui::Id::unique(("live-menu-page", ui.ctx().viewport_id(), id));
    let mut active = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0);
    ui.horizontal(|ui| {
        ui.spacing_mut().button_padding = vec2(8., 4.);
        ui.spacing_mut().item_spacing.x = 3.;
        for (index, label) in labels.iter().enumerate() {
            if ui.selectable_label(active == index, *label).clicked() {
                active = index;
                ui.data_mut(|d| d.insert_temp(key, index));
            }
        }
    });
    menu_sep(ui);
    active
}

// Keep both input pages the same width when switching between the key grid
// and the port assignments. The selection belongs to this Live View only.
fn input_header(ui: &mut Ui, chosen: &mut Option<PaneCommand>) -> usize {
    let width = (ui.ctx().content_rect().width() - 50.).clamp(310., 376.);
    ui.set_width(width);
    let compact = ui.ctx().content_rect().height() < 420.;
    ui.spacing_mut().item_spacing = vec2(6., if compact { 4. } else { 8. });
    ui.spacing_mut().button_padding = vec2(6., 4.);
    let title = super::super::quick::TITLE;
    let (r, command) = ui.allocate_exact_size(vec2(width, if compact { 29. } else { 38. }), Sense::click());
    command.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title));
    let hot = command.hovered() || command.has_focus();
    let p = ui.painter();
    p.rect(r, 9., if hot { BLUE_SOFT() } else { INPUT_BG() },
        Stroke::new(1., if hot { BLUE() } else { FIELD_BORDER() }), egui::StrokeKind::Inside);
    let icon = Rect::from_center_size(r.left_center() + vec2(20., 0.), vec2(20., 20.));
    icons::glyph(p, icon, Glyph::Terminal, BLUE());
    p.text(r.left_center() + vec2(39., 0.), Align2::LEFT_CENTER, title, semibold(14.), TEXT());
    icons::glyph(p, icon.translate(vec2(width - 40., 0.)), Glyph::ChevronRight, TEXT_SOFT());
    if command.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *chosen = Some(PaneCommand::QuickCommands);
        ui.close();
    }

    let key = egui::Id::unique(("live-menu-page", ui.ctx().viewport_id(), "input"));
    let mut active = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0);
    let (rail, _) = ui.allocate_exact_size(vec2(width, if compact { 30. } else { 36. }), Sense::hover());
    ui.painter().rect_filled(rail, 9., INPUT_BG());
    for (index, (glyph, label)) in [
        (Glyph::Keyboard, tr!("Клавиатура", "Keyboard")),
        (Glyph::Joystick, tr!("Джойстик", "Joystick")),
    ].into_iter().enumerate() {
        let area = Rect::from_min_size(rail.min + vec2(index as f32 * width / 2., 0.), vec2(width / 2., rail.height())).shrink(3.);
        let tab = ui.interact(area, key.with(index), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if tab.clicked() {
            active = index;
            ui.data_mut(|d| d.insert_temp(key, index));
        }
        let selected = active == index;
        tab.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label));
        let ink = if selected { theme::on_accent(BLUE()) } else { TEXT() };
        let p = ui.painter();
        if selected || tab.hovered() || tab.has_focus() {
            p.rect_filled(area, 7., if selected { BLUE() } else { BLUE_SOFT() });
        }
        let text = p.layout_no_wrap(label.to_owned(), semibold(13.), ink);
        let x = area.center().x - (text.size().x + 25.) / 2.;
        icons::glyph(p, Rect::from_center_size(pos2(x + 9., area.center().y), vec2(18., 18.)), glyph, ink);
        p.text(pos2(x + 25., area.center().y), Align2::LEFT_CENTER, label, semibold(13.), ink);
    }
    active
}

impl LiveScreen {
    pub(super) fn joystick_controls(&self, ui: &mut Ui, ready: bool, chosen: &mut Option<PaneCommand>) {
        ui.set_width((ui.ctx().content_rect().width() - 50.).clamp(310., 376.));
        let compact = ui.ctx().content_rect().height() < 420.;
        ui.spacing_mut().item_spacing = vec2(7., if compact { 3. } else { 6. });
        if !compact { ui.add_space(2.); }
        egui::Frame::NONE.fill(INPUT_BG()).stroke(Stroke::new(1., FIELD_BORDER())).inner_margin(Margin::symmetric(9, if compact { 3 } else { 7 }))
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
        sets: &[DiskSet],
        chosen: &mut Option<PaneCommand>,
    ) -> bool {
        let running = matches!(status, VideoStatus::Waiting);
        let finished = matches!(status, VideoStatus::Stopped | VideoStatus::Failed(_));
        let available = !close && !self.closing && !self.restart_pending && self.folder_picker.is_none();
        let mut restart = false;
        bar(ui, "ultimate-live-menubar", |ui| {
            let width = ui.available_width();
            let icon = |glyph: Glyph| (width >= tr!(670., 570.)).then_some(glyph);
            ui.spacing_mut().button_padding.x = if width < 400. { 3. } else { 7. };
            let quick = width >= tr!(525., 450.);
            action_menu(ui, icon(Glyph::Video), tr!("Поток", "Stream"), 255.0, |ui| {
                menubar::group_heading(ui, tr!("Подключение", "Connection"));
                if finished {
                    if menubar::context_item(ui, Glyph::Video,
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
                } else if menubar::context_item(ui, Glyph::StopPlayback,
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
                #[cfg(windows)]
                if menubar::context_item(ui, Glyph::Gear, firewall::action_label(), "",
                    available && !powering_off && !self.firewall_open(), false).clicked() {
                    self.configure_firewall();
                    ui.close();
                }
                menu_sep(ui);
                if menubar::context_item(ui, Glyph::Game, tr!("Игровой режим", "Gaming Mode"),
                    "Ctrl+F11", available && running && !powering_off, false).clicked() {
                    ui.close();
                    self.toggle_gaming(ui.ctx());
                }
                menubar::group_heading(ui, tr!("Задержка потока", "Stream latency"));
                for (profile, hint) in [
                    (LatencyProfile::Quality,
                        tr!("Полные эффекты, буфер звука 24 мс", "Full effects and a 24 ms audio buffer target")),
                    (LatencyProfile::Balanced,
                        tr!("Полные эффекты, буфер звука 12 мс", "Full effects, later frame pickup and a 12 ms audio buffer target")),
                    (LatencyProfile::LowLatency,
                        tr!("Упрощённые эффекты ЭЛТ только при просмотре, буфер звука 8 мс",
                            "Lighter live CRT effects and an 8 ms audio buffer target. Try Balanced if sound breaks up.")),
                ] {
                    if live_option(ui, Glyph::Video, latency_label(profile), self.latency == profile, available, "")
                        .on_hover_text(hint).clicked() {
                        self.set_latency(profile);
                        ui.close();
                    }
                }
                if live_option(ui, Glyph::Info, tr!("Диагностика потока", "Performance diagnostics"),
                    self.diagnostics.is_some(), available, "").clicked() {
                    self.toggle_diagnostics(ui);
                    ui.close();
                }
                menu_sep(ui);
                if menubar::context_item(ui, Glyph::Gear, tr!("Настройки экрана C64…", "Live View settings…"), "", available, false).clicked() {
                    self.release_keyboard();
                    self.profile_open = true;
                    ui.close();
                }
                if let Ok(session) = &self.session {
                    if running && self.texture.is_some() {
                        let standard = if native[1] == 240 { "NTSC" } else { "PAL" };
                        menu_sep(ui);
                        menubar::group_heading(ui, &format!("{standard}  ·  {} × {}", native[0], native[1]));
                    }
                    if running && session.is_multicast() {
                        menubar::group_heading(ui, tr!("Групповая рассылка в LAN", "LAN multicast"));
                    }
                }
            });
            settings_menu(ui, icon(Glyph::Camera), tr!("Захват", "Capture"), 245.0, |ui| {
                menubar::group_heading(ui, tr!("Снимки", "Screenshots"));
                if menubar::context_item(ui, Glyph::Camera, tr!("Снимок экрана", "Screen shot"), "Alt+F2", available && self.texture.is_some(), false).clicked() {
                    self.screenshot_requested = true;
                    ui.close();
                    ui.ctx().request_repaint();
                }
                if live_option(ui, Glyph::Folder, tr!("Снимок в папку", "Capture to folder"), prefs.enabled, available, "").clicked() {
                    self.toggle_capture_folder(ui.ctx(), prefs);
                    ui.close();
                    ui.ctx().request_repaint();
                }
                if self.keyboard().checkpoint_linked {
                    context_group(ui, tr!("Состояния игры", "Game save states"));
                    let mut keys = self.keyboard();
                    ui.checkbox(&mut keys.checkpoint_keys, "Use F6 / F8 for save states")
                        .on_hover_text("While enabled these keys are reserved for quick save and load.");
                    for (load, label, key) in [(false, "Quick save", "F6"), (true, "Quick load", "F8")] {
                        if menubar::context_item(ui, Glyph::Game, label, if keys.checkpoint_keys { key } else { "" },
                            machine_ready && available && !powering_off && (load || keys.freeze.enabled()), false).clicked() {
                            keys.checkpoint_load = Some(load);
                            ui.close();
                            ui.ctx().request_repaint();
                        }
                    }
                }
                context_group(ui, tr!("Запись", "Recording"));
                let recording = self.recording.is_some();
                let ready = running && available && !powering_off && self.texture.is_some()
                    && self.session.as_ref().is_ok_and(|s| s.audio_status() == AudioStatus::Playing);
                let label = if recording { tr!("Остановить запись", "Stop recording") } else { tr!("Начать запись…", "Start recording…") };
                let can_start = ready && machine_ready && self.finishing.is_none() && !self.control_target.client.video_standard_busy();
                if menubar::context_item(ui, Glyph::Video, label, "", recording || can_start, false).clicked() {
                    ui.close();
                    if recording { self.finish_recording(); } else { self.start_recording(ui.ctx(), prefs, native); }
                }
                let settings = tr!("Параметры записи", "Recording settings");
                if available && !recording {
                    super::super::pane_menu::submenu(ui, Glyph::Gear, settings, |ui| {
                        menu_scroll(ui, |ui| capture::settings(ui, prefs));
                    });
                } else {
                    menubar::context_item(ui, Glyph::Gear, settings, "›", false, false);
                }
                context_group(ui, tr!("Повтор", "Replay"));
                let armed = self.replay.buffer.is_some();
                if live_option(ui, Glyph::Video, tr!("Мгновенный повтор", "Instant replay"), armed, ready || armed, "").clicked() {
                    ui.close();
                    if armed {
                        self.disable_replay();
                    } else if prefs.folder.is_some() {
                        self.enable_replay();
                    } else {
                        self.choose_capture_folder(ui.ctx(), prefs, capture::FolderPurpose::Replay);
                    }
                }
                if armed && live_option(ui, Glyph::Video, tr!("Шкала повтора", "Replay timeline"), self.replay.visible, true, "").clicked() {
                    self.replay.visible = !self.replay.visible;
                    if !self.replay.visible { self.replay.live(); }
                    ui.close();
                }
                if menubar::context_item(ui, Glyph::Video, tr!("Сохранить последние 30 секунд", "Save last 30 seconds"), "Alt+F3", available && armed && self.replay.worker.is_none(), false).clicked() {
                    ui.close();
                    self.replay.requested = true;
                }
            });
            settings_menu(ui, icon(Glyph::Image), tr!("Медиа", "Media"), 280., |ui| {
                if pages(ui, "media", &[tr!("Изображение", "Picture"), tr!("Звук", "Audio")]) == 1 {
                    self.audio_menu(ui, running && available && !powering_off, available && machine_ready && !powering_off);
                    return;
                }
                menubar::group_heading(ui, tr!("Экран", "Display"));
                if menubar::context_item(ui, Glyph::Fullscreen, tr!("Полный экран", "Full screen"), "F11", available, false).clicked() {
                    ui.close();
                    self.toggle_fullscreen(ui.ctx());
                }
                menu_sep(ui);
                if menu_scroll(ui, |ui| picture::controls(ui, &mut self.picture, &mut self.immersion, !self.monitor_off && self.texture.is_some())) {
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
            ui.add_enabled_ui(running && available && !powering_off, |ui| {
                settings_menu(ui, icon(Glyph::Keyboard), tr!("Ввод", "Input"), 310., |ui| {
                    if input_header(ui, chosen) == 0 {
                        self.keyboard().controls(ui, &self.target.client);
                    } else {
                        self.joystick_controls(ui, machine_ready, chosen);
                    }
                });
            });
            ui.add_enabled_ui(available, |ui| settings_menu(ui, icon(Glyph::Microchip), tr!("Машина", "Machine"), 318., |ui| {
                let ready = machine_ready && !powering_off;
                match pages(ui, "machine", &["C64", tr!("Диски", "Drives"), tr!("Производительность", "Performance")]) {
                    1 => {
                        if let Some(cmd) = super::super::drives::menu(ui, &self.control_target, ready, sets) {
                            *chosen = Some(cmd);
                            ui.close();
                        }
                        return;
                    }
                    2 => {
                        super::super::firmware_control(ui, &self.control_target, Feature::Performance, |ui| {
                            if let Some(cmd) = super::super::performance::menu(ui, &self.control_target, ready) {
                                *chosen = Some(cmd);
                                ui.close();
                            }
                        });
                        return;
                    }
                    _ => {}
                }
                let command = super::super::pane_menu::command_rows(
                    ui, &self.control_target,
                    ready, false, false, sets,
                );
                if command == Some(PaneCommand::Live) && finished && self.keyboard().idle() {
                    restart = true;
                } else if command.is_some() {
                    *chosen = command;
                }
            }));
            if quick {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(available, |ui| {
                        if icon_btn(ui, Glyph::Fullscreen, TEXT(), tr!("Полный экран (F11)", "Full screen (F11)")).clicked() {
                            self.toggle_fullscreen(ui.ctx());
                        }
                        let (icon, tint, tip) = if self.playback.muted {
                            (Glyph::Mute, ORANGE, tr!("Включить звук", "Unmute"))
                        } else {
                            (Glyph::Music, TEXT(), tr!("Выключить звук", "Mute"))
                        };
                        if icon_btn(ui, icon, tint, tip).clicked() {
                            self.playback.muted = !self.playback.muted;
                        }
                        ui.add_enabled_ui(self.texture.is_some(), |ui| {
                            if icon_btn(ui, Glyph::Camera, TEXT(), tr!("Снимок экрана (Alt+F2)", "Screen shot (Alt+F2)")).clicked() {
                                self.screenshot_requested = true;
                                ui.ctx().request_repaint();
                            }
                        });
                        // Keep the three existing buttons in place on narrow windows.
                        if ui.available_width() >= 40. {
                            self.joystick_mode.quick_swap(ui, machine_ready && !powering_off, chosen);
                        }
                        ui.separator();
                    });
                });
            }
        });
        restart
    }

    pub(super) fn show_status(&mut self, ui: &mut Ui, status: &VideoStatus, silent: bool) {
        if self.folder_picker.is_some() {
            ui.spinner();
            ui.label(tr!("Выбор папки…", "Choosing folder…"));
            if ui.button(tr!("Отмена", "Cancel")).clicked() { self.folder_picker = None; }
        }
        if self.replay.buffer.is_some() { ui.weak(tr!("Буфер повтора включён", "Replay buffer on")); }
        if self.recording.is_some() { ui.colored_label(RED, tr!("● Запись", "● Recording")); }
        if let Some(message) = &self.capture_message { ui.label(message); }
        match status {
            _ if self.restart_pending => {
                ui.spinner();
                ui.weak(tr!("Перезапуск потока…", "Restarting stream…"));
            }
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
                if silent {
                    #[cfg(windows)]
                    self.firewall_status(ui);
                    #[cfg(not(windows))]
                    ui.colored_label(YELLOW, tr!(
                        "Нет видеопакетов. Проверьте Ethernet и доступ для входящего UDP.",
                        "No video packets. Check Ethernet and allow incoming UDP."));
                } else if self.video_timed_out() {
                    ui.colored_label(YELLOW, if self.last_frame.is_some() {
                        tr!("Нет новых кадров. Проверьте Ethernet-подключение Ultimate.",
                            "No new frames. Check the Ultimate’s Ethernet connection.")
                    } else {
                        tr!("Видеопакеты поступают, но нет полного кадра. Проверьте Ethernet.",
                            "Video packets received, but no complete frame. Check Ethernet.")
                    });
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
                            if self.monitor_off {
                                ui.weak(tr!("Монитор выключен", "Monitor off"));
                            } else if self.playback.muted || self.playback.volume == 0 {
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
