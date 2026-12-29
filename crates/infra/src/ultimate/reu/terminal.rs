//! The Remote Menu is a stream of screen updates. A quiet socket only gives
//! us a chance to check the expected response. Never resend a navigation key.
use super::*;

pub(super) const TITLE: &str = "Save REU memory as..";
pub(super) const FIELD: &str = "\x1b[13;19Hmemory\x1b[13;25H";
pub(super) const TEMP_ROW: &str = "\x1b[24;1H/Temp/ ";
const LIMIT: usize = 256 * 1024;

#[derive(Clone, Copy)]
pub(super) enum Expected<'a> {
    Browser,
    RootRow,
    Temp,
    Row(&'a str),
    Submenu,
    Filename,
    Echo(&'a str),
    Saved(u64),
}

impl Expected<'_> {
    fn marker(self) -> &'static str {
        match self {
            Self::Browser => "remote browser header and selection",
            Self::RootRow => "browser selection",
            Self::Temp => "/Temp path",
            Self::Row(_) => "action selection",
            Self::Submenu => "REU submenu",
            Self::Filename => "filename title, memory field and cursor",
            Self::Echo(_) => "filename digits and cursor",
            Self::Saved(_) => "saved byte count",
        }
    }

    // A closed socket can deliver data and EOF back to back, before the
    // usual idle check. Never classify a conflicting screen as a timeout.
    fn interrupted(self, bytes: &[u8], error: CaptureError) -> CaptureError {
        if bytes.is_empty() {
            return error;
        }
        let screen = String::from_utf8_lossy(bytes);
        match self.complete(&screen) {
            Err(reason) => CaptureError::Stop(reason),
            Ok(true) => error,
            Ok(false) => {
                let partial = match self {
                    Self::Filename => screen.contains(TITLE) || TITLE.starts_with(screen.as_ref()),
                    Self::Browser => screen.contains("*** C64 Ultimate "),
                    Self::Row(_) | Self::Submenu | Self::RootRow => screen.contains("\x1b[0;37;1m"),
                    Self::Temp => screen.contains("\x1b[24;1H"),
                    Self::Echo(_) => true,
                    Self::Saved(_) => false,
                };
                if partial {
                    error
                } else {
                    CaptureError::Stop(UNEXPECTED.into())
                }
            }
        }
    }

    // Only a partial response may wait for more data. A conflicting
    // selection, dialog or echo cannot be repaired by a later repaint.
    fn complete(self, s: &str) -> Result<bool> {
        if s.is_empty() {
            return Ok(false);
        }
        if s.to_ascii_lowercase().contains("overwrite")
            || s.contains("Error")
                && matches!(self, Self::Filename | Self::Echo(_) | Self::Saved(_))
        {
            return Err("Unexpected error or overwrite dialog.".into());
        }
        match self {
            Self::Browser | Self::RootRow | Self::Row(_) | Self::Submenu => {
                let root = matches!(self, Self::Browser | Self::RootRow);
                let Some(label) = highlight(s, root)? else {
                    return Ok(false);
                };
                let expected = match self {
                    Self::Row(name) => name,
                    Self::Submenu => "Reset C64",
                    Self::Browser => {
                        return Ok(s.contains("*** C64 Ultimate ")
                            && s.contains("*** Remote ***")
                            && s.contains("F7=Help"));
                    }
                    _ => return Ok(true),
                };
                if !expected.starts_with(&label) {
                    return Err(UNEXPECTED.into());
                }
                Ok(label == expected && (!matches!(self, Self::Submenu) || s.contains(SAVE)))
            }
            Self::Temp => Ok(s.contains(TEMP_ROW)),
            Self::Filename => {
                if s.matches(TITLE).count() > 1 || s.contains(FIELD) && !s.ends_with(FIELD) {
                    return Err("Unexpected REU filename prompt.".into());
                }
                Ok(s.contains(TITLE) && s.ends_with(FIELD))
            }
            Self::Echo(digits) => echo_complete(s, digits),
            Self::Saved(size) => {
                if s.matches("Bytes saved:").count() > 1 {
                    return Err("Ambiguous save confirmation.".into());
                }
                let Some((_, count)) = s.split_once("Bytes saved: ") else {
                    return Ok(false);
                };
                let expected = format!("{size} ");
                if count.starts_with(&expected) {
                    return Ok(true);
                }
                if expected.starts_with(count) {
                    return Ok(false);
                }
                Err("The Ultimate reported an unexpected REU byte count.".into())
            }
        }
    }
}

pub(super) fn echo_complete(mut rest: &str, digits: &str) -> Result<bool> {
    for (i, digit) in digits.chars().enumerate() {
        if rest.is_empty() {
            return Ok(false);
        }
        rest = rest
            .strip_prefix(digit)
            .ok_or("Unexpected filename echo.")?
            .trim_start_matches(' ');
        let cursor = format!("\x1b[13;{}H", 26 + i);
        if rest.len() < cursor.len() && cursor.starts_with(rest) {
            return Ok(false);
        }
        rest = rest
            .strip_prefix(&cursor)
            .ok_or("Unexpected filename cursor.")?;
    }
    if !rest.is_empty() {
        return Err("Unexpected response while naming the REU file.".into());
    }
    Ok(true)
}

pub(super) struct Terminal(pub(super) TcpStream, crate::ultimate::access::Activity);

impl Terminal {
    pub(super) fn connect(site: &Site) -> Capture<Self> {
        let activity = crate::ultimate::access::begin().map_err(|e| e.to_string())?;
        let timeout = Duration::from_secs(4);
        let socket = (site.host.as_str(), 23)
            .to_socket_addrs()
            .map_err(CaptureError::network)?
            .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())
            .ok_or_else(|| {
                CaptureError::Transient("Cannot connect to Telnet Remote Menu on port 23.".into())
            })?;
        socket
            .set_write_timeout(Some(timeout))
            .map_err(|e| e.to_string())?;
        socket
            .set_read_timeout(Some(Duration::from_millis(180)))
            .map_err(|e| e.to_string())?;
        Ok(Self(socket, activity))
    }

    pub(super) fn exchange(
        &mut self,
        keys: &str,
        expected: Expected<'_>,
        monitor: &Monitor<'_>,
    ) -> Capture<String> {
        monitor.check()?;
        self.0
            .write_all(keys.as_bytes())
            .map_err(CaptureError::network)?;
        self.receive(expected, monitor)
    }

    pub(super) fn receive(
        &mut self,
        expected: Expected<'_>,
        monitor: &Monitor<'_>,
    ) -> Capture<String> {
        let timeout = if matches!(expected, Expected::Saved(_)) {
            60
        } else {
            5
        };
        read_response(&mut self.0, expected, monitor, Duration::from_secs(timeout))
    }
}

fn read_response(
    reader: &mut impl Read,
    expected: Expected<'_>,
    monitor: &Monitor<'_>,
    timeout: Duration,
) -> Capture<String> {
    let start = Instant::now();
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    let mut checked = 0;
    let result = loop {
        // After submission, allow the firmware to finish and clean up its file.
        if !matches!(expected, Expected::Saved(_)) {
            monitor.check()?;
        }
        if start.elapsed() >= timeout {
            break Err(CaptureError::Transient("Remote menu timed out.".into()));
        }
        match reader.read(&mut buffer) {
            Ok(0) => break Err(CaptureError::Transient("Remote menu disconnected.".into())),
            Ok(n) => {
                if bytes.len() + n > LIMIT {
                    break Err("Remote menu response too large.".into());
                }
                bytes.extend_from_slice(&buffer[..n]);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                if bytes.len() == checked {
                    continue;
                }
                checked = bytes.len();
                let screen = String::from_utf8_lossy(&bytes);
                match expected.complete(&screen) {
                    Ok(true) => break Ok(screen.into_owned()),
                    Ok(false) => continue,
                    Err(reason) => break Err(CaptureError::Stop(reason)),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => break Err(CaptureError::network(e)),
        }
    };
    let result = result.map_err(|e| match e {
        CaptureError::Transient(_) => expected.interrupted(&bytes, e),
        _ => e,
    });
    let status = if result.is_ok() {
        "received"
    } else {
        "missing or invalid"
    };
    let detail = format!(
        "{} bytes in {} ms · {} {status}",
        bytes.len(),
        start.elapsed().as_millis(),
        expected.marker()
    );
    monitor.diagnostic(detail.clone());
    result.map_err(|e| e.context(&detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn reu_delayed_filename_keeps_reading_without_replaying_enter() {
        for delay in [240, 450] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut terminal =
                Terminal(TcpStream::connect(listener.local_addr().unwrap()).unwrap(),crate::ultimate::access::begin().unwrap());
            terminal
                .0
                .set_read_timeout(Some(Duration::from_millis(180)))
                .unwrap();
            let (mut peer, _) = listener.accept().unwrap();
            let sender = std::thread::spawn(move || {
                peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut key = [0];
                peer.read_exact(&mut key).unwrap();
                assert_eq!(key, [13]);
                peer.write_all(TITLE.as_bytes()).unwrap();
                std::thread::sleep(Duration::from_millis(delay));
                peer.write_all(FIELD.as_bytes()).unwrap();
                assert_eq!(peer.read(&mut key).unwrap(), 0);
            });
            let reply = terminal
                .exchange("\r", Expected::Filename, &Monitor::default())
                .unwrap();
            assert_eq!(reply, format!("{TITLE}{FIELD}"));
            drop(terminal);
            sender.join().unwrap();
        }
    }

    #[test]
    fn reu_fragmented_cursor_echo_and_save_count_wait_for_completion() {
        for (expected, text) in [
            (Expected::Echo("12"), "1   \x1b[13;26H2  \x1b[13;27H"),
            (
                Expected::Saved(131072),
                "Saving REU... Bytes saved: 131072 ",
            ),
            (
                Expected::Filename,
                "Save REU memory as..\x1b[13;19Hmemory\x1b[13;25H",
            ),
        ] {
            for i in 0..text.len() {
                assert!(!expected.complete(&text[..i]).unwrap());
            }
            assert!(expected.complete(text).unwrap());
        }
        assert!(
            Expected::Saved(131072)
                .complete("Bytes saved: 131071 ")
                .is_err()
        );
        assert!(Expected::Echo("12").complete("1 \x1b[13;28H").is_err());
        assert!(
            Expected::Filename
                .complete(&format!("Overwrite?{TITLE}{FIELD}"))
                .is_err()
        );
        assert!(
            Expected::Filename
                .complete(&format!("{TITLE}{FIELD}extra"))
                .is_err()
        );
        let row = "\x1b[4;2H\x1b[0;37;1m\x1b[27mSave REU Memory";
        assert!(Expected::Row(SAVE).complete(&row.repeat(2)).is_err());
        assert!(Expected::Row("Reset C64").complete(row).is_err());
    }

    #[test]
    fn reu_disconnect_rejects_unrecognized_prompts_but_retries_partial_fields() {
        for (input, retry) in [
            ("Overwrite?", false),
            ("Unexpected dialog", false),
            (TITLE, true),
            ("", true),
        ] {
            let err = read_response(
                &mut input.as_bytes(),
                Expected::Filename,
                &Monitor::default(),
                Duration::from_secs(1),
            )
            .unwrap_err();
            assert_eq!(matches!(err, CaptureError::Transient(_)), retry);
        }
    }

    #[test]
    fn reu_diagnostics_do_not_expose_screen_text() {
        let mut input = &b"private directory name"[..];
        let err = read_response(
            &mut input,
            Expected::Filename,
            &Monitor::default(),
            Duration::from_secs(1),
        )
        .unwrap_err();
        let msg = String::from(err);
        assert!(msg.contains("22 bytes") && msg.contains("ms") && msg.contains("cursor"));
        assert!(!msg.contains("private"));
    }
}
