//! Run a single-load PRG without replacing the dormant freezer via run_prg.
use super::{Duration, Instant, UltimateClient};
use std::sync::atomic::{AtomicBool, Ordering};

const START: usize = 0x0801;
const MARK: u16 = 0xcff0;

#[derive(Clone)]
pub struct Program {
    data: Vec<u8>,
    sys: Option<u16>,
}

impl Program {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if !bytes.starts_with(&[1, 8]) || !(10..=MARK as usize - START + 2).contains(&bytes.len()) {
            return Err(
                "Choose a single-load $0801 PRG ending before $CFF0. Try the crunched version."
                    .into(),
            );
        }
        let data = &bytes[2..];
        let end = START + data.len();
        let next = usize::from(u16::from_le_bytes([data[0], data[1]]));
        if !(START + 6..=end - 2).contains(&next) || data[next - START - 1] != 0 {
            return Err("Missing BASIC startup line".into());
        }
        let literal_sys = || -> Result<u16, &'static str> {
            // BASIC cannot RUN past its normal memory limit. Accept only a
            // single literal SYS line pointing into this file's machine code.
            let err = "Large PRGs need a single BASIC SYS line pointing into the program";
            let line = &data[4..next - START - 1];
            let digits = line.strip_prefix(&[0x9e]).ok_or(err)?;
            let digits = std::str::from_utf8(digits)
                .map_err(|_| err)?
                .trim_matches(' ');
            let entry = digits.parse::<u16>().map_err(|_| err)?;
            if !digits.bytes().all(|b| b.is_ascii_digit())
                || data[next - START..next - START + 2] != [0, 0]
                || !(next + 2..end).contains(&(entry as usize))
            {
                return Err(err.into());
            }
            Ok(entry)
        };
        let sys = if end >= 0xa000 {
            Some(literal_sys()?)
        } else {
            super::super::action_replay::check_program(bytes)?;
            literal_sys().ok()
        };
        Ok(Self {
            data: data.to_vec(),
            sys,
        })
    }

    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update((START as u16).to_le_bytes());
        hash.update(&self.data);
        hash.finalize().iter().map(|v| format!("{v:02x}")).collect()
    }

    pub fn description(&self) -> String {
        format!(
            "$0801–${:04X} · {}",
            START + self.data.len() - 1,
            self.sys
                .map_or_else(|| "RUN".into(), |addr| format!("SYS {addr}"))
        )
    }
}

// BASIC ROM hides writes to underlying RAM in this range. Verify every
// readable byte, including the tail of large packed programs above ROM.
fn mismatch(data: &[u8], read: &[u8], skip: usize) -> Option<usize> {
    (skip..data.len().min(0xa000 - START))
        .chain((0xc000 - START)..data.len())
        .find(|&i| data[i] != read[i])
}

fn cleared_link(data: &[u8], read: &[u8]) -> bool {
    read[..2] == [0, 0] && data[..2] != [0, 0] && mismatch(data, read, 2).is_none()
}

pub fn launch(
    client: &UltimateClient,
    token: [u8; 8],
    program: Option<&Program>,
    stop: &AtomicBool,
    tracking: impl Fn() -> bool,
) -> Result<(), String> {
    launch_with_progress(client, token, program, stop, tracking, |_| {})
}

#[derive(Clone, Copy)]
pub enum LaunchProgress {
    Upload { sent: usize, total: usize },
    Verify,
    Start,
}

pub fn launch_with_progress(
    client: &UltimateClient,
    token: [u8; 8],
    program: Option<&Program>,
    stop: &AtomicBool,
    tracking: impl Fn() -> bool,
    mut progress: impl FnMut(LaunchProgress),
) -> Result<(), String> {
    let _guard = client.lock_mount_changes()?;
    let check = || {
        if stop.load(Ordering::Acquire) {
            Err("Launch cancelled".to_string())
        } else {
            Ok(())
        }
    };
    // The cartridge publishes its token before KERNAL clears the previous
    // screen. READY can briefly belong to the preceding session.
    let ready = || -> Result<bool, String> {
        check()?;
        let screen = client.ar_screen()?;
        Ok(screen.contains("COMMODORE 64 BASIC")
            && screen.contains("READY.")
            && !screen.contains("ERROR")
            && client.freeze_read(MARK, 8)? == token
            && tracking())
    };
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut previous_ready = false;
    loop {
        let current = ready()?;
        if current && previous_ready {
            break;
        }
        previous_ready = current;
        if Instant::now() >= deadline {
            return Err("No matching BASIC prompt and live 6510 trace. Game not started.".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let Some(program) = program else {
        return Ok(());
    };
    let data = &program.data;
    for (i, chunk) in data.chunks(4096).enumerate() {
        check()?;
        client.freeze_write((START + i * 4096) as u16, chunk)?;
        progress(LaunchProgress::Upload {
            sent: i * 4096 + chunk.len(),
            total: data.len(),
        });
    }
    progress(LaunchProgress::Verify);
    let mut read = client.freeze_read(START as u16, data.len())?;
    if cleared_link(data, &read) {
        // A late BASIC NEW can clear the first line pointer. Only repair
        // that exact signature, once, while this session still owns BASIC.
        std::thread::sleep(Duration::from_millis(250));
        if !ready()? || super::transparent::poll(client, token)?.is_some() {
            return Err("Session changed during PRG verification. Game not started.".into());
        }
        read = client.freeze_read(START as u16, data.len())?;
        if cleared_link(data, &read) {
            check()?;
            client.freeze_write(START as u16, &data[..2])?;
            read = client.freeze_read(START as u16, data.len())?;
        }
    }
    if let Some(i) = mismatch(data, &read, 0) {
        return Err(format!(
            "PRG readback failed at ${:04X} · expected ${:02X}, read ${:02X}. Game not started.",
            START + i,
            data[i],
            read[i]
        ));
    }
    let keys = if let Some(addr) = program.sys {
        format!("SYS{addr}\r")
    } else {
        let pointers = ((START + data.len()) as u16).to_le_bytes().repeat(3);
        client.freeze_write(0x2d, &pointers)?;
        if client.freeze_read(0x2d, 6)? != pointers {
            return Err("BASIC pointer check failed".into());
        }
        "RUN\r".to_string()
    };
    check()?;
    if client.freeze_read(MARK, 8)? != token
        || !tracking()
        || super::transparent::poll(client, token)?.is_some()
    {
        return Err("Session changed during upload. Game not started.".into());
    }
    check()?;
    progress(LaunchProgress::Start);
    client.ar_type(keys.as_bytes())
}

#[test]
fn basic_and_packed_launch_types() {
    let mut b = vec![1, 8, 11, 8, 30, 0, 0x9e, 50, 48, 54, 49, 0, 0, 0, 0x60];
    assert_eq!(Program::parse(&b).unwrap().sys, Some(2061));
    let mut basic = b.clone();
    basic[6] = 0x99;
    assert!(Program::parse(&basic).unwrap().sys.is_none());
    basic[6] = 0x9e;
    basic[10] = b':';
    assert!(Program::parse(&basic).unwrap().sys.is_none());
    b.resize(40745, 0);
    assert_eq!(Program::parse(&b).unwrap().sys, Some(2061));
    b[7] = b'1';
    assert!(Program::parse(&b).is_err());
    assert!(Program::parse(&[0; 12]).is_err());
    b.resize(65538, 0);
    assert!(Program::parse(&b).is_err());
}

#[test]
fn only_retry_a_cleared_basic_link() {
    let data = vec![8; 0xc001 - START];
    let mut read = data.clone();
    read[0] = 0;
    assert!(!cleared_link(&data, &read));
    read[1] = 0;
    assert!(cleared_link(&data, &read));
    read[2] = 0;
    assert!(!cleared_link(&data, &read));
    read[2] = 8;
    read[0xa000 - START] = 0;
    assert!(cleared_link(&data, &read));
    read[0xc000 - START] = 0;
    assert!(!cleared_link(&data, &read));
    read[..2].copy_from_slice(&data[..2]);
    assert_eq!(mismatch(&data, &read, 0), Some(0xc000 - START));
}
