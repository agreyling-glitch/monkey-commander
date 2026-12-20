//! A game file must pass both static validation and comparison with a
//! freshly captured pause. Cold startup validates the saved profile separately.
use super::*;
use super::super::timing::{self, Timing};
pub mod cold;

// Some games install the next IRQ before returning from the previous one.
// Check local acknowledgement and RTI first, then shared-exit cycles. Never use a traced line alone to program the VIC.
#[derive(Debug, PartialEq, Eq)]
struct RasterStep {
    handler: u16,
    stores: u16,
    next: u16,
    line: u8,
    exit: u16,
}

fn describe_mask(mask: Option<(u16, bool)>) -> String {
    match mask {
        Some((value, inferred)) => format!("${value:02X} ({})", if inferred { "inferred" } else { "confirmed" }),
        None => "unknown".into(),
    }
}

fn raster_cycle(ram: &[u8], first: u16, vector: u16, raster: u16) -> Result<Vec<RasterStep>> {
    if let Some(steps) = inline::chain(ram, first) {
        if steps.iter().any(|s| s.handler == first && s.next == vector && u16::from(s.line) == raster) {
            return Ok(steps);
        }
        return Err("Raster-first IRQ vector or line changed during capture".into());
    }
    let mut steps = Vec::new();
    let mut handler = first;
    let err = "Cannot verify the raster IRQ sequence. Freeze again during steady gameplay";
    for _ in 0..16 {
        let start = usize::from(handler);
        if !(0x400..=0xffea).contains(&handler)
            || (0xd000..0xe000).contains(&handler)
            || ram[start] != 0x48
        {
            return Err(err.into());
        }
        let limit = if start < 0xd000 { 0xd000 } else { 0xfffa };
        let (offset, code) = ram[start..limit.min(start + 256)]
            .windows(18)
            .enumerate()
            .find(|(_, w)| {
                w[0] == 0xa9
                    && w[2..6] == [0x8d, 0xfe, 0xff, 0xa9]
                    && w[7..11] == [0x8d, 0xff, 0xff, 0xa9]
                    && w[12..16] == [0x8d, 0x12, 0xd0, 0x4c]
            })
            .ok_or(err)?;
        let next = u16::from_le_bytes([code[1], code[6]]);
        let exit = u16::from_le_bytes([code[16], code[17]]);
        let line = code[11];
        if steps.is_empty() && (next != vector || u16::from(line) != raster) {
            return Err(format!(
                "IRQ ${first:04X} does not select vector ${vector:04X} at raster {raster}"
            ));
        }
        if !(0x400..=0xffea).contains(&exit)
            || (0xd000..0xe000).contains(&exit)
            || steps.iter().any(|s: &RasterStep| {
                s.exit != exit || s.handler == handler || s.stores == handler + offset as u16
            })
        {
            return Err(err.into());
        }
        steps.push(RasterStep {
            handler,
            stores: handler + offset as u16,
            next,
            line,
            exit,
        });
        if next == first && steps.len() > 1 {
            steps.sort_by_key(|s| s.handler);
            return Ok(steps);
        }
        handler = next;
    }
    Err(err.into())
}

mod inline;
mod indirect;
mod kernal;
pub(crate) mod timer_b;
mod barbarian;
mod fixed_irq;
use fixed_irq::Fixed;
struct State {
    fixed: Option<Fixed>,
    dual: Option<[u8; 4]>,
    timing: Option<Timing>,
    timer_b: bool,
    dispatch: Option<indirect::Dispatch>,
    cycle: Vec<RasterStep>,
    image: Image,
    trace: Observation,
    irq: u16,
    raster: u16,
}
impl State {
    fn expected_irqs(&self) -> Vec<u16> {
        if let Some(timing) = self.timing {
            return timing.irqs().to_vec();
        }
        if self.timer_b {
            return timer_b::IRQS.to_vec();
        }
        // The bus trace sees the ROM vector, not the RAM dispatch destination.
        if self.cycle.is_empty() || kernal::mapped(self.image.ram[1]) {
            vec![self.irq]
        } else {
            self.cycle.iter().map(|s| s.handler).collect()
        }
    }
    fn decode(b: &[u8], game: &Identity, slot: u8) -> Result<Self> {
        Preview::parse(b, game, slot)?;
        if game.source != "PRG"
            || game.id.len() != 64
            || !game.id.bytes().all(|v| v.is_ascii_hexdigit())
        {
            return Err("Only single-load PRGs with matching SHA-256 are supported".into());
        }
        let len = u32::from_le_bytes(b[14..18].try_into().unwrap()) as usize;
        let meta: Metadata =
            serde_json::from_slice(&b[META..META + len]).map_err(|e| e.to_string())?;
        let trace = meta.trace.ok_or("No hardware trace")?;
        let frame = decode_memory(b)?;
        let ram = &b[HEADER..HEADER + RAM];
        if frame.has_interrupted_call(&game.id, ram) {
            return Err("Saved PC contains an interrupted call. Capture a new slot".into());
        }
        let chips = Chips::parse(&b[BASE..META])?;
        let d = &chips.0;
        // Only raw capture records. Reject replay flags, masks and timer
        // programming even when the enclosing file checksum was recomputed.
        if d[47..98].iter().chain(&d[112..127]).any(|&v| v != 0) || d[17] & 128 != 0 {
            return Err("Unexpected hardware replay data".into());
        }
        let vector = u16::from_le_bytes([ram[0xfffe], ram[0xffff]]);
        let raster = trace.raster.ok_or("Unknown raster target")?.0;
        if trace.packets == 0 || trace.lost != 0 {
            return Err(format!(
                "Incomplete trace · {} packets, {} lost",
                trace.packets, trace.lost
            ));
        }
        if frame.pc() < 0x200 {
            return Err("PC is in zero page or stack memory".into());
        }
        if ram[0] & 7 != 7 || !(matches!(ram[1] & 7, 0 | 5) || kernal::mapped(ram[1])) {
            return Err(format!(
                "Unsupported CPU mapping · DDR ${:02X}, port ${:02X}",
                ram[0], ram[1]
            ));
        }
        let kernal = kernal::mapped(ram[1]);
        let mapped = ram[1] & 7 == 5;
        let irq = trace.irq.ok_or("No observed IRQ handler")?;
        if trace.irq_hits < 2
            || !(0x400..=0xffea).contains(&irq)
            || (mapped && (0xd000..0xe000).contains(&irq))
        {
            return Err(format!(
                "No stable RAM IRQ · ${irq:04X}, {} hits",
                trace.irq_hits
            ));
        }
        let timer_b = trace.masks[2].is_some_and(|v| v.0 == 10);
        let timing = timing::identify(ram, d).map(|(profile, line)| {
            if raster != u16::from(line) || !profile.irqs().contains(&irq) || timer_b {
                return Err("Timer dispatcher changed during capture. Freeze again between IRQs");
            }
            Ok(profile)
        }).transpose()?;
        let raster_nmi = timing == Some(Timing::RasterNmi);
        let frame_nmi = timing == Some(Timing::FrameNmi);
        let cycle = if timing.is_some() {
            vec![]
        } else if timer_b {
            timer_b::validate(ram, d, &trace, irq, vector, raster)?;
            vec![]
        } else if kernal {
            kernal::handlers(ram, irq, raster)?
        } else if mapped && irq == vector && inline::chain(ram, irq).is_some() {
            return Err("Raster handler has not yet installed its next vector. Freeze again".into());
        } else if irq == vector {
            if mapped && let Some(step) = inline::title(ram, irq) {
                if u16::from(step.line) != raster {
                    return Err("Raster IRQ line changed during capture".into());
                }
                vec![step]
            } else {
                vec![]
            }
        } else if mapped {
            raster_cycle(ram, irq, vector, raster)?
        } else {
            return Err(format!(
                "IRQ ${irq:04X} differs from RAM vector ${vector:04X}"
            ));
        };
        let dispatch = if mapped && irq == vector {
            indirect::decode(ram, irq, raster)?
        } else {
            None
        };
        let masks = trace.masks.map(|m| m.map(|v| v.0));
        // D01A is readable. A conflicting estimate cannot override it.
        // Keep rejecting missing evidence and contradictory confirmed writes.
        if d[26] != 1 || raster >= 312 || !matches!(trace.masks[0], Some((1, _) | (_, true))) {
            return Err(format!(
                "Raster IRQ check failed · VIC read ${:02X}, trace {}, line {raster}",
                d[26], describe_mask(trace.masks[0])
            ));
        }
        let required = u16::from(frame_nmi || raster_nmi);
        if !timer_b && masks[2] != Some(required) {
            return Err(format!("CIA2 interrupt mask must be ${required:02X} · trace {}", describe_mask(trace.masks[2])));
        }
        let dual = if mapped && masks[1] == Some(3) && d[102] == 0x81 && d[105] == 0x81 {
            Some(barbarian::latches(&game.id, ram, &trace, d, irq, raster)?)
        } else {
            None
        };
        let fixed = if irq == vector && cycle.is_empty() && dispatch.is_none()
            && timing.is_none() && !timer_b && masks[2] == Some(0)
        {
            fixed_irq::identify(&game.id, ram, irq, raster, masks[1], d[102])
        } else {
            None
        };
        if dual.is_none() && fixed != Some(Fixed::Paperboy) && masks[1] != Some(0)
            && !(frame_nmi && masks[1] == Some(1))
            && !((kernal || dispatch.is_some() || !cycle.is_empty())
                && masks[1] == Some(1)
                && matches!(d[102], 0 | 8))
        {
            return Err(
                "CIA1 requires masked interrupts or stopped Timer A with a verified IRQ dispatcher"
                    .into(),
            );
        }
        if d[99] != 3 {
            return Err("VIC bank lines are not both outputs".into());
        }
        for (i, pos) in [102, 105, 108, 111].into_iter().enumerate() {
            if d[pos] != 0
                && !((mapped || kernal) && d[pos] == 8)
                && !(dual.is_some() && i < 2 && d[pos] == 0x81)
                && !(mapped && i == 0 && d[pos] == 1)
                && !(raster_nmi && i >= 2 && d[pos] == 1)
                && !(frame_nmi && i == 2 && d[pos] == 1)
                && !(timing == Some(Timing::FrameCheck) && i == 0 && d[pos] == 0x81)
                && !(timer_b && i == 0 && d[pos] == 0xc8)
            {
                return Err(format!(
                    "Unsupported CIA{} timer {} control ${:02X}",
                    i / 2 + 1,
                    if i % 2 == 0 { "A" } else { "B" },
                    d[pos]
                ));
            }
        }
        let report = Comparison::compare(&trace, &chips, ram);
        if !report.differences.is_empty() {
            return Err(format!(
                "Unexplained hardware difference at {}",
                report.differences[0]
            ));
        }
        Ok(Self {
            image: Image {
                frame,
                ram: ram.to_vec(),
                colour: b[HEADER + RAM..BASE].to_vec(),
                chips: Some(chips),
                thumbnail: vec![],
                raster: false,
            },
            trace,
            fixed,
            dual,
            timing,
            timer_b,
            dispatch,
            cycle,
            irq,
            raster,
        })
    }
    fn stage_interrupts(&mut self) {
        let d = &mut self.image.chips.as_mut().unwrap().0;
        if self.timer_b {
            // Force-load the stopped one-shot. Enable CIA2 only on release.
            d[120] = 8;
        }
        if let Some(latches) = self.dual {
            // The transfer engine force-loads the saved counts, then writes
            // both reload latches while CIA1 interrupts are still masked.
            d[120] = 3;
            d[112..116].copy_from_slice(&latches);
        }
        d[47] = 7; // replace raster comparator and both CIA masks
        d[17] = (d[17] & 127) | (((self.raster >> 8) as u8) << 7);
        d[18] = self.raster as u8;
        // Keep the live frame NMI mask until release. Its pending flag is
        // consumed by the signature-checked cartridge routine after sync.
        if self.timing == Some(Timing::FrameNmi) {
            d[47] &= !4;
        }
        d[121] = self.trace.masks[1].unwrap().0 as u8;
    }

    fn compare(&mut self, live: &Self) -> Result<usize> {
        let ram = &self.image.ram;
        let now = &live.image.ram;
        let kernal = kernal::mapped(ram[1]);
        let irq = if kernal {
            kernal::vector(ram) as usize
        } else {
            self.irq as usize
        };
        let basic_switch = kernal && ram[0] == now[0] && ram[1] ^ now[1] == 1;
        if self.fixed != live.fixed {
            return Err("Fixed IRQ program or timer configuration changed".into());
        }
        if ram[..2] != now[..2] && !basic_switch && self.fixed != Some(Fixed::HeadOverHeels) {
            return Err(format!(
                "CPU mapping differs · saved DDR ${:02X} port ${:02X}, live DDR ${:02X} port ${:02X}",
                ram[0], ram[1], now[0], now[1]
            ));
        }
        let mode_change = kernal
            && (ram[0x316..0x31a] != now[0x316..0x31a]
                || self.cycle != live.cycle
                || (self.cycle.is_empty()
                    && (kernal::vector(ram) != kernal::vector(now) || self.raster != live.raster)));
        if self.dual.is_some() != live.dual.is_some() {
            return Err("CIA1 dual timer configuration changed".into());
        }
        if self.timing != live.timing {
            return Err("Frame timer profile differs".into());
        }
        if let Some(profile) = self.timing {
            for &address in profile.irqs() {
                let i = usize::from(address);
                if ram[i..i+8] != now[i..i+8] {
                    return Err("Frame IRQ code changed".into());
                }
            }
        }
        if self.timer_b != live.timer_b {
            return Err("CIA2 timer profile differs".into());
        }
        if self.timer_b {
            if ram[0xfffc..0xfffe] != now[0xfffc..0xfffe] {
                return Err("Reset vector changed".into());
            }
        } else if mode_change {
            kernal::check_mode(self, live).map_err(|e| format!("Saved mode · {e}"))?;
            kernal::check_mode(live, self).map_err(|e| format!("Current mode · {e}"))?;
        } else if kernal {
            if self.trace.masks[1].map(|v| v.0) != live.trace.masks[1].map(|v| v.0) {
                return Err("CIA1 interrupt mask differs".into());
            }
        } else if ram[0xfffa..0xfffe] != now[0xfffa..0xfffe] {
            return Err("NMI or reset vector changed".into());
        }
        if self.dispatch != live.dispatch {
            return Err("Indirect IRQ chain changed".into());
        }
        if let Some(dispatch) = &self.dispatch {
            for &(start, end) in &dispatch.handlers {
                if ram[start..end] != now[start..end] {
                    return Err(format!("Indirect IRQ code differs at ${start:04X}"));
                }
            }
        }
        let inline_irq = !kernal && !self.cycle.is_empty() &&
            (self.cycle.len() == 1 || inline::chain(ram, self.irq).is_some());
        if inline_irq {
            if !inline::compatible(ram, now, &self.cycle, &live.cycle) {
                return Err("Raster-first IRQ or alternating display routine changed".into());
            }
        } else if !mode_change && !self.timer_b && self.timing.is_none() {
            if self.cycle != live.cycle {
                return Err("Raster IRQ sequence differs. Freeze in the same game mode".into());
            }
            if self.cycle.is_empty() {
                // Paperboy patches the JMP operand at IRQ+8. Both states
                // independently validated the opcode, target and raster.
                let same_code = if self.fixed == Some(Fixed::Paperboy) {
                    ram[irq..irq+8] == now[irq..irq+8] && ram[irq+10..irq+16] == now[irq+10..irq+16]
                } else {
                    ram[irq..irq+16] == now[irq..irq+16]
                };
                if self.irq != live.irq || !same_code {
                    return Err("IRQ handler changed".into());
                }
                if self.dual.is_none() && self.fixed != Some(Fixed::Paperboy) && self.dispatch.is_none() && self.raster != live.raster {
                    return Err(format!(
                        "Raster target changed from {} to {}",
                        self.raster, live.raster
                    ));
                }
            } else {
                for step in &self.cycle {
                    for addr in [step.handler, step.exit] {
                        let i = usize::from(addr);
                        if ram[i..i + 16] != now[i..i + 16] {
                            return Err(format!("IRQ code differs at ${addr:04X}"));
                        }
                    }
                }
            }
        }
        if ram[0xd000..0xe000] != now[0xd000..0xe000] {
            return Err(
                "RAM behind I/O differs. Bulk replay would invalidate chip tracking".into(),
            );
        }
        let chips = self.image.chips.as_mut().unwrap();
        let current = &live.image.chips.as_ref().unwrap().0;
        let mut comparable = *current;
        if chips.0[98..100] != current[98..100] {
            if !inline_irq || current[99] != 3 || chips.0[99] != 3
                || !inline::pac_bank(ram, &self.cycle, chips.0[98])
                || !inline::pac_bank(now, &live.cycle, current[98])
            {
                return Err("VIC bank differs".into());
            }
            comparable[98] = chips.0[98];
        }
        // Only the validated Timer B latch is explicitly reprogrammed.
        if self.timer_b {
            comparable[109..111].copy_from_slice(&chips.0[109..111]);
        }
        if !chips.same_game_bank_and_timers(&comparable) {
            return Err("CIA control or stopped timer value differs".into());
        }
        let d = &mut chips.0;
        if kernal
            || self.fixed == Some(Fixed::Paperboy)
            || self.dual.is_some()
            || self.timing.is_some()
            || self.timer_b
            || self.dispatch.is_some()
            || (!self.cycle.is_empty()
                && (self.trace.masks[1].unwrap().0 != 0 || live.trace.masks[1].unwrap().0 != 0))
        {
            self.stage_interrupts();
        } else if let Some(step) = self.cycle.iter().find(|s| s.handler == self.irq) {
            d[18] = step.line;
            d[47] = 1;
        } else if d[17] != current[17] {
            return Err("VIC display mode differs".into());
        }
        Ok(self.stage_sid(false))
    }

    fn stage_sid(&mut self, allow_inferred: bool) -> usize {
        let d = &mut self.image.chips.as_mut().unwrap().0;
        // Leave interrupt staging independent of SID selection. Only
        // replay a complete confirmed SID set, never a partial voice.
        let mut sid = [None; 25];
        for (i, value) in sid.iter_mut().enumerate() {
            *value = self.trace.confirmed[47 + i].or_else(|| {
                if !allow_inferred {
                    return None;
                }
                let v = self.trace.inferred[47 + i]?;
                // Avoid replay of a probable RAM write under I/O.
                (self.image.ram[0xd400 + i] != v || v == 0).then_some(v)
            });
        }
        if sid.iter().all(Option::is_some) {
            for (i, value) in sid.iter().enumerate() {
                d[48 + i] = value.unwrap();
                d[73 + i] = 1;
            }
            25
        } else {
            0
        }
    }
}

pub struct Plan {
    target: State,
    original: Frozen,
    recovery: Vec<u8>,
    path: std::path::PathBuf,
    digest: [u8; 32],
    id: String,
    slot: u8,
    pub summary: String,
}
impl Plan {
    pub fn prepare(
        path: &Path,
        expected: Option<[u8; 32]>,
        allow_inferred: bool,
        capture: GameCapture<'_>,
        frame: Frozen,
        client: &UltimateClient,
        stop: &AtomicBool,
        progress: impl FnMut(usize),
    ) -> Result<Self> {
        let bytes = Preview::read(path)?;
        let game = capture.game;
        let slot = capture.slot;
        let mut target =
            State::decode(&bytes, game, slot).map_err(|e| format!("Slot {slot} · {e}"))?;
        let digest = bytes[bytes.len() - 32..].try_into().unwrap();
        if expected.is_some_and(|v| v != digest) {
            return Err("Slot changed on disk".into());
        }
        if !capture.trace.is_some_and(History::fresh) {
            return Err("Wait for a fresh 6510 trace".into());
        }
        let recovery = capture.encode(frame.capture(client, stop, false, None, progress)?)?;
        // Only recommend cold start after the saved image has passed the
        // same decoder used by the game library, before any restore writes.
        let fallback = |reason: String| {
            format!(
                "Live load blocked · {reason}. Try Game Library → Saved Games after stopping the link. Load slot {slot} to reset the C64."
            )
        };
        let live = State::decode(&recovery, game, slot)
            .map_err(|e| fallback(format!("Current freeze · {e}")))?;
        let confirmed = target.compare(&live).map_err(fallback)?;
        let sid = target.stage_sid(allow_inferred);
        let audio = if confirmed == 25 {
            "restore 25 confirmed SID registers"
        } else if sid == 25 {
            "restore 25 SID registers including inferred values"
        } else {
            "keep live SID (incomplete or inferred)"
        };
        let interrupts = if target.dual.is_some() {
            "Restore both CIA1 timer latches and the raster interrupt".into()
        } else if let Some(timing) = target.timing {
            match timing {
                Timing::RasterNmi => "Synchronise CIA2 Timer A with PAL raster 31".into(),
                Timing::FrameNmi => "Synchronise CIA2 Timer A frame NMI".into(),
                Timing::FrameCheck => "Synchronise CIA1 Timer B one-shot".into(),
            }
        } else if target.timer_b {
            "Restore CIA2 Timer B one-shot and NMI mask on resume".into()
        } else if kernal::mapped(target.image.ram[1]) {
            let ram = &target.image.ram;
            format!(
                "Port ${:02X} → ${:02X} · KERNAL IRQ ${:04X} → ${:04X} · BRK ${:02X}{:02X} · NMI ${:02X}{:02X} · restore raster and CIA masks",
                live.image.ram[1],
                ram[1],
                kernal::vector(&live.image.ram),
                kernal::vector(ram),
                ram[0x317],
                ram[0x316],
                ram[0x319],
                ram[0x318]
            )
        } else {
            if let Some(chain) = &target.dispatch {
                format!(
                    "Indirect IRQ via ${:04X} · {} handlers · restore raster and CIA masks",
                    chain.pointer,
                    chain.handlers.len()
                )
            } else if target.image.chips.as_ref().unwrap().0[47] & 6 != 0 {
                "Restore raster and CIA masks".into()
            } else {
                if !target.cycle.is_empty() {
                    "Restore raster comparator and keep CIA masks".into()
                } else {
                    "Keep CIA masks".into()
                }
            }
        };
        let summary = format!(
            "PC ${:04X} → ${:04X} · IRQ ${:04X} · raster {}\nVerify RAM, colour and VIC-II · {interrupts} · {audio}",
            frame.pc(),
            target.image.frame.pc(),
            target.irq,
            target.raster
        );
        Ok(Self {
            target,
            original: frame,
            recovery,
            path: path.into(),
            digest,
            id: game.id.clone(),
            slot,
            summary,
        })
    }
    pub fn restored_vic(&self) -> [u8; 48] {
        self.target.image.chips.as_ref().unwrap().0[..48].try_into().unwrap()
    }
    pub fn slot(&self) -> u8 {
        self.slot
    }
    pub fn timer_b(&self) -> bool {
        self.target.timer_b
    }
    pub fn irqs(&self) -> Vec<u16> {
        self.target.expected_irqs()
    }
    pub fn apply(
        self,
        backup: &Path,
        capture: GameCapture<'_>,
        frame: Frozen,
        client: &UltimateClient,
        stop: &AtomicBool,
        mut progress: impl FnMut(usize),
    ) -> Result<Frozen> {
        if self.original != frame
            || capture.game.id != self.id
            || capture.slot != self.slot
            || !capture.trace.is_some_and(History::fresh)
        {
            return Err("Freeze or tracking changed. Check again".into());
        }
        if Preview::open(&self.path, capture.game, self.slot)?.digest != self.digest {
            return Err("Snapshot changed after comparison".into());
        }
        let live = State::decode(&self.recovery, capture.game, self.slot)?;
        let h = capture.trace.unwrap();
        if h.lost != 0
            || h.irq.last != Some(live.irq)
            || h.irq.hits != live.trace.irq_hits
            || h.packets < live.trace.packets
        {
            return Err("IRQ activity or trace continuity changed. Check again".into());
        }
        // Confirmation may have been left open. Check the complete pause,
        // including memory outside the stack, before committing its backup.
        let now = frame.capture(client, stop, false, None, |_| {})?;
        let sampled = &now.chips.as_ref().unwrap().0;
        let previous = live.image.chips.as_ref().unwrap();
        if now.ram != live.image.ram
            || now.colour != live.image.colour
            || !previous.same_game_bank_and_timers(sampled)
            || sampled[..98] != previous.0[..98]
            || sampled[112..] != previous.0[112..]
        {
            return Err("Frozen state changed since comparison. Check again".into());
        }
        persist(backup, &self.recovery).map_err(|e| format!("Recovery save failed · {e}"))?;
        if Preview::read(backup)? != self.recovery {
            return Err("Recovery verification failed".into());
        }
        progress(0);
        frame.restore_verified(client, stop, self.target.image, true, &mut progress)
    }
}

#[cfg(test)]
pub(super) fn validate_pair(game: &Identity, pair: &[(Vec<u8>, u8)]) {
    for i in 0..2 {
        let mut target = State::decode(&pair[i].0, game, pair[i].1).unwrap();
        let current = State::decode(&pair[1 - i].0, game, pair[1 - i].1).unwrap();
        let sid = target.compare(&current).unwrap();
        println!(
            "Plan to slot {} passed. IRQ ${:04X}, raster {}, SID writes {}",
            pair[i].1, target.irq, target.raster, sid
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Identity, Vec<u8>) {
        make_fixture(|_, _| {}, 0)
    }
    fn make_fixture(
        configure: impl FnOnce(&mut Image, &mut History),
        cia1: u16,
    ) -> (Identity, Vec<u8>) {
        let game = Identity::prg("test".into(), "a".repeat(64));
        let mut image = super::super::tests::sample();
        image.ram[0xfffe..].copy_from_slice(&[0, 0x95]);
        let d = &mut image.chips.as_mut().unwrap().0;
        d[26] = 1;
        d[99] = 3;
        let mut h = History::default();
        h.packets = 30;
        h.irq.last = Some(0x9500);
        h.irq.hits = 5;
        h.chip_writes[17] = Some(d[17]);
        h.chip_writes[18] = Some(250);
        h.chip_writes[26] = Some(1);
        configure(&mut image, &mut h);
        let mut b = GameCapture {
            game: &game,
            slot: 1,
            trace: Some(&h),
            picture: None,
        }
        .encode(image)
        .unwrap();
        let len = u32::from_le_bytes(b[14..18].try_into().unwrap()) as usize;
        let mut meta: Metadata = serde_json::from_slice(&b[META..META + len]).unwrap();
        let trace = meta.trace.as_mut().unwrap();
        trace.masks = [Some((1, true)), Some((cia1, true)), Some((0, true))];
        trace.inferred[47..72].fill(Some(9));
        let data = serde_json::to_vec(&meta).unwrap();
        b.truncate(META);
        b[14..18].copy_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend(data);
        b.resize(b.len() + THUMB, 0);
        b.extend(Sha256::digest(&b));
        (game, b)
    }
    #[test]
    fn stale_inferred_mask_yields_to_readback_but_write_only_masks_stay_strict() {
        let (id, b) = fixture();
        let len = u32::from_le_bytes(b[14..18].try_into().unwrap()) as usize;
        let check = |vic, cia2| {
            let mut meta: Metadata = serde_json::from_slice(&b[META..META + len]).unwrap();
            let trace = meta.trace.as_mut().unwrap();
            trace.confirmed[26] = None;
            trace.inferred[26] = Some(0);
            trace.masks[0] = vic;
            trace.masks[2] = cia2;
            let data = serde_json::to_vec(&meta).unwrap();
            let mut bytes = b[..META].to_vec();
            bytes[14..18].copy_from_slice(&(data.len() as u32).to_le_bytes());
            bytes.extend(data);
            bytes.resize(bytes.len() + THUMB, 0);
            bytes.extend(Sha256::digest(&bytes));
            State::decode(&bytes, &id, 1)
        };
        let stale = Some((0, true));
        check(stale, stale).unwrap();
        assert!(check(Some((0, false)), stale).is_err());
        assert!(check(None, stale).is_err());
        assert!(check(stale, None).err().unwrap().contains("CIA2"));
        assert!(check(stale, Some((1, true))).is_err());
    }

    #[test]
    fn indirect_timer_restore_validates_the_pointer_line_and_exit() {
        let state = |phase: u8, line: u8, mask: u16, ctrl: u8, exit: u8| {
            let (id, bytes) = make_fixture(
                |image, h| {
                    image.ram[1] = 0x35;
                    image.frame.record[10] = 0x35;
                    image.ram[256 + 236 + 10] = 0x35;
                    image.chips.as_mut().unwrap().0[102] = ctrl;
                    h.chip_writes[18] = Some(line);
                    let ram = &mut image.ram;
                    ram[0x9500..0x950c]
                        .copy_from_slice(&[0x8d, 2, 0, 0x8e, 3, 0, 0x8c, 4, 0, 0x6c, 0, 6]);
                    ram[0x600] = 0;
                    ram[0x601] = phase;
                    ram[0x53] = 2;
                    ram[0x702] = 150;
                    for (start, next) in [(0x800, 9), (0x900, 8)] {
                        let mut code = if next == 9 {
                            vec![0xae, 0x53, 0, 0xbd, 0, 7, 0x38, 0xe9, 5]
                        } else {
                            vec![0xa9, 200]
                        };
                        code.extend([
                            0x8d, 0x12, 0xd0, 0xa9, 0, 0x8d, 0, 6, 0xa9, next, 0x8d, 1, 6,
                        ]);
                        code.extend([
                            0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, 2, 0, 0xae, 3, 0, 0xac, 4, 0, exit,
                        ]);
                        ram[start..start + code.len()].copy_from_slice(&code);
                    }
                },
                mask,
            );
            State::decode(&bytes, &id, 1)
        };
        let mut saved = state(9, 145, 1, 0, 0x40).unwrap();
        let live = state(8, 200, 1, 0, 0x40).unwrap();
        saved.compare(&live).unwrap();
        let d = &saved.image.chips.unwrap().0;
        assert_eq!((d[18], d[47], d[121]), (145, 7, 1));
        assert!(state(9, 145, 1, 1, 0x40).is_err());
        assert!(state(9, 145, 2, 0, 0x40).is_err());
        assert!(state(9, 146, 1, 0, 0x40).is_err());
        assert!(state(0xd0, 145, 1, 0, 0x40).is_err());
        assert!(state(9, 145, 1, 0, 0x60).is_err());
    }

    #[test]
    fn kernal_restore_checks_dispatch_phase_masks_and_timer_controls() {
        let mapped_state = |handler: u16, line: u8, mask: u16, ctrl: u8, port: u8| {
            let (id, bytes) = make_fixture(
                |image, h| {
                    image.ram[1] = port;
                    image.frame.record[10] = port;
                    image.ram[256 + 236 + 10] = port;
                    h.irq.last = Some(0xff48);
                    h.chip_writes[18] = Some(line);
                    image.chips.as_mut().unwrap().0[102] = ctrl;
                    image.ram[0x314..0x316].copy_from_slice(&handler.to_le_bytes());
                    for (addr, next, scan, reverse) in
                        [(0x800, 9, 120, false), (0x900, 8, 60, true)]
                    {
                        let mut body = vec![0xd8];
                        let select = [0xa9, 0, 0x8d, 0x14, 3, 0xa9, next, 0x8d, 0x15, 3];
                        let raster = [0xa9, scan, 0x8d, 0x12, 0xd0];
                        if reverse {
                            body.extend(raster);
                            body.extend(select);
                        } else {
                            body.extend(select);
                            body.extend(raster);
                        }
                        body.extend([0x4c, 0, 0x0a]);
                        image.ram[addr..addr + body.len()].copy_from_slice(&body);
                    }
                    image.ram[0xa00..0xa0e].copy_from_slice(&[
                        0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, 0x0d, 0xdc, 0x68, 0xa8, 0x68, 0xaa, 0x68,
                        0x40,
                    ]);
                },
                mask,
            );
            State::decode(&bytes, &id, 1)
        };
        let state = |handler, line, mask, ctrl| mapped_state(handler, line, mask, ctrl, 0x37);
        let mut target = state(0x800, 60, 1, 0).unwrap();
        let mut copy = mapped_state(0x900, 120, 1, 0, 0x36).unwrap();
        copy.compare(&target).unwrap();
        assert_eq!(copy.expected_irqs(), vec![0xff48]);
        assert_eq!(copy.image.frame.registers()[5], 0x36);
        target.compare(&copy).unwrap();
        assert_eq!(target.image.frame.registers()[5], 0x37);
        assert!(mapped_state(0x900, 120, 1, 0, 0x34).is_err());
        assert!(
            mapped_state(0x900, 120, 1, 0, 0x26)
                .unwrap()
                .compare(&target)
                .is_err()
        );
        assert!(
            mapped_state(0x900, 120, 1, 0, 0x36)
                .unwrap()
                .compare(&target)
                .is_ok()
        );
        let current = state(0x900, 120, 1, 0).unwrap();
        target.compare(&current).unwrap();
        assert_eq!(target.expected_irqs(), vec![0xff48]);
        let staged = &target.image.chips.as_ref().unwrap().0;
        assert_eq!((staged[18], staged[47], staged[121]), (60, 7, 1));
        // Both snapshots contain the title dispatcher and the gameplay
        // chain. Only the selected IRQ and NMI vectors differ.
        let mut title = state(0x800, 60, 0, 0).unwrap();
        for s in [&mut target, &mut title] {
            let ram = &mut s.image.ram;
            ram[0x316..0x318].copy_from_slice(&[0, 0x10]);
            ram[0xb00..0xb05].copy_from_slice(&[0xa9, 0, 0x8d, 0x12, 0xd0]);
            ram[0xb05..0xb13].copy_from_slice(&[
                0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, 0x0d, 0xdc, 0x68, 0xa8, 0x68, 0xaa, 0x68, 0x40,
            ]);
            ram[0xc00] = 0x40;
            ram[0xd00] = 0x40;
        }
        title.image.ram[0x314..0x316].copy_from_slice(&[0, 11]);
        title.image.ram[0x318..0x31a].copy_from_slice(&[0, 12]);
        target.image.ram[0x318..0x31a].copy_from_slice(&[0, 13]);
        title.raster = 0;
        title.cycle = kernal::handlers(&title.image.ram, 0xff48, 0).unwrap();
        title.compare(&target).unwrap();
        assert_eq!(title.image.chips.as_ref().unwrap().0[121], 0);
        target.compare(&title).unwrap();
        title.image.ram[0xc00] = 0;
        assert!(target.compare(&title).is_err());
        title.image.ram[0xc00] = 0x40;
        title.image.ram[0x318..0x31a].copy_from_slice(&[0, 0xd0]);
        assert!(target.compare(&title).is_err());
        assert!(state(0x800, 120, 1, 0).is_err());
        assert!(state(0x800, 60, 1, 1).is_err());
        assert!(state(0x800, 60, 2, 0).is_err());
        assert!(state(0xe100, 60, 1, 0).is_err());
        assert!(state(0x800, 60, 0, 0).unwrap().compare(&current).is_err());
    }

    #[test]
    fn rotating_handlers_require_a_closed_matching_sequence() {
        let mut ram = vec![0; RAM];
        for (start, page, line) in [(0x800, 9, 55), (0x900, 8, 80)] {
            ram[start..start + 19].copy_from_slice(&[
                0x48, 0xa9, 0, 0x8d, 0xfe, 0xff, 0xa9, page, 0x8d, 0xff, 0xff, 0xa9, line, 0x8d,
                0x12, 0xd0, 0x4c, 0, 6,
            ]);
        }
        let a = raster_cycle(&ram, 0x800, 0x900, 55).unwrap();
        assert_eq!(a, raster_cycle(&ram, 0x900, 0x800, 80).unwrap());
        assert!(raster_cycle(&ram, 0x800, 0x900, 54).is_err());
        let (game, b) = fixture();
        let mut target = State::decode(&b, &game, 1).unwrap();
        let mut live = State::decode(&b, &game, 1).unwrap();
        for (state, irq, next, line, counter) in [
            (&mut target, 0x800, 0x900u16, 55, 1),
            (&mut live, 0x900, 0x800u16, 80, 2),
        ] {
            state.image.ram[1] = 0x35;
            state.image.ram[0x800..0xa00].copy_from_slice(&ram[0x800..0xa00]);
            state.image.ram[0xfffe..].copy_from_slice(&next.to_le_bytes());
            state.irq = irq;
            state.raster = line;
            state.cycle = raster_cycle(&ram, irq, next, line).unwrap();
            let chip = &mut state.image.chips.as_mut().unwrap().0;
            chip[102] = 1;
            chip[100] = counter;
        }
        target.compare(&live).unwrap();
        let record = &target.image.chips.as_ref().unwrap().0;
        assert_eq!((record[47], record[18], record[120]), (1, 55, 0));
        ram[0x907] = 10;
        assert!(raster_cycle(&ram, 0x800, 0x900, 55).is_err());
    }
    #[test]
    fn inferred_sid_is_opt_in_and_requires_a_complete_set() {
        let (game, b) = fixture();
        let mut state = State::decode(&b, &game, 1).unwrap();
        assert_eq!(state.stage_sid(false), 0);
        state.trace.inferred[60] = None;
        assert_eq!(state.stage_sid(true), 0);
        state.trace.inferred[60] = Some(9);
        assert_eq!(state.stage_sid(true), 25);
        assert_eq!(state.image.chips.as_ref().unwrap().0[48..73], [9; 25]);
    }

    #[test]
    fn inferred_sid_and_cia_are_never_written() {
        let (game, b) = fixture();
        let mut saved = State::decode(&b, &game, 1).unwrap();
        let mut live = State::decode(&b, &game, 1).unwrap();
        assert_eq!(saved.compare(&live).unwrap(), 0);
        assert_eq!(saved.image.chips.as_ref().unwrap().0[47..98], [0; 51]);
        live.raster += 1;
        assert!(saved.compare(&live).is_err());
        live.raster -= 1;
        live.image.ram[0xd201] = 4;
        assert!(saved.compare(&live).is_err());
        live.image.ram[0xd201] = 0;
        live.image.ram[0x9500] = 7;
        assert!(saved.compare(&live).is_err());
    }
    #[test]
    fn reject_timer_or_replay_flags_even_with_valid_digest() {
        let (game, b) = fixture();
        for index in [47, 73, 102, 121] {
            let mut changed = b[..b.len() - 32].to_vec();
            changed[BASE + index] = 1;
            changed.extend(Sha256::digest(&changed));
            assert!(State::decode(&changed, &game, 1).is_err());
        }
    }
}
