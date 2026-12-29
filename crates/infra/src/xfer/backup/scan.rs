use super::store::{check_write, verify_object};
use super::*;
use monkey_commander_core::job::{FileResult, FileStatus};
use std::{collections::HashMap, io::Read, time::SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    New,
    Changed,
    Reused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    path: String,
    // The original FTP spelling is only retained in memory for this plan.
    wire: String,
    size: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone)]
pub struct Plan {
    pub files: Vec<Entry>,
    pub changes: Vec<Change>,
    pub skipped: Vec<String>,
    pub previous: Option<String>,
    device: Device,
    root: PathBuf,
    folders: Vec<String>,
    skip_logs: bool,
    sources: Vec<Source>,
    config_date: Option<String>,
}

// Compare a complete second directory listing with the reviewed inventory.
// Never treat an offline volume, a link or a malformed listing as an empty folder.
fn inventory(
    device: &Device,
    folders: &[String],
    skip_logs: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&str),
) -> Result<(Vec<Source>, Vec<String>), String> {
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let mut pending = Vec::new();
    let mut visited = HashSet::new();
    for path in folders {
        if path.split('/').any(sensitive) {
            return Err("Choose a folder without saved credentials.".into());
        }
        if path == "/" {
            return Err("Choose storage volumes or folders individually.".into());
        }
        device.source_step("Checking folders", path, 0, 0);
        pending.push((path.to_owned(), device.backup_dir(path, cancel)?));
    }
    while let Some((path, wire)) = pending.pop() {
        device.source_step("Scanning folders", &path, files.len(), 0);
        progress(&path);
        if !visited.insert(path.to_uppercase()) {
            return Err(format!(
                "Overlapping selections include {path} twice. Choose the parent folder only."
            ));
        }
        let rows = device.backup_rows(&path, &wire, cancel)?;
        device.monitor.update(
            "Scanning folders",
            &path,
            files.len(),
            0,
            Some((device.site.path(&path), None)),
        );
        for row in rows {
            check_cancel(cancel)?;
            let (name, stat) = (row.name, row.stat);
            if name.contains(['?', '*']) {
                return Err(unknown_name(&path, &name, &stat));
            }
            let child = format!("{path}/{name}");
            let child_wire = format!("{wire}/{}", row.wire);
            if files.len() + skipped.len() + pending.len() + visited.len() >= MAX_ITEMS {
                return Err("Choose fewer than 100,000 files and folders per backup.".into());
            }
            if sensitive(&name)
                || (!stat.is_dir && skip_logs && name.to_lowercase().ends_with(".log"))
            {
                skipped.push(child);
                continue;
            }
            validate_path(&child)
                .map_err(|_| format!("Cannot store this path safely on the PC: {child}"))?;
            if stat.is_link {
                device.source_step("Checking folders", &child, files.len(), 0);
                return Err(format!("Refusing to follow a link at {child}."));
            }
            if stat.is_dir {
                pending.push((child, child_wire));
            } else {
                files.push(Source {
                    path: child,
                    wire: child_wire,
                    size: stat.len,
                    modified: stat.modified,
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    skipped.sort();
    Ok((files, skipped))
}

fn unknown_name(dir: &str, name: &str, stat: &net::Stat) -> String {
    let kind = if stat.is_dir { "folder" } else { "file" };
    let modified = stat
        .modified
        .map(|time| {
            let date: chrono::DateTime<chrono::Utc> = time.into();
            format!(" · modified {}", date.format("%Y-%m-%d %H:%M:%S"))
        })
        .unwrap_or_default();
    format!(
        "Backup stopped in {dir}. The Ultimate reports a {kind} as “{name}” ({} bytes{modified}). Its exact name is unavailable over FTP. Check the storage on a PC, rename the affected {kind} using plain letters and numbers, then retry. No backup was published.",
        stat.len
    )
}

#[cfg(test)]
#[test]
fn placeholder_error_identifies_the_file_without_inventing_a_name() {
    let stat = net::Stat {
        len: 16464,
        modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(3600)),
        ..Default::default()
    };
    let text = unknown_name("/USB1/Extras", "?", &stat);
    for detail in [
        "/USB1/Extras",
        "“?”",
        "16464 bytes",
        "1970-01-01 01:00:00",
        "No backup was published",
    ] {
        assert!(text.contains(detail), "{text}");
    }
}

fn reader(device: &Device, src: &Source) -> Result<Box<dyn Read + Send>, String> {
    let stream = device
        .open(&src.path)?
        .backup_reader(&src.wire)
        .map_err(|e| format!("Cannot read {}: {e}", src.path))?;
    device.check()?;
    Ok(Box::new(device.monitor.stream(stream, src.size)))
}

fn inspect(device: &Device, src: &Source, cancel: &AtomicBool) -> Result<Entry, String> {
    check_cancel(cancel)?;
    let mut stream =
        reader(device, src)?.take(src.size.checked_add(1).ok_or("Unsupported file size.")?);
    let hash = hash_stream(&mut stream, cancel).map_err(|e| format!("{}: {e}", src.path))?;
    if stream.limit() != 1 {
        return Err(format!("{} changed while checking the folder.", src.path));
    }
    device.check()?;
    Ok(Entry {
        path: src.path.clone(),
        size: src.size,
        hash,
        config: false,
        rollback_for: None,
    })
}

// Capture only the portable configuration schema. A fresh timestamp alone
// does not require another copy of an otherwise identical JSON profile.
fn settings(device: &Device, date: Option<&str>) -> Result<(Vec<u8>, String), String> {
    device.probe(false)?;
    let mut profile = device.client.configuration()?.snapshot;
    device.probe(false)?;
    if let Some(date) = date {
        profile.created = date.into();
    }
    let data = serde_json::to_vec_pretty(&profile).map_err(|e| e.to_string())?;
    if data.len() > 2 * 1024 * 1024 {
        return Err("The configuration profile exceeds 2 MiB.".into());
    }
    Ok((data, profile.created))
}

fn profile_entry(
    device: &Device,
    previous: Option<&Snapshot>,
    cancel: &AtomicBool,
) -> Result<(Entry, String), String> {
    let (mut bytes, mut created) = settings(device, None)?;
    if let Some(old) = previous
        && let Some(i) = old.files.iter().position(|e| e.config)
        && let Ok(profile) = crate::ultimate::configuration::Snapshot::load(&old.object(i)?)
    {
        let mut current: crate::ultimate::configuration::Snapshot =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        current.created = profile.created.clone();
        let comparable = serde_json::to_vec_pretty(&current).map_err(|e| e.to_string())?;
        if hash_stream(&mut comparable.as_slice(), cancel).map_err(|e| e.to_string())?
            == old.files[i].hash
        {
            bytes = comparable;
            created = profile.created;
        }
    }
    let hash = hash_stream(&mut bytes.as_slice(), cancel).map_err(|e| e.to_string())?;
    Ok((
        Entry {
            path: PROFILE.into(),
            size: bytes.len() as u64,
            hash,
            config: true,
            rollback_for: None,
        },
        created,
    ))
}

/// Review is read-only. Time and size alone are never proof of identical content.
pub fn plan(
    device: Device,
    root: PathBuf,
    folders: Vec<String>,
    config: bool,
    skip_logs: bool,
    cancel: &AtomicBool,
) -> Result<Plan, String> {
    scan(
        device,
        root,
        folders,
        config,
        skip_logs,
        cancel,
        &mut |_| {},
    )
}

/// A direct backup runs the very same review in the worker, before any write.
pub fn automatic(
    device: Device,
    root: PathBuf,
    folders: Vec<String>,
    config: bool,
    skip_logs: bool,
    rep: &mut Reporter,
) -> Result<Snapshot, String> {
    if safety::mode() == safety::Mode::ReadOnly {
        return Err("Read only blocks new backups on this PC.".into());
    }
    rep.current = "Scanning the selected folders".into();
    rep.tick(true);
    let cancel = rep.cancel.clone();
    let checked = scan(
        device,
        root,
        folders,
        config,
        skip_logs,
        &cancel,
        &mut |path| {
            rep.current = format!("Checking · {path}");
            rep.tick(false);
        },
    )?;
    checked.run(rep)
}

fn scan(
    device: Device,
    root: PathBuf,
    folders: Vec<String>,
    config: bool,
    skip_logs: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&str),
) -> Result<Plan, String> {
    check_cancel(cancel)?;
    device.monitor.update(
        "Checking backup location",
        "",
        0,
        0,
        Some((root.clone(), None)),
    );
    validate_local(&root)?;
    device.monitor.update("Checking device ID", "", 0, 0, None);
    device.probe(false)?;
    let previous = list_checked(&root)?
        .0
        .into_iter()
        .find(|s| s.id == device.id && !s.rollback);
    let (sources, skipped) = inventory(&device, &folders, skip_logs, cancel, progress)?;
    if sources.is_empty() && !config {
        return Err(
            "No eligible files. Choose a non-empty storage folder or the configuration profile."
                .into(),
        );
    }
    let mut files = Vec::new();
    let total = sources.len() + usize::from(config);
    for (index, src) in sources.iter().enumerate() {
        device.source_step("Checking files", &src.path, index, total);
        progress(&src.path);
        files.push(inspect(&device, src, cancel)?);
    }
    let config_date = if config {
        device.source_step("Checking files", PROFILE, sources.len(), total);
        progress(PROFILE);
        let (entry, created) = profile_entry(&device, previous.as_ref(), cancel)?;
        files.push(entry);
        Some(created)
    } else {
        None
    };
    let mut changes = Vec::with_capacity(files.len());
    let known: HashMap<_, _> = previous
        .iter()
        .flat_map(|s| s.files.iter())
        .map(|f| (f.path.to_uppercase(), f))
        .collect();
    let mut sum = 0u64;
    for (index, f) in files.iter().enumerate() {
        check_cancel(cancel)?;
        device.pc_step("Comparing with PC", f, &root, index, total);
        progress(&f.path);
        sum = sum
            .checked_add(f.size)
            .ok_or("Backup size exceeds supported range.")?;
        let key = f.path.to_uppercase();
        let object = root.join("objects").join(&f.hash);
        validate_local(&object)?;
        if object.try_exists().map_err(|e| e.to_string())? {
            verify_object(&root, f, cancel)?;
            changes.push(Change::Reused);
        } else if known.contains_key(&key) {
            changes.push(Change::Changed);
        } else {
            changes.push(Change::New);
        }
    }
    device
        .monitor
        .update("Completing checks", "", total, total, None);
    device.check()?;
    Ok(Plan {
        device,
        root,
        folders,
        config_date,
        skip_logs,
        sources,
        files,
        changes,
        skipped,
        previous: previous.map(|s| s.date),
    })
}

// Inventories are sorted by path. On insertion or removal the lesser path
// is the changed entry, not the unchanged neighbour shifted by one position.
fn changed_path<'a>(before: &'a [Source], after: &'a [Source]) -> Option<&'a str> {
    for (old, new) in before.iter().zip(after) {
        if old != new {
            return Some(old.path.as_str().min(new.path.as_str()));
        }
    }
    before
        .get(after.len())
        .or_else(|| after.get(before.len()))
        .map(|s| s.path.as_str())
}

#[test]
fn changed_location_handles_added_removed_and_modified_files() {
    let sources = |paths: &[&str]| {
        paths
            .iter()
            .map(|path| Source {
                path: path.to_string(),
                wire: path.to_string(),
                size: 1,
                modified: None,
            })
            .collect::<Vec<_>>()
    };
    let before = sources(&["/SD/B", "/SD/D"]);
    let inserted = sources(&["/SD/B", "/SD/C", "/SD/D"]);
    assert_eq!(changed_path(&before, &inserted), Some("/SD/C"));
    assert_eq!(changed_path(&inserted, &before), Some("/SD/C"));
    assert_eq!(changed_path(&before, &before), None);
    assert_eq!(changed_path(&before, &before[..1]), Some("/SD/D"));
    let mut modified = before.clone();
    modified[0].size += 1;
    assert_eq!(changed_path(&modified, &before), Some("/SD/B"));
}

impl Plan {
    pub fn monitor(&self) -> Monitor {
        self.device.monitor.clone()
    }
    fn unchanged(&self, cancel: &AtomicBool) -> Result<(), String> {
        self.device
            .monitor
            .update("Rechecking device", "", 0, 0, None);
        self.device.probe(false)?;
        let (sources, skipped) = inventory(
            &self.device,
            &self.folders,
            self.skip_logs,
            cancel,
            &mut |_| {},
        )?;
        if self.sources != sources || self.skipped != skipped {
            if let Some(path) = changed_path(&self.sources, &sources) {
                self.device.source_step("Checking changes", path, 0, 0);
            } else {
                self.device
                    .monitor
                    .update("Checking changes", "", 0, 0, None);
            }
            return Err(
                "The selected folders changed after review. Recheck the files before retrying."
                    .into(),
            );
        }
        Ok(())
    }
    fn store(&self, index: usize, f: &Entry, cancel: &AtomicBool) -> Result<(), String> {
        if f.config {
            let (bytes, _) = settings(&self.device, self.config_date.as_deref())?;
            store_object(&self.root, f, bytes.as_slice(), cancel)
        } else {
            let src = self
                .sources
                .get(index)
                .filter(|src| src.path == f.path && src.size == f.size)
                .ok_or("Review the backup plan again.")?;
            store_object(&self.root, f, reader(&self.device, src)?, cancel)
        }
    }

    pub fn run(&self, rep: &mut Reporter) -> Result<Snapshot, String> {
        if self.files.len() != self.sources.len() + usize::from(self.config_date.is_some())
            || self.files.len() != self.changes.len()
        {
            return Err("Review the backup plan again.".into());
        }
        rep.plan(
            self.files
                .iter()
                .map(|f| FileResult {
                    source: if f.config {
                        PathBuf::from(PROFILE)
                    } else {
                        self.device.site.path(&f.path)
                    },
                    target: self.root.join("objects").join(&f.hash),
                    bytes: f.size,
                    folder: false,
                    status: FileStatus::Waiting,
                    detail: String::new(),
                })
                .collect(),
        );
        rep.total = self.files.iter().map(|f| f.size).sum();
        rep.current = "Rechecking the selected folders".into();
        rep.tick(true);
        for (index, file) in self.files.iter().enumerate() {
            self.device
                .source_step("Checking protection", &file.path, index, self.files.len());
            check_write(&self.root, file)?;
        }
        self.unchanged(&rep.cancel)?;
        for (i, file) in self.files.iter().enumerate() {
            check_cancel(&rep.cancel)?;
            self.device
                .source_step("Backing up and verifying", &file.path, i, self.files.len());
            rep.current = file.path.clone();
            let reused = self.changes[i] == Change::Reused;
            rep.file(
                i,
                if reused {
                    FileStatus::Verifying
                } else {
                    FileStatus::Copying
                },
                "",
            );
            rep.tick(true);
            if let Err(err) = self
                .store(i, file, &rep.cancel)
                .and_then(|_| self.device.check())
            {
                rep.file(i, FileStatus::Failed, err.clone());
                check_cancel(&rep.cancel)?;
                return Err(err);
            }
            rep.file(
                i,
                FileStatus::Verified,
                if reused {
                    "Verified existing PC copy."
                } else {
                    "SHA-256 verified."
                },
            );
            rep.done += file.size;
            rep.tick(false);
        }
        rep.current = "Checking the final inventory and manifest".into();
        rep.tick(true);
        self.unchanged(&rep.cancel)?;
        let result = publish(
            &self.root,
            &self.device,
            self.files.clone(),
            false,
            &rep.cancel,
        )?;
        self.device.monitor.update(
            "Backup verified",
            "",
            self.files.len(),
            self.files.len(),
            None,
        );
        Ok(result)
    }
}
