//! The same session and review are used by the player, Live View and tray.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::app) enum LiveTool {
    Open,
    Studio,
    Mixer,
}

pub(super) fn timing(ui: &mut Ui, elapsed: Option<Instant>, length: Option<Duration>) {
    let time = elapsed.map(|s| s.elapsed());
    let fraction = time
        .zip(length.filter(|v| !v.is_zero()))
        .map_or(0., |(a, b)| (a.as_secs_f32() / b.as_secs_f32()).min(1.));
    ui.add(
        egui::ProgressBar::new(fraction)
            .desired_height(5.)
            .fill(BLUE()),
    );
    ui.horizontal(|ui| {
        sub(
            ui,
            time.map(|d| format!("{} estimated", clock(d)))
                .unwrap_or_else(|| "Time unavailable".into()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(len) = length {
                sub(ui, format!("HVSC · {}", clock(len)))
            } else {
                ui.colored_label(YELLOW, "Length unknown");
            }
        });
    });
    if elapsed.is_some() {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

fn label(f: &Track) -> String {
    format!("{} · Subtune {}", f.meta.title, f.entry.song)
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Now {
    #[serde(skip)]
    current: Option<(usize, Instant)>,
    track: Option<Track>,
    #[serde(skip)]
    elapsed: Option<Instant>,
    next: Option<String>,
    reason: Option<String>,
    armed: bool,
}
#[derive(Serialize, Deserialize)]
enum Request {
    Queue,
    Review(usize, Option<u16>),
    Live,
}
impl Now {
    fn read(player: &mut Player, t: &UltimateTarget, id: &str) -> Self {
        let q = player.queues.get_mut(id);
        let reason = guard(Some(t), id);
        let Some(q) = q else {
            return Self {
                reason,
                ..Default::default()
            };
        };
        let elapsed = q.sync(t);
        let i = q.playing();
        Self {
            current: q.current,
            track: i.map(|i| q.files[i].clone()),
            elapsed,
            next: q.files.get(i.map_or(0, |i| i + 1)).map(label),
            reason,
            armed: q.timer.is_some(),
        }
    }
    fn track_row(&self, ui: &mut Ui, detail: &str, show_song: bool) {
        let Some(f) = &self.track else {
            sub(ui, "No tracked SID playback");
            return;
        };
        ui.horizontal(|ui| {
            cover(ui, 60., &f.meta.title);
            ui.vertical(|ui| {
                let name = if show_song {
                    label(f)
                } else {
                    f.meta.title.clone()
                };
                ui.add(egui::Label::new(RichText::new(&name).font(semibold(14.))).truncate())
                    .on_hover_text(name);
                sub(ui, detail);
            });
        });
        timing(ui, self.elapsed, f.length());
    }
    fn transport(&self, ui: &mut Ui, tray: bool) -> Option<Request> {
        let prev = self.current.and_then(|(i, _)| i.checked_sub(1));
        let next = self
            .next
            .as_ref()
            .map(|_| self.current.map_or(0, |(i, _)| i + 1));
        let mut request = None;
        for (i, g, name, why) in [
            (
                prev,
                Glyph::PreviousTune,
                if tray { "Previous file" } else { "Previous" },
                "No previous file is available.",
            ),
            (
                next,
                Glyph::NextTune,
                if self.current.is_none() {
                    "Start queue"
                } else if tray {
                    "Next file"
                } else {
                    "Next"
                },
                "No next file is available. Add a file to the queue.",
            ),
        ] {
            let disabled = self.reason.as_deref().or(i.is_none().then_some(why));
            if action(ui, g, name, if tray { Plain } else { Secondary }, disabled)
                && let Some(i) = i
            {
                request = Some(Request::Review(i, None))
            }
        }
        if !tray && let (Some((i, _)), Some(f)) = (self.current, &self.track) {
            let mut n = f.entry.song;
            let r = ui.add_enabled_ui(self.reason.is_none(), |ui| song(ui, &mut n, f.meta.songs));
            r.response
                .on_disabled_hover_text(self.reason.as_deref().unwrap_or_default());
            if r.inner {
                request = Some(Request::Review(i, Some(n)))
            }
        }
        request
    }
    fn drawer(&self, ui: &mut Ui) -> Option<Request> {
        let mut result = None;
        let wide = ui.available_width() > 535.;
        let left = ui.available_width() * 0.60;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(if wide { left } else { ui.available_width() });
                if let Some(f) = &self.track {
                    self.track_row(
                        ui,
                        &format!("{} · Subtune {}", f.meta.author, f.entry.song),
                        false,
                    )
                } else {
                    sub(ui, "No tracked SID playback");
                }
                ui.horizontal_wrapped(|ui| {
                    result = self.transport(ui, false);
                });
            });
            if wide {
                frame().show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        title(
                            ui,
                            if self.track.is_some() {
                                "Up next"
                            } else {
                                "First in queue"
                            },
                        );
                        let name = self.next.as_deref().unwrap_or("End of queue");
                        ui.add(egui::Label::new(name).truncate())
                            .on_hover_text(name);
                        if self.armed {
                            ui.colored_label(TEAL, "Auto-advance armed");
                        }
                        if action(ui, Glyph::Music, "Open SID queue", Plain, None) {
                            result = Some(Request::Queue);
                        }
                    })
                });
            }
        });
        if !wide {
            if action(ui, Glyph::Music, "Open SID queue", Plain, None) {
                result = Some(Request::Queue);
            }
            if let Some(next) = &self.next {
                sub(ui, format!("Up next · {next}"));
            }
        }
        result
    }
}

// A live viewport only owns presentation state. Commands return to the main
// window for review with the originating connection and launch stamp.
#[derive(Default)]
pub(in crate::app) struct LivePanel {
    pub(in crate::app) open: bool,
    now: Now,
    request: Option<Request>,
    #[cfg(any(windows, target_os = "linux"))]
    generation: u64,
}

#[cfg(any(windows, target_os = "linux"))]
#[derive(Serialize, Deserialize)]
pub(in crate::app) struct PanelPoll(u64, Option<Request>);

#[cfg(any(windows, target_os = "linux"))]
#[derive(Serialize, Deserialize)]
pub(in crate::app) struct PanelState(u64, Now, Option<usize>, Option<Duration>);

#[cfg(any(windows, target_os = "linux"))]
impl LivePanel {
    pub(in crate::app) fn remote_poll(&mut self, refresh: bool) -> Option<PanelPoll> {
        (self.request.is_some() || (self.open && refresh))
            .then(||PanelPoll(self.generation, self.request.take()))
    }

    pub(in crate::app) fn remote_update(&mut self, app: &mut MonkeyCommanderApp, ctx:&egui::Context,
        target:&UltimateTarget, query:PanelPoll) -> PanelState {
        // Keep the real launch Instant in the file manager. A delayed request
        // cannot select a song against a queue that has since advanced.
        self.open=true;
        if self.generation==query.0 { self.request=query.1; }
        let before=self.now.current;
        app.update_sid_panel(ctx,self,target);
        if self.now.current!=before {self.generation=self.generation.wrapping_add(1);}
        PanelState(self.generation,self.now.clone(),self.now.current.map(|c|c.0),
            self.now.elapsed.map(|t| t.elapsed()))
    }

    pub(in crate::app) fn remote_display(&mut self, state:PanelState) {
        self.generation=state.0;
        self.now=state.1;
        let now=Instant::now();
        self.now.current=state.2.map(|i|(i,now));
        self.now.elapsed=state.3.and_then(|elapsed|now.checked_sub(elapsed));
    }
}
impl LivePanel {
    pub(in crate::app) fn draw(&mut self, ui: &mut Ui) {
        self.request = self.now.drawer(ui);
    }
}

impl Player {
    fn take_request(
        &mut self,
        t: &UltimateTarget,
        id: &str,
        expected: Option<(usize, Instant)>,
        request: Request,
    ) {
        match request {
            Request::Queue => self.page(Page::Queue),
            Request::Live => {
                self.live_tool = Some(LiveTool::Open);
            }
            Request::Review(i, subtune) => {
                let Some(q) = self.queues.get_mut(id) else {
                    return;
                };
                q.sync(t);
                if q.current != expected || i >= q.files.len() {
                    self.error = "Playback changed. Check the queue before playing.".into();
                    return;
                }
                q.disarm("Manual playback selected.");
                let mut track = q.files[i].clone();
                if let Some(song) = subtune {
                    track.entry.song = song
                }
                self.review = Some(Review {
                    track,
                    index: Some(i),
                });
                self.error.clear();
            }
        }
    }

    pub(super) fn timing_page(&mut self, ui: &mut Ui, t: Option<&UltimateTarget>, id: &str) {
        let name = t.map_or("Choose a connected Ultimate", |t| t.name.as_str());
        layout::heading(
            ui,
            Glyph::Performance,
            "Auto-advance",
            &format!("{name} · Current session only"),
        );
        let Some(t) = t else {
            hint(ui, "Connect an Ultimate and start a SID manually.");
            return;
        };
        if id.is_empty() {
            hint(
                ui,
                "Verify this Ultimate in Safe Mode → Device locks first.",
            );
            return;
        }
        let now = Now::read(self, t, id);
        if let Some(track) = &now.track {
            frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let length = track.length().map_or_else(
                    || "No matching subtune length".into(),
                    |d| format!("HVSC length · {}", clock(d)),
                );
                now.track_row(ui, &length, true);
                ui.add_space(7.);
                info(
                    ui,
                    "Next file",
                    now.next.as_deref().unwrap_or("End of queue"),
                );
            });
        }
        let q = self.queues.entry(id.to_owned()).or_default();
        let mut armed = q.timer.is_some();
        let why = if armed { None } else { q.can_arm(t, id).err() };
        let toggle = ui
            .add_enabled(
                why.is_none(),
                egui::Checkbox::new(
                    &mut armed,
                    RichText::new("Advance automatically at the HVSC length").font(semibold(14.)),
                ),
            )
            .on_disabled_hover_text(why.as_deref().unwrap_or_default());
        if toggle.changed() {
            if armed {
                if let Err(e) = q.arm(ui.ctx(), t, id) {
                    q.timing_note = e;
                }
            } else {
                q.disarm("Manual advance. No commands will be sent at the end.");
            }
            self.status.clear();
        }
        sub(
            ui,
            "Elapsed time is estimated on this PC. A tune may still be playing when the next file starts.",
        );
        if !q.timing_note.is_empty() {
            hint(ui, &q.timing_note);
        }
        if let Some(why) = why {
            if why != q.timing_note {
                hint(ui, &why);
            }
        } else if q.timer.is_some() {
            ui.horizontal_wrapped(|ui| {
                icon(ui, Glyph::Check, TEAL);
                sub(
                    ui,
                    format!(
                        "Timer armed for {}. A failed launch stops the queue.",
                        t.name
                    ),
                );
            });
        } else if q.timing_note.is_empty() {
            sub(ui, "Manual advance · No commands will be sent at the end.");
        }
        ui.add_space((ui.available_height() - 57.).max(5.));
        ui.separator();
        if action(ui, Glyph::ArrowLeft, "Back to queue", Plain, None) {
            self.page(Page::Queue);
        }
    }
    pub(super) fn live_page(&mut self, ui: &mut Ui, t: Option<&UltimateTarget>, id: &str) {
        layout::heading(
            ui,
            Glyph::Desktop,
            "Live View",
            t.map_or("Choose a connected Ultimate", |t| t.name.as_str()),
        );
        let Some(t) = t else {
            hint(ui, "Connect a C64 Ultimate to open Live View.");
            return;
        };
        let now = Now::read(self, t, id);
        let why = live_reason(t);
        let height = (ui.available_height() - 275.).clamp(117., 280.);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter()
            .rect_filled(area, rad(6.), Color32::from_rgb(22, 21, 36));
        if let Some(pic) = &self.picture {
            let size = pic.size_vec2();
            let r = Rect::from_center_size(
                area.center(),
                size * (area.width() / size.x).min(height / size.y),
            );
            ui.painter().image(
                pic.id(),
                r,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        } else {
            let r = Rect::from_center_size(area.center(), vec2(180., 35.));
            let mut center = ui.new_child(egui::UiBuilder::new().max_rect(r));
            if action(
                &mut center,
                Glyph::Desktop,
                "Open Live View",
                Secondary,
                why,
            ) {
                self.live_tool = Some(LiveTool::Open);
            }
        }
        ui.horizontal(|ui| {
            icon(ui, Glyph::Desktop, TEAL);
            if let Some(pic) = &self.picture {
                if action(
                    ui,
                    Glyph::Fullscreen,
                    if pic.size()[1] == 240 {
                        "NTSC · Live View"
                    } else {
                        "PAL · Live View"
                    },
                    Plain,
                    why,
                ) {
                    self.live_tool = Some(LiveTool::Open);
                }
            } else {
                sub(ui, "Live View is not streaming");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(
                    ui,
                    if self.drawer_closed {
                        Glyph::ChevronDown
                    } else {
                        Glyph::ArrowUp
                    },
                    "Now playing",
                    Secondary,
                    None,
                ) {
                    self.drawer_closed = !self.drawer_closed;
                }
            });
        });
        if !self.drawer_closed
            && let Some(request) = now.drawer(ui)
        {
            self.take_request(t, id, now.current, request);
        }
        disk_tools::chrome::bar(ui, |ui| {
            if action(ui, Glyph::Gear, "Hardware mixer", Plain, why) {
                self.live_tool = Some(LiveTool::Mixer);
            }
            let blocked = why.or(now
                .track
                .is_none()
                .then_some("Start a SID on this device to inspect its registers."));
            if action(ui, Glyph::Keyboard, "SID Studio", Plain, blocked) {
                self.live_tool = Some(LiveTool::Studio);
            }
        });
    }
    fn tray_card(
        &mut self,
        ui: &mut Ui,
        targets: &[UltimateTarget],
        t: Option<&UltimateTarget>,
        id: &str,
    ) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            icon(ui, Glyph::Music, BLUE());
            title(ui, "Monkey Commander");
            if self.compact {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = button(ui, Glyph::Close, "Close (Esc)", None);
                });
            }
        });
        let Some(t) = t else {
            hint(ui, "Connect an Ultimate first.");
            return close;
        };
        sub(ui, "Playback device");
        let mut switch = None;
        egui::ComboBox::from_id_salt("tray-ultimate")
            .width(ui.available_width())
            .selected_text(&t.name)
            .show_ui(ui, |ui| {
                for other in targets {
                    if ui
                        .selectable_label(t.site == other.site, &other.name)
                        .clicked()
                        && t.site != other.site
                    {
                        switch = Some(other)
                    }
                }
            });
        if let Some(other) = switch {
            let compact = self.compact;
            self.select(other);
            self.compact = compact;
            return false;
        }
        let now = Now::read(self, t, id);
        if let Some(f) = &now.track {
            now.track_row(
                ui,
                &format!(
                    "Subtune {} · {}",
                    f.entry.song,
                    f.length()
                        .map_or_else(|| "Unknown length".into(), |d| format!("{} HVSC", clock(d)))
                ),
                false,
            );
        } else {
            sub(ui, "No tracked SID playback");
        }
        if now.armed {
            ui.colored_label(TEAL, "Auto-advance armed");
        }
        if let Some(why) = &now.reason {
            hint(ui, why);
        }
        ui.separator();
        if let Some(request) = now.transport(ui, true) {
            self.take_request(t, id, now.current, request);
        }
        if action(ui, Glyph::Music, "Open SID queue", Plain, None) {
            self.page(Page::Queue);
        }
        if action(ui, Glyph::Desktop, "Open Live View", Plain, live_reason(t)) {
            self.take_request(t, id, now.current, Request::Live);
        }
        close
    }
    pub(super) fn tray_page(
        &mut self,
        ui: &mut Ui,
        targets: &[UltimateTarget],
        t: Option<&UltimateTarget>,
        id: &str,
    ) {
        layout::heading(
            ui,
            Glyph::Columns,
            PLAYBACK_CONTROLS,
            &format!(
                "{CONTROLS_LOCATION} · {}",
                t.map_or("Choose a device", |t| t.name.as_str())
            ),
        );
        egui::Frame::new()
            .fill(mix(INPUT_BG(), BLUE_SOFT(), 0.25))
            .inner_margin(13)
            .corner_radius(rad(7.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let w = ui.available_width().min(352.);
                ui.horizontal_top(|ui| {
                    ui.add_space((ui.available_width() - w - 10.).max(0.));
                    frame().show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(w - 26.);
                            self.tray_card(ui, targets, t, id);
                        })
                    });
                });
            });
        sub(
            ui,
            if cfg!(windows) {
                "Changing the target only switches the controls. Right-click the tray icon and choose SID controls."
            } else {
                "Changing the target only switches the controls. Playback continues on the original C64."
            },
        );
    }
    pub(super) fn tray_popup(
        &mut self,
        ctx: &egui::Context,
        targets: &[UltimateTarget],
        t: Option<&UltimateTarget>,
        id: &str,
    ) -> bool {
        let mut close = false;
        egui::Window::new("SID controls")
            .id(Id::unique("sid-tray-controls"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-16., -16.))
            .frame(frame().fill(CARD()))
            .show(ctx, |ui| {
                ui.set_width(326.);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 72.).max(170.))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        close = self.tray_card(ui, targets, t, id);
                        if !self.error.is_empty() {
                            hint(ui, &self.error);
                        }
                    });
            });
        !close
    }
}
fn live_reason(t: &UltimateTarget) -> Option<&'static str> {
    matches!(t.live, remote::LiveRoute::Unavailable)
        .then_some("Connect Ethernet and reconnect this Ultimate for Live View.")
}

impl MonkeyCommanderApp {
    pub(in crate::app) fn sid_tray(&mut self, t: &UltimateTarget, compact: bool) {
        if !self.prepare_sid_controls(t) {
            return;
        }
        if compact {
            self.sid_player.page(Page::Tray);
            self.sid_player.compact = true;
        }
    }
    fn prepare_sid_controls(&mut self, t: &UltimateTarget) -> bool {
        if !self
            .ultimate_sessions
            .iter()
            .any(|s| Arc::ptr_eq(&s.client, &t.client))
        {
            self.toast("This Ultimate is no longer connected.", true);
            return false;
        }
        if !matches!(self.modal, Modal::None | Modal::SidPlayer)
            || self.sid_player.work.is_some()
            || self.sid_player.review.is_some()
            || self.sid_player.saving.is_some()
        {
            self.toast("Finish the current dialog before using SID controls.", true);
            return false;
        }
        let library = matches!(self.modal, Modal::SidPlayer) && self.sid_player.return_to_library;
        self.open_sid(None, Some(t.site.clone()), false, Intent::Inspect);
        self.sid_player.return_to_library = library;
        true
    }
    pub(in crate::app) fn update_sid_panel(
        &mut self,
        ctx: &egui::Context,
        panel: &mut LivePanel,
        t: &UltimateTarget,
    ) {
        if let Some(request) = panel.request.take() {
            if self.prepare_sid_controls(t) {
                if let Ok(id) = machine(t) {
                    self.sid_player
                        .take_request(t, &id, panel.now.current, request);
                }
                crate::tray::open(|_, _| {});
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
        }
        if panel.open {
            let id = machine(t).unwrap_or_default();
            panel.now = Now::read(&mut self.sid_player, t, &id);
        }
    }
}
