//! VICE sometimes stacks a JSR destination with an incorrect high byte
//! when the cart takes over. A low PC or stacked return alone is ambiguous.
//! Match only observed transitions in the exact tested PRG builds.
use super::super::poll;
use super::{AtomicBool, Frozen, Ordering, Result, UltimateClient, write_checked};

pub(super) const HEAD_OVER_HEELS: &str =
    "7582b4cd54d6429da350b3e9703123b723b9f5ff502c96b7bd5dd8705d302182";

pub(super) const PAPERBOY: &str =
    "17197ca9c08717468e5cc9f20e15ef817fa393b399d16012e3d445e3ae9692ab";

struct Call {
    prg: &'static str,
    port: u8,
    damaged: u16,
    ret: u16,
    caller: [u8; 10], // ret - 6 through ret + 3, including JSR
    entry: [u8; 8],
}

const CALLS: [Call; 5] = [
    Call {
        // Head Over Heels
        prg: HEAD_OVER_HEELS,
        port: 0x30,
        damaged: 0xff3d,
        ret: 0x9fb1,
        caller: [0x9f, 0xf0, 0xfb, 0x60, 0x20, 0x3d, 0x9f, 0x38, 0xf0, 0x01],
        entry: [0xa9, 0x35, 0x85, 0x01, 0xad, 0x5b, 0x60, 0xd0],
    },
    Call {
        // Paperboy
        prg: PAPERBOY,
        port: 0x35,
        damaged: 0x071e,
        ret: 0xa712,
        caller: [0xa5, 0x9d, 0x02, 0xa6, 0x20, 0x1e, 0xa7, 0xdd, 0x0b, 0xa6],
        entry: [0x18, 0xbd, 0x96, 0xa6, 0x7d, 0x14, 0xa6, 0x9d],
    },
    Call {
        // The Great Giana Sisters
        prg: "4e91a06d423258a60f9aeaa6789964dca743520a65108318fd584cf72e8fce9a",
        port: 0x35,
        damaged: 0xff40,
        ret: 0x9ebb,
        caller: [0x08, 0xb9, 0x16, 0x04, 0x20, 0x40, 0x9f, 0x99, 0x1f, 0x04],
        entry: [0xaa, 0xbd, 0x20, 0x9c, 0x60, 0xa0, 0x00, 0x98],
    },
    Call {
        // Pac-Mania
        prg: "332f216228720298434879d37725cf255611721ba6eeaf34f3c3d83be573c46a",
        port: 0x15,
        damaged: 0x0085,
        ret: 0x5622,
        caller: [0x64, 0x4c, 0x23, 0x56, 0x20, 0x85, 0x65, 0x68, 0xa8, 0x68],
        entry: [0xa5, 0xcd, 0x4a, 0x4a, 0x4a, 0x8d, 0x84, 0x65],
    },
    Call {
        // Barbarian - The Ultimate Warrior, Side 1
        prg: "7b955f209b64eea4430d23d9e48a14f9a4f27d6367c8e23a0c70681dd320af01",
        port: 0x35,
        damaged: 0x002e,
        ret: 0x9b6f,
        caller: [0x9b, 0x20, 0xfe, 0x9b, 0x20, 0x2e, 0x9c, 0xfe, 0x3f, 0x02],
        entry: [0xbd, 0x39, 0x02, 0x29, 0x10, 0xf0, 0x22, 0xa9],
    },
];

impl Call {
    fn matches(&self, frame: Frozen, id: &str) -> bool {
        frame.pc() == self.damaged && frame.record[10..12] == [self.port, 0x2f] && id == self.prg
    }
    fn return_matches(&self, frame: Frozen, page: &[u8]) -> bool {
        stacked_return(frame, page) == Some(self.ret)
    }
    fn repair(&self, mut frame: Frozen, ram: &[u8]) -> Option<Frozen> {
        let (ret, target) = interrupted_jsr(frame, ram)?;
        if ret != usize::from(self.ret)
            || ram.get(ret.checked_sub(6)?..ret + 4)? != self.caller
            || ram.get(target..target + 8)? != self.entry
        {
            return None;
        }
        frame.record[17] = ram[ret];
        Some(frame)
    }
}

fn stacked_return(frame: Frozen, page: &[u8]) -> Option<u16> {
    let byte = |i| page.get(usize::from(frame.sp.wrapping_add(i))).copied();
    Some(u16::from_le_bytes([byte(1)?, byte(2)?]))
}

// Decode the actual call, including a stack wrap at $01ff. A matching
// low byte alone is not authority to alter an arbitrary game's PC.
fn interrupted_jsr(frame: Frozen, ram: &[u8]) -> Option<(usize, usize)> {
    let ret = usize::from(stacked_return(frame, ram.get(256..512)?)?);
    let &[0x20, lo, hi] = ram.get(ret.checked_sub(2)?..=ret)? else {
        return None;
    };
    let [pc_lo, pc_hi] = frame.pc().to_le_bytes();
    (lo == pc_lo && hi != pc_hi).then_some((ret, usize::from(u16::from_le_bytes([lo, hi]))))
}

impl Frozen {
    pub(super) fn has_interrupted_call(self, id: &str, ram: &[u8]) -> bool {
        CALLS
            .iter()
            .any(|call| call.matches(self, id) && call.repair(self, ram).is_some())
    }

    pub fn verify_interrupted_call(
        self,
        client: &UltimateClient,
        stop: &AtomicBool,
        id: &str,
    ) -> Result<Self> {
        let Some(call) = CALLS.iter().find(|c| c.matches(self, id)) else {
            return Ok(self);
        };
        // Use the double-read transfer engine for RAM hidden by ROML.
        let image = self.capture(client, stop, false, None, |_| {})?;
        let Some(fixed) = call.repair(self, &image.ram) else {
            return Ok(self);
        };
        let token = self.record[2..10].try_into().unwrap();
        let page = client.freeze_read(256, 256)?;
        if super::decode(&page, token)? != Some(self)
            || !call.return_matches(self, &page)
            || stop.load(Ordering::Acquire)
        {
            return Err("Freeze changed before JSR correction".into());
        }
        write_checked(client, 256 + u16::from(self.sp), &fixed.record[17..])?;
        if poll(client, token)? != Some(fixed) {
            return Err("JSR correction verification failed".into());
        }
        Ok(fixed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_calls_require_matching_program_cpu_stack_and_code() {
        for (call, target) in CALLS
            .iter()
            .zip([0x9f3du16, 0xa71e, 0x9f40, 0x6585, 0x9c2e])
        {
            let mut frame = Frozen {
                sp: 0xfe,
                record: [0; 18],
            };
            frame.record[10..12].copy_from_slice(&[call.port, 0x2f]);
            frame.record[16..].copy_from_slice(&call.damaged.to_le_bytes());
            assert!(call.matches(frame, call.prg));
            assert!(!call.matches(frame, "another release"));
            let mut other = frame;
            other.record[10] ^= 1;
            assert!(!call.matches(other, call.prg));
            let mut ram = vec![0; 65536];
            let ret = call.ret as usize;
            ram[ret - 6..ret + 4].copy_from_slice(&call.caller);
            let start = target as usize;
            ram[start..start + 8].copy_from_slice(&call.entry);
            [ram[511], ram[256]] = call.ret.to_le_bytes();
            let fixed = call.repair(frame, &ram).unwrap();
            assert_eq!(fixed.pc(), target);
            assert_eq!(fixed.record[..17], frame.record[..17]);
            assert!(!call.matches(fixed, call.prg));
            assert_eq!(interrupted_jsr(fixed, &ram), None);
            let mut wrong_low = frame;
            wrong_low.record[16] ^= 1;
            assert_eq!(interrupted_jsr(wrong_low, &ram), None);
            assert_eq!(interrupted_jsr(frame, &ram[..511]), None);
            for address in [511, 256, ret - 2, ret - 1, ret, start] {
                ram[address] ^= 1;
                assert_eq!(call.repair(frame, &ram), None);
                ram[address] ^= 1;
            }
        }
    }
}
