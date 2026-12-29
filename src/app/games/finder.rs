//! Keep the edition, selected side and source login pinned while the finder
//! has focus in the main window. Opening a result only opens a review.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum LibraryAction {
    Copy,
    Set,
    Play,
}

pub(in crate::app) struct Selection {
    game: Game,
    index: usize,
    disk: usize,
    source: Result<Option<UltimateTarget>, String>,
    pub(in crate::app) title: String,
}

impl Library {
    pub(in crate::app) fn finder_available(&self) -> bool {
        !(self.reviewing
            || self.settings_open
            || self.source_manager.is_some()
            || self.usb.is_some()
            || self.game_dialog.is_some()
            || self.entry_actions.busy()
            || self.viewer.active()
            || self.states.confirming()
            || self.pending_disk.is_some())
    }

    pub(in crate::app) fn focus_from_finder(&mut self, targets: &[UltimateTarget], copy: bool) {
        if copy {
            self.open_copy_play(targets, None);
        }
        self.focus = true;
    }

    fn finder_version(&self) -> Option<(&Game, &str)> {
        if !self.visible || self.reselect || self.filter == CONTINUE || !self.can_copy_play() {
            return None;
        }
        let game = self.db.games.get(self.selected)?;
        game.files.get(self.disk)?;
        let title = self
            .index
            .titles
            .get(*self.index.owner.get(self.selected)?)?;
        if !title.search.contains(&self.query.trim().to_lowercase())
            || (!self.metadata.genre.is_empty()
                && !self
                    .metadata
                    .details(&title.key)
                    .is_some_and(|d| d.genre == self.metadata.genre))
            || (self.filter == SAVED && !self.freezer.has_saves(self.selected))
            || (self.filter != SAVED && title.pick(&self.db, self.filter).is_none())
        {
            return None;
        }
        Some((game, &title.name))
    }
}

impl Selection {
    pub(in crate::app) fn capture(lib: &Library, targets: &[UltimateTarget]) -> Option<Self> {
        let (game, title) = lib.finder_version()?;
        Some(Self {
            game: game.clone(),
            index: lib.selected,
            disk: lib.disk,
            source: copy_play::source_for(game, targets),
            title: title.into(),
        })
    }

    pub(in crate::app) fn path(&self) -> String {
        let path = &self.game.files[self.disk];
        url::split(path)
            .map(|(_, p)| p)
            .unwrap_or_else(|| path.display().to_string())
    }

    pub(in crate::app) fn offers(&self, action: LibraryAction, dest: &UltimateTarget) -> bool {
        let owner = match &self.source {
            Ok(Some(t)) => Some(t),
            Ok(None) => None,
            Err(_) => return action == LibraryAction::Copy,
        };
        match action {
            LibraryAction::Set => {
                disk_launch::grouped(&self.game)
                    && owner.is_some_and(|t| copy_play::same_session(t, dest))
            }
            LibraryAction::Play => owner.is_none_or(|t| copy_play::same_session(t, dest)),
            LibraryAction::Copy => owner.is_none_or(|t| !copy_play::same_machine(t, dest)),
        }
    }

    pub(in crate::app) fn matches(&self, lib: &Library) -> bool {
        lib.selected == self.index
            && lib.disk == self.disk
            && lib.finder_version().is_some_and(|(game, title)| {
                title == self.title
                    && game.files == self.game.files
                    && match (&game.release, &self.game.release) {
                        (None, None) => true,
                        (Some((a, af)), Some((b, bf))) => {
                            a.same(b) && af.id == bf.id && af.path == bf.path && af.size == bf.size
                        }
                        _ => false,
                    }
            })
    }

    pub(in crate::app) fn check(
        &self,
        lib: &Library,
        targets: &[UltimateTarget],
        action: LibraryAction,
        dest: &UltimateTarget,
    ) -> Result<(), String> {
        if !self.matches(lib) {
            return Err("The selected version changed. Reopen the command finder.".into());
        }
        if !lib.finder_available() {
            return Err("Finish the current Game Library action first.".into());
        }
        let owner = self.source.as_ref().map_err(Clone::clone)?.as_ref();
        for endpoint in owner.into_iter().chain([dest]) {
            if !targets.iter().any(|t| copy_play::same_session(t, endpoint)) {
                return Err("An Ultimate connection changed. Reopen the command finder.".into());
            }
        }
        if !self.offers(action, dest) {
            return Err("Check the source and destination in Device locks.".into());
        }
        if action == LibraryAction::Play && self.game.release.is_some() {
            return Err("Copy and verify the selected release before playing.".into());
        }
        if action != LibraryAction::Copy && dest.client.protection_details().state.blocked() {
            return Err("Check this Ultimate’s identity in Device locks before continuing.".into());
        }
        if let Some(reason) = actions::blocked(
            &self.game,
            self.disk,
            owner.or(Some(dest)),
            &lib.freezer,
            &lib.media,
            lib.frozen,
            lib.job.is_some() || lib.states.busy(),
        ) {
            return Err(reason.into());
        }
        if action == LibraryAction::Copy {
            if let Some(t) = owner {
                copy_play::verified(t)?;
            }
            copy_play::verified(dest)?;
            if dest.client.protected() {
                return Err(format!(
                    "{} is locked. Choose an unlocked destination or review Device locks.",
                    dest.name
                ));
            }
            // This creates new files. Protect originals permits a fresh destination.
            let image = self
                .game
                .files
                .iter()
                .any(|p| monkey_commander_infra::safety::is_image(p));
            dest.client.check_storage(image, true)?;
        }
        Ok(())
    }

    pub(in crate::app) fn open(
        &self,
        lib: &mut Library,
        targets: &[UltimateTarget],
        action: LibraryAction,
        dest: &UltimateTarget,
    ) -> Result<(), String> {
        self.check(lib, targets, action, dest)?;
        match action {
            LibraryAction::Copy => lib.open_copy_play(targets, Some(dest)),
            LibraryAction::Set => lib.review_grouped_disks(std::slice::from_ref(dest)),
            LibraryAction::Play => {
                let run = matches!(ext(&self.game.files[self.disk]).as_str(), "D64" | "PRG");
                lib.open_disk_review(dest.clone(), false, run);
            }
        }
        lib.focus = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(host: &str) -> UltimateTarget {
        UltimateTarget {
            name: host.into(),
            site: url::Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap(),
            client: Arc::new(
                monkey_commander_infra::ultimate::UltimateClient::new(host, 80, "").unwrap(),
            ),
            http_port: 80,
            live: Default::default(),
            wake: None,
            accent: None,
        }
    }

    fn library() -> Library {
        let mut lib = Library::default();
        lib.db.games.push(Game {
            title: "Night Shift".into(),
            files: vec!["Side A.d64".into(), "Side B.d64".into()],
            ..Default::default()
        });
        lib.rebuild();
        lib.visible = true;
        lib.reselect = false;
        lib
    }

    #[test]
    fn finder_tracks_exact_edition_side_and_visibility() {
        let mut lib = library();
        let selected = Selection::capture(&lib, &[]).unwrap();
        assert!(selected.matches(&lib));
        lib.disk = 1;
        assert!(!selected.matches(&lib));
        lib.disk = 0;
        lib.db.games[0].files[1] = "Replacement.d64".into();
        assert!(!selected.matches(&lib));
        lib.query = "unrelated".into();
        assert!(Selection::capture(&lib, &[]).is_none());
        lib.query.clear();
        lib.visible = false;
        assert!(Selection::capture(&lib, &[]).is_none());
    }

    #[test]
    fn finder_groups_only_on_owner_and_never_substitutes_another_login() {
        let mut lib = library();
        let owner = target("owner.test");
        let other = target("other.test");
        lib.db.games[0].files = vec![owner.site.path("/SD/A.d64"), owner.site.path("/SD/B.d64")];
        lib.rebuild();
        let targets = [other.clone(), owner.clone()];
        let selected = Selection::capture(&lib, &targets).unwrap();
        assert!(selected.offers(LibraryAction::Set, &owner));
        assert!(!selected.offers(LibraryAction::Play, &other));
        assert!(selected.offers(LibraryAction::Copy, &other));
        assert!(!selected.offers(LibraryAction::Copy, &owner));
        assert!(
            selected
                .open(
                    &mut lib,
                    &[target("owner.test")],
                    LibraryAction::Set,
                    &owner
                )
                .is_err()
        );
        lib.frozen = true;
        assert!(
            selected
                .open(&mut lib, &targets, LibraryAction::Play, &owner)
                .is_err()
        );
        assert!(lib.game_dialog.is_none() && lib.job.is_none());
        lib.frozen = false;
        selected
            .open(&mut lib, &targets, LibraryAction::Set, &owner)
            .unwrap();
        assert!(matches!(
            lib.game_dialog,
            Some(actions::GameDialog::Disk(_))
        ));
        assert!(lib.focus && lib.job.is_none() && lib.pending_disk.is_none());
    }
}
