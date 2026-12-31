//! Send keyboard taps to one explicitly selected Ultimate. Compile the whole
//! script before sending so an unsupported character cannot leave half a line.
use super::*;
use crate::config::QuickCommand;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub(super) const TITLE: &str = "Quick Commands…";
const SPECIAL: &[&str] = &[
    "RETURN", "CLEAR", "HOME", "RUN/STOP", "RESTORE", "F1", "F2", "F3", "F4", "F5", "F6", "F7",
    "F8",
];
const MAX_BYTES: usize = 65536;

pub(super) fn slot(key: egui::Key) -> Option<u8> {
    use egui::Key::*;
    [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9]
        .iter()
        .position(|k| *k == key)
        .map(|i| i as u8 + 1)
}

pub(super) fn shortcut_mask(commands: &[QuickCommand]) -> u16 {
    commands
        .iter()
        .filter(|c| (1..=9).contains(&c.shortcut))
        .fold(0, |mask, c| mask | (1 << c.shortcut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Step::*;

    fn test_panel(current: Option<QuickCommand>) -> Panel {
        Panel::new(
            UltimateTarget {
                accent: None,
                name: "Desk".into(),
                site: Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
                http_port: 80,
                live: Default::default(),
                wake: None,
                client: Arc::new(UltimateClient::new("127.0.0.1", 80, "").unwrap()),
            },
            current,
        )
    }

    #[test]
    fn clicking_command_text_selects_without_running() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let command = QuickCommand {
            name: "New BASIC program".into(),
            text: "NEW".into(), // Running this would request confirmation.
            ..Default::default()
        };
        let mut panel = test_panel(None);
        let frame = |panel: &mut Panel, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300., 100.))),
                    events,
                    ..Default::default()
                },
                |ui| panel.list(ui, std::slice::from_ref(&command), false),
            );
            output.textures_delta.clear();
            output.shapes
        };
        let pos = frame(&mut panel, vec![])
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == command.name => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap();
        for pressed in [true, false] {
            let _ = frame(
                &mut panel,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert!(panel.original.as_ref() == Some(&command));
        assert!(panel.confirm_new.is_none() && panel.job.is_none());
    }

    #[test]
    fn drawer_keeps_action_buttons_inside_clip_rect() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let mut commands = config::Settings::default().quick_commands;
        let mut panel = test_panel(commands.first().cloned());
        panel.progress = 1.;
        panel.edit_tab = true;
        for width in [960., 540.] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 480.))),
                    ..Default::default()
                },
                |ui| {
                    Drawer {
                        panel: &mut panel,
                        commands: &mut commands,
                        changed: &mut false,
                        height: &mut Some(340.),
                    }
                    .show(ui, ui.max_rect(), false);
                },
            );
            out.textures_delta.clear();
            for label in ["Send to C64", "Save"] {
                let center = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == label => {
                            Some(t.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                    .unwrap();
                assert!(
                    out.shapes
                        .iter()
                        .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                    if r.rect.contains(center) && r.rect.height() == ACTION_HEIGHT
                        && s.clip_rect.contains_rect(r.rect))),
                    "clipped {label} at width {width}"
                );
            }
        }
    }

    #[test]
    fn editor_fits_the_default_window_and_rejects_shortcut_conflicts() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let mut commands = config::Settings::default().quick_commands;
        let mut p = test_panel(commands.first().cloned());
        p.draft.shortcut = 3;
        p.draft.favorite = true;
        p.save(&mut commands).unwrap();
        p.select(Some(commands[1].clone()));
        p.draft.shortcut = 3;
        assert!(p.save(&mut commands).is_err());
        assert_eq!(shortcut_mask(&commands), 1 << 3);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(825., 565.))),
                ..Default::default()
            },
            |ui| {
                resizable_viewport(ui, |ui| {
                    assert!(!p.show(ui, &mut commands));
                })
            },
        );
        out.textures_delta.clear();
        let name_left = |command: &QuickCommand| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == command.name => Some(t.pos.x),
                    _ => None,
                })
                .expect("command name in library")
        };
        assert_eq!(name_left(&commands[0]), name_left(&commands[2]));
        for name in [
            "Paste from clipboard",
            "+ New macro",
            "Send to C64",
            "Save",
            "Alt+3",
        ] {
            assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text.contains(name) && s.clip_rect.contains_rect(t.visual_bounding_rect()))),
                "missing or clipped {name}");
        }
    }

    #[test]
    fn basic_presets_use_unshifted_letters_and_pause_after_load() {
        let presets = config::Settings::default().quick_commands;
        for c in &presets {
            script(c).unwrap();
        }
        let steps = script(&presets[0]).unwrap();
        assert_eq!(steps[0], Tap(vec!["l"]));
        assert_eq!(steps[4], Tap(vec!["left_shift", "2"]));
        assert_eq!(&steps[11..14], &[Tap(vec!["return"]), Wait(250), WaitReady]);
        assert!(script(&presets[2]).unwrap().contains(&WaitReady));
        assert!(steps.ends_with(&[
            Tap(vec!["r"]),
            Tap(vec!["u"]),
            Tap(vec!["n"]),
            Tap(vec!["return"])
        ]));
        assert_eq!(
            script(&presets[5]).unwrap(),
            [Tap(vec!["left_shift", "clr_home"])]
        );
    }

    #[test]
    fn clipboard_is_literal_and_validated_before_transmission() {
        let mut c = QuickCommand {
            literal: true,
            text: "a\r\nb".into(),
            enter: false,
            ..Default::default()
        };
        assert_eq!(
            script(&c).unwrap(),
            [
                Tap(vec!["a"]),
                Tap(vec!["return"]),
                Wait(250),
                Tap(vec!["b"])
            ]
        );
        for bad in ["10 PRINT\r\n{RESTORE}", "ABC🙂", &"a".repeat(81)] {
            c.text = bad.into();
            assert!(script(&c).is_err());
        }
        c.literal = false;
        c.text = "{WAIT 60001}\nRUN".into();
        assert!(script(&c).is_err());
        for key in SPECIAL {
            c.text = format!("{{{key}}}");
            assert_eq!(script(&c).unwrap().len(), 1);
        }
    }

    #[test]
    fn wait_ready_needs_a_stable_prompt_and_sends_no_keys_of_its_own() {
        let command = QuickCommand {
            text: "{wait ready}\r\nRUN".into(),
            ..Default::default()
        };
        let steps = script(&command).unwrap();
        assert_eq!(steps[0], WaitReady);
        let progress = Progress::default();
        let (_tx, rx) = mpsc::channel();
        let mut polls = [true, false, true, true].into_iter();
        let mut sent = Vec::new();
        send_steps(
            steps,
            rx,
            &progress,
            || {
                assert!(progress.waiting_ready.load(Ordering::Relaxed));
                assert_eq!(progress.sent.load(Ordering::Relaxed), 0);
                Ok(polls.next().unwrap())
            },
            |keys| {
                sent.push(keys);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(polls.len(), 0);
        assert_eq!(sent, [["r"], ["u"], ["n"], ["return"]]);
        assert_eq!(progress.sent.load(Ordering::Relaxed), 4);
        assert!(!progress.waiting_ready.load(Ordering::Relaxed));
    }

    #[test]
    fn wait_ready_stops_on_error_timeout_or_cancellation() {
        for cancel in [false, true] {
            let (tx, rx) = mpsc::channel();
            let progress = Progress::default();
            let result = send_steps(
                vec![WaitReady, Tap(vec!["r"])],
                rx,
                &progress,
                || {
                    if cancel {
                        tx.send(()).unwrap();
                        Ok(true)
                    } else {
                        Err("BASIC error".into())
                    }
                },
                |_| panic!("sent after failed wait"),
            );
            let why = result.unwrap_err();
            assert!(why.contains(if cancel { "Stopped." } else { "BASIC error" }));
            assert!(!progress.waiting_ready.load(Ordering::Relaxed));
        }
        let (_tx, rx) = mpsc::channel();
        assert!(
            wait_ready(&rx, Duration::from_millis(5), || Ok(false))
                .unwrap_err()
                .contains("Timed out")
        );
    }

    #[test]
    fn stop_interrupts_delays_and_failed_keys_are_not_retried() {
        let (tx, rx) = mpsc::channel();
        let n = Progress::default();
        let steps = vec![Tap(vec!["a"]), Wait(60000), Tap(vec!["b"])];
        assert!(
            send_steps(
                steps,
                rx,
                &n,
                || unreachable!(),
                |_| {
                    tx.send(()).unwrap();
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(n.sent.load(Ordering::Relaxed), 1);
        let (_tx, rx) = mpsc::channel();
        let mut attempts = 0;
        assert!(
            send_steps(
                vec![Tap(vec!["a"]), Tap(vec!["b"])],
                rx,
                &n,
                || unreachable!(),
                |_| {
                    attempts += 1;
                    Err("offline".into())
                }
            )
            .is_err()
        );
        assert_eq!(attempts, 1);
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Tap(Vec<&'static str>),
    Wait(u32),
    WaitReady,
}

fn script(c: &QuickCommand) -> Result<Vec<Step>, String> {
    if c.text.len() > MAX_BYTES {
        return Err("Split text into sections of up to 64 KiB.".into());
    }
    let text = c.text.replace("\r\n", "\n").replace('\r', "\n");
    let mut steps = Vec::new();
    let mut lines = text.split_terminator('\n').enumerate().peekable();
    while let Some((i, line)) = lines.next() {
        let number = i + 1;
        if !c.literal
            && let Some(token) = line
                .trim()
                .strip_prefix('{')
                .and_then(|s| s.strip_suffix('}'))
        {
            let token = token.trim().to_ascii_uppercase();
            if let Some(ms) = token.strip_prefix("WAIT ") {
                if ms.trim() == "READY" {
                    steps.push(Step::WaitReady);
                    continue;
                }
                let ms = ms
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n <= 60000)
                    .ok_or_else(|| {
                        format!("Line {number} needs WAIT READY or a wait of 0–60000 ms.")
                    })?;
                steps.push(Step::Wait(ms));
                continue;
            }
            let keys = match token.as_str() {
                "RETURN" => vec!["return"],
                "CLEAR" => vec!["left_shift", "clr_home"],
                "HOME" => vec!["clr_home"],
                "RUN/STOP" => vec!["run_stop"],
                "RESTORE" => vec!["restore"],
                "F1" | "F2" | "F3" | "F4" | "F5" | "F6" | "F7" | "F8" => {
                    let n = token.as_bytes()[1] - b'1';
                    let key = ["f1", "f3", "f5", "f7"][(n / 2) as usize];
                    if n % 2 == 1 {
                        vec!["left_shift", key]
                    } else {
                        vec![key]
                    }
                }
                _ => return Err(format!("Unknown key on line {number}: {token}")),
            };
            steps.push(Step::Tap(keys));
        } else {
            if line.chars().count() > 80 {
                return Err(format!(
                    "Line {number} exceeds the C64's 80-character input limit."
                ));
            }
            for ch in line.chars() {
                let chord = keyboard::char_chord(ch, false)
                    .ok_or_else(|| format!("Unsupported character {ch:?} on line {number}."))?;
                steps.push(Step::Tap(chord));
            }
            if c.enter || lines.peek().is_some() || text.ends_with('\n') {
                steps.push(Step::Tap(vec!["return"]));
            }
        }
        if lines.peek().is_some() {
            steps.push(Step::Wait(c.delay_ms.min(60000)));
        }
    }
    if !steps.iter().any(|step| matches!(step, Step::Tap(_))) {
        return Err("Enter a command or paste text first.".into());
    }
    Ok(steps)
}

#[derive(Default)]
struct Progress {
    sent: AtomicUsize,
    waiting_ready: AtomicBool,
}

struct Job {
    cancel: mpsc::Sender<()>,
    result: Receiver<Result<(), String>>,
    progress: Arc<Progress>,
    total: usize,
}

fn wait(cancel: &Receiver<()>, delay: Duration) -> Result<(), String> {
    match cancel.recv_timeout(delay) {
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(()),
        _ => Err("Stopped. Keys already sent remain on the C64.".to_owned()),
    }
}

fn wait_ready(
    cancel: &Receiver<()>,
    timeout: Duration,
    mut ready: impl FnMut() -> Result<bool, String>,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    let mut previous = false;
    // Require two successive idle prompts so we never type into a screen
    // that was still being updated when the editor state was sampled.
    while Instant::now() < deadline {
        let current = ready().map_err(|e| format!("Stopped while waiting for READY. {e}"))?;
        wait(cancel, Duration::ZERO)?; // Stop may arrive during a memory read.
        if Instant::now() >= deadline {
            break;
        }
        if current && previous {
            return Ok(());
        }
        previous = current;
        let remaining = deadline.saturating_duration_since(Instant::now());
        wait(cancel, Duration::from_millis(250).min(remaining))?;
    }
    Err("Timed out waiting for BASIC READY. Check the C64 screen before retrying.".into())
}

fn send_steps(
    steps: Vec<Step>,
    cancel: Receiver<()>,
    progress: &Progress,
    mut ready: impl FnMut() -> Result<bool, String>,
    mut tap: impl FnMut(Vec<&'static str>) -> Result<(), String>,
) -> Result<(), String> {
    // Let Live View release held host keys before the first tap.
    wait(&cancel, Duration::from_millis(120))?;
    for step in steps {
        match step {
            Step::Wait(ms) => wait(&cancel, Duration::from_millis(ms.into()))?,
            Step::WaitReady => {
                progress.waiting_ready.store(true, Ordering::Relaxed);
                let result = wait_ready(&cancel, Duration::from_secs(60), &mut ready);
                progress.waiting_ready.store(false, Ordering::Relaxed);
                result?;
            }
            Step::Tap(keys) => {
                tap(keys)?;
                progress.sent.fetch_add(1, Ordering::Relaxed);
                wait(&cancel, Duration::from_millis(90))?;
            }
        }
    }
    Ok(())
}

// The live viewport borrows the same panel as the standalone editor. Neither
// drafts nor a running sender need to move between windows when video starts.
pub(super) struct Drawer<'a> {
    pub panel: &'a mut Panel,
    pub commands: &'a mut Vec<QuickCommand>,
    pub changed: &'a mut bool,
    pub height: &'a mut Option<f32>,
}

impl Drawer<'_> {
    pub fn show(&mut self, ui: &mut Ui, bounds: Rect, escape: bool) {
        let panel = &mut self.panel;
        let id = ui.make_persistent_id(("quick-drawer", &panel.target.site));
        let popup = egui::Popup::is_any_open(ui.ctx());
        let backdrop = ui.interact(bounds, id, Sense::click());
        let dt = ui.input(|i| i.stable_dt.min(0.05));
        let direction = if panel.closing { -1. } else { 1. };
        panel.progress = (panel.progress + direction * dt / 0.23).clamp(0., 1.);
        let t = panel.progress;
        if t < 1. {
            ui.ctx().request_repaint();
        }
        if t == 0. && panel.closing {
            ui.memory_mut(|m| m.stop_text_input());
            return;
        }
        let slide = t * t * (3. - 2. * t);
        let max_height = (bounds.height() - 8.).max(1.);
        let min_height = 210_f32.min(max_height);
        let mut height = self
            .height
            .unwrap_or_else(|| (bounds.height() * 0.71).clamp(340., 495.))
            .clamp(min_height, max_height);
        let width = (bounds.width() - 12.).min(960.);
        let edge = Rect::from_center_size(
            pos2(bounds.center().x, bounds.bottom() - height * slide + 5.),
            vec2(width, 14.),
        );
        let resize = ui
            .interact(edge.intersect(bounds), id.with("resize"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical)
            .on_hover_text("Drag to resize Quick Commands");
        if resize.dragged() && !panel.closing && t == 1. {
            height = (height - resize.drag_delta().y).clamp(min_height, max_height);
            *self.height = Some(height.round());
        }
        if resize.drag_stopped() && self.height.is_some() {
            *self.changed = true;
        }
        let origin = pos2(
            bounds.center().x - width / 2.,
            bounds.bottom() - height * slide,
        );
        let rect = Rect::from_min_size(origin, vec2(width, height));
        if !popup
            && (escape
                || (backdrop.clicked() && !backdrop.hover_pos().is_some_and(|p| rect.contains(p))))
        {
            panel.closing = true;
        }
        let mut drawer = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        drawer.set_clip_rect(bounds.intersect(rect));
        let rounding = egui::CornerRadius {
            nw: 15,
            ne: 15,
            sw: 0,
            se: 0,
        };
        let paint = drawer.painter();
        paint.rect_filled(rect, rounding, CARD());
        paint.rect_stroke(
            rect,
            rounding,
            Stroke::new(1., BLUE().gamma_multiply(0.62)),
            egui::StrokeKind::Inside,
        );
        let grip = Rect::from_center_size(pos2(rect.center().x, rect.top() + 7.), vec2(46., 3.));
        paint.rect_filled(
            grip,
            2.,
            if resize.hovered() || resize.dragged() {
                BLUE()
            } else {
                TEXT_SOFT()
            },
        );
        let inner = rect.shrink2(vec2(14., 12.));
        let mut content = drawer.new_child(egui::UiBuilder::new().max_rect(inner));
        content.set_clip_rect(inner.intersect(bounds));
        *self.changed |= panel.show(&mut content, self.commands);
        if panel.closing {
            ui.ctx().request_repaint();
        }
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(11.)).color(TEXT_SOFT()));
}

fn tool(ui: &mut Ui, glyph: Glyph, text: &str, tint: Color32) -> Response {
    let response = icon_btn(ui, glyph, tint, text).on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    response
}

const ACTION_HEIGHT: f32 = 30.;

fn action(ui: &mut Ui, label: &str, primary: bool) -> Response {
    let (bg, fg) = if primary {
        (BLUE(), crate::theme::on_accent(BLUE()))
    } else {
        (INPUT_BG(), TEXT())
    };
    ui.add(
        egui::Button::new(RichText::new(label).font(semibold(13.)).color(fg))
            .fill(bg)
            .stroke(Stroke::new(
                1.,
                if primary {
                    bg
                } else {
                    crate::theme::FIELD_BORDER()
                },
            ))
            .corner_radius(7.)
            .min_size(vec2(0., ACTION_HEIGHT)),
    )
}

pub(in crate::app) struct Panel {
    query: String,
    progress: f32,
    closing: bool,
    edit_tab: bool,
    target: UltimateTarget,
    original: Option<QuickCommand>,
    draft: QuickCommand,
    focus: bool,
    job: Option<Job>,
    message: String,
    delete: bool,
    confirm_new: Option<QuickCommand>,
}

impl Panel {
    pub(super) fn new(target: UltimateTarget, current: Option<QuickCommand>) -> Self {
        Self {
            target,
            draft: current.clone().unwrap_or_default(),
            original: current,
            focus: false,
            query: String::new(),
            progress: 0.,
            closing: false,
            edit_tab: false,
            job: None,
            message: String::new(),
            delete: false,
            confirm_new: None,
        }
    }

    pub(super) fn matches(&self, t: &UltimateTarget) -> bool {
        Arc::ptr_eq(&self.target.client, &t.client)
    }

    pub(super) fn reopen(&mut self) {
        self.focus = true;
        self.closing = false;
    }

    pub(super) fn toggle(&mut self) {
        self.closing = !self.closing;
    }

    pub(super) fn visible(&self) -> bool {
        !self.closing || self.progress > 0.
    }
    pub(super) fn busy(&self) -> bool {
        self.visible() || self.job.is_some()
    }
    pub(super) fn take_focus(&mut self) -> bool {
        std::mem::take(&mut self.focus)
    }

    fn select(&mut self, command: Option<QuickCommand>) {
        self.edit_tab = true;
        self.draft = command.clone().unwrap_or_default();
        self.original = command;
        self.message.clear();
        self.delete = false;
        self.confirm_new = None;
    }

    fn start(&mut self, c: &QuickCommand, confirmed: bool) {
        if self.job.is_some() {
            return;
        }
        self.delete = false;
        self.confirm_new = None;
        let steps = match script(c) {
            Ok(v) => v,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        if !confirmed && c.text.lines().any(|l| l.trim().eq_ignore_ascii_case("NEW")) {
            self.confirm_new = Some(c.clone());
            return;
        }
        let total = steps.iter().filter(|s| matches!(s, Step::Tap(_))).count();
        let progress = Arc::new(Progress::default());
        let count = progress.clone();
        let client = self.target.client.clone();
        let (cancel, rx) = mpsc::channel();
        let (tx, result) = mpsc::channel();
        match std::thread::Builder::new()
            .name("c64-commands".into())
            .spawn(move || {
                let _ = tx.send(send_steps(
                    steps,
                    rx,
                    &count,
                    || client.basic_ready(),
                    |keys| client.menu_tap(keys),
                ));
            }) {
            Ok(_) => {
                self.message = format!("Sending {}", c.name);
                self.job = Some(Job {
                    cancel,
                    result,
                    progress,
                    total,
                });
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        self.message = match job.result.try_recv() {
            Ok(Ok(())) => format!("Sent {} keystrokes to {}.", job.total, self.target.name),
            Ok(Err(e)) => e,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
                return;
            }
            Err(_) => "Command worker stopped.".into(),
        };
        self.job = None;
    }

    fn paste(&mut self) {
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
            Ok(text) if text.len() <= MAX_BYTES => {
                self.select(None);
                self.draft.text = text.replace("\r\n", "\n").replace('\r', "\n");
                self.draft.literal = true;
                self.message = "Review the text before sending. Clipboard text is only saved if you choose Save.".into();
            }
            Ok(_) => self.message = "Clipboard exceeds 64 KiB. Copy a smaller section.".into(),
            Err(e) => self.message = format!("Cannot read clipboard text: {e}"),
        }
    }

    fn save(&mut self, commands: &mut Vec<QuickCommand>) -> Result<(), String> {
        self.draft.name = self.draft.name.trim().to_owned();
        if self.draft.name.is_empty() {
            return Err("Give this macro a name.".into());
        }
        script(&self.draft)?;
        let index = self
            .original
            .as_ref()
            .map(|old| {
                commands
                    .iter()
                    .position(|c| c == old)
                    .ok_or("This macro changed in another window. Select it again.")
            })
            .transpose()?;
        for (i, c) in commands.iter().enumerate() {
            if Some(i) == index {
                continue;
            }
            if c.name.eq_ignore_ascii_case(&self.draft.name) {
                return Err("Choose a unique macro name.".into());
            }
            if self.draft.shortcut != 0 && self.draft.shortcut == c.shortcut {
                return Err(format!("Alt+{} is assigned to {}.", c.shortcut, c.name));
            }
        }
        if let Some(i) = index {
            commands[i] = self.draft.clone();
        } else {
            commands.push(self.draft.clone());
        }
        self.original = Some(self.draft.clone());
        self.message = "Saved.".into();
        Ok(())
    }

    fn header(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let live = self.progress > 0.;
        let compact = width < 568.;
        let machine = target_label(&self.target);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
            ui.painter().rect_filled(r, 8., BLUE_SOFT());
            icons::glyph(ui.painter(), r.shrink(5.), Glyph::Keyboard, BLUE());
            ui.label(RichText::new("Quick Commands").font(semibold(16.)))
                .on_hover_text(&machine);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if live
                    && tool(
                        ui,
                        Glyph::ChevronDown,
                        "Hide Quick Commands (Esc)",
                        TEXT_SOFT(),
                    )
                    .clicked()
                {
                    self.closing = true;
                }
                if self.job.is_none() {
                    let new = if compact {
                        tool(ui, Glyph::Plus, "New macro", BLUE())
                    } else {
                        action(ui, "+ New macro", false)
                    };
                    if new.clicked() {
                        self.select(None);
                    }
                    let paste = if compact {
                        tool(ui, Glyph::Clipboard, "Paste from clipboard", TEXT())
                    } else {
                        action(ui, "Paste from clipboard", false)
                    };
                    if paste.clicked() {
                        self.paste();
                        self.edit_tab = true;
                    }
                }
                if ui.available_width() > 80. {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.target.name)
                                .font(semibold(12.))
                                .color(TEXT_SOFT()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&machine);
                }
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, commands: &[QuickCommand], searching: bool) {
        let search = self.query.trim().to_lowercase();
        let (favorites, others): (Vec<_>, Vec<_>) = commands
            .iter()
            .filter(|c| {
                search.is_empty()
                    || c.name.to_lowercase().contains(&search)
                    || c.text.to_lowercase().contains(&search)
            })
            .partition(|c| c.favorite);
        let visible = || favorites.iter().chain(&others).copied();
        let scope = ui.scope_id();
        let edit_id = |c: &QuickCommand| scope.with(("edit", &c.name));
        let focus = ui.memory(|m| m.focused());
        let mut reveal = false;
        if ui.is_enabled()
            && !self.closing
            && !egui::Popup::is_any_open(ui.ctx())
            && (searching || focus.is_none() || visible().any(|c| Some(edit_id(c)) == focus))
        {
            let direction = ui.input_mut(|i| {
                [egui::Key::ArrowDown, egui::Key::ArrowUp]
                    .into_iter()
                    .find(|&key| i.consume_key(egui::Modifiers::NONE, key))
            });
            if let Some(key) = direction {
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                let current = visible().position(|c| Some(c) == self.original.as_ref());
                let count = favorites.len() + others.len();
                let next = if key == egui::Key::ArrowDown {
                    current.map_or(0, |i| i + 1)
                } else {
                    current.unwrap_or(count).saturating_sub(1)
                };
                if let Some(c) = visible().nth(next) {
                    if current != Some(next) {
                        self.select(Some(c.clone()));
                        // Keep the list visible in the compact tabbed layout.
                        self.edit_tab = false;
                    }
                    reveal = true;
                }
            }
        }
        let mut any = false;
        ui.spacing_mut().item_spacing.y = 3.;
        for (pinned, group) in [(true, favorites), (false, others)] {
            let count = group.len();
            if count == 0 {
                continue;
            }
            if any {
                ui.add_space(6.);
            }
            any = true;
            ui.horizontal(|ui| {
                if pinned {
                    let (r, _) = ui.allocate_exact_size(vec2(13., 13.), Sense::hover());
                    icons::glyph(ui.painter(), r, Glyph::Star, BLUE());
                }
                caption(ui, if pinned { "FAVORITES" } else { "COMMANDS" });
                ui.weak(count.to_string());
            });
            for c in group {
                ui.push_id(&c.name, |ui| {
                    let selected = self.original.as_ref() == Some(c);
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 33.), Sense::hover());
                    let (body, play) = row.split_left_right_at_x(row.right() - 32.);
                    let choose = ui
                        .interact(body, edit_id(c), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if selected && reveal {
                        choose.request_focus();
                        choose.scroll_to_me(None);
                    }
                    choose.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Button,
                            ui.is_enabled(),
                            selected,
                            &c.name,
                        )
                    });
                    let painter = ui.painter();
                    if selected || choose.hovered() {
                        painter.rect_filled(
                            row,
                            7.,
                            if selected { BLUE_SOFT() } else { INPUT_BG() },
                        );
                    }
                    if selected {
                        painter.rect_filled(
                            Rect::from_center_size(row.left_center() + vec2(2., 0.), vec2(3., 18.)),
                            2.,
                            BLUE(),
                        );
                    }
                    let mut name = body.shrink2(vec2(9., 0.));
                    if c.shortcut > 0 {
                        let key = Rect::from_center_size(
                            body.right_center() - vec2(24., 0.),
                            vec2(46., 19.),
                        );
                        painter.rect_filled(key, 5., INPUT_BG());
                        painter.rect_stroke(
                            key,
                            5.,
                            Stroke::new(1., BORDER()),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            key.center(),
                            Align2::CENTER_CENTER,
                            format!("Alt+{}", c.shortcut),
                            semibold(11.),
                            TEXT_SOFT(),
                        );
                        name.max.x = key.left() - 4.;
                    }
                    let text = RichText::new(&c.name)
                        .font(if selected {
                            semibold(13.)
                        } else {
                            regular(13.)
                        })
                        .color(if selected { BLUE() } else { TEXT() });
                    let galley = egui::WidgetText::from(text).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Truncate),
                        name.width(),
                        egui::TextStyle::Body,
                    );
                    let origin = Align2::LEFT_CENTER.anchor_size(name.left_center(), galley.size());
                    painter.galley(origin.min, galley, TEXT());
                    if choose
                        .clone()
                        .on_hover_text(format!("{}\n{}", c.name, c.text))
                        .clicked()
                    {
                        choose.request_focus();
                        self.select(Some(c.clone()));
                    }
                    let send = ui
                        .interact(play, ui.scope_id().with("send"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let tip = format!("Send {} to C64", c.name);
                    send.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &tip)
                    });
                    if send.hovered() {
                        ui.painter().rect_filled(play.shrink(3.), 6., BLUE_SOFT());
                    }
                    icons::glyph(
                        ui.painter(),
                        Rect::from_center_size(play.center(), vec2(15., 15.)),
                        Glyph::Resume,
                        if send.hovered() || selected {
                            BLUE()
                        } else {
                            TEXT_SOFT()
                        },
                    );
                    if send.on_hover_text(tip).clicked() {
                        self.start(c, false);
                    }
                });
            }
        }
        if !any {
            ui.weak(if commands.is_empty() {
                "Choose + New macro to create a command."
            } else {
                "No matching commands"
            });
        }
    }

    fn library(&mut self, ui: &mut Ui, commands: &[QuickCommand]) {
        let search = ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
            icons::glyph(ui.painter(), r, Glyph::Search, TEXT_SOFT());
            let width = ui.available_width() - if self.query.is_empty() { 10. } else { 44. };
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search commands")
                    .desired_width(width),
            );
            if !self.query.is_empty()
                && tool(ui, Glyph::Close, "Clear search", TEXT_SOFT()).clicked()
            {
                self.query.clear();
            }
            field
        });
        egui::ScrollArea::vertical()
            .id_salt("commands")
            .min_scrolled_height(20.)
            .auto_shrink([false, false])
            .show(ui, |ui| self.list(ui, commands, search.inner.has_focus()));
    }

    fn editor_body(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.draft.name)
                    .font(semibold(15.))
                    .hint_text("Macro name")
                    .char_limit(80)
                    .desired_width(width - 48.),
            );
            let tint = if self.draft.favorite {
                BLUE()
            } else {
                TEXT_SOFT()
            };
            let tip = if self.draft.favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            };
            if tool(ui, Glyph::Star, tip, tint).clicked() {
                self.draft.favorite ^= true;
            }
        });
        egui::Frame::new()
            .fill(INPUT_BG())
            .stroke(Stroke::new(1., crate::theme::FIELD_BORDER()))
            .corner_radius(8.)
            .inner_margin(9)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(15., 15.), Sense::hover());
                    icons::glyph(ui.painter(), r, Glyph::Terminal, BLUE());
                    caption(
                        ui,
                        if self.draft.literal {
                            "PLAIN TEXT"
                        } else {
                            "C64 INPUT"
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled_ui(!self.draft.literal, |ui| {
                            ui.menu_button("Insert key or wait", |ui| {
                                ui.set_width(150.);
                                menu_scroll(ui, |ui| {
                                    for token in ["WAIT READY", "WAIT 1000"].into_iter().chain(SPECIAL.iter().copied()) {
                                        let label = if token == "WAIT READY" { "Wait for READY" } else { token };
                                        if ui.button(label).clicked() {
                                            if !self.draft.text.is_empty()
                                                && !self.draft.text.ends_with('\n')
                                            {
                                                self.draft.text.push('\n');
                                            }
                                            self.draft.text.push_str(&format!("{{{token}}}"));
                                            ui.close();
                                        }
                                    }
                                });
                            })
                            .response
                            .on_hover_text(
                                "Use {WAIT READY} to wait up to 60 seconds for the BASIC prompt, or {WAIT 1000} to pause for one second.",
                            );
                        }).response.on_disabled_hover_text("Turn off Plain text only to insert keys or waits.");
                    });
                });
                ui.separator();
                ui.add(
                    egui::TextEdit::multiline(&mut self.draft.text)
                        .frame(egui::Frame::NONE)
                        .font(egui::FontId::monospace(14.))
                        .desired_width(f32::INFINITY)
                        .desired_rows(if self.progress > 0. { 3 } else { 6 })
                        .hint_text("Type BASIC here, one line at a time"),
                )
                .on_hover_text("Each line break sends Return. Adjust waits for slower loads.");
            });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.draft.enter, "Return after last line");
            ui.checkbox(&mut self.draft.literal, "Plain text only")
                .on_hover_text("Send braces literally and ignore special key and wait syntax.");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Line delay");
            ui.add(
                egui::DragValue::new(&mut self.draft.delay_ms)
                    .range(0..=60000)
                    .suffix(" ms"),
            );
            ui.add_space(4.);
            ui.label("Shortcut");
            let slot = &mut self.draft.shortcut;
            egui::ComboBox::from_id_salt("slot")
                .width(88.)
                .selected_text(if *slot == 0 {
                    "None".into()
                } else {
                    format!("Alt+{slot}")
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(slot, 0, "None");
                    for n in 1..=9 {
                        ui.selectable_value(slot, n, format!("Alt+{n}"));
                    }
                });
        });
    }

    fn editor(&mut self, ui: &mut Ui, commands: &mut Vec<QuickCommand>) -> bool {
        let mut changed = false;
        const SEPARATOR_HEIGHT: f32 = 6.;
        let footer = ACTION_HEIGHT.max(ui.spacing().interact_size.y)
            + SEPARATOR_HEIGHT
            + 2. * ui.spacing().item_spacing.y
            + 2.; // Leave room for pixel rounding and hover expansion.
        let height = (ui.available_height() - footer).max(20.);
        egui::ScrollArea::vertical()
            .id_salt("macro-fields")
            .min_scrolled_height(20.)
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| self.editor_body(ui));
        ui.add(egui::Separator::default().spacing(SEPARATOR_HEIGHT));
        if self.delete {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(RichText::new("Confirm deletion").color(RED))
                    .clicked()
                {
                    if let Some(i) = commands
                        .iter()
                        .position(|c| Some(c) == self.original.as_ref())
                    {
                        commands.remove(i);
                        changed = true;
                    }
                    self.select(None);
                }
                if ui.button("Cancel").clicked() {
                    self.delete = false;
                }
            });
            return changed;
        }
        ui.horizontal(|ui| {
            if action(ui, "Send to C64", true).clicked() {
                self.start(&self.draft.clone(), false);
            }
            if action(ui, "Save", false).clicked() {
                match self.save(commands) {
                    Ok(()) => {
                        changed = true;
                        self.query.clear();
                    }
                    Err(e) => self.message = e,
                }
            }
            if self.original.is_some() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if tool(ui, Glyph::Trash, "Delete macro", RED).clicked() {
                        self.delete = true;
                    }
                    if tool(ui, Glyph::Copy, "Duplicate macro", TEXT_SOFT()).clicked() {
                        self.original = None;
                        self.draft.name.push_str(" copy");
                        self.draft.shortcut = 0;
                        self.delete = false;
                    }
                });
            }
        });
        changed
    }

    fn show(&mut self, ui: &mut Ui, commands: &mut Vec<QuickCommand>) -> bool {
        let mut changed = false;
        ui.spacing_mut().item_spacing = vec2(8., 7.);
        ui.spacing_mut().button_padding = vec2(10., 4.);
        self.header(ui);
        if let Some(job) = &self.job {
            let sent = job.progress.sent.load(Ordering::Relaxed);
            let label = if job.progress.waiting_ready.load(Ordering::Relaxed) {
                "Waiting for BASIC READY…".to_owned()
            } else {
                format!("{sent} / {}", job.total)
            };
            ui.horizontal(|ui| {
                if ui.button("Stop sending").clicked() {
                    let _ = job.cancel.send(());
                }
                ui.add(egui::ProgressBar::new(sent as f32 / job.total as f32).text(label));
            });
        }
        if let Some(c) = self.confirm_new.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(RED, "NEW erases the BASIC program in memory.");
                if ui.button("Send anyway").clicked() {
                    self.start(&c, true);
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_new = None;
                }
            });
        }
        if !self.message.is_empty() {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(15., 15.), Sense::hover());
                icons::glyph(ui.painter(), r, Glyph::Info, BLUE());
                ui.add(egui::Label::new(&self.message).truncate())
                    .on_hover_text(&self.message);
            });
        }
        ui.separator();
        ui.add_enabled_ui(self.job.is_none() && self.confirm_new.is_none(), |ui| {
            if ui.available_width() < 565. || ui.available_height() < 175. {
                if let Some(tab) = segmented(
                    ui,
                    &["Commands", "Macro editor"],
                    usize::from(self.edit_tab),
                ) {
                    self.edit_tab = tab == 1;
                }
                if self.edit_tab {
                    changed = self.editor(ui, commands);
                } else {
                    self.library(ui, commands);
                }
                return;
            }
            let height = ui.available_height();
            let left = (ui.available_width() * 0.37).clamp(200., 320.);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(left, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(left);
                        self.library(ui, commands);
                    },
                );
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    changed = self.editor(ui, commands);
                });
            });
        });
        changed
    }
}

impl MonkeyCommanderApp {
    pub(super) fn open_quick(&mut self, target: UltimateTarget, shortcut: Option<u8>) {
        let pos = self
            .quick_windows
            .iter()
            .position(|p| Arc::ptr_eq(&p.target.client, &target.client));
        let i = pos.unwrap_or_else(|| {
            let current = self.settings.quick_commands.first().cloned();
            self.quick_windows.push(Panel::new(target, current));
            self.quick_windows.len() - 1
        });
        let panel = &mut self.quick_windows[i];
        panel.reopen();
        if let Some(slot) = shortcut
            && let Some(cmd) = self
                .settings
                .quick_commands
                .iter()
                .find(|c| c.shortcut == slot)
        {
            panel.start(cmd, false);
        }
    }

    pub(in crate::app) fn quick_commands_ui(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        self.quick_windows.retain_mut(|panel| {
            if !self
                .ultimate_sessions
                .iter()
                .any(|t| Arc::ptr_eq(&t.client, &panel.target.client))
            {
                return false;
            }
            let attached = |d: &UltimateDialog| {
                d.live_screen
                    .as_ref()
                    .is_some_and(|s| panel.matches(&s.control_target))
            };
            if self.detached_ultimate.iter().any(|d| attached(d))
                || matches!(&self.modal, Modal::Ultimate(d) if attached(d))
            {
                return true;
            }
            panel.poll(ctx);
            if panel.closing && panel.job.is_none() {
                return false;
            }
            panel.progress = 0.;
            let title = format!("Quick Commands — {}", target_label(&panel.target));
            let id = egui::ViewportId::from_hash_of((
                "c64-commands",
                &panel.target.site,
                panel.target.http_port,
            ));
            let size = vec2(825., 565.);
            let mut keep = true;
            let mut draw = |ui: &mut Ui| {
                changed |= panel.show(ui, &mut self.settings.quick_commands);
            };
            if ctx.embed_viewports() {
                egui::Window::new(title)
                    .id(Id::unique(id))
                    .default_size(size)
                    .open(&mut keep)
                    .show_with_grip(ctx, draw);
            } else {
                let builder = egui::ViewportBuilder::default()
                    .with_title(title)
                    .with_inner_size(size)
                    .with_min_inner_size(vec2(570., 370.))
                    .with_visible(!crate::tray::window_hidden());
                ctx.show_viewport_immediate(id, builder, |ui, _| {
                    if ui.input(|i| i.viewport().close_requested()) {
                        keep = false;
                        return;
                    }
                    resizable_viewport(ui, &mut draw);
                });
                if std::mem::take(&mut panel.focus) {
                    ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
                }
            }
            keep
        });
        if changed {
            self.save_settings();
        }
    }
}
