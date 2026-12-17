//! Versioned, local PAL machine + REU or GeoRAM checkpoints. Treat these as executable
//! files. The digest detects damage, it does not authenticate the author.
use super::super::{
    MediaAction, MediaSource, configuration,
    reu::{self, Monitor},
};
use super::{Snapshot, UltimateClient, kernal, native};
use monkey_commander_domain::remote::Site;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::Arc,
    thread::sleep,
    time::Duration,
};
type Result<T> = std::result::Result<T, String>;
const MAGIC: &[u8; 8] = b"MCREU\x01\0\0";
const GEO_MAGIC: &[u8; 8] = b"MCGEO\x01\0\0";
const GEO_SELECTORS: [u8; 10] = [3, 5, 0, 0, 0, 0, 0, 0, 0, 0];
const FIXED: usize = 8 + 1 + 4 + 65536 + 1024 + 6 + 47 + 32 + 10 + 32;
const COUNTER: &[u8] = include_bytes!("../../../tests/support/expansion_counter.bin");
const OFFSET: usize = 0x14300;
const STATE: u16 = 0xc2d7;
const COMMAND: u16 = STATE - 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Frogger = 1,
    Counter = 2,
    Wizball = 3,
}

struct Checkpoint {
    mode: reu::Mode,
    profile: Profile,
    machine: Snapshot,
    controller: [u8; 10],
    expansion: Vec<u8>,
}

fn ensure(ok: bool, error: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(error.into()) }
}

fn idle(regs: &[u8; 10]) -> Result<()> {
    ensure(
        regs[0] & 0x80 == 0 && regs[8] & 0x80 == 0,
        "REU is armed or its interrupts are enabled. Cannot capture safely.",
    )
}

// Selectors are write-only. Only an exact, unique 256-byte match can
// identify an unknown mapping. Never probe by writing a marker.
fn detect_page(image: &[u8], window: &[u8]) -> Result<[u8; 10]> {
    ensure(
        window.len() == 256 && image.len().is_multiple_of(256) && image.len() <= 0x400000,
        "Unsupported GeoRAM window or capacity.",
    )?;
    let mut matches = image
        .chunks_exact(256)
        .enumerate()
        .filter(|(_, bytes)| *bytes == window);
    let (index, _) = matches.next().ok_or("GeoRAM window not found in export.")?;
    ensure(
        matches.next().is_none(),
        "Ambiguous GeoRAM window. Multiple pages match.",
    )?;
    let mut regs = [0; 10];
    regs[0] = (index % 64) as u8;
    regs[1] = (index / 64) as u8;
    Ok(regs)
}

fn geo_window<'a>(image: &'a [u8], regs: &[u8; 10]) -> Result<&'a [u8]> {
    ensure(
        regs[0] < 64 && regs[2..] == [0; 8],
        "Invalid GeoRAM selectors.",
    )?;
    let offset = (usize::from(regs[1]) * 64 + usize::from(regs[0])) * 256;
    image
        .get(offset..offset + 256)
        .ok_or_else(|| "GeoRAM bank outside image.".into())
}

impl Checkpoint {
    fn validate(&self) -> Result<()> {
        let s = &self.machine;
        match self.mode {
            reu::Mode::GeoRam => {
                let window = geo_window(&self.expansion, &self.controller)?;
                let expected = match self.profile {
                    Profile::Counter => GEO_SELECTORS,
                    Profile::Frogger | Profile::Wizball => detect_page(&self.expansion, window)?,
                };
                ensure(self.controller == expected, "Unexpected GeoRAM selectors.")?;
            }
            reu::Mode::Reu => idle(&self.controller)?,
            reu::Mode::Disabled => return Err("Expansion disabled.".into()),
        }
        let n = self.expansion.len();
        ensure(
            n.is_power_of_two() && (131072..=16777216).contains(&n),
            "Invalid expansion capacity.",
        )?;
        if self.profile != Profile::Wizball {
            native::validate(s)?;
            let sp = s.cpu[3] as usize;
            ensure(
                s.ram[..2] == s.cpu[4..]
                    && s.ram[0x101 + sp..0x104 + sp] == [s.cpu[2], s.cpu[1], s.cpu[0]],
                "CPU and stack disagree.",
            )?;
        }
        match self.profile {
            Profile::Frogger => kernal::validate_frogger(s),
            Profile::Wizball => native::wizball_return(s).map(drop),
            Profile::Counter => {
                let sp = s.cpu[3] as usize;
                let p = &s.ram[0x4400..0x4420];
                ensure(
                    &s.ram[0x4000..0x4000 + COUNTER.len()] == COUNTER
                        && s.ram[0x314..0x316] == [0x62, 0x40]
                        && s.ram[0x4600..0x4603]
                            == [u8::from(self.mode == reu::Mode::GeoRam), 0, 0]
                        && s.ram[0x105 + sp..0x107 + sp] == [0x5f, 0x40]
                        && s.cpu[..3] == [0x12, p[0], 0x56]
                        && p[2] == s.ram[0x4600]
                        && (3..32).all(|i| p[i] == (i as u8 ^ p[0] ^ p[1] ^ 0xa5))
                        && &self.expansion[OFFSET..OFFSET + 32] == p,
                    "Counter, CPU and expansion are not at the same tick.",
                )
            }
        }
    }

    fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let s = &self.machine;
        let mut out = Vec::with_capacity(FIXED + self.expansion.len());
        out.extend(if self.mode == reu::Mode::GeoRam {
            GEO_MAGIC
        } else {
            MAGIC
        });
        out.push(self.profile as u8);
        out.extend((self.expansion.len() as u32).to_le_bytes());
        for part in [
            &s.ram[..],
            &s.color,
            &s.cpu,
            &s.vic,
            &s.cia,
            &self.controller,
            &self.expansion,
        ] {
            out.extend_from_slice(part);
        }
        out.extend(Sha256::digest(&out));
        Ok(out)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        ensure(
            (FIXED + 131072..=FIXED + 16777216).contains(&bytes.len()),
            "Invalid native checkpoint.",
        )?;
        let mode = if bytes.starts_with(GEO_MAGIC) {
            reu::Mode::GeoRam
        } else if bytes.starts_with(MAGIC) {
            reu::Mode::Reu
        } else {
            return Err("Unknown native checkpoint format.".into());
        };
        let n = u32::from_le_bytes(bytes[9..13].try_into().unwrap()) as usize;
        ensure(n == bytes.len() - FIXED, "Invalid checkpoint length.")?;
        let (data, digest) = bytes.split_at(bytes.len() - 32);
        ensure(
            &Sha256::digest(data)[..] == digest,
            "Checkpoint SHA-256 mismatch.",
        )?;
        let profile = match bytes[8] {
            1 => Profile::Frogger,
            2 => Profile::Counter,
            3 => Profile::Wizball,
            _ => return Err("Unknown checkpoint profile.".into()),
        };
        let mut pos = 13;
        let mut take = |count: usize| {
            pos += count;
            &data[pos - count..pos]
        };
        let machine = Snapshot {
            ram: take(65536).to_vec(),
            color: take(1024).to_vec(),
            cpu: take(6).to_vec(),
            vic: take(47).try_into().unwrap(),
            cia: take(32).try_into().unwrap(),
        };
        let value = Self {
            mode,
            profile,
            machine,
            controller: take(10).try_into().unwrap(),
            expansion: take(n).to_vec(),
        };
        value.validate()?;
        Ok(value)
    }

    pub(super) fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|f| f.take((FIXED + 16777217) as u64).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        Self::decode(&bytes)
    }
}

pub(super) fn mapping(config: &configuration::Snapshot, mode: reu::Mode) -> Result<usize> {
    let c = config
        .settings
        .get("C64 and Cartridge Settings")
        .ok_or("Missing cartridge settings.")?;
    ensure(
        config.product == "C64 Ultimate"
            && mode != reu::Mode::Disabled
            && reu::mode(config)? == mode
            && c.get("Cartridge").is_some_and(|v| v == "")
            && c.get("REU Preload").is_some_and(|v| v == "Disabled")
            && c.get("Command Interface").is_some_and(|v| v == "Disabled"),
        "Select the matching expansion without a cartridge, preload or command interface.",
    )?;
    Ok(reu::capacity(config)? as usize)
}

/// Game identity comes from the selected version, never from imported data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeGame {
    Frogger,
    Wizball,
}

impl NativeGame {
    pub fn title(self) -> &'static str {
        match self {
            Self::Frogger => "Frogger",
            Self::Wizball => "Wizball",
        }
    }
}

pub type FroggerMemory = CheckpointMemory;

/// Expansion and byte count of a validated Game Library checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CheckpointMemory {
    Reu(usize),
    GeoRam(usize),
}

impl CheckpointMemory {
    fn from_mode(mode: reu::Mode, n: usize) -> Result<Self> {
        match mode {
            reu::Mode::Reu => Ok(Self::Reu(n)),
            reu::Mode::GeoRam if n <= 0x400000 => Ok(Self::GeoRam(n)),
            _ => Err("Native saves require REU or up to 4 MiB of GeoRAM.".into()),
        }
    }

    pub fn inspect(bytes: &[u8]) -> Result<Self> {
        Self::inspect_for(NativeGame::Frogger, bytes)
    }

    pub fn inspect_for(game: NativeGame, bytes: &[u8]) -> Result<Self> {
        Checkpoint::decode(bytes)?.library_memory(game)
    }

    pub fn label(self) -> String {
        match self {
            Self::Reu(n) => format!("REU · {} KiB", n / 1024),
            Self::GeoRam(n) => format!("GeoRAM · {} KiB", n / 1024),
        }
    }
}

impl Checkpoint {
    fn library_memory(&self, game: NativeGame) -> Result<CheckpointMemory> {
        ensure(
            matches!(
                (game, self.profile),
                (NativeGame::Frogger, Profile::Frogger) | (NativeGame::Wizball, Profile::Wizball)
            ),
            "Checkpoint does not match the selected game.",
        )?;
        CheckpointMemory::from_mode(self.mode, self.expansion.len())
    }
}

fn direct_launch(
    config: &configuration::Snapshot,
    uncrunched: bool,
) -> Result<Option<CheckpointMemory>> {
    if config.product != "C64 Ultimate" {
        return Ok(None);
    }
    let mode = reu::mode(config)?;
    if mode == reu::Mode::Disabled || (mode == reu::Mode::Reu && !uncrunched) {
        return Ok(None);
    }
    CheckpointMemory::from_mode(mode, mapping(config, mode)?).map(Some)
}

// OneLoad64 v5 uses the KERNAL IRQ vector as its entry point. Never
// install an arbitrary vector based on a filename or load address alone.
fn uncrunched_prg(prg: &[u8]) -> Result<bool> {
    if !prg.starts_with(&[0x14, 0x03]) {
        return Ok(false);
    }
    ensure(
        prg.len() == 64750
            && Sha256::digest(prg).as_slice()
                == [
                    0x50, 0xdf, 0x8a, 0x3b, 0xfe, 0xd7, 0xb3, 0x16, 0x6c, 0x23, 0x68, 0x5b, 0xac,
                    0x7e, 0xc4, 0x23, 0xae, 0x27, 0xfb, 0xe7, 0x5b, 0x8a, 0x0f, 0x97, 0x82, 0x6d,
                    0xef, 0x58, 0xca, 0xbd, 0xdc, 0x6e,
                ],
        "Unrecognised $0314 PRG. Choose the original OneLoad64 v5 uncrunched Frogger.",
    )?;
    Ok(true)
}

// The verified Magic Desk dump contains a RAM image in eight ordered
// 8 KiB CHIP packets. Its cartridge bootstrap needs the mapper, so use
// a one-shot IRQ in the cassette buffer to enter the RAM game instead.
fn frogger_crt_ram(crt: &[u8]) -> Result<Vec<u8>> {
    ensure(
        crt.len() == 64 + 8 * 8208
            && Sha256::digest(crt).as_slice()
                == [
                    0xaa, 0xcb, 0xf4, 0x83, 0xf2, 0xfa, 0x39, 0x19, 0x55, 0xda, 0xaf, 0x6b, 0x15,
                    0xbd, 0x59, 0xc8, 0xd8, 0xb8, 0x29, 0xe6, 0x6b, 0x1b, 0x7c, 0xe1, 0x3c, 0xa6,
                    0xa3, 0xbc, 0x3e, 0xa8, 0x5a, 0xbc,
                ],
        "Unrecognised Frogger CRT. With expansion enabled, choose the original OneLoad64 v5 CRT.",
    )?;
    Ok(unpack_frogger_banks(&crt[64..]))
}

fn unpack_frogger_banks(packets: &[u8]) -> Vec<u8> {
    let mut ram = vec![0; 65536];
    for (bank, packet) in ram.chunks_exact_mut(8192).zip(packets.chunks_exact(8208)) {
        bank.copy_from_slice(&packet[16..]);
    }
    let startup = [
        0x78, 0xa2, 0xfb, 0x9a, 0x86, 0xcc, // SEI, reset stack, inhibit cursor
        0xa0, 0x13, 0xb9, 0x30, 0xfd, 0x99, 0x14, 0x03, 0x88, 0x10,
        0xf7, // restore KERNAL vectors
        0x20, 0xa3, 0xfd, // JSR IOINIT
        0xa9, 0x00, 0x8d, 0x0b, 0xdc, 0x8d, 0x0a, 0xdc, 0x8d, 0x09, 0xdc, 0x8d, 0x08,
        0xdc, // restart CIA1 TOD for the speed prompt
        0xa9, 0x36, 0x85, 0x01, // bank out BASIC
        0x58, 0x4c, 0x0f, 0x5e, // CLI, JMP $5E0F
    ];
    ram[0x33c..0x38c].fill(0);
    ram[0x33c..0x33c + startup.len()].copy_from_slice(&startup);
    ram[0x314..0x316].copy_from_slice(&[0x3c, 3]);
    ram
}

impl UltimateClient {
    /// Keep the expansion mapped while starting a supported Frogger image.
    pub fn launch_frogger(
        &self,
        action: MediaAction,
        source: &MediaSource,
        read_file: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<()> {
        ensure(
            matches!(action, MediaAction::RunPrg | MediaAction::RunCrt),
            "Expected a Frogger PRG or CRT.",
        )?;
        let _guard = self.lock_mount_changes()?;
        let config = self.read_configuration()?.snapshot;
        if config.product == "C64 Ultimate" && reu::mode(&config)? != reu::Mode::Disabled {
            let data;
            let prg = match source {
                MediaSource::Memory { bytes, .. } => bytes.as_ref(),
                _ => {
                    data = read_file()?;
                    &data
                }
            };
            // Validate before resetting even a recognised round. Never retry
            // with the firmware runner after a partial BASIC load.
            let ram = if action == MediaAction::RunCrt {
                Some(frogger_crt_ram(prg)?)
            } else if uncrunched_prg(prg)? {
                let mut ram = vec![0; 65536];
                ram[0x314..].copy_from_slice(&prg[2..]);
                Some(ram)
            } else {
                None
            };
            let uncrunched = ram.is_some();
            if let Some(expected) = direct_launch(&config, uncrunched)? {
                if !uncrunched {
                    super::action_replay::check_program(prg)?;
                }
                self.prepare_frogger_basic(&Monitor::default())?;
                ensure(
                    direct_launch(&self.read_configuration()?.snapshot, uncrunched)?
                        == Some(expected),
                    "Expansion settings changed before launch.",
                )?;
                self.clear_sid();
                return if let Some(ram) = ram {
                    self.start_frogger_ram_locked(&ram)
                } else {
                    self.run_basic_locked(prg)
                };
            }
        }
        self.perform_media(action, source)?;
        self.clear_sid();
        Ok(())
    }

    fn start_frogger_ram_locked(&self, ram: &[u8]) -> Result<()> {
        // Skip padding over the system vectors, screen, ROM and I/O.
        // Install the RAM cartridge header last and arm only after readback.
        for (address, len) in [
            (0x033c, 80),
            (0x0800, 0x7800),
            (0xc000, 4096),
            (0x8000, 8192),
        ] {
            let bytes = &ram[address..address + len];
            self.freeze_write(address as u16, bytes)?;
            ensure(
                self.freeze_read(address as u16, len)? == bytes,
                "Frogger RAM verification failed. Startup was not armed.",
            )?;
        }
        // The session lock is already held. Always attempt resume, even
        // when the pause acknowledgement or a memory request times out.
        let armed = (|| -> Result<()> {
            self.put_machine_or_drive_command("machine:pause", false)?;
            ensure(
                self.freeze_read(0x314, 6)? == [0x31, 0xea, 0x66, 0xfe, 0x47, 0xfe]
                    && self.freeze_read(198, 1)? == [0],
                "BASIC is no longer idle.",
            )?;
            let vector = &ram[0x314..0x316];
            self.freeze_write(0x314, vector)?;
            ensure(
                self.freeze_read(0x314, 2)? == vector,
                "Frogger startup vector verification failed.",
            )
        })();
        self.put_machine_or_drive_command("machine:resume", false)
            .map_err(|e| format!("Could not confirm resume. Check the C64 before retrying. {e}"))?;
        armed?;
        let prompt = &ram[0x5d90..0x5da8];
        for _ in 0..60 {
            sleep(Duration::from_millis(250));
            if self.freeze_read(0x5e4, 24)? == prompt
                || matches!(self.freeze_read(0x4400, 1)?[0], 1 | 2)
            {
                return Ok(());
            }
        }
        Err("Frogger did not reach the speed prompt. Check the C64.".into())
    }

    /// Read-only preflight. Never silently discard an enabled expansion.
    pub fn frogger_memory(&self) -> Result<Option<CheckpointMemory>> {
        self.game_memory(NativeGame::Frogger)
    }

    fn check_wizball_session(&self) -> Result<()> {
        self.check_freeze_menu()?;
        ensure(
            self.video_standard()?.current == "PAL",
            "Wizball requires PAL.",
        )?;
        self.check_wizball_locked(&self.freeze_read(super::VECTORS, 6)?)
    }

    pub fn game_memory(&self, game: NativeGame) -> Result<Option<CheckpointMemory>> {
        let _guard = self.lock_mount_changes()?;
        match game {
            NativeGame::Frogger => self.check_frogger_locked().map(drop)?,
            NativeGame::Wizball => self.check_wizball_session()?,
        }
        let config = self.read_configuration()?.snapshot;
        let mode = reu::mode(&config)?;
        if mode == reu::Mode::Disabled {
            return Ok(None);
        }
        CheckpointMemory::from_mode(mode, mapping(&config, mode)?).map(Some)
    }

    /// Restore exactly the bytes checked against the library digest.
    pub fn resume_frogger_memory(
        self: &Arc<Self>,
        site: &Site,
        bytes: &[u8],
        expected: CheckpointMemory,
        backups: &Path,
        monitor: &Monitor<'_>,
    ) -> Result<String> {
        self.resume_game_memory(site, NativeGame::Frogger, bytes, expected, backups, monitor)
    }

    pub fn resume_game_memory(
        self: &Arc<Self>,
        site: &Site,
        game: NativeGame,
        bytes: &[u8],
        expected: CheckpointMemory,
        backups: &Path,
        monitor: &Monitor<'_>,
    ) -> Result<String> {
        monitor.check()?;
        let cp = Checkpoint::decode(bytes)?;
        ensure(
            cp.library_memory(game)? == expected,
            "Checkpoint metadata differs from the save file.",
        )?;
        self.restore_checked(site, cp, backups, monitor, true)
    }

    fn prepare_frogger_basic(&self, monitor: &Monitor<'_>) -> Result<()> {
        self.check_freeze_menu()?;
        // Only reset a positively identified running round. A BASIC prompt
        // or any unrelated program must never trigger a speculative reset.
        if self.require_native_basic().is_ok() {
            return Ok(());
        }
        self.check_frogger_locked()
            .map_err(|e| format!("Start idle PAL BASIC or the supported Frogger game. {e}"))?;
        ensure(
            self.freeze_read(0x8000, 9)? == [9, 128, 9, 128, 0xc3, 0xc2, 0xcd, 0x38, 0x30],
            "Unexpected Frogger autostart header. Return to BASIC before loading.",
        )?;
        monitor.stage("Resetting the current Frogger round to BASIC…");
        monitor.check()?;
        self.freeze_write(0x8004, &[0])?;
        ensure(
            self.freeze_read(0x8004, 1)? == [0],
            "Could not clear the Frogger autostart header.",
        )?;
        // Already holding the session guard. Do not call machine() recursively.
        self.put_machine_or_drive_command("machine:reset", false)?;
        self.clear_sid();
        sleep(Duration::from_millis(3200));
        self.require_native_basic()
    }

    fn checkpoint_profile(&self, mode: reu::Mode) -> Result<(Profile, Vec<u8>)> {
        self.check_freeze_menu()?;
        ensure(
            self.video_standard()?.current == "PAL",
            "Native checkpoint capture requires PAL.",
        )?;
        if self.freeze_read(0x314, 2)? == [0x62, 0x40] {
            ensure(
                self.freeze_read(0x4000, COUNTER.len())? == COUNTER
                    && self.freeze_read(0x4600, 3)? == [u8::from(mode == reu::Mode::GeoRam), 0, 0],
                "Unsupported counter program or mode.",
            )?;
            let tick = self.freeze_read(0x4400, 2)?;
            sleep(Duration::from_millis(120));
            ensure(
                tick != self.freeze_read(0x4400, 2)?,
                "Counter is not running.",
            )?;
            Ok((Profile::Counter, self.freeze_read(0xc000, 768)?))
        } else {
            Ok((Profile::Frogger, self.check_frogger_locked()?))
        }
    }

    fn sample_wizball_controller(&self, mode: reu::Mode) -> Result<Vec<u8>> {
        let (command, len) = match mode {
            reu::Mode::GeoRam => (16, 256),
            reu::Mode::Reu => (17, 10),
            _ => return Err("Expansion disabled.".into()),
        };
        ensure(
            self.freeze_read(super::STATE, 1)? == [1]
                && self.freeze_read(super::COMMAND, 1)? == [0x80],
            "Wizball capture is no longer parked.",
        )?;
        self.freeze_write(super::COMMAND, &[command])?;
        self.freeze_wait(super::COMMAND, 0x80)?;
        self.freeze_read(super::PAGE, len)
    }

    fn capture_wizball_parked(
        self: &Arc<Self>,
        site: &Site,
        config: &configuration::Snapshot,
        original: &[u8],
        monitor: &Monitor<'_>,
    ) -> Result<Checkpoint> {
        let mode = reu::mode(config)?;
        let mut machine = self.collect_frozen(original, true)?;
        // DMA does not report the 6510 port registers in RAM.
        machine.ram[..2].copy_from_slice(&machine.cpu[4..]);
        native::wizball_return(&machine)?;
        let sample = self.sample_wizball_controller(mode)?;
        let mut controller = [0; 10];
        if mode == reu::Mode::Reu {
            controller.copy_from_slice(&sample);
            idle(&controller)?;
        }
        let expansion = reu::capture_checkpoint_locked(self, site, config, monitor)?;
        let frame = 0x101 + usize::from(machine.cpu[3]);
        ensure(
            self.sample_wizball_controller(mode)? == sample
                && self.freeze_read(super::STATE, 1)? == [1]
                && self.freeze_read(frame as u16, 3)? == machine.ram[frame..frame + 3],
            "Wizball frame or expansion window changed during export.",
        )?;
        ensure(
            expansion.len() == mapping(config, mode)?,
            "Incomplete Wizball expansion image.",
        )?;
        if mode == reu::Mode::GeoRam {
            controller = detect_page(&expansion, &sample)?;
            monitor.diagnostic(format!(
                "GeoRAM bank {}, page {}.",
                controller[1], controller[0]
            ));
        }
        Ok(Checkpoint {
            profile: Profile::Wizball,
            mode,
            machine,
            controller,
            expansion,
        })
    }

    fn capture_parked(
        self: &Arc<Self>,
        site: &Site,
        config: &configuration::Snapshot,
        profile: Profile,
        original: &[u8],
        monitor: &Monitor<'_>,
    ) -> Result<Checkpoint> {
        self.freeze_wait(STATE, 1)?;
        let mode = reu::mode(config)?;
        let (mut regs, window) = if mode == reu::Mode::GeoRam {
            (GEO_SELECTORS, Some(self.freeze_read(0xc000, 256)?))
        } else {
            let regs = self.freeze_read(0xc2e0, 10)?.try_into().unwrap();
            idle(&regs)?;
            (regs, None)
        };
        let mut cpu = self.freeze_read(0xc2d0, 6)?;
        let sp = cpu[3] as usize;
        ensure((32..=249).contains(&sp), "Unsupported stack depth.")?;
        let mut ram = vec![0; 65536];
        for (a, b) in [(2, 0x8000), (0x8000, 0xa000), (0xc000, 0xd000)] {
            ram[a..b].copy_from_slice(&self.freeze_read(a as u16, b - a)?);
        }
        ram[..2].copy_from_slice(&cpu[4..]);
        ram[0xc000..0xc300].copy_from_slice(original);
        cpu[..3].copy_from_slice(&[ram[0x103 + sp], ram[0x102 + sp], ram[0x101 + sp]]);
        for high in native::HIDDEN {
            monitor.check()?;
            for page in high..=high + 15 {
                self.freeze_write(COMMAND, &[page - 0xa0])?;
                self.freeze_wait(COMMAND, 0x80)?;
                let a = (page as usize) << 8;
                ram[a..a + 256].copy_from_slice(&self.freeze_read(0xc000, 256)?);
            }
        }
        let mut machine = self.read_snapshot(ram, cpu, false, STATE)?;
        machine.cia[4..6].copy_from_slice(&0x4025u16.to_le_bytes());
        machine.cia[8..12].copy_from_slice(&self.freeze_read(0xdc08, 4)?);
        native::validate(&machine)?;
        ensure(
            self.freeze_read(STATE, 1)? == [1],
            "Capture timed out before expansion export.",
        )?;
        let expansion = reu::capture_checkpoint_locked(self, site, config, monitor)?;
        ensure(
            self.freeze_read(STATE, 1)? == [1]
                && self.freeze_read(0x101 + sp as u16, 6)? == machine.ram[0x101 + sp..0x107 + sp],
            "Interrupt frame changed during expansion export.",
        )?;
        ensure(
            expansion.len() == mapping(config, mode)?,
            "expansion export is incomplete.",
        )?;
        if let Some(window) = window {
            ensure(
                self.freeze_read(STATE, 1)? == [1] && self.freeze_read(COMMAND, 1)? == [0x80],
                "GeoRAM capture no longer parked.",
            )?;
            self.freeze_write(COMMAND, &[96])?;
            self.freeze_wait(COMMAND, 0x80)?;
            ensure(
                self.freeze_read(0xc000, 256)? == window && self.freeze_read(STATE, 1)? == [1],
                "GeoRAM window changed during export.",
            )?;
            if profile == Profile::Frogger {
                regs = detect_page(&expansion, &window)?;
            }
            monitor.diagnostic(format!("GeoRAM bank {}, page {}.", regs[1], regs[0]));
            ensure(
                window == geo_window(&expansion, &regs)?,
                "GeoRAM window differs from the exported page.",
            )?;
        }
        Ok(Checkpoint {
            mode,
            profile,
            machine,
            controller: regs,
            expansion,
        })
    }

    fn release_checkpoint(&self, original: &[u8], vector: [u8; 2], hook: u8) -> Result<()> {
        let current = self.freeze_read(0x314, 2)?;
        if current == [vector[0], hook] {
            self.freeze_write(0x315, &[vector[1]])?;
        } else {
            ensure(current == vector, "IRQ vector changed. Check the C64.")?;
        }
        sleep(Duration::from_millis(30));
        if self.freeze_read(0xc131, kernal::TRAP.len())? != kernal::TRAP {
            return ensure(
                self.freeze_read(0xc000, 768)? == original,
                "Capture workspace changed. Check the C64.",
            );
        }
        if self.freeze_read(STATE, 1)? == [1] {
            self.freeze_write(COMMAND, &[0xff])?;
            self.freeze_wait(STATE, 2)?;
        }
        sleep(Duration::from_millis(30));
        ensure(
            self.freeze_read(0x314, 2)? == vector,
            "IRQ vector changed during release.",
        )?;
        self.freeze_write(0xc000, original)?;
        ensure(
            self.freeze_read(0xc000, 768)? == original,
            "Failed to restore capture workspace.",
        )
    }

    /// Capture a supported running PAL profile and REU into a new local file.
    /// No cartridge change or machine reset. The watchdog invalidates late saves.
    pub fn capture_native_reu(
        self: &Arc<Self>,
        site: &Site,
        path: &Path,
        monitor: &Monitor<'_>,
    ) -> Result<()> {
        self.capture_expansion(site, path, monitor, reu::Mode::Reu)
    }

    /// Capture with a profile-defined or uniquely identified GeoRAM window.
    pub fn capture_native_georam(
        self: &Arc<Self>,
        site: &Site,
        path: &Path,
        monitor: &Monitor<'_>,
    ) -> Result<()> {
        self.capture_expansion(site, path, monitor, reu::Mode::GeoRam)
    }

    fn capture_expansion(
        self: &Arc<Self>,
        site: &Site,
        path: &Path,
        monitor: &Monitor<'_>,
        mode: reu::Mode,
    ) -> Result<()> {
        monitor.check()?;
        crate::safe_write::check_target(path).map_err(|e| e.to_string())?;
        ensure(
            !path.try_exists().map_err(|e| e.to_string())?,
            "Choose a new checkpoint filename.",
        )?;
        let _guard = self.lock_mount_changes()?;
        let config = self.read_configuration()?.snapshot;
        mapping(&config, mode)?;
        self.check_freeze_menu()?;
        monitor.stage("Capturing PAL machine and expansion…");
        reu::check_settings(self, &config, monitor)?;
        let vectors = self.freeze_read(super::VECTORS, 6)?;
        let capture = if vectors[..2] == [0x66, 0x7c] && vectors[4..] == [0x78, 0x7c] {
            self.check_wizball_locked(&vectors)?;
            self.capture_irq_locked(&vectors, true, |original| {
                self.capture_wizball_parked(site, &config, original, monitor)
            })
        } else {
            self.capture_kernal_locked(site, &config, mode, monitor)
        };
        let bytes = capture?.encode()?;
        monitor.check()?;
        crate::safe_write::write_staged_checked(
            path,
            false,
            |file, _| {
                file.write_all(&bytes)?;
                file.sync_all()
            },
            || monitor.check().map_err(std::io::Error::other),
        )
        .map_err(|e| e.to_string())
    }

    fn capture_kernal_locked(
        self: &Arc<Self>,
        site: &Site,
        config: &configuration::Snapshot,
        mode: reu::Mode,
        monitor: &Monitor<'_>,
    ) -> Result<Checkpoint> {
        let (profile, original) = self.checkpoint_profile(mode)?;
        let (vector, hook) = match profile {
            Profile::Counter => ([0x62, 0x40], 0xc2),
            Profile::Frogger => ([0x31, 0xea], 0xc1),
            Profile::Wizball => unreachable!(),
        };
        let mut work = original.clone();
        work[0x131..0x131 + kernal::TRAP.len()].copy_from_slice(kernal::TRAP);
        if profile == Profile::Counter {
            // Change just the high byte of the running IRQ vector.
            work[0x262..0x265].copy_from_slice(&[0x4c, 0x31, 0xc1]);
        }
        work[0x2d0..0x2db].fill(0);
        work[0x2d6] = 0x80;
        work[0x2db] = vector[1];
        work[0x2dc] = if mode == reu::Mode::GeoRam { 2 } else { 1 };
        ensure(
            self.freeze_read(0x314, 2)? == vector && self.freeze_read(0xc000, 768)? == original,
            "Program changed before capture.",
        )?;
        let capture = (|| -> Result<Checkpoint> {
            self.freeze_write(0xc000, &work)?;
            ensure(
                self.freeze_read(0xc000, 768)? == work && self.freeze_read(0x314, 2)? == vector,
                "Capture installation failed.",
            )?;
            self.freeze_write(0x315, &[hook])?;
            self.capture_parked(site, config, profile, &original, monitor)
        })();
        self.release_checkpoint(&original, vector, hook)?;
        capture
    }

    /// Restore a trusted local checkpoint from cartridge-free PAL BASIC.
    /// The caller supplies a persistent directory for the pre-write REU image.
    pub fn restore_native_reu(
        self: &Arc<Self>,
        site: &Site,
        path: &Path,
        backups: &Path,
        monitor: &Monitor<'_>,
    ) -> Result<String> {
        self.restore_expansion(site, path, backups, monitor, reu::Mode::Reu)
    }

    /// Restore a trusted GeoRAM checkpoint from cartridge-free PAL BASIC.
    pub fn restore_native_georam(
        self: &Arc<Self>,
        site: &Site,
        path: &Path,
        backups: &Path,
        monitor: &Monitor<'_>,
    ) -> Result<String> {
        self.restore_expansion(site, path, backups, monitor, reu::Mode::GeoRam)
    }

    fn restore_expansion(
        self: &Arc<Self>,
        site: &Site,
        path: &Path,
        backups: &Path,
        monitor: &Monitor<'_>,
        expected: reu::Mode,
    ) -> Result<String> {
        monitor.check()?;
        let cp = Checkpoint::read(path)?;
        ensure(cp.mode == expected, "Wrong checkpoint expansion type.")?;
        self.restore_checked(site, cp, backups, monitor, false)
    }

    fn restore_checked(
        self: &Arc<Self>,
        site: &Site,
        cp: Checkpoint,
        backups: &Path,
        monitor: &Monitor<'_>,
        library: bool,
    ) -> Result<String> {
        let Checkpoint {
            mode,
            profile,
            mut machine,
            controller,
            expansion,
        } = cp;
        let _guard = self.lock_mount_changes()?;
        let config = self.read_configuration()?.snapshot;
        ensure(
            mapping(&config, mode)? == expansion.len(),
            "Select the exact checkpoint expansion capacity.",
        )?;
        if library {
            fs::create_dir_all(backups).map_err(|e| e.to_string())?;
            reu::check_settings(self, &config, monitor)?;
            match profile {
                Profile::Frogger => self.prepare_frogger_basic(monitor)?,
                Profile::Wizball => {
                    if self.require_native_basic().is_err() {
                        self.check_wizball_session().map_err(|e| {
                            format!("Start idle PAL BASIC or a supported Wizball round. {e}")
                        })?;
                        ensure(
                            self.freeze_read(0x8004, 5)? != [0xc3, 0xc2, 0xcd, 0x38, 0x30],
                            "Unexpected autostart header. Return to BASIC before loading.",
                        )?;
                        monitor.stage("Resetting the current Wizball round to BASIC…");
                        monitor.check()?;
                        self.put_machine_or_drive_command("machine:reset", false)?;
                        self.clear_sid();
                        sleep(Duration::from_millis(3200));
                        self.require_native_basic()?;
                    }
                }
                Profile::Counter => return Err("Counter saves are not library games.".into()),
            }
        } else {
            self.require_native_basic()?;
        }
        if profile == Profile::Counter {
            machine.ram[0x4601] = 1; // first genuine IRQ must acknowledge the handoff
            machine.ram[0x4604] = 0; // discard any successful read from a prior restore
        }
        let window = if mode == reu::Mode::GeoRam {
            Some(geo_window(&expansion, &controller)?.to_vec())
        } else {
            None
        };
        let note = reu::load_checkpoint_locked(self, site, &config, expansion, backups, monitor)?;
        let resume = || -> Result<()> {
            reu::check_settings(self, &config, monitor)?;
            monitor.stage(reu::RESTORING_MACHINE);
            monitor.check()?;
            let state = match window.as_deref() {
                Some(window) => native::Controller::GeoRam {
                    page: controller[0],
                    bank: controller[1],
                    window,
                },
                None => native::Controller::Reu(&controller),
            };
            let kind = match profile {
                Profile::Frogger => native::Handoff::Frogger,
                Profile::Counter => native::Handoff::Counter,
                Profile::Wizball => native::Handoff::Wizball,
            };
            self.restore_native_locked(&machine, Some(state), kind)?;
            match profile {
                Profile::Frogger => self.check_frogger_locked().map(drop),
                Profile::Wizball => {
                    sleep(Duration::from_millis(200));
                    self.check_wizball_locked(&self.freeze_read(super::VECTORS, 6)?)
                }
                Profile::Counter => {
                    self.freeze_wait(0x4602, 1)?;
                    let sp = machine.cpu[3] as usize;
                    ensure(
                        self.freeze_read(0x314, 2)? == [0x62, 0x40]
                            && self.freeze_read(0x4400, 32)? == machine.ram[0x4400..0x4420]
                            && self.freeze_read(0x4440, 6)? == machine.ram[0x101 + sp..0x107 + sp],
                        "Restored counter frame differs.",
                    )?;
                    self.freeze_write(0x100, &machine.ram[0x100..0x120])?;
                    self.freeze_write(0x4601, &[2])?;
                    self.freeze_wait(0x4604, 15)?;
                    self.freeze_wait(0x4602, 1)?;
                    ensure(
                        self.freeze_read(0x4500, 32)? == machine.ram[0x4400..0x4420],
                        "C64-side expansion read failed.",
                    )?;
                    self.freeze_write(0x4601, &[3])?;
                    sleep(Duration::from_millis(100));
                    self.freeze_wait(0x4602, 1)?;
                    let a = u16::from_le_bytes(machine.ram[0x4400..0x4402].try_into().unwrap());
                    ensure(
                        self.freeze_read(0x4400, 2)? == a.wrapping_add(1).to_le_bytes(),
                        "First resumed tick mismatch.",
                    )?;
                    monitor.diagnostic(format!(
                        "Counter restored at {a}, next tick {}.",
                        a.wrapping_add(1)
                    ));
                    self.freeze_write(0x4601, &[0])?;
                    self.freeze_wait(0x4602, 0)
                }
            }
        };
        resume().map_err(|e| format!("{e} Expansion already restored. {note}"))?;
        Ok(note)
    }
}

#[cfg(test)]
pub(super) fn check_counter_file(path: &Path, original: &[u8]) -> Result<u16> {
    let cp = Checkpoint::read(path)?;
    let mut image = original.to_vec();
    image[OFFSET..OFFSET + 32].copy_from_slice(&cp.machine.ram[0x4400..0x4420]);
    ensure(
        cp.expansion == image,
        "Unexpected changes outside test pattern.",
    )?;
    let tick = u16::from_le_bytes(cp.machine.ram[0x4400..0x4402].try_into().unwrap());
    eprintln!(
        "Reopened tick {tick}, full expansion matched, controller {:02x?}",
        cp.controller
    );
    Ok(tick)
}

#[cfg(test)]
#[path = "frogger_hardware.rs"]
mod frogger_hardware;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frogger_prg_preserves_georam_or_stops_before_launch() {
        let config = |mode: &str, cart: &str, size: &str| -> configuration::Snapshot {
            serde_json::from_value(serde_json::json!({
                "version":1, "product":"C64 Ultimate", "firmware":"1.2.1",
                "created":"", "name":"", "description":"",
                "settings":{"C64 and Cartridge Settings":{
                    "RAM Expansion Unit":mode, "REU Size":size, "Cartridge":cart,
                    "REU Preload":"Disabled", "Command Interface":"Disabled"
                }}
            }))
            .unwrap()
        };
        let geo = "GeoRAM Mode";
        let size = "128 KB";
        for raw in [false, true] {
            assert_eq!(
                direct_launch(&config(geo, "", size), raw),
                Ok(Some(CheckpointMemory::GeoRam(131072)))
            );
            assert_eq!(direct_launch(&config("Disabled", "", size), raw), Ok(None));
            assert!(direct_launch(&config(geo, "Action Replay", size), raw).is_err());
            assert!(direct_launch(&config(geo, "", "8 MB"), raw).is_err());
            assert!(direct_launch(&config("unknown", "", size), raw).is_err());
        }
        let reu = config("Enabled", "", size);
        assert_eq!(direct_launch(&reu, false), Ok(None));
        assert_eq!(
            direct_launch(&reu, true),
            Ok(Some(CheckpointMemory::Reu(131072)))
        );
        assert!(direct_launch(&config("Enabled", "Action Replay", size), true).is_err());
    }

    #[test]
    fn uncrunched_frogger_requires_full_known_image() {
        assert_eq!(uncrunched_prg(&[1, 8]), Ok(false));
        let mut fake = vec![0; 64750];
        fake[..4].copy_from_slice(&[0x14, 3, 0x3c, 3]);
        assert!(uncrunched_prg(&fake[..4]).is_err());
        assert!(uncrunched_prg(&fake).is_err());
    }
    #[test]
    fn crt_requires_whole_image_digest_and_skips_packet_headers() {
        let mut fake = vec![0; 64 + 8 * 8208];
        for (i, packet) in fake[64..].chunks_exact_mut(8208).enumerate() {
            packet[..16].fill(0xff);
            packet[16..].fill(i as u8);
        }
        assert!(frogger_crt_ram(&fake).is_err());
        assert!(frogger_crt_ram(&fake[..65536]).is_err());
        let ram = unpack_frogger_banks(&fake[64..]);
        assert_eq!(&ram[0x314..0x316], &[0x3c, 3]);
        assert_eq!(ram[0x33c], 0x78);
        for i in 0..8 {
            assert_eq!(ram[i * 8192], i as u8);
            assert_eq!(ram[(i + 1) * 8192 - 1], i as u8);
        }
    }

    fn example() -> Checkpoint {
        let mut s = Snapshot {
            ram: vec![0; 65536],
            color: vec![4; 1024],
            cpu: vec![0x12, 7, 0x56, 0xf1, 0x2f, 0x37],
            vic: [0; 47],
            cia: [0; 32],
        };
        s.cia[4..6].copy_from_slice(&[0x25, 0x40]);
        s.cia[14..16].copy_from_slice(&[1, 8]);
        s.cia[30..32].copy_from_slice(&[8, 8]);
        s.ram[..2].copy_from_slice(&s.cpu[4..]);
        s.ram[0x1f2..0x1f8].copy_from_slice(&[0x56, 7, 0x12, 0x21, 0x5f, 0x40]);
        s.ram[0x314..0x316].copy_from_slice(&[0x62, 0x40]);
        s.ram[0x4000..0x4000 + COUNTER.len()].copy_from_slice(COUNTER);
        s.ram[0x4400] = 7;
        for i in 3..32 {
            s.ram[0x4400 + i] = i as u8 ^ 7 ^ 0xa5;
        }
        let mut expansion = vec![1; 131072];
        expansion[OFFSET..OFFSET + 32].copy_from_slice(&s.ram[0x4400..0x4420]);
        Checkpoint {
            mode: reu::Mode::Reu,
            profile: Profile::Counter,
            machine: s,
            controller: [0; 10],
            expansion,
        }
    }
    #[test]
    fn wizball_hardware_frame_and_controller_checks() {
        let mut c = example();
        c.profile = Profile::Wizball;
        let s = &mut c.machine;
        s.cpu[3] = 0x78;
        s.cpu[5] = 0x35;
        s.ram[1] = 0x35;
        s.ram[0x179..0x17c].copy_from_slice(&[0x20, 0x54, 0x69]);
        s.ram[0xfffa..].copy_from_slice(&[0x66, 0x7c, 0, 0, 0x78, 0x7c]);
        s.ram[0x7c66..0x7c6e].copy_from_slice(&super::super::WIZBALL_NMI);
        s.ram[0x7c78..0x7c88].copy_from_slice(&super::super::WIZBALL_IRQ);
        s.ram[0xb1d0] = 2;
        s.ram[0x69] = 0x60;
        s.ram[0x6000] = 48;
        s.vic[0x12] = 48;
        s.vic[0x1a] = 0xf1;
        s.cia[30..32].copy_from_slice(&[1, 1]);
        let bytes = c.encode().unwrap();
        assert!(Checkpoint::decode(&bytes).unwrap().profile == Profile::Wizball);
        assert!(CheckpointMemory::inspect(&bytes).is_err());
        assert_eq!(
            CheckpointMemory::inspect_for(NativeGame::Wizball, &bytes),
            Ok(CheckpointMemory::Reu(131072))
        );
        for address in [0xfffa, 0xfffe, 0x7c78, 0x7c66, 0x179, 0x6000] {
            c.machine.ram[address] ^= 0x10;
            assert!(c.validate().is_err());
            c.machine.ram[address] ^= 0x10;
        }
        c.machine.cia[30] = 0;
        assert!(c.validate().is_err());
        c.machine.cia[30] = 1;
        c.controller[0] = 0x80;
        assert!(c.validate().is_err());
        c.mode = reu::Mode::GeoRam;
        c.controller = GEO_SELECTORS;
        let geo = c.encode().unwrap();
        assert_eq!(
            CheckpointMemory::inspect_for(NativeGame::Wizball, &geo),
            Ok(CheckpointMemory::GeoRam(131072))
        );
        assert!(CheckpointMemory::inspect_for(NativeGame::Frogger, &geo).is_err());
        assert!(Checkpoint::decode(&geo).unwrap().controller == GEO_SELECTORS);
        for image in [&bytes, &geo] {
            check_wizball_stack(image);
            check_wizball_mapping(image);
        }
        c.expansion.fill(0);
        assert!(c.validate().is_err());
    }

    fn check_wizball_mapping(image: &[u8]) {
        let mut c = Checkpoint::decode(image).unwrap();
        for pair in [[0x22, 0x3d], [0x2f, 0x35]] {
            c.machine.cpu[4..].copy_from_slice(&pair);
            assert!(c.validate().is_err(), "reject mismatched RAM and CPU ports");
            c.machine.ram[..2].copy_from_slice(&pair);
            let saved = Checkpoint::decode(&c.encode().unwrap()).unwrap();
            assert_eq!(saved.machine.cpu[4..], pair);
            let code = native::wizball_return(&saved.machine).unwrap();
            assert_eq!(
                &code[5..13],
                &[0xa9, pair[0], 0x85, 0, 0xa9, pair[1], 0x85, 1]
            );
        }
        for pair in [[0x22, 0x35], [0x2f, 0x3d], [0x22, 0x3f], [0x20, 0x3d]] {
            c.machine.cpu[4..].copy_from_slice(&pair);
            c.machine.ram[..2].copy_from_slice(&pair);
            assert!(c.validate().is_err());
        }
    }

    fn check_wizball_stack(image: &[u8]) {
        // The first gameplay failure had P=$21 and PC=$6FCB at SP=$72.
        for sp in [0x70, 0x72, 0x77, 0x78, 0xfc, 0x6f, 0xfd] {
            let mut c = Checkpoint::decode(image).unwrap();
            c.machine.cpu[3] = sp;
            let frame = 0x101 + usize::from(sp);
            c.machine.ram[frame..frame + 3].copy_from_slice(&[0x21, 0xcb, 0x6f]);
            if sp == 0x6f || sp == 0xfd {
                assert!(c.validate().is_err());
                continue;
            }
            let restored = Checkpoint::decode(&c.encode().unwrap()).unwrap();
            assert_eq!(restored.machine.cpu[3], sp);
            assert_eq!(&restored.machine.ram[frame..frame + 3], &[0x21, 0xcb, 0x6f]);
            c.machine.ram[frame] |= 4;
            assert!(c.validate().is_err());
        }
    }

    #[test]
    fn round_trip_and_tamper_detection() {
        let bytes = example().encode().unwrap();
        assert!(
            CheckpointMemory::inspect(&bytes).is_err(),
            "Reject counter fixtures in game slots"
        );
        assert!(Checkpoint::decode(&bytes).unwrap().encode().unwrap() == bytes);
        for i in [0, 8, 9, 1000, 66000, 66700, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert!(Checkpoint::decode(&bad).is_err());
        }
        for i in [0, 8, 1024, bytes.len() - 1] {
            assert!(Checkpoint::decode(&bytes[..i]).is_err());
        }
    }
    #[test]
    fn rejects_armed_controller_or_inconsistent_images() {
        let mut c = example();
        for i in [0, 8] {
            c.controller[i] = 0x80;
            assert!(c.validate().is_err());
            c.controller[i] = 0;
        }
        c.expansion[OFFSET] ^= 1;
        assert!(c.validate().is_err());
        c.expansion[OFFSET] ^= 1;
        c.machine.ram[0x1f3] ^= 1;
        assert!(c.validate().is_err());
    }
    #[test]
    fn georam_round_trip_and_selector_guards() {
        let mut c = example();
        c.mode = reu::Mode::GeoRam;
        c.machine.ram[0x4600] = 1;
        c.machine.ram[0x4402] = 1;
        c.expansion[OFFSET + 2] = 1;
        c.controller = GEO_SELECTORS;
        let bytes = c.encode().unwrap();
        assert!(bytes.starts_with(GEO_MAGIC));
        assert_eq!(Checkpoint::decode(&bytes).unwrap().encode().unwrap(), bytes);
        for index in [0, 1, 9] {
            c.controller[index] ^= 1;
            assert!(c.validate().is_err());
            c.controller[index] ^= 1;
        }
        c.profile = Profile::Frogger;
        assert!(c.validate().is_err());
        c.profile = Profile::Counter;
        c.mode = reu::Mode::Reu;
        assert!(c.validate().is_err());
    }
    #[test]
    fn frogger_probe_reuses_session_guard() {
        for mode in [reu::Mode::Reu, reu::Mode::GeoRam] {
            let (client, server) = crate::ultimate::tests::frogger_probe_machine();
            let (send, receive) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                let _guard = client.lock_mount_changes().unwrap();
                let result = client.checkpoint_profile(mode);
                assert!(client.mount_changes.try_lock().is_err());
                send.send(result.err()).unwrap();
            });
            let error = receive
                .recv_timeout(Duration::from_secs(5))
                .expect("Nested media lock")
                .unwrap();
            assert!(error.contains("Close the Ultimate menu"), "{error}");
            worker.join().unwrap();
            server.join().unwrap();
        }
    }
    #[test]
    fn identify_unique_geo_window_and_refuse_aliases() {
        let mut image = vec![0; 131072];
        let mut page = [0; 256];
        page[255] = 1;
        assert!(detect_page(&image, &page).is_err());
        assert!(detect_page(&image, &[0; 256]).is_err());
        for (index, bank, offset) in [
            (0, 0, 0),
            (63, 0, 63),
            (64, 1, 0),
            (323, 5, 3),
            (511, 7, 63),
        ] {
            image.fill(0);
            image[index * 256 + 255] = 1;
            let regs = detect_page(&image, &page).unwrap();
            assert_eq!(&regs[..2], &[offset, bank]);
            assert_eq!(geo_window(&image, &regs).unwrap(), page);
        }
        image[255] = 1;
        assert!(detect_page(&image, &page).is_err());
        assert!(detect_page(&image, &page[..255]).is_err());
        for (p, b) in [(64, 0), (0, 8)] {
            let mut regs = [0; 10];
            regs[0] = p;
            regs[1] = b;
            assert!(geo_window(&image, &regs).is_err());
        }
    }
    #[test]
    fn requires_same_reu_mapping() {
        let mut config:configuration::Snapshot=serde_json::from_value(serde_json::json!({
            "version":1,"product":"C64 Ultimate","firmware":"1.2.1","created":"","name":"","description":"",
            "settings":{"C64 and Cartridge Settings":{"Cartridge":"","REU Preload":"Disabled","Command Interface":"Disabled","RAM Expansion Unit":"Enabled","REU Size":"128 KB"}}
        })).unwrap();
        assert_eq!(mapping(&config, reu::Mode::Reu).unwrap(), 131072);
        for (k, v) in [
            ("RAM Expansion Unit", "GeoRAM Mode"),
            ("RAM Expansion Unit", "Disabled"),
            ("Cartridge", "Action Replay"),
            ("REU Preload", "Enabled"),
        ] {
            let before = config.clone();
            config
                .settings
                .get_mut("C64 and Cartridge Settings")
                .unwrap()
                .insert(k.into(), v.into());
            assert_eq!(
                mapping(&config, reu::Mode::GeoRam).is_ok(),
                v == "GeoRAM Mode"
            );
            assert!(mapping(&config, reu::Mode::Reu).is_err());
            config = before;
        }
    }
}
