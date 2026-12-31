//! Detect the active BASIC prompt from the KERNAL editor and screen RAM.
use super::UltimateClient;

const SCREEN: u16 = 0x0400;
const WIDTH: usize = 40;

impl UltimateClient {
    /// Check the KERNAL editor first. A previous READY. can stay on screen
    /// throughout a LOAD, even when it scrolls at the bottom of the display.
    pub fn basic_ready(&self) -> Result<bool, String> {
        let editor = self.freeze_read(0xc6, 17)?;
        let Some(row) = idle_row(&editor) else {
            return Ok(false);
        };
        // Only inspect the cursor line, prompt and possible BASIC error.
        let first = row.saturating_sub(3);
        let lines = self.freeze_read(SCREEN + (first * WIDTH) as u16, (row - first + 1) * WIDTH)?;
        prompt(&lines)
    }
}

fn idle_row(editor: &[u8]) -> Option<usize> {
    // $C6 queued keys, $CB current key, $CC cursor disabled, $D1/2
    // logical line address, $D3 column, $D6 physical cursor row.
    let row = usize::from(editor[16]);
    let address = u16::from_le_bytes([editor[11], editor[12]]);
    ((1..25).contains(&row)
        && editor[0] == 0
        && editor[5] == 64
        && editor[6] == 0
        && editor[13] == 0
        && address == SCREEN + (row * WIDTH) as u16)
        .then_some(row)
}

fn prompt(lines: &[u8]) -> Result<bool, String> {
    let mut rows = lines.rchunks_exact(WIDTH).map(|row| {
        // Strip reverse video (including the blinking input cursor) and
        // translate C64 screen codes for the BASIC messages.
        row.iter()
            .map(|b| match b & 0x7f {
                v @ 0..=31 => char::from(v + 64),
                v => char::from(v),
            })
            .collect::<String>()
    });
    if !rows.next().is_some_and(|line| line.trim_end().is_empty())
        || !rows.next().is_some_and(|line| line.trim_end() == "READY.")
    {
        return Ok(false);
    }
    // BASIC prints READY. after a failed LOAD too. Only the result just
    // above this prompt matters, never errors from an earlier command.
    if let Some(line) = rows.find(|line| !line.trim().is_empty()) {
        let result = line.trim();
        if (result.starts_with('?') && result.contains("ERROR"))
            || result == "BREAK"
            || result.starts_with("BREAK IN ")
        {
            return Err(format!(
                "BASIC reported {result}. Remaining keys were not sent."
            ));
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &[&str]) -> Vec<u8> {
        let mut screen = vec![b' '; WIDTH * text.len()];
        for (line, row) in text.iter().zip(screen.chunks_mut(WIDTH)) {
            for (b, dst) in line.bytes().zip(row) {
                *dst = if b.is_ascii_uppercase() { b - 64 } else { b };
            }
        }
        screen
    }

    #[test]
    fn requires_an_idle_editor_on_a_real_screen_row() {
        let mut e = [0; 17];
        e[5] = 64;
        e[16] = 24;
        e[11..13].copy_from_slice(&0x07c0u16.to_le_bytes());
        assert_eq!(idle_row(&e), Some(24));
        for i in [0, 5, 6, 11, 12, 13, 16] {
            let mut busy = e;
            busy[i] ^= 1;
            assert_eq!(idle_row(&busy), None, "editor offset {i}");
        }
    }

    #[test]
    fn ready_must_be_above_the_blank_cursor_line() {
        for lines in [
            ["READY.", "LOAD\"*\",8,1", "LOADING", ""],
            ["LOADING", "", "READY.", "R"],
            ["", "", "NOT READY.", ""],
        ] {
            assert!(!prompt(&rows(&lines)).unwrap());
        }
        let mut screen = rows(&["SEARCHING FOR *", "LOADING", "READY.", ""]);
        screen[3 * WIDTH] |= 128;
        assert!(prompt(&screen).unwrap());
        assert!(prompt(&rows(&["?OLD ERROR", "LOADING", "READY.", ""])).unwrap());
    }

    #[test]
    fn ready_after_a_basic_error_or_break_is_not_success() {
        for reason in [
            "?FILE NOT FOUND  ERROR",
            "?DEVICE NOT PRESENT ERROR",
            "?SYNTAX  ERROR",
            "BREAK IN 10",
        ] {
            let message = prompt(&rows(&[reason, "", "READY.", ""])).unwrap_err();
            assert!(message.contains(reason));
        }
    }
}
