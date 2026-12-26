use super::Window;
use crate::app::games::joystick::Mode;
use eframe::egui;
use egui::PointerButton::{Primary, Secondary};

fn open_settings(w: &mut Window) {
    w.click("Game settings…", Primary);
    assert!(w.frame(vec![]).contains_key("Game settings"));
    assert!(w.ctx.memory(|m| m.top_modal_layer().is_some()));
}

fn choose(w: &mut Window, current: &str, next: &str) {
    // The shelf also shows the title profile. Use the foreground selector.
    let pos = w
        .draw(vec![])
        .shapes
        .iter()
        .rev()
        .find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {
                return None;
            };
            let pos = t.pos + t.galley.size() * 0.5;
            (t.galley.job.text == current && s.clip_rect.contains(pos)).then_some(pos)
        })
        .unwrap_or_else(|| panic!("Missing profile field: {current}"));
    w.click_at(pos, Primary);
    w.click(next, Primary);
}

#[test]
fn game_settings_share_the_title_profile_but_keep_the_override_on_one_version() {
    let mut w = Window::new(false);
    w.lib.profiles = vec![
        ("standard.json".into(), "Standard".into()),
        ("drive.json".into(), "Disk drive".into()),
    ];
    w.lib.selected = 2;
    w.lib.disk = 1;
    w.click("Quest", Secondary);
    open_settings(&mut w);
    w.click("Swapped", Primary);
    choose(&mut w, "Current settings", "Standard");
    choose(&mut w, "Use game profile", "Disk drive");
    w.click("Done", Primary);
    assert!(w.lib.game_dialog.is_none());
    let games = &w.lib.db.games;
    assert!(games[0].base.is_none());
    assert_eq!(w.lib.port_preference(0).mode, None);
    for i in [1, 2] {
        assert_eq!(games[i].base.as_ref(), Some(&w.lib.profiles[0].0));
        assert_eq!(w.lib.port_preference(i).mode, Some(Mode::Swapped));
    }
    assert!(games[1].profile.is_none());
    assert_eq!(games[2].profile.as_ref(), Some(&w.lib.profiles[1].0));

    w.click("Quest", Secondary);
    open_settings(&mut w);
    w.click("Auto", Primary);
    assert_eq!(w.lib.port_preference(1).mode, None);
    assert_eq!(w.lib.port_preference(2).mode, None);
    choose(&mut w, "Disk drive", "Use game profile");
    assert!(w.lib.db.games[2].profile.is_none());
    assert!(w.lib.db.games[2].base.is_some());
    choose(&mut w, "Standard", "Current settings");
    w.click("Done", Primary);
    assert!(w.lib.db.games.iter().all(|g| g.base.is_none()));
    assert_eq!((w.lib.selected, w.lib.disk), (2, 1));
    assert!(w.lib.path.is_none() && w.lib.job.is_none());
}

#[test]
fn inspector_settings_distinguish_the_sd_source_from_the_review_target() {
    let mut w = Window::new(true);
    let mut owner = super::target("breadbin");
    owner.name = "C64 Brown Bread Bin".into();
    w.lib.db.games[0].files = vec![owner.site.path("/SD/Games/Alpha.crt")];
    w.targets.push(super::target("goldie"));
    w.lib.source_names = crate::app::games::versions::SourceNames::new(&[], &[owner]);
    w.lib.rebuild();
    w.click("Alpha", Secondary);
    open_settings(&mut w);
    let view = w.frame(vec![]);
    assert!(
        view.keys()
            .any(|line| line.contains("C64 Brown Bread Bin") && line.ends_with("Alpha.crt"))
    );
    assert!(view.contains_key("goldie"));
    assert!(view.contains_key("This copy"));
    w.key(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(w.lib.game_dialog.is_none());
    assert!(w.lib.job.is_none());
}

#[test]
fn compact_game_settings_keep_done_reachable_without_a_connected_machine() {
    let mut w = Window::new(false);
    w.size = egui::vec2(740., 540.);
    w.lib.selected = 2;
    w.lib.disk = 1;
    w.frame(vec![]);
    w.click("•••", Primary);
    open_settings(&mut w);
    let view = w.frame(vec![]);
    assert!(
        view.keys()
            .any(|line| line.contains("Disk 2") && line.ends_with("Side B.d64"))
    );
    assert!(view.contains_key("This disk set"));
    assert!(view.contains_key("Offline"));
    w.click("Review configuration…", Primary);
    assert!(w.lib.game_dialog.is_some());
    w.click("Done", Primary);
    assert!(w.lib.game_dialog.is_none());
    assert_eq!((w.lib.selected, w.lib.disk), (2, 1));
    assert!(w.lib.job.is_none() && !w.lib.entry_actions.busy());
}
