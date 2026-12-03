//! These faces and their pointer targets share the photographed C64 key coordinates.
use super::*;

// Main legend and secondary legend printed on the front of a stepped keycap.
fn legends(key: &str) -> (&str, &str) {
    match key {
        "arrow_left" => ("←", ""),
        "arrow_up" => ("↑", ""),
        "pound" => ("£", ""),
        "1" => ("1", "!"),
        "2" => ("2", "\""),
        "3" => ("3", "#"),
        "4" => ("4", "$"),
        "5" => ("5", "%"),
        "6" => ("6", "&"),
        "7" => ("7", "'"),
        "8" => ("8", "("),
        "9" => ("9", ")"),
        "plus" => ("+", ""),
        "minus" => ("−", ""),
        "at" => ("@", ""),
        "star" => ("*", ""),
        "colon" => (":", "["),
        "semicolon" => (";", "]"),
        "equals" => ("=", ""),
        "period" => (".", ">"),
        "comma" => (",", "<"),
        "slash" => ("/", "?"),
        "clr_home" => ("HOME", "CLR"),
        "inst_del" => ("DEL", "INST"),
        "run_stop" => ("RUN", "STOP"),
        "shift_lock" => ("SHIFT", "LOCK"),
        "left_shift" | "right_shift" => ("SHIFT", ""),
        "commodore" => ("C=", ""),
        "cursor_up_down" => ("↓", "↑"),
        "cursor_left_right" => ("→", "←"),
        "f1" => ("F1", "F2"),
        "f3" => ("F3", "F4"),
        "f5" => ("F5", "F6"),
        "f7" => ("F7", "F8"),
        "space" => ("", ""),
        other => (other, ""),
    }
}

pub(super) fn paint(p: &egui::Painter, cap: Rect, key: &str, scale: f32) {
    let function = matches!(key, "f1" | "f3" | "f5" | "f7");
    let accent = if function {
        Color32::from_rgb(253, 135, 214)
    } else {
        Color32::from_rgb(93, 222, 228)
    };
    let base = cap.shrink(1.4 * scale);
    let face = Rect::from_min_max(
        base.min + vec2(2., 2.) * scale,
        base.max - vec2(3., 7.) * scale,
    );
    p.rect_filled(base, 4. * scale, Color32::from_rgb(7, 13, 19));
    p.rect_filled(
        face.translate(vec2(0., 3. * scale)),
        3. * scale,
        Color32::from_rgb(13, 52, 60),
    );
    let face_color = if key == "menu" {
        Color32::from_rgb(109, 50, 169)
    } else if function {
        Color32::from_rgb(59, 43, 62)
    } else {
        Color32::from_rgb(37, 57, 66)
    };
    p.rect_filled(face, 3. * scale, face_color);
    p.hline(
        face.left() + 3. * scale..=face.right() - 3. * scale,
        face.top() + scale,
        Stroke::new(scale, Color32::from_rgb(110, 140, 145)),
    );
    if key == "space" {
        let center = face.center();
        let half = face.width() * 0.1;
        p.hline(
            center.x - half..=center.x + half,
            center.y,
            Stroke::new(1.8 * scale, accent),
        );
        return;
    }
    let (main, secondary) = legends(key);
    let height = if secondary.is_empty() { 24. } else { 21. };
    // Keep long printed legends like RESTORE within their physical keys.
    let font_size =
        (height * scale).min((face.width() - 4. * scale) / (main.chars().count() as f32 * 0.64));
    let main_y = if secondary.is_empty() {
        face.center().y
    } else {
        face.top() + face.height() * 0.35
    };
    p.text(
        pos2(face.center().x, main_y),
        Align2::CENTER_CENTER,
        main.to_ascii_uppercase(),
        mono(font_size),
        Color32::from_rgb(226, 244, 243),
    );
    if !secondary.is_empty() {
        p.text(
            pos2(face.center().x, face.top() + face.height() * 0.76),
            Align2::CENTER_CENTER,
            secondary,
            mono(12. * scale),
            accent,
        );
    }
}
