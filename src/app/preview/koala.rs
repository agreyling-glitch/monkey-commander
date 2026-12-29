//! Koala is 40×25 cells. Each cell contains eight bitmap bytes and
//! uses a shared background and three cell-specific colour nybbles.
use super::*;
use crate::app::media_window::*;
pub(in crate::app) const SIZE: usize = 10003;
const COLORS: [u32; 16] = [
    0x100e19, 0xfff8df, 0x8b3947, 0x84d9cf, 0x944b9e, 0x62ad58, 0x38338c, 0xf0df86, 0xc56a40,
    0x70471e, 0xf58b83, 0x383841, 0x706e77, 0xadf197, 0x7978d4, 0xb3b2b8,
];
fn ink(n: u8) -> Color32 {
    let [_, r, g, b] = COLORS[usize::from(n & 15)].to_be_bytes();
    Color32::from_rgb(r, g, b)
}
pub(in crate::app) fn picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| {
        ["koa", "kla", "koala"]
            .iter()
            .any(|s| e.eq_ignore_ascii_case(s))
    })
}
pub(in crate::app) fn program(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("prg"))
}
pub(super) fn size_error(path: &Path, n: usize) -> String {
    if program(path) {
        let difference = if n < SIZE { "short" } else { "long" };
        return format!(
            "This program is too {difference} for a Koala picture. A picture requires 10,003 bytes."
        );
    }
    if n >= hex::LIMIT {
        "This file is larger than a 10,003-byte Koala picture. Only the first 512 KiB are shown."
            .into()
    } else if n < SIZE {
        format!(
            "Missing {} bytes. A full Koala picture requires 10,003 bytes.",
            SIZE - n
        )
    } else if n > SIZE {
        format!(
            "{} bytes exceed the expected 10,003. Select a complete Koala file.",
            n - SIZE
        )
    } else {
        String::new()
    }
}
// The shared hex loader keeps only the beginning of larger files.
fn size(n: usize) -> String {
    if n >= hex::LIMIT {
        "First 512 KiB".into()
    } else if n >= 1000 {
        format!("{},{:03} bytes", n / 1000, n % 1000)
    } else {
        format!("{n} bytes")
    }
}
fn decode(data: &[u8]) -> Option<egui::ColorImage> {
    if data.len() != SIZE {
        return None;
    }
    let mut img = egui::ColorImage::filled([160, 200], Color32::BLACK);
    let bg = ink(data[10002]);
    for cell in 0..1000 {
        let pair = data[8002 + cell];
        let colors = [bg, ink(pair >> 4), ink(pair), ink(data[9002 + cell])];
        for row in 0..8 {
            let bitmap = data[2 + cell * 8 + row];
            let offset = (cell / 40 * 8 + row) * 160 + cell % 40 * 4;
            for col in 0..4 {
                img.pixels[offset + col] = colors[usize::from((bitmap >> (6 - col * 2)) & 3)];
            }
        }
    }
    Some(img)
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Format {
    #[default]
    Auto,
    Koala,
    Hex,
}
impl Format {
    fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Koala => "Koala",
            Self::Hex => "Hex",
        }
    }
}
#[derive(Default, Clone, Copy)]
pub(in crate::app) struct Selection {
    format: Format,
    aspect: bool,
}
impl Selection {
    fn show(self, p: &Path, n: usize) -> bool {
        n == SIZE && (self.format == Format::Koala || (self.format == Format::Auto && picture(p)))
    }
}
pub(super) enum Event {
    Stay,
    Close,
    Quick,
    Select(usize),
}
#[derive(Default)]
pub(in crate::app) struct View {
    selected: Selection,
    texture: Option<egui::TextureHandle>,
    details: bool,
    raw: bool,
    pub(super) from_browser: bool,
}
impl View {
    pub(in crate::app) fn selection(&self) -> Selection {
        self.selected
    }
    pub(in crate::app) fn select(&mut self, choice: Selection) {
        self.selected = choice;
    }
    fn detection(p: &Path, n: usize) -> &'static str {
        match (picture(p), n == SIZE) {
            (true, true) => "Koala picture",
            (true, false) => "Invalid picture size",
            (false, true) => "Possible Koala picture",
            _ => "Program",
        }
    }
    fn palette(&self, ui: &mut Ui) {
        line(ui, Glyph::Gear, TEXT_SOFT(), "Multicolour · 16 colours");
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.), Sense::hover());
        for i in 0..16 {
            let x = r.left() + i as f32 * r.width() / 16.;
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(x, r.top()), vec2(r.width() / 16. + 0.3, 12.)),
                0.,
                ink(i),
            );
        }
    }
    fn render(&mut self, ui: &mut Ui, data: &[u8], height: f32) {
        let tex = self.texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "Koala",
                decode(data).expect("exact picture size"),
                egui::TextureOptions::NEAREST,
            )
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter()
            .rect_filled(r, rad(6.), mix(Color32::BLACK, INPUT_BG(), 0.50));
        let ratio = if self.selected.aspect { 4. / 3. } else { 1.6 };
        let h = (r.height() - 20.).min((r.width() - 16.) / ratio).max(1.);
        let area = Rect::from_center_size(r.center(), vec2(h * ratio, h));
        ui.painter().image(
            tex.id(),
            area,
            Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    fn body(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        data: &[u8],
        quick: bool,
        why: Option<&str>,
        nav: Option<&mut hex::Navigation>,
    ) -> bool {
        let n = data.len();
        let mut switch = false;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        layout::heading(
            ui,
            if quick { Glyph::Columns } else { Glyph::Eye },
            &name,
            &format!(
                "{} · {}",
                if quick { "Quick view" } else { "F3 · Viewer" },
                size(n)
            ),
        );
        ui.horizontal_wrapped(|ui| {
            sub(ui, "View as");
            egui::ComboBox::from_id_salt("picture-view")
                .width(105.)
                .selected_text(self.selected.format.label())
                .show_ui(ui, |ui| {
                    for f in [Format::Auto, Format::Koala, Format::Hex] {
                        let disabled = f == Format::Koala && n != SIZE;
                        let r = ui.add_enabled(
                            !disabled,
                            egui::Button::selectable(self.selected.format == f, f.label()),
                        );
                        if r.on_disabled_hover_text(size_error(path, n)).clicked() {
                            self.selected.format = f;
                            self.raw = false;
                            ui.close();
                        }
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (binding, title) = if quick {
                    (hotkeys::menu_key(&Action::View, "F3"), "Full viewer")
                } else {
                    (
                        hotkeys::menu_key(&Action::QuickView, "Ctrl+Q"),
                        "Quick view",
                    )
                };
                let label = if binding.is_empty() {
                    title.to_owned()
                } else {
                    format!("{binding} · {title}")
                };
                switch = action(
                    ui,
                    if quick { Glyph::Eye } else { Glyph::Columns },
                    &label,
                    Secondary,
                    why,
                );
            });
        });
        let decoded = self.selected.show(path, n);
        if decoded {
            let h = (ui.available_height() - 52.).clamp(132., if quick { 340. } else { 390. });
            self.render(ui, data, h);
            ui.horizontal_wrapped(|ui| {
                line(
                    ui,
                    Glyph::Image,
                    TEAL,
                    if self.selected.format == Format::Koala {
                        "Koala · Manual"
                    } else {
                        "Koala · Detected"
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.selectable_value(&mut self.selected.aspect, true, "4:3 display");
                    ui.selectable_value(&mut self.selected.aspect, false, "2×1 pixels");
                });
            });
        } else {
            if n != SIZE {
                layout::notice(
                    ui,
                    Glyph::Info,
                    if picture(path) { YELLOW } else { TEXT_SOFT() },
                    &size_error(path, n),
                );
            } else if program(path) && self.selected.format == Format::Auto {
                layout::notice(
                    ui,
                    Glyph::Info,
                    BLUE(),
                    "This PRG has the expected size, but it could be a program. Choose Koala to try a read-only preview.",
                );
            }
            if self.raw
                && let Some(nav) = nav
            {
                hex::show(
                    ui,
                    data,
                    program(path),
                    nav,
                    (ui.available_height() - 70.).max(210.),
                );
            } else {
                layout::list().inner_margin(14).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (i, c) in data.chunks(8).take(6).enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:04X}", i * 8))
                                    .font(mono(13.))
                                    .color(BLUE()),
                            );
                            ui.label(
                                RichText::new(
                                    c.iter()
                                        .map(|b| format!("{b:02X}"))
                                        .collect::<Vec<_>>()
                                        .join(" "),
                                )
                                .font(mono(13.)),
                            );
                        });
                    }
                    if n == 0 {
                        sub(ui, "Empty file");
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if !quick
                    && action(
                        ui,
                        Glyph::Code,
                        if self.raw {
                            "First bytes"
                        } else {
                            "Full hex viewer"
                        },
                        Plain,
                        None,
                    )
                {
                    self.raw = !self.raw;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(
                        ui,
                        Glyph::Image,
                        "View as Koala",
                        Secondary,
                        (n != SIZE).then(|| size_error(path, n)).as_deref(),
                    ) {
                        self.selected.format = Format::Koala;
                        self.raw = false;
                    }
                });
            });
        }
        if self.details {
            fields(
                ui,
                &[
                    ("File", &path.display().to_string()),
                    ("Size", &size(n)),
                    ("Detection", Self::detection(path, n)),
                    (
                        "Current view",
                        if decoded {
                            "Koala · Read only"
                        } else {
                            "Hex · Read only"
                        },
                    ),
                ],
            );
        }
        switch
    }
    fn toggle(&mut self, ui: &mut Ui) {
        if action(
            ui,
            Glyph::Info,
            if self.details {
                "Hide details"
            } else {
                "More details"
            },
            Plain,
            None,
        ) {
            self.details = !self.details;
        }
    }
    pub(in crate::app) fn quick(&mut self, ui: &mut Ui, path: &Path, data: &[u8]) -> bool {
        ui.spacing_mut().item_spacing.y = 9.;
        let mut open = false;
        egui::ScrollArea::vertical()
            .id_salt(("quick-artwork", path))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                open = self.body(ui, path, data, true, None, None);
                self.toggle(ui);
            });
        open
    }
    pub(super) fn full(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        data: &[u8],
        nav: &mut hex::Navigation,
        panel: &Panel,
        current: bool,
    ) -> Event {
        let mut result = Event::Stay;
        let is_picture = self.selected.show(path, data.len());
        let parent = if is_remote(path) { "Remote" } else { "This PC" };
        let frame = Frame {
            key: "koala-viewer",
            glyph: Glyph::Image,
            parent,
            title: "Viewer",
            badge: "Read only",
            badge_color: TEAL,
            footer: if is_picture {
                "Picture preview"
            } else {
                "Raw data · Read only"
            },
            height: 650.,
        };
        let close = frame.show(ctx, |ui, area| match area {
            Area::Side => {
                caption(ui, if is_remote(path) { "REMOTE" } else { "THIS PC" });
                let location = path.parent().unwrap_or(path).display().to_string();
                ui.horizontal(|ui| {
                    backup::icon(ui, Glyph::Folder, YELLOW);
                    ui.add(
                        egui::Label::new(RichText::new(&location).font(regular(12.))).truncate(),
                    )
                    .on_hover_text(&location);
                });
                ui.separator();
                if current {
                    let files: Vec<_> = (0..panel.visible.len())
                        .filter_map(|i| {
                            let e = panel.entry_at(i)?;
                            (!e.is_dir && (picture(&e.path) || program(&e.path))).then_some((i, e))
                        })
                        .collect();
                    egui::ScrollArea::vertical()
                        .id_salt("koala-files")
                        .max_height(185.)
                        .auto_shrink([false, true])
                        .show_rows(ui, 38., files.len(), |ui, range| {
                            for &(index, e) in &files[range] {
                                let active = e.path == path;
                                let response = item(
                                    ui,
                                    active,
                                    if picture(&e.path) {
                                        Glyph::Image
                                    } else {
                                        Glyph::Document
                                    },
                                    BLUE(),
                                    &e.name,
                                    "",
                                );
                                if response
                                    .on_hover_text(format!(
                                        "{} · {}",
                                        e.name,
                                        if e.size >= hex::LIMIT as u64 {
                                            format_size(e.size)
                                        } else {
                                            size(e.size as usize)
                                        }
                                    ))
                                    .clicked()
                                    && !active
                                {
                                    result = Event::Select(index);
                                }
                            }
                        });
                } else {
                    sub(ui, path.file_name().unwrap_or_default().to_string_lossy());
                }
                ui.separator();
                caption(ui, "FILE DETAILS");
                line(ui, Glyph::Document, TEXT_SOFT(), &size(data.len()));
                line(
                    ui,
                    Glyph::Image,
                    if picture(path) && data.len() == SIZE {
                        TEAL
                    } else {
                        YELLOW
                    },
                    Self::detection(path, data.len()),
                );
                if is_picture {
                    self.palette(ui);
                }
                ui.add_space((ui.available_height() - 48.).max(0.));
                ui.separator();
                line(ui, Glyph::Check, TEAL, "Preview only · No execution");
            }
            Area::Body => {
                let why = (!current)
                    .then_some("Select this file in the active pane before using Quick view.");
                let shortcut =
                    ctx.input_mut(|i| hotkeys::take_command(&mut i.events, "quick_view"));
                if self.body(ui, path, data, false, why, Some(nav)) || current && shortcut {
                    result = Event::Quick;
                }
            }
            Area::Footer => self.toggle(ui),
        });
        if close { Event::Close } else { result }
    }
}
#[cfg(test)]
pub(in crate::app) fn check_device_picture(path: &Path, expected: &[u8]) -> Result<(), String> {
    let flag = AtomicBool::new(false);
    let (Document::Hex(bytes), _) = load_document(path, &flag, false).map_err(|e| e.to_string())?
    else {
        return Err("Wrong viewer".into());
    };
    let (quick, _) = hex::load(path, &flag, false).map_err(|e| e.to_string())?;
    if !picture(path) || bytes != expected || quick != expected || decode(&bytes).is_none() {
        return Err("Ultimate picture data mismatch.".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_limit_and_program_size_do_not_imply_missing_data() {
        assert!(size_error(Path::new("loader.prg"), 728).contains("program"));
        let picture = Path::new("sunset.koa");
        assert!(size_error(picture, SIZE - 133).contains("Missing 133"));
        assert!(size_error(picture, hex::LIMIT).contains("first 512 KiB"));
        assert!(size(hex::LIMIT).starts_with("First"));
        assert_eq!(size(SIZE), "10,003 bytes");
    }
    #[test]
    fn colors_rows_and_last_cell_are_decoded_in_c64_order() {
        let mut data = vec![0; SIZE];
        data[0] = 0;
        data[1] = 96;
        data[10002] = 0xf5;
        data[2] = 0x1b;
        data[8002] = 0x23;
        data[9002] = 0xf4;
        data[10] = 0x40;
        data[8003] = 0x90;
        data[2 + 40 * 8] = 0x80;
        data[8002 + 40] = 0x0a;
        data[8001] = 0x03;
        data[10001] = 0xfe;
        let img = decode(&data).unwrap();
        assert_eq!(img.size, [160, 200]);
        assert_eq!(&img.pixels[..5], &[ink(5), ink(2), ink(3), ink(4), ink(9)]);
        assert_eq!(img.pixels[160 * 8], ink(10));
        assert_eq!(img.pixels[31999], ink(14));
    }
    #[test]
    fn size_alone_never_identifies_programs() {
        for n in [0, 728, SIZE - 1, SIZE + 1, 512 * 1024] {
            assert!(decode(&vec![0; n]).is_none());
        }
        for name in ["test.KOA", "test.KlA", "test.koala"] {
            assert!(Selection::default().show(Path::new(name), SIZE));
        }
        let p = Path::new("image.prg");
        assert!(!Selection::default().show(p, SIZE));
        let manual = Selection {
            format: Format::Koala,
            aspect: true,
        };
        assert!(manual.show(p, SIZE));
        assert!(!manual.show(p, 728));
    }
}
