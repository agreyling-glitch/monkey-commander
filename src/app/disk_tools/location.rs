//! Navigation always targets the physical image (or its outer ZIP), never a PRG.
use super::*;
use monkey_commander_domain::remote as url;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Show,
    NewTab,
    Copy,
    Resume,
}

pub(in crate::app) struct SavedSearch {
    query: Query,
    initial_roots: Vec<PathBuf>,
    initial_depth: Option<usize>,
    results: Results,
    hit: usize,
}

impl MonkeyCommanderApp {
    pub(in crate::app) fn restore_disk_search(&mut self) {
        let Some(saved) = self.disk_search.take() else {
            return;
        };
        self.open_disk_tools(Search, None, Some(saved.query));
        if let Modal::DiskTools(d) = &mut self.modal {
            d.initial_roots = saved.initial_roots;
            d.initial_depth = saved.initial_depth;
            d.hit = saved.hit;
            d.results = Some(saved.results);
            d.scroll_hit = true;
        }
    }
}

impl Dialog {
    pub(super) fn location_source(&self) -> Option<&Source> {
        match self.page {
            Search => Some(&self.results.as_ref()?.hits.get(self.hit)?.source),
            Directory => Some(&self.images.get(self.current)?.source),
            _ => None,
        }
    }

    pub(super) fn location_buttons(&mut self, ui: &mut Ui) {
        let Some(src) = self.location_source() else {
            return;
        };
        let path = src.copy_path();
        let target = src.reveal_target();
        let item = if src.in_zip() {
            "containing ZIP"
        } else {
            "disk image"
        };
        let mut choice = None;
        for (action, glyph, text, hint) in [
            (
                Action::Show,
                Glyph::Folder,
                "Show in folder",
                format!("Select the {item} in the current tab."),
            ),
            (
                Action::NewTab,
                Glyph::Plus,
                "Open in new tab",
                format!("Select the {item} in a new tab and keep Disk tools open."),
            ),
            (
                Action::Copy,
                Glyph::Copy,
                "Copy path",
                path.clone().unwrap_or_default(),
            ),
        ] {
            let reason = if action == Action::Copy {
                path.as_ref().err()
            } else {
                target.as_ref().err()
            };
            if chrome::hinted_action(ui, glyph, text, Plain, reason.map(String::as_str), &hint) {
                choice = Some(action);
            }
        }
        self.location = choice;
    }

    pub(super) fn apply_location(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        action: Action,
    ) -> bool {
        if action == Action::Resume {
            app.restore_disk_search();
            return false;
        }
        let Some(src) = self.location_source() else {
            return true;
        };
        if action == Action::Copy {
            match src.copy_path() {
                Ok(path) => {
                    ctx.copy_text(path);
                    app.toast("Path copied", false);
                }
                Err(e) => app.toast(e, true),
            }
            return true;
        }
        if let Err(e) = src.reveal(app, action == Action::NewTab) {
            app.toast(e, true);
            return true;
        }
        // An Alt+F7 parent would otherwise reopen immediately and obscure the selected file.
        app.resume_find = false;
        if action == Action::NewTab {
            // Keep this very dialog, including its directory slot, scroll areas and any
            // in-flight image read. The new pane tab is already selected behind it.
            app.toast("New tab opened. Close Disk tools to use it.", false);
            return true;
        }
        if self.remember_search(app) {
            app.toast(
                "Alt+F7 → Back to disk search to return to your results.",
                false,
            );
        }
        false
    }

    /// Only move the results out when the user actually leaves Disk tools.
    pub(super) fn remember_search(&mut self, app: &mut MonkeyCommanderApp) -> bool {
        let Some(results) = self.results.take().filter(|r| !r.hits.is_empty()) else {
            return false;
        };
        app.disk_search = Some(Box::new(SavedSearch {
            query: std::mem::take(&mut self.query),
            initial_roots: std::mem::take(&mut self.initial_roots),
            initial_depth: self.initial_depth,
            results,
            hit: self.hit,
        }));
        true
    }
}

impl Source {
    fn reveal(&self, app: &mut MonkeyCommanderApp, new_tab: bool) -> Result<(), String> {
        let (folder, name) = self.reveal_target()?;
        if !is_remote(&self.path) && !self.path.is_file() {
            return Err("The image or ZIP is no longer available. Rescan its folder.".into());
        }
        if new_tab {
            app.insert_folder_tab(folder);
        } else if app.ap_ref().path != folder || app.ap_ref().results.is_some() {
            app.ap().navigate(folder)?;
        }
        app.quick_view = None;
        app.queue_open = false;
        app.select_revealed_item(Some(name));
        Ok(())
    }

    pub(super) fn reveal_target(&self) -> Result<(PathBuf, String), String> {
        let Some((folder, Some(name))) = reveal::location(&self.path) else {
            return Err("Cannot identify the exact file safely. Rescan its folder.".into());
        };
        if let Some((site, _)) = url::split(&folder) {
            self.check_session()?;
            if !monkey_commander_infra::net::is_connected(&site) {
                return Err("Reconnect the original device and rescan its folder.".into());
            }
        }
        Ok((folder, name))
    }
}
