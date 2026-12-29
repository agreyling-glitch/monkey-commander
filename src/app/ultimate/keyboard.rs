//! Translate the host layout and a few PC function keys to the C64 keyboard matrix.
mod petscii;
mod joystick;
mod mouse;
use super::*;
use egui::{Event, Key, Modifiers, RawInput};
use monkey_commander_infra::ultimate::keyboard::{KeyEvent, Keyboard, KeyboardStatus};
use std::collections::BTreeMap;
use std::sync::{Mutex, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

// Immediate native viewports bypass eframe's App::raw_input_hook. An egui input
// plugin sees each viewport before shortcuts run, including native key repeats.
#[derive(Default)]
struct LiveKeyboardInput {
    captures: std::collections::HashMap<egui::ViewportId, Weak<Mutex<KeyboardCapture>>>,
}

impl egui::Plugin for LiveKeyboardInput {
    fn debug_name(&self) -> &'static str {
        "Live screen keyboard"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut RawInput) {
        if let Some(capture) = self.captures.get(&input.viewport_id).and_then(Weak::upgrade)
        {
            capture.lock().unwrap().capture_keys(input);
        }
    }
}

#[derive(Default)]
pub(super) struct KeyboardCapture {
    pub(super) quick_mask: u16,
    pub(super) quick_slot: Option<u8>,
    pub(super) quick_busy: bool,
    pub(super) firewall_busy: bool,
    worker: Option<Keyboard>,
    #[cfg(windows)]
    priority: monkey_commander_infra::ultimate::live::LatencyProfile,
    streaming: bool,
    focused: bool,
    released_until_blur: bool,
    pub(super) released_with_escape: bool,
    capture_host: bool,
    mouse_modifiers: Vec<&'static str>,
    mapping: KeyMap,
    // Each activation gets a new signal. A delayed reply cannot unlock a later press.
    shift_reset: Option<Arc<AtomicBool>>,
    joysticks: joystick::Joysticks,
    pointer: mouse::PointerCapture,
    escape_down: bool,
    f11_down: bool,
    pub(super) replay_enabled: bool,
    replay_down: bool,
    pub(super) save_replay: bool,
    screenshot_down: bool,
    pub(super) screenshot: bool,
    pub(super) checkpoint_linked: bool,
    pub(super) freeze: crate::app::games::FreezeStatus,
    pub(super) checkpoint_keys: bool,
    pub(super) checkpoint_load: Option<bool>,
    checkpoint_down: [bool; 2],
    pub(super) toggle_fullscreen: bool,
    pub(super) disk_shortcuts: bool,
    pub(super) disk_step: Option<bool>,
    disk_down:[bool;2],
    pub(super) toggle_gaming: bool,
    pub(super) error: Option<String>,
}

impl KeyboardCapture {
    pub(super) fn for_viewer(ctx: &egui::Context, viewport: egui::ViewportId) -> Arc<Mutex<Self>> {
        let capture = Arc::new(Mutex::new(Self::default()));
        let plugin = ctx.plugin_or_default::<LiveKeyboardInput>();
        let mut input = plugin.lock();
        input.captures.retain(|_, weak| weak.strong_count() > 0);
        input.captures.insert(viewport, Arc::downgrade(&capture));
        capture
    }

    pub(super) fn idle(&self) -> bool {
        self.worker.is_none()
    }

    pub(super) fn release(&mut self) {
        self.streaming = false;
        self.pointer.stop();
        self.joysticks.reset();
        self.capture_host = false;
        self.mouse_modifiers.clear();
        self.mapping.shift_lock = false;
        self.mapping.commodore_down = false;
        self.shift_reset = None;
        if let Some(worker) = &self.worker {
            worker.stop();
        }
        self.mapping.held.clear();
    }

    pub(super) fn suspend_for_menu(&mut self) {
        if self.streaming {
            self.streaming = false;
            self.uncapture();
        }
        self.released_until_blur = false;
    }

    fn uncapture(&mut self) {
        self.pointer.stop();
        self.joysticks.reset();
        self.capture_host = false;
        self.mouse_modifiers.clear();
        self.mapping.shift_lock = false;
        self.mapping.commodore_down = false;
        self.shift_reset = None;
        self.mapping.held.clear();
        if let Some(worker) = &self.worker {
            worker.release_inputs();
        }
    }

    #[cfg(windows)]
    pub(super) fn set_priority(&mut self, profile: monkey_commander_infra::ultimate::live::LatencyProfile) {
        self.priority = profile;
        if let Some(worker) = &self.worker {
            worker.set_priority(profile);
        }
    }

    pub(super) fn enable_for_stream(&mut self, ui: &egui::Ui, client: &Arc<UltimateClient>) {
        self.streaming = true;
        if self.shift_reset.as_ref().is_some_and(|reset| reset.load(Ordering::Acquire)) {
            self.set_shift_lock(false);
        }
        if self.worker.is_none() && self.error.is_none()
            && let Err(error) = self.ensure_worker(client, ui.ctx())
        {
            self.error = Some(error);
        }
        self.update_focus(ui.input(|i| viewer_focused(&i.raw)));
        if self.capture_host && let Some(worker) = &self.worker {
            self.joysticks.poll(ui.ctx(), worker);
        }
    }

    fn update_focus(&mut self, focused: bool) {
        if !focused {
            self.released_until_blur = false;
            if self.focused {
                self.uncapture();
            }
        } else if self.streaming && !self.released_until_blur {
            self.capture_host = self.worker.as_ref().is_some_and(|w| w.status() == KeyboardStatus::Active);
        }
        self.focused = focused;
    }

    pub(super) fn shutdown(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            worker.shutdown();
        }
    }

    /// A new error should keep the viewer open long enough to be seen.
    pub(super) fn poll(&mut self) -> bool {
        let mut failed = false;
        match self.worker.as_ref().map(Keyboard::status) {
            Some(KeyboardStatus::Failed(error)) => {
                self.error = Some(error);
                failed = true;
            }
            Some(KeyboardStatus::Stopped) => {}
            _ => return false,
        }
        self.worker = None;
        self.pointer.stop();
        self.joysticks.reset();
        self.capture_host = false;
        self.mouse_modifiers.clear();
        self.mapping.shift_lock = false;
        self.mapping.commodore_down = false;
        self.shift_reset = None;
        self.mapping.held.clear();
        failed
    }

    pub(super) fn controls(&mut self, ui: &mut egui::Ui, client: &Arc<UltimateClient>) {
        let active = self
            .worker
            .as_ref()
            .is_some_and(|w| w.status() == KeyboardStatus::Active);
        let focused = ui.input(|i| i.focused);
        let enabled = active && self.capture_host;
        let interactive = focused && (self.idle() || active);
        let title = tr!("Клавиатура C64", "C64 keyboard");
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.),
            if interactive { Sense::click() } else { Sense::hover() });
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, interactive, enabled, title));
        let p = ui.painter();
        let ink = if interactive { TEXT() } else { TEXT_SOFT() };
        p.text(r.left_center() + vec2(3., 0.), Align2::LEFT_CENTER, title, semibold(13.5), ink);
        let track = Rect::from_center_size(r.right_center() - vec2(22., 0.), vec2(38., 21.));
        let state = if enabled { tr!("Захвачено · Esc", "Captured · Esc") } else { tr!("Свободно", "Released") };
        p.text(track.left_center() - vec2(10., 0.), Align2::RIGHT_CENTER, state, regular(12.), TEXT_SOFT());
        p.rect(track, 11., if enabled { BLUE() } else { INPUT_BG() },
            Stroke::new(1., if response.hovered() || enabled { BLUE() } else { FIELD_BORDER() }), egui::StrokeKind::Inside);
        let knob = track.center() + vec2(if enabled { 8.5 } else { -8.5 }, 0.);
        p.circle_filled(knob, 7.5, if enabled { theme::on_accent(BLUE()) } else { TEXT_SOFT() });
        let response = response.on_hover_cursor(if interactive { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default })
            .on_hover_text(tr!("Esc — отпустить клавиатуру. Ctrl — CTRL, Alt — Commodore, F9 — RUN/STOP, F12 — RESTORE.",
                "Esc releases the keyboard. Ctrl = CTRL, Alt = Commodore, F9 = RUN/STOP, F12 = RESTORE."));
        if response.clicked() {
            ui.close();
            if !enabled {
                self.error = None;
                match self.ensure_worker(client, ui.ctx()) {
                    Ok(()) => {
                        self.recapture(ui);
                    }
                    Err(e) => self.error = Some(e),
                }
            } else {
                self.released_until_blur = true;
                self.uncapture();
            }
        }
        ui.separator();
        // A held host key could alter an otherwise exact graphic chord on the C64.
        let symbol = ui
            .add_enabled_ui(interactive && !self.mapping.shift_lock && self.mapping.held.is_empty(), petscii::picker)
            .inner;
        if let Some(chord) = symbol {
            self.mouse_modifiers.clear();
            self.send_click(chord, client, ui.ctx());
        }
    }

    pub(super) fn recapture(&mut self, ui: &egui::Ui) {
        if self.capture_host || !self.streaming || !self.focused
            || !self.worker.as_ref().is_some_and(|w| w.status() == KeyboardStatus::Active)
        {
            return;
        }
        // Ignore keys held before capture until their next fresh press.
        ui.input_mut(|i| {
            self.mapping.held.extend(i.keys_down.drain().map(|k| (k, vec![])));
        });
        self.capture_host = true;
        self.released_until_blur = false;
    }

    pub(super) fn host_captured(&self) -> bool {
        self.capture_host
    }

    fn ensure_worker(
        &mut self,
        client: &Arc<UltimateClient>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if self.worker.is_none() {
            let worker = Keyboard::start(Arc::clone(client), waker(ctx))?;
            #[cfg(windows)]
            worker.set_priority(self.priority);
            self.worker = Some(worker);
        }
        Ok(())
    }

    pub(super) fn mouse_selected(&self, key: &str) -> bool {
        if key == "shift_lock" { self.mapping.shift_lock } else { self.mouse_modifiers.contains(&key) }
    }

    pub(super) fn clear_mouse_modifiers(&mut self) {
        if self.mapping.shift_lock {
            self.set_shift_lock(false);
        }
        self.mouse_modifiers.clear();
    }

    pub(super) fn shift_reset_signal(&self) -> Option<Arc<AtomicBool>> {
        self.shift_reset.clone()
    }

    fn watch_shift_lock(&mut self, client: Arc<UltimateClient>, ctx: &egui::Context) {
        let reset = Arc::new(AtomicBool::new(false));
        let watch = Arc::downgrade(&reset);
        self.shift_reset = Some(reset);
        let wake = waker(ctx);
        // An external reset can clear injected keys without notifying the
        // keyboard worker. Keep memory checks off the input and UI threads.
        let _ = std::thread::Builder::new().name("ultimate-shift-lock".into()).spawn(move || {
            let mut previous = false;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if watch.strong_count() == 0 { return; }
                let cleared = client.startup_without_shift().unwrap_or(false);
                if cleared && previous {
                    if let Some(signal) = watch.upgrade() {
                        signal.store(true, Ordering::Release);
                        wake.wake();
                    }
                    return;
                }
                previous = cleared;
            }
        });
    }

    fn set_shift_lock(&mut self, locked: bool) {
        if !locked {
            self.shift_reset = None;
        }
        if let Some(event) = self.mapping.set_shift_lock(locked)
            && let Some(worker) = &self.worker
            && let Err(error) = worker.send(event)
        {
            self.error = Some(error);
            self.release();
        }
    }

    // The C64 uses Commodore for left graphics and Shift for right graphics.
    // Remap only a lone virtual left Shift on keys with a left graphic.
    fn left_graphic(&self, key: &str) -> Option<char> {
        if !self.mapping.shift_lock && self.mouse_modifiers.as_slice() == ["left_shift"] {
            petscii::legend(key, false, true)
        } else {
            None
        }
    }

    pub(super) fn graphic_legend(&self, key: &str) -> Option<char> {
        if let Some(glyph) = self.left_graphic(key) {
            return Some(glyph);
        }
        if self.mouse_selected("ctrl") {
            return None;
        }
        let shifted = self.mapping.shift_lock || self.mouse_modifiers.iter()
            .any(|&m| matches!(m, "left_shift" | "right_shift"));
        petscii::legend(key, shifted, self.mouse_selected("commodore"))
    }

    // The virtual C= key and Alt chords may own the same matrix position.
    pub(super) fn commodore_down(&self) -> bool { self.mapping.commodore_down }

    pub(super) fn set_commodore(&mut self, down: bool, client: &Arc<UltimateClient>, ctx: &egui::Context) {
        if self.mapping.commodore_down == down { return; }
        self.mapping.commodore_down = down;
        self.mouse_modifiers.retain(|&m| m != "commodore");
        if self.mapping.held.values().any(|keys| keys.contains(&"commodore")) { return; }
        let event = if down { KeyEvent::Press(vec!["commodore"]) } else { KeyEvent::Release(vec!["commodore"]) };
        if let Err(error) = self.ensure_worker(client, ctx).and_then(|()| self.worker.as_ref().unwrap().send(event)) {
            self.error = Some(error);
            self.release();
        }
    }

    pub(super) fn click_key(
        &mut self,
        key: &'static str,
        client: &Arc<UltimateClient>,
        ctx: &egui::Context,
    ) {
        if key == "commodore" {
            self.set_commodore(true, client, ctx);
            self.set_commodore(false, client, ctx);
            return;
        }
        let key = if key == "commodore_modifier" { "commodore" } else { key };
        if key == "shift_lock" {
            self.error = None;
            if let Err(error) = self.ensure_worker(client, ctx) {
                self.error = Some(error);
            } else {
                self.set_shift_lock(!self.mapping.shift_lock);
                if self.mapping.shift_lock {
                    self.watch_shift_lock(Arc::clone(client), ctx);
                }
            }
            return;
        }
        if matches!(
            key,
            "left_shift" | "right_shift" | "ctrl" | "commodore"
        ) {
            if self.mouse_selected(key) {
                self.mouse_modifiers.retain(|&m| m != key);
            } else {
                if matches!(key, "left_shift" | "right_shift") {
                    self.mouse_modifiers.retain(|&m| !matches!(m, "left_shift" | "right_shift"));
                }
                self.mouse_modifiers.push(key);
            }
            return;
        }
        let chord = self.click_chord(key);
        self.send_click(chord, client, ctx);
    }

    fn click_chord(&mut self, key: &'static str) -> Chord {
        if self.left_graphic(key).is_some() {
            self.mouse_modifiers.clear();
            return vec!["commodore", key];
        }
        let mut chord = std::mem::take(&mut self.mouse_modifiers);
        if key == "restore" {
            chord.clear();
        }
        // Dedicated direction keys use the same two matrix positions as the
        // original cursor keys. Left and up are the shifted directions.
        let key = match key {
            "cursor_right" => "cursor_left_right",
            "cursor_down" => "cursor_up_down",
            other => other,
        };
        let shifted = match key {
            "cursor_left" => Some("cursor_left_right"),
            "cursor_up" => Some("cursor_up_down"),
            "f2" => Some("f1"), "f4" => Some("f3"), "f6" => Some("f5"), "f8" => Some("f7"),
            _ => None,
        };
        if shifted.is_some() && !chord.iter().any(|&m| matches!(m, "left_shift" | "right_shift")) {
            chord.push(SHIFT);
        }
        chord.push(shifted.unwrap_or(key));
        chord
    }

    fn send_click(&mut self, chord: Chord, client: &Arc<UltimateClient>, ctx: &egui::Context) {
        let keys = self.mapping.unheld(&chord);
        if keys.is_empty() {
            return;
        }
        self.error = None;
        let result = self.ensure_worker(client, ctx).and_then(|()| {
            let worker = self.worker.as_ref().unwrap();
            if chord == ["restore"] {
                return worker.send(KeyEvent::Tap(vec!["restore"]));
            }
            worker.send(KeyEvent::Press(keys.clone()))?;
            worker.send(KeyEvent::Release(keys))
        });
        if let Err(error) = result {
            self.error = Some(error);
            self.release();
        }
    }

    pub(super) fn capture_keys(&mut self, raw: &mut RawInput) -> bool {
        let focused = viewer_focused(raw);
        if self.quick_busy || self.firewall_busy {
            self.suspend_for_menu();
            self.disk_down = [false; 2];
            self.checkpoint_down = [false; 2];
            self.f11_down = false;
            self.screenshot_down = false;
            self.replay_down = false;
            return false;
        }
        if focused && self.quick_mask != 0 {
            let mut consume_text = false;
            raw.events.retain(|event| {
                // Some layouts also deliver the shortcut digit as printable text.
                if std::mem::take(&mut consume_text) && matches!(event, Event::Text(_)) {
                    return false;
                }
                if let Event::Key { key, pressed, repeat, modifiers, .. } = event
                    && *modifiers == Modifiers::ALT
                    && let Some(slot) = quick::slot(*key)
                    && self.quick_mask & (1 << slot) != 0 {
                    consume_text = *pressed;
                    if *pressed && !repeat { self.quick_slot = Some(slot); }
                    return false;
                }
                true
            });
        }
        // Reserve F11 for the viewer before either the C64 or the file manager
        // sees it. Native repeats can arrive without their repeat flag set.
        raw.events.retain(|event| {
            if let Event::Key {key:key @ (Key::ArrowLeft|Key::ArrowRight),pressed,repeat,modifiers,..}=event {
                let next=*key==Key::ArrowRight;
                let down=&mut self.disk_down[usize::from(next)];
                if *down || (self.disk_shortcuts && focused && *pressed && *modifiers==Modifiers::ALT){
                    if *pressed && !*down && !repeat && focused { self.disk_step=Some(next); }
                    *down=*pressed && focused;
                    return false;
                }
            }
            if let Event::Key { key: key @ (Key::F6 | Key::F8), pressed, repeat, modifiers, .. } = event {
                let load = *key == Key::F8;
                let down = &mut self.checkpoint_down[usize::from(load)];
                if *down || (self.checkpoint_linked && self.checkpoint_keys && focused && *pressed && modifiers.is_none()) {
                    if *pressed && !*down && !repeat { self.checkpoint_load = Some(load); }
                    *down = *pressed && focused;
                    return false;
                }
            }
            if let Event::Key { key: Key::F3, pressed, repeat, modifiers, .. } = event
                && (self.replay_down || (self.replay_enabled && focused && *pressed && *modifiers == Modifiers::ALT))
            {
                if *pressed && !self.replay_down && !repeat { self.save_replay = true; }
                self.replay_down = *pressed && focused;
                return false;
            }
            if let Event::Key { key: Key::F2, pressed, repeat, modifiers, .. } = event
                && (self.screenshot_down || (focused && *pressed && *modifiers == Modifiers::ALT))
            {
                if *pressed && !self.screenshot_down && !repeat {
                    self.screenshot = true;
                }
                self.screenshot_down = *pressed && focused;
                return false;
            }
            if let Event::Key { key: Key::F11, pressed, repeat, modifiers, .. } = event {
                if focused && *pressed && !self.f11_down && !repeat {
                    if modifiers.ctrl && !modifiers.shift && !modifiers.alt && !modifiers.mac_cmd {
                        self.toggle_gaming ^= true;
                    } else if modifiers.is_none() {
                        self.toggle_fullscreen ^= true;
                    }
                }
                self.f11_down = *pressed && focused;
                return false;
            }
            true
        });
        if !focused {
            self.checkpoint_down = [false; 2];
            self.disk_down=[false;2]; self.disk_step=None;
            self.f11_down = false;
            self.replay_down = false;
            self.screenshot_down = false;
        }
        if focused {
            self.update_focus(true);
        }
        let active = self.capture_host
            && self
                .worker
                .as_ref()
                .is_some_and(|w| w.status() == KeyboardStatus::Active);
        if active && focused && let Some(worker) = &self.worker {
            self.pointer.filter(&mut raw.events, worker);
            self.joysticks.filter(&mut raw.events, worker);
        }
        let captured = route(raw, active, &mut self.escape_down, |events| {
            let worker = self.worker.as_ref().unwrap();
            self.mapping.translate(events, |event| worker.send(event))
        });
        if !focused {
            self.update_focus(false);
        }
        match captured {
            Route::Host => false,
            Route::Captured => true,
            Route::Release(error) => {
                if let Some(error) = error {
                    self.error = Some(error);
                    self.release();
                } else if focused {
                    self.released_until_blur = true;
                    self.released_with_escape = true;
                    self.uncapture();
                }
                true
            }
        }
    }
}

fn viewer_focused(raw: &RawInput) -> bool {
    raw.focused
        && !raw.viewports.get(&raw.viewport_id).is_some_and(|v| {
            v.focused == Some(false) || v.minimized == Some(true) || v.close_requested()
        })
        && !raw.events.iter().any(|e| matches!(e, Event::WindowFocused(false)))
}

#[derive(Debug, PartialEq)]
enum Route {
    Host,
    Captured,
    Release(Option<String>),
}

// Runs before egui sees shortcuts or can activate the last focused button with Space/Return.
fn route(
    raw: &mut RawInput,
    active: bool,
    escape_down: &mut bool,
    forward: impl FnOnce(&[Event]) -> Result<(), String>,
) -> Route {
    let lost_focus = !viewer_focused(raw);
    let mut escape = false;
    let mut swallowed_escape = false;
    raw.events.retain(|event| {
        if let Event::Key {
            key: Key::Escape,
            pressed,
            ..
        } = event
            && (active || *escape_down)
        {
            escape |= *pressed && !*escape_down;
            *escape_down = *pressed;
            swallowed_escape = true;
            return false;
        }
        true
    });
    if lost_focus {
        *escape_down = false; // the key-up may be delivered to another application
    }
    if !active {
        return if swallowed_escape {
            Route::Captured
        } else {
            Route::Host
        };
    }
    let result = if lost_focus || escape {
        Route::Release(None)
    } else {
        match forward(&raw.events) {
            Ok(()) => Route::Captured,
            Err(error) => Route::Release(Some(error)),
        }
    };
    raw.events.retain(|e| {
        !matches!(
            e,
            Event::Key { .. }
                | Event::Text(_)
                | Event::Ime(_)
                | Event::Paste(_)
                | Event::Copy
                | Event::Cut
                | Event::PasteImage(_)
                | Event::MiddleClickPaste { .. }
        )
    });
    result
}

type Chord = Vec<&'static str>;
const SHIFT: &str = "left_shift";

#[derive(Default)]
struct KeyMap {
    shift_lock: bool,
    commodore_down: bool,
    // The release event can have different modifiers or a different logical key.
    held: BTreeMap<Key, Chord>,
}

impl KeyMap {
    // Virtual Shift Lock and shifted host chords share one matrix key.
    // Only the first owner presses it and only the last owner releases it.
    fn set_shift_lock(&mut self, locked: bool) -> Option<KeyEvent> {
        if std::mem::replace(&mut self.shift_lock, locked) == locked
            || self.held.values().any(|keys| keys.contains(&SHIFT))
        {
            return None;
        }
        Some(if locked { KeyEvent::Press(vec![SHIFT]) } else { KeyEvent::Release(vec![SHIFT]) })
    }

    fn unheld(&self, keys: &[&'static str]) -> Chord {
        keys.iter()
            .copied()
            .filter(|k| !self.commodore_down || *k != "commodore")
            .filter(|k| !self.shift_lock || *k != SHIFT)
            .filter(|k| !self.held.values().any(|held| held.contains(k)))
            .collect()
    }

    fn translate(
        &mut self,
        events: &[Event],
        mut emit: impl FnMut(KeyEvent) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut events = events.iter().peekable();
        while let Some(event) = events.next() {
            match event {
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers,
                } => {
                    let id = physical_key.unwrap_or(*key);
                    if !pressed {
                        if let Some(chord) = self.held.remove(&id) {
                            let release = self.unheld(&chord);
                            if !release.is_empty() {
                                emit(KeyEvent::Release(release))?;
                            }
                        }
                        continue;
                    }
                    // egui-winit follows a printable Key event with its layout-resolved text.
                    let text = if let Some(Event::Text(text)) = events.peek() {
                        events.next();
                        Some(text.as_str())
                    } else {
                        None
                    };
                    if *repeat || self.held.contains_key(&id) || modifiers.mac_cmd {
                        continue;
                    }
                    if *key == Key::F12 {
                        emit(KeyEvent::Tap(vec!["restore"]))?;
                        self.held.insert(id, vec![]);
                    } else if let Some(chord) = host_chord(*key, text, *modifiers) {
                        let press = self.unheld(&chord);
                        if !press.is_empty() {
                            emit(KeyEvent::Press(press))?;
                        }
                        self.held.insert(id, chord);
                    }
                }
                Event::Text(text) | Event::Ime(egui::ImeEvent::Commit(text)) => {
                    for ch in text.chars() {
                        if let Some(chord) = char_chord(ch, false) {
                            let keys = self.unheld(&chord);
                            if !keys.is_empty() {
                                emit(KeyEvent::Tap(keys))?;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub(super) fn host_chord(key: Key, text: Option<&str>, modifiers: Modifiers) -> Option<Chord> {
    use Key::*;
    let pair = match key {
        Enter => ("return", false),
        Backspace | Delete | Insert => ("inst_del", key == Insert),
        Home => ("clr_home", false),
        ArrowLeft | ArrowRight => ("cursor_left_right", key == ArrowLeft),
        ArrowUp | ArrowDown => ("cursor_up_down", key == ArrowUp),
        F1 | F2 => ("f1", key == F2),
        F3 | F4 => ("f3", key == F4),
        F5 | F6 => ("f5", key == F6),
        F7 | F8 => ("f7", key == F8),
        F9 => ("run_stop", false),
        _ => {
            let ch = if let Some(text) = text {
                single_char(text)?
            } else {
                match key {
                    Space => ' ',
                    Minus => '-',
                    Quote => '\'',
                    _ => single_char(key.symbol_or_name())?,
                }
            };
            let chord = char_chord(ch, modifiers.shift)?;
            // Layout-resolved printable text with Ctrl+Alt is commonly AltGr.
            return Some(with_modifiers(
                chord,
                modifiers,
                text.is_some() && modifiers.ctrl && modifiers.alt,
            ));
        }
    };
    Some(with_modifiers(
        matrix(pair.0, pair.1 || modifiers.shift),
        modifiers,
        false,
    ))
}

fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

fn with_modifiers(mut chord: Chord, modifiers: Modifiers, altgr: bool) -> Chord {
    if modifiers.ctrl && !altgr {
        chord.insert(0, "ctrl");
    }
    if modifiers.alt && !altgr {
        chord.insert(0, "commodore");
    }
    chord
}

fn matrix(key: &'static str, shifted: bool) -> Chord {
    if shifted { vec![SHIFT, key] } else { vec![key] }
}

pub(super) fn char_chord(ch: char, shift_letter: bool) -> Option<Chord> {
    const LETTERS: [&str; 26] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r",
        "s", "t", "u", "v", "w", "x", "y", "z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    if ch.is_ascii_alphabetic() {
        return Some(matrix(
            LETTERS[(ch.to_ascii_lowercase() as u8 - b'a') as usize],
            shift_letter,
        ));
    }
    if ch.is_ascii_digit() {
        return Some(vec![DIGITS[(ch as u8 - b'0') as usize]]);
    }
    let (name, shift) = match ch {
        '!' => ("1", true),
        '"' => ("2", true),
        '#' => ("3", true),
        '$' => ("4", true),
        '%' => ("5", true),
        '&' => ("6", true),
        '\'' => ("7", true),
        '(' => ("8", true),
        ')' => ("9", true),
        '<' => ("comma", true),
        '>' => ("period", true),
        '?' => ("slash", true),
        '[' => ("colon", true),
        ']' => ("semicolon", true),
        '@' => ("at", false),
        '+' => ("plus", false),
        '-' => ("minus", false),
        '*' => ("star", false),
        '=' => ("equals", false),
        ':' => ("colon", false),
        ';' => ("semicolon", false),
        '.' => ("period", false),
        ',' => ("comma", false),
        '/' => ("slash", false),
        '£' | '\\' => ("pound", false),
        '^' | '↑' => ("arrow_up", false),
        '`' | '_' | '←' => ("arrow_left", false),
        ' ' => ("space", false),
        '\n' | '\r' => ("return", false),
        _ => return petscii::for_character(ch),
    };
    Some(matrix(name, shift))
}

#[cfg(test)]
mod tests {
    #[test]
    fn virtual_shifts_preview_and_send_the_matching_graphic() {
        let mut keyboard = KeyboardCapture::default();
        for (modifier, matrix, glyph) in [
            ("left_shift", "commodore", petscii::legend("s", false, true).unwrap()),
            ("right_shift", "right_shift", '♥'),
            ("commodore", "commodore", petscii::legend("s", false, true).unwrap()),
        ] {
            keyboard.mouse_modifiers.push(modifier);
            assert_eq!(keyboard.graphic_legend("s"), Some(glyph));
            assert_eq!(keyboard.click_chord("s"), [matrix, "s"]);
            assert_eq!(keyboard.click_chord("s"), ["s"]);
        }
        keyboard.mouse_modifiers.push("left_shift");
        assert_eq!(keyboard.click_chord("1"), ["left_shift", "1"]);
        keyboard.mouse_modifiers.push("commodore");
        assert_eq!(keyboard.click_chord("1"), ["commodore", "1"]);
        assert_eq!(keyboard.mapping.set_shift_lock(true), Some(KeyEvent::Press(vec![SHIFT])));
        for _ in 0..2 {
            assert_eq!(keyboard.graphic_legend("s"), Some('♥'));
            assert_eq!(keyboard.click_chord("s"), ["s"]);
            assert!(keyboard.mouse_selected("shift_lock"));
        }
        assert_eq!(keyboard.mapping.set_shift_lock(false), Some(KeyEvent::Release(vec![SHIFT])));
    }

    #[test]
    fn shift_lock_and_host_chords_share_left_shift() {
        let mut map = KeyMap::default();
        map.held.insert(Key::A, vec![SHIFT, "a"]);
        assert_eq!(map.set_shift_lock(true), None);
        let chord = map.held.remove(&Key::A).unwrap();
        assert_eq!(map.unheld(&chord), ["a"]);
        assert_eq!(map.unheld(&[SHIFT, "b"]), ["b"]);
        map.held.insert(Key::B, vec![SHIFT, "b"]);
        assert_eq!(map.set_shift_lock(false), None);
        let chord = map.held.remove(&Key::B).unwrap();
        assert_eq!(map.unheld(&chord), [SHIFT, "b"]);
    }

    #[test]
    fn virtual_cursor_keys_match_host_arrows() {
        let mut keyboard = KeyboardCapture::default();
        for (key, arrow) in [
            ("cursor_left", Key::ArrowLeft),
            ("cursor_up", Key::ArrowUp),
            ("cursor_down", Key::ArrowDown),
            ("cursor_right", Key::ArrowRight),
        ] {
            assert_eq!(Some(keyboard.click_chord(key)), host_chord(arrow, None, Modifiers::NONE));
        }
        keyboard.mouse_modifiers.push("right_shift");
        assert_eq!(keyboard.click_chord("cursor_up"), ["right_shift", "cursor_up_down"]);
        assert_eq!(keyboard.click_chord("cursor_down"), ["cursor_up_down"]);
    }

    #[test]
    fn visual_function_keys_send_the_c64_matrix_chords() {
        let mut keyboard = KeyboardCapture::default();
        for (odd, even) in [("f1", "f2"), ("f3", "f4"), ("f5", "f6"), ("f7", "f8")] {
            assert_eq!(keyboard.click_chord(odd), [odd]);
            assert_eq!(keyboard.click_chord(even), [SHIFT, odd]);
            keyboard.mouse_modifiers.push("right_shift");
            assert_eq!(keyboard.click_chord(even), ["right_shift", odd]);
        }
    }

    #[test]
    fn backtick_and_shift_minus_send_c64_left_arrow() {
        for (key, text, modifiers) in [
            (Key::Backtick, "`", Modifiers::NONE),
            (Key::Minus, "_", Modifiers::SHIFT),
        ] {
            assert_eq!(host_chord(key, Some(text), modifiers), Some(vec!["arrow_left"]));
        }
    }

    use super::*;
    use KeyEvent::{Press, Release, Tap};

    fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn translate(events: &[Event]) -> Vec<KeyEvent> {
        let mut output = vec![];
        KeyMap::default()
            .translate(events, |event| {
                output.push(event);
                Ok(())
            })
            .unwrap();
        output
    }

    #[test]
    fn quick_keys_require_link_and_opt_in_and_ignore_repeats() {
        let mut capture = KeyboardCapture::default();
        let mut raw = RawInput { focused: true, ..Default::default() };
        for (linked, enabled) in [(false, true), (true, false), (true, true)] {
            capture.checkpoint_linked = linked;
            capture.checkpoint_keys = enabled;
            for (code, load) in [(Key::F6, false), (Key::F8, true)] {
                for (pressed, first) in [(true, true), (true, false), (false, false)] {
                    raw.events = vec![key(code, pressed, Modifiers::NONE)];
                    capture.capture_keys(&mut raw);
                    assert_eq!(raw.events.is_empty(), linked && enabled);
                    assert_eq!(capture.checkpoint_load.take(), (linked && enabled && first).then_some(load));
                }
            }
        }
    }

    #[test]
    fn disk_shortcuts_are_scoped_and_ignore_repeats() {
        let mut capture=KeyboardCapture::default();
        let mut raw=RawInput{focused:true,..Default::default()};
        for enabled in [false,true]{
            capture.disk_shortcuts=enabled;
            for (k,next) in [(Key::ArrowLeft,false),(Key::ArrowRight,true)]{
                for (pressed,trigger) in [(true,true),(true,false),(false,false)]{
                    raw.events=vec![key(k,pressed,if pressed{Modifiers::ALT}else{Modifiers::NONE})];
                    capture.capture_keys(&mut raw);
                    assert_eq!(raw.events.is_empty(),enabled);
                    assert_eq!(capture.disk_step.take(),(trigger && enabled).then_some(next));
                }
            }
        }
    }

    #[test]
    fn alt_f2_is_consumed_once_and_plain_f2_is_preserved() {
        let mut capture = KeyboardCapture::default();
        let mut raw = RawInput { focused: true, ..Default::default() };
        for (pressed, modifiers, triggered) in [
            (true, Modifiers::ALT, true),
            (true, Modifiers::ALT, false),
            (false, Modifiers::NONE, false),
        ] {
            raw.events = vec![key(Key::F2, pressed, modifiers)];
            capture.capture_keys(&mut raw);
            assert!(raw.events.is_empty());
            assert_eq!(std::mem::take(&mut capture.screenshot), triggered);
        }
        raw.events = vec![key(Key::F2, true, Modifiers::NONE)];
        capture.capture_keys(&mut raw);
        assert_eq!(raw.events.len(), 1);
    }

    #[test]
    fn quick_macro_shortcuts_consume_only_assigned_focused_keys() {
        let mut capture = KeyboardCapture { quick_mask: 1 << 2, ..Default::default() };
        let mut input = RawInput {
            focused: true, events: vec![key(Key::Num2, true, Modifiers::ALT),
                Event::Text("2".into()), key(Key::Num3, true, Modifiers::ALT)], ..Default::default()
        };
        capture.capture_keys(&mut input);
        assert_eq!(capture.quick_slot.take(), Some(2));
        assert!(matches!(&input.events[..], [Event::Key { key: Key::Num3, .. }]));
        input.focused = false;
        input.events = vec![key(Key::Num2, true, Modifiers::ALT)];
        capture.capture_keys(&mut input);
        assert!(capture.quick_slot.is_none());
    }

    #[test]
    fn native_viewer_captures_its_own_input_before_widgets_and_ignores_root_focus_loss() {
        let ctx = egui::Context::default();
        let viewer = egui::ViewportId::from_hash_of("viewer");
        let capture = KeyboardCapture::for_viewer(&ctx, viewer);
        let second = egui::ViewportId::from_hash_of("second");
        let other = KeyboardCapture::for_viewer(&ctx, second);
        let client = UltimateClient::new("127.0.0.1", 80, "").unwrap();
        capture.lock().unwrap().worker =
            Some(Keyboard::start(Arc::new(client), waker(&ctx)).unwrap());
        let escape_reaches_widgets = |viewport_id, focused| {
            let mut raw = RawInput {
                viewport_id,
                focused,
                events: vec![key(Key::Escape, true, Modifiers::NONE)],
                ..Default::default()
            };
            raw.viewports.entry(viewport_id).or_default().focused = Some(focused);
            let mut reached = false;
            ctx.run_ui(raw, |ui| {
                reached |= ui.input(|i| i.key_pressed(Key::Escape));
            })
            .textures_delta
            .clear();
            reached
        };
        assert!(escape_reaches_widgets(egui::ViewportId::ROOT, true));
        escape_reaches_widgets(egui::ViewportId::ROOT, false);
        assert_eq!(
            capture.lock().unwrap().worker.as_ref().unwrap().status(),
            KeyboardStatus::Active
        );
        // A worker started for mouse clicks alone leaves host keys available to the viewer.
        assert!(escape_reaches_widgets(viewer, true));
        capture.lock().unwrap().capture_host = true;
        assert!(escape_reaches_widgets(second, true));
        assert!(!capture.lock().unwrap().escape_down);
        assert!(!escape_reaches_widgets(viewer, true));
        assert!(!other.lock().unwrap().escape_down);
        assert!(capture.lock().unwrap().escape_down);
        capture.lock().unwrap().shutdown();
        drop(capture);
        assert!(escape_reaches_widgets(viewer, true));
    }

    #[test]
    fn maps_the_typed_layout_character_and_releases_by_physical_key() {
        let mut events = vec![];
        let mut expected = vec![];
        for (physical, logical, text, mods, chord) in [
            (
                Key::Quote,
                Key::Quote,
                "\"",
                Modifiers::SHIFT,
                vec![SHIFT, "2"],
            ),
            (Key::Num2, Key::Num2, "@", Modifiers::SHIFT, vec!["at"]),
            (Key::Num8, Key::Num8, "*", Modifiers::SHIFT, vec!["star"]),
            (
                Key::Slash,
                Key::Questionmark,
                "?",
                Modifiers::SHIFT,
                vec![SHIFT, "slash"],
            ),
            (Key::Q, Key::A, "a", Modifiers::NONE, vec!["a"]),
            (Key::Num4, Key::Num4, "4", Modifiers::NONE, vec!["4"]),
            (Key::B, Key::B, "B", Modifiers::SHIFT, vec![SHIFT, "b"]),
        ] {
            for _ in 0..2 {
                // includes native repeats, still reported as repeat=false in raw_input_hook
                events.push(Event::Key {
                    key: logical,
                    physical_key: Some(physical),
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                });
                events.push(Event::Text(text.into()));
            }
            events.push(key(physical, false, Modifiers::NONE));
            expected.push(Press(chord.clone()));
            expected.push(Release(chord));
        }
        assert_eq!(translate(&events), expected);
    }

    #[test]
    fn holds_shared_matrix_modifiers_until_the_last_chord_is_released() {
        assert_eq!(
            translate(&[
                key(Key::ArrowLeft, true, Modifiers::NONE),
                key(Key::F2, true, Modifiers::NONE),
                key(Key::ArrowLeft, false, Modifiers::NONE),
                key(Key::F2, false, Modifiers::NONE),
            ]),
            [
                Press(vec![SHIFT, "cursor_left_right"]),
                Press(vec!["f1"]),
                Release(vec!["cursor_left_right"]),
                Release(vec![SHIFT, "f1"])
            ]
        );
        assert_eq!(
            host_chord(Key::Num1, None, Modifiers::CTRL),
            Some(vec!["ctrl", "1"])
        );
        assert_eq!(
            host_chord(Key::A, None, Modifiers::ALT),
            Some(vec!["commodore", "a"])
        );
        assert_eq!(
            host_chord(Key::Home, None, Modifiers::SHIFT),
            Some(vec![SHIFT, "clr_home"])
        );
    }

    #[test]
    fn restore_is_only_tapped_once_and_clipboard_text_is_never_typed() {
        assert_eq!(
            translate(&[
                key(Key::F12, true, Modifiers::NONE),
                key(Key::F12, true, Modifiers::NONE),
                key(Key::F12, false, Modifiers::NONE),
                Event::Paste("load\n".into()),
                Event::Text("123".into()),
                key(Key::Enter, true, Modifiers::NONE),
                key(Key::Enter, false, Modifiers::NONE),
            ]),
            [
                Tap(vec!["restore"]),
                Tap(vec!["1"]),
                Tap(vec!["2"]),
                Tap(vec!["3"]),
                Press(vec!["return"]),
                Release(vec!["return"])
            ]
        );
    }

    #[test]
    fn capture_consumes_shortcuts_and_text_but_preserves_pointer_input() {
        let mut raw = RawInput {
            events: vec![
                key(Key::F5, true, Modifiers::NONE),
                key(Key::F5, false, Modifiers::NONE),
                Event::Copy,
                Event::Cut,
                Event::Paste("private".into()),
                Event::Text("?".into()),
                Event::PointerGone,
            ],
            ..Default::default()
        };
        let mut sent = vec![];
        assert_eq!(
            route(&mut raw, true, &mut false, |events| {
                sent = translate(events);
                Ok(())
            }),
            Route::Captured
        );
        assert_eq!(
            sent,
            [
                Press(vec!["f5"]),
                Release(vec!["f5"]),
                Tap(vec![SHIFT, "slash"])
            ]
        );
        assert_eq!(raw.events, [Event::PointerGone]);
        let mut output = egui::Context::default().run_ui(raw, |ui| {
            assert!(!ui.input(|i| i.key_pressed(Key::F5)));
        });
        output.textures_delta.clear();
    }

    #[test]
    fn escape_releases_and_consumes_auto_repeats_through_key_up() {
        let mut latch = false;
        for (active, pressed, expected) in [
            (true, true, Route::Release(None)),
            (false, true, Route::Captured),
            (false, false, Route::Captured),
            (false, true, Route::Host),
        ] {
            let mut raw = RawInput {
                events: vec![key(Key::Escape, pressed, Modifiers::NONE)],
                ..Default::default()
            };
            assert_eq!(
                route(&mut raw, active, &mut latch, |_| panic!(
                    "escaped input forwarded"
                )),
                expected
            );
            assert_eq!(raw.events.is_empty(), expected != Route::Host);
        }
    }

    #[test]
    fn focus_loss_or_minimize_discards_even_keys_in_the_same_batch() {
        let mut cases = [
            RawInput::default(),
            RawInput::default(),
            RawInput::default(),
        ];
        cases[0].focused = false;
        cases[1].events.push(Event::WindowFocused(false));
        let viewport = cases[2].viewport_id;
        cases[2].viewports.get_mut(&viewport).unwrap().minimized = Some(true);
        for mut raw in cases {
            raw.events.push(key(Key::A, true, Modifiers::NONE));
            let mut latch = true;
            assert_eq!(
                route(&mut raw, true, &mut latch, |_| panic!(
                    "unfocused input forwarded"
                )),
                Route::Release(None)
            );
            assert!(!latch);
            assert!(!raw.events.iter().any(|e| matches!(e, Event::Key { .. })));
        }
    }
}
