//! Optional Live View measurements. Never wait for the GPU or sample capture draws.
use super::*;
use eframe::{egui_glow, glow};
use glow::HasContext;
use monkey_commander_infra::ultimate::video::VideoStats;

pub(super) type Timer = Arc<Mutex<Gpu>>;

#[derive(Default)]
pub(super) struct Gpu {
    pending: Option<glow::Query>,
    ms: Option<f64>,
}

impl Gpu {
    pub(super) fn measure(&mut self, gl: &glow::Context, draw: impl FnOnce()) {
        let version = gl.version();
        // glow 0.17 selects the EXT result function on older desktop contexts.
        // Restrict timing to contexts with the core query-buffer entry points.
        let core = (version.major, version.minor);
        if version.is_embedded
            || core < (3, 3)
            || (core < (4, 5)
                && !gl
                    .supported_extensions()
                    .contains("GL_ARB_direct_state_access"))
        {
            draw();
            return;
        }
        // Called only by the viewport's paint callback with its GL context current.
        unsafe {
            let query = if let Some(query) = self.pending {
                if gl.get_query_parameter_u32(query, glow::QUERY_RESULT_AVAILABLE) == 0 {
                    draw();
                    return;
                }
                let ms = gl.get_query_parameter_u64(query, glow::QUERY_RESULT) as f64 / 1e6;
                self.ms = Some(self.ms.map_or(ms, |old| old + (ms - old) / 8.));
                query
            } else if let Ok(query) = gl.create_query() {
                self.pending = Some(query);
                query
            } else {
                draw();
                return;
            };
            gl.begin_query(glow::TIME_ELAPSED, query);
            draw();
            gl.end_query(glow::TIME_ELAPSED);
        }
    }
}

#[derive(Default)]
pub(super) struct Overlay {
    pub(super) gpu: Timer,
    pub(super) decode: Timer,
    start: Option<(Instant, u64)>,
    frames: u32,
    latency: Duration,
    fps: Option<f64>,
    preview: Option<f64>,
    latency_ms: Option<f64>,
    audio_ms: Option<f64>,
    video: VideoStats,
}

impl Overlay {
    pub(super) fn release(&self, ui: &Ui) {
        let timers = [self.gpu.clone(), self.decode.clone()];
        ui.painter().add(egui::PaintCallback {
            rect: ui.clip_rect(),
            callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
                for timer in &timers {
                    if let Some(query) = timer.lock().unwrap().pending.take() {
                        unsafe { painter.gl().delete_query(query) }
                    }
                }
            })),
        });
    }

    pub(super) fn frame(&mut self, ready: Instant, submitted: Instant) {
        if self.start.is_some() {
            self.frames += 1;
            self.latency += submitted.saturating_duration_since(ready);
        }
    }

    fn sample(&mut self, now: Instant, video: VideoStats, audio: Option<f64>) {
        if let Some((start, complete)) = self.start {
            let seconds = (now - start).as_secs_f64();
            if seconds < 1. {
                return;
            }
            self.fps = Some(video.complete.saturating_sub(complete) as f64 / seconds);
            self.preview = Some(f64::from(self.frames) / seconds);
            self.latency_ms = (self.frames != 0)
                .then(|| self.latency.as_secs_f64() * 1000. / f64::from(self.frames));
        }
        self.video = video;
        self.audio_ms = audio;
        self.start = Some((now, video.complete));
        self.frames = 0;
        self.latency = Duration::ZERO;
    }

    pub(super) fn show(
        &mut self,
        ui: &Ui,
        canvas: Rect,
        session: Option<&LiveVideo>,
        profile: LatencyProfile,
        crt: bool,
    ) {
        let now = Instant::now();
        if self
            .start
            .is_none_or(|(start, _)| now - start >= Duration::from_secs(1))
        {
            let (video, audio) = session.map(LiveVideo::diagnostics).unwrap_or_default();
            self.sample(now, video, audio);
        }
        if canvas.width() < 175. || canvas.height() < 48. {
            return;
        }
        let scale = ((canvas.width() - 16.) / 232.).min(1.);
        let origin = canvas.right_top() + vec2(-232. * scale - 8., 8.);
        let panel = Rect::from_min_size(origin, vec2(232., 228.) * scale);
        let p = ui
            .painter()
            .with_clip_rect(canvas.intersect(ui.clip_rect()));
        let accent = Color32::from_rgb(98, 229, 208);
        let soft = Color32::from_rgb(193, 205, 222);
        let white = Color32::WHITE;
        p.rect_filled(panel, 8, Color32::from_black_alpha(210));
        let at = |x, y| origin + vec2(x, y) * scale;
        p.circle_filled(
            at(14., 17.),
            3. * scale,
            if self.fps.is_some_and(|f| f > 0.) {
                accent
            } else {
                soft
            },
        );
        p.text(
            at(24., 17.),
            Align2::LEFT_CENTER,
            latency_label(profile),
            semibold(11. * scale),
            soft,
        );
        let number = |v: Option<f64>| v.map_or_else(|| "—".to_owned(), |x| format!("{x:.1}"));
        let ms = |v: Option<f64>| v.map_or_else(|| "—".to_owned(), |x| format!("{x:.2} ms"));
        p.text(
            at(220., 17.),
            Align2::RIGHT_CENTER,
            format!("{} FPS", number(self.fps)),
            semibold(15. * scale),
            accent,
        );
        let rule = |y| {
            p.line_segment(
                [at(12., y), at(220., y)],
                egui::Stroke::new(1., Color32::from_white_alpha(48)),
            )
        };
        rule(33.);
        let row = |y, label: &str, value: String, colour| {
            p.text(
                at(12., y),
                Align2::LEFT_CENTER,
                label,
                regular(12. * scale),
                soft,
            );
            p.text(
                at(220., y),
                Align2::RIGHT_CENTER,
                value,
                mono(12. * scale),
                colour,
            );
        };
        let interval = self.fps.filter(|f| *f > 0.).map(|f| 1000. / f);
        row(
            46.,
            tr!("Интервал кадров", "Frame interval"),
            ms(interval),
            white,
        );
        row(
            64.,
            tr!("Просмотр", "Preview"),
            format!("{} FPS", number(self.preview)),
            white,
        );
        row(
            82.,
            tr!("До отправки", "Preview submit"),
            ms(self.latency_ms),
            white,
        );
        let gpu = if crt {
            ms(self.gpu.lock().unwrap().ms)
        } else {
            tr!("Выкл.", "Off").to_owned()
        };
        row(100., tr!("ЭЛТ на GPU", "CRT shader · GPU"), gpu, white);
        row(
            118.,
            tr!("Буфер звука", "Audio buffer"),
            ms(self.audio_ms),
            white,
        );
        row(
            136.,
            tr!("Джиттер потока", "Arrival jitter"),
            ms(self.video.jitter_ms),
            white,
        );
        let decode = if gpu::active(ui.ctx()) {
            let elapsed = self.decode.lock().unwrap().ms;
            elapsed.map_or_else(|| "GPU".to_owned(), |v| format!("GPU {v:.2} ms"))
        } else {
            "CPU".to_owned()
        };
        row(154., tr!("Декодер VIC", "VIC decode"), decode, accent);
        rule(167.);
        let count =
            |y, label, n: u64| row(y, label, n.to_string(), if n > 0 { ORANGE } else { white });
        count(180., tr!("Потеряно", "Missing frames"), self.video.missing);
        count(
            198.,
            tr!("Неполные", "Incomplete frames"),
            self.video.incomplete,
        );
        count(
            216.,
            tr!("Пропуск в окне", "Preview skips"),
            self.video.skipped,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_input_from_preview_and_clears_stalled_timings() {
        let mut overlay = Overlay::default();
        let t = Instant::now();
        let mut video = VideoStats::default();
        overlay.sample(t, video, None);
        overlay.frame(t, t + Duration::from_millis(3));
        overlay.frame(t, t + Duration::from_millis(7));
        video.complete = 50;
        overlay.sample(t + Duration::from_secs(1), video, Some(25.));
        assert_eq!(overlay.fps, Some(50.));
        assert_eq!(overlay.preview, Some(2.));
        assert_eq!(overlay.latency_ms, Some(5.));
        overlay.sample(t + Duration::from_secs(2), video, None);
        assert_eq!(overlay.fps, Some(0.));
        assert_eq!(overlay.latency_ms, None);
        assert_eq!(overlay.audio_ms, None);
    }
}
