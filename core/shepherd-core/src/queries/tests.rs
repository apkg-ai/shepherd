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
        plan.iter()
            .any(|step| step.contains("tasks_project_page")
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
        plan.iter()
            .any(|step| step.contains("claims_project_page")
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
