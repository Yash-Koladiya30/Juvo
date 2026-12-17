//! Joins token byte pieces into text without splitting multi-byte characters.

#[derive(Debug, Default)]
pub struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    /// Adds bytes and returns any complete text.
    pub fn push(&mut self, bytes: &[u8]) -> Option<String> {
        self.pending.extend_from_slice(bytes);
        let valid = match std::str::from_utf8(&self.pending) {
            Ok(_) => self.pending.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            // Truly invalid bytes: replace them rather than stall forever.
            Err(_) => {
                let text = String::from_utf8_lossy(&self.pending).into_owned();
                self.pending.clear();
                return Some(text);
            }
        };
        if valid == 0 {
            return None;
        }
        let rest = self.pending.split_off(valid);
        let text = String::from_utf8(std::mem::replace(&mut self.pending, rest)).ok()?;
        Some(text)
    }

    /// Flushes whatever is left at the end of the stream.
    pub fn finish(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            None
        } else {
            Some(String::from_utf8_lossy(&std::mem::take(&mut self.pending)).into_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_multibyte_characters_correctly() {
        let mut s = Utf8Stream::default();
        let text = "नमस्ते 👋";
        let bytes = text.as_bytes();
        let mut out = String::new();
        for b in bytes {
            if let Some(t) = s.push(&[*b]) {
                out.push_str(&t);
            }
        }
        assert!(s.finish().is_none());
        assert_eq!(out, text);
    }

    #[test]
    fn invalid_bytes_do_not_stall() {
        let mut s = Utf8Stream::default();
        assert_eq!(s.push(&[0xFF, b'a']).as_deref(), Some("\u{FFFD}a"));
        assert_eq!(s.push(&[0xE0]), None);
        assert_eq!(s.finish().as_deref(), Some("\u{FFFD}"));
    }
}
