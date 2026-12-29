use super::*;
use monkey_commander_core::job::FileStatus;

#[derive(Default)]
pub(in crate::app) struct History(HashMap<u64, Entry>);

enum Entry {
    // Pin both endpoints while the original F5 job is submitted. No disk
    // access here and no guessing a parent folder from an individual file.
    Candidate(Pair),
    Completed(Pair),
    Reviewed {
        saved: Pair,
        hashes: BTreeMap<String, String>,
    },
}

impl History {
    pub(in crate::app) fn capture(&mut self, task: &Task, targets: &[UltimateTarget]) {
        if let OpSpec::Copy { sources, dest, .. } = &task.spec
            && let [src] = sources.as_slice()
            && let (Ok(from), Ok(to)) = (End::capture(src, targets), End::capture(dest, targets))
        {
            self.0
                .insert(task.id, Entry::Candidate(Pair::new(from, to)));
        }
    }

    pub(super) fn add(&mut self, id: u64, saved: Pair, actual: &Pair, copy: &engine::Copy) {
        // A one-run rename must never change a different saved alias.
        let hashes = if actual.names == saved.names && !saved.names.is_empty() {
            copy.hashes()
        } else {
            BTreeMap::new()
        };
        self.0.insert(id, Entry::Reviewed { saved, hashes });
    }

    pub(super) fn start(&self, id: u64) -> Option<(&Pair, bool)> {
        match self.0.get(&id)? {
            Entry::Completed(p) => Some((p, false)),
            Entry::Reviewed { saved, .. } => Some((saved, true)),
            Entry::Candidate(_) => None,
        }
    }

    pub(in crate::app) fn reviewed(&self, id: u64) -> bool {
        matches!(self.0.get(&id), Some(Entry::Reviewed { .. }))
    }

    pub(in crate::app) fn finish(&mut self, task: &Task) -> Result<(), String> {
        if !matches!(task.state, State::Done(_)) {
            return Ok(());
        }
        match self.0.get_mut(&task.id) {
            Some(Entry::Candidate(p)) => {
                if let Some(pair) = completed(p, task) {
                    self.0.insert(task.id, Entry::Completed(pair));
                }
            }
            Some(Entry::Reviewed { saved, hashes }) if !hashes.is_empty() => {
                let mut next = saved.clone();
                next.record(std::mem::take(hashes));
                if next != *saved {
                    saved::save(&saved::location()?, Some(saved), Some(&next)).map_err(|e| {
                        format!("Copy verified. Could not update saved name checks. {e}")
                    })?;
                    *saved = next;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(in crate::app) fn prune(&mut self, q: &Queue) {
        self.0.retain(|id, _| q.tasks.iter().any(|t| t.id == *id));
    }

    pub(in crate::app) fn row(&self, ui: &mut Ui, t: &Task, ops: &mut Vec<QueueOp>) {
        if !t.is_finished() {
            return;
        }
        let Some((_, reviewed)) = self.start(t.id) else {
            return;
        };
        if reviewed
            && t.results().is_empty()
            && let State::Failed(e) = &t.state
        {
            ui.colored_label(YELLOW, e);
        }
        if small_btn(
            ui,
            if reviewed {
                "Compare again…"
            } else {
                "Save as repeat copy…"
            },
            BLUE(),
        )
        .clicked()
        {
            ops.push(QueueOp::Repeat(Some(t.id)));
        }
    }
}

/// Infer the actual destination root from verified receipts. F5 may have
/// targeted an existing folder or supplied a new folder name. A single file,
/// mixed roots, skipped items or an incomplete job cannot become a template.
pub(super) fn completed(base: &Pair, task: &Task) -> Option<Pair> {
    let OpSpec::Copy { sources, dest, .. } = &task.spec else {
        return None;
    };
    let [root] = sources.as_slice() else {
        return None;
    };
    if !task.verify || !matches!(task.state, State::Done(_)) {
        return None;
    }
    let mut result = base.clone();
    let mut common = None;
    for f in task.results() {
        if !(f.status == FileStatus::Verified || f.folder && f.status == FileStatus::Copied) {
            return None;
        }
        let rel = f.source.strip_prefix(root).ok()?;
        if rel.as_os_str().is_empty() && !f.folder {
            return None;
        }
        let mut p = f.target.clone();
        let mut parts = Vec::new();
        for _ in rel.iter() {
            parts.push(p.file_name()?.to_str()?.to_owned());
            p = parent_of(&p)?;
        }
        if common.get_or_insert_with(|| p.clone()) != &p {
            return None;
        }
        let mut key = String::new();
        for (old, new) in rel.iter().zip(parts.into_iter().rev()) {
            let old = old.to_str()?;
            if !key.is_empty() {
                key.push('/');
            }
            key.push_str(old);
            if old != new
                && result
                    .names
                    .insert(key.clone(), new.clone())
                    .is_some_and(|n| n != new)
            {
                return None;
            }
        }
    }
    let root = common?;
    if root != *dest && parent_of(&root).as_deref() != Some(dest) {
        return None;
    }
    match &mut result.to {
        End::Pc(p) => *p = root,
        End::Ultimate { folder, .. } => *folder = url::split(&root)?.1,
    }
    result.check().ok()?;
    Some(result)
}
