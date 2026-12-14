use super::*;
use monkey_commander_domain::Entry;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::rc::Rc;

// Drive the same live dialog as the app; record what actually reaches a local
// Ultimate stand-in so a click on a confirmation cannot silently send twice.
struct Viewer {
    ctx: egui::Context,
    dialog: UltimateDialog,
    server: TcpListener,
    requests: Vec<String>,
    keyboard_events: Vec<String>,
    ports: [config::JoystickSource; 2],
    size: egui::Vec2,
    turbo: bool,
    drive_reply: Option<&'static str>,
    swapped: bool,
    labels: HashMap<String, egui::Pos2>,
    slider_tracks: Vec<Rect>,
    resize_started: bool,
    fullscreen_commands: Vec<bool>,
    close_requested: bool,
    focused: bool,
    time: f64,
}

impl Viewer {
    fn new() -> Self {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        server.set_nonblocking(true).unwrap();
        let port = server.local_addr().unwrap().port();
        let target = UltimateTarget {
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
            name: "Loopback Ultimate".into(),
            http_port: port,
            client: Arc::new(UltimateClient::new("127.0.0.1", port, "").unwrap()),
        };
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        theme::apply(&ctx, &Default::default());

        let mut dialog = UltimateDialog::new(None, vec![target.clone()]);
        dialog.refresh = false;
        Self {
            ctx,
            dialog,
            server,
            requests: vec![],
            keyboard_events: vec![],
            ports: Default::default(),
            size: vec2(800.,600.),
            turbo: false,
            drive_reply: None,
            swapped: false,
            labels: HashMap::new(),
            slider_tracks: vec![],
            resize_started: false,
            fullscreen_commands: vec![],
            close_requested: false,
            focused: true,
            time: 0.0,
        }
    }

    fn open() -> Self {
        let mut viewer = Self::new();
        viewer.dialog.live_screen = Some(LiveScreen::open(
            viewer.dialog.targets[0].clone(),
            &viewer.ctx,
            Default::default(),
        ));
        viewer.wait_for_running();
        viewer
    }

    fn wait_for_running(&mut self) {
        self.wait(|v| v.labels.contains_key(tr!("Поток", "Stream")) && v.dialog.live_screen.as_ref()
            .and_then(|s| s.session.as_ref().ok()).is_some_and(|session| matches!(session.status(), VideoStatus::Waiting)));
    }

    fn menu_command(&mut self, menu: &str, item: &str) {
        self.click(menu);
        self.wait(|v| v.labels.contains_key(item));
        self.click(item);
    }

    fn serve(&mut self) {
        while let Ok((mut socket, _)) = self.server.accept() {
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            let mut length = 0;
            for line in (&mut reader).lines() {
                let line = line.unwrap();
                if line.is_empty() { break; }
                if let Some((name, value)) = line.split_once(':') && name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
            let route = request
                .split_whitespace()
                .nth(1)
                .unwrap()
                .split('?')
                .next()
                .unwrap();
            self.requests.push(route.into());
            if route == "/v1/machine:input" {
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                self.keyboard_events.push(String::from_utf8(body).unwrap());
            }
            let reply = if route == "/v1/configs/U64%20Specific%20Settings/*" {
                if self.turbo {
                    r#"{"errors":[],"U64 Specific Settings":{"Turbo Control":{"current":"Manual","default":"Off","values":["Off","Manual"]},"CPU Speed":{"current":" 4","default":" 1","values":[" 1"," 4","64"]}}}"#
                } else {
                    r#"{"errors":[],"U64 Specific Settings":{"Turbo Control":{"current":"Off","default":"Off","values":["Off","Manual"]},"CPU Speed":{"current":" 1","default":" 1","values":[" 1"," 4","64"]}}}"#
                }
            } else if route == "/v1/configs" {
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                self.turbo = body.contains("Manual") && body.contains(r#"" 4""#);
                r#"{"errors":[]}"#
            } else if route == "/v1/drives" && self.drive_reply.is_some() {
                self.drive_reply.unwrap()
            } else if route.ends_with("/Joystick%20Swapper") {
                if request.starts_with("PUT ") { self.swapped = request.contains("value=Swapped"); }
                if self.swapped {
                    r#"{"errors":[],"U64 Specific Settings":{"Joystick Swapper":{"current":"Swapped","values":["Normal","Swapped"]}}}"#
                } else {
                    r#"{"errors":[],"U64 Specific Settings":{"Joystick Swapper":{"current":"Normal","values":["Normal","Swapped"]}}}"#
                }
            } else {
                r#"{"errors":[],"drives":[],"version":"test","product":"Mock","C64 and Cartridge Settings":{"Cartridge":{"current":"None"}}}"#
            };
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.serve();
        self.time += 0.25;
        let mut raw = egui::RawInput {
            viewport_id: live_viewport_id(),
            focused: self.focused,
            events,
            time: Some(self.time),
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
            ..Default::default()
        };
        let info = raw.viewports.entry(live_viewport_id()).or_default();
        info.focused = Some(self.focused);
        info.parent = Some(egui::ViewportId::ROOT);
        if std::mem::take(&mut self.close_requested) {
            info.events.push(egui::ViewportEvent::Close);
        }
        let raw = RefCell::new(raw);
        let child_shapes = Rc::new(RefCell::new(Vec::new()));
        let rendered = Rc::clone(&child_shapes);
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            assert_eq!(viewport.ids.this, live_viewport_id());
            assert_eq!(viewport.builder.resizable, Some(true));
            let mut output =
                ctx.run_ui(raw.borrow_mut().take(), |ui| (viewport.viewport_ui_cb)(ui));
            output.textures_delta.clear();
            *rendered.borrow_mut() = output.shapes;
        });
        let mut root_output = self.ctx.run_ui(egui::RawInput::default(), |_| {
            self.dialog.poll(&mut vec![]);
            if self.dialog.live_screen.is_some() {
                self.dialog.live_window_ui(&self.ctx, false, &mut Default::default(), &mut self.ports);
            }
        });
        root_output.textures_delta.clear();
        // The outermost immediate viewport submits its children's native commands.
        if let Some(viewer) = root_output.viewport_output.get(&live_viewport_id()) {
            for command in &viewer.commands {
                if matches!(command, egui::ViewportCommand::BeginResize(egui::ResizeDirection::SouthEast)) {
                    self.resize_started = true;
                }
                if let egui::ViewportCommand::Fullscreen(on) = command {
                    self.fullscreen_commands.push(*on);
                }
            }
        }
        let shapes = child_shapes.take();

        self.slider_tracks = shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == SLATE() && r.rect.height() == 5.0
                && r.rect.width() >= 90.0 && s.clip_rect.contains_rect(r.rect) => Some(r.rect),
            _ => None,
        }).collect();
        self.labels = shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.pos + 0.5 * t.galley.size()))
                }
                _ => None,
            })
            .collect();
    }

    fn wait(&mut self, ready: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            self.frame(vec![]);
            if ready(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "requests {:?}, labels {:?}",
                self.requests,
                self.labels.keys()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn click(&mut self, label: &str) {
        // Settle the dialog's opening animation, including its first sizing pass.
        self.frame(vec![]);
        self.frame(vec![]);
        self.frame(vec![]);
        self.click_at(self.labels[label]);
    }

    fn click_at(&mut self, pos: egui::Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }

    fn count(&self, route: &str) -> usize {
        self.requests.iter().filter(|p| p.as_str() == route).count()
    }
}

#[test]
fn petscii_picker_clicks_send_the_corresponding_keyboard_press_and_release() {
    let mut v = Viewer::open();
    v.click(tr!("Клавиатура", "Keyboard"));
    for (glyph, inputs) in [
        ("♥", r#"["left_shift","s"]"#),
        ("▌", r#"["commodore","k"]"#),
        (tr!("Сменить набор символов (Shift + C=)", "Switch character set (Shift + C=)"), r#"["left_shift","commodore"]"#),
    ] {
        v.wait(|v| v.labels.contains_key(glyph));
        let previous = v.keyboard_events.len();
        v.click(glyph);
        v.wait(|v| v.keyboard_events.len() >= previous + 2);
        for (body, transition) in v.keyboard_events[previous..].iter().zip(["press", "release"]) {
            assert!(body.contains(inputs), "{body}");
            assert!(body.contains(&format!(r#""transition":"{transition}""#)), "{body}");
        }
    }
}

#[test]
fn connected_pane_menu_routes_each_choice_to_its_own_ultimate() {
    let mut v = Viewer::new();
    let ctx = v.ctx.clone();
    let mut settings = Settings::default();
    settings.dual = true;
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    let target = v.dialog.targets[0].clone();
    let site = target.site.clone();
    app.ultimate_sessions.push(target);
    let path = site.path("/Flash/html");
    app.sides[1].panel_mut().path = path.clone();
    let mut time = 0.0;
    let mut frame = |app: &mut MonkeyCommanderApp, events| {
        time += 0.25;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1160., 700.))),
                ..Default::default()
            },
            |ui| app.central(ui),
        );
        out.textures_delta.clear();
        // Inspect the painted CRT context menu as well as exercising its click target.
        use egui::epaint::Shape;
        let text_row = |label: &str| out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.job.text == label => Some(t),
            _ => None,
        });
        if let Some(run) = text_row(tr!("Запустить картридж", "Run Cart")) {
            let info = text_row("C64 Ultimate…").unwrap();
            for text in [run, info] {
                assert_eq!(text.override_text_color, Some(Color32::WHITE));
                let center = text.pos + text.galley.size() * 0.5;
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r)
                    if r.rect.contains(center) && [button_fill(false), button_fill(true)].contains(&r.fill))));
            }
            assert!((info.pos.y - run.pos.y - MENU_ROW_H).abs() < 1.0);
            let open = text_row(tr!("Открыть", "Open")).unwrap();
            let view = text_row(tr!("Просмотр", "View")).unwrap();
            for (above, below) in [(open, run), (info, view)] {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::LineSegment { points, .. }
                    if points[0].x < run.pos.x && points[1].x > run.pos.x && points[0].y == points[1].y
                        && points[0].y > above.pos.y + above.galley.size().y && points[0].y < below.pos.y)));
            }
        }
        if let Some(stop) = text_row(tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)")) {
            let loaded = app.ultimate_sessions[0].client.sid_loaded();
            assert_eq!(stop.override_text_color == Some(GRAY), !loaded);
            let first = text_row(tr!("Предыдущая подмелодия", "Previous subtune")).unwrap();
            for (before, after) in [(text_row(machine_label(MachineAction::PowerOff)).unwrap(), first),
                                    (stop, text_row(tr!("Информация", "Information")).unwrap())] {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::LineSegment { points, .. }
                    if points[0].x < first.pos.x && points[1].x > first.pos.x && points[0].y == points[1].y
                        && points[0].y > before.pos.y + before.galley.size().y && points[0].y < after.pos.y)));
            }
        }
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let pointer = |pos, pressed, button| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                pressed,
                button,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let click = |pos, pressed| pointer(pos, pressed, egui::PointerButton::Primary);
    let local_sid = std::env::temp_dir().join(format!("mc-context-{}.sid", std::process::id()));
    std::fs::write(&local_sid, b"local SID upload fixture").unwrap();
    for (filename, menu_label, route, local) in [
        ("Test #1.CRT", tr!("Запустить картридж", "Run Cart"), "/v1/runners:run_crt", false),
        ("Test #1.SID", tr!("Воспроизвести SID", "Play SID"), "/v1/runners:sidplay", false),
        ("Local.SID", tr!("Воспроизвести SID", "Play SID"), "/v1/runners:sidplay", true),
    ] {
        let before = v.count(route);
        let file = if local { local_sid.clone() } else { site.path(&format!("/Flash/html/{filename}")) };
        app.sides[1].panel_mut().path = if local { std::env::temp_dir() } else { path.clone() };
        let panel = app.sides[1].panel_mut();
        panel.all = vec![Entry::item(filename.into(), filename, file.clone(), Default::default())];
        panel.visible = vec![0];
        let file_pos = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == filename).unwrap().1;
        for down in [true, false] {
            frame(&mut app, pointer(file_pos, down, egui::PointerButton::Secondary));
        }
        let run = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == menu_label).unwrap().1;
        for down in [true, false] {
            frame(&mut app, click(run, down));
        }
        let actions = std::mem::take(&mut app.actions);
        let sid = filename.ends_with(".SID");
        assert_eq!(actions, vec![if sid { Action::PlaySid(site.clone(), file) } else { Action::RunCart(site.clone(), file) }]);
        for action in actions { app.run(action, &ctx); }
        let Modal::Ultimate(mut d) = std::mem::replace(&mut app.modal, Modal::None) else {
            panic!("Expected a media launch");
        };
        assert!(d.command_only);
        let deadline = Instant::now() + Duration::from_secs(5);
        while d.pending.is_some() {
            v.serve();
            d.poll(&mut app.ultimate_disk_sets);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(v.count(route), before + 1);
        assert!(d.error.is_none() && d.notice.is_some());
        assert_eq!(app.ultimate_sessions[0].client.sid_loaded(), sid);
    }
    std::fs::remove_file(local_sid).unwrap();
    app.sides[1].panel_mut().path = path;
    app.ultimate_sessions[0].wake = remote::WakeTarget::from_profile(&crate::config::Connection {
        url: site.url(), wake_mac: "02:00:00:00:00:01".into(), ..Default::default()
    });
    for (label, cmd) in [
        (tr!("Разбудить C64", "Wake C64"), PaneCommand::Wake),
        (tr!("Экран C64", "Live View"), PaneCommand::Live),
        (tr!("Снимок в CRT…", "Freeze to CRT…"), PaneCommand::FreezeCrt),
        (
            tr!("Меню C64 Ultimate", "C64 Ultimate Menu"),
            PaneCommand::Machine(MachineAction::MenuButton),
        ),
        (machine_label(MachineAction::Pause), PaneCommand::Machine(MachineAction::Pause)),
        (machine_label(MachineAction::Resume), PaneCommand::Machine(MachineAction::Resume)),
        (
            machine_label(MachineAction::Reset),
            PaneCommand::Machine(MachineAction::Reset),
        ),
        (
            machine_label(MachineAction::Reboot),
            PaneCommand::Machine(MachineAction::Reboot),
        ),
        (
            machine_label(MachineAction::PowerOff),
            PaneCommand::Machine(MachineAction::PowerOff),
        ),
        (tr!("Информация", "Information"), PaneCommand::Information),
        (tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)"), PaneCommand::Sid(SidControl::Stop)),
    ] {
        let labels = frame(&mut app, vec![]);
        let badges: Vec<_> = labels
            .iter()
            .filter(|(s, p)| s == "C64" && (TABS_H..TABS_H + TOOL_H).contains(&p.y))
            .collect();
        assert_eq!(badges.len(), 1, "{badges:?} for {cmd:?}");
        let button = badges[0].1;
        assert!(button.x > 580.0);
        for down in [true, false] {
            frame(&mut app, click(button, down));
        }
        let labels = frame(&mut app, vec![]);
        let row = labels.iter().find(|(s, _)| s == label).unwrap().1;
        for down in [true, false] {
            frame(&mut app, click(row, down));
        }
        assert_eq!(
            std::mem::take(&mut app.actions),
            vec![Action::UltimatePane(site.clone(), cmd.clone())]
        );
        if !matches!(cmd, PaneCommand::Wake | PaneCommand::Live | PaneCommand::FreezeCrt) {
            app.run_ultimate_pane(&ctx, &site, cmd.clone());
            let Modal::Ultimate(mut d) = std::mem::replace(&mut app.modal, Modal::None) else {
                panic!("Missing Ultimate dialog")
            };
            assert_eq!(d.targets[d.selected.unwrap()].site, site);
            match cmd {
                PaneCommand::Information => assert!(!d.command_only && d.refresh),
                PaneCommand::Machine(action) if !needs_confirmation(action) => {
                    assert!(d.pending.is_some() && d.confirm_machine.is_none());
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while d.pending.is_some() {
                        v.serve();
                        d.poll(&mut app.ultimate_disk_sets);
                        assert!(Instant::now() < deadline);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let route = match action {
                        MachineAction::Pause => "/v1/machine:pause",
                        MachineAction::Resume => "/v1/machine:resume",
                        MachineAction::MenuButton => "/v1/machine:menu_button",
                        _ => unreachable!(),
                    };
                    assert_eq!(v.count(route), 1);
                }
                PaneCommand::Machine(action) => {
                    assert!(d.confirm_machine == Some(action) && d.pending.is_none())
                }
                PaneCommand::Sid(SidControl::Stop) => {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while d.pending.is_some() {
                        v.serve();
                        d.poll(&mut app.ultimate_disk_sets);
                        assert!(Instant::now() < deadline);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    assert!(d.error.is_none());
                    assert_eq!(v.count("/v1/machine:reset"), 1);
                    assert!(!app.ultimate_sessions[0].client.sid_loaded());
                }
                PaneCommand::Wake | PaneCommand::Live | PaneCommand::FreezeCrt | PaneCommand::Sid(_) | PaneCommand::Joystick(_) | PaneCommand::Remount(..) | PaneCommand::Performance(_) | PaneCommand::DrivePower(..) => unreachable!(),
            }
        }
    }
    let badge = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == "C64").unwrap().1;
    for down in [true, false] { frame(&mut app, click(badge, down)); }
    let disabled = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)")).unwrap().1;
    for down in [true, false] { frame(&mut app, click(disabled, down)); }
    assert!(app.actions.is_empty());
    for _ in 0..2 {
        app.run_ultimate_pane(&ctx, &site, PaneCommand::Live);
    }
    assert!(app.idle() && app.detached_ultimate.as_ref().unwrap().has_live_screen());
    let deadline = Instant::now() + Duration::from_secs(8);
    while v.count("/v1/streams/audio:start") == 0 {
        v.serve();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    let mut d = app.detached_ultimate.take().unwrap();
    let worker = std::thread::spawn(move || d.shutdown_video());
    while !worker.is_finished() {
        v.serve();
        std::thread::sleep(Duration::from_millis(5));
    }
    worker.join().unwrap();
    app.ultimate_sessions.clear();
    assert!(
        !frame(&mut app, vec![])
            .iter()
            .any(|(s, p)| s == "C64" && (TABS_H..TABS_H + TOOL_H).contains(&p.y))
    );
}

#[test]
fn launching_live_screen_unlocks_panes_and_status_can_reopen_without_restarting_streams() {
    let mut v = Viewer::new();
    let target = v.dialog.targets[0].clone();
    let ctx = v.ctx.clone();
    let mut settings = Settings::default();
    settings.dual = true;
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    app.ultimate_sessions.push(target);
    app.open_ultimate(None);
    egui::Context::set_immediate_viewport_renderer(|ctx, mut child| {
        let mut raw = egui::RawInput {
            viewport_id: live_viewport_id(),
            ..Default::default()
        };
        raw.viewports.entry(live_viewport_id()).or_default().parent = Some(egui::ViewportId::ROOT);
        ctx.run_ui(raw, |ui| (child.viewport_ui_cb)(ui))
            .textures_delta
            .clear();
    });
    let frame = |app: &mut MonkeyCommanderApp, v: &mut Viewer, events| {
        v.serve();
        v.time += 0.25;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(v.time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 760.))),
                ..Default::default()
            },
            |_| {
                if app.idle() {
                    app.handle_keys(&ctx);
                    for a in std::mem::take(&mut app.actions) {
                        app.run(a, &ctx);
                    }
                }
                app.detached_ultimate_ui(&ctx);
                app.modal_ui(&ctx);
            },
        );
        out.textures_delta.clear();
        out.shapes
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let shapes = frame(&mut app, &mut v, vec![]);
        let has_text = |label: &str| shapes.iter().any(|s|
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == label));
        if has_text(tr!("Прошивка и версии", "Firmware and versions")) {
            assert!(has_text(tr!("Диски и периферия", "Drives and peripherals")));
            for action in [tr!("Экран C64", "Live screen"), machine_label(MachineAction::Reset),
                tr!("Обновить состояние", "Refresh status")] {
                assert!(!has_text(action));
            }
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    frame(&mut app, &mut v, vec![egui::Event::Key {
        key: Key::Escape, physical_key: Some(Key::Escape), pressed: true,
        repeat: false, modifiers: Modifiers::NONE,
    }]);
    assert!(app.idle());
    app.run_ultimate_pane(&ctx, &v.dialog.targets[0].site, PaneCommand::Live);
    assert!(app.idle() && app.detached_ultimate.as_ref().unwrap().has_live_screen());
    while v.count("/v1/streams/audio:start") == 0 {
        frame(&mut app, &mut v, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let key = |key| egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let old_pane = app.active;
    frame(&mut app, &mut v, vec![key(Key::Tab)]);
    assert_ne!(app.active, old_pane);
    let source = v.dialog.targets[0].site.path("/disk.d64");
    let pane = app.ap();
    pane.all = vec![Entry::item(
        "disk.d64".into(),
        "disk.d64",
        source.clone(),
        Default::default(),
    )];
    pane.visible = vec![0];
    pane.cursor = 0;
    frame(&mut app, &mut v, vec![key(Key::F5)]);
    assert!(matches!(&app.modal, Modal::Transfer { sources, .. } if sources == &[source]));
    frame(&mut app, &mut v, vec![key(Key::Escape)]);
    assert!(app.idle() && app.detached_ultimate.as_ref().unwrap().has_live_screen());
    app.open_ultimate(None);
    assert!(app.detached_ultimate.is_none());
    assert!(matches!(&app.modal, Modal::Ultimate(d) if d.has_live_screen()));
    frame(&mut app, &mut v, vec![key(Key::Escape)]);
    assert!(app.idle() && app.detached_ultimate.as_ref().unwrap().has_live_screen());
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    assert_eq!(v.count("/v1/streams/audio:start"), 1);
    assert_eq!(
        v.count("/v1/streams/video:stop") + v.count("/v1/streams/audio:stop"),
        0
    );
    let mut d = app.detached_ultimate.take().unwrap();
    let worker = std::thread::spawn(move || d.shutdown_video());
    while !worker.is_finished() {
        v.serve();
        std::thread::sleep(Duration::from_millis(5));
    }
    worker.join().unwrap();
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
    assert_eq!(v.count("/v1/streams/audio:stop"), 1);
}

#[test]
fn stopped_viewer_picture_effects_toggle_independently_and_reset() {
    let mut v = Viewer::open();
    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| {
        v.labels
            .contains_key(tr!("Трансляция остановлена.", "Stream stopped."))
    });
    v.click(tr!("Изображение", "Picture"));
    v.click(tr!("Киберпанк", "Cyberpunk"));
    v.click(tr!("Скрыть бордюр C64", "Hide C64 border"));
    assert!(v.dialog.live_screen.as_ref().unwrap().picture.hide_border);
    assert!(v.dialog.live_screen.as_ref().unwrap().picture.monitor_frame);
    v.click(tr!("Без рамки", "No frame"));
    assert!(!v.dialog.live_screen.as_ref().unwrap().picture.monitor_frame);
    let sharp = tr!("Чёткая билинейная фильтрация", "Sharp bilinear");
    let crt = tr!("Эффект ЭЛТ", "CRT shader");
    v.click(sharp);
    v.click(crt);
    assert!(
        v.dialog
            .live_screen
            .as_ref()
            .unwrap()
            .picture
            .sharp_bilinear
    );
    v.click(sharp);
    let settings = &v.dialog.live_screen.as_ref().unwrap().picture;
    assert!(!settings.sharp_bilinear && settings.crt);
    assert_eq!(v.slider_tracks.len(), 3, "each slider paints a visible, unclipped track");
    assert!(v.slider_tracks.iter().all(|r| (r.left() - v.slider_tracks[0].left()).abs() < 0.5), "{:?}", v.slider_tracks);
    for (track, right) in v.slider_tracks.clone().iter().zip([false, true, false]) {
        v.click_at(pos2(if right { track.right() - 1. } else { track.left() + 1. }, track.center().y));
    }
    let picture = v.dialog.live_screen.as_ref().unwrap().picture;
    assert_eq!((picture.brightness, picture.contrast, picture.saturation), (-100, 200, 0));
    v.click(tr!("Сбросить настройки изображения", "Reset picture"));
    assert_eq!(
        v.dialog.live_screen.as_ref().unwrap().picture,
        Default::default()
    );
}

#[test]
fn purple_menu_key_presses_the_device_button_with_the_stream_running_or_stopped() {
    let mut v = Viewer::open();
    v.click("MENU");
    v.wait(|v| v.count("/v1/machine:menu_button") == 1 && v.dialog.pending.is_none());
    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| v.labels.contains_key(tr!("Трансляция остановлена.", "Stream stopped.")));
    v.click("MENU");
    v.wait(|v| v.count("/v1/machine:menu_button") == 2 && v.dialog.pending.is_none());
    assert!(v.keyboard_events.is_empty());
}

#[test]
fn viewer_machine_buttons_confirm_destructive_commands_and_send_each_command_once() {
    let mut v = Viewer::open();
    v.menu_command("C64", tr!("Информация", "Information"));
    v.wait(|v| v.labels.contains_key(tr!("Прошивка и версии", "Firmware and versions")));
    v.click(tr!("Закрыть", "Close"));
    v.wait_for_running();
    assert!(!v.labels.contains_key(tr!("Назад", "Back")));
    v.menu_command("C64", tr!("Меню C64 Ultimate", "C64 Ultimate Menu"));
    v.wait(|v| v.count("/v1/machine:menu_button") == 1 && v.dialog.pending.is_none());
    assert!(v.dialog.confirm_machine.is_none());
    assert!(v.dialog.capture_keys(&mut egui::RawInput::default()));
    assert_eq!(v.count("/v1/streams/video:stop"), 0);

    for (action, route) in [
        (MachineAction::Pause, "/v1/machine:pause"),
        (MachineAction::Resume, "/v1/machine:resume"),
    ] {
        v.menu_command("C64", machine_label(action));
        v.wait(|v| v.count(route) == 1 && v.dialog.pending.is_none());
        assert!(v.dialog.confirm_machine.is_none());
        assert_eq!(v.count("/v1/streams/video:stop"), 0);
    }

    for (action, route) in [
        (MachineAction::Reset, "/v1/machine:reset"),
        (MachineAction::Reboot, "/v1/machine:reboot"),
        (MachineAction::PowerOff, "/v1/machine:poweroff"),
    ] {
        let label = machine_label(action);
        v.menu_command("C64", label);
        assert_eq!(v.dialog.confirm_machine, Some(action));
        assert!(!v.dialog.capture_keys(&mut egui::RawInput::default()));
        v.click(tr!("Отмена", "Cancel"));
        assert!(v.dialog.confirm_machine.is_none() && v.dialog.pending.is_none());
        assert_eq!(v.count(route), 0);
        v.menu_command("C64", label);
        assert_eq!(v.dialog.confirm_machine, Some(action));
        v.click(label);
        v.wait(|v| v.count(route) == 1 && v.dialog.pending.is_none());
        assert!(v.dialog.live_screen.is_some() && v.dialog.confirm_machine.is_none());
        if action == MachineAction::Reboot {
            let message = tr!("Команда перезагрузки C64 принята.", "C64 reboot command accepted.");
            v.wait(|v| v.labels.contains_key(message));
            assert!(v.labels[message].y > 500.0, "reboot feedback should be at the bottom of the 600-point viewer");
        }
    }
    assert_eq!(
        v.requests
            .iter()
            .filter(|r| r.starts_with("/v1/machine:"))
            .count(),
        6
    );
    let stop = v
        .requests
        .iter()
        .position(|r| r == "/v1/streams/video:stop")
        .unwrap();
    let power_off = v
        .requests
        .iter()
        .position(|r| r == "/v1/machine:poweroff")
        .unwrap();
    assert!(stop < power_off);
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
}

#[test]
fn f11_toggles_once_while_held_with_or_without_keyboard_capture() {
    let mut v = Viewer::open();
    let key = |key, pressed| egui::Event::Key {
        key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE,
    };
    let screen = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().fullscreen;
    let menus = tr!("Поток", "Stream");
    let previous = v.dialog.live_screen.as_ref().unwrap().picture;
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.frame(vec![key(Key::F11, true)]);
    v.frame(vec![key(Key::F11, true)]);
    assert!(screen(&v) && !v.labels.contains_key(menus));
    v.frame(vec![key(Key::F11, false), key(Key::Escape, true)]);
    assert!(!v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.frame(vec![key(Key::Escape, false), key(Key::F11, true), key(Key::F11, false)]);
    v.wait(|v| v.labels.contains_key(menus));
    assert!(!screen(&v));
    v.menu_command(tr!("Изображение", "Picture"), tr!("Полный экран", "Full screen"));
    assert!(screen(&v));
    v.frame(vec![key(Key::F11, true), key(Key::F11, false)]);
    assert!(!screen(&v));
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().picture, previous);
    assert!(v.keyboard_events.is_empty());
    assert_eq!(v.fullscreen_commands, [true, false, true, false]);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn joystick_bindings_restore_and_swap_indicator_follows_hardware() {
    use config::JoystickSource::*;
    let mut v = Viewer::new();
    v.ports = [Keys, Pad(0)];
    v.dialog.live_screen = Some(LiveScreen::open(v.dialog.targets[0].clone(), &v.ctx, Default::default()));
    v.wait_for_running();
    v.wait(|v| v.labels.keys().any(|s| s.starts_with("P1: ") && s.contains("P2: XInput 1") && !s.ends_with('…')));
    assert!(!v.labels.contains_key(tr!("Поменять порты", "Swap ports")));
    let summary = v.labels.keys().find(|s| s.starts_with("P1: ")).unwrap().clone();
    v.click(&summary);
    v.wait(|v| v.labels.contains_key(tr!("Порты обычные", "Ports normal")));
    assert!(!v.swapped);
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().keyboard().ports(), [Keys, Pad(0)]);
    v.click(tr!("Поменять порты", "Swap ports"));
    v.wait(|v| v.labels.contains_key(tr!("Порты поменяны", "Ports swapped")));
    assert!(v.swapped);
    assert!(v.labels.keys().any(|s| s.starts_with("P1: ") && s.ends_with(tr!("Поменяны", "Swapped"))));
    v.wait(|v| v.labels.contains_key(tr!("Клавиши", "Keyboard keys")));
    assert!(v.labels[tr!("Порты поменяны", "Ports swapped")].y < 300.);
    v.click(tr!("Вернуть порты", "Restore ports"));
    v.wait(|v| !v.swapped && v.labels.contains_key(tr!("Порты обычные", "Ports normal")));
    assert_eq!(v.ports, [Keys, Pad(0)]);
}

#[test]
fn joystick_compact_panel_keeps_both_port_buttons_visible() {
    let mut v = Viewer::open();
    v.size = vec2(360., 320.);
    v.wait(|v| v.labels.keys().any(|s| s.starts_with("P1: ")));
    v.click(tr!("Джойстик", "Joystick"));
    v.wait(|v|v.labels.contains_key(tr!("Клавиши","Keyboard keys")));
    v.frame(vec![]);
    for label in [tr!("Порт 1","Port 1"),tr!("Порт 2","Port 2"),tr!("Клавиши","Keyboard keys")] {
        let point = v.labels[label];
        assert!(point.x > 0. && point.x < v.size.x-18. && point.y < v.size.y, "{label} at {point:?}");
    }
}

#[test]
fn dragging_status_corner_resizes_the_live_window() {
    let mut v = Viewer::open();
    let pos = pos2(v.size.x - 6., v.size.y - 6.);
    v.frame(vec![egui::Event::PointerMoved(pos)]);
    v.frame(vec![egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE,
    }]);
    v.frame(vec![egui::Event::PointerMoved(pos - vec2(14., 14.))]);
    assert!(v.resize_started);
}

#[test]
fn performance_menu_changes_speed_and_restores_defaults_without_stopping_video() {
    let mut v = Viewer::open();
    let menu = tr!("Производительность", "Performance");
    v.click(menu);
    v.wait(|v| v.labels.contains_key("64×"));
    assert!(!v.labels.contains_key("2×"));
    assert_eq!(v.count("/v1/configs"), 0);
    v.click("4×");
    v.wait(|v| v.turbo && v.dialog.pending.is_none());
    assert!(v.dialog.error.is_none());
    v.menu_command(menu, tr!("Настройки ЦП по умолчанию", "Restore CPU defaults"));
    v.wait(|v| !v.turbo && v.dialog.pending.is_none());
    assert!(v.dialog.error.is_none());
    assert_eq!(v.count("/v1/configs"), 2);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
}

#[test]
fn drives_menu_remounts_only_on_request_and_shows_last_mode() {
    let mut v = Viewer::open();
    v.drive_reply = Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"/SD/GEOS.d64","image_path":""}}],"errors":[]}"#);
    let menu = tr!("Диски", "Drives");
    v.click(menu);
    v.wait(|v| v.labels.contains_key(tr!("Защита неизвестна", "Protection unknown")));
    assert_eq!(v.count("/v1/drives/a:mount"), 0);
    v.click(tr!("Чтение и запись", "Remount read/write"));
    v.wait(|v| v.dialog.save_mode.is_some());
    let (key, mode) = v.dialog.save_mode.take().unwrap();
    assert_eq!(mode, MountMode::ReadWrite);
    assert_eq!(key, drives::key(&v.dialog.targets[0], "/SD/GEOS.d64"));
    v.click(menu);
    v.wait(|v| v.labels.contains_key(tr!("при подключении", "at mount")));
    v.click(tr!("Только чтение", "Remount read-only"));
    v.wait(|v| v.dialog.save_mode.is_some());
    assert_eq!(v.dialog.save_mode.take(), Some((key, MountMode::ReadOnly)));
    assert_eq!(v.count("/v1/drives/a:mount"), 2);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn native_mouse_capture_drag_release_and_recapture() {
    use config::JoystickSource::*;
    let mut v = Viewer::open();
    v.ports = [Off, Keys];
    v.click(tr!("Джойстик", "Joystick"));
    let mouse = tr!("Мышь 1351", "1351 mouse");
    v.wait(|v| v.labels.contains_key(mouse));
    v.frame(vec![]);
    let y = v.labels[mouse].y;
    v.click_at(pos2(v.labels[tr!("Порт 2", "Port 2")].x, y));
    assert_eq!(v.ports, [Off, Keys]);
    v.click_at(pos2(v.labels[tr!("Порт 1", "Port 1")].x, y));
    v.wait(|v| v.ports == [Mouse(5), Keys]);
    v.click(tr!("Джойстик", "Joystick"));
    v.dialog.live_screen.as_mut().unwrap().upload(&v.ctx, VideoFrame {
        width: 384, height: 272, rgb: vec![0; 384 * 272 * 3],
    });
    let active = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().keyboard().mouse_active();
    v.wait(|v| v.labels.contains_key(tr!("Щёлкните по экрану для захвата", "Click picture to capture mouse")));
    v.frame(vec![]);
    let pos = pos2(400., 240.);
    v.click_at(pos);
    assert!(active(&v));
    assert!(v.keyboard_events.is_empty());
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    v.frame(vec![button(true), egui::Event::PointerMoved(pos + vec2(20., -12.)), button(false)]);
    v.wait(|v| v.keyboard_events.len() >= 3);
    for (event, expected) in v.keyboard_events.iter().zip(["press", r#""move":{"x":10,"y":-6}"#, "release"]) {
        assert!(event.contains(r#""kind":"mouse""#) && event.contains(expected), "{event}");
    }
    let escape = |pressed| egui::Event::Key { key: Key::Escape, physical_key: None,
        pressed, repeat: false, modifiers: Modifiers::NONE };
    v.frame(vec![escape(true)]);
    v.frame(vec![escape(false)]);
    v.wait(|v| v.keyboard_events.len() == 4);
    assert!(!active(&v) && v.keyboard_events[3].contains("release_all"));
    v.click_at(pos);
    assert!(active(&v));
    v.frame(vec![button(true)]);
    v.wait(|v| v.keyboard_events.len() == 5);
    v.focused = false;
    v.frame(vec![egui::Event::WindowFocused(false)]);
    v.wait(|v| v.keyboard_events.len() == 6);
    assert!(!active(&v) && v.keyboard_events[5].contains("release_all"));
    assert_eq!(v.ports, [Mouse(5), Keys]);
}

#[test]
fn joystick_menu_routes_arrows_and_fire_to_port_two_then_releases_on_blur() {
    let mut v = Viewer::open();
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.click(tr!("Джойстик","Joystick"));
    let keys = tr!("Клавиши","Keyboard keys");
    v.wait(|v| v.labels.contains_key(keys));
    v.frame(vec![]);
    let first = v.labels[tr!("Порт 1","Port 1")];
    let second = v.labels[tr!("Порт 2","Port 2")];
    assert!(second.x - first.x > 65.);
    v.click_at(pos2(first.x, v.labels[keys].y));
    v.wait(|v| v.ports[0] == config::JoystickSource::Keys);
    v.click_at(pos2(second.x, v.labels[keys].y));
    v.wait(|v| v.ports[1] == config::JoystickSource::Keys);
    assert_eq!(v.ports, [config::JoystickSource::Off, config::JoystickSource::Keys]);
    let down = |key| egui::Event::Key {
        key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE,
    };
    v.frame(vec![down(Key::ArrowLeft),down(Key::Space),egui::Event::Text(" ".into())]);
    v.wait(|v| v.keyboard_events.len() == 2);
    v.focused=false;
    v.frame(vec![egui::Event::WindowFocused(false)]);
    v.wait(|v| v.keyboard_events.len() == 3);
    for body in &v.keyboard_events {
        assert!(body.contains("\"joystick\"") && body.contains("\"port\":2"),"{body}");
    }
    let release = &v.keyboard_events[2];
    assert!(release.contains("release") && release.contains("left") && release.contains("fire"));
}

#[test]
fn focus_captures_the_keyboard_and_escape_releases_it_until_the_next_visit() {
    let mut v = Viewer::open();
    let key = |key, pressed| egui::Event::Key {
        key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE,
    };
    let captured = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured();
    v.wait(captured);
    v.frame(vec![key(Key::F1, true)]);
    v.wait(|v| v.keyboard_events.len() == 1);
    v.frame(vec![key(Key::Escape, true)]);
    v.frame(vec![key(Key::Escape, false), key(Key::F3, true), key(Key::F3, false)]);
    v.wait(|v| v.keyboard_events.len() == 2);
    assert!(!captured(&v));
    v.focused = false;
    v.frame(vec![egui::Event::WindowFocused(false), key(Key::F5, true)]);
    v.focused = true;
    v.frame(vec![egui::Event::WindowFocused(true), key(Key::F7, true)]);
    v.wait(|v| v.keyboard_events.len() == 3);
    v.focused = false;
    v.frame(vec![egui::Event::WindowFocused(false)]);
    v.focused = true;
    v.frame(vec![egui::Event::WindowFocused(true), key(Key::F1, true), key(Key::F1, false)]);
    v.wait(|v| v.keyboard_events.len() == 6);
    for (body, (name, transition)) in v.keyboard_events.iter().zip([
        ("f1", "press"), ("f1", "release"), ("f7", "press"),
        ("f7", "release"), ("f1", "press"), ("f1", "release"),
    ]) {
        assert!(body.contains(&format!(r#""inputs":["{name}"]"#)), "{body}");
        assert!(body.contains(&format!(r#""transition":"{transition}""#)), "{body}");
    }
    assert!(captured(&v));
}

#[test]
fn escape_dismisses_a_live_menu_and_mute_keeps_the_stream_running() {
    let mut v = Viewer::open();
    let stream = tr!("Поток", "Stream");
    let mute = tr!("Без звука", "Mute");
    assert!(!v.labels.contains_key(mute));
    v.menu_command(stream, mute);
    assert!(v.dialog.live_screen.as_ref().unwrap().muted);
    v.click(stream);
    v.wait(|v| v.labels.contains_key(mute));
    for pressed in [true, false] {
        v.frame(vec![egui::Event::Key {
            key: Key::Escape, physical_key: Some(Key::Escape), pressed,
            repeat: false, modifiers: Modifiers::NONE,
        }]);
    }
    v.wait(|v| !v.labels.contains_key(mute));
    v.wait_for_running();
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn stop_keeps_viewer_open_and_title_bar_x_returns_after_streams_stop() {
    let mut v = Viewer::open();
    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| {
        v.labels
            .contains_key(tr!("Трансляция остановлена.", "Stream stopped."))
    });
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
    assert_eq!(
        v.count("/v1/streams/audio:start"),
        v.count("/v1/streams/audio:stop")
    );
    assert!(v.dialog.live_screen.is_some());
    v.menu_command(tr!("Поток", "Stream"), tr!("Запустить поток", "Start stream"));
    v.wait_for_running();
    v.close_requested = true;
    v.wait(|v| v.dialog.live_screen.is_none());
    assert_eq!(v.count("/v1/streams/video:stop"), 2);
    assert_eq!(
        v.count("/v1/streams/audio:start"),
        v.count("/v1/streams/audio:stop")
    );
}
