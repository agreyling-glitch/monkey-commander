//! Virtual ZIP and D64 folders, including D64 files stored inside a ZIP.
//! F5 imports into native and Ultimate D64 files are handled by the disk import worker.
pub(crate) mod disk;
#[cfg(test)]
#[path = "../tests/support/blank_d64.rs"]
pub(crate) mod blank;
use crate::zip::ZipReader;
use monkey_commander_core::job::Reporter;
use monkey_commander_domain::{entry::Meta, tr, Entry};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub fn location(path: &Path) -> Option<(PathBuf, PathBuf)> {
    if monkey_commander_domain::remote::is_d64_view(path) {
        return monkey_commander_domain::remote::d64_parts(path);
    }
    if monkey_commander_domain::remote::is_remote(path) {
        return None;
    }
    path.ancestors()
        .find(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("d64"))
                && p.is_file()
        })
        .map(|archive| {
            (
                archive.to_path_buf(),
                path.strip_prefix(archive).unwrap().to_path_buf(),
            )
        })
}

fn d64_extension(p: &Path) -> bool {
    p.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("d64"))
}

/// Native D64 files can receive F5 imports. A D64 member of a ZIP stays read-only.
pub fn is_d64_destination(path: &Path) -> bool {
    d64_extension(path)
        && !monkey_commander_domain::remote::is_remote(path)
        && !monkey_commander_domain::remote::is_d64_view(path)
        && fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !crate::stdfs::is_link(&m))
}

/// The innermost disk image and the path within it. A ZIP folder named `x.d64`
/// stays an ordinary folder; only an actual ZIP file entry can be a disk image.
fn disk_location(archive: &Path, member: &Path) -> io::Result<Option<(PathBuf, PathBuf)>> {
    if d64_extension(archive) {
        return Ok(Some((archive.to_owned(), member.to_owned())));
    }
    let mut candidates = member.ancestors().filter(|p| d64_extension(p)).peekable();
    if candidates.peek().is_none() {
        return Ok(None);
    }
    let zip = ZipReader::open(archive)?;
    for candidate in candidates {
        let mut file = false;
        for entry in &zip.entries {
            let Some(path) = entry.safe_path() else {
                continue;
            };
            if !path.starts_with(candidate) {
                continue;
            }
            if path != candidate || entry.dir {
                // The ZIP listing gives an explicit or implicit directory precedence.
                file = false;
                break;
            }
            file = true;
        }
        if file {
            return Ok(Some((
                archive.join(candidate),
                member.strip_prefix(candidate).unwrap().to_owned(),
            )));
        }
    }
    Ok(None)
}

pub fn is_d64_member(path: &Path) -> bool {
    path.ancestors().skip(1).any(d64_extension)
        && location(path)
            .and_then(|(a, m)| disk_location(&a, &m).ok().flatten())
            .is_some_and(|(_, member)| !member.as_os_str().is_empty())
}

pub fn is_member(path: &Path) -> bool {
    location(path).is_some_and(|(_, member)| !member.as_os_str().is_empty())
}

fn missing() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        tr!("Объект в архиве не найден", "Archive member not found"),
    )
}

pub fn read_dir(path: &Path, cancel: &AtomicBool) -> io::Result<Vec<Entry>> {
    let (archive, prefix) = location(path).ok_or_else(missing)?;
    if let Some((image, member)) = disk_location(&archive, &prefix)? {
        if !member.as_os_str().is_empty() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        return disk::list(&image, path, cancel);
    }
    let reader = ZipReader::open(&archive)?;
    let mut children: BTreeMap<PathBuf, Entry> = BTreeMap::new();
    let mut found = prefix.as_os_str().is_empty();
    for e in &reader.entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let Some(relative) = e.safe_path() else {
            continue;
        };
        if relative == prefix && e.dir {
            found = true;
        }
        let Ok(rest) = relative.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts = rest.components();
        let Some(first) = parts.next() else { continue };
        found = true;
        let name = first.as_os_str().to_string_lossy().into_owned();
        let is_dir = parts.next().is_some() || e.dir;
        let virtual_path = path.join(first.as_os_str());
        let item = Entry::item(
            name.clone(),
            &name,
            virtual_path.clone(),
            Meta {
                is_dir,
                size: e.size,
                modified: e.modified(),
                hidden: name.starts_with('.'),
                ..Meta::default()
            },
        );
        children
            .entry(virtual_path)
            .and_modify(|old| {
                if is_dir {
                    *old = item.clone();
                }
            })
            .or_insert(item);
    }
    if !found {
        return Err(missing());
    }
    Ok(children.into_values().collect())
}

pub fn stat(path: &Path) -> Option<Meta> {
    let (archive, member) = location(path)?;
    if member.as_os_str().is_empty() {
        return Some(Meta {
            is_dir: true,
            size: 0,
            modified: None,
            hidden: false,
            ..Meta::default()
        });
    }
    if let Some((image, entry)) = disk_location(&archive, &member)
        .ok()?
        .filter(|(_, e)| !e.as_os_str().is_empty())
    {
        return disk::stat(&image, &entry).ok();
    }
    let reader = ZipReader::open(&archive).ok()?;
    for e in &reader.entries {
        let Some(p) = e.safe_path() else { continue };
        if p == member || p.starts_with(&member) {
            let is_dir = e.dir || p != member;
            return Some(Meta {
                is_dir,
                size: if is_dir { 0 } else { e.size },
                modified: e.modified(),
                hidden: false,
                ..Meta::default()
            });
        }
    }
    None
}

/// Bounded preview input, including virtual members. Prefix previews may stop
/// before CRC validation; full reads always validate CRC and reject oversized data.
pub fn read(
    path: &Path,
    limit: usize,
    prefix: bool,
    cancel: &AtomicBool,
) -> io::Result<(Vec<u8>, u64)> {
    if monkey_commander_domain::remote::is_d64_view(path) {
        let (_, member) = monkey_commander_domain::remote::d64_parts(path).ok_or_else(missing)?;
        if member.as_os_str().is_empty() { return Err(io::ErrorKind::IsADirectory.into()); }
    }
    if let Some((archive, member)) = location(path).filter(|(_, m)| !m.as_os_str().is_empty()) {
        if let Some((image, entry)) =
            disk_location(&archive, &member)?.filter(|(_, e)| !e.as_os_str().is_empty())
        {
            let mut data = disk::extract(&image, &entry, cancel)?;
            let size = data.len();
            if !prefix && size > limit {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            data.truncate(limit);
            return Ok((data, size as u64));
        }
        let mut reader = ZipReader::open(&archive)?;
        let index = reader
            .entries
            .iter()
            .position(|e| !e.dir && e.safe_path().as_deref() == Some(member.as_path()))
            .ok_or_else(missing)?;
        let size = reader.entries[index].size;
        if !prefix && size > limit as u64 {
            return Err(io::Error::other(tr!(
                "Файл слишком большой для просмотра",
                "File is too large to preview"
            )));
        }
        let mut out = Bounded {
            data: Vec::new(),
            limit,
        };
        let result = reader.extract(index, &mut out, |_| {
            if cancel.load(Ordering::Relaxed) {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                Ok(())
            }
        });
        match result {
            Err(e)
                if prefix && e.kind() == io::ErrorKind::FileTooLarge && out.data.len() == limit => {
            }
            other => other?,
        }
        Ok((out.data, size))
    } else {
        let file = fs::File::open(path)?;
        let size = file.metadata()?.len();
        if !prefix && size > limit as u64 {
            return Err(io::Error::other(tr!(
                "Файл слишком большой для просмотра",
                "File is too large to preview"
            )));
        }
        let mut data = Vec::new();
        file.take(limit as u64).read_to_end(&mut data)?;
        Ok((data, size))
    }
}

struct Bounded {
    data: Vec<u8>,
    limit: usize,
}
impl Write for Bounded {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let count = buf.len().min(self.limit - self.data.len());
        if count == 0 {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.data.extend_from_slice(&buf[..count]);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn size(path: &Path) -> io::Result<u64> {
    let (archive, member) = location(path).ok_or_else(missing)?;
    if d64_extension(&archive) && member.as_os_str().is_empty() {
        if monkey_commander_domain::remote::is_remote(&archive) {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        return Ok(fs::metadata(archive)?.len());
    }
    if let Some((image, entry)) =
        disk_location(&archive, &member)?.filter(|(_, e)| !e.as_os_str().is_empty())
    {
        return disk::stat(&image, &entry).map(|meta| meta.size);
    }
    let reader = ZipReader::open(&archive)?;
    Ok(reader
        .entries
        .iter()
        .filter(|e| {
            !e.dir
                && e.safe_path()
                    .is_some_and(|p| p == member || p.starts_with(&member))
        })
        .map(|e| e.size)
        .sum())
}

/// Returns true when a file was written. Directories and skipped conflicts count separately.
pub(crate) fn extract_entry(
    reader: &mut ZipReader,
    index: usize,
    target: &Path,
    overwrite: bool,
    rep: &mut Reporter,
) -> io::Result<bool> {
    let entry = &reader.entries[index];
    crate::safe_write::check_target(target)?;
    if entry.dir {
        fs::create_dir_all(target)?;
        return Ok(false);
    }
    rep.current = entry.name.clone();
    rep.tick(false);
    if !overwrite && target.try_exists()? {
        rep.skipped += 1;
        rep.done += entry.size;
        rep.tick(false);
        return Ok(false);
    }
    let modified = entry.modified();
    crate::safe_write::write_staged(target, overwrite, |output, _| {
        reader.extract(index, output, |n| {
            rep.check()?;
            rep.done += n;
            rep.tick(false);
            Ok(())
        })?;
        if let Some(time) = modified {
            let _ = output.set_modified(time);
        }
        rep.check()
    })?;
    Ok(true)
}

pub fn extract_to(
    source: &Path,
    dest: &Path,
    overwrite: bool,
    rep: &mut Reporter,
) -> io::Result<()> {
    let (archive, member) = location(source).ok_or_else(missing)?;
    if let Some((image, entry)) =
        disk_location(&archive, &member)?.filter(|(_, e)| !e.as_os_str().is_empty())
    {
        return disk::extract_to(&image, &entry, dest, overwrite, rep);
    }
    let mut reader = ZipReader::open(&archive)?;
    let mut found = false;
    for i in 0..reader.entries.len() {
        rep.check()?;
        let e = &reader.entries[i];
        let Some(relative) = e.safe_path() else {
            continue;
        };
        let target = if relative == member {
            dest.to_path_buf()
        } else if let Ok(rest) = relative.strip_prefix(&member) {
            dest.join(rest)
        } else {
            continue;
        };
        found = true;
        extract_entry(&mut reader, i, &target, overwrite, rep)?;
    }
    if !found {
        return Err(missing());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fsops::StdFileOps, zip::ZipWriter};
    use monkey_commander_core::{panel::Panel, ports::FileOps, Waker};
    use monkey_commander_domain::OpSpec;

    struct Fixture {
        root: PathBuf,
        zip: PathBuf,
    }
    impl Fixture {
        fn new(label: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("monkey-commander-archive-{label}-{}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            let zip = root.join("test.zip");
            let mut writer = ZipWriter::create(&zip).unwrap();
            // Implicit folders, an explicit empty folder, Unicode, unsafe paths.
            for (name, bytes) in [
                ("docs/nested/a.txt", "hello"),
                ("docs/b.txt", "world"),
                ("фото.txt", "данные"),
                ("../evil.txt", "bad"),
                ("/absolute.txt", "bad"),
                ("CON.txt", "bad"),
            ] {
                writer
                    .add_file(name, &mut bytes.as_bytes(), None, |_| Ok(()))
                    .unwrap();
            }
            writer.add_dir("empty/", None).unwrap();
            writer
                .add_file("big.txt", &mut &vec![b'x'; 1024 * 1024][..], None, |_| {
                    Ok(())
                })
                .unwrap();
            writer.finish().unwrap();
            Self { root, zip }
        }
        fn copy(
            &self,
            sources: Vec<PathBuf>,
            dest: PathBuf,
            overwrite: bool,
        ) -> Result<String, String> {
            self.run(OpSpec::Copy { sources, dest, overwrite })
        }
        fn run(&self, operation: OpSpec) -> Result<String, String> {
            let mut job = StdFileOps.start(&operation, Waker::noop());
            for _ in 0..500 {
                job.poll();
                if let Some(result) = job.finished.take() {
                    return result;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("extraction timed out");
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn d64_import_queue_round_trips_native_zip_disk_and_ftp_sources() {
        let f = Fixture::new("d64-import");
        let target = f.root.join("target.d64");
        fs::write(&target, blank::blank_d64()).unwrap();
        let host = f.root.join("game.PRG");
        fs::write(&host, [1, 8, 10, 255]).unwrap();
        let archive = f.root.join("media.zip");
        let mut zip = ZipWriter::create(&archive).unwrap();
        zip.add_file("docs/notes.seq", &mut &b"ABC"[..], None, |_| Ok(())).unwrap();
        zip.add_file("nested.d64", &mut &blank::blank_d64()[..], None, |_| Ok(())).unwrap();
        zip.finish().unwrap();
        let other = f.root.join("other.d64");
        fs::write(&other, d64_fixture()).unwrap();
        let (served, site) = crate::ftp_test_server::served("d64-import-source");
        fs::write(served.join("home/relay.seq"), [0, 13, 255]).unwrap();
        let import = |sources, overwrite| f.run(OpSpec::ImportD64 { sources, dest: target.clone(), overwrite });
        import(vec![host.clone(), archive.join("docs/notes.seq"), other.join("SAME.prg"), site.path("/home/relay.seq")], false).unwrap();
        let flag = AtomicBool::new(false);
        let payload = |name: &str| read(&target.join(name), 500, false, &flag).unwrap().0;
        assert_eq!(payload("GAME.prg"), [1, 8, 10, 255]);
        assert_eq!(payload("NOTES.seq"), b"ABC");
        assert_eq!(payload("SAME.prg"), [1, 8, 0]);
        assert_eq!(payload("RELAY.seq"), [0, 13, 255]);
        assert_eq!(fs::read(&host).unwrap(), [1, 8, 10, 255]);
        let id = same_file::Handle::from_path(&target).unwrap();
        fs::write(&host, vec![42; crate::d64::MAX_IMPORT_BYTES + 5]).unwrap();
        import(vec![host.clone()], false).unwrap();
        assert_eq!(same_file::Handle::from_path(&target).unwrap(), id);
        assert_eq!(payload("GAME.prg"), [1, 8, 10, 255]);
        assert!(import(vec![host.clone()], true).is_err());
        assert_eq!(same_file::Handle::from_path(&target).unwrap(), id);
        drop(id);
        fs::write(&host, [1, 8, 32]).unwrap();
        import(vec![host.clone()], true).unwrap();
        assert_eq!(payload("GAME.prg"), [1, 8, 32]);
        let nested = archive.join("nested.d64");
        assert!(!is_d64_destination(&nested));
        assert!(f.run(OpSpec::ImportD64 { sources: vec![host], dest: nested, overwrite: true }).is_err());
        crate::net::disconnect(&site);
        fs::remove_dir_all(served).unwrap();
    }

    #[test]
    fn d64_import_rejects_the_whole_batch_if_a_source_or_destination_is_invalid() {
        let f = Fixture::new("d64-import-failure");
        let target = f.root.join("target.d64");
        let original = blank::blank_d64();
        fs::write(&target, &original).unwrap();
        let source = f.root.join("valid.prg");
        fs::write(&source, [1, 8, 0]).unwrap();
        let folder = f.root.join("folder.seq");
        fs::create_dir(&folder).unwrap();
        let import = |sources, dest: &Path| f.run(OpSpec::ImportD64 { sources, dest: dest.to_owned(), overwrite: true });
        for invalid in [&folder, &f.root.join("missing.seq"), &f.zip] {
            assert!(import(vec![source.clone(), invalid.clone()], &target).is_err());
            assert_eq!(fs::read(&target).unwrap(), original);
        }
        let permissions = fs::metadata(&target).unwrap().permissions();
        let mut readonly = permissions.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&target, readonly).unwrap();
        assert!(import(vec![source.clone()], &target).is_err());
        fs::set_permissions(&target, permissions).unwrap();
        assert_eq!(fs::read(&target).unwrap(), original);
        let missing = f.root.join("gone.d64");
        assert!(import(vec![source.clone()], &missing).is_err());
        assert!(!missing.exists());
        fs::write(&target, b"not a disk").unwrap();
        assert!(import(vec![source], &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"not a disk");
    }

    fn d64_fixture() -> Vec<u8> {
        let mut data = vec![0; 683 * 256];
        let header = 17 * 21 * 256;
        data[header..header + 3].copy_from_slice(&[18, 1, b'A']);
        data[header + 256 + 1] = 255;
        let names: &[(&[u8], u8)] = &[
            (b"SAME", 0x82),
            (b"SAME", 0x82),
            (b"A/B:BAD", 0x81),
            (b"CON", 0x82),
            (b"BROKEN", 0x02),
        ];
        for (index, &(name, flags)) in names.iter().enumerate() {
            let slot = header + 256 + index * 32;
            data[slot + 2..slot + 5].copy_from_slice(&[flags, 1, index as u8]);
            data[slot + 5..slot + 5 + name.len()].copy_from_slice(name);
            data[slot + 30] = 1;
            let sector = index * 256;
            data[sector..sector + 5].copy_from_slice(&[0, 4, 0x01, 0x08, index as u8]);
        }
        data
    }

    #[test]
    fn d64_folder_copies_independent_safe_files_and_preserves_the_source() {
        let f = Fixture::new("d64-folder");
        let disk = f.root.join("games.D64");
        let original = d64_fixture();
        fs::write(&disk, &original).unwrap();
        let zip = f.root.join("collection.zip");
        let mut writer = ZipWriter::create(&zip).unwrap();
        writer
            .add_file("disks/game.d64", &mut original.as_slice(), None, |_| Ok(()))
            .unwrap();
        writer
            .add_file(
                "folder.d64/plain.txt",
                &mut b"normal ZIP folder".as_slice(),
                None,
                |_| Ok(()),
            )
            .unwrap();
        writer.finish().unwrap();
        assert!(!is_d64_member(&zip.join("folder.d64/plain.txt")));
        assert_eq!(
            read_dir(&zip.join("folder.d64"), &AtomicBool::new(false)).unwrap()[0].name,
            "plain.txt"
        );
        let plain_dir = f.root.join("actual folder.d64");
        fs::create_dir(&plain_dir).unwrap();
        assert!(location(&plain_dir).is_none());

        for (index, image) in [disk.clone(), zip.join("disks/game.d64")]
            .into_iter()
            .enumerate()
        {
            let out = f.root.join(format!("out-{index}"));
            fs::create_dir(&out).unwrap();
            let flag = AtomicBool::new(false);
            let entries = read_dir(&image, &flag).unwrap();
            assert_eq!(
                entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
                [
                    "SAME.prg",
                    "SAME (2).prg",
                    "A_B_BAD.seq",
                    "_CON.prg",
                    "BROKEN.prg"
                ]
            );
            let a = entries[0].path.clone();
            let b = entries[1].path.clone();
            assert!(is_d64_member(&b));
            assert_eq!(stat(&b).unwrap().size, 3);
            assert_eq!(read(&b, 3, false, &flag).unwrap().0, [1, 8, 1]);
            f.copy(
                vec![
                    a.clone(),
                    b.clone(),
                    entries[2].path.clone(),
                    entries[3].path.clone(),
                ],
                out.clone(),
                false,
            )
            .unwrap();
            assert_eq!(fs::read(out.join("SAME.prg")).unwrap(), [1, 8, 0]);
            assert_eq!(fs::read(out.join("SAME (2).prg")).unwrap(), [1, 8, 1]);
            assert_eq!(fs::read(out.join("A_B_BAD.seq")).unwrap(), [1, 8, 2]);
            assert_eq!(fs::read(out.join("_CON.prg")).unwrap(), [1, 8, 3]);
            let existing = out.join("already.prg");
            fs::write(&existing, b"keep").unwrap();
            f.copy(vec![b.clone()], existing.clone(), false).unwrap();
            assert_eq!(fs::read(&existing).unwrap(), b"keep");
            assert!(
                f.copy(vec![entries[4].path.clone()], existing.clone(), true)
                    .is_err()
            );
            assert_eq!(fs::read(&existing).unwrap(), b"keep");
            assert!(f.copy(vec![b.clone()], image.clone(), true).is_err());
            assert!(
                f.run(OpSpec::Delete {
                    sources: vec![a.clone()]
                })
                .is_err()
            );
            assert!(
                f.run(OpSpec::Move {
                    sources: vec![a],
                    dest: out,
                    overwrite: true
                })
                .is_err()
            );
            assert_eq!(
                read(&image, original.len(), false, &flag).unwrap().0,
                original
            );
        }
        assert_eq!(fs::read(disk).unwrap(), original);
    }

    #[test]
    fn d64_member_copies_to_ftp_and_checks_bad_chains_before_overwriting() {
        let f = Fixture::new("d64-ftp");
        let image = f.root.join("game.d64");
        fs::write(&image, d64_fixture()).unwrap();
        let (storage, site) = crate::ftp_test_server::served("d64-source");
        f.copy(vec![image.join("SAME (2).prg")], site.path("/home"), false)
            .unwrap();
        let dest = storage.join("home/SAME (2).prg");
        assert_eq!(fs::read(&dest).unwrap(), [1, 8, 1]);
        assert!(
            f.copy(
                vec![image.join("BROKEN.prg")],
                site.path("/home/SAME (2).prg"),
                true
            )
            .is_err()
        );
        assert_eq!(fs::read(dest).unwrap(), [1, 8, 1]);
        crate::net::disconnect(&site);
        fs::remove_dir_all(storage).unwrap();
    }

    #[test]
    fn ftp_d64_view_lists_extracts_and_refreshes_without_writing_the_remote_image() {
        use monkey_commander_domain::remote;
        let f = Fixture::new("ftp-d64-view");
        let (storage, site) = crate::ftp_test_server::served("d64-view");
        let disk = storage.join("home/game.D64");
        let original = d64_fixture();
        fs::write(&disk, &original).unwrap();
        fs::create_dir(storage.join("home/folder.d64")).unwrap();
        fs::write(storage.join("home/folder.d64/plain.txt"), b"plain").unwrap();
        let raw = site.path("/home/game.D64");
        let view = remote::d64_view(&raw).unwrap();
        let member = view.join("SAME (2).prg");
        let other = view.join("SAME.prg");
        let flag = AtomicBool::new(false);
        let mut panel = Panel::new(site.path("/home"), false, crate::services(Waker::noop()));
        panel.wait_loaded();
        panel.navigate(view.clone()).unwrap();
        panel.wait_loaded();
        assert!(panel.error.is_none(), "{:?}", panel.error);
        assert!(panel.all.iter().any(|e| e.path == member));
        panel.go_up().unwrap();
        panel.wait_loaded();
        assert_eq!(panel.path, site.path("/home"));
        assert_eq!(panel.current().unwrap().path, raw);
        panel.navigate(site.path("/home/folder.d64")).unwrap();
        panel.wait_loaded();
        assert!(panel.all.iter().any(|e| e.path == site.path("/home/folder.d64/plain.txt")));
        assert_eq!(read(&member, 10, false, &flag).unwrap().0, [1, 8, 1]);
        let out = f.root.join("out");
        f.copy(vec![member.clone(), other], out.clone(), false).unwrap();
        assert_eq!(fs::read(out.join("SAME (2).prg")).unwrap(), [1, 8, 1]);
        assert_eq!(fs::read(out.join("SAME.prg")).unwrap(), [1, 8, 0]);
        #[cfg(windows)]
        assert!(fs::read(out.join("SAME.prg:Zone.Identifier")).unwrap().starts_with(b"[ZoneTransfer]"));
        f.copy(vec![member.clone()], site.path("/home/extracted.prg"), true).unwrap();
        assert_eq!(fs::read(storage.join("home/extracted.prg")).unwrap(), [1, 8, 1]);
        let target = f.root.join("copies.d64");
        fs::write(&target, blank::blank_d64()).unwrap();
        f.run(OpSpec::ImportD64 { sources: vec![member.clone()], dest: target.clone(), overwrite: false }).unwrap();
        assert_eq!(read(&target.join("SAME (2).prg"), 32, false, &flag).unwrap().0, [1, 8, 1]);
        f.copy(vec![raw.clone()], out.clone(), false).unwrap();
        assert_eq!(fs::read(out.join("game.D64")).unwrap(), original);
        let invalid = view.join("not-a-folder/anything");
        for path in [&view, &member, &invalid] {
            assert!(crate::xfer::write_all(path, b"do not publish").is_err());
            assert!(f.copy(vec![out.join("SAME.prg")], path.clone(), true).is_err());
            assert!(f.run(OpSpec::Delete { sources: vec![path.clone()] }).is_err());
        }
        for target in [&raw, &site.path("/home/./GAME.d64")] {
            assert!(f.copy(vec![member.clone()], target.clone(), true).is_err());
        }
        assert_eq!(fs::read(&disk).unwrap(), original);
        fs::write(&disk, blank::blank_d64()).unwrap();
        assert!(read_dir(&view, &flag).unwrap().is_empty());
        assert!(f.copy(vec![member.clone()], out.join("SAME.prg"), true).is_err());
        assert_eq!(fs::read(out.join("SAME.prg")).unwrap(), [1, 8, 0]);
        fs::write(&disk, vec![0; crate::d64::MAX_IMAGE_BYTES + 1]).unwrap();
        assert!(read_dir(&view, &flag).is_err());
        fs::write(&disk, b"invalid").unwrap();
        assert!(read_dir(&view, &flag).is_err());
        crate::net::disconnect(&site);
        fs::remove_dir_all(storage).unwrap();
    }

    #[test]
    fn folders_navigation_history_filtering_and_bounded_reads() {
        let f = Fixture::new("browse");
        let cancel = AtomicBool::new(false);
        let names: Vec<String> = read_dir(&f.zip, &cancel)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["big.txt", "docs", "empty", "фото.txt"]);
        assert!(read_dir(&f.zip.join("empty"), &cancel).unwrap().is_empty());
        assert!(read_dir(&f.zip.join("missing"), &cancel).is_err());
        assert!(stat(&f.zip.join("docs")).unwrap().is_dir);
        let mut p = Panel::new(f.root.clone(), false, crate::services(Waker::noop()));
        p.navigate(f.zip.clone()).unwrap();
        p.wait_loaded();
        p.navigate(f.zip.join("docs")).unwrap();
        p.wait_loaded();
        assert_eq!(p.files, 1);
        assert_eq!(p.dirs, 1);
        p.go_up().unwrap();
        p.wait_loaded();
        assert_eq!(p.current().unwrap().name, "docs");
        p.go_back().unwrap();
        p.wait_loaded();
        assert_eq!(p.path, f.zip.join("docs"));
        p.go_forward().unwrap();
        p.wait_loaded();
        p.filter = ".txt".into();
        p.apply_filter();
        assert_eq!(p.visible.len(), 2);
        assert_eq!(
            read(&f.zip.join("docs/nested/a.txt"), 20, false, &cancel)
                .unwrap()
                .0,
            b"hello"
        );
        let (prefix, size) = read(&f.zip.join("big.txt"), 512, true, &cancel).unwrap();
        assert_eq!(prefix, vec![b'x'; 512]);
        assert_eq!(size, 1024 * 1024);
        assert!(read(&f.zip.join("big.txt"), 512, false, &cancel).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(read_dir(&f.zip, &cancel).is_err());
    }

    #[test]
    fn selected_extraction_handles_nested_empty_unicode_conflicts_and_readonly() {
        let f = Fixture::new("extract");
        let out = f.root.join("out");
        f.copy(
            vec![
                f.zip.join("docs"),
                f.zip.join("empty"),
                f.zip.join("фото.txt"),
            ],
            out.clone(),
            false,
        )
        .unwrap();
        assert_eq!(fs::read(out.join("docs/nested/a.txt")).unwrap(), b"hello");
        assert!(out.join("empty").is_dir());
        assert_eq!(fs::read_to_string(out.join("фото.txt")).unwrap(), "данные");
        assert!(!out.join("big.txt").exists());
        fs::write(out.join("фото.txt"), b"keep").unwrap();
        f.copy(vec![f.zip.join("фото.txt")], out.clone(), false)
            .unwrap();
        assert_eq!(fs::read(out.join("фото.txt")).unwrap(), b"keep");
        f.copy(vec![f.zip.join("фото.txt")], out.clone(), true)
            .unwrap();
        assert_eq!(fs::read_to_string(out.join("фото.txt")).unwrap(), "данные");
        let renamed = f.root.join("renamed.txt");
        f.copy(vec![f.zip.join("docs/b.txt")], renamed.clone(), false)
            .unwrap();
        assert_eq!(fs::read(renamed).unwrap(), b"world");
        assert!(f
            .copy(vec![f.zip.join("docs")], f.zip.join("new"), false)
            .is_err());
        assert!(crate::fsops::validate_operation(&OpSpec::Move {
            sources: vec![f.zip.join("docs")],
            dest: out,
            overwrite: false
        })
        .is_err());
        assert!(crate::fsops::validate_operation(&OpSpec::Delete {
            sources: vec![f.zip.join("docs")]
        })
        .is_err());
        assert!(!f.root.join("evil.txt").exists());
    }

    #[test]
    fn corrupt_crc_preserves_existing_destination_and_cleans_staging() {
        let f = Fixture::new("crc");
        let mut bytes = fs::read(&f.zip).unwrap();
        let central = bytes
            .windows(4)
            .position(|b| b == [0x50, 0x4b, 0x01, 0x02])
            .unwrap();
        bytes[central + 16] ^= 1;
        fs::write(&f.zip, bytes).unwrap();
        let dest = f.root.join("keep.txt");
        fs::write(&dest, b"keep").unwrap();
        assert!(f
            .copy(vec![f.zip.join("docs/nested/a.txt")], dest.clone(), true)
            .is_err());
        assert_eq!(fs::read(dest).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&f.root).unwrap().count(), 2);

        let out = f.root.join("out");
        let nested = out.join("docs/nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("a.txt"), b"original").unwrap();
        assert!(f.run(OpSpec::Unzip { archive: f.zip.clone(), dest: out, overwrite: true }).is_err());
        assert_eq!(fs::read(nested.join("a.txt")).unwrap(), b"original");
        assert_eq!(fs::read_dir(nested).unwrap().count(), 1);
    }

    #[test]
    fn full_extraction_rejects_a_linked_directory_before_writing() {
        let f = Fixture::new("link");
        let out = f.root.join("out");
        let outside = f.root.join("outside");
        fs::create_dir(&out).unwrap();
        fs::create_dir(&outside).unwrap();
        let link = out.join("docs");
        #[cfg(windows)]
        {
            // A junction works without the Windows developer-mode symlink privilege.
            let result = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command",
                    "New-Item -ErrorAction Stop -ItemType Junction -Path $env:MONKEY_COMMANDER_LINK -Target $env:MONKEY_COMMANDER_TARGET | Out-Null"])
                .env("MONKEY_COMMANDER_LINK", &link)
                .env("MONKEY_COMMANDER_TARGET", &outside)
                .output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        for dest in [&out, &link.join("new-root")] {
            assert!(f.run(OpSpec::Unzip { archive: f.zip.clone(), dest: dest.clone(), overwrite: true }).is_err());
            assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        }
    }
}
