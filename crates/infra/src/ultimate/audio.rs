//! Receive the Ultimate mixer's interleaved stereo PCM stream on a worker thread.
//! <https://1541u-documentation.readthedocs.io/en/latest/data_streams.html#audio-stream-id-1>
use super::playback::{AudioOutput, BufferControl};
use monkey_commander_core::Waker;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SAMPLES: usize = 192;
const DATAGRAM: usize = 2 + SAMPLES * 4;
const WINDOW: usize = 4;
const STALL: Duration = Duration::from_secs(2);
type Samples = [[i16; 2]; SAMPLES];

// Keep at most four packets (~16 ms) to handle reordering. An occasional lost
// packet becomes one packet of silence. A longer gap skips straight to live audio.
#[derive(Default)]
struct PacketQueue {
    next: Option<u16>,
    slots: [Option<Samples>; WINDOW],
}

impl PacketQueue {
    fn push(
        &mut self,
        packet: &[u8],
        mut play: impl FnMut(&Samples) -> Result<(), String>,
    ) -> Result<bool, String> {
        if packet.len() != DATAGRAM {
            return Ok(false);
        }
        let sequence = u16::from_le_bytes([packet[0], packet[1]]);
        let mut next = self.next.unwrap_or(sequence);
        let ahead = usize::from(sequence.wrapping_sub(next));
        if ahead >= 0x8000 {
            return Ok(false); // Already played, including across a 16-bit wrap.
        }
        if ahead >= WINDOW * 2 {
            self.slots.fill(None);
            next = sequence;
        }
        while usize::from(sequence.wrapping_sub(next)) >= WINDOW {
            let queued = self.slots[usize::from(next) % WINDOW].take();
            play(queued.as_ref().unwrap_or(&[[0, 0]; SAMPLES]))?;
            next = next.wrapping_add(1);
        }
        let slot = &mut self.slots[usize::from(sequence) % WINDOW];
        if slot.is_some() {
            return Ok(false);
        }
        let mut samples = [[0, 0]; SAMPLES];
        for (frame, bytes) in samples.iter_mut().zip(packet[2..].chunks_exact(4)) {
            *frame = [
                i16::from_le_bytes([bytes[0], bytes[1]]),
                i16::from_le_bytes([bytes[2], bytes[3]]),
            ];
        }
        *slot = Some(samples);
        while let Some(ready) = self.slots[usize::from(next) % WINDOW].take() {
            play(&ready)?;
            next = next.wrapping_add(1);
        }
        self.next = Some(next);
        Ok(true)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioStatus {
    Waiting,
    Playing,
    Stalled,
    Failed(String),
}

/// Local monitoring only. Captures and meters use the original mixer samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Playback {
    pub volume: u8,
    pub balance: i8,
    pub mono: bool,
    pub swap: bool,
    pub muted: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self { volume: 100, balance: 0, mono: false, swap: false, muted: false }
    }
}

impl Playback {
    pub(super) fn process(self, samples: &mut Samples) {
        if self.muted { samples.fill([0,0]); return; }
        if self == Self::default() { return; }
        let balance = i32::from(self.balance.clamp(-100, 100));
        let volume = i32::from(self.volume.min(100));
        let left = volume * (100 - balance.max(0));
        let right = volume * (100 + balance.min(0));
        for frame in samples {
            let [mut l, mut r] = frame.map(i32::from);
            if self.mono {
                l = (l + r) / 2;
                r = l;
            } else if self.swap {
                std::mem::swap(&mut l, &mut r);
            }
            *frame = [(l * left / 10000) as i16, (r * right / 10000) as i16];
        }
    }
}

/// About 43 ms of the unmodified stereo stream, before PC volume, mute and hum.
pub const VISUAL_FRAMES: usize = 2048;

#[derive(Default)]
struct AudioTap {
    recent: std::collections::VecDeque<[i16; 2]>,
    unread: usize,
}

impl AudioTap {
    fn push(&mut self, samples: &Samples) {
        let discard = (self.recent.len() + SAMPLES).saturating_sub(VISUAL_FRAMES);
        self.recent.drain(..discard);
        self.recent.extend(samples.iter().copied());
        self.unread += SAMPLES;
    }

    fn snapshot(&mut self, out: &mut [[i16;2]; VISUAL_FRAMES]) -> bool {
        if self.unread == 0 { return false; }
        self.unread = 0;
        let (front, back) = self.recent.as_slices();
        let gap = VISUAL_FRAMES - self.recent.len();
        out[..gap].fill([0;2]);
        out[gap..gap+front.len()].copy_from_slice(front);
        out[gap+front.len()..].copy_from_slice(back);
        true
    }
}

#[derive(Default)]
struct Monitor {
    tap: Option<AudioTap>,
    hum: bool,
    playback: Playback,
    power: [f32; 2],
}

impl Monitor {
    fn measure(&mut self, samples: &Samples) {
        if let Some(tap) = &mut self.tap {
            // Stop copying automatically after the visualiser stops requesting audio.
            if tap.unread >= 24000 { self.tap = None; }
            else { tap.push(samples); }
        }
        // Smooth packet mean square with an approximately 100 ms time constant.
        let mut sum = [0.0; 2];
        for frame in samples {
            for ch in 0..2 {
                let x = f32::from(frame[ch]) / 32768.0;
                sum[ch] += x * x;
            }
        }
        for (power, sum) in self.power.iter_mut().zip(sum) {
            *power += 0.04 * (sum / SAMPLES as f32 - *power);
        }
    }
}

struct Shared {
    monitor: Mutex<Monitor>,
    replay: Mutex<Option<super::recording::Replay>>,
    recording: Mutex<Option<super::recording::Input>>,
    status: Mutex<AudioStatus>,
    stop: AtomicBool,
    ntsc: AtomicBool,
    muted: AtomicBool,
    waker: Waker,
}

impl Shared {
    fn report(&self, status: AudioStatus) {
        let mut previous = self.status.lock().unwrap();
        if *previous != status {
            *previous = status;
            drop(previous);
            self.waker.wake();
        }
    }
}

pub struct AudioReceiver {
    buffer: BufferControl,
    pub(super) endpoint: super::stream_socket::Endpoint,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl AudioReceiver {
    /// Call on the control worker before starting the firmware audio stream.
    pub fn bind(host: &str, multicast: bool, waker: Waker) -> Result<Self, String> {
        Self::listen(host, multicast, waker, AudioOutput::open)
    }

    #[cfg(test)]
    pub(super) fn bind_for_test(host: &str, multicast: bool, waker: Waker) -> Result<Self, String> {
        Self::listen(host, multicast, waker, || Ok(()))
    }

    fn listen<S: Sink>(
        host: &str,
        multicast: bool,
        waker: Waker,
        open: impl FnOnce() -> Result<S, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (socket, endpoint) = super::stream_socket::bind(host, "audio", multicast)?;
        let shared = Arc::new(Shared {
            monitor: Mutex::default(),
            status: Mutex::new(AudioStatus::Waiting),
            replay: Mutex::default(),
            recording: Mutex::default(),
            stop: AtomicBool::new(false),
            ntsc: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            waker,
        });
        let state = Arc::clone(&shared);
        let (started, init) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("ultimate-audio".into())
            .spawn(move || {
                // Some audio devices require open, write and close on the same thread.
                let mut output = match open() {
                    Ok(sink) => sink,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                if started.send(Ok(output.buffer_control())).is_ok()
                    && let Err(error) = receive(socket, endpoint.peer, &state, &mut output)
                {
                    state.report(AudioStatus::Failed(error));
                }
            })
            .map_err(|e| e.to_string())?;
        let buffer = init.recv()
            .map_err(|_| "The audio output worker stopped during setup.")??;
        Ok(Self {
            buffer,
            endpoint,
            shared,
            worker: Some(worker),
        })
    }

    pub(super) fn set_replay(&self, replay: Option<super::recording::Replay>) { *self.shared.replay.lock().unwrap() = replay; }

    pub(super) fn set_recording(&self, input: Option<super::recording::Input>) {
        *self.shared.recording.lock().unwrap() = input;
    }

    pub fn destination(&self) -> SocketAddrV4 {
        self.endpoint.destination
    }

    pub fn status(&self) -> AudioStatus {
        self.shared.status.lock().unwrap().clone()
    }

    pub(super) fn set_hum(&self, enabled: bool) {
        self.shared.monitor.lock().unwrap().hum = enabled;
    }

    pub(super) fn set_playback(&self, settings: Playback) {
        self.shared.monitor.lock().unwrap().playback = settings;
    }

    pub(super) fn set_latency_profile(&self, profile: super::live::LatencyProfile) {
        self.buffer.set_profile(profile);
    }

    pub(super) fn diagnostics(&self) -> super::playback::AudioDiagnostics {
        self.buffer.diagnostics()
    }

    pub(super) fn visual_samples(&self, out: &mut [[i16;2]; VISUAL_FRAMES]) -> Option<u32> {
        let mut monitor = self.shared.monitor.lock().unwrap();
        let tap = monitor.tap.get_or_insert_with(|| AudioTap {
            recent: std::collections::VecDeque::with_capacity(VISUAL_FRAMES),
            unread: 0,
        });
        if !tap.snapshot(out) { return None; }
        Some(if self.shared.ntsc.load(Ordering::Relaxed) {
            super::playback::NTSC_RATE
        } else { super::playback::PAL_RATE })
    }

    pub(super) fn levels(&self) -> [f32; 2] {
        if self.status() != AudioStatus::Playing { return [0.; 2]; }
        self.shared.monitor.lock().unwrap().power.map(f32::sqrt)
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    pub fn set_ntsc(&self, ntsc: bool) {
        self.shared.ntsc.store(ntsc, Ordering::Relaxed);
    }
}

impl Drop for AudioReceiver {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

trait Sink {
    fn buffer_control(&self) -> BufferControl { Default::default() }
    fn push(&mut self, samples: &Samples) -> Result<(), String>;
    fn set_muted(&mut self, muted: bool);
    fn set_ntsc(&mut self, ntsc: bool);
    fn check_error(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl Sink for AudioOutput {
    fn buffer_control(&self) -> BufferControl {
        AudioOutput::buffer_control(self)
    }
    fn push(&mut self, samples: &Samples) -> Result<(), String> {
        AudioOutput::push(self, samples)
    }
    fn set_muted(&mut self, muted: bool) {
        AudioOutput::set_muted(self, muted);
    }
    fn set_ntsc(&mut self, ntsc: bool) {
        AudioOutput::set_ntsc(self, ntsc);
    }
    fn check_error(&mut self) -> Result<(), String> {
        AudioOutput::check_error(self)
    }
}

#[cfg(test)]
impl Sink for () {
    fn push(&mut self, _: &Samples) -> Result<(), String> {
        Ok(())
    }
    fn set_muted(&mut self, _: bool) {}
    fn set_ntsc(&mut self, _: bool) {}
}

// Keep the mains oscillator continuous across packets. Ramp over about 20 ms.
#[derive(Default)]
struct Transformer {
    phase: f32,
    gain: f32,
}

impl Transformer {
    fn mix(&mut self, local: &mut Samples, enabled: bool, ntsc: bool) {
        let (hz, rate) = if ntsc { (60., super::playback::NTSC_RATE) } else { (50., super::playback::PAL_RATE) };
        let step = std::f32::consts::TAU * hz / rate as f32;
        for frame in local {
            self.gain = (self.gain + if enabled { 0.001 } else { -0.001 }).clamp(0., 1.);
            let tone = 74. * self.phase.sin() + 132. * (2. * self.phase).sin() + 34. * (4. * self.phase).sin();
            let delta = (self.gain * tone) as i16;
            for sample in frame { *sample = sample.saturating_add(delta); }
            self.phase = (self.phase + step) % std::f32::consts::TAU;
        }
    }
}

fn receive(
    socket: UdpSocket,
    peer: Ipv4Addr,
    state: &Shared,
    sink: &mut impl Sink,
) -> Result<(), String> {
    // Winsock rejects oversized datagrams with a socket error if the input
    // buffer is too small. Discard unwanted formats after receiving them.
    let mut datagram = vec![0; 65_536];
    let mut transformer = Transformer::default();
    let mut queue = PacketQueue::default();
    let mut last_valid = Instant::now();
    let (mut muted, mut ntsc) = (false, false);
    while !state.stop.load(Ordering::Relaxed) {
        let desired_mute = state.muted.load(Ordering::Relaxed);
        if desired_mute != muted {
            muted = desired_mute;
            sink.set_muted(muted);
        }
        let desired_ntsc = state.ntsc.load(Ordering::Relaxed);
        if desired_ntsc != ntsc {
            ntsc = desired_ntsc;
            sink.set_ntsc(ntsc);
        }
        if last_valid.elapsed() >= STALL {
            state.report(AudioStatus::Stalled);
            if queue.next.is_some() {
                queue = PacketQueue::default();
            }
        }
        match socket.recv_from(&mut datagram) {
            Ok((length, from)) if from.ip() == peer => {
                if queue.push(&datagram[..length], |samples| {
                    let preview = state.replay.lock().unwrap().as_ref().and_then(|replay| replay.audio(samples));
                    let (settings, hum) = {
                        let mut monitor = state.monitor.lock().unwrap();
                        monitor.measure(samples);
                        (monitor.playback, monitor.hum)
                    };
                    if let Some(input) = state.recording.lock().unwrap().as_ref() { input.audio(samples, settings); }
                    let samples = preview.as_ref().unwrap_or(samples);
                    if settings == Playback::default() && !hum && transformer.gain == 0. {
                        sink.push(samples)
                    } else {
                        let mut local = *samples;
                        // Only the speaker copy receives hum, before local gain and mute.
                        if hum || transformer.gain > 0. { transformer.mix(&mut local, hum, ntsc); }
                        settings.process(&mut local);
                        sink.push(&local)
                    }
                })? {
                    last_valid = Instant::now();
                    state.report(AudioStatus::Playing);
                }
            }
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                sink.check_error()?
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(format!("Ultimate audio receive failed: {error}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(seq: u16, value: [i16; 2]) -> Vec<u8> {
        let mut data = seq.to_le_bytes().to_vec();
        for _ in 0..SAMPLES {
            data.extend(value[0].to_le_bytes());
            data.extend(value[1].to_le_bytes());
        }
        data
    }

    #[test]
    fn transformer_hum_fades_and_respects_mute_and_clipping() {
        for ntsc in [false, true] {
            let mut hum = Transformer::default();
            let mut samples = [[0; 2]; SAMPLES];
            hum.mix(&mut samples, true, ntsc);
            assert!(samples.iter().any(|s| s[0] != 0));
            assert!(samples.iter().all(|s| s[0] == s[1] && s[0].abs() <= 240));
            Playback { muted: true, ..Playback::default() }.process(&mut samples);
            assert_eq!(samples, [[0; 2]; SAMPLES]);
            for _ in 0..8 {
                samples.fill([i16::MAX, i16::MIN]);
                hum.mix(&mut samples, true, ntsc);
                assert!(samples.iter().all(|s| s[0] > 32000 && s[1] < -32000));
            }
            for _ in 0..7 {
                samples.fill([0; 2]);
                hum.mix(&mut samples, false, ntsc);
            }
            assert_eq!(samples, [[0; 2]; SAMPLES]);
        }
    }

    #[test]
    fn playback_balances_swaps_and_downmixes_without_overflow() {
        let mut samples = [[20000, -10000]; SAMPLES];
        Playback { volume: 50, balance: 50, swap: true, ..Default::default() }.process(&mut samples);
        assert_eq!(samples[0], [-2500, 10000]);
        let mut samples = [[i16::MIN; 2]; SAMPLES];
        samples[1] = [20000, -10000];
        Playback { mono: true, balance: -100, ..Default::default() }.process(&mut samples);
        assert_eq!(samples[0], [i16::MIN, 0]);
        assert_eq!(samples[1], [5000, 0]);
    }

    #[test]
    fn visual_tap_keeps_the_newest_stereo_samples_in_order_and_expires() {
        let mut monitor = Monitor {tap:Some(AudioTap::default()),..Default::default()};
        let mut out = [[0;2]; VISUAL_FRAMES];
        for n in 1..=20 {
            monitor.measure(&[[n,-n]; SAMPLES]);
        }
        let tap = monitor.tap.as_mut().unwrap();
        assert!(tap.snapshot(&mut out));
        assert_eq!(out[0], [10,-10]);
        assert_eq!(out[VISUAL_FRAMES-1], [20,-20]);
        assert!(!tap.snapshot(&mut out));
        for _ in 0..130 { monitor.measure(&[[0;2];SAMPLES]); }
        assert!(monitor.tap.is_none());
    }

    #[test]
    fn stereo_packets_reorder_across_wrap_and_discard_duplicates() {
        let mut q = PacketQueue::default();
        let mut result = Vec::new();
        let mut play = |samples: &Samples| {
            assert!(samples.iter().all(|sample| *sample == samples[0]));
            result.push(samples[0]);
            Ok(())
        };
        let first = packet(65534, [i16::MIN, i16::MAX]);
        assert!(!q.push(&first[..first.len() - 1], &mut play).unwrap());
        assert!(q.push(&first, &mut play).unwrap());
        assert!(q.push(&packet(0, [-1, 1]), &mut play).unwrap());
        assert!(!q.push(&packet(0, [9, 9]), &mut play).unwrap());
        assert!(q.push(&packet(65535, [-105, 256]), &mut play).unwrap());
        assert!(!q.push(&first, &mut play).unwrap());
        assert_eq!(result, [[i16::MIN, i16::MAX], [-105, 256], [-1, 1]]);
    }

    #[test]
    fn short_losses_insert_silence_and_long_interruptions_skip_to_live_audio() {
        let mut q = PacketQueue::default();
        let mut result = Vec::new();
        for n in [20, 22, 23, 24, 25, 200] {
            assert!(
                q.push(&packet(n, [n as i16, 0]), |frames| {
                    result.push(frames[0][0]);
                    Ok(())
                })
                .unwrap()
            );
        }
        assert_eq!(result, [20, 0, 22, 23, 24, 25, 200]);
    }

    #[test]
    fn loopback_audio_reports_a_lost_playout_device_and_releases_the_listener_on_drop() {
        struct Capture(mpsc::Sender<[i16; 2]>);
        impl Sink for Capture {
            fn push(&mut self, samples: &Samples) -> Result<(), String> {
                self.0.send(samples[0]).map_err(|e| e.to_string())
            }
            fn set_muted(&mut self, _: bool) {}
            fn set_ntsc(&mut self, _: bool) {}
        }
        let (capture, played) = mpsc::channel();
        let (wake, changed) = mpsc::channel();
        let receiver = AudioReceiver::listen(
            "127.0.0.1",
            false,
            Waker::new(move || {
                let _ = wake.send(());
            }),
            move || Ok(Capture(capture)),
        )
        .unwrap();
        let destination = receiver.destination();
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        assert_eq!(receiver.status(), AudioStatus::Waiting);
        sender.send_to(&[0; DATAGRAM + 1], destination).unwrap();
        sender
            .send_to(&packet(46, [-1234, 4321]), destination)
            .unwrap();
        assert_eq!(
            played.recv_timeout(Duration::from_secs(2)).unwrap(),
            [-1234, 4321]
        );
        changed.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(receiver.status(), AudioStatus::Playing);
        receiver.set_playback(Playback { balance: 100, swap: true, ..Default::default() });
        sender.send_to(&packet(47, [20000, 0]), destination).unwrap();
        assert_eq!(played.recv_timeout(Duration::from_secs(2)).unwrap(), [0, 20000]);
        let levels = receiver.levels();
        assert!(levels[0] > levels[1] && levels[1] > 0.);
        // Disconnect the sink while packets are still arriving.
        drop(played);
        sender.send_to(&packet(48, [1, 2]), destination).unwrap();
        changed.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(receiver.status(), AudioStatus::Failed(_)));
        drop(receiver);
        assert!(UdpSocket::bind(destination).is_ok());
    }
}
