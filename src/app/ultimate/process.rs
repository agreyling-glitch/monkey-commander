//! A native Windows or Linux Live View has its own event loop, GL context and stream.
//! The inherited pipes carry control messages and on-demand thumbnails.
//! The file manager owns the device list and all writes to settings.txt.
use super::*;
use crate::app::games::FreezeStatus;
use crate::app::games::{FreezeTool, LaunchInfo};
use crate::config::live_profiles::Placement;
use base64::{Engine, engine::general_purpose::STANDARD};
use monkey_commander_infra::{
    safety,
    ultimate::{configuration::Local, monkey::transparent::snapshot::capture::SavedGame},
};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod child;
#[cfg(test)]
mod tests;
pub(crate) use child::run_live_child;

// The live feed stays in the viewer. Only fetch a thumbnail for a pending
// checkpoint or while the separate SID player is showing its Live page.
#[derive(Serialize, Deserialize)]
pub(super) struct Thumbnail(String, [[u8; 3]; 16]);
impl Thumbnail {
    pub(super) fn new(packed: &[u8], palette: [[u8; 3]; 16]) -> Self {
        Self(STANDARD.encode(packed), palette)
    }
    fn image(self) -> Option<image::RgbImage> {
        let pairs = STANDARD.decode(self.0).ok()?;
        if !matches!(pairs.len(), 46080 | 52224) {
            return None;
        }
        let height = pairs.len() as u32 / 192;
        let mut data = Vec::with_capacity(pairs.len() * 6);
        for p in pairs {
            data.extend_from_slice(&self.1[usize::from(p & 15)]);
            data.extend_from_slice(&self.1[usize::from(p >> 4)]);
        }
        image::RgbImage::from_raw(384, height, data)
    }
}
pub(super) fn library(id: Option<String>) {
    child::emit(Event::Library(id));
}
pub(super) fn checkpoint(load: bool, screen: &LiveScreen) {
    child::emit(Event::Checkpoint(
        Some(load),
        if load { None } else { screen.live_thumbnail() },
    ));
}

static CHILD: AtomicBool = AtomicBool::new(false);
static DIRTY: AtomicBool = AtomicBool::new(false);
pub(in crate::app) fn is_child() -> bool {
    CHILD.load(Ordering::Relaxed)
}
pub(super) fn use_child(ctx: &egui::Context) -> bool {
    #[cfg(feature = "live-benchmark")]
    if std::env::var_os("MC_BENCH_BASELINE").is_some() {
        return false;
    }
    !cfg!(test) && !is_child() && !ctx.embed_viewports()
}

pub(in crate::app) fn defer_child_save() -> bool {
    if !is_child() {
        return false;
    }
    DIRTY.store(true, Ordering::Relaxed);
    true
}

fn send(out: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    out.write_all(&line)?;
    out.flush()
}

fn receive<T: serde::de::DeserializeOwned>(input: &mut impl BufRead) -> io::Result<T> {
    use std::io::Read;
    let mut line = Vec::new();
    input.take(8 * 1024 * 1024).read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Live View pipe closed",
        ));
    }
    Ok(serde_json::from_slice(&line)?)
}

#[derive(Serialize, Deserialize)]
struct Boot {
    safety: safety::LiveSafety,
    site: String,
    port: u16,
    ethernet: Option<String>,
    name: String,
    accent: Option<[u8; 3]>,
    wake: Option<remote::WakeTarget>,
    window: Option<Placement>,
    values: Local,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub(super) struct Disks {
    b: bool,
    name: String,
    images: Vec<String>,
    confirmed: Option<usize>,
}
impl Disks {
    fn read(app: &MonkeyCommanderApp, target: &UltimateTarget) -> Vec<Self> {
        app.ultimate_disk_sets
            .iter()
            .filter(|s| s.belongs_to(&target.client))
            .map(|s| Self {
                name: s.name.clone(),
                b: s.drive == Drive::B,
                images: s.images.clone(),
                confirmed: s.confirmed,
            })
            .collect()
    }
    fn apply(sets: Vec<Self>, app: &mut MonkeyCommanderApp, target: &UltimateTarget) {
        app.ultimate_disk_sets
            .retain(|s| !s.belongs_to(&target.client));
        app.ultimate_disk_sets
            .extend(sets.into_iter().map(|s| DiskSet {
                name: s.name,
                owner: Arc::downgrade(&target.client),
                drive: if s.b { Drive::B } else { Drive::A },
                images: s.images,
                confirmed: s.confirmed,
            }));
    }
}

#[derive(Serialize, Deserialize)]
pub(super) enum Command {
    Focus,
    #[cfg(target_os = "linux")]
    Accent(Option<[u8; 3]>),
    Release,
    Visible(bool),
    Close,
    StopLink,
    Confirm(MachineAction),
    JoystickChanged,
    Apply(Local),
    Disks(Vec<Disks>),
    Safety(safety::LiveSafety),
    Freeze(FreezeTool, Option<LaunchInfo>),
    Load(SavedGame, LaunchInfo),
    Sid(sid_player::LiveTool),
    SidDisplay(sid_player::view::PanelState),
    Thumbnail(bool),
    Checkpoint(bool, FreezeStatus, Option<String>),
    Track,
}

#[derive(Serialize, Deserialize, Default, PartialEq, Clone)]
pub(super) struct Status {
    pub(super) frozen: bool,
    pub(super) linked: Option<String>,
    pub(super) block: Option<String>,
    pub(super) failure: Option<String>,
    pub(super) busy: bool,
    pub(super) recording: bool,
    observed: [bool; 4],
}

const OBSERVED: [monkey_commander_infra::ultimate::access::Observed; 4] = {
    use monkey_commander_infra::ultimate::access::Observed::*;
    [Files, Input, Memory, Video]
};

#[derive(Serialize, Deserialize)]
enum Event {
    Recent(safety::LiveRecent),
    State(Status),
    Preferences {
        values: Local,
        window: Option<Placement>,
        defaults: bool,
        capture: Option<(bool, Option<PathBuf>)>,
        quick: Option<(Vec<config::QuickCommand>, Option<f32>)>,
    },
    Disks(Vec<Disks>),
    Lighting,
    Reu,
    Configuration,
    Menu,
    Tracked(Result<(), String>),
    SidPanel(sid_player::view::PanelPoll),
    Library(Option<String>),
    Thumbnail(Option<Thumbnail>),
    Checkpoint(Option<bool>, Option<Thumbnail>),
    Error(String),
    Closed,
}

pub(super) struct Viewer {
    pub(super) target: UltimateTarget,
    #[cfg(windows)]
    child: std::process::Child,
    #[cfg(target_os = "linux")]
    exited: Receiver<()>,
    tx: mpsc::Sender<Command>,
    rx: Receiver<Event>,
    closed: bool,
    pub(super) status: Status,
    tracked: Option<mpsc::Sender<Result<(), String>>>,
    disks: Vec<Disks>,
    safety: u64,
    hidden: bool,
    sid: sid_player::LivePanel,
    checkpoint: Option<(bool, FreezeStatus)>,
    thumbnail_pending: bool,
    picture: Option<egui::TextureHandle>,
    last_picture: std::cell::Cell<Option<std::time::Instant>>,
}

impl Viewer {
    pub(super) fn start(
        ctx: &egui::Context,
        target: UltimateTarget,
        settings: &config::Settings,
    ) -> io::Result<Self> {
        let revision = safety::revision();
        let boot = Boot {
            safety: safety::live_snapshot(),
            site: target.site.url(),
            port: target.http_port,
            name: target.name.clone(),
            ethernet: match &target.live {
                remote::LiveRoute::Ethernet(host, _) => Some(host.clone()),
                _ => None,
            },
            accent: target.accent,
            wake: target.wake.clone(),
            window: settings
                .live_profiles
                .0
                .get(
                    &settings
                        .live_profiles
                        .key(&target.live_endpoint(), target.client.cached_device_id()),
                )
                .and_then(|p| p.window),
            values: target.profile_values(settings),
        };
        // Inherit Mesa settings, including the VirtualBox Wayland fallback.
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .arg("--live-view-child")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        #[cfg(target_os = "linux")]
        let (exit_tx, exited) = mpsc::channel();
        let login = target.clone();
        let wake = ctx.clone();
        // The UI never blocks on a slow viewer, including while its native
        // dialogs are open. Dropping the sender closes stdin on parent exit.
        std::thread::Builder::new()
            .name("viewer-writer".into())
            .spawn(move || -> io::Result<()> {
                send(&mut pipe, &boot)?;
                login.client.write_live_login(&mut pipe)?;
                if let remote::LiveRoute::Ethernet(_, client) = login.live {
                    client.write_live_login(&mut pipe)?;
                }
                for msg in commands {
                    send(&mut pipe, &msg)?;
                }
                Ok(())
            })?;
        std::thread::Builder::new()
            .name("viewer-reader".into())
            .spawn(move || {
                let mut input = BufReader::new(output);
                while let Ok(event) = receive(&mut input) {
                    if events.send(event).is_err() {
                        break;
                    }
                    wake.request_repaint();
                }
                drop(events);
                wake.request_repaint();
                // Wayland can suspend the parent's repaint indefinitely. Reap
                // the viewer here even when the file manager is fully covered.
                #[cfg(target_os = "linux")]
                {
                    let _ = child.wait();
                    let _ = exit_tx.send(());
                }
            })?;
        ctx.request_repaint();
        Ok(Self {
            #[cfg(windows)]
            child,
            #[cfg(target_os = "linux")]
            exited,
            target,
            tx,
            rx,
            closed: false,
            tracked: None,
            disks: vec![],
            status: Status::default(),
            safety: revision,
            hidden: false,
            sid: Default::default(),
            checkpoint: None,
            thumbnail_pending: false,
            picture: None,
            last_picture: Default::default(),
        })
    }

    pub(super) fn send(&self, msg: Command) {
        let _ = self.tx.send(msg);
    }
    pub(super) fn picture(&self) -> Option<egui::TextureHandle> {
        if self
            .last_picture
            .get()
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(100))
        {
            self.last_picture.set(Some(std::time::Instant::now()));
            self.send(Command::Thumbnail(false));
        }
        self.picture.clone()
    }
    pub(super) fn focus(&self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(self.child.id());
        }
        self.send(Command::Focus);
    }
    pub(super) fn track(&mut self) -> Result<Receiver<Result<(), String>>, String> {
        if self.tracked.is_some() {
            return Err("Live View is already preparing the game.".into());
        }
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Command::Track)
            .map_err(|_| "Live View closed.")?;
        self.tracked = Some(tx);
        Ok(rx)
    }
    pub(super) fn shutdown(self) {
        self.send(Command::Close);
        // Never terminate a recording or block the parent's exit indefinitely.
        #[cfg(windows)]
        {
            let mut child = self.child;
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while std::time::Instant::now() < until && matches!(child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        #[cfg(target_os = "linux")]
        let _ = self.exited.recv_timeout(Duration::from_secs(5));
    }
    pub(super) fn offline_reason(&self) -> Option<&'static str> {
        if self.status.failure.is_some() {
            Some("Check the failed stream and close Live View before going offline.")
        } else if self.status.busy || self.status.block.is_some() {
            Some("Finish pending actions, captures and games in Live View first.")
        } else {
            None
        }
    }
}

impl MonkeyCommanderApp {
    pub(super) fn poll_viewer(&mut self, ctx: &egui::Context, d: &mut UltimateDialog) {
        let Some(v) = d.viewer.as_mut() else { return };
        // Follow edits to this login only. Another login may share the same host.
        #[cfg(target_os = "linux")]
        if let Some(session) = self.ultimate_sessions.iter()
            .find(|t| Arc::ptr_eq(&t.client, &v.target.client))
            && session.accent != v.target.accent
        {
            v.target.accent = session.accent;
            v.send(Command::Accent(session.accent));
        }
        let target = &v.target;
        if let Some(action) = d.confirm_machine.take() {
            v.send(Command::Confirm(action));
            v.focus();
        }
        let mut changed = false;
        let mut eof = false;
        let mut checkpoint = None;
        loop {
            let msg = match v.rx.try_recv() {
                Ok(m) => m,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    eof = true;
                    break;
                }
            };
            match msg {
                Event::State(s) => {
                    for (fact, observed) in OBSERVED.into_iter().zip(s.observed) {
                        if observed {
                            target.client.record(fact);
                        }
                    }
                    v.status = s;
                }
                Event::Recent(change) => target.client.merge_live_change(change),
                Event::Library(id) => {
                    if let Some(id) = id {
                        self.games.open_freeze_saves(id)
                    } else {
                        self.games.open()
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                Event::SidPanel(query) => {
                    let state = v.sid.remote_update(self, ctx, target, query);
                    v.send(Command::SidDisplay(state));
                }
                Event::Thumbnail(frame) => {
                    v.picture = frame.and_then(Thumbnail::image).map(|img| {
                        let picture = egui::ColorImage::from_rgb(
                            [img.width() as usize, img.height() as usize],
                            &img,
                        );
                        ctx.load_texture("SID live preview", picture, egui::TextureOptions::LINEAR)
                    });
                }
                Event::Checkpoint(action, thumb) => {
                    if action.is_none() {
                        v.thumbnail_pending = false;
                    }
                    checkpoint = Some((action, thumb));
                }
                Event::Closed => v.closed = true,
                Event::Tracked(result) => {
                    if let Some(tx) = v.tracked.take() {
                        let _ = tx.send(result);
                    }
                }
                Event::Preferences {
                    mut values,
                    window,
                    defaults,
                    capture,
                    quick,
                } => {
                    let (key, _) = target.resolve_profile(&mut self.settings);
                    if let Some((enabled, folder)) = capture {
                        self.settings.live_capture.enabled = enabled;
                        self.settings.live_capture.folder = folder;
                    } else {
                        values.remove("live_lossless_audio");
                        values.remove("live_recording");
                    }
                    if let Some((commands, height)) = quick {
                        self.settings.quick_commands = commands;
                        self.settings.quick_drawer_height = height;
                    }
                    if let Ok(prefs) = self.settings.apply_device_profile(&key, &values) {
                        self.settings.live_profiles.0.get_mut(&key).unwrap().window = window;
                        if defaults {
                            self.settings.live_picture = prefs.picture;
                            self.settings.live_audio = prefs.audio;
                            self.settings.live_joysticks = prefs.ports;
                        }
                        changed = true;
                    }
                }
                Event::Disks(sets) => {
                    Disks::apply(sets, self, target);
                    self.remember_disk_sets(target);
                }
                Event::Configuration => self.open_configuration(ctx, target.clone()),
                Event::Lighting => self.open_lighting(target.clone()),
                Event::Menu => self.open_menu_viewer(ctx, target.clone()),
                Event::Reu => self.open_reu(ctx, target.clone()),
                Event::Error(message) => self.toast(message, true),
            }
        }
        if changed {
            self.save_settings();
        }
        if eof {
            if !v.closed {
                self.toast(
                    format!(
                        "Live View for {} exited unexpectedly. Reopen Live View to reconnect.",
                        target_label(target)
                    ),
                    true,
                );
            }
            d.viewer = None;
            return;
        }
        let hidden = crate::tray::window_hidden();
        let needs_thumbnail = self.games.needs_live_thumbnail(target);
        if needs_thumbnail && checkpoint.is_none() {
            if !v.thumbnail_pending {
                v.thumbnail_pending = true;
                v.send(Command::Thumbnail(true));
            }
        } else {
            let (action, thumb) = checkpoint.unwrap_or_default();
            let ready = d.pending.is_none() && !v.status.busy;
            let (linked, message) = self
                .games
                .live_checkpoint(target, ready, action, || thumb.and_then(Thumbnail::image));
            let state = self.games.freeze_status(target);
            if message.is_some() || v.checkpoint != Some((linked, state)) {
                v.checkpoint = Some((linked, state));
                v.send(Command::Checkpoint(linked, state, message));
            }
        }
        if hidden != v.hidden {
            v.hidden = hidden;
            v.send(Command::Visible(!hidden));
        }
        if v.safety != safety::revision() {
            v.safety = safety::revision();
            v.send(Command::Safety(safety::live_snapshot()));
        }
        let sets = Disks::read(self, target);
        if v.disks != sets {
            v.disks = sets.clone();
            v.send(Command::Disks(sets));
        }
        if let Some(e) = d.error.take() {
            self.toast(e, true);
        }
        if let Some(notice) = d.notice.take() {
            self.toast(notice.text(), matches!(notice, Notice::PowerOffUnconfirmed));
        }
    }
}
