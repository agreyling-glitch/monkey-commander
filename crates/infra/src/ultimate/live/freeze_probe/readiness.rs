//! Passive evidence only. Nothing here authorises an IRQ patch or a restore.
use super::{Finding, Report};

#[derive(Clone, Copy, Default, Debug)]
pub struct Register {
    pub last: Option<u8>,
    pub writes: u64,
    pub changes: u64,
}

impl Register {
    pub(super) fn observe(&mut self, v: u8) {
        self.writes += 1;
        self.changes += u64::from(self.last.replace(v).is_some_and(|x| x != v));
    }
}

#[derive(Clone, Debug)]
pub struct Hardware {
    registers: Box<[Register; 104]>,
    pub vic_banks: u8,
    targets: [u16; 16],
    count: u64,
    periods: u16,
}
impl Default for Hardware {
    fn default() -> Self {
        Self {
            registers: Box::new([Register::default(); 104]),
            vic_banks: 0,
            targets: [0; 16],
            count: 0,
            periods: u16::MAX,
        }
    }
}
impl Hardware {
    pub const GROUPS: [(&'static str, u16, usize); 4] = [
        ("VIC-II", 0xd000, 47),
        ("SID", 0xd400, 25),
        ("CIA 1", 0xdc00, 16),
        ("CIA 2", 0xdd00, 16),
    ];
    pub fn groups(&self) -> impl Iterator<Item = (&'static str, u16, &[Register])> {
        let mut start = 0;
        Self::GROUPS.into_iter().map(move |(name, base, len)| {
            start += len;
            (name, base, &self.registers[start - len..start])
        })
    }
    pub(super) fn write(&mut self, a: u16, v: u8) {
        // Keep canonical addresses only. Mirrors may be other devices or RAM.
        let i = match a {
            0xd000..=0xd02e => a - 0xd000,
            0xd400..=0xd418 => 47 + (a - 0xd400),
            0xdc00..=0xdc0f => 72 + (a - 0xdc00),
            0xdd00..=0xdd0f => 88 + (a - 0xdd00),
            _ => return,
        };
        let reg = &mut self.registers[i as usize];
        reg.observe(v);
        if a == 0xdd00 {
            self.vic_banks |= 1 << (!v & 3);
        }
    }
    pub(super) fn interrupt(&mut self, v: u16) {
        if v != 0xff48 {
            self.target(v);
        }
    }
    pub(super) fn dispatch(&mut self, v: u16) {
        self.target(v);
    }
    fn target(&mut self, v: u16) {
        for i in 0..16 {
            if self.count < 16 && i == self.count as usize {
                self.targets[i] = v;
            }
            if self.targets[self.count as usize % (i + 1)] != v {
                self.periods &= !(1 << i);
            }
        }
        self.count += 1;
    }
    pub fn pattern(&self) -> &[u16] {
        let n = self.periods.trailing_zeros() as usize + 1;
        if n > 16 || self.count < 3 * n as u64 {
            return &[];
        }
        &self.targets[..n]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Incomplete,
    Expansion,
    Banking,
    Unstable,
    Kernal,
    Raster,
    MultiRaster,
    Custom,
}
impl Strategy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Incomplete => "Incomplete trace · repeat scan",
            Self::Expansion => "Cartridge or expansion · review mapping first",
            Self::Banking => "Bank-aware capture · verify mapping first",
            Self::Unstable => "No repeatable handoff · defer capture",
            Self::Kernal => "KERNAL interrupt handoff",
            Self::Raster => "Custom raster IRQ handoff",
            Self::MultiRaster => "Repeating raster IRQ sequence · inspect first handler",
            Self::Custom => "Custom IRQ · verify interrupt source",
        }
    }
}
#[derive(Debug, Clone)]
pub struct Comparison {
    pub matching: bool,
    pub timing: bool,
    pub banks: u8,
    pub previous_ranges: usize,
    excluded: [bool; 256],
}
impl Report {
    pub fn selection(&self) -> Strategy {
        if self.finding() == Finding::Incomplete {
            return Strategy::Incomplete;
        }
        if self.cart_signals != 0 || self.cart_io != 0 {
            return Strategy::Expansion;
        }
        if self.port_changes != 0 || self.hardware.vic_banks.count_ones() > 1 {
            return Strategy::Banking;
        }
        let pattern = self.hardware.pattern();
        if pattern.is_empty()
            || self.hardware.count != self.irq.hits
            || self.irq.changes > 0 && self.dispatch.hits > 0
            || self.nmi.hits > 0
            || self.brk > 0
            || self.map.depth > 1
            || self.map.irq_duration.count < 3
            || self.map.irq_duration.count + 1 < self.irq.hits
        {
            return Strategy::Unstable;
        }
        if self.finding() == Finding::Kernal {
            return Strategy::Kernal;
        }
        if self.map.irq_with_ack + 1 >= self.irq.hits {
            if pattern.len() > 1 {
                Strategy::MultiRaster
            } else {
                Strategy::Raster
            }
        } else {
            Strategy::Custom
        }
    }
    pub fn strategy(&self) -> &'static str {
        self.selection().label()
    }
    pub fn can_validate(&self) -> bool {
        self.finding() != Finding::Incomplete && self.comparison.is_none()
    }
    pub fn banks(&self) -> u8 {
        self.hardware.vic_banks
            | self.history.as_ref().map_or(0, |h| h.banks)
            | self.comparison.as_ref().map_or(0, |c| c.banks)
    }
    // Exclude the whole inferred VIC bank, including possible screen, character,
    // bitmap and sprite data. An unseen initial bank is always an unknown.
    pub fn candidates(&self) -> Vec<(u16, u16)> {
        if self.finding() == Finding::Incomplete
            || self.history.as_ref().is_some_and(|h| h.lost != 0)
            || self.comparison.as_ref().is_some_and(|c| !c.matching)
        {
            return vec![];
        }
        let banks = self.banks();
        self.ranges(|p| {
            banks & (1 << (p / 64)) != 0
                || self.history.as_ref().is_some_and(|h| h.touched[p])
                || self.comparison.as_ref().is_some_and(|c| c.excluded[p])
        })
    }
    pub(in crate::ultimate::live) fn compare(&mut self, previous: &Report) {
        let a = self.hardware.pattern();
        let b = previous.hardware.pattern();
        // A second scan can begin anywhere in a repeating sequence.
        let matching = previous.can_validate()
            && self.can_validate()
            && self.selection() == previous.selection()
            && (self.irq.changes == 0) == (previous.irq.changes == 0)
            && (self.dispatch.hits == 0) == (previous.dispatch.hits == 0)
            && a.len() == b.len()
            && (0..a.len()).any(|i| a.iter().eq(b.iter().cycle().skip(i).take(b.len())));
        let x = self.map.irq_duration;
        let y = previous.map.irq_duration;
        self.comparison = Some(Comparison {
            matching,
            timing: matching && x.count >= 3 && y.count >= 3 && x.min == y.min && x.max == y.max,
            banks: previous.banks(),
            previous_ranges: previous.candidates().len(),
            excluded: std::array::from_fn(|p| {
                let page = previous.map.pages[p];
                page.reads != 0
                    || page.writes != 0
                    || previous
                        .history
                        .as_ref()
                        .is_some_and(|h| h.lost != 0 || h.touched[p])
            }),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ultimate::live::freeze_probe::{Probe, WINDOW};
    fn trace(pattern: &[u16]) -> Report {
        let mut r = Report {
            elapsed: WINDOW,
            cycles: 4900000,
            ..Default::default()
        };
        for &v in pattern.iter().cycle().take(pattern.len() * 4) {
            r.hardware.interrupt(v);
            r.irq.hit(v);
            r.map.irq_duration.count += 1;
            r.map.irq_with_ack += 1;
        }
        r
    }
    #[test]
    fn compare_windows() {
        let mut a = trace(&[0x95e0]);
        let mut b = a.clone();
        assert_eq!(a.selection(), Strategy::Raster);
        a.map.pages[0x21].reads = 1;
        b.map.pages[0x36].writes = 1;
        a.hardware.write(0xdd00, 2);
        b.compare(&a);
        assert!(b.comparison.as_ref().unwrap().matching);
        assert_eq!(
            b.candidates(),
            [
                (0x8000, 0x9fff),
                (0x0800, 0x20ff),
                (0x2200, 0x35ff),
                (0xc000, 0xcfff),
                (0x3700, 0x3fff)
            ]
        );
        let mut changed = trace(&[0x9000]);
        changed.compare(&a);
        assert!(changed.candidates().is_empty());
    }
    #[test]
    fn strategies() {
        let mut a = trace(&[1, 2, 3]);
        assert_eq!(a.selection(), Strategy::MultiRaster);
        a.compare(&trace(&[2, 3, 1]));
        assert!(a.comparison.unwrap().matching);
        let mut r = trace(&[1]);
        r.map.irq_with_ack = 0;
        assert_eq!(r.selection(), Strategy::Custom);
        r.map.irq_duration.count = 0;
        assert_eq!(r.selection(), Strategy::Unstable);
        r.port_changes = 1;
        assert_eq!(r.selection(), Strategy::Banking);
        r.cart_io = 1;
        assert_eq!(r.selection(), Strategy::Expansion);
        r.lost = 1;
        assert_eq!(r.selection(), Strategy::Incomplete);
        let mut k = trace(&[0xff48]);
        for _ in 0..4 {
            k.dispatch.hit(0xea31);
            k.hardware.dispatch(0xea31);
        }
        assert_eq!(k.selection(), Strategy::Kernal);
    }
    #[test]
    fn register_writes_and_gaps() {
        let mut p = Probe::default();
        for addr in [0xd02e, 0xd418, 0xdc0f, 0xdd0f] {
            for data in [0, 1, 1] {
                p.cycle(addr, data, 0xfe);
            }
            p.cycle(addr, 9, 0xff);
        }
        for (_, _, group) in p.report.hardware.groups() {
            let r = group.last().unwrap();
            assert_eq!((r.last, r.writes, r.changes), (Some(1), 3, 1));
        }
        p.packet(std::time::Instant::now(), 1);
        assert!(
            p.report
                .hardware
                .groups()
                .all(|(_, _, g)| g.iter().all(|r| r.last.is_none()))
        );
    }
}
