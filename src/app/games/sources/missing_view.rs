//! Review local media without treating partial disk sets or inaccessible
//! folders as candidates for removal.
use super::*;

pub(super) fn entry_count(n: usize) -> String {
    if n == 1 {
        "1 entry".into()
    } else {
        format!("{n} entries")
    }
}

impl Review {
    pub(super) fn missing_files(plan: Plan) -> Self {
        let Operation::Cleanup(c) = &plan.op else {
            unreachable!()
        };
        let mut counts = [0; 10];
        let mut rows = Vec::new();
        let mut push = |g: &Game, kind: usize, old: Option<usize>, missing: &[usize]| {
            let saved = old.is_some_and(|i| plan.protected.contains(&i));
            let mut label = format!("{}  ·  {}", g.title, g.format());
            if old.is_some_and(|i| plan.has_history(i)) {
                label.push_str("  ·  History or preferences");
            }
            // Show missing disks first, even when the first disk still exists.
            let mut paths = Vec::new();
            for &i in missing {
                paths.push(format!("Missing  ·  {}", g.files[i].display()));
            }
            for (i, path) in g.files.iter().enumerate() {
                if !missing.contains(&i) {
                    paths.push(path.display().to_string());
                }
            }
            let detail = paths.join("\n");
            counts[0] += 1;
            counts[kind] += 1;
            counts[6] += usize::from(saved);
            rows.push(Row {
                kind,
                old,
                saved,
                search: format!("{label} {detail}").to_lowercase(),
                label,
                detail,
            });
        };
        for (i, g) in plan.old.iter().enumerate() {
            push(g, 4, Some(i), &[]);
        }
        for (g, missing) in &c.incomplete {
            push(g, 8, None, missing);
        }
        for g in &c.unavailable {
            push(g, 9, None, &[]);
        }
        rows.sort_by(|a, b| (a.kind, &a.search).cmp(&(b.kind, &b.search)));
        Self {
            plan,
            keep: true,
            rows,
            counts,
            filter: 0,
            search: String::new(),
            confirm: false,
        }
    }

    pub(super) fn draw_missing(&mut self, ui: &mut Ui) -> bool {
        let Operation::Cleanup(c) = &mut self.plan.op else {
            unreachable!()
        };
        let selected = &mut c.selected;
        if self.confirm {
            ui.strong(format!(
                "Remove {} from the library?",
                entry_count(selected.len())
            ));
            ui.label("These entries will lose their history and preferences. Game files and saves stay on disk.");
            if !selected.is_disjoint(&self.plan.protected) {
                ui.colored_label(
                    YELLOW,
                    "Some saved games may lose their links to the library.",
                );
            }
            ui.label(
                "Monkey Commander will recheck the files and back up the catalogue before removal.",
            );
        } else {
            ui.horizontal(|ui| {
                ui.strong(format!("{} checked  ·  {} skipped", c.checked, c.skipped))
                    .on_hover_text("Checks local entries only. Skips Ultimate, Assembly64, network and virtual locations.");
                let scope = c.folder.as_ref().map_or_else(||"All local folders".to_owned(),|p|p.display().to_string());
                ui.add(egui::Label::new(&scope).truncate()).on_hover_text(scope);
            });
            if self.rows.is_empty() {
                ui.add_space(12.);
                ui.label(if c.checked == 0 {
                    "No local entries to check in this selection."
                } else {
                    "All checked files are present."
                });
                return false;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding.x = 7.;
                ui.spacing_mut().item_spacing.x = 4.;
                for kind in [0, 4, 8, 9, 6] {
                    let n = self.counts[kind];
                    if kind == 6 && n == 0 {
                        continue;
                    }
                    let name = if kind == 6 {
                        "Possible saves"
                    } else {
                        LABELS[kind]
                    };
                    let description = match kind {
                        4 => "All files are absent from accessible folders.",
                        8 => "Some disks are missing. Restore the missing sides and check again.",
                        9 => "Check the drive, folder and permissions, then scan again.",
                        6 => "These missing entries may have linked saves.",
                        _ => "Shows all problems found. Games with every file present are omitted.",
                    };
                    ui.selectable_value(&mut self.filter, kind, format!("{name}  {n}"))
                        .on_hover_text(description);
                }
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Find a title, file or subfolder…")
                        .desired_width((ui.available_width() * 0.52).max(160.)),
                );
                if !self.search.is_empty()
                    && icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Clear search").clicked()
                {
                    self.search.clear();
                }
                ui.small("Hover over an entry for all paths.");
            });
            if self.counts[6] > 0 {
                if ui.checkbox(&mut self.keep,"Keep entries with possible saves")
                    .on_hover_text("A missing program cannot be compared with Monkey Freeze snapshots. Keep it if you are unsure.")
                    .changed() && self.keep {
                    selected.retain(|i| !self.plan.protected.contains(i));
                }
            }
        }
        let term = self.search.trim().to_lowercase();
        let rows: Vec<_> = self
            .rows
            .iter()
            .filter(|r| {
                if self.confirm {
                    return r.old.is_some_and(|i| selected.contains(&i));
                }
                (self.filter == 0 || self.filter == r.kind || self.filter == 6 && r.saved)
                    && (term.is_empty() || r.search.contains(&term))
            })
            .collect();
        if !self.confirm {
            ui.horizontal_wrapped(|ui| {
                let eligible = || {
                    rows.iter()
                        .filter(|r| !r.saved || !self.keep)
                        .filter_map(|r| r.old)
                };
                if ui
                    .add_enabled(
                        eligible().next().is_some(),
                        egui::Button::new("Select shown"),
                    )
                    .clicked()
                {
                    selected.extend(eligible());
                }
                if ui
                    .add_enabled(!selected.is_empty(), egui::Button::new("Clear selection"))
                    .clicked()
                {
                    selected.clear();
                }
                ui.small("Only missing entries can be removed.");
            });
        }
        let h = (ui.available_height() - 76.).max(60.);
        egui::Frame::new()
            .fill(NAV_BG())
            .corner_radius(8.)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(h);
                if rows.is_empty() {
                    ui.weak("No matching entries.");
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(("missing", self.filter, &term, self.confirm))
                    .auto_shrink([false, false])
                    .max_height(h)
                    .show_rows(ui, 44., rows.len(), |ui, range| {
                        for index in range {
                            let row = rows[index];
                            let line = ui.horizontal(|ui| {
                                ui.set_height(44.);
                                if !self.confirm {
                                    if let Some(i) = row.old {
                                        let mut yes = selected.contains(&i);
                                        if ui
                                            .add_enabled(
                                                !row.saved || !self.keep,
                                                egui::Checkbox::without_text(&mut yes),
                                            )
                                            .changed()
                                        {
                                            if yes {
                                                selected.insert(i);
                                            } else {
                                                selected.remove(&i);
                                            }
                                        }
                                    } else {
                                        ui.allocate_space(vec2(ui.spacing().interact_size.y, 1.));
                                    }
                                }
                                let (status, color) = match row.kind {
                                    4 => ("Missing", YELLOW),
                                    8 => ("Incomplete", ORANGE),
                                    _ => ("Unavailable", TEXT_SOFT()),
                                };
                                ui.allocate_ui_with_layout(
                                    vec2(98., 44.),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.set_width(98.);
                                        ui.colored_label(color, status);
                                    },
                                );
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 2.;
                                    ui.horizontal(|ui| {
                                        if row.saved {
                                            ui.colored_label(
                                                if self.keep { TEAL } else { YELLOW },
                                                "Possible saves",
                                            );
                                        }
                                        ui.add(egui::Label::new(&row.label).truncate());
                                    });
                                    let path = row.detail.lines().next().unwrap_or_default();
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(path).small().color(TEXT_SOFT()),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                            line.response
                                .on_hover_text(format!("{}\n{}", row.label, row.detail));
                        }
                    });
            });
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if self.confirm {
                if ui.button("Back to results").clicked() {
                    self.confirm = false;
                }
                return !selected.is_empty() && action(ui, "Remove selected", true);
            }
            ui.add_enabled_ui(!selected.is_empty(), |ui| {
                if action(ui, "Review removal…", false) {
                    self.confirm = true;
                }
            });
            let shown = rows
                .iter()
                .filter(|r| r.old.is_some_and(|i| selected.contains(&i)))
                .count();
            ui.strong(format!("{} selected", selected.len()));
            if shown < selected.len() {
                ui.colored_label(
                    YELLOW,
                    format!("{} hidden by filters", selected.len() - shown),
                );
            }
            false
        })
        .inner
    }
}
