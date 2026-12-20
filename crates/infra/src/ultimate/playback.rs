//! Native stereo playout on the system's default output device.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Stereo = [i16; 2];
// The Ultimate's audio clock follows its video standard.
// https://1541u-documentation.readthedocs.io/en/latest/data_streams.html
pub(super) const PAL_RATE: u32 = 47_983;
pub(super) const NTSC_RATE: u32 = 47_940;
use super::live::LatencyProfile;
const MAX_FRAMES: usize = 8192;

#[derive(Clone)]
pub(super) struct BufferControl {
    pub buffered_us: Arc<AtomicU32>,
    target: Arc<AtomicU32>,
}

impl Default for BufferControl {
    fn default() -> Self {
        Self {
            buffered_us: Default::default(),
            target: Arc::new(AtomicU32::new(LatencyProfile::Quality.buffer_frames() as u32)),
        }
    }
}

impl BufferControl {
    pub fn set_profile(&self, profile: LatencyProfile) {
        self.target.store(profile.buffer_frames() as u32, Ordering::Relaxed);
    }
}

struct Shared {
    incoming: Mutex<VecDeque<Stereo>>,
    // Odd generations are muted. Changing generation also invalidates buffered audio.
    mute_generation: AtomicU32,
    source_rate: AtomicU32,
    callback_count: AtomicU32,
    buffer: BufferControl,
    error: Mutex<Option<String>>,
}

pub(super) struct AudioOutput {
    _stream: Stream,
    shared: Arc<Shared>,
    last_callback: (u32, Instant),
}

impl AudioOutput {
    pub(super) fn open() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("No default audio output device is available.")?;
        let default = device
            .default_output_config()
            .map_err(|e| format!("Cannot read the default audio output format: {e}"))?;
        let config = default.config();
        if config.channels == 0 || config.sample_rate == 0 {
            return Err("The audio output device reported an invalid format.".into());
        }
        let shared = Arc::new(Shared {
            incoming: Mutex::new(VecDeque::with_capacity(MAX_FRAMES)),
            mute_generation: AtomicU32::new(0),
            source_rate: AtomicU32::new(PAL_RATE),
            callback_count: AtomicU32::new(0),
            buffer: Default::default(),
            error: Mutex::new(None),
        });
        let stream = match default.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, &config, &shared),
            SampleFormat::F64 => build::<f64>(&device, &config, &shared),
            SampleFormat::I16 => build::<i16>(&device, &config, &shared),
            SampleFormat::I24 => build::<cpal::I24>(&device, &config, &shared),
            SampleFormat::I32 => build::<i32>(&device, &config, &shared),
            SampleFormat::I64 => build::<i64>(&device, &config, &shared),
            SampleFormat::I8 => build::<i8>(&device, &config, &shared),
            SampleFormat::U8 => build::<u8>(&device, &config, &shared),
            SampleFormat::U16 => build::<u16>(&device, &config, &shared),
            SampleFormat::U24 => build::<cpal::U24>(&device, &config, &shared),
            SampleFormat::U32 => build::<u32>(&device, &config, &shared),
            SampleFormat::U64 => build::<u64>(&device, &config, &shared),
            format => return Err(format!("Unsupported audio output sample format: {format}.")),
        }
        .map_err(|e| format!("Cannot open the audio output device: {e}"))?;
        stream
            .play()
            .map_err(|e| format!("Cannot start audio playback: {e}"))?;
        Ok(Self {
            _stream: stream,
            shared,
            last_callback: (0, Instant::now()),
        })
    }

    pub(super) fn buffer_control(&self) -> BufferControl {
        self.shared.buffer.clone()
    }

    pub(super) fn check_error(&mut self) -> Result<(), String> {
        // A disconnected output can stop asking for samples without reporting an error.
        let count = self.shared.callback_count.load(Ordering::Relaxed);
        if count != self.last_callback.0 {
            self.last_callback = (count, Instant::now());
        } else if self.last_callback.1.elapsed() >= Duration::from_secs(4) {
            return Err("The audio output device stopped requesting samples.".into());
        }
        match self.shared.error.lock().unwrap().as_ref() {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    pub(super) fn push(&mut self, frames: &[Stereo]) -> Result<(), String> {
        self.check_error()?;
        if self.shared.mute_generation.load(Ordering::Relaxed) % 2 == 0 {
            append_bounded(&mut self.shared.incoming.lock().unwrap(), frames);
        }
        Ok(())
    }

    pub(super) fn set_muted(&mut self, muted: bool) {
        let current = self.shared.mute_generation.load(Ordering::Relaxed);
        if (current % 2 != 0) != muted {
            let mut incoming = self.shared.incoming.lock().unwrap();
            incoming.clear();
            self.shared
                .mute_generation
                .store(current.wrapping_add(1), Ordering::Release);
        }
    }

    pub(super) fn set_ntsc(&mut self, ntsc: bool) {
        self.shared
            .source_rate
            .store(if ntsc { NTSC_RATE } else { PAL_RATE }, Ordering::Relaxed);
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    shared: &Arc<Shared>,
) -> Result<Stream, cpal::BuildStreamError> {
    let source = Arc::clone(shared);
    let status = Arc::clone(shared);
    let channels = usize::from(config.channels);
    let output_rate = config.sample_rate;
    let mut incoming = VecDeque::with_capacity(MAX_FRAMES);
    let mut playout = Playout::new();
    let mut seen_generation = 0;
    device.build_output_stream(
        config,
        move |output: &mut [T], _| {
            source.callback_count.fetch_add(1, Ordering::Relaxed);
            output.fill(T::EQUILIBRIUM);
            let generation = source.mute_generation.load(Ordering::Acquire);
            if generation != seen_generation {
                playout.clear();
                seen_generation = generation;
            }
            if generation % 2 != 0 {
                source.buffer.buffered_us.store(0, Ordering::Relaxed);
                return;
            }
            // Swap preallocated buffers so neither the UDP worker nor the audio driver
            // waits for sample conversion. Already-buffered frames cover a missed swap.
            if let Ok(mut queue) = source.incoming.try_lock() {
                std::mem::swap(&mut *queue, &mut incoming);
            }
            let (front, back) = incoming.as_slices();
            append_bounded(&mut playout.queue, front);
            append_bounded(&mut playout.queue, back);
            incoming.clear();
            let rate = source.source_rate.load(Ordering::Relaxed);
            let target = source.buffer.target.load(Ordering::Relaxed) as usize;
            playout.set_target(target);
            playout.render(output, channels, rate, output_rate);
            // Remaining software queue after this callback, excluding hardware latency.
            let us = playout.queue.len() as u64 * 1_000_000 / u64::from(rate);
            source.buffer.buffered_us.store(us as u32, Ordering::Relaxed);
        },
        move |error| {
            // The backend can resume after an occasional hardware underrun.
            if !matches!(error, cpal::StreamError::BufferUnderrun) {
                *status.error.lock().unwrap() = Some(format!("Audio playback failed: {error}"));
            }
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_switch_shortens_playout_without_changing_the_device_block() {
        let mut playout = Playout::new();
        let mut out = [0_i16; 960];
        let control = BufferControl::default();
        for (profile, frames) in [
            (LatencyProfile::Quality, 1152),
            (LatencyProfile::Balanced, 576),
            (LatencyProfile::LowLatency, 384),
        ] {
            control.set_profile(profile);
            playout.set_target(control.target.load(Ordering::Relaxed) as usize);
            playout.queue.resize(480 + 1152, [120, 120]);
            playout.render(&mut out, 2, 48_000, 48_000);
            assert_eq!(playout.queue.len(), frames);
            assert!(out.iter().all(|s| *s == 120));
        }
        playout.set_target(LatencyProfile::Quality.buffer_frames());
        playout.queue.resize(900, [50, 50]);
        out.fill(0);
        playout.render(&mut out, 2, 48_000, 48_000);
        assert!(out.iter().all(|s| *s != 0));
    }

    #[test]
    fn device_format_conversion_keeps_stereo_and_handles_mono_and_surround() {
        let mut playout = Playout::new();
        playout.queue.resize(3000, [16_384, -8192]);
        let mut stereo = [0_u16; 2];
        playout.render(&mut stereo, 2, PAL_RATE, 48_000);
        assert_eq!(stereo, [49_152, 24_576]);
        let mut mono = [0_f32];
        playout.render(&mut mono, 1, NTSC_RATE, 44_100);
        assert_eq!(mono, [0.125]);
        let mut surround = [0_i16; 6];
        playout.render(&mut surround, 6, PAL_RATE, 96_000);
        assert_eq!(surround, [16_384, -8192, 0, 0, 0, 0]);
        playout.clear();
        let mut silence = [0_i16; 2];
        playout.render(&mut silence, 2, PAL_RATE, 48_000);
        assert_eq!(silence, [0, 0]);
    }

    #[test]
    fn long_playout_tracks_source_clock_and_retains_recent_audio_after_a_stall() {
        let mut playout = Playout::new();
        let mut sample_count = 0;
        let mut output = [0_f32; 882]; // 10 ms stereo at 44.1 kHz
        for tick in 1..=1500 {
            // Exercise independent clocks. This source is 0.1% faster than nominal.
            let arrived = tick * (NTSC_RATE as usize + 48) / 100;
            playout
                .queue
                .resize(playout.queue.len() + arrived - sample_count, [100, -100]);
            sample_count = arrived;
            output.fill(0.);
            playout.render(&mut output, 2, NTSC_RATE, 44_100);
            if tick > 6 {
                assert!(output.chunks_exact(2).all(|x| x[0] > 0. && x[1] < 0.));
                assert!((500..2000).contains(&playout.queue.len()));
            }
        }
        append_bounded(&mut playout.queue, &vec![[1, 1]; MAX_FRAMES]);
        append_bounded(&mut playout.queue, &[[2, 2]; 192]);
        assert_eq!(playout.queue.len(), MAX_FRAMES);
        assert_eq!(playout.queue[MAX_FRAMES - 192], [2, 2]);
    }
}

fn append_bounded(queue: &mut VecDeque<Stereo>, frames: &[Stereo]) {
    let frames = &frames[frames.len().saturating_sub(MAX_FRAMES)..];
    let discard = (queue.len() + frames.len()).saturating_sub(MAX_FRAMES);
    queue.drain(..discard);
    queue.extend(frames.iter().copied());
}

struct Playout {
    target: usize,
    trim: bool,
    queue: VecDeque<Stereo>,
    phase: f64,
    playing: bool,
}

impl Playout {
    fn new() -> Self {
        Self {
            target: LatencyProfile::Quality.buffer_frames(),
            trim: false,
            queue: VecDeque::with_capacity(MAX_FRAMES),
            phase: 0.,
            playing: false,
        }
    }

    fn set_target(&mut self, target: usize) {
        if self.target != target {
            self.trim = target < self.target;
            self.target = target;
        }
    }

    fn clear(&mut self) {
        self.queue.clear();
        self.phase = 0.;
        self.playing = false;
    }

    fn render<T: SizedSample + FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
        source_rate: u32,
        output_rate: u32,
    ) {
        let ratio = f64::from(source_rate) / f64::from(output_rate);
        let block = (output.len() / channels) as f64 * ratio;
        let target = (self.target as f64 + block).min((MAX_FRAMES - 2) as f64);
        // Shorten the queue once on a downshift. Let normal rate correction
        // rebuild headroom on an upshift without inserting a gap in the audio.
        if std::mem::take(&mut self.trim) && self.queue.len() > target.ceil() as usize {
            self.queue.drain(..self.queue.len() - target.ceil() as usize);
            self.phase = 0.;
        }
        if !self.playing && (self.queue.len() as f64) < target {
            return;
        }
        self.playing = true;

        // Both clocks run independently. Gently correct around the jitter-buffer target
        // so a long session neither builds up seconds of delay nor periodically runs dry.
        let correction = ((self.queue.len() as f64 - target) / (f64::from(source_rate) * 4.0))
            .clamp(-0.004, 0.004);
        let step = ratio * (1.0 + correction);
        for dst in output.chunks_exact_mut(channels) {
            if self.queue.len() < 2 {
                self.playing = false;
                self.phase = 0.;
                break;
            }
            let a = self.queue[0];
            let b = self.queue[1];
            let interpolate = |ch: usize| {
                let x = f32::from(a[ch]);
                (x + (f32::from(b[ch]) - x) * self.phase as f32) / 32768.
            };
            let left = interpolate(0);
            let right = interpolate(1);
            if channels == 1 {
                dst[0] = T::from_sample((left + right) * 0.5);
            } else {
                dst[0] = T::from_sample(left);
                dst[1] = T::from_sample(right);
            }
            self.phase += step;
            let advance = self.phase as usize;
            self.phase -= advance as f64;
            self.queue.drain(..advance.min(self.queue.len()));
        }
    }
}
