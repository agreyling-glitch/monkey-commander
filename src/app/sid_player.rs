//! SID queues. Device paths are relative to a verified identity, never a URL.
use super::*;
use backup::Read as Worker;
use monkey_commander_domain::remote::{self as url, Site};
use monkey_commander_infra::{
    hvsc::SID_LIMIT,
    safety::{self, Identity, Mode},
    ultimate::{MediaAction, MediaSource},
};
use preview::sid::Metadata;
use remote::UltimateTarget;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;
mod timing;
pub(super) mod view;
pub(super) use view::{LivePanel, LiveTool};

// An untrusted playlist cannot trigger network requests merely by being opened.
const MAX_FILES: usize = 4096;
const MAX_LIST_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Source {
    Pc(PathBuf),
    Ultimate { id: String, path: String },
}

fn machine(t: &UltimateTarget) -> Result<String, String> {
    let info = t.client.protection_details();
    info.id
        .filter(|_| info.state == Identity::Verified)
        .ok_or_else(|| "Verify this Ultimate in Safe Mode → Device locks first.".into())
}
fn verify(t: &UltimateTarget, id: &str) -> Result<(), String> {
    if machine(t)? != id || safety::device_id(&t.client.probe_identity()?) != Some(id) {
        return Err("The Ultimate identity changed. Reconnect the original device.".into());
    }
    Ok(())
}
fn supported(path: &Path) -> bool {
    ultimate::supports_file(path) && MediaAction::for_path(path) == Some(MediaAction::PlaySid)
}
impl Source {
    fn from_path(path: &Path, t: Option<&UltimateTarget>) -> Result<Self, String> {
        if !supported(path) {
            return Err("Select a .sid file on this PC or the connected Ultimate.".into());
        }
        if let Some((site, path)) = url::split(path) {
            let t = t
                .filter(|t| t.site == site)
                .ok_or("Select the Ultimate that holds this SID.")?;
            Ok(Self::Ultimate {
                id: machine(t)?,
                path,
            })
        } else {
            Ok(Self::Pc(path.to_owned()))
        }
    }
    fn path(&self) -> &Path {
        match self {
            Self::Pc(p) => p,
            Self::Ultimate { path, .. } => Path::new(path),
        }
    }
    fn origin(&self) -> String {
        match self {
            Self::Pc(_) => "This PC".into(),
            Self::Ultimate { path, .. } => format!(
                "/{}",
                path.trim_start_matches('/')
                    .split('/')
                    .next()
                    .unwrap_or_default()
            ),
        }
    }
    fn validate(&self) -> Result<(), String> {
        let ok = match self {
            Self::Pc(p) => p.is_absolute() && !is_remote(p) && !is_device(p) && supported(p),
            Self::Ultimate { id, path } => {
                !id.is_empty()
                    && id.len() <= 128
                    && path.starts_with('/')
                    && !path.contains(['\\', '*', '?', '\r', '\n', '\0'])
                    && path[1..].split('/').all(|s| !matches!(s, "" | "." | ".."))
            }
        };
        if !ok || MediaAction::for_path(self.path()) != Some(MediaAction::PlaySid) {
            return Err("Invalid playlist file location.".into());
        }
        Ok(())
    }
    fn read(&self, target: Option<&UltimateTarget>) -> Result<Vec<u8>, String> {
        self.validate()?;
        let p = match self {
            Self::Pc(p) => p.to_owned(),
            Self::Ultimate { id, path } => {
                let t = target.ok_or("Connect to the Ultimate that holds this file.")?;
                verify(t, id)?;
                t.site.path(path)
            }
        };
        let (bytes, len) = xfer::read_limited(&p, SID_LIMIT + 1)
            .map_err(|e| format!("Cannot read {}. {e}", self.path().display()))?;
        if bytes.len() > SID_LIMIT || bytes.len() as u64 != len {
            return Err("SID is incomplete or exceeds the 1 MiB inspection limit.".into());
        }
        Ok(bytes)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    source: Source,
    song: u16,
}
#[derive(Clone, Serialize, Deserialize)]
struct Track {
    entry: Entry,
    meta: Metadata,
    digest: [u8; 32],
    library: bool,
}
impl Track {
    fn library_path(&self, target: &UltimateTarget) -> PathBuf {
        match &self.entry.source {
            Source::Pc(p) => p.clone(),
            Source::Ultimate { path, .. } => target.site.path(path),
        }
    }
    fn inspect(
        source: Source,
        song: Option<u16>,
        library: bool,
        target: Option<&UltimateTarget>,
    ) -> Result<Self, String> {
        let bytes = source.read(target)?;
        let (_, mut meta) = preview::sid::inspect(&bytes, true).map_err(|e| e.to_string())?;
        if meta.title == "—" {
            meta.title = source
                .path()
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        }
        let song = song.unwrap_or(meta.start);
        if !(1..=meta.songs).contains(&song) {
            return Err("The saved subtune is unavailable. Check the source file.".into());
        }
        Ok(Self {
            entry: Entry { source, song },
            meta,
            digest: Sha256::digest(&bytes).into(),
            library,
        })
    }
    fn length(&self) -> Option<Duration> {
        self.meta.times.as_ref()?.subtune(self.entry.song)
    }
    fn launch(&self, target: &UltimateTarget, id: &str) -> Result<Instant, String> {
        let source = self.checked_source(target, id)?;
        target.client.play_queue_sid(id, source, self.entry.song)
    }
    fn checked_source(&self, target: &UltimateTarget, id: &str) -> Result<MediaSource, String> {
        target.client.queue_sid_guard(id)?;
        let bytes = self.entry.source.read(Some(target))?;
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != self.digest {
            return Err(
                "This SID changed after review. Add the file again before playing it.".into(),
            );
        }
        let path = self
            .entry
            .source
            .path()
            .file_name()
            .ok_or("Missing filename.")?
            .into();
        Ok(MediaSource::Memory {
            path,
            bytes: bytes.into(),
        })
    }
}

#[derive(Default)]
struct Queue {
    files: Vec<Track>,
    selected: usize,
    current: Option<(usize, Instant)>,
    timer: Option<timing::Timer>,
    timing_note: String,
    needs_restart: bool,
}
impl Queue {
    fn append(&mut self, files: Vec<Track>) -> Result<(), String> {
        if files.is_empty() || self.files.len() + files.len() > MAX_FILES {
            return Err("The queue holds up to 4,096 files. Remove entries first.".into());
        }
        self.disarm("Queue changed. Manual advance is active.");
        self.selected = self.files.len();
        self.files.extend(files);
        Ok(())
    }
    fn playing(&self) -> Option<usize> {
        self.current.map(|(i, _)| i)
    }
    fn move_to(&mut self, j: usize) {
        let i = self.selected;
        if i >= self.files.len() || j >= self.files.len() {
            return;
        }
        self.disarm("Queue order changed. Manual advance is active.");
        self.files.swap(i, j);
        if let Some((k, _)) = &mut self.current {
            if *k == i {
                *k = j
            } else if *k == j {
                *k = i
            }
        }
        self.selected = j
    }
    fn remove(&mut self) {
        let i = self.selected;
        if i >= self.files.len() || self.playing() == Some(i) {
            return;
        }
        self.disarm("Queue changed. Manual advance is active.");
        self.files.remove(i);
        if let Some((k, _)) = &mut self.current
            && *k > i
        {
            *k -= 1
        }
        self.selected = i.min(self.files.len().saturating_sub(1));
    }
    fn sync(&mut self, t: &UltimateTarget) -> Option<Instant> {
        let (i, started) = self.current?;
        if let Some((launch, n, elapsed)) = t.client.sid_session()
            && started == launch
        {
            self.files[i].entry.song = n;
            return elapsed;
        }
        // A timer receipt may be crossing the frame boundary. Poll it before
        // treating a different launch as an external change.
        if self.timer.is_none() {
            self.current = None;
        }
        None
    }
}
#[derive(Serialize, Deserialize)]
struct Playlist {
    name: String,
    entries: Vec<Entry>,
}
impl Playlist {
    fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty()
            || self.name.chars().count() > 80
            || self.name.chars().any(char::is_control)
        {
            return Err("Enter a playlist name of 1–80 characters.".into());
        }
        if self.entries.is_empty() || self.entries.len() > MAX_FILES {
            return Err("A playlist needs 1–4,096 files.".into());
        }
        for entry in &self.entries {
            entry.source.validate()?;
            if !(1..=256).contains(&entry.song) {
                return Err("Invalid subtune number.".into());
            }
        }
        Ok(())
    }
    fn save(&self, dir: &Path) -> Result<(), String> {
        self.validate()?;
        if safety::mode() == Mode::ReadOnly {
            return Err("Read only prevents saving playlists.".into());
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_LIST_BYTES {
            return Err("Playlist paths exceed the 4 MiB limit.".into());
        }
        let path = dir.join(format!(
            "{:x}.json",
            Sha256::digest(self.name.to_lowercase().as_bytes())
        ));
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        monkey_commander_infra::write_new_file(&path, &bytes).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "That name is already in use. Choose another name.".into()
            } else {
                e.to_string()
            }
        })
    }
    fn load(path: &Path) -> Result<Self, String> {
        let mut data = vec![];
        fs::File::open(path)
            .and_then(|f| f.take(MAX_LIST_BYTES + 1).read_to_end(&mut data))
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > MAX_LIST_BYTES {
            return Err("Playlist is too large.".into());
        }
        let list: Self = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        list.validate()?;
        Ok(list)
    }
    fn conflict(&self, id: &str) -> Option<&'static str> {
        self.entries.iter().any(|e|matches!(&e.source,Source::Ultimate{id:key,..} if key!=id))
            .then_some("This playlist needs a different Ultimate. Select the machine that holds its files.")
    }
}
fn list_dir() -> Result<PathBuf, String> {
    config::config_root()
        .map(|p| p.join("Monkey Commander/SID Playlists"))
        .ok_or_else(|| "The PC settings folder is unavailable.".into())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Page {
    Add,
    #[default]
    Queue,
    Lists,
    Live,
    Tray,
    Timing,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Route {
    #[default]
    Pane,
    Library,
    Pc,
}
#[derive(Clone, Copy, Default)]
pub(super) enum Intent {
    #[default]
    Inspect,
    Add,
    Play,
}
enum Outcome {
    Inspected(Track, Intent),
    Append(Vec<Track>),
    Played(Track, Option<usize>, Instant),
    Picked(Option<PathBuf>),
}
struct Review {
    track: Track,
    index: Option<usize>,
}
#[derive(Default)]
pub(super) struct Player {
    queues: HashMap<String, Queue>,
    // In-memory descriptions only. Opening a saved list never reads its paths.
    labels: HashMap<Source, Metadata>,
    return_to_library: bool,
    site: Option<Site>,
    // Keep the identity reviewed at selection, even if this endpoint changes
    // while a background read or hardware acknowledgement is outstanding.
    selected_id: Option<String>,
    page: Page,
    route: Route,
    panes: Vec<PathBuf>,
    library: Vec<PathBuf>,
    local: Vec<PathBuf>,
    path: Option<PathBuf>,
    detail: Option<Track>,
    review: Option<Review>,
    saving: Option<String>,
    lists: Vec<Playlist>,
    choice: usize,
    work: Option<Worker<Outcome>>,
    sending: bool,
    status: String,
    error: String,
    menu: bool,
    drawer_closed: bool,
    live_tool: Option<LiveTool>,
    picture: Option<egui::TextureHandle>,
    compact: bool,
}
impl Player {
    fn page(&mut self, page: Page) {
        self.compact = false;
        self.review = None;
        self.saving = None;
        self.page = page;
        self.menu = false;
        self.status.clear();
        self.error.clear();
    }
    fn select(&mut self, t: &UltimateTarget) {
        self.site = Some(t.site.clone());
        self.selected_id = machine(t).ok();
        self.detail = None;
        self.path = None;
        self.page(self.page);
        self.status = format!("Controls switched to {}. Playback unchanged.", t.name);
    }
    fn load_lists(&mut self) {
        self.lists.clear();
        self.choice = 0;
        let Ok(dir) = list_dir() else { return };
        if !dir.exists() {
            return;
        }
        let Ok(files) = fs::read_dir(dir) else {
            self.error = "Cannot open the SID Playlists folder.".into();
            return;
        };
        for f in files.flatten() {
            if f.path().extension().is_some_and(|e| e == "json") {
                match Playlist::load(&f.path()) {
                    Ok(list) => self.lists.push(list),
                    Err(e) => self.error = format!("Cannot read {}. {e}", f.path().display()),
                }
            }
        }
        self.lists.sort_by_cached_key(|l| l.name.to_lowercase());
    }
    fn save(&mut self, id: &str) -> Result<(), String> {
        let name = self
            .saving
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_string();
        let q = self.queues.get(id).ok_or("Choose a queue first.")?;
        let list = Playlist {
            name,
            entries: q.files.iter().map(|t| t.entry.clone()).collect(),
        };
        list.save(&list_dir()?)?;
        self.choice = self.lists.len();
        self.lists.push(list);
        self.page(Page::Lists);
        self.status = "Playlist saved on this PC.".into();
        Ok(())
    }
    fn inspect(&mut self, p: PathBuf, t: Option<&UltimateTarget>, intent: Intent) {
        self.path = Some(p.clone());
        self.detail = None;
        self.error.clear();
        self.status.clear();
        let src = match Source::from_path(&p, t) {
            Ok(x) => x,
            Err(e) => {
                self.error = e;
                return;
            }
        };
        let t = t.cloned();
        let lib = self.route == Route::Library;
        self.work = Some(Worker::start(move |_| {
            Track::inspect(src, None, lib, t.as_ref()).map(|x| Outcome::Inspected(x, intent))
        }));
    }
    fn append(&mut self, id: &str, files: Vec<Track>) -> Result<(), String> {
        if id.is_empty() {
            return Err("Connect and verify the playback device first.".into());
        }
        let n = files.len();
        for f in &files {
            self.labels.insert(f.entry.source.clone(), f.meta.clone());
        }
        self.queues
            .entry(id.to_owned())
            .or_default()
            .append(files)?;
        self.page(Page::Queue);
        self.status = format!(
            "Added {n} {}. Playback unchanged.",
            if n == 1 { "file" } else { "files" }
        );
        Ok(())
    }
    fn append_list(&mut self, target: &UltimateTarget) {
        let entries = self.lists[self.choice].entries.clone();
        let t = target.clone();
        self.error.clear();
        self.work = Some(Worker::start(move |stop| {
            let mut tracks = Vec::new();
            for e in entries {
                if stop.load(Ordering::Relaxed) {
                    return Err("Cancelled.".into());
                }
                let name = e.source.path().display().to_string();
                tracks.push(
                    Track::inspect(e.source, Some(e.song), false, Some(&t))
                        .map_err(|err| format!("{name} · {err}"))?,
                );
            }
            Ok(Outcome::Append(tracks))
        }));
    }
    fn play(&mut self, t: &UltimateTarget, id: &str) {
        let Some(r) = self.review.take() else { return };
        if let Some(q) = self.queues.get_mut(id) {
            q.disarm("Manual playback selected.");
        }
        let t = t.clone();
        let id = id.to_owned();
        self.error.clear();
        self.status.clear();
        self.sending = true;
        self.work = Some(Worker::start(move |_| {
            let started = r.track.launch(&t, &id)?;
            Ok(Outcome::Played(r.track, r.index, started))
        }));
    }
    fn poll(
        &mut self,
        ctx: &egui::Context,
        target: Option<&UltimateTarget>,
        id: &str,
        games: &mut games::Library,
    ) {
        let Some(worker) = &mut self.work else { return };
        worker.poll(ctx);
        let Some(result) = worker.result.take() else {
            return;
        };
        self.work = None;
        self.sending = false;
        if let Err(e) = result.and_then(|out| {
            match out {
                Outcome::Picked(Some(p)) => {
                    if !self.local.contains(&p) {
                        self.local.push(p.clone())
                    }
                    self.inspect(p, target, Intent::Inspect);
                }
                Outcome::Picked(None) => {}
                Outcome::Inspected(x, i) => {
                    self.labels.insert(x.entry.source.clone(), x.meta.clone());
                    self.detail = Some(x.clone());
                    match i {
                        Intent::Add => self.append(id, vec![x])?,
                        Intent::Play => {
                            self.review = Some(Review {
                                track: x,
                                index: None,
                            })
                        }
                        Intent::Inspect => (),
                    }
                }
                Outcome::Append(files) => self.append(id, files)?,
                Outcome::Played(track, index, started) => {
                    let t =
                        target.ok_or("Device disconnected. Check the Ultimate before retrying.")?;
                    if machine(t)? != id {
                        return Err("Playback target changed. Check the device.".into());
                    }
                    let q = self.queues.entry(id.to_owned()).or_default();
                    if track.library {
                        games.sid_played(&track.library_path(t), t)
                    }
                    let i = if let Some(i) = index {
                        *q.files
                            .get_mut(i)
                            .ok_or("The queue changed during playback. Check the device.")? = track;
                        i
                    } else {
                        q.files.push(track);
                        q.files.len() - 1
                    };
                    q.selected = i;
                    q.current = Some((i, started));
                    q.timing_note.clear();
                    q.needs_restart = false;
                    // Keep the control surface that initiated a reviewed file change.
                    if !matches!(self.page, Page::Tray | Page::Live) {
                        self.page(Page::Queue);
                    }
                    self.status = format!("Playback started on {}.", t.name);
                }
            }
            Ok(())
        }) {
            self.error = e;
        }
    }
}

impl MonkeyCommanderApp {
    pub(super) fn open_sid(
        &mut self,
        path: Option<PathBuf>,
        site: Option<Site>,
        library: bool,
        intent: Intent,
    ) {
        let targets = self.ultimate_targets(None);
        if let Some(wanted) = site.as_ref()
            && !targets.iter().any(|t| t.site == *wanted)
        {
            self.toast(
                "The selected Ultimate is disconnected. Reconnect it before playing.",
                true,
            );
            return;
        }
        let mut player = std::mem::take(&mut self.sid_player);
        player.return_to_library = library;
        let site = site
            .or_else(|| path.as_deref().and_then(remote::site_for))
            .or_else(|| player.site.clone());
        let t = targets
            .iter()
            .find(|t| Some(&t.site) == site.as_ref())
            .or_else(|| targets.first());
        player.site = t.map(|t| t.site.clone());
        player.selected_id = t.and_then(|t| machine(t).ok());
        player.panes = self
            .sides
            .iter()
            .flat_map(|s| s.panel().all.iter())
            .filter(|e| !e.is_dir && supported(&e.path))
            .map(|e| e.path.clone())
            .collect();
        player.library = self.games.sid_files();
        player.page(if path.is_some() {
            Page::Add
        } else {
            Page::Queue
        });
        player.load_lists();
        player.path = None;
        player.detail = None;
        player.route = if library { Route::Library } else { Route::Pane };
        if let Some(path) = path {
            if !library && !player.panes.contains(&path) {
                player.panes.insert(0, path.clone())
            }
            player.inspect(path, t, intent);
        }
        self.sid_player = player;
        self.modal = Modal::SidPlayer;
    }
    pub(super) fn sid_window(&mut self, ctx: &egui::Context, esc: bool) -> bool {
        let mut player = std::mem::take(&mut self.sid_player);
        let targets = &self.ultimate_sessions;
        let t = targets
            .iter()
            .find(|t| Some(&t.site) == player.site.as_ref());
        let id = t
            .and_then(|t| machine(t).ok())
            .filter(|id| Some(id) == player.selected_id.as_ref())
            .unwrap_or_default();
        player.poll(ctx, t, &id, &mut self.games);
        player.picture = t
            .filter(|_| player.page == Page::Live)
            .and_then(|t| self.sid_picture(t));
        let keep = player.show(ctx, targets, t, &id, esc);
        player.picture = None;
        if let Some(tool) = player.live_tool.take()
            && let Some(t) = t.cloned()
        {
            if let Err(e) = self.sid_live_tool(ctx, &t, tool) {
                player.error = e;
            }
        }
        if !keep {
            player.work = None;
            player.detail = None;
            player.path = None;
            player.panes.clear();
            player.library.clear();
            if player.return_to_library {
                self.games.visible = true
            }
        }
        self.sid_player = player;
        keep
    }
}
