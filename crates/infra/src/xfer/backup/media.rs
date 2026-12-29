//! Read-only disk discovery. Keep the verified login and exact FTP name
//! alongside each candidate, including when reopening a search result.
use super::*;
use crate::d64::DiskFormat;
use std::io::Read;

#[derive(Clone)]
pub struct MediaNode {
    device: Arc<Device>,
    path: String,
    wire: String,
    size: Option<u64>,
}

impl PartialEq for MediaNode {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.device, &other.device)
            && self.path == other.path
            && self.wire == other.wire
            && self.size == other.size
    }
}

impl Device {
    pub fn media_folder(
        self: &Arc<Self>,
        path: &str,
        cancel: &AtomicBool,
    ) -> Result<MediaNode, String> {
        check_cancel(cancel)?;
        if path.split('/').any(sensitive) {
            return Err("Choose an ordinary storage folder.".into());
        }
        self.probe(false)?;
        Ok(MediaNode {
            device: self.clone(),
            path: path.to_owned(),
            wire: self.storage_dir(path, cancel, false)?,
            size: None,
        })
    }
}

impl MediaNode {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn location(&self) -> PathBuf {
        self.device.site.path(&self.path)
    }
    pub fn label(&self) -> String {
        format!("{} · {}", self.device.name, self.path)
    }
    pub fn is_dir(&self) -> bool {
        self.size.is_none()
    }
    pub fn check(&self) -> Result<(), String> {
        self.device.check()
    }

    pub fn children(
        &self,
        cancel: &AtomicBool,
    ) -> Result<impl Iterator<Item = Result<Self, String>> + '_, String> {
        if !self.is_dir() {
            return Err("Choose a folder.".into());
        }
        let rows = self
            .device
            .storage_rows(&self.path, &self.wire, cancel, false)?;
        Ok(rows.into_iter().filter_map(|row| {
            let path = format!("{}/{}", self.path.trim_end_matches('/'), row.name);
            // Ignore system volumes and files at the device root.
            if self.path == "/" && (!row.stat.is_dir || !storage_path(&path)) {
                return None;
            }
            if sensitive(&row.name) {
                return None;
            }
            if !storage_path(&path) || row.stat.is_link {
                return Some(Err(format!(
                    "Skipped link or unsafe name in {} · {}",
                    self.path, row.name
                )));
            }
            Some(Ok(Self {
                device: self.device.clone(),
                path,
                wire: format!("{}/{}", self.wire.trim_end_matches('/'), row.wire),
                size: (!row.stat.is_dir).then_some(row.stat.len),
            }))
        }))
    }

    pub fn read_disk(
        &self,
        cancel: &AtomicBool,
        progress: impl FnMut(f32),
    ) -> Result<Vec<u8>, String> {
        check_cancel(cancel)?;
        let size = self.size.ok_or("Choose a disk image.")?;
        let max = DiskFormat::for_path(Path::new(&self.path))
            .ok_or("Unsupported disk image.")?
            .max_bytes();
        if size > max as u64 {
            return Err("Disk image exceeds its format's size limit.".into());
        }
        let file = self.device.open(&self.path)?;
        let reader = file
            .storage_reader(&self.wire, false)
            .map_err(|e| e.to_string())?;
        let bytes = read_bounded(reader, size as usize, max, cancel, progress)?;
        self.check()?;
        Ok(bytes)
    }
}

fn read_bounded(
    mut stream: impl Read,
    size: usize,
    max: usize,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f32),
) -> Result<Vec<u8>, String> {
    let mut buf = [0u8; 32 * 1024];
    let mut bytes = Vec::with_capacity(size.min(max));
    loop {
        check_cancel(cancel)?;
        // Read one extra byte and consume FTP's completion reply at EOF.
        let len = buf.len().min(max + 1 - bytes.len());
        let n = stream.read(&mut buf[..len]).map_err(|e| e.to_string())?;
        check_cancel(cancel)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
        if bytes.len() > max {
            return Err("Disk image exceeds its format's size limit.".into());
        }
        if size > 0 {
            progress((bytes.len() as f32 / size as f32).min(1.));
        }
    }
    if size != 0 && size != bytes.len() {
        return Err("Disk size changed or transfer incomplete. Rescan the folder.".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_size_even_with_missing_ftp_length() {
        let cancel = AtomicBool::new(false);
        let read = |size, max| read_bounded(&b"abcd"[..], size, max, &cancel, |_| {});
        assert_eq!(read(0, 4).unwrap(), b"abcd");
        assert_eq!(read(4, 4).unwrap(), b"abcd");
        assert!(read(0, 3).is_err());
        assert!(read(5, 5).is_err());
        assert!(read(3, 5).is_err());
    }

    #[test]
    fn stops_between_chunks_without_returning_partial_disk() {
        let cancel = AtomicBool::new(false);
        let data = vec![0u8; 100_000];
        let mut chunks = 0;
        let result = read_bounded(
            data.as_slice(),
            data.len(),
            data.len(),
            &cancel,
            |fraction| {
                assert!(fraction > 0. && fraction < 1.);
                chunks += 1;
                cancel.store(true, Ordering::Relaxed);
            },
        );
        assert!(result.is_err());
        assert_eq!(chunks, 1);
    }
}
