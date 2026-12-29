//! A single, resumable in-memory copy editor. Never retarget a draft to
//! a new pane selection or to a reused search-result slot.
use super::*;
use monkey_commander_infra::d64::editor::{self as disk, Draft, Edit, Version};
use std::sync::atomic::{AtomicUsize, Ordering};

mod review;

impl Page {
    pub(super) fn is_copy(self) -> bool {
        matches!(self, EditCopy | ReviewCopy | Recover | Create)
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Form {
    Rename,
    Header,
    Scratch,
    Discard,
}
pub(in crate::app) struct Editor {
    draft: Draft,
    slot: Option<usize>,
    original: bool,
    history: bool,
    form: Option<Form>,
    focus: bool,
    scroll: bool,
    value: String,
    id: String,
    folder: PathBuf,
    filename: String,
    checks: bool,
    source_error: Option<String>,
    step: Arc<AtomicUsize>,
    job: Option<Worker<PathBuf>>,
    result: Option<Result<PathBuf, String>>,
    saved: bool,
}
const BUSY: &str = "Cancel verification or wait for it to finish.";
const MODAL: &str = "Apply or cancel the current edit first.";
const NO_CHANGES: &str = "Move, rename or scratch an entry, or change the disk label or ID first.";

pub(super) fn restriction(path: &Path, zip: bool) -> Option<&'static str> {
    if zip {
        Some("Extract the image from the archive to a local PC folder first.")
    } else if is_remote(path) {
        Some("This image is on a device. Use F5 to copy it to a PC folder first.")
    } else if DiskFormat::for_path(path) != Some(DiskFormat::D64) {
        Some("Editing and recovery require a standard 35-track D64. This format stays read-only.")
    } else {
        None
    }
}
pub(in crate::app) fn edit_button(ui: &mut Ui, path: &Path, zip: bool, resume: bool) -> bool {
    chrome::hinted_action(
        ui,
        Glyph::Pencil,
        if resume {
            "Resume draft"
        } else {
            "Edit a copy…"
        },
        Secondary,
        restriction(path, zip),
        "Check this local D64 and stage edits in memory. The original stays unchanged.",
    )
}

impl Dialog {
    pub(super) fn draft_for(&self, path: &Path) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.draft.path() == path && e.pending())
    }
    pub(super) fn copy_busy(&self) -> bool {
        self.media.busy() || self.editor.as_ref().is_some_and(|e| e.job.is_some())
    }
    pub(super) fn keep_draft(&mut self, app: &mut MonkeyCommanderApp) {
        if let Some(mut e) = self.editor.take().filter(|e| e.pending()) {
            e.form = None;
            e.original = false;
            app.disk_draft = Some(e);
            app.toast(
                "Draft kept until exit. Use Disk tools → Resume draft.",
                false,
            );
        }
    }
    pub(super) fn resume_copy(&mut self, ui: &mut Ui) {
        if self.editor.as_ref().is_some_and(|e| e.pending())
            && link(ui, Glyph::Pencil, "Resume draft")
        {
            self.opening_copy = false;
            self.page = EditCopy;
            self.notice.clear();
        }
    }
    pub(super) fn copy_nav(&mut self, ui: &mut Ui, wide: bool, height: f32) {
        let blocked = if self.copy_busy() {
            Some(BUSY)
        } else if self.editor.as_ref().is_some_and(|e| e.form.is_some()) {
            Some(MODAL)
        } else {
            None
        };
        for (page, g, label) in [
            (EditCopy, Glyph::Pencil, "Edit a copy"),
            (ReviewCopy, Glyph::Check, "Review & save"),
            (Recover, Glyph::Refresh, "Recover files"),
            (Create, Glyph::Drive, "Create blank disk"),
        ] {
            let active = self.page == page;
            let other_disk = self.editor.as_ref().is_some_and(|e| {
                self.images
                    .get(self.current)
                    .is_none_or(|i| i.source.path != e.draft.path())
            });
            let blocked = blocked.or_else(|| match page {
                Recover if self.page.is_editor() && other_disk => {
                    Some("Open the original D64 from the pane to scan its scratched entries.")
                }
                Recover => self.source_restriction(),
                EditCopy if self.editor.is_none() || !self.page.is_editor() => {
                    self.source_restriction()
                }
                ReviewCopy if self.opening_copy || self.editor.is_none() => {
                    Some("Open a working copy in Edit a copy first.")
                }
                ReviewCopy if !self.page.is_editor() && other_disk => {
                    Some("Use Resume draft in Disk tools to review the other disk.")
                }
                _ => None,
            });
            let res = ui
                .add_enabled_ui(blocked.is_none(), |ui| {
                    if wide {
                        ultimate::configuration::nav(ui, g, label, "", active)
                    } else {
                        ui.selectable_label(active, label)
                    }
                })
                .inner;
            if active && wide {
                ui.painter().rect_filled(
                    Rect::from_min_size(res.rect.min, vec2(3., res.rect.height())),
                    1.,
                    BLUE(),
                );
            }
            if let Some(reason) = blocked {
                res.on_disabled_hover_text(reason);
            } else if res.clicked() && !active {
                if let Some(e) = self.editor.as_mut() {
                    e.original = false;
                    e.result = None;
                    if page == ReviewCopy {
                        e.review_source()
                    }
                }
                self.goto(page);
            }
        }
        if !wide {
            return;
        }
        ui.separator();
        if !self.page.is_editor() {
            self.media_sidebar(ui);
        } else if let Some(e) = self.editor.as_mut().filter(|_| !self.opening_copy) {
            if e.sidebar(ui) {
                self.page = EditCopy;
            }
        }
        ui.add_space((height - ui.min_rect().height() - 72.).max(6.));
        ui.separator();
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
            menubar::protection::shield(ui.painter(), r.center(), TEAL);
            ui.add(
                egui::Label::new(
                    RichText::new(if self.page == Create {
                        "New PC image only. No automatic mount."
                    } else {
                        "Original stays unchanged. No device writes, mounts or launches."
                    })
                    .size(12.)
                    .color(TEXT_SOFT()),
                )
                .wrap(),
            );
        });
    }
    pub(super) fn copy_body(&mut self, ui: &mut Ui) {
        if self.opening_copy {
            if !self.ready(ui, self.current) {
                return;
            }
            let i = &self.images[self.current];
            let path = &i.source.path;
            if let Some(e) = self
                .editor
                .as_ref()
                .filter(|e| e.pending() && e.draft.path() != path)
            {
                layout::notice(
                    ui,
                    Glyph::Info,
                    YELLOW,
                    "Another disk has a draft. Resume it and save or discard it first.",
                );
                short(ui, &e.draft.path().display().to_string());
                self.resume_copy(ui);
                return;
            }
            let init = if let Some(reason) = restriction(path, i.source.in_zip()) {
                Err(reason.to_string())
            } else if self.draft_for(path) {
                Ok(())
            } else {
                Draft::open(path, i.snapshot().unwrap().bytes.clone()).map(|d| {
                    self.editor = Some(Box::new(Editor::new(d, self.slot)));
                })
            };
            if let Err(reason) = init {
                layout::heading(ui, Glyph::Drive, &i.source.name(), "Inspection only");
                layout::notice(ui, Glyph::Info, YELLOW, &reason);
                if link(ui, Glyph::Eye, "Check disk") {
                    self.goto(Check)
                }
                return;
            }
            self.opening_copy = false;
            ui.ctx().request_repaint();
        }
        let Some(e) = &mut self.editor else { return };
        if self.page == ReviewCopy {
            if e.review(ui) {
                self.goto(EditCopy)
            }
        } else if e.edit(ui) {
            e.review_source();
            self.goto(ReviewCopy)
        }
    }
}
impl Editor {
    fn new(draft: Draft, slot: Option<usize>) -> Self {
        let folder = draft.path().parent().unwrap().to_owned();
        let filename = copy_name(draft.path(), &folder);
        let slot = slot
            .filter(|&i| draft.current().index(i).is_some())
            .or_else(|| draft.current().rows.first().map(|r| r.slot));
        Self {
            draft,
            folder,
            filename,
            slot,
            original: false,
            history: false,
            checks: false,
            focus: false,
            scroll: true,
            form: None,
            value: String::new(),
            id: String::new(),
            source_error: None,
            step: Arc::default(),
            job: None,
            result: None,
            saved: false,
        }
    }
    fn pending(&self) -> bool {
        !self.saved && (self.draft.changed() || self.draft.can_redo())
    }
    pub(super) fn escape(&mut self) -> bool {
        if let Some(job) = &self.job {
            job.cancel();
            return true;
        }
        self.form.take().is_some()
    }
    fn align(&mut self) {
        let v = self.draft.current();
        self.slot = self
            .slot
            .filter(|&s| v.index(s).is_some())
            .or_else(|| v.rows.first().map(|e| e.slot));
        self.scroll = true;
        self.original = false;
        self.saved = false;
        self.form = None;
        self.result = None;
    }
    fn rewind(&mut self, n: usize) {
        self.draft.rewind(n);
        self.align()
    }
    fn sidebar(&mut self, ui: &mut Ui) -> bool {
        let v = if self.original {
            self.draft.original()
        } else {
            self.draft.current()
        };
        let src = Source::direct(self.draft.path()).unwrap();
        chrome::floppy(ui, &src, &v.label, &v.id);
        let metric = |ui: &mut Ui, k: &str, v: &str| {
            ui.horizontal(|ui| {
                ui.small(k);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(v).font(semibold(12.))).truncate())
                        .on_hover_text(v);
                });
            });
        };
        metric(ui, "Blocks free", &format!("{} / 664", v.free()));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
        ui.painter().rect_filled(r, 2., TRACK());
        let mut x = r.left();
        for (i, row) in v.rows.iter().enumerate() {
            let width = r.width() * row.blocks as f32 / 664.;
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(x, r.top()), vec2(width, 6.)),
                0.,
                [YELLOW, ORANGE, TEAL, chrome::SYSTEM_BLUE, RED][i % 5],
            );
            x += width;
        }
        metric(ui, "Directory slots", &format!("{} / 144", v.rows.len()));
        metric(ui, "First entry", v.first());
        if self.draft.position() > 0
            && !self.original
            && self.form.is_none()
            && self.job.is_none()
            && self.result.is_none()
        {
            layout::section(ui, Glyph::Refresh, "RECENT CHANGES");
            return self.ledger(ui, 4);
        }
        false
    }
    fn ledger(&mut self, ui: &mut Ui, max: usize) -> bool {
        let mut jump = None;
        for (n, msg) in self
            .draft
            .history()
            .skip(self.draft.position().saturating_sub(max))
        {
            if ui
                .add(
                    egui::Button::selectable(
                        n == self.draft.position(),
                        RichText::new(format!("{n}  {msg}")).font(semibold(12.)),
                    )
                    .truncate(),
                )
                .on_hover_text(format!("Return to step {n} · {msg}"))
                .clicked()
            {
                jump = Some(n)
            }
        }
        if let Some(n) = jump {
            self.rewind(n);
            return true;
        }
        false
    }
    fn start_form(&mut self, form: Form) {
        let v = self.draft.current();
        self.value = if form == Form::Rename {
            v.rows[self.slot.and_then(|s| v.index(s)).unwrap()]
                .name
                .clone()
        } else {
            v.label.clone()
        };
        self.id = v.id.clone();
        self.form = Some(form);
        self.focus = true;
    }
    fn form(&mut self, ui: &mut Ui, f: Form) {
        layout::list()
            .inner_margin(10)
            .show(ui, |ui| self.form_controls(ui, f));
    }
    fn form_controls(&mut self, ui: &mut Ui, f: Form) {
        let v = self.draft.current();
        let entry = self.slot.and_then(|s| v.index(s)).map(|i| &v.rows[i]);
        let mut confirm = false;
        let mut cancel = false;
        let mut edit = None;
        ui.set_width(ui.available_width());
        let mut enter = false;
        match f {
            Form::Discard => layout::notice(
                ui,
                Glyph::Trash,
                YELLOW,
                "Discard all staged edits and undo history for this copy?",
            ),
            Form::Scratch => {
                let e = entry.unwrap();
                let blocks = layout::count(e.blocks as usize, "block");
                ui.label(
                    RichText::new(format!("Scratch {} from the copy?", e.name))
                        .font(semibold(14.))
                        .color(YELLOW),
                );
                layout::notice(
                    ui,
                    Glyph::Trash,
                    YELLOW,
                    &format!(
                        "{blocks} will become free. The entry will disappear from the new directory. This does not securely erase the data."
                    ),
                );
                edit = Some(Edit::Scratch(e.slot));
            }
            Form::Rename | Form::Header => {
                let label = if f == Form::Rename {
                    format!(
                        "Rename {} · Up to 16 PETSCII characters",
                        entry.unwrap().name
                    )
                } else {
                    "Disk label · Up to 16 PETSCII characters".into()
                };
                ui.label(label);
                ui.horizontal(|ui| {
                    let w = if f == Form::Header {
                        ui.available_width() - 145.
                    } else {
                        ui.available_width()
                    };
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.value)
                            .desired_width(w)
                            .id_salt("edit-value"),
                    );
                    if self.focus {
                        response.request_focus();
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(self.value.chars().count()),
                                )));
                            state.store(ui.ctx(), response.id);
                        }
                        self.focus = false;
                    }
                    enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if f == Form::Header {
                        ui.label("Disk ID");
                        let id =
                            ui.add(egui::TextEdit::singleline(&mut self.id).desired_width(64.));
                        enter |= id.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    }
                });
                let suffix = if f == Form::Header {
                    format!(" / {}", self.id.to_ascii_uppercase())
                } else {
                    " · References in programs stay unchanged.".into()
                };
                ui.small(format!(
                    "On disk · {}{suffix}",
                    self.value.trim().to_ascii_uppercase()
                ));
                edit = Some(if f == Form::Header {
                    Edit::Header(self.value.clone(), self.id.clone())
                } else {
                    Edit::Rename(entry.unwrap().slot, self.value.clone())
                });
            }
        }
        let error = edit.clone().and_then(|op| self.draft.validate(op).err());
        if let Some(e) = &error {
            ui.colored_label(YELLOW, e);
        }
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 34.),
            Layout::right_to_left(Align::Center),
            |ui| {
                let label = match f {
                    Form::Scratch => "Scratch from copy",
                    Form::Discard => "Discard draft",
                    _ => "Apply",
                };
                confirm = action(
                    ui,
                    if edit.is_none() || f == Form::Scratch {
                        Glyph::Trash
                    } else {
                        Glyph::Check
                    },
                    label,
                    Main,
                    error.as_deref(),
                ) || enter && error.is_none();
                cancel = ui
                    .button(if f == Form::Discard {
                        "Keep editing"
                    } else {
                        "Cancel"
                    })
                    .clicked();
                if f == Form::Scratch {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.small("Undo remains available before saving.");
                    });
                }
            },
        );
        if cancel {
            self.form = None
        }
        if confirm {
            if let Some(edit) = edit {
                self.commit(edit)
            } else {
                self.draft.reset();
                self.align();
                self.history = false
            }
        }
    }
    fn commit(&mut self, edit: Edit) {
        if self.draft.apply(edit).is_ok() {
            self.align()
        }
    }
    fn edit(&mut self, ui: &mut Ui) -> bool {
        let draft = &self.draft;
        let src = Source::direct(draft.path()).unwrap();
        ui.horizontal(|ui| {
            let w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(w - 137., 46.), Layout::top_down(Align::Min), |ui| {
                layout::heading(
                    ui,
                    Glyph::Pencil,
                    "Edit a copy",
                    &format!("{} · Local D64 · 35 tracks", src.name()),
                )
            });
            layout::state(ui, Glyph::Check, TEAL, "Checks passed");
        });
        let pos = draft.position();
        let busy = self.form.is_some().then_some(MODAL);
        let max =
            (pos >= disk::LIMIT).then_some("Undo a step or review the 64 staged changes first.");
        let mut redo = false;
        let mut undo = false;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(busy.is_none(), |ui| {
                for (label, original) in [("Working copy", false), ("Original", true)] {
                    if segment(ui, self.original == original, label)
                        .on_disabled_hover_text(MODAL)
                        .clicked()
                    {
                        self.original = original
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                redo = action(
                    ui,
                    Glyph::ArrowRight,
                    "Redo",
                    Secondary,
                    busy.or((!draft.can_redo()).then_some("Undo an edit to enable Redo.")),
                );
                undo = action(
                    ui,
                    Glyph::ArrowLeft,
                    "Undo",
                    Secondary,
                    busy.or((pos == 0).then_some("There are no staged changes to undo.")),
                );
            });
        });
        let mut form = None;
        let v = if self.original {
            draft.original()
        } else {
            draft.current()
        };
        ui.horizontal(|ui| {
            icon(ui, Glyph::Drive, BLUE());
            ui.label(RichText::new(&v.label).font(semibold(13.)));
            ui.weak(format!("ID {}", v.id));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.original {
                    ui.small("Read only");
                } else if action(ui, Glyph::Pencil, "Edit label & ID", Plain, busy.or(max)) {
                    form = Some(Form::Header)
                }
            });
        });
        let readonly = busy.or(self
            .original
            .then_some("Switch to Working copy to edit entries."));
        directory(
            ui,
            v,
            draft.original(),
            &mut self.slot,
            &mut self.scroll,
            readonly,
        );
        if let Some(form) = self.form {
            self.form(ui, form);
            return false;
        }
        if self.original {
            layout::notice(
                ui,
                Glyph::Eye,
                chrome::SYSTEM_BLUE,
                "Original directory · Switch to Working copy to continue editing.",
            )
        }
        let mut change = None;
        if !self.original
            && let Some(idx) = self.slot.and_then(|s| v.index(s))
        {
            let slot = v.rows[idx].slot;
            ui.horizontal_wrapped(|ui| {
                let top = max.or((idx == 0).then_some("This file is already first."));
                let end = max.or((idx + 1 == v.rows.len()).then_some("This file is already last."));
                ui.spacing_mut().item_spacing.x = 5.;
                if action(ui, Glyph::ArrowUp, "Move to first", Secondary, top) {
                    change = Some(Edit::Move(slot, 0))
                }
                if action(ui, Glyph::ArrowUp, "Up", Secondary, top) {
                    change = Some(Edit::Move(slot, idx - 1))
                }
                if action(ui, Glyph::ArrowDown, "Down", Secondary, end) {
                    change = Some(Edit::Move(slot, idx + 1))
                }
                if action(ui, Glyph::Pencil, "Rename…", Secondary, max)
                    || max.is_none() && ui.input(|i| i.key_pressed(Key::F2))
                {
                    form = Some(Form::Rename)
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(ui, Glyph::Trash, "Scratch…", Caution, max) {
                        form = Some(Form::Scratch)
                    }
                });
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.small(format!(
                "First entry · {}   ·   {} blocks free",
                v.first(),
                v.free()
            ));
            if ui.max_rect().width() < 650. {
                ui.small(format!("{} / 144 slots", v.rows.len()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pos > 0 {
                    if ui
                        .selectable_label(self.history, format!("Pending changes ({pos})"))
                        .clicked()
                    {
                        self.history = !self.history;
                    }
                } else {
                    ui.small("No pending changes");
                }
            });
        });
        let mut review = false;
        bar(ui, |ui| {
            review = action(
                ui,
                Glyph::ArrowRight,
                "Review changes",
                Main,
                (!draft.changed()).then_some(NO_CHANGES),
            );
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if pos > 0 || draft.can_redo() {
                    if link(ui, Glyph::Close, "Discard draft") {
                        form = Some(Form::Discard)
                    }
                } else {
                    let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                    menubar::protection::shield(ui.painter(), r.center(), TEAL);
                    ui.small("Original protected");
                }
            });
        });
        if self.history && pos > 0 {
            self.ledger(ui, disk::LIMIT);
        }
        if ui.input(|i| i.modifiers.command) {
            undo |= ui.input(|i| i.key_pressed(Key::Z) && !i.modifiers.shift);
            redo |=
                ui.input(|i| i.key_pressed(Key::Y) || i.key_pressed(Key::Z) && i.modifiers.shift);
        }
        if undo && pos > 0 {
            self.rewind(pos - 1)
        } else if redo && self.draft.can_redo() {
            self.rewind(pos + 1)
        } else if let Some(f) = form {
            self.start_form(f)
        } else if let Some(op) = change {
            self.commit(op)
        }
        review
    }
}
fn copy_name(path: &Path, dir: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let base = format!("{stem} - copy");
    if disk::local_image(&dir.join("Copy.d64")).is_err() {
        return format!("{base}.d64");
    }
    for i in 0..1000 {
        let f = if i == 0 {
            format!("{base}.d64")
        } else {
            format!("{base} ({i}).d64")
        };
        if !dir.join(&f).exists() {
            return f;
        }
    }
    format!("{base}.d64")
}
fn directory(
    ui: &mut Ui,
    v: &Version,
    original: &Version,
    slot: &mut Option<usize>,
    scroll: &mut bool,
    blocked: Option<&str>,
) {
    layout::list().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        let row = |ui: &mut Ui, number: String, name: &str, ty: &str, n: String, selected: bool| {
            let h = if ty == "Type" { 30. } else { 39. };
            let (r, res) = ui.allocate_exact_size(
                vec2(ui.available_width(), h),
                if h == 30. {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            let p = ui.painter();
            if selected || res.hovered() || res.has_focus() {
                p.rect_filled(r, 0., if selected { BLUE_SOFT() } else { TRACK() });
            }
            if selected {
                p.rect_filled(Rect::from_min_size(r.min, vec2(3., h)), 1., BLUE());
            }
            let pt = |x| pos2(x, r.center().y);
            let font = if h == 30. {
                egui::FontId::proportional(12.)
            } else {
                semibold(13.)
            };
            let c = if h == 30. { TEXT_SOFT() } else { TEXT() };
            p.text(
                pt(r.left() + 12.),
                Align2::LEFT_CENTER,
                number,
                egui::FontId::proportional(12.),
                TEXT_SOFT(),
            );
            if h > 30. {
                icons::glyph(
                    p,
                    Rect::from_center_size(pt(r.left() + 52.), vec2(16., 16.)),
                    if ty == "PRG" {
                        Glyph::Resume
                    } else {
                        Glyph::Document
                    },
                    if ty == "PRG" {
                        BLUE()
                    } else {
                        chrome::SYSTEM_BLUE
                    },
                );
            }
            p.with_clip_rect(r.intersect(ui.clip_rect()).intersect(Rect::from_min_max(
                r.min,
                pos2(
                    r.right() - if r.width() > 437. { 223. } else { 136. },
                    r.bottom(),
                ),
            )))
            .text(
                pt(r.left() + if h > 30. { 71. } else { 46. }),
                Align2::LEFT_CENTER,
                name,
                font.clone(),
                c,
            );
            p.text(
                pt(r.right() - 126.),
                Align2::LEFT_CENTER,
                ty,
                font.clone(),
                c,
            );
            p.text(pt(r.right() - 12.), Align2::RIGHT_CENTER, n, font, c);
            p.hline(r.x_range(), r.bottom(), Stroke::new(1., BORDER()));
            res
        };
        row(ui, "#".into(), "Directory", "Type", "Blocks".into(), false);
        egui::ScrollArea::vertical()
            .id_salt("copy-entries")
            .max_height(5. * 39.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if v.rows.is_empty() {
                    ui.label("Empty directory");
                }
                let retained = original
                    .rows
                    .iter()
                    .filter(|old| v.index(old.slot).is_some())
                    .map(|old| old.slot)
                    .collect::<Vec<_>>();
                for (i, e) in v.rows.iter().enumerate() {
                    let selected = *slot == Some(e.slot);
                    let response = ui
                        .add_enabled_ui(blocked.is_none(), |ui| {
                            row(
                                ui,
                                format!("{:02}", i + 1),
                                &e.name,
                                e.kind,
                                e.blocks.to_string(),
                                selected,
                            )
                        })
                        .inner;
                    if let Some(old) = original.index(e.slot) {
                        let renamed = original.rows[old].name != e.name;
                        let moved = retained[i] != e.slot;
                        if (renamed || moved) && response.rect.width() > 437. {
                            let point = response.rect.right_center() - vec2(153., 0.);
                            ui.painter().text(
                                point,
                                Align2::RIGHT_CENTER,
                                if renamed { "Renamed" } else { "Moved" },
                                semibold(11.),
                                TEAL,
                            );
                        }
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Button,
                            blocked.is_none(),
                            selected,
                            format!("{}. {}", i + 1, e.name),
                        )
                    });
                    if selected && *scroll && v.rows.len() > 5 {
                        response.scroll_to_me(Some(Align::Center));
                        *scroll = false
                    }
                    if response.clicked() {
                        *slot = Some(e.slot)
                    }
                    response
                        .on_hover_text(&e.name)
                        .on_disabled_hover_text(blocked.unwrap_or_default());
                }
            });
    });
}
