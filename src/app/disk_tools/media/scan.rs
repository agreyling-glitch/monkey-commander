use super::*;
use recovery::Candidate;

impl Media {
    pub(super) fn recovery(&mut self, ui: &mut Ui, scan: Arc<Scan>, name: &str) {
        let subtitle = format!("{name} · Read-only scan of original directory slots");
        if self.review {
            let target = fields(ui, "recovery-review", |ui| {
                layout::heading(ui, Glyph::Refresh, "Review recovery", &subtitle);
                let c = &scan.candidates()[self.index];
                layout::list().show(ui, |ui| {
                    layout::item(ui, false, |ui| {
                        icon(ui, Glyph::Document, chrome::SYSTEM_BLUE);
                        layout::lines(
                            ui,
                            &c.name,
                            &format!(
                                "Scratched slot {} · {}",
                                c.slot,
                                layout::count(c.chain.len(), "free sector")
                            ),
                            &c.name,
                            140.,
                        );
                        layout::state(ui, Glyph::Check, TEAL, &format!("{} bytes", c.size));
                    });
                    layout::item(ui, false, |ui| {
                        icon(ui, Glyph::Info, chrome::SYSTEM_BLUE);
                        layout::lines(
                            ui,
                            "Original type unknown",
                            "Raw bytes · Never run automatically",
                            "The scratched directory no longer identifies the file type.",
                            90.,
                        );
                        layout::state(ui, Glyph::Document, chrome::SYSTEM_BLUE, ".bin");
                    });
                });
                destination(ui, &mut self.folder, &mut self.filename, true);
                let target = scan.destination(self.index, &self.folder, &self.filename);
                path_line(ui, &target);
                layout::notice(
                    ui,
                    Glyph::Info,
                    YELLOW,
                    "SHA-256 checks the exported bytes against the surviving sectors. They may have changed since deletion.",
                );
                target
            });
            if bottom(
                ui,
                Glyph::Download,
                "Recover & verify",
                target.as_ref().err().map(String::as_str),
                |ui| {
                    if link(ui, Glyph::ArrowLeft, "Back to scan") {
                        self.review = false
                    }
                },
            ) && let Ok(path) = target
            {
                self.start(ui, path, Some(scan))
            }
            return;
        }
        let rows = scan.candidates();
        let intact = rows.iter().filter(|c| c.issue.is_none()).count();
        let blocked = match safety::mode() {
            safety::Mode::ReadOnly => {
                Some("Read only allows inspection. Saving a new file is blocked.")
            }
            _ => None,
        };
        fields(ui, "recovery-list", |ui| {
            if self.details {
                ui.spacing_mut().item_spacing.y = 4.;
            }
            layout::heading(ui, Glyph::Refresh, "Recover scratched files", &subtitle);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(layout::count(rows.len(), "candidate")).font(semibold(14.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.small(format!(
                        "{} · {} blocked",
                        layout::count(intact, "intact chain"),
                        rows.len() - intact
                    ));
                });
            });
            if rows.is_empty() {
                layout::notice(
                    ui,
                    Glyph::Info,
                    chrome::SYSTEM_BLUE,
                    "No scratched directory entries were found. Recovery uses only recorded slots and never guesses sectors.",
                );
                return;
            }
            layout::list().show(ui, |ui| {
                let height = if self.details {
                    (ui.available_height() - 200.).clamp(104., 209.)
                } else {
                    (ui.available_height() - 154.).clamp(104., 312.)
                };
                egui::ScrollArea::vertical()
                    .id_salt("scratched-slots")
                    .auto_shrink([false, true])
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        for (i, c) in rows.iter().enumerate() {
                            let res = row(ui, c, i == self.index);
                            if res.clicked() {
                                self.index = i;
                                self.reveal_sector = self.details;
                                self.sector = if self.details { c.bad.unwrap_or(0) } else { 0 };
                            }
                            if i == self.index && self.reveal {
                                res.scroll_to_me(None);
                                self.reveal = false;
                            }
                        }
                    });
            });
            let c = &rows[self.index];
            let (ink, title, reason) = if let Some(problem) = c.issue {
                (
                    YELLOW,
                    format!("Recovery blocked · {problem}"),
                    c.reason.clone(),
                )
            } else {
                (
                    TEAL,
                    format!("Eligible for export · {} bytes", c.size),
                    format!("{} The original file type is unknown.", c.reason),
                )
            };
            egui::Frame::new()
                .corner_radius(rad(7.))
                .fill(mix(ink, CARD(), 0.92))
                .inner_margin(9)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        icon(
                            ui,
                            if c.issue.is_some() {
                                Glyph::Info
                            } else {
                                Glyph::Check
                            },
                            ink,
                        );
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 2.;
                            ui.label(RichText::new(title).font(semibold(13.)).color(ink));
                            ui.label(RichText::new(reason).size(12.));
                        });
                    });
                });
            if !c.chain.is_empty()
                && link(
                    ui,
                    if self.details {
                        Glyph::ChevronDown
                    } else {
                        Glyph::ChevronRight
                    },
                    "Details · Sector chain",
                )
            {
                self.details = !self.details;
                self.reveal = true;
                self.reveal_sector = self.details;
                self.sector = c.bad.unwrap_or(0)
            }
            if self.details && !c.chain.is_empty() {
                self.chain(ui, &scan, c)
            }
            if let Some(reason) = blocked {
                layout::notice(ui, Glyph::Info, YELLOW, reason);
            }
        });
        let reason = match rows.get(self.index) {
            None => Some("There are no scratched entries to recover."),
            Some(c) if c.issue.is_some() => Some(c.reason.as_str()),
            _ => blocked,
        };
        if bottom(ui, Glyph::ArrowRight, "Review recovery", reason, |ui| {
            hint(ui, "New folder on this PC")
        }) {
            self.filename = rows[self.index].suggested_name();
            self.review = true;
        }
    }
    fn chain(&mut self, ui: &mut Ui, scan: &Scan, c: &Candidate) {
        egui::Frame::new()
            .fill(INPUT_BG())
            .inner_margin(9)
            .corner_radius(rad(6.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.;
                ui.small("TRACK / SECTOR");
                egui::ScrollArea::horizontal()
                    .id_salt(("surviving", c.slot))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (i, &(t, s)) in c.chain.iter().enumerate() {
                                if i != 0 {
                                    icon(ui, Glyph::ArrowRight, TEXT_SOFT());
                                }
                                let bad = Some(i) == c.bad;
                                let label = format!("{t}/{s}{}", if bad { " !" } else { "" });
                                let ink = if bad { YELLOW } else { TEAL };
                                let res = ui
                                    .add(egui::Button::selectable(
                                        i == self.sector,
                                        RichText::new(label).font(semibold(13.)).color(ink),
                                    ))
                                    .on_hover_text(format!("Track {t}, sector {s}"));
                                if self.reveal_sector && i == self.sector {
                                    res.scroll_to_me(None);
                                    self.reveal_sector = false;
                                }
                                if res.clicked() {
                                    self.sector = i;
                                }
                            }
                        });
                    });
                let info = if Some(self.sector) == c.bad {
                    c.reason.clone()
                } else if self.sector == 0 {
                    "Start matches the old directory pointer.".into()
                } else if self.sector + 1 == c.chain.len() && c.issue.is_none() {
                    format!(
                        "A valid end marker leaves {} bytes in this sector.",
                        c.size - self.sector * 254
                    )
                } else {
                    "This sector is free in the allocation map.".into()
                };
                ui.small(info);
                if self.sector == 0
                    && let Some(data) = scan.preview(self.index)
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.small("Surviving bytes");
                        ui.label(
                            disk_text(
                                data.iter()
                                    .map(|v| format!("{v:02X}"))
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            )
                            .color(chrome::SYSTEM_BLUE),
                        );
                    });
                }
            });
    }
}
fn row(ui: &mut Ui, c: &Candidate, selected: bool) -> egui::Response {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
    let status = c.issue.unwrap_or("Intact chain");
    let detail = format!(
        "Slot {} · {}",
        c.slot,
        layout::count(c.blocks.into(), "recorded block")
    );
    let name = if c.name.is_empty() {
        "(unnamed)"
    } else {
        &c.name
    };
    res.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            format!("{name} · {detail} · {status}"),
        )
    });
    let p = ui.painter();
    if selected || res.hovered() || res.has_focus() {
        p.rect_filled(r, rad(4.), if selected { BLUE_SOFT() } else { TRACK() });
    }
    if selected {
        p.rect_filled(Rect::from_min_size(r.min, vec2(3., 52.)), 2., BLUE());
    }
    p.hline(r.x_range(), r.bottom(), Stroke::new(1., BORDER()));
    icons::glyph(
        p,
        Rect::from_center_size(pos2(r.left() + 19., r.center().y), vec2(16., 16.)),
        Glyph::Document,
        if selected {
            BLUE()
        } else {
            chrome::SYSTEM_BLUE
        },
    );
    let (g, col) = if c.issue.is_some() {
        (Glyph::Info, YELLOW)
    } else {
        (Glyph::Check, TEAL)
    };
    let status_rect = p.text(
        pos2(r.right() - 12., r.center().y),
        Align2::RIGHT_CENTER,
        status,
        semibold(12.),
        col,
    );
    icons::glyph(
        p,
        Rect::from_center_size(status_rect.left_center() - vec2(12., 0.), vec2(13., 13.)),
        g,
        col,
    );
    let text = p.with_clip_rect(Rect::from_min_max(
        r.min,
        pos2(status_rect.left() - 26., r.bottom()),
    ));
    text.text(
        r.min + vec2(36., 7.),
        Align2::LEFT_TOP,
        name,
        semibold(13.),
        TEXT(),
    );
    text.text(
        r.min + vec2(36., 26.),
        Align2::LEFT_TOP,
        &detail,
        FontId::proportional(12.),
        TEXT_SOFT(),
    );
    res.on_hover_text(format!("{name} · {detail}\n{}", c.reason))
}
