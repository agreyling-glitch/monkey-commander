use super::*;
use monkey_commander_infra::ultimate::firmware::{self as official, Package, Release};
use std::cmp::Ordering;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Cache {
    daily: bool,
    attempted: i64,
    checked: i64,
    release: Option<Release>,
    failed: bool,
}
impl Cache {
    fn due(&self, now: i64) -> bool {
        self.daily
            && (self.attempted == 0
                || now < self.attempted
                || now.saturating_sub(self.attempted) >= 86400)
    }
}
enum Outcome {
    Checked(Release),
    Downloaded(Arc<Package>),
    Copied(String),
}
#[derive(Default)]
pub(super) struct Center {
    file: Option<PathBuf>,
    cache: Cache,
    worker: Option<Receiver<Result<Outcome, String>>>,
    progress: &'static str,
    package: Option<Arc<Package>>,
    confirm: Option<String>,
    copied: Option<String>,
    error: Option<String>,
}
const CHECK: &str = "Checking commodore.net…";
const COPY: &str = "Copying and verifying the update on the SD card…";
impl Center {
    #[cfg(test)]
    pub(super) fn preview(&mut self, failed: bool) {
        self.cache.release = Some(Release {
            version: "1.2.2".into(),
            date: "Test date".into(),
            summary: "Test release notes".into(),
        });
        self.cache.failed = failed;
    }
    pub(super) fn load(folder: &Path) -> Self {
        let file = folder.parent().map(|dir| dir.join("firmware-check.json"));
        let cache = file
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Cache>(&b).ok())
            .filter(|c| c.release.as_ref().is_none_or(Release::valid))
            .unwrap_or_default();
        Self {
            file,
            cache,
            ..Default::default()
        }
    }
    fn persist(&mut self) {
        if let Some(path) = &self.file
            && let Err(e) = std::fs::write(path, serde_json::to_vec(&self.cache).unwrap())
        {
            self.error = Some(format!("Could not save update preferences. {e}"));
        }
    }
    pub(super) fn copying(&self) -> bool {
        self.worker.is_some() && self.progress != CHECK
    }
    fn run(
        &mut self,
        ctx: &egui::Context,
        progress: &'static str,
        task: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) {
        if self.worker.is_some() {
            return;
        }
        self.error = None;
        self.confirm = None;
        self.progress = progress;
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(task());
            ctx.request_repaint();
        });
    }
    fn check(&mut self, ctx: &egui::Context) {
        self.cache.attempted = chrono::Utc::now().timestamp();
        self.run(ctx, CHECK, || official::check().map(Outcome::Checked));
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.worker else { return };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Err(_) => Err("Firmware worker stopped.".into()),
            Ok(v) => v,
        };
        self.worker = None;
        match result {
            Ok(Outcome::Checked(r)) => {
                if self
                    .package
                    .as_ref()
                    .is_some_and(|p| p.version != r.version)
                {
                    self.package = None;
                    self.copied = None;
                }
                self.cache.checked = chrono::Utc::now().timestamp();
                self.cache.release = Some(r);
                self.cache.failed = false;
            }
            Ok(Outcome::Downloaded(p)) => {
                self.package = Some(p);
                self.copied = None;
            }
            Ok(Outcome::Copied(path)) => self.copied = Some(path),
            Err(e) => {
                if self.progress == CHECK {
                    self.cache.failed = true;
                }
                self.error = Some(format!("{} {e}", self.progress));
            }
        }
        if self.progress == CHECK {
            self.persist();
        }
    }
}

impl Configuration {
    pub(super) fn poll_updates(&mut self, ctx: &egui::Context, connected: bool) {
        self.updates.poll(ctx);
        if connected
            && self.updates.cache.daily
            && self.updates.worker.is_none()
            && self.updates.confirm.is_none()
            && self
                .state
                .as_ref()
                .is_some_and(|c| official::supported(&c.snapshot.product))
        {
            if self.updates.cache.due(chrono::Utc::now().timestamp()) {
                self.updates.check(ctx);
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(60));
        }
    }
    pub(super) fn update_available(&self) -> bool {
        self.state.as_ref().is_some_and(|c| {
            official::supported(&c.snapshot.product)
                && self
                    .updates
                    .cache
                    .release
                    .as_ref()
                    .and_then(|r| r.compare(&c.snapshot.firmware))
                    == Some(Ordering::Less)
        })
    }
    pub(super) fn firmware(&mut self, ui: &mut Ui, local: &Local, owner: isize) {
        let Some(c) = &self.state else {
            ui.label("Refresh device settings to read the installed version.");
            return;
        };
        let installed = c.snapshot.firmware.clone();
        let product = c.snapshot.product.clone();
        let supported = official::supported(&product);
        let mut backup = false;
        let u = &mut self.updates;
        let r = u.cache.release.clone();
        let idle = u.worker.is_none();
        let order = r.as_ref().and_then(|r| r.compare(&installed));
        let (status, color) = if !supported {
            ("Unsupported model", TEXT_SOFT())
        } else if u.cache.failed {
            ("Check failed", RED)
        } else if r.is_none() {
            ("Not checked", TEXT_SOFT())
        } else {
            match order {
                Some(Ordering::Less) => ("Update available", BLUE()),
                Some(Ordering::Equal) => ("Up to date", TEAL),
                Some(Ordering::Greater) => ("Newer than public release", TEAL),
                None => ("Unknown version", TEXT_SOFT()),
            }
        };
        let latest = if supported {
            r.as_ref().map(|x| x.version.as_str()).unwrap_or("—")
        } else {
            "—"
        };
        let wide = ui.available_width() > 560.;
        inset_panel(
            ui,
            ui.available_width(),
            if wide { 101. } else { 130. },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (label, v) in [
                        ("Installed", installed.as_str()),
                        (
                            if u.cache.failed {
                                "Last known"
                            } else {
                                "Latest release"
                            },
                            latest,
                        ),
                    ] {
                        if label != "Installed" {
                            icon(ui, Glyph::ArrowRight, TEXT_SOFT(), 16.);
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.;
                            ui.small(label);
                            ui.label(RichText::new(v).font(semibold(22.)));
                        });
                        ui.add_space(7.);
                    }
                    ui.label(RichText::new(status).color(color).strong());
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if tool(
                        ui,
                        Glyph::Refresh,
                        "Check for updates",
                        supported && idle,
                        false,
                    )
                    .clicked()
                    {
                        u.check(ui.ctx());
                    }
                    if let Some(r) = &r
                        && supported
                    {
                        if ui.button("Changelog").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(r.notes_url()));
                        }
                        ui.small(&r.date);
                    } else {
                        ui.small(&product);
                    }
                });
            },
        );
        if u.worker.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(u.progress);
            });
        }
        if let Some(e) = &u.error {
            ui.colored_label(RED, e);
        }
        if let Some(r) = &r
            && supported
        {
            ui.collapsing("What's new", |ui| {
                if r.summary.is_empty() {
                    ui.label("Open the changelog for the full release notes.");
                } else {
                    ui.add(egui::Label::new(&r.summary).wrap());
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            backup = tool(
                ui,
                Glyph::Bookmark,
                "Save pre-upgrade profile",
                !u.copying(),
                false,
            )
            .on_hover_text("Read the current configuration again and save a named profile.")
            .clicked();
            ui.checkbox(&mut self.include_pc, "Include Live View");
        });
        if supported
            && order == Some(Ordering::Less)
            && let Some(r) = r
        {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if tool(
                    ui,
                    Glyph::Download,
                    "Download firmware",
                    idle && !u.cache.failed,
                    true,
                )
                .clicked()
                {
                    let start = std::env::var_os("USERPROFILE")
                        .map(PathBuf::from)
                        .unwrap_or_default()
                        .join("Downloads");
                    match monkey_commander_infra::pick::explorer_folder(
                        owner,
                        &start,
                        "Save firmware ZIP to a folder",
                        || true,
                    ) {
                        Ok(Some(folder)) => {
                            let r = r.clone();
                            let installed = installed.clone();
                            u.run(ui.ctx(), "Downloading firmware…", move || {
                                official::download(&r, &installed, &folder)
                                    .map(|p| Outcome::Downloaded(Arc::new(p)))
                            });
                        }
                        Ok(None) => (),
                        Err(e) => u.error = Some(e),
                    }
                }
                ui.small(format!("C64 Ultimate · {} · ZIP", r.version));
            });
            if let Some(p) = u.package.clone() {
                ui.add(
                    egui::Label::new(p.path.display().to_string())
                        .wrap()
                        .selectable(true),
                );
                if let Some(name) = p.image(&installed) {
                    if let Some(path) = &u.copied {
                        ui.colored_label(TEAL, format!("Verified {path}"));
                    } else if u.confirm.as_deref() == Some(&installed) {
                        ui.label(format!(
                            "Copy {name} to {} on {}? Existing files will be kept.",
                            official::DEST,
                            self.target.site.host
                        ));
                        ui.horizontal(|ui| {
                            if ui.button("Cancel").clicked() {
                                u.confirm = None;
                            }
                            if ui
                                .add_enabled(idle, egui::Button::new("Copy file"))
                                .clicked()
                            {
                                let target = self.target.clone();
                                let expected = c.snapshot.clone();
                                u.run(ui.ctx(), COPY, move || {
                                    p.transfer(&target.client, &target.site, &r, &expected)
                                        .map(Outcome::Copied)
                                });
                            }
                        });
                    } else if tool(
                        ui,
                        Glyph::Drive,
                        "Transfer to Ultimate…",
                        idle && !u.cache.failed,
                        false,
                    )
                    .clicked()
                    {
                        u.confirm = Some(installed.clone());
                    }
                    ui.small("Start installation manually on the C64 Ultimate.");
                } else {
                    ui.label("Check the changelog for the required file. Automatic file selection is unavailable for this version.");
                }
            }
        }
        ui.separator();
        if supported {
            ui.horizontal_wrapped(|ui|{
                if ui.checkbox(&mut u.cache.daily,"Check every 24 hours").on_hover_text("Checks when Configuration is open. Only the public release page and notes are requested.").changed(){u.persist();}
                if u.cache.checked>0 && let Some(t)=chrono::DateTime::from_timestamp(u.cache.checked,0){
                    ui.small(format!("Last checked {}",t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")));
                }
                if ui.link("commodore.net").clicked(){ui.ctx().open_url(egui::OpenUrl::new_tab(official::CENTER));}
            });
        }
        ui.collapsing("Device details", |ui| {
            ui.label(format!(
                "{product} · {} categories · {}",
                c.snapshot.settings.len(),
                c.snapshot.created
            ));
            if !c.excluded.is_empty() {
                ui.small(format!("Excluded categories · {}", c.excluded.join(", ")));
            }
        });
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
        } else {
            ui.weak("No previous firmware snapshot for this device.");
        }
        if backup {
            let name = format!(
                "Before upgrade · {} · {}",
                installed,
                chrono::Local::now().format("%Y-%m-%d %H:%M")
            );
            self.start(
                ui.ctx(),
                Job::Capture(name, "Pre-upgrade settings".into(), self.include_pc, None),
                local.clone(),
            );
        }
    }
}

#[test]
fn daily_checks_are_opt_in_and_throttled_even_after_failure() {
    let mut cache = Cache::default();
    assert!(!cache.due(1000));
    cache.daily = true;
    assert!(cache.due(1000));
    cache.attempted = 1000;
    cache.failed = true;
    assert!(!cache.due(1000 + 86399));
    assert!(cache.due(1000 + 86400));
    assert!(cache.due(999));
}
