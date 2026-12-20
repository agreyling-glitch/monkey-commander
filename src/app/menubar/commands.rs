//! Shared command definitions for the main dropdowns and the keyboard finder.
use super::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (egui::Context, MonkeyCommanderApp) {
        let ctx = egui::Context::default();
        let app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            None,
            Settings::default(),
        );
        (ctx, app)
    }

    #[test]
    fn finder_uses_menu_state_and_current_shortcuts() {
        let (_, app) = setup();
        let mut finder = Finder::default();
        let all = finder.results(&app);
        assert_eq!(
            all.iter().filter(|c| c.action == Action::FindFiles).count(),
            1
        );
        assert!(!all.iter().any(|c| c.action == Action::CommandFinder));
        assert!(
            all.iter()
                .any(|c| c.action == Action::Disconnect && !c.enabled)
        );
        finder.query = "ctrl+shift+p".into();
        assert_eq!(finder.results(&app)[0].action, Action::OpenTerminal);
        finder.menu = Some(Menu::Help);
        assert!(finder.results(&app).is_empty());
        finder.query = "F1".into();
        assert_eq!(finder.results(&app)[0].action, Action::Help);
        finder.menu = Some(Menu::View);
        finder.query = tr!("Сортировка", "Sort").into();
        assert_eq!(
            finder.results(&app).iter().filter(|c| c.is_sort()).count(),
            8
        );
    }

    #[test]
    fn finder_keyboard_selects_an_enabled_command_and_escape_cancels() {
        let (ctx, mut app) = setup();
        let key = |key, modifiers| egui::Event::Key {
            key,
            modifiers,
            physical_key: None,
            pressed: true,
            repeat: false,
        };
        let mut time = 0.;
        let mut frame = |app: &mut MonkeyCommanderApp, events| {
            time += 0.3;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 600.))),
                    ..Default::default()
                },
                |_| {
                    if app.idle() {
                        app.handle_keys(&ctx);
                        for a in std::mem::take(&mut app.actions) {
                            app.run(a, &ctx);
                        }
                    }
                    app.modal_ui(&ctx);
                },
            );
            out.textures_delta.clear();
        };
        frame(&mut app, vec![key(Key::P, Modifiers::CTRL)]);
        frame(&mut app, vec![]);
        assert!(matches!(app.modal, Modal::CommandFinder(_)));
        frame(&mut app, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert!(matches!(&app.modal, Modal::CommandFinder(f) if f.cursor == 1));
        frame(&mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(app.idle() && app.actions.is_empty());
        frame(&mut app, vec![key(Key::P, Modifiers::CTRL)]);
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("Assembly64".into())]);
        frame(&mut app, vec![key(Key::Enter, Modifiers::NONE)]);
        assert!(app.idle());
        assert_eq!(app.actions, vec![Action::Assembly64]);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    File,
    Edit,
    View,
    Go,
    Tools,
    Help,
}

impl Menu {
    pub(super) const ALL: [Self; 6] = [
        Self::File,
        Self::Edit,
        Self::View,
        Self::Go,
        Self::Tools,
        Self::Help,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::File => tr!("Файл", "File"),
            Self::Edit => tr!("Правка", "Edit"),
            Self::View => tr!("Вид", "View"),
            Self::Go => tr!("Переход", "Go"),
            Self::Tools => tr!("Сервис", "Tools"),
            Self::Help => tr!("Справка", "Help"),
        }
    }

    pub(super) fn width(self) -> f32 {
        match self {
            Self::File | Self::Tools => 332.,
            Self::Edit | Self::View => 300.,
            Self::Go | Self::Help => 258.,
        }
    }
}

struct Command {
    menu: Menu,
    group: &'static str,
    label: &'static str,
    icon: Glyph,
    shortcut: String,
    enabled: bool,
    checked: bool,
    action: Action,
}

pub(super) struct CommandList {
    menu: Menu,
    group: &'static str,
    items: Vec<Command>,
}

impl CommandList {
    pub(super) fn new(menu: Menu) -> Self {
        Self {
            menu,
            group: "",
            items: Vec::new(),
        }
    }

    pub(super) fn group(&mut self, title: &'static str) {
        self.group = title;
    }

    pub(super) fn item(
        &mut self,
        icon: Glyph,
        label: &'static str,
        key: &str,
        enabled: bool,
        action: Action,
    ) {
        self.items.push(Command {
            menu: self.menu,
            group: self.group,
            label,
            icon,
            enabled,
            checked: false,
            shortcut: hotkeys::menu_key(&action, key),
            action,
        });
    }

    pub(super) fn check(
        &mut self,
        icon: Glyph,
        label: &'static str,
        key: &str,
        on: bool,
        action: Action,
    ) {
        self.item(icon, label, key, true, action);
        self.items.last_mut().unwrap().checked = on;
    }

    pub(super) fn show(&self, ui: &mut Ui, ascending: bool) -> Option<Action> {
        let mut selected = None;
        for (index, group) in self.items.chunk_by(|a, b| a.group == b.group).enumerate() {
            if index > 0 {
                menu_sep(ui);
            }
            group_heading(ui, group[0].group);
            for entries in group.chunk_by(|a, b| a.is_sort() == b.is_sort()) {
                if entries[0].is_sort() {
                    ui.menu_button(tr!("Сортировка", "Sort"), |ui| {
                        menu_style(ui, 224.);
                        for entry in entries {
                            let icon = entry.checked.then_some(if ascending {
                                Glyph::ArrowUp
                            } else {
                                Glyph::ArrowDown
                            });
                            if menu_item_icon(ui, icon, entry.label, "", true, false).clicked() {
                                selected = Some(entry.action.clone());
                                ui.close();
                            }
                        }
                    });
                } else {
                    for entry in entries {
                        if entry.row(ui, None).clicked() && entry.enabled {
                            selected = Some(entry.action.clone());
                            ui.close();
                        }
                    }
                }
            }
        }
        selected
    }
}

impl Command {
    fn is_sort(&self) -> bool {
        matches!(self.action, Action::SortBy(_))
    }

    fn tint(&self) -> Color32 {
        if !self.enabled {
            return DISABLED();
        }
        match self.action {
            Action::Delete | Action::DeletePermanent => RED,
            Action::GameLibrary | Action::Assembly64 | Action::UpdateHvsc => PURPLE,
            Action::Connect | Action::Disconnect | Action::OpenTerminal => BLUE(),
            _ => match self.menu {
                Menu::File | Menu::Help => BLUE(),
                Menu::Go => ORANGE,
                Menu::Edit | Menu::Tools => TEAL,
                Menu::View => PURPLE,
            },
        }
    }

    // The finder adds the parent menu and a keyboard selection to the same row.
    fn row(&self, ui: &mut Ui, selection: Option<bool>) -> Response {
        MenuLine {
            icon: self.icon,
            label: self.label,
            shortcut: &self.shortcut,
            enabled: self.enabled,
            checked: self.checked,
            danger: matches!(self.action, Action::Delete | Action::DeletePermanent),
            tint: self.tint(),
        }
        .show(ui, selection.map(|active| (self.menu, active)), 30.)
    }
}

pub(in crate::app) fn group_heading(ui: &mut Ui, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(menu_row_width(ui, 0.), 23.), Sense::hover());
    ui.painter().text(
        r.left_center() + vec2(MENU_ICON_X, 0.),
        Align2::LEFT_CENTER,
        title.to_uppercase(),
        semibold(10.5),
        TEXT_SOFT(),
    );
}

pub(in crate::app) fn context_item(
    ui: &mut Ui,
    icon: Glyph,
    label: &str,
    shortcut: &str,
    enabled: bool,
    danger: bool,
) -> Response {
    context_item_sized(ui, icon, label, shortcut, enabled, danger, 30.)
}

pub(in crate::app) fn context_item_sized(
    ui: &mut Ui,
    icon: Glyph,
    label: &str,
    shortcut: &str,
    enabled: bool,
    danger: bool,
    height: f32,
) -> Response {
    context_line(ui, icon, label, shortcut, enabled, danger).show(ui, None, height)
}

pub(in crate::app) fn context_option(
    ui: &mut Ui,
    icon: Glyph,
    label: &str,
    selected: bool,
    enabled: bool,
    shortcut: &str,
) -> Response {
    let mut line = context_line(ui, icon, label, shortcut, enabled, false);
    line.checked = selected;
    let row = line.show(ui, None, 28.);
    row.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, line.enabled, selected, label)
    });
    row
}

fn context_line<'a>(
    ui: &Ui,
    icon: Glyph,
    label: &'a str,
    shortcut: &'a str,
    enabled: bool,
    danger: bool,
) -> MenuLine<'a> {
    let enabled = enabled && ui.is_enabled();
    let tint = match icon {
        _ if !enabled => DISABLED(),
        _ if danger => RED,
        Glyph::Brightness
        | Glyph::Performance
        | Glyph::Microchip
        | Glyph::Star
        | Glyph::Folder
        | Glyph::FolderPlus
        | Glyph::Archive
        | Glyph::Unpack => ORANGE,
        Glyph::PreviousTune
        | Glyph::PlayPause
        | Glyph::NextTune
        | Glyph::FastForward
        | Glyph::StopPlayback
        | Glyph::Copy
        | Glyph::Scissors
        | Glyph::Clipboard
        | Glyph::Check
        | Glyph::Plus
        | Glyph::Minus => TEAL,
        Glyph::Camera
        | Glyph::Video
        | Glyph::Game
        | Glyph::Music
        | Glyph::Image
        | Glyph::Eye
        | Glyph::Code
        | Glyph::Drive
        | Glyph::Resume => PURPLE,
        _ => BLUE(),
    };
    MenuLine {
        icon,
        label,
        shortcut,
        enabled,
        danger,
        tint,
        checked: false,
    }
}

struct MenuLine<'a> {
    icon: Glyph,
    label: &'a str,
    shortcut: &'a str,
    enabled: bool,
    checked: bool,
    danger: bool,
    tint: Color32,
}

impl MenuLine<'_> {
    fn show(&self, ui: &mut Ui, selection: Option<(Menu, bool)>, height: f32) -> Response {
        let finder = selection.is_some();
        let danger = self.danger;
        let fg = if !self.enabled {
            GRAY
        } else if danger {
            RED
        } else {
            TEXT()
        };
        let muted = if self.enabled {
            TEXT_SOFT()
        } else {
            DISABLED()
        };
        let p = ui.painter().clone();
        let label = p.layout_no_wrap(self.label.to_owned(), regular(13.), fg);
        let key = p.layout_no_wrap(self.shortcut.to_owned(), semibold(11.), muted);
        let key_width = if self.shortcut.is_empty() {
            0.
        } else {
            key.size().x + 13.
        };
        let desired = MENU_TEXT_X + label.size().x + 34. + key_width + MENU_PAD_R;
        let width = if finder {
            ui.available_width()
        } else {
            menu_row_width(ui, desired)
        };
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (r, resp) =
            ui.allocate_exact_size(vec2(width, if finder { 36. } else { height }), sense);
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, self.enabled, self.label)
        });
        if !ui.is_rect_visible(r) {
            return resp;
        }
        if self.enabled
            && (resp.hovered() || resp.has_focus() || selection.is_some_and(|(_, active)| active))
        {
            p.rect_filled(r, rad(6.), if danger { DANGER_SOFT() } else { NAV_SEL() });
        }
        let y = r.center().y;
        let icon = Rect::from_center_size(pos2(r.left() + 20., y), vec2(17., 17.));
        icons::glyph(&p, icon, self.icon, self.tint);
        let mut right = r.right() - MENU_PAD_R;
        if self.shortcut == "›" {
            icons::glyph(
                &p,
                Rect::from_center_size(pos2(right - 7., y), vec2(15., 15.)),
                Glyph::ChevronRight,
                muted,
            );
            right -= 22.;
        } else if key_width > 0. {
            let badge = Rect::from_min_size(pos2(right - key_width, y - 10.), vec2(key_width, 19.));
            p.rect_filled(badge.translate(vec2(0., 1.5)), rad(4.), FIELD_BORDER());
            p.rect(
                badge,
                rad(4.),
                INPUT_BG(),
                Stroke::new(1., BORDER()),
                egui::StrokeKind::Inside,
            );
            p.galley(badge.center() - key.size() * 0.5, key, muted);
            right = badge.left() - 10.;
        }
        if let Some((menu, _)) = selection {
            let bounds = p.text(
                pos2(right, y),
                Align2::RIGHT_CENTER,
                menu.title(),
                regular(11.),
                muted,
            );
            right = bounds.left() - 12.;
        }
        if self.checked {
            icons::glyph(
                &p,
                Rect::from_center_size(pos2(right - 8., y), vec2(16., 16.)),
                Glyph::Check,
                BLUE(),
            );
            right -= 22.;
        }
        let left = r.left() + MENU_TEXT_X;
        let clipped = label.size().x > right - left;
        p.with_clip_rect(Rect::from_min_max(
            pos2(left, r.top()),
            pos2(right, r.bottom()),
        ))
        .galley(pos2(left, y - label.size().y * 0.5), label, fg);
        if clipped {
            resp.on_hover_text(self.label)
        } else {
            resp
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct Finder {
    query: String,
    menu: Option<Menu>,
    cursor: usize,
    focused: bool,
}

impl Finder {
    fn results(&self, app: &MonkeyCommanderApp) -> Vec<Command> {
        let query = self.query.trim().to_lowercase();
        let mut results = Vec::new();
        for menu in Menu::ALL {
            if self.menu.is_some_and(|filter| filter != menu) {
                continue;
            }
            for entry in app.menu_commands(menu).items {
                if entry.action == Action::CommandFinder {
                    continue;
                }
                let text = format!(
                    "{} {} {} {} {}",
                    menu.title(),
                    entry.group,
                    if entry.is_sort() {
                        tr!("Сортировка", "Sort")
                    } else {
                        ""
                    },
                    entry.label,
                    entry.shortcut
                )
                .to_lowercase();
                if query.split_whitespace().all(|word| text.contains(word))
                    && !results.iter().any(|c: &Command| c.action == entry.action)
                {
                    results.push(entry);
                }
            }
        }
        if !query.is_empty() {
            results.sort_by_cached_key(|c| {
                let label = c.label.to_lowercase();
                (
                    !c.shortcut
                        .split(" / ")
                        .any(|key| key.eq_ignore_ascii_case(&query)),
                    !label.starts_with(&query),
                    !label.contains(&query),
                )
            });
        }
        results
    }

    pub(in crate::app) fn show(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        esc: bool,
    ) -> bool {
        if esc {
            return false;
        }
        let screen = ctx.content_rect().size();
        let width = (screen.x - 88.).clamp(350., 660.);
        let mut chosen = None;
        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        dialog(ctx, "command-finder", width, |ui| {
            ui.label(RichText::new(tr!("Поиск команд", "Command finder")).font(semibold(18.)));
            ui.add_space(4.);
            let old_menu = self.menu;
            let has_query = !self.query.is_empty();
            let mut clear = false;
            let (field, _) = jb_field(
                ui,
                Id::unique("command-query"),
                &mut self.query,
                tr!(
                    "Название команды или сочетание клавиш…",
                    "Search commands or shortcuts…"
                ),
                Glyph::Search,
                regular(14.),
                &[],
                |ui| {
                    clear = has_query
                        && icon_btn(
                            ui,
                            Glyph::Close,
                            TEXT_SOFT(),
                            tr!("Очистить поиск", "Clear search"),
                        )
                        .clicked();
                },
            );
            if clear {
                self.query.clear();
            }
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.menu, None, tr!("Все", "All"));
                for menu in Menu::ALL {
                    ui.selectable_value(&mut self.menu, Some(menu), menu.title());
                }
            });
            let reset = !self.focused || field.response.changed() || clear || self.menu != old_menu;
            if reset {
                self.cursor = 0;
                self.focused = true;
                field.response.request_focus();
            }
            let results = self.results(app);
            let enabled: Vec<_> = results
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.enabled.then_some(i))
                .collect();
            if !enabled.is_empty() {
                let n = enabled.len();
                self.cursor = (self.cursor + n + usize::from(down) - usize::from(up)) % n;
                if enter {
                    chosen = Some(results[enabled[self.cursor]].action.clone());
                }
            }
            let selected = enabled.get(self.cursor).copied();
            inset_panel(ui, width, (screen.y - 245.).clamp(128., 370.), |ui| {
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt("command-results")
                    .auto_shrink([false, false]);
                if reset {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    if results.is_empty() {
                        ui.weak(tr!("Команды не найдены", "No matching commands"));
                    }
                    for (i, entry) in results.iter().enumerate() {
                        let active = Some(i) == selected;
                        let resp = entry.row(ui, Some(active));
                        if active && (up || down) {
                            resp.scroll_to_me(None);
                        }
                        if entry.enabled && resp.clicked() {
                            chosen = Some(entry.action.clone());
                        }
                    }
                });
            });
            ui.weak(tr!(
                "↑ ↓  Выбрать     Enter  Выполнить     Esc  Закрыть",
                "↑ ↓  Select     Enter  Run     Esc  Close"
            ));
        });
        if let Some(action) = chosen {
            app.actions.push(action);
            return false;
        }
        true
    }
}
