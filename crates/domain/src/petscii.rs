/// The power-on C64 uppercase/graphics character set. Control bytes have no printable glyph.
pub fn petscii_char(byte: u8) -> Option<char> {
    // PETSCII-to-Unicode mappings: https://www.pagetable.com/c64ref/charset/
    const GRAPHICS: [char; 32] = [
        '─', '♠', '🭲', '🭸', '🭷', '🭶', '🭺', '🭱', '🭴', '╮', '╰', '╯', '🭼', '╲', '╱', '🭽', '🭾', '•',
        '🭻', '♥', '🭰', '╭', '╳', '○', '♣', '🭵', '♦', '┼', '🮌', '│', 'π', '◥',
    ];
    const BLOCKS: [char; 32] = [
        ' ', '▌', '▄', '▔', '▁', '▏', '▒', '▕', '🮏', '◤', '🮇', '├', '▗', '└', '┐', '▂', '┌', '┴',
        '┬', '┤', '▎', '▍', '🮈', '🮂', '🮃', '▃', '🭿', '▖', '▝', '┘', '▘', '▚',
    ];
    Some(match byte {
        0x5c => '£',
        0x5e => '↑',
        0x5f => '←',
        0x20..=0x5d => char::from(byte),
        0x60..=0x7f | 0xc0..=0xdf => GRAPHICS[usize::from(byte & 0x1f)],
        0xa0..=0xbf | 0xe0..=0xfe => BLOCKS[usize::from(byte & 0x1f)],
        0xff => 'π',
        _ => return None,
    })
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum CharacterSet {
    #[default]
    UpperGraphics,
    LowerUpper,
}

impl CharacterSet {
    pub fn decode(self, byte: u8) -> Option<char> {
        if self == Self::LowerUpper {
            match byte {
                0x41..=0x5a => return Some(char::from(byte.to_ascii_lowercase())),
                0x61..=0x7a | 0xc1..=0xda => return Some(char::from(b'A' + (byte & 31) - 1)),
                0x7e | 0xde | 0xff => return Some('🮖'),
                0x7f | 0xdf => return Some('🮘'),
                0xa9 | 0xe9 => return Some('🮙'),
                0xba | 0xfa => return Some('✓'),
                _ => {}
            }
        }
        petscii_char(byte)
    }
}
