use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use monkey_commander_infra::{
    d64::{ImportFile, ImportType, create_blank, import_files},
    ultimate::{DeviceInfo, UltimateClient},
};

fn target(host: &str) -> UltimateTarget {
    let client = Arc::new(UltimateClient::new(host, 80, "").unwrap());
    let info: DeviceInfo = serde_json::from_value(serde_json::json!({
        "product":"C64 Ultimate","unique_id":host
    }))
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

pub(super) fn grouped_review() -> (Library, Box<Review>) {
    let other = target("other.test");
    let owner = target("owner.test");
    let mut lib = Library::default();
    lib.db.games.push(Game {
        title: "Night Shift".into(),
        files: ["A", "B", "C"]
            .map(|s| owner.site.path(&format!("/SD/Game/Side {s}.d64")))
            .to_vec(),
        ..Default::default()
    });
    lib.rebuild();
    lib.disk = 1;
    lib.review_grouped_disks(&[other, owner]);
    let Some(actions::GameDialog::Disk(mut review)) = lib.game_dialog.take() else {
        panic!("expected disk review")
    };
    review.check = Some(Check {
        drive: Ok(DriveStatus {
            drive: Drive::A,
            bus_id: Some(8),
            enabled: true,
            model: None,
            image_path: String::new(),
            image_file: String::new(),
        }),
        issues: vec![None; 3],
        preview: None,
    });
    (lib, review)
}

#[test]
fn starting_a_set_pins_one_version_without_changing_the_default_or_the_catalogue() {
    let (lib, mut review) = grouped_review();
    assert_eq!(lib.target, 0);
    assert_eq!(review.target.name, "owner.test");
    assert!(review.editor && review.set && !review.run);
    assert!(review.ready(Action::Mount).is_ok());
    assert!(review.ready(Action::Join).is_err());
    assert!(review.ready(Action::Run).is_err());
    review.order.swap(0, 1);
    assert_eq!(review.ordered()[0], lib.db.games[0].files[1]);
    review.paths[1] = review.target.site.path("/SD/New.d64");
    review.order.sort_unstable();
    assert_eq!(
        review.ordered()[review.selected],
        review.target.site.path("/SD/New.d64")
    );
    assert_eq!(
        lib.db.games[0].files[1],
        review.target.site.path("/SD/Game/Side B.d64")
    );
    assert!(lib.job.is_none());
}

#[test]
fn missing_sides_unknown_mounts_and_disabled_drives_block_even_a_mount() {
    let (_, mut review) = grouped_review();
    review.check.as_mut().unwrap().issues[2] = Some("Missing disk".into());
    assert!(review.ready(Action::Mount).is_err());
    review.check.as_mut().unwrap().issues[2] = None;
    let drive = review.check.as_mut().unwrap().drive.as_mut().unwrap();
    drive.image_path = "/SD/Game".into();
    drive.image_file = "Side B.d64".into();
    assert_eq!(review.current(), None);
    assert!(review.ready(Action::Join).is_err());
    assert!(review.ready(Action::Mount).is_err());
    let drive = review.check.as_mut().unwrap().drive.as_mut().unwrap();
    drive.enabled = false;
    assert!(
        review
            .ready(Action::Mount)
            .unwrap_err()
            .contains("disabled")
    );
    review.refresh();
    assert!(review.ready(Action::Mount).is_err());
}

#[test]
fn preview_preserves_directory_slots_and_rejects_overflow_and_non_programs() {
    let target = target("preview.test");
    let name = format!("MC-{}-review.d64", std::process::id());
    let disk = create_blank(&std::env::temp_dir(), &name, "MC REVIEW", "03").unwrap();
    let game = Game::default();
    assert!(preview(&game, &target, &disk).unwrap().programs.is_empty());
    let import = |name, file_type, data| ImportFile {
        name,
        file_type,
        data,
    };
    let entries = [
        import("INTRO", ImportType::Prg, &[1, 8, 1, 2]),
        import("DATA", ImportType::Seq, &[1, 8, 1, 2]),
        import("GAME", ImportType::Prg, &[1, 8, 4, 5, 6]),
        import("OVERFLOW", ImportType::Prg, &[255, 255, 42, 43]),
    ];
    let bytes = import_files(&std::fs::read(&disk).unwrap(), &entries, false)
        .unwrap()
        .image;
    std::fs::write(&disk, &bytes).unwrap();
    let data = preview(&game, &target, &disk).unwrap();
    std::fs::remove_file(&disk).unwrap();
    let directory = DiskFormat::D64.directory(&bytes).unwrap();
    assert_eq!(
        data.programs
            .iter()
            .map(|p| (p.slot, p.name.as_str(), p.size))
            .collect::<Vec<_>>(),
        [
            (directory.entries[0].slot, "INTRO", 4),
            (directory.entries[2].slot, "GAME", 5)
        ]
    );
    assert_eq!(data.bytes.as_ref(), bytes);
    assert!(preview(&game, &target, Path::new("image.g64")).is_err());
    assert!(
        preview(
            &game,
            &target,
            &url::Site::parse_url("ftp://anonymous@other.test")
                .unwrap()
                .path("/SD/A.d64")
        )
        .is_err()
    );
}

fn frame(
    ctx: &egui::Context,
    lib: &mut Library,
    review: &mut Review,
    events: Vec<Event>,
) -> HashMap<String, Pos2> {
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(740., 540.));
    let input = egui::RawInput {
        screen_rect: Some(bounds),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let targets = [review.target.clone()];
        egui::Modal::new(Id::unique("disk-test"))
            .frame(egui::Frame::popup(ui.style()).inner_margin(18))
            .show(ui.ctx(), |ui| {
                ui.set_width(610.);
                assert!(!review.show(ui, lib, &targets, &mut None));
            });
    });
    output.textures_delta.clear();
    output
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
        .collect()
}

#[test]
fn workspace_keeps_the_version_and_disk_actions_visible_at_desktop_sizes() {
    for size in [vec2(1000., 740.), vec2(800., 565.), vec2(740., 540.)] {
        let (mut lib, review) = grouped_review();
        let targets = [review.target.clone(), target("another.test")];
        lib.game_dialog = Some(actions::GameDialog::Disk(review));
        lib.visible = true;
        lib.reselect = false;
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let bounds = Rect::from_min_size(Pos2::ZERO, size);
        let mut labels = Vec::new();
        for _ in 0..4 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    ..Default::default()
                },
                |ui| {
                    lib.show_game_dialog(ui.ctx(), &targets, &mut false, &mut None);
                },
            );
            output.textures_delta.clear();
            labels = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(t) = &shape.shape else {
                        return None;
                    };
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    let safe = if matches!(t.galley.job.text.as_str(), "Start set" | "Mount & run…")
                    {
                        bounds.shrink(14.)
                    } else {
                        bounds
                    };
                    (safe.contains_rect(rect) && shape.clip_rect.contains_rect(rect))
                        .then(|| t.galley.job.text.clone())
                })
                .collect();
        }
        for key in ["Mount & run…", "Start set", "Drive A · 8"] {
            assert!(
                labels.iter().any(|s| s == key),
                "{size:?} missing {key}: {labels:?}"
            );
        }
        if size.x >= 790. {
            for key in [
                "Game Library",
                "Version",
                "Play on…",
                "Copy to and play…",
                "Night Shift",
                "Commands",
                "Queue",
            ] {
                assert!(
                    labels.iter().any(|s| s.starts_with(key)),
                    "{size:?} missing {key}: {labels:?}"
                );
            }
        }
        assert!(lib.pending_disk.is_none() && lib.job.is_none());
    }
}

#[test]
fn library_page_switches_keep_side_order_and_drive_but_invalidate_device_checks() {
    let (lib, mut review) = grouped_review();
    review.order.swap(1, 2);
    review.drive = Drive::B;
    review.switch_page(false, &lib.db.games[0]);
    assert!(review.run && !review.editor && review.check.is_none());
    review.switch_page(true, &lib.db.games[0]);
    assert!(review.editor && !review.run && review.slot.is_none());
    assert_eq!(review.order, [0, 2, 1]);
    assert_eq!(review.selected, 1);
    assert_eq!(review.drive, Drive::B);
    assert!(lib.job.is_none() && lib.pending_disk.is_none());
}

#[test]
fn mount_and_run_opens_a_second_review_without_starting_or_resetting() {
    let (mut lib, mut review) = grouped_review();
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    for _ in 0..3 {
        frame(&ctx, &mut lib, &mut review, vec![]);
    }
    let labels = frame(&ctx, &mut lib, &mut review, vec![]);
    for key in [
        "Start set",
        "Mount & run…",
        "2 · Side B.d64",
        "Drive A · 8",
        "Drive B",
    ] {
        assert!(labels.contains_key(key), "{key} not in {labels:?}");
    }
    assert!(!labels.contains_key("Reset & run"));
    let pos = labels["Mount & run…"];
    let click = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    frame(
        &ctx,
        &mut lib,
        &mut review,
        vec![Event::PointerMoved(pos), click(true)],
    );
    frame(&ctx, &mut lib, &mut review, vec![click(false)]);
    assert!(review.run && !review.editor && review.set && review.check.is_none());
    assert!(lib.job.is_none());
    assert!(review.ready(Action::Run).is_err());
}

#[test]
fn clicking_a_folder_label_selects_the_side_without_mounting() {
    let (mut lib, mut review) = grouped_review();
    review.paths[2] = review.target.site.path("/USB1/Other/Side C.d64");
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    for _ in 0..3 {
        frame(&ctx, &mut lib, &mut review, vec![]);
    }
    let pos = frame(&ctx, &mut lib, &mut review, vec![])["/USB1/Other/"];
    for pressed in [true, false] {
        let button = Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut lib,
            &mut review,
            vec![Event::PointerMoved(pos), button],
        );
    }
    assert_eq!(review.selected, 2);
    assert!(lib.job.is_none());
}

#[test]
fn blank_directory_art_keeps_its_slot_and_has_a_readable_label() {
    let p = Program {
        slot: 3,
        name: "      ".into(),
        size: 2872,
    };
    assert_eq!(p.display_name(), "(unnamed)");
    assert_eq!(p.slot, 3);
    assert_eq!(p.name, "      ");
}

#[test]
fn no_runnable_program_falls_back_to_mount_only_without_submitting() {
    let (lib, mut review) = grouped_review();
    review.editor = false;
    review.run = true;
    let mut check = review.check.take().unwrap();
    check.preview = Some(Ok(Preview {
        bytes: Arc::from([0u8; 1]),
        source: MediaSource::Device("/SD/Game/Side B.d64".into()),
        programs: vec![],
    }));
    review.checking = Some(std::thread::spawn(move || check));
    let ctx = egui::Context::default();
    while review.checking.is_some() {
        review.poll(&lib.db.games[0], &ctx);
        std::thread::yield_now();
    }
    assert!(review.ready(Action::Mount).is_ok());
    assert!(!review.run && review.slot.is_none());
    assert!(review.ready(Action::Run).is_err());
    assert!(lib.job.is_none());
}

#[test]
fn selected_program_is_a_slot_even_when_two_names_are_identical() {
    let (mut lib, mut review) = grouped_review();
    review.run = true;
    review.editor = false;
    review.check.as_mut().unwrap().preview = Some(Ok(Preview {
        bytes: Arc::from([0u8; 1]),
        source: MediaSource::Device("/SD/Game/Side B.d64".into()),
        programs: [2, 8]
            .map(|slot| Program {
                slot,
                name: "LOADER".into(),
                size: 128,
            })
            .into(),
    }));
    assert!(review.ready(Action::Run).is_err());
    review.slot = Some(8);
    assert_eq!(review.selected_program().unwrap().slot, 8);
    assert!(review.ready(Action::Run).is_ok());
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    for _ in 0..3 {
        frame(&ctx, &mut lib, &mut review, vec![]);
    }
    let labels = frame(&ctx, &mut lib, &mut review, vec![]);
    assert!(
        labels.contains_key("Reset & run") && !labels.contains_key("Start set"),
        "{labels:?}"
    );
    assert!(labels.contains_key("PRG 2 · 128 bytes"));
    review.refresh();
    assert!(review.slot.is_none() && review.ready(Action::Run).is_err());
    assert!(lib.job.is_none());
}
