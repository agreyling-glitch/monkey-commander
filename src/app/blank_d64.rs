//! Create an empty disk in the folder displayed in a pane.
use super::*;
use monkey_commander_domain::remote as device_path;
use monkey_commander_infra::{archive, d64, ftp};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) fn available(panel: &Panel) -> bool {
    panel.results.is_none() && !panel.lists_roots() && destination_folder(&panel.path)
}

fn destination_folder(folder: &Path) -> bool {
    if let Some((site, path)) = device_path::split(folder) {
        return site.protocol == device_path::Protocol::Ftp && path != "/" && ftp::is_ultimate(&site);
    }
    folder.is_absolute() && !is_remote(folder) && !device_path::is_d64_view(folder)
        && archive::location(folder).is_none()
}

pub(super) struct BlankDialog {
    folder: PathBuf,
    pane: usize,
    tab: usize,
    filename: String,
    label: String,
    id: String,
    tapecart: bool,
    first: bool,
    error: Option<String>,
    pending: Option<Receiver<Result<PathBuf, String>>>,
}

impl BlankDialog {
    fn new(folder: PathBuf, pane: usize, tab: usize) -> Self {
        Self {
            folder, pane, tab,
            filename: "New disk.d64".into(), label: "NEW DISK".into(), id: "01".into(), tapecart: false,
            first: true, error: None, pending: None,
        }
    }

    pub(super) fn busy(&self) -> bool { self.pending.is_some() }

    fn start(&mut self, ctx: &egui::Context) {
        if let Err(error) = monkey_commander_infra::safety::check_file(&self.folder.join("blank.d64"), false) {
            self.error = Some(error);
            return;
        }
        if self.busy() { return; }
        if !self.tapecart && let Err(e) = d64::validate_blank_fields(&self.filename, &self.label, &self.id) {
            self.error = Some(e);
            return;
        }
        let tapecart = self.tapecart;
        let folder = self.folder.clone();
        let (filename, label, id) = (self.filename.clone(), self.label.clone(), self.id.clone());
        let (tx, rx) = mpsc::channel();
        let wake = waker(ctx);
        self.error = None;
        match std::thread::Builder::new().name("create-blank-image".into()).spawn(move || {
            let _ = tx.send(if tapecart { monkey_commander_infra::tapecart::create_blank(&folder, &filename, &label) } else { d64::create_blank(&folder, &filename, &label, &id) });
            wake.wake();
        }) {
            Ok(_) => self.pending = Some(rx),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn poll(&mut self) -> Option<PathBuf> {
        let result = match self.pending.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(tr!("Создание образа было прервано.", "Image creation was interrupted.").into()),
        };
        self.pending = None;
        match result {
            Ok(path) => Some(path),
            Err(e) => { self.error = Some(e); None }
        }
    }
}

impl MonkeyCommanderApp {
    pub(super) fn can_create_blank_d64(&self) -> bool { available(self.ap_ref()) }

    pub(super) fn open_blank_image(&mut self, tapecart: bool) {
        if !self.can_create_blank_d64() {
            self.toast(tr!("Откройте обычную папку или папку на Ultimate через Ctrl+K → Ultimate.", "Open a local folder or connect to an Ultimate folder via Ctrl+K → Ultimate."), true);
            return;
        }
        let mut dialog = BlankDialog::new(self.ap_ref().path.clone(), self.active, self.sides[self.active].cur);
        if tapecart {
            dialog.tapecart = true;
            dialog.filename = "New volume.tcrt".into();
            dialog.label = "TAPECART".into();
        }
        self.modal = Modal::CreateBlankD64(Box::new(dialog));
    }

    pub(super) fn blank_d64_ui(&mut self, ctx: &egui::Context, d: &mut BlankDialog, esc: bool, enter: bool) -> bool {
        if let Some(path) = d.poll() {
            self.reload_dirs(std::slice::from_ref(&d.folder));
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if let Some(panel) = self.sides[d.pane].tabs.get_mut(d.tab).filter(|p| p.path == d.folder) {
                    select_created(panel, &path, name);
                }
                self.toast(trf!("Создан «{name}»", "Created “{name}”"), false);
            }
            return false;
        }
        let busy = d.busy();
        let mut submit = false;
        let mut cancel = esc && !busy;
        dialog(ctx, "create-blank-d64", 440.0_f32.min(ctx.content_rect().width() - 36.0), |ui| {
            dialog_header(ui, Glyph::Drive, BLUE(), if d.tapecart { tr!("Создать том Tapecart", "Create Tapecart volume") } else { tr!("Создать пустой D64", "Create blank D64") }, Some(&remote::shown(&d.folder)));
            ui.add_enabled_ui(!busy, |ui| {
                for (index, (caption, text)) in [
                    (tr!("Имя файла", "Filename"), &mut d.filename),
                    (if d.tapecart { tr!("Имя тома", "Volume label") } else { tr!("Метка диска", "Disk label") }, &mut d.label),
                    (tr!("ID диска", "Disk ID"), &mut d.id),
                ].into_iter().take(if d.tapecart { 2 } else { 3 }).enumerate() {
                    let label = ui.label(caption);
                    let mut edit = egui::TextEdit::singleline(text).desired_width(f32::INFINITY).show(ui);
                    let response = edit.response.response.labelled_by(label.id);
                    if index == 0 && d.first {
                        d.first = false;
                        response.request_focus();
                        edit.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()),
                        )));
                        edit.state.store(ui.ctx(), response.id);
                    }
                    submit |= response.lost_focus() && enter;
                }
            });
            if let Some(error) = &d.error { ui.colored_label(RED, error); }
            ui.add_space(10.0);
            if busy {
                ui.horizontal(|ui| { ui.spinner(); ui.label(tr!("Создание образа…", "Creating disk image…")); });
            } else {
                buttons_row(ui, |ui| {
                    submit |= btn(ui, tr!("Создать", "Create"), BLUE(), Color32::WHITE).clicked();
                    cancel |= ui.button(tr!("Отмена", "Cancel")).clicked();
                });
            }
        });
        if submit && !cancel { d.start(ctx); }
        !cancel
    }
}

/// Reveal the new image even if the initiating pane previously marked or filtered other files.
pub(super) fn select_created(panel: &mut Panel, path: &Path, name: &str) {
    if !panel.filter.is_empty() {
        use monkey_commander_domain::{Entry, entry::Filter};
        let entry = Entry::item(name.to_owned(), name, path.to_owned(), Default::default());
        if !Filter::new(&panel.filter, panel.filter_regex, panel.filter_case).0.matches(&entry) {
            panel.filter.clear();
            panel.apply_filter();
        }
    }
    panel.marked.clear();
    panel.select_name(name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn offline_creation_reveals_the_disk_and_allows_retry_after_a_collision() {
        let folder = std::env::temp_dir().join(format!("monkey-blank-dialog-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let existing = folder.join("existing.prg");
        fs::write(&existing, [1, 8]).unwrap();
        let panel_services = Services { fs: Arc::new(monkey_commander_infra::stdfs::StdFs), watcher: None, waker: Waker::noop() };
        let mut panel = Panel::new(folder.clone(), true, panel_services);
        let mut dialog = BlankDialog::new(folder.clone(), 0, 0);
        let ctx = egui::Context::default();
        let run = |dialog: &mut BlankDialog| {
            dialog.start(&ctx);
            let deadline = Instant::now() + Duration::from_secs(5);
            while dialog.busy() {
                if let Some(path) = dialog.poll() { return Some(path); }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
            None
        };
        assert!(available(&panel));
        let image = run(&mut dialog).unwrap();
        assert_eq!(image, folder.join("New disk.d64"));
        assert!(!destination_folder(&image));
        assert!(run(&mut dialog).is_none());
        assert!(dialog.error.is_some());
        dialog.filename = "My game".into();
        let image = run(&mut dialog).unwrap();
        let name = "My game.d64";
        assert_eq!(image, folder.join(name));
        panel.filter = "prg".into();
        panel.marked.insert(existing.clone());
        panel.reload();
        select_created(&mut panel, &image, name);
        let deadline = Instant::now() + Duration::from_secs(5);
        while panel.is_loading() {
            panel.poll(true);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(panel.filter.is_empty());
        assert_eq!(panel.targets(), vec![image.clone()]);
        panel.filter = "GAME".into();
        select_created(&mut panel, &image, name);
        assert_eq!(panel.filter, "GAME");
        drop(panel);
        fs::remove_file(folder.join("New disk.d64")).unwrap();
        fs::remove_file(image).unwrap();
        fs::remove_file(existing).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn virtual_locations_and_generic_ftp_cannot_receive_new_disks() {
        for folder in ["", "d64+ftp://a@b/SD/one.d64", "ftp://a@b/", "ftp://a@b/SD", "sftp://a@b/disks"] {
            assert!(!destination_folder(Path::new(folder)), "{folder}");
        }
    }
}
