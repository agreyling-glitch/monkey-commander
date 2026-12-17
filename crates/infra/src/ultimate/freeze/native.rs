//! Restore a validated PAL KERNAL interrupt frame without mounting a cartridge.
//! The host never DMAs through the I/O window. The resident stub banks out ROM
//! and I/O for five 4K blocks and echoes their contents through ordinary RAM.
use super::{Snapshot, UltimateClient, frogger_checkpoint};
use std::path::Path;

const STUB: &[u8] = include_bytes!("native.bin");
const CMD: u16 = 0xc2ff;
pub(super) const HIDDEN: [u8; 5] = [0xa0, 0xb0, 0xd0, 0xe0, 0xf0];
type Result<T> = std::result::Result<T, String>;

pub(super) fn validate(s: &Snapshot) -> Result<()> {
    if s.ram.len() != 65536
        || s.color.len() != 1024
        || s.cpu.len() != 6
        || !(32..=249).contains(&s.cpu[3])
        || s.cpu[4] != 0x2f
        || !matches!(s.cpu[5] & 7, 6 | 7)
        || s.vic[0x1a] & 15 != 0
        || s.cia[14..16] != [1, 8]
        || s.cia[30..32] != [8, 8]
        || s.cia[4..6] != [0x25, 0x40]
    {
        return Err("Unsupported PAL KERNAL restore state.".into());
    }
    let sp = s.cpu[3] as usize;
    if s.ram[0x104 + sp] & 0x34 != 0x20 {
        return Err("Invalid KERNAL interrupt return frame.".into());
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Handoff {
    Counter,
    Frogger,
    Wizball,
}

#[derive(Clone, Copy)]
pub(super) enum Controller<'a> {
    Reu(&'a [u8; 10]),
    GeoRam {
        page: u8,
        bank: u8,
        window: &'a [u8],
    },
}

// Wizball enters the trap directly from a hardware IRQ. Its SP is
// immediately below P, PCL, PCH. While IRQ and timer NMI are masked,
// native.asm waits at $0160..$016F without using the stack. It jumps
// (never returns) to $0105 before TXS and enabling the timer. At that
// point only the return code below $0160 needs NMI headroom, checked
// separately by return_code. Gameplay can legitimately reach SP=$72.
const WIZ_WAIT: usize = 0x60;
const WIZ_WAIT_END: u8 = WIZ_WAIT as u8 + 16;

pub(super) fn wizball_return(s: &Snapshot) -> Result<Vec<u8>> {
    if s.ram.len() != 65536 || s.color.len() != 1024 || s.cpu.len() != 6 {
        return Err("Invalid Wizball snapshot dimensions.".into());
    }
    if !(WIZ_WAIT_END..=0xfc).contains(&s.cpu[3]) {
        return Err(format!(
            "Unsupported Wizball IRQ stack pointer ${:02X}. Try capturing again.",
            s.cpu[3]
        ));
    }
    if !matches!(s.cpu[4..], [0x2f, 0x35] | [0x22, 0x3d]) {
        return Err(format!(
            "Unsupported Wizball 6510 mapping ${:02X}/${:02X}.",
            s.cpu[4], s.cpu[5]
        ));
    }
    if s.ram[..2] != s.cpu[4..]
        || s.ram[0x101 + s.cpu[3] as usize] & 0x34 != 0x20
        || s.ram[0xfffa..0xfffc] != [0x66, 0x7c]
        || s.ram[0xfffe..] != [0x78, 0x7c]
        || s.ram[0x7c66..0x7c6e] != super::WIZBALL_NMI
        || s.ram[0x7c78..0x7c88] != super::WIZBALL_IRQ
        || s.vic[0x1a] & 15 != 1
        || s.vic[0x12] != super::raster_compare(&s.ram)?
        || s.cia[14..16] != [1, 8]
        || s.cia[30..32] != [1, 1]
    {
        return Err("Unsupported Wizball hardware interrupt frame or timing.".into());
    }
    let code = super::return_code(&s.cpu, false)?;
    if code.len() > WIZ_WAIT || !code.starts_with(&[0xa9, 0x80, 0x8d, 0, 0xde]) {
        return Err("Unexpected Wizball handoff layout.".into());
    }
    Ok(code)
}

impl UltimateClient {
    /// Experimental opt-in restore from a validated local PAL Frogger checkpoint.
    /// Requires cartridge-free, idle BASIC. Replaces the current session.
    /// Only the saved data is used. The embedded Magic Desk loader never runs.
    pub fn restore_frogger_native(&self, path: &Path) -> Result<()> {
        let s = Snapshot::decode(&frogger_checkpoint(path)?);
        self.restore_native(&s)?;
        self.check_frogger()
            .map_err(|e| format!("Restore sent. Could not confirm Frogger activity: {e}"))
    }

    pub(super) fn native_write(&self, start: u16, data: &[u8]) -> Result<()> {
        for (i, chunk) in data.chunks(4096).enumerate() {
            let addr = start + (4096 * i) as u16;
            self.freeze_write(addr, chunk)?;
            if self.freeze_read(addr, chunk.len())? != chunk {
                return Err(format!("Native restore readback failed at ${addr:04X}."));
            }
        }
        Ok(())
    }

    pub(super) fn write_hidden_ram(&self, cmd: u16, ram: &[u8]) -> Result<()> {
        for high in HIDDEN {
            let a = usize::from(high) << 8;
            let data = &ram[a..a + 4096];
            self.native_write(0x8000, data)?;
            self.freeze_write(cmd, &[high])?;
            self.freeze_wait(cmd, 0x80)?;
            if self.freeze_read(0x9000, 4096)? != data {
                return Err(format!("Hidden RAM verification failed at ${a:04X}."));
            }
        }
        Ok(())
    }

    pub(super) fn restore_native(&self, s: &Snapshot) -> Result<()> {
        validate(s)?;
        let _guard = self.lock_mount_changes()?;
        self.restore_native_locked(s, None, Handoff::Counter)
    }

    pub(super) fn require_native_basic(&self) -> Result<()> {
        self.check_freeze_menu()?;
        let config = self.read_configuration()?.snapshot;
        let cart = config
            .settings
            .get("C64 and Cartridge Settings")
            .and_then(|m| m.get("Cartridge"))
            .and_then(|v| v.as_str());
        if cart != Some("") || self.video_standard()?.current != "PAL" {
            return Err("Native restore requires PAL and no selected cartridge.".into());
        }
        let screen = self.freeze_read(0x400, 1000)?;
        if !screen.windows(5).any(|w| w == [2, 1, 19, 9, 3])
            || !screen.windows(6).any(|w| w == [18, 5, 1, 4, 25, 46])
            || self.freeze_read(0x314, 6)? != [0x31, 0xea, 0x66, 0xfe, 0x47, 0xfe]
            || self.freeze_read(198, 1)? != [0]
        {
            return Err("Reset to idle BASIC before native restore.".into());
        }
        Ok(())
    }

    pub(super) fn restore_native_locked(
        &self,
        s: &Snapshot,
        controller: Option<Controller<'_>>,
        kind: Handoff,
    ) -> Result<()> {
        let frogger = kind == Handoff::Frogger;
        let wiz_return = if kind == Handoff::Wizball {
            Some(wizball_return(s)?)
        } else {
            validate(s)?;
            None
        };
        self.require_native_basic()?;
        let mut stub = [0; 768];
        if let Some(Controller::Reu(regs)) = controller {
            if regs[0] & 0x80 != 0 || regs[8] & 0x80 != 0 {
                return Err("Armed REU or enabled REU interrupts.".into());
            }
            stub[0x270..0x27a].copy_from_slice(regs);
        }
        if let Some(Controller::GeoRam { page, bank, window }) = controller {
            if page >= 64 || window.len() != 256 {
                return Err("Invalid GeoRAM window.".into());
            }
            stub[0x270..0x272].copy_from_slice(&[page, bank]);
        }
        stub[..STUB.len()].copy_from_slice(STUB);
        stub[0x200..0x22f].copy_from_slice(&s.vic);
        stub[0x240..0x260].copy_from_slice(&s.cia);
        stub[0x260..0x266].copy_from_slice(&s.cpu);
        stub[0x266] = match kind {
            Handoff::Counter => 0,
            Handoff::Frogger => 1,
            Handoff::Wizball => 2,
        };
        let handoff = if frogger { 0xc2e0 } else { 0x100 };
        self.native_write(0xc000, &stub)?;
        self.native_write(0x277, b"SYS49152\r")?;
        let transfer = || -> Result<()> {
            self.freeze_write(198, &[9])?;
            self.freeze_wait(CMD, 0x80)?;
            if let Some(Controller::Reu(regs)) = controller {
                self.freeze_write(CMD, &[2])?;
                self.freeze_wait(CMD, 0x80)?;
                if self.freeze_read(0xc280, 10)? != *regs {
                    return Err("REU controller readback failed.".into());
                }
            }
            if let Some(Controller::GeoRam { window, .. }) = controller {
                self.freeze_write(CMD, &[3])?;
                self.freeze_wait(CMD, 0x80)?;
                if self.freeze_read(0x8000, 256)? != window {
                    return Err("GeoRAM window readback failed.".into());
                }
            }
            self.write_hidden_ram(CMD, &s.ram)?;
            self.native_write(0x8000, &s.color)?;
            self.freeze_write(CMD, &[1])?;
            self.freeze_wait(CMD, 0x80)?;
            if self
                .freeze_read(0xd800, 1024)?
                .iter()
                .zip(&s.color)
                .any(|(a, b)| (a ^ b) & 15 != 0)
            {
                return Err("Colour RAM verification failed.".into());
            }
            // $00/$01 belong to the CPU. The stack is inactive until the tail.
            self.native_write(2, &s.ram[2..0x100])?;
            self.native_write(0x100, &s.ram[0x100..0xa000])?;
            self.native_write(0xc300, &s.ram[0xc300..0xd000])?;
            if let Some(code) = &wiz_return {
                self.native_write(0x100, code)?;
            }
            self.native_write(handoff, &[0])?;
            self.freeze_write(CMD, &[0xff])?;
            self.freeze_wait(handoff, 0xa5)?;
            let end = if frogger { 0xc2e0 } else { 0xc300 };
            self.native_write(0xc000, &s.ram[0xc000..end])?;
            if self.freeze_read(handoff, 1)? != [0xa5] {
                return Err("Native handoff changed.".into());
            }
            Ok::<(), String>(())
        };
        transfer().map_err(|e| {
            format!("{e} Native restore incomplete. Reset to BASIC before retrying.")
        })?;
        // A lost acknowledgement may mean execution already resumed.
        self.freeze_write(handoff, &[0x5a]).map_err(|e| {
            format!("Native handoff unconfirmed. Check the C64 before resetting or retrying. {e}")
        })?;
        if frogger {
            // Wait for a real KERNAL tick before reclaiming the tail.
            let tick = self.freeze_read(0xa2, 1)?;
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(30));
                if self.freeze_read(0xa2, 1)? != tick {
                    return self.native_write(0xc2e0, &s.ram[0xc2e0..0xc300]);
                }
            }
            return Err("No KERNAL tick after Frogger handoff.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_rejects_unsafe_frames_and_mappings() {
        assert!(STUB.len() <= 512);
        let mut s = Snapshot {
            ram: vec![0; 65536],
            color: vec![0; 1024],
            cpu: vec![0, 0, 0, 0xf1, 0x2f, 0x37],
            vic: [0; 47],
            cia: [0; 32],
        };
        s.ram[0x1f5] = 0x21;
        s.cia[4..6].copy_from_slice(&[0x25, 0x40]);
        s.cia[14..16].copy_from_slice(&[1, 8]);
        s.cia[30..32].copy_from_slice(&[8, 8]);
        validate(&s).unwrap();
        for (i, b) in [(3, 31), (3, 250), (4, 0), (5, 0x35)] {
            let old = std::mem::replace(&mut s.cpu[i], b);
            assert!(validate(&s).is_err());
            s.cpu[i] = old;
        }
        s.ram[0x1f5] = 0x31;
        assert!(validate(&s).is_err());
        s.ram[0x1f5] = 0x21;
        s.vic[0x1a] = 1;
        assert!(validate(&s).is_err());
        s.vic[0x1a] = 0;
        s.ram.pop();
        assert!(validate(&s).is_err());
    }
}
