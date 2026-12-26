//! A draft belongs to the whole title. Searching and previewing an edition
//! never changes the shelf until Save details is pressed.
use super::*;
use providers::Asset;

#[cfg(test)]
mod tests;

fn section(ui: &mut Ui, icon: Glyph, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(19., 19.), Sense::hover());
    icons::glyph(ui.painter(), r, icon, BLUE());
    ui.label(RichText::new(text).font(semibold(17.)));
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(13.)).color(TEXT_SOFT()));
}

impl Editor {
    fn header(&mut self, ui: &mut Ui) -> bool {
        ui.horizontal(|ui| {
            let width = ui.available_width();
            ui.vertical(|ui| {
                ui.set_width(width * 0.5);
                ui.spacing_mut().item_spacing.y = 3.;
                ui.label(
                    RichText::new("Game details")
                        .font(semibold(14.))
                        .color(BLUE()),
                );
                ui.add(egui::Label::new(RichText::new(&self.name).font(semibold(24.))).truncate())
                    .on_hover_text(&self.name);
            });
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 48.).max(160.));
                ui.spacing_mut().item_spacing.y = 3.;
                caption(ui, "Find a match");
                let mut clear = false;
                let id = ui.make_persistent_id("match-search");
                let (out, _) = jb_field(
                    ui,
                    id,
                    &mut self.search,
                    "Search artwork and Wikidata",
                    Glyph::Search,
                    regular(14.),
                    &[],
                    |ui| {
                        clear = icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Clear search").clicked();
                    },
                );
                if clear {
                    self.search.clear();
                    out.response.request_focus();
                }
                if out.response.changed() || clear {
                    self.page = 0;
                    // Avoid requesting unrelated images between keystrokes.
                    self.search_ready = ui.input(|i| i.time) + 0.25;
                }
            });
            icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Close without saving").clicked()
        })
        .inner
    }

    fn information(&mut self, ui: &mut Ui, cat: &Catalog, query: &str) {
        ui.horizontal(|ui| {
            section(ui, Glyph::Book, "Game information");
        });
        ui.add_space(3.);
        caption(ui, "Wikidata match");
        let current = if self.details.title.is_empty() {
            "Manual entry"
        } else {
            &self.details.title
        };
        let w = ui.available_width();
        let selected = elide_with_suffix(ui.painter(), current, &regular(14.), w - 50., "…");
        egui::ComboBox::from_id_salt("choose-info")
            .width(w)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui.button("Clear details").clicked() {
                    self.details = Details::default();
                    self.modified = true;
                    ui.close();
                }
                for d in cat
                    .info
                    .iter()
                    .filter(|d| key(&d.title).contains(query))
                    .take(80)
                {
                    let label = [&d.title, &d.year, &d.publisher, &d.id]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" · ");
                    if ui
                        .add(egui::Button::selectable(self.details.id == d.id, &label).truncate())
                        .on_hover_text(&label)
                        .clicked()
                    {
                        self.details = d.clone();
                        self.modified = true;
                        ui.close();
                    }
                }
            });
        fn field(ui: &mut Ui, label: &str, value: &mut String) -> bool {
            caption(ui, label);
            ui.add(
                egui::TextEdit::singleline(value)
                    .desired_width(f32::INFINITY)
                    .char_limit(130),
            )
            .changed()
        }
        ui.add_space(2.);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width((w * 0.26).min(94.));
                self.modified |= field(ui, "Year", &mut self.details.year);
            });
            ui.vertical(|ui| {
                self.modified |= field(ui, "Genre", &mut self.details.genre);
            });
        });
        self.modified |= field(ui, "Publisher", &mut self.details.publisher);
        self.modified |= field(ui, "Developer", &mut self.details.developer);
        caption(ui, "Description");
        egui::Frame::new()
            .fill(ui.visuals().text_edit_bg_color())
            .corner_radius(5.)
            .inner_margin(7)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("game-description")
                    .max_height(135.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.modified |= ui
                            .add(
                                egui::TextEdit::multiline(&mut self.details.description)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(7)
                                    .char_limit(3000)
                                    .frame(egui::Frame::NONE),
                            )
                            .changed();
                    });
            });
    }

    fn footer(&mut self, ui: &mut Ui, cat: &Catalog) -> (bool, bool) {
        ui.horizontal(|ui| {
            if ui
                .button("Reset")
                .on_hover_text("Return to automatic artwork and details when saved")
                .clicked()
            {
                self.choice = Correction::default();
                self.details = cat.lookup(&self.name, None).info.unwrap_or_default();
                self.modified = false;
                self.use_online = false;
                self.search.clone_from(&self.name);
                self.search_ready = 0.;
                self.page = 0;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save = ui
                    .add(
                        egui::Button::new(
                            RichText::new("Save details")
                                .font(semibold(14.))
                                .color(on_accent(BLUE())),
                        )
                        .fill(BLUE())
                        .min_size(vec2(125., 35.)),
                    )
                    .clicked();
                let cancel = ui
                    .add(egui::Button::new("Cancel").min_size(vec2(90., 35.)))
                    .clicked();
                (save, cancel)
            })
            .inner
        })
        .inner
    }
}

impl Library {
    pub(in crate::app::games) fn edit_metadata(&mut self, ui: &mut Ui) {
        let Some(mut edit) = self.metadata.editor.take() else {
            return;
        };
        let modal = egui::Modal::new(Id::unique("game-metadata-editor"))
            .frame(egui::Frame::popup(ui.style()).inner_margin(18))
            .show(ui.ctx(), |ui| {
                let bounds = ui.ctx().content_rect();
                ui.set_width((bounds.width() - 72.).clamp(560., 860.));
                ui.spacing_mut().item_spacing = vec2(12., 11.);
                let close = edit.header(ui);
                ui.separator();
                let query = key(&edit.search);
                egui::ScrollArea::vertical()
                    .id_salt(("details", &edit.id))
                    .max_height((bounds.height() - 215.).max(160.))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(24., 7.);
                        ui.columns(2, |cols| {
                            for col in cols.iter_mut() {
                                col.spacing_mut().item_spacing.x = 8.;
                            }
                            edit.gallery(&mut cols[0], self, &query);
                            edit.information(&mut cols[1], &self.metadata.catalog, &query);
                        });
                    });
                ui.separator();
                let (save, cancel) = edit.footer(ui, &self.metadata.catalog);
                (save, close || cancel)
            });
        let (save, close) = modal.inner;
        if save {
            if edit.modified {
                edit.choice.info = Some(edit.details);
            }
            if edit.use_online
                && let Some(title) = self.index.titles.iter().find(|t| t.key == edit.id)
            {
                self.db.set_local_cover(title, None);
            }
            if edit.choice.art.is_none() && edit.choice.info.is_none() {
                self.db.corrections.remove(&edit.id);
            } else {
                self.db.corrections.insert(edit.id, edit.choice);
            }
            self.metadata.shot = None;
            self.save();
        } else if !close && !modal.should_close() {
            self.metadata.editor = Some(edit);
        }
    }
}

const PER_PAGE: usize = 3;

// Only schedule pictures that are on screen. The shelf and editor share a
// single background loader, decoded textures, offline policy and failure cache.
fn picture(ui: &Ui, lib: &mut Library, rect: Rect, asset: Asset, large: bool) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let (path, stem, shot) = asset;
    let p = ui.painter();
    match lib.covers.get(&path) {
        Some(Some(tex)) => {
            let size = tex.size_vec2();
            let sz = size * (rect.width() / size.x).min(rect.height() / size.y);
            p.image(
                tex.id(),
                Rect::from_center_size(rect.center(), sz),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        Some(None) => {
            let label = if lib.db.offline && !stem.is_empty() {
                "Not cached"
            } else {
                "Unavailable"
            };
            icons::glyph(
                p,
                Rect::from_center_size(rect.center() - vec2(0., 9.), vec2(24., 24.)),
                Glyph::Image,
                TEXT_SOFT(),
            );
            p.text(
                rect.center() + vec2(0., 15.),
                Align2::CENTER_CENTER,
                label,
                regular(12.),
                TEXT_SOFT(),
            );
            if large && (!lib.db.offline || stem.is_empty()) {
                let r = Rect::from_center_size(rect.center() + vec2(0., 53.), vec2(72., 29.));
                if ui
                    .interact(r, ui.scope_id().with("retry"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    lib.covers.remove(&path);
                    ui.ctx().request_repaint();
                }
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Retry",
                    semibold(14.),
                    BLUE(),
                );
            }
        }
        None => {
            lib.request_cover(ui.ctx(), path, stem, shot);
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Loading…",
                regular(12.),
                TEXT_SOFT(),
            );
        }
    }
}

fn tile(ui: &mut Ui, lib: &mut Library, w: f32, stem: &str, selected: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 121.), Sense::click());
    let asset = lib.metadata.stem_asset(stem, false);
    let shot = asset.2;
    let kind = if shot { "Screenshot only" } else { "Cover" };
    let label = format!("{stem} · {kind}");
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &label));
    let p = ui.painter();
    let active = selected || resp.hovered() || resp.has_focus();
    p.rect_filled(
        r,
        7.,
        if selected {
            BLUE_SOFT()
        } else if active {
            HOVER()
        } else {
            NAV_BG()
        },
    );
    p.rect_stroke(
        r,
        7.,
        Stroke::new(
            if selected { 2. } else { 1. },
            if active { BLUE() } else { BORDER() },
        ),
        egui::StrokeKind::Inside,
    );
    let mut art = r.shrink(6.);
    let wide = w > 235.;
    if wide {
        art.max.x = art.min.x + 96.;
    } else {
        art.max.y -= 32.;
    }
    picture(ui, lib, art, asset, false);
    if selected {
        let c = r.right_top() + vec2(-15., 15.);
        p.circle_filled(c, 10., BLUE());
        icons::glyph(
            p,
            Rect::from_center_size(c, vec2(13., 13.)),
            Glyph::Check,
            on_accent(BLUE()),
        );
    }
    let title = stem_title(stem);
    let region = stem[title.len()..]
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .replace(") (", " · ");
    if wide {
        let text_width = w - 146.;
        let x = r.left() + 113.;
        let title = elide_with_suffix(p, title, &semibold(15.), text_width, "…");
        let region = elide_with_suffix(p, &region, &regular(13.), text_width, "…");
        p.text(
            pos2(x, r.center().y - 24.),
            Align2::LEFT_CENTER,
            title,
            semibold(15.),
            TEXT(),
        );
        p.text(
            pos2(x, r.center().y - 1.),
            Align2::LEFT_CENTER,
            region,
            regular(13.),
            TEXT_SOFT(),
        );
        let action = match (selected, shot) {
            (true, _) => "Selected",
            (_, true) => "Use screenshot",
            _ => "Use cover",
        };
        p.text(
            pos2(x, r.center().y + 26.),
            Align2::LEFT_CENTER,
            action,
            semibold(13.),
            BLUE(),
        );
    } else {
        for (text, y, font, color) in [
            (
                title,
                28.,
                semibold(12.),
                if selected { BLUE() } else { TEXT() },
            ),
            (
                if shot || region.is_empty() {
                    kind
                } else {
                    region.as_str()
                },
                13.,
                regular(11.),
                TEXT_SOFT(),
            ),
        ] {
            let text = elide_with_suffix(p, text, &font, w - 12., "…");
            p.text(
                r.center_bottom() - vec2(0., y),
                Align2::CENTER_CENTER,
                text,
                font,
                color,
            );
        }
    }
    resp.on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl Editor {
    fn preview(&self, ui: &mut Ui, lib: &mut Library, local: Option<&PathBuf>, height: f32) {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 9., NAV_BG());
        p.rect_stroke(r, 9., Stroke::new(1., BORDER()), egui::StrokeKind::Inside);
        let selection = self.choice.art.as_deref();
        let local = local.filter(|_| !self.use_online && selection.is_none_or(str::is_empty));
        let mut picture_area = r.shrink(10.);
        picture_area.max.y -= 22.;
        let (asset, label) = if let Some(path) = local {
            (
                Some((path.clone(), String::new(), false)),
                "Local cover".to_owned(),
            )
        } else if let Some(stem) = selection.filter(|s| !s.is_empty()) {
            (Some(lib.metadata.stem_asset(stem, false)), stem.to_owned())
        } else {
            let cat = &lib.metadata.catalog;
            let matched = cat
                .images
                .get(&key(&self.name))
                .map(|i| cat.art[*i].stem.as_str());
            let automatic =
                lib.metadata
                    .choose_asset(&lib.db, &self.id, false, (matched, selection), |p| {
                        !matches!(lib.covers.get(p), Some(None))
                    });
            let label = match &automatic {
                Some((_, stem, _)) if stem.is_empty() || stem.starts_with("https://gb64.com/") => {
                    "GameBase64".to_owned()
                }
                Some((_, stem, _)) if stem.starts_with("https://csdb.dk/") => {
                    "CSDb screenshot".to_owned()
                }
                Some((_, stem, _)) => stem.clone(),
                None if selection.is_some() => "No online artwork".to_owned(),
                None if lib.db.offline => "No cached match".to_owned(),
                None => "No automatic match".to_owned(),
            };
            (automatic, label)
        };
        if let Some(asset) = asset {
            picture(ui, lib, picture_area, asset, true);
        } else {
            icons::glyph(
                p,
                Rect::from_center_size(picture_area.center(), vec2(60., 60.)),
                Glyph::Image,
                TEXT_SOFT(),
            );
        }
        let short = elide_with_suffix(p, &label, &semibold(13.), r.width() - 22., "…");
        p.text(
            r.center_bottom() - vec2(0., 16.),
            Align2::CENTER_CENTER,
            short,
            semibold(13.),
            TEXT(),
        );
        resp.on_hover_text(label);
    }

    fn gallery(&mut self, ui: &mut Ui, lib: &mut Library, query: &str) {
        ui.horizontal(|ui| {
            section(ui, Glyph::Image, "Artwork");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.selectable_value(&mut self.choice.art, Some(String::new()), "None")
                    .on_hover_text("No online artwork");
                ui.selectable_value(&mut self.choice.art, None, "Automatic")
                    .on_hover_text("Follow your artwork preferences");
            });
        });
        let local = lib
            .index
            .titles
            .iter()
            .find(|t| t.key == self.id)
            .and_then(|t| t.art.clone());
        self.preview(
            ui,
            lib,
            local.as_ref(),
            if local.is_some() { 210. } else { 246. },
        );
        if let Some(path) = local {
            ui.checkbox(&mut self.use_online, "Replace local cover link on save")
                .on_hover_text(format!(
                    "Otherwise this local picture stays on the shelf. The file is kept.\n{}",
                    path.display()
                ));
        }

        let wait = self.search_ready - ui.input(|i| i.time);
        if wait > 0. {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        let matches: Vec<_> = lib
            .metadata
            .catalog
            .art_keys
            .iter()
            .enumerate()
            .filter_map(|(i, k)| k.contains(query).then_some(i))
            .collect();
        let pages = matches.len().div_ceil(PER_PAGE);
        self.page = self.page.min(pages.saturating_sub(1));
        ui.horizontal(|ui| {
            ui.set_min_height(28.);
            let n = matches.len();
            caption(
                ui,
                &format!("{n} artwork {}", if n == 1 { "match" } else { "matches" }),
            );
            if pages > 1 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let next = self.page + 1 < pages;
                    if ui
                        .add_enabled_ui(next, |ui| {
                            icon_btn(ui, Glyph::ArrowRight, TEXT(), "Next matches")
                        })
                        .inner
                        .clicked()
                    {
                        self.page += 1;
                    }
                    ui.small(format!("{} / {pages}", self.page + 1));
                    if ui
                        .add_enabled_ui(self.page > 0, |ui| {
                            icon_btn(ui, Glyph::ArrowLeft, TEXT(), "Previous matches")
                        })
                        .inner
                        .clicked()
                    {
                        self.page -= 1;
                    }
                });
            }
        });
        let visible = &matches[self.page * PER_PAGE..];
        let n = visible.len().clamp(1, PER_PAGE) as f32;
        let w = (ui.available_width() - (n - 1.) * ui.spacing().item_spacing.x) / n;
        if matches.is_empty() {
            ui.label(if lib.metadata.worker.is_some() {
                "Loading artwork catalogue…"
            } else if lib.metadata.catalog.art.is_empty() && lib.db.offline {
                "No cached catalogue. Turn off cached-only mode to download it."
            } else {
                "Try a shorter name or another spelling in Find a match."
            });
        } else {
            ui.horizontal(|ui| {
                for &i in visible.iter().take(PER_PAGE) {
                    let stem = lib.metadata.catalog.art[i].stem.clone();
                    if ui
                        .push_id(&stem, |ui| {
                            tile(ui, lib, w, &stem, self.choice.art.as_ref() == Some(&stem))
                        })
                        .inner
                    {
                        self.choice.art = Some(stem);
                    }
                }
            });
        }
    }
}
