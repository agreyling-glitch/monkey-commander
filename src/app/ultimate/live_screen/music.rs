//! SID and stereo mix visualisation, local to this Live View.
use super::*;
use monkey_commander_infra::ultimate::audio::VISUAL_FRAMES as N;
mod analysis;
mod voices;
mod dashboard;
mod advanced;
mod studio;
use analysis::{Analysis, BANDS, db, energy, position};

const LEFT: Color32 = Color32::from_rgb(79, 234, 207);
const RIGHT: Color32 = Color32::from_rgb(162, 137, 255);
const GOLD: Color32 = Color32::from_rgb(255, 197, 92);
const BG: Color32 = Color32::from_rgb(17, 23, 36);
const FLOOR: Color32 = Color32::from_rgb(9, 14, 25);
const GRID: Color32 = Color32::from_rgb(40, 51, 69);
const DIM: Color32 = Color32::from_rgb(158, 175, 198);
const INK: Color32 = Color32::from_rgb(234, 242, 255);

#[derive(Clone, Copy, Default, PartialEq)]
enum View {
    #[default]
    Spectrum,
    Scope,
    Waterfall,
    Voices,
}

#[derive(Default)]
pub(super) struct Music {
    pub visible: bool,
    pub studio: bool,
    studio_lights_off: bool,
    pub lights: bool,
    view: View,
    panel: Option<Box<Panel>>,
}

#[derive(Default)]
struct Panel {
    data: Analysis,
    updated: Option<Instant>,
    received: Option<Instant>,
    texture: Option<egui::TextureHandle>,
    voices: voices::Voices,
    advanced: advanced::Advanced,
}

impl Panel {
    fn refresh(&mut self, ctx: &egui::Context, session: Option<&LiveVideo>, view: View) {
        let now = Instant::now();
        let dt = self
            .updated
            .map_or(0.04, |t| now.duration_since(t).as_secs_f32());
        ctx.request_repaint_after(Duration::from_millis(33));
        if dt < 0.032 {
            return;
        }
        self.updated = Some(now);
        let samples = self.data.samples.as_mut_slice().try_into().unwrap();
        if let Some(rate) = session.and_then(|s| s.visual_samples(samples)) {
            self.received = Some(now);
            self.data.update(rate, dt);
        } else if self
            .received
            .is_some_and(|t| now - t > Duration::from_millis(125))
        {
            self.data.samples.fill([0; 2]);
            self.data.update(self.data.rate, dt);
            if self
                .received
                .is_some_and(|t| now - t > Duration::from_secs(4))
            {
                self.received = None;
            }
        } else {
            return;
        }
        if view == View::Waterfall {
            let image = self.data.waterfall.clone();
            if let Some(texture) = &mut self.texture {
                texture.set_partial([0, 0], image, egui::TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(ctx.load_texture("SID waterfall", image, egui::TextureOptions::LINEAR));
            }
        }
    }
}

// Measure once from the label and padding. Interaction only changes the paint.
fn toolbar_button(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let ink = if selected { FLOOR } else { INK };
    let text = ui.painter().layout_no_wrap(label.to_owned(), semibold(11.), ink);
    let size = (text.size() + 2. * ui.spacing().button_padding)
        .max(vec2(24., ui.spacing().interact_size.y.max(23.)));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let base = if selected { LEFT } else { GRID };
    let fill = if response.is_pointer_button_down_on() {
        base.gamma_multiply(0.8)
    } else if response.hovered() || response.has_focus() {
        if selected { Color32::from_rgb(130, 248, 226) } else { Color32::from_rgb(58, 75, 99) }
    } else {
        base
    };
    ui.painter().rect_filled(rect, 5, fill);
    ui.painter().galley(rect.center() - text.size() * 0.5, text, ink);
    response
}

fn button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    toolbar_button(ui, label, selected).clicked()
}

pub(super) fn native_hint() -> &'static str {
    tr!("Показывать голоса SID под видео. Используйте доверенную сеть, так как данные процессора могут передаваться группе устройств.",
        "Show SID voices below live video. Use a trusted LAN as CPU bus data may be multicast.")
}

impl Music {
    pub fn start_native(&mut self, session: &LiveVideo) {
        self.visible = true;
        self.view = View::Voices;
        session.native_sid(true);
    }

    pub fn show(&mut self, ui: &mut Ui, session: Option<&LiveVideo>, ntsc: bool) {
        let sid = session.map(LiveVideo::sid_status).unwrap_or_default();
        let native = sid.is_running();
        if !self.visible {
            self.studio = false;
            if native && let Some(s) = session { s.native_sid(false); }
            self.panel = None;
            return;
        }
        let panel = self.panel.get_or_insert_with(Default::default);
        let minimum = if self.view == View::Voices && ui.available_width() < 605. {
            135.
        } else {
            96.
        };
        let height = (ui.available_height() * 0.24).clamp(minimum, 176.);
        panel.advanced.collect(session, &sid);
        let detailed = native && self.view == View::Voices;
        let min_height = if detailed {
            if ui.available_width() < 605. { 272. } else { 226. }
        } else { minimum + 48. };
        let max_height = (ui.available_height() * 0.72).max(min_height);
        egui::Panel::bottom("live-sid-music")
            .default_size(height + 48.)
            .size_range(min_height..=max_height)
            .resizable(true)
            .frame(
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(Margin::symmetric(10, 7)),
            )
            .show(ui, |ui| {
                let wide = ui.available_width() > 580.;
                ui.spacing_mut().item_spacing = vec2(5., 6.);
                ui.spacing_mut().button_padding = vec2(if wide { 9. } else { 4. }, 3.);
                ui.horizontal_wrapped(|ui| {
                    if wide {
                        let (icon, _) = ui.allocate_exact_size(vec2(19., 19.), Sense::hover());
                        icons::glyph(ui.painter(), icon, Glyph::Music, LEFT);
                        ui.label(egui::RichText::new("SID").font(semibold(14.)).color(INK));
                        ui.add_space(6.);
                    }
                    for (tab, label) in [
                        (View::Spectrum, tr!("Спектр", "Spectrum")),
                        (View::Scope, tr!("Осциллограф", "Scope")),
                        (View::Waterfall, tr!("Водопад", "Waterfall")),
                        (View::Voices, tr!("Голоса", "Voices")),
                    ] {
                        if button(ui, label, self.view == tab) {
                            self.view = tab;
                        }
                    }
                    if native {
                        if button(ui, "SID Studio", false) {
                            self.studio = true;
                            self.view = View::Voices;
                        }
                        if button(ui, tr!("Отключить SID", "Stop Native SID"), true) && let Some(s) = session {
                            s.native_sid(false);
                        }
                    } else if self.view == View::Voices {
                        if toolbar_button(ui, "Native SID", false).on_hover_text(native_hint()).clicked() && let Some(s) = session {
                            s.native_sid(true);
                        }
                    }
                    if (!native && self.view != View::Voices || ui.available_width() > 125.)
                        && button(ui, tr!("Свет", "Lights"), self.lights) {
                        self.lights = !self.lights;
                    }
                    if wide && (ui.available_width() > 126. || !native && self.view != View::Voices) {
                        let active = panel
                            .received
                            .is_some_and(|t| t.elapsed() < Duration::from_millis(150));
                        let text = if active {
                            tr!("● СТЕРЕО", "● LIVE MIX")
                        } else {
                            tr!("Нет звука", "No signal")
                        };
                        ui.label(egui::RichText::new(text).font(mono(10.)).color(if active {
                            LEFT
                        } else {
                            DIM
                        }));
                    }
                    if wide {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if button(ui, "×", false) {
                                self.visible = false;
                            }
                        });
                    } else if button(ui, "×", false) {
                        self.visible = false;
                    }
                });
                if native || self.view != View::Voices {
                    panel.voices = Default::default();
                }
                if self.view == View::Voices && let SidStatus::Failed(error) = &sid {
                    ui.colored_label(GOLD, error);
                }
                if detailed {
                    panel.advanced.tabs(ui);
                }
                panel.refresh(ui.ctx(), session, self.view);
                let height = ui.available_height().max(minimum);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let (plot, meters) = if wide {
                    let split = rect.right() - (rect.width() * 0.25).clamp(165., 245.);
                    (rect.with_max_x(split - 8.), rect.with_min_x(split))
                } else {
                    let split = rect.bottom() - 30.;
                    (rect.with_max_y(split - 4.), rect.with_min_y(split))
                };
                ui.painter().rect_filled(plot, 6, FLOOR);
                if native && self.view == View::Voices {
                    panel.advanced.draw(ui, plot, &sid);
                } else if self.view == View::Voices {
                    panel.voices.draw(ui, plot, ntsc);
                } else {
                    panel.plot(ui.painter(), plot, self.view);
                }
                panel.vu(ui.painter(), meters, wide);
            });
        if !self.visible {
            if let Some(s) = session { s.native_sid(false); }
            self.panel = None;
        }
    }

    pub fn illuminate(&self, ui: &Ui, canvas: Rect, screen: Rect, levels: [f32; 2], cabinet: bool) {
        if !self.lighting() {
            return;
        }
        let painter = ui
            .painter()
            .with_clip_rect(canvas.intersect(ui.clip_rect()));
        for (ch, colour) in [LEFT, RIGHT].into_iter().enumerate() {
            let power = ((db(levels[ch]) + 54.) / 48.).clamp(0., 1.).powi(2);
            if power < 0.001 {
                continue;
            }
            let x = if ch == 0 {
                screen.left()
            } else {
                screen.right()
            };
            let sign = if ch == 0 { -1. } else { 1. };
            let width = (screen.width() * 0.055).clamp(10., 42.);
            let margin = if cabinet {
                width.min(screen.height() * 0.2)
            } else {
                0.
            };
            let mut m = egui::Mesh::default();
            for (y, gain) in [
                (screen.top() + margin, 0.),
                (screen.center().y, 1.),
                (screen.bottom() - margin, 0.),
            ] {
                for (offset, weight) in [(-0.6, 0.), (0., 1.), (1., 0.)] {
                    let [r, g, b] = [colour.r(), colour.g(), colour.b()]
                        .map(|c| (c as f32 * power * gain * weight * 0.82) as u8);
                    m.colored_vertex(
                        pos2(x + sign * offset * width, y),
                        Color32::from_rgb_additive(r, g, b),
                    );
                }
            }
            for i in [0, 1, 3, 4] {
                m.add_triangle(i, i + 1, i + 3);
                m.add_triangle(i + 1, i + 4, i + 3);
            }
            painter.add(egui::Shape::mesh(m));
        }
    }
}

impl Panel {
    fn plot(&self, p: &egui::Painter, rect: Rect, view: View) {
        let r = rect.shrink2(vec2(10., 6.)).with_max_y(rect.bottom() - 18.);
        if view == View::Waterfall {
            if let Some(texture) = &self.texture {
                p.image(
                    texture.id(),
                    r,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
        } else {
            for i in 0..=4 {
                let y = r.top() + r.height() * i as f32 / 4.;
                p.hline(r.x_range(), y, Stroke::new(1., GRID));
            }
        }
        if view == View::Scope {
            for i in 0..=5 {
                let x = r.left() + r.width() * i as f32 / 5.;
                p.vline(x, r.y_range(), Stroke::new(1., GRID));
                p.text(
                    pos2(x, rect.bottom() - 9.),
                    Align2::CENTER_CENTER,
                    if i == 0 {
                        "0 ms".to_owned()
                    } else {
                        format!("{:.1}", i as f32 * 511000. / (5. * self.data.rate as f32))
                    },
                    mono(9.),
                    DIM,
                );
            }
            for (ch, colour) in [LEFT, RIGHT].into_iter().enumerate() {
                let centre = r.top() + r.height() * (0.25 + 0.5 * ch as f32);
                let points = self
                    .data
                    .scope(ch)
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        pos2(
                            r.left() + r.width() * i as f32 / 511.,
                            centre - s[ch] as f32 / 32768. * r.height() * 0.24,
                        )
                    })
                    .collect();
                p.add(egui::Shape::line(points, Stroke::new(1.4, colour)));
            }
            return;
        }
        for (hz, label) in [
            (60., "60 Hz"),
            (125., "125"),
            (250., "250"),
            (500., "500"),
            (1000., "1k"),
            (2000., "2k"),
            (4000., "4k"),
            (8000., "8k"),
            (16000., "16k"),
        ] {
            if r.width() < 285. && matches!(hz as u32, 125 | 500 | 2000 | 8000) {
                continue;
            }
            let x = r.left() + r.width() * position(hz);
            p.text(
                pos2(x, rect.bottom() - 9.),
                Align2::CENTER_CENTER,
                label,
                mono(10.),
                DIM,
            );
            if view == View::Spectrum {
                p.vline(x, r.y_range(), Stroke::new(1., GRID));
            }
        }
        if view == View::Spectrum {
            let step = r.width() / BANDS as f32;
            for (i, pair) in self.data.bands.iter().enumerate() {
                for (ch, colour) in [LEFT, RIGHT].into_iter().enumerate() {
                    let x = r.left() + step * (i as f32 + 0.44 * ch as f32);
                    let bar = Rect::from_min_max(
                        pos2(x, r.bottom() - (pair[ch] * r.height()).max(1.)),
                        pos2(x + step * 0.39, r.bottom()),
                    );
                    p.rect_filled(bar, 1, colour.gamma_multiply(0.45 + 0.55 * pair[ch]));
                }
            }
        }
    }

    fn vu(&self, p: &egui::Painter, rect: Rect, wide: bool) {
        p.rect_filled(rect, 6, FLOOR);
        let r = rect.shrink2(vec2(10., 3.));
        if wide {
            p.text(
                r.left_top() + vec2(0., 3.),
                Align2::LEFT_TOP,
                "VU",
                semibold(12.),
                INK,
            );
            p.text(
                r.right_top() + vec2(0., 3.),
                Align2::RIGHT_TOP,
                "RMS  ·  dBFS",
                mono(10.),
                DIM,
            );
        }
        for (ch, colour) in [LEFT, RIGHT].into_iter().enumerate() {
            let y = r.top()
                + r.height()
                    * (if wide {
                        0.40 + 0.40 * ch as f32
                    } else {
                        0.25 + 0.5 * ch as f32
                    });
            let level = self.data.meters[ch];
            let text = if level < 0.00025 {
                "—".to_owned()
            } else {
                format!("{:.1}", db(level))
            };
            p.text(
                pos2(r.left(), y),
                Align2::LEFT_CENTER,
                ["L", "R"][ch],
                semibold(11.),
                colour,
            );
            p.text(
                pos2(r.right(), y),
                Align2::RIGHT_CENTER,
                text,
                mono(11.),
                INK,
            );
            let x = r.left() + 15.;
            let step = (r.width() - 55.) / 30.;
            let h = if wide {
                (r.height() * 0.16).min(16.)
            } else {
                7.
            };
            for i in 0..30 {
                let c = if i >= 28 {
                    RED
                } else if i >= 24 {
                    GOLD
                } else {
                    colour
                };
                let lit = energy(level) * 30. > i as f32
                    || (energy(self.data.peaks[ch]) * 30.).ceil() as i32 == i + 1;
                let bar = Rect::from_min_size(
                    pos2(x + i as f32 * step, y - h * 0.5),
                    vec2((step - 1.).max(1.), h),
                );
                p.rect_filled(bar, 1, if lit { c } else { GRID });
            }
        }
    }
}

#[cfg(test)]
mod toolbar_tests {
    use super::*;

    #[test]
    fn sid_toolbar_is_stable_across_hover_and_press() {
        for width in [360., 800., 1357.] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let draw = |events| {
                let mut buttons = Vec::new();
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 160.))),
                    events,
                    ..Default::default()
                }, |ui| {
                    buttons.clear();
                    ui.spacing_mut().button_padding = vec2(if width > 580. {9.} else {4.}, 3.);
                    ui.horizontal_wrapped(|ui| {
                        for (i, name) in ["Spectrum", "Scope", "Waterfall", "Voices", "Stop Native SID", "Lights", "×"].iter().enumerate() {
                            let response = toolbar_button(ui, name, matches!(i, 0 | 4 | 5));
                            buttons.push((response.rect, response.hovered()));
                        }
                    });
                });
                output.textures_delta.clear();
                for (rect, _) in &buttons {
                    assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Rect(r) if r.rect == *rect)));
                }
                buttons
            };
            let layout = |buttons: &[(Rect, bool)]| buttons.iter().map(|b| b.0).collect::<Vec<_>>();
            let expected = layout(&draw(vec![]));
            for (i, rect) in expected.iter().enumerate() {
                let pos = rect.center();
                let hovered = draw(vec![egui::Event::PointerMoved(pos)]);
                assert!(hovered[i].1);
                assert_eq!(layout(&hovered), expected);
                for pressed in [true, false] {
                    let frame = draw(vec![egui::Event::PointerButton {
                        pos, pressed, button: egui::PointerButton::Primary, modifiers: Default::default()
                    }]);
                    assert_eq!(layout(&frame), expected);
                }
            }
        }
    }
}
