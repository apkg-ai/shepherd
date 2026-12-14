use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use serde_json::Value;
use tracing::Level;

use super::{encode, stamped};

enum Message {
    Line(Vec<u8>),
    Flush(SyncSender<bool>),
}

/// Hands each line to a writer thread, so a log stream nobody reads never
/// blocks the request that logged. Past `capacity` waiting lines, new lines
/// are dropped and counted; the next write reports how many.
#[derive(Clone)]
pub struct LogQueue {
    lines: SyncSender<Message>,
    dropped: Arc<AtomicU64>,
}

impl LogQueue {
    pub const CAPACITY: usize = 1024;

    pub fn spawn<W: Write + Send + 'static>(out: W, capacity: usize) -> io::Result<Self> {
        let (lines, waiting) = mpsc::sync_channel(capacity);
        let dropped = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&dropped);
        std::thread::Builder::new()
            .name("log-writer".into())
            .spawn(move || write_lines(out, &waiting, &counter))?;
        Ok(Self { lines, dropped })
    }

    /// Waits up to `limit` for every line queued so far to be written; false
    /// if one was not, in time or at all.
    pub fn flush_within(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let (done, written) = mpsc::sync_channel(1);
        let mut flush = Message::Flush(done);
        loop {
            match self.lines.try_send(flush) {
                Ok(()) => break,
                Err(TrySendError::Full(back)) if Instant::now() < deadline => {
                    flush = back;
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return false,
            }
        }
        written
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or(false)
    }
}

impl Write for LogQueue {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.lines.try_send(Message::Line(bytes.to_vec())).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn write_lines<W: Write>(mut out: W, waiting: &Receiver<Message>, dropped: &AtomicU64) {
    let mut intact = true;
    for message in waiting {
        intact &= report_drops(&mut out, dropped).is_ok();
        match message {
            Message::Line(line) => intact &= out.write_all(&line).is_ok(),
            Message::Flush(done) => {
                intact &= out.flush().is_ok();
                // The caller may have stopped waiting.
                let _ = done.send(intact);
            }
        }
    }
}

fn report_drops<W: Write>(out: &mut W, dropped: &AtomicU64) -> io::Result<()> {
    let count = dropped.swap(0, Ordering::Relaxed);
    if count == 0 {
        return Ok(());
    }
    let mut line = stamped(Level::WARN);
    line.insert(
        "message".into(),
        "log lines dropped while the log stream was not read".into(),
    );
    line.insert("dropped".into(), Value::from(count));
    out.write_all(&encode(line))
}
