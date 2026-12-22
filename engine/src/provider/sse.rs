//! Server-sent events, read from bytes as they arrive.

use super::ProviderError;

/// The most one event, or one unfinished line, may hold.
const MOST: usize = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
}

/// Bytes in, events out. A line is decoded only when it is whole, so a character split
/// between two pieces stays whole.
#[derive(Default)]
pub struct SseReader {
    line: Vec<u8>,
    event: String,
    data: Option<String>,
}

impl SseReader {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, ProviderError> {
        let mut events = Vec::new();
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            let held = self.line.len() + self.data.as_ref().map_or(0, String::len);
            if held + piece.len() > MOST {
                return Err(ProviderError::BadReply);
            }
            self.line.extend_from_slice(piece);
            if self.line.last() == Some(&b'\n') {
                self.end_line(&mut events);
            }
        }
        Ok(events)
    }

    fn end_line(&mut self, events: &mut Vec<SseEvent>) {
        let line = String::from_utf8_lossy(&self.line);
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            let event = std::mem::take(&mut self.event);
            if let Some(data) = self.data.take() {
                let event = if event.is_empty() {
                    "message".into()
                } else {
                    event
                };
                events.push(SseEvent { event, data });
            }
        } else {
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "event" => self.event = value.into(),
                "data" => match &mut self.data {
                    Some(data) => {
                        data.push('\n');
                        data.push_str(value);
                    }
                    None => self.data = Some(value.into()),
                },
                // A comment has an empty field. Others mean nothing here.
                _ => {}
            }
        }
        self.line.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/anthropic/tools.sse");

    fn read(chunks: &[&[u8]]) -> Vec<SseEvent> {
        let mut reader = SseReader::default();
        chunks
            .iter()
            .flat_map(|chunk| reader.push(chunk).unwrap())
            .collect()
    }

    fn event(event: &str, data: &str) -> SseEvent {
        SseEvent {
            event: event.into(),
            data: data.into(),
        }
    }

    #[test]
    fn any_split_gives_the_same_events() {
        let bytes = FIXTURE.as_bytes();
        let whole = read(&[bytes]);
        assert_eq!(whole.first().unwrap().event, "message_start");
        assert_eq!(whole.last().unwrap().event, "message_stop");
        let single: Vec<&[u8]> = bytes.chunks(1).collect();
        assert_eq!(read(&single), whole);
    }

    #[test]
    fn comments_and_both_line_endings_are_handled() {
        let got = read(&[b": hi\r\nevent: a\r\ndata: 1\r\n\r\ndata:2\n\n: bye\n\n"]);
        assert_eq!(got, [event("a", "1"), event("message", "2")]);
    }

    #[test]
    fn several_data_lines_are_joined() {
        let got = read(&[b"event: a\ndata: 1\ndata: 2\n\n"]);
        assert_eq!(got, [event("a", "1\n2")]);
    }

    #[test]
    fn an_endless_line_is_refused() {
        let chunk = vec![b'x'; 1024 * 1024];
        let mut reader = SseReader::default();
        for _ in 0..10 {
            assert_eq!(reader.push(&chunk), Ok(Vec::new()));
        }
        assert_eq!(reader.push(b"x"), Err(ProviderError::BadReply));
        // Nor do many lines add up to more.
        let mut reader = SseReader::default();
        let line = [b"data: ".as_slice(), &chunk, b"\n"].concat();
        let refused = (0..11).any(|_| reader.push(&line).is_err());
        assert!(refused);
    }
}
