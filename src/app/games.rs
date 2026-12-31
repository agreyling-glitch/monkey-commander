//! PC-side catalogue. Scanning never writes to the source folders.
use super::*;
mod actions;
mod vice;
mod badges;
pub(super) mod copy_play;
pub(super) mod delivery;
pub(super) mod finder;
mod disk_launch;
pub(super) use disk_launch::{PaneReview, recheck_set};
#[cfg(test)]
pub(super) use disk_launch::{exercise_library_set, inspect_library_disk};
mod entry_actions;
mod navigation;
mod inspector;
mod lighting;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
pub(super) use tray::{recent_games, lighting_choices};
mod shelf;
pub(super) mod joystick;
pub(crate) mod freezer;
mod panels;
pub(super) mod workspace;
mod portable;
pub(in crate::app) use portable::check_local as check_portable_path;
#[cfg(test)]
pub(in crate::app) use portable::tests::exercise_portable;
mod sources;
mod usb;
#[cfg(test)]
pub(super) use usb::test_storage_scan;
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
const SAVED:usize=7;
const CONTINUE:usize=8;
const FILTERS: [&str; 7] = [
    "All games",
    "Favourites",
    "Recently played",
    "Ultimate SD / USB",
    "Local PC",
    "Assembly64",
    "Music",
];
#[derive(Default, Clone, Serialize, Deserialize)]
struct Collection {
    #[serde(default)]
    library_folders: Vec<PathBuf>,
    #[serde(default)]
    shelf: badges::Options,
    #[serde(default)]
    default_ultimate: Option<String>,
    #[serde(default)]
    lighting: lighting::Presets,
    #[serde(default)]
    category: usize,
    #[serde(default)]
    joystick_ports: HashMap<String, joystick::Mode>,
    #[serde(default)]
    action_replay: Option<PathBuf>,
    #[serde(default)]
    developer_tools: bool,
    #[serde(default)]
    freeze_options: FreezeOptions,
    #[serde(default)]
    freeze_overrides: HashMap<String, freezer::Mode>,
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
fn cached_cover(file: &Path, dir: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut key = std::collections::hash_map::DefaultHasher::new();
    file.hash(&mut key);
    dir.join(format!("{:016x}.png", key.finish()))
}
fn thumbnail(file: &Path, cache: Option<&Path>) -> Result<egui::ColorImage, String> {
    let cached = cache.map(|dir| cached_cover(file, dir));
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

fn game_source(g: &Game, p: &Path, t: &UltimateTarget) -> Result<MediaSource, String> {
    if let Some((release, file)) = &g.release {
        Ok(MediaSource::Memory {
            path: file.basename()?.into(),
            bytes: assembly64::download(release, file)?.into(),
        })
    } else {
        ultimate::source_on(p, &t.site).ok_or_else(|| "Connect to the Ultimate that holds this game.".into())
    }
}
fn launch(g: &Game, disk: usize, t: &UltimateTarget, run: bool) -> Result<(), String> {
    let p = &g.files[disk];
    let action = MediaAction::for_path(p).ok_or("Unsupported game")?;
    let source = game_source(g, p, t)?;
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
            .mount_and_run_disk(Drive::A, p, bytes, None)
            .map(|_| ())
    } else {
        t.client.perform(action, &source)
    }
}
enum Reply {
    Scan(PathBuf, Vec<Game>, usize),
    Disk(disk_launch::Outcome),
    Played(usize, bool, UltimateTarget, bool, Option<joystick::Event>, Option<String>),
    Checked(Vec<(usize, Option<[u8; 32]>)>),
    Downloaded(PathBuf),
}
type Task = JoinHandle<Result<Reply, String>>;
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct FreezeOptions {
    pub remember: bool,
    pub resume_save: bool,
    pub resume_load: bool,
    pub keep_recovery: bool,
    pub previous_saves: u8,
    pub confirm_reset: bool,
    pub technical: bool,
}
impl Default for FreezeOptions {
    fn default()->Self {
        Self { remember:true,resume_save:true,resume_load:true,keep_recovery:true,previous_saves:3,confirm_reset:true,technical:false }
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub(crate) struct LaunchInfo {
    pub options: FreezeOptions,
    pub(in crate::app) ports: Option<joystick::Preference>,
    pub title: String,
    #[serde(skip)]
    pub cover: Option<egui::TextureHandle>,
    #[cfg(any(windows, target_os = "linux"))]
    pub(in crate::app) cached_art: Option<PathBuf>,
    pub metadata:String,
    pub version:String,
    pub rating: Option<String>,
}
#[cfg(any(windows, target_os = "linux"))]
impl LaunchInfo {
    // Texture handles belong to the process that created them. Use only
    // the already cached thumbnail, never connect to the original source.
    pub(in crate::app) fn restore_cover(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.cached_art.take()
            && let Ok(img) = thumbnail(&path, None)
        {
            self.cover = Some(ctx.load_texture("game-cover", img, egui::TextureOptions::LINEAR));
        }
    }
}
#[derive(Default)]
pub(super) struct Library {
    playing: HashMap<String, String>,
    session_modes: HashMap<String, freezer::Mode>,
    freezer: freezer::Browser,
    frozen: bool,
    pub(super) visible: bool,
    reviewing: bool,
    viewer: viewer::Viewer,
    states: states::States,
    settings_open: bool,
    source_manager: Option<sources::Manager>,
    usb: Option<usb::Picker>,
    portable: Option<Box<portable::Dialog>>,
    imported: bool,
    entry_actions: entry_actions::Actions,
    game_dialog: Option<actions::GameDialog>,
    vice_disconnected: Vec<(String,Color32)>,
    pending_disk: Option<disk_launch::Outcome>,
    menu_position: Option<egui::Pos2>,
    active_device: Option<String>,
    source_names: versions::SourceNames,
    media: badges::Media,
    pub(super) focus: bool,
    db: Collection,
    index: Index,
    metadata: metadata::Metadata,
    hashing: Option<(Arc<AtomicBool>, JoinHandle<Vec<(usize, Option<[u8; 32]>)>>)>,
    tab: usize,
    reselect: bool,
    path: Option<PathBuf>,
    error: String,
    status: String,
    selected: usize,
    disk: usize,
    filter: usize,
    continue_sort: usize,
    query: String,
    sort: usize,
    target: usize,
    profiles: Vec<(PathBuf, String)>,
    job: Option<Task>,
    stop: Option<Arc<AtomicBool>>,
    covers: HashMap<PathBuf, Option<egui::TextureHandle>>,
    loading: Option<(PathBuf, JoinHandle<Result<egui::ColorImage, String>>)>,
}

fn toolbar_button(ui: &mut Ui, id: Id) -> Response {
    let (_, rect) = ui.allocate_space(vec2(34., 28.));
    ui.interact(rect, id, Sense::click())
}

fn toolbar_ink(ui: &Ui, response: &Response, selected: bool) -> Color32 {
    let rect = response.rect;
    let p = ui.painter();
    let hot = response.hovered() || response.has_focus();
    if selected || hot {
        p.rect_filled(rect, rad(6.), if selected { NAV_SEL() } else { TRACK() });
    }
    if response.has_focus() {
        p.rect_stroke(rect, rad(6.), Stroke::new(1., BLUE()), egui::StrokeKind::Inside);
    }
    if selected { BLUE() } else { TEXT_SOFT() }
}

fn toolbar_menu(ui: &mut Ui, label: &'static str, glyph: Glyph, contents: impl FnOnce(&mut Ui)) {
    let response = toolbar_button(ui, Id::unique(("library-menu", label)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let menu = egui::Popup::menu(&response);
    let ink = toolbar_ink(ui, &response, menu.is_open());
    icons::glyph(ui.painter(),Rect::from_center_size(response.rect.center(),vec2(24.,24.)),glyph,ink);
    if !menu.is_open() {
        response.on_hover_text(label);
    }
    menu.show(contents);
}

fn view_button(ui: &mut Ui, inspector: bool, selected: bool) -> Response {
    let label = if inspector { "Library inspector" } else { "Cover shelf" };
    let response = toolbar_button(ui, Id::unique(("library-view", inspector)));
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let ink = toolbar_ink(ui, &response, selected);
    let p = ui.painter();
    let center = response.rect.center();
    if inspector {
        // List on the left, detail pane on the right.
        for y in [-5., 0., 5.] {
            p.line_segment([center + vec2(-9., y), center + vec2(-1., y)], Stroke::new(1.7, ink));
        }
        p.rect_stroke(Rect::from_center_size(center + vec2(5.5, 0.), vec2(7., 14.)),
            2., Stroke::new(1.5, ink), egui::StrokeKind::Inside);
    } else {
        for x in [-4.5, 4.5] {
            for y in [-4., 4.] {
                p.rect_filled(Rect::from_center_size(center + vec2(x, y), vec2(7., 6.)), 1.5, ink);
            }
        }
    }
    response.on_hover_text(label)
}

impl Library {
    pub(super) fn launch_info(&self,path:Option<&Path>,id:Option<&str>)->LaunchInfo {
        let mut result=LaunchInfo {options:self.db.freeze_options,rating:self.freezer.rating(path,id).map(str::to_owned),..Default::default()};
        let index=id.and_then(|key| self.freezer.version_for_save(key)).or_else(||path.map(|_|self.selected));
        if let Some(i)=index && let Some(game)=self.db.games.get(i)
            && path.is_none_or(|path|game.files.iter().any(|p|p==path)) {
            result.title=game.title.clone();
            let title=self.index.title(i);
            result.ports=Some(self.port_preference(i));
            result.version=game.description().replace(" · Local PC · "," · ");
            if let Some(details)=self.metadata.details(&title.key){
                result.metadata=[details.year.as_str(),details.publisher.as_str()].into_iter().filter(|v|!v.is_empty()).collect::<Vec<_>>().join(" · ");
            }
            let online=self.metadata.pick_asset(&self.db,&title.key,false,|p|matches!(self.covers.get(p),Some(Some(_))));
            if let Some(path) = title.art.as_ref()
                && let Some(Some(texture)) = self.covers.get(path)
            {
                result.cover = Some(texture.clone());
                #[cfg(any(windows, target_os = "linux"))]
                { result.cached_art = self.path.as_deref().and_then(Path::parent)
                    .map(|dir| cached_cover(path, &dir.join("Game covers"))); }
            } else if let Some((path, _, _)) = online {
                result.cover = self.covers.get(&path).cloned().flatten();
                #[cfg(any(windows, target_os = "linux"))]
                { result.cached_art = Some(path); }
            }
        }
        result
    }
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
            self.filter=if self.db.category<=CONTINUE{self.db.category}else{0};
            if self.filter==2{self.sort=1;}
            self.rebuild();
            self.reselect = true;
            self.detect_copies();
            self.path = Some(p);
            Ok::<_, String>(())
        })();
        self.error = result.err().unwrap_or_default();
    }
    pub(in crate::app) fn open_freeze_saves(&mut self,id:String){
        self.open();
        self.freezer.for_game(id);
    }
    pub(super) fn open_for_device(&mut self, device: &UltimateTarget) {
        self.open();
        self.active_device = Some(states::device(device));
    }

    pub(super) fn open(&mut self) {
        self.init();
        self.game_dialog = None;
        if self.db.default_ultimate.is_some() {
            self.active_device = self.db.default_ultimate.clone();
        }
        self.media.invalidate();
        self.covers.retain(|_, image| image.is_some());
        self.reselect = true;
        self.freezer.invalidate();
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
    pub(super) fn sid_files(&mut self) -> Vec<PathBuf> {
        self.init();
        self.db.games.iter().filter(|g| g.release.is_none()).flat_map(|g| g.files.iter())
            .filter(|p| MediaAction::for_path(p)==Some(MediaAction::PlaySid) && ultimate::supports_file(p)).cloned().collect()
    }
    pub(super) fn sid_played(&mut self, path:&Path, t:&UltimateTarget) {
        if let Some(i)=self.db.games.iter().position(|g| g.release.is_none() && g.files.iter().any(|p| p==path)) {
            self.record_play(i,false,t,false,None,None);
        }
    }
    fn record_play(&mut self, i: usize, mount: bool, target: &UltimateTarget, replay: bool,
        ports: Option<joystick::Event>, lighting_error: Option<String>) {
        self.states
            .played(self.path.as_deref(), &self.db.games[i], target, replay);
        let g = &mut self.db.games[i];
        g.played = chrono::Local::now().timestamp();
        g.plays = g.plays.saturating_add(1);
        self.status = format!(
            "{} · {}",
            g.title,
            if mount { "Mounted" } else { "Started" }
        );
        if let Some(event) = ports {
            if let Err(e) = self.port_event(target, event) {
                self.status.push_str(&format!(" · {e}"));
            }
        } else if !mount {
            self.playing.remove(&states::device(target));
        }
        if let Some(error) = lighting_error {
            self.status.push_str(&format!(" · Lighting failed: {error}"));
        }
        self.save()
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
                Ok(Reply::Downloaded(path)) => {
                    self.status = format!("Saved to {}", path.display());
                }
                Ok(Reply::Checked(results)) => {
                    let total = results.len();
                    let checked = results.iter().filter(|(_, digest)| digest.is_some()).count();
                    self.index.apply_hashes(&mut self.db, results);
                    self.status = format!(
                        "Checked {checked} of {total} locations. Unavailable files kept separate."
                    );
                }
                Ok(Reply::Scan(root, games, n)) => {
                    let count = games.len();
                    if count > 0 {
                        self.db.remember_folder(root);
                    }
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
                Ok(Reply::Disk(outcome)) => self.pending_disk = Some(outcome),
                Ok(Reply::Played(i, mount, target, replay, ports, lighting_error)) => {
                    self.record_play(i, mount, &target, replay, ports, lighting_error);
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
    fn request_cover(&mut self, ctx: &egui::Context, path: PathBuf, stem: String, shot: bool) {
        if self.loading.is_some() || self.covers.contains_key(&path) {
            return;
        }
        let file = path.clone();
        let offline = self.db.offline;
        let cache = self.path.as_deref().and_then(Path::parent).map(|dir| dir.join("Game covers"));
        self.loading = Some((
            path,
            std::thread::spawn(move || {
                if stem.is_empty() {
                    thumbnail(&file, cache.as_deref())
                } else {
                    metadata::online_image(&file, &stem, shot, offline)
                }
            }),
        ));
        ctx.request_repaint();
    }

    fn cover(&mut self, ui: &mut Ui, i: usize, r: Rect, preview: bool) {
        if !ui.is_rect_visible(r) {
            return;
        }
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
            } else if !self.viewer.active() && !self.metadata.editing() && self.loading.is_none() {
                if let Some(file) = local {
                    self.request_cover(ui.ctx(), file.clone(), String::new(), false);
                } else if let Some((file, stem, shot)) = online {
                    self.request_cover(ui.ctx(), file, stem, shot);
                }
            }
        }
        let g = &self.db.games[i];
        let title = self.index.title(i);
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
            let top = if !preview && self.db.shelf.has_icons(title.fav, self.freezer.can_resume(i, self.frozen)) {
                26.
            } else { w * 0.06 };
            let a = r.left_top() + vec2(w * (0.58 + 0.085 * k as f32), top);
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
        if preview || !self.db.shelf.footer() {
            p.text(
                r.center_bottom() - vec2(0., 8.),
                Align2::CENTER_BOTTOM,
                g.format(),
                semibold(13.),
                Color32::WHITE,
            );
        }
    }

    fn scan(&mut self, p: PathBuf) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        self.status = format!("Scanning {}", p.display());
        self.job = Some(std::thread::spawn(move || {
            scan(p.clone(), &stop).map(|(v, n)| Reply::Scan(p, v, n))
        }));
    }
    fn show(&mut self, ui: &mut Ui, targets: &[UltimateTarget], folder: &Path) -> Option<Command> {
        if self.index.owner.len() != self.db.games.len() {
            self.rebuild();
        }
        self.poll(ui.ctx());
        self.freezer.previous_saves=self.db.freeze_options.previous_saves;
        self.freezer.poll(ui.ctx(), &self.db.games,self.path.as_deref(),&self.index.titles);
        self.show_loaded(ui, targets, folder)
    }

    fn show_loaded(&mut self, ui: &mut Ui, targets: &[UltimateTarget], folder: &Path) -> Option<Command> {
        let bar = egui::Panel::bottom("game-library-status")
            .exact_size(30.)
            .resizable(false)
            .show_separator_line(true)
            .frame(egui::Frame::NONE.fill(CARD()).inner_margin(egui::Margin {
                right: 20,
                ..egui::Margin::symmetric(10, 0)
            }))
            .show(ui, |ui| self.status_bar(ui, targets.is_empty()));
        let action = if ui.ctx().embed_viewports() {
            self.contents(ui, targets, folder)
        } else {
            window_resize_grip(ui, bar.response.rect.right_bottom());
            egui::CentralPanel::default()
                .show(ui, |ui| self.contents(ui, targets, folder))
                .inner
        };
        if let Some(mut picker) = self.usb.take() {
            match picker.show(ui.ctx(), targets) {
                usb::Choice::Browse => self.usb = Some(picker),
                usb::Choice::Scan(path) if self.job.is_none() => self.scan(path),
                _ => {}
            }
            return None;
        }
        action.or(bar.inner)
    }

    fn status_bar(&self, ui: &mut Ui, disconnected: bool) -> Option<Command> {
        let mut cmd = None;
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            if self.imported {
                ui.colored_label(TEAL,"Imported copy").on_hover_text("Manage → Return to main library");
            }
            if disconnected && self.source_manager.is_none() && self.portable.is_none() {
                if ui.link("Disconnected · Connect Ultimate…")
                    .on_hover_text("Connect to play or load saved games.").clicked()
                {
                    cmd = Some(Command::Connect);
                }
                ui.separator();
            }
            ui.small(format!(
                "{} games · {} files · {} music titles · {} copies",
                self.index.counts[0], self.index.files, self.index.counts[MUSIC], self.index.duplicates
            ));
            if self.job.is_some() || self.hashing.is_some() || !self.status.is_empty() {
                ui.separator();
                if self.job.is_some() || self.hashing.is_some() {
                    ui.add(egui::Spinner::new().size(14.));
                }
                let message = match (self.hashing.is_some(), self.status.is_empty()) {
                    (true, true) => "Checking copies…".to_owned(),
                    (true, false) => format!("Checking copies… · {}", self.status),
                    _ => self.status.clone(),
                };
                ui.add(egui::Label::new(RichText::new(&message).small()).truncate())
                    .on_hover_text(message);
            }
        });
        cmd
    }

    fn contents(&mut self, ui: &mut Ui, targets: &[UltimateTarget], folder: &Path) -> Option<Command> {
        if let Some(mut dialog) = self.portable.take() {
            let result = dialog.show(ui, self);
            if !dialog.close { self.portable = Some(dialog); }
            return result;
        }
        if !self.error.is_empty() {
            ui.colored_label(RED, &self.error);
            return None;
        }
        if self.source_manager.is_some() {
            self.show_sources(ui);
            return None;
        }
        let mut cmd = None;
        let mut dirty = false;
        self.states.refresh_cart(ui.ctx(), self.db.action_replay.as_deref());
        self.focus_search(ui);
        if self.shortcuts_allowed(ui) {
            if ui.input_mut(|i| hotkeys::take_command(&mut i.events, "command_finder")) {
                cmd = Some(Command::Finder);
            } else if ui.input_mut(|i| hotkeys::take_command(&mut i.events, "queue")) {
                cmd = Some(Command::Queue);
            }
        }
        self.resolve_destination(targets);
        let mut shelf_changed = false;
        if self.metadata.poll(ui.ctx(), &mut self.db, &self.index) {
            self.covers.retain(|_, img| img.is_some());
        }
        let previous_view = self.db.inspector;
        let toolbar_size = vec2(ui.available_width(), 36.);
        ui.allocate_ui_with_layout(toolbar_size, Layout::left_to_right(Align::Center), |ui| {
            let heading_threshold = if targets.is_empty() { 990. } else { 1170. };
            if ui.available_width() >= heading_threshold {
                ui.heading("Game Library");
                ui.separator();
            }
            if self.filter!=CONTINUE{ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for inspector in [false, true] {
                    let selected = self.db.inspector == inspector;
                    if view_button(ui, inspector, selected).clicked() && !selected {
                        self.db.inspector = inspector;
                    }
                }
            });}
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let launcher = |ui: &mut Ui, glyph, label: &str, action, fallback| {
                    let key = hotkeys::menu_key(&action, fallback);
                    icon_btn(ui, glyph, TEXT_SOFT(), &format!("{label}  {key}")).clicked()
                };
                if toolbar_size.x >= 915. {
                    if launcher(ui, Glyph::Download, "Operations Queue", Action::ToggleQueue, "Ctrl+J") {
                        cmd = Some(Command::Queue);
                    }
                    if launcher(ui, Glyph::Search, "Command finder", Action::CommandFinder, "Ctrl+P") {
                        cmd = Some(Command::Finder);
                    }
                }
                let saved = if toolbar_size.x < 865. {
                    icon_btn(ui,Glyph::Archive,TEXT_SOFT(),"Saved Games")
                } else {
                    ui.button("Saved Games").on_hover_text("Browse Monkey Freeze, native and Action Replay saves")
                };
                if saved.clicked(){
                    self.freezer.all();
                }
                toolbar_menu(ui, "Manage", Glyph::Gear, |ui| {
                    ui.set_min_width(170.);
                    if toolbar_size.x < 915. {
                        if ui.button("Command finder…").clicked() { cmd = Some(Command::Finder); ui.close(); }
                        if ui.button("Operations Queue").clicked() { cmd = Some(Command::Queue); ui.close(); }
                    }
                    if ui.add_enabled(self.job.is_none() && !self.states.busy(),
                        egui::Button::new("Library Sources…"))
                        .on_disabled_hover_text("Wait for the current library operation to finish.")
                        .clicked()
                    {
                        self.source_manager = Some(sources::Manager::open(self));
                        ui.close();
                    }
                    self.metadata.artwork_button(ui);
                    let idle = self.job.is_none() && !self.states.busy();
                    if ui.add_enabled(idle, egui::Button::new("Portable library…")).clicked() {
                        self.portable = Some(Box::new(portable::Dialog::new(self)));
                        ui.close();
                    }
                    if self.imported && ui.add_enabled(idle, egui::Button::new("Return to main library")).clicked() {
                        self.portable = Some(Box::new(portable::Dialog::return_to_main(self)));
                        ui.close();
                    }
                    if ui.button("Library settings…").clicked() {
                        self.settings_open = true;
                        ui.close();
                    }
                    if targets.is_empty() {
                        ui.separator();
                        if ui.button("Connect Ultimate…").clicked() {
                            cmd = Some(Command::Connect);
                            ui.close();
                        }
                    }
                });
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    toolbar_menu(ui, "Add games", Glyph::Plus, |ui| {
                        ui.set_min_width(170.);
                        if ui.button("Add folder…").clicked() {
                            ui.close();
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
                        if let Some(t) = targets.get(self.target) {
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
                                ui.close();
                                self.scan(t.site.path(&location))
                            }
                            if ui.button("Scan USB folder…")
                                .on_hover_text("Choose a USB drive or folder on this Ultimate. Includes subfolders.")
                                .clicked()
                            {
                                ui.close();
                                self.usb = Some(usb::Picker::new(t, folder));
                            }
                        }
                        if ui.button("Assembly64…").clicked() {
                            ui.close();
                            cmd = Some(Command::Assembly)
                        }
                    });
                });
                ui.spacing_mut().item_spacing.x = 6.;
                ui.add_space(4.);
                if !targets.is_empty() {
                    let device = targets.get(self.target);
                    let compact = toolbar_size.x < 840.;
                    let name = device.map_or_else(|| "Offline".to_owned(), |device| {
                        elide_with_suffix(ui.painter(), &device.name, &regular(14.),
                            if compact { 43. } else { 92. }, "…")
                    });
                    egui::ComboBox::from_id_salt("device")
                        .width(if compact { 88. } else { 140. })
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            for (i, t) in targets.iter().enumerate() {
                                ui.selectable_value(&mut self.target, i, ultimate::target_label(t));
                            }
                        }).response.on_hover_text(device.map_or_else(
                            || format!("{} is offline. Choose a C64 or reconnect it.", self.active_device.as_deref().unwrap_or("Ultimate")),
                            |device| device.name.clone()));
                    if !compact && device.is_some() {
                        ui.colored_label(TEAL, "●").on_hover_text("Connected Ultimate");
                    }
                }
                let (sorts,order)=if self.filter==CONTINUE{
                    (["Newest save","Oldest save","Title"],&mut self.continue_sort)
                }else{(["Title", "Last played", "Most played"],&mut self.sort)};
                egui::ComboBox::from_id_salt("order")
                    .width(132.)
                    .selected_text(sorts[*order])
                    .show_ui(ui, |ui| {
                        for (i, s) in sorts.iter().enumerate() {
                            ui.selectable_value(order, i, *s);
                        }
                    }).response.on_hover_text("Sort games");
                self.metadata.genre_filter(ui);
                let mut clear = false;
                let has_query = !self.query.is_empty();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    jb_field(ui, Id::unique("game-search"), &mut self.query, "Search games…",
                        Glyph::Search, regular(13.), &[], |ui| {
                            if has_query {
                                clear = icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Clear search").clicked();
                            }
                        });
                });
                if clear {
                    self.query.clear();
                }
            });
        });
        let target = targets.get(self.target);
        if let Some(t) = target {
            self.active_device = Some(states::device(t));
        }
        let ready = target.filter(|_|self.job.is_none() && !self.states.busy());

        ui.separator();
        if let Some(stop) = &self.stop {
            if ui.button("Cancel scan").clicked() {
                stop.store(true, Ordering::Relaxed)
            }
        }
        let rail = (self.filter==CONTINUE || !self.db.inspector)
            && (self.filter==CONTINUE || !self.db.games.is_empty())
            && ui.available_width() >= 840.
            && ui.available_height() >= 500.;
        if !rail {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding.x=5.;
                ui.spacing_mut().item_spacing.x=3.;
                self.filters(ui, false)
            });
            ui.separator();
        }
        let query = self.query.trim().to_lowercase();
        let mut ids=Vec::new();
        if self.filter==CONTINUE {
            let height=ui.available_height().max(100.);
            ui.horizontal_top(|ui|{
                if rail{
                    inset_panel(ui,188.,height,|ui|{
                        egui::ScrollArea::vertical().id_salt("shelf-filters").auto_shrink([false,false]).show(ui,|ui|self.filters(ui,true));
                    });
                }
                if self.filter==CONTINUE{
                    shelf::thumbnail_panel(ui,ui.available_width(),height,false,|ui|{
                        self.freezer.grid(ui,ready,&mut self.states,&mut cmd,&self.index,&self.metadata,&query,self.continue_sort,self.frozen,
                            !self.settings_open && !self.viewer.active() && !egui::Popup::is_any_open(ui.ctx()));
                    });
                }
            });
        }else{
        ids = self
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
            .filter_map(|t| if self.filter==SAVED {t.members.iter().copied().find(|&j|self.freezer.has_saves(j))}else{t.pick(&self.db,self.filter)})
            .collect::<Vec<_>>();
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
                || (self.filter==SAVED && !self.freezer.has_saves(self.selected))
                || self.selected >= self.db.games.len()
                || !ids
                    .iter()
                    .any(|&i| self.index.owner[i] == self.index.owner[self.selected]))
        {
            self.selected = ids[0];
            self.disk = 0;
            self.tab = 0;
            self.game_dialog = None;
        }
        if !ids.is_empty() {
            self.disk = self.disk.min(self.db.games[self.selected].files.len().saturating_sub(1));
        }
        let detail = self.db.inspector;
        let w = ui.available_width();
        let h = (ui.available_height() - if detail { 4. } else {
            shelf::reserve(w, ui.ctx().content_rect().height(), !ids.is_empty() && !self.db.games[self.selected].music())
        }).max(100.);
        if ids.is_empty() {
            if rail {
                ui.horizontal_wrapped(|ui| self.filters(ui, false));
            }
            ui.add_space(26.);
            ui.vertical_centered(|ui|{
 if self.db.games.is_empty(){ui.heading("Add your first game");ui.label("Choose a local folder, scan an Ultimate SD or USB folder or add a file from Assembly64.");ui.small("Place a matching JPG or PNG next to a game, or choose cover art after scanning.");}
 else if self.filter == SAVED && self.freezer.checking_saves() {
     ui.spinner();
     ui.weak("Checking saved games…");
 } else {ui.label("No matching games");}
 });
        } else {
            ui.horizontal_top(|ui| {
                if rail {
                    inset_panel(ui, 188., h, |ui| {
                        let height = (ui.available_height() - 69.).max(64.);
                        egui::ScrollArea::vertical()
                            .id_salt("shelf-filters")
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if height < 432. {
                                    ui.spacing_mut().item_spacing.y = 2.;
                                }
                                self.filters(ui, true);
                            });
                        ui.separator();
                        shelf_changed |= self.db.shelf.slider(ui);
                    });
                }
                let panel_width = (w * 0.35).clamp(424., 520.);
                let width = if detail {
                    w - panel_width - ui.spacing().item_spacing.x
                } else {
                    ui.available_width()
                };
                shelf::thumbnail_panel(ui, width, h, detail, |ui| {
                    let width = ui.available_width();
                    let columns = if detail {
                        1
                    } else {
                        ((width / self.db.shelf.width()) as usize).max(1)
                    };
                    let cell = (width - 12.) / columns as f32;
                    let fields = inspector::Columns::new(width);
                    if detail {
                        fields.header(ui, cell);
                    }
                    let rh = if detail { 44. } else { cell * 1.08 + 52. };
                    let (key, offset) = self.navigate_games(ui, &ids, columns, rh);
                    if let Some(shortcut) = key {
                        self.game_shortcut(shortcut, target, &mut dirty, &mut cmd);
                    }
                    let mut area = egui::ScrollArea::vertical()
                        .id_salt(self.games_scroll_key())
                        .max_height(ui.available_height())
                        .auto_shrink([false, false]);
                    if let Some(y) = offset { area = area.vertical_scroll_offset(y); }
                    area.show_rows(ui, rh, ids.len().div_ceil(columns), |ui, range| {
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
                                    if (resp.clicked() || resp.secondary_clicked())
                                        && self.index.owner[self.selected] != self.index.owner[i]
                                    {
                                        self.selected = i;
                                        self.tab = 0;
                                        self.disk = 0;
                                    }
                                    if resp.double_clicked() {
                                        self.viewer.open(&self.index.title(i).key, false);
                                    }
                                    let active =
                                        self.index.owner[self.selected] == self.index.owner[i];
                                    let shown = if active { self.selected } else { i };
                                    self.media.check(&self.db.games[shown]);
                                    if active {
                                        self.game_popup(&resp, key == Some(navigation::Shortcut::Menu),
                                            targets, folder, &mut dirty, &mut cmd);
                                    }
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
                                        self.cover(ui, shown, art, false);
                                        self.draw_badges(ui, shown, art);
                                        text.min.y = art.bottom() + 3.;
                                    } else {
                                        let thumb = Rect::from_center_size(
                                            rect.left_center() + vec2(19., 0.),
                                            vec2(25., 31.),
                                        );
                                        self.cover(ui, shown, thumb, false);
                                        text.min.x += 32.;
                                    }
                                    let g = &self.db.games[shown];
                                    let t = self.index.title(i);
                                    let title = &t.name;
                                    if t.fav && detail {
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
                                    let mut label = text;
                                    if detail {
                                        label.max.x -= fields.width();
                                    } else {
                                        label.max.y = label.top() + 17.;
                                    }
                                    ui.painter()
                                        .with_clip_rect(ui.clip_rect().intersect(label))
                                        .text(
                                            label.left_center(),
                                            Align2::LEFT_CENTER,
                                            elide_with_suffix(ui.painter(), title, &semibold(14.), label.width().max(0.), "…"),
                                            semibold(14.),
                                            if active {
                                                BLUE()
                                            } else {
                                                ui.visuals().text_color()
                                            },
                                        );
                                    let source = self.source_names.label(g);
                                    if detail {
                                        fields.fields(ui.painter(), text.right_center(), &source, &g.format(), &Game::date(t.last));
                                    } else {
                                        let meta = if let Some(d) = self.metadata.details(&t.key)
                                            && !d.year.is_empty()
                                        {
                                            format!("{} · {}", d.year, t.summary)
                                        } else if t.members.len() > 1 {
                                            t.summary.clone()
                                        } else if self.db.shelf.show_format() {
                                            if t.last == 0 { "Never played".to_owned() }
                                            else { format!("Played {}", Game::date(t.last)) }
                                        } else {
                                            format!("{}  ·  {}", source, g.format())
                                        };
                                        ui.painter()
                                            .with_clip_rect(ui.clip_rect().intersect(text))
                                            .text(text.left_bottom(), Align2::LEFT_BOTTOM, meta,
                                                regular(12.), TEXT_SOFT());
                                    }
                                    resp.on_hover_text(format!(
                                        "{}  ·  {}\n{}\nRight-click for actions · Double-click or press F3 to enlarge artwork",
                                        t.name, source,
                                        g.files[if active {self.disk} else {0}].display()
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
                    .max_height(ui.available_height().max(70.))
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(NAV_BG())
                            .stroke(Stroke::new(1., theme::BORDER()))
                            .corner_radius(8.)
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                self.controls(ui, targets, folder, &mut dirty, &mut cmd);
                            });
                    });
            }
        }
        }
        // View and filter preferences do not alter title membership. Rebuilding
        // here would discard the preview links, including pending cache results.
        self.show_game_dialog(ui.ctx(), targets, &mut dirty, &mut cmd);
        let view_changed = shelf_changed || previous_view != self.db.inspector || self.db.category != self.filter;
        self.db.category = self.filter;
        if dirty {
            self.save();
        } else if view_changed && let Some(path) = &self.path && let Err(e) = self.db.save(path) {
            self.status = format!("Could not remember library view · {e}");
        }
        let legacy=target.filter(|_|!self.frozen && self.job.is_none()).map(|t|(t,self.freeze_status(t)));
        if let Some(save) = self.freezer.show(ui, ready, &mut self.states,&self.db.games,self.selected,self.db.developer_tools,legacy,self.frozen).or_else(||cmd.take()) {
            if let Command::Cover(owner, image) = save {
                match self.use_saved_cover(owner, image) {
                    Ok(()) => {
                        self.status = format!("Updated cover · {}", self.index.titles[owner].name);
                        self.freezer.cover_notice = Some(self.status.clone());
                    }
                    Err(e) => {
                        self.status = e.clone();
                        self.freezer.error = e;
                    }
                }
            } else {
                cmd = Some(save);
            }
        }
        self.edit_metadata(ui);
        self.providers_ui(ui);
        if let Some(tool) = self.settings_panel(ui, ready.filter(|_| !self.frozen)) {
            cmd = Some(tool);
        }
        self.artwork_viewer(ui, &ids);
        self.states
            .dialogs(ui, target.filter(|_| self.job.is_none() && !self.frozen));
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
            let ports = self.port_preference(i);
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
                let event = ports.apply(&t);
                Ok(Reply::Played(i, false, t, true, Some(event), None))
            }));
        }
        self.media.poll(ui.ctx());
        self.show_entry_actions(ui.ctx());
        cmd
    }
    fn filters(&mut self, ui: &mut Ui, rail: bool) {
        let condensed = rail && ui.spacing().item_spacing.y <= 2.;
        for i in [0,1,2,CONTINUE,SAVED,3,4,5,6] {
            let name=match i{CONTINUE=>&"Continue playing",SAVED=>&"Saved games",_=>&FILTERS[i]};
            if rail && (i == 0 || i == 3) {
                if !condensed { ui.add_space(9.); }
                ui.small(if i == 0 { "LIBRARY" } else { "SOURCES" });
            }
            let count=match i{CONTINUE=>self.freezer.continue_count(self.frozen),SAVED=>self.freezer.saved_count(),_=>self.index.counts[i]};
            let count = if matches!(i, CONTINUE | SAVED) && self.freezer.checking_saves() {
                "…".to_string()
            } else { count.to_string() };
            let clicked = if rail {
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), if condensed { 26. } else { 34. }), Sense::click());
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
                ui.selectable_value(&mut self.filter, i, RichText::new(format!("{name}  {count}")).small())
                    .clicked()
            };
            if clicked {
                self.reselect = true;
                self.tab = 0;
                self.filter = i;
                match i {2=>self.sort=1,SAVED=>self.sort=0,CONTINUE=>self.continue_sort=0,_=>{}}
                ui.ctx().request_repaint();
            }
        }
    }
    fn game_header(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>, dirty: &mut bool, cmd: &mut Option<Command>) {
        let shelf = !self.db.inspector;
        let i = self.selected;
        let t = self.index.title(i);
        let mut fav = t.fav;
        let g = &self.db.games[i];
        self.disk = self.disk.min(g.files.len() - 1);
        let current=&g.files[self.disk];
        let mode = if g.release.is_none() && !g.music() {
            self.freezer.mode(current,if self.db.freeze_options.remember {&self.db.freeze_overrides} else {&self.session_modes})
        } else {
            None
        };
        let mut favourite = |ui: &mut Ui| {
            let star = ui.allocate_response(vec2(22., 24.), Sense::click());
            star.widget_info(||egui::WidgetInfo::selected(egui::Role::Button, true, fav, "Favourite"));
            icons::glyph(
                ui.painter(),
                star.rect.shrink(3.),
                Glyph::Star,
                if fav { ORANGE } else { TEXT_SOFT() },
            );
            if star.on_hover_text("Toggle favourite").clicked() {
                fav = !fav;
            }
        };
        let mut switch = None;
        let mut freeze_changed = false;
        self.states
            .select(self.path.as_deref().and_then(|p| states::folder(p, g)));
        self.states.prg = ext(&g.files[0]) == "PRG" && g.files.len() == 1;
        self.states.detect_manual(ui.ctx(), target, g, self.job.is_none());
        self.states.check_selection(ui.ctx(), g);
        let mut port_change = None;
        let mut lighting_change = None;
        let mut play_request = None;
        let mut request_set = false;
        let mut request_vice = false;
        let mut request_copy = false;
        let vice_width = if vice::eligible(&g.files[self.disk]) { 96. } else { 0. };
        let player_ready = self.job.is_none() && !self.states.busy();
        let mut choose_player = |ui: &mut Ui| {
            if vice_width > 0. {
                request_vice = ui.add_enabled(player_ready,egui::Button::new("Play on…"))
                    .on_hover_text("Choose VICE on this PC or review a one-time Ultimate launch.")
                    .on_disabled_hover_text("Wait for the current operation to finish.").clicked();
            }
        };
        let copy_width = if copy_play::eligible(g) && ui.available_width() >= 390. { 155. } else { 0. };
        let copy_enabled = !self.frozen && self.job.is_none() && !self.states.busy();
        let mut copy_button = |ui: &mut Ui| {
            if copy_width > 0. {
                request_copy = ui.add_enabled(copy_enabled, egui::Button::new("Copy to and play…"))
                    .on_hover_text("Review this version and copy it to a new Ultimate folder. Nothing starts automatically.")
                    .on_disabled_hover_text("Resume the paused game or wait for the current operation to finish.")
                    .clicked();
            }
        };
        let mut launch_buttons = |ui: &mut Ui| {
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
            let mut freeze_toggle = |ui: &mut Ui, browser: &freezer::Browser, dirty: &mut bool| {
                if !g.music() {
                    *dirty |= browser.launch_checkbox(ui, path, mode, if self.db.freeze_options.remember {&mut self.db.freeze_overrides} else {&mut self.session_modes}).changed();
                }
            };
            for run in [true, false] {
                if !run && !d64 {
                    continue;
                }
                let (caption, just_mount) = actions::play_label(g, self.disk, run);
                let key = &self.index.title(i).key;
                let mut mode_saved = self.db.joystick_ports.get(key).copied();
                let show_ports = run && !just_mount && !g.music();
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
                    if run { 99. } else { 100. }
                } else if !g.music() && !mount {
                    66.
                } else {
                    let room = ui.available_width()
                        - if g.files.len() > 1 { 114. } else { 0. };
                    if d64 { ((room - 122.) / 2.).max(90.) } else { room.max(58.) }
                };
                button = button.min_size(vec2(button_width, 38.));
                let reason = actions::blocked(g, self.disk, available, &self.freezer, &self.media,
                    self.frozen, self.job.is_some() || self.states.busy());
                let play = ui
                    .add_enabled(reason.is_none(), button)
                    .on_disabled_hover_text(reason.unwrap_or_default())
                    .on_hover_text(
                        if g.release.is_none() && MediaAction::for_path(path)==Some(MediaAction::PlaySid) {
                            "Review subtunes and playback. Right-click to add to the SID queue."
                        } else {
                            "Right-click Play to choose lighting and joystick settings. Review linked profiles separately."
                        },
                    );
                if run && g.release.is_none() && MediaAction::for_path(path)==Some(MediaAction::PlaySid) {
                    let mut add = |ui:&mut Ui, menu:bool| {
                        if ui.add_enabled(reason.is_none(),egui::Button::new("Add to SID queue"))
                            .on_disabled_hover_text(reason.unwrap_or_default()).clicked()
                            && let Some(t)=available {
                            *cmd=Some(Command::Sid(t.clone(),path.clone(),false));
                            if menu{ui.close()}
                        }
                    };
                    play.context_menu(|ui| {
                        add(ui,true);
                    });
                    add(ui,false);
                }
                if shelf && run && !g.music() {
                    self.freezer.continue_button(ui, i, available.filter(|_| reason.is_none()), &mut self.states, cmd, self.frozen);
                }
                if show_ports && joystick::selector(ui, &mut mode_saved) {
                    port_change = Some((key.clone(), mode_saved));
                }
                let developer = self.db.developer_tools;
                let prg = ext(path) == "PRG";
                if run && !just_mount && !g.music() && play.enabled()
                    && let Some(t) = available {
                    let label = mode_saved.map_or("Learn on launch", joystick::Mode::name);
                    play.clone().on_hover_text(format!("Joystick ports · {label}. Right-click to change."));
                    play.context_menu(|ui| {
                        ui.menu_button(format!("Joystick ports · {label}"), |ui| {
                            if joystick::choices(ui, &mut mode_saved) {
                                port_change = Some((key.clone(), mode_saved));
                            }
                        });
                        if let Some(choice) = self.db.lighting.menu(ui, key) {
                            lighting_change = Some((key.clone(), choice));
                        }
                        if prg && ui.button("Saved Games…").clicked() {
                            self.freezer.version(i);
                            ui.close();
                        }
                        if developer {
                            ui.weak("Starts 6510 tracking before launch. Debug traffic may be multicast. Use a trusted network.");
                            if ui.button("Play with hardware tracking").clicked() {
                                *cmd = Some(Command::TrackedPlay(t.clone(), i, self.disk));
                                ui.close();
                            }
                        }
                    });
                }
                if play.clicked() {
                    play_request = Some(run);
                }
            }
            if !shelf {freeze_toggle(ui,&self.freezer,&mut freeze_changed);}
            disk_picker(ui,&mut self.disk);
            if disk_launch::grouped(g) {
                request_set = ui.button("Use as disk set")
                    .on_hover_text("Review the disk order and start on the Ultimate holding this version.")
                    .clicked();
            }
        };
        if shelf {
            ui.horizontal(|ui| {
                let room = (ui.available_width() - 34. - copy_width - vice_width).max(60.);
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(RichText::new(&t.name).size(21.).strong()).truncate())
                        .on_hover_text(&t.name);
                });
                choose_player(ui);
                copy_button(ui);
                favourite(ui);
            });
            let mut summary = self.metadata.summary(&t.key);
            if summary.is_empty() {
                summary = format!("{} · {}", g.format(), self.source_names.label(g));
                if t.plays > 0 { summary.push_str(&format!(" · {} plays",t.plays)); }
            }
            ui.add(egui::Label::new(RichText::new(summary).small().color(TEXT_SOFT())).truncate())
                .on_hover_text(g.location());
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding.x = 6.;
                launch_buttons(ui);
            });
            if !g.music() {
                ui.add_space(3.);
                ui.horizontal(|ui| {
                    freeze_changed |= self.freezer.launch_checkbox(ui,current,mode,
                        if self.db.freeze_options.remember {&mut self.db.freeze_overrides} else {&mut self.session_modes}).changed();
                    if mode.is_none() && let Some(j) = self.freezer.alternative(&self.db.games, &t.members, i) {
                        let alt = &self.db.games[j];
                        if ui.link("Switch to PRG").on_hover_text(format!("Enable Monkey Freeze for this version without launching it.\n{}", alt.location())).clicked() {
                            switch = Some(j);
                        }
                    }
                });
                self.freezer.compatibility(ui, current, mode.is_some());
            }
        } else {
            ui.horizontal(|ui| {
                let room = (ui.available_width() - 34. - copy_width - vice_width).max(60.);
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(RichText::new(&t.name).strong().size(20.)).truncate())
                        .on_hover_text(&t.name);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    favourite(ui);
                    copy_button(ui);
                    choose_player(ui);
                });
            });
            let summary = self.metadata.summary(&t.key);
            let subtitle = if summary.is_empty() {
                format!(
                    "{} · {} · {} launches",
                    g.format(),
                    self.source_names.label(g),
                    t.plays
                )
            } else {
                summary
            };
            ui.add(egui::Label::new(RichText::new(&subtitle).color(TEXT_SOFT())).truncate())
                .on_hover_text(&subtitle);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.spacing_mut().button_padding.x = 6.;
                launch_buttons(ui);
            });
        }
        if !shelf && !g.music(){
            self.freezer.summary(ui,i,current,self.filter==SAVED,target.filter(|_|self.job.is_none()&&!self.states.busy()),&mut self.states,cmd,self.frozen);
        }
        if fav != t.fav {
            for &j in &t.members {
                self.db.games[j].favourite = fav;
            }
            *dirty = true;
        }
        if request_vice {
            self.open_vice();
        } else if request_copy {
            self.game_dialog = Some(actions::GameDialog::StartCopy);
        } else if request_set {
            self.game_dialog = Some(actions::GameDialog::StartSet);
        } else if let Some(run) = play_request {
            self.play_selected(target, run, cmd);
        }
        if let Some(j) = switch {
            self.selected = j;
            self.disk = 0;
            let path = &self.db.games[j].files[0];
            let overrides = if self.db.freeze_options.remember {&mut self.db.freeze_overrides} else {&mut self.session_modes};
            freeze_changed |= self.freezer.enable(path, overrides);
        }
        if freeze_changed && self.db.freeze_options.remember
            && let Some(path) = &self.path && let Err(e) = self.db.save(path)
        {
            self.status = format!("Could not save Monkey Freeze preference · {e}");
        }
        if let Some((key, choice)) = lighting_change {
            self.set_title_lighting(key, choice);
        }
        if let Some((key, choice)) = port_change
            && let Err(error) = self.set_ports(key, choice)
        {
            self.status = error;
        }
    }
    fn profile_controls(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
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
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(84., 28.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_width(84.);
                            ui.label(label);
                        },
                    );
                    choose_profile(ui, &self.profiles, id, profile, default, Some(ui.available_width()));
                });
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
                .add_enabled(self.job.is_none() && !self.states.busy(), egui::Button::new("Remove"))
                .on_hover_text("Remove selected location or disk set from the library. Original files are kept.")
                .clicked()
            {
                remove = true;
            }
        };
        let effective = selectors(ui);
        ui.horizontal(|ui| {
            review(ui, effective);
            ui.with_layout(Layout::right_to_left(Align::Center), &mut remove_button);
        });
        *dirty |= t.set_base(&mut self.db, base);
        if remove {
            self.request_remove(i);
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
#[derive(Serialize, Deserialize)]
pub(super) enum FreezeTool {
    Game(Option<PathBuf>),
    Diagnostics,
    TestCartridges,
}
enum Command {
    Sid(UltimateTarget,PathBuf,bool),
    CompareProfiles,
    Finder,
    Queue,
    DeviceLocks(UltimateTarget),
    CopyPlay(Box<copy_play::Plan>),
    Cover(usize, image::RgbImage),
    Tool(UltimateTarget, FreezeTool),
    Legacy(UltimateTarget),
    Cold(UltimateTarget, freezer::SavedGame),
    TrackedPlay(UltimateTarget,usize,usize),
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
    fn library_status_stays_at_the_bottom_across_views_and_resizes() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let mut lib = Library::default();
        lib.db.games = group(vec!["Demo.prg".into()]);
        lib.rebuild();
        lib.status = "Checking a long library path ".repeat(20);
        for (filter, inspector) in [(0, false), (0, true), (CONTINUE, false), (SAVED, false)] {
            lib.filter = filter;
            lib.db.inspector = inspector;
            for size in [vec2(740., 540.), vec2(1450., 1050.)] {
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ui| { lib.show(ui, &[], Path::new("")); });
                out.textures_delta.clear();
                for prefix in ["Disconnected", "1 games", "Checking a long"] {
                    assert!(out.shapes.iter().any(|shape| {
                        let egui::Shape::Text(text) = &shape.shape else { return false };
                        let rect = Rect::from_min_size(text.pos, text.galley.size());
                        text.galley.job.text.starts_with(prefix) && rect.top() >= size.y - 31.
                            && rect.bottom() <= size.y && rect.right() <= size.x
                            && shape.clip_rect.contains(rect.center())
                    }), "{prefix} at {size:?}, filter {filter}, inspector {inspector}");
                }
            }
        }
    }

    #[test]
    fn library_view_icons_show_labels_and_switch_views() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let mut lib = Library::default();
        let mut frame = |events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(740., 540.))),
                events,
                ..Default::default()
            }, |ui| { lib.show(ui, &[], Path::new("")); });
            output.textures_delta.clear();
            (lib.db.inspector, output.shapes)
        };
        frame(vec![]);
        for (mode, label) in [(true, "Library inspector"), (false, "Cover shelf")] {
            let pos = ctx.read_response(Id::unique(("library-view", mode))).unwrap().rect.center();
            frame(vec![egui::Event::PointerMoved(pos)]);
            assert!((0..60).any(|_| frame(vec![]).1.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(t) if t.galley.job.text == label)
            })), "Missing tooltip for {label}");
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            frame(vec![button(true)]);
            assert_eq!(frame(vec![button(false)]).0, mode);
            // egui suppresses tooltips for pointer movements within 100 ms of a click.
            for _ in 0..8 {
                frame(vec![]);
            }
        }
    }

    #[test]
    fn library_toolbar_menus_expose_secondary_actions() {
        for (menu, items) in [
            ("Add games", &["Add folder…", "Assembly64…"][..]),
            ("Manage", &["Library Sources…", "Artwork & data…", "Portable library…", "Library settings…", "Connect Ultimate…"][..]),
        ] {
            let ctx = egui::Context::default();
            theme::apply(&ctx, &Default::default());
            let mut lib = Library::default();
            let mut frame = |events| {
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(740., 540.))),
                    events,
                    ..Default::default()
                }, |ui| { lib.show(ui, &[], Path::new("")); });
                output.textures_delta.clear();
                output.shapes.iter().filter_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else { return None };
                    Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                }).collect::<HashMap<_, _>>()
            };
            frame(vec![]);
            let pos = ctx.read_response(Id::unique(("library-menu", menu))).unwrap().rect.center();
            frame(vec![egui::Event::PointerMoved(pos)]);
            assert!((0..60).any(|_| frame(vec![]).contains_key(menu)), "Missing tooltip for {menu}");
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(vec![button(false)]);
            let visible = frame(vec![]);
            for item in items {
                assert!(visible.contains_key(*item), "{item} missing from {menu}");
            }
        }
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
                lib.rebuild();
                lib.db.joystick_ports.insert(lib.index.title(0).key.clone(), joystick::Mode::Swapped);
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
                if inspector && size.x > 800. {
                    for name in ["Soundtrack", "Preferred", "Manage…", "Override"] {
                        assert!(
                            names.contains(name),
                            "Missing {name} inspector={inspector}: {names:?}"
                        );
                    }
                }
                assert!(names.contains("Swapped"), "Joystick mode missing at {size:?}");
                assert!(names.contains("Play on…"), "One-time launch selector missing at {size:?}");
                assert!((positions["Swapped"].y - positions["Play"].y).abs() < 5.);
                if !inspector {
                    for name in ["Preferred", "Saved Games", "View all", "•••", "Profile"] {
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
                    let toggle = positions["Launch with Monkey Freeze"];
                    assert!(toggle.y > positions["Play"].y);
                    assert!((positions["Profile"].y - positions["Version"].y).abs() < 5., "{size:?} {positions:?}");
                    assert!(positions["•••"].x > positions["Profile"].x);
                    assert!(positions["Profile"].y > toggle.y);
                    assert!(positions["View all"].x > positions["Saved Games"].x);
                    for hidden in ["Favourite","Override","Remove","Details…","Choose custom cover…","Match sources…"] {
                        assert!(!names.contains(hidden));
                    }
                    let gear=ctx.read_response(Id::unique(("library-menu","Game settings"))).unwrap();
                    assert!(Rect::from_min_size(egui::Pos2::ZERO,size).contains_rect(gear.rect));
                }
                for mode in [false, true] {
                    let button = ctx.read_response(Id::unique(("library-view", mode))).unwrap();
                    assert!(Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(button.rect));
                }
                for menu in ["Add games", "Manage"] {
                    let button = ctx.read_response(Id::unique(("library-menu", menu))).unwrap();
                    assert!(Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(button.rect));
                }
                for hidden in ["Add games", "Manage", "Cover shelf", "Library inspector", "Add folder…", "Assembly64…", "Format priority", "Library settings…", "Connect Ultimate…"] {
                    assert!(!names.contains(hidden), "{hidden} visible with menus closed");
                }
                for text in [
                    "Play",
                    "Launch with Monkey Freeze",
                    "Review…",
                    "Choose custom cover…",
                    "Restore cover",
                    "Remove",
                    "Game 0",
                ] {
                    if !inspector && !matches!(text,"Play"|"Launch with Monkey Freeze"|"Game 0") {continue;}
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
        if self.games.visible || self.games.freezer.root.as_os_str().is_empty() {
            let folder = if self.games.imported {
                self.games.path.as_deref().and_then(Path::parent).map(Path::to_owned)
            } else {
                self.settings.live_capture.folder.clone().filter(|_| self.settings.live_capture.enabled)
            };
            let root = folder.unwrap_or_else(config::home)
                .join("Monkey Freeze").join("Games");
            self.games.freezer.prepare(root);
        }
        self.games.states.poll(ctx);
        if let Some((message, error)) = self.games.states.pane_notice.take() {
            self.toast(message, error);
        }
        if !self.games.visible {
            if self.games.job.is_some() {
                self.games.poll(ctx);
            }
            self.finish_library_disk();
            return;
        }
        let targets = self.ultimate_sessions.clone();
        let folder = self.ap_ref().path.clone();
        let mut cmd = None;
        let mut keep = true;
        self.games.frozen = self.has_frozen_game();
        let active = self.linked_game_id().map(str::to_owned);
        self.games.freezer.active_game(active);
        let lib = &mut self.games;
        lib.source_names = versions::SourceNames::new(&self.settings.connections, &targets);
        lib.vice_disconnected = self.settings.connections.iter()
            .filter(|p| p.ultimate_http_port.is_some() && !targets.iter().any(|t| remote::matches_ultimate(p,t)))
            .map(|p| (identity::profile_name(p),identity::profile_accent(p))).collect();
        if lib.reviewing && self.ultimate_config.is_none() {
            lib.refresh_profiles();
            lib.reviewing = false;
        }
        if ctx.embed_viewports() {
            egui::Window::new("Game Library")
                .default_size(vec2(980., 720.))
                .min_size(vec2(720., 520.))
                .open(&mut keep)
                .show_with_grip(ctx, |ui| cmd = lib.show(ui, &targets, &folder));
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
                        if lib.job.is_some() || lib.portable.as_ref().is_some_and(|d| d.busy()) {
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
                    cmd = lib.show(ui, &targets, &folder);
                },
            );
        }
        lib.visible = keep;
        if !keep {
            lib.usb = None;
            lib.viewer.close();
            lib.settings_open = false;
            lib.source_manager = None;
            if !lib.portable.as_ref().is_some_and(|d|d.busy()) {lib.portable = None;}
            lib.entry_actions = Default::default();
            lib.game_dialog = None;
            lib.menu_position = None;
            lib.states.dismiss();
        }
        self.finish_library_disk();
        match cmd {
            Some(Command::Sid(t,path,play)) => {
                self.games.visible=false;
                self.open_sid(Some(path),Some(t.site),true,if play {super::sid_player::Intent::Play} else {super::sid_player::Intent::Add});
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
            Some(Command::CompareProfiles) => {
                self.games.visible = false;
                self.compare_saved_profiles();
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
            Some(Command::Legacy(t)) => self.games.status=self.games.pane_freeze(&t),
            Some(Command::Tool(t, tool)) => {
                match self.library_freeze(ctx, &t, tool) {
                    Ok(()) => self.games.visible = false,
                    Err(e) => self.games.status = e,
                }
            }
            Some(Command::Cold(t, save)) => {
                match self.open_saved_game(ctx, &t, save) {
                    Ok(()) => {self.games.visible=false;self.games.freezer.dismiss();},
                    Err(e) => { self.games.status=e.clone(); self.games.freezer.error=e; },
                }
            }
            Some(Command::TrackedPlay(t,i,disk)) => {
                let game=self.games.db.games[i].clone();
                let lights = self.games.db.lighting.selected(&self.games.index.title(i).key);
                let ports=self.games.port_preference(i);
                let ready=match self.track_before_play(ctx,&t) {
                    Ok(rx)=>rx,
                    Err(error)=>{self.games.status=error;return;}
                };
                self.games.status=format!("Waiting for 6510 tracking before starting {}",game.title);
                self.games.job=Some(std::thread::spawn(move || {
                    ready.recv_timeout(std::time::Duration::from_secs(20))
                        .map_err(|_|"Tracking did not start. Game launch cancelled.".to_string())??;
                    launch(&game,disk,&t,true)?;
                    let event=ports.apply(&t);
                    let warning = lighting::apply(&t, lights);
                    Ok(Reply::Played(i,false,t,false,Some(event),warning))
                }));
            }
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
            Some(Command::CopyPlay(plan)) => self.enqueue_edition(*plan),
            Some(Command::DeviceLocks(target)) => {
                menubar::protection::request_device_details(ctx, &target);
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
            Some(Command::Finder | Command::Queue) if matches!(self.modal, Modal::None) => {
                if matches!(cmd, Some(Command::Finder)) {
                    self.run(Action::CommandFinder, ctx);
                } else {
                    self.queue_open = true;
                }
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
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
