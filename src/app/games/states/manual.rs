//! Discover a cartridge without launching a CRT or sending keys. A freezer
//! screen identifies the cartridge, but cannot identify the game underneath.
use super::*;
use action_replay::Detection;

pub(super) fn eligible(game: &Game) -> bool {
    (game.files.len() == 1 && ext(&game.files[0]) == "PRG")
        || (!game.files.is_empty()
            && game
                .files
                .iter()
                .all(|p| matches!(MediaAction::for_path(p), Some(MediaAction::Mount { .. }))))
}

struct Reading {
    status: Result<Detection, String>,
    drive_error: Option<String>,
}

#[derive(Default)]
pub(super) struct Detector {
    host: Option<String>,
    reading: Option<Reading>,
    pending: Option<JoinHandle<Reading>>,
    checked: Option<Instant>,
    version: String,
    linked: bool,
}

impl Detector {
    pub(super) fn invalidate(&mut self) {
        self.pending = None;
        self.checked = None;
        self.reading = None;
        self.linked = false;
    }

    pub(super) fn detected(&self) -> bool {
        matches!(
            self.reading.as_ref().map(|r| &r.status),
            Some(Ok(Detection::Freezer | Detection::Configured))
        )
    }

    pub(super) fn frozen(&self) -> bool {
        matches!(
            self.reading.as_ref().map(|r| &r.status),
            Some(Ok(Detection::Freezer))
        )
    }

    fn poll(&mut self, ctx: &egui::Context, target: &UltimateTarget) {
        if self.pending.as_ref().is_some_and(|job| job.is_finished()) {
            self.reading = self.pending.take().unwrap().join().ok();
            self.checked = Some(Instant::now());
        }
        let interval = Duration::from_secs(4);
        if self.pending.is_none() && self.checked.is_none_or(|at| at.elapsed() >= interval) {
            let client = target.client.clone();
            self.pending = Some(std::thread::spawn(move || {
                let status = client.detect_action_replay();
                let drive_error = match status {
                    Ok(Detection::Freezer | Detection::Configured) => {
                        client.check_replay_drive().err()
                    }
                    _ => None,
                };
                Reading {
                    status,
                    drive_error,
                }
            }));
        }
        ctx.request_repaint_after(if self.pending.is_some() {
            Duration::from_millis(100)
        } else {
            interval
        });
    }
}

impl States {
    pub(super) fn manual_available(&self) -> bool {
        !self.manual.version.is_empty()
    }

    fn link_running(&mut self, root: &Path, t: &UltimateTarget) {
        if self.busy()
            || !self.manual.detected()
            || self.manual.host.as_ref() != Some(&device(t))
            || self.selected.as_deref() != Some(root)
            || !self.manual_available()
        {
            return;
        }
        self.active = Some((root.to_owned(), device(t)));
        self.replay = true;
        self.manual.linked = true;
        self.armed = None;
        self.message.clear();
    }
    pub(in crate::app::games) fn detect_manual(
        &mut self,
        ctx: &egui::Context,
        target: Option<&UltimateTarget>,
        game: &Game,
        idle: bool,
    ) {
        let file = &game.files[0];
        let edition = file
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let format = if edition.is_empty() {
            ext(file)
        } else {
            format!("{} · {edition}", ext(file))
        };
        self.game_label = format!(
            "{} · {} · {}",
            game.title,
            format,
            target.map_or("Disconnected", |t| &t.name)
        );
        let host = target.map(device);
        if self.manual.host != host {
            if self.manual.linked {
                self.active = None;
                self.replay = false;
            }
            self.manual.invalidate();
            self.manual.host = host;
        }
        if !eligible(game) || self.selected.is_none() {
            self.manual.version.clear();
            return;
        }
        self.manual.version = format!("{} · {}", game.title, game.files[0].display());
        if let Some(t) = target
            && idle
            && !self.busy()
        {
            self.manual.poll(ctx, t);
        }
    }

    pub(super) fn manual_controls(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        root: &Path,
    ) {
        if self.manual.version.is_empty() {
            return;
        }

        let Some(t) = target.filter(|t| self.manual.host.as_ref() == Some(&device(t))) else {
            ui.small("Connect an Ultimate to detect a cartridge.");
            return;
        };
        let active = self.replay_active(root, t);
        ui.horizontal_wrapped(|ui| {
            match self.manual.reading.as_ref().map(|r| &r.status) {
                Some(Ok(Detection::Startup)) => {
                    ui.label("v5 startup menu detected");
                }
                Some(Ok(Detection::Fastload)) => {
                    ui.label("Fastload v5 BASIC detected");
                }
                Some(Ok(Detection::Freezer)) => {
                    ui.colored_label(TEAL, "v5 freezer detected");
                }
                Some(Ok(Detection::Configured)) => {
                    ui.label("Configured · v5 unverified");
                }
                Some(Ok(Detection::Unknown)) => {
                    ui.label("No Action Replay detected");
                }
                Some(Err(e)) => {
                    ui.label("Detection unavailable").on_hover_text(e);
                }
                None => {
                    ui.label("Checking cartridge…");
                }
            }
            if ui
                .add_enabled(
                    !self.busy() && self.manual.pending.is_none(),
                    egui::Button::new("Refresh"),
                )
                .clicked()
            {
                self.manual.checked = None;
                ui.ctx().request_repaint();
            }
        });
        if self.busy() {
            return;
        }
        match self.manual.reading.as_ref().map(|r| &r.status) {
            Some(Ok(Detection::Startup)) => {
                ui.small(
                    "Release Shift Lock and press F7 to install Fastload before starting a game.",
                );
                return;
            }
            Some(Ok(Detection::Fastload)) => {
                ui.small("Start the game before linking it to a checkpoint.");
                return;
            }
            _ => {}
        }
        if let Some(error) = self
            .manual
            .reading
            .as_ref()
            .and_then(|r| r.drive_error.as_ref())
        {
            ui.colored_label(RED, error);
        } else {
            ui.small("PAL · Drive A must be empty (1541, device 8).");
        }
        if !self.prg {
            ui.small("Experimental disk backup. The save does not include the disk or drive state. Later levels may require the original disk.");
        }
        if active {
            ui.colored_label(TEAL, "Linked to this version");
            ui.small(if self.manual.frozen() {
                "Choose Save state or C64 → Freeze now. Leave the freezer menu open."
            } else {
                "Choose Save state or C64 → Freeze, then press the physical freezer switch."
            });
            if self.manual.linked
                && ui
                    .add_enabled(!self.busy(), egui::Button::new("Unlink game"))
                    .clicked()
            {
                self.active = None;
                self.replay = false;
                self.manual.linked = false;
                self.message.clear();
            }
        } else if self.manual.detected() {
            ui.add(egui::Label::new(RichText::new(&self.game_label).small()).truncate())
                .on_hover_text(&self.manual.version);
            ui.small("Link only if this version is running on the C64.");
            if ui
                .add_enabled(!self.busy(), egui::Button::new("Link running game"))
                .clicked()
            {
                self.link_running(root, t);
                ui.ctx().request_repaint();
            }
        } else {
            ui.small("Already running a game with Action Replay v5? Press the physical freezer switch and leave its menu open for detection.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_domain::remote::{Protocol, Site};
    use monkey_commander_infra::ultimate::UltimateClient;

    #[test]
    fn linking_requires_matching_device_and_version_without_local_crt() {
        let target = |host: &str| UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse(Protocol::Ftp, &format!("anonymous@{host}")).unwrap(),
            name: host.into(),
            http_port: 80,
            client: Arc::new(UltimateClient::new(host, 80, "").unwrap()),
        };
        let a = target("one");
        let b = target("two");
        let root = Path::new("Action Replay/game");
        let mut lib = Library::default();
        let s = &mut lib.states;
        s.select(Some(root.into()));
        s.manual.host = Some(device(&a));
        s.manual.version = "Test game".into();
        s.link_running(root, &a);
        assert!(s.active.is_none());
        s.manual.reading = Some(Reading {
            status: Ok(Detection::Freezer),
            drive_error: None,
        });
        s.link_running(root, &b);
        s.link_running(Path::new("other"), &a);
        assert!(s.active.is_none());
        s.link_running(root, &a);
        assert!(s.replay_active(root, &a));
        assert!(s.cart.is_none() && s.request.is_none() && s.launch.is_none());
        assert_eq!(lib.freeze_status(&a), FreezeStatus::Replay);
        assert!(!lib.freeze_status(&b).enabled());
        lib.end_game(&a);
        assert!(!lib.freeze_status(&a).enabled());
        assert!(!lib.states.manual.detected());
    }
}
