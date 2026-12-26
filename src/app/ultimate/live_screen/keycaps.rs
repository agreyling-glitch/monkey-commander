use super::*;
mod cyberpunk;
pub(super) const LAYOUT_HEIGHT: f32 = 321.0;

// Key boundaries in the original 1105 × 321 keyboard photograph.
// Each entry ends at the given x coordinate; rows are staggered like the keycaps.
struct Row {
    x: u16,
    top: u16,
    bottom: u16,
    keys: &'static [(&'static str, u16)],
}

const ROWS: &[Row] = &[
    Row {
        x: 53,
        top: 21,
        bottom: 74,
        keys: &[
            ("arrow_left", 105),
            ("1", 157),
            ("2", 210),
            ("3", 262),
            ("4", 314),
            ("5", 365),
            ("6", 416),
            ("7", 468),
            ("8", 521),
            ("9", 573),
            ("0", 626),
            ("plus", 678),
            ("minus", 728),
            ("pound", 777),
            ("clr_home", 829),
            ("inst_del", 880),
        ],
    },
    Row {
        x: 49,
        top: 75,
        bottom: 126,
        keys: &[
            ("ctrl", 133),
            ("q", 181),
            ("w", 231),
            ("e", 284),
            ("r", 336),
            ("t", 388),
            ("y", 440),
            ("u", 492),
            ("i", 545),
            ("o", 598),
            ("p", 649),
            ("at", 702),
            ("star", 751),
            ("arrow_up", 807),
            ("restore", 880),
        ],
    },
    Row {
        x: 36,
        top: 127,
        bottom: 180,
        keys: &[
            ("run_stop", 86),
            ("shift_lock", 136),
            ("a", 187),
            ("s", 240),
            ("d", 294),
            ("f", 348),
            ("g", 400),
            ("h", 453),
            ("j", 505),
            ("k", 558),
            ("l", 610),
            ("colon", 661),
            ("semicolon", 712),
            ("equals", 764),
            ("return", 873),
        ],
    },
    Row {
        x: 30,
        top: 181,
        bottom: 233,
        keys: &[
            ("commodore", 79),
            ("left_shift", 164),
            ("z", 214),
            ("x", 266),
            ("c", 319),
            ("v", 372),
            ("b", 426),
            ("n", 478),
            ("m", 530),
            ("comma", 582),
            ("period", 635),
            ("slash", 686),
            ("right_shift", 766),
        ],
    },
    Row {
        x: 781,
        top: 181,
        bottom: 233,
        keys: &[("cursor_up", 841)],
    },
    Row {
        x: 174,
        top: 235,
        bottom: 289,
        keys: &[("space", 651)],
    },
    Row {
        x: 721,
        top: 235,
        bottom: 289,
        keys: &[("cursor_left", 781), ("cursor_down", 841), ("cursor_right", 901)],
    },
    Row {
        x: 914,
        top: 23,
        bottom: 75,
        keys: &[("f1", 976), ("f2", 1038)],
    },
    Row {
        x: 914,
        top: 77,
        bottom: 129,
        keys: &[("f3", 976), ("f4", 1038)],
    },
    Row {
        x: 914,
        top: 131,
        bottom: 183,
        keys: &[("f5", 976), ("f6", 1038)],
    },
    Row {
        x: 914,
        top: 185,
        bottom: 237,
        keys: &[("f7", 976), ("f8", 1038)],
    },
    Row {
        x: 914,
        top: 239,
        bottom: 291,
        keys: &[("menu", 1038)],
    },
];

pub(super) fn show(ui: &Ui, rect: Rect, capture: Option<&KeyboardCapture>, menu_enabled: bool, vintage: Option<bool>) -> Option<&'static str> {
    let scale = rect.width() / 1105.0;
    let mut clicked = None;
    for row in ROWS {
        let mut left = row.x;
        for &(key, right) in row.keys {
            let cap = Rect::from_min_max(
                rect.min + vec2(left as f32, row.top as f32) * scale,
                rect.min + vec2(right as f32, row.bottom as f32) * scale,
            );
            left = right;
            if let Some(light) = vintage {
                vintage_key(ui.painter(), cap, key, scale, light);
            } else {
                cyberpunk::paint(ui.painter(), cap, key, scale);
            }
            let enabled = if key == "menu" { menu_enabled } else { capture.is_some() };
            if !enabled {
                continue;
            }
            let response = ui
                .interact(
                    cap,
                    ui.scope_id().with(("c64-photo-key", key)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let response = match key {
                "commodore" => response.on_hover_text(tr!("Нажмите или удерживайте C=. Правая кнопка — для следующей клавиши.", "Press or hold C=. Right-click to use it with the next key.")),
                "shift_lock" => response.on_hover_text(tr!("Удерживать левый Shift на C64 до повторного нажатия или потери фокуса", "Hold C64 Left Shift until clicked again or Live View loses focus")),
                "left_shift" => response.on_hover_text(tr!("Левый символ PETSCII", "Left PETSCII graphic")),
                "right_shift" => response.on_hover_text(tr!("Правый символ PETSCII", "Right PETSCII graphic")),
                _ => response,
            };
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, key));
            let held = key == "commodore" && capture.is_some_and(|c| c.commodore_down());
            if key == "commodore" {
                if response.secondary_clicked() { clicked = Some("commodore_modifier"); }
                if response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                    clicked = Some("commodore_down");
                }
            }
            let selected = held || capture.is_some_and(|c| c.mouse_selected(key));
            if response.hovered() || selected || response.has_focus() {
                let tint = if selected {
                    Color32::from_rgba_unmultiplied(100, 190, 255, 110)
                } else {
                    Color32::from_white_alpha(48)
                };
                ui.painter().rect_filled(cap.shrink(scale), 3.0, tint);
            }
            if let Some(glyph) = capture.and_then(|c| c.graphic_legend(key)) {
                let badge = Rect::from_center_size(cap.center(), vec2(cap.height() * 0.62, cap.height() * 0.72));
                ui.painter().rect_filled(badge, 2.0, Color32::from_rgb(25, 44, 80));
                ui.painter().text(badge.center(), Align2::CENTER_CENTER, glyph, disk_mono(cap.height() * 0.54), Color32::WHITE);
            }
            if response.clicked() && !held {
                clicked = Some(key);
            }
        }
    }
    clicked
}

fn vintage_key(p: &egui::Painter, rect: Rect, key: &str, s: f32, light: bool) {
    let function = key.len() == 2 && key.starts_with('f');
    let colour = if key == "menu" {
        Color32::from_rgb(132, 65, 39)
    } else if function {
        if light { Color32::from_rgb(124, 115, 99) } else { Color32::from_rgb(183, 123, 79) }
    } else if light {
        Color32::from_rgb(220, 213, 190)
    } else {
        Color32::from_rgb(78, 67, 58)
    };
    let ink = if light && !function && key != "menu" {
        Color32::from_rgb(51, 43, 35)
    } else { Color32::from_rgb(255, 247, 227) };
    let base = rect.shrink(s);
    let face = Rect::from_min_max(base.min + vec2(4., 2.)*s, base.max - vec2(4., 9.)*s);
    p.rect_filled(base, 5.*s, colour.gamma_multiply(0.58));
    p.rect_filled(face.expand(s), 5.*s, colour.gamma_multiply(1.18));
    p.rect_filled(face.translate(vec2(0., s)), 4.*s, colour);
    let (main, sub) = cyberpunk::legends(key);
    if main.is_empty() { return; }
    let font = (if sub.is_empty() { 23. } else { 18. } * s)
        .min((face.width() - 2.*s) / (main.chars().count() as f32 * 0.64));
    let y = if sub.is_empty() { face.center().y } else { face.top() + 13.*s };
    p.text(pos2(face.center().x, y), Align2::CENTER_CENTER, main.to_ascii_uppercase(), mono(font), ink);
    if !sub.is_empty() {
        p.text(face.center_bottom() - vec2(0., 7.*s), Align2::CENTER_CENTER, sub, mono(12.*s), ink);
    }
}

// Paint the virtual lock in Live View only, outside the video texture.
pub(super) fn shift_indicator(ui: &Ui, picture: Rect) {
    let unit = picture.width().min(picture.height()) / 32.;
    let center = picture.right_bottom() - vec2(2.5, 4.) * unit;
    let painter = ui.painter().with_clip_rect(picture);
    for (offset, colour) in [(vec2(0., 0.1), Color32::BLACK), (egui::Vec2::ZERO, Color32::WHITE)] {
        let point = |x, y| center + (vec2(x, y) + offset) * unit;
        painter.add(egui::Shape::convex_polygon(
            vec![point(0., -0.5), point(0.5, 0.), point(-0.5, 0.)],
            colour, egui::Stroke::NONE,
        ));
        for (w, top, bottom) in [(0.2, -0.05, 0.25), (0.5, 0.36, 0.5)] {
            painter.rect_filled(Rect::from_min_max(point(-w, top), point(w, bottom)), 0., colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_keyboard_styles_have_one_menu_key_spanning_both_function_columns() {
        let menu = ROWS.iter().find(|row| row.keys[0].0 == "menu").unwrap();
        let pair = ROWS.iter().find(|row| row.keys[0].0 == "f7").unwrap();
        assert_eq!((menu.x, menu.keys[0].1), (pair.x, pair.keys[1].1));
        assert_eq!(menu.top, pair.bottom + 2);
        for vintage in [None, Some(false), Some(true)] {
            check_keyboard(vintage);
        }
    }

    fn check_keyboard(vintage: Option<bool>) {
        let ctx = egui::Context::default();
        let capture = KeyboardCapture::default();
        let layout = Rect::from_min_size(pos2(10., 20.), vec2(1105., LAYOUT_HEIGHT) * 0.65);
        let render = |capture: Option<&KeyboardCapture>, events| {
            let mut clicked = None;
            let mut frame = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                clicked = show(ui, layout, capture, true, vintage);
            });
            frame.textures_delta.clear();
            let labels: Vec<_> = frame.shapes.into_iter().filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            }).collect();
            (clicked, labels)
        };
        let labels = render(None, vec![]).1;
        for legend in ["Q", "RESTORE", "SHIFT", "C=", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "MENU"] {
            assert!(labels.iter().any(|s| s == legend));
        }
        assert!(!labels.iter().any(|s| s == "FREEZE"));
        assert_eq!(labels.iter().filter(|s| s.as_str()=="MENU").count(),1);
        render(Some(&capture), vec![]);
        for (key, position) in [
            ("q", vec2(157., 100.)), ("restore", vec2(844., 100.)),
            ("commodore", vec2(55., 205.)), ("menu", vec2(936., 265.)), ("menu", vec2(1007., 265.)),
            ("space", vec2(635., 262.)), ("cursor_left", vec2(751., 262.)),
            ("cursor_up", vec2(811., 207.)), ("cursor_down", vec2(811., 262.)),
            ("cursor_right", vec2(871., 262.)),
            ("right_shift", vec2(751., 207.)),
            ("f1", vec2(936., 48.)), ("f3", vec2(936., 103.)),
            ("f5", vec2(936., 156.)), ("f7", vec2(936., 207.)),
            ("f2", vec2(1007., 48.)), ("f4", vec2(1007., 103.)),
            ("f6", vec2(1007., 156.)), ("f8", vec2(1007., 207.)),
        ] {
            let pos = layout.min + position * 0.65;
            for pressed in [true, false] {
                let events = vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                }];
                let expected = if pressed && key == "commodore" { Some("commodore_down") } else { (!pressed).then_some(key) };
                assert_eq!(render(Some(&capture), events).0, expected);
            }
        }
    }
}
