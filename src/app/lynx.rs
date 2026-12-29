//! The archive is a snapshot, never a writable Panel or a shell association.
use super::*;
use backup::icon;
use media_window::{self as media, Area, Main, Plain, Secondary, action, layout};
use monkey_commander_infra::{
    lynx::{self as store, Archive, Outcome, Plan},
    pick, safety,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread::JoinHandle,
};

#[cfg(test)]
mod tests;
mod view;

impl MonkeyCommanderApp {
    pub(super) fn open_lynx(&mut self, path: PathBuf) {
        let other = &self.sides[1 - self.active].panel().path;
        self.modal = match Archive::open(&path) {
            Ok(source) => Modal::Lynx(Box::new(Browser::new(source, other))),
            Err(text) => Modal::Message {
                title: "Open LNX archive".into(),
                text,
            },
        };
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Browse,
    Preview,
    Review,
    Copy,
    Result,
}
struct Job {
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<(usize, String)>>,
    thread: JoinHandle<Outcome>,
}
pub(super) struct Browser {
    source: Arc<Archive>,
    page: Page,
    first: bool,
    focus: usize,
    marks: Vec<bool>,
    hex: bool,
    dest: PathBuf,
    listings: Vec<(String, Option<u64>)>,
    folder_error: Option<String>,
    skip: bool,
    plan: Option<Arc<Plan>>,
    problem: Option<String>,
    job: Option<Job>,
    result: Outcome,
    pub(super) refresh: Option<PathBuf>,
}
impl Drop for Browser {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Release)
        }
    }
}
impl Browser {
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
    fn new(source: Arc<Archive>, other: &Path) -> Self {
        let mut b = Self {
            marks: vec![false; source.entries().len()],
            source,
            page: Page::Browse,
            first: true,
            focus: 0,
            hex: false,
            dest: PathBuf::new(),
            listings: vec![],
            folder_error: None,
            skip: false,
            plan: None,
            problem: None,
            job: None,
            result: Outcome::default(),
            refresh: None,
        };
        if store::local_folder(other).is_ok() {
            b.dest = other.to_owned();
            b.list_folder()
        }
        b
    }
    fn list_folder(&mut self) {
        self.listings.clear();
        self.folder_error = None;
        let read = || -> Result<Vec<_>, String> {
            store::local_folder(&self.dest)?;
            fs::read_dir(&self.dest)
                .map_err(|e| e.to_string())?
                .take(251)
                .map(|item| {
                    let entry = item.map_err(|e| e.to_string())?;
                    let meta = entry.metadata().map_err(|e| e.to_string())?;
                    Ok((
                        entry.file_name().to_string_lossy().into_owned(),
                        meta.is_file().then_some(meta.len()),
                    ))
                })
                .collect()
        };
        match read() {
            Ok(mut list) => {
                list.sort_by_cached_key(|(name, n)| (n.is_some(), name.to_lowercase()));
                self.listings = list;
            }
            Err(e) => self.folder_error = Some(e),
        }
    }
    fn selected(&self) -> Vec<usize> {
        let mut selected: Vec<_> = self
            .marks
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| v.then_some(i))
            .collect();
        if selected.is_empty() {
            selected.push(self.focus)
        }
        selected
    }
    fn lock(&self) -> Option<&str> {
        if let Some(issue) = self.source.issue() {
            return Some(issue);
        }
        if safety::mode() == safety::Mode::ReadOnly {
            return Some("Read only blocks PC writes. Check Safe Mode before copying.");
        }
        if self.dest.as_os_str().is_empty() {
            return Some("Choose a local destination with Browse before copying.");
        }
        self.folder_error.as_deref()
    }
    fn review(&mut self) {
        self.page = Page::Review;
        self.plan = None;
        self.problem = None;
        if self.lock().is_some() {
            return;
        }
        match self.source.review(&self.dest, &self.selected(), self.skip) {
            Ok(p) => self.plan = Some(Arc::new(p)),
            Err(e) => self.problem = Some(e),
        }
    }
    fn start(&mut self, ctx: &egui::Context) {
        if self.lock().is_some() || self.job.is_some() {
            return;
        }
        let Some(plan) = self.plan.clone().filter(|p| p.ready() != 0) else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new((0, "Checking source archive".to_owned())));
        let state = progress.clone();
        let cancel = stop.clone();
        let repaint = ctx.clone();
        let thread = std::thread::spawn(move || {
            let result = plan.extract(&cancel, |done, name| {
                *state.lock().unwrap() = (done, name.to_owned());
                repaint.request_repaint();
            });
            repaint.request_repaint();
            result
        });
        self.job = Some(Job {
            stop,
            progress,
            thread,
        });
        self.page = Page::Copy;
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.job {
            if !job.thread.is_finished() {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
                return;
            }
            self.result = self
                .job
                .take()
                .unwrap()
                .thread
                .join()
                .unwrap_or_else(|_| Outcome {
                    error: Some("Copy was interrupted. Check the destination.".into()),
                    ..Default::default()
                });
            self.page = Page::Result;
            self.refresh = Some(self.dest.clone());
            self.list_folder();
        }
    }
    fn back(&mut self) -> bool {
        if let Some(j) = &self.job {
            j.stop.store(true, Ordering::Release);
        } else if self.page == Page::Browse {
            return false;
        } else {
            self.page = Page::Browse;
            self.plan = None;
            self.problem = None;
        }
        true
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if !matches!(self.page, Page::Browse | Page::Preview) {
            return;
        }
        let key = |k| ctx.input(|i| i.modifiers.is_none() && i.key_pressed(k));
        if key(Key::ArrowDown) || key(Key::ArrowUp) {
            self.focus = if key(Key::ArrowUp) {
                self.focus.saturating_sub(1)
            } else {
                (self.focus + 1).min(self.marks.len() - 1)
            };
            self.hex = false;
        }
        if key(Key::Insert) {
            self.marks[self.focus] ^= true;
        }
        if key(Key::F3) && self.source.issue().is_none() {
            self.page = if self.page == Page::Browse {
                Page::Preview
            } else {
                Page::Browse
            }
        } else if key(Key::F5) && self.lock().is_none() {
            self.review()
        }
    }
    pub(super) fn show(&mut self, ctx: &egui::Context, esc: bool) -> bool {
        self.poll(ctx);
        if !self.first && !esc {
            self.shortcuts(ctx)
        }
        self.first = false;
        let page = self.page;
        let frame = media::Frame {
            key: match page {
                Page::Browse => "lynx-browse",
                Page::Preview => "lynx-preview",
                Page::Result => "lynx-result",
                _ => "lynx-copy",
            },
            glyph: match page {
                Page::Browse => Glyph::Desktop,
                Page::Preview => Glyph::Eye,
                Page::Result => Glyph::Check,
                _ => Glyph::Copy,
            },
            parent: match page {
                Page::Browse => "This PC",
                Page::Preview => "Archive",
                _ => "File",
            },
            title: match page {
                Page::Browse => "Archives",
                Page::Preview => "Viewer",
                Page::Review => "Copy from archive",
                Page::Copy => "Copying",
                Page::Result => "File results",
            },
            badge: match page {
                Page::Browse => "Archive read only",
                Page::Preview => "Read only",
                Page::Review => "No replacements",
                _ => "Archive unchanged",
            },
            badge_color: TEAL,
            footer: match page {
                Page::Browse => "Preview the current file or copy marked files.",
                Page::Preview => "Preview only · No execution",
                _ => "SHA-256 required",
            },
            height: match page {
                Page::Browse => 505.,
                // Reserve room for the extra load address row and the entire F5 action.
                Page::Preview => 595.,
                _ => 550.,
            },
        };
        let mut leave = false;
        let close = frame.show(ctx, |ui, area| match (page, area) {
            (Page::Browse, Area::Side) => self.source_pane(ui),
            (Page::Browse, Area::Body) => self.destination_pane(ui),
            (Page::Browse, Area::Footer) => {
                if action(ui, Glyph::Copy, "F5 · Copy…", Main, self.lock()) {
                    self.review()
                }
                if action(
                    ui,
                    Glyph::Eye,
                    "F3 · Preview",
                    Secondary,
                    self.source.issue(),
                ) {
                    self.page = Page::Preview
                }
                if ctx.content_rect().width() > 760.
                    && action(ui, Glyph::ArrowUp, "Back to folder", Plain, None)
                {
                    leave = true
                }
            }
            (Page::Preview, Area::Side) => self.sidebar(ui),
            (Page::Preview, Area::Body) => self.preview(ui),
            (Page::Preview, Area::Footer) => {
                media::sub(
                    ui,
                    if self.marks.contains(&true) {
                        format!("{} marked for copying", self.selected().len())
                    } else {
                        "Copy the current file".into()
                    },
                );
                icon(ui, Glyph::Check, BLUE());
            }
            (_, Area::Side) => self.source_info(ui),
            (Page::Review, Area::Body) => self.review_body(ui),
            (Page::Copy, Area::Body) => self.progress(ui),
            (Page::Result, Area::Body) => self.results(ui),
            (_, Area::Footer) => {
                media::sub(ui, "This PC only");
                icon(ui, Glyph::Desktop, TEXT_SOFT());
            }
        });
        if leave {
            return false;
        }
        if esc || close {
            return self.back();
        }
        true
    }
}
