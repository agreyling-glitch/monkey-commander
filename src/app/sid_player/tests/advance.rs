use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::atomic::{AtomicBool, AtomicUsize},
};

// Loopback only. Count SID launches separately from periodic identity checks.
struct Fixture {
    target: UltimateTarget,
    posts: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    server: Option<std::thread::JoinHandle<()>>,
    dir: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let result = self.server.take().unwrap().join();
        let cleanup = fs::remove_dir_all(&self.dir);
        if !std::thread::panicking() {
            result.unwrap();
            cleanup.unwrap();
        }
    }
}
impl Fixture {
    fn open(reject: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut target = target("127.0.0.1", false);
        let info = r#"{"product":"C64 Ultimate","unique_id":"timed-queue-fixture","errors":[]}"#;
        target.http_port = port;
        target.client = Arc::new(UltimateClient::new("127.0.0.1", port, "").unwrap());
        target
            .client
            .prepare_protection(
                Some("127.0.0.1"),
                None,
                port,
                false,
                Some(&serde_json::from_str(info).unwrap()),
                None,
            )
            .unwrap();
        let posts = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let counter = posts.clone();
        let done = stop.clone();
        let server = std::thread::spawn(move || {
            while !done.load(Ordering::Acquire) {
                let Ok((stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(3));
                    continue;
                };
                // Windows inherits the listener's nonblocking mode on accept.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut size = 0;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header.trim().is_empty() {
                        break;
                    }
                    if let Some(s) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                        size = s.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; size];
                reader.read_exact(&mut body).unwrap();
                let reply = if line.starts_with("GET /v1/info ") {
                    info
                } else {
                    assert!(
                        line.starts_with("POST /v1/runners:sidplay?songnr="),
                        "{line}"
                    );
                    assert_eq!(&body[..4], b"PSID");
                    if counter.fetch_add(1, Ordering::AcqRel) > 0 && reject {
                        r#"{"errors":["busy"]}"#
                    } else {
                        r#"{"errors":[]}"#
                    }
                };
                write!(
                    &stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
        });
        let p = fixture("timer");
        Self {
            target,
            posts,
            stop,
            server: Some(server),
            dir: p.parent().unwrap().to_owned(),
        }
    }
    fn player(&self, duration: &str) -> (Player, String) {
        let t = &self.target;
        let id = machine(t).unwrap();
        let mut track = Track::inspect(
            Source::Pc(self.dir.join("test.sid")),
            Some(2),
            false,
            Some(t),
        )
        .unwrap();
        track.meta.times =
            Some(monkey_commander_infra::hvsc::Lengths::parse_times(duration).unwrap());
        let stamp = track.launch(t, &id).unwrap();
        let mut next = track.clone();
        next.entry.song = 3;
        let mut p = Player::default();
        p.select(t);
        p.append(&id, vec![track.clone(), next, track]).unwrap();
        let q = p.queues.get_mut(&id).unwrap();
        q.current = Some((0, stamp));
        (p, id)
    }
    fn wait(&self, p: &mut Player, id: &str) {
        let start = Instant::now();
        let ctx = egui::Context::default();
        let mut games = games::Library::default();
        while p.queues[id].timer.is_some() {
            assert!(start.elapsed() < Duration::from_secs(6));
            p.poll_timers(&ctx, std::slice::from_ref(&self.target), &mut games);
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

#[test]
fn advances_only_on_acknowledgement_and_never_retries_or_wraps() {
    for reject in [true, false] {
        let f = Fixture::open(reject);
        let (mut p, id) = f.player("0:05 0:00.400 0:00.250");
        p.queues
            .get_mut(&id)
            .unwrap()
            .arm(&egui::Context::default(), &f.target, &id)
            .unwrap();
        f.wait(&mut p, &id);
        let q = &p.queues[&id];
        assert_eq!(
            q.playing(),
            Some(if reject { 0 } else { 2 }),
            "{}",
            q.timing_note
        );
        assert_eq!(f.posts.load(Ordering::Relaxed), if reject { 2 } else { 3 });
        assert_eq!(q.needs_restart, reject);
        assert!(q.can_arm(&f.target, &id).is_err());
    }
}
#[test]
fn changes_and_disconnection_cancel_the_armed_queue() {
    for action in ["edit", "disconnect", "source", "manual", "unknown"] {
        let f = Fixture::open(false);
        let (mut p, id) = f.player("0:01 0:00.350");
        let q = p.queues.get_mut(&id).unwrap();
        q.arm(&egui::Context::default(), &f.target, &id).unwrap();
        match action {
            "edit" => q.move_to(1),
            "disconnect" => p.disconnect(&f.target),
            "source" => fs::write(f.dir.join("test.sid"), silent(b'Z')).unwrap(),
            "manual" => {
                q.files[1].launch(&f.target, &id).unwrap();
            }
            _ => {}
        }
        f.wait(&mut p, &id);
        let q = &p.queues[&id];
        assert_eq!(
            f.posts.load(Ordering::Relaxed),
            if matches!(action, "unknown" | "manual") {
                2
            } else {
                1
            },
            "{action}"
        );
        if action == "unknown" {
            assert_eq!(q.playing(), Some(1));
            assert!(q.timing_note.contains("No HVSC length"));
        }
        if action == "source" {
            assert!(q.timing_note.contains("changed"));
        }
    }
}
#[test]
fn tray_review_waits_for_acknowledgement_before_reenabling_the_device_selector() {
    let f = Fixture::open(false);
    let (mut p, id) = f.player("0:01 3:24 2:02");
    let t = &f.target;
    p.page(Page::Tray);
    p.compact = true;
    p.review = Some(Review {
        track: p.queues[&id].files[1].clone(),
        index: Some(1),
    });
    p.play(t, &id);
    appearance_tests::assert_task_labels(&["Checking the device and starting playback…"], |ctx| {
        assert!(p.show(ctx, std::slice::from_ref(t), Some(t), &id, false));
    });
    let start = Instant::now();
    let ctx = egui::Context::default();
    let mut games = games::Library::default();
    while p.work.is_some() {
        assert!(start.elapsed() < Duration::from_secs(6));
        p.poll(&ctx, Some(t), &id, &mut games);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(p.compact && !p.sending && p.page == Page::Tray);
    assert_eq!(p.queues[&id].playing(), Some(1));
    assert_eq!(f.posts.load(Ordering::Relaxed), 2);
}

#[test]
fn playing_controls_fit_the_tray_live_panel_and_timer() {
    let f = Fixture::open(false);
    let (mut p, id) = f.player("0:01 3:24 2:02");
    for (page, compact, labels) in [
        (
            Page::Tray,
            false,
            &["Next file", "Open SID queue", "Open Live View"][..],
        ),
        (
            Page::Tray,
            true,
            &["Next file", "Open SID queue", "Open Live View"][..],
        ),
        (
            Page::Live,
            false,
            &[
                "Now playing",
                "Open SID queue",
                "Previous",
                "Hardware mixer",
            ][..],
        ),
        (
            Page::Timing,
            false,
            &["Back to queue", "Advance automatically at the HVSC length"][..],
        ),
    ] {
        p.page(page);
        p.compact = compact;
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1402., 892.));
        for n in 0..4 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |_| {
                    assert!(p.show(
                        &ctx,
                        std::slice::from_ref(&f.target),
                        Some(&f.target),
                        &id,
                        false
                    ));
                },
            );
            out.textures_delta.clear();
            if n == 3 {
                for &label in labels {
                    assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t)
                    if t.galley.job.text==label && s.clip_rect.contains_rect(t.visual_bounding_rect()) && screen.contains_rect(t.visual_bounding_rect()))),"{page:?} compact {compact} clips {label}");
                }
            }
        }
    }
    assert_eq!(f.posts.load(Ordering::Relaxed), 1);
}
