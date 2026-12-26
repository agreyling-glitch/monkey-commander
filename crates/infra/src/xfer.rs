//! Copy / move / delete when at least one side is a server (SFTP / FTP): download, upload,
//! server-to-server and deletes on the server. The local-only paths stay in
//! [`crate::fsops`], which hands over here as soon as a remote path is involved.

use crate::net::{self, Node};
use crate::safe_write::{check_target, write_staged};
use monkey_commander_core::job::Reporter;
use monkey_commander_domain::remote;
use monkey_commander_domain::{tr, trf};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// One side of a transfer.
enum Loc {
    Local(PathBuf),
    Remote(Node),
    DiskMember { view: PathBuf, member: PathBuf, image: Arc<crate::archive::disk::Image> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Dir,
    File(u64),
    Link,
}

fn loc(p: &Path) -> io::Result<Loc> {
    if remote::is_d64_view(p) {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, tr!("Образ FTP доступен только для чтения.", "This FTP disk image is read-only.")))
    } else if remote::is_remote(p) {
        Ok(Loc::Remote(net::resolve(p)?))
    } else {
        Ok(Loc::Local(p.to_path_buf()))
    }
}

pub fn involves_remote(paths: &[PathBuf], dest: Option<&Path>) -> bool {
    paths.iter().any(|p| remote::is_remote(p) || remote::is_d64_view(p)) || dest.is_some_and(remote::is_remote)
}

/// Most multi-file selections come from one image. Keep that one parsed image
/// through both the size and copy passes; the next copy always opens a fresh image.
fn copy_source(p: &Path, disks: &mut crate::archive::disk::RemoteImages, rep: &Reporter) -> io::Result<Loc> {
    match disks.member(p, &rep.cancel)? {
        Some((image, member)) => Ok(Loc::DiskMember { view: p.to_owned(), member, image }),
        None => loc(p),
    }
}

fn name_of(p: &Path) -> String {
    remote::file_name(p).unwrap_or_else(|| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

fn join(dir: &Path, name: &str) -> PathBuf {
    remote::join(dir, name).unwrap_or_else(|| dir.join(name))
}

fn download_child(dir: &Path, name: &str) -> io::Result<PathBuf> {
    net::check_entry_name(name)?;
    #[cfg(windows)]
    if let Some(problem) = monkey_commander_domain::rename::validate_name(name) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{name}: {problem}")));
    }
    Ok(dir.join(name))
}

/// Downloads opened externally get their own directory, so another file with the
/// same name cannot be mistaken for the selected file when its job finishes.
pub fn prepare_open_copy(base: &Path, name: &str) -> io::Result<PathBuf> {
    download_child(base, name)?;
    check_target(base)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("monkey-commander-open-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(base)?;
    // External editors may keep using the downloaded copy after the app exits.
    Ok(dir.keep().join(name))
}

#[cfg(windows)]
fn zone_stream(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(":Zone.Identifier");
    PathBuf::from(name)
}

#[cfg(windows)]
const INTERNET_ZONE: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

#[cfg(windows)]
fn mark_download(staging: &Path, file: &fs::File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
    let Err(error) = fs::write(zone_stream(staging), INTERNET_ZONE) else { return Ok(()) };
    // FAT volumes cannot store the origin marker. Ordinary copy still works
    // there, while open_downloaded requires a marked file before launching it.
    let mut flags = 0;
    const FILE_NAMED_STREAMS: u32 = 0x40000;
    let ok = unsafe {
        GetVolumeInformationByHandleW(file.as_raw_handle(), null_mut(), 0, null_mut(), null_mut(), &mut flags, null_mut(), 0)
    };
    if ok != 0 && flags & FILE_NAMED_STREAMS == 0 { Ok(()) } else { Err(error) }
}

pub fn open_downloaded(source: &Path, copy: &Path) -> io::Result<()> {
    open_downloaded_with(source, copy, crate::fsops::open_external)
}

pub fn open_downloaded_with(source: &Path, copy: &Path, open: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    check_target(copy)?;
    if !fs::symlink_metadata(copy)?.is_file() {
        return Err(io::Error::other(tr!("Загружен не обычный файл", "Downloaded item is not a regular file")));
    }
    // An archive member extracted for external viewing gets the same origin
    // marker as a download, even when the archive itself is on a local disk.
    #[cfg(windows)]
    if crate::archive::is_member(source) {
        fs::write(zone_stream(copy), INTERNET_ZONE)?;
    }
    #[cfg(windows)]
    if !remote::is_device(source) && !fs::read(zone_stream(copy)).is_ok_and(|mark| mark == INTERNET_ZONE) {
        return Err(io::Error::other(tr!("Невозможно подтвердить интернет-зону файла", "Cannot open a download without its Internet security zone")));
    }
    #[cfg(not(windows))]
    let _ = source;
    open(copy)
}

fn err_msg(e: io::Error, p: &Path) -> String {
    if e.kind() == io::ErrorKind::Interrupted {
        tr!("Отменено", "Cancelled").into()
    } else {
        format!("{}: {}", remote::display(p).map(|_| name_of(p)).unwrap_or_else(|| name_of(p)), e)
    }
}

impl Loc {
    fn archive_source(&self) -> Option<&Path> {
        match self {
            Loc::Local(p) if crate::archive::is_member(p) && !crate::archive::is_d64_member(p) => Some(p),
            _ => None,
        }
    }

    fn kind(&self) -> io::Result<Option<Kind>> {
        match self {
            Loc::DiskMember { image, member, .. } => Ok(Some(Kind::File(image.size(member)?))),
            Loc::Local(p) if crate::archive::is_d64_member(p) => {
                crate::archive::size(p).map(|bytes| Some(Kind::File(bytes)))
            }
            Loc::Local(p) => match fs::symlink_metadata(p) {
                Ok(m) if m.file_type().is_symlink() => match fs::metadata(p) {
                    Ok(t) if t.is_dir() => Ok(Some(Kind::Link)),
                    Ok(t) => Ok(Some(Kind::File(t.len()))),
                    Err(_) => Ok(Some(Kind::Link)),
                },
                Ok(m) if m.is_dir() => Ok(Some(Kind::Dir)),
                Ok(m) => Ok(Some(Kind::File(m.len()))),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            },
            Loc::Remote(r) => Ok(r.lstat()?.map(|s| match (s.is_link, s.is_dir) {
                (true, true) => Kind::Link,
                (false, true) => Kind::Dir,
                _ => Kind::File(s.len),
            })),
        }
    }

    fn exists(&self) -> bool {
        self.kind().ok().flatten().is_some()
    }

    fn is_dir(&self) -> bool {
        matches!(self.kind(), Ok(Some(Kind::Dir)))
    }

    fn names(&self) -> io::Result<Vec<String>> {
        match self {
            Loc::DiskMember { .. } => Err(io::ErrorKind::NotADirectory.into()),
            Loc::Local(p) => fs::read_dir(p)?.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect(),
            Loc::Remote(r) => Ok(r.list(&AtomicBool::new(false))?.into_iter().map(|(n, _)| n).collect()),
        }
    }

    fn child(&self, name: &str) -> io::Result<Loc> {
        Ok(match self {
            Loc::DiskMember { .. } => return Err(io::ErrorKind::NotADirectory.into()),
            Loc::Local(p) => Loc::Local(p.join(name)),
            Loc::Remote(r) => Loc::Remote(r.child(name)),
        })
    }

    fn mkdir_all(&self) -> io::Result<()> {
        match self {
            Loc::DiskMember { .. } => Err(io::ErrorKind::PermissionDenied.into()),
            Loc::Local(p) => fs::create_dir_all(p),
            Loc::Remote(r) => r.mkdir_all(),
        }
    }

    fn remove_file(&self) -> io::Result<()> {
        match self {
            Loc::DiskMember { .. } => Err(io::ErrorKind::PermissionDenied.into()),
            Loc::Local(p) => fs::remove_file(p),
            Loc::Remote(r) => r.remove_file(),
        }
    }

    fn remove_dir(&self) -> io::Result<()> {
        match self {
            Loc::DiskMember { .. } => Err(io::ErrorKind::PermissionDenied.into()),
            Loc::Local(p) => fs::remove_dir(p),
            Loc::Remote(r) => r.remove_dir(),
        }
    }

    fn reader(&self) -> io::Result<Box<dyn Read + Send>> {
        match self {
            Loc::DiskMember { image, member, .. } => Ok(Box::new(io::Cursor::new(image.extract(member)?))),
            Loc::Local(p) if crate::archive::is_d64_member(p) => {
                let (data, _) = crate::archive::read(p, crate::d64::DiskFormat::D81.max_bytes(), false, &AtomicBool::new(false))?;
                Ok(Box::new(io::Cursor::new(data)))
            }
            Loc::Local(p) => Ok(Box::new(fs::File::open(p)?)),
            Loc::Remote(r) => r.reader(),
        }
    }

    fn label(&self) -> PathBuf {
        match self {
            Loc::DiskMember { view, .. } => view.clone(),
            Loc::Local(p) => p.clone(),
            Loc::Remote(r) => r.local_path(),
        }
    }
}

/// Total bytes and item count below `l`, links not followed.
fn tree_size(l: &Loc, rep: &Reporter) -> io::Result<(u64, u64)> {
    rep.check()?;
    match l.kind()? {
        Some(Kind::Dir) => {
            let mut acc = (0, 1);
            for n in l.names()? {
                let (b, c) = tree_size(&l.child(&n)?, rep)?;
                acc = (acc.0 + b, acc.1 + c);
            }
            Ok(acc)
        }
        Some(Kind::File(len)) => Ok((len, 1)),
        Some(Kind::Link) => Ok((0, 1)),
        None => Ok((0, 0)),
    }
}

fn copy_file(src: &Loc, dst: &Loc, size: u64, overwrite: bool, rep: &mut Reporter) -> io::Result<()> {
    let mut r = src.reader()?;
    let mut buf = vec![0u8; 256 * 1024];
    match dst {
        Loc::DiskMember { .. } => Err(io::ErrorKind::PermissionDenied.into()),
        Loc::Local(p) => {
            let result = write_staged(p, overwrite, |file, _staging| {
                #[cfg(windows)]
                if matches!(src, Loc::Remote(Node::Sftp(_) | Node::Ftp(_)) | Loc::DiskMember { .. }) {
                    mark_download(_staging, file)?;
                }
                pump(&mut *r, file, &mut buf, size, rep)?;
                rep.check()
            });
            if !overwrite && result.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists) {
                rep.skipped += 1;
                return Ok(());
            }
            result
        }
        Loc::Remote(t) => {
            let mut w = t.writer()?;
            let result = pump(&mut *r, &mut *w, &mut buf, size, rep).and_then(|()| w.finish());
            if result.is_err() {
                let _ = dst.remove_file();
            }
            result
        }
    }
}

fn pump(r: &mut dyn Read, w: &mut dyn Write, buf: &mut [u8], size: u64, rep: &mut Reporter) -> io::Result<()> {
    let mut copied = 0;
    loop {
        rep.check()?;
        let n = match r.read(buf) {
            // Some servers omit the size, which their metadata adapter reports as zero.
            Ok(0) if size == 0 || copied == size => return Ok(()),
            Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, tr!("Размер файла изменился во время передачи", "File size changed during transfer"))),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof && copied == size && size != 0 => return Ok(()),
            Err(e) => return Err(e),
        };
        w.write_all(&buf[..n])?;
        copied += n as u64;
        if rep.count_bytes {
            rep.done += n as u64;
        }
        rep.tick(false);
    }
}

fn copy_rec(src: &Loc, dst: &Loc, overwrite: bool, rep: &mut Reporter) -> io::Result<()> {
    rep.check()?;
    if let Loc::Local(path) = dst {
        check_target(path)?;
    }
    match src.kind()?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))? {
        Kind::Dir => {
            if !dst.is_dir() {
                dst.mkdir_all()?;
            }
            for n in src.names()? {
                let child = match dst {
                    Loc::Local(path) => Loc::Local(download_child(path, &n)?),
                    _ => dst.child(&n)?,
                };
                copy_rec(&src.child(&n)?, &child, overwrite, rep)?;
            }
            Ok(())
        }
        // a link to a folder: copying through it could loop forever
        Kind::Link => {
            rep.skipped += 1;
            Ok(())
        }
        Kind::File(len) => {
            rep.current = name_of(&src.label());
            if dst.exists() && (!overwrite || dst.is_dir()) {
                rep.skipped += 1;
                if rep.count_bytes {
                    rep.done += len;
                }
                rep.tick(false);
                return Ok(());
            }
            rep.tick(false);
            copy_file(src, dst, len, overwrite, rep)
        }
    }
}

fn remove_rec(l: &Loc, rep: &mut Reporter) -> io::Result<()> {
    rep.check()?;
    match l.kind()? {
        Some(Kind::Dir) => {
            for n in l.names()? {
                remove_rec(&l.child(&n)?, rep)?;
            }
            l.remove_dir()?;
        }
        // remove the link itself, never what it points to
        Some(Kind::Link) => l.remove_file().or_else(|_| l.remove_dir())?,
        Some(Kind::File(_)) => l.remove_file()?,
        None => {}
    }
    rep.done += 1;
    rep.current = name_of(&l.label());
    rep.tick(false);
    Ok(())
}

/// Same rule as for local folders: a single source may get a new name, several go
/// into `dest` as a folder (created if needed).
fn pairs(sources: &[PathBuf], dest: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let d = loc(dest).map_err(|e| err_msg(e, dest))?;
    if let Loc::Local(path) = &d {
        check_target(path).map_err(|e| err_msg(e, dest))?;
    }
    if sources.len() > 1 && !d.is_dir() {
        d.mkdir_all().map_err(|e| err_msg(e, dest))?;
    }
    let into = d.is_dir();
    sources.iter().map(|s| {
        let target = if !into {
            dest.to_path_buf()
        } else if (remote::is_remote(s) || remote::is_d64_view(s)) && matches!(d, Loc::Local(_)) {
            download_child(dest, &name_of(s)).map_err(|e| err_msg(e, s))?
        } else {
            join(dest, &name_of(s))
        };
        Ok((s.clone(), target))
    }).collect()
}

fn inside(child: &Path, parent: &Path) -> bool {
    if remote::is_remote(child) || remote::is_remote(parent) {
        remote::starts_with(child, parent)
    } else {
        child.starts_with(parent)
    }
}

fn same(a: &Path, b: &Path) -> bool {
    match (remote::normalize(a), remote::normalize(b)) {
        (Some(x), Some(y)) => remote::split(&x) == remote::split(&y),
        (None, None) => a == b,
        _ => false,
    }
}

fn summary(verb: &str, n: usize, skipped: usize) -> String {
    let mut s = format!("{verb}: {}", monkey_commander_domain::format::items_text(n as u64));
    if skipped > 0 {
        s.push_str(&trf!(", пропущено существующих: {skipped}", ", existing skipped: {skipped}"));
    }
    s
}

pub fn copy(sources: &[PathBuf], dest: &Path, overwrite: bool, rep: &mut Reporter) -> Result<String, String> {
    let pairs = pairs(sources, dest)?;
    let mut disks = crate::archive::disk::RemoteImages::default();
    let mut total = 0;
    for (s, _) in &pairs {
        let l = copy_source(s, &mut disks, rep).map_err(|e| err_msg(e, s))?;
        rep.check().map_err(|e| err_msg(e, s))?;
        // Archive copies report bytes during both extraction and upload.
        total += if let Some(path) = l.archive_source() {
            crate::archive::size(path).map_err(|e| err_msg(e, s))? * 2
        } else {
            tree_size(&l, rep).map_err(|e| err_msg(e, s))?.0
        };
    }
    rep.total = total;
    rep.tick(true);
    for (s, t) in &pairs {
        if same(s, t) {
            return Err(trf!("«{}» уже находится в этой папке", "“{}” is already in this folder", name_of(s)));
        }
        if inside(t, s) {
            return Err(trf!("Нельзя скопировать «{}» в саму себя", "Cannot copy “{}” into itself", name_of(s)));
        }
        let (src, dst) = (copy_source(s, &mut disks, rep).map_err(|e| err_msg(e, s))?, loc(t).map_err(|e| err_msg(e, t))?);
        if let Some(path) = src.archive_source() {
            // Validate the selected file or subtree before opening a remote writer.
            // Keep the original destination name and clean up on error or cancellation.
            let staging = tempfile::tempdir().map_err(|e| err_msg(e, s))?;
            let extracted = download_child(staging.path(), &name_of(s)).map_err(|e| err_msg(e, s))?;
            crate::archive::extract_to(path, &extracted, false, rep).map_err(|e| err_msg(e, s))?;
            copy_rec(&Loc::Local(extracted), &dst, overwrite, rep).map_err(|e| err_msg(e, s))?;
        } else {
            copy_rec(&src, &dst, overwrite, rep).map_err(|e| err_msg(e, s))?;
        }
    }
    Ok(summary(tr!("Скопировано", "Copied"), pairs.len(), rep.skipped))
}

/// Within one server a move is a rename; otherwise copy, then delete the source.
pub fn move_items(sources: &[PathBuf], dest: &Path, overwrite: bool, rep: &mut Reporter) -> Result<String, String> {
    let pairs = pairs(sources, dest)?;
    rep.total = pairs.len() as u64;
    rep.tick(true);
    let mut moved = 0;
    for (i, (s, t)) in pairs.iter().enumerate() {
        rep.check().map_err(|e| err_msg(e, s))?;
        rep.current = name_of(s);
        rep.done = i as u64;
        rep.tick(true);
        if same(s, t) {
            continue;
        }
        if inside(t, s) {
            return Err(trf!("Нельзя переместить «{}» в саму себя", "Cannot move “{}” into itself", name_of(s)));
        }
        let (src, dst) = (loc(s).map_err(|e| err_msg(e, s))?, loc(t).map_err(|e| err_msg(e, t))?);
        if !src.exists() {
            rep.skipped += 1;
            continue;
        }
        let target_exists = dst.exists();
        if target_exists && !overwrite {
            rep.skipped += 1;
            continue;
        }
        if let (Loc::Remote(a), Loc::Remote(b)) = (&src, &dst) {
            if a.same_server(b) && !target_exists && a.rename(b).is_ok() {
                rep.moved.push((s.clone(), t.clone()));
                moved += 1;
                continue;
            }
        }
        let skipped_before = rep.skipped;
        let copied = copy_rec(&src, &dst, overwrite, rep);
        // A failed download may race another local writer. Staging cleans its
        // own files; never recursively delete a local tree based on an old stat.
        if copied.is_err() && !target_exists && matches!(dst, Loc::Remote(_)) {
            let _ = remove_rec(&dst, rep);
        }
        copied.map_err(|e| err_msg(e, s))?;
        if rep.skipped != skipped_before {
            // something inside was not copied: keep the source rather than lose it
            continue;
        }
        if !target_exists {
            rep.moved.push((s.clone(), t.clone()));
        }
        remove_rec(&src, rep).map_err(|e| err_msg(e, s))?;
        rep.done = i as u64 + 1;
        moved += 1;
    }
    rep.done = rep.total;
    rep.tick(true);
    Ok(summary(tr!("Перемещено", "Moved"), moved, rep.skipped))
}

pub fn delete(sources: &[PathBuf], rep: &mut Reporter) -> Result<String, String> {
    let mut total = 0;
    for s in sources {
        let l = loc(s).map_err(|e| err_msg(e, s))?;
        total += tree_size(&l, rep).map_err(|e| err_msg(e, s))?.1;
    }
    rep.total = total;
    rep.tick(true);
    for s in sources {
        let l = loc(s).map_err(|e| err_msg(e, s))?;
        remove_rec(&l, rep).map_err(|e| err_msg(e, s))?;
    }
    Ok(summary(tr!("Удалено", "Deleted"), sources.len(), 0))
}

// ───────────────────────────── single-item helpers for the UI ─────────────────────────────

pub fn exists(p: &Path) -> bool {
    loc(p).map(|l| l.exists()).unwrap_or(false)
}

pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    match (loc(from)?, loc(to)?) {
        (Loc::Remote(a), Loc::Remote(b)) if a.same_server(&b) => a.rename(&b),
        (Loc::Local(a), Loc::Local(b)) => fs::rename(a, b),
        _ => Err(io::Error::new(io::ErrorKind::Unsupported, tr!("Переименование между разными местами не поддерживается", "Cannot rename across locations"))),
    }
}

pub fn mkdir_all(p: &Path) -> io::Result<()> {
    loc(p)?.mkdir_all()
}

pub fn create_file(p: &Path) -> io::Result<()> {
    match loc(p)? {
        Loc::DiskMember { .. } => Err(io::ErrorKind::PermissionDenied.into()),
        Loc::Local(p) => fs::OpenOptions::new().write(true).create_new(true).open(p).map(|_| ()),
        Loc::Remote(r) => r.create_new(),
    }
}

/// Calculate a checksum without staging a copy or applying a preview size limit.
pub fn sha256(path: &Path, cancel: &AtomicBool) -> io::Result<String> {
    if let Some((archive, member)) = crate::archive::location(path).filter(|(_, m)| !m.as_os_str().is_empty()) {
        return crate::archive::member_sha256(&archive, &member, cancel);
    }
    crate::duplicates::hash_stream(&mut loc(path)?.reader()?, cancel)
}

/// Read a whole remote file (up to `limit` bytes) — for the viewer.
pub fn read_limited(p: &Path, limit: usize) -> io::Result<(Vec<u8>, u64)> {
    let l = loc(p)?;
    let total = match l.kind()? {
        Some(Kind::File(n)) => n,
        _ => return Err(io::ErrorKind::NotFound.into()),
    };
    let mut data = Vec::new();
    l.reader()?.take(limit as u64).read_to_end(&mut data)?;
    Ok((data, total))
}

/// Replace a remote file's content (built-in editor save).
pub fn write_all(p: &Path, data: &[u8]) -> io::Result<()> {
    match loc(p)? {
        Loc::DiskMember { .. } => Err(io::ErrorKind::PermissionDenied.into()),
        Loc::Local(p) => fs::write(p, data),
        Loc::Remote(r) => {
            let mut w = r.writer()?;
            w.write_all(data)?;
            w.finish()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sftp::tests::served;
    use monkey_commander_core::job::Job;
    use monkey_commander_core::Waker;

    fn run(f: impl FnOnce(&mut Reporter) -> Result<String, String> + Send + 'static) -> Result<String, String> {
        let mut job = Job::spawn("t".into(), true, Waker::noop(), f);
        for _ in 0..1000 {
            job.poll();
            if let Some(r) = job.finished.take() {
                return r;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("job did not finish");
    }

    #[test]
    fn sftp_upload_download_move_delete() {
        let (root, site) = served("xfer");
        round_trip(root, site);
    }

    #[test]
    fn ftp_upload_zip_members() {
        let (root, site) = crate::ftp_test_server::served("zip-upload");
        let local = tempfile::tempdir().unwrap();
        let zip = local.path().join("firmware.zip");
        let mut writer = crate::zip::ZipWriter::create(&zip).unwrap();
        let firmware = vec![0x42; 8846020];
        writer.add_file("changelog.txt", &mut &b"notes"[..], None, |_| Ok(())).unwrap();
        writer.add_file("update.ue2", &mut firmware.as_slice(), None, |_| Ok(())).unwrap();
        writer.add_file("docs/info.txt", &mut &b"info"[..], None, |_| Ok(())).unwrap();
        writer.finish().unwrap();

        let home = site.path("/home");
        let sources = ["changelog.txt", "update.ue2", "docs"].map(|name| zip.join(name));
        run(move |rep| {
            let result = copy(&sources, &home, false, rep)?;
            assert_eq!(rep.done, rep.total);
            Ok(result)
        }).unwrap();
        assert_eq!(fs::read(root.join("home/changelog.txt")).unwrap(), b"notes");
        assert_eq!(fs::read(root.join("home/update.ue2")).unwrap(), firmware);
        assert_eq!(fs::read(root.join("home/docs/info.txt")).unwrap(), b"info");
    }

    #[test]
    fn ftp_upload_download_move_delete() {
        let (root, site) = crate::ftp_test_server::served("xfer");
        round_trip(root, site);
    }

    #[test]
    fn download_uses_a_single_local_filename() {
        let dir = Path::new("downloads");
        for name in ["", ".", "..", "/tmp", "a/b", r"a\b", "a\nfile"] {
            assert!(download_child(dir, name).is_err(), "{name:?}");
        }
        #[cfg(windows)]
        for name in ["A:drive", "file:stream", "con.txt", "COM².log", "trailing."] {
            assert!(download_child(dir, name).is_err(), "{name:?}");
        }
        assert_eq!(download_child(dir, "写真 1.png").unwrap(), dir.join("写真 1.png"));
    }

    #[test]
    fn remote_open_isolates_files_with_identical_names() {
        let dir = tempfile::tempdir().unwrap();
        let first = prepare_open_copy(dir.path(), "report.txt").unwrap();
        let second = prepare_open_copy(dir.path(), "report.txt").unwrap();
        assert_ne!(first, second);
        assert_eq!(first.file_name(), second.file_name());
        assert!(first.starts_with(dir.path()) && second.starts_with(dir.path()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let permissions = first.parent().unwrap().metadata().unwrap().permissions();
            assert_eq!(permissions.mode() & 0o077, 0);
        }
    }

    #[test]
    fn an_incomplete_transfer_preserves_the_local_destination() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source");
        let dest = dir.path().join("destination");
        fs::write(&src, b"short").unwrap();
        fs::write(&dest, b"original").unwrap();
        let target = dest.clone();
        assert!(run(move |rep| copy_file(&Loc::Local(src), &Loc::Local(target), 15, true, rep)
            .map(|()| String::new()).map_err(|e| e.to_string())).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"original");
    }

    /// The server's `/home` is `root/home` for both test servers.
    fn round_trip(root: PathBuf, site: monkey_commander_domain::remote::Site) {
        let local = root.with_extension("local");
        let _ = fs::remove_dir_all(&local);
        fs::create_dir_all(local.join("src/вложенная")).unwrap();
        let big: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(local.join("src/big.bin"), &big).unwrap();
        fs::write(local.join("src/вложенная/b.txt"), b"bee").unwrap();
        let home = site.path("/home");

        // upload a folder
        let (s, d) = (vec![local.join("src")], home.clone());
        run(move |rep| copy(&s, &d, false, rep)).unwrap();
        assert_eq!(fs::read(root.join("home/src/big.bin")).unwrap(), big);
        assert_eq!(fs::read(root.join("home/src/вложенная/b.txt")).unwrap(), b"bee");

        // existing files are skipped without overwrite
        let (s, d) = (vec![local.join("src")], home.clone());
        let msg = run(move |rep| copy(&s, &d, false, rep)).unwrap();
        assert!(msg.contains('2'), "{msg}");

        // download it back under another name
        let (s, d) = (vec![home.join("src")], local.join("back"));
        run(move |rep| copy(&s, &d, false, rep)).unwrap();
        assert_eq!(fs::read(local.join("back/big.bin")).unwrap(), big);
        #[cfg(windows)]
        assert_eq!(fs::read(zone_stream(&local.join("back/big.bin"))).unwrap(), INTERNET_ZONE);

        // move within the server = rename
        let (s, d) = (vec![site.path("/home/src/вложенная")], site.path("/moved"));
        run(move |rep| move_items(&s, &d, false, rep)).unwrap();
        assert!(root.join("moved/b.txt").is_file() && !root.join("home/src/вложенная").exists());

        // move from the server to the disk
        let (s, d) = (vec![site.path("/moved")], local.clone());
        run(move |rep| move_items(&s, &d, false, rep)).unwrap();
        assert!(local.join("moved/b.txt").is_file() && !root.join("moved").exists());

        // copying into itself is refused
        let (s, d) = (vec![home.join("src")], home.join("src").join("x"));
        assert!(run(move |rep| copy(&s, &d, false, rep)).is_err());

        // delete on the server
        let s = vec![home.join("src")];
        run(move |rep| delete(&s, rep)).unwrap();
        assert!(!root.join("home/src").exists());

        // single-item helpers
        let f = home.join("new.txt");
        create_file(&f).unwrap();
        assert!(create_file(&f).is_err());
        write_all(&f, b"text").unwrap();
        assert_eq!(read_limited(&f, 2).unwrap(), (b"te".to_vec(), 4));
        rename(&f, &home.join("renamed.txt")).unwrap();
        assert!(exists(&home.join("renamed.txt")) && !exists(&f));
        mkdir_all(&home.join("a/b/c")).unwrap();
        assert!(root.join("home/a/b/c").is_dir());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&local);
    }
}
