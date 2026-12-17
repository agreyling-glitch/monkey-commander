//! Configuration files are inert until a reviewed selection is confirmed.
use super::*;
mod reu;
use monkey_commander_infra::pick::ultimate_json;
use monkey_commander_infra::ultimate::configuration::{
    Action as Op, Current, Local, Snapshot, Values,
};
use std::collections::BTreeSet;

const PC: &str = "Live View · PC";
type Keys = BTreeSet<(String, String)>;
type Library = Vec<(PathBuf, Snapshot)>;
struct ResultData {
    state: Current,
    library: Library,
    message: String,
    applied: Local,
    saved: Option<PathBuf>,
}
enum Job {
    Read,
    Capture(String, String, bool, Option<PathBuf>),
    Change(Op, Snapshot, Values, Local),
}
#[derive(Clone, Copy, PartialEq)]
enum Confirm {
    Device(Op),
    Delete,
}
pub(in crate::app) struct Configuration {
    target: UltimateTarget,
    reu: Option<reu::Editor>,
    folder: PathBuf,
    state: Option<Current>,
    library: Library,
    selected: Option<(Option<PathBuf>, Snapshot)>,
    pending: Option<Receiver<Result<ResultData, String>>>,
    checked: Keys,
    name: String,
    description: String,
    include_pc: bool,
    differences: bool,
    filter: String,
    page: Page,
    confirm: Option<Confirm>,
    focus: bool,
    message: String,
    error: bool,
}

// Older profile files carry no separate recovery flag.
fn is_recovery(s: &Snapshot) -> bool {
    s.name.strip_prefix("Recovery · ") == Some(s.created.as_str())
        && s.description.starts_with("Automatic backup before ")
}

pub(in crate::app) fn library(dir: &Path) -> Result<Library, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut profiles = vec![];
    for item in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        let path = item.path();
        if item.file_type().is_ok_and(|t| t.is_file())
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            && let Ok(snapshot) = load_profile(&path)
        {
            profiles.push((path, snapshot));
        }
    }
    profiles.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(profiles)
}

fn load_profile(path: &Path) -> Result<Snapshot, String> {
    let mut snapshot = Snapshot::load(path)?;
    if snapshot.name.trim().is_empty() {
        snapshot.name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    Ok(snapshot)
}

impl MonkeyCommanderApp {
    pub(in crate::app) fn open_configuration(&mut self, ctx: &egui::Context, target: UltimateTarget) {
        self.open_settings_window(ctx, target, false);
    }

    pub(super) fn open_reu(&mut self, ctx: &egui::Context, target: UltimateTarget) {
        self.open_settings_window(ctx, target, true);
    }

    fn open_settings_window(&mut self, ctx: &egui::Context, target: UltimateTarget, reu: bool) {
        let slot = if reu { &mut self.ultimate_reu } else { &mut self.ultimate_config };
        if let Some(panel) = slot {
            panel.focus = true;
            if !Arc::ptr_eq(&panel.target.client, &target.client) {
                self.toast("Close the other Ultimate configuration window first.", true);
            }
            return;
        }
        let Some(root) = config::config_root() else {
            self.toast("No local profile folder available.", true);
            return;
        };
        let mut panel = Configuration::new(
            target,
            root.join("Monkey Commander").join("Ultimate profiles"),
        );
        panel.start(ctx, Job::Read, self.settings.live_profile());
        if reu {
            panel.reu = Some(Default::default());
        }
        *slot = Some(panel);
    }

    pub(in crate::app) fn configuration_ui(&mut self, ctx: &egui::Context) {
        if let Some(message) = self.ultimate_sessions.iter().find_map(|t| {
            t.client
                .firmware_notice()
                .map(|s| format!("{} · {s}", t.name))
        }) {
            self.toast(message, false);
        }
        self.settings_window(ctx, false);
        self.settings_window(ctx, true);
    }

    fn settings_window(&mut self, ctx: &egui::Context, reu: bool) {
        let slot = if reu { &mut self.ultimate_reu } else { &mut self.ultimate_config };
        let Some(mut p) = slot.take() else {
            return;
        };
        let connected = self
            .ultimate_sessions
            .iter()
            .any(|t| Arc::ptr_eq(&t.client, &p.target.client));
        p.poll_transfer(ctx);
        if !connected && !p.busy() {
            return;
        }
        if let Some(rx) = &p.pending {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(_) => Some(Err(
                    "Configuration worker stopped. Refresh to check the device.".into(),
                )),
            };
            if let Some(result) = result {
                p.pending = None;
                match result {
                    Err(e) => {
                        p.state = None;
                        p.fail(e);
                        p.reload_library();
                    }
                    Ok(data) => {
                        if let Some(editor) = &mut p.reu {
                            editor.refresh();
                        }
                        p.state = Some(data.state);
                        p.library = data.library;
                        if let Some(path) = data.saved
                            && let Some((_, snapshot)) =
                                p.library.iter().find(|(key, _)| key == &path)
                        {
                            let stay = p.page == Page::Profiles;
                            p.select(Some(path), snapshot.clone());
                            if stay {
                                p.page = Page::Profiles;
                            }
                        }
                        p.message = data.message;
                        p.error = false;
                        p.checked.clear();
                        if !data.applied.is_empty() {
                            if let Err(e) = self.settings.apply_live_profile(&data.applied) {
                                p.fail(e);
                            } else {
                                let active = match &mut self.modal {
                                    Modal::Ultimate(d) if d.live_screen.is_some() => {
                                        Some(d.as_mut())
                                    }
                                    _ => self.detached_ultimate.as_deref_mut(),
                                };
                                if let Some(screen) = active.and_then(|d| d.live_screen.as_mut()) {
                                    screen.apply_profile(ctx, &self.settings);
                                }
                                self.save_settings();
                            }
                        }
                    }
                }
            }
        }
        let mut keep = true;
        let (name, id, size, min) = if reu {
            ("REU and GeoRAM", "ultimate-reu", vec2(620., 680.), vec2(460., 350.))
        } else {
            ("Configuration", "ultimate-config", vec2(940., 710.), vec2(640., 480.))
        };
        let title = format!("{name} — {}", target_label(&p.target));
        if ctx.embed_viewports() {
            egui::Window::new(title)
                .open(&mut keep)
                .collapsible(false)
                .default_size(if reu { size } else { vec2(900., 650.) })
                .show(ctx, |ui| p.show(ui, &self.settings, self.hwnd));
        } else {
            let builder = egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size(size)
                .with_min_inner_size(min)
                .with_visible(!crate::tray::window_hidden());
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of(id),
                builder,
                |ui, _| {
                    if ui.input(|i| i.viewport().close_requested()) {
                        if p.busy() {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        } else {
                            keep = false;
                            return;
                        }
                    }
                    if std::mem::take(&mut p.focus) {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    egui::CentralPanel::default().show(ui, |ui| p.show(ui, &self.settings, 0));
                },
            );
        }
        if keep || p.busy() {
            if reu {
                self.ultimate_reu = Some(p);
            } else {
                self.ultimate_config = Some(p);
            }
        }
    }
}

impl Configuration {
    fn new(target: UltimateTarget, folder: PathBuf) -> Self {
        Self {
            folder,
            target,
            reu: None,
            state: None,
            library: vec![],
            selected: None,
            pending: None,
            checked: Default::default(),
            name: String::new(),
            description: String::new(),
            include_pc: true,
            differences: true,
            filter: String::new(),
            page: Page::All,
            confirm: None,
            focus: true,
            message: String::new(),
            error: false,
        }
    }
    fn fail(&mut self, error: String) {
        self.error = true;
        self.message = error;
    }
    fn reload_library(&mut self) {
        match library(&self.folder) {
            Ok(list) => self.library = list,
            Err(e) => self.fail(e),
        }
    }
    fn start(&mut self, ctx: &egui::Context, job: Job, local: Local) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.confirm = None;
        self.message = match &job {
            Job::Read => "Reading device settings…",
            Job::Capture(..) => "Saving current settings…",
            Job::Change(..) => "Backing up and applying settings…",
        }
        .into();
        self.error = false;
        let client = self.target.client.clone();
        let dir = self.folder.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let run = || -> Result<ResultData, String> {
                let mut applied = Local::new();
                let mut saved = None;
                let (state, message) = match job {
                    Job::Read => (
                        client.configuration()?,
                        "Configuration refreshed.".to_owned(),
                    ),
                    Job::Capture(name, description, include, path) => {
                        let state = client.configuration()?;
                        let mut save = state.snapshot.clone();
                        save.name = name;
                        save.description = description;
                        if include {
                            save.live_view = local;
                        }
                        let dest = if let Some(path) = path {
                            save.save(&path, true)?;
                            path
                        } else {
                            let path = save.store(&dir)?;
                            saved = Some(path.clone());
                            path
                        };
                        (state, format!("Saved {}", dest.display()))
                    }
                    Job::Change(op, mut expected, changes, preferences) => {
                        expected.live_view = local;
                        let (state, path) =
                            client.change_configuration(op, &expected, &changes, &dir)?;
                        applied = preferences;
                        let note = match op {
                            Op::Apply => "Selected settings applied. Device changes are temporary.",
                            Op::SaveFlash => "Current device settings saved to flash.",
                            Op::ReloadFlash => "Reloaded device settings from flash.",
                            Op::Defaults => "Factory defaults loaded into memory.",
                        };
                        (state, format!("{note} Recovery copy: {}", path.display()))
                    }
                };
                Ok(ResultData {
                    state,
                    message,
                    applied,
                    saved,
                    library: library(&dir)?,
                })
            };
            let _ = tx.send(run());
            ctx.request_repaint();
        });
    }

    pub(in crate::app) fn select(&mut self, path: Option<PathBuf>, snapshot: Snapshot) {
        self.page = Page::All;
        self.name = snapshot.name.clone();
        self.description = snapshot.description.clone();
        self.selected = Some((path, snapshot));
        self.checked.clear();
        self.filter.clear();
        self.message = "Review differences and select the settings to apply.".into();
        self.error = false;
    }

    fn store_copy(&mut self, rename: bool) {
        let Some((path, snapshot)) = &self.selected else {
            return;
        };
        let mut copy = snapshot.clone();
        copy.name = self.name.trim().to_owned();
        copy.description = self.description.clone();
        let result = if rename && let Some(path) = path {
            copy.save(path, true).map(|_| path.clone())
        } else {
            copy.store(&self.folder)
        };
        match result {
            Ok(path) => {
                self.select(Some(path), copy);
                self.page = Page::Profiles;
                self.reload_library();
            }
            Err(e) => self.fail(e),
        }
    }

    fn show(&mut self, ui: &mut Ui, settings: &config::Settings, owner: isize) {
        if self.reu.is_some() {
            self.show_reu(ui, settings);
            return;
        }
        let local = settings.live_profile();
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing = vec2(7., 6.);
        ui.horizontal(|ui| {
            icon(ui, Glyph::Gear, BLUE(), 21.);
            ui.label(RichText::new("Configuration").font(semibold(18.)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.pending.is_some() {
                    ui.spinner();
                } else if self.confirm.is_none()
                    && tool(ui, Glyph::Refresh, "", true, false)
                        .on_hover_text("Refresh device settings")
                        .clicked()
                {
                    self.start(&ctx, Job::Read, local.clone());
                }
                if let Some(c) = &self.state {
                    ui.label(
                        RichText::new(format!("FW {}", c.snapshot.firmware))
                            .color(TEXT_SOFT())
                            .size(12.),
                    );
                    ui.separator();
                }
                ui.add(egui::Label::new(&self.target.site.host).truncate())
                    .on_hover_text(target_label(&self.target));
                let (r, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
                ui.painter().circle_filled(
                    r.center(),
                    4.,
                    if self.state.is_some() { GREEN } else { MUTED() },
                );
            });
        });
        ui.separator();
        if self.pending.is_some() {
            ui.centered_and_justified(|ui| {
                ui.label(&self.message);
            });
            return;
        }
        if let Some(c) = self.confirm {
            self.confirmation(ui, c, settings, &local);
            return;
        }
        let compact = ui.available_width() < 735.;
        ui.horizontal_wrapped(|ui| {
            ui.label("Compare with");
            let title = self
                .selected
                .as_ref()
                .map_or("Current device", |(_, s)| s.name.as_str());
            let mut pick = None;
            egui::ComboBox::from_id_salt("profiles")
                .width(if compact { 147. } else { 224. })
                .truncate()
                .selected_text(title)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.selected.is_none(), "Current device")
                        .clicked()
                    {
                        pick = Some(None);
                    }
                    for (i, (path, s)) in self.library.iter().enumerate() {
                        let active = self
                            .selected
                            .as_ref()
                            .is_some_and(|(p, _)| p.as_ref() == Some(path));
                        if ui
                            .selectable_label(active, &s.name)
                            .on_hover_text(format!(
                                "{} · {} · {}",
                                s.product, s.created, s.description
                            ))
                            .clicked()
                        {
                            pick = Some(Some(i));
                        }
                    }
                });
            if let Some(index) = pick {
                if let Some(i) = index {
                    let (p, s) = self.library[i].clone();
                    self.select(Some(p), s);
                } else {
                    self.selected = None;
                    self.checked.clear();
                    self.name.clear();
                    self.description.clear();
                    self.message.clear();
                    self.page = Page::All;
                    self.filter.clear();
                    self.error = false;
                }
            }

            if tool(
                ui,
                Glyph::Folder,
                "Profiles",
                true,
                self.page == Page::Profiles,
            )
            .clicked()
            {
                self.page = if self.page == Page::Profiles {
                    Page::All
                } else {
                    Page::Profiles
                };
            }
            if tool(
                ui,
                Glyph::Download,
                "Backup",
                self.state.is_some(),
                self.page == Page::Backup,
            )
            .clicked()
            {
                self.page = Page::Backup;
            }
            if tool(ui, Glyph::ArrowUp, "Restore", true, false)
                .on_hover_text("Open a JSON backup for comparison")
                .clicked()
                && let Some(path) = ultimate_json(owner, false)
            {
                self.open_backup(path, false);
            }
        });
        ui.separator();
        if self.error {
            ui.add(egui::Label::new(RichText::new(&self.message).color(RED)).wrap());
        } else if !self.message.is_empty()
            && !matches!(
                self.message.as_str(),
                "Configuration refreshed." | "Review differences and select the settings to apply."
            )
        {
            ui.add(egui::Label::new(RichText::new(&self.message).small()).truncate())
                .on_hover_text(&self.message);
        }
        let compare = self.selected.is_some();
        let rows = self
            .state
            .as_ref()
            .map(|state| rows(state, self.selected.as_ref().map(|(_, s)| s), &local))
            .unwrap_or_default();
        let eligible: Keys = rows
            .iter()
            .filter(|r| r.allowed)
            .map(|r| r.key.clone())
            .collect();
        self.checked.retain(|key| eligible.contains(key));
        let size = ui.available_size();
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let footer = Rect::from_min_max(
            pos2(area.left(), (area.bottom() - 48.).max(area.top())),
            area.max,
        );
        let body = Rect::from_min_max(area.min, pos2(area.right(), footer.top()));
        let rail = Rect::from_min_size(
            body.min,
            vec2(if compact { 144. } else { 174. }, body.height()),
        );
        let content = Rect::from_min_max(pos2(rail.right(), body.top()), body.max);
        ui.painter().rect_filled(rail, rad(7.), NAV_BG());
        ui.painter().rect_filled(footer, rad(7.), NAV_BG());
        let previous = self.target.client.previous_firmware().is_some();
        place(ui, egui::UiBuilder::new().max_rect(rail.shrink(7.)), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(rail));
            egui::ScrollArea::vertical()
                .id_salt("categories")
                .show(ui, |ui| {
                    ui.small("CATEGORIES");
                    for (page, title, glyph) in NAV {
                        let count = rows
                            .iter()
                            .filter(|r| page.includes(&r.key.0) && (!compare || r.changed))
                            .count();
                        let badge = if page == Page::Firmware && previous {
                            "!".into()
                        } else if page.inspector() {
                            count.to_string()
                        } else {
                            String::new()
                        };
                        if page == Page::Firmware {
                            ui.add_space(8.);
                            ui.separator();
                        }
                        if nav(ui, glyph, title, &badge, self.page == page).clicked() {
                            self.page = page;
                        }
                    }
                });
        });
        place(
            ui,
            egui::UiBuilder::new().max_rect(content.shrink2(vec2(12., 6.))),
            |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(content));
                if self.page.inspector() {
                    if self.state.is_none() {
                        ui.weak("Refresh to read the current device settings.");
                        return;
                    }
                    if let Some((_, s)) = &self.selected
                        && self.state.as_ref().is_some_and(|c| {
                            c.snapshot.product != s.product || c.snapshot.firmware != s.firmware
                        })
                    {
                        ui.colored_label(
                            BLUE(),
                            "Device or firmware differs. Review compatibility before applying.",
                        );
                    }
                    if let (Some(state), Some((_, snapshot))) = (&self.state, &self.selected) {
                        let matches = state.renamed_settings(snapshot);
                        if !matches.is_empty() {
                            let list = matches
                                .iter()
                                .map(|(cat, old, new)| format!("{cat} · {old} → {new}"))
                                .collect::<Vec<_>>()
                                .join("\n");
                            if ui
                                .button(format!(
                                    "Review a migrated copy · {} possible renames",
                                    matches.len()
                                ))
                                .on_hover_text(&list)
                                .clicked()
                            {
                                let copy = state.migrated_copy(snapshot);
                                self.select(None, copy);
                                self.message = format!(
                                    "Matched names in a separate copy. Review before applying. {list}"
                                );
                            }
                        }
                    }

                    ui.horizontal(|ui| {
                        let width =
                            (ui.available_width() - if compare { 165. } else { 0. }).max(90.);
                        ui.allocate_ui_with_layout(
                            vec2(width, 32.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                let has_text = !self.filter.is_empty();
                                let mut clear = false;
                                jb_field(
                                    ui,
                                    Id::unique("configuration-search"),
                                    &mut self.filter,
                                    "Find setting…",
                                    Glyph::Search,
                                    regular(13.),
                                    &[],
                                    |ui| {
                                        clear = has_text
                                            && jb_tool(ui, Glyph::Close, true, "Clear search")
                                                .clicked();
                                    },
                                );
                                if clear {
                                    self.filter.clear();
                                }
                            },
                        );
                        if compare {
                            ui.checkbox(&mut self.differences, "Differences only");
                        }
                    });
                    comparison(
                        ui,
                        rows,
                        &mut self.checked,
                        &self.filter,
                        self.differences && compare,
                        compare,
                        self.page,
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(("tools", self.page))
                        .show(ui, |ui| {
                            self.tools(ui, &local, owner);
                        });
                }
            },
        );
        place(
            ui,
            egui::UiBuilder::new()
                .max_rect(footer.shrink2(vec2(10., 5.)))
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                let count = self.checked.len();
                let review = egui::Button::new(
                    RichText::new(format!("Review ({count})"))
                        .font(semibold(13.))
                        .color(crate::theme::on_accent(BLUE())),
                )
                .fill(BLUE())
                .min_size(vec2(112., 32.));
                if ui.add_enabled(count > 0, review).clicked() {
                    self.confirm = Some(Confirm::Device(Op::Apply));
                }
                if ui
                    .add_enabled(count > 0, egui::Button::new("Clear"))
                    .clicked()
                {
                    self.checked.clear();
                }
                if compare
                    && ui
                        .add_enabled(!eligible.is_empty(), egui::Button::new("Select all"))
                        .on_hover_text("All compatible differences across every category")
                        .clicked()
                {
                    self.checked = eligible;
                }
                ui.with_layout(Layout::left_to_right(Align::Center),|ui|{
                icon(ui,Glyph::Check,TEAL,16.);
                ui.add(egui::Label::new(RichText::new("Recovery copy before applying").color(TEXT_SOFT()).size(12.)).truncate()).on_hover_text("A recovery profile is saved before settings change. Flash writes require separate confirmation.");
            });
            },
        );
    }

    fn tools(&mut self, ui: &mut Ui, local: &Local, owner: isize) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if tool(ui, Glyph::ArrowLeft, "Settings", true, false).clicked() {
                self.page = Page::All;
            }
            ui.heading(self.page.title());
        });
        ui.separator();
        match self.page {
            Page::Profiles => self.profiles(ui, local, owner),
            Page::Backup => {
                ui.label("Save the current device configuration as a JSON file.");
                ui.small("Network settings, credentials and SID sockets are excluded.");
                ui.add_space(8.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text("Backup name")
                        .char_limit(90),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.description)
                        .hint_text("Optional description")
                        .char_limit(350),
                );
                ui.checkbox(&mut self.include_pc, "Include Live View preferences");
                if btn(ui, "Save JSON…", BLUE(), crate::theme::on_accent(BLUE())).clicked()
                    && let Some(path) = ultimate_json(owner, true)
                {
                    self.start(
                        &ctx,
                        Job::Capture(
                            self.name.clone(),
                            self.description.clone(),
                            self.include_pc,
                            Some(path),
                        ),
                        local.clone(),
                    );
                }
            }
            Page::Firmware => {
                if let Some(c) = &self.state {
                    ui.strong(format!(
                        "{} · Firmware {}",
                        c.snapshot.product, c.snapshot.firmware
                    ));
                    ui.small(format!(
                        "{} categories · {}",
                        c.snapshot.settings.len(),
                        c.snapshot.created
                    ));
                    if !c.excluded.is_empty() {
                        ui.collapsing("Excluded categories", |ui| {
                            ui.label(c.excluded.join(", "));
                        });
                    }
                }
                if self.target.client.previous_firmware().is_none() {
                    ui.weak("No previous firmware snapshot for this device.");
                }
                if let Some(issue) = self.target.client.firmware_issue() {
                    ui.colored_label(RED, issue);
                }
                if let Some(previous) = self.target.client.previous_firmware() {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("Previous firmware · {}", previous.firmware));
                        ui.small(&previous.created);
                        if ui.button("Compare previous settings").clicked() {
                            self.select(None, (*previous).clone());
                        }
                    });
                }
                if let Some(current) = &self.state
                && ui
                    .button("Save pre-upgrade profile")
                    .on_hover_text(
                        "Read the device again and keep a named snapshot across future updates.",
                    )
                    .clicked()
            {
                let name = format!(
                    "Before upgrade · {} · {}",
                    current.snapshot.firmware,
                    chrono::Local::now().format("%Y-%m-%d %H:%M")
                );
                self.start(
                    &ctx,
                    Job::Capture(name, self.description.clone(), self.include_pc, None),
                    local.clone(),
                );
            }
            }
            Page::Flash => {
                ui.label("These commands affect every device setting, including network access.");
                for (op, title, help) in [
                    (
                        Op::SaveFlash,
                        "Save to flash",
                        "Replace startup settings with the current device configuration.",
                    ),
                    (
                        Op::ReloadFlash,
                        "Reload from flash",
                        "Discard unsaved changes and reload the startup settings.",
                    ),
                    (
                        Op::Defaults,
                        "Factory defaults",
                        "Reset the current settings in memory. You may lose network access.",
                    ),
                ] {
                    ui.add_space(10.);
                    ui.small(help);
                    let color = if op == Op::Defaults { RED } else { TEXT() };
                    if ui
                        .add_enabled(
                            self.state.is_some(),
                            egui::Button::new(RichText::new(title).color(color)),
                        )
                        .clicked()
                    {
                        self.confirm = Some(Confirm::Device(op));
                    }
                }
            }
            _ => {}
        }
    }
    fn open_backup(&mut self, path: PathBuf, importing: bool) {
        match load_profile(&path) {
            Ok(s) => {
                self.select(None, s);
                if importing {
                    self.page = Page::Profiles;
                }
            }
            Err(e) => self.fail(e),
        }
    }

    fn profile_rows(&self, ui: &mut Ui, recovery: bool) -> Option<(usize, bool)> {
        let mut action = None;
        for (i, (path, s)) in self
            .library
            .iter()
            .enumerate()
            .filter(|(_, (_, s))| is_recovery(s) == recovery)
        {
            let active = self.selected.as_ref().and_then(|(p, _)| p.as_ref()) == Some(path);
            ui.push_id(path, |ui| {
                ui.separator();
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), ui.spacing().interact_size.y),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if ui.button("Manage").clicked() {
                            action = Some((i, false));
                        }
                        let compare = ui.button("Compare").clicked();
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 27.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let label = ui
                                    .add(
                                        egui::Label::new(RichText::new(&s.name).strong().color(
                                            if active {
                                                BLUE()
                                            } else {
                                                ui.visuals().text_color()
                                            },
                                        ))
                                        .truncate()
                                        .sense(Sense::click())
                                        .halign(Align::Min),
                                    )
                                    .on_hover_text(format!(
                                        "{}\n{}\nDouble-click to compare",
                                        s.name,
                                        path.display()
                                    ));
                                if label.double_clicked() || compare {
                                    action = Some((i, true));
                                }
                            },
                        );
                    },
                );
                if !s.description.is_empty() {
                    ui.add(egui::Label::new(&s.description).truncate())
                        .on_hover_text(&s.description);
                }
                let date = chrono::DateTime::parse_from_rfc3339(&s.created)
                    .map(|t| {
                        t.with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                            .to_string()
                    })
                    .unwrap_or_else(|_| s.created.clone());
                ui.horizontal_wrapped(|ui| {
                    ui.small(format!(
                        "{}  ·  FW {}  ·  Captured {}",
                        s.product, s.firmware, date
                    ));
                    if let Some(c) = &self.state {
                        let (color, text) = if c.snapshot.product != s.product {
                            (BLUE(), "Different model")
                        } else if c.snapshot.firmware != s.firmware {
                            (BLUE(), "Different firmware")
                        } else {
                            (TEAL, "Firmware matches")
                        };
                        ui.label(RichText::new(text).color(color).small());
                    }
                });
            });
        }
        action
    }

    fn profiles(&mut self, ui: &mut Ui, local: &Local, owner: isize) {
        let ctx = ui.ctx().clone();
        let available = self.state.is_some();
        let top = ui.cursor().min;
        ui.horizontal_wrapped(|ui| {
            if let Some((path, s)) = &self.selected {
                ui.strong(format!(
                    "{} · {}",
                    if path.is_some() { "Manage" } else { "Import" },
                    s.name
                ));
                if ui.button("New profile").clicked() {
                    self.selected = None;
                    self.name.clear();
                    self.description.clear();
                    self.checked.clear();
                }
            } else {
                ui.strong("New profile");
            }
            if ui.button("Open JSON…").clicked()
                && let Some(path) = ultimate_json(owner, false)
            {
                self.open_backup(path, true);
            }
        });
        if self.selected.is_some() {
            ui.small("Edit the name and description below. Saving current settings creates a new profile.");
        }
        ui.checkbox(
            &mut self.include_pc,
            "Include Live View when saving current settings",
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Profile name")
                    .desired_width(184.)
                    .char_limit(90),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.description)
                    .hint_text("Optional description")
                    .desired_width(252.)
                    .char_limit(350),
            );
            let named = !self.name.trim().is_empty();
            if ui
                .add_enabled(
                    named && available,
                    egui::Button::new("Save current as profile"),
                )
                .clicked()
            {
                self.start(
                    &ctx,
                    Job::Capture(
                        self.name.trim().into(),
                        self.description.clone(),
                        self.include_pc,
                        None,
                    ),
                    local.clone(),
                );
            }
        });
        if let Some((path, s)) = &self.selected {
            let saved = path.is_some();
            let meta = format!(
                "{} · {} · {}  {}",
                s.product, s.firmware, s.created, s.description
            );
            ui.horizontal_wrapped(|ui| {
                let named = !self.name.trim().is_empty();
                if ui
                    .add_enabled(
                        named,
                        egui::Button::new(if saved {
                            "Duplicate"
                        } else {
                            "Import as profile"
                        }),
                    )
                    .clicked()
                {
                    self.store_copy(false);
                }
                if saved
                    && ui
                        .add_enabled(named, egui::Button::new("Rename / edit"))
                        .clicked()
                {
                    self.store_copy(true);
                }
                if ui.button("Export…").clicked()
                    && let Some(path) = ultimate_json(owner, true)
                    && let Some((_, snapshot)) = &self.selected
                {
                    match snapshot.save(&path, true) {
                        Ok(()) => {
                            self.error = false;
                            self.message = format!("Exported {}", path.display());
                        }
                        Err(e) => self.fail(e),
                    }
                }
                if saved && ui.button("Delete…").clicked() {
                    self.confirm = Some(Confirm::Delete);
                }
                ui.small(meta);
            });
        }
        ui.add_space(10.);
        let recovery = self.library.iter().filter(|(_, s)| is_recovery(s)).count();
        let saved = self.library.len() - recovery;
        ui.strong(format!("Saved profiles ({saved})"));
        if saved == 0 {
            ui.weak("No saved profiles yet. Enter a name and save current settings, or open a JSON backup and choose Import as profile.");
        }
        let mut action = self.profile_rows(ui, false);
        if recovery > 0 {
            ui.add_space(6.);
            egui::CollapsingHeader::new(format!("Recovery copies ({recovery})"))
                .id_salt("profile-recovery")
                .show(ui, |ui| {
                    action = action.or(self.profile_rows(ui, true));
                });
        }
        if let Some((index, compare)) = action {
            let (path, s) = self.library[index].clone();
            self.select(Some(path), s);
            if !compare {
                self.page = Page::Profiles;
                ui.scroll_to_rect(Rect::from_min_size(top, vec2(1., 1.)), Some(Align::Min));
            }
        }
        ui.add_space(10.);
        ui.separator();
        ui.strong("Profile storage");
        ui.small(format!(
            "Saved profiles: {saved}    ·    Recovery copies: {recovery}"
        ));
        let folder = self.folder.display().to_string();
        ui.add(egui::Label::new(&folder).wrap().selectable(true));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open folder").clicked()
                && let Err(e) = fsops::open_external(&self.folder)
            {
                self.fail(format!("Could not open profile folder: {e}"));
            }
            if ui.button("Copy path").clicked() {
                ctx.copy_text(folder);
                self.message = "Profile folder path copied.".into();
                self.error = false;
            }
        });
    }
}

impl Configuration {
    fn confirmation(
        &mut self,
        ui: &mut Ui,
        which: Confirm,
        settings: &config::Settings,
        local: &Local,
    ) {
        ui.separator();
        let text = match which {
            Confirm::Delete => "Delete this saved profile from this PC?",
            Confirm::Device(Op::Apply) => {
                "Apply the selected settings? Changes to drives may reload ROMs. Hardware changes can interrupt playback or require a reboot."
            }
            Confirm::Device(Op::SaveFlash) => {
                "Save ALL current device settings to flash? This replaces the complete startup configuration, including settings outside this backup."
            }
            Confirm::Device(Op::ReloadFlash) => {
                "Reload ALL settings from flash? Unsaved changes will be lost. This can interrupt the network connection or require a reboot."
            }
            Confirm::Device(Op::Defaults) => {
                "Reset ALL current settings to factory defaults? Network access may be lost. Saved flash settings remain unchanged until you save to flash."
            }
        };
        ui.heading(text);
        if which == Confirm::Delete
            && let Some((Some(path), _)) = &self.selected
        {
            ui.label(format!("This will delete the file {}", path.display()));
        }
        if let Some((_, snapshot)) = &self.selected
            && matches!(which, Confirm::Delete | Confirm::Device(Op::Apply))
        {
            ui.strong(format!("{} · {}", snapshot.name, snapshot.created));
        }
        if which != Confirm::Delete {
            ui.label("A recovery profile will be saved first. It cannot restore excluded settings, network credentials or previous flash contents.");
        }
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                self.confirm = None;
            }
            if ui
                .button(match which {
                    Confirm::Delete => "Delete profile",
                    Confirm::Device(Op::Defaults) => "Reset to defaults",
                    Confirm::Device(Op::Apply) => "Apply selected",
                    Confirm::Device(Op::SaveFlash) => "Save all to flash",
                    Confirm::Device(Op::ReloadFlash) => "Reload all",
                })
                .clicked()
            {
                self.confirm = None;
                match which {
                    Confirm::Delete => {
                        if let Some((Some(path), _)) = &self.selected {
                            match std::fs::remove_file(path) {
                                Ok(()) => {
                                    self.selected = None;
                                    self.checked.clear();
                                    self.name.clear();
                                    self.description.clear();
                                    self.reload_library();
                                    self.message = "Profile deleted.".into();
                                    self.error = false;
                                }
                                Err(e) => self.fail(e.to_string()),
                            }
                        }
                    }
                    Confirm::Device(op) => {
                        let Some(state) = &self.state else { return };
                        let mut changes = Values::new();
                        let mut pc = Local::new();
                        if op == Op::Apply {
                            let Some((_, s)) = &self.selected else { return };
                            for (cat, key) in &self.checked {
                                if cat == PC {
                                    pc.insert(key.clone(), s.live_view[key].clone());
                                } else {
                                    changes
                                        .entry(cat.clone())
                                        .or_default()
                                        .insert(key.clone(), s.settings[cat][key].clone());
                                }
                            }
                            if !pc.is_empty()
                                && let Err(e) = settings.clone().apply_live_profile(&pc)
                            {
                                self.fail(e);
                                return;
                            }
                        }
                        self.start(
                            ui.ctx(),
                            Job::Change(op, state.snapshot.clone(), changes, pc),
                            local.clone(),
                        );
                    }
                }
            }
        });
        if which == Confirm::Device(Op::Apply)
            && let (Some(state), Some((_, s))) = (&self.state, &self.selected)
        {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for r in rows(state, Some(s), local) {
                    if self.checked.contains(&r.key) {
                        ui.label(format!(
                            "{} / {}    {} → {}",
                            r.key.0, r.label, r.current, r.saved
                        ));
                    }
                }
            });
        }
    }
}

struct Row {
    key: (String, String),
    label: String,
    current: String,
    saved: String,
    allowed: bool,
    changed: bool,
}

fn pc_text(key: &str, value: &str) -> String {
    let labels: &[&str] = match key {
        "live_joysticks" => &["Port 1", "Port 2"],
        "live_audio" => &["Volume", "Balance", "Mono", "Swap", "Mute"],
        "live_picture" => &[
            "Sharp",
            "CRT",
            "Brightness",
            "Contrast",
            "Saturation",
            "Scanlines",
        ],
        "live_recording" => &["Displayed", "Heard", "Height"],
        _ => return value.replace('\t', " · "),
    };
    labels
        .iter()
        .zip(value.split('\t'))
        .map(|(k, v)| format!("{k} {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn rows(state: &Current, selected: Option<&Snapshot>, local: &Local) -> Vec<Row> {
    let mut result = vec![];
    let source = selected.unwrap_or(&state.snapshot);
    for (cat, items) in &source.settings {
        for (key, value) in items {
            let now = state.snapshot.settings.get(cat).and_then(|m| m.get(key));
            let changed = selected.is_some() && now != Some(value);
            result.push(Row {
                key: (cat.clone(), key.clone()),
                label: key.clone(),
                current: now.map_or_else(
                    || "Missing on device".into(),
                    |v| v.to_string().trim_matches('"').to_string(),
                ),
                saved: value.to_string().trim_matches('"').to_string(),
                changed,
                allowed: changed && state.accepts(cat, key, value),
            });
        }
    }
    if selected.is_some() {
        for (cat, items) in &state.snapshot.settings {
            for (key, value) in items {
                if source
                    .settings
                    .get(cat)
                    .is_some_and(|m| m.contains_key(key))
                {
                    continue;
                }
                result.push(Row {
                    key: (cat.clone(), key.clone()),
                    label: key.clone(),
                    current: value.to_string().trim_matches('"').to_owned(),
                    saved: "New · absent from backup".into(),
                    changed: true,
                    allowed: false,
                });
            }
        }
        result.sort_by(|a, b| a.key.cmp(&b.key));
    }
    for (key, value) in selected.map_or(local, |s| &s.live_view) {
        let now = local.get(key);
        let changed = selected.is_some() && now != Some(value);
        result.push(Row {
            key: (PC.into(), key.clone()),
            label: key.trim_start_matches("live_").replace('_', " "),
            current: now.map_or_else(|| "Unavailable".into(), |s| pc_text(key, s)),
            saved: pc_text(key, value),
            allowed: changed && now.is_some(),
            changed,
        });
    }
    result
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Page {
    All,
    Machine,
    Drives,
    Audio,
    Live,
    Firmware,
    Flash,
    Profiles,
    Backup,
}

const NAV: [(Page, &str, Glyph); 7] = [
    (Page::All, "All settings", Glyph::Columns),
    (Page::Machine, "Machine", Glyph::Microchip),
    (Page::Drives, "Drives", Glyph::Drive),
    (Page::Audio, "Audio & SID", Glyph::Music),
    (Page::Live, "Live View", Glyph::Desktop),
    (Page::Firmware, "Firmware", Glyph::Refresh),
    (Page::Flash, "Flash tools", Glyph::Gear),
];

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Backup => "Backup",
            Self::Profiles => "Profiles",
            _ => NAV.iter().find(|n| n.0 == self).map_or("", |n| n.1),
        }
    }
    fn inspector(self) -> bool {
        matches!(
            self,
            Self::All | Self::Machine | Self::Drives | Self::Audio | Self::Live
        )
    }
    fn includes(self, category: &str) -> bool {
        if self == Self::All {
            return true;
        }
        let name = category.to_ascii_lowercase();
        let page = if category == PC {
            Self::Live
        } else if ["drive", "iec", "tape", "disk"]
            .iter()
            .any(|s| name.contains(s))
        {
            Self::Drives
        } else if ["mixer", "audio", "sid ", "sound", "speaker"]
            .iter()
            .any(|s| name.contains(s))
        {
            Self::Audio
        } else {
            Self::Machine
        };
        page == self
    }
}
fn icon(ui: &mut Ui, g: Glyph, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    icons::glyph(ui.painter(), rect, g, color);
}
fn tool(ui: &mut Ui, g: Glyph, title: &str, enabled: bool, active: bool) -> Response {
    let space = egui::Atom::custom(egui::IdSalt::new("inspector-icon"), vec2(17., 16.));
    let button = if title.is_empty() {
        egui::Button::new("")
    } else {
        egui::Button::new((space, title))
    };
    let response = ui.add_enabled(enabled, button.selected(active).min_size(vec2(30., 30.)));
    let center = pos2(response.rect.left() + 15., response.rect.center().y);
    icons::glyph(
        ui.painter(),
        Rect::from_center_size(center, vec2(15., 15.)),
        g,
        if active {
            BLUE()
        } else if enabled {
            TEXT()
        } else {
            MUTED()
        },
    );
    response
}
fn nav(ui: &mut Ui, g: Glyph, title: &str, badge: &str, active: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, title));
    let p = ui.painter();
    if active || response.hovered() {
        p.rect_filled(r, rad(6.), if active { BLUE_SOFT() } else { TRACK() });
    }
    let color = if active { BLUE() } else { TEXT_SOFT() };
    let mid = r.center().y;
    icons::glyph(
        p,
        Rect::from_center_size(pos2(r.left() + 15., mid), vec2(15., 15.)),
        g,
        color,
    );
    p.text(
        pos2(r.left() + 29., mid),
        Align2::LEFT_CENTER,
        title,
        semibold(if r.width() < 142. { 11.5 } else { 13. }),
        color,
    );
    p.text(
        pos2(r.right() - 6., mid),
        Align2::RIGHT_CENTER,
        badge,
        regular(11.),
        if badge == "!" { BLUE() } else { color },
    );
    response
}

fn comparison(
    ui: &mut Ui,
    mut rows: Vec<Row>,
    checked: &mut Keys,
    filter: &str,
    differences: bool,
    compare: bool,
    page: Page,
) {
    let query = filter.trim().to_lowercase();
    rows.retain(|r| {
        page.includes(&r.key.0)
            && (!differences || r.changed)
            && (r.key.0.to_lowercase().contains(&query) || r.label.to_lowercase().contains(&query))
    });
    if rows.is_empty() {
        ui.add_space(18.);
        ui.weak(if differences && query.is_empty() {
            "No differences in this category."
        } else {
            "No matching settings."
        });
        return;
    }
    let width = (ui.available_width() - 21.).max(180.);
    let cell = |ui: &mut Ui, r: Rect, x: f32, end: f32, text: &str, color: Color32, bold: bool| {
        let rect = Rect::from_min_max(
            pos2(r.left() + x, r.top()),
            pos2(r.left() + end - 5., r.bottom()),
        );
        place(
            ui,
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                let font = if bold { semibold(12.) } else { regular(13.) };
                ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).truncate())
                    .on_hover_text(text);
            },
        );
    };
    let left = if compare { 34. } else { 10. };
    let now = if compare {
        left + (width - left) * 0.42
    } else {
        width * 0.5
    };
    let saved = if compare {
        now + (width - now) * 0.5
    } else {
        width
    };
    let (header, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
    ui.painter().rect_filled(header, rad(4.), NAV_BG());
    cell(ui, header, left, now, "Setting", TEXT_SOFT(), true);
    cell(ui, header, now, saved, "Current", TEXT_SOFT(), true);
    if compare {
        cell(ui, header, saved, width, "Saved", TEXT_SOFT(), true);
    }
    ui.spacing_mut().item_spacing.y = 1.;
    egui::ScrollArea::vertical()
        .id_salt(("configuration-table", page, filter, differences))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for items in rows.chunk_by(|a, b| a.key.0 == b.key.0) {
                let group = &items[0].key.0;
                let count = items.iter().filter(|r| r.allowed).count();
                let (bar, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
                if count > 0 {
                    let n = items
                        .iter()
                        .filter(|r| r.allowed && checked.contains(&r.key))
                        .count();
                    let mut all = n == count;
                    let toggle =
                        egui::Checkbox::new(&mut all, "").indeterminate(n > 0 && n < count);
                    if ui
                        .place(
                            Rect::from_center_size(
                                pos2(bar.left() + 16., bar.center().y),
                                vec2(20., 22.),
                            ),
                            toggle,
                        )
                        .on_hover_text("Select visible compatible changes")
                        .changed()
                    {
                        for row in items.iter().filter(|r| r.allowed) {
                            if all {
                                checked.insert(row.key.clone());
                            } else {
                                checked.remove(&row.key);
                            }
                        }
                    }
                }
                cell(ui, bar, left, width, group, BLUE(), true);
                for row in items {
                    let (r, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
                    let yes = checked.contains(&row.key);
                    if yes || ui.rect_contains_pointer(r) {
                        ui.painter().rect_filled(
                            r,
                            rad(4.),
                            if yes { BLUE_SOFT() } else { TRACK() },
                        );
                    }
                    if row.allowed {
                        let mut on = yes;
                        let box_rect = Rect::from_center_size(
                            pos2(r.left() + 16., r.center().y),
                            vec2(20., 22.),
                        );
                        if ui
                            .place(box_rect, egui::Checkbox::new(&mut on, ""))
                            .changed()
                        {
                            if on {
                                checked.insert(row.key.clone());
                            } else {
                                checked.remove(&row.key);
                            }
                        }
                    } else if row.changed {
                        cell(ui, r, 8., left, "—", MUTED(), false);
                        ui.interact(
                            Rect::from_min_size(r.min, vec2(26., 30.)),
                            ui.scope_id().with(&row.key),
                            Sense::hover(),
                        )
                        .on_hover_text(
                            "Unavailable, read-only or incompatible. This value will be skipped.",
                        );
                    }
                    cell(ui, r, left, now, &row.label, TEXT(), false);
                    cell(
                        ui,
                        r,
                        now,
                        saved,
                        &row.current,
                        if compare { TEXT_SOFT() } else { TEXT() },
                        false,
                    );
                    if compare {
                        cell(
                            ui,
                            r,
                            saved,
                            width,
                            &row.saved,
                            if row.allowed { BLUE() } else { TEXT_SOFT() },
                            row.allowed,
                        );
                    }
                    ui.painter()
                        .hline(r.x_range(), r.bottom(), Stroke::new(1., BORDER()));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_library_reopens_named_backups_and_ignores_unrelated_files() {
        let dir = std::env::temp_dir().join(format!(
            "mc-profiles-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        std::fs::create_dir(&dir).unwrap();
        let data = r#"{"version":1,"product":"Ultimate","firmware":"1.2.1","created":"2026-12-15T15:49:09Z","name":"Daily Driver","description":"","settings":{"Audio Mixer":{"Volume":1}}}"#;
        let backup = dir.join("Daily-Driver-configuration.json");
        std::fs::write(&backup, data).unwrap();
        std::fs::write(dir.join("Other.JSON"), data.replace("Daily Driver", "")).unwrap();
        std::fs::write(dir.join("other.json.bak"), data).unwrap();
        std::fs::write(dir.join("unrelated.json"), "{}").unwrap();
        let generated = Snapshot::load(&backup).unwrap().store(&dir).unwrap();
        for _ in 0..2 {
            let found = library(&dir).unwrap();
            assert_eq!(found.len(), 3);
            assert!(
                found
                    .iter()
                    .any(|(p, s)| p == &backup && s.name == "Daily Driver")
            );
            assert!(found.iter().any(|(p, _)| p == &generated));
            assert!(found.iter().any(|(_, s)| s.name == "Other"));
        }
        assert_eq!(std::fs::read_to_string(backup).unwrap(), data);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn inspector_resizes_filters_and_reviews_hidden_selections() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let items = (0..40)
                .map(|n| format!(r#""Volume {n}":{{"current":1,"min":0,"max":5}}"#))
                .collect::<Vec<_>>()
                .join(",");
            for payload in [
                r#"{"errors":[],"product":"Ultimate","firmware_version":"1.2.1"}"#.to_string(),
                r#"{"errors":[],"categories":["Audio Mixer"]}"#.into(),
                format!(r#"{{"errors":[],"Audio Mixer":{{{items}}}}}"#),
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
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
            name: "Test".into(),
            http_port: port,
            client,
        };
        let mut saved = state.snapshot.clone();
        saved.name = "Music".into();
        for value in saved.settings.get_mut("Audio Mixer").unwrap().values_mut() {
            *value = 3.into();
        }
        let mut panel = Configuration::new(target, PathBuf::new());
        panel.state = Some(state);
        let settings = config::Settings::default();
        for size in [
            vec2(640., 480.),
            vec2(640., 850.),
            vec2(940., 710.),
            vec2(1048., 776.),
            vec2(1800., 900.),
        ] {
            panel.library.clear();
            panel.select(None, saved.clone());
            panel.page = Page::All;
            panel.confirm = None;
            panel.checked.clear();
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let frame = |p: &mut Configuration, events| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                        ..Default::default()
                    },
                    |ui| p.show(ui, &settings, 0),
                );
                out.textures_delta.clear();
                out.shapes
                    .iter()
                    .filter_map(|s| {
                        if let egui::Shape::Text(t) = &s.shape {
                            let r = Rect::from_min_size(t.pos, t.galley.size());
                            if matches!(t.galley.job.text.as_str(), "Compare" | "Manage")
                                && s.clip_rect.contains(r.center())
                            {
                                assert!(
                                    r.right() + ctx.global_style().spacing.button_padding.x
                                        <= s.clip_rect.right().min(size.x) + 1.,
                                    "Clipped {} at {size:?}",
                                    t.galley.job.text
                                );
                            }
                            s.clip_rect
                                .contains(r.center())
                                .then(|| (t.galley.job.text.trim().to_owned(), r.center()))
                        } else {
                            None
                        }
                    })
                    .collect::<std::collections::HashMap<_, _>>()
            };
            let click = |p: &mut Configuration, label: &str| {
                let labels = frame(p, vec![]);
                let pos = *labels
                    .get(label)
                    .unwrap_or_else(|| panic!("Missing {label} at {size:?}: {labels:?}"));
                for pressed in [true, false] {
                    frame(
                        p,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                    );
                }
            };
            frame(&mut panel, vec![]);
            let labels = frame(&mut panel, vec![]);
            assert!(
                labels["Setting"].x < labels["Current"].x
                    && labels["Current"].x < labels["Saved"].x
            );
            assert!(labels["Review (0)"].y > size.y - 65.);
            click(&mut panel, "Select all");
            assert_eq!(panel.checked.len(), 40);
            click(&mut panel, "Drives");
            assert!(!frame(&mut panel, vec![]).contains_key("Volume 0"));
            click(&mut panel, "Profiles");
            assert!(frame(&mut panel, vec![]).contains_key("Save current as profile"));
            click(&mut panel, "Firmware");
            assert!(frame(&mut panel, vec![]).contains_key("Save pre-upgrade profile"));
            click(&mut panel, "Flash tools");
            assert!(frame(&mut panel, vec![]).contains_key("Reload from flash"));
            click(&mut panel, "Audio & SID");
            click(&mut panel, "Review (40)");
            assert!(matches!(panel.confirm, Some(Confirm::Device(Op::Apply))));
            click(&mut panel, "Cancel");
            assert!(panel.pending.is_none());
            if size.y >= 710. {
                click(&mut panel, "Profiles");
                click(&mut panel, "New profile");
                let empty = frame(&mut panel, vec![]);
                assert!(empty.contains_key("Saved profiles (0)"));
                assert!(empty.contains_key("Open folder"));
                assert!(empty.contains_key("Copy path"));
                let mut music = panel.state.as_ref().unwrap().snapshot.clone();
                music.name = "Music".into();
                let mut recovery = music.clone();
                recovery.name = format!("Recovery · {}", recovery.created);
                recovery.description = "Automatic backup before Apply".into();
                panel.library = vec![
                    ("profile-test.json".into(), music),
                    ("profile-backup.json".into(), recovery),
                ];
                let listed = frame(&mut panel, vec![]);
                for label in [
                    "Saved profiles (1)",
                    "Recovery copies (1)",
                    "Firmware matches",
                    "Music",
                ] {
                    assert!(listed.contains_key(label), "Missing {label}");
                }
                click(&mut panel, "Manage");
                assert_eq!(panel.name, "Music");
                assert!(frame(&mut panel, vec![]).contains_key("Duplicate"));
                click(&mut panel, "Compare");
                assert!(panel.page == Page::All);
                assert!(panel.pending.is_none());
            }
        }
    }

    #[test]
    fn configuration_live_profile_is_selective_and_rejects_injection() {
        let mut settings = config::Settings::default();
        settings.live_joysticks[0] = config::JoystickSource::Mouse(4);
        settings.live_audio.volume = 42;
        settings.live_capture.folder = Some("private".into());
        settings.live_capture.lossless_audio = true;
        let profile = settings.live_profile();
        assert!(!format!("{profile:?}").contains("private"));
        let mut dest = config::Settings::default();
        dest.apply_live_profile(&profile).unwrap();
        assert_eq!(dest.live_audio.volume, 42);
        assert_eq!(dest.live_joysticks[0], config::JoystickSource::Mouse(4));
        assert!(dest.live_capture.lossless_audio);
        assert!(dest.live_capture.folder.is_none());
        assert!(
            dest.apply_live_profile(&Local::from([(
                "live_audio".into(),
                "0\neditor\tbad".into()
            )]))
            .is_err()
        );
        assert!(
            dest.apply_live_profile(&Local::from([("live_capture".into(), "1\tpath".into())]))
                .is_err()
        );
        assert_eq!(dest.live_audio.volume, 42);
    }
}
