//! Server-sent events, read from the bytes as they arrive: the answer of a turn.

use sage_core::StreamEvent;

/// Splits what arrives into events. A frame ends with a blank line; a chunk may end in the middle of one (or of a character),
/// so what is not complete waits for the next.
#[derive(Debug, Default)]
pub struct Frames {
    pending: Vec<u8>,
}

/// The end of a frame, whichever line ending the server uses.
fn frame_end(bytes: &[u8]) -> Option<(usize, usize)> {
    let lf = bytes.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let crlf = bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4));
    match (lf, crlf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

/// `(name, data)` of one frame; `None` for a comment (a keep-alive) or a frame with no data.
fn fields(frame: &str) -> Option<(String, String)> {
    let (mut name, mut data) = (String::from("message"), Vec::new());
    for line in frame.lines() {
        if let Some(value) = line.strip_prefix("event:") {
            name = value.trim().to_string();
        } else if let Some(value) = line.strip_prefix("data:") {
            data.push(value.strip_prefix(' ').unwrap_or(value).to_string());
        }
    }
    if data.is_empty() {
        None
    } else {
        Some((name, data.join("\n")))
    }
}

impl Frames {
    /// What the chunk completes, in order. Frames that are not Sage's events are dropped.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<StreamEvent> {
        self.pending.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some((at, len)) = frame_end(&self.pending) {
            let frame: Vec<u8> = self.pending.drain(..at + len).take(at).collect();
            let text = String::from_utf8_lossy(&frame);
            if let Some((name, data)) = fields(&text)
                && let Some(event) = StreamEvent::parse(&name, &data)
            {
                out.push(event);
            }
        }
        out
    }
}
