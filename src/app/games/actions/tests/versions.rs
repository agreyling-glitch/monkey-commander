use super::Window;
use crate::app::games::versions::SourceNames;
use eframe::egui;
use egui::PointerButton::{Primary, Secondary};
use egui::{Key, Modifiers};

fn open_manager(w: &mut Window) {
    w.click("Versions & copies", Primary);
    w.click("Manage versions…", Primary);
    let labels = w.frame(vec![]);
    assert!(w.ctx.memory(|m| m.top_modal_layer().is_some()));
    assert!(!egui::Popup::is_any_open(&w.ctx));
    for name in [
        "Manage versions",
        "Quest.crt",
        "Side A.d64",
        "Check copies across sources…",
        "Rename…",
        "Split…",
        "Merge…",
        "Done",
    ] {
        assert!(
            labels.contains_key(name),
            "{name} missing in {:?}",
            labels.keys()
        );
    }
}

#[test]
fn manage_versions_shows_each_c64_including_an_offline_wifi_copy() {
    let mut w = Window::new(false);
    w.size = egui::vec2(740., 540.);
    let mut goldie = super::target("goldie");
    goldie.name = "C64 Goldie".into();
    let mut other = super::target("studio");
    other.name = "Studio C64 with a very long name".repeat(5);
    let saved = crate::config::Connection {
        name: "C64 Brown Bread Bin".into(),
        url: "ftp://anonymous@bread-bin".into(),
        ultimate_wifi: "bread-wifi".into(),
        ultimate_http_port: Some(80),
        ..Default::default()
    };
    w.lib.source_names = SourceNames::new(&[saved], &[goldie, other]);
    w.lib.db.games[1].files = vec!["ftp://anonymous@Goldie/SD/Games/Quest.crt".into()];
    w.lib.db.games[2].files = vec!["ftp://anonymous@bread-wifi/SD/Games/Quest.crt".into()];
    w.lib.db.games.push(super::game(
        "Quest",
        &["ftp://anonymous@studio/SD/Games/Quest.crt"],
    ));
    w.lib.rebuild();
    w.lib.selected = 1;
    w.lib.open_versions();
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let labels = w.frame(vec![]);
    for name in ["C64 Goldie", "C64 Brown Bread Bin"] {
        assert!(
            labels.contains_key(name),
            "{name} missing in {:?}",
            labels.keys()
        );
    }
    let long = labels
        .keys()
        .find(|name| name.starts_with("Studio C64"))
        .unwrap();
    assert!(long.ends_with('…'));
    assert!(labels[long].x < labels["FOLDER"].x);
}

#[test]
fn file_sources_disambiguate_endpoints_and_leave_other_sources_intact() {
    let saved = crate::config::Connection {
        name: "Bedroom".into(),
        url: "ftp://anonymous@machine".into(),
        ultimate_http_port: Some(80),
        ..Default::default()
    };
    let names = SourceNames::new(std::slice::from_ref(&saved), &[]);
    let sd = super::game("Quest", &["ftp://anonymous@machine/SD/Quest.crt"]);
    assert_eq!(names.label(&sd), "Bedroom");
    let other = super::game("Quest", &["ftp://private@machine:2121/SD/Quest.crt"]);
    assert_eq!(names.label(&other), "machine:2121");
    let mut local = super::game("Quest", &["Games/Quest.crt"]);
    assert_eq!(names.label(&local), "Local PC");
    local.release = Some((
        Default::default(),
        super::File {
            id: 1,
            size: 1,
            path: "Quest.crt".into(),
        },
    ));
    assert_eq!(names.label(&local), "Assembly64");
    let conflicting = crate::config::Connection {
        name: "Living room".into(),
        ..saved.clone()
    };
    let names = SourceNames::new(&[saved, conflicting], &[]);
    assert_eq!(names.label(&sd), "machine");
}

#[test]
fn version_manager_opens_from_both_views_and_blocks_library_shortcuts() {
    for inspector in [false, true] {
        let mut w = Window::new(inspector);
        w.click("Quest", Secondary);
        open_manager(&mut w);
        w.key(Key::Delete, Modifiers::NONE);
        assert!(!w.lib.entry_actions.busy());
        w.key(Key::Escape, Modifiers::NONE);
        assert!(!w.frame(vec![]).contains_key("Manage versions"));
        assert_eq!(w.lib.selected, 1);
        assert!(w.lib.job.is_none());
    }
}

#[test]
fn shelf_more_can_select_and_prefer_the_two_disk_version() {
    let mut w = Window::new(false);
    w.click("Quest", Primary);
    w.click("•••", Primary);
    open_manager(&mut w);
    w.click("Side A.d64", Primary);
    w.click("Make preferred", Primary);
    assert!(w.frame(vec![]).contains_key("Clear preferred"));
    w.click("Done", Primary);
    assert!(!w.frame(vec![]).contains_key("Manage versions"));
    assert_eq!((w.lib.selected, w.lib.disk), (2, 0));
    assert_eq!(w.lib.index.title(2).members[0], 2);
    assert!(w.lib.db.games[2].preferred);
    assert!(!w.lib.db.games[1].preferred);
    assert!(w.lib.path.is_none() && w.lib.job.is_none());
}

#[test]
fn cancelling_split_keeps_both_versions_and_the_selected_disk() {
    let mut w = Window::new(true);
    w.lib.selected = 2;
    w.lib.disk = 1;
    let before = serde_json::to_vec(&w.lib.db.games).unwrap();
    w.click("Quest", Secondary);
    open_manager(&mut w);
    w.click("Split…", Primary);
    w.click("Cancel", Primary);
    w.click("Done", Primary);
    assert_eq!(serde_json::to_vec(&w.lib.db.games).unwrap(), before);
    assert_eq!(w.lib.index.title(2).versions.len(), 2);
    assert_eq!((w.lib.selected, w.lib.disk), (2, 1));
    assert!(w.lib.job.is_none());
}

#[test]
fn split_and_merge_only_apply_after_explicit_confirmation() {
    let mut w = Window::new(false);
    w.lib.selected = 2;
    w.lib.open_versions();
    w.frame(vec![]);
    w.frame(vec![]);
    w.click("Split…", Primary);
    assert_eq!(w.lib.index.titles.len(), 2);
    w.click("Split version", Primary);
    assert_eq!(w.lib.index.titles.len(), 3);
    assert_eq!(w.lib.db.games[2].files.len(), 2);
    w.lib.open_versions();
    w.frame(vec![]);
    w.frame(vec![]);
    w.click("Merge…", Primary);
    w.frame(vec![egui::Event::Text("Alpha".into())]);
    let labels = w.frame(vec![]);
    let choice = labels
        .keys()
        .find(|label| label.starts_with("Alpha ") && label.contains("1 location"))
        .expect("matching destination");
    w.click(choice, Primary);
    assert_eq!(w.lib.index.titles.len(), 3);
    w.click("Merge titles", Primary);
    assert_eq!(w.lib.index.owner[2], w.lib.index.owner[0]);
    assert_ne!(w.lib.index.owner[2], w.lib.index.owner[1]);
    assert_eq!(w.lib.db.games[2].files.len(), 2);
}

#[test]
fn long_paths_and_many_copies_fit_the_smallest_library_window() {
    let mut w = Window::new(false);
    w.size = egui::vec2(740., 540.);
    for n in 0..18 {
        let mut g = super::game(
            "Quest",
            &[&format!(
                "Games/{n}/{}/Demo.crt",
                "very-long-directory/".repeat(18)
            )],
        );
        g.digest = Some([1; 32]);
        w.lib.db.games.push(g);
    }
    w.lib.rebuild();
    w.lib.selected = w.lib.db.games.len() - 1;
    w.lib.open_versions();
    for _ in 0..8 {
        w.frame(vec![]);
    }
    let labels = w.frame(vec![]);
    for name in [
        "Manage versions",
        "Copy 18 of 18",
        "Selected location",
        "Make preferred",
        "Check copies across sources…",
        "Done",
    ] {
        assert!(
            labels.contains_key(name),
            "{name} missing at minimum size. {:?}",
            labels.keys()
        );
    }
    assert!(labels["Check copies across sources…"].x + 135. < labels["Rename…"].x);
    w.click("Done", Primary);
    assert!(w.lib.game_dialog.is_none());
}
