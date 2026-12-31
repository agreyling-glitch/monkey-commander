//! Assembly64 search, catalogue and release views.
use super::*;

const RATINGS: &[(&str, &str)] = &[
    ("7+", "rating:>=7"),
    ("8+", "rating:>=8"),
    ("9+", "rating:>=9"),
    ("10", "rating:10"),
];

pub(super) fn is_picture(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "PNG" | "JPG" | "JPEG" | "GIF" | "BMP" | "WEBP"
    )
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_uppercase()
}

fn option<'a>(options: &[(&str, &'a str)], index: usize) -> &'a str {
    options.get(index.wrapping_sub(1)).map_or("", |item| item.1)
}

fn catalogue_filter(
    ui: &mut Ui,
    id: &str,
    default: &str,
    choices: Option<&std::collections::BTreeMap<String, String>>,
    selected: &mut String,
    width: f32,
) {
    let label = if selected.is_empty() {
        default.to_owned()
    } else {
        choices
            .and_then(|items| items.get(selected))
            .cloned()
            .unwrap_or_else(|| catalogue::source_name(selected))
    };
    let enabled = choices.is_some_and(|items| !items.is_empty()) || !selected.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        let height = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 56.).clamp(96., 400.);
        egui::ComboBox::from_id_salt(id)
            .width(width)
            .height(height)
            .truncate()
            .selected_text(&label)
            .show_ui(ui, |ui| {
                // Keep longer lists readable within egui's default 400-point popup.
                if choices.is_some_and(|items| items.len() > 10) {
                    let spacing = ui.spacing_mut();
                    spacing.item_spacing.y = 2.;
                    spacing.button_padding.y = 3.;
                    spacing.interact_size.y = 25.;
                }
                ui.selectable_value(selected, String::new(), default);
                if let Some(items) = choices {
                    for (key, name) in items {
                        ui.selectable_value(selected, key.clone(), name);
                    }
                }
            })
            .response
            .on_hover_text(label);
    });
}

fn filter(
    ui: &mut Ui,
    id: &str,
    default: &str,
    items: &[(&str, &str)],
    index: &mut usize,
    width: f32,
) {
    let label = items
        .get(index.wrapping_sub(1))
        .map_or(default, |item| item.0);
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .truncate()
        .selected_text(label)
        .show_ui(ui, |ui| {
            ui.selectable_value(index, 0, default);
            for (i, (name, _)) in items.iter().enumerate() {
                ui.selectable_value(index, i + 1, *name);
            }
        });
}

fn icon(ui: &mut Ui, g: Glyph, color: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    icons::glyph(ui.painter(), r, g, color);
}

pub(super) fn rights_popup() -> Id {
    Id::unique("assembly64-sources-and-rights")
}

fn catalogue_credit(ui: &mut Ui) {
    icon(ui, Glyph::Cloud, BLUE(), 24.);
    if ui.available_width() >= 380. {
        ui.label(RichText::new(tr!("Каталог от", "Catalogue by")).color(TEXT_SOFT()));
    }
    ui.hyperlink_to(
        RichText::new("Assembly64").font(semibold(20.)),
        "https://hackerswithstyle.se/assembly/",
    );
    let info = ui.button(tr!("Источники и права", "Sources & rights"));
    egui::Popup::from_toggle_button_response(&info)
        .id(rights_popup())
        .show(|ui| {
            ui.set_width((ui.ctx().content_rect().width() - 48.).clamp(240., 360.));
            ui.label(tr!(
                "Независимый сервис Assembly64 предоставляет каталог и файлы. MonkeyTactics не размещает их у себя и не управляет ими.",
                "Assembly64 independently provides the catalogue and files. MonkeyTactics does not host or control them."
            ));
            ui.label(tr!(
                "В каталоге есть коллекции CSDb, GameBase64, HVSC, OneLoad64 и C64.com. В карточке релиза указаны источник и, если известна, группа выпуска. Она может отличаться от издателя.",
                "Collections include CSDb, GameBase64, HVSC, OneLoad64 and C64.com. Open a release to see its source and any credited group. The group may differ from the original publisher."
            ));
            ui.separator();
            ui.label(tr!(
                "Права на файлы принадлежат их правообладателям. Перед скачиванием, использованием или распространением файла убедитесь, что у вас есть на это разрешение.",
                "Rights remain with their owners. Check that you have permission to download, use or share each file."
            ));
        });
}

fn connection_tip() -> &'static str {
    tr!("Сначала подключитесь к Ultimate 64.", "Connect to your Ultimate 64 first.")
}

fn tool(ui: &mut Ui, g: Glyph, tip: &str, enabled: bool, primary: bool) -> bool {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new("")
            .min_size(vec2(30., 26.))
            .fill(if primary && enabled { BLUE() } else { TRACK() }),
    );
    let fill = if !enabled {
        GRAY
    } else if primary {
        on_accent(BLUE())
    } else {
        TEXT()
    };
    icons::glyph(
        ui.painter(),
        Rect::from_center_size(response.rect.center(), vec2(15., 15.)),
        g,
        fill,
    );
    response
        .on_hover_text(tip)
        .on_disabled_hover_text(tip)
        .clicked()
}

fn primary(ui: &mut Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .font(semibold(13.))
                .color(on_accent(BLUE())),
        )
        .fill(BLUE())
        .min_size(vec2(80., 30.)),
    )
    .clicked()
}

fn label(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(TEXT_SOFT()).size(12.)).truncate())
        .on_hover_text(text);
}

fn date(r: &Release) -> String {
    r.released
        .clone()
        .or_else(|| r.year.filter(|v| *v > 0).map(|v| v.to_string()))
        .unwrap_or_else(|| "—".into())
}
fn author(r: &Release) -> &str {
    r.group
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(r.handle.as_deref())
        .unwrap_or("—")
}

impl Browser {
    fn filters(&mut self, ui: &mut Ui, w: f32) {
        let c = &mut self.catalogue;
        catalogue_filter(
            ui,
            "repo",
            tr!("Все архивы", "Any source"),
            Some(&c.sources),
            &mut c.repo,
            w,
        );
        c.validate_category();
        catalogue_filter(
            ui,
            "types",
            tr!("Все типы", "All types"),
            c.groups.get(&c.repo),
            &mut c.category,
            w,
        );
        filter(
            ui,
            "ratings",
            tr!("Рейтинг", "Any rating"),
            RATINGS,
            &mut self.rating,
            w,
        );
        filter(
            ui,
            "period",
            tr!("Всё время", "Any time"),
            &[
                (tr!("За неделю", "Past week"), ""),
                (tr!("За месяц", "Past month"), ""),
            ],
            &mut self.period,
            w,
        );
        filter(
            ui,
            "sort",
            tr!("По умолчанию", "Default order"),
            &[
                (tr!("Новые", "Latest first"), ""),
                (tr!("Рейтинг", "Top rated"), ""),
                (tr!("Год", "Newest year"), ""),
            ],
            &mut self.sort,
            w,
        );
        if tool(
            ui,
            Glyph::Refresh,
            tr!("Сбросить фильтры", "Reset search"),
            true,
            false,
        ) {
            self.reset_filters();
        }
    }

    fn build_query(&self) -> String {
        let mut q = api::query(
            &self.term,
            &self.catalogue.repo,
            &self.catalogue.category,
            match self.sort {
                1 => "updated",
                2 => "rating",
                3 => "year",
                _ => "",
            },
        );
        for extra in [
            option(RATINGS, self.rating),
            match self.period {
                1 => "latest:1week",
                2 => "latest:1month",
                _ => "",
            },
        ] {
            if !extra.is_empty() {
                q.push(' ');
                q.push_str(extra);
            }
        }
        q
    }
    fn reset_filters(&mut self) {
        self.term.clear();
        self.catalogue.reset();
        self.rating = 0;
        self.period = 0;
        self.sort = 0;
    }
    fn select_file(&mut self, index: usize) {
        if self.file != index {
            self.preview.clear();
            self.disk = None;
            self.image = None;
            self.status.clear();
            self.file = index;
        }
    }
    fn visible(&self, i: usize) -> bool {
        !self.runnable || action_for(&self.entries[i], self.drive_b).is_some()
    }
}

impl MonkeyCommanderApp {
    fn toolbar(&mut self, ui: &mut Ui, b: &mut Browser, enter: bool) -> bool {
        let ctx = ui.ctx().clone();
        let mut editing = false;
        let mut search = false;
        let wide = ui.available_width() >= 1160.;
        ui.horizontal(|ui| {
            let width = (ui.available_width()
                - if wide {
                    972.
                } else if ui.available_width() > 740. {
                    320.
                } else {
                    239.
                })
            .max(100.);
            let input = ui.add_sized(
                [width, 31.],
                egui::TextEdit::singleline(&mut b.term).hint_text(tr!(
                    "Название или запрос AQL",
                    "Search Assembly64 by title or AQL"
                )),
            );
            if b.focus {
                input.request_focus();
                b.focus = false;
            }
            editing = input.has_focus() || input.lost_focus();
            if wide {
                b.filters(ui, 125.);
            }
            search = primary(ui, tr!("Найти", "Search")) || (enter && editing);
            if ui.button(tr!("Новые", "Latest")).clicked() {
                b.reset_filters();
                b.sort = 1;
                search = true;
            }
            let count = self.settings.assembly_favourites.len();
            let toggle = if ui.available_width() > 124. {
                ui.selectable_label(
                    b.favourites,
                    format!("{}  {count}", tr!("Избранное", "Favourites")),
                )
                .clicked()
            } else {
                tool(
                    ui,
                    Glyph::Star,
                    tr!("Избранное", "Favourites"),
                    true,
                    b.favourites,
                )
            };
            if toggle {
                b.favourites = !b.favourites;
                b.clear_files();
                b.status.clear();
            }
        });
        if !wide {
            ui.horizontal_wrapped(|ui| {
                let w = ((ui.available_width() - 92.) / 5.).clamp(85., 195.);
                b.filters(ui, w);
            });
        }
        let saved = &mut self.settings.assembly_searches;
        let mut changed = false;
        ui.horizontal(|ui| {
            let name = ui.add(
                egui::TextEdit::singleline(&mut b.save_name)
                    .desired_width(120.)
                    .hint_text(tr!("Имя поиска", "Search name")),
            );
            let naming = name.has_focus() || name.lost_focus();
            editing |= naming;
            let enabled = !b.save_name.trim().is_empty();
            if (ui
                .add_enabled(enabled, egui::Button::new(tr!("Сохранить", "Save search")))
                .clicked()
                || (enter && naming && enabled))
                && enabled
            {
                let name = b.save_name.trim().to_owned();
                let q = b.build_query();
                if let Some(item) = saved.iter_mut().find(|(n, _)| n == &name) {
                    item.1 = q;
                } else {
                    saved.push((name, q));
                }
                b.save_name.clear();
                changed = true;
            }
            if saved.is_empty() {
                label(
                    ui,
                    tr!(
                        "Пример AQL    year:1987 category:games",
                        "AQL example    year:1987 category:games"
                    ),
                );
            } else {
                let mut remove = None;
                egui::ScrollArea::horizontal()
                    .id_salt("saved-searches")
                    .max_height(30.)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (i, (name, q)) in saved.iter().enumerate() {
                                ui.push_id(i, |ui| {
                                    if ui.button(name).on_hover_text(q).clicked() {
                                        b.reset_filters();
                                        b.term = q.clone();
                                        search = true;
                                    }
                                    if tool(
                                        ui,
                                        Glyph::Close,
                                        tr!("Удалить поиск", "Remove saved search"),
                                        true,
                                        false,
                                    ) {
                                        remove = Some(i);
                                    }
                                });
                            }
                        });
                    });
                if let Some(i) = remove {
                    saved.remove(i);
                    changed = true;
                }
            }
        });
        if changed {
            self.save_settings();
        }
        if search {
            b.search(&ctx, b.build_query(), 0);
        }
        editing
    }

    fn catalogue(&self, ui: &mut Ui, b: &mut Browser, height: f32) {
        let ctx = ui.ctx().clone();
        let results = if b.favourites {
            &self.settings.assembly_favourites
        } else {
            &b.results
        };
        let mut page = None;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if b.favourites {
                    tr!("Избранное", "Favourites")
                } else if b.query.is_empty() {
                    tr!("Каталог", "Explore")
                } else {
                    tr!("Результаты", "Search results")
                })
                .font(semibold(17.)),
            );
            if !results.is_empty() {
                ui.label(RichText::new(format!("{}", results.len())).color(TEXT_SOFT()));
            }
            if !b.favourites && !b.query.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if tool(
                        ui,
                        Glyph::ArrowRight,
                        tr!("Далее", "Next page"),
                        results.len() == PAGE,
                        false,
                    ) {
                        page = Some(b.offset + PAGE);
                    }
                    ui.label(format!(
                        "{} {}",
                        tr!("Страница", "Page"),
                        b.offset / PAGE + 1
                    ));
                    if tool(
                        ui,
                        Glyph::ArrowLeft,
                        tr!("Назад", "Previous page"),
                        b.offset > 0,
                        false,
                    ) {
                        page = Some(b.offset.saturating_sub(PAGE));
                    }
                    label(ui, &b.query);
                });
            }
        });
        let list_h = (height - 38.).max(70.);
        let mut selection = None;
        if results.is_empty() {
            let mut shortcut = None;
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), list_h),
                Layout::top_down(Align::Center),
                |ui| {
                    ui.set_min_height(list_h);
                    ui.add_space((list_h * 0.5 - 62.).max(0.));
                    if b.favourites {
                        icon(ui, Glyph::Star, BLUE(), 30.);
                        ui.strong(tr!("Нет избранных релизов", "No favourites yet"));
                        ui.label(tr!(
                            "Откройте релиз и нажмите F7.",
                            "Open a release and press F7 to save it here."
                        ));
                    } else if b.pending.is_some() {
                        ui.spinner();
                    } else {
                        ui.label(
                            RichText::new(if b.query.is_empty() {
                                tr!("Коллекции C64", "Browse C64 collections")
                            } else {
                                tr!("Ничего не найдено", "No matching releases")
                            })
                            .font(semibold(19.)),
                        );
                        ui.add_space(8.);
                        let w = ((ui.available_width() - 30.) / 4.).min(180.);
                        ui.allocate_ui_with_layout(
                            vec2(4. * w + 3. * ui.spacing().item_spacing.x, 78.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                for (repo, glyph, color) in [
                                    ("csdb", Glyph::Game, BLUE()),
                                    ("hvsc", Glyph::Music, PURPLE),
                                    ("oneload", Glyph::Microchip, TEAL),
                                    ("gamebase", Glyph::Drive, ORANGE),
                                ] {
                                    if !b.catalogue.sources.is_empty()
                                        && !b.catalogue.sources.contains_key(repo)
                                    {
                                        continue;
                                    }
                                    let (rect, response) =
                                        ui.allocate_exact_size(vec2(w, 76.), Sense::click());
                                    ui.painter().rect_filled(
                                        rect,
                                        rad(8.),
                                        if response.hovered() {
                                            NAV_SEL()
                                        } else {
                                            HEADER_BG()
                                        },
                                    );
                                    icons::glyph(
                                        ui.painter(),
                                        Rect::from_center_size(
                                            rect.center() - vec2(0., 12.),
                                            vec2(26., 26.),
                                        ),
                                        glyph,
                                        color,
                                    );
                                    ui.painter().text(
                                        rect.center() + vec2(0., 16.),
                                        Align2::CENTER_CENTER,
                                        catalogue::source_name(repo),
                                        semibold(13.),
                                        TEXT(),
                                    );
                                    if response
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        shortcut = Some(repo);
                                    }
                                }
                            },
                        );
                    }
                },
            );
            if let Some(repo) = shortcut {
                b.reset_filters();
                b.catalogue.repo = repo.into();
                b.sort = 1;
                b.search(&ctx, b.build_query(), 0);
            }
            return;
        }
        let wide = ui.available_width() > 760.;
        let draw = |ui: &mut Ui, r: Option<&Release>| {
            let (rect, response) = ui.allocate_exact_size(
                vec2(ui.available_width(), 32.),
                if r.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if r.is_none() || response.hovered() {
                ui.painter().rect_filled(
                    rect,
                    4.,
                    if r.is_none() { inset_header_color() } else { NAV_SEL() },
                );
            }
            let cell = |start: f32, end: f32, s: &str, strong: bool| {
                let col = Rect::from_min_max(
                    rect.left_top() + vec2(rect.width() * start + 8., 0.),
                    rect.left_bottom() + vec2(rect.width() * end - 5., 0.),
                );
                ui.painter().with_clip_rect(col).text(
                    col.left_center(),
                    Align2::LEFT_CENTER,
                    s,
                    if strong { semibold(13.) } else { regular(12.) },
                    if strong { TEXT() } else { TEXT_SOFT() },
                );
            };
            let x = if wide { 0.39 } else { 0.45 };
            cell(
                0.,
                x,
                r.map_or(tr!("Название", "Release"), |r| r.name.as_str()),
                r.is_some(),
            );
            cell(
                x,
                0.65,
                &r.map_or_else(
                    || tr!("Источник", "Source").to_owned(),
                    |r| b.catalogue.source(r.category),
                ),
                false,
            );
            if wide {
                cell(0.65, 0.80, r.map_or(tr!("Группа", "Group"), author), false);
            }
            cell(
                if wide { 0.80 } else { 0.65 },
                if wide { 0.91 } else { 0.85 },
                &r.map_or_else(|| tr!("Дата", "Released").to_owned(), date),
                false,
            );
            cell(
                if wide { 0.91 } else { 0.85 },
                1.,
                &r.map_or_else(
                    || tr!("Рейтинг", "Rating").into(),
                    |r| {
                        r.rating
                            .filter(|v| *v > 0.)
                            .map_or("—".into(), |v| format!("{v}/10"))
                    },
                ),
                false,
            );
            if let Some(r) = r {
                return response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(&r.name)
                    .clicked();
            }
            false
        };
        inset_panel(ui, ui.available_width(), list_h, |ui| {
            draw(ui, None);
            egui::ScrollArea::vertical()
                .id_salt(("releases", b.favourites, &b.query, b.offset))
                .max_height(ui.available_height())
                .min_scrolled_height(0.)
                .auto_shrink([false, false])
                .show_rows(ui, 32., results.len(), |ui, range| {
                    for i in range {
                        if draw(ui, Some(&results[i])) {
                            selection = Some(i);
                        }
                    }
                });
        });
        if let Some(index) = selection {
            b.select(&ctx, index, results[index].clone());
        } else if let Some(offset) = page {
            b.search(&ctx, b.query.clone(), offset);
        }
    }

    fn release_view(
        &mut self,
        ui: &mut Ui,
        b: &mut Browser,
        r: Release,
        height: f32,
        target: Option<&remote::UltimateTarget>,
        keys: bool,
    ) {
        let ctx = ui.ctx().clone();
        let pressed = |key| keys && ctx.input(|i| i.key_pressed(key) && i.modifiers.is_none());
        let fav = self
            .settings
            .assembly_favourites
            .iter()
            .position(|f| f.same(&r));
        let mut mount_first = false;
        let mut back = false;
        let mut toggle = false;
        let y = ui.cursor().top();
        ui.horizontal(|ui| {
            back = ui.button(tr!("←  Назад", "←  Back")).clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle = tool(
                    ui,
                    Glyph::Star,
                    if fav.is_some() {
                        tr!("F7  Из избранного", "F7  Remove favourite")
                    } else {
                        tr!("F7  В избранное", "F7  Favourite")
                    },
                    true,
                    fav.is_some(),
                );
                let id = format!("{}   ·   ID {}", b.catalogue.source(r.category), r.id);
                let max = (ui.available_width() * 0.45).min(370.);
                ui.allocate_ui_with_layout(
                    vec2(max, 26.),
                    Layout::right_to_left(Align::Center),
                    |ui| label(ui, &id),
                );
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&r.name).font(semibold(18.))).truncate())
                        .on_hover_text(&r.name);
                });
            });
        });
        if back {
            b.clear_files();
            b.status.clear();
            return;
        }
        if toggle || pressed(Key::F7) {
            if let Some(i) = fav {
                self.settings.assembly_favourites.remove(i);
                if b.favourites {
                    b.clear_files();
                }
            } else {
                self.settings.assembly_favourites.push(r.clone());
            }
            self.save_settings();
            if b.selected.is_none() {
                return;
            }
        }
        ui.horizontal(|ui| {
            if let Some(v) = r.rating.filter(|v| *v > 0.) {
                if ui.available_width() >= 780. {
                    let (stars, _) = ui.allocate_exact_size(vec2(150., 15.), Sense::hover());
                    for index in 0..10 {
                        let rect = Rect::from_min_size(
                            stars.min + vec2(index as f32 * 15., 0.),
                            vec2(13., 13.),
                        );
                        icons::glyph(
                            ui.painter(),
                            rect,
                            Glyph::Star,
                            if (index as f64) < v.round() {
                                ORANGE
                            } else {
                                FIELD_BORDER()
                            },
                        );
                    }
                } else {
                    icon(ui, Glyph::Star, ORANGE, 15.);
                }
                ui.strong(format!("{v}/10"));
                ui.separator();
            }
            ui.label(RichText::new(date(&r)).color(TEXT_SOFT()));
            ui.separator();
            let mut credit = author(&r).to_owned();
            if let Some(handle) = r.handle.as_ref().filter(|h| !h.is_empty() && **h != credit) {
                credit.push_str("   ·   ");
                credit.push_str(handle);
            }
            label(ui, &credit);
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{}  {}", b.entries.len(), tr!("файлов", "files")));
            if let Some(file) = b.entries.get(b.file).filter(|f| action_for(f,false).is_some() && b.visible(b.file))
                && ui.button("Add to Game Library").on_hover_text(&file.path).clicked() {
                b.status = self.games.add_release(r.clone(),file.clone());
            }
            if let Some(file) = b.entries.get(b.file).filter(|_| b.visible(b.file))
                && games::delivery::playable(Path::new(&file.path))
                && ui.button("Copy to and play…").on_hover_text("Review this edition and copy it to a new Ultimate folder.").clicked()
            {
                match games::delivery::Panel::from_release(&self.ultimate_sessions, target, r.clone(), file.clone()) {
                    Ok(panel) => self.modal = Modal::Edition(Box::new(panel)),
                    Err(error) => b.status = error,
                }
            }
            if ui
                .selectable_value(&mut b.runnable, false, tr!("Все", "All"))
                .clicked()
            {
                b.status.clear();
            }
            if ui
                .selectable_value(&mut b.runnable, true, tr!("Запускаемые", "Runnable"))
                .clicked()
                && !b.entries.is_empty()
                && !b.visible(b.file)
            {
                b.select_file((0..b.entries.len()).find(|&i| b.visible(i)).unwrap_or(0));
            }
            if b.entries
                .iter()
                .any(|file| matches!(action_for(file, false), Some(MediaAction::Mount { .. })))
            {
                ui.separator();
                ui.label(tr!("Только чтение", "Read-only"));
                ui.selectable_value(&mut b.drive_b, false, tr!("Диск A", "Drive A"));
                ui.selectable_value(&mut b.drive_b, true, tr!("Диск B", "Drive B"));
            }
            if b.disk.is_none()
                && b.entries.get(b.file).is_some_and(|f| {
                    DiskFormat::for_path(Path::new(&f.path)) == Some(DiskFormat::D64)
                })
            {
                let button = egui::Button::new(tr!("Подключить и запустить", "Mount & Run"));
                let tip = if target.is_some() {
                    tr!(
                        "Подключить диск и запустить первую программу после сброса C64",
                        "Mount read-only and reset the C64 to run the first readable PRG"
                    )
                } else {
                    connection_tip()
                };
                mount_first = ui
                    .add_enabled(target.is_some(), button)
                    .on_hover_text(tip)
                    .on_disabled_hover_text(tip)
                    .clicked();
            }
            if b.entries.is_empty()
                && b.pending.is_none()
                && ui.button(tr!("Обновить", "Reload")).clicked()
            {
                if let Some(index) = b.selected {
                    b.select(&ctx, index, r.clone());
                }
            }
        });
        let h = (height - (ui.cursor().top() - y)).max(90.);
        let width = ui.available_width();
        let left = (width * 0.64).max(330.).min(width);
        let mut command = None;
        let mut run_slot = None;
        let mut chosen = None;
        let show_preview = width >= 540.;
        let rows_h = if show_preview { h } else { h * 0.55 };
        ui.horizontal_top(|ui| {
            let w = if show_preview { left } else { width };
            inset_panel(ui, w, rows_h, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("entries", &r.id, r.category, b.runnable))
                    .max_height(ui.available_height())
                    .min_scrolled_height(0.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if !b.entries.is_empty() && !(0..b.entries.len()).any(|i| b.visible(i)) {
                            ui.label(tr!("Нет запускаемых файлов", "No runnable files"));
                        }
                        for (i, f) in b.entries.iter().enumerate() {
                            if !b.visible(i) {
                                continue;
                            }
                            ui.push_id(i, |ui| {
                                let action = action_for(f, b.drive_b);
                                let (glyph, tip, color) = match action {
                                    Some(MediaAction::Mount { .. }) => (
                                        Glyph::Drive,
                                        tr!("Монтировать", "Mount on Ultimate"),
                                        BLUE(),
                                    ),
                                    Some(MediaAction::PlaySid | MediaAction::PlayMod) => {
                                        (Glyph::Music, tr!("Играть", "Play on Ultimate"), PURPLE)
                                    }
                                    Some(_) => (
                                        Glyph::Resume,
                                        tr!("Запустить", "Run on Ultimate"),
                                        if is_dark() {
                                            TEAL
                                        } else {
                                            Color32::from_rgb(4, 127, 99)
                                        },
                                    ),
                                    None => (
                                        Glyph::Resume,
                                        tr!("Только загрузка", "Download only"),
                                        TEXT_SOFT(),
                                    ),
                                };
                                let ext = extension(Path::new(&f.path));
                                egui::Frame::NONE
                                    .fill(if b.file == i { NAV_SEL() } else { Color32::TRANSPARENT })
                                    .corner_radius(5.)
                                    .inner_margin(5.)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let width = (ui.available_width() - 116.).max(60.);
                                            let (rect, response) = ui.allocate_exact_size(
                                                vec2(width, 29.),
                                                Sense::click(),
                                            );
                                            let right = rect.right();
                                            let p = ui.painter();
                                            let end = if width > 265. {
                                                right - 125.
                                            } else {
                                                right - 5.
                                            };
                                            if width > 265. {
                                                p.text(
                                                    pos2(right - 6., rect.center().y),
                                                    Align2::RIGHT_CENTER,
                                                    format_size(f.size),
                                                    regular(12.),
                                                    TEXT_SOFT(),
                                                );
                                                p.text(
                                                    pos2(right - 118., rect.center().y),
                                                    Align2::LEFT_CENTER,
                                                    ext.chars().take(5).collect::<String>(),
                                                    semibold(11.),
                                                    color,
                                                );
                                            }
                                            let offset = if width > 200. { 36. } else { 4. };
                                            if width > 200. {
                                                p.text(
                                                    rect.left_center() + vec2(5., 0.),
                                                    Align2::LEFT_CENTER,
                                                    format!("{:02}", i + 1),
                                                    mono(11.),
                                                    TEXT_SOFT(),
                                                );
                                            }
                                            let name = Rect::from_min_max(
                                                rect.left_top() + vec2(offset, 0.),
                                                pos2(end, rect.bottom()),
                                            );
                                            p.with_clip_rect(name).text(
                                                name.left_center(),
                                                Align2::LEFT_CENTER,
                                                &f.path,
                                                regular(13.),
                                                if response.hovered() { BLUE() } else { TEXT() },
                                            );
                                            if response
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(&f.path)
                                                .clicked()
                                            {
                                                chosen = Some(i);
                                            }
                                            if tool(
                                                ui,
                                                Glyph::Eye,
                                                tr!("F3  Просмотр", "F3  Preview"),
                                                true,
                                                false,
                                            ) {
                                                command = Some((i, Key::F3));
                                            }
                                            if tool(
                                                ui,
                                                Glyph::Download,
                                                tr!("F5  Скачать", "F5  Download"),
                                                true,
                                                false,
                                            ) {
                                                command = Some((i, Key::F5));
                                            }
                                            let tip = if target.is_none() && action.is_some() {
                                                connection_tip()
                                            } else {
                                                tip
                                            };
                                            if tool(
                                                ui,
                                                glyph,
                                                tip,
                                                target.is_some() && action.is_some(),
                                                true,
                                            ) {
                                                command = Some((i, Key::Enter));
                                            }
                                        });
                                    });
                            });
                        }
                    });
            });
            if show_preview {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        run_slot = preview_panel(ui, b, h, &mut command, target.is_some());
                    },
                );
            }
        });
        if !show_preview {
            run_slot = preview_panel(ui, b, h * 0.45, &mut command, target.is_some());
        }
        if let Some(index) = chosen {
            b.select_file(index);
        }
        if b.pending.is_some() {
            return;
        }
        if let (Some(target), Some(file)) = (target, b.entries.get(b.file)) {
            let drive = if b.drive_b { Drive::B } else { Drive::A };
            if let (Some(slot), Some(disk), Ok(name)) = (run_slot, &b.disk, file.basename()) {
                self.launch_d64(
                    &ctx,
                    target.clone(),
                    drive,
                    name.into(),
                    disk.bytes.clone(),
                    Some(slot),
                );
                return;
            }
            if mount_first {
                b.fetch(
                    &ctx,
                    r,
                    file.clone(),
                    Intent::MountRun(target.clone(), drive),
                );
                return;
            }
        }
        if command.is_none() && b.file < b.entries.len() && b.visible(b.file) {
            command = [Key::F3, Key::F5, Key::Enter]
                .into_iter()
                .find(|&k| pressed(k))
                .map(|k| (b.file, k));
        }
        if let Some((index, key)) = command {
            b.select_file(index);
            let file = b.entries[index].clone();
            match key {
                Key::F3 if !b.preview.is_empty() || b.image.is_some() || b.disk.is_some() => {
                    b.preview.clear();
                    b.disk = None;
                    b.image = None;
                }
                Key::F3 => b.fetch(&ctx, r, file, Intent::Preview),
                Key::F5 if b.folder.as_os_str().is_empty() => {
                    b.choose_folder(&ctx, self.hwnd, Some((r, file)))
                }
                Key::F5 => b.fetch(&ctx, r, file, Intent::Save(b.folder.clone())),
                Key::Enter => {
                    if let (Some(action), Some(target)) = (action_for(&file, b.drive_b), target) {
                        b.fetch(&ctx, r, file, Intent::Send(target.clone(), action));
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn assembly_window(
        &mut self,
        ctx: &egui::Context,
        b: &mut Browser,
        enter: bool,
    ) -> bool {
        let screen = ctx.content_rect();
        let targets = self.ultimate_targets(None);
        if b.target >= targets.len() {
            b.target = 0;
        }
        let width = (screen.width() - 64.).clamp(330., 1320.);
        let mut close = false;
        dialog_with(ctx, "assembly64", width, 14., 14., false, |ui| {
            ui.spacing_mut().button_padding = vec2(9., 5.);
            ui.spacing_mut().item_spacing = vec2(6., 5.);
            ui.spacing_mut().interact_size = vec2(24., 26.);
            let top = ui.cursor().top();
            let split_header = width < 640.;
            if split_header {
                ui.horizontal(catalogue_credit);
            }
            ui.horizontal(|ui| {
                if !split_header {
                    catalogue_credit(ui);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = tool(
                        ui,
                        Glyph::Close,
                        tr!("Закрыть (Esc)", "Close (Esc)"),
                        true,
                        false,
                    );
                    ui.add_enabled_ui(b.pending.is_none(), |ui| {
                        if let Some(target) = targets.get(b.target) {
                            egui::ComboBox::from_id_salt("ultimate")
                                .width(205.)
                                .truncate()
                                .selected_text(ultimate::target_label(target))
                                .show_ui(ui, |ui| {
                                    for (i, t) in targets.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut b.target,
                                            i,
                                            ultimate::target_label(t),
                                        );
                                    }
                                });
                        } else {
                            let title = if width > 520. {
                                tr!("Ultimate не подключён", "Ultimate disconnected")
                            } else {
                                tr!("Подключить", "Connect")
                            };
                            if ui.link(title)
                                .on_hover_text(tr!("Подключиться к Ultimate 64", "Connect to Ultimate 64"))
                                .clicked()
                            {
                                b.connection = Some(self.assembly_connection());
                            }
                        }
                    });
                    ui.colored_label(if targets.is_empty() { GRAY } else { GREEN }, "●");
                });
            });
            ui.separator();
            ui.add_enabled_ui(b.pending.is_none(), |ui| {
                let editing = self.toolbar(ui, b, enter);
                ui.separator();
                let body_top = ui.cursor().top();
                let height = ((screen.height() - 134.).min(810.) - (body_top - top)).max(154.);
                let results = if b.favourites {
                    &self.settings.assembly_favourites
                } else {
                    &b.results
                };
                if let Some(r) = b.selected.and_then(|i| results.get(i)).cloned() {
                    let keys = !editing
                        && ctx.memory(|m| m.focused().is_none())
                        && !egui::Popup::is_any_open(ctx)
                        && ui.is_enabled();
                    self.release_view(ui, b, r, height, targets.get(b.target), keys);
                } else {
                    self.catalogue(ui, b, height);
                }
                ui.add_space((body_top + height - ui.cursor().top()).max(0.));
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .button(tr!("Папка загрузки…", "Download folder…"))
                        .clicked()
                    {
                        b.choose_folder(ctx, self.hwnd, None);
                    }
                    label(ui, &b.folder.display().to_string());
                });
            });
            ui.horizontal(|ui| {
                if b.catalogue.loading() {
                    ui.spinner()
                        .on_hover_text(tr!("Загрузка фильтров…", "Loading sources and types…"));
                } else if let Some(error) = &b.catalogue.error {
                    let message = if b.catalogue.sources.is_empty() {
                        tr!("Фильтры недоступны", "Filters unavailable")
                    } else {
                        tr!("Предыдущие фильтры", "Using previous filters")
                    };
                    ui.colored_label(ORANGE, message).on_hover_text(error);
                    if ui.button(tr!("Повторить", "Retry")).clicked() {
                        b.catalogue.refresh(ctx);
                    }
                    ui.separator();
                }
                if b.pending.is_some() {
                    ui.spinner();
                    if ui.button(tr!("Отмена", "Cancel")).clicked() { b.finish_request(); }
                    let message = if b.picker.is_some() {
                        tr!("Выбор папки…","Choosing download folder…")
                    } else {
                        tr!("Загрузка…","Loading from Assembly64…")
                    };
                    label(ui,message);
                } else if !b.status.is_empty() {
                    let text = RichText::new(&b.status).color(if b.error { RED } else { TEXT() });
                    ui.add(egui::Label::new(text).truncate()).on_hover_text(&b.status);
                } else if b.selected.is_some() {
                    let keys = tr!(
                        "F3  Просмотр     F5  Скачать     F7  Избранное     Enter  Запуск",
                        "F3  Preview      F5  Download      F7  Favourite      Enter  Run / Play / Mount"
                    );
                    label(ui,keys);
                } else {
                    label(ui,tr!("Выберите релиз для просмотра файлов.","Select a release to browse its files."));
                }
            });
        });
        if close {
            b.finish_request();
        }
        !close
    }
}

fn preview_panel(
    ui: &mut Ui,
    b: &mut Browser,
    h: f32,
    command: &mut Option<(usize, Key)>,
    connected: bool,
) -> Option<usize> {
    let mut run = None;
    let w = (ui.available_width() - 24.).max(70.);
    egui::Frame::NONE
        .fill(INPUT_BG())
        .stroke(Stroke::new(1., BORDER()))
        .corner_radius(7.)
        .inner_margin(10.)
        .show(ui, |ui| {
            ui.set_width(w);
            ui.set_min_height((h - 22.).max(25.));
            let Some(file) = b.entries.get(b.file).filter(|_| b.visible(b.file)) else {
                return;
            };
            let path = Path::new(&file.path);
            let area = (h - 60.).max(24.);
            ui.horizontal(|ui| {
                icon(ui, Glyph::Eye, BLUE(), 16.);
                label(ui, &file.path);
            });
            if let Some(disk) = &mut b.disk {
                run = disk.show(ui, area, connected);
            } else if let Some(image) = &b.image {
                let size = image.size_vec2();
                let scale = (w / size.x).min(area / size.y);
                let (r, _) = ui.allocate_exact_size(vec2(w, area), Sense::hover());
                ui.painter().image(
                    image.id(),
                    Rect::from_center_size(r.center(), size * scale),
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else if !b.preview.is_empty() {
                egui::ScrollArea::both()
                    .id_salt(("assembly-preview", b.file, &file.path))
                    .max_width(w)
                    .max_height(area)
                    .show(ui, |ui| {
                        ui.monospace(&b.preview);
                    });
            } else {
                let (rect, response) = ui.allocate_exact_size(vec2(w, area), Sense::click());
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *command = Some((b.file, Key::F3));
                }
                let p = ui.painter().with_clip_rect(rect);
                let glyph = match action_for(file, false) {
                    Some(MediaAction::PlaySid | MediaAction::PlayMod) => Glyph::Music,
                    Some(MediaAction::Mount { .. }) => Glyph::Drive,
                    Some(_) => Glyph::Game,
                    None if is_picture(path) => Glyph::Image,
                    None => Glyph::Document,
                };
                if area > 105. {
                    icons::glyph(
                        &p,
                        Rect::from_center_size(rect.center() - vec2(0., 27.), vec2(42., 42.)),
                        glyph,
                        BLUE(),
                    );
                }
                let center = rect.center() + vec2(0., if area > 105. { 14. } else { -9. });
                p.text(
                    center,
                    Align2::CENTER_CENTER,
                    format!("{}  ·  {}", extension(path), format_size(file.size)),
                    semibold(13.),
                    TEXT(),
                );
                p.text(
                    center + vec2(0., 21.),
                    Align2::CENTER_CENTER,
                    tr!("F3  Просмотр", "F3  Preview file"),
                    regular(12.),
                    TEXT_SOFT(),
                );
            }
        });
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_credit_links_to_assembly64_and_explains_rights_in_place() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(390., 480.));
        let frame = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
                |ui| { ui.horizontal(catalogue_credit); },
            );
            out.textures_delta.clear();
            out
        };
        let click = |name: &str| {
            let pos = frame(vec![]).shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == name => Some(t.visual_bounding_rect().center()),
                _ => None,
            }).unwrap();
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            let _ = frame(vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(vec![button(false)])
        };
        let visit = click("Assembly64");
        assert!(visit.platform_output.commands.iter().any(|cmd| matches!(cmd,
            egui::OutputCommand::OpenUrl(link) if link.url == "https://hackerswithstyle.se/assembly/"
        )));
        let _ = click(tr!("Источники и права", "Sources & rights"));
        assert!(egui::Popup::is_id_open(&ctx, rights_popup()));
        let _ = frame(vec![]);
        let out = frame(vec![]);
        for keyword in ["MonkeyTactics", "GameBase64", tr!("разрешение", "permission")] {
            assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.job.text.contains(keyword)
                    && screen.contains_rect(t.visual_bounding_rect())
            )), "{keyword}");
        }
    }

    #[test]
    fn saved_query_replays_filters_without_adding_duplicate_terms() {
        let mut b = Browser {
            rating: 2,
            period: 2,
            sort: 2,
            ..Default::default()
        };
        b.catalogue.repo = "csdb".into();
        b.catalogue.category = "demos".into();
        let query = b.build_query();
        assert_eq!(
            query,
            "repo:csdb category:demos sort:rating order:desc rating:>=8 latest:1month"
        );
        b.reset_filters();
        b.term = query.clone();
        assert_eq!(b.build_query(), query);
    }

    #[test]
    fn runnable_filter_keeps_file_indices_and_clears_unrelated_previews() {
        let mut b = Browser {
            runnable: true,
            preview: "readme".into(),
            ..Default::default()
        };
        for name in ["readme.txt", "game.prg", "art.png", "disk.d64"] {
            b.entries.push(File {
                id: 0,
                path: name.into(),
                size: 1,
            });
        }
        assert_eq!(
            (0..4).filter(|i| b.visible(*i)).collect::<Vec<_>>(),
            vec![1, 3]
        );
        b.select_file(3);
        assert!(b.preview.is_empty());
        assert_eq!(b.entries[b.file].path, "disk.d64");
    }

    #[test]
    fn image_preview_decodes_real_pixels_and_rejects_bad_files() {
        let path = Path::new("screen.PNG");
        assert!(is_picture(path));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(320, 200)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        assert_eq!(picture(path, png.into_inner()).unwrap().size, [320, 200]);
        assert!(picture(path, vec![1, 2, 3]).is_err());
    }
}

#[cfg(test)]
#[test]
fn disconnected_play_shows_connection_tip_on_hover() {
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let mut visible = false;
    for frame in 0..12 {
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(frame as f64 * 0.15),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(500., 200.))),
                events: if frame == 1 {
                    vec![egui::Event::PointerMoved(pos2(15., 13.))]
                } else {
                    Vec::new()
                },
                ..Default::default()
            },
            |ui| {
                assert!(!tool(ui, Glyph::Resume, connection_tip(), false, true));
            },
        );
        out.textures_delta.clear();
        visible |= out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == connection_tip())
        });
    }
    assert!(visible, "disabled Play should explain how to connect");
}
