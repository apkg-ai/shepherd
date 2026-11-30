use std::time::Duration;

use shepherd_client::{Error, EventStream, EventStreamItem};

use crate::exit::Failure;
use crate::output::stdout_line;

const CLOSED_STREAM_PAUSE: Duration = Duration::from_secs(1);

/// One Event JSON per line until the reader leaves; dropped or closed streams resume from Last-Event-ID.
pub async fn forward(mut stream: EventStream) -> Result<(), Failure> {
    loop {
        match stream.next().await {
            Some(Ok(EventStreamItem::Change(event))) => {
                let line = serde_json::to_string(&event).expect("events serialize");
                if !stdout_line(&line)? {
                    return Ok(());
                }
            }
            Some(Ok(EventStreamItem::ResyncRequired { cursor, reason })) => {
                return Err(Failure::Resync { cursor, reason });
            }
            Some(Err(Error::Transport { .. })) => stream.resume().await?,
            None => {
                // A daemon that keeps closing streams must not be re-polled in a tight loop.
                tokio::time::sleep(CLOSED_STREAM_PAUSE).await;
                stream.resume().await?;
            }
            Some(Err(err)) => return Err(err.into()),
        }
    }
}
