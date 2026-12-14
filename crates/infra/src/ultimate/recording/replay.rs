use super::{Packet, Recording};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(30);

enum Media {
    Pixels(Box<[u8]>),
    Samples(Box<[[i16; 2]; 192]>),
}

#[derive(Default)]
struct History {
    entries: VecDeque<(Instant, Arc<Media>)>,
    frame_bytes: usize,
    bytes: usize,
}

impl Media {
    fn bytes(&self) -> usize {
        match self {
            Self::Pixels(p) => p.len(),
            Self::Samples(s) => std::mem::size_of_val(s.as_ref()),
        }
    }
}

impl History {
    fn trim(&mut self, now: Instant) {
        while self
            .entries
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > WINDOW || self.bytes > 100 * 1024 * 1024)
        {
            self.bytes -= self.entries.pop_front().unwrap().1.bytes();
        }
    }

    fn push(&mut self, now: Instant, media: Media) {
        if let Media::Pixels(p) = &media {
            if p.len() != self.frame_bytes {
                self.entries.clear();
                self.bytes = 0;
                self.frame_bytes = p.len();
            }
        }
        self.bytes += media.bytes();
        self.entries.push_back((now, Arc::new(media)));
        self.trim(now);
    }
}

#[derive(Clone, Default)]
pub struct Replay(Arc<Mutex<History>>);

impl Replay {
    fn push(&self, media: Media) {
        let mut history = self.0.lock().unwrap();
        history.push(Instant::now(), media);
    }

    pub(in crate::ultimate) fn video(&self, packed: &[u8]) {
        self.push(Media::Pixels(packed.into()));
    }
    pub(in crate::ultimate) fn audio(&self, samples: &[[i16; 2]; 192]) {
        self.push(Media::Samples(Box::new(*samples)));
    }

    pub fn snapshot(&self) -> Result<ReplayClip, String> {
        let mut history = self.0.lock().unwrap();
        history.trim(Instant::now());
        if !history
            .entries
            .iter()
            .any(|(_, m)| matches!(**m, Media::Pixels(_)))
            || !history
                .entries
                .iter()
                .any(|(_, m)| matches!(**m, Media::Samples(_)))
        {
            return Err("Waiting for replay picture and sound".into());
        }
        Ok(ReplayClip {
            entries: history.entries.clone(),
        })
    }
}

pub struct ReplayClip {
    entries: VecDeque<(Instant, Arc<Media>)>,
}

impl ReplayClip {
    pub fn save(self, movie: &Path, png: &[u8], lossless: bool) -> Result<(), String> {
        let dir = tempfile::tempdir_in(movie.parent().ok_or("Missing capture folder")?)
            .map_err(|e| e.to_string())?;
        let staged = dir
            .path()
            .join(movie.file_name().ok_or("Missing recording name")?);
        let size = self
            .entries
            .iter()
            .find_map(|(_, m)| match m.as_ref() {
                Media::Pixels(p) => Some([384, p.len() * 2 / 384]),
                _ => None,
            })
            .ok_or("Replay contains no frames")?;
        let recording = Recording::start_at(&staged, size, self.entries[0].0, lossless, Default::default(), Default::default())?;
        let sender = recording.input.sender.lock().unwrap().as_ref().unwrap().clone();
        for (time, media) in self.entries {
            let packet = match media.as_ref() {
                Media::Pixels(p) => Packet::Video(p.to_vec(), Default::default()),
                Media::Samples(s) => Packet::Audio(**s, Default::default()),
            };
            if sender.send((time, packet)).is_err() {
                break;
            }
        }
        drop(sender);
        recording.finish()?;
        let screenshot = movie.with_extension("png");
        crate::write_new_file(&screenshot, png).map_err(|e| e.to_string())?;
        let publish = |source, target: &Path| -> std::io::Result<()> {
            tempfile::TempPath::try_from_path(source)?.persist_noclobber(target)?;
            Ok(())
        };
        let audio = movie.with_extension("wav");
        if lossless && let Err(error) = publish(staged.with_extension("wav"), &audio) {
            let _ = std::fs::remove_file(screenshot);
            return Err(error.to_string());
        }
        if let Err(error) = publish(staged, movie) {
            let _ = std::fs::remove_file(screenshot);
            if lossless { let _ = std::fs::remove_file(audio); }
            return Err(error.to_string());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_discards_old_packets_and_keeps_buffering_after_save() {
        let replay = Replay::default();
        assert!(replay.snapshot().is_err());
        let start = Instant::now() - Duration::from_secs(31);
        let mut history = replay.0.lock().unwrap();
        // Synthetic PAL stream. A changing first pixel identifies the retained frames.
        for tick in 0..7750 {
            let time = start + Duration::from_millis(tick * 4);
            if tick % 5 == 0 {
                let mut pixels = vec![0x66; 384 * 272 / 2];
                pixels[0] = tick as u8;
                history.push(time, Media::Pixels(pixels.into()));
            }
            history.push(time, Media::Samples(Box::new([[1234, -1234]; 192])));
        }
        drop(history);
        let clip = replay.snapshot().unwrap();
        assert!(clip.entries.front().unwrap().0 > start);
        assert!(
            clip.entries
                .back()
                .unwrap()
                .0
                .duration_since(clip.entries.front().unwrap().0)
                <= WINDOW
        );
        replay.video(&vec![0; 384 * 240 / 2]);
        assert!(replay.snapshot().is_err());
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(if cfg!(windows) {
            "clip.mp4"
        } else {
            "clip.mkv"
        });
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(1280, 960)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        clip.save(&path, png.get_ref(), true).unwrap();

        assert!(path.metadata().unwrap().len() > 1024);
        assert_eq!(
            std::fs::read(path.with_extension("png")).unwrap(),
            png.into_inner()
        );
        let wav = std::fs::read(path.with_extension("wav")).unwrap();
        assert!(wav[80..].chunks_exact(4).all(|frame| frame == [0xd2,0x04,0x2e,0xfb]));
        assert!(wav.len() > 5_000_000);
        assert_eq!(folder.path().read_dir().unwrap().count(), 3);
    }
}
