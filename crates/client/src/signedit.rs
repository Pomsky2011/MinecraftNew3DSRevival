//! Editing a sign's text on the bottom screen (DESIGN.md §13, 2026-12-02): the side being edited
//! drawn as a board, and a QWERTY keyboard under it, worked by the stylus or by the buttons (the
//! D-pad moves a highlight over the keys, A presses it, B deletes, Y goes to the next line, START
//! finishes). As in the game's sign screen, a line takes no character that would make it wider than
//! the sign's line width, and the text is written when the screen closes.

use lcer_assets::font::Font;
use lcer_core::sign::Sign;

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A character, and the one it is with Shift.
    Char(char, char),
    Shift,
    Space,
    NextLine,
    Delete,
    Done,
}

impl Key {
    pub fn label(self, shift: bool) -> String {
        match self {
            Key::Char(c, s) => (if shift { s } else { c }).to_string(),
            Key::Shift => "Shift".into(),
            Key::Space => "Space".into(),
            Key::NextLine => "Line".into(),
            Key::Delete => "Del".into(),
            Key::Done => "Done".into(),
        }
    }
}

/// The keyboard's rows: each key and how many of the row's 12 units it is wide.
fn rows() -> [Vec<(Key, u8)>; 5] {
    let chars = |plain: &str, shifted: &str| -> Vec<(Key, u8)> {
        plain
            .chars()
            .zip(shifted.chars())
            .map(|(c, s)| (Key::Char(c, s), 1))
            .collect()
    };
    [
        chars("1234567890-=", "!@#$%^&*()_+"),
        chars("qwertyuiop[]", "QWERTYUIOP{}"),
        chars("asdfghjkl;'#", "ASDFGHJKL:\"~"),
        chars("zxcvbnm,./\\`", "ZXCVBNM<>?|`"),
        vec![
            (Key::Shift, 2),
            (Key::Space, 4),
            (Key::NextLine, 2),
            (Key::Delete, 2),
            (Key::Done, 2),
        ],
    ]
}

/// Where the keyboard starts on the bottom screen, and its keys' unit, height and gap.
pub const KEYS_Y: f32 = 108.0;
const UNIT: f32 = 26.0;
const KEY_H: f32 = 24.0;
const ROW_PITCH: f32 = 26.0;
const LEFT: f32 = 4.0;

/// Every key with its rectangle (x, y, w, h) on the bottom screen, by row.
pub fn layout() -> Vec<Vec<(Key, [f32; 4])>> {
    rows()
        .iter()
        .enumerate()
        .map(|(r, row)| {
            let mut x = LEFT;
            row.iter()
                .map(|&(key, units)| {
                    let w = f32::from(units) * UNIT;
                    let rect = [x + 1.0, KEYS_Y + r as f32 * ROW_PITCH, w - 2.0, KEY_H];
                    x += w;
                    (key, rect)
                })
                .collect()
        })
        .collect()
}

/// The key (row, column) under (`x`, `y`).
pub fn key_at(x: f32, y: f32) -> Option<(usize, usize)> {
    layout().iter().enumerate().find_map(|(r, row)| {
        row.iter()
            .position(|(_, [kx, ky, kw, kh])| x >= *kx && x < kx + kw && y >= *ky && y < ky + kh)
            .map(|c| (r, c))
    })
}

/// The board the text is shown on: its rectangle, and each line's top, at a text scale of 2.
pub const SCALE: f32 = 2.0;
pub fn board(max_width: f32, line_height: f32) -> [f32; 4] {
    let w = max_width * SCALE + 12.0;
    let h = line_height * 4.0 * SCALE + 10.0;
    [((320.0 - w) / 2.0).round(), 6.0, w, h]
}

pub fn line_top(board: [f32; 4], line_height: f32, line: usize) -> f32 {
    board[1] + 5.0 + line as f32 * line_height * SCALE
}

/// The line of the board under `y`, if any.
pub fn line_at(board: [f32; 4], line_height: f32, x: f32, y: f32) -> Option<usize> {
    let [bx, by, bw, bh] = board;
    if x < bx || x >= bx + bw || y < by || y >= by + bh {
        return None;
    }
    let line = ((y - by - 5.0) / (line_height * SCALE)).floor();
    (0.0..4.0).contains(&line).then_some(line as usize)
}

/// A sign being edited.
#[derive(Clone, Debug, PartialEq)]
pub struct SignEdit {
    pub pos: (i32, i32, i32),
    pub front: bool,
    /// The whole sign; only the side being edited changes.
    pub sign: Sign,
    pub line: usize,
    /// The highlighted key (row, column).
    pub key: (usize, usize),
    pub shift: bool,
    /// The sign's text box, in text pixels.
    pub max_width: f32,
    pub line_height: f32,
    /// A hanging sign (its block entity is `minecraft:hanging_sign`).
    pub hanging: bool,
}

impl SignEdit {
    pub fn new(
        pos: (i32, i32, i32),
        front: bool,
        sign: Sign,
        sign_box: [u16; 2],
        hanging: bool,
    ) -> Self {
        SignEdit {
            pos,
            front,
            sign,
            line: 0,
            key: (1, 0),
            shift: false,
            max_width: f32::from(sign_box[0]),
            line_height: f32::from(sign_box[1]),
            hanging,
        }
    }

    pub fn lines(&self) -> &[String; 4] {
        if self.front {
            &self.sign.front.lines
        } else {
            &self.sign.back.lines
        }
    }

    fn lines_mut(&mut self) -> &mut [String; 4] {
        if self.front {
            &mut self.sign.front.lines
        } else {
            &mut self.sign.back.lines
        }
    }

    /// Adds `c` to the line, if the font has it and the line stays within the sign's width.
    pub fn type_char(&mut self, font: &Font, c: char) {
        if font.get(c).is_none() {
            return;
        }
        let max = self.max_width;
        let line = self.line;
        let text = &mut self.lines_mut()[line];
        text.push(c);
        if font.width(text) > max {
            text.pop();
        }
    }

    pub fn delete(&mut self) {
        let line = self.line;
        self.lines_mut()[line].pop();
    }

    pub fn next_line(&mut self) {
        self.line = (self.line + 1) % 4;
    }

    /// Presses a key; true when it closes the screen.
    pub fn press(&mut self, font: &Font, key: Key) -> bool {
        match key {
            Key::Char(c, s) => {
                self.type_char(font, if self.shift { s } else { c });
                self.shift = false;
            }
            Key::Shift => self.shift = !self.shift,
            Key::Space => self.type_char(font, ' '),
            Key::NextLine => self.next_line(),
            Key::Delete => self.delete(),
            Key::Done => return true,
        }
        false
    }

    /// The highlighted key.
    pub fn highlighted(&self) -> Key {
        let keys = layout();
        keys[self.key.0][self.key.1].0
    }

    /// Moves the highlight a key over (`dx`) or a row up or down (`dy`), to the key under the
    /// middle of the one it leaves.
    pub fn move_highlight(&mut self, dx: i32, dy: i32) {
        let keys = layout();
        let (r, c) = self.key;
        if dx != 0 {
            let n = keys[r].len() as i32;
            self.key.1 = (c as i32 + dx).rem_euclid(n) as usize;
        }
        if dy != 0 {
            let [x, _, w, _] = keys[r][c].1;
            let middle = x + w / 2.0;
            let row = (r as i32 + dy).rem_euclid(keys.len() as i32) as usize;
            let col = keys[row]
                .iter()
                .position(|(_, [kx, _, kw, _])| middle >= *kx - 1.0 && middle < kx + kw + 1.0)
                .unwrap_or(keys[row].len() - 1);
            self.key = (row, col);
        }
    }

    /// The lines as the system keyboard edits them: one text, a line each.
    pub fn joined(&self) -> String {
        let lines = self.lines();
        let mut text = lines.join("\n");
        while text.ends_with('\n') {
            text.pop();
        }
        text
    }

    /// Takes back the system keyboard's text: a line each, the rest of a line past the sign's width
    /// and lines past the fourth dropped, characters the font lacks left out.
    pub fn take_joined(&mut self, font: &Font, text: &str) {
        let mut lines: [String; 4] = Default::default();
        for (line, part) in lines.iter_mut().zip(text.split('\n')) {
            for c in part.chars() {
                if font.get(c).is_some() {
                    line.push(c);
                    if font.width(line) > self.max_width {
                        line.pop();
                        break;
                    }
                }
            }
        }
        *self.lines_mut() = lines;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_twelve_units_and_keys_are_found_by_place() {
        for row in rows() {
            assert_eq!(row.iter().map(|(_, u)| u32::from(*u)).sum::<u32>(), 12);
        }
        let keys = layout();
        let [x, y, w, h] = keys[1][0].1;
        assert_eq!(key_at(x + w / 2.0, y + h / 2.0), Some((1, 0)));
        assert_eq!(keys[1][0].0, Key::Char('q', 'Q'));
    }
}
