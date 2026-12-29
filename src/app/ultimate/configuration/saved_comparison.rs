//! Read-only comparison of snapshots. No device, connection or apply state is involved.
use super::*;
use crate::app::backup::layout;
use crate::app::games::check_portable_path;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
enum Field<'a> {
    #[default]
    Missing,
    Unsupported,
    Device(&'a Value),
    Local(&'a str),
}

impl Field<'_> {
    // An omitted setting, an unsupported type and a saved false are distinct.
    fn differs(self, reference: Self) -> Option<bool> {
        match (self, reference) {
            (Self::Device(a), Self::Device(b))
                if std::mem::discriminant(a) == std::mem::discriminant(b) =>
            {
                Some(a != b)
            }
            (Self::Local(a), Self::Local(b)) => Some(a != b),
            _ => None,
        }
    }

    fn display(self, key: &str) -> String {
        match self {
            Self::Missing => "Not captured".into(),
            Self::Unsupported => "Unsupported".into(),
            Self::Device(Value::String(s)) if s.is_empty() => "(empty)".into(),
            Self::Device(Value::String(s)) => s.clone(),
            Self::Device(v) => v.to_string(),
            Self::Local(value) => pc_text(key, value),
        }
    }
}

struct Setting {
    group: String,
    label: String,
    values: [String; 3],
    marked: [bool; 3],
    unknown: [bool; 3],
}

#[derive(Default)]
struct Comparison {
    different: usize,
    unknown: usize,
    rows: Vec<Setting>,
}

fn compare(
    left: &Snapshot,
    right: &Snapshot,
    baseline: Option<&Snapshot>,
    differences: bool,
) -> Comparison {
    let mut fields = BTreeMap::<(&str, &str), [Field; 3]>::new();
    for (column, profile) in [Some(left), Some(right), baseline].into_iter().enumerate() {
        let Some(profile) = profile else { continue };
        for (group, settings) in &profile.settings {
            for (key, value) in settings {
                fields.entry((group, key)).or_default()[column] = Field::Device(value);
            }
        }
        // The file format permits older Live View maps. Never display unrecognised
        // keys or values. Validate against a throwaway preferences object.
        if !profile.live_view.is_empty() {
            if config::Settings::default()
                .apply_live_profile(&profile.live_view)
                .is_ok()
            {
                for (key, value) in &profile.live_view {
                    fields.entry((PC, key)).or_default()[column] = Field::Local(value);
                }
            } else {
                fields.entry((PC, "Live View preferences")).or_default()[column] =
                    Field::Unsupported;
            }
        }
    }
    let mut result = Comparison::default();
    for ((group, key), [a, b, base]) in fields {
        // The baseline is a reference only. It never changes the set of rows or totals.
        if matches!((a, b), (Field::Missing, Field::Missing)) {
            continue;
        }
        let difference = a.differs(b);
        match difference {
            Some(false) if differences => continue,
            Some(false) => (),
            Some(true) => result.different += 1,
            None => result.unknown += 1,
        }
        let reference = if baseline.is_some() { base } else { a };
        let fields = [a, b, base];
        let mut unknown = fields.map(|f| matches!(f, Field::Missing | Field::Unsupported));
        let mut values = fields.map(|f| f.display(key));
        if difference.is_none() && !unknown[0] && !unknown[1] {
            // Different firmware types can have identical display text ("1" vs 1).
            for i in 0..2 {
                unknown[i] = true;
                values[i] = format!("{} · type mismatch", values[i]);
            }
        }
        result.rows.push(Setting {
            group: group.into(),
            label: if group == PC {
                key.trim_start_matches("live_").replace('_', " ")
            } else {
                key.into()
            },
            values,
            marked: [
                a.differs(reference) == Some(true),
                b.differs(reference) == Some(true),
                false,
            ],
            unknown,
        });
    }
    result
}

pub(in crate::app) struct ProfileComparison {
    library: Library,
    selected: [Option<usize>; 3],
    differences: bool,
    table: Comparison,
    error: Option<String>,
    focus: bool,
    portable: bool,
}

impl MonkeyCommanderApp {
    pub(in crate::app) fn compare_saved_profiles(&mut self) {
        if let Some(panel) = &mut self.profile_comparison {
            panel.focus = true;
            return;
        }
        let library = config::config_root()
            .ok_or_else(|| "No local profile folder available.".to_string())
            .and_then(|root| {
                let folder = root.join("Monkey Commander").join("Ultimate profiles");
                check_portable_path(&folder)?;
                read_library(&folder)
            });
        self.profile_comparison = Some(ProfileComparison::new(library));
    }

    pub(super) fn saved_comparison_ui(&mut self, ctx: &egui::Context) {
        let Some(panel) = &mut self.profile_comparison else {
            return;
        };
        let mut keep = true;
        let title = "Compare saved profiles";
        let size = vec2(970., 720.);
        let min = vec2(575., 430.);
        if ctx.embed_viewports() {
            egui::Window::new(title)
                .open(&mut keep)
                .collapsible(false)
                .default_size(size)
                .min_size(min)
                .show_with_grip(ctx, |ui| panel.show(ui, self.hwnd));
        } else {
            let builder = egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size(size)
                .with_min_inner_size(min)
                .with_visible(!crate::tray::window_hidden());
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("saved-profiles"),
                builder,
                |ui, _| {
                    if ui.input(|i| i.viewport().close_requested()) {
                        keep = false;
                        return;
                    }
                    if std::mem::take(&mut panel.focus) {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    resizable_viewport(ui, |ui| panel.show(ui, 0));
                },
            );
        }
        if panel.portable {
            self.games.open_portable();
            keep = false;
        }
        if !keep {
            self.profile_comparison = None;
        }
    }
}

impl ProfileComparison {
    /// The opt-in hardware test supplies captured snapshots, never a live device.
    #[cfg(test)]
    pub(in crate::app) fn exercise_pair(a: Snapshot, b: Snapshot) -> Result<(), String> {
        let expected = [&a, &b]
            .into_iter()
            .flat_map(|p| &p.settings)
            .flat_map(|(group, values)| values.keys().map(move |key| (group, key)))
            .collect::<BTreeSet<_>>()
            .len();
        let initial = compare(&a, &b, None, true);
        let reversed = compare(&b, &a, Some(&a), false);
        if expected == 0
            || reversed.rows.len() != expected
            || (initial.different, initial.unknown) != (reversed.different, reversed.unknown)
            || initial.rows.len() != initial.different + initial.unknown
            || reversed.rows.iter().filter(|r| r.marked[0]).count() != initial.different
            || reversed.rows.iter().any(|r| r.marked[1])
        {
            return Err(
                "Offline profile comparison disagrees with the two captured snapshots.".into(),
            );
        }
        println!(
            "Compared {expected} saved settings · {} differences · {} unknown · swap and baseline verified",
            initial.different, initial.unknown
        );
        Ok(())
    }

    fn new(library: Result<Library, String>) -> Self {
        let (library, error) = match library {
            Ok(entries) => (entries, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let mut panel = Self {
            selected: [
                (!library.is_empty()).then_some(0),
                (library.len() > 1).then_some(1),
                None,
            ],
            library,
            differences: true,
            table: Default::default(),
            error,
            focus: true,
            portable: false,
        };
        panel.refresh();
        panel
    }

    fn refresh(&mut self) {
        self.table = match self.selected {
            [Some(a), Some(b), baseline] if a != b => compare(
                &self.library[a].1,
                &self.library[b].1,
                baseline.map(|i| &self.library[i].1),
                self.differences,
            ),
            _ => Comparison::default(),
        };
    }

    fn open(&mut self, column: usize, path: PathBuf) {
        if let Err(error) = check_portable_path(&path) {
            self.error = Some(error);
            return;
        }
        match load_profile(&path) {
            Ok(profile) => {
                let index = self
                    .library
                    .iter()
                    .position(|(p, _)| p == &path)
                    .unwrap_or(self.library.len());
                if index == self.library.len() {
                    self.library.push((path, profile));
                } else {
                    self.library[index].1 = profile;
                }
                self.error = None;
                self.selected[column] = Some(index);
                self.refresh();
            }
            Err(_) => {
                self.error =
                    Some("Could not read a supported Ultimate profile. Check the JSON file.".into())
            }
        }
    }

    fn picker(&mut self, ui: &mut Ui, column: usize, owner: isize) {
        let label = ["Saved profile", "Compare with", "Optional baseline"][column];
        ui.small(label);
        let empty = if column == 2 {
            "None"
        } else {
            "Choose a profile…"
        };
        let title = self.selected[column].map_or(empty, |i| self.library[i].1.name.as_str());
        let mut open = false;
        egui::ComboBox::from_id_salt(("comparison", column))
            .width(ui.available_width())
            .truncate()
            .selected_text(title)
            .show_ui(ui, |ui| {
                if column == 2 {
                    ui.selectable_value(&mut self.selected[column], None, "None");
                }
                for (i, (path, profile)) in self.library.iter().enumerate() {
                    ui.selectable_value(&mut self.selected[column], Some(i), &profile.name)
                        .on_hover_text(format!(
                            "{} · FW {} · {}\n{}",
                            profile.product,
                            profile.firmware,
                            profile.created,
                            path.display()
                        ));
                }
                ui.separator();
                open = ui
                    .button("Open JSON…")
                    .on_hover_text("Open for comparison only. No file will be imported.")
                    .clicked();
            });
        if open && let Some(path) = ultimate_json(owner, false) {
            self.open(column, path);
        }
    }

    fn show(&mut self, ui: &mut Ui, owner: isize) {
        ui.spacing_mut().item_spacing = vec2(9., 6.);
        if ui.available_width() >= 825. && ui.available_height() > 530. {
            layout::trail(ui, Glyph::Gear, &["C64", "Configuration", "Profiles"], None);
        }
        let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let mut body = area;
        if area.width() >= 825. {
            let rail = Rect::from_min_size(
                area.min,
                vec2(area.width().min(1000.) * 0.267, area.height()),
            );
            body.min.x = rail.right() + 20.;
            paint_inset(ui, rail);
            place(
                ui,
                egui::UiBuilder::new().max_rect(rail.shrink(14.)),
                |ui| {
                    layout::section(ui, Glyph::Desktop, "ON THIS PC");
                    nav(ui, Glyph::Columns, "Compare profiles", "", true);
                    if nav(ui, Glyph::Archive, "Portable library", "", false).clicked() {
                        self.portable = true;
                    }
                    ui.separator();
                    ui.small("SAVED PROFILES");
                    let height = (ui.available_height() - 74.).max(82.);
                    egui::ScrollArea::vertical()
                        .id_salt("saved-profiles")
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (i, (path, profile)) in self.library.iter().enumerate() {
                                let role = self.selected.iter().position(|n| *n == Some(i));
                                let tint = match role {
                                    Some(0) => identity::ink(Color32::from_rgb(108, 171, 241)),
                                    Some(1) => BLUE(),
                                    Some(_) => TEAL,
                                    _ => TEXT_SOFT(),
                                };
                                ui.horizontal(|ui| {
                                    icon(ui, Glyph::Gear, tint, 16.);
                                    let model =
                                        format!("{} · {}", profile.product, profile.firmware);
                                    let description = profile.description.trim();
                                    layout::lines(
                                        ui,
                                        &profile.name,
                                        if description.is_empty() {
                                            &model
                                        } else {
                                            description
                                        },
                                        &format!(
                                            "{}\n{model}\n{}\n{}",
                                            profile.name,
                                            profile.created,
                                            path.display()
                                        ),
                                        3.,
                                    );
                                });
                                ui.add_space(4.);
                            }
                        });
                    ui.separator();
                    ui.small("Compare saved files offline. No settings are sent to an Ultimate.");
                },
            );
        }
        place(ui, egui::UiBuilder::new().max_rect(body), |ui| {
            layout::heading(
                ui,
                Glyph::Columns,
                "Compare saved profiles",
                "Configuration · Profiles · Saved",
            );
            let old = (self.selected, self.differences);
            ui.columns(2, |cols| {
                self.picker(&mut cols[0], 0, owner);
                self.picker(&mut cols[1], 1, owner);
            });
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 166.);
                    self.picker(ui, 2, owner);
                });
                layout::option(ui, &mut self.differences, "Differences only").on_hover_text(
                    "Filter by the first two profiles. Unknown settings remain visible.",
                );
            });
            if old != (self.selected, self.differences) {
                self.refresh();
            }
            let valid = self.selected[0].is_some()
                && self.selected[1].is_some()
                && self.selected[0] != self.selected[1];
            if let Some(error) = &self.error {
                ui.add(egui::Label::new(RichText::new(error).color(YELLOW)).truncate())
                    .on_hover_text(error);
            }
            ui.horizontal(|ui| {
                ui.strong("Settings");
                if valid {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.table.unknown > 0 {
                            ui.colored_label(YELLOW, format!("{} unknown", self.table.unknown));
                        }
                        let count = self.table.different;
                        ui.colored_label(
                            BLUE(),
                            format!("{count} difference{}", if count == 1 { "" } else { "s" }),
                        );
                    });
                }
            });
            let h = (ui.available_height() - 80.).max(65.);
            inset_panel(ui, ui.available_width(), h, |ui| {
                if valid {
                    self.table_ui(ui);
                } else if self.selected[0].is_some() && self.selected[0] == self.selected[1] {
                    ui.colored_label(YELLOW, "Choose a different second profile.");
                } else {
                    ui.label("Choose two saved profiles or use Open JSON… in each list.");
                }
            });
            let note = if !valid {
                "Opening a file here leaves your saved profiles unchanged."
            } else if self.table.unknown > 0 {
                "Missing or incompatible settings are unknown. A missing value does not mean “off”."
            } else if self.selected[2].is_some() {
                "◆ Changed from baseline. The filter compares the two selected profiles."
            } else {
                "◆ Changed from the first profile."
            };
            ui.add(egui::Label::new(RichText::new(note).small()).truncate())
                .on_hover_text(note);
            ui.separator();
            ui.horizontal(|ui| {
                icon(ui, Glyph::Eye, TEAL, 16.);
                ui.colored_label(
                    TEAL,
                    if ui.available_width() > 510. {
                        "Read-only comparison"
                    } else {
                        "Read only"
                    },
                )
                .on_hover_text(
                    "No device access. Network settings, credentials and SID sockets are excluded.",
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if tool(ui, Glyph::Archive, "Portable library…", true, true).clicked() {
                        self.portable = true;
                    }
                    if tool(ui, Glyph::Columns, "Swap sides", valid, false).clicked() {
                        self.selected.swap(0, 1);
                        self.refresh();
                    }
                });
            });
        });
    }

    fn table_ui(&self, ui: &mut Ui) {
        let width = ui.available_width() - 17.;
        let columns = if self.selected[2].is_some() { 3 } else { 2 };
        let first = width * if columns == 3 { 0.32 } else { 0.41 };
        let step = (width - first) / columns as f32;
        let x = |column: usize| first + step * column as f32;
        let (header, _) = ui.allocate_exact_size(vec2(width, 27.), Sense::hover());
        ui.painter()
            .rect_filled(header, rad(4.), inset_header_color());
        cell(ui, header, 7., first, "Setting", TEXT_SOFT(), true);
        for i in 0..columns {
            let name = if i == 2 {
                "Baseline"
            } else {
                &self.library[self.selected[i].unwrap()].1.name
            };
            cell(ui, header, x(i), x(i + 1), name, TEXT_SOFT(), true);
        }
        if self.table.rows.is_empty() {
            ui.weak(if self.differences {
                "No differences between the two profiles."
            } else {
                "No captured settings."
            });
            return;
        }
        ui.spacing_mut().item_spacing.y = 1.;
        egui::ScrollArea::vertical()
            .id_salt(("offline-comparison", self.selected, self.differences))
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .show_rows(ui, 54., self.table.rows.len(), |ui, range| {
                for row in &self.table.rows[range] {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
                    if row.marked.iter().any(|&v| v) {
                        ui.painter()
                            .rect_filled(rect, rad(3.), mix(BLUE(), INPUT_BG(), 0.946));
                    }
                    if ui.rect_contains_pointer(rect) {
                        ui.painter().rect_filled(rect, rad(4.), TRACK());
                    }
                    let mut label = rect;
                    label.max.y = rect.center().y;
                    cell(ui, label, 7., first, &row.label, TEXT(), true);
                    cell(
                        ui,
                        label.translate(vec2(0., 24.)),
                        7.,
                        first,
                        &row.group,
                        TEXT_SOFT(),
                        false,
                    );
                    for i in 0..columns {
                        let mut left = x(i);
                        let color = if row.unknown[i] {
                            YELLOW
                        } else if row.marked[i] {
                            cell(ui, rect, left, left + 20., "◆", BLUE(), false);
                            left += 16.;
                            BLUE()
                        } else if i == 2 {
                            TEXT_SOFT()
                        } else {
                            TEXT()
                        };
                        cell(
                            ui,
                            rect,
                            left,
                            x(i + 1),
                            &row.values[i],
                            color,
                            row.marked[i],
                        );
                    }
                    ui.painter()
                        .hline(rect.x_range(), rect.bottom(), Stroke::new(1., BORDER()));
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn profile(name: &str, settings: Value) -> Snapshot {
        serde_json::from_value(json!({
            "version": 1, "product": "Ultimate", "firmware": "1.2.1",
            "created": "2026-12-01", "name": name, "description": "",
            "settings": {"Drive A Settings": settings}
        }))
        .unwrap()
    }

    #[test]
    fn baseline_only_changes_markers_and_missing_never_means_false() {
        let left = profile(
            "A",
            json!({"Bus ID": 8, "Enabled": false, "Model": "1541", "Type": 1}),
        );
        let right = profile(
            "B",
            json!({"Bus ID": 9, "LED": false, "Model": "1541", "Type": "1"}),
        );
        let baseline = profile("Original", json!({"Bus ID": 9, "Model": "1571", "Side": 1}));
        let pair = compare(&left, &right, None, true);
        assert_eq!((pair.different, pair.unknown, pair.rows.len()), (1, 3, 4));
        assert_eq!(pair.rows[0].marked, [false, true, false]);
        let result = compare(&left, &right, Some(&baseline), true);
        assert_eq!(
            (result.different, result.unknown, result.rows.len()),
            (1, 3, 4)
        );
        assert_eq!(result.rows[0].label, "Bus ID");
        assert_eq!(result.rows[0].marked, [true, false, false]);
        assert_eq!(
            result.rows[1].values,
            ["false", "Not captured", "Not captured"]
        );
        assert_eq!(result.rows[2].unknown, [true, false, true]);
        assert_eq!(result.rows[3].unknown, [true; 3]);
        let all = compare(&right, &left, Some(&baseline), false);
        assert_eq!(all.rows.len(), 5);
        assert_eq!(all.rows[0].marked, [false, true, false]);
        assert_eq!(all.rows[3].label, "Model");
        assert_eq!(all.rows[3].marked, [true, true, false]);
    }

    #[test]
    fn comparison_reads_only_validated_local_files_without_creating_profile_storage() {
        let dir = std::env::temp_dir().join(format!(
            "mc-offline-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        assert!(read_library(&dir).unwrap().is_empty());
        assert!(!dir.exists());
        std::fs::create_dir(&dir).unwrap();
        let mut valid = profile("A", json!({"ID": 8}));
        valid.live_view = config::Settings::default().live_profile();
        let path = dir.join("saved.json");
        let bytes = serde_json::to_vec(&valid).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let mut panel = ProfileComparison::new(read_library(&dir));
        assert_eq!(panel.selected, [Some(0), None, None]);
        for key in ["Network", "Password", "SID Socket 1"] {
            let invalid = profile("B", json!({(key): "private"}));
            let unsafe_file = dir.join("invalid.json");
            std::fs::write(&unsafe_file, serde_json::to_vec(&invalid).unwrap()).unwrap();
            panel.open(1, unsafe_file);
            assert!(panel.error.is_some());
            assert_eq!(panel.library.len(), 1);
        }
        let mut other = profile("B", json!({"ID": 8}));
        other
            .live_view
            .insert("private-key".into(), "private-value".into());
        let result = compare(&valid, &other, None, true);
        assert_eq!(result.different, 0);
        assert_eq!(result.unknown, valid.live_view.len() + 1);
        assert!(result.rows.iter().all(
            |r| !r.label.contains("private") && r.values.iter().all(|s| !s.contains("private"))
        ));
        panel.open(1, path.clone());
        assert_eq!(panel.selected, [Some(0), Some(0), None]);
        assert!(panel.table.rows.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn comparison_controls_fit_and_swap_without_moving_baseline() {
        for size in [vec2(575., 430.), vec2(970., 720.)] {
            let library = [("Daily", 8), ("Demo", 9), ("Original", 10)].map(|(name, id)| {
                (
                    PathBuf::from(name),
                    profile(name, json!({"ID":id, "Enabled":true})),
                )
            });
            let mut panel = ProfileComparison::new(Ok(library.into()));
            panel.selected[2] = Some(2);
            panel.refresh();
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let mut frame = |events| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                        ..Default::default()
                    },
                    |ui| panel.show(ui, 0),
                );
                out.textures_delta.clear();
                out.shapes
                    .iter()
                    .filter_map(|s| {
                        let egui::Shape::Text(t) = &s.shape else {
                            return None;
                        };
                        // Right-aligned labels anchor at the right edge of the glyphs.
                        let r = t.visual_bounding_rect();
                        s.clip_rect
                            .contains(r.center())
                            .then(|| (t.galley.job.text.trim().to_owned(), r.center()))
                    })
                    .collect::<BTreeMap<_, _>>()
            };
            for label in ["Swap sides", "Differences only"] {
                let labels = frame(vec![]);
                for expected in [
                    "Swap sides",
                    "Portable library…",
                    "Differences only",
                    "Baseline",
                    "1 difference",
                ] {
                    assert!(
                        labels.contains_key(expected),
                        "Missing {expected} at {size:?}: {labels:?}"
                    );
                }
                let pos = labels[label];
                for pressed in [true, false] {
                    frame(vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]);
                }
            }
            assert_eq!(panel.selected, [Some(1), Some(0), Some(2)]);
            assert!(!panel.differences);
            assert_eq!(panel.table.rows.len(), 2);
        }
    }
}
