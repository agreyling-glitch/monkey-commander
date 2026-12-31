//! Background file operations (copy / move / delete) with progress and cancellation.

use monkey_commander_domain::{tr, trf};
use monkey_commander_core::job::{Job, Reporter};
use monkey_commander_core::ports::FileOps;
use monkey_commander_core::Waker;
use monkey_commander_domain::{OpSpec, ops::{ArchiveFormat, TrashedItem}};
#[cfg(target_os = "linux")]
pub(crate) mod linux_smb;
#[cfg(target_os = "linux")]
pub(crate) mod linux_trash;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

fn err_msg(e: io::Error, p: &Path) -> String {
    if e.kind() == io::ErrorKind::Interrupted {
        tr!("Отменено", "Cancelled").into()
    } else {
        format!("{}: {}", name_of(p), e)
    }
}

/// Pairs (source, target). A multi-item destination that does not exist is created as a folder.
fn resolve(sources: &[PathBuf], dest: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if sources.len() > 1 && !dest.is_dir() {
        fs::create_dir_all(dest).map_err(|e| format!("{}: {}", dest.display(), e))?;
    }
    let dest_dir = dest.is_dir();
    Ok(sources
        .iter()
        .map(|s| {
            let t = if dest_dir { dest.join(s.file_name().unwrap_or_default()) } else { dest.to_path_buf() };
            (s.clone(), t)
        })
        .collect())
}

fn unique_copy_name(p: &Path) -> PathBuf {
    let parent = p.parent().unwrap_or(Path::new(""));
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let is_dir = p.is_dir();
    for i in 1.. {
        let suffix = if i == 1 { tr!(" - копия", " - copy").to_string() } else { trf!(" - копия ({i})", " - copy ({i})") };
        let cand = if is_dir {
            parent.join(format!("{}{}", name_of(p), suffix))
        } else {
            parent.join(format!("{stem}{suffix}{ext}"))
        };
        if !cand.exists() {
            return cand;
        }
    }
    unreachable!()
}

fn tree_size(p: &Path) -> (u64, u64) {
    #[cfg(target_os = "linux")]
    if linux_smb::check_item(p).is_err() { return (0, 0); }
    if crate::archive::is_member(p) { return (crate::archive::size(p).unwrap_or(0), 1); }
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() && !crate::stdfs::is_link(&m) => {
            let mut acc = (0, 1);
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    let (b, c) = tree_size(&e.path());
                    acc.0 += b;
                    acc.1 += c;
                }
            }
            acc
        }
        Ok(m) => (m.len(), 1),
        Err(_) => (0, 1),
    }
}

fn copy_file(src: &Path, dst: &Path, len: u64, rep: &mut Reporter) -> io::Result<()> {
    if len < 8 * 1024 * 1024 {
        fs::copy(src, dst)?;
        if rep.count_bytes {
            rep.done += len;
        }
        rep.tick(false);
        return Ok(());
    }
    let mut r = File::open(src)?;
    let mut w = File::create(dst)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if rep.check().is_err() {
            drop(w);
            let _ = fs::remove_file(dst);
            return Err(io::Error::new(io::ErrorKind::Interrupted, tr!("Отменено", "Cancelled")));
        }
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        w.write_all(&buf[..n])?;
        if rep.count_bytes {
            rep.done += n as u64;
        }
        rep.tick(false);
    }
    w.flush()?;
    if let Ok(m) = fs::metadata(src) {
        let _ = fs::set_permissions(dst, m.permissions());
    }
    Ok(())
}

fn copy_rec(src: &Path, dst: &Path, overwrite: bool, rep: &mut Reporter) -> io::Result<()> {
    crate::safety::check_file(dst, overwrite).map_err(io::Error::other)?;
    rep.check()?;
    if crate::archive::is_member(src) { return crate::archive::extract_to(src, dst, overwrite, rep); }
    let m = fs::metadata(src)?;
    if m.is_dir() {
        fs::create_dir_all(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_rec(&e.path(), &dst.join(e.file_name()), overwrite, rep)?;
        }
        Ok(())
    } else {
        rep.current = name_of(src);
        if dst.exists() && !overwrite {
            rep.skipped += 1;
            if rep.count_bytes {
                rep.done += m.len();
            }
            rep.tick(false);
            return Ok(());
        }
        rep.tick(false);
        copy_file(src, dst, m.len(), rep)
    }
}

fn remove_file_force(p: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    if linux_smb::on_share(p) {
        // A failed unlink must not change permissions on a shared file.
        return fs::remove_file(p);
    }
    match fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) => {
            if let Ok(m) = fs::metadata(p) {
                let mut perm = m.permissions();
                if perm.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    fs::set_permissions(p, perm)?;
                    return fs::remove_file(p);
                }
            }
            Err(e)
        }
    }
}

fn remove_rec(p: &Path, rep: &mut Reporter) -> io::Result<()> {
    rep.check()?;
    #[cfg(target_os = "linux")]
    linux_smb::check_item(p).map_err(io::Error::other)?;
    let m = fs::symlink_metadata(p)?;
    if m.is_dir() {
        for e in fs::read_dir(p)? {
            remove_rec(&e?.path(), rep)?;
        }
        fs::remove_dir(p)?;
    } else if m.file_type().is_symlink() && fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false) {
        fs::remove_dir(p).or_else(|_| fs::remove_file(p))?;
    } else {
        remove_file_force(p)?;
    }
    rep.done += 1;
    rep.current = name_of(p);
    rep.tick(false);
    Ok(())
}

fn summary(verb: &str, n: usize, skipped: usize) -> String {
    let mut s = format!("{verb}: {}", monkey_commander_domain::format::items_text(n as u64));
    if skipped > 0 {
        s.push_str(&trf!(", пропущено существующих: {skipped}", ", existing skipped: {skipped}"));
    }
    s
}

pub fn start_copy(sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool, waker: Waker) -> Job {
    let title = trf!("Копирование: {}", "Copying: {}", monkey_commander_domain::format::items_text(sources.len() as u64));
    Job::spawn(title, true, waker, move |rep| {
        #[cfg(target_os = "linux")]
        if linux_smb::on_share(&dest) || sources.iter().any(|p| linux_smb::on_share(p)) {
            return crate::xfer::copy(&sources, &dest, overwrite, rep);
        }
        if sources.len() > 1 && sources.iter().any(|p| crate::archive::is_member(p)) {
            crate::safe_write::check_target(&dest).map_err(|e| err_msg(e, &dest))?;
        }
        let pairs = resolve(&sources, &dest)?;
        rep.total = pairs.iter().map(|(s, _)| tree_size(s).0).sum();
        rep.tick(true);
        for (s, t) in &pairs {
            let t = if t == s { unique_copy_name(t) } else { t.clone() };
            if s.is_dir() && t.starts_with(s) {
                return Err(trf!("Нельзя скопировать «{}» в саму себя", "Cannot copy “{}” into itself", name_of(s)));
            }
            copy_rec(s, &t, overwrite, rep).map_err(|e| err_msg(e, s))?;
        }
        Ok(summary(tr!("Скопировано", "Copied"), pairs.len(), rep.skipped))
    })
}

pub fn start_move(sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool, waker: Waker) -> Job {
    let title = trf!("Перемещение: {}", "Moving: {}", monkey_commander_domain::format::items_text(sources.len() as u64));
    #[cfg(target_os = "linux")]
    if linux_smb::on_share(&dest) || sources.iter().any(|p| linux_smb::on_share(p)) {
        return Job::spawn(title, true, waker, move |rep| crate::xfer::move_items(&sources, &dest, overwrite, rep));
    }
    Job::spawn(title, false, waker, move |rep| {
        let pairs = resolve(&sources, &dest)?;
        move_pairs(&pairs, overwrite, rep)
    })
}

/// Undo of a move: each `(current, original)` goes back to `original`. Items whose
/// original place is taken again are skipped, nothing is overwritten.
pub fn start_move_back(pairs: Vec<(PathBuf, PathBuf)>, waker: Waker) -> Job {
    let title = trf!("Отмена перемещения: {}", "Undoing move: {}", monkey_commander_domain::format::items_text(pairs.len() as u64));
    #[cfg(target_os = "linux")]
    if pairs.iter().any(|(a, b)| linux_smb::on_share(a) || linux_smb::on_share(b)) {
        return Job::spawn(title, true, waker, move |rep| undo_transfers(&pairs, rep));
    }
    Job::spawn(title, false, waker, move |rep| {
        for (_, original) in &pairs {
            if let Some(parent) = original.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent).map_err(|e| err_msg(e, parent))?;
                }
            }
        }
        move_pairs(&pairs, false, rep)
    })
}

/// Move every `(source, target)`; records in `rep.moved` the items that landed at a
/// fresh target (not merged into an existing folder), so they can be moved back.
fn move_pairs(pairs: &[(PathBuf, PathBuf)], overwrite: bool, rep: &mut Reporter) -> Result<String, String> {
    rep.total = pairs.len() as u64;
    rep.tick(true);
    let mut moved = 0;
    for (i, (s, t)) in pairs.iter().enumerate() {
        crate::safety::check_removal(s)?;
        crate::safety::check_file(t, overwrite)?;
        rep.check().map_err(|e| err_msg(e, s))?;
        rep.current = name_of(s);
        rep.done = i as u64;
        rep.tick(true);
        if t == s {
            continue;
        }
        if s.symlink_metadata().is_err() {
            // gone since (e.g. undo of a file that was deleted meanwhile)
            rep.skipped += 1;
            continue;
        }
        if s.is_dir() && t.starts_with(s) {
            return Err(trf!("Нельзя переместить «{}» в саму себя", "Cannot move “{}” into itself", name_of(s)));
        }
        let mut merged = false;
        if t.exists() {
            if !overwrite {
                rep.skipped += 1;
                continue;
            }
            if t.is_dir() && s.is_dir() {
                merged = true;
            } else if t.is_dir() {
                fs::remove_dir_all(t).map_err(|e| err_msg(e, t))?;
            } else {
                remove_file_force(t).map_err(|e| err_msg(e, t))?;
            }
        }
        let renamed = !t.exists() && fs::rename(s, t).is_ok();
        if !renamed {
            // different volume or merging into an existing folder
            let copied = copy_rec(s, t, overwrite, rep).map_err(|e| err_msg(e, s));
            if copied.is_err() && !merged {
                // a half-copied target must not be taken for the moved item
                let _ = if t.is_dir() { fs::remove_dir_all(t) } else { fs::remove_file(t) };
            }
            copied?;
            if !merged {
                rep.moved.push((s.clone(), t.clone()));
            }
            crate::safety::check_removal(s)?;
            remove_rec(s, rep).map_err(|e| err_msg(e, s))?;
            rep.done = i as u64 + 1;
        } else {
            rep.moved.push((s.clone(), t.clone()));
        }
        moved += 1;
    }
    rep.done = rep.total;
    rep.tick(true);
    Ok(summary(tr!("Перемещено", "Moved"), moved, rep.skipped))
}

pub fn start_delete(sources: Vec<PathBuf>, waker: Waker) -> Job {
    let title = trf!("Удаление: {}", "Deleting: {}", monkey_commander_domain::format::items_text(sources.len() as u64));
    Job::spawn(title, false, waker, move |rep| {
        #[cfg(target_os = "linux")]
        for path in &sources {
            linux_smb::check_item(path)?;
            if linux_smb::on_share(path) {
                linux_smb::check_mount(path).map_err(|e| err_msg(e, path))?;
                if let Some(parent) = path.parent() {
                    crate::safe_write::check_target(parent).map_err(|e| err_msg(e, parent))?;
                }
            }
        }
        rep.total = sources.iter().map(|s| tree_size(s).1).sum();
        rep.tick(true);
        for s in &sources {
            crate::safety::check_removal(s)?;
            remove_rec(s, rep).map_err(|e| err_msg(e, s))?;
        }
        Ok(summary(tr!("Удалено", "Deleted"), sources.len(), 0))
    })
}

fn pack_rec(z: &mut crate::archive::writer::Writer, src: &Path, name: &str, out: &Path, rep: &mut Reporter) -> io::Result<()> {
    rep.check()?;
    let m = fs::symlink_metadata(src)?;
    if crate::stdfs::is_link(&m) { return Err(io::Error::other(format!("Cannot archive a link: {}", src.display()))); }
    if !m.is_file() && !m.is_dir() { return Err(io::Error::other("Expected a regular file or directory")); }
    if m.is_dir() {
        z.add_dir(name, m.modified().ok())?;
        let mut children: Vec<_> = fs::read_dir(src)?.collect::<io::Result<_>>()?;
        children.sort_by_key(|e| e.file_name());
        for e in children {
            let child = e.path();
            if child == out {
                continue; // never pack the archive into itself
            }
            let cname = format!("{}/{}", name, e.file_name().to_string_lossy());
            pack_rec(z, &child, &cname, out, rep)?;
        }
        Ok(())
    } else {
        rep.current = name_of(src);
        rep.tick(false);
        let mut f = File::open(src)?;
        let cancel = rep.cancel.clone();
        z.add_file(name, &mut f, m.modified().ok(), |n| {
            rep.done += n;
            rep.tick(false);
            if cancel.load(Ordering::Relaxed) {
                Err(io::Error::new(io::ErrorKind::Interrupted, tr!("Отменено", "Cancelled")))
            } else {
                Ok(())
            }
        })
    }
}

/// Publish a new archive only after all inputs and the archive footer have been written.
pub fn start_pack(sources: Vec<PathBuf>, dest: PathBuf, format: ArchiveFormat, encryption: Option<monkey_commander_domain::ops::ArchiveEncryption>, waker: Waker) -> Job {
    let title = trf!("Архивация: {}", "Packing: {}", monkey_commander_domain::format::items_text(sources.len() as u64));
    Job::spawn(title, true, waker, move |rep| {
        rep.total = sources.iter().map(|s| tree_size(s).0).sum();
        rep.tick(true);
        crate::safe_write::create_staged(&dest, |output, stage| {
            let mut writer = crate::archive::writer::Writer::for_pack(output.try_clone()?, format, encryption)?;
            let stage = fs::canonicalize(stage)?;
            for source in &sources {
                let name = name_of(source);
                if crate::stdfs::is_link(&fs::symlink_metadata(source)?) {
                    return Err(io::Error::other(format!("Cannot archive a link: {}", source.display())));
                }
                pack_rec(&mut writer, &fs::canonicalize(source)?, &name, &stage, rep)?;
            }
            writer.finish()?;
            rep.check()
        }).map_err(|e| err_msg(e, &dest))?;
        let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        Ok(trf!("Создан архив «{}» ({})", "Archive “{}” created ({})", name_of(&dest), monkey_commander_domain::format::format_size(size)))
    })
}

/// Extract every entry of `archive` into the folder `dest` (created if missing).
pub fn start_unzip(archive: PathBuf, dest: PathBuf, overwrite: bool, waker: Waker) -> Job {
    let title = trf!("Распаковка: {}", "Extracting: {}", name_of(&archive));
    Job::spawn(title, true, waker, move |rep| {
        let fail = |e: io::Error| format!("{}: {}", name_of(&archive), e);
        crate::archive::passwords::unlock(&archive, &rep.cancel).map_err(fail)?;
        let mut z = crate::archive::Reader::open(&archive, &rep.cancel).map_err(fail)?;
        rep.total = z.entries.iter().map(|e| e.size).sum();
        rep.tick(true);
        crate::safe_write::check_target(&dest).map_err(|e| err_msg(e, &dest))?;
        fs::create_dir_all(&dest).map_err(|e| err_msg(e, &dest))?;
        let mut files = 0usize;
        let mut unsafe_names = 0usize;
        for i in 0..z.entries.len() {
            rep.check().map_err(|e| err_msg(e, &archive))?;
            let Some(rel) = z.entries[i].safe_path() else {
                unsafe_names += 1;
                continue;
            };
            let target = dest.join(&rel);
            if crate::archive::extract_entry(&mut z, i, &target, overwrite, rep)
                .map_err(|e| err_msg(e, &target))?
            {
                files += 1;
            }
        }
        rep.done = rep.total;
        rep.tick(true);
        let mut s = trf!("Распаковано из «{}»: {}", "Extracted from “{}”: {}", name_of(&archive), monkey_commander_domain::format::items_text(files as u64));
        if rep.skipped > 0 {
            s.push_str(&trf!(", пропущено существующих: {}", ", existing skipped: {}", rep.skipped));
        }
        if unsafe_names > 0 {
            s.push_str(&trf!(", пропущено небезопасных путей: {unsafe_names}", ", unsafe paths skipped: {unsafe_names}"));
        }
        Ok(s)
    })
}

/// Move one item to the Windows Recycle Bin.
#[cfg(windows)]
fn recycle_one(p: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW,
    };
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir()?.join(p) };
    // SHFileOperation must run in a single-threaded COM apartment
    com_init();
    // pFrom must be double-NUL terminated
    let shown = abs.display().to_string();
    let plain = shown.strip_prefix(r"\\?\").unwrap_or(&shown);
    let mut from: Vec<u16> = std::ffi::OsStr::new(plain).encode_wide().collect();
    from.push(0);
    from.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE as _;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as _;
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 {
        return Err(io::Error::new(io::ErrorKind::Other, trf!("не удалось переместить в корзину (код {rc:#x})", "failed to move to Recycle Bin (code {rc:#x})")));
    }
    if op.fAnyOperationsAborted != 0 {
        return Err(io::Error::new(io::ErrorKind::Interrupted, tr!("Отменено", "Cancelled")));
    }
    Ok(())
}

/// Initialise COM (STA) once for the current worker thread.
#[cfg(windows)]
fn com_init() {
    use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    thread_local!(static INIT: () = unsafe {
        // S_FALSE / RPC_E_CHANGED_MODE are fine: COM is already usable on this thread
        CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as _);
    });
    INIT.with(|_| ());
}

#[cfg(not(any(windows, target_os = "linux")))]
fn recycle_one(_p: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Whether "delete" can go to the Recycle Bin on this platform.
// An unavailable desktop service must fail the operation, never select permanent deletion.
pub const HAS_RECYCLE_BIN: bool = cfg!(any(windows, target_os = "linux"));

pub fn start_recycle(sources: Vec<PathBuf>, waker: Waker) -> Job {
    let count = monkey_commander_domain::format::items_text(sources.len() as u64);
    let title = if cfg!(target_os = "linux") {
        trf!("Перемещение в корзину: {count}", "Moving {count} to Trash")
    } else {
        trf!("Перемещение в корзину: {count}", "Moving to Recycle Bin: {count}")
    };
    Job::spawn(title, false, waker, move |rep| {
        rep.total = sources.len() as u64;
        rep.tick(true);
        for (i, s) in sources.iter().enumerate() {
            rep.check().map_err(|e| err_msg(e, s))?;
            rep.current = name_of(s);
            rep.done = i as u64;
            rep.tick(true);
            crate::safety::check_removal(s)?;
            #[cfg(target_os = "linux")]
            let item = linux_trash::recycle(s).map_err(|e| err_msg(e, s))?;
            #[cfg(not(target_os = "linux"))]
            let item = {
                recycle_one(s).map_err(|e| err_msg(e, s))?;
                TrashedItem { original: s.clone() }
            };
            rep.recycled(item);
        }
        rep.done = rep.total;
        rep.tick(true);
        let label = if cfg!(target_os = "linux") { tr!("Перемещено в корзину", "Moved to Trash") }
            else { tr!("Перемещено в корзину", "Moved to Recycle Bin") };
        Ok(summary(label, sources.len(), 0))
    })
}

/// Absolute path as Windows shell APIs see it (no `\\?\` prefix).
#[cfg(windows)]
fn shell_path(p: &Path) -> io::Result<String> {
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir()?.join(p) };
    let shown = abs.display().to_string();
    Ok(shown.strip_prefix(r"\\?\").unwrap_or(&shown).to_string())
}

/// Parse a Recycle Bin `$I…` index file: (original path, deletion FILETIME).
#[cfg(windows)]
fn parse_recycle_index(data: &[u8]) -> Option<(String, u64)> {
    let u64_at = |o: usize| data.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    let version = u64_at(0)?;
    let deleted = u64_at(16)?;
    let units: Vec<u16> = match version {
        // Vista … 8.1: fixed MAX_PATH buffer
        1 => data.get(24..24 + 520)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(),
        // Windows 10+: length-prefixed (in UTF-16 units, including the NUL)
        2 => {
            let len = u32::from_le_bytes(data.get(24..28)?.try_into().ok()?) as usize;
            data.get(28..28 + len * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
        }
        _ => return None,
    };
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    Some((String::from_utf16_lossy(&units[..end]), deleted))
}

/// Put an item recycled from `original` back where it was.
#[cfg(windows)]
fn unrecycle_one(original: &Path) -> io::Result<()> {
    let target = shell_path(original)?;
    let target_path = PathBuf::from(&target);
    if target_path.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, tr!("на этом месте уже есть файл с таким именем", "a file with this name already exists at this location")));
    }
    let root = target_path
        .ancestors()
        .last()
        .map(Path::to_path_buf)
        .filter(|r| !r.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr!("не удалось определить диск", "failed to determine the drive")))?;
    let bin = root.join("$Recycle.Bin");
    let want = target.to_lowercase();
    // newest matching entry wins: the same path may have been deleted several times
    let mut best: Option<(u64, PathBuf)> = None;
    // one subfolder per user SID; folders of other users are not readable and are skipped
    for user in fs::read_dir(&bin).into_iter().flatten().flatten() {
        for e in fs::read_dir(user.path()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with("$I") {
                continue;
            }
            let Ok(data) = fs::read(e.path()) else { continue };
            let Some((orig, deleted)) = parse_recycle_index(&data) else { continue };
            if orig.to_lowercase() == want && best.as_ref().map_or(true, |(t, _)| deleted > *t) {
                best = Some((deleted, e.path()));
            }
        }
    }
    let (_, index) = best.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr!("не найдено в корзине", "not found in Recycle Bin")))?;
    let data_name = format!("$R{}", &index.file_name().unwrap().to_string_lossy()[2..]);
    let data = index.with_file_name(data_name);
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(&data, &target_path)?;
    let _ = fs::remove_file(&index);
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn unrecycle_one(_p: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Restore only items the desktop accepted from [`start_recycle`].
pub fn start_unrecycle(items: Vec<TrashedItem>, waker: Waker) -> Job {
    let count = monkey_commander_domain::format::items_text(items.len() as u64);
    let title = if cfg!(target_os = "linux") {
        trf!("Восстановление из корзины: {count}", "Restoring {count} from Trash")
    } else {
        trf!("Восстановление из корзины: {count}", "Restoring from Recycle Bin: {count}")
    };
    Job::spawn(title, false, waker, move |rep| {
        rep.total = items.len() as u64;
        rep.tick(true);
        let mut errors = Vec::new();
        #[cfg(target_os = "linux")]
        let index = linux_trash::TrashIndex::load(&items, rep).map_err(|e| e.to_string())?;
        for (i, item) in items.iter().enumerate() {
            let p = &item.original;
            rep.check().map_err(|e| err_msg(e, p))?;
            rep.current = name_of(p);
            rep.done = i as u64;
            rep.tick(true);
            #[cfg(target_os = "linux")]
            let result = index.restore(item);
            #[cfg(not(target_os = "linux"))]
            let result = unrecycle_one(p);
            if let Err(e) = result {
                errors.push(err_msg(e, p));
            }
        }
        rep.done = rep.total;
        rep.tick(true);
        let restored = items.len() - errors.len();
        match errors.first() {
            None => Ok(summary(tr!("Восстановлено", "Restored"), restored, 0)),
            Some(first) if errors.len() == 1 && restored == 0 => Err(trf!("Не удалось восстановить {first}", "Failed to restore {first}")),
            Some(first) => Err(trf!(
                "Восстановлено: {}, не удалось: {} ({first})", "Restored: {}, failed: {} ({first})",
                monkey_commander_domain::format::items_text(restored as u64),
                errors.len()
            )),
        }
    })
}

/// Placeholder shown in the empty "external editor" settings field.
pub fn default_editor_hint() -> &'static str {
    if cfg!(windows) {
        "notepad.exe"
    } else {
        tr!("$VISUAL / $EDITOR или системная программа", "$VISUAL / $EDITOR or the system program")
    }
}

/// Splits a command line into words; double quotes group words with spaces.
fn split_command(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in cmd.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Opens `path` in an external text editor.
///
/// `editor` is a program path or a command line (quotes allowed); `%f` in it is
/// replaced by the file path, otherwise the path is appended. An unquoted path
/// with spaces to an existing program also works. Empty `editor` means Notepad
/// on Windows, `$VISUAL`/`$EDITOR` elsewhere, falling back to the system handler.
pub fn open_in_editor(editor: &str, path: &Path) -> io::Result<()> {
    let mut cmd = editor.trim().to_string();
    if cmd.is_empty() {
        if cfg!(windows) {
            cmd = "notepad.exe".into();
        } else if let Some(v) = std::env::var("VISUAL").ok().or_else(|| std::env::var("EDITOR").ok()).filter(|v| !v.trim().is_empty()) {
            cmd = v;
        } else {
            return open_external(path);
        }
    }
    let (program, mut args) = if Path::new(&cmd).is_file() {
        (cmd.clone(), Vec::new())
    } else {
        let mut words = split_command(&cmd);
        if words.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("не задана программа", "no program specified")));
        }
        let program = words.remove(0);
        (program, words)
    };
    let file = path.as_os_str().to_string_lossy().into_owned();
    let mut used = false;
    for a in args.iter_mut() {
        if a.contains("%f") {
            *a = a.replace("%f", &file);
            used = true;
        }
    }
    let mut command = std::process::Command::new(&program);
    command.args(&args);
    if !used {
        command.arg(path);
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        command.current_dir(dir);
    }
    command.spawn().map(|_| ()).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            io::Error::new(e.kind(), trf!("программа «{program}» не найдена", "program “{program}” not found"))
        } else {
            e
        }
    })
}

#[cfg(test)]
mod editor_tests {
    use super::split_command;

    #[test]
    fn splits_quoted_command() {
        assert_eq!(
            split_command(r#""C:\Program Files\Notepad++\notepad++.exe" -multiInst "%f""#),
            vec![r"C:\Program Files\Notepad++\notepad++.exe", "-multiInst", "%f"]
        );
        assert_eq!(split_command("code  -w"), vec!["code", "-w"]);
        assert!(split_command("   ").is_empty());
    }
}

pub fn open_external(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer").arg(path).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(path).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

/// The [`FileOps`] adapter: runs each operation of the queue on its own thread.
pub struct StdFileOps;

impl FileOps for StdFileOps {
    fn start(&self, spec: &OpSpec, waker: Waker) -> Job {
        self.start_transfer(spec, waker, true, None)
    }

    fn start_transfer(&self, spec: &OpSpec, waker: Waker, verify: bool, retry: Option<monkey_commander_core::job::RetryPlan>) -> Job {
        if let Err(error) = validate_operation(spec) {
            return Job::spawn(spec.title(), false, waker, move |_| Err(error));
        }
        if let Some(plan) = retry {
            let spec = spec.clone();
            return Job::spawn(spec.title(), true, waker, move |rep| crate::xfer::retry(&spec, plan, verify, rep));
        }
        if let Some(job) = start_remote(spec, waker.clone(), verify) {
            return job;
        }
        match spec.clone() {
            OpSpec::Copy { sources, dest, overwrite } => start_copy(sources, dest, overwrite, waker),
            OpSpec::MoveArchiveMembers { archive, sources, dest } => Job::spawn(spec.title(), true, waker, move |rep| crate::archive::update::move_members(&archive, &sources, &dest, rep).map_err(|e| err_msg(e, &archive))),
            OpSpec::SaveArchiveEdit { member, copy, original, edited } => Job::spawn(spec.title(), true, waker, move |rep| crate::archive::update::save_edit(&member, &copy, &original, &edited, rep).map_err(|e| err_msg(e, &member))),
            OpSpec::CreateArchiveFile { parent, name } => Job::spawn(spec.title(), true, waker, move |rep| crate::archive::update::create_entry(&parent, &name, false, rep).map_err(|e| err_msg(e, &parent))),
            OpSpec::CreateArchiveFolder { parent, name } => Job::spawn(spec.title(), true, waker, move |rep| crate::archive::update::create_entry(&parent, &name, true, rep).map_err(|e| err_msg(e, &parent))),
            OpSpec::RenameArchiveMember { archive, source, name } => Job::spawn(spec.title(), true, waker, move |rep| crate::archive::update::rename(&archive, &source, &name, rep).map_err(|e| err_msg(e, &archive))),
            OpSpec::DeleteArchiveMembers { archive, sources } => Job::spawn(spec.title(), true, waker, move |rep| {
                crate::archive::update::delete(&archive, &sources, rep).map_err(|e| err_msg(e, &archive))
            }),
            OpSpec::UpdateArchive { sources, dest, overwrite } => Job::spawn(spec.title(), true, waker, move |rep| {
                crate::archive::update::run(&sources, &dest, overwrite, rep).map_err(|e| err_msg(e, &dest))
            }),
            OpSpec::ImportDiskImage { sources, dest, overwrite } => Job::spawn(spec.title(), false, waker, move |rep| {
                crate::disk_import::run(&sources, &dest, overwrite, rep)
            }),
            OpSpec::Move { sources, dest, overwrite } => start_move(sources, dest, overwrite, waker),
            OpSpec::Delete { sources } => start_delete(sources, waker),
            OpSpec::Recycle { sources } => start_recycle(sources, waker),
            OpSpec::Restore { items } => start_unrecycle(items, waker),
            OpSpec::MoveBack { pairs } => start_move_back(pairs, waker),
            OpSpec::Pack { sources, dest, format, encryption } => start_pack(sources, dest, format, encryption, waker),
            OpSpec::Unzip { archive, dest, overwrite } => start_unzip(archive, dest, overwrite, waker),
            OpSpec::ConvertImages { sources, dest, options } => crate::imgconv::start_convert(sources, dest, options, waker),
        }
    }
}

/// Operations that touch an SFTP server run through [`crate::xfer`].
fn start_remote(spec: &OpSpec, waker: Waker, verify: bool) -> Option<Job> {
    use crate::xfer;
    let title = spec.title();
    Some(match spec.clone() {
        OpSpec::Copy { sources, dest, overwrite } if xfer::involves_remote(&sources, Some(&dest)) => {
            Job::spawn(title, true, waker, move |rep| {
                rep.enable_name_review();
                xfer::copy_with_verification(&sources, &dest, overwrite, verify, rep)
            })
        }
        OpSpec::Move { sources, dest, overwrite } if xfer::involves_remote(&sources, Some(&dest)) => {
            Job::spawn(title, true, waker, move |rep| {
                rep.enable_name_review();
                xfer::move_items(&sources, &dest, overwrite, rep)
            })
        }
        // Only an explicitly confirmed permanent deletion can go to a server.
        OpSpec::Delete { sources } if xfer::involves_remote(&sources, None) => {
            Job::spawn(title, false, waker, move |rep| xfer::delete(&sources, rep))
        }
        OpSpec::MoveBack { pairs } if pairs.iter().any(|(a, b)| xfer::involves_remote(&[a.clone(), b.clone()], None)) => {
            Job::spawn(title, false, waker, move |rep| undo_transfers(&pairs, rep))
        }
        _ => return None,
    })
}

fn undo_transfers(pairs: &[(PathBuf, PathBuf)], rep: &mut Reporter) -> Result<String, String> {
    for (from, to) in pairs {
        #[cfg(target_os = "linux")]
        if linux_smb::on_share(from) || linux_smb::on_share(to) {
            crate::xfer::undo_smb_move(from, to, rep)?;
            continue;
        }
        let parent = monkey_commander_domain::paths::parent_of(to).unwrap_or_default();
        if !parent.as_os_str().is_empty() {
            crate::xfer::mkdir_all(&parent).map_err(|e| e.to_string())?;
        }
        crate::xfer::move_items(std::slice::from_ref(from), to, false, rep)?;
    }
    #[cfg(target_os = "linux")]
    if rep.skipped > 0 && pairs.iter().any(|(a, b)| linux_smb::on_share(a) || linux_smb::on_share(b)) {
        return Ok(summary(tr!("Возвращено", "Moved back"), rep.moved.len(), rep.skipped));
    }
    Ok(tr!("Перемещение отменено", "Move undone").into())
}

/// The real queue with the real file operations (moved here from the core tests,
/// which use a fake instead).
#[cfg(test)]
mod queue_tests {
    use super::*;
    use monkey_commander_core::queue::{Finished, Queue};

    #[test]
    fn desktop_trash_cannot_be_routed_to_permanent_remote_deletion() {
        for path in ["sftp://example.org/pictures", "ftp://host/file", "mtp://phone/file"] {
            let spec = OpSpec::Recycle { sources: vec!["local.jpg".into(), path.into()] };
            assert!(validate_operation(&spec).is_err(), "{path}");
            assert!(start_remote(&spec, Waker::noop(), true).is_none());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gvfs_share_roots_and_desktop_trash_are_protected() {
        let gvfs = PathBuf::from("/run/user/1000/gvfs");
        let share = gvfs.join("smb-share:domain=HOME,server=nas4,user=me,share=Team%20Files");
        let item = share.join("album.jpg");
        for root in [&gvfs, &share] {
            assert!(validate_operation(&OpSpec::Delete { sources: vec![root.clone()] }).is_err());
            assert!(validate_operation(&OpSpec::MoveBack { pairs: vec![(item.clone(), root.clone())] }).is_err());
            assert!(validate_operation(&OpSpec::Move { sources: vec![root.clone()], dest: item.clone(), overwrite: true }).is_err());
            assert!(crate::rename::rename_item(root, &item).is_err());
        }
        assert!(validate_operation(&OpSpec::Copy { sources: vec!["local.jpg".into()], dest: share.clone(), overwrite: false }).is_ok());
        assert!(validate_operation(&OpSpec::Delete { sources: vec![share.join("folder/..")] }).is_err());
        assert!(validate_operation(&OpSpec::Delete { sources: vec![item.clone()] }).is_ok());
        assert!(validate_operation(&OpSpec::Recycle { sources: vec!["local.jpg".into(), item.clone()] }).is_err());
        assert_eq!(linux_trash::trash(&item).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        let receipt = TrashedItem { original: item, device: 1, inode: 2 };
        assert!(validate_operation(&OpSpec::Restore { items: vec![receipt] }).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gvfs_verified_transfers_and_undo() {
        use monkey_commander_core::job::FileStatus;
        // Simulate a FUSE tree under a private runtime directory. Change the
        // environment of this test alone, never that of other test threads.
        const CHILD: &str = "MONKEY_COMMANDER_TEST_GVFS";
        let Some(runtime) = std::env::var_os(CHILD) else {
            let dir = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "fsops::queue_tests::gvfs_verified_transfers_and_undo"])
                .env(CHILD, dir.path())
                .env("XDG_RUNTIME_DIR", dir.path())
                .output().unwrap();
            assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert!(dir.path().join("gvfs").is_dir());
            return;
        };
        let runtime = PathBuf::from(runtime);
        let root = runtime.join("gvfs/smb-share:share=Music,server=nas");
        let album = runtime.join("album");
        fs::create_dir(runtime.join("gvfs")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(album.join("empty")).unwrap();
        fs::write(album.join("one"), b"one").unwrap();
        fs::write(album.join("two"), b"two").unwrap();
        let mut q = Queue::default();
        q.push_transfer(OpSpec::Copy { sources: vec![album.join("one")], dest: root.clone(), overwrite: true }, false);
        let done = wait(&mut q);
        assert!(done[0].result.is_ok(), "{:?}", done[0].result);
        assert_eq!(q.tasks[0].results()[0].status, FileStatus::Verified);
        assert_eq!(fs::read(root.join("one")).unwrap(), b"one");
        fs::create_dir(root.join("album")).unwrap();
        fs::write(root.join("album/one"), b"existing").unwrap();
        q.push(OpSpec::Move { sources: vec![album.clone()], dest: root.clone(), overwrite: true });
        let done = wait(&mut q);
        assert!(done[0].result.is_ok(), "{:?}", done[0].result);
        assert_eq!(done[0].moved.len(), 2);
        assert_eq!(fs::read(root.join("album/one")).unwrap(), b"existing");
        assert_eq!(fs::read(album.join("one")).unwrap(), b"one");
        assert!(root.join("album/empty").is_dir() && !album.join("empty").exists());
        assert_eq!(fs::read(root.join("album/two")).unwrap(), b"two");
        assert!(!album.join("two").exists());
        let back = done[0].moved.iter().map(|(a, b)| (b.clone(), a.clone())).collect();
        q.push(OpSpec::MoveBack { pairs: back });
        let done = wait(&mut q);
        assert!(done[0].result.is_ok(), "{:?}", done[0].result);
        assert_eq!(fs::read(album.join("two")).unwrap(), b"two");
        assert!(album.join("empty").is_dir() && !root.join("album/empty").exists());
        assert!(!root.join("album/two").exists());

        q.push(OpSpec::MoveBack { pairs: vec![(root.join("one"), album.join("empty"))] });
        let done = wait(&mut q);
        assert!(done[0].result.is_ok() && done[0].moved.is_empty());
        assert!(!album.join("empty/one").exists());
        assert!(crate::rename::rename_item(&root.join("one"), &root.join("album/one")).is_err());
        assert_eq!(fs::read(root.join("one")).unwrap(), b"one");
        assert_eq!(fs::read(root.join("album/one")).unwrap(), b"existing");
        let missing = runtime.join("gvfs/smb-share:server=nas,share=Offline");
        q.push(OpSpec::Move { sources: vec![album.join("one")], dest: missing.join("folder/file"), overwrite: false });
        let done = wait(&mut q);
        assert!(done[0].result.is_err());
        assert!(!missing.exists() && album.join("one").exists());
    }

    #[cfg(windows)]
    #[test]
    fn smb_share_entries_are_navigation_targets_and_share_contents_are_writable() {
        let host = PathBuf::from(r"\\fileserver");
        let share = PathBuf::from(r"\\fileserver\photos");
        let item = share.join("album.jpg");
        for root in [&host, &share] {
            assert!(validate_operation(&OpSpec::Delete { sources: vec![root.clone()] }).is_err());
            assert!(validate_operation(&OpSpec::MoveBack { pairs: vec![(item.clone(), root.clone())] }).is_err());
        }
        assert!(validate_operation(&OpSpec::Copy { sources: vec![item.clone()], dest: host, overwrite: false }).is_err());
        assert!(validate_operation(&OpSpec::Copy { sources: vec!["local.jpg".into()], dest: share, overwrite: false }).is_ok());
        assert!(validate_operation(&OpSpec::Delete { sources: vec![item] }).is_ok());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a writable disposable SMB test share and a test password on stdin"]
    fn smb_live_transfer_and_undo() {
        use monkey_commander_domain::remote::Site;
        use monkey_commander_core::job::FileStatus;
        let path = std::env::var("MONKEY_COMMANDER_SMB_TEST_WRITABLE").unwrap();
        let account = std::env::var("MONKEY_COMMANDER_SMB_TEST_USER").unwrap();
        let mut password = zeroize::Zeroizing::new(String::new());
        std::io::stdin().read_line(&mut password).unwrap();
        let password = password.trim_end_matches(['\n', '\r']);
        assert!(!password.is_empty());
        let site = Site::smb(&path, &account).unwrap();
        let (folder, lease) = crate::net::connect_smb(&site, Some(password.to_owned())).unwrap();
        let (same, reused) = crate::net::connect_smb(&site, Some(password.to_owned())).unwrap();
        assert_eq!(same, folder);
        assert!(reused.is_none());
        {
            let remote = tempfile::Builder::new().prefix("mc-smb-test-").tempdir_in(&folder).unwrap();
            let local = tempfile::tempdir().unwrap();
            let from = local.path().join("Résumé #1.bin");
            let to = remote.path().join(from.file_name().unwrap());
            let bytes = vec![0x5a; 512 * 1024 + 13];
            fs::write(&from, &bytes).unwrap();
            let mut q = Queue::default();
            q.push_transfer(OpSpec::Copy { sources: vec![from.clone()], dest: remote.path().into(), overwrite: false }, false);
            let done = wait(&mut q);
            assert!(done[0].result.is_ok(), "{:?}", done[0].result);
            assert_eq!(q.tasks[0].results()[0].status, FileStatus::Verified);
            assert!(fs::read(&to).unwrap() == bytes);
            fs::write(&from, b"keep this source").unwrap();
            q.push(OpSpec::Move { sources: vec![from.clone()], dest: remote.path().into(), overwrite: true });
            let done = wait(&mut q);
            assert!(done[0].moved.is_empty() && from.exists() && fs::read(&to).unwrap() == bytes);
            let dest = local.path().join("incoming");
            fs::create_dir(&dest).unwrap();
            q.push(OpSpec::Move { sources: vec![to.clone()], dest: dest.clone(), overwrite: false });
            let done = wait(&mut q);
            assert!(done[0].result.is_ok(), "{:?}", done[0].result);
            let moved = dest.join(to.file_name().unwrap());
            assert!(!to.exists() && fs::read(&moved).unwrap() == bytes);
            q.push(OpSpec::MoveBack { pairs: vec![(moved.clone(), to.clone())] });
            let done = wait(&mut q);
            assert!(done[0].result.is_ok(), "{:?}", done[0].result);
            assert!(!moved.exists() && fs::read(&to).unwrap() == bytes);
            remote.close().unwrap();
        }
        if let Some(lease) = lease { lease.release().unwrap(); }
    }

    fn wait(q: &mut Queue) -> Vec<Finished> {
        let mut all = Vec::new();
        for _ in 0..500 {
            all.extend(q.poll(&StdFileOps, &Waker::noop()));
            if !q.is_active() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        all
    }

    #[test]
    fn zip_unzip_delete_in_order() {
        let dir = std::env::temp_dir().join("monkey-commander-queue-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/a.txt"), "данные".repeat(1000)).unwrap();

        let mut q = Queue::default();
        let zip = dir.join("a.zip");
        q.push(OpSpec::Pack { encryption: None, format: ArchiveFormat::Zip, sources: vec![dir.join("src")], dest: zip.clone() });
        q.push(OpSpec::Unzip { archive: zip.clone(), dest: dir.join("out"), overwrite: false });
        q.push(OpSpec::Delete { sources: vec![zip.clone()] });
        let done = wait(&mut q);

        assert_eq!(done.len(), 3, "all tasks finish");
        assert!(done.iter().all(|f| f.result.is_ok()), "{:?}", done.iter().map(|f| f.result.clone()).collect::<Vec<_>>());
        assert_eq!(fs::read_to_string(dir.join("out/src/a.txt")).unwrap(), "данные".repeat(1000));
        assert!(!zip.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_then_move_back() {
        let dir = std::env::temp_dir().join("monkey-commander-move-undo-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/папка")).unwrap();
        fs::create_dir_all(dir.join("dst")).unwrap();
        fs::write(dir.join("src/a.txt"), b"a").unwrap();
        fs::write(dir.join("src/папка/b.txt"), b"b").unwrap();

        let mut q = Queue::default();
        let sources = vec![dir.join("src/a.txt"), dir.join("src/папка")];
        q.push(OpSpec::Move { sources, dest: dir.join("dst"), overwrite: false });
        let done = wait(&mut q);
        assert!(done[0].result.is_ok(), "{:?}", done[0].result);
        assert_eq!(done[0].moved.len(), 2);
        assert!(dir.join("dst/папка/b.txt").exists() && !dir.join("src/a.txt").exists());

        let back = done[0].moved.iter().map(|(from, to)| (to.clone(), from.clone())).collect();
        q.push(OpSpec::MoveBack { pairs: back });
        let done = wait(&mut q);
        assert!(done[0].result.is_ok(), "{:?}", done[0].result);
        assert_eq!(fs::read(dir.join("src/a.txt")).unwrap(), b"a");
        assert_eq!(fs::read(dir.join("src/папка/b.txt")).unwrap(), b"b");
        assert!(fs::read_dir(dir.join("dst")).unwrap().next().is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn recycle_from_worker_thread() {
        let dir = std::env::temp_dir().join("monkey-commander-recycle-test");
        let _ = fs::create_dir_all(&dir);
        let f = dir.join("удалить меня.txt");
        fs::write(&f, b"x").unwrap();
        let f2 = f.clone();
        let r = std::thread::spawn(move || recycle_one(&f2)).join();
        assert!(r.is_ok(), "thread panicked");
        r.unwrap().unwrap();
        assert!(!f.exists());
    }

}

/// A server listing and its share entries are navigation targets. Mutating a share
/// root as if it were an ordinary folder could affect every file in the share.
#[cfg(windows)]
pub(crate) fn validate_smb_item(path: &Path) -> Result<(), String> {
    use monkey_commander_domain::{paths::smb_share_server, remote::smb_server};
    if smb_server(path).is_some() || smb_share_server(path).is_some() {
        return Err(tr!("Сначала откройте общую папку и выберите файлы внутри неё.", "Open a share and select the files inside it first.").into());
    }
    Ok(())
}

/// Check the virtual folders involved before starting a background operation.
pub fn validate_operation(spec: &OpSpec) -> Result<(), String> {
    crate::safety::check_operation(spec)?;
    #[cfg(target_os = "linux")]
    linux_smb::validate(spec)?;
    use monkey_commander_domain::remote;
    if matches!(spec, OpSpec::Recycle { .. } | OpSpec::Restore { .. })
        && spec.paths().into_iter().any(remote::is_remote)
    {
        return Err(tr!("Корзина недоступна для удалённых файлов.", "Remote files cannot be moved to or restored from the desktop Trash.").into());
    }
    let readonly = || Err(tr!("Эта операция недоступна внутри архива или образа диска. F5 извлекает выбранные файлы или добавляет PRG и SEQ в отдельный D64.", "This operation is unavailable inside an archive or disk image. F5 extracts files or imports PRG and SEQ files into a standalone D64.").into());
    // A virtual FTP image is only a source of members. Its ordinary FTP path
    // remains a file when selected from its containing server folder.
    for p in spec.paths() {
        if !remote::is_d64_view(p) { continue; }
        let Some((image, member)) = remote::d64_parts(p) else { return readonly(); };
        let dest = match spec {
            OpSpec::Copy { dest, .. } | OpSpec::ImportDiskImage { dest, .. } => dest,
            _ => return readonly(),
        };
        if p == dest && member.as_os_str().is_empty() && matches!(spec, OpSpec::ImportDiskImage { .. }) { continue; }
        if p == dest || member.as_os_str().is_empty() { return readonly(); }
        // The Ultimate's filesystem is case-insensitive. An extraction must
        // never replace the source image itself with one of its own members.
        if let (Some((source_site, image_path)), Some((dest_site, dest_path))) = (remote::split(&image), remote::split(dest)) {
            if source_site == dest_site && image_path.eq_ignore_ascii_case(&dest_path) {
                return Err(tr!("Нельзя извлечь файл поверх исходного образа D64.", "Cannot extract a member over its source D64 image.").into());
            }
        }
    }
    let (sources, dest, allow_members): (&[PathBuf], Option<&Path>, bool) = match spec {
        OpSpec::MoveArchiveMembers { archive, sources, dest } => {
            if !crate::archive::update_target(dest).is_some_and(|(path, _, _)| &path == archive) { return Err("Choose a folder in the same archive".into()); }
            return crate::archive::update::selection(archive, sources).map(|_| ()).map_err(|e| e.to_string());
        }
        OpSpec::SaveArchiveEdit { member, .. } => return if crate::archive::update_target(member).is_some_and(|(_, p, _)| !p.as_os_str().is_empty()) { Ok(()) } else { readonly() },
        OpSpec::CreateArchiveFile { parent, name } | OpSpec::CreateArchiveFolder { parent, name } => {
            if crate::archive::update_target(parent).is_none() || monkey_commander_domain::rename::validate_name(name).is_some() {
                return Err("Choose an archive folder and a valid folder name".into());
            }
            return Ok(());
        }
        OpSpec::RenameArchiveMember { archive, source, .. } => return crate::archive::update::selection(archive, std::slice::from_ref(source)).map(|_| ()).map_err(|e| e.to_string()),
        OpSpec::DeleteArchiveMembers { archive, sources } => {
            return crate::archive::update::selection(archive, sources).map(|_| ()).map_err(|e| e.to_string());
        }
        OpSpec::UpdateArchive { sources, dest, .. } => {
            if crate::archive::update_target(dest).is_none() || crate::xfer::involves_remote(sources, None) {
                return Err("Select local files and an existing ZIP, 7z, or tar.gz archive.".into());
            }
            return Ok(());
        }
        OpSpec::ImportDiskImage { sources, dest, .. } => {
            #[cfg(windows)]
            for source in sources { validate_smb_item(source)?; }
            return crate::disk_import::validate(sources, dest);
        }
        OpSpec::Copy { sources, dest, .. } => (sources, Some(dest), true),
        OpSpec::Move { sources, dest, .. } | OpSpec::Pack { sources, dest, .. } | OpSpec::ConvertImages { sources, dest: Some(dest), .. } => (sources, Some(dest), false),
        OpSpec::ConvertImages { sources, dest: None, .. } => (sources, None, false),
        OpSpec::Delete { sources } | OpSpec::Recycle { sources } => (sources, None, false),
        OpSpec::Unzip { archive, dest, .. } => (std::slice::from_ref(archive), Some(dest), false),
        OpSpec::Restore { .. } | OpSpec::MoveBack { .. } => {
            if spec.paths().into_iter().any(|p| crate::archive::is_member(p)) { return readonly(); }
            #[cfg(windows)]
            for path in spec.paths() { validate_smb_item(path)?; }
            return Ok(());
        }
    };
    #[cfg(windows)]
    {
        for source in sources { validate_smb_item(source)?; }
        if dest.is_some_and(|p| monkey_commander_domain::remote::smb_server(p).is_some()) {
            return Err(tr!("В качестве места назначения выберите общую папку сервера.", "Select a share on the server as the destination.").into());
        }
    }
    if matches!(spec, OpSpec::Pack { .. } | OpSpec::Unzip { .. }) && crate::xfer::involves_remote(sources, dest) {
        return Err(tr!("Архивы на сервере не поддерживаются — сначала скопируйте файлы на диск.", "Archives on a server are not supported — copy the files to a local disk first.").into());
    }
    if dest.is_some_and(|d| crate::archive::location(d).is_some()) { return readonly(); }
    if !allow_members && sources.iter().any(|s| crate::archive::is_member(s)) { return readonly(); }
    Ok(())
}

/// Launch an interactive terminal using an argument list; folder names are never
/// interpolated into shell source code.
pub fn open_terminal(path: &Path) -> io::Result<()> {
    let archive = crate::archive::location(path);
    let folder = archive.as_ref().and_then(|(a, _)| a.parent()).unwrap_or(path);
    if !folder.is_dir() { return Err(io::Error::new(io::ErrorKind::NotADirectory, tr!("Сначала откройте папку", "Open a folder first"))); }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NEW_CONSOLE gives this explicitly requested interactive terminal
        // its own visible window (Monkey Commander is a GUI executable).
        std::process::Command::new("powershell.exe").args(["-NoLogo", "-NoExit"])
            .current_dir(folder).creation_flags(0x00000010).spawn()?;
    }
    #[cfg(target_os = "macos")]
    { std::process::Command::new("open").args(["-a", "Terminal"]).arg(folder).spawn()?; }
    #[cfg(all(unix, not(target_os = "macos")))]
    { std::process::Command::new("x-terminal-emulator").current_dir(folder).spawn()?; }
    Ok(())
}
