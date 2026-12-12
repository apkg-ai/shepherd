use bytes::Bytes;
use serde::Deserialize;

use crate::error::Error;
use crate::generated::types::Event;
use crate::sse::{Frame, SseDecoder};
use crate::transport::{Streamed, Transport, transport_failure};

const EVENT_STREAM: &str = "text/event-stream";

/// A streamed JSON reply (exportProject, importProject), read chunk by chunk.
#[derive(Debug)]
pub struct ByteStream {
    response: reqwest::Response,
}

impl ByteStream {
    pub(crate) fn new(response: reqwest::Response) -> Self {
        Self { response }
    }

    /// The next piece of the body; `None` once it is complete. An error leaves it truncated.
    pub async fn next_chunk(&mut self) -> Result<Option<Bytes>, Error> {
        self.response
            .chunk()
            .await
            .map_err(|err| transport_failure(err, 1))
    }
}

/// One item from the project event stream.
#[derive(Debug)]
pub enum EventStreamItem {
    Change(Box<Event>),
    /// The server cannot replay from the requested cursor; it closes the
    /// stream after this frame and the caller must resynchronize.
    ResyncRequired {
        cursor: Option<String>,
        reason: String,
    },
}

#[derive(Deserialize)]
struct ResyncData {
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    reason: String,
}

/// Resumable consumer for getEvents (SSE). Heartbeat comments are consumed
/// silently; the last seen event id is retained for reconnection.
pub struct EventStream {
    transport: Transport,
    path: String,
    initial_after: Option<String>,
    last_event_id: Option<String>,
    response: reqwest::Response,
    decoder: SseDecoder,
    ended: bool,
}

impl std::fmt::Debug for EventStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventStream")
            .field("path", &self.path)
            .field("last_event_id", &self.last_event_id)
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl EventStream {
    pub(crate) async fn connect(
        transport: Transport,
        path: String,
        after: Option<String>,
    ) -> Result<Self, Error> {
        let response = open(&transport, &path, after.as_deref(), None).await?;
        Ok(Self {
            transport,
            path,
            initial_after: after,
            last_event_id: None,
            response,
            decoder: SseDecoder::default(),
            ended: false,
        })
    }

    /// Cursor of the last received change event, used by [`EventStream::resume`].
    pub fn last_event_id(&self) -> Option<&str> {
        self.last_event_id.as_deref()
    }

    /// Reconnects after the stream closed or failed. Sends `Last-Event-ID`
    /// when an event was already received (it takes precedence over `after`);
    /// otherwise falls back to the original `after` cursor.
    pub async fn resume(&mut self) -> Result<(), Error> {
        self.response = open(
            &self.transport,
            &self.path,
            self.initial_after.as_deref(),
            self.last_event_id.as_deref(),
        )
        .await?;
        self.decoder = SseDecoder::default();
        self.ended = false;
        Ok(())
    }

    /// Next change event; `None` when the server closed the stream.
    pub async fn next(&mut self) -> Option<Result<EventStreamItem, Error>> {
        if self.ended {
            return None;
        }
        loop {
            match self.decoder.next_frame() {
                Ok(Some(frame)) => match self.handle_frame(frame) {
                    Ok(Some(item)) => return Some(Ok(item)),
                    Ok(None) => continue,
                    Err(err) => return Some(Err(self.fail(err))),
                },
                Ok(None) => {}
                Err(err) => return Some(Err(self.fail(err))),
            }
            match self.response.chunk().await {
                Ok(Some(chunk)) => self.decoder.push(&chunk),
                Ok(None) => {
                    self.ended = true;
                    return None;
                }
                Err(err) => return Some(Err(self.fail(transport_failure(err, 1)))),
            }
        }
    }

    fn fail(&mut self, err: Error) -> Error {
        self.ended = true;
        err
    }

    fn handle_frame(&mut self, frame: Frame) -> Result<Option<EventStreamItem>, Error> {
        match frame.event.as_deref() {
            Some("change") => {
                let data = frame.data.join("\n");
                let event: Event = serde_json::from_str(&data).map_err(|err| Error::Decode {
                    status: 200,
                    message: format!("change event body: {err}"),
                })?;
                if let Some(id) = frame.id {
                    self.last_event_id = Some(id);
                }
                Ok(Some(EventStreamItem::Change(Box::new(event))))
            }
            Some("resync_required") => {
                let data = frame.data.join("\n");
                let resync: ResyncData =
                    serde_json::from_str(&data).map_err(|err| Error::Decode {
                        status: 200,
                        message: format!("resync_required body: {err}"),
                    })?;
                self.ended = true;
                Ok(Some(EventStreamItem::ResyncRequired {
                    cursor: resync.cursor,
                    reason: resync.reason,
                }))
            }
            // Heartbeat comments and unknown event kinds are skipped.
            _ => Ok(None),
        }
    }
}

/// Connection retries follow read semantics; `Last-Event-ID` outranks `after` on the server.
async fn open(
    transport: &Transport,
    path: &str,
    after: Option<&str>,
    last_event_id: Option<&str>,
) -> Result<reqwest::Response, Error> {
    let query: Vec<_> = after
        .map(|after| ("after", after.to_owned()))
        .into_iter()
        .collect();
    transport
        .open_stream(Streamed {
            query: &query,
            last_event_id,
            ..Streamed::get(path, EVENT_STREAM)
        })
        .await
}
