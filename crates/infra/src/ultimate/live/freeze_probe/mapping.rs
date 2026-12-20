//! Phase 2 observes bus activity, never reads the machine over DMA or records RAM bytes.
use super::Report;
#[cfg(test)]
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
pub struct Page {
    pub reads: u64,
    pub writes: u64,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Range {
    pub min: u64,
    pub max: u64,
    pub count: u64,
    pub total: u64,
}
impl Range {
    fn record(&mut self, n: u64) {
        if self.count == 0 || n < self.min {
            self.min = n;
        }
        self.max = self.max.max(n);
        self.count += 1;
        self.total += n;
    }
}
#[derive(Clone, Debug)]
pub struct Mapping {
    pub pages: Box<[Page; 256]>,
    pub stack: Range,
    pub entry_sp: Range,
    pub irq_spacing: Range,
    pub raster_spacing: Range,
    pub irq_duration: Range,
    pub nmi_duration: Range,
    pub irq_with_ack: u64,
    pub returns: u64,
    pub depth: usize,
    pub ddr: Option<u8>,
    pub port_writes: u64,
    pub rom_low: u64,
    pub cart_changes: u64,
    pub d011: Option<u8>,
    pub d012: Option<u8>,
    pub d01a: Option<u8>,
}
impl Default for Mapping {
    fn default() -> Self {
        Self {
            pages: Box::new([Page::default(); 256]),
            stack: Range::default(),
            entry_sp: Range::default(),
            irq_spacing: Range::default(),
            raster_spacing: Range::default(),
            irq_duration: Range::default(),
            nmi_duration: Range::default(),
            irq_with_ack: 0,
            returns: 0,
            depth: 0,
            ddr: None,
            port_writes: 0,
            rom_low: 0,
            cart_changes: 0,
            d011: None,
            d012: None,
            d01a: None,
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Irq,
    Nmi,
    Brk,
}
struct Frame {
    kind: Kind,
    sp: u8,
    start: u64,
    ack: bool,
}
#[derive(Default)]
pub(super) struct Tracker {
    frames: Vec<Frame>,
    irq: Option<u64>,
    raster: Option<u64>,
    cart: Option<u8>,
    // Last six bus addresses only, plus whether the read could be an RTI opcode.
    addresses: [u16; 6],
    rti_mask: u8,
    reads: u8,
    cursor: usize,
}

impl Tracker {
    pub fn gap(&mut self, m: &mut Mapping) {
        *self = Self::default();
        m.ddr = None;
        m.d011 = None;
        m.d012 = None;
        m.d01a = None;
    }
    pub fn enter(&mut self, m: &mut Mapping, cycle: u64, sp: u8, vector: u16, brk: bool) {
        let kind = if vector == 0xfffa {
            Kind::Nmi
        } else if brk {
            Kind::Brk
        } else {
            if let Some(prev) = self.irq.replace(cycle) {
                m.irq_spacing.record(cycle - prev);
            }
            Kind::Irq
        };
        // Third push stores P at SP-2. A repeated SP means we missed a return.
        if let Some(index) = self.frames.iter().position(|f| f.sp == sp) {
            self.frames.truncate(index);
        }
        m.entry_sp.record(sp as u64);
        self.frames.push(Frame {
            kind,
            sp,
            start: cycle,
            ack: false,
        });
        m.depth = m.depth.max(self.frames.len());
    }
    pub fn cycle(&mut self, m: &mut Mapping, cycle: u64, addr: u16, data: u8, flags: u8) {
        let read = flags & 1 != 0;
        let page = &mut m.pages[(addr >> 8) as usize];
        if read {
            page.reads += 1;
        } else {
            page.writes += 1;
        }
        if addr >> 8 == 1 {
            m.stack.record((addr & 255) as u64);
        }
        if flags & 4 == 0 {
            m.rom_low += 1;
        }
        let cart = flags & 0x60;
        if self.cart.replace(cart).is_some_and(|c| c != cart) {
            m.cart_changes += 1;
        }
        if !read {
            match addr {
                0 => m.ddr = Some(data),
                1 => m.port_writes += 1,
                0xd011 => m.d011 = Some(data),
                0xd012 => m.d012 = Some(data),
                0xd01a => m.d01a = Some(data),
                0xd019 if data & 1 != 0 => {
                    if let Some(f) = self.frames.last_mut()
                        && matches!(f.kind, Kind::Irq)
                        && !f.ack
                    {
                        f.ack = true;
                        m.irq_with_ack += 1;
                        if let Some(prev) = self.raster.replace(cycle) {
                            m.raster_spacing.record(cycle - prev);
                        }
                    }
                }
                _ => {}
            }
        }

        // 6510 RTI fetch, dummy PC+1 read, dummy stack read, P, PCL, PCH.
        // Require the same stack slots as a recognised entry. Never match across loss.
        self.addresses[self.cursor] = addr;
        self.cursor = (self.cursor + 1) % 6;
        self.rti_mask = (self.rti_mask << 1) | u8::from(data == 0x40);
        self.reads = (self.reads << 1) | u8::from(read);
        if self.rti_mask & 32 == 0 || self.reads & 63 != 63 || addr >> 8 != 1 {
            return;
        }
        let Some(f) = self.frames.last() else { return };
        let a = |i: usize| self.addresses[(self.cursor + i) % 6];
        if a(1) != a(0).wrapping_add(1)
            || !(0..4u8).all(|j| a(5 - j as usize) == 0x100 + u16::from(f.sp.wrapping_sub(j)))
        {
            return;
        }
        match f.kind {
            Kind::Irq => m.irq_duration.record(cycle - f.start),
            Kind::Nmi => m.nmi_duration.record(cycle - f.start),
            Kind::Brk => {}
        }
        self.frames.pop();
        m.returns += 1;
    }
}

impl Report {
    /// Quiet bus ranges cannot establish that VIC, hidden RAM or later code won't use them.
    pub fn workspace(&self) -> Vec<(u16, u16)> {
        if self.lost != 0 || self.elapsed < super::WINDOW || self.cycles < 100_000 {
            return Vec::new();
        }
        self.ranges(|_| false)
    }
    pub(super) fn ranges(&self, excluded: impl Fn(usize) -> bool) -> Vec<(u16, u16)> {
        let mut runs = Vec::new();
        for (first, end) in [(0x08usize, 0xa0usize), (0xc0, 0xd0)] {
            let mut start = first;
            for page in first..=end {
                let p = self.map.pages[page];
                if page == end || excluded(page) || p.reads + p.writes > 0 {
                    if page >= start + 3 {
                        runs.push(((start * 256) as u16, (page * 256 - 1) as u16));
                    }
                    start = page + 1;
                }
            }
        }
        runs.sort_by_key(|(a, b)| std::cmp::Reverse(b - a));
        runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ultimate::live::freeze_probe::Probe;
    fn entry(p: &mut Probe) {
        for a in [0x1fd, 0x1fc, 0x1fb] {
            p.cycle(a, 0x20, 0xfe);
        }
        p.cycle(0xfffe, 0xe0, 0xff);
        p.cycle(0xffff, 0x95, 0xff);
        p.cycle(0xd019, 1, 0xfe);
    }
    fn exit(p: &mut Probe) {
        p.cycle(0x9610, 0x40, 0xff);
        for a in [0x9611, 0x1fa, 0x1fb, 0x1fc, 0x1fd] {
            p.cycle(a, 0, 0xff);
        }
    }
    #[test]
    fn matched_interrupts_and_gaps() {
        let mut p = Probe::default();
        let now = std::time::Instant::now();
        p.packet(now, 0);
        for _ in 0..3 {
            entry(&mut p);
            exit(&mut p);
        }
        let m = &p.report.map;
        assert_eq!(
            (m.irq_duration.count, m.entry_sp.min, m.irq_with_ack),
            (3, 0xfd, 3)
        );
        assert_eq!(m.irq_spacing.min, 12);
        assert_eq!(m.raster_spacing.count, 2);
        assert_eq!((m.pages[1].writes, m.pages[1].reads), (9, 12));
        entry(&mut p);
        p.packet(now + Duration::from_millis(10), 1);
        exit(&mut p);
        assert_eq!(p.report.map.irq_duration.count, 3);
        assert!(p.report.workspace().is_empty());
    }
    #[test]
    fn workspace_excludes_reserved_and_touched_pages() {
        let mut r = Report {
            cycles: 5_000_000,
            elapsed: Duration::from_secs(5),
            ..Default::default()
        };
        r.map.pages[0x40].reads = 1;
        r.map.pages[0xc2].writes = 1;
        assert_eq!(
            r.workspace(),
            vec![(0x4100, 0x9fff), (0x0800, 0x3fff), (0xc300, 0xcfff)]
        );
        r.lost = 1;
        assert!(r.workspace().is_empty());
    }
}
