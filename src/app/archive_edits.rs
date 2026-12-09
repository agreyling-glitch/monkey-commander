use super::{Modal, MonkeyCommanderApp, egui, xfer};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime},
};

enum Event {
    Opened(String),
    Changed(String),
    Failed(String),
}

pub(super) struct Watch {
    pub copy: PathBuf,
    member: PathBuf,
    pub original: String,
    pending: Option<String>,
    pub saving: bool,
    rx: mpsc::Receiver<Event>,
    stop: Arc<AtomicBool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn stamp(path: &Path) -> io::Result<(SystemTime, u64)> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((meta.modified()?, meta.len()))
}

impl Watch {
    pub fn open(
        member: PathBuf,
        copy: PathBuf,
        ctx: egui::Context,
        editor: Option<String>,
    ) -> Self {
        Self::with_opener(member, copy, ctx, move |source, copy| {
            xfer::open_downloaded_with(source, copy, |path| match editor.as_deref() {
                Some(command) => super::fsops::open_in_editor(command, path),
                None => super::fsops::open_external(path),
            })
        })
    }

    fn with_opener(
        member: PathBuf,
        copy: PathBuf,
        ctx: egui::Context,
        open: impl FnOnce(&Path, &Path) -> io::Result<()> + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let watch = Self {
            member: member.clone(),
            copy: copy.clone(),
            original: String::new(),
            pending: None,
            saving: false,
            rx,
            stop: stop.clone(),
        };
        std::thread::spawn(move || {
            let send = |event| {
                let _ = tx.send(event);
                ctx.request_repaint();
            };
            let start = || -> io::Result<_> {
                let before = stamp(&copy)?;
                let digest = xfer::sha256(&copy, &stop)?;
                open(&member, &copy)?;
                Ok((before, digest))
            };
            let (mut observed, mut digest) = match start() {
                Ok(pair) => pair,
                Err(e) => {
                    send(Event::Failed(e.to_string()));
                    return;
                }
            };
            send(Event::Opened(digest.clone()));
            let mut candidate = None;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(750));
                let Ok(now) = stamp(&copy) else {
                    candidate = None;
                    continue;
                };
                if now == observed {
                    candidate = None;
                    continue;
                }
                if candidate != Some(now) {
                    candidate = Some(now);
                    continue;
                }
                let Ok(current) = xfer::sha256(&copy, &stop) else {
                    continue;
                };
                if stamp(&copy).ok() != Some(now) {
                    continue;
                }
                observed = now;
                if current != digest {
                    digest = current;
                    send(Event::Changed(digest.clone()));
                }
            }
        });
        watch
    }
}

impl MonkeyCommanderApp {
    pub(super) fn poll_archive_edits(&mut self) {
        let mut failure = None;
        self.archive_edits.retain_mut(|watch| {
            for event in watch.rx.try_iter() {
                match event {
                    Event::Opened(hash) => watch.original = hash,
                    Event::Changed(hash) => watch.pending = Some(hash),
                    Event::Failed(message) => {
                        failure = Some(message);
                        return false;
                    }
                }
            }
            true
        });
        if let Some(message) = failure {
            self.toast(message, true);
        }
        if !self.idle() {
            return;
        }
        for watch in &mut self.archive_edits {
            if watch.saving {
                continue;
            }
            if let Some(edited) = watch.pending.take()
                && edited != watch.original
            {
                self.modal = Modal::SaveArchiveEdit {
                    member: watch.member.clone(),
                    copy: watch.copy.clone(),
                    original: watch.original.clone(),
                    edited,
                };
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_saved_copy_before_prompting() {
        let copy = xfer::prepare_open_copy(&std::env::temp_dir(), "watch.txt").unwrap();
        fs::write(&copy, b"original").unwrap();
        let watch = Watch::with_opener(
            "test.7z/watch.txt".into(),
            copy.clone(),
            Default::default(),
            |_, _| Ok(()),
        );
        let wait = Duration::from_secs(8);
        assert!(matches!(watch.rx.recv_timeout(wait), Ok(Event::Opened(_))));
        fs::write(&copy, b"saved externally").unwrap();
        let expected = xfer::sha256(&copy, &watch.stop).unwrap();
        assert!(
            matches!(watch.rx.recv_timeout(wait), Ok(Event::Changed(hash)) if hash == expected)
        );
        drop(watch);
        fs::remove_file(&copy).unwrap();
        fs::remove_dir(copy.parent().unwrap()).unwrap();
    }
}
