//! Restrict pointer actions to the foreground firmware window. Parent
//! selections stay painted even while all input goes to a child menu.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub row: usize,
    pub start: usize,
    pub end: usize,
}
impl Span {
    pub fn contains(self, x: usize, y: usize) -> bool {
        y == self.row && (self.start..self.end).contains(&x)
    }
    pub(super) fn text(self, s: &Screen) -> String {
        (self.start..self.end)
            .map(|x| s.cell(x, self.row).0)
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
}

impl Frame {
    fn line(self, row: usize) -> Span {
        Span {
            row,
            start: self.left + 1,
            end: self.right,
        }
    }
    fn find(s: &Screen) -> Option<Self> {
        let ch = |x, y| s.cell(x, y).0;
        // The attachment point to a parent item can replace the left corner
        // or one cell of the left wall. Use the intact right edge as anchor.
        let mut frames = Vec::new();
        for top in 0..ROWS - 2 {
            for right in 3..COLS {
                if !matches!(ch(right, top), '┐' | '╮') {
                    continue;
                }
                let mut bottom = top + 1;
                while bottom < ROWS && ch(right, bottom) == '│' {
                    bottom += 1;
                }
                if bottom >= ROWS || bottom <= top + 1 || !matches!(ch(right, bottom), '┘' | '╯')
                {
                    continue;
                }
                for left in (0..right - 2).rev() {
                    if left == 0 && right == COLS - 1 {
                        continue;
                    }
                    if !matches!(ch(left, top), '┌' | '╭' | '─' | '┬')
                        || !matches!(ch(left, bottom), '└' | '╰' | '─' | '┐')
                    {
                        continue;
                    }
                    if !matches!(ch(left, top), '┌' | '╭') && !matches!(ch(left, bottom), '└' | '╰')
                    {
                        continue;
                    }
                    if (left + 1..right).all(|x| ch(x, top) == '─' && ch(x, bottom) == '─')
                        && (top + 1..bottom)
                            .all(|y| matches!(ch(left, y), '│' | '┬' | '┐' | '─' | '├' | '┤'))
                    {
                        frames.push(Self {
                            left,
                            right,
                            top,
                            bottom,
                        });
                        break;
                    }
                }
            }
        }
        frames
            .into_iter()
            .min_by_key(|f| (f.right - f.left) * (f.bottom - f.top))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub span: Span,
    frame: Option<Frame>,
    horizontal: bool,
    // Include the question and options, without colour/reverse attributes.
    expected: String,
}

pub(super) struct Navigation {
    frame: Option<Frame>,
    pub horizontal: bool,
    pub selected: Option<Span>,
    pub(super) items: Vec<Span>,
}

impl Navigation {
    pub fn read(s: &Screen) -> Self {
        let Some(f) = Frame::find(s) else {
            let line = |row| Span {
                row,
                start: 0,
                end: COLS,
            };
            return Self {
                frame: None,
                horizontal: false,
                selected: s.selection().map(line),
                items: (2..ROWS - 1)
                    .map(line)
                    .filter(|span| span.text(s).chars().any(|c| c.is_ascii_graphic()))
                    .collect(),
            };
        };
        let last = f.bottom - 1;
        // Firmware message boxes put a blank line above their last row
        // and print padded buttons side by side, e.g. " Yes  No ".
        let horizontal = last >= f.top + 3 && f.line(last - 1).text(s).trim().is_empty();
        let mut items = Vec::new();
        if horizontal {
            let mut x = f.left + 1;
            while x < f.right {
                if s.cell(x, last).0 == ' ' {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < f.right
                    && !(s.cell(x, last).0 == ' '
                        && (x + 1 == f.right || s.cell(x + 1, last).0 == ' '))
                {
                    x += 1;
                }
                items.push(Span {
                    row: last,
                    start: start.saturating_sub(1).max(f.left + 1),
                    end: (x + 1).min(f.right),
                });
            }
        } else {
            items.extend(
                (f.top + 1..f.bottom)
                    .map(|y| f.line(y))
                    .filter(|span| !span.text(s).trim().is_empty()),
            );
        }
        let mut marked = items.iter().copied().filter(|span| {
            let count = (span.start..span.end)
                .filter(|&x| s.cell(x, span.row).2 != 0)
                .count();
            count * 2 > span.end - span.start
        });
        let selected = marked.next().filter(|_| marked.next().is_none());
        Self {
            frame: Some(f),
            horizontal,
            selected,
            items,
        }
    }

    pub fn hit(&self, x: usize, y: usize) -> Option<Span> {
        self.items.iter().copied().find(|span| span.contains(x, y))
    }

    pub fn target(&self, s: &Screen, span: Span) -> Target {
        let expected = match self.frame {
            Some(f) => (f.top + 1..f.bottom)
                .map(|y| f.line(y).text(s))
                .collect::<Vec<_>>()
                .join("\n"),
            None => span.text(s),
        };
        Target {
            span,
            frame: self.frame,
            horizontal: self.horizontal,
            expected,
        }
    }
}

impl Target {
    pub fn position(&self, s: &Screen) -> Result<(usize, usize), String> {
        let nav = Navigation::read(s);
        if nav.hit(self.span.start, self.span.row) != Some(self.span)
            || nav.target(s, self.span) != *self
        {
            return Err("Menu changed. Select the item again.".into());
        }
        let current = nav
            .selected
            .ok_or("Use the arrow keys here. The selection is unclear.")?;
        let axis = |span: Span| {
            if self.horizontal {
                span.start
            } else {
                span.row
            }
        };
        Ok((axis(current), axis(self.span)))
    }
    pub fn direction(&self, forward: bool) -> Vec<&'static str> {
        let key = if self.horizontal {
            "cursor_left_right"
        } else {
            "cursor_up_down"
        };
        if forward {
            vec![key]
        } else {
            vec!["left_shift", key]
        }
    }
}
