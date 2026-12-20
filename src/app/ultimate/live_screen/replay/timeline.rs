use super::*;

pub(super) struct Review {
    clip: Arc<ReplayClip>,
    frame: usize,
    first: usize,
    last: usize,
    speed: f64,
    // Wall clock and clip time at the last Play or speed change.
    playing: Option<(f64, f64)>,
    texture: Option<egui::TextureHandle>,
    uploaded: Option<(usize, monkey_commander_infra::ultimate::video::Palette)>,
}

impl Review {
    fn new(clip: ReplayClip, position: f64) -> Self {
        let last = clip.last();
        let frame = clip.frame_at(clip.seconds(last) * position);
        Self {
            clip: Arc::new(clip),
            frame,
            first: 0,
            last,
            speed: 1.,
            playing: None,
            texture: None,
            uploaded: None,
        }
    }

    fn seek(&mut self, frame: usize) {
        self.frame = frame.min(self.clip.last());
        self.playing = None;
    }

    fn play(&mut self, now: f64) {
        if self.frame >= self.last || self.frame < self.first {
            self.frame = self.first;
        }
        self.playing = Some((now, self.clip.seconds(self.frame)));
    }

    fn advance(&mut self, now: f64) {
        if let Some((start, from)) = self.playing {
            let seconds = from + (now - start).max(0.) * self.speed;
            if seconds >= self.clip.seconds(self.last) {
                self.seek(self.last);
            } else {
                self.frame = self.clip.frame_at(seconds);
            }
        }
    }

    fn upload(&mut self, ctx: &egui::Context, picture: LivePicture) {
        let palette = picture.colours();
        if self.uploaded == Some((self.frame, palette)) {
            return;
        }
        let colours = palette.map(|[r, g, b]| Color32::from_rgb(r, g, b));
        let (size, pixels) = self.clip.preview_pixels(self.frame, &colours);
        let image = egui::ColorImage::new(size, pixels);
        let options = egui::TextureOptions::NEAREST;
        if let Some(t) = &mut self.texture {
            t.set(image, options);
        } else {
            self.texture = Some(ctx.load_texture("instant-replay", image, options));
        }
        self.uploaded = Some((self.frame, palette));
    }
}

fn clock(seconds: f64) -> String {
    let ms = (seconds * 1000.).round() as u64;
    format!("{}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

// Map time to a physical track. The highlighted interval includes both marked frames.
fn scrubber(ui: &mut Ui, duration: f64, cursor: f64, range: [f64; 2]) -> Option<f64> {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::click_and_drag());
    let track = rect.shrink2(vec2(7., 9.));
    let p = ui.painter();
    let x = |secs: f64| track.left() + track.width() * (secs / duration.max(0.001)) as f32;
    p.rect_filled(track, 3., SLATE());
    if duration > 0. {
        let [a, b] = range.map(x);
        p.rect_filled(
            Rect::from_min_max(pos2(a, track.top()), pos2(b, track.bottom())),
            3.,
            BLUE(),
        );
        for i in 1..10 {
            let at = x(duration * i as f64 / 10.);
            p.vline(
                at,
                track.y_range(),
                Stroke::new(1., Color32::from_black_alpha(80)),
            );
        }
        for at in [a, b] {
            p.vline(
                at,
                rect.top() + 4.0..=rect.bottom() - 4.,
                Stroke::new(2., BLUE()),
            );
        }
        p.circle_filled(pos2(x(cursor), rect.center().y), 6., TEXT());
    }
    let fraction =
        |pos: egui::Pos2| ((pos.x - track.left()) / track.width().max(1.)).clamp(0., 1.) as f64;
    if duration > 0. && (response.clicked() || response.dragged() || response.drag_started()) {
        return response.interact_pointer_pos().map(fraction);
    }
    if let Some(pos) = response.hover_pos() {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(clock(duration * fraction(pos)));
    }
    None
}

impl ReplayCapture {
    pub(in crate::app::ultimate::live_screen) fn reviewing(&self) -> bool {
        self.review.is_some()
    }

    pub(in crate::app::ultimate::live_screen) fn texture(&self) -> Option<&egui::TextureHandle> {
        self.review.as_ref()?.texture.as_ref()
    }

    pub(super) fn seconds(&self) -> u64 {
        match self.minutes {
            1 => 60,
            3 => 180,
            _ => 30,
        }
    }

    pub(in crate::app::ultimate::live_screen) fn live(&mut self) {
        if let Some(buffer) = &self.buffer {
            buffer.go_live();
        }
        self.review = None;
    }

    pub(in crate::app::ultimate::live_screen) fn timeline(
        &mut self,
        ui: &mut Ui,
        picture: LivePicture,
        playback: config::Playback,
        prefs: &config::LiveCapture,
        message: &mut Option<String>,
    ) {
        if !self.visible || self.buffer.is_none() {
            return;
        }
        egui::Panel::bottom("c64-replay-timeline")
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(CARD())
                    .inner_margin(Margin::symmetric(12, 6)),
            )
            .show(ui, |ui| {
                if let Err(err) = self.controls(ui, picture, playback, prefs) {
                    *message = Some(trf!("Ошибка повтора: {err}", "Replay failed: {err}"));
                }
            });
    }

    fn controls(
        &mut self,
        ui: &mut Ui,
        picture: LivePicture,
        playback: config::Playback,
        prefs: &config::LiveCapture,
    ) -> Result<(), String> {
        let buffer = self.buffer.as_ref().unwrap().clone();
        let now = ui.input(|i| i.time);
        if let Some(r) = &mut self.review {
            r.advance(now);
        }
        let (duration, cursor, range) = if let Some(r) = &self.review {
            (
                r.clip.seconds(r.clip.last()),
                r.clip.seconds(r.frame),
                [r.clip.seconds(r.first), r.clip.seconds(r.last)],
            )
        } else {
            let span = buffer.buffered_seconds();
            (span, span, [0., span])
        };
        let mut back = false;
        let mut pause = false;
        ui.horizontal_wrapped(|ui| {
            if self.review.is_some() {
                ui.colored_label(ORANGE, tr!("ПОВТОР", "REPLAY"));
                ui.monospace(format!("{} / {}", clock(cursor), clock(duration)));
                if ui.button(tr!("К эфиру", "Go live")).clicked() {
                    back = true;
                }
            } else {
                ui.colored_label(BLUE(), tr!("ЭФИР", "LIVE"));
                pause = ui
                    .add_enabled(duration > 0., egui::Button::new(tr!("Пауза", "Pause")))
                    .clicked();
                ui.monospace(format!("{:.1} / {} s", duration, self.seconds()))
                    .on_hover_text(tr!("До 100 МБ на 30 секунд. При просмотре буфер сохраняется отдельно.",
                        "Up to 100 MiB per 30 seconds. Reviewing a clip also retains its buffered frames."));
                for (value, label) in [(0, "30 s"), (1, "1 min"), (3, "3 min")] {
                    if ui.selectable_label(self.minutes == value, label).clicked() {
                        self.minutes = value;
                        buffer.set_window(self.seconds());
                    }
                }
                if ui.button(tr!("Скрыть", "Hide")).on_hover_text(tr!("Буфер продолжает работать", "Keep buffering in the background")).clicked() {
                    self.visible = false;
                }
            }
            if let Some(r) = &self.review {
                ui.weak(format!("#{} / {}",r.frame+1,r.clip.last()+1));
            }
        });
        let seek = scrubber(ui, duration, cursor, range);
        if back {
            self.live();
            return Ok(());
        }
        if let Some(fraction) = seek.or(pause.then_some(1.)) {
            if let Some(r) = &mut self.review {
                r.seek(r.clip.frame_at(duration * fraction));
            } else {
                self.review = Some(Review::new(buffer.timeline()?, fraction));
            }
        }
        let Some(r) = &mut self.review else {
            return Ok(());
        };
        let mut export = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button("−1")
                .on_hover_text(tr!("Назад на кадр", "Previous frame"))
                .clicked()
            {
                r.seek(r.frame.saturating_sub(1));
            }
            let toggle = if r.playing.is_some() {
                tr!("Пауза", "Pause")
            } else {
                tr!("Смотреть", "Play")
            };
            if ui.button(toggle).clicked() {
                if r.playing.is_some() {
                    r.playing = None;
                } else {
                    r.play(now);
                }
            }
            if ui
                .small_button("+1")
                .on_hover_text(tr!("Вперёд на кадр", "Next frame"))
                .clicked()
            {
                r.seek(r.frame + 1);
            }
            for (speed, label) in [(0.25, "¼×"), (0.5, "½×"), (1., "1×")] {
                if ui.selectable_label(r.speed == speed, label).clicked() {
                    r.speed = speed;
                    if r.playing.is_some() {
                        r.play(now);
                    }
                }
            }
            ui.separator();
            if ui.button(tr!("Начало", "Mark in")).clicked() {
                r.first = r.frame;
                if r.last <= r.first {
                    r.last = r.clip.last();
                }
            }
            if ui.button(tr!("Конец", "Mark out")).clicked() {
                r.last = r.frame;
                if r.first >= r.last {
                    r.first = 0;
                }
            }
            ui.monospace(format!(
                "{:.2} s",
                r.clip.seconds(r.last) - r.clip.seconds(r.first)
            ));
            use monkey_commander_infra::ultimate::recording::Resolution;
            let size = match prefs.recording.resolution {
                Resolution::Native => tr!("Исходное", "Native"),
                Resolution::Hd => "720p",
                Resolution::FullHd => "1080p",
                Resolution::Qhd => "1440p",
                Resolution::Uhd => "4K",
            };
            ui.weak(size).on_hover_text(tr!(
                "Захват → Параметры записи",
                "Capture → Recording settings"
            ));
            let enabled = self.worker.is_none() && r.last > r.first;
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(tr!("Сохранить клип", "Save clip")),
                )
                .clicked()
            {
                export = Some(false);
            }
            if ui.add_enabled(enabled, egui::Button::new("GIF")).clicked() {
                export = Some(true);
            }
        });
        if r.playing.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(8));
        }
        r.upload(ui.ctx(), picture);
        buffer.preview(&r.clip, r.frame, r.playing.is_some() && r.speed == 1.);
        if let Some(gif) = export {
            let clip = r.clip.selection(r.first, r.last)?;
            let kind = if gif {
                ExportKind::Gif
            } else {
                ExportKind::Selection
            };
            self.start_export(clip, kind, prefs, picture, playback)?;
        }
        Ok(())
    }
}
