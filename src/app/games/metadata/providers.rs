//! Match by verified release ID or a unique title. Explicit choices are per grouped game.
use super::*;
use provider::sources::{self, Record};
use versions::Title;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::app::games) struct Preferences {
    gb: HashMap<String, Record>,
    scene: HashMap<String, Record>,
    ignore: HashSet<String>,
    lib_first: bool,
    wiki_first: bool,
    scene_first: bool,
}
impl Preferences {
    pub(in crate::app::games) fn has_choice(&self, id: &str) -> bool {
        self.gb.contains_key(id) || self.scene.contains_key(id) || self.ignore.contains(id)
    }
}
enum ResultSet {
    Imported(Vec<Record>),
    Results(String, Vec<Release>),
    Verified(String, Record),
    Cache(u64, bool),
    Cancel,
}
#[derive(Default)]
pub(super) struct Sources {
    imported: Vec<Record>,
    names: HashMap<String, Vec<usize>>,
    ids: HashMap<u32, usize>,
    games: HashMap<String, Record>,
    scene: HashMap<String, Record>,
    review: HashSet<String>,
    show: bool,
    options: bool,
    filter: usize,
    search: String,
    selected: Option<String>,
    term: String,
    results: Vec<Release>,
    preview: Option<Record>,
    worker: Option<JoinHandle<Result<ResultSet, String>>>,
    message: String,
    bytes: Option<u64>,
    confirm: bool,
}
fn facts(d: &Details) -> bool {
    [
        &d.year,
        &d.publisher,
        &d.developer,
        &d.genre,
        &d.description,
    ]
    .iter()
    .any(|v| !v.is_empty())
}
fn merge(info: &mut Option<Details>, r: &Record, wiki_first: bool) {
    if !facts(&r.details) {
        return;
    }
    let d = info.get_or_insert_with(|| r.details.clone());
    for (field, value) in [
        (&mut d.year, &r.details.year),
        (&mut d.publisher, &r.details.publisher),
        (&mut d.developer, &r.details.developer),
        (&mut d.genre, &r.details.genre),
    ] {
        if !value.is_empty() && (!wiki_first || field.is_empty()) {
            *field = value.clone()
        }
    }
}
fn cache_files(dir: &Path, clear: bool) -> Result<ResultSet, String> {
    let mut total = 0;
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((prefix, suffix)) = name.split_once('-') else {
            continue;
        };
        let ext = match prefix {
            "box" | "snap" | "fullbox" | "fullsnap" => ".png",
            "article" => ".txt",
            _ => continue,
        };
        if suffix
            .strip_suffix(ext)
            .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            if clear {
                fs::remove_file(entry.path()).map_err(|e| e.to_string())?
            } else if let Ok(m) = entry.metadata() {
                total += m.len()
            }
        }
    }
    Ok(ResultSet::Cache(total, clear))
}
impl Sources {
    pub(super) fn load(&mut self, dir: &Path) {
        let path = dir.join("gamebase64.json");
        self.worker = Some(std::thread::spawn(move || match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data)
                .map(ResultSet::Imported)
                .map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ResultSet::Cancel),
            Err(e) => Err(e.to_string()),
        }))
    }
    fn index(&mut self, rows: Vec<Record>) {
        self.imported = rows;
        self.names.clear();
        self.ids.clear();
        for (i, r) in self.imported.iter().enumerate() {
            if r.id != 0 {
                self.ids.insert(r.id, i);
            }
            self.names.entry(key(&r.details.title)).or_default().push(i);
        }
    }
    pub(super) fn clear_matches(&mut self) {
        self.games.clear();
        self.scene.clear();
        self.review.clear();
    }
    pub(super) fn resolve(
        &mut self,
        db: &Collection,
        t: &Title,
        c: &mut Correction,
        ambiguous: bool,
    ) {
        let id = &t.key;
        let prefs = &db.sources;
        let manual = db.corrections.get(id).is_some_and(|c| c.info.is_some());
        if let Some(record) = prefs.scene.get(id) {
            self.scene.insert(id.clone(), record.clone());
        }
        if prefs.ignore.contains(id) {
            return;
        }
        let entries = self
            .names
            .get(&key(&t.name))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let ids: HashSet<_> = t
            .members
            .iter()
            .filter_map(|&i| db.games[i].release.as_ref())
            .filter(|(r, _)| r.category == 16)
            .filter_map(|(r, _)| r.id.parse::<u32>().ok())
            .collect();
        let matched = if ids.is_empty() {
            if let [i] = entries {
                self.imported.get(*i)
            } else {
                None
            }
        } else if ids.len() == 1 {
            ids.iter()
                .next()
                .and_then(|n| self.ids.get(n))
                .map(|&i| &self.imported[i])
        } else {
            None
        };
        if let Some(r) = prefs.gb.get(id).or(matched) {
            let mut r = r.clone();
            if let Some(&i) = self.ids.get(&r.id) {
                let local = &self.imported[i];
                r.cover = local.cover.clone();
                r.snap = local.snap.clone();
            }
            if !manual {
                merge(&mut c.info, &r, prefs.wiki_first)
            }
            self.games.insert(id.clone(), r);
        } else if entries.len() > 1 || ids.len() > 1 || (ambiguous && !manual) {
            self.review.insert(id.clone());
        }
    }
    pub(super) fn has_shot(&self, id: &str) -> bool {
        self.games
            .get(id)
            .into_iter()
            .chain(self.scene.get(id))
            .any(|r| r.snap.is_some() || !r.image.is_empty())
    }
    pub(super) fn credits(&self, ui: &mut Ui, id: &str) {
        if let Some(r) = self.games.get(id)
            && r.id > 0
        {
            ui.hyperlink_to(format!("GameBase64 #{}", r.id), r.url());
        }
        if let Some(r) = self.scene.get(id) {
            ui.hyperlink_to(
                format!("CSDb #{} · {} · {} {}", r.id, r.kind, r.group, r.date),
                r.url(),
            );
        }
    }
    pub(super) fn open(&mut self, dir: &Path) {
        self.show = true;
        self.options = false;
        self.selected = None;
        self.confirm = false;
        if self.worker.is_none() {
            let dir = dir.to_owned();
            self.worker = Some(std::thread::spawn(move || cache_files(&dir, false)))
        }
    }
    pub(super) fn select(&mut self, id: &str, name: &str) {
        self.show = true;
        self.options = false;
        self.selected = Some(id.to_owned());
        self.term = name.to_owned();
        self.results.clear();
        self.preview = None;
        self.message.clear();
    }
}
pub(super) type Asset = (PathBuf, String, bool);
impl Metadata {
    pub(in crate::app::games) fn pick_asset(
        &self,
        db: &Collection,
        id: &str,
        shot: bool,
        ok: impl Fn(&Path) -> bool,
    ) -> Option<Asset> {
        let explicit = db.corrections.get(id).and_then(|c| c.art.as_deref());
        let stem = self.matched.get(id).and_then(|c| c.art.as_deref());
        self.choose_asset(db, id, shot, (stem, explicit), ok)
    }

    // Let Game details preview a draft using the same provider order as the shelf.
    pub(super) fn choose_asset(
        &self,
        db: &Collection,
        id: &str,
        shot: bool,
        (matched, explicit): (Option<&str>, Option<&str>),
        ok: impl Fn(&Path) -> bool,
    ) -> Option<Asset> {
        if explicit == Some("") {
            return None;
        }
        let gb = self.sources.games.get(id);
        let scene = self.sources.scene.get(id);
        let local = |p: &PathBuf| (p.clone(), String::new(), shot);
        let stem = explicit.or(matched);
        let lib = stem.map(|s| self.stem_asset(s, shot));
        let mut choices = Vec::with_capacity(6);
        if explicit.is_some() {
            choices.push(lib.clone())
        }
        if !shot {
            let mut boxes = [
                gb.and_then(|r| r.cover.as_ref()).map(local),
                lib.filter(|a| !a.2),
            ];
            if db.sources.lib_first {
                boxes.reverse()
            }
            choices.extend(boxes);
        }
        let remote = |r: &Record| {
            (!r.image.is_empty()).then(|| {
                (
                    self.dir
                        .join(format!("snap-{:x}.png", Sha256::digest(r.image.as_bytes()))),
                    r.image.clone(),
                    true,
                )
            })
        };
        if db.sources.scene_first {
            choices.push(scene.and_then(remote))
        }
        choices.push(gb.and_then(|r| r.snap.as_ref()).map(local));
        choices.push(gb.and_then(remote));
        choices.push(stem.map(|s| self.stem_asset(s, true)));
        if !db.sources.scene_first {
            choices.push(scene.and_then(remote))
        }
        choices.into_iter().flatten().find(|(p, _, _)| ok(p))
    }
    pub(in crate::app::games) fn art_label(
        &self,
        db: &Collection,
        t: &Title,
        shot: bool,
        ok: impl Fn(&Path) -> bool,
    ) -> Option<String> {
        if !shot && t.art.as_ref().is_some_and(|p| ok(p)) {
            return Some("Local cover".into());
        }
        let (_, stem, _) = self.pick_asset(db, &t.key, shot, ok)?;
        Some(
            if stem.is_empty() || stem.starts_with("https://gb64.com/") {
                "GameBase64 image".into()
            } else if stem.starts_with("https://csdb.dk/") {
                "CSDb screenshot".into()
            } else {
                format!("Libretro · {stem}")
            },
        )
    }
}

impl Sources {
    fn dashboard(
        &mut self,
        ui: &mut Ui,
        db: &mut Collection,
        index: &Index,
        matched: &HashMap<String, Correction>,
    ) -> bool {
        let mut dirty = false;
        let mut totals = [0usize; 4];
        let mut providers = [0usize; 5];
        let mut rows = vec![];
        let query = self.search.to_lowercase();
        for t in &index.titles {
            if db.games[t.members[0]].music() {
                continue;
            }
            let c = matched.get(&t.key);
            let allowed = !db
                .corrections
                .get(&t.key)
                .and_then(|v| v.art.as_ref())
                .is_some_and(String::is_empty);
            let lib = c
                .and_then(|v| v.art.as_ref())
                .is_some_and(|s| !s.is_empty());
            let gb = self.games.get(&t.key);
            let data = c.and_then(|v| v.info.as_ref()).is_some_and(facts);
            let art = t.art.is_some()
                || lib
                || allowed && (self.has_shot(&t.key) || gb.is_some_and(|r| r.cover.is_some()));
            for (n, yes) in providers.iter_mut().zip([
                t.art.is_some(),
                lib,
                gb.is_some(),
                self.scene.contains_key(&t.key),
                c.and_then(|v| v.info.as_ref())
                    .is_some_and(|d| d.id.starts_with('Q')),
            ]) {
                *n += usize::from(yes)
            }
            let flags = [true, !art, !data, self.review.contains(&t.key)];
            for (n, yes) in totals.iter_mut().zip(flags) {
                *n += usize::from(yes)
            }
            if !self.options
                && flags[self.filter]
                && (query.is_empty() || t.name.to_lowercase().contains(&query))
            {
                rows.push((t, flags))
            }
        }
        if !self.options {
            self.coverage(ui, totals, &rows);
            return false;
        }
        panels::section(ui, Glyph::Image, "Source matches", |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            ui.spacing_mut().interact_size.y = 21.;
            ui.small("Games can match multiple sources. Your edits and custom covers always take priority.");
            for (label, count) in ["Local covers", "Libretro", "GameBase64", "CSDb", "Wikidata"]
                .into_iter()
                .zip(providers)
            {
                ui.horizontal(|ui| {
                    ui.add_sized([110., 18.], egui::Label::new(label).halign(Align::Min));
                    let fraction = count as f32 / totals[0].max(1) as f32;
                    let (bar, _) = ui.allocate_exact_size(
                        vec2((ui.available_width() - 88.).max(50.), 6.),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(bar, 3., CARD());
                    if count > 0 {
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                bar.min,
                                vec2((fraction * bar.width()).max(3.), 6.),
                            ),
                            3.,
                            BLUE(),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.strong(count.to_string());
                    });
                });
            }
            ui.separator();
            ui.small("Prefer these sources over GameBase64");
            ui.vertical(|ui| {
                dirty |= ui
                    .checkbox(&mut db.sources.lib_first, "Libretro boxes")
                    .changed();
                dirty |= ui
                    .checkbox(&mut db.sources.wiki_first, "Wikidata credits")
                    .changed();
                dirty |= ui
                    .checkbox(&mut db.sources.scene_first, "CSDb screenshots")
                    .changed();
            });
        });
        dirty
    }

    fn storage(&mut self, ui: &mut Ui, dir: &Path) {
        let busy = self.worker.is_some();
        panels::section(ui, Glyph::Drive, "Local library", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Import GameBase64…"))
                    .on_hover_text(
                        "Replace the local index with a GameBase folder or named images.",
                    )
                    .clicked()
                {
                    let path = dir.join("gamebase64.json");
                    self.worker = Some(std::thread::spawn(move || {
                        let Some(folder) = pick::explorer_folder(
                            0,
                            Path::new(""),
                            "Choose a GameBase64 or artwork folder",
                            || true,
                        )?
                        else {
                            return Ok(ResultSet::Cancel);
                        };
                        let records = sources::import(&folder)?;
                        let data = serde_json::to_vec(&records).map_err(|e| e.to_string())?;
                        monkey_commander_infra::write_settings_file(&path, &data)
                            .map_err(|e| e.to_string())?;
                        Ok(ResultSet::Imported(records))
                    }))
                }
                ui.weak(format!("{} records", self.imported.len()));
            });
            ui.horizontal_wrapped(|ui| {
                if let Some(bytes) = self.bytes {
                    ui.label(format!("Media cache · {:.1} MB", bytes as f64 / 1048576.));
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(if self.confirm {
                                "Confirm clear"
                            } else {
                                "Clear cache…"
                            }),
                        )
                        .on_hover_text("Remove downloaded images and synopses only")
                        .clicked()
                    {
                        if self.confirm {
                            let path = dir.to_owned();
                            self.worker = Some(std::thread::spawn(move || cache_files(&path, true)))
                        }
                        self.confirm = !self.confirm;
                    }
                    if self.confirm {
                        ui.small("Remove downloaded images and synopses?");
                    }
                    if self.confirm && ui.button("Cancel").clicked() {
                        self.confirm = false
                    }
                }
            });
        });
    }

    fn coverage(&mut self, ui: &mut Ui, totals: [usize; 4], rows: &[(&Title, [bool; 4])]) {
        let labels = ["All games", "Missing artwork", "Missing details", "Review"];
        ui.columns(4, |columns| {
            for (i, col) in columns.iter_mut().enumerate() {
                let active = self.filter == i;
                let (rect, response) =
                    col.allocate_exact_size(vec2(col.available_width(), 68.), Sense::click());
                let p = col.painter();
                let accent = if active { BLUE() } else { theme::BORDER() };
                p.rect(
                    rect,
                    8.,
                    if active {
                        BLUE_SOFT()
                    } else if response.hovered() {
                        HOVER()
                    } else {
                        NAV_BG()
                    },
                    Stroke::new(1., accent),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    rect.left_top() + vec2(12., 7.),
                    Align2::LEFT_TOP,
                    totals[i],
                    semibold(21.),
                    if active { BLUE() } else { TEXT() },
                );
                p.text(
                    rect.left_bottom() + vec2(12., -9.),
                    Align2::LEFT_BOTTOM,
                    labels[i],
                    regular(12.),
                    TEXT_SOFT(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("{} {}", labels[i], totals[i]),
                    )
                });
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.filter = i;
                    col.ctx().request_repaint();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search games…")
                    .desired_width((ui.available_width() - 165.).max(90.)),
            );
            if !self.search.is_empty()
                && icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Clear search").clicked()
            {
                self.search.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak(format!("{} results", rows.len()));
            });
        });
        let height = (ui.ctx().content_rect().height() - 348.).clamp(116., 402.);
        inset_panel(ui, ui.available_width(), height, |ui| {
            self.coverage_results(ui, rows);
        });
    }

    fn coverage_results(&mut self, ui: &mut Ui, rows: &[(&Title, [bool; 4])]) {
        if rows.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(24.);
                ui.strong(if !self.search.is_empty() {
                    "No matching games"
                } else {
                    match self.filter {
                        1 => "No missing artwork",
                        2 => "No missing details",
                        3 => "Nothing to review",
                        _ => "No games in the library",
                    }
                });
            });
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt(("source-list", self.filter))
            .max_height(ui.available_height())
            .auto_shrink([false, false])
            .show_rows(ui, 32., rows.len(), |ui, range| {
                for i in range {
                    let (t, f) = rows[i];
                    ui.push_id(&t.key, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_height(32.);
                            let title_width = (ui.available_width() - 360.).max(0.);
                            ui.allocate_ui_with_layout(
                                vec2(title_width, 32.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_width(title_width);
                                    ui.add(
                                        egui::Label::new(RichText::new(&t.name).strong())
                                            .truncate(),
                                    )
                                    .on_hover_text(&t.name);
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Match…").clicked() {
                                    self.select(&t.key, &t.name);
                                }
                                for (missing, label) in [(f[2], "Details"), (f[1], "Artwork")] {
                                    let colour = if missing { TEXT_SOFT() } else { TEAL };
                                    let (r, hover) =
                                        ui.allocate_exact_size(vec2(88., 24.), Sense::hover());
                                    ui.painter().rect_filled(
                                        r,
                                        6.,
                                        if missing {
                                            NAV_BG()
                                        } else {
                                            mix(TEAL, CARD(), 0.87)
                                        },
                                    );
                                    ui.painter().text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        format!("{} {label}", if missing { "—" } else { "●" }),
                                        regular(12.),
                                        colour,
                                    );
                                    hover.on_hover_text(if missing {
                                        "Missing"
                                    } else {
                                        "Available"
                                    });
                                }
                                if f[3] {
                                    ui.colored_label(ORANGE, "Review");
                                }
                            });
                        });
                    });
                }
            });
    }

    fn chooser(&mut self, ui: &mut Ui, db: &mut Collection, t: &Title) -> bool {
        let mut dirty = false;
        let id = &t.key;
        let allow = !db.offline && self.worker.is_none();
        ui.horizontal_wrapped(|ui| {
            if ui.button("← Coverage").clicked() {
                self.selected = None
            }
            ui.label(RichText::new(&t.name).font(semibold(17.)));
            self.credits(ui, id);
        });
        panels::section(ui, Glyph::Image, "Matching preferences", |ui| {
            ui.horizontal_wrapped(|ui| {
                let automatic = !db.sources.ignore.contains(id)
                    && !db.sources.gb.contains_key(id)
                    && !db.sources.scene.contains_key(id);
                if ui
                    .selectable_label(automatic, "Automatic matching")
                    .clicked()
                {
                    db.sources.ignore.remove(id);
                    db.sources.gb.remove(id);
                    db.sources.scene.remove(id);
                    dirty = true;
                }
                if ui
                    .selectable_label(db.sources.ignore.contains(id), "Ignore GameBase64")
                    .clicked()
                {
                    db.sources.gb.remove(id);
                    db.sources.ignore.insert(id.clone());
                    dirty = true;
                }
                if db.sources.scene.contains_key(id) && ui.button("Unlink CSDb").clicked() {
                    db.sources.scene.remove(id);
                    dirty = true;
                }
            });
        });
        panels::section(ui, Glyph::Game, "Find a match", |ui| {
            if db.offline {
                ui.label("Offline · local records only");
            } else {
                ui.small("Search sends this title to Assembly64. Verify checks the release ID and title with the selected provider.");
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.term)
                        .desired_width((ui.available_width() - 345.).max(120.))
                        .hint_text("Game title"),
                );
                for (scene, label) in [(false, "Search GameBase64"), (true, "Search CSDb")] {
                    if ui.add_enabled(allow, egui::Button::new(label)).clicked() {
                        let term = self.term.clone();
                        let k = id.clone();
                        self.results.clear();
                        self.preview = None;
                        self.message.clear();
                        self.worker = Some(std::thread::spawn(move || {
                            sources::search(&term, scene).map(|v| ResultSet::Results(k, v))
                        }))
                    }
                }
            });
        });
        if let Some(r) = self.preview.as_ref() {
            let d = &r.details;
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to(
                    format!(
                        "{} #{} · {}",
                        if r.csdb { "CSDb" } else { "GameBase64" },
                        r.id,
                        d.title
                    ),
                    r.url(),
                );
                ui.label(if r.csdb {
                    format!("{} · {} {}", r.kind, r.group, r.date)
                } else {
                    format!("{}  {}  {}  {}", d.year, d.publisher, d.developer, d.genre)
                });
                if !r.image.is_empty() {
                    ui.small("Screenshot available");
                }
                if ui
                    .add_enabled(self.worker.is_none(), egui::Button::new("Use this match"))
                    .clicked()
                {
                    if r.csdb {
                        db.sources.scene.insert(id.clone(), r.clone());
                    } else {
                        db.sources.ignore.remove(id);
                        db.sources.gb.insert(id.clone(), r.clone());
                    }
                    self.message = format!("Linked {} · #{}", d.title, r.id);
                    dirty = true;
                }
            });
        }
        let mut link = None;
        let query = key(&self.term);
        egui::ScrollArea::vertical()
            .max_height(340.)
            .show(ui, |ui| {
                let mut seen = HashSet::new();
                for r in t
                    .members
                    .iter()
                    .filter_map(|&i| db.games[i].release.as_ref().map(|(r, _)| r))
                    .chain(&self.results)
                {
                    if !matches!(r.category, 0 | 16) || !seen.insert((r.category, &r.id)) {
                        continue;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(allow, egui::Button::new("Verify…"))
                            .clicked()
                        {
                            link = Some(r.clone())
                        }
                        ui.label(format!(
                            "{} #{} · {}  {}  {}",
                            if r.category == 0 {
                                "CSDb"
                            } else {
                                "GameBase64"
                            },
                            r.id,
                            r.name,
                            r.group.as_deref().unwrap_or(""),
                            r.released.as_deref().unwrap_or("")
                        ));
                    });
                }
                if !self.imported.is_empty() && !query.is_empty() {
                    ui.separator();
                    ui.strong("Local GameBase64");
                    let exact = self.names.get(&query);
                    let choices: Vec<_> = if let Some(v) = exact {
                        v.clone()
                    } else {
                        self.names
                            .iter()
                            .filter(|(name, _)| name.contains(&query))
                            .flat_map(|(_, v)| v.iter().copied())
                            .take(50)
                            .collect()
                    };
                    for i in choices {
                        let r = &self.imported[i];
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Use").clicked() {
                                db.sources.ignore.remove(id);
                                db.sources.gb.insert(id.clone(), r.clone());
                                self.message = "Local match saved".into();
                                dirty = true;
                            }
                            ui.label(format!(
                                "{} · #{}   {}   {}",
                                r.details.title, r.id, r.details.year, r.details.publisher
                            ));
                        });
                    }
                }
            });
        if let Some(r) = link {
            self.preview = None;
            let k = id.clone();
            self.message.clear();
            self.worker = Some(std::thread::spawn(move || {
                sources::verify(&r).map(|record| ResultSet::Verified(k, record))
            }));
        }
        dirty
    }
}
impl Library {
    pub(in crate::app::games) fn providers_ui(&mut self, ui: &mut Ui) {
        let mut dirty = false;
        let s = &mut self.metadata.sources;
        if s.worker.as_ref().is_some_and(|j| j.is_finished()) {
            match s
                .worker
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Source worker stopped".into()))
            {
                Ok(ResultSet::Imported(rows)) => {
                    s.message = format!("Indexed {} local records", rows.len());
                    s.index(rows);
                    self.covers.retain(|_, v| v.is_some());
                    self.metadata.sync(&self.db, &self.index);
                }
                Ok(ResultSet::Results(k, v)) if s.selected.as_ref() == Some(&k) => {
                    s.message = format!("{} Assembly64 results", v.len());
                    s.results = v;
                }
                Ok(ResultSet::Verified(k, r)) if s.selected.as_ref() == Some(&k) => {
                    s.preview = Some(r);
                }
                Ok(ResultSet::Cache(bytes, cleared)) => {
                    s.bytes = Some(bytes);
                    if cleared {
                        self.metadata.summaries.clear();
                        self.covers
                            .retain(|p, _| !p.starts_with(&self.metadata.dir));
                    }
                }
                Err(e) => {
                    s.message = e;
                }
                _ => {}
            }
        }
        let s = &mut self.metadata.sources;
        if s.worker.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        }
        let mut refresh = false;
        let mut retry = false;
        let mut online = false;
        if s.show {
            let modal = egui::Modal::new(Id::unique("game-sources")).show(ui.ctx(), |ui| {
                let bounds = ui.ctx().content_rect();
                ui.set_width((bounds.width()-64.).clamp(300., 846.));
                ui.spacing_mut().item_spacing.y = 8.;
                let busy = self.metadata.worker.is_some();
                let status = if self.db.offline { "Cached artwork and local data only" }
                    else if busy { "Updating artwork and game details…" }
                    else { "Manage covers, screenshots and game details" };
                if panels::header(ui,Glyph::Image,"Artwork & data",status) { s.show = false; }
                let selected = s.selected.as_ref().and_then(|id| self.index.titles.iter().find(|t| &t.key == id));
                if selected.is_none() {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut s.options,false,"Coverage");
                        ui.selectable_value(&mut s.options,true,"Sources & cache");
                        ui.with_layout(Layout::right_to_left(Align::Center),|ui| {
                            if s.worker.is_some() || busy {ui.spinner();}
                            ui.colored_label(if self.db.offline {TEXT_SOFT()} else {TEAL}, if self.db.offline {"Offline"} else {"Online sources enabled"});
                        });
                    });
                }
                let max_height = (bounds.height()-if selected.is_some() {136.} else {158.}).max(150.);
                let limit = if s.options { 386. } else { 560. };
                egui::ScrollArea::vertical().id_salt(("artwork-body",s.options,selected.is_some()))
                    .max_height(max_height.min(limit)).auto_shrink([false,selected.is_some()]).show(ui,|ui| {
                    ui.set_width((ui.available_width()-10.).max(250.));
                    if !s.message.is_empty() { ui.small(&s.message); }
                    if let Some(t) = selected {
                        if s.worker.is_some() {ui.spinner();}
                        dirty |= s.chooser(ui, &mut self.db, t);
                    } else {
                        if s.options {
                            ui.columns(2, |columns| {
                            dirty |= s.dashboard(&mut columns[0],&mut self.db,&self.index,&self.metadata.matched);
                            let ui = &mut columns[1];
                            panels::section(ui,Glyph::Download,"Downloads", |ui| {
                                if ui.checkbox(&mut self.db.offline,"Use cached artwork and data only").changed() {
                                    dirty = true;
                                    retry = true;
                                    online = !self.db.offline;
                                }
                                ui.horizontal_wrapped(|ui| {
                                    refresh = ui.add_enabled(!self.db.offline && !busy,egui::Button::new("Refresh indexes")).clicked();
                                    retry |= ui.button("Retry missing images").clicked();
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.hyperlink_to("Libretro C64 thumbnails","https://github.com/libretro-thumbnails/Commodore_-_64");
                                    ui.hyperlink_to("Wikidata · CC0","https://www.wikidata.org/");
                                });
                                if !self.metadata.message.is_empty() { ui.small(&self.metadata.message); }
                            });
                            s.storage(ui, &self.metadata.dir);
                            });
                        } else {
                            s.dashboard(ui,&mut self.db,&self.index,&self.metadata.matched);
                        }
                    }
                });
            });
            if modal.should_close() {
                s.show = false;
            }
        }
        if refresh || online {
            self.metadata.start(false, refresh);
        }
        if refresh || retry {
            self.covers.retain(|_, img| img.is_some());
        }
        if dirty {
            self.save()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn library() -> Library {
        let mut l = Library::default();
        l.db.games.push(Game {
            title: "Wizball".into(),
            files: vec!["Wizball.crt".into()],
            ..Default::default()
        });
        l.rebuild();
        l
    }
    fn example(id: u32) -> Record {
        Record {
            id,
            details: Details {
                title: "Wizball".into(),
                publisher: "Ocean".into(),
                ..Default::default()
            },
            cover: Some("box.png".into()),
            snap: Some("screen.png".into()),
            ..Default::default()
        }
    }
    #[test]
    fn duplicate_editions_require_review_and_manual_links_persist() {
        let mut l = library();
        let k = l.index.title(0).key.clone();
        l.metadata.sources.index(vec![example(1), example(2)]);
        l.rebuild();
        assert!(l.metadata.sources.review.contains(&k));
        assert!(l.metadata.details(&k).is_none());
        l.db.sources.gb.insert(k.clone(), example(2));
        l.db = serde_json::from_slice(&serde_json::to_vec(&l.db).unwrap()).unwrap();
        l.rebuild();
        assert_eq!(l.metadata.details(&k).unwrap().publisher, "Ocean");
        assert!(!l.metadata.sources.review.contains(&k));
        l.db.corrections.insert(
            k.clone(),
            Correction {
                art: Some(String::new()),
                info: Some(Details {
                    publisher: "Custom".into(),
                    ..Default::default()
                }),
            },
        );
        l.rebuild();
        assert_eq!(l.metadata.details(&k).unwrap().publisher, "Custom");
        assert!(l.metadata.pick_asset(&l.db, &k, false, |_| true).is_none());
    }
    #[test]
    fn priority_and_fallback() {
        let mut l = library();
        let k = l.index.title(0).key.clone();
        l.metadata.sources.index(vec![example(1)]);
        l.metadata.catalog = Catalog::new(
            vec![Artwork {
                stem: "Wizball".into(),
                cover: true,
                screenshot: true,
            }],
            vec![Details {
                title: "Wizball".into(),
                publisher: "Wiki".into(),
                year: "1987".into(),
                ..Default::default()
            }],
        );
        l.rebuild();
        let d = l.metadata.details(&k).unwrap();
        assert_eq!(d.publisher, "Ocean");
        assert_eq!(d.year, "1987");
        assert_eq!(
            l.metadata.pick_asset(&l.db, &k, false, |_| true).unwrap().0,
            PathBuf::from("box.png")
        );
        assert_eq!(
            l.metadata
                .pick_asset(&l.db, &k, false, |p| p != Path::new("box.png"))
                .unwrap()
                .1,
            "Wizball"
        );
        l.db.sources.lib_first = true;
        l.db.sources.wiki_first = true;
        l.rebuild();
        assert_eq!(l.metadata.details(&k).unwrap().publisher, "Wiki");
        assert_eq!(
            l.metadata.pick_asset(&l.db, &k, false, |_| true).unwrap().1,
            "Wizball"
        );
        assert_eq!(
            l.metadata.pick_asset(&l.db, &k, true, |_| true).unwrap().0,
            PathBuf::from("screen.png")
        );
    }
    #[test]
    fn dashboard_and_match_picker_render() {
        let mut l = library();
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        l.metadata.sources.show = true;
        let k = l.index.title(0).key.clone();
        for label in [
            "Coverage",
            "Match…",
            "Import GameBase64…",
            "CSDb screenshots",
            "Search CSDb",
        ] {
            l.metadata.sources.options = matches!(label, "Import GameBase64…" | "CSDb screenshots");
            if label == "Search CSDb" {
                l.metadata.sources.select(&k, "Wizball");
            }
            let mut visible = false;
            for _ in 0..4 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(740., 540.))),
                        ..Default::default()
                    },
                    |ui| l.providers_ui(ui),
                );
                out.textures_delta.clear();
                visible=out.shapes.iter().any(|s|matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text==label && s.clip_rect.contains(t.pos+t.galley.size()*0.5)));
            }
            assert!(visible, "Missing {label}");
        }
    }
}
