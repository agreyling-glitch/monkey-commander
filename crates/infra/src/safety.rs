//! User-selected guard rails for file operations and Ultimate disk mounts.
//! Preferences and recent paths are local to this installation, never included
//! in exported device profiles or sent to a server.
use crate::ultimate::{Drive, MediaSource, UltimateClient, is_disk_set_image};
use monkey_commander_domain::{OpSpec, remote};
use serde::{Deserialize, Serialize};
mod identity;
pub use identity::{DeviceDetails, Identity, Route, device_id, short_id};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

#[derive(Debug, Copy, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Images,
    Ultimate,
    Originals,
    ReadOnly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recent {
    Local(PathBuf),
    Device(String),
}

impl Recent {
    pub fn path(&self) -> &Path {
        match self {
            Self::Local(p) => p,
            Self::Device(p) => Path::new(p),
        }
    }

    pub fn label(&self) -> String {
        let prefix = if matches!(self, Self::Local(_)) {
            "PC"
        } else {
            "C64"
        };
        format!(
            "{prefix} · {}",
            self.path()
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        )
    }

    pub fn source(&self) -> Result<MediaSource, String> {
        match self {
            Self::Device(s) if is_disk_set_image(s) => Ok(MediaSource::Device(s.clone())),
            Self::Local(p) if p.is_absolute() && !remote::is_remote(p) && p.is_file() => {
                Ok(MediaSource::Local(p.clone()))
            }
            _ => Err(
                "Recent disk unavailable. Check the source path or clear the recent list.".into(),
            ),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct Preferences {
    mode: Mode,
    #[serde(default)]
    protected: BTreeSet<String>,
    #[serde(default)]
    recent: BTreeMap<String, Vec<Recent>>,
    /// Confirmed HTTP endpoints only. Never infer a match from profile names or an offline peer.
    #[serde(default)]
    bindings: BTreeMap<String, String>,
}

impl Preferences {
    fn remember(&mut self, key: String, item: Recent) {
        let list = self.recent.entry(key).or_default();
        list.retain(|r| r != &item);
        list.insert(0, item);
        list.truncate(10);
    }

    fn check(
        &self,
        image: bool,
        device: Option<&str>,
        destructive: bool,
        working: bool,
    ) -> Result<(), String> {
        let reason = if self.mode == Mode::ReadOnly {
            "Read only"
        } else if device.is_some_and(|d| self.mode == Mode::Ultimate || self.protected.contains(d))
        {
            "Protect Ultimate"
        } else if image && self.mode == Mode::Images {
            "Protect disk images"
        } else if destructive && !working && self.mode == Mode::Originals {
            "Protect originals"
        } else {
            return Ok(());
        };
        Err(format!(
            "Safe Mode · {reason}. This write is blocked. Check the shield in the menu bar."
        ))
    }
}

#[derive(Default)]
struct State {
    file: Option<PathBuf>,
    prefs: Preferences,
    error: Option<String>,
    #[cfg(any(windows, target_os = "linux"))]
    live_changes: Option<Vec<LiveRecent>>,
}

// Only the file manager publishes safety.json. A viewer receives a snapshot
// and reports individual disk history changes, never a replacement file.
#[cfg(any(windows, target_os = "linux"))]
#[derive(Serialize, Deserialize)]
pub struct LiveSafety(Preferences);

#[cfg(any(windows, target_os = "linux"))]
#[derive(Serialize, Deserialize)]
pub struct LiveRecent(bool, Option<Recent>);

#[cfg(any(windows, target_os = "linux"))]
static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(any(windows, target_os = "linux"))]
pub fn revision() -> u64 {
    REVISION.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(any(windows, target_os = "linux"))]
pub fn live_snapshot() -> LiveSafety {
    LiveSafety(STATE.lock().unwrap().prefs.clone())
}

#[cfg(any(windows, target_os = "linux"))]
pub fn use_live_snapshot(snapshot: LiveSafety) {
    let mut s = STATE.lock().unwrap();
    s.prefs = snapshot.0;
    s.file = None;
    s.live_changes.get_or_insert_default();
}

#[cfg(any(windows, target_os = "linux"))]
pub fn take_live_changes() -> Vec<LiveRecent> {
    STATE.lock().unwrap().live_changes.as_mut().map(std::mem::take).unwrap_or_default()
}

#[cfg(any(windows, target_os = "linux"))]
impl UltimateClient {
    pub fn merge_live_change(&self, change: LiveRecent) {
        self.update_recent(if change.0 {Drive::B} else {Drive::A}, change.1)
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

pub fn initialize(root: Option<PathBuf>) {
    let mut state = STATE.lock().unwrap();
    *state = State::default();
    let Some(root) = root else {
        state.error = Some("Safe Mode preferences cannot be saved.".into());
        return;
    };
    let file = root.join("Monkey Commander").join("safety.json");
    match fs::read(&file).and_then(|data| serde_json::from_slice(&data).map_err(io::Error::other)) {
        Ok(prefs) => state.prefs = prefs,
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(_) => {
            state.prefs.mode = Mode::ReadOnly;
            state.error=Some("Could not load Safe Mode. Read only is active. Check safety.json before changing preferences.".into());
            return;
        }
    }
    state.file = Some(file);
}

fn update(f: impl FnOnce(&mut Preferences)) {
    let mut s = STATE.lock().unwrap();
    f(&mut s.prefs);
    persist(&mut s);
}

fn persist(s: &mut State) {
    #[cfg(any(windows, target_os = "linux"))]
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
    if let Some(path) = &s.file {
        let result = crate::safe_write::write_staged(path, true, |out, _| {
            serde_json::to_writer_pretty(out, &s.prefs).map_err(io::Error::other)
        });
        s.error = result
            .err()
            .map(|e| format!("Safe Mode changes are temporary. Could not save preferences ({e})."));
    }
}

/// Examples for the menu, before any additional per-device locks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Yes,
    No,
    NewOnly,
    OtherFiles,
    CopyOnly,
}

pub struct Permissions {
    pub edit_disk: Permission,
    pub copy_text: Permission,
    pub write_device: Permission,
    pub mount_writable: Permission,
}

impl Mode {
    pub fn permissions(self) -> Permissions {
        use Permission::*;
        // Ask the same guard as file operations and mounts, for an unlocked device.
        let prefs = Preferences {
            mode: self,
            ..Default::default()
        };
        let device = Some("example");
        let allowed = |image, target, destructive, working| {
            prefs.check(image, target, destructive, working).is_ok()
        };
        Permissions {
            edit_disk: if allowed(true, None, true, false) {
                Yes
            } else {
                No
            },
            copy_text: if allowed(false, None, true, false) {
                Yes
            } else if allowed(false, None, false, false) {
                NewOnly
            } else {
                No
            },
            write_device: if !allowed(false, device, false, false) {
                No
            } else if !allowed(false, device, true, false) {
                NewOnly
            } else if !allowed(true, device, false, false) {
                OtherFiles
            } else {
                Yes
            },
            mount_writable: if allowed(true, device, true, false) {
                Yes
            } else if allowed(true, device, true, true) {
                CopyOnly
            } else {
                No
            },
        }
    }
}

pub fn status() -> (Mode, bool, Option<String>) {
    let (mode, locks, error) = menu_status();
    (mode, locks != 0, error)
}

pub fn menu_status() -> (Mode, usize, Option<String>) {
    let state = STATE.lock().unwrap();
    (
        state.prefs.mode,
        state.prefs.protected.len(),
        state.error.clone(),
    )
}

pub fn clear_locks() {
    update(|prefs| prefs.protected.clear());
}
pub fn mode() -> Mode {
    STATE.lock().unwrap().prefs.mode
}
pub fn set_mode(value: Mode) {
    update(|p| p.mode = value);
}

impl UltimateClient {
    pub fn check_storage(&self, image: bool, working: bool) -> Result<(), String> {
        self.check_device(image, true, working)
    }

    pub fn recent(&self, drive: Drive) -> Vec<Recent> {
        let state = STATE.lock().unwrap();
        self.history_key(&state.prefs, drive)
            .and_then(|key| state.prefs.recent.get(&key).cloned())
            .unwrap_or_default()
    }
    pub fn clear_recent(&self, drive: Drive) {
        self.update_recent(drive, None);
    }
    pub(crate) fn remember_disk(&self, drive: Drive, source: &MediaSource) {
        let item = match source {
            MediaSource::Device(s) if is_disk_set_image(s) => Recent::Device(s.clone()),
            MediaSource::Local(p) if p.is_absolute() && !remote::is_remote(p) => {
                Recent::Local(p.clone())
            }
            _ => return, // Memory, archive members and one-off uploads have no stable path.
        };
        self.update_recent(drive, Some(item));
    }
    fn update_recent(&self, drive: Drive, item: Option<Recent>) {
        let mut s = STATE.lock().unwrap();
        let Some(key) = self.history_key(&s.prefs, drive) else {return};
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(changes) = &mut s.live_changes {
            changes.push(LiveRecent(drive == Drive::B, item.clone()));
        }
        if let Some(item) = item {
            s.prefs.remember(key, item);
        } else {
            s.prefs.recent.remove(&key);
        }
        persist(&mut s);
    }
}

pub fn is_image(path: &Path) -> bool {
    path.ancestors().any(|part| {
        part.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "d64"
                    | "d71"
                    | "d81"
                    | "d80"
                    | "d82"
                    | "g64"
                    | "g71"
                    | "g81"
                    | "t64"
                    | "dnp"
                    | "nib"
                    | "tcrt"
                    | "d1m"
                    | "d2m"
                    | "d4m"
            )
        })
    })
}

pub fn check_file(path: &Path, destructive: bool) -> Result<(), String> {
    let raw = remote::d64_parts(path)
        .or_else(|| monkey_commander_domain::paths::tapecart_parts(path))
        .map(|(image, _)| image);
    let path = raw.as_deref().unwrap_or(path);
    if let Some(client) = remote::split(path).and_then(|(site, _)| crate::ftp::ultimate_client(&site)) {
        return client.check_device(is_image(path), destructive, false);
    }
    STATE
        .lock()
        .unwrap()
        .prefs
        .check(is_image(path), None, destructive, false)
}

// Run only on the file worker. Protecting an image also covers recycling
// or removing an entire folder containing it, before any child is removed.
pub(crate) fn check_removal(path: &Path) -> Result<(), String> {
    check_file(path, true)?;
    if mode() != Mode::Images {
        return Ok(());
    }
    if remote::is_remote(path) {
        if crate::net::resolve(path)
            .and_then(|n| n.lstat())
            .map_err(|e| e.to_string())?
            .is_some_and(|s| s.is_dir)
        {
            return Err("Safe Mode · Cannot verify the contents of a remote folder. Select individual files.".into());
        }
        return Ok(());
    }
    let mut pending = vec![path.to_owned()];
    while let Some(item) = pending.pop() {
        if is_image(&item) {
            return Err(format!(
                "Safe Mode · Protected disk image in this selection: {}",
                item.display()
            ));
        }
        let meta = fs::symlink_metadata(&item).map_err(|e| e.to_string())?;
        if meta.is_dir() && !crate::stdfs::is_link(&meta) {
            for entry in fs::read_dir(item).map_err(|e| e.to_string())? {
                pending.push(entry.map_err(|e| e.to_string())?.path());
            }
        }
    }
    Ok(())
}

pub fn check_operation(spec: &OpSpec) -> Result<(), String> {
    use OpSpec::*;
    let check = |paths: &[PathBuf]| paths.iter().try_for_each(|p| check_file(p, true));
    match spec {
        Copy {
            dest, overwrite, ..
        }
        | Unzip {
            dest, overwrite, ..
        } => check_file(dest, *overwrite),
        Move {
            sources,
            dest,
            overwrite,
        } => {
            check(sources)?;
            check_file(dest, *overwrite)
        }
        MoveBack { pairs } => pairs.iter().try_for_each(|(a, b)| {
            check_file(a, true)?;
            check_file(b, true)
        }),
        Pack { dest, .. } => check_file(dest, false),
        ConvertImages { sources, dest, .. } => match dest {
            Some(d) => check_file(d, false),
            None => sources.iter().try_for_each(|s| check_file(s, false)),
        },
        Delete { sources } | Recycle { sources } => check(sources),
        Restore { items } => items.iter().try_for_each(|item| check_file(&item.original, true)),
        SaveArchiveEdit { member, .. } => check_file(member, true),
        CreateArchiveFile { parent, .. } | CreateArchiveFolder { parent, .. } => {
            check_file(parent, true)
        }
        RenameArchiveMember { archive, .. }
        | DeleteArchiveMembers { archive, .. }
        | MoveArchiveMembers { archive, .. } => check_file(archive, true),
        UpdateArchive { dest, .. } | ImportDiskImage { dest, .. } => check_file(dest, true),
    }
}
