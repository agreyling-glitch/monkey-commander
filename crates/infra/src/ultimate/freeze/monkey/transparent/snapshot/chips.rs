//! Fixed-layout $1000 record shared with monkey-freeze-08.asm.
//! Never infer a raster target from the live beam or an interrupt mask from ICR.
use super::{Engine, Result, WINDOW};
use crate::ultimate::live::freeze_probe::History;
pub(super) const LEN: usize = 128;
const CART: &[u8] = include_bytes!("../../../monkey-freeze-08.crt");
#[derive(Clone, Debug)]
pub(super) struct Chips(pub [u8; LEN]);

impl Chips {
    pub fn capture(
        engine: &mut Engine<'_>,
        ram: &[u8],
        raster: bool,
        trace: Option<&History>,
    ) -> Result<Self> {
        engine.write(WINDOW, &[0; LEN])?;
        engine.command(0x41)?;
        let mut data = [0; LEN];
        data.copy_from_slice(&engine.client.freeze_read(WINDOW, LEN)?);
        if data[127] != 0xa8 {
            return Err("Hardware capture unavailable".into());
        }
        // Only use the demo's known setup for this exact program revision.
        let demo = raster && ram[0xc000..0xc1fe] == CART[80 + 0x1000..80 + 0x11fe];
        Self::complete(data, ram, demo, trace)
    }

    fn complete(mut d: [u8; LEN], ram: &[u8], demo: bool, trace: Option<&History>) -> Result<Self> {
        if demo {
            d[47] = 7; // raster target and both cleared CIA masks
            d[18] = 200;
            d[48..73].copy_from_slice(&ram[0xc200..0xc219]);
            d[73..98].fill(1);
            // The demo changes only CIA1 timer A, stopped and latched.
            if d[102] == 0 {
                d[120] = 1;
                d.copy_within(100..102, 112);
            }
        } else if let Some(h) = trace.filter(|h| h.lost == 0) {
            let w = &h.chip_writes;
            if let (Some(ctrl), Some(line)) = (w[17], w[18])
                && ctrl & 127 == d[17]
            {
                d[17] = ctrl;
                d[18] = line;
                d[47] |= 1;
            }
            for i in 0..25 {
                if let Some(value) = w[47 + i] {
                    d[48 + i] = value;
                    d[73 + i] = 1;
                }
            }
            if let Some(mask) = h.cia_mask(0) {
                d[47] |= 2;
                d[121] = mask;
            }
            // Never enable an NMI source in the stackless transfer engine.
            if h.cia_mask(1) == Some(0) {
                d[47] |= 4;
            }
            for t in 0..4 {
                let base = 72 + (t / 2) * 16 + 4 + 2 * (t % 2);
                let pos = 100 + t * 3;
                if let (Some(lo), Some(hi)) = (w[base], w[base + 1]) {
                    let ctrl = d[pos + 2];
                    // A stopped counter may differ from its latch. Only reload
                    // if equal, or if CIA1 is running continuously from PHI2.
                    if (ctrl == 0 && (t < 2 || d[47] & 4 != 0) && d[pos..pos + 2] == [lo, hi])
                        || (t < 2 && ctrl == 1 && h.cia_mask(0).is_some())
                    {
                        d[112 + t * 2..114 + t * 2].copy_from_slice(&[lo, hi]);
                        d[120] |= 1 << t;
                    }
                }
            }
        }
        Self::parse(&d)
    }

    pub fn parse(raw: &[u8]) -> Result<Self> {
        let d: [u8; LEN] = raw
            .try_into()
            .map_err(|_| "Invalid hardware record length")?;
        if d[127] != 0xa8
            || d[47] > 7
            || d[73..98].iter().any(|v| *v > 1)
            || d[98] > 3
            || d[99] > 3
            || d[120] > 15
            || d[121] > 31
            || d[122..127] != [0; 5]
            || d[26] > 15
            || d[32..47].iter().any(|v| *v > 15)
        {
            return Err("Invalid hardware record".into());
        }
        for t in 0..4 {
            if d[120] & (1 << t) == 0 {
                continue;
            }
            let pos = 100 + 3 * t;
            match d[pos + 2] {
                0 if (t < 2 || d[47] & 4 != 0)
                    && d[pos..pos + 2] == d[112 + 2 * t..114 + 2 * t] =>
                {
                    ()
                }
                1 if t < 2 && d[47] & 2 != 0 => (),
                _ => return Err("Unsupported timer mode".into()),
            }
        }
        Ok(Self(d))
    }
    pub fn summary(&self) -> String {
        let d = &self.0;
        format!(
            "VIC ${:X} · IRQ {} · SID {}/25 · CIA {}/4",
            d[33],
            if d[47] & 1 != 0 {
                (u16::from(d[18]) + u16::from(d[17] >> 7) * 256).to_string()
            } else {
                "—".into()
            },
            d[73..98].iter().sum::<u8>(),
            d[120].count_ones()
        )
    }
    // A running, interrupt-masked CIA1 timer A advances even during a freeze.
    // Preserve its latch and control. Only its two counter bytes may drift.
    pub(super) fn same_game_bank_and_timers(&self, other: &[u8]) -> bool {
        let d = &self.0;
        d[98..100] == other[98..100] && (100..112).step_by(3).all(|i| {
            d[i + 2] == other[i + 2] && (d[i + 2] & 1 != 0 || d[i..i + 2] == other[i..i + 2])
        })
    }

    pub fn apply(&self, engine: &mut Engine<'_>) -> Result<()> {
        engine.write(WINDOW, &self.0)?;
        engine.command(0x51)?;
        self.verify(&engine.client.freeze_read(WINDOW, LEN)?)
    }
    fn verify(&self, after: &[u8]) -> Result<()> {
        let d = &self.0;
        for i in 0..47 {
            // $D011 shares the comparator high bit. The cartridge leaves
            // it alone when the saved comparator is unknown.
            if (i == 17 && d[47] & 1 == 0) || matches!(i, 18 | 19 | 20 | 25 | 30 | 31) {
                continue;
            }
            let mask = if i == 17 { 127 } else { 255 };
            if after[i] & mask != d[i] & mask {
                return Err(format!("VIC-II readback failed at ${:04X}", 0xd000 + i));
            }
        }
        if d[99] == 3 && after[98..100] != d[98..100] {
            return Err("VIC bank readback failed".into());
        }
        for i in 0..4 {
            if d[120] & (1 << i) == 0 {
                continue;
            }
            let p = 100 + i * 3;
            if d[p + 2] != after[p + 2] || (matches!(d[p + 2],0|8) && d[p..p + 2] != after[p..p + 2]) {
                return Err("CIA timer readback failed".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_trace_skips_unknown_registers() {
        let mut h = History::default();
        h.chip_writes[47] = Some(0x32);
        h.chip_writes[18] = Some(150);
        let mut d = [0; LEN];
        d[127] = 0xa8;
        let c = Chips::complete(d, &[], false, Some(&h)).unwrap();
        assert_eq!(c.0[47], 0);
        assert_eq!(c.0[48], 0x32);
        assert_eq!(c.0[73..98].iter().sum::<u8>(), 1);
        h.lost = 1;
        assert_eq!(Chips::complete(d, &[], false, Some(&h)).unwrap().0, d);
    }

    #[test]
    fn only_running_timer_a_may_advance() {
        let mut a = Chips([0; LEN]);
        let mut b = a.0;
        b[100] = 4;
        assert!(!a.same_game_bank_and_timers(&b));
        a.0[102] = 1;
        b[102] = 1;
        assert!(a.same_game_bank_and_timers(&b));
        b[103] = 1;
        assert!(!a.same_game_bank_and_timers(&b));
    }

    #[test]
    fn demo_verifies_colour_and_timer_and_rejects_unsupported_modes() {
        let mut d = [0; LEN];
        d[127] = 0xa8;
        d[100] = 42;
        let c = Chips::complete(d, &vec![0; 65536], true, None).unwrap();
        assert_eq!(c.0[120], 1);
        assert!(c.verify(&d).is_ok());
        d[33] = 1;
        assert!(c.verify(&d).is_err());
        d[33] = 0;
        d[100] = 41;
        assert!(c.verify(&d).is_err());
        let mut invalid = c.0;
        invalid[102] = 8;
        assert!(Chips::parse(&invalid).is_err());
    }
}
