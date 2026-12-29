//! Offsets include the two-byte PRG load address.
use super::*;
use monkey_commander_domain::petscii::petscii_char;
use std::ops::Range;

const TOKENS: [&str; 76] = [
    "END", "FOR", "NEXT", "DATA", "INPUT#", "INPUT", "DIM", "READ", "LET", "GOTO", "RUN", "IF",
    "RESTORE", "GOSUB", "RETURN", "REM", "STOP", "ON", "WAIT", "LOAD", "SAVE", "VERIFY", "DEF",
    "POKE", "PRINT#", "PRINT", "CONT", "LIST", "CLR", "CMD", "SYS", "OPEN", "CLOSE", "GET", "NEW",
    "TAB(", "TO", "FN", "SPC(", "THEN", "NOT", "STEP", "+", "-", "*", "/", "↑", "AND", "OR", ">",
    "=", "<", "SGN", "INT", "ABS", "USR", "FRE", "POS", "SQR", "RND", "LOG", "EXP", "COS", "SIN",
    "TAN", "ATN", "PEEK", "LEN", "STR$", "VAL", "ASC", "CHR$", "LEFT$", "RIGHT$", "MID$", "GO",
];

fn decode(bytes: &[u8]) -> Option<String> {
    let mut text = String::new();
    let (mut quoted, mut rem, mut data) = (false, false, false);
    for &b in bytes {
        if !rem && !quoted {
            if b == b':' {
                data = false;
            }
            if !data && (0x80..=0xfe).contains(&b) {
                text.push_str(TOKENS.get(usize::from(b - 128))?);
                rem = b == 0x8f;
                data = b == 0x83;
                continue;
            }
        }
        if b == b'"' {
            quoted = !quoted;
        }
        if let Some(c) = petscii_char(b) {
            text.push(c);
        } else {
            write!(text, "[{b:02X}]").ok()?;
        }
    }
    Some(text)
}
struct Line {
    number: u16,
    text: String,
    span: Range<usize>,
}
#[derive(Default)]
pub(super) struct Listing {
    lines: Vec<Line>,
    selected: usize,
}

impl Listing {
    pub(super) fn parse(bytes: &[u8]) -> Option<Self> {
        if !bytes.starts_with(&[1, 8]) || bytes.len() > 65536 - 0x801 + 2 {
            return None;
        }
        let word = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
        let mut out = Self::default();
        let mut start = 2;
        loop {
            let next = usize::from(word(start)?);
            if next == 0 {
                return (!out.lines.is_empty()).then_some(out);
            }
            let number = word(start + 2)?;
            if number > 63999 || out.lines.last().is_some_and(|l| l.number >= number) {
                return None;
            }
            let end = next.checked_sub(0x801)? + 2;
            let (&zero, body) = bytes.get(start + 4..end)?.split_last()?;
            if zero != 0 || body.is_empty() || body.len() > 250 || body.contains(&0) {
                return None;
            }
            out.lines.push(Line {
                number,
                text: decode(body)?,
                span: start..end,
            });
            start = end;
        }
    }
    pub(super) fn len(&self) -> usize {
        self.lines.len()
    }
    pub(super) fn disk_view(
        &mut self,
        ui: &mut Ui,
        height: f32,
        size: usize,
    ) -> Option<Range<usize>> {
        let dark = theme::is_dark();
        let bg = if dark {
            Color32::from_rgb(31, 27, 39)
        } else {
            INPUT_BG()
        };
        let accent = if dark {
            Color32::from_rgb(157, 189, 255)
        } else {
            BLUE()
        };
        let string = if dark {
            Color32::from_rgb(255, 201, 142)
        } else {
            theme::on_accent(INPUT_BG())
        };
        egui::Frame::new()
            .fill(bg)
            .inner_margin(10)
            .corner_radius(rad(7.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 3.;
                egui::ScrollArea::both()
                    .id_salt("disk-basic-list")
                    .max_height((height - 105.).clamp(99., 196.))
                    .auto_shrink([false, true])
                    .show_rows(ui, 31., self.lines.len(), |ui, range| {
                        for i in range {
                            let line = &self.lines[i];
                            let mut job = egui::text::LayoutJob::default();
                            let style = |c| egui::TextFormat::simple(disk_mono(14.), c);
                            job.append(&format!("{:>5}  ", line.number), 0., style(accent));
                            let mut quoted = false;
                            for part in line.text.split_inclusive('"') {
                                let text = if quoted { string } else { TEXT() };
                                if !quoted && let Some(body) = part.strip_suffix('"') {
                                    job.append(body, 0., style(text));
                                    job.append("\"", 0., style(string));
                                } else {
                                    job.append(part, 0., style(text));
                                }
                                if part.ends_with('"') {
                                    quoted = !quoted;
                                }
                            }
                            let galley = ui.painter().layout_job(job);
                            let (r, res) = ui.allocate_exact_size(
                                vec2(width.max(galley.size().x + 22.), 31.),
                                Sense::click(),
                            );
                            res.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    self.selected == i,
                                    format!("{} {}", line.number, line.text),
                                )
                            });
                            if res.clicked() {
                                self.selected = i;
                            }
                            if self.selected == i || res.hovered() || res.has_focus() {
                                ui.painter().rect_filled(
                                    r,
                                    4.,
                                    if dark {
                                        Color32::from_rgb(62, 53, 73)
                                    } else {
                                        BLUE_SOFT()
                                    },
                                );
                            }
                            if self.selected == i {
                                ui.painter().rect_filled(
                                    Rect::from_min_size(r.min, vec2(3., r.height())),
                                    2.,
                                    BLUE(),
                                );
                            }
                            ui.painter().galley(
                                pos2(r.left() + 8., r.center().y - galley.size().y / 2.),
                                galley,
                                TEXT(),
                            );
                        }
                    });
            });
        let line = &self.lines[self.selected];
        ui.horizontal_wrapped(|ui| {
            ui.small(format!(
                "Load $0801 · {} · {size} bytes",
                crate::app::backup::layout::count(self.len(), "line")
            ));
            ui.small(format!(
                "C64 ${:04X} · Offset ${:04X}",
                line.span.start + 0x801 - 2,
                line.span.start
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.link(format!("Line {} in hex", line.number))
                    .clicked()
                    .then(|| line.span.clone())
            })
            .inner
        })
        .inner
    }

    pub(super) fn show(&mut self, ui: &mut Ui, height: f32) -> Option<Range<usize>> {
        egui::Frame::NONE
            .fill(INPUT_BG())
            .corner_radius(6.)
            .inner_margin(8.)
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt("basic-list")
                    .max_height((height - 88.).max(90.))
                    .auto_shrink([false, false])
                    .show_rows(ui, 23., self.lines.len(), |ui, range| {
                        for i in range {
                            let l = &self.lines[i];
                            let text = RichText::new(format!("{:>5}  {}", l.number, l.text))
                                .font(disk_mono(14.));
                            if ui.selectable_label(i == self.selected, text).clicked() {
                                self.selected = i;
                            }
                        }
                    });
            });
        let l = &self.lines[self.selected];
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!(
                "C64 ${:04X} · File offset ${:04X}",
                l.span.start + 0x801 - 2,
                l.span.start
            ));
            ui.button(format!("Line {} in hex", l.number))
                .clicked()
                .then(|| l.span.clone())
        })
        .inner
    }
}

pub(super) fn petscii(ui: &mut Ui, bytes: &[u8], height: f32, char_set: &mut CharacterSet) {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(char_set, CharacterSet::UpperGraphics, "Uppercase/graphics");
        ui.selectable_value(char_set, CharacterSet::LowerUpper, "Lowercase/uppercase");
    });
    egui::ScrollArea::both()
        .id_salt("petscii")
        .max_height((height - 80.).max(90.))
        .show_rows(ui, 18., bytes.len().div_ceil(32), |ui, rows| {
            for i in rows {
                let text = bytes[i * 32..]
                    .iter()
                    .take(32)
                    .map(|&b| char_set.decode(b).unwrap_or('·'))
                    .collect::<String>();
                ui.label(RichText::new(format!("{:06X}   {text}", i * 32)).font(disk_mono(14.)));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_links_and_trailing_machine_code() {
        let bytes = [
            1, 8, 7, 8, 10, 0, 0x80, 0, 13, 8, 20, 0, 0x90, 0, 0, 0, 0x60,
        ];
        let l = Listing::parse(&bytes).unwrap();
        assert_eq!(l.lines[1].span, 8..14);
        assert_eq!(l.lines[1].text, "STOP");
        for n in 0..16 {
            assert!(Listing::parse(&bytes[..n]).is_none());
        }
        for (i, b) in [(2, 6), (2, 1), (0, 0), (6, 0xcf), (10, 10), (7, 1)] {
            let mut bad = bytes;
            bad[i] = b;
            assert!(Listing::parse(&bad).is_none());
        }
    }
    #[test]
    fn strings_data_and_comments_are_literal() {
        assert_eq!(
            decode(&[
                0x99, 34, 0x80, 34, 58, 0x83, 34, 58, 34, 0x80, 58, 0x8f, 0x80
            ])
            .unwrap(),
            "PRINT\"[80]\":DATA\":\"[80]:REM[80]"
        );
        assert_eq!(decode(&[0x9e, b'2', b'0', b'6', b'1']).unwrap(), "SYS2061");
    }
}
