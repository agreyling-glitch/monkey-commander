//! Ordered keyboard input for one captured Ultimate. Firmware's input state is
//! shared with other REST clients, so cleanup releases just our keyboard inputs.
use super::{ReplyError, ReplyKind, UltimateClient, parse_response};
use monkey_commander_core::Waker;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const QUEUE_LIMIT: usize = 128;
const NAMED_MATRIX_KEYS: &[&str] = &[
    "inst_del",
    "return",
    "cursor_left_right",
    "f7",
    "f1",
    "f3",
    "f5",
    "cursor_up_down",
    "left_shift",
    "right_shift",
    "plus",
    "minus",
    "period",
    "colon",
    "at",
    "comma",
    "pound",
    "star",
    "semicolon",
    "clr_home",
    "equals",
    "arrow_up",
    "slash",
    "arrow_left",
    "ctrl",
    "space",
    "commodore",
    "run_stop",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyEvent {
    Press(Vec<&'static str>),
    Release(Vec<&'static str>),
    Tap(Vec<&'static str>),
}

impl KeyEvent {
    fn inputs(&self) -> &[&'static str] {
        match self {
            Self::Press(names) | Self::Release(names) | Self::Tap(names) => names,
        }
    }

    fn transition(&self) -> &'static str {
        match self {
            Self::Press(_) => "press",
            Self::Release(_) => "release",
            Self::Tap(_) => "tap",
        }
    }

    // The KERNAL scans its keyboard once per video frame. Separating both
    // transitions also makes two quick presses of the same key observable.
    fn dwell(&self) -> Duration {
        Duration::from_millis(match self {
            Self::Press(_) => 40,
            Self::Release(_) => 22,
            Self::Tap(_) => 80, // Firmware may acknowledge a queued tap before it plays.
        })
    }

    fn valid(&self) -> bool {
        let names = self.inputs();
        if names == ["restore"] {
            return matches!(self, Self::Tap(_));
        }
        (1..=8).contains(&names.len())
            && names.iter().enumerate().all(|(i, key)| {
                !names[..i].contains(key)
                    && (matches!(key.as_bytes(), [b'a'..=b'z' | b'0'..=b'9'])
                        || NAMED_MATRIX_KEYS.contains(key))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyboardStatus {
    Active,
    Releasing,
    Stopped,
    Failed(String),
}

struct State {
    status: KeyboardStatus,
    events: VecDeque<KeyEvent>,
    release_pending: bool,
    error: Option<String>,
}

enum Work {
    Input(KeyEvent),
    ReleaseHeld,
}

struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}

impl Queue {
    fn next(&self, ready_at: Instant) -> Option<Work> {
        let mut state = self.state.lock().unwrap();
        while state.status == KeyboardStatus::Active {
            if std::mem::take(&mut state.release_pending) {
                return Some(Work::ReleaseHeld);
            } else if state.events.is_empty() {
                state = self.changed.wait(state).unwrap();
            } else if let Some(delay) = ready_at.checked_duration_since(Instant::now()) {
                state = self.changed.wait_timeout(state, delay).unwrap().0;
            } else {
                return state.events.pop_front().map(Work::Input);
            }
        }
        None
    }

    fn stop(&self, state: &mut State) {
        if state.status == KeyboardStatus::Active {
            state.status = KeyboardStatus::Releasing;
            state.events.clear();
            self.changed.notify_one();
        }
    }
}

pub struct Keyboard {
    queue: Arc<Queue>,
    worker: Option<JoinHandle<()>>,
}

impl Keyboard {
    pub fn start(client: Arc<UltimateClient>, waker: Waker) -> Result<Self, String> {
        let queue = Arc::new(Queue {
            state: Mutex::new(State {
                status: KeyboardStatus::Active,
                events: VecDeque::new(),
                release_pending: false,
                error: None,
            }),
            changed: Condvar::new(),
        });
        let shared = Arc::clone(&queue);
        let worker = thread::Builder::new()
            .name("ultimate-keyboard".into())
            .spawn(move || {
                let result = run(&client, &shared);
                let mut state = shared.state.lock().unwrap();
                state.status = match result {
                    Err(e) => KeyboardStatus::Failed(e),
                    Ok(()) => state
                        .error
                        .take()
                        .map_or(KeyboardStatus::Stopped, KeyboardStatus::Failed),
                };
                state.events.clear();
                drop(state);
                waker.wake();
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            queue,
            worker: Some(worker),
        })
    }

    /// Enqueue one physical transition or a self-releasing tap. The HTTP worker
    /// paces and sends events without blocking the desktop event loop.
    pub fn send(&self, event: KeyEvent) -> Result<(), String> {
        let mut state = self.queue.state.lock().unwrap();
        if state.status != KeyboardStatus::Active {
            return Err("C64 keyboard capture is inactive.".into());
        }
        let error = if !event.valid() {
            "Unsupported C64 keyboard input."
        } else if state.events.len() >= QUEUE_LIMIT {
            "C64 keyboard input could not keep up. Capture stopped."
        } else {
            state.events.push_back(event);
            self.queue.changed.notify_one();
            return Ok(());
        };
        state.error = Some(error.into());
        self.queue.stop(&mut state);
        Err(error.into())
    }

    pub fn status(&self) -> KeyboardStatus {
        self.queue.state.lock().unwrap().status.clone()
    }

    /// Discard old input and release held keys before processing a new focus visit.
    pub fn release_inputs(&self) {
        let mut state = self.queue.state.lock().unwrap();
        state.events.clear();
        state.release_pending = true;
        self.queue.changed.notify_one();
    }

    pub fn stop(&self) {
        self.queue.stop(&mut self.queue.state.lock().unwrap());
    }

    pub fn shutdown(&mut self) {
        self.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(client: &UltimateClient, queue: &Queue) -> Result<(), String> {
    // This guard also retains any keys whose cleanup could not be confirmed,
    // so recapturing the same connected device first releases those keys.
    let mut held = client
        .keyboard_held
        .try_lock()
        .map_err(|_| "Another keyboard capture is active on this Ultimate.".to_string())?;
    release_held(client, &mut held)?;
    let mut ready_at = Instant::now();
    let mut result = Ok(());
    while let Some(work) = queue.next(ready_at) {
        let (transition, dwell) = match work {
            Work::Input(event) => {
                let dwell = event.dwell();
                (apply(client, event, &mut held), dwell)
            }
            Work::ReleaseHeld => (release_held(client, &mut held), Duration::ZERO),
        };
        if let Err(error) = transition {
            queue.stop(&mut queue.state.lock().unwrap());
            result = Err(error);
            break;
        }
        ready_at = Instant::now() + dwell;
    }
    if let Err(cleanup) = release_held(client, &mut held) {
        return Err(match result {
            Err(error) => format!("{error} {cleanup}"),
            Ok(()) => cleanup,
        });
    }
    result
}

fn apply(
    client: &UltimateClient,
    mut event: KeyEvent,
    held: &mut Vec<&'static str>,
) -> Result<(), String> {
    match &mut event {
        KeyEvent::Press(keys) => keys.retain(|key| !held.contains(key)),
        KeyEvent::Release(keys) => keys.retain(|key| held.contains(key)),
        KeyEvent::Tap(_) => {}
    }
    if event.inputs().is_empty() {
        return Ok(());
    }
    let ack = post(client, std::slice::from_ref(&event));
    match (&event, &ack) {
        (KeyEvent::Press(keys), Ok(())) => held.extend(keys),
        // A cut connection (or invalid reply) doesn't establish whether our
        // press was applied. Include it in the targeted release, never replay it.
        (KeyEvent::Press(keys), Err(e)) if !matches!(e.kind, ReplyKind::Firmware { .. }) => {
            held.extend(keys)
        }
        (KeyEvent::Release(keys), Ok(())) => held.retain(|key| !keys.contains(key)),
        _ => {}
    }
    ack.map_err(|e| e.message)
}

fn release_held(client: &UltimateClient, held: &mut Vec<&'static str>) -> Result<(), String> {
    if held.is_empty() {
        return Ok(());
    }
    let events: Vec<_> = held
        .chunks(8)
        .map(|keys| KeyEvent::Release(keys.to_vec()))
        .collect();
    post(client, &events)
        .map_err(|e| format!("Could not confirm releasing C64 keys: {}", e.message))?;
    held.clear();
    Ok(())
}

pub(super) fn post(client: &UltimateClient, events: &[KeyEvent]) -> Result<(), ReplyError> {
    let events: Vec<_> = events
        .iter()
        .map(|event| {
            serde_json::json!({
                "kind": "keyboard", "inputs": event.inputs(), "transition": event.transition()
            })
        })
        .collect();
    // Ordinary typing sends a single event. Even releasing the entire C64
    // matrix takes at most eight events, well within the 4 KiB firmware limit.
    let body = serde_json::json!({ "events": events }).to_string();
    let request = client
        .headers(client.agent.post(format!("{}/machine:input", client.base)))
        .header("Content-Type", "application/json")
        .config()
        .timeout_global(Some(Duration::from_secs(3)))
        .build();
    parse_response::<serde::de::IgnoredAny>(request.send(body.as_bytes()))?;
    Ok(())
}
