//! Register-driven views. Only Scope and the meters use measured PCM.
use super::*;
mod piano;
use monkey_commander_infra::ultimate::live::SidSnapshot;
use std::collections::VecDeque;

const COLOURS: [Color32; 3] = [LEFT, RIGHT, GOLD];
const ATTACK: [f32; 16] = [
    2., 8., 16., 24., 38., 56., 68., 80., 100., 250., 500., 800., 1000., 3000., 5000., 8000.,
];

#[derive(Default, Clone, Copy, PartialEq)]
enum Page {
    #[default]
    Voices,
    Waves,
    Roll,
    Trace,
    Envelope,
    Filter,
    Registers,
}

#[derive(Default)]
pub(super) struct Advanced {
    page: Page,
    range: Option<u32>,
    piano: piano::Roll,
    history: VecDeque<(Instant, [Option<f32>; 3])>,
    last: Option<(Instant, SidSnapshot)>,
    flash: [Option<Instant>; 25],
    gates: [Option<Instant>; 3],
    release: [f32; 3],
    phase: [f32; 3],
}

fn text(p: &egui::Painter, x: f32, y: f32, s: impl ToString, c: Color32) {
    p.text(pos2(x, y), Align2::LEFT_CENTER, s, mono(11.), c);
}
fn row(r: Rect, i: usize, n: usize) -> Rect {
    let h = r.height() / n as f32;
    Rect::from_min_size(pos2(r.left(), r.top() + i as f32 * h), vec2(r.width(), h))
        .shrink2(vec2(0., 1.))
}
fn adsr(b: &[u8]) -> [f32; 4] {
    [
        ATTACK[(b[5] >> 4) as usize],
        3. * ATTACK[(b[5] & 15) as usize],
        (b[6] >> 4) as f32 / 15.,
        3. * ATTACK[(b[6] & 15) as usize],
    ]
}
fn envelope([a, d, s, r]: [f32; 4], gate: bool, ms: f32, release: f32) -> (usize, f32, f32) {
    if !gate {
        let t = (ms / r).min(1.);
        return (3, t, release * (1. - t));
    }
    if ms < a {
        return (0, ms / a, ms / a);
    }
    if ms < a + d {
        let t = (ms - a) / d;
        return (1, t, 1. - t * (1. - s));
    }
    (2, 0.5, s)
}
fn oscillator(ctrl: u8, phase: f32, width: f32) -> f32 {
    if ctrl & 8 != 0 || ctrl & 0xf0 == 0 {
        return 0.;
    }
    let x = phase.fract();
    let mut v = 4095u32;
    if ctrl & 16 != 0 {
        v &= ((1. - (2. * x - 1.).abs()) * 4095.) as u32;
    }
    if ctrl & 32 != 0 {
        v &= (x * 4095.) as u32;
    }
    if ctrl & 64 != 0 && x < width {
        v = 0;
    }
    if ctrl & 128 != 0 {
        // Deterministic stepped preview, not the SID's internal shift register.
        let n = (phase * 16.).floor() as u32;
        v &= n.wrapping_mul(0x9e3779b9).rotate_left(13)
            ^ n.wrapping_mul(0x85ebca6b).rotate_right(12);
    }
    v as f32 / 2047.5 - 1.
}
impl Advanced {
    pub(super) fn collect(&mut self, session: Option<&LiveVideo>, status: &SidStatus) {
        if !matches!(status, SidStatus::Active(_)) {
            if self.last.is_some() {
                self.piano.clear();
                *self = Self {
                    piano: std::mem::take(&mut self.piano),
                    page: self.page,
                    range: self.range,
                    ..Default::default()
                };
            }
            return;
        }
        if let Some(session) = session {
            for (at, s) in session.take_sid_samples() {
                self.ingest(at, s);
            }
        }
    }
    fn ingest(&mut self, at: Instant, s: SidSnapshot) {
        let prev = self.last;
        let dt = prev.map_or(0., |(t, _)| at.duration_since(t).as_secs_f32());
        let gap = prev.is_some_and(|(_, p)| p.lost != s.lost || dt > 0.12);
        if gap {
            self.gates = [None; 3];
            self.history.push_back((at, [None; 3]));
        }
        for j in 0..25 {
            if s.changed & (1 << j) != 0 {
                self.flash[j] = Some(at);
            }
        }
        let mut pitches = [None; 3];
        for i in 0..3 {
            let offset = i * 7;
            let b = &s.registers[offset..];
            let known = s.known >> offset;
            let v = voices::voice(b, s.ntsc);
            if known & 3 == 3 {
                self.phase[i] = (self.phase[i] + dt * v.hz).rem_euclid(256.);
                if known & 16 != 0 && v.gate && v.hz > 0. {
                    pitches[i] = Some(69. + 12. * (v.hz / 440.).log2());
                }
            }
            if known & 16 == 0 {
                self.gates[i] = None;
                continue;
            }
            if self.gates[i].is_none()
                || prev.is_some_and(|(_, p)| {
                    p.triggers[i] != s.triggers[i] || (p.registers[offset + 4] ^ b[4]) & 1 != 0
                })
            {
                self.release[i] = if !v.gate {
                    self.gates[i].map_or(0., |t| {
                        envelope(adsr(b), true, (at - t).as_secs_f32() * 1000., 0.).2
                    })
                } else {
                    0.
                };
                self.gates[i] = Some(at);
            }
        }
        self.piano.sample(at, pitches, s.triggers, gap);
        // Retain both ends of sustained notes without storing thousands of identical points.
        let n = self.history.len();
        if !gap
            && n >= 2
            && self.history[n - 1].1 == pitches
            && self.history[n - 2].1 == pitches
            && at.duration_since(self.history[n - 2].0) < Duration::from_millis(75)
        {
            self.history.pop_back();
        }
        self.history.push_back((at, pitches));
        while self
            .history
            .front()
            .is_some_and(|(t, _)| at.duration_since(*t) > Duration::from_secs(30))
        {
            self.history.pop_front();
        }
        self.last = Some((at, s));
    }
    pub(super) fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 5.;
            for (page, name) in [
                (Page::Voices, tr!("Обзор", "Overview")),
                (Page::Waves, tr!("Волны", "Waveforms")),
                (Page::Roll, tr!("Ноты", "Piano Roll")),
                (Page::Trace, tr!("Высота тона", "Pitch Trace")),
                (Page::Envelope, tr!("Огибающие", "Envelopes")),
                (Page::Filter, tr!("Фильтр", "Filter")),
                (Page::Registers, tr!("Регистры", "Registers")),
            ] {
                if button(ui, name, self.page == page) {
                    self.page = page;
                }
            }
            if matches!(self.page, Page::Roll | Page::Trace) {
                self.history_controls(ui);
            }
            if self.page == Page::Roll {
                self.piano.controls(ui);
            }
        });
    }
    fn history_controls(&mut self, ui: &mut Ui) {
        for seconds in [5, 10, 15, 20, 30] {
            if button(ui, &format!("{seconds}s"), self.range.unwrap_or(10) == seconds) {
                self.range = Some(seconds);
            }
        }
    }

    pub(super) fn studio_roll(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(tr!("Ноты", "Piano Roll")).font(semibold(13.)).color(INK));
            self.history_controls(ui);
            self.piano.controls(ui);
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(),ui.available_height().max(76.)),Sense::hover());
        ui.painter().rect_filled(r,6,FLOOR);
        self.piano.draw(ui,ui.painter(),r.shrink(6.),self.range.unwrap_or(10));
    }

    pub(super) fn draw(&self, ui: &Ui, rect: Rect, status: &SidStatus) {
        let SidStatus::Active(s) = status else {
            return dashboard::paint(ui, rect, status);
        };
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let r = rect.shrink(6.);
        if r.width() < 180. || r.height() < 64. {
            return;
        }
        match self.page {
            Page::Voices => dashboard::paint(ui, rect, status),
            Page::Roll => self.piano.draw(ui, &p, r, self.range.unwrap_or(10)),
            Page::Trace => self.trace(&p, r),
            Page::Registers => self.registers(ui, &p, r, s),
            Page::Filter => filter(&p, r, s),
            Page::Waves | Page::Envelope => self.traces(&p, r, s),
        }
    }
    fn traces(&self, p: &egui::Painter, r: Rect, s: &SidSnapshot) {
        self.draw_traces(p, r, s, self.page == Page::Waves);
    }

    pub(super) fn draw_traces(&self, p: &egui::Painter, r: Rect, s: &SidSnapshot, waves: bool) {
        let title = if waves {
            tr!("Модель генераторов", "Reconstructed oscillators")
        } else {
            tr!("Оценка ADSR", "Estimated ADSR")
        };
        text(p, r.left() + 4., r.top() + 7., title, DIM);
        for (i, c) in COLOURS.into_iter().enumerate() {
            let card = row(r.with_min_y(r.top() + 17.), i, 3);
            p.rect_filled(card, 4, BG);
            let b = &s.registers[i * 7..];
            let mask = s.known >> (i * 7);
            let v = voices::voice(b, s.ntsc);
            let y = card.center().y;
            text(p, card.left() + 5., y, format!("V{}", i + 1), c);
            let wide = card.width() > 365.;
            let label_width = if waves && b[4].count_ones() <= 2 { 94. } else { 222. };
            let left = card.left() + if wide { label_width } else { 34. };
            let right = card.right() - 7.;
            let h = (card.height() - 9.).max(4.);
            let graph = Rect::from_min_max(pos2(left, y - h / 2.), pos2(right, y + h / 2.));
            let need = if !waves {
                112
            } else if b[4] & 64 != 0 {
                31
            } else {
                19
            };
            if mask & need != need {
                text(
                    p,
                    card.left() + 34.,
                    y,
                    tr!("Ожидание регистров…", "Waiting for registers…"),
                    DIM,
                );
                continue;
            }
            if waves {
                let ctrl = b[4];
                if wide {
                    let tags = format!(
                        "{}{}{}",
                        v.waveform,
                        if ctrl & 2 != 0 { " SYNC" } else { "" },
                        if ctrl & 4 != 0 { " RING" } else { "" }
                    );
                    text(p, card.left() + 30., y, tags, c);
                }
                p.line_segment(
                    [graph.left_center(), graph.right_center()],
                    Stroke::new(1., GRID),
                );
                let n = graph.width().clamp(90., 800.) as usize;
                let pts = (0..=n)
                    .map(|j| {
                        let u = j as f32 / n as f32;
                        let amp = oscillator(
                            ctrl,
                            self.phase[i] + u * v.hz * 0.006,
                            v.width as f32 / 4096.,
                        );
                        pos2(left + u * graph.width(), y - h * amp * 0.46)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(1.5, c)));
            } else {
                let rates = adsr(b);
                let [a, d, sus, rel] = rates;
                if wide {
                    text(
                        p,
                        card.left() + 30.,
                        y,
                        format!("A{a:.0} D{d:.0} S{:.0} R{rel:.0}", sus * 15.),
                        DIM,
                    );
                }
                let durations = [a.sqrt() + 6., d.sqrt() + 6., 30., rel.sqrt() + 6.];
                let sum = durations.iter().sum::<f32>();
                let mut x = left;
                let mut points = vec![graph.left_bottom()];
                let marker = self.gates[i].map(|t| {
                    envelope(
                        rates,
                        v.gate,
                        t.elapsed().as_secs_f32() * 1000.,
                        self.release[i],
                    )
                });
                for (j, level) in [1., sus, sus, 0.].into_iter().enumerate() {
                    let dx = graph.width() * durations[j] / sum;
                    if let Some((part, t, value)) = marker
                        && j == part
                    {
                        p.circle_filled(pos2(x + t * dx, graph.bottom() - value * h), 3.5, INK);
                    }
                    x += dx;
                    points.push(pos2(x, graph.bottom() - level * h));
                    if j != 3 {
                        p.vline(x, graph.y_range(), Stroke::new(1., GRID));
                    }
                }
                p.add(egui::Shape::line(points, Stroke::new(1.5, c)));
            }
        }
    }

    fn trace(&self, p: &egui::Painter, r: Rect) {
        let now = Instant::now();
        let span = self.range.unwrap_or(10) as f32;
        let left = r.left() + 35.;
        let right = r.right() - 4.;
        let w = right - left;
        let px = w / span;
        for (i, c) in COLOURS.into_iter().enumerate() {
            let lane = row(r, i, 3);
            p.rect_filled(lane, 4, BG);
            text(p, r.left() + 5., lane.center().y, format!("V{}", i + 1), c);
            for t in 0..span as usize {
                p.vline(right - t as f32 * px, lane.y_range(), Stroke::new(1., GRID));
            }
            let y = |pitch: f32| {
                lane.bottom() - 4. - (pitch - 12.).clamp(0., 96.) / 96. * (lane.height() - 8.)
            };
            for octave in [36., 60., 84.] {
                p.hline(left..=right, y(octave), Stroke::new(0.5, GRID));
            }
            let mut last = None;
            let mut label_end = left;
            let mut end = right;
            let current = self
                .history
                .back()
                .and_then(|(_, notes)| notes[i])
                .map(|pitch| pitch.round() as i32);
            for (time, notes) in self.history.iter().rev() {
                let age = now.duration_since(*time).as_secs_f32();
                if age > span {
                    break;
                }
                let x = right - age * px;
                if let Some(pitch) = notes[i] {
                    let key = pitch.round() as i32;
                    let pt = pos2(x, y(pitch));
                    if let Some((prev, prev_note)) = last
                        && (pitch - prev_note as f32).abs() < 1.6
                        && end - x < px * 0.1
                    {
                        p.line_segment([pt, prev], Stroke::new(2.5, c));
                    } else {
                        p.line_segment(
                            [pt, pos2((end.min(x + px * 0.025)).max(x + 1.), pt.y)],
                            Stroke::new(2.5, c),
                        );
                    }
                    last = Some((pt, key));
                } else {
                    last = None;
                }
                end = x;
            }
            // Label held notes where there is room, leaving rapid arpeggios legible.
            if lane.height() > 34. {
                let mut prior = None;
                for (time, notes) in &self.history {
                    let x = right - now.duration_since(*time).as_secs_f32() * px;
                    if x < left {
                        continue;
                    }
                    let key = notes[i].map(|k| k.round() as i32);
                    if let Some(k) = key
                        && (0..128).contains(&k)
                        && key != prior
                        && x >= label_end
                        && x < right - 38.
                    {
                        text(
                            p,
                            x,
                            (y(k as f32) - 10.).max(lane.top() + 7.),
                            dashboard::note(k),
                            INK,
                        );
                        label_end = x + 34.;
                    }
                    prior = key;
                }
            }
            if let Some(k) = current
                && (0..128).contains(&k)
                && lane.height() >= 31.
            {
                text(
                    p,
                    r.left() + 5.,
                    lane.center().y + 12.,
                    dashboard::note(k),
                    DIM,
                );
            }
            p.vline(right, lane.y_range(), Stroke::new(1., c));
        }
    }
    fn registers(&self, ui: &Ui, p: &egui::Painter, r: Rect, s: &SidSnapshot) {
        let cols = if r.width() > 500. { 7 } else { 5 };
        let w = r.width() / cols as f32;
        let h = r.height() / 25usize.div_ceil(cols) as f32;
        for j in 0..25 {
            let cell = Rect::from_min_size(
                r.min + vec2((j % cols) as f32 * w, (j / cols) as f32 * h),
                vec2(w, h),
            )
            .shrink(1.);
            let c = if j < 21 { COLOURS[j / 7] } else { INK };
            let known = s.known & (1 << j) != 0;
            let flash =
                self.flash[j].map_or(0., |at| (1. - at.elapsed().as_secs_f32() * 3.).max(0.));
            p.rect_filled(
                cell,
                3,
                if known {
                    BG.lerp_to_gamma(c, flash * 0.42)
                } else {
                    BG
                },
            );
            let addr = format!("$D4{j:02X}");
            let val = if known {
                format!("{:02X}", s.registers[j])
            } else {
                "—".into()
            };
            if cell.height() > 32. {
                p.text(
                    cell.center() - vec2(0., 7.),
                    Align2::CENTER_CENTER,
                    &addr,
                    mono(10.),
                    DIM,
                );
                p.text(
                    cell.center() + vec2(0., 7.),
                    Align2::CENTER_CENTER,
                    val,
                    mono(13.),
                    c,
                );
            } else {
                let label = if w > 69. {
                    addr.clone()
                } else {
                    format!("{j:02X}")
                };
                p.text(
                    cell.center(),
                    Align2::CENTER_CENTER,
                    format!("{label} {val}"),
                    mono(10.),
                    c,
                );
            }
            let desc = if j < 21 {
                format!(
                    "V{}  {}",
                    j / 7 + 1,
                    [
                        "Frequency LO",
                        "Frequency HI",
                        "Pulse LO",
                        "Pulse HI",
                        "Control",
                        "Attack / Decay",
                        "Sustain / Release"
                    ][j % 7]
                )
            } else {
                [
                    "Cutoff LO",
                    "Cutoff HI",
                    "Resonance / Routing",
                    "Mode / Volume",
                ][j - 21]
                    .into()
            };
            ui.interact(cell, ui.scope_id().with(("sid-reg", j)), Sense::hover())
                .on_hover_text(format!("{addr}   {desc}"));
        }
    }
}

pub(super) fn filter(p: &egui::Painter, r: Rect, s: &SidSnapshot) {
    let b = &s.registers;
    let has = |i: usize| s.known & (1u32 << i) != 0;
    let cutoff = u16::from(b[22]) * 8 + u16::from(b[21] & 7);
    for (i, (name, value, max, known)) in [
        (tr!("Срез", "Cutoff"), cutoff, 2047, has(21) && has(22)),
        (
            tr!("Резонанс", "Resonance"),
            u16::from(b[23] >> 4),
            15,
            has(23),
        ),
        (
            tr!("Громкость", "Volume"),
            u16::from(b[24] & 15),
            15,
            has(24),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let lane = row(r, i, 5);
        let y = lane.center().y;
        text(p, r.left() + 4., y, name, DIM);
        let bar = Rect::from_min_max(pos2(r.left() + 86., y - 3.), pos2(r.right() - 82., y + 3.));
        p.rect_filled(bar, 3, GRID);
        if known {
            p.rect_filled(
                bar.with_max_x(bar.left() + bar.width() * value as f32 / max as f32),
                3,
                COLOURS[i],
            );
        }
        text(
            p,
            bar.right() + 10.,
            y,
            if known {
                format!("{value}/{max}")
            } else {
                "—".into()
            },
            INK,
        );
    }
    for (i, (name, reg, names)) in [
        (tr!("Входы", "Routing"), 23, ["V1", "V2", "V3", "EXT"]),
        (tr!("Режим", "Mode"), 24, ["LP", "BP", "HP", "V3 OFF"]),
    ]
    .into_iter()
    .enumerate()
    {
        let lane = row(r, i + 3, 5);
        text(p, r.left() + 4., lane.center().y, name, DIM);
        let step = (r.width() - 80.) / 4.;
        for (j, tag) in names.iter().enumerate() {
            let on = b[reg] & (1 << (j + i * 4)) != 0;
            let x = r.left() + 80. + j as f32 * step;
            let chip = Rect::from_center_size(
                pos2(x + step / 2., lane.center().y),
                vec2(step - 3., lane.height().min(24.)),
            );
            p.rect_filled(
                chip,
                3,
                if has(reg) && on {
                    if j == 3 { GOLD } else { LEFT }
                } else {
                    GRID
                },
            );
            p.text(
                chip.center(),
                Align2::CENTER_CENTER,
                if has(reg) { *tag } else { "—" },
                mono(10.),
                if has(reg) && on { FLOOR } else { DIM },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oscillator_and_envelope_follow_registers() {
        assert!(oscillator(64, 0.2, 0.5) < 0.);
        assert!(oscillator(64, 0.8, 0.5) > 0.);
        assert_eq!(oscillator(16, 0.5, 0.), 1.);
        assert_eq!(oscillator(40, 0.5, 0.), 0.);
        let rates = adsr(&[0, 0, 0, 0, 0, 0x49, 0xaf]);
        assert_eq!(rates, [38., 750., 10. / 15., 24000.]);
        assert_eq!(envelope(rates, true, 19., 0.), (0, 0.5, 0.5));
        assert_eq!(envelope(rates, false, 12000., 0.8), (3, 0.5, 0.4));
    }
    #[test]
    fn history_expires_and_packet_loss_breaks_note_traces() {
        let mut a = Advanced::default();
        let start = Instant::now();
        let mut s = SidSnapshot {
            known: 0x13,
            changed: 1,
            ..Default::default()
        };
        s.registers[..5].copy_from_slice(&[69, 29, 0, 0, 33]);
        a.ingest(start, s);
        assert_eq!(a.history[0].1[0].unwrap().round(), 69.);
        assert_eq!(a.flash[0], Some(start));
        assert!(a.history[0].1[1].is_none());
        s.lost = 1;
        a.ingest(start + Duration::from_millis(10), s);
        assert_eq!(a.history[1].1, [None; 3]);
        a.ingest(start + Duration::from_secs(31), s);
        assert!(
            a.history
                .iter()
                .all(|(time, _)| *time > start + Duration::from_secs(1))
        );
        a.collect(None, &SidStatus::Off);
        assert!(a.history.is_empty());
    }
}
