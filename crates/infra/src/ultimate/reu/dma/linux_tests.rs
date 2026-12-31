//! Local TCP peer for the Linux REU sender. No device or service required.
use super::*;
use std::{net::TcpListener, sync::mpsc, thread};

const FW: &str = "1.2.1";
const TITLE: &[u8] = b"*** C64 Ultimate 1.2.1 ***";

fn sockets() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let tx = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (rx, _) = listener.accept().unwrap();
    for socket in [&tx, &rx] {
        socket
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(4)))
            .unwrap();
    }
    (tx, rx)
}

fn read_command(rx: &mut TcpStream, offset: usize, bytes: &[u8]) {
    let mut header = [0; 7];
    rx.read_exact(&mut header).unwrap();
    assert_eq!(&header[..2], &[7, 0xff]);
    assert_eq!(
        u16::from_le_bytes([header[2], header[3]]) as usize,
        bytes.len() + 3
    );
    assert_eq!(&header[4..], &offset.to_le_bytes()[..3]);
    let mut data = vec![0; bytes.len()];
    rx.read_exact(&mut data).unwrap();
    assert_eq!(data, bytes);
    let mut request = [0; 4];
    rx.read_exact(&mut request).unwrap();
    assert_eq!(request, [14, 0xff, 0, 0]);
}

fn reply(rx: &mut TcpStream, title: &[u8]) {
    rx.write_all(&[title.len() as u8]).unwrap();
    rx.write_all(title).unwrap();
}

#[test]
fn cancellation_waits_for_one_ordered_reply_and_sends_nothing_more() {
    let (tx, mut rx) = sockets();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let (report, progress) = mpsc::channel();
    let sender = thread::spawn(move || {
        let monitor = Monitor {
            cancelled: flag,
            report: &|event| {
                if let Update::Bytes { done, .. } = event {
                    report.send(done).unwrap();
                }
            },
        };
        let sent = send_dma(tx, FW, &vec![0x57; CHUNK * 4], &monitor).unwrap();
        assert!(monitor.check().is_err());
        sent
    });
    read_command(&mut rx, 0, &vec![0x57; CHUNK]);
    cancelled.store(true, Ordering::Relaxed);
    assert_eq!(progress.recv().unwrap(), 0);
    assert!(matches!(
        progress.recv_timeout(Duration::from_millis(60)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    assert!(!sender.is_finished());
    reply(&mut rx, TITLE);
    assert_eq!(sender.join().unwrap(), CHUNK);
    assert_eq!(progress.into_iter().collect::<Vec<_>>(), [CHUNK as u64]);
    assert_eq!(rx.read(&mut [0]).unwrap(), 0);
}

#[test]
fn ordered_writes_cover_the_last_partial_command() {
    let (tx, mut rx) = sockets();
    let bytes: Vec<_> = (0..CHUNK * 2 + 1).map(|i| (i % 251) as u8).collect();
    let data = bytes.clone();
    let sender = thread::spawn(move || send_dma(tx, FW, &data, &Monitor::default()));
    for (i, chunk) in bytes.chunks(CHUNK).enumerate() {
        read_command(&mut rx, i * CHUNK, chunk);
        reply(&mut rx, TITLE);
    }
    assert_eq!(sender.join().unwrap().unwrap(), bytes.len());
    assert_eq!(rx.read(&mut [0]).unwrap(), 0);
}

#[test]
fn missing_or_wrong_reply_aborts_without_retry_or_false_progress() {
    for respond in [false, true] {
        let (tx, mut rx) = sockets();
        let sender = thread::spawn(move || {
            let monitor = Monitor {
                cancelled: Arc::default(),
                report: &|event| {
                    if let Update::Bytes { done, .. } = event {
                        assert_eq!(done, 0);
                    }
                },
            };
            let timeout = if respond {
                Duration::from_secs(3)
            } else {
                Duration::from_millis(200)
            };
            send_ordered(tx, FW, &vec![1; CHUNK * 2], &monitor, timeout)
        });
        read_command(&mut rx, 0, &vec![1; CHUNK]);
        if respond {
            reply(&mut rx, b"*** C64 Ultimate 0.0.0 ***");
        }
        let error = sender.join().unwrap().unwrap_err();
        assert!(error.contains("unconfirmed"), "{error}");
        assert_eq!(
            rx.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::ConnectionReset
        );
    }
}
