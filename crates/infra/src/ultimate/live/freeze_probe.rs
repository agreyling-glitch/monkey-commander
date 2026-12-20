//! Passive, bounded summaries of 6510-only bus cycles. Never retain RAM contents or a trace.
mod history;
pub use history::{Evidence, History, MappingEvidence, Tracking};
mod mapping;
mod readiness;
pub use mapping::{Mapping, Page, Range};
pub use readiness::{Hardware, Register, Strategy};
use std::time::{Duration, Instant};

pub const WINDOW: Duration = Duration::from_secs(5);

#[derive(Clone, Default, Debug)]
pub enum Status {
    #[default]
    Idle,
    Starting,
    Running(Report),
    Complete(Report),
    Failed(String),
}
impl Status {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Starting | Self::Running(_))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Vector {
    pub last: Option<u16>,
    pub hits: u64,
    pub changes: u64,
}
impl Vector {
    fn hit(&mut self, address: u16) {
        if self.last.is_some_and(|old| old != address) {
            self.changes += 1;
        }
        self.last = Some(address);
        self.hits += 1;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    Incomplete,
    Uncertain,
    Kernal,
    Custom,
    Mixed,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub map: Mapping,
    pub history: Option<Box<History>>,
    pub hardware: Hardware,
    pub comparison: Option<readiness::Comparison>,
    pub elapsed: Duration,
    pub packets: u64,
    pub lost: u64,
    pub cycles: u64,
    pub irq: Vector,
    pub nmi: Vector,
    pub dispatch: Vector,
    pub brk: u64,
    pub port: Option<u8>,
    pub port_changes: u64,
    pub raster_ack: u64,
    pub cia_reads: [u64; 2],
    pub sid_writes: u64,
    pub voices: u8,
    pub cart_signals: u8,
    pub cart_io: u64,
}
impl Report {
    pub fn finding(&self) -> Finding {
        if self.lost != 0 || self.elapsed < WINDOW || self.cycles < 100_000 {
            return Finding::Incomplete;
        }
        if self.irq.changes > 0 || self.dispatch.changes > 0 {
            return Finding::Mixed;
        }
        if self.irq.hits < 3 {
            return Finding::Uncertain;
        }
        if self.irq.last == Some(0xff48) {
            if self.dispatch.hits < 3 {
                return Finding::Uncertain;
            }
            if self.dispatch.last == Some(0xea31) {
                return Finding::Kernal;
            }
        }
        Finding::Custom
    }
}

#[derive(Default)]
pub(super) struct Probe {
    pub report: Report,
    mapping: mapping::Tracker,
    start: Option<Instant>,
    pushes: u8,
    stack: u8,
    status: u8,
    low: Option<(u16, u8)>,
    dispatch_budget: u8,
}
impl Probe {
    pub fn packet(&mut self, now: Instant, missing: u16) {
        let r = &mut self.report;
        r.elapsed = now.duration_since(*self.start.get_or_insert(now));
        r.packets += 1;
        r.lost += u64::from(missing);
        if missing > 0 {
            self.mapping.gap(&mut r.map);
            r.hardware = Hardware::default();
            self.pushes = 0;
            self.low = None;
            self.dispatch_budget = 0;
            r.port = None;
        }
    }
    pub fn cycle(&mut self, addr: u16, data: u8, flags: u8) {
        if flags & 0x80 == 0 {
            return;
        }
        let read = flags & 1 != 0;
        let r = &mut self.report;
        r.cycles += 1;
        self.mapping.cycle(&mut r.map, r.cycles, addr, data, flags);
        if !read && (0xd000..=0xddff).contains(&addr) {
            r.hardware.write(addr, data);
        }
        // GAME# and EXROM# are active low. I/O addresses are evidence, not proof of mapping.
        r.cart_signals |= (!flags >> 5) & 3;
        match addr {
            1 if !read => {
                if r.port.is_some_and(|v| v != data) {
                    r.port_changes += 1;
                }
                r.port = Some(data);
            }
            0xd019 if !read && data & 1 != 0 => r.raster_ack += 1,
            0xdc0d | 0xdd0d if read => r.cia_reads[usize::from(addr == 0xdd0d)] += 1,
            0xd400..=0xd418 if !read => {
                r.sid_writes += 1;
                if addr <= 0xd414 {
                    r.voices |= 1 << ((addr - 0xd400) / 7);
                }
            }
            0xde00..=0xdfff => r.cart_io += 1,
            _ => {}
        }
        // Recognise the PC high/low and status pushes immediately preceding the
        // vector fetch. Ordinary reads of $FFFE or $0314 must not count as IRQs.
        self.dispatch_budget = self.dispatch_budget.saturating_sub(1);
        if let Some((base, lo)) = self.low.take()
            && read
            && addr == base + 1
        {
            let vector = u16::from_le_bytes([lo, data]);
            if base == 0xfffe || base == 0xfffa {
                self.mapping.enter(
                    &mut r.map,
                    r.cycles,
                    self.stack.wrapping_add(2),
                    base,
                    self.status & 0x10 != 0,
                );
            }
            match base {
                0xfffa => r.nmi.hit(vector),
                0xfffe if self.status & 0x10 != 0 => r.brk += 1,
                0xfffe => {
                    r.irq.hit(vector);
                    r.hardware.interrupt(vector);
                    if vector == 0xff48 {
                        self.dispatch_budget = 64;
                    }
                }
                0x0314 => {
                    r.dispatch.hit(vector);
                    r.hardware.dispatch(vector);
                    self.dispatch_budget = 0;
                }
                _ => {}
            }
        }
        if !read && addr >> 8 == 1 {
            self.pushes = if self.stack.wrapping_sub(1) == addr as u8 {
                self.pushes.saturating_add(1)
            } else {
                1
            };
            self.stack = addr as u8;
            self.status = data;
        } else {
            if read && self.pushes >= 3 && matches!(addr, 0xfffa | 0xfffe) {
                self.low = Some((addr, data));
                self.dispatch_budget = 0;
            } else if read && addr == 0x0314 && self.dispatch_budget > 0 {
                self.low = Some((addr, data));
            }
            self.pushes = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn irq(p: &mut Probe, vector: u16, status: u8) {
        for (a, b) in [(0x101, 0x24), (0x100, 0x37), (0x1ff, status)] {
            p.cycle(a, b, 0xfe);
        }
        p.cycle(0xfffe, vector as u8, 0xff);
        p.cycle(0xffff, (vector >> 8) as u8, 0xff);
    }
    #[test]
    fn distinguish_irq_brk_reads_and_lost_packets() {
        let mut p = Probe::default();
        let start = Instant::now();
        p.packet(start, 0);
        p.cycle(0xfffe, 0x48, 0xff);
        p.cycle(0xffff, 0xff, 0xff);
        irq(&mut p, 0xff48, 0x30);
        assert_eq!(p.report.brk, 1);
        assert_eq!(p.report.irq.hits, 0);
        for _ in 0..3 {
            irq(&mut p, 0xff48, 0x20);
            p.cycle(0x314, 0x31, 0xff);
            p.cycle(0x315, 0xea, 0xff);
        }
        p.report.cycles = 5_000_000;
        p.packet(start + WINDOW, 0);
        assert_eq!(p.report.finding(), Finding::Kernal);
        irq(&mut p, 0x8000, 0x20);
        assert_eq!(p.report.finding(), Finding::Mixed);
        p.packet(start + WINDOW, 2);
        assert_eq!(p.report.finding(), Finding::Incomplete);
    }
    #[test]
    fn custom_handler_and_peripheral_evidence() {
        let mut p = Probe::default();
        for _ in 0..4 {
            irq(&mut p, 0xc019, 0x20);
        }
        for a in [1, 0xd019, 0xd400, 0xd40b, 0xd414, 0xde00] {
            p.cycle(a, 0x35, 0xfe);
        }
        p.cycle(0xdd0d, 1, 0xff);
        p.report.cycles = 5_000_000;
        p.report.elapsed = WINDOW;
        assert_eq!(p.report.finding(), Finding::Custom);
        assert_eq!(p.report.port, Some(0x35));
        assert_eq!(p.report.voices, 7);
        assert_eq!(p.report.cia_reads, [0, 1]);
        assert_eq!((p.report.raster_ack, p.report.cart_io), (1, 1));
    }
}
