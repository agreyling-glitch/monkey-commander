//! The queue runs this frozen plan, never a newly resolved F5 operation.
use super::{Copy, Digests, Pair, Row, cancelled, join, parts};
use crate::{ftp, xfer::transfer};
use monkey_commander_core::job::{FileResult, FileStatus, Reporter};
use std::{collections::BTreeSet, sync::atomic::AtomicBool};

impl Copy {
    pub fn run(&self, rep: &mut Reporter) -> Result<String, String> {
        let pair = &self.review.pair;
        let files: Vec<_> = self
            .selected
            .iter()
            .map(|(i, _)| {
                let row = &self.review.rows[*i];
                FileResult {
                    source: pair.source.path(&row.source),
                    target: pair.target.path(&row.target),
                    bytes: row.bytes,
                    folder: false,
                    status: FileStatus::Waiting,
                    detail: String::new(),
                }
            })
            .collect();
        rep.total = files
            .iter()
            .try_fold(0_u64, |sum, file| sum.checked_add(file.bytes))
            .ok_or("The selection is too large.")?;
        rep.count_bytes = true;
        rep.plan(files);
        let cancel = rep.cancel.clone();
        rep.current = "Checking the reviewed folders".into();
        rep.tick(true);
        // Refuse a stale selection before creating even the first directory.
        pair.target.probe(true)?;
        pair.check_trees(
            &cancel,
            &mut |_, path| {
                rep.current = format!("Checking · {path}");
                rep.tick(false);
            },
            &mut None,
        )?;
        for (index, (i, sums)) in self.selected.iter().enumerate() {
            let row = &self.review.rows[*i];
            rep.current = format!("Rechecking · {}", row.source);
            rep.tick(false);
            if let Err(e) = pair.preflight(row, sums, &cancel) {
                rep.file(index, FileStatus::Failed, &e);
                return Err(e);
            }
        }
        let mut created = BTreeSet::new();
        for (index, (i, sums)) in self.selected.iter().enumerate() {
            cancelled(&cancel)?;
            let row = &self.review.rows[*i];
            let mut failure = FileStatus::Failed;
            if let Err(e) = pair
                .ensure_parent(row, sums, &mut created, &cancel)
                .and_then(|()| pair.publish(row, sums, index, rep, &mut failure))
            {
                let message = format!("{}: {e}", row.target);
                rep.file(index, failure, &message);
                return Err(message);
            }
            rep.file(
                index,
                FileStatus::Verified,
                "SHA-256 verified after copying.",
            );
        }
        Ok(format!(
            "Copied and verified {} file(s).",
            self.selected.len()
        ))
    }
}

impl Pair {
    fn preflight(&self, row: &Row, sums: &Digests, cancel: &AtomicBool) -> Result<(), String> {
        cancelled(cancel)?;
        self.target.permit(&row.target, sums.original.is_some())?;
        if self.digests(row, cancel)? != *sums {
            return Err(format!(
                "The source or destination changed for {}. Compare again.",
                row.source
            ));
        }
        Ok(())
    }

    fn check_file_pair(&self, row: &Row) -> Result<(), String> {
        if self.source.current(&row.source)?.as_ref() != self.left.get(&row.source)
            || self.target.current(&row.target)?.as_ref() != self.right.get(&row.target)
        {
            return Err("The source or destination changed. Compare again.".into());
        }
        Ok(())
    }

    fn ensure_parent(
        &self,
        row: &Row,
        sums: &Digests,
        created: &mut BTreeSet<String>,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        self.source.check()?;
        self.target.permit(&row.target, sums.original.is_some())?;
        let mut path = String::new();
        for leaf in parts(&row.target).0.split('/').filter(|s| !s.is_empty()) {
            cancelled(cancel)?;
            path = join(&path, leaf);
            let current = self.target.current(&path)?;
            if self.right.contains_key(&path) || created.contains(&path) {
                if !current.is_some_and(|m| m.folder) {
                    return Err(format!("The folder {path} changed. Compare again."));
                }
            } else {
                if current.is_some() {
                    return Err(format!("{path} appeared after review. Compare again."));
                }
                self.target.probe(true)?;
                cancelled(cancel)?;
                self.target.mkdir(&path)?;
                created.insert(path.clone());
            }
        }
        self.check_file_pair(row)
    }

    fn publish(
        &self,
        row: &Row,
        sums: &Digests,
        index: usize,
        rep: &mut Reporter,
        failure: &mut FileStatus,
    ) -> Result<(), String> {
        let src = self.source.location(&row.source)?;
        let dst = self.target.location(&row.target)?;
        let cancel = rep.cancel.clone();
        let guard = |publishing| {
            cancelled(&cancel)?;
            self.source.check()?;
            self.target.permit(&row.target, sums.original.is_some())?;
            if publishing {
                self.source.probe(false)?;
                self.target.probe(true)?;
                self.check_file_pair(row)?;
                // FTP staging separately checks the original under its reserved
                // workspace. For PC replacements verify it again at publication.
                if self.target.id().is_none()
                    && let Some(original) = &sums.original
                {
                    let old = &self.right[&row.target];
                    if self.target.hash(&row.target, old.bytes, &cancel)? != *original {
                        return Err("The original changed during staging. Compare again.".into());
                    }
                }
            }
            Ok(())
        };
        rep.current = format!("Copying · {}", row.source);
        rep.file(
            index,
            if sums.original.is_some() {
                FileStatus::Staging
            } else {
                FileStatus::Copying
            },
            "",
        );
        rep.tick(true);
        // Same digest-bound staging used by verified restores. No fallback
        // to an unverified copy or an overwrite outside this exact selection.
        let result = transfer::copy_content(
            transfer::Input::File(&src, row.bytes),
            &dst,
            transfer::Policy::Restore {
                original: sums.original.as_deref(),
                expected: &sums.source,
                check: &guard,
            },
            index,
            rep,
            &mut String::new(),
        );
        if let Err(e) = result {
            if ftp::publication_uncertain(&e) {
                *failure = FileStatus::Unconfirmed;
            } else if e
                .get_ref()
                .is_some_and(|inner| inner.is::<transfer::Mismatch>())
            {
                *failure = FileStatus::Mismatch;
            }
            return Err(e.to_string());
        }
        // After rename, finish the current file's final read-back even if the
        // user cancels. The next file will never start in that case.
        *failure = FileStatus::Unconfirmed;
        if self
            .target
            .hash(&row.target, row.bytes, &AtomicBool::new(false))?
            != sums.source
        {
            return Err(
                "Final SHA-256 check failed. Review the destination before continuing.".into(),
            );
        }
        Ok(())
    }
}
