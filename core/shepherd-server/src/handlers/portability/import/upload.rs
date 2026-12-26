use std::cell::Cell;
use std::io::{self, Read};
use std::rc::Rc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use tokio::sync::mpsc;
use tokio_stream::StreamExt;

use crate::watchdog::IdleWatchdog;

/// Each record may be as large as a whole normal request body.
pub(super) const RECORD_BYTES: usize = 2 * 1024 * 1024;
const CHUNKS_IN_FLIGHT: usize = 8;

/// Why the upload ended before the document did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    Stalled,
    Broken,
    TooLarge,
}

pub(super) type Chunk = Result<Bytes, Stop>;

pub(super) fn channel() -> (mpsc::Sender<Chunk>, mpsc::Receiver<Chunk>) {
    mpsc::channel(CHUNKS_IN_FLIGHT)
}

/// Forwards body chunks until the body ends, fails, or stays silent for the
/// watchdog's limit. Time spent waiting on the parser never counts.
/// When the parser is gone, the rest of the upload is drained so the client can read the refusal.
pub(super) async fn pump(
    body: Body,
    chunks: mpsc::Sender<Chunk>,
    watchdog: IdleWatchdog,
    drain_within: Duration,
) {
    let mut stream = body.into_data_stream();
    loop {
        let chunk = match watchdog.guard(stream.next()).await {
            None => Err(Stop::Stalled),
            Some(None) => return,
            Some(Some(Ok(bytes))) => Ok(bytes),
            Some(Some(Err(_))) => Err(Stop::Broken),
        };
        let stopped = chunk.is_err();
        if chunks.send(chunk).await.is_err() {
            crate::drain::drain(stream, drain_within).await;
            return;
        }
        if stopped {
            return;
        }
        watchdog.touch();
    }
}

/// Bytes read since the current record began, and why reading stopped.
#[derive(Default)]
pub(super) struct Meter {
    used: Cell<usize>,
    stop: Cell<Option<Stop>>,
}

impl Meter {
    pub(super) fn next_record(&self) {
        self.used.set(0);
    }

    pub(super) fn stop(&self) -> Option<Stop> {
        self.stop.get()
    }

    fn halt(&self, stop: Stop) -> io::Error {
        self.stop.set(Some(stop));
        io::Error::other("import upload stopped")
    }
}

/// Blocking reader over the pumped chunks, holding each record to RECORD_BYTES.
pub(super) struct UploadReader {
    chunks: mpsc::Receiver<Chunk>,
    current: Bytes,
    meter: Rc<Meter>,
}

impl UploadReader {
    pub(super) fn new(chunks: mpsc::Receiver<Chunk>, meter: Rc<Meter>) -> Self {
        Self {
            chunks,
            current: Bytes::new(),
            meter,
        }
    }
}

impl Read for UploadReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.current.is_empty() {
            match self.chunks.blocking_recv() {
                Some(Ok(bytes)) => self.current = bytes,
                Some(Err(stop)) => return Err(self.meter.halt(stop)),
                None => return Ok(0),
            }
        }
        let room = RECORD_BYTES - self.meter.used.get();
        if room == 0 {
            return Err(self.meter.halt(Stop::TooLarge));
        }
        let count = buf.len().min(self.current.len()).min(room);
        buf[..count].copy_from_slice(&self.current.split_to(count));
        self.meter.used.set(self.meter.used.get() + count);
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(chunks: Vec<Chunk>) -> (UploadReader, Rc<Meter>) {
        let (tx, rx) = mpsc::channel(chunks.len().max(1));
        for chunk in chunks {
            tx.try_send(chunk).unwrap();
        }
        let meter = Rc::new(Meter::default());
        (UploadReader::new(rx, meter.clone()), meter)
    }

    #[test]
    fn reads_across_chunks_to_the_end() {
        let (mut upload, meter) = reader(vec![Ok(Bytes::from("ab")), Ok(Bytes::from("cd"))]);
        let mut text = String::new();
        upload.read_to_string(&mut text).unwrap();
        assert_eq!(text, "abcd");
        assert_eq!(meter.stop(), None);
    }

    #[test]
    fn a_record_over_the_budget_stops_as_too_large() {
        let big = Bytes::from(vec![b' '; RECORD_BYTES + 1]);
        let (mut upload, meter) = reader(vec![Ok(big)]);
        assert!(io::copy(&mut upload, &mut io::sink()).is_err());
        assert_eq!(meter.stop(), Some(Stop::TooLarge));
    }

    #[test]
    fn each_record_gets_a_fresh_budget() {
        let half = || Ok(Bytes::from(vec![b' '; RECORD_BYTES / 2 + 1]));
        let (mut upload, meter) = reader(vec![half(), half()]);
        let mut buf = vec![0; RECORD_BYTES];
        upload.read_exact(&mut buf[..RECORD_BYTES / 2 + 1]).unwrap();
        meter.next_record();
        upload.read_exact(&mut buf[..RECORD_BYTES / 2 + 1]).unwrap();
        assert_eq!(meter.stop(), None);
    }

    #[test]
    fn an_upload_failure_is_reported() {
        let (mut upload, meter) = reader(vec![Ok(Bytes::from("{")), Err(Stop::Stalled)]);
        assert!(io::copy(&mut upload, &mut io::sink()).is_err());
        assert_eq!(meter.stop(), Some(Stop::Stalled));
    }
}
