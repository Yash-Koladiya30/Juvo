//! Reading streamed answers: server-sent events and JSON lines.

use std::io::{self, BufRead, Read};

/// Longest line accepted, so a broken server cannot fill the memory.
const MAX_LINE: u64 = 4 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Framing {
    /// `data: …` lines, an event ends at an empty line.
    Events,
    /// One JSON object per line.
    Lines,
}

/// Yields the payload of each event.
pub(super) struct Events<R> {
    reader: R,
    framing: Framing,
}

impl<R: BufRead> Events<R> {
    pub fn new(reader: R, framing: Framing) -> Self {
        Self { reader, framing }
    }

    fn line(&mut self) -> io::Result<Option<String>> {
        let mut bytes = Vec::new();
        let n = (&mut self.reader)
            .take(MAX_LINE)
            .read_until(b'\n', &mut bytes)?;
        if n == 0 {
            return Ok(None);
        }
        if n as u64 == MAX_LINE && bytes.last() != Some(&b'\n') {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        while matches!(bytes.last(), Some(b'\n' | b'\r')) {
            bytes.pop();
        }
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
    }

    /// The next event, or `None` at the end of the stream.
    pub fn next(&mut self) -> io::Result<Option<String>> {
        let mut data = String::new();
        while let Some(line) = self.line()? {
            match self.framing {
                Framing::Lines if line.trim().is_empty() => {}
                Framing::Lines => return Ok(Some(line)),
                Framing::Events if line.is_empty() => {
                    if !data.is_empty() {
                        return Ok(Some(data));
                    }
                }
                Framing::Events => {
                    // Other fields (event, id, comments) add nothing Juvo needs.
                    if let Some(d) = line.strip_prefix("data:") {
                        if !data.is_empty() {
                            data.push('\n');
                        }
                        data.push_str(d.strip_prefix(' ').unwrap_or(d));
                    }
                }
            }
        }
        Ok((!data.is_empty()).then_some(data))
    }
}

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

/// Drops the `<think>…</think>` block some local servers leave at the start
/// of an answer, so it is not read as actions.
#[derive(Debug, Default)]
pub(super) struct ThinkFilter {
    held: String,
    state: ThinkState,
}

#[derive(Debug, Default, PartialEq)]
enum ThinkState {
    #[default]
    Start,
    Thinking,
    Answer,
}

impl ThinkFilter {
    /// Returns the part of the answer that is ready.
    pub fn push(&mut self, text: &str) -> String {
        if self.state == ThinkState::Answer {
            return text.to_owned();
        }
        self.held.push_str(text);
        if self.state == ThinkState::Start {
            let start = self.held.trim_start();
            if start.starts_with(OPEN) {
                self.state = ThinkState::Thinking;
            } else if OPEN.starts_with(start) {
                // Too short to tell.
                return String::new();
            } else {
                self.state = ThinkState::Answer;
                return std::mem::take(&mut self.held);
            }
        }
        let Some(end) = self.held.find(CLOSE) else {
            return String::new();
        };
        self.state = ThinkState::Answer;
        let rest = self.held[end + CLOSE.len()..].to_owned();
        self.held.clear();
        rest
    }

    /// What was held back when the answer ended early.
    pub fn finish(&mut self) -> String {
        match self.state {
            ThinkState::Start => std::mem::take(&mut self.held),
            _ => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str, framing: Framing) -> Vec<String> {
        let mut e = Events::new(io::Cursor::new(text.as_bytes().to_vec()), framing);
        std::iter::from_fn(|| e.next().unwrap()).collect()
    }

    #[test]
    fn server_sent_events() {
        let text = ": hello\r\nevent: a\r\ndata: {\"x\":1}\r\n\r\ndata:two\ndata: lines\n\n\nid: 7\n\ndata: last";
        assert_eq!(
            all(text, Framing::Events),
            ["{\"x\":1}", "two\nlines", "last"]
        );
    }

    #[test]
    fn json_lines() {
        assert_eq!(
            all("{\"a\":1}\n\n{\"b\":2}\r\n{\"c\":3}", Framing::Lines),
            ["{\"a\":1}", "{\"b\":2}", "{\"c\":3}"]
        );
    }

    #[test]
    fn endless_lines_are_refused() {
        let reader = io::BufReader::new(io::repeat(b'x'));
        assert!(Events::new(reader, Framing::Lines).next().is_err());
    }

    fn filtered(pieces: &[&str]) -> String {
        let mut f = ThinkFilter::default();
        let mut out: String = pieces.iter().map(|p| f.push(p)).collect();
        out.push_str(&f.finish());
        out
    }

    #[test]
    fn thinking_is_dropped_however_it_is_split() {
        let text = "\n<think>first {\"act\":\"click\"}\nthen</think>\n\n{\"act\":\"done\"}";
        for size in 1..text.len() {
            let pieces: Vec<&str> = text
                .as_bytes()
                .chunks(size)
                .map(|c| std::str::from_utf8(c).unwrap())
                .collect();
            let left = filtered(&pieces);
            assert_eq!(left.trim_start(), "{\"act\":\"done\"}", "size {size}");
        }
    }

    #[test]
    fn other_answers_are_untouched() {
        for t in ["{\"a\":1}", "<thing>", "  yes", "<", "a <think> b </think>"] {
            assert_eq!(filtered(&[t]), t);
        }
        assert_eq!(filtered(&["<think>never ends"]), "");
    }
}
