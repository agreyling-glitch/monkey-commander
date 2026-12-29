use super::*;
use monkey_commander_infra::ultimate::{DeviceInfo, UltimateClient};

fn target(host: &str, id: &str) -> UltimateTarget {
    let client = Arc::new(UltimateClient::new(host, 80, "").unwrap());
    let info: DeviceInfo =
        serde_json::from_value(serde_json::json!({"product":"C64 Ultimate","unique_id":id}))
            .unwrap();
    client
        .prepare_protection(Some(host), None, 80, false, Some(&info), None)
        .unwrap();
    UltimateTarget {
        name: host.into(),
        site: url::Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap(),
        client,
        http_port: 80,
        live: Default::default(),
        wake: None,
        accent: None,
    }
}

fn file(id: u64, path: &str) -> File {
    File {
        id,
        path: path.into(),
        size: 128,
    }
}

#[test]
fn online_side_folders_are_ordered_and_renamed_without_mixing_editions() {
    let b = file(2, "Side B/disk.d64");
    let files = vec![
        b.clone(),
        file(3, "Side C/disk.d64"),
        file(1, "Side A/disk.d64"),
        file(4, "Alternative/Side A/disk.d64"),
        file(5, "Side A/disk.d81"),
        file(6, "trainer.prg"),
        file(7, "Extras/Manual.txt"),
        file(8, "References/manual.txt"),
    ];
    let review = Contents::online(&b, files, "Night Shift").unwrap();
    assert_eq!(
        review
            .items
            .iter()
            .map(|i| i.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Night Shift A.d64",
            "Night Shift B.d64",
            "Night Shift C.d64",
            "Manual.txt",
            "manual (2).txt"
        ]
    );
    assert_eq!(review.items.iter().filter(|i| i.playable).count(), 3);
    assert_eq!(
        review.items[0].path,
        PathBuf::from("Assembly64").join("1").join("disk.d64")
    );
}

#[test]
fn numbered_disks_sort_numerically_and_an_unlabelled_selection_stays_single() {
    let disk = file(1, "Game (Disk 10 of 10).d64");
    let files = vec![
        disk.clone(),
        file(2, "Game (Disk 2 of 10).D64"),
        file(3, "Game (Disk 1 of 2).d64"),
    ];
    let review = Contents::online(&disk, files, "Game").unwrap();
    assert_eq!(review.items.len(), 2);
    assert_eq!(review.items[0].online.as_ref().unwrap().id, 2);
    for selected in ["Game.d64", "Game Side A.prg"] {
        let selected = file(1, selected);
        let review = Contents::online(
            &selected,
            vec![
                selected.clone(),
                file(2, "Game Side B.prg"),
                file(3, "Other.d64"),
            ],
            "Game",
        )
        .unwrap();
        assert_eq!(review.items.len(), 1);
        assert_eq!(review.items[0].name, selected.path);
    }
}

#[test]
fn missing_changed_ambiguous_and_empty_release_entries_block_submission() {
    let disk = file(1, "Game Side A.d64");
    for files in [
        vec![],
        vec![file(1, "Other.d64")],
        vec![disk.clone(), file(1, "Game Side B.d64")],
        vec![disk.clone(), file(2, "Game Side A.D64")],
        vec![
            disk.clone(),
            File {
                size: 0,
                ..file(2, "Game Side B.d64")
            },
        ],
    ] {
        assert!(Contents::online(&disk, files, "Game").is_err());
    }
}

#[test]
fn folder_never_merges_and_rejects_paths_or_reserved_names() {
    let entries = vec![
        (
            "game".into(),
            net::Stat {
                is_dir: true,
                ..Default::default()
            },
        ),
        ("GAME (2)".into(), net::Stat::default()),
        (
            "link".into(),
            net::Stat {
                is_dir: true,
                is_link: true,
                ..Default::default()
            },
        ),
    ];
    let here = Folder::listing("/SD".into(), entries);
    assert_eq!(here.folders, ["game"]);
    for n in [
        "GAME",
        "Game (2)",
        "link",
        ".",
        "..",
        "Games/Other",
        "A\\B",
        "file.",
        "USB*",
        "aux",
    ] {
        assert!(here.check(n).is_err());
    }
    assert_eq!(here.fresh_name("Game"), "Game (3)");
    assert!(here.check("Game (3)").is_ok());
    assert!(Folder::listing("/".into(), vec![]).check("Game").is_err());
}

#[test]
fn a_different_login_or_route_to_the_same_ultimate_is_never_a_destination() {
    let a = target("owner.test", "copy-owner");
    let b = target("alternate.test", "copy-owner");
    let c = target("receiver.test", "copy-other");
    assert!(same_machine(&a, &b));
    assert!(!same_session(&a, &b));
    assert!(!same_session(&a, &target("owner.test", "copy-owner")));
    let mut lib = Library::default();
    lib.db.games.push(Game {
        title: "Game".into(),
        files: vec![a.site.path("/SD/Side A.d64"), a.site.path("/SD/Side B.d64")],
        ..Default::default()
    });
    lib.rebuild();
    let targets = [a, b, c];
    lib.open_copy_play(&targets, Some(&targets[1]));
    let Some(actions::GameDialog::CopyPlay(review)) = lib.game_dialog.take() else {
        panic!("Expected copy review")
    };
    assert_eq!(review.target.as_ref().unwrap().name, "receiver.test");
    assert!(review.sessions(&targets).is_ok());
    assert!(review.sessions(&targets[1..]).is_err());
    assert!(review.plan(&targets).is_err());
    assert!(review.same_version(&lib));
    lib.db.games[0].files[1] = targets[2].site.path("/SD/Other.d64");
    assert!(!review.same_version(&lib));
    assert!(source_for(&lib.db.games[0], &targets).is_err());
}

#[test]
fn only_disk_editions_and_a_single_prg_are_eligible() {
    for name in [
        "x.d64", "x.d71", "x.d81", "x.g64", "x.g71", "x.g81", "x.prg",
    ] {
        assert!(eligible(&Game {
            files: vec![name.into()],
            ..Default::default()
        }));
    }
    for files in [
        vec![],
        vec!["x.crt".into()],
        vec!["x.prg".into(), "y.d64".into()],
    ] {
        assert!(!eligible(&Game {
            files,
            ..Default::default()
        }));
    }
}

#[test]
fn conflict_click_only_suggests_a_name_and_copy_click_only_queues_the_reviewed_files() {
    let targets = [target("destination.test", "copy-destination")];
    let mut lib = Library::default();
    let selected = file(1, "Side A/disk.d64");
    let files = vec![
        selected.clone(),
        file(2, "Side B/disk.d64"),
        file(3, "Extras/Manual.txt"),
    ];
    let release = Release {
        id: "sample".into(),
        ..Default::default()
    };
    lib.db.games.push(Game {
        title: "Night Shift".into(),
        files: vec!["disk.d64".into()],
        release: Some((release, selected.clone())),
        ..Default::default()
    });
    lib.rebuild();
    lib.open_copy_play(&targets, None);
    let Some(actions::GameDialog::CopyPlay(mut review)) = lib.game_dialog.take() else {
        panic!("Expected copy review")
    };
    let data = Contents::online(&selected, files, &review.title).unwrap();
    review.content = Some(Arc::new(OnceLock::from(Ok(data))));
    review.directory = Some(Arc::new(OnceLock::from(Ok(Folder::listing(
        "/SD".into(),
        vec![("Night Shift".into(), net::Stat::default())],
    )))));
    assert!(review.plan(&targets).is_err());
    let Some(Command::CopyPlay(plan)) = click_review(
        &mut lib,
        &mut review,
        &targets,
        540.,
        &["Use new folder", "Copy & verify"],
    ) else {
        panic!("Expected only a copy request")
    };
    assert_eq!(plan.folder, "/SD/Night Shift (2)");
    assert_eq!(plan.files.len(), 2);
    assert!(plan.files.iter().all(|f| f.playable));
    assert!(lib.job.is_none());
    review.extras.insert(3);
    let plan = review.plan(&targets).unwrap();
    assert_eq!(plan.files.len(), 3);
    assert!(!plan.files[2].playable);
}

#[test]
fn reviewed_names_keep_original_release_ids_and_only_apply_to_selected_files() {
    let targets = [target("copy-names.test", "copy-names")];
    let mut lib = Library::default();
    let selected = file(1, "Games/Lønningdal.D64");
    let files = vec![
        selected.clone(),
        file(2, "Extras/Månual.txt"),
        file(3, "manual.txt"),
    ];
    lib.db.games.push(Game {
        title: "Århus".into(),
        files: vec!["disk.D64".into()],
        release: Some((
            Release {
                id: "sample".into(),
                ..Default::default()
            },
            selected.clone(),
        )),
        ..Default::default()
    });
    lib.rebuild();
    lib.open_copy_play(&targets, None);
    let Some(actions::GameDialog::CopyPlay(mut review)) = lib.game_dialog.take() else {
        panic!("Expected copy review")
    };
    review.name = "Århus".into();
    let data = Contents::online(&selected, files, &review.title).unwrap();
    let original = data.items[0].path.clone();
    let extra = data.items[1].path.clone();
    review.content = Some(Arc::new(OnceLock::from(Ok(data))));
    review.directory = Some(Arc::new(OnceLock::from(Ok(Folder::listing(
        "/SD".into(),
        vec![],
    )))));
    assert!(review.plan(&targets).is_err());
    let Some(Command::CopyPlay(plan)) = click_review(
        &mut lib,
        &mut review,
        &targets,
        940.,
        &[
            "Use suggestion",
            "Copy & verify",
            "Use these filenames on the Ultimate",
            "Copy & verify",
        ],
    ) else {
        panic!("Copy needs explicit approval")
    };
    assert_eq!(plan.folder, "/SD/Arhus");
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].name, "Lonningdal.D64");
    assert_eq!(plan.files[0].path, original);
    assert_eq!(plan.files[0].online.as_ref().unwrap().path, selected.path);
    assert_eq!(plan.files[0].online.as_ref().unwrap().id, selected.id);
    assert!(!review.replacements.contains_key(&extra));
    review.extras.extend([2, 3]);
    for invalid in ["Manual.txt", "Other.prg", "../Manual.txt", "Ü.txt"] {
        review.replacements.insert(extra.clone(), invalid.into());
        assert!(review.plan(&targets).is_err(), "{invalid}");
    }
    review.replacements.insert(extra, "Guide.txt".into());
    let plan = review.plan(&targets).unwrap();
    assert_eq!(plan.files[1].name, "Guide.txt");
    assert_eq!(plan.files[1].online.as_ref().unwrap().id, 2);
    assert!(!plan.files[1].playable);
}

fn click_review(
    lib: &mut Library,
    review: &mut Review,
    targets: &[UltimateTarget],
    height: f32,
    buttons: &[&str],
) -> Option<Command> {
    use egui::{Event, Modifiers, PointerButton, Pos2};
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(740., height));
    let mut frame = |events: Vec<Event>| {
        let mut command = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |ui| {
                egui::Modal::new(Id::unique("copy-test"))
                    .frame(egui::Frame::popup(ui.style()).inner_margin(18))
                    .show(ui.ctx(), |ui| {
                        ui.set_width(610.);
                        review.show(ui, lib, targets, &mut command);
                    });
            },
        );
        output.textures_delta.clear();
        let labels: HashMap<String, Pos2> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {
                    return None;
                };
                let center = t.pos + t.galley.size() * 0.5;
                (shape.clip_rect.contains(center) && bounds.contains(center))
                    .then_some((t.galley.job.text.clone(), center))
            })
            .collect();
        (labels, command)
    };
    let mut press = |label: &str| {
        for _ in 0..3 {
            assert!(frame(vec![]).1.is_none());
        }
        let labels = frame(vec![]).0;
        assert!(
            labels.contains_key(label) && labels.contains_key("Verification required"),
            "{labels:?}"
        );
        assert!(!labels.contains_key("Reset & run") && !labels.contains_key("Review launch"));
        let pos = labels[label];
        let click = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        assert!(
            frame(vec![Event::PointerMoved(pos), click(true)])
                .1
                .is_none()
        );
        frame(vec![click(false)]).1
    };
    let (last, earlier) = buttons.split_last().unwrap();
    for label in earlier {
        assert!(press(label).is_none(), "{label}");
    }
    press(last)
}
