use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde::Serialize;
use shepherd_core::error::DomainError;
use tokio::sync::{mpsc, oneshot};
use tokio_stream::Stream;
use uuid::Uuid;

use crate::shutdown::Shutdown;

type Chunk = Result<Bytes, std::io::Error>;

const CHUNK_BYTES: usize = 64 * 1024;
const CHUNKS_IN_FLIGHT: usize = 4;

/// Why the body stopped taking chunks.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    /// The client disconnected.
    Gone,
    /// The client took no chunk for the stall limit.
    Stalled,
    /// The daemon's drain ended.
    Stopping,
}

/// Why a streamed JSON body stopped before its end.
pub(crate) enum Halt {
    Cut(Cut),
    Failed(DomainError),
}

impl From<Cut> for Halt {
    fn from(cut: Cut) -> Self {
        Halt::Cut(cut)
    }
}

impl From<DomainError> for Halt {
    fn from(err: DomainError) -> Self {
        Halt::Failed(err)
    }
}

/// A streamed body gives up on a reader that stalls or a daemon that stops,
/// so it never pins a pooled read snapshot (plan/13 bounded shutdown).
#[derive(Clone)]
pub(crate) struct StreamLimits {
    pub(crate) stall: Duration,
    pub(crate) shutdown: Shutdown,
}

/// Writes JSON text into a streamed response body in ~64 KiB chunks.
pub(crate) struct JsonChunks {
    tx: mpsc::Sender<Chunk>,
    abort: oneshot::Sender<std::io::Error>,
    buffer: Vec<u8>,
    limits: StreamLimits,
}

impl JsonChunks {
    /// A writer and the `application/json` response its chunks stream into.
    pub(crate) fn response(status: StatusCode, limits: StreamLimits) -> (Self, Response) {
        let (tx, rx) = mpsc::channel(CHUNKS_IN_FLIGHT);
        let (abort, aborted) = oneshot::channel();
        let writer = Self {
            tx,
            abort,
            buffer: Vec::with_capacity(CHUNK_BYTES),
            limits,
        };
        let response = Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from_stream(ChunkStream {
                rx,
                aborted: Some(aborted),
                ended: false,
            }))
            .expect("streamed response builds");
        (writer, response)
    }

    pub(crate) async fn text(&mut self, text: &str) -> Result<(), Cut> {
        self.buffer.extend_from_slice(text.as_bytes());
        self.flush_full().await
    }

    pub(crate) async fn value(&mut self, value: &impl Serialize) -> Result<(), Cut> {
        serde_json::to_writer(&mut self.buffer, value).expect("wire values serialize");
        self.flush_full().await
    }

    /// Array elements, possibly over several calls; `first` says whether
    /// the array is still empty.
    pub(crate) async fn elements<T: Serialize>(
        &mut self,
        values: impl IntoIterator<Item = T>,
        first: &mut bool,
    ) -> Result<(), Cut> {
        for value in values {
            if !std::mem::take(first) {
                self.text(",").await?;
            }
            self.value(&value).await?;
        }
        Ok(())
    }

    /// Completes the body, or breaks it off so a client sees an error rather
    /// than a document that merely looks complete.
    pub(crate) async fn end(mut self, outcome: Result<(), Halt>, request_id: Uuid) {
        let outcome = match outcome {
            Ok(()) => self.flush().await.map_err(Halt::from),
            halted => halted,
        };
        let reason = match outcome {
            Ok(()) | Err(Halt::Cut(Cut::Gone)) => return,
            Err(Halt::Cut(Cut::Stalled)) => {
                tracing::warn!(%request_id, code = "stream_stalled", "streamed response abandoned");
                "stream_stalled"
            }
            Err(Halt::Cut(Cut::Stopping)) => {
                tracing::warn!(%request_id, code = "shutting_down", "streamed response abandoned");
                "shutting_down"
            }
            Err(Halt::Failed(err)) => {
                tracing::error!(
                    %request_id,
                    code = err.code(),
                    cause = err.log_cause().as_deref(),
                    "streamed response failed"
                );
                err.code()
            }
        };
        let _ = self.abort.send(std::io::Error::other(reason));
    }

    async fn flush_full(&mut self) -> Result<(), Cut> {
        if self.buffer.len() >= CHUNK_BYTES {
            self.flush().await
        } else {
            Ok(())
        }
    }

    async fn flush(&mut self) -> Result<(), Cut> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        if self.limits.shutdown.is_stopped() {
            return Err(Cut::Stopping);
        }
        let chunk = Bytes::from(std::mem::replace(
            &mut self.buffer,
            Vec::with_capacity(CHUNK_BYTES),
        ));
        // The common case, a reader keeping up, arms no timer.
        let chunk = match self.tx.try_send(Ok(chunk)) {
            Ok(()) => return Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => return Err(Cut::Gone),
            Err(mpsc::error::TrySendError::Full(chunk)) => chunk,
        };
        tokio::select! {
            sent = self.tx.send(chunk) => sent.map_err(|_| Cut::Gone),
            () = tokio::time::sleep(self.limits.stall) => Err(Cut::Stalled),
            () = self.limits.shutdown.stopped() => Err(Cut::Stopping),
        }
    }
}

/// The body's chunks, until an abort turns the next poll into an error even
/// when unread chunks still fill the channel.
struct ChunkStream {
    rx: mpsc::Receiver<Chunk>,
    aborted: Option<oneshot::Receiver<std::io::Error>>,
    ended: bool,
}

impl ChunkStream {
    /// `Ready(None)` once the writer dropped its abort side unused.
    fn poll_abort(&mut self, cx: &mut Context<'_>) -> Poll<Option<std::io::Error>> {
        let Some(aborted) = self.aborted.as_mut() else {
            return Poll::Ready(None);
        };
        let signal = std::task::ready!(Pin::new(aborted).poll(cx));
        self.aborted = None;
        Poll::Ready(signal.ok())
    }
}

impl Stream for ChunkStream {
    type Item = Chunk;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Chunk>> {
        if self.ended {
            return Poll::Ready(None);
        }
        let abort = match self.rx.poll_recv(cx) {
            // Clean only once the abort side settles: the writer's fields drop
            // one by one, and an abort may land between this poll and that.
            Poll::Ready(None) => match self.poll_abort(cx) {
                Poll::Ready(abort) => abort,
                Poll::Pending => return Poll::Pending,
            },
            polled => match self.poll_abort(cx) {
                Poll::Ready(Some(err)) => Some(err),
                _ => return polled,
            },
        };
        self.ended = true;
        Poll::Ready(abort.map(Err))
    }
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;

    use super::*;

    fn chunk_stream() -> (
        mpsc::Sender<Chunk>,
        oneshot::Sender<std::io::Error>,
        ChunkStream,
    ) {
        let (tx, rx) = mpsc::channel(CHUNKS_IN_FLIGHT);
        let (abort, aborted) = oneshot::channel();
        let stream = ChunkStream {
            rx,
            aborted: Some(aborted),
            ended: false,
        };
        (tx, abort, stream)
    }

    fn poll(stream: &mut ChunkStream) -> Poll<Option<Chunk>> {
        Pin::new(stream).poll_next(&mut Context::from_waker(std::task::Waker::noop()))
    }

    #[test]
    fn the_end_of_the_chunks_waits_for_the_abort_side() {
        let (tx, abort, mut stream) = chunk_stream();
        drop(tx);
        assert!(poll(&mut stream).is_pending(), "the abort may still land");
        abort.send(std::io::Error::other("shutting_down")).unwrap();
        assert!(matches!(poll(&mut stream), Poll::Ready(Some(Err(_)))));
        assert!(matches!(poll(&mut stream), Poll::Ready(None)));

        let (tx, abort, mut stream) = chunk_stream();
        drop(tx);
        drop(abort);
        assert!(
            matches!(poll(&mut stream), Poll::Ready(None)),
            "a clean end"
        );
    }

    fn limits(shutdown: &Shutdown) -> StreamLimits {
        StreamLimits {
            stall: Duration::from_secs(30),
            shutdown: shutdown.clone(),
        }
    }

    fn response() -> (JsonChunks, Response) {
        JsonChunks::response(StatusCode::OK, limits(&Shutdown::default()))
    }

    // Enough to fill the channel and leave the writer waiting on the reader.
    async fn fill_until_cut(writer: &mut JsonChunks) -> Cut {
        let big = "x".repeat(CHUNK_BYTES);
        for _ in 0..=CHUNKS_IN_FLIGHT + 1 {
            if let Err(cut) = writer.text(&big).await {
                return cut;
            }
        }
        panic!("the writer never waited on its reader");
    }

    #[tokio::test]
    async fn writes_valid_json_across_chunks() {
        let (mut writer, response) = response();
        let producer = tokio::spawn(async move {
            let outcome = async {
                writer.text("[").await?;
                let mut first = true;
                for start in (0..20_000).step_by(1_000) {
                    let page = (start..start + 1_000).map(|n| serde_json::json!({ "n": n }));
                    writer.elements(page, &mut first).await?;
                }
                writer.text("]").await?;
                Ok(())
            }
            .await;
            writer.end(outcome, Uuid::nil()).await;
        });
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        producer.await.unwrap();
        assert!(bytes.len() > CHUNK_BYTES, "spans several chunks");
        let parsed: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed.len(), 20_000);
        assert_eq!(parsed[19_999]["n"], 19_999);
    }

    #[tokio::test]
    async fn a_failure_cuts_the_body_short() {
        let (mut writer, response) = response();
        tokio::spawn(async move {
            writer.text("[1,").await.unwrap();
            writer.flush().await.unwrap();
            let failed = Err(Halt::Failed(DomainError::NotFound));
            writer.end(failed, Uuid::nil()).await;
        });
        assert!(response.into_body().collect().await.is_err());
    }

    #[tokio::test]
    async fn a_dropped_body_reports_closed() {
        let (mut writer, response) = response();
        drop(response);
        let big = "x".repeat(CHUNK_BYTES);
        assert_eq!(writer.text(&big).await, Err(Cut::Gone));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_reader_is_cut_off_and_sees_an_error() {
        let (mut writer, response) = response();
        let started = tokio::time::Instant::now();
        assert_eq!(fill_until_cut(&mut writer).await, Cut::Stalled);
        assert_eq!(started.elapsed(), Duration::from_secs(30));
        writer.end(Err(Cut::Stalled.into()), Uuid::nil()).await;
        // Unread chunks still fill the channel; the abort must win over them.
        assert!(response.into_body().collect().await.is_err());
    }

    #[tokio::test]
    async fn the_end_of_the_drain_cuts_off_a_waiting_writer() {
        let shutdown = Shutdown::default();
        let (mut writer, response) = JsonChunks::response(StatusCode::OK, limits(&shutdown));
        let stopper = shutdown.clone();
        let stop = tokio::spawn(async move {
            stopper.trigger();
            tokio::task::yield_now().await;
            stopper.stop();
        });
        assert_eq!(fill_until_cut(&mut writer).await, Cut::Stopping);
        stop.await.unwrap();
        writer.end(Err(Cut::Stopping.into()), Uuid::nil()).await;
        assert!(response.into_body().collect().await.is_err());
    }

    #[tokio::test]
    async fn a_completed_body_ends_cleanly() {
        let (mut writer, response) = response();
        let producer = tokio::spawn(async move {
            writer.text("[]").await.unwrap();
            writer.end(Ok(()), Uuid::nil()).await;
        });
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        producer.await.unwrap();
        assert_eq!(&bytes[..], b"[]");
    }
}
