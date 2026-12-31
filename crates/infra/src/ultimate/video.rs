//! Live VIC video from the Ultimate's UDP stream.
//! <https://1541u-documentation.readthedocs.io/en/latest/data_streams.html#vic-video-stream-id-0>

use monkey_commander_core::Waker;
use std::io;
use std::time::Instant;

/// Counts for one receiver, including frames superseded before UI pickup.
#[derive(Clone, Copy, Default)]
pub struct VideoStats {
    pub complete: u64,
    pub missing: u64,
    pub incomplete: u64,
    pub skipped: u64,
    pub jitter_ms: Option<f64>,
}

#[derive(Default)]
struct Cadence {
    last: Option<Instant>,
    interval: Option<f64>,
}

impl Cadence {
    // Smooth changes in successive complete-frame arrival intervals. A loss
    // breaks the sequence and must not look like a burst of network jitter.
    fn observe(&mut self, now: Instant, stats: &mut VideoStats) {
        if let Some(last) = self.last.replace(now) {
            let ms = (now - last).as_secs_f64() * 1000.;
            if let Some(previous) = self.interval.replace(ms) {
                let change = (ms - previous).abs();
                let old = stats.jitter_ms.unwrap_or(change);
                stats.jitter_ms = Some(old + (change - old) / 16.);
            }
        }
        stats.complete += 1;
    }
}

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

const WIDTH: usize = 384;
const PAL_HEIGHT: usize = 272;
const NTSC_HEIGHT: usize = 240;
const LINES_PER_PACKET: usize = 4;
const PAYLOAD: usize = WIDTH * LINES_PER_PACKET / 2;
const HEADER: usize = 12;

// The video packets carry color indices. Use the reference viewer's VIC palette.
// https://github.com/GideonZ/1541ultimate/blob/master/python/grab.py
pub type Palette = [[u8; 3]; 16];
pub const PALETTE: Palette = [
    [0x00, 0x00, 0x00],
    [0xef, 0xef, 0xef],
    [0x8d, 0x2f, 0x34],
    [0x6a, 0xd4, 0xcd],
    [0x98, 0x35, 0xa4],
    [0x4c, 0xb4, 0x42],
    [0x2c, 0x29, 0xb1],
    [0xef, 0xef, 0x5d],
    [0x98, 0x4e, 0x20],
    [0x5b, 0x38, 0x00],
    [0xd1, 0x67, 0x6d],
    [0x4a, 0x4a, 0x4a],
    [0x7b, 0x7b, 0x7b],
    [0x9f, 0xef, 0x93],
    [0x6d, 0x6a, 0xef],
    [0xb2, 0xb2, 0xb2],
];

#[derive(Clone)]
pub struct VideoFrame {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

struct Assembler {
    number: Option<u16>,
    complete: bool,
    missing: u64,
    incomplete: u64,
    received: u128, // One bit per four-line packet, at most 68 bits for PAL.
    height: Option<usize>,
    packed: Vec<u8>,
}

impl Assembler {
    fn new() -> Self {
        Self {
            number: None,
            complete: false,
            missing: 0,
            incomplete: 0,
            received: 0,
            height: None,
            packed: vec![0; WIDTH * PAL_HEIGHT / 2],
        }
    }

    fn reset(&mut self) {
        if self.number.take().is_some() && !self.complete {
            self.incomplete += 1;
        }
        self.complete = false;
    }

    #[cfg(test)]
    fn push(&mut self, data: &[u8]) -> Option<&[u8]> {
        let len = self.assemble(data)?;
        Some(&self.packed[..len])
    }

    fn assemble(&mut self, data: &[u8]) -> Option<usize> {
        // Raw 384-wide, four lines, 4 bpp, encoding 0. Ignore other stream formats.
        if data.len() != HEADER + PAYLOAD || data[6..12] != [0x80, 1, 4, 4, 0, 0] {
            return None;
        }
        let number = u16::from_le_bytes([data[2], data[3]]);
        let line_field = u16::from_le_bytes([data[4], data[5]]);
        let last = line_field & 0x8000 != 0;
        let line = usize::from(line_field & 0x7fff);
        let end = line + LINES_PER_PACKET;
        if !line.is_multiple_of(LINES_PER_PACKET)
            || end > PAL_HEIGHT
            || (last && !matches!(end, PAL_HEIGHT | NTSC_HEIGHT))
        {
            return None;
        }
        if self.number != Some(number) {
            // A late datagram from the preceding frame must not displace newer pixels.
            if self
                .number
                .is_some_and(|old| number.wrapping_sub(old) >= 0x8000)
            {
                return None;
            }
            if let Some(old) = self.number {
                self.missing += u64::from(number.wrapping_sub(old) - 1);
            }
            self.reset();
            self.number = Some(number);
            self.received = 0;
            self.height = None;
        }
        let bit = 1_u128 << (line / LINES_PER_PACKET);
        if self.received & bit != 0 {
            return None;
        }
        self.received |= bit;
        self.packed[line * WIDTH / 2..end * WIDTH / 2].copy_from_slice(&data[HEADER..]);
        if last {
            self.height = Some(end);
        }
        let height = self.height?;
        if self.received != (1_u128 << (height / LINES_PER_PACKET)) - 1 {
            return None;
        }
        self.complete = true;
        Some(WIDTH * height / 2)
    }
}

pub(super) fn unpack(packed: &[u8]) -> VideoFrame {
    let height = packed.len() * 2 / WIDTH;
    let mut rgb = Vec::with_capacity(packed.len() * 6);
    for &pair in packed {
        rgb.extend_from_slice(&PALETTE[usize::from(pair & 15)]);
        rgb.extend_from_slice(&PALETTE[usize::from(pair >> 4)]);
    }
    VideoFrame { width: WIDTH, height, rgb }
}

/// Retain VIC indices so a stopped picture can be recoloured without a new packet.
#[derive(Clone)]
pub struct IndexedFrame(Arc<[u8]>, Instant);

impl IndexedFrame {
    /// Time the last required packet was assembled, before recording or UI work.
    pub fn ready_at(&self) -> Instant { self.1 }

    /// Two VIC indices per byte, low nibble first.
    pub fn packed(&self) -> &[u8] { &self.0 }

    pub fn size(&self) -> [usize; 2] {
        [WIDTH, self.0.len() * 2 / WIDTH]
    }

    pub fn pixels<T: Copy>(&self, palette: &[T; 16]) -> Vec<T> {
        let mut pixels = Vec::with_capacity(self.0.len() * 2);
        for &pair in self.packed() {
            pixels.push(palette[usize::from(pair & 15)]);
            pixels.push(palette[usize::from(pair >> 4)]);
        }
        pixels
    }

    pub(super) fn rgb(self) -> VideoFrame {
        unpack(&self.0)
    }
}

#[derive(Default)]
struct Output {
    replay: Option<super::recording::Replay>,
    recording: Option<super::recording::Input>,
    frame: Option<IndexedFrame>,
    silent_peer: Option<Ipv4Addr>,
    stats: VideoStats,
    error: Option<String>,
}

pub struct VideoReceiver {
    pub(super) endpoint: super::stream_socket::Endpoint,
    output: Arc<Mutex<Output>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl VideoReceiver {
    /// Listen for unicast frames before asking the Ultimate to send to `destination()`.
    pub fn bind(host: &str, waker: Waker) -> Result<Self, String> {
        Self::listen(host, waker, false)
    }

    /// Join a local multicast group on the interface that routes to this Ultimate.
    /// This allows streaming if the Ultimate cannot resolve the unicast receiver.
    pub fn bind_multicast(host: &str, waker: Waker) -> Result<Self, String> {
        Self::listen(host, waker, true)
    }

    fn listen(host: &str, waker: Waker, multicast: bool) -> Result<Self, String> {
        let (socket, endpoint) = super::stream_socket::bind(host, "video", multicast)?;
        let output = Arc::new(Mutex::new(Output {
            silent_peer: Some(endpoint.peer),
            ..Output::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let worker_output = Arc::clone(&output);
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("ultimate-video-udp".into())
            .spawn(move || {
                if let Err(e) = receive(socket, endpoint.peer, &worker_output, &worker_stop, &waker) {
                    worker_output.lock().unwrap().error =
                        Some(format!("Ultimate video receive failed: {e}"));
                    waker.wake();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            endpoint,
            output,
            stop,
            worker: Some(worker),
        })
    }

    pub(super) fn set_replay(&self, replay: Option<super::recording::Replay>) { self.output.lock().unwrap().replay = replay; }

    pub(super) fn set_recording(&self, input: Option<super::recording::Input>) {
        self.output.lock().unwrap().recording = input;
    }

    pub fn destination(&self) -> SocketAddrV4 {
        self.endpoint.destination
    }

    pub(super) fn silent_peer(&self) -> Option<Ipv4Addr> {
        self.output.lock().unwrap().silent_peer
    }

    /// Return the newest complete frame, or the terminal receive error.
    pub fn take_frame(&self) -> Result<Option<VideoFrame>, String> {
        Ok(self.take_indexed_frame()?.map(IndexedFrame::rgb))
    }

    pub(super) fn take_indexed_frame(&self) -> Result<Option<IndexedFrame>, String> {
        let mut output = self.output.lock().unwrap();
        if let Some(error) = &output.error {
            return Err(error.clone());
        }
        Ok(output.frame.take())
    }

    pub(super) fn stats(&self) -> VideoStats {
        self.output.lock().unwrap().stats
    }
}

impl Drop for VideoReceiver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn receive(
    socket: UdpSocket,
    peer: Ipv4Addr,
    output: &Mutex<Output>,
    stop: &AtomicBool,
    waker: &Waker,
) -> io::Result<()> {
    // Room for any UDP datagram. On Windows, an undersized buffer can cause a
    // socket error before we can reject an unrelated oversized packet.
    let mut packet = vec![0; 65_536];
    let mut assembler = Assembler::new();
    let mut cadence = Cadence::default();
    let mut first_packet = true;
    while !stop.load(Ordering::Relaxed) {
        match socket.recv_from(&mut packet) {
            Ok((size, source)) if source.ip() == peer => {
                // Even an unsupported format reached this socket. Publish that
                // once per receiver, without locking for each scanline packet.
                if first_packet {
                    output.lock().unwrap().silent_peer = None;
                    first_packet = false;
                }
                let previous = (assembler.missing, assembler.incomplete);
                let length = assembler.assemble(&packet[..size]);
                if previous != (assembler.missing, assembler.incomplete) {
                    let mut latest = output.lock().unwrap();
                    latest.stats.missing = assembler.missing;
                    latest.stats.incomplete = assembler.incomplete;
                    cadence = Cadence::default();
                }
                if let Some(length) = length {
                    let now = Instant::now();
                    // The preview, render callback and both capture paths share one copy.
                    let packed: Arc<[u8]> = assembler.packed[..length].into();
                    let mut latest = output.lock().unwrap();
                    let replay = latest.replay.clone();
                    let recording = latest.recording.clone();
                    cadence.observe(now, &mut latest.stats);
                    let wake = latest.frame.replace(IndexedFrame(packed.clone(), now)).is_none();
                    latest.stats.skipped += u64::from(!wake);
                    drop(latest);
                    if wake {
                        waker.wake();
                    }
                    // Never hold the preview lock while waiting for capture state.
                    if let Some(input) = recording { input.video(packed.clone()); }
                    if let Some(replay) = replay { replay.video(packed); }
                }
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                // Resynchronize even if the device restarted its counters while idle.
                assembler.reset();
                cadence = Cadence::default();
                let mut latest = output.lock().unwrap();
                latest.stats.incomplete = assembler.incomplete;
                latest.stats.jitter_ms = None;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use socket2::SockRef;
    use std::time::Duration;

    fn packet(frame: u16, line: usize, height: usize, pair: u8) -> Vec<u8> {
        let mut bytes = vec![pair; HEADER + PAYLOAD];
        bytes[0..2].copy_from_slice(&(line as u16).wrapping_sub(4).to_le_bytes());
        bytes[2..4].copy_from_slice(&frame.to_le_bytes());
        let last = if line + LINES_PER_PACKET == height {
            0x8000
        } else {
            0
        };
        bytes[4..6].copy_from_slice(&(line as u16 | last).to_le_bytes());
        bytes[6..12].copy_from_slice(&[0x80, 1, 4, 4, 0, 0]);
        bytes
    }

    #[test]
    fn diagnostics_separate_missing_partial_and_late_frames_across_wrap() {
        let mut a = Assembler::new();
        a.push(&packet(u16::MAX, 0, PAL_HEIGHT, 0));
        a.push(&packet(1, 0, PAL_HEIGHT, 0));
        a.push(&packet(0, 0, PAL_HEIGHT, 0));
        assert_eq!((a.incomplete, a.missing), (1, 1));
        a.reset();
        a.reset();
        a.push(&packet(120, 0, PAL_HEIGHT, 0));
        assert_eq!((a.incomplete, a.missing), (2, 1));
    }

    #[test]
    fn jitter_uses_changes_in_frame_spacing() {
        let mut stats = VideoStats::default();
        let mut cadence = Cadence::default();
        let start = Instant::now();
        for ms in [0, 20, 42] {
            cadence.observe(start + Duration::from_millis(ms), &mut stats);
        }
        assert_eq!(stats.complete, 3);
        assert!((stats.jitter_ms.unwrap() - 2.).abs() < 0.001);
    }

    #[test]
    fn reordered_frames_decode_both_standards_and_put_the_low_nibble_first() {
        let mut assembler = Assembler::new();
        for (number, height) in [(u16::MAX, PAL_HEIGHT), (0, NTSC_HEIGHT)] {
            for line in (LINES_PER_PACKET..height).step_by(LINES_PER_PACKET).rev() {
                let row = packet(number, line, height, 0x12);
                assert!(assembler.push(&row).is_none());
                assert!(assembler.push(&row).is_none());
            }
            let top = packet(number, 0, height, 0xf6);
            let frame = unpack(assembler.push(&top).unwrap());
            assert_eq!((frame.width, frame.height), (WIDTH, height));
            assert_eq!(frame.rgb.len(), WIDTH * height * 3);
            assert_eq!(frame.rgb[..3], PALETTE[6]);
            assert_eq!(frame.rgb[3..6], PALETTE[15]);
            let bottom = WIDTH * height * 3 - 6;
            assert_eq!(frame.rgb[bottom..bottom + 3], PALETTE[2]);
            assert_eq!(frame.rgb[bottom + 3..], PALETTE[1]);
            assert!(assembler.push(&top).is_none());
        }
    }

    #[test]
    fn missing_invalid_and_late_packets_cannot_complete_or_replace_a_frame() {
        let mut assembler = Assembler::new();
        for line in (4..NTSC_HEIGHT).step_by(4) {
            assert!(assembler.push(&packet(1, line, NTSC_HEIGHT, 0)).is_none());
        }
        let first = packet(1, 0, NTSC_HEIGHT, 1);
        assert!(assembler.push(&first[1..]).is_none());
        for (i, invalid) in [(6, 0), (8, 1), (9, 8), (10, 1), (4, 1), (5, 0x80)] {
            let mut bad = first.clone();
            bad[i] = invalid;
            assert!(assembler.push(&bad).is_none());
        }
        for line in (0..NTSC_HEIGHT - 4).step_by(4) {
            assert!(assembler.push(&packet(2, line, NTSC_HEIGHT, 2)).is_none());
        }
        assert!(assembler.push(&first).is_none());
        let frame = unpack(assembler
            .push(&packet(2, NTSC_HEIGHT - 4, NTSC_HEIGHT, 2))
            .unwrap());
        assert_eq!(frame.rgb[..3], PALETTE[2]);
    }

    #[test]
    fn only_the_selected_peer_ends_silence_even_with_an_invalid_packet() {
        let receiver = VideoReceiver::bind("127.0.0.1", Waker::noop()).unwrap();
        let destination = receiver.destination();
        assert_eq!(receiver.silent_peer(), Some(Ipv4Addr::LOCALHOST));

        // Some systems only configure a single loopback address.
        if let Ok(other) = UdpSocket::bind(("127.0.0.2", 0)) {
            other.send_to(&[1, 2, 3], destination).unwrap();
            thread::sleep(Duration::from_millis(100));
            assert_eq!(receiver.silent_peer(), Some(Ipv4Addr::LOCALHOST));
        }

        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        sender.send_to(&[1, 2, 3], destination).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while receiver.silent_peer().is_some() {
            assert!(Instant::now() < deadline, "receiver missed the peer datagram");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(receiver.take_frame().unwrap().is_none());
        assert_eq!(receiver.stats().complete, 0);
        assert_eq!(receiver.stats().incomplete, 0);
    }

    #[test]
    fn udp_receiver_announces_a_complete_frame_and_releases_its_port_on_drop() {
        let (tx, rx) = std::sync::mpsc::channel();
        let receiver = VideoReceiver::bind(
            "127.0.0.1",
            Waker::new(move || {
                let _ = tx.send(());
            }),
        )
        .unwrap();
        let destination = receiver.destination();
        assert_eq!(*destination.ip(), Ipv4Addr::LOCALHOST);
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        for line in (0..NTSC_HEIGHT).step_by(4) {
            sender
                .send_to(&packet(145, line, NTSC_HEIGHT, 0xa3), destination)
                .unwrap();
        }
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let mut palette = PALETTE;
        palette[3] = [1, 2, 3];
        let frame = receiver.take_indexed_frame().unwrap().unwrap();
        assert_eq!(frame.size(), [WIDTH, NTSC_HEIGHT]);
        assert_eq!(frame.pixels(&palette)[..2], [palette[3], palette[10]]);
        assert_eq!(frame.pixels(&PALETTE)[0], PALETTE[3]);
        assert!(receiver.take_frame().unwrap().is_none());
        drop(receiver);
        assert!(UdpSocket::bind(destination).is_ok());
    }

    #[test]
    fn multicast_receiver_joins_a_local_group_on_the_selected_interface() {
        let (tx, rx) = std::sync::mpsc::channel();
        let receiver = VideoReceiver::bind_multicast(
            "127.0.0.1",
            Waker::new(move || {
                let _ = tx.send(());
            }),
        )
        .unwrap();
        let destination = receiver.destination();
        let octets = destination.ip().octets();
        assert_eq!(octets[..2], [239, 255]);
        assert_ne!(octets[2], 255);
        assert_eq!(receiver.silent_peer(), Some(Ipv4Addr::LOCALHOST));

        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        SockRef::from(&sender)
            .set_multicast_if_v4(&Ipv4Addr::LOCALHOST)
            .unwrap();
        sender.set_multicast_loop_v4(true).unwrap();
        for line in (0..PAL_HEIGHT).step_by(4) {
            sender
                .send_to(&packet(3, line, PAL_HEIGHT, 0x81), destination)
                .unwrap();
        }
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(receiver.silent_peer(), None);
        let frame = receiver.take_frame().unwrap().unwrap();
        assert_eq!(frame.height, PAL_HEIGHT);
        assert_eq!(frame.rgb[..3], PALETTE[1]);
    }
}
