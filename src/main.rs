#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// UI layer (egui). Composition root: wires the infrastructure adapters into the
// application layer; see ARCHITECTURE.md for the layers.
mod app;
mod config;
mod dnd;
mod file_icons;
mod icons;
mod logo;
mod theme;
mod tray;
mod util;
#[cfg(windows)]
mod live_firewall;
#[cfg(windows)]
mod windows_script;

// the other layers under their familiar module names
use monkey_commander_core::{panel, queue};
use monkey_commander_infra::{clipboard, fsops, iconsrc, search};

use eframe::egui;

/// Write panics to %APPDATA%\\Monkey Commander\\crash.log and tell the user, since the release
/// build has no console where the message would otherwise go.
fn install_crash_log() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!(
            "[{}] {info}\n{}\n\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            std::backtrace::Backtrace::force_capture()
        );
        if let Some(dir) = std::env::var_os("APPDATA").map(|d| std::path::PathBuf::from(d).join("Monkey Commander")) {
            let _ = std::fs::create_dir_all(&dir);
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
                let _ = f.write_all(msg.as_bytes());
            }
        }
        default(info);
    }));
}

/// Stable eframe application ID, retained for existing installations.
pub const TITLE: &str = "Monkey Commander — файловый менеджер";
/// Localized tray descriptions and legacy captions used to find older instances.
pub const TITLES: [&str; 2] = [TITLE, "Monkey Commander — file manager"];

/// Tray description in the current interface language.
pub fn title() -> &'static str {
    TITLES[monkey_commander_domain::lang::get() as usize]
}

fn main() -> eframe::Result<()> {
    monkey_commander_infra::hvsc::configure();
    #[cfg(windows)]
    if let Some(code) = live_firewall::handle_command() {
        std::process::exit(code);
    }
    install_crash_log();
    // optional first argument: folder to open
    let start = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|p| {
        monkey_commander_domain::paths::is_smb_server(p) || p.is_dir()
    });
    // defaults (names of the standard favourites) follow the system language
    monkey_commander_domain::lang::set(config::system_language());
    let settings = config::Settings::load();
    monkey_commander_domain::lang::set(settings.language);
    if tray::forward_to_running(&TITLES, start.as_deref(), settings.multi_instance) {
        return Ok(());
    }
    monkey_commander_infra::safety::initialize(config::config_root());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Monkey Commander")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(std::sync::Arc::new(logo::icon_data(256))),
        ..Default::default()
    };
    eframe::run_native(
        // app id (storage folder), never translated
        TITLE,
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::MonkeyCommanderApp::new(cc, start)))
        }),
    )
}
