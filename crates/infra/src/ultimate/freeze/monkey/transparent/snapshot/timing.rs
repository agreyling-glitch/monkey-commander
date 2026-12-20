//! Raster targets are write-only. Match both the dispatcher and its timer
//! instructions before deriving the incoming raster edge from the RAM vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Timing {
    RasterNmi,
    FrameNmi,
    FrameCheck,
}

impl Timing {
    pub(super) fn irqs(self) -> &'static [u16] {
        match self {
            Self::RasterNmi => &[0x7c78],
            Self::FrameCheck => &[0x400, 0x441, 0x45d, 0x493, 0x4ae],
            Self::FrameNmi => &[0x904, 0x910, 0x91c, 0x928, 0x966, 0x9d7],
        }
    }
}

pub(super) fn identify(ram: &[u8], d: &[u8]) -> Option<(Timing, u8)> {
    if ram.len() != 65536 || ram[0] & 7 != 7 || ram[1] & 7 != 5 || d[26] != 1 {
        return None;
    }
    let vector = u16::from_le_bytes([ram[65534], ram[65535]]);
    // Each dispatcher entry has a raster word followed by a handler.
    // B1D0 points two bytes past the currently programmed raster.
    if vector == 0x7c78
        && ram[0xfffa..0xfffc] == [0x66, 0x7c]
        && d[108] == 1
        && d[111] == 1
        && ram[0x1d..0x29]
            == [
                0xa9, 0x35, 0x85, 0x4b, 0x85, 0x29, 0x85, 0x8f, 0x85, 0, 0x68, 0x40,
            ]
        && ram[0x7c66..0x7c83]
            == [
                0x48, 0xad, 13, 0xdd, 0x29, 1, 0xf0, 8, 0xa9, 0, 0x48, 0xad, 0x12, 0xd0, 0x48,
                0x60, 0x68, 0x40, 0x48, 0xad, 0x19, 0xd0, 0x29, 1, 0xf0, 0xf8, 0x8d, 0x19, 0xd0,
            ]
    {
        let base = usize::from(u16::from_le_bytes([ram[0x68], ram[0x69]]));
        let offset = usize::from(ram[0xb1d0]).checked_sub(2)?;
        let line = ram.get(base + offset..base + offset + 2)?;
        if offset % 4 == 0 && line[1] == 0 {
            return Some((Timing::RasterNmi, line[0]));
        }
    }
    if d[103..106] == [7, 0x4d, 8]
        && ram[0x4fb..0x518]
            == [
                0xae, 6, 0xdc, 0xac, 7, 0xdc, 0xa9, 0x19, 0x8d, 0x0f, 0xdc, 0xa5, 0xaf, 0xf0, 3,
                0xc6, 0xaf, 0x60, 0x8a, 0x30, 3, 0x98, 0xf0, 0xf9, 0xa9, 0x0b, 0x8d, 0x11, 0xd0,
            ]
        && ram[0x411..0x415] == [0x30, 0x8d, 0x12, 0xd0]
        && ram[0x4d3..0x4d9] == [0xad, 0xcb, 4, 0x8d, 0x12, 0xd0]
    {
        let line = match vector {
            0x400 => 252,
            0x441 => 48,
            0x45d => 82,
            0x493 => 97,
            0x4ae if matches!(ram[0x4cb], 0 | 128) => ram[0x4cb] ^ 128,
            _ => return None,
        };
        return Some((Timing::FrameCheck, line));
    }
    if d[108] == 1
        && ram[0xfffa..0xfffc] == [0xe6, 0x0b]
        && ram[0x904..0x91c]
            == [
                0x2c, 13, 0xdc, 16, 4, 0x58, 0x4c, 0x34, 9, 0x4c, 0x5f, 10, 0x2c, 13, 0xdc, 16, 4,
                0x58, 0x4c, 0x34, 9, 0x4c, 0xe8, 10,
            ]
        && ram[0xbe6..0xbf2]
            == [
                0x2c, 13, 0xdd, 0x30, 1, 0x40, 0x48, 0xa9, 0, 0x8d, 0x2c, 0xd0,
            ]
    {
        let line = match vector {
            0x904 => 65,
            0x910 => 121,
            0x91c => 128,
            0x928 => 134,
            0x966 => 161,
            0x9d7 if ram[0x80] <= 2 => ram[0xa57 + usize::from(ram[0x80])],
            _ => return None,
        };
        return Some((Timing::FrameNmi, line));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raster_nmi_requires_the_indirect_return_and_next_raster() {
        let mut ram = vec![0; 65536];
        ram[..2].copy_from_slice(&[0x2f, 0x35]);
        ram[0xfffa..].copy_from_slice(&[0x66, 0x7c, 0, 0, 0x78, 0x7c]);
        ram[0x7c66..0x7c83].copy_from_slice(&[
            0x48, 0xad, 13, 0xdd, 0x29, 1, 0xf0, 8, 0xa9, 0, 0x48, 0xad, 0x12, 0xd0, 0x48, 0x60,
            0x68, 0x40, 0x48, 0xad, 0x19, 0xd0, 0x29, 1, 0xf0, 0xf8, 0x8d, 0x19, 0xd0,
        ]);
        ram[0x1d..0x29].copy_from_slice(&[
            0xa9, 0x35, 0x85, 0x4b, 0x85, 0x29, 0x85, 0x8f, 0x85, 0, 0x68, 0x40,
        ]);
        ram[0x68..0x6a].copy_from_slice(&[0x55, 0xb4]);
        ram[0xb1d0] = 6;
        ram[0xb459] = 22;
        let mut d = [0; 128];
        for i in [26, 108, 111] {
            d[i] = 1;
        }
        assert_eq!(identify(&ram, &d), Some((Timing::RasterNmi, 22)));
        for i in [0x7c71, 0x20, 0xfffa, 0xfffe, 0xb1d0, 0xb45a] {
            ram[i] ^= 1;
            assert_eq!(identify(&ram, &d), None);
            ram[i] ^= 1;
        }
        d[108] = 0;
        assert_eq!(identify(&ram, &d), None);
    }

    #[test]
    fn compare_only_the_expected_one_shot_and_dispatcher() {
        let mut ram = vec![0; 65536];
        ram[..2].copy_from_slice(&[0x2f, 0x35]);
        ram[0x4fb..0x518].copy_from_slice(&[
            0xae, 6, 0xdc, 0xac, 7, 0xdc, 0xa9, 0x19, 0x8d, 0x0f, 0xdc, 0xa5, 0xaf, 0xf0, 3, 0xc6,
            0xaf, 0x60, 0x8a, 0x30, 3, 0x98, 0xf0, 0xf9, 0xa9, 0x0b, 0x8d, 0x11, 0xd0,
        ]);
        ram[0x411..0x415].copy_from_slice(&[0x30, 0x8d, 0x12, 0xd0]);
        ram[0x4d3..0x4d9].copy_from_slice(&[0xad, 0xcb, 4, 0x8d, 0x12, 0xd0]);
        let mut d = [0; 128];
        d[26] = 1;
        d[103..106].copy_from_slice(&[7, 0x4d, 8]);
        for (vector, line) in [
            (0x400u16, 252),
            (0x441, 48),
            (0x45d, 82),
            (0x493, 97),
            (0x4ae, 128),
        ] {
            ram[65534..].copy_from_slice(&vector.to_le_bytes());
            assert_eq!(identify(&ram, &d), Some((Timing::FrameCheck, line)));
        }
        ram[0x4cb] = 128;
        assert_eq!(identify(&ram, &d), Some((Timing::FrameCheck, 0)));
        d[105] = 9;
        assert_eq!(identify(&ram, &d), None);
        d[105] = 8;
        ram[0x503] ^= 1;
        assert_eq!(identify(&ram, &d), None);
    }
}
