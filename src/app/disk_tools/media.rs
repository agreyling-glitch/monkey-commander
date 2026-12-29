//! Read-only recovery and local disk creation share the same modal, navigation
//! and verify-before-publication lifecycle as the working copy editor.
use super::*;
use egui::FontId;
use monkey_commander_infra::{
    d64::{
        creation::{self, Blank},
        recovery::{self, Scan},
    },
    safety,
};
use std::sync::atomic::{AtomicUsize, Ordering};
mod scan;

#[derive(Default)]
pub(super) struct Media {
    pub(super) folder: PathBuf,
    blank: Blank,
    scan: Option<Result<Arc<Scan>, String>>,
    index: usize,
    review: bool,
    filename: String,
    sector: usize,
    reveal: bool,
    reveal_sector: bool,
    details: bool,
    step: Arc<AtomicUsize>,
    job: Option<Worker<PathBuf>>,
    target: PathBuf,
    result: Option<Result<PathBuf, String>>,
}
impl Page {
    pub(super) fn is_editor(self) -> bool {
        matches!(self, EditCopy | ReviewCopy)
    }
}
pub(in crate::app) fn recover_button(ui: &mut Ui, path: &Path, zip: bool) -> bool {
    chrome::hinted_action(
        ui,
        Glyph::Refresh,
        "Recover files…",
        Secondary,
        editor::restriction(path, zip),
        "Inspect scratched directory entries on a local D64. Export surviving bytes to a new folder.",
    )
}
impl Dialog {
    pub(super) fn source_restriction(&self) -> Option<&'static str> {
        match self.images.get(self.current) {
            Some(i) => editor::restriction(&i.source.path, i.source.in_zip()),
            None => Some("Select a local D64 in Disk tools first."),
        }
    }
    pub(super) fn media_links(&mut self, ui: &mut Ui) {
        let hit = self
            .results
            .as_ref()
            .filter(|_| self.page == Search)
            .and_then(|r| r.hits.get(self.hit));
        let src = if self.page == Search {
            hit.map(|h| h.source.as_ref())
        } else {
            self.images.get(self.current).map(|i| &i.source)
        };
        if let Some(src) = src
            && recover_button(ui, &src.path, src.in_zip())
        {
            self.tab(Recover);
        }
    }
    pub(super) fn media_sidebar(&self, ui: &mut Ui) {
        if self.page == Create {
            let b = &self.media.blank;
            let path = self.media.folder.join(format!("{}.{}", b.name, b.format));
            if let Some(src) = Source::direct(&path) {
                chrome::floppy(
                    ui,
                    &src,
                    &b.label.to_ascii_uppercase(),
                    &b.id.to_ascii_uppercase(),
                );
            }
            ui.separator();
            layout::section(ui, Glyph::Info, "FORMAT SUPPORT");
            ui.small("D64 · Create and edit a copy");
            ui.small("D71 · Blank creation only");
            ui.small("D81 · Blank creation only");
        } else if let Some(i) = self.images.get(self.current) {
            if let Some(dir) = i.snapshot().and_then(|s| s.report.directory.as_ref().ok()) {
                chrome::floppy(ui, &i.source, &dir.title, &dir.id);
            }
            ui.separator();
            layout::section(ui, Glyph::Drive, "SOURCE");
            short(ui, &i.source.name());
            if let Some(Ok(scan)) = &self.media.scan {
                let n = scan.candidates().len();
                ui.small(format!(
                    "35 tracks · {n} scratched {}",
                    if n == 1 { "entry" } else { "entries" }
                ));
            }
        }
    }
    pub(super) fn media_body(&mut self, ui: &mut Ui) {
        let create = self.page == Create;
        if self.media.busy() || self.media.result.is_some() {
            egui::ScrollArea::vertical()
                .id_salt("media-outcome")
                .auto_shrink([false, false])
                .show(ui, |ui| self.media.outcome(ui, create));
            return;
        }
        if create {
            return self.media.create(ui);
        }
        if let Some(reason) = self.source_restriction() {
            layout::notice(ui, Glyph::Info, YELLOW, reason);
            return;
        }
        if !self.ready(ui, self.current) {
            return;
        }
        let image = &self.images[self.current];
        if self.media.scan.is_none() {
            self.media.scan = Some(
                Scan::open(&image.source.path, image.snapshot().unwrap().bytes.clone())
                    .map(Arc::new),
            );
            ui.ctx().request_repaint();
        }
        match self.media.scan.as_ref().unwrap() {
            Err(e) => {
                layout::heading(
                    ui,
                    Glyph::Refresh,
                    "Recover scratched files",
                    &image.source.name(),
                );
                layout::notice(ui, Glyph::Info, YELLOW, e);
                if link(ui, Glyph::Check, "Check disk") {
                    self.goto(Check)
                }
            }
            Ok(scan) => self.media.recovery(ui, scan.clone(), &image.source.name()),
        }
    }
}

fn field(ui: &mut Ui, name: &str, text: &mut String) {
    let label = ui.label(RichText::new(name).font(semibold(13.)));
    ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY))
        .labelled_by(label.id);
}
fn destination(ui: &mut Ui, folder: &mut PathBuf, name: &mut String, recover: bool) {
    let title = if recover {
        "Create a new recovery folder in"
    } else {
        "Create in"
    };
    let input = if recover {
        "New filename"
    } else {
        "Filename without extension"
    };
    let mut browse = |ui: &mut Ui| {
        if let Err(error) = backup::local_folder(ui, folder, title) {
            ui.colored_label(YELLOW, error);
        }
    };
    if ui.available_width() < 470. {
        browse(ui);
        field(ui, input, name);
    } else {
        ui.columns(2, |cols| {
            browse(&mut cols[0]);
            field(&mut cols[1], input, name);
        });
    }
}
fn path_line(ui: &mut Ui, path: &Result<PathBuf, String>) {
    match path {
        Err(reason) => layout::notice(ui, Glyph::Info, YELLOW, reason),
        Ok(p) => {
            ui.horizontal(|ui| {
                icon(ui, Glyph::Folder, YELLOW);
                let s = p.display().to_string();
                // Keep the actual filename and new recovery subfolder visible
                // even when the full Windows path is wider than the dialog.
                let mut shown = s.as_str();
                let font = semibold(13.);
                let width = ui.available_width();
                let size = |v: &str| {
                    ui.painter()
                        .layout_no_wrap(v.to_owned(), font.clone(), TEXT())
                        .size()
                        .x
                };
                if size(&s) > width {
                    let mut iter = s.char_indices();
                    iter.next();
                    let mut low = 0;
                    let indices = iter
                        .map(|(i, _)| i)
                        .chain(std::iter::once(s.len()))
                        .collect::<Vec<_>>();
                    let mut high = indices.len() - 1;
                    while low < high {
                        let i = (low + high) / 2;
                        if size(&s[indices[i]..]) + 18. > width {
                            low = i + 1
                        } else {
                            high = i
                        }
                    }
                    shown = &s[indices[low]..];
                }
                let text = if shown.len() != s.len() {
                    format!("…{shown}")
                } else {
                    s.clone()
                };
                ui.add(egui::Label::new(RichText::new(text).font(font)).truncate())
                    .on_hover_text(s);
            });
        }
    }
}
fn fields<T>(ui: &mut Ui, id: &str, content: impl FnOnce(&mut Ui) -> T) -> T {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height((ui.available_height() - 62.).max(80.))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}
fn bottom(
    ui: &mut Ui,
    glyph: Glyph,
    title: &str,
    error: Option<&str>,
    left: impl FnOnce(&mut Ui),
) -> bool {
    let mut submit = false;
    bar(ui, |ui| {
        submit = action(ui, glyph, title, Main, error);
        ui.with_layout(Layout::left_to_right(Align::Center), left);
    });
    submit
}
fn hint(ui: &mut Ui, message: &str) {
    if ui.available_width() > 160. {
        let (r, _) = ui.allocate_exact_size(vec2(15., 16.), Sense::hover());
        menubar::protection::shield(ui.painter(), r.center(), TEAL);
        ui.small(message);
    }
}
impl Media {
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub(super) fn leave(&mut self) {
        if !self.busy() {
            self.result = None;
            self.scan = None;
            self.review = false;
            self.index = 0;
            self.sector = 0;
            self.details = false;
        }
    }
    pub(super) fn back(&mut self) -> bool {
        if self.result.take().is_some() || self.review {
            self.review = false;
            true
        } else {
            false
        }
    }
    pub(super) fn poll(&mut self, app: &mut MonkeyCommanderApp, ctx: &egui::Context) {
        let Some(job) = &mut self.job else { return };
        job.poll(ctx);
        let Some(result) = job.result.take() else {
            return;
        };
        self.job = None;
        if let Ok(path) = &result {
            app.reload_dirs(std::slice::from_ref(&self.folder));
            let pane = app.sides[app.active].panel_mut();
            if !self.review
                && pane.path == self.folder
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                blank_d64::select_created(pane, path, name);
            }
        }
        self.result = Some(result);
    }
    fn start(&mut self, ui: &Ui, path: PathBuf, scan: Option<Arc<Scan>>) {
        self.target = path.clone();
        let step = self.step.clone();
        step.store(0, Ordering::Release);
        let blank = self.blank.clone();
        let folder = self.folder.clone();
        let index = self.index;
        self.job = Some(Worker::start(move |stop| {
            let record = |i| step.store(i, Ordering::Release);
            if let Some(scan) = scan {
                scan.export(index, &path, stop, record)
            } else {
                blank.save(&folder, stop, record)
            }
        }));
        ui.ctx().request_repaint();
    }
    fn outcome(&mut self, ui: &mut Ui, create: bool) {
        let success = matches!(self.result, Some(Ok(_)));
        let failed = matches!(self.result, Some(Err(_)));
        let stage = if success {
            4
        } else {
            self.step.load(Ordering::Acquire)
        };
        let title = match self.result.as_ref() {
            Some(Ok(_)) => "Verification passed",
            Some(Err(e)) if e.starts_with("Cancelled") => "Cancelled",
            Some(Err(_)) => "Verification stopped",
            None => "Verifying…",
        };
        layout::heading(
            ui,
            if failed { Glyph::Info } else { Glyph::Check },
            title,
            if create {
                "New PC image only · No automatic mount"
            } else {
                "New PC file only · Original unchanged"
            },
        );
        path_line(ui, &Ok(self.target.clone()));
        let steps = if create {
            creation::STEPS
        } else {
            recovery::STEPS
        };
        layout::list().show(ui, |ui| {
            for (i, name) in steps.iter().enumerate() {
                layout::item(ui, false, |ui| {
                    let (g, c, label) = if i < stage {
                        (Glyph::Check, TEAL, "Passed")
                    } else if i == stage && failed {
                        (Glyph::Close, RED, "Stopped")
                    } else if i == stage {
                        (Glyph::Refresh, ORANGE, "Checking")
                    } else {
                        (Glyph::Info, TEXT_SOFT(), "Waiting")
                    };
                    icon(ui, g, c);
                    ui.add_sized(
                        vec2((ui.available_width() - 110.).max(50.), 36.),
                        egui::Label::new(*name).halign(Align::Min).truncate(),
                    )
                    .on_hover_text(*name);
                    layout::state(ui, g, c, label);
                });
            }
        });
        if let Some(job) = &self.job {
            ui.add(egui::ProgressBar::new(stage as f32 / 4.).animate(true));
            if action(
                ui,
                Glyph::Close,
                "Cancel",
                Secondary,
                job.cancelling()
                    .then_some("Cancellation requested. Waiting for the current check."),
            ) {
                job.cancel()
            }
        } else if let Some(Err(e)) = &self.result {
            layout::notice(ui, Glyph::Info, YELLOW, e);
            if link(ui, Glyph::ArrowLeft, "Back to review") {
                self.result = None;
            }
        } else {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                if create {
                    "The new blank disk passed its format checks. Nothing was mounted."
                } else {
                    "The exported bytes match the surviving chain. The original file contents and type remain unconfirmed."
                },
            );
            bar(ui, |ui| {
                if action(
                    ui,
                    Glyph::ArrowLeft,
                    if create {
                        "New blank disk"
                    } else {
                        "Back to scan"
                    },
                    Main,
                    None,
                ) {
                    self.back();
                }
            });
        }
    }

    fn create(&mut self, ui: &mut Ui) {
        let target = fields(ui, "create-fields", |ui| {
            layout::heading(
                ui,
                Glyph::Drive,
                "Create blank disk",
                "File menu · New PC image",
            );
            let b = &mut self.blank;
            let formats = [
                (DiskFormat::D64, "1541 · 35 tracks"),
                (DiskFormat::D71, "1571 · 70 tracks"),
                (DiskFormat::D81, "1581 · 80 tracks"),
            ];
            ui.columns(3, |cols| {
                for (col, (fmt, desc)) in cols.iter_mut().zip(formats) {
                    let (r, res) =
                        col.allocate_exact_size(vec2(col.available_width(), 116.), Sense::click());
                    if res.clicked() {
                        b.format = fmt
                    }
                    let selected = b.format == fmt;
                    res.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Button,
                            true,
                            selected,
                            fmt.to_string(),
                        )
                    });
                    let p = col.painter();
                    p.rect_filled(
                        r,
                        rad(6.),
                        if selected {
                            BLUE_SOFT()
                        } else if res.hovered() {
                            TRACK()
                        } else {
                            INPUT_BG()
                        },
                    );
                    p.rect_stroke(
                        r,
                        rad(6.),
                        Stroke::new(
                            1.,
                            if selected || res.has_focus() {
                                BLUE()
                            } else {
                                BORDER()
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    chrome::disk_art(
                        p,
                        Rect::from_center_size(pos2(r.center().x, r.top() + 38.), vec2(57., 60.)),
                        fmt,
                    );
                    let pos = pos2(r.center().x, r.top() + 82.);
                    if selected {
                        icons::glyph(
                            p,
                            Rect::from_center_size(pos - vec2(25., 0.), vec2(13., 13.)),
                            Glyph::Check,
                            BLUE(),
                        );
                    }
                    p.text(
                        pos,
                        Align2::CENTER_CENTER,
                        fmt.to_string(),
                        semibold(14.),
                        TEXT(),
                    );
                    p.text(
                        pos + vec2(0., 20.),
                        Align2::CENTER_CENTER,
                        if r.width() < 105. { &desc[..4] } else { desc },
                        FontId::proportional(12.),
                        TEXT_SOFT(),
                    );
                    res.on_hover_text(desc);
                }
            });
            ui.horizontal(|ui| {
                let n = b.format.blank_capacity();
                let cap = if n >= 1000 {
                    format!("{},{:03}", n / 1000, n % 1000)
                } else {
                    n.to_string()
                };
                ui.label(RichText::new(format!("{cap} blocks free")).font(semibold(14.)));
                layout::state(
                    ui,
                    Glyph::Check,
                    TEAL,
                    if b.format == DiskFormat::D64 {
                        "Existing format"
                    } else {
                        "Creation only"
                    },
                );
            });
            ui.horizontal_top(|ui| {
                let w = ui.available_width();
                let id_width = (w * 0.24).clamp(72., 160.);
                let label_width = (w - id_width - ui.spacing().item_spacing.x).max(60.);
                ui.vertical(|ui| {
                    ui.set_width(label_width);
                    field(ui, "Disk label", &mut b.label)
                });
                ui.vertical(|ui| {
                    ui.set_width(id_width);
                    field(ui, "Disk ID", &mut b.id)
                });
            });
            destination(ui, &mut self.folder, &mut b.name, false);
            let path = b.destination(&self.folder);
            path_line(ui, &path);
            let note = if b.format == DiskFormat::D64 {
                "The original Create blank D64 command remains available in Ultimate folders."
                    .to_owned()
            } else {
                format!(
                    "Create an empty {} on this PC. Existing {} images stay read-only.",
                    b.format, b.format
                )
            };
            layout::notice(ui, Glyph::Info, chrome::SYSTEM_BLUE, &note);
            path
        });
        if bottom(
            ui,
            Glyph::Drive,
            "Create & verify",
            target.as_ref().err().map(String::as_str),
            |ui| hint(ui, "No automatic mount"),
        ) && let Ok(path) = target
        {
            self.start(ui, path, None)
        }
    }
}
