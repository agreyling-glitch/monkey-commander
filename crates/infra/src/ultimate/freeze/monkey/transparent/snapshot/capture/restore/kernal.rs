//! $36 and $37 map ROM over the hardware vectors. The KERNAL pushes registers
//! and dispatches through $0314. The stored vector is the *next* handler.
use super::*;

// Both mappings expose KERNAL and I/O. LORAM selects RAM or BASIC at
// $A000. Keep IRQ validation in the RAM common to both and always resume
// with the exact saved port, even in a temporary bank-switch routine.
pub(super) fn mapped(port: u8) -> bool {
    matches!(port & 7, 6 | 7)
}

pub(super) fn vector(ram: &[u8]) -> u16 {
    u16::from_le_bytes([ram[0x314], ram[0x315]])
}

fn code_limit(handler: u16) -> Result<usize> {
    match handler {
        0x400..=0x9ff0 => Ok(0xa000),
        0xc000..=0xcff0 => Ok(0xd000),
        _ => Err(format!(
            "KERNAL IRQ destination ${handler:04X} is outside visible game RAM"
        )),
    }
}

const ACK: &[u8] = &[
    0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, 0x0d, 0xdc, 0x68, 0xa8, 0x68, 0xaa, 0x68, 0x40,
];
fn line(code: &[u8]) -> Option<u8> {
    match code {
        [0xa9, n, 0x8d, 0x12, 0xd0] => Some(*n),
        _ => None,
    }
}

pub(super) fn handlers(ram: &[u8], irq: u16, raster: u16) -> Result<Vec<RasterStep>> {
    if irq != 0xff48 {
        return Err(format!("Expected KERNAL IRQ $FF48, observed ${irq:04X}"));
    }
    sequence(ram, vector(ram), raster)
}

fn sequence(ram: &[u8], first: u16, raster: u16) -> Result<Vec<RasterStep>> {
    let mut handler = first;
    let mut steps = Vec::<RasterStep>::new();
    let err = "Unverified KERNAL IRQ sequence. Freeze during steady gameplay";
    for _ in 0..16 {
        let start = usize::from(handler);
        let code = &ram[start..code_limit(handler)?.min(start + 1024)];
        let stores = code.windows(10).position(|w| {
            w[0] == 0xa9 && w[2..6] == [0x8d, 0x14, 3, 0xa9] && w[7..] == [0x8d, 0x15, 3]
        });
        // A fixed dispatcher may have multiple raster splits. Require local
        // evidence of the selected comparator and an IRQ return, and never
        // treat a partial vector update as a fixed routine.
        if steps.is_empty() && stores.is_none() {
            let end = code
                .windows(6)
                .position(|w| {
                    matches!(
                        w,
                        [0x68, 0xa8, 0x68, 0xaa, 0x68, 0x40] | [0x68, 0xaa, 0x68, 0xa8, 0x68, 0x40]
                    )
                })
                .or_else(|| {
                    code.windows(3)
                        .position(|w| matches!(w, [0x4c, 0x31 | 0x81, 0xea]))
                })
                .ok_or(err)?;
            let body = &code[..end];
            if body
                .windows(3)
                .any(|w| matches!(w, [0x8c..=0x8e, 0x14 | 0x15, 3]))
                || !body
                    .windows(5)
                    .any(|w| line(w).map(u16::from) == Some(raster))
                || !body.windows(3).any(|w| w == [0x8d, 0x19, 0xd0])
            {
                return Err(err.into());
            }
            return Ok(Vec::new());
        }
        let i = stores.ok_or(err)?;
        if code[0] != 0xd8
            || steps
                .iter()
                .any(|s| s.handler == handler || usize::from(s.stores) == start + i)
        {
            return Err(err.into());
        }
        let next = u16::from_le_bytes([code[i + 1], code[i + 6]]);
        let (line, after) = match (
            code.get(i + 10..i + 15).and_then(line),
            i.checked_sub(5).and_then(|p| line(&code[p..i])),
        ) {
            (Some(n), None) => (n, i + 15),
            (None, Some(n)) => (n, i + 10),
            _ => return Err(err.into()),
        };
        // The shared acknowledge-and-RTI routine can be jumped to or
        // reached by fallthrough. Bound the search before the next handler.
        let tail = &code[after..code.len().min(after + 96)];
        let exit = tail
            .windows(3)
            .enumerate()
            .find_map(|(offset, w)| {
                let addr = if w[0] == 0x4c {
                    usize::from(u16::from_le_bytes([w[1], w[2]]))
                } else {
                    start + after + offset
                };
                (code_limit(addr as u16).is_ok() && ram.get(addr..addr + ACK.len()) == Some(ACK))
                    .then_some(addr as u16)
            })
            .ok_or(err)?;
        if steps.iter().any(|s| s.exit != exit) {
            return Err(err.into());
        }
        steps.push(RasterStep {
            handler,
            stores: (start + i) as u16,
            next,
            line,
            exit,
        });
        if next == first {
            if u16::from(line) != raster {
                return Err(format!(
                    "KERNAL vector ${first:04X} expects line {line}, observed {raster}"
                ));
            }
            steps.sort_by_key(|s| s.handler);
            return Ok(steps);
        }
        handler = next;
    }
    Err(err.into())
}

// Both states have passed independent IRQ decoding. For a mode change,
// additionally require each dispatch path to be resident in both images.
pub(super) fn check_mode(state: &State, other: &State) -> Result<()> {
    let ram = &state.image.ram;
    let peer = &other.image.ram;
    let first = vector(ram);
    if sequence(peer, first, state.raster)? != state.cycle {
        return Err(format!("Different IRQ sequence at ${first:04X}"));
    }
    let resident = |addr: u16, kind: &str| -> Result<()> {
        code_limit(addr).map_err(|_| format!("{kind} ${addr:04X} outside visible game RAM"))?;
        let i = usize::from(addr);
        if ram[i..i + 16] != peer[i..i + 16] {
            return Err(format!("{kind} code differs at ${addr:04X}"));
        }
        Ok(())
    };
    resident(first, "IRQ")?;
    for step in &state.cycle {
        resident(step.handler, "IRQ")?;
        resident(step.exit, "IRQ return")?;
    }
    for (i, kind) in [(0x316, "BRK"), (0x318, "NMI")] {
        let addr = u16::from_le_bytes([ram[i], ram[i + 1]]);
        if ram[i..i + 2] != peer[i..i + 2]
            || (0x400..0xa000).contains(&addr)
            || (0xc000..0xd000).contains(&addr)
        {
            resident(addr, kind)?;
            // Changed vectors must have a recognizable entry. Do not
            // mistake an operand containing $40 for a return instruction.
            let start = usize::from(addr);
            let body = &ram[start..start + 16];
            let known = match i {
                0x318 => matches!(
                    body,
                    [0x40, ..] | [0x48, 0xad, 0x19, 0xd0, 0x29, 1, 0xf0, 2, 0x68, 0x40, ..]
                ),
                _ => body.starts_with(&[0x68, 0xa8, 0x68, 0xaa, 0x68, 0x40]),
            };
            if !known && ram[i..i + 2] != peer[i..i + 2] {
                return Err(format!("Unverified {kind} return at ${addr:04X}"));
            }
        }
    }
    Ok(())
}
