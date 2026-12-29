use super::*;
use backup::{icon, layout};
use disk_tools::chrome::{ActionStyle::*, action};
use sid_player::view::{button, item};

pub(super) fn tone(t: &UltimateTarget) -> Color32 {
    t.accent
        .map(identity::rgb)
        .unwrap_or_else(|| identity::automatic(&t.site.host))
}
fn sub(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).font(regular(12.)).color(TEXT_SOFT()));
}
fn line(ui: &mut Ui, g: Glyph, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        icon(ui, g, color);
        sub(ui, text);
    });
}
fn section(ui: &mut Ui, name: &str) {
    ui.label(RichText::new(name).font(semibold(11.)).color(TEXT_SOFT()));
}
impl Hub {
    pub(in crate::app::ultimate) fn show(
        &mut self,
        ctx: &egui::Context,
        app: &mut MonkeyCommanderApp,
        d: &mut UltimateDialog,
        esc: bool,
    ) -> bool {
        if self.stopping {
            self.finish_pause(app, d, ctx)
        }
        if esc
            && !self.stopping
            && self.queue_task.take().is_none()
            && self.review.take().is_none()
            && d.can_close()
        {
            return false;
        }
        let mut close = false;
        let bounds = ctx.content_rect().shrink(8.);
        let max = (bounds.size() - vec2(2., 2.)).max(vec2(1., 1.));
        let title = if self.connections {
            "Ultimate connections"
        } else {
            "Information"
        };
        egui::Window::new(title)
            .id(Id::unique("ultimate-connections"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .frame(
                egui::Frame::NONE
                    .fill(CARD())
                    .corner_radius(rad(FLAT_R))
                    .stroke(Stroke::new(1., BORDER()))
                    .shadow(ctx.global_style().visuals.window_shadow),
            )
            .default_rect(Rect::from_center_size(
                bounds.center(),
                vec2(992., 610.).min(max),
            ))
            .min_size(vec2(720., 433.).min(max))
            .max_size(max)
            .constrain_to(bounds)
            .show_with_grip(ctx, |ui| {
                let w = ui.available_width();
                ui.spacing_mut().item_spacing.y = 0.;
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icon(
                                ui,
                                if self.connections {
                                    Glyph::Cloud
                                } else {
                                    Glyph::Info
                                },
                                BLUE(),
                            );
                            ui.label(if self.connections { "Tools" } else { "C64" });
                            icon(ui, Glyph::ChevronRight, TEXT_SOFT());
                            ui.label(RichText::new(title).font(semibold(14.)));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                close = button(
                                    ui,
                                    Glyph::Close,
                                    "Close (Esc)",
                                    (self.stopping || !d.can_close())
                                        .then_some("Wait for device activity to finish."),
                                );
                                if access::offline() {
                                    sub(ui, "Ultimates offline");
                                    icon(ui, Glyph::Cloud, YELLOW)
                                } else if self.connections {
                                    sub(ui, format!("{} connected", app.ultimate_sessions.len()));
                                    icon(ui, Glyph::Microchip, TEAL)
                                } else {
                                    menubar::protection::transfer_status(
                                        ui,
                                        d.selected.is_some_and(|i| d.targets[i].client.protected()),
                                    );
                                }
                            });
                        });
                    });
                ui.separator();
                let h = (ui.available_height() - 47.).max(125.);
                let (area, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                let mut nav = area;
                nav.max.x = nav.left() + if w < 850. { 198. } else { 234. };
                ui.painter().rect_filled(nav, 0., INPUT_BG());
                ui.painter()
                    .vline(nav.right(), nav.y_range(), Stroke::new(1., BORDER()));
                let mut left = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("devices")
                        .max_rect(nav.shrink2(vec2(12., 15.))),
                );
                egui::ScrollArea::vertical()
                    .id_salt(self.connections)
                    .auto_shrink([false, false])
                    .show(&mut left, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 5.;
                        if self.connections {
                            self.connection_side(ui, app, d)
                        } else {
                            self.info_side(ui, app, d)
                        }
                    });
                let mut body = area;
                body.min.x = nav.right();
                let mut right = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("device-content")
                        .max_rect(body.shrink2(vec2(if w < 850. { 11. } else { 20. }, 18.))),
                );
                right.spacing_mut().item_spacing.y = 10.;
                egui::ScrollArea::vertical()
                    .id_salt((
                        self.connections,
                        self.tab,
                        self.review.is_some(),
                        self.queue_task,
                        self.reconnect,
                        access::offline(),
                    ))
                    .auto_shrink([false, false])
                    .show(&mut right, |ui| {
                        ui.set_width(ui.available_width());
                        if self.connections {
                            close |= self.connection_body(ui, app)
                        } else {
                            self.info_body(ui, app, d)
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.set_height(35.);
                    ui.add_space(8.);
                    line(
                        ui,
                        if self.connections {
                            Glyph::Check
                        } else {
                            Glyph::Eye
                        },
                        TEAL,
                        if self.connections {
                            "Protection unchanged"
                        } else {
                            "Read-only checks"
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(15.);
                        sub(
                            ui,
                            if self.connections {
                                "Ultimate traffic only"
                            } else {
                                "No input, mounts or resets"
                            },
                        );
                        icon(
                            ui,
                            if self.connections {
                                Glyph::Desktop
                            } else {
                                Glyph::Info
                            },
                            TEXT_SOFT(),
                        );
                    });
                });
            });
        !close
    }
}
fn tabs() -> [(Glyph, &'static str); 3] {
    [
        (Glyph::Columns, "Capabilities"),
        (
            Glyph::Drive,
            tr!("Диски и периферия", "Drives and peripherals"),
        ),
        (
            Glyph::Microchip,
            tr!("Прошивка и версии", "Firmware and versions"),
        ),
    ]
}

fn row(
    ui: &mut Ui,
    g: Glyph,
    ink: Color32,
    name: &str,
    detail: &str,
    state: &str,
    color: Color32,
    open: Option<bool>,
) -> bool {
    let (r, res) = ui.allocate_exact_size(
        vec2(ui.available_width(), 56.),
        if open.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter_at(r);
    let c = r.left_center();
    if let Some(expanded) = open {
        res.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                res.enabled(),
                expanded,
                format!("{name} · {state}"),
            )
        });
        if expanded || res.hovered() || res.has_focus() {
            p.rect_filled(r, rad(3.), if expanded { BLUE_SOFT() } else { HOVER() });
        }
        icons::glyph(
            &p,
            Rect::from_center_size(r.right_center() - vec2(12., 0.), vec2(13., 13.)),
            if expanded {
                Glyph::ChevronDown
            } else {
                Glyph::ChevronRight
            },
            TEXT_SOFT(),
        );
    }
    let right = r.right() - if open.is_some() { 28. } else { 12. };
    let label = p.text(
        pos2(right, c.y),
        Align2::RIGHT_CENTER,
        state,
        semibold(12.),
        color,
    );
    icons::glyph(
        &p,
        Rect::from_center_size(label.left_center() - vec2(12., 0.), vec2(14., 14.)),
        if color == TEAL {
            Glyph::Check
        } else {
            Glyph::Info
        },
        color,
    );
    icons::glyph(
        &p,
        Rect::from_center_size(c + vec2(20., 0.), vec2(16., 16.)),
        g,
        ink,
    );
    let pen = p.with_clip_rect(Rect::from_min_max(
        r.min,
        pos2(label.left() - 24., r.bottom()),
    ));
    pen.text(
        c + vec2(37., -9.),
        Align2::LEFT_CENTER,
        name,
        semibold(13.),
        TEXT(),
    );
    pen.text(
        c + vec2(37., 10.),
        Align2::LEFT_CENTER,
        detail,
        regular(11.5),
        TEXT_SOFT(),
    );
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1., BORDER()));
    res.on_hover_text(format!("{name} · {detail}")).clicked()
}
fn evidence_list(ui: &mut Ui, checks: &[Row], last: bool, expanded: &mut Option<usize>) {
    layout::list().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        for (k, r) in checks.iter().enumerate() {
            let (status, color) = match r.evidence {
                Evidence::Available => ("Available", TEAL),
                Evidence::Unavailable => ("Unavailable", YELLOW),
                Evidence::Untested => ("Untested", TEXT_SOFT()),
            };
            let active = *expanded == Some(k);
            if row(
                ui,
                r.glyph,
                if r.glyph == Glyph::Folder {
                    YELLOW
                } else {
                    TEXT_SOFT()
                },
                r.name,
                &r.summary,
                if last { "Last seen" } else { status },
                if last { TEXT_SOFT() } else { color },
                Some(active),
            ) {
                *expanded = (!active).then_some(k)
            }
            if active {
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(15, 10))
                    .show(ui, |ui| {
                        if last {
                            ui.strong(status);
                        }
                        sub(ui, &r.why);
                    });
            }
        }
    });
}
pub(in crate::app::ultimate) fn live_capabilities(
    ui: &mut Ui,
    t: &UltimateTarget,
    status: &Status,
    expanded: &mut Option<usize>,
) {
    egui::CollapsingHeader::new("Capabilities").show(ui, |ui| {
        evidence_list(ui, &rows(t, Some(status)), false, expanded);
    });
}
fn bottom(ui: &mut Ui) {
    ui.add_space((ui.available_height() - 56.).max(0.));
    ui.separator();
}

fn details(ui: &mut Ui, fields: impl FnOnce(&mut Ui)) {
    layout::list().inner_margin(15).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let width = (ui.available_width() * 0.32).min(200.);
        egui::Grid::new("connection-details")
            .num_columns(2)
            .min_col_width(width)
            .max_col_width(ui.available_width() - width - 14.)
            .spacing(vec2(12., 11.))
            .show(ui, fields);
    });
}

fn field(ui: &mut Ui, name: &str, text: &str) {
    sub(ui, name);
    ui.add(egui::Label::new(RichText::new(text).font(regular(13.))).wrap());
    ui.end_row();
}

/// Keep saved profiles in the same order and show a login only for a disconnected profile.
fn machines(ui: &mut Ui, app: &MonkeyCommanderApp, connect: bool) -> Option<usize> {
    let mut selected = None;
    layout::list().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        let mut any = false;
        let mut device = |name: &str,
                          color: Color32,
                          live: Option<&UltimateTarget>,
                          index: Option<usize>| {
            if any {
                ui.separator();
            }
            any = true;
            let state = live.map(route).unwrap_or(if access::offline() {
                "Offline"
            } else {
                "Disconnected"
            });
            ui.horizontal(|ui| {
                ui.set_height(55.);
                ui.add_space(7.);
                icon(ui, Glyph::Microchip, color);
                let w = (ui.available_width() - if connect { 126. } else { 5. }).max(1.);
                ui.allocate_ui_with_layout(vec2(w, 36.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    ui.spacing_mut().item_spacing.y = 3.;
                    ui.add(egui::Label::new(RichText::new(name).font(semibold(12.))).truncate())
                        .on_hover_text(name);
                    sub(ui, state);
                });
                if connect {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(9.);
                        if live.is_some() {
                            sub(ui, "Connected");
                            icon(ui, Glyph::Check, TEAL);
                        } else if let Some(i) = index {
                            let why = app
                                .sidebar_login
                                .is_some()
                                .then_some("Wait for the current login to finish.");
                            if action(ui, Glyph::Refresh, "Connect", Secondary, why) {
                                selected = Some(i);
                            }
                        }
                    });
                }
            });
        };
        for (i, p) in app
            .settings
            .connections
            .iter()
            .enumerate()
            .filter(|(_, p)| p.ultimate_http_port.is_some())
        {
            let t = app
                .ultimate_sessions
                .iter()
                .find(|t| remote::matches_ultimate(p, t));
            device(
                &identity::profile_name(p),
                identity::profile_accent(p),
                t,
                Some(i),
            );
        }
        for t in &app.ultimate_sessions {
            if !app
                .settings
                .connections
                .iter()
                .any(|p| p.ultimate_http_port.is_some() && remote::matches_ultimate(p, t))
            {
                device(&t.name, tone(t), Some(t), None);
            }
        }
        if !any {
            sub(ui, "No saved Ultimates");
        }
    });
    selected
}

fn job_title(task: &Task) -> &'static str {
    match (&task.spec, task.verify) {
        (OpSpec::Copy { .. }, true) => "Copy & verify",
        (OpSpec::Move { .. }, true) => "Move & verify",
        _ => "Operations queue",
    }
}

fn job_status(task: &Task) -> String {
    match &task.state {
        State::Pending => "Queued".into(),
        State::Running(j) if j.name_review.is_some() => "Review names".into(),
        State::Running(j) if j.total > 0 => format!("In progress · {:.0}%", j.fraction() * 100.),
        State::Running(_) => "In progress".into(),
        State::Done(_) => "Completed".into(),
        State::Cancelled => "Cancelled".into(),
        State::Failed(_) => "Failed".into(),
    }
}

fn job_meter(ui: &mut Ui, task: &Task) {
    if let State::Running(j) = &task.state
        && j.total > 0
    {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.), Sense::hover());
        icons::bar(ui.painter(), r, j.fraction(), YELLOW);
    }
}

impl Hub {
    fn queue_detail(&mut self, ui: &mut Ui, app: &mut MonkeyCommanderApp, id: u64) -> bool {
        layout::heading(
            ui,
            Glyph::Columns,
            "Operations queue",
            "Ultimate connections · Current operation",
        );
        if let Some(task) = app.queue.tasks.iter().find(|t| t.id == id) {
            let devices = identity::Directory {
                saved: &app.settings.connections,
                live: &app.ultimate_sessions,
            };
            let location = |p: &std::path::Path| {
                if let Some((site, path)) = monkey_commander_domain::remote::split(p) {
                    let device = devices.get(p).map(|d| d.name).unwrap_or(site.host);
                    format!("{device} · {path}")
                } else {
                    p.display().to_string()
                }
            };
            details(ui, |ui| {
                field(ui, "Operation", &task.title);
                if let OpSpec::Copy { sources, dest, .. } | OpSpec::Move { sources, dest, .. } =
                    &task.spec
                {
                    if let [one] = sources.as_slice() {
                        field(ui, "Source", &location(one));
                    } else {
                        field(ui, "Sources", &format!("{} items", sources.len()));
                    }
                    field(ui, "Destination", &location(dest));
                    field(
                        ui,
                        "Verification",
                        if task.verify { "SHA-256" } else { "Off" },
                    );
                }
                field(ui, "Status", &job_status(task));
                if matches!(task.state, State::Running(_)) {
                    field(ui, "Progress", &progress_text(task));
                }
            });
            job_meter(ui, task);
        } else {
            sub(ui, "The operation has been removed from the queue.");
        }
        if let Some(why) = app.offline_blocker() {
            layout::notice(ui, Glyph::Info, YELLOW, why);
        } else {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "No pending device operations. Return to the connection review when ready.",
            );
        }
        bottom(ui);
        ui.horizontal(|ui| {
            if action(ui, Glyph::Columns, "Full queue", Plain, None) {
                app.queue_open = true;
                return true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, Glyph::ArrowLeft, "Back to connections", Main, None) {
                    self.queue_task = None;
                }
            });
            false
        })
        .inner
    }

    fn info_side(&mut self, ui: &mut Ui, app: &MonkeyCommanderApp, d: &mut UltimateDialog) {
        if let Some(target) = d.selected.and_then(|i| d.targets.get(i)) {
            backup::create::computer(ui, target);
        }
        section(ui, "ULTIMATE");
        for (i, t) in d.targets.iter().enumerate() {
            let disabled = d.pending.is_some();
            let response = ui
                .add_enabled_ui(!disabled, |ui| {
                    item(
                        ui,
                        d.selected == Some(i),
                        Glyph::Microchip,
                        tone(t),
                        &t.name,
                        route(t),
                    )
                })
                .inner;
            if response
                .on_hover_text(target_label(t))
                .on_disabled_hover_text("Wait for the current device check to finish.")
                .clicked()
                && d.selected != Some(i)
            {
                d.selected = Some(i);
                d.status = None;
                d.error = None;
                d.refresh = true;
                self.expanded = None;
                self.refreshed = false;
            }
        }
        if d.targets.is_empty() {
            for (i, t) in app.connection_history.iter().enumerate() {
                if item(
                    ui,
                    self.last_index == i,
                    Glyph::Microchip,
                    t.accent,
                    &t.name,
                    "Last seen",
                )
                .clicked()
                {
                    self.last_index = i;
                    self.expanded = None
                }
            }
        }
        ui.add_space(7.);
        ui.separator();
        for (i, (glyph, label)) in tabs().iter().copied().enumerate() {
            if item(ui, self.tab == i, glyph, BLUE(), label, "")
                .on_hover_text(label)
                .clicked()
            {
                self.tab = i;
                self.expanded = None
            }
        }
        if let Some(t) = d.selected.and_then(|i| d.targets.get(i)) {
            ui.add_space((ui.available_height() - 78.).max(0.));
            ui.separator();
            line(
                ui,
                Glyph::Check,
                tone(t),
                &format!("{} · {}", identity_label(t), route(t)),
            );
            if let Some(info) = d.status.as_ref().and_then(|s| s.info.as_ref().ok()) {
                line(
                    ui,
                    Glyph::Microchip,
                    TEXT_SOFT(),
                    &format!(
                        "Firmware {} · Core {}",
                        info.firmware_version,
                        info.core_version.as_deref().unwrap_or("—")
                    ),
                );
            }
        }
    }
    fn info_body(&mut self, ui: &mut Ui, app: &mut MonkeyCommanderApp, d: &mut UltimateDialog) {
        let t = d.selected.and_then(|i| d.targets.get(i));
        let saved = app.connection_history.get(self.last_index);
        let (g, title) = tabs()[self.tab];
        if let Some(t) = t {
            layout::heading(
                ui,
                g,
                title,
                &format!(
                    "{} · {} · {} · {}:{}",
                    t.name,
                    identity_label(t),
                    route(t),
                    t.site.host,
                    t.http_port
                ),
            );
            if self.tab == 0 {
                evidence_list(ui, &rows(t, d.status.as_ref()), false, &mut self.expanded);
            } else if let Some(status) = &d.status {
                if self.tab == 1 {
                    if let Ok(p) = &status.peripherals {
                        for drive in &p.drives {
                            if let Some(set) =
                                DiskSet::find(&app.ultimate_disk_sets, &t.client, drive.drive)
                            {
                                ui.strong(format!("{} · {}", drive_name(drive.drive), set.name));
                                if let Some(m) = ui
                                    .add_enabled_ui(d.pending.is_none(), |ui| {
                                        set.controls(ui, drive)
                                    })
                                    .inner
                                {
                                    d.start(ui.ctx(), Request::MountSet(m));
                                    return;
                                }
                            }
                        }
                    }
                    status.drive_rows(ui, &t.client);
                } else {
                    status.version_rows(ui);
                }
            }
        } else if let Some(last) = saved {
            layout::heading(ui, g, title, &last.name);
            layout::notice(
                ui,
                Glyph::Info,
                YELLOW,
                "Disconnected. These saved observations are from the last login.",
            );
            match self.tab {
                0 => evidence_list(ui, &last.rows, true, &mut self.expanded),
                2 if last.status.is_some() => last.status.as_ref().unwrap().version_rows(ui),
                _ => sub(ui, "Reconnect to check current details."),
            }
        }
        if d.pending.is_some() || d.error.is_some() || d.notice.is_some() {
            d.command_feedback(ui);
        } else if self.refreshed {
            if d.status
                .as_ref()
                .is_some_and(|s| s.info.is_err() || s.peripherals.is_err())
                || t.is_some_and(|t| t.client.mixer_reported().is_none())
            {
                line(
                    ui,
                    Glyph::Info,
                    YELLOW,
                    "Partial reply. Unconfirmed features remain untested.",
                );
            } else {
                line(ui, Glyph::Check, TEAL, "Read-only status refreshed.")
            }
        }
        bottom(ui);
        let mut refresh = std::mem::take(&mut d.refresh);
        ui.horizontal(|ui| {
            if action(
                ui,
                Glyph::Cloud,
                if access::offline() {
                    "Review offline mode"
                } else {
                    "Work offline…"
                },
                Plain,
                d.pending
                    .is_some()
                    .then_some("Wait for the device check to finish."),
            ) {
                self.connections = true;
                self.reconnect = false;
                self.review = None;
                self.error.clear();
                refresh = false;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let reason = if t.is_none() {
                    Some("Resume connections and reconnect this Ultimate first.")
                } else if d.pending.is_some() {
                    Some("The current status check is still running.")
                } else {
                    None
                };
                if action(ui, Glyph::Refresh, "Refresh status", Main, reason) {
                    refresh = true;
                    self.refreshed = true;
                }
            });
        });
        if refresh && d.selected.is_some() {
            d.start(ui.ctx(), Request::Refresh)
        }
    }
}
impl Hub {
    fn connection_side(&mut self, ui: &mut Ui, app: &MonkeyCommanderApp, d: &mut UltimateDialog) {
        section(ui, "ALL ULTIMATES");
        machines(ui, app, false);
        ui.add_space(10.);
        ui.separator();
        section(ui, "PAUSED WHEN OFFLINE");
        line(ui, Glyph::Search, TEXT_SOFT(), "Discovery and wake");
        line(ui, Glyph::Cloud, TEXT_SOFT(), "FTP and REST requests");
        line(ui, Glyph::Refresh, TEXT_SOFT(), "Reconnect and heartbeat");
        ui.add_space(8.);
        ui.separator();
        section(ui, "STILL AVAILABLE");
        line(ui, Glyph::Desktop, TEXT_SOFT(), "Local files and tools");
        line(ui, Glyph::Folder, YELLOW, "NAS and catalogues");
        if !d.targets.is_empty() || !app.connection_history.is_empty() {
            ui.add_space((ui.available_height() - 50.).max(0.));
            let why = (self.stopping || self.review.is_some() || self.queue_task.is_some())
                .then_some("Finish or cancel the connection review first.");
            if action(ui, Glyph::ArrowLeft, "Information", Plain, why) {
                self.connections = false;
                self.expanded = None;
                self.refreshed = false;
                self.tab = 0;
                if !d.targets.is_empty() {
                    d.selected.get_or_insert(0);
                    d.refresh = d.status.is_none();
                }
            }
        }
    }
    fn connection_body(&mut self, ui: &mut Ui, app: &mut MonkeyCommanderApp) -> bool {
        if !self.error.is_empty() {
            layout::notice(ui, Glyph::Info, RED, &self.error);
        }
        if self.stopping {
            layout::heading(
                ui,
                Glyph::Cloud,
                "Closing Live View",
                "Waiting for the stream stop replies…",
            );
            return false;
        }
        if access::offline() {
            layout::heading(
                ui,
                Glyph::Cloud,
                "Working offline",
                "All Ultimates · Both network routes",
            );
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "Ultimate discovery, wake, file access and control requests are paused. This choice survives a restart.",
            );
            details(ui, |ui| {
                field(ui, "Connections", "Paused for all Ultimates");
                field(ui, "Open device tabs", "Locations kept · Disconnected");
                field(ui, "Safe Mode", "Unchanged · Device locks retained");
                field(ui, "PC and NAS", "Available");
                field(
                    ui,
                    "Resume",
                    "Choose which machine to reconnect afterwards.",
                );
            });
            bottom(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, Glyph::Refresh, "Resume connections", Main, None) {
                    match resume() {
                        Ok(()) => {
                            self.error.clear();
                            self.reconnect = true;
                        }
                        Err(e) => self.error = format!("Could not resume connections. {e}"),
                    }
                }
            });
            return false;
        }
        if let Some(id) = self.queue_task {
            return self.queue_detail(ui, app, id);
        }
        let work = Review::read(app);
        let why = app.offline_blocker();
        if self.reconnect {
            layout::heading(
                ui,
                Glyph::Cloud,
                "Connections enabled",
                "Choose which Ultimate to reconnect",
            );
            layout::notice(
                ui,
                Glyph::Info,
                TEAL,
                "No automatic logins. Streams and playback timers stay stopped.",
            );
            if let Some(i) = machines(ui, app, true) {
                app.connect_saved(i, false);
                return true;
            }
            bottom(ui);
            return ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(ui, Glyph::Cloud, "Work offline…", Secondary, None) {
                        self.reconnect = false;
                    }
                    if action(ui, Glyph::Gear, "Manage connections…", Plain, None) {
                        app.open_connect(None);
                        return true;
                    }
                    false
                })
                .inner;
        }
        let reviewing = self.review.is_some();
        let n = work.devices.len();
        layout::heading(
            ui,
            Glyph::Cloud,
            if reviewing {
                "Work offline?"
            } else {
                "Work offline"
            },
            if reviewing {
                "Applies to every Ultimate in Monkey Commander"
            } else {
                "Suspend Ultimate connections on this PC"
            },
        );
        let job = app.active_device_job();
        layout::list().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            if let Some(job) = job {
                row(
                    ui,
                    Glyph::Copy,
                    YELLOW,
                    job_title(job),
                    &job.title,
                    &job_status(job),
                    YELLOW,
                    None,
                );
                job_meter(ui, job);
            }
            for d in &app.detached_ultimate {
                if let Some(l) = &d.live_screen {
                    row(
                        ui,
                        Glyph::Desktop,
                        BLUE(),
                        if reviewing {
                            "Close Live View"
                        } else {
                            "Live View"
                        },
                        &format!("{} · Stop video and audio", l.control_target.name),
                        "Will close",
                        BLUE(),
                        None,
                    );
                }
            }
            for name in &work.timers {
                row(
                    ui,
                    Glyph::Music,
                    PURPLE,
                    if reviewing {
                        "Disarm the SID timer"
                    } else {
                        "SID auto-advance"
                    },
                    &format!("{name} · The current tune keeps playing."),
                    "Will disarm",
                    BLUE(),
                    None,
                );
            }
            if reviewing {
                row(
                    ui,
                    Glyph::Cloud,
                    TEXT_SOFT(),
                    &format!("Disconnect {n} Ultimate{}", if n == 1 { "" } else { "s" }),
                    "Keep tabs, saved connections and device locks.",
                    "On confirmation",
                    BLUE(),
                    None,
                );
            } else if work.idle() && job.is_none() {
                row(
                    ui,
                    Glyph::Check,
                    TEAL,
                    if why.is_some() {
                        "Device in use"
                    } else {
                        "No active device work"
                    },
                    "No queued transfers, streams or playback timers.",
                    if why.is_some() { "Wait" } else { "Ready" },
                    if why.is_some() { YELLOW } else { TEAL },
                    None,
                );
            }
        });
        if let Some(reason) = why {
            layout::notice(ui, Glyph::Info, YELLOW, reason)
        } else {
            layout::notice(
                ui,
                Glyph::Info,
                TEAL,
                if reviewing {
                    "Device access stays paused after restarting. Resume connections manually. No automatic logins or playback."
                } else {
                    "No new Ultimate connections while offline. Existing tabs keep their locations. PC and NAS access continue."
                },
            );
        }
        sub(
            ui,
            "Disks stay mounted and programs keep running. Safe Mode and saved locks stay in effect.",
        );
        bottom(ui);
        let queue_id = job.map(|task| task.id);
        ui.horizontal(|ui| {
            if queue_id.is_some() && action(ui, Glyph::Columns, "Show in queue", Plain, None) {
                self.queue_task = queue_id;
                self.review = None;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if reviewing {
                    if action(ui, Glyph::Cloud, "Work offline", Main, why) {
                        self.begin_pause(app);
                        ui.ctx().request_repaint();
                    }
                    if action(ui, Glyph::Close, "Cancel", Secondary, None) {
                        self.review = None;
                    }
                } else if action(ui, Glyph::Cloud, "Review & disconnect…", Main, why) {
                    self.error.clear();
                    self.review = Some(work);
                }
            });
        });
        false
    }
}
