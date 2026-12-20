//! Raster-first IRQs that acknowledge the VIC locally and return with RTI.
//! Decode only bounded, straight-line setup and known balanced epilogues.
use super::RasterStep;

fn visible(addr: usize) -> bool {
    matches!(addr, 0x400..=0xcfff | 0xe000..=0xfff9)
}

// Four contiguous split-screen handlers save the CPU port as well as A/X/Y.
// Pin the bodies (including branches and calls) to the verified Giana Sisters
// layout. Never search arbitrary code for an apparent balanced exit.
fn port_step(ram: &[u8], handler: u16) -> Option<RasterStep> {
    use sha2::{Digest, Sha256};
    let (exit, delay) = match handler {
        0x1217 => (0x1270, 7),
        0x1271 => (0x12f3, 0),
        0x12f4 => (0x1360, 0),
        0x1361 => (0x13bd, 0),
        _ => return None,
    };
    let code = ram.get(handler as usize..=exit as usize)?;
    if !code.starts_with(&[
        0xd8, 0x48, 0x8a, 0x48, 0x98, 0x48, 0xa5, 1, 0x48, 0xa9, 0x35, 0x85, 1,
    ]) || !code.ends_with(&[0x68, 0x85, 1, 0x68, 0xa8, 0x68, 0xaa, 0x68, 0x40])
    {
        return None;
    }
    let [
        0xa9,
        1,
        0x8d,
        0x19,
        0xd0,
        0xa9,
        line,
        0x8d,
        0x12,
        0xd0,
        0xa9,
        lo,
        0x8d,
        0xfe,
        0xff,
        0xa9,
        hi,
        0x8d,
        0xff,
        0xff,
        ..,
    ] = code.get(13 + delay..)?
    else {
        return None;
    };
    if Sha256::digest(ram.get(0x1217..0x13be)?)[..]
        != [
            0x9e, 0xc5, 0x6a, 0x6, 0xe1, 0x5, 0xea, 0x14, 0xf0, 0x36, 0x8e, 0xcd, 0x7f, 0x17, 0xe6,
            0xae, 0x96, 0x84, 0x7f, 0xf5, 0x2f, 0x5d, 0xda, 0xf3, 0x23, 0xa1, 0x11, 0x3, 0xf2,
            0xc2, 0x64, 0xdf,
        ]
    {
        return None;
    }
    Some(RasterStep {
        handler,
        stores: handler + 23 + delay as u16,
        next: u16::from_le_bytes([*lo, *hi]),
        line: *line,
        exit,
    })
}

fn step(ram: &[u8], handler: u16) -> Option<RasterStep> {
    let start = usize::from(handler);
    if ram.get(start) == Some(&0xd8) {
        return port_step(ram, handler);
    }
    if !visible(start) || ram[start] != 0x48 {
        return None;
    }
    let mut pc = start + 1;
    let mut tail = None;
    while pc < start + 80 {
        let size = match ram.get(pc..)? {
            [
                0xa9,
                1,
                0x8d,
                0x19,
                0xd0,
                0xa9,
                line,
                0x8d,
                0x12,
                0xd0,
                0xa9,
                mode,
                0x8d,
                0x11,
                0xd0,
                ..,
            ] if tail.is_none() && mode & 128 == 0 => {
                tail = Some(*line);
                15
            }
            [0xa9, _, 0x8d, 0xfe, 0xff, ..] => break,
            [0xa9, _, 0x8d, 0x16 | 0x18 | 0x21, 0xd0, ..] | [0xa5, _, 0x8d, 0x21, 0xd0, ..] => 5,
            [0xa5, _, 0x29, 7, 9, 0xd0, 0x8d, 0x16, 0xd0, ..] => 9,
            [0x38, 0xa9, _, 0xe9, 1, 0xd0, 0xfc, ..] => 7,
            [0xe6, 2..=255, ..] => 2,
            [0xa9, 0, 0x85, 2..=255, ..] => 4,
            _ => return None,
        };

        pc += size;
    }
    if pc >= start + 80 {
        return None;
    }
    let [
        0xa9,
        lo,
        0x8d,
        0xfe,
        0xff,
        0xa9,
        hi,
        0x8d,
        0xff,
        0xff,
        rest @ ..,
    ] = ram.get(pc..)?
    else {
        return None;
    };
    let len = match rest {
        [0x68, 0x40, ..] => 2,
        [0x20, l, h, 0x68, 0x40, ..] if visible(u16::from_le_bytes([*l, *h]) as usize) => 5,
        [
            0x8a,
            0x48,
            0x98,
            0x48,
            0x20,
            l,
            h,
            0x68,
            0xa8,
            0x68,
            0xaa,
            0x68,
            0x40,
            ..,
        ] if visible(u16::from_le_bytes([*l, *h]) as usize) => 13,
        _ => return None,
    };
    let exit = pc + 10 + len - 1;
    if !visible(exit) || (start < 0xd000 && exit >= 0xd000) {
        return None;
    }
    Some(RasterStep {
        handler,
        stores: pc as u16,
        next: u16::from_le_bytes([*lo, *hi]),
        line: tail?,
        exit: exit as u16,
    })
}

// Pac-Mania mixes vector-first and raster-first stores. Verify the entire
// contiguous IRQ region, including the single-line title handler. Only the
// music-call enable operand at $576D varies between the two known states.
fn pac_mania(ram: &[u8]) -> bool {
    use sha2::{Digest, Sha256};
    let Some(code) = ram.get(0x55e2..0x57e3) else {
        return false;
    };
    let mut bytes = [0; 0x201];
    bytes.copy_from_slice(code);
    let flag = &mut bytes[0x576d - 0x55e2];
    if *flag > 1 {
        return false;
    }
    *flag = 0;
    Sha256::digest(bytes)[..]
        == [
            0x4, 0x58, 0x59, 0x4a, 0x3, 0xb3, 0xea, 0x15, 0x4f, 0x16, 0x2, 0xb4, 0x36, 0xd5, 0x14,
            0x37, 0x5f, 0x35, 0x77, 0x1f, 0xbd, 0xb9, 0xd9, 0x82, 0x42, 0xfd, 0xf4, 0xc, 0x65,
            0x4d, 0xaa, 0x81,
        ]
}

fn pac_cycle(ram: &[u8], first: u16) -> Option<Vec<RasterStep>> {
    // Handler, low vector operand, raster operand, RTI.
    let phases = [
        (0x55e2, 0x55ee, 0x55f8, 0x5628),
        (0x5629, 0x5635, 0x5641, 0x5646),
        (0x5647, 0x569d, 0x5698, 0x56a7),
        (0x56a8, 0x56cd, 0x56b9, 0x56d7),
        (0x56d8, 0x56e9, 0x56e4, 0x5702),
        (0x5705, 0x5756, 0x5751, 0x5760),
        (0x5761, 0x57a1, 0x579c, 0x57bf),
    ];
    if !phases.iter().any(|p| p.0 == first) || !pac_mania(ram) {
        return None;
    }
    let mut cycle = Vec::new();
    for (i, (handler, operand, line, exit)) in phases.iter().copied().enumerate() {
        let next = u16::from_le_bytes([ram[operand], ram[operand + 5]]);
        if next != phases[(i + 1) % phases.len()].0 {
            return None;
        }
        cycle.push(RasterStep {
            handler,
            next,
            stores: operand as u16 - 1,
            line: ram[line],
            exit,
        });
    }
    Some(cycle)
}

pub(super) fn chain(ram: &[u8], first: u16) -> Option<Vec<RasterStep>> {
    if let Some(chain) = pac_cycle(ram, first) {
        return Some(chain);
    }
    let mut steps = Vec::new();
    let mut addr = first;
    for _ in 0..16 {
        let s = step(ram, addr)?;
        if steps
            .iter()
            .any(|p: &RasterStep| p.handler <= s.exit && s.handler <= p.exit)
        {
            return None;
        }
        addr = s.next;
        steps.push(s);
        if addr == first && steps.len() > 1 {
            steps.sort_by_key(|s| s.handler);
            return Some(steps);
        }
    }
    None
}

// Alternating title IRQ immediately follows the gameplay chain. The
// operand has already been toggled for the *following* interrupt.
fn alternating(ram: &[u8], addr: u16) -> Option<u8> {
    let start = usize::from(addr);
    let code = ram.get(start..start + 68)?;
    let operand = (start + 29) as u16;
    if !visible(start)
        || !visible(start + 67)
        || !matches!(code[29], 0 | 128)
        || code[..29]
            != [
                0x48, 0xa9, 7, 0x38, 0xe9, 1, 0xd0, 0xfc, 0xa9, 0x2d, 0x8d, 0x18, 0xd0, 0xa9, 0xf0,
                0x8d, 0x21, 0xd0, 0xa9, 0x1b, 0x8d, 0x11, 0xd0, 0xa9, 0xc8, 0x8d, 0x16, 0xd0, 0xa9,
            ]
        || code[30..38] != [0x85, 0x2f, 0xa9, 1, 0x8d, 0x19, 0xd0, 0xad]
        || code[38..40] != operand.to_le_bytes()
        || code[40..46] != [0x8d, 0x12, 0xd0, 0x49, 0x80, 0x8d]
        || code[46..48] != operand.to_le_bytes()
        || code[48..]
            != [
                0x20, 0x4b, 0xb2, 0xa5, 0x2f, 0xf0, 0x0b, 0x8a, 0x48, 0x98, 0x48, 0x20, 0x23, 0x0e,
                0x68, 0xa8, 0x68, 0xaa, 0x68, 0x40,
            ]
    {
        return None;
    }
    Some(code[29] ^ 128)
}

pub(super) fn title(ram: &[u8], addr: u16) -> Option<RasterStep> {
    if addr == 0x57c0 && pac_mania(ram) {
        return Some(RasterStep {
            handler: addr,
            next: addr,
            stores: 0x57dc,
            line: ram[0x57dd],
            exit: 0x57e2,
        });
    }
    Some(RasterStep {
        handler: addr,
        stores: addr.checked_add(40)?,
        line: alternating(ram, addr)?,
        next: addr,
        exit: addr + 67,
    })
}

// The cartridge writes only the two VIC bank output bits and checks
// readback. Permit the observed title/game switch only for this IRQ layout.
pub(super) fn pac_bank(ram: &[u8], steps: &[RasterStep], bank: u8) -> bool {
    match (bank, steps) {
        (3, [s]) if s.handler == 0x57c0 => title(ram, s.handler).as_ref() == Some(s),
        (0, [s, ..]) => pac_cycle(ram, s.handler).as_deref() == Some(steps),
        _ => false,
    }
}

pub(super) fn compatible(a: &[u8], b: &[u8], left: &[RasterStep], right: &[RasterStep]) -> bool {
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if pac_mania(a) || pac_mania(b) {
        let valid = |ram: &[u8], steps: &[RasterStep]| {
            if steps.len() == 1 {
                steps[0].handler == 0x57c0 && title(ram, 0x57c0).as_ref() == steps.first()
            } else {
                pac_cycle(ram, steps[0].handler).as_deref() == Some(steps)
            }
        };
        return valid(a, left) && valid(b, right);
    }
    let (game, other) = if left.len() > 1 {
        (left, right)
    } else {
        (right, left)
    };
    if game.len() > 1 {
        if chain(a, game[0].handler).as_deref() != Some(game)
            || chain(b, game[0].handler).as_deref() != Some(game)
            || game.iter().any(|s| {
                a[s.handler as usize..=s.exit as usize] != b[s.handler as usize..=s.exit as usize]
            })
        {
            return false;
        }
        if other.len() > 1 {
            return game == other;
        }
        if game.last().unwrap().exit + 1 != other[0].handler {
            return false;
        }
    } else if left[0].handler != right[0].handler {
        return false;
    }
    let addr = other[0].handler;
    alternating(a, addr).is_some() && alternating(b, addr).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Giana Sisters game snapshot in GIANA_SLOT"]
    fn giana_saved_cycle_checks_every_phase_and_rejects_mutation() {
        let bytes = std::fs::read(std::env::var_os("GIANA_SLOT").unwrap()).unwrap();
        let mut ram = bytes[24..24 + 65536].to_vec();
        let cycle = chain(&ram, 0x1217).unwrap();
        assert_eq!(cycle.len(), 4);
        for (irq, next, line) in [
            (0x1217, 0x1271, 89),
            (0x1271, 0x12f4, 118),
            (0x12f4, 0x1361, 252),
            (0x1361, 0x1217, 65),
        ] {
            let verify = super::super::raster_cycle;
            assert_eq!(verify(&ram, irq, next, line).unwrap(), cycle);
            assert!(verify(&ram, irq, next, line + 1).is_err());
            assert!(verify(&ram, irq, irq, line).is_err());
        }
        for pos in 0x1217..0x13be {
            ram[pos] ^= 1;
            assert!(chain(&ram, 0x1361).is_none());
            ram[pos] ^= 1;
        }
    }

    #[test]
    #[ignore = "requires a Pac-Mania image.mfreeze in PAC_MANIA_SLOT"]
    fn pac_mania_checks_all_edges_and_the_variable_operand() {
        let bytes = std::fs::read(std::env::var_os("PAC_MANIA_SLOT").unwrap()).unwrap();
        let mut ram = bytes[24..24 + 65536].to_vec();
        let cycle = chain(&ram, 0x55e2).unwrap();
        assert_eq!(
            cycle.iter().map(|s| s.line).collect::<Vec<_>>(),
            [184, 189, 206, 210, 218, 0, 125]
        );
        for s in &cycle {
            let verify = super::super::raster_cycle;
            assert_eq!(
                verify(&ram, s.handler, s.next, s.line.into()).unwrap(),
                cycle
            );
            assert!(verify(&ram, s.handler, s.next, u16::from(s.line) + 1).is_err());
            assert!(verify(&ram, s.handler, s.handler, s.line.into()).is_err());
        }
        let mut other = ram.clone();
        other[0x576d] ^= 1;
        let idle = [title(&other, 0x57c0).unwrap()];
        assert!(pac_bank(&ram, &cycle, 0));
        assert!(pac_bank(&other, &idle, 3));
        assert!(!pac_bank(&ram, &cycle, 3));
        assert!(!pac_bank(&other, &idle, 0));
        assert_eq!(idle[0].line, 0);
        assert!(compatible(&ram, &other, &cycle, &idle));
        assert!(compatible(&other, &ram, &idle, &cycle));
        other[0x576d] = 2;
        assert!(!compatible(&ram, &other, &cycle, &idle));
        for i in 0x55e2..0x57e3 {
            ram[i] ^= 128;
            assert!(!pac_mania(&ram));
            ram[i] ^= 128;
        }
    }

    fn cycle() -> Vec<u8> {
        let mut ram = vec![0; 65536];
        for (addr, line, next) in [
            (0x3000, 82, 0x3020u16),
            (0x3020, 97, 0x3040),
            (0x3040, 252, 0x3000),
        ] {
            let [lo, hi] = next.to_le_bytes();
            ram[addr..addr + 28].copy_from_slice(&[
                0x48, 0xa9, 1, 0x8d, 0x19, 0xd0, 0xa9, line, 0x8d, 0x12, 0xd0, 0xa9, 0x1b, 0x8d,
                0x11, 0xd0, 0xa9, lo, 0x8d, 0xfe, 0xff, 0xa9, hi, 0x8d, 0xff, 0xff, 0x68, 0x40,
            ]);
        }
        ram
    }
    #[test]
    fn verify_all_edges_before_accepting_a_phase() {
        let ram = cycle();
        let steps = super::super::raster_cycle(&ram, 0x3000, 0x3020, 82).unwrap();
        assert_eq!(chain(&ram, 0x3040).unwrap(), steps);
        assert!(super::super::raster_cycle(&ram, 0x3000, 0x3020, 97).is_err());
        assert!(super::super::raster_cycle(&ram, 0x3000, 0x3040, 82).is_err());
        for i in [0x3022, 0x302c, 0x3051, 0x305b] {
            let mut bad = ram.clone();
            bad[i] ^= 128;
            assert!(chain(&bad, 0x3000).is_none());
        }
        let mut bad = ram.clone();
        bad[0x3027] ^= 1;
        assert!(!compatible(&ram, &bad, &steps, &steps));
    }

    #[test]
    fn title_and_game_share_code_except_the_alternating_line() {
        let mut a = cycle();
        let addr = 0x305c;
        a[addr..addr + 68].copy_from_slice(&[
            0x48, 0xa9, 7, 0x38, 0xe9, 1, 0xd0, 0xfc, 0xa9, 0x2d, 0x8d, 0x18, 0xd0, 0xa9, 0xf0,
            0x8d, 0x21, 0xd0, 0xa9, 0x1b, 0x8d, 0x11, 0xd0, 0xa9, 0xc8, 0x8d, 0x16, 0xd0, 0xa9, 0,
            0x85, 0x2f, 0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, 0x79, 0x30, 0x8d, 0x12, 0xd0, 0x49, 0x80,
            0x8d, 0x79, 0x30, 0x20, 0x4b, 0xb2, 0xa5, 0x2f, 0xf0, 0x0b, 0x8a, 0x48, 0x98, 0x48,
            0x20, 0x23, 0x0e, 0x68, 0xa8, 0x68, 0xaa, 0x68, 0x40,
        ]);
        let mut b = a.clone();
        b[addr + 29] = 128;
        let steps = chain(&a, 0x3000).unwrap();
        let other = [title(&b, addr as u16).unwrap()];
        assert_eq!(other[0].line, 0);
        assert!(compatible(&a, &b, &steps, &other));
        assert!(compatible(&b, &a, &other, &steps));
        b[addr + 46] ^= 1;
        assert!(!compatible(&a, &b, &steps, &other));
    }
}
