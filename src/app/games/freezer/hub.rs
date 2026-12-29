//! Join saves to local PRGs by their full cartridge fingerprint.
use super::*;
use monkey_commander_infra::ultimate::monkey::game::Program;
use std::sync::atomic::AtomicUsize;

static REV: AtomicUsize = AtomicUsize::new(1);
pub(crate) fn revision() -> usize {
    REV.load(Ordering::Relaxed)
}
pub(crate) fn changed() {
    REV.fetch_add(1, Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(in crate::app::games) enum Mode {
    #[default]
    #[serde(alias = "Automatic", alias = "Ask")]
    Always,
    Never,
}
mod manager;
use manager::*;
#[derive(Clone)]
struct Info {
    id: String,
    eligible: bool,
    status: &'static str,
}
impl Info {
    fn colour(&self) -> Color32 {
        match self.status {
            "Hardware verified" => Color32::from_rgb(79, 195, 128),
            "VICE verified" => Color32::from_rgb(85, 166, 245),
            "Unsupported" => RED,
            "Experimental" => ORANGE,
            _ => Color32::GRAY,
        }
    }
}
#[derive(Default)]
pub(super) struct Catalogue {
    files: HashMap<PathBuf, Info>,
    ids: HashSet<String>,
    recent: Vec<Entry>,
    legacy: Vec<Checkpoint>,
    by_version: HashMap<usize, Vec<Entry>>,
    current: HashSet<usize>,
    saved_titles: usize,
    titles: HashMap<usize, usize>,
    owners: HashMap<Entry, usize>,
    origins: HashMap<Entry, usize>,
    by_title: HashMap<usize, Vec<Entry>>,
    version_ids: HashMap<usize, String>,
}
fn regular(s: &SavedGame) -> bool {
    s.path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(&format!("Slot{}_", s.slot)))
}
fn priority_paths(paths: &[PathBuf], cards: &[Card]) -> Vec<PathBuf> {
    let names: HashSet<_> = cards
        .iter()
        .filter_map(|c| {
            Path::new(&c.save.game.name)
                .file_name()
                .map(|n| n.to_ascii_lowercase())
        })
        .collect();
    paths
        .iter()
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| names.contains(&n.to_ascii_lowercase()))
        })
        .cloned()
        .collect()
}

fn index(paths: Vec<PathBuf>, roots: &[PathBuf], cards: &[Card]) -> Catalogue {
    let mut cat = Catalogue::default();
    // Exact PRG hashes from the Q.1 pilot and Q.2 validation. Mixed outcomes remain experimental.
    let vice: HashMap<_, _> = include_str!("vice.tsv")
        .lines()
        .filter_map(|s| {
            let mut p = s.split('\t');
            Some((p.next()?, p.next()?))
        })
        .collect();
    for path in paths {
        let Ok(data) = read(&path, 65538) else {
            continue;
        };
        use sha2::{Digest, Sha256};
        let id = format!("{:x}", Sha256::digest(&data));
        let eligible = Program::parse(&data).is_ok();
        let mut status = match vice.get(id.as_str()) {
            Some(&"Verified") => "VICE verified",
            Some(_) => "Experimental",
            None => "Untested",
        };
        if !eligible {
            status = "Unsupported";
        }
        cat.ids.insert(id.clone());
        cat.files.insert(
            path,
            Info {
                id,
                eligible,
                status,
            },
        );
    }
    let mut ratings = HashMap::new();
    for root in roots {
        if let Some(base) = root.parent() {
            for e in std::fs::read_dir(base.join("Profiles"))
                .into_iter()
                .flatten()
                .flatten()
            {
                if e.path().extension().is_some_and(|v| v == "jsonl")
                    && let Some(id) = e.path().file_stem().and_then(|v| v.to_str())
                    && let Some(event) = events(&root.join(id))
                        .into_iter()
                        .rev()
                        .find(|e| e.kind == "Hardware")
                {
                    ratings.entry(id.to_string()).or_insert(event.text);
                }
            }
        }
    }
    cat.catalogue_snapshots(cards);
    for info in cat.files.values_mut().filter(|i| i.eligible) {
        info.status = match ratings.get(&info.id).map(String::as_str) {
            Some("Works") => "Hardware verified",
            Some("Failed") => "Experimental",
            _ => info.status,
        };
    }
    cat
}
impl Catalogue {
    fn catalogue_snapshots(&mut self, cards: &[Card]) {
        let cat = self;
        let mut seen = HashSet::new();
        let mut recent = HashSet::new();
        for (i, c) in cards.iter().enumerate() {
            let s = &c.save;

            let quick = s
                .path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("Quick9_"));
            if quick && seen.insert((&s.game.id, 0)) {
                cat.current.insert(i);
            }
            if regular(s) && seen.insert((&s.game.id, s.slot)) {
                cat.current.insert(i);
            }
            if s.eligible.is_ok() && cat.current.contains(&i) && recent.insert(&s.game.id) {
                cat.recent.push(Entry::Monkey(i));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Hub {
    pub(super) previous: Option<u16>,
    cursor: Option<PathBuf>,
    pub(super) selected: Option<usize>,
    dirty: bool,
    rev: usize,
    cat: Catalogue,
    exact: Option<String>,
    orphan: bool,
    version: Option<usize>,
    source: Option<Source>,
    active_game: Option<String>,
    tab: Tab,
    focus_save: Option<PathBuf>,
    preview: Option<(String, egui::TextureHandle)>,
    rename: Option<(SavedGame,String)>,
    delete: Option<SavedGame>,
    pub(super) clear_history: Option<Vec<SavedGame>>,
    preview_width: Option<f32>,
    preview_file: Option<PathBuf>,
    preview_pixels: Option<image::RgbImage>,
}
impl Hub {
    pub(super) fn input(&mut self, ui: &Ui) -> u16 {
        if !cfg!(windows)
            || !ui.input(|i| i.focused)
            || ui.ctx().memory(|m| m.focused().is_some())
            || egui::Popup::is_any_open(ui.ctx())
            || self.delete.is_some()
        {
            self.previous = None;
            return 0;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(90));
        let now = pad_buttons();
        now & !self.previous.replace(now).unwrap_or(now)
    }
    pub(super) fn navigate(&mut self, down: u16, len: usize) -> Option<usize> {
        if len == 0 {
            self.selected = None;
            return None;
        }
        let index = self.selected.unwrap_or(0).min(len - 1);
        if down & 15 != 0 {
            self.selected = Some(if down & 5 != 0 {
                (index + len - 1) % len
            } else {
                (index + 1) % len
            });
        }
        self.selected.filter(|i| *i < len)
    }
}
pub(super) enum Intent {
    Preview(SavedGame),
    Export(SavedGame),
    Rollback(SavedGame),
    Delete(SavedGame),
}
impl Browser {
    fn roots(&self) -> Vec<PathBuf> {
        if self.isolated { return vec![self.root.clone()]; }
        let mut roots = vec![
            self.root.clone(),
            config::home().join("Monkey Freeze").join("Games"),
        ];
        roots.dedup();
        roots
    }

    // Warm only the save folders. Leave the full PRG collection untouched until open.
    pub(in crate::app::games) fn prepare(&mut self, root: PathBuf) {
        if self.root == root {
            return;
        }
        self.root = root;
        self.cards.clear();
        self.hub.cat = Catalogue::default();
        self.invalidate();
        let roots = self.roots();
        self.hub.rev = revision();
        self.warm = Some(std::thread::spawn(move || scan(roots)));
    }

    pub(in crate::app::games) fn checking_saves(&self) -> bool {
        self.pending.is_some() && self.cards.is_empty() && self.hub.cat.legacy.is_empty()
    }

    pub(in crate::app::games) fn indexing(&self, path: &Path) -> bool {
        self.pending.is_some()
            && ext(path) == "PRG"
            && !is_remote(path)
            && !self.hub.cat.files.contains_key(path)
    }
    pub(in crate::app::games) fn library_changed(&mut self) {
        self.hub.cat.recent.clear();
        self.hub.cat.by_version.clear();
        self.hub.cat.titles.clear();
        self.hub.cat.owners.clear();
        self.hub.cat.origins.clear();
        self.hub.cat.by_title.clear();
        self.hub.cat.saved_titles = 0;
        self.hub.version = None;
        self.hub.source = None;
        self.hub.cat.version_ids.clear();
        self.invalidate();
    }
    pub(in crate::app::games) fn invalidate(&mut self) {
        self.hub.dirty = true;
    }
    pub(in crate::app::games) fn poll(
        &mut self,
        ctx: &egui::Context,
        games: &[Game],
        library: Option<&Path>,
        titles: &[super::super::versions::Title],
    ) {
        let rev = revision();
        if self.hub.rev != rev {
            self.warm = None;
            self.invalidate();
        }
        if let Some(rx) = &self.previews
            && let Ok((cards, cat)) = rx.try_recv()
            && !self.hub.dirty
        {
            self.cards = cards;
            self.hub.cat = cat;
        }
        if self.pending.as_ref().is_some_and(|p| p.is_finished()) {
            self.previews = None;
            match self.pending.take().unwrap().join() {
                Ok(_) if self.hub.dirty => {}
                Ok((cards, bad, cat)) => {
                    self.cards = cards;
                    self.hub.cat = cat;
                    if bad > 0 {
                        self.error = format!("{bad} invalid or unreadable saves skipped");
                    }
                }
                Err(_) => self.error = "Index failed".into(),
            }
        }
        if self.pending.is_none() && self.hub.dirty {
            self.hub.rev = rev;
            self.hub.dirty = false;
            let paths: Vec<_> = games
                .iter()
                .filter(|g| g.release.is_none())
                .flat_map(|g| &g.files)
                .filter(|p| !is_remote(p) && ext(p) == "PRG")
                .cloned()
                .collect();
            let roots = self.roots();
            let warm = self.warm.take();
            let (tx, rx) = std::sync::mpsc::channel();
            self.previews = Some(rx);
            let games = games.to_vec();
            let library = library.map(Path::to_owned);
            let groups = titles.iter().map(|t| t.members.clone()).collect::<Vec<_>>();
            self.pending = Some(std::thread::spawn(move || {
                // Filename matches only prioritize work. index still computes full hashes.
                if let Some(handle) = warm
                    && let Ok((cached, _)) = handle.join()
                {
                    let mut early = index(priority_paths(&paths, &cached), &roots, &cached);
                    early.link(&games, library.as_deref(), &groups, &cached);
                    let _ = tx.send((cached, early));
                }
                // Recheck even warmed folders, including changes made outside the app.
                let (cards, bad) = scan(roots.clone());
                let mut cat = index(paths, &roots, &cards);
                cat.link(&games, library.as_deref(), &groups, &cards);
                (cards, bad, cat)
            }));
        }
        if self.pending.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }
    pub(in crate::app::games) fn all(&mut self) {
        self.filter.clear();
        self.hub.exact = None;
        self.hub.clear_history = None;
        self.hub.source = None;
        self.hub.orphan = false;
        self.hub.tab = Tab::Saves;
        self.hub.version = None;
        self.hub.focus_save = None;
        self.error.clear();
        self.open();
    }
    pub(in crate::app::games) fn for_game(&mut self, id: String) {
        self.all();
        self.hub.exact = Some(id);
    }
    pub(in crate::app::games) fn badge(&self, ui: &Ui, r: Rect, path: &Path, version: usize) {
        let n = self.hub.cat.saves(version).len();
        let info = self.hub.cat.files.get(path);
        if info.is_none() && n == 0 {
            return;
        }
        let pos = r.left_top() + vec2(5., 5.);
        let p = ui.painter();
        p.rect_filled(
            Rect::from_min_size(pos, vec2(if n == 0 { 16. } else { 65. }, 18.)),
            6.,
            Color32::from_black_alpha(215),
        );
        p.circle_filled(pos + vec2(8., 9.), 4., info.map_or(TEAL, Info::colour));
        if n != 0 {
            p.text(
                pos + vec2(16., 9.),
                Align2::LEFT_CENTER,
                format!("{n} save{}", if n == 1 { "" } else { "s" }),
                semibold(11.),
                Color32::WHITE,
            );
        }
    }
    pub(in crate::app::games) fn version_for_save(&self, id: &str) -> Option<usize> {
        self.hub
            .cat
            .version_ids
            .iter()
            .filter_map(|(&i, v)| (v == id).then_some(i))
            .min()
    }
    pub(in crate::app::games) fn rating(
        &self,
        path: Option<&Path>,
        id: Option<&str>,
    ) -> Option<&'static str> {
        let files = &self.hub.cat.files;
        path.and_then(|p| files.get(p))
            .or_else(|| files.values().find(|v| Some(v.id.as_str()) == id))
            .map(|v| v.status)
    }
    pub(in crate::app::games) fn launch_checkbox(
        &self,
        ui: &mut Ui,
        path: &Path,
        mode: Option<Mode>,
        overrides: &mut HashMap<String, Mode>,
    ) -> egui::Response {
        let info = self
            .hub
            .cat
            .files
            .get(path)
            .filter(|i| i.eligible && mode.is_some());
        let mut checked = info.is_some() && mode == Some(Mode::Always);
        let reason = if is_remote(path) || ext(path) != "PRG" {
            "Select a local single-load PRG in Version to use Monkey Freeze."
        } else if self.indexing(path) {
            "Checking the selected PRG…"
        } else if self.hub.cat.files.contains_key(path) {
            "This PRG cannot be launched with Monkey Freeze. Select a compatible $0801 PRG, usually the crunched version."
        } else {
            "Select a readable local PRG in Version. Check the file location and refresh the library."
        };
        let text = RichText::new("Launch with Monkey Freeze");
        let text = if ui.available_width() < 220. {
            text.small()
        } else {
            text
        };
        let response = ui
            .add_enabled(info.is_some(), egui::Checkbox::new(&mut checked, text))
            .on_disabled_hover_text(reason)
            .on_hover_text("Play with the temporary freezer cartridge. Launching resets the C64.");
        if response.changed()
            && let Some(info) = info
        {
            overrides.insert(
                info.id.clone(),
                if checked { Mode::Always } else { Mode::Never },
            );
        }
        response
    }

    pub(in crate::app::games) fn mode(
        &self,
        path: &Path,
        overrides: &HashMap<String, Mode>,
    ) -> Option<Mode> {
        let info = self.hub.cat.files.get(path)?;
        info.eligible
            .then(|| overrides.get(&info.id).copied().unwrap_or_default())
    }
    fn perform_preview(&mut self, ui: &Ui, i: usize) {
        // A shelf preview has no manager underneath it. Ignore any previous history tab.
        if !self.visible {
            self.hub.tab = Tab::Saves;
        }
        self.perform(ui, Intent::Preview(self.cards[i].save.clone()));
    }
    fn outcome(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {
                self.error.clear();
                changed();
                self.invalidate();
            }
            Err(e) => self.error = e,
        }
    }
    pub(super) fn perform(&mut self, ui: &Ui, op: Intent) {
        match op {
            Intent::Delete(s) => self.hub.delete = Some(s),
            Intent::Export(s) => {
                if let Some(path) = pick::monkey_file(true) {
                    self.outcome(verified(&s).and_then(|b| write_new(&path, &b)));
                }
            }
            Intent::Rollback(s) => self.outcome(install(
                &self.root,
                &s.path,
                Some(s.digest),
                self.previous_saves,
            )),
            Intent::Preview(s) => match SavedGame::inspect(&s.path) {
                Ok((saved, p)) if saved.digest == s.digest => {
                    let pixels = if let Some(f) = p.picture {
                        image::RgbImage::from_raw(f.width, f.height, f.pixels)
                    } else {
                        image::RgbImage::from_raw(160, 120, p.thumbnail)
                    };
                    let Some(pixels) = pixels else {
                        self.error = "This save has no screenshot".into();
                        return;
                    };
                    let image = egui::ColorImage::from_rgb(
                        [pixels.width() as usize, pixels.height() as usize],
                        pixels.as_raw(),
                    );
                    self.hub.preview_pixels = Some(pixels);
                    self.hub.preview_file = Some(s.path.clone());
                    self.hub.preview = Some((
                        format!("{} · {}", s.game.name, stamp(&p.saved)),
                        ui.ctx()
                            .load_texture("full save", image, egui::TextureOptions::NEAREST),
                    ));
                }
                _ => self.error = "Save changed or unavailable. Refresh saves.".into(),
            },
        }
    }
}
fn stamp(s: &str) -> String {
    s.get(..16).unwrap_or(s).replace('T', " ")
}
fn thumb(ui: &mut Ui, c: &mut Card, w: f32) -> bool {
    thumbnail_response(ui,c,w).clicked()
}
fn thumbnail_response(ui: &mut Ui, c: &mut Card, w: f32) -> Response {
    let t = c.texture.get_or_insert_with(|| {
        ui.ctx()
            .load_texture("slot", c.image.clone(), egui::TextureOptions::LINEAR)
    });
    ui.add(egui::Image::new((t.id(), vec2(w, w * 0.75))).sense(Sense::click()))
        .on_hover_text(format!(
            "{} · {}\n{}",
            if regular(&c.save) {
                format!("Slot {}", c.save.slot)
            } else {
                "Snapshot".into()
            },
            c.name,
            c.saved
        ))
}
fn verified(s: &SavedGame) -> Result<Vec<u8>, String> {
    let (_, _, bytes) = SavedGame::portable(&s.path)?;
    if bytes[bytes.len() - 32..] != s.digest {
        return Err("File changed. Refresh first.".into());
    }
    Ok(bytes)
}
fn install(
    root: &Path,
    path: &Path,
    expected: Option<[u8; 32]>,
    previous: u8,
) -> Result<(), String> {
    let (id, slot, bytes) = SavedGame::portable(path)?;
    if expected.is_some_and(|d| bytes[bytes.len() - 32..] != d) {
        return Err("File changed. Refresh first.".into());
    }
    let dir = root.join(id.id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
    let quick = expected.is_some() && history::kind(path, slot) == Some(history::Kind::Quick);
    let prefix = if quick { "Quick" } else { "Slot" };
    let next = dir.join(format!("{prefix}{slot}_{stamp}.mfreeze"));
    let _guard = history::TRANSFERS
        .read()
        .map_err(|_| "Save history unavailable")?;
    write_new(&next, &bytes)?;
    history::trim(&next, previous);
    Ok(())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::File::create_new(path).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_respect_exact_version_and_user_verification() {
        let tmp = std::env::temp_dir().join(format!("mf-index-{:016x}", getrandom::u64().unwrap()));
        let root = tmp.join("Games");
        let a = tmp.join("a/test.prg");
        let b = tmp.join("b/test.prg");
        let data = [1, 8, 11, 8, 30, 0, 0x9e, 50, 48, 54, 49, 0, 0, 0, 0x60];
        for (path, last) in [(&a, 0x60), (&b, 0xea)] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut bytes = data;
            bytes[14] = last;
            write_new(path, &bytes).unwrap();
        }
        let game = root.join(Program::parse(&data).unwrap().fingerprint());
        record(&game, 0, "Hardware", "Works").unwrap();
        let scan = || index(vec![a.clone(), b.clone()], std::slice::from_ref(&root), &[]);
        let cat = scan();
        assert_eq!(cat.files[&a].status, "Hardware verified");
        assert_eq!(cat.files[&b].status, "Untested");
        record(&game, 0, "Hardware", "Failed").unwrap();
        assert_eq!(scan().files[&a].status, "Experimental");
        std::fs::write(&b, [0; 12]).unwrap();
        assert!(!scan().files[&b].eligible);
        std::fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn play_uses_the_checked_library_version() {
        let target = UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: url::Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
            name: "Test".into(),
            http_port: 80,
            client: Arc::new(
                monkey_commander_infra::ultimate::UltimateClient::new("127.0.0.1", 80, "").unwrap(),
            ),
        };
        let path = PathBuf::from("Games/Crunched/Selected.prg");
        let id = "a".repeat(64);
        for inspector in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let mut lib = Library::default();
            lib.db.inspector = inspector;
            lib.db.games = group(vec![path.clone()]);
            lib.rebuild();
            lib.freezer.hub.cat.files.insert(
                path.clone(),
                Info {
                    id: id.clone(),
                    eligible: true,
                    status: "Untested",
                },
            );
            let mut cmd = None;
            let mut frame = |lib: &mut Library, events| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(960., 440.))),
                        events,
                        ..Default::default()
                    },
                    |ui| lib.game_header(ui, Some(&target), &mut false, &mut cmd),
                );
                out.textures_delta.clear();
                out.shapes
                    .into_iter()
                    .filter_map(|s| {
                        let egui::Shape::Text(t) = s.shape else {
                            return None;
                        };
                        Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                    })
                    .collect::<HashMap<_, _>>()
            };
            let mut click = |lib: &mut Library, label: &str| {
                let pos = frame(lib, vec![])[label];
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                frame(lib, vec![egui::Event::PointerMoved(pos), button(true)]);
                frame(lib, vec![button(false)]);
            };
            lib.freezer.hub.cat.files.get_mut(&path).unwrap().eligible = false;
            click(&mut lib, "Launch with Monkey Freeze");
            assert!(lib.db.freeze_overrides.is_empty());
            lib.freezer.hub.cat.files.get_mut(&path).unwrap().eligible = true;
            click(&mut lib, "Launch with Monkey Freeze");
            assert_eq!(lib.db.freeze_overrides[&id], Mode::Never);
            click(&mut lib, "Launch with Monkey Freeze");
            assert_eq!(lib.db.freeze_overrides[&id], Mode::Always);
            click(&mut lib, "Play");
            assert!(
                matches!(cmd,Some(Command::Tool(_,FreezeTool::Game(Some(selected)))) if selected==path)
            );
            assert!(lib.job.is_none());
        }
    }

    #[test]
    fn controller_wraps_visible_saves() {
        let mut hub = Hub::default();
        assert_eq!(hub.navigate(1, 0), None);
        assert_eq!(hub.navigate(1, 4), Some(3));
        assert_eq!(hub.navigate(2, 4), Some(0));
    }
}
