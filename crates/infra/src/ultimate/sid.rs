//! The Ultimate acknowledges SID launches but has no playback-position endpoint.
//! Track the last acknowledged song per client, serialized with other launches.
use super::{MediaAction, MediaSource, Ordering, SidControl, UltimateClient, keyboard};
use std::{io::Read, time::{Duration, Instant}};

#[derive(Clone)]
pub(super) struct Subtunes {
    source: MediaSource,
    current: u16,
    count: u16,
    ssl: Option<Vec<u8>>,
    launched: Instant,
    elapsed_from: Option<Instant>,
}

impl Subtunes {
    fn from_source(source: &MediaSource, device_header: &[u8]) -> Option<Self> {
        let header = match source {
            MediaSource::Memory { bytes, .. } => bytes.as_ref(),
            MediaSource::Device(_) => device_header,
            _ => return None,
        };
        if header.len() < 18 || !matches!(&header[..4], b"PSID" | b"RSID") {
            return None;
        }
        let count = u16::from_be_bytes([header[14], header[15]]);
        let current = u16::from_be_bytes([header[16], header[17]]);
        if !(1..=256).contains(&count) || !(1..=count).contains(&current) {
            return None;
        }
        let ssl = crate::hvsc::lookup(header).and_then(|times| times.ssl());
        // The device-path PUT only reads on-device sidecars. Upload the exact
        // FTP bytes as a pair on a match, without creating files on the Ultimate.
        let source = match source {
            MediaSource::Device(path) if ssl.is_some() => MediaSource::Memory {
                path: path.into(),
                bytes: header.into(),
            },
            _ => source.clone(),
        };
        Some(Self {
            source,
            current,
            count,
            ssl,
            launched: Instant::now(),
            elapsed_from: None,
        })
    }

    fn adjacent(&self, control: SidControl) -> u16 {
        if control == SidControl::Next {
            self.current % self.count + 1
        } else if self.current == 1 {
            self.count
        } else {
            self.current - 1
        }
    }
}

impl UltimateClient {
    // Keep a bounded copy so that a renamed, edited or offline local file does
    // not change the music on the next click. Larger uploads retain streaming.
    fn snapshot(source: &MediaSource) -> Option<MediaSource> {
        let MediaSource::Local(path) = source else {
            return None;
        };
        const LIMIT: u64 = crate::hvsc::SID_LIMIT as u64;
        let file = std::fs::File::open(path).ok()?;
        if file.metadata().ok()?.len() > LIMIT {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= LIMIT).then(|| MediaSource::Memory {
            path: path.clone(),
            bytes: bytes.into(),
        })
    }

    pub fn play_device_sid(&self, path: &str, header: &[u8]) -> Result<(), String> {
        self.perform_with_header(
            MediaAction::PlaySid,
            &MediaSource::Device(path.into()),
            header,
        )
    }

    pub(super) fn perform_with_header(
        &self,
        action: MediaAction,
        source: &MediaSource,
        header: &[u8],
    ) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        let snapshot = if action == MediaAction::PlaySid {
            Self::snapshot(source)
        } else {
            None
        };
        let source = snapshot.as_ref().unwrap_or(source);
        let mut state = if action == MediaAction::PlaySid {
            Subtunes::from_source(source, header)
        } else {
            None
        };
        if let Some(sid) = &mut state {
            self.play_selected(sid, None)?;
            sid.launched = Instant::now();
            sid.elapsed_from = Some(sid.launched);
        } else {
            self.perform_media(action, source)?;
        }
        if action == MediaAction::PlaySid {
            *self.subtunes.lock().unwrap() = state;
            self.sid_loaded.store(true, Ordering::Relaxed);
        } else if !matches!(action, MediaAction::Mount { .. }) {
            self.clear_sid();
        }
        Ok(())
    }

    /// Queue launches use the exact bytes reviewed by the user, even for FTP.
    /// Bind to a verified machine and repeat the checks under the launch lock.
    pub fn queue_sid_guard(&self, expected: &str) -> Result<(), String> {
        let details = self.protection_details();
        if details.state != crate::safety::Identity::Verified || details.id.as_deref() != Some(expected) {
            return Err("Verify this Ultimate’s identity in Safe Mode before playing.".into());
        }
        let (mode, _, problem) = crate::safety::status();
        if problem.is_some() {
            return Err("Check the Safe Mode settings before playing the queue.".into());
        }
        if mode == crate::safety::Mode::ReadOnly {
            return Err("Read only prevents queue playback. You can still inspect the queue.".into());
        }
        if self.protected() {
            return Err("The device lock prevents queue playback. Review Safe Mode → Device locks.".into());
        }
        Ok(())
    }

    pub fn play_queue_sid(&self, expected: &str, source: MediaSource, song: u16) -> Result<Instant, String> {
        self.play_checked_sid(expected, source, song, None)
    }

    /// A timed handoff may only replace the exact, uninterrupted launch that armed it.
    /// Check cancellation after the potentially slow identity probe, under the media lock.
    pub fn advance_queue_sid(&self, expected: &str, source: MediaSource, song: u16,
        after: Instant, allowed: &dyn Fn() -> bool) -> Result<Instant, String> {
        self.play_checked_sid(expected, source, song, Some((after, allowed)))
    }

    fn play_checked_sid(&self, expected: &str, source: MediaSource, song: u16,
        timer: Option<(Instant, &dyn Fn() -> bool)>) -> Result<Instant, String> {
        self.queue_sid_guard(expected)?;
        let MediaSource::Memory { ref path, ref bytes } = source else {
            return Err("Review a complete SID file first.".into());
        };
        if bytes.len() > crate::hvsc::SID_LIMIT || MediaAction::for_path(path) != Some(MediaAction::PlaySid) {
            return Err("Select a supported SID file.".into());
        }
        let mut state = Subtunes::from_source(&source, &[])
            .ok_or("This SID has no usable subtune header.")?;
        if !(1..=state.count).contains(&song) {
            return Err("Select a valid subtune.".into());
        }
        let _guard = self.lock_mount_changes()?;
        if crate::safety::device_id(&self.probe_identity()?) != Some(expected) {
            return Err("The Ultimate identity changed. Reconnect the original machine.".into());
        }
        self.queue_sid_guard(expected)?;
        if let Some((after, allowed)) = timer {
            let unchanged = self.sid_session().is_some_and(|(stamp, _, elapsed)| {
                stamp == after && elapsed == Some(after)
            });
            if !unchanged || !allowed() {
                return Err("Playback or protection changed. Auto-advance stopped.".into());
            }
        }
        self.play_selected(&state, Some(song))?;
        let started = Instant::now();
        state.current = song;
        state.launched = started;
        state.elapsed_from = Some(started);
        *self.subtunes.lock().unwrap() = Some(state);
        self.sid_loaded.store(true, Ordering::Relaxed);
        Ok(started)
    }

    pub fn sid_session(&self) -> Option<(Instant, u16, Option<Instant>)> {
        self.subtunes.lock().unwrap().as_ref().map(|s| (s.launched, s.current, s.elapsed_from))
    }

    pub(super) fn forget_sid_elapsed(&self) {
        if let Some(s) = self.subtunes.lock().unwrap().as_mut() { s.elapsed_from = None; }
    }

    fn play_selected(&self, state: &Subtunes, song: Option<u16>) -> Result<(), String> {
        let (MediaSource::Memory { path, bytes }, Some(ssl)) = (&state.source, &state.ssl) else {
            return self.perform_media_with_song(MediaAction::PlaySid, &state.source, song);
        };
        if MediaAction::for_path(path) != Some(MediaAction::PlaySid) {
            return Err("Select a SID file.".into());
        }
        let (content_type, body) = multipart(bytes, ssl);
        let mut request = self.headers(self.agent.post(format!("{}/runners:sidplay", self.base)));
        if let Some(number) = song {
            request = request.query("songnr", number.to_string());
        }
        super::read_response::<serde::de::IgnoredAny>(
            request
                .header("Content-Type", content_type)
                .send(body.as_slice()),
        )?;
        Ok(())
    }

    pub fn sid_has_lengths(&self) -> bool {
        self.subtunes
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|state| state.ssl.is_some())
    }

    pub(super) fn clear_sid(&self) {
        self.sid_loaded.store(false, Ordering::Relaxed);
        *self.subtunes.lock().unwrap() = None;
    }

    pub fn sid_position(&self) -> Option<(u16, u16)> {
        self.subtunes
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| (s.current, s.count))
    }

    // Called with the launch lock held, after the menu guard.
    pub(super) fn change_subtune(
        &self,
        control: SidControl,
        key: &'static str,
    ) -> Result<(), String> {
        let state = self.subtunes.lock().unwrap().clone();
        if let Some(mut state) = state {
            if state.count == 1 {
                return Err("This SID contains only one subtune.".into());
            }
            let next = state.adjacent(control);
            self.play_selected(&state, Some(next))?;
            state.current = next;
            state.elapsed_from = Some(Instant::now());
            *self.subtunes.lock().unwrap() = Some(state);
            return Ok(());
        }
        // Without a readable header, hold the key across several player scans.
        // Attempt release even when the press acknowledgement was lost.
        use keyboard::KeyEvent::{Press, Release};
        let pressed = keyboard::post(self, &[Press(vec![key])]);
        std::thread::sleep(Duration::from_millis(120));
        let released = keyboard::post(self, &[Release(vec![key])]);
        released.map_err(|e| format!("Could not confirm releasing SID key: {}", e.message))?;
        pressed.map_err(|e| e.message)
    }
}

// Firmware reads the two files by position. Use simple ASCII part names even
// when the original filename contains non-ASCII characters or punctuation.
fn multipart(sid: &[u8], ssl: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("mc-{:x}", md5::compute(sid));
    let mut body = Vec::with_capacity(sid.len() + ssl.len() + 400);
    for (name, extension, data) in [("file", "sid", sid), ("songlengths", "ssl", ssl)] {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"tune.{extension}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}
