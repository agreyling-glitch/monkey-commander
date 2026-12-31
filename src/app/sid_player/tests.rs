use super::*;
mod advance;

#[test]
fn disconnected_player_shows_named_tasks_without_roadmap_badges() {
    let mut player = Player::default();
    appearance_tests::assert_task_labels(
        &[
            "Add music",
            "SID queue",
            "Playlists",
            if cfg!(windows) { "Tray controls" } else { "Quick controls" },
            "No connected Ultimates",
        ],
        |ctx| assert!(player.show(ctx, &[], None, "", false)),
    );
}

#[test]
fn all_player_controls_use_the_connected_device_and_require_manual_start() {
    let t = target("timer.test", false);
    let id = machine(&t).unwrap();
    let mut player = Player::default();
    player.select(&t);
    for (page, expected) in [
        (
            Page::Live,
            &[
                "Now playing",
                "Open SID queue",
                "Hardware mixer",
                "SID Studio",
            ][..],
        ),
        (
            Page::Tray,
            &[
                "Playback device",
                "Previous file",
                "Start queue",
                "Open Live View",
            ][..],
        ),
        (
            Page::Timing,
            &[
                "Advance automatically at the HVSC length",
                "Start a SID manually to begin timing.",
            ][..],
        ),
    ] {
        player.page(page);
        appearance_tests::assert_task_labels(expected, |ctx| {
            assert!(player.show(ctx, std::slice::from_ref(&t), Some(&t), &id, false));
        });
        assert!(player.queues.values().all(|q| q.timer.is_none()));
        assert!(t.client.sid_session().is_none());
    }
}

#[test]
fn long_launch_paths_wrap_inside_the_review_instead_of_covering_navigation() {
    let t = target("player.test", false);
    let id = machine(&t).unwrap();
    let f = fixture("layout");
    let mut track = Track::inspect(Source::Pc(f.clone()), None, false, None).unwrap();
    fs::remove_dir_all(f.parent().unwrap()).unwrap();
    let path = format!("C:/Music/{}/Example.sid", "Subfolder/".repeat(18));
    track.entry.source = Source::Pc(path.clone().into());
    let mut player = Player::default();
    player.select(&t);
    player.review = Some(Review { track, index: None });
    let targets = [t.clone()];
    for width in [800., 1250.] {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let mut rects = HashMap::new();
        for _ in 0..4 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 900.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(player.show(ui.ctx(), &targets, Some(&t), &id, false));
                },
            );
            out.textures_delta.clear();
            rects.clear();
            for shape in out.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    rects.insert(
                        text.galley.job.text.clone(),
                        Rect::from_min_size(text.pos, text.galley.size()),
                    );
                }
            }
        }
        assert!(rects[&path].top() >= rects["Source"].bottom());
        assert!(rects[&path].left() > rects["Playlists"].right());
        assert!(rects[&path].right() < width);
        assert!(
            rects["Cancel"].bottom() < 865.,
            "The launch controls must be visible without scrolling."
        );
        assert!(rects[&path].top() - rects["Target"].top() < 100.);
    }
}
use monkey_commander_infra::ultimate::{DeviceInfo, UltimateClient};

// Both routines immediately return. No SID register writes or musical content.
fn silent(title: u8) -> Vec<u8> {
    let mut b = vec![0; 126];
    b[..4].copy_from_slice(b"PSID");
    for (at, v) in [
        (4, 2u16),
        (6, 124),
        (8, 0x1000),
        (10, 0x1000),
        (12, 0x1001),
        (14, 3),
        (16, 2),
    ] {
        b[at..at + 2].copy_from_slice(&v.to_be_bytes());
    }
    b[22] = title;
    b[124..].copy_from_slice(&[0x60, 0x60]);
    b
}
fn target(host: &str, real: bool) -> UltimateTarget {
    let client = Arc::new(UltimateClient::new(host, 80, "").unwrap());
    let info: DeviceInfo = if real {
        client.probe_identity().unwrap()
    } else {
        serde_json::from_value(serde_json::json!({"product":"C64 Ultimate","unique_id":host}))
            .unwrap()
    };
    client
        .prepare_protection(Some(host), None, 80, false, Some(&info), None)
        .unwrap();
    UltimateTarget {
        site: Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap(),
        name: host.into(),
        http_port: 80,
        live: Default::default(),
        wake: None,
        accent: None,
        client,
    }
}
fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mc-sid-{name}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("test.sid");
    fs::write(&path, silent(b'A')).unwrap();
    path
}
#[test]
fn queue_moves_and_removal_follow_the_playing_entry_even_with_duplicates() {
    let file = fixture("order");
    let f = Track::inspect(Source::Pc(file.clone()), None, false, None).unwrap();
    assert_eq!(f.entry.song, 2);
    let mut q = Queue::default();
    q.append(vec![f.clone(), f.clone(), f]).unwrap();
    q.current = Some((1, Instant::now()));
    q.move_to(1);
    assert_eq!(q.playing(), Some(0));
    q.remove();
    assert_eq!(q.files.len(), 2);
    q.selected = 0;
    q.remove();
    assert_eq!(q.files.len(), 2);
    q.move_to(1);
    q.selected = 0;
    q.remove();
    assert_eq!(q.playing(), Some(0));
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
}
#[test]
fn playlist_round_trip_keeps_order_subtunes_and_identity_without_login_or_overwrite() {
    let dir = fixture("lists");
    let root = dir.parent().unwrap();
    let t = target("first.test", false);
    let src = Source::from_path(&t.site.path("/USB1/MUSIC/one.sid"), Some(&t)).unwrap();
    let list = Playlist {
        name: "Test".into(),
        entries: vec![
            Entry {
                source: src,
                song: 2,
            },
            Entry {
                source: Source::Pc(dir.clone()),
                song: 1,
            },
        ],
    };
    list.save(root).unwrap();
    assert!(list.save(root).is_err());
    let file = fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .find(|p| p.extension().unwrap() == "json")
        .unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("anonymous"));
    let read = Playlist::load(&file).unwrap();
    assert!(read.conflict("other").is_some());
    assert!(read.conflict(&machine(&t).unwrap()).is_none());
    assert_eq!(read.entries[0].song, 2);
    assert_eq!(read.entries[1].source, Source::Pc(dir.clone()));
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn bad_header_stale_source_missing_file_and_out_of_range_subtune_stop_before_launch() {
    let file = fixture("changed");
    let pc = Source::Pc(file.clone());
    let f = Track::inspect(pc.clone(), None, false, None).unwrap();
    let g = Track::inspect(pc.clone(), Some(1), true, None).unwrap();
    assert_eq!(f.meta.title, g.meta.title);
    assert_eq!(f.digest, g.digest);
    assert!(Track::inspect(pc.clone(), Some(4), false, None).is_err());
    fs::write(&file, silent(b'B')).unwrap();
    let t = target("original.test", false);
    assert!(
        f.launch(&t, &machine(&t).unwrap())
            .unwrap_err()
            .contains("changed")
    );
    fs::write(&file, b"PSID").unwrap();
    assert!(Track::inspect(pc.clone(), None, false, None).is_err());
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
    assert!(Track::inspect(pc, None, false, None).is_err());
}
#[test]
fn queues_are_independent_and_device_sources_cannot_migrate() {
    let a = target("alpha.test", false);
    let b = target("bravo.test", false);
    let path = a.site.path("/SD/file.sid");
    assert!(Source::from_path(&path, Some(&b)).is_err());
    assert!(
        Source::from_path(&path, Some(&a))
            .unwrap()
            .read(Some(&b))
            .is_err()
    );
    let file = fixture("switch");
    let f = Track::inspect(Source::Pc(file.clone()), None, false, None).unwrap();
    let mut p = Player::default();
    let id = machine(&a).unwrap();
    p.select(&a);
    p.append(&id, vec![f]).unwrap();
    p.select(&b);
    assert!(!p.queues.contains_key(&machine(&b).unwrap()));
    assert!(a.client.sid_session().is_none() && b.client.sid_session().is_none());
    assert_eq!(p.queues[&id].files.len(), 1);
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires an explicitly authorised Ultimate, replaces playback with silent test files"]
fn silent_timed_hardware_queue() {
    let host = std::env::var("MC_SID_TEST_HOST").unwrap();
    let t = target(&host, true);
    let id = machine(&t).unwrap();
    let first = fixture("timed");
    let dir = first.parent().unwrap().to_owned();
    let second = dir.join("second.sid");
    fs::write(&second, silent(b'B')).unwrap();
    let mut a = Track::inspect(Source::Pc(first), Some(2), false, Some(&t)).unwrap();
    a.meta.times =
        Some(monkey_commander_infra::hvsc::Lengths::parse_times("0:30 0:02 0:30").unwrap());
    let mut b = Track::inspect(Source::Pc(second), Some(3), false, Some(&t)).unwrap();
    b.meta.times = None;
    let mut p = Player::default();
    p.select(&t);
    p.append(&id, vec![a.clone(), b.clone(), a.clone()])
        .unwrap();
    let ctx = egui::Context::default();
    let mut games = games::Library::default();
    let q = p.queues.get_mut(&id).unwrap();
    assert!(q.can_arm(&t, &id).is_err());
    let stamp = a.launch(&t, &id).unwrap();
    q.current = Some((0, stamp));
    q.arm(&ctx, &t, &id).unwrap();
    q.move_to(1);
    assert!(q.timer.is_none());
    q.move_to(0);
    std::thread::sleep(Duration::from_millis(2250));
    assert_eq!(t.client.sid_session(), Some((stamp, 2, Some(stamp))));
    assert!(q.can_arm(&t, &id).is_err());
    let stamp = a.launch(&t, &id).unwrap();
    q.current = Some((0, stamp));
    q.arm(&ctx, &t, &id).unwrap();
    // Simulate the root viewport being hidden during playback.
    std::thread::sleep(Duration::from_millis(2300));
    while p.queues[&id].timer.is_some() {
        assert!(stamp.elapsed() < Duration::from_secs(15));
        p.poll_timers(&ctx, std::slice::from_ref(&t), &mut games);
        std::thread::sleep(Duration::from_millis(40));
    }
    let q = &p.queues[&id];
    assert_eq!(q.playing(), Some(1), "{}", q.timing_note);
    assert_eq!(t.client.sid_position(), Some((3, 3)));
    assert!(q.can_arm(&t, &id).unwrap_err().contains("No HVSC length"));
    verify(&t, &id).unwrap();
    fs::remove_dir_all(dir).unwrap();
    println!("{host}: cancelled reorder, exact timed handoff and unknown-length stop confirmed");
}

#[test]
#[ignore = "requires an explicitly authorised Ultimate, interrupts its current program"]
fn silent_hardware_queue() {
    let host = std::env::var("MC_SID_TEST_HOST").expect("Set an authorised test device");
    let t = target(&host, true);
    let id = machine(&t).unwrap();
    let file = fixture("hardware");
    let second = file.with_file_name("second.sid");
    fs::write(&second, silent(b'B')).unwrap();
    let mut q = Queue::default();
    q.append(vec![
        Track::inspect(Source::Pc(file.clone()), None, false, Some(&t)).unwrap(),
        Track::inspect(Source::Pc(second), Some(1), true, Some(&t)).unwrap(),
    ])
    .unwrap();
    assert!(t.client.sid_session().is_none());
    for (i, n) in [(0, 2), (0, 3), (1, 1), (0, 1)] {
        let mut f = q.files[i].clone();
        f.entry.song = n;
        let stamp = f.launch(&t, &id).unwrap();
        q.current = Some((i, stamp));
        assert!(q.sync(&t).is_some());
        assert_eq!(t.client.sid_position(), Some((n, 3)));
        assert_eq!(q.files[i].entry.song, n);
        std::thread::sleep(Duration::from_millis(1250));
    }
    verify(&t, &id).unwrap();
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
}
