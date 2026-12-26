use std::time::Duration;

use axum::body::Bytes;
use axum::extract::Request;
use axum::http::header;
use tokio_stream::{Stream, StreamExt};

const DRAIN_BYTES: usize = 64 * 1024 * 1024;

/// Discards a refused upload so the client finishes sending and reads the refusal.
pub(crate) async fn drain<E>(
    mut chunks: impl Stream<Item = Result<Bytes, E>> + Unpin,
    within: Duration,
) {
    let read = async {
        let mut total = 0;
        while let Some(chunk) = chunks.next().await {
            let Ok(chunk) = chunk else {
                break;
            };
            total += chunk.len();
            if total >= DRAIN_BYTES {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(within, read).await;
}

/// Drains the body of a request refused before anything read it.
pub(crate) async fn discard_body(request: Request, within: Duration) {
    // Hyper sends 100 Continue only once the body is polled, so this client has sent nothing.
    let expects_continue = request
        .headers()
        .get(header::EXPECT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("100-continue"));
    if expects_continue {
        return;
    }
    drain(request.into_body().into_data_stream(), within).await;
}
