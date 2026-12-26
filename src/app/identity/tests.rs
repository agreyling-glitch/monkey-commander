use super::*;
use monkey_commander_infra::ultimate::UltimateClient;

fn profile(host: &str, name: &str, accent: [u8; 3]) -> Connection {
    Connection {
        url: format!("ftp://anonymous@{host}"),
        name: name.into(),
        ultimate_http_port: Some(80),
        ultimate_accent: Some(accent),
        ..Default::default()
    }
}

// A local client is sufficient to model the session. No login or device query.
fn session(url: &str, name: &str, port: u16, accent: Option<[u8; 3]>) -> UltimateTarget {
    UltimateTarget {
        site: Site::parse_url(url).unwrap(),
        name: name.into(),
        http_port: port,
        accent,
        client: Arc::new(UltimateClient::new("127.0.0.1", port, "").unwrap()),
        live: Default::default(),
        wake: None,
    }
}

#[test]
fn each_pane_uses_its_own_machine_and_paired_wireless_route() {
    let mut studio = profile("studio-lan", "Studio", [24, 150, 220]);
    studio.ultimate_accent = None;
    studio.ultimate_wifi = "studio-wifi".into();
    let saved = [studio, profile("den", "Den", [240, 165, 15])];
    let live = [session(
        "ftp://anonymous@studio-wifi",
        "Studio",
        80,
        saved[0].ultimate_accent,
    )];
    let machines = Directory {
        saved: &saved,
        live: &live,
    };
    let left = machines
        .get(Path::new("ftp://anonymous@studio-wifi/SD/Games"))
        .unwrap();
    let right = machines
        .get(Path::new("ftp://anonymous@den/SD/Games"))
        .unwrap();
    assert_eq!(left.name, "Studio");
    assert_eq!(left.site, live[0].site);
    assert!(left.connected);
    assert_eq!(left.accent, profile_accent(&saved[0]));
    assert_eq!(right.name, "Den");
    assert!(!right.connected);
    assert_eq!(right.accent, Color32::from_rgb(240, 165, 15));

    let offline = Directory {
        saved: &saved,
        live: &[],
    };
    for url in [
        "ftp://anonymous@studio-lan/SD",
        "ftp://anonymous@studio-wifi/SD",
    ] {
        let restored = offline.get(Path::new(url)).unwrap();
        assert_eq!(restored.name, left.name);
        assert_eq!(restored.accent, left.accent);
        assert!(!restored.connected);
    }
}

#[test]
fn a_shared_ftp_url_needs_a_live_session_to_disambiguate_the_ultimate() {
    let device = profile("shared", "Studio", [24, 150, 220]);
    let file_login = Connection {
        url: device.url.clone(),
        ..Default::default()
    };
    let mut other = profile("shared", "Den", [240, 165, 15]);
    other.ultimate_http_port = Some(8080);
    let path = Path::new("ftp://anonymous@shared/SD");
    for saved in [[device.clone(), file_login], [device.clone(), other]] {
        let offline = Directory {
            saved: &saved,
            live: &[],
        };
        assert!(offline.get(path).is_none());
        let live = [session(&device.url, "Studio", 80, device.ultimate_accent)];
        let online = Directory {
            saved: &saved,
            live: &live,
        };
        let machine = online.get(path).unwrap();
        assert_eq!(machine.name, "Studio");
        assert!(machine.connected);
        assert_eq!(machine.accent, profile_accent(&device));
        for other_url in [
            "ftp://guest@shared/SD",
            "ftp://anonymous@shared:2121/SD",
            "sftp://anonymous@shared/SD",
        ] {
            assert!(online.get(Path::new(other_url)).is_none());
        }
    }
}

#[test]
fn unnamed_ultimate_label_omits_login_but_tooltip_has_the_actual_ftp_endpoint() {
    let url = "ftp://guest@192.0.2.42:2121";
    let live = [session(url, "192.0.2.42", 80, None)];
    let machines = Directory {
        saved: &[],
        live: &live,
    };
    let machine = machines.get(Path::new(url)).unwrap();
    assert_eq!(machine.name, "C64 Ultimate · 192.0.2.42");
    let tip = fields(&machine.site, true)
        .map(|(_, value)| value)
        .join(" ");
    for detail in ["guest", "192.0.2.42", "2121"] {
        assert!(tip.contains(detail), "{tip}");
    }
    assert_ne!(fields(&machine.site, true), fields(&machine.site, false));
    let mut site = machine.site;
    site.user = "guest:private".into();
    assert!(
        fields(&site, true)
            .iter()
            .all(|(_, value)| !value.contains("private"))
    );
}

#[test]
fn same_path_rename_refreshes_the_window_title_but_edit_path_keeps_the_ftp_url() {
    let ctx = egui::Context::default();
    let mut settings = Settings::default();
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Some(std::env::current_dir().unwrap()),
        settings,
    );
    let title = |app: &mut MonkeyCommanderApp| {
        let mut out = ctx.run_ui(Default::default(), |_| app.update_window_title(&ctx));
        out.textures_delta.clear();
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                egui::ViewportCommand::Title(s) => Some(s.clone()),
                _ => None,
            })
    };
    app.ultimate_sessions.push(session(
        "ftp://anonymous@studio",
        "Studio",
        80,
        Some([0, 150, 230]),
    ));
    let root = Path::new("ftp://anonymous@studio/");
    let machine = Directory {
        saved: &[],
        live: &app.ultimate_sessions,
    }
    .get(root)
    .unwrap();
    app.ap().path = root.to_owned();
    assert_eq!(machine.tab_title(app.ap_ref()), "Studio");
    let view = PathBuf::from("d64+ftp://anonymous@studio/SD/Games/Quest.d64");
    app.ap().path = view.clone();
    let tab = machine.tab_title(app.ap_ref());
    assert!(tab.starts_with("Studio") && tab.ends_with("Quest.d64"));
    assert_eq!(
        machine.folder(&view).as_deref(),
        Some("/SD/Games/Quest.d64")
    );
    assert_eq!(
        title(&mut app).as_deref(),
        Some("Monkey Commander — Studio")
    );
    assert_eq!(title(&mut app), None);
    app.ultimate_sessions[0].name = "Studio desk".into();
    assert_eq!(
        title(&mut app).as_deref(),
        Some("Monkey Commander — Studio desk")
    );
    app.run(Action::EditPath, &ctx);
    assert_eq!(
        app.ap_ref().editing_path.as_deref(),
        Some("ftp://anonymous@studio/SD/Games/Quest.d64")
    );
    assert_eq!(app.ap_ref().path, view);
}

#[test]
fn narrow_breadcrumbs_keep_the_machine_and_leaf_clickable_around_hidden_parents() {
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let live = [session("ftp://anonymous@studio", "Studio", 80, None)];
    let dir = Directory {
        saved: &[],
        live: &live,
    };
    let path = Path::new("ftp://anonymous@studio/SD/Collection/Long folder name/Games");
    let device = dir.get(path).unwrap();
    let mut parts = remote::crumbs(path).unwrap();
    parts[0].0.clone_from(&device.name);
    let rect = Rect::from_min_size(pos2(10., 10.), vec2(245., 36.));
    let frame = |events| {
        let mut action = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                action = device.breadcrumbs(ui, 0, rect, &parts);
            },
        );
        out.textures_delta.clear();
        (action, out.shapes)
    };
    let (_, shapes) = frame(vec![]);
    let label = |name: &str| {
        shapes.iter().find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {
                return None;
            };
            (t.galley.job.text == name).then(|| t.pos + t.galley.size() * 0.5)
        })
    };
    let root = label("Studio").unwrap();
    let more = label("…").unwrap();
    let leaf = label("Games").unwrap();
    assert!(label("Collection").is_none());
    assert!(root.x < more.x && more.x < leaf.x && rect.contains(leaf));
    let click = |pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(vec![button(false)]).0
    };
    assert!(matches!(click(root), Some(Action::GoTo(p)) if p == parts[0].1));
    assert!(matches!(click(leaf), Some(Action::EditPath)));
    assert!(click(more).is_none());
    let (_, popup) = frame(vec![]);
    assert!(
        popup
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Collection"))
    );
}
