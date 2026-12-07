use super::video::VideoFrame;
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
pub use replay::{Replay, ReplayClip};

enum Packet {
    Video(VideoFrame),
    Audio([[i16; 2]; 192]),
}

type Sender = mpsc::SyncSender<(Instant, Packet)>;

#[derive(Clone)]
pub(super) struct Input(Arc<Mutex<Option<Sender>>>);

impl Input {
    fn send(&self, packet: impl FnOnce() -> Packet) {
        let mut input = self.0.lock().unwrap();
        if let Some(tx) = input.as_ref()
            && tx.try_send((Instant::now(), packet())).is_err()
        {
            // Disconnect both producers. The worker can still finish queued blocks.
            input.take();
        }
    }

    pub(super) fn video(&self, frame: &VideoFrame) {
        self.send(|| Packet::Video(frame.clone()));
    }

    pub(super) fn audio(&self, samples: &[[i16; 2]; 192]) {
        self.send(|| Packet::Audio(*samples));
    }
}

pub struct Recording {
    pub(super) input: Input,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl Recording {
    pub(super) fn start(path: &Path, size: [usize; 2], lossless: bool) -> Result<Self, String> {
        Self::start_at(path, size, Instant::now(), lossless)
    }

    fn start_at(path: &Path, size: [usize; 2], start: Instant, lossless: bool) -> Result<Self, String> {
        let rate = if size[1] == 240 {
            super::playback::NTSC_RATE
        } else {
            super::playback::PAL_RATE
        };
        let mut wav = lossless.then(|| wav::StereoWav::new(path, rate)).transpose().map_err(|e| e.to_string())?;
        #[cfg(not(windows))]
        let file = File::create_new(path).map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::sync_channel::<(Instant, Packet)>(96);
        #[cfg(windows)]
        let path = path.to_owned();
        #[cfg(windows)]
        let (ready, setup) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("ultimate-recording".into())
            .spawn(move || {
                #[cfg(windows)]
                {
                    mp4::record(&path, size, rate, start, rx, ready, &mut wav)?;
                }
                #[cfg(not(windows))]
                {
                    let mut out = BufWriter::new(file);
                    header(&mut out, size, rate).map_err(|e| e.to_string())?;
                    let mut payload = Vec::new();
                    let mut audio_end = Duration::ZERO;
                    for (time, packet) in rx {
                        let elapsed = time.duration_since(start);
                        payload.clear();
                        let (track, timestamp) = match packet {
                            Packet::Video(frame) => {
                                if [frame.width, frame.height] != size {
                                    return Err("Video standard changed during recording".into());
                                }
                                JpegEncoder::new_with_quality(&mut payload, 90)
                                    .encode(
                                        &frame.rgb,
                                        frame.width as u32,
                                        frame.height as u32,
                                        image::ExtendedColorType::Rgb8,
                                    )
                                    .map_err(|e| e.to_string())?;
                                (1, elapsed)
                            }
                            Packet::Audio(samples) => {
                                if let Some(wav) = &mut wav { wav.push(&samples).map_err(|e| e.to_string())?; }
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
            input: Input(Arc::new(Mutex::new(Some(tx)))),
            worker: Some(worker),
        })
    }

    pub fn ended(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
            || self.input.0.lock().unwrap().is_none()
    }

    pub fn finish(mut self) -> Result<(), String> {
        let overflow = self.input.0.lock().unwrap().take().is_none();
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
        self.input.0.lock().unwrap().take();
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
