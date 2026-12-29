//! Read-only comparison, isolated local rehearsal and verified selective restore.
//! Never infer a deletion from a missing entry or overwrite a file based on size.
use super::{
    Device, Entry, PROFILE, Snapshot, check_cancel, publish, sensitive, store, store_object,
    validate_local, validate_path,
};
use crate::{
    duplicates::hash_stream,
    ftp, net, safety,
    xfer::{Loc, Node, transfer},
};
use monkey_commander_core::job::{FileResult, FileStatus, Reporter};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Missing,
    Different(String),
    Identical,
    Uncertain,
    Blocked(String),
}

fn local_name(file: &Entry) -> Result<&str, String> {
    if file.config && file.path == PROFILE {
        return Ok(PROFILE);
    }
    validate_path(&file.path)?;
    let rel = &file.path[1..];
    if file.config || !rel.contains('/') || rel.split('/').any(sensitive) {
        return Err("Invalid backup file path.".into());
    }
    Ok(rel)
}

// Configuration is restored by the profile UI. Firmware, cartridge and
// expansion files must not be published through ordinary storage restore.
fn storage_file(file: &Entry) -> Result<(), String> {
    let name = local_name(file)?;
    if file.config {
        return Err("Test on this PC, then review the JSON in Configuration.".into());
    }
    if Path::new(name).parent().is_some_and(safety::is_image) {
        return Err("Restore the whole disk image instead of writing inside it.".into());
    }
    if name.split('/').any(|part| {
        let lower = part.to_ascii_lowercase();
        let ext = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
        matches!(
            lower.as_str(),
            "flash" | "firmware" | "roms" | "cartridges" | "cartridge" | "configuration.json"
        ) || matches!(
            ext,
            "ue2"
                | "cfw"
                | "u64"
                | "u2p"
                | "u2l"
                | "u2"
                | "u2b"
                | "u2c"
                | "rom"
                | "bin"
                | "crt"
                | "reu"
                | "georam"
                | "mcreu"
                | "mcgeo"
                | "cfg"
                | "mfreeze"
        ) || lower.starts_with("mc-xfer-")
    }) {
        return Err(
            "System, cartridge, memory or recovery files can only be tested on this PC.".into(),
        );
    }
    if file.size == 0 {
        return Err(
            "The Ultimate cannot reliably receive empty files (0 bytes). Test on the PC instead."
                .into(),
        );
    }
    Ok(())
}

fn destination_digest(remote: &ftp::Remote, cancel: &AtomicBool) -> Result<String, String> {
    remote
        .reader()
        .and_then(|mut r| hash_stream(&mut r, cancel))
        .map_err(|e| format!("Cannot verify {}: {e}", remote.path))
}

fn unmounted(device: &Device, file: &Entry) -> Result<(), String> {
    if safety::is_image(Path::new(&file.path)) {
        device.client.ensure_restore_unmounted(&file.path)?;
    }
    Ok(())
}

fn validate_target(snapshot: &Snapshot, device: &Device) -> Result<(), String> {
    if snapshot.rollback && snapshot.id != device.id {
        return Err(format!(
            "Reconnect {} to review this rollback.",
            snapshot.device
        ));
    }
    Ok(())
}

// One strict listing per directory during preview. A missing subfolder
// permits creation. A missing volume does not.
#[derive(Default)]
struct Listings(HashMap<String, HashMap<String, net::Stat>>);

impl Listings {
    fn entry(
        &mut self,
        device: &Device,
        path: &str,
        cancel: &AtomicBool,
    ) -> Result<Option<net::Stat>, String> {
        let mut parent = String::new();
        let mut parts = path[1..].split('/').peekable();
        while let Some(part) = parts.next() {
            let listing = match self.0.entry(parent.clone()) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let dir = if parent.is_empty() { "/" } else { &parent };
                    let rows = device.listing(dir, cancel)?;
                    entry.insert(
                        rows.into_iter()
                            .map(|(n, s)| (n.to_uppercase(), s))
                            .collect(),
                    )
                }
            };
            let row = listing.get(&part.to_uppercase());
            if parts.peek().is_none() {
                return Ok(row.cloned());
            }
            match row {
                None if parent.is_empty() => {
                    return Err(format!("{part} is unavailable. Check the storage volume."));
                }
                None => return Ok(None),
                Some(s) if s.is_link || !s.is_dir => {
                    return Err(format!("Unsafe or unavailable folder {parent}/{part}."));
                }
                _ => {}
            }
            parent.push('/');
            parent.push_str(part);
        }
        Err("Missing filename.".into())
    }
}

fn inspect(
    device: &Device,
    file: &Entry,
    stat: Option<net::Stat>,
    resolve: bool,
    cancel: &AtomicBool,
) -> Result<Status, String> {
    unmounted(device, file)?;
    let Some(stat) = stat else {
        return if file.rollback_for.is_some() {
            Err("The restored file is missing. No original will be written.".into())
        } else {
            Ok(Status::Missing)
        };
    };
    if stat.is_link || stat.is_dir {
        return Err("The destination is a folder or a link.".into());
    }
    if stat.len == 0 {
        return Err("The existing empty file could not be restored from rollback.".into());
    }
    if !resolve && file.size == stat.len && file.rollback_for.is_none() {
        return Ok(Status::Uncertain);
    }
    let digest = destination_digest(&device.open(&file.path)?, cancel)?;
    if digest == file.hash {
        Ok(Status::Identical)
    } else if file
        .rollback_for
        .as_ref()
        .is_some_and(|expected| *expected != digest)
    {
        Err("The file changed after restore. Rollback would replace later work.".into())
    } else {
        Ok(Status::Different(digest))
    }
}

/// Row indices always correspond exactly to the supplied manifest.
pub fn compare(
    snapshot: &Snapshot,
    device: &Device,
    resolve: bool,
    cancel: &AtomicBool,
) -> Result<Vec<Status>, String> {
    validate_target(snapshot, device)?;
    snapshot.verify(cancel)?;
    device.probe(false)?;
    let mut cache = Listings::default();
    let mut statuses = Vec::with_capacity(snapshot.files.len());
    for file in &snapshot.files {
        check_cancel(cancel)?;
        let row = storage_file(file)
            .and_then(|_| cache.entry(device, &file.path, cancel))
            .and_then(|stat| inspect(device, file, stat, resolve, cancel))
            .unwrap_or_else(Status::Blocked);
        statuses.push(row);
    }
    check_cancel(cancel)?;
    device.check()?;
    Ok(statuses)
}

fn selection(snapshot: &Snapshot, selected: &[usize]) -> Result<(), String> {
    if selected.is_empty() {
        return Err("Select at least one file.".into());
    }
    let mut seen = HashSet::new();
    for &i in selected {
        if i >= snapshot.files.len() || !seen.insert(i) {
            return Err("Invalid or duplicate backup selection. Review the files again.".into());
        }
        local_name(&snapshot.files[i])?;
    }
    Ok(())
}

fn plan(
    snapshot: &Snapshot,
    selected: &[usize],
    rep: &mut Reporter,
    path: impl Fn(&Entry) -> Result<PathBuf, String>,
) -> Result<Vec<FileResult>, String> {
    let rows = selected
        .iter()
        .map(|&i| {
            let file = &snapshot.files[i];
            Ok(FileResult {
                source: snapshot.object(i)?,
                target: path(file)?,
                bytes: file.size,
                folder: false,
                status: FileStatus::Waiting,
                detail: String::new(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    rep.total = rows
        .iter()
        .map(|r| r.bytes)
        .try_fold(0u64, u64::checked_add)
        .ok_or("Backup size overflow.")?;
    rep.plan(rows.clone());
    rep.tick(true);
    Ok(rows)
}

fn report<T>(rep: &Reporter, index: usize, error: &str) -> Result<T, String> {
    rep.file(index, FileStatus::Failed, error);
    Err(error.to_owned())
}

fn copy(
    row: &FileResult,
    index: usize,
    file: &Entry,
    original: Option<&str>,
    dst: Loc,
    guard: &dyn Fn(bool) -> Result<(), String>,
    rep: &mut Reporter,
) -> Result<(), String> {
    let _source = match store::file_reader(&row.source) {
        Ok(handle) => handle,
        Err(e) => return report(rep, index, &e),
    };
    rep.current = format!("Restoring · {}", file.path);
    rep.file(
        index,
        if original.is_some() {
            FileStatus::Staging
        } else {
            FileStatus::Copying
        },
        "",
    );
    rep.tick(true);
    let input = Loc::Local(row.source.clone());
    let result = transfer::copy_content(
        transfer::Input::File(&input, row.bytes),
        &dst,
        transfer::Policy::Restore {
            original,
            expected: &file.hash,
            check: guard,
        },
        index,
        rep,
        &mut String::new(),
    );
    if let Err(e) = result {
        let status = if ftp::publication_uncertain(&e) {
            FileStatus::Unconfirmed
        } else if e
            .get_ref()
            .is_some_and(|inner| inner.is::<transfer::Mismatch>())
        {
            FileStatus::Mismatch
        } else {
            FileStatus::Failed
        };
        let e = format!("{}: {e}", file.path);
        rep.file(index, status, &e);
        return Err(e);
    }

    // Publication succeeded. Finish the final read-back even if Cancel arrived
    // during the rename. Cancellation still stops any further files.
    let verify = (|| -> Result<(), String> {
        let never = AtomicBool::new(false);
        let digest = match &dst {
            Loc::Local(p) => {
                hash_stream(&mut store::file_reader(p)?, &never).map_err(|e| e.to_string())?
            }
            Loc::Remote(Node::Ftp(remote)) => destination_digest(remote, &never)?,
            _ => return Err("Unsupported restore destination.".into()),
        };
        if digest != file.hash {
            return Err("Final SHA-256 check failed.".into());
        }
        Ok(())
    })();
    if let Err(e) = verify {
        let e = format!("{}: {e}", file.path);
        rep.file(index, FileStatus::Unconfirmed, &e);
        return Err(e);
    }
    rep.file(
        index,
        FileStatus::Verified,
        "SHA-256 verified after restore.",
    );
    Ok(())
}

/// Test an archive without opening any FTP session. Never merge into an
/// existing directory. Keep a partial rehearsal available for inspection.
pub fn test_restore(
    snapshot: &Snapshot,
    selected: &[usize],
    parent: &Path,
    rep: &mut Reporter,
) -> Result<PathBuf, String> {
    selection(snapshot, selected)?;
    validate_local(parent)?;
    if !parent.is_dir() {
        return Err("Choose an existing PC folder.".into());
    }
    for &i in selected {
        safety::check_file(&parent.join(local_name(&snapshot.files[i])?), false)?;
    }
    snapshot.verify(&rep.cancel)?;
    check_cancel(&rep.cancel)?;
    let directory = tempfile::Builder::new()
        .prefix("Test restore ")
        .tempdir_in(parent)
        .map_err(|e| format!("Cannot create a test folder: {e}"))?
        .keep();
    let rows = plan(snapshot, selected, rep, |file| {
        Ok(directory.join(local_name(file)?))
    })?;
    for (index, (&i, row)) in selected.iter().zip(&rows).enumerate() {
        let guard = |_| {
            validate_local(&row.source)?;
            validate_local(&row.target)?;
            safety::check_file(&row.target, false)
        };
        copy(
            row,
            index,
            &snapshot.files[i],
            None,
            Loc::Local(row.target.clone()),
            &guard,
            rep,
        )
        .map_err(|e| format!("{e} · Test folder: {}", directory.display()))?;
    }
    Ok(directory)
}

// Called only after every rollback object and the corresponding manifest have
// been verified. Never create a volume or pass through a link.
fn prepare_parent(device: &Device, file: &Entry, cancel: &AtomicBool) -> Result<(), String> {
    let (dir, _) = file.path.rsplit_once('/').ok_or("Invalid target path.")?;
    let mut parent = String::new();
    for (i, name) in dir[1..].split('/').enumerate() {
        check_cancel(cancel)?;
        parent.push('/');
        parent.push_str(name);
        let node = device.open(&parent)?;
        let mut entry = node.entry().map_err(|e| e.to_string())?;
        if entry.is_none() {
            if i == 0 {
                return Err(format!("{parent} is offline."));
            }
            safety::check_file(&device.site.path(&parent), false)?;
            device.check()?;
            node.reserve_dir()
                .map_err(|e| format!("Cannot create {parent}: {e}"))?;
            entry = node.entry().map_err(|e| e.to_string())?;
        }
        if !entry.is_some_and(|s| s.is_dir && !s.is_link) {
            return Err(format!("{parent} is unavailable or linked."));
        }
    }
    Ok(())
}

fn protect_originals(
    snapshot: &Snapshot,
    device: &Device,
    statuses: &[Status],
    selected: &[usize],
    rep: &mut Reporter,
) -> Result<Option<Snapshot>, String> {
    let mut originals = Vec::new();
    let mut cache = Listings::default();
    for (index, &i) in selected.iter().enumerate() {
        let f = &snapshot.files[i];
        let status = &statuses[i];
        let pending = (|| -> Result<(), String> {
            check_cancel(&rep.cancel)?;
            storage_file(f)?;
            if !matches!(status, Status::Missing | Status::Different(_)) {
                return Err("Only missing or reviewed different files can be restored.".into());
            }
            let dest = device.site.path(&f.path);
            safety::check_file(&dest, matches!(status, Status::Different(_)))?;
            let stat = cache.entry(device, &f.path, &rep.cancel)?;
            let length = stat.as_ref().map(|s| s.len);
            if &inspect(device, f, stat, true, &rep.cancel)? != status {
                return Err("The destination changed after review. Compare again.".into());
            }
            if let Status::Different(hash) = status {
                rep.current = format!("Saving original · {}", f.path);
                rep.tick(true);
                rep.file(
                    index,
                    FileStatus::Staging,
                    "Saving a verified PC rollback copy.",
                );
                let original = Entry {
                    path: f.path.clone(),
                    size: length.ok_or("Original missing.")?,
                    hash: hash.clone(),
                    config: false,
                    rollback_for: Some(f.hash.clone()),
                };
                let reader = device.open(&f.path)?.reader().map_err(|e| e.to_string())?;
                store_object(snapshot.root(), &original, reader, &rep.cancel)?;
                rep.file(
                    index,
                    FileStatus::Waiting,
                    "Original saved and verified on PC.",
                );
                originals.push(original);
            }
            Ok(())
        })();
        if let Err(error) = pending {
            return report(rep, index, &format!("{}: {error}", f.path));
        }
    }
    if originals.is_empty() {
        return Ok(None);
    }
    publish(snapshot.root(), device, originals, true, &rep.cancel).map(Some)
}

fn restore_one(
    snapshot: &Snapshot,
    device: &Device,
    file: &Entry,
    row: &FileResult,
    original: Option<&str>,
    index: usize,
    rep: &mut Reporter,
) -> Result<(), String> {
    check_cancel(&rep.cancel)?;
    device.probe(true)?;
    safety::check_file(&row.target, original.is_some())?;
    prepare_parent(device, file, &rep.cancel)?;
    let target = device.open(&file.path)?;
    let _lock = if safety::is_image(Path::new(&file.path)) {
        Some(device.client.lock_mount_changes()?)
    } else {
        None
    };
    let cancel = rep.cancel.clone();
    let guard = |publishing| {
        validate_local(&row.source)?;
        validate_local(snapshot.root())?;
        device.check()?;
        safety::check_file(&row.target, original.is_some())?;
        if publishing {
            let (dir, _) = file.path.rsplit_once('/').ok_or("Invalid target path.")?;
            device.directory(dir, &cancel)?;
        }
        unmounted(device, file)
    };
    copy(
        row,
        index,
        file,
        original,
        Loc::Remote(Node::Ftp(target)),
        &guard,
        rep,
    )?;
    device.check()
}

/// Stage checked rows only. An undo is itself a reviewed replacement transaction:
/// its owner and guard hashes have to match before it may displace any files.
pub fn restore(
    snapshot: &Snapshot,
    device: &Device,
    statuses: &[Status],
    selected: &[usize],
    rep: &mut Reporter,
) -> Result<Option<Snapshot>, String> {
    selection(snapshot, selected)?;
    if statuses.len() != snapshot.files.len() {
        return Err("Incomplete comparison. Compare again.".into());
    }
    validate_target(snapshot, device)?;
    snapshot.verify(&rep.cancel)?;
    device.probe(true)?;
    let rows = plan(snapshot, selected, rep, |file| {
        Ok(device.site.path(&file.path))
    })?;
    let recovery = protect_originals(snapshot, device, statuses, selected, rep)?;
    // On Windows these open read handles deny edits and deletion. Keep the
    // manifest open throughout, but hold just one recovery object at a time.
    let _manifest = if let Some(r) = &recovery {
        let handle = store::file_reader(&r.path)?;
        r.verify(&rep.cancel)?;
        Some(handle)
    } else {
        None
    };
    let mut next = 0;
    for (index, (&i, row)) in selected.iter().zip(&rows).enumerate() {
        let original = match &statuses[i] {
            Status::Different(hash) => Some(hash.as_str()),
            _ => None,
        };
        let _object = if let Some(before) = original {
            let r = recovery.as_ref().ok_or("Missing rollback manifest.")?;
            let handle = store::file_reader(&r.object(next)?)?;
            let f = &r.files[next];
            if f.path != snapshot.files[i].path || f.hash != before {
                return report(rep, index, "Rollback record does not match this file.");
            }
            store::verify_object(r.root(), f, &rep.cancel)?;
            next += 1;
            Some(handle)
        } else {
            None
        };
        if let Err(e) = restore_one(
            snapshot,
            device,
            &snapshot.files[i],
            row,
            original,
            index,
            rep,
        ) {
            return Err(match &recovery {
                Some(r) => format!("{e} · Review rollback at {}", r.path.display()),
                None => e,
            });
        }
    }
    Ok(recovery)
}
