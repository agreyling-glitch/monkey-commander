//! Read-only reviews live in a modal. Only an explicit submission enters the
//! serial queue. Reopening a finished task never carries overwrite consent.
use super::remote::UltimateTarget;
use super::*;
use monkey_commander_domain::remote::Site;
use monkey_commander_infra::{
    pick, safety,
    xfer::backup::{
        self as store, Device, Plan, Snapshot,
        restore::{self, Status},
    },
};
use std::{
    collections::BTreeSet,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

pub(super) mod create;
mod jobs;
pub(super) mod layout;
mod recovery;
use create::Create;
pub(super) use jobs::Receipt;
use recovery::Recovery;
#[cfg(test)]
mod tests;

pub(super) struct Read<T> {
    worker: Option<JoinHandle<Result<T, String>>>,
    cancel: Arc<AtomicBool>,
    pub(super) result: Option<Result<T, String>>,
}

impl<T> Drop for Read<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl<T: Send + 'static> Read<T> {
    pub(super) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub(super) fn cancelling(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub(super) fn start(
        work: impl FnOnce(&AtomicBool) -> Result<T, String> + Send + 'static,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        Self {
            worker: Some(std::thread::spawn(move || work(&stop))),
            cancel,
            result: None,
        }
    }
    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        if let Some(handle) = &self.worker {
            if handle.is_finished() {
                self.result = Some(
                    self.worker
                        .take()
                        .unwrap()
                        .join()
                        .unwrap_or_else(|_| Err("Check stopped. Try again.".into())),
                );
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }
    }
    fn value(&self) -> Option<&T> {
        self.result.as_ref()?.as_ref().ok()
    }
    fn message(&self, ui: &mut Ui, label: &str) {
        match &self.result {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            }
            Some(Err(e)) => {
                ui.colored_label(YELLOW, e);
            }
            _ => {}
        }
    }
}

pub(super) fn pin(t: &UltimateTarget) -> Result<Device, String> {
    Device::new(t.site.clone(), t.client.clone(), t.name.clone())
}
pub(super) fn same(t: &UltimateTarget, other: &UltimateTarget) -> bool {
    t.site == other.site && t.http_port == other.http_port && Arc::ptr_eq(&t.client, &other.client)
}
fn active(t: &UltimateTarget, targets: &[UltimateTarget]) -> Result<Device, String> {
    if !targets.iter().any(|a| same(t, a)) {
        return Err(
            "The Ultimate connection changed. Select it again to start a fresh review.".into(),
        );
    }
    pin(t)
}
pub(super) fn icon(ui: &mut Ui, g: Glyph, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(17., 17.), Sense::hover());
    icons::glyph(ui.painter(), r, g, color);
}
fn row(ui: &mut Ui, g: Glyph, label: &str, detail: &str, color: Color32) {
    ui.horizontal(|ui| {
        icon(ui, g, color);
        let amount = ui
            .painter()
            .layout_no_wrap(detail.to_string(), regular(12.), color);
        let width = (ui.available_width() - amount.size().x - 12.).max(50.);
        ui.add_sized(
            vec2(width, 22.),
            egui::Label::new(label).truncate().halign(Align::Min),
        )
        .on_hover_text(label);
        ui.label(RichText::new(detail).font(regular(12.)).color(color));
    });
}
pub(super) fn chunk() -> egui::Frame {
    egui::Frame::new()
        .fill(INPUT_BG())
        .corner_radius(rad(8.))
        .inner_margin(10)
        .stroke(Stroke::new(1., BORDER()))
}

/// Use the existing theme's progress track for both preview and queue. A
/// moving segment indicates discovery, when the total is still unknown.
pub(super) fn progress(ui: &mut Ui, activity: &store::Activity) {
    let fraction = activity.fraction();
    let phase = if activity.phase.is_empty() {
        "Preparing backup"
    } else {
        activity.phase
    };
    let caption = match fraction {
        Some(f) => format!(
            "{phase} · {} of {} · {}%",
            (activity.files_done + 1).min(activity.files_total),
            activity.files_total,
            (f * 100.).floor() as u32
        ),
        None if activity.files_done > 0 => format!("{phase} · {} found", activity.files_done),
        None => format!("{phase}…"),
    };
    ui.label(RichText::new(caption).font(semibold(12.)).color(TEXT()));
    let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.), Sense::hover());
    icons::bar(ui.painter(), track, fraction.unwrap_or(0.), BLUE());
    if fraction.is_none() {
        let t = ui.input(|i| i.time * 3.5).sin() as f32 * 0.5 + 0.5;
        let w = track.width() * 0.24;
        let left = track.left() + t * (track.width() - w);
        let segment = Rect::from_min_size(pos2(left, track.top()), vec2(w, track.height()));
        ui.painter().rect_filled(segment, rad(4.), BLUE());
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    if !activity.path.is_empty() {
        ui.add(
            egui::Label::new(RichText::new(&activity.path).size(12.).color(TEXT_SOFT())).truncate(),
        )
        .on_hover_text(&activity.path);
    }
}
pub(super) fn primary(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        btn(ui, text, BLUE(), theme::on_accent(BLUE())).clicked()
    })
    .inner
}
pub(super) fn actions(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 9.;
        buttons(ui)
    });
}
fn device_picker(
    ui: &mut Ui,
    label: &str,
    current: &mut Option<UltimateTarget>,
    targets: &[UltimateTarget],
    pc: bool,
) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).font(semibold(13.)));
    let name = current
        .as_ref()
        .map_or_else(|| "This PC · Offline test".into(), ultimate::target_label);
    egui::ComboBox::from_id_salt(("backup-device", label))
        .width(ui.available_width())
        .truncate()
        .selected_text(
            current
                .as_ref()
                .filter(|t| {
                    !t.name.is_empty()
                        && targets.iter().filter(|other| other.name == t.name).count() == 1
                })
                .map_or(name.as_str(), |t| t.name.as_str()),
        )
        .show_ui(ui, |ui| {
            if pc
                && ui
                    .selectable_label(current.is_none(), "This PC · Offline test")
                    .clicked()
                && current.is_some()
            {
                *current = None;
                changed = true;
            }
            for t in targets {
                let chosen = current.as_ref().is_some_and(|other| same(t, other));
                if ui
                    .selectable_label(chosen, ultimate::target_label(t))
                    .clicked()
                    && !chosen
                {
                    *current = Some(t.clone());
                    changed = true;
                }
            }
        })
        .response
        .on_hover_text(name);
    if let Some(t) = current {
        match active(t, targets) {
            Ok(device) => {
                let details = t.client.protection_details();
                let link = if details.wifi { "Wi-Fi" } else { "Ethernet" };
                ui.horizontal(|ui| {
                    icon(ui, Glyph::Microchip, TEAL);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Verified ID · {link}"))
                                .color(TEAL)
                                .size(12.),
                        )
                        .truncate(),
                    )
                    .on_hover_text(format!("{} · {}", t.site.host, device.id));
                });
            }
            Err(e) => {
                ui.colored_label(YELLOW, e);
            }
        }
    }
    changed
}
pub(super) fn local_folder(ui: &mut Ui, path: &mut PathBuf, label: &str) -> Result<bool, String> {
    ui.label(RichText::new(label).font(semibold(13.)));
    let mut clicked = false;
    ui.horizontal(|ui| {
        icon(ui, Glyph::Folder, YELLOW);
        let name = path.display().to_string();
        let w = (ui.available_width() - 98.).max(60.);
        ui.add_sized(
            vec2(w, 25.),
            egui::Label::new(&name).truncate().halign(Align::Min),
        )
        .on_hover_text(&name);
        clicked = ui.button("Browse…").clicked();
    });
    if clicked {
        let start = if path.is_dir() {
            path.clone()
        } else {
            config::home()
        };
        if let Some(dir) =
            pick::explorer_folder(0, &start, label, || true).map_err(|e| e.to_string())?
            && dir != *path
        {
            *path = dir;
            return Ok(true);
        }
    }
    Ok(false)
}
fn read_only() -> bool {
    safety::mode() == safety::Mode::ReadOnly
}
fn backup_date(date: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(date)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d %b %Y · %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|_| date.to_owned())
}
fn storage_hint(ui: &mut Ui) {
    ui.colored_label(
        YELLOW,
        "Read only blocks new files on this PC. Protect Ultimate permits PC backups.",
    );
}

pub(super) enum Dialog {
    Create(Create),
    Restore(Recovery),
}
impl Dialog {
    pub(super) fn show(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        esc: bool,
    ) -> bool {
        if esc {
            return false;
        }
        let w = (ctx.content_rect().width() - 68.).clamp(340., 958.);
        dialog(ctx, "storage-review", w, |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 8.;
            match self {
                Self::Create(create) => create.show(ui, app),
                Self::Restore(recovery) => recovery.show(ui, app),
            }
        })
    }
}

impl MonkeyCommanderApp {
    fn backup_root(&self) -> PathBuf {
        self.settings
            .backup_folder
            .clone()
            .unwrap_or_else(|| config::home().join("Monkey Commander Backups"))
    }
    fn remember_backup_root(&mut self, path: &Path) {
        if self.settings.backup_folder.as_deref() != Some(path) {
            self.settings.backup_folder = Some(path.to_owned());
            self.save_settings();
        }
    }
    fn storage_target(&self, site: &Site) -> Option<UltimateTarget> {
        self.ultimate_sessions
            .iter()
            .find(|t| &t.site == site)
            .cloned()
    }
    pub(super) fn open_storage_backup(&mut self, site: &Site) {
        let Some(t) = self.storage_target(site) else {
            self.toast("Reconnect the selected Ultimate first.", true);
            return;
        };
        self.modal = Modal::Storage(Box::new(Dialog::Create(Create::new(
            self.backup_root(),
            t,
            Default::default(),
        ))));
    }
    pub(super) fn open_storage_restore(&mut self, site: Option<&Site>) {
        let target = site.and_then(|s| self.storage_target(s));
        self.modal = Modal::Storage(Box::new(Dialog::Restore(Recovery::new(
            self.backup_root(),
            target,
            None,
        ))));
    }
}
