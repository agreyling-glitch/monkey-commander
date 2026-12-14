//! Receive the Ultimate's video and stereo audio until the user leaves the preview.
use super::audio::{AudioReceiver, AudioStatus, Playback};
use super::video::{IndexedFrame, VideoFrame, VideoReceiver};
use super::{ReplyError, ReplyKind, UltimateClient, parse_response};
use monkey_commander_core::Waker;
use std::net::SocketAddrV4;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoStatus {
    Starting,
    Waiting,
    Stopping,
    Stopped,
    Failed(String),
}

struct State {
    status: VideoStatus,
    receiver: Option<VideoReceiver>,
    audio: Option<AudioReceiver>,
    audio_error: Option<String>,
    audio_connecting: bool,
    playback: Playback,
    ntsc: bool,
    replay: Option<super::recording::Replay>,
    recording: Option<super::recording::Input>,
}

enum Control {
    Stop(Result<(), String>),
    RestartAudio,
}

impl State {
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
        let state = Arc::new(Mutex::new(State {
            status: VideoStatus::Starting,
            receiver: None,
            audio: None,
            audio_error: None,
            audio_connecting: true,
            playback: Playback::default(),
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
                let mut state = shared.lock().unwrap();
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

    pub fn is_multicast(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .receiver
            .as_ref()
            .is_some_and(|receiver| receiver.destination().ip().is_multicast())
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

    pub fn set_playback(&self, settings: Playback) {
        let mut state = self.state.lock().unwrap();
        state.playback = settings;
        if let Some(audio) = &state.audio {
            audio.set_playback(settings);
            audio.set_muted(settings.muted || state.status == VideoStatus::Stopping);
        }
    }

    pub fn levels(&self) -> [f32; 2] {
        self.state.lock().unwrap().audio.as_ref().map_or([0.; 2], AudioReceiver::levels)
    }

    pub fn set_muted(&self, muted: bool) {
        let mut state = self.state.lock().unwrap();
        state.playback.muted = muted;
        if let Some(audio) = &state.audio {
            audio.set_muted(muted);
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
        Ok((receiver.destination(), receiver))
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
                receiver.set_ntsc(state.ntsc);
                receiver.set_playback(state.playback);
                receiver.set_muted(state.playback.muted || state.status == VideoStatus::Stopping);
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

    let mut result = loop {
        match signal.recv_timeout(delay) {
            Ok(Control::Stop(result)) => break result,
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
            Ok(Control::RestartAudio) => delay = FIRST_RETRY,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut state = state.lock().unwrap();
                if state.status != VideoStatus::Waiting {
                    continue;
                }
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
        }
    };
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
        let previous = state.lock().unwrap().audio.take();
        drop(previous);
    }
    start_stream(client, "audio", state, multicast, |multicast| {
        let receiver = bind_audio(host, multicast, waker.clone())?;
        // Packets can arrive before the firmware acknowledges the start.
        receiver.set_muted(true);
        Ok((receiver.destination(), receiver))
    })
}

fn start_stream<R>(
    client: &UltimateClient,
    stream: &str,
    state: &Mutex<State>,
    mut multicast: bool,
    bind: impl Fn(bool) -> Result<(SocketAddrV4, R), String>,
) -> Result<Option<R>, String> {
    while state.lock().unwrap().status != VideoStatus::Stopping {
        let (destination, receiver) = bind(multicast)?;
        if state.lock().unwrap().status == VideoStatus::Stopping {
            break;
        }
        match client.set_stream(stream, Some(destination)) {
            Ok(()) => return Ok(Some(receiver)),
            // Firmware 1.2.1 can reject the wired ARP lookup for a reachable PC.
            Err(ReplyError {
                kind:
                    ReplyKind::Firmware {
                        status: 404,
                        errors,
                    },
                ..
            }) if !multicast
                && matches!(errors.as_slice(), [e] if e == "Network Host Resolve Error") =>
            {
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
        parse_response::<serde::de::IgnoredAny>(request.send_empty()).map(|_| ())
    }
}
