//! Bounded observations since the user enabled tracking. No RAM or trace buffer.
use super::{Hardware, Register};
use std::time::{Duration, Instant};

#[derive(Default, Debug, Clone)]
pub enum Tracking {
    #[default]
    Off,
    Starting,
    Active(Box<History>),
    Failed(String),
}
impl Tracking {
    pub fn enabled(&self) -> bool {
        matches!(self, Self::Starting | Self::Active(_))
    }
}

/// The CPU port is internal. An external bus trace can report zero for
/// both port writes, even when a cartridge reads different pin values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MappingEvidence {
    Io,
    Ram,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    Confirmed(u16),
    Inferred(u16),
    Unknown,
}

#[derive(Debug, Clone)]
pub struct History {
    pub hardware: Hardware,
    pub irq: super::Vector,
    pub nmi: super::Vector,
    freezer_wait: bool,
    // Packet arrival time for the cartridge NMI, on the video clock.
    pub freezer_at: Option<Instant>,
    pub last_game_nmi: Option<u16>,
    stack: u8,
    pushes: u8,
    status: u8,
    vector: Option<(u16, u8)>,
    // Separate from diagnostic evidence: retain only writes after mapping
    // has been observed. Unknown mapping and packet gaps invalidate replay.
    pub(crate) chip_writes: [Option<u8>; 104],
    // Diagnostic candidates never enter the snapshot replay path.
    inferred: [Option<u8>; 104],
    estimated_bits: [u8; 2],
    estimated_masks: [u8; 2],
    mask_known: [u8; 2],
    masks: [u8; 2],
    pub ports: [Register; 2],
    pub elapsed: Duration,
    pub packets: u64,
    pub lost: u64,
    pub touched: [bool; 256],
    pub banks: u8,
    start: Instant,
}
impl Default for History {
    fn default() -> Self {
        Self {
            hardware: Hardware::default(),
            irq: Default::default(),
            nmi: Default::default(),
            freezer_wait: false,
            freezer_at: None,
            last_game_nmi: None,
            stack: 0,
            pushes: 0,
            status: 0,
            vector: None,
            chip_writes: [None; 104],
            inferred: [None; 104],
            estimated_bits: [0; 2],
            estimated_masks: [0; 2],
            mask_known: [0; 2],
            masks: [0; 2],
            ports: Default::default(),
            elapsed: Duration::ZERO,
            packets: 0,
            lost: 0,
            touched: [false; 256],
            banks: 0,
            start: Instant::now(),
        }
    }
}
impl History {
    /// Monitor observations for the offline loopback pilot only. Two sampled
    /// vector fetches stand in for packets. Never report hardware coverage.
    #[cfg(feature = "vice-pilot")]
    pub fn from_vice(irq: u16, line: u16, mode: u8, vic: u8, cia: [u8; 2]) -> Self {
        let mut h = Self::default();
        h.packets = 2;
        h.irq.hits = 2;
        h.irq.last = Some(irq);
        h.inferred[17] = Some((mode & 127) | ((line >> 8) as u8) << 7);
        h.inferred[18] = Some(line as u8);
        h.inferred[26] = Some(vic & 15);
        h.estimated_bits = [31; 2];
        h.estimated_masks = cia;
        h
    }

    #[cfg(feature = "vice-pilot")]
    pub fn vice_cia1_latches(&mut self, timers: [u16; 2]) {
        for (i, byte) in timers.into_iter().flat_map(u16::to_le_bytes).enumerate() {
            self.inferred[76+i] = Some(byte);
        }
    }

    pub fn current_since(&self, launch: Instant) -> bool {
        self.lost == 0 && self.recent_since(launch)
    }
    pub fn recent_since(&self, launch: Instant) -> bool {
        self.start >= launch && self.fresh()
    }
    pub fn fresh(&self) -> bool {
        self.packets != 0 && (self.start + self.elapsed).elapsed() < Duration::from_secs(1)
    }
    pub fn mapping_evidence(&self) -> MappingEvidence {
        use MappingEvidence::*;
        match (self.ports[0].last, self.ports[1].last) {
            (Some(ddr), Some(port)) if ddr & 7 == 7 => {
                if port & 4 != 0 && port & 3 != 0 {
                    Io
                } else {
                    Ram
                }
            }
            _ => Unknown,
        }
    }

    // Return disjoint counts. Ambiguous writes invalidate any older
    // confirmed value for that address instead of silently reusing it.
    pub fn coverage(&self) -> [(usize, usize); 4] {
        [0..47, 47..72, 72..88, 88..104].map(|r| {
            (
                self.chip_writes[r.clone()].iter().flatten().count(),
                self.inferred[r].iter().flatten().count(),
            )
        })
    }

    // Posted after cartridge readback and before RTI. Keep the original
    // evidence class and never populate write-only or previously unknown bits.
    pub fn sync_restored_vic(&mut self, vic: &[u8; 48]) {
        for i in 0..47 {
            let mask = match i {
                0..=16 | 21 | 23 | 27..=29 => 255,
                17 if vic[47] & 1 != 0 => 127,
                22 => 63,
                24 => 254,
                26 | 32..=46 => 15,
                _ => continue,
            };
            for value in [&mut self.chip_writes[i], &mut self.inferred[i]].into_iter().flatten() {
                *value = (*value & !mask) | (vic[i] & mask);
            }
        }
    }

    pub fn interrupt_settings(&self) -> [Evidence; 3] {
        use Evidence::*;
        let cia = |i: usize| match self.cia_mask(i) {
            Some(v) => Confirmed(v.into()),
            None if self.estimated_bits[i] == 31 => Inferred(self.estimated_masks[i].into()),
            None => Unknown,
        };
        let vic = match (self.chip_writes[26], self.inferred[26]) {
            (Some(v), _) => Confirmed((v & 15).into()),
            (_, Some(v)) => Inferred((v & 15).into()),
            _ => Unknown,
        };
        [vic, cia(0), cia(1)]
    }

    pub fn raster_target(&self) -> Evidence {
        // $D011 bit 7 is the comparator high bit only on writes.
        let line = |hi: u8, lo: u8| u16::from(hi >> 7) * 256 + u16::from(lo);
        if let (Some(hi), Some(lo)) = (self.chip_writes[17], self.chip_writes[18]) {
            return Evidence::Confirmed(line(hi, lo));
        }
        let value = |i: usize| self.chip_writes[i].or(self.inferred[i]);
        match (value(17), value(18)) {
            (Some(hi), Some(lo)) => Evidence::Inferred(line(hi, lo)),
            _ => Evidence::Unknown,
        }
    }

    /// Candidate values are diagnostic evidence only. Snapshot restore
    /// must continue using the confirmed register array.
    pub(crate) fn inferred_writes(&self) -> &[Option<u8>; 104] {
        &self.inferred
    }

    pub(crate) fn cia_mask(&self, chip: usize) -> Option<u8> {
        (self.mask_known[chip] == 31).then_some(self.masks[chip])
    }

    fn remember_chip(&mut self, a: u16, v: u8) {
        let mapping = self.mapping_evidence();
        if mapping == MappingEvidence::Ram {
            return;
        }
        let confirmed = mapping == MappingEvidence::Io;
        // Don't treat a bulk write across the I/O area as hundreds of
        // mirror accesses when even the CPU mapping is uncertain.
        let address = if confirmed {
            match a {
                0xd000..=0xd3ff => a & 0xf03f,
                0xd400..=0xd7ff => a & 0xfc1f,
                0xdc00..=0xddff => a & 0xff0f,
                _ => return,
            }
        } else {
            a
        };
        let i = match address {
            0xd000..=0xd02e if !matches!(address, 0xd013 | 0xd014 | 0xd01e | 0xd01f) => {
                address - 0xd000
            }
            0xd400..=0xd418 => 47 + address - 0xd400,
            0xdc00..=0xdc0f => 72 + address - 0xdc00,
            0xdd00..=0xdd0f => 88 + address - 0xdd00,
            _ => return,
        } as usize;
        self.chip_writes[i] = confirmed.then_some(v);
        self.inferred[i] = (!confirmed).then_some(v);
        if matches!(address, 0xdc0d | 0xdd0d) {
            let chip = usize::from(address == 0xdd0d);
            let bits = v & 31;
            self.estimated_bits[chip] |= bits;
            if v & 128 != 0 {
                self.estimated_masks[chip] |= bits
            } else {
                self.estimated_masks[chip] &= !bits
            }
            if confirmed {
                self.mask_known[chip] |= bits;
                self.masks[chip] = self.estimated_masks[chip] & self.mask_known[chip];
            } else {
                self.mask_known[chip] &= !bits;
            }
        }
    }
    pub(in crate::ultimate::live) fn packet(&mut self, data: &[u8], missing: u16) {
        self.elapsed = self.start.elapsed();
        self.packets += 1;
        if missing > 0 {
            self.lost += u64::from(missing);
            // Discard stale register values but never relax memory exclusions.
            self.hardware = Hardware::default();
            self.vector = None;
            self.pushes = 0;
            self.irq = Default::default();
            self.nmi = Default::default();
            self.freezer_at = None;
            self.last_game_nmi = None;
            self.chip_writes = [None; 104];
            self.inferred = [None; 104];
            self.estimated_bits = [0; 2];
            self.estimated_masks = [0; 2];
            self.mask_known = [0; 2];
            self.masks = [0; 2];
            self.ports = Default::default();
        }
        // The 0.9 cartridge spins on LDA $0102,X / CMP #$5A at
        // $8161 / $816B. Count repeated opcode fetches in one packet.
        // This is only a hint to read and authenticate the stack record.
        let mut loads = 0;
        let mut compares = 0;
        for word in data.chunks_exact(4) {
            if word[3] & 0x80 == 0 {
                continue;
            }
            self.touched[word[1] as usize] = true;
            let a = u16::from_le_bytes([word[0], word[1]]);
            let read = word[3] & 1 != 0;
            // Require the interrupt stack pushes, not a program reading
            // the vector table. Keep the partial sequence across packets.
            if let Some((addr, lo)) = self.vector.take()
                && read
                && a == addr + 1
            {
                let dest = u16::from_le_bytes([lo, word[2]]);
                if addr == 0xfffa {
                    if dest == 0xe100 {
                        self.freezer_at = Some(self.start + self.elapsed);
                    } else {
                        self.last_game_nmi = Some(dest);
                    }
                    self.nmi.hit(dest)
                } else {
                    self.irq.hit(dest)
                }
            }
            if read {
                match a {
                    0x8163 => loads += 1,
                    0x816d => compares += 1,
                    _ => {}
                }
                if self.pushes >= 3 && (a == 0xfffa || (a == 0xfffe && self.status & 0x10 == 0)) {
                    self.vector = Some((a, word[2]));
                }
                self.pushes = 0;
                continue;
            }
            if word[1] == 1 {
                self.pushes = if self.stack.wrapping_sub(1) == word[0] {
                    self.pushes.saturating_add(1)
                } else {
                    1
                };
                self.stack = word[0];
                self.status = word[2];
            } else {
                self.pushes = 0;
            }
            match a {
                0 | 1 => self.ports[a as usize].observe(word[2]),
                0xd000..=0xddff => {
                    self.remember_chip(a, word[2]);
                    self.hardware.write(a, word[2]);
                    self.banks |= self.hardware.vic_banks;
                }
                _ => {}
            }
        }
        self.freezer_wait = loads >= 3 && compares >= 3;
    }

    pub(in crate::ultimate::live) fn game_running(&self) -> bool {
        self.fresh() && !self.freezer_wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ultimate::live::freeze_probe::{Report, WINDOW};
    #[test]
    fn restored_vic_keeps_raster_and_cia_evidence_separate() {
        let mut h = History::default();
        h.inferred[26] = Some(0);
        h.inferred[17] = Some(128);
        h.inferred[18] = Some(65);
        h.chip_writes[22] = Some(0);
        h.estimated_bits = [31, 0];
        h.estimated_masks = [1, 0];
        let mut vic = [0; 48];
        vic[26] = 1;
        vic[17] = 27;
        vic[22] = 8;
        vic[47] = 7;
        h.sync_restored_vic(&vic);
        assert_eq!(h.inferred[17], Some(155));
        assert_eq!(h.chip_writes[22], Some(8));
        assert_eq!(h.inferred[18], Some(65));
        assert_eq!(h.interrupt_settings(), [Evidence::Inferred(1), Evidence::Inferred(1), Evidence::Unknown]);
        h.packet(&[], 1);
        h.sync_restored_vic(&vic);
        assert_eq!(h.interrupt_settings(), [Evidence::Unknown; 3]);
        assert_eq!(h.lost, 1);
    }

    #[test]
    fn passive_wait_matches_the_shipped_game_cartridge() {
        let crt = include_bytes!("../../freeze/monkey-freeze-09.crt");
        assert_eq!(
            &crt[0x50 + 0x163..0x50 + 0x16f],
            &[0xbd, 0, 1, 0xc9, 0x70, 0xd0, 3, 0x4c, 0, 0x82, 0xc9, 0x5a]
        );
        let mut h = History::default();
        assert!(!h.game_running());
        let pair = [0x63, 0x81, 0xbd, 0xff, 0x6d, 0x81, 0xc9, 0xff];
        h.packet(&pair, 0);
        assert!(h.game_running());
        h.packet(&pair.repeat(8), 1);
        assert!(!h.game_running());
        h.packet(&[0x63, 0x81, 0xbd, 0xfe], 0);
        assert!(h.game_running());
    }

    #[test]
    fn zero_ports_keep_candidates_out_of_restore() {
        use Evidence::*;
        let mut h = History::default();
        h.packet(
            &[
                0, 0, 0, 0xfe, 1, 0, 0, 0xfe, 17, 0xd0, 0x9b, 0xfe, 18, 0xd0, 44, 0xfe, 26, 0xd0,
                0xf1, 0xfe, 4, 0xd4, 0x11, 0xfe, 13, 0xdc, 0x7f, 0xfe, 13, 0xdc, 0x81, 0xfe, 13,
                0xdd, 0x01, 0xfe,
            ],
            0,
        );
        assert_eq!(h.mapping_evidence(), MappingEvidence::Unknown);
        assert_eq!(h.coverage(), [(0, 3), (0, 1), (0, 1), (0, 1)]);
        assert_eq!(h.raster_target(), Inferred(300));
        assert_eq!(h.interrupt_settings(), [Inferred(1), Inferred(1), Unknown]);
        assert_eq!(h.cia_mask(0), None);
        assert!(h.chip_writes.iter().all(Option::is_none));
        h.packet(&[], 1);
        assert_eq!(h.interrupt_settings(), [Unknown; 3]);
        assert_eq!(h.raster_target(), Unknown);
        assert_eq!(h.coverage(), [(0, 0); 4]);
    }

    #[test]
    fn confirmed_mirrors_hidden_ram_and_lost_mapping() {
        use Evidence::*;
        let mut h = History::default();
        h.packet(
            &[
                0, 0, 0x2f, 0xfe, 1, 0, 0x35, 0xfe, 0x51, 0xd0, 0x1b, 0xfe, 18, 0xd0, 200, 0xfe,
                0x24, 0xd4, 0x21, 0xfe, 0xfd, 0xdc, 0x7f, 0xfe,
            ],
            0,
        );
        assert_eq!(h.raster_target(), Confirmed(200));
        assert_eq!(h.cia_mask(0), Some(0));
        assert_eq!(h.chip_writes[51], Some(0x21));
        h.packet(&[1, 0, 0x30, 0xfe, 18, 0xd0, 1, 0xfe], 0);
        assert_eq!(h.mapping_evidence(), MappingEvidence::Ram);
        assert_eq!(h.raster_target(), Confirmed(200));
        h.packet(
            &[
                0, 0, 0, 0xfe, 1, 0, 0, 0xfe, 18, 0xd0, 22, 0xfe, 13, 0xdc, 0x82, 0xfe, 4, 0xd4, 1,
                0xfe,
            ],
            0,
        );
        assert_eq!(h.raster_target(), Inferred(22));
        assert_eq!(h.chip_writes[51], None);
        assert_eq!(h.cia_mask(0), None);
        assert_eq!(h.interrupt_settings()[1], Inferred(2));
    }

    #[test]
    fn timer_release_needs_game_vectors_and_mask() {
        use crate::ultimate::monkey::transparent::Release;
        let mut h = History::default();
        h.packet(
            &[
                26, 0xd0, 1, 0xfe, 13, 0xdc, 127, 0xfe, 13, 0xdd, 127, 0xfe, 13, 0xdd, 138, 0xfe,
            ],
            0,
        );
        h.irq.last = Some(0xf761);
        let mode = |history: &History| Release::for_live_game([0x2f, 0x35], history);
        assert_eq!(mode(&h), Release::Normal);
        h.last_game_nmi = Some(0xf87c);
        assert_eq!(mode(&h), Release::DrainTimerB);
        assert_eq!(Release::for_live_game([0x2f, 0x37], &h), Release::Normal);
        h.packet(&[13, 0xdd, 127, 0xfe], 0);
        assert_eq!(mode(&h), Release::Normal);
    }

    #[test]
    fn trace_vectors_need_interrupt_pushes_and_continuity() {
        let mut h = History::default();
        let pushes = [
            0xff, 1, 0x80, 0xfe, 0xfe, 1, 0x42, 0xfe, 0xfd, 1, 0x20, 0xfe,
        ];
        let nmi = [0xfa, 0xff, 0, 0xff, 0xfb, 0xff, 0xe1, 0xff];
        h.packet(&nmi, 0);
        assert!(h.freezer_at.is_none());
        h.packet(&pushes, 0);
        h.packet(&nmi, 0);
        assert!(h.freezer_at.is_some());
        h.packet(&[], 1);
        assert!(h.freezer_at.is_none());
        let irq = [0xfe, 0xff, 0xe0, 0xff, 0xff, 0xff, 0x95, 0xff];
        h.packet(&irq, 0);
        assert_eq!(h.irq.hits, 0);
        h.packet(&pushes, 0);
        h.packet(&irq[..4], 0);
        h.packet(&irq[4..], 0);
        assert_eq!(h.irq.last, Some(0x95e0));
        h.packet(&pushes, 0);
        h.packet(&irq, 1);
        assert_eq!(h.irq.hits, 0);
    }

    #[test]
    fn replay_requires_mapped_writes_and_complete_interrupt_masks() {
        let launch = Instant::now();
        let mut h = History::default();
        h.packet(&[0, 0xd4, 9, 0xfe], 0);
        assert_eq!(h.chip_writes[47], None);
        h.packet(
            &[
                0, 0, 0x2f, 0xfe, 1, 0, 0x35, 0xfe, 0, 0xd4, 8, 0xfe, 13, 0xdc, 0x81, 0xfe,
            ],
            0,
        );
        assert!(h.current_since(launch));
        assert_eq!(h.cia_mask(0), None);
        h.packet(
            &[13, 0xdc, 0x1e, 0xfe, 1, 0, 0x30, 0xfe, 0, 0xd4, 7, 0xfe],
            0,
        );
        assert_eq!(h.cia_mask(0), Some(1));
        assert_eq!(
            h.interrupt_settings(),
            [Evidence::Unknown, Evidence::Confirmed(1), Evidence::Unknown]
        );
        assert_eq!(h.coverage(), [(0, 0), (1, 0), (1, 0), (0, 0)]);
        assert_eq!(h.chip_writes[47], Some(8));
        h.packet(&[], 1);
        assert!(!h.current_since(launch));
        assert_eq!(h.cia_mask(0), None);
        assert_eq!(h.chip_writes[47], None);
    }
    #[test]
    fn protection_outlives_scan_and_gap_clears_values() {
        let mut h = History::default();
        h.packet(
            &[
                0, 0xdd, 2, 0xfe, 0, 0x21, 1, 0xff, 1, 0, 0x35, 0xfe, 0, 0x25, 0, 0x01,
            ],
            0,
        );
        h.packet(&[0, 0xdd, 1, 0xfe, 1, 0, 0x36, 0xfe], 0);
        assert_eq!(h.banks, 6);
        assert_eq!(h.ports[1].changes, 1);
        assert!(!h.touched[0x25]);
        let mut r = Report {
            elapsed: WINDOW,
            cycles: 4900000,
            history: Some(Box::new(h)),
            ..Default::default()
        };
        assert_eq!(
            r.candidates(),
            [(0x2200, 0x3fff), (0x0800, 0x20ff), (0xc000, 0xcfff)]
        );
        let h = r.history.as_mut().unwrap();
        h.packet(&[0, 0xd4, 20, 0xfe], 1);
        assert_eq!(h.ports[1].last, None);
        assert_eq!(h.hardware.vic_banks, 0);
        assert_eq!(h.banks, 6);
        assert!(h.touched[0x21]);
        assert!(r.candidates().is_empty());
    }
}
