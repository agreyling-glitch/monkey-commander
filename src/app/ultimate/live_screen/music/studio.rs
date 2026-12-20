//! Shared live sources and analysis, independently arranged for SID Studio.
use super::*;

const GAP: f32 = 7.;

fn child(ui: &mut Ui, r: Rect, id: &str) -> Ui {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(r));
    child.spacing_mut().item_spacing = vec2(5., 5.);
    child.spacing_mut().button_padding = vec2(6., 3.);
    child
}

fn split_x(r: Rect, x: f32) -> (Rect, Rect) {
    (r.with_max_x(x - GAP / 2.), r.with_min_x(x + GAP / 2.))
}
fn split_y(r: Rect, y: f32) -> (Rect, Rect) {
    (r.with_max_y(y - GAP / 2.), r.with_min_y(y + GAP / 2.))
}

impl Music {
    pub fn lighting(&self) -> bool {
        if self.studio && self.visible {
            !self.studio_lights_off
        } else {
            self.lights
        }
    }
    pub fn toggle_lighting(&mut self) {
        if self.studio && self.visible {
            self.studio_lights_off = !self.studio_lights_off;
        } else {
            self.lights = !self.lights;
        }
    }

    pub fn show_studio(
        &mut self,
        ui: &mut Ui,
        session: Option<&LiveVideo>,
        fullscreen: bool,
    ) -> (Rect, bool) {
        let status = session.map(LiveVideo::sid_status).unwrap_or_default();
        let (outer, _) =
            ui.allocate_exact_size(ui.available_size().max(vec2(0., 0.)), Sense::hover());
        ui.painter()
            .rect_filled(outer, 0, Color32::from_rgb(12, 17, 28));
        let mut body = child(ui, outer.shrink(7.), "sid-studio");
        let mut toggle = false;
        body.horizontal_wrapped(|ui| {
            let wide = ui.available_width() > 705.;
            let (icon, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
            icons::glyph(ui.painter(), icon, Glyph::Music, LEFT);
            ui.label(
                egui::RichText::new("SID STUDIO")
                    .font(semibold(15.))
                    .color(INK),
            );
            ui.add_space(6.);
            if wide && let SidStatus::Active(s) = &status {
                let standard = if s.ntsc { "NTSC" } else { "PAL" };
                let label = if s.writes == 0 {
                    tr!("Ожидание SID", "Waiting for SID").to_owned()
                } else if s.lost > 0 {
                    trf!("{} потерь", "{} lost", s.lost)
                } else {
                    trf!("{} записей", "{} writes", s.writes)
                };
                // A growing write count must not shift the controls under the pointer.
                let (counter, _) = ui.allocate_exact_size(vec2(162., 18.), Sense::hover());
                ui.painter().text(
                    counter.left_center(),
                    Align2::LEFT_CENTER,
                    format!("{standard}  ·  {label}"),
                    mono(11.),
                    if s.lost > 0 { GOLD } else { DIM },
                );
                ui.add_space(8.);
            }
            if button(ui, tr!("Свет", "Lights"), self.lighting()) {
                self.toggle_lighting();
            }
            if button(
                ui,
                if fullscreen {
                    tr!("В окне", "Windowed")
                } else {
                    tr!("Полный экран", "Full screen")
                },
                fullscreen,
            ) {
                toggle = true;
            }
            if button(ui, tr!("Выйти из студии", "Exit Studio"), false) {
                self.studio = false;
            }
            if status.is_running() {
                if button(ui, tr!("Отключить SID", "Stop Native SID"), false) {
                    self.studio = false;
                    if let Some(s) = session {
                        s.native_sid(false);
                    }
                }
            } else if toolbar_button(ui, "Native SID", true)
                .on_hover_text(native_hint())
                .clicked()
                && let Some(s) = session
            {
                s.native_sid(true);
            }
        });
        if let SidStatus::Failed(error) = &status {
            body.colored_label(GOLD, error);
        }
        let panel = self.panel.get_or_insert_with(Default::default);
        panel.voices = Default::default();
        panel.refresh(ui.ctx(), session, View::Spectrum);
        panel.advanced.collect(session, &status);
        let r = body.available_rect_before_wrap();
        if r.width() < 240. || r.height() < 105. {
            return (r, toggle);
        }
        let monitor = if r.width() >= 705. && r.height() >= 396. {
            let (top, roll) = split_y(r, r.top() + (r.height() * 0.51).max(218.));
            let width = (top.height() * 1.29).min(top.width() * 0.36).max(205.);
            let (monitor, desk) = split_x(top, top.left() + width);
            let (a, b) = split_y(desk, desk.center().y);
            let (waves, env) = split_x(a, a.center().x);
            let (mix, filter) = split_x(b, b.center().x);
            panel.studio_mix(&body, mix);
            panel.instruments(&body, &status, waves, env, filter);
            panel
                .advanced
                .studio_roll(&mut child(&mut body, roll, "studio-roll"));
            monitor
        } else {
            // Keep video and meters pinned while the remaining instruments scroll.
            let (top, lower) = split_y(r, r.top() + (r.height() * 0.34).min(246.).max(84.));
            let (monitor, mix) = split_x(top, top.left() + top.width() * 0.43);
            panel.studio_mix(&body, mix);
            let mut lower_ui = child(&mut body, lower, "studio-compact");
            egui::ScrollArea::vertical()
                .id_salt("studio-instruments")
                .show(&mut lower_ui, |ui| {
                    let width = ui.available_width();
                    let (bank, _) = ui.allocate_exact_size(
                        vec2(width, if width < 455. { 344. } else { 229. }),
                        Sense::hover(),
                    );
                    let (traces, filter) = split_y(bank, bank.bottom() - 110.);
                    let (waves, env) = if width < 455. {
                        split_y(traces, traces.center().y)
                    } else {
                        split_x(traces, traces.center().x)
                    };
                    panel.instruments(ui, &status, waves, env, filter);
                    let (roll, _) = ui.allocate_exact_size(
                        vec2(width, ui.available_height().clamp(240., 480.)),
                        Sense::hover(),
                    );
                    panel
                        .advanced
                        .studio_roll(&mut child(ui, roll, "studio-roll"));
                });
            monitor
        };
        (monitor, toggle)
    }
}

impl Panel {
    fn studio_mix(&self, ui: &Ui, r: Rect) {
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
        p.rect_filled(r, 6, FLOOR);
        let split = r.bottom() - (r.height() * 0.26).clamp(29., 55.);
        let plot = r.with_max_y(split);
        self.plot(&p, plot, View::Spectrum);
        self.vu(&p, r.with_min_y(split), false);
    }
    fn instruments(&self, ui: &Ui, status: &SidStatus, waves: Rect, env: Rect, filter: Rect) {
        for (i, r) in [waves, env, filter].into_iter().enumerate() {
            let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
            p.rect_filled(r, 6, FLOOR);
            let r = r.shrink(6.);
            if let SidStatus::Active(s) = status {
                if i == 2 {
                    advanced::filter(&p, r, s);
                } else {
                    self.advanced.draw_traces(&p, r, s, i == 0);
                }
            } else {
                let msg = if matches!(status, SidStatus::Starting) {
                    tr!("Подключение к SID…", "Connecting to SID…")
                } else {
                    tr!("Нет данных SID", "No SID data")
                };
                p.text(r.center(), Align2::CENTER_CENTER, msg, semibold(12.), DIM);
            }
        }
    }
}
