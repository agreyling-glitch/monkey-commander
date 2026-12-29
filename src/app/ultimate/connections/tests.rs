use super::*;
fn target() -> UltimateTarget {
    UltimateTarget {
        site: Site::parse_url("ftp://anonymous@127.0.0.1:2121").unwrap(),
        live: LiveRoute::Current,
        wake: None,
        name: "Test Ultimate".into(),
        accent: None,
        http_port: 8080,
        client: Arc::new(UltimateClient::new("127.0.0.1", 8080, "").unwrap()),
    }
}
fn app(ctx: &egui::Context) -> MonkeyCommanderApp {
    let mut settings = Settings::default();
    settings.restore_session = false;
    MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    )
}
#[test]
fn capabilities_need_independent_observations_and_clear_on_reconnect() {
    let mut t = target();
    let checks = rows(&t, None);
    assert_eq!(checks.len(), 6);
    assert!(checks.iter().all(|r| r.evidence == Evidence::Untested));
    t.client.record(Observed::Files);
    t.live = LiveRoute::Unavailable;
    let checks = rows(&t, None);
    assert_eq!(checks[0].evidence, Evidence::Available);
    assert_eq!(checks[2].evidence, Evidence::Unavailable);
    assert_eq!(checks[3].evidence, Evidence::Untested);
    assert_eq!(checks[4].evidence, Evidence::Untested);
    assert_eq!(checks[5].evidence, Evidence::Untested);
    t.live = LiveRoute::Current;
    t.client.record(Observed::Video);
    assert_eq!(rows(&t, None)[2].evidence, Evidence::Available);
    assert_eq!(rows(&target(), None)[2].evidence, Evidence::Untested);
}
#[test]
fn connection_picker_offers_missing_profiles_without_connecting_or_hiding_work() {
    let mut app = app(&egui::Context::default());
    let t = target();
    app.settings.connections.push(crate::config::Connection {
        url: "ftp://anonymous@127.0.0.2:2121".into(),
        name: "Second".into(),
        ultimate_http_port: Some(8080),
        ..Default::default()
    });
    app.ultimate_sessions.push(t.clone());
    app.open_connections();
    let Modal::Ultimate(d) = &app.modal else {
        panic!("missing review")
    };
    assert!(d.connections.as_ref().unwrap().reconnect);
    assert!(app.sidebar_login.is_none());
    let id = app.queue.push_transfer(
        OpSpec::Copy {
            sources: vec![PathBuf::from("example.d64")],
            dest: t.site.path("/Temp"),
            overwrite: false,
        },
        true,
    );
    app.open_connections();
    let Modal::Ultimate(d) = &app.modal else {
        panic!("missing review")
    };
    assert!(!d.connections.as_ref().unwrap().reconnect);
    assert_eq!(app.active_device_job().unwrap().id, id);
    app.queue.cancel(id);
    assert!(app.active_device_job().is_none());
}
#[test]
fn review_rejects_changed_targets_and_waits_for_device_jobs_only() {
    let mut app = app(&egui::Context::default());
    let mut h = Hub {
        review: Some(Review::read(&app)),
        ..Default::default()
    };
    let t = target();
    app.ultimate_sessions.push(t.clone());
    h.begin_pause(&mut app);
    assert!(!h.stopping && h.error.contains("changed"));
    app.queue.push_transfer(
        OpSpec::Delete {
            sources: vec![PathBuf::from("local.txt")],
        },
        false,
    );
    assert!(app.active_device_job().is_none());
    app.queue.push_transfer(
        OpSpec::Delete {
            sources: vec![t.site.path("/Temp/test")],
        },
        false,
    );
    assert!(app.active_device_job().is_some());
    h.review = Some(Review::read(&app));
    h.begin_pause(&mut app);
    assert!(!h.stopping && h.error.contains("verification"));
    assert_eq!(app.queue.pending_count(), 2);
}
#[test]
fn offline_blocks_old_and_new_requests_until_manual_reconnect() {
    // The production connection policy is process-wide. Isolate it from parallel tests.
    const CHILD: &str = "MC_OFFLINE_POLICY_TEST";
    if std::env::var_os(CHILD).is_none() {
        let dir = std::env::temp_dir().join(format!("mc-offline-{}", getrandom::u64().unwrap()));
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .env("APPDATA", &dir)
            .arg("--exact")
            .arg(std::thread::current().name().unwrap())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        let _ = std::fs::remove_dir(dir.join("Monkey Commander"));
        let _ = std::fs::remove_dir(dir);
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let make = || UltimateClient::new("127.0.0.1", port, "").unwrap();
    let client = make();
    let guard = client.activity().unwrap();
    assert!(access::pause(persist).is_err());
    drop(guard);
    access::pause(persist).unwrap();
    assert!(marker().unwrap().is_file());
    access::resume();
    initialize(&Settings::default());
    assert!(access::offline());
    let other = make();
    for c in [&client, &other] {
        assert!(c.info().unwrap_err().contains("offline"));
        assert!(c.peripherals().unwrap_err().contains("offline"));
        assert!(c.activity().is_err());
    }
    let mut site = target().site;
    site.port = port;
    access::remember_ftp(&site.host, site.port);
    assert!(ftp::connect(&site, Default::default()).is_err());
    assert!(monkey_commander_infra::ultimate::discover().is_err());
    assert!(
        monkey_commander_infra::ultimate::wake::run("", "", 80, "", |_| true)
            .unwrap_err()
            .contains("offline")
    );
    resume().unwrap();
    assert!(!access::offline() && !marker().unwrap().exists());
    assert!(client.info().is_err() && other.info().is_err());
    assert!(listener.accept().is_err());
    assert!(make().activity().is_ok());
}
