use super::*;

fn entry(path: PathBuf) -> Game {
    Game {
        title: path.file_stem().unwrap().to_string_lossy().into_owned(),
        files: vec![path],
        ..Default::default()
    }
}

#[test]
fn usb_roots_remain_separate_from_sd_and_other_devices() {
    let a = url::Site::parse_url("ftp://anonymous@one.test").unwrap();
    let b = url::Site::parse_url("ftp://anonymous@two.test").unwrap();
    let mut lib = Library::default();
    for root in [
        a.path("/SD"),
        a.path("/USB1"),
        a.path("/USB2"),
        b.path("/USB1"),
    ] {
        lib.db
            .games
            .push(entry(url::join(&root, "Demo.d64").unwrap()));
    }
    lib.rebuild();
    let roots = inventory(&lib);
    assert_eq!(roots.len(), 4);
    assert!(lib.db.games[0].description().contains("Ultimate SD"));
    assert!(lib.db.games[1].description().contains("Ultimate USB"));
    for (i, p) in [
        a.path("/SD"),
        a.path("/USB1"),
        a.path("/USB2"),
        b.path("/USB1"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            roots
                .iter()
                .any(|s| s.ids == [i] && s.root == Root::Ultimate(p.clone()))
        );
    }
}

#[test]
fn infers_old_roots_without_swallowing_siblings_and_remembers_scans() {
    let parent = std::env::temp_dir();
    let a = parent.join("one-v5");
    let b = parent.join("one-v50");
    let mut lib = Library::default();
    for path in [
        a.join("Quest.crt"),
        a.join("extras/Quest.prg"),
        b.join("Other.crt"),
    ] {
        lib.db.games.push(entry(path));
    }
    lib.rebuild();
    let roots = inventory(&lib);
    assert_eq!(roots.len(), 2);
    assert_eq!(roots[0].titles, 1);
    assert_eq!(roots[0].ids, vec![0, 1]);
    assert!(roots[0].inferred);
    assert_eq!(local_ids(&lib.db, &a), vec![0, 1]);
    lib.db.remember_folder(a.join("extras"));
    lib.db.remember_folder(a.clone());
    lib.db.remember_folder(a.join("extras"));
    assert_eq!(lib.db.library_folders, vec![a]);
    assert!(!inventory(&lib)[0].inferred);
}

fn catalog(dir: &Path) -> Collection {
    let mut g = entry(dir.join("old/Frogger.crt"));
    g.favourite = true;
    g.plays = 17;
    g.played = 47;
    g.profile = Some("PAL.json".into());
    g.art = Some("cover.png".into());
    g.preferred = true;
    g.alias = Some("Frogs".into());
    let mut db = Collection {
        schema: 2,
        games: vec![
            g,
            entry(dir.join("old/Unmatched.crt")),
            entry(dir.join("old-other/Other.prg")),
        ],
        ..Default::default()
    };
    db.joystick_ports
        .insert("auto:frogger".into(), joystick::Mode::Swapped);
    db
}

#[test]
fn cleanup_scopes_to_one_tree_and_removes_only_selected_missing_versions() {
    let dir = std::env::temp_dir().join(format!("mc-clean-{:016x}", getrandom::u64().unwrap()));
    let old = dir.join("old");
    let extra = old.join("extras");
    let file = dir.join("game-library.json");
    let freeze = dir.join("captures");
    fs::create_dir_all(&extra).unwrap();
    fs::create_dir(dir.join("old-other")).unwrap();
    let present = extra.join("Unmatched.crt");
    fs::write(&present, b"other version").unwrap();
    let mut db = catalog(&dir);
    db.remember_folder(old.clone());
    db.games.insert(0, entry(present.clone()));
    let saves = states::folder(&file, &db.games[1]).unwrap();
    fs::create_dir_all(&saves).unwrap();
    fs::write(saves.join("slot"), b"progress").unwrap();
    let disks = |name: &str| {
        let mut game = entry(extra.join(format!("{name} A.d64")));
        game.files.push(extra.join(format!("{name} B.d64")));
        game
    };
    let partial = disks("Partial");
    fs::write(&partial.files[1], b"disk B").unwrap();
    db.games.extend([
        partial,
        entry(old.join("offline/Quest.crt")),
        disks("Gone"),
        entry(extra.join("Keep.crt")),
        entry("ftp://c64/SD/Quest.crt".into()),
    ]);
    db.save(&file).unwrap();
    let preview = |folder| {
        Plan::build(
            Operation::Cleanup(Box::new(Cleanup {
                folder,
                ..Default::default()
            })),
            vec![],
            &db,
            &file,
            &freeze,
            &Progress::default(),
        )
        .unwrap()
    };
    let all = preview(None);
    assert_eq!(all.ids, vec![1, 2, 3, 6, 7]);
    assert!(matches!(&all.op, Operation::Cleanup(c) if c.skipped == 1));
    let mut plan = preview(Some(old));
    assert_eq!(plan.ids, vec![1, 2, 6, 7]);
    assert_eq!(plan.protected, HashSet::from([0]));
    assert!(plan.verify(&file, &freeze, &Progress::default()).is_err());
    let Operation::Cleanup(c) = &mut plan.op else {
        unreachable!()
    };
    assert_eq!((c.checked, c.skipped), (7, 0));
    assert_eq!(c.incomplete.len(), 1);
    assert_eq!(c.incomplete[0].0.files, db.games[4].files);
    assert_eq!(c.incomplete[0].1, vec![0]);
    assert_eq!(c.unavailable.len(), 1);
    assert_eq!(c.unavailable[0].files, db.games[5].files);
    assert!(c.selected.is_empty());
    // Selection is indexed by missing entries, not by catalogue position.
    c.selected.extend([1, 2]);
    plan.verify(&file, &freeze, &Progress::default()).unwrap();
    let next = plan.updated(&db, true).unwrap();
    let mut expected = db.clone();
    expected.games.remove(6);
    expected.games.remove(2);
    assert_eq!(
        backup::comparable(&next).unwrap(),
        backup::comparable(&expected).unwrap()
    );
    backup::apply(&file, &db, &next).unwrap();
    let restored = backup::restore(&file, &next, &backup::list(&file)[0]).unwrap();
    assert_eq!(
        backup::comparable(&restored).unwrap(),
        backup::comparable(&db).unwrap()
    );
    assert_eq!(fs::read(present).unwrap(), b"other version");
    assert_eq!(fs::read(&db.games[4].files[1]).unwrap(), b"disk B");
    assert_eq!(fs::read(saves.join("slot")).unwrap(), b"progress");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cleanup_rechecks_the_whole_batch_before_any_write() {
    let dir = std::env::temp_dir().join(format!("mc-recheck-{:016x}", getrandom::u64().unwrap()));
    let file = dir.join("game-library.json");
    let freeze = dir.join("captures");
    let folder = dir.join("old");
    fs::create_dir_all(&folder).unwrap();
    let mut db = catalog(&dir);
    db.games[1] = entry(dir.join("Quest A.d64"));
    db.games[1].files.push(dir.join("Quest B.d64"));
    db.save(&file).unwrap();
    let original = fs::read(&file).unwrap();
    let mut plan = Plan::build(
        Operation::Cleanup(Box::default()),
        vec![],
        &db,
        &file,
        &freeze,
        &Progress::default(),
    )
    .unwrap();
    let Operation::Cleanup(c) = &mut plan.op else {
        unreachable!()
    };
    c.selected.extend([0, 1]);
    let verify = || plan.verify(&file, &freeze, &Progress::default());
    verify().unwrap();
    let returned = &db.games[1].files[1];
    fs::write(returned, b"returned side").unwrap();
    assert!(verify().is_err());
    assert_eq!(fs::read(returned).unwrap(), b"returned side");
    fs::remove_file(returned).unwrap();
    fs::remove_dir(&folder).unwrap();
    assert!(verify().is_err());
    fs::create_dir(&folder).unwrap();
    verify().unwrap();
    let saves = states::folder(&file, &db.games[0]).unwrap();
    fs::create_dir_all(&saves).unwrap();
    fs::write(saves.join("slot"), b"new save").unwrap();
    assert!(verify().is_err());
    assert!(backup::list(&file).is_empty());
    assert_eq!(fs::read(&file).unwrap(), original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replacement_keeps_original_save_links_and_preserves_the_title_once() {
    let dir = std::env::temp_dir().join(format!("mc-source-{:016x}", getrandom::u64().unwrap()));
    let old = dir.join("old");
    let new = dir.join("new");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(new.join("Games/f")).unwrap();
    fs::write(old.join("Frogger.crt"), b"v5").unwrap();
    fs::write(old.join("Unmatched.crt"), b"v5 only").unwrap();
    fs::write(new.join("Games/f/Frogger.crt"), b"v6").unwrap();
    fs::write(new.join("Games/f/Future.crt"), b"new").unwrap();
    let file = dir.join("game-library.json");
    let db = catalog(&dir);
    let saves = states::folder(&file, &db.games[0]).unwrap();
    fs::create_dir_all(&saves).unwrap();
    fs::write(saves.join("slot"), b"original save").unwrap();
    db.save(&file).unwrap();
    let preview = |op| {
        Plan::build(
            op,
            vec![0, 1],
            &db,
            &file,
            &dir.join("captures"),
            &Progress::default(),
        )
    };
    assert!(preview(Operation::Replace(old.clone(), old.join("nested"))).is_err());
    let plan = preview(Operation::Replace(old.clone(), new.clone())).unwrap();
    let check = || plan.verify(&file, &dir.join("captures"), &Progress::default());
    check().unwrap();
    assert_eq!(plan.protected, HashSet::from([0]));
    assert_eq!(plan.diff.pairs.len(), 1);
    assert!(!plan.diff.pairs[0].2);
    assert_eq!(plan.diff.added.len(), 1);
    assert_eq!(plan.diff.missing, vec![1]);
    assert!(backup::list(&file).is_empty());
    assert_eq!(plan.updated(&db, true).unwrap().games.len(), 5);
    let next = plan.updated(&db, false).unwrap();
    assert_eq!(next.games.len(), 4);
    let new_game = &next.games[0];
    assert!(new_game.files[0].starts_with(&new));
    assert!(new_game.preferred && new_game.favourite);
    assert_eq!(new_game.art, db.games[0].art);
    assert_eq!(new_game.profile, db.games[0].profile);
    assert_eq!(new_game.alias, db.games[0].alias);
    assert_eq!(next.joystick_ports, db.joystick_ports);
    let idx = Index::build(&next);
    assert_eq!(idx.title(0).plays, 17);
    assert_eq!(idx.title(0).members.len(), 2);
    assert_eq!(local_ids(&next, &old).len(), 1);
    assert_eq!(next.games[1].files, db.games[2].files);
    backup::apply(&file, &db, &next).unwrap();
    let restored = backup::restore(&file, &next, &backup::list(&file)[0]).unwrap();
    assert_eq!(restored.games[0].files, db.games[0].files);
    let removal = preview(Operation::Remove(Root::Local(old.clone()))).unwrap();
    assert_eq!(removal.updated(&db, true).unwrap().games.len(), 2);
    assert_eq!(removal.updated(&db, false).unwrap().games.len(), 1);
    assert_eq!(fs::read(old.join("Frogger.crt")).unwrap(), b"v5");
    assert_eq!(fs::read(saves.join("slot")).unwrap(), b"original save");
    fs::remove_file(new.join("Games/f/Frogger.crt")).unwrap();
    assert!(check().is_err());
    assert!(plan.updated(&next, true).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn adding_twice_then_replacing_an_imported_destination_preserves_other_sources() {
    let dir = std::env::temp_dir().join(format!("mc-existing-{:016x}", getrandom::u64().unwrap()));
    let file = dir.join("game-library.json");
    let new = dir.join("new");
    let old = dir.join("old");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir(&new).unwrap();
    fs::write(old.join("Frogger.crt"), b"original").unwrap();
    fs::write(new.join("Frogger.crt"), b"updated").unwrap();
    let mut db = catalog(&dir);
    db.joystick_ports
        .insert("auto:unmatched".into(), joystick::Mode::Normal);
    let add = |db| {
        Plan::build(
            Operation::Add(new.clone()),
            vec![],
            db,
            &file,
            &dir,
            &Progress::default(),
        )
        .unwrap()
    };
    let mut both = add(&db).updated(&db, true).unwrap();
    assert!(add(&both).incoming.is_empty());
    both.games.last_mut().unwrap().plays = 2;
    both.games.push(entry(new.join("previously-removed.crt")));
    let preview = Plan::build(
        Operation::Replace(old, new.clone()),
        vec![0, 1],
        &both,
        &file,
        &dir,
        &Progress::default(),
    )
    .unwrap();
    let next = preview.updated(&both, false).unwrap();
    assert_eq!(next.games.len(), 4);
    assert_eq!(next.games[0].plays, 19);
    assert_eq!(next.games[1].title, "Unmatched");
    assert_eq!(local_ids(&next, &new).len(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires an explicit local catalogue. Reads metadata without applying the preview"]
fn preview_missing_in_large_catalogue() {
    let file = PathBuf::from(std::env::var_os("MC_TEST_CATALOGUE").expect("choose a fixture"));
    // Read directly so even a pre-migration catalogue remains untouched.
    let original = fs::read(&file).unwrap();
    let db: Collection = serde_json::from_slice(&original).unwrap();
    assert!(!db.games.is_empty());
    let start = std::time::Instant::now();
    let plan = Plan::build(
        Operation::Cleanup(Box::default()),
        vec![],
        &db,
        &file,
        Path::new(""),
        &Progress::default(),
    )
    .unwrap();
    let Operation::Cleanup(c) = &plan.op else {
        unreachable!()
    };
    assert_eq!(c.checked + c.skipped, db.games.len());
    assert!(c.selected.is_empty());
    assert!(plan.protected.len() <= plan.old.len());
    println!(
        "Checked {} in {:?}, skipped {}, missing {}, incomplete {}, unavailable {}, possible saves {}",
        c.checked,
        start.elapsed(),
        c.skipped,
        plan.old.len(),
        c.incomplete.len(),
        c.unavailable.len(),
        plan.protected.len()
    );
    assert_eq!(fs::read(&file).unwrap(), original);
}

#[test]
#[ignore = "requires an explicit local catalogue and two local folders. Only writes to a new temporary directory"]
fn preview_and_rollback_large_collection() {
    let input = |var| PathBuf::from(std::env::var_os(var).expect("supply preview fixtures"));
    let (dbfile, from, to) = (
        input("MC_TEST_CATALOGUE"),
        input("MC_TEST_FROM"),
        input("MC_TEST_TO"),
    );
    let mut lib = Library::default();
    lib.db = serde_json::from_slice(&fs::read(&dbfile).unwrap()).unwrap();
    lib.rebuild();
    let ids = local_ids(&lib.db, &from);
    assert!(!ids.is_empty());
    assert!(inventory(&lib).iter().any(|s| s.ids == ids));
    let plan = Plan::build(
        Operation::Replace(from.clone(), to.clone()),
        ids,
        &lib.db,
        &dbfile,
        &config::home().join("Monkey Freeze/Games"),
        &Progress::default(),
    )
    .unwrap();
    let d = &plan.diff;
    let same = d.pairs.iter().filter(|p| p.2).count();
    println!(
        "Old {}, incoming {}, unchanged {}, updated {}, new {}, missing {} ({} unclear), save-linked {}",
        plan.old.len(),
        plan.incoming.len(),
        same,
        d.pairs.len() - same,
        d.added.len(),
        d.missing.len(),
        d.ambiguous.len(),
        plan.protected.len()
    );
    assert_eq!(d.pairs.len() + d.missing.len(), plan.old.len());
    assert_eq!(d.pairs.len() + d.added.len(), plan.incoming.len());
    plan.verify(
        &dbfile,
        &config::home().join("Monkey Freeze/Games"),
        &Progress::default(),
    )
    .unwrap();
    let next = plan.updated(&lib.db, true).unwrap();
    let plays = |c: &Collection| c.games.iter().map(|g| g.plays).sum::<u64>();
    assert_eq!(plays(&next), plays(&lib.db));
    let paths: HashSet<_> = next.games.iter().flat_map(|g| &g.files).collect();
    for (i, g) in lib.db.games.iter().enumerate() {
        if !g.files[0].starts_with(&from)
            || plan
                .ids
                .binary_search(&i)
                .is_ok_and(|id| plan.protected.contains(&id))
        {
            assert!(g.files.iter().all(|p| paths.contains(p)));
        }
    }
    println!(
        "Result {} entries, {} retained from previous collection",
        next.games.len(),
        local_ids(&next, &from).len()
    );
    let dir = std::env::temp_dir().join(format!("mc-rollback-{:016x}", getrandom::u64().unwrap()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("game-library.json");
    fs::copy(&dbfile, &path).unwrap();
    backup::apply(&path, &lib.db, &next).unwrap();
    let restored = backup::restore(&path, &next, &backup::list(&path)[0]).unwrap();
    assert_eq!(
        backup::comparable(&restored).unwrap(),
        backup::comparable(&lib.db).unwrap()
    );
    assert_eq!(restored.games.len(), lib.db.games.len());
    assert_eq!(plays(&restored), plays(&lib.db));
    fs::remove_dir_all(dir).unwrap();
}
