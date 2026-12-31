//! Application menu bar (Файл, Правка, Вид, Переход, Сервис, Справка) that lists every
//! command with its shortcut, and the «О программе» dialog.

use monkey_commander_domain::{tr, trf};
use super::*;

const BAR_H: f32 = 30.0;

pub(super) mod protection;
use protection::safety_menu;


mod commands;
pub(super) use commands::{Finder, context_item, context_item_sized, context_option, group_heading};
use commands::{Menu, CommandList};

pub(super) fn delete_label(folder: &Path) -> &'static str {
    if cfg!(target_os = "linux") {
        if is_remote(folder) || remote::is_mounted_smb(folder) {
            return tr!("Удалить…", "Delete…");
        }
        if monkey_commander_infra::archive::location(folder).is_some() {
            return tr!("Удалить из архива…", "Delete from archive…");
        }
    }
    hotkeys::recycle_label()
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn trash_label_is_for_local_folders_only() {
    let dir = std::env::temp_dir();
    assert_eq!(delete_label(&dir), tr!("Переместить в корзину", "Move to Trash"));
    assert_eq!(delete_label(Path::new("sftp://user@host/photos")), tr!("Удалить…", "Delete…"));
    let zip = dir.join(format!("monkey-commander-trash-menu-{}.zip", std::process::id()));
    std::fs::File::create_new(&zip).unwrap();
    let label = delete_label(&zip);
    std::fs::remove_file(zip).unwrap();
    assert_eq!(label, tr!("Удалить из архива…", "Delete from archive…"));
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

    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        let mut chosen = None;
        bar(ui, "menubar", |ui| {
            for menu in Menu::ALL {
                top_menu(ui, menu.title(), menu.width(), |ui| {
                    let list = self.menu_commands(menu);
                    if let Some(action) = list.show(ui, self.ap_ref().asc) {
                        chosen = Some(action);
                    }
                });
            }
            let panes = [self.ap_ref().path.as_path(), self.sides[1 - self.active].panel().path.as_path()];
            match safety_menu(ui, &self.ultimate_sessions, panes) {
                Some(protection::Open::Command(action)) => chosen = Some(action),
                #[cfg(windows)]
                Some(protection::Open::Drives(client)) if self.idle() => {
                    self.modal = Modal::TrayDrives(tray_controls::DrivePanel(client));
                }
                _ => {}
            }
        });
        if let Some(action) = chosen {
            self.actions.push(action);
        }
    }

    fn menu_commands(&self, menu: Menu) -> CommandList {
        #[cfg(windows)]
        let update_enabled = self.update_check.is_none();
        #[cfg(not(windows))]
        let update_enabled = true;
        let (has_cur, has_targets, marked, is_pc, can_back, can_fwd, can_up, tabs, sort, sizing) = {
            let p = self.ap_ref();
            let cur = p.current().is_some_and(|e| !e.is_parent);
            (
                cur,
                if p.marked.is_empty() {
                    p.current().is_some_and(|e| !e.is_parent && !e.is_drive)
                } else {
                    p.all.iter().any(|e| p.marked.contains(&e.path))
                },
                !p.marked.is_empty(),
                p.is_pc(),
                !p.back.is_empty(),
                !p.forward.is_empty(),
                parent_of(&p.path).is_some(),
                self.sides[self.active].tabs.len(),
                p.sort,
                !p.folder_sizes.pending.is_empty(),
            )
        };
        let has_undo = self.undo.is_some();
        let browsing_shares = is_smb_server(&self.ap_ref().path);
        let folder_actions = !is_pc && !browsing_shares;
        let on_server = remote::site_for(&self.ap_ref().path).is_some() && !monkey_commander_domain::remote::is_device(&self.ap_ref().path);
        #[cfg(target_os = "linux")]
        let on_server = on_server || remote::linux_smb::session_for(&self.ap_ref().path, &self.nas_sessions).is_some();
        let on_sftp = super::remote::is_sftp(&self.ap_ref().path);
        let (dual, hidden, queue_open) = (self.settings.dual, self.settings.show_hidden, self.queue_open);
        let thumbnails = self.ap_ref().thumbnails;
        let quick_view = self.quick_view.is_some();
        let (regex, case) = (self.settings.regex, self.settings.case_sensitive);
        let mut out = CommandList::new(menu);
        match menu {
            Menu::File => {
                out.group(tr!("Открытие и правка", "Open & edit"));
                out.item(Glyph::Folder, tr!("Открыть", "Open"), "Enter", has_cur, Action::Open);
                out.item(Glyph::Eye, tr!("Просмотр", "View"), "F3", has_cur, Action::View);
                out.item(Glyph::Pencil, tr!("Правка во внешнем редакторе", "Edit in external editor"), "F4", has_cur, Action::Edit);
                out.item(Glyph::Document, tr!("Правка во встроенном редакторе", "Edit in built-in editor"), "Shift+F4", has_cur, Action::EditBuiltin);
                out.group(tr!("Создание", "Create"));
                out.item(Glyph::FolderPlus, tr!("Новая папка", "New folder"), "F7", folder_actions, Action::MkDir);
                out.item(Glyph::Document, tr!("Новый файл", "New file"), "F9", folder_actions, Action::NewFile);
                out.item(Glyph::Drive, tr!("Создать пустой диск…", "Create blank disk…"), "", true, Action::CreateBlankDisk);
                // Preserve the original direct Ultimate and network-folder workflow.
                if self.can_create_blank_d64() && monkey_commander_infra::d64::editor::local_image(&self.ap_ref().path.join("blank.d64")).is_err() {
                    out.item(Glyph::Drive, tr!("Создать пустой D64…", "Create blank D64…"), "", true, Action::CreateBlankD64);
                }
                out.item(Glyph::Game, tr!("Создать том Tapecart…", "Create Tapecart volume…"), "", self.can_create_blank_d64(), Action::CreateBlankTapecart);
                out.group(tr!("Организация", "Organize"));
                out.item(Glyph::Pencil, tr!("Переименовать", "Rename"), "F2", has_cur, Action::Rename);
                out.item(Glyph::Columns, tr!("Групповое переименование…", "Multi-rename…"), "Ctrl+M", has_targets, Action::MultiRename);
                out.item(Glyph::Copy, tr!("Копировать в другую панель…", "Copy to other pane…"), "F5", has_targets, Action::Copy);
                out.item(Glyph::ArrowRight, tr!("Переместить в другую панель…", "Move to other pane…"), "F6", has_targets, Action::Move);
                out.group(tr!("Архивы и изображения", "Archives & images"));
                out.item(Glyph::Archive, tr!("Создать ZIP-архив…", "Create ZIP archive…"), "Alt+F5", has_targets, Action::Pack(ArchiveFormat::Zip));
                out.item(Glyph::Unpack, tr!("Распаковать архив…", "Extract archive…"), "Alt+F6", has_targets, Action::Unzip);
                out.item(Glyph::Image, tr!("Конвертировать изображения…", "Convert images…"), "Ctrl+Shift+E", has_targets, Action::ConvertImages);
                out.group(tr!("Удаление", "Remove"));
                out.item(Glyph::Trash, delete_label(&self.ap_ref().path), "F8 / Del", has_targets, Action::Delete);
                out.item(Glyph::Trash, tr!("Удалить навсегда", "Delete permanently"), "Shift+Del", has_targets, Action::DeletePermanent);
                out.group(tr!("Дополнительно", "More"));
                if cfg!(windows) || can_open_folder_externally(&self.ap_ref().path) {
                    out.item(Glyph::Folder, hotkeys::file_manager_label(), "", !is_pc, Action::OpenInExplorer);
                }
                out.item(Glyph::Info, tr!("Свойства", "Properties"), "Ctrl+Alt+Enter", has_cur || !is_pc, Action::Properties);
                out.item(Glyph::Close, tr!("Выход", "Exit"), "F10", true, Action::Quit);
            }
            Menu::Edit => {
                out.group(if Action::ClipboardCopy.supported_on_platform() {
                    tr!("Буфер обмена", "Clipboard")
                } else {
                    tr!("История", "History")
                });
                out.item(Glyph::ArrowLeft, tr!("Отменить", "Undo"), "Ctrl+Z", has_undo, Action::UndoDelete);
                out.item(Glyph::Copy, tr!("Копировать", "Copy"), "Ctrl+C", has_targets, Action::ClipboardCopy);
                out.item(Glyph::Scissors, tr!("Вырезать", "Cut"), "Ctrl+X", has_targets, Action::ClipboardCut);
                out.item(Glyph::Clipboard, tr!("Вставить", "Paste"), "Ctrl+V", folder_actions, Action::ClipboardPaste);
                out.group(tr!("Выделение", "Selection"));
                out.item(Glyph::Check, tr!("Отметить", "Mark"), "Space", has_cur, Action::Mark);
                out.item(Glyph::ArrowDown, tr!("Отметить и вниз", "Mark and move down"), "Insert", has_cur, Action::MarkMove);
                out.item(Glyph::Check, tr!("Выделить всё", "Select all"), "Ctrl+A", true, Action::MarkAll);
                out.item(Glyph::Minus, tr!("Снять выделение", "Clear selection"), "Esc", marked, Action::ClearMarks);
                out.item(Glyph::Check, tr!("Выделить по маске…", "Select by mask…"), "Ctrl+S", true, Action::SelectMask);
                out.item(Glyph::Minus, tr!("Снять выделение по маске…", "Deselect by mask…"), "Ctrl+Shift+S", true, Action::UnselectMask);
                out.item(Glyph::Refresh, tr!("Инвертировать выделение", "Invert selection"), "Ctrl+Shift+I", true, Action::InvertSelection);
                out.group(tr!("Поиск", "Search"));
                out.item(Glyph::Search, tr!("Поиск по имени…", "Search by name…"), "Ctrl+F", true, Action::FocusSearch);
                out.check(Glyph::Search, tr!("Учитывать регистр", "Match case"), "", case, Action::ToggleCase);
                out.check(Glyph::Code, tr!("Регулярные выражения", "Regular expressions"), "Alt+R", regex, Action::ToggleRegex);
                out.item(Glyph::Search, tr!("Найти файлы…", "Find files…"), "Alt+F7", !browsing_shares, Action::FindFiles);
            }
            Menu::View => {
                out.group(tr!("Отображение", "Layout"));
                out.check(Glyph::Columns, tr!("Две панели", "Two panes"), "F12", dual, Action::ToggleDual);
                out.check(Glyph::Image, tr!("Миниатюры", "Thumbnail View"), "Ctrl+Shift+T", thumbnails, Action::ThumbnailView);
                out.check(Glyph::Eye, tr!("Быстрый просмотр", "Quick view"), "Ctrl+Q", quick_view, Action::QuickView);
                out.check(Glyph::Document, tr!("Скрытые файлы", "Hidden files"), "F11", hidden, Action::ToggleHidden);
                out.check(Glyph::Download, tr!("Очередь операций", "Operation queue"), "Ctrl+J", queue_open, Action::ToggleQueue);
                out.group(tr!("Порядок", "Order"));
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
                        out.check(Glyph::ArrowDown, label, "", sort == key, Action::SortBy(key));
                    }
                out.item(Glyph::Refresh, tr!("Обновить", "Refresh"), "Ctrl+R", true, Action::Refresh);
                out.group(tr!("Размеры папок", "Folder sizes"));
                out.item(Glyph::Drive, tr!("Размер выбранных папок", "Size of selected folders"), "Alt+Enter", folder_actions, Action::CalculateSizes);
                out.item(Glyph::Folder, tr!("Размеры всех папок", "Sizes of all folders"), "", folder_actions, Action::CalculateAllSizes);
                out.item(Glyph::Close, tr!("Отменить расчёт размеров", "Cancel size calculation"), "", sizing, Action::CancelSizes);
            }
            Menu::Go => {
                out.group(tr!("Навигация", "Navigation"));
                out.item(Glyph::ArrowLeft, tr!("Назад", "Back"), "Alt+←", can_back, Action::Back);
                out.item(Glyph::ArrowRight, tr!("Вперёд", "Forward"), "Alt+→", can_fwd, Action::Forward);
                out.item(Glyph::ArrowUp, tr!("Папка выше", "Parent folder"), "Backspace", can_up, Action::GoUp);
                out.item(Glyph::Pencil, tr!("Ввести путь", "Enter path"), "Ctrl+L", true, Action::EditPath);
                out.group(tr!("Панели и вкладки", "Panes & tabs"));
                out.item(Glyph::Columns, tr!("Другая панель", "Other pane"), "Tab", dual, Action::SwitchPanel);
                out.item(Glyph::Plus, tr!("Новая вкладка", "New tab"), "Ctrl+T", true, Action::NewTab);
                out.item(Glyph::Close, tr!("Закрыть вкладку", "Close tab"), "Ctrl+W", tabs > 1, Action::CloseTab);
                out.group(tr!("Избранное", "Favorites"));
                out.item(Glyph::Star, tr!("Добавить в избранное", "Add to favorites"), "Ctrl+D", true, Action::AddFavorite);
            }
            Menu::Tools => {
                out.group(tr!("C64 и игры", "C64 & games"));
                out.item(Glyph::Game, "Game Library…", "", true, Action::GameLibrary);
                out.item(Glyph::Music, "SID player…", "", true, Action::SidPlayer);
                out.item(Glyph::Cloud, if monkey_commander_infra::ultimate::access::offline() { "Ultimate connections · Offline…" } else { "Ultimate connections…" }, "", true, Action::UltimateConnections);
                out.item(Glyph::Archive, "Restore from PC…", "", true, Action::StorageRestore(None));
                out.item(Glyph::Copy, "Repeat copy…", "", true, Action::RepeatCopy);
                out.item(Glyph::Drive, "Disk tools…", "", true, Action::DiskTools);
                out.item(Glyph::Columns, "Compare saved profiles…", "", true, Action::CompareProfiles);
                out.item(Glyph::Cloud, "Assembly64…", "", true, Action::Assembly64);
                out.item(Glyph::Music, tr!("Обновить длительности HVSC", "Update HVSC song lengths"), "", self.hvsc_update.is_none(), Action::UpdateHvsc);
                out.group(tr!("Подключения", "Connections"));
                out.item(Glyph::Cloud, tr!("Подключение к серверу…", "Connect to a server…"), "Ctrl+K", true, Action::Connect);
                out.item(Glyph::Close, tr!("Отключиться от сервера", "Disconnect from server"), "", on_server, Action::Disconnect);
                if on_sftp {
                    out.item(Glyph::Terminal, tr!("SSH-терминал (PuTTY / ssh)", "SSH terminal (PuTTY / ssh)"), "Ctrl+Shift+P", true, Action::OpenTerminal);
                } else {
                    out.item(Glyph::Terminal, tr!("Открыть PowerShell / Terminal", "Open PowerShell / Terminal"), "Ctrl+Shift+P", folder_actions && !on_server, Action::OpenTerminal);
                }
                out.group(tr!("Утилиты", "Utilities"));
                out.item(Glyph::Search, tr!("Поиск команд…", "Command finder…"), "Ctrl+P", true, Action::CommandFinder);
                out.item(Glyph::Search, tr!("Найти файлы…", "Find files…"), "Alt+F7", !browsing_shares, Action::FindFiles);
                out.item(Glyph::Copy, tr!("Найти дубликаты фото и видео…", "Find duplicate photos and videos…"), "", true, Action::FindDuplicates);
                out.check(Glyph::Download, tr!("Очередь операций", "Operation queue"), "Ctrl+J", queue_open, Action::ToggleQueue);
                out.item(Glyph::Gear, tr!("Настройки…", "Settings…"), "", true, Action::Settings);
            }
            Menu::Help => {
                out.group(tr!("Справка", "Learn"));
                out.item(Glyph::Book, tr!("Руководство пользователя", "User guide"), "", true, Action::UserGuide);
                out.item(Glyph::Question, tr!("Горячие клавиши", "Keyboard shortcuts"), "F1", true, Action::Help);
                out.item(Glyph::Book, tr!("История изменений", "Changelog"), "", true, Action::Changelog);
                out.group(tr!("Приложение", "Application"));
                out.item(Glyph::Refresh, tr!("Проверить обновления…", "Check for updates…"), "", update_enabled, Action::CheckUpdates);
                out.item(Glyph::Feedback, tr!("Отзыв / Сообщить об ошибке…", "Feedback / Report a bug…"), "", true, Action::Feedback);
                out.item(Glyph::AboutMonkey, tr!("О программе Monkey Commander", "About Monkey Commander"), "", true, Action::About);
            }
        }
        out.for_platform()
    }

    pub(super) fn request_update_check(&mut self, _ctx: &egui::Context) {
        #[cfg(windows)]
        self.check_for_update();
        #[cfg(not(windows))]
        _ctx.open_url(egui::OpenUrl::new_tab(concat!(
            "https://commander.monkeytactics.com/?installed=", env!("CARGO_PKG_VERSION"), "#download"
        )));
    }
}
