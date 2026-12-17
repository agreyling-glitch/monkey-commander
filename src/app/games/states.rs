//! Version-specific PAL checkpoints, including standalone and split Action Replay saves.
use super::*;
use monkey_commander_infra::ultimate::{CheckpointMemory, NativeGame, action_replay, reu};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
mod expansion;
mod manual;
mod view;

pub(super) fn title(g: &Game) -> Option<&'static str> {
    let file = g.files.first()?;
    let stem = file.file_stem()?.to_string_lossy().to_lowercase();
    let title = g.title.to_lowercase();
    if stem.contains("ntsc") || title.contains("ntsc") {
        return None;
    }
    let matches = |base: &str| {
        [stem.trim(), title.trim()].iter().any(|name| {
            name.strip_prefix(base).is_some_and(|rest| {
                rest.is_empty()
                    || rest.starts_with(" (")
                    || rest.starts_with(" [")
                    || rest.starts_with(" - oneload")
            })
        })
    };
    match ext(file).as_str() {
        "CRT" if matches("wizball") => Some("Wizball"),
        "PRG" | "CRT" if matches("frogger") => Some("Frogger"),
        _ => None,
    }
}

fn replay_only(root: &Path) -> bool {
    root.parent()
        .and_then(Path::file_name)
        .is_some_and(|n| n == "Action Replay")
}
fn native_game(root: &Path) -> Option<NativeGame> {
    match root.parent()?.file_name()?.to_str()? {
        "Frogger" => Some(NativeGame::Frogger),
        "Wizball" => Some(NativeGame::Wizball),
        _ => None,
    }
}

fn is_frogger(root: &Path) -> bool {
    native_game(root) == Some(NativeGame::Frogger)
}

fn checkpoint(root: &Path, file: &Path) -> Result<Vec<u8>, String> {
    use monkey_commander_infra::ultimate::{frogger_checkpoint, wizball_checkpoint};
    if is_frogger(root) {
        frogger_checkpoint(file)
    } else {
        wizball_checkpoint(file)
    }
}

pub(super) fn folder(library: &Path, g: &Game) -> Option<PathBuf> {
    let title = title(g).or_else(|| manual::eligible(g).then_some("Action Replay"))?;
    let source = if let Some((release, file)) = &g.release {
        format!("Assembly64/{}/{}/{}", release.category, release.id, file.id)
    } else if g.files.len() > 1 {
        serde_json::to_string(&g.files).ok()?
    } else {
        g.files[0].to_string_lossy().into_owned()
    };
    Some(
        library
            .parent()?
            .join("Game saves")
            .join(title)
            .join(format!("{:x}", Sha256::digest(source.as_bytes()))),
    )
}
fn device(t: &UltimateTarget) -> String {
    format!("{}:{}", t.site.host.to_ascii_lowercase(), t.http_port)
}
#[derive(Serialize, Deserialize, Clone)]
struct Info {
    name: String,
    quick: bool,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory: Option<CheckpointMemory>,
    #[serde(default)]
    replay: bool,
    #[serde(default)]
    disk: bool,
}
impl Info {
    fn filename(&self) -> &'static str {
        if let Some(m) = self.memory {
            expansion::filename(m)
        } else if self.disk {
            "state.d64"
        } else if self.replay {
            "state.prg"
        } else {
            "state.crt"
        }
    }
}
#[derive(Clone)]
struct Slot {
    dir: PathBuf,
    info: Info,
    time: i64,
}
impl Slot {
    fn bytes(&self) -> Result<Vec<u8>, String> {
        let data = if let Some(m) = self.info.memory {
            let (actual, bytes) = expansion::checked(
                self.dir.parent().ok_or("Invalid slot")?,
                &self.dir.join(self.info.filename()),
            )?;
            if self.info.replay || self.info.disk || actual != m {
                return Err("Invalid expansion checkpoint metadata.".into());
            }
            bytes
        } else if self.info.disk {
            let bytes = read(&self.dir.join("state.d64"), action_replay::DISK_SIZE)?;
            action_replay::validate_disk(&bytes)?;
            bytes
        } else if self.info.replay {
            let bytes = read(&self.dir.join("state.prg"), 65536)?;
            action_replay::validate_save(&bytes)?;
            bytes
        } else {
            checkpoint(
                self.dir.parent().ok_or("Invalid slot")?,
                &self.dir.join("state.crt"),
            )?
        };
        if format!("{:x}", Sha256::digest(&data)) != self.info.digest {
            return Err("The save file changed since capture.".into());
        }
        Ok(data)
    }
    fn rename(&self, name: &str) -> Result<(), String> {
        let mut info = self.info.clone();
        info.name = name.trim().to_string();
        if info.name.is_empty() {
            return Err("Enter a save name".into());
        }
        write_info(&self.dir, &info)
    }
    fn delete(&self) -> Result<(), String> {
        for name in [self.info.filename(), "preview.png", "state.json"] {
            match fs::remove_file(self.dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
                _ => {}
            }
        }
        fs::remove_dir(&self.dir).map_err(|e| e.to_string())
    }
    fn export(&self, dest: &Path) -> Result<(), String> {
        let expected = ext(Path::new(self.info.filename()));
        if ext(dest) != expected {
            return Err(format!("Choose a {expected} filename"));
        }
        monkey_commander_infra::write_settings_file(dest, &self.bytes()?).map_err(|e| e.to_string())
    }
}
fn write_info(dir: &Path, info: &Info) -> Result<(), String> {
    let bytes = serde_json::to_vec(info).map_err(|e| e.to_string())?;
    monkey_commander_infra::write_settings_file(&dir.join("state.json"), &bytes)
        .map_err(|e| e.to_string())
}
fn list(dir: &Path) -> Result<Vec<Slot>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    let mut slots = vec![];
    for entry in entries.flatten() {
        let Ok(stamp) = entry.file_name().to_string_lossy().parse::<i64>() else {
            continue;
        };
        if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            continue;
        }
        let dir = entry.path();
        if let Ok(data) = read(&dir.join("state.json"), 8192)
            && let Ok(info) = serde_json::from_slice::<Info>(&data)
            && dir.join(info.filename()).is_file()
        {
            slots.push(Slot {
                dir,
                info,
                time: stamp,
            });
        }
    }
    slots.sort_by_key(|s| std::cmp::Reverse(s.time));
    Ok(slots)
}
type Frame = image::RgbImage;
fn create(
    root: &Path,
    name: &str,
    quick: bool,
    frame: Option<Frame>,
    capture: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<String, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let stamp = chrono::Utc::now().timestamp_micros();
    let dir = root.join(stamp.to_string());
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("state.crt");
    if let Err(e) = capture(&path) {
        let _ = fs::remove_dir(&dir);
        return Err(e);
    }
    let bytes = checkpoint(root, &path)?;
    finish_slot(&dir, name, quick, frame, &bytes, false, None)
}
fn finish_slot(
    dir: &Path,
    name: &str,
    quick: bool,
    frame: Option<Frame>,
    bytes: &[u8],
    replay: bool,
    memory: Option<CheckpointMemory>,
) -> Result<String, String> {
    let preview = frame.is_some_and(|img| {
        image::imageops::thumbnail(&img, 160, 120)
            .save(dir.join("preview.png"))
            .is_ok()
    });
    let info = Info {
        name: name.to_string(),
        quick,
        memory,
        digest: format!("{:x}", Sha256::digest(bytes)),
        replay,
        disk: replay && bytes.len() == action_replay::DISK_SIZE,
    };
    write_info(dir, &info).map_err(|e| format!("{e} · File saved in {}", dir.display()))?;
    Ok(format!(
        "Saved {name}{}",
        if preview { "" } else { " · No live preview" }
    ))
}
fn store_replay(
    root: &Path,
    name: &str,
    quick: bool,
    frame: Option<Frame>,
    bytes: &[u8],
) -> Result<String, String> {
    let file = if bytes.len() == action_replay::DISK_SIZE {
        action_replay::validate_disk(bytes)?;
        "state.d64"
    } else {
        action_replay::validate_save(bytes)?;
        "state.prg"
    };
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let dir = root.join(chrono::Utc::now().timestamp_micros().to_string());
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    monkey_commander_infra::write_settings_file(&dir.join(file), bytes)
        .map_err(|e| e.to_string())?;
    finish_slot(&dir, name, quick, frame, bytes, true, None)
}
fn import_disk(root: &Path, path: &Path) -> Result<String, String> {
    let bytes = read(path, action_replay::DISK_SIZE)?;
    action_replay::validate_disk(&bytes)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    store_replay(root, &name, false, None, &bytes)
}
fn import(dir: &Path, path: &Path) -> Result<String, String> {
    if matches!(ext(path).as_str(), "MCREU" | "MCGEO") {
        return expansion::import(dir, path);
    }
    let bytes = checkpoint(dir, path)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    create(dir, &name, false, None, |dest| {
        monkey_commander_infra::write_settings_file(dest, &bytes).map_err(|e| e.to_string())
    })
}
fn resume(slot: &Slot, t: &UltimateTarget) -> Result<String, String> {
    if slot.info.memory.is_some() {
        return Err("Use native expansion restore.".into());
    }
    let bytes = slot.bytes()?;
    if slot.info.disk {
        t.client.restore_action_replay_disk(&bytes)?;
        return Ok(format!("Restored both parts of {}", slot.info.name));
    }
    if t.client.video_standard()?.current != "PAL" {
        return Err("These save states require PAL mode.".into());
    }
    t.client.perform(
        if slot.info.replay {
            MediaAction::RunPrg
        } else {
            MediaAction::RunCrt
        },
        &MediaSource::Memory {
            path: if slot.info.replay {
                "Game-save.prg"
            } else {
                "Game-freeze.crt"
            }
            .into(),
            bytes: bytes.into(),
        },
    )?;
    Ok(format!("Resumed {}", slot.info.name))
}

enum Prompt {
    Rename(Slot, String),
    Delete(Slot),
    Load(Slot, UltimateTarget),
}
struct Capture {
    root: PathBuf,
    target: UltimateTarget,
    name: String,
    quick: bool,
}
#[derive(Default)]
pub(super) struct States {
    manual: manual::Detector,
    game_label: String,
    selected: Option<PathBuf>,
    slots: Vec<Slot>,
    thumbs: HashMap<PathBuf, Option<egui::TextureHandle>>,
    name: String,
    pub(super) message: String,
    prompt: Option<Prompt>,
    show: bool,
    request: Option<Capture>,
    pub(super) active: Option<(PathBuf, String)>,
    pub(super) prg: bool,
    pub(super) cart: Option<PathBuf>,
    pub(super) cart_changed: bool,
    cart_check: Option<JoinHandle<(PathBuf, Result<(), String>)>>,
    cart_result: Option<Result<(), String>>,
    cart_checked: Option<Instant>,
    program_check: Option<JoinHandle<(PathBuf, Result<(), String>)>>,
    program_result: Option<Result<(), String>>,
    selection_error: Option<String>,
    pub(super) launch: Option<(UltimateTarget, PathBuf, PathBuf)>,
    pub(super) launching: bool,
    replay: bool,
    progress: Option<std::sync::mpsc::Receiver<action_replay::Stage>>,
    cancel: Option<Arc<AtomicBool>>,
    waiting: bool,
    restoring: bool,
    expansion: expansion::Progress,
    worker: Option<JoinHandle<Result<String, String>>>,
    binding: Option<(PathBuf, String)>,
    feedback: Option<(String, String)>,
    pane_notifications: bool,
    pub(super) pane_notice: Option<(String, bool)>,
    armed: Option<(Instant, PathBuf, String)>,
}
impl Drop for States {
    fn drop(&mut self) {
        if let Some(c) = &self.cancel {
            c.store(true, Ordering::Relaxed);
        }
        if let Some(job) = self.worker.take() {
            let _ = job.join();
        }
    }
}
impl States {
    fn check_cart(&mut self, ctx: &egui::Context, path: PathBuf) {
        let ctx = ctx.clone();
        self.cart_check = Some(std::thread::spawn(move || {
            let result = read(&path, 32896)
                .map_err(|_| "Cartridge missing or unreadable. Choose a valid v5 CRT.".to_owned())
                .and_then(|bytes| action_replay::validate_cartridge(&bytes));
            ctx.request_repaint();
            (path, result)
        }));
    }

    pub(super) fn refresh_cart(&mut self, ctx: &egui::Context, saved: Option<&Path>) {
        if self.cart.as_deref() != saved {
            self.cart = saved.map(Path::to_owned);
            self.cart_result = None;
            self.cart_checked = None;
        }
        if self
            .cart_check
            .as_ref()
            .is_some_and(|job| job.is_finished())
        {
            if let Ok((path, result)) = self.cart_check.take().unwrap().join() {
                if self.cart.as_ref() == Some(&path) {
                    self.cart_result = Some(result);
                    self.cart_checked = Some(Instant::now());
                } else if let Err(e) = result {
                    self.selection_error = Some(e);
                } else {
                    self.cart = Some(path);
                    self.cart_result = Some(Ok(()));
                    self.cart_checked = Some(Instant::now());
                    self.cart_changed = true;
                }
            }
        }
        if self.cart_check.is_none()
            && let Some(path) = self.cart.clone()
        {
            let interval = Duration::from_secs(5);
            if self.cart_checked.is_none_or(|at| at.elapsed() >= interval) {
                self.check_cart(ctx, path);
            }
            ctx.request_repaint_after(interval);
        }
        if self.cart_check.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn cartridge_controls(&mut self, ui: &mut Ui) {
        if let Some(cart) = &self.cart {
            ui.add(
                egui::Label::new(cart.file_name().unwrap_or_default().to_string_lossy()).truncate(),
            )
            .on_hover_text(cart.display().to_string());
            match &self.cart_result {
                Some(Ok(())) => {
                    ui.colored_label(TEAL, "Action Replay v5 verified");
                }
                Some(Err(e)) => {
                    ui.colored_label(RED, e);
                }
                None => {
                    ui.small("Checking cartridge…");
                }
            }
        } else {
            ui.weak("No cartridge selected");
        }
        if let Some(e) = &self.selection_error {
            ui.colored_label(RED, e);
        }
        ui.add_enabled_ui(!self.busy() && self.cart_check.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(if self.cart.is_some() {
                        egui::Button::new("Change cartridge…")
                    } else {
                        egui::Button::new(
                            RichText::new("Choose cartridge…")
                                .strong()
                                .color(theme::on_accent(BLUE())),
                        )
                        .fill(BLUE())
                    })
                    .clicked()
                    && let Some(path) = pick::action_replay_cart()
                {
                    self.selection_error = None;
                    self.check_cart(ui.ctx(), path);
                }
                if self.cart.is_some()
                    && self.cart_check.is_none()
                    && ui
                        .button("Remove")
                        .on_hover_text("Forget the cartridge path. Keep the CRT and all saves.")
                        .clicked()
                {
                    self.cart = None;
                    self.cart_result = None;
                    self.selection_error = None;
                    self.cart_changed = true;
                }
            });
        });
    }

    // Check only the selected local program. Remote files are validated on launch
    // so moving around the shelf never downloads games.
    pub(super) fn check_selection(&mut self, ctx: &egui::Context, game: &Game) {
        if let Some(job) = self.program_check.as_ref() {
            if !job.is_finished() {
                ctx.request_repaint_after(Duration::from_millis(80));
                return;
            }
            if let Ok((root, result)) = self.program_check.take().unwrap().join()
                && self.selected.as_ref() == Some(&root)
            {
                self.program_result = Some(result);
            }
        }
        if !self.prg || self.program_result.is_some() || !matches!(self.cart_result, Some(Ok(()))) {
            return;
        }
        let Some(root) = self.selected.clone() else {
            return;
        };
        let path = game.files[0].clone();
        if game.release.is_some() || url::split(&path).is_some() {
            self.program_result = Some(Ok(()));
            return;
        }
        self.program_check = Some(std::thread::spawn(move || {
            let result = read(&path, 65536).and_then(|bytes| action_replay::check_program(&bytes));
            (root, result)
        }));
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    pub(super) fn can_launch(&self) -> bool {
        self.prg
            && matches!(self.program_result, Some(Ok(())))
            && self.selected.is_some()
            && self.cart.is_some()
            && matches!(self.cart_result, Some(Ok(())))
    }

    pub(super) fn play_replay(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>) {
        if ui.add_enabled(!self.busy() && target.is_some(),
            egui::Button::new("Play with Action Replay").min_size(vec2(186., 38.)))
            .on_hover_text("Experimental · PAL single-load BASIC PRG. Empty Drive A (1541, device 8) first. Replaces the running program.")
            .on_disabled_hover_text("Connect the matching Ultimate and wait for current operations to finish.")
            .clicked()
            && let (Some(t), Some(cart), Some(root)) = (target, self.cart.clone(), self.selected.clone())
        {
            self.launch = Some((t.clone(), cart, root));
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.worker.is_some() || self.request.is_some() || self.launching || self.launch.is_some()
    }
    fn reload(&mut self) {
        self.thumbs.clear();
        self.slots.clear();
        if let Some(dir) = &self.selected {
            match list(dir) {
                Ok(slots) => self.slots = slots,
                Err(e) => self.message = e,
            }
        }
    }
    pub(super) fn select(&mut self, root: Option<PathBuf>) {
        if self.selected != root {
            self.selected = root;
            self.program_result = None;
            self.name.clear();
            if !self.busy() {
                self.message.clear();
            }
            self.dismiss();
            self.reload();
        }
    }
    pub(super) fn played(
        &mut self,
        path: Option<&Path>,
        game: &Game,
        t: &UltimateTarget,
        replay: bool,
    ) {
        self.manual.invalidate();
        self.active = path
            .and_then(|p| folder(p, game))
            .filter(|root| replay || !replay_only(root))
            .map(|root| (root, device(t)));
        self.replay = replay;
        self.armed = None;
        self.message = if replay {
            "Action Replay active · Choose Save state or FREEZE before pressing the physical freezer.".into()
        } else {
            String::new()
        };
    }
    fn replay_active(&self, root: &Path, t: &UltimateTarget) -> bool {
        self.replay
            && self
                .active
                .as_ref()
                .is_some_and(|(r, h)| r == root && h == &device(t))
    }
    fn capture(&mut self, frame: Option<Frame>) {
        let Some(c) = self.request.take() else { return };
        self.message = "Saving game…".into();
        self.binding = Some((c.root.clone(), device(&c.target)));
        if self.replay_active(&c.root, &c.target) {
            let (tx, rx) = std::sync::mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            self.cancel = Some(cancel.clone());
            self.progress = Some(rx);
            self.waiting = true;
            self.message = action_replay::Stage::Waiting.message().into();
            self.worker = Some(std::thread::spawn(move || {
                let name = c.name;
                let root = c.root;
                fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                c.target
                    .client
                    .save_action_replay(
                        &c.target.site,
                        &cancel,
                        |msg| {
                            let _ = tx.send(msg);
                        },
                        |bytes| store_replay(&root, &name, c.quick, frame, bytes).map(drop),
                    )
                    .map(|msg| format!("{name} · {msg}"))
            }));
            return;
        }
        if replay_only(&c.root) {
            self.message = "Play with Action Replay to create another backup.".into();
            self.binding = None;
            return;
        }
        self.message = "Checking game and expansion settings…".into();
        self.expansion_worker(move |monitor| expansion::capture(c, frame, monitor));
    }
    fn run(&mut self, slot: Slot, t: UltimateTarget) {
        self.message = "Restoring game…".into();
        self.restoring = true;
        self.binding = Some((slot.dir.parent().unwrap().to_owned(), device(&t)));
        if let Some(memory) = slot.info.memory {
            self.expansion_worker(move |monitor| expansion::resume(&slot, &t, memory, monitor));
        } else {
            self.worker = Some(std::thread::spawn(move || resume(&slot, &t)));
        }
    }
    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        // The live window gets the first chance to supply a preview.
        self.capture(None);
        if let Some(message) = self.expansion.poll() {
            if let Some((_, host)) = &self.binding {
                self.feedback = Some((host.clone(), message.clone()));
            }
            if self.pane_notifications {
                self.pane_notice = Some((message.clone(), false));
            }
            self.message = message;
        }
        if let Some(rx) = &self.progress {
            for stage in rx.try_iter() {
                self.waiting = stage == action_replay::Stage::Waiting;
                let msg = stage.message().to_owned();
                if let Some((_, host)) = &self.binding {
                    self.feedback = Some((host.clone(), msg.clone()));
                }
                if self.pane_notifications {
                    self.pane_notice = Some((msg.clone(), false));
                }
                self.message = msg;
            }
        }
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            ctx.request_repaint();
            let result = self
                .worker
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Save state worker stopped".into()));
            if let Some((root, host)) = self.binding.take() {
                self.feedback = Some((host.clone(), result.clone().unwrap_or_else(|e| e)));
                if result.is_ok() {
                    if self.restoring {
                        self.replay = false;
                        self.manual.invalidate();
                    }
                    self.active = Some((root, host));
                    self.armed = None;
                }
            }
            if std::mem::take(&mut self.pane_notifications) {
                self.pane_notice = Some((result.clone().unwrap_or_else(|e| e), result.is_err()));
            }
            self.expansion = Default::default();
            self.progress = None;
            self.cancel = None;
            self.restoring = false;
            self.waiting = false;
            self.message = result.unwrap_or_else(|e| e);
            self.reload();
        }
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(80))
        }
    }
    pub(super) fn header(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>, shelf: bool) {
        if self.selected.is_none() {
            return;
        }
        let setup = self.prg
            && !self.manual.detected()
            && self.selected.as_deref().is_some_and(replay_only)
            && self.slots.is_empty()
            && !matches!(self.cart_result, Some(Ok(())))
            && !(self.replay
                && self.active.as_ref().map(|(root, _)| root) == self.selected.as_ref());
        if shelf
            && ui
                .button(
                    if self.manual.frozen() && self.manual_available() && !self.replay {
                        "Link save…"
                    } else if setup {
                        "Set up saves…"
                    } else {
                        "Save states…"
                    },
                )
                .clicked()
        {
            self.show = true
        }
        if let Some(slot) = self.slots.first()
            && ui
                .add_enabled(
                    target.is_some() && !self.busy(),
                    egui::Button::new("Resume").min_size(vec2(90., 38.)),
                )
                .on_disabled_hover_text(
                    "Connect an Ultimate and wait for pending operations to finish.",
                )
                .on_hover_text(format!("Continue from {}", slot.info.name))
                .clicked()
            && let Some(t) = target
        {
            self.prompt = Some(Prompt::Load(slot.clone(), t.clone()));
        }
    }
    pub(super) fn available(&self) -> bool {
        self.selected.is_some()
    }
    pub(super) fn has_resume(&self) -> bool {
        !self.slots.is_empty()
    }
    pub(super) fn dismiss(&mut self) {
        self.show = false;
        self.prompt = None;
    }
    pub(super) fn dialogs(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>) {
        if self.show && self.prompt.is_none() {
            let modal = egui::Modal::new(Id::unique("shelf-saves")).show(ui.ctx(), |ui| {
                self.save_window(ui, target);
            });
            if modal.should_close() {
                self.show = false
            }
        }
        let Some(mut prompt) = self.prompt.take() else {
            return;
        };
        let mut accept = false;
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("save-action")).show(ui.ctx(), |ui| {
            ui.set_width(380.);
            let action = match &mut prompt {
                Prompt::Load(slot, t) => {
                    ui.heading(format!("Load {}?", slot.info.name));
                    ui.label(format!(
                        "This replaces the running program on {}. Unsaved progress will be lost.",
                        device(t)
                    ));
                    if let Some(m) = slot.info.memory {
                        ui.strong(format!("Replace all expansion memory? · {}", m.label()));
                        let title = slot.dir.parent().and_then(native_game).map_or("game", NativeGame::title);
                        ui.label(format!("Requires matching expansion settings and cartridge-free PAL BASIC or a supported {title} round. A running round will be reset. Expansion memory is backed up before DMA. Load only trusted saves."));
                    }
                    if slot.info.disk {
                        ui.label("Resets the C64 and loads both parts. Keep the original game disk mounted if later levels need it.");
                    }
                    "Load state"
                }
                Prompt::Delete(slot) => {
                    ui.heading(format!("Delete {}?", slot.info.name));
                    ui.label("Delete this library checkpoint and its thumbnail permanently?");
                    "Delete"
                }
                Prompt::Rename(_, name) => {
                    ui.heading("Rename checkpoint");
                    ui.add(egui::TextEdit::singleline(name).char_limit(60));
                    "Rename"
                }
            };
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                accept = ui
                    .add_enabled(!self.busy(), egui::Button::new(action))
                    .clicked();
            });
        });
        if accept {
            let result = match prompt {
                Prompt::Load(slot, t) => {
                    self.run(slot, t);
                    self.show = true;
                    return;
                }
                Prompt::Rename(slot, name) => {
                    slot.rename(&name).map(|_| "Checkpoint renamed".to_string())
                }
                Prompt::Delete(slot) => slot.delete().map(|_| "Checkpoint deleted".to_string()),
            };
            self.message = result.unwrap_or_else(|e| e);
            self.reload();
        } else if !cancel && !modal.should_close() {
            self.prompt = Some(prompt)
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum FreezeStatus {
    #[default]
    Inactive,
    Setup,
    Busy,
    Native,
    Replay,
    Waiting,
}

impl FreezeStatus {
    pub(in crate::app) fn enabled(self) -> bool {
        matches!(self, Self::Native | Self::Replay | Self::Waiting)
    }
    pub(in crate::app) fn hint(self) -> &'static str {
        match self {
            Self::Inactive => {
                "Use Game Library → Save states to link a running game, or choose Play with Action Replay."
            }
            Self::Setup => {
                "Link the running game in Game Library → Save states or choose a v5 CRT in Library settings."
            }
            Self::Busy => "Wait for the current Ultimate operation to finish.",
            Self::Native => "Quick save the running game to Game Library.",
            Self::Replay => "Start a quick save, then press the physical freezer on the C64.",
            Self::Waiting => "Waiting for the physical freezer. Click again to cancel.",
        }
    }
    pub(in crate::app) fn colour(self) -> Color32 {
        match self {
            Self::Native | Self::Replay => Color32::from_rgb(14, 99, 145),
            Self::Waiting => Color32::from_rgb(195, 83, 12),
            _ => Color32::from_rgb(72, 75, 81),
        }
    }
}

impl Library {
    pub(in crate::app) fn end_game(&mut self, target: &UltimateTarget) {
        let s = &mut self.states;
        if s.active
            .as_ref()
            .is_some_and(|(_, host)| *host == device(target))
        {
            if s.waiting
                && let Some(stop) = &s.cancel
            {
                stop.store(true, Ordering::Relaxed);
            }
            s.active = None;
            s.replay = false;
            s.manual.invalidate();
            s.armed = None;
            s.message.clear();
        }
    }

    pub(in crate::app) fn freeze_status(&self, target: &UltimateTarget) -> FreezeStatus {
        let s = &self.states;
        if self.freezer_waiting(target) {
            return FreezeStatus::Waiting;
        }
        if s.busy() || s.prompt.is_some() || self.job.is_some() {
            return FreezeStatus::Busy;
        }
        if let Some((root, host)) = &s.active
            && *host == device(target)
        {
            if s.replay {
                return FreezeStatus::Replay;
            }
            if !replay_only(root) {
                return FreezeStatus::Native;
            }
        }
        if self.db.action_replay.is_none() || matches!(s.cart_result, Some(Err(_))) {
            FreezeStatus::Setup
        } else {
            FreezeStatus::Inactive
        }
    }

    // Without Live View the pane supplies no thumbnail and reports progress via toasts.
    pub(in crate::app) fn pane_freeze(&mut self, target: &UltimateTarget) -> String {
        if self.states.request.is_some() {
            return "Ultimate busy. Try again.".into();
        }
        let idle = !self.states.busy();
        let (_, message) = self.live_checkpoint(target, idle, Some(false), || None);
        if idle && self.states.worker.is_some() {
            self.states.pane_notifications = true;
        }
        message.unwrap_or_default()
    }

    pub(in crate::app) fn freezer_waiting(&self, t: &UltimateTarget) -> bool {
        self.states.waiting
            && self
                .states
                .binding
                .as_ref()
                .is_some_and(|(_, h)| h == &device(t))
    }
    pub(in crate::app) fn live_checkpoint(
        &mut self,
        t: &UltimateTarget,
        ready: bool,
        action: Option<bool>,
        frame: impl FnOnce() -> Option<Frame>,
    ) -> (bool, Option<String>) {
        let s = &mut self.states;
        let host = device(t);
        let active = s
            .active
            .as_ref()
            .filter(|(_, d)| *d == host)
            .map(|(dir, _)| dir.clone());
        let linked = active.is_some();
        if !linked && action == Some(false) {
            return (false, Some(FreezeStatus::Inactive.hint().into()));
        }
        let mut feedback = None;
        if s.feedback.as_ref().is_some_and(|(d, _)| *d == host) {
            feedback = s.feedback.take().map(|(_, msg)| msg);
        }
        if s.request
            .as_ref()
            .is_some_and(|c| device(&c.target) == host)
        {
            if !ready {
                s.request = None;
                s.message = "Ultimate busy. Try again.".into();
                return (linked, Some(s.message.clone()));
            }
            s.capture(frame());
            return (linked, Some(s.message.clone()));
        }
        let (Some(load), Some(root)) = (action, active) else {
            return (linked, feedback);
        };
        if !load
            && s.waiting
            && s.replay_active(&root, t)
            && let Some(stop) = &s.cancel
        {
            stop.store(true, Ordering::Relaxed);
            return (linked, Some("Cancelling freezer wait…".into()));
        }
        if !ready || s.busy() || self.job.is_some() || s.prompt.is_some() {
            return (linked, Some("Ultimate busy. Try again.".into()));
        }
        if !load && replay_only(&root) && !s.replay_active(&root, t) {
            return (
                linked,
                Some("Play with Action Replay to save again.".into()),
            );
        }
        if load {
            let previous = s.armed.take();
            let slot = match list(&root) {
                Ok(entries) => entries.into_iter().find(|s| s.info.quick),
                Err(e) => return (linked, Some(e)),
            };
            let Some(slot) = slot else {
                return (linked, Some("No quick save for this version".into()));
            };
            if !previous.is_some_and(|(when, dir, digest)| {
                when.elapsed() < Duration::from_secs(5)
                    && dir == slot.dir
                    && digest == slot.info.digest
            }) {
                let warning = match slot.info.memory {
                    Some(m) => format!(
                        "Quick load again within 5s to reset {} and replace {}",
                        native_game(&root).map_or("game", NativeGame::title),
                        m.label()
                    ),
                    None => "Quick load again within 5s to replace current progress".into(),
                };
                s.armed = Some((Instant::now(), slot.dir, slot.info.digest));
                return (linked, Some(warning));
            }
            s.run(slot, t.clone());
        } else {
            s.armed = None;
            s.request = Some(Capture {
                root,
                target: t.clone(),
                name: "Quick save".into(),
                quick: true,
            });
            s.capture(frame());
        }
        (linked, Some(s.message.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(path: &str) -> Game {
        Game {
            title: "Wizball".into(),
            files: vec![path.into()],
            ..Default::default()
        }
    }
    #[test]
    fn supported_cartridges_are_version_specific() {
        let p = Path::new("library.json");
        assert_ne!(
            folder(p, &example("a/Wizball.crt")),
            folder(p, &example("b/Wizball.crt"))
        );
        assert!(folder(p, &example("Wizball.sid")).is_none());
        assert!(folder(p, &example("Wizball (NTSC).crt")).is_none());
        assert!(replay_only(&folder(p, &example("Wizball.d64")).unwrap()));
        assert!(
            folder(
                p,
                &Game {
                    title: "Other".into(),
                    files: vec!["Other.crt".into()],
                    ..Default::default()
                }
            )
            .is_none()
        );
    }
    #[test]
    fn frogger_slots_are_per_version() {
        let p = Path::new("library.json");
        let game = |path: &str| Game {
            title: "Frogger".into(),
            ..example(path)
        };
        let crt = folder(p, &game("Frogger.crt")).unwrap();
        let prg = folder(p, &game("Frogger.prg")).unwrap();
        assert!(is_frogger(&crt) && is_frogger(&prg));
        assert_ne!(crt, prg);
        assert!(!is_frogger(&folder(p, &example("Wizball.crt")).unwrap()));
        assert!(folder(p, &game("Frogger (NTSC).crt")).is_none());
        let disk = folder(p, &game("Frogger.d64")).unwrap();
        assert!(replay_only(&disk));
        assert_ne!(disk, prg);
        let mut set = game("Frogger.d64");
        set.files.push("Side B.d64".into());
        assert_ne!(folder(p, &set).unwrap(), disk);
    }
    #[test]
    fn action_replay_slots_are_isolated_and_verified() {
        let tmp = std::env::temp_dir().join(format!(
            "mc-ar-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        let library = tmp.join("library.json");
        let game = |p: &str| Game {
            title: "Example".into(),
            ..example(p)
        };
        let root = folder(&library, &game("Example.prg")).unwrap();
        assert!(replay_only(&root));
        assert_ne!(root, folder(&library, &game("other/Example.prg")).unwrap());
        assert!(folder(&library, &game("Example.crt")).is_none());
        let dir = root.join("123");
        fs::create_dir_all(&dir).unwrap();
        let mut prg = b"\x01\x08\x0b\x08\x0a\x00\x9e2061\0\0\0\x78\xa9\x7f\x8d\x0d\xdd\xa9\x34\x85\x01\xa2\x0c\xa0\x7e\xb9\xaa\x70\x99\x81\xff\x88\xc0\xff\xd0\xf5\xce\x20\x08\xce\x1d\x08\xec\x1d\x08\xd0\xea".to_vec();
        prg.resize(26922, 0);
        let data = prg.as_slice();
        fs::write(dir.join("state.prg"), data).unwrap();
        finish_slot(
            &dir,
            "Stage 1",
            true,
            Some(Frame::new(32, 32)),
            data,
            true,
            None,
        )
        .unwrap();
        let mut states = States::default();
        states.select(Some(root.clone()));
        assert!(states.has_resume() && !states.can_launch());
        let slots = list(&root).unwrap();
        assert_eq!(slots.len(), 1);
        let slot = &slots[0];
        assert!(slot.info.quick && slot.info.replay && dir.join("preview.png").is_file());
        assert!(slot.export(&tmp.join("bad.crt")).is_err());
        slot.export(&tmp.join("backup.prg")).unwrap();
        assert_eq!(fs::read(tmp.join("backup.prg")).unwrap(), prg);
        slot.rename("Road").unwrap();
        assert_eq!(list(&root).unwrap()[0].info.name, "Road");
        fs::write(dir.join("state.prg"), [data, &[1]].concat()).unwrap();
        assert!(slot.bytes().is_err());
        slot.delete().unwrap();
        assert!(list(&root).unwrap().is_empty());
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    #[ignore = "local two-part checkpoint fixture in MONKEY_AR_DISK"]
    fn replay_disk_round_trip() {
        let temp = std::env::temp_dir().join(format!(
            "mc-pair-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&temp).unwrap();
        let root = temp.join("slots");
        let disk = PathBuf::from(std::env::var_os("MONKEY_AR_DISK").unwrap());
        import_disk(&root, &disk).unwrap();
        let slot = list(&root).unwrap().pop().unwrap();
        assert!(slot.info.replay && slot.info.disk);
        assert!(slot.export(&temp.join("bad.prg")).is_err());
        let path = temp.join("backup.d64");
        slot.export(&path).unwrap();
        assert_eq!(fs::read(path).unwrap(), fs::read(disk).unwrap());
        let mut changed = slot.bytes().unwrap();
        changed[200] ^= 1;
        fs::write(slot.dir.join("state.d64"), changed).unwrap();
        assert!(slot.bytes().is_err());
        slot.delete().unwrap();
        assert!(list(&root).unwrap().is_empty());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn states_sort_rename_delete_and_reject_invalid_imports() {
        let root = std::env::temp_dir().join(format!(
            "mc-states-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&root).unwrap();
        let original = root.join("original.crt");
        fs::write(&original, b"unrelated").unwrap();
        assert!(import(&root, &original).is_err());
        assert!(list(&root).unwrap().is_empty());
        for i in [8, 10] {
            let dir = root.join(i.to_string());
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("state.crt"), b"example").unwrap();
            write_info(
                &dir,
                &Info {
                    name: "test".into(),
                    quick: i == 8,
                    digest: String::new(),
                    memory: None,
                    replay: false,
                    disk: false,
                },
            )
            .unwrap();
        }
        let slots = list(&root).unwrap();
        assert_eq!(slots[0].time, 10);
        assert!(slots[1].info.quick);
        slots[0].rename("Level 2").unwrap();
        assert_eq!(list(&root).unwrap()[0].info.name, "Level 2");
        assert!(slots[0].bytes().is_err());
        slots[0].delete().unwrap();
        assert_eq!(list(&root).unwrap().len(), 1);
        assert_eq!(fs::read(original).unwrap(), b"unrelated");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn cartridge_validation_tracks_missing_files_and_replacements() {
        let ctx = egui::Context::default();
        let mut states = States::default();
        let missing = std::env::temp_dir().join(format!("mc-missing-{}.crt", std::process::id()));
        let mut verify = |path: &Path| {
            states.refresh_cart(&ctx, Some(path));
            while states.cart_check.is_some() {
                std::thread::sleep(Duration::from_millis(5));
                states.refresh_cart(&ctx, Some(path));
            }
            states.cart_result.clone().unwrap()
        };
        assert!(verify(&missing).is_err());
        if let Some(path) = std::env::var_os("MONKEY_TEST_AR_CART") {
            verify(Path::new(&path)).unwrap();
        }
        assert!(verify(&missing).is_err());
        states.refresh_cart(&ctx, None);
        assert!(states.cart_result.is_none() && states.cart.is_none());
    }

    #[test]
    fn replay_launch_is_visible_in_both_views() {
        for inspector in [false, true] {
            let mut lib = Library::default();
            let path = std::env::temp_dir().join("mc-ar-ui/library.json");
            lib.path = Some(path.clone());
            lib.db.inspector = inspector;
            let game = Game {
                title: "Example".into(),
                ..example("Example.prg")
            };
            lib.states.select(folder(&path, &game));
            lib.db.games.push(game);
            lib.rebuild();
            lib.tab = 0;
            lib.db.action_replay = Some("verified.crt".into());
            lib.states.cart = lib.db.action_replay.clone();
            lib.states.cart_checked = Some(Instant::now());
            lib.states.cart_result = Some(Ok(()));
            lib.states.program_result = Some(Ok(()));
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let mut labels = Vec::new();
            for _ in 0..4 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1040., 740.))),
                        ..Default::default()
                    },
                    |ui| {
                        lib.show(ui, &[], Path::new(""));
                    },
                );
                out.textures_delta.clear();
                labels = out
                    .shapes
                    .into_iter()
                    .filter_map(|s| {
                        if let egui::Shape::Text(t) = s.shape {
                            s.clip_rect
                                .contains(t.pos)
                                .then(|| t.galley.job.text.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
            }
            assert!(
                labels.iter().any(|l| l == "Play with Action Replay")
                    && labels.iter().any(|l| l == "Play"),
                "inspector={inspector} {labels:?}"
            );
        }
    }
    #[test]
    fn resume_and_save_controls_fit_with_a_checkpoint() {
        let root = std::env::temp_dir().join(format!(
            "mc-save-ui-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        let path = root.join("library.json");
        let game = example("Wizball.crt");
        let slot = folder(&path, &game).unwrap().join("12345");
        fs::create_dir_all(&slot).unwrap();
        fs::write(slot.join("state.crt"), b"fixture").unwrap();
        write_info(
            &slot,
            &Info {
                name: "Level three".into(),
                quick: false,
                digest: String::new(),
                memory: None,
                replay: false,
                disk: false,
            },
        )
        .unwrap();
        for inspector in [false, true] {
            for size in [vec2(740., 540.), vec2(1440., 920.)] {
                let mut lib = Library::default();
                lib.path = Some(path.clone());
                lib.db.inspector = inspector;
                lib.db.games.push(game.clone());
                lib.rebuild();
                let ctx = egui::Context::default();
                crate::theme::apply(&ctx, &Default::default());
                let mut labels = HashMap::new();
                for _ in 0..3 {
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                            ..Default::default()
                        },
                        |ui| {
                            lib.show(ui, &[], Path::new(""));
                        },
                    );
                    out.textures_delta.clear();
                    labels.clear();
                    for s in out.shapes {
                        if let egui::Shape::Text(t) = s.shape {
                            let rect = Rect::from_min_size(t.pos, t.galley.size());
                            if s.clip_rect.contains(rect.center())
                                && rect.right() <= size.x
                                && rect.bottom() <= size.y
                            {
                                labels.insert(t.galley.job.text.clone(), rect.center());
                            }
                        }
                    }
                }
                for name in [
                    "Play",
                    "Resume",
                    if inspector {
                        "Save states"
                    } else {
                        "Save states…"
                    },
                ] {
                    assert!(labels.contains_key(name), "{name} at {size:?} {labels:?}");
                }
                assert!((labels["Play"].y - labels["Resume"].y).abs() < 4.);
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
}
