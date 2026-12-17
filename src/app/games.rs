//! PC-side catalogue. Scanning never writes to the source folders.
use super::*;
mod inspector;
mod panels;
mod metadata;
mod states;
pub(super) use states::FreezeStatus;
mod versions;
mod viewer;
use monkey_commander_domain::remote as url;
use monkey_commander_infra::{
    assembly64::{self, File, Release},
    ftp, pick,
    ultimate::{Drive, MediaAction, MediaSource},
};
use remote::UltimateTarget;
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread::JoinHandle,
};
use versions::{Index, MUSIC, PRIORITIES};

#[derive(Default, Serialize, Deserialize, Clone)]
struct Game {
    title: String,
    files: Vec<PathBuf>,
    release: Option<(Release, File)>,
    art: Option<PathBuf>,
    favourite: bool,
    played: i64,
    plays: u64,
    profile: Option<PathBuf>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    preferred: bool,
    #[serde(default)]
    base: Option<PathBuf>,
    #[serde(skip)]
    digest: Option<[u8; 32]>,
}
fn ext(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_uppercase()
}
impl Game {
    fn source(&self) -> usize {
        if self.release.is_some() {
            5
        } else if is_remote(&self.files[0]) {
            3
        } else {
            4
        }
    }
    fn format(&self) -> String {
        let mut s = ext(&self.files[0]);
        if self.files.len() > 1 {
            s.push_str(&format!(" × {}", self.files.len()))
        }
        s
    }
    fn date(played: i64) -> String {
        if played == 0 {
            return "Never".into();
        }
        chrono::DateTime::from_timestamp(played, 0)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%d %b %Y")
                    .to_string()
            })
            .unwrap_or_default()
    }
}
const FILTERS: [&str; 7] = [
    "All games",
    "Favourites",
    "Recently played",
    "Ultimate SD",
    "Local PC",
    "Assembly64",
    "Music",
];
#[derive(Default, Serialize, Deserialize)]
struct Collection {
    #[serde(default)]
    action_replay: Option<PathBuf>,
    games: Vec<Game>,
    inspector: bool,
    #[serde(default)]
    priority: usize,
    #[serde(default)]
    schema: u8,
    #[serde(default)]
    corrections: HashMap<String, metadata::Correction>,
    #[serde(default)]
    prefer_downloaded: HashSet<String>,
    #[serde(default)]
    offline: bool,
    #[serde(default)]
    sources: metadata::Preferences,
}
impl Collection {
    fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        monkey_commander_infra::write_settings_file(path, &bytes).map_err(|e| e.to_string())
    }
    fn load(path: &Path) -> Result<Self, String> {
        let data = match fs::read(path) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    schema: 2,
                    ..Self::default()
                });
            }
            Err(e) => return Err(e.to_string()),
        };
        let mut db: Self = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        if db.games.iter().any(|g| {
            g.files.is_empty() || g.files.iter().any(|p| MediaAction::for_path(p).is_none())
        }) {
            return Err("Invalid game library entry".into());
        }
        if db.schema > 2 {
            return Err("This catalogue requires a newer Monkey Commander.".into());
        }
        if db.schema < 2 {
            let backup = path.with_extension("before-versions.json");
            if !backup.exists() {
                monkey_commander_infra::write_new_file(&backup, &data)
                    .map_err(|e| format!("Could not back up library: {e}"))?;
            }
            // The old profile field described one launchable entry. Preserve
            // explicit choices when several versions have different profiles.
            db.schema = 2;
            db.save(path)?;
        }
        Ok(db)
    }
    fn merge(&mut self, new: Vec<Game>) {
        let mut known: HashMap<_, _> = self
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| g.release.is_none())
            .flat_map(|(i, g)| g.files.iter().cloned().map(move |p| (p, i)))
            .collect();
        for g in new {
            if let Some(i) = g.files.iter().find_map(|p| known.get(p).copied()) {
                let old = &mut self.games[i];
                old.files = g.files;
                if old.art.is_none() {
                    old.art = g.art
                }
            } else {
                for p in &g.files {
                    known.insert(p.clone(), self.games.len());
                }
                self.games.push(g)
            }
        }
    }
}

fn group(files: Vec<PathBuf>) -> Vec<Game> {
    static DISK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)[ ._-]+[\[(]?(?:disk|disc|side)[ ._-]*([0-9]{1,2}|[a-z])(?: of [0-9]+)?[\]) ]*$",
        )
        .unwrap()
    });
    let mut groups = std::collections::BTreeMap::<(String, String), Game>::new();
    let mut art = HashMap::new();
    for p in files {
        let stem = p
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let kind = ext(&p);
        if matches!(kind.as_str(), "PNG" | "JPG" | "JPEG" | "WEBP") {
            art.insert(stem.to_lowercase(), p);
            continue;
        }
        let Some(action) = MediaAction::for_path(&p) else {
            continue;
        };
        let name = if matches!(action, MediaAction::Mount { .. }) {
            DISK.replace(&stem, "").into_owned()
        } else {
            stem
        };
        let g = groups.entry((name.clone(), kind)).or_default();
        g.title = name;
        g.files.push(p);
    }
    for g in groups.values_mut() {
        g.files.sort_by_cached_key(|p| {
            let s = p.file_stem().unwrap_or_default().to_string_lossy();
            (
                DISK.captures(&s)
                    .and_then(|c| c[1].parse::<usize>().ok())
                    .unwrap_or(0),
                s.to_lowercase(),
            )
        });
        g.art = art
            .get(&g.title.to_lowercase())
            .or_else(|| art.get("cover"))
            .cloned();
    }
    groups.into_values().collect()
}
fn scan(root: PathBuf, stop: &AtomicBool) -> Result<(Vec<Game>, usize), String> {
    let mut dirs = vec![root.clone()];
    let mut games = vec![];
    let mut skipped = 0;
    while let Some(dir) = dirs.pop() {
        if stop.load(Ordering::Relaxed) {
            return Err("Scan cancelled".into());
        }
        let mut files = vec![];
        let result = (|| -> std::io::Result<()> {
            if let Some((site, path)) = url::split(&dir) {
                for (name, st) in ftp::Remote::open(site, path)?.list(stop)? {
                    if st.is_link
                        || name.is_empty()
                        || name.contains(['/', '\\'])
                        || matches!(name.as_str(), "." | "..")
                    {
                        continue;
                    }
                    if let Some(p) = url::join(&dir, &name) {
                        if st.is_dir {
                            dirs.push(p)
                        } else {
                            files.push(p)
                        }
                    }
                }
            } else {
                for item in fs::read_dir(&dir)? {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let item = item?;
                    let typ = item.file_type()?;
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if item.metadata()?.file_attributes() & 0x400 != 0 {
                            continue;
                        }
                    }
                    if typ.is_dir() {
                        dirs.push(item.path())
                    } else if typ.is_file() {
                        files.push(item.path())
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            if dir == root {
                return Err(e.to_string());
            }
            skipped += 1;
        }
        games.extend(group(files));
    }
    if stop.load(Ordering::Relaxed) {
        return Err("Scan cancelled".into());
    }
    Ok((games, skipped))
}
fn read(p: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let (data, n) = xfer::read_limited(p, limit).map_err(|e| e.to_string())?;
    if n > limit as u64 || n != data.len() as u64 {
        return Err("File too large or incomplete".into());
    }
    Ok(data)
}
fn thumbnail(file: &Path, cache: Option<&Path>) -> Result<egui::ColorImage, String> {
    use std::hash::{Hash, Hasher};
    let mut key = std::collections::hash_map::DefaultHasher::new();
    file.hash(&mut key);
    let cached = cache.map(|dir| dir.join(format!("{:016x}.png", key.finish())));
    let img = match read(file, 12 * 1024 * 1024).and_then(|data| {
        preview::decode_photo(&ext(file).to_lowercase(), data).map_err(|e| e.to_string())
    }) {
        Ok(img) => {
            let small = img.thumbnail(300, 360);
            if let (Some(dir), Some(path)) = (cache, &cached) {
                let mut bytes = std::io::Cursor::new(Vec::new());
                if fs::create_dir_all(dir).is_ok()
                    && small.write_to(&mut bytes, image::ImageFormat::Png).is_ok()
                {
                    let _ = monkey_commander_infra::write_settings_file(path, bytes.get_ref());
                }
            }
            small
        }
        Err(e) => {
            let Some(p) = cached else { return Err(e) };
            preview::decode_photo("png", read(&p, 1024 * 1024)?)
                .map_err(|_| e)?
                .thumbnail(300, 360)
        }
    }
    .into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}

fn launch(g: &Game, disk: usize, t: &UltimateTarget, run: bool) -> Result<(), String> {
    let p = &g.files[disk];
    let action = MediaAction::for_path(p).ok_or("Unsupported game")?;
    let source = if let Some((release, file)) = &g.release {
        MediaSource::Memory {
            path: file.basename()?.into(),
            bytes: assembly64::download(release, file)?.into(),
        }
    } else {
        ultimate::source_on(p, &t.site).ok_or("Connect to the Ultimate that holds this game.")?
    };
    if matches!(action, MediaAction::RunPrg | MediaAction::RunCrt)
        && disk == 0
        && states::title(g) == Some("Frogger")
    {
        let limit = if action == MediaAction::RunCrt {
            65728
        } else {
            65538
        };
        t.client.launch_frogger(action, &source, || read(p, limit))
    } else if action == MediaAction::RunCrt && disk == 0 && states::title(g) == Some("Wizball") {
        t.client.launch_wizball(&source, || read(p, 90352))
    } else if run && ext(p) == "D64" {
        let bytes = match source {
            MediaSource::Memory { bytes, .. } => bytes,
            _ => read(p, 1024 * 1024)?.into(),
        };
        t.client
            .mount_and_run_d64(Drive::A, p, bytes, None)
            .map(|_| ())
    } else {
        t.client.perform(action, &source)
    }
}
enum Reply {
    Scan(Vec<Game>, usize),
    Played(usize, bool, UltimateTarget, bool),
    Checked(Vec<(usize, Option<[u8; 32]>)>),
}
type Task = JoinHandle<Result<Reply, String>>;
#[derive(Default)]
pub(super) struct Library {
    visible: bool,
    reviewing: bool,
    viewer: viewer::Viewer,
    states: states::States,
    settings_open: bool,
    focus: bool,
    db: Collection,
    index: Index,
    metadata: metadata::Metadata,
    hashing: Option<(Arc<AtomicBool>, JoinHandle<Vec<(usize, Option<[u8; 32]>)>>)>,
    rename: String,
    merge_query: String,
    tab: usize,
    reselect: bool,
    path: Option<PathBuf>,
    error: String,
    status: String,
    selected: usize,
    disk: usize,
    filter: usize,
    query: String,
    sort: usize,
    target: usize,
    profiles: Vec<(PathBuf, String)>,
    job: Option<Task>,
    stop: Option<Arc<AtomicBool>>,
    covers: HashMap<PathBuf, Option<egui::TextureHandle>>,
    loading: Option<(PathBuf, JoinHandle<Result<egui::ColorImage, String>>)>,
}
impl Library {
    fn init(&mut self) {
        if self.path.is_some() {
            return;
        }
        let result = (|| {
            let root = config::config_root()
                .ok_or("No settings folder")?
                .join("Monkey Commander");
            fs::create_dir_all(&root).map_err(|e| e.to_string())?;
            let p = root.join("game-library.json");
            self.db = Collection::load(&p)?;
            self.rebuild();
            self.reselect = true;
            self.detect_copies();
            self.path = Some(p);
            Ok::<_, String>(())
        })();
        self.error = result.err().unwrap_or_default();
    }
    pub(super) fn open(&mut self) {
        self.init();
        self.covers.retain(|_, image| image.is_some());
        self.reselect = true;
        if self.metadata.needs_init()
            && let Some(root) = self.path.as_ref().and_then(|p| p.parent())
        {
            self.metadata.init(root, self.db.offline);
        }
        self.visible = true;
        self.focus = true;
        self.refresh_profiles();
    }
    fn refresh_profiles(&mut self) {
        if let Some(root) = self.path.as_ref().and_then(|p| p.parent()) {
            match ultimate::configuration::library(&root.join("Ultimate profiles")) {
                Ok(list) => self.profiles = list.into_iter().map(|(p, s)| (p, s.name)).collect(),
                Err(e) => self.status = e,
            }
        }
    }
    fn save(&mut self) {
        self.rebuild();
        if let Some(p) = &self.path
            && let Err(e) = self.db.save(p)
        {
            self.status = format!("Library save failed: {e}")
        }
    }
    pub(super) fn add_release(&mut self, r: Release, f: File) -> String {
        self.init();
        if self.path.is_none() {
            return self.error.clone();
        }
        let Ok(name) = f.basename() else {
            return "Invalid filename".into();
        };
        if self.db.games.iter().any(|g| {
            g.release
                .as_ref()
                .is_some_and(|(a, b)| a.same(&r) && b.id == f.id)
        }) {
            return "Already in Game Library".into();
        }
        let mut title = r.name.clone();
        if title.is_empty() {
            title = name.into()
        }
        self.db.games.push(Game {
            title,
            files: vec![name.into()],
            release: Some((r, f)),
            ..Default::default()
        });
        if let Err(e) = self.db.save(self.path.as_ref().unwrap()) {
            self.db.games.pop();
            return e;
        }
        self.rebuild();
        "Added to Game Library".into()
    }
    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_hash(ctx);
        if self.job.as_ref().is_some_and(|h| h.is_finished()) {
            self.stop = None;
            match self
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Library worker stopped".into()))
            {
                Ok(Reply::Checked(results)) => {
                    let total = results.len();
                    let mut checked = 0;
                    for (i, digest) in results {
                        if digest.is_some() {
                            checked += 1;
                        }
                        self.db.games[i].digest = digest;
                    }
                    self.rebuild();
                    self.status = format!(
                        "Checked {checked} of {total} locations. Unavailable files kept separate."
                    );
                }
                Ok(Reply::Scan(games, n)) => {
                    let count = games.len();
                    self.db.merge(games);
                    for g in &mut self.db.games {
                        g.digest = None;
                    }
                    self.covers.clear();
                    self.filter = 0;
                    self.reselect = true;
                    self.query.clear();
                    self.status = format!("{count} entries scanned · {n} folders skipped");
                    self.save();
                    self.detect_copies();
                }
                Ok(Reply::Played(i, mount, target, replay)) => {
                    self.states
                        .played(self.path.as_deref(), &self.db.games[i], &target, replay);
                    let g = &mut self.db.games[i];
                    g.played = chrono::Local::now().timestamp();
                    g.plays = g.plays.saturating_add(1);
                    self.status = format!(
                        "{} · {}",
                        g.title,
                        if mount { "Mounted" } else { "Started" }
                    );
                    self.save()
                }
                Err(e) => {
                    if self.states.launching {
                        self.states.message = e.clone();
                    }
                    self.status = e;
                }
            }
            self.states.launching = false;
        }
        if self.loading.as_ref().is_some_and(|(_, h)| h.is_finished()) {
            let (p, h) = self.loading.take().unwrap();
            if self.covers.len() >= 200 {
                self.covers.clear()
            }
            let tex = h
                .join()
                .ok()
                .and_then(Result::ok)
                .map(|img| ctx.load_texture("game-cover", img, egui::TextureOptions::LINEAR));
            self.covers.insert(p, tex);
        }
        if self.job.is_some() || self.loading.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }
    fn cover(&mut self, ui: &mut Ui, i: usize, r: Rect, preview: bool) {
        if !ui.is_rect_visible(r) {
            return;
        }
        let g = &self.db.games[i];
        let p = ui.painter();
        let title = self.index.title(i);
        let shot = preview && self.metadata.viewing(&title.key);
        let local = title
            .art
            .as_ref()
            .filter(|path| !shot && !matches!(self.covers.get(*path), Some(None)));
        let online = if local.is_none() {
            self.metadata.pick_asset(&self.db, &title.key, shot, |p| {
                !matches!(self.covers.get(p), Some(None))
            })
        } else {
            None
        };
        if let Some(path) = local.or_else(|| online.as_ref().map(|(p, _, _)| p)) {
            if let Some(Some(tex)) = self.covers.get(path) {
                let size = tex.size_vec2();
                let size = size * (r.width() / size.x).min(r.height() / size.y);
                p.rect_filled(r, 6., NAV_BG());
                p.image(
                    tex.id(),
                    Rect::from_center_size(r.center(), size),
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
                return;
            } else if !self.viewer.active()
                && self.loading.is_none()
                && !self.covers.contains_key(path)
            {
                let file = path.clone();
                let offline = self.db.offline;
                let cache = self
                    .path
                    .as_deref()
                    .and_then(Path::parent)
                    .map(|dir| dir.join("Game covers"));
                self.loading = Some((
                    path.clone(),
                    std::thread::spawn(move || match online {
                        Some((_, stem, screenshot)) if !stem.is_empty() => {
                            metadata::online_image(&file, &stem, screenshot, offline)
                        }
                        _ => thumbnail(&file, cache.as_deref()),
                    }),
                ));
                ui.ctx().request_repaint();
            }
        }
        let hash = g
            .title
            .bytes()
            .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
        let shade = [
            (44, 56, 123),
            (123, 44, 60),
            (25, 102, 109),
            (92, 48, 133),
            (136, 72, 28),
        ][hash % 5];
        p.rect_filled(r, 6., Color32::from_rgb(shade.0, shade.1, shade.2));
        let w = r.width();
        if w < 45. {
            icons::glyph(p, r.shrink(4.), Glyph::Game, Color32::WHITE);
            return;
        }
        for (k, c) in [
            Color32::LIGHT_RED,
            Color32::GOLD,
            Color32::LIGHT_GREEN,
            Color32::LIGHT_BLUE,
        ]
        .iter()
        .enumerate()
        {
            let a = r.left_top() + vec2(w * (0.58 + 0.085 * k as f32), w * 0.06);
            p.line_segment(
                [a + vec2(0., w * 0.1), a + vec2(w * 0.05, 0.)],
                Stroke::new(w * 0.067, *c),
            );
        }
        p.text(
            r.left_top() + vec2(7., 6.),
            Align2::LEFT_TOP,
            "C64",
            semibold(13.),
            Color32::WHITE,
        );
        icons::glyph(
            p,
            Rect::from_center_size(r.center(), vec2(w, w) * 0.45),
            Glyph::Game,
            Color32::WHITE,
        );
        p.text(
            r.center_bottom() - vec2(0., 8.),
            Align2::CENTER_BOTTOM,
            g.format(),
            semibold(13.),
            Color32::WHITE,
        );
    }

    fn scan(&mut self, p: PathBuf) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        self.status = format!("Scanning {}", p.display());
        self.job = Some(std::thread::spawn(move || {
            scan(p, &stop).map(|(v, n)| Reply::Scan(v, n))
        }));
    }
    fn show(&mut self, ui: &mut Ui, targets: &[UltimateTarget], folder: &Path) -> Option<Command> {
        if self.index.owner.len() != self.db.games.len() {
            self.rebuild();
        }
        self.poll(ui.ctx());
        if !self.error.is_empty() {
            ui.colored_label(RED, &self.error);
            return None;
        }
        let mut cmd = None;
        let mut dirty = false;
        self.states.refresh_cart(ui.ctx(), self.db.action_replay.as_deref());
        self.target = self.target.min(targets.len().saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            ui.heading("Game Library");
            ui.separator();
            dirty |= ui
                .selectable_value(&mut self.db.inspector, false, "Cover shelf")
                .changed();
            dirty |= ui
                .selectable_value(&mut self.db.inspector, true, "Library inspector")
                .changed();
            ui.separator();
            if self
                .metadata
                .toolbar(ui, &mut self.db, &self.index)
            {
                self.covers.retain(|_, img| img.is_some());
            }
            if ui.button("Library settings").clicked() {
                self.settings_open = true;
            }
            if targets.is_empty() {
                if ui.button("Connect Ultimate…").clicked() {
                    cmd = Some(Command::Connect)
                }
            } else {
                ui.colored_label(TEAL, "●");
                egui::ComboBox::from_id_salt("device")
                    .selected_text(&targets[self.target].name)
                    .show_ui(ui, |ui| {
                        for (i, t) in targets.iter().enumerate() {
                            ui.selectable_value(&mut self.target, i, ultimate::target_label(t));
                        }
                    });
            }
        });
        let target = targets.get(self.target);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search games…")
                    .desired_width(172.),
            );
            ui.menu_button("Format priority", |ui| {
                ui.label("First choice for games without a preferred version");
                for (i, item) in PRIORITIES.iter().enumerate() {
                    if ui
                        .selectable_value(&mut self.db.priority, i, *item)
                        .changed()
                    {
                        dirty = true;
                        self.reselect = true;
                        ui.close();
                    }
                }
            });
            self.metadata.genre_filter(ui);
            let sorts = ["Title", "Last played", "Most played"];
            egui::ComboBox::from_id_salt("order")
                .selected_text(sorts[self.sort])
                .show_ui(ui, |ui| {
                    for (i, s) in sorts.iter().enumerate() {
                        ui.selectable_value(&mut self.sort, i, *s);
                    }
                });
            ui.add_enabled_ui(self.job.is_none(), |ui| {
                if ui.button("Add folder…").clicked() {
                    let start = if is_remote(folder) {
                        Path::new("")
                    } else {
                        folder
                    };
                    match pick::explorer_folder(0, start, "Choose a game folder", || true) {
                        Ok(Some(p)) => self.scan(p),
                        Err(e) => self.status = e,
                        _ => {}
                    }
                }
                if let Some(t) = target {
                    let location = url::split(folder)
                        .filter(|(site, p)| {
                            site == &t.site && (p == "/SD" || p.starts_with("/SD/"))
                        })
                        .map(|(_, p)| p)
                        .unwrap_or("/SD".into());
                    if ui
                        .button("Scan SD folder")
                        .on_hover_text(format!("Scan {location} and subfolders"))
                        .clicked()
                    {
                        self.scan(t.site.path(&location))
                    }
                }
                if ui.button("Assembly64…").clicked() {
                    cmd = Some(Command::Assembly)
                }
            });
        });
        ui.separator();
        if let Some(stop) = &self.stop {
            if ui.button("Cancel scan").clicked() {
                stop.store(true, Ordering::Relaxed)
            }
        }
        let rail = !self.db.inspector
            && !self.db.games.is_empty()
            && ui.available_width() >= 840.
            && ui.available_height() >= 500.;
        if !rail {
            ui.horizontal_wrapped(|ui| self.filters(ui, false));
            ui.separator();
        }
        let query = self.query.trim().to_lowercase();
        let mut ids: Vec<_> = self
            .index
            .titles
            .iter()
            .filter(|t| {
                t.search.contains(&query)
                    && (self.metadata.genre.is_empty()
                        || self
                            .metadata
                            .details(&t.key)
                            .is_some_and(|d| d.genre == self.metadata.genre))
            })
            .filter_map(|t| t.pick(&self.db, self.filter))
            .collect();
        ids.sort_by(|&a, &b| {
            let x = self.index.title(a);
            let y = self.index.title(b);
            (match self.sort {
                1 => y.last.cmp(&x.last),
                2 => y.plays.cmp(&x.plays),
                _ => std::cmp::Ordering::Equal,
            })
            .then_with(|| x.search.cmp(&y.search))
        });
        if !ids.is_empty()
            && (std::mem::take(&mut self.reselect)
                || self.selected >= self.db.games.len()
                || !ids
                    .iter()
                    .any(|&i| self.index.owner[i] == self.index.owner[self.selected]))
        {
            self.selected = ids[0];
            self.disk = 0;
            self.tab = 0;
        }
        let detail = self.db.inspector;
        let w = ui.available_width();
        let h = (ui.available_height()
            - if detail {
                34.
            } else if w < 1220.
                || (w < 1352. && !ids.is_empty() && self.index.title(self.selected).art.is_some())
            {
                238.
            } else {
                203.
            })
        .max(100.);
        if ids.is_empty() {
            if rail {
                ui.horizontal_wrapped(|ui| self.filters(ui, false));
            }
            ui.add_space(26.);
            ui.vertical_centered(|ui|{
 if self.db.games.is_empty(){ui.heading("Add your first game");ui.label("Choose a local folder, scan an Ultimate SD folder or add a file from Assembly64.");ui.small("Place a matching JPG or PNG next to a game, or choose cover art after scanning.");}
 else{ui.label("No matching games");}
 });
        } else {
            ui.horizontal_top(|ui| {
                if rail {
                    ui.allocate_ui_with_layout(vec2(166., h), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(166.);
                        egui::Frame::new()
                            .fill(NAV_BG())
                            .inner_margin(6)
                            .corner_radius(6.)
                            .show(ui, |ui| {
                                ui.set_min_height(h - 12.);
                                self.filters(ui, true)
                            });
                    });
                }
                let panel_width = (w * 0.35).clamp(394., 520.);
                let width = if detail {
                    w - panel_width - ui.spacing().item_spacing.x
                } else {
                    ui.available_width()
                };
                ui.allocate_ui_with_layout(vec2(width, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    let columns = if detail {
                        1
                    } else {
                        ((width / 177.) as usize).max(1)
                    };
                    let cell = (width - 12.) / columns as f32;
                    if detail {
                        ui.horizontal(|ui| {
                            ui.strong("Game");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.small(if width > 470. {
                                    "Source       Format       Last played"
                                } else {
                                    "Format"
                                });
                            });
                        });
                    }
                    let rh = if detail { 44. } else { cell * 1.08 + 52. };
                    egui::ScrollArea::vertical()
                        .id_salt(("games", detail, self.filter, &self.query, self.sort))
                        .max_height(if detail { h - 32. } else { h })
                        .auto_shrink([false, false])
                        .show_rows(ui, rh, ids.len().div_ceil(columns), |ui, range| {
                            for row in range {
                                let (line, _) =
                                    ui.allocate_exact_size(vec2(width - 12., rh), Sense::hover());
                                for col in 0..columns {
                                    let Some(&i) = ids.get(row * columns + col) else {
                                        break;
                                    };
                                    let rect = Rect::from_min_size(
                                        line.min + vec2(col as f32 * cell, 0.),
                                        vec2(cell, rh),
                                    )
                                    .shrink(4.);
                                    let resp =
                                        ui.interact(rect, ui.scope_id().with(i), Sense::click());
                                    if resp.clicked() {
                                        self.selected = i;
                                        self.tab = 0;
                                        self.disk = 0;
                                    }
                                    if resp.double_clicked() {
                                        self.viewer.open(&self.index.title(i).key, false);
                                    }
                                    let active =
                                        self.index.owner[self.selected] == self.index.owner[i];
                                    if active || resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            6.,
                                            if active { BLUE_SOFT() } else { NAV_BG() },
                                        );
                                    }
                                    if active {
                                        ui.painter().rect_stroke(
                                            rect,
                                            6.,
                                            Stroke::new(1.5, BLUE()),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    let mut text = rect.shrink(7.);
                                    if !detail {
                                        let mut art = text;
                                        art.max.y -= 36.;
                                        self.cover(ui, i, art, false);
                                        text.min.y = art.bottom() + 3.;
                                    } else {
                                        let thumb = Rect::from_center_size(
                                            rect.left_center() + vec2(19., 0.),
                                            vec2(25., 31.),
                                        );
                                        self.cover(ui, i, thumb, false);
                                        text.min.x += 32.;
                                    }
                                    let g = &self.db.games[i];
                                    let t = self.index.title(i);
                                    let title = &t.name;
                                    if t.fav {
                                        icons::glyph(
                                            ui.painter(),
                                            Rect::from_center_size(
                                                text.left_top() + vec2(7., 9.),
                                                vec2(14., 14.),
                                            ),
                                            Glyph::Star,
                                            ORANGE,
                                        );
                                        text.min.x += 18.;
                                    }
                                    let meta = if detail {
                                        format!(
                                            "{}    {}    {}",
                                            FILTERS[g.source()],
                                            g.format(),
                                            Game::date(t.last)
                                        )
                                    } else {
                                        if t.members.len() == 1 {
                                            format!("{}  ·  {}", FILTERS[g.source()], g.format())
                                        } else {
                                            t.summary.clone()
                                        }
                                    };
                                    let meta = if !detail
                                        && let Some(d) = self.metadata.details(&t.key)
                                        && !d.year.is_empty()
                                    {
                                        format!("{} · {}", d.year, t.summary)
                                    } else {
                                        meta
                                    };
                                    let mut label = text;
                                    if detail {
                                        label.max.x -= if width > 470. { 224. } else { 80. };
                                    } else {
                                        label.max.y = label.top() + 17.;
                                    }
                                    ui.painter()
                                        .with_clip_rect(ui.clip_rect().intersect(label))
                                        .text(
                                            label.left_center(),
                                            Align2::LEFT_CENTER,
                                            title,
                                            semibold(14.),
                                            if active {
                                                BLUE()
                                            } else {
                                                ui.visuals().text_color()
                                            },
                                        );
                                    ui.painter()
                                        .with_clip_rect(ui.clip_rect().intersect(text))
                                        .text(
                                            if detail {
                                                text.right_center()
                                            } else {
                                                text.left_bottom()
                                            },
                                            if detail {
                                                Align2::RIGHT_CENTER
                                            } else {
                                                Align2::LEFT_BOTTOM
                                            },
                                            if detail && width <= 470. {
                                                g.format()
                                            } else {
                                                meta
                                            },
                                            regular(12.),
                                            TEXT_SOFT(),
                                        );
                                    resp.on_hover_text(format!(
                                        "{}\n{}\nDouble-click or press F3 to enlarge artwork",
                                        g.title,
                                        g.files[0].display()
                                    ));
                                }
                            }
                        });
                });
                if detail {
                    ui.allocate_ui_with_layout(
                        vec2(panel_width, h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(panel_width);
                            self.inspector(ui, h, target, &mut dirty, &mut cmd);
                        },
                    );
                }
            });
            if !detail {
                ui.add_space(3.);
                egui::ScrollArea::vertical()
                    .id_salt("shelf-actions")
                    .max_height((ui.available_height() - 30.).max(70.))
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(NAV_BG())
                            .stroke(Stroke::new(1., theme::BORDER()))
                            .corner_radius(8.)
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                self.controls(ui, target, &mut dirty, &mut cmd);
                            });
                    });
            }
        }
        if dirty {
            self.save()
        }
        ui.horizontal(|ui| {
            if self.job.is_some() {
                ui.spinner();
            }
            ui.small(format!(
                "{} games · {} files · {} music titles · {} copies",
                self.index.counts[0],
                self.index.files,
                self.index.counts[MUSIC],
                self.index.duplicates
            ));
            if self.hashing.is_some() {
                ui.small("Checking copies…");
            }
            ui.add(egui::Label::new(&self.status).truncate())
                .on_hover_text(&self.status);
        });
        self.edit_metadata(ui);
        self.providers_ui(ui);
        self.settings_panel(ui);
        self.artwork_viewer(ui, &ids);
        self.states
            .dialogs(ui, target.filter(|_| self.job.is_none()));
        if self.states.cart_changed {
            self.states.cart_changed = false;
            self.db.action_replay.clone_from(&self.states.cart);
            self.save();
        }
        if let Some((t, cart, root)) = self.states.launch.take()
            && let Some(i) = self.db.games.iter().position(|game| {
                self.path
                    .as_deref()
                    .and_then(|p| states::folder(p, game))
                    .as_ref()
                    == Some(&root)
            })
        {
            let game = self.db.games[i].clone();
            self.states.launching = true;
            self.states.message = "Starting Action Replay…".into();
            self.states.active = None;
            self.status = format!("Starting {} with Action Replay", game.title);
            self.job = Some(std::thread::spawn(move || {
                let bytes = if let Some((release, file)) = &game.release {
                    assembly64::download(release, file)?
                } else {
                    ultimate::source_on(&game.files[0], &t.site)
                        .ok_or("Connect to the Ultimate that holds this game.")?;
                    read(&game.files[0], 65536)?
                };
                t.client
                    .launch_action_replay(&t.site, read(&cart, 32896)?, &bytes)?;
                Ok(Reply::Played(i, false, t, true))
            }));
        }
        cmd
    }
    fn filters(&mut self, ui: &mut Ui, rail: bool) {
        for (i, name) in FILTERS.iter().enumerate() {
            if rail && (i == 0 || i == 3) {
                ui.add_space(9.);
                ui.small(if i == 0 { "LIBRARY" } else { "SOURCES" });
            }
            let count = self.index.counts[i];
            let clicked = if rail {
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
                if resp.hovered() || self.filter == i {
                    ui.painter().rect_filled(
                        r,
                        5.,
                        if self.filter == i {
                            BLUE_SOFT()
                        } else {
                            TRACK()
                        },
                    );
                }
                let color = if self.filter == i {
                    BLUE()
                } else {
                    ui.visuals().text_color()
                };
                ui.painter().text(
                    r.left_center() + vec2(7., 0.),
                    Align2::LEFT_CENTER,
                    *name,
                    regular(13.),
                    color,
                );
                ui.painter().text(
                    r.right_center() - vec2(6., 0.),
                    Align2::RIGHT_CENTER,
                    count.to_string(),
                    regular(11.),
                    TEXT_SOFT(),
                );
                resp.clicked()
            } else {
                ui.selectable_value(&mut self.filter, i, format!("{name}  {count}"))
                    .clicked()
            };
            if clicked {
                self.reselect = true;
                self.tab = 0;
                self.filter = i;
                if i == 2 {
                    self.sort = 1;
                }
            }
        }
    }
    fn shelf_options(&mut self, ui: &mut Ui, dirty: &mut bool) {
        let local = self.index.title(self.selected).art.is_some();
        let reserve = if local { 736. } else { 604. };
        let wide = ui.available_width() >= reserve + 576.;
        let actions = |lib: &mut Self, ui: &mut Ui, dirty: &mut bool| {
            lib.cover_button(ui, dirty);
            lib.metadata_line(ui);
        };
        if wide {
            ui.horizontal_top(|ui| {
                let width = ui.available_width() - reserve;
                ui.allocate_ui_with_layout(vec2(width, 28.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    self.version_picker(ui, dirty);
                });
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.),
                    Layout::right_to_left(Align::Center),
                    |ui| actions(self, ui, dirty),
                );
            });
        } else {
            self.version_picker(ui, dirty);
            ui.horizontal(|ui| {
                if local {
                    ui.spacing_mut().button_padding.x = 8.;
                } else {
                    ui.small("Artwork");
                    ui.separator();
                }
                actions(self, ui, dirty);
            });
        }
    }
    fn controls(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        self.game_header(ui, target, dirty);
        self.shelf_options(ui, dirty);
        self.profile_controls(ui, target, dirty, cmd);
    }

    fn game_header(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>, dirty: &mut bool) {
        let shelf = !self.db.inspector;
        let i = self.selected;
        let t = self.index.title(i);
        let mut fav = t.fav;
        let g = &self.db.games[i];
        self.disk = self.disk.min(g.files.len() - 1);
        let mut favourite = |ui: &mut Ui| {
            let star = ui.allocate_response(vec2(22., 24.), Sense::click());
            icons::glyph(
                ui.painter(),
                star.rect.shrink(3.),
                Glyph::Star,
                if fav { ORANGE } else { TEXT_SOFT() },
            );
            if star.on_hover_text("Toggle favourite").clicked()
                || ui.selectable_label(fav, "Favourite").clicked()
            {
                fav = !fav;
            }
        };
        let current_disk = self.disk;
        self.states
            .select(self.path.as_deref().and_then(|p| states::folder(p, g)));
        self.states.prg = ext(&g.files[0]) == "PRG" && g.files.len() == 1;
        self.states.detect_manual(ui.ctx(), target, g, self.job.is_none());
        self.states.check_selection(ui.ctx(), g);
        let replay_button = self.states.can_launch();
        let replay_width = if replay_button { 198. } else { 0. };
        let save_width = replay_width + if self.states.available() {
            if self.states.has_resume() { 248. } else { 142. }
        } else {
            0.
        };
        let mut launch_buttons = |ui: &mut Ui| {
            if shelf {
                self.states
                    .header(ui, target.filter(|_| self.job.is_none()), shelf);
            }

            let disk_picker = |ui: &mut Ui, disk: &mut usize| {
                if g.files.len() > 1 {
                    egui::ComboBox::from_id_salt("disk")
                        .width(100.)
                        .selected_text(format!("Disk {}", *disk + 1))
                        .show_ui(ui, |ui| {
                            for (j, p) in g.files.iter().enumerate() {
                                ui.selectable_value(
                                    disk,
                                    j,
                                    p.file_name().unwrap_or_default().to_string_lossy(),
                                );
                            }
                        });
                }
            };

            let path = &g.files[self.disk];
            let d64 = ext(path) == "D64";
            let mount = matches!(MediaAction::for_path(path), Some(MediaAction::Mount { .. }));
            let available =
                target.filter(|t| url::split(path).is_none_or(|(site, _)| site == t.site));
            if shelf && replay_button {
                self.states.play_replay(ui, available.filter(|_| self.job.is_none()));
            }
            for run in [true, false] {
                if !run && !d64 {
                    continue;
                }
                let just_mount = mount && (!d64 || !run);
                let caption = if g.music() {
                    "Play soundtrack"
                } else if just_mount {
                    "Mount in A"
                } else if d64 {
                    "Mount & run"
                } else {
                    "Play"
                };
                let mut button = egui::Button::new(caption);
                if run {
                    button = egui::Button::new(
                        RichText::new(caption)
                            .strong()
                            .color(theme::on_accent(BLUE())),
                    )
                    .fill(BLUE());
                }
                let button_width = if shelf {
                    if run { 122. } else { 100. }
                } else {
                    let room = ui.available_width() - replay_width
                        - if self.states.has_resume() { 100. } else { 0. }
                        - if g.files.len() > 1 { 114. } else { 0. };
                    if d64 { (room - 6.) / 2. } else { room.max(58.) }
                };
                button = button.min_size(vec2(button_width, 38.));
                let play = ui
                    .add_enabled(
                        available.is_some() && self.job.is_none() && !self.states.busy(),
                        button,
                    )
                    .on_disabled_hover_text("Connect the matching Ultimate first.")
                    .on_hover_text(
                        "Play uses current settings. Review linked profiles separately.",
                    );
                if play.clicked()
                    && let Some(t) = available
                {
                    let t = t.clone();
                    let game = g.clone();
                    let disk = self.disk;
                    self.status = format!("Opening {}", g.title);
                    self.job = Some(std::thread::spawn(move || {
                        launch(&game, disk, &t, run).map(|_| Reply::Played(i, just_mount, t, false))
                    }));
                }
            }
            if !shelf && replay_button {
                self.states.play_replay(ui, available.filter(|_| self.job.is_none()));
            }
            disk_picker(ui, &mut self.disk);
            if !shelf {
                self.states
                    .header(ui, target.filter(|_| self.job.is_none()), shelf);
            }
        };
        if shelf {
            let disk_space = if g.files.len() > 1 { 122. } else { 0. };
            let buttons = if ext(&g.files[0]) == "D64" {
                260.
            } else {
                170.
            };
            let remaining = ui.available_width() - buttons - disk_space - save_width;
            let stack = replay_button && remaining < 225.;
            let info_width = if stack { ui.available_width() } else { remaining.max(180.) };
            let mut summary = self.metadata.summary(&t.key);
            if summary.is_empty() {
                summary = g.files[current_disk]
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
            }
            let mut header = |ui: &mut Ui| {
                ui.allocate_ui_with_layout(
                    vec2(info_width, 46.),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(info_width);
                        ui.horizontal(|ui| {
                            let room = (ui.available_width() - 140.).max(70.);
                            ui.scope(|ui| {
                                ui.set_max_width(room);
                                ui.add(
                                    egui::Label::new(RichText::new(&t.name).size(19.).strong())
                                        .truncate(),
                                )
                                .on_hover_text(&t.name);
                            });
                            favourite(ui);
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&summary).small().color(TEXT_SOFT()))
                                .truncate(),
                        )
                        .on_hover_text(&summary);
                    },
                );
                if !stack {
                    ui.with_layout(Layout::right_to_left(Align::Center), &mut launch_buttons);
                }
            };
            ui.horizontal(&mut header);
            if stack {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), &mut launch_buttons);
                });
            }
            ui.separator();
        } else {
            ui.horizontal(|ui| {
                let room = ui.available_width() - 135.;
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(RichText::new(&t.name).strong().size(20.)).truncate())
                        .on_hover_text(&t.name);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), &mut favourite);
            });
            let summary = self.metadata.summary(&t.key);
            let subtitle = if summary.is_empty() {
                format!(
                    "{} · {} · {} launches",
                    g.format(),
                    FILTERS[g.source()],
                    t.plays
                )
            } else {
                summary
            };
            ui.add(egui::Label::new(RichText::new(&subtitle).color(TEXT_SOFT())).truncate())
                .on_hover_text(&subtitle);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                ui.spacing_mut().button_padding.x = 8.;
                launch_buttons(ui);
            });
        }
        if fav != t.fav {
            for &j in &t.members {
                self.db.games[j].favourite = fav;
            }
            *dirty = true;
        }
    }
    fn profile_controls(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        let shelf = !self.db.inspector;
        let i = self.selected;
        let t = self.index.title(i);
        let mut base = t.base.clone();
        let g = &mut self.db.games[i];
        if g.profile.is_some() || base.is_some() {
            ui.small("Review and apply the linked profile before playing.");
        }
        let mut remove = false;
        let mut selectors = |ui: &mut Ui| {
            let field = |ui: &mut Ui,
                         label: &str,
                         id: &str,
                         profile: &mut Option<PathBuf>,
                         default: &str| {
                if shelf {
                    ui.label(label);
                    choose_profile(ui, &self.profiles, id, profile, default, None);
                } else {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(84., 28.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_width(84.);
                                ui.label(label);
                            },
                        );
                        choose_profile(
                            ui,
                            &self.profiles,
                            id,
                            profile,
                            default,
                            Some(ui.available_width()),
                        );
                    });
                }
            };
            field(ui, "Profile", "game-profile", &mut base, "Current settings");
            if t.members.len() > 1 || g.profile.is_some() {
                let before = g.profile.clone();
                field(
                    ui,
                    "Override",
                    "version-profile",
                    &mut g.profile,
                    "Use game profile",
                );
                *dirty |= before != g.profile;
            }
            g.profile.clone().or_else(|| base.clone())
        };
        let mut review = |ui: &mut Ui, profile: Option<PathBuf>| {
            if ui
                .add_enabled(target.is_some(), egui::Button::new("Review…"))
                .clicked()
                && let Some(t) = target
            {
                *cmd = Some(Command::Profile(t.clone(), profile));
            }
        };
        let mut remove_button = |ui: &mut Ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new("Remove"))
                .on_hover_text("Remove selected location or disk set from the library. Original files are kept.")
                .clicked()
            {
                remove = true;
                self.disk = 0;
            }
        };
        if shelf {
            ui.horizontal_top(|ui| {
                let w = ui.available_width() - 112.;
                ui.allocate_ui_with_layout(vec2(w, 28.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    ui.horizontal_wrapped(|ui| {
                        let profile = selectors(ui);
                        review(ui, profile);
                    });
                });
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.),
                    Layout::right_to_left(Align::Center),
                    &mut remove_button,
                );
            });
        } else {
            let effective = selectors(ui);
            ui.horizontal(|ui| {
                review(ui, effective);
                ui.with_layout(Layout::right_to_left(Align::Center), &mut remove_button);
            });
        }
        if base != t.base {
            for &j in &t.members {
                self.db.games[j].base = base.clone();
            }
            *dirty = true;
        }
        if remove {
            *dirty = true;
            self.db.games.remove(i);
            self.rebuild();
            self.detect_copies();
            self.reselect = true;
        }
    }
}
fn choose_profile(
    ui: &mut Ui,
    options: &[(PathBuf, String)],
    id: &str,
    profile: &mut Option<PathBuf>,
    default: &str,
    width: Option<f32>,
) {
    let name = profile
        .as_ref()
        .map(|path| {
            options
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, n)| n.as_str())
                .unwrap_or("Missing profile")
        })
        .unwrap_or(default);
    ui.scope(|ui| {
        ui.set_max_width(width.unwrap_or(168.));
        egui::ComboBox::from_id_salt(id)
            .width(width.unwrap_or(132.))
            .truncate()
            .selected_text(name)
            .show_ui(ui, |ui| {
                ui.selectable_value(profile, None, default);
                for (p, name) in options {
                    ui.selectable_value(profile, Some(p.clone()), name);
                }
            })
            .response
            .on_hover_text(name);
    });
}
enum Command {
    Connect,
    Assembly,
    Profile(UltimateTarget, Option<PathBuf>),
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scans_preserve_choices_and_group_disks() {
        let dir = std::env::temp_dir().join(format!(
            "mc-games-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let sub = dir.join("Collection");
        fs::create_dir_all(&sub).unwrap();
        for name in [
            "Example (Disk 2 of 2).D64",
            "Example (Disk 1 of 2).d64",
            "Example.png",
            "Other.PRG",
            "notes.txt",
        ] {
            fs::write(sub.join(name), b"test").unwrap()
        }
        let rescan = || scan(dir.clone(), &AtomicBool::new(false)).unwrap().0;
        let mut db = Collection::default();
        db.merge(rescan());
        assert_eq!(db.games.len(), 2);
        let first = &mut db.games[0];
        assert_eq!(first.title, "Example");
        assert_eq!(first.files.len(), 2);
        assert!(first.files[0].ends_with("Example (Disk 1 of 2).d64"));
        assert_eq!(first.art, Some(sub.join("Example.png")));
        first.favourite = true;
        first.plays = 2;
        first.profile = Some("Daily Driver.json".into());
        db.merge(rescan());
        assert_eq!(db.games.len(), 2);
        let p = dir.join("catalogue.json");
        db.save(&p).unwrap();
        let db = Collection::load(&p).unwrap();
        let art = sub.join("Example.png");
        image::RgbImage::new(80, 120).save(&art).unwrap();
        let before = thumbnail(&art, Some(&dir)).unwrap();
        fs::remove_file(&art).unwrap();
        assert_eq!(thumbnail(&art, Some(&dir)).unwrap().size, before.size);
        let mut lib = Library {
            path: Some(p.clone()),
            db,
            ..Default::default()
        };
        let r = Release {
            id: "abc".into(),
            name: "Space".into(),
            ..Default::default()
        };
        let file = File {
            id: 33,
            path: "Space.crt".into(),
            size: 128,
        };
        assert!(
            lib.add_release(r.clone(), file.clone())
                .starts_with("Added")
        );
        assert!(lib.add_release(r, file).starts_with("Already"));
        let db = Collection::load(&p).unwrap();
        assert_eq!(db.games.len(), 3);
        assert_eq!(db.games[2].source(), 5);
        assert!(db.games[0].favourite);
        assert_eq!(db.games[0].plays, 2);
        assert!(db.games[0].profile.is_some());
        assert!(scan(dir.clone(), &AtomicBool::new(true)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn both_views_keep_actions_visible() {
        for inspector in [false, true] {
            for size in [
                vec2(740., 540.),
                vec2(1000., 740.),
                vec2(1080., 740.),
                vec2(1120., 740.),
                vec2(1420., 930.),
            ] {
                let ctx = egui::Context::default();
                crate::theme::apply(&ctx, &Default::default());
                let mut lib = Library::default();
                lib.db.inspector = inspector;
                lib.db.games = group(
                    (0..100)
                        .map(|n| PathBuf::from(format!("Game {n}.prg")))
                        .collect(),
                );
                if !inspector || size.x > 800. {
                    lib.db.games.extend(group(vec![
                        "Game 0.crt".into(),
                        "Game 0.sid".into(),
                        "Game 0.bin".into(),
                    ]));
                }
                lib.db.games[0].art = Some("custom.png".into());
                if inspector && size.x > 800. {
                    lib.profiles.push(("wide.json".into(),"Daily Driver with a very long profile name and a custom game configuration".into()));
                    lib.db.games[0].profile = Some("wide.json".into());
                }
                {
                    lib.db.games[0].files[0] = "OneLoad64-Games-Collection-v5/More folders/A very long location for the preferred version/Game 0.prg".into();
                }
                let mut names = HashSet::new();
                let mut positions = HashMap::new();
                for _ in 0..3 {
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                            ..Default::default()
                        },
                        |ui| {
                            lib.show(ui, &[], Path::new(""));
                        },
                    );
                    output.textures_delta.clear();
                    names.clear();
                    positions.clear();
                    for s in &output.shapes {
                        if let egui::Shape::Text(t) = &s.shape {
                            let r = Rect::from_min_size(t.pos, t.galley.size());
                            if s.clip_rect.contains(r.center())
                                && r.right() <= size.x
                                && r.bottom() <= size.y
                            {
                                positions.insert(t.galley.job.text.clone(), r.center());
                                names.insert(t.galley.job.text.clone());
                            }
                        }
                    }
                }
                if !inspector || size.x > 800. {
                    for name in ["Soundtrack", "Preferred", "Manage…", "Override"] {
                        assert!(
                            names.contains(name),
                            "Missing {name} inspector={inspector}: {names:?}"
                        );
                    }
                }
                if !inspector {
                    for name in [
                        "Details…",
                        "Enlarge · F3",
                        "Match sources…",
                        "Favourite",
                        "Profile",
                    ] {
                        assert!(
                            names.contains(name),
                            "Missing {name} at {size:?}: {names:?}"
                        );
                    }
                }
                if inspector {
                    assert!(!names.contains("Save states"));
                    assert!(positions["Play"].y < positions["Overview"].y);

                    if size.x > 800. {
                        assert!(positions["Profile"].y + 25. < positions["Override"].y);
                        assert!(positions["Override"].y < positions["Review…"].y);
                        assert!(names.contains("Enlarge · F3"));
                        assert!(positions["Cover"].x < positions["Screenshot"].x);
                        assert!((positions["Cover"].y - positions["Screenshot"].y).abs() < 3.);
                        assert!(positions["Screenshot"].y < positions["Choose custom cover…"].y);
                    }
                }
                if !inspector {
                    assert!(positions["Play"].x > size.x - 120.);
                    assert!(positions["Remove"].x > size.x - 120.);
                    assert!(
                        (positions["Manage…"].y - positions["Version"].y).abs() < 4.,
                        "{size:?} {positions:?}"
                    );
                    if size.x > 1220. {
                        assert!(positions["Choose custom cover…"].x > size.x - 130.);
                        assert!(
                            (positions["Manage…"].y - positions["Choose custom cover…"].y).abs()
                                < 4.
                        );
                    }
                }
                for text in [
                    "Play",
                    "Review…",
                    "Choose custom cover…",
                    "Restore cover",
                    "Remove",
                    "Game 0",
                    "Library inspector",
                ] {
                    assert!(
                        names.contains(text),
                        "{text} missing in {size:?} inspector={inspector}: {names:?}"
                    );
                }
            }
        }
    }
}
impl MonkeyCommanderApp {
    pub(super) fn game_library_ui(&mut self, ctx: &egui::Context) {
        self.games.states.poll(ctx);
        if let Some((message, error)) = self.games.states.pane_notice.take() {
            self.toast(message, error);
        }
        if !self.games.visible {
            if self.games.states.launching {
                self.games.poll(ctx);
            }
            return;
        }
        let targets = self.ultimate_sessions.clone();
        let folder = self.ap_ref().path.clone();
        let mut cmd = None;
        let mut keep = true;
        let lib = &mut self.games;
        if lib.reviewing && self.ultimate_config.is_none() {
            lib.refresh_profiles();
            lib.reviewing = false;
        }
        if ctx.embed_viewports() {
            egui::Window::new("Game Library")
                .default_size(vec2(980., 720.))
                .min_size(vec2(720., 520.))
                .open(&mut keep)
                .show(ctx, |ui| cmd = lib.show(ui, &targets, &folder));
        } else {
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("game-library"),
                egui::ViewportBuilder::default()
                    .with_title("Game Library — Monkey Commander")
                    .with_inner_size(vec2(1000., 740.))
                    .with_min_inner_size(vec2(740., 540.))
                    .with_visible(!crate::tray::window_hidden()),
                |ui, _| {
                    if ui.input(|i| i.viewport().close_requested()) {
                        if let Some(stop) = &lib.stop {
                            stop.store(true, Ordering::Relaxed);
                        }
                        if lib.job.is_some() {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::CancelClose)
                        } else {
                            keep = false;
                            return;
                        }
                    }
                    if std::mem::take(&mut lib.focus) {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    egui::CentralPanel::default()
                        .show(ui, |ui| cmd = lib.show(ui, &targets, &folder));
                },
            );
        }
        lib.visible = keep;
        if !keep {
            lib.viewer.close();
            lib.settings_open = false;
            lib.states.dismiss();
        }
        match cmd {
            Some(Command::Profile(t, p)) => {
                if self.ultimate_config.is_some() {
                    self.games.status =
                        "Close Configuration before opening another profile.".into();
                    return;
                }
                self.games.refresh_profiles();
                if p.as_ref()
                    .is_some_and(|path| !self.games.profiles.iter().any(|(k, _)| k == path))
                {
                    self.games.status = "Profile unavailable. Choose another profile.".into();
                    return;
                }
                self.open_configuration(ctx, t);
                self.games.reviewing = true;
                if let Some(path) = p
                    && let Some(panel) = &mut self.ultimate_config
                {
                    match monkey_commander_infra::ultimate::configuration::Snapshot::load(&path) {
                        Ok(s) => panel.select(Some(path), s),
                        Err(e) => self.games.status = e,
                    }
                }
            }
            Some(Command::Connect | Command::Assembly) if matches!(self.modal, Modal::None) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                if matches!(cmd, Some(Command::Connect)) {
                    self.open_ultimate_connect(None)
                } else {
                    self.open_assembly()
                }
            }
            _ => {}
        }
    }
}
