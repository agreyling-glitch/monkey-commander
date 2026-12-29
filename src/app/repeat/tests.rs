use super::*;
use monkey_commander_core::job::{FileResult, FileStatus};

fn sample() -> Pair {
    Pair::new(
        End::Pc(std::env::temp_dir().join("Demos")),
        End::Ultimate {
            id: "original".into(),
            name: "Goldie".into(),
            folder: "/USB1/Demos".into(),
        },
    )
}

#[test]
fn storage_is_versioned_and_preserves_another_windows_edits() {
    let parent = std::env::temp_dir().join(format!("mc-pairs-{:016x}", getrandom::u64().unwrap()));
    fs::create_dir(&parent).unwrap();
    let p = parent.join("pairs.json");
    let mut pair = sample();
    pair.change("ø.crt", "o.crt");
    let hashes = BTreeMap::from([
        ("ø.crt".into(), "a".repeat(64)),
        ("other.crt".into(), "b".repeat(64)),
    ]);
    pair.record(hashes);
    assert_eq!(pair.approved.len(), 1);
    saved::save(&p, None, Some(&pair)).unwrap();
    assert_eq!(saved::load(&p).unwrap(), vec![pair.clone()]);
    let body = fs::read_to_string(&p).unwrap();
    for word in [
        "password",
        "host",
        "address",
        "overwrite",
        "selected",
        "verify",
        "schedule",
    ] {
        assert!(!body.contains(word));
    }
    let mut other = pair.clone();
    other.name = other.name.to_uppercase();
    assert!(saved::save(&p, None, Some(&other)).is_err());
    other.name = "New pair".into();
    saved::save(&p, Some(&pair), Some(&other)).unwrap();
    assert!(saved::save(&p, Some(&pair), None).is_err());
    assert_eq!(saved::load(&p).unwrap(), vec![other.clone()]);
    assert!(saved::save(&p, Some(&other), None).unwrap().is_empty());
    fs::write(&p, b"bad data").unwrap();
    assert!(saved::save(&p, None, Some(&other)).is_err());
    assert_eq!(fs::read(&p).unwrap(), b"bad data");
    fs::remove_file(&p).unwrap();
    fs::remove_file(p.with_extension("lock")).unwrap();
    fs::remove_dir(parent).unwrap();
}

#[test]
fn alias_change_drops_old_content_proof_for_exact_tree_only() {
    let mut p = sample();
    for key in ["å", "å2"] {
        p.change(key, "a");
    }
    p.record(
        ["å", "å/a.crt", "å2/b.crt"]
            .map(|key| (key.into(), "f".repeat(64)))
            .into(),
    );
    p.change("å", "b");
    assert_eq!(p.approved.keys().collect::<Vec<_>>(), ["å2/b.crt"]);
    p.change("../parent", "no");
    assert!(p.check().is_err());
}

#[test]
fn disconnected_or_mismatched_pair_drops_comparison_and_consent() {
    let pair = sample();
    let mut dialog = Dialog::new(vec![pair.clone()], pair, true);
    dialog.replace = true;
    dialog.selected = vec![true];
    dialog.compare(&[], false);
    assert!(
        !dialog.replace
            && dialog.selected.is_empty()
            && dialog.endpoints.is_none()
            && dialog.work.is_none()
    );
    assert!(dialog.error.unwrap().contains("original Ultimate"));
    let mut pair = sample();
    pair.from = pair.to.clone();
    assert!(pair.check().is_err());
    let End::Ultimate { folder, .. } = &mut pair.to else {
        unreachable!()
    };
    *folder = "/USB1/../Temp".into();
    assert!(pair.to.resolve(&[]).err().unwrap().contains("SD, USB"));
}

#[test]
fn only_verified_folder_receipts_offer_exact_repeat_pair() {
    let pair = sample();
    let root = PathBuf::from(pair.from.folder());
    let dest = PathBuf::from("ftp://anonymous@host/USB1");
    let mut queue = Queue::default();
    queue.push_transfer(
        OpSpec::Copy {
            sources: vec![root.clone()],
            dest: dest.clone(),
            overwrite: false,
        },
        true,
    );
    let task = &mut queue.tasks[0];
    task.state = State::Done("verified".into());
    task.files = vec![FileResult {
        source: root.join("Følder/ø.crt"),
        target: PathBuf::from("ftp://anonymous@host/USB1/Demos/Folder/o.crt"),
        folder: false,
        bytes: 4,
        status: FileStatus::Verified,
        detail: String::new(),
    }];
    let found = history::completed(&pair, task).unwrap();
    assert_eq!(found.to.folder(), "/USB1/Demos");
    assert_eq!(found.names["Følder"], "Folder");
    assert_eq!(found.names["Følder/ø.crt"], "o.crt");
    task.files[0].status = FileStatus::Skipped;
    assert!(history::completed(&pair, task).is_none());
    task.files[0].status = FileStatus::Verified;
    task.files[0].source = root;
    assert!(history::completed(&pair, task).is_none());
}

#[test]
fn saved_pair_editor_and_offline_review_are_available_without_a_device() {
    let ctx = egui::Context::default();
    let mut settings = Settings::default();
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Some(std::env::temp_dir()),
        settings,
    );
    let mut d = Dialog::new(Vec::new(), sample(), false);
    let draw = |d: &mut Dialog, app: &mut MonkeyCommanderApp, label: &str| {
        for _ in 0..3 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1120., 750.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(d.show(app, ui.ctx(), false));
                },
            );
            out.textures_delta.clear();
            if out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text==label))
            {
                return;
            }
        }
        panic!("Missing {label}");
    };
    draw(&mut d, &mut app, "Save & compare");
    d.choose(sample(), &[]);
    draw(&mut d, &mut app, "Compare again");
    assert!(app.queue.tasks.is_empty());
}

#[test]
fn name_editor_reserves_existing_and_proposed_paths_and_preserves_extensions() {
    let mut pair = sample();
    pair.change("ø", "o");
    let taken = HashSet::from(["O/DEMO.CRT".into()]);
    let mut used = HashSet::new();
    let mut n = Name {
        issue: engine::Issue {
            source: "ø/Démo.crt".into(),
            suggested: "Demo 2.crt".into(),
            folder: false,
            reason: String::new(),
        },
        value: "Demo.crt".into(),
        existing: false,
    };
    assert!(
        n.check(&pair, &taken, &mut used)
            .unwrap_err()
            .contains("already in use")
    );
    n.value = "Demo.prg".into();
    assert!(
        n.check(&pair, &taken, &mut used)
            .unwrap_err()
            .contains(".crt")
    );
    n.value = "Demo 2.CRT".into();
    n.check(&pair, &taken, &mut used).unwrap();
    n.value = "DEMO 2.crt".into();
    assert!(n.check(&pair, &taken, &mut used).is_err());
}

#[test]
fn only_new_selected_by_default() {
    use Status::*;
    let rows = [New, Different, Tentative, TargetOnly, Identical].map(|status| engine::Row {
        source: "s".into(),
        target: "t".into(),
        bytes: 1,
        status,
    });
    assert_eq!(new_only(&rows), vec![true, false, false, false, false]);
}
