//! One-shot Timer B with a rotating raster chain and two NMI handlers.
//! Identify the supported code layout from RAM, independent of file name.
//! The counters are stopped at readback. The game starts the next one-shot.
use super::*;

pub(crate) const IRQS: [u16; 3] = [0xf723, 0xf761, 0xfc0f];
pub(crate) const NMIS: [u16; 2] = [0xf87c, 0xf92a];

pub(super) fn validate(
    ram: &[u8],
    d: &[u8],
    trace: &Observation,
    irq: u16,
    vector: u16,
    raster: u16,
) -> Result<()> {
    let nmi = u16::from_le_bytes([ram[0xfffa], ram[0xfffb]]);
    let write = |i: usize| trace.confirmed[i].or(trace.inferred[i]);
    if ram[..2] != [0x2f, 0x35]
        || !IRQS.contains(&irq)
        || !NMIS.contains(&nmi)
        || trace.masks.map(|m| m.map(|v| v.0)) != [Some(1), Some(0), Some(10)]
        || !matches!(
            (vector, raster),
            (0xf723, 247 | 249) | (0xf761, 20) | (0xfc0f, 0..=255)
        )
        || !matches!(d[102], 0xc8 | 8 | 0)
        || d[105] != 8
        || d[108] != 8
        || d[111] != 8
        || d[109] != 0xa8
        || !matches!(d[110], 7 | 9 | 12 | 0x24)
        || write(94) != Some(d[109])
        || write(95) != Some(d[110])
        || !matches!(write(103), Some(0x19 | 9))
    {
        return Err("Unsupported CIA2 Timer B phase or latch. Freeze again during gameplay.".into());
    }
    // Check the interrupt entry points, mask setup, Timer B reloads,
    // and vector stores. No trace-only mask or arbitrary timer replay.
    let signatures: &[(usize, &[u8])] = &[
        (0xf0d2, &[0xad, 0x0d, 0xdd, 0xa9, 0x8a, 0x8d, 0x0d, 0xdd]),
        (
            0xf723,
            &[
                0x48, 0x98, 0x48, 0x8a, 0x48, 0xd8, 0xa9, 0xff, 0x8d, 0x19, 0xd0, 0xa9, 0x61, 0x8d,
                0xfe, 0xff, 0xa9, 0xf7, 0x8d, 0xff, 0xff, 0xa2, 20, 0x8e, 0x12, 0xd0,
            ],
        ),
        (
            0xf761,
            &[
                0x48, 0x98, 0x48, 0x8a, 0x48, 0xa9, 0xff, 0x8d, 0x19, 0xd0, 0xa9, 0xa8, 0x8d, 6,
                0xdd, 0xa9, 7, 0x8d, 7, 0xdd, 0xa9, 0x19, 0x8d, 15, 0xdd, 0xa9, 15, 0x8d, 0xfe,
                0xff, 0xa9, 0xfc, 0x8d, 0xff, 0xff,
            ],
        ),
        (
            0xfc0f,
            &[
                0x48, 0x98, 0x48, 0x8a, 0x48, 0xd8, 0xa9, 0xff, 0x8d, 0x19, 0xd0,
            ],
        ),
        (
            0xfc6c,
            &[
                0xa9, 247, 0x8d, 0x12, 0xd0, 0xa9, 0x23, 0x8d, 0xfe, 0xff, 0xa9, 0xf7, 0x8d, 0xff,
                0xff,
            ],
        ),
        (0xf87c, &[0x48, 0xad, 13, 0xdd, 0x29, 8, 0xf0, 9]),
        (
            0xf915,
            &[0xa9, 0x2a, 0x8d, 0xfa, 0xff, 0xa9, 0xf9, 0x8d, 0xfb, 0xff],
        ),
        (0xf92a, &[0x48, 0xad, 13, 0xdd, 0x29, 8, 0xf0, 0x2a]),
        (
            0xf960,
            &[
                0xa9, 0x7c, 0x8d, 0xfa, 0xff, 0xa9, 0xf8, 0x8d, 0xfb, 0xff, 0xa9, 9, 0x8d, 7, 0xdd,
                0xa9, 0x19, 0x8d, 15, 0xdd,
            ],
        ),
    ];
    for &(addr, code) in signatures {
        if !ram[addr..].starts_with(code) {
            return Err(format!("Unverified CIA2 interrupt code at ${addr:04X}"));
        }
    }
    Ok(())
}
