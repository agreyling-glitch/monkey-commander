//! Folder operations are previewed against a snapshot. The worker only reads data.
//! Only an explicit confirmation can write a new catalogue and its rollback copy.
use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

pub(super) mod backup;
mod matching;
pub(super) mod missing;
mod protection;
#[cfg(test)]
mod tests;
mod view;
pub(super) use view::Manager;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Root {
    Local(PathBuf),
    Ultimate(PathBuf),
    Assembly,
}

impl Root {
    fn label(&self) -> String {
        match self {
            Self::Local(p) | Self::Ultimate(p) => p.display().to_string(),
            Self::Assembly => "Assembly64".into(),
        }
    }
}

pub(super) fn folder_key(p: &Path) -> PathBuf {
    if cfg!(windows) && !is_remote(p) {
        PathBuf::from(p.to_string_lossy().to_lowercase())
    } else {
        p.to_owned()
    }
}

impl Collection {
    pub(super) fn remember_folder(&mut self, root: PathBuf) {
        let key = folder_key(&root);
        if self
            .library_folders
            .iter()
            .any(|p| key.starts_with(folder_key(p)))
        {
            return;
        }
        self.library_folders
            .retain(|p| !folder_key(p).starts_with(&key));
        self.library_folders.push(root);
    }
}

struct Source {
    root: Root,
    inferred: bool,
    ids: Vec<usize>,
    titles: usize,
}

impl Source {
    fn from_ids(lib: &Library, root: Root, inferred: bool, ids: Vec<usize>) -> Self {
        let titles = ids
            .iter()
            .map(|&i| lib.index.owner[i])
            .collect::<HashSet<_>>()
            .len();
        Self {
            root,
            inferred,
            ids,
            titles,
        }
    }
}

// Older catalogues don't say which folders were scanned. Use the shallowest
// folder that actually contains media; never guess a whole drive from siblings.
fn inventory(lib: &Library) -> Vec<Source> {
    let known: HashMap<_, _> = lib
        .db
        .library_folders
        .iter()
        .map(|p| (folder_key(p), p))
        .collect();
    let mut parents = HashMap::new();
    for g in &lib.db.games {
        let p = &g.files[0];
        if g.release.is_none()
            && !is_remote(p)
            && let Some(dir) = p.parent()
        {
            parents.entry(folder_key(dir)).or_insert(dir);
        }
    }
    let mut groups = BTreeMap::<Root, Vec<usize>>::new();
    for (i, g) in lib.db.games.iter().enumerate() {
        let p = &g.files[0];
        let key = folder_key(p);
        let recorded = key.ancestors().skip(1).find_map(|d| known.get(d));
        let root = if g.release.is_some() {
            Root::Assembly
        } else if let Some((site, path)) = url::split(p) {
            let remote = recorded
                .cloned()
                .cloned()
                .unwrap_or_else(|| site.path(usb::volume(&path).unwrap_or(if path.starts_with("/SD/") { "/SD" } else { "/" })));
            Root::Ultimate(remote)
        } else {
            let direct = p.parent().unwrap_or(p);
            let guessed = key
                .ancestors()
                .skip(1)
                .filter(|d| d.parent().is_some() || *d == folder_key(direct))
                .filter_map(|d| parents.get(d))
                .last()
                .copied()
                .unwrap_or(direct);
            Root::Local(recorded.map_or_else(|| guessed.to_owned(), |d| (*d).clone()))
        };
        groups.entry(root).or_default().push(i);
    }
    let mut sources: Vec<_> = groups
        .into_iter()
        .map(|(root, ids)| {
            let inferred = match &root {
                Root::Assembly => false,
                Root::Local(dir) | Root::Ultimate(dir) => !known.contains_key(&folder_key(dir)),
            };
            Source::from_ids(lib, root, inferred, ids)
        })
        .collect();
    sources.sort_by_key(|s| std::cmp::Reverse(s.ids.len()));
    sources
}

fn local_ids(db: &Collection, dir: &Path) -> Vec<usize> {
    let key = folder_key(dir);
    db.games
        .iter()
        .enumerate()
        .filter(|(_, g)| {
            g.release.is_none()
                && g.files
                    .iter()
                    .all(|p| !is_remote(p) && folder_key(p).starts_with(&key))
        })
        .map(|(i, _)| i)
        .collect()
}

enum Operation {
    Add(PathBuf),
    Replace(PathBuf, PathBuf),
    Remove(Root),
    Cleanup(Box<Cleanup>),
}

#[derive(Default)]
struct Cleanup {
    folder: Option<PathBuf>,
    checked: usize,
    skipped: usize,
    incomplete: Vec<(Game, Vec<usize>)>,
    unavailable: Vec<Game>,
    // Local indices into Plan.old. Only verified missing entries enter this list.
    selected: HashSet<usize>,
}

impl Operation {
    fn destination(&self) -> Option<&Path> {
        match self {
            Self::Add(to) | Self::Replace(_, to) => Some(to),
            Self::Remove(_) | Self::Cleanup(_) => None,
        }
    }
    fn removes(&self) -> bool {
        matches!(self, Self::Remove(_))
    }
}

#[derive(Default)]
pub(super) struct Progress {
    total: AtomicUsize,
    done: AtomicUsize,
    checking_saves: AtomicBool,
    checking_locations: AtomicBool,
    stop: AtomicBool,
}

struct Plan {
    op: Operation,
    baseline: Vec<u8>,
    stamps: Vec<(u64, std::time::SystemTime)>,
    customised: HashSet<usize>,
    // The comparison and protected indices refer to positions in old and incoming.
    ids: Vec<usize>,
    old: Vec<Game>,
    incoming: Vec<Game>,
    diff: matching::Comparison,
    protected: HashSet<usize>,
    existing: HashMap<usize, usize>,
}

// File timestamps cheaply catch a destination edited or moved while the user
// was reading the preview. Only content hashes decide whether a match is equal.
fn file_stamps(
    games: &[Game],
    progress: &Progress,
) -> Result<Vec<(u64, std::time::SystemTime)>, String> {
    games
        .iter()
        .flat_map(|g| &g.files)
        .map(|p| {
            cancelled(progress)?;
            let err = || {
                format!(
                    "Cannot verify {}. Check the destination and preview again.",
                    p.display()
                )
            };
            let m = fs::symlink_metadata(p).map_err(|_| err())?;
            if !m.is_file() {
                return Err(err());
            }
            Ok((m.len(), m.modified().map_err(|_| err())?))
        })
        .collect()
}

fn cancelled(progress: &Progress) -> Result<(), String> {
    if progress.stop.load(Ordering::Relaxed) {
        Err("Preview cancelled".into())
    } else {
        Ok(())
    }
}

impl Plan {
    fn build(
        mut op: Operation,
        mut ids: Vec<usize>,
        db: &Collection,
        library: &Path,
        freeze: &Path,
        progress: &Progress,
    ) -> Result<Self, String> {
        if let Operation::Replace(from, to) = &op {
            let (from, to) = (folder_key(from), folder_key(to));
            if from.starts_with(&to) || to.starts_with(&from) {
                return Err("Choose a different folder outside the old collection.".into());
            }
        }
        if let Operation::Cleanup(cleanup) = &mut op {
            progress.checking_locations.store(true, Ordering::Relaxed);
            let scoped;
            let games = if let Some(folder) = &cleanup.folder {
                ids = local_ids(db, folder);
                scoped = ids.iter().map(|&i| db.games[i].clone()).collect::<Vec<_>>();
                &scoped
            } else {
                ids = (0..db.games.len()).collect();
                &db.games
            };
            let mut report = missing::find(games, progress)?;
            cleanup.checked = games.len() - report.skipped;
            cleanup.skipped = report.skipped;
            cleanup.incomplete = report
                .incomplete
                .into_iter()
                .map(|i| {
                    (
                        games[i].clone(),
                        report.missing_paths.remove(&i).unwrap_or_default(),
                    )
                })
                .collect();
            cleanup.unavailable = report
                .unavailable
                .into_iter()
                .map(|i| games[i].clone())
                .collect();
            ids = report.missing.into_iter().map(|i| ids[i]).collect();
            progress.total.store(0, Ordering::Relaxed);
        }
        let old = ids
            .iter()
            .map(|&i| {
                db.games
                    .get(i)
                    .cloned()
                    .ok_or("Please reopen Library Sources.")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut incoming = Vec::new();
        let mut existing = HashMap::new();
        if let Some(to) = op.destination() {
            if !to.is_absolute()
                || is_remote(to)
                || is_device(to)
                || to
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err("Choose an absolute PC folder path without parent references.".into());
            }
            let (found, skipped) = scan(to.to_owned(), &progress.stop)?;
            if skipped != 0 {
                return Err(format!(
                    "{skipped} subfolders could not be read. Check access and preview again."
                ));
            }
            if found.is_empty() {
                return Err("No supported games or music found. Check the folder and extract archives first.".into());
            }
            let mut known = HashMap::new();
            for i in local_ids(db, to) {
                for path in &db.games[i].files {
                    known.insert(folder_key(path), i);
                }
            }
            let mut reused = HashSet::new();
            for game in found {
                let j = incoming.len();
                if let Some(&i) = known.get(&folder_key(&game.files[0])) {
                    if !reused.insert(i)
                        || game.files.len() != db.games[i].files.len()
                        || game
                            .files
                            .iter()
                            .any(|p| known.get(&folder_key(p)) != Some(&i))
                    {
                        return Err("An existing disk set has changed. Rescan it with Add games before replacing this folder.".into());
                    }
                    if matches!(op, Operation::Add(_)) {
                        continue;
                    }
                    existing.insert(j, i);
                } else if game
                    .files
                    .iter()
                    .any(|p| known.contains_key(&folder_key(p)))
                {
                    return Err(
                        "An existing disk set has changed. Rescan it with Add games first.".into(),
                    );
                }
                incoming.push(game);
            }
        }
        let stamps = file_stamps(&incoming, progress)?;
        let customised = old
            .iter()
            .enumerate()
            .filter_map(|(i, g)| {
                let key = g.group.clone().unwrap_or_else(|| {
                    format!("auto:{}", versions::normalized(&g.title).to_lowercase())
                });
                (db.lighting.titles.contains_key(&key)
                    || db.joystick_ports.contains_key(&key)
                    || db.prefer_downloaded.contains(&key)
                    || db.corrections.contains_key(&key)
                    || db.sources.has_choice(&key))
                .then_some(i)
            })
            .collect();
        cancelled(progress)?;
        progress.checking_saves.store(true, Ordering::Relaxed);
        let protected = if old.is_empty() {
            HashSet::new()
        } else {
            protection::protected(
                library,
                &old,
                freeze,
                &progress.stop,
                matches!(op, Operation::Cleanup(_)),
            )?
        };
        cancelled(progress)?;
        progress.checking_saves.store(false, Ordering::Relaxed);
        let diff = if matches!(op, Operation::Replace(..)) {
            progress
                .total
                .store(old.len() + incoming.len(), Ordering::Relaxed);
            matching::compare(&old, &incoming, &progress.stop, &progress.done)?
        } else {
            matching::Comparison {
                missing: (0..old.len()).collect(),
                added: (0..incoming.len()).collect(),
                ..Default::default()
            }
        };
        cancelled(progress)?;
        Ok(Self {
            op,
            baseline: serde_json::to_vec(&db.games).map_err(|e| e.to_string())?,
            stamps,
            customised,
            ids,
            old,
            incoming,
            diff,
            protected,
            existing,
        })
    }

    fn verify(&self, library: &Path, freeze: &Path, progress: &Progress) -> Result<(), String> {
        if !self.old.is_empty() {
            progress.checking_saves.store(true, Ordering::Relaxed);
            let saved = protection::protected(
                library,
                &self.old,
                freeze,
                &progress.stop,
                matches!(self.op, Operation::Cleanup(_)),
            )?;
            if saved != self.protected {
                return Err(
                    "Saved games changed. Start a new preview to check their links.".into(),
                );
            }
        }
        progress.checking_saves.store(false, Ordering::Relaxed);
        if let Operation::Cleanup(cleanup) = &self.op {
            progress.checking_locations.store(true, Ordering::Relaxed);
            let selected = cleanup
                .selected
                .iter()
                .map(|&i| {
                    self.old
                        .get(i)
                        .cloned()
                        .ok_or("Invalid selection. Check for missing files again.")
                })
                .collect::<Result<Vec<_>, _>>()?;
            if selected.is_empty()
                || missing::find(&selected, progress)?.missing.len() != selected.len()
            {
                return Err("A selected file has returned or its folder is unavailable. Nothing was removed. Run Find missing files again.".into());
            }
        }
        if file_stamps(&self.incoming, progress)? != self.stamps {
            return Err("Destination files changed. Start a new preview.".into());
        }
        cancelled(progress)
    }

    fn has_history(&self, i: usize) -> bool {
        let g = &self.old[i];
        self.customised.contains(&i)
            || g.favourite
            || g.played != 0
            || g.plays != 0
            || g.preferred
            || g.alias.is_some()
            || g.profile.is_some()
            || g.group.is_some()
            || g.base.is_some()
            || g.art.is_some()
    }

    // Retain unmatched favourites and annotated records even if missing-only
    // cleanup is selected. Missing-file cleanup uses an explicit selection.
    fn keep_old(&self, i: usize, keep: bool) -> bool {
        if let Operation::Cleanup(cleanup) = &self.op {
            return !cleanup.selected.contains(&i) || (keep && self.protected.contains(&i));
        }
        if self.op.removes() {
            return keep && self.protected.contains(&i);
        }
        keep || self.protected.contains(&i) || self.has_history(i)
    }

    fn updated(&self, current: &Collection, keep: bool) -> Result<Collection, String> {
        if let Operation::Cleanup(c) = &self.op
            && keep
            && !c.selected.is_disjoint(&self.protected)
        {
            return Err(
                "The selection includes protected entries. Check for missing files again.".into(),
            );
        }
        // A tray command or another window may have changed the library during a preview.
        if serde_json::to_vec(&current.games).map_err(|e| e.to_string())? != self.baseline {
            return Err("The collection changed. Start a fresh preview.".into());
        }
        let mut next = current.clone();
        let mut forget = HashSet::new();
        for &i in &self.diff.missing {
            if !self.keep_old(i, keep) {
                forget.insert(self.ids[i]);
            }
        }
        for &(i, j, _) in &self.diff.pairs {
            let id = self.ids[i];
            let mut replacement = current.games[id].clone();
            let new = &self.incoming[j];
            replacement.files.clone_from(&new.files);
            replacement.digest = None;
            // Retain the library title (and thereby its metadata, lights and ports)
            // even for a renamed file. Never move a save to a changed version.
            if replacement.art.is_none() {
                replacement.art.clone_from(&new.art);
            }
            if let Some(&dest) = self.existing.get(&j) {
                let other = &current.games[dest];
                if other
                    .files
                    .iter()
                    .map(|p| folder_key(p))
                    .ne(new.files.iter().map(|p| folder_key(p)))
                {
                    return Err("The destination changed. Preview again.".into());
                }
                replacement.files.clone_from(&other.files);
                replacement.plays = replacement.plays.saturating_add(other.plays);
                replacement.played = replacement.played.max(other.played);
                replacement.preferred |= other.preferred;
                replacement.favourite |= other.favourite;
                replacement.art = replacement.art.or_else(|| other.art.clone());
                replacement.profile = replacement.profile.or_else(|| other.profile.clone());
                replacement.base = replacement.base.or_else(|| other.base.clone());
                replacement.alias = replacement.alias.or_else(|| other.alias.clone());
                replacement.group = replacement.group.or_else(|| other.group.clone());
                forget.insert(dest);
            }
            if self.protected.contains(&i) {
                let mut saved = current.games[id].clone();
                // Both locations share one title. Count each play exactly once.
                saved.plays = 0;
                saved.played = 0;
                saved.preferred = false;
                next.games.push(saved);
            }
            next.games[id] = replacement;
        }
        for &j in &self.diff.added {
            if !self.existing.contains_key(&j) {
                next.games.push(self.incoming[j].clone());
            }
        }
        let mut idx = 0;
        next.games.retain_mut(|g| {
            let keep = !forget.contains(&idx);
            g.digest = None;
            idx += 1;
            keep
        });
        if let Some(dest) = self.op.destination() {
            next.remember_folder(dest.to_owned());
        }
        let old_root = match &self.op {
            Operation::Replace(from, _)
            | Operation::Remove(Root::Local(from) | Root::Ultimate(from)) => Some(from),
            _ => None,
        };
        if let Some(from) = old_root {
            let key = folder_key(from);
            if next
                .games
                .iter()
                .any(|g| g.release.is_none() && folder_key(&g.files[0]).starts_with(&key))
            {
                next.remember_folder(from.clone());
            } else {
                next.library_folders
                    .retain(|p| !folder_key(p).starts_with(&key));
            }
        }
        next.category = 0;
        Ok(next)
    }
}
