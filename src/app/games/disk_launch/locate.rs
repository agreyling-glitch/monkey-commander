//! Repair one side of the draft disk set on its original Ultimate.
use super::*;
use std::sync::OnceLock;

struct Entry {
    name: String,
    path: String,
    folder: bool,
}

impl Entry {
    fn show(&self, ui: &mut Ui, selected: bool, used: &HashSet<String>) -> bool {
        let taken = !self.folder && used.contains(&self.path.to_uppercase());
        ui.horizontal(|ui| {
            let (icon, color) = if self.folder {
                (Glyph::Folder, ORANGE)
            } else {
                (Glyph::Drive, if taken { TEXT_SOFT() } else { TEAL })
            };
            let (rect, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            icons::glyph(ui.painter(), rect, icon, color);
            let width = ui.available_width() - if taken { 144. } else { 0. };
            let button = egui::Button::selectable(selected, &self.name).truncate();
            let clicked = ui
                .add_enabled_ui(!taken, |ui| {
                    ui.add_sized([width.max(72.), 26.], button)
                        .on_hover_text(&self.path)
                        .clicked()
                })
                .inner;
            if taken {
                ui.small("Already in this set");
            }
            clicked
        })
        .inner
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/')
        .map(|(folder, _)| folder)
        .filter(|folder| !folder.is_empty())
        .unwrap_or("/")
}

fn choices(folder: &str, list: Vec<(String, net::Stat)>) -> Vec<Entry> {
    // Node::list has already checked that each name is a single component.
    let mut entries: Vec<_> = list
        .into_iter()
        .filter(|(name, stat)| {
            !stat.is_link && !name.ends_with(['.', ' ']) && !name.contains(['*', '?'])
        })
        .filter_map(|(name, stat)| {
            let path = format!("{}/{name}", folder.trim_end_matches('/'));
            (stat.is_dir || is_disk_set_image(&path)).then_some(Entry {
                name,
                path,
                folder: stat.is_dir,
            })
        })
        .collect();
    entries.sort_by_cached_key(|entry| (!entry.folder, entry.name.to_uppercase()));
    entries
}

fn occupied(site: &url::Site, paths: &[PathBuf]) -> HashSet<String> {
    paths
        .iter()
        .filter_map(|p| url::split(p))
        .filter(|(source, _)| source == site)
        .map(|(_, path)| path.to_uppercase())
        .collect()
}

fn candidate(path: &str, used: &HashSet<String>) -> Result<(), &'static str> {
    if !is_disk_set_image(path) {
        Err("Enter a full disk image path on this Ultimate.")
    } else if used.contains(&path.to_uppercase()) {
        Err("Already in this set")
    } else {
        Ok(())
    }
}

type Listing = Arc<OnceLock<Result<Vec<Entry>, String>>>;

pub(super) struct Picker {
    pub(super) index: usize,
    folder: String,
    path: String,
    listing: Option<Listing>,
}

impl Picker {
    pub(super) fn new(index: usize, path: String) -> Self {
        let folder = if is_disk_set_image(&path) {
            parent(&path)
        } else {
            "/"
        };
        Self {
            index,
            folder: folder.into(),
            path: String::new(),
            listing: None,
        }
    }

    fn browse(&mut self, ui: &Ui, target: &UltimateTarget, folder: String) {
        self.folder.clone_from(&folder);
        self.path.clear();
        // Replacing the snapshot also discards late results from a previous folder.
        let result = Listing::default();
        self.listing = Some(result.clone());
        let dir = target.site.path(&folder);
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let entries = net::resolve(&dir)
                .and_then(|node| node.list(&AtomicBool::new(false)))
                .map(|list| choices(&folder, list))
                .map_err(|e| e.to_string());
            let _ = result.set(entries);
            ctx.request_repaint();
        });
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        target: &UltimateTarget,
        paths: &[PathBuf],
    ) -> Option<Option<PathBuf>> {
        let used = occupied(&target.site, paths);
        let title = format!("Locate {}", filename(&paths[self.index]));
        ui.add(egui::Label::new(RichText::new(&title).strong()).truncate())
            .on_hover_text(title);
        let label = ultimate::target_label(target);
        ui.add(egui::Label::new(RichText::new(&label).color(TEAL)).truncate())
            .on_hover_text(label);
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(self.folder != "/", |ui| {
                    icon_btn(ui, Glyph::ArrowUp, TEXT_SOFT(), "Parent folder").clicked()
                })
                .inner
            {
                self.browse(ui, target, parent(&self.folder).into());
            }
            let width = (ui.available_width() - 40.).max(80.);
            ui.add_sized(
                [width, 24.],
                egui::Label::new(&self.folder).halign(Align::Min).truncate(),
            )
            .on_hover_text(&self.folder);
            if icon_btn(ui, Glyph::Refresh, TEXT_SOFT(), "Refresh folder").clicked() {
                self.listing = None;
            }
        });
        if self.listing.is_none() {
            self.browse(ui, target, self.folder.clone());
        }
        let listing = self.listing.as_ref().unwrap().clone();
        panels::surface().inner_margin(6).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            match listing.get() {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Reading folder…");
                    });
                }
                Some(Err(e)) => {
                    ui.colored_label(YELLOW, format!("Cannot read this folder. {e}"));
                }
                Some(Ok(rows)) if rows.is_empty() => {
                    ui.weak("No folders or disk images here.");
                }
                Some(Ok(rows)) => {
                    egui::ScrollArea::vertical()
                        .id_salt(("locate-disk", &self.folder))
                        .max_height((ui.ctx().content_rect().height() - 375.).clamp(80., 240.))
                        .auto_shrink([false, true])
                        .show_rows(ui, 26., rows.len(), |ui, range| {
                            for row in &rows[range] {
                                if row.show(ui, self.path == row.path, &used) {
                                    if row.folder {
                                        self.browse(ui, target, row.path.clone());
                                    } else {
                                        self.path.clone_from(&row.path);
                                    }
                                }
                            }
                        });
                }
            }
        });
        ui.small("Full path on this Ultimate · Only this set will change");
        ui.add(
            egui::TextEdit::singleline(&mut self.path)
                .hint_text("/SD/Games/Side B.d64")
                .desired_width(f32::INFINITY),
        );
        let valid = candidate(&self.path, &used);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(valid.is_ok(), |ui| panels::primary(ui, "Use disk"))
                .inner
            {
                return Some(Some(target.site.path(&self.path)));
            }
            if ui.button("Cancel").clicked() {
                return Some(None);
            }
            if !self.path.is_empty()
                && let Err(reason) = valid
            {
                ui.colored_label(YELLOW, reason);
            }
            None
        })
        .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_starts_beside_the_missing_side_and_stops_at_root() {
        let picker = Picker::new(1, "/SD/Games/Quest/Side B.d64".into());
        assert_eq!(picker.folder, "/SD/Games/Quest");
        assert_eq!(parent(&picker.folder), "/SD/Games");
        assert_eq!(parent("/SD"), "/");
        assert_eq!(parent("/"), "/");
        assert_eq!(
            Picker::new(1, "ftp://user@other/SD/B.d64".into()).folder,
            "/"
        );
    }

    #[test]
    fn picker_lists_directories_first_and_only_supported_images() {
        let rows = choices(
            "/",
            vec![
                ("Demo.d64".into(), net::Stat::default()),
                ("Tune.sid".into(), net::Stat::default()),
                (
                    "Link.d64".into(),
                    net::Stat {
                        is_link: true,
                        ..Default::default()
                    },
                ),
                (
                    "SD".into(),
                    net::Stat {
                        is_dir: true,
                        ..Default::default()
                    },
                ),
                ("a.g64".into(), net::Stat::default()),
            ],
        );
        assert_eq!(
            rows.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(),
            ["/SD", "/a.g64", "/Demo.d64"]
        );
    }

    #[test]
    fn manual_and_list_selection_respect_the_device_and_ordered_set() {
        let site = url::Site::parse_url("ftp://anonymous@studio").unwrap();
        let paths = [
            site.path("/SD/A.d64"),
            PathBuf::from("ftp://anonymous@other/SD/B.d64"),
        ];
        let used = occupied(&site, &paths);
        assert_eq!(candidate("/sd/a.D64", &used), Err("Already in this set"));
        assert!(candidate("/SD/B.d64", &used).is_ok());
        for path in [
            "ftp://anonymous@other/SD/B.d64",
            "/SD/../B.d64",
            "/SD/?.d64",
            "B.d64",
        ] {
            assert!(candidate(path, &used).is_err());
        }
    }
}
