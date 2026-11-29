pub(crate) mod claims;
pub(crate) mod context;
pub(crate) mod graph;
pub(crate) mod hierarchy;
pub(crate) mod history;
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
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip_their_sort_tuple() {
        let id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
        let filter = projects_filter(false);
        let cursor = encode_cursor("listProjects", &filter, "2026-09-14T00:00:00.000Z", &id);
        let (created_at, decoded_id) = decode_cursor(&cursor, "listProjects", &filter).unwrap();
        assert_eq!(created_at, "2026-09-14T00:00:00.000Z");
        assert_eq!(decoded_id, id);
    }

    #[test]
    fn cursors_reject_endpoint_and_filter_mismatches() {
        let id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
        let cursor = encode_cursor(
            "listProjects",
            &projects_filter(false),
            "2026-09-14T00:00:00.000Z",
            &id,
        );
        assert!(matches!(
            decode_cursor(&cursor, "listGoals", &projects_filter(false)),
            Err(DomainError::InvalidCursor(_))
        ));
        assert!(matches!(
            decode_cursor(&cursor, "listProjects", &projects_filter(true)),
            Err(DomainError::InvalidCursor(_))
        ));
    }

    #[test]
    fn hmac_matches_rfc_4231_vectors() {
        let hex = |tag: [u8; 32]| tag.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(
            hex(hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Key longer than the 64-byte block is hashed first.
        assert_eq!(
            hex(hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn tampered_cursors_are_invalid() {
        let id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
        let filter = projects_filter(false);
        let cursor = encode_cursor("listProjects", &filter, "2026-09-14T00:00:00.000Z", &id);

        // A valid cursor with a forged-but-valid sort tuple fails MAC verification.
        let bytes = URL_SAFE_NO_PAD.decode(&cursor).unwrap();
        let mut payload: CursorPayload = serde_json::from_slice(&bytes).unwrap();
        payload.c = "2026-09-15T00:00:00.000Z".to_string();
        payload.i = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
        let forged = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap());

        // Flip the last MAC character without recomputing the MAC.
        let mut payload: CursorPayload = serde_json::from_slice(&bytes).unwrap();
        let mut mac = payload.m.clone().into_bytes();
        *mac.last_mut().unwrap() ^= 0x01;
        payload.m = String::from_utf8(mac).unwrap();
        let flipped = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap());

        // Truncate the MAC by one character.
        let mut payload: CursorPayload = serde_json::from_slice(&bytes).unwrap();
        payload.m.pop();
        let truncated = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap());

        for tampered in [
            "not base64url!".to_string(),
            URL_SAFE_NO_PAD.encode(b"{\"v\":1}"),
            URL_SAFE_NO_PAD.encode(b"plain text"),
            format!("{cursor}=="),
            cursor.chars().rev().collect::<String>(),
            forged,
            flipped,
            truncated,
        ] {
            assert!(matches!(
                decode_cursor(&tampered, "listProjects", &filter),
                Err(DomainError::InvalidCursor(_))
            ));
        }
    }

    #[test]
    fn rowid_cursors_round_trip_their_id() {
        let filter = "project=p&resource=none";
        let cursor = encode_rowid_cursor("listHistory", filter, 42);
        assert_eq!(
            decode_rowid_cursor(&cursor, "listHistory", filter).unwrap(),
            42
        );
        assert!(matches!(
            decode_rowid_cursor(&cursor, "listProjects", filter),
            Err(DomainError::InvalidCursor(_))
        ));
        assert!(matches!(
            decode_rowid_cursor(&cursor, "listHistory", "project=p&resource=other"),
            Err(DomainError::InvalidCursor(_))
        ));
    }

    #[test]
    fn rowid_and_uuid_cursors_do_not_cross_decode() {
        let filter = "project=p&resource=none";
        let rowid_cursor = encode_rowid_cursor("listHistory", filter, 7);
        assert!(matches!(
            decode_cursor(&rowid_cursor, "listHistory", filter),
            Err(DomainError::InvalidCursor(_))
        ));
        let id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
        let uuid_cursor = encode_cursor("listHistory", filter, "2026-09-14T00:00:00.000Z", &id);
        assert!(matches!(
            decode_rowid_cursor(&uuid_cursor, "listHistory", filter),
            Err(DomainError::InvalidCursor(_))
        ));
    }

    #[test]
    fn rowid_cursors_reject_non_positive_ids() {
        let filter = "project=p&resource=none";
        for bad in ["0", "-3", "abc", ""] {
            let cursor = encode_cursor("listHistory", filter, "", bad);
            assert!(matches!(
                decode_rowid_cursor(&cursor, "listHistory", filter),
                Err(DomainError::InvalidCursor(_))
            ));
        }
    }

    #[test]
    fn split_page_truncates_and_encodes_the_last_returned_item() {
        let page = split_page(vec![1, 2, 3, 4], 3, |n| format!("cursor-{n}"));
        assert_eq!(page.items, vec![1, 2, 3]);
        assert_eq!(page.next_cursor.as_deref(), Some("cursor-3"));
    }

    #[test]
    fn split_page_omits_next_cursor_when_exhausted() {
        let page = split_page(vec![1, 2, 3], 3, |n| format!("cursor-{n}"));
        assert_eq!(page.items, vec![1, 2, 3]);
        assert_eq!(page.next_cursor, None);
    }

    #[test]
    fn limits_default_and_reject_out_of_range_values() {
        let params = |limit| ListParams {
            limit,
            cursor: None,
            include_archived: false,
        };
        assert_eq!(effective_limit(&params(None)).unwrap(), 50);
        assert_eq!(effective_limit(&params(Some(1))).unwrap(), 1);
        assert_eq!(effective_limit(&params(Some(200))).unwrap(), 200);
        for out_of_range in [0, 201] {
            assert!(matches!(
                effective_limit(&params(Some(out_of_range))),
                Err(DomainError::Validation { field: "limit", .. })
            ));
        }
    }

    async fn late_page_plan(keyset: Keyset, select: &str) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let clock = crate::storage::testing::test_clock();
        let options = crate::storage::testing::store_options(dir.path(), "shepherd.db", clock);
        let store = crate::storage::open(options).await.unwrap();
        let mut builder = QueryBuilder::<Sqlite>::new(format!("EXPLAIN QUERY PLAN {select}"));
        let after = Some((
            "2026-09-14T00:00:00.000Z".to_string(),
            Uuid::nil().to_string(),
        ));
        keyset.push_page(&mut builder, " AND ", &after, 50);
        let rows: Vec<(i64, i64, i64, String)> = builder
            .build_query_as()
            .fetch_all(store.pool())
            .await
            .unwrap();
        rows.into_iter().map(|row| row.3).collect()
    }

    #[tokio::test]
    async fn late_pages_seek_the_index_instead_of_rescanning() {
        let plan = late_page_plan(
            BY_CREATED,
            "SELECT id FROM tasks WHERE project_id = 'p' AND archived = 0",
        )
        .await;
        assert!(
            plan.iter().any(|step| step.contains("tasks_project_page")
                && step.contains("(created_at,id)>(?,?)")),
            "{plan:?}"
        );
        assert!(
            !plan.iter().any(|step| step.contains("TEMP B-TREE")),
            "{plan:?}"
        );

        let plan = late_page_plan(
            Keyset::ascending("acquired_at", "id"),
            "SELECT id FROM claims WHERE project_id = 'p'",
        )
        .await;
        assert!(
            plan.iter().any(|step| step.contains("claims_project_page")
                && step.contains("(acquired_at,id)>(?,?)")),
            "{plan:?}"
        );
        assert!(
            !plan.iter().any(|step| step.contains("TEMP B-TREE")),
            "{plan:?}"
        );

        let plan = late_page_plan(
            Keyset::descending("ended_at", "id"),
            "SELECT id FROM sessions WHERE task_id = 't'",
        )
        .await;
        assert!(
            plan.iter()
                .any(|step| step.contains("sessions_task") && step.contains("(ended_at,id)<(?,?)")),
            "{plan:?}"
        );
        assert!(
            !plan.iter().any(|step| step.contains("TEMP B-TREE")),
            "{plan:?}"
        );
    }
}
