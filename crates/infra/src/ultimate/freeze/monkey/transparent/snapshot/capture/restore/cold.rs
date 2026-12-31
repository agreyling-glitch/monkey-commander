//! Boot directly into the cartridge mailbox. No PRG or KERNAL startup code
//! runs between the reset and the verified return to the saved interrupt frame.
use super::*;
use crate::ultimate::monkey::transparent::Release;
use std::path::PathBuf;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SavedGame {
    pub game: Identity,
    pub path: PathBuf,
    pub slot: u8,
    pub digest: [u8; 32],
    pub profile: String,
    pub eligible: Result<()>,
}

impl State {
    fn check_cold_timing(&self) -> Result<()> {
        if self.timing == Some(Timing::FrameNmi) {
            return Err("Frame NMI needs a live timer latch. Load from a running game".into());
        }
        Ok(())
    }
}

impl SavedGame {
    fn metadata(b:&[u8])->Result<Metadata>{
        if b.len() < META + THUMB + 32 {
            return Err("Short game file".into());
        }
        let len = u32::from_le_bytes(b[14..18].try_into().unwrap()) as usize;
        if len > 65536 || META + len > b.len() {
            return Err("Invalid metadata".into());
        }
        let meta: Metadata =
            serde_json::from_slice(&b[META..META + len]).map_err(|e| e.to_string())?;
        Ok(meta)
    }

    /// Only complete PRG saves that support standalone restore belong in a library archive.
    pub fn standalone(bytes: &[u8]) -> Result<(Identity, u8)> {
        let meta = Self::metadata(bytes)?;
        State::decode(bytes, &meta.game, meta.slot)?.check_cold_timing()?;
        Ok((meta.game, meta.slot))
    }

    /// Validate portable snapshots before deriving any destination path.
    pub fn portable(path: &Path) -> Result<(Identity, u8, Vec<u8>)> {
        let b = Preview::read(path)?;
        let meta = Self::metadata(&b)?;
        if meta.game.source != "PRG" || meta.game.id.len()!=64 ||
            !meta.game.id.bytes().all(|v|v.is_ascii_hexdigit()) {
            return Err("Expected a PRG snapshot".into());
        }
        Preview::parse(&b,&meta.game,meta.slot)?;
        Ok((meta.game,meta.slot,b))
    }
    pub fn inspect(path: &Path) -> Result<(Self, Preview)> {
        let b = Preview::read(path)?;
        let meta=Self::metadata(&b)?;
        let game = meta.game;
        if path
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            != Some(game.id.as_str())
        {
            return Err("Game folder mismatch".into());
        }
        let slot = meta.slot;
        let preview = Preview::parse(&b, &game, slot)?;
        let state = State::decode(&b, &game, slot);
        let profile = match &state {
            Ok(s) => {
                let d = &s.image.chips.as_ref().unwrap().0;
                let sid = s.trace.confirmed[47..72].iter().flatten().count();
                let irq = if let Some(profile) = s.timing {
                    match profile {
                        Timing::RasterNmi => "CIA2 Timer A · PAL raster NMI".into(),
                        Timing::FrameNmi => "CIA2 Timer A frame NMI · live load only".into(),
                        Timing::FrameCheck => "CIA1 Timer B frame check".into(),
                    }
                } else if s.dual.is_some() {
                    "Barbarian · CIA1 timers A and B".into()
                } else if s.timer_b {
                    "Rotating IRQ · CIA2 Timer B NMI".into()
                } else if kernal::mapped(s.image.ram[1]) {
                    format!(
                        "KERNAL → ${:04X} · {} handler(s)",
                        kernal::vector(&s.image.ram),
                        s.cycle.len().max(1)
                    )
                } else if let Some(chain) = &s.dispatch {
                    format!(
                        "IRQ ${:04X} via ${:04X} · {} handlers",
                        s.irq,
                        chain.pointer,
                        chain.handlers.len()
                    )
                } else if s.cycle.is_empty() {
                    format!("fixed IRQ ${:04X}", s.irq)
                } else {
                    format!("{} raster handlers", s.cycle.len())
                };
                format!(
                    "Port ${:02X} · {irq} · line {} · CIA1 A {} · SID {sid}/25 confirmed",
                    s.image.ram[1],
                    s.raster,
                    if d[102] & 1 != 0 { "running" } else { "stopped" }
                )
            }
            Err(e) => format!("Capture only · {e}"),
        };
        let eligible = state.and_then(|s| s.check_cold_timing());
        Ok((
            Self {
                game,
                path: path.into(),
                slot,
                digest: preview.digest,
                profile,
                eligible,
            },
            preview,
        ))
    }

    pub fn prepare(&self, inferred: bool) -> Result<ColdStart> {
        let b = Preview::read(&self.path)?;
        let mut state = State::decode(&b, &self.game, self.slot)?;
        state.check_cold_timing()?;
        if b[b.len() - 32..] != self.digest {
            return Err("File changed. Refresh the library.".into());
        }
        let sid = state.stage_sid(inferred);
        state.stage_interrupts();
        Ok(ColdStart { state, sid })
    }
}

pub struct ColdStart {
    state: State,
    pub sid: usize,
}
impl ColdStart {
    pub fn timer_b(&self) -> bool {
        self.state.timer_b
    }
    pub fn irqs(&self) -> Vec<u16> {
        self.state.expected_irqs()
    }

    pub fn patch_boot(&self, crt: &mut [u8]) -> Result<()> {
        // Replace only unused game boot code. The normal NMI entry at $8100,
        // transfer engine and vector table are unchanged.
        let rom = crt.get_mut(80..80 + 8192).ok_or("Missing cartridge bank")?;
        if !rom.starts_with(&[9, 128, 9, 128, 0xc3, 0xc2, 0xcd, 0x38, 0x30])
            || rom[0x150..0x157] != [0x9a, 0xa0, 7, 0xb9, 0xf8, 0x9e, 0x48]
        {
            return Err("Unexpected game cartridge layout".into());
        }
        let d = &self.state.image.chips.as_ref().unwrap().0;
        let mut code = vec![0x78, 0xd8, 0xa9, 0x37, 0x85, 1, 0xa9, 0x2f, 0x85, 0];
        let mut store = |addr: u16, val: u8| {
            let [lo, hi] = addr.to_le_bytes();
            code.extend([0xa9, val, 0x8d, lo, hi]);
        };
        store(0xd01a, 0);
        store(0xd011, 0);
        store(0xd019, 15);
        store(0xdc0d, 0x7f);
        store(0xdd0d, 0x7f);
        store(0xdc00, 0xff);
        store(0xdc02, 0xff);
        store(0xdc03, 0);
        store(0xdd00, 0x94 | d[98]);
        store(0xdd02, 0x3f);
        store(0xdd03, 0);
        for t in 0..4 {
            let base = if t < 2 { 0xdc00 } else { 0xdd00 };
            let offset = (t % 2) as u16;
            let pos = 100 + 3 * t;
            // Exact running phase is unavailable. Interrupts remain masked.
            store(base + 14 + offset, 0);
            store(base + 4 + 2 * offset, d[pos]);
            store(base + 5 + 2 * offset, d[pos + 1]);
            store(base + 14 + offset, d[pos + 2] | 0x10);
        }
        // Synthetic SP=$ff. publish pushes the token, command and ready byte.
        for (i, value) in [0x37, 0x2f, 0, 0, 0, 0x24, 0, 0x80].into_iter().enumerate() {
            store(0x1f8 + i as u16, value);
        }
        code.extend([
            0xad, 0x0d, 0xdc, 0xad, 0x0d, 0xdd, 0xa2, 0xf7, 0x4c, 0x50, 0x81,
        ]);
        if code.len() > 247 {
            return Err("Boot code exceeds ROM area".into());
        }
        rom[9..9 + code.len()].copy_from_slice(&code);
        Ok(())
    }

    pub fn run(
        self,
        client: &UltimateClient,
        token: [u8; 8],
        stop: &AtomicBool,
        tracking: impl Fn() -> bool,
        sync: impl FnOnce([u8; 48]),
        progress: impl FnMut(usize),
    ) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            if stop.load(Ordering::Acquire) {
                return Err("Startup cancelled".into());
            }
            if tracking()
                && let Some(f) = crate::ultimate::monkey::transparent::poll(client, token)?
            {
                if f.sp() != 255 || f.pc() != 0x8000 {
                    return Err("Unexpected startup frame".into());
                }
                let vic = self.state.image.chips.as_ref().unwrap().0[..48].try_into().unwrap();
                let frame = f.restore_verified(client, stop, self.state.image, false, progress)?;
                if stop.load(Ordering::Acquire) {
                    return Err("Interrupted after transfer".into());
                }
                sync(vic);
                return frame.release(client, Release::restored(self.state.timer_b));
            }
            if Instant::now() > until {
                return Err("No cartridge startup frame or fresh trace".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[test]
#[ignore = "Local VICE cartridge and REST loopback only"]
fn cold_vice_loopback() {
    let file = PathBuf::from(std::env::var_os("MONKEY_COLD_FILE").unwrap());
    let (save, _) = SavedGame::inspect(&file).unwrap();
    let start = save.prepare(true).unwrap();
    let token = *b"LINKTEST";
    if let Some(path) = std::env::var_os("MONKEY_COLD_CRT") {
        let mut crt = include_bytes!("../../../../../monkey-freeze-09.crt").to_vec();
        start.patch_boot(&mut crt).unwrap();
        crt[80 + 0x1ef8..80 + 0x1f00].copy_from_slice(&token);
        std::fs::write(path, crt).unwrap();
        return;
    }
    let client = UltimateClient::new("127.0.0.1", 16518, "").unwrap();
    start
        .run(
            &client,
            token,
            &AtomicBool::new(false),
            || true,
            |_| {},
            |n| println!("Verified block {n}"),
        )
        .unwrap();
    if std::env::var_os("MONKEY_VICE_CAPTURE_TIMER").is_some() {
        let f = crate::ultimate::monkey::transparent::poll(&client, token)
            .unwrap()
            .unwrap();
        let image = f
            .capture(&client, &AtomicBool::new(false), false, None, |_| {})
            .unwrap();
        assert_eq!(image.chips.unwrap().0[111], 8);
        f.release(&client, Release::DrainTimerB).unwrap();
    }
    // Optional loopback harness freezes the emulator after each resume.
    // Exercise both transfer directions without modifying the source files.
    if let Some(second) = std::env::var_os("MONKEY_VICE_SECOND") {
        let read = |path: &Path| {
            let (entry, _) = SavedGame::inspect(path).unwrap();
            State::decode(&Preview::read(path).unwrap(), &save.game, entry.slot).unwrap()
        };
        let mut current = read(&file);
        for path in [Path::new(&second), file.as_path()] {
            let mut target = read(path);
            target.compare(&current).unwrap();
            let frozen = crate::ultimate::monkey::transparent::poll(&client, token)
                .unwrap()
                .unwrap();
            let next = frozen
                .restore_verified(&client, &AtomicBool::new(false), target.image, true, |_| {})
                .unwrap();
            next.release(&client, Release::restored(target.timer_b))
                .unwrap();
            current = read(path);
        }
    }
}
