use std::path::Path;

use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Method, Response};

use super::{
    CallOptions, OpKind, RETRY_DELAYS_MS, Transport, backoff, parse_problem, transport_failure,
    usage,
};
use crate::error::Error;

pub(crate) const JSON: &str = "application/json";

static NO_OPTIONS: CallOptions = CallOptions {
    idempotency_key: None,
    if_match: None,
    lease_token: None,
};

/// A request whose response body the caller reads as it arrives.
pub(crate) struct Streamed<'a> {
    pub(crate) method: Method,
    pub(crate) path: &'a str,
    pub(crate) query: &'a [(&'static str, String)],
    /// The one media type a success may carry.
    pub(crate) accept: &'static str,
    pub(crate) last_event_id: Option<&'a str>,
    /// A JSON file sent as the body, reopened for every attempt.
    pub(crate) upload: Option<&'a Path>,
    pub(crate) opts: &'a CallOptions,
    pub(crate) kind: OpKind,
}

impl<'a> Streamed<'a> {
    pub(crate) fn get(path: &'a str, accept: &'static str) -> Self {
        Self {
            method: Method::GET,
            path,
            query: &[],
            accept,
            last_event_id: None,
            upload: None,
            opts: &NO_OPTIONS,
            kind: OpKind::Read,
        }
    }
}

impl Transport {
    /// Retries stop once a success arrives: its body is read exactly once, by the caller.
    pub(crate) async fn open_stream(&self, req: Streamed<'_>) -> Result<Response, Error> {
        let retry_allowed = req.kind == OpKind::Read || req.opts.idempotency_key.is_some();
        let url = self.url(req.path, req.query);
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            let mut request = self
                .http
                .request(req.method.clone(), url.clone())
                .header(AUTHORIZATION, self.auth.clone())
                .header(ACCEPT, req.accept);
            request = self.apply_options(request, req.opts)?;
            if let Some(id) = req.last_event_id {
                request = request.header("Last-Event-ID", id);
            }
            if let Some(file) = req.upload {
                request = request
                    .header(CONTENT_TYPE, JSON)
                    .body(upload(file, attempt).await?);
            }

            let can_retry = retry_allowed && (attempt as usize) <= RETRY_DELAYS_MS.len();
            match request.send().await {
                Ok(response) if response.status().is_success() => {
                    if !has_media_type(&response, req.accept) {
                        return Err(Error::Decode {
                            status: response.status().as_u16(),
                            message: format!("streamed response is not {}", req.accept),
                        });
                    }
                    tracing::debug!(path = req.path, attempt, "stream opened");
                    return Ok(response);
                }
                Ok(response) => {
                    let status = response.status();
                    let bytes = response.bytes().await.unwrap_or_default();
                    let problem = parse_problem(status, &bytes)?;
                    if problem.code == "storage_busy" && can_retry {
                        backoff(attempt, req.path).await;
                        continue;
                    }
                    return Err(Error::Api(Box::new(problem)));
                }
                Err(err) => {
                    if can_retry {
                        backoff(attempt, req.path).await;
                        continue;
                    }
                    return Err(transport_failure(err, attempt));
                }
            }
        }
    }
}

/// Only a regular file can be sent again whole, so pipes and directories are refused.
async fn upload(file: &Path, attempt: u32) -> Result<reqwest::Body, Error> {
    let opened = async {
        let handle = tokio::fs::File::open(file).await?;
        if handle.metadata().await?.is_file() {
            Ok(handle)
        } else {
            Err(std::io::Error::other("not a regular file"))
        }
    };
    match opened.await {
        Ok(handle) => Ok(handle.into()),
        Err(err) if attempt == 1 => Err(usage(format!("{}: {err}", file.display()))),
        // An earlier attempt may have run, so the outcome stays unknown.
        Err(err) => Err(Error::Transport {
            message: format!("cannot reopen {} to retry: {err}", file.display()),
            attempts: attempt - 1,
            source: None,
        }),
    }
}

fn has_media_type(response: &Response, expected: &str) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case(expected))
}
