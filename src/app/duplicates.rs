//! Find exact photo and video copies, review keepers, and archive or recycle extras.
use super::*;
use monkey_commander_domain::format::{format_size, format_time};
use monkey_commander_infra::duplicates::{self as media, DuplicateGroup, ScanProgress, ScanResult, journal};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
mod thumbnail;
use thumbnail::Thumbnail;

const PAGE_SIZE: usize = 20;

// The picker, scan and preview workers all wake the UI when they have data.
// Continuous spinner repaints behind the folder picker can leave a Wayland
// window black with VirtualBox 3D. Keep the status text visible while idle.
fn busy_indicator(ui: &mut Ui) {
    if !cfg!(target_os = "linux") {
        ui.spinner();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Archive,
    Recycle,
    Undo,
}

impl Operation {
    fn confirm_label(self) -> &'static str {
        match self {
            Self::Archive => tr!("Переместить копии", "Move extra copies"),
            Self::Recycle if cfg!(target_os = "linux") => hotkeys::recycle_label(),
            Self::Recycle => tr!("Отправить в корзину", "Send to Recycle Bin"),
            Self::Undo => tr!("Восстановить файлы", "Restore files"),
        }
    }
}

enum Event {
    Progress(ScanProgress),
    Scanned(io::Result<ScanResult>),
    Changed(Operation, io::Result<journal::Outcome>),
}

struct Worker {
    rx: Receiver<Event>,
    // A confirmed file operation finishes its journal before the dialog can close.
    cancel_scan: Option<Arc<AtomicBool>>,
}

pub(super) struct DuplicateDialog {
    root: PathBuf,
    root_text: String,
    picker: Option<FolderPicker>,
    archive_name: String,
    photos: bool,
    videos: bool,
    worker: Option<Worker>,
    progress: Option<ScanProgress>,
    groups: Vec<DuplicateGroup>,
    keepers: Vec<usize>,
    selected: usize,
    extras: usize,
    status: String,
    issues: Vec<String>,
    show_issues: bool,
    mode: Operation,
    confirm: Option<Operation>,
    thumbnail: Thumbnail,
    viewer: Option<preview::Preview>,
}

impl DuplicateDialog {
    pub(super) fn new(root: PathBuf, archive_name: String) -> Box<Self> {
        Box::new(Self {
            root_text: root.display().to_string(),
            picker: None,
            root,
            archive_name,
            photos: true,
            videos: true,
            worker: None,
            progress: None,
            groups: Vec::new(),
            keepers: Vec::new(),
            selected: 0,
            extras: 0,
            status: String::new(),
            issues: Vec::new(),
            show_issues: false,
            mode: Operation::Archive,
            confirm: None,
            thumbnail: Thumbnail::default(),
            viewer: None,
        })
    }

    fn clear_results(&mut self) {
        self.groups.clear();
        self.keepers.clear();
        self.extras = 0;
        self.selected = 0;
        self.issues.clear();
        self.status.clear();
        self.progress = None;
        self.thumbnail.clear();
    }

    pub(super) fn app_close_requested(&self) -> bool {
        if let Some(worker) = &self.worker {
            if let Some(cancel) = &worker.cancel_scan {
                cancel.store(true, Ordering::Relaxed);
            }
            return true;
        }
        false
    }

    fn scan(&mut self, ctx: &egui::Context) {
        self.clear_results();
        let root = self.root.clone();
        let archive_name = self.archive_name.clone();
        let (photos, videos) = (self.photos, self.videos);
        // A long NAS scan can continue while the app is hidden in the tray.
        // Keep at most one pending progress update; the final result is always sent.
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let ctx = ctx.clone();
        match std::thread::Builder::new().name("duplicate-scan".into()).spawn(move || {
            let result = check_root(&root).and_then(|()| {
                media::scan(&root, &archive_name, photos, videos, &flag, |p| {
                    let _ = tx.try_send(Event::Progress(p));
                    ctx.request_repaint();
                })
            });
            let _ = tx.send(Event::Scanned(result));
            ctx.request_repaint();
        }) {
            Ok(_) => self.worker = Some(Worker { rx, cancel_scan: Some(cancel) }),
            Err(error) => self.status = error.to_string(),
        }
    }

    fn apply(&mut self, ctx: &egui::Context, op: Operation) {
        let groups = std::mem::take(&mut self.groups);
        let keepers = std::mem::take(&mut self.keepers);
        self.clear_results();
        let root = self.root.clone();
        let archive_name = self.archive_name.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new().name("duplicate-files".into()).spawn(move || {
            let result = check_root(&root).and_then(|()| match op {
                Operation::Archive => journal::archive(&root, &archive_name, &groups, &keepers),
                Operation::Recycle => journal::recycle(&root, &archive_name, &groups, &keepers),
                Operation::Undo => journal::undo(&root, &archive_name),
            });
            let _ = tx.send(Event::Changed(op, result));
            ctx.request_repaint();
        }) {
            Ok(_) => self.worker = Some(Worker { rx, cancel_scan: None }),
            Err(error) => self.status = error.to_string(),
        }
    }

    // Returns true when a file operation finished and the panes need refreshing.
    fn poll(&mut self) -> bool {
        while let Some(worker) = &self.worker {
            match worker.rx.try_recv() {
                Ok(Event::Progress(p)) => self.progress = Some(p),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let changed = worker.cancel_scan.is_none();
                    self.status = tr!("Операция была прервана", "The operation was interrupted").into();
                    self.worker = None;
                    self.progress = None;
                    return changed;
                }
                Ok(Event::Scanned(result)) => {
                    let cancelled = worker.cancel_scan.as_ref().is_some_and(|c| c.load(Ordering::Relaxed));
                    self.worker = None;
                    self.progress = None;
                    match result {
                        _ if cancelled => self.status = tr!("Поиск отменён", "Scan cancelled").into(),
                        Err(error) => self.status = error.to_string(),
                        Ok(result) => {
                            self.groups = result.groups;
                            self.keepers = self.groups.iter().map(DuplicateGroup::default_keeper).collect();
                            self.extras = self.groups.iter().map(|g| g.files.len() - 1).sum();
                            self.issues = result.issues;
                            self.status = trf!(
                                "Групп дубликатов: {} · лишних копий: {} · без совпадений: {}",
                                "Duplicate groups: {} · Extra copies: {} · Unmatched files: {}",
                                self.groups.len(),
                                self.extras,
                                result.unique
                            );
                        }
                    }
                }
                Ok(Event::Changed(op, result)) => {
                    self.worker = None;
                    match result {
                        Ok(out) => {
                            let n = out.count;
                            self.issues = out.issues;
                            self.status = match op {
                                Operation::Archive => trf!(
                                    "Перемещено файлов: {n}. Повторите поиск, чтобы обновить список.",
                                    "Files moved: {n}. Scan again to refresh the results."
                                ),
                                Operation::Recycle if cfg!(target_os = "linux") => trf!(
                                    "В корзину перемещено {}. Повторите поиск, чтобы обновить список.",
                                    "Moved {} to Trash. Scan again to refresh the results.",
                                    items_text(n as u64)
                                ),
                                Operation::Recycle => trf!(
                                    "Отправлено в корзину: {n}. Повторите поиск, чтобы обновить список.",
                                    "Files sent to the Recycle Bin: {n}. Scan again to refresh the results."
                                ),
                                Operation::Undo => trf!(
                                    "Восстановлено файлов: {n}. Повторите поиск, чтобы обновить список.",
                                    "Files restored: {n}. Scan again to refresh the results."
                                ),
                            };
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                    return true;
                }
            }
        }
        false
    }

    fn poll_folder(&mut self) {
        let Some(result) = self.picker.as_ref().and_then(FolderPicker::poll) else { return };
        self.picker = None;
        match result {
            Ok(Some(path)) if path != self.root => {
                self.root_text = path.display().to_string();
                self.root = path;
                self.clear_results();
            }
            Ok(_) => {}
            Err(error) => self.status = error,
        }
    }

    fn setup(&mut self, ui: &mut Ui, hwnd: isize) {
        let idle = self.worker.is_none() && self.picker.is_none();
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr!("Папка", "Folder"));
                let width = (ui.available_width() - 110.0).max(60.0);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.root_text)
                            .desired_width(width)
                            .hint_text(tr!("Путь к папке или общему ресурсу", "Folder or network share path")),
                    )
                    .changed()
                {
                    self.root = PathBuf::from(self.root_text.trim());
                    self.clear_results();
                }
                if ui.button(tr!("Обзор…", "Browse…")).clicked() {
                    self.picker = Some(FolderPicker::open(ui.ctx(), hwnd, &self.root,
                        tr!("Выберите папку для поиска", "Choose a folder to scan")));
                }
            });
        });
        if self.picker.is_some() {
            ui.horizontal(|ui| {
                busy_indicator(ui);
                ui.label(tr!("Выбор папки…", "Choosing folder…"));
                if ui.button(tr!("Отмена", "Cancel")).clicked() { self.picker = None; }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(idle && self.picker.is_none(), |ui| {
                let photos = ui.checkbox(&mut self.photos, tr!("Фото", "Photos")).changed();
                let videos = ui.checkbox(&mut self.videos, tr!("Видео", "Videos")).changed();
                if photos || videos {
                    self.clear_results();
                }
                if ui
                    .add_enabled(
                        physical_path(&self.root) && (self.photos || self.videos),
                        egui::Button::new(tr!("Сканировать", "Scan")),
                    )
                    .clicked()
                {
                    self.scan(ui.ctx());
                }
            });
            if let Some(cancel) = self.worker.as_ref().and_then(|w| w.cancel_scan.as_ref())
                && ui
                    .add_enabled(
                        !cancel.load(Ordering::Relaxed),
                        egui::Button::new(tr!("Отменить поиск", "Cancel scan")),
                    )
                    .clicked()
            {
                cancel.store(true, Ordering::Relaxed);
            }
        });
    }

    fn activity(&self, ui: &mut Ui) {
        if let Some(worker) = &self.worker {
            if worker.cancel_scan.is_none() {
                ui.horizontal(|ui| {
                    busy_indicator(ui);
                    ui.label(tr!("Проверка файлов и применение изменений…", "Verifying files and applying changes…"));
                });
            } else if worker.cancel_scan.as_ref().is_some_and(|f| f.load(Ordering::Relaxed)) {
                ui.label(tr!("Отмена поиска…", "Cancelling scan…"));
            } else if let Some(p) = &self.progress {
                if let Some(total) = p.total {
                    let text = trf!(
                        "Проверено {} из {} · найдено групп: {}",
                        "Compared {} of {} · Duplicate groups: {}",
                        p.checked,
                        total,
                        p.groups
                    );
                    ui.add(egui::ProgressBar::new(p.checked as f32 / total.max(1) as f32).text(text));
                } else {
                    ui.label(trf!("Найдено медиафайлов: {}", "Media files found: {}", p.found));
                }
                clipped_path(ui, &p.path, &self.root);
                for (path, copies) in p.recent.iter().take(3) {
                    ui.label(trf!(
                        "{} · копий: {copies}",
                        "{} · {copies} copies",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ))
                    .on_hover_text(path.display().to_string());
                }
            } else {
                ui.horizontal(|ui| {
                    busy_indicator(ui);
                    ui.label(tr!("Поиск медиафайлов…", "Finding media files…"));
                });
            }
        } else if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }

    fn results(&mut self, ui: &mut Ui, height: f32) {
        let page = self.selected / PAGE_SIZE;
        let pages = self.groups.len().div_ceil(PAGE_SIZE);
        ui.horizontal(|ui| {
            if ui.add_enabled(page > 0, egui::Button::new(tr!("Назад", "Previous"))).clicked() {
                self.selected = (page - 1) * PAGE_SIZE;
            }
            ui.label(trf!("Страница {} из {pages}", "Page {} of {pages}", page + 1));
            if ui.add_enabled(page + 1 < pages, egui::Button::new(tr!("Далее", "Next"))).clicked() {
                self.selected = (page + 1) * PAGE_SIZE;
            }
        });
        let page = self.selected / PAGE_SIZE;
        let start = page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(self.groups.len());
        let group_width = (ui.available_width() * 0.28).clamp(110.0, 240.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(group_width, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(group_width);
                ui.strong(tr!("Группы дубликатов", "Duplicate groups"));
                egui::ScrollArea::vertical().id_salt(("duplicate-groups", page)).max_height(height - 24.0).show(
                    ui,
                    |ui| {
                        for i in start..end {
                            let g = &self.groups[i];
                            let name = g.files[0].path.file_name().unwrap_or_default().to_string_lossy();
                            let label = format!("{}  ·  {name}", i + 1);
                            if ui
                                .add(egui::Button::selectable(self.selected == i, label).truncate())
                                .on_hover_text(g.files[0].path.display().to_string())
                                .clicked()
                            {
                                self.selected = i;
                            }
                        }
                    },
                );
            });
            ui.separator();
            let width = ui.available_width();
            ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                let g = &self.groups[self.selected];
                let k = &mut self.keepers[self.selected];
                ui.strong(trf!("Группа {} · копий: {}", "Group {} · {} copies", self.selected + 1, g.files.len()));
                ui.label(tr!("Выберите файл, который останется на месте.", "Select the copy to keep in place."));
                egui::ScrollArea::vertical()
                    .id_salt(("duplicate-copies", self.selected))
                    .max_height((height - 158.0).max(78.0))
                    .show_rows(ui, 23.0, g.files.len(), |ui, rows| {
                        for i in rows {
                            ui.horizontal(|ui| {
                                let action = if i == *k {
                                    tr!("Оставить", "Keep")
                                } else if self.mode == Operation::Archive {
                                    tr!("Переместить", "Move")
                                } else if cfg!(target_os = "linux") {
                                    tr!("В корзину", "Trash")
                                } else {
                                    tr!("В корзину", "Recycle")
                                };
                                let full = &g.files[i].path;
                                let radio = ui.radio(i == *k, action);
                                let path = clipped_path(ui, full, &self.root);
                                if radio.clicked() || path.clicked() {
                                    *k = i;
                                }
                            });
                        }
                    });
                ui.separator();
                let file = &g.files[*k];
                self.thumbnail.sync(ui.ctx(), &file.path);
                if self.thumbnail.show(ui, &file.path, file.size) {
                    self.viewer = Some(preview::Preview::for_duplicate(file.path.clone()));
                }
            });
        });
    }

    fn review_window(&mut self, ctx: &egui::Context, hwnd: isize) -> bool {
        let screen = ctx.content_rect();
        let bounds = screen.shrink(6.0);
        let size = vec2(900.0, 535.0).min(bounds.size());
        let mut open = true;
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(CARD())
            .stroke(Stroke::new(1.0, BORDER()))
            .inner_margin(Margin::symmetric(15, 11));
        egui::Window::new(tr!("Поиск дубликатов медиафайлов", "Find duplicate media"))
            .id(Id::unique("duplicate-media"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .frame(frame)
            .default_rect(Rect::from_center_size(bounds.center(), size))
            .min_size(vec2(405.0, 252.0).min(bounds.size()))
            .constrain_to(bounds)
            .show_with_grip(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(9.0, 6.0);
                // Allocate actions from the bottom first so wrapped buttons have room
                // even when the results body needs to scroll.
                egui::Panel::bottom("duplicate-dialog-actions")
                    .frame(egui::Frame::NONE)
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        ui.separator();
                        if !self.groups.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.radio_value(
                                    &mut self.mode,
                                    Operation::Archive,
                                    tr!("Переместить в архив", "Move to archive"),
                                );
                                ui.radio_value(
                                    &mut self.mode,
                                    Operation::Recycle,
                                    Operation::Recycle.confirm_label(),
                                );
                            });
                        }
                        ui.add_enabled_ui(self.picker.is_none(), |ui| ui.horizontal_wrapped(|ui| self.action_buttons(ui)));
                    });
                let body_height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt("duplicate-dialog-body")
                    .auto_shrink([false, false])
                    .min_scrolled_height(0.0)
                    .show(ui, |ui| {
                        let top = ui.cursor().top();
                        ui.weak(tr!(
                            "Поиск точных копий фото и видео в папке и её подпапках.",
                            "Find exact photo and video copies in a folder and its subfolders."
                        ));
                        self.setup(ui, hwnd);
                        self.activity(ui);
                        if !self.groups.is_empty() {
                            ui.separator();
                            let available = body_height - (ui.cursor().top() - top) - ui.spacing().interact_size.y;
                            ui.add_enabled_ui(self.picker.is_none(), |ui| self.results(ui, available.max(190.0)));
                        }
                    });
            });
        open
    }

    fn action_buttons(&mut self, ui: &mut Ui) {
        if !self.groups.is_empty() {
            let review = if self.mode == Operation::Archive {
                tr!("Проверить перемещение…", "Review move…")
            } else if cfg!(target_os = "linux") {
                tr!("Проверить копии…", "Review copies…")
            } else {
                tr!("Проверить удаление…", "Review recycling…")
            };
            if btn(ui, review, BLUE(), Color32::WHITE).clicked() {
                self.confirm = Some(self.mode);
            }
        }
        if ui
            .add_enabled(
                self.worker.is_none() && physical_path(&self.root),
                egui::Button::new(tr!("Отменить последнее перемещение…", "Undo last move…")),
            )
            .clicked()
        {
            self.confirm = Some(Operation::Undo);
        }
        if !self.issues.is_empty() && ui.button(trf!("Пропущено: {}", "View skipped ({})", self.issues.len())).clicked()
        {
            self.show_issues = true;
        }
    }

    fn confirmation(&mut self, ctx: &egui::Context, op: Operation, width: f32) {
        let title = match op {
            Operation::Archive => tr!("Проверка перемещения", "Review move"),
            Operation::Recycle if cfg!(target_os = "linux") => tr!("Проверка перед перемещением в корзину", "Review copies to move to Trash"),
            Operation::Recycle => tr!("Проверка удаления в корзину", "Review recycling"),
            Operation::Undo => tr!("Отменить последнее перемещение", "Undo last move"),
        };
        dialog(ctx, "duplicate-confirm", width.min(520.0), |ui| {
            dialog_header(ui, if op == Operation::Recycle { Glyph::Trash } else { Glyph::Folder }, ORANGE, title, None);
            let n = self.extras;
            let groups = self.groups.len();
            match op {
                Operation::Archive => {
                    ui.label(trf!(
                        "Переместить лишние копии ({n}) из всех групп ({groups}) в эту папку?",
                        "Move the extra copies to this folder?\nExtra copies: {n} · Groups across all pages: {groups}"
                    ));
                    ui.label(self.root.join(&self.archive_name).display().to_string());
                    ui.label(tr!(
                        "Выбранный файл каждой группы останется на месте. Перемещение можно отменить.",
                        "Each selected copy stays in place. You can undo this move."
                    ));
                }
                Operation::Recycle if cfg!(target_os = "linux") => {
                    ui.label(trf!(
                        "Переместить в корзину лишние копии ({n}) из всех групп ({groups}) на всех страницах?",
                        "Move the extra copies ({n}) from all groups ({groups}) across all pages to Trash?"
                    ));
                    ui.label(tr!(
                        "Выбранный файл каждой группы останется на месте. Для восстановления откройте корзину в файловом менеджере.",
                        "Each selected copy stays in place. To restore the other copies, open Trash in your file manager."
                    ));
                }
                Operation::Recycle => {
                    ui.label(trf!(
                        "Отправить в корзину лишние копии ({n}) из всех групп ({groups})?",
                        "Send the extra copies to the Windows Recycle Bin?\nExtra copies: {n} · Groups across all pages: {groups}"
                    ));
                    ui.label(tr!(
                        "Выбранный файл каждой группы останется на месте. Файлы можно восстановить из корзины.",
                        "Each selected copy stays in place. Recycled files can be restored from the Recycle Bin."
                    ));
                }
                Operation::Undo => {
                    ui.label(tr!(
                        "Восстановить последнюю партию перемещённых копий в исходных папках?",
                        "Restore the most recently archived batch to its original folders?"
                    ));
                    ui.label(self.root.display().to_string());
                }
            }
            buttons_row(ui, |ui| {
                if btn(ui, op.confirm_label(), if op == Operation::Recycle { RED } else { BLUE() }, Color32::WHITE)
                    .clicked()
                {
                    self.confirm = None;
                    self.apply(ctx, op);
                }
                if btn(ui, tr!("Отмена", "Cancel"), INPUT_BG(), TEXT()).clicked() {
                    self.confirm = None;
                }
            });
        });
    }
}

fn clipped_path(ui: &mut Ui, path: &Path, root: &Path) -> Response {
    let shown = path.strip_prefix(root).unwrap_or(path);
    ui.add(egui::Label::new(shown.display().to_string()).truncate().sense(Sense::click()))
        .on_hover_text(path.display().to_string())
}

fn physical_path(path: &Path) -> bool {
    path.is_absolute() && !is_remote(path) && !is_smb_server(path)
}

fn check_root(path: &Path) -> io::Result<()> {
    if !physical_path(path) || monkey_commander_infra::archive::location(path).is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            tr!("Выберите локальную папку или общую сетевую папку.", "Choose a local folder or a network share."),
        ));
    }
    Ok(())
}

impl MonkeyCommanderApp {
    pub(super) fn open_duplicates(&mut self) {
        let path = &self.ap_ref().path;
        let root = if check_root(path).is_ok() { path.clone() } else { PathBuf::new() };
        self.modal = Modal::Duplicates(DuplicateDialog::new(root, self.settings.duplicate_folder_name.clone()));
    }

    pub(super) fn duplicates_ui(
        &mut self,
        ctx: &egui::Context,
        d: &mut DuplicateDialog,
        esc: bool,
        x_close: bool,
    ) -> bool {
        d.poll_folder();
        if d.poll() {
            self.reload_all();
        }
        let close = esc || x_close;
        if let Some(viewer) = &mut d.viewer {
            if !viewer.show(ctx, close) {
                d.viewer = None;
            }
            return true;
        }
        let screen = ctx.content_rect();
        let width = (screen.width() - 66.0).clamp(230.0, 940.0);
        if let Some(op) = d.confirm {
            if close {
                d.confirm = None;
            } else {
                d.confirmation(ctx, op, width);
            }
            return true;
        }
        if d.show_issues {
            if close {
                d.show_issues = false;
                return true;
            }
            dialog(ctx, "duplicate-issues", width, |ui| {
                dialog_header(
                    ui,
                    Glyph::Info,
                    ORANGE,
                    tr!("Пропущенные файлы и папки", "Skipped files and folders"),
                    None,
                );
                egui::ScrollArea::both().max_height(screen.height() * 0.55).show_rows(
                    ui,
                    24.0,
                    d.issues.len(),
                    |ui, rows| {
                        for i in rows {
                            ui.label(&d.issues[i]);
                        }
                    },
                );
                if ui.button(tr!("Назад", "Back")).clicked() {
                    d.show_issues = false;
                }
            });
            return true;
        }
        if close && !d.app_close_requested() {
            return false;
        }
        d.review_window(ctx, self.hwnd) || d.app_close_requested()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn waiting_for_folder_or_scan_does_not_continuously_repaint() {
        let ctx = egui::Context::default();
        let mut dialog = DuplicateDialog::new("/tmp".into(), "Duplicates".into());
        let check_idle = |dialog: &mut DuplicateDialog| {
            // Let the window layout, focus and hover animations settle.
            for _ in 0..30 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 800.0))),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |_| assert!(dialog.review_window(&ctx, 0)));
                output.textures_delta.clear();
                if !output.viewport_output[&egui::ViewportId::ROOT].repaint_delay.is_zero() {
                    return;
                }
            }
            panic!("waiting for a worker kept requesting frames");
        };
        dialog.picker = Some(FolderPicker::completed(Ok(None)));
        check_idle(&mut dialog);
        dialog.poll_folder();
        let (_tx, rx) = mpsc::channel();
        dialog.worker = Some(Worker { rx, cancel_scan: Some(Arc::new(AtomicBool::new(false))) });
        check_idle(&mut dialog);
    }

    #[test]
    fn folder_picker_keeps_scan_on_cancel_and_clears_it_on_folder_change() {
        let mut d = DuplicateDialog::new(r"D:\Photos".into(), "Duplicates".into());
        d.issues.push("old result".into());
        d.picker = Some(FolderPicker::completed(Ok(None)));
        d.poll_folder();
        assert_eq!(d.root_text, r"D:\Photos");
        assert_eq!(d.issues.len(), 1);
        d.picker = Some(FolderPicker::completed(Err("Unavailable".into())));
        d.poll_folder();
        assert_eq!(d.status, "Unavailable");
        assert_eq!(d.issues.len(), 1);
        d.picker = Some(FolderPicker::completed(Ok(Some(r"D:\Pictures".into()))));
        d.poll_folder();
        assert!(d.picker.is_none() && d.issues.is_empty());
        assert_eq!(d.root_text, r"D:\Pictures");
        assert_eq!(d.root, Path::new(r"D:\Pictures"));
    }

    #[test]
    fn duplicate_results_resize_and_footer_stays_visible_while_scrolling() {
        let mut dialog = DuplicateDialog::new(r"D:\Photos".into(), "Duplicates".into());
        dialog.groups.push(DuplicateGroup {
            hash: "hash".into(),
            files: (0..60).map(|i| media::MediaFile { path: format!("copy-{i}.mp4").into(), size: 16 }).collect(),
        });
        dialog.keepers.push(0);
        dialog.issues.push("unavailable.mp4".into());
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let input = egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 800.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |_| assert!(dialog.review_window(&ctx, 0)));
            output.textures_delta.clear();
            output.shapes
        };
        let window = || ctx.memory(|mem| mem.area_rect(Id::unique("duplicate-media")).unwrap());
        let text_rect = |shapes: &[egui::epaint::ClippedShape], label: &str| {
            shapes.iter().find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == label
                {
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    return s.clip_rect.contains_rect(rect).then_some(rect);
                }
                None
            })
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        for _ in 0..4 {
            frame(vec![]);
        }
        let initial = window();
        let grab = initial.right_bottom() - vec2(2.0, 2.0);
        let end = grab - vec2(465.0, 265.0);
        frame(vec![egui::Event::PointerMoved(grab)]);
        frame(vec![button(grab, true)]);
        frame(vec![egui::Event::PointerMoved(end)]);
        frame(vec![]);
        frame(vec![button(end, false)]);
        let before = frame(vec![]);
        assert!(window().width() < initial.width() - 400.0);
        assert!(window().height() < initial.height() - 200.0, "Initial {initial:?}, resized {:?}", window());
        let scan = tr!("Сканировать", "Scan");
        let scan_rect = text_rect(&before, scan).unwrap();
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -120.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        };
        frame(vec![egui::Event::PointerMoved(scan_rect.center()), wheel]);
        for _ in 0..8 {
            frame(vec![]);
        }
        let after = frame(vec![]);
        assert!(text_rect(&after, scan).is_none_or(|r| r.top() < scan_rect.top() - 5.0));
        let review = tr!("Проверить перемещение…", "Review move…");
        for label in [
            review,
            tr!("Отменить последнее перемещение…", "Undo last move…"),
            tr!("Переместить в архив", "Move to archive"),
            Operation::Recycle.confirm_label(),
            &trf!("Пропущено: {}", "View skipped ({})", 1),
        ] {
            let rect = text_rect(&before, label).unwrap_or_else(|| panic!("Missing footer control {label}"));
            assert!(window().contains_rect(rect));
            assert_eq!(text_rect(&after, label), Some(rect));
        }
        let review_pos = text_rect(&after, review).unwrap().center();
        frame(vec![egui::Event::PointerMoved(review_pos), button(review_pos, true)]);
        frame(vec![button(review_pos, false)]);
        assert!(dialog.confirm == Some(Operation::Archive));
    }

    #[test]
    fn cancelling_a_scan_discards_a_just_finished_result() {
        let mut dialog = DuplicateDialog::new(PathBuf::new(), "Duplicates".into());
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        dialog.worker = Some(Worker { rx, cancel_scan: Some(cancel.clone()) });
        let groups = vec![DuplicateGroup {
            hash: "hash".into(),
            files: vec![
                media::MediaFile { path: "a Copy.jpg".into(), size: 16 },
                media::MediaFile { path: "b.jpg".into(), size: 16 },
            ],
        }];
        tx.send(Event::Scanned(Ok(ScanResult { groups, unique: 0, issues: vec![] }))).unwrap();
        assert!(dialog.app_close_requested());
        assert!(cancel.load(Ordering::Relaxed));
        assert!(!dialog.poll());
        assert!(!dialog.app_close_requested());
        assert!(dialog.groups.is_empty() && dialog.keepers.is_empty());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn trash_completion_counts_only_moved_copies_and_keeps_skipped_details() {
        assert_eq!(Operation::Recycle.confirm_label(), tr!("Переместить в корзину", "Move to Trash"));
        let mut dialog = DuplicateDialog::new(PathBuf::new(), "Duplicates".into());
        let (tx, rx) = mpsc::channel();
        dialog.worker = Some(Worker { rx, cancel_scan: None });
        tx.send(Event::Changed(
            Operation::Recycle,
            Ok(journal::Outcome { count: 1, issues: vec!["unavailable.jpg".into()] }),
        ))
        .unwrap();
        assert!(dialog.poll());
        assert_eq!(dialog.issues, ["unavailable.jpg"]);
        assert!(dialog.status.contains(tr!("В корзину перемещено 1 элемент", "Moved 1 item to Trash")));
    }

    #[test]
    fn archive_completion_releases_the_close_guard_and_refreshes_panes() {
        let mut dialog = DuplicateDialog::new(PathBuf::new(), "Duplicates".into());
        let (tx, rx) = mpsc::channel();
        dialog.worker = Some(Worker { rx, cancel_scan: None });
        assert!(dialog.app_close_requested());
        tx.send(Event::Changed(
            Operation::Archive,
            Ok(journal::Outcome { count: 2, issues: vec!["unavailable.jpg".into()] }),
        ))
        .unwrap();
        assert!(dialog.poll());
        assert!(!dialog.app_close_requested());
        assert_eq!(dialog.issues, ["unavailable.jpg"]);
        assert!(!dialog.poll());
    }
}
