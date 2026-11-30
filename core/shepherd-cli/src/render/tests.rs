use serde_json::json;

use super::*;

#[test]
fn pages_render_the_known_columns_present_and_the_next_cursor() {
    let page = json!({
        "items": [
            { "id": "a", "title": "First", "status": "open", "revision": 1, "extra": "x" },
            { "id": "bb", "title": "Second", "status": "done", "revision": 12 },
        ],
        "next_cursor": "c2",
    });
    assert_eq!(
        human(&page),
        "id  title   status  revision\n\
         a   First   open    1\n\
         bb  Second  done    12\n\
         next cursor: c2"
    );
}

#[test]
fn empty_pages_and_unknown_shapes_still_render() {
    assert_eq!(human(&json!({ "items": [] })), "(no items)");
    assert_eq!(human(&json!({ "items": [{ "x": 1 }] })), "{\"x\":1}");
}

#[test]
fn long_cells_are_truncated_on_a_character_boundary() {
    let title = "é".repeat(MAX_CELL + 5);
    let rendered = human(&json!({ "items": [{ "title": title }] }));
    let cell = rendered.lines().nth(1).unwrap();
    assert_eq!(cell, format!("{}…", "é".repeat(MAX_CELL)));
}

#[test]
fn resources_render_as_dotted_key_value_lines() {
    let task = json!({
        "id": "t",
        "description": "two\nlines",
        "settings": { "plan_review": "human" },
        "archives": [],
        "labels": ["a", "b"],
        "blocks": [{ "id": "b1" }],
        "reasons": [{ "message": "waiting on A" }, { "message": "unclaimed" }],
        "parent": null,
    });
    assert_eq!(
        human(&task),
        "archives: -\n\
         blocks: (1 items)\n\
         description: two lines\n\
         id: t\n\
         labels: a, b\n\
         parent: -\n\
         reasons: - waiting on A\n\
         reasons: - unclaimed\n\
         settings.plan_review: human"
    );
}

#[test]
fn scalars_render_as_text() {
    assert_eq!(human(&json!("plain")), "plain");
    assert_eq!(human(&json!(true)), "true");
}
