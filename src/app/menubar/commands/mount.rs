//! A recent mount is pinned to one login and drive. Checking, reviewing
//! and confirming are separate steps. None can invoke a run command.
use super::*;
use crate::app::remote::UltimateTarget;
use monkey_commander_infra::{
    safety::{Identity, Recent},
    ultimate::{Drive, DriveStatus, LibraryDiskAction},
};
use std::sync::OnceLock;

type Pending<T> = Arc<OnceLock<Result<T, String>>>;

pub(super) fn worker<T: Send + Sync + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Pending<T> {
    let pending = Pending::default();
    let result = pending.clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = result.set(work());
        ctx.request_repaint();
    });
    pending
}

pub(super) fn connected(app: &MonkeyCommanderApp, t: &UltimateTarget) -> bool {
    app.ultimate_sessions
        .iter()
        .any(|s| games::copy_play::same_session(s, t))
}

pub(super) fn drive_label(drive: Drive, status: Option<&DriveStatus>) -> String {
    match status.and_then(|s| s.bus_id) {
        Some(bus) => format!("Drive {drive:?} · {bus}"),
        None => format!("Drive {drive:?}"),
    }
}

#[derive(Clone)]
pub(super) struct RecentMount {
    pub target: UltimateTarget,
    pub drive: Drive,
    pub item: Recent,
    pub id: String,
}

impl RecentMount {
    pub(super) fn valid(&self) -> bool {
        let d = self.target.client.protection_details();
        let route = if d.wifi { d.wireless } else { d.ethernet };
        d.state == Identity::Verified
            && d.id.as_ref() == Some(&self.id)
            && route.is_some_and(|r| {
                r.online
                    && r.host.eq_ignore_ascii_case(&self.target.site.host)
                    && r.port == self.target.http_port
            })
            && self.target.client.recent(self.drive).contains(&self.item)
    }

    fn check(&self) -> Result<(), String> {
        let client = &self.target.client;
        client.recheck_protection()?;
        if !self.valid() {
            return Err(
                "The Ultimate or its disk history changed. Reopen the command finder.".into(),
            );
        }
        Ok(())
    }

    fn inspect(self) -> Result<DriveStatus, String> {
        self.check()?;
        self.item.source()?;
        let current = self.target.client.library_drive(self.drive)?;
        self.target.client.library_disk_ready(&current)?;
        Ok(current)
    }

    fn mount(self, expected: DriveStatus) -> Result<(), String> {
        self.check()?;
        if self.drive != expected.drive {
            return Err("The selected drive changed.".into());
        }
        let source = self.item.source()?;
        self.target.client.library_disk(
            &self.target.site,
            &expected,
            &source,
            LibraryDiskAction::Mount,
        )
    }
}

pub(super) struct Review {
    disk: RecentMount,
    inspect: Pending<DriveStatus>,
    mounting: Option<Pending<()>>,
    result: Option<Result<(), String>>,
}

impl Review {
    pub(super) fn new(ctx: &egui::Context, disk: RecentMount) -> Self {
        let check = disk.clone();
        Self {
            disk,
            inspect: worker(ctx, move || check.inspect()),
            mounting: None,
            result: None,
        }
    }

    pub(super) fn show(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        esc: bool,
    ) -> bool {
        let disk = &self.disk;
        if let Some(res) = self.mounting.as_ref().and_then(|r| r.get()) {
            self.result = Some(res.clone().and_then(|_| {
                if app.accept_library_disk(&disk.target, disk.drive, None) {
                    Ok(())
                } else {
                    Err("The connection changed. Check the mounted disk before continuing.".into())
                }
            }));
            self.mounting = None;
        }
        let valid = connected(app, &disk.target) && disk.valid();
        let status = self.inspect.get();
        let ready = status.and_then(|r| r.as_ref().ok());
        let mut back = esc && self.mounting.is_none();
        let mut refresh = false;
        let width = (ctx.content_rect().width() - 80.).clamp(290., 590.);
        dialog(ctx, "review-recent-mount", width, |ui| {
            dialog_header(
                ui,
                Glyph::Drive,
                BLUE(),
                "Review recent mount",
                Some(&drive_label(disk.drive, ready)),
            );
            ui.label(RichText::new(ultimate::target_label(&disk.target)).font(semibold(14.)));
            if valid {
                ui.label(disk.item.label());
                egui::ScrollArea::vertical().max_height(80.).show(ui, |ui| {
                    ui.add(egui::Label::new(disk.item.path().display().to_string()).wrap());
                });
            }
            ui.add_space(8.);
            let mut can_mount = false;
            if self.mounting.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Mounting read-only…");
                });
            } else if let Some(result) = &self.result {
                match result {
                    Ok(()) => {
                        ui.colored_label(GREEN, "Mounted read-only. The C64 was not reset.");
                    }
                    Err(error) => {
                        ui.colored_label(ORANGE, error);
                    }
                }
            } else if !valid {
                ui.colored_label(
                    ORANGE,
                    "The Ultimate connection, identity or disk history changed. Reopen the finder.",
                );
            } else if app.has_frozen_game() {
                ui.colored_label(ORANGE, "Resume the paused game first.");
            } else {
                match status {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Checking the Ultimate and drive…");
                        });
                    }
                    Some(Err(e)) => {
                        ui.colored_label(ORANGE, e);
                    }
                    Some(Ok(s)) => {
                        let image = if s.image_path.is_empty() {
                            &s.image_file
                        } else {
                            &s.image_path
                        };
                        if image.is_empty() {
                            ui.label("The drive is empty.");
                        } else {
                            ui.label(format!("Replaces the current read-only disk · {image}"));
                        }
                        ui.label("Mount read-only on this drive. No reset or program launch.");
                        can_mount = true;
                    }
                }
            }
            if self.mounting.is_none() {
                buttons_row(ui, |ui| {
                    if can_mount
                        && let Some(expected) = ready.cloned()
                        && jb_btn(ui, "Mount read-only", true).clicked()
                    {
                        let pick = disk.clone();
                        self.mounting = Some(worker(ctx, move || pick.mount(expected)));
                        back = false;
                    }
                    if valid
                        && (status.is_some_and(Result::is_err)
                            || self.result.as_ref().is_some_and(Result::is_err))
                    {
                        refresh = jb_btn(ui, "Check again", false).clicked();
                    }
                    back |= jb_btn(ui, "Back", false).clicked();
                });
            }
        });
        if refresh {
            *self = Self::new(ctx, self.disk.clone());
        }
        back && self.mounting.is_none()
    }
}
