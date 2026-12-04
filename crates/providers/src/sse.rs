//! Minimal incremental Server-Sent Events parser (text/event-stream, WHATWG rules subset): yields
//! `(event, data)` per message. Handles CRLF, multi-line data and chunk boundaries anywhere.

#[derive(Default)]
pub(crate) struct SseParser {
    buf: String,
    event: Option<String>,
    data: Vec<String>,
}

/// Cap on a single unterminated line, so a misbehaving server cannot grow memory unbounded.
const MAX_LINE: usize = 4 * 1024 * 1024;

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<(Option<String>, String)>, ()> {
        self.buf.push_str(&String::from_utf8_lossy(chunk));
        let mut out = Vec::new();
        while let Some(pos) = self.buf.find('\n') {
            let mut line: String = self.buf.drain(..=pos).collect();
            line.pop();
            if line.ends_with('\r') {
                line.pop();
            }
            if line.is_empty() {
                if !self.data.is_empty() {
                    out.push((self.event.take(), self.data.join("\n")));
                    self.data.clear();
                }
                self.event = None;
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((f, v)) => (f.to_string(), v.strip_prefix(' ').unwrap_or(v).to_string()),
                None => (line.clone(), String::new()),
            };
            match field.as_str() {
                "event" => self.event = Some(value),
                "data" => self.data.push(value),
                _ => {}
            }
        }
        if self.buf.len() > MAX_LINE {
            return Err(());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn parses_across_chunk_boundaries() {
        let mut p = SseParser::default();
        assert!(p.push(b"event: a\r\nda").unwrap().is_empty());
        assert!(p.push(b"ta: one\ndata: two\n").unwrap().is_empty());
        let out = p.push(b"\n: comment\ndata:x\n\n").unwrap();
        assert_eq!(
            out,
            vec![(Some("a".into()), "one\ntwo".into()), (None, "x".into())]
        );
    }
}
