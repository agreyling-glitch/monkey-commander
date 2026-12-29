use monkey_commander_domain::tr;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

/// Reject links and junctions anywhere on the destination path, including its leaf.
pub(crate) fn check_target(path: &Path) -> io::Result<()> {
    if monkey_commander_domain::remote::is_d64_view(path) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            tr!(
                "Образ FTP доступен только для чтения.",
                "This FTP disk image is read-only."
            ),
        ));
    }
    for part in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(part) {
            Ok(meta) if crate::stdfs::is_link(&meta) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    tr!(
                        "Нельзя записать файл через ссылку",
                        "Cannot write through a link or junction"
                    ),
                ));
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

/// Write beside the destination and publish the complete file only after validation.
pub(crate) fn write_staged(
    target: &Path,
    overwrite: bool,
    write: impl FnOnce(&mut File, &Path) -> io::Result<()>,
) -> io::Result<()> {
    write_staged_checked(target, overwrite, write, || Ok(()))
}

pub(crate) fn write_staged_checked(
    target: &Path,
    overwrite: bool,
    write: impl FnOnce(&mut File, &Path) -> io::Result<()>,
    before_commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    check_target(target)?;
    let parent = parent_folder(target);
    fs::create_dir_all(parent)?;
    stage_in(parent, target, overwrite, write, before_commit)
}

/// Create a complete new file in a folder the user already opened. Never
/// recreate the parent if it disappeared while the dialog was open.
pub(crate) fn create_staged(
    target: &Path,
    write: impl FnOnce(&mut File, &Path) -> io::Result<()>,
) -> io::Result<()> {
    create_staged_checked(target, write, || Ok(()))
}

pub(crate) fn create_staged_checked(
    target: &Path,
    write: impl FnOnce(&mut File, &Path) -> io::Result<()>,
    before_commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    check_target(target)?;
    stage_in(parent_folder(target), target, false, write, before_commit)
}

fn parent_folder(target: &Path) -> &Path {
    target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn stage_in(
    parent: &Path,
    target: &Path,
    overwrite: bool,
    write: impl FnOnce(&mut File, &Path) -> io::Result<()>,
    before_commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let previous = if overwrite {
        match fs::metadata(target) {
            Ok(meta) => Some(meta),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(err),
        }
    } else {
        None
    };
    let mut staging = staging_file(parent, previous.is_none())?;
    let staging_path = staging.path().to_owned();
    write(staging.as_file_mut(), &staging_path)?;
    staging.as_file_mut().flush()?;
    check_target(target)?;
    if let Some(previous) = previous {
        #[cfg(windows)]
        {
            if !previous.is_file() || previous.permissions().readonly() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            return replace_existing(staging, target, parent, before_commit);
        }
        #[cfg(not(windows))]
        {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                staging
                    .as_file()
                    .set_permissions(fs::Permissions::from_mode(
                        previous.permissions().mode() & 0o777,
                    ))?;
            }
            before_commit()?;
            return staging.persist(target).map(|_| ()).map_err(|err| err.error);
        }
    }
    before_commit()?;
    staging
        .persist_noclobber(target)
        .map(|_| ())
        .map_err(|err| err.error)
}

/// Stage in the destination directory, including for verified multi-file batches.
pub(crate) fn staging_file(parent: &Path, _new: bool) -> io::Result<tempfile::NamedTempFile> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_DELETE;
        // Keep the unfinished data private even in a shared destination folder.
        tempfile::Builder::new().make_in(parent, |name| {
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .share_mode(FILE_SHARE_DELETE)
                .open(name)
        })
    }
    #[cfg(not(windows))]
    {
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        if _new {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o666));
        }
        builder.tempfile_in(parent)
    }
}

/// ReplaceFileW preserves the existing DACL and named streams. Supplying a backup
/// name also lets us restore the original if Windows fails between its two renames.
#[cfg(windows)]
fn replace_existing(
    staging: tempfile::NamedTempFile,
    target: &Path,
    parent: &Path,
    before_commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, ReplaceFileW};

    let parent = fs::canonicalize(parent)?;
    let backup_dir = tempfile::tempdir_in(&parent)?;
    let backup = backup_dir.path().join("original");
    let staging = staging.into_temp_path(); // ReplaceFileW requires an exclusive open.
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let dest = wide(&parent.join(target.file_name().ok_or(io::ErrorKind::InvalidInput)?));
    let source = wide(&parent.join(staging.file_name().ok_or(io::ErrorKind::InvalidInput)?));
    let original = wide(&backup);
    before_commit()?;
    if unsafe {
        ReplaceFileW(
            dest.as_ptr(),
            source.as_ptr(),
            original.as_ptr(),
            0,
            null(),
            null(),
        )
    } != 0
    {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    if !matches!(fs::symlink_metadata(&backup), Err(e) if e.kind() == io::ErrorKind::NotFound)
        && unsafe { MoveFileExW(original.as_ptr(), dest.as_ptr(), 0) } == 0
    {
        // Never discard the only recoverable original or overwrite a concurrent writer.
        let _ = backup_dir.keep();
        return Err(io::Error::new(
            err.kind(),
            format!("{err}. Original: {}", backup.display()),
        ));
    }
    Err(err)
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn overwrite_retains_existing_streams_and_uses_the_new_origin_marker() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("example.txt");
        let stream = |path: &Path, name: &str| {
            let mut value = OsString::from(path);
            value.push(":");
            value.push(name);
            value
        };
        fs::write(&file, b"old").unwrap();
        fs::write(stream(&file, "extra"), b"retain").unwrap();
        fs::write(stream(&file, "Zone.Identifier"), b"old marker").unwrap();
        write_staged(&file, true, |out, tmp| {
            out.write_all(b"new")?;
            fs::write(stream(tmp, "Zone.Identifier"), b"new marker")
        })
        .unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::read(stream(&file, "extra")).unwrap(), b"retain");
        assert_eq!(
            fs::read(stream(&file, "Zone.Identifier")).unwrap(),
            b"new marker"
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
