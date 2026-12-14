//! Original bitmap lettering for the firmware's ASCII and border glyphs.
//! The device provides character codes and colours, not its character ROM.
use super::*;

// Seven five-bit scanlines, top to bottom. Expand into an 8x8 cell with
// a wider centre column, preserving gaps between adjacent strokes.
fn glyph(c: char) -> [u8; 8] {
    let bits: u64 = match c {
        ' ' => 0,
        '!' => 0x04040404040004,
        '"' => 0x0a0a0a00000000,
        '#' => 0x0a1f0a0a1f0a00,
        '$' => 0x040f140e051e04,
        '%' => 0x19190204081313,
        '&' => 0x0c12140815120d,
        '\'' => 0x04040800000000,
        '(' => 0x02040808080402,
        ')' => 0x08040202020408,
        '*' => 0x00150e1f0e1500,
        '+' => 0x0004041f040400,
        ',' => 0x00000000040408,
        '-' => 0x0000001f000000,
        '.' => 0x00000000000c0c,
        '/' => 0x01010204081010,
        '0' => 0x0e11131519110e,
        '1' => 0x040c040404040e,
        '2' => 0x0e11010204081f,
        '3' => 0x1e01010e01011e,
        '4' => 0x02060a121f0202,
        '5' => 0x1f10101e01011e,
        '6' => 0x0e10101e11110e,
        '7' => 0x1f010204080808,
        '8' => 0x0e11110e11110e,
        '9' => 0x0e11110f01010e,
        ':' => 0x000c0c000c0c00,
        ';' => 0x000c0c00040408,
        '<' => 0x02040810080402,
        '=' => 0x00001f001f0000,
        '>' => 0x08040201020408,
        '?' => 0x0e110102040004,
        '@' => 0x0e11171517100e,
        'A' => 0x0e11111f111111,
        'B' => 0x1e11111e11111e,
        'C' => 0x0e11101010110e,
        'D' => 0x1e11111111111e,
        'E' => 0x1f10101e10101f,
        'F' => 0x1f10101e101010,
        'G' => 0x0e11101711110e,
        'H' => 0x1111111f111111,
        'I' => 0x0e04040404040e,
        'J' => 0x0702020202120c,
        'K' => 0x11121418141211,
        'L' => 0x1010101010101f,
        'M' => 0x111b1515111111,
        'N' => 0x11191915131311,
        'O' => 0x0e11111111110e,
        'P' => 0x1e11111e101010,
        'Q' => 0x0e11111115120d,
        'R' => 0x1e11111e141211,
        'S' => 0x0f10100e01011e,
        'T' => 0x1f040404040404,
        'U' => 0x1111111111110e,
        'V' => 0x11111111110a04,
        'W' => 0x1111111515150a,
        'X' => 0x11110a040a1111,
        'Y' => 0x11110a04040404,
        'Z' => 0x1f01020408101f,
        '[' => 0x0e08080808080e,
        '\\' => 0x10100804020101,
        ']' => 0x0e02020202020e,
        '^' => 0x040a1100000000,
        '_' => 0x0000000000001f,
        '`' => 0x08040200000000,
        'a' => 0x00000e010f110f,
        'b' => 0x10101e1111111e,
        'c' => 0x00000f1010100f,
        'd' => 0x01010f1111110f,
        'e' => 0x00000e111f100e,
        'f' => 0x0609081e080808,
        'g' => 0x000f11110f010e,
        'h' => 0x10101e11111111,
        'i' => 0x04000c0404040e,
        'j' => 0x0200060202120c,
        'k' => 0x10101214181412,
        'l' => 0x0c04040404040e,
        'm' => 0x00001a15151511,
        'n' => 0x00001e11111111,
        'o' => 0x00000e1111110e,
        'p' => 0x001e11111e1010,
        'q' => 0x000f11110f0101,
        'r' => 0x00001619101010,
        's' => 0x00000f100e011e,
        't' => 0x08081e08080906,
        'u' => 0x0000111111110f,
        'v' => 0x00001111110a04,
        'w' => 0x0000111115150a,
        'x' => 0x0000110a040a11,
        'y' => 0x001111110f010e,
        'z' => 0x00001f0204081f,
        '{' => 0x03040408040403,
        '|' => 0x04040404040404,
        '}' => 0x18040402040418,
        '~' => 0x00000815020000,
        'α' => 0x00000d1212120d,
        'β' => 0x0c12121c12121c,
        '◆' => 0x00040e1f0e0400,
        '▇' => return [0, 255, 255, 255, 255, 255, 255, 255],
        '▀' => return [255, 255, 255, 255, 0, 0, 0, 0],
        _ => 0x1f110a040a111f,
    };
    let mut result = [0; 8];
    for (y, row) in result.iter_mut().take(7).enumerate() {
        let mask = (bits >> (8 * (6 - y))) as u8;
        *row = ((mask & 0b11100) << 2) | ((mask & 0b00111) << 1);
    }
    result
}

pub(super) fn image(screen: &Screen) -> egui::ColorImage {
    let palette = PALETTE.map(|[r, g, b]| Color32::from_rgb(r, g, b));
    let mut image = egui::ColorImage::filled([COLS * 8, ROWS * 8], Color32::BLACK);
    for y in 0..ROWS {
        for x in 0..COLS {
            let (c, fg, bg) = screen.cell(x, y);
            let bitmap = glyph(c);
            let border = border_edges(c);
            for (dy, mask) in bitmap.into_iter().enumerate() {
                for dx in 0..8 {
                    let ink = if let Some(edges) = border {
                        (dy == 3
                            && (if dx <= 3 {
                                edges & 8 != 0
                            } else {
                                edges & 2 != 0
                            }))
                            || ((dx == 3 || dx == 4)
                                && (if dy <= 3 {
                                    edges & 1 != 0
                                } else {
                                    edges & 4 != 0
                                }))
                            || (dy == 3 && (dx == 3 || dx == 4))
                    } else {
                        mask & (128 >> dx) != 0
                    };
                    image[(x * 8 + dx, y * 8 + dy)] = palette[if ink { fg } else { bg }];
                }
            }
        }
    }
    image
}
