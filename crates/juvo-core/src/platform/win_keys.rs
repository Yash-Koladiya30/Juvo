//! Windows virtual-key codes for Juvo's neutral keys. Punctuation is not
//! here: it depends on the keyboard layout and is looked up at runtime.

use super::Key;

pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_LWIN: u16 = 0x5B;

/// Layout-independent virtual-key code, or `None` for layout-dependent keys.
pub fn vk(key: Key) -> Option<u16> {
    Some(match key {
        Key::Ctrl => VK_CONTROL,
        Key::Shift => VK_SHIFT,
        Key::Alt => VK_MENU,
        Key::Meta => VK_LWIN,
        Key::Enter => 0x0D,
        Key::Escape => 0x1B,
        Key::Tab => 0x09,
        Key::Space => 0x20,
        Key::Backspace => 0x08,
        Key::Delete => 0x2E,
        Key::Left => 0x25,
        Key::Up => 0x26,
        Key::Right => 0x27,
        Key::Down => 0x28,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::F(n) if (1..=24).contains(&n) => 0x70 + u16::from(n) - 1,
        Key::Char(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase() as u16,
        Key::Char(c) if c.is_ascii_digit() => c as u16,
        _ => return None,
    })
}

/// Packs client coordinates into a mouse-message `LPARAM`.
pub fn mouse_lparam(x: i32, y: i32) -> isize {
    (((y as u32 & 0xFFFF) << 16) | (x as u32 & 0xFFFF)) as i32 as isize
}

/// Order of key events for a chord: modifiers down, key down, key up,
/// modifiers up in reverse. `true` means key down.
pub fn chord_sequence(vks: &[u16]) -> Vec<(u16, bool)> {
    let Some((last, mods)) = vks.split_last() else {
        return Vec::new();
    };
    let mut seq: Vec<(u16, bool)> = mods.iter().map(|&m| (m, true)).collect();
    seq.push((*last, true));
    seq.push((*last, false));
    seq.extend(mods.iter().rev().map(|&m| (m, false)));
    seq
}

/// Maps a desktop coordinate to SendInput's 0–65535 absolute range across
/// the virtual desktop that starts at `origin` and spans `extent` pixels.
pub fn to_absolute(v: f64, origin: i32, extent: i32) -> i32 {
    if extent <= 1 {
        return 0;
    }
    let rel = (v - f64::from(origin)).clamp(0.0, f64::from(extent - 1));
    (rel * 65535.0 / f64::from(extent - 1)).round() as i32
}

/// Longest text typed key by key; longer text must use SetValue.
pub const MAX_TYPED_CHARS: usize = 1000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(vk(Key::Char('a')), Some(0x41));
        assert_eq!(vk(Key::Char('7')), Some(0x37));
        assert_eq!(vk(Key::F(1)), Some(0x70));
        assert_eq!(vk(Key::F(24)), Some(0x87));
        assert_eq!(vk(Key::Char(';')), None);
        assert_eq!(vk(Key::Meta), Some(VK_LWIN));
    }

    #[test]
    fn lparam_packs_signed_coordinates() {
        assert_eq!(mouse_lparam(10, 20), (20 << 16) | 10);
        assert_eq!(mouse_lparam(-1, 0) & 0xFFFF, 0xFFFF);
    }

    #[test]
    fn chord_order() {
        assert_eq!(
            chord_sequence(&[VK_CONTROL, VK_SHIFT, 0x53]),
            vec![
                (VK_CONTROL, true),
                (VK_SHIFT, true),
                (0x53, true),
                (0x53, false),
                (VK_SHIFT, false),
                (VK_CONTROL, false)
            ]
        );
        assert!(chord_sequence(&[]).is_empty());
    }

    #[test]
    fn absolute_mapping() {
        assert_eq!(to_absolute(0.0, 0, 1920), 0);
        assert_eq!(to_absolute(1919.0, 0, 1920), 65535);
        assert_eq!(to_absolute(-1920.0, -1920, 3840), 0);
        assert_eq!(to_absolute(5000.0, 0, 1920), 65535);
        assert_eq!(to_absolute(10.0, 0, 1), 0);
    }
}
