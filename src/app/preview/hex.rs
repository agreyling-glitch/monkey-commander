use super::*;
use monkey_commander_domain::petscii::CharacterSet;
use std::fmt::Write as _;
use std::io;
mod basic;

const ROW_BYTES: usize = 16;
pub(super) const LIMIT: usize = 512 * 1024;

pub(in crate::app) fn load(path: &Path, cancel: &AtomicBool, prg: bool) -> io::Result<(Vec<u8>, String)> {
    let (mut bytes, total) = if is_remote(path) {
        monkey_commander_infra::xfer::read_limited(path, LIMIT + 1)?
    } else {
        monkey_commander_infra::archive::read(path, LIMIT, true, cancel)?
    };
    let mut info = format_size(total);
    if total > LIMIT as u64 || bytes.len() > LIMIT {
        bytes.truncate(LIMIT);
        info.push_str(tr!(" · показано начало", " · showing the beginning"));
    }
    if prg {
        match bytes.as_slice() {
            [lo, hi, ..] => {
                let address = u16::from_le_bytes([*lo, *hi]);
                write!(
                    info,
                    " · {} ${address:04X}",
                    tr!("Адрес загрузки", "Load address")
                )
                .unwrap();
            }
            _ => info.push_str(tr!(
                " · неполный адрес загрузки",
                " · incomplete load address"
            )),
        }
    }
    Ok((bytes, info))
}

fn row(offset: usize, bytes: &[u8], charset: CharacterSet) -> String {
    let mut line = format!("{offset:08X}  ");
    for byte in bytes {
        write!(line, "{byte:02X} ").unwrap();
    }
    for _ in bytes.len()..ROW_BYTES {
        line.push_str("   ");
    }
    line.push(' ');
    line.extend(bytes.iter().map(|&b| charset.decode(b).unwrap_or('.')));
    line
}

#[derive(Default)]
pub(in crate::app) struct Navigation {
    basic: Option<basic::Listing>,
    detected: bool,
    tab: usize,
    jump: Option<usize>,
    open: bool,
    address: bool,
    anchor: Option<usize>,
    input: String,
    selected: Option<std::ops::Range<usize>>,
    search: Search,
    font_size: Option<f32>,
    error: Option<&'static str>,
}

fn destination(input: &str, base: Option<u16>, len: usize) -> Result<usize, &'static str> {
    let input = input.trim();
    let digits = input
        .strip_prefix('$')
        .or_else(|| input.strip_prefix("0x"))
        .or_else(|| input.strip_prefix("0X"))
        .unwrap_or(input);
    let invalid = tr!(
        "Введите шестнадцатеричное число",
        "Enter a hexadecimal number"
    );
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid);
    }
    let value = usize::from_str_radix(digits, 16).map_err(|_| invalid)?;
    let offset = if let Some(base) = base {
        let delta = u16::try_from(value)
            .ok()
            .and_then(|address| address.checked_sub(base))
            .ok_or(tr!("Адрес вне программы", "Address outside the program"))?;
        usize::from(delta) + 2
    } else {
        value
    };
    (offset < len)
        .then_some(offset)
        .ok_or(tr!("За пределами просмотра", "Outside the previewed bytes"))
}

impl Navigation {
    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        base: Option<u16>,
        len: usize,
        focus: bool,
    ) -> Option<usize> {
        if focus {
            self.search.open = false;
            self.open = true;
            self.input.clear();
            self.error = None;
        }
        if !self.open {
            return None;
        }
        let submit = ui
            .horizontal_wrapped(|ui| {
                if base.is_some() {
                    ui.selectable_value(&mut self.address, false, tr!("Смещение", "File offset"));
                    ui.selectable_value(&mut self.address, true, tr!("Адрес C64", "C64 address"));
                } else {
                    ui.label(tr!("Смещение", "File offset"));
                }
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.input)
                        .desired_width(90.0)
                        .hint_text("$0000"),
                );
                if focus {
                    field.request_focus();
                }
                if field.changed() {
                    self.error = None;
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.button(tr!("Перейти", "Go")).clicked() || enter
            })
            .inner;
        if submit {
            match destination(&self.input, base.filter(|_| self.address), len) {
                Ok(offset) => {
                    self.selected = Some(offset..offset + 1);
                    self.open = false;
                    return Some(offset);
                }
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(error) = self.error {
            ui.colored_label(RED, error);
        }
        None
    }
}

#[derive(Default)]
struct Search {
    charset: CharacterSet,
    open: bool,
    text: bool,
    query: String,
    hits: Vec<usize>,
    width: usize,
    current: usize,
    error: Option<&'static str>,
}

// Prefix lengths allow overlapping matches and keep long repeated patterns linear.
fn matches<T: Eq>(data: impl Iterator<Item = T>, pattern: &[T]) -> Vec<usize> {
    let mut prefix = vec![0; pattern.len()];
    let mut n = 0;
    for i in 1..pattern.len() {
        while n > 0 && pattern[n] != pattern[i] {
            n = prefix[n - 1];
        }
        if pattern[n] == pattern[i] {
            n += 1;
        }
        prefix[i] = n;
    }
    let mut hits = Vec::new();
    n = 0;
    for (i, value) in data.enumerate() {
        while n > 0 && pattern[n] != value {
            n = prefix[n - 1];
        }
        if pattern[n] == value {
            n += 1;
        }
        if n == pattern.len() {
            hits.push(i + 1 - n);
            n = prefix[n - 1];
        }
    }
    hits
}

impl Search {
    fn scan(&mut self, bytes: &[u8]) {
        self.hits.clear();
        self.current = 0;
        self.error = None;
        if self.query.is_empty() {
            return;
        }
        if self.text {
            let pattern: Vec<_> = self
                .query
                .chars()
                .map(|c| {
                    Some(if self.charset == CharacterSet::UpperGraphics {
                        c.to_ascii_uppercase()
                    } else {
                        c
                    })
                })
                .collect();
            self.width = pattern.len();
            self.hits = matches(bytes.iter().map(|&b| self.charset.decode(b)), &pattern);
        } else {
            let digits: Vec<_> = self
                .query
                .bytes()
                .filter(|b| !b.is_ascii_whitespace())
                .collect();
            if digits.is_empty()
                || digits.len() % 2 != 0
                || !digits.iter().all(u8::is_ascii_hexdigit)
            {
                self.error = Some(tr!(
                    "Введите пары цифр, например A9 00",
                    "Enter hex byte pairs, e.g. A9 00"
                ));
                return;
            }
            let pattern: Vec<_> = digits
                .chunks_exact(2)
                .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
                .collect();
            self.width = pattern.len();
            self.hits = matches(bytes.iter().copied(), &pattern);
        }
        if self.hits.is_empty() {
            self.error = Some(tr!("Совпадений нет", "No matches"));
        }
    }

    fn panel(
        &mut self,
        ui: &mut egui::Ui,
        bytes: &[u8],
        focus: bool,
        charset_changed: bool,
        selected: &mut Option<std::ops::Range<usize>>,
    ) -> Option<usize> {
        let (changed, prev, next) = ui
            .horizontal_wrapped(|ui| {
                let mode = self.text;
                ui.selectable_value(&mut self.text, false, tr!("Байты", "Hex bytes"));
                ui.selectable_value(&mut self.text, true, "PETSCII");
                let id = ui.make_persistent_id("hex-find-query");
                let focused = ui.memory(|m| m.has_focus(id));
                let back =
                    focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::Enter));
                let forward =
                    focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .id(id)
                        .desired_width(160.0),
                );
                if focus {
                    field.request_focus();
                }
                let prev = ui.button(tr!("Назад", "Previous")).clicked() || back;
                let next = ui.button(tr!("Далее", "Next")).clicked() || forward;
                (mode != self.text || field.changed(), prev, next)
            })
            .inner;
        let changed = changed || (charset_changed && self.text);
        if changed {
            self.scan(bytes);
        }
        if let Some(error) = self.error {
            ui.colored_label(RED, error);
        }
        if self.hits.is_empty() {
            if changed {
                *selected = None;
            }
            return None;
        }
        let count = self.hits.len();
        if prev {
            self.current = (self.current + count - 1) % count;
        }
        if next {
            self.current = (self.current + 1) % count;
        }
        let offset = self.hits[self.current];
        ui.label(format!("{} / {}   ${offset:08X}", self.current + 1, count));
        if changed || prev || next || focus {
            *selected = Some(offset..offset + self.width);
            return Some(offset);
        }
        None
    }
}
fn colored_row(
    text: &str,
    selected: Option<std::ops::Range<usize>>,
    size: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut section = |text: &str, color, highlight| {
        let (fg, bg) = if highlight {
            (Color32::BLACK, ORANGE)
        } else {
            (color, Color32::TRANSPARENT)
        };
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: disk_mono(size),
                color: fg,
                background: bg,
                ..Default::default()
            },
        );
    };
    section(&text[..10], BLUE(), false);
    let hex = &text[10..59];
    let chars = &text[59..];
    if let Some(col) = selected {
        let start = col.start * 3;
        let end = col.end * 3 - 1;
        section(&hex[..start], TEXT(), false);
        section(&hex[start..end], TEXT(), true);
        section(&hex[end..], TEXT(), false);
        let start = chars.char_indices().nth(col.start).unwrap().0;
        let end = chars
            .char_indices()
            .nth(col.end)
            .map_or(chars.len(), |(i, _)| i);
        section(&chars[..start], GREEN, false);
        section(&chars[start..end], GREEN, true);
        section(&chars[end..], GREEN, false);
    } else {
        section(hex, TEXT(), false);
        section(chars, GREEN, false);
    }
    job
}

pub(in crate::app) fn show(
    ui: &mut egui::Ui,
    bytes: &[u8],
    prg: bool,
    nav: &mut Navigation,
    height: f32,
) {
    viewer(ui, bytes, prg, nav, height, false);
}

pub(in crate::app) fn show_disk(
    ui: &mut Ui,
    bytes: &[u8],
    prg: bool,
    nav: &mut Navigation,
    height: f32,
) {
    viewer(ui, bytes, prg, nav, height, true);
}

fn viewer(ui: &mut Ui, bytes: &[u8], prg: bool, nav: &mut Navigation, height: f32, disk: bool) {
    if !nav.detected {
        nav.detected = true;
        nav.basic = prg.then(|| basic::Listing::parse(bytes)).flatten();
        nav.tab = usize::from(nav.basic.is_none());
    }
    if ui.input(|i| i.modifiers.ctrl && (i.key_pressed(Key::G) || i.key_pressed(Key::F))) {
        nav.tab = 1;
    }
    if disk {
        ui.horizontal_wrapped(|ui| {
            egui::Frame::new()
                .fill(INPUT_BG())
                .corner_radius(rad(7.))
                .inner_margin(3)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        for (i, label) in ["BASIC V2", "Hex", "PETSCII"].into_iter().enumerate() {
                            let enabled = i != 0 || nav.basic.is_some();
                            if ui
                                .add_enabled_ui(enabled, |ui| {
                                    crate::app::disk_tools::segment(ui, nav.tab == i, label)
                                        .on_disabled_hover_text("This entry has no recognized BASIC V2 listing. Use Hex or PETSCII.")
                                        .clicked()
                                })
                                .inner
                            {
                                nav.tab = i;
                            }
                        }
                    });
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.colored_label(TEAL, "Preview only");
                crate::app::backup::icon(ui, Glyph::Eye, TEAL);
            });
        });
        if nav.tab == 2 {
            basic::petscii(ui, bytes, height, &mut nav.search.charset);
            return;
        }
        if nav.tab == 0
            && let Some(listing) = &mut nav.basic
        {
            if let Some(range) = listing.disk_view(ui, height, bytes.len()) {
                nav.jump = Some(range.start);
                nav.selected = Some(range);
                nav.tab = 1;
            }
            return;
        }
        if nav.basic.is_none() && prg {
            ui.weak("No confirmed BASIC V2 listing · showing raw bytes");
        }
    } else if let Some(listing) = &mut nav.basic {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut nav.tab, 0, "BASIC V2");
            ui.selectable_value(&mut nav.tab, 1, "Hex");
            ui.selectable_value(&mut nav.tab, 2, "PETSCII");
            ui.weak(format!("Load $0801 · {} lines · {} bytes", listing.len(), bytes.len()));
        });
        if nav.tab == 0 {
            if let Some(range) = listing.show(ui, height) {
                nav.jump = Some(range.start);
                nav.selected = Some(range);
                nav.tab = 1;
            }
            return;
        }
        if nav.tab == 2 {
            basic::petscii(ui, bytes, height, &mut nav.search.charset);
            return;
        }
    } else if prg {
        ui.weak("No confirmed BASIC V2 listing · showing raw bytes");
    }
    let base = match bytes {
        [lo, hi, ..] if prg => Some(u16::from_le_bytes([*lo, *hi])),
        _ => None,
    };
    let copy_requested = nav.selected.is_some()
        && ui.input_mut(|i| {
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            i.events.retain(|e| !matches!(e, egui::Event::Copy));
            i.consume_key(egui::Modifiers::CTRL, Key::C) || copy
        });
    let previous_charset = nav.search.charset;
    let (goto, focus) = ui
        .horizontal(|ui| {
            let goto = ui
                .button(tr!("Перейти… (Ctrl+G)", "Go to… (Ctrl+G)"))
                .clicked()
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::G));
            let button = ui
                .button(tr!("Найти… (Ctrl+F)", "Find… (Ctrl+F)"))
                .clicked();
            ui.add(
                egui::Slider::new(nav.font_size.get_or_insert(13.0), 10.0..=32.0)
                    .step_by(1.0)
                    .text(tr!("Размер шрифта", "Font size")),
            );
            (
                goto,
                button || ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::F)),
            )
        })
        .inner;
    ui.horizontal(|ui| {
        ui.label("PETSCII");
        ui.selectable_value(
            &mut nav.search.charset,
            CharacterSet::UpperGraphics,
            tr!("Прописные/графика", "Uppercase/graphics"),
        );
        ui.selectable_value(
            &mut nav.search.charset,
            CharacterSet::LowerUpper,
            tr!("Строчные/прописные", "Lowercase/uppercase"),
        );
    });
    let charset = nav.search.charset;
    let charset_changed = charset != previous_charset;
    if charset_changed && !nav.search.open && nav.search.text {
        nav.search.scan(bytes);
    }
    if focus {
        nav.search.open = true;
        nav.open = false;
    }
    let mut jump = nav.controls(ui, base, bytes.len(), goto).or(nav.jump.take());
    if nav.search.open {
        jump = nav
            .search
            .panel(ui, bytes, focus, charset_changed, &mut nav.selected)
            .or(jump);
    }
    let size = nav.font_size.unwrap_or(13.0);
    let font = disk_mono(size);
    let row_height = ui.fonts_mut(|f| f.row_height(&font));
    let mut scroll = egui::ScrollArea::both()
        .id_salt("hex-rows")
        .max_height(height);
    if let Some(offset) = jump {
        let stride = row_height + ui.spacing().item_spacing.y;
        scroll = scroll.vertical_scroll_offset((1 + offset / ROW_BYTES) as f32 * stride);
    }
    scroll.show_rows(
        ui,
        row_height,
        1 + bytes.len().div_ceil(ROW_BYTES),
        |ui, rows| {
            for index in rows {
                if index == 0 {
                    let header = format!(
                        "{:<10}{:<49}PETSCII",
                        tr!("Смещение", "Offset"),
                        tr!("Байты", "Hex")
                    );
                    ui.add(egui::Label::new(RichText::new(header).font(font.clone())).extend());
                } else {
                    let start = (index - 1) * ROW_BYTES;
                    let text = row(
                        start,
                        &bytes[start..bytes.len().min(start + ROW_BYTES)],
                        charset,
                    );
                    let col = nav.selected.as_ref().and_then(|range| {
                        let lo = range.start.max(start);
                        let hi = range.end.min(start + ROW_BYTES);
                        (lo < hi).then(|| lo - start..hi - start)
                    });
                    let galley = ui.painter().layout_job(colored_row(&text, col, size));
                    let (rect, response) =
                        ui.allocate_exact_size(galley.size(), egui::Sense::click_and_drag());
                    if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                        let row_hit = rect.expand2(vec2(0.0, ui.spacing().item_spacing.y * 0.5));
                        if ui.clip_rect().contains(pos) && row_hit.contains(pos) {
                            let x = pos.x - rect.left() - galley.rows[0].pos.x;
                            let glyph = galley.rows[0]
                                .glyphs
                                .partition_point(|g| g.pos.x + g.advance_width <= x);
                            if let Some(offset) =
                                column_byte(glyph, bytes.len() - start).map(|c| start + c)
                            {
                                if response.contains_pointer()
                                    && ui.input(|i| i.pointer.primary_pressed())
                                {
                                    nav.anchor = Some(offset);
                                }
                                if let Some(anchor) = nav.anchor {
                                    let range = anchor.min(offset)..anchor.max(offset) + 1;
                                    if nav.selected.as_ref() != Some(&range) {
                                        nav.selected = Some(range);
                                        ui.ctx().request_repaint();
                                    }
                                }
                            }
                        }
                    }
                    ui.painter().galley(rect.min, galley, TEXT());
                }
            }
            if nav.anchor.is_some() && ui.input(|i| i.pointer.primary_down()) {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    let clip = ui.clip_rect();
                    let dy = if pos.y < clip.top() + 8.0 {
                        row_height
                    } else if pos.y > clip.bottom() - 8.0 {
                        -row_height
                    } else {
                        0.0
                    };
                    if dy != 0.0 {
                        ui.scroll_with_delta(vec2(0.0, dy));
                        ui.ctx().request_repaint();
                    }
                }
            }
        },
    );
    if !ui.input(|i| i.pointer.primary_down()) {
        nav.anchor = None;
    }
    if let Some(range) = &nav.selected {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{} ${:08X} · {} {}",
                tr!("Смещение", "Offset"),
                range.start,
                range.len(),
                tr!("байт", "bytes")
            ));
            if let Some(base) = base {
                let address = range
                    .start
                    .checked_sub(2)
                    .and_then(|n| u16::try_from(n).ok())
                    .and_then(|n| base.checked_add(n));
                if let Some(address) = address {
                    ui.label(format!("C64 ${address:04X}"));
                } else if range.start < 2 {
                    ui.label(tr!("Заголовок PRG", "PRG header"));
                }
            }
            if ui.button(tr!("Копировать HEX", "Copy hex")).clicked() || copy_requested {
                ui.ctx().copy_text(copy_hex(&bytes[range.clone()]));
            }
            if ui
                .button(tr!("Копировать PETSCII", "Copy PETSCII"))
                .clicked()
            {
                ui.ctx().copy_text(
                    bytes[range.clone()]
                        .iter()
                        .map(|&b| charset.decode(b).unwrap_or('.'))
                        .collect(),
                );
            }
        });
    }
}

fn column_byte(glyph: usize, remaining: usize) -> Option<usize> {
    let col = match glyph {
        10..=56 => (glyph - 10) / 3,
        59..=74 => glyph - 59,
        _ => return None,
    };
    (col < remaining).then_some(col)
}

fn copy_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 3);
    for &byte in bytes {
        if !text.is_empty() {
            text.push(' ');
        }
        write!(text, "{byte:02X}").unwrap();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prg_and_usr_dispatch_preserves_header_bytes() {
        let cancel = AtomicBool::new(false);
        for ext in ["PrG", "USR"] {
            let path =
                std::env::temp_dir().join(format!("monkey-hex-{}.{ext}", std::process::id()));
            for bytes in [&[1, 8, 65][..], &[1][..], &[][..]] {
                std::fs::write(&path, bytes).unwrap();
                let (Document::Hex(data), info) = load_document(&path, &cancel, false).unwrap()
                else {
                    panic!("expected hex preview");
                };
                assert_eq!(data, bytes);
                assert_eq!(info.contains("$0801"), ext == "PrG" && bytes.len() >= 2);
            }
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn jump_offsets_and_addresses() {
        assert_eq!(destination("$0802", Some(0x0801), 4), Ok(3));
        assert_eq!(destination("0x0", None, 4), Ok(0));
        assert!(destination("0800", Some(0x0801), 4).is_err());
        assert!(destination("0803", Some(0x0801), 4).is_err());
        assert!(destination("10000", Some(0), 70000).is_err());
        assert!(destination("oops", None, 4).is_err());
        let job = colored_row(
            &row(0, &[0x5c, 0x61], CharacterSet::UpperGraphics),
            Some(1..2),
            13.0,
        );
        let hits: Vec<_> = job
            .sections
            .iter()
            .filter(|s| s.format.background == ORANGE)
            .map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(hits, ["61", "♠"]);
    }

    #[test]
    fn search_finds_overlaps_and_petscii_graphic_aliases() {
        let mut search = Search {
            query: "aa AA".into(),
            ..Default::default()
        };
        search.scan(&[0xaa; 3]);
        assert_eq!(search.hits, [0, 1]);
        search.query = "bad!".into();
        search.scan(&[]);
        assert!(search.error.is_some() && search.hits.is_empty());
        search.text = true;
        search.query = "a♠".into();
        search.scan(&[65, 0x61, 65, 0xc1]);
        assert_eq!(search.hits, [0, 2]);
    }

    #[test]
    fn mixed_case_display_and_search() {
        let bytes = [0x41, 0x61, 0xc1, 0xba, 0];
        assert!(row(0, &bytes, CharacterSet::LowerUpper).ends_with("aAA✓."));
        let mut search = Search {
            text: true,
            charset: CharacterSet::LowerUpper,
            query: "aA".into(),
            ..Default::default()
        };
        search.scan(&bytes);
        assert_eq!(search.hits, [0]);
        search.query = "AA".into();
        search.scan(&bytes);
        assert_eq!(search.hits, [1]);
    }

    #[test]
    fn selection_columns_and_copy() {
        assert_eq!(column_byte(56, 16), Some(15));
        assert_eq!(column_byte(59, 1), Some(0));
        assert_eq!(column_byte(60, 1), None);
        assert_eq!(column_byte(9, 16), None);
        assert_eq!(copy_hex(&[0xa9, 0, 0xff]), "A9 00 FF");
    }

    #[test]
    fn short_row_keeps_petscii_aligned() {
        let line = row(16, &[0x41, 0x5c, 0x00], CharacterSet::UpperGraphics);
        assert!(line.starts_with("00000010  41 5C 00 "));
        assert_eq!(&line[59..], "A£.");
    }
}
