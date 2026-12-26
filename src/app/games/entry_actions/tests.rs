use super::*;

fn fixture(test: impl FnOnce(&mut Library, &Path)) {
    let dir = std::env::temp_dir().join(format!("mc-entry-{:016x}", getrandom::u64().unwrap()));
    fs::create_dir(&dir).unwrap();
    let mut lib = Library::default();
    lib.path = Some(dir.join("game-library.json"));
    lib.db.schema = 2;
    let game = |name: &str, file: &str| Game {
        title: name.into(),
        files: vec![dir.join(file)],
        ..Default::default()
    };
    lib.db.games = vec![
        game("Voyager", "Voyager.crt"),
        game("Orion", "Orion.d64"),
        Game {
            files: vec![dir.join("Voyager A.d64"), dir.join("Voyager B.d64")],
            favourite: true,
            plays: 13,
            played: 55,
            alias: Some("The Voyager".into()),
            art: Some(dir.join("art.png")),
            profile: Some(dir.join("NTSC.json")),
            preferred: true,
            ..game("Voyager", "Voyager A.d64")
        },
        game("Voyager", "Voyager.sid"),
    ];
    fs::write(dir.join("Voyager.crt"), b"original cartridge").unwrap();
    fs::write(dir.join("Orion.d64"), b"other game").unwrap();
    fs::write(dir.join("Voyager B.d64"), b"side b").unwrap();
    lib.save();
    test(&mut lib, &dir);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn removing_one_copy_or_all_versions_and_undoing_preserves_other_titles_and_files() {
    fixture(|lib, dir| {
        let path = lib.path.clone().unwrap();
        let original = fs::read(&path).unwrap();
        for all in [false, true] {
            lib.request_remove(2);
            assert!(lib.entry_actions.busy());
            let mut review = lib.entry_actions.review.take().unwrap();
            assert!(!review.all);
            assert_eq!(review.chosen().len(), 1);
            assert_eq!(review.chosen()[0].1.files.len(), 2);
            review.all = all;
            assert_eq!(review.chosen().len(), if all { 3 } else { 1 });
            lib.selected = 1;
            assert_eq!(fs::read(&path).unwrap(), original);
            lib.apply_review(&review, 0.).unwrap();
            assert!(!lib.entry_actions.busy());
            let stored = Collection::load(&path).unwrap();
            assert_eq!(stored.games.len(), if all { 1 } else { 3 });
            assert_eq!(stored.games[if all { 0 } else { 1 }].title, "Orion");
            assert_eq!(fs::read(dir.join("Voyager B.d64")).unwrap(), b"side b");
            assert_eq!(
                fs::read(dir.join("Voyager.crt")).unwrap(),
                b"original cartridge"
            );
            let undo = lib.entry_actions.undo.take().unwrap();
            lib.undo_entry(undo).unwrap();
            assert_eq!(fs::read(&path).unwrap(), original);
            assert_eq!(lib.selected, 2);
        }
        assert_eq!(backup::list(&path).len(), 4);
    });
}

#[test]
fn relinking_a_missing_disk_keeps_order_history_preferences_and_other_versions() {
    fixture(|lib, dir| {
        let path = lib.path.clone().unwrap();
        let original = fs::read(&path).unwrap();
        let new = dir.join("moved side A.D64");
        fs::write(&new, b"side a").unwrap();
        lib.locate_replacement(2);
        let mut review = lib.entry_actions.review.take().unwrap();
        for p in [
            "Voyager A.d64",
            "Voyager B.d64",
            "Orion.d64",
            "Voyager.crt",
            "Missing.d64",
        ] {
            review.replacement.as_mut().unwrap()[0] = dir.join(p).display().to_string();
            assert!(lib.apply_review(&review, 0.).is_err(), "{p}");
            assert_eq!(fs::read(&path).unwrap(), original);
            assert!(backup::list(&path).is_empty());
        }
        review.replacement.as_mut().unwrap()[0] = format!("\"{}\"", new.display());
        let mut expected = lib.db.clone();
        expected.games[2].files[0] = new.clone();
        lib.apply_review(&review, 0.).unwrap();
        assert_eq!(
            encoded(&lib.db.games).unwrap(),
            encoded(&expected.games).unwrap()
        );
        assert_eq!(lib.index.title(2).name, "The Voyager");
        assert_eq!(lib.selected, 2);
        assert!(lib.index.title(2).fav);
        assert_eq!(lib.index.title(2).plays, 13);
        let undo = lib.entry_actions.undo.take().unwrap();
        lib.undo_entry(undo).unwrap();
        assert_eq!(fs::read(path).unwrap(), original);
        assert_eq!(fs::read(new).unwrap(), b"side a");
    });
}

#[test]
fn stale_selections_and_stale_undo_cannot_overwrite_newer_edits() {
    fixture(|lib, _| {
        let path = lib.path.clone().unwrap();
        lib.request_remove(0);
        let review = lib.entry_actions.review.take().unwrap();
        lib.db.games.swap(0, 1);
        assert!(lib.apply_review(&review, 0.).is_err());
        assert!(backup::list(&path).is_empty());
        lib.db.games.swap(0, 1);
        lib.apply_review(&review, 0.).unwrap();
        lib.db.games[0].plays += 1;
        lib.save();
        let newer = fs::read(&path).unwrap();
        let undo = lib.entry_actions.undo.take().unwrap();
        assert!(lib.undo_entry(undo).is_err());
        assert_eq!(fs::read(&path).unwrap(), newer);
        assert_eq!(backup::list(&path).len(), 1);
        lib.locate_replacement(0);
        let mut review = lib.entry_actions.review.take().unwrap();
        review.replacement = Some(vec!["ftp://user@c64/SD/Game.d64".into()]);
        assert!(lib.apply_review(&review, 0.).is_err());
    });
}

#[test]
fn narrow_dialog_cancel_and_undo_are_clickable_without_changing_game_files() {
    fixture(|lib, dir| {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let mut time = 0.;
        let mut frame = |lib: &mut Library, events| {
            time += 0.18;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(740., 510.))),
                    events,
                    ..Default::default()
                },
                |ui| lib.show_entry_actions(ui.ctx()),
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(t) = &shape.shape else {
                        return None;
                    };
                    let pos = t.pos + t.galley.size() * 0.5;
                    shape
                        .clip_rect
                        .contains(pos)
                        .then_some((t.galley.job.text.clone(), pos))
                })
                .collect::<HashMap<_, _>>()
        };
        let mut click = |lib: &mut Library, name: &str| {
            frame(lib, vec![]);
            frame(lib, vec![]);
            let buttons = frame(lib, vec![]);
            let pos = *buttons
                .get(name)
                .unwrap_or_else(|| panic!("Missing {name} in {:?}", buttons.keys()));
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(lib, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(lib, vec![button(false)]);
        };
        let path = lib.path.clone().unwrap();
        let original = fs::read(&path).unwrap();
        lib.locate_replacement(2);
        click(lib, "Cancel");
        assert!(!lib.entry_actions.busy());
        lib.request_remove(2);
        click(lib, "Cancel");
        assert!(!lib.entry_actions.busy());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(backup::list(&path).is_empty());
        lib.request_remove(2);
        click(lib, "Remove from library");
        assert_eq!(lib.db.games.len(), 3);
        click(lib, "Undo");
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::read(dir.join("Voyager B.d64")).unwrap(), b"side b");
    });
}
