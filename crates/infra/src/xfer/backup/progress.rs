//! A single bounded progress record shared by the preview/queue and the worker.
//! Paths are captured at the operation, never parsed from a translated error.
use super::*;
use std::{io::Read, sync::Mutex};

#[derive(Clone, Default)]
pub struct Monitor(Arc<Mutex<Activity>>);

#[derive(Clone, Default)]
pub struct Activity {
    pub phase: &'static str,
    pub path: String,
    pub files_done: usize,
    pub files_total: usize,
    pub file_fraction: f32,
    pub location: Option<(PathBuf, Option<String>)>,
}

impl Activity {
    pub fn fraction(&self) -> Option<f32> {
        (self.files_total > 0).then(|| {
            ((self.files_done as f32 + self.file_fraction) / self.files_total as f32).clamp(0., 1.)
        })
    }
}

impl Monitor {
    pub fn current(&self) -> Activity {
        self.0.lock().unwrap().clone()
    }
    pub(super) fn update(
        &self,
        phase: &'static str,
        path: &str,
        files_done: usize,
        files_total: usize,
        location: Option<(PathBuf, Option<String>)>,
    ) {
        *self.0.lock().unwrap() = Activity {
            phase,
            path: path.into(),
            files_done,
            files_total,
            location,
            file_fraction: 0.,
        };
    }
    pub(super) fn stream<R: Read>(&self, input: R, size: u64) -> impl Read + use<R> {
        Measured {
            input,
            monitor: self.clone(),
            size,
            read: 0,
        }
    }
}

impl Device {
    pub(super) fn source_step(&self, phase: &'static str, path: &str, done: usize, total: usize) {
        let location = path.rsplit_once('/').map(|(folder, name)| {
            let parent = if folder.is_empty() { "/" } else { folder };
            (self.site.path(parent), Some(name.to_owned()))
        });
        self.monitor.update(phase, path, done, total, location);
    }
    pub(super) fn pc_step(
        &self,
        phase: &'static str,
        file: &Entry,
        root: &Path,
        done: usize,
        total: usize,
    ) {
        self.monitor.update(
            phase,
            &file.path,
            done,
            total,
            Some((root.join("objects"), Some(file.hash.clone()))),
        );
    }
}

struct Measured<R> {
    input: R,
    monitor: Monitor,
    size: u64,
    read: u64,
}
impl<R: Read> Read for Measured<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.input.read(buf)?;
        self.read = self.read.saturating_add(count as u64);
        if count > 0 && self.size > 0 {
            self.monitor.0.lock().unwrap().file_fraction =
                (self.read as f64 / self.size as f64).min(1.) as f32;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_count_is_indeterminate_then_reflects_bytes_within_files() {
        let progress = Monitor::default();
        assert_eq!(progress.current().fraction(), None);
        progress.update("Reading", "/SD/save.prg", 1, 4, None);
        let mut reader = progress.stream(&b"data"[..], 4);
        let mut half = [0; 2];
        reader.read_exact(&mut half).unwrap();
        assert_eq!(half, *b"da");
        assert_eq!(progress.current().fraction(), Some(0.375));
        reader.read_exact(&mut half).unwrap();
        assert_eq!(progress.current().fraction(), Some(0.5));
        progress.update("Finishing", "", 0, 0, None);
        assert_eq!(progress.current().fraction(), None);
    }
}
