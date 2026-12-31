use super::*;
use crate::config::live_profiles::{Placement, Preferences, Profiles};
use std::time::{Duration, Instant};

impl UltimateTarget {
    pub(super) fn live_host(&self) -> &str {
        match &self.live {
            remote::LiveRoute::Ethernet(host, _) => host,
            _ => &self.site.host,
        }
    }

    pub(super) fn live_endpoint(&self) -> String {
        format!("endpoint:{}:{}", self.live_host().to_ascii_lowercase(), self.http_port)
    }

    pub(super) fn preferences(&self, settings: &config::Settings) -> Preferences {
        let profiles = &settings.live_profiles;
        let key = profiles.key(&self.live_endpoint(), self.client.cached_device_id());
        profiles
            .0
            .get(&key)
            .map_or_else(|| settings.live_defaults(), |p| p.prefs)
    }

    pub(super) fn resolve_profile(&self, settings: &mut config::Settings) -> (String, bool) {
        let defaults = settings.live_defaults();
        settings.live_profiles.resolve(
            &self.live_endpoint(),
            self.client.cached_device_id(),
            &self.name,
            defaults,
        )
    }

    pub(super) fn profile_values(
        &self,
        settings: &config::Settings,
    ) -> monkey_commander_infra::ultimate::configuration::Local {
        config::Settings::profile_values(self.preferences(settings), &settings.live_capture)
    }
}

#[derive(Default)]
pub(super) struct WindowProfile {
    pub key: String,
    pub initial: Option<Placement>,
    pub window: Option<Placement>,
    pub make_default: bool,
    pending: Option<(Placement, Instant)>,
    reposition: bool,
}

impl WindowProfile {
    pub fn bind(&mut self, key: String, window: Option<Placement>) {
        if self.key.is_empty() {
            self.initial = window;
        } else {
            self.reposition = window.is_some() && self.window != window;
        }
        self.key = key;
        self.window = window;
        self.pending = None;
    }

    pub fn track(&mut self, ui: &Ui, fullscreen: bool, close: bool) {
        if fullscreen || ui.ctx().embed_viewports() || crate::tray::window_hidden() {
            return;
        }
        if self.reposition
            && let Some(w) = self.window
        {
            self.reposition = false;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(
                    w.width as f32,
                    w.height as f32,
                )));
            if let Some(pos) = position(w, ui.ctx()) {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            }
            return;
        }
        let current = ui.input(|i| {
            let v = i.viewport();
            if v.minimized == Some(true) || v.maximized == Some(true) || v.fullscreen == Some(true)
            {
                return None;
            }
            #[cfg(not(target_os = "linux"))]
            let (size, pos) = (v.inner_rect?.size(), v.outer_rect?.min);
            // Wayland supplies a surface size without global window positions.
            // Keep any previous X11 position so a resize still persists.
            #[cfg(target_os = "linux")]
            let (size, pos) = (
                v.inner_rect.unwrap_or_else(|| i.content_rect()).size(),
                v.outer_rect
                    .map(|r| r.min)
                    .or_else(|| self.window.map(|w| pos2(w.x as f32, w.y as f32)))
                    .unwrap_or_default(),
            );
            if size.x < 360. || size.y < 280. || pos.x <= -30000. || pos.y <= -30000. {
                return None;
            }
            Some(Placement {
                x: pos.x.round() as i32,
                y: pos.y.round() as i32,
                width: size.x.round() as u32,
                height: size.y.round() as u32,
            })
        });
        let Some(current) = current else { return };
        if self.window == Some(current) {
            self.pending = None;
            return;
        }
        // Native drags generate many frames. Persist only the settled bounds.
        if self.pending.is_none_or(|(p, _)| p != current) {
            self.pending = Some((current, Instant::now()));
        }
        let delay = Duration::from_millis(400);
        if close || self.pending.is_some_and(|(_, t)| t.elapsed() >= delay) {
            self.window = Some(current);
            self.pending = None;
        } else {
            ui.ctx().request_repaint_after(delay);
        }
    }
}

pub(super) fn position(w: Placement, ctx: &egui::Context) -> Option<egui::Pos2> {
    let pos = pos2(w.x as f32, w.y as f32);
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::POINT,
            Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint},
        };
        let scale = ctx.pixels_per_point();
        let point = POINT {
            x: ((pos.x + 48.) * scale) as i32,
            y: ((pos.y + 12.) * scale) as i32,
        };
        // A disconnected monitor must not leave the title bar unreachable.
        if unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) }.is_null() {
            return None;
        }
    }
    Some(pos)
}

pub(super) fn controls(
    ctx: &egui::Context,
    profiles: &Profiles,
    state: &mut WindowProfile,
    defaults: Preferences,
    screen: &mut LiveScreen,
    dismiss: bool,
) {
    let mut close = dismiss;
    let mut apply = None;
    let width = 450_f32.min(ctx.content_rect().width() - 52.);
    dialog(ctx, "live-device-profile", width, |ui| {
        dialog_header(
            ui,
            Glyph::Gear,
            BLUE(),
            "Live View settings",
            Some(&target_label(&screen.control_target)),
        );
        ui.label("Picture, sound and joystick assignments are saved for this C64. Each window keeps its own size and position.");
        ui.add_space(6.);
        let mut sources: Vec<_> = profiles
            .0
            .iter()
            .filter(|(id, _)| **id != state.key)
            .collect();
        sources.sort_by_key(|(_, p)| p.label.to_lowercase());
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 220.).clamp(52., 240.))
            .min_scrolled_height(40.)
            .show(ui, |ui| {
                ui.strong("Copy settings from another C64");
                if sources.is_empty() {
                    ui.weak("Open Live View on another C64 to add it here.");
                }
                for (_, p) in sources {
                    let address = p.endpoint.trim_start_matches("endpoint:");
                    if ui.button(format!("{}  ({address})", p.label)).clicked() {
                        apply = Some(p.prefs);
                    }
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Reset to defaults").clicked() {
                apply = Some(defaults);
            }
            if ui.button("Set as defaults")
                .on_hover_text("Use these settings for new C64s and future resets. Other saved C64s keep their settings.")
                .clicked() {
                state.make_default = true;
                close = true;
            }
            close |= ui.button("Close").clicked();
        });
    });
    if let Some(prefs) = apply {
        screen.apply_profile(ctx, prefs);
        close = true;
    }
    screen.profile_open = !close;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn wayland_resize_keeps_the_previous_position_without_global_coordinates() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut profile = WindowProfile::default();
        let initial = Placement {
            x: -900,
            y: 20,
            width: 800,
            height: 680,
        };
        profile.bind("first".into(), Some(initial));
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 580.))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| profile.track(ui, false, true));
        out.textures_delta.clear();
        assert_eq!(
            profile.window,
            Some(Placement {
                width: 720,
                height: 580,
                ..initial
            })
        );
    }

    #[test]
    fn live_profile_preserves_normal_window_while_maximized_or_fullscreen() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut state = WindowProfile::default();
        let mut frame = |width: f32, maximized: bool, fullscreen: bool| {
            let mut input = egui::RawInput::default();
            let info = input.viewports.get_mut(&input.viewport_id).unwrap();
            info.outer_rect = Some(Rect::from_min_size(
                pos2(-840., 16.),
                vec2(width + 16., 630.),
            ));
            info.inner_rect = Some(Rect::from_min_size(pos2(-832., 38.), vec2(width, 600.)));
            info.maximized = Some(maximized);
            let mut out = ctx.run_ui(input, |ui| state.track(ui, fullscreen, true));
            out.textures_delta.clear();
            state.window
        };
        let normal = Some(Placement {
            x: -840,
            y: 16,
            width: 800,
            height: 600,
        });
        assert_eq!(frame(800., false, false), normal);
        assert_eq!(frame(1920., true, false), normal);
        assert_eq!(frame(1920., false, true), normal);
    }
}
