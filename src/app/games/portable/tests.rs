use super::*;
use monkey_commander_infra::ultimate::configuration::Snapshot;
use monkey_commander_infra::zip::{ZipReader, ZipWriter};
use sha2::{Digest, Sha256};

pub(in crate::app) fn exercise_portable(a: &Snapshot, b: &Snapshot) -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "mc-portable-{:016x}",
        getrandom::u64().map_err(|e| e.to_string())?
    ));
    check_local(&root)?;
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut selection = sample(&root);
        for (i, source) in [a, b].into_iter().enumerate() {
            let mut profile = source.clone();
            profile.name = format!("Test profile {}", i + 1);
            let path = root.join(format!("profile-{i}.json"));
            profile.save(&path, false)?;
            selection.db.games[i].profile = Some(path.clone());
            selection.profiles.push(path);
        }
        let zip = root.join("test.zip");
        archive::create(&zip, selection)?;
        let review = archive::preview(zip)?;
        let folder = root.join("Imported");
        archive::import(&folder, &review)?;
        let copy = archive::reopen(&folder)?;
        for (i, source) in [a, b].into_iter().enumerate() {
            let path = copy.games[i]
                .profile
                .as_ref()
                .ok_or("Missing profile link")?;
            let imported = Snapshot::load(path)?;
            if !path.starts_with(&folder)
                || imported.settings != source.settings
                || imported.live_view != source.live_view
            {
                return Err("Portable profile mismatch after import.".into());
            }
        }
        Ok::<_, String>(())
    })();
    fs::remove_dir_all(&root).map_err(|e| {
        format!(
            "Unable to remove temporary profile test folder {} · {e}",
            root.display()
        )
    })?;
    result?;
    println!(
        "Verified both device profiles through portable ZIP, offline review, import, reopen and cleanup"
    );
    Ok(())
}

fn temporary(test: impl FnOnce(&Path)) {
    let root = std::env::temp_dir().join(format!("mc-portable-{:016x}", getrandom::u64().unwrap()));
    fs::create_dir(&root).unwrap();
    test(&root);
    fs::remove_dir_all(root).unwrap();
}

fn sample(root: &Path) -> archive::Selection {
    let source = root.join("PC library");
    let game = Game {
        title: "Adventure".into(),
        files: vec![source.join("Titles").join("Demo.prg")],
        alias: Some("Quest".into()),
        favourite: true,
        group: Some("split:42".into()),
        preferred: true,
        plays: 8,
        ..Default::default()
    };
    let remote = Game {
        title: "Other".into(),
        files: vec![PathBuf::from(
            "ftp://username@private-server/SD/Examples/Other.d64",
        )],
        ..Default::default()
    };
    archive::Selection {
        db: Collection {
            schema: 2,
            library_folders: vec![source],
            games: vec![game, remote],
            default_ultimate: Some("private-device".into()),
            action_replay: Some("never-include.crt".into()),
            ..Default::default()
        },
        artwork: vec![],
        profiles: vec![],
        saves: vec![],
    }
}

#[test]
fn clicking_the_portable_row_label_updates_inclusion_and_size_preview() {
    let mut lib = Library::default();
    let mut dialog = Dialog::new(&lib);
    dialog.profiles = vec![PathBuf::from("test-only.json")];
    dialog.include_profiles = false;
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let mut frame = |events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1000., 740.))),
                events,
                ..Default::default()
            },
            |ui| {
                dialog.show(ui, &mut lib);
            },
        );
        out.textures_delta.clear();
        out
    };
    let _ = frame(vec![]);
    let pos = frame(vec![])
        .shapes
        .iter()
        .find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {
                return None;
            };
            (t.galley.job.text == "Named profiles").then_some(t.pos + t.galley.size() * 0.5)
        })
        .unwrap();
    let event = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let _ = frame(vec![egui::Event::PointerMoved(pos), event(true)]);
    let _ = frame(vec![event(false)]);
    assert!(dialog.include_profiles);
    assert!(dialog.sizes.is_none());
}

#[test]
fn empty_game_library_can_preview_and_relink_an_archive() {
    temporary(|root| {
        let review = archive::create(&root.join("demo.zip"), sample(root)).unwrap();
        let mut lib = Library::default();
        let mut dialog = Dialog::new(&lib);
        let render = |d: &mut Dialog, l: &mut Library, labels: &[&str]| {
            let ctx = egui::Context::default();
            theme::apply(&ctx, &Default::default());
            let mut frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(740., 540.))),
                    ..Default::default()
                },
                |ui| {
                    d.show(ui, l);
                },
            );
            frame.textures_delta.clear();
            for label in labels {
                assert!(frame.shapes.iter().any(|shape|matches!(&shape.shape,
                    egui::Shape::Text(t) if t.galley.job.text==*label && t.pos.x+t.galley.size().x<=740.)),
                    "Missing or clipped action: {label}");
            }
        };
        render(
            &mut dialog,
            &mut lib,
            &[
                "Preview import…",
                "Open imported folder…",
                "Create & verify",
            ],
        );
        dialog.review = Some(review);
        dialog.incoming = true;
        render(&mut dialog, &mut lib, &["Relink…", "Import as a copy"]);
        assert!(lib.db.games.is_empty());
    });
}

#[test]
fn portable_library_round_trip_is_offline_and_no_clobber() {
    temporary(|root| {
        let zip = root.join("sample.zip");
        let mut selection = sample(root);
        let profile = root.join("profile.json");
        fs::write(&profile,br#"{"version":1,"name":"Games","created":"2026","product":"C64 Ultimate","firmware":"1","description":"","settings":{"Audio Mixer":{"Volume":3}}}"#).unwrap();
        selection.db.games[0].profile = Some(profile.clone());
        selection.profiles.push(profile);
        let cover = root.join("cover.png");
        image::RgbImage::new(10, 10).save(&cover).unwrap();
        selection.db.games[0].art = Some(cover.clone());
        selection.artwork.push(cover);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let plain = archive::measure(sample(root), &cancel).unwrap();
        assert!(plain.0[0] > 0);
        assert_eq!(&plain.0[1..], &[0, 0, 0]);
        let preview = archive::measure(selection.clone(), &cancel).unwrap();
        assert!(preview.0[1] > 0 && preview.0[2] > 0);
        let verified = archive::create(&zip, selection).unwrap();
        assert_eq!(preview, verified.sizes);
        assert_eq!(preview.0.iter().sum::<u64>(), verified.bytes as u64);
        assert_eq!(
            (
                verified.titles,
                verified.versions,
                verified.artwork,
                verified.profiles
            ),
            (2, 2, 1, 1)
        );
        let mut reader = ZipReader::open_package(&zip).unwrap();
        assert_eq!(reader.entries.len(), 4);
        let mut bytes = vec![];
        reader.extract(0, &mut bytes, |_| Ok(())).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        for forbidden in [
            "ftp:",
            "username",
            "private-server",
            "private-device",
            "never-include",
            "action_replay",
            "joystick_ports",
            "live_view",
        ] {
            assert!(!text.contains(forbidden));
        }
        let mut preview = archive::preview(zip.clone()).unwrap();
        let media = root.join("Different folder");
        fs::create_dir_all(media.join("Titles")).unwrap();
        let file = media.join("Titles").join("Demo.prg");
        fs::write(&file, b"original").unwrap();
        preview.locations[0].link(media).unwrap();
        assert_eq!(preview.locations[0].found, 1);
        let target = root.join("Imported");
        assert!(!target.exists());
        let db = archive::import(&target, &preview).unwrap();
        assert_eq!(db.games[0].files[0], file);
        assert!(db.games[1].files[0].starts_with(target.join("Media")));
        assert_eq!(db.games[0].alias.as_deref(), Some("Quest"));
        assert!(db.games[0].favourite && db.games[0].preferred && db.offline);
        assert!(db.games[0].profile.as_ref().unwrap().is_file());
        assert!(db.games[0].art.as_ref().unwrap().is_file());
        assert!(archive::reopen(root).is_err());
        assert_eq!(archive::reopen(&target).unwrap().games.len(), 2);
        assert_eq!(
            Collection::load(&target.join("game-library.json"))
                .unwrap()
                .games
                .len(),
            2
        );
        assert!(archive::import(&target, &preview).is_err());
        assert!(archive::create(&zip, sample(root)).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"original");
    });
}

#[test]
fn changed_zip_is_rechecked_before_creating_any_files() {
    temporary(|root| {
        let original = root.join("sample.zip");
        let preview = archive::create(&original, sample(root)).unwrap();
        let other = root.join("other.zip");
        let mut changed = sample(root);
        changed.db.games[0].title = "New title".into();
        archive::create(&other, changed).unwrap();
        fs::copy(other, &original).unwrap();
        let dest = root.join("Imported");
        assert!(archive::import(&dest, &preview).is_err());
        assert!(!dest.exists());
    });
}

fn package(path: &Path, member: &str, data: &[u8], hash: &str) {
    let mut zip = ZipWriter::create(path).unwrap();
    let manifest=serde_json::to_vec(&serde_json::json!({"format":"Monkey Commander Library 1","members":[{"kind":"Catalogue","bytes":data.len(),"sha256":hash}]})).unwrap();
    zip.add_file(member, &mut &data[..], None, |_| Ok(()))
        .unwrap();
    zip.add_file("manifest.json", &mut manifest.as_slice(), None, |_| Ok(()))
        .unwrap();
    zip.finish().unwrap();
}

#[test]
fn rejects_traversal_bad_hash_symlink_and_invalid_references() {
    temporary(|root| {
        let path = root.join("bad.zip");
        let json = br#"{"roots":[],"versions":[]}"#;
        let hash = format!("{:x}", Sha256::digest(json));
        package(&path, "catalogue.json", json, "invalid");
        assert!(archive::preview(path.clone()).is_err());
        package(&path, "../catalogue.json", json, &hash);
        assert!(archive::preview(path.clone()).is_err());
        package(&path, "catalogue.json", json, &hash);
        assert!(archive::preview(path.clone()).is_ok());
        let mut bytes = fs::read(&path).unwrap();
        let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[central + 38..central + 42].copy_from_slice(&0xa1ff0000u32.to_le_bytes());
        fs::write(&path, bytes).unwrap();
        assert!(archive::preview(path.clone()).is_err());
        let valid = catalogue::Catalogue::encode(&sample(root).db, &[], &[]).unwrap();
        for bad in [
            "../run.prg",
            r"\\server\shared\run.prg",
            "/absolute.prg",
            "C:/media/run.prg",
            "NUL.prg",
            "media//run.prg",
            "media/name.exe",
        ] {
            let mut value = serde_json::to_value(&valid).unwrap();
            value["versions"][0]["files"][0]["path"] = bad.into();
            let data = serde_json::to_vec(&value).unwrap();
            package(
                &path,
                "catalogue.json",
                &data,
                &format!("{:x}", Sha256::digest(&data)),
            );
            assert!(archive::preview(path.clone()).is_err(), "{bad}");
        }
    });
}

#[test]
fn sensitive_and_recovery_profiles_never_publish() {
    temporary(|root| {
        for (name, key, description) in [
            ("Snapshot", "Network password", ""),
            (
                "Recovery · today",
                "Volume",
                "Automatic backup before apply",
            ),
        ] {
            let profile = root.join("test.json");
            let data = serde_json::json!({"version":1,"name":name,"created":"today","product":"C64","firmware":"1","description":description,"settings":{"Audio Mixer":{(key):"test"}}});
            fs::write(&profile, serde_json::to_vec(&data).unwrap()).unwrap();
            let mut input = sample(root);
            input.profiles.push(profile);
            let path = root.join("bad.zip");
            assert!(archive::create(&path, input).is_err());
            assert!(!path.exists());
        }
    });
}
