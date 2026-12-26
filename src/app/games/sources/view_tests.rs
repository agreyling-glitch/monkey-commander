use super::*;

struct Desktop {
    lib: Library,
    manager: Manager,
    ctx: egui::Context,
    time: f64,
}

impl Desktop {
    fn frame(&mut self, events: Vec<egui::Event>) -> HashMap<String, egui::Pos2> {
        self.time += 0.15;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(740., 510.))),
                events,
                ..Default::default()
            },
            |ui| {
                assert!(self.manager.show(ui, &mut self.lib));
            },
        );
        out.textures_delta.clear();
        assert!(self.manager.error.is_empty(), "{}", self.manager.error);
        out.shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let pos = t.pos + t.galley.size() * 0.5;
                s.clip_rect
                    .contains(pos)
                    .then_some((t.galley.job.text.clone(), pos))
            })
            .collect()
    }

    fn button(&mut self, name: &str) {
        let items = self.frame(vec![]);
        let pos = *items
            .get(name)
            .unwrap_or_else(|| panic!("{name} missing in {:?}", items.keys()));
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        self.frame(vec![button(false)]);
    }

    fn wait(&mut self) {
        let start = std::time::Instant::now();
        while matches!(self.manager.page, Page::Working(_)) {
            self.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
            assert!(start.elapsed().as_secs() < 15);
        }
    }
}

#[test]
fn narrow_window_preview_cancel_confirm_remove_and_restore() {
    let dir =
        std::env::temp_dir().join(format!("mc-sources-ui-{:016x}", getrandom::u64().unwrap()));
    let path = dir.join("game-library.json");
    let from = dir.join("old");
    let to = dir.join("new");
    fs::create_dir_all(&from).unwrap();
    fs::create_dir(&to).unwrap();
    fs::write(from.join("Test.crt"), b"original").unwrap();
    fs::write(to.join("Test.crt"), b"revised").unwrap();
    let mut lib = Library::default();
    lib.db = Collection::load(&path).unwrap();
    lib.path = Some(path.clone());
    lib.db
        .merge(scan(from.clone(), &AtomicBool::new(false)).unwrap().0);
    lib.db.games[0].plays = 9;
    lib.save();
    let original = fs::read(&path).unwrap();
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let mut desktop = Desktop {
        manager: Manager::open(&lib),
        lib,
        ctx,
        time: 0.,
    };
    for cancel in [true, false] {
        desktop.button("Replace collection…");
        desktop.manager.path = to.display().to_string();
        desktop.button("Preview changes");
        desktop.wait();
        let items = desktop.frame(vec![]);
        let pos = items
            .iter()
            .find(|(s, _)| s.starts_with("Test  ·"))
            .unwrap()
            .1;
        desktop.frame(vec![egui::Event::PointerMoved(*pos)]);
        assert!(
            (0..12).any(|_| desktop.frame(vec![]).keys().any(|s| s.contains("Test.crt"))),
            "full file paths should appear on hover"
        );
        desktop.button("Review changes…");
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(backup::list(&path).is_empty());
        if cancel {
            desktop.button("Cancel");
        } else {
            desktop.button("Replace collection");
            desktop.wait();
        }
    }
    assert_eq!(desktop.lib.db.games[0].files, vec![to.join("Test.crt")]);
    assert_eq!(desktop.lib.db.games[0].plays, 9);
    desktop.button("Backups  1");
    desktop.button("Restore…");
    desktop.button("Restore catalogue");
    assert_eq!(desktop.lib.db.games[0].files, vec![from.join("Test.crt")]);
    desktop.button("Remove…");
    desktop.wait();
    desktop.button("Review changes…");
    desktop.button("Remove collection");
    desktop.wait();
    assert!(desktop.lib.db.games.is_empty());
    assert_eq!(backup::list(&path).len(), 3);
    assert!(from.join("Test.crt").is_file());
    assert!(to.join("Test.crt").is_file());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cleanup_review_in_a_narrow_window_keeps_filtered_selections_and_protects_saves() {
    let dir =
        std::env::temp_dir().join(format!("mc-cleanup-ui-{:016x}", getrandom::u64().unwrap()));
    let path = dir.join("game-library.json");
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::default();
    lib.db = Collection::load(&path).unwrap();
    lib.path = Some(path.clone());
    for name in ["Zulu", "Frogger", "Bravo", "Alpha", "Keep"] {
        lib.db.games.push(Game {
            title: name.into(),
            files: vec![dir.join(format!("{name}.crt"))],
            ..Default::default()
        });
    }
    let save = states::folder(&path, &lib.db.games[1]).unwrap();
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("slot"), b"saved").unwrap();
    fs::write(dir.join("Keep.crt"), b"present").unwrap();
    lib.rebuild();
    lib.save();
    let original = fs::read(&path).unwrap();
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let mut desktop = Desktop {
        manager: Manager::open(&lib),
        lib,
        ctx,
        time: 0.,
    };
    desktop.button("Find missing files…");
    desktop.wait();
    desktop.button("Select shown");
    assert!(desktop.frame(vec![]).contains_key("3 selected"));
    desktop.button("Keep entries with possible saves");
    desktop.button("Select shown");
    assert!(desktop.frame(vec![]).contains_key("4 selected"));
    desktop.button("Keep entries with possible saves");
    assert!(desktop.frame(vec![]).contains_key("3 selected"));
    desktop.button("Clear selection");
    for term in ["alpha.crt", "ZULU"] {
        let Page::Preview(r) = &mut desktop.manager.page else {
            panic!()
        };
        r.search = term.into();
        desktop.button("Select shown");
    }
    let filtered = desktop.frame(vec![]);
    assert!(filtered.contains_key("2 selected") && filtered.contains_key("1 hidden by filters"));
    desktop.button("Review removal…");
    let items = desktop.frame(vec![]);
    assert!(items.keys().any(|s| s.starts_with("Alpha  ·")));
    assert!(items.keys().any(|s| s.starts_with("Zulu  ·")));
    desktop.button("Back to results");
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(backup::list(&path).is_empty());
    desktop.button("Review removal…");
    desktop.button("Remove selected");
    desktop.wait();
    let loaded = Collection::load(&path).unwrap();
    assert_eq!(
        loaded
            .games
            .iter()
            .map(|g| g.title.as_str())
            .collect::<Vec<_>>(),
        ["Frogger", "Bravo", "Keep"]
    );
    desktop.button("Backups  1");
    desktop.button("Restore…");
    desktop.button("Restore catalogue");
    assert_eq!(desktop.lib.db.games.len(), 5);
    assert_eq!(fs::read(dir.join("Keep.crt")).unwrap(), b"present");
    assert_eq!(fs::read(save.join("slot")).unwrap(), b"saved");
    fs::remove_dir_all(dir).unwrap();
}
