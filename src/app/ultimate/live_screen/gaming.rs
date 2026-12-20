//! Gaming Mode is local to one Live View window. The C64 continues running in the menu.
use super::*;
use config::JoystickSource as Source;
use config::monitors::{self, Cabinet, Look};

mod menu;
use menu::{Action, Page};

pub(super) struct Mode {
    fullscreen: bool,
    latency: LatencyProfile,
    timeline: bool,
    page: Option<Page>,
    selected: usize,
    buttons: u8,
    edges: u8,
    hud: bool,
    sampled: Instant,
    frames: u32,
    rates: String,
    last_motion: f64,
    message: Option<String>,
    toast: Option<(String, Instant)>,
}

impl Mode {
    fn open(&mut self, page: Page) {
        self.page = Some(page);
        self.selected = 0;
    }

    fn back(&mut self) {
        match self.page {
            Some(Page::Home) => self.page = None,
            Some(Page::Port(_)) => self.open(Page::Input),
            Some(Page::Surround | Page::Presets) => self.open(Page::Display),
            _ => self.open(Page::Home),
        }
    }
}

impl LiveScreen {
    pub(in crate::app::ultimate) fn in_game(&self) -> bool {
        self.gaming.is_some()
    }

    pub(super) fn game_menu_open(&self) -> bool {
        self.gaming.as_ref().is_some_and(|g| g.page.is_some())
    }

    pub(super) fn toggle_diagnostics(&mut self, ui: &Ui) {
        if let Some(stats) = self.diagnostics.take() {
            stats.release(ui);
        } else {
            self.diagnostics = Some(Default::default());
        }
    }

    pub(in crate::app::ultimate) fn toggle_gaming(&mut self, ctx: &egui::Context) {
        egui::Popup::close_all(ctx);
        if let Some(game) = self.gaming.take() {
            self.set_latency(game.latency);
            if self.fullscreen != game.fullscreen {
                self.toggle_fullscreen(ctx);
            }
            if !game.timeline && self.replay.visible {
                self.replay.live();
            }
            self.replay.visible = game.timeline && self.replay.buffer.is_some();
            ctx.set_cursor_icon(egui::CursorIcon::Default);
        } else {
            if self.closing
                || self.folder_picker.is_some()
                || !self
                    .session
                    .as_ref()
                    .is_ok_and(|s| s.status() == VideoStatus::Waiting)
            {
                return;
            }
            let now = Instant::now();
            let buttons = self.keyboard().menu_buttons();
            self.gaming = Some(Mode {
                fullscreen: self.fullscreen,
                latency: self.latency,
                timeline: self.replay.visible,
                page: None,
                selected: 0,
                buttons,
                edges: 0,
                hud: false,
                sampled: now,
                frames: 0,
                rates: "— FPS".to_owned(),
                last_motion: ctx.input(|i| i.time),
                message: self.capture_message.clone(),
                toast: Some((
                    tr!(
                        "Игровой режим   ·   Esc или Start — меню",
                        "Gaming Mode   ·   Esc or Start for menu"
                    )
                    .into(),
                    now,
                )),
            });
            if self.replay.reviewing() {
                self.replay.live();
            }
            self.replay.visible = false;
            self.set_latency(LatencyProfile::LowLatency);
            if !self.fullscreen {
                self.toggle_fullscreen(ctx);
            }
        }
        ctx.request_repaint();
    }

    pub(in crate::app::ultimate) fn game_input(&mut self, ui: &Ui, escape: bool) {
        let focused = ui.input(|i| i.focused);
        let buttons = self.keyboard().menu_buttons();
        if self.game_menu_open() {
            self.keyboard().block_menu_buttons();
        }
        let Some(game) = &mut self.gaming else { return };
        game.edges = buttons & !game.buttons;
        game.buttons = buttons;
        if !focused || self.folder_picker.is_some() {
            game.edges = 0;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(32));
        if escape || game.edges & 128 != 0 {
            if game.page.is_some() && game.edges & 128 != 0 {
                game.page = None;
            } else if game.page.is_none() && self.replay.visible {
                self.replay.live();
                self.replay.visible = false;
            } else {
                game.back();
            }
            game.edges = 0;
            ui.ctx().request_repaint();
        } else if game.page.is_some() && game.edges & 32 != 0 {
            game.back();
        }
    }

    pub(super) fn game_menu(
        &mut self,
        ui: &mut Ui,
        prefs: &config::LiveCapture,
        ready: bool,
        running: bool,
    ) {
        let Some(action) = menu::show(self, ui, ready, running) else {
            return;
        };
        ui.ctx().request_repaint();
        let game = self.gaming.as_mut().unwrap();
        match action {
            Action::Page(page) => game.open(page),
            Action::Back => game.back(),
            Action::Exit => self.toggle_gaming(ui.ctx()),
            Action::Hud => {
                game.hud = !game.hud;
                game.sampled = Instant::now();
                game.frames = 0;
            }
            Action::Stats => self.toggle_diagnostics(ui),
            Action::Checkpoint(load) => {
                game.page = None;
                self.keyboard().checkpoint_load = Some(load);
            }
            Action::Screenshot => {
                self.screenshot_requested = true;
                game.page = None;
            }
            Action::Replay => {
                if self.replay.buffer.is_some() {
                    self.disable_replay();
                } else if prefs.folder.is_some() {
                    self.enable_replay();
                    self.replay.visible = false;
                } else {
                    game.page = None;
                    self.choose_capture_folder(ui.ctx(), prefs, capture::FolderPurpose::Replay);
                }
            }
            Action::Timeline => {
                game.page = None;
                self.replay.visible = true;
            }
            Action::Clip => {
                game.page = None;
                self.replay.requested = true;
            }
            Action::Visualiser => self.music.visible = !self.music.visible,
            Action::Lighting => self.music.toggle_lighting(),
            Action::Mute => self.playback.muted = !self.playback.muted,
            Action::Volume(delta) => {
                self.playback.volume = self.playback.volume.saturating_add_signed(delta).min(100);
                self.playback.muted = false;
            }
            Action::Crt => self.picture.crt = !self.picture.crt,
            Action::Preset(look) => look.apply(&mut self.picture),
            Action::Cabinet(cabinet) => {
                self.picture.vintage.fullscreen = cabinet.is_some();
                if let Some(model) = cabinet {
                    self.picture.select_cabinet(model);
                }
            }
            Action::Latency(profile) => self.set_latency(profile),
            Action::Swap => {
                let mut keyboard = self.keyboard();
                let [a, b] = keyboard.ports();
                keyboard.restore_ports([b, a]);
            }
            Action::Assign(port, source) => {
                game.open(Page::Input);
                let mut keyboard = self.keyboard();
                let mut ports = keyboard.ports();
                if ports[1 - port] == source {
                    ports[1 - port] = Source::Off;
                }
                ports[port] = source;
                keyboard.restore_ports(ports);
            }
        }
    }

    pub(super) fn game_hud(&mut self, ui: &Ui, canvas: Rect, fresh: bool, status: &VideoStatus) {
        let Some(game) = &mut self.gaming else { return };
        let now = Instant::now();
        if self.capture_message != game.message {
            game.message = self.capture_message.clone();
            game.toast = game.message.clone().map(|text| (text, now));
        }
        if game.hud {
            game.frames += u32::from(fresh);
        }
        let elapsed = now.duration_since(game.sampled).as_secs_f32();
        if game.hud && elapsed >= 1. {
            let audio = self.session.as_ref().ok().and_then(|s| s.diagnostics().1);
            game.rates = format!("{:.0} FPS", game.frames as f32 / elapsed);
            if let Some(ms) = audio {
                game.rates
                    .push_str(&trf!("   ·   Звук {ms:.0} мс", "   ·   Audio {ms:.0} ms"));
            }
            game.frames = 0;
            game.sampled = now;
        }
        if game.page.is_some() || self.replay.visible || self.folder_picker.is_some() {
            return;
        }
        let time = ui.input(|i| i.time);
        if ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down()) {
            game.last_motion = time;
        }
        if time - game.last_motion > 2.
            && canvas.contains(
                ui.input(|i| i.pointer.hover_pos())
                    .unwrap_or(canvas.center()),
            )
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }
        let painter = ui
            .painter()
            .with_clip_rect(canvas.intersect(ui.clip_rect()));
        let badge = |text: String, bottom: bool| {
            let label = painter.layout(
                text,
                semibold(12.),
                Color32::WHITE,
                (canvas.width() - 48.).max(1.),
            );
            let size = label.size() + vec2(24., 14.);
            let pos = if bottom {
                canvas.center_bottom() - vec2(size.x / 2., size.y + 16.)
            } else {
                canvas.left_top() + vec2(12., 12.)
            };
            painter.rect_filled(
                Rect::from_min_size(pos, size),
                7,
                Color32::from_black_alpha(210),
            );
            painter.galley(pos + vec2(12., 7.), label, Color32::WHITE);
        };
        if game.hud {
            let ports = self.keyboard.lock().unwrap().joystick_summary();
            let mut text = format!("{}   ·   {ports}", game.rates);
            if self.recording.is_some() {
                text.push_str("   ● REC");
            }
            if self.replay.buffer.is_some() {
                text.push_str(tr!("   ● ПОВТОР", "   ● REPLAY"));
            }
            badge(text, false);
        }
        if let VideoStatus::Failed(error) = status {
            badge(error.clone(), true);
        } else if let Some((text, at)) = &game.toast
            && at.elapsed() < Duration::from_secs(4)
        {
            badge(text.clone(), true);
        }
    }
}
