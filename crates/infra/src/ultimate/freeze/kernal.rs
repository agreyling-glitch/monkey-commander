//! RAM-resident games using the PAL KERNAL IRQ stack and timer A.
//! A title must also have a known idle workspace and a game-specific heartbeat.
use super::{Snapshot, UltimateClient};
use std::{
    io::{Read, Write},
    path::Path,
    thread,
    time::Duration,
};

pub(super) const TRAP: &[u8] = include_bytes!("kernal-capture.bin");
const TAIL: &[u8] = include_bytes!("kernal-return.bin");
const PAGE: u16 = 0xc000;
const COMMAND: u16 = 0xc2d6;
const STATE: u16 = COMMAND + 1;
const IRQ: [u8; 6] = [0x31, 0xea, 0x66, 0xfe, 0x47, 0xfe];

struct Profile {
    code: &'static [(u16, u32)],
    workspace_crc: u32,
    heartbeat: u16,
}

const FROGGER: Profile = Profile {
    code: &[
        (0x5c70, 0x1054a454),
        (0x97b0, 0xf608bd19),
        (0x6000, 0x0f5c5e0a),
    ],
    workspace_crc: 0xc8bdfa47,
    heartbeat: 0x4005,
};

impl Profile {
    fn identify(
        &self,
        mut read: impl FnMut(u16, usize) -> Result<Vec<u8>, String>,
    ) -> Result<Vec<u8>, String> {
        for &(addr, crc) in self.code {
            if crc32fast::hash(&read(addr, 32)?) != crc {
                return Err(
                    "Unrecognised game code. Start the supported OneLoad64 version.".into(),
                );
            }
        }
        let original = read(PAGE, 768)?;
        if crc32fast::hash(&original) != self.workspace_crc || read(0x314, 6)? != IRQ {
            return Err("Unexpected capture workspace or interrupt vectors.".into());
        }
        Ok(original)
    }

    fn check(&self, client: &UltimateClient) -> Result<Vec<u8>, String> {
        client.check_freeze_menu()?;
        if client.video_standard()?.current != "PAL" {
            return Err("This save state requires PAL mode.".into());
        }
        let original = self.identify(|a, n| client.freeze_read(a, n))?;
        if client.freeze_read(0xd01a, 1)?[0] & 15 != 0
            || client.freeze_read(0xdc0e, 2)? != [1, 8]
            || client.freeze_read(0xdd0e, 2)? != [8, 8]
        {
            return Err("Unsupported interrupt or timer configuration.".into());
        }
        let clock = client.freeze_read(0xa2, 1)?;
        let first = client.freeze_read(self.heartbeat, 32)?;
        for _ in 0..10 {
            thread::sleep(Duration::from_millis(55));
            if client.freeze_read(0xa2, 1)? != clock
                && client.freeze_read(self.heartbeat, 32)? != first
            {
                if client.freeze_read(PAGE, 768)? != original {
                    return Err("Frogger workspace changed during the activity check.".into());
                }
                return Ok(original);
            }
        }
        Err("No active game detected. Choose a speed and start playing before saving.".into())
    }

    fn cartridge(&self, snapshot: &Snapshot) -> Result<Vec<u8>, String> {
        let ram = &snapshot.ram;
        self.identify(|a, n| Ok(ram[a as usize..a as usize + n].to_vec()))?;
        let sp = snapshot.cpu[3] as usize;
        if !(32..=249).contains(&sp)
            || snapshot.cpu[4] != 0x2f
            || snapshot.cpu[5] & 7 != 6
            || snapshot.vic[0x1a] & 15 != 0
            || snapshot.cia[14..16] != [1, 8]
            || snapshot.cia[30..32] != [8, 8]
            || snapshot.cia[4..6] != [0x25, 0x40]
            || ram[0x104 + sp] & 0x34 != 0x20
        {
            return Err("Unsupported KERNAL stack frame, memory map or timer.".into());
        }
        let mut image = snapshot.cartridge(false)?;
        image[32..41].copy_from_slice(b"MC KERNAL");
        let boot = &mut image[80..];
        boot[0x866] = 1;
        boot[0x180..0x180 + TAIL.len()].copy_from_slice(TAIL);
        Ok(image)
    }
}

pub(super) fn validate_frogger(snapshot: &Snapshot) -> Result<(), String> {
    let sp = snapshot.cpu[3] as usize;
    let pc = u16::from_le_bytes([snapshot.ram[0x105 + sp], snapshot.ram[0x106 + sp]]);
    if (0xc000..0xc300).contains(&pc) {
        return Err("Interrupt inside Frogger workspace.".into());
    }
    FROGGER.cartridge(snapshot).map(drop)
}

impl UltimateClient {
    /// This probe never installs a hook or writes to the C64.
    pub fn check_frogger(&self) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        self.check_frogger_locked().map(drop)
    }

    /// Caller holds the media session for the whole checkpoint operation.
    pub(super) fn check_frogger_locked(&self) -> Result<Vec<u8>, String> {
        FROGGER.check(self)
    }

    pub(super) fn looks_like_frogger(&self) -> Result<bool, String> {
        let (address, crc) = FROGGER.code[0];
        Ok(crc32fast::hash(&self.freeze_read(address, 32)?) == crc)
    }

    pub fn freeze_frogger(&self, path: &Path) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        self.freeze_frogger_locked(path)
    }

    pub(super) fn freeze_frogger_locked(&self, path: &Path) -> Result<(), String> {
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("crt"))
        {
            return Err("Choose a destination with the .crt extension.".into());
        }
        let original = FROGGER.check(self)?;
        let mut work = original.clone();
        work[0x131..0x131 + TRAP.len()].copy_from_slice(TRAP);
        work[0x2d0..0x2db].fill(0);
        work[0x2d6] = 0x80;
        work[0x2db] = 0xea;
        work[0x2dc] = 0;
        let capture = (|| {
            self.freeze_write(PAGE, &work)?;
            if self.freeze_read(PAGE, 768)? != work || self.freeze_read(0x314, 6)? != IRQ {
                return Err(String::from("Game changed while preparing capture."));
            }
            self.freeze_write(0x315, &[0xc1])?;
            self.freeze_wait(STATE, 1)?;
            let cpu = self.freeze_read(0xc2d0, 6)?;
            let mut ram = vec![0; 65536];
            for (a, b) in [(0, 0x8000), (0x8000, 0xd000)] {
                ram[a..b].copy_from_slice(&self.freeze_read(a as u16, b - a)?);
            }
            ram[0xc000..0xc300].copy_from_slice(&original);
            // Bank out both I/O and the KERNAL ROM for the underlying pages.
            for page in 0..48u8 {
                self.freeze_write(COMMAND, &[page + 48])?;
                self.freeze_wait(COMMAND, 0x80)?;
                let a = 0xd000 + page as usize * 256;
                ram[a..a + 256].copy_from_slice(&self.freeze_read(PAGE, 256)?);
            }
            let mut snapshot = self.read_snapshot(ram, cpu, false, STATE)?;
            // The running counter is not its reload latch.
            snapshot.cia[4..6].copy_from_slice(&0x4025u16.to_le_bytes());
            snapshot.cia[8..12].copy_from_slice(&self.freeze_read(0xdc08, 4)?);
            self.freeze_wait(STATE, 1)?;
            Ok(snapshot)
        })();
        self.release_kernal(&original)
            .or_else(|_| self.release_kernal(&original))
            .map_err(|e| format!("Could not verify capture cleanup: {e}"))?;
        let image = FROGGER.cartridge(&capture?)?;
        crate::safe_write::write_staged(path, true, |f, _| f.write_all(&image))
            .map_err(|e| e.to_string())
    }

    fn release_kernal(&self, original: &[u8]) -> Result<(), String> {
        let vector = self.freeze_read(0x314, 6)?;
        if vector == [0x31, 0xc1, 0x66, 0xfe, 0x47, 0xfe] {
            self.freeze_write(0x315, &[0xea])?;
        } else if vector != IRQ {
            return Err("Interrupt vectors changed during capture.".into());
        }
        // Allow an IRQ already dispatched to reach the mailbox before testing it.
        thread::sleep(Duration::from_millis(20));
        if self.freeze_read(STATE, 1)? == [1] && self.freeze_read(0xc131, 16)? == TRAP[..16] {
            self.freeze_write(COMMAND, &[0xff])?;
            self.freeze_wait(STATE, 2)?;
        }
        thread::sleep(Duration::from_millis(20));
        if self.freeze_read(PAGE, original.len())? == original {
            return Ok(());
        }
        // Do not overwrite a different program if the machine was reset.
        for &(addr, crc) in FROGGER.code {
            if crc32fast::hash(&self.freeze_read(addr, 32)?) != crc {
                return Err("Program changed during capture.".into());
            }
        }
        self.freeze_write(PAGE, original)?;
        if self.freeze_read(PAGE, 768)? != original || self.freeze_read(0x314, 6)? != IRQ {
            return Err("Failed to restore the capture workspace.".into());
        }
        Ok(())
    }
}

pub fn frogger_checkpoint(path: &Path) -> Result<Vec<u8>, String> {
    const SIZE: usize = 64 + 9 * 8208;
    let mut image = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(SIZE as u64 + 1).read_to_end(&mut image))
        .map_err(|e| e.to_string())?;
    if image.len() != SIZE
        || &image[32..41] != b"MC KERNAL"
        || FROGGER.cartridge(&Snapshot::decode(&image))? != image
    {
        return Err("Expected a Monkey Commander Frogger save state.".into());
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernal_round_trip_and_guards() {
        let profile = Profile {
            code: &[],
            workspace_crc: crc32fast::hash(&[0; 768]),
            heartbeat: 0,
        };
        let mut frame = Snapshot {
            ram: vec![0; 65536],
            color: vec![0; 1024],
            vic: [0; 47],
            cia: [0; 32],
            cpu: vec![0, 0, 0, 0xf3, 0x2f, 0x36],
        };
        frame.ram[0x314..0x31a].copy_from_slice(&IRQ);
        frame.ram[0x1f7] = 0x20;
        frame.cia[4..6].copy_from_slice(&[0x25, 0x40]);
        frame.cia[14..16].copy_from_slice(&[1, 8]);
        frame.cia[30..32].copy_from_slice(&[8, 8]);
        let image = profile.cartridge(&frame).unwrap();
        assert_eq!(profile.cartridge(&Snapshot::decode(&image)).unwrap(), image);
        assert!(FROGGER.cartridge(&frame).is_err());
        assert!(0x180 + TAIL.len() <= 0x200 && 0x131 + TRAP.len() <= 0x2d0);
        frame.cpu[3] = 255;
        assert!(profile.cartridge(&frame).is_err());
        frame.cpu[3] = 0xf3;
        for a in [0x314, 0xc000, 0x1f7] {
            frame.ram[a] ^= 0x10;
            assert!(profile.cartridge(&frame).is_err());
            frame.ram[a] ^= 0x10;
        }
        frame.vic[0x1a] = 1;
        assert!(profile.cartridge(&frame).is_err());
    }
}
