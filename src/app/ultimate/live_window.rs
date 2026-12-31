use super::*;
use crate::config::live_profiles::Placement;

pub(super) fn live_viewport_id(target: &UltimateTarget) -> egui::ViewportId {
    #[cfg(any(windows, target_os = "linux"))]
    if process::is_child() { return egui::ViewportId::ROOT; }
    // A Wi-Fi control connection can use a separate Ethernet endpoint for video.
    let host = match &target.live {
        remote::LiveRoute::Ethernet(host, _) => host,
        _ => &target.site.host,
    };
    egui::ViewportId::from_hash_of(("ultimate-live-screen", host.to_ascii_lowercase(), target.http_port))
}

impl UltimateDialog {
    fn live_title(screen: &LiveScreen) -> String {
        format!("{} — {}", tr!("Экран C64", "Live screen"), target_label(&screen.target))
    }

    fn live_viewport(ctx: &egui::Context, title: String, initial: Option<Placement>) -> egui::ViewportBuilder {
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(Self::live_size(initial))
            .with_min_inner_size([360., 280.])
            .with_resizable(true)
            .with_visible(!crate::tray::window_hidden());
        if let Some(pos) = initial.and_then(|w| live_profile::position(w, ctx)) {
            builder = builder.with_position(pos);
        }
        #[cfg(target_os = "linux")]
        let builder = builder.with_app_id(crate::linux_display::APP_ID);
        builder
    }

    pub(super) fn live_size(initial: Option<Placement>) -> egui::Vec2 {
        initial.map_or(vec2(800., 680.), |w| vec2(w.width as f32, w.height as f32))
    }

    #[cfg(target_os = "linux")]
    pub(super) fn defer_live_window(&self, ctx: &egui::Context) -> bool {
        let Some(app) = crate::linux_display::deferred_app(ctx) else { return false };
        let Some(screen) = self.live_screen.as_ref() else { return false };
        let id = live_viewport_id(&screen.target);
        let builder = Self::live_viewport(ctx, Self::live_title(screen), self.profile.initial);
        ctx.show_viewport_deferred(id, builder, move |ui, _| {
            if let Some(app) = app.upgrade() {
                app.lock().unwrap().draw_deferred_live_window(ui, id);
            }
        });
        true
    }

    pub(super) fn live_window_ui(
        &mut self,
        ctx: &egui::Context,
        embedded_close: bool,
        deferred: Option<&mut Ui>,
        prefs: &mut config::LiveCapture,
        ports: &mut [config::JoystickSource; 2],
        sets:&[DiskSet],
        mut drawer: Option<quick::Drawer<'_>>,
        profiles: &config::live_profiles::Profiles,
        defaults: config::live_profiles::Preferences,
    ) -> Option<(config::LivePicture, config::Playback)> {
        let mut screen = self.live_screen.take()?;
        let sets = if self.set_editor.is_none() { sets } else { &[] };
        let active = [Drive::A, Drive::B].map(|drive| {
            DiskSet::find(sets, &screen.control_target.client, drive).filter(|s| s.confirmed.is_some())
        });
        screen.keyboard().disk_shortcuts=drawer.is_none() && active.iter().any(Option::is_some);
        let viewport = live_viewport_id(&screen.target);
        if self.last_live_settings.is_none() {
            screen.keyboard().restore_ports(*ports);
            self.last_live_settings = Some((screen.picture, screen.playback()));
        }
        let previous_ports = screen.keyboard().ports();
        let title = Self::live_title(&screen);
        let mut request = None;
        let mut save_picture = None;
        let embedded_fullscreen = ctx.embed_viewports() && screen.fullscreen;
        let initial = self.profile.initial;
        let mut draw = |ui: &mut Ui, close: bool, escape: bool| {
            let ctx = ui.ctx().clone();
            self.profile.track(ui, screen.fullscreen || screen.in_game(), close);
            let step=screen.keyboard().disk_step.take();
            // The inline firewall form owns Esc, including in Gaming Mode.
            let firewall_open = screen.firewall_open();
            let escape = escape && !firewall_open;
            let keyboard_escape = screen.take_keyboard_escape() && !firewall_open;
            let dismiss_drawer = drawer.is_some() && (escape || keyboard_escape);
            let escape = escape && drawer.is_none();
            let keyboard_escape = keyboard_escape && drawer.is_none();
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
            if screen.profile_open && !close {
                live_profile::controls(&ctx, profiles, &mut self.profile, defaults, &mut screen,
                    escape || keyboard_escape || take_dialog_close(&ctx));
                save_picture = Some((screen.picture, screen.playback()));
                return true;
            }
            if self.live_information && !close {
                let mut dismiss = escape || keyboard_escape || take_dialog_close(&ctx);
                let width = 520.0_f32.min(ctx.content_rect().width() - 36.0);
                dialog(&ctx, "ultimate-live-information", width, |ui| {
                    let address = target_label(&screen.target);
                    dialog_header(ui, Glyph::Game, BLUE(), "C64 Ultimate", Some(&address));
                    if let Some(status) = &self.status {
                        egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 180.0).max(80.0))
                            .show(ui, |ui| {
                                connections::view::live_capabilities(ui,&screen.control_target,status,&mut self.live_capability);
                                status.information(ui, &screen.control_target.client)
                            });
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
            if !firewall_open && drawer.is_none() && screen.in_game() && !close && !screen.frozen_game() {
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
            if !close && !screen.frozen_game() && !menu_open && self.pending.is_none()
                && let Some(primary) = active.iter().flatten().next()
                && let Some(next) = step
            {
                request = primary.step(next).map(Request::MountSet);
            }
            let keep = screen.show(ui, close, powering_off, self.pending.is_none(), self.error.is_some(),
                prefs, sets, drawer.as_mut().map(|d| (d, dismiss_drawer)), &mut chosen,
                |ui| self.command_feedback(ui));
            match chosen {
                Some(PaneCommand::Machine(action)) if !needs_confirmation(action) => request = Some(Request::Machine(action)),
                Some(PaneCommand::Machine(action)) => self.confirm_machine = Some(action),
                Some(PaneCommand::Eject(drive)) => request = Some(Request::Eject(drive)),
                Some(PaneCommand::DriveCommand(drive, control)) => request = Some(Request::DriveCommand(drive, control)),
                Some(PaneCommand::Performance(change)) => request = Some(Request::Performance(change)),
                Some(PaneCommand::Remount(drive, image, mode)) => request = Some(Request::Remount(drive, image, mode)),
                Some(PaneCommand::Recent(drive, item)) => request = Some(Request::Recent(drive, item)),
                Some(PaneCommand::Wake) => request = Some(Request::Wake),
                Some(PaneCommand::VideoStandard(mode)) => request = Some(Request::SetVideoStandard(mode)),
                Some(PaneCommand::Joystick(mode)) => request = Some(Request::SetJoystickMode(mode)),
                Some(PaneCommand::Sid(control)) => request = Some(Request::Sid(control)),
                Some(PaneCommand::QuickCommands) => {
                    screen.keyboard().suspend_for_menu();
                    self.quick_requested = Some(screen.control_target.clone());
                }
                Some(PaneCommand::Lighting) => {
                    screen.release_keyboard();
                    self.lighting_requested = Some(screen.control_target.clone());
                }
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
                Some(PaneCommand::SelectDisk(drive, expected, image)) => {
                    request = DiskSet::find(sets, &screen.control_target.client, drive)
                        .and_then(|s| s.selection(&expected, &image))
                        .map(Request::MountSet);
                }
                Some(PaneCommand::DiskSets) => unreachable!("only offered by the file manager"),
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
        let native_input = |ui: &Ui| ui.input(|i| (i.viewport().close_requested(), i.key_pressed(Key::Escape)));
        let keep = if let Some(ui) = deferred {
            let (close, escape) = native_input(ui);
            draw(ui, close || embedded_close, escape)
        } else if embedded_fullscreen {
            let rect = ctx.content_rect();
            egui::Area::new(Id::unique(("ultimate-live-fullscreen", viewport)))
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
                .id(Id::unique(("ultimate-live-screen", viewport)))
                .order(egui::Order::Foreground)
                .collapsible(false)
                .open(&mut open)
                .default_size(Self::live_size(initial).min(ctx.content_rect().size()))
                .min_size(vec2(360., 280.).min(ctx.content_rect().size()))
                .show_with_grip(ctx, |ui| draw(ui, false, embedded_close));
            let keep = window.unwrap_or(true);
            if !open {
                self.confirm_machine = None;
                keep && !screen.request_close()
            } else {
                keep
            }
        } else {
            let builder = Self::live_viewport(ctx, title, initial);
            ctx.show_viewport_immediate(viewport, builder, |ui, _| {
                let (close, escape) = native_input(ui);
                draw(ui, close, escape)
            })
        };
        // Only report changes made in this viewer.
        let bindings = screen.keyboard().ports();
        if bindings != previous_ports {
            *ports = bindings;
        }
        if let Some(current) = save_picture {
            if self.last_live_settings == Some(current) {
                save_picture = None;
            }
            self.last_live_settings = Some(current);
        }
        if keep {
            self.live_screen = Some(screen);
        } else {
            self.confirm_machine = None;
            self.live_information = false;
            self.last_live_settings = None;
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
