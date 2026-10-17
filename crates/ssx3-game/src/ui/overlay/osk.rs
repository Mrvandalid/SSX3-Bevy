//! The overlay's on-screen keyboard (`docs/settings.md`, *Typing a
//! text*): typing a text option with a pad (or the mouse). A grid of
//! keys in the overlay's look (the game's own keyboard, the front end's
//! name entry, `ui/frontend.rs`, has no URL characters and lives on its
//! screen): the D-pad moves, Cross types the key, Square deletes, Triangle
//! shifts, Start keeps the text, Circle drops it. Plain logic, tested.

use super::Intent;

/// A key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Shift,
    Space,
    Back,
    Done,
}

impl Key {
    /// Its cap, as drawn (`shift`: the letters' capitals).
    pub fn cap(self, shift: bool) -> String {
        match self {
            Key::Char(c) if shift => c.to_ascii_uppercase().to_string(),
            Key::Char(c) => c.to_string(),
            Key::Shift => if shift { "SHIFT" } else { "Shift" }.into(),
            Key::Space => "Space".into(),
            Key::Back => "Delete".into(),
            Key::Done => "Done".into(),
        }
    }

    /// Its width in letters' widths.
    pub fn width(self) -> f32 {
        match self {
            Key::Char(_) => 1.0,
            Key::Space => 3.0,
            _ => 2.0,
        }
    }
}

const LETTERS1: &str = "abcdefghijklm";
const LETTERS2: &str = "nopqrstuvwxyz";
const DIGITS: &str = "0123456789.:/";

/// The keys, by row: the letters, the digits and `.:/`, then `-_@`, Shift,
/// Space, Delete and Done (what a room, a name, a server's URL and a
/// port take).
pub fn keys() -> [Vec<Key>; 4] {
    let chars = |s: &str| s.chars().map(Key::Char).collect::<Vec<_>>();
    let mut last = chars("-_@");
    last.extend([Key::Shift, Key::Space, Key::Back, Key::Done]);
    [chars(LETTERS1), chars(LETTERS2), chars(DIGITS), last]
}

/// Where the cursor is, and whether Shift is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Osk {
    pub row: usize,
    pub col: usize,
    pub shift: bool,
}

impl Osk {
    pub fn key(&self) -> Key {
        let k = keys();
        let row = &k[self.row.min(3)];
        row[self.col.min(row.len() - 1)]
    }

    /// A direction moves the cursor (wrapping); a row of fewer keys takes
    /// the key under the cursor's place.
    pub fn step(&mut self, i: Intent) {
        let k = keys();
        let x = self.x();
        match i {
            Intent::Left => self.col = (self.col + k[self.row].len() - 1) % k[self.row].len(),
            Intent::Right => self.col = (self.col + 1) % k[self.row].len(),
            Intent::Up | Intent::Down => {
                self.row = if i == Intent::Up { (self.row + 3) % 4 } else { (self.row + 1) % 4 };
                // The key whose span holds the old place.
                let mut at = 0.0;
                self.col = k[self.row].len() - 1;
                for (c, key) in k[self.row].iter().enumerate() {
                    at += key.width();
                    if x < at {
                        self.col = c;
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    /// The cursor's place along its row (the middle of its key), in
    /// letters' widths.
    fn x(&self) -> f32 {
        let k = keys();
        let row = &k[self.row];
        row[..self.col].iter().map(|k| k.width()).sum::<f32>() + row[self.col].width() / 2.0
    }

    /// The key under the cursor pressed on `text`: `Some(true)` for Done
    /// (keep the text), else `None`.
    pub fn press(&mut self, text: &mut String) -> Option<bool> {
        self.press_key(self.key(), text)
    }

    pub fn press_key(&mut self, key: Key, text: &mut String) -> Option<bool> {
        match key {
            Key::Char(c) => super::model::typed(text, &if self.shift { c.to_ascii_uppercase() } else { c }.to_string()),
            Key::Space => super::model::typed(text, " "),
            Key::Back => _ = text.pop(),
            Key::Shift => self.shift = !self.shift,
            Key::Done => return Some(true),
        }
        None
    }

    /// Where the cursor goes to press `key` (the mouse's click).
    pub fn find(key: Key) -> Option<Osk> {
        keys().iter().enumerate().find_map(|(r, row)| row.iter().position(|&k| k == key).map(|c| Osk { row: r, col: c, shift: false }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_types_a_server_s_url() {
        let mut osk = Osk::default();
        let mut text = String::new();
        // Each character of the URL reached by the keys and typed.
        for c in "ws://192.168.1.20:3536".chars() {
            let at = Osk::find(Key::Char(c)).unwrap();
            (osk.row, osk.col) = (at.row, at.col);
            assert_eq!(osk.press(&mut text), None);
        }
        assert_eq!(text, "ws://192.168.1.20:3536");
        // Delete, Shift for a capital, Space, then Done keeps it.
        osk.press_key(Key::Back, &mut text);
        osk.press_key(Key::Shift, &mut text);
        osk.press_key(Key::Char('a'), &mut text);
        osk.press_key(Key::Space, &mut text);
        assert_eq!(text, "ws://192.168.1.20:353A ");
        assert_eq!(osk.press_key(Key::Done, &mut text), Some(true));
    }

    #[test]
    fn the_cursor_moves_and_wraps() {
        let mut osk = Osk::default();
        assert_eq!(osk.key(), Key::Char('a'));
        osk.step(Intent::Left);
        assert_eq!(osk.key(), Key::Char('m'));
        osk.step(Intent::Down);
        assert_eq!(osk.key(), Key::Char('z'));
        osk.step(Intent::Down);
        assert_eq!(osk.key(), Key::Char('/'));
        // Into the last row: the wide key under the place.
        osk.step(Intent::Down);
        assert_eq!(osk.key(), Key::Done);
        osk.step(Intent::Down);
        assert_eq!(osk.key(), Key::Char('l'), "wraps to the top, under Done's middle");
        osk.step(Intent::Up);
        osk.step(Intent::Left);
        assert_eq!(osk.key(), Key::Back);
        let mut o = Osk::default();
        o.step(Intent::Up);
        assert_eq!(o.key(), Key::Char('-'));
        o.step(Intent::Right);
        o.step(Intent::Right);
        o.step(Intent::Right);
        assert_eq!(o.key(), Key::Shift);
        o.step(Intent::Down);
        assert_eq!(o.key(), Key::Char('e'), "under Shift's middle");
    }
}
