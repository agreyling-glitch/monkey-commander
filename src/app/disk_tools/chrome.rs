//! Resizable workbench for disk snapshots and local working copies.
use super::*;
use menubar::protection::shield;

#[derive(Clone, Copy)]
pub(in crate::app) enum ActionStyle {
    Main,
    Secondary,
    Caution,
    Plain,
}

pub(in crate::app) fn action(
    ui: &mut Ui,
    g: Glyph,
    label: &str,
    style: ActionStyle,
    disabled: Option<&str>,
) -> bool {
    hinted_action(ui, g, label, style, disabled, "")
}

pub(super) fn hinted_action(
    ui: &mut Ui,
    g: Glyph,
    label: &str,
    style: ActionStyle,
    disabled: Option<&str>,
    hint: &str,
) -> bool {
    let enabled = disabled.is_none();
    ui.add_enabled_ui(enabled, |ui| {
        let (ink, fill) = match style {
            Main => (theme::on_accent(BLUE()), BLUE()),
            Secondary => (TEXT(), TRACK()),
            Caution => (mix(RED, TEXT(), 0.32), TRACK()),
            Plain => (BLUE(), Color32::TRANSPARENT),
        };
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), semibold(13.), ink);
        let width = galley.size().x + if matches!(style, Plain) { 32. } else { 45. };
        let (r, res) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        let p = ui.painter();
        p.rect_filled(
            r,
            rad(6.),
            if res.hovered() || res.has_focus() {
                if matches!(style, Plain) {
                    BLUE_SOFT()
                } else {
                    mix(ink, fill, 0.86)
                }
            } else {
                fill
            },
        );
        let center = pos2(r.center().x - galley.size().x / 2. - 3., r.center().y);
        let image = Rect::from_center_size(center, vec2(15., 15.));
        if g == Glyph::Folder {
            icons::folder(p, image);
        } else {
            icons::glyph(p, image, g, ink);
        }
        p.galley(
            pos2(center.x + 13., r.center().y - galley.size().y / 2.),
            galley,
            ink,
        );
        if let Some(reason) = disabled {
            res.on_disabled_hover_text(reason);
            false
        } else if !hint.is_empty() {
            res.on_hover_text(hint).clicked()
        } else {
            res.clicked()
        }
    })
    .inner
}

pub(super) fn link(ui: &mut Ui, g: Glyph, label: &str) -> bool {
    action(ui, g, label, Plain, None)
}

/// Rightmost action first, with space for a secondary link at the start.
pub(in crate::app) fn bar(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    ui.add_space(6.);
    ui.separator();
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 36.),
        Layout::right_to_left(Align::Center).with_main_wrap(true),
        buttons,
    );
}

pub(super) fn floppy(ui: &mut Ui, src: &Source, title: &str, id: &str) {
    ui.horizontal(|ui| {
        let (r, response) = ui.allocate_exact_size(vec2(57., 60.), Sense::hover());
        response.on_hover_text(src.label());
        disk_art(ui.painter(), r, src.format);
        layout::lines(
            ui,
            if title.is_empty() { "(unnamed)" } else { title },
            &format!("{} · ID {id}", src.format),
            &src.label(),
            0.,
        );
    });
}
pub(super) fn disk_art(p: &egui::Painter, r: Rect, format: DiskFormat) {
    let xy = |x, y| r.min + vec2(x, y);
    let rect = |x, y, w, h| Rect::from_min_size(xy(x, y), vec2(w, h));
    let black = Color32::from_rgb(29, 26, 26);
    let trim = Color32::from_rgb(102, 94, 79);
    p.rect_filled(r, 1., black);
    p.rect_stroke(r, 1., Stroke::new(1., trim), egui::StrokeKind::Inside);
    let paper = Color32::from_rgb(228, 211, 172);
    p.rect_filled(rect(3., 3., 51., 16.), 1., paper);
    let color = match format {
        DiskFormat::D64 => ORANGE,
        DiskFormat::D71 => TEAL,
        DiskFormat::D81 => SYSTEM_BLUE,
    };
    p.rect_filled(rect(3., 4., 51., 3.), 0., color);
    for y in [10., 13., 16.] {
        p.line_segment([xy(6., y), xy(36., y)], Stroke::new(0.7, trim));
    }
    for x in [40., 45., 50.] {
        p.line_segment([xy(x, 17.), xy(x + 3., 9.)], Stroke::new(2., color));
    }
    p.circle_filled(xy(28.5, 32.), 8.5, trim);
    p.circle_filled(xy(28.5, 32.), 6.8, black);
    p.circle_filled(xy(37., 41.), 1.6, trim);
    p.rect_filled(rect(25.5, 43., 6., 13.), 3., trim);
    p.rect_filled(rect(27., 44., 3., 11.), 2., black);
}

pub(super) const SYSTEM_BLUE: Color32 = Color32::from_rgb(126, 189, 255);

impl Dialog {
    fn sidebar(&mut self, ui: &mut Ui, height: f32) {
        ui.spacing_mut().item_spacing.y = 8.;
        if self.page.is_copy() {
            return self.copy_nav(ui, true, height);
        }
        for (page, g, name) in TABS {
            let active = self.page == page;
            let res = ultimate::configuration::nav(ui, g, name, "", active);
            if active {
                ui.painter().rect_filled(
                    Rect::from_min_size(res.rect.min, vec2(3., res.rect.height())),
                    1.,
                    BLUE(),
                );
            }
            if res.clicked() {
                self.tab(page);
            }
        }
        self.media_links(ui);
        self.resume_copy(ui);
        ui.separator();
        if self.page == Search {
            if self.query.roots.iter().any(|path| is_remote(path)) {
                layout::section(ui, Glyph::Drive, "SEARCH SOURCE");
            } else {
                layout::section(ui, Glyph::Desktop, "THIS PC");
            }
            ui.horizontal(|ui| {
                icon(ui, Glyph::Folder, YELLOW);
                short(
                    ui,
                    &self
                        .query
                        .roots
                        .first()
                        .map_or_else(|| "Choose a folder".into(), |p| self.devices.label(p)),
                );
            });
            ui.small("D64 · D71 · D81");
            ui.separator();
            if let Some(h) = self.results.as_ref().and_then(|r| r.hits.get(self.hit)) {
                floppy(ui, &h.source, &h.title, &h.id);
            }
        } else {
            if self.page == Preview && picker(ui, "Disk image", &self.images, &mut self.current) {
                self.choose(self.current, None);
            }
            let index = match self.page {
                Compare => self.sides[0],
                Listing if !self.export.results => self
                    .images
                    .iter()
                    .position(|i| i.marked)
                    .unwrap_or(self.current),
                _ => self.current,
            };
            if let Some(image) = self.images.get(index)
                && let Some(dir) = image
                    .snapshot()
                    .and_then(|s| s.report.directory.as_ref().ok())
            {
                floppy(ui, &image.source, &dir.title, &dir.id);
            }
        }
        ui.add_space((height - ui.min_rect().height() - 72.).max(6.));
        ui.separator();
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
            shield(ui.painter(), r.center(), TEAL);
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Original images stay unchanged. No mounts, repairs or launches.",
                    )
                    .size(12.)
                    .color(TEXT_SOFT()),
                )
                .wrap(),
            );
        });
    }

    fn page_header(&self, ui: &mut Ui, g: Glyph, name: &str) {
        let heading = |ui: &mut Ui, title: &str, sub: &str| layout::heading(ui, g, title, sub);
        match self.page {
            EditCopy | ReviewCopy | Recover | Create => (),
            Search => {
                let root = self
                    .query
                    .roots
                    .first()
                    .map_or_else(|| "Choose a folder".into(), |p| self.devices.label(p));
                let depth = match self.query.depth {
                    None => "and subfolders".into(),
                    Some(0) => "only".into(),
                    Some(n) => format!("· {n} levels"),
                };
                heading(ui, "Find files", &format!("Alt+F7 · {root} {depth}"));
            }
            Check => heading(ui, name, "F3 · Structure and block ownership"),
            Compare => heading(ui, name, "F3 · Files, directory and unused sectors"),
            Preview => {
                let image = self.images.get(self.current);
                let entry = image
                    .and_then(Image::snapshot)
                    .and_then(|s| s.report.directory.as_ref().ok())
                    .and_then(|d| {
                        d.entries
                            .iter()
                            .find(|e| Some(e.slot) == self.slot)
                            .or_else(|| d.entries.first())
                    });
                if let (Some(i), Some(e)) = (image, entry) {
                    heading(
                        ui,
                        if e.name.is_empty() {
                            "(unnamed)"
                        } else {
                            &e.name
                        },
                        &format!(
                            "{} · {} · {}",
                            i.source.name(),
                            e.file_type,
                            layout::count(e.blocks as usize, "block")
                        ),
                    );
                } else {
                    heading(ui, name, "File viewer · Preview only");
                }
            }
            Directory => heading(ui, name, "Read-only directory · F3 to preview an entry"),
            Listing => {
                let caption = if self.export.results {
                    "Search results · Matching entries".to_string()
                } else {
                    let mut marked = self.images.iter().filter(|image| image.marked).peekable();
                    let count = marked
                        .peek()
                        .is_some()
                        .then(|| {
                            marked.try_fold(0, |total, image| {
                                let report = &image.snapshot()?.report;
                                if !report.directory_ok() {
                                    return None;
                                }
                                Some(total + report.directory.as_ref().ok()?.entries.len())
                            })
                        })
                        .flatten();
                    format!(
                        "Directory entries · {}",
                        count.map_or_else(|| "Selected disks".to_owned(), check::entry_count)
                    )
                };
                heading(ui, name, &caption);
            }
        }
    }

    pub(super) fn draw(&mut self, ctx: &egui::Context) -> bool {
        self.poll(ctx);
        let bounds = ctx.content_rect().shrink(7.);
        let max = (bounds.size() - vec2(2., 2.)).max(vec2(1., 1.));
        let size = vec2(992., 692.).min(max);
        let mut close = false;
        egui::Window::new("Disk tools")
            .id(Id::unique("disk-tools"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .frame(
                egui::Frame::NONE
                    .fill(CARD())
                    .corner_radius(rad(FLAT_R))
                    .stroke(Stroke::new(1., BORDER()))
                    .shadow(ctx.global_style().visuals.window_shadow),
            )
            .default_rect(Rect::from_center_size(bounds.center(), size))
            .min_size(vec2(660., 405.).min(max))
            .max_size(max)
            .constrain_to(bounds)
            .show_with_grip(ctx, |ui| {
                close = self.window(ui);
            });
        !close
    }

    fn window(&mut self, ui: &mut Ui) -> bool {
        let w = ui.available_width();
        let wide = w >= 795.;
        let mut close = false;
        let (glyph, name) = TABS
            .iter()
            .find(|t| t.0 == self.page)
            .map(|t| (t.1, t.2))
            .unwrap_or(match self.page {
                EditCopy => (Glyph::Pencil, "Edit a copy"),
                ReviewCopy => (Glyph::Check, "Review & save"),
                Recover => (Glyph::Refresh, "Recover files"),
                Create => (Glyph::Drive, "Create blank disk"),
                _ => (Glyph::Folder, "Disk directory"),
            });
        let page = self.page;
        let listing = page == Listing;
        let (origin, hint) = match page {
            Search => ("Find files", "PETSCII names · Case insensitive"),
            Check => ("File viewer", "Inspection only · No repairs"),
            Compare => ("File viewer", "Compare only · No merge"),
            Preview => ("File viewer", "F3 · Nothing runs"),
            Directory => ("Disk tools", "Read-only directory"),
            Listing => ("Disk tools", "PC export · No overwrite"),
            EditCopy => ("Disk tools", "Draft only · Ctrl+Z / Ctrl+Y"),
            ReviewCopy => ("Disk tools", "New PC image only · No overwrite"),
            Recover => ("Disk tools", "No directory rewrite · No guessed sectors"),
            Create => ("File", "New PC image only · No automatic mount"),
        };
        ui.spacing_mut().item_spacing.y = 0.;
        let header = egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 16,
                right: 48,
                top: 9,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.set_height(29.);
                    icon(ui, glyph, BLUE());
                    if w >= 520. {
                        ui.label(origin);
                        icon(ui, Glyph::ChevronRight, TEXT_SOFT());
                    }
                    ui.label(RichText::new(name).font(semibold(13.)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.small(if page.is_copy() {
                            menubar::protection::name(monkey_commander_infra::safety::mode())
                        } else if listing {
                            "PC export"
                        } else {
                            "Read only"
                        });
                        let (r, _) = ui.allocate_exact_size(vec2(15., 16.), Sense::hover());
                        shield(
                            ui.painter(),
                            r.center(),
                            if listing
                                || page.is_copy()
                                    && monkey_commander_infra::safety::mode()
                                        != monkey_commander_infra::safety::Mode::Normal
                            {
                                YELLOW
                            } else {
                                TEAL
                            },
                        );
                    });
                });
            });
        let corner = header.response.rect.right_top();
        let r = Rect::from_min_size(corner + vec2(-38., 9.), vec2(28., 28.));
        let x = ui
            .interact(r, ui.scope_id().with("close-tools"), Sense::click())
            .on_hover_text(if self.copy_busy() {
                "Cancel verification or wait for it to finish."
            } else {
                "Close (Esc)"
            });
        x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close (Esc)"));
        if x.hovered() {
            ui.painter().rect_filled(r, rad(6.), TRACK());
        }
        icons::glyph(
            ui.painter(),
            r.shrink(8.),
            Glyph::Close,
            if x.hovered() { TEXT() } else { TEXT_SOFT() },
        );
        close |= x.clicked();
        ui.separator();
        if !wide {
            ui.horizontal_wrapped(|ui| {
                if self.page.is_copy() {
                    return self.copy_nav(ui, false, 0.);
                }
                for (p, _, label) in TABS {
                    if ui.selectable_label(self.page == p, label).clicked() {
                        self.tab(p);
                    }
                }
                self.media_links(ui);
                self.resume_copy(ui);
            });
        }
        let stacked = w < 660. && self.location_source().is_some();
        let h = (ui.available_height() - if stacked { 84. } else { 50. }).max(80.);
        let (area, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let mut body = area;
        if wide {
            let mut panel = area;
            panel.max.x = panel.left() + (w * 0.275).clamp(234., 306.);
            body.min.x = panel.right();
            ui.painter().rect_filled(panel, 0., INPUT_BG());
            ui.painter()
                .vline(panel.right(), panel.y_range(), Stroke::new(1., BORDER()));
            let mut left = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("disk-nav")
                    .max_rect(panel.shrink2(vec2(16., 15.))),
            );
            egui::ScrollArea::vertical()
                .id_salt("disk-navigation")
                .auto_shrink([false, false])
                .show(&mut left, |ui| self.sidebar(ui, h - 30.));
        }
        let rect = body.shrink2(if wide { vec2(22., 17.) } else { vec2(10., 10.) });
        let mut right = ui.new_child(egui::UiBuilder::new().id_salt("disk-panel").max_rect(rect));
        right.spacing_mut().item_spacing.y = 8.;
        if matches!(self.page, ReviewCopy | Recover | Create) {
            self.body(&mut right, wide);
        } else {
            egui::ScrollArea::vertical()
                .id_salt(("disk-body", self.page))
                .auto_shrink([false, false])
                .show(&mut right, |ui| {
                    ui.set_width(ui.available_width());
                    self.page_header(ui, glyph, name);
                    self.body(ui, wide);
                    if !self.notice.is_empty() {
                        ui.colored_label(YELLOW, &self.notice);
                    }
                });
        }
        ui.separator();
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 14,
                right: 25,
                top: 5,
                bottom: 5,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if stacked {
                    ui.horizontal_wrapped(|ui| self.location_buttons(ui));
                }
                ui.horizontal(|ui| {
                    ui.set_height(34.);
                    if !stacked && self.location_source().is_some() {
                        self.location_buttons(ui);
                    } else if w > 535. {
                        icon(ui, Glyph::Info, SYSTEM_BLUE);
                        ui.small(hint);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.copy_busy() {
                            ui.add_enabled(false, egui::Button::new("Close"))
                                .on_disabled_hover_text(
                                    "Cancel verification or wait for it to finish.",
                                );
                            return;
                        }
                        close |= ui.button("Close").clicked();
                        if self.page.is_copy() && self.results.is_none() {
                            if ui.link("Back to Disk tools").clicked() {
                                self.goto(if self.images.is_empty() {
                                    Search
                                } else {
                                    Directory
                                });
                            }
                            return;
                        }
                        if !matches!(self.page, Search | Preview)
                            && self.results.is_some()
                            && ui.link("Back to search").clicked()
                        {
                            self.goto(Search);
                        } else if self.page == Search
                            && self.results.is_none()
                            && self.scan.is_none()
                            && self.can_resume
                            && ui
                                .link("Back to search")
                                .on_hover_text("Restore the last disk results without rescanning.")
                                .clicked()
                        {
                            self.location = Some(location::Action::Resume);
                        }
                    });
                });
            });
        close
    }
}
