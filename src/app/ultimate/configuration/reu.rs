//! Dedicated REU editor using the same checked transactions as Configuration.
use super::*;
use monkey_commander_infra::ultimate::reu as memory;
use monkey_commander_infra::ultimate::reu::{BackupFormat, Mode, WriteStep};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const MODE: &str = "RAM Expansion Unit";
const IMAGE: &str = "REU Preload Image";
const PRELOAD: &str = "REU Preload";
const FILE_PICKER: bool = cfg!(any(windows, target_os = "linux"));
const NO_PICKER: &str = "File selection requires Windows or Linux.";
const DMA_STREAM_HINT: &str = "If writes are slow, try Stream → Stop stream in Live View. This stops video and audio and clears the replay buffer.";
const DMA_TIMEOUT_HINT: &str = "After a DMA timeout, wait for all pending writes to finish before restoring.";
const FIELDS: [(&str, &str); 6] = [
    (MODE, "Mode"),
    ("REU Size", "Memory size"),
    (PRELOAD, "Preload"),
    (IMAGE, "Image"),
    ("REU Preload Offset", "Offset"),
    ("Command Interface", "Command Interface"),
];

#[derive(Default)]
pub(super) struct Editor {
    changes: Values,
    browser: Option<(String, MenuSnapshot<Vec<(bool, String)>>)>,
    review: Option<Op>,
    transfer: Option<Receiver<Transfer>>,
    loading_remote: Option<Mode>,
    image: Option<Arc<memory::Image>>,
    reviewing_backup: bool,
    activity: String,
    diagnostics: Vec<String>,
    step: Option<WriteStep>,
    backup_ready: bool,
    cancel: Arc<AtomicBool>,
    bytes: Option<(u64, u64)>,
    recovery: Option<Arc<memory::Image>>,
    restoring: bool,
    clear_review: Option<(u64, Mode, BackupFormat)>,
}

enum Operation {
    Save,
    SaveGeoRam,
    OpenLocal,
    OpenBackup,
    OpenRemote(String),
    Load(Arc<memory::Image>),
    Restore(Arc<memory::Image>),
    Clear(BackupFormat),
}

enum Transfer {
    Ready(memory::Image, bool),
    Progress(memory::Update),
    Finished(Result<String, String>),
}

fn category<'a>(state: &'a Current, key: &str) -> Option<&'a str> {
    ["REU Settings", "C64 and Cartridge Settings"]
        .into_iter()
        .find(|cat| {
            state
                .snapshot
                .settings
                .get(*cat)
                .is_some_and(|m| m.contains_key(key))
        })
}

fn label(key: &str, v: &Value) -> String {
    match (key, v.as_str()) {
        (MODE, Some("Enabled")) => "REU".into(),
        (MODE, Some("GeoRAM Mode")) => "GeoRAM".into(),
        (_, Some(s)) => s.into(),
        _ => v.to_string(),
    }
}

fn selectable(name: &str, dir: bool, mode: Mode) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
        && (dir || mode.accepts_remote(&format!("/{name}")))
}

fn cartridge_warning(state: &Current) -> Option<String> {
    let settings = state.snapshot.settings.get("C64 and Cartridge Settings");
    let get = |key: &str| settings?.get(key)?.as_str().map(str::trim);
    let selected = get("Cartridge");
    let external = get("Cartridge Preference") == Some("External");
    let reason =
        match selected {
            Some(name) if !name.is_empty() && !name.eq_ignore_ascii_case("none") => {
                format!("The configured cartridge “{name}”")
            }
            _ if external => "An external cartridge".into(),
            None => return Some(
                "Cartridge selection unavailable. Check GeoRAM access on the C64 before writing."
                    .into(),
            ),
            _ => return None,
        };
    Some(format!(
        "{reason} may override GeoRAM. Transfers still access shared memory."
    ))
}

fn show_compatibility(ui: &mut Ui, state: &Current) {
    if let Some(message) = cartridge_warning(state) {
        ui.colored_label(RED, message);
    }
}

impl Editor {
    fn show_diagnostics(&self, ui: &mut Ui) {
        if self.diagnostics.is_empty() {
            return;
        }
        ui.collapsing("Transfer diagnostics", |ui| {
            egui::ScrollArea::vertical()
                .id_salt("expansion-diagnostics")
                .max_height(145.)
                .show(ui, |ui| {
                    for line in self.diagnostics.iter().rev() {
                        ui.small(line);
                    }
                });
        });
    }

    pub(super) fn refresh(&mut self) {
        let recovery = self.recovery.take();
        *self = Self {
            recovery,
            ..Default::default()
        };
    }

    fn wants_georam(&self, state: &Current) -> bool {
        category(state, MODE)
            .and_then(|cat| {
                self.changes
                    .get(cat)
                    .and_then(|m| m.get(MODE))
                    .or_else(|| state.snapshot.settings.get(cat)?.get(MODE))
            })
            .and_then(Value::as_str)
            == Some("GeoRAM Mode")
    }

    fn browse(&mut self, ui: &Ui, target: &UltimateTarget, path: String) {
        // The firmware preload picker always requires .reu.
        let mode = self.loading_remote.unwrap_or(Mode::Reu);
        let result = MenuSnapshot::default();
        self.browser = Some((path.clone(), result.clone()));
        let site = target.site.clone();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let list = monkey_commander_infra::ftp::Remote::open(site, path)
                .and_then(|dir| dir.list(&Default::default()))
                .map(|items| {
                    let mut rows: Vec<_> = items
                        .into_iter()
                        .filter(|(name, stat)| !stat.is_link && selectable(name, stat.is_dir, mode))
                        .map(|(name, stat)| (stat.is_dir, name))
                        .collect();
                    rows.sort_by_cached_key(|(dir, name)| (!*dir, name.to_lowercase()));
                    rows
                })
                .map_err(|e| e.to_string());
            let _ = result.set(list);
            ctx.request_repaint();
        });
    }

    fn picker(
        &mut self,
        ui: &mut Ui,
        target: &UltimateTarget,
        state: &Current,
    ) -> Option<Operation> {
        let mut op = None;
        if self.loading_remote.is_some() {
            ui.strong("Load an expansion image from the Ultimate");
        }
        let Some((folder, listing)) = self.browser.clone() else {
            return None;
        };
        ui.horizontal(|ui| {
            if ui
                .add_enabled(folder != "/", egui::Button::new("Up"))
                .on_disabled_hover_text("Already at the top of Ultimate storage.")
                .clicked()
            {
                let parent = folder.rsplit_once('/').unwrap().0;
                self.browse(
                    ui,
                    target,
                    if parent.is_empty() { "/" } else { parent }.into(),
                );
            }
            if ui.button("Cancel").clicked() {
                self.browser = None;
                self.loading_remote = None;
            }
            ui.add(egui::Label::new(&folder).truncate())
                .on_hover_text(&folder);
        });
        match listing.get() {
            None => {
                ui.spinner();
            }
            Some(Err(e)) => {
                ui.colored_label(RED, e);
            }
            Some(Ok(rows)) => {
                if rows.is_empty() {
                    ui.label("No folders or compatible images here.");
                }
                egui::ScrollArea::vertical().show_rows(ui, 23., rows.len(), |ui, range| {
                    for (dir, name) in &rows[range] {
                        let text = if *dir {
                            format!("{name}/")
                        } else {
                            name.clone()
                        };
                        if ui.selectable_label(false, text).clicked() {
                            let path = format!("{}/{name}", folder.trim_end_matches('/'));
                            if *dir {
                                self.browse(ui, target, path);
                            } else if self.loading_remote.is_some() {
                                op = Some(Operation::OpenRemote(path));
                                self.loading_remote = None;
                                self.browser = None;
                            } else {
                                self.edit(
                                    state,
                                    category(state, IMAGE).unwrap(),
                                    IMAGE,
                                    Value::String(path),
                                );
                                self.browser = None;
                            }
                        }
                    }
                });
            }
        }
        op
    }

    fn review_load(&mut self, ui: &mut Ui, backups: &Path, state: &Current) -> Option<Operation> {
        let image = self.image.as_ref()?;
        let restore = self.reviewing_backup;
        let label = if image.is_georam() { "GeoRAM" } else { "REU" };
        ui.heading(if restore {
            format!("Restore {label} backup?")
        } else {
            format!("Load {label} image?")
        });
        ui.label(image.source());
        if image.is_georam() {
            show_compatibility(ui, state);
            if memory::mode(&state.snapshot) == Ok(Mode::Disabled) {
                ui.label(
                    "Expansion is disabled. This writes shared memory and leaves it disabled.",
                );
            }
        }
        if restore {
            ui.label("Check that this backup belongs to the selected Ultimate. Restoring replaces all expansion memory.");
            ui.label(DMA_TIMEOUT_HINT);
        }
        ui.strong(format!(
            "Replace {} bytes starting at {label} address $000000.",
            image.byte_count()
        ));
        ui.label("The C64 keeps running. Loading can corrupt a game or a GEOS RAM disk that uses this memory.");
        ui.label(
            "The app backs up all expansion memory, loads the image over DMA and checks every byte through a fresh FTP export.",
        );
        ui.label("Memory beyond the image and all device settings stay unchanged.");
        ui.small(DMA_STREAM_HINT);
        ui.small(format!("Backup folder: {}", backups.display()));
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                self.image = None;
            }
            if ui
                .button(if restore {
                    "Back up, restore and verify"
                } else {
                    "Back up, load and verify"
                })
                .clicked()
            {
                return self.image.take().map(if restore {
                    Operation::Restore
                } else {
                    Operation::Load
                });
            }
            None
        })
        .inner
    }

    fn review_clear(&mut self, ui: &mut Ui, backups: &Path, state: &Current) -> Option<Operation> {
        let (bytes, mode, mut format) = self.clear_review?;
        if mode == Mode::Disabled {
            ui.heading("Clear all shared expansion memory?");
            ui.label("REU and GeoRAM use the same memory. Clearing affects both and leaves expansion disabled.");
            ui.horizontal_wrapped(|ui| {
                ui.label("Recovery image");
                ui.radio_value(&mut format, BackupFormat::Reu, "REU (.reu)");
                ui.radio_value(&mut format, BackupFormat::GeoRam, "GeoRAM (.georam)");
            });
            self.clear_review = Some((bytes, mode, format));
        } else {
            ui.heading(format!("Clear all {} memory?", format.label()));
        }
        if format == BackupFormat::GeoRam {
            show_compatibility(ui, state);
        }
        ui.strong(format!("Replace all {bytes} bytes with zeroes."));
        ui.colored_label(RED, "The C64 keeps running. Clearing memory in use can destroy a GEOS RAM disk or disrupt a game.");
        ui.label(format!("Monkey Commander saves a .{} recovery image first, clears memory via DMA and checks every byte through a fresh FTP export.",format.extension()));
        ui.label(
            "Memory stays cleared. Use Restore backup… or load the saved image to recover it.",
        );
        ui.small(DMA_STREAM_HINT);
        ui.small(format!("Backup folder: {}", backups.display()));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Cancel").clicked() {
                self.clear_review = None;
            }
            if ui.button("Back up, clear and verify").clicked() {
                self.clear_review = None;
                return Some(Operation::Clear(format));
            }
            None
        })
        .inner
    }

    fn transfer_controls(
        &mut self,
        ui: &mut Ui,
        state: &Current,
        target: &UltimateTarget,
        dirty: bool,
    ) -> Option<Operation> {
        let mut transfer = None;
        ui.add_space(6.);
        ui.strong(match memory::mode(&state.snapshot) {
            Ok(Mode::GeoRam) => "GeoRAM memory",
            Ok(Mode::Reu) => "REU memory",
            _ => "Shared expansion memory",
        });
        ui.separator();
        match memory::capacity(&state.snapshot) {
            Ok(bytes) => {
                let Ok(mode) = memory::mode(&state.snapshot) else {
                    return None;
                };
                let save_disabled = if dirty { "Apply or discard edits first." } else { NO_PICKER };
                ui.horizontal_wrapped(|ui| {
                    if mode != Mode::Reu {
                        if ui
                            .add_enabled(
                                !dirty && FILE_PICKER,
                                egui::Button::new("Save GeoRAM image…"),
                            )
                            .on_hover_text(
                                "Save raw expansion memory as .georam without switching modes.",
                            )
                            .on_disabled_hover_text(save_disabled)
                            .clicked()
                        {
                            transfer = Some(Operation::SaveGeoRam);
                        }
                    }
                    if mode != Mode::GeoRam && ui
                        .add_enabled(!dirty && FILE_PICKER, egui::Button::new("Save image…"))
                        .on_hover_text(
                            "Save REU memory to a .reu file through Telnet Remote Menu and FTP.",
                        )
                        .on_disabled_hover_text(save_disabled)
                        .clicked()
                    {
                        transfer = Some(Operation::Save);
                    }
                    ui.add_enabled_ui(!dirty, |ui| {
                        ui.menu_button(
                            if mode == Mode::GeoRam {
                                "Load GeoRAM image…"
                            } else {
                                "Load image…"
                            },
                            |ui| {
                                if ui
                                    .add_enabled(FILE_PICKER, egui::Button::new("PC or SMB share…"))
                                    .on_disabled_hover_text(NO_PICKER)
                                    .clicked()
                                {
                                    transfer = Some(Operation::OpenLocal);
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(FILE_PICKER, egui::Button::new("Saved backups…"))
                                    .on_disabled_hover_text(NO_PICKER)
                                    .clicked()
                                {
                                    transfer = Some(Operation::OpenBackup);
                                    ui.close();
                                }
                                if ui.button("Ultimate storage…").clicked() {
                                    self.loading_remote = Some(mode);
                                    self.browse(ui, target, "/".into());
                                    ui.close();
                                }
                            },
                        );
                    })
                    .response
                    .on_disabled_hover_text("Apply or discard edits first.");
                    if ui
                            .add_enabled(!dirty, egui::Button::new(if mode==Mode::GeoRam {"Clear GeoRAM…"} else {"Clear memory…"}))
                            .on_hover_text(
                                "Back up the full expansion memory, write zeroes and verify through FTP.",
                            )
                            .on_disabled_hover_text("Apply or discard edits first.")
                            .clicked()
                    {
                        let format=if mode==Mode::GeoRam {BackupFormat::GeoRam} else {BackupFormat::Reu};
                        self.clear_review = Some((bytes,mode,format));
                    }
                    if let Some(image) = &self.recovery
                        && ui
                            .add_enabled(
                                !dirty && image.can_restore(mode,bytes),
                                egui::Button::new("Restore backup…"),
                            )
                            .on_hover_text(image.source())
                            .on_disabled_hover_text("Restore requires matching mode and capacity with no pending edits.")
                            .clicked()
                    {
                        self.reviewing_backup=true;
                        self.image = Some(image.clone());
                    }
                    ui.label(format!("{} KB", bytes / 1024));
                });
                if let Some(image) = &self.recovery {
                    ui.add(
                        egui::Label::new(format!("Recovery image · {}", image.source())).truncate(),
                    )
                    .on_hover_text(image.source());
                }
                if dirty {
                    ui.small("Transfer controls use the current device settings. Apply or discard edits first.");
                    return transfer;
                }
                match mode {
                    Mode::GeoRam => {
                        ui.small("Wait for GeoRAM activity to finish. Loading or clearing replaces shared memory while the C64 runs.");
                    }
                    Mode::Disabled => {
                        ui.small("Expansion disabled. Both .reu and .georam files use the same memory. Loading leaves expansion disabled.");
                    }
                    Mode::Reu => {
                        ui.small("The C64 keeps running. Wait for REU activity to finish before transferring or clearing memory.");
                    }
                }
            }
            Err(e) => {
                ui.weak(e);
            }
        }
        transfer
    }

    fn edit(&mut self, state: &Current, cat: &str, key: &str, value: Value) {
        let items = self.changes.entry(cat.into()).or_default();
        if state.snapshot.settings[cat][key] == value {
            items.remove(key);
            if items.is_empty() {
                self.changes.remove(cat);
            }
        } else {
            items.insert(key.into(), value);
        }
    }

    fn form(&mut self, ui: &mut Ui, state: &Current, target: &UltimateTarget) {
        for (key, title) in FIELDS {
            if matches!(key, MODE | PRELOAD | "Command Interface") {
                ui.add_space(4.);
                ui.strong(match key {
                    MODE => "Memory expansion",
                    PRELOAD => "Startup preload (.reu)",
                    _ => "Advanced",
                });
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.add_sized([140., 24.], egui::Label::new(title).halign(Align::Min));
                let Some(cat) = category(state, key) else {
                    ui.weak("Unavailable");
                    return;
                };
                let original = &state.snapshot.settings[cat][key];
                let draft = self
                    .changes
                    .get(cat)
                    .and_then(|m| m.get(key))
                    .unwrap_or(original);
                let Some(spec) = state.writable_spec(cat, key) else {
                    ui.weak(format!("{} (read-only)", label(key, original)));
                    return;
                };
                let mut next = draft.clone();
                let mut browse = false;
                if key == IMAGE && original.is_string() {
                    let mut path = draft.as_str().unwrap_or_default().to_owned();
                    ui.add(
                        egui::TextEdit::singleline(&mut path)
                            .desired_width((ui.available_width() - 92.).max(80.))
                            .hint_text("/SD/image.reu"),
                    );
                    next = Value::String(path);
                    browse = ui.button("Browse…").clicked();
                } else if let Some(values) = spec["values"]
                    .as_array()
                    .or_else(|| spec["options"].as_array())
                {
                    if key == MODE
                        && values.len() <= 3
                        && values.iter().all(|v| {
                            matches!(v.as_str(), Some("Disabled" | "Enabled" | "GeoRAM Mode"))
                        })
                    {
                        ui.horizontal_wrapped(|ui| {
                            for v in values {
                                ui.radio_value(&mut next, v.clone(), label(key, v));
                            }
                        });
                    } else if matches!(key, PRELOAD | "Command Interface")
                        && values.len() == 2
                        && values.iter().any(|v| v == "Enabled")
                        && values.iter().any(|v| v == "Disabled")
                        && values.contains(draft)
                    {
                        let mut enabled = draft == "Enabled";
                        if ui.checkbox(&mut enabled, "Enabled").changed() {
                            next = Value::from(if enabled { "Enabled" } else { "Disabled" });
                        }
                    } else {
                        egui::ComboBox::from_id_salt(key)
                            .width(190.)
                            .selected_text(label(key, draft))
                            .show_ui(ui, |ui| {
                                for value in values
                                    .iter()
                                    .filter(|v| v.is_string() || v.is_boolean() || v.is_number())
                                {
                                    ui.selectable_value(
                                        &mut next,
                                        value.clone(),
                                        label(key, value),
                                    );
                                }
                            });
                    }
                } else if let Some(mut enabled) = draft.as_bool() {
                    ui.checkbox(&mut enabled, "Enabled");
                    next = Value::Bool(enabled);
                } else {
                    ui.weak(format!("{} (no choices reported)", label(key, draft)));
                }
                if &next != draft {
                    self.edit(state, cat, key, next);
                }
                if browse {
                    self.browse(ui, target, "/".into());
                }
            });
        }
        ui.small("Command Interface allows programs running on the C64 to control the Ultimate.");
    }

    fn valid(&self, state: &Current) -> bool {
        self.changes
            .iter()
            .all(|(cat, items)| items.iter().all(|(key, v)| state.accepts(cat, key, v)))
    }

    fn review(&mut self, ui: &mut Ui, state: &Current, op: Op) -> Option<Job> {
        let flash = op == Op::SaveFlash;
        let title = if flash {
            "Save all settings to flash"
        } else {
            "Apply changes"
        };
        ui.heading(title);
        if flash {
            ui.label("This replaces all startup settings on the Ultimate with its current configuration, including changes outside this window.");
        } else {
            ui.label("Changing memory settings can interrupt a running program or lose unsaved expansion memory. Save your work first.");
            for (cat, items) in &self.changes {
                for (key, value) in items {
                    ui.label(format!(
                        "{key}: {} → {}",
                        label(key, &state.snapshot.settings[cat][key]),
                        label(key, value)
                    ));
                }
            }
        }
        if self.wants_georam(state) {
            show_compatibility(ui, state);
        }
        ui.label("A recovery profile saves settings only. It does not back up RAM.");
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                self.review = None;
            }
            if ui.button(title).clicked() {
                self.review = None;
                return Some(Job::Change(
                    op,
                    state.snapshot.clone(),
                    self.changes.clone(),
                    Local::new(),
                ));
            }
            None
        })
        .inner
    }
}

impl Configuration {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.updates.copying() || self.reu.as_ref().is_some_and(|e| e.transfer.is_some())
    }

    pub(super) fn poll_transfer(&mut self, ctx: &egui::Context) {
        let Some(editor) = &mut self.reu else { return };
        let Some(rx) = &editor.transfer else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        loop {
            match rx.try_recv() {
                Ok(Transfer::Progress(update)) => match update {
                    memory::Update::Diagnostic(detail) => editor.diagnostics.push(detail),
                    memory::Update::Step(step) => {
                        editor.step = Some(step);
                        editor.bytes = None;
                    }
                    memory::Update::Stage(s) => {
                        self.message = s;
                        editor.bytes = None;
                    }
                    memory::Update::Bytes { done, total } => editor.bytes = Some((done, total)),
                    memory::Update::Backup(image) => {
                        editor.backup_ready = true;
                        // Keep the original available for retry if a restore itself fails.
                        if !editor.restoring {
                            editor.recovery = Some(image);
                        }
                    }
                },
                Err(TryRecvError::Empty) => return,
                result => {
                    editor.transfer = None;
                    match result {
                        Ok(Transfer::Ready(_,_)) if editor.cancel.load(Ordering::Relaxed) => {
                            self.message="Image selection cancelled.".into();
                        }
                        Ok(Transfer::Ready(image,restore)) => {
                            editor.reviewing_backup=restore;
                            editor.image = Some(Arc::new(image));
                            self.message.clear();
                        }
                        Ok(Transfer::Finished(Ok(s))) => {
                            if editor.restoring {
                                editor.recovery = None;
                            }
                            self.message = s;
                        }
                        Ok(Transfer::Finished(Err(e))) if e == "Expansion transfer cancelled." => {
                            self.message = e
                        }
                        Ok(Transfer::Finished(Err(e))) => self.fail(e),
                        _ => self.fail(
                            "Expansion transfer stopped. Check REU backups and /Temp on the Ultimate."
                                .into(),
                        ),
                    }
                    return;
                }
            }
        }
    }

    fn start_transfer(&mut self, ctx: &egui::Context, op: Operation) {
        let target = self.target.clone();
        let snapshot = self.state.as_ref().unwrap().snapshot.clone();
        let backups = self.folder.with_file_name("REU backups");
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let editor = self.reu.as_mut().unwrap();
        editor.restoring = matches!(&op, Operation::Restore(_));
        if let Operation::Restore(image) = &op {
            editor.recovery = Some(image.clone());
        }
        editor.diagnostics.clear();
        editor.backup_ready = false;
        editor.step = None;
        let open_backup = matches!(&op, Operation::OpenBackup);
        let kind = |image: &memory::Image| if image.is_georam() { "GeoRAM" } else { "REU" };
        editor.activity = match &op {
            Operation::Restore(image) => format!("Restore {}", kind(image)),
            Operation::Load(image) => format!("Load {}", kind(image)),
            Operation::Clear(format) => format!("Clear {}", format.label()),
            Operation::SaveGeoRam => "Save GeoRAM".into(),
            Operation::Save => "Save REU".into(),
            Operation::OpenBackup => "Choose a recovery image".into(),
            Operation::OpenLocal | Operation::OpenRemote(_) => "Open expansion image".into(),
        };
        editor.transfer = Some(rx);
        editor.bytes = None;
        editor.cancel = Arc::new(AtomicBool::new(false));
        let cancel = editor.cancel.clone();
        self.message = match &op {
            Operation::SaveGeoRam => "Choose where to save the GeoRAM image…",
            Operation::Save => "Choose where to save the REU image…",
            Operation::OpenLocal => "Choose an expansion image…",
            Operation::OpenBackup => "Choose a full-size backup…",
            Operation::OpenRemote(_) => "Reading the Ultimate image…",
            Operation::Restore(_) | Operation::Load(_) | Operation::Clear(_) => {
                "Checking expansion settings…"
            }
        }
        .into();
        self.error = false;
        std::thread::spawn(move || {
            let monitor = &memory::Monitor {
                cancelled: cancel.clone(),
                report: &|update| {
                    if tx.send(Transfer::Progress(update)).is_err() {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    ctx.request_repaint();
                },
            };
            let ready = |r: Result<memory::Image, String>| match r {
                Ok(image)
                    if open_backup
                        && memory::capacity(&snapshot).ok() != Some(image.byte_count() as u64) =>
                {
                    Transfer::Finished(Err(
                        "Restore requires a backup matching the entire configured memory size."
                            .into(),
                    ))
                }
                Ok(image) => Transfer::Ready(image, open_backup),
                Err(e) => Transfer::Finished(Err(e)),
            };
            let result = match op {
                Operation::OpenLocal | Operation::OpenBackup => {
                    match memory::mode(&snapshot).and_then(|mode| {
                        monkey_commander_infra::pick::expansion_open(
                            mode,
                            open_backup.then_some(backups.as_path()),
                        )
                    }) {
                        Err(e) => Transfer::Finished(Err(e)),
                        Ok(Some(path)) => ready(memory::Image::local(&path, &snapshot, monitor)),
                        Ok(None) => Transfer::Finished(Ok("Load cancelled.".into())),
                    }
                }
                Operation::OpenRemote(path) => ready(memory::Image::ultimate(
                    &target.client,
                    &target.site,
                    &path,
                    &snapshot,
                    monitor,
                )),
                Operation::Clear(format) => Transfer::Finished(memory::clear_verified(
                    &target.client,
                    &target.site,
                    &snapshot,
                    format,
                    &backups,
                    monitor,
                )),
                Operation::Load(image) | Operation::Restore(image) => {
                    Transfer::Finished(memory::load_verified(
                        &target.client,
                        &target.site,
                        &snapshot,
                        &image,
                        &backups,
                        monitor,
                    ))
                }
                Operation::Save | Operation::SaveGeoRam => {
                    let format = if matches!(op, Operation::SaveGeoRam) {
                        BackupFormat::GeoRam
                    } else {
                        BackupFormat::Reu
                    };
                    let extension = format.extension();
                    Transfer::Finished(match monkey_commander_infra::pick::expansion_save(format) {
                        Err(e) => Err(e),
                        Ok(None) => Ok("Save cancelled.".into()),
                        Ok(Some((path, replace)))
                            if path
                                .extension()
                                .is_some_and(|s| s.eq_ignore_ascii_case(extension)) =>
                        {
                            memory::export(
                                &target.client,
                                &target.site,
                                &snapshot,
                                &path,
                                replace,
                                monitor,
                            )
                        }
                        Ok(Some(_)) => Err(format!("Choose a .{extension} filename.")),
                    })
                }
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn show_reu(&mut self, ui: &mut Ui, settings: &config::Settings) {
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        ui.horizontal(|ui| {
            icon(ui, Glyph::Microchip, BLUE(), 21.);
            ui.heading("REU and GeoRAM");
            if let Some(state) = &self.state {
                ui.weak(format!("FW {}", state.snapshot.firmware));
            }
        });
        ui.label(target_label(&self.target));
        ui.separator();
        if self.busy() {
            if let Some(editor) = &self.reu
                && editor.transfer.is_some()
            {
                ui.strong(&editor.activity);
                if let Some(step) = editor.step {
                    ui.label(match step {
                        WriteStep::Backup => "1 of 3 · Back up all memory",
                        WriteStep::Dma => "2 of 3 · Write expansion memory via DMA",
                        WriteStep::Verify => "3 of 3 · Verify the full image",
                    });
                }
            }
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add(egui::Label::new(&self.message).wrap());
            });
            if let Some(editor) = &self.reu
                && editor.transfer.is_some()
            {
                if let Some((done, total)) = editor.bytes {
                    ui.add(egui::ProgressBar::new(done as f32 / total as f32).show_percentage());
                    ui.label(format!("{done} of {total} bytes"));
                }
                let cancelling = editor.cancel.load(Ordering::Relaxed);
                if cancelling {
                    ui.label(match editor.step {
                        Some(WriteStep::Dma) => "Cancelling… Waiting for the Ultimate to finish any pending DMA writes.",
                        Some(WriteStep::Backup | WriteStep::Verify) => "Cancelling… Waiting for the current command and cleanup.",
                        None => "Cancelling… Close any open file picker and wait for cleanup.",
                    });
                } else if ui.button("Cancel transfer").clicked() {
                    editor.cancel.store(true, Ordering::Relaxed);
                }
                ui.small(match editor.step {
                    Some(WriteStep::Backup) => "The C64 keeps running. Cancelling here stops before DMA.",
                    Some(WriteStep::Dma) => "Cancellation takes effect between DMA commands. Memory may be partially written and unverified.",
                    Some(WriteStep::Verify) => "DMA finished. Cancelling leaves the written memory unverified.",
                    None => "The C64 keeps running. This operation does not write expansion memory.",
                });
                if editor.step == Some(WriteStep::Dma) {
                    ui.small(if cancelling { DMA_TIMEOUT_HINT } else { DMA_STREAM_HINT });
                }
                if editor.backup_ready
                    && let Some(image) = &editor.recovery
                {
                    ui.label(format!("Recovery image · {}", image.source()));
                }
                editor.show_diagnostics(ui);
            }
            return;
        }
        let editor = self.reu.as_mut().unwrap();
        let mut job = None;
        let mut transfer = None;
        if let Some(state) = &self.state
            && editor.browser.is_some()
        {
            if let Some(op) = editor.picker(ui, &self.target, state) {
                self.start_transfer(ui.ctx(), op);
            }
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(state) = &self.state
                && editor.clear_review.is_some()
            {
                transfer =
                    editor.review_clear(ui, &self.folder.with_file_name("REU backups"), state);
                return;
            }
            if let Some(state) = &self.state
                && editor.image.is_some()
            {
                transfer =
                    editor.review_load(ui, &self.folder.with_file_name("REU backups"), state);
                return;
            }
            if let Some(state) = &self.state
                && let Some(op) = editor.review
            {
                job = editor.review(ui, state, op);
                return;
            }
            let supported = self
                .state
                .as_ref()
                .is_some_and(|s| category(s, MODE).is_some());
            if let Some(state) = &self.state {
                if supported {
                    if editor.wants_georam(state) {
                        show_compatibility(ui, state);
                    }
                    editor.form(ui, state, &self.target);
                } else {
                    ui.label("This firmware did not report RAM Expansion Unit settings.");
                }
            }
            let dirty = !editor.changes.is_empty();
            let valid = self.state.as_ref().is_some_and(|state| editor.valid(state));
            if self.state.is_some() && dirty && !valid {
                ui.colored_label(RED, "Choose a valid absolute .reu path on the Ultimate.");
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .button("Refresh")
                    .on_hover_text("Discard edits and read device settings")
                    .clicked()
                {
                    job = Some(Job::Read);
                }
                if ui
                    .add_enabled(dirty && valid, egui::Button::new("Apply"))
                    .on_disabled_hover_text(if dirty {
                        "Choose a valid absolute .reu path on the Ultimate."
                    } else {
                        "Edit a setting before applying changes."
                    })
                    .clicked()
                {
                    editor.review = Some(Op::Apply);
                }
                if ui
                    .add_enabled(supported && !dirty, egui::Button::new("Save to flash…"))
                    .on_disabled_hover_text(if supported {
                        "Apply or discard edits first."
                    } else {
                        "Refresh to check whether the firmware offers expansion settings."
                    })
                    .clicked()
                {
                    editor.review = Some(Op::SaveFlash);
                }
            });
            ui.small("Apply is temporary. Save to flash persists all device settings.");
            if let Some(state) = &self.state {
                transfer = editor.transfer_controls(ui, state, &self.target, dirty);
            }
            if self.error {
                ui.colored_label(RED, &self.message);
            } else {
                ui.label(&self.message);
            }
            editor.show_diagnostics(ui);
        });
        if let Some(op) = transfer {
            self.start_transfer(ui.ctx(), op);
        } else if let Some(job) = job {
            self.start(ui.ctx(), job, self.target.profile_values(settings));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_device() -> (UltimateTarget, Current) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for payload in [
                r#"{"errors":[],"product":"C64 Ultimate","firmware_version":"1.2.1"}"#,
                r#"{"errors":[],"categories":["C64 and Cartridge Settings"]}"#,
                r#"{"errors":[],"C64 and Cartridge Settings":{
                    "RAM Expansion Unit":{"current":"Disabled","values":["Disabled","Enabled","GeoRAM Mode"]},
                    "REU Size":{"current":"2 MB","values":["2 MB","8 MB"]},
                    "REU Preload":{"current":"Disabled","values":["Disabled","Enabled"]},
                    "REU Preload Image":{"current":"/Usb0/preload.reu"},
                    "REU Preload Offset":{"current":"128 KB","values":["0 KB","128 KB"]},
                    "Command Interface":{"current":"Disabled","values":["Disabled","Enabled"]}
                }}"#,
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                for line in BufReader::new(&socket).lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                )
                .unwrap();
            }
        });
        let client = Arc::new(UltimateClient::new("127.0.0.1", port, "").unwrap());
        let state = client.configuration().unwrap();
        server.join().unwrap();
        let target = UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
            name: "Test".into(),
            http_port: port,
            client,
        };
        (target, state)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_reu_and_georam_file_actions_require_applied_settings() {
        use egui::{Event, PointerButton};

        let (target, mut state) = test_device();
        let cat = category(&state, MODE).unwrap().to_owned();
        for mode in ["Enabled", "GeoRAM Mode", "Disabled"] {
            state
                .snapshot
                .settings
                .get_mut(&cat)
                .unwrap()
                .insert(MODE.into(), mode.into());
            let load = if mode == "GeoRAM Mode" {
                "Load GeoRAM image…"
            } else {
                "Load image…"
            };
            for dirty in [false, true] {
                let ctx = egui::Context::default();
                let mut editor = Editor::default();
                let mut time = 0.;
                // Collect the requested operation without starting a picker or transfer.
                let mut frame = |events| {
                    time += 0.2;
                    let mut op = None;
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 400.))),
                            time: Some(time),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            op = editor.transfer_controls(ui, &state, &target, dirty);
                        },
                    );
                    out.textures_delta.clear();
                    (op, out.shapes)
                };
                let mut click = |label: &str| {
                    frame(vec![]);
                    let pos = frame(vec![])
                        .1
                        .iter()
                        .find_map(|s| {
                            let egui::Shape::Text(t) = &s.shape else {
                                return None;
                            };
                            let center = t.pos + t.galley.size() * 0.5;
                            (t.galley.job.text == label && s.clip_rect.contains(center))
                                .then_some(center)
                        })
                        .unwrap_or_else(|| panic!("Missing {label} in {mode}"));
                    let button = |pressed| Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Default::default(),
                    };
                    assert!(
                        frame(vec![Event::PointerMoved(pos), button(true)])
                            .0
                            .is_none()
                    );
                    frame(vec![button(false)]).0
                };
                if mode != "GeoRAM Mode" {
                    assert!(matches!(
                        (dirty, click("Save image…")),
                        (false, Some(Operation::Save)) | (true, None)
                    ));
                }
                if mode != "Enabled" {
                    assert!(matches!(
                        (dirty, click("Save GeoRAM image…")),
                        (false, Some(Operation::SaveGeoRam)) | (true, None)
                    ));
                }
                assert!(click(load).is_none());
                if dirty {
                    assert!(!egui::Popup::is_any_open(&ctx));
                    continue;
                }
                assert!(matches!(
                    click("PC or SMB share…"),
                    Some(Operation::OpenLocal)
                ));
                assert!(click(load).is_none());
                assert!(matches!(
                    click("Saved backups…"),
                    Some(Operation::OpenBackup)
                ));
            }
        }
    }

    #[test]
    fn reu_editor_shows_device_choices_and_tracks_only_changes() {
        let (target, state) = test_device();
        let mut p = Configuration::new(target, PathBuf::new());
        let cat = category(&state, MODE).unwrap();
        let mut editor = Editor::default();
        editor.edit(&state, cat, MODE, "GeoRAM Mode".into());
        assert!(editor.valid(&state));
        assert_eq!(editor.changes[cat].len(), 1);
        editor.edit(&state, cat, MODE, "Disabled".into());
        assert!(editor.changes.is_empty());
        p.reu = Some(editor);
        p.state = Some(state);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let settings = config::Settings::default();
        let render = |p: &mut Configuration| {
            let mut labels = Vec::new();
            for _ in 0..3 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(590., 620.))),
                        ..Default::default()
                    },
                    |ui| p.show(ui, &settings, 0),
                );
                out.textures_delta.clear();
                labels.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        let rect = Rect::from_min_size(t.pos, t.galley.size());
                        if shape.clip_rect.contains_rect(rect) {
                            labels.push(t.galley.job.text.clone());
                        }
                    }
                }
            }
            labels
        };
        let labels = render(&mut p);
        for label in [
            "REU",
            "GeoRAM",
            "2 MB",
            "128 KB",
            "Browse…",
            "Command Interface",
            "Refresh",
            "Apply",
            "Save to flash…",
            "Save GeoRAM image…",
            "Save image…",
            "Load image…",
            "Clear memory…",
        ] {
            assert!(
                labels.iter().any(|s| s == label),
                "Missing {label}: {labels:?}"
            );
        }

        p.reu.as_mut().unwrap().clear_review =
            Some((2097152, Mode::Disabled, BackupFormat::GeoRam));
        let disabled = render(&mut p);
        for label in [
            "Clear all shared expansion memory?",
            "REU (.reu)",
            "GeoRAM (.georam)",
            "Back up, clear and verify",
        ] {
            assert!(disabled.iter().any(|s| s == label), "Missing {label}");
        }
        p.reu.as_mut().unwrap().clear_review = None;

        let current = p.state.as_mut().unwrap();
        let fields = current
            .snapshot
            .settings
            .get_mut("C64 and Cartridge Settings")
            .unwrap();
        fields.insert("Cartridge".into(), "Action Replay".into());
        let editor = p.reu.as_mut().unwrap();
        editor.edit(
            current,
            "C64 and Cartridge Settings",
            MODE,
            "GeoRAM Mode".into(),
        );
        assert!(editor.wants_georam(current));
        editor.review = Some(Op::Apply);
        assert!(render(&mut p).iter().any(|s| s.contains("Action Replay")));
        p.reu.as_mut().unwrap().refresh();
        p.state
            .as_mut()
            .unwrap()
            .snapshot
            .settings
            .get_mut("C64 and Cartridge Settings")
            .unwrap()
            .insert(MODE.into(), "GeoRAM Mode".into());
        let geo = render(&mut p);
        assert!(geo.iter().any(|s| s == "Save GeoRAM image…"));
        assert!(geo.iter().any(|s| s == "Load GeoRAM image…"));
        assert!(geo.iter().any(|s| s == "Clear GeoRAM…"));
        p.reu.as_mut().unwrap().clear_review = Some((2097152, Mode::GeoRam, BackupFormat::GeoRam));
        let confirmation = render(&mut p);
        assert!(confirmation.iter().any(|s| s == "Clear all GeoRAM memory?"));
        assert!(confirmation.iter().any(|s| s.contains(".georam recovery")));
        assert!(confirmation.iter().any(|s| s.contains("Action Replay")));
        assert!(confirmation.iter().any(|s| s.contains("Stream → Stop stream")));
        p.reu.as_mut().unwrap().clear_review = None;
        assert!(geo.iter().any(|s| s.contains("may override GeoRAM")));
        assert!(!geo.iter().any(|s| matches!(
            s.as_str(),
            "Save image…" | "Load image…" | "Clear memory…" | "Restore backup…"
        )));

        let (tx, rx) = mpsc::channel();
        p.reu.as_mut().unwrap().transfer = Some(rx);
        tx.send(Transfer::Progress(memory::Update::Step(WriteStep::Backup)))
            .unwrap();
        tx.send(Transfer::Progress(memory::Update::Stage("Backup".into())))
            .unwrap();
        tx.send(Transfer::Progress(memory::Update::Bytes {
            done: 32768,
            total: 131072,
        }))
        .unwrap();
        p.poll_transfer(&ctx);
        assert!(p.busy());
        assert_eq!(p.message, "Backup");
        let progress = render(&mut p);
        assert!(progress.iter().any(|s| s.contains("1 of 3")));
        assert!(progress.iter().any(|s| s == "Cancel transfer"));
        assert_eq!(p.reu.as_ref().unwrap().bytes, Some((32768, 131072)));
        tx.send(Transfer::Progress(memory::Update::Stage(
            "Verification".into(),
        )))
        .unwrap();
        p.poll_transfer(&ctx);
        assert_eq!(p.reu.as_ref().unwrap().bytes, None);
        tx.send(Transfer::Finished(Err(
            "Expansion transfer cancelled.".into()
        )))
        .unwrap();
        p.poll_transfer(&ctx);
        assert!(!p.busy());
        assert!(!p.error);

        let path = std::env::temp_dir().join(format!(
            "mc-test-{}-{}.georam",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        std::fs::File::create_new(&path)
            .unwrap()
            .set_len(2097152)
            .unwrap();
        let saved = Arc::new(
            memory::Image::local(
                &path,
                &p.state.as_ref().unwrap().snapshot,
                &memory::Monitor::default(),
            )
            .unwrap(),
        );
        std::fs::remove_file(&path).unwrap();
        let (tx, rx) = mpsc::channel();
        p.reu.as_mut().unwrap().transfer = Some(rx);
        tx.send(Transfer::Progress(memory::Update::Step(WriteStep::Dma)))
            .unwrap();
        tx.send(Transfer::Progress(memory::Update::Stage("Writing".into())))
            .unwrap();
        tx.send(Transfer::Progress(memory::Update::Backup(saved.clone())))
            .unwrap();
        p.poll_transfer(&ctx);
        let writing = render(&mut p);
        assert!(writing.iter().any(|s| s.contains("2 of 3")));
        assert!(writing.iter().any(|s| s.contains("Stream → Stop stream")));
        p.reu.as_ref().unwrap().cancel.store(true, Ordering::Relaxed);
        let waiting = render(&mut p);
        assert!(p.busy());
        assert!(waiting.iter().any(|s| s.contains("pending DMA writes")));
        assert!(waiting.iter().any(|s| s.contains("partially written and unverified")));
        assert!(!waiting.iter().any(|s| s == "Cancel transfer" || s.contains("file picker")));
        tx.send(Transfer::Finished(Err("DMA timed out".into()))).unwrap();
        p.poll_transfer(&ctx);
        assert!(!p.busy() && p.error);
        assert_eq!(p.message, "DMA timed out");

        let (tx, rx) = mpsc::channel();
        let editor = p.reu.as_mut().unwrap();
        editor.refresh();
        editor.transfer = Some(rx);
        p.error = false;
        tx.send(Transfer::Progress(memory::Update::Step(WriteStep::Verify)))
            .unwrap();
        tx.send(Transfer::Progress(memory::Update::Stage("Verifying".into())))
            .unwrap();
        p.poll_transfer(&ctx);
        let verifying = render(&mut p);
        assert!(verifying.iter().any(|s| s.contains("3 of 3")));
        assert!(verifying.iter().any(|s| s.contains("written memory unverified")));
        tx.send(Transfer::Finished(Err("Verification interrupted".into())))
            .unwrap();
        p.poll_transfer(&ctx);
        assert!(p.error);
        let editor = p.reu.as_mut().unwrap();
        editor.refresh();
        assert!(Arc::ptr_eq(editor.recovery.as_ref().unwrap(), &saved));
        editor.reviewing_backup = true;
        editor.image = Some(saved);
        let restore = render(&mut p);
        assert!(restore.iter().any(|s| s == "Restore GeoRAM backup?"));
        assert!(restore.iter().any(|s| s.contains("pending writes to finish before restoring")));
        assert!(restore.iter().any(|s| s.contains("Action Replay")));
    }

    #[test]
    fn reu_picker_only_lists_folders_and_images() {
        assert!(selectable("Games", true, Mode::GeoRam));
        assert!(selectable("Game 1.ReU", false, Mode::Reu));
        assert!(selectable("disk.GeoRAM", false, Mode::GeoRam));
        assert!(selectable("disk.GeoRAM", false, Mode::Disabled));
        assert!(!selectable("disk.GeoRAM", false, Mode::Reu));
        assert!(!selectable("disk.reu", false, Mode::GeoRam));
        for name in ["..", ".", "x/y.reu", "x\\y.reu", "x.prg", "a\nb.reu"] {
            assert!(!selectable(name, false, Mode::Disabled));
        }
        assert_eq!(label(MODE, &Value::from("GeoRAM Mode")), "GeoRAM");
        assert_eq!(label(MODE, &Value::from("Future mode")), "Future mode");
    }
}
