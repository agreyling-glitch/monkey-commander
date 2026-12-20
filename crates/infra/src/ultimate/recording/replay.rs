use super::{Format, Options, Packet, Picture, Playback, Recording, render};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(30);

enum Media {
    Pixels(Arc<[u8]>),
    Samples(Box<[[i16; 2]; 192]>),
}

#[derive(Default)]
struct History {
    entries: VecDeque<(Instant, Arc<Media>)>,
    frame_bytes: usize,
    bytes: usize,
    window: Option<Duration>,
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
        let window = self.window.unwrap_or(WINDOW);
        while self.entries.front().is_some_and(|(t, _)| {
            now.duration_since(*t) > window
                || self.bytes > 100 * 1024 * 1024 * (window.as_secs() as usize / 30)
        }) {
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
pub struct Replay(Arc<Mutex<History>>, Arc<Mutex<Option<Preview>>>);

struct Preview {
    clip: Arc<ReplayClip>,
    next: Option<usize>,
}

impl Preview {
    fn audio(&mut self) -> [[i16; 2]; 192] {
        if let Some(index) = &mut self.next {
            while let Some((_, media)) = self.clip.entries.get(*index) {
                *index += 1;
                if let Media::Samples(samples) = media.as_ref() {
                    return **samples;
                }
            }
        }
        [[0; 2]; 192]
    }
}

impl Replay {
    pub fn set_window(&self, seconds: u64) {
        let mut h = self.0.lock().unwrap();
        h.window = Some(Duration::from_secs(match seconds {
            60 | 180 => seconds,
            _ => 30,
        }));
        h.trim(Instant::now());
    }

    pub fn buffered_seconds(&self) -> f64 {
        let h = self.0.lock().unwrap();
        match (h.entries.front(), h.entries.back()) {
            (Some((a, _)), Some((b, _))) => b.duration_since(*a).as_secs_f64(),
            _ => 0.,
        }
    }

    pub fn go_live(&self) {
        *self.1.lock().unwrap() = None;
    }

    // Only replace speaker samples. Recording and the rolling history always get live PCM.
    pub fn preview(&self, clip: &Arc<ReplayClip>, frame: usize, playing: bool) {
        let mut preview = self.1.lock().unwrap();
        let index = clip.frames[frame];
        if playing
            && let Some(current) = preview.as_ref()
            && Arc::ptr_eq(&current.clip, clip)
            && let Some(next) = current.next
            && let Some((time, _)) = clip.entries.get(next)
            && (*time)
                .max(clip.entries[index].0)
                .duration_since((*time).min(clip.entries[index].0))
                < Duration::from_millis(90)
        {
            return;
        }
        *preview = Some(Preview {
            clip: clip.clone(),
            next: playing.then_some(index),
        });
    }

    fn push(&self, media: Media) {
        let mut history = self.0.lock().unwrap();
        history.push(Instant::now(), media);
    }

    pub(in crate::ultimate) fn video(&self, packed: Arc<[u8]>) {
        self.push(Media::Pixels(packed));
    }
    pub(in crate::ultimate) fn audio(&self, samples: &[[i16; 2]; 192]) -> Option<[[i16; 2]; 192]> {
        self.push(Media::Samples(Box::new(*samples)));
        self.1.lock().unwrap().as_mut().map(Preview::audio)
    }

    pub fn snapshot(&self) -> Result<ReplayClip, String> {
        self.copy_window(Some(WINDOW))
    }

    pub fn timeline(&self) -> Result<ReplayClip, String> {
        self.copy_window(None)
    }

    fn copy_window(&self, limit: Option<Duration>) -> Result<ReplayClip, String> {
        let mut history = self.0.lock().unwrap();
        history.trim(Instant::now());
        let now = Instant::now();
        let first = limit.map_or(0, |duration| {
            history
                .entries
                .partition_point(|(t, _)| now.duration_since(*t) > duration)
        });
        let entries = history.entries.range(first..).cloned().collect();
        drop(history);
        ReplayClip::new(entries)
    }
}

type Entry = (Instant, Arc<Media>);

/// A copy of the controls at the instant the user starts an export.
#[derive(Clone, Copy, Default)]
pub struct ReplayExport {
    pub options: Options,
    pub picture: Picture,
    pub playback: Playback,
    pub lossless: bool,
}

pub struct ReplayClip {
    entries: VecDeque<Entry>,
    frames: Vec<usize>,
}

impl ReplayClip {
    fn new(entries: VecDeque<Entry>) -> Result<Self, String> {
        let frames: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, (_, media))| matches!(media.as_ref(), Media::Pixels(_)).then_some(i))
            .collect();
        if frames.is_empty() || frames.len() == entries.len() {
            return Err("Waiting for replay picture and sound".into());
        }
        Ok(Self { entries, frames })
    }

    pub fn last(&self) -> usize {
        self.frames.len() - 1
    }

    pub fn seconds(&self, frame: usize) -> f64 {
        self.entries[self.frames[frame]]
            .0
            .duration_since(self.entries[self.frames[0]].0)
            .as_secs_f64()
    }

    pub fn frame_at(&self, seconds: f64) -> usize {
        let start = self.entries[self.frames[0]].0;
        self.frames
            .partition_point(|&i| self.entries[i].0.duration_since(start).as_secs_f64() <= seconds)
            .saturating_sub(1)
    }

    fn packed(&self, frame: usize) -> &[u8] {
        match self.entries[self.frames[frame]].1.as_ref() {
            Media::Pixels(p) => p,
            _ => unreachable!("frame index contains video only"),
        }
    }

    pub fn image(&self, frame: usize) -> super::super::video::VideoFrame {
        super::super::video::unpack(self.packed(frame))
    }

    pub fn preview_pixels<T: Copy>(&self, frame: usize, palette: &[T; 16]) -> ([usize; 2], Vec<T>) {
        let packed = self.packed(frame);
        let mut pixels = Vec::with_capacity(packed.len() * 2);
        for &pair in packed {
            pixels.push(palette[(pair & 15) as usize]);
            pixels.push(palette[(pair >> 4) as usize]);
        }
        ([384, packed.len() * 2 / 384], pixels)
    }

    pub fn selection(&self, first: usize, last: usize) -> Result<Self, String> {
        if first > last || last > self.last() {
            return Err("Invalid replay selection".into());
        }
        let end = self
            .frames
            .get(last + 1)
            .copied()
            .unwrap_or(self.entries.len());
        Self::new(
            self.entries
                .range(self.frames[first]..end)
                .cloned()
                .collect(),
        )
    }

    fn rendering(&self, export: ReplayExport) -> (Format, Picture) {
        let native = [384, self.packed(0).len() * 2 / 384];
        let picture = export.options.picture(export.picture);
        (
            Format::new(native, export.options.resolution, picture.hide_border),
            picture,
        )
    }

    pub fn save_gif(
        &self,
        path: &Path,
        export: ReplayExport,
        progress: impl Fn(u8) -> bool,
    ) -> Result<(), String> {
        use image::{
            Delay, Frame, RgbaImage,
            codecs::gif::{GifEncoder, Repeat},
        };
        use std::io::{BufWriter, Write};
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing folder")?)
            .map_err(|e| e.to_string())?;
        let mut writer = BufWriter::new(tmp.as_file_mut());
        {
            let mut encoder = GifEncoder::new_with_speed(&mut writer, 10);
            encoder
                .set_repeat(Repeat::Infinite)
                .map_err(|e| e.to_string())?;
            let (format, picture) = self.rendering(export);
            let [w, h] = format.output;
            let mut history = super::PhosphorHistory::default();
            let mut pixels = Vec::new();
            let end = self.seconds(self.last())
                + if self.packed(0).len() == 384 * 240 / 2 {
                    1. / 60.
                } else {
                    1. / 50.
                };
            // Sample at 12.5 fps, keeping GIF delays in whole centiseconds.
            let mut tick = 0u32;
            while (tick as f64) < end * 100. {
                let packed = self.packed(self.frame_at(tick as f64 / 100.));
                if !progress((tick as f64 / end).min(99.) as u8) {
                    return Err("Export cancelled".into());
                }
                render::render_frame::<false>(format, packed, picture, &mut pixels, &mut history)?;
                let rgba = pixels
                    .chunks_exact(3)
                    .flat_map(|p| [p[0], p[1], p[2], 255])
                    .collect();
                let image = RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("Invalid frame")?;
                let delay = ((end * 100.).round() as u32)
                    .saturating_sub(tick)
                    .clamp(1, 8);
                encoder
                    .encode_frame(Frame::from_parts(
                        image,
                        0,
                        0,
                        Delay::from_numer_denom_ms(delay * 10, 1),
                    ))
                    .map_err(|e| e.to_string())?;
                tick += 8;
            }
        }
        writer.flush().map_err(|e| e.to_string())?;
        drop(writer);
        if !progress(99) {
            return Err("Export cancelled".into());
        }
        tmp.persist_noclobber(path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn save(
        self,
        movie: &Path,
        export: ReplayExport,
        last_frame_png: bool,
        progress: impl Fn(u8) -> bool,
    ) -> Result<(), String> {
        use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
        let (format, picture) = self.rendering(export);
        let playback = export.options.playback(export.playback);
        let lossless = export.lossless;
        let poster = if last_frame_png { self.last() } else { 0 };
        let mut png = Vec::new();
        {
            let mut pixels = Vec::new();
            render::render_frame::<false>(
                format,
                self.packed(poster),
                picture,
                &mut pixels,
                &mut Default::default(),
            )?;
            PngEncoder::new_with_quality(
                &mut png,
                image::codecs::png::CompressionType::Fast,
                image::codecs::png::FilterType::Sub,
            )
            .write_image(
                &pixels,
                format.output[0] as u32,
                format.output[1] as u32,
                ExtendedColorType::Rgb8,
            )
            .map_err(|e| e.to_string())?;
        }
        let dir = tempfile::tempdir_in(movie.parent().ok_or("Missing capture folder")?)
            .map_err(|e| e.to_string())?;
        let staged = dir
            .path()
            .join(movie.file_name().ok_or("Missing recording name")?);
        let recording = Recording::start_at(
            &staged,
            format.native,
            Some(self.entries[0].0),
            lossless,
            export.options,
            picture,
        )?;
        let sender = recording
            .input
            .sender
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .clone();
        let total = self.entries.len();
        let mut cancelled = false;
        for (index, (time, media)) in self.entries.into_iter().enumerate() {
            if !progress((index * 99 / total) as u8) {
                cancelled = true;
                break;
            }
            let packet = match media.as_ref() {
                Media::Pixels(p) => Packet::Video(p.clone(), picture),
                Media::Samples(s) => Packet::Audio(**s, playback),
            };
            if sender.send((time, packet)).is_err() {
                break;
            }
        }
        drop(sender);
        let result = recording.finish();
        if cancelled || !progress(99) {
            return Err("Export cancelled".into());
        }
        result?;
        let screenshot = movie.with_extension("png");
        crate::write_new_file(&screenshot, &png).map_err(|e| e.to_string())?;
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
            if lossless {
                let _ = std::fs::remove_file(audio);
            }
            return Err(error.to_string());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_seeks_trims_and_previews_without_changing_live_audio() {
        let replay = Replay::default();
        replay.set_window(180);
        let now = Instant::now();
        let mut history = replay.0.lock().unwrap();
        for (age, colour) in [
            (70000, 1),
            (35000, 2),
            (1000, 3),
            (960, 4),
            (920, 5),
            (880, 6),
        ] {
            let t = now - Duration::from_millis(age);
            history.push(t, Media::Pixels(vec![colour; 384 * 240 / 2].into()));
            history.push(t, Media::Samples(Box::new([[colour as i16; 2]; 192])));
        }
        drop(history);
        assert!(replay.buffered_seconds() > 60.);
        let clip = Arc::new(replay.timeline().unwrap());
        assert_eq!(clip.last(), 5);
        assert_eq!(clip.frame_at(69.05), 3);
        assert_eq!(clip.image(3).height, 240);
        assert_eq!(replay.snapshot().unwrap().last(), 3);
        replay.set_window(60);
        assert_eq!(replay.timeline().unwrap().last(), 4);
        replay.set_window(30);
        assert_eq!(replay.timeline().unwrap().last(), 3);
        replay.preview(&clip, 3, false);
        let live = [[42, 24]; 192];
        assert_eq!(replay.audio(&live).unwrap(), [[0; 2]; 192]);
        replay.preview(&clip, 3, true);
        assert_eq!(replay.audio(&live).unwrap(), [[4; 2]; 192]);
        replay.go_live();
        assert_eq!(replay.audio(&live), None);
        let current = replay.snapshot().unwrap();
        assert!(
            matches!(current.entries.back().unwrap().1.as_ref(), Media::Samples(s) if **s == live)
        );
        assert!(clip.selection(4, 3).is_err());
        let cut = clip.selection(2, 4).unwrap();
        assert_eq!(cut.last(), 2);
        assert_eq!(cut.seconds(0), 0.);
        assert_eq!(cut.packed(0)[0], 3);
        assert_eq!(cut.packed(2)[0], 5);
        assert_eq!(cut.entries.len(), 6);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("range.gif");
        cut.save_gif(&file, ReplayExport::default(), |_| true)
            .unwrap();
        assert!(
            cut.save_gif(&file, ReplayExport::default(), |_| true)
                .is_err()
        );
        use image::AnimationDecoder;
        let gif = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(
            std::fs::File::open(file).unwrap(),
        ))
        .unwrap();
        let frames = gif.into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].buffer().dimensions(), (384, 240));
        assert_eq!(
            &frames[1].buffer().get_pixel(0, 0).0[..3],
            &super::super::super::video::PALETTE[5]
        );
    }

    #[test]
    fn replay_exports_same_raw_buffer_in_4k_and_native_and_preserves_wav() {
        use super::super::Resolution;
        let replay = Replay::default();
        let now = Instant::now() - Duration::from_secs(1);
        {
            let mut history = replay.0.lock().unwrap();
            for n in 0..25 {
                let time = now + Duration::from_millis(n * 4);
                if n % 5 == 0 {
                    history.push(time, Media::Pixels(vec![0x66; 384 * 240 / 2].into()));
                }
                history.push(time, Media::Samples(Box::new([[1234, -4567]; 192])));
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| {
            folder
                .path()
                .join(name)
                .with_extension(if cfg!(windows) { "mp4" } else { "mkv" })
        };
        let mut export = ReplayExport {
            options: Options {
                resolution: Resolution::Uhd,
                displayed: true,
                heard: true,
            },
            playback: Playback {
                muted: true,
                ..Default::default()
            },
            lossless: true,
            ..Default::default()
        };
        export.picture.hide_border = true;
        export.picture.palette[6] = [210, 100, 45];
        export.picture.crt = true;
        export.picture.scanlines = 50;
        let selected = replay.timeline().unwrap().selection(1, 3).unwrap();
        let movie = path("scaled");
        selected.save(&movie, export, false, |_| true).unwrap();
        #[cfg(windows)]
        {
            let bytes = std::fs::read(&movie).unwrap();
            assert!(bytes.windows(32).any(|e| &e[..4] == b"avc1"
                && e[28..30] == 3840u16.to_be_bytes()
                && e[30..32] == 2160u16.to_be_bytes()));
        }
        let png = image::open(movie.with_extension("png"))
            .unwrap()
            .into_rgb8();
        assert_eq!(png.dimensions(), (3840, 2160));
        assert_eq!(png.get_pixel(0, 1080).0, [0; 3]);
        assert!(png.get_pixel(1920, 1080)[0] > png.get_pixel(1920, 1080)[2]);
        let wav = std::fs::read(movie.with_extension("wav")).unwrap();
        assert_eq!(&wav[80..84], &[0xd2, 0x04, 0x29, 0xee]);
        assert_eq!(wav.len(), 80 + 15 * 192 * 4);

        export.options = Options::default();
        export.lossless = false;
        let raw = path("native");
        replay
            .snapshot()
            .unwrap()
            .save(&raw, export, true, |_| true)
            .unwrap();
        let original = image::open(raw.with_extension("png")).unwrap().into_rgb8();
        assert_eq!(original.dimensions(), (384, 240));
        assert_eq!(
            original.get_pixel(0, 0).0,
            super::super::super::video::PALETTE[6]
        );
        assert!(!raw.with_extension("wav").exists());
        assert_eq!(
            replay.snapshot().unwrap().packed(1),
            vec![0x66; 384 * 240 / 2]
        );

        export.options.displayed = true;
        let gif = folder.path().join("cropped.gif");
        replay
            .timeline()
            .unwrap()
            .save_gif(&gif, export, |_| true)
            .unwrap();
        assert_eq!(image::image_dimensions(gif).unwrap(), (320, 200));
        let cancelled = path("cancelled");
        assert!(
            replay
                .snapshot()
                .unwrap()
                .save(&cancelled, export, false, |pct| pct < 20)
                .is_err()
        );
        assert!(!cancelled.exists() && !cancelled.with_extension("png").exists());
    }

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
        replay.video(vec![0; 384 * 240 / 2].into());
        assert!(replay.snapshot().is_err());
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(if cfg!(windows) {
            "clip.mp4"
        } else {
            "clip.mkv"
        });
        let export = ReplayExport {
            lossless: true,
            ..Default::default()
        };
        let selection = clip.selection(7, 56).unwrap();
        let cut = path.with_file_name(if cfg!(windows) {
            "trimmed.mp4"
        } else {
            "trimmed.mkv"
        });
        selection.save(&cut, export, false, |_| true).unwrap();
        assert!(cut.metadata().unwrap().len() > 1024);
        // 50 inclusive PAL frames × 5 stereo packets per frame.
        assert_eq!(
            cut.with_extension("wav").metadata().unwrap().len(),
            80 + 50 * 5 * 192 * 4
        );
        clip.save(&path, export, true, |_| true).unwrap();

        assert!(path.metadata().unwrap().len() > 1024);
        assert_eq!(
            image::image_dimensions(path.with_extension("png")).unwrap(),
            (384, 272)
        );
        let wav = std::fs::read(path.with_extension("wav")).unwrap();
        assert!(
            wav[80..]
                .chunks_exact(4)
                .all(|frame| frame == [0xd2, 0x04, 0x2e, 0xfb])
        );
        assert!(wav.len() > 5_000_000);
        assert_eq!(folder.path().read_dir().unwrap().count(), 6);
    }
}
