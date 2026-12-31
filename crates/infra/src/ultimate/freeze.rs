//! Standalone Magic Desk restore cartridges for known RAM-resident programs.
//! The assembled sources beside this module build with Kick Assembler 5.25 (-binfile).
use super::{UltimateClient, read_response};
use std::{
    io::{Read, Seek, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub mod action_replay;
pub mod monkey;
mod kernal;
mod native;
mod wizball_launch;
mod reu_checkpoint;
pub use reu_checkpoint::{CheckpointMemory, FroggerMemory, NativeGame};
#[cfg(test)]
mod expansion_counter;
pub use kernal::frogger_checkpoint;

const CAPTURE: &[u8] = include_bytes!("freeze/capture.bin");
const LOADER: &[u8] = include_bytes!("freeze/restore.bin");
const RETURN: &[u8] = include_bytes!("freeze/wizball-return.bin");
const GUARD: &[u8] = include_bytes!("freeze/wizball-guard.bin");
const GUARD_ADDRESS: u16 = 0xff40;
// The IRQ trap now extends into the same page as the temporary NMI guard.
const _: () = assert!(HOOK as usize + CAPTURE.len() <= GUARD_ADDRESS as usize);
const PAGE: u16 = 0xfd00;
const HOOK: u16 = 0xfe00;
const BORROWED: usize = 0x300;
const COMMAND: u16 = 0xffd6;
const STATE: u16 = 0xffd7;
const VECTORS: u16 = 0xfffa;
const WIZBALL_NMI: [u8; 8] = [0x48, 0xad, 0x0d, 0xdd, 0x29, 1, 0xf0, 8];
const WIZBALL_IRQ: [u8; 16] = [
    0x48, 0xad, 0x19, 0xd0, 0x29, 1, 0xf0, 0xf8, 0x8d, 0x19, 0xd0, 0x98, 0x48, 0x8a, 0x48, 0xac,
];
const TIMEOUT: Duration = Duration::from_secs(3);

struct Snapshot {
    ram: Vec<u8>,
    color: Vec<u8>,
    vic: [u8; 47],
    cia: [u8; 32],
    cpu: Vec<u8>,
}

impl UltimateClient {
    pub(super) fn freeze_read(&self, address: u16, length: usize) -> Result<Vec<u8>, String> {
        let url = format!(
            "{}/machine:readmem?address={address:04x}&length={length}",
            self.base
        );
        let mut reply = self
            .headers(self.agent.get(url))
            .config()
            .timeout_global(Some(TIMEOUT))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        if !reply.status().is_success() {
            return Err(format!(
                "Cannot read C64 memory at ${address:04X} (HTTP {}).",
                reply.status()
            ));
        }
        let bytes = reply
            .body_mut()
            .with_config()
            .limit(length as u64 + 1)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        if bytes.len() != length {
            return Err(format!("Incomplete C64 memory at ${address:04X}."));
        }
        self.record(super::access::Observed::Memory);
        Ok(bytes)
    }

    fn freeze_write(&self, address: u16, data: &[u8]) -> Result<(), String> {
        let url = format!("{}/machine:writemem?address={address:04x}", self.base);
        let request = self
            .headers(self.agent.post(url))
            .header("Content-Type", "application/octet-stream")
            .config()
            .timeout_global(Some(TIMEOUT))
            .build();
        read_response::<serde::de::IgnoredAny>(request.send(data)).map(|_| ())
    }

    fn freeze_wait(&self, address: u16, value: u8) -> Result<(), String> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let reply = self.freeze_read(address, 1)?[0];
            if reply == value {
                return Ok(());
            }
            if address == COMMAND && value == 0x80 && reply == 0x81 {
                return Err("The 6510 could not switch between hidden RAM and I/O.".into());
            }
            if Instant::now() >= deadline {
                return Err("The C64 capture routine did not acknowledge the request.".into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn collect_frozen(&self, original: &[u8], wizball: bool) -> Result<Snapshot, String> {
        self.freeze_wait(STATE, 1)?;
        let cpu = self.freeze_read(0xffd0, 6)?;
        if !(32..=252).contains(&cpu[3]) || cpu[5] & 7 != 5 {
            return Err("This stack or CPU memory map is unsupported by Freeze to CRT.".into());
        }
        let mut ram = vec![0; 65536];
        for (begin, end) in [(0, 0x8000), (0x8000, 0xd000), (0xe000, 0x10000)] {
            ram[begin..end].copy_from_slice(&self.freeze_read(begin as u16, end - begin)?);
        }
        ram[usize::from(PAGE)..].copy_from_slice(original);
        // DMA sees I/O at $D000. Have the parked 6510 bank it out and copy the underlying RAM.
        for block in 0..16u8 {
            self.freeze_write(COMMAND, &[block])?;
            self.freeze_wait(COMMAND, 0x80)?;
            let start = 0xd000 + usize::from(block) * 256;
            ram[start..start + 256].copy_from_slice(&self.freeze_read(PAGE, 256)?);
        }
        self.read_snapshot(ram, cpu, wizball, STATE)
    }

    fn read_snapshot(&self, ram: Vec<u8>, cpu: Vec<u8>, wizball: bool, state: u16) -> Result<Snapshot, String> {
        let color = self.freeze_read(0xd800, 1024)?;
        let mut vic = [0; 47];
        vic[..30].copy_from_slice(&self.freeze_read(0xd000, 30)?);
        vic[32..].copy_from_slice(&self.freeze_read(0xd020, 15)?);
        // Reading D012 gives the beam position. Recover the programmed compare
        // from the raster-split record selected by Wizball's IRQ handler.
        vic[0x11] &= 0x7f;
        vic[0x12] = if wizball { raster_compare(&ram)? } else { 48 };
        let mut cia = [0; 32];
        for (index, base) in [(0, 0xdc00), (16, 0xdd00)] {
            cia[index..index + 8].copy_from_slice(&self.freeze_read(base, 8)?);
            cia[index + 14..index + 16].copy_from_slice(&self.freeze_read(base + 14, 2)?);
        }
        self.freeze_wait(state, 1)?;
        Ok(Snapshot {
            ram,
            color,
            vic,
            cia,
            cpu,
        })
    }

    fn release_freeze(&self, original: &[u8], wizball: bool) -> Result<(), String> {
        if self.freeze_read(HOOK, 16)? != CAPTURE[..16]
            || self.freeze_read(0xffd8, 6)? != original[BORROWED - 6..]
        {
            return Err("The program on the C64 changed during capture.".into());
        }
        if wizball && self.freeze_read(STATE, 1)?[0] == 1 {
            let cpu = self.freeze_read(0xffd0, 6)?;
            if let Ok(code) = return_code(&cpu, true) {
                self.freeze_write(0x0100, &code)?;
                // If the command reply was lost, the target can already have
                // jumped to the handoff. Check its state before retrying.
                if self.freeze_write(COMMAND, &[0xfe]).is_err()
                    && self.freeze_read(STATE, 1)?[0] == 1
                {
                    self.freeze_write(COMMAND, &[0xfe])?;
                }
                self.freeze_wait(STATE, 3)?;
                // The CPU is now waiting in unused stack space with timer A
                // masked. Finish every bulk DMA transfer before releasing it.
                let restore = self.restore_pages(original);
                let gate = 0x0100 + u16::from(RETURN[0]);
                let release = self.freeze_write(gate, &[0]);
                return restore.and(release);
            }
        }
        // The trap may still be armed, or may already have self-released.
        self.freeze_write(VECTORS, &original[BORROWED - 6..])?;
        self.freeze_write(COMMAND, &[0xff])?;
        thread::sleep(Duration::from_millis(100));
        if self.freeze_read(STATE, 1)?[0] == 1 {
            self.freeze_wait(STATE, 2)?;
        }
        if !wizball {
            return self.restore_pages(original);
        }
        // In this recovery path the CPU is running. Keep each DMA burst short.
        for (i, bytes) in original.chunks(16).enumerate() {
            let address = PAGE + (i * 16) as u16;
            self.freeze_write(address, bytes)?;
            if self.freeze_read(address, bytes.len())? != bytes {
                return Err("The original interrupt pages did not read back correctly.".into());
            }
        }
        Ok(())
    }

    fn restore_pages(&self, original: &[u8]) -> Result<(), String> {
        for _ in 0..2 {
            if self.freeze_write(PAGE, original).is_ok()
                && self
                    .freeze_read(PAGE, original.len())
                    .is_ok_and(|v| v == original)
            {
                return Ok(());
            }
        }
        Err("The original interrupt pages did not read back correctly.".into())
    }

    fn guard_wizball(&self, vectors: &[u8]) -> Result<Vec<u8>, String> {
        let mut saved = Vec::with_capacity(GUARD.len());
        for offset in (0..GUARD.len()).step_by(6) {
            saved.extend(
                self.freeze_read(GUARD_ADDRESS + offset as u16, (GUARD.len() - offset).min(6))?,
            );
        }
        let install = (|| {
            for (i, part) in GUARD.chunks(6).enumerate() {
                self.freeze_write(GUARD_ADDRESS + (i * 6) as u16, part)?;
            }
            self.freeze_write(VECTORS, &GUARD_ADDRESS.to_le_bytes())?;
            let mut original = self.freeze_read(PAGE, BORROWED)?;
            if original[BORROWED - 6..BORROWED - 4] != GUARD_ADDRESS.to_le_bytes()
                || original[BORROWED - 2..] != vectors[4..]
            {
                return Err("The active C64 program changed during capture setup.".into());
            }
            original[BORROWED - 6..BORROWED - 4].copy_from_slice(&vectors[..2]);
            let offset = usize::from(GUARD_ADDRESS - PAGE);
            original[offset..offset + saved.len()].copy_from_slice(&saved);
            Ok(original)
        })();
        if install.is_err() {
            self.remove_guard(&saved, vectors)?;
        }
        install
    }

    fn remove_guard(&self, saved: &[u8], vectors: &[u8]) -> Result<(), String> {
        let active = self.freeze_read(VECTORS, 2)?;
        if active == GUARD_ADDRESS.to_le_bytes() {
            self.freeze_write(VECTORS, &vectors[..2])?;
        } else if active != vectors[..2] {
            return Err("The active C64 program changed during capture setup.".into());
        }
        // An NMI may have fetched the guard vector just before the write.
        thread::sleep(Duration::from_millis(20));
        for (i, part) in saved.chunks(6).enumerate() {
            self.freeze_write(GUARD_ADDRESS + (i * 6) as u16, part)?;
        }
        Ok(())
    }

    pub fn freeze_to_crt(&self, path: &Path) -> Result<(), String> {
        self.freeze_crt(path, true)
    }

    pub fn freeze_wizball(&self, path: &Path) -> Result<(), String> {
        self.freeze_crt(path, false)
    }

    fn freeze_crt(&self, path: &Path, detect_game: bool) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("crt"))
        {
            return Err("Choose a destination with the .crt extension.".into());
        }
        self.check_freeze_menu()?;
        let vectors = self.freeze_read(VECTORS, 6)?;
        let entry = self.freeze_read(0x7c78, 8)?;
        if (vectors[..2] != [0x66, 0x7c] || vectors[4..] != [0x78, 0x7c])
            && detect_game
            && self.looks_like_frogger()?
        {
            return self.freeze_frogger_locked(path);
        }
        let wizball = self.check_irq_locked(&vectors, &entry, detect_game)?;
        let snapshot = self.capture_irq_locked(&vectors, wizball, |original| {
            self.collect_frozen(original, wizball)
        })?;
        let image = snapshot.cartridge(wizball)?;
        crate::safe_write::write_staged(path, true, |file, _| file.write_all(&image))
            .map_err(|e| e.to_string())
    }

    fn check_wizball_locked(&self, vectors: &[u8]) -> Result<(), String> {
        let entry = self.freeze_read(0x7c78, 8)?;
        self.check_irq_locked(vectors, &entry, false).map(drop)
    }

    fn check_irq_locked(
        &self,
        vectors: &[u8],
        entry: &[u8],
        detect_game: bool,
    ) -> Result<bool, String> {
        let unsupported = "Start PAL OneLoad64 Wizball or a supported PAL OneLoad64 Frogger game before capturing.";
        if vectors[..2] != [0x66, 0x7c] || vectors[4..] != [0x78, 0x7c] {
            return Err(unsupported.into());
        }
        let heartbeat = if entry == &WIZBALL_IRQ[..8]
            && self.freeze_read(0x7c80, 8)? == WIZBALL_IRQ[8..]
            && self.freeze_read(0x7c66, 8)? == WIZBALL_NMI
        {
            0xb1d0 // raster split table index
        } else if detect_game && entry == [0x48, 0xa9, 1, 0x8d, 0x19, 0xd0, 0xee, 3]
            && self.freeze_read(0x7c50, 16)? == b"MC-FREEZE-TEST01"
        {
            0xc103
        } else {
            return Err(unsupported.into());
        };
        // Old code can remain in RAM after a reset or cartridge switch. Verify
        // the program is actually servicing its raster IRQ before installing anything.
        let first = self.freeze_read(heartbeat, 1)?;
        let until = Instant::now() + Duration::from_secs(1);
        while self.freeze_read(heartbeat, 1)? == first {
            if Instant::now() >= until {
                return Err(
                    "No active game interrupt detected. Resume the C64 before capturing.".into(),
                );
            }
            thread::sleep(Duration::from_millis(17));
        }
        Ok(heartbeat == 0xb1d0)
    }

    // Caller holds the media lock. Keep both capture formats on the same
    // NMI guard and release path, including failed or cancelled exports.
    fn capture_irq_locked<T>(
        &self,
        vectors: &[u8],
        wizball: bool,
        parked: impl FnOnce(&[u8]) -> Result<T, String>,
    ) -> Result<T, String> {
        let original = if wizball {
            let mode: serde_json::Value =
                self.get(Self::SYSTEM_MODE)?;
            if mode
                .pointer("/U64 Specific Settings/System Mode/current")
                .and_then(|v| v.as_str())
                != Some("PAL")
            {
                return Err("Wizball capture requires a PAL C64 video clock.".into());
            }
            self.guard_wizball(vectors)?
        } else {
            self.freeze_read(PAGE, BORROWED)?
        };
        let mut mailbox = [0; 18];
        mailbox[6] = 0x80;
        mailbox[8..14].copy_from_slice(&original[BORROWED - 6..]);
        mailbox[17] = u8::from(wizball);
        // The short-lived NMI guard keeps servicing Wizball while DMA holds
        // the CPU. Only the final two-byte vector write arms the capture IRQ.
        let install = self
            .freeze_write(HOOK, CAPTURE)
            .and_then(|()| self.freeze_write(0xffd0, &mailbox));
        if let Err(error) = install {
            self.freeze_write(HOOK, &original[0x100..0x100 + CAPTURE.len()])?;
            self.freeze_write(0xffd0, &original[0x2d0..0x2e2])?;
            if wizball {
                let offset = usize::from(GUARD_ADDRESS - PAGE);
                self.remove_guard(&original[offset..offset + GUARD.len()], vectors)?;
            }
            return Err(error);
        }
        let capture = self
            .freeze_write(VECTORS + 4, &HOOK.to_le_bytes())
            .and_then(|()| parked(&original));
        self.release_freeze(&original, wizball)
            .map_err(|e| format!("Could not verify capture cleanup: {e}"))?;
        capture
    }

    fn check_freeze_menu(&self) -> Result<(), String> {
        let menu = self
            .headers(self.agent.get(format!("{}/machine:menu_screen", self.base)))
            .call()
            .map_err(|e| e.to_string())?;
        match menu.status().as_u16() {
            404 => {}
            200 => {
                return Err("Close the Ultimate menu and start the game before capturing.".into());
            }
            status => return Err(format!("Cannot check the Ultimate menu (HTTP {status}).")),
        }
        Ok(())
    }
}

fn raster_compare(ram: &[u8]) -> Result<u8, String> {
    let table = usize::from(u16::from_le_bytes([ram[0x68], ram[0x69]]));
    let index = usize::from(ram[0xb1d0]);
    if index < 2 || index % 4 != 2 {
        return Err("Unrecognised Wizball raster split. Try capturing again.".into());
    }
    ram.get(table + index - 2)
        .copied()
        .ok_or_else(|| "Invalid Wizball raster table.".into())
}

fn return_code(cpu: &[u8], live: bool) -> Result<Vec<u8>, String> {
    let mut code = RETURN[8..].to_vec();
    // Only a cold boot needs to switch out the Magic Desk cartridge.
    // A live RAM launch can have writable GeoRAM at $DE00. Keep all
    // patch offsets and the on-disk CRT loader unchanged.
    if live {
        if !code.starts_with(&[0xa9, 0x80, 0x8d, 0x00, 0xde]) {
            return Err("Unexpected Wizball return routine.".into());
        }
        code[..5].fill(0xea);
    }
    if usize::from(cpu[3]) < code.len() + 8 {
        return Err("Too little unused C64 stack space for this checkpoint.".into());
    }
    for (&patch, value) in RETURN[..8].iter().zip([
        if live { 96 } else { 0 },
        cpu[3],
        cpu[1],
        cpu[2],
        cpu[0],
        cpu[4],
        cpu[5],
        u8::from(!live),
    ]) {
        code[usize::from(patch)] = value;
    }
    Ok(code)
}

#[test]
fn wizball_live_return_preserves_georam() {
    let cpu = [0, 0, 0, 0x7a, 0x2f, 0x35];
    assert_eq!(&return_code(&cpu, true).unwrap()[..5], &[0xea; 5]);
    assert_eq!(&return_code(&cpu, false).unwrap()[..5], &[0xa9, 0x80, 0x8d, 0, 0xde]);
}

// The first prototype stored a complete snapshot, but its boot code omitted
// Wizball's CIA2 timer. Upgrade only that exact loader when uploading a local CRT.
pub(super) fn upgrade_local_checkpoint(
    file: &mut std::fs::File,
) -> Result<Option<Vec<u8>>, String> {
    const BANK: usize = 8192;
    const PACKET: usize = BANK + 16;
    const SIZE: usize = 64 + 9 * PACKET;
    if file.metadata().map_err(|e| e.to_string())?.len() != SIZE as u64 {
        return Ok(None);
    }
    let mut image = vec![0; SIZE];
    file.read_exact(&mut image).map_err(|e| e.to_string())?;
    file.rewind().map_err(|e| e.to_string())?;
    if &image[..16] != b"C64 CARTRIDGE   " || &image[32..41] != b"MC FREEZE" || image[23] != 19 {
        return Ok(None);
    }
    for (i, packet) in image[64..].chunks_exact(PACKET).enumerate() {
        let mut header = *b"CHIP\x00\x00\x20\x10\x00\x00\x00\x00\x80\x00\x20\x00";
        header[11] = i as u8;
        if packet[..16] != header {
            return Ok(None);
        }
    }
    let boot = &image[80..80 + BANK];
    let mut legacy = boot[..346].to_vec();
    for reg in [0xbd, 0xc1, 0xc5, 0xc7, 0xc9] {
        legacy[reg] = 0;
    }
    if crc32fast::hash(&legacy) != 0xb3576607 {
        return Ok(None);
    }
    let ram: Vec<_> = image[64 + PACKET..]
        .chunks_exact(PACKET)
        .flat_map(|packet| packet[16..].iter().copied())
        .collect();
    if ram[0x7c66..0x7c6e] != [0x48, 0xad, 0x0d, 0xdd, 0x29, 1, 0xf0, 8]
        || ram[0xfffa..0xfffc] != [0x66, 0x7c]
        || ram[0xfffe..] != [0x78, 0x7c]
    {
        return Ok(None);
    }
    let mut vic: [u8; 47] = boot[0x800..0x82f].try_into().unwrap();
    vic[0x12] = raster_compare(&ram)?;
    Snapshot {
        ram,
        vic,
        color: boot[0x400..0x800].to_vec(),
        cia: boot[0x840..0x860].try_into().unwrap(),
        cpu: boot[0x860..0x866].to_vec(),
    }
    .cartridge(true)
    .map(Some)
}

/// Read only known Monkey Commander Wizball freezes. Rebuild the loader from
/// the saved registers and RAM and compare before accepting an imported CRT.
pub fn wizball_checkpoint(path: &Path) -> Result<Vec<u8>, String> {
    const PACKET: usize = 8208;
    const SIZE: usize = 64 + 9 * PACKET;
    let invalid = "Expected a Monkey Commander OneLoad64 Wizball freeze CRT.";
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() != SIZE as u64 {
        return Err(invalid.into());
    }
    let image = match upgrade_local_checkpoint(&mut file)? {
        Some(current) => current,
        None => {
            let mut bytes = vec![0; SIZE];
            file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
            bytes
        }
    };
    let snapshot = Snapshot::decode(&image);
    let ram = &snapshot.ram;
    if ram[0x7c66..0x7c6e] != [0x48, 0xad, 0x0d, 0xdd, 0x29, 1, 0xf0, 8]
        || ram[0x7c78..0x7c80] != [0x48, 0xad, 0x19, 0xd0, 0x29, 1, 0xf0, 0xf8]
        || ram[0xfffa..0xfffc] != [0x66, 0x7c] || ram[0xfffe..] != [0x78, 0x7c]
    {
        return Err(invalid.into());
    }
    if snapshot.cartridge(true)? != image {
        return Err(invalid.into());
    }
    Ok(image)
}

#[test]
fn checkpoint_accepts_only_wizball_and_intact_loader() {
    let mut ram = vec![0; 65536];
    ram[0x7c66..0x7c6e].copy_from_slice(&[0x48, 0xad, 0x0d, 0xdd, 0x29, 1, 0xf0, 8]);
    ram[0x7c78..0x7c80].copy_from_slice(&[0x48, 0xad, 0x19, 0xd0, 0x29, 1, 0xf0, 0xf8]);
    ram[0xfffa..0xfffc].copy_from_slice(&[0x66, 0x7c]);
    ram[0xfffe..].copy_from_slice(&[0x78, 0x7c]);
    let snapshot = Snapshot { ram, vic: [0; 47], color: vec![0; 1024], cia: [0; 32], cpu: vec![0, 0, 0, 220, 0, 5] };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("save.crt");
    let mut image = snapshot.cartridge(true).unwrap();
    std::fs::write(&path, &image).unwrap();
    assert_eq!(wizball_checkpoint(&path).unwrap(), image);
    image[81] ^= 1;
    std::fs::write(&path, image).unwrap();
    assert!(wizball_checkpoint(&path).is_err());
    std::fs::write(&path, snapshot.cartridge(false).unwrap()).unwrap();
    assert!(wizball_checkpoint(&path).is_err());
}

impl Snapshot {
    // Callers check the fixed 9-bank length before extracting register and RAM data.
    fn decode(image: &[u8]) -> Self {
        const PACKET: usize = 8208;
        let boot = &image[80..80 + 8192];
        let ram: Vec<_> = image[64 + PACKET..].chunks_exact(PACKET)
            .flat_map(|chip| chip[16..].iter().copied()).collect();
        Self {
            ram,
            vic: boot[0x800..0x82f].try_into().unwrap(),
            color: boot[0x400..0x800].to_vec(),
            cia: boot[0x840..0x860].try_into().unwrap(),
            cpu: boot[0x860..0x866].to_vec(),
        }
    }

    fn cartridge(&self, wizball: bool) -> Result<Vec<u8>, String> {
        let mut boot = vec![0xff; 8192];
        boot[..LOADER.len()].copy_from_slice(LOADER);
        boot[0x200..0x300].copy_from_slice(&self.ram[0x200..0x300]);
        boot[0x900..0xa00].copy_from_slice(&self.ram[0x300..0x400]);
        boot[0x400..0x800].copy_from_slice(&self.color);
        boot[0x800..0x82f].copy_from_slice(&self.vic);
        boot[0x840..0x860].copy_from_slice(&self.cia);
        boot[0x860..0x866].copy_from_slice(&self.cpu);
        boot[0x866] = 0;
        if wizball {
            let code = return_code(&self.cpu, false)?;
            boot[0x866] = code.len() as u8;
            boot[0x300..0x300 + code.len()].copy_from_slice(&code);
        }
        for (i, reg) in [4, 5, 1, 2, 0].into_iter().enumerate() {
            let offset = usize::from(LOADER[0xf0 + i]);
            boot[offset] = self.cpu[reg];
        }
        let mut crt = vec![0; 64];
        crt[..16].copy_from_slice(b"C64 CARTRIDGE   ");
        crt[19] = 64;
        crt[20] = 1;
        crt[23] = 19;
        crt[25] = 1;
        crt[32..41].copy_from_slice(b"MC FREEZE");
        for (bank, bytes) in std::iter::once(boot.as_slice())
            .chain(self.ram.chunks_exact(8192))
            .enumerate()
        {
            crt.extend_from_slice(b"CHIP");
            crt.extend_from_slice(&0x2010u32.to_be_bytes());
            for word in [0, bank as u16, 0x8000, 0x2000] {
                crt.extend_from_slice(&word.to_be_bytes());
            }
            crt.extend_from_slice(bytes);
        }
        Ok(crt)
    }
}
