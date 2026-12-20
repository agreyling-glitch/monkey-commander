use monkey_commander_domain::tr;
use monkey_commander_infra::ultimate::video::{PALETTE, Palette};
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ColourPalette {
    #[default]
    Default,
    Pepto,
    Colodore,
    Vice,
    Grayscale,
    Custom,
}

impl ColourPalette {
    pub const ALL: [Self; 6] = [
        Self::Default,
        Self::Pepto,
        Self::Colodore,
        Self::Vice,
        Self::Grayscale,
        Self::Custom,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Pepto => "pepto",
            Self::Colodore => "colodore",
            Self::Vice => "vice",
            Self::Grayscale => "grayscale",
            Self::Custom => "custom",
        }
    }
}

impl super::LivePicture {
    pub fn colours(self) -> Palette {
        use ColourPalette::*;
        // VIC-II RGB values from VICE data/C64/{pepto-pal,colodore,vice}.vpl
        let rgb: [u32; 16] = match self.palette {
            Default => return PALETTE,
            Custom => return self.custom_palette.unwrap_or(PALETTE),
            Grayscale => {
                return PALETTE.map(|[r, g, b]| {
                    let y = (299 * r as u32 + 587 * g as u32 + 114 * b as u32 + 500) / 1000;
                    [y as u8; 3]
                });
            }
            Pepto => [
                0x000000, 0xffffff, 0x68372b, 0x70a4b2, 0x6f3d86, 0x588d43, 0x352879, 0xb8c76f,
                0x6f4f25, 0x433900, 0x9a6759, 0x444444, 0x6c6c6c, 0x9ad284, 0x6c5eb5, 0x959595,
            ],
            Colodore => [
                0x000000, 0xffffff, 0x96282e, 0x5bd6ce, 0x9f2dad, 0x41b936, 0x2724c4, 0xeff347,
                0x9f4815, 0x5e3500, 0xda5f66, 0x474747, 0x787878, 0x91ff84, 0x6864ff, 0xaeaeae,
            ],
            Vice => [
                0x000000, 0xfdfefc, 0xbe1a24, 0x30e6c6, 0xb41ae2, 0x1fd21e, 0x211bae, 0xdff60a,
                0xb84104, 0x6a3304, 0xfe4a57, 0x424540, 0x70746f, 0x59fe59, 0x5f53fe, 0xa4a7a2,
            ],
        };
        rgb.map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8])
    }
}

pub fn load(path: &Path) -> Result<Palette, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(65537).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() <= 65536
        && let Some(rgb) = parse(&String::from_utf8_lossy(&bytes))
    {
        return Ok(rgb);
    }
    Err(tr!(
        "Нужна палитра VICE с 16 цветами RGB.",
        "Expected a VICE palette with 16 RGB colours."
    )
    .into())
}

fn parse(text: &str) -> Option<Palette> {
    let mut rows = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|line| line.split('#').next().unwrap().trim())
        .filter(|line| !line.is_empty());
    let mut rgb = [[0; 3]; 16];
    for colour in &mut rgb {
        let mut fields = rows.next()?.split_whitespace();
        let byte = |s: &str| {
            (s.len() <= 2 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| u8::from_str_radix(s, 16).ok())
                .flatten()
        };
        for component in colour {
            *component = byte(fields.next()?)?;
        }
        // Older VPL files include a fourth (dither) column.
        if let Some(dither) = fields.next() {
            byte(dither)?;
        }
        if fields.next().is_some() {
            return None;
        }
    }
    rows.next().is_none().then_some(rgb)
}

pub(super) fn decode(hex: &str) -> Option<Palette> {
    if hex.len() != 96 || !hex.is_ascii() {
        return None;
    }
    let mut rgb = [[0; 3]; 16];
    for (i, component) in rgb.iter_mut().flatten().enumerate() {
        *component = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(rgb)
}

#[test]
fn imports_vpl_and_rejects_invalid_rows() {
    let rows = "01 aB FF 0 # legacy\r\n".repeat(16);
    assert_eq!(
        parse(&format!("# VICE\n\n{rows}")),
        Some([[1, 171, 255]; 16])
    );
    assert_eq!(parse(&"ff 00 01\n".repeat(16)), Some([[255, 0, 1]; 16]));
    assert!(parse(&rows.repeat(2)).is_none());
    assert!(parse(&rows.replacen("FF", "100", 1)).is_none());
    assert!(parse("00 00 00").is_none());
}
