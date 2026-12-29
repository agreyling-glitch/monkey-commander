//! A pane selection uses the library review without importing or playing a
//! catalogue entry. The Ultimate controller still owns live swaps and saves.
use super::*;
use crate::app::ultimate::disk_set::{DiskMount, SetEditor};
use workspace::{Nav, Page};

pub(in crate::app) struct PaneReview {
    lib: Library,
    review: Box<Review>,
}

impl PaneReview {
    pub(in crate::app) fn new(
        editor: &SetEditor,
        target: &UltimateTarget,
        app: &MonkeyCommanderApp,
    ) -> Self {
        let files: Vec<_> = editor.images.iter().map(|p| target.site.path(p)).collect();
        let art = app
            .games
            .db
            .games
            .iter()
            .find(|g| g.files == files)
            .and_then(|g| g.art.clone());
        let mut lib = Library::default();
        lib.db.games.push(Game {
            title: editor.name.clone(),
            files,
            art,
            ..Default::default()
        });
        lib.source_names =
            versions::SourceNames::new(&app.settings.connections, &app.ultimate_sessions);
        lib.rebuild();
        lib.disk = editor.selected;
        lib.open_disk_review(target.clone(), true, false);
        let Some(actions::GameDialog::Disk(mut review)) = lib.game_dialog.take() else {
            unreachable!()
        };
        review.drive = editor.drive;
        Self { lib, review }
    }

    pub(in crate::app) fn show(
        &mut self,
        ui: &mut Ui,
        editor: &mut SetEditor,
        app: &mut MonkeyCommanderApp,
        close: &mut bool,
    ) -> (bool, Option<DiskMount>) {
        if self.lib.loading.is_some() {
            self.lib.poll(ui.ctx());
        }
        if self.lib.db.games[0].title != editor.name {
            self.lib.db.games[0].title.clone_from(&editor.name);
            self.lib.rebuild();
        }
        let page = if self.review.editor {
            Page::Set
        } else {
            Page::Play
        };
        let (result, nav) = if workspace::wide(ui.ctx()) {
            let (mut body, nav) =
                workspace::begin(ui, &mut self.lib, &app.ultimate_sessions, page, false);
            let result = self.body(&mut body, editor, app, close);
            workspace::finish(ui, body, &app.ultimate_sessions, page);
            (result, nav)
        } else {
            (self.body(ui, editor, app, close), Nav::Stay)
        };
        if !result.0 || result.1.is_some() || *close {
            return result;
        }
        match nav {
            Nav::Page(next @ (Page::Set | Page::Play)) => self
                .review
                .switch_page(next == Page::Set, &self.lib.db.games[0]),
            Nav::Page(Page::Copy) => {
                let mut lib = Library::default();
                lib.db.games.push(Game {
                    title: editor.name.clone(),
                    files: self.review.ordered(),
                    art: self.lib.db.games[0].art.clone(),
                    ..Default::default()
                });
                lib.rebuild();
                match delivery::Panel::from_selection(lib, &app.ultimate_sessions) {
                    Ok(panel) => {
                        app.modal = Modal::Edition(Box::new(panel));
                        *close = true;
                    }
                    Err(error) => app.toast(error, true),
                }
            }
            Nav::Queue => {
                app.queue_open = true;
                *close = true;
            }
            Nav::Page(Page::Finder) => {
                app.actions.push(crate::app::Action::CommandFinder);
                *close = true;
            }
            _ => {}
        }
        result
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        editor: &mut SetEditor,
        app: &mut MonkeyCommanderApp,
        close: &mut bool,
    ) -> (bool, Option<DiskMount>) {
        let review = &mut self.review;
        let game = &self.lib.db.games[0];
        *close |= review.header(ui, &editor.name, game);
        if !app
            .ultimate_sessions
            .iter()
            .any(|t| copy_play::same_session(t, &review.target))
        {
            ui.colored_label(YELLOW, "The connection changed. Reopen the selection.");
            *close |= ui.button("Close").clicked();
            return (true, None);
        }
        if review.editor && !editor.manage(ui, app, &review.target) {
            return (false, None);
        }
        if !review.content(
            ui,
            game,
            &app.ultimate_sessions,
            if review.editor { 93. } else { 32. },
        ) {
            return (true, None);
        }
        editor.drive = review.drive;
        editor.selected = review
            .order
            .iter()
            .position(|&i| i == review.selected)
            .unwrap();
        editor.images = review
            .order
            .iter()
            .map(|&i| url::split(&review.paths[i]).unwrap().1)
            .collect();
        let mount = review.pane_buttons(ui, editor, app, game, close);
        (true, mount)
    }
}

impl Review {
    fn pane_buttons(
        &mut self,
        ui: &mut Ui,
        editor: &mut SetEditor,
        app: &mut MonkeyCommanderApp,
        game: &Game,
        close: &mut bool,
    ) -> Option<DiskMount> {
        let state = self.check.as_ref();
        let drive = state.and_then(|c| c.drive.as_ref().ok());
        let current = drive.and_then(|d| editor.images.iter().position(|p| d.matches_image(p)));
        let expected = drive.and_then(|d| editor.active(app, &self.target, d));
        let joined = drive.is_some_and(|d| editor.is_current(app, &self.target, d));
        let join = current.filter(|_| !joined);
        let run = !self.editor && self.run;
        let issue = if let Some(e) = &self.problem {
            Some(e.as_str())
        } else if !editor.named(app, &self.target) {
            Some("Choose a unique set name and distinct disks.")
        } else if self.target.client.protection_details().state != Identity::Verified {
            Some("Verify this Ultimate’s device ID before starting.")
        } else if let Some(Err(e)) = state.map(|c| &c.drive) {
            Some(e.as_str())
        } else if state.is_none() {
            Some("Checking drive and disks…")
        } else if state.is_some_and(|c| c.issues.iter().any(Option::is_some))
            || self.locate.is_some()
        {
            Some("Locate each missing or duplicate disk before starting.")
        } else if join.is_none()
            && expected.is_none()
            && drive.is_some_and(|d| !d.image_file.is_empty() || !d.image_path.is_empty())
        {
            Some("Eject the current image in C64 Ultimate before starting this set.")
        } else if run && self.selected_program().is_none() {
            Some("Select a readable program or choose Mount only.")
        } else {
            None
        };
        let ready = issue.is_none();
        let mut chosen = None;
        if let Some(reason) = issue {
            ui.colored_label(
                if self.checking.is_some() {
                    TEXT_SOFT()
                } else {
                    YELLOW
                },
                reason,
            );
        } else if let Some(i) = join {
            ui.colored_label(TEAL,format!("Disk {} is already mounted. Join without remounting or resetting. Save changes before swapping.",i+1));
        } else if let Some(i) = current {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("Disk {} of {} mounted", i + 1, editor.images.len()));
                if ui
                    .add_enabled(i > 0, egui::Button::new("Previous disk"))
                    .clicked()
                {
                    chosen = Some((i - 1, false));
                }
                if ui
                    .add_enabled(i + 1 < editor.images.len(), egui::Button::new("Next disk"))
                    .clicked()
                {
                    chosen = Some((i + 1, false));
                }
            });
        } else if let Some(path) = &expected {
            ui.colored_label(
                YELLOW,
                format!("Starting replaces {path}. Save changes first."),
            );
        } else if self.editor {
            ui.colored_label(TEAL, format!("{} disks ready", editor.images.len()));
        }
        let action = if join.is_some() {
            Action::Join
        } else if run {
            Action::Run
        } else {
            Action::Mount
        };
        match self.action_bar(ui, game, action, ready, editor.selected != 0) {
            Bar::Cancel => *close = true,
            Bar::First => chosen = Some((0, false)),
            Bar::Confirm => {
                if let Some(i) = join {
                    editor.join(app, &self.target, i);
                    self.selected = self.order[i];
                    self.switch_page(true, game);
                    self.refresh();
                } else {
                    chosen = Some((editor.selected, run));
                }
            }
            Bar::Stay => {}
        }
        let (index, launch) = chosen?;
        let program = if launch {
            let slot = self.selected_program()?.slot;
            let preview = self.check.as_ref()?.preview.as_ref()?.as_ref().ok()?;
            Some((slot, preview.bytes.clone()))
        } else {
            None
        };
        self.refresh();
        Some(DiskMount {
            reviewed_set: Some(self.ordered().into()),
            drive: editor.drive,
            expected,
            image: editor.images[index].clone(),
            program,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2};

    #[test]
    fn pane_uses_review_keeps_custom_order_and_only_launches_a_confirmed_slot() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            None,
            settings,
        );
        let (_, mut sample) = super::super::tests::grouped_review();
        let t = sample.target.clone();
        app.ultimate_sessions.push(t.clone());
        let paths = [1, 2, 3].map(|i| t.site.path(&format!("/USB1/DEMOS/Demo - side {i}.d64")));
        let mut editor = SetEditor::from_paths(&paths, &t.site).unwrap();
        let mut panel = PaneReview::new(&editor, &t, &app);
        panel.review.check = sample.check.take();
        panel.review.order.swap(1, 2);
        panel.review.selected = 1;
        let mut labels = HashMap::new();
        let mut size = vec2(1080., 820.);
        let mut render = |size, events, panel: &mut PaneReview, editor: &mut SetEditor| {
            let bounds = Rect::from_min_size(Pos2::ZERO, size);
            let mut mount = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Modal::new(Id::unique("pane-review-test"))
                        .frame(egui::Frame::popup(ui.style()).inner_margin(18))
                        .show(ui.ctx(), |ui| {
                            ui.set_width(if workspace::wide(ui.ctx()) {
                                (size.x - 56.).min(954.)
                            } else {
                                (size.x - 64.).min(610.)
                            });
                            mount = panel.show(ui, editor, &mut app, &mut false).1;
                        });
                },
            );
            out.textures_delta.clear();
            let text = out
                .shapes
                .iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(t) = &shape.shape else {
                        return None;
                    };
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    (shape.clip_rect.contains_rect(rect) && bounds.contains_rect(rect))
                        .then(|| (t.galley.job.text.clone(), rect.center()))
                })
                .collect::<HashMap<_, _>>();
            (mount, text)
        };
        for viewport in [vec2(740., 540.), vec2(800., 565.), size] {
            size = viewport;
            for _ in 0..4 {
                labels = render(size, vec![], &mut panel, &mut editor).1;
            }
            for key in [
                "Use as disk set",
                tr!("Сохранить набор", "Save set"),
                "Drive A · 8",
                "Mount first disk",
                "Start set",
                "Mount & run…",
            ] {
                assert!(
                    labels.contains_key(key),
                    "{size:?} missing {key}: {labels:?}"
                );
            }
            if workspace::wide(&ctx) {
                assert!(labels.contains_key("Version") && labels.contains_key("Play on…"));
            }
        }
        assert_eq!(editor.selected, 2);
        assert_eq!(editor.images[2], "/USB1/DEMOS/Demo - side 2.d64");
        let mut click = |key: &str, panel: &mut PaneReview, editor: &mut SetEditor| {
            for _ in 0..3 {
                labels = render(size, vec![], panel, editor).1;
            }
            let pos = labels[key];
            let event = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            assert!(
                render(
                    size,
                    vec![Event::PointerMoved(pos), event(true)],
                    panel,
                    editor
                )
                .0
                .is_none()
            );
            render(size, vec![event(false)], panel, editor).0
        };
        let mount = click("Start set", &mut panel, &mut editor).unwrap();
        assert!(mount.program.is_none() && mount.expected.is_none());
        assert_eq!(mount.image, editor.images[2]);
        assert_eq!(mount.reviewed_set.unwrap()[2], paths[1]);
        panel.review.check = super::super::tests::grouped_review().1.check.take();
        assert!(click("Mount & run…", &mut panel, &mut editor).is_none());
        assert!(!panel.review.editor && panel.review.run);
        assert!(panel.lib.job.is_none() && panel.review.check.is_none());
        let mut checked = super::super::tests::grouped_review()
            .1
            .check
            .take()
            .unwrap();
        checked.preview = Some(Ok(Preview {
            source: MediaSource::Device(editor.images[2].clone()),
            bytes: Arc::from([1, 2, 3]),
            programs: vec![Program {
                slot: 7,
                name: "LOADER".into(),
                size: 32,
            }],
        }));
        panel.review.check = Some(checked);
        panel.review.slot = Some(7);
        let launch = click("Reset & run", &mut panel, &mut editor).unwrap();
        assert_eq!(launch.image, editor.images[2]);
        assert_eq!(launch.program, Some((7, Arc::from([1, 2, 3]))));
    }
}
