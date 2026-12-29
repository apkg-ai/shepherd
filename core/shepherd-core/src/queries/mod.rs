pub(crate) mod claims;
pub(crate) mod context;
pub(crate) mod documents;
pub(crate) mod graph;
pub(crate) mod hierarchy;
pub(crate) mod history;
pub(crate) mod learnings;
pub(crate) mod sessions;
pub(crate) mod submissions;
pub(crate) mod views;
pub(crate) mod work;

pub use claims::ClaimListFilters;
pub use context::{CONTEXT_BUDGET_BYTES, ContextBundle};
pub use graph::{DependencyListFilters, GRAPH_MAX_DEPENDENCIES, GRAPH_MAX_NODES, Graph, GraphNode};
pub use hierarchy::{EpicListFilters, TaskListFilters};
pub use history::{REPLAY_MAX_EVENTS, REPLAY_WINDOW_DAYS, ReplayOutcome, ResyncReason};
pub use submissions::SubmissionListFilters;
pub use views::{EpicView, TaskView};
pub use work::{WorkFilters, WorkPhase};

use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{QueryBuilder, Sqlite};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::error::DomainError;
use crate::model::ProjectId;
use crate::storage::rows::{format_ts, parse_ts};

#[derive(Debug, Clone, Default)]
pub struct ListParams {
    pub limit: Option<u32>,
    pub cursor: Option<String>,
    pub include_archived: bool,
}

#[derive(Debug)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

pub(crate) fn effective_limit(params: &ListParams) -> Result<i64, DomainError> {
    match params.limit {
        None => Ok(50),
        Some(value) if (1..=200).contains(&value) => Ok(i64::from(value)),
        Some(_) => Err(DomainError::Validation {
            field: "limit",
            message: "must be between 1 and 200".into(),
        }),
    }
}

// Normalized filter fingerprints: a cursor is only valid with the filters that produced it.
pub(crate) fn projects_filter(include_archived: bool) -> String {
    format!("include_archived={include_archived}")
}

pub(crate) fn scoped_filter(project: &ProjectId, include_archived: bool) -> String {
    format!("project={project}&include_archived={include_archived}")
}

pub(crate) fn decode_after(
    params: &ListParams,
    endpoint: &str,
    filter: &str,
) -> Result<Option<(String, String)>, DomainError> {
    params
        .cursor
        .as_deref()
        .map(|cursor| decode_cursor(cursor, endpoint, filter))
        .transpose()
}

// Shared keyset-pagination clauses: created_at ASC, id ASC across every list endpoint.
fn push_page_clauses(
    builder: &mut QueryBuilder<Sqlite>,
    scope: Option<&ProjectId>,
    include_archived: bool,
    after: &Option<(String, String)>,
    limit: i64,
) {
    let mut prefix = " WHERE ";
    if let Some(project) = scope {
        builder
            .push(prefix)
            .push("project_id = ")
            .push_bind(project.to_string());
        prefix = " AND ";
    }
    if !include_archived {
        builder.push(prefix).push("archived = 0");
        prefix = " AND ";
    }
    BY_CREATED.push_page(builder, prefix, after, limit);
}

/// Keyset pagination over `(sort, id)`. The row-value predicate lets SQLite
/// seek straight to the cursor in the matching index; the expanded
/// `a > x OR (a = x AND id > y)` form makes every later page rescan earlier rows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Keyset {
    sort: &'static str,
    id: &'static str,
    descending: bool,
}

impl Keyset {
    pub(crate) const fn ascending(sort: &'static str, id: &'static str) -> Self {
        Self {
            sort,
            id,
            descending: false,
        }
    }

    pub(crate) const fn descending(sort: &'static str, id: &'static str) -> Self {
        Self {
            sort,
            id,
            descending: true,
        }
    }

    /// Resumes strictly after the cursor's `(sort, id)`, when there is one.
    pub(crate) fn push_after(
        self,
        builder: &mut QueryBuilder<Sqlite>,
        prefix: &str,
        after: &Option<(String, String)>,
    ) {
        if let Some((sort_value, id_value)) = after {
            let op = if self.descending { "<" } else { ">" };
            builder
                .push(format!("{prefix}({}, {}) {op} (", self.sort, self.id))
                .push_bind(sort_value.clone())
                .push(", ")
                .push_bind(id_value.clone())
                .push(")");
        }
    }

    pub(crate) fn push_order(self, builder: &mut QueryBuilder<Sqlite>, limit: i64) {
        let dir = if self.descending { "DESC" } else { "ASC" };
        builder
            .push(format!(
                " ORDER BY {} {dir}, {} {dir} LIMIT ",
                self.sort, self.id
            ))
            .push_bind(limit);
    }

    /// Cursor predicate, matching order, and one look-ahead row that tells
    /// whether a next page exists.
    pub(crate) fn push_page(
        self,
        builder: &mut QueryBuilder<Sqlite>,
        prefix: &str,
        after: &Option<(String, String)>,
        limit: i64,
    ) {
        self.push_after(builder, prefix, after);
        self.push_order(builder, limit + 1);
    }
}

/// The order every list shares unless its contract says otherwise.
pub(crate) const BY_CREATED: Keyset = Keyset::ascending("created_at", "id");

pub(crate) fn split_page<T>(
    mut items: Vec<T>,
    limit: i64,
    encode: impl Fn(&T) -> String,
) -> Page<T> {
    let limit = limit as usize;
    if items.len() > limit {
        items.truncate(limit);
        let cursor = encode(items.last().expect("page limit is at least one"));
        Page {
            items,
            next_cursor: Some(cursor),
        }
    } else {
        Page {
            items,
            next_cursor: None,
        }
    }
}

// Per-process MAC key: a restarted process invalidates outstanding cursors (clients refetch
// page 1); step 007 may move this to persisted identity material.
static CURSOR_KEY: OnceLock<[u8; 32]> = OnceLock::new();

fn cursor_key() -> &'static [u8; 32] {
    CURSOR_KEY.get_or_init(|| {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).expect("system RNG is available");
        key
    })
}

// HMAC-SHA256 per RFC 4231 (the hmac crate pairs with sha2 0.11, not the pinned 0.10.9).
fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner_key = block;
    let mut outer_key = block;
    for byte in &mut inner_key {
        *byte ^= 0x36;
    }
    for byte in &mut outer_key {
        *byte ^= 0x5c;
    }
    let mut inner = Sha256::new();
    inner.update(inner_key);
    inner.update(message);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_key);
    outer.update(inner_digest);
    let mut tag = [0u8; 32];
    tag.copy_from_slice(&outer.finalize());
    tag
}

// base64url JSON of sort tuple, endpoint, filter fingerprint and MAC (plan/07).
#[derive(Serialize)]
struct CursorBody {
    /// Cursor format version.
    v: u8,
    /// Endpoint name bound into the MAC.
    e: String,
    /// Filter fingerprint bound into the MAC.
    f: String,
    /// Keyset sort column value (created_at).
    c: String,
    /// Keyset tiebreaker value (id).
    i: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CursorPayload {
    /// Cursor format version.
    v: u8,
    /// Endpoint name bound into the MAC.
    e: String,
    /// Filter fingerprint bound into the MAC.
    f: String,
    /// Keyset sort column value (created_at).
    c: String,
    /// Keyset tiebreaker value (id).
    i: String,
    /// HMAC over the other fields.
    m: String,
}

fn cursor_mac(body: &CursorBody) -> String {
    // A struct of plain strings cannot fail to serialize.
    let json = serde_json::to_vec(body).expect("cursor body serializes");
    URL_SAFE_NO_PAD.encode(hmac_sha256(cursor_key(), &json))
}

pub(crate) fn encode_cursor(endpoint: &str, filter: &str, created_at: &str, id: &str) -> String {
    let body = CursorBody {
        v: 1,
        e: endpoint.to_string(),
        f: filter.to_string(),
        c: created_at.to_string(),
        i: id.to_string(),
    };
    let payload = CursorPayload {
        v: body.v,
        e: body.e.clone(),
        f: body.f.clone(),
        c: body.c.clone(),
        i: body.i.clone(),
        m: cursor_mac(&body),
    };
    // A struct of plain strings cannot fail to serialize.
    let json = serde_json::to_vec(&payload).expect("cursor payload serializes");
    URL_SAFE_NO_PAD.encode(json)
}

pub(crate) fn decode_cursor(
    cursor: &str,
    endpoint: &str,
    filter: &str,
) -> Result<(String, String), DomainError> {
    let invalid = |reason: &str| DomainError::InvalidCursor(reason.to_string());
    let (created_at, id) = verify_cursor(cursor, endpoint, filter)?;
    let created_at =
        parse_ts("cursor.c", &created_at).map_err(|_| invalid("malformed sort timestamp"))?;
    let id = Uuid::parse_str(&id).map_err(|_| invalid("malformed sort id"))?;
    Ok((format_ts(&created_at), id.to_string()))
}

// Events sort on the integer rowid alone, so their cursor carries an empty
// sort column and a decimal tiebreaker instead of a (created_at, uuid) tuple.
pub(crate) fn encode_rowid_cursor(
    endpoint: &str,
    filter: &str,
    id: crate::model::EventId,
) -> String {
    encode_cursor(endpoint, filter, "", &id.to_string())
}

pub(crate) fn decode_rowid_cursor(
    cursor: &str,
    endpoint: &str,
    filter: &str,
) -> Result<crate::model::EventId, DomainError> {
    let invalid = |reason: &str| DomainError::InvalidCursor(reason.to_string());
    let (created_at, id) = verify_cursor(cursor, endpoint, filter)?;
    if !created_at.is_empty() {
        return Err(invalid("malformed sort tuple"));
    }
    let id: crate::model::EventId = id.parse().map_err(|_| invalid("malformed sort id"))?;
    if id < 1 {
        return Err(invalid("malformed sort id"));
    }
    Ok(id)
}

// MAC, version, endpoint and filter verification shared by both cursor shapes;
// returns the raw (c, i) sort tuple for the caller to parse.
fn verify_cursor(
    cursor: &str,
    endpoint: &str,
    filter: &str,
) -> Result<(String, String), DomainError> {
    let invalid = |reason: &str| DomainError::InvalidCursor(reason.to_string());
    let bytes = URL_SAFE_NO_PAD
        .decode(cursor)
        .map_err(|_| invalid("malformed base64url"))?;
    let payload: CursorPayload =
        serde_json::from_slice(&bytes).map_err(|_| invalid("malformed payload"))?;
    // deny_unknown_fields plus the MAC: hand-built or edited payloads cannot pass verification.
    let body = CursorBody {
        v: payload.v,
        e: payload.e.clone(),
        f: payload.f.clone(),
        c: payload.c.clone(),
        i: payload.i.clone(),
    };
    let expected = URL_SAFE_NO_PAD
        .decode(cursor_mac(&body))
        .expect("cursor mac is valid base64url");
    let found = URL_SAFE_NO_PAD
        .decode(&payload.m)
        .map_err(|_| invalid("malformed mac"))?;
    if found.len() != expected.len() || !bool::from(expected.ct_eq(&found)) {
        return Err(invalid("mac mismatch"));
    }
    if payload.v != 1 {
        return Err(invalid("unsupported version"));
    }
    if payload.e != endpoint {
        return Err(invalid("endpoint mismatch"));
    }
    if payload.f != filter {
        return Err(invalid("filter mismatch"));
    }
    Ok((payload.c, payload.i))
}

#[cfg(test)]
mod tests;
