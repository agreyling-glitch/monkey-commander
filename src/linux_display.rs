//! Wayland may stop delivering frame callbacks to a covered window. Give
//! Live View its own redraw cycle so the hidden file manager can sleep.
use crate::app::MonkeyCommanderApp;
use eframe::{egui, egui_glow::GlowConfiguration};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};

// Match the desktop file name. X11 WM_CLASS is not a UTF-8 window title.
pub const APP_ID: &str = "monkey-commander";

fn has_wayland(env: &impl Fn(&str) -> Option<OsString>) -> bool {
    ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .iter()
        .any(|key| env(key).is_some_and(|value| !value.is_empty()))
}

pub fn live_app_id(profile: &str) -> String {
    viewer_id(profile, has_wayland(&|key| std::env::var_os(key)))
}

fn viewer_id(profile: &str, wayland: bool) -> String {
    // Native Wayland uses the desktop launcher for its icon. On X11 a shared
    // WM_CLASS can make Cinnamon group the viewers under that same plain icon.
    if wayland {
        return APP_ID.to_owned();
    }
    let id = egui::Id::new(("live-view", profile)).value();
    format!("{APP_ID}-live-{id:016x}")
}

// VirtualBox's VMSVGA can turn whole Wayland surfaces black after minutes
// of redraws, including the menus in separate Live View processes. Apply
// the same default before opening any GL context. Keep explicit Mesa choices.
fn needs_software_gl(sys: &Path, env: impl Fn(&str) -> Option<OsString>) -> bool {
    let wayland = has_wayland(&env);
    let explicit_driver = [
        "LIBGL_ALWAYS_SOFTWARE",
        "GALLIUM_DRIVER",
        "MESA_LOADER_DRIVER_OVERRIDE",
        "DRI_PRIME",
    ]
    .iter()
    .any(|key| env(key).is_some());
    if !wayland || explicit_driver {
        return false;
    }

    // VMware exposes the same PCI ID. Require VirtualBox as well.
    let product = std::fs::read_to_string(sys.join("class/dmi/id/product_name"));
    if !product.is_ok_and(|name| name.trim() == "VirtualBox") {
        return false;
    }
    let Ok(devices) = std::fs::read_dir(sys.join("class/drm")) else {
        return false;
    };
    devices.flatten().any(|device| {
        device.file_name().as_encoded_bytes().starts_with(b"card")
            && std::fs::read_to_string(device.path().join("device/uevent"))
                .is_ok_and(|info| info.lines().any(|line| line == "PCI_ID=15AD:0405"))
    })
}

pub fn use_software_gl() -> bool {
    needs_software_gl(Path::new("/sys"), |key| std::env::var_os(key))
}

pub fn glow_options(session: Option<&str>) -> GlowConfiguration {
    let mut options = GlowConfiguration::default();
    if session == Some("wayland") {
        // On XWayland a blocking swap on the covered window can stall both
        // windows for a second. Native Wayland already uses frame callbacks
        // regardless of this option. Leave ordinary X11 sessions alone.
        options.vsync = false;
    }
    options
}

// eframe runs both callbacks on its UI thread. Deferred callbacks must be
// Send + Sync + 'static and cannot borrow the root's &mut self. The root
// owns the app and children keep only a weak reference (the app owns ctx).
struct WaylandApp {
    root: Arc<Mutex<MonkeyCommanderApp>>,
    composing: bool,
}

// winit 0.30 turns a Wayland text-input "done" acknowledgement into an
// empty preedit. egui-winit resends the cursor rectangle on every input
// event, provoking another "done". Keep the clear that ends a real
// composition, but ignore redundant clears when no preedit is active.
pub fn filter_ime_acks(events: &mut Vec<egui::Event>, composing: &mut bool) {
    events.retain(|event| match event {
        egui::Event::Ime(egui::ImeEvent::Preedit {
            text,
            active_range_chars,
        }) => {
            let was_composing = *composing;
            *composing = !text.is_empty();
            was_composing || *composing || active_range_chars.is_some()
        }
        egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
            *composing = false;
            true
        }
        _ => true,
    });
}

impl eframe::App for WaylandApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        filter_ime_acks(&mut raw.events, &mut self.composing);
        self.root.lock().unwrap().raw_input_hook(ctx, raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.root.lock().unwrap().ui(ui, frame);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.root.lock().unwrap().on_exit(gl);
    }
}

type AppHandle = Weak<Mutex<MonkeyCommanderApp>>;

fn wayland_id() -> egui::Id {
    egui::Id::unique("wayland-live-view")
}

pub fn is_wayland(cc: &eframe::CreationContext<'_>) -> bool {
    matches!(
        cc.display_handle().map(|h| h.as_raw()),
        Ok(RawDisplayHandle::Wayland(_))
    )
}

pub fn native_app(
    cc: &eframe::CreationContext<'_>,
    app: MonkeyCommanderApp,
) -> Box<dyn eframe::App> {
    // The desktop session alone cannot distinguish Wayland from XWayland.
    if is_wayland(cc) {
        Box::new(WaylandApp {
            root: wayland_root(&cc.egui_ctx, app),
            composing: false,
        })
    } else {
        Box::new(app)
    }
}

pub fn wayland_root(
    ctx: &egui::Context,
    app: MonkeyCommanderApp,
) -> Arc<Mutex<MonkeyCommanderApp>> {
    let root = Arc::new(Mutex::new(app));
    ctx.data_mut(|data| data.insert_temp(wayland_id(), Arc::downgrade(&root)));
    root
}

pub fn deferred_app(ctx: &egui::Context) -> Option<AppHandle> {
    if ctx.embed_viewports() {
        return None;
    }
    ctx.data(|data| data.get_temp(wayland_id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_viewers_have_independent_classes_without_exposing_profile_names() {
        let profile = "endpoint:studio.local:80";
        let first = viewer_id(profile, false);
        assert_ne!(first, APP_ID);
        assert_eq!(first, viewer_id(profile, false));
        assert_ne!(first, viewer_id("endpoint:studio.local:8080", false));
        assert!(first.is_ascii() && !first.contains("studio"));
        assert_eq!(viewer_id(profile, true), APP_ID);
    }

    #[test]
    fn wayland_ignores_idle_ime_acks_but_preserves_composition_and_typing() {
        use egui::{Event, ImeEvent};
        let preedit = |s: &str| {
            Event::Ime(ImeEvent::Preedit {
                text: s.into(),
                active_range_chars: None,
            })
        };
        let mut composing = false;
        let mut idle = vec![preedit(""), preedit("")];
        filter_ime_acks(&mut idle, &mut composing);
        assert!(idle.is_empty());

        let mut start = vec![preedit("に")];
        filter_ime_acks(&mut start, &mut composing);
        assert_eq!(start, [preedit("に")]);
        let mut cancel = vec![preedit(""), preedit(""), Event::Text("a".into())];
        filter_ime_acks(&mut cancel, &mut composing);
        assert_eq!(cancel, [preedit(""), Event::Text("a".into())]);

        let commit = Event::Ime(ImeEvent::Commit("日".into()));
        let mut finish = vec![preedit("に"), commit.clone(), preedit("")];
        filter_ime_acks(&mut finish, &mut composing);
        assert_eq!(finish, [preedit("に"), commit]);
        assert!(!composing);
    }

    #[test]
    fn software_gl_is_limited_to_virtualbox_svga_on_wayland() {
        let sys =
            std::env::temp_dir().join(format!("mc-display-{:016x}", getrandom::u64().unwrap()));
        let product = sys.join("class/dmi/id/product_name");
        let device = sys.join("class/drm/card1/device/uevent");
        let check = |vars: &[(&str, &str)]| {
            needs_software_gl(&sys, |key| {
                vars.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| OsString::from(*v))
            })
        };
        let wayland = [("WAYLAND_DISPLAY", "wayland-0")];
        assert!(!check(&wayland));
        std::fs::create_dir(&sys).unwrap();
        std::fs::create_dir_all(product.parent().unwrap()).unwrap();
        std::fs::create_dir_all(device.parent().unwrap()).unwrap();
        std::fs::write(&product, "VirtualBox\n").unwrap();
        std::fs::write(&device, "PCI_ID=80EE:BEEF\n").unwrap();
        assert!(!check(&wayland));
        std::fs::write(&device, "DRIVER=vmwgfx\nPCI_ID=15AD:0405\n").unwrap();
        assert!(check(&wayland));
        assert!(check(&[("WAYLAND_SOCKET", "5")]));
        assert!(!check(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "")]));
        for choice in [
            ("LIBGL_ALWAYS_SOFTWARE", "0"),
            ("LIBGL_ALWAYS_SOFTWARE", "1"),
            ("MESA_LOADER_DRIVER_OVERRIDE", "svga"),
            ("GALLIUM_DRIVER", "llvmpipe"),
            ("DRI_PRIME", "1"),
        ] {
            assert!(!check(&[wayland[0], choice]));
        }
        std::fs::write(&product, "VMware Virtual Platform\n").unwrap();
        assert!(!check(&wayland));
        std::fs::remove_dir_all(sys).unwrap();
    }

    #[test]
    fn desktop_launcher_matches_the_main_window() {
        let desktop = include_str!("../installer/monkey-commander.desktop");
        for key in ["Icon", "StartupWMClass"] {
            let entry = format!("{key}={APP_ID}");
            assert!(desktop.lines().any(|line| line == entry));
        }
    }

    #[test]
    fn xwayland_avoids_blocking_swaps_without_changing_x11_defaults() {
        assert!(!glow_options(Some("wayland")).vsync);
        for session in [Some("x11"), None] {
            assert_eq!(
                glow_options(session).vsync,
                GlowConfiguration::default().vsync
            );
        }
    }

    #[test]
    fn only_native_wayland_uses_independent_windows() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        assert!(deferred_app(&ctx).is_none());
        ctx.data_mut(|data| data.insert_temp(wayland_id(), AppHandle::new()));
        assert!(deferred_app(&ctx).is_some());
        ctx.set_embed_viewports(true);
        assert!(deferred_app(&ctx).is_none());
    }
}
