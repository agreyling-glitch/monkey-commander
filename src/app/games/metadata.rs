//! Optional, PC-only artwork and metadata. Matching never changes a launch target.
use super::*;
mod providers;
use monkey_commander_infra::game_metadata::{self as provider, Artwork, Details};
pub(super) use providers::Preferences;
use sha2::{Digest, Sha256};

fn key(s: &str) -> String {
    let s = s.trim().to_lowercase();
    let s = if let Some(rest) = s.strip_suffix(", the") {
        format!("the {rest}")
    } else {
        s
    };
    s.replace('&', "and")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '+')
        .collect()
}
fn stem_title(stem: &str) -> &str {
    stem.split(" (").next().unwrap_or(stem)
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub(super) struct Correction {
    // None follows automatic matching. An empty stem suppresses online images.
    art: Option<String>,
    info: Option<Details>,
}
#[derive(Default)]
struct Catalog {
    art: Vec<Artwork>,
    info: Vec<Details>,
    snap_only: HashSet<String>,
    images: HashMap<String, usize>,
    facts: HashMap<String, usize>,
}
impl Catalog {
    fn new(mut art: Vec<Artwork>, mut info: Vec<Details>) -> Self {
        art.sort_by_cached_key(|a| {
            (
                !a.cover,
                a.stem.contains("(Alt"),
                a.stem.len(),
                a.stem.clone(),
            )
        });
        info.sort_by_cached_key(|d| d.title.to_lowercase());
        let mut images = HashMap::new();
        let mut facts = HashMap::new();
        for (i, a) in art.iter().enumerate() {
            images.entry(key(stem_title(&a.stem))).or_insert(i);
            images.insert(key(&a.stem), i);
        }
        for (i, d) in info.iter().enumerate() {
            // Never silently choose between two games with the same name.
            facts
                .entry(key(&d.title))
                .and_modify(|j| *j = usize::MAX)
                .or_insert(i);
        }
        let snap_only = art
            .iter()
            .filter(|a| !a.cover)
            .map(|a| a.stem.clone())
            .collect();
        Self {
            art,
            info,
            images,
            facts,
            snap_only,
        }
    }
    fn lookup(&self, name: &str, custom: Option<&Correction>) -> Correction {
        let id = key(name);
        Correction {
            art: custom
                .and_then(|c| c.art.clone())
                .or_else(|| self.images.get(&id).map(|&i| self.art[i].stem.clone())),
            info: custom
                .and_then(|c| c.info.clone())
                .or_else(|| self.facts.get(&id).and_then(|&i| self.info.get(i)).cloned()),
        }
    }
}
fn cache<T: Serialize + serde::de::DeserializeOwned>(
    path: &Path,
    offline: bool,
    refresh: bool,
    fetch: fn() -> Result<Vec<T>, String>,
) -> (Vec<T>, String) {
    let old = fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Vec<T>>(&data).ok())
        .unwrap_or_default();
    if offline || (!refresh && !old.is_empty()) {
        return (old, String::new());
    }
    match fetch() {
        Ok(new) => {
            let result = serde_json::to_vec(&new)
                .map_err(|e| e.to_string())
                .and_then(|bytes| {
                    monkey_commander_infra::write_settings_file(path, &bytes)
                        .map_err(|e| e.to_string())
                });
            (new, result.err().unwrap_or_default())
        }
        Err(e) => (old, e),
    }
}
fn catalog(
    dir: PathBuf,
    offline: bool,
    refresh: bool,
    early: Option<std::sync::mpsc::Sender<Catalog>>,
) -> (Catalog, String) {
    if let Err(e) = fs::create_dir_all(&dir) {
        return (Catalog::default(), e.to_string());
    }
    let (a, x) = cache(
        &dir.join("libretro.json"),
        offline,
        refresh,
        provider::artwork,
    );
    if let Some(tx) = early
        && !a.is_empty()
    {
        let _ = tx.send(Catalog::new(a.clone(), vec![]));
    }
    let (d, y) = cache(
        &dir.join("wikidata.json"),
        offline,
        refresh,
        provider::details,
    );
    let mut message = format!("{} artwork names · {} game records", a.len(), d.len());
    if !x.is_empty() {
        message.push_str(&format!(" · Libretro: {x}"))
    }
    if !y.is_empty() {
        message.push_str(&format!(" · Wikidata: {y}"))
    }
    (Catalog::new(a, d), message)
}
struct Editor {
    id: String,
    name: String,
    search: String,
    choice: Correction,
    details: Details,
    modified: bool,
    use_online: bool,
}
#[derive(Default)]
pub(super) struct Metadata {
    sources: providers::Sources,
    dir: PathBuf,
    catalog: Catalog,
    worker: Option<JoinHandle<(Catalog, String)>>,
    early: Option<std::sync::mpsc::Receiver<Catalog>>,
    reading: Option<(String, JoinHandle<Result<String, String>>)>,
    summaries: HashMap<String, Result<String, String>>,
    message: String,
    matched: HashMap<String, Correction>,
    editor: Option<Editor>,
    shot: Option<String>,
    pub genre: String,
}
impl Metadata {
    pub fn needs_init(&self) -> bool {
        self.dir.as_os_str().is_empty()
    }
    pub(super) fn show_cover(&mut self) {
        self.shot = None;
    }
    pub fn viewing(&self, key: &str) -> bool {
        self.shot.as_deref() == Some(key)
    }
    fn start(&mut self, offline: bool, refresh: bool) {
        if self.dir.as_os_str().is_empty() || self.worker.is_some() {
            return;
        }
        let dir = self.dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.early = Some(rx);
        let early = self.catalog.info.is_empty().then_some(tx);
        self.worker = Some(std::thread::spawn(move || {
            catalog(dir, offline, refresh, early)
        }));
    }
    pub fn init(&mut self, root: &Path, offline: bool) {
        self.dir = root.join("Game metadata");
        self.sources.load(&self.dir);
        self.start(offline, false);
    }
    pub fn sync(&mut self, db: &Collection, index: &Index) {
        self.matched.clear();
        self.sources.clear_matches();
        for t in &index.titles {
            if db.games[t.members[0]].music() && !db.corrections.contains_key(&t.key) {
                continue;
            }
            let mut c = self.catalog.lookup(&t.name, db.corrections.get(&t.key));
            self.sources.resolve(
                db,
                t,
                &mut c,
                self.catalog.facts.get(&key(&t.name)) == Some(&usize::MAX),
            );
            if c.art.is_some() || c.info.is_some() {
                self.matched.insert(t.key.clone(), c);
            }
        }
    }
    pub fn genre_filter(&mut self, ui: &mut Ui) {
        if self.matched.is_empty() {
            return;
        }
        let genre = if self.genre.is_empty() { "All genres" } else { &self.genre };
        let label = elide_with_suffix(ui.painter(), genre, &regular(14.), 80., "…");
        egui::ComboBox::from_id_salt("genre")
            .width(115.)
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.genre, String::new(), "All genres");
                let genres: std::collections::BTreeSet<_> = self
                    .matched
                    .values()
                    .filter_map(|m| m.info.as_ref())
                    .map(|d| &d.genre)
                    .filter(|s| !s.is_empty())
                    .collect();
                for genre in genres {
                    ui.selectable_value(&mut self.genre, genre.clone(), genre);
                }
            });
    }
    pub(super) fn summary(&self, id: &str) -> String {
        let Some(d) = self.details(id) else {
            return String::new();
        };
        [&d.year, &d.genre, &d.publisher]
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · ")
    }
    pub fn details(&self, id: &str) -> Option<&Details> {
        self.matched.get(id)?.info.as_ref()
    }
    fn asset(&self, id: &str, shot: bool) -> Option<(PathBuf, String, bool)> {
        let stem = self
            .matched
            .get(id)?
            .art
            .as_ref()
            .filter(|s| !s.is_empty())?;
        let shot = shot || self.catalog.snap_only.contains(stem);
        let kind = if shot { "snap" } else { "box" };
        let path = self
            .dir
            .join(format!("{kind}-{:x}.png", Sha256::digest(stem.as_bytes())));
        Some((path, stem.clone(), shot))
    }
    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        db: &mut Collection,
        index: &Index,
    ) -> bool {
        let mut retry = false;
        if let Some(cat) = self.early.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.catalog = cat;
            self.sync(db, index);
            retry = true;
        }
        if self.reading.as_ref().is_some_and(|(_, j)| j.is_finished()) {
            let (name, j) = self.reading.take().unwrap();
            self.summaries.insert(
                name,
                j.join()
                    .unwrap_or_else(|_| Err("Synopsis worker stopped".into())),
            );
        }
        if self.worker.as_ref().is_some_and(|j| j.is_finished()) {
            if let Ok((catalog, message)) = self.worker.take().unwrap().join() {
                self.catalog = catalog;
                self.message = message;
                self.sync(db, index);
                retry = true
            } else {
                self.message = "Catalogue worker stopped".into();
            }
        }
        if self.worker.is_some() || self.reading.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        retry
    }

    pub fn artwork_button(&mut self, ui: &mut Ui) {
        if ui.button(if self.worker.is_some() { "Artwork · loading…" } else { "Artwork & data…" }).clicked() {
            self.sources.open(&self.dir);
            ui.close();
        }
    }
}
// Keep the original provider PNG alongside the shelf thumbnail so zooming
// never needs a second request. Older caches contain only the thumbnail.
pub(super) fn original(
    path: &Path,
    stem: &str,
    shot: bool,
    offline: bool,
) -> Result<image::DynamicImage, String> {
    let full = path.with_file_name(format!(
        "full{}",
        path.file_name().unwrap().to_string_lossy()
    ));
    if let Ok(data) = read(&full, 12 * 1024 * 1024)
        && let Ok(img) = preview::decode_photo("png", data)
    {
        return Ok(img);
    }
    if offline {
        return Err("Original image is not cached".into());
    }
    let data = if stem.starts_with("https://") {
        provider::sources::image(stem)?
    } else {
        provider::image(stem, shot)?
    };
    let img = preview::decode_photo("png", data.clone()).map_err(|e| e.to_string())?;
    monkey_commander_infra::write_settings_file(&full, &data).map_err(|e| e.to_string())?;
    Ok(img)
}
pub(super) fn online_image(
    path: &Path,
    stem: &str,
    shot: bool,
    offline: bool,
) -> Result<egui::ColorImage, String> {
    if let Ok(img) = thumbnail(path, None) {
        return Ok(img);
    }
    let img = original(path, stem, shot, offline)?.thumbnail(500, 500);
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    monkey_commander_infra::write_settings_file(path, bytes.get_ref())
        .map_err(|e| e.to_string())?;
    let img = img.into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}
impl Collection {
    // A rescan may rediscover a neighbouring image, even on a new version.
    pub(super) fn set_local_cover(&mut self, title: &versions::Title, path: Option<PathBuf>) {
        if path.is_some() {
            self.prefer_downloaded.remove(&title.key);
        } else {
            self.prefer_downloaded.insert(title.key.clone());
        }
        for &i in &title.members {
            self.games[i].art = path.clone();
        }
    }
    pub(super) fn restore_cover(&mut self, title: &versions::Title) {
        self.set_local_cover(title, None);
        if let Some(c) = self.corrections.get_mut(&title.key)
            && c.art.as_deref() == Some("")
        {
            c.art = None;
            if c.info.is_none() {
                self.corrections.remove(&title.key);
            }
        }
    }
}
impl Library {
    pub(super) fn metadata_line(&mut self, ui: &mut Ui) {
        let t = self.index.title(self.selected);
        let id = &t.key;
        if self.db.inspector {
            let viewing = self.metadata.viewing(id);
            let available = self
                .metadata
                .pick_asset(&self.db, id, true, |_| true)
                .is_some();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                ui.spacing_mut().button_padding.x = 3.;
                let width = ui.available_width();
                for (shot, label, w) in [
                    (false, "Cover", width * 0.4 - 2.),
                    (true, "Screenshot", width * 0.6 - 2.),
                ] {
                    let active = viewing == shot;
                    let text = RichText::new(label).strong();
                    let button = if active {
                        egui::Button::new(text.color(theme::on_accent(BLUE()))).fill(BLUE())
                    } else {
                        egui::Button::new(text)
                    }
                    .selected(active)
                    .min_size(vec2(w, 30.));
                    if ui
                        .add_enabled(!shot || available, button)
                        .on_disabled_hover_text("No screenshot source is linked to this game")
                        .on_hover_text(if shot {
                            "Show gameplay screenshot"
                        } else {
                            "Show cover artwork"
                        })
                        .clicked()
                    {
                        self.metadata.shot = shot.then(|| id.clone());
                    }
                }
            });
        }
        let mut actions = |ui: &mut Ui| {
            if ui
                .button("Details…")
                .on_hover_text("Match artwork, correct metadata or enter your own details")
                .clicked()
            {
                let current = self.metadata.details(id).cloned().unwrap_or_default();
                self.metadata.editor = Some(Editor {
                    id: id.clone(),
                    name: t.name.clone(),
                    search: t.name.clone(),
                    choice: self.db.corrections.get(id).cloned().unwrap_or_default(),
                    details: current,
                    modified: false,
                    use_online: false,
                });
            }
            if ui.button("Enlarge · F3").clicked() {
                self.viewer.open(id, self.metadata.viewing(id));
            }
            if self.db.inspector && !self.db.games[self.selected].music() && ui.button("Match sources…").clicked() {
                self.metadata.sources.select(id, &t.name);
            }
        };
        actions(ui);
    }
    pub(super) fn match_sources(&mut self) {
        let title = self.index.title(self.selected);
        self.metadata.sources.select(&title.key, &title.name);
    }
    pub(super) fn inspector_credits(&mut self, ui: &mut Ui) {
        let t = self.index.title(self.selected);
        let id = &t.key;
        let art = self
            .metadata
            .matched
            .get(id)
            .and_then(|m| m.art.as_ref())
            .filter(|s| !s.is_empty());
        if self.db.inspector && self.tab == 0 {
            if let Some(d) = self.metadata.details(id) {
                if !d.developer.is_empty() {
                    ui.label(format!("Developer · {}", d.developer));
                }
                if !d.description.is_empty() {
                    ui.label(&d.description);
                }
                if d.id.starts_with('Q') && d.id[1..].parse::<u64>().is_ok() {
                    ui.hyperlink_to(
                        "Wikidata",
                        format!("https://www.wikidata.org/wiki/{}", d.id),
                    );
                }
            }
            if let Some(name) = self.metadata.details(id).map(|d| d.article.clone())
                && let Some(url) = provider::article_url(&name)
            {
                if let Some(Ok(body)) = self.metadata.summaries.get(&name) {
                    ui.label(body);
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to("Wikipedia contributors", url);
                        ui.hyperlink_to(
                            "CC BY-SA 4.0",
                            "https://creativecommons.org/licenses/by-sa/4.0/",
                        );
                        if ui.button("Hide").clicked() {
                            self.metadata.summaries.remove(&name);
                        }
                    });
                } else {
                    if let Some(Err(e)) = self.metadata.summaries.get(&name) {
                        ui.small(e);
                    }
                    if ui
                        .add_enabled(
                            self.metadata.reading.is_none(),
                            egui::Button::new("Read synopsis · Wikipedia"),
                        )
                        .clicked()
                    {
                        let path = self
                            .metadata
                            .dir
                            .join(format!("article-{:x}.txt", Sha256::digest(name.as_bytes())));
                        let offline = self.db.offline;
                        self.metadata.reading = Some((
                            name.clone(),
                            std::thread::spawn(move || {
                                if let Ok(s) = fs::read_to_string(&path) {
                                    return Ok(s);
                                }
                                if offline {
                                    return Err("Synopsis not cached".into());
                                }
                                let s = provider::synopsis(&name)?;
                                monkey_commander_infra::write_settings_file(&path, s.as_bytes())
                                    .map_err(|e| e.to_string())?;
                                Ok(s)
                            }),
                        ));
                    }
                }
            }
            self.metadata.sources.credits(ui, id);
            if let Some(label) =
                self.metadata
                    .art_label(&self.db, t, self.metadata.viewing(id), |p| {
                        !matches!(self.covers.get(p), Some(None))
                    })
            {
                ui.small(label);
            } else if art.is_some() || self.metadata.sources.has_shot(id) {
                if ui.button("Image unavailable · Retry").clicked() {
                    self.covers.retain(|_, v| v.is_some())
                }
            }
        }
    }
    pub(super) fn edit_metadata(&mut self, ui: &mut Ui) {
        let Some(edit) = &mut self.metadata.editor else {
            return;
        };
        let mut save = false;
        let mut close = false;
        let cat = &self.metadata.catalog;
        let modal = egui::Modal::new(Id::unique("game-metadata-editor")).show(ui.ctx(), |ui| {
            ui.set_width(510.);
            ui.heading(format!("Game details · {}", edit.name));
            ui.horizontal(|ui| {
                ui.label("Find a match");
                ui.add(
                    egui::TextEdit::singleline(&mut edit.search)
                        .desired_width(265.)
                        .char_limit(100),
                );
                if ui
                    .button("Reset")
                    .on_hover_text("Return to automatic matching when saved")
                    .clicked()
                {
                    edit.choice = Default::default();
                    edit.details = cat.lookup(&edit.name, None).info.unwrap_or_default();
                    edit.modified = false;
                    edit.use_online = false;
                }
            });
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 180.).max(210.))
                .show(ui, |ui| {
                    let query = key(&edit.search);
                    ui.separator();
                    ui.strong("Artwork");
                    let current = edit
                        .choice
                        .art
                        .as_ref()
                        .map(|s| if s.is_empty() { "None" } else { s.as_str() })
                        .unwrap_or("Automatic");
                    egui::ComboBox::from_id_salt("choose-art")
                        .width(470.)
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut edit.choice.art, None, "Automatic");
                            ui.selectable_value(
                                &mut edit.choice.art,
                                Some(String::new()),
                                "No online artwork",
                            );
                            for item in cat
                                .art
                                .iter()
                                .filter(|a| key(&a.stem).contains(&query))
                                .take(80)
                            {
                                let label = if item.cover {
                                    item.stem.clone()
                                } else {
                                    format!("{} · screenshot only", item.stem)
                                };
                                ui.selectable_value(
                                    &mut edit.choice.art,
                                    Some(item.stem.clone()),
                                    label,
                                );
                            }
                        });
                    if self
                        .index
                        .titles
                        .iter()
                        .any(|t| t.key == edit.id && t.art.is_some())
                    {
                        ui.checkbox(
                            &mut edit.use_online,
                            "Replace my local cover link with the online match",
                        );
                    }
                    ui.separator();
                    ui.strong("Wikidata match");
                    egui::ComboBox::from_id_salt("choose-info")
                        .width(470.)
                        .selected_text(if edit.details.title.is_empty() {
                            "Manual entry"
                        } else {
                            &edit.details.title
                        })
                        .show_ui(ui, |ui| {
                            if ui.button("Clear details").clicked() {
                                edit.details = Details::default();
                                edit.modified = true;
                                ui.close();
                            }
                            for d in cat
                                .info
                                .iter()
                                .filter(|d| key(&d.title).contains(&query))
                                .take(80)
                            {
                                if ui
                                    .selectable_label(
                                        edit.details.id == d.id,
                                        format!(
                                            "{} · {} · {} · {}",
                                            d.title, d.year, d.publisher, d.id
                                        ),
                                    )
                                    .clicked()
                                {
                                    edit.details = d.clone();
                                    edit.modified = true;
                                }
                            }
                        });
                    for (label, field) in [
                        ("Year", &mut edit.details.year),
                        ("Genre", &mut edit.details.genre),
                        ("Publisher", &mut edit.details.publisher),
                        ("Developer", &mut edit.details.developer),
                    ] {
                        ui.horizontal(|ui| {
                            ui.add_sized([84., 23.], egui::Label::new(label));
                            edit.modified |= ui
                                .add(
                                    egui::TextEdit::singleline(field)
                                        .desired_width(378.)
                                        .char_limit(130),
                                )
                                .changed();
                        });
                    }
                    ui.label("Description");
                    edit.modified |= ui
                        .add(
                            egui::TextEdit::multiline(&mut edit.details.description)
                                .desired_width(470.)
                                .desired_rows(3)
                                .char_limit(3000),
                        )
                        .changed();
                });
            ui.separator();
            ui.horizontal(|ui| {
                save = ui.button("Save details").clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if save {
            let mut e = self.metadata.editor.take().unwrap();
            if e.modified {
                e.choice.info = Some(e.details);
            }
            if e.use_online
                && let Some(title) = self.index.titles.iter().find(|t| t.key == e.id)
            {
                self.db.set_local_cover(title, None);
            }
            if e.choice.art.is_none() && e.choice.info.is_none() {
                self.db.corrections.remove(&e.id);
            } else {
                self.db.corrections.insert(e.id, e.choice);
            }
            self.metadata.shot = None;
            self.save();
        } else if close || modal.should_close() {
            self.metadata.editor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toolbar_fits_one_row_with_genres_and_optional_device() {
        let device = UltimateTarget {
            live: Default::default(),
            wake: None,
            site: url::Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
            name: "Living room Ultimate".into(),
            http_port: 80,
            client: Arc::new(monkey_commander_infra::ultimate::UltimateClient::new("127.0.0.1", 80, "").unwrap()),
        };
        for targets in [&[][..], std::slice::from_ref(&device)] {
            for width in [720., 800., 840., 1000., 1200.] {
                let ctx = egui::Context::default();
                theme::apply(&ctx, &Default::default());
                let mut lib = Library::default();
                lib.metadata.matched.insert("example".into(), Correction::default());
                lib.query = "Example".into();
                lib.sort = 2;
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 540.))),
                    ..Default::default()
                }, |ui| { lib.show(ui, targets, Path::new("")); });
                output.textures_delta.clear();
                let text = |label: &str| output.shapes.iter().find_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else { return None };
                    (t.galley.job.text == label).then(|| Rect::from_min_size(t.pos, t.galley.size()))
                }).unwrap_or_else(|| panic!("Missing {label} at {width}"));
                let rect = |id| ctx.read_response(id).unwrap().rect;
                let controls = [
                    rect(Id::unique(("library-view", true))),
                    rect(Id::unique("game-search")),
                    text("All genres"),
                    text("Most played"),
                    rect(Id::unique(("library-menu", "Add games"))),
                    rect(Id::unique(("library-menu", "Manage"))),
                ];
                assert!(controls[1].width() >= 90., "{width}: {controls:?}");
                assert!(controls.windows(2).all(|pair| pair[0].right() <= pair[1].left()
                    && (pair[0].center().y - pair[1].center().y).abs() < 5.), "{width}: {controls:?}");
            }
        }
    }

    #[test]
    fn restore_returns_to_same_match_across_versions_and_rescans() {
        let mut lib = Library::default();
        lib.db.games = group(vec![
            "Example.crt".into(),
            "Example.prg".into(),
            "Example.png".into(),
        ]);
        lib.rebuild();
        let title = lib.index.title(0);
        assert_eq!(title.members.len(), 2);
        let id = title.key.clone();
        lib.db.corrections.insert(
            id.clone(),
            Correction {
                art: Some("Example (Europe)".into()),
                info: Some(Details {
                    year: "1986".into(),
                    ..Default::default()
                }),
            },
        );
        lib.db.set_local_cover(title, Some("personal.jpg".into()));
        lib.rebuild();
        let original = lib.metadata.asset(&id, false).unwrap();
        assert_eq!(
            lib.index.title(0).art.as_deref(),
            Some(Path::new("personal.jpg"))
        );
        lib.db.restore_cover(lib.index.title(0));
        assert!(lib.db.games.iter().all(|g| g.art.is_none()));
        lib.db = serde_json::from_slice(&serde_json::to_vec(&lib.db).unwrap()).unwrap();
        lib.db.merge(group(vec![
            "Example.prg".into(),
            "Example.d64".into(),
            "Example.png".into(),
        ]));
        lib.rebuild();
        assert!(lib.index.title(0).art.is_none());
        assert_eq!(
            lib.metadata.pick_asset(&lib.db, &id, false, |_| true),
            Some(original)
        );
        assert_eq!(lib.metadata.details(&id).unwrap().year, "1986");
        lib.db
            .set_local_cover(lib.index.title(0), Some("new.jpg".into()));
        lib.rebuild();
        assert_eq!(
            lib.index.title(0).art.as_deref(),
            Some(Path::new("new.jpg"))
        );
    }

    #[test]
    fn inspector_switch_preserves_custom_cover() {
        let mut lib = Library::default();
        lib.db.inspector = true;
        lib.db.games.push(Game {
            title: "Example".into(),
            files: vec!["example.crt".into()],
            art: Some("local.png".into()),
            ..Default::default()
        });
        lib.metadata.catalog = Catalog::new(
            vec![Artwork {
                stem: "Example".into(),
                cover: true,
                screenshot: true,
            }],
            vec![],
        );
        lib.rebuild();
        let id = lib.index.title(0).key.clone();
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        for (label, shot) in [("Screenshot", true), ("Cover", false)] {
            let mut pos = None;
            for frame in 0..4 {
                let events = if frame >= 2 {
                    let p = pos.expect("visible artwork choice");
                    vec![
                        egui::Event::PointerMoved(p),
                        egui::Event::PointerButton {
                            pos: p,
                            button: egui::PointerButton::Primary,
                            pressed: frame == 2,
                            modifiers: Default::default(),
                        },
                    ]
                } else {
                    vec![]
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(198.);
                        lib.metadata_line(ui);
                    },
                );
                out.textures_delta.clear();
                for s in out.shapes {
                    if let egui::Shape::Text(t) = s.shape
                        && t.galley.job.text == label
                    {
                        pos = Some(t.pos + t.galley.size() * 0.5);
                    }
                }
            }
            assert_eq!(lib.metadata.viewing(&id), shot);
            assert_eq!(lib.db.games[0].art.as_deref(), Some(Path::new("local.png")));
        }
    }
    #[test]
    fn editor_saves_title_corrections_and_preserves_local_cover() {
        let mut lib = Library::default();
        let mut game = Game {
            title: "Example".into(),
            files: vec!["example.prg".into()],
            ..Default::default()
        };
        game.art = Some("manual.jpg".into());
        lib.db.games.push(game);
        lib.rebuild();
        let id = lib.index.title(0).key.clone();
        lib.metadata.editor = Some(Editor {
            id: id.clone(),
            name: "Example".into(),
            search: "Example".into(),
            choice: Correction::default(),
            details: Details {
                year: "1987".into(),
                ..Default::default()
            },
            modified: true,
            use_online: false,
        });
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let mut pos = None;
        for frame in 0..6 {
            let events = if frame >= 4 {
                let pt = pos.expect("Save must be visible");
                vec![
                    egui::Event::PointerMoved(pt),
                    egui::Event::PointerButton {
                        pos: pt,
                        button: egui::PointerButton::Primary,
                        pressed: frame == 4,
                        modifiers: Default::default(),
                    },
                ]
            } else {
                vec![]
            };
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(740., 540.))),
                    events,
                    ..Default::default()
                },
                |ui| lib.edit_metadata(ui),
            );
            out.textures_delta.clear();
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape
                    && t.galley.job.text == "Save details"
                {
                    let r = Rect::from_min_size(t.pos, t.galley.size());
                    if s.clip_rect.contains(r.center()) && r.bottom() <= 540. {
                        pos = Some(r.center())
                    }
                }
            }
        }
        assert!(lib.metadata.editor.is_none());
        let data = serde_json::to_vec(&lib.db).unwrap();
        lib.db = serde_json::from_slice(&data).unwrap();
        lib.rebuild();
        assert_eq!(lib.metadata.details(&id).unwrap().year, "1987");
        assert_eq!(
            lib.index.title(0).art.as_deref(),
            Some(Path::new("manual.jpg"))
        );
    }
    #[test]
    fn matching_is_conservative_and_overrides_are_independent() {
        let art = vec![Artwork {
            stem: "Sample, The (Europe)".into(),
            cover: true,
            screenshot: true,
        }];
        let d = Details {
            title: "The Sample".into(),
            year: "1987".into(),
            ..Default::default()
        };
        let cat = Catalog::new(art, vec![d.clone(), d.clone()]);
        let matched = cat.lookup("The SAMPLE", None);
        assert!(matched.art.is_some());
        assert!(matched.info.is_none());
        assert!(cat.lookup("The Sample II", None).art.is_none());
        let c = Correction {
            art: None,
            info: Some(d.clone()),
        };
        let fixed = cat.lookup("The Sample", Some(&c));
        assert_eq!(fixed.info, Some(d));
        assert_eq!(fixed.art, matched.art);
    }
}
