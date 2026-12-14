//! The Ultimate acknowledges SID launches but has no playback-position endpoint.
//! Track the last acknowledged song per client, serialized with other launches.
use super::{MediaAction, MediaSource, Ordering, SidControl, UltimateClient, keyboard};
use std::{io::Read, time::Duration};

#[derive(Clone)]
pub(super) struct Subtunes {
    source: MediaSource,
    current: u16,
    count: u16,
    ssl: Option<Vec<u8>>,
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
        let state = if action == MediaAction::PlaySid {
            Subtunes::from_source(source, header)
        } else {
            None
        };
        if let Some(sid) = &state {
            self.play_selected(sid, None)?;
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
