//! Session-qualified results supplement the existing menu commands. Snapshot
//! the selection once so a background library scan cannot retarget a click.
use super::*;
use crate::app::{
    games::finder::{LibraryAction, Selection},
    remote::UltimateTarget,
};
use monkey_commander_infra::ultimate::{Drive, DriveStatus};
use mount::{RecentMount, connected, drive_label};

struct Session {
    target: UltimateTarget,
    history: Vec<RecentMount>,
    drives: Arc<std::sync::OnceLock<Result<Vec<DriveStatus>, String>>>,
}

pub(super) struct Catalog {
    sessions: Vec<Session>,
    game: Option<Selection>,
}

pub(super) enum Choice {
    Recent(RecentMount),
    Game(LibraryAction, UltimateTarget),
    Locks(UltimateTarget),
    Queue,
}

pub(super) struct Row {
    pub group: &'static str,
    pub title: String,
    pub subtitle: String,
    pub path: String,
    pub badge: &'static str,
    pub reason: Option<String>,
    pub hint: String,
    pub button: &'static str,
    glyph: Glyph,
    accent: Color32,
    choice: Choice,
}

impl Catalog {
    pub(super) fn current_game(&self, app: &MonkeyCommanderApp) -> bool {
        self.game.as_ref().is_some_and(|game| game.matches(&app.games))
    }

    pub(super) fn new(app: &MonkeyCommanderApp, ctx: &egui::Context) -> Self {
        let sessions = app
            .ultimate_sessions
            .iter()
            .map(|t| {
                let mut history = Vec::new();
                if let Some(id) = t.client.protection_details().id {
                    for drive in [Drive::A, Drive::B] {
                        for item in t.client.recent(drive) {
                            history.push(RecentMount {
                                target: t.clone(),
                                drive,
                                item,
                                id: id.clone(),
                            });
                        }
                    }
                }
                let drives = if history.is_empty() {
                    Default::default()
                } else {
                    let c = t.client.clone();
                    mount::worker(ctx, move || c.drives())
                };
                Session {
                    target: t.clone(),
                    history,
                    drives,
                }
            })
            .collect();
        Self {
            sessions,
            game: Selection::capture(&app.games, &app.ultimate_sessions),
        }
    }

    pub(super) fn results(&self, app: &MonkeyCommanderApp, query: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        let query = query.trim().to_lowercase();
        for session in &self.sessions {
            for disk in &session.history {
                let row = recent_row(app, disk, session.drives.get());
                if row.matches(&query, "disk recent mount read only") {
                    rows.push(row);
                }
            }
        }
        if let Some(game) = &self.game {
            let transfer = game.matches(&app.games) && app.has_edition();
            if transfer {
                let row = Row {
                    group: "Selected version",
                    title: format!("{} transfer", game.title),
                    subtitle: "Operations Queue".into(),
                    path: game.path(),
                    badge: "",
                    reason: None,
                    hint: "Review the transfer and file results in the queue.".into(),
                    button: "Open queue",
                    glyph: Glyph::Download,
                    accent: BLUE(),
                    choice: Choice::Queue,
                };
                if row.matches(&query, "copy verify play file results") {
                    rows.push(row);
                }
            }
            for action in [LibraryAction::Copy, LibraryAction::Set, LibraryAction::Play] {
                if transfer && action == LibraryAction::Copy {
                    continue;
                }
                for session in &self.sessions {
                    let t = &session.target;
                    if !game.offers(action, t) {
                        continue;
                    }
                    let (title, words, glyph, button, hint) = match action {
                        LibraryAction::Copy => (
                            format!("Copy {} to {}", game.title, t.name),
                            "copy to and play verified transfer",
                            Glyph::Copy,
                            "Review copy",
                            "Review the destination and required files. Verification is mandatory.",
                        ),
                        LibraryAction::Set => (
                            "Use as disk set".into(),
                            "game library sides swap",
                            Glyph::Columns,
                            "Review set",
                            "Check the order and starting side. Start set never resets the C64.",
                        ),
                        LibraryAction::Play => (
                            format!("Play on {}", t.name),
                            "game library launch program",
                            Glyph::Resume,
                            "Review launch",
                            "Review the selected version before starting.",
                        ),
                    };
                    let reason = if app.has_frozen_game() {
                        Some("Resume the paused game first.".into())
                    } else {
                        game.check(&app.games, &app.ultimate_sessions, action, t)
                            .err()
                    };
                    let row = Row {
                        group: "Selected version",
                        title,
                        subtitle: format!(
                            "{} · {}",
                            ultimate::target_label(t),
                            if action == LibraryAction::Copy {
                                "Destination"
                            } else {
                                &game.title
                            }
                        ),
                        path: game.path(),
                        badge: "Blocked",
                        reason,
                        hint: hint.into(),
                        button,
                        glyph,
                        accent: games::workspace::device_color(t),
                        choice: Choice::Game(action, t.clone()),
                    };
                    if row.matches(&query, words) {
                        rows.push(row);
                    }
                }
            }
        }
        for session in &self.sessions {
            let t = &session.target;
            let row = Row {
                group: "Commands",
                title: "Device locks".into(),
                subtitle: ultimate::target_label(t),
                path: "Safe Mode · Device locks".into(),
                badge: "Offline",
                reason: (!connected(app, t))
                    .then(|| "Reconnect this Ultimate and reopen the finder.".into()),
                hint: "Review this Ultimate’s identity and protection settings.".into(),
                button: "Device locks",
                glyph: Glyph::Microchip,
                accent: games::workspace::device_color(t),
                choice: Choice::Locks(t.clone()),
            };
            if row.matches(&query, "safe mode storage protection") {
                rows.push(row);
            }
        }
        rows
    }

    pub(super) fn open(
        &self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        row: &Row,
    ) -> Result<Option<mount::Review>, String> {
        if let Some(reason) = &row.reason {
            return Err(reason.clone());
        }
        match &row.choice {
            Choice::Recent(disk) => {
                if !connected(app, &disk.target) || !disk.valid() || app.has_frozen_game() {
                    return Err("Check the selected Ultimate and reopen the finder.".into());
                }
                return Ok(Some(mount::Review::new(ctx, disk.clone())));
            }
            Choice::Game(action, t) => {
                if app.has_frozen_game() {
                    return Err("Resume the paused game first.".into());
                }
                self.game.as_ref().ok_or("Reopen the finder.")?.open(
                    &mut app.games,
                    &app.ultimate_sessions,
                    *action,
                    t,
                )?;
            }
            Choice::Locks(t) => {
                if !connected(app, t) {
                    return Err("Reconnect the selected Ultimate.".into());
                }
                protection::request_device_details(ctx, t);
            }
            Choice::Queue => app.queue_open = true,
        }
        Ok(None)
    }
}

fn recent_row(
    app: &MonkeyCommanderApp,
    disk: &RecentMount,
    drives: Option<&Result<Vec<DriveStatus>, String>>,
) -> Row {
    let t = &disk.target;
    let valid = connected(app, t) && disk.valid();
    let status = drives
        .and_then(|r| r.as_ref().ok())
        .and_then(|v| v.iter().find(|d| d.drive == disk.drive));
    let drive = drive_label(disk.drive, status);
    let (badge, reason) = if !valid {
        ("Blocked",Some("The connection, device identity or disk history changed. Check Device locks and reopen the finder.".into()))
    } else if app.has_frozen_game() {
        ("Blocked", Some("Resume the paused game first.".into()))
    } else if let Some(Err(e)) = drives {
        ("Offline", Some(format!("Cannot check {}. {e}", t.name)))
    } else if let Some(s) = status {
        if !s.enabled {
            (
                "Disabled",
                Some(format!(
                    "{drive} is disabled. Enable it in Drives before mounting."
                )),
            )
        } else {
            ("In use", t.client.library_disk_ready(s).err())
        }
    } else if drives.is_some() {
        (
            "Unavailable",
            Some(format!("{} did not report {drive}.", t.name)),
        )
    } else {
        ("", None)
    };
    Row {
        group: "Recent mounts",
        title: if valid {
            disk.item
                .path()
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            "Recent disk unavailable".into()
        },
        subtitle: format!("{} · {drive}", ultimate::target_label(t)),
        path: if valid {
            disk.item.path().display().to_string()
        } else {
            String::new()
        },
        badge,
        reason,
        hint: format!(
            "Review a read-only mount on {} · {drive}. No reset.",
            t.name
        ),
        button: "Review mount",
        glyph: Glyph::Drive,
        accent: games::workspace::device_color(t),
        choice: Choice::Recent(disk.clone()),
    }
}

impl Row {
    fn matches(&self, query: &str, keywords: &str) -> bool {
        let text = format!(
            "{} {} {} {} {}",
            self.group, self.title, self.subtitle, self.path, keywords
        )
        .to_lowercase();
        let mut words = query.split_whitespace().peekable();
        while let Some(word) = words.next() {
            if word == "drive" && matches!(words.peek(), Some(&"a" | &"b")) {
                let drive = words.next().unwrap();
                if !self
                    .subtitle
                    .to_lowercase()
                    .contains(&format!("· drive {drive}"))
                {
                    return false;
                }
            } else if !text.contains(word) {
                return false;
            }
        }
        true
    }

    pub(super) fn show(&self, ui: &mut Ui, selected: bool) -> Response {
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
        let label = format!(
            "{} · {}\n{}\n{}",
            self.title,
            self.subtitle,
            self.path,
            self.reason.as_deref().unwrap_or(&self.hint)
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        if !ui.is_rect_visible(r) {
            return response;
        }
        let p = ui.painter();
        if selected || response.hovered() || response.has_focus() {
            p.rect_filled(r, rad(5.), if selected { NAV_SEL() } else { TRACK() });
        }
        if selected {
            p.rect_filled(
                Rect::from_min_size(r.min, vec2(3., r.height())),
                rad(2.),
                BLUE(),
            );
        }
        let center = r.left_center() + vec2(23., 0.);
        p.rect_filled(
            Rect::from_center_size(center, vec2(30., 30.)),
            rad(6.),
            mix(self.accent, CARD(), 0.9),
        );
        icons::glyph(
            p,
            Rect::from_center_size(center, vec2(17., 17.)),
            self.glyph,
            self.accent,
        );
        let end = r.right_center() - vec2(14., 0.);
        let right = if self.reason.is_some() {
            p.text(
                end,
                Align2::RIGHT_CENTER,
                self.badge,
                semibold(12.),
                identity::ink(ORANGE),
            )
            .left()
                - 7.
        } else {
            icons::glyph(
                p,
                Rect::from_center_size(end, vec2(15., 15.)),
                if selected {
                    Glyph::ArrowRight
                } else {
                    Glyph::ChevronRight
                },
                if selected { BLUE() } else { TEXT_SOFT() },
            );
            end.x - 14.
        };
        let text = p.with_clip_rect(Rect::from_min_max(r.min, pos2(right, r.bottom())));
        let left = r.left_center() + vec2(48., 0.);
        text.text(
            left - vec2(0., 8.),
            Align2::LEFT_CENTER,
            &self.title,
            semibold(13.),
            TEXT(),
        );
        text.text(
            left + vec2(0., 9.),
            Align2::LEFT_CENTER,
            &self.subtitle,
            regular(12.),
            self.accent,
        );
        response.on_hover_text(label)
    }

    pub(super) fn footer(
        &self,
        ui: &mut Ui,
        app: &MonkeyCommanderApp,
        error: Option<&str>,
    ) -> (bool, bool) {
        if !self.path.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.path).font(regular(12.5))).truncate())
                .on_hover_text(&self.path);
        }
        let reason = error.or(self.reason.as_deref());
        let ink = identity::ink(if reason.is_some() { ORANGE } else { GREEN });
        egui::Frame::new()
            .fill(mix(ink, CARD(), 0.91))
            .corner_radius(rad(6.))
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(reason.unwrap_or(&self.hint)).font(regular(12.5)));
            });
        let (mut open, mut locks) = (false, false);
        buttons_row(ui, |ui| {
            if reason.is_none() {
                open = jb_btn(ui, self.button, true).clicked();
            } else {
                ui.add_enabled_ui(false, |ui| {
                    jb_btn(ui, "Unavailable", true);
                });
                if let Choice::Game(LibraryAction::Copy, t) = &self.choice
                    && connected(app, t)
                    && jb_btn(ui, "Device locks", false).clicked()
                {
                    protection::request_device_details(ui.ctx(), t);
                    locks = true;
                }
            }
            if ui.available_width() > 232. {
                ui.weak("↑ ↓  Select    Enter  Open    Esc  Close");
            }
        });
        (open, locks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_infra::{safety::Recent, ultimate::UltimateClient};

    fn target(host: &str) -> UltimateTarget {
        UltimateTarget {
            name: host.into(),
            site: monkey_commander_domain::remote::Site::parse_url(&format!(
                "ftp://anonymous@{host}"
            ))
            .unwrap(),
            client: Arc::new(UltimateClient::new(host, 80, "").unwrap()),
            http_port: 80,
            live: Default::default(),
            wake: None,
            accent: None,
        }
    }

    #[test]
    fn finder_search_includes_target_drive_and_full_path_for_identical_names() {
        let make = |device: &str, drive: Drive| Row {
            group: "Recent mounts",
            title: "Side A.d64".into(),
            subtitle: format!("{device} · {}", drive_label(drive, None)),
            path: "/SD/Night Shift/Side A.d64".into(),
            badge: "",
            reason: None,
            hint: String::new(),
            button: "Review mount",
            glyph: Glyph::Drive,
            accent: BLUE(),
            choice: Choice::Queue,
        };
        let rows = [
            make("Studio", Drive::A),
            make("Studio", Drive::B),
            make("Desk", Drive::B),
        ];
        assert_eq!(
            rows.iter()
                .filter(|r| r.matches("night side a.d64", ""))
                .count(),
            3
        );
        assert!(rows[1].matches("studio /sd/ni drive b", ""));
        assert!(!rows[1].matches("studio drive a", ""));
        assert!(!rows[2].matches("studio drive b", ""));
        let status = DriveStatus {
            drive: Drive::B,
            enabled: true,
            model: None,
            bus_id: Some(11),
            image_path: String::new(),
            image_file: String::new(),
        };
        assert_eq!(drive_label(Drive::B, Some(&status)), "Drive B · 11");
    }

    #[test]
    fn finder_hides_history_when_device_or_login_is_no_longer_verified() {
        let (ctx, mut app) = super::super::tests::setup();
        let original = target("studio.test");
        let disk = RecentMount {
            target: original.clone(),
            drive: Drive::A,
            id: "studio".into(),
            item: Recent::Device("/SD/private/game.d64".into()),
        };
        app.ultimate_sessions.push(original.clone());
        assert!(connected(&app, &original));
        assert!(!disk.valid());
        app.ultimate_sessions[0] = target("studio.test");
        assert!(!connected(&app, &original));
        let row = recent_row(&app, &disk, None);
        assert!(row.path.is_empty() && row.reason.is_some());
        assert!(!row.matches("private", "") && !row.matches("game.d64", ""));
        let catalog = Catalog::new(&app, &ctx);
        assert!(catalog.open(&mut app, &ctx, &row).is_err());
        assert!(app.actions.is_empty());
    }
}
