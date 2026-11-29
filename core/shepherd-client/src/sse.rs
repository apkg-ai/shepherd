use crate::error::Error;

// Matches the contract's 2 MiB body bound; valid event frames are far smaller.
pub(crate) const MAX_FRAME_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Frame {
    pub(crate) event: Option<String>,
    pub(crate) id: Option<String>,
    pub(crate) data: Vec<String>,
}

/// Incremental text/event-stream decoder: lines end at LF, CRLF or CR, and a
/// blank line completes a frame. Each byte is scanned once.
#[derive(Default)]
pub(crate) struct SseDecoder {
    buffer: Vec<u8>,
    /// Start of the first unconsumed line.
    start: usize,
    /// Bytes before this offset hold no line ending.
    scanned: usize,
    frame: Frame,
    frame_bytes: usize,
    /// The last line ended in CR, so a leading LF belongs to that line ending.
    after_cr: bool,
}

impl SseDecoder {
    pub(crate) fn push(&mut self, chunk: &[u8]) {
        if self.start > self.buffer.len() / 2 {
            self.buffer.drain(..self.start);
            self.scanned -= self.start;
            self.start = 0;
        }
        self.buffer.extend_from_slice(chunk);
    }

    /// The next complete frame; an unterminated tail waits for more bytes.
    pub(crate) fn next_frame(&mut self) -> Result<Option<Frame>, Error> {
        while let Some((line_start, line_end)) = self.next_line() {
            self.frame_bytes += line_end - line_start;
            if line_start == line_end {
                self.frame_bytes = 0;
                return Ok(Some(std::mem::take(&mut self.frame)));
            }
            let line = std::str::from_utf8(&self.buffer[line_start..line_end])
                .map_err(|err| decode(format!("event frame is not valid UTF-8: {err}")))?;
            apply_line(&mut self.frame, line);
        }
        if self.frame_bytes + (self.buffer.len() - self.start) > MAX_FRAME_BYTES {
            return Err(decode(format!(
                "event frame exceeds {MAX_FRAME_BYTES} bytes without terminating"
            )));
        }
        Ok(None)
    }

    fn next_line(&mut self) -> Option<(usize, usize)> {
        if self.after_cr {
            let next = *self.buffer.get(self.start)?;
            self.after_cr = false;
            if next == b'\n' {
                self.start += 1;
                self.scanned = self.start;
            }
        }
        let Some(offset) = self.buffer[self.scanned..]
            .iter()
            .position(|&byte| byte == b'\n' || byte == b'\r')
        else {
            self.scanned = self.buffer.len();
            return None;
        };
        let end = self.scanned + offset;
        self.after_cr = self.buffer[end] == b'\r';
        let line = (self.start, end);
        self.start = end + 1;
        self.scanned = self.start;
        Some(line)
    }
}

fn apply_line(frame: &mut Frame, line: &str) {
    if line.starts_with(':') {
        return;
    }
    let (field, value) = match line.split_once(':') {
        Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
        None => (line, ""),
    };
    match field {
        "event" => frame.event = Some(value.to_owned()),
        "id" => frame.id = Some(value.to_owned()),
        "data" => frame.data.push(value.to_owned()),
        _ => {}
    }
}

fn decode(message: String) -> Error {
    Error::Decode {
        status: 200,
        message,
    }
}

#[cfg(test)]
mod tests;
