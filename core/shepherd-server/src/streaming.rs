use axum::body::{Body, Bytes};
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde::Serialize;
use shepherd_core::error::DomainError;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

type Chunk = Result<Bytes, std::io::Error>;

const CHUNK_BYTES: usize = 64 * 1024;
const CHUNKS_IN_FLIGHT: usize = 4;

/// The response body went away: the client disconnected.
#[derive(Debug)]
pub(crate) struct Closed;

/// Why a streamed JSON body stopped before its end.
pub(crate) enum Halt {
    Closed,
    Failed(DomainError),
}

impl From<Closed> for Halt {
    fn from(_: Closed) -> Self {
        Halt::Closed
    }
}

impl From<DomainError> for Halt {
    fn from(err: DomainError) -> Self {
        Halt::Failed(err)
    }
}

/// Writes JSON text into a streamed response body in ~64 KiB chunks.
pub(crate) struct JsonChunks {
    tx: mpsc::Sender<Chunk>,
    buffer: Vec<u8>,
}

impl JsonChunks {
    /// A writer and the `application/json` response its chunks stream into.
    pub(crate) fn response(status: StatusCode) -> (Self, Response) {
        let (tx, rx) = mpsc::channel(CHUNKS_IN_FLIGHT);
        let writer = Self {
            tx,
            buffer: Vec::with_capacity(CHUNK_BYTES),
        };
        let response = Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from_stream(ReceiverStream::new(rx)))
            .expect("streamed response builds");
        (writer, response)
    }

    pub(crate) async fn text(&mut self, text: &str) -> Result<(), Closed> {
        self.buffer.extend_from_slice(text.as_bytes());
        self.flush_full().await
    }

    pub(crate) async fn value(&mut self, value: &impl Serialize) -> Result<(), Closed> {
        serde_json::to_writer(&mut self.buffer, value).expect("wire values serialize");
        self.flush_full().await
    }

    /// Array elements, possibly over several calls; `first` says whether
    /// the array is still empty.
    pub(crate) async fn elements<T: Serialize>(
        &mut self,
        values: impl IntoIterator<Item = T>,
        first: &mut bool,
    ) -> Result<(), Closed> {
        for value in values {
            if !std::mem::take(first) {
                self.text(",").await?;
            }
            self.value(&value).await?;
        }
        Ok(())
    }

    /// Completes the body, or cuts it short on failure so a client sees an
    /// error rather than a truncated document.
    pub(crate) async fn end(mut self, outcome: Result<(), Halt>, request_id: Uuid) {
        match outcome {
            Ok(()) => {
                let _ = self.flush().await;
            }
            Err(Halt::Closed) => {}
            Err(Halt::Failed(err)) => {
                tracing::error!(%request_id, code = err.code(), "streamed response failed");
                let _ = self.tx.send(Err(std::io::Error::other(err.code()))).await;
            }
        }
    }

    async fn flush_full(&mut self) -> Result<(), Closed> {
        if self.buffer.len() >= CHUNK_BYTES {
            self.flush().await
        } else {
            Ok(())
        }
    }

    async fn flush(&mut self) -> Result<(), Closed> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let chunk = Bytes::from(std::mem::replace(
            &mut self.buffer,
            Vec::with_capacity(CHUNK_BYTES),
        ));
        self.tx.send(Ok(chunk)).await.map_err(|_| Closed)
    }
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;

    use super::*;

    #[tokio::test]
    async fn writes_valid_json_across_chunks() {
        let (mut writer, response) = JsonChunks::response(StatusCode::OK);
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
        let (mut writer, response) = JsonChunks::response(StatusCode::OK);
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
        let (mut writer, response) = JsonChunks::response(StatusCode::OK);
        drop(response);
        let big = "x".repeat(CHUNK_BYTES);
        assert!(writer.text(&big).await.is_err());
    }
}
