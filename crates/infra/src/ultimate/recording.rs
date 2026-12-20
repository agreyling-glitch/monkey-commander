use super::audio::Playback;
mod render;
mod signal;
pub use signal::{Signal, PhosphorHistory};
mod spool;
pub use render::{Crt, Mask, Picture, Resolution, pixel_aspect, visible_area};
use render::Format;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Options {
    pub resolution: Resolution,
    pub displayed: bool,
    pub heard: bool,
}
impl Options {
    fn picture(self, current: Picture) -> Picture {
        if self.displayed { current } else { Picture::default() }
    }

    fn playback(self, current: Playback) -> Playback {
        if self.heard { current } else { Playback::default() }
    }
}

#[cfg(not(windows))]
use image::codecs::jpeg::JpegEncoder;
#[cfg(not(windows))]
use std::fs::File;
#[cfg(not(windows))]
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;

mod replay;
mod wav;
pub use replay::{Replay, ReplayClip, ReplayExport};

enum Packet {
    Video(Arc<[u8]>, Picture),
    Audio([[i16; 2]; 192], Playback),
}

type Sender = mpsc::SyncSender<(Instant, Packet)>;

#[derive(Clone)]
pub(super) struct Input {
    sender: Arc<Mutex<Option<Sender>>>,
    picture: Arc<Mutex<Picture>>,
    options: Options,
}

impl Input {
    fn send(&self, packet: impl FnOnce() -> Packet) {
        let mut input = self.sender.lock().unwrap();
        if let Some(tx) = input.as_ref()
            && tx.try_send((Instant::now(), packet())).is_err()
        {
            // Disconnect both producers. The worker can still finish queued blocks.
            input.take();
        }
    }

    pub(super) fn video(&self, packed: Arc<[u8]>) {
        self.send(|| Packet::Video(packed, *self.picture.lock().unwrap()));
    }

    pub(super) fn audio(&self, samples: &[[i16; 2]; 192], playback: Playback) {
        self.send(|| Packet::Audio(*samples, self.options.playback(playback)));
    }
}

pub struct Recording {
    pub(super) input: Input,
    stopped: bool,
    progress: Option<Arc<std::sync::atomic::AtomicU8>>,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl Recording {
    pub(super) fn start(path: &Path, size: [usize; 2], lossless: bool, options: Options, picture: Picture) -> Result<Self, String> {
        Self::start_at(path, size, None, lossless, options, picture)
    }

    fn start_at(path: &Path, size: [usize; 2], replay_start: Option<Instant>, lossless: bool, options: Options, picture: Picture) -> Result<Self, String> {
        let start = replay_start.unwrap_or_else(Instant::now);
        let picture = options.picture(picture);
        let format = Format::new(size, options.resolution, picture.hide_border);
        // Replay already owns the packed frames and uses a blocking sender. Only
        // live producers need a disk spool to avoid dropping frames during scaling.
        let spool = if format.scaled && replay_start.is_none() {
            let file = tempfile::tempfile_in(path.parent().ok_or("Missing recording folder")?).map_err(|e| e.to_string())?;
            Some(spool::Buffer { file, progress: Default::default() })
        } else { None };
        let progress = spool.as_ref().map(|buffer| buffer.progress.clone());
        let rate = if size[1] == 240 {
            super::playback::NTSC_RATE
        } else {
            super::playback::PAL_RATE
        };
        let mut wav = lossless.then(|| wav::StereoWav::new(path, rate)).transpose().map_err(|e| e.to_string())?;
        #[cfg(not(windows))]
        let file = File::create_new(path).map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::sync_channel::<(Instant, Packet)>(if replay_start.is_some() { 2 } else { 96 });
        #[cfg(windows)]
        let path = path.to_owned();
        #[cfg(windows)]
        let (ready, setup) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("ultimate-recording".into())
            .spawn(move || {
                #[cfg(windows)]
                {
                    mp4::record(&path, format, rate, start, rx, ready, &mut wav, spool)?;
                }
                #[cfg(not(windows))]
                {
                    let mut out = BufWriter::new(file);
                    header(&mut out, format.output, rate).map_err(|e| e.to_string())?;
                    let mut payload = Vec::new();
                    let mut audio_end = Duration::ZERO;
                    let mut history = PhosphorHistory::default();
                    let mut pixels = Vec::new();
                    for item in spool::packets(rx, spool, start, format.native)? {
                        let (time, packet) = item?;
                        let elapsed = time.duration_since(start);
                        payload.clear();
                        let (track, timestamp) = match packet {
                            Packet::Video(frame, picture) => {
                                render::render_frame::<false>(format, &frame, picture, &mut pixels, &mut history)?;
                                JpegEncoder::new_with_quality(&mut payload, 90)
                                    .encode(
                                        &pixels,
                                        format.output[0] as u32,
                                        format.output[1] as u32,
                                        image::ExtendedColorType::Rgb8,
                                    )
                                    .map_err(|e| e.to_string())?;
                                (1, elapsed)
                            }
                            Packet::Audio(mut samples, playback) => {
                                if let Some(wav) = &mut wav { wav.push(&samples).map_err(|e| e.to_string())?; }
                                playback.process(&mut samples);
                                let duration =
                                    Duration::from_secs_f64(samples.len() as f64 / f64::from(rate));
                                let arrival = elapsed.saturating_sub(duration);
                                if audio_end.abs_diff(arrival) > Duration::from_millis(20)
                                    || audio_end.is_zero()
                                {
                                    audio_end = arrival.max(audio_end);
                                }
                                let timestamp = audio_end;
                                audio_end += duration;
                                for sample in samples.into_iter().flatten() {
                                    payload.extend(sample.to_le_bytes());
                                }
                                (2, timestamp)
                            }
                        };
                        block(&mut out, track, timestamp.as_millis() as u64, &payload)
                            .map_err(|e| e.to_string())?;
                    }
                    out.flush().map_err(|e| e.to_string())?;
                }
                if let Some(wav) = wav { wav.finish().map_err(|e| e.to_string())?; }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        #[cfg(windows)]
        setup
            .recv()
            .map_err(|_| "Recording worker stopped during setup")??;
        Ok(Self {
            stopped: false,
            progress,
            input: Input { sender: Arc::new(Mutex::new(Some(tx))), picture: Arc::new(Mutex::new(picture)), options },
            worker: Some(worker),
        })
    }

    pub fn set_picture(&self, picture: Picture) {
        if self.input.options.displayed { *self.input.picture.lock().unwrap() = picture; }
    }

    pub fn ended(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
            || self.input.sender.lock().unwrap().is_none()
    }

    pub fn stop(&mut self) {
        if self.input.sender.lock().unwrap().take().is_some() { self.stopped = true; }
    }

    pub fn progress(&self) -> Option<u8> {
        self.progress.as_ref().map(|p| p.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub fn finalized(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn finish(mut self) -> Result<(), String> {
        self.stop();
        let overflow = !self.stopped;
        self.worker
            .take()
            .unwrap()
            .join()
            .map_err(|_| "Recording worker stopped")??;
        if overflow {
            Err("Recording stopped because the encoder could not keep up".into())
        } else {
            Ok(())
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.input.sender.lock().unwrap().take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(not(windows))]
use std::time::Duration;
#[cfg(windows)]
mod mp4;

// Streaming Matroska. Each independently sized cluster contains one keyframe
// or PCM block, so a completed cluster is playable immediately.
#[cfg(not(windows))]
fn element(out: &mut impl Write, id: u32, bytes: &[u8]) -> io::Result<()> {
    let id_bytes = id.to_be_bytes();
    out.write_all(&id_bytes[(id.leading_zeros() / 8) as usize..])?;
    let len = bytes.len() as u64;
    let width = (1..=8).find(|w| len < (1u64 << (7 * w)) - 1).unwrap();
    let size = (len | (1u64 << (7 * width))).to_be_bytes();
    out.write_all(&size[8 - width..])?;
    out.write_all(bytes)
}

#[cfg(not(windows))]
fn uint(out: &mut Vec<u8>, id: u32, value: u64) -> io::Result<()> {
    element(
        out,
        id,
        &value.to_be_bytes()[((value.leading_zeros() / 8) as usize).min(7)..],
    )
}

#[cfg(not(windows))]
fn header(out: &mut impl Write, size: [usize; 2], rate: u32) -> io::Result<()> {
    let mut ebml = Vec::new();
    for (id, val) in [
        (0x4286, 1),
        (0x42f7, 1),
        (0x42f2, 4),
        (0x42f3, 8),
        (0x4287, 4),
        (0x4285, 2),
    ] {
        uint(&mut ebml, id, val)?;
    }
    element(&mut ebml, 0x4282, b"matroska")?;
    element(out, 0x1a45dfa3, &ebml)?;
    out.write_all(&[0x18, 0x53, 0x80, 0x67, 0xff])?;
    let mut info = Vec::new();
    uint(&mut info, 0x2ad7b1, 1_000_000)?;
    for id in [0x4d80, 0x5741] {
        element(&mut info, id, b"Monkey Commander")?;
    }
    element(out, 0x1549a966, &info)?;
    let mut tracks = Vec::new();
    for (number, codec) in [(1, b"V_MJPEG".as_slice()), (2, b"A_PCM/INT/LIT".as_slice())] {
        let mut track = Vec::new();
        for id in [0xd7, 0x73c5, 0x83] {
            uint(&mut track, id, number)?;
        }
        element(&mut track, 0x86, codec)?;
        let mut settings = Vec::new();
        if number == 1 {
            uint(&mut settings, 0xb0, size[0] as u64)?;
            uint(&mut settings, 0xba, size[1] as u64)?;
            element(&mut track, 0xe0, &settings)?;
        } else {
            element(&mut settings, 0xb5, &f64::from(rate).to_be_bytes())?;
            uint(&mut settings, 0x9f, 2)?;
            uint(&mut settings, 0x6264, 16)?;
            element(&mut track, 0xe1, &settings)?;
        }
        element(&mut tracks, 0xae, &track)?;
    }
    element(out, 0x1654ae6b, &tracks)
}

#[cfg(not(windows))]
fn block(out: &mut impl Write, track: u8, time: u64, data: &[u8]) -> io::Result<()> {
    let mut cluster = Vec::new();
    uint(&mut cluster, 0xe7, time)?;
    let mut packet = vec![0x80 | track, 0, 0, 0x80];
    packet.extend_from_slice(data);
    element(&mut cluster, 0xa3, &packet)?;
    element(out, 0x1f43b675, &cluster)
}

#[cfg(test)]
mod capture_tests {
    use super::*;

    #[test]
    fn audio_source_is_independent_of_video_and_preserves_raw_samples() {
        for heard in [true, false] {
            let (tx, rx) = mpsc::sync_channel(1);
            let input = Input {
                sender: Arc::new(Mutex::new(Some(tx))),
                picture: Default::default(),
                options: Options { heard, displayed: !heard, ..Default::default() },
            };
            let mut playback = Playback { swap: true, volume: 50, balance: -100, ..Default::default() };
            for muted in [true,false] {
                playback.muted = muted;
                input.audio(&[[100,200];192],playback);
                let (_,Packet::Audio(mut samples, settings)) = rx.recv().unwrap() else {panic!()};
                assert_eq!(samples[0], [100,200]);
                settings.process(&mut samples);
                let expected = if !heard { [100,200] } else if muted { [0,0] } else { [100,0] };
                assert_eq!(samples[0],expected);
            }
        }
    }

    #[test]
    fn encode_each_scaled_resolution_with_original_wav() {
        for resolution in Resolution::ALL {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(if cfg!(windows) { "movie.mp4" } else { "movie.mkv" });
            let options = Options { resolution, displayed: true, heard: true };
            let picture = Picture { hide_border: true, scanlines: 40, crt: true, sharp: true, ..Default::default() };
            let mut rec = Recording::start(&path, [384,240], true, options, picture)
                .unwrap_or_else(|e| panic!("{resolution:?}: {e}"));
            rec.input.video(vec![0x62; 384*240/2].into());
            for _ in 0..8 {
                rec.input.audio(&[[1234,-4567];192], Playback { muted:true, ..Default::default() });
            }
            rec.stop();
            rec.finish().unwrap_or_else(|e| panic!("{resolution:?}: {e}"));
            assert!(path.metadata().unwrap().len() > 1000);
            #[cfg(windows)]
            {
                let mp4 = std::fs::read(&path).unwrap();
                let [w,h] = resolution.size().unwrap_or([320,200]);
                assert!(mp4.windows(32).any(|entry| &entry[..4] == b"avc1"
                    && entry[28..30] == (w as u16).to_be_bytes()
                    && entry[30..32] == (h as u16).to_be_bytes()), "{resolution:?}");
            }
            let wav = std::fs::read(path.with_extension("wav")).unwrap();
            assert_eq!(&wav[80..82], &1234i16.to_le_bytes());
            assert_eq!(&wav[82..84], &(-4567i16).to_le_bytes());
        }
    }
}
