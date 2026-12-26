use super::*;

#[test]
fn screenshot_matches_use_the_shelf_cache_and_respect_no_artwork() {
    let mut lib = Library::default();
    lib.db.offline = true;
    let stem = "Quest, The (Europe)";
    lib.metadata.catalog = Catalog::new(
        vec![Artwork {
            stem: stem.into(),
            cover: false,
            screenshot: true,
        }],
        vec![],
    );
    assert!(lib.metadata.catalog.art_keys[0].contains(&key("The Quest")));
    let tile = lib.metadata.stem_asset(stem, false);
    assert!(
        tile.2
            && tile
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("snap-")
    );
    for explicit in [None, Some(stem), Some("")] {
        let preview =
            lib.metadata
                .choose_asset(&lib.db, "quest", false, (Some(stem), explicit), |_| true);
        assert_eq!(preview, (explicit != Some("")).then(|| tile.clone()));
    }
}

#[test]
fn gallery_previews_a_regional_cover_and_only_pins_it_on_save() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, &Default::default());
    let mut lib = Library::default();
    lib.db.offline = true;
    lib.db.games.push(Game {
        title: "Example".into(),
        files: vec!["example.crt".into()],
        ..Default::default()
    });
    let mut art = Vec::new();
    for region in ["USA", "Japan", "Europe", "Australia"] {
        let stem = format!("Example ({region})");
        let (path, _, _) = lib.metadata.stem_asset(&stem, false);
        let image = egui::ColorImage::filled([120, 160], Color32::WHITE);
        let texture = ctx.load_texture(region, image, egui::TextureOptions::LINEAR);
        lib.covers.insert(path, Some(texture));
        art.push(Artwork {
            stem,
            cover: true,
            screenshot: false,
        });
    }
    lib.metadata.catalog = Catalog::new(art, vec![]);
    lib.rebuild();
    let id = lib.index.title(0).key.clone();

    let draw = |lib: &mut Library, events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 820.))),
                events,
                ..Default::default()
            },
            |ui| lib.edit_metadata(ui),
        );
        out.textures_delta.clear();
        out.shapes
    };
    let click = |lib: &mut Library, pos| {
        for pressed in [true, false] {
            draw(
                lib,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    let saved = "Example (Europe)";
    for (stem, button) in [(saved, "Save details"), ("Example (Japan)", "Cancel")] {
        lib.metadata.start_edit(lib.index.title(0), &lib.db);
        let (path, _, _) = lib.metadata.stem_asset(stem, false);
        let texture = lib.covers[&path].as_ref().unwrap().id();
        // Allow the modal to measure and centre itself before hit testing.
        for _ in 0..3 {
            draw(&mut lib, vec![]);
        }
        let thumb = draw(&mut lib, vec![])
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.texture_id == texture => {
                    let rect = m.calc_bounds();
                    (rect.height() <= 120. && s.clip_rect.contains(rect.center()))
                        .then(|| rect.center())
                }
                _ => None,
            })
            .expect("visible regional thumbnail");
        click(&mut lib, thumb);
        let shapes = draw(&mut lib, vec![]);
        assert!(
            shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Mesh(m) if m.texture_id == texture && m.calc_bounds().height() > 120.
            )),
            "the preview should show {stem}"
        );
        assert_ne!(
            lib.db.corrections.get(&id).and_then(|c| c.art.as_deref()),
            Some(stem)
        );
        let action = shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == button => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("visible editor action");
        click(&mut lib, action);
        assert!(!lib.metadata.editing());
        assert_eq!(lib.db.corrections[&id].art.as_deref(), Some(saved));
        assert_eq!(
            lib.metadata
                .pick_asset(&lib.db, &id, false, |_| true)
                .unwrap()
                .1,
            saved
        );
    }
}
