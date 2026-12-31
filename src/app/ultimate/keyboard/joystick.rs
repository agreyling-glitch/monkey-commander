//! Live View joystick bindings. The shared input worker owns the HTTP state.
use super::*;
use monkey_commander_infra::ultimate::keyboard::JOYSTICK_INPUTS;
use std::time::{Duration, Instant};

use crate::config::JoystickSource as Source;

#[derive(Default)]
struct Pad {
    state: Option<u8>,
    blocked: u8,
    retry: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Joysticks {
    bindings: [Source; 2],
    pads: [Pad; 4],
    keys: u8,
    last: [u8; 2],
}

fn directions(mut mask: u8) -> u8 {
    for pair in [3, 12] {
        if mask & pair == pair {
            mask &= !pair;
        }
    }
    mask
}

#[cfg(windows)]
fn gamepad(buttons: u16, x: i16, y: i16, previous: u8) -> u8 {
    use windows_sys::Win32::UI::Input::XboxController::*;
    let mut mask = 0;
    for (i, button) in [
        XINPUT_GAMEPAD_DPAD_UP,
        XINPUT_GAMEPAD_DPAD_DOWN,
        XINPUT_GAMEPAD_DPAD_LEFT,
        XINPUT_GAMEPAD_DPAD_RIGHT,
        XINPUT_GAMEPAD_A,
        XINPUT_GAMEPAD_B,
        XINPUT_GAMEPAD_X,
    ]
    .iter()
    .enumerate()
    {
        if buttons & button != 0 {
            mask |= 1 << i;
        }
    }
    // D-pad takes precedence. Separate engage/release thresholds avoid stick chatter.
    if mask & 15 == 0 {
        for (i, value) in [y as i32, -(y as i32), -(x as i32), x as i32]
            .into_iter()
            .enumerate()
        {
            let threshold = if previous & (1 << i) != 0 {
                9000
            } else {
                14000
            };
            if value >= threshold {
                mask |= 1 << i;
            }
        }
    }
    directions(mask)
}

#[cfg(windows)]
fn read_pad(slot: usize, previous: u8) -> Option<u8> {
    use windows_sys::Win32::UI::Input::XboxController::*;
    let mut state = XINPUT_STATE::default();
    // SAFETY: XInput writes one state into the provided initialized buffer.
    if unsafe { XInputGetState(slot as u32, &mut state) } != 0 {
        return None;
    }
    let pad = state.Gamepad;
    // Bit seven is reserved for the local menu and never sent to the C64.
    let start = u8::from(pad.wButtons & XINPUT_GAMEPAD_START != 0) << 7;
    Some(gamepad(pad.wButtons, pad.sThumbLX, pad.sThumbLY, previous) | start)
}

#[cfg(not(windows))]
fn read_pad(_: usize, _: u8) -> Option<u8> {
    None
}

impl Joysticks {
    fn assign(&mut self, port: usize, source: Source) {
        if self.bindings[1 - port] == source {
            self.bindings[1 - port] = Source::Off;
        }
        self.bindings[port] = source;
    }

    fn sample(&mut self, all: bool) {
        let now = Instant::now();
        for (i, pad) in self.pads.iter_mut().enumerate() {
            if !all && !self.bindings.contains(&Source::Pad(i)) {
                continue;
            }
            if pad.retry.is_some_and(|time| time > now) {
                continue;
            }
            pad.state = read_pad(i, pad.state.unwrap_or_default());
            pad.blocked &= pad.state.unwrap_or_default();
            pad.retry = pad
                .state
                .is_none()
                .then_some(now + Duration::from_millis(750));
        }
    }

    fn current(&self) -> [u8; 2] {
        self.bindings.map(|source| match source {
            Source::Off | Source::Mouse(_) => 0,
            Source::Keys => directions(self.keys),
            Source::Pad(i) => self.pads[i].state.unwrap_or_default() & !self.pads[i].blocked & 0x7f,
        })
    }

    fn publish(&mut self, worker: &Keyboard) {
        let masks = self.current();
        if masks != self.last {
            self.last = masks;
            worker.joysticks(masks);
        }
    }

    pub(super) fn reset(&mut self) {
        self.keys = 0;
        self.last = [0; 2];
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context, worker: &Keyboard) {
        if self.bindings.iter().any(|s| matches!(s, Source::Pad(_))) {
            self.sample(false);
            self.publish(worker);
            ctx.request_repaint_after(Duration::from_millis(8));
        }
    }

    // Remove the matching text event too, or Space would fire and type on the C64.
    pub(super) fn filter(&mut self, events: &mut Vec<Event>, worker: &Keyboard) {
        if !self.bindings.contains(&Source::Keys) {
            return;
        }
        let mut swallow_text = false;
        events.retain(|event| {
            if std::mem::take(&mut swallow_text) && matches!(event, Event::Text(_)) {
                return false;
            }
            let Event::Key {
                key,
                pressed,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            let bit = match key {
                Key::ArrowUp => 1,
                Key::ArrowDown => 2,
                Key::ArrowLeft => 4,
                Key::ArrowRight => 8,
                Key::Space => 16,
                Key::Z => 32,
                Key::X => 64,
                _ => return true,
            };
            swallow_text = *pressed && bit >= 16;
            if !repeat {
                if *pressed {
                    self.keys |= bit;
                } else {
                    self.keys &= !bit;
                }
                self.publish(worker);
            }
            false
        });
    }
}

fn port_button(ui: &mut Ui, port: usize, source: &str, selected: bool) -> Response {
    let label = if port == 0 {
        tr!("Порт 1", "Port 1")
    } else {
        tr!("Порт 2", "Port 2")
    };
    let (rect, response) = ui.allocate_exact_size(vec2(76., 29.), Sense::click());
    let focus = response.hovered() || response.has_focus();
    let fill = if selected {
        BLUE()
    } else if focus {
        BLUE_SOFT()
    } else {
        INPUT_BG()
    };
    let ink = if selected {
        crate::theme::on_accent(fill)
    } else {
        TEXT()
    };
    let outline = if focus || selected { BLUE() } else { FIELD_BORDER() };
    let painter = ui.painter();
    painter.rect(
        rect,
        rad(6.),
        fill,
        Stroke::new(if focus { 2. } else { 1. }, outline),
        egui::StrokeKind::Inside,
    );
    if selected {
        let check =
            Rect::from_center_size(pos2(rect.left() + 13., rect.center().y), vec2(14., 14.));
        icons::glyph(painter, check, Glyph::Check, ink);
    }
    painter.text(
        rect.center() + vec2(if selected { 7. } else { 0. }, 0.),
        Align2::CENTER_CENTER,
        label,
        semibold(13.),
        ink,
    );
    let name = format!("{source} · {label}");
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, &name)
    });
    response.on_hover_text(name)
}

impl KeyboardCapture {
    #[cfg(test)]
    pub(in crate::app::ultimate) fn test_menu_buttons(&mut self, buttons: u8) {
        for (slot, pad) in self.joysticks.pads.iter_mut().enumerate() {
            pad.state = (slot == 0).then_some(buttons);
            pad.retry = Some(Instant::now() + Duration::from_secs(60));
        }
    }

    // A held Select or Back button must not fire the joystick when play resumes.
    pub(in crate::app::ultimate) fn block_menu_buttons(&mut self) {
        for pad in &mut self.joysticks.pads {
            pad.blocked = pad.state.unwrap_or_default();
        }
    }

    pub(in crate::app::ultimate) fn menu_buttons(&mut self) -> u8 {
        self.joysticks.sample(true);
        self.joysticks.pads.iter().filter_map(|pad| pad.state).fold(0, |buttons, state| buttons | state)
    }

    pub(in crate::app::ultimate) fn joystick_summary(&self) -> String {
        let [one, two] = self.joysticks.bindings.map(|source| match source {
            Source::Off => tr!("Выкл.", "Off").to_owned(),
            Source::Mouse(_) => "1351".to_owned(),
            Source::Keys => tr!("Клавиши", "Keys").to_owned(),
            Source::Pad(slot) => {
                let number = slot + 1;
                if !source.assignable() {
                    trf!("XInput {number} (только Windows)", "XInput {number} (Windows only)")
                } else if self.joysticks.pads[slot].state.is_some() {
                    format!("XInput {number}")
                } else {
                    trf!("XInput {number} отключён", "XInput {number} offline")
                }
            }
        });
        format!("P1: {one}  ·  P2: {two}")
    }

    pub(in crate::app::ultimate) fn ports(&self) -> [Source; 2] {
        self.joysticks.bindings
    }

    pub(in crate::app::ultimate) fn restore_ports(&mut self, bindings: [Source; 2]) {
        if self.joysticks.bindings != bindings {
            if self.mouse_active() || self.joysticks.last != [0; 2] {
                self.uncapture();
            }
            self.joysticks.bindings = bindings;
        }
    }

    pub(in crate::app::ultimate) fn copy_ports(&mut self, other: &Self) {
        self.joysticks.bindings = other.joysticks.bindings;
    }

    pub(in crate::app::ultimate) fn joystick_menu(&mut self, ui: &mut Ui) {
        self.joysticks.sample(true);
        ui.ctx().request_repaint_after(Duration::from_millis(150));
        let mut selected = None;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr!("Назначения ПК", "PC assignments"))
                    .font(semibold(13.))
                    .color(TEXT()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(tr!("Автосохранение", "Saved automatically")).font(regular(11.5)).color(TEXT_SOFT()));
                let (check, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                icons::glyph(ui.painter(), check, Glyph::Check, BLUE());
            });
        });
        let mouse = match self.joysticks.bindings[0] {
            Source::Mouse(speed) => Source::Mouse(speed),
            _ => Source::Mouse(5),
        };
        for source in [
            Source::Pad(0),
            Source::Pad(1),
            Source::Pad(2),
            Source::Pad(3),
            Source::Keys,
            mouse,
            Source::Off,
        ] {
            if !source.assignable() {
                continue;
            }
            let (name, status, color, icon) = match source {
                Source::Mouse(_) => (
                    tr!("Мышь 1351", "1351 mouse").to_owned(),
                    "",
                    TEXT(),
                    Glyph::Desktop,
                ),
                Source::Off => (tr!("Выкл.", "Off").to_owned(), "", MUTED(), Glyph::Close),
                Source::Keys => (
                    tr!("Клавиши", "Keyboard keys").to_owned(),
                    "",
                    TEXT(),
                    Glyph::Keyboard,
                ),
                Source::Pad(i) => {
                    let online = self.joysticks.pads[i].state.is_some();
                    if !online && i > 0 && !self.joysticks.bindings.contains(&source) {
                        continue;
                    }
                    let status = if online {
                        tr!("Подключён", "Connected")
                    } else {
                        tr!("Нет связи", "Offline")
                    };
                    (
                        format!("XInput {}", i + 1),
                        status,
                        if !online {
                            MUTED()
                        } else if crate::theme::is_dark() {
                            GREEN
                        } else {
                            Color32::from_rgb(18, 116, 73)
                        },
                        Glyph::Game,
                    )
                }
            };
            ui.push_id(source, |ui| {
                ui.horizontal(|ui| {
                    let assigned = source != Source::Off && self.joysticks.bindings.contains(&source);
                    let height = if status.is_empty() { 32. } else { 42. };
                    let (r, _) = ui.allocate_exact_size(
                        vec2((ui.available_width() - 166.).max(120.), height),
                        Sense::hover(),
                    );
                    let p = ui.painter();
                    icons::glyph(
                        p,
                        Rect::from_center_size(pos2(r.left() + 13., r.center().y), vec2(19., 19.)),
                        icon,
                        if assigned && status.is_empty() { BLUE() } else { color },
                    );
                    let x = r.left() + 31.;
                    p.text(
                        pos2(x, r.center().y - if status.is_empty() { 0. } else { 8. }),
                        Align2::LEFT_CENTER,
                        &name,
                        semibold(13.),
                        TEXT(),
                    );
                    if !status.is_empty() {
                        p.circle_filled(pos2(x + 3., r.center().y + 10.), 3., color);
                        p.text(
                            pos2(x + 11., r.center().y + 10.),
                            Align2::LEFT_CENTER,
                            status,
                            regular(12.),
                            color,
                        );
                    }
                    for port in 0..2 {
                        if source == mouse && port == 1 {
                            ui.add_sized(
                                vec2(76., 29.),
                                egui::Label::new(RichText::new("—").color(MUTED())),
                            )
                            .on_hover_text(tr!("Только порт 1", "1351 uses port 1 only"));
                            continue;
                        }
                        if port_button(ui, port, &name, self.joysticks.bindings[port] == source)
                            .clicked()
                        {
                            selected = Some((port, source));
                        }
                    }
                });
            });
        }
        if let Some((port, source)) = selected {
            if self.joysticks.bindings[port] != source {
                self.uncapture();
                self.joysticks.assign(port, source);
                self.released_until_blur = false;
            }
        }
        if let Source::Mouse(speed) = &mut self.joysticks.bindings[0] {
            ui.horizontal(|ui| {
                ui.label(tr!("Чувствительность", "Mouse sensitivity"));
                ui.add(egui::Slider::new(speed, 1..=10));
            });
            ui.small(tr!(
                "Щёлкните по экрану C64 для захвата. Esc — отпустить.",
                "Click the C64 picture to capture. Press Esc to release."
            ));
        }
        menu_sep(ui);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr!("Сигналы", "Live input"))
                    .font(semibold(13.))
                    .color(TEXT()),
            );
            if self.released_until_blur && ui.button(tr!("Включить ввод", "Resume input")).clicked()
            {
                self.released_until_blur = false;
            }
        });
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            for (i, source) in self.joysticks.bindings.iter().enumerate() {
                input_monitor(ui, width, i, *source, self.joysticks.last[i]);
            }
        });
        ui.add_space(2.);
    }
}

fn input_monitor(ui: &mut Ui, width: f32, port: usize, source: Source, mask: u8) {
    let (r, response) = ui.allocate_exact_size(vec2(width, 87.), Sense::hover());
    let p = ui.painter();
    let active = source != Source::Off && source.assignable();
    let ink = if active { TEXT() } else { MUTED() };
    p.rect(
        r,
        rad(7.),
        INPUT_BG(),
        Stroke::new(1., if mask != 0 { BLUE() } else { FIELD_BORDER() }),
        egui::StrokeKind::Inside,
    );
    let name = match source {
        Source::Mouse(_) => "1351".to_owned(),
        Source::Keys => tr!("Клавиши", "Keyboard").to_owned(),
        Source::Pad(i) => format!("XInput {}", i + 1),
        Source::Off => tr!("Выкл.", "Off").to_owned(),
    };
    p.text(
        r.left_top() + vec2(10., 15.),
        Align2::LEFT_CENTER,
        format!("P{} · {name}", port + 1),
        semibold(12.5),
        ink,
    );
    if matches!(source, Source::Mouse(_)) {
        p.text(
            r.center() + vec2(0., 9.),
            Align2::CENTER_CENTER,
            tr!("Мышь · порт 1", "Mouse · Port 1"),
            regular(12.),
            TEXT_SOFT(),
        );
        return;
    }
    let center = r.left_top() + vec2(32., 53.);
    for (bit, offset) in [vec2(0., -1.), vec2(0., 1.), vec2(-1., 0.), vec2(1., 0.)]
        .into_iter()
        .enumerate()
    {
        let key = Rect::from_center_size(center + offset * 14., vec2(14., 14.));
        let lit = mask & (1 << bit) != 0;
        p.rect_filled(key, 2., if lit { BLUE() } else { TRACK() });
        let tip = key.center() + offset * 3.;
        let base = key.center() - offset * 2.;
        let side = vec2(-offset.y, offset.x) * 3.5;
        p.add(egui::Shape::convex_polygon(
            vec![tip, base + side, base - side],
            if lit {
                crate::theme::on_accent(BLUE())
            } else {
                MUTED()
            },
            Stroke::NONE,
        ));
    }
    p.rect_filled(Rect::from_center_size(center, vec2(14., 14.)), 0., TRACK());
    let labels = match source {
        Source::Keys => ["Sp", "Z", "X"],
        Source::Pad(_) => ["A", "B", "X"],
        Source::Off | Source::Mouse(_) => ["1", "2", "3"],
    };
    for (i, label) in labels.iter().enumerate() {
        let c = pos2(r.right() - 65. + i as f32 * 25., center.y);
        let lit = mask & (16 << i) != 0;
        let fill = if lit { GREEN } else { TRACK() };
        p.circle_filled(c, 11., fill);
        p.text(
            c,
            Align2::CENTER_CENTER,
            *label,
            semibold(11.5),
            if lit {
                crate::theme::on_accent(fill)
            } else {
                ink
            },
        );
    }
    let held: Vec<_> = JOYSTICK_INPUTS
        .iter()
        .enumerate()
        .filter_map(|(bit, name)| (mask & (1 << bit) != 0).then_some(*name))
        .collect();
    let hint = match source {
        Source::Keys => tr!(
            "Стрелки · Пробел / Z / X — огонь 1–3",
            "Arrow keys · Space / Z / X for fire 1–3"
        ),
        Source::Pad(_) if !source.assignable() => tr!(
            "XInput доступен только в Windows. Выберите другой источник выше.",
            "XInput requires Windows. Choose a different source above."
        ),
        Source::Pad(_) => tr!(
            "Крестовина / левый стик · A / B / X — огонь 1–3",
            "D-pad / left stick · A / B / X for fire 1–3"
        ),
        Source::Off | Source::Mouse(_) => tr!("Выберите источник выше", "Choose a source above"),
    };
    response.on_hover_text(if held.is_empty() {
        hint.to_owned()
    } else {
        format!("{hint}\n{}", held.join(" + "))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn xbox_joystick_maps_axes_buttons_and_dead_zone() {
        use windows_sys::Win32::UI::Input::XboxController::*;
        assert_eq!(
            gamepad(
                XINPUT_GAMEPAD_A | XINPUT_GAMEPAD_B | XINPUT_GAMEPAD_X,
                0,
                0,
                0
            ),
            112
        );
        assert_eq!(gamepad(0, i16::MIN, i16::MAX, 0), 5);
        assert_eq!(gamepad(0, 10000, 0, 0), 0);
        assert_eq!(gamepad(0, 10000, 0, 8), 8);
        assert_eq!(gamepad(0, 8000, 0, 8), 0);
        assert_eq!(
            gamepad(
                XINPUT_GAMEPAD_DPAD_DOWN | XINPUT_GAMEPAD_DPAD_RIGHT,
                -32000,
                32000,
                0
            ),
            10
        );
    }

    #[test]
    fn controller_start_and_held_menu_buttons_never_reach_the_c64() {
        let mut capture = KeyboardCapture::default();
        capture.joysticks.assign(1, Source::Pad(0));
        capture.test_menu_buttons(128 | 16);
        assert_eq!(capture.joysticks.current(), [0, 16]);
        capture.block_menu_buttons();
        assert_eq!(capture.joysticks.current(), [0, 0]);
        capture.test_menu_buttons(128 | 16 | 8);
        assert_eq!(capture.joysticks.current(), [0, 8]);
    }

    #[test]
    fn joystick_sources_move_between_ports_and_disconnect_to_neutral() {
        let mut sticks = Joysticks::default();
        sticks.keys = 3 | 16;
        sticks.pads[0].state = Some(9);
        assert_eq!(sticks.current(), [0, 0]);
        sticks.assign(1, Source::Pad(0));
        sticks.assign(0, Source::Keys);
        assert_eq!(sticks.current(), [16, 9]);
        sticks.assign(0, Source::Pad(0));
        assert_eq!(sticks.current(), [9, 0]);
        sticks.pads[0].state = None;
        assert_eq!(sticks.current(), [0, 0]);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a connected Windows XInput controller"]
    fn xbox_hardware_detected() {
        let mut sticks = Joysticks::default();
        sticks.sample(true);
        let slot = sticks
            .pads
            .iter()
            .position(|p| p.state.is_some())
            .expect("No XInput controller connected");
        sticks.assign(1, Source::Pad(slot));
        println!(
            "XInput {} mapped to port 2: {:?}",
            slot + 1,
            sticks.current()
        );
    }
}
