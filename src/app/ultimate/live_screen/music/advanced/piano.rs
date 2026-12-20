//! Quantised gate history. Pitch Trace keeps the original fractional pitch samples.
use super::*;

#[derive(Clone, Copy)]
struct Note {
    key: i32,
    start: Instant,
    end: Instant,
}

#[derive(Default)]
struct Track {
    notes: VecDeque<Note>,
    trigger: Option<u32>,
}

impl Track {
    fn push(&mut self, at: Instant, pitch: Option<f32>, trigger: u32, gap: bool) {
        let key = pitch
            .map(|p| p.round() as i32)
            .filter(|k| (0..128).contains(k));
        if !gap
            && let Some(old) = self.trigger
            && let Some(last) = self.notes.back_mut()
        {
            last.end = at;
            // Hysteresis around semitone boundaries suppresses vibrato-induced chatter.
            if old == trigger && pitch.is_some_and(|p| (p - last.key as f32).abs() < 0.75) {
                self.expire(at);
                return;
            }
        }
        self.trigger = key.map(|_| trigger);
        if let Some(key) = key {
            self.notes.push_back(Note {
                key,
                start: at,
                end: at,
            });
        }
        self.expire(at);
    }
    fn expire(&mut self, at: Instant) {
        while self
            .notes
            .front()
            .is_some_and(|n| at.duration_since(n.end) > Duration::from_secs(30))
        {
            self.notes.pop_front();
        }
    }
}

pub(super) struct Roll {
    tracks: [Track; 3],
    enabled: [bool; 3],
    thickness: u8,
}

impl Default for Roll {
    fn default() -> Self {
        Self {
            tracks: Default::default(),
            enabled: [true; 3],
            thickness: 85,
        }
    }
}

fn black(k: i32) -> bool {
    matches!(k % 12, 1 | 3 | 6 | 8 | 10)
}

impl Roll {
    pub(super) fn clear(&mut self) {
        self.tracks = Default::default();
    }
    pub(super) fn sample(
        &mut self,
        at: Instant,
        pitches: [Option<f32>; 3],
        triggers: [u32; 3],
        gap: bool,
    ) {
        for (i, t) in self.tracks.iter_mut().enumerate() {
            t.push(at, pitches[i], triggers[i], gap);
        }
    }
    pub(super) fn controls(&mut self, ui: &mut Ui) {
        for (i, c) in COLOURS.into_iter().enumerate() {
            let label = format!("V{}", i + 1);
            let (rect, resp) = ui.allocate_exact_size(
                vec2(30., ui.spacing().interact_size.y.max(23.)),
                Sense::click(),
            );
            if resp.clicked() {
                self.enabled[i] = !self.enabled[i];
            }
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, self.enabled[i], &label)
            });
            ui.painter()
                .rect_filled(rect, 5, if self.enabled[i] { c } else { GRID });
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(11.),
                if self.enabled[i] { FLOOR } else { c },
            );
            resp.on_hover_text(tr!("Показать или скрыть голос", "Show or hide this voice"));
        }
        ui.label(
            egui::RichText::new(tr!("Толщина", "Thickness"))
                .font(semibold(11.))
                .color(DIM),
        );
        ui.spacing_mut().slider_width = 78.;
        ui.add(egui::Slider::new(&mut self.thickness, 40..=100).show_value(false))
            .on_hover_text(format!("{}%", self.thickness));
    }
    fn visible(&self, now: Instant, seconds: u32) -> impl Iterator<Item = (usize, &Note)> {
        self.tracks
            .iter()
            .enumerate()
            .filter(|(i, _)| self.enabled[*i])
            .flat_map(move |(i, t)| {
                t.notes
                    .iter()
                    .rev()
                    .take_while(move |n| {
                        now.duration_since(n.end) <= Duration::from_secs(seconds.into())
                    })
                    .map(move |n| (i, n))
            })
    }
    fn bounds(&self, now: Instant, seconds: u32) -> Option<(i32, i32)> {
        let (mut lo, mut hi) = (128, -1);
        for (_, n) in self.visible(now, seconds) {
            lo = lo.min(n.key);
            hi = hi.max(n.key);
        }
        if hi < 0 {
            return None;
        }
        // Six-semitone steps keep the keyboard steady through small melodic changes.
        let low = ((lo - 2).max(0) / 6 * 6).min(116);
        let high = (((hi + 2) / 6 * 6 + 5).max(low + 11)).min(127);
        Some((low, high))
    }
    pub(super) fn draw(&self, ui: &Ui, p: &egui::Painter, r: Rect, seconds: u32) {
        let now = Instant::now();
        let Some((low, high)) = self.bounds(now, seconds) else {
            let msg = if self.enabled.contains(&true) {
                tr!("Ожидание нот SID…", "Waiting for SID notes…")
            } else {
                tr!("Выберите голос", "Select a voice above")
            };
            p.text(r.center(), Align2::CENTER_CENTER, msg, semibold(12.), DIM);
            return;
        };
        let grid = Rect::from_min_max(r.min + vec2(46., 17.), r.max - vec2(2., 0.));
        let step = grid.height() / (high - low + 1) as f32;
        let y = |k: i32| grid.bottom() - (k - low) as f32 * step - step * 0.5;
        let px = grid.width() / seconds as f32;
        let x = |at: Instant| grid.right() - now.duration_since(at).as_secs_f32() * px;
        let mut last_label = f32::INFINITY;
        // Draw the white keys first so accidentals overlap the adjoining whites.
        for sharp in [false, true] {
            for k in low..=high {
                if black(k) != sharp {
                    continue;
                }
                let cy = y(k);
                let top = cy - step * 0.5;
                let row = Rect::from_min_size(pos2(grid.left(), top), vec2(grid.width(), step));
                p.rect_filled(
                    row,
                    0,
                    if sharp {
                        Color32::from_rgb(16, 22, 35)
                    } else {
                        Color32::from_rgb(27, 36, 53)
                    },
                );
                if k % 12 == 0 {
                    p.hline(
                        grid.x_range(),
                        row.bottom(),
                        Stroke::new(1., Color32::from_rgb(65, 80, 101)),
                    );
                }
                let mut key =
                    Rect::from_min_max(pos2(r.left(), top), pos2(grid.left() - 3., top + step));
                if sharp {
                    key.max.x -= 16.;
                } else {
                    if k < high && black(k + 1) {
                        key.min.y -= step * 0.5;
                    }
                    if k > low && black(k - 1) {
                        key.max.y += step * 0.5;
                    }
                    key.max.y -= (step * 0.09).min(1.);
                }
                let active = self.tracks.iter().enumerate().find(|(i, t)| {
                    self.enabled[*i]
                        && t.trigger.is_some()
                        && t.notes.back().is_some_and(|n| {
                            n.key == k && now.duration_since(n.end).as_millis() < 150
                        })
                });
                let fill = active.map_or(
                    if sharp {
                        FLOOR
                    } else {
                        Color32::from_rgb(201, 215, 232)
                    },
                    |(i, _)| COLOURS[i],
                );
                p.rect_filled(key, 1, fill);
                if k % 12 == 0 && last_label - cy >= 12. {
                    p.text(
                        pos2(key.right() - 1., cy),
                        Align2::RIGHT_CENTER,
                        dashboard::note(k),
                        mono(9.),
                        FLOOR,
                    );
                    last_label = cy;
                }
            }
        }
        let interval = (38. / px).ceil().max(1.) as u32;
        for t in 0..=seconds {
            let xx = grid.right() - t as f32 * px;
            if px >= 10. || t % interval == 0 {
                p.vline(
                    xx,
                    grid.y_range(),
                    Stroke::new(
                        1.,
                        if t % interval == 0 {
                            Color32::from_rgb(53, 67, 87)
                        } else {
                            GRID
                        },
                    ),
                );
            }
            if t % interval == 0 && xx > grid.left() + 14. {
                let label = if t == 0 {
                    tr!("Сейчас", "Now").to_owned()
                } else {
                    format!("−{t}s")
                };
                p.text(
                    pos2(xx, r.top() + 6.),
                    if t == 0 {
                        Align2::RIGHT_CENTER
                    } else {
                        Align2::CENTER_CENTER
                    },
                    label,
                    mono(10.),
                    DIM,
                );
            }
        }
        let painter = p.with_clip_rect(grid.intersect(p.clip_rect()));
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let mut tip = Vec::new();
        // Bucket occupied rectangles by time to place labels without obscuring nearby runs.
        let mut bins = vec![Vec::<Rect>::new(); (grid.width() / 32.) as usize + 1];
        let columns = |r: Rect| {
            let col = |x: f32| ((x - grid.left()).clamp(0., grid.width()) / 32.) as usize;
            col(r.left())..=col(r.right())
        };
        let mut labels = Vec::new();
        for (i, n) in self.visible(now, seconds) {
            let start = x(n.start).max(grid.left());
            let end = x(n.end);
            // Share a row only when multiple voices actually play the same key together.
            let mut count = 1;
            let mut slot = 0;
            for (j, track) in self.tracks.iter().enumerate() {
                if i == j || !self.enabled[j] {
                    continue;
                }
                let idx = track.notes.partition_point(|m| m.end <= n.start);
                if track
                    .notes
                    .range(idx..)
                    .take_while(|m| m.start < n.end)
                    .any(|m| m.key == n.key)
                {
                    count += 1;
                    if j < i {
                        slot += 1;
                    }
                }
            }
            let lane = step / count as f32;
            let h = (lane * self.thickness as f32 / 100.).max(1.);
            let cy = y(n.key) - step * 0.5 + lane * (slot as f32 + 0.5);
            let bar = Rect::from_min_size(
                pos2(start, cy - h / 2.),
                vec2((end - start - 0.65).max(1.6), h),
            );
            let hovered = pointer.is_some_and(|pt| bar.contains(pt));
            painter.rect_filled(
                bar,
                (h / 3.).clamp(1., 4.) as u8,
                if hovered { INK } else { COLOURS[i] },
            );
            for col in columns(bar) {
                bins[col].push(bar);
            }
            if h >= 10. && bar.width() > 28. {
                painter.text(
                    bar.center(),
                    Align2::CENTER_CENTER,
                    dashboard::note(n.key),
                    mono(10.),
                    FLOOR,
                );
            } else if bar.width() >= 12. {
                labels.push((bar, n.key));
            }
            if hovered {
                tip.push(format!(
                    "V{}   {}   {} ms",
                    i + 1,
                    dashboard::note(n.key),
                    n.end.duration_since(n.start).as_millis()
                ));
            }
        }
        for (bar, key) in labels {
            let label = dashboard::note(key);
            let width = label.len() as f32 * 6. + 5.;
            for y in [bar.top() - 7., bar.bottom() + 7.] {
                let pos = pos2(bar.center().x, y);
                let area = Rect::from_center_size(pos, vec2(width, 12.));
                if grid.contains_rect(area)
                    && !columns(area)
                        .any(|col| bins[col].iter().any(|other| area.intersects(*other)))
                {
                    for col in columns(area) {
                        bins[col].push(area);
                    }
                    painter.text(pos, Align2::CENTER_CENTER, &label, mono(10.), INK);
                    break;
                }
            }
        }
        p.vline(grid.right(), grid.y_range(), Stroke::new(1., LEFT));
        if !tip.is_empty() {
            ui.interact(grid, ui.scope_id().with("piano-hover"), Sense::hover())
                .on_hover_text(tip.join("  •  "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouping_preserves_attacks_pitch_changes_and_packet_gaps() {
        let t = Instant::now();
        let mut track = Track::default();
        let mut tick = |ms, pitch, trigger, gap| {
            track.push(t + Duration::from_millis(ms), pitch, trigger, gap)
        };
        tick(0, Some(60.), 1, false);
        tick(8, Some(60.6), 1, false);
        tick(16, Some(60.), 1, false);
        tick(24, Some(60.), 2, false);
        tick(32, Some(64.), 2, false);
        tick(40, Some(64.), 2, false);
        tick(70, Some(64.), 2, true);
        tick(86, None, 2, false);
        let events: Vec<_> = track
            .notes
            .iter()
            .map(|n| (n.key, (n.end - n.start).as_millis()))
            .collect();
        assert_eq!(events, [(60, 24), (60, 8), (64, 8), (64, 16)]);
        assert!(track.trigger.is_none());
        track.push(t + Duration::from_secs(31), None, 2, false);
        assert!(track.notes.is_empty());
    }
    #[test]
    fn scaling_tracks_the_visible_time_and_voices() {
        let mut roll = Roll::default();
        let t = Instant::now();
        roll.sample(t, [Some(24.), None, None], [1; 3], false);
        roll.sample(t + Duration::from_millis(50), [None; 3], [1; 3], false);
        let now = t + Duration::from_secs(7);
        roll.sample(now, [None, Some(60.), Some(88.)], [2; 3], false);
        let (lo, hi) = roll.bounds(now, 10).unwrap();
        assert!(lo <= 24 && hi >= 88);
        roll.enabled[2] = false;
        let (lo, hi) = roll.bounds(now, 5).unwrap();
        assert!(lo > 24 && lo <= 60 && hi >= 60 && hi < 88);
        roll.clear();
        assert!(roll.bounds(now, 30).is_none());
    }
}
