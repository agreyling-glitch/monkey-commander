//! Version browser for the release history bundled with the application.
use super::*;
use monkey_commander_domain::{tr, trf};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HISTORY: &str = include_str!("../../CHANGELOG.md");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Category {
    Added,
    Changed,
    Fixed,
    Security,
}

impl Category {
    const ALL: [Self; 4] = [Self::Added, Self::Changed, Self::Fixed, Self::Security];

    fn label(self) -> &'static str {
        match self {
            Self::Added => tr!("Добавлено", "Added"),
            Self::Changed => tr!("Изменено", "Changed"),
            Self::Fixed => tr!("Исправлено", "Fixed"),
            Self::Security => tr!("Безопасность", "Security"),
        }
    }

    fn style(self) -> (Glyph, Color32) {
        let (icon, color) = match self {
            Self::Added => (Glyph::Plus, TEAL),
            Self::Changed => (Glyph::Pencil, BLUE()),
            Self::Fixed => (Glyph::Gear, PURPLE),
            Self::Security => (Glyph::Microchip, ORANGE),
        };
        (
            icon,
            mix(color, TEXT(), if is_dark() { 0.16 } else { 0.35 }),
        )
    }
}

struct Note {
    category: Category,
    text: String,
    link: Option<(&'static str, &'static str)>,
    search: String,
}

struct Release {
    version: &'static str,
    date: &'static str,
    upstream: bool,
    notes: Vec<Note>,
}

fn releases(history: &'static str) -> Vec<Release> {
    let mut result = Vec::new();
    let mut upstream = false;
    let mut category = Category::Changed;
    for line in history.lines() {
        if line.starts_with("The following entries describe releases of the upstream project") {
            upstream = true;
        } else if let Some(heading) = line.strip_prefix("## ") {
            let (name, date) = heading.split_once(" — ").unwrap_or((heading, ""));
            result.push(Release {
                version: name.trim_matches(['[', ']']),
                date,
                upstream,
                notes: Vec::new(),
            });
            // Several early releases have no category headings.
            category = Category::Changed;
        } else if let Some(section) = line.strip_prefix("### ") {
            category = match section {
                "Added" => Category::Added,
                "Fixed" => Category::Fixed,
                "Security" => Category::Security,
                _ => Category::Changed,
            };
        } else if !line.is_empty()
            && let Some(release) = result.last_mut()
        {
            let body = line.strip_prefix("- ").unwrap_or(line);
            let (text, link) = body
                .rsplit_once(" [")
                .and_then(|(text, tail)| {
                    let (title, url) = tail.strip_suffix(')')?.split_once("](")?;
                    url.starts_with("https://")
                        .then_some((text, Some((title, url))))
                })
                .unwrap_or((body, None));
            let text = text.replace("**", "").replace('`', "");
            let search = format!(
                "{} {} {category:?} {text} {}",
                release.version,
                release.date,
                link.map_or("", |(title, _)| title)
            )
            .to_lowercase();
            release.notes.push(Note {
                category,
                text,
                link,
                search,
            });
        }
    }
    result
}

pub(super) struct Browser {
    versions: Vec<Release>,
    selected: usize,
    category: Option<Category>,
    query: String,
    first_frame: bool,
}

impl Browser {
    pub(super) fn new() -> Self {
        let versions = releases(HISTORY);
        let selected = versions
            .iter()
            .position(|r| r.version == VERSION)
            .unwrap_or(0);
        Self {
            versions,
            selected,
            category: None,
            query: String::new(),
            first_frame: true,
        }
    }

    fn matches(&self) -> Vec<(usize, Vec<&Note>)> {
        let query = self.query.trim().to_lowercase();
        self.versions
            .iter()
            .enumerate()
            .filter_map(|(i, release)| {
                let notes: Vec<_> = release
                    .notes
                    .iter()
                    .filter(|n| {
                        self.category.is_none_or(|c| c == n.category) && n.search.contains(&query)
                    })
                    .collect();
                (!notes.is_empty()).then_some((i, notes))
            })
            .collect()
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, esc: bool, enter: bool) -> bool {
        let screen = ctx.content_rect().size();
        let width = (screen.x - 88.).clamp(360., 844.);
        let search_id = Id::unique("changelog-search");
        let mut close = esc || (enter && !ctx.memory(|m| m.has_focus(search_id)));
        dialog(ctx, "changelog", width, |ui| {
            let previous_query = self.query.clone();
            let previous_category = self.category;
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(width * 0.48, 44.),
                    Layout::top_down(Align::Min),
                    |ui| {
                        dialog_header(
                            ui,
                            Glyph::Book,
                            BLUE(),
                            tr!("История изменений", "Changelog"),
                            Some(&format!("Monkey Commander · {VERSION}")),
                        );
                    },
                );
                let has_query = !self.query.is_empty();
                let mut clear = false;
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width() - 30., 36.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (field, _) = jb_field(
                            ui,
                            search_id,
                            &mut self.query,
                            tr!("Поиск по всем версиям…", "Search all changes…"),
                            Glyph::Search,
                            regular(13.),
                            &[],
                            |ui| {
                                clear = has_query
                                    && icon_btn(
                                        ui,
                                        Glyph::Close,
                                        TEXT_SOFT(),
                                        tr!("Очистить поиск", "Clear search"),
                                    )
                                    .clicked();
                            },
                        );
                        if clear {
                            self.query.clear();
                            field.response.request_focus();
                        }
                    },
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.category, None, tr!("Все", "All"));
                for c in Category::ALL {
                    ui.selectable_value(
                        &mut self.category,
                        Some(c),
                        RichText::new(c.label()).color(c.style().1),
                    );
                }
            });
            ui.add_space(4.);
            let filters_changed = self.first_frame
                || previous_query != self.query
                || previous_category != self.category;
            self.first_frame = false;
            let matches = self.matches();
            let total: usize = matches.iter().map(|(_, notes)| notes.len()).sum();
            let mut selected = matches
                .iter()
                .find(|(i, _)| *i == self.selected)
                .or_else(|| matches.first())
                .map(|(i, _)| *i);
            let height = (screen.y - 248.).clamp(150., 555.);
            let rail = (width * 0.23).clamp(138., 182.);
            ui.horizontal_top(|ui| {
                inset_panel(ui, rail, height, |ui| {
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt("release-versions")
                        .auto_shrink([false, false]);
                    if filters_changed {
                        scroll = scroll.vertical_scroll_offset(0.);
                    }
                    scroll.show(ui, |ui| {
                        let mut upstream = false;
                        for &(i, _) in &matches {
                            let release = &self.versions[i];
                            if release.upstream && !upstream {
                                ui.separator();
                                ui.small("Quokka File Manager");
                                upstream = true;
                            }
                            let button = version_button(ui, release, selected == Some(i));
                            if filters_changed && selected == Some(i) {
                                button.scroll_to_me(None);
                            }
                            if button.clicked() {
                                selected = Some(i);
                            }
                        }
                    });
                });
                inset_panel(ui, ui.available_width(), height, |ui| {
                    let Some((i, notes)) = matches.iter().find(|(i, _)| Some(*i) == selected)
                    else {
                        ui.centered_and_justified(|ui| {
                            ui.label(tr!("Нет совпадений", "No matching changes"));
                        });
                        return;
                    };
                    let release = &self.versions[*i];
                    ui.horizontal(|ui| {
                        ui.add_space(6.);
                        ui.heading(release.version);
                        if release.version == VERSION {
                            ui.colored_label(
                                Category::Added.style().1,
                                tr!("Установлено", "Installed"),
                            );
                        }
                        if release.upstream {
                            ui.weak("Quokka File Manager");
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(6.);
                            ui.small(release.date);
                        });
                    });
                    ui.separator();
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt("release-notes")
                        .auto_shrink([false, false]);
                    if selected != Some(self.selected) || filters_changed {
                        scroll = scroll.vertical_scroll_offset(0.);
                    }
                    scroll.show(ui, |ui| {
                        egui::Frame::NONE
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                draw_notes(ui, notes, self.query.trim());
                            });
                    });
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.weak(trf!(
                    "Изменений: {} · Версий: {}",
                    "{} changes · {} versions",
                    total,
                    matches.len()
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= btn(
                        ui,
                        tr!("Закрыть", "Close"),
                        BLUE(),
                        theme::on_accent(BLUE()),
                    )
                    .clicked();
                });
            });
            if let Some(i) = selected {
                self.selected = i;
            }
        });
        !close
    }
}

fn version_button(ui: &mut Ui, release: &Release, selected: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, release.version)
    });
    let p = ui.painter();
    if selected || response.hovered() || response.has_focus() {
        p.rect_filled(r, rad(6.), if selected { NAV_SEL() } else { TRACK() });
    }
    if selected {
        p.rect_filled(
            Rect::from_center_size(r.left_center() + vec2(2., 0.), vec2(3., 30.)),
            2.,
            BLUE(),
        );
        icons::glyph(
            p,
            Rect::from_center_size(r.right_center() - vec2(13., 0.), vec2(15., 15.)),
            Glyph::ChevronRight,
            BLUE(),
        );
    }
    let origin = r.left_center() + vec2(11., 0.);
    p.text(
        origin - vec2(0., 9.),
        Align2::LEFT_CENTER,
        release.version,
        semibold(13.),
        if selected { BLUE() } else { TEXT() },
    );
    p.text(
        origin + vec2(0., 9.),
        Align2::LEFT_CENTER,
        if release.date.is_empty() {
            tr!("В разработке", "In development")
        } else {
            release.date
        },
        regular(11.),
        TEXT_SOFT(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn recent(ui: &mut Ui) {
    static RECENT: std::sync::OnceLock<Vec<Release>> = std::sync::OnceLock::new();
    let versions = RECENT.get_or_init(|| releases(HISTORY));
    for release in versions.iter().filter(|r| !r.notes.is_empty()).take(2) {
        let heading = if release.version == "Unreleased" {
            format!("{} · Monkey Commander {VERSION}", release.version)
        } else {
            release.version.to_owned()
        };
        ui.label(RichText::new(heading).font(semibold(15.)).color(TEXT()));
        draw_notes(ui, &release.notes.iter().collect::<Vec<_>>(), "");
        ui.add_space(10.);
    }
}

fn draw_notes(ui: &mut Ui, notes: &[&Note], query: &str) {
    let needle = query.to_ascii_lowercase();
    for group in notes.chunk_by(|a, b| a.category == b.category) {
        let category = group[0].category;
        let (icon, color) = category.style();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            icons::glyph(ui.painter(), r, icon, color);
            ui.label(
                RichText::new(format!("{} · {}", category.label(), group.len()))
                    .font(semibold(13.))
                    .color(color),
            );
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
            ui.painter().rect_filled(line, 0., BORDER());
        });
        for note in group {
            ui.horizontal_top(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                ui.painter().circle_filled(dot.center(), 2.5, color);
                ui.vertical(|ui| {
                    let mut job = egui::text::LayoutJob::default();
                    let normal = egui::TextFormat::simple(regular(13.), TEXT());
                    let mut offset = 0;
                    if !needle.is_empty() {
                        // ASCII folding preserves byte offsets in the original UTF-8 text.
                        for (start, _) in note.text.to_ascii_lowercase().match_indices(&needle) {
                            job.append(&note.text[offset..start], 0., normal.clone());
                            offset = start + needle.len();
                            job.append(
                                &note.text[start..offset],
                                0.,
                                egui::TextFormat {
                                    background: mix(CARD(), YELLOW, 0.32),
                                    ..normal.clone()
                                },
                            );
                        }
                    }
                    job.append(&note.text[offset..], 0., normal);
                    ui.add(egui::Label::new(job).wrap());
                    if let Some((label, url)) = note.link {
                        ui.hyperlink_to(label, url);
                    }
                });
            });
            ui.add_space(5.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_uncategorized_notes_links_and_upstream_boundary() {
        let mut browser = Browser::new();
        assert_eq!(browser.versions[browser.selected].version, VERSION);
        let count = browser.versions.iter().flat_map(|r| &r.notes).count();
        assert!(
            count
                >= HISTORY
                    .lines()
                    .filter(|line| line.starts_with("- "))
                    .count()
        );
        let find = |version| {
            browser
                .versions
                .iter()
                .find(|r| r.version == version)
                .unwrap()
        };
        assert!(!find("0.5.0").upstream);
        assert!(find("0.4.1").upstream);
        assert!(
            find("0.9.0")
                .notes
                .iter()
                .all(|n| n.category == Category::Changed)
        );
        assert!(
            find("0.5.0")
                .notes
                .iter()
                .any(|n| n.link.is_some_and(|(name, _)| name == "Upstream 0.4.1"))
        );
        browser.query = "ZiP".into();
        browser.category = Some(Category::Security);
        let matches = browser.matches();
        assert!(
            matches
                .iter()
                .any(|(i, _)| browser.versions[*i].version == "0.12.0")
        );
        assert!(
            matches
                .iter()
                .flat_map(|(_, notes)| notes)
                .all(|n| n.category == Category::Security && n.search.contains("zip"))
        );
        browser.query = "no-such-change-123".into();
        assert!(browser.matches().is_empty());
    }

    #[test]
    fn browser_navigates_and_filters_at_minimum_and_desktop_sizes() {
        for size in [vec2(960., 600.), vec2(1400., 860.)] {
            let ctx = egui::Context::default();
            theme::apply(&ctx, &Default::default());
            let mut browser = Browser::new();
            // A release build can have an empty, hidden Unreleased section.
            let other_version = browser.versions.iter()
                .find(|release| release.version != VERSION && !release.notes.is_empty())
                .expect("another populated changelog version")
                .version;
            let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut time = 0.;
            let mut frame = |browser: &mut Browser, events| {
                time += 0.25;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        time: Some(time),
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |_| {
                        assert!(browser.show(&ctx, false, false));
                    },
                );
                out.textures_delta.clear();
                out.shapes
                    .iter()
                    .filter_map(|shape| {
                        let egui::Shape::Text(t) = &shape.shape else {
                            return None;
                        };
                        let r = Rect::from_min_size(t.pos, t.galley.size());
                        (screen.contains_rect(r) && shape.clip_rect.contains_rect(r))
                            .then(|| (t.galley.job.text.clone(), r.center()))
                    })
                    .collect::<HashMap<_, _>>()
            };
            for _ in 0..3 {
                frame(&mut browser, vec![]);
            }
            let labels = frame(&mut browser, vec![]);
            for label in [
                tr!("Закрыть", "Close"),
                tr!("Установлено", "Installed"),
                other_version,
                tr!("Поиск по всем версиям…", "Search all changes…"),
                Category::Security.label(),
            ] {
                assert!(
                    labels.contains_key(label),
                    "missing {label} at {size:?}: {labels:?}"
                );
            }
            for label in [other_version, Category::Security.label()] {
                let pos = frame(&mut browser, vec![])[label];
                for pressed in [true, false] {
                    frame(
                        &mut browser,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                }
                if label == other_version {
                    assert_eq!(browser.versions[browser.selected].version, label);
                } else {
                    assert_eq!(browser.category, Some(Category::Security));
                }
            }
            browser.query = "no-such-change-123".into();
            let empty = frame(&mut browser, vec![]);
            assert!(empty.contains_key(tr!("Нет совпадений", "No matching changes")));
        }
    }
}
