//! Receive the Ultimate's video and stereo audio until the user leaves the preview.
use super::audio::{AudioReceiver, AudioStatus, Playback};
use super::stream_socket::Endpoint;
use super::video::{IndexedFrame, VideoFrame, VideoReceiver};
use super::{ReplyError, ReplyKind, UltimateClient, parse_response};
use monkey_commander_core::Waker;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
pub mod freeze_probe;
mod sid;
pub use sid::{SidSnapshot, SidStatus};
pub use super::playback::AudioDiagnostics;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoStatus {
    Starting,
    Waiting,
    Stopping,
    Stopped,
    Failed(String),
}

/// Live preview only. Capture and replay retain the original samples and pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LatencyProfile {
    #[default]
    Quality,
    Balanced,
    LowLatency,
}

impl LatencyProfile {
    pub(super) fn buffer_frames(self) -> usize {
        // One stereo packet is roughly four milliseconds at either VIC rate.
        192 * match self {
            Self::Quality => 6,
            Self::Balanced => 3,
            Self::LowLatency => 2,
        }
    }
}

struct State {
    tracking: freeze_probe::Tracking,
    probe: freeze_probe::Status,
    baseline: Option<Box<freeze_probe::Report>>,
    sid: SidStatus,
    sid_samples: std::collections::VecDeque<(Instant, SidSnapshot)>,
    profile: LatencyProfile,
    status: VideoStatus,
    receiver: Option<VideoReceiver>,
    audio: Option<AudioReceiver>,
    previous_underruns: u64,
    audio_error: Option<String>,
    audio_connecting: bool,
    playback: Playback,
    freeze_muted: bool,
    hum: bool,
    ntsc: bool,
    replay: Option<super::recording::Replay>,
    recording: Option<super::recording::Input>,
}

enum Control {
    Stop(Result<(), String>),
    RestoredVic([u8; 48], Instant, mpsc::Sender<()>),
    RestartAudio,
    Sid(bool),
    Probe(bool),
    Track(bool, Option<mpsc::Sender<Result<(),String>>>),
}

impl State {
    fn effective_mute(&self) -> bool {
        self.freeze_muted || self.playback.muted || self.status == VideoStatus::Stopping
    }

    fn audio_status(&self) -> AudioStatus {
        if self.audio_connecting {
            AudioStatus::Waiting
        } else if let Some(error) = &self.audio_error {
            AudioStatus::Failed(error.clone())
        } else {
            self.audio
                .as_ref()
                .map_or(AudioStatus::Waiting, AudioReceiver::status)
        }
    }
}

type BindAudio = fn(&str, bool, Waker) -> Result<AudioReceiver, String>;

pub struct LiveVideo {
    state: Arc<Mutex<State>>,
    control: mpsc::Sender<Control>,
    worker: Option<JoinHandle<()>>,
}

impl LiveVideo {
    pub fn start(client: Arc<UltimateClient>, host: String, waker: Waker) -> Result<Self, String> {
        Self::start_with_audio(client, host, waker, AudioReceiver::bind)
    }

    pub(super) fn start_with_audio(
        client: Arc<UltimateClient>,
        host: String,
        waker: Waker,
        bind_audio: BindAudio,
    ) -> Result<Self, String> {
        let session = client.activity().map_err(|e|e.to_string())?;
        let state = Arc::new(Mutex::new(State {
            profile: LatencyProfile::default(),
            status: VideoStatus::Starting,
            tracking: Default::default(),
            probe: Default::default(),
            baseline: None,
            sid: SidStatus::Off,
            sid_samples: Default::default(),
            receiver: None,
            audio: None,
            previous_underruns: 0,
            audio_error: None,
            audio_connecting: true,
            playback: Playback::default(),
            freeze_muted: false,
            hum: false,
            ntsc: false,
            replay: None,
            recording: None,
        }));
        let shared = Arc::clone(&state);
        let (control, signal) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("ultimate-live-video".into())
            .spawn(move || {
                let result = run(&client, &host, &shared, &waker, signal, bind_audio);
                drop(session);
                let mut state = shared.lock().unwrap();
                if state.probe.busy() {
                    state.probe = freeze_probe::Status::Failed("Live View stopped during analysis.".into());
                }
                state.tracking = freeze_probe::Tracking::Off;
                state.sid = SidStatus::Off;
                state.status = match result {
                    Ok(()) => VideoStatus::Stopped,
                    Err(e) => VideoStatus::Failed(e),
                };
                drop(state);
                waker.wake();
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            state,
            control,
            worker: Some(worker),
        })
    }

    pub fn status(&self) -> VideoStatus {
        self.state.lock().unwrap().status.clone()
    }

    /// The loader checks this again just before sending RUN or SYS.
    pub fn tracking_guard(&self, since: Instant) -> impl Fn() -> bool + Send + 'static + use<> {
        let state = self.state.clone();
        move || matches!(&state.lock().unwrap().tracking, freeze_probe::Tracking::Active(h) if h.recent_since(since))
    }

    /// Skip DMA stack reads while a fresh game trace shows no cartridge wait loop.
    pub fn game_running_guard(&self) -> impl Fn() -> bool + Send + 'static + use<> {
        let state = self.state.clone();
        move || matches!(&state.lock().unwrap().tracking, freeze_probe::Tracking::Active(h) if h.game_running())
    }

    pub fn restore_tracker(&self) -> impl Fn([u8; 48]) + Send + 'static + use<> {
        let control = self.control.clone();
        move |vic| {
            let (tx, rx) = mpsc::channel();
            if control.send(Control::RestoredVic(vic, Instant::now(), tx)).is_ok() {
                // A disconnected tracker must not strand a verified pause.
                let _ = rx.recv_timeout(Duration::from_secs(1));
            }
        }
    }

    pub fn tracking(&self) -> freeze_probe::Tracking {
        self.state.lock().unwrap().tracking.clone()
    }

    /// A tracked launch waits for the first decoded packet before starting the game.
    pub fn track_hardware(&self, enable: bool) -> Result<mpsc::Receiver<Result<(),String>>,String> {
        use freeze_probe::{Status,Tracking};
        let mut state = self.state.lock().unwrap();
        if !matches!(state.status,VideoStatus::Waiting|VideoStatus::Starting) || state.probe.busy() {
            return Err("Open Live View and finish any active scan before starting tracking.".into());
        }
        let (tx,rx)=mpsc::channel();
        if enable {
            state.probe=Status::Idle;
            state.baseline=None;
            state.tracking=Tracking::Starting;
        } else {
            state.tracking=Tracking::Off;
        }
        self.control.send(Control::Track(enable,enable.then_some(tx))).map_err(|_|"Live View stopped.")?;
        Ok(rx)
    }

    pub fn freeze_report(&self) -> freeze_probe::Status {
        self.state.lock().unwrap().probe.clone()
    }

    pub fn analyse_freeze(&self, enable: bool) {
        self.set_scan(enable, false);
    }

    pub fn validate_freeze(&self) {
        self.set_scan(true, true);
    }

    fn set_scan(&self, enable: bool, validate: bool) {
        let mut state = self.state.lock().unwrap();
        if state.status != VideoStatus::Waiting || state.probe.busy() == enable { return; }
        state.baseline = if validate {
            let freeze_probe::Status::Complete(r) = &state.probe else { return };
            if !r.can_validate() { return; }
            Some(Box::new(r.clone()))
        } else { None };
        state.probe = if enable { freeze_probe::Status::Starting } else { freeze_probe::Status::Idle };
        let _ = self.control.send(Control::Probe(enable));
    }

    pub fn sid_status(&self) -> SidStatus {
        self.state.lock().unwrap().sid.clone()
    }

    /// Drain recent SID samples for the single Live View without holding the lock while drawing.
    pub fn take_sid_samples(&self) -> Vec<(Instant, SidSnapshot)> {
        self.state.lock().unwrap().sid_samples.drain(..).collect()
    }

    pub fn native_sid(&self, enable: bool) {
        let mut state = self.state.lock().unwrap();
        if state.status != VideoStatus::Waiting { return; }
        if enable {
            if state.sid.is_running() { return; }
            state.sid = SidStatus::Starting;
        } else {
            if !matches!(state.sid, SidStatus::Starting | SidStatus::Active(_)) {return;}
            state.sid = SidStatus::Stopping;
        }
        state.sid_samples.clear();
        let _ = self.control.send(Control::Sid(enable));
    }

    pub fn is_multicast(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .receiver
            .as_ref()
            .is_some_and(|receiver| receiver.destination().ip().is_multicast())
    }

    /// The selected Ultimate after it acknowledged video start, until its first
    /// datagram reaches the video socket (even if it cannot be decoded).
    pub fn silent_video_peer(&self) -> Option<Ipv4Addr> {
        let state = self.state.lock().unwrap();
        if state.status != VideoStatus::Waiting {
            return None;
        }
        state.receiver.as_ref()?.silent_peer()
    }

    pub fn take_frame(&self) -> Option<VideoFrame> {
        self.take_indexed_frame().map(IndexedFrame::rgb)
    }

    pub fn take_indexed_frame(&self) -> Option<IndexedFrame> {
        let mut state = self.state.lock().unwrap();
        if state.status != VideoStatus::Waiting {
            return None;
        }
        match state.receiver.as_ref()?.take_indexed_frame() {
            Ok(frame) => {
                if let Some(frame) = &frame {
                    let ntsc = frame.size()[1] == 240;
                    if state.ntsc != ntsc {
                        state.ntsc = ntsc;
                        if let Some(audio) = &state.audio {
                            audio.set_ntsc(ntsc);
                        }
                    }
                }
                frame
            }
            Err(error) => {
                state.status = VideoStatus::Stopping;
                let _ = self.control.send(Control::Stop(Err(error)));
                None
            }
        }
    }

    pub fn set_latency_profile(&self, profile: LatencyProfile) {
        let mut state = self.state.lock().unwrap();
        state.profile = profile;
        if let Some(audio) = &state.audio {
            audio.set_latency_profile(profile);
        }
    }

    pub fn set_monitor_hum(&self, enabled: bool) {
        let mut state = self.state.lock().unwrap();
        state.hum = enabled;
        if let Some(audio) = &state.audio { audio.set_hum(enabled); }
    }

    pub fn set_playback(&self, settings: Playback) {
        let mut state = self.state.lock().unwrap();
        state.playback = settings;
        if let Some(audio) = &state.audio {
            audio.set_playback(settings);
            audio.set_muted(state.effective_mute());
        }
    }

    pub fn diagnostics(&self) -> (super::video::VideoStats, Option<f64>) {
        let (video, audio) = self.performance_diagnostics();
        (video, audio.map(|a| a.buffered_ms))
    }

    pub fn performance_diagnostics(&self) -> (super::video::VideoStats, Option<AudioDiagnostics>) {
        let state = self.state.lock().unwrap();
        let video = state.receiver.as_ref().map(VideoReceiver::stats).unwrap_or_default();
        let audio = state.audio.as_ref().filter(|_| state.audio_status() == AudioStatus::Playing);
        let audio = audio.map(|receiver| {
            let mut stats = receiver.diagnostics();
            stats.underruns += state.previous_underruns;
            stats
        });
        (video, audio)
    }

    /// Copy only the most recent window. All analysis runs outside the audio locks.
    pub fn visual_samples(&self, out: &mut [[i16;2]; super::audio::VISUAL_FRAMES]) -> Option<u32> {
        let state = self.state.lock().unwrap();
        if state.audio_status() != AudioStatus::Playing { return None; }
        state.audio.as_ref()?.visual_samples(out)
    }

    pub fn levels(&self) -> [f32; 2] {
        self.state.lock().unwrap().audio.as_ref().map_or([0.; 2], AudioReceiver::levels)
    }

    pub fn set_muted(&self, muted: bool) {
        let mut state = self.state.lock().unwrap();
        state.playback.muted = muted;
        if let Some(audio) = &state.audio {
            audio.set_muted(state.effective_mute());
        }
    }

    pub fn playback_muted(&self) -> bool {
        self.state.lock().unwrap().effective_mute()
    }

    /// Silence the local output without changing user preferences or the SID.
    pub fn set_freeze_muted(&self, muted: bool) {
        let mut state = self.state.lock().unwrap();
        state.freeze_muted = muted;
        if let Some(audio) = &state.audio {
            audio.set_muted(state.effective_mute());
        }
    }

    pub fn audio_status(&self) -> AudioStatus {
        self.state.lock().unwrap().audio_status()
    }

    pub fn set_replay(&self, replay: Option<super::recording::Replay>) {
        let mut state = self.state.lock().unwrap();
        if let Some(audio) = &state.audio { audio.set_replay(replay.clone()); }
        if let Some(video) = &state.receiver { video.set_replay(replay.clone()); }
        state.replay = replay;
    }

    pub fn start_recording(&self, path: &std::path::Path, size: [usize; 2], lossless: bool, options: super::recording::Options, picture: super::recording::Picture) -> Result<super::recording::Recording, String> {
        let mut state = self.state.lock().unwrap();
        if state.status != VideoStatus::Waiting || state.audio_status() != AudioStatus::Playing {
            return Err("Waiting for live video and audio".into());
        }
        let recording = super::recording::Recording::start(path, size, lossless, options, picture)?;
        let input = Some(recording.input.clone());
        state.receiver.as_ref().unwrap().set_recording(input.clone());
        state.audio.as_ref().unwrap().set_recording(input.clone());
        state.recording = input;
        Ok(recording)
    }

    pub fn detach_recording(&self) {
        let mut state = self.state.lock().unwrap();
        state.recording = None;
        if let Some(audio) = &state.audio { audio.set_recording(None); }
        if let Some(video) = &state.receiver { video.set_recording(None); }
    }

    pub fn restart_audio(&self) {
        let mut state = self.state.lock().unwrap();
        if state.status == VideoStatus::Waiting && !state.audio_connecting {
            state.audio_connecting = true;
            let _ = self.control.send(Control::RestartAudio);
        }
    }

    pub fn stop(&self) {
        let mut state = self.state.lock().unwrap();
        if matches!(state.status, VideoStatus::Starting | VideoStatus::Waiting) {
            state.status = VideoStatus::Stopping;
            // Silence playback immediately, even if the control worker is waiting for HTTP.
            if let Some(audio) = &state.audio {
                audio.set_muted(true);
            }
            let _ = self.control.send(Control::Stop(Ok(())));
        }
    }

    /// Hand off the join when another device command must wait for stream cleanup.
    pub fn stop_and_take_worker(&mut self) -> Option<JoinHandle<()>> {
        self.stop();
        self.worker.take()
    }

    /// Wait for device cleanup during application exit. Ordinary UI actions use stop().
    pub fn shutdown(&mut self) {
        if let Some(worker) = self.stop_and_take_worker() {
            let _ = worker.join();
        }
    }
}

impl Drop for LiveVideo {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(
    client: &UltimateClient,
    host: &str,
    state: &Mutex<State>,
    waker: &Waker,
    signal: mpsc::Receiver<Control>,
    bind_audio: BindAudio,
) -> Result<(), String> {
    // One firmware video destination per Ultimate. Keep ownership through the stop reply.
    let _lease = client
        .video_stream
        .try_lock()
        .map_err(|_| "A live preview is already using this Ultimate.".to_string())?;
    let Some(receiver) = start_stream(client, "video", state, false, |multicast| {
        let receiver = if multicast {
            VideoReceiver::bind_multicast(host, waker.clone())
        } else {
            VideoReceiver::bind(host, waker.clone())
        }?;
        Ok((receiver.endpoint, receiver))
    })?
    else {
        return Ok(());
    };
    let multicast = receiver.destination().ip().is_multicast();
    {
        let mut state = state.lock().unwrap();
        state.receiver = Some(receiver);
        if state.status == VideoStatus::Starting {
            state.status = VideoStatus::Waiting;
        }
    }
    waker.wake();
    const FIRST_RETRY: Duration = Duration::from_secs(3);
    let mut delay = FIRST_RETRY;
    let update_audio = || {
        let audio = replace_audio(client, host, state, waker, multicast, bind_audio);
        let mut state = state.lock().unwrap();
        state.audio_error = match audio {
            Ok(Some(receiver)) => {
                receiver.set_replay(state.replay.clone());
                receiver.set_recording(state.recording.clone());
                receiver.set_latency_profile(state.profile);
                receiver.set_ntsc(state.ntsc);
                receiver.set_hum(state.hum);
                receiver.set_playback(state.playback);
                receiver.set_muted(state.effective_mute());
                state.audio = Some(receiver);
                None
            }
            Ok(None) => None,
            Err(error) => Some(error),
        };
        state.audio_connecting = false;
        drop(state);
        waker.wake();
    };
    update_audio();

    let mut debug: Option<sid::Listener> = None;
    let mut native = false;
    let mut probing = false;
    let mut tracking = false;
    let mut armed:Option<mpsc::Sender<Result<(),String>>>=None;
    let mut publish_history=Instant::now();
    let mut sid_wake = Instant::now();
    let mut audio_check = Instant::now() + delay;
    let mut result = loop {
        // While on the bus stream the control worker also consumes datagrams.
        // The socket timeout bounds the wait for a stop or restore command.
        let mut failure = None;
        let mut completed = None;
        let event = if let Some(listener) = &mut debug {
            match signal.try_recv() {
                Ok(command) => Ok(command),
                Err(mpsc::TryRecvError::Disconnected) => break Ok(()),
                Err(mpsc::TryRecvError::Empty) if Instant::now() >= audio_check =>
                    Err(mpsc::RecvTimeoutError::Timeout),
                Err(mpsc::TryRecvError::Empty) => match listener.receive() {
                    Ok(snapshot) => {
                        if let Some(snapshot) = snapshot {
                            let mut shared = state.lock().unwrap();
                            if tracking && shared.tracking.enabled() && Instant::now()>=publish_history
                                && let Some(h)=listener.history() {
                                shared.tracking=freeze_probe::Tracking::Active(Box::new(h.clone()));
                                if let freeze_probe::Status::Complete(r)=&mut shared.probe {
                                    r.history=Some(Box::new(h.clone()));
                                }
                                if let Some(tx)=armed.take(){let _=tx.send(Ok(()));}
                                publish_history=Instant::now()+Duration::from_millis(150);
                            }
                            if matches!(shared.sid, SidStatus::Starting | SidStatus::Active(_)) {
                                let snapshot = SidSnapshot { ntsc: shared.ntsc, ..snapshot };
                                shared.sid = SidStatus::Active(snapshot);
                                if shared.sid_samples.len() >= 128 {
                                    shared.sid_samples.pop_front();
                                }
                                shared.sid_samples.push_back((Instant::now(), snapshot));
                            }
                            drop(shared);
                            if Instant::now() >= sid_wake {
                                sid_wake = Instant::now() + Duration::from_millis(32);
                                waker.wake();
                            }
                        }
                        if let Some(report) = listener.report() {
                            if report.elapsed >= freeze_probe::WINDOW {
                                let mut result=report.clone();
                                result.history=listener.history().cloned().map(Box::new);
                                completed = Some(result);
                                Ok(Control::Probe(false))
                            } else {
                                if snapshot.is_some() {
                                    let mut shared = state.lock().unwrap();
                                    if shared.probe.busy() {
                                        shared.probe = freeze_probe::Status::Running(report.clone());
                                    }
                                }
                                continue;
                            }
                        } else {
                            continue;
                        }
                    }
                    Err(error) => {
                        failure = Some(error);
                        Ok(Control::Sid(false))
                    }
                }
            }
        } else {
            signal.recv_timeout(delay)
        };
        match event {
            Ok(command @ (Control::Sid(_) | Control::Probe(_) | Control::Track(..))) => {
                use freeze_probe::Status;
                let change_tracking=matches!(command,Control::Track(..));
                let was_native = native;
                let was_probing = probing;
                match command {
                    Control::Sid(enable) => native = enable,
                    Control::Probe(enable) => probing = enable,
                    Control::Track(enable,ack) => {
                        tracking=enable;
                        armed=ack;
                        publish_history=Instant::now();
                    }
                    _ => unreachable!(),
                }
                if debug.is_none() && (native || probing || tracking) {
                    let start = || {
                        let config: serde_json::Value = client.get("configs/Data%20Streams")?;
                        let value = &config["Data Streams"]["Debug Stream Mode"];
                        if value.as_str().or_else(|| value["current"].as_str()) != Some("6510 Only") {
                            return Err("Set Data Streams → Debug Stream Mode to 6510 Only on the Ultimate.".into());
                        }
                        start_stream(client, "debug", state, multicast, |multi| sid::Listener::bind(host, multi))
                    };
                    match start() {
                        Ok(Some(listener)) => {
                            debug = Some(listener);
                            audio_check = Instant::now() + delay;
                        }
                        Ok(None) => continue,
                        Err(error) => failure = Some(error),
                    }
                }
                if let Some(listener) = &mut debug && was_probing != probing {
                    listener.set_probe(probing);
                }
                if change_tracking && let Some(listener)=&mut debug {
                    listener.track(tracking);
                }
                // SID, timed scans and continuous tracking share one destination.
                if (failure.is_some() || (!native && !probing && !tracking)) && debug.take().is_some()
                    && let Err(error) = stop_stream(client, "debug", Ok(())) {
                    failure = Some(error);
                }
                let mut shared = state.lock().unwrap();
                if let Some(error) = failure {
                    if tracking || change_tracking {
                        if let Some(tx)=armed.take(){let _=tx.send(Err(error.clone()));}
                        shared.tracking=freeze_probe::Tracking::Failed(error.clone());
                        tracking=false;
                    }
                    if was_native || native { shared.sid = SidStatus::Failed(error.clone()); }
                    if was_probing || probing { shared.probe = Status::Failed(error); }
                    native = false;
                    probing = false;
                } else {
                    if !native && was_native { shared.sid = SidStatus::Off; }
                    if let Some(mut report) = completed && shared.probe.busy() {
                        if let Some(previous) = shared.baseline.take() {
                            report.compare(&previous);
                        }
                        shared.probe = Status::Complete(report);
                    }
                }
                drop(shared);
                waker.wake();
                continue;
            }
            Ok(Control::RestoredVic(vic, sent, ack)) => {
                if tracking && sent.elapsed() < Duration::from_secs(1) && let Some(h) = debug.as_mut().and_then(|l| l.history_mut()) {
                    h.sync_restored_vic(&vic);
                    let mut shared = state.lock().unwrap();
                    if shared.tracking.enabled() {
                        shared.tracking = freeze_probe::Tracking::Active(Box::new(h.clone()));
                    }
                }
                let _ = ack.send(());
            }
            Ok(Control::Stop(result)) => break result,
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
            Ok(Control::RestartAudio) => delay = FIRST_RETRY,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut state = state.lock().unwrap();
                if state.status != VideoStatus::Waiting {
                    continue;
                }
                audio_check = Instant::now() + FIRST_RETRY;
                match state.audio_status() {
                    AudioStatus::Playing => {
                        delay = FIRST_RETRY;
                        continue;
                    }
                    AudioStatus::Waiting => continue,
                    AudioStatus::Failed(_) | AudioStatus::Stalled => state.audio_connecting = true,
                }
                delay = (delay * 2).min(Duration::from_secs(30));
            }
        }
        if state.lock().unwrap().status == VideoStatus::Waiting {
            waker.wake();
            update_audio();
            audio_check = Instant::now() + delay;
        }
    };
    if debug.is_some() {
        drop(debug);
        result = stop_stream(client,"debug",result);
    }
    let video = state.lock().unwrap().receiver.take();
    drop(video);
    result = stop_audio(client, state, result);
    stop_stream(client, "video", result)
}

fn replace_audio(
    client: &UltimateClient,
    host: &str,
    state: &Mutex<State>,
    waker: &Waker,
    multicast: bool,
    bind_audio: BindAudio,
) -> Result<Option<AudioReceiver>, String> {
    // Retain ownership on a failed stop so a retry or viewer close can clean up.
    if state.lock().unwrap().audio.is_some() {
        stop_stream(client, "audio", Ok(()))?;
        let previous = {
            let mut state = state.lock().unwrap();
            let previous = state.audio.take();
            if let Some(audio) = &previous {
                state.previous_underruns += audio.diagnostics().underruns;
            }
            previous
        };
        drop(previous);
    }
    start_stream(client, "audio", state, multicast, |multicast| {
        let receiver = bind_audio(host, multicast, waker.clone())?;
        // Packets can arrive before the firmware acknowledges the start.
        receiver.set_muted(true);
        Ok((receiver.endpoint, receiver))
    })
}

fn receiver_unresolved(error: &ReplyError) -> bool {
    matches!(&error.kind, ReplyKind::Firmware { status: 404, errors }
        if matches!(errors.as_slice(), [e] if e == "Network Host Resolve Error"))
}

fn start_stream<R>(
    client: &UltimateClient,
    stream: &str,
    state: &Mutex<State>,
    mut multicast: bool,
    bind: impl Fn(bool) -> Result<(Endpoint, R), String>,
) -> Result<Option<R>, String> {
    let stopping = || state.lock().unwrap().status == VideoStatus::Stopping;
    while !stopping() {
        let (endpoint, receiver) = bind(multicast)?;
        if stopping() {
            break;
        }
        let start = || client.set_stream(stream, Some(endpoint.destination));
        let result = start();
        #[cfg(target_os = "linux")]
        let result = if !multicast && matches!(stream, "video" | "audio") {
            let mut reply = result;
            // Connect timed out before sending HTTP. Never replay a write or response timeout.
            if reply.as_ref().is_err_and(|e| e.kind == ReplyKind::ConnectTimeout) {
                if stopping() {
                    break;
                }
                reply = start();
            }
            if reply.as_ref().is_err_and(receiver_unresolved) {
                // Firmware 1.2.1 can still serve FTP and HTTP after losing the
                // wired return path. Send one echo from the receiver IP. If
                // Linux disallows ping, keep the same bounded direct retry.
                if stopping() {
                    break;
                }
                let _ = endpoint.ping_peer();
                thread::sleep(Duration::from_millis(250));
                if stopping() {
                    break;
                }
                reply = start();
            }
            reply
        } else {
            result
        };
        match result {
            Ok(()) => return Ok(Some(receiver)),
            Err(error) if !multicast && receiver_unresolved(&error) => {
                multicast = true;
            }
            Err(error) if error.kind == ReplyKind::Incomplete => {
                // A truncated acknowledgement leaves the device's sender state unknown.
                return stop_stream(client, stream, Err(error.message)).map(|()| None);
            }
            Err(error) => return Err(error.message),
        }
    }
    Ok(None)
}

fn stop_audio(
    client: &UltimateClient,
    state: &Mutex<State>,
    result: Result<(), String>,
) -> Result<(), String> {
    let audio = state.lock().unwrap().audio.take();
    if let Some(receiver) = audio {
        drop(receiver);
        stop_stream(client, "audio", result)
    } else {
        result
    }
}

fn stop_stream(
    client: &UltimateClient,
    stream: &str,
    result: Result<(), String>,
) -> Result<(), String> {
    match client.set_stream(stream, None) {
        Ok(()) => result,
        Err(error) => {
            let stop_error = format!(
                "Could not confirm stopping the Ultimate {stream} stream: {}",
                error.message
            );
            match result {
                Ok(()) => Err(stop_error),
                Err(cause) => Err(format!("{cause}. {stop_error}")),
            }
        }
    }
}

impl UltimateClient {
    fn set_stream(
        &self,
        stream: &str,
        destination: Option<SocketAddrV4>,
    ) -> Result<(), ReplyError> {
        let url = match destination {
            Some(address) => format!("{}/streams/{stream}:start?ip={address}", self.base),
            None => format!("{}/streams/{stream}:stop", self.base),
        };
        let request = self
            .headers(self.agent.put(url))
            .config()
            .timeout_global(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(4)))
            .timeout_recv_body(Some(Duration::from_secs(4)))
            .build();
        let reply = request.send_empty();
        #[cfg(target_os = "linux")]
        if let Err(e @ ureq::Error::Timeout(ureq::Timeout::Connect)) = &reply {
            return Err(ReplyError {
                message: format!("Ultimate HTTP request failed: {e}"),
                kind: ReplyKind::ConnectTimeout,
            });
        }
        parse_response::<serde::de::IgnoredAny>(reply).map(|_| ())
    }
}
