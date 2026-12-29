//! Shared disk snapshots. The editor publishes only verified new local images.
use super::*;
use backup::{Read as Worker, chunk, icon, layout};
use chrome::{ActionStyle::*, action, bar, link};
use monkey_commander_infra::d64::{
    DirectoryEntry, DiskFormat,
    inspect::{self, Area, Kind, Report},
};
pub(super) use search::Query;
use search::{Devices, Progress, Results, Source};
use std::sync::atomic::AtomicBool;

mod check;
pub(super) mod chrome;
mod editor;
pub(super) use editor::{Editor, edit_button};
mod finder;
mod listing;
mod location;
mod media;
pub(super) use media::recover_button;
mod search;
pub(super) use location::SavedSearch;
#[cfg(test)]
pub(super) mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub(super) enum Page {
    #[default]
    Search,
    Check,
    Compare,
    Directory,
    Preview,
    Listing,
    EditCopy,
    ReviewCopy,
    Recover,
    Create,
}
use Page::*;
pub(super) fn segment(ui: &mut Ui, selected: bool, text: &str) -> egui::Response {
    let response = ui.selectable_label(selected, RichText::new(text).font(semibold(13.)));
    if selected {
        let r = response.rect.shrink(2.);
        ui.painter()
            .hline(r.x_range(), r.bottom(), Stroke::new(2., BLUE()));
    }
    response
}
const TABS: [(Page, Glyph, &str); 5] = [
    (Search, Glyph::Search, "Search inside disks"),
    (Check, Glyph::Check, "Check disk"),
    (Compare, Glyph::Columns, "Compare disks"),
    (Preview, Glyph::Document, "BASIC & hex"),
    (Listing, Glyph::Download, "Save listing"),
];

struct Snapshot {
    bytes: Arc<[u8]>,
    report: Report,
}
impl Snapshot {
    fn new(format: DiskFormat, bytes: Arc<[u8]>) -> Self {
        Self {
            report: Report::read(format, &bytes),
            bytes,
        }
    }
}
struct Image {
    source: Source,
    snapshot: Option<Result<Snapshot, String>>,
    marked: bool,
}
impl Image {
    fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()?.as_ref().ok()
    }
}
#[derive(Default)]
struct FileView {
    key: Option<(usize, usize)>,
    data: Option<Result<Vec<u8>, String>>,
    nav: preview::hex::Navigation,
}
#[derive(Default)]
pub(super) struct Dialog {
    page: Page,
    back: Page,
    images: Vec<Image>,
    current: usize,
    sides: [usize; 2],
    active: usize,
    read: Option<(usize, Worker<Snapshot>)>,
    scan: Option<Worker<Results>>,
    devices: Devices,
    initial_roots: Vec<PathBuf>,
    initial_depth: Option<usize>,
    progress: Arc<Progress>,
    query: Query,
    results: Option<Results>,
    hit: usize,
    slot: Option<usize>,
    scroll_slot: bool,
    file: FileView,
    map: bool,
    sector: usize,
    diff: Option<([usize; 2], Result<Vec<inspect::Difference>, String>)>,
    only_changes: bool,
    selected: usize,
    export: listing::Export,
    notice: String,
    limit: bool,
    find: bool,
    skipped: bool,
    more_images: bool,
    location: Option<location::Action>,
    scroll_hit: bool,
    can_resume: bool,
    editor: Option<Box<Editor>>,
    opening_copy: bool,
    media: media::Media,
}

impl MonkeyCommanderApp {
    pub(super) fn open_disk_tools(
        &mut self,
        page: Page,
        viewer: Option<(&Path, Option<&preview::disk::ProgramDisk>)>,
        query: Option<Query>,
    ) {
        let pane = self.ap_ref();
        let mut d = Dialog {
            page,
            devices: Devices::connected(&self.ultimate_targets(None)),
            active: self.active,
            back: if viewer.is_some() { Directory } else { Search },
            only_changes: true,
            query: query.unwrap_or_else(|| Query {
                roots: self.find_folders(),
                hidden: self.settings.show_hidden,
                ..Default::default()
            }),
            ..Default::default()
        };
        d.initial_roots = d.query.roots.clone();
        d.initial_depth = d.query.depth;
        d.export.folder = if is_remote(&pane.path) || pane.is_pc() {
            config::home()
        } else {
            pane.path.clone()
        };
        d.media.folder =
            if monkey_commander_infra::d64::editor::local_image(&d.export.folder.join("blank.d64"))
                .is_ok()
                && d.export.folder.is_dir()
            {
                d.export.folder.clone()
            } else {
                config::home()
            };
        let mut focused = [None, None];
        if let Some((path, disk)) = viewer
            && let Some(src) = Source::direct(path)
        {
            let mut image = Image {
                source: src,
                snapshot: None,
                marked: true,
            };
            if let Some(disk) = disk {
                image.snapshot = Some(Ok(Snapshot::new(image.source.format, disk.bytes.clone())));
                d.slot = disk.selected;
            }
            d.images.push(image);
            focused[self.active] = Some(0);
        }
        for (i, f) in focused.iter_mut().enumerate() {
            if f.is_none()
                && let Some(e) = self.sides[i].panel().current().filter(|e| !e.is_dir)
            {
                *f = d.add(&e.path, false);
            }
        }
        // Give marks priority over the rest of the visible folder.
        for marks in [true, false] {
            for i in [self.active, 1 - self.active] {
                let p = self.sides[i].panel();
                for e in &p.all {
                    if !e.is_dir
                        && p.marked.contains(&e.path) == marks
                        && DiskFormat::for_path(&e.path).is_some()
                    {
                        if d.add(&e.path, marks && viewer.is_none() && i == self.active)
                            .is_none()
                        {
                            d.limit = true;
                            break;
                        }
                    }
                }
            }
        }
        d.current = focused[self.active]
            .or(focused[1 - self.active])
            .unwrap_or(0);
        d.sides = focused.map(|f| f.unwrap_or(d.current));
        if !d.images.iter().any(|i| i.marked)
            && let Some(image) = d.images.get_mut(d.current)
        {
            image.marked = true;
        }
        d.editor = self.disk_draft.take();
        d.opening_copy = page == EditCopy;
        self.modal = Modal::DiskTools(Box::new(d));
    }
}

fn short(ui: &mut Ui, label: &str) {
    ui.add(egui::Label::new(label).truncate())
        .on_hover_text(label);
}

fn disk_text(s: impl Into<String>) -> RichText {
    RichText::new(s).font(disk_mono(13.))
}

fn picker(ui: &mut Ui, label: &str, images: &[Image], active: &mut usize) -> bool {
    let old = *active;
    let Some(image) = images.get(old) else {
        return false;
    };
    ui.weak(label);
    egui::ComboBox::from_id_salt(label)
        .width(ui.available_width())
        .selected_text(image.source.name())
        .truncate()
        .show_ui(ui, |ui| {
            ui.set_max_width(540.);
            for (i, item) in images.iter().enumerate() {
                let text = item.source.label();
                if ui
                    .add(egui::Button::selectable(*active == i, &text).truncate())
                    .on_hover_text(&text)
                    .clicked()
                {
                    *active = i;
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(image.source.label());
    if images.iter().any(|other| {
        other.source.name() == image.source.name() && other.source.label() != image.source.label()
    }) {
        short(ui, &images[*active].source.label());
    }
    old != *active
}

impl Dialog {
    fn add(&mut self, path: &Path, marked: bool) -> Option<usize> {
        let src = Source::direct(path)?;
        if let Some(i) = self.images.iter().position(|x| x.source == src) {
            self.images[i].marked |= marked;
            return Some(i);
        }
        if self.images.len() >= 64 {
            return None;
        }
        let i = self.images.len();
        self.images.push(Image {
            source: src,
            snapshot: None,
            marked,
        });
        Some(i)
    }
    fn choose(&mut self, index: usize, slot: Option<usize>) {
        self.current = index;
        self.slot = slot;
        self.scroll_slot = true;
        self.map = false;
        self.sector = 0;
        self.file = FileView::default();
    }
    fn list(&mut self, results: bool, indices: &[usize]) {
        self.export.results = results;
        if !results {
            for (i, image) in self.images.iter_mut().enumerate() {
                image.marked = indices.contains(&i);
            }
        }
        self.goto(Listing);
    }
    fn goto(&mut self, page: Page) {
        if page == self.page {
            return;
        }
        if page == Listing {
            self.back = self.page;
        }
        if page == Check {
            self.map = false;
        }
        self.media.leave();
        self.opening_copy = page == EditCopy && self.page != ReviewCopy;
        if page == Compare && self.page != Listing && !self.sides.contains(&self.current) {
            self.sides[self.active] = self.current;
        }
        self.page = page;
        self.notice.clear();
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some((i, read)) = &mut self.read {
            read.poll(ctx);
            if let Some(result) = read.result.take() {
                self.images[*i].snapshot = Some(result);
                self.read = None;
            }
        }
        if let Some(scan) = &mut self.scan {
            scan.poll(ctx);
            if let Some(result) = scan.result.take() {
                match result {
                    Ok(r) => {
                        self.results = Some(r);
                        self.hit = 0;
                    }
                    Err(e) => self.notice = e,
                }
                self.scan = None;
            }
        }
    }
    fn tab(&mut self, page: Page) {
        if self.page == Search && self.results.as_ref().is_some_and(|r| !r.hits.is_empty()) {
            match page {
                Search => (),
                Listing => self.list(true, &[]),
                _ => self.open_hit(page),
            }
        } else if page == Listing && self.page == Compare {
            let sides = self.sides;
            self.list(false, &sides);
        } else if page == Listing && matches!(self.page, Check | Directory | Preview) {
            self.list(false, &[self.current]);
        } else {
            self.goto(page);
        }
    }
    fn ready(&mut self, ui: &mut Ui, i: usize) -> bool {
        let Some(image) = self.images.get_mut(i) else {
            return false;
        };
        match &image.snapshot {
            Some(Ok(_)) => return true,
            Some(Err(e)) => {
                ui.colored_label(RED, format!("{} · {e}", image.source.name()));
                if ui.button("Retry").clicked() {
                    image.snapshot = None;
                }
            }
            None => {
                if self.read.is_none() {
                    let src = image.source.clone();
                    self.read = Some((
                        i,
                        Worker::start(move |stop| {
                            let bytes = src.read(stop)?;
                            Ok(Snapshot::new(src.format, bytes.into()))
                        }),
                    ));
                    ui.ctx().request_repaint();
                }
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Reading {}…", image.source.name()));
                });
            }
        }
        false
    }

    pub(super) fn show(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        esc: bool,
    ) -> bool {
        self.can_resume = app.disk_search.is_some();
        self.media.poll(app, ctx);
        if esc && self.copy_busy() {
            return true;
        }
        if esc && self.page == Recover && self.media.back() {
            return true;
        }
        if let Some(e) = &mut self.editor {
            e.poll(app, ctx);
            if esc && matches!(self.page, EditCopy | ReviewCopy) && e.escape() {
                return true;
            }
        }
        if esc || !self.draw(ctx) {
            if self.copy_busy() {
                return true;
            }
            self.keep_draft(app);
            self.remember_search(app);
            return false;
        }
        if let Some(action) = self.location.take() {
            if action == location::Action::Resume {
                self.keep_draft(app);
            }
            let stay = self.apply_location(app, ctx, action);
            if !stay && action != location::Action::Resume {
                self.keep_draft(app);
            }
            return stay;
        }
        if self.find {
            self.keep_draft(app);
            self.remember_search(app);
            if !app.resume_find {
                app.open_find();
            }
            return false;
        }
        true
    }
    fn body(&mut self, ui: &mut Ui, wide: bool) {
        if matches!(self.page, Recover | Create) {
            return self.media_body(ui);
        }
        if self.page.is_copy() {
            return self.copy_body(ui);
        }
        if self.page == Search {
            return self.finder(ui);
        }
        if self.page == Listing {
            return self.listing(ui);
        }
        if self.images.is_empty() {
            ui.weak("Focus a D64, D71 or D81 in a pane, or open a search result.");
            return;
        }
        if self.page == Compare {
            return self.comparison(ui);
        }
        if (self.page != Preview || !wide)
            && picker(ui, "Disk image", &self.images, &mut self.current)
        {
            self.choose(self.current, None);
        }
        if !self.ready(ui, self.current) {
            return;
        }
        if self.page == Check {
            return self.check(ui);
        }
        self.entries(ui);
    }
}
