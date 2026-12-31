//! Queue of background operations. Tasks run one at a time in the order they were
//! added; pending tasks can be reordered or removed, failed ones retried.
//!
//! To add a new kind of operation: add a variant to `OpSpec`, give it a title and
//! an arm in the `FileOps` adapter that runs it — the queue and its UI need no changes.

use crate::job::{FileResult, FileStatus, Job, Reporter, RetryPlan};
use std::sync::Arc;
use crate::ports::FileOps;
use crate::Waker;
pub use monkey_commander_domain::{OpKind, OpSpec};
use monkey_commander_domain::ops::TrashedItem;
use std::sync::atomic::Ordering;

pub enum State {
    Pending,
    Running(Job),
    Done(String),
    Failed(String),
    Cancelled,
}

type VerifiedCopy = dyn Fn(Option<RetryPlan>, &mut Reporter) -> Result<String, String> + Send + Sync;

pub struct Task {
    pub id: u64,
    pub spec: OpSpec,
    pub title: String,
    pub state: State,
    pub verify: bool,
    pub files: Vec<FileResult>,
    retry: Option<Vec<usize>>,
    verified_copy: Option<Arc<VerifiedCopy>>,
    /// A storage snapshot or restore must be reviewed again after interruption.
    pub review_required: bool,
}

impl Task {
    pub fn results(&self) -> &[FileResult] {
        if !matches!(self.spec, OpSpec::Copy { .. } | OpSpec::Move { .. }) { return &[]; }
        match &self.state {
            State::Running(job) if !job.files.is_empty() => &job.files,
            _ => &self.files,
        }
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.state, State::Done(_) | State::Failed(_) | State::Cancelled)
    }
}

/// A task that finished during the last `poll`.
pub struct Finished {
    pub id: u64,
    pub spec: OpSpec,
    pub result: Result<String, String>,
    pub cancelled: bool,
    /// `(from, to)` of the items a move put elsewhere (empty for other operations).
    pub moved: Vec<(std::path::PathBuf, std::path::PathBuf)>,
    pub recycled: Vec<TrashedItem>,
}

#[derive(Default)]
pub struct Queue {
    pub tasks: Vec<Task>,
    pub paused: bool,
    next_id: u64,
}

impl Queue {
    pub fn push(&mut self, spec: OpSpec) -> u64 {
        self.push_transfer(spec, true)
    }

    pub fn push_transfer(&mut self, spec: OpSpec, verify: bool) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let title = spec.title();
        self.tasks.push(Task { id, spec, title, state: State::Pending, verify, files: Vec::new(), retry: None, verified_copy: None, review_required: false });
        id
    }

    /// Keep the reviewed file mapping and verification receipts on the same job
    /// across cancellation and retries, even for sources outside the filesystem.
    pub fn push_verified_copy(
        &mut self,
        spec: OpSpec,
        title: String,
        copy: impl Fn(Option<RetryPlan>, &mut Reporter) -> Result<String, String> + Send + Sync + 'static,
    ) -> u64 {
        assert!(matches!(spec, OpSpec::Copy { overwrite: false, .. }));
        let id = self.push_transfer(spec, true);
        let task = self.tasks.last_mut().unwrap();
        task.title = title;
        task.verified_copy = Some(Arc::new(copy));
        id
    }

    /// A point-in-time plan may include permission to replace files. Never
    /// replay that permission using generic copy retry.
    pub fn push_reviewed_copy(
        &mut self,
        spec: OpSpec,
        title: String,
        run: impl Fn(&mut Reporter) -> Result<String, String> + Send + Sync + 'static,
    ) -> u64 {
        let id = self.push_verified_copy(spec, title, move |_, rep| run(rep));
        self.tasks.last_mut().unwrap().review_required = true;
        id
    }

    pub fn running(&self) -> Option<&Task> {
        self.tasks.iter().find(|t| matches!(t.state, State::Running(_)))
    }

    pub fn pending_count(&self) -> usize {
        self.tasks.iter().filter(|t| matches!(t.state, State::Pending)).count()
    }

    /// Something is running or waiting to run.
    pub fn is_active(&self) -> bool {
        self.tasks.iter().any(|t| matches!(t.state, State::Pending | State::Running(_)))
    }

    pub fn has_finished(&self) -> bool {
        self.tasks.iter().any(Task::is_finished)
    }

    /// Collect progress, finish the running task and start the next pending one.
    pub fn poll(&mut self, ops: &dyn FileOps, waker: &Waker) -> Vec<Finished> {
        let mut out = Vec::new();
        for t in &mut self.tasks {
            let State::Running(job) = &mut t.state else { continue };
            job.poll();
            let Some(res) = job.finished.take() else { continue };
            // A remote D64 write can return a recovery path after the user pressed
            // Cancel. Keep that error in the queue when publication has begun.
            let remote_disk = matches!(&t.spec, OpSpec::ImportDiskImage { dest, .. }
                if monkey_commander_domain::remote::is_d64_view(dest) || monkey_commander_domain::paths::tapecart_parts(dest).is_some());
            if !job.files.is_empty() && matches!(t.spec, OpSpec::Copy { .. } | OpSpec::Move { .. }) {
                t.files = std::mem::take(&mut job.files);
                for f in t.files.iter_mut().filter(|f| f.status.active()) {
                    f.status = FileStatus::Unconfirmed;
                    f.detail = res.as_ref().err().cloned().unwrap_or_default();
                }
            }
            let cancelled = job.cancel.load(Ordering::Relaxed) && res.as_ref().is_err_and(|e|
                (!remote_disk && t.files.is_empty()) || e == monkey_commander_domain::tr!("Отменено", "Cancelled"));
            let moved = std::mem::take(&mut job.moved);
            let recycled = std::mem::take(&mut job.recycled);
            t.state = match (&res, cancelled) {
                (_, true) => State::Cancelled,
                (Ok(_), _) if t.files.iter().any(|f| f.status.incomplete()) => State::Failed(monkey_commander_domain::tr!("Остались незавершённые файлы", "Some files are still incomplete").into()),
                (Ok(m), _) => State::Done(m.clone()),
                (Err(e), _) => State::Failed(e.clone()),
            };
            out.push(Finished { id: t.id, spec: t.spec.clone(), result: res, cancelled, moved, recycled });
        }
        if !self.paused && self.running().is_none() {
            if let Some(t) = self.tasks.iter_mut().find(|t| matches!(t.state, State::Pending)) {
                let job = if matches!(t.spec, OpSpec::Copy { .. } | OpSpec::Move { .. }) {
                    let plan = t.retry.take().map(|selected| RetryPlan { files: t.files.clone(), selected });
                    if let Some(copy) = t.verified_copy.clone() {
                        if t.review_required { t.verified_copy = None; }
                        Job::spawn(t.title.clone(), true, waker.clone(), move |rep| copy(plan, rep))
                    } else {
                        ops.start_transfer(&t.spec, waker.clone(), t.verify, plan)
                    }
                } else {
                    ops.start(&t.spec, waker.clone())
                };
                t.state = State::Running(job);
            }
        }
        out
    }

    /// Cancel a running task, or drop a pending one.
    pub fn cancel(&mut self, id: u64) {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) else { return };
        match &t.state {
            State::Running(job) => job.cancel.store(true, Ordering::Relaxed),
            State::Pending => {
                if t.review_required { t.verified_copy = None; }
                t.state = State::Cancelled;
            }
            _ => {}
        }
    }

    pub fn cancel_all(&mut self) {
        let ids: Vec<u64> = self.tasks.iter().map(|t| t.id).collect();
        for id in ids {
            self.cancel(id);
        }
    }

    /// Put a failed or cancelled task back at the end of the queue.
    pub fn retry(&mut self, id: u64) {
        let Some(i) = self.tasks.iter().position(|t| t.id == id) else { return };
        if !self.tasks[i].review_required && self.tasks[i].files.is_empty() && matches!(self.tasks[i].state, State::Failed(_) | State::Cancelled) {
            let mut t = self.tasks.remove(i);
            t.state = State::Pending;
            self.tasks.push(t);
        }
    }

    /// Never submit completed or deliberately skipped entries, even with stale UI input.
    pub fn retry_files(&mut self, id: u64, mut selected: Vec<usize>) {
        let Some(i) = self.tasks.iter().position(|t| t.id == id && t.is_finished() && !t.review_required) else { return };
        let files = &self.tasks[i].files;
        selected.retain(|&j| files.get(j).is_some_and(|f| f.status.incomplete()));
        selected.sort_unstable();
        selected.dedup();
        if selected.is_empty() { return; }
        let mut t = self.tasks.remove(i);
        t.retry = Some(selected);
        t.state = State::Pending;
        self.tasks.push(t);
    }

    pub fn remove(&mut self, id: u64) {
        self.tasks.retain(|t| t.id != id || !t.is_finished());
    }

    /// Swap a pending task with the neighbouring pending task (`up` = run earlier).
    pub fn shift(&mut self, id: u64, up: bool) {
        let pending: Vec<usize> =
            self.tasks.iter().enumerate().filter(|(_, t)| matches!(t.state, State::Pending)).map(|(i, _)| i).collect();
        let Some(k) = pending.iter().position(|&i| self.tasks[i].id == id) else { return };
        let other = if up { k.checked_sub(1) } else { Some(k + 1) };
        if let Some(&j) = other.and_then(|o| pending.get(o)) {
            self.tasks.swap(pending[k], j);
        }
    }

    pub fn clear_finished(&mut self) {
        self.tasks.retain(|t| !t.is_finished());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeOps;
    use std::path::PathBuf;

    fn wait(q: &mut Queue, ops: &FakeOps) -> Vec<Finished> {
        let mut all = Vec::new();
        for _ in 0..500 {
            all.extend(q.poll(ops, &Waker::noop()));
            if !q.is_active() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        all
    }

    #[test]
    fn partial_trash_only_restores_items_confirmed_by_the_worker() {
        let mut q = Queue::default();
        q.push(OpSpec::Recycle { sources: vec!["/d/moved".into(), "/d/missing".into()] });
        q.tasks[0].state = State::Running(Job::spawn(String::new(), false, Waker::noop(), |rep| {
            rep.recycled(TrashedItem {
                original: "/d/moved".into(),
                #[cfg(target_os = "linux")]
                device: 4,
                #[cfg(target_os = "linux")]
                inode: 42,
            });
            Err("second item missing".into())
        }));
        let mut done = wait(&mut q, &FakeOps { started: Default::default() });
        let finished = done.pop().unwrap();
        assert!(finished.result.is_err());
        assert_eq!(finished.recycled.len(), 1);
        #[cfg(target_os = "linux")]
        assert_eq!((finished.recycled[0].device, finished.recycled[0].inode), (4, 42));
        let restore = OpSpec::Restore { items: finished.recycled };
        assert_eq!(restore.paths(), vec![std::path::Path::new("/d/moved")]);
        assert!(restore.touched_dirs().contains(&PathBuf::from("/d")));
        assert!(restore.title().contains("moved"));
    }

    #[test]
    fn snapshot_approval_cannot_be_replayed_by_either_retry_button() {
        let mut q = Queue::default();
        let spec = OpSpec::Copy { sources: vec!["save".into()], dest: "/new".into(), overwrite: false };
        let id = q.push_reviewed_copy(spec, "restore".into(), |_| panic!("Do not replay"));
        q.cancel(id);
        q.retry(id);
        assert!(matches!(q.tasks[0].state, State::Cancelled));
        q.tasks[0].files.push(FileResult { source:"save".into(),target:"new".into(),bytes:12,folder:false,
            status:FileStatus::Failed,detail:String::new() });
        q.retry_files(id, vec![0]);
        assert!(!q.is_active());
    }

    #[test]
    fn verified_copy_uses_its_pinned_plan_for_retries() {
        let ops = FakeOps { started: Default::default() };
        let mut q = Queue::default();
        let spec = OpSpec::Copy { sources: vec!["a".into()], dest: "/new".into(), overwrite: false };
        let id = q.push_verified_copy(spec, "edition".into(), |retry, rep| {
            if let Some(plan) = retry {
                assert_eq!(plan.selected, vec![0]);
                assert_eq!(plan.files[0].target, PathBuf::from("/new/renamed"));
                rep.plan(plan.files);
                rep.file(0, FileStatus::Verified, "");
                Ok("checked".into())
            } else {
                rep.plan(vec![FileResult { source: "a".into(), target: "/new/renamed".into(), bytes: 100,
                    folder: false, status: FileStatus::Unconfirmed, detail: String::new() }]);
                Err("interrupted".into())
            }
        });
        q.paused = true;
        assert!(q.poll(&ops, &Waker::noop()).is_empty());
        assert_eq!(q.pending_count(), 1);
        q.paused = false;
        assert!(wait(&mut q, &ops)[0].result.is_err());
        q.retry_files(id, vec![0]);
        assert!(wait(&mut q, &ops)[0].result.is_ok());
        assert!(q.tasks[0].verify);
        assert_eq!(q.tasks[0].results()[0].status, FileStatus::Verified);
        assert!(matches!(q.tasks[0].state, State::Done(_)));
    }

    #[test]
    fn runs_tasks_in_order() {
        let ops = FakeOps { started: Default::default() };
        let mut q = Queue::default();
        let zip = PathBuf::from("/d/a.zip");
        q.push(OpSpec::Pack { encryption: None, format: monkey_commander_domain::ops::ArchiveFormat::Zip, sources: vec![PathBuf::from("/d/src")], dest: zip.clone() });
        q.push(OpSpec::Unzip { archive: zip.clone(), dest: PathBuf::from("/d/out"), overwrite: false });
        q.push(OpSpec::Delete { sources: vec![] });
        let done = wait(&mut q, &ops);

        assert_eq!(done.len(), 3, "all tasks finish");
        assert!(done[0].result.is_ok() && done[1].result.is_ok());
        assert!(done[2].result.is_err());
        assert!(matches!(q.tasks[2].state, State::Failed(_)));
        let started = ops.started.lock().unwrap();
        assert!(started[0].starts_with("Архивация") && started[1].starts_with("Распаковка"));
    }

    #[test]
    fn cancelling_an_ultimate_import_preserves_a_reported_recovery_error() {
        let mut q = Queue { paused: true, ..Default::default() };
        q.push(OpSpec::ImportDiskImage { sources: Vec::new(), dest: "d64+ftp://user@host/spare.d64".into(), overwrite: false });
        let error = "Kept the previous image at /SD/recovery/original.bak";
        q.tasks[0].state = State::Running(Job::spawn(String::new(), false, Waker::noop(), move |_| Err(error.into())));
        q.cancel(q.tasks[0].id);
        let finished = wait(&mut q, &FakeOps { started: Default::default() });
        assert!(!finished[0].cancelled);
        assert!(matches!(&q.tasks[0].state, State::Failed(message) if message == error));
    }

    #[test]
    fn reorder_and_cancel_pending() {
        let mut q = Queue { paused: true, ..Default::default() };
        let a = q.push(OpSpec::Delete { sources: vec![] });
        let b = q.push(OpSpec::Delete { sources: vec![] });
        q.shift(b, true);
        assert_eq!(q.tasks[0].id, b);
        q.cancel(a);
        assert!(matches!(q.tasks[1].state, State::Cancelled));
        q.retry(a);
        assert!(matches!(q.tasks.last().unwrap().state, State::Pending));
    }
}
