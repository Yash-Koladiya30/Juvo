//! macOS virtual key codes (ANSI layout) for Juvo's neutral keys.

use crate::platform::Key;

pub const CMD: u16 = 55;
pub const SHIFT: u16 = 56;
pub const ALT: u16 = 58;
pub const CTRL: u16 = 59;

/// Key code for a non-modifier key, or `None` if it has no ANSI key.
pub fn keycode(key: Key) -> Option<u16> {
    let code = match key {
        Key::Enter => 36,
        Key::Tab => 48,
        Key::Space => 49,
        Key::Backspace => 51,
        Key::Escape => 53,
        Key::Delete => 117,
        Key::Left => 123,
        Key::Right => 124,
        Key::Down => 125,
        Key::Up => 126,
        Key::Home => 115,
        Key::End => 119,
        Key::PageUp => 116,
        Key::PageDown => 121,
        Key::F(n) => match n {
            1 => 122,
            2 => 120,
            3 => 99,
            4 => 118,
            5 => 96,
            6 => 97,
            7 => 98,
            8 => 100,
            9 => 101,
            10 => 109,
            11 => 103,
            12 => 111,
            13 => 105,
            14 => 107,
            15 => 113,
            16 => 106,
            17 => 64,
            18 => 79,
            19 => 80,
            20 => 90,
            _ => return None,
        },
        Key::Char(c) => char_code(c.to_ascii_lowercase())?,
        Key::Ctrl => CTRL,
        Key::Meta => CMD,
        Key::Alt => ALT,
        Key::Shift => SHIFT,
    };
    Some(code)
}

fn char_code(c: char) -> Option<u16> {
    const TABLE: &[(char, u16)] = &[
        ('a', 0),
        ('s', 1),
        ('d', 2),
        ('f', 3),
        ('h', 4),
        ('g', 5),
        ('z', 6),
        ('x', 7),
        ('c', 8),
        ('v', 9),
        ('b', 11),
        ('q', 12),
        ('w', 13),
        ('e', 14),
        ('r', 15),
        ('y', 16),
        ('t', 17),
        ('1', 18),
        ('2', 19),
        ('3', 20),
        ('4', 21),
        ('6', 22),
        ('5', 23),
        ('=', 24),
        ('9', 25),
        ('7', 26),
        ('-', 27),
        ('8', 28),
        ('0', 29),
        (']', 30),
        ('o', 31),
        ('u', 32),
        ('[', 33),
        ('i', 34),
        ('p', 35),
        ('l', 37),
        ('j', 38),
        ('\'', 39),
        ('k', 40),
        (';', 41),
        ('\\', 42),
        (',', 43),
        ('/', 44),
        ('n', 45),
        ('m', 46),
        ('.', 47),
        ('`', 50),
    ];
    TABLE.iter().find(|(k, _)| *k == c).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(keycode(Key::Char('a')), Some(0));
        assert_eq!(keycode(Key::Char('S')), Some(1));
        assert_eq!(keycode(Key::Enter), Some(36));
        assert_eq!(keycode(Key::F(5)), Some(96));
        assert_eq!(keycode(Key::F(24)), None);
        assert_eq!(keycode(Key::Char('é')), None);
        assert_eq!(keycode(Key::Meta), Some(CMD));
    }
}
