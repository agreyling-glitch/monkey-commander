//! One foreground firmware screen per native popup. Hovering never navigates.
use super::super::tray_controls::Device;
use super::*;
use crate::tray::popup::{self, Item, button};
use std::sync::atomic::AtomicBool;

pub(in crate::app::ultimate) fn entry(device: &Device) -> Item {
    Item::Group(
        "Ultimate Menu".into(),
        vec![
            operation(
                device,
                "Browse on device (may pause C64)…",
                None,
                Command::Toggle(true),
            ),
            operation(device, "Read current menu…", None, Command::Refresh),
            device.window("Interactive viewer…", PaneCommand::InteractiveMenu),
            operation(device, "Close device menu", None, Command::Toggle(false)),
        ],
    )
}

fn operation(device: &Device, label: &str, previous: Option<Arc<Screen>>, cmd: Command) -> Item {
    let d = device.clone();
    button(label, move || {
        popup::background(move || {
            let client = d.client()?;
            let close = matches!(cmd, Command::Toggle(false));
            let screen = session::execute_checked(
                &client,
                cmd,
                &AtomicBool::new(false),
                previous.as_deref(),
            )?;
            d.client()?;
            match screen {
                None if close => Ok(Vec::new()),
                None => Ok(vec![
                    Item::Heading("No firmware menu visible".into()),
                    entry(&d),
                ]),
                Some(screen) => Ok(page(&d, Arc::new(screen))),
            }
        })
    })
}

fn page(d: &Device, s: Arc<Screen>) -> Vec<Item> {
    let nav = Navigation::read(&s);
    let mut rows = vec![Item::Heading(format!("Ultimate Menu · {}", d.label))];
    rows.push(operation(
        d,
        "Close device menu",
        None,
        Command::Toggle(false),
    ));
    rows.push(Item::Divider);
    let viewer = d.window("Interactive viewer…", PaneCommand::InteractiveMenu);
    // Never represent a confirmation by bare Yes/No items without its question.
    if nav.horizontal || !nav.selected.is_some_and(|v| nav.items.contains(&v)) {
        rows.push(Item::Heading("Use the viewer for this screen".into()));
        rows.push(viewer);
    } else {
        for span in &nav.items {
            let text = span.text(&s);
            let label = text
                .trim_matches(|c: char| c.is_whitespace() || c == '│')
                .trim();
            if label.is_empty() {
                continue;
            }
            let pick = |activate| Command::Pick {
                target: nav.target(&s, *span),
                activate,
            };
            let mut choices = vec![
                operation(d, "Select only", Some(s.clone()), pick(false)),
                operation(d, "Activate (Return)", Some(s.clone()), pick(true)),
            ];
            if Some(*span) == nav.selected {
                choices.push(operation(
                    d,
                    "Right arrow",
                    Some(s.clone()),
                    tap(Key::ArrowRight),
                ));
            }
            rows.push(Item::Group(
                if Some(*span) == nav.selected {
                    format!("● {label}")
                } else {
                    label.into()
                },
                choices,
            ));
        }
        rows.push(Item::Divider);
        let mut keys = Vec::new();
        for (label, key) in [
            ("Back", Key::Backspace),
            ("Up", Key::ArrowUp),
            ("Down", Key::ArrowDown),
            ("Left", Key::ArrowLeft),
            ("Right", Key::ArrowRight),
        ] {
            keys.push(operation(d, label, Some(s.clone()), tap(key)));
        }
        for (i, key) in FUNCTION_KEYS.into_iter().enumerate() {
            keys.push(operation(
                d,
                &format!("F{}", i + 1),
                Some(s.clone()),
                tap(key),
            ));
        }
        rows.push(Item::Group("Navigation".into(), keys));
        rows.push(viewer);
    }
    rows.push(operation(d, "Refresh", None, Command::Refresh));
    rows
}

#[test]
fn tray_only_lists_foreground_items_and_keeps_questions_in_viewer() {
    let device = Device {
        label: "Test".into(),
        client: std::sync::Weak::new(),
        ..Default::default()
    };
    let groups = |id| {
        let screen = Screen::decode(&super::tests::fixture(id)).unwrap();
        page(&device, Arc::new(screen))
            .into_iter()
            .filter_map(|item| match item {
                Item::Group(name, _) => Some(name),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(groups(3), ["● Disks", "Games", "Navigation"]);
    assert_eq!(
        groups(37),
        [
            "Enter",
            "Copy to...",
            "Move to...",
            "● Rename",
            "Delete",
            "Navigation"
        ]
    );
    assert!(groups(40).is_empty());
}
