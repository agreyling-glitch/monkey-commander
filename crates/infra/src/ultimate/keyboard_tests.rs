use super::*;
use crate::ultimate::keyboard::{KeyEvent, Keyboard, KeyboardStatus};
use monkey_commander_core::Waker;
use std::sync::{Arc, mpsc};
use std::time::Instant;

const WAIT: Duration = Duration::from_secs(5);
const OK: &str = r#"{"errors":[]}"#;

fn assert_event(request: Request, transition: &str, inputs: &[&str]) {
    assert_eq!(request.line, "POST /v1/machine:input HTTP/1.1");
    assert_eq!(request.headers["content-type"], "application/json");
    assert_eq!(request.headers["x-password"], "test-password");
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "events": [{"kind":"keyboard", "transition":transition, "inputs":inputs}]
        })
    );
}

#[test]
fn sid_controls_follow_acknowledged_launches_on_their_own_connection() {
    let (client, server) = listener();
    let (other, _unused) = listener();
    let worker = thread::spawn(move || {
        let launch = "PUT /v1/runners:sidplay?file=%2FSD%2FTest%20%231.SID HTTP/1.1";
        assert_eq!(respond(&server, "404 Not Found", r#"{"errors":["No file"]}"#).line, launch);
        assert_eq!(respond(&server, "200 OK", OK).line, launch);
        let settings = "GET /v1/configs/User%20Interface%20Settings/Interface%20Type HTTP/1.1";
        let menu = "GET /v1/machine:menu_screen HTTP/1.1";
        let button = "PUT /v1/machine:menu_button HTTP/1.1";
        let reset = "PUT /v1/machine:reset HTTP/1.1";
        for _ in 0..2 {
            assert_eq!(respond(&server, "200 OK", r#"{"errors":[],"User Interface Settings":{"Interface Type":{"current":"Freeze"}}}"#).line, settings);
            assert_eq!(respond(&server, "200 OK", OK).line, button);
        }
        assert_eq!(respond(&server, "200 OK", "menu screen").line, menu);
        for input in ["minus", "space", "plus", "arrow_left"] {
            if input == "space" {
                assert_eq!(respond(&server, "200 OK", r#"{"errors":[],"User Interface Settings":{"Interface Type":{"current":"Overlay on HDMI"}}}"#).line, settings);
            }
            assert_eq!(respond(&server, "404 Not Found", r#"{"errors":["Menu screen unavailable."]}"#).line, menu);
            if matches!(input, "plus" | "minus") {
                assert_event(respond(&server, "200 OK", OK), "press", &[input]);
                assert_event(respond(&server, "200 OK", OK), "release", &[input]);
            } else {
                assert_event(respond(&server, "200 OK", OK), "tap", &[input]);
            }
        }
        assert_eq!(respond(&server, "500 Internal Server Error", r#"{"errors":["reset failed"]}"#).line, reset);
        assert_eq!(respond(&server, "200 OK", OK).line, reset);
        assert_eq!(respond(&server, "200 OK", OK).line, launch);
        assert_eq!(respond(&server, "200 OK", OK).line, "PUT /v1/machine:reset HTTP/1.1");
    });
    let source = MediaSource::Device("/SD/Test #1.SID".into());
    assert!(client.perform(MediaAction::PlaySid, &source).is_err());
    assert!(client.control_sid(SidControl::PauseResume).is_err());
    client.perform(MediaAction::PlaySid, &source).unwrap();
    assert!(!other.sid_loaded());
    client.control_sid(SidControl::PauseResume).unwrap();
    client.control_sid(SidControl::PauseResume).unwrap();
    assert!(client.control_sid(SidControl::Next).is_err());
    for control in [SidControl::Previous, SidControl::PauseResume, SidControl::Next, SidControl::FastForward] {
        assert!(client.sid_loaded());
        client.control_sid(control).unwrap();
    }
    assert!(client.control_sid(SidControl::Stop).is_err());
    assert!(client.sid_loaded());
    client.control_sid(SidControl::Stop).unwrap();
    assert!(!client.sid_loaded());
    client.perform(MediaAction::PlaySid, &source).unwrap();
    client.machine(MachineAction::Reset).unwrap();
    assert!(!client.sid_loaded());
    worker.join().unwrap();
}

#[test]
fn joystick_sends_only_changes_and_releases_both_ports_on_shutdown() {
    let (client, listener) = listener();
    let (tx, rx) = mpsc::channel();
    let server = thread::spawn(move || {
        for _ in 0..3 {
            let req = respond(&listener, "200 OK", OK);
            assert_eq!(req.line, "POST /v1/machine:input HTTP/1.1");
            assert_eq!(req.headers["x-password"], "test-password");
            let value: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
            tx.send(value["events"].clone()).unwrap();
        }
    });
    let mut input = Keyboard::start(Arc::new(client), Waker::noop()).unwrap();
    input.joysticks([1, 24]);
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), serde_json::json!([
        {"kind":"joystick","port":1,"inputs":["up"],"transition":"press"},
        {"kind":"joystick","port":2,"inputs":["right","fire"],"transition":"press"}
    ]));
    input.joysticks([1, 24]);
    input.joysticks([1, 20]);
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), serde_json::json!([
        {"kind":"joystick","port":2,"inputs":["right"],"transition":"release"},
        {"kind":"joystick","port":2,"inputs":["left"],"transition":"press"}
    ]));
    input.shutdown();
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), serde_json::json!([
        {"kind":"joystick","port":1,"inputs":["up"],"transition":"release"},
        {"kind":"joystick","port":2,"inputs":["left","fire"],"transition":"release"}
    ]));
    server.join().unwrap();
}

#[test]
fn keyboard_orders_quick_keystrokes_and_releases_only_its_held_chord() {
    let (client, listener) = listener();
    let (seen, received) = mpsc::channel();
    let server = thread::spawn(move || {
        for _ in 0..4 {
            let request = respond(&listener, "200 OK", OK);
            seen.send((Instant::now(), request)).unwrap();
        }
    });
    let mut keyboard = Keyboard::start(Arc::new(client), Waker::noop()).unwrap();
    keyboard.send(KeyEvent::Press(vec!["a"])).unwrap();
    keyboard.send(KeyEvent::Release(vec!["a"])).unwrap();
    keyboard
        .send(KeyEvent::Press(vec!["left_shift", "a"]))
        .unwrap();
    let (first, press) = received.recv_timeout(WAIT).unwrap();
    let (second, release) = received.recv_timeout(WAIT).unwrap();
    let (third, chord) = received.recv_timeout(WAIT).unwrap();
    keyboard.shutdown();
    let (_, cleanup) = received.recv_timeout(WAIT).unwrap();
    server.join().unwrap();

    assert_event(press, "press", &["a"]);
    assert_event(release, "release", &["a"]);
    assert_event(chord, "press", &["left_shift", "a"]);
    assert_event(cleanup, "release", &["left_shift", "a"]);
    assert!(second.duration_since(first) >= Duration::from_millis(20));
    assert!(third.duration_since(second) >= Duration::from_millis(18));
    assert_eq!(keyboard.status(), KeyboardStatus::Stopped);
}

#[test]
fn keyboard_queue_overflow_cancels_pending_input_and_releases_an_inflight_press() {
    let (client, listener) = listener();
    let (busy, wait_busy) = mpsc::channel();
    let (resume, wait_resume) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        assert_event(read_request(&socket), "press", &["ctrl"]);
        busy.send(()).unwrap();
        wait_resume.recv_timeout(WAIT).unwrap();
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\nConnection: close\r\n\r\n{\"errors\":[]}").unwrap();
        respond(&listener, "200 OK", OK)
    });
    let mut keyboard = Keyboard::start(Arc::new(client), Waker::noop()).unwrap();
    keyboard.send(KeyEvent::Press(vec!["ctrl"])).unwrap();
    wait_busy.recv_timeout(WAIT).unwrap();
    let error = (0..1024).find_map(|_| keyboard.send(KeyEvent::Tap(vec!["b"])).err());
    assert!(error.unwrap().contains("keep up"));
    assert_eq!(keyboard.status(), KeyboardStatus::Releasing);
    resume.send(()).unwrap();
    keyboard.shutdown();
    assert_event(server.join().unwrap(), "release", &["ctrl"]);
    assert!(matches!(keyboard.status(), KeyboardStatus::Failed(e) if e.contains("keep up")));
}

#[test]
fn keyboard_recaptures_after_ambiguous_press_by_retrying_only_cleanup() {
    let (client, listener) = listener();
    let (seen, received) = mpsc::channel();
    let server = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        assert_event(read_request(&socket), "press", &["ctrl"]);
        drop(socket); // Client cannot know whether the press took effect.
        let failed = respond(
            &listener,
            "503 Unavailable",
            r#"{"errors":["Device busy"]}"#,
        );
        seen.send(failed).unwrap();
        let recovered = respond(&listener, "200 OK", OK);
        seen.send(recovered).unwrap();
        let tap = respond(&listener, "200 OK", OK);
        seen.send(tap).unwrap();
    });
    let client = Arc::new(client);
    let mut keyboard = Keyboard::start(Arc::clone(&client), Waker::noop()).unwrap();
    keyboard.send(KeyEvent::Press(vec!["ctrl"])).unwrap();
    assert_event(received.recv_timeout(WAIT).unwrap(), "release", &["ctrl"]);
    keyboard.shutdown();
    assert!(matches!(keyboard.status(), KeyboardStatus::Failed(e) if e.contains("Device busy")));
    let mut next = Keyboard::start(client, Waker::noop()).unwrap();
    next.send(KeyEvent::Tap(vec!["restore"])).unwrap();
    assert_event(received.recv_timeout(WAIT).unwrap(), "release", &["ctrl"]);
    assert_event(received.recv_timeout(WAIT).unwrap(), "tap", &["restore"]);
    next.shutdown();
    assert_eq!(next.status(), KeyboardStatus::Stopped);
    server.join().unwrap();
}

#[test]
fn numbered_subtunes_wrap_and_only_advance_on_success() {
    let mut bytes = vec![0u8; 124];
    bytes[..4].copy_from_slice(b"PSID");
    bytes[15] = 20;
    bytes[17] = 1;
    for kind in ["memory", "local", "device"] {
        let (client, server) = listener();
        let expected = bytes.clone();
        let worker = thread::spawn(move || {
            for (song, fail) in [(0, false), (2, true), (2, false), (1, false), (20, false), (1, false)] {
                let query = if song == 0 { String::new() } else {
                    assert_eq!(respond(&server, "404 Not Found", OK).line, "GET /v1/machine:menu_screen HTTP/1.1");
                    format!("?songnr={song}")
                };
                let request = if fail {
                    respond(&server, "400 Bad Request", r#"{"errors":["Invalid Song Number Requested"]}"#)
                } else { respond(&server, "200 OK", OK) };
                if kind == "device" {
                    let sep = if song == 0 { "?" } else { "&" };
                    assert_eq!(request.line, format!("PUT /v1/runners:sidplay{query}{sep}file=%2FSD%2FGame.sid HTTP/1.1"));
                } else {
                    assert_eq!(request.line, format!("POST /v1/runners:sidplay{query} HTTP/1.1"));
                    assert_eq!(request.body, expected);
                }
            }
            assert_eq!(respond(&server, "200 OK", OK).line, "PUT /v1/machine:reset HTTP/1.1");
        });
        match kind {
            "memory" => client.perform(MediaAction::PlaySid, &MediaSource::Memory {
                path: "Game.sid".into(), bytes: bytes.clone().into(),
            }).unwrap(),
            "local" => {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("Game.sid");
                std::fs::write(&path, &bytes).unwrap();
                client.perform(MediaAction::PlaySid, &MediaSource::Local(path)).unwrap();
            }
            _ => client.play_device_sid("/SD/Game.sid", &bytes[..18]).unwrap(),
        }
        assert!(client.control_sid(SidControl::Next).is_err());
        assert_eq!(client.sid_position(), Some((1, 20)));
        for (action, song) in [(SidControl::Next, 2), (SidControl::Previous, 1), (SidControl::Previous, 20), (SidControl::Next, 1)] {
            client.control_sid(action).unwrap();
            assert_eq!(client.sid_position(), Some((song, 20)));
        }
        client.control_sid(SidControl::Stop).unwrap();
        assert_eq!(client.sid_position(), None);
        worker.join().unwrap();
    }
}

#[test]
fn single_song_is_explained_instead_of_silently_restarting() {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        respond(&server, "200 OK", OK);
        respond(&server, "404 Not Found", OK);
    });
    let mut header = [0; 18];
    header[..4].copy_from_slice(b"RSID");
    header[15] = 1;
    header[17] = 1;
    client.play_device_sid("/SD/One.sid", &header).unwrap();
    assert!(client.control_sid(SidControl::Next).unwrap_err().contains("only one"));
    worker.join().unwrap();
}

#[test]
fn matched_sid_sends_both_attachments_for_each_launch_and_subtune() {
    let mut bytes = vec![0u8; 128];
    bytes[..4].copy_from_slice(b"PSID");
    bytes[15] = 3;
    bytes[17] = 1;
    bytes[22..30].copy_from_slice(b"MC HVSC!");
    crate::hvsc::install_fixture(&bytes, vec![142000, 77000, 7000]);
    for kind in ["local", "device", "memory"] {
        let (client, server) = listener();
        let expected = bytes.clone();
        let worker = thread::spawn(move || {
            for query in ["", "?songnr=2", "?songnr=1"] {
                if !query.is_empty() {
                    assert_eq!(respond(&server, "404 Not Found", OK).line, "GET /v1/machine:menu_screen HTTP/1.1");
                }
                let request = respond(&server, "200 OK", OK);
                assert_eq!(request.line, format!("POST /v1/runners:sidplay{query} HTTP/1.1"));
                assert_eq!(request.headers["x-password"], "test-password");
                let boundary = request.headers["content-type"].strip_prefix("multipart/form-data; boundary=").unwrap();
                let mut body = Vec::new();
                for (name, ext, data) in [("file", "sid", &expected[..]), ("songlengths", "ssl", &[2, 0x22, 1, 0x17, 0, 7][..])] {
                    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"tune.{ext}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
                    body.extend_from_slice(data);
                    body.extend_from_slice(b"\r\n");
                }
                body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
                assert_eq!(request.body, body);
            }
        });
        match kind {
            "device" => client.play_device_sid("/SD/Game.sid", &bytes).unwrap(),
            "memory" => client.perform(MediaAction::PlaySid, &MediaSource::Memory {
                path: "game.sid".into(), bytes: bytes.clone().into(),
            }).unwrap(),
            _ => {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("game.sid");
                std::fs::write(&path, &bytes).unwrap();
                client.perform(MediaAction::PlaySid, &MediaSource::Local(path)).unwrap();
            }
        }
        assert!(client.sid_has_lengths());
        client.control_sid(SidControl::Next).unwrap();
        client.control_sid(SidControl::Previous).unwrap();
        worker.join().unwrap();
    }
}
