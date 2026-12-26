//! Printable graphics from the C64 KERNAL keyboard decode tables (901227-03,
//! $EB81, $EBC2 and $EC03), ordered by PETSCII code within each modifier.
use super::*;
use monkey_commander_domain::petscii::petscii_char;

const PLAIN: &[(u8, &str)] = &[(0x5c, "pound"), (0x5e, "arrow_up"), (0x5f, "arrow_left")];

const SHIFTED: &[(u8, &str)] = &[
    (0xa9, "pound"),
    (0xba, "at"),
    (0xc0, "star"),
    (0xc1, "a"),
    (0xc2, "b"),
    (0xc3, "c"),
    (0xc4, "d"),
    (0xc5, "e"),
    (0xc6, "f"),
    (0xc7, "g"),
    (0xc8, "h"),
    (0xc9, "i"),
    (0xca, "j"),
    (0xcb, "k"),
    (0xcc, "l"),
    (0xcd, "m"),
    (0xce, "n"),
    (0xcf, "o"),
    (0xd0, "p"),
    (0xd1, "q"),
    (0xd2, "r"),
    (0xd3, "s"),
    (0xd4, "t"),
    (0xd5, "u"),
    (0xd6, "v"),
    (0xd7, "w"),
    (0xd8, "x"),
    (0xd9, "y"),
    (0xda, "z"),
    (0xdb, "plus"),
    (0xdd, "minus"),
    (0xde, "arrow_up"),
];

const COMMODORE: &[(u8, &str)] = &[
    (0xa1, "k"),
    (0xa2, "i"),
    (0xa3, "t"),
    (0xa4, "at"),
    (0xa5, "g"),
    (0xa6, "plus"),
    (0xa7, "m"),
    (0xa8, "pound"),
    (0xaa, "n"),
    (0xab, "q"),
    (0xac, "d"),
    (0xad, "z"),
    (0xae, "s"),
    (0xaf, "p"),
    (0xb0, "a"),
    (0xb1, "e"),
    (0xb2, "r"),
    (0xb3, "w"),
    (0xb4, "h"),
    (0xb5, "j"),
    (0xb6, "l"),
    (0xb7, "y"),
    (0xb8, "u"),
    (0xb9, "o"),
    (0xbb, "f"),
    (0xbc, "c"),
    (0xbd, "x"),
    (0xbe, "v"),
    (0xbf, "b"),
    (0xdc, "minus"),
    (0xdf, "star"),
];

const GROUPS: [(Option<&str>, &[(u8, &str)]); 3] = [
    (None, PLAIN),
    (Some(SHIFT), SHIFTED),
    (Some("commodore"), COMMODORE),
];

fn chord(modifier: Option<&'static str>, key: &'static str) -> Chord {
    modifier.into_iter().chain([key]).collect()
}

pub(super) fn for_character(character: char) -> Option<Chord> {
    for (modifier, entries) in GROUPS {
        if let Some(&(_, key)) = entries
            .iter()
            .find(|&&(b, _)| petscii_char(b) == Some(character))
        {
            return Some(chord(modifier, key));
        }
    }
    None
}

pub(super) fn legend(key: &str, shifted: bool, commodore: bool) -> Option<char> {
    let entries = match (shifted, commodore) {
        (true, false) => SHIFTED,
        (false, true) if key == "arrow_up" => return Some('π'), // Both modifiers produce $DE here.
        (false, true) => COMMODORE,
        _ => return None,
    };
    entries
        .iter()
        .find(|&&(_, k)| k == key)
        .and_then(|&(b, _)| petscii_char(b))
}

pub(super) fn picker(ui: &mut Ui) -> Option<Chord> {
    // All 66 printable symbols fit in six rows. Keep the keycaps square
    // and the modifier order stable as the viewport narrows.
    const COLUMNS: usize = 11;
    let width = ui.available_width();
    let gap = if width < 340. { 3. } else { 4. };
    let size = (width - gap * (COLUMNS - 1) as f32) / COLUMNS as f32;
    let count = PLAIN.len() + SHIFTED.len() + COMMODORE.len();
    let rows = count.div_ceil(COLUMNS);
    let (header, _) = ui.allocate_exact_size(vec2(width, 18.), Sense::hover());
    let (grid, _) = ui.allocate_exact_size(
        vec2(width, rows as f32 * (size + gap) - gap),
        Sense::hover(),
    );
    let mut selected = None;
    let mut hint = None;
    let mut index = 0;
    for (modifier, entries) in GROUPS {
        for &(byte, key) in entries {
            let offset = vec2((index % COLUMNS) as f32, (index / COLUMNS) as f32) * (size + gap);
            index += 1;
            let rect = Rect::from_min_size(grid.min + offset, vec2(size, size));
            let glyph = petscii_char(byte)
                .expect("printable PETSCII key")
                .to_string();
            let response = ui
                .interact(
                    rect,
                    ui.make_persistent_id(("petscii", byte)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let prefix = match modifier {
                Some(SHIFT) => "Shift + ",
                Some(_) => "C= + ",
                None => "",
            };
            let key_name = key.replace('_', " ").to_uppercase();
            let description = format!("{prefix}{key_name}  ·  ${byte:02X}");
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &description)
            });
            let hot = response.hovered() || response.has_focus();
            let pressed = response.is_pointer_button_down_on();
            let fill = if pressed {
                BLUE()
            } else if hot {
                BLUE_SOFT()
            } else {
                INPUT_BG()
            };
            let ink = if pressed {
                theme::on_accent(BLUE())
            } else if hot {
                BLUE()
            } else {
                TEXT()
            };
            ui.painter().rect(
                rect,
                5.,
                fill,
                Stroke::new(1., if hot { BLUE() } else { FIELD_BORDER() }),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                glyph,
                disk_mono(size.min(21.)),
                ink,
            );
            if hot {
                hint = Some(description);
            }
            if response.clicked() {
                selected = Some(chord(modifier, key));
            }
        }
    }
    ui.painter().text(
        header.left_center(),
        Align2::LEFT_CENTER,
        "PETSCII",
        semibold(11.5),
        TEXT_SOFT(),
    );
    ui.painter().text(
        header.right_center(),
        Align2::RIGHT_CENTER,
        hint.as_deref()
            .unwrap_or(tr!("Выберите символ", "Click a symbol to send")),
        semibold(12.),
        if hint.is_some() { BLUE() } else { TEXT_SOFT() },
    );
    let switch = tr!(
        "Сменить набор символов (Shift + C=)",
        "Switch character set (Shift + C=)"
    );
    let button = egui::Button::new(RichText::new(switch).font(semibold(12.5)).color(TEXT()))
        .fill(INPUT_BG())
        .stroke(Stroke::new(1., FIELD_BORDER()))
        .corner_radius(7.);
    if ui.add_sized([width, 32.], button).clicked() {
        selected = Some(vec![SHIFT, "commodore"]);
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_and_printable_input_cover_the_uppercase_graphics_set() {
        let mut seen = std::collections::BTreeSet::new();
        for (modifier, keys) in GROUPS {
            for &(byte, key) in keys {
                let ch = petscii_char(byte).unwrap();
                assert!(seen.insert(ch));
                assert_eq!(char_chord(ch, false), Some(chord(modifier, key)));
                if modifier.is_some() {
                    assert_eq!(
                        legend(key, modifier == Some(SHIFT), modifier == Some("commodore")),
                        Some(ch)
                    );
                }
            }
        }
        for byte in (0xa1..=0xdf).chain([0x5c, 0x5e, 0x5f]) {
            assert!(seen.contains(&petscii_char(byte).unwrap()));
        }
    }
}
