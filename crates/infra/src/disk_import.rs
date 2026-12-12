//! F5 import into an existing native or explicitly connected Ultimate D64.
mod ultimate_ftp;
pub(crate) use ultimate_ftp::create_blank_on_ultimate;
use crate::{archive, d64, safe_write, stdfs::StdFs, xfer};
use monkey_commander_core::{job::Reporter, ports::FileSystem};
use monkey_commander_domain::{remote, tr, trf};
use same_file::Handle;
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

fn source_name(path: &Path) -> Result<(String, d64::ImportType), String> {
    let name = remote::file_name(path)
        .or_else(|| path.file_name()?.to_str().map(str::to_owned))
        .unwrap_or_default();
    let file = Path::new(&name);
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let ty = if ext.eq_ignore_ascii_case("prg") {
        d64::ImportType::Prg
    } else if ext.eq_ignore_ascii_case("seq") {
        d64::ImportType::Seq
    } else {
        return Err(trf!(
            "{}: выберите файл .prg или .seq",
            "{}: select a .prg or .seq file",
            path.display()
        ));
    };
    Ok((
        file.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned(),
        ty,
    ))
}

pub fn tapecart_destination(path: &Path) -> bool {
    use monkey_commander_domain::paths::{is_tapecart, tapecart_parts};
    if let Some((raw, member)) = tapecart_parts(path) {
        return member.as_os_str().is_empty() && remote::split(&raw).is_some_and(|(site, _)| crate::ftp::is_ultimate(&site));
    }
    is_tapecart(path) && !remote::is_remote(path) && fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !crate::stdfs::is_link(&m))
}

pub(super) fn validate(sources: &[PathBuf], dest: &Path) -> Result<(), String> {
    if tapecart_destination(dest) {
        if sources.is_empty() || sources.iter().any(|p| !p.extension().is_some_and(|s| s.eq_ignore_ascii_case("prg"))) {
            return Err("Select one or more PRG files for the Tapecart volume.".into());
        }
        return Ok(());
    }
    if remote::is_d64_view(dest) {
        ultimate_ftp::destination(dest)?;
    } else if !archive::is_d64_destination(dest) {
        return Err(tr!(
            "Выберите существующий файл D64 вне архива.",
            "Select an existing D64 file outside an archive."
        )
        .into());
    }
    if sources.is_empty() {
        return Err(tr!("Выберите файл PRG или SEQ.", "Select a PRG or SEQ file.").into());
    }
    for source in sources {
        source_name(source)?;
    }
    Ok(())
}

fn writable_file(file: &File) -> io::Result<()> {
    let m = file.metadata()?;
    if !m.is_file() || m.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            tr!(
                "Образ недоступен для записи.",
                "The image is read-only."
            ),
        ));
    }
    Ok(())
}

fn read_image(file: &mut File, limit: usize) -> io::Result<Vec<u8>> {
    file.rewind()?;
    let mut data = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(data)
}

struct Snapshot {
    original: Handle,
    data: Vec<u8>,
}

impl Snapshot {
    fn open(dest: &Path) -> io::Result<Self> {
        safe_write::check_target(dest)?;
        let mut options = fs::OpenOptions::new();
        // Require the user's data-write access even if the parent folder permits replacement.
        options.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
            options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
        }
        let mut file = options.open(dest)?;
        writable_file(&file)?;
        let limit = if monkey_commander_domain::paths::is_tapecart(dest) { crate::tapecart::MAX_IMAGE_BYTES } else { d64::MAX_IMAGE_BYTES };
        let data = read_image(&mut file, limit)?;
        Ok(Self {
            original: Handle::from_file(file)?,
            data,
        })
    }

    /// Retain the handle and its commit lock through the atomic replacement.
    /// Re-read through that handle so a same-length in-place edit is detected too.
    fn commit(
        &mut self,
        dest: &Path,
        image: &[u8],
        check_cancel: impl Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        safe_write::write_staged_checked(
            dest,
            true,
            |staged, _| {
                staged.write_all(image)?;
                staged.sync_all()
            },
            || {
                check_cancel()?;
                fs2::FileExt::try_lock_exclusive(self.original.as_file())?;
                writable_file(self.original.as_file())?;
                if read_image(self.original.as_file_mut(), self.data.len())? != self.data
                    || Handle::from_path(dest)? != self.original
                {
                    return Err(io::Error::other(tr!(
                        "Образ D64 изменился во время копирования. Повторите операцию.",
                        "The image changed during the import. Retry the operation."
                    )));
                }
                Ok(())
            },
        )
    }
}

fn source_size(path: &Path) -> io::Result<u64> {
    let (regular, size) = if remote::is_remote(path) || archive::is_member(path) {
        let meta = StdFs.stat(path).ok_or(io::ErrorKind::NotFound)?;
        (!meta.is_dir, meta.size)
    } else {
        let meta = fs::metadata(path)?;
        (meta.is_file(), meta.len())
    };
    if !regular {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            tr!(
                "Выберите обычный файл PRG или SEQ.",
                "Select a regular PRG or SEQ file."
            ),
        ));
    }
    Ok(size)
}

fn read_source(path: &Path, remaining: usize, rep: &Reporter) -> io::Result<Vec<u8>> {
    let limit = remaining + 1;
    let (data, reported) = if remote::is_remote(path) {
        xfer::read_limited(path, limit)?
    } else {
        archive::read(path, limit, false, &rep.cancel)?
    };
    if data.len() > remaining || reported > remaining as u64 {
        return Err(io::Error::other(tr!(
            "Файлы не помещаются на диск D64.",
            "The selected files exceed the available import capacity."
        )));
    }
    // Some FTP servers omit the size, in which case the bounded stream supplies it.
    if reported != data.len() as u64 && !(remote::is_remote(path) && reported == 0) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(data)
}

pub(super) fn run(
    sources: &[PathBuf],
    dest: &Path,
    overwrite: bool,
    rep: &mut Reporter,
) -> Result<String, String> {
    let io = |e: io::Error| e.to_string();
    rep.check().map_err(io)?;
    let tapecart = monkey_commander_domain::paths::is_tapecart(dest);
    let prepare_image = |original: &[u8], rep: &mut Reporter| {
        if tapecart {
            let mut files = Vec::new();
            if sources.len() > 126 { return Err("Select at most 126 PRGs.".into()); }
            for path in sources {
                rep.check().map_err(io)?;
                let (name, kind) = source_name(path)?;
                if kind != d64::ImportType::Prg { return Err("Tapecart imports require PRG files.".into()); }
                let data = read_source(path, 65538, rep).map_err(|e| format!("{}: {e}", path.display()))?;
                files.push((name, data));
            }
            crate::tapecart::import(original, &files, overwrite)
        } else { prepare(sources, original, overwrite, rep) }
    };
    let result = if remote::is_d64_view(dest) || monkey_commander_domain::paths::tapecart_parts(dest).is_some() {
        let snapshot = ultimate_ftp::Snapshot::open(dest)?;
        let result = prepare_image(&snapshot.data, rep)?;
        if result.inserted + result.replaced > 0 {
            snapshot.commit(&result.image, rep)?;
        }
        result
    } else {
        let mut snapshot = Snapshot::open(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        let result = prepare_image(&snapshot.data, rep)?;
        if result.inserted + result.replaced > 0 {
            snapshot
                .commit(dest, &result.image, || rep.check())
                .map_err(|e| format!("{}: {e}", dest.display()))?;
        }
        result
    };
    rep.tick(true);
    Ok(trf!(
        "{}: добавлено {}, заменено {}, пропущено {}",
        "{}: added {}, replaced {}, skipped {}",
        if tapecart { "TCRT" } else { "D64" },
        result.inserted,
        result.replaced,
        result.skipped
    ))
}

fn prepare(
    sources: &[PathBuf],
    original: &[u8],
    overwrite: bool,
    rep: &mut Reporter,
) -> Result<d64::ImportResult, String> {
    let io = |e: io::Error| e.to_string();
    let inputs = sources
        .iter()
        .map(|path| source_name(path))
        .collect::<Result<Vec<_>, _>>()?;
    let names: Vec<_> = inputs.iter().map(|(name, _)| name.as_str()).collect();
    let planned = d64::plan_imports(original, &names, overwrite)?;
    let mut payloads = Vec::with_capacity(sources.len());
    let mut remote_disks = archive::disk::RemoteImages::default();
    let mut remaining = d64::MAX_IMPORT_BYTES;
    rep.total = sources.len() as u64;
    for (path, needed) in sources.iter().zip(planned) {
        rep.check().map_err(io)?;
        rep.current = remote::file_name(path).unwrap_or_else(|| path.display().to_string());
        rep.tick(false);
        let source_error = |e: io::Error| format!("{}: {e}", path.display());
        let member = remote_disks
            .member(path, &rep.cancel)
            .map_err(source_error)?;
        let size = match &member {
            Some((image, name)) => image.size(name),
            None => source_size(path),
        }
        .map_err(source_error)?;
        let data = if needed {
            if size > remaining as u64 {
                return Err(tr!(
                    "Файлы не помещаются на диск D64.",
                    "The selected files exceed the available import capacity."
                )
                .into());
            }
            match member {
                Some((image, name)) => image.extract(&name),
                None => read_source(path, remaining, rep),
            }
            .map_err(source_error)?
        } else {
            Vec::new()
        };
        remaining -= data.len();
        payloads.push(data);
        rep.done += 1;
    }
    let files = inputs
        .iter()
        .zip(&payloads)
        .map(|((name, file_type), data)| d64::ImportFile {
            name,
            file_type: *file_type,
            data,
        })
        .collect::<Vec<_>>();
    rep.check().map_err(io)?;
    d64::import_files(original, &files, overwrite)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d64_import_stale_snapshot_cannot_replace_another_file_or_recreate_a_missing_target() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("target.d64");
        fs::write(&dest, b"same bytes").unwrap();
        let mut snapshot = Snapshot::open(&dest).unwrap();
        fs::rename(&dest, dir.path().join("original.d64")).unwrap();
        fs::write(&dest, b"same bytes").unwrap();
        assert!(snapshot.commit(&dest, b"changed", || Ok(())).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"same bytes");
        drop(snapshot);
        let mut snapshot = Snapshot::open(&dest).unwrap();
        fs::rename(&dest, dir.path().join("replaced.d64")).unwrap();
        assert!(snapshot.commit(&dest, b"changed", || Ok(())).is_err());
        assert!(!dest.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
