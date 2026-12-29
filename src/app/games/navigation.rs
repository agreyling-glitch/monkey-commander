//! Keyboard navigation follows the filtered title order, while actions apply to
//! the exact version and disk selected in the launch panel.
use super::*;
use egui::{Event, Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    Play,
    Rename,
    Remove,
    Favourite,
    Menu,
}

fn shortcut(key: Key, modifiers: Modifiers) -> Option<Shortcut> {
    match key {
        Key::Enter if modifiers.is_none() => Some(Shortcut::Play),
        Key::F2 if modifiers.is_none() => Some(Shortcut::Rename),
        Key::Delete if modifiers.is_none() => Some(Shortcut::Remove),
        Key::D if modifiers.matches_exact(Modifiers::CTRL) => Some(Shortcut::Favourite),
        Key::F10 if modifiers.matches_exact(Modifiers::SHIFT) => Some(Shortcut::Menu),
        _ => None,
    }
}

fn key_pressed(ui: &Ui) -> bool {
    ui.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, Event::Key { pressed: true, .. }))
    })
}

// The last row of a shelf can be shorter than the others. Down from one of
// its empty columns lands on the last game. Down on the last row stays put.
fn step(pos: usize, key: Key, columns: usize, len: usize) -> usize {
    let last = len - 1;
    match key {
        Key::ArrowLeft => pos.saturating_sub(1),
        Key::ArrowRight => (pos + 1).min(last),
        Key::ArrowUp => pos.checked_sub(columns).unwrap_or(pos),
        Key::ArrowDown if pos / columns < last / columns => (pos + columns).min(last),
        _ => pos,
    }
}

fn reveal(offset: f32, height: f32, top: f32, row_height: f32) -> Option<f32> {
    // Scroll just enough to show the complete row. Anchor a very large cover
    // at the top if the library window is shorter than a single row.
    let bottom_limit = top - (height - row_height).max(0.);
    let y = offset.clamp(bottom_limit.max(0.), top);
    (y != offset).then_some(y)
}

impl Library {
    pub(super) fn games_scroll_key(&self) -> (&'static str, bool, usize, &str, usize) {
        (
            "games",
            self.db.inspector,
            self.filter,
            &self.query,
            self.sort,
        )
    }

    fn accepts_library_keys(&self, ui: &Ui) -> bool {
        self.visible
            && !self.frozen
            && !self.reviewing
            && !self.settings_open
            && self.source_manager.is_none()
            && self.usb.is_none()
            && self.game_dialog.is_none()
            && !self.entry_actions.busy()
            && !self.viewer.active()
            && !self.states.confirming()
            && ui.is_enabled()
            && ui.is_visible()
            && ui.input(|i| i.focused && i.viewport().minimized != Some(true))
            && !crate::tray::window_hidden()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.memory(|m| m.top_modal_layer().is_none())
    }

    // Run before drawing the toolbar. Enter can dismiss a popup or surrender
    // focus in the search field during the same frame. It must never also play
    // the game underneath it.
    pub(super) fn focus_search(&self, ui: &Ui) {
        if !key_pressed(ui) {
            return;
        }
        let ctx = ui.ctx();
        let search = Id::unique("game-search");
        let available = self.accepts_library_keys(ui);
        let find = ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(e,
                    Event::Key { key: Key::F, modifiers, pressed: true, repeat: false, .. }
                        if modifiers.matches_exact(Modifiers::CTRL)
                )
            })
        });
        if !available || find || ctx.egui_wants_keyboard_input() {
            let frame = ctx.cumulative_frame_nr();
            ctx.data_mut(|d| d.insert_temp(search.with("blocked-frame"), frame));
        }
        if available && find && ui.memory(|m| m.focused().is_none_or(|id| id == search)) {
            ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F));
            ui.memory_mut(|m| m.request_focus(search));
            let mut state = egui::TextEdit::load_state(ctx, search).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&self.query)));
            state.store(ctx, search);
        }
    }

    pub(super) fn shortcuts_allowed(&self, ui: &Ui) -> bool {
        let ctx = ui.ctx();
        let blocked = Id::unique("game-search").with("blocked-frame");
        self.accepts_library_keys(ui)
            && !ctx.egui_wants_keyboard_input()
            && ctx.data(|d| d.get_temp::<u64>(blocked)) != Some(ctx.cumulative_frame_nr())
    }

    pub(super) fn navigate_games(
        &mut self,
        ui: &Ui,
        ids: &[usize],
        columns: usize,
        row_height: f32,
    ) -> (Option<Shortcut>, Option<f32>) {
        if ids.is_empty()
            || columns == 0
            || self.filter == CONTINUE
            || !key_pressed(ui)
            || !self.shortcuts_allowed(ui)
        {
            return (None, None);
        }
        let Some(&owner) = self.index.owner.get(self.selected) else {
            return (None, None);
        };
        let Some(current) = ids.iter().position(|&i| self.index.owner[i] == owner) else {
            return (None, None);
        };
        let mut pos = current;
        let mut action = None;
        let mut moved = false;
        ui.input_mut(|i| {
            i.events.retain(|e| {
                let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } = *e
                else {
                    return true;
                };
                if modifiers.is_none()
                    && matches!(
                        key,
                        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                    )
                {
                    if action.is_none() {
                        pos = step(pos, key, columns, ids.len());
                        moved = true;
                    }
                } else if let Some(command) = shortcut(key, modifiers) {
                    // A held Enter, Delete or Ctrl+D must act just once.
                    if !repeat && action.is_none() {
                        action = Some(command);
                    }
                } else {
                    return true;
                }
                false
            });
        });
        if pos != current {
            self.selected = ids[pos];
            self.disk = 0;
            self.tab = 0;
        }
        if (self.job.is_some() || self.states.busy())
            && matches!(
                action,
                Some(Shortcut::Play | Shortcut::Rename | Shortcut::Remove)
            )
        {
            action = None;
        }
        if !moved && action.is_none() {
            return (None, None);
        }
        // The selected card may be entirely outside show_rows' virtualized
        // range. Read the same scroll state as ScrollArea::id_salt, then set
        // its offset *before* the range is built, including for Shift+F10.
        let id = ui.make_persistent_id(egui::IdSalt::new(self.games_scroll_key()));
        let offset =
            egui::scroll_area::State::load(ui.ctx(), id).map_or(0., |s| s.clamped_offset().y);
        let top = (pos / columns) as f32 * (row_height + ui.spacing().item_spacing.y);
        (
            action,
            reveal(offset, ui.available_height(), top, row_height),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let mut lib = Library::default();
        lib.visible = true;
        for path in ["A.crt", "B.crt", "C.crt", "D.crt", "E.crt", "A.d64"] {
            lib.db.games.push(Game {
                title: path[..1].to_owned(),
                files: vec![path.into()],
                ..Default::default()
            });
        }
        lib.rebuild();
        lib
    }

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            modifiers,
            pressed: true,
            repeat: false,
        }
    }

    fn frame(ctx: &egui::Context, lib: &mut Library, events: Vec<Event>) -> Option<Shortcut> {
        let mut result = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                lib.focus_search(ui);
                ui.add(egui::TextEdit::singleline(&mut lib.query).id(Id::unique("game-search")));
                // The filter hides C and the selection order differs from the catalogue.
                result = lib.navigate_games(ui, &[4, 0, 3, 1], 2, 42.).0;
            },
        );
        output.textures_delta.clear();
        result
    }

    #[test]
    fn actions_use_the_selected_copy_and_arrows_follow_the_filtered_titles() {
        let ctx = egui::Context::default();
        let mut lib = library();
        lib.selected = 5;
        lib.tab = 1;
        for (key, modifiers, expected) in [
            (Key::Enter, Modifiers::NONE, Shortcut::Play),
            (Key::F2, Modifiers::NONE, Shortcut::Rename),
            (Key::D, Modifiers::CTRL, Shortcut::Favourite),
            (Key::Delete, Modifiers::NONE, Shortcut::Remove),
            (Key::F10, Modifiers::SHIFT, Shortcut::Menu),
        ] {
            assert_eq!(
                frame(&ctx, &mut lib, vec![press(key, modifiers)]),
                Some(expected)
            );
            assert_eq!((lib.selected, lib.tab), (5, 1));
        }
        frame(&ctx, &mut lib, vec![press(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!((lib.selected, lib.tab), (1, 0));
        frame(&ctx, &mut lib, vec![press(Key::ArrowLeft, Modifiers::NONE)]);
        assert_eq!(lib.selected, 3);
        assert_eq!(step(3, Key::ArrowDown, 4, 6), 5);
        assert_eq!(step(4, Key::ArrowDown, 4, 6), 4);
        assert_eq!(step(4, Key::ArrowUp, 1, 6), 3);
    }

    #[test]
    fn search_selects_previous_query_and_enter_never_plays_on_blur() {
        let ctx = egui::Context::default();
        let mut lib = library();
        lib.query = "Café".into();
        frame(&ctx, &mut lib, vec![press(Key::F, Modifiers::CTRL)]);
        assert!(ctx.memory(|m| m.has_focus(Id::unique("game-search"))));
        frame(&ctx, &mut lib, vec![Event::Text("A".into())]);
        assert_eq!(lib.query, "A");
        assert_eq!(
            frame(&ctx, &mut lib, vec![press(Key::Enter, Modifiers::NONE)]),
            None
        );
        assert!(!ctx.egui_wants_keyboard_input());
    }

    #[test]
    fn shortcuts_are_exact_and_blocked_when_another_view_is_active() {
        let mut lib = library();
        for (key, modifiers) in [
            (Key::Delete, Modifiers::SHIFT),
            (Key::D, Modifiers::CTRL | Modifiers::SHIFT),
            (Key::F10, Modifiers::NONE),
        ] {
            assert_eq!(shortcut(key, modifiers), None);
        }
        for state in 0..3 {
            lib.visible = state != 0;
            lib.frozen = state == 1;
            lib.settings_open = state == 2;
            let event = press(Key::Delete, Modifiers::NONE);
            assert_eq!(
                frame(&egui::Context::default(), &mut lib, vec![event]),
                None
            );
        }
    }

    #[test]
    fn scrolling_only_moves_for_rows_outside_the_viewport() {
        assert_eq!(reveal(90., 200., 100., 70.), None);
        assert_eq!(reveal(90., 200., 230., 70.), Some(100.));
        assert_eq!(reveal(90., 200., 25., 70.), Some(25.));
        assert_eq!(reveal(90., 50., 230., 70.), Some(230.));
    }
}
