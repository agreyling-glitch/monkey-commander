//! A native preview of the selected Ultimate's picture and stereo sound.
mod capture;
mod diagnostics;
mod freeze_diagnostics;
mod monkey_freeze;
mod gpu;
mod gaming;
mod vic_compute;
mod export_progress;
mod sound;
mod replay;
mod keycaps;
mod monitor;
mod music;
mod vintage;
mod menus;
#[cfg(windows)]
mod firewall;
mod joystick_mode;
pub(super) mod picture;
use super::keyboard::KeyboardCapture;
use super::*;
use crate::config::LivePicture;
use monkey_commander_infra::ultimate::audio::AudioStatus;
use monkey_commander_infra::ultimate::live::{LatencyProfile, LiveVideo, SidStatus, VideoStatus};
use monkey_commander_infra::ultimate::video::IndexedFrame;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const VIDEO_TIMEOUT: Duration = Duration::from_secs(4);

fn latency_label(profile: LatencyProfile) -> &'static str {
    match profile {
        LatencyProfile::Quality => tr!("Качество", "Quality"),
        LatencyProfile::Balanced => tr!("Баланс", "Balanced"),
        LatencyProfile::LowLatency => tr!("Низкая задержка", "Low Latency"),
    }
}

pub(super) struct LiveScreen {
    pub(super) sid_panel: sid_player::LivePanel,
    pub(super) profile_open: bool,
    pub(super) target: UltimateTarget,
    pub(super) control_target: UltimateTarget,
    pub(super) freeze_diagnostics: bool,
    pub(super) monkey_freeze: bool,
    monkey_version: monkey_freeze::Version,
    monkey_game: monkey_freeze::Setup,
    skip_load_confirmation: bool,
    monkey_link: Option<monkey_freeze::Link>,
    pub(super) session: Result<LiveVideo, String>,
    texture: Option<egui::TextureHandle>,
    indices: Option<IndexedFrame>,
    diagnostics: Option<Box<diagnostics::Overlay>>,
    latency: LatencyProfile,
    gaming: Option<gaming::Mode>,
    history: monkey_commander_infra::ultimate::recording::PhosphorHistory,
    recording: Option<capture::Active>,
    folder_picker: Option<(capture::FolderPurpose, FolderPicker)>,
    finishing: Option<(PathBuf, monkey_commander_infra::ultimate::recording::Recording)>,
    replay: replay::ReplayCapture,
    screenshot_requested: bool,
    captured_image: Arc<Mutex<Option<(Option<PathBuf>, Result<egui::ColorImage, String>)>>>,
    capture_message: Option<String>,
    monitor_artwork: Option<monitor::Artwork>,
    monitor_off: bool,
    immersion: vintage::Immersion,
    waiting_since: Option<Instant>,
    last_frame: Option<Instant>,
    #[cfg(windows)]
    firewall: firewall::Help,
    restart_pending: bool,
    resume_native_sid: bool,
    closing: bool,
    pub(super) fullscreen: bool,
    playback: config::Playback,
    sound: sound::Panel,
    music: music::Music,
    pub(super) picture: LivePicture,
    keyboard: Arc<Mutex<KeyboardCapture>>,
    joystick_mode: joystick_mode::ModeStatus,
}

impl LiveScreen {
    pub(super) fn offline_block(&self) -> Option<&'static str> {
        if self.recording.is_some() || self.finishing.is_some() || self.replay.buffer.is_some() || self.replay.worker.is_some() || self.folder_picker.is_some() {
            Some("Finish recording or reviewing the capture in Live View first.")
        } else if self.frozen_game() || self.monkey_link.is_some() || self.monkey_freeze || self.freeze_diagnostics {
            Some("Finish the game or freeze session and close Live View first.")
        } else if self.restart_pending {
            Some("Wait for Live View to finish restarting.")
        } else {None}
    }

    pub(super) fn stream_failure(&self) -> Option<String> {
        match self.session.as_ref().ok()?.status() {
            VideoStatus::Failed(error)=>Some(error),
            _=>None
        }
    }

    pub(super) fn open(
        target: UltimateTarget,
        ctx: &egui::Context,
        picture: LivePicture,
        playback: config::Playback,
    ) -> Self {
        let viewport = live_viewport_id(&target);
        let wake = waker(ctx);
        #[cfg(target_os = "linux")]
        let wake = if crate::linux_display::deferred_app(ctx).is_some() {
            let ctx = ctx.clone();
            Waker::new(move || ctx.request_repaint_of(viewport))
        } else {
            wake
        };
        let session = LiveVideo::start(target.client.clone(), target.site.host.clone(), wake);
        if let Ok(session) = &session {
            session.set_playback(playback);
        }
        Self {
            profile_open: false,
            sid_panel: Default::default(),
            control_target: target.clone(),
            target,
            session,
            texture: None,
            indices: None,
            diagnostics: {
                #[cfg(all(any(windows, target_os = "linux"), feature = "live-benchmark"))]
                if std::env::var_os("MC_BENCH_PORTS").is_some() { Some(Default::default()) } else { None }
                #[cfg(not(all(any(windows, target_os = "linux"), feature = "live-benchmark")))]
                None
            },
            freeze_diagnostics: false,
            monkey_freeze: false,
            monkey_version: Default::default(),
            monkey_game: Default::default(),
            skip_load_confirmation: false,
            monkey_link: None,
            latency: LatencyProfile::default(),
            gaming: None,
            history: Default::default(),
            recording: None,
            folder_picker: None,
            finishing: None,
            replay: Default::default(),
            screenshot_requested: false,
            capture_message: None,
            captured_image: Default::default(),
            monitor_artwork: None,
            monitor_off: false,
            immersion: Default::default(),
            waiting_since: None,
            last_frame: None,
            #[cfg(windows)]
            firewall: Default::default(),
            restart_pending: false,
            resume_native_sid: false,
            closing: false,
            fullscreen: false,
            playback,
            sound: Default::default(),
            music: Default::default(),
            picture,
            keyboard: KeyboardCapture::for_viewer(ctx, viewport),
            joystick_mode: Default::default(),
        }
    }

    pub(super) fn checkpoints(&mut self, library: &mut crate::app::games::Library, ready: bool) {
        #[cfg(any(windows, target_os = "linux"))]
        if process::is_child() {
            if self.exited_to_library() { process::library(None); }
            if let Some(id) = self.manage_requested() { process::library(Some(id)); }
            let action = self.keyboard().checkpoint_load.take();
            if let Some(load) = action { process::checkpoint(load, self); }
            return;
        }
        if self.exited_to_library(){library.open();}
        if let Some(id)=self.manage_requested(){library.open_freeze_saves(id);}
        let action = self.keyboard().checkpoint_load.take();
        let (linked, message) = library.live_checkpoint(&self.control_target, ready && !self.closing, action, || {
            if self.last_frame?.elapsed() > Duration::from_secs(2) { return None; }
            let frame = self.indices.as_ref()?;
            let [w, h] = frame.size();
            let pixels = frame.pixels(&self.picture.colours());
            image::RgbImage::from_raw(w as u32, h as u32, pixels.into_flattened())
        });
        if let Some(message) = message { self.capture_message = Some(message); }
        let mut keys = self.keyboard();
        keys.checkpoint_linked = linked;
        keys.freeze = library.freeze_status(&self.control_target);
        if !linked { keys.checkpoint_keys = false; }
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn show_checkpoint_result(&mut self, linked: bool, state: crate::app::games::FreezeStatus, message: Option<String>) {
        if message.is_some() { self.capture_message=message; }
        let mut keys = self.keyboard();
        keys.checkpoint_linked=linked;
        keys.freeze=state;
        if !linked {keys.checkpoint_keys=false;}
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn live_thumbnail(&self)->Option<process::Thumbnail>{
        if self.closing || self.monitor_off || self.last_frame?.elapsed() > Duration::from_secs(2) { return None; }
        Some(process::Thumbnail::new(self.indices.as_ref()?.packed(),self.picture.colours()))
    }

    pub(super) fn apply_profile(&mut self, ctx: &egui::Context, prefs: config::live_profiles::Preferences) {
        self.monitor_off = false;
        self.playback = prefs.audio;
        self.picture = prefs.picture;
        self.keyboard().restore_ports(prefs.ports);
        if let Ok(session) = &self.session { session.set_playback(self.playback); }
        self.history = Default::default();
        self.upload_picture(ctx);
        self.update_recording_picture();
    }

    fn receive_picture(&mut self) -> bool {
        if let Some(frame) = self.session.as_ref().ok().and_then(LiveVideo::take_indexed_frame) {
            self.indices = Some(match self.monkey_link.as_mut() {
                Some(link) => link.display_frame(frame),
                None => frame,
            });
            self.last_frame = Some(Instant::now());
            self.control_target.client.record(monkey_commander_infra::ultimate::access::Observed::Video);
            true
        } else {
            false
        }
    }

    fn video_timed_out(&self) -> bool {
        self.last_frame.or(self.waiting_since).is_some_and(|at| at.elapsed() >= VIDEO_TIMEOUT)
    }

    fn set_latency(&mut self, profile: LatencyProfile) {
        self.latency = profile;
        if let Ok(session) = &self.session {
            session.set_latency_profile(profile);
        }
        #[cfg(windows)]
        self.keyboard().set_priority(profile);
    }

    fn upload_picture(&mut self, ctx: &egui::Context) {
        let Some(frame) = &self.indices else { return };
        let palette = self.picture.colours();
        if self.texture.as_ref().is_some_and(|t| t.size() == frame.size()) && gpu::active(ctx) {
            self.immersion.sample_indices(frame, &palette);
            return;
        }
        let signal = picture::preview_settings(self.picture, self.latency).effects.signal;
        let image = if self.picture.crt && signal.temporal() {
            let mut rgb = frame.pixels(&palette);
            self.history.apply(&mut rgb, signal);
            egui::ColorImage::from_rgb(frame.size(), rgb.as_flattened())
        } else {
            let colours = palette.map(|[r,g,b]| Color32::from_rgb(r,g,b));
            egui::ColorImage::new(frame.size(), frame.pixels(&colours))
        };
        self.upload(ctx, image);
    }

    fn sid_toggle(&mut self, ui: &mut Ui, busy: bool) {
        let enabled = !busy && !self.closing && !self.frozen_game();
        let sid = ui.add_enabled(enabled, egui::Button::new("Now playing").selected(self.sid_panel.open))
            .on_hover_text("Show or hide the SID queue controls")
            .on_disabled_hover_text("Finish the current Live View action or reconnect the Ultimate.");
        if sid.clicked() {
            self.sid_panel.open = !self.sid_panel.open;
            self.release_keyboard();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn sid_picture(&self) -> Option<egui::TextureHandle> {
        if self.closing || self.monitor_off || self.last_frame.is_none_or(|f| f.elapsed() > Duration::from_secs(2)) {
            return None;
        }
        self.texture.clone()
    }

    pub(super) fn sid_tool(&mut self, ctx: &egui::Context, tool: sid_player::LiveTool) -> Result<(),String> {
        use sid_player::LiveTool;
        if self.closing || self.frozen_game() { return Err("Finish the current Live View action first.".into()); }
        self.release_keyboard();
        match tool {
            LiveTool::Open => self.sid_panel.open = true,
            LiveTool::Mixer => self.sound.open(ctx, &self.control_target.client),
            LiveTool::Studio => {
                let live = self.session.as_ref().map_err(Clone::clone)?;
                if matches!(live.status(), VideoStatus::Waiting) {
                    self.music.start_native(live);
                } else {
                    self.music.visible = true;
                    self.resume_native_sid = true;
                }
                self.music.studio = true;
            }
        }
        Ok(())
    }

    pub(super) fn playback(&self) -> config::Playback { self.playback }

    pub(super) fn sound_open(&self) -> bool { self.sound.is_open() }

    pub(super) fn firewall_open(&self) -> bool {
        #[cfg(windows)]
        { self.firewall.setup.is_some() }
        #[cfg(not(windows))]
        { false }
    }

    pub(super) fn invalidate_joystick_mode(&mut self) {
        self.joystick_mode = Default::default();
    }

    pub(super) fn keyboard(&self) -> MutexGuard<'_, KeyboardCapture> {
        self.keyboard.lock().unwrap()
    }

    pub(super) fn shutdown(&mut self) {
        self.restart_pending = false;
        self.folder_picker = None;
        self.keyboard().shutdown();
        if let Ok(session) = &mut self.session {
            session.shutdown();
        }
    }

    pub(super) fn capture_keys(&mut self, raw: &mut egui::RawInput) -> bool {
        if self.frozen_game(){return false;}
        self.keyboard().capture_keys(raw)
    }

    pub(super) fn release_keyboard(&mut self) {
        self.keyboard().release();
    }

    pub(super) fn take_keyboard_escape(&self) -> bool {
        std::mem::take(&mut self.keyboard().released_with_escape)
    }

    pub(super) fn take_fullscreen_shortcut(&self) -> bool {
        std::mem::take(&mut self.keyboard().toggle_fullscreen)
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        egui::Popup::close_all(ctx);
        if !ctx.embed_viewports() {
            ctx.send_viewport_cmd_to(live_viewport_id(&self.target), egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        ctx.request_repaint();
    }

    #[cfg(windows)]
    fn can_restart_stream(&self) -> bool {
        // Restart replaces the session. Leave game tracking and unsaved captures alone.
        if self.restart_pending || self.closing || self.monkey_link.is_some()
            || self.recording.is_some() || self.replay.buffer.is_some()
            || self.replay.worker.is_some() || self.folder_picker.is_some()
        {
            return false;
        }
        match self.session.as_ref().map(LiveVideo::status) {
            Ok(VideoStatus::Starting | VideoStatus::Waiting) => true,
            Ok(VideoStatus::Stopping) => false,
            _ => self.keyboard().idle(),
        }
    }

    #[cfg(windows)]
    fn request_stream_restart(&mut self) {
        if !self.can_restart_stream() { return; }
        self.release_keyboard();
        if let Ok(session) = &self.session {
            self.resume_native_sid = matches!(session.sid_status(), SidStatus::Starting | SidStatus::Active(_));
            session.stop();
        }
        // The Ultimate has one video destination. Wait for its stop reply and
        // the keyboard worker before using the same start path as the Stream menu.
        self.restart_pending = true;
    }

    /// Stop both feeds and release held keys before removing the window.
    pub(super) fn request_close(&mut self) -> bool {
        self.restart_pending = false;
        self.folder_picker = None;
        self.release_keyboard();
        let finished = self.session.as_ref().map_or(true, |s| {
            matches!(s.status(), VideoStatus::Stopped | VideoStatus::Failed(_))
        });
        if finished && self.keyboard().idle() && self.finishing.is_none() && self.recording.is_none() {
            return true;
        }
        self.closing = true;
        if let Ok(session) = &self.session {
            session.stop();
        }
        false
    }

    pub(super) fn stop_for_power_off(&mut self) -> impl FnOnce() + Send + 'static {
        self.restart_pending = false;
        self.folder_picker = None;
        let mut keyboard = std::mem::take(&mut *self.keyboard());
        keyboard.release();
        let stream = self
            .session
            .as_mut()
            .ok()
            .and_then(LiveVideo::stop_and_take_worker);
        move || {
            keyboard.shutdown();
            if let Some(worker) = stream {
                let _ = worker.join();
            }
        }
    }

    fn upload(&mut self, ctx: &egui::Context, image: egui::ColorImage) {
        self.immersion.sample(&image);
        let options = egui::TextureOptions::NEAREST;
        if let Some(texture) = &mut self.texture {
            texture.set(image, options);
        } else {
            self.texture = Some(ctx.load_texture("ultimate-vic-video", image, options));
        }
    }

    fn native_sid_active(&self) -> bool {
        self.session.as_ref().is_ok_and(|s| s.sid_status().is_running())
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        close: bool,
        powering_off: bool,
        machine_ready: bool,
        machine_failed: bool,
        prefs: &mut config::LiveCapture,
        sets: &[DiskSet],
        mut quick_drawer: Option<(&mut quick::Drawer<'_>, bool)>,
        chosen: &mut Option<PaneCommand>,
        feedback: impl FnOnce(&mut Ui),
    ) -> bool {
        let mut drawer_bounds = ui.available_rect_before_wrap();
        let status = match &self.session {
            Ok(session) => session.status(),
            Err(error) => VideoStatus::Failed(error.clone()),
        };
        let finished = matches!(status, VideoStatus::Stopped | VideoStatus::Failed(_));
        // A slow HTTP start must not count against the first video packet.
        if status == VideoStatus::Waiting {
            self.waiting_since.get_or_insert_with(Instant::now);
            // Native SID can only be enabled after the new video request is accepted.
            if !self.restart_pending && std::mem::take(&mut self.resume_native_sid)
                && self.music.visible && !close && !self.closing && !powering_off
                && let Ok(session) = &self.session
            {
                session.native_sid(true);
            }
        }
        if self.recording.as_ref().is_some_and(|active| active.recording.ended() || !matches!(status, VideoStatus::Waiting) || close || powering_off) {
            self.finish_recording();
        }
        self.poll_recording();
        self.replay.poll(&mut self.capture_message);
        if !matches!(status, VideoStatus::Waiting) && self.replay.buffer.is_some() {
            self.disable_replay();
        }
        if self.keyboard().poll() {
            self.closing = false;
            self.restart_pending = false;
        }
        // A failed stop must stay visible. An explicit retry from a failed or
        // already stopped stream can still be requested later in this frame.
        if close || powering_off || matches!(status, VideoStatus::Failed(_)) {
            self.restart_pending = false;
        }
        let game_menu = self.game_menu_open() || self.frozen_game();
        let menu = game_menu || self.keyboard().quick_busy || self.firewall_open();
        if menu && !close && !self.closing && !powering_off {
            self.keyboard().suspend_for_menu();
        } else if !self.replay.reviewing() && self.folder_picker.is_none() && !self.sound_open() && matches!(status, VideoStatus::Waiting) && !self.closing && !close && !powering_off && !crate::tray::window_hidden() {
            self.keyboard().enable_for_stream(ui, &self.target.client);
        } else {
            self.release_keyboard();
        }
        // With a latency profile, pick up the newest frame after menu and device
        // work, immediately before converting the pixels for the preview.
        let late_pickup = self.latency != LatencyProfile::Quality && self.indices.is_some();
        let mut fresh = !late_pickup && self.receive_picture();
        // A lost UDP stream can leave the receiver running with a frozen picture.
        if self.last_frame.is_some() && (finished || self.video_timed_out()) {
            self.texture = None;
            self.indices = None;
            self.history = Default::default();
        }

        let native = self.indices.as_ref().map(IndexedFrame::size)
            .or_else(|| self.texture.as_ref().map(|t| t.size())).unwrap_or([384, 272]);
        if close || self.closing || powering_off {
            self.folder_picker = None;
        } else if self.folder_picker.is_some() {
            let ready = machine_ready && matches!(status, VideoStatus::Waiting) && self.texture.is_some()
                && self.session.as_ref().is_ok_and(|s| s.audio_status() == AudioStatus::Playing);
            self.poll_capture_folder(prefs, native, ready);
        }
        // Wait for the menu to close before reading the rendered viewport.
        if std::mem::take(&mut self.keyboard().screenshot) && self.texture.is_some() && !close && !self.closing {
            egui::Popup::close_all(ui.ctx());
            self.screenshot_requested = true;
        }
        let capture = std::mem::take(&mut self.screenshot_requested).then(|| prefs.folder.clone().filter(|_| prefs.enabled));
        if capture.is_some() && self.in_game() {
            self.capture_message = None;
        }
        if !self.in_game() && machine_ready && !close && !self.closing && !powering_off && matches!(status, VideoStatus::Waiting) {
            self.joystick_mode.poll(ui.ctx(), &self.target.client);
        }
        let previous = self.picture;
        let prior_latency = self.latency;
        let prior_audio = self.playback;
        let was_off = self.monitor_off;
        let restart = !self.fullscreen && self.menus(ui, &status, close, powering_off, native, prefs, machine_ready, sets, chosen);
        if game_menu && !close && !self.closing && !powering_off {
            self.game_menu(ui, prefs, machine_ready, matches!(status, VideoStatus::Waiting));
        }
        let signal = self.picture.effects.signal;
        let old = previous.effects.signal;
        if late_pickup { fresh = self.receive_picture(); }
        let reset = prior_latency != self.latency || previous.colours() != self.picture.colours()
            || previous.crt != self.picture.crt
            || old.persistence != signal.persistence || old.noise != signal.noise;
        if reset { self.history = Default::default(); }
        if fresh || reset {
            self.upload_picture(ui.ctx());
        }
        let silent_peer = if status == VideoStatus::Waiting && self.last_frame.is_none()
            && self.video_timed_out() && !close && !self.closing && !powering_off
        {
            self.session.as_ref().ok().and_then(LiveVideo::silent_video_peer)
        } else {
            None
        };
        #[cfg(windows)]
        {
            self.firewall.status.poll(silent_peer);
            // Old frames and timeouts belong to the stream we are still stopping.
            // Once the new stream starts, yield to its first frame or diagnostics.
            if self.firewall.restart_notice && !self.restart_pending && (self.last_frame.is_some() || silent_peer.is_some()
                || !matches!(status, VideoStatus::Starting | VideoStatus::Waiting))
            {
                self.firewall.restart_notice = false;
            }
        }
        if !self.fullscreen {
            let bar = egui::Panel::bottom("ultimate-live-status")
                .exact_size(36.)
                .resizable(false)
                .frame(egui::Frame::NONE.fill(CARD()).inner_margin(Margin { right: 16, ..Margin::symmetric(8, 4) }))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let open = quick_drawer.is_some();
                        let enabled = !close && !self.closing && !powering_off && (open || !self.frozen_game());
                        let toggle = egui::Button::new("").min_size(vec2(34., 26.))
                            .fill(if open { BLUE_SOFT() } else { INPUT_BG() })
                            .stroke(Stroke::new(1., if open { BLUE() } else { BORDER() }));
                        let response = ui.add_enabled(enabled, toggle)
                            .on_hover_text(if open { "Hide Quick Commands (Esc)" } else { "Quick Commands" });
                        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, open, "Quick Commands"));
                        let glyph = Rect::from_center_size(response.rect.center(), vec2(20., 20.));
                        icons::glyph(ui.painter(), glyph, Glyph::Keyboard, if open || response.hovered() { BLUE() } else { TEXT() });
                        if response.clicked() {
                            if let Some((d, _)) = &mut quick_drawer {
                                d.panel.toggle();
                                ui.ctx().request_repaint();
                            } else {
                                *chosen = Some(PaneCommand::QuickCommands);
                            }
                        }
                        let compact_status = ui.available_width() < 500. || !sets.is_empty();
                        if !compact_status { self.sid_toggle(ui, close || powering_off); }
                        egui::ScrollArea::horizontal()
                            .id_salt("live-status-scroll")
                            .max_height(28.)
                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                            .show(ui, |ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                ui.horizontal(|ui| {
                                    if !self.frozen_game() {
                                        for drive in [Drive::A, Drive::B] {
                                            if let Some(set) = DiskSet::find(sets, &self.control_target.client, drive)
                                                && let Some(mount) = ui.add_enabled_ui(machine_ready && enabled,
                                                    |ui| set.live_controls(ui)).inner
                                                && let Some(expected) = mount.expected {
                                                *chosen = Some(PaneCommand::SelectDisk(drive, expected, mount.image));
                                            }
                                        }
                                    }
                                    if matches!(status, VideoStatus::Waiting) {
                                        let ports = self.keyboard().joystick_summary();
                                        let summary = egui::Label::new(self.joystick_mode.summary(ports))
                                            .sense(Sense::click()).wrap_mode(egui::TextWrapMode::Extend);
                                        let response = ui.add_enabled(!close && !self.closing && !powering_off, summary)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(tr!("Настроить джойстики", "Open joystick settings"));
                                        egui::Popup::menu(&response)
                                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                            .show(|ui| {
                                                menu_style(ui, 310.);
                                                menu_scroll(ui, |ui| self.joystick_controls(ui, machine_ready, chosen));
                                            });
                                    }
                                    feedback(ui);
                                    self.show_status(ui, &status, silent_peer.is_some());
                                    if compact_status { self.sid_toggle(ui, close || powering_off); }
                                });
                            });
                    });
                });
            drawer_bounds.max.y = bar.response.rect.top();
            if !ui.ctx().embed_viewports() {
                window_resize_grip(ui, bar.response.rect.right_bottom());
            }
        }

        // Reserve the freezer beside the picture, inside the full-width
        // live toolbar and status bar so their controls stay accessible.
        self.show_monkey_link(ui, machine_ready, machine_failed);
        self.show_exports(ui);
        if self.sid_panel.open && !self.fullscreen && !self.frozen_game() && !self.closing && !powering_off && !close {
            let height = (ui.available_height() * 0.38).min(161.);
            egui::Panel::bottom("sid-now-playing")
                .exact_size(height)
                .resizable(false)
                .frame(egui::Frame::NONE.fill(CARD()).inner_margin(Margin::symmetric(12, 7)))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("sid-drawer").show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 5.;
                        ui.add_enabled_ui(machine_ready, |ui| self.sid_panel.draw(ui))
                            .response.on_disabled_hover_text("Wait for the current Ultimate action to finish.");
                    });
                });
        }
        let reviewing = self.replay.reviewing();
        self.replay.timeline(ui, self.picture, self.export_playback(), prefs, &mut self.capture_message);
        if !reviewing && self.replay.reviewing() { self.release_keyboard(); }
        let reviewing = self.replay.reviewing();
        let studio = self.music.visible && self.music.studio;
        let (canvas, display) = if studio {
            let (monitor, toggle) = self.music.show_studio(ui, self.session.as_ref().ok(), self.fullscreen);
            if toggle { self.toggle_fullscreen(ui.ctx()); }
            (monitor, ui.interact(monitor, ui.scope_id().with("studio-monitor"), Sense::hover()))
        } else {
            self.music.show(ui, self.session.as_ref().ok(), native[1] == 240);
            ui.allocate_exact_size(ui.available_size().max(egui::Vec2::ZERO), Sense::hover())
        };
        if let (Some(frame), Some(texture)) = (&self.indices, &self.texture) {
            gpu::schedule(ui, canvas, frame, texture,
                picture::preview_settings(self.picture, self.latency), self.diagnostics.as_deref());
            if fresh && let Some(stats) = &mut self.diagnostics {
                stats.frame(frame.ready_at(), Instant::now());
            }
        }
        let cabinet = if studio {
            Some(self.picture.vintage.cabinet.unwrap_or(config::monitors::Cabinet::C1084S))
        } else {
            self.picture.cabinet(self.fullscreen)
        };
        let display_texture = self.replay.texture().or(self.texture.as_ref());
        let display_native = display_texture.map_or(native, egui::TextureHandle::size);
        let preview = picture::Preview {
            timer: self.diagnostics.as_ref().filter(|_| !reviewing && self.picture.crt).map(|s| &s.gpu),
            profile: if reviewing { LatencyProfile::Quality } else { self.latency },
        };
        let (picture_rect, keyboard_rect) = if let Some(model) = cabinet {
            let keyboard = self.picture.vintage.keyboard;
            if studio { self.picture.vintage.keyboard = false; }
            let rects = vintage::paint(ui, canvas, model, display_texture, &mut self.picture,
                &mut self.playback, &mut self.monitor_off, &mut self.immersion, preview);
            self.picture.vintage.keyboard = keyboard;
            rects
        } else {
            self.monitor_off = false;
            self.immersion.direct_view();
            monitor::paint(ui, canvas, display_native, display_texture, self.picture,
                self.fullscreen, self.gaming.is_some(), &mut self.monitor_artwork, preview)
        };
        if self.music.lighting() && !self.monitor_off && let Some(rect) = picture_rect && let Ok(session) = &self.session {
            self.music.illuminate(ui, canvas, rect, session.levels(), cabinet.is_some());
        }
        if previous != self.picture { self.update_recording_picture(); }
        if (prior_audio != self.playback || was_off != self.monitor_off)
            && let Ok(session) = &self.session
        {
            session.set_playback(self.export_playback());
        }
        let hum = !reviewing && cabinet.is_some() && self.picture.vintage.immersion.hum && !self.monitor_off;
        if hum != self.immersion.humming && let Ok(session) = &self.session {
            session.set_monitor_hum(hum);
            self.immersion.humming = hum;
        }
        self.keyboard().mouse_picture(ui, picture_rect.filter(|_| !self.monitor_off && !reviewing));
        let shortcut = std::mem::take(&mut self.keyboard().save_replay);
        if (std::mem::take(&mut self.replay.requested) || shortcut) && !self.closing && !close && !powering_off
            && self.replay.buffer.is_some() && self.replay.worker.is_none()
        {
            if let Err(err) = self.save_replay(prefs) {
                self.capture_message = Some(trf!("Ошибка повтора: {err}", "Replay failed: {err}"));
            }
        }
        let captured = self.captured_image.lock().unwrap().take();
        if let Some((target, image)) = captured {
            match image {
                Ok(image) => self.finish_capture(ui.ctx(), target, image),
                Err(error) => self.capture_message = Some(trf!("Ошибка снимка: {error}", "Screen shot failed: {error}")),
            }
        }
        if let Some(target) = capture && let Some(rect) = picture_rect && let Some(texture) = self.replay.texture().or(self.texture.as_ref()) {
            let monitor = ui.input(|i| i.viewport().monitor_size.map(|size| size * i.pixels_per_point()));
            if let Some(size) = monitor {
                let result = self.captured_image.clone();
                let ctx = ui.ctx().clone();
                let viewport = ctx.viewport_id();
                picture::capture(ui, rect, texture, size, self.picture, self.fullscreen && self.gaming.is_none() && cabinet.is_none(), move |image| {
                    *result.lock().unwrap() = Some((target.clone(), image));
                    ctx.request_repaint_of(viewport);
                });
            } else {
                self.capture_message = Some(tr!("Размер монитора недоступен", "Monitor resolution unavailable").into());
            }
        }
        if self.sound_open() {
            self.release_keyboard();
            let levels = self.session.as_ref().map_or([0.; 2], LiveVideo::levels);
            self.sound.show(ui.ctx(), &self.control_target, levels, machine_ready && !powering_off && !close);
        }
        let interactive = !menu && !reviewing && self.folder_picker.is_none() && !self.closing && !self.sound_open()
            && !close
            && !powering_off
            && ui.input(|i| i.focused);
        let can_type = interactive && matches!(status, VideoStatus::Waiting);
        if let Some(rect) = keyboard_rect {
            let mut keyboard = self.keyboard();
            if !can_type { keyboard.clear_mouse_modifiers(); }
            match keycaps::show(ui, rect, can_type.then_some(&*keyboard), interactive && machine_ready, cabinet.map(|model| model.light_keys())) {
                Some("commodore_down") => keyboard.set_commodore(true, &self.target.client, ui.ctx()),
                Some("menu") => *chosen = Some(PaneCommand::Machine(MachineAction::MenuButton)),
                Some(key) => keyboard.click_key(key, &self.target.client, ui.ctx()),
                None => {}
            }
            if keyboard.mouse_selected("shift_lock") && let Some(rect) = picture_rect {
                keycaps::shift_indicator(ui, rect);
            }
        } else {
            self.keyboard().clear_mouse_modifiers();
        }

        // Also release on pointer-up outside the key, hidden keyboard or loss of focus.
        if !can_type || keyboard_rect.is_none() || !ui.input(|i| i.pointer.primary_down()) {
            self.keyboard().set_commodore(false, &self.target.client, ui.ctx());
        }

        if let Some(stats) = &mut self.diagnostics {
            stats.show(ui, canvas, self.session.as_ref().ok(), self.latency, self.picture.crt && !self.monitor_off && !reviewing);
        }

        if !self.firewall_open() {
            self.game_hud(ui, if studio { ui.max_rect() } else { canvas }, fresh, &status);
        }

        #[cfg(windows)]
        let over_help = !menu && !self.firewall_open() && !reviewing && !self.monitor_off && !self.sound_open()
            && self.folder_picker.is_none() && !self.firewall.dismissed
            && silent_peer.is_some_and(|peer| self.firewall_help(ui, canvas, keyboard_rect, peer));
        #[cfg(not(windows))]
        let over_help = false;
        // The bezel and virtual keyboard capture input. Help and menu clicks must not.
        if !over_help && !menu && !reviewing && display.contains_pointer() && !egui::Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.pointer.primary_clicked())
        {
            self.keyboard().recapture(ui);
        }

        #[cfg(windows)]
        if self.firewall_open() && !close && !self.closing && !powering_off {
            self.firewall_setup(ui.ctx(), &status);
        }
        #[cfg(windows)]
        if self.firewall.restart_notice && !self.firewall_open() && !close && !self.closing && !powering_off
            && !game_menu && quick_drawer.is_none() && !reviewing && !self.monitor_off
            && !self.sound_open() && self.folder_picker.is_none()
        {
            let area = keyboard_rect.map_or(canvas, |k| canvas.with_max_y(k.top()));
            let area = if studio || area.width() < 260. || area.height() < 100. { ui.max_rect() } else { area };
            firewall::restart_notice(ui, area);
        }
        if !close && let Some((drawer, escape)) = quick_drawer {
            drawer.show(ui, drawer_bounds, escape);
        }
        if close && self.request_close() {
            return false;
        }
        if self.closing {
            match status {
                VideoStatus::Stopped if self.keyboard().idle() && self.finishing.is_none() => return false,
                // Keep a stop failure visible so the user knows the device may still be sending.
                VideoStatus::Failed(_) => self.closing = false,
                _ => {}
            }
        } else if !powering_off && (restart || (self.restart_pending && finished && self.keyboard().idle())) {
            let mut next = Self::open(self.target.clone(), ui.ctx(), self.picture, self.playback);
            next.control_target = self.control_target.clone();
            next.fullscreen = self.fullscreen;
            next.gaming = self.gaming.take();
            if let Some(stats) = &self.diagnostics { stats.release(ui); }
            next.diagnostics = self.diagnostics.as_ref().map(|_| Default::default());
            next.set_latency(self.latency);
            next.music = std::mem::take(&mut self.music);
            next.resume_native_sid = self.restart_pending && self.resume_native_sid;
            #[cfg(windows)]
            { next.firewall.restart_notice = self.restart_pending && self.firewall.restart_notice; }
            next.finishing = self.finishing.take();
            next.keyboard().copy_ports(&self.keyboard());
            *self = next;
            ui.ctx().request_repaint();
        }
        if !finished || self.restart_pending || self.replay.worker.is_some() || self.finishing.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        true
    }
}

// VIC pixels have different physical widths in the two television standards.
// Ratios from the VIC-II pixel clocks, as used by VICE.
fn display_size(height: usize, visible: egui::Vec2, available: egui::Vec2) -> egui::Vec2 {
    let pixel_aspect = monkey_commander_infra::ultimate::recording::pixel_aspect(height);
    let size = vec2(visible.x * pixel_aspect, visible.y);
    size * (available.x / size.x).min(available.y / size.y)
}

#[cfg(test)]
mod action_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_pal_and_ntsc_frames_to_the_window_with_their_pixel_aspect_ratios() {
        let pal = display_size(272, vec2(384., 272.), vec2(768.0, 272.0));
        let ntsc = display_size(240, vec2(384., 240.), vec2(384.0, 480.0));
        assert!((pal.x - 359.616).abs() < 0.001 && pal.y == 272.0);
        assert_eq!(ntsc, vec2(384.0, 320.0));
    }

    #[test]
    fn resizes_the_picture_below_the_menu_bar_and_reuses_the_texture_across_standards() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            semibold(12.0).family,
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let target = UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@ultimate").unwrap(),
            name: "Test Ultimate".into(),
            http_port: 80,
            client: Arc::new(UltimateClient::new("ultimate", 80, "").unwrap()),
        };
        let mut screen = LiveScreen {
            profile_open: false,
            sid_panel: Default::default(),
            control_target: target.clone(),
            target,
            session: Err("Stopped test source".into()),
            monkey_freeze: false,
            monkey_version: Default::default(),
            monkey_game: Default::default(),
            skip_load_confirmation: false,
            monkey_link: None,
            texture: None,
            indices: None,
            diagnostics: None,
            freeze_diagnostics: false,
            latency: LatencyProfile::default(),
            gaming: None,
            history: Default::default(),
            recording: None,
            folder_picker: None,
            finishing: None,
            replay: Default::default(),
            screenshot_requested: false,
            capture_message: None,
            captured_image: Default::default(),
            monitor_artwork: None,
            monitor_off: false,
            immersion: Default::default(),
            waiting_since: None,
            last_frame: None,
            #[cfg(windows)]
            firewall: Default::default(),
            restart_pending: false,
            resume_native_sid: false,
            closing: false,
            fullscreen: false,
            playback: Default::default(),
            sound: Default::default(),
            music: Default::default(),
            picture: LivePicture::default(),
            keyboard: KeyboardCapture::for_viewer(&ctx, egui::ViewportId::ROOT),
            joystick_mode: Default::default(),
        };
        let mut time = 0.0;
        let mut render = |screen: &mut LiveScreen, viewport: egui::Vec2| {
            time += 0.25;
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), viewport)),
                    ..Default::default()
                },
                |ui| {
                    assert!(screen.show(ui, false, false, true, false, &mut Default::default(), &[], None, &mut None, |_| {}));
                },
            )
        };
        let normal = vec2(640.0, 480.0);
        let maximized = vec2(1440.0, 1000.0);
        render(&mut screen, normal).textures_delta.clear();
        let mut previous_id = None;
        for (height, color) in [(272, [0x14, 0x6e, 0x81]), (240, [0xb9, 0x78, 0x4e])] {
            screen.upload(
                &ctx,
                egui::ColorImage::from_rgb([384, height], &color.repeat(384 * height)),
            );
            let mut output = render(&mut screen, normal);
            let id = screen.texture.as_ref().unwrap().id();
            let update = output.textures_delta.set[&id].last().unwrap();
            let egui::ImageData::Color(image) = &update.image;
            assert_eq!(update.options, egui::TextureOptions::NEAREST);
            assert_eq!(image.size, [384, height]);
            assert_eq!(
                image.pixels[0],
                Color32::from_rgb(color[0], color[1], color[2])
            );
            assert_eq!(id, *previous_id.get_or_insert(id));
            output.textures_delta.clear();
            let picture = |out: &mut egui::FullOutput, viewport: egui::Vec2| {
                out.textures_delta.clear();
                let bounds = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Mesh(mesh) if mesh.texture_id == id => {
                            Some(mesh.calc_bounds())
                        }
                        _ => None,
                    })
                    .unwrap();
                let (label, clip) = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == tr!("Поток", "Stream") => {
                            Some((t.visual_bounding_rect(), s.clip_rect))
                        }
                        _ => None,
                    })
                    .unwrap();
                let window = Rect::from_min_size(pos2(0.0, 0.0), viewport);
                assert!(window.contains_rect(bounds));
                assert!(clip.contains_rect(label) && window.contains_rect(label));
                assert!(label.bottom() <= bounds.top());
                for menu in [
                    tr!("Захват", "Capture"),
                    tr!("Медиа", "Media"),
                    tr!("Ввод", "Input"),
                    tr!("Машина", "Machine"),
                ] {
                    assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                        if t.galley.job.text == menu && window.contains_rect(t.visual_bounding_rect())
                        && t.visual_bounding_rect().bottom() <= bounds.top())), "Menu outside the bar at {viewport:?}: {menu}");
                }
                let expected = display_size(height, vec2(384., height as f32), viewport);
                assert!((bounds.aspect_ratio() - expected.x / expected.y).abs() < 0.001);
                bounds
            };
            let initial = picture(&mut output, normal);
            let minimum = vec2(360.0, 280.0);
            picture(&mut render(&mut screen, minimum), minimum);
            let larger = picture(&mut render(&mut screen, maximized), maximized);
            assert!(larger.width() > initial.width() && larger.height() > initial.height());
            for viewport in [minimum, vec2(535., 400.), vec2(540., 400.), vec2(tr!(950.,830.),480.), vec2(tr!(1040.,940.),480.), vec2(tr!(760., 650.), 450.), vec2(tr!(860., 740.), 480.), vec2(tr!(950., 840.), 480.), normal, maximized] {
                picture(&mut render(&mut screen, viewport), viewport);
            }
            screen.picture.monitor_frame = false;
            let bare = picture(&mut render(&mut screen, maximized), maximized);
            assert!(bare.width() > larger.width() && bare.width() > 768.0);
            screen.picture.hide_border = true;
            let mut cropped = render(&mut screen, maximized);
            let mesh = cropped.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == id => Some(mesh),
                _ => None,
            }).unwrap();
            let texture_size = vec2(384., height as f32);
            let sampled = Rect::from_points(&mesh.vertices.iter().map(|v| {
                (v.uv.to_vec2() * texture_size).to_pos2()
            }).collect::<Vec<_>>());
            let top = if height == 272 { 35. } else { 20. };
            assert!(sampled.min.distance(pos2(32., top)) < 0.001);
            assert!(sampled.max.distance(pos2(352., top + 200.)) < 0.001);
            let bounds = mesh.calc_bounds();
            assert!(bounds.width() / 320. > bare.width() / 384.);
            let aspect = if height == 272 { 0.9365 } else { 0.75 };
            assert!((bounds.aspect_ratio() - 320. * aspect / 200.).abs() < 0.001);
            cropped.textures_delta.clear();
            screen.picture.hide_border = false;
            screen.picture.monitor_frame = true;
            let restored = picture(&mut render(&mut screen, normal), normal);
            assert_eq!(initial, restored);
            screen.fullscreen = true;
            let mut full = render(&mut screen, maximized);
            let video = full.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == id => Some(mesh),
                _ => None,
            }).unwrap();
            assert_eq!(video.calc_bounds(), Rect::from_min_size(egui::Pos2::ZERO, maximized));
            assert!(video.vertices.iter().any(|v| v.uv == pos2(0., 0.)));
            assert!(video.vertices.iter().any(|v| v.uv == pos2(1., 1.)));
            screen.picture.hide_border = true;
            let hidden = render(&mut screen, maximized);
            let crop = hidden.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == id => Some(mesh),
                _ => None,
            }).unwrap();
            assert_eq!(crop.calc_bounds(), video.calc_bounds());
            assert!(crop.vertices.iter().all(|v| sampled.expand(0.001).contains((v.uv.to_vec2() * texture_size).to_pos2())));
            screen.picture.hide_border = false;
            assert!(!full.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(_))));
            full.textures_delta.clear();
            screen.fullscreen = false;
            assert_eq!(initial, picture(&mut render(&mut screen, normal), normal));
        }
    }
}
