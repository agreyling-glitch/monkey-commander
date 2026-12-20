//! The native view uses only observed register writes, never inferred audio levels.
use super::*;

pub(super) fn pitch(hz: f32) -> Option<i32> {
    if hz <= 0. {
        return None;
    }
    let key = (69. + 12. * (hz / 440.).log2()).round() as i32;
    (0..128).contains(&key).then_some(key)
}

pub(super) fn note(key: i32) -> String {
    let names = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", names[key as usize % 12], key / 12 - 1)
}

fn keyboard(p: &egui::Painter, r: Rect, key: Option<i32>, colour: Color32) {
    let w = r.width() / 56.;
    for black in [false, true] {
        let mut white = 0;
        for k in 12..108 {
            let sharp = matches!(k % 12, 1 | 3 | 6 | 8 | 10);
            if sharp == black {
                let x = r.left() + white as f32 * w;
                let (x, width, h, base) = if sharp {
                    (x - w * 0.31, w * 0.62, r.height() * 0.62, FLOOR)
                } else {
                    (x, w - 1., r.height(), Color32::from_rgb(78, 94, 117))
                };
                let rect = Rect::from_min_size(pos2(x, r.top()), vec2(width, h));
                p.rect_filled(rect, 1, if Some(k) == key { colour } else { base });
            }
            if !sharp {
                white += 1;
            }
        }
    }
}

pub(super) fn paint(ui: &Ui, canvas: Rect, status: &SidStatus) {
    let p = ui
        .painter()
        .with_clip_rect(canvas.intersect(ui.clip_rect()));
    p.rect_filled(canvas, 0, FLOOR);
    let SidStatus::Active(s) = status else {
        let msg = if matches!(status, SidStatus::Stopping) {
            tr!("Отключение SID…", "Stopping Native SID…")
        } else {
            tr!("Подключение к SID…", "Connecting to SID…")
        };
        p.text(
            canvas.center(),
            Align2::CENTER_CENTER,
            msg,
            semibold(16.),
            INK,
        );
        return;
    };
    let r = canvas.shrink2(vec2(6., 2.));
    let y = r.top() + 12.;
    let standard = if s.ntsc { "NTSC" } else { "PAL" };
    p.text(
        pos2(r.left() + 4., y),
        Align2::LEFT_CENTER,
        format!("SID   /   {standard}"),
        semibold(14.),
        INK,
    );
    let stats = if s.writes == 0 {
        tr!("Нет записей SID", "Waiting for SID writes…").to_owned()
    } else {
        trf!(
            "{} записей   /   {} потерь",
            "{} writes   /   {} lost",
            s.writes,
            s.lost
        )
    };
    p.text(
        pos2(r.right() - 4., y),
        Align2::RIGHT_CENTER,
        stats,
        mono(11.),
        if s.lost > 0 { GOLD } else { DIM },
    );
    let stride = (r.height() - 22.) / 3.;
    if stride < 21. || r.width() < 190. {
        return;
    }
    for (index, colour) in [LEFT, RIGHT, GOLD].into_iter().enumerate() {
        let card = Rect::from_min_size(
            pos2(r.left(), r.top() + 24. + index as f32 * stride),
            vec2(r.width(), stride - 4.),
        );
        p.rect_filled(card, 7, BG);
        let bytes = &s.registers[index * 7..][..7];
        let v = voices::voice(bytes, s.ntsc);
        let known = s.known >> (index * 7);
        let has = |mask: u32| known & mask == mask;
        let key = if has(3) { pitch(v.hz) } else { None };
        let gate = has(16) && v.gate;
        let x = card.left() + 12.;
        let y = card.center().y;
        p.text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            format!("V{}", index + 1),
            semibold(13.),
            colour,
        );
        p.circle_filled(pos2(x + 32., y), 4., if gate { colour } else { GRID });
        p.text(
            pos2(x + 46., y),
            Align2::LEFT_CENTER,
            key.map(note).unwrap_or_else(|| "—".into()),
            semibold(15.),
            INK,
        );
        if card.width() > 265. {
            let freq = if has(3) {
                format!("{:.1} Hz", v.hz)
            } else {
                "— Hz".into()
            };
            p.text(
                pos2(x + 172., y),
                Align2::RIGHT_CENTER,
                freq,
                mono(12.),
                DIM,
            );
        }
        let wave = if has(16) { &v.waveform[..] } else { "—" };
        let right = card.right() - 12.;
        let wide = card.width() >= 790.;
        let wave_x = if card.width() >= 265. {
            x + 192.
        } else {
            x + 96.
        };
        p.text(
            pos2(wave_x, y),
            Align2::LEFT_CENTER,
            if card.width() < 520. && wave.len() > 7 { "MIX" } else { wave },
            mono(11.),
            colour,
        );
        // Keep the keyboards aligned even when a voice changes waveform.
        let keys_left = wave_x + if card.width() >= 520. { 146. } else { 62. };
        let keys_right = if wide { right - 222. } else { right };
        if keys_right - keys_left >= 155. {
            let h = (card.height() - 8.).clamp(10., 36.);
            keyboard(
                &p,
                Rect::from_min_max(pos2(keys_left, y - h / 2.), pos2(keys_right, y + h / 2.)),
                key,
                if gate {
                    colour
                } else {
                    colour.gamma_multiply(0.65)
                },
            );
        }
        if wide {
            let pw = if has(12) {
                format!("PW {:2.0}%", v.width as f32 * 100. / 4096.)
            } else {
                "PW  —".into()
            };
            p.text(
                pos2(right - 153., y),
                Align2::RIGHT_CENTER,
                pw,
                mono(11.),
                DIM,
            );
            let pair = |i: usize| {
                if has(1 << i) {
                    format!("{:X} {:X}", bytes[i] >> 4, bytes[i] & 15)
                } else {
                    "— —".into()
                }
            };
            p.text(
                pos2(right, y),
                Align2::RIGHT_CENTER,
                format!("ADSR  {} {}", pair(5), pair(6)),
                mono(11.),
                INK,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_follow_oscillator_frequency() {
        assert_eq!(pitch(0.), None);
        assert_eq!(pitch(440.).map(note).as_deref(), Some("A4"));
        assert_eq!(pitch(277.18).map(note).as_deref(), Some("C#4"));
    }
}
