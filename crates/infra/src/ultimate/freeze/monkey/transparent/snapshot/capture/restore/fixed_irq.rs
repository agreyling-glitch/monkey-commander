//! Fixed IRQ vectors whose dispatcher switches CPU mapping or raster line.
use super::super::super::interrupted_call::{HEAD_OVER_HEELS, PAPERBOY};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fixed {
    HeadOverHeels,
    Paperboy,
}

pub(super) fn identify(
    id: &str,
    ram: &[u8],
    irq: u16,
    raster: u16,
    cia1: Option<u16>,
    control: u8,
) -> Option<Fixed> {
    if ram.len() != 65536 || ram[0] != 0x2f || !matches!(control, 0 | 8) {
        return None;
    }
    match (id, ram[1], irq, raster, cia1) {
        // IRQ saves $01 and explicitly enables I/O. The keyboard scan
        // also enters from all-RAM mode and switches to $35.
        (HEAD_OVER_HEELS, 0x30 | 0x35, 0x95e0, 250, Some(0))
            if ram[0x95e0..0x95ef]
                == [
                    0x85, 0x31, 0x86, 0x32, 0x84, 0x33, 0xd8, 0xa5, 1, 0x85, 0x72, 0xa9, 0x35,
                    0x85, 1,
                ]
                && ram[0x9f3d..0x9f45] == [0xa9, 0x35, 0x85, 1, 0xad, 0x5b, 0x60, 0xd0] =>
        {
            Some(Fixed::HeadOverHeels)
        }
        // Timer A mask remains enabled, but startup stops the timer.
        // Check the raster table, dispatcher, IRQ acknowledgement and exit.
        (PAPERBOY, 0x35, 0x3b61, _, Some(1))
            if ram[0x300c..0x3019]
                == [
                    0xad, 0x0e, 0xdc, 0x29, 0xfe, 0x8d, 0x0e, 0xdc, 0xa9, 1, 0x8d, 0x1a, 0xd0,
                ]
                && ram[0x3b52..0x3b69]
                    == [
                        0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, 0x0d, 0xdc, 0xa4, 0x1b, 0xa6, 0x1a, 0xa5,
                        0x19, 0x40, 0x85, 0x19, 0x86, 0x1a, 0x84, 0x1b, 0xd8, 0x4c,
                    ]
                && paperboy_phase(ram, raster) =>
        {
            Some(Fixed::Paperboy)
        }
        _ => None,
    }
}

// $3B61 is the fixed vector. Its JMP operand is rewritten at each split.
// Require the routine scheduling the next split and its exact destination.
fn paperboy_phase(ram: &[u8], raster: u16) -> bool {
    let next = u16::from_le_bytes([ram[0x3b69], ram[0x3b6a]]);
    if next == 0x09ab {
        return matches!(raster, 0 | 85 | 160)
            && ram[0x9f6] < 3
            && ram[0x9f7..0x9fa] == [0, 85, 160]
            && ram[0x9cd..0x9d3] == [0xbd, 0xf7, 9, 0x8d, 0x12, 0xd0];
    }
    // Gameplay alternates the score panel and street. The two middle
    // phases can also take a sprite multiplexing path via $3B88.
    let schedules = |at: usize, dest: u16| {
        let [lo, hi] = dest.to_le_bytes();
        ram[at..at + 10] == [0xa9, lo, 0x8d, 0x69, 0x3b, 0xa9, hi, 0x8d, 0x6a, 0x3b]
    };
    let line = |at: usize, n: u8| ram[at..at + 5] == [0xa9, n, 0x8d, 0x12, 0xd0];
    line(0x3a00, 28)
        && schedules(0x3a82, 0x3a8f)
        && line(0x3b1b, 56)
        && schedules(0x3b20, 0x3900)
        && line(0x396b, 234)
        && schedules(0x3970, 0x397d)
        && line(0x3989, 248)
        && schedules(0x3993, 0x39f1)
        && (matches!(
            (next, raster),
            (0x3a8f, 28) | (0x3900, 56) | (0x397d, 234) | (0x39f1, 248)
        ) || (next == 0x3b88
            && (60..=229).contains(&raster)
            && u16::from(ram[0x35eb]) == raster
            && schedules(0x3943, 0x3b88)
            && ram[0x394d..0x3956] == [0xad, 0xeb, 0x35, 0x8d, 0x12, 0xd0, 0x4c, 0x52, 0x3b]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_timer_needs_verified_dispatcher() {
        let mut ram = vec![0; 65536];
        ram[..2].copy_from_slice(&[0x2f, 0x35]);
        ram[0x300c..0x3019].copy_from_slice(&[
            0xad, 0x0e, 0xdc, 0x29, 0xfe, 0x8d, 0x0e, 0xdc, 0xa9, 1, 0x8d, 0x1a, 0xd0,
        ]);
        ram[0x3b52..0x3b6b].copy_from_slice(&[
            0xa9, 1, 0x8d, 0x19, 0xd0, 0xad, 0x0d, 0xdc, 0xa4, 0x1b, 0xa6, 0x1a, 0xa5, 0x19, 0x40,
            0x85, 0x19, 0x86, 0x1a, 0x84, 0x1b, 0xd8, 0x4c, 0xab, 9,
        ]);
        ram[0x9f7..0x9fa].copy_from_slice(&[0, 85, 160]);
        ram[0x9cd..0x9d3].copy_from_slice(&[0xbd, 0xf7, 9, 0x8d, 0x12, 0xd0]);
        for line in [0, 85, 160] {
            assert_eq!(
                identify(PAPERBOY, &ram, 0x3b61, line, Some(1), 0),
                Some(Fixed::Paperboy)
            );
        }
        assert_eq!(identify(PAPERBOY, &ram, 0x3b61, 0, Some(1), 1), None);
        assert_eq!(identify(PAPERBOY, &ram, 0x3b61, 3, Some(1), 0), None);
        assert_eq!(identify(PAPERBOY, &ram, 0x3b61, 0, None, 0), None);
        for i in [0x300c, 0x3b52, 0x9cd, 0x9f8] {
            ram[i] ^= 1;
            assert_eq!(identify(PAPERBOY, &ram, 0x3b61, 0, Some(1), 0), None);
            ram[i] ^= 1;
        }
    }

    #[test]
    fn gameplay_requires_a_matching_raster_and_jump() {
        let mut ram = vec![0; 65536];
        for (store, jump, line, dest) in [
            (0x3a00, 0x3a82, 28, 0x3a8fu16),
            (0x3b1b, 0x3b20, 56, 0x3900),
            (0x396b, 0x3970, 234, 0x397d),
            (0x3989, 0x3993, 248, 0x39f1),
        ] {
            let [lo, hi] = dest.to_le_bytes();
            ram[store..store + 5].copy_from_slice(&[0xa9, line, 0x8d, 0x12, 0xd0]);
            ram[jump..jump + 10]
                .copy_from_slice(&[0xa9, lo, 0x8d, 0x69, 0x3b, 0xa9, hi, 0x8d, 0x6a, 0x3b]);
        }
        ram[0x3943..0x3956].copy_from_slice(&[
            0xa9, 0x88, 0x8d, 0x69, 0x3b, 0xa9, 0x3b, 0x8d, 0x6a, 0x3b, 0xad, 0xeb, 0x35, 0x8d,
            0x12, 0xd0, 0x4c, 0x52, 0x3b,
        ]);
        ram[0x35eb] = 191;
        for (next, line) in [
            (0x3a8fu16, 28),
            (0x3900, 56),
            (0x397d, 234),
            (0x39f1, 248),
            (0x3b88, 191),
        ] {
            ram[0x3b69..0x3b6b].copy_from_slice(&next.to_le_bytes());
            assert!(paperboy_phase(&ram, line));
            assert!(!paperboy_phase(&ram, line + 1));
            ram[0x3a84] ^= 1;
            assert!(!paperboy_phase(&ram, line));
            ram[0x3a84] ^= 1;
        }
    }

    #[test]
    fn keyboard_mapping_needs_both_routines() {
        let mut ram = vec![0; 65536];
        ram[0] = 0x2f;
        ram[0x95e0..0x95ef].copy_from_slice(&[
            0x85, 0x31, 0x86, 0x32, 0x84, 0x33, 0xd8, 0xa5, 1, 0x85, 0x72, 0xa9, 0x35, 0x85, 1,
        ]);
        ram[0x9f3d..0x9f45].copy_from_slice(&[0xa9, 0x35, 0x85, 1, 0xad, 0x5b, 0x60, 0xd0]);
        for port in [0x30, 0x35] {
            ram[1] = port;
            assert_eq!(
                identify(HEAD_OVER_HEELS, &ram, 0x95e0, 250, Some(0), 0),
                Some(Fixed::HeadOverHeels)
            );
        }
        assert_eq!(identify("other", &ram, 0x95e0, 250, Some(0), 0), None);
        ram[0x9f3d] ^= 1;
        assert_eq!(
            identify(HEAD_OVER_HEELS, &ram, 0x95e0, 250, Some(0), 0),
            None
        );
    }
}
