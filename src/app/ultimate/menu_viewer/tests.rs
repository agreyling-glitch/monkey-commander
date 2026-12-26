use super::*;

pub(super) fn fixture(row: usize) -> Vec<u8> {
    let mut raw = vec![b' '; 2000];
    raw[1000..].fill(15);
    raw[120..125].copy_from_slice(b"Disks");
    raw[160..165].copy_from_slice(b"Games");
    if row < 25 {
        raw[1000 + 40 * row..1040 + 40 * row].fill(0x16);
        return raw;
    }
    // Context menu and save-to-flash layouts, including the background cursor.
    let prompt = row >= 40;
    let (left, right, top, bottom, parent) = if prompt {
        (9, 32, 10, 14, 16)
    } else {
        (27, 38, 3, 9, 3)
    };
    raw[1000 + 40 * parent..1040 + 40 * parent].fill(0x16);
    for y in top..=bottom {
        let start = y * 40 + left;
        let end = y * 40 + right;
        raw[1000 + start..=1000 + end].fill(15);
        raw[start..=end].fill(if y == top || y == bottom { 2 } else { 32 });
        raw[start] = if y == top {
            if prompt { 1 } else { 2 }
        } else if y == bottom {
            5
        } else {
            4
        };
        raw[end] = if y == top {
            3
        } else if y == bottom {
            6
        } else {
            4
        };
    }
    if prompt {
        raw[450..472].copy_from_slice(b"Save changes to Flash?");
        raw[536..545].copy_from_slice(b" Yes  No ");
        let range = if row == 40 { 536..541 } else { 541..545 };
        for c in &mut raw[range] {
            *c |= 128;
        }
    } else {
        for (i, label) in ["Enter", "Copy to...", "Move to...", "Rename", "Delete"]
            .iter()
            .enumerate()
        {
            let start = (4 + i) * 40 + 28;
            raw[start..start + label.len()].copy_from_slice(label.as_bytes());
        }
        let start = (row - 30) * 40 + 28;
        raw[1000 + start..1010 + start].fill(0x16);
    }
    raw
}

#[test]
fn menu_viewer_routes_clicks_keys_and_local_search() {
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let target = UltimateTarget {
        accent: None,
        site: Site::parse_url("ftp://anonymous@localhost").unwrap(),
        live: Default::default(),
        wake: None,
        name: "Test".into(),
        http_port: 80,
        client: Arc::new(UltimateClient::new("localhost", 80, "").unwrap()),
    };
    let (session, commands) = session::fixture_session(Screen::decode(&fixture(3)).unwrap());
    let mut viewer = MenuViewer {
        target,
        session,
        texture: None,
        modern: true,
        query: String::new(),
        wheel: 0.,
        focus: false,
        auto_show: false,
    };
    let mut time = 0.;
    let probe = std::cell::Cell::new("G");
    let mut frame = |viewer: &mut MenuViewer, events: Vec<egui::Event>| {
        time += 0.04;
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                events,
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 720.))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| viewer.show(ui));
            },
        );
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == probe.get() => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| {
                assert!(viewer.texture.is_some());
                pos2(0., 0.)
            })
    };
    let pos = frame(&mut viewer, vec![]);
    for activate in [false, true] {
        for pressed in [true, false] {
            frame(
                &mut viewer,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(
            matches!(commands.try_recv().unwrap().1,Command::Pick{target,activate:a} if a==activate && target.span.row==4)
        );
    }
    frame(
        &mut viewer,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0., -1.),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(
        matches!(commands.try_recv().unwrap().1,Command::Tap(keys) if keys==["cursor_up_down"])
    );
    for pressed in [true, false] {
        frame(
            &mut viewer,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    assert!(matches!(commands.try_recv().unwrap().1,Command::Tap(keys) if keys==["inst_del"]));
    frame(&mut viewer, vec![egui::Event::Copy]);
    assert_eq!(
        viewer.session.message,
        tr!("Экран скопирован", "Screen copied")
    );
    // Rapid clicks across two choices in one screen widget must never submit.
    viewer.session.frame = Some(Screen::decode(&fixture(40)).unwrap());
    for _ in 0..12 {
        frame(&mut viewer, vec![]);
    }
    for (letter, col) in [("Y", 17), ("N", 22)] {
        probe.set(letter);
        let pos = frame(&mut viewer, vec![]);
        for pressed in [true, false] {
            frame(
                &mut viewer,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(
            matches!(commands.try_recv().unwrap().1,Command::Pick{target,activate:false} if target.span.contains(col,13))
        );
    }
    viewer.modern = false;
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    for (k, expected) in [
        (Key::ArrowUp, vec!["left_shift", "cursor_up_down"]),
        (Key::F8, vec!["left_shift", "f7"]),
        (Key::Enter, vec!["return"]),
    ] {
        frame(&mut viewer, vec![key(k, Modifiers::NONE)]);
        assert!(matches!(commands.try_recv().unwrap().1,Command::Tap(keys) if keys==expected));
    }
    frame(&mut viewer, vec![key(Key::F, Modifiers::COMMAND)]);
    frame(&mut viewer, vec![egui::Event::Text("Games".into())]);
    assert_eq!(viewer.query, "Games");
    assert!(commands.try_recv().is_err());
}

#[test]
fn menu_popup_hit_testing_excludes_parent_rows_and_prompt_text() {
    let s = Screen::decode(&fixture(37)).unwrap();
    let nav = Navigation::read(&s);
    assert_eq!(nav.hit(1, 3), None);
    assert_eq!(nav.hit(3, 5), None);
    assert_eq!(nav.hit(27, 7), None);
    assert_eq!(nav.selected, nav.hit(29, 7));
    assert_eq!(nav.selected.unwrap().start, 28);
    let s = Screen::decode(&fixture(40)).unwrap();
    let nav = Navigation::read(&s);
    assert_eq!(nav.hit(11, 11), None);
    assert_eq!(nav.hit(14, 16), None);
    assert_eq!(nav.selected, nav.hit(18, 13));
    assert_ne!(nav.selected, nav.hit(22, 13));
    let target = nav.target(&s, nav.hit(22, 13).unwrap());
    let mut changed = fixture(41);
    changed[450] = b'X';
    assert!(target.position(&Screen::decode(&changed).unwrap()).is_err());
}
