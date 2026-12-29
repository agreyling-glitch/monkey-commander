//! Quick view (Ctrl+Q): the other pane shows the file under the cursor and follows it
//! as the cursor moves. Photos are decoded off the UI thread at screen size, the last
//! few stay in memory and the neighbours of the current photo are decoded ahead, so
//! stepping through a folder of pictures with the arrow keys is instant. Text files
//! show their beginning and D64 images show their disk directory.

use monkey_commander_domain::{tr, trf};
use super::preview::{self, Content};
use super::preview::koala;
use super::*;
use monkey_commander_domain::entry::Entry;
use monkey_commander_infra::d64::DiskFormat;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

/// Photos are scaled down to this many pixels on the longer side: sharp in a pane
/// even on a 4K screen, and much lighter to upload than the full picture.
const MAX_SIDE: u32 = 2048;
/// Decoded files kept in memory (most recently shown last).
const CACHE: usize = 12;
/// While a decode is already running, wait this long after the cursor stops before
/// starting the next one, so holding an arrow key does not decode every photo passed.
const SETTLE: Duration = Duration::from_millis(90);
/// Decoder threads at most, including the ones still finishing a cancelled request.
const MAX_RUNNING: usize = 3;
/// How many rows to look past the cursor for the next / previous photo to decode ahead.
const LOOKAHEAD: usize = 12;
/// Text shown for a text file (the viewer, F3, shows more).
const TEXT_LIMIT: usize = 64 * 1024;

enum Shown {
    Koala(Vec<u8>),
    Photo(egui::TextureHandle),
    Text(String),
    Error(String),
}

struct Loaded {
    file: PreviewFile,
    shown: Shown,
    info: String,
}

struct Job {
    file: PreviewFile,
    cancel: Arc<AtomicBool>,
}

/// Disk images commonly keep their size when files are added or renamed.
#[derive(Clone, PartialEq, Eq)]
struct PreviewFile {
    path: PathBuf,
    disk_revision: Option<(u64, Option<SystemTime>)>,
}

impl From<&Entry> for PreviewFile {
    fn from(e: &Entry) -> Self {
        Self { path: e.path.clone(), disk_revision: (DiskFormat::for_path(&e.path).is_some() || artwork(&e.path)).then_some((e.size, e.modified)) }
    }
}

type Result = std::result::Result<(Content, String), String>;
enum Payload { Standard(Content), Picture(Vec<u8>) }
type Decoded = std::result::Result<(Payload, String),String>;
fn artwork(path:&Path)->bool{ koala::picture(path) || koala::program(path) }

pub(super) struct QuickView {
    /// The pane it takes the place of.
    pub side: usize,
    ctx: egui::Context,
    target: Option<PreviewFile>,
    target_since: Instant,
    /// The last photo or text drawn: kept on screen, dimmed, while the next one loads.
    last: Option<PreviewFile>,
    cache: VecDeque<Loaded>,
    jobs: Vec<Job>,
    running: Arc<AtomicUsize>,
    tx: Sender<(PreviewFile, Decoded)>,
    rx: Receiver<(PreviewFile, Decoded)>,
    picture: koala::View,
    selected_picture: Option<(PathBuf,koala::Selection)>,
    pub(super) full_picture: Option<(PathBuf,koala::Selection)>,
}

impl Drop for QuickView {
    fn drop(&mut self) {
        for j in &self.jobs {
            j.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Whether quick view can draw the contents of this file.
fn previewable(e: &Entry) -> bool {
    !e.is_dir && !e.is_drive && !e.is_parent && (artwork(&e.path) || DiskFormat::for_path(&e.path).is_some() || is_photo(e) || preview::is_text_extension(&e.ext))
}

fn is_photo(e: &Entry) -> bool {
    !e.is_dir && preview::is_photo_extension(&e.ext)
}

fn load(path: &Path, cancel: &AtomicBool) -> Result {
    let Some(format) = DiskFormat::for_path(path) else {
        return preview::load(path, cancel, MAX_SIDE).map_err(|e| e.to_string());
    };
    preview::disk::load(format, path, cancel)
}

impl QuickView {
    pub(super) fn new(ctx: &egui::Context, side: usize) -> Self {
        let (tx, rx) = mpsc::channel();
        QuickView {
            side,
            ctx: ctx.clone(),
            target: None,
            picture: Default::default(),selected_picture: None,full_picture: None,
            target_since: Instant::now(),
            last: None,
            cache: VecDeque::new(),
            jobs: Vec::new(),
            running: Arc::new(AtomicUsize::new(0)),
            tx,
            rx,
        }
    }

    pub(super) fn show_picture(&mut self,path:&Path,selection:koala::Selection) {
        self.selected_picture=Some((path.to_owned(),selection));
    }

    fn cached(&self, file: &PreviewFile) -> Option<&Loaded> {
        self.cache.iter().find(|l| l.file == *file)
    }

    /// A D64 write can leave both its size and its filesystem timestamp unchanged.
    pub(super) fn disk_changed(&mut self, path: &Path) {
        if self.jobs.iter().any(|job| job.file.path.starts_with(path)) {
            // An old result may already be in the channel under the same cache key.
            *self = Self::new(&self.ctx, self.side);
        } else {
            self.cache.retain(|item| !item.file.path.starts_with(path));
        }
    }

    fn loading(&self, file: &PreviewFile) -> bool {
        self.jobs.iter().any(|j| j.file == *file)
    }

    /// Decoded results that came in: turn photos into textures and cache them.
    fn receive(&mut self) {
        while let Ok((file, result)) = self.rx.try_recv() {
            let Some(at) = self.jobs.iter().position(|j| j.file == file) else { continue };
            self.jobs.remove(at);
            let (shown, info) = match result {
                Ok((Payload::Picture(data),info))=>(Shown::Koala(data),info),
                Ok((Payload::Standard(Content::Photo { pixels, dimensions }), info)) => {
                    let texture = self.ctx.load_texture(format!("quick-view:{}", file.path.display()), pixels, egui::TextureOptions::LINEAR);
                    (Shown::Photo(texture), format!("{} × {} · {info}", dimensions.0, dimensions.1))
                }
                Ok((Payload::Standard(Content::Text(mut text)), info)) => {
                    if file.disk_revision.is_none() && text.len() > TEXT_LIMIT {
                        let mut end = TEXT_LIMIT;
                        while !text.is_char_boundary(end) {
                            end -= 1;
                        }
                        text.truncate(end);
                    }
                    (Shown::Text(text), info)
                }
                Err(e) => (Shown::Error(e), String::new()),
            };
            self.cache.retain(|l| l.file.path != file.path);
            if self.cache.len() >= CACHE {
                self.cache.pop_front();
            }
            self.cache.push_back(Loaded { file, shown, info });
        }
    }

    fn start(&mut self, file: PreviewFile) {
        let cancel = Arc::new(AtomicBool::new(false));
        let (flag, tx, ctx, running, source) = (cancel.clone(), self.tx.clone(), self.ctx.clone(), self.running.clone(), file.clone());
        running.fetch_add(1, Ordering::Relaxed);
        let spawned = std::thread::Builder::new().name("monkey-commander-quick-view".into()).spawn(move || {
            let result = if artwork(&source.path) {
                preview::hex::load(&source.path,&flag,koala::program(&source.path)).map(|(v,i)|(Payload::Picture(v),i)).map_err(|e|e.to_string())
            } else {load(&source.path,&flag).map(|(c,i)|(Payload::Standard(c),i))};
            running.fetch_sub(1, Ordering::Relaxed);
            if !flag.load(Ordering::Relaxed) && tx.send((source, result)).is_ok() {
                ctx.request_repaint();
            }
        });
        match spawned {
            Ok(_) => self.jobs.push(Job { file, cancel }),
            Err(e) => {
                self.running.fetch_sub(1, Ordering::Relaxed);
                self.cache.push_back(Loaded { file, shown: Shown::Error(e.to_string()), info: String::new() });
            }
        }
    }

    /// The nearest photos before and after the cursor, to decode ahead of time.
    fn neighbours(panel: &Panel) -> Vec<PreviewFile> {
        let mut out = Vec::new();
        let c = panel.cursor;
        let after = (c + 1..panel.visible.len()).take(LOOKAHEAD);
        let before = (0..c).rev().take(LOOKAHEAD);
        for range in [after.collect::<Vec<_>>(), before.collect()] {
            if let Some(e) = range.into_iter().filter_map(|i| panel.entry_at(i)).find(|e| is_photo(e)) {
                out.push(e.into());
            }
        }
        out
    }

    /// Decide what to decode now: the file under the cursor first, then its neighbours.
    fn schedule(&mut self, panel: &Panel) {
        let current = panel.current().filter(|e| previewable(e)).map(PreviewFile::from);
        // a request nobody needs any more is dropped (the thread finishes on its own)
        let mut wanted: Vec<PreviewFile> = current.iter().cloned().collect();
        let remote = monkey_commander_domain::remote::is_remote(&panel.path);
        let current_ready = current.as_ref().map_or(true, |p| self.cached(p).is_some());
        if current_ready && !remote {
            wanted.extend(Self::neighbours(panel));
        }
        for j in &self.jobs {
            if !wanted.contains(&j.file) {
                j.cancel.store(true, Ordering::Relaxed);
            }
        }
        self.jobs.retain(|j| wanted.contains(&j.file));
        for path in wanted {
            if self.cached(&path).is_some() || self.loading(&path) {
                continue;
            }
            if self.running.load(Ordering::Relaxed) >= MAX_RUNNING {
                // a decoder will free up and ask for a repaint
                break;
            }
            let is_current = Some(&path) == current.as_ref();
            if is_current && self.running.load(Ordering::Relaxed) > 0 {
                let waited = self.target_since.elapsed();
                if waited < SETTLE {
                    self.ctx.request_repaint_after(SETTLE - waited);
                    break;
                }
            }
            self.start(path);
            if !is_current {
                // one look-ahead at a time keeps the current photo first in line
                break;
            }
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui, rect: Rect, panel: &Panel, file_icons: Option<&mut crate::file_icons::FileIcons>) {
        self.receive();
        let entry = panel.current().filter(|e| !e.is_parent).cloned();
        let file = entry.as_ref().map(PreviewFile::from);
        if file != self.target {
            self.picture=Default::default();
            self.target = file;
            self.target_since = Instant::now();
        }
        self.schedule(panel);
        if self.target.as_ref().is_some_and(|f| self.cached(f).is_some()) {
            self.last.clone_from(&self.target);
        }

        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, CARD());
        let inner = rect.shrink2(vec2(14.0, 12.0));
        if let Some((path,choice))=self.selected_picture.take() && self.target.as_ref().is_some_and(|t|t.path==path){
            self.picture.select(choice);
        }
        if let Some(active)=&self.target
            && let Some(Loaded{shown:Shown::Koala(data),..})=self.cache.iter().find(|l|l.file==*active) {
            let mut body=ui.new_child(egui::UiBuilder::new().id_salt("quick-koala").max_rect(inner));
            if self.picture.quick(&mut body,&active.path,data) {
                self.full_picture=Some((active.path.clone(),self.picture.selection()));
            }
            return;
        }
        // header: file name and what it is
        let head = Rect::from_min_size(inner.min, vec2(inner.width(), 40.0));
        p.rect_filled(head, rad(8.0), HEADER_BG());
        let title = entry.as_ref().map_or_else(|| tr!("Быстрый просмотр", "Quick view").to_string(), |e| e.name.clone());
        let ready = self.target.as_ref().and_then(|f| self.cached(f));
        let info = match (&entry, ready) {
            (_, Some(l)) if !l.info.is_empty() => l.info.clone(),
            (Some(e), _) if e.is_dir => e.type_name.to_string(),
            (Some(e), _) => format_size(e.size),
            (None, _) => String::new(),
        };
        let name_w = (head.width() - 24.0) * if info.is_empty() { 1.0 } else { 0.62 };
        let shown = elide_right(&p, &title, &semibold(13.0), name_w);
        p.text(pos2(head.left() + 12.0, head.center().y), Align2::LEFT_CENTER, shown, semibold(13.0), TEXT());
        p.text(pos2(head.right() - 12.0, head.center().y), Align2::RIGHT_CENTER, &info, regular(11.5), TEXT_SOFT());
        // footer: how to leave
        let foot_h = 22.0;
        let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - foot_h), inner.max);
        let key = super::hotkeys::menu_key(&Action::QuickView, "Ctrl+Q");
        let view = super::hotkeys::menu_key(&Action::View, "F3");
        let hint = trf!("{key} — закрыть быстрый просмотр · {view} — открыть в просмотрщике", "{key} — close quick view · {view} — open in the viewer");
        let hint = elide_right(&p, &hint, &regular(11.5), foot.width());
        p.text(foot.center(), Align2::CENTER_CENTER, hint, regular(11.5), MUTED());
        let body = Rect::from_min_max(pos2(inner.left(), head.bottom() + 10.0), pos2(inner.right(), foot.top() - 8.0));
        if body.height() < 20.0 {
            return;
        }

        let Some(e) = entry else {
            p.text(body.center(), Align2::CENTER_CENTER, tr!("Нет файла под курсором", "No file under the cursor"), regular(12.5), MUTED());
            return;
        };
        if !previewable(&e) {
            card(&p, body, &e, file_icons);
            return;
        }
        // the file itself, or the previous one dimmed while it loads
        let (loaded, stale) = match ready {
            Some(l) => (Some(l), false),
            None => (self.last.as_ref().and_then(|l| self.cached(l)), true),
        };
        match loaded {
            Some(Loaded { shown: Shown::Photo(texture), .. }) => {
                p.rect_filled(body, rad(8.0), INPUT_BG());
                let native = texture.size_vec2();
                let scale = (body.width() / native.x).min(body.height() / native.y).min(1.0);
                let r = Rect::from_center_size(body.center(), native * scale);
                let tint = if stale { Color32::from_white_alpha(90) } else { Color32::WHITE };
                p.image(texture.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
            }
            Some(Loaded { shown: Shown::Text(text), file, .. }) => {
                p.rect_filled(body, rad(8.0), INPUT_BG());
                #[allow(deprecated)]
                ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(body.shrink(10.0)), |ui| {
                    egui::ScrollArea::both().id_salt(("quick-view-text", &file.path)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.label(RichText::new(text.as_str()).font(if file.disk_revision.is_some() { disk_mono(12.0) } else { mono(12.0) }).color(if stale { MUTED() } else { TEXT() }));
                    });
                });
            }
            Some(Loaded { shown: Shown::Error(err), .. }) if !stale && DiskFormat::for_path(&e.path).is_some() => {
                #[allow(deprecated)]
                ui.scope_builder(egui::UiBuilder::new().max_rect(body.shrink(10.0)), |ui| {
                    ui.label(RichText::new(tr!("Не удалось прочитать каталог D64", "Could not read the D64 directory")).strong());
                    ui.colored_label(RED, err);
                });
            }
            Some(Loaded { shown: Shown::Error(err), .. }) if !stale => {
                card(&p, body, &e, file_icons);
                p.text(pos2(body.center().x, body.center().y + 64.0), Align2::CENTER_CENTER, err, regular(12.0), RED);
            }
            _ => {}
        }
        if stale {
            let c = body.center();
            let a = ui.input(|i| i.time) as f32 * 6.0;
            let points = (0..=24).map(|k| {
                let t = a + k as f32 / 24.0 * std::f32::consts::PI * 1.5;
                c + vec2(t.cos(), t.sin()) * 14.0
            }).collect();
            p.add(egui::Shape::line(points, Stroke::new(2.5, BLUE())));
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

/// A file quick view cannot draw: its icon, type, size and date.
fn card(p: &egui::Painter, body: Rect, e: &Entry, file_icons: Option<&mut crate::file_icons::FileIcons>) {
    let c = body.center() - vec2(0.0, 30.0);
    let ir = Rect::from_center_size(c, vec2(64.0, 64.0));
    if e.is_drive {
        icons::drive(p, ir);
    } else if e.is_dir {
        icons::folder(p, ir);
    } else {
        crate::file_icons::paint(file_icons, p, ir, &e.path, e.kind, &e.ext);
    }
    let mut lines = vec![e.type_name.to_string()];
    if !e.is_dir {
        lines.push(format_size(e.size));
    }
    if e.modified.is_some() {
        lines.push(format_time(e.modified));
    }
    p.text(pos2(c.x, ir.bottom() + 18.0), Align2::CENTER_CENTER, lines.join(" · "), regular(12.0), TEXT_SOFT());
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_infra::zip::ZipWriter;

    #[test]
    fn zipped_disk_quick_view_displays_media_metadata_and_file_flags() {
        let mut bytes = vec![0; 683 * 256];
        let header = 17 * 21 * 256;
        bytes[header..header + 3].copy_from_slice(&[18, 1, b'A']);
        bytes[header + 0x90..header + 0x97].copy_from_slice(b"MY DISK");
        bytes[header + 0xa2..header + 0xa4].copy_from_slice(b"42");
        bytes[header + 0xa5..header + 0xa7].copy_from_slice(b"2A");
        let entry = header + 256;
        bytes[entry + 1] = 255;
        bytes[entry + 2] = 0x42;
        bytes[entry + 5..entry + 10].copy_from_slice(b"HELLO");
        bytes[entry + 30] = 7;

        let zip = std::env::temp_dir().join(format!("monkey-commander-quickview-disk-{}.zip", std::process::id()));
        let mut writer = ZipWriter::create(&zip).unwrap();
        writer.add_file("images/DEMO.D64", &mut bytes.as_slice(), None, |_| Ok(())).unwrap();
        writer.finish().unwrap();
        let result = load(&zip.join("images/DEMO.D64"), &AtomicBool::new(false));
        std::fs::remove_file(zip).unwrap();
        let (Content::Text(listing), info) = result.unwrap() else { panic!("expected a disk listing") };
        assert!(listing.contains("\"MY DISK\"\nID 42    DOS 2A"));
        let row = listing.lines().find(|line| line.contains("\"HELLO\"")).unwrap();
        assert_eq!(row.split_whitespace().collect::<Vec<_>>(), ["7", "\"HELLO\"", "*PRG<"]);
        assert!(info.contains("35"));
    }
}
