//! Stack-only rendezvous for the transparent 0.6 cartridge.
//! The command address is derived from a fresh, unambiguous stack record.
use super::UltimateClient;
pub mod snapshot;
use crate::ultimate::live::freeze_probe::{Evidence, History};
use snapshot::capture::restore::timer_b;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Release {
    Normal = 0x5a,
    RestoreTimerB = 0x5b,
    DrainTimerB = 0x5c,
}

impl Release {
    // The cartridge NMI replaces the last vector on the wire. Require a
    // preceding game NMI and matching raster activity before consuming ICR.
    pub(crate) fn for_live_game(port: [u8; 2], h: &History) -> Release {
        let masks = h.interrupt_settings().map(|v| match v {
            Evidence::Confirmed(x) | Evidence::Inferred(x) => Some(x),
            Evidence::Unknown => None,
        });
        if port == [0x2f, 0x35]
            && h.fresh()
            && masks == [Some(1), Some(0), Some(10)]
            && h.irq.last.is_some_and(|a| timer_b::IRQS.contains(&a))
            && h.last_game_nmi.is_some_and(|a| timer_b::NMIS.contains(&a))
        {
            Release::DrainTimerB
        } else {
            Release::Normal
        }
    }

    pub fn restored(timer_b: bool) -> Self {
        if timer_b {
            Self::RestoreTimerB
        } else {
            Self::Normal
        }
    }
    pub fn timer_irqs() -> &'static [u16] {
        &timer_b::IRQS
    }
    pub fn timer_nmis() -> &'static [u16] {
        &timer_b::NMIS
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Frozen {
    sp: u8,
    record: [u8; 18],
}

impl Frozen {
    pub fn pc(self) -> u16 {
        u16::from_le_bytes([self.record[16], self.record[17]])
    }
    pub fn sp(self) -> u8 {
        self.sp
    }
    pub fn registers(self) -> [u8; 6] {
        let r = self.record;
        [r[14], r[13], r[12], r[15], r[11], r[10]]
    }
    fn command(self) -> u16 {
        0x100 + u16::from(self.sp.wrapping_sub(16))
    }
    pub fn resume(self, client: &UltimateClient) -> Result<(), String> {
        self.release(client, Release::Normal)
    }
    pub fn live_release(self, h: &History) -> Release {
        Release::for_live_game([self.record[11], self.record[10]], h)
    }
    pub fn release(self, client: &UltimateClient, mode: Release) -> Result<(), String> {
        let token = self.record[2..10].try_into().unwrap();
        if poll(client, token)? != Some(self) {
            return Err("Freeze changed before resume".into());
        }
        client.freeze_write(self.command(), &[mode as u8])
    }
}

fn decode(page: &[u8], token: [u8; 8]) -> Result<Option<Frozen>, String> {
    if page.len() != 256 || token == [0; 8] {
        return Err("Invalid freezer session".into());
    }
    let mut found = None;
    // Hardware pushes wrap inside page one. Scan the full ring and never
    // guess between competing records, including a split session token.
    for start in 0..256 {
        if page[start] != 0xa6 {
            continue;
        }
        let r: [u8; 18] = std::array::from_fn(|i| page[(start + i) & 255]);
        if r[2..10] != token || r[15] & 0x20 == 0 {
            continue;
        }
        // A successful HTTP write alone does not mean the CPU consumed it.
        if matches!(r[1], 0x5a..=0x5c) {
            return Err("Waiting for cartridge to release the stack".into());
        }
        if r[1] != 0 {
            continue;
        }
        if found.is_some() {
            return Err("Ambiguous freezer stack record".into());
        }
        found = Some(Frozen {
            sp: (start + 17) as u8,
            record: r,
        });
    }
    Ok(found)
}

pub fn poll(client: &UltimateClient, token: [u8; 8]) -> Result<Option<Frozen>, String> {
    decode(&client.freeze_read(0x100, 256)?, token)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dynamic_stack_and_stale_records() {
        let token = *b"LINKTEST";
        let mut r = [
            0xa6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x35, 0x2f, 0xe3, 0x5b, 0xa7, 0x23, 0x96, 0xc0,
        ];
        r[2..10].copy_from_slice(&token);
        for sp in 0usize..256 {
            let mut page = [0; 256];
            for (i, byte) in r.iter().enumerate() {
                page[(sp + 239 + i) & 255] = *byte;
            }
            let f = decode(&page, token).unwrap().unwrap();
            assert_eq!(f.sp() as usize, sp);
            assert_eq!(f.command() as usize, 0x100 + ((sp + 240) & 255));
            assert_eq!(f.pc(), 0xc096);
            assert_eq!(f.registers(), [0xa7, 0x5b, 0xe3, 0x23, 0x2f, 0x35]);
            assert_eq!(decode(&page, [1; 8]).unwrap(), None);
            page[(sp + 240) & 255] = 0x5a;
            assert!(decode(&page, token).is_err());
            page[(sp + 239) & 255] = 0;
            assert_eq!(decode(&page, token).unwrap(), None);
        }
        let mut page = [0; 256];
        page[3..18].copy_from_slice(&r[..15]); // Missing pushed status bit 5.
        assert_eq!(decode(&page, token).unwrap(), None);
        page[250..].copy_from_slice(&r[..6]);
        page[..12].copy_from_slice(&r[6..]);
        assert_eq!(decode(&page, token).unwrap().unwrap().sp(), 11);
        page[24..42].copy_from_slice(&r);
        assert!(decode(&page, token).is_err());
    }
}
