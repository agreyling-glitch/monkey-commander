//! RAM-vector split screens that save A/X/Y before JMP (pointer).
//! Follow only bounded, closed chains with matching register restores.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Dispatch {
    pub pointer: u16,
    pub handlers: Vec<(usize, usize)>,
}

fn visible(a: usize) -> bool {
    matches!(a, 0x400..=0xcfff | 0xe000..=0xfff9)
}

fn word(code: &[u8]) -> usize {
    u16::from_le_bytes([code[0], code[1]]) as usize
}

// Indexed sprite splits load a Y coordinate, subtract a lead time and
// write D012. The index comes from a zero-page ordering table.
fn indexed(code: &[u8], ram: &[u8]) -> Option<u8> {
    let tail = code.strip_suffix(&[0x8d, 0x12, 0xd0])?;
    let [0xbd, lo, hi, 0x38, 0xe9, lead] = tail.get(tail.len().checked_sub(6)?..)? else {
        return None;
    };
    let prior = &tail[..tail.len() - 6];
    let index = match prior {
        [.., 0xae, i, 0] => ram[*i as usize],
        [
            ..,
            0xac,
            y,
            0,
            0xbe,
            base,
            0,
            0x38,
            0xfd,
            l,
            h,
            0xf0,
            _,
            0xc9,
            _,
            0xb0,
            _,
        ] if l == lo && h == hi => ram[usize::from(*base) + usize::from(ram[*y as usize])],
        _ => return None,
    };
    let addr = word(&[*lo, *hi]) + usize::from(index);
    visible(addr).then(|| ram[addr].wrapping_sub(*lead))
}

pub(super) fn decode(ram: &[u8], irq: u16, raster: u16) -> Result<Option<Dispatch>> {
    let entry = usize::from(irq);
    let Some([0x8d, a, 0, 0x8e, x, 0, 0x8c, y, 0, 0x6c, lo, hi]) = ram.get(entry..entry + 12)
    else {
        return Ok(None);
    };
    let err = "Unverified indirect IRQ chain. Freeze again during steady gameplay";
    let ptr = word(&[*lo, *hi]);
    if !visible(ptr) || *lo == 255 || !visible(entry + 11) || a == x || x == y || a == y {
        return Err(err.into());
    }
    let first = word(&ram[ptr..]);
    let mut start = first;
    let mut handlers = Vec::new();
    let mut matched = false;
    let exit = [
        0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, *a, 0, 0xae, *x, 0, 0xac, *y, 0, 0x40,
    ];
    for _ in 0..16 {
        if !visible(start) || handlers.iter().any(|&(addr, _)| addr == start) {
            return Err(err.into());
        }
        let limit = if start < 0xd000 { 0xd000 } else { 0xfffa };
        let code = &ram[start..limit.min(start + 512)];
        let i = code
            .windows(10)
            .position(|w| {
                matches!(w, [0xa9, _, 0x8d, _, _, 0xa9, _, 0x8d, _, _])
                    && word(&w[3..]) == ptr
                    && word(&w[8..]) == ptr + 1
            })
            .ok_or(err)?;
        let next = word(&[code[i + 1], code[i + 6]]);
        let end = code[i + 10..]
            .windows(exit.len())
            .position(|w| w == exit)
            .ok_or(err)?
            + i
            + 10;
        let mut selected = false;
        for (off, w) in code[..end].windows(3).enumerate() {
            if w != [0x8d, 0x12, 0xd0] {
                continue;
            }
            let before = &code[..off + 3];
            let line = match before {
                [.., 0xa9, n, 0x8d, 0x12, 0xd0] => *n,
                _ => indexed(before, ram).ok_or(err)?,
            };
            // A branch can return early, leaving the pointer on this same
            // handler for another sprite group. Otherwise the store selects next.
            let repeat = off < i && code[off..i].windows(exit.len()).any(|v| v == exit);
            let dest = if repeat {
                start
            } else {
                selected = true;
                next
            };
            if dest == first && u16::from(line) == raster {
                // Mark a verified incoming edge, including a repeat.
                matched = true;
            }
        }
        if !selected {
            return Err(err.into());
        }
        handlers.push((start, start + end + exit.len()));
        if next == first {
            if !matched {
                return Err(format!(
                    "Indirect IRQ ${first:04X} does not select raster {raster}"
                ));
            }
            handlers.sort_unstable();
            return Ok(Some(Dispatch {
                pointer: ptr as u16,
                handlers,
            }));
        }
        start = next;
    }
    Err(err.into())
}
