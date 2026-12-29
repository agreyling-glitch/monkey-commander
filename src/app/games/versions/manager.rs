//! Keep the quick picker lightweight. The title's locations and grouping tools
//! live here, with enough room to read a whole PC, SD or Assembly64 location.
use super::*;
use panels::{primary, surface};

pub(in crate::app::games) struct Manager {
    page: Page,
    checked: bool,
    reveal: bool,
}

impl Default for Manager {
    fn default() -> Self {
        Self {
            page: Page::Locations,
            checked: false,
            reveal: true,
        }
    }
}

enum Page {
    Locations,
    Split,
    Merge {
        query: String,
        target: Option<usize>,
        focus: bool,
    },
}

fn count(n: usize, item: &str) -> String {
    format!("{n} {item}{}", if n == 1 { "" } else { "s" })
}

fn summary(title: &Title, db: &Collection) -> String {
    let music = title
        .versions
        .iter()
        .filter(|v| db.games[v[0]].music())
        .count();
    let games = title.versions.len() - music;
    let mut parts = Vec::new();
    if games > 0 {
        parts.push(count(games, "version"));
    }
    if music > 0 {
        parts.push(count(music, "soundtrack"));
    }
    parts.push(count(title.members.len(), "location"));
    parts.join("   ·   ")
}

// Keep the headings and all rows aligned even when one path is very long.
struct Columns {
    file: f32,
    source: f32,
    folder: f32,
    plays: f32,
}

impl Columns {
    fn new(width: f32) -> Self {
        let file = 94.;
        let plays = width - 68.;
        let source_width = 194.;
        let source = file + (plays - file - source_width) * 0.54;
        Self {
            file,
            source,
            folder: source + source_width,
            plays,
        }
    }

    fn heading(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        for (x, name) in [
            (16., "FORMAT"),
            (self.file, "FILE"),
            (self.source, "SOURCE"),
            (self.folder, "FOLDER"),
            (self.plays, "PLAYS"),
        ] {
            ui.painter().text(
                rect.left_center() + vec2(x, 0.),
                Align2::LEFT_CENTER,
                name,
                semibold(11.),
                TEXT_SOFT(),
            );
        }
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1., BORDER()));
    }

    fn row(
        &self,
        ui: &mut Ui,
        game: &Game,
        source: &str,
        selected: bool,
        copy: usize,
        copies: usize,
    ) -> Response {
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
        let path = game
            .release
            .as_ref()
            .map_or(game.files[0].as_path(), |(_, f)| Path::new(&f.path));
        let filename = path.file_name().unwrap_or_default().to_string_lossy();
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                selected,
                game.description_with_source(source),
            )
        });
        if ui.is_rect_visible(r) {
            let p = ui.painter();
            let at = |x| r.left_center() + vec2(x, 0.);
            if selected {
                p.rect_filled(r.shrink2(vec2(4., 1.)), 6., BLUE_SOFT());
                p.rect_filled(Rect::from_center_size(at(6.), vec2(3., 26.)), 2., BLUE());
            } else if response.hovered() {
                p.rect_filled(r.shrink2(vec2(4., 1.)), 6., HOVER());
            }
            if response.has_focus() {
                p.rect_stroke(
                    r.shrink(2.),
                    6.,
                    Stroke::new(1., BLUE()),
                    egui::StrokeKind::Inside,
                );
            }
            game.format_tag(p, Rect::from_center_size(at(47.), vec2(62., 23.)));
            let file = if game.preferred {
                icons::glyph(
                    p,
                    Rect::from_center_size(at(self.file + 8.), vec2(16., 16.)),
                    Glyph::Star,
                    MARKED_FG(),
                );
                self.file + 22.
            } else {
                self.file
            };
            let font = semibold(13.5);
            let text = elide_with_suffix(p, &filename, &font, self.source - file - 12., "…");
            let baseline = at(file) - vec2(0., if copies > 1 { 8. } else { 0. });
            p.text(baseline, Align2::LEFT_CENTER, text, font, TEXT());
            if copies > 1 {
                p.text(
                    at(file) + vec2(0., 9.),
                    Align2::LEFT_CENTER,
                    format!("Copy {copy} of {copies}"),
                    regular(11.5),
                    TEXT_SOFT(),
                );
            }
            let icon = match game.source() {
                3 => Glyph::Drive,
                5 => Glyph::Cloud,
                _ => Glyph::Desktop,
            };
            icons::glyph(
                p,
                Rect::from_center_size(at(self.source + 8.), vec2(17., 17.)),
                icon,
                TEXT_SOFT(),
            );
            p.text(
                at(self.source + 24.),
                Align2::LEFT_CENTER,
                elide_with_suffix(
                    p,
                    source,
                    &regular(13.),
                    self.folder - self.source - 36.,
                    "…",
                ),
                regular(13.),
                TEXT(),
            );
            // A OneLoad64 folder is often just "a" or "64kb". Show its
            // parent too when it fits, preserving the most specific name.
            let folder_width = self.plays - self.folder - 12.;
            let dir = path.parent().unwrap_or(Path::new(""));
            let leaf = dir
                .file_name()
                .map(|s| s.to_string_lossy())
                .unwrap_or("—".into());
            let folder = dir
                .parent()
                .and_then(Path::file_name)
                .map(|s| format!("{}  ›  {leaf}", s.to_string_lossy()))
                .filter(|s| {
                    p.layout_no_wrap(s.clone(), regular(13.), TEXT_SOFT())
                        .size()
                        .x
                        <= folder_width
                })
                .unwrap_or_else(|| elide_with_suffix(p, &leaf, &regular(13.), folder_width, "…"));
            p.text(
                at(self.folder),
                Align2::LEFT_CENTER,
                folder,
                regular(13.),
                TEXT_SOFT(),
            );
            p.text(
                at(self.plays + 35.),
                Align2::RIGHT_CENTER,
                game.plays,
                regular(13.),
                TEXT_SOFT(),
            );
        }
        response.on_hover_text(format!("{source}\n{}", game.location()))
    }
}

fn locations(ui: &mut Ui, lib: &mut Library, reveal: bool) {
    let t = lib.index.title(lib.selected);
    let height = (ui.ctx().content_rect().height() - 370.).clamp(88., 352.);
    let mut picked = None;
    surface().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        let columns = Columns::new(ui.available_width());
        columns.heading(ui);
        egui::ScrollArea::vertical()
            .id_salt(("version-locations", &t.key))
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for v in &t.versions {
                    for (n, &j) in v.iter().enumerate() {
                        let game = &lib.db.games[j];
                        let row = columns.row(
                            ui,
                            game,
                            &lib.source_names.label(game),
                            lib.selected == j,
                            n + 1,
                            v.len(),
                        );
                        if reveal && lib.selected == j {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() && j != lib.selected {
                            picked = Some(j);
                        }
                    }
                }
            });
    });
    if let Some(j) = picked {
        lib.selected = j;
        lib.disk = 0;
        if matches!(lib.tab, 1 | 2) {
            lib.tab = if lib.db.games[j].music() { 2 } else { 1 };
        }
    }
}

fn location(ui: &mut Ui, game: &Game) {
    egui::ScrollArea::vertical()
        .id_salt(("selected-path", &game.files))
        .min_scrolled_height(36.)
        .max_height(if game.files.len() > 1 { 68. } else { 36. })
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            for (n, path) in game.files.iter().enumerate() {
                let text = if game.files.len() > 1 {
                    format!("Disk {}   {}", n + 1, path.display())
                } else {
                    game.location()
                };
                // Wrap at a directory boundary when the last component would
                // be cut in two. Keep the underlying string intact for copying.
                let mut width = ui.available_width() - 10.;
                let font = regular(13.);
                let measure = |s: &str| {
                    ui.painter()
                        .layout_no_wrap(s.to_owned(), font.clone(), TEXT())
                        .size()
                        .x
                };
                if measure(&text) > width
                    && let Some(end) = text.rfind(['/', '\\'])
                {
                    let directory = measure(&text[..=end]);
                    if directory < width && directory > width * 0.6 {
                        width = directory + 0.5;
                    }
                }
                let mut job = egui::text::LayoutJob::simple(text, font, TEXT(), width);
                job.wrap.break_anywhere = true;
                ui.add(egui::Label::new(ui.painter().layout_job(job)).selectable(true));
            }
        });
}

fn selection(ui: &mut Ui, lib: &mut Library, dirty: &mut bool) -> bool {
    let i = lib.selected;
    let t = lib.index.title(i);
    let game = &lib.db.games[i];
    let mut prefer = false;
    surface().inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Selected location").font(semibold(14.)));
            if icon_btn(ui, Glyph::Copy, TEXT_SOFT(), "Copy location").clicked() {
                let paths = if game.files.len() == 1 {
                    game.location()
                } else {
                    game.files
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                ui.ctx().copy_text(paths);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let caption = if game.preferred {
                    "Clear preferred"
                } else {
                    "Make preferred"
                };
                prefer = ui
                    .add_enabled(t.members.len() > 1, egui::Button::new(caption))
                    .on_hover_text("Remember this version and location for this title")
                    .clicked();
                if game.preferred {
                    let (r, _) = ui.allocate_exact_size(vec2(17., 17.), Sense::hover());
                    icons::glyph(ui.painter(), r, Glyph::Star, MARKED_FG());
                }
            });
        });
        location(ui, game);
    });
    if prefer {
        t.toggle_preferred(&mut lib.db, i);
        *dirty = true;
    }
    prefer
}

fn review_buttons(ui: &mut Ui, label: &str, ready: bool, cancel: &mut bool) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 34.;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let confirmed = ui.add_enabled_ui(ready, |ui| primary(ui, label)).inner;
            *cancel = ui.button("Cancel").clicked();
            confirmed
        })
        .inner
    })
    .inner
}

fn merge_search(
    ui: &mut Ui,
    lib: &Library,
    query: &mut String,
    target: &mut Option<usize>,
    focus: bool,
) {
    let t = lib.index.title(lib.selected);
    ui.heading("Merge this title into");
    ui.label(
        "All versions and soundtracks will take the destination title’s name and game profile.",
    );
    let search = ui.add(
        egui::TextEdit::singleline(query)
            .hint_text("Find another title…")
            .desired_width(f32::INFINITY),
    );
    if focus {
        search.request_focus();
    }
    if search.changed() {
        *target = None;
    }
    let term = query.trim().to_lowercase();
    if term.is_empty() {
        return;
    }
    let mut found = false;
    let height = (ui.ctx().content_rect().height() - 355.).clamp(88., 246.);
    egui::ScrollArea::vertical()
        .id_salt(("merge-results", &t.key))
        .max_height(height)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            for (i, other) in lib
                .index
                .titles
                .iter()
                .enumerate()
                .filter(|(_, o)| o.key != t.key && o.search.contains(&term))
                .take(6)
            {
                found = true;
                let label = format!("{}    ·    {}", other.name, summary(other, &lib.db));
                if ui
                    .add(
                        egui::Button::selectable(*target == Some(i), label)
                            .min_size(vec2(ui.available_width(), 34.))
                            .truncate(),
                    )
                    .on_hover_text(lib.db.games[other.members[0]].location())
                    .clicked()
                {
                    *target = Some(i);
                }
            }
        });
    if !found {
        ui.weak("No other titles match this search.");
    }
}

impl Manager {
    fn tools(&mut self, lib: &mut Library, ui: &mut Ui, busy: bool) -> bool {
        let multiple = lib.index.title(lib.selected).members.len() > 1;
        let mut close = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 34.;
            ui.spacing_mut().button_padding.x = if ui.available_width() < 700. { 8. } else { 12. };
            let check = ui
                .add_enabled(
                    multiple && !busy && lib.hashing.is_none(),
                    egui::Button::new("Check copies across sources…"),
                )
                .on_hover_text(
                    "Compare all locations, including connected SD and USB files and Assembly64 downloads.",
                )
                .on_disabled_hover_text(if multiple {
                    "Wait for the current operation to finish."
                } else {
                    "Only one location is listed."
                });
            if check.clicked() {
                self.checked = true;
                lib.check_title_copies();
            }
            if self.checked && lib.job.is_some() {
                ui.spinner();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = primary(ui, "Done");
                ui.add_space(4.);
                if ui
                    .add_enabled(
                        !busy && lib.index.titles.len() > 1,
                        egui::Button::new("Merge…"),
                    )
                    .on_hover_text("Move this whole title into another title")
                    .clicked()
                {
                    self.page = Page::Merge {
                        query: String::new(),
                        target: None,
                        focus: true,
                    };
                }
                if ui
                    .add_enabled(!busy && multiple, egui::Button::new("Split…"))
                    .on_hover_text("Give this file or disk set its own title")
                    .clicked()
                {
                    self.page = Page::Split;
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Rename…"))
                    .on_hover_text("Rename this title and all its versions")
                    .clicked()
                {
                    lib.game_dialog = Some(actions::GameDialog::Rename {
                        title: lib.index.title(lib.selected).name.clone(),
                        focus: true,
                    });
                    close = true;
                }
            });
        });
        close
    }

    pub(in crate::app::games) fn show(
        &mut self,
        lib: &mut Library,
        ui: &mut Ui,
        dirty: &mut bool,
    ) -> bool {
        let bounds = ui.ctx().content_rect();
        let width = if matches!(self.page, Page::Locations) {
            820.
        } else {
            600.
        };
        ui.set_width((bounds.width() - 72.).clamp(560., width));
        ui.set_max_height(bounds.height() - 52.);
        ui.spacing_mut().item_spacing.y = 12.;
        let info = summary(lib.index.title(lib.selected), &lib.db);
        if panels::title_header(ui, lib, "Manage versions", &info, &info) {
            return true;
        }
        let busy = lib.job.is_some() || lib.states.busy();
        let mut close = false;
        let mut cancel = false;
        match &mut self.page {
            Page::Locations => {
                locations(ui, lib, std::mem::take(&mut self.reveal));
                self.reveal = selection(ui, lib, dirty);
                if self.checked && lib.job.is_none() {
                    ui.small(&lib.status);
                }
                close = self.tools(lib, ui, busy);
            }
            Page::Split => {
                let game = &lib.db.games[lib.selected];
                ui.heading("Split into a separate title?");
                ui.label("Only this file or disk set will move to its own shelf entry. All files stay in place.");
                surface().inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.strong(lib.source_names.description(game));
                    location(ui, game);
                });
                if review_buttons(ui, "Split version", !busy, &mut cancel) {
                    lib.split_version();
                    *dirty = true;
                    close = true;
                }
            }
            Page::Merge {
                query,
                target,
                focus,
            } => {
                merge_search(ui, lib, query, target, std::mem::take(focus));
                if review_buttons(ui, "Merge titles", !busy && target.is_some(), &mut cancel)
                    && let Some(i) = *target
                {
                    lib.merge_title(i);
                    *dirty = true;
                    close = true;
                }
            }
        }
        if cancel {
            self.page = Page::Locations;
            self.reveal = true;
        }
        close
    }
}
