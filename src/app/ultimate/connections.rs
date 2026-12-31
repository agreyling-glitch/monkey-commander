//! Information and connection review use the same targets and the same live
//! sessions as the panes. Only the offline preference is written to disk.
use super::*;
use crate::app::remote::LiveRoute;
use monkey_commander_infra::{
    ftp, safety,
    ultimate::access::{self, Observed},
};
use std::io;

#[cfg(test)]
mod tests;
pub(super) mod view;

fn marker() -> io::Result<PathBuf> {
    config::config_root()
        .map(|root| root.join("Monkey Commander").join("ultimates.offline"))
        .ok_or_else(|| io::Error::other("Settings folder unavailable."))
}

fn remember_routes(settings: &Settings) {
    for p in settings
        .connections
        .iter()
        .filter(|p| p.ultimate_http_port.is_some())
    {
        if let Some(site) = Site::parse_url(&p.url) {
            access::remember_ftp(&site.host, site.port);
            access::remember_ftp(&p.ultimate_wifi, site.port);
        }
    }
}
pub(in crate::app) fn initialize(settings: &Settings) {
    remember_routes(settings);
    if marker().is_ok_and(|p| p.try_exists().unwrap_or(true)) {
        let _ = access::pause(|| Ok(()));
    }
}
fn persist() -> io::Result<()> {
    let path = marker()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    match std::fs::File::create_new(&path) {
        Ok(f) => f.sync_all(),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_file() => Ok(()),
        Err(e) => Err(e),
    }
}
fn resume() -> io::Result<()> {
    match std::fs::remove_file(marker()?) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    access::resume();
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Evidence {
    Available,
    Unavailable,
    Untested,
}
struct Row {
    glyph: Glyph,
    name: &'static str,
    summary: String,
    why: String,
    evidence: Evidence,
}
impl Row {
    fn new(
        glyph: Glyph,
        name: &'static str,
        summary: impl Into<String>,
        why: impl Into<String>,
        observed: Option<bool>,
    ) -> Self {
        Self {
            glyph,
            name,
            summary: summary.into(),
            why: why.into(),
            evidence: match observed {
                Some(true) => Evidence::Available,
                Some(false) => Evidence::Unavailable,
                None => Evidence::Untested,
            },
        }
    }
}

fn route(t: &UltimateTarget) -> &'static str {
    if t.client.protection_details().wifi || !matches!(t.live, LiveRoute::Current) {
        "Wi-Fi"
    } else {
        "Ethernet"
    }
}
fn identity_label(t: &UltimateTarget) -> &'static str {
    match t.client.protection_details().state {
        safety::Identity::Verified => "Verified ID",
        safety::Identity::Conflict => "Identity conflict",
        safety::Identity::Missing => "ID missing",
        safety::Identity::AddressOnly => "Address only",
        safety::Identity::Unchecked => "ID not checked",
    }
}
fn rows(t: &UltimateTarget, status: Option<&Status>) -> Vec<Row> {
    let c = &t.client;
    let untrusted = c.protection_details().state.blocked();
    let file = c.observed(Observed::Files);
    let drive = status.and_then(|s| s.peripherals.as_ref().ok());
    let video = c.observed(Observed::Video);
    let wireless = matches!(t.live, LiveRoute::Unavailable);
    let input = c.observed(Observed::Input);
    let memory = c.observed(Observed::Memory);
    let mixer = c.mixer_reported();
    let mut rows = vec![
        Row::new(
            Glyph::Folder,
            "File browsing",
            if file {
                "FTP directory listing"
            } else {
                "No confirmed FTP listing"
            },
            "A directory listing confirms browsing only. File changes still follow Safe Mode and the device lock.",
            file.then_some(true),
        ),
        Row::new(
            Glyph::Drive,
            "Drive status",
            drive
                .map(|d| {
                    format!(
                        "{} · REST",
                        d.drives
                            .iter()
                            .map(|v| drive_name(v.drive))
                            .collect::<Vec<_>>()
                            .join(" and ")
                    )
                })
                .filter(|s| !s.starts_with(' '))
                .unwrap_or_else(|| "No confirmed drive list".into()),
            status
                .and_then(|s| s.peripherals.as_ref().err())
                .cloned()
                .unwrap_or_else(|| {
                    "Reading status never mounts a disk, changes a drive or starts a program."
                        .into()
                }),
            drive.filter(|d| !d.drives.is_empty()).map(|_| true),
        ),
        Row::new(
            Glyph::Desktop,
            "Live View",
            if wireless {
                "Ethernet connection required"
            } else if video {
                "Video received over Ethernet"
            } else {
                "No video confirmed on this login"
            },
            if wireless {
                "This route has no verified Ethernet connection. Connect Ethernet and reopen Live View. FTP browsing can still work."
            } else {
                "Only frames received in Live View confirm video on this login. Refresh status never starts a stream."
            },
            if wireless {
                Some(false)
            } else {
                video.then_some(true)
            },
        ),
        Row::new(
            Glyph::Joystick,
            "Remote input",
            if input {
                "Input command acknowledged"
            } else {
                "Keyboard and joystick"
            },
            "A successful input command confirms the input service. Each controller can differ. Refresh never sends keys or joystick events.",
            input.then_some(true),
        ),
        Row::new(
            Glyph::Gear,
            "Audio mixer",
            match mixer {
                Some(true) => "Audio Mixer settings found",
                Some(false) => "Mixer group absent",
                None => "No complete configuration reply",
            },
            match mixer {
                Some(true) => {
                    "The current configuration includes Audio Mixer. Changing levels is a separate action."
                }
                Some(false) => {
                    "The complete configuration list did not include Audio Mixer. This applies to this machine and firmware only."
                }
                None => {
                    "The configuration check is incomplete. Refresh status to retry. No mixer setting will be changed."
                }
            },
            mixer,
        ),
        Row::new(
            Glyph::Microchip,
            "Memory tools",
            if memory {
                "Memory read confirmed"
            } else {
                "Memory access untested"
            },
            "Only a successful memory read counts. Status checks never access C64 RAM. Write access is separate.",
            memory.then_some(true),
        ),
    ];
    if untrusted {
        for r in &mut rows {
            r.evidence = Evidence::Untested;
            r.summary = "Device identity needs attention".into();
            r.why="Check the saved address and identity in Safe Mode before relying on these results.".into();
        }
    }
    rows
}

pub(in crate::app) struct LastSeen {
    name: String,
    accent: Color32,
    rows: Vec<Row>,
    status: Option<Status>,
}
#[derive(Default)]
pub(super) struct Hub {
    connections: bool,
    tab: usize,
    expanded: Option<usize>,
    last_index: usize,
    review: Option<Review>,
    stopping: bool,
    stop_started: Option<std::time::Instant>,
    error: String,
    refreshed: bool,
    reconnect: bool,
    queue_task: Option<u64>,
}
#[derive(PartialEq)]
struct Review {
    devices: Vec<Site>,
    streams: Vec<Site>,
    timers: Vec<String>,
}
impl Review {
    fn idle(&self) -> bool {
        self.streams.is_empty() && self.timers.is_empty()
    }

    fn read(app: &MonkeyCommanderApp) -> Self {
        let mut timers = app.sid_player.timed_devices();
        timers.sort();
        Self {
            devices: app
                .ultimate_sessions
                .iter()
                .map(|t| t.site.clone())
                .collect(),
            streams: app
                .detached_ultimate
                .iter()
                .filter_map(|d| Some(d.live_target()?.site.clone()))
                .collect(),
            timers,
        }
    }
}

impl MonkeyCommanderApp {
    pub(super) fn open_information(&self, d: &mut UltimateDialog) {
        for t in &self.ultimate_sessions {
            if !d.targets.iter().any(|other| other.site == t.site) {
                d.targets.push(t.clone())
            }
        }
        d.selected = Some(d.selected.unwrap_or(0));
        d.refresh = true;
        d.connections = Some(Hub::default());
    }
    pub(in crate::app) fn open_connections(&mut self) {
        let mut d = UltimateDialog::new(None, self.ultimate_targets(None));
        d.connections = Some(Hub {
            connections: true,
            reconnect: !access::offline()
                && self.settings.connections.iter().any(|p| {
                    p.ultimate_http_port.is_some()
                        && !self
                            .ultimate_sessions
                            .iter()
                            .any(|t| remote::matches_ultimate(p, t))
                })
                && self.active_device_job().is_none()
                && Review::read(self).idle(),
            ..Default::default()
        });
        d.refresh = false;
        self.modal = Modal::Ultimate(Box::new(d));
    }
    fn active_device_job(&self) -> Option<&Task> {
        self.queue.tasks.iter().find(|task| {
            !task.is_finished()
                && (task.spec.paths().iter().any(|path| {
                    remote::site_for(path).is_some_and(|site| {
                        site.protocol == Protocol::Ftp
                            && (access::known_ftp(&site.host, site.port)
                                || self.ultimate_sessions.iter().any(|t| t.site == site))
                    })
                }))
        })
    }
    fn offline_blocker(&self) -> Option<&'static str> {
        if self.active_device_job().is_some() {
            return Some(
                "Wait for the Ultimate operation and verification to finish. Going offline never cancels a transfer.",
            );
        }
        if self.sidebar_login.is_some() {
            return Some("Wait for the current login to finish.");
        }
        if self.ultimate_config.is_some()
            || self.ultimate_reu.is_some()
            || self.ultimate_lighting.is_some()
            || self.ultimate_menu.is_some()
            || !self.quick_windows.is_empty()
        {
            return Some("Close the open Ultimate configuration, menu or control window first.");
        }
        if self
            .ultimate_sessions
            .iter()
            .any(|t| t.client.command_running())
            || self
                .detached_ultimate
                .iter()
                .any(|d| d.pending.is_some() || d.confirm_machine.is_some())
        {
            return Some("Finish the pending Ultimate command first.");
        }
        for d in &self.detached_ultimate {
            #[cfg(any(windows, target_os = "linux"))]
            if let Some(reason) = d.viewer.as_ref().and_then(|v| v.offline_reason()) {
                return Some(reason);
            }
            if let Some(l) = &d.live_screen {
                if l.stream_failure().is_some() {
                    return Some(
                        "The stream stop could not be confirmed. Check Live View and close the failed session before trying again.",
                    );
                }
                if let Some(reason) = l.offline_block() {
                    return Some(reason);
                }
            }
        }
        None
    }
    fn remember_status(&mut self, t: &UltimateTarget, status: Option<&Status>) {
        let last = LastSeen {
            name: t.name.clone(),
            accent: view::tone(t),
            rows: rows(t, status),
            status: status.cloned(),
        };
        self.connection_history.push(last);
    }
}

impl Hub {
    fn begin_pause(&mut self, app: &mut MonkeyCommanderApp) {
        let Some(review) = self.review.take() else {
            return;
        };
        if review != Review::read(app) {
            self.error = "Device activity changed. Review the current connections again.".into();
            return;
        }
        if let Some(reason) = app.offline_blocker() {
            self.error = reason.into();
            return;
        }
        app.sid_player.pause_timers();
        for d in &mut app.detached_ultimate {
            #[cfg(any(windows, target_os = "linux"))]
            if let Some(v) = &d.viewer {
                v.send(process::Command::Close);
            }
            if let Some(l) = &mut d.live_screen {
                d.live_information = false;
                l.profile_open = false;
                if l.request_close() {
                    d.live_screen = None;
                }
            }
        }
        self.stopping = true;
        self.stop_started = Some(std::time::Instant::now());
    }
    fn finish_pause(
        &mut self,
        app: &mut MonkeyCommanderApp,
        d: &mut UltimateDialog,
        ctx: &egui::Context,
    ) {
        if let Some(error) = app
            .detached_ultimate
            .iter()
            .find_map(|d| {
                #[cfg(any(windows, target_os = "linux"))]
                if let Some(v) = &d.viewer {return v.status.failure.clone();}
                d.live_screen.as_ref()?.stream_failure()
            })
        {
            self.error = format!("Still online. Live View could not confirm the stop. {error}");
            self.stopping = false;
            return;
        }
        if app
            .detached_ultimate
            .iter()
            .any(|d| d.has_live_screen())
        {
            if self
                .stop_started
                .is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(20))
            {
                self.stopping = false;
                self.error="Still online. Live View has not confirmed shutdown. Check the stream and review the connections again.".into();
                return;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
            return;
        }
        self.stopping = false;
        if let Some(reason) = app.offline_blocker() {
            self.error = reason.into();
            return;
        }
        remember_routes(&app.settings);
        if let Err(reason) = access::pause(persist) {
            self.error = format!("Still online. {reason}");
            return;
        }
        if !app.ultimate_sessions.is_empty() {
            app.connection_history.clear();
        }
        for t in &app.ultimate_sessions.clone() {
            let status = d
                .selected
                .and_then(|i| d.targets.get(i))
                .filter(|other| Arc::ptr_eq(&other.client, &t.client))
                .and(d.status.as_ref());
            app.remember_status(t, status);
            app.forget_ultimate(&t.site);
            app.idle_sites.retain(|site| site != &t.site);
        }
        app.restoring_sets.clear();
        ftp::drop_ultimate_sessions();
        d.targets.clear();
        d.selected = None;
        d.status = None;
        self.error.clear();
        self.reconnect = false;
        self.last_index = 0;
        ctx.request_repaint();
    }
}
