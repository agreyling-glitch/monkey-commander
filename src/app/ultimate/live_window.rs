use super::*;

pub(super) fn live_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("ultimate-live-screen")
}

impl UltimateDialog {
    pub(super) fn live_window_ui(
        &mut self,
        ctx: &egui::Context,
        embedded_close: bool,
        prefs: &mut config::LiveCapture,
        ports: &mut [config::JoystickSource; 2],
    ) -> Option<(config::LivePicture, config::Playback)> {
        let mut screen = self.live_screen.take()?;
        screen.keyboard().restore_ports(*ports);
        let title = format!(
            "{} — {}",
            tr!("Экран C64", "Live screen"),
            target_label(&screen.target)
        );
        let mut request = None;
        let mut save_picture = None;
        let embedded_fullscreen = ctx.embed_viewports() && screen.fullscreen;
        let mut draw = |ui: &mut Ui, close: bool, escape: bool| {
            let ctx = ui.ctx().clone();
            let keyboard_escape = screen.take_keyboard_escape();
            let dismissed_preview=!screen.monkey_freeze && (escape || keyboard_escape) && (screen.dismiss_monkey_preview() ||
                (!egui::Popup::is_any_open(&ctx) && screen.freeze_escape()));
            let escape=escape && !dismissed_preview;
            let keyboard_escape=keyboard_escape && !dismissed_preview;
            let toggle_fullscreen = screen.take_fullscreen_shortcut();
            let gaming = std::mem::take(&mut screen.keyboard().toggle_gaming);
            if let Some(action) = self.confirm_machine {
                if close {
                    self.confirm_machine = None;
                } else {
                    let dismiss = escape || take_dialog_close(&ctx);
                    if let Some(confirmed) = self.confirm_machine_ui(&ctx, action, dismiss) {
                        request = Some(confirmed);
                    }
                    return true;
                }
            }
            if self.live_information && !close {
                let mut dismiss = escape || keyboard_escape || take_dialog_close(&ctx);
                let width = 520.0_f32.min(ctx.content_rect().width() - 36.0);
                dialog(&ctx, "ultimate-live-information", width, |ui| {
                    let address = target_label(&screen.target);
                    dialog_header(ui, Glyph::Game, BLUE(), "C64 Ultimate", Some(&address));
                    if let Some(status) = &self.status {
                        egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 180.0).max(80.0))
                            .show(ui, |ui| status.information(ui, &screen.control_target.client));
                    }
                    self.command_feedback(ui);
                    buttons_row(ui, |ui| { dismiss |= ui.button(tr!("Закрыть", "Close")).clicked(); });
                });
                self.live_information = !dismiss;
                return true;
            }
            if screen.monkey_freeze && !close {
                request = screen.monkey_freeze_ui(&ctx, escape || keyboard_escape || take_dialog_close(&ctx), self.pending.is_none(), prefs);
                return true;
            }
            if screen.freeze_diagnostics && !close {
                screen.show_freeze_diagnostics(&ctx, escape || keyboard_escape || take_dialog_close(&ctx));
                return true;
            }
            if !close && !screen.sound_open() {
                if gaming || (toggle_fullscreen && screen.in_game()) {
                    screen.toggle_gaming(&ctx);
                } else if toggle_fullscreen {
                    screen.toggle_fullscreen(&ctx);
                }
            }
            let menu_open = egui::Popup::is_any_open(&ctx);
            if (escape || keyboard_escape) && menu_open {
                egui::Popup::close_all(&ctx);
            }
            if screen.in_game() && !close && !screen.frozen_game() {
                let fresh_escape = escape && !ui.input(|i| i.events.iter().any(|e| matches!(e,
                    egui::Event::Key { key: Key::Escape, pressed: true, repeat: true, .. })));
                screen.game_input(ui, !menu_open && (keyboard_escape || fresh_escape));
            }
            let close = close || (escape && !screen.in_game() && !menu_open && !screen.sound_open());
            let powering_off = self
                .pending
                .as_ref()
                .is_some_and(|p| matches!(p.disk_change, Some(DiskChange::PowerOff)));
            let mut chosen = None;
            let keep = screen.show(ui, close, powering_off, self.pending.is_none(), self.error.is_some(), prefs, &mut chosen, |ui| self.command_feedback(ui));
            match chosen {
                Some(PaneCommand::Machine(action)) if !needs_confirmation(action) => request = Some(Request::Machine(action)),
                Some(PaneCommand::Machine(action)) => self.confirm_machine = Some(action),
                Some(PaneCommand::Eject(drive)) => request = Some(Request::Eject(drive)),
                Some(PaneCommand::DriveCommand(drive, control)) => request = Some(Request::DriveCommand(drive, control)),
                Some(PaneCommand::Performance(change)) => request = Some(Request::Performance(change)),
                Some(PaneCommand::Remount(drive, image, mode)) => request = Some(Request::Remount(drive, image, mode)),
                Some(PaneCommand::Wake) => request = Some(Request::Wake),
                Some(PaneCommand::VideoStandard(mode)) => request = Some(Request::SetVideoStandard(mode)),
                Some(PaneCommand::Joystick(mode)) => request = Some(Request::SetJoystickMode(mode)),
                Some(PaneCommand::Sid(control)) => request = Some(Request::Sid(control)),
                Some(PaneCommand::Reu) => {
                    screen.release_keyboard();
                    self.reu_requested = Some(screen.control_target.clone());
                }
                Some(PaneCommand::Configure) => {
                    screen.release_keyboard();
                    self.config_requested = Some(screen.control_target.clone());
                }
                Some(PaneCommand::InteractiveMenu) => {
                    screen.release_keyboard();
                    self.menu_requested = Some(screen.control_target.clone());
                }
                Some(PaneCommand::Information) => {
                    screen.release_keyboard();
                    self.live_information = true;
                    request = Some(Request::Refresh);
                }
                Some(PaneCommand::Live) => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
                None => {}
            }
            if self.confirm_machine.is_some() {
                screen.release_keyboard();
            }
            if !ui.input(|i| i.pointer.primary_down()) || close {
                save_picture = Some((screen.picture, screen.playback()));
            }
            keep
        };
        let size = vec2(800.0, 680.0);
        let min_size = vec2(360.0, 280.0);
        let keep = if embedded_fullscreen {
            let rect = ctx.content_rect();
            egui::Area::new(Id::unique("ultimate-live-fullscreen"))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.min)
                .movable(false)
                .show(ctx, |ui| {
                    ui.set_min_size(rect.size());
                    ui.set_max_size(rect.size());
                    draw(ui, false, embedded_close)
                }).inner
        } else if ctx.embed_viewports() {
            let mut open = true;
            let window = egui::Window::new(title)
                .id(Id::unique("ultimate-live-screen"))
                .order(egui::Order::Foreground)
                .collapsible(false)
                .open(&mut open)
                .default_size(size.min(ctx.content_rect().size()))
                .min_size(min_size.min(ctx.content_rect().size()))
                .show_with_grip(ctx, |ui| draw(ui, false, embedded_close));
            let keep = window.unwrap_or(true);
            if !open {
                self.confirm_machine = None;
                keep && !screen.request_close()
            } else {
                keep
            }
        } else {
            let builder = egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size(size)
                .with_min_inner_size(min_size)
                .with_resizable(true)
                .with_visible(!crate::tray::window_hidden());
            ctx.show_viewport_immediate(live_viewport_id(), builder, |ui, _| {
                let (close, escape) =
                    ui.input(|i| (i.viewport().close_requested(), i.key_pressed(Key::Escape)));
                draw(ui, close, escape)
            })
        };
        *ports = screen.keyboard().ports();
        if keep {
            self.live_screen = Some(screen);
        } else {
            self.confirm_machine = None;
            self.live_information = false;
            if !ctx.embed_viewports() && !crate::tray::window_hidden() {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
            ctx.request_repaint();
        }
        if let Some(request) = request {
            self.start(ctx, request);
        }
        save_picture
    }
}
