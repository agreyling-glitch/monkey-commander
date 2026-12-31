//! F5/F6 over a remote connection. Plan once, retain exact leaf targets for retries,
//! and only remove an individual source whose content was confirmed at both ends.
use super::*;
#[cfg(target_os = "linux")]
use crate::fsops::linux_smb;
use crate::{archive::disk::RemoteImages, duplicates::hash_stream, safety};
use monkey_commander_core::job::{FileResult, FileStatus as Status, RetryPlan};
use monkey_commander_domain::{OpSpec, paths::parent_of};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Seek;

mod names;

pub fn copy_with_verification(
    sources: &[PathBuf],
    dest: &Path,
    overwrite: bool,
    verify: bool,
    rep: &mut Reporter,
) -> Result<String, String> {
    start(sources, dest, overwrite, verify, false, rep)
}

#[derive(Default)]
struct Plan {
    files: Vec<FileResult>,
    disks: RemoteImages,
    // Entries in the queue must keep their real archive paths, not a temporary path.
    extracted: HashMap<PathBuf, PathBuf>,
    temp: Option<tempfile::TempDir>,
}

fn target_kind(dst: &Loc) -> io::Result<Option<Kind>> {
    match dst {
        Loc::Remote(Node::Ftp(ftp)) => ftp
            .entry()?
            .map(|s| {
                if s.is_link {
                    Ok(Kind::Link)
                } else if s.is_dir {
                    Ok(Kind::Dir)
                } else {
                    Ok(Kind::File(s.len))
                }
            })
            .transpose(),
        Loc::Local(p) => {
            check_target(p)?;
            dst.kind()
        }
        _ => dst.kind(),
    }
}

// Match the FTP publication checks, including case aliases. Do not fold SFTP
// names: its server may legitimately store two files differing only in case.
fn comparison_path(path: &Path) -> PathBuf {
    #[cfg(target_os = "linux")]
    if linux_smb::on_share(path) {
        return PathBuf::from(path.to_string_lossy().to_lowercase());
    }
    if let Some((mut site, name)) = remote::split(path) {
        site.host.make_ascii_lowercase();
        return match site.protocol {
            remote::Protocol::Ftp | remote::Protocol::Ftps | remote::Protocol::Mtp => {
                site.path(&name.to_lowercase())
            }
            _ => site.path(&name),
        };
    }
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_owned()
    }
}

#[cfg(target_os = "linux")]
fn check_smb_pair(source: &Path, target: &Path) -> io::Result<()> {
    if !linux_smb::on_share(source) && !linux_smb::on_share(target) {
        return Ok(());
    }
    for path in [source, target] {
        linux_smb::check_item(path).map_err(io::Error::other)?;
        linux_smb::check_mount(path)?;
        if path.to_str().is_none() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if !remote::is_remote(source) && !remote::is_d64_view(source) && !crate::archive::is_member(source) {
        check_target(source)?;
        let meta = source.symlink_metadata()?;
        if !meta.is_file() && !meta.is_dir() {
            return Err(io::ErrorKind::Unsupported.into());
        }
    }
    Ok(())
}

// An Ultimate exposes multiple volumes through the same FTP connection.
// Cross-volume moves need a full leaf plan, including for empty directories.
fn can_rename(source: &Path, target: &Path) -> bool {
    let (Some((a, from)), Some((b, to))) = (remote::split(source), remote::split(target)) else {
        return false;
    };
    if a != b {
        return false;
    }
    let from = from.split('/').nth(1).unwrap_or_default();
    let to = to.split('/').nth(1).unwrap_or_default();
    if from.eq_ignore_ascii_case(to) {
        return true;
    }
    match a.protocol {
        remote::Protocol::Mtp => false,
        remote::Protocol::Ftp | remote::Protocol::Ftps => {
            let volume = |name: &str| {
                name.eq_ignore_ascii_case("SD") || name.to_ascii_uppercase().starts_with("USB")
            };
            !volume(from) && !volume(to) && !crate::ftp::is_ultimate(&a)
        }
        _ => true,
    }
}

impl Plan {
    fn extract(&mut self, source: &Path, rep: &mut Reporter) -> io::Result<Loc> {
        if self.temp.is_none() {
            self.temp = Some(tempfile::tempdir()?);
        }
        let root = self
            .temp
            .as_ref()
            .unwrap()
            .path()
            .join(self.extracted.len().to_string());
        crate::archive::extract_to(source, &root, false, rep)?;
        self.extracted.insert(source.to_owned(), root.clone());
        Ok(Loc::Local(root))
    }

    fn source(&mut self, source: &Path, rep: &mut Reporter) -> io::Result<Loc> {
        if let Some(path) = self.extracted.get(source) {
            return Ok(Loc::Local(path.clone()));
        }
        let src = copy_source(source, &mut self.disks, rep)?;
        if src.archive_source().is_some() {
            self.extract(source, rep)
        } else {
            Ok(src)
        }
    }

    fn collect(
        &mut self,
        src: Loc,
        (source, target): (PathBuf, PathBuf),
        listed: Option<Kind>,
        mv: bool,
        overwrite: bool,
        rep: &Reporter,
    ) -> io::Result<()> {
        rep.check()?;
        let kind = match listed {
            Some(kind) => kind,
            None => src.kind()?.ok_or(io::ErrorKind::NotFound)?,
        };
        let mut status = Status::Waiting;
        if kind == Kind::Dir {
            let fast_move = mv && can_rename(&source, &target);
            let existing = if mv {
                loc(&target)?.kind()?.is_some()
            } else {
                false
            };
            if mv && existing && !overwrite {
                status = Status::Skipped;
            } else if !fast_move || existing {
                // LIST already includes type and size. A fresh FTP lstat for
                // each child would repeatedly list this entire directory.
                let children: Vec<_> = match &src {
                    // Never turn an undecodable local name into a different
                    // source when planning a move to or from a share.
                    #[cfg(target_os = "linux")]
                    Loc::Local(p) if linux_smb::on_share(&source) || linux_smb::on_share(&target) => {
                        fs::read_dir(p)?.map(|entry| {
                            let name = entry?.file_name().into_string().map_err(|_| io::ErrorKind::InvalidData)?;
                            Ok((name, None))
                        }).collect::<io::Result<_>>()?
                    }
                    Loc::Remote(node) => node
                        .list(&rep.cancel)?
                        .into_iter()
                        .map(|(name, stat)| {
                            let kind = match (stat.is_link, stat.is_dir) {
                                (true, true) => Kind::Link,
                                (false, true) => Kind::Dir,
                                _ => Kind::File(stat.len),
                            };
                            (name, Some(kind))
                        })
                        .collect(),
                    _ => src.names()?.into_iter().map(|name| (name, None)).collect(),
                };
                if !children.is_empty() {
                    for (name, listed) in children {
                        net::check_entry_name(&name)?;
                        let to = if remote::is_remote(&target) {
                            join(&target, &name)
                        } else {
                            download_child(&target, &name)?
                        };
                        let child = src.child(&name)?;
                        let from = join(&source, &name);
                        if self.extracted.contains_key(&source) {
                            self.extracted.insert(from.clone(), child.label());
                        }
                        self.collect(child, (from, to), listed, mv, overwrite, rep)?;
                    }
                    return Ok(());
                }
            }
        } else if kind == Kind::Link {
            status = Status::Skipped;
        }
        self.files.push(FileResult {
            source,
            target,
            bytes: if let Kind::File(len) = kind { len } else { 0 },
            folder: kind == Kind::Dir,
            status,
            detail: String::new(),
        });
        Ok(())
    }
}

pub(super) fn start(
    sources: &[PathBuf],
    dest: &Path,
    overwrite: bool,
    verify: bool,
    mv: bool,
    rep: &mut Reporter,
) -> Result<String, String> {
    safety::check_file(dest, overwrite)?;
    let mut plan = Plan::default();
    let mut targets = HashSet::new();
    let duplicate = |path: &Path| {
        trf!(
            "Несколько объектов будут перемещены в «{}». Перемещайте их отдельно.",
            "Several items would move to “{}”. Move them separately.",
            name_of(path)
        )
    };
    let pairs = pairs(sources, dest)?;
    let base = pairs.first().and_then(|(_, target)| remote::parent(target));
    for (source, target) in pairs {
        rep.check().map_err(|e| err_msg(e, &source))?;
        #[cfg(target_os = "linux")]
        check_smb_pair(&source, &target).map_err(|e| err_msg(e, &source))?;
        let destination = comparison_path(&target);
        if mv {
            safety::check_removal(&source)?;
            if !targets.insert(destination.clone()) {
                return Err(duplicate(&target));
            }
        }
        if same(&source, &target) && mv {
            continue;
        }
        if destination.starts_with(comparison_path(&source)) {
            return Err(trf!(
                "Нельзя копировать «{}» в себя",
                "Cannot transfer “{}” into itself",
                name_of(&source)
            ));
        }
        let src = plan.source(&source, rep).map_err(|e| err_msg(e, &source))?;
        plan.collect(src, (source.clone(), target), None, mv, overwrite, rep)
            .map_err(|e| err_msg(e, &source))?;
    }
    // Case-sensitive sources can also contain collisions below a single
    // selected folder. Never remove a source only to overwrite its copy later.
    if mv {
        targets.clear();
        for file in &plan.files {
            if !targets.insert(comparison_path(&file.target)) {
                return Err(duplicate(&file.target));
            }
        }
    }
    drop(targets);
    if let Some(base) = base {
        names::review(&mut plan.files, &base, sources, overwrite, mv, rep)?;
    }
    let selected = (0..plan.files.len()).collect();
    execute(plan, sources, selected, overwrite, verify || mv, mv, rep)
}

/// Move receipts refer to individual files or empty folders. Never expand
/// an occupied original into a destination folder or undo newly added children.
#[cfg(target_os = "linux")]
pub(crate) fn undo_smb_move(from: &Path, to: &Path, rep: &mut Reporter) -> Result<(), String> {
    check_smb_pair(from, to).map_err(|e| err_msg(e, from))?;
    let src = loc(from).map_err(|e| err_msg(e, from))?;
    let kind = src.kind().map_err(|e| err_msg(e, from))?;
    if matches!(kind, None | Some(Kind::Link)) {
        rep.skipped += 1;
        return Ok(());
    }
    let file = FileResult {
        source: from.to_owned(),
        target: to.to_owned(),
        bytes: if let Some(Kind::File(len)) = kind { len } else { 0 },
        folder: kind == Some(Kind::Dir),
        status: Status::Waiting,
        detail: String::new(),
    };
    let plan = Plan { files: vec![file], ..Default::default() };
    execute(plan, &[from.to_owned()], vec![0], false, true, true, rep).map(drop)
}

fn operation(spec: &OpSpec) -> Result<(&[PathBuf], bool, bool), String> {
    match spec {
        OpSpec::Copy {
            sources, overwrite, ..
        } => Ok((sources, *overwrite, false)),
        OpSpec::Move {
            sources, overwrite, ..
        } => Ok((sources, *overwrite, true)),
        _ => Err(tr!("Нет файлов для повтора", "No files to retry").into()),
    }
}

pub(crate) fn retry(
    spec: &OpSpec,
    retry: RetryPlan,
    verify: bool,
    rep: &mut Reporter,
) -> Result<String, String> {
    let (sources, overwrite, mv) = operation(spec)?;
    let mut selected = retry.selected;
    selected.retain(|&i| retry.files.get(i).is_some_and(|f| f.status.incomplete()));
    selected.sort_unstable();
    selected.dedup();
    let plan = Plan {
        files: retry.files,
        ..Default::default()
    };
    execute(plan, sources, selected, overwrite, verify || mv, mv, rep)
}

fn matched(mv: bool) -> (Status, &'static str) {
    if mv {
        (
            Status::SourceKept,
            tr!(
                "Копия совпадает. Исходный файл оставлен на месте.",
                "Destination matches. The source was kept after reconnection."
            ),
        )
    } else {
        (
            Status::Verified,
            tr!(
                "Копия совпадает. Повторная отправка не нужна.",
                "Destination matches. No second upload was needed."
            ),
        )
    }
}

// An ambiguous final reply is never permission to remove a source or overwrite
// unexpected data. Recheck on the review worker and once more if still pending.
fn recheck(src: &Loc, dst: &Loc, rep: &Reporter) -> io::Result<bool> {
    match target_kind(dst)? {
        None => Ok(false),
        Some(Kind::File(_)) => {
            if hash_stream(&mut src.reader()?, &rep.cancel)?
                == hash_stream(&mut dst.reader()?, &rep.cancel)?
            {
                Ok(true)
            } else {
                Err(io::Error::other(tr!(
                    "Файл назначения отличается. Проверьте обе копии.",
                    "Destination differs. Inspect both files before starting a new transfer."
                )))
            }
        }
        _ => Err(io::ErrorKind::AlreadyExists.into()),
    }
}

/// Read-only reconciliation, never a transfer or a source deletion.
pub fn review(
    spec: &OpSpec,
    mut files: Vec<FileResult>,
    rep: &mut Reporter,
) -> Result<String, String> {
    let (_, overwrite, mv) = operation(spec)?;
    let mut plan = Plan::default();
    for file in files.iter_mut().filter(|f| f.status.incomplete()) {
        rep.check().map_err(|e| err_msg(e, &file.source))?;
        safety::check_file(&file.target, overwrite)?;
        if mv {
            safety::check_removal(&file.source)?;
        }
        let dst = loc(&file.target).map_err(|e| err_msg(e, &file.target))?;
        if file.status == Status::Unconfirmed {
            let src = plan
                .source(&file.source, rep)
                .map_err(|e| err_msg(e, &file.source))?;
            if recheck(&src, &dst, rep).map_err(|e| err_msg(e, &file.target))? {
                let (status, detail) = matched(mv);
                file.status = status;
                // Retain any recovery folder or backup location reported by FTP.
                file.detail = format!("{detail} {}", file.detail);
            }
        }
    }
    rep.plan(files);
    Ok(String::new())
}

fn ensure_parent(path: &Path, created: &mut HashSet<PathBuf>) -> io::Result<()> {
    if let Some(parent) = parent_of(path).filter(|p| !p.as_os_str().is_empty()) {
        if created.insert(parent.clone()) {
            let folder = loc(&parent)?;
            if let Loc::Local(ref p) = folder {
                check_target(p)?;
            }
            if !folder.is_dir() {
                folder.mkdir_all()?;
            }
        }
    }
    Ok(())
}

fn execute(
    mut plan: Plan,
    roots: &[PathBuf],
    selected: Vec<usize>,
    overwrite: bool,
    verify: bool,
    mv: bool,
    rep: &mut Reporter,
) -> Result<String, String> {
    let files = std::mem::take(&mut plan.files);
    rep.total = rep.done + selected.iter().map(|&i| files[i].bytes).sum::<u64>();
    rep.plan(files.clone());
    rep.tick(true);
    let mut created = HashSet::new();
    let mut empty = HashSet::new();
    let mut done = 0;
    for index in selected {
        let f = &files[index];
        rep.check().map_err(|e| err_msg(e, &f.source))?;
        rep.current = name_of(&f.source);
        let before = rep.done;
        let mut failure = if f.status == Status::Unconfirmed {
            Status::Unconfirmed
        } else {
            Status::Failed
        };
        let result = (|| -> io::Result<(Status, &'static str)> {
            if f.status == Status::Skipped {
                return Ok((Status::Skipped, ""));
            }
            #[cfg(target_os = "linux")]
            check_smb_pair(&f.source, &f.target)?;
            // A GVfs FUSE mount may offer neither atomic replacement nor
            // no-replace renames. Only publish new names on a share.
            #[cfg(target_os = "linux")]
            let overwrite = overwrite && !linux_smb::on_share(&f.target);
            safety::check_file(&f.target, overwrite).map_err(io::Error::other)?;
            if mv {
                safety::check_removal(&f.source).map_err(io::Error::other)?;
            }
            let src = plan.source(&f.source, rep)?;
            let dst = loc(&f.target)?;
            if f.status == Status::Unconfirmed {
                failure = Status::Unconfirmed;
                if recheck(&src, &dst, rep)? {
                    return Ok(matched(mv));
                }
                failure = Status::Failed;
            }
            ensure_parent(&f.target, &mut created)?;
            let existing = target_kind(&dst)?;
            if existing.is_some()
                && ((!overwrite && (!f.folder || mv)) || matches!(existing, Some(Kind::Link)))
            {
                return Ok((
                    Status::Skipped,
                    tr!("Файл уже существует.", "Destination already exists."),
                ));
            }
            rep.check()?;
            if mv
                && existing.is_none()
                && let (Loc::Remote(a), Loc::Remote(b)) = (&src, &dst)
                && a.same_server(b)
                && can_rename(&f.source, &f.target)
            {
                // Never replay a rename with a lost reply.
                safety::check_removal(&f.source).map_err(io::Error::other)?;
                safety::check_file(&f.target, false).map_err(io::Error::other)?;
                let result = match (a, b) {
                    (Node::Ftp(a), Node::Ftp(b)) => {
                        a.check_session()?;
                        b.check_session()?;
                        a.rename_once(b)
                    }
                    _ => a.rename(b),
                };
                if result.is_ok() {
                    rep.moved.push((f.source.clone(), f.target.clone()));
                    return Ok((
                        Status::Moved,
                        tr!("Переименовано на сервере.", "Renamed on the same server."),
                    ));
                }
                failure = Status::Unconfirmed;
                if f.folder || src.kind()?.is_none() || target_kind(&dst)?.is_some() {
                    result?;
                }
                failure = Status::Failed;
            }
            if f.folder {
                if existing.is_none() {
                    dst.mkdir_all()?;
                } else if existing != Some(Kind::Dir) {
                    return Err(io::ErrorKind::NotADirectory.into());
                }
                if mv {
                    rep.check()?;
                    safety::check_removal(&f.source).map_err(io::Error::other)?;
                    if !src.names()?.is_empty() {
                        return Err(io::ErrorKind::DirectoryNotEmpty.into());
                    }
                    remove_once(&src, true)?;
                }
            } else {
                if existing == Some(Kind::Dir) {
                    return Ok((
                        Status::Skipped,
                        tr!("Папка уже существует.", "A folder has that name."),
                    ));
                }
                let replace = overwrite && existing.is_some();
                let verify = verify || replace || f.status == Status::Mismatch;
                #[cfg(target_os = "linux")]
                let verify = verify || linux_smb::on_share(&f.target) || linux_smb::on_share(&f.source);
                rep.file(
                    index,
                    if replace {
                        Status::Staging
                    } else {
                        Status::Copying
                    },
                    "",
                );
                rep.tick(false);
                let expected = copy_file(&src, &dst, f.bytes, replace, verify, index, rep)
                    .map_err(|e| {
                        if crate::ftp::publication_uncertain(&e) {
                            failure = Status::Unconfirmed;
                        } else if e.get_ref().is_some_and(|inner| inner.is::<Mismatch>()) {
                            failure = Status::Mismatch;
                            if replace && matches!(dst, Loc::Remote(Node::Ftp(_)) | Loc::Local(_)) {
                                return io::Error::other(trf!(
                                    "{e} Существующий файл не заменён.",
                                    "{e} The existing destination was not replaced."
                                ));
                            }
                        }
                        e
                    })?;
                if !mv {
                    return Ok((
                        if verify {
                            Status::Verified
                        } else {
                            Status::Copied
                        },
                        "",
                    ));
                }
                failure = Status::Unconfirmed;
                // Publication may have changed the final name or another writer may
                // have replaced it. The source must also still match the sent bytes.
                compare(dst.reader()?, &expected, rep)?;
                if hash_stream(&mut src.reader()?, &rep.cancel)? != expected {
                    failure = Status::SourceKept;
                    return Err(io::Error::other(tr!(
                        "Источник изменился и сохранён.",
                        "Source changed during the move. Both files were kept."
                    )));
                }
                rep.check()?;
                safety::check_removal(&f.source).map_err(io::Error::other)?;
                remove_once(&src, false)?;
            }
            if mv && existing.is_none() {
                rep.moved.push((f.source.clone(), f.target.clone()));
            }
            Ok((if mv { Status::Moved } else { Status::Copied }, ""))
        })();
        match result {
            Ok((status, detail)) => {
                if f.status == Status::Unconfirmed && !f.detail.is_empty() {
                    rep.file(index, status, format!("{detail} {}", f.detail));
                } else {
                    rep.file(index, status, detail);
                }
                if status == Status::Skipped {
                    rep.skipped += 1;
                } else {
                    done += 1;
                }
                if status == Status::Moved {
                    // Only try empty ancestors within the selected tree. Never delete
                    // newly appeared children, skipped files or unrelated siblings.
                    let mut dir = parent_of(&f.source);
                    while let Some(path) = dir {
                        if !roots.iter().any(|root| inside(&path, root))
                            || !empty.insert(path.clone())
                        {
                            break;
                        }
                        dir = parent_of(&path);
                    }
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    && !overwrite
                    && failure == Status::Failed =>
            {
                rep.skipped += 1;
                rep.file(
                    index,
                    Status::Skipped,
                    tr!("Файл уже существует.", "Destination already exists."),
                );
            }
            Err(e) => {
                let error = err_msg(e, &f.source);
                let detail = if f.status == Status::Unconfirmed && !f.detail.contains(&error) {
                    format!("{error} {}", f.detail)
                } else if f.status == Status::Unconfirmed {
                    f.detail.clone()
                } else {
                    error.clone()
                };
                rep.file(index, failure, detail);
                return Err(error);
            }
        }
        if rep.count_bytes {
            rep.done = rep.done.max(before + f.bytes);
        }
        rep.tick(false);
    }
    let mut empty: Vec<_> = empty.into_iter().collect();
    empty.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for path in empty {
        rep.check().map_err(|e| err_msg(e, &path))?;
        safety::check_removal(&path)?;
        let dir = loc(&path).map_err(|e| err_msg(e, &path))?;
        if dir.names().map_err(|e| err_msg(e, &path))?.is_empty() {
            remove_once(&dir, true).map_err(|e| err_msg(e, &path))?;
        }
    }
    rep.done = rep.total;
    rep.tick(true);
    Ok(summary(
        if mv {
            tr!("Перемещено", "Moved")
        } else {
            tr!("Скопировано", "Copied")
        },
        done,
        rep.skipped,
    ))
}

fn remove_once(src: &Loc, folder: bool) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    if let Loc::Local(path) = src {
        linux_smb::check_item(path).map_err(io::Error::other)?;
        linux_smb::check_mount(path)?;
    }
    safety::check_file(&src.label(), true).map_err(io::Error::other)?;
    if let Loc::Remote(Node::Ftp(ftp)) = src {
        ftp.check_session()?;
        if folder {
            ftp.release_dir()
        } else {
            ftp.unlink_once()
        }
    } else if folder {
        src.remove_dir()
    } else {
        src.remove_file()
    }
}

#[derive(Debug)]
pub(super) struct Mismatch;
impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(tr!(
            "Контрольные суммы SHA-256 не совпадают.",
            "SHA-256 checksum mismatch."
        ))
    }
}
impl std::error::Error for Mismatch {}

fn compare(mut reader: impl Read, expected: &str, rep: &Reporter) -> io::Result<()> {
    if hash_stream(&mut reader, &rep.cancel)? != expected {
        return Err(io::Error::new(io::ErrorKind::InvalidData, Mismatch));
    }
    rep.check()
}

pub(super) fn copy_file(
    src: &Loc,
    dst: &Loc,
    size: u64,
    overwrite: bool,
    verify: bool,
    index: usize,
    rep: &mut Reporter,
) -> io::Result<String> {
    let mut digest = String::new();
    copy_content(
        Input::File(src, size),
        dst,
        Policy::Transfer { overwrite, verify },
        index,
        rep,
        &mut digest,
    )?;
    Ok(digest)
}

/// An online file is already bounded and validated by the downloader. Never
/// resolve its queue label as a local path, including during retry.
pub(super) enum Input<'a> {
    File(&'a Loc, u64),
    Download(&'a Path, Vec<u8>),
}

pub(super) enum Policy<'a> {
    Transfer {
        overwrite: bool,
        verify: bool,
    },
    /// Only newly created, verified files. Check both pinned logins on the
    /// data connections and again before publishing the staged file.
    Edition(&'a dyn Fn() -> Result<(), String>),
    /// Bind both sides of a restore to the reviewed hashes. The original
    /// content (if any) was already saved to a verified recovery snapshot.
    Restore {
        original: Option<&'a str>,
        expected: &'a str,
        check: &'a dyn Fn(bool) -> Result<(), String>,
    },
}

/// Keep the digest of the sent bytes even if FTP loses the final rename reply.
pub(super) fn copy_content(
    src: Input<'_>,
    dst: &Loc,
    policy: Policy<'_>,
    index: usize,
    rep: &mut Reporter,
    digest: &mut String,
) -> io::Result<()> {
    let (overwrite, verify) = match policy {
        Policy::Transfer { overwrite, verify } => (overwrite, verify),
        Policy::Edition(_) => (false, true),
        Policy::Restore { original, .. } => (original.is_some(), true),
    };
    let access = |publishing| match policy {
        Policy::Transfer { .. } => Ok(()),
        Policy::Edition(check) => check().map_err(io::Error::other),
        Policy::Restore { check, .. } => check(publishing).map_err(io::Error::other),
    };
    let (size, label) = match &src {
        Input::File(loc, size) => (*size, loc.label()),
        Input::Download(label, bytes) => (bytes.len() as u64, label.to_path_buf()),
    };
    let network = matches!(
        src,
        Input::File(Loc::Remote(Node::Sftp(_) | Node::Ftp(_)), _)
    );
    #[cfg(windows)]
    let downloaded = network
        || matches!(policy, Policy::Restore { .. })
        || matches!(
            src,
            Input::File(Loc::DiskMember { .. }, _) | Input::Download(..)
        );
    let open = move || -> io::Result<Box<dyn Read + Send>> {
        match src {
            Input::File(loc, _) => loc.reader(),
            Input::Download(_, bytes) => Ok(Box::new(io::Cursor::new(bytes))),
        }
    };
    let send = |mut input: Box<dyn Read + Send>,
                out: &mut dyn Write,
                rep: &mut Reporter|
     -> io::Result<(String, u64)> {
        let mut hash = Sha256::new();
        let mut buf = vec![0; 256 * 1024];
        let mut copied = 0;
        loop {
            rep.check()?;
            let n = match input.read(&mut buf) {
                Ok(n) => n,
                Err(e)
                    if e.kind() == io::ErrorKind::UnexpectedEof
                        && size != 0
                        && copied == size
                        && network =>
                {
                    0
                }
                Err(e) => return Err(e),
            };
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            copied += n as u64;
            if rep.count_bytes {
                rep.done += n as u64;
            }
            rep.tick(false);
        }
        if size != 0 && size != copied {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                tr!(
                    "Размер файла изменился во время передачи",
                    "File size changed during transfer"
                ),
            ));
        }
        out.flush()?;
        rep.check()?;
        use std::fmt::Write as _;
        let mut hex = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(hex, "{byte:02X}").unwrap();
        }
        if let Policy::Restore { expected, .. } = policy
            && hex != expected
        {
            return Err(io::Error::new(io::ErrorKind::InvalidData, Mismatch));
        }
        Ok((hex, copied))
    };
    let check = |rep: &mut Reporter| {
        rep.current = trf!("Проверка · {}", "Verifying · {}", name_of(&label));
        rep.file(index, Status::Verifying, "");
        rep.tick(true);
    };
    match dst {
        Loc::DiskMember { .. } => return Err(io::ErrorKind::PermissionDenied.into()),
        #[cfg(target_os = "linux")]
        Loc::Local(p) if linux_smb::on_share(p) && matches!(policy, Policy::Transfer { .. }) => {
            if overwrite { return Err(io::ErrorKind::AlreadyExists.into()); }
            let input = open()?;
            linux_smb::check_item(p).map_err(io::Error::other)?;
            linux_smb::check_mount(p)?;
            check_target(p)?;
            safety::check_file(p, false).map_err(io::Error::other)?;
            rep.check()?;
            // GVfs may not implement hard links, read/write handles or
            // RENAME_NOREPLACE. Exclusive creation cannot replace another
            // client's file. Close the writer before verifying over SMB.
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(p)?;
            let sent = send(input, &mut file, rep).and_then(|result| {
                linux_smb::finish_write(file)?;
                Ok(result)
            });
            (*digest, _) = sent.map_err(|e| io::Error::other(trf!(
                "{e} Проверьте неполный файл «{}» в общей папке.",
                "{e} Check the share for an incomplete file named “{}”.",
                name_of(p)
            )))?;
            check(rep);
            compare(dst.reader()?, digest, rep)?;
        }
        Loc::Local(p) => {
            access(false)?;
            write_staged(p, overwrite, |file, staging| {
                #[cfg(windows)]
                if downloaded {
                    mark_download(staging, file)?;
                }
                #[cfg(not(windows))]
                let _ = staging;
                (*digest, _) = send(open()?, file, rep)?;
                if verify {
                    check(rep);
                    file.rewind()?;
                    compare(file, digest, rep)?;
                }
                safety::check_file(p, overwrite).map_err(io::Error::other)?;
                access(true)?;
                rep.check()
            })?;
        }
        Loc::Remote(Node::Ftp(target)) => {
            target.write_staged(overwrite, rep, |stage, before, rep| {
                if let Policy::Restore { original, .. } = policy && original != before {
                    return Err(io::Error::other("The destination changed after review. Compare again."));
                }
                access(false)?;
                let mut w = stage.writer()?;
                let input = open()?;
                access(false)?;
                let sent;
                (*digest, sent) = send(input, &mut *w, rep)?;
                w.finish()?;
                // Some Ultimates acknowledge an empty STOR without creating a file.
                // Check the actual byte count, since a reported size of 0 can mean unknown.
                if sent == 0 && stage.entry()?.is_none() {
                    return Err(io::Error::other(tr!(
                        "FTP-сервер не создал пустой файл (0 байт). Исходный файл сохранён, замены не было.",
                        "The FTP server did not create the empty file (0 bytes). The source was kept and no file was replaced."
                    )));
                }
                if verify || before.is_some() {
                    check(rep);
                    compare(stage.reader()?, digest, rep)?;
                }
                access(true)?;
                rep.check()
            })?;
        }
        Loc::Remote(target) => {
            let input = open()?;
            let mut w = target.writer()?;
            (*digest, _) = send(input, &mut *w, rep)?;
            w.finish()?;
            if verify {
                check(rep);
                compare(target.reader()?, digest, rep)?;
            }
        }
    }
    Ok(())
}
