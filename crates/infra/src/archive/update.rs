use super::{
    native, update_target,
    writer::{NativeWriter, Writer},
};
use monkey_commander_core::job::Reporter;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

struct Input {
    name: String,
    path: PathBuf,
    dir: bool,
}

fn collect(
    path: &Path,
    target: PathBuf,
    pending: &mut BTreeMap<PathBuf, Input>,
    rep: &Reporter,
) -> io::Result<()> {
    rep.check()?;
    let meta = fs::symlink_metadata(path)?;
    if crate::stdfs::is_link(&meta) || !(meta.is_dir() || meta.is_file()) {
        return Err(io::Error::other(format!(
            "Cannot archive a link or special file: {}",
            path.display()
        )));
    }
    let name = target
        .to_str()
        .ok_or(io::ErrorKind::InvalidInput)?
        .replace('\\', "/");
    let input = Input {
        path: path.to_owned(),
        name: name.clone(),
        dir: meta.is_dir(),
    };
    if crate::zip::safe_member_path(&name).as_ref() != Some(&target)
        || pending.insert(target.clone(), input).is_some()
    {
        return Err(io::Error::other("Invalid or duplicate archive member name"));
    }
    if meta.is_dir() {
        for child in fs::read_dir(path)? {
            let child = child?;
            collect(&child.path(), target.join(child.file_name()), pending, rep)?;
        }
    }
    Ok(())
}

pub(crate) fn run(
    sources: &[PathBuf],
    dest: &Path,
    overwrite: bool,
    rep: &mut Reporter,
) -> io::Result<String> {
    let (archive, folder, format) =
        update_target(dest).ok_or_else(|| io::Error::other("Archive destination unavailable"))?;
    let mut pending = BTreeMap::new();
    let mut folder_exists = folder.as_os_str().is_empty();
    let absolute = fs::canonicalize(&archive)?;
    for path in sources {
        if absolute.starts_with(fs::canonicalize(path)?) {
            return Err(io::Error::other(
                "The selection contains the destination archive",
            ));
        }
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        collect(path, folder.join(name), &mut pending, rep)?;
    }
    let mut added = 0;
    let mut skipped = 0;
    rewrite(&archive, format, rep, |mut writer, rep| {
        let mut collisions = std::collections::HashSet::new();
        native::copy_entries(
            &archive,
            &mut writer,
            |name, dir| {
                let Some(member) = crate::zip::safe_member_path(name) else {
                    if name == "." || name == "./" {
                        return Ok(true);
                    }
                    return Err(io::Error::other(
                        "Cannot update archive with an unsafe member path",
                    ));
                };
                if member.starts_with(&folder) && (member != folder || dir) {
                    folder_exists = true;
                }
                if let Some(input) = pending.get(&member) {
                    if dir != input.dir {
                        return Err(io::Error::other("Archive file and folder names conflict"));
                    }
                    collisions.insert(member);
                    return Ok(dir || !overwrite);
                }
                if (!dir && folder.starts_with(&member))
                    || member
                        .ancestors()
                        .skip(1)
                        .any(|p| pending.get(p).is_some_and(|input| !input.dir))
                {
                    return Err(io::Error::other("Archive file and folder names conflict"));
                }
                Ok(true)
            },
            || rep.check(),
        )?;
        if !folder_exists {
            return Err(io::Error::other("Archive folder no longer exists"));
        }
        let mut writer = Writer::Native(writer);
        for (target, entry) in &pending {
            rep.check()?;
            let name = &entry.name;
            if entry.dir {
                if !collisions.contains(target) {
                    writer.add_dir(name, fs::metadata(&entry.path)?.modified().ok())?;
                }
                continue;
            }
            if !overwrite && collisions.contains(target) {
                skipped += 1;
                continue;
            }
            let mut input = fs::File::open(&entry.path)?;
            let time = input.metadata()?.modified().ok();
            rep.current = name.clone();
            writer.add_file(name, &mut input, time, |n| {
                rep.done += n;
                rep.tick(false);
                rep.check()
            })?;
            added += 1;
        }
        writer.finish()
    })?;
    Ok(format!(
        "Copied {added} file(s) into archive, skipped {skipped}"
    ))
}

fn rewrite(
    archive: &Path,
    format: monkey_commander_domain::ops::ArchiveFormat,
    rep: &mut Reporter,
    write: impl FnOnce(NativeWriter, &mut Reporter) -> io::Result<()>,
) -> io::Result<()> {
    static UPDATES: Mutex<()> = Mutex::new(());
    let _lock = UPDATES
        .lock()
        .map_err(|_| io::Error::other("Archive update interrupted"))?;
    let original = fs::symlink_metadata(&archive)?;
    if crate::stdfs::is_link(&original) {
        return Err(io::Error::other("Cannot update a linked archive"));
    }
    let stamp = original.modified()?;
    let cancel = rep.cancel.clone();
    crate::safe_write::write_staged_checked(
        &archive,
        true,
        |file, _| {
            let writer = NativeWriter::new(file.try_clone()?, format)?;
            write(writer, rep)
        },
        || {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let current = fs::symlink_metadata(&archive)?;
            if crate::stdfs::is_link(&current)
                || current.len() != original.len()
                || current.modified()? != stamp
            {
                return Err(io::Error::other("Archive changed during update"));
            }
            Ok(())
        },
    )
}

pub(crate) fn selection(
    archive: &Path,
    sources: &[PathBuf],
) -> io::Result<std::collections::BTreeSet<PathBuf>> {
    let mut selected = std::collections::BTreeSet::new();
    for source in sources {
        let member = source.strip_prefix(archive).map_err(io::Error::other)?;
        if member.as_os_str().is_empty()
            || member
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err(io::Error::other(
                "Select files or folders inside the archive",
            ));
        }
        selected.insert(member.to_owned());
    }
    if selected.is_empty()
        || !update_target(archive)
            .is_some_and(|(path, folder, _)| path == archive && folder.as_os_str().is_empty())
    {
        return Err(io::Error::other(
            "Select items in an existing ZIP, 7z, or tar.gz archive",
        ));
    }
    Ok(selected)
}

pub(crate) fn delete(
    archive: &Path,
    sources: &[PathBuf],
    rep: &mut Reporter,
) -> io::Result<String> {
    let selected = selection(archive, sources)?;
    let (_, _, format) =
        update_target(archive).ok_or_else(|| io::Error::other("Archive unavailable"))?;
    rewrite(archive, format, rep, |mut writer, rep| {
        let mut found = std::collections::BTreeSet::new();
        native::copy_entries(
            archive,
            &mut writer,
            |name, _| {
                let Some(member) = crate::zip::safe_member_path(name) else {
                    return Ok(true);
                };
                let mut retain = true;
                for path in member.ancestors() {
                    if let Some(target) = selected.get(path) {
                        found.insert(target);
                        retain = false;
                    }
                }
                Ok(retain)
            },
            || rep.check(),
        )?;
        if found.len() != selected.len() {
            return Err(io::Error::other("A selected archive item no longer exists"));
        }
        Writer::Native(writer).finish()
    })?;
    Ok(format!(
        "Deleted {} selected archive item(s)",
        selected.len()
    ))
}

pub(crate) fn rename(
    archive: &Path,
    source: &Path,
    name: &str,
    rep: &mut Reporter,
) -> io::Result<String> {
    selection(archive, &[source.to_owned()])?;
    if monkey_commander_domain::rename::validate_name(name).is_some() {
        return Err(io::Error::other("Invalid archive member name"));
    }
    let old = source.strip_prefix(archive).map_err(io::Error::other)?;
    let new = old.with_file_name(name);
    let (_, _, format) =
        update_target(archive).ok_or_else(|| io::Error::other("Archive unavailable"))?;
    rewrite(archive, format, rep, |mut writer, rep| {
        let mut found = false;
        native::transform_entries(
            archive,
            &mut writer,
            |raw, dir| {
                let Some(path) = crate::zip::safe_member_path(raw) else {
                    return Ok(native::Change::Keep);
                };
                if let Ok(tail) = path.strip_prefix(old) {
                    found = true;
                    let path = if tail.as_os_str().is_empty() {
                        new.clone()
                    } else {
                        new.join(tail)
                    };
                    let mut text = path.to_string_lossy().replace('\\', "/");
                    if dir {
                        text.push('/');
                    }
                    Ok(native::Change::Rename(text))
                } else if path.starts_with(&new) {
                    Err(io::Error::other(format!(
                        "An archive item named {name} already exists"
                    )))
                } else {
                    Ok(native::Change::Keep)
                }
            },
            || rep.check(),
        )?;
        if !found {
            return Err(io::Error::other("Archive item no longer exists"));
        }
        Writer::Native(writer).finish()
    })?;
    Ok(format!("Renamed archive item to {name}"))
}

pub(crate) fn create_entry(
    parent: &Path,
    name: &str,
    directory: bool,
    rep: &mut Reporter,
) -> io::Result<String> {
    if monkey_commander_domain::rename::validate_name(name).is_some() {
        return Err(io::Error::other("Invalid folder name"));
    }
    let (archive, folder, format) =
        update_target(parent).ok_or_else(|| io::Error::other("Archive unavailable"))?;
    let target = folder.join(name);
    let member_name = target
        .to_str()
        .ok_or(io::ErrorKind::InvalidInput)?
        .replace('\\', "/");
    if crate::zip::safe_member_path(&member_name).as_ref() != Some(&target) {
        return Err(io::Error::other("Invalid archive folder path"));
    }
    rewrite(&archive, format, rep, |mut writer, rep| {
        let mut parent_exists = folder.as_os_str().is_empty();
        native::copy_entries(
            &archive,
            &mut writer,
            |raw, is_dir| {
                if let Some(path) = crate::zip::safe_member_path(raw) {
                    if path.starts_with(&target) {
                        return Err(io::Error::other(format!(
                            "An archive item named {name} already exists"
                        )));
                    }
                    if !is_dir && folder.starts_with(&path) {
                        return Err(io::Error::other("An archive file occupies the parent path"));
                    }
                    if path.starts_with(&folder) {
                        parent_exists = true;
                    }
                }
                Ok(true)
            },
            || rep.check(),
        )?;
        if !parent_exists {
            return Err(io::Error::other("Parent folder no longer exists"));
        }
        let mut writer = Writer::Native(writer);
        let time = Some(std::time::SystemTime::now());
        if directory {
            writer.add_dir(&member_name, time)?;
        } else {
            writer.add_file(&member_name, &mut tempfile::tempfile()?, time, |_| {
                rep.check()
            })?;
        }
        writer.finish()
    })?;
    Ok(format!("Created “{name}” in archive"))
}

pub(crate) fn move_members(
    archive: &Path,
    sources: &[PathBuf],
    dest: &Path,
    rep: &mut Reporter,
) -> io::Result<String> {
    use std::collections::BTreeSet;
    let selected = selection(archive, sources)?;
    let (_, folder, format) = update_target(dest)
        .filter(|(a, _, _)| a == archive)
        .ok_or_else(|| io::Error::other("Choose a folder in the same archive"))?;
    let mut targets = BTreeSet::new();
    let mut parents = BTreeSet::new();
    for old in &selected {
        let parent = old.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if parent == folder || folder.starts_with(old) {
            return Err(io::Error::other(
                "Choose another folder outside the selected items",
            ));
        }
        if !targets.insert(folder.join(old.file_name().ok_or(io::ErrorKind::InvalidInput)?)) {
            return Err(io::Error::other("Selected items have conflicting names"));
        }
        if !parent.as_os_str().is_empty() {
            parents.insert(parent.to_owned());
        }
    }
    rewrite(archive, format, rep, |mut writer, rep| {
        let mut found = BTreeSet::new();
        let mut folder_exists = folder.as_os_str().is_empty();
        native::transform_entries(
            archive,
            &mut writer,
            |raw, dir| {
                let Some(path) = crate::zip::safe_member_path(raw) else {
                    return Ok(native::Change::Keep);
                };
                if folder.starts_with(&path) && !dir {
                    return Err(io::Error::other("Destination path contains a file"));
                }
                if path.starts_with(&folder) {
                    folder_exists = true;
                }
                if path.ancestors().any(|p| targets.contains(p)) {
                    return Err(io::Error::other(format!(
                        "Destination already contains {}",
                        path.display()
                    )));
                }
                if let Some(old) = path.ancestors().find(|p| selected.contains(*p)) {
                    found.insert(old.to_owned());
                    let mut new = folder.join(old.file_name().ok_or(io::ErrorKind::InvalidInput)?);
                    let tail = path.strip_prefix(old).map_err(io::Error::other)?;
                    if !tail.as_os_str().is_empty() {
                        new.push(tail);
                    }
                    let mut text = new.to_string_lossy().replace('\\', "/");
                    if dir {
                        text.push('/');
                    }
                    return Ok(native::Change::Rename(text));
                }
                for ancestor in path.ancestors() {
                    parents.remove(ancestor);
                }
                Ok(native::Change::Keep)
            },
            || rep.check(),
        )?;
        if !folder_exists || found != selected {
            return Err(io::Error::other(
                "The destination folder or a selected item no longer exists",
            ));
        }
        let mut writer = Writer::Native(writer);
        for parent in parents {
            writer.add_dir(&parent.to_string_lossy().replace('\\', "/"), None)?;
        }
        writer.finish()
    })?;
    Ok(format!("Moved {} selected archive item(s)", selected.len()))
}

pub(crate) fn save_edit(
    member: &Path,
    copy: &Path,
    original: &str,
    edited: &str,
    rep: &mut Reporter,
) -> io::Result<String> {
    use std::io::{Read, Seek, Write};
    let meta = fs::symlink_metadata(copy)?;
    if !meta.is_file() || crate::stdfs::is_link(&meta) {
        return Err(io::Error::other("Expected a regular edited file"));
    }
    let mut input = fs::File::open(copy)?;
    let mut snapshot = tempfile::tempfile()?;
    let mut buf = [0u8; 65536];
    loop {
        rep.check()?;
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        snapshot.write_all(&buf[..n])?;
    }
    snapshot.rewind()?;
    if crate::duplicates::hash_stream(&mut snapshot, &rep.cancel)? != edited {
        return Err(io::Error::other(
            "The temporary copy changed again before saving",
        ));
    }
    snapshot.rewind()?;
    replace_content(member, original, &mut snapshot, meta.modified().ok(), rep)
}

pub fn save_text(
    member: &Path,
    original: &str,
    edited: &str,
    rep: &mut Reporter,
) -> io::Result<String> {
    use std::io::{Seek, Write};
    let original_hash = crate::duplicates::hash_stream(&mut original.as_bytes(), &rep.cancel)?;
    let mut snapshot = tempfile::tempfile()?;
    snapshot.write_all(edited.as_bytes())?;
    snapshot.rewind()?;
    replace_content(
        member,
        &original_hash,
        &mut snapshot,
        Some(std::time::SystemTime::now()),
        rep,
    )
}

fn replace_content(
    member: &Path,
    original: &str,
    snapshot: &mut fs::File,
    modified: Option<std::time::SystemTime>,
    rep: &mut Reporter,
) -> io::Result<String> {
    let (archive, path, format) =
        update_target(member).ok_or_else(|| io::Error::other("Archive unavailable"))?;
    rewrite(&archive, format, rep, |mut writer, rep| {
        if super::member_sha256(&archive, &path, &rep.cancel)? != original {
            return Err(io::Error::other(
                "The archived file has changed since you opened it.",
            ));
        }
        let mut matches = 0;
        native::copy_entries(
            &archive,
            &mut writer,
            |raw, dir| {
                if crate::zip::safe_member_path(raw).as_deref() == Some(&path) {
                    if dir || matches > 0 {
                        return Err(io::Error::other("Ambiguous archive member"));
                    }
                    matches += 1;
                    Ok(false)
                } else {
                    Ok(true)
                }
            },
            || rep.check(),
        )?;
        if matches != 1 {
            return Err(io::Error::other("Archive member no longer exists"));
        }
        let mut writer = Writer::Native(writer);
        writer.add_file(
            &path.to_string_lossy().replace('\\', "/"),
            snapshot,
            modified,
            |_| rep.check(),
        )?;
        writer.finish()
    })?;
    Ok(format!("Saved changes to {}", member.display()))
}
