use super::*;
use egui::{Event, PointerButton, Pos2};
use monkey_commander_infra::{ftp, ultimate::UltimateClient};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

#[test]
fn partial_folder_marks_only_ancestors_of_selected_paths() {
    let mut selection = Selection::default();
    selection.toggle("/USB1/Games/Saves".into(), true);
    assert!(selection.partial("/usb1"));
    assert!(selection.partial("/USB1/Games"));
    assert!(!selection.partial("/USB1/games/saves"));
    assert!(!selection.partial("/USB1/Game"));
    selection.toggle("/USB1".into(), true);
    assert!(!selection.partial("/USB1"));
    assert_eq!(selection.folders.len(), 1);
    selection.toggle("/USB1".into(), false);
    assert!(selection.folders.is_empty());
}

// Register a real, pinned FTP session without touching an Ultimate or the
// user's protection preferences. Directory reads are deliberately refused.
fn source(http_port: u16) -> (UltimateTarget, thread::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        socket.write_all(b"220 Ready\r\n").unwrap();
        for line in BufReader::new(socket.try_clone().unwrap()).lines() {
            let line = line.unwrap();
            let reply = match line.split_whitespace().next().unwrap() {
                "USER" => "230 Logged in",
                "TYPE" | "OPTS" => "200 OK",
                "PWD" => "257 \"/\"",
                "QUIT" => "221 Goodbye",
                _ => "500 Unsupported",
            };
            write!(socket, "{reply}\r\n").unwrap();
            if line == "QUIT" {
                break;
            }
        }
    });
    let site = Site::parse_url(&format!("ftp://anonymous@127.0.0.1:{port}")).unwrap();
    let client = UltimateClient::new(&site.host, http_port, "").unwrap();
    let info = serde_json::from_str(INFO).unwrap();
    client
        .prepare_protection(Some(&site.host), None, http_port, false, Some(&info), None)
        .unwrap();
    ftp::connect(&site, Default::default()).unwrap();
    let client = ftp::register_ultimate(&site, client).unwrap();
    let target = UltimateTarget {
        site,
        client,
        http_port,
        name: "Backup test".into(),
        accent: None,
        live: Default::default(),
        wake: None,
    };
    (target, server)
}

const INFO: &str = r#"{"product":"C64 Ultimate","unique_id":"backup-preview","errors":[]}"#;

fn press(app: &mut MonkeyCommanderApp, form: &mut Create, label: &str) -> bool {
    let ctx = app.ctx.clone();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    let mut time = ctx.input(|i| i.time);
    let mut frame = |events: Vec<Event>| {
        time += 0.25;
        let mut keep = true;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                keep = dialog(ui.ctx(), "storage-review", 870., |ui| {
                    ui.spacing_mut().item_spacing.y = 8.;
                    form.show(ui, app)
                });
            },
        );
        output.textures_delta.clear();
        let position = output.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(t) = &shape.shape else {
                return None;
            };
            let center = t.pos + t.galley.size() * 0.5;
            (t.galley.job.text == label
                && shape.clip_rect.contains(center)
                && bounds.contains(center))
            .then_some(center)
        });
        (keep, position)
    };
    for _ in 0..3 {
        assert!(frame(vec![]).0);
    }
    let pos = frame(vec![]).1.unwrap_or_else(|| panic!("Missing {label}"));
    let click = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    assert!(frame(vec![Event::PointerMoved(pos), click(true)]).0);
    frame(vec![click(false)]).0
}

fn verify_id(http: &TcpListener) {
    let until = Instant::now() + Duration::from_secs(5);
    http.set_nonblocking(true).unwrap();
    let mut socket = loop {
        if let Ok((socket, _)) = http.accept() {
            break socket;
        }
        assert!(Instant::now() < until, "Missing scan ID check");
        thread::sleep(Duration::from_millis(5));
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = BufReader::new(&socket).lines();
    assert!(
        request
            .next()
            .unwrap()
            .unwrap()
            .starts_with("GET /v1/info ")
    );
    for line in request {
        if line.unwrap().is_empty() {
            break;
        }
    }
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{INFO}",
        INFO.len()
    )
    .unwrap();
}

#[test]
fn backup_without_preview_is_verified_and_a_failed_check_never_authorizes_a_partial_backup() {
    let http = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let (target, server) = source(http.local_addr().unwrap().port());
    let ctx = egui::Context::default();
    let mut settings = Settings::default();
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    app.ultimate_sessions.push(target.clone());
    app.queue.paused = true;
    let root = std::env::temp_dir().join(format!(
        "mc-backup-preview-{}-{}",
        std::process::id(),
        target.site.port
    ));
    assert!(!root.exists());
    let mut form = Create::new(root.clone(), target.clone(), Selection::default());
    form.children = Some(Read {
        worker: None,
        cancel: Arc::new(AtomicBool::new(false)),
        result: Some(Ok(store::Folders {
            names: vec!["SD".into()],
            sd_unavailable: false,
        })),
    });
    let backup = "Back up & verify";
    assert!(press(&mut app, &mut form, backup));
    assert!(app.queue.tasks.is_empty());
    form.selection.toggle("/SD".into(), true);
    // A device that loses its card after review cannot silently omit the
    // previous selection. The user can refresh after inserting a card.
    form.children.as_mut().unwrap().result = Some(Ok(store::Folders {
        names: vec!["SD".into(), "USB1".into()],
        sd_unavailable: true,
    }));
    assert!(press(&mut app, &mut form, backup));
    assert!(app.queue.tasks.is_empty());
    assert!(form.selection.folders.contains("/SD"));
    form.children.as_mut().unwrap().result = Some(Ok(store::Folders {
        names: vec!["SD".into()],
        sd_unavailable: false,
    }));
    assert!(!press(&mut app, &mut form, backup));
    assert!(app.queue_open && app.queue.tasks.len() == 1);
    assert!(form.review.is_none());

    // Editing the selection must discard an older preview, including errors.
    form.review = Some(Read {
        worker: None,
        cancel: Arc::new(AtomicBool::new(false)),
        result: Some(Err("Old listing failed".into())),
    });
    assert!(press(&mut app, &mut form, "Configuration profile"));
    assert!(form.selection.config && form.review.is_none());
    assert!(press(&mut app, &mut form, "Configuration profile"));
    assert!(!form.selection.config);

    // Hold the preview at the identity check. A second click cannot submit a
    // second job while this read-only check is running.
    assert!(press(&mut app, &mut form, "Check files"));
    assert!(form.review.as_ref().unwrap().worker.is_some());
    assert!(press(&mut app, &mut form, backup));
    assert_eq!(app.queue.tasks.len(), 1);
    verify_id(&http);
    let until = Instant::now() + Duration::from_secs(5);
    let preview = form.review.as_mut().unwrap();
    while preview.worker.is_some() {
        assert!(Instant::now() < until, "Preview did not finish");
        preview.poll(&ctx);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(preview.result, Some(Err(_))));
    assert_eq!(app.queue.tasks.len(), 1);
    assert!(!press(&mut app, &mut form, backup));
    assert_eq!(app.queue.tasks.len(), 2);
    for task in &app.queue.tasks {
        assert!(task.verify && task.review_required);
        assert!(
            matches!(&task.spec, OpSpec::Copy { sources, dest, overwrite: false }
            if sources.as_slice() == [target.site.path("/SD")] && dest == &root)
        );
    }
    // Start only the direct backup. It must really scan, and refuse to publish
    // when the FTP server rejects the listing.
    app.queue.paused = false;
    app.queue.poll(&StdFileOps, &Waker::noop());
    app.queue.paused = true;
    verify_id(&http);
    let until = Instant::now() + Duration::from_secs(5);
    while app.queue.running().is_some() {
        assert!(Instant::now() < until, "Direct scan did not finish");
        app.queue.poll(&StdFileOps, &Waker::noop());
        thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(app.queue.tasks[0].state, State::Failed(_)));
    assert!(matches!(app.queue.tasks[1].state, State::Pending));
    assert!(!root.exists());

    // Invalidate the pinned session before the retry can run.
    ftp::disconnect(&target.site);
    server.join().unwrap();
    assert!(press(&mut app, &mut form, backup));
    assert_eq!(app.queue.tasks.len(), 2);
    app.queue.paused = false;
    let until = Instant::now() + Duration::from_secs(5);
    while app.queue.is_active() {
        assert!(Instant::now() < until, "Backup worker did not stop");
        app.queue.poll(&StdFileOps, &Waker::noop());
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.queue
            .tasks
            .iter()
            .all(|task| matches!(task.state, State::Failed(_)))
    );
    assert!(!root.exists());
}
