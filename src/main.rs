#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// UI layer (egui). Composition root: wires the infrastructure adapters into the
// application layer; see ARCHITECTURE.md for the layers.
mod app;
mod config;
mod dnd;
mod file_icons;
mod icons;
mod logo;
#[cfg(target_os = "linux")]
mod linux_display;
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

/// Append panic reports alongside settings, even when the app has no console.
fn install_crash_log() {
    let dir = config::config_root()
        .filter(|root| root.is_absolute())
        .map(|root| root.join("Monkey Commander"));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!(
            "[{}] {info}\n{}\n\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            std::backtrace::Backtrace::force_capture()
        );
        if let Some(dir) = &dir {
            use std::io::Write;
            let _ = std::fs::create_dir_all(dir);
            let mut options = std::fs::OpenOptions::new();
            options.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            if let Ok(mut f) = options.open(dir.join("crash.log")) {
                let _ = f.write_all(msg.as_bytes());
            }
        }
        default(info);
    }));
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn crash_log_uses_xdg_and_home_without_appdata() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    // Keep the panic hook and environment changes out of other tests.
    const CHILD: &str = "MC_CRASH_LOG_TEST_ROOT";
    if let Some(root) = std::env::var_os(CHILD) {
        assert_eq!(config::config_root(), Some(root.into()));
        install_crash_log();
        let _ = std::panic::catch_unwind(|| panic!("first test panic"));
        let _ = std::panic::catch_unwind(|| panic!("second test panic"));
        return;
    }
    let home = std::env::temp_dir().join(format!("mc-log-{:016x}", getrandom::u64().unwrap()));
    fs::create_dir(&home).unwrap();
    for xdg in [None, Some(home.join("custom config"))] {
        let root = xdg.clone().unwrap_or_else(|| home.join(".config"));
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.arg("--exact")
            .arg(std::thread::current().name().unwrap())
            .env(CHILD, &root)
            .env_remove("APPDATA")
            .env_remove("XDG_CONFIG_HOME")
            .env("HOME", &home);
        if let Some(path) = xdg {
            cmd.env("XDG_CONFIG_HOME", path);
        }
        let child = cmd.output().unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        let file = root.join("Monkey Commander/crash.log");
        let log = fs::read_to_string(&file).unwrap();
        assert!(log.contains("first test panic") && log.contains("second test panic"));
        assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o077, 0);
    }
    fs::remove_dir_all(home).unwrap();
}

/// Legacy eframe application ID, retained for existing installations.
pub const TITLE: &str = "Monkey Commander — файловый менеджер";
/// Localized tray descriptions and legacy captions used to find older instances.
pub const TITLES: [&str; 2] = [TITLE, "Monkey Commander — file manager"];

/// Tray description in the current interface language.
pub fn title() -> &'static str {
    TITLES[monkey_commander_domain::lang::get() as usize]
}

fn main() -> eframe::Result<()> {
    #[cfg(any(windows, target_os = "linux"))]
    let live_child = std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--live-view-child"));
    #[cfg(target_os = "linux")]
    if linux_display::use_software_gl() {
        // SAFETY: first thing in main, while still single-threaded. This
        // must stay before initializing libraries or starting any workers.
        unsafe { std::env::set_var("LIBGL_ALWAYS_SOFTWARE", "1") };
    }
    monkey_commander_infra::hvsc::configure();
    #[cfg(windows)]
    if let Some(code) = live_firewall::handle_command() {
        std::process::exit(code);
    }
    install_crash_log();
    #[cfg(any(windows, target_os = "linux"))]
    if live_child {
        return app::run_live_child();
    }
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
        #[cfg(target_os = "linux")]
        glow_options: linux_display::glow_options(std::env::var("XDG_SESSION_TYPE").as_deref().ok()),
        ..Default::default()
    };
    eframe::run_native(
        // Linux uses this as both the Wayland app ID and the X11 WM_CLASS.
        #[cfg(target_os = "linux")]
        linux_display::APP_ID,
        #[cfg(not(target_os = "linux"))]
        TITLE,
        options,
        Box::new(move |cc| {
            let app = app::MonkeyCommanderApp::new(cc, start);
            #[cfg(target_os = "linux")]
            return Ok(linux_display::native_app(cc, app));
            #[cfg(not(target_os = "linux"))]
            Ok(Box::new(app))
        }),
    )
}
