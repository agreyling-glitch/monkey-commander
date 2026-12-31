//! GVfs SMB does not support copying POSIX permissions onto a replacement.
//! Close the staged writer and check the bytes on the share before renaming it.
use super::{Monitor, safe_write};
use crate::fsops::linux_smb;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

pub(super) fn save(
    path: &Path,
    replace: bool,
    bytes: &[u8],
    monitor: &Monitor<'_>,
    validate_source: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    linux_smb::check_item(path).map_err(io::Error::other)?;
    linux_smb::check_mount(path)?;
    safe_write::check_target(path)?;
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    // Never recreate a disconnected folder. GVfs can require a write-only handle.
    monitor.stage("Writing the expansion image to the SMB share…");
    let (mut file, stage) = tempfile::Builder::new()
        .prefix(".mc-memory-")
        .make_in(parent, |name| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(name)
        })?
        .into_parts();
    monitor.copy(bytes, &mut file, bytes.len() as u64)?;
    linux_smb::finish_write(file)?;

    // The FTP recheck may block. Read the stage after it finishes so changes
    // made on the share during that wait cannot pass verification.
    validate_source()?;
    monitor.stage("Checking the saved bytes on the SMB share…");
    {
        safe_write::check_target(&stage)?;
        let mut input = File::open(&stage)?;
        let mut buffer = [0u8; 32768];
        for chunk in bytes.chunks(buffer.len()) {
            monitor.check().map_err(io::Error::other)?;
            input.read_exact(&mut buffer[..chunk.len()])?;
            if &buffer[..chunk.len()] != chunk {
                return Err(io::Error::other(
                    "The staged SMB image failed verification.",
                ));
            }
        }
        if input.read(&mut buffer[..1])? != 0 {
            return Err(io::Error::other(
                "The staged SMB image grew during verification.",
            ));
        }
    }
    linux_smb::check_mount(path)?;
    safe_write::check_target(&stage)?;
    safe_write::check_target(path)?;
    crate::safety::check_file(path, replace).map_err(io::Error::other)?;
    monitor.check().map_err(io::Error::other)?;
    // A lost reply during publication has an unknown outcome. Never replay it.
    if replace {
        stage.persist(path)
    } else {
        stage.persist_noclobber(path)
    }
    .map_err(|e| {
        io::Error::other(format!(
            "Check {} on the SMB share. {}",
            path.display(),
            e.error
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ultimate::reu::Update;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn staged_share_save_preserves_the_original_on_cancel_change_or_collision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("RAM disque.georam");
        fs::write(&path, b"original").unwrap();
        let data = vec![7; 128 * 1024];
        let check = || {
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        };
        let monitor = Monitor::default();
        assert!(save(&path, false, &data, &monitor, || Ok(())).is_err());
        check();
        assert!(
            save(&path, true, &data, &monitor, || Err(io::Error::other(
                "FTP image changed"
            )))
            .is_err()
        );
        check();
        let cancelled = Arc::new(AtomicBool::new(false));
        let monitor = Monitor {
            cancelled: cancelled.clone(),
            report: &|update| {
                if matches!(update, Update::Bytes { done: 32768, .. }) {
                    cancelled.store(true, Ordering::Relaxed);
                }
            },
        };
        let err = save(&path, true, &data, &monitor, || {
            panic!("cancelled before commit")
        })
        .unwrap_err();
        assert!(err.to_string().contains("cancelled"));
        check();

        let err = save(&path, true, &data, &Monitor::default(), || {
            let stage = dir
                .path()
                .read_dir()?
                .map(|entry| entry.unwrap().path())
                .find(|p| *p != path)
                .unwrap();
            fs::write(stage, vec![0; data.len()])
        })
        .unwrap_err();
        assert!(err.to_string().contains("verification"));
        check();
    }
}
