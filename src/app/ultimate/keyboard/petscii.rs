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
    let mut selected = None;
    menubar::group_heading(ui, "PETSCII");
    ui.spacing_mut().button_padding = vec2(4.0, 2.0);
    egui::Grid::new("petscii-characters")
        .spacing(vec2(3.0, 3.0))
        .show(ui, |ui| {
            let mut count = 0;
            for (modifier, entries) in GROUPS {
                for &(byte, key) in entries {
                    let glyph = petscii_char(byte)
                        .expect("printable PETSCII key")
                        .to_string();
                    let button = egui::Button::new(
                        egui::RichText::new(glyph).font(disk_mono(18.0)),
                    );
                    let prefix = match modifier {
                        Some(SHIFT) => "Shift + ",
                        Some(_) => "C= + ",
                        None => "",
                    };
                    let key_name = key.replace('_', " ").to_uppercase();
                    if ui
                        .add_sized([26.0, 26.0], button)
                        .on_hover_text(format!(
                            "{prefix}{key_name}  ·  ${byte:02X}"
                        ))
                        .clicked()
                    {
                        selected = Some(chord(modifier, key));
                    }
                    count += 1;
                    if count % 8 == 0 {
                        ui.end_row();
                    }
                }
            }
            ui.end_row();
        });
    if menubar::context_item(ui, Glyph::Code, tr!(
            "Сменить набор символов (Shift + C=)",
            "Switch character set (Shift + C=)"
        ), "", true, false)
        .clicked()
    {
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
