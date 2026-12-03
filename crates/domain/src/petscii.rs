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
