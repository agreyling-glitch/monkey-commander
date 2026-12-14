//! Application menu bar (Файл, Правка, Вид, Переход, Сервис, Справка) that lists every
//! command with its shortcut, and the «О программе» dialog.

use monkey_commander_domain::{tr, trf};
use super::*;

const BAR_H: f32 = 30.0;

/// What the menu bar asked for that is not a plain [`Action`].
#[derive(Default)]
struct BarOut {
    actions: Vec<Action>,
    sort: Option<SortKey>,
    toggle_regex: bool,
    toggle_case: bool,
}

impl BarOut {
    /// A menu row that runs `a` and closes the menu.
    fn item(&mut self, ui: &mut Ui, g: Option<Glyph>, text: &str, key: &str, enabled: bool, a: Action) {
        self.item_ex(ui, g, text, key, enabled, false, a);
    }

    fn item_ex(&mut self, ui: &mut Ui, g: Option<Glyph>, text: &str, key: &str, enabled: bool, danger: bool, a: Action) {
        let key = super::hotkeys::menu_key(&a, key);
        if menu_item_icon(ui, g, text, &key, enabled, danger).clicked() {
            self.actions.push(a);
            ui.close();
        }
    }

    /// A menu row with a check mark in the icon column while `on`.
    fn check(&mut self, ui: &mut Ui, text: &str, key: &str, on: bool, a: Action) {
        self.item(ui, on.then_some(Glyph::Check), text, key, true, a);
    }
}

/// One top-level entry of the bar with its drop-down.
pub(super) fn top_menu(ui: &mut Ui, title: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    dropdown(ui, title, None, width, Default::default(), add);
}

/// Keep settings menus open for repeated adjustments.
pub(super) fn settings_menu(ui: &mut Ui, icon: Option<Glyph>, title: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    dropdown(ui, title, icon, width, egui::PopupCloseBehavior::CloseOnClickOutside, add);
}

pub(super) fn action_menu(ui: &mut Ui, icon: Option<Glyph>, title: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    dropdown(ui, title, icon, width, Default::default(), add);
}

fn dropdown(ui: &mut Ui, title: &str, icon: Option<Glyph>, width: f32, close: egui::PopupCloseBehavior, add: impl FnOnce(&mut Ui)) {
    let config = egui::containers::menu::MenuConfig::default().close_behavior(close);
    let title = RichText::new(title).font(regular(13.5)).color(TEXT());
    let button = if icon.is_some() {
        let space = egui::Atom::custom(egui::IdSalt::new("menu-icon"), vec2(18., 16.));
        egui::containers::menu::MenuButton::new((space, title))
    } else {
        egui::containers::menu::MenuButton::new(title)
    };
    let (response, popup) = button.config(config).ui(ui, |ui| {
        menu_style(ui, width);
        menu_scroll(ui, add);
    });
    if let Some(icon) = icon {
        let x = response.rect.left() + ui.spacing().button_padding.x + 8.;
        let rect = Rect::from_center_size(pos2(x, response.rect.center().y), vec2(16., 16.));
        let active = response.hovered() || response.has_focus() || popup.is_some();
        icons::glyph(ui.painter(), rect, icon, if active { BLUE() } else { TEXT_SOFT() });
    }
}

/// Shared chrome for the main and Live screen menu bars.
pub(super) fn bar(ui: &mut Ui, id: &'static str, menus: impl FnOnce(&mut Ui)) {
    // Whole physical pixels: at 125 % a 30 pt bar ends mid-pixel, and the dark window
    // background shows through the half-covered row as a grey line under the menu.
    let ppp = ui.ctx().pixels_per_point();
    let bar_h = (BAR_H * ppp).round() / ppp;
    egui::Panel::top(id)
        .exact_size(bar_h)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(CARD()).inner_margin(Margin::symmetric(10, 0)))
        .show(ui, |ui| {
            // one physical pixel in the usual border colour along the bottom edge
            let r = ui.max_rect().expand2(vec2(10.0, 0.0));
            let px = 1.0 / ppp;
            ui.painter().hline(r.x_range(), r.bottom() - px / 2.0, Stroke::new(px, BORDER()));
            ui.horizontal_centered(|ui| {
                let s = ui.style_mut();
                s.spacing.item_spacing.x = 2.0;
                s.spacing.button_padding = vec2(10.0, 4.0);
                let w = &mut s.visuals.widgets;
                for wv in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                    wv.corner_radius = CornerRadius::same(rad_u8(6));
                    wv.bg_stroke = Stroke::NONE;
                    wv.expansion = 0.0;
                }
                w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                w.hovered.weak_bg_fill = HOVER();
                w.active.weak_bg_fill = BLUE_SOFT();
                w.open.weak_bg_fill = BLUE_SOFT();

                // egui switches between open menus on hover only inside a MenuBar;
                // the empty style modifier keeps the bar look set up above.
                egui::MenuBar::new().style(egui::style::StyleModifier::default()).ui(ui, menus);
            });
        });
}

#[cfg(windows)]
pub(super) enum UpdateEvent {
    Downloading(String),
    SetupOpened,
    Finished,
}

impl MonkeyCommanderApp {
    #[cfg(windows)]
    fn check_for_update(&mut self) {
        use std::io::{BufRead, BufReader};
        use std::process::Stdio;

        if self.update_check.is_some() {
            return;
        }
        let started = crate::windows_script::command(include_str!("../../installer/check-update.ps1"))
            .and_then(|mut command| command
                .env("MC_VERSION", env!("CARGO_PKG_VERSION"))
                .env("MC_ARCH", if cfg!(target_arch = "x86_64") { "x64" } else { std::env::consts::ARCH })
                .env("MC_PARENT_PID", std::process::id().to_string())
                .stdout(Stdio::piped())
                .spawn());
        match started {
            Ok(mut child) => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.update_check = Some(rx);
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let output = child.stdout.take().expect("updater stdout is piped");
                    for line in BufReader::new(output).lines().map_while(Result::ok) {
                        let event = if let Some(version) = line.strip_prefix("downloading ") {
                            UpdateEvent::Downloading(version.to_owned())
                        } else if line == "setup-opened" {
                            UpdateEvent::SetupOpened
                        } else {
                            continue;
                        };
                        if tx.send(event).is_err() { break; }
                        ctx.request_repaint();
                    }
                    let _ = child.wait();
                    let _ = tx.send(UpdateEvent::Finished);
                    ctx.request_repaint();
                });
                self.toast(tr!("Проверка обновлений…", "Checking for updates…"), false);
            }
            Err(err) => self.toast(err.to_string(), true),
        }
    }

    #[cfg(windows)]
    pub(super) fn poll_update(&mut self, ctx: &egui::Context) {
        while let Some(event) = self.update_check.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match event {
                UpdateEvent::Downloading(version) => self.toast(
                    trf!("Загрузка версии {version}…", "Downloading version {version}…"), false),
                UpdateEvent::SetupOpened => self.run(Action::Quit, ctx),
                UpdateEvent::Finished => self.update_check = None,
            }
        }
    }

    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        #[cfg(windows)]
        let update_enabled = self.update_check.is_none();
        #[cfg(not(windows))]
        let update_enabled = true;
        let (has_cur, has_targets, marked, is_pc, can_back, can_fwd, can_up, tabs, sort, asc, sizing) = {
            let p = self.ap_ref();
            let cur = p.current().is_some_and(|e| !e.is_parent);
            (
                cur,
                !p.targets().is_empty(),
                !p.marked.is_empty(),
                p.is_pc(),
                !p.back.is_empty(),
                !p.forward.is_empty(),
                parent_of(&p.path).is_some(),
                self.sides[self.active].tabs.len(),
                p.sort,
                p.asc,
                !p.folder_sizes.pending.is_empty(),
            )
        };
        let has_undo = self.undo.is_some();
        let browsing_shares = is_smb_server(&self.ap_ref().path);
        let folder_actions = !is_pc && !browsing_shares;
        let on_server = remote::site_for(&self.ap_ref().path).is_some() && !monkey_commander_domain::remote::is_device(&self.ap_ref().path);
        let on_sftp = super::remote::is_sftp(&self.ap_ref().path);
        let (dual, hidden, queue_open) = (self.settings.dual, self.settings.show_hidden, self.queue_open);
        let thumbnails = self.ap_ref().thumbnails;
        let quick_view = self.quick_view.is_some();
        let (regex, case) = (self.settings.regex, self.settings.case_sensitive);
        let mut out = BarOut::default();

        bar(ui, "menubar", |ui| {
            top_menu(ui, tr!("Файл", "File"), 300.0, |ui| {
                out.item(ui, Some(Glyph::Folder), tr!("Открыть", "Open"), "Enter", has_cur, Action::Open);
                out.item(ui, Some(Glyph::Eye), tr!("Просмотр", "View"), "F3", has_cur, Action::View);
                out.item(ui, Some(Glyph::Pencil), tr!("Правка во внешнем редакторе", "Edit in external editor"), "F4", has_cur, Action::Edit);
                out.item(ui, None, tr!("Правка во встроенном редакторе", "Edit in built-in editor"), "Shift+F4", has_cur, Action::EditBuiltin);
                menu_sep(ui);
                out.item(ui, Some(Glyph::FolderPlus), tr!("Новая папка", "New folder"), "F7", folder_actions, Action::MkDir);
                out.item(ui, Some(Glyph::Document), tr!("Новый файл", "New file"), "F9", folder_actions, Action::NewFile);
                out.item(ui, Some(Glyph::Drive), tr!("Создать пустой D64…", "Create blank D64…"), "", self.can_create_blank_d64(), Action::CreateBlankD64);
                out.item(ui, Some(Glyph::Game), tr!("Создать том Tapecart…", "Create Tapecart volume…"), "", self.can_create_blank_d64(), Action::CreateBlankTapecart);
                menu_sep(ui);
                out.item(ui, None, tr!("Переименовать", "Rename"), "F2", has_cur, Action::Rename);
                out.item(ui, None, tr!("Групповое переименование…", "Multi-rename…"), "Ctrl+M", has_targets, Action::MultiRename);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Copy), tr!("Копировать в другую панель…", "Copy to other pane…"), "F5", has_targets, Action::Copy);
                out.item(ui, Some(Glyph::ArrowRight), tr!("Переместить в другую панель…", "Move to other pane…"), "F6", has_targets, Action::Move);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Archive), tr!("Создать ZIP-архив…", "Create ZIP archive…"), "Alt+F5", has_targets, Action::Pack(ArchiveFormat::Zip));
                out.item(ui, Some(Glyph::Image), tr!("Конвертировать изображения…", "Convert images…"), "Ctrl+Shift+E", has_targets, Action::ConvertImages);
                out.item(ui, Some(Glyph::Unpack), tr!("Распаковать архив…", "Extract archive…"), "Alt+F6", has_targets, Action::Unzip);
                menu_sep(ui);
                out.item_ex(ui, Some(Glyph::Trash), tr!("Удалить в корзину", "Move to Recycle Bin"), "F8 / Del", has_targets, true, Action::Delete);
                out.item_ex(ui, None, tr!("Удалить навсегда", "Delete permanently"), "Shift+Del", has_targets, true, Action::DeletePermanent);
                menu_sep(ui);
                out.item(ui, None, tr!("Открыть в Проводнике", "Open in Explorer"), "", !is_pc, Action::OpenInExplorer);
                if cfg!(windows) {
                    out.item(ui, Some(Glyph::Info), tr!("Свойства", "Properties"), "Ctrl+Alt+Enter", has_cur || !is_pc, Action::Properties);
                }
                menu_sep(ui);
                out.item(ui, Some(Glyph::Close), tr!("Выход", "Exit"), "F10", true, Action::Quit);
            });

            top_menu(ui, tr!("Правка", "Edit"), 260.0, |ui| {
                out.item(ui, None, tr!("Отменить", "Undo"), "Ctrl+Z", has_undo, Action::UndoDelete);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Copy), tr!("Копировать", "Copy"), "Ctrl+C", has_targets, Action::ClipboardCopy);
                out.item(ui, Some(Glyph::Scissors), tr!("Вырезать", "Cut"), "Ctrl+X", has_targets, Action::ClipboardCut);
                out.item(ui, Some(Glyph::Clipboard), tr!("Вставить", "Paste"), "Ctrl+V", folder_actions, Action::ClipboardPaste);
                menu_sep(ui);
                out.item(ui, None, tr!("Отметить", "Mark"), "Space", has_cur, Action::Mark);
                out.item(ui, None, tr!("Отметить и вниз", "Mark and move down"), "Insert", has_cur, Action::MarkMove);
                out.item(ui, Some(Glyph::Check), tr!("Выделить всё", "Select all"), "Ctrl+A", true, Action::MarkAll);
                out.item(ui, Some(Glyph::Minus), tr!("Снять выделение", "Clear selection"), "Esc", marked, Action::ClearMarks);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Check), tr!("Выделить по маске…", "Select by mask…"), "Ctrl+S", true, Action::SelectMask);
                out.item(ui, Some(Glyph::Minus), tr!("Снять выделение по маске…", "Deselect by mask…"), "Ctrl+Shift+S", true, Action::UnselectMask);
                out.item(ui, None, tr!("Инвертировать выделение", "Invert selection"), "Ctrl+Shift+I", true, Action::InvertSelection);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Search), tr!("Поиск по имени…", "Search by name…"), "Ctrl+F", true, Action::FocusSearch);
                if menu_item_icon(ui, case.then_some(Glyph::Check), tr!("Учитывать регистр", "Match case"), "", true, false).clicked() {
                    out.toggle_case = true;
                    ui.close();
                }
                if menu_item_icon(ui, regex.then_some(Glyph::Check), tr!("Регулярные выражения", "Regular expressions"), "Alt+R", true, false).clicked() {
                    out.toggle_regex = true;
                    ui.close();
                }
                out.item(ui, Some(Glyph::Search), tr!("Найти файлы…", "Find files…"), "Alt+F7", !browsing_shares, Action::FindFiles);
            });

            top_menu(ui, tr!("Вид", "View"), 270.0, |ui| {
                out.check(ui, tr!("Две панели", "Two panes"), "F12", dual, Action::ToggleDual);
                out.check(ui, tr!("Миниатюры", "Thumbnail View"), "Ctrl+Shift+T", thumbnails, Action::ThumbnailView);
                out.check(ui, tr!("Быстрый просмотр", "Quick view"), "Ctrl+Q", quick_view, Action::QuickView);
                out.check(ui, tr!("Скрытые файлы", "Hidden files"), "F11", hidden, Action::ToggleHidden);
                out.check(ui, tr!("Очередь операций", "Operation queue"), "Ctrl+J", queue_open, Action::ToggleQueue);
                menu_sep(ui);
                ui.menu_button(RichText::new(tr!("Сортировка", "Sort")).color(TEXT()), |ui| {
                    menu_style(ui, 210.0);
                    for (label, key) in [
                        (tr!("По имени", "By name"), SortKey::Name),
                        (tr!("По дате изменения", "By date modified"), SortKey::Modified),
                        (tr!("По размеру", "By size"), SortKey::Size),
                        (tr!("По типу", "By type"), SortKey::Type),
                        (tr!("По дате создания", "By date created"), SortKey::Created),
                        (tr!("По дате доступа", "By date accessed"), SortKey::Accessed),
                        (tr!("По расширению", "By extension"), SortKey::Extension),
                        (tr!("По атрибутам", "By attributes"), SortKey::Attributes),
                    ] {
                        let on = sort == key;
                        let arrow = if on { if asc { "  ↑" } else { "  ↓" } } else { "" };
                        if menu_item_icon(ui, on.then_some(Glyph::Check), &format!("{label}{arrow}"), "", true, false).clicked() {
                            out.sort = Some(key);
                            ui.close();
                        }
                    }
                });
                menu_sep(ui);
                out.item(ui, Some(Glyph::Drive), tr!("Размер выбранных папок", "Size of selected folders"), "Alt+Enter", folder_actions, Action::CalculateSizes);
                out.item(ui, None, tr!("Размеры всех папок", "Sizes of all folders"), "", folder_actions, Action::CalculateAllSizes);
                out.item(ui, None, tr!("Отменить расчёт размеров", "Cancel size calculation"), "", sizing, Action::CancelSizes);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Refresh), tr!("Обновить", "Refresh"), "Ctrl+R", true, Action::Refresh);
            });

            top_menu(ui, tr!("Переход", "Go"), 250.0, |ui| {
                out.item(ui, Some(Glyph::ArrowLeft), tr!("Назад", "Back"), "Alt+←", can_back, Action::Back);
                out.item(ui, Some(Glyph::ArrowRight), tr!("Вперёд", "Forward"), "Alt+→", can_fwd, Action::Forward);
                out.item(ui, Some(Glyph::ArrowUp), tr!("Папка выше", "Parent folder"), "Backspace", can_up, Action::GoUp);
                out.item(ui, Some(Glyph::Pencil), tr!("Ввести путь", "Enter path"), "Ctrl+L", true, Action::EditPath);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Columns), tr!("Другая панель", "Other pane"), "Tab", dual, Action::SwitchPanel);
                out.item(ui, Some(Glyph::Plus), tr!("Новая вкладка", "New tab"), "Ctrl+T", true, Action::NewTab);
                out.item(ui, Some(Glyph::Close), tr!("Закрыть вкладку", "Close tab"), "Ctrl+W", tabs > 1, Action::CloseTab);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Star), tr!("Добавить в избранное", "Add to favorites"), "Ctrl+D", true, Action::AddFavorite);
            });

            top_menu(ui, tr!("Сервис", "Tools"), 280.0, |ui| {
                out.item(ui, Some(Glyph::Cloud), tr!("Подключение к серверу…", "Connect to a server…"), "Ctrl+K", true, Action::Connect);
                out.item(ui, None, tr!("Отключиться от сервера", "Disconnect from server"), "", on_server, Action::Disconnect);
                out.item(ui, Some(Glyph::Drive), "C64 Ultimate…", "", true, Action::Ultimate(None));
                let panel = self.ap_ref();
                if is_remote(&panel.path) && self.on_ultimate_site(&panel.path) {
                    let images = selected_disk_set(&panel.path, &panel.all, &panel.marked);
                    out.item(ui, Some(Glyph::Drive), tr!("Создать набор дисков…", "Create disk set…"), "",
                        images.is_some(), Action::UltimateDiskSet(images.unwrap_or_default()));
                }
                menu_sep(ui);
                if on_sftp {
                    out.item(ui, Some(Glyph::Terminal), tr!("SSH-терминал (PuTTY / ssh)", "SSH terminal (PuTTY / ssh)"), "Ctrl+Shift+P", true, Action::OpenTerminal);
                } else {
                    out.item(ui, None, tr!("Открыть PowerShell / Terminal", "Open PowerShell / Terminal"), "Ctrl+Shift+P", folder_actions && !on_server, Action::OpenTerminal);
                }
                menu_sep(ui);
                out.item(ui, Some(Glyph::Search), tr!("Найти файлы…", "Find files…"), "Alt+F7", !browsing_shares, Action::FindFiles);
                out.item(ui, Some(Glyph::Copy), tr!("Найти дубликаты фото и видео…", "Find duplicate photos and videos…"), "", true, Action::FindDuplicates);
                out.item(ui, Some(Glyph::Download), tr!("Очередь операций", "Operation queue"), "Ctrl+J", true, Action::ToggleQueue);
                menu_sep(ui);
                out.item(ui, Some(Glyph::Gear), tr!("Настройки…", "Settings…"), "", true, Action::Settings);
            });

            top_menu(ui, tr!("Справка", "Help"), 230.0, |ui| {
                out.item(ui, Some(Glyph::Question), tr!("Горячие клавиши", "Keyboard shortcuts"), "F1", true, Action::Help);
                menu_sep(ui);
                if menu_item_icon(ui, Some(Glyph::Refresh), tr!("Проверить обновления…", "Check for updates…"), "", update_enabled, false).clicked() {
                    #[cfg(windows)]
                    self.check_for_update();
                    #[cfg(not(windows))]
                    ui.ctx().open_url(egui::OpenUrl::new_tab(concat!(
                        "https://commander.monkeytactics.com/?installed=", env!("CARGO_PKG_VERSION"), "#download"
                    )));
                    ui.close();
                }
                out.item(ui, Some(Glyph::Book), tr!("История изменений", "Changelog"), "", true, Action::Changelog);
                out.item(ui, Some(Glyph::AboutMonkey), tr!("О программе Monkey Commander", "About Monkey Commander"), "", true, Action::About);
            });
        });

        if let Some(key) = out.sort {
            self.ap().set_sort(key);
        }
        if out.toggle_regex || out.toggle_case {
            if out.toggle_regex {
                self.settings.regex = !self.settings.regex;
            }
            if out.toggle_case {
                self.settings.case_sensitive = !self.settings.case_sensitive;
            }
            self.sync_settings();
            self.save_settings();
        }
        self.actions.extend(out.actions);
    }

    pub(super) fn changelog_ui(&self, ctx: &egui::Context, mut close: bool) -> bool {
        let screen = ctx.content_rect();
        let width = (screen.width() - 48.0).clamp(240.0, 760.0);
        dialog(ctx, "changelog", width, |ui| {
            dialog_header(ui, Glyph::Book, BLUE(), tr!("История изменений", "Changelog"), None);
            egui::ScrollArea::vertical().id_salt("changelog-notes")
                .max_height((screen.height() - 180.0).clamp(96.0, 640.0)).show(ui, |ui| {
                    for line in include_str!("../../CHANGELOG.md").lines().skip_while(|line| !line.starts_with("## ")) {
                        if let Some(version) = line.strip_prefix("## ") {
                            ui.add_space(8.0);
                            ui.heading(version.replace(['[', ']'], ""));
                        } else if let Some(section) = line.strip_prefix("### ") {
                            ui.strong(section);
                        } else if let Some(note) = line.strip_prefix("- ") {
                            let note = note.replace("**", "").replace('`', "");
                            let (body, source) = note.split_once(" [").unwrap_or((&note, ""));
                            ui.horizontal_top(|ui| {
                                ui.label("•");
                                ui.vertical(|ui| {
                                    ui.add(egui::Label::new(body).wrap());
                                    if let Some((title, url)) = source.trim_end_matches(')').split_once("](") {
                                        ui.hyperlink_to(title, url);
                                    }
                                });
                            });
                        } else if !line.is_empty() {
                            ui.separator();
                            ui.label(line);
                        }
                    }
                });
            buttons_row(ui, |ui| {
                if btn(ui, tr!("Закрыть", "Close"), BLUE(), Color32::WHITE).clicked() { close = true; }
            });
        });
        !close
    }

    pub(super) fn about_ui(&mut self, ctx: &egui::Context, dismiss: bool) -> bool {
        let screen = ctx.content_rect().size();
        let width = (screen.x - 24.0).clamp(1.0, 774.0);
        let height = (screen.y - 24.0).clamp(1.0, 460.0);
        let logo = self.logo.as_ref().map(|t| t.id());
        let description = tr!(
            "Двухпанельный файловый менеджер для Windows с вкладками и фоновой передачей файлов. Просматривайте образы дисков C64, меняйте диски на C64 Ultimate, смотрите и слушайте трансляцию с него и управляйте им с ПК.",
            "A dual-pane file manager for Windows with tabs and background transfers. Browse C64 disk images, swap disks on your C64 Ultimate, and watch, hear, and control it live from your PC."
        );
        let closed = flat_dialog(ctx, "about", width, |ui| {
            let (page, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let compact = width < 640.0 || height < 440.0;
            let (cover, notes) = if compact {
                page.split_top_bottom_at_y(page.top() + 74.0)
            } else {
                page.split_left_right_at_x(page.left() + 282.0)
            };
            about_cover(ui, cover, logo, compact, description);

            let body = notes.shrink2(vec2(22.0, 16.0));
            let (body, footer) = body.split_top_bottom_at_y(body.bottom() - 40.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                egui::ScrollArea::vertical().id_salt("about-highlights").auto_shrink([false, false]).show(ui, |ui| {
                    if compact {
                        ui.add(egui::Label::new(RichText::new(description).size(13.0).color(TEXT())).wrap());
                        ui.add_space(12.0);
                    }
                    fork_highlights(ui);
                });
            });
            ui.painter().hline(footer.x_range(), footer.top(), Stroke::new(1.0, BORDER()));
            ui.scope_builder(egui::UiBuilder::new().max_rect(footer).layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.label(RichText::new("Rust  /  egui").size(12.0).color(TEXT_SOFT()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    btn(ui, tr!("Закрыть", "Close"), BLUE(), on_accent(BLUE())).clicked()
                }).inner
            }).inner
        });
        !(dismiss || closed)
    }
}

const COVER_INK: Color32 = Color32::from_rgb(24, 38, 53);
const COVER_AMBER: Color32 = Color32::from_rgb(255, 192, 93);
const COVER_PAPER: Color32 = Color32::from_rgb(246, 242, 228);

fn about_cover(ui: &mut Ui, r: Rect, logo: Option<egui::TextureId>, compact: bool, description: &str) {
    let p = ui.painter_at(r);
    let radius = rad_u8(FLAT_R as u8);
    let corners = CornerRadius { nw: radius, ne: if compact { radius } else { 0 },
        sw: if compact { 0 } else { radius }, se: 0 };
    p.rect_filled(r, corners, COVER_INK);
    let version = trf!("Версия {}", "Version {}", env!("CARGO_PKG_VERSION"));
    if compact {
        let mark = Rect::from_min_size(r.min + vec2(12.0, 10.0), vec2(52.0, 52.0));
        if let Some(id) = logo { p.image(id, mark, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(r.min + vec2(72.0, 9.0), r.max - vec2(40.0, 0.0))), |ui| {
            ui.label(RichText::new("Monkey Commander").font(semibold(19.0)).color(COVER_PAPER));
            ui.label(RichText::new(format!("{version}  /  Windows")).size(12.0).color(COVER_AMBER));
        });
        return;
    }

    // A file jacket in the colors of the app icon, with the mascot on its face.
    let inset = r.shrink2(vec2(23.0, 20.0));
    let art = Rect::from_min_size(inset.min, vec2(inset.width(), r.height() * 0.30));
    let grid = Stroke::new(1.0, Color32::from_rgb(48, 66, 80));
    for i in 1..=(art.width() / 16.0) as usize {
        p.vline(art.left() + i as f32 * 16.0, art.y_range(), grid);
    }
    for i in 1..=(art.height() / 16.0) as usize {
        p.hline(art.x_range(), art.top() + i as f32 * 16.0, grid);
    }
    let h = art.height() * 0.70;
    let folder = Rect::from_center_size(art.center(), vec2(h * 1.44, h));
    p.rect_filled(folder, 6, Color32::from_rgb(178, 110, 52));
    p.rect_filled(Rect::from_min_size(folder.min - vec2(0.0, 7.0), vec2(h * 0.57, 16.0)), 4, Color32::from_rgb(178, 110, 52));
    let front = folder.translate(vec2(0.0, 7.0));
    p.rect_filled(front, 6, COVER_AMBER);
    if let Some(id) = logo {
        p.image(id, Rect::from_center_size(front.center(), vec2(h, h) * 0.85),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let text = Rect::from_min_max(pos2(inset.left(), art.bottom() + 13.0), inset.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(RichText::new("Monkey\nCommander").font(semibold(29.0)).color(COVER_PAPER));
        ui.add_space(8.0);
        ui.add(egui::Label::new(RichText::new(description).size(13.0).color(COVER_PAPER)).wrap());
    });
    p.hline(inset.x_range(), inset.bottom() - 27.0, grid);
    p.text(inset.left_bottom(), Align2::LEFT_BOTTOM, version, semibold(13.0), COVER_AMBER);
}

fn fork_highlights(ui: &mut Ui) {
    ui.add(egui::Label::new(RichText::new(tr!("Что добавил Monkey Commander", "What Monkey Commander adds"))
        .font(semibold(22.0)).color(TEXT())).wrap());
    ui.hyperlink_to(tr!("На основе Quokka File Manager 0.4.0", "Built on Quokka File Manager 0.4.0"),
        "https://github.com/Natterum/quokka-file-manager");
    ui.small(tr!("Оригинал © 2026 Natterum", "Original software © 2026 Natterum"));
    ui.small(tr!("Изменения и улучшения © 2026 Monkey Tactics",
        "Modifications and enhancements © 2026 Monkey Tactics"));

    for (title, detail) in [
        (tr!("Управление C64 Ultimate", "C64 Ultimate control"),
         tr!("Запускайте программы и картриджи, слушайте SID и переключайте диски, пока игра работает.",
             "Run programs and cartridges, play SID music, and swap disks without interrupting a game.")),
        (tr!("Экран и клавиатура C64", "Live screen and keyboard"),
         tr!("Смотрите изображение и слушайте стереозвук с C64 по сети. Вводите текст и символы PETSCII, даже когда файловые панели открыты.",
             "Stream video and stereo sound over Ethernet. Type on the C64 with your PC keyboard or the on-screen PETSCII keyboard while the file panes stay open.")),
        (tr!("Образы дисков Commodore", "Commodore disk images"),
         tr!("Создавайте образы D64, извлекайте файлы и добавляйте PRG и SEQ на ПК или через FTP на Ultimate. Просматривайте каталоги D71 и D81.",
             "Create D64 images, extract files, and add PRG and SEQ files locally or over Ultimate FTP. View D71 and D81 directories.")),
        (tr!("Фото и видео", "Photo and video tools"),
         tr!("Находите точные дубликаты фото и видео. Просматривайте и конвертируйте снимки HEIC и TIFF. При экспорте в JPEG и PNG можно сохранить EXIF.",
             "Find exact duplicate photos and videos. Preview and convert HEIC and TIFF photos, and keep EXIF metadata in JPEG and PNG exports.")),
        (tr!("Сетевые папки и передача файлов", "Network shares and transfers"),
         tr!("Открывайте общие папки SMB и быстрее возвращайтесь к каталогам FTP. При сбое загрузки или распаковки ZIP прежние файлы сохраняются.",
             "Browse SMB shares and revisit FTP folders faster. Interrupted downloads and ZIP extractions preserve existing files.")),
    ] {
        ui.add_space(10.0);
        ui.add(egui::Label::new(RichText::new(title).font(semibold(14.0)).color(TEXT())).wrap());
        ui.add(egui::Label::new(RichText::new(detail).size(13.0).color(TEXT_SOFT())).wrap());
    }
}

#[cfg(test)]
#[test]
fn about_description_fits_both_layouts() {
    let ctx = egui::Context::default();
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()), None, Settings::default(),
    );
    let mut time = 0.0;
    for (size, compact) in [(vec2(800.0, 464.0), false), (vec2(560.0, 390.0), true)] {
        let mut render = || {
            time += 0.3;
            ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(time),
                ..Default::default()
            }, |_| { assert!(app.about_ui(&ctx, false)); })
        };
        render().textures_delta.clear();
        let mut output = render();
        output.textures_delta.clear();
        let visible = |needle: &str| {
            output.shapes.iter().find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else { return None };
                let bounds = Rect::from_min_size(t.pos, t.galley.size());
                (t.galley.job.text.contains(needle) && s.clip_rect.contains_rect(bounds)).then_some(bounds)
            }).unwrap_or_else(|| panic!("Missing or clipped About text: {needle}"))
        };
        let description = visible(tr!("Двухпанельный", "A dual-pane"));
        let credit = visible("Quokka File Manager 0.4.0");
        visible("2026 Natterum");
        visible("2026 Monkey Tactics");
        if compact {
            assert!(description.bottom() < credit.top());
        } else {
            let version = visible(env!("CARGO_PKG_VERSION"));
            assert!(description.right() < credit.left() && description.bottom() < version.top());
        }
    }
}
