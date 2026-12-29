mod settings;
mod versions;

use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use std::collections::HashMap;

fn target(host: &str) -> UltimateTarget {
    UltimateTarget {
        accent: None,
        site: url::Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap(),
        name: host.into(),
        http_port: 80,
        live: Default::default(),
        wake: None,
        client: Arc::new(
            monkey_commander_infra::ultimate::UltimateClient::new(host, 80, "").unwrap(),
        ),
    }
}

fn game(title: &str, files: &[&str]) -> Game {
    Game {
        title: title.into(),
        files: files.iter().map(PathBuf::from).collect(),
        ..Default::default()
    }
}

#[test]
fn sid_launch_reviews_the_library_source_without_playing_or_changing_history(){
    let t=target("breadbin");
    let mut l=Library::default();
    let mut song=game("Tune",&["tune.sid"]);
    song.files[0]=t.site.path("/USB1/tune.sid");
    l.db.games.push(song);
    let mut cmd=None;
    l.play_selected(Some(&t),true,&mut cmd);
    assert!(matches!(cmd,Some(Command::Sid(device,path,true)) if device.site==t.site && path==l.db.games[0].files[0]));
    assert!(l.job.is_none());
    assert_eq!(l.db.games[0].plays,0);
}
#[test]
fn destinations_follow_device_identity_and_sd_ownership() {
    let targets = [target("goldie"), target("breadbin")];
    let mut l = Library::default();
    l.db.games.push(game("Quest", &["quest.d64"]));
    l.db.default_ultimate = Some(states::device(&targets[1]));
    l.active_device = l.db.default_ultimate.clone();
    l.resolve_destination(&targets);
    assert_eq!(l.target, 1);
    for t in &targets {
        assert_eq!(l.play_blocker(Some(t)), None);
    }
    l.resolve_destination(&targets[..1]);
    assert!(targets[..1].get(l.target).is_none());
    assert!(l.play_blocker(targets[..1].get(l.target)).is_some());
    assert!(l.play_blocker(Some(&targets[0])).is_none());
    l.resolve_destination(&[]);
    l.resolve_destination(&targets);
    assert_eq!(l.target, 1);
    assert_eq!(play_label(&l.db.games[0], 0, true), ("Mount & run", false));
    assert_eq!(play_label(&l.db.games[0], 0, false), ("Mount in A", true));
    l.db.games[0].files[0] = targets[0].site.path("/SD/quest.d64");
    assert!(l.play_blocker(Some(&targets[1])).is_some());
    assert!(l.play_blocker(Some(&targets[0])).is_none());
    let mut cmd = None;
    l.play_selected(Some(&targets[1]), true, &mut cmd);
    assert!(cmd.is_none() && l.job.is_none());
    l.db.games[0].release = Some((
        Release::default(),
        File {
            id: 1,
            size: 1,
            path: "quest.d64".into(),
        },
    ));
    l.db.games[0].files[0] = "quest.d64".into();
    assert!(l.play_blocker(Some(&targets[1])).is_none());
    l.frozen = true;
    assert!(l.play_blocker(Some(&targets[1])).is_some());
    l.resolve_destination(&[targets[1].clone(), targets[0].clone()]);
    assert_eq!(l.target, 0);
    assert_eq!(
        play_label(&game("Tune", &["Tune.sid"]), 0, true),
        ("Play soundtrack", false)
    );
    assert_eq!(
        play_label(&game("Demo", &["Demo.d81"]), 0, true),
        ("Mount in A", true)
    );
}

struct Window {
    lib: Library,
    ctx: egui::Context,
    time: f64,
    targets: Vec<UltimateTarget>,
    size: egui::Vec2,
}
impl Window {
    fn new(inspector: bool) -> Self {
        let mut lib = Library::default();
        lib.db.inspector = inspector;
        lib.visible = true;
        lib.db.games = vec![
            game("Alpha", &["Alpha.crt"]),
            game("Quest", &["Quest.crt"]),
            game("Quest", &["Side A.d64", "Side B.d64"]),
        ];
        lib.rebuild();
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let mut w = Self {
            lib,
            ctx,
            time: 0.,
            targets: vec![],
            size: vec2(1002., 772.),
        };
        for _ in 0..3 {
            w.frame(vec![]);
        }
        w
    }
    fn draw(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.14;
        let bounds = Rect::from_min_size(Pos2::ZERO, self.size);
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |ui| {
                assert!(self.lib.show(ui, &self.targets, Path::new("")).is_none());
            },
        );
        out.textures_delta.clear();
        out
    }
    fn frame(&mut self, events: Vec<Event>) -> HashMap<String, Pos2> {
        let bounds = Rect::from_min_size(Pos2::ZERO, self.size);
        let out = self.draw(events);
        out.shapes
            .iter()
            // The shelf tile precedes the duplicated title in the launch panel.
            .rev()
            .filter_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {
                    return None;
                };
                let center = t.pos + t.galley.size() * 0.5;
                (bounds.contains(center) && shape.clip_rect.contains(center))
                    .then_some((t.galley.job.text.clone(), center))
            })
            .collect()
    }
    fn click(&mut self, label: &str, button: PointerButton) {
        let items = self.frame(vec![]);
        let pos = *items
            .get(label)
            .unwrap_or_else(|| panic!("{label} not in {:?}", items.keys()));
        self.click_at(pos, button);
    }
    fn click_at(&mut self, pos: Pos2, button: PointerButton) {
        let event = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos), event(true)]);
        self.frame(vec![event(false)]);
        self.frame(vec![]);
    }
    fn key(&mut self, key: egui::Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            modifiers,
            repeat: false,
        }]);
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: false,
            modifiers,
            repeat: false,
        }]);
    }
}

#[test]
fn selecting_an_sd_copy_shows_its_own_machine_in_the_inspector() {
    let mut w = Window::new(true);
    let mut owner = target("breadbin");
    owner.name = "C64 Brown Bread Bin".into();
    w.lib.db.games[2].files = vec![owner.site.path("/SD/Games/Quest.d64")];
    w.lib.source_names = crate::app::games::versions::SourceNames::new(&[], &[owner]);
    w.lib.rebuild();
    w.click("Quest", PointerButton::Secondary);
    w.click("Versions & copies", PointerButton::Primary);
    let label = w.lib.source_names.description(&w.lib.db.games[2]);
    w.click(&label, PointerButton::Primary);
    assert_eq!(w.lib.selected, 2);
    let labels = w.frame(vec![]);
    let name = labels["C64 Brown Bread Bin"];
    assert!(name.x > labels["Quest"].x && name.x < labels["Format"].x);
    assert!((name.y - labels["Quest"].y).abs() < 2.);
    assert!(w.lib.job.is_none());
}

#[test]
fn compact_menu_fits_above_the_shelf_controls_and_opens_artwork_for_the_selected_disk() {
    let mut w = Window::new(false);
    w.size = vec2(740., 540.);
    w.lib.db.games[2].title = "Quest for the Golden Disk, Collector’s Edition ".repeat(4);
    w.lib.rebuild();
    w.lib.selected = 2;
    w.lib.disk = 1;
    w.frame(vec![]);
    w.click("•••", PointerButton::Primary);

    // The bottom-right trigger leaves little room for the long title and extra mount row.
    let bounds = Rect::from_min_size(Pos2::ZERO, w.size);
    let out = w.draw(vec![]);
    for label in [
        "Side B.d64",
        "Mount in A",
        "Artwork",
        "Remove from library…",
    ] {
        assert!(
            out.shapes.iter().any(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return false;
                };
                t.galley.job.text == label
                    && bounds
                        .intersect(s.clip_rect)
                        .contains_rect(Rect::from_min_size(t.pos, t.galley.size()))
            }),
            "Missing or clipped menu label: {label}"
        );
    }
    w.click("Artwork", PointerButton::Primary);
    w.click("Enlarge artwork", PointerButton::Primary);
    assert!(w.lib.viewer.active());
    assert_eq!((w.lib.selected, w.lib.disk), (2, 1));
    assert!(w.lib.job.is_none());
}

#[test]
fn two_device_menu_clears_default_without_launching_and_reconnects_by_identity() {
    let mut w = Window::new(false);
    w.targets = vec![target("goldie"), target("breadbin")];
    w.lib.db.default_ultimate = Some(states::device(&w.targets[1]));
    w.lib.active_device = w.lib.db.default_ultimate.clone();
    w.frame(vec![]);
    w.click("Alpha", PointerButton::Secondary);
    w.click("Play on…", PointerButton::Primary);
    let labels = w.frame(vec![]);
    for name in [
        "Use once for this launch",
        "goldie:80",
        "breadbin:80",
        "Set default C64",
    ] {
        assert!(
            labels.contains_key(name),
            "{name} missing in {:?}",
            labels.keys()
        );
    }
    w.click("Set default C64", PointerButton::Primary);
    assert!(w.frame(vec![]).contains_key("No default"));
    w.click("No default", PointerButton::Primary);
    assert!(w.lib.db.default_ultimate.is_none());
    assert!(w.lib.job.is_none());
    w.frame(vec![]);
    assert_eq!(w.lib.target, 1);
    let removed = w.targets.pop().unwrap();
    assert!(w.frame(vec![]).contains_key("Offline"));
    assert!(w.targets.get(w.lib.target).is_none());
    w.key(egui::Key::Enter, Modifiers::NONE);
    assert!(w.lib.job.is_none());
    w.targets.insert(0, removed);
    w.frame(vec![]);
    assert_eq!(w.lib.target, 0);
    assert_eq!(w.lib.active_device.as_deref(), Some("breadbin:80"));
}

#[test]
fn right_click_targets_clicked_title_and_preserves_chosen_disk_in_both_views() {
    for inspector in [false, true] {
        let mut w = Window::new(inspector);
        w.click("Quest", PointerButton::Secondary);
        assert_eq!(w.lib.index.title(w.lib.selected).name, "Quest");
        let items = w.frame(vec![]);
        for expected in [
            "Add to favourites",
            "Game details…",
            "Locate replacement…",
            "Remove from library…",
            "Versions & copies",
        ] {
            assert!(
                items.contains_key(expected),
                "{expected} missing in {:?}",
                items.keys()
            );
        }
        w.click("Add to favourites", PointerButton::Primary);
        assert!(!w.lib.db.games[0].favourite);
        assert!(w.lib.db.games[1..].iter().all(|g| g.favourite));
        w.lib.selected = 2;
        w.lib.disk = 1;
        w.click("Quest", PointerButton::Secondary);
        let items = w.frame(vec![]);
        assert_eq!((w.lib.selected, w.lib.disk), (2, 1));
        assert!(
            items.contains_key("Side B.d64")
                && items.contains_key("Mount & run")
                && items.contains_key("Remove from library…"),
            "{:?}",
            items.keys()
        );
        w.click("Remove from library…", PointerButton::Primary);
        assert!(w.lib.entry_actions.busy());
        assert_eq!(w.lib.db.games.len(), 3);
    }
}

#[test]
fn shelf_more_keyboard_and_rename_use_same_game_actions() {
    let mut w = Window::new(false);
    w.click("•••", PointerButton::Primary);
    assert!(w.frame(vec![]).contains_key("Add to favourites"));
    w.key(egui::Key::Escape, Modifiers::NONE);
    w.key(egui::Key::F10, Modifiers::SHIFT);
    assert!(w.frame(vec![]).contains_key("Add to favourites"));
    w.key(egui::Key::Escape, Modifiers::NONE);
    w.key(egui::Key::F2, Modifiers::NONE);
    w.frame(vec![Event::Text("Astro".into())]);
    w.key(egui::Key::Enter, Modifiers::NONE);
    assert_eq!(w.lib.db.games[0].alias.as_deref(), Some("Astro"));
    assert_eq!(w.lib.db.games[0].files[0], PathBuf::from("Alpha.crt"));
    assert!(w.lib.job.is_none());
}
