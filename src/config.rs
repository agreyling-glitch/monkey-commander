//! Persistent settings stored as a plain text file in the user's config folder.

use crate::icons::Glyph;
use crate::theme::{Appearance, ColorPreset, ThemeMode};
use monkey_commander_domain::lang::Lang;
use monkey_commander_infra::duplicates::{ARCHIVE_DIR, validate_archive_name};
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_SERVER_SPLIT: f32 = 0.34;

mod storage;
pub(crate) use storage::has_password;
mod quick;
pub use quick::QuickCommand;
pub use monkey_commander_infra::ultimate::audio::Playback;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    /// Empty path means the virtual "Этот компьютер" view.
    pub path: PathBuf,
    pub glyph: Glyph,
    /// Custom icon (see `iconsrc`); when set it replaces `glyph`.
    pub icon: Option<String>,
    /// Colour for the built-in glyph; `None` = theme default.
    pub color: Option<[u8; 3]>,
}

impl Place {
    pub fn new(name: impl Into<String>, path: PathBuf, glyph: Glyph) -> Place {
        Place { name: name.into(), path, glyph, icon: None, color: None }
    }
}

fn color_to_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn color_from_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub const COLUMN_COUNT: usize = 8;

/// Column ids: name, modified, size, type, created, accessed, extension, attributes. Name is always visible.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnLayout {
    pub order: [usize; COLUMN_COUNT],
    pub visible: [bool; COLUMN_COUNT],
}

impl Default for ColumnLayout {
    fn default() -> Self {
        Self { order: std::array::from_fn(|id| id), visible: [true, true, true, true, false, false, false, false] }
    }
}

impl ColumnLayout {
    /// Insert the dragged column at a boundary in the original order.
    pub fn move_column(&mut self, from: usize, boundary: usize) {
        if from >= COLUMN_COUNT || boundary > COLUMN_COUNT { return; }
        let to = if boundary > from { boundary - 1 } else { boundary };
        if to > from { self.order[from..=to].rotate_left(1); }
        else if to < from { self.order[to..=from].rotate_right(1); }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum JoystickSource {
    #[default]
    Off,
    Keys,
    Pad(usize),
    Mouse(u8), // 1351 sensitivity, 1–10
}

impl JoystickSource {
    // Imported profiles keep their original bindings, even on a PC where the
    // input backend isn't available. Only offer sources that can be assigned.
    pub(crate) fn assignable(self) -> bool {
        cfg!(windows) || !matches!(self, Self::Pad(_))
    }

    fn parse(value: &str) -> Self {
        match value {
            "keys" => Self::Keys,
            s if s.starts_with("mouse:") => s[6..].parse::<u8>().ok()
                .filter(|x| (1..=10).contains(x)).map(Self::Mouse).unwrap_or(Self::Off),
            "xinput1" => Self::Pad(0),
            "xinput2" => Self::Pad(1),
            "xinput3" => Self::Pad(2),
            "xinput4" => Self::Pad(3),
            _ => Self::Off,
        }
    }

    fn name(self) -> String {
        match self {
            Self::Mouse(speed) => return format!("mouse:{speed}"),
            Self::Keys => "keys",
            Self::Pad(i) => ["xinput1", "xinput2", "xinput3", "xinput4"].get(i).copied().unwrap_or("off"),
            Self::Off => "off",
        }.to_owned()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveCapture {
    pub lossless_audio: bool,
    pub recording: monkey_commander_infra::ultimate::recording::Options,
    pub folder: Option<PathBuf>,
    pub enabled: bool,
}

pub mod palette;
pub mod monitors;
pub(crate) mod live_profiles;
use palette::ColourPalette;
use monkey_commander_infra::ultimate::recording::{Crt, Mask};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LivePicture {
    pub monitor_frame: bool,
    pub vintage: monitors::Vintage,
    pub hide_border: bool,
    pub sharp_bilinear: bool,
    pub crt: bool,
    pub effects: Crt,
    pub saved_monitor: Option<monitors::Look>,
    pub scanlines: i32,
    pub palette: ColourPalette,
    pub custom_palette: Option<monkey_commander_infra::ultimate::video::Palette>,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
}

impl Default for LivePicture {
    fn default() -> Self {
        Self { monitor_frame: true, vintage: Default::default(), hide_border: false, sharp_bilinear: false, crt: false, effects: Crt::default(), saved_monitor: None, scanlines: 0, palette: ColourPalette::Default, custom_palette: None, brightness: 0, contrast: 100, saturation: 100 }
    }
}

impl LivePicture {
    pub fn uses_shader(self) -> bool {
        self.sharp_bilinear || self.crt || self.scanlines > 0 || self.brightness != 0 || self.contrast != 100 || self.saturation != 100
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub show_hidden: bool,
    pub associated_icons: bool,
    pub dual: bool,
    /// Left pane's share of the available width, excluding the divider.
    pub pane_split: f32,
    pub server_split: f32,
    pub regex: bool,
    pub case_sensitive: bool,
    pub show_drives: bool,
    pub sidebar_labels: bool,
    /// External text editor command for F4; empty = system default.
    pub editor: String,
    /// Child folder used when archiving extra copies from a duplicate scan.
    pub duplicate_folder_name: String,
    pub places: Vec<Place>,
    /// Recent masks and texts of the file search (Alt+F7), newest first.
    pub find_masks: Vec<String>,
    pub find_texts: Vec<String>,
    /// Widths by column id minus one; «Имя» takes the rest.
    pub col_widths: [[f32; COLUMN_COUNT - 1]; 2],
    pub columns: [ColumnLayout; 2],
    /// Recent name masks of the group rename (Ctrl+M), newest first.
    pub assembly_searches: Vec<(String, String)>,
    pub assembly_favourites: Vec<monkey_commander_infra::assembly64::Release>,
    pub rename_masks: Vec<String>,
    /// Reopen the tabs of the last session on start.
    pub restore_session: bool,
    /// Icon in the notification area (system tray).
    pub tray_icon: bool,
    /// Closing the window hides it to the tray instead of quitting.
    pub close_to_tray: bool,
    /// Allow several Monkey Commander windows; otherwise a new launch brings up the running one.
    pub multi_instance: bool,
    /// Interface language.
    pub language: Lang,
    /// Open tabs at the last exit.
    pub session: Session,
    /// Saved server connections (SMB / SFTP / FTP / FTPS). Passwords are never stored here —
    /// see `save_password`.
    pub connections: Vec<Connection>,
    /// Keyboard shortcuts changed by the user: command id → "Ctrl+R, F5"
    /// (empty — no keys). Commands not listed keep their defaults.
    pub hotkeys: std::collections::BTreeMap<String, String>,
    /// Font, corner rounding and colour theme.
    pub appearance: Appearance,
    pub live_capture: LiveCapture,
    pub backup_folder: Option<PathBuf>,
    pub(crate) live_profiles: live_profiles::Profiles,
    pub live_audio: Playback,
    pub quick_commands: Vec<QuickCommand>,
    pub quick_drawer_height: Option<f32>,
    pub disk_sets: Vec<SavedDiskSet>,
    pub live_picture: LivePicture,
    pub temporary_images: std::collections::BTreeSet<String>,
    pub writable_images: std::collections::BTreeSet<String>,
    pub live_joysticks: [JoystickSource; 2],
    disk: storage::DiskState,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedDiskSet {
    pub device: String,
    pub name: String,
    pub drive_b: bool,
    pub images: Vec<String>,
    pub active: Option<usize>,
}

/// A saved server connection.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Connection {
    /// Shown in the list; empty — the address is shown.
    pub name: String,
    /// Canonical connection address, including the account and share for SMB.
    pub url: String,
    /// Log in with this key (SFTP); empty — with a password.
    pub key_file: String,
    /// Remember the password or key passphrase in the operating system's credential store.
    pub save_password: bool,
    /// An explicitly configured Ultimate uses FTP for files and HTTP for device controls.
    pub ultimate_http_port: Option<u16>,
    /// Display-only sRGB colour. None lets the app choose a device accent.
    pub ultimate_accent: Option<[u8; 3]>,
    /// URL holds Ethernet when present, otherwise the sole Wi-Fi endpoint.
    pub ultimate_wifi: String,
    pub wake_mac: String,
    pub prefer_wifi: bool,
    pub disable_fallback: bool,
}

impl Connection {
    pub fn title(&self) -> &str {
        if self.name.trim().is_empty() { &self.url } else { &self.name }
    }

    pub fn same_profile(&self, other: &Self) -> bool {
        self.url == other.url && self.ultimate_http_port == other.ultimate_http_port && self.ultimate_wifi == other.ultimate_wifi
    }

    /// An Ultimate password belongs to the configured FTP and HTTP endpoints.
    /// Linux stores each SFTP key's passphrase separately from the account password.
    pub fn credential_target(&self) -> std::borrow::Cow<'_, str> {
        match self.ultimate_http_port {
            Some(port) if !self.ultimate_wifi.is_empty() =>
                format!("ultimate:{port}:{}|wifi={}", self.url, self.ultimate_wifi).into(),
            Some(port) => format!("ultimate:{port}:{}", self.url).into(),
            #[cfg(target_os = "linux")]
            None if !self.key_file.is_empty()
                && self.url.split_once("://").is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("sftp")) => {
                use sha2::{Digest, Sha256};
                // Match the exact saved path without exposing it in the keyring attributes.
                let digest = Sha256::digest(self.key_file.as_bytes());
                format!("sftp-key:{digest:x}:{}", self.url).into()
            }
            None => self.url.as_str().into(),
        }
    }
}

/// Open tabs of both panes, restored on the next start.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Session {
    /// Folders of the tabs of the left and right pane (empty path = «Этот компьютер»).
    pub tabs: [Vec<PathBuf>; 2],
    /// Current tab of each pane.
    pub cur: [usize; 2],
    /// Active pane.
    pub active: usize,
}

pub const DEFAULT_COL_WIDTHS: [f32; COLUMN_COUNT - 1] = [170.0, 100.0, 150.0, 170.0, 170.0, 100.0, 110.0];
pub const MIN_COL_WIDTH: f32 = 64.0;

/// Keep at most this many entries in each search history list.
pub const HISTORY_LEN: usize = 15;

/// Move `item` to the front of a history list.
pub fn remember(list: &mut Vec<String>, item: &str) {
    let item = item.trim();
    if item.is_empty() {
        return;
    }
    list.retain(|s| s != item);
    list.insert(0, item.to_string());
    list.truncate(HISTORY_LEN);
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn home() -> PathBuf {
    home_dir()
}

fn known_folder(home: &PathBuf, name: &str) -> Option<PathBuf> {
    [home.join(name), home.join("OneDrive").join(name)].into_iter().find(|p| p.is_dir())
}

/// Standard favourites: (path, Russian name, English name, glyph).
fn standard_places() -> Vec<(PathBuf, &'static str, &'static str, Glyph)> {
    let home = home_dir();
    let mut places = Vec::new();
    if cfg!(windows) {
        places.push((PathBuf::new(), "Этот компьютер", "This PC", Glyph::Desktop));
    }
    places.push((home.clone(), "Домашняя папка", "Home folder", Glyph::Home));
    for (dir, ru, en, glyph) in [
        ("Desktop", "Рабочий стол", "Desktop", Glyph::Columns),
        ("Documents", "Документы", "Documents", Glyph::Document),
        ("Downloads", "Загрузки", "Downloads", Glyph::Download),
        ("Pictures", "Изображения", "Pictures", Glyph::Image),
        ("Music", "Музыка", "Music", Glyph::Music),
        ("Videos", "Видео", "Videos", Glyph::Video),
    ] {
        if let Some(path) = known_folder(&home, dir) {
            places.push((path, ru, en, glyph));
        }
    }
    places
}

fn pick(ru: &'static str, en: &'static str) -> &'static str {
    if monkey_commander_domain::lang::is_en() { en } else { ru }
}

pub fn default_places() -> Vec<Place> {
    standard_places().into_iter().map(|(path, ru, en, glyph)| Place::new(pick(ru, en), path, glyph)).collect()
}

/// After a language switch: standard favourites that still have their default
/// name get it in the current language; names the user changed stay.
pub fn relabel_standard_places(places: &mut [Place]) {
    let std = standard_places();
    for pl in places {
        if let Some((_, ru, en, _)) = std.iter().find(|(path, ru, en, _)| pl.path == *path && (pl.name == *ru || pl.name == *en)) {
            pl.name = pick(ru, en).to_string();
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show_hidden: false,
            associated_icons: false,
            dual: true,
            pane_split: 0.5,
            server_split: DEFAULT_SERVER_SPLIT,
            regex: false,
            case_sensitive: false,
            show_drives: true,
            sidebar_labels: false,
            editor: String::new(),
            duplicate_folder_name: ARCHIVE_DIR.to_owned(),
            places: default_places(),
            find_masks: Vec::new(),
            find_texts: Vec::new(),
            col_widths: [DEFAULT_COL_WIDTHS; 2],
            columns: std::array::from_fn(|_| ColumnLayout::default()),
            assembly_searches: Vec::new(),
            assembly_favourites: Vec::new(),
            rename_masks: Vec::new(),
            restore_session: true,
            tray_icon: true,
            close_to_tray: false,
            multi_instance: false,
            language: system_language(),
            session: Session::default(),
            connections: Vec::new(),
            hotkeys: Default::default(),
            appearance: Appearance::default(),
            live_capture: LiveCapture::default(),
            backup_folder: None,
            live_profiles: Default::default(),
            live_audio: Playback::default(),
            quick_commands: quick::presets(),
            quick_drawer_height: None,
            disk_sets: Vec::new(),
            live_picture: LivePicture::default(),
            temporary_images: Default::default(),
            writable_images: Default::default(),
            live_joysticks: Default::default(),
            disk: Default::default(),
        }
    }
}

/// Language of the Windows user interface (or `LANG` elsewhere): Russian for a
/// Russian system, English for any other.
pub fn system_language() -> Lang {
    #[cfg(windows)]
    let ru = {
        // LANG_RUSSIAN in the low 10 bits of the UI language id
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        id & 0x3ff == 0x19
    };
    #[cfg(not(windows))]
    let ru = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .is_some_and(|v| v.starts_with("ru"));
    if ru { Lang::Ru } else { Lang::En }
}

pub(crate) fn config_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

fn config_path(root: &Path) -> PathBuf {
    root.join("Monkey Commander").join("settings.txt")
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

impl Settings {
    #[cfg(test)]
    fn from_text(text: &str) -> Self {
        Self::parse_text(text).0
    }

    /// The second result distinguishes a recognized settings file from unrelated text.
    fn parse_text(text: &str) -> (Self, bool) {
        let mut s = Settings::default();
        let mut places = Vec::new();
        let mut saw_places = false;
        let mut old_quick_presets = true;
        let mut recognized = false;
        let mut lines = text.trim_start_matches('\u{feff}').lines().peekable();
        while let Some(line) = lines.next() {
            let parts: Vec<&str> = line.split('\t').collect();
            let flag = |v: &str| v == "1";
            match parts.as_slice() {
                ["show_hidden", v] => s.show_hidden = flag(v),
                ["live_device", value] => s.live_profiles.read(value),
                ["quick_drawer_height", value] => {
                    s.quick_drawer_height = value.parse::<f32>().ok().filter(|h| h.is_finite() && *h > 0.);
                }
                ["quick_presets_version", _] => old_quick_presets = false,
                ["quick_commands", value] => {
                    if let Ok(commands) = serde_json::from_str(value) {
                        s.quick_commands = commands;
                    }
                }
                ["disk_sets", value] => s.disk_sets = serde_json::from_str(value).unwrap_or_default(),
                ["associated_icons", v] => s.associated_icons = flag(v),
                ["dual", v] => s.dual = flag(v),
                ["pane_split", v] => {
                    if let Ok(ratio) = v.parse::<f32>() && ratio > 0.0 && ratio < 1.0 {
                        s.pane_split = ratio;
                    }
                }
                ["server_split", v] => {
                    if let Ok(ratio) = v.parse::<f32>() && ratio > 0.0 && ratio < 1.0 {
                        s.server_split = ratio;
                    }
                }
                ["regex", v] => s.regex = flag(v),
                ["case_sensitive", v] => s.case_sensitive = flag(v),
                ["show_drives", v] => s.show_drives = flag(v),
                ["sidebar_labels", v] => s.sidebar_labels = flag(v),
                ["editor", v] => s.editor = unesc(v),
                ["duplicate_folder_name", v] if validate_archive_name(v).is_ok() => {
                    s.duplicate_folder_name = (*v).to_owned();
                }
                ["restore_session", v] => s.restore_session = flag(v),
                ["tray_icon", v] => s.tray_icon = flag(v),
                ["close_to_tray", v] => s.close_to_tray = flag(v),
                ["temporary_image", key] => { s.temporary_images.insert(unesc(key)); }
                ["writable_image", key] => { s.writable_images.insert(unesc(key)); }
                ["live_joysticks", first, second] => {
                    let a = JoystickSource::parse(first);
                    let b = JoystickSource::parse(second);
                    s.live_joysticks = [a, if a == b || matches!(b, JoystickSource::Mouse(_)) { JoystickSource::Off } else { b }];
                }
                ["live_monitor_frame", "0"] => s.live_picture.monitor_frame = false,
                ["backup_folder", path] if !path.is_empty() => s.backup_folder = Some(unesc(path).into()),
                ["live_capture", enabled, path] if !path.is_empty() => {
                    s.live_capture.enabled = flag(enabled);
                    s.live_capture.folder = Some(unesc(path).into());
                }
                ["live_audio", volume, balance, mono, swap, muted] => {
                    s.live_audio = Playback {
                        volume: volume.parse::<u8>().unwrap_or(100).min(100),
                        balance: balance.parse::<i8>().unwrap_or(0).clamp(-100, 100),
                        mono: flag(mono), swap: flag(swap), muted: flag(muted),
                    };
                }
                ["live_recording", displayed, heard, height] => {
                    use monkey_commander_infra::ultimate::recording::{Options, Resolution};
                    let resolution = Resolution::ALL.into_iter().find(|r|
                        r.size().is_some_and(|size| Some(size[1]) == height.parse().ok())).unwrap_or_default();
                    s.live_capture.recording = Options { displayed: flag(displayed), heard: flag(heard), resolution };
                }
                ["live_lossless_audio", v] => s.live_capture.lossless_audio = flag(v),
                ["live_hide_border", v] => s.live_picture.hide_border = flag(v),
                ["live_monitor_frame", "1" | "cyberpunk" | "vintage"] => s.live_picture.monitor_frame = true,
                ["live_palette", key, hex] => {
                    s.live_picture.custom_palette = palette::decode(hex);
                    s.live_picture.palette = ColourPalette::ALL.into_iter()
                        .find(|p| p.key() == *key && (*p != ColourPalette::Custom || s.live_picture.custom_palette.is_some()))
                        .unwrap_or_default();
                }
                ["live_vintage", value] => {
                    s.live_picture.vintage = serde_json::from_str(value).unwrap_or_default();
                }
                ["live_signal", value] => {
                    s.live_picture.effects.signal = serde_json::from_str::<monkey_commander_infra::ultimate::recording::Signal>(value)
                        .ok().filter(|s| s.valid()).unwrap_or_default();
                }
                ["live_custom_monitor", value] => {
                    s.live_picture.saved_monitor = serde_json::from_str::<monitors::Look>(value)
                        .ok().filter(|m| m.valid());
                }
                ["live_crt", curve, glow, shade, mask, pattern, beam, extra @ ..] => {
                    let percent = |v: &str, default| v.parse::<i32>().unwrap_or(default).clamp(0, 100);
                    s.live_picture.effects = Crt {
                        curvature: percent(curve, 0), bloom: percent(glow, 0),
                        vignette: percent(shade, 0), mask: percent(mask, 8),
                        pattern: match *pattern {
                            "1" => Mask::Shadow,
                            "2" => Mask::Slot,
                            _ => Mask::Grille,
                        },
                        size: extra.first().and_then(|v| v.parse::<i32>().ok()).unwrap_or(1).clamp(1, 4),
                        beam: percent(beam, 0),
                        signal: s.live_picture.effects.signal,
                    };
                }
                ["live_picture", sharp, crt, brightness, contrast, saturation, extra @ ..] => {
                    s.live_picture = LivePicture {
                        sharp_bilinear: flag(sharp),
                        crt: flag(crt),
                        // Before the slider, CRT included a fixed 23% scanline effect.
                        scanlines: extra.first().and_then(|v| v.parse::<i32>().ok())
                            .unwrap_or(if flag(crt) { 23 } else { 0 }).clamp(0, 100),
                        brightness: brightness.parse::<i32>().unwrap_or(0).clamp(-100, 100),
                        contrast: contrast.parse::<i32>().unwrap_or(100).clamp(0, 200),
                        saturation: saturation.parse::<i32>().unwrap_or(100).clamp(0, 200),
                        ..s.live_picture
                    };
                }
                ["multi_instance", v] => s.multi_instance = flag(v),
                ["hotkey", id, keys] => {
                    s.hotkeys.insert(unesc(id), unesc(keys));
                }
                ["hotkey", id] => {
                    s.hotkeys.insert(unesc(id), String::new());
                }
                ["language", v] => s.language = Lang::from_key(v).unwrap_or(s.language),
                ["font", v] if !v.is_empty() => s.appearance.font = unesc(v),
                ["rounding", v] => s.appearance.rounding = v.parse::<u8>().map_or(100, |r| r.min(100)),
                ["theme", v] => s.appearance.theme = ThemeMode::from_key(v).unwrap_or_default(),
                ["preset_light", v] => s.appearance.light_preset = ColorPreset::from_key(v).unwrap_or_default(),
                ["preset_dark", v] => s.appearance.dark_preset = ColorPreset::from_key(v).unwrap_or_default(),
                ["assembly_search", name, query] if !query.is_empty() => {
                    s.assembly_searches.push((unesc(name), unesc(query)));
                }
                ["assembly64", v] => {
                    if let Some(release) = monkey_commander_infra::assembly64::Release::decode(&unesc(v)) {
                        s.assembly_favourites.push(release);
                    }
                }
                ["rename_mask", v] if s.rename_masks.len() < HISTORY_LEN => s.rename_masks.push(unesc(v)),
                ["session_active", v] => s.session.active = usize::from(*v == "1"),
                [key @ ("session_tab_left" | "session_tab_right"), v] => {
                    let pane = usize::from(*key == "session_tab_right");
                    s.session.tabs[pane].push(PathBuf::from(unesc(v)));
                }
                [key @ ("session_cur_left" | "session_cur_right"), v] => {
                    let pane = usize::from(*key == "session_cur_right");
                    s.session.cur[pane] = v.parse().unwrap_or(0);
                }
                [key @ ("columns_left" | "columns_right"), order, visible] => {
                    let pane = usize::from(*key == "columns_right");
                    if let Ok(ids) = order.split(',').map(str::parse::<usize>).collect::<Result<Vec<_>, _>>() {
                        if [4, COLUMN_COUNT].contains(&ids.len()) && (0..ids.len()).all(|id| ids.contains(&id)) {
                            s.columns[pane].order[..ids.len()].copy_from_slice(&ids);
                        }
                    }
                    if [4, COLUMN_COUNT].contains(&visible.len()) && visible.bytes().all(|b| b == b'0' || b == b'1') {
                        for (id, value) in visible.bytes().enumerate() {
                            s.columns[pane].visible[id] = id == 0 || value == b'1';
                        }
                    }
                }
                ["places"] => saw_places = true,
                ["col_widths", a, b, c] => {
                    for (i, v) in [a, b, c].into_iter().enumerate() {
                        if let Ok(w) = v.parse::<f32>() {
                            if w.is_finite() {
                                for widths in &mut s.col_widths {
                                    widths[i] = w.clamp(MIN_COL_WIDTH, 2000.0);
                                }
                            }
                        }
                    }
                }
                [key @ ("col_widths_left" | "col_widths_right"), values @ ..] => {
                    let pane = usize::from(*key == "col_widths_right");
                    for (i, v) in values.iter().take(COLUMN_COUNT - 1).enumerate() {
                        if let Ok(w) = v.parse::<f32>() {
                            if w.is_finite() {
                                s.col_widths[pane][i] = w.clamp(MIN_COL_WIDTH, 2000.0);
                            }
                        }
                    }
                }
                ["connection", name, url, key, save, extras @ ..] => {
                    let ultimate_http_port = match extras {
                        [] => None,
                        [port] | [port, _, "0" | "1", "0" | "1"] | [port, _, "0" | "1", "0" | "1", _] if url.starts_with("ftp://") => match port.parse::<u16>() {
                            Ok(port) if port > 0 => Some(port),
                            _ => continue,
                        },
                        _ => continue,
                    };
                    // Older readers only accept specific connection field counts. Keep
                    // their row intact and associate the optional colour with it by adjacency.
                    let ultimate_accent = if ultimate_http_port.is_some() {
                        lines.next_if(|line| line.starts_with("ultimate_accent\t"))
                            .and_then(|line| line.strip_prefix("ultimate_accent\t"))
                            .and_then(color_from_hex)
                    } else {
                        None
                    };
                    s.connections.push(Connection {
                        name: unesc(name), url: unesc(url), key_file: unesc(key),
                        save_password: *save == "1", ultimate_http_port, ultimate_accent,
                        ultimate_wifi: extras.get(1).map(|s| unesc(s)).unwrap_or_default(),
                        wake_mac: extras.get(4).map(|s| unesc(s)).unwrap_or_default(),
                        prefer_wifi: extras.get(2) == Some(&"1"),
                        disable_fallback: extras.get(3) == Some(&"1"),
                    });
                }
                ["find_mask", v] if s.find_masks.len() < HISTORY_LEN => s.find_masks.push(unesc(v)),
                ["find_text", v] if s.find_texts.len() < HISTORY_LEN => s.find_texts.push(unesc(v)),
                ["place", g, name, path, rest @ ..] => {
                    saw_places = true;
                    let mut pl = Place::new(unesc(name), PathBuf::from(unesc(path)), Glyph::from_key(g));
                    pl.icon = rest.first().map(|v| unesc(v)).filter(|v| !v.is_empty());
                    pl.color = rest.get(1).and_then(|v| color_from_hex(v));
                    places.push(pl);
                }
                _ => continue,
            }
            recognized = true;
        }
        if saw_places {
            s.places = places;
        }
        if old_quick_presets {
            quick::upgrade_waits(&mut s.quick_commands);
        }
        (s, recognized)
    }

    fn live_preferences_text(&self) -> String {
        Self::encode_live(self.live_defaults(), &self.live_capture)
    }

    fn encode_live(device: live_profiles::Preferences, capture: &LiveCapture) -> String {
        let b = |v: bool| if v { "1" } else { "0" };
        let mut out = String::new();
        let audio = device.audio;
        out.push_str(&format!("live_audio\t{}\t{}\t{}\t{}\t{}\n", audio.volume, audio.balance,
            b(audio.mono), b(audio.swap), b(audio.muted)));
        let movie = capture.recording;
        out.push_str(&format!("live_recording\t{}\t{}\t{}\n", b(movie.displayed), b(movie.heard),
            movie.resolution.size().map_or(0, |s| s[1])));
        if capture.lossless_audio { out.push_str("live_lossless_audio\t1\n"); }
        let [first, second] = device.ports;
        out.push_str(&format!("live_joysticks\t{}\t{}\n", first.name(), second.name()));
        let picture = device.picture;
        let fx = picture.effects;
        out.push_str(&format!("live_signal\t{}\n", serde_json::to_string(&fx.signal).unwrap()));
        out.push_str(&format!("live_custom_monitor\t{}\n", serde_json::to_string(&picture.saved_monitor).unwrap()));
        // Keep the six-field form at 1× so older profile backups round-trip.
        out.push_str(&format!("live_crt\t{}\t{}\t{}\t{}\t{}\t{}",
            fx.curvature, fx.bloom, fx.vignette, fx.mask, fx.pattern as u8, fx.beam));
        if fx.size != 1 { out.push_str(&format!("\t{}", fx.size)); }
        out.push('\n');
        let hex: String = picture.custom_palette.iter().flatten().flatten().map(|b| format!("{b:02x}")).collect();
        out.push_str(&format!("live_palette\t{}\t{}\n", picture.palette.key(), if hex.is_empty() { "-" } else { &hex }));
        out.push_str(&format!("live_vintage\t{}\n", serde_json::to_string(&picture.vintage).unwrap()));
        let frame = if !picture.monitor_frame { "0" } else if picture.vintage.cabinet.is_some() { "vintage" } else { "cyberpunk" };
        out.push_str(&format!("live_monitor_frame\t{frame}\n"));
        out.push_str(&format!("live_hide_border\t{}\n", b(picture.hide_border)));
        out.push_str(&format!("live_picture\t{}\t{}\t{}\t{}\t{}\t{}\n", b(picture.sharp_bilinear),
            b(picture.crt), picture.brightness, picture.contrast, picture.saturation, picture.scanlines));
        out
    }

    pub(crate) fn live_profile(&self) -> monkey_commander_infra::ultimate::configuration::Local {
        Self::profile_values(self.live_defaults(), &self.live_capture)
    }

    pub(crate) fn profile_values(device: live_profiles::Preferences, capture: &LiveCapture) -> monkey_commander_infra::ultimate::configuration::Local {
        let mut map: monkey_commander_infra::ultimate::configuration::Local = Self::encode_live(device, capture).lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(key, _)| matches!(*key, "live_audio" | "live_signal" | "live_custom_monitor" | "live_crt" | "live_picture" | "live_palette"
                | "live_vintage" | "live_monitor_frame" | "live_hide_border" | "live_recording" | "live_joysticks"))
            .map(|(k,v)| (k.to_owned(),v.to_owned())).collect();
        map.insert("live_lossless_audio".into(),(capture.lossless_audio as u8).to_string());
        map
    }

    pub(crate) fn apply_live_profile(&mut self, values: &monkey_commander_infra::ultimate::configuration::Local) -> Result<(),String> {
        let mut full = self.live_profile();
        if values.contains_key("live_monitor_frame") && !values.contains_key("live_vintage") {
            full.insert("live_vintage".into(), serde_json::to_string(&monitors::Vintage::default()).unwrap());
        }
        if values.contains_key("live_crt") && !values.contains_key("live_signal") {
            full.insert("live_signal".into(), serde_json::to_string(&monkey_commander_infra::ultimate::recording::Signal::default()).unwrap());
        }
        for (key,value) in values {
            if !full.contains_key(key) || value.contains(['\r','\n']) {
                return Err("Unsupported Live View preference.".into());
            }
            full.insert(key.clone(),value.clone());
        }
        let text = full.iter().map(|(k,v)| format!("{k}\t{v}\n")).collect::<String>();
        let decoded = Self::parse_text(&text).0;
        if decoded.live_profile()!=full { return Err("Invalid Live View preferences.".into()); }
        self.live_joysticks=decoded.live_joysticks;
        self.live_audio=decoded.live_audio;
        self.live_picture=decoded.live_picture;
        self.live_capture.recording=decoded.live_capture.recording;
        self.live_capture.lossless_audio=decoded.live_capture.lossless_audio;
        Ok(())
    }

    fn to_text(&self) -> String {
        let b = |v: bool| if v { "1" } else { "0" };
        let mut out = format!(
            "show_hidden\t{}\nassociated_icons\t{}\ndual\t{}\nregex\t{}\ncase_sensitive\t{}\nshow_drives\t{}\nsidebar_labels\t{}\neditor\t{}\nplaces\n",
            b(self.show_hidden),
            b(self.associated_icons),
            b(self.dual),
            b(self.regex),
            b(self.case_sensitive),
            b(self.show_drives),
            b(self.sidebar_labels),
            esc(&self.editor)
        );
        out.push_str(&format!("pane_split\t{}\n", self.pane_split));
        if let Some(height) = self.quick_drawer_height {
            out.push_str(&format!("quick_drawer_height\t{height}\n"));
        }
        out.push_str("quick_presets_version\t2\n");
        out.push_str(&format!("quick_commands\t{}\n", serde_json::to_string(&self.quick_commands).unwrap()));
        out.push_str(&format!("disk_sets\t{}\n", serde_json::to_string(&self.disk_sets).unwrap()));
        out.push_str(&format!("server_split\t{}\n", self.server_split));
        out.push_str(&format!("duplicate_folder_name\t{}\n", self.duplicate_folder_name));
        for (key, w) in ["col_widths_left", "col_widths_right"].iter().zip(self.col_widths) {
            out.push_str(&format!("{key}\t{}\n", w.map(|v| format!("{v:.0}")).join("\t")));
        }
        for (key, layout) in ["columns_left", "columns_right"].iter().zip(&self.columns) {
            let order = layout.order.map(|id| id.to_string()).join(",");
            let visible: String = layout.visible.iter().enumerate()
                .map(|(id, v)| if id == 0 || *v { '1' } else { '0' }).collect();
            out.push_str(&format!("{key}\t{order}\t{visible}\n"));
        }
        out.push_str(&format!(
            "restore_session	{}
tray_icon	{}
close_to_tray	{}
multi_instance	{}
language	{}
",
            b(self.restore_session),
            b(self.tray_icon),
            b(self.close_to_tray),
            b(self.multi_instance),
            self.language.key()
        ));
        out.push_str(&format!(
            "font\t{}\nrounding\t{}\ntheme\t{}\npreset_light\t{}\npreset_dark\t{}\n",
            esc(&self.appearance.font),
            self.appearance.rounding.min(100),
            self.appearance.theme.key(),
            self.appearance.light_preset.key(),
            self.appearance.dark_preset.key()
        ));
        out.push_str(&self.live_preferences_text());
        self.live_profiles.write(&mut out);
        if let Some(folder) = &self.backup_folder {
            out.push_str(&format!("backup_folder\t{}\n", esc(&folder.to_string_lossy())));
        }
        if let Some(folder) = &self.live_capture.folder {
            out.push_str(&format!("live_capture\t{}\t{}\n", b(self.live_capture.enabled), esc(&folder.to_string_lossy())));
        }
        for key in &self.temporary_images {
            out.push_str(&format!("temporary_image\t{}\n", esc(key)));
        }
        for key in &self.writable_images {
            out.push_str(&format!("writable_image\t{}\n", esc(key)));
        }
        for (name, query) in &self.assembly_searches {
            out.push_str(&format!("assembly_search\t{}\t{}\n", esc(name), esc(query)));
        }
        for release in &self.assembly_favourites {
            out.push_str(&format!("assembly64\t{}\n", esc(&release.encode())));
        }
        for m in &self.rename_masks {
            out.push_str(&format!("rename_mask	{}
", esc(m)));
        }
        out.push_str(&format!("session_active	{}
", self.session.active.min(1)));
        for (pane, key) in ["left", "right"].iter().enumerate() {
            for t in &self.session.tabs[pane] {
                out.push_str(&format!("session_tab_{key}	{}
", esc(&t.display().to_string())));
            }
            out.push_str(&format!("session_cur_{key}	{}
", self.session.cur[pane]));
        }
        for (id, keys) in &self.hotkeys {
            out.push_str(&format!("hotkey\t{}\t{}\n", esc(id), esc(keys)));
        }
        for c in &self.connections {
            out.push_str(&format!("connection\t{}\t{}\t{}\t{}", esc(&c.name), esc(&c.url), esc(&c.key_file), b(c.save_password)));
            if let Some(port) = c.ultimate_http_port {
                out.push_str(&format!("\t{port}"));
                if !c.ultimate_wifi.is_empty() || !c.wake_mac.is_empty() {
                    out.push_str(&format!("\t{}\t{}\t{}", esc(&c.ultimate_wifi), b(c.prefer_wifi), b(c.disable_fallback)));
                    if !c.wake_mac.is_empty() {
                        out.push('\t');
                        out.push_str(&esc(&c.wake_mac));
                    }
                }
            }
            out.push('\n');
            if let Some(rgb) = c.ultimate_accent.filter(|_| c.ultimate_http_port.is_some()) {
                out.push_str(&format!("ultimate_accent\t{}\n", color_to_hex(rgb)));
            }
        }
        for m in &self.find_masks {
            out.push_str(&format!("find_mask\t{}\n", esc(m)));
        }
        for t in &self.find_texts {
            out.push_str(&format!("find_text\t{}\n", esc(t)));
        }
        for p in &self.places {
            out.push_str(&format!(
                "place\t{}\t{}\t{}\t{}\t{}\n",
                p.glyph.key(),
                esc(&p.name),
                esc(&p.path.display().to_string()),
                esc(p.icon.as_deref().unwrap_or("")),
                p.color.map(color_to_hex).unwrap_or_default()
            ));
        }
        out
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_drawer_height_round_trips() {
        let mut settings = Settings::default();
        settings.quick_drawer_height = Some(387.);
        assert_eq!(Settings::from_text(&settings.to_text()).quick_drawer_height, Some(387.));
        for text in ["", "quick_drawer_height\tNaN\n", "quick_drawer_height\t-20\n"] {
            assert_eq!(Settings::from_text(text).quick_drawer_height, None);
        }
    }

    #[test]
    fn disk_sets_round_trip_and_older_settings_start_empty() {
        let mut s=Settings::default();
        s.disk_sets.push(SavedDiskSet{device:"wifi:01".into(),name:"Demo 1337".into(),drive_b:true,
            images:vec!["/USB1/side 1.d64".into(),"/USB1/side 2.d64".into()],active:Some(1)});
        assert_eq!(Settings::from_text(&s.to_text()).disk_sets,s.disk_sets);
        assert!(Settings::from_text("").disk_sets.is_empty());
    }

    #[test]
    fn pane_split_round_trips_and_defaults_to_equal_widths() {
        let settings = Settings { server_split: 0.39, pane_split: 0.617, ..Settings::default() };
        assert_eq!(Settings::from_text(&settings.to_text()).server_split, 0.39);
        assert_eq!(Settings::from_text("server_split\tNaN\n").server_split, DEFAULT_SERVER_SPLIT);
        assert_eq!(Settings::from_text(&settings.to_text()).pane_split, settings.pane_split);
        assert_eq!(Settings::from_text("dual\t1\n").pane_split, 0.5);
        for value in ["0", "1", "-1", "NaN", "inf", "bad"] {
            assert_eq!(Settings::from_text(&format!("pane_split\t{value}\n")).pane_split, 0.5);
        }
    }

    #[test]
    fn duplicate_folder_setting_round_trips_and_defaults_for_old_or_invalid_settings() {
        assert_eq!(Settings::from_text("dual\t1\n").duplicate_folder_name, "Duplicates");
        let settings = Settings { duplicate_folder_name: "Дубли фото 📷".into(), ..Settings::default() };
        assert_eq!(Settings::from_text(&settings.to_text()).duplicate_folder_name, settings.duplicate_folder_name);
        for invalid in ["", "../Photos", r"C:\Photos", "CON.txt", ".dupeharbor-journal"] {
            let text = format!("duplicate_folder_name\t{invalid}\n");
            assert_eq!(Settings::from_text(&text).duplicate_folder_name, "Duplicates", "{invalid}");
        }
    }

    #[test]
    fn reads_legacy_preferences_until_monkey_commander_has_its_own_settings() {
        let root = std::env::temp_dir().join(format!("monkey-commander-settings-migration-{}", std::process::id()));
        let old = root.join("Quokka").join("settings.txt");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "multi_instance\t1\nconnection\tOffice\tsftp://test@host\t\t1\n").unwrap();
        let imported = Settings::load_from(&root);
        assert!(imported.multi_instance);
        assert_eq!(imported.connections[0].name, "Office");
        assert!(!imported.connections[0].save_password);

        let new = config_path(&root);
        fs::create_dir_all(new.parent().unwrap()).unwrap();
        fs::write(&new, "multi_instance\t0\n").unwrap();
        let current = Settings::load_from(&root);
        assert!(!current.multi_instance && current.connections.is_empty());
        for path in [old, new] {
            fs::remove_file(&path).unwrap();
            fs::remove_dir(path.parent().unwrap()).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn hotkeys_round_trip() {
        let mut s = Settings::default();
        s.hotkeys.insert("copy".into(), "F3, Ctrl+Shift+C".into());
        s.hotkeys.insert("view".into(), String::new());
        assert_eq!(Settings::from_text(&s.to_text()).hotkeys, s.hotkeys);
    }

    #[test]
    fn disk_write_preferences_round_trip_by_target_and_path() {
        let mut settings = Settings::default();
        assert!(settings.writable_images.is_empty());
        settings.writable_images.insert("ultimate:80/sd/geos boot.d64".into());
        settings.temporary_images.insert("ultimate:80/sd/demo.d64".into());
        let restored = Settings::from_text(&settings.to_text());
        assert_eq!(restored.writable_images, settings.writable_images);
        assert_eq!(restored.temporary_images, settings.temporary_images);
        assert!(!restored.writable_images.contains("other:80/sd/geos boot.d64"));
    }

    #[test]
    fn joystick_ports_round_trip_and_invalid_assignments_are_disabled() {
        use JoystickSource::*;
        let mut settings = Settings::default();
        assert_eq!(Settings::from_text("").live_joysticks, [Off, Off]);
        for ports in [[Mouse(7), Pad(0)], [Keys, Pad(3)], [Pad(0), Off], [Pad(1), Pad(2)], [Off, Off]] {
            settings.live_joysticks = ports;
            assert_eq!(Settings::from_text(&settings.to_text()).live_joysticks, ports);
        }
        assert_eq!(Settings::from_text("live_joysticks\tmouse:11\tmouse:5\n").live_joysticks, [Off, Off]);
        assert_eq!(Settings::from_text("live_joysticks\txinput5\tkeys\n").live_joysticks, [Off, Keys]);
        assert_eq!(Settings::from_text("live_joysticks\txinput1\txinput1\n").live_joysticks, [Pad(0), Off]);
    }

    #[test]
    fn password_and_ultimate_credential_targets_keep_their_existing_names() {
        let mut profile = Connection { url: "sftp://Bob@host:2222".into(), ..Default::default() };
        assert_eq!(profile.credential_target(), "sftp://Bob@host:2222");
        profile.key_file = "/home/bob/.ssh/id_ed25519".into();
        #[cfg(windows)]
        assert_eq!(profile.credential_target(), "sftp://Bob@host:2222");
        profile.url = "ftp://guest@wired".into();
        assert_eq!(profile.credential_target(), "ftp://guest@wired");
        profile.ultimate_http_port = Some(8080);
        assert_eq!(profile.credential_target(), "ultimate:8080:ftp://guest@wired");
        profile.ultimate_wifi = "wireless".into();
        assert_eq!(profile.credential_target(), "ultimate:8080:ftp://guest@wired|wifi=wireless");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sftp_passphrases_are_scoped_to_the_account_and_exact_key_path() {
        let mut profile = Connection {
            url: "sftp://Bob@host:2222".into(),
            key_file: "/home/bob/.ssh/Office clé".into(),
            ..Default::default()
        };
        let target = profile.credential_target().into_owned();
        assert!(!target.contains("Office clé"));
        profile.name = "Office".into();
        assert_eq!(profile.credential_target(), target);
        profile.key_file = "/home/bob/.ssh/office clé".into();
        assert_ne!(profile.credential_target(), target);
        profile.key_file = "/home/bob/.ssh/Office clé".into();
        profile.url = "sftp://bob@host:2222".into();
        assert_ne!(profile.credential_target(), target);
        profile.url = "sftp://Bob@host:2222".into();
        profile.key_file.clear();
        assert_ne!(profile.credential_target(), target);
    }

    #[test]
    fn ultimate_accents_are_optional_and_do_not_change_connection_identity() {
        let original = "connection\tDesk\tftp://anonymous@wired\t\t0\t80\twifi\t1\t1\n";
        let saved = Settings::from_text(original).connections.pop().unwrap();
        assert_eq!(saved.ultimate_accent, None);
        let mut display = saved.clone();
        display.ultimate_accent = Some([29, 255, 13]);
        assert!(saved.same_profile(&display));
        assert_eq!(saved.credential_target(), display.credential_target());
        let mut settings = Settings::default();
        settings.connections.push(display);
        let text = settings.to_text();
        assert!(text.contains(&format!("{original}ultimate_accent\t#1dff0d\n")));
        assert_eq!(Settings::from_text(&text).connections, settings.connections);
        let broken = format!("{original}ultimate_accent\t#gggggg\nconnection\tFTP\tftp://user@host\t\t0\nultimate_accent\t#aa0000\n{original}");
        let restored = Settings::from_text(&broken);
        assert_eq!(restored.connections.len(), 3);
        assert!(restored.connections.iter().all(|c| c.ultimate_accent.is_none()));
    }

    #[test]
    fn connections_round_trip() {
        let mut s = Settings::default();
        s.connections = vec![
            Connection { name: "Сайт\tпрод".into(), url: "sftp://bob@host:2222".into(), key_file: r"C:\keys\id ed".into(), ..Default::default() },
            Connection { url: "ftps://root@h".into(), save_password: true, ..Default::default() },
            Connection { name: "C64".into(), url: "ftp://anonymous@ultimate".into(), ultimate_http_port: Some(8080), ultimate_wifi: "wifi".into(), wake_mac: "02:00:00:00:00:02".into(), prefer_wifi: true, disable_fallback: true, ..Default::default() },
        ];
        assert_eq!(Settings::from_text(&s.to_text()).connections, s.connections);
        assert_eq!(s.connections[1].title(), "ftps://root@h");
    }

    #[test]
    fn ignores_legacy_updater_preferences() {
        let old = "check_updates\t1\nupdate_checked_at\t1763700000\nupdate_skip\t0.2.0\nassociated_icons\t1\n";
        let settings = Settings::from_text(old);
        assert!(settings.associated_icons);
        for line in settings.to_text().lines() {
            let key = line.split('\t').next().unwrap();
            assert!(!matches!(key, "check_updates" | "update_checked_at" | "update_skip"));
        }
    }

    #[test]
    fn associated_icons_default_and_round_trip() {
        assert!(!Settings::from_text("").associated_icons);
        let enabled = Settings::from_text("associated_icons\t1\n");
        assert!(enabled.associated_icons);
        assert!(Settings::from_text(&enabled.to_text()).associated_icons);
        assert!(!Settings::from_text("associated_icons\t0\n").associated_icons);
    }

    #[test]
    fn old_column_layout_migrates_and_new_columns_round_trip() {
        let mut settings = Settings::from_text("columns_left\t3,0,2,1\t1010\ncol_widths_left\t200\t120\t180\n");
        assert_eq!(settings.columns[0].order, [3, 0, 2, 1, 4, 5, 6, 7]);
        assert_eq!(settings.columns[0].visible, [true, false, true, false, false, false, false, false]);
        settings.columns[0].order = [4, 0, 5, 6, 7, 1, 2, 3];
        settings.columns[0].visible = [true; COLUMN_COUNT];
        settings.col_widths[0][5] = 210.0;
        let restored = Settings::from_text(&settings.to_text());
        assert_eq!(restored.columns, settings.columns);
        assert_eq!(restored.col_widths, settings.col_widths);
    }

    #[test]
    fn drag_insertion_works_at_every_boundary() {
        for from in 0..COLUMN_COUNT {
            for boundary in 0..=COLUMN_COUNT {
                let mut layout = ColumnLayout::default();
                layout.move_column(from, boundary);
                let mut expected: Vec<_> = (0..COLUMN_COUNT).collect();
                let moved = expected.remove(from);
                expected.insert(if boundary > from { boundary - 1 } else { boundary }, moved);
                assert_eq!(layout.order.as_slice(), expected);
                assert_eq!(layout.visible, ColumnLayout::default().visible);
            }
        }
    }

    #[test]
    fn column_layouts_round_trip_independently() {
        let mut settings = Settings::from_text("");
        assert_eq!(settings.columns, [ColumnLayout::default(), ColumnLayout::default()]);
        settings.columns[0].order = [3, 2, 0, 1, 4, 5, 6, 7];
        settings.columns[0].visible = [true, false, true, false, true, false, true, false];
        settings.columns[1].order = [1, 0, 2, 3, 4, 5, 6, 7];
        assert_eq!(Settings::from_text(&settings.to_text()).columns, settings.columns);
    }

    #[test]
    fn invalid_layouts_are_ignored_and_name_cannot_be_hidden() {
        for order in ["0,1,1,3", "4,1,2,3", "0,1,2", "0,x,1,2,3"] {
            let settings = Settings::from_text(&format!("columns_left\t{order}\t0000\n"));
            assert_eq!(settings.columns[0].order, [0, 1, 2, 3, 4, 5, 6, 7]);
            assert_eq!(settings.columns[0].visible, [true, false, false, false, false, false, false, false]);
        }
        let settings = Settings::from_text("columns_right\t3,2,1,0\tbad\n");
        assert_eq!(settings.columns[1].order, [3, 2, 1, 0, 4, 5, 6, 7]);
        assert_eq!(settings.columns[1].visible, ColumnLayout::default().visible);
    }

    #[test]
    fn column_widths_migrate_and_round_trip_independently() {
        let mut settings = Settings::from_text("col_widths\t180\t110\t160\n");
        assert_eq!(settings.col_widths, [[180.0, 110.0, 160.0, 170.0, 170.0, 100.0, 110.0]; 2]);
        settings.col_widths[0][1] = 240.0;
        let restored = Settings::from_text(&settings.to_text());
        assert_eq!(restored.col_widths[0], [180.0, 240.0, 160.0, 170.0, 170.0, 100.0, 110.0]);
        assert_eq!(restored.col_widths[1], [180.0, 110.0, 160.0, 170.0, 170.0, 100.0, 110.0]);
    }

    #[test]
    fn legacy_crt_and_independent_scanlines() {
        let mut settings = Settings::default();
        let mut profile = settings.live_profile();
        profile.insert("live_crt".into(), "10\t20\t30\t40\t1\t50".into());
        settings.apply_live_profile(&profile).unwrap();
        assert_eq!(settings.live_picture.effects.pattern, Mask::Shadow);
        assert_eq!(settings.live_picture.effects.size, 1);
        let old = Settings::from_text("live_picture\t0\t1\t0\t100\t100").live_picture;
        assert_eq!(old.scanlines, 23);
        let only = Settings::from_text("live_picture\t0\t0\t0\t100\t100\t150").live_picture;
        assert_eq!(only.scanlines, 100);
        assert!(!only.crt && only.uses_shader());
    }

    #[test]
    fn window_options_and_session_round_trip() {
        let d = Settings::from_text("");
        assert!(d.restore_session && d.tray_icon && !d.close_to_tray && !d.multi_instance);
        let mut s = Settings::default();
        s.close_to_tray = true;
        s.live_capture.lossless_audio = true;
        s.backup_folder = Some(PathBuf::from(r"C:\C64\Backups"));
        s.live_capture.recording = monkey_commander_infra::ultimate::recording::Options {
            displayed: true, heard: true, resolution: monkey_commander_infra::ultimate::recording::Resolution::Uhd,
        };
        s.live_audio = Playback { volume: 42, balance: -50, mono: true, swap: false, muted: true };
        s.live_capture.folder = Some(PathBuf::from(r"C:\Screenshots"));
        s.live_picture = LivePicture { monitor_frame: true, vintage: Default::default(), hide_border: true, sharp_bilinear: true, crt: true, effects: Crt { curvature: 31, bloom: 42, vignette: 50, mask: 22, pattern: Mask::Slot, size: 3, beam: 65, signal: Default::default() }, saved_monitor: None, scanlines: 37, palette: ColourPalette::Custom, custom_palette: Some([[1, 2, 255]; 16]), brightness: -20, contrast: 145, saturation: 0 };
        assert!(!Settings::from_text("live_monitor_frame\t0\n").live_picture.monitor_frame);
        assert!(Settings::from_text("live_monitor_frame\t1\n").live_picture.monitor_frame);
        s.multi_instance = true;
        s.tray_icon = false;
        s.assembly_searches.push(("Games".into(), "category:games rating:>=8".into()));
        s.assembly_favourites.push(monkey_commander_infra::assembly64::Release {
            name: "A\tB".into(), id: "100".into(), category: 18, ..Default::default()
        });
        s.rename_masks = vec!["[N]_[C]".into()];
        s.session = Session {
            tabs: [vec![PathBuf::from(r"C:\Users\a b"), PathBuf::new()], vec![PathBuf::from("D:\\")]],
            cur: [1, 0],
            active: 1,
        };
        let r = Settings::from_text(&s.to_text());
        assert_eq!(r.live_capture, s.live_capture);
        assert_eq!(r.backup_folder, s.backup_folder);
        assert_eq!(r.live_audio, s.live_audio);
        assert_eq!(r.live_picture, s.live_picture);
        assert_eq!(d.live_picture, LivePicture::default());
        assert_eq!(r.session, s.session);
        assert_eq!(r.assembly_searches, s.assembly_searches);
        assert_eq!(r.assembly_favourites, s.assembly_favourites);
        assert_eq!(r.rename_masks, s.rename_masks);
        assert!(r.close_to_tray && r.multi_instance && !r.tray_icon);
    }

    #[test]
    fn appearance_default_and_round_trip() {
        assert_eq!(Settings::from_text("").appearance, Appearance::default());
        let mut s = Settings::default();
        s.appearance = Appearance {
            font: "segoe".into(), rounding: 35, theme: ThemeMode::Dark,
            light_preset: ColorPreset::Forest, dark_preset: ColorPreset::Lavender,
        };
        assert_eq!(Settings::from_text(&s.to_text()).appearance, s.appearance);
        let bad = Settings::from_text("rounding\t250\ntheme\tneon\npreset_light\tneon\n").appearance;
        assert_eq!((bad.rounding, bad.theme, bad.light_preset), (100, ThemeMode::Light, ColorPreset::Classic));
    }

    #[test]
    fn language_round_trip() {
        for lang in Lang::ALL {
            let mut s = Settings::default();
            s.language = lang;
            assert_eq!(Settings::from_text(&s.to_text()).language, lang);
        }
        assert_eq!(Settings::from_text("language	ru
").language, Lang::Ru);
        assert_eq!(Settings::from_text("language	en
").language, Lang::En);
    }

    #[test]
    fn invalid_column_widths_are_ignored_or_clamped() {
        let settings = Settings::from_text("col_widths_left\tNaN\t-20\t99999\ncol_widths_right\tinf\t120\t150\n");
        assert_eq!(settings.col_widths[0], [170.0, MIN_COL_WIDTH, 2000.0, 170.0, 170.0, 100.0, 110.0]);
        assert_eq!(settings.col_widths[1], [170.0, 120.0, 150.0, 170.0, 170.0, 100.0, 110.0]);
    }
}
