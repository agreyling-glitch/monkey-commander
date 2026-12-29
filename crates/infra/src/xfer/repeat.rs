//! One-way repeat copies. A saved pair is only a comparison recipe. A queue
//! item additionally needs a reviewed selection and frozen content hashes.
mod endpoint;
mod publish;
#[cfg(test)]
mod tests;

use super::{Loc, filenames};
use endpoint::{Endpoint, Tree, invalid_name};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Default)]
pub struct Options {
    pub skip_tmp: bool,
    pub skip_txt: bool,
    /// Original slash-separated relative path -> approved destination leaf.
    pub names: BTreeMap<String, String>,
    /// SHA-256 of the last confirmed destination for this pair and mapping.
    pub approved: BTreeMap<String, String>,
}

impl Options {
    fn excludes(&self, name: &str) -> bool {
        let Some((_, ext)) = name.rsplit_once('.') else {
            return false;
        };
        self.skip_tmp && ext.eq_ignore_ascii_case("tmp")
            || self.skip_txt && ext.eq_ignore_ascii_case("txt")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    New,
    Different,
    Tentative,
    Identical,
    TargetOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub source: String,
    pub target: String,
    pub bytes: u64,
    pub status: Status,
}

#[derive(Clone, Debug)]
pub struct Issue {
    pub source: String,
    pub suggested: String,
    pub reason: String,
    pub folder: bool,
}

#[derive(Clone)]
pub struct Plan {
    pub rows: Vec<Row>,
    pub issues: Vec<Issue>,
    pub excluded: usize,
    review: Arc<Review>,
}

struct Pair {
    source: Endpoint,
    target: Endpoint,
    options: Options,
    left: Tree,
    right: Tree,
}

struct Review {
    pair: Pair,
    rows: Vec<Row>,
    blocked: bool,
    hashes: BTreeMap<String, Digests>,
}

#[derive(Clone, PartialEq, Eq)]
struct Digests {
    source: String,
    original: Option<String>,
}

#[derive(Clone)]
pub struct Copy {
    review: Arc<Review>,
    selected: Vec<(usize, Digests)>,
}

fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else if name.is_empty() {
        dir.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

fn parts(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

pub fn compare(
    source: PathBuf,
    source_id: Option<String>,
    target: PathBuf,
    target_id: Option<String>,
    options: Options,
    hashes: bool,
    cancel: &AtomicBool,
) -> Result<Plan, String> {
    compare_with_progress(
        source,
        source_id,
        target,
        target_id,
        options,
        hashes,
        cancel,
        &mut |_, _| {},
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compare_with_progress(
    source: PathBuf,
    source_id: Option<String>,
    target: PathBuf,
    target_id: Option<String>,
    options: Options,
    hashes: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, &str),
) -> Result<Plan, String> {
    compare_with_location(
        source, source_id, target, target_id, options, hashes, cancel, progress, &mut None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compare_with_location(
    source: PathBuf,
    source_id: Option<String>,
    target: PathBuf,
    target_id: Option<String>,
    options: Options,
    hashes: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, &str),
    problem: &mut Option<PathBuf>,
) -> Result<Plan, String> {
    *problem = None;
    cancelled(cancel)?;
    let source = Endpoint::new(source, source_id)?;
    let target = Endpoint::new(target, target_id)?;
    if source.id() == target.id() {
        return Err(
            "Choose a PC and a verified Ultimate, or two different verified Ultimates.".into(),
        );
    }
    let (pair, excluded) = Pair::scan(source, target, options, cancel, progress, problem)?;
    pair.plan(excluded, hashes, cancel, progress)
}

impl Pair {
    fn scan(
        source: Endpoint,
        target: Endpoint,
        options: Options,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, &str),
        problem: &mut Option<PathBuf>,
    ) -> Result<(Self, usize), String> {
        let (left, excluded) = source.scan(&options, cancel, progress, problem)?;
        // Keep excluded target names in the inventory. They still occupy space
        // in the namespace and must never be mistaken for absent files.
        let (right, _) = target.scan(
            &Options::default(),
            cancel,
            &mut |n, path| progress(left.len() + n, path),
            problem,
        )?;
        Ok((
            Self {
                source,
                target,
                options,
                left,
                right,
            },
            excluded,
        ))
    }

    fn check_trees(
        &self,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, &str),
        problem: &mut Option<PathBuf>,
    ) -> Result<(), String> {
        let (left, _) = self.source.scan(&self.options, cancel, progress, problem)?;
        let (right, _) = self.target.scan(
            &Options::default(),
            cancel,
            &mut |n, path| progress(left.len() + n, path),
            problem,
        )?;
        for (prior, fresh, side) in [
            (&self.left, &left, "source"),
            (&self.right, &right, "destination"),
        ] {
            if let Some(path) = prior
                .keys()
                .chain(fresh.keys())
                .find(|p| prior.get(*p) != fresh.get(*p))
            {
                return Err(format!(
                    "The {side} changed at {path}. Compare again before copying."
                ));
            }
        }
        Ok(())
    }

    fn digests(&self, row: &Row, cancel: &AtomicBool) -> Result<Digests, String> {
        let source = self.source.hash(&row.source, row.bytes, cancel)?;
        let original = self
            .right
            .get(&row.target)
            .map(|meta| self.target.hash(&row.target, meta.bytes, cancel))
            .transpose()?;
        Ok(Digests { source, original })
    }

    fn plan(
        self,
        excluded: usize,
        hashes: bool,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, &str),
    ) -> Result<Plan, String> {
        let mut rows = Vec::new();
        let mut issues = Vec::new();
        let mut digests = BTreeMap::new();
        let mut mapped = BTreeMap::new();
        let mut claimed = BTreeMap::new();
        let mut proposed = BTreeSet::new();
        let existing: BTreeMap<_, _> = self.right.keys().map(|p| (p.to_uppercase(), p)).collect();
        // Reserve original names first, even ones sorting after their proposed
        // alias. A saved mapping must never hide a new source file or folder.
        let ordinary: BTreeMap<_, _> = self
            .left
            .keys()
            .filter(|p| !self.options.names.contains_key(*p))
            .map(|p| (p.to_uppercase(), p))
            .collect();
        let ultimate = self.target.id().is_some();
        // BTree order guarantees parents have a destination before descendants.
        for (i, (source, meta)) in self.left.iter().enumerate() {
            cancelled(cancel)?;
            let (parent, name) = parts(source);
            let dir = if parent.is_empty() {
                ""
            } else if let Some(s) = mapped.get(parent) {
                String::as_str(s)
            } else {
                continue;
            };
            let alias = self.options.names.get(source);
            let leaf = alias.map(String::as_str).unwrap_or(name);
            let path = join(dir, leaf);
            let key = path.to_uppercase();
            let target = existing.get(&key).copied().unwrap_or(&path);
            let before = self.right.get(target);
            let mut issue = |reason: String| {
                let initial = if !meta.folder && self.options.excludes(leaf) {
                    name
                } else {
                    leaf
                };
                let suggested = suggest(initial, meta.folder, |candidate| {
                    let key = join(dir, candidate).to_uppercase();
                    !existing.contains_key(&key)
                        && !claimed.contains_key(&key)
                        && !proposed.contains(&key)
                        && !ordinary.contains_key(&join(parent, candidate).to_uppercase())
                });
                proposed.insert(join(dir, &suggested).to_uppercase());
                Issue {
                    source: source.clone(),
                    folder: meta.folder,
                    reason,
                    suggested,
                }
            };
            if invalid_name(leaf) || ultimate && filenames::validate(leaf).is_err() {
                issues.push(issue(format!(
                    "Choose a compatible destination name for {source}."
                )));
                continue;
            }
            if alias.is_some()
                && let Some(other) = ordinary.get(&join(parent, leaf).to_uppercase())
            {
                issues.push(issue(format!(
                    "{other} already uses {path}. Choose another name."
                )));
                continue;
            }
            if let Some(other) = claimed.get(&key) {
                issues.push(issue(format!(
                    "{other} also maps to {path}. Choose another name."
                )));
                continue;
            }
            if before.is_some_and(|m| m.folder != meta.folder) {
                issues.push(issue(format!("A file and a folder cannot share {target}.")));
                continue;
            }
            if !meta.folder && self.options.excludes(leaf) {
                issues.push(issue(format!(
                    "{path} matches an exclusion. Choose another name."
                )));
                continue;
            }
            if meta.folder {
                mapped.insert(source.clone(), target.clone());
            } else {
                let mut row = Row {
                    source: source.clone(),
                    target: target.clone(),
                    bytes: meta.bytes,
                    status: Status::New,
                };
                if let Some(old) = before {
                    // A remembered name is not permission to replace a new occupant.
                    // Even metadata-only comparisons validate existing aliases.
                    let renamed =
                        alias.is_some() || parent != dir && !parent.eq_ignore_ascii_case(dir);
                    if hashes || renamed {
                        progress(i + 1, source);
                        let sums = self.digests(&row, cancel)?;
                        row.status = if sums.original.as_ref() == Some(&sums.source) {
                            Status::Identical
                        } else if renamed
                            && self.options.approved.get(source) != sums.original.as_ref()
                        {
                            issues.push(issue(format!(
                                "{target} now contains a different file. Choose a free name."
                            )));
                            continue;
                        } else {
                            Status::Different
                        };
                        digests.insert(source.clone(), sums);
                    } else if meta.bytes == old.bytes
                        && meta.modified.is_some()
                        && meta.modified == old.modified
                    {
                        row.status = Status::Tentative;
                    } else {
                        row.status = Status::Different;
                    }
                }
                rows.push(row);
            }
            claimed.insert(key, source.clone());
        }
        for (name, meta) in &self.right {
            if !meta.folder
                && !claimed.contains_key(&name.to_uppercase())
                && !self.options.excludes(name)
            {
                rows.push(Row {
                    source: String::new(),
                    target: name.clone(),
                    bytes: meta.bytes,
                    status: Status::TargetOnly,
                });
            }
        }
        self.source.check()?;
        self.target.check()?;
        cancelled(cancel)?;
        let review = Arc::new(Review {
            pair: self,
            rows: rows.clone(),
            blocked: !issues.is_empty(),
            hashes: digests,
        });
        Ok(Plan {
            rows,
            issues,
            excluded,
            review,
        })
    }
}

fn suggest(leaf: &str, folder: bool, free: impl Fn(&str) -> bool) -> String {
    let base = filenames::suggestion(leaf).unwrap_or_else(|| leaf.to_owned());
    if free(&base) {
        return base;
    }
    let (stem, ext) = monkey_commander_domain::rename::split_name(&base, folder);
    for n in 2..=1000 {
        let suffix = if ext.is_empty() {
            format!(" {n}")
        } else {
            format!(" {n}.{ext}")
        };
        if suffix.len() >= 255 {
            break;
        }
        let candidate = format!("{}{suffix}", &stem[..stem.len().min(255 - suffix.len())]);
        if free(&candidate) {
            return candidate;
        }
    }
    String::new()
}

impl Plan {
    /// Also reserve excluded files and folders in the destination name editor.
    pub fn destination_names(&self) -> impl Iterator<Item = &str> {
        self.review.pair.right.keys().map(String::as_str)
    }

    pub fn source_folder(&self, source: &str) -> bool {
        self.review.pair.left.get(source).is_some_and(|m| m.folder)
    }

    /// Only confirmed equal content can establish ownership of an existing alias.
    pub fn hashes(&self) -> BTreeMap<String, String> {
        self.review
            .hashes
            .iter()
            .filter(|(_, h)| h.original.as_ref() == Some(&h.source))
            .map(|(s, h)| (s.clone(), h.source.clone()))
            .collect()
    }

    pub fn prepare(&self, selected: &[usize], cancel: &AtomicBool) -> Result<Copy, String> {
        self.prepare_with_progress(selected, cancel, &mut |_, _| {})
    }

    pub fn prepare_with_progress(
        &self,
        selected: &[usize],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, &str),
    ) -> Result<Copy, String> {
        self.prepare_with_location(selected, cancel, progress, &mut None)
    }

    pub fn prepare_with_location(
        &self,
        selected: &[usize],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, &str),
        problem: &mut Option<PathBuf>,
    ) -> Result<Copy, String> {
        *problem = None;
        let review = &self.review;
        if review.blocked || !self.issues.is_empty() || review.rows != self.rows {
            return Err("Resolve destination names and compare again before copying.".into());
        }
        if selected.is_empty() {
            return Err("Select new or different files to copy.".into());
        }
        let pair = &review.pair;
        let mut seen = BTreeSet::new();
        for &index in selected {
            cancelled(cancel)?;
            let row = review
                .rows
                .get(index)
                .ok_or("The selection changed. Compare again.")?;
            if !seen.insert(index) || !matches!(row.status, Status::New | Status::Different) {
                return Err("Select only new or different files once each.".into());
            }
            if row.bytes == 0 && pair.target.id().is_some() {
                return Err(format!(
                    "{} is empty (0 bytes). The Ultimate may not create an empty file. Remove it from the selection.",
                    row.source
                ));
            }
            pair.target
                .permit(&row.target, row.status == Status::Different)?;
        }
        pair.check_trees(cancel, progress, problem)?;
        let mut frozen = Vec::with_capacity(selected.len());
        for &index in selected {
            cancelled(cancel)?;
            let row = &review.rows[index];
            progress(frozen.len() + 1, &row.source);
            let sums = pair.digests(row, cancel)?;
            if review
                .hashes
                .get(&row.source)
                .is_some_and(|old| *old != sums)
            {
                return Err(format!(
                    "{} changed after comparison. Compare again.",
                    row.source
                ));
            }
            if sums.original.as_ref() == Some(&sums.source) {
                return Err(format!(
                    "{} already matches. Check hashes before copying.",
                    row.source
                ));
            }
            frozen.push((index, sums));
        }
        cancelled(cancel)?;
        Ok(Copy {
            review: review.clone(),
            selected: frozen,
        })
    }
}

impl Copy {
    /// Persist only on successful completion of this exact reviewed job.
    pub fn hashes(&self) -> BTreeMap<String, String> {
        self.selected
            .iter()
            .map(|(i, h)| (self.review.rows[*i].source.clone(), h.source.clone()))
            .collect()
    }
}
