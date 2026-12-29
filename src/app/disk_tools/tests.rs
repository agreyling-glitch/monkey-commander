use super::*;
use monkey_commander_infra::{
    d64::{self, ImportFile, ImportType},
    zip::ZipWriter,
};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const LOADER: &[u8] = &[1, 8, 7, 8, 10, 0, 0x80, 0, 0, 0];

fn fixture(root: &Path, n: u8) -> Test<Vec<u8>> {
    let path = d64::create_blank(root, "Blank.d64", "NIGHT RIDE", "NR")?;
    let bytes = fs::read(&path)?;
    fs::remove_file(path)?;
    let data = d64::import_files(
        &bytes,
        &[
            ImportFile {
                name: "NIGHT LOADER",
                file_type: ImportType::Prg,
                data: LOADER,
            },
            ImportFile {
                name: "SCORES",
                file_type: ImportType::Seq,
                data: &[n],
            },
        ],
        false,
    )?;
    Ok(data.image)
}
fn folder() -> Test<PathBuf> {
    let p = std::env::temp_dir().join(format!("mc-disk-{:016x}", getrandom::u64()?));
    fs::create_dir(&p)?;
    Ok(p)
}
fn scan(q: &Query) -> Result<Results, String> {
    q.run(
        &AtomicBool::new(false),
        &Progress::default(),
        &Devices::default(),
    )
}

#[test]
fn bounded_zip_search_exact_slot_stale_hit_and_skips() -> Test {
    let root = folder()?;
    let data = fixture(&root, 1)?;
    let path = root.join("Disk.d64");
    let archive = root.join("Party.zip");
    fs::write(&path, &data)?;
    let mut zip = ZipWriter::create(&archive)?;
    for name in [
        "Set/Party.d64",
        "Set/Bad.d64",
        "Set/Nested.zip",
        "../unsafe.d64",
        "dup.d64",
        "dup.d64",
    ] {
        let mut bytes = if name.ends_with("Bad.d64") {
            &data[..55]
        } else {
            &data[..]
        };
        zip.add_file(name, &mut bytes, None, |_| Ok(()))?;
    }
    zip.finish()?;
    let mut q = Query {
        roots: vec![root.clone()],
        mask: "*loa?er".into(),
        kind: 1,
        ..Default::default()
    };
    let local = scan(&q)?;
    assert_eq!(local.hits.len(), 1);
    q.zip = true;
    let r = scan(&q)?;
    assert_eq!((r.images, r.hits.len(), r.skipped), (2, 2, 5));
    let hit = r.hits.iter().find(|h| h.source.path == archive).unwrap();
    let bytes = hit.source.read(&AtomicBool::new(false))?;
    assert_eq!(
        hit.source.format.extract_file(&bytes, hit.entry.slot)?,
        LOADER
    );
    q.field = 2;
    q.mask = "ride".into();
    q.kind = 0;
    assert_eq!(scan(&q)?.hits.len(), 4);
    q.field = 3;
    q.mask = "nr".into();
    q.kind = 2;
    assert_eq!(scan(&q)?.hits.len(), 2);
    assert!(
        q.run(
            &AtomicBool::new(true),
            &Progress::default(),
            &Devices::default()
        )?
        .hits
        .is_empty()
    );
    fs::write(&path, fixture(&root, 2)?)?;
    assert!(
        local.hits[0]
            .source
            .read(&AtomicBool::new(false))
            .unwrap_err()
            .contains("Rescan")
    );
    let mut dialog = Dialog {
        results: Some(local),
        ..Default::default()
    };
    let i = dialog.add(&path, true).unwrap();
    dialog.images[i].snapshot = Some(Ok(Snapshot::new(DiskFormat::D64, data.into())));
    dialog.open_hit(Preview);
    assert_eq!(dialog.images.len(), 1, "search and pane reference one disk");
    assert!(dialog.images[i].marked && dialog.images[i].snapshot.is_none());
    assert!(
        dialog.images[i]
            .source
            .read(&AtomicBool::new(false))
            .unwrap_err()
            .contains("Rescan")
    );
    fs::remove_file(path)?;
    fs::remove_file(archive)?;
    fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn duplicate_names_open_the_selected_slot_and_compare_as_unknown() -> Test {
    let root = folder()?;
    let mut bytes = fixture(&root, 52)?;
    let start = 358 * 256 + 5;
    bytes.copy_within(start..start + 16, start + 32);
    let path = root.join("Duplicate.d64");
    fs::write(&path, &bytes)?;
    let query = Query {
        roots: vec![root.clone()],
        mask: "NIGHT".into(),
        field: 1,
        ..Default::default()
    };
    let results = scan(&query)?;
    assert_eq!(results.hits.len(), 2);
    let mut dlg = Dialog {
        results: Some(results),
        hit: 1,
        ..Default::default()
    };
    dlg.tab(Preview);
    assert_eq!(dlg.page, Preview);
    let src = &dlg.images[dlg.current].source;
    assert_eq!(
        src.format
            .extract_file(&src.read(&AtomicBool::new(false))?, dlg.slot.unwrap())?,
        [52]
    );
    assert!(
        inspect::compare(&bytes, &bytes)?
            .iter()
            .any(|row| row.kind == Kind::Unknown)
    );
    dlg.goto(Search);
    dlg.tab(Listing);
    dlg.export.csv = false;
    assert_eq!(
        dlg.render_listing(10)?.text.matches("NIGHT LOADER").count(),
        2
    );
    assert_eq!(fs::read(&path)?, bytes);
    fs::remove_file(path)?;
    fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn directory_only_geometries_and_read_only_views() -> Test {
    let root = folder()?;
    let a = fixture(&root, 1)?;
    let b = fixture(&root, 2)?;
    let mut d71 = a.clone();
    d71.resize(1366 * 256, 0);
    let mut d81 = vec![0; 3200 * 256];
    d81[1560 * 256 + 4..1560 * 256 + 20].copy_from_slice(&a[357 * 256 + 144..357 * 256 + 160]);
    d81[1563 * 256..1564 * 256].copy_from_slice(&a[358 * 256..359 * 256]);
    for (name, data) in [("Disk.d71", d71), ("Disk.d81", d81)] {
        let path = root.join(name);
        fs::write(&path, &data)?;
        let r = Report::read(DiskFormat::for_path(&path).unwrap(), &data);
        assert!(r.directory_ok() && r.sectors.is_empty());
    }
    let q = Query {
        roots: vec![root.clone()],
        mask: "SCORE".into(),
        ..Default::default()
    };
    let results = scan(&q)?;
    assert_eq!(results.hits.len(), 2);
    let pattern = results.highlight.as_ref().unwrap();
    assert_eq!(pattern.find("HiScores").unwrap().range(), 2..7);
    let partial = scan(&Query {
        mask: "s*re?".into(),
        ..q.clone()
    })?;
    assert_eq!(partial.hits.len(), 2);
    let spans: Vec<_> = partial
        .highlight
        .unwrap()
        .find_iter("SCORES")
        .map(|m| m.range())
        .collect();
    assert_eq!(spans, [0..1, 3..5, 5..6]);
    let mut dlg = Dialog {
        query: q,
        results: Some(results),
        sides: [0, 1],
        only_changes: true,
        ..Default::default()
    };
    for (name, data) in [("A.d64", a), ("B.d64", b)] {
        let i = dlg.add(&root.join(name), true).unwrap();
        dlg.images[i].snapshot = Some(Ok(Snapshot::new(DiskFormat::D64, data.into())));
    }
    assert!(!dlg.map);
    render(&mut dlg);
    resize_workbench(&mut dlg);
    let text = dlg.render_listing(50)?;
    assert_eq!(text.count, 4);
    let target = root.join("Disk catalogue.csv");
    dlg.export.folder = root.clone();
    assert_eq!(dlg.export.save(text.text.as_bytes())?, target);
    assert!(dlg.export.save(b"Overwrite").is_err());
    assert_eq!(fs::read_to_string(&target)?, text.text);
    for p in [target, root.join("Disk.d71"), root.join("Disk.d81")] {
        fs::remove_file(p)?;
    }
    fs::remove_dir(root)?;
    Ok(())
}

fn resize_workbench(dlg: &mut Dialog) {
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let bounds = Rect::from_min_size(pos2(0., 0.), vec2(1440., 960.));
    let frame = |dlg: &mut Dialog, events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |_| assert!(dlg.draw(&ctx)),
        );
        out.textures_delta.clear();
        out.shapes
    };
    let window = || ctx.memory(|m| m.area_rect(Id::unique("disk-tools")).unwrap());
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    dlg.goto(Search);
    for _ in 0..4 {
        frame(dlg, vec![]);
    }
    let initial = window();
    for offset in [vec2(-329., -247.), vec2(415., 309.)] {
        // Drag on the actual dots, including the one furthest from the right edge.
        let grab = window().right_bottom() - vec2(14., 8.);
        let end = grab + offset;
        frame(dlg, vec![egui::Event::PointerMoved(grab)]);
        frame(dlg, vec![button(grab, true)]);
        frame(dlg, vec![egui::Event::PointerMoved(end)]);
        frame(dlg, vec![]);
        frame(dlg, vec![button(end, false)]);
        frame(dlg, vec![]);
        let resized = window();
        if offset.x < 0. {
            assert!(
                resized.width() < 700. && resized.height() < 480.,
                "{initial:?} → {resized:?}"
            );
        } else {
            assert!(resized.width() > initial.width() && resized.height() > initial.height());
        }
        for page in [Search, Directory, Check, Compare, Preview, Listing] {
            dlg.goto(page);
            frame(dlg, vec![]);
            let shapes = frame(dlg, vec![]);
            assert!(
                (window().size() - resized.size()).length() < 2.,
                "{page:?} {resized:?} → {:?}",
                window()
            );
            let mut labels = vec!["Close"];
            if matches!(page, Search | Directory) {
                labels.extend(["Show in folder", "Open in new tab", "Copy path"]);
            }
            if page == Directory {
                labels.push("Back to search");
            }
            for label in labels {
                assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                    if t.galley.job.text == label && s.clip_rect.contains_rect(t.visual_bounding_rect())
                    && resized.contains_rect(t.visual_bounding_rect()))), "{page:?} clipped {label} at {resized:?}");
            }
        }
    }
}

fn render(dlg: &mut Dialog) {
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    for page in [Search, Check, Check, Compare, Directory, Preview, Listing] {
        let expanded = dlg.page == Check && page == Check;
        dlg.goto(page);
        dlg.map = expanded;
        for width in [1400., 760.] {
            for step in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 880.))),
                    predicted_dt: 0.2,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |_| {
                    dlg.draw(&ctx);
                });
                output.textures_delta.clear();
                if width > 1000. && step == 2 {
                    let title = TABS
                        .iter()
                        .find(|t| t.0 == page)
                        .map_or("Disk directory", |t| t.2);
                    for expected in [
                        title,
                        if page == Listing {
                            "PC export"
                        } else {
                            "Read only"
                        },
                        "Close",
                    ] {
                        assert!(output.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t)
                            if t.galley.job.text == expected && s.clip_rect.contains(t.pos+t.galley.size()*0.5))),
                            "{title} missing visible {expected}");
                    }
                }
            }
        }
    }
}

#[test]
fn search_requires_a_connected_ultimate_and_hides_login() {
    let path = PathBuf::from("ftp://testlogin@disconnected.test/SD/Games");
    let devices = Devices::default();
    assert_eq!(devices.label(&path), "disconnected.test · /SD/Games");
    let query = Query {
        roots: vec![path],
        ..Default::default()
    };
    let error = scan(&query).err().unwrap();
    assert!(error.contains("Connect") && !error.contains("testlogin"));
    let dlg = Dialog {
        query,
        ..Default::default()
    };
    assert_eq!(dlg.unavailable(), Some(error));
    assert!(Dialog::default().unavailable().is_some());
}

#[test]
fn long_results_leave_room_for_preview_and_open() -> Test {
    let root = folder()?;
    let data = fixture(&root, 1)?;
    for n in 0..5 {
        fs::write(root.join(format!("{n}.d64")), &data)?;
    }
    let query = Query {
        roots: vec![root.clone()],
        ..Default::default()
    };
    let results = scan(&query)?;
    for n in 0..5 {
        fs::remove_file(root.join(format!("{n}.d64")))?;
    }
    fs::remove_dir(root)?;
    assert_eq!(results.hits.len(), 10);
    check_result_bar(&mut Dialog {
        query,
        results: Some(results),
        ..Default::default()
    });
    Ok(())
}

fn check_result_bar(dialog: &mut Dialog) {
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    dialog.goto(Search);
    for step in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1402., 892.))),
            predicted_dt: 0.2,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| {
            dialog.draw(&ctx);
        });
        output.textures_delta.clear();
        if step == 3 {
            for label in [
                "F3 · Preview",
                "Enter · Open disk",
                "Show in folder",
                "Open in new tab",
                "Copy path",
            ] {
                assert!(
                    output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                        if t.galley.job.text == label && s.clip_rect.contains_rect(
                            Rect::from_center_size(t.pos + t.galley.size() * 0.5, vec2(1., 34.))
                        ))),
                    "{label} button clipped"
                );
            }
        }
    }
}

fn check_navigation(dlg: &mut Dialog, paths: &[PathBuf]) -> Test {
    use location::Action::{Copy, NewTab, Show};
    let ctx = egui::Context::default();
    let mut settings = Settings::default();
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    let active = app.active;
    let results = dlg.results.as_ref().unwrap().hits.len();
    for path in paths {
        let index = dlg
            .results
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .rposition(|h| h.source.path == *path)
            .unwrap();
        dlg.hit = index;
        let expected = dlg.location_source().unwrap().copy_path()?;
        assert!(expected.starts_with(path.to_str().unwrap()));
        let slot = dlg.results.as_ref().unwrap().hits[index].entry.slot;
        for (page, action) in [
            (Search, NewTab),
            (Directory, NewTab),
            (Search, Show),
            (Directory, Show),
        ] {
            if page == Directory {
                dlg.open_hit(Directory);
                assert_eq!(dlg.slot, Some(slot));
            }
            // Inspect the egui clipboard command without replacing the desktop clipboard.
            let mut out = ctx.run_ui(Default::default(), |_| {
                assert!(dlg.apply_location(&mut app, &ctx, Copy));
            });
            out.textures_delta.clear();
            assert!(
                out.platform_output
                    .commands
                    .iter()
                    .any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == &expected))
            );
            assert_eq!(dlg.page, page);
            let prior = app.sides[active].cur;
            let count = app.sides[active].tabs.len();
            let old = app.ap_ref().path.clone();
            let new_tab = action == NewTab;
            let hits = dlg.results.as_ref().unwrap().hits.as_ptr();
            let query = dlg.query.clone();
            let scroll = (dlg.scroll_hit, dlg.scroll_slot);
            app.resume_find = true;
            assert_eq!(dlg.apply_location(&mut app, &ctx, action), new_tab);
            assert!(!app.resume_find && app.idle());
            assert_eq!(app.active, active);
            assert_eq!(app.sides[active].tabs.len(), count + usize::from(new_tab));
            if new_tab {
                assert_eq!(app.sides[active].tabs[prior].path, old);
                assert_eq!(app.sides[active].cur, prior + 1);
                assert_eq!(dlg.page, page);
                assert!(dlg.query == query && dlg.scan.is_none());
                assert_eq!(dlg.hit, index);
                assert_eq!(dlg.results.as_ref().unwrap().hits.as_ptr(), hits);
                assert_eq!((dlg.scroll_hit, dlg.scroll_slot), scroll);
                assert!(app.disk_search.is_none());
                if page == Directory {
                    assert_eq!(dlg.slot, Some(slot));
                    dlg.goto(Search);
                    assert_eq!(dlg.location_source().unwrap().path, *path);
                }
            }
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while app.ap_ref().is_loading() {
                assert!(
                    std::time::Instant::now() < until,
                    "Folder listing timed out"
                );
                app.ap().poll(true);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(app.ap_ref().path, parent_of(path).unwrap());
            assert_eq!(
                app.ap_ref().current().map(|e| &e.path),
                Some(path),
                "folder error {:?}",
                app.ap_ref().error
            );
            if new_tab {
                // Only an explicit dismissal should return to the pane.
                assert!(!dlg.show(&mut app, &ctx, true));
            }
            app.restore_disk_search();
            let Modal::DiskTools(restored) = std::mem::replace(&mut app.modal, Modal::None) else {
                panic!("Lost search")
            };
            *dlg = *restored;
            assert_eq!(dlg.page, Search);
            assert_eq!(dlg.hit, index);
            assert_eq!(dlg.results.as_ref().unwrap().hits.len(), results);
            assert_eq!(dlg.location_source().unwrap().path, *path);
        }
    }
    Ok(())
}

#[test]
fn disk_locations_reveal_files_and_archives_and_restore_the_match() -> Test {
    let root = folder()?;
    let data = fixture(&root, 1)?;
    let path = root.join("Side A.d64");
    let archive = root.join("Disks.zip");
    fs::write(&path, &data)?;
    let mut zip = ZipWriter::create(&archive)?;
    zip.add_file("Set/Side B.d64", &mut data.as_slice(), None, |_| Ok(()))?;
    zip.finish()?;
    let query = Query {
        roots: vec![root.clone()],
        zip: true,
        ..Default::default()
    };
    let results = scan(&query)?;
    let member = &results
        .hits
        .iter()
        .find(|h| h.source.path == archive)
        .unwrap()
        .source;
    assert_eq!(
        member.copy_path()?,
        format!("{} › Set/Side B.d64", archive.display())
    );
    let mut dlg = Dialog {
        query,
        results: Some(results),
        ..Default::default()
    };
    check_navigation(&mut dlg, &[path.clone(), archive.clone()])?;
    fs::remove_file(&path)?;
    fs::remove_file(&archive)?;
    fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn disk_editor_search_round_trip_and_verified_save() -> Test {
    let root = folder()?;
    let file = root.join("Original.d64");
    let before = fixture(&root, 7)?;
    fs::write(&file, &before)?;
    let q = Query {
        roots: vec![root.clone()],
        ..Default::default()
    };
    let results = scan(&q)?;
    let hit = results
        .hits
        .iter()
        .position(|h| h.entry.name == "SCORES")
        .unwrap();
    let ctx = egui::Context::default();
    let mut settings = Settings::default();
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    app.modal = Modal::DiskTools(Box::new(Dialog {
        query: q,
        results: Some(results),
        hit,
        ..Default::default()
    }));
    let frame = |app: &mut MonkeyCommanderApp, events| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1402., 892.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| app.modal_ui(&ctx));
        output.textures_delta.clear();
        output.shapes
    };
    let click = |app: &mut MonkeyCommanderApp, label: &str| {
        let mut last = vec![];
        for n in 0..64 {
            last.clear();
            let mut center = None;
            for shape in frame(app, vec![]) {
                if let egui::Shape::Text(t) = shape.shape {
                    if t.galley.job.text == label {
                        center = Some(t.visual_bounding_rect().center());
                    }
                    last.push(t.galley.job.text.clone());
                }
            }
            if n > 2
                && let Some(pos) = center
            {
                frame(app, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(
                        app,
                        vec![egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{label} missing in {last:?}");
    };
    for label in [
        "Edit a copy…",
        "Move to first",
        "Undo",
        "Redo",
        "Back to search",
        "Open in new tab",
        "Close",
    ] {
        click(&mut app, label)
    }
    assert!(app.disk_draft.is_some() && app.disk_search.is_some());
    app.restore_disk_search();
    for label in [
        "Resume draft",
        "Review changes",
        "Verification · Required",
        "Save as & verify",
        "Back to editor",
        "Close",
    ] {
        click(&mut app, label)
    }
    assert!(app.idle());
    assert_eq!(before, fs::read(&file)?);
    let out = root.join("Original - copy.d64");
    assert_eq!(
        d64::parse_directory(&fs::read(&out)?)?.entries[0].name,
        "SCORES"
    );
    // Exercise the same navigation, scroll areas and worker polling used by
    // the desktop, including recovery from an image with a scratched entry.
    let mut draft = d64::editor::Draft::open(&file, before.clone().into())?;
    draft.apply(d64::editor::Edit::Scratch(draft.current().rows[0].slot))?;
    let scratched = draft.save(&root, "Workshop.d64", &AtomicBool::new(false), |_| {})?;
    app.open_disk_tools(Recover, Some((&scratched, None)), None);
    let Modal::DiskTools(d) = &mut app.modal else {
        panic!()
    };
    d.media.folder = root.clone();
    for label in [
        "Details · Sector chain",
        "Review recovery",
        "Back to scan",
        "Review recovery",
        "Recover & verify",
        "Back to scan",
        "Create blank disk",
        "D71",
        "Create & verify",
        "New blank disk",
        "D81",
        "Create & verify",
        "New blank disk",
        "Close",
    ] {
        click(&mut app, label);
    }
    assert!(app.idle());
    let bin = root.join("Workshop - recovery").join("NIGHT LOADER.bin");
    assert_eq!(fs::read(&bin)?, LOADER);
    fs::remove_file(&bin)?;
    fs::remove_dir(bin.parent().unwrap())?;
    fs::remove_file(scratched)?;
    for format in [DiskFormat::D71, DiskFormat::D81] {
        let blank = root.join(format!(
            "Work Disk.{}",
            format.to_string().to_ascii_lowercase()
        ));
        assert_eq!(
            format.directory(&fs::read(&blank)?)?.free_blocks,
            Some(format.blank_capacity())
        );
        fs::remove_file(blank)?;
    }
    drop(app);
    fs::remove_file(out)?;
    fs::remove_file(file)?;
    fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn opening_multiple_tabs_keeps_the_live_search_until_explicit_close() -> Test {
    let root = folder()?;
    let data = fixture(&root, 1)?;
    let disk = root.join("Party.d64");
    fs::write(&disk, &data)?;
    let query = Query {
        roots: vec![root.clone()],
        ..Default::default()
    };
    let results = scan(&query)?;
    let ctx = egui::Context::default();
    let mut settings = Settings::default();
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    let count = app.sides[app.active].tabs.len();
    app.resume_find = true;
    app.modal = Modal::DiskTools(Box::new(Dialog {
        query,
        results: Some(results),
        hit: 1,
        ..Default::default()
    }));
    let frame = |app: &mut MonkeyCommanderApp, events| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1402., 892.))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |_| app.modal_ui(&ctx));
        out.textures_delta.clear();
        out.shapes
    };
    for _ in 0..4 {
        frame(&mut app, vec![]);
    }
    for (i, label) in ["Open in new tab", "Open in new tab", "Close"]
        .into_iter()
        .enumerate()
    {
        let pos = frame(&mut app, vec![])
            .into_iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = s.shape
                    && t.galley.job.text == label
                {
                    return Some(t.visual_bounding_rect().center());
                }
                None
            })
            .ok_or("Disk action missing")?;
        frame(&mut app, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        if i < 2 {
            let Modal::DiskTools(d) = &app.modal else {
                panic!("New tab closed the original window")
            };
            assert_eq!(app.sides[app.active].tabs.len(), count + i + 1);
            assert_eq!(d.results.as_ref().unwrap().hits.len(), 2);
            assert_eq!(d.hit, 1);
            assert_eq!(d.page, Search);
            assert!(d.scan.is_none() && app.disk_search.is_none());
        }
    }
    assert!(app.idle() && app.disk_search.is_some());
    app.restore_disk_search();
    let Modal::DiskTools(d) = &app.modal else {
        panic!("Search not restored after Close")
    };
    assert_eq!(d.hit, 1);
    assert_eq!(d.location_source().unwrap().path, disk);
    drop(app);
    fs::remove_file(disk)?;
    fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn invalid_and_disconnected_locations_leave_the_dialog_open() {
    for path in [
        "ftp://anon@offline.invalid/SD/Game.d64",
        "ftp://anon@offline.invalid/SD/?.d64",
        "bad/../photo.d64",
    ] {
        let src = Source::direct(Path::new(path)).unwrap();
        assert!(src.reveal_target().is_err());
    }
    let src = Source::direct(Path::new("ftp://user:secret@offline.invalid/SD/Game.d64")).unwrap();
    assert!(src.copy_path().is_err());
}

#[test]
fn task_navigation_keeps_the_footer_hints_without_roadmap_badges() {
    for (page, hint) in [
        (Search, "PETSCII names · Case insensitive"),
        (EditCopy, "Draft only · Ctrl+Z / Ctrl+Y"),
        (ReviewCopy, "New PC image only · No overwrite"),
        (Recover, "No directory rewrite · No guessed sectors"),
        (Create, "New PC image only · No automatic mount"),
    ] {
        let mut dialog = Dialog {
            page,
            ..Default::default()
        };
        let task = if page == Search {
            "Check disk"
        } else {
            "Review & save"
        };
        appearance_tests::assert_task_labels(&[task, hint], |ctx| {
            dialog.draw(ctx);
        });
    }
}

#[test]
fn disabled_search_explains_why_on_hover() {
    let dialog = Dialog::default();
    let reason = dialog.unavailable().unwrap().to_string();
    assert_disabled_tooltip(dialog, "Search", &reason);
}

#[test]
fn blocked_recovery_and_occupied_blank_name_have_tooltips() -> Test {
    let root = folder()?;
    let existing = root.join("Work Disk.d64");
    let mut bytes = fixture(&root, 5)?;
    // A scratched slot points at the first live file.
    let slot = d64::parse_directory(&bytes)?.entries[0].slot * 32;
    bytes.copy_within(slot + 3..slot + 32, slot + 2 * 32 + 3);
    fs::write(&existing, &bytes)?;
    let bytes: Arc<[u8]> = bytes.into();
    let scan = d64::recovery::Scan::open(&existing, bytes.clone())?;
    let reason = &scan.candidates()[0].reason;
    let mut dialog = Dialog {
        page: Recover,
        ..Default::default()
    };
    dialog.add(&existing, false).unwrap();
    dialog.images[0].snapshot = Some(Ok(Snapshot::new(DiskFormat::D64, bytes)));
    assert_disabled_tooltip(dialog, "Review recovery", reason);
    let mut dialog = Dialog {
        page: Create,
        ..Default::default()
    };
    dialog.media.folder = root.clone();
    let reason = d64::creation::Blank::default()
        .destination(&root)
        .unwrap_err();
    assert_disabled_tooltip(dialog, "Create & verify", &reason);
    fs::remove_file(existing)?;
    fs::remove_dir(root)?;
    Ok(())
}

fn assert_disabled_tooltip(mut dialog: Dialog, button: &str, reason: &str) {
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let mut pointer = None;
    let mut tooltip = false;
    for step in 0..60 {
        let input = egui::RawInput {
            time: Some(step as f64 / 30.),
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1400., 880.))),
            events: if step == 3 {
                vec![egui::Event::PointerMoved(
                    pointer.expect("disabled action visible"),
                )]
            } else {
                Vec::new()
            },
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| {
            dialog.draw(&ctx);
        });
        output.textures_delta.clear();
        let mut copies = 0;
        for shape in output.shapes {
            if let egui::Shape::Text(t) = shape.shape {
                if t.galley.job.text == button {
                    pointer = Some(t.pos + t.galley.size() * 0.5);
                }
                if t.galley.job.text == reason {
                    copies += 1;
                }
            }
        }
        // The dialog explains the blocker inline. Hover must add a second copy.
        if copies >= 2 {
            tooltip = true;
            break;
        }
    }
    assert!(tooltip, "{button} should explain the blocker on hover");
}

#[test]
fn interrupted_scans_are_distinct_from_no_matches() -> Test {
    let q = Query {
        roots: vec![PathBuf::from("ftp://unconnected.test/SD")],
        ..Default::default()
    };
    let out = q.run(
        &AtomicBool::new(true),
        &Progress::default(),
        &Devices::default(),
    )?;
    assert!(out.cancelled && out.hits.is_empty() && out.skipped == 0);
    Ok(())
}

pub(in crate::app) fn exercise_search(
    targets: &[remote::UltimateTarget; 2],
    folders: [String; 2],
) -> Test {
    use std::sync::atomic::Ordering;
    let devices = Devices::connected(targets);
    assert_eq!(devices.0.len(), 2);
    assert_ne!(devices.0[0].id, devices.0[1].id);
    let before = [targets[0].client.drives()?, targets[1].client.drives()?];
    let roots = targets
        .iter()
        .zip(&folders)
        .map(|(t, f)| t.site.path(f))
        .collect::<Vec<_>>();
    let q = Query {
        roots: roots.clone(),
        depth: Some(0),
        ..Default::default()
    };
    let progress = Progress::default();
    let stop = AtomicBool::new(false);
    let out = q.run(&stop, &progress, &devices)?;
    assert!(!out.cancelled && !out.limited);
    assert_eq!(out.skipped, 0, "{:?}", out.problems);
    let status = progress.status();
    assert_eq!(
        (status.folders, status.images, status.hits),
        (2, out.images, out.hits.len())
    );
    assert_eq!(status.activity.files_total, out.images);
    for (i, t) in targets.iter().enumerate() {
        assert!(devices.resolve(&t.site.path("/Flash")).is_err());
        let hit = out
            .hits
            .iter()
            .find(|h| h.source.label().starts_with(&format!("{} · ", t.name)))
            .ok_or("No disk entries in selected folder")?;
        let bytes = hit.source.read(&stop)?;
        // The device itself must never be an editor destination. Only a
        // disposable PC snapshot may exercise the new-file writer here.
        assert!(editor::restriction(&hit.source.path, false).is_some());
        assert!(d64::editor::local_image(&hit.source.path).is_err());
        assert!(d64::recovery::Scan::open(&hit.source.path, bytes.clone().into()).is_err());
        assert!(
            d64::creation::Blank::default()
                .destination(&roots[i])
                .is_err()
        );
        if hit.source.format == DiskFormat::D64 {
            let root = folder()?;
            let src = root.join("Sample.d64");
            fs::write(&src, &bytes)?;
            match d64::editor::Draft::open(&src, bytes.clone().into()) {
                Ok(mut draft) => {
                    draft.apply(d64::editor::Edit::Header("MC TEST".into(), "X6".into()))?;
                    use monkey_commander_infra::safety::{self, Mode};
                    // This ignored test runs in an isolated TestSettings profile.
                    // Preserve device protection even while testing PC publication.
                    for mode in [Mode::ReadOnly, Mode::Images] {
                        safety::set_mode(mode);
                        assert!(
                            draft
                                .save(&root, "Edited.d64", &stop, |_| {})
                                .unwrap_err()
                                .contains("Safe Mode")
                        );
                        assert!(!root.join("Edited.d64").exists());
                    }
                    safety::set_mode(Mode::Ultimate);
                    let result = draft.save(&root, "Edited.d64", &stop, |_| {});
                    safety::set_mode(Mode::ReadOnly);
                    let copy = result?;
                    assert_eq!(d64::parse_directory(&fs::read(&copy)?)?.title, "MC TEST");
                    assert_eq!(fs::read(&src)?, bytes);
                    // Scratch only in a new local test image, then compare
                    // the recovered bytes with the unmodified remote file.
                    let _original = d64::recovery::Scan::open(&src, bytes.clone().into())?;
                    let row = draft
                        .current()
                        .rows
                        .iter()
                        .find(|e| e.blocks > 0)
                        .ok_or("No live entries")?;
                    let original = d64::extract_file(&bytes, row.slot)?;
                    let name = row.name.clone();
                    draft.apply(d64::editor::Edit::Scratch(row.slot))?;
                    safety::set_mode(Mode::Ultimate);
                    let test = draft.save(&root, "Scratched.d64", &stop, |_| {})?;
                    let scan = d64::recovery::Scan::open(&test, fs::read(&test)?.into())?;
                    let candidate = scan
                        .candidates()
                        .iter()
                        .position(|c| c.name == name && c.issue.is_none())
                        .ok_or("Expected an intact scratched entry")?;
                    let bin = scan.destination(candidate, &root, "Test.bin")?;
                    safety::set_mode(Mode::ReadOnly);
                    assert!(scan.export(candidate, &bin, &stop, |_| {}).is_err());
                    assert!(!bin.exists());
                    safety::set_mode(Mode::Images);
                    let recovered = scan.export(candidate, &bin, &stop, |_| {})?;
                    assert_eq!(fs::read(&recovered)?, original);
                    assert!(
                        d64::creation::Blank::default()
                            .save(&root, &stop, |_| {})
                            .is_err()
                    );
                    safety::set_mode(Mode::Ultimate);
                    for format in [DiskFormat::D64, DiskFormat::D71, DiskFormat::D81] {
                        let blank = d64::creation::Blank {
                            format,
                            ..Default::default()
                        };
                        assert!(blank.destination(&roots[i]).is_err());
                        let output = blank.save(&root, &stop, |_| {})?;
                        assert_eq!(
                            format.directory(&fs::read(&output)?)?.free_blocks,
                            Some(format.blank_capacity())
                        );
                        fs::remove_file(output)?;
                    }
                    safety::set_mode(Mode::ReadOnly);
                    println!(
                        "{} · {} · local recovery matched {} bytes · verified D64, D71 and D81 on PC",
                        t.name,
                        hit.source.name(),
                        original.len()
                    );
                    fs::remove_file(&recovered)?;
                    fs::remove_dir(recovered.parent().unwrap())?;
                    fs::remove_file(test)?;
                    fs::remove_file(copy)?;
                    println!("{} · verified local copy from device snapshot", t.name);
                }
                Err(reason) => println!(
                    "{} · snapshot correctly restricted to inspection · {}",
                    t.name, reason
                ),
            }
            assert_eq!(hit.source.read(&stop)?, bytes);
            fs::remove_file(src)?;
            fs::remove_dir(root)?;
        }
        let dir = inspect::catalogue(hit.source.format, &bytes)?;
        assert!(
            dir.entries
                .iter()
                .any(|e| e.slot == hit.entry.slot && e.name == hit.entry.name)
        );
        let parent = monkey_commander_domain::remote::parent(&roots[i]).unwrap();
        let sub = Query {
            roots: vec![parent],
            depth: Some(0),
            ..Default::default()
        };
        let shallow = sub.run(&stop, &Progress::default(), &devices)?;
        assert!(
            !shallow
                .hits
                .iter()
                .any(|h| h.source.path == hit.source.path)
        );
        println!(
            "{} · image reopened and exact directory slot confirmed, depth limit respected",
            t.name
        );
    }
    let mut dlg = Dialog {
        query: q.clone(),
        devices: devices.clone(),
        results: Some(out),
        ..Default::default()
    };
    assert!(dlg.unavailable().is_none());
    check_result_bar(&mut dlg);
    let paths = roots
        .iter()
        .map(|root| {
            dlg.results
                .as_ref()
                .unwrap()
                .hits
                .iter()
                .find(|h| parent_of(&h.source.path).as_ref() == Some(root))
                .unwrap()
                .source
                .path
                .clone()
        })
        .collect::<Vec<_>>();
    check_navigation(&mut dlg, &paths)?;
    println!(
        "Both Ultimates · results and directory stayed open on new tabs, selection restored after dismissing Disk tools"
    );
    println!(
        "Combined search · {} images, {} matches",
        status.images, status.hits
    );
    let progress = Progress::default();
    let partial = std::thread::scope(|scope| {
        let task = scope.spawn(|| q.run(&stop, &progress, &devices));
        while !task.is_finished() {
            let p = progress.status();
            if p.activity.files_total > 0 && p.images >= 1 {
                stop.store(true, Ordering::Relaxed);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        task.join().unwrap()
    })?;
    assert!(partial.cancelled && partial.images < status.images && partial.images > 0);
    assert_eq!(partial.skipped, 0);
    assert_eq!(
        before,
        [targets[0].client.drives()?, targets[1].client.drives()?]
    );
    println!(
        "Cancelled after {} · partial results marked, no drive changes",
        layout::count(partial.images, "image")
    );
    Ok(())
}

pub(in crate::app) fn exercise(targets: &[remote::UltimateTarget; 2], root: &Path) -> Test {
    use monkey_commander_infra::{
        net,
        safety::{self, Mode},
        xfer::backup::Device,
    };
    let pin =
        |t: &remote::UltimateTarget| Device::new(t.site.clone(), t.client.clone(), t.name.clone());
    let devices = [pin(&targets[0])?, pin(&targets[1])?];
    if devices[0].id == devices[1].id {
        return Err("Two distinct Ultimates required".into());
    }
    let before = [devices[0].client.drives()?, devices[1].client.drives()?];
    let mut copies = Vec::new();
    for (i, dev) in devices.iter().enumerate() {
        safety::set_mode(Mode::Normal);
        dev.probe(true)?;
        let data = fixture(root, i as u8 + 1)?;
        let folder = format!("/Temp/MC-{:016X}", getrandom::u64()?);
        let dest = net::resolve(&dev.site.path(&folder))?;
        if dest.lstat()?.is_some() {
            return Err("Fixture folder collision".into());
        }
        dest.mkdir()?;
        let path = dev.site.path(&format!("{folder}/Inspection.d64"));
        let node = net::resolve(&path)?;
        let src = Source::direct(&path).ok_or("Invalid fixture path")?;
        println!("{} · isolated fixture {folder}", dev.site.host);
        let result = (|| -> Test<Vec<u8>> {
            if node.lstat()?.is_some() {
                return Err("Fixture file collision".into());
            }
            xfer::write_all(&path, &data)?;
            safety::set_mode(Mode::ReadOnly);
            dev.probe(false)?;
            let stop = AtomicBool::new(false);
            let bytes = src.read(&stop)?;
            if bytes != data {
                return Err("Fixture bytes differ".into());
            }
            let mut d = Dialog::default();
            let n = d.add(&path, true).ok_or("Missing fixture")?;
            d.images[n].snapshot = Some(Ok(Snapshot::new(src.format, bytes.clone().into())));
            let r = &d.images[n].snapshot().unwrap().report;
            if !r.issues.is_empty() || r.sectors.len() != 683 {
                return Err("Unexpected disk report".into());
            }
            let slot = r.directory.as_ref().unwrap().entries[0].slot;
            if src.format.extract_file(&bytes, slot)? != LOADER || d.render_listing(50)?.count != 2
            {
                return Err("Entry or listing mismatch".into());
            }
            d.export.folder = root.to_path_buf();
            if d.export.save(b"blocked").is_ok() {
                return Err("Export allowed in Read Only mode".into());
            }
            if src.read(&stop)? != bytes {
                return Err("Image changed after inspection".into());
            }
            Ok(bytes)
        })();
        dev.probe(false)?;
        if node.lstat()?.is_some() {
            if src.read(&AtomicBool::new(false))? != data {
                return Err("Unexpected fixture contents. Cleanup stopped.".into());
            }
            safety::set_mode(Mode::Normal);
            dev.probe(true)?;
            node.remove_file()?;
        }
        if !dest.list(&Default::default())?.is_empty() {
            return Err("Unexpected file in disposable folder".into());
        }
        dest.remove_dir()?;
        if dest.lstat()?.is_some() {
            return Err("Fixture folder still present".into());
        }
        copies.push(result?);
        println!(
            "{} · 683 sectors, exact PRG bytes, two listing rows, Read Only export block, unchanged image and cleanup verified",
            dev.site.host
        );
    }
    let rows = inspect::compare(&copies[0], &copies[1])?;
    if rows
        .iter()
        .filter(|d| d.kind == Kind::Content && d.title.starts_with("SCORES"))
        .count()
        != 1
        || !rows.iter().any(|d| d.kind == Kind::Same)
    {
        return Err("Unexpected comparison".into());
    }
    if before != [devices[0].client.drives()?, devices[1].client.drives()?] {
        return Err("Drive state changed".into());
    }
    println!(
        "Compared both snapshots · same loader, changed score byte, both drive states unchanged"
    );
    Ok(())
}
