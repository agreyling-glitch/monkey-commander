use super::*;
use backup::{icon, layout};
use disk_tools::chrome::{ActionStyle::*, action};
use menubar::protection;

mod controls;
pub(in crate::app) use controls::{LivePanel, LiveTool};
#[cfg(any(windows, target_os = "linux"))]
pub(in crate::app) use controls::{PanelPoll, PanelState};

const PLAYBACK_CONTROLS: &str = if cfg!(windows) { "Tray controls" } else { "Quick controls" };
const CONTROLS_LOCATION: &str = if cfg!(windows) { "Windows notification area" } else { "SID Player" };

const NAV: [(Page, Glyph, &str); 6] = [
    (Page::Add, Glyph::FolderPlus, "Add music"),
    (Page::Queue, Glyph::Music, "SID queue"),
    (Page::Lists, Glyph::Bookmark, "Playlists"),
    (Page::Live, Glyph::Desktop, "Live View"),
    (Page::Tray, Glyph::Columns, PLAYBACK_CONTROLS),
    (Page::Timing, Glyph::Performance, "Auto-advance"),
];
fn tone(t: &UltimateTarget) -> Color32 {
    t.accent
        .map(identity::rgb)
        .unwrap_or_else(|| identity::automatic(&t.site.host))
}
fn clock(d: Duration) -> String {
    let n = d.as_secs();
    format!("{}:{:02}", n / 60, n % 60)
}
fn title(ui: &mut Ui, s: impl Into<String>) {
    ui.label(RichText::new(s).font(semibold(14.)));
}
fn sub(ui: &mut Ui, s: impl Into<String>) {
    ui.label(RichText::new(s).font(regular(12.)).color(TEXT_SOFT()));
}
fn hint(ui: &mut Ui, s: &str) {
    layout::notice(ui, Glyph::Info, YELLOW, s);
}
fn frame() -> egui::Frame {
    egui::Frame::new()
        .fill(INPUT_BG())
        .corner_radius(rad(7.))
        .stroke(Stroke::new(1., BORDER()))
        .inner_margin(12)
}
fn guard(t: Option<&UltimateTarget>, id: &str) -> Option<String> {
    match t {
        None => Some("Connect a C64 Ultimate first.".into()),
        Some(t) => t.client.queue_sid_guard(id).err(),
    }
}
fn save_block(q: &Queue) -> Option<&'static str> {
    if q.files.is_empty() {
        Some("Add a SID to this queue before saving.")
    } else if safety::mode() == Mode::ReadOnly {
        Some("Read only prevents saving playlists.")
    } else {
        None
    }
}
pub(in crate::app) fn button(ui: &mut Ui, g: Glyph, text: &str, reason: Option<&str>) -> bool {
    let r = ui
        .add_enabled_ui(reason.is_none(), |ui| {
            let (rect, r) = ui.allocate_exact_size(vec2(30., 30.), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), text));
            if r.hovered() || r.has_focus() {
                ui.painter().rect_filled(rect, rad(6.), TRACK());
            }
            icons::glyph(
                ui.painter(),
                rect.shrink(7.),
                g,
                if r.hovered() { BLUE() } else { TEXT_SOFT() },
            );
            r
        })
        .inner;
    r.on_disabled_hover_text(reason.unwrap_or_default())
        .on_hover_text(text)
        .clicked()
}
pub(in crate::app) fn item(ui: &mut Ui, active: bool, g: Glyph, ink: Color32, text: &str, note: &str) -> Response {
    let (r, res) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            if note.is_empty() { 38. } else { 54. },
        ),
        Sense::click(),
    );
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, res.enabled(), active, text));
    let p = ui.painter_at(r);
    if active || res.hovered() || res.has_focus() {
        p.rect_filled(
            r,
            rad(5.),
            if active {
                mix(ink, INPUT_BG(), 0.77)
            } else {
                HOVER()
            },
        );
        if active {
            p.rect_filled(
                Rect::from_min_size(r.min, vec2(3., r.height())),
                rad(1.),
                ink,
            );
        }
    }
    let c = r.left_center();
    icons::glyph(
        &p,
        Rect::from_center_size(c + vec2(18., 0.), vec2(16., 16.)),
        g,
        ink,
    );
    let pen = p.with_clip_rect(Rect::from_min_max(r.min, r.max - vec2(5., 0.)));
    pen.text(
        c + vec2(33., if note.is_empty() { 0. } else { -9. }),
        Align2::LEFT_CENTER,
        text,
        semibold(12.),
        if active { ink } else { TEXT() },
    );
    if !note.is_empty() {
        pen.text(
            c + vec2(33., 10.),
            Align2::LEFT_CENTER,
            note,
            regular(11.),
            TEXT_SOFT(),
        );
    }
    res
}
fn song(ui: &mut Ui, n: &mut u16, count: u16) -> bool {
    let old = *n;
    ui.label("Subtune");
    if count == 1 {
        ui.label("1 of 1");
    } else {
        egui::ComboBox::from_id_salt(ui.next_auto_id())
            .width(82.)
            .selected_text(format!("{old} of {count}"))
            .show_ui(ui, |ui| {
                for i in 1..=count {
                    ui.selectable_value(n, i, format!("{i} of {count}"));
                }
            });
    }
    old != *n
}
fn info(ui: &mut Ui, k: &str, v: &str) {
    if ui
        .painter()
        .layout_no_wrap(v.to_owned(), regular(14.), TEXT())
        .size()
        .x
        + 118.
        > ui.available_width()
    {
        sub(ui, k);
        ui.add(egui::Label::new(v).wrap());
        return;
    }
    ui.horizontal_wrapped(|ui| {
        sub(ui, k);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Label::new(v).truncate()).on_hover_text(v);
        });
    });
}
fn cover(ui: &mut Ui, w: f32, label: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.9), Sense::hover());
    let key = Id::unique("sid-player-cover");
    let texture = ui
        .data(|d| d.get_temp::<egui::TextureHandle>(key))
        .unwrap_or_else(|| {
            let img = image::load_from_memory(include_bytes!("../../../assets/sid-sunset.png"))
                .expect("embedded SID cover")
                .to_rgba8();
            let tex = ui.ctx().load_texture(
                "SID sunset",
                egui::ColorImage::from_rgba_unmultiplied([160, 144], img.as_raw()),
                egui::TextureOptions::NEAREST,
            );
            ui.data_mut(|d| d.insert_temp(key, tex.clone()));
            tex
        });
    ui.painter().image(
        texture.id(),
        r,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    if w >= 100. {
        let p = ui.painter_at(r.shrink(3.));
        let text = label.to_uppercase();
        let size = (w * 1.45 / text.chars().count().max(1) as f32).clamp(10., 19.);
        let pos = r.center_top() + vec2(0., w * 0.08);
        if text.chars().count() <= 22 {
            p.text(
                pos + vec2(1., 2.),
                Align2::CENTER_TOP,
                &text,
                mono(size),
                Color32::from_rgb(75, 22, 64),
            );
            p.text(
                pos,
                Align2::CENTER_TOP,
                text,
                mono(size),
                Color32::from_rgb(255, 229, 166),
            );
        }
    }
}
fn bars(p: &egui::Painter, c: egui::Pos2) {
    for (i, h) in [7., 15., 10., 14., 6.].into_iter().enumerate() {
        p.rect_filled(
            Rect::from_center_size(c + vec2(i as f32 * 4. - 8., 0.), vec2(2.7, h)),
            1.,
            BLUE(),
        );
    }
}
fn rows(ui: &mut Ui, q: &mut Queue, list: Option<&Playlist>, labels: &HashMap<Source, Metadata>) {
    let count = list.map_or(q.files.len(), |p| p.entries.len());
    let extent = (ui.available_height() - 122.).clamp(154., 490.);
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::hover());
    let col = [
        r.left() + 21.,
        r.left() + 43.,
        r.right() - 251.,
        r.right() - 145.,
        r.right() - 11.,
    ];
    let p = ui.painter();
    p.rect_filled(r, rad(4.), TRACK());
    for (j, name) in ["#", "Title / Artist", "Source", "Subtune", "Length"]
        .iter()
        .enumerate()
    {
        p.text(
            pos2(col[j], r.center().y),
            if j == 4 {
                Align2::RIGHT_CENTER
            } else {
                Align2::LEFT_CENTER
            },
            *name,
            regular(11.),
            TEXT_SOFT(),
        );
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        egui::ScrollArea::vertical()
            .id_salt("sid-tracks")
            .max_height(extent)
            .auto_shrink([false, true])
            .show_rows(ui, 51., count, |ui, range| {
                for i in range {
                    let (entry, meta) = if let Some(list) = list {
                        let e = &list.entries[i];
                        (e, labels.get(&e.source))
                    } else {
                        let f = &q.files[i];
                        (&f.entry, Some(&f.meta))
                    };
                    let fallback = entry
                        .source
                        .path()
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    let title = meta.map_or(fallback.as_ref(), |m| m.title.as_str());
                    let len = meta.and_then(|m| m.times.as_ref()?.subtune(entry.song));
                    let (r, res) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 51.),
                        if list.is_some() {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );
                    let active = list.is_none() && q.playing() == Some(i);
                    let picked = list.is_none() && q.selected == i;
                    if list.is_none() {
                        res.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Button, true, picked, title)
                        });
                        if res.clicked() {
                            q.selected = i
                        }
                    } else {
                        res.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Label, true, title)
                        });
                    }
                    res.on_hover_text(format!(
                        "{} · Subtune {}\n{}",
                        title,
                        entry.song,
                        entry.source.path().display()
                    ));
                    let p = ui.painter_at(r);
                    p.rect_filled(
                        r,
                        0.,
                        if picked {
                            BLUE_SOFT()
                        } else if res_bg(ui, r) {
                            HOVER()
                        } else {
                            INPUT_BG()
                        },
                    );
                    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1., BORDER()));
                    let at = |j: usize| pos2(col[j], r.center().y);
                    if picked {
                        p.rect_filled(Rect::from_min_size(r.min, vec2(3., r.height())), 0., BLUE());
                    }
                    if active {
                        bars(&p, at(0))
                    } else {
                        p.text(
                            at(0),
                            Align2::CENTER_CENTER,
                            (i + 1).to_string(),
                            regular(12.),
                            TEXT_SOFT(),
                        );
                    }
                    let cut =
                        p.with_clip_rect(Rect::from_min_max(r.min, pos2(col[2] - 9., r.bottom())));
                    cut.text(
                        at(1) - vec2(0., 9.),
                        Align2::LEFT_CENTER,
                        title,
                        semibold(13.),
                        if active { BLUE() } else { TEXT() },
                    );
                    cut.text(
                        at(1) + vec2(0., 10.),
                        Align2::LEFT_CENTER,
                        meta.map_or("Check on append", |m| m.author.as_str()),
                        regular(11.),
                        TEXT_SOFT(),
                    );
                    let pc = matches!(entry.source, Source::Pc(_));
                    icons::glyph(
                        &p,
                        Rect::from_center_size(at(2) + vec2(7., 0.), vec2(14., 14.)),
                        if pc { Glyph::Desktop } else { Glyph::Drive },
                        if pc {
                            Color32::from_rgb(106, 166, 235)
                        } else {
                            TEAL
                        },
                    );
                    p.with_clip_rect(Rect::from_min_max(r.min, pos2(col[3] - 4., r.bottom())))
                        .text(
                            at(2) + vec2(21., 0.),
                            Align2::LEFT_CENTER,
                            entry.source.origin(),
                            regular(12.),
                            TEXT(),
                        );
                    p.text(
                        at(3),
                        Align2::LEFT_CENTER,
                        meta.map_or_else(
                            || entry.song.to_string(),
                            |m| format!("{} / {}", entry.song, m.songs),
                        ),
                        regular(12.),
                        TEXT(),
                    );
                    p.text(
                        at(4),
                        Align2::RIGHT_CENTER,
                        len.map(clock).unwrap_or_else(|| "—".into()),
                        regular(12.),
                        if len.is_some() { TEXT() } else { YELLOW },
                    );
                }
            });
    });
    ui.spacing_mut().item_spacing.y = spacing;
    ui.add_space(spacing);
}
fn res_bg(ui: &Ui, r: Rect) -> bool {
    ui.rect_contains_pointer(r)
}
fn hero(
    ui: &mut Ui,
    q: &Queue,
    t: &UltimateTarget,
    elapsed: Option<Instant>,
    reason: Option<&str>,
) -> Option<Review> {
    let i = q.playing()?;
    let f = &q.files[i];
    let mut review = None;
    let w = (ui.available_width() * 0.23).clamp(116., 165.);
    ui.horizontal(|ui| {
        cover(ui, w, &f.meta.title);
        ui.add_space(10.);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(20., 16.), Sense::hover());
                bars(ui.painter(), r.center());
                ui.label(
                    RichText::new("NOW PLAYING")
                        .font(semibold(11.))
                        .color(BLUE()),
                );
                sub(ui, &t.name);
            });
            ui.add(egui::Label::new(RichText::new(&f.meta.title).font(semibold(22.))).truncate())
                .on_hover_text(&f.meta.title);
            sub(
                ui,
                format!(
                    "{} · {} · {} · {}",
                    f.meta.author, f.meta.release, f.meta.model, f.meta.clock
                ),
            );
            controls::timing(ui, elapsed, f.length());
            ui.horizontal_wrapped(|ui| {
                for (j, g, label, why) in [
                    (
                        i.checked_sub(1),
                        Glyph::PreviousTune,
                        "Previous file",
                        "This is the first file in the queue.",
                    ),
                    (
                        (i + 1 < q.files.len()).then_some(i + 1),
                        Glyph::NextTune,
                        "Next file",
                        "This is the last file in the queue.",
                    ),
                ] {
                    if action(
                        ui,
                        g,
                        label,
                        Secondary,
                        reason.or(j.is_none().then_some(why)),
                    ) && let Some(j) = j
                    {
                        review = Some(Review {
                            track: q.files[j].clone(),
                            index: Some(j),
                        })
                    }
                }
                let mut n = f.entry.song;
                if ui
                    .add_enabled_ui(reason.is_none(), |ui| song(ui, &mut n, f.meta.songs))
                    .response
                    .on_disabled_hover_text(reason.unwrap_or_default())
                    .enabled()
                    && n != f.entry.song
                {
                    let mut track = f.clone();
                    track.entry.song = n;
                    review = Some(Review {
                        track,
                        index: Some(i),
                    });
                }
            });
        });
    });
    if elapsed.is_some() {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
    ui.separator();
    review
}
impl Player {
    fn queue(&mut self, ui: &mut Ui, t: Option<&UltimateTarget>, id: &str) {
        let Some(t) = t else {
            layout::heading(ui, Glyph::Music, "SID queue", "Choose a connected Ultimate");
            hint(
                ui,
                "Connect a C64 Ultimate from the sidebar, then reopen Tools → SID player.",
            );
            return;
        };
        if id.is_empty() {
            hint(
                ui,
                "Verify the playback device in Safe Mode → Device locks.",
            );
            return;
        }
        let q = self.queues.entry(id.into()).or_default();
        let elapsed = q.sync(t);
        let why = guard(Some(t), id);
        if let Some(r) = hero(ui, q, t, elapsed, why.as_deref()) {
            self.review = Some(r)
        }
        if let Some(e) = &why {
            hint(ui, e)
        }
        let mut add = false;
        ui.horizontal(|ui| {
            title(
                ui,
                format!("SID queue  ·  {}", layout::count(q.files.len(), "file")),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, Glyph::Bookmark, "Save playlist…", Plain, save_block(q)) {
                    self.saving = Some(String::new());
                    self.error.clear()
                }
                add = action(ui, Glyph::Plus, "Add music", Plain, None);
            });
        });
        if q.files.is_empty() {
            frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(25.);
                    title(ui, "Queue is empty");
                    sub(ui, "Add files from a pane, the Game Library or this PC.");
                    add |= action(ui, Glyph::Plus, "Add music", Main, None);
                    ui.add_space(25.);
                });
            });
        } else {
            rows(ui, q, None, &self.labels);
            ui.horizontal_wrapped(|ui| {
                let i = q.selected;
                let active = q.playing() == Some(i);
                if button(
                    ui,
                    Glyph::ArrowUp,
                    "Move selected file up",
                    (i == 0).then_some("This file is already first."),
                ) {
                    q.move_to(i - 1)
                }
                if button(
                    ui,
                    Glyph::ArrowDown,
                    "Move selected file down",
                    (i + 1 == q.files.len()).then_some("This file is already last."),
                ) {
                    q.move_to(i + 1)
                }
                if button(
                    ui,
                    Glyph::Trash,
                    "Remove from queue",
                    active.then_some("Play a different file before removing the current tune."),
                ) {
                    q.remove();
                    return;
                }
                ui.with_layout(
                    Layout::right_to_left(Align::Center).with_main_wrap(true),
                    |ui| {
                        let index = q.selected;
                        let f = &mut q.files[index];
                        if action(
                            ui,
                            if active {
                                Glyph::Refresh
                            } else {
                                Glyph::Resume
                            },
                            if active {
                                "Replay file"
                            } else {
                                "Play selected"
                            },
                            Main,
                            why.as_deref(),
                        ) {
                            self.review = Some(Review {
                                track: f.clone(),
                                index: Some(index),
                            });
                            self.error.clear()
                        }
                        if !active && f.meta.songs > 1 {
                            if ui
                                .horizontal(|ui| song(ui, &mut f.entry.song, f.meta.songs))
                                .inner
                            {
                                q.disarm("Subtune changed. Manual advance is active.");
                            }
                        }
                    },
                );
            });
        }
        ui.separator();
        let mut timing = false;
        ui.horizontal(|ui| {
            icon(ui, Glyph::Performance, TEXT_SOFT());
            if q.timer.is_some() {
                ui.colored_label(TEAL, "Auto-advance armed");
            } else {
                sub(ui, "Manual advance");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                timing = action(ui, Glyph::Gear, "Timing settings", Plain, None);
            });
        });
        if timing {
            self.page(Page::Timing)
        } else if add {
            self.page(Page::Add)
        }
    }

    fn add_music(&mut self, ui: &mut Ui, t: Option<&UltimateTarget>, id: &str) {
        layout::heading(
            ui,
            Glyph::FolderPlus,
            "Add music",
            &format!(
                "Choose a SID file for {}",
                t.map_or("a connected Ultimate", |t| &t.name)
            ),
        );
        ui.horizontal_wrapped(|ui| {
            for (r, g, label) in [
                (Route::Pane, Glyph::Folder, "File pane"),
                (Route::Library, Glyph::Game, "Game Library"),
                (Route::Pc, Glyph::Desktop, "This PC"),
            ] {
                if action(
                    ui,
                    g,
                    label,
                    if self.route == r { Main } else { Secondary },
                    None,
                ) && self.route != r
                {
                    self.route = r;
                    self.detail = None;
                    self.path = None;
                    self.error.clear();
                    self.menu = false;
                }
            }
            if self.route == Route::Pc && action(ui, Glyph::Folder, "Browse…", Plain, None) {
                self.work = Some(Worker::start(|_| {
                    Ok(Outcome::Picked(monkey_commander_infra::pick::sid_file()))
                }));
            }
            ui.with_layout(
                Layout::right_to_left(Align::Center).with_main_wrap(true),
                |ui| {
                    if action(
                        ui,
                        Glyph::Columns,
                        "File actions",
                        Plain,
                        self.path.is_none().then_some("Select a SID file first."),
                    ) {
                        self.menu = !self.menu
                    }
                },
            );
        });
        let mut pick = None;
        let mut right_click = false;
        let files = match self.route {
            Route::Pane => &self.panes,
            Route::Library => &self.library,
            Route::Pc => &self.local,
        };
        let paths: Vec<_> = files
            .iter()
            .filter(|p| {
                !is_remote(p)
                    || url::split(p).is_some_and(|(site, _)| t.is_some_and(|t| t.site == site))
            })
            .collect();
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.horizontal(|ui| {
                icon(ui, Glyph::Folder, YELLOW);
                title(
                    ui,
                    match self.route {
                        Route::Pane => "Open panes",
                        Route::Library => "Game Library · SID",
                        Route::Pc => "This PC",
                    },
                );
            });
            if paths.is_empty() {
                sub(
                    ui,
                    match self.route {
                        Route::Pane => {
                            "Open a folder containing SID files in either pane, or choose This PC."
                        }
                        Route::Library => {
                            "No matching SID files. Add a music folder in Game Library."
                        }
                        Route::Pc => "Choose Browse to select a SID file.",
                    },
                );
            }
            egui::ScrollArea::vertical()
                .id_salt(("sid-files", self.route as u8))
                .max_height((ui.available_height() - 124.).clamp(156., 423.))
                .auto_shrink([false, true])
                .show_rows(ui, 54., paths.len(), |ui, range| {
                    for i in range {
                        let p = paths[i];
                        let selected = self.path.as_ref() == Some(p);
                        let label =
                            url::split(p).map_or_else(|| p.display().to_string(), |(_, p)| p);
                        let src = Source::from_path(p, t).ok();
                        let meta = src.as_ref().and_then(|src| self.labels.get(src));
                        let origin = src.as_ref().map_or_else(|| "File".into(), Source::origin);
                        let parent = Path::new(&label)
                            .parent()
                            .and_then(Path::file_name)
                            .unwrap_or_default()
                            .to_string_lossy();
                        let note = format!(
                            "{origin} · {}",
                            meta.map_or(parent.as_ref(), |m| m.author.as_str())
                        );
                        let file = p.file_name().unwrap_or_default().to_string_lossy();
                        let name = if self.route == Route::Library {
                            meta.map_or(file.as_ref(), |m| m.title.as_str())
                        } else {
                            &file
                        };
                        let response = item(ui, selected, Glyph::Music, BLUE(), name, &note)
                            .on_hover_text(&label);
                        if response.clicked() || response.secondary_clicked() {
                            pick = Some(p.to_owned());
                            right_click = response.secondary_clicked();
                        }
                    }
                });
            let ui = &mut cols[1];
            title(ui, "SID details");
            if let Some(f) = &mut self.detail {
                frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        cover(ui, 62., &f.meta.title);
                        ui.vertical(|ui| {
                            title(ui, &f.meta.title);
                            sub(ui, format!("{} · {}", f.meta.author, f.meta.release));
                        });
                    });
                    ui.separator();
                    info(
                        ui,
                        "Format",
                        &format!("{} · {} · {}", f.meta.format, f.meta.clock, f.meta.model),
                    );
                    info(ui, "Subtunes", &f.meta.songs.to_string());
                    info(
                        ui,
                        "Length",
                        &f.length()
                            .map(|d| format!("{} · HVSC", clock(d)))
                            .unwrap_or_else(|| "Unknown · Manual only".into()),
                    );
                    ui.horizontal(|ui| {
                        song(ui, &mut f.entry.song, f.meta.songs);
                    });
                    ui.separator();
                    sub(ui, f.entry.source.path().display().to_string());
                });
            } else if self.error.is_empty() {
                sub(ui, "Select a file to inspect its credits and subtunes.")
            }
        });
        if let Some(path) = pick {
            self.menu = right_click;
            if self.path.as_ref() != Some(&path) || self.detail.is_none() {
                self.inspect(path, t, Intent::Inspect)
            }
            return;
        }
        let qlen = self.queues.get(id).map_or(0, |q| q.files.len());
        let disabled = if id.is_empty() {
            Some("Connect and verify the target Ultimate first.")
        } else if self.detail.is_none() {
            Some("Select a readable SID file with a valid header first.")
        } else if qlen >= MAX_FILES {
            Some("Remove a queued file first.")
        } else {
            None
        };
        let why = guard(t, id);
        if let Some(err) = &why {
            hint(ui, err)
        }
        let mut add = false;
        let mut play = false;
        let mut open = false;
        if !self.menu {
            ui.add_space((ui.available_height() - 57.).max(0.));
        }
        ui.separator();
        if self.menu {
            frame().show(ui, |ui| {
                add = action(ui, Glyph::Plus, "Add to SID queue", Plain, disabled);
                play = action(
                    ui,
                    Glyph::Resume,
                    "Play now…",
                    Plain,
                    disabled.or(why.as_deref()),
                );
                open = action(ui, Glyph::Music, "Open SID queue", Plain, None);
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                sub(ui, "Adding a file leaves playback unchanged.");
                ui.with_layout(
                    Layout::right_to_left(Align::Center).with_main_wrap(true),
                    |ui| {
                        add = action(ui, Glyph::Plus, "Add to SID queue", Main, disabled);
                        play = action(
                            ui,
                            Glyph::Resume,
                            "Play now…",
                            Secondary,
                            disabled.or(why.as_deref()),
                        );
                    },
                );
            });
        }
        if open {
            self.page(Page::Queue)
        } else if let Some(f) = self.detail.clone() {
            if play {
                self.review = Some(Review {
                    track: f,
                    index: None,
                })
            } else if add && let Err(e) = self.append(id, vec![f]) {
                self.error = e
            }
        }
    }
    fn playlists(&mut self, ui: &mut Ui, t: Option<&UltimateTarget>, id: &str) {
        let saving = self.saving.is_some();
        layout::heading(
            ui,
            Glyph::Bookmark,
            if saving {
                "Save playlist"
            } else {
                "Saved playlists"
            },
            "This PC · File locations and subtunes only",
        );
        let q = self.queues.entry(id.into()).or_default();
        if let Some(name) = &mut self.saving {
            ui.horizontal(|ui| {
                ui.label("Playlist name");
                ui.add(
                    egui::TextEdit::singleline(name)
                        .char_limit(80)
                        .desired_width(330.),
                );
            });
            rows(ui, q, None, &self.labels);
            let blocked = save_block(q);
            ui.horizontal(|ui| {
                if action(ui, Glyph::Close, "Cancel", Secondary, None) {
                    self.saving = None;
                    self.error.clear()
                } else if action(ui, Glyph::Bookmark, "Save playlist", Main, blocked)
                    && let Err(e) = self.save(id)
                {
                    self.error = e
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if !self.lists.is_empty() {
                ui.label("Playlist");
                egui::ComboBox::from_id_salt("sid-saved")
                    .width(230.)
                    .selected_text(&self.lists[self.choice].name)
                    .show_ui(ui, |ui| {
                        for (i, p) in self.lists.iter().enumerate() {
                            ui.selectable_value(&mut self.choice, i, &p.name);
                        }
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, Glyph::Bookmark, "Save queue as…", Plain, save_block(q)) {
                    self.saving = Some(String::new());
                    self.error.clear()
                }
            });
        });
        let Some(list) = self.lists.get(self.choice) else {
            sub(ui, "Save a queue to create your first playlist.");
            return;
        };
        rows(ui, q, Some(list), &self.labels);
        let reason = if id.is_empty() {
            Some("Connect and verify a playback device.")
        } else if list.entries.len() + q.files.len() > MAX_FILES {
            Some("Remove files to make room in the queue first.")
        } else {
            list.conflict(id)
        };
        if let Some(e) = reason {
            hint(ui, e)
        } else if let Some(t) = t {
            ui.horizontal(|ui| {
                icon(ui, Glyph::Plus, TEAL);
                sub(
                    ui,
                    format!(
                        "Append {} files to {}. Current playback continues.",
                        list.entries.len(),
                        t.name
                    ),
                );
            });
        }
        ui.add_space((ui.available_height() - 53.).max(0.));
        ui.separator();
        ui.horizontal(|ui| {
            if action(ui, Glyph::Music, "View queue", Plain, None) {
                self.page(Page::Queue)
            } else {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(ui, Glyph::Plus, "Append to queue", Main, reason)
                        && let Some(t) = t
                    {
                        self.append_list(t)
                    }
                });
            }
        });
    }
    fn confirm(&mut self, ui: &mut Ui, t: Option<&UltimateTarget>, id: &str) {
        let r = self.review.as_mut().unwrap();
        let f = &mut r.track;
        let name = t.map_or("Ultimate", |t| &t.name);
        layout::heading(
            ui,
            Glyph::Resume,
            &format!("Play on {name}?"),
            "Review SID launch",
        );
        frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                cover(ui, 66., &f.meta.title);
                ui.vertical(|ui| {
                    title(ui, &f.meta.title);
                    sub(ui, format!("{} · {}", f.meta.author, f.meta.release));
                });
            });
            ui.separator();
            info(ui, "Target", name);
            info(ui, "Source", &f.entry.source.path().display().to_string());
            ui.horizontal(|ui| {
                song(ui, &mut f.entry.song, f.meta.songs);
            });
            info(
                ui,
                "HVSC length",
                &f.length().map(clock).unwrap_or_else(|| "Unknown".into()),
            );
        });
        hint(
            ui,
            &format!(
                "Playback interrupts any running program on {name}. {}Manual advance stays active.",
                if r.index.is_none() {
                    "This file will join the queue. "
                } else {
                    ""
                }
            ),
        );
        let why = guard(t, id).or_else(|| {
            (r.index.is_none()
                && self
                    .queues
                    .get(id)
                    .is_some_and(|q| q.files.len() >= MAX_FILES))
            .then(|| "Remove a queued file first.".into())
        });
        if let Some(e) = &why {
            hint(ui, e)
        }
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 36.),
            Layout::right_to_left(Align::Center).with_main_wrap(true),
            |ui| {
                if action(
                    ui,
                    Glyph::Resume,
                    &format!("Play on {name}"),
                    Main,
                    why.as_deref(),
                ) && let Some(t) = t
                {
                    self.play(t, id)
                } else if action(ui, Glyph::Close, "Cancel", Secondary, None) {
                    self.review = None;
                }
            },
        );
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        targets: &[UltimateTarget],
        t: Option<&UltimateTarget>,
        id: &str,
    ) {
        if self.work.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if self.sending {
                    "Checking the device and starting playback…"
                } else {
                    "Checking SID files…"
                });
                if !self.sending && action(ui, Glyph::Close, "Cancel", Secondary, None) {
                    self.work = None;
                    self.status = "Cancelled. Queue unchanged.".into()
                }
            });
            return;
        }
        if !self.error.is_empty() {
            hint(ui, &self.error)
        }
        if self.review.is_some() {
            self.confirm(ui, t, id)
        } else if self.saving.is_some() || self.page == Page::Lists {
            self.playlists(ui, t, id)
        } else if self.page == Page::Add {
            self.add_music(ui, t, id)
        } else if self.page == Page::Timing {
            self.timing_page(ui, t, id)
        } else if self.page == Page::Tray {
            self.tray_page(ui, targets, t, id)
        } else if self.page == Page::Live {
            self.live_page(ui, t, id)
        } else {
            self.queue(ui, t, id)
        }
    }
    fn sidebar(
        &mut self,
        ui: &mut Ui,
        targets: &[UltimateTarget],
        t: Option<&UltimateTarget>,
        h: f32,
    ) {
        ui.spacing_mut().item_spacing.y = 4.;
        for (page, g, label) in NAV {
            if item(ui, self.page == page, g, BLUE(), label, "").clicked() {
                self.page(page)
            }
        }
        ui.add_space(12.);
        ui.separator();
        ui.add_space(6.);
        sub(ui, "PLAYBACK DEVICE");
        for target in targets {
            let id = machine(target);
            let note = match id {
                Err(_) => "Verify identity".into(),
                Ok(id) => match self.queues.get_mut(&id) {
                    None => "No queued files".into(),
                    Some(q) => {
                        q.sync(target);
                        if let Some(i) = q.playing() {
                            format!("SID · {}", q.files[i].meta.title)
                        } else {
                            format!("{} queued", q.files.len())
                        }
                    }
                },
            };
            let active = self.site.as_ref() == Some(&target.site);
            if item(
                ui,
                active,
                Glyph::Microchip,
                tone(target),
                &target.name,
                &note,
            )
            .on_hover_text(format!(
                "{} · {note}\nSwitch controls without starting playback.",
                target.name
            ))
            .clicked()
            {
                self.select(target)
            }
        }
        if targets.is_empty() {
            sub(ui, "No connected Ultimates")
        }
        ui.add_space((h - ui.min_size().y - 74.).max(5.));
        ui.separator();
        if let Some(t) = t {
            let d = t.client.protection_details();
            ui.horizontal(|ui| {
                icon(ui, Glyph::Microchip, tone(t));
                sub(
                    ui,
                    if d.state != Identity::Verified {
                        "Check identity"
                    } else if d.wifi {
                        "Verified ID · Wi-Fi"
                    } else {
                        "Verified ID · Ethernet"
                    },
                );
            });
        }
        ui.horizontal(|ui| {
            icon(ui, Glyph::Desktop, TEXT_SOFT());
            sub(ui, "Queues stay on this PC");
        });
    }
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        targets: &[UltimateTarget],
        t: Option<&UltimateTarget>,
        id: &str,
        esc: bool,
    ) -> bool {
        if esc && !self.sending {
            if self.work.take().is_some()
                || self.review.take().is_some()
                || self.saving.take().is_some()
            {
                self.error.clear()
            } else if self.menu {
                self.menu = false
            } else {
                return false;
            }
        }
        if self.compact && self.review.is_none() && self.work.is_none() && self.page == Page::Tray {
            return self.tray_popup(ctx, targets, t, id);
        }
        let bounds = ctx.content_rect().shrink(7.);
        let max = (bounds.size() - vec2(2., 2.)).max(vec2(1., 1.));
        let mut close = false;
        egui::Window::new("SID player")
            .id(Id::unique("sid-player"))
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
                vec2(992., 744.).min(max),
            ))
            .min_size(vec2(745., 436.).min(max))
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
                            icon(ui, Glyph::Music, BLUE());
                            ui.label("Tools");
                            icon(ui, Glyph::ChevronRight, TEXT_SOFT());
                            title(ui, "SID player");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                close = button(
                                    ui,
                                    Glyph::Close,
                                    "Close (Esc)",
                                    self.sending.then_some(
                                        "Wait for the Ultimate to acknowledge this launch.",
                                    ),
                                );
                                let locked = t.is_some_and(|t| t.client.protected());
                                sub(
                                    ui,
                                    if locked {
                                        "Device locked"
                                    } else {
                                        protection::name(safety::mode())
                                    },
                                );
                                let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                                protection::shield(
                                    ui.painter(),
                                    r.center(),
                                    if locked || safety::mode() != Mode::Normal {
                                        YELLOW
                                    } else {
                                        TEAL
                                    },
                                );
                                if let Some(t) = t {
                                    ui.add_space(7.);
                                    ui.label(
                                        RichText::new(&t.name).font(semibold(12.)).color(tone(t)),
                                    );
                                    icon(ui, Glyph::Microchip, tone(t));
                                }
                            });
                        });
                    });
                ui.separator();
                let h = (ui.available_height() - 47.).max(140.);
                let (area, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                let mut nav = area;
                nav.max.x = nav.min.x + if w < 870. { 196. } else { 234. };
                ui.painter().rect_filled(nav, 0., INPUT_BG());
                ui.painter()
                    .vline(nav.right(), nav.y_range(), Stroke::new(1., BORDER()));
                let mut left = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("sid-navigation")
                        .max_rect(nav.shrink2(vec2(12., 15.))),
                );
                egui::ScrollArea::vertical()
                    .id_salt("sid-left")
                    .auto_shrink([false, false])
                    .show(&mut left, |ui| {
                        ui.add_enabled_ui(self.work.is_none(), |ui| {
                            self.sidebar(ui, targets, t, h - 30.)
                        })
                        .response
                        .on_disabled_hover_text(
                            "Wait for the SID operation or cancel the file check.",
                        );
                    });
                let mut body = area;
                body.min.x = nav.right();
                let mut right = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("sid-content")
                        .max_rect(body.shrink2(vec2(if w < 870. { 11. } else { 20. }, 16.))),
                );
                right.spacing_mut().item_spacing.y = 8.;
                if t.map(|t| &t.site) == self.site.as_ref() || t.is_none() {
                    egui::ScrollArea::vertical()
                        .id_salt((
                            "sid-page",
                            self.page,
                            self.saving.is_some(),
                            self.review.is_some(),
                        ))
                        .auto_shrink([false, false])
                        .show(&mut right, |ui| {
                            ui.set_width(ui.available_width());
                            self.body(ui, targets, t, id)
                        });
                    if self.review.is_some()
                        && let Some(q) = self.queues.get_mut(id)
                    {
                        q.disarm("Manual playback selected.");
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.set_height(34.);
                    ui.add_space(6.);
                    icon(ui, Glyph::Info, BLUE());
                    sub(
                        ui,
                        if self.status.is_empty() {
                            match self.page {
                                Page::Timing => "Timers use local elapsed time",
                                Page::Tray => CONTROLS_LOCATION,
                                Page::Live => "Live View · Playback controls",
                                _ => "Queue changes stay on this PC",
                            }
                        } else {
                            &self.status
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(16.);
                        sub(ui, "No automatic reset");
                        let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        protection::shield(ui.painter(), r.center(), TEAL);
                    });
                });
            });
        !close
    }
}
