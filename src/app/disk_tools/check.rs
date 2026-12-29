use super::*;

impl Dialog {
    pub(super) fn check(&mut self, ui: &mut Ui) {
        let source = &self.images[self.current].source;
        if edit_button(
            ui,
            &source.path,
            source.in_zip(),
            self.draft_for(&source.path),
        ) {
            self.goto(EditCopy);
            return;
        }
        let report = &self.images[self.current].snapshot().unwrap().report;
        let full = !report.sectors.is_empty();
        let special = report.not_checked.len();
        let clean = report.issues.is_empty() && special == 0;
        let dir = report.directory.as_ref().ok();
        let first = report
            .issues
            .iter()
            .find(|i| {
                i.area == Area::Chains && i.index.is_some_and(|n| report.loop_source(n).is_some())
            })
            .or_else(|| report.issues.first());
        let location = first.and_then(|p| p.index);
        let cycle = location.filter(|&i| report.loop_source(i).is_some());
        let owner = cycle
            .and_then(|i| report.sectors[i].owner)
            .and_then(|owner| dir?.entries.iter().find(|e| e.slot == owner));
        let jump = |ui: &mut Ui, i: usize| {
            let s = &report.sectors[i];
            link(
                ui,
                Glyph::Eye,
                &format!("Track {} · Sector {}", s.track, s.number),
            )
        };
        if !full {
            layout::notice(
                ui,
                Glyph::Info,
                YELLOW,
                "Directory only · File chains and allocation require a standard 35-track D64.",
            );
        } else if let Some(issue) = first {
            let title = if let Some(entry) = owner {
                format!("Loop in {}", entry.name)
            } else {
                layout::count(report.issues.len(), "warning")
            };
            let detail = if owner.is_some() {
                issue
                    .message
                    .split_once(" · ")
                    .map_or(issue.message.as_str(), |(_, b)| b)
            } else {
                &issue.message
            };
            egui::Frame::new()
                .inner_margin(10)
                .fill(mix(YELLOW, CARD(), 0.90))
                .corner_radius(rad(7.))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        icon(ui, Glyph::Info, YELLOW);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.;
                            ui.label(RichText::new(title).font(semibold(13.)).color(YELLOW));
                            ui.add(
                                egui::Label::new(RichText::new(detail).color(YELLOW).size(12.))
                                    .wrap(),
                            );
                        });
                    });
                });
        } else if clean {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "No structural issues found · 35 tracks · 683 sectors",
            );
        }
        let chains = report.issues.iter().any(|p| p.area == Area::Chains);
        let entries = dir.map_or(0, |d| d.entries.len());
        layout::list().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            for (area, g, name) in [
                (Area::Directory, Glyph::Folder, "Directory"),
                (Area::Chains, Glyph::Document, "File chains"),
                (Area::Allocation, Glyph::Drive, "Block allocation"),
                (Area::Media, Glyph::Info, "Sector status"),
            ] {
                let issues = report.issues.iter().filter(|p| p.area == area);
                let count = issues.clone().count();
                if area == Area::Media && count == 0 {
                    continue;
                }
                let incomplete =
                    area == Area::Allocation && (chains || special > 0) || !report.directory_ok();
                let (status, color, symbol) = if area == Area::Chains && cycle.is_some() {
                    ("Loop".into(), RED, Glyph::StopPlayback)
                } else if count > 0 {
                    (layout::count(count, "warning"), YELLOW, Glyph::Info)
                } else if area == Area::Directory {
                    ("Readable".into(), TEAL, Glyph::Check)
                } else if !full {
                    ("Not checked".into(), TEXT_SOFT(), Glyph::Minus)
                } else if area == Area::Chains && special > 0 {
                    (format!("{special} not checked"), YELLOW, Glyph::Question)
                } else if incomplete {
                    ("Uncertain".into(), YELLOW, Glyph::Question)
                } else {
                    ("Consistent".into(), TEAL, Glyph::Check)
                };
                let detail = match area {
                    Area::Directory => dir.map_or_else(
                        || "Could not read this directory".into(),
                        |d| {
                            format!(
                                "{} · ID {} · {} tracks · {}",
                                d.title,
                                d.id,
                                d.tracks,
                                entry_count(entries)
                            )
                        },
                    ),
                    _ if !full => "Directory-only inspection".into(),
                    Area::Chains if owner.is_some() => {
                        format!("{} · Repeated sector", owner.unwrap().name)
                    }
                    _ if count > 0 => issues.clone().next().unwrap().message.clone(),
                    _ if incomplete || special > 0 => "Ownership could not be confirmed".into(),
                    Area::Chains => format!("{entries} of {entries} chains end normally"),
                    _ => "Allocated sectors agree with the block allocation map".into(),
                };
                layout::item(ui, false, |ui| {
                    icon(
                        ui,
                        g,
                        if area == Area::Directory {
                            YELLOW
                        } else {
                            chrome::SYSTEM_BLUE
                        },
                    );
                    layout::lines(ui, name, &detail, &detail, 144.);
                    layout::state(ui, symbol, color, &status);
                });
            }
        });
        if special > 0 {
            ui.collapsing(format!("Special entries · {special} not checked"), |ui| {
                ui.weak(
                    "Ownership is unknown for these formats. This alone does not indicate damage.",
                );
                egui::ScrollArea::vertical()
                    .id_salt("special-entries")
                    .max_height(95.)
                    .show(ui, |ui| {
                        for name in &report.not_checked {
                            ui.label(disk_text(name));
                        }
                    });
            });
        }
        if report.issues.len() > 1 || (!full && !report.issues.is_empty()) {
            egui::CollapsingHeader::new(format!("All warnings · {}", report.issues.len()))
                .default_open(!full)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("disk-problems")
                        .max_height(118.)
                        .show(ui, |ui| {
                            for issue in &report.issues {
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(i) = issue.index {
                                        let s = &report.sectors[i];
                                        if ui
                                            .button(format!(
                                                "Track {} · Sector {}",
                                                s.track, s.number
                                            ))
                                            .clicked()
                                        {
                                            self.map = true;
                                            self.sector = i;
                                        }
                                    }
                                    ui.label(disk_text(&issue.message).color(YELLOW));
                                });
                            }
                        });
                });
        }
        if full {
            ui.horizontal_wrapped(|ui| {
                let g = if self.map {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                };
                if link(ui, g, "Details · Track map") {
                    self.map = !self.map;
                    if self.map && self.sector == 0 {
                        self.sector = location.unwrap_or(0);
                    }
                }
                if let Some(i) = location {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if jump(ui, i) {
                            self.map = true;
                            self.sector = i;
                        }
                    });
                }
            });
            if self.map {
                map(ui, report, &mut self.sector);
            }
        }
        bar(ui, |ui| {
            if action(
                ui,
                Glyph::Columns,
                "Compare with other pane",
                Main,
                (!full)
                    .then_some("Comparison requires a standard 35-track D64 image on both sides."),
            ) {
                self.goto(Compare);
            }
            if link(ui, Glyph::Folder, "Show directory") {
                self.goto(Directory);
            }
            if ui.available_width() > 159. {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    icon(ui, Glyph::Check, TEAL);
                    ui.small("Image unchanged");
                });
            }
        });
    }

    pub(super) fn comparison(&mut self, ui: &mut Ui) {
        let width = ((ui.available_width() - 54.) / 2.).max(98.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                picker(ui, "Left pane", &self.images, &mut self.sides[0]);
            });
            ui.vertical(|ui| {
                ui.set_width(32.);
                ui.add_space(24.);
                let (r, swap) = ui.allocate_exact_size(vec2(32., 28.), Sense::click());
                swap.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Swap sides")
                });
                let color = if swap.hovered() || swap.has_focus() {
                    BLUE()
                } else {
                    TEXT_SOFT()
                };
                for sign in [-1., 1.] {
                    ui.painter().arrow(
                        r.center() + vec2(7., 3.) * sign,
                        vec2(-14. * sign, 0.),
                        Stroke::new(1.4, color),
                    );
                }
                if swap.on_hover_text("Swap sides").clicked() {
                    self.sides.swap(0, 1);
                }
            });
            ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                picker(ui, "Right pane", &self.images, &mut self.sides[1]);
            });
        });
        let [a, b] = self.sides;
        if a == b {
            ui.weak(
                "Select two different disks. Focus one in each pane before opening Disk tools.",
            );
            return;
        }
        if !self.ready(ui, a) || !self.ready(ui, b) {
            return;
        }
        if self.diff.as_ref().is_none_or(|(key, _)| *key != self.sides) {
            let data = |i: usize| &self.images[i].snapshot().unwrap().bytes;
            let result = if [a, b]
                .iter()
                .all(|&i| self.images[i].source.format == DiskFormat::D64)
            {
                inspect::compare(data(a), data(b))
            } else {
                Err("Comparison requires two standard 35-track D64 images.".into())
            };
            self.diff = Some((self.sides, result));
            self.selected = 0;
        }
        match &self.diff.as_ref().unwrap().1 {
            Err(e) => {
                ui.colored_label(YELLOW, e);
            }
            Ok(rows) => {
                let unknown = rows.iter().filter(|x| x.kind == Kind::Unknown).count();
                let changed = rows
                    .iter()
                    .filter(|x| !matches!(x.kind, Kind::Same | Kind::Unknown))
                    .count();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!(
                        "{} · {unknown} unknown",
                        layout::count(changed, "difference")
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        layout::option(ui, &mut self.only_changes, "Differences only");
                    });
                });
                let visible = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| !self.only_changes || x.kind != Kind::Same)
                    .collect::<Vec<_>>();
                if !visible.iter().any(|&(i, _)| i == self.selected) {
                    self.selected = visible.first().map_or(0, |v| v.0);
                }
                if visible.is_empty() {
                    ui.colored_label(TEAL, "No differences found.");
                }
                if !visible.is_empty() {
                    layout::list().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.;
                        egui::ScrollArea::vertical()
                            .id_salt(("comparison", a, b))
                            .max_height((ui.available_height() - 278.).max(155.))
                            .auto_shrink([false, true])
                            .show_rows(ui, 50., visible.len(), |ui, range| {
                                for j in range {
                                    let (i, d) = visible[j];
                                    let (label, color, symbol) = style(d.kind);
                                    let rect = ui.available_rect_before_wrap();
                                    let hit =
                                        Rect::from_min_size(rect.min, vec2(rect.width(), 50.));
                                    let picked = i == self.selected;
                                    layout::item(ui, picked, |ui| {
                                        icon(
                                            ui,
                                            if d.kind == Kind::Directory {
                                                Glyph::Folder
                                            } else {
                                                Glyph::Document
                                            },
                                            if picked { BLUE() } else { chrome::SYSTEM_BLUE },
                                        );
                                        let detail = if d.kind == Kind::Content {
                                            d.detail
                                                .rsplit_once(" · ")
                                                .map_or(d.detail.as_str(), |(_, s)| s)
                                        } else {
                                            &d.detail
                                        };
                                        layout::lines(ui, &d.title, detail, &d.detail, 164.);
                                        layout::state(ui, symbol, color, label);
                                    });
                                    if picked {
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(hit.min, vec2(3., 50.)),
                                            2.,
                                            BLUE(),
                                        );
                                    }
                                    let button = ui.interact(
                                        hit,
                                        ui.scope_id().with(("difference", i)),
                                        Sense::click(),
                                    );
                                    button.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::Button,
                                            true,
                                            picked,
                                            &d.title,
                                        )
                                    });
                                    if button.on_hover_text(&d.detail).clicked() {
                                        self.selected = i;
                                    }
                                }
                            });
                    });
                }
                if let Some((_, d)) = visible.iter().find(|(i, _)| *i == self.selected) {
                    chunk().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let (name, color, g) = style(d.kind);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2((ui.available_width() - 172.).max(54.), 22.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&d.title).font(semibold(13.)),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&d.title);
                                },
                            );
                            layout::state(ui, g, color, name);
                        });
                        if let Some([left, right]) = &d.sample {
                            ui.columns(2, |c| {
                                bytes(&mut c[0], "LEFT PANE", left);
                                bytes(&mut c[1], "RIGHT PANE", right);
                            });
                        }
                        ui.add(egui::Label::new(RichText::new(&d.detail).size(12.)).wrap());
                    });
                }
                ui.weak("Neither copy is marked newer or better. Both images remain unchanged.");
            }
        }
        bar(ui, |ui| {
            if action(ui, Glyph::Download, "Save listings…", Main, None) {
                self.list(false, &[a, b]);
            }
            if action(ui, Glyph::Check, "Check right disk", Secondary, None) {
                self.choose(b, None);
                self.goto(Check);
            }
            ui.with_layout(
                Layout::left_to_right(Align::Center).with_main_wrap(true),
                |ui| {
                    if link(ui, Glyph::Check, "Check left disk") {
                        self.choose(a, None);
                        self.goto(Check);
                    }
                },
            );
        });
    }
}

pub(super) fn entry_count(n: usize) -> String {
    if n == 1 {
        "1 entry".into()
    } else {
        format!("{n} entries")
    }
}

fn style(kind: Kind) -> (&'static str, Color32, Glyph) {
    match kind {
        Kind::Content => ("Content differs", BLUE(), Glyph::Columns),
        Kind::Left => ("Left only", YELLOW, Glyph::ArrowLeft),
        Kind::Right => ("Right only", YELLOW, Glyph::ArrowRight),
        Kind::Unknown => ("Unknown", YELLOW, Glyph::Question),
        Kind::Same => ("Identical", TEAL, Glyph::Check),
        Kind::Layout => ("Layout", TEXT_SOFT(), Glyph::Drive),
        Kind::Unused => ("Unused data", TEXT_SOFT(), Glyph::Info),
        Kind::Allocation => ("Allocation", BLUE(), Glyph::Drive),
        Kind::Directory => ("Directory only", chrome::SYSTEM_BLUE, Glyph::Folder),
    }
}
fn bytes(ui: &mut Ui, name: &str, sample: &str) {
    ui.small(name);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        let tokens = sample.split_whitespace();
        let ascii = tokens
            .clone()
            .filter_map(|s| u8::from_str_radix(s.trim_matches(['[', ']']), 16).ok())
            .map(|v| {
                if v.is_ascii_graphic() || v == b' ' {
                    v as char
                } else {
                    '·'
                }
            })
            .collect::<String>();
        if !ascii.is_empty() {
            ui.label(RichText::new(ascii).font(disk_mono(13.)));
            ui.add_space(4.);
        }
        for tok in tokens {
            let changed = tok.starts_with('[');
            let text = tok.trim_matches(['[', ']']);
            egui::Frame::new()
                .fill(if changed { BLUE_SOFT() } else { TRACK() })
                .inner_margin(3)
                .corner_radius(rad(4.))
                .show(ui, |ui| {
                    ui.label(RichText::new(text).font(disk_mono(12.)).color(if changed {
                        BLUE()
                    } else {
                        TEXT()
                    }));
                });
        }
    });
}

const SYSTEM: Color32 = Color32::from_rgb(114, 187, 246);
fn color(s: &inspect::Sector) -> Color32 {
    if s.problem {
        RED
    } else if s.system {
        SYSTEM
    } else if s.owner.is_some() {
        TEAL
    } else if s.free {
        TEXT_SOFT()
    } else {
        YELLOW
    }
}
fn tile(ui: &mut Ui, width: f32, text: String, c: Color32, selected: bool) -> Response {
    let stroke = if selected {
        Stroke::new(1.5, BLUE())
    } else {
        Stroke::NONE
    };
    ui.add_sized(
        [width, 26.],
        egui::Button::new(RichText::new(text).color(c).font(semibold(12.)))
            .fill(c.gamma_multiply(0.16))
            .stroke(stroke),
    )
}
fn map(ui: &mut Ui, r: &Report, index: &mut usize) {
    chunk().show(ui, |ui| {
        let track = r.sectors[*index].track;
        ui.spacing_mut().item_spacing = vec2(4., 4.);
        ui.spacing_mut().button_padding.x = 2.;
        ui.spacing_mut().interact_size.x = 22.;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("TRACKS · D64")
                    .font(semibold(12.))
                    .color(TEXT_SOFT()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.small("35 tracks · 683 sectors");
            });
        });
        let w = (ui.available_width() - 24.) / 7.;
        for row in 0..5 {
            ui.horizontal(|ui| {
                for t in (row * 7 + 1)..=(row * 7 + 7) {
                    let start = r.sectors.iter().position(|s| s.track == t).unwrap();
                    let cells = &r.sectors[start..];
                    let used = cells
                        .iter()
                        .take_while(|s| s.track == t)
                        .filter(|s| !s.free)
                        .count();
                    let first = cells
                        .iter()
                        .take_while(|s| s.track == t)
                        .enumerate()
                        .max_by_key(|(_, s)| (s.problem, s.system, s.owner.is_some(), !s.free))
                        .unwrap();
                    let c = color(first.1);
                    let res = tile(
                        ui,
                        w,
                        if first.1.problem {
                            format!("! {t}")
                        } else {
                            t.to_string()
                        },
                        c,
                        t == track,
                    )
                    .on_hover_text(format!("Track {t} · {used} allocated"));
                    let bar = res.rect.shrink(4.);
                    let frac =
                        used as f32 / cells.iter().take_while(|s| s.track == t).count() as f32;
                    ui.painter()
                        .hline(bar.x_range(), bar.bottom(), Stroke::new(2., BORDER()));
                    ui.painter().hline(
                        bar.left()..=bar.left() + frac * bar.width(),
                        bar.bottom(),
                        Stroke::new(2., c),
                    );
                    if res.clicked() {
                        *index = start + if first.1.problem { first.0 } else { 0 };
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            for (name, c) in [
                ("File", TEAL),
                ("Directory", SYSTEM),
                ("Free", TEXT_SOFT()),
                ("Issue", RED),
                ("Uncertain", YELLOW),
            ] {
                let (r, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                ui.painter().rect_filled(r, 2., c);
                ui.small(name);
                ui.add_space(6.);
            }
        });
        let track = r.sectors[*index].track;
        ui.separator();
        let sectors = r.sectors.iter().filter(|s| s.track == track).count();
        ui.small(format!("TRACK {track} · SECTORS 0–{}", sectors - 1));
        let width = ((ui.available_width() + 4.) / sectors as f32 - 4.)
            .clamp(24., 34.)
            .floor();
        ui.horizontal_wrapped(|ui| {
            for (i, s) in r
                .sectors
                .iter()
                .enumerate()
                .filter(|(_, s)| s.track == track)
            {
                if tile(ui, width, s.number.to_string(), color(s), *index == i)
                    .on_hover_text(format!("Track {track} · Sector {}", s.number))
                    .clicked()
                {
                    *index = i;
                }
            }
        });
        let s = &r.sectors[*index];
        let owner = if s.system {
            "Directory / BAM"
        } else if let Some(e) = r
            .directory
            .as_ref()
            .ok()
            .and_then(|d| d.entries.iter().find(|e| Some(e.slot) == s.owner))
        {
            &e.name
        } else if s.free {
            "Free in BAM"
        } else {
            "Unconfirmed owner"
        };
        egui::Frame::new()
            .fill(TRACK())
            .inner_margin(8)
            .corner_radius(rad(5.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("Track {} / Sector {} · {owner}", s.track, s.number))
                        .font(semibold(13.))
                        .color(if s.problem { YELLOW } else { TEXT() }),
                );
                for warning in r
                    .issues
                    .iter()
                    .filter(|p| {
                        p.index == Some(*index)
                            || p.index.is_some_and(|i| r.loop_source(i) == Some(*index))
                    })
                    .take(5)
                {
                    ui.add(egui::Label::new(RichText::new(&warning.message).size(12.)).wrap());
                }
            });
    });
}
