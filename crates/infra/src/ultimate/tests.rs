use super::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};

#[path = "keyboard_tests.rs"]
mod keyboard_tests;

#[path = "library_disk_tests.rs"]
mod library_disk_tests;

struct Request {
    line: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn mock(status: &'static str, reply: &'static str) -> (UltimateClient, JoinHandle<Request>) {
    let (client, listener) = listener();
    let worker = thread::spawn(move || respond(&listener, status, reply));
    (client, worker)
}

// Reach the Frogger branch with a non-counter IRQ vector, then stop at
// its menu check. No game data is needed to exercise lock ownership.
pub(super) fn frogger_probe_machine() -> (UltimateClient, JoinHandle<()>) {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        let pal = r#"{"U64 Specific Settings":{"System Mode":{"current":"PAL","values":["PAL","NTSC"]}},"errors":[]}"#;
        assert!(respond(&server, "404 Not Found", "{}").line.contains("menu_screen"));
        assert!(respond(&server, "200 OK", pal).line.contains("/configs/"));
        assert!(respond(&server, "200 OK", "xx").line.contains("address=0314"));
        assert!(respond(&server, "200 OK", "{}").line.contains("menu_screen"));
    });
    (client, worker)
}

fn listener() -> (UltimateClient, TcpListener) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = UltimateClient::new("127.0.0.1", port, "test-password").unwrap();
    (client, listener)
}

#[test]
fn sid_queue_checks_the_target_and_only_changes_position_on_acknowledgement() {
    let (client, server) = listener();
    let port = server.local_addr().unwrap().port();
    let id = "sid-queue-fixture";
    let info = r#"{"product":"C64 Ultimate","unique_id":"sid-queue-fixture","errors":[]}"#;
    let owner = serde_json::from_str(info).unwrap();
    client.prepare_protection(Some("127.0.0.1"), None, port, false, Some(&owner), None).unwrap();
    let mut data = vec![0;126];
    data[..4].copy_from_slice(b"PSID");
    data[5] = 2;
    data[7] = 124;
    data[8] = 16;
    data[15] = 3;
    data[17] = 1;
    data[124..].fill(0x60);
    let src = MediaSource::Memory {path:"silent.sid".into(),bytes:data.clone().into()};
    assert!(client.play_queue_sid("other",src.clone(),1).is_err());
    assert!(client.play_queue_sid(id,src.clone(),4).is_err());
    let worker = thread::spawn(move || {
        for (song,reply) in [(2,r#"{"errors":[]}"#),(1,r#"{"errors":["busy"]}"#)] {
            assert_eq!(respond(&server,"200 OK",info).line,"GET /v1/info HTTP/1.1");
            let req=respond(&server,"200 OK",reply);
            assert_eq!(req.line,format!("POST /v1/runners:sidplay?songnr={song} HTTP/1.1"));
            assert_eq!(req.body,data);
        }
        // Cancellation and stale sessions both stop after the identity check.
        for _ in 0..2 {
            assert_eq!(respond(&server,"200 OK",info).line,"GET /v1/info HTTP/1.1");
        }
        let changed=r#"{"product":"C64 Ultimate","unique_id":"different","errors":[]}"#;
        assert_eq!(respond(&server,"200 OK",changed).line,"GET /v1/info HTTP/1.1");
    });
    let first=client.play_queue_sid(id,src.clone(),2).unwrap();
    assert!(client.advance_queue_sid(id,src.clone(),1,first,&||true).is_err());
    assert!(client.advance_queue_sid(id,src.clone(),3,first,&||false).is_err());
    assert!(client.advance_queue_sid(id,src.clone(),3,std::time::Instant::now(),&||true).is_err());
    assert!(client.play_queue_sid(id,src,3).unwrap_err().contains("identity changed"));
    assert_eq!(client.sid_session(),Some((first,2,Some(first))));
    worker.join().unwrap();
}

#[test]
fn address_lock_confirmation_rechecks_the_device_before_linking() {
    use crate::safety::Identity;
    let (client, server) = listener();
    let port = server.local_addr().unwrap().port();
    let expected = r#"{"product":"C64 Ultimate","unique_id":"link-owner","errors":[]}"#;
    let different = r#"{"product":"C64 Ultimate","unique_id":"link-other","errors":[]}"#;
    let worker = thread::spawn(move || {
        for body in [different, expected, expected, different] {
            assert_eq!(respond(&server, "200 OK", body).line, "GET /v1/info HTTP/1.1");
        }
    });
    client.protect(true);
    client.remember_disk(Drive::A, &MediaSource::Device("/SD/Old.d64".into()));
    let owner = serde_json::from_str(expected).unwrap();
    client.prepare_protection(Some("127.0.0.1"), None, port, false, Some(&owner), None).unwrap();
    client.connected_protection().unwrap();
    assert!(client.protection_details().can_link);
    assert!(client.link_protection().is_err());
    assert_eq!(client.protection_details().state, Identity::Conflict);
    assert!(client.protected() && client.check_route(false).is_err());
    client.recheck_protection().unwrap();
    assert_eq!(client.protection_details().state, Identity::AddressOnly);
    client.link_protection().unwrap();
    assert_eq!(client.protection_details().state, Identity::Verified);
    assert!(client.protected() && client.recent(Drive::A).is_empty());
    client.protect(false);
    // A missing ID must not hide an address change on a later read.
    client.observe_identity(&serde_json::from_str(r#"{"product":"C64 Ultimate"}"#).unwrap()).unwrap();
    assert_eq!(client.protection_details().state, Identity::Missing);
    assert!(client.check_reconnect(false).is_err());
    assert_eq!(client.protection_details().state, Identity::Conflict);
    worker.join().unwrap();
}

// Simulate a PAL machine with the Action Replay startup screen. Every
// request is checked in order, including the handoff between the two SYS calls.
pub(super) fn replay_machine(mut first: Vec<u8>, second: Vec<u8>) -> (UltimateClient, JoinHandle<()>) {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        let ok = r#"{"errors":[]}"#;
        let check = |route: &str, bytes: &[u8]| {
            let (mut stream, _) = server.accept().unwrap();
            let request = read_request(&stream);
            assert_eq!(request.line, format!("GET /v1/machine:readmem?{route} HTTP/1.1"));
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
            stream.write_all(bytes).unwrap();
        };
        let screen = |s: &str| check("address=0400&length=1000", format!("{s:<1000}").as_bytes());
        let write = |address: usize, bytes: &[u8]| {
            let req = respond(&server, "200 OK", ok);
            assert_eq!(req.line, format!("POST /v1/machine:writemem?address={address:04x} HTTP/1.1"));
            assert_eq!(req.body, bytes);
        };
        assert!(respond(&server, "404 Not Found", "{}").line.contains("menu_screen"));
        let pal = r#"{"U64 Specific Settings":{"System Mode":{"current":"PAL","values":["PAL","NTSC"]}},"errors":[]}"#;
        assert!(respond(&server, "200 OK", pal).line.contains("/configs/"));
        assert!(respond(&server, "200 OK", ok).line.contains("machine:reset"));
        for _ in 0..2 {
            screen("ACTION REPLAY V5.0 PROFESSIONAL          F3 - NORMAL RESET                       F7 - INSTALL FASTLOAD");
        }
        check("address=028d&length=1", &[0]);
        let key = respond(&server, "200 OK", ok);
        assert!(String::from_utf8(key.body).unwrap().contains("f3"));
        screen("COMMODORE 64 BASIC READY.");
        first[41..43].copy_from_slice(&[0x58, 0x60]);
        for (part, next) in [(first, "COMMODORE 64 BASIC READY. SYS2061 READY."), (second, "GAME")] {
            let mut data = part[2..].to_vec();
            for (i, chunk) in data.chunks(4096).enumerate() {
                write(0x0801 + i * 4096, chunk);
            }
            if data.len() > 0xc000 - 0x801 {
                data[0xa000-0x801..0xc000-0x801].fill(0xff);
            }
            check(&format!("address=0801&length={}", data.len()), &data);
            check("address=00c6&length=1", &[0]);
            write(0x277, b"SYS2061\r");
            write(198, &[8]);
            screen(next);
        }
    });
    (client, worker)
}

#[test]
fn freeze_frogger_rejects_unknown_program_without_writes() {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        let menu = respond(&server, "404 Not Found", "{}");
        assert_eq!(menu.line, "GET /v1/machine:menu_screen HTTP/1.1");
        let config = respond(&server, "200 OK", r#"{"U64 Specific Settings":{"System Mode":{"current":"PAL","values":["PAL","NTSC"]}},"errors":[]}"#);
        assert!(config.line.starts_with("GET /v1/configs/"));
        let code = respond(&server, "200 OK", &"x".repeat(32));
        assert_eq!(code.line, "GET /v1/machine:readmem?address=5c70&length=32 HTTP/1.1");
    });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("existing.crt");
    std::fs::write(&path, b"old").unwrap();
    assert!(client.freeze_frogger(&path).unwrap_err().contains("Unrecognised game code"));
    assert_eq!(std::fs::read(path).unwrap(), b"old");
    worker.join().unwrap();
}

#[test]
fn freeze_refuses_an_unknown_game_before_writing_to_the_machine_or_file() {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        let closed = respond(&server, "404 Not Found", r#"{"errors":["Menu screen unavailable."]}"#);
        assert_eq!(closed.line, "GET /v1/machine:menu_screen HTTP/1.1");
        for (address,size) in [("fffa",6), ("7c78",8), ("5c70",32)] {
            let req=respond(&server, "200 OK", &"x".repeat(size));
            assert_eq!(req.line,format!("GET /v1/machine:readmem?address={address}&length={size} HTTP/1.1"));
            assert_eq!(req.headers["x-password"],"test-password");
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let dest=dir.path().join("existing.crt");
    std::fs::write(&dest,b"previous capture").unwrap();
    assert!(client.freeze_to_crt(&dest).unwrap_err().contains("Wizball"));
    assert_eq!(std::fs::read(dest).unwrap(),b"previous capture");
    worker.join().unwrap();
}

fn respond(listener: &TcpListener, status: &str, reply: &str) -> Request {
    let (mut stream, _) = listener.accept().unwrap();
    let request = read_request(&stream);
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
    request
}

fn read_request(stream: &TcpStream) -> Request {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        if header == "\r\n" {
            break;
        }
        let (key, value) = header.trim_end().split_once(':').unwrap();
        headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
    }
    let len = headers
        .get("content-length")
        .map_or(0, |n| n.parse().unwrap());
    let mut body = vec![0; len];
    reader.read_exact(&mut body).unwrap();
    Request {
        line: line.trim_end().to_owned(),
        headers,
        body,
    }
}

#[test]
fn closing_a_starting_preview_stops_the_device_after_its_start_reply() {
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::sync::{Arc, mpsc};

    let (client, listener) = listener();
    let (started, start_seen) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let request = read_request(&socket);
        started.send(request).unwrap();
        wait.recv_timeout(Duration::from_secs(4)).unwrap();
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\nConnection: close\r\n\r\n{\"errors\":[]}").unwrap();
        respond(&listener, "200 OK", r#"{"errors":[]}"#)
    });
    let client = Arc::new(client);
    let mut preview = LiveVideo::start(client.clone(), "127.0.0.1".into(), Waker::noop()).unwrap();
    let start = start_seen.recv_timeout(Duration::from_secs(4)).unwrap();
    let uri = start.line.split_whitespace().nth(1).unwrap();
    let destination = uri
        .strip_prefix("/v1/streams/video:start?ip=")
        .unwrap()
        .replace("%3A", ":");
    let address: std::net::SocketAddrV4 = destination.parse().unwrap();
    assert!(address.ip().is_loopback());
    assert_ne!(address.port(), 0);
    assert_eq!(start.headers["x-password"], "test-password");
    assert!(start.body.is_empty());

    let mut duplicate = LiveVideo::start(client, "127.0.0.1".into(), Waker::noop()).unwrap();
    duplicate.shutdown();
    assert!(matches!(duplicate.status(), VideoStatus::Failed(_)));
    preview.stop();
    assert_eq!(preview.status(), VideoStatus::Stopping);
    release.send(()).unwrap();
    preview.shutdown();
    assert_eq!(preview.status(), VideoStatus::Stopped);
    let stop = server.join().unwrap();
    assert_eq!(stop.line, "PUT /v1/streams/video:stop HTTP/1.1");
    assert_eq!(stop.headers["x-password"], "test-password");
}

#[test]
fn a_rejected_video_start_preserves_the_firmware_error() {
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::sync::Arc;
    use std::time::Instant;

    let (client, server) = mock("403 Forbidden", r#"{"errors":["Bad password"]}"#);
    let mut preview =
        LiveVideo::start(Arc::new(client), "127.0.0.1".into(), Waker::noop()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while preview.status() == VideoStatus::Starting {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    preview.shutdown();
    assert!(
        matches!(preview.status(), VideoStatus::Failed(e) if e.contains("Bad password") && !e.contains("stopping"))
    );
    assert!(
        server
            .join()
            .unwrap()
            .line
            .starts_with("PUT /v1/streams/video:start?ip=")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn live_view_retries_direct_streams_before_switching_to_multicast() {
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::sync::Arc;

    let (client, listener) = listener();
    let (audio_started, wait_for_audio) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let ok = || respond(&listener, "200 OK", r#"{"errors":[]}"#);
        for kind in ["video", "audio"] {
            let first = respond(
                &listener,
                "404 Not Found",
                r#"{"errors":["Network Host Resolve Error"]}"#,
            );
            let second = ok();
            assert_eq!(first.line, second.line, "must reuse the same {kind} listener");
            for start in [first, second] {
                assert!(start.line.starts_with(&format!("PUT /v1/streams/{kind}:start?ip=127.0.0.1:")));
            }
        }
        audio_started.send(()).unwrap();
        assert_eq!(ok().line, "PUT /v1/streams/audio:stop HTTP/1.1");
        assert_eq!(ok().line, "PUT /v1/streams/video:stop HTTP/1.1");
    });
    let mut preview = LiveVideo::start_with_audio(
        Arc::new(client),
        "127.0.0.1".into(),
        Waker::noop(),
        audio::AudioReceiver::bind_for_test,
    )
    .unwrap();
    wait_for_audio.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(preview.status(), VideoStatus::Waiting);
    assert!(!preview.is_multicast());
    preview.shutdown();
    assert_eq!(preview.status(), VideoStatus::Stopped);
    server.join().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn live_view_does_not_retry_a_rejected_start_after_stop() {
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::sync::Arc;

    let (client, listener) = listener();
    let mut preview =
        LiveVideo::start(Arc::new(client), "127.0.0.1".into(), Waker::noop()).unwrap();
    let (mut stream, _) = listener.accept().unwrap();
    let start = read_request(&stream);
    assert!(start.line.starts_with("PUT /v1/streams/video:start?ip=127.0.0.1:"));
    preview.stop();
    let reply = r#"{"errors":["Network Host Resolve Error"]}"#;
    write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
    drop(stream);
    preview.shutdown();
    assert_eq!(preview.status(), VideoStatus::Stopped);
    listener.set_nonblocking(true).unwrap();
    assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}

#[cfg(target_os = "linux")]
#[test]
fn live_view_stops_instead_of_retrying_a_truncated_start_reply() {
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::sync::Arc;

    let (client, listener) = listener();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let start = read_request(&socket);
        assert!(start.line.starts_with("PUT /v1/streams/video:start?ip=127.0.0.1:"));
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\nConnection: close\r\n\r\n{").unwrap();
        drop(socket);
        respond(&listener, "200 OK", r#"{"errors":[]}"#)
    });
    let mut preview =
        LiveVideo::start(Arc::new(client), "127.0.0.1".into(), Waker::noop()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while preview.status() == VideoStatus::Starting {
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    preview.shutdown();
    assert!(matches!(preview.status(), VideoStatus::Failed(_)));
    assert_eq!(server.join().unwrap().line, "PUT /v1/streams/video:stop HTTP/1.1");
}

#[cfg(target_os = "linux")]
#[test]
fn live_view_never_retries_a_mixed_resolution_error() {
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::sync::Arc;

    let (client, server) = mock(
        "404 Not Found",
        r#"{"errors":["Network Host Resolve Error","Stream busy"]}"#,
    );
    let mut preview =
        LiveVideo::start(Arc::new(client), "127.0.0.1".into(), Waker::noop()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while preview.status() == VideoStatus::Starting {
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    preview.shutdown();
    assert!(matches!(preview.status(), VideoStatus::Failed(e) if e.contains("Stream busy")));
    server.join().unwrap();
}

#[test]
fn video_uses_local_multicast_when_the_firmware_cannot_resolve_the_receiver() {
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::sync::Arc;
    use std::time::Instant;

    let (client, listener) = listener();
    let (audio_started, wait_for_audio) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let direct = respond(
            &listener,
            "404 Not Found",
            r#"{"errors":["Network Host Resolve Error"]}"#,
        );
        #[cfg(target_os = "linux")]
        {
            let retry = respond(
                &listener,
                "404 Not Found",
                r#"{"errors":["Network Host Resolve Error"]}"#,
            );
            assert!(retry.line.starts_with("PUT /v1/streams/video:start?ip=127.0.0.1:"));
        }
        let ok = || respond(&listener, "200 OK", r#"{"errors":[]}"#);
        let video = ok();
        let audio = ok();
        audio_started.send(()).unwrap();
        [direct, video, audio, ok(), ok()]
    });
    let mut preview = LiveVideo::start_with_audio(
        Arc::new(client),
        "127.0.0.1".into(),
        Waker::noop(),
        audio::AudioReceiver::bind_for_test,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while preview.status() == VideoStatus::Starting {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(preview.status(), VideoStatus::Waiting);
    assert!(preview.is_multicast());
    wait_for_audio.recv_timeout(Duration::from_secs(5)).unwrap();
    preview.shutdown();
    assert_eq!(preview.status(), VideoStatus::Stopped);
    let [direct, multicast, audio, stop_audio, stop] = server.join().unwrap();
    assert!(
        direct
            .line
            .starts_with("PUT /v1/streams/video:start?ip=127.0.0.1:")
    );
    assert!(
        multicast
            .line
            .starts_with("PUT /v1/streams/video:start?ip=239.255.")
    );
    assert_eq!(stop.line, "PUT /v1/streams/video:stop HTTP/1.1");
    assert!(
        audio
            .line
            .starts_with("PUT /v1/streams/audio:start?ip=239.255.")
    );
    assert_eq!(audio.headers["x-password"], "test-password");
    assert_eq!(stop_audio.line, "PUT /v1/streams/audio:stop HTTP/1.1");
}

#[test]
fn an_audio_failure_preserves_video_and_cleans_up_owned_streams() {
    use audio::{AudioReceiver, AudioStatus};
    use live::{LiveVideo, VideoStatus};
    use std::sync::{Arc, mpsc};
    use std::time::Instant;
    for reject_start in [true, false] {
        let (client, listener) = listener();
        let (started, audio_seen) = mpsc::channel();
        let server = thread::spawn(move || {
            let ok = r#"{"errors":[]}"#;
            let fail = r#"{"errors":["Audio busy"]}"#;
            let _video = respond(&listener, "200 OK", ok);
            let start = respond(&listener, "200 OK", if reject_start { fail } else { ok });
            assert!(
                start
                    .line
                    .starts_with("PUT /v1/streams/audio:start?ip=127.0.0.1:")
            );
            started.send(()).unwrap();
            if !reject_start {
                assert_eq!(
                    respond(&listener, "500 Server Error", fail).line,
                    "PUT /v1/streams/audio:stop HTTP/1.1"
                );
            }
            assert_eq!(
                respond(&listener, "200 OK", ok).line,
                "PUT /v1/streams/video:stop HTTP/1.1"
            );
        });
        let mut session = LiveVideo::start_with_audio(
            Arc::new(client),
            "127.0.0.1".into(),
            monkey_commander_core::Waker::noop(),
            AudioReceiver::bind_for_test,
        )
        .unwrap();
        audio_seen.recv_timeout(Duration::from_secs(5)).unwrap();
        if reject_start {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !matches!(session.audio_status(), AudioStatus::Failed(e) if e.contains("Audio busy"))
            {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(session.status(), VideoStatus::Waiting);
        session.shutdown();
        if reject_start {
            assert_eq!(session.status(), VideoStatus::Stopped);
        } else {
            assert!(
                matches!(session.status(), VideoStatus::Failed(e) if e.contains("stopping the Ultimate audio stream"))
            );
        }
        server.join().unwrap();
    }
}

#[test]
fn audio_reopens_after_an_output_failure_a_packet_stall_and_a_manual_restart() {
    use audio::{AudioReceiver, AudioStatus};
    use live::{LiveVideo, VideoStatus};
    use monkey_commander_core::Waker;
    use std::net::{SocketAddrV4, UdpSocket};
    use std::sync::{Arc, mpsc};
    use std::time::Instant;

    fn bind(host: &str, multicast: bool, wake: Waker) -> Result<AudioReceiver, String> {
        thread_local! { static FIRST: std::cell::Cell<bool> = const { std::cell::Cell::new(true) }; }
        if FIRST.replace(false) {
            return Err("Output device disconnected".into());
        }
        AudioReceiver::bind_for_test(host, multicast, wake)
    }

    let (client, listener) = listener();
    let (tx, destinations) = mpsc::channel();
    let server = thread::spawn(move || {
        let ok = || respond(&listener, "200 OK", r#"{"errors":[]}"#).line;
        assert!(ok().starts_with("PUT /v1/streams/video:start?"));
        for _ in 0..3 {
            let request = ok();
            let address = request
                .strip_prefix("PUT /v1/streams/audio:start?ip=")
                .unwrap()
                .strip_suffix(" HTTP/1.1")
                .unwrap()
                .replace("%3A", ":");
            tx.send(address.parse::<SocketAddrV4>().unwrap()).unwrap();
            assert_eq!(ok(), "PUT /v1/streams/audio:stop HTTP/1.1");
        }
        assert_eq!(ok(), "PUT /v1/streams/video:stop HTTP/1.1");
    });
    let mut session =
        LiveVideo::start_with_audio(Arc::new(client), "127.0.0.1".into(), Waker::noop(), bind)
            .unwrap();
    let sender = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let wait_for = |expected| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while session.audio_status() != expected {
            assert!(
                Instant::now() < deadline,
                "Expected {expected:?}, got {:?}",
                session.audio_status()
            );
            thread::sleep(Duration::from_millis(5));
        }
    };
    wait_for(AudioStatus::Failed("Output device disconnected".into()));
    for attempt in 0..3 {
        let address = destinations.recv_timeout(Duration::from_secs(12)).unwrap();
        sender.send_to(&[0x42; 770], address).unwrap();
        wait_for(AudioStatus::Playing);
        assert_eq!(session.status(), VideoStatus::Waiting);
        match attempt {
            0 => wait_for(AudioStatus::Stalled),
            1 => session.restart_audio(),
            _ => {}
        }
    }
    session.shutdown();
    assert_eq!(session.status(), VideoStatus::Stopped);
    server.join().unwrap();
}

#[test]
fn performance_preserves_firmware_values_and_checks_readback() {
    const BEFORE: &str = r#"{"errors":[],"U64 Specific Settings":{
        "Turbo Control":{"current":"Off","values":["Off","Manual"]},
        "CPU Speed":{"current":" 1","values":[" 1"," 8"]},
        "Badline Timing":{"current":"Enabled","values":["Enabled","Disabled"]}}}"#;
    let (client, server) = mock("200 OK", BEFORE);
    assert!(client.set_performance(PerformanceChange::Speed(64)).unwrap_err().contains("Unsupported"));
    assert_eq!(server.join().unwrap().line, "GET /v1/configs/U64%20Specific%20Settings/* HTTP/1.1");
    let (client, listener) = listener();
    let server = thread::spawn(move || {
        [BEFORE, r#"{"errors":[]}"#, BEFORE].map(|reply| respond(&listener, "200 OK", reply))
    });
    let err = client.set_performance(PerformanceChange::Speed(8)).unwrap_err();
    assert!(err.contains("did not confirm"), "{err}");
    let calls = server.join().unwrap();
    assert_eq!(calls[1].line, "POST /v1/configs HTTP/1.1");
    assert_eq!(calls[1].headers["x-password"], "test-password");
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&calls[1].body).unwrap(),
        serde_json::json!({"U64 Specific Settings":{"CPU Speed":" 8","Turbo Control":"Manual"}}));
}

#[test]
fn protection_remount_checks_full_path_and_requested_mode() {
    const DISK: &str = r#"{"drives":[{"a":{"enabled":true,"image_file":"boot.d64","image_path":"/SD/GEOS"}}],"errors":[]}"#;
    let (client, listener) = listener();
    let server = thread::spawn(move || {
        [DISK, DISK, r#"{"errors":[]}"#, DISK].map(|reply| respond(&listener, "200 OK", reply))
    });
    assert!(client.remount_image(Drive::A, "/SD/Other/boot.d64", MountMode::ReadWrite).is_err());
    client.remount_image(Drive::A, "/SD/GEOS/boot.d64", MountMode::ReadWrite).unwrap();
    let requests = server.join().unwrap();
    assert_eq!(requests[0].line, "GET /v1/drives HTTP/1.1");
    assert_eq!(requests[1].line, "GET /v1/drives HTTP/1.1");
    assert_eq!(requests[2].line, "PUT /v1/drives/a:mount?type=d64&mode=readwrite&image=%2FSD%2FGEOS%2Fboot.d64 HTTP/1.1");
    assert_eq!(requests[3].line, "GET /v1/drives HTTP/1.1");
}

#[test]
fn disk_set_mount_and_run_reads_ftp_and_confirms_real_path_before_running() {
    use crate::d64::{ImportFile, ImportType, create_blank, import_files};
    let (root,site)=crate::ftp_test_server::served("set-run");
    let path=create_blank(&root.join("home"),"First.d64","DEMO","MC").unwrap();
    let prg=[1,8,10,0,0];
    let files=[ImportFile{name:"DEMO",file_type:ImportType::Prg,data:&prg}];
    let image=import_files(&std::fs::read(&path).unwrap(),&files,false).unwrap().image;
    std::fs::write(path,image).unwrap();
    let (client,server)=listener();
    let worker=thread::spawn(move||{
        let empty=r#"{"drives":[{"a":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#;
        let mounted=r#"{"drives":[{"a":{"enabled":true,"image_file":"First.d64","image_path":"/home"}}],"errors":[]}"#;
        let ok=r#"{"errors":[]}"#;
        [empty,ok,mounted,ok].map(|reply|respond(&server,"200 OK",reply))
    });
    assert_eq!(client.mount_and_run_set_disk(&site,Drive::A,None,"/home/First.d64").unwrap(),"DEMO");
    let requests=worker.join().unwrap();
    assert_eq!(requests[1].line,"PUT /v1/drives/a:mount?type=d64&mode=readonly&image=%2Fhome%2FFirst.d64 HTTP/1.1");
    assert_eq!(requests[2].line,"GET /v1/drives HTTP/1.1");
    assert_eq!(requests[3].line,"POST /v1/runners:run_prg HTTP/1.1");
    assert_eq!(requests[3].body,prg);
}

#[test]
fn disk_set_mounts_confirm_full_paths_before_and_after_each_readonly_swap() {
    const EMPTY: &str =
        r#"{"drives":[{"b":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#;
    const SIDE_A: &str = r#"{"drives":[{"b":{"enabled":true,"image_file":"Side A.d64","image_path":"/sd/Game/"}}],"errors":[]}"#;
    const SIDE_B: &str = r#"{"drives":[{"b":{"enabled":true,"image_file":"/SD/Game/side B.d64","image_path":""}}],"errors":[]}"#;
    const OK: &str = r#"{"errors":[]}"#;
    let (client, listener) = listener();
    let server = thread::spawn(move || {
        [EMPTY, OK, SIDE_A, SIDE_A, OK, SIDE_B, SIDE_B, OK, SIDE_A]
            .map(|reply| respond(&listener, "200 OK", reply))
    });
    let a = "/SD/Game/Side A.d64";
    let b = "/SD/Game/Side B.d64";
    for (expected, image) in [(None, a), (Some(a), b), (Some(b), a)] {
        client.mount_disk_in_set(Drive::B, expected, image).unwrap();
    }
    let requests = server.join().unwrap();
    for (triple, encoded_name) in requests
        .chunks_exact(3)
        .zip(["Side%20A", "Side%20B", "Side%20A"])
    {
        assert_eq!(triple[0].line, "GET /v1/drives HTTP/1.1");
        assert_eq!(
            triple[1].line,
            format!(
                "PUT /v1/drives/b:mount?type=d64&mode=readonly&image=%2FSD%2FGame%2F{encoded_name}.d64 HTTP/1.1"
            )
        );
        assert_eq!(triple[1].headers["x-password"], "test-password");
        assert!(triple[1].body.is_empty());
        assert_eq!(triple[2].line, "GET /v1/drives HTTP/1.1");
    }
}

#[test]
fn recent_disks_are_drive_scoped_read_only_and_preserve_unrecognized_mounts() {
    let (client, listener) = listener();
    let server = thread::spawn(move || {
        let empty = r#"{"drives":[{"a":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#;
        let occupied = r#"{"drives":[{"a":{"enabled":true,"image_file":"new.d64","image_path":"/SD/"}}],"errors":[]}"#;
        [empty,r#"{"errors":[]}"#,occupied].map(|reply| respond(&listener,"200 OK",reply))
    });
    client.clear_recent(Drive::A);
    client.clear_recent(Drive::B);
    for i in 0..12 {
        client.remember_disk(Drive::A, &MediaSource::Device(format!("/SD/{i}.d64")));
    }
    client.remember_disk(Drive::A,&MediaSource::Device("/SD/5.d64".into()));
    client.remember_disk(Drive::A,&MediaSource::Device("/SD/../fake.d64".into()));
    let entries = client.recent(Drive::A);
    assert_eq!(entries.len(),10);
    assert_eq!(entries[0],crate::safety::Recent::Device("/SD/5.d64".into()));
    assert!(client.mount_recent(Drive::B,&entries[0]).is_err());
    client.mount_recent(Drive::A,&entries[1]).unwrap();
    assert_eq!(client.recent(Drive::A)[0],entries[1]);
    assert!(client.mount_recent(Drive::A,&entries[0]).unwrap_err().contains("eject"));
    client.clear_recent(Drive::A);
    assert!(client.recent(Drive::A).is_empty());
    let requests=server.join().unwrap();
    assert!(requests[1].line.contains("mode=readonly&image=%2FSD%2F11.d64"));
    assert_eq!(requests[2].line,"GET /v1/drives HTTP/1.1");
}

#[test]
fn disk_set_refuses_unknown_occupied_or_changed_drives_before_mounting() {
    for (expected, status) in [
        (None, r#"{"drives":[{"a":{"enabled":true}}],"errors":[]}"#),
        (
            None,
            r#"{"drives":[{"a":{"enabled":false,"image_file":"","image_path":""}}],"errors":[]}"#,
        ),
        (
            None,
            r#"{"drives":[{"a":{"enabled":true,"image_file":"external.d64","image_path":"/SD/"}}],"errors":[]}"#,
        ),
        (
            None,
            r#"{"drives":[{"a":{"enabled":true,"image_file":"","image_path":""}},{"a":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#,
        ),
        (
            Some("/SD/One.d64"),
            r#"{"drives":[{"a":{"enabled":true,"image_file":"One.d64","image_path":"/SD/Other/"}}],"errors":[]}"#,
        ),
        (
            Some("/SD/One.d64"),
            r#"{"drives":[{"a":{"enabled":true,"image_file":"One.d64","image_path":""}}],"errors":[]}"#,
        ),
        (
            Some("/SD/One.d64"),
            r#"{"drives":[{"a":{"enabled":true,"image_file":"/SD/One.d64","image_path":"/SD/Other/"}}],"errors":[]}"#,
        ),
    ] {
        let (client, server) = mock("200 OK", status);
        let error = client
            .mount_disk_in_set(Drive::A, expected, "/SD/Two.d64")
            .unwrap_err();
        assert!(
            !error.contains("HTTP"),
            "unexpected additional request: {error}"
        );
        assert_eq!(server.join().unwrap().line, "GET /v1/drives HTTP/1.1");
    }
}

#[test]
fn disk_set_requires_the_requested_image_in_the_post_mount_status() {
    const EMPTY: &str =
        r#"{"drives":[{"a":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#;
    const WRONG: &str = r#"{"drives":[{"a":{"enabled":true,"image_file":"Side A.d64","image_path":"/OTHER"}}],"errors":[]}"#;
    let (client, listener) = listener();
    let server = thread::spawn(move || {
        [EMPTY, r#"{"errors":[]}"#, WRONG].map(|reply| respond(&listener, "200 OK", reply))
    });
    let error = client
        .mount_disk_in_set(Drive::A, None, "/SD/Side A.d64")
        .unwrap_err();
    assert!(error.contains("did not confirm"), "{error}");
    assert_eq!(server.join().unwrap()[2].line, "GET /v1/drives HTTP/1.1");
    for path in [
        "local.d64",
        "/SD/*.d64",
        "/SD/../elsewhere.d64",
        "/SD/game.sid",
    ] {
        let error = client.mount_disk_in_set(Drive::A, None, path).unwrap_err();
        assert!(error.contains("absolute path"), "{path}: {error}");
    }
}

#[test]
fn status_recognizes_retail_firmware_and_skips_non_floppy_devices() {
    let (client, server) = mock(
        "200 OK",
        r#"{"product":"C64 Ultimate","firmware_version":"1.1.0","errors":[]}"#,
    );
    assert_eq!(client.info().unwrap().firmware_version, "1.1.0");
    let request = server.join().unwrap();
    assert_eq!(request.line, "GET /v1/info HTTP/1.1");
    assert_eq!(request.headers["x-password"], "test-password");

    let (client, server) = mock(
        "200 OK",
        r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"one.d64","image_path":"/USB0/"}},{"b":{"enabled":false,"bus_id":9}},{"IEC Drive":{"enabled":true}},{"Printer Emulation":{}}],"errors":[]}"#,
    );
    let drives = client.drives().unwrap();
    assert_eq!(drives.len(), 2);
    assert_eq!(drives[0].drive, Drive::A);
    assert_eq!(drives[0].bus_id, Some(8));
    assert_eq!(drives[0].image_file, "one.d64");
    assert_eq!(drives[0].image_path, "/USB0/");
    assert!(!drives[1].enabled);
    assert_eq!(server.join().unwrap().line, "GET /v1/drives HTTP/1.1");
}

#[test]
fn device_details_read_firmware_build_and_separate_api_version() {
    let (client, server) = mock(
        "200 OK",
        r#"{"product":"C64 Ultimate","firmware_version":"1.2.1","git_commit_hash":"31687dbd","fpga_version":"126","core_version":"1.50","errors":[]}"#,
    );
    let info = client.info().unwrap();
    assert_eq!(info.firmware_version, "1.2.1");
    assert_eq!(info.git_commit_hash.as_deref(), Some("31687dbd"));
    assert_eq!(info.fpga_version.as_deref(), Some("126"));
    assert_eq!(info.core_version.as_deref(), Some("1.50"));
    assert_eq!(server.join().unwrap().line, "GET /v1/info HTTP/1.1");

    let (client, server) = mock("200 OK", r#"{"core_version":"1.50","errors":[]}"#);
    let info = client.info().unwrap();
    assert_eq!(info.core_version.as_deref(), Some("1.50"));
    assert!(info.product.is_empty() && info.firmware_version.is_empty());
    server.join().unwrap();

    let (client, server) = mock("200 OK", r#"{"version":"0.1","errors":[]}"#);
    assert_eq!(client.api_version().unwrap(), "0.1");
    assert_eq!(server.join().unwrap().line, "GET /v1/version HTTP/1.1");
}

#[test]
fn peripherals_read_retail_and_legacy_reports_without_losing_floppy_drives() {
    let (client, server) = mock(
        "200 OK",
        r#"{"drives":[
        {"a":{"enabled":true,"bus_id":8,"image_file":"one.d64"}},
        {"IEC Drive":{"bus_id":11,"enabled":false,"type":"DOS emulation","last_error":"73,U64HD ULTIMATE DOS V2.0,00,00","partitions":[{"id":1,"path":"/Temp/"},{"id":2,"path":"/SD/One/"}]}},
        {"Printer Emulation":{"bus_id":4,"enabled":false}}],"errors":[]}"#,
    );
    let devices = client.peripherals().unwrap();
    assert_eq!(devices.drives[0].image_file, "one.d64");
    let iec = devices.iec.unwrap();
    assert_eq!(iec.bus_id, Some(11));
    assert_eq!(iec.enabled, Some(false));
    assert_eq!(iec.device_type.as_deref(), Some("DOS emulation"));
    assert_eq!(
        iec.last_error.as_deref(),
        Some("73,U64HD ULTIMATE DOS V2.0,00,00")
    );
    assert_eq!(
        iec.partitions,
        [
            IecPartition {
                id: 1,
                path: "/Temp/".into()
            },
            IecPartition {
                id: 2,
                path: "/SD/One/".into()
            },
        ]
    );
    assert_eq!(
        devices.printer,
        Some(PrinterStatus {
            enabled: Some(false),
            bus_id: Some(4)
        })
    );
    let request = server.join().unwrap();
    assert_eq!(request.line, "GET /v1/drives HTTP/1.1");
    assert_eq!(request.headers["x-password"], "test-password");

    let (client, server) = mock(
        "200 OK",
        r#"{"drives":[{"softiec":{"enabled":true}},{"printer":{"bus_id":5}}],"errors":[]}"#,
    );
    let devices = client.peripherals().unwrap();
    assert_eq!(devices.iec.unwrap().enabled, Some(true));
    assert_eq!(devices.printer.unwrap().enabled, None);
    server.join().unwrap();

    let (client, server) = mock(
        "200 OK",
        r#"{"drives":[{"b":{"enabled":true}},{"softiec":{"partitions":"unsupported"}}],"errors":[]}"#,
    );
    let devices = client.peripherals().unwrap();
    assert_eq!(devices.drives[0].drive, Drive::B);
    assert_eq!(devices.iec, None);
    assert_eq!(devices.printer, None);
    server.join().unwrap();
}

#[test]
fn recording_guard_blocks_standard_changes_and_releases_on_drop() {
    let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
    let lock = client.hold_video_standard().unwrap();
    assert!(client.video_standard_busy());
    assert!(client.set_video_standard("PAL").unwrap_err().contains("locked"));
    drop(lock);
    assert!(!client.video_standard_busy());
    client.set_video_standard("NTSC").unwrap();
    assert!(server.join().unwrap().line.contains("System%20Mode?value=NTSC"));
}

#[test]
fn sid_settings_verify_changes_and_reject_socket_writes() {
    use sound::{Changes, Section};
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        let reply = r#"{"errors":[],"UltiSID Configuration":{"UltiSID 2 Digis Level":{"current":"Low","values":["Low","High"]}}}"#;
        let route = "GET /v1/configs/UltiSID%20Configuration/* HTTP/1.1";
        assert_eq!(respond(&server, "200 OK", reply).line, route);
        let post = respond(&server, "200 OK", r#"{"errors":[]}"#);
        assert_eq!(post.line, "POST /v1/configs HTTP/1.1");
        assert_eq!(post.body, br#"{"UltiSID Configuration":{"UltiSID 2 Digis Level":"High"}}"#);
        assert_eq!(respond(&server, "200 OK", reply).line, route);
    });
    let changes = Changes::from([("UltiSID 2 Digis Level".into(), "High".into())]);
    assert!(client.change_sound(Section::Sockets, &changes).unwrap_err().contains("read-only"));
    assert!(client.change_sound(Section::UltiSid, &changes).unwrap_err().contains("verify"));
    worker.join().unwrap();
}

#[test]
fn joystick_mode_and_explicit_assignments() {
    let (client, server) = mock("200 OK", r#"{"U64 Specific Settings":{"Joystick Swapper":{"current":"WASD Port 2","values":["Normal","Swapped","WASD Port 2","WASD Port 1"]}},"errors":[]}"#);
    assert_eq!(client.joystick_mode().unwrap().current, "WASD Port 2");
    assert_eq!(server.join().unwrap().line, "GET /v1/configs/U64%20Specific%20Settings/Joystick%20Swapper HTTP/1.1");
    for (mode, value) in [("Normal","Normal"), ("Swapped","Swapped"), ("WASD Port 1","WASD%20Port%201"), ("WASD Port 2","WASD%20Port%202")] {
        let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
        client.set_joystick_mode(mode).unwrap();
        assert_eq!(server.join().unwrap().line, format!("PUT /v1/configs/U64%20Specific%20Settings/Joystick%20Swapper?value={value} HTTP/1.1"));
    }
}

#[test]
fn temporary_cartridge_tracks_successful_launches_by_device() {
    let (client, server) = listener();
    let other_window = UltimateClient::new("127.0.0.1", server.local_addr().unwrap().port(), "").unwrap();
    let worker = thread::spawn(move || {
        for status in ["200 OK", "400 Bad Request", "200 OK", "200 OK", "200 OK"] {
            respond(&server, status, r#"{"errors":[]}"#);
        }
    });
    let cart = MediaSource::Memory {
        path: "MonkeyFreeze.crt".into(),
        bytes: include_bytes!("freeze/monkey-freeze-09.crt").as_slice().into(),
    };
    client.perform(MediaAction::RunCrt, &cart).unwrap();
    let game = MediaSource::Device("/usb/game.crt".into());
    assert!(client.perform(MediaAction::RunCrt, &game).is_err());
    client.machine(MachineAction::Reset).unwrap();
    assert_eq!(other_window.temporary_cartridge().as_deref(), Some("Monkey Freeze 0.9"));
    assert_eq!(UltimateClient::new("other", 80, "").unwrap().temporary_cartridge(), None);
    client.perform(MediaAction::RunCrt, &game).unwrap();
    assert_eq!(client.temporary_cartridge().as_deref(), Some("game.crt"));
    client.machine(MachineAction::Reboot).unwrap();
    assert_eq!(other_window.temporary_cartridge(), None);
    worker.join().unwrap();
}

#[test]
fn configured_cartridge_distinguishes_a_named_cartridge_an_empty_setting_and_an_error() {
    for (body, expected) in [
        (
            r#"{"C64 and Cartridge Settings":{"Cartridge":{"current":"Flash Cart.crt"},"Cartridge Preference":{"current":"Auto"}},"errors":[]}"#,
            Some("Flash Cart.crt"),
        ),
        (
            r#"{"C64 and Cartridge Settings":{"Cartridge":{"current":"","presets":[""],"default":""}},"errors":[]}"#,
            None,
        ),
    ] {
        let (client, server) = mock("200 OK", body);
        assert_eq!(client.configured_cartridge().unwrap().as_deref(), expected);
        let request = server.join().unwrap();
        assert_eq!(
            request.line,
            "GET /v1/configs/C64%20and%20Cartridge%20Settings/Cartridge HTTP/1.1"
        );
        assert_eq!(request.headers["x-password"], "test-password");
    }
    for (status, body) in [
        (
            "200 OK",
            r#"{"C64 and Cartridge Settings":{"Cartridge Preference":{"current":"Auto"}},"errors":[]}"#,
        ),
        (
            "200 OK",
            r#"{"C64 and Cartridge Settings":{"Cartridge":{"current":null}},"errors":[]}"#,
        ),
        ("404 Not Found", r#"{"errors":["Unknown setting"]}"#),
    ] {
        let (client, server) = mock(status, body);
        assert!(client.configured_cartridge().is_err());
        server.join().unwrap();
    }
}

#[test]
fn mounted_image_guard_checks_every_drive_and_handles_device_aliases() {
    let cases = [
        (
            "/USB0/DEMOS/GAME.D64",
            r#"{"drives":[{"a":{"enabled":true,"image_file":"","image_path":""}},{"b":{"enabled":false,"image_file":"game.d64","image_path":"/Usb0/demos/"}}],"errors":[]}"#,
        ),
        (
            "/USB0/demo/game.d64",
            r#"{"drives":[{"a":{"image_file":"GAME.D64","image_path":"/MY SD CARD/demo"}}],"errors":[]}"#,
        ),
        (
            "/USB0/demo/game.d64",
            r#"{"drives":[{"c":{"image_file":"GAME.D64","image_path":""}}],"errors":[]}"#,
        ),
        (
            "/USB0/demo/game.d64",
            r#"{"drives":[{"a":{"image_file":"/usb0/demo/game.d64","image_path":""}}],"errors":[]}"#,
        ),
        (
            "/USB0/demo/game.d64",
            r#"{"drives":[{"a":{"image_file":"game.d64","image_path":"/USB0/demo/GAME.D64"}}],"errors":[]}"#,
        ),
        (
            "/USB0/GAME.D64/GAME.D64",
            r#"{"drives":[{"a":{"image_file":"game.d64","image_path":"/USB0/GAME.D64"}}],"errors":[]}"#,
        ),
        (
            "/USB0/Folder Name/Long game name.d64",
            r#"{"drives":[{"a":{"image_file":"LONGGA~1.D64","image_path":"\\USB0\\FOLDER~1\\"}}],"errors":[]}"#,
        ),
    ];
    for (target, body) in cases {
        let (client, server) = mock("200 OK", body);
        assert!(
            client
                .ensure_image_unmounted(target)
                .unwrap_err()
                .contains("mounted"),
            "{body}"
        );
        let request = server.join().unwrap();
        assert_eq!(request.line, "GET /v1/drives HTTP/1.1");
        assert_eq!(request.headers["x-password"], "test-password");
    }
}

#[test]
fn disk_publication_serializes_mount_and_eject_while_allowing_a_fresh_status_check() {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    for mount in [true, false] {
        let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
        let client = Arc::new(client);
        let guard = client.lock_mount_changes().unwrap();
        let (ready, started) = mpsc::channel();
        let (finished, result) = mpsc::channel();
        let other = Arc::clone(&client);
        let worker = thread::spawn(move || {
            ready.send(()).unwrap();
            let response = if mount {
                other.perform(
                    MediaAction::Mount {
                        drive: Drive::A,
                        mode: MountMode::ReadOnly,
                    },
                    &MediaSource::Device("/Temp/test.d64".into()),
                )
            } else {
                other.eject(Drive::A)
            };
            finished.send(response).unwrap();
        });
        started.recv().unwrap();
        assert!(matches!(
            result.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        drop(guard);
        result
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        worker.join().unwrap();
        assert!(server.join().unwrap().line.starts_with("PUT /v1/drives/a:"));
    }

    let (client, server) = mock(
        "200 OK",
        r#"{"drives":[{"a":{"image_file":"","image_path":""}}],"errors":[]}"#,
    );
    let (done, checked) = mpsc::channel();
    let worker = thread::spawn(move || {
        let _publication = client.lock_mount_changes().unwrap();
        done.send(client.ensure_image_unmounted("/Temp/test.d64"))
            .unwrap();
    });
    checked
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    worker.join().unwrap();
    assert_eq!(server.join().unwrap().line, "GET /v1/drives HTTP/1.1");
}

#[test]
fn mounted_image_guard_clears_distinct_files_and_fails_closed_on_incomplete_status() {
    const TARGET: &str = "/USB0/demo/game.d64";
    for reply in [
        r#"{"drives":[{"a":{"image_file":"","image_path":""}},{"b":{"image_file":"other.d64","image_path":"/USB0/demo/"}},{"IEC Drive":{"enabled":false,"type":"DOS emulation","partitions":[{"id":1,"path":"/Temp/"}]}},{"Printer Emulation":{}}],"errors":[]}"#,
        r#"{"drives":[{"a":{"image_file":"GAME.D64","image_path":"/USB0/other/"}}],"errors":[]}"#,
        r#"{"drives":[{"a":{"image_file":"/USB0/other/game.d64","image_path":""}}],"errors":[]}"#,
    ] {
        let (client, server) = mock("200 OK", reply);
        client.ensure_image_unmounted(TARGET).unwrap();
        server.join().unwrap();
    }
    for (status, reply) in [
        ("200 OK", r#"{"drives":[],"errors":[]}"#),
        (
            "200 OK",
            r#"{"drives":[{"a":{"enabled":false}}],"errors":[]}"#,
        ),
        (
            "200 OK",
            r#"{"drives":[{"b":{"image_file":"","image_path":"/USB0/demo/"}}],"errors":[]}"#,
        ),
        (
            "200 OK",
            r#"{"drives":[{"a":{"image_file":"","image_path":""}},{"softiec":{"enabled":false}}],"errors":[]}"#,
        ),
        (
            "200 OK",
            r#"{"drives":[{"a":{"image_file":"","image_path":""}},{"IEC Drive":{"partitions":[{"path":"/USB0/demo/GAME.D64/inner/"}]}}],"errors":[]}"#,
        ),
        (
            "200 OK",
            r#"{"drives":[{"a":{"image_file":"","image_path":""}},{"a":{"image_file":"","image_path":""}}],"errors":[]}"#,
        ),
        ("200 OK", r#"{"drives":[],"errors":["Drive is busy"]}"#),
        ("403 Forbidden", r#"{"errors":["Access denied"]}"#),
        ("200 OK", r#"{"drives":false,"errors":[]}"#),
    ] {
        let (client, server) = mock(status, reply);
        assert!(client.ensure_image_unmounted(TARGET).is_err(), "{reply}");
        server.join().unwrap();
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let offline =
        UltimateClient::new("127.0.0.1", listener.local_addr().unwrap().port(), "").unwrap();
    drop(listener);
    assert!(offline.ensure_image_unmounted(TARGET).is_err());
}

#[test]
fn copy_mount_verifies_ftp_copy_and_never_overwrites() {
    let (root, site) = crate::ftp_test_server::served("copy-mount");
    let (client, server) = listener();
    let client = crate::ftp::register_ultimate(&site, client).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("GEOS.d64");
    let bytes = crate::archive::blank::blank_d64();
    std::fs::write(&local, &bytes).unwrap();
    let dest = "/home/Monkey Commander/Disks/GEOS.d64";
    let expected = DriveStatus {drive:Drive::A, enabled:true, bus_id:Some(8), model:None, image_file:String::new(), image_path:String::new()};
    let worker = thread::spawn(move || {
        let empty = r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"","image_path":""}}],"errors":[]}"#;
        let mounted = r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"/home/Monkey Commander/Disks/GEOS.d64","image_path":""}}],"errors":[]}"#;
        [empty,empty,r#"{"errors":[]}"#,mounted,empty].map(|reply| respond(&server,"200 OK",reply))
    });
    client.copy_and_mount(&site,&local,dest,&expected).unwrap();
    let copy = root.join("home/Monkey Commander/Disks/GEOS.d64");
    assert_eq!(std::fs::read(&copy).unwrap(),bytes);
    assert_eq!(std::fs::read(&local).unwrap(),bytes);
    std::fs::write(&copy,b"existing changes").unwrap();
    assert!(client.copy_and_mount(&site,&local,dest,&expected).is_err());
    assert_eq!(std::fs::read(&copy).unwrap(),b"existing changes");
    let requests = worker.join().unwrap();
    assert_eq!(requests[2].line,"PUT /v1/drives/a:mount?type=d64&mode=readwrite&image=%2Fhome%2FMonkey%20Commander%2FDisks%2FGEOS.d64 HTTP/1.1");
    crate::ftp::disconnect(&site);
}

#[test]
fn drive_control_checks_media_and_verifies_model() {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        let loaded = r#"{"drives":[{"b":{"enabled":true,"image_file":"Disk.d64","image_path":"/SD"}}],"errors":[]}"#;
        let empty = r#"{"drives":[{"b":{"enabled":true,"type":"1541","image_file":"","image_path":""}}],"errors":[]}"#;
        let changed = empty.replace("1541", "1581");
        let ok = r#"{"errors":[]}"#;
        [loaded, loaded, ok, empty, ok, &changed, empty, ok, empty]
            .map(|r| respond(&server, "200 OK", r))
    });
    let change = DriveControl::Model(DriveModel::D1581);
    assert!(client.control_drive(Drive::B, change).unwrap_err().contains("Eject"));
    client.control_drive(Drive::B, DriveControl::Reset).unwrap();
    client.control_drive(Drive::B, change).unwrap();
    assert!(client.control_drive(Drive::B, change).unwrap_err().contains("confirm"));
    let requests = worker.join().unwrap();
    assert_eq!(requests[2].line, "PUT /v1/drives/b:reset HTTP/1.1");
    assert_eq!(requests[4].line, "PUT /v1/drives/b:set_mode?mode=1581 HTTP/1.1");
}

#[test]
fn p00_checks_header_and_only_sends_embedded_prg() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Test.P00");
    let mut bytes = b"C64File\0".to_vec();
    bytes.resize(26, 0);
    bytes.extend([1, 8, 42]);
    assert!(p00_program(&bytes[..28]).is_err());
    assert!(p00_program(&[0; 30]).is_err());
    assert!(p00_program(&[0; MAX_P00 + 1]).is_err());
    std::fs::write(&path, &bytes).unwrap();
    for source in [
        MediaSource::Local(path.clone()),
        MediaSource::Memory { path: path.clone(), bytes: bytes.into() },
    ] {
        let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
        client.perform(MediaAction::for_path(&path).unwrap(), &source).unwrap();
        let req = server.join().unwrap();
        assert_eq!(req.line, "POST /v1/runners:run_prg HTTP/1.1");
        assert_eq!(req.body, [1, 8, 42]);
        assert_eq!(req.headers["content-disposition"], "attachment; filename=\"Test.prg\"");
    }
}

#[test]
fn drive_power_checks_state_before_and_after_and_refuses_loaded_disk() {
    let (client,server) = listener();
    let worker = thread::spawn(move || {
        let off = r#"{"drives":[{"b":{"enabled":false}}],"errors":[]}"#;
        let on = r#"{"drives":[{"b":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#;
        let busy = r#"{"drives":[{"b":{"enabled":true,"image_file":"Game.d64"}}],"errors":[]}"#;
        let ok = r#"{"errors":[]}"#;
        [off,ok,on,busy,on,ok,off].map(|r| respond(&server,"200 OK",r))
    });
    client.set_drive_enabled(Drive::B,true).unwrap();
    assert!(client.set_drive_enabled(Drive::B,false).unwrap_err().contains("Eject"));
    client.set_drive_enabled(Drive::B,false).unwrap();
    let requests = worker.join().unwrap();
    assert_eq!(requests[1].line,"PUT /v1/drives/b:on HTTP/1.1");
    assert_eq!(requests[5].line,"PUT /v1/drives/b:off HTTP/1.1");
}

#[test]
fn temporary_writes_use_unlinked_for_local_and_device_images() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Test.d64");
    std::fs::write(&path, b"local disk").unwrap();
    for source in [MediaSource::Local(path),MediaSource::Device("/SD/Test.d64".into())] {
        let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
        client.perform(MediaAction::Mount {drive:Drive::A,mode:MountMode::Temporary}, &source).unwrap();
        let request = server.join().unwrap();
        assert!(request.line.contains("/v1/drives/a:mount?type=d64&mode=unlinked"));
    }
}

#[test]
fn uploaded_disk_name_tracks_the_first_temp_id_only() {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        respond(&server, "200 OK", r#"{"errors":[]}"#);
        for file in ["temp0017", "temp0017", "temp0018", "temp0017"] {
            let report = format!(r#"{{"drives":[{{"a":{{"enabled":true,"image_file":"{file}","image_path":""}}}},{{"b":{{"enabled":true,"image_file":"temp0017"}}}}],"errors":[]}}"#);
            respond(&server, "200 OK", &report);
        }
    });
    let source = MediaSource::Memory {
        path: "collection/KdPics.d64".into(),
        bytes: std::sync::Arc::from([1u8, 8, 255]),
    };
    client.perform(MediaAction::Mount { drive: Drive::A, mode: MountMode::ReadOnly }, &source).unwrap();
    for expected in [Some("KdPics.d64"), Some("KdPics.d64"), None, None] {
        let drives = client.drives().unwrap();
        assert_eq!(client.uploaded_disk_name(&drives[0]).as_deref(), expected);
        assert_eq!(client.last_mount_mode(&drives[0]), expected.map(|_| MountMode::ReadOnly));
        assert_eq!(client.uploaded_disk_name(&drives[1]), None);
        assert!(drives[0].device_image().is_none());
    }
    worker.join().unwrap();
}

#[test]
fn assembly64_sends_memory_directly_and_refuses_persistent_mounts() {
    for (name, route) in [
        ("Demo.prg", "/v1/runners:run_prg"),
        ("Demo.MOD", "/v1/runners:modplay"),
        ("Disk.d64", "/v1/drives/a:mount?type=d64&mode=readonly"),
    ] {
        let path = PathBuf::from(name);
        let action = MediaAction::for_path(&path).unwrap();
        let source = MediaSource::Memory { path, bytes: std::sync::Arc::from([1u8, 8, 255]) };
        let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
        client.perform(action, &source).unwrap();
        let request = server.join().unwrap();
        assert_eq!(request.line, format!("POST {route} HTTP/1.1"));
        assert_eq!(request.body, [1, 8, 255]);
        let invalid = MediaSource::Memory { path: "bad.bin".into(), bytes: std::sync::Arc::from([0u8]) };
        assert!(client.perform(MediaAction::RunCrt, &invalid).unwrap_err().contains("OneLoad64"));
        assert_eq!(request.headers["content-disposition"], format!("attachment; filename=\"{name}\""));
        assert!(client.perform(MediaAction::Mount { drive: Drive::A, mode: MountMode::ReadWrite }, &source).is_err());
    }
}

#[test]
fn local_actions_send_binary_with_a_known_length_and_basename() {
    let directory = tempfile::tempdir().unwrap();
    for (filename, target) in [
        ("program.prg", "/v1/runners:run_prg"),
        ("Disk.G81", "/v1/drives/a:mount?type=g81&mode=readonly"),
        ("cart.crt", "/v1/runners:run_crt"),
        ("music.sid", "/v1/runners:sidplay"),
        ("music.mod", "/v1/runners:modplay"),
        ("Disk One.D64", "/v1/drives/a:mount?type=d64&mode=readonly"),
    ] {
        let path = directory.path().join(filename);
        let media = [0, 1, 8, 255];
        std::fs::write(&path, media).unwrap();
        let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
        client
            .perform(
                MediaAction::for_path(&path).unwrap(),
                &MediaSource::Local(path),
            )
            .unwrap();
        let request = server.join().unwrap();
        assert_eq!(request.line, format!("POST {target} HTTP/1.1"));
        assert_eq!(request.headers["content-type"], "application/octet-stream");
        assert_eq!(
            request.headers["content-disposition"],
            format!("attachment; filename=\"{filename}\"")
        );
        assert_eq!(request.body, media);
    }
}

#[test]
fn stored_actions_reference_encoded_device_paths_and_allow_writeback() {
    let source = MediaSource::Device("/USB0/Disk #1 & 2.D71".into());
    let action = MediaAction::Mount {
        drive: Drive::B,
        mode: MountMode::ReadWrite,
    };
    let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
    client.perform(action, &source).unwrap();
    let request = server.join().unwrap();
    assert_eq!(
        request.line,
        "PUT /v1/drives/b:mount?type=d71&mode=readwrite&image=%2FUSB0%2FDisk%20%231%20%26%202.D71 HTTP/1.1"
    );
    assert!(request.body.is_empty());
    assert!(
        client
            .perform(action, &MediaSource::Local("disk.d71".into()))
            .is_err()
    );

    let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
    client
        .perform(
            MediaAction::RunPrg,
            &MediaSource::Device("/USB0/Demo.prg".into()),
        )
        .unwrap();
    assert_eq!(
        server.join().unwrap().line,
        "PUT /v1/runners:run_prg?file=%2FUSB0%2FDemo.prg HTTP/1.1"
    );
}

#[test]
fn device_mod_uses_the_device_player() {
    let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
    client.perform(MediaAction::PlayMod, &MediaSource::Device("/SD/Test.mod".into())).unwrap();
    assert_eq!(server.join().unwrap().line, "PUT /v1/runners:modplay?file=%2FSD%2FTest.mod HTTP/1.1");
}

#[test]
fn machine_commands_send_distinct_authenticated_requests() {
    for (action, command) in [
        (MachineAction::Pause, "pause"),
        (MachineAction::Resume, "resume"),
        (MachineAction::Reset, "reset"),
        (MachineAction::Reboot, "reboot"),
        (MachineAction::PowerOff, "poweroff"),
        (MachineAction::MenuButton, "menu_button"),
    ] {
        let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
        client.sid_loaded.store(true, Ordering::Relaxed);
        assert_eq!(client.machine(action).unwrap(), MachineReply::Accepted);
        assert_eq!(client.sid_loaded(), matches!(action, MachineAction::Pause | MachineAction::Resume | MachineAction::MenuButton));
        let request = server.join().unwrap();
        assert_eq!(request.line, format!("PUT /v1/machine:{command} HTTP/1.1"));
        assert_eq!(request.headers["x-password"], "test-password");
        assert!(request.body.is_empty());
    }

    let (client, server) = mock("200 OK", r#"{"errors":["Machine is busy"]}"#);
    assert!(
        client
            .machine(MachineAction::Reset)
            .unwrap_err()
            .contains("Machine is busy")
    );
    server.join().unwrap();

    let (client, server) = mock("200 OK", "");
    assert!(client.machine(MachineAction::Reboot).is_err());
    server.join().unwrap();
}

#[test]
fn power_off_distinguishes_lost_acknowledgements_from_rejected_requests() {
    // The power-off can stop the HTTP server before the first response byte arrives.
    let (client, server_socket) = listener();
    let server = thread::spawn(move || {
        let (stream, _) = server_socket.accept().unwrap();
        read_request(&stream)
    });
    assert_eq!(
        client.machine(MachineAction::PowerOff).unwrap(),
        MachineReply::Unconfirmed
    );
    assert_eq!(
        server.join().unwrap().line,
        "PUT /v1/machine:poweroff HTTP/1.1"
    );

    for partial in ["", r#"{"errors":"#] {
        let (client, server) = mock("200 OK", partial);
        assert_eq!(
            client.machine(MachineAction::PowerOff).unwrap(),
            MachineReply::Unconfirmed
        );
        server.join().unwrap();
    }
    for (status, body, expected_error) in [
        ("401 Unauthorized", "", "401"),
        ("501 Not Implemented", r#"{"errors":[]}"#, "501"),
        (
            "200 OK",
            r#"{"errors":["Device is busy"]}"#,
            "Device is busy",
        ),
        ("200 OK", "not JSON", "Invalid Ultimate response"),
    ] {
        let (client, server) = mock(status, body);
        let message = client.machine(MachineAction::PowerOff).unwrap_err();
        assert!(message.contains(expected_error), "{message}");
        server.join().unwrap();
    }
    let (client, server_socket) = listener();
    drop(server_socket);
    assert!(client.machine(MachineAction::PowerOff).is_err());

    let (client, server) = mock("200 OK", "");
    assert!(client.machine(MachineAction::MenuButton).is_err());
    server.join().unwrap();
}

#[test]
fn command_errors_are_reported_even_when_http_succeeds() {
    let (client, server) = mock("200 OK", r#"{"errors":["Drive is busy"]}"#);
    let message = client.eject(Drive::B).unwrap_err();
    assert!(message.contains("Drive is busy"));
    assert_eq!(
        server.join().unwrap().line,
        "PUT /v1/drives/b:remove HTTP/1.1"
    );

    let (client, server) = mock("200 OK", "{}");
    assert!(client.eject(Drive::A).is_err());
    server.join().unwrap();
}

#[test]
fn wake_check_stops_before_sending_on_an_access_error_or_another_device() {
    for (status, body, error) in [
        ("401 Unauthorized", "", "401"),
        ("200 OK", r#"{"errors":[],"wifi_mac":"02:00:00:00:00:02"}"#, "MAC"),
    ] {
        let (_, listener) = listener();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || respond(&listener, status, body));
        let result = wake::run("127.0.0.1", "", port, "02:00:00:00:00:01", |_| {
            panic!("unexpected wake attempt")
        });
        assert!(result.unwrap_err().contains(error));
        let request = server.join().unwrap();
        assert_eq!(request.line, "GET /v1/info HTTP/1.1");
        assert!(!request.headers.contains_key("x-password"));
    }
}

#[test]
fn access_errors_preserve_firmware_reasons_and_use_a_neutral_fallback() {
    let (client, server) = mock(
        "403 Forbidden",
        r#"{"errors":["Disk has been modified, save first"]}"#,
    );
    let message = client.eject(Drive::A).unwrap_err();
    assert!(message.contains("403"));
    assert!(message.contains("Disk has been modified, save first"));
    server.join().unwrap();

    for (status, body) in [
        ("401 Unauthorized", ""),
        ("403 Forbidden", r#"{"errors":[]}"#),
    ] {
        let (client, server) = mock(status, body);
        let message = client.info().unwrap_err();
        assert!(message.contains(status));
        assert!(message.contains("denied access"));
        assert!(!message.contains("password"));
        server.join().unwrap();
    }
}

#[test]
fn endpoint_validation_accepts_hostnames_and_ipv6() {
    for host in ["ultimate.local", "::1", "[::1]"] {
        assert!(UltimateClient::new(host, 80, "").is_ok());
    }
    for host in [
        "",
        "http://example.org",
        "user@other",
        "server/path",
        "[bad]",
    ] {
        assert!(UltimateClient::new(host, 80, "").is_err());
    }
    assert!(UltimateClient::new("host", 0, "").is_err());
    assert!(UltimateClient::new("host", 80, "bad\r\nheader").is_err());
    assert_eq!(MediaAction::for_path(Path::new("document.txt")), None);
}

#[test]
fn tapecart_game_posts_selected_prg_bytes() {
    let media = vec![1, 8, 11, 22, 33];
    let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
    let dir = tempfile::tempdir().unwrap();
    let volume = dir.path().join("collection.tcrt");
    std::fs::write(&volume, crate::tapecart::tests::fixture()).unwrap();
    client.perform(MediaAction::RunPrg, &MediaSource::TapecartGame(volume.join("Game.prg"))).unwrap();
    let request = server.join().unwrap();
    assert_eq!(request.line, "POST /v1/runners:run_prg HTTP/1.1");
    assert_eq!(request.body, media);
    assert_eq!(request.headers["content-type"], "application/octet-stream");
}

#[test]
#[ignore = "requires matching OneLoad64 v5 Hucky and Magic Desk BINs"]
fn hucky_upload_matches_reference_rom() {
    assert_bin_upload("MONKEY_HUCKY_BIN");
}

#[test]
#[ignore = "requires a OneLoad64 v5 Magic Desk BIN"]
fn magic_desk_upload_matches_reference_rom() {
    assert_bin_upload("MONKEY_MAGIC_DESK_BIN");
}

fn assert_bin_upload(variable: &str) {
    let path = PathBuf::from(std::env::var_os(variable).unwrap());
    verify_bin_upload(MediaSource::Local(path));
}

#[test]
#[ignore = "requires an FTP server serving the OneLoad64 BINs folder"]
fn ftp_1942_upload_matches_reference_rom() {
    use monkey_commander_domain::remote::Site;
    let site = Site::parse_url(&std::env::var("MONKEY_BIN_FTP").unwrap()).unwrap();
    crate::net::connect(&site, Default::default(), None).unwrap();
    for folder in ["Hucky", "MagicDesk/64kb"] {
        verify_bin_upload(MediaSource::FtpWrapped(site.path(&format!("/{folder}/1942 (Music v1).bin"))));
    }
    crate::net::disconnect(&site);
}

fn verify_bin_upload(source: MediaSource) {
    let reference = std::fs::read(std::env::var_os("MONKEY_MAGIC_DESK_BIN").unwrap()).unwrap();
    let (client, server) = mock("200 OK", r#"{"errors":[]}"#);
    client.perform(MediaAction::RunCrt, &source).unwrap();
    let request = server.join().unwrap();
    assert_eq!(request.line, "POST /v1/runners:run_crt HTTP/1.1");
    assert!(request.headers["content-disposition"].ends_with(".crt\""));
    assert_eq!(&request.body[..16], b"C64 CARTRIDGE   ");
    assert_eq!(&request.body[22..26], &[0,19,0,1]);
    assert_eq!(request.body.len(), 64 + reference.len() / 8192 * 8208);
    for (bank, chip) in request.body[64..].chunks_exact(8208).enumerate() {
        assert_eq!(&chip[..16], &[67,72,73,80,0,0,32,16,0,0,0,bank as u8,128,0,32,0]);
        assert_eq!(&chip[16..], &reference[bank*8192..(bank+1)*8192]);
    }
}

#[test]
fn d71_d81_browse_and_launch_selected_program_from_ftp() {
    use crate::{archive, d64::DiskFormat};
    use std::sync::atomic::AtomicBool;
    let (root, site) = crate::ftp_test_server::served("large-cbm-disks");
    for (ext, sectors, header, dir, last) in [
        ("d71", 1366, 357, 358, [70, 16]),
        ("d81", 3200, 1560, 1563, [80, 39]),
    ] {
        let mut data = vec![0u8; sectors * 256];
        data[header * 256 + 2] = b'D';
        for i in 0..2 {
            let offset = dir * 256 + i * 32;
            data[offset + 2..offset + 9].copy_from_slice(&[0x82, 1, i as u8, b'G', b'A', b'M', b'E']);
        }
        data[..5].copy_from_slice(&[0, 4, 1, 8, 10]);
        // The second program starts on track one and ends on the last sector.
        data[256..258].copy_from_slice(&last);
        data[258..260].copy_from_slice(&[1, 8]);
        let end = (sectors - 1) * 256;
        data[end..end + 4].copy_from_slice(&[0, 3, 77, 88]);
        let local = root.join(format!("home/Game.{ext}"));
        std::fs::write(&local, &data).unwrap();
        assert!(!archive::is_d64_destination(&local));
        let raw = site.path(&format!("/home/Game.{ext}"));
        let view = monkey_commander_domain::remote::d64_view(&raw).unwrap();
        let cancel = AtomicBool::new(false);
        for path in [&local, &view] {
            let rows = archive::read_dir(path, &cancel).unwrap();
            assert_eq!(rows[1].name, "GAME (2).prg");
            assert_eq!(rows[1].size, 256);
            assert!(archive::is_d64_member(&rows[1].path));
        }
        let (path, image, slot) = archive::disk_program(&view.join("GAME (2).prg")).unwrap();
        assert_eq!(path, raw);
        let (client, server) = listener();
        let worker = thread::spawn(move || {
            let ok = r#"{"errors":[]}"#;
            respond(&server, "200 OK", r#"{"drives":[{"a":{"enabled":true,"bus_id":8}}],"errors":[]}"#);
            let mount = respond(&server, "200 OK", ok);
            assert_eq!(mount.line, format!("POST /v1/drives/a:mount?type={ext}&mode=readonly HTTP/1.1"));
            let run = respond(&server, "200 OK", ok);
            assert_eq!(run.line, "POST /v1/runners:run_prg HTTP/1.1");
            (mount.body, run.body)
        });
        client.mount_and_run_disk(Drive::A, &path, image, Some(slot)).unwrap();
        let (mounted, program) = worker.join().unwrap();
        assert_eq!(mounted, data);
        assert_eq!(program.len(), 256);
        assert_eq!(&program[..2], &[1, 8]);
        assert_eq!(&program[254..], &[77, 88]);
        let format = DiskFormat::for_path(&path).unwrap();
        data.resize(sectors * 257, 1);
        assert_eq!(format.extract_file(&data, slot).unwrap(), program);
        *data.last_mut().unwrap() = 2;
        assert!(format.extract_file(&data, slot).is_err());
        *data.last_mut().unwrap() = 1;
        data[end..end + 2].copy_from_slice(&[1, 1]);
        assert!(format.extract_file(&data, slot).is_err());
    }
    crate::net::disconnect(&site);
}

#[test]
fn mount_and_run_d64_uses_disk_order_and_selected_slot_and_stops_on_failure() {
    use crate::d64::{ImportFile, ImportType, create_blank, import_files, parse_directory};
    let temp = tempfile::tempdir().unwrap();
    let path = create_blank(temp.path(), "Programs.d64", "GAMES", "MC").unwrap();
    let original = std::fs::read(&path).unwrap();
    let first = [1, 8, 10, 0, 0];
    let second = [1, 8, 20, 0, 0];
    let files = [
        ImportFile { name: "READ ME", file_type: ImportType::Seq, data: b"notes" },
        ImportFile { name: "START", file_type: ImportType::Prg, data: &first },
        ImportFile { name: "GAME", file_type: ImportType::Prg, data: &second },
    ];
    let mut image = import_files(&original, &files, false).unwrap().image;
    // Make the PRG names identical. A name lookup would launch the wrong program.
    let name = 358 * 256 + 5;
    image.copy_within(name + 32..name + 48, name + 64);
    let dir = parse_directory(&image).unwrap();
    assert_eq!(dir.entries[1].name, dir.entries[2].name);
    let image: std::sync::Arc<[u8]> = image.into();
    const OK: &str = r#"{"errors":[]}"#;
    const DRIVE: &str = r#"{"drives":[{"b":{"enabled":true,"bus_id":9}}],"errors":[]}"#;
    for (slot, expected) in [(None, first), (Some(dir.entries[2].slot), second)] {
        let (client, server) = listener();
        let disk = image.clone();
        let worker = thread::spawn(move || {
            assert_eq!(respond(&server, "200 OK", DRIVE).line, "GET /v1/drives HTTP/1.1");
            let mount = respond(&server, "200 OK", OK);
            assert_eq!(mount.line, "POST /v1/drives/b:mount?type=d64&mode=readonly HTTP/1.1");
            assert_eq!(mount.body, disk.as_ref());
            let run = respond(&server, "200 OK", OK);
            assert_eq!(run.line, "POST /v1/runners:run_prg HTTP/1.1");
            assert_eq!(run.body, expected);
        });
        client.mount_and_run_disk(Drive::B, &path, image.clone(), slot).unwrap();
        worker.join().unwrap();
    }

    let (client, server) = listener();
    let worker = thread::spawn(move || {
        respond(&server, "200 OK", DRIVE);
        respond(&server, "400 Bad Request", r#"{"errors":["Mount refused"]}"#);
    });
    for slot in [dir.entries[0].slot, 999] {
        assert!(client.mount_and_run_disk(Drive::B, &path, image.clone(), Some(slot)).is_err());
    }
    assert!(client.mount_and_run_disk(Drive::B, &path, image, None).unwrap_err().contains("Mount refused"));
    worker.join().unwrap();
}

mod configuration_tests {
    use super::*;
    use super::super::configuration::{Action,Snapshot,Values};
    use serde_json::json;

    fn report(server:&TcpListener,volume:i32){
        for (path,data) in [
            ("info",json!({"errors":[],"product":"Ultimate","firmware_version":"3.15"})),
            ("configs",json!({"errors":[],"categories":["WiFi settings","Audio Mixer","SID Sockets Configuration"]})),
            ("configs/Audio%20Mixer/*",json!({"errors":[],"Audio Mixer":{
                "Volume":{"current":volume,"min":0,"max":10},
                "Pan":{"current":"Center","values":["Left","Center","Right"]},
                "Password":{"current":"forbidden"},
                "Indicator":{"current":true,"read_only":true}
            }}))
        ] {
            let request=respond(server,"200 OK",&data.to_string());
            assert_eq!(request.line,format!("GET /v1/{path} HTTP/1.1"));
        }
    }

    #[test]
    fn reu_dynamic_choices_and_checked_image_write() {
        let (client, server) = listener();
        let dir = tempfile::tempdir().unwrap();
        let worker = thread::spawn(move || {
            for pass in 0..3 {
                if pass == 2 {
                    let req = respond(&server, "200 OK", r#"{"errors":[]}"#);
                    assert_eq!(req.line, "POST /v1/configs HTTP/1.1");
                    assert_eq!(serde_json::from_slice::<serde_json::Value>(&req.body).unwrap(),
                        json!({"C64 and Cartridge Settings":{"RAM Expansion Unit":"GeoRAM Mode","REU Preload Image":"/SD/Test.REU"}}));
                }
                respond(&server, "200 OK", r#"{"errors":[],"product":"C64 Ultimate","firmware_version":"1.2.1"}"#);
                respond(&server, "200 OK", r#"{"errors":[],"categories":["C64 and Cartridge Settings"]}"#);
                let data = json!({"errors":[],"C64 and Cartridge Settings":{
                    "RAM Expansion Unit":{"current":if pass == 2 {"GeoRAM Mode"} else {"Disabled"},"values":["Disabled","Enabled","GeoRAM Mode"]},
                    "REU Size":{"current":"2 MB","values":["2 MB","32 MB"]},
                    "REU Preload Image":{"current":if pass == 2 {"/SD/Test.REU"} else {"/Usb0/preload.reu"}},
                    "Command Interface":{"current":"Disabled","values":["Enabled","Disabled"],"readonly":true}
                }});
                respond(&server, "200 OK", &data.to_string());
            }
        });
        let c = client.configuration().unwrap();
        let cat = "C64 and Cartridge Settings";
        assert!(c.accepts(cat, "REU Size", &json!("32 MB")));
        assert!(!c.accepts(cat, "REU Size", &json!("16 MB")));
        assert!(!c.accepts(cat, "Command Interface", &json!("Enabled")));
        for bad in ["relative.reu", "/SD/../x.reu", "/SD/x.prg", "/SD/a\nb.reu", "//test.reu"] {
            assert!(!c.accepts(cat, "REU Preload Image", &json!(bad)));
        }
        let changes = serde_json::from_value(json!({(cat):{"RAM Expansion Unit":"GeoRAM Mode","REU Preload Image":"/SD/Test.REU"}})).unwrap();
        let (after, backup) = client.change_configuration(Action::Apply, &c.snapshot, &changes, dir.path()).unwrap();
        assert_eq!(after.snapshot.settings[cat]["RAM Expansion Unit"], "GeoRAM Mode");
        assert_eq!(Snapshot::load(&backup).unwrap().settings[cat]["RAM Expansion Unit"], "Disabled");
        worker.join().unwrap();
    }

    #[test]
    fn configuration_selective_restore_and_recovery(){
        let (client,server)=listener();
        let dir=tempfile::tempdir().unwrap();
        let folder=dir.path().to_owned();
        let worker=thread::spawn(move||{
            report(&server,3);
            report(&server,3);
            let request=respond(&server,"200 OK",r#"{"errors":[]}"#);
            assert_eq!(request.line,"POST /v1/configs HTTP/1.1");
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&request.body).unwrap(),json!({"Audio Mixer":{"Volume":7}}));
            assert_eq!(std::fs::read_dir(folder).unwrap().count(),1);
            report(&server,7);
        });
        let current=client.configuration().unwrap();
        assert_eq!(current.excluded.len(),2);
        assert!(current.accepts("Audio Mixer","Pan",&json!("Left")));
        assert!(!current.accepts("Audio Mixer","Volume",&json!(11)));
        assert!(!current.accepts("Audio Mixer","Indicator",&json!(false)));
        assert!(!current.accepts("Audio Mixer","Pan",&json!("Other")));
        let changes=serde_json::from_value(json!({"Audio Mixer":{"Volume":7}})).unwrap();
        let (after,path)=client.change_configuration(Action::Apply,&current.snapshot,&changes,dir.path()).unwrap();
        assert_eq!(after.snapshot.settings["Audio Mixer"]["Volume"],7);
        assert_eq!(Snapshot::load(&path).unwrap().settings["Audio Mixer"]["Volume"],3);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("forbidden"));
        worker.join().unwrap();
    }

    #[test]
    fn configuration_refuses_stale_invalid_or_unprotected_writes(){
        let (client,server)=listener();
        let worker=thread::spawn(move||{
            for n in [3,4,3,3]{report(&server,n);}
        });
        let dir=tempfile::tempdir().unwrap();
        let blocked=dir.path().join("file");
        std::fs::write(&blocked,b"file").unwrap();
        let current=client.configuration().unwrap().snapshot;
        let changes=serde_json::from_value(json!({"Audio Mixer":{"Volume":777}})).unwrap();
        for (selected,error) in [(&changes,"changed"),(&changes,"Unsupported"),(&Values::new(),"Cannot write")]{
            let e=client.change_configuration(Action::Apply,&current,selected,&blocked).err().unwrap();
            assert!(e.contains(error),"{e}");
        }
        let mut invalid=current;
        invalid.settings.insert("Network Settings".into(),Default::default());
        assert!(invalid.store(dir.path()).is_err());
        worker.join().unwrap();
    }

    #[test]
    fn configuration_keeps_recovery_if_firmware_ignores_write() {
        let (client,server)=listener();
        let worker=thread::spawn(move|| {
            report(&server,3);
            report(&server,3);
            respond(&server,"200 OK",r#"{"errors":[]}"#);
            report(&server,3);
        });
        let dir=tempfile::tempdir().unwrap();
        let current=client.configuration().unwrap();
        let changes=serde_json::from_value(json!({"Audio Mixer":{"Volume":9}})).unwrap();
        let error=client.change_configuration(Action::Apply,&current.snapshot,&changes,dir.path()).err().unwrap();
        assert!(error.contains("Could not verify") && error.contains("Recovery file"));
        let path=std::fs::read_dir(dir.path()).unwrap().next().unwrap().unwrap().path();
        assert_eq!(Snapshot::load(&path).unwrap().settings,current.snapshot.settings);
        worker.join().unwrap();
    }

    #[test]
    fn configuration_flash_actions_are_separate_and_read_back(){
        for (op,route) in [(Action::Defaults,"reset_to_default"),(Action::ReloadFlash,"load_from_flash"),(Action::SaveFlash,"save_to_flash")]{
            let (client,server)=listener();
            let worker=thread::spawn(move||{
                report(&server,3);
                report(&server,3);
                let req=respond(&server,"200 OK",r#"{"errors":[]}"#);
                assert_eq!(req.line,format!("PUT /v1/configs:{route} HTTP/1.1"));
                report(&server,3);
            });
            let dir=tempfile::tempdir().unwrap();
            let current=client.configuration().unwrap();
            client.change_configuration(op,&current.snapshot,&Values::new(),dir.path()).unwrap();
            worker.join().unwrap();
        }
    }
}

#[test]
fn firmware_compatibility_tracks_per_device_and_migrates_only_unambiguous_settings() {
    use serde_json::json;
    let (client, server)=listener();
    let dir=tempfile::tempdir().unwrap();
    client.compatibility.directory.set(dir.path().to_owned()).unwrap();
    let worker=thread::spawn(move||{
        for (id,version,n) in [("alpha","1",1),("alpha","1",2),("alpha","2",3),("alpha","2",4),("beta","2",5)]{
            let info=json!({"unique_id":id,"firmware_version":version,"product":"C64","errors":[]});
            respond(&server,"200 OK",&info.to_string());
            let list=json!({"errors":[],"categories":["New Picture","Network Settings","WiFi settings","Security Keys","SID Sockets Configuration","../escape","U64 Specific Settings"]});
            respond(&server,"200 OK",&list.to_string());
            let mut items=json!({
                "Secret":{"current":1,"min":0,"max":1},
                "Free text":{"current":"private"},
                "Colour":{"current":"Blue","values":["Blue","Red"]},
                "Scale":{"current":n,"min":0,"max":10}
            });
            if version=="1"{
                items["CRT Effect"]=json!({"current":true});
                items["Border"]=json!({"current":true});
            }else{
                items["CRT_Effect"]=json!({"current":false});
                items["Border"]=json!({"current":false});
                items["New option"]=json!({"current":true});
            }
            let req=respond(&server,"200 OK",&json!({"errors":[],"New Picture":items}).to_string());
            assert_eq!(req.line,"GET /v1/configs/New%20Picture/* HTTP/1.1");
            let mut system=json!({"System Mode":{"current":"PAL","values":["PAL","NTSC"]}});
            if version=="2"{system["Joystick Swapper"]=json!({"current":"Normal","values":["Normal","Swapped"]});}
            let req=respond(&server,"200 OK",&json!({"errors":[],"U64 Specific Settings":system}).to_string());
            assert_eq!(req.line,"GET /v1/configs/U64%20Specific%20Settings/* HTTP/1.1");
        }
    });
    assert!(client.unsupported(Feature::Performance).is_none());
    let first=client.configuration().unwrap();
    assert!(client.unsupported(Feature::Performance).is_some());
    assert!(client.unsupported(Feature::Joystick).is_some());
    assert!(client.unsupported(Feature::Video).is_none());
    assert!(client.unsupported(Feature::Sockets).is_none());
    assert_eq!(first.snapshot.settings.len(),2);
    assert_eq!(first.snapshot.settings["New Picture"].len(),4);
    assert!(first.accepts("New Picture","Colour",&json!("Red")));
    client.configuration().unwrap();
    assert!(client.firmware_notice().is_none());
    let new=client.configuration().unwrap();
    assert!(client.unsupported(Feature::Joystick).is_none());
    assert!(client.firmware_notice().unwrap().contains("1 to 2"));
    assert!(client.firmware_notice().is_none());
    client.configuration().unwrap();
    let old=client.previous_firmware().unwrap();
    assert_eq!(old.settings["New Picture"]["Scale"],2);
    assert!(old.settings["New Picture"].contains_key("CRT Effect"));
    let migrated=new.migrated_copy(&old);
    assert_eq!(migrated.settings["New Picture"]["CRT_Effect"],true);
    let mut ambiguous=(*old).clone();
    ambiguous.settings.get_mut("New Picture").unwrap().insert("CRT-Effect".into(),json!(true));
    assert!(new.renamed_settings(&ambiguous).is_empty());
    client.configuration().unwrap();
    assert!(client.previous_firmware().is_none());
    assert!(client.firmware_notice().is_none());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),2);
    worker.join().unwrap();
}

#[test]
fn lighting_only_writes_supported_differences_and_verifies_both_zones() {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        for n in [6, 12] {
            let groups = r#"{"errors":[],"categories":["Network Settings","LED Strip Settings","Keyboard Lighting"]}"#;
            assert_eq!(
                respond(&server, "200 OK", groups).line,
                "GET /v1/configs HTTP/1.1"
            );
            let strip = r#"{"errors":[],"LED Strip Settings":{"LedStrip Mode":{"current":"Default","values":["Default","Off"]}}}"#;
            assert!(
                respond(&server, "200 OK", strip)
                    .line
                    .contains("/LED%20Strip%20Settings/*")
            );
            let keys = serde_json::json!({"errors":[],"Keyboard Lighting":{"Strip Intensity":{"current":n,"min":0,"max":31}}});
            assert!(
                respond(&server, "200 OK", &keys.to_string())
                    .line
                    .contains("/Keyboard%20Lighting/*")
            );
            if n == 6 {
                let post = respond(&server, "200 OK", r#"{"errors":[]}"#);
                assert_eq!(post.line, "POST /v1/configs HTTP/1.1");
                assert_eq!(
                    post.body,
                    br#"{"Keyboard Lighting":{"Strip Intensity":12}}"#
                );
            }
        }
    });
    let desired = serde_json::from_value(serde_json::json!({
        "LED Strip Settings":{"LedStrip Mode":"Default"},
        "Keyboard Lighting":{"Strip Intensity":12}
    }))
    .unwrap();
    let result = client.apply_lighting(&desired).unwrap();
    assert_eq!(result.current, desired);
    for bad in [
        serde_json::json!({"Keyboard Lighting":{"Strip Intensity":32}}),
        serde_json::json!({"Keyboard Lighting":{"LedStrip Mode":"Sparkle"}}),
        serde_json::json!({"Network Settings":{"Password":"X"}}),
    ] {
        assert!(
            result
                .validate(&serde_json::from_value(bad).unwrap())
                .is_err()
        );
    }
    worker.join().unwrap();
}

#[test]
fn lighting_rejects_unverified_changes_on_single_zone_devices() {
    let (client, server) = listener();
    let worker = thread::spawn(move || {
        for pass in 0..2 {
            respond(
                &server,
                "200 OK",
                r#"{"errors":[],"categories":["LED Strip Settings"]}"#,
            );
            respond(
                &server,
                "200 OK",
                r#"{"errors":[],"LED Strip Settings":{"LedStrip Mode":{"current":"Default","values":["Default","Off"]}}}"#,
            );
            if pass == 0 {
                respond(&server, "200 OK", r#"{"errors":[]}"#);
            }
        }
    });
    let changes =
        serde_json::from_str(r#"{"LED Strip Settings":{"LedStrip Mode":"Off"}}"#).unwrap();
    assert!(
        client
            .apply_lighting(&changes)
            .err()
            .unwrap()
            .contains("verify")
    );
    worker.join().unwrap();
}
