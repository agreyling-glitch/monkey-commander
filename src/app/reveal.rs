//! Reveal an item in Monkey Commander without opening it or launching a shell.
use super::*;
use monkey_commander_domain::remote as url;

fn safe_text(s: &str) -> bool {
    !s.contains(['?', '*', char::REPLACEMENT_CHARACTER]) && !s.chars().any(char::is_control)
}

fn safe_folder(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    safe_text(text)
        && !text.split(['/', '\\']).any(|s| matches!(s, "." | ".."))
        && (path.is_absolute() || url::split(path).is_some())
}

fn safe_name(name: &str) -> bool {
    safe_text(name) && !matches!(name, "" | "." | "..") && !name.contains(['/', '\\'])
}

/// A lossy or ambiguous FTP name can still have an unambiguous parent. Do not
/// normalize away traversal or turn a display-only path into a local path.
pub(super) fn location(path: &Path) -> Option<(PathBuf, Option<String>)> {
    if path
        .to_str()?
        .split(['/', '\\'])
        .any(|s| matches!(s, "." | ".."))
    {
        return None;
    }
    let folder = parent_of(path).filter(|p| safe_folder(p))?;
    let name = path
        .file_name()?
        .to_str()
        .filter(|s| safe_name(s))
        .map(str::to_owned);
    Some((folder, name))
}

impl MonkeyCommanderApp {
    pub(super) fn show_in_folder(&mut self, folder: PathBuf, name: Option<String>) {
        if !safe_folder(&folder) {
            self.toast(
                tr!(
                    "Не удалось определить папку.",
                    "Could not identify the folder safely."
                ),
                true,
            );
            return;
        }
        if let Some((site, _)) = url::split(&folder)
            && !monkey_commander_infra::net::is_connected(&site)
        {
            self.toast(
                trf!(
                    "Подключитесь к {} снова (Ctrl+K).",
                    "Reconnect to {} first (Ctrl+K).",
                    site.url()
                ),
                true,
            );
            return;
        }
        self.queue_open = false;
        self.quick_view = None;
        // Prefer the active tab, then the opposite pane, then any other tab.
        let matching = [self.active, 1 - self.active]
            .into_iter()
            .filter(|&side| side == self.active || self.settings.dual)
            .flat_map(|side| {
                self.sides[side]
                    .tabs
                    .iter()
                    .enumerate()
                    .map(move |(tab, p)| (side, tab, p))
            })
            .filter(|(_, _, p)| p.results.is_none() && p.path == folder)
            .min_by_key(|&(side, tab, _)| !self.shown(side, tab))
            .map(|(side, tab, _)| (side, tab));
        if let Some((side, tab)) = matching {
            self.active = side;
            self.sides[side].cur = tab;
        } else {
            self.open_in_new_tab(folder);
        }
        self.select_revealed_item(name);
    }

    pub(super) fn select_revealed_item(&mut self, name: Option<String>) {
        let panel = self.ap();
        if panel.stale || panel.error.is_some() {
            panel.reload();
        }
        let Some(name) = name.filter(|s| safe_name(s)) else {
            return;
        };
        if !panel.filter.is_empty() {
            use monkey_commander_domain::{Entry, entry::Filter};
            let entry = Entry::item(
                name.clone(),
                &name,
                panel.path.join(&name),
                Default::default(),
            );
            if !Filter::new(&panel.filter, panel.filter_regex, panel.filter_case)
                .0
                .matches(&entry)
            {
                panel.filter.clear();
                panel.apply_filter();
            }
        }
        panel.marked.clear();
        panel.select_exact_name(&name);
        if !panel.is_loading()
            && panel.error.is_none()
            && !panel.current().is_some_and(|e| e.name == name)
        {
            self.toast(
                trf!(
                    "«{name}» отсутствует или скрыт.",
                    "“{name}” is missing or hidden."
                ),
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_names_and_unambiguous_folders_are_revealed() {
        let folder = PathBuf::from("ftp://guest@device/USB1/Games");
        for name in ["Save #2.d64", "Über.prg"] {
            assert_eq!(
                location(&folder.join(name)),
                Some((folder.clone(), Some(name.into())))
            );
        }
        for name in ["S?ve.crt", "*.d64", "Corrupt�.prg", "bad\nname"] {
            assert_eq!(location(&folder.join(name)), Some((folder.clone(), None)));
        }
        for path in [
            "ftp://guest@device/USB1/G?mes/file.prg",
            "ftp://guest@device/USB1/Games/../file.prg",
            "ftp://guest@device/*/file.prg",
            "Assembly64/1234/file.prg",
            "Configuration.json",
        ] {
            assert!(location(Path::new(path)).is_none(), "{path}");
        }
    }

    #[test]
    fn reveal_reuses_the_other_pane_and_does_not_open_the_selection_or_reconnect() {
        let root = std::env::temp_dir().join(format!("mc-reveal-{}", getrandom::u64().unwrap()));
        let name = "Side B.d64";
        let file = root.join(name);
        fs::create_dir(&root).unwrap();
        fs::write(&file, b"intentionally not a disk image").unwrap();
        let mut settings = Settings::default();
        settings.dual = true;
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(egui::Context::default()),
            None,
            settings,
        );
        app.active = 1;
        let previous = app.sides[1].tabs.len();
        app.show_in_folder(root.clone(), None);
        assert_eq!(app.sides[1].tabs.len(), previous + 1);
        app.ap().filter = "Other".to_string();
        app.ap().apply_filter();
        app.active = 0;
        app.queue_open = true;
        app.show_in_folder(root.clone(), Some(name.into()));
        assert_eq!(app.active, 1);
        assert_eq!(app.sides[1].tabs.len(), previous + 1);
        assert!(!app.queue_open && app.quick_view.is_none() && app.idle());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.ap_ref().is_loading() {
            assert!(std::time::Instant::now() < until);
            app.ap().poll(true);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.ap_ref().path, root);
        assert_eq!(app.ap_ref().current().unwrap().path, file);
        // A changed spelling can refer to a different item on a remote server.
        app.ap().set_cursor(0);
        app.show_in_folder(root.clone(), Some(name.to_uppercase()));
        assert_ne!(app.ap_ref().current().unwrap().path, file);
        app.queue_open = true;
        app.show_in_folder(
            "ftp://guest@not-connected.invalid/USB1".into(),
            Some(name.into()),
        );
        assert!(app.queue_open && app.toast.as_ref().is_some_and(|t| t.error));
        assert_eq!(app.ap_ref().path, root);
        drop(app);
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
