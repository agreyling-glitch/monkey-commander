//! A native preview of the selected Ultimate's picture and stereo sound.
mod capture;
mod sound;
mod replay;
mod keycaps;
mod monitor;
mod menus;
mod joystick_mode;
pub(super) mod picture;
use super::keyboard::KeyboardCapture;
use super::*;
use crate::config::LivePicture;
use monkey_commander_infra::ultimate::audio::AudioStatus;
use monkey_commander_infra::ultimate::live::{LiveVideo, VideoStatus};
use monkey_commander_infra::ultimate::video::IndexedFrame;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub(super) struct LiveScreen {
    pub(super) target: UltimateTarget,
    pub(super) control_target: UltimateTarget,
    session: Result<LiveVideo, String>,
    texture: Option<egui::TextureHandle>,
    indices: Option<IndexedFrame>,
    recording: Option<capture::Active>,
    folder_picker: Option<(capture::FolderPurpose, FolderPicker)>,
    finishing: Option<(PathBuf, monkey_commander_infra::ultimate::recording::Recording)>,
    replay: replay::ReplayCapture,
    screenshot_requested: bool,
    captured_image: Arc<Mutex<Option<(Option<PathBuf>, Result<egui::ColorImage, String>)>>>,
    capture_message: Option<String>,
    monitor_artwork: Option<monitor::Artwork>,
    started: Instant,
    last_frame: Option<Instant>,
    closing: bool,
    pub(super) fullscreen: bool,
    playback: config::Playback,
    sound: sound::Panel,
    pub(super) picture: LivePicture,
    keyboard: Arc<Mutex<KeyboardCapture>>,
    joystick_mode: joystick_mode::ModeStatus,
}

impl LiveScreen {
    pub(super) fn open(
        target: UltimateTarget,
        ctx: &egui::Context,
        picture: LivePicture,
        playback: config::Playback,
    ) -> Self {
        let session = LiveVideo::start(target.client.clone(), target.site.host.clone(), waker(ctx));
        if let Ok(session) = &session {
            session.set_playback(playback);
        }
        Self {
            control_target: target.clone(),
            target,
            session,
            texture: None,
            indices: None,
            recording: None,
            folder_picker: None,
            finishing: None,
            replay: Default::default(),
            screenshot_requested: false,
            capture_message: None,
            captured_image: Default::default(),
            monitor_artwork: None,
            started: Instant::now(),
            last_frame: None,
            closing: false,
            fullscreen: false,
            playback,
            sound: Default::default(),
            picture,
            keyboard: KeyboardCapture::for_viewer(ctx),
            joystick_mode: Default::default(),
        }
    }

    pub(super) fn checkpoints(&mut self, library: &mut crate::app::games::Library, ready: bool) {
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

    pub(super) fn apply_profile(&mut self, ctx: &egui::Context, prefs: &config::Settings) {
        self.playback = prefs.live_audio;
        self.picture = prefs.live_picture;
        if let Ok(session) = &self.session { session.set_playback(self.playback); }
        if let Some(frame) = &self.indices {
            let palette = self.picture.colours().map(|[r,g,b]| Color32::from_rgb(r,g,b));
            self.upload(ctx, egui::ColorImage::new(frame.size(), frame.pixels(&palette)));
        }
    }

    pub(super) fn playback(&self) -> config::Playback { self.playback }

    pub(super) fn sound_open(&self) -> bool { self.sound.is_open() }

    pub(super) fn invalidate_joystick_mode(&mut self) {
        self.joystick_mode = Default::default();
    }

    pub(super) fn keyboard(&self) -> MutexGuard<'_, KeyboardCapture> {
        self.keyboard.lock().unwrap()
    }

    pub(super) fn shutdown(&mut self) {
        self.folder_picker = None;
        self.keyboard().shutdown();
        if let Ok(session) = &mut self.session {
            session.shutdown();
        }
    }

    pub(super) fn capture_keys(&mut self, raw: &mut egui::RawInput) -> bool {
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
            ctx.send_viewport_cmd_to(live_viewport_id(), egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        ctx.request_repaint();
    }

    /// Stop both feeds and release held keys before removing the window.
    pub(super) fn request_close(&mut self) -> bool {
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
        let options = egui::TextureOptions::NEAREST;
        if let Some(texture) = &mut self.texture {
            texture.set(image, options);
        } else {
            self.texture = Some(ctx.load_texture("ultimate-vic-video", image, options));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        close: bool,
        powering_off: bool,
        machine_ready: bool,
        prefs: &mut config::LiveCapture,
        chosen: &mut Option<PaneCommand>,
        feedback: impl FnOnce(&mut Ui),
    ) -> bool {
        let status = match &self.session {
            Ok(session) => session.status(),
            Err(error) => VideoStatus::Failed(error.clone()),
        };
        let finished = matches!(status, VideoStatus::Stopped | VideoStatus::Failed(_));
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
        }
        if self.folder_picker.is_none() && !self.sound_open() && matches!(status, VideoStatus::Waiting) && !self.closing && !close && !powering_off && !crate::tray::window_hidden() {
            self.keyboard().enable_for_stream(ui, &self.target.client);
        } else {
            self.release_keyboard();
        }
        let incoming = self.session.as_ref().ok().and_then(LiveVideo::take_indexed_frame);
        let fresh = incoming.is_some();
        if fresh {
            self.indices = incoming;
            self.last_frame = Some(Instant::now());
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
        if machine_ready && !close && !self.closing && !powering_off && matches!(status, VideoStatus::Waiting) {
            self.joystick_mode.poll(ui.ctx(), &self.target.client);
        }
        let previous = self.picture;
        let prior_audio = self.playback;
        let restart = !self.fullscreen && self.menus(ui, &status, close, powering_off, native, prefs, machine_ready, chosen);
        if previous != self.picture { self.update_recording_picture(); }
        if prior_audio != self.playback && let Ok(session) = &self.session {
            session.set_playback(self.playback);
        }
        if (fresh || previous.colours() != self.picture.colours()) && let Some(frame) = &self.indices {
            let palette = self.picture.colours().map(|[r, g, b]| Color32::from_rgb(r, g, b));
            self.upload(ui.ctx(), egui::ColorImage::new(frame.size(), frame.pixels(&palette)));
        }
        if !self.fullscreen {
            let bar = egui::Panel::bottom("ultimate-live-status")
                .resizable(false)
                .min_size(26.0)
                .frame(egui::Frame::NONE.fill(CARD()).inner_margin(Margin { right: 16, ..Margin::symmetric(8, 3) }))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if matches!(status, VideoStatus::Waiting) {
                            let ports = self.keyboard().joystick_summary();
                            let summary = egui::Label::new(self.joystick_mode.summary(ports))
                                .sense(Sense::click()).wrap();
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
                        self.show_status(ui, &status);
                    });
                });
            // Embedded egui windows already have their own resize handle.
            if !ui.ctx().embed_viewports() {
                window_resize_grip(ui, bar.response.rect.right_bottom());
            }
        }

        let (canvas, display) =
            ui.allocate_exact_size(ui.available_size().max(egui::Vec2::ZERO), Sense::hover());
        // Include the bezel and virtual keyboard, but leave menu and popup clicks alone.
        if display.contains_pointer() && !egui::Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.pointer.primary_clicked())
        {
            self.keyboard().recapture(ui);
        }
        let (picture_rect, keyboard_rect) = monitor::paint(
            ui,
            canvas,
            native,
            self.texture.as_ref(),
            self.picture,
            self.fullscreen,
            &mut self.monitor_artwork,
        );
        self.keyboard().mouse_picture(ui, picture_rect);
        let shortcut = std::mem::take(&mut self.keyboard().save_replay);
        if (std::mem::take(&mut self.replay.requested) || shortcut) && !self.closing && !close && !powering_off
            && self.replay.buffer.is_some() && self.replay.worker.is_none()
        {
            if let Err(err) = self.save_replay(ui, picture_rect, prefs.folder.as_deref(), prefs.lossless_audio) {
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
        if let Some(target) = capture && let Some(rect) = picture_rect && let Some(texture) = &self.texture {
            let monitor = ui.input(|i| i.viewport().monitor_size.map(|size| size * i.pixels_per_point()));
            if let Some(size) = monitor {
                let result = self.captured_image.clone();
                let ctx = ui.ctx().clone();
                let viewport = ctx.viewport_id();
                picture::capture(ui, rect, texture, size, self.picture, self.fullscreen, move |image| {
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
            self.sound.show(ui.ctx(), &self.control_target.client, levels, machine_ready && !powering_off && !close);
        }
        let interactive = self.folder_picker.is_none() && !self.closing && !self.sound_open()
            && !close
            && !powering_off
            && ui.input(|i| i.focused);
        let can_type = interactive && matches!(status, VideoStatus::Waiting);
        if let Some(rect) = keyboard_rect {
            let mut keyboard = self.keyboard();
            if !can_type { keyboard.clear_mouse_modifiers(); }
            match keycaps::show(ui, rect, can_type.then_some(&*keyboard), interactive && machine_ready) {
                Some("freeze") => *chosen = Some(PaneCommand::Freeze),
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
        } else if restart {
            let mut next = Self::open(self.target.clone(), ui.ctx(), self.picture, self.playback);
            next.control_target = self.control_target.clone();
            next.finishing = self.finishing.take();
            next.keyboard().copy_ports(&self.keyboard());
            *self = next;
        }
        if !finished || self.replay.worker.is_some() || self.finishing.is_some() {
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
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@ultimate").unwrap(),
            name: "Test Ultimate".into(),
            http_port: 80,
            client: Arc::new(UltimateClient::new("ultimate", 80, "").unwrap()),
        };
        let mut screen = LiveScreen {
            control_target: target.clone(),
            target,
            session: Err("Stopped test source".into()),
            texture: None,
            indices: None,
            recording: None,
            folder_picker: None,
            finishing: None,
            replay: Default::default(),
            screenshot_requested: false,
            capture_message: None,
            captured_image: Default::default(),
            monitor_artwork: None,
            started: Instant::now(),
            last_frame: None,
            closing: false,
            fullscreen: false,
            playback: Default::default(),
            sound: Default::default(),
            picture: LivePicture::default(),
            keyboard: KeyboardCapture::for_viewer(&ctx),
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
                    assert!(screen.show(ui, false, false, true, &mut Default::default(), &mut None, |_| {}));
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
                let compact = viewport.x < 535.;
                let mut menus = vec![
                    tr!("Захват", "Capture"),
                    tr!("Звук", "Audio"),
                    if compact { tr!("Вид", "View") } else { tr!("Изображение", "Picture") },
                    if compact { tr!("Клав.", "Keys") } else { tr!("Клавиатура", "Keyboard") },
                    tr!("Джойстик", "Joystick"),
                    "C64",
                ];
                if viewport.x >= 540. { menus.push(tr!("Диски", "Drives")); }
                if viewport.x >= tr!(760., 650.) { menus.push(tr!("Производительность", "Performance")); }
                for menu in menus {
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
