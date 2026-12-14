//! Firmware menu snapshot. The grid contains literal ASCII and firmware line
//! graphics, not the screen codes from C64 RAM.
use super::{
    UltimateClient,
    keyboard::{self, KeyEvent},
};
use std::time::Duration;

pub const COLS: usize = 40;
pub const ROWS: usize = 25;
const N: usize = COLS * ROWS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen([u8; N * 2]);

impl Screen {
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        bytes.try_into().map(Self).map_err(|_| {
            format!(
                "Expected a 2000-byte Ultimate menu, received {} bytes.",
                bytes.len()
            )
        })
    }

    pub fn cell(&self, x: usize, y: usize) -> (char, usize, usize) {
        let i = y * COLS + x;
        let byte = self.0[i];
        let attr = self.0[N + i] as usize;
        let ch = match byte & 127 {
            b @ 32..=126 => b as char,
            b => " ┌─┐│└┘╭┬╮├▇┤┴╰╯αβ▀◆"
                .chars()
                .nth(b as usize)
                .unwrap_or('�'),
        };
        let (fg, bg) = (attr & 15, attr >> 4);
        if byte & 128 != 0 {
            (ch, bg, fg)
        } else {
            (ch, fg, bg)
        }
    }

    pub fn row(&self, y: usize) -> String {
        (0..COLS).map(|x| self.cell(x, y).0).collect()
    }

    pub fn text(&self) -> String {
        (0..ROWS)
            .map(|y| self.row(y).trim_end().to_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    // Some displays mark a selection by background, others by inverse
    // video or a foreground band. Reject ambiguous bands and borders.
    pub fn selection(&self) -> Option<usize> {
        let mut scores = [[0usize; ROWS]; 3];
        for y in 2..ROWS - 1 {
            let mut fg = [0usize; 16];
            let mut bg = [0usize; 16];
            for i in y * COLS + 1..(y + 1) * COLS - 1 {
                let color = self.0[N + i] as usize;
                if color >> 4 != 0 {
                    bg[color >> 4] += 1;
                } else if color & 15 != 15 {
                    fg[color & 15] += 1;
                }
                scores[1][y] += usize::from(self.0[i] & 128 != 0);
            }
            scores[0][y] = *bg.iter().max().unwrap();
            scores[2][y] = *fg.iter().max().unwrap();
        }
        for band in scores {
            let mut rows = (2..ROWS - 1).filter(|&y| band[y] >= 12);
            if let Some(y) = rows.next()
                && rows.next().is_none()
            {
                return Some(y);
            }
        }
        None
    }
}

impl UltimateClient {
    pub fn menu_screen(&self) -> Result<Option<Screen>, String> {
        let mut response = self
            .headers(self.agent.get(format!("{}/machine:menu_screen", self.base)))
            .config()
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        match response.status().as_u16() {
            404 => Ok(None),
            200 => {
                let bytes = response
                    .body_mut()
                    .with_config()
                    .limit((2 * N + 1) as u64)
                    .read_to_vec()
                    .map_err(|e| e.to_string())?;
                Screen::decode(&bytes).map(Some)
            }
            code => Err(format!("Cannot read the Ultimate menu (HTTP {code}).")),
        }
    }

    pub fn menu_tap(&self, keys: Vec<&'static str>) -> Result<(), String> {
        let tap = KeyEvent::Tap(keys);
        if !tap.valid() {
            return Err("Unsupported menu key.".into());
        }
        keyboard::post(self, &[tap]).map_err(|e| e.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_decodes_text_colour_reverse_video_and_ambiguous_rows() {
        let mut raw = [b' '; 2 * N];
        raw[N..].fill(15);
        raw[0] = 1;
        raw[1] = b'A' | 128;
        raw[N + 1] = 0x36;
        raw[3 * COLS..4 * COLS].fill(0xa0);
        let s = Screen::decode(&raw).unwrap();
        assert_eq!(s.cell(1, 0), ('A', 3, 6));
        assert!(s.text().starts_with("┌A\n"));
        assert_eq!(s.selection(), Some(3));
        raw[4 * COLS..5 * COLS].fill(0xa0);
        assert_eq!(Screen::decode(&raw).unwrap().selection(), None);
        raw[N + 5 * COLS..N + 6 * COLS].fill(0x12);
        assert_eq!(Screen::decode(&raw).unwrap().selection(), Some(5));
        assert!(Screen::decode(&raw[..N]).is_err());
    }
}
