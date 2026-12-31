//! A running background operation: progress, cancellation and the final result.
//! Adapters do the actual work inside [`Job::spawn`] and report through [`Reporter`].

use monkey_commander_domain::{tr, trf};
use monkey_commander_domain::ops::TrashedItem;
use crate::Waker;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

/// A queue entry keeps exact targets, even after a multi-file retry shrinks to one file.
#[derive(Clone, Debug)]
pub struct FileResult {
    pub source: PathBuf,
    pub target: PathBuf,
    pub bytes: u64,
    pub folder: bool,
    pub status: FileStatus,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Waiting, Copying, Staging, Verifying, Copied, Verified, Moved, Skipped,
    Failed, Mismatch, Unconfirmed, SourceKept,
}

impl FileStatus {
    pub fn incomplete(self) -> bool {
        matches!(self, Self::Waiting | Self::Failed | Self::Mismatch | Self::Unconfirmed)
    }

    pub fn active(self) -> bool {
        matches!(self, Self::Copying | Self::Staging | Self::Verifying)
    }
}

#[derive(Clone, Debug)]
pub struct RetryPlan {
    pub files: Vec<FileResult>,
    pub selected: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct NameChange {
    pub parent: PathBuf,
    pub original: String,
    pub suggested: String,
    pub folder: bool,
}

/// A one-shot answer belongs to the worker that built this exact plan.
pub struct NameReview {
    pub changes: Vec<NameChange>,
    pub replacements: Vec<String>,
    pub error: Option<String>,
    answer: Sender<Vec<String>>,
}

impl NameReview {
    pub fn new(changes: Vec<NameChange>, replacements: Vec<String>, error: Option<String>) -> (Self, Receiver<Vec<String>>) {
        let (answer, rx) = mpsc::channel();
        (Self { changes, replacements, error, answer }, rx)
    }
}

pub enum Msg {
    Progress { done: u64, total: u64, current: String },
    Names(NameReview),
    Plan(Vec<FileResult>),
    File(usize, FileStatus, String),
    Recycled(TrashedItem),
    Done(Result<String, String>, Vec<(PathBuf, PathBuf)>),
}

pub struct Job {
    pub name_review: Option<NameReview>,
    #[allow(dead_code)] // the queue shows its own, more detailed titles
    pub title: String,
    pub bytes: bool,
    rx: Receiver<Msg>,
    pub cancel: Arc<AtomicBool>,
    pub done: u64,
    pub total: u64,
    pub current: String,
    pub finished: Option<Result<String, String>>,
    pub files: Vec<FileResult>,
    /// `(from, to)` of the items the job moved, for undo (see [`Reporter::moved`]).
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// Items the worker successfully moved to Trash before completion or interruption.
    pub recycled: Vec<TrashedItem>,
}

impl Job {
    pub fn answer_names(&mut self, replacements: Option<Vec<String>>) {
        let Some(review) = self.name_review.take() else { return };
        if let Some(names) = replacements {
            let _ = review.answer.send(names);
        } else {
            self.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn poll(&mut self) {
        loop {
            match self.rx.try_recv() {
                Ok(Msg::Progress { done, total, current }) => {
                    self.done = done;
                    self.total = total;
                    self.current = current;
                }
                Ok(Msg::Names(review)) => self.name_review = Some(review),
                Ok(Msg::Plan(files)) => self.files = files,
                Ok(Msg::File(index, status, detail)) => {
                    if let Some(file) = self.files.get_mut(index) {
                        file.status = status;
                        file.detail = detail;
                    }
                }
                Ok(Msg::Recycled(item)) => self.recycled.push(item),
                Ok(Msg::Done(r, moved)) => {
                    self.name_review = None;
                    self.finished = Some(r);
                    self.moved = moved;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.finished.is_none() {
                        self.finished = Some(Err(tr!("Операция прервана", "Operation aborted").into()));
                    }
                    break;
                }
            }
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }

    /// Run `f` on its own thread. `bytes` — progress is counted in bytes, not items.
    pub fn spawn<F>(title: String, bytes: bool, waker: Waker, f: F) -> Job
    where
        F: FnOnce(&mut Reporter) -> Result<String, String> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut rep = Reporter {
            interactive_names: false,
            tx,
            waker,
            cancel: cancel.clone(),
            done: 0,
            total: 0,
            current: String::new(),
            last: Instant::now(),
            count_bytes: bytes,
            skipped: 0,
            moved: Vec::new(),
        };
        // shell operations (Recycle Bin, shell extensions such as OneDrive or antivirus
        // hooks) can need far more stack than Rust's 2 MB default for spawned threads
        let spawned = thread::Builder::new().name("monkey-commander-job".into()).stack_size(32 * 1024 * 1024).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut rep)))
                .unwrap_or_else(|e| Err(trf!("Внутренняя ошибка: {}", "Internal error: {}", panic_text(&e))));
            let moved = std::mem::take(&mut rep.moved);
            let _ = rep.tx.send(Msg::Done(r, moved));
            rep.waker.wake();
        });
        if let Err(e) = spawned {
            let (tx2, rx2) = mpsc::channel();
            let _ = tx2.send(Msg::Done(Err(trf!("Не удалось запустить операцию: {e}", "Failed to start the operation: {e}")), Vec::new()));
            return Job { title, bytes, rx: rx2, cancel, done: 0, total: 0, current: String::new(), finished: None, moved: Vec::new(), recycled: Vec::new(), files: Vec::new(), name_review: None };
        }
        Job { title, bytes, rx, cancel, done: 0, total: 0, current: String::new(), finished: None, moved: Vec::new(), recycled: Vec::new(), files: Vec::new(), name_review: None }
    }
}

/// The worker side of a [`Job`].
pub struct Reporter {
    interactive_names: bool,
    tx: Sender<Msg>,
    waker: Waker,
    pub cancel: Arc<AtomicBool>,
    pub done: u64,
    pub total: u64,
    pub current: String,
    last: Instant,
    pub count_bytes: bool,
    pub skipped: usize,
    /// `(from, to)` of every item moved so far; sent back even if the job fails or is
    /// cancelled, so a partial move can still be undone.
    pub moved: Vec<(PathBuf, PathBuf)>,
}

impl Reporter {
    pub fn enable_name_review(&mut self) {
        self.interactive_names = true;
    }

    /// Only the interactive queue can wait for edits. Other callers fail before
    /// publication instead of accepting a suggestion or hanging unattended.
    pub fn review_names(&self, changes: Vec<NameChange>, replacements: Vec<String>, error: Option<String>) -> Result<Vec<String>, String> {
        if !self.interactive_names {
            let change = changes.first().ok_or("Empty name review")?;
            return Err(trf!("Проверьте имя для Ultimate: «{}» → «{}».",
                "Review this Ultimate name before copying: “{}” → “{}”.", change.original, change.suggested));
        }
        let cancelled = || tr!("Отменено", "Cancelled").to_owned();
        let (review, rx) = NameReview::new(changes, replacements, error);
        self.tx.send(Msg::Names(review)).map_err(|_| cancelled())?;
        self.waker.wake();
        loop {
            self.check().map_err(|_| cancelled())?;
            match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(names) => return Ok(names),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(cancelled()),
            }
        }
    }

    pub fn plan(&self, files: Vec<FileResult>) {
        let _ = self.tx.send(Msg::Plan(files));
        self.waker.wake();
    }

    pub fn file(&self, index: usize, status: FileStatus, detail: impl Into<String>) {
        let _ = self.tx.send(Msg::File(index, status, detail.into()));
    }

    /// Record each successful move immediately so partial batches can be undone.
    pub fn recycled(&self, item: TrashedItem) {
        let _ = self.tx.send(Msg::Recycled(item));
    }

    /// Send progress to the UI, at most every ~50 ms unless `force`.
    pub fn tick(&mut self, force: bool) {
        if force || self.last.elapsed().as_millis() > 50 {
            let _ = self.tx.send(Msg::Progress { done: self.done, total: self.total, current: self.current.clone() });
            self.waker.wake();
            self.last = Instant::now();
        }
    }

    /// `Err(Interrupted)` once the user cancelled the job.
    pub fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(io::ErrorKind::Interrupted, tr!("Отменено", "Cancelled")))
        } else {
            Ok(())
        }
    }
}

pub fn panic_text(e: &Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| e.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| tr!("неизвестная ошибка", "unknown error").into())
}
