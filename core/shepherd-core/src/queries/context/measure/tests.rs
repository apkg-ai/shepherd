use super::*;

#[test]
fn budget_fill_cuts_items_then_sections_deterministically() {
    let path_a = vec!["/a".to_string()];
    let path_b = vec!["/b".to_string(), "/b2".to_string()];
    let mut fill = BudgetFill {
        remaining: 20,
        open: true,
        truncated: false,
        continuation_paths: Vec::new(),
    };

    // Three 9-byte items (8 serialized + separator): the third exceeds the
    // 20-byte budget and closes every lower-priority section.
    let items = vec![
        "xxxxxx".to_string(),
        "yyyyyy".to_string(),
        "zzzzzz".to_string(),
    ];
    let kept = fill.take(items, 10, &path_a).unwrap();
    assert_eq!(kept.len(), 2);
    assert!(!fill.open);
    assert!(fill.truncated);
    let lower = fill.take(vec!["a".to_string()], 10, &path_b).unwrap();
    assert!(lower.is_empty());
    assert_eq!(fill.continuation_paths, vec!["/a", "/b", "/b2"]);

    // A count-cap cut keeps lower sections open and deduplicates paths.
    let mut fill = BudgetFill {
        remaining: 1_000,
        open: true,
        truncated: false,
        continuation_paths: Vec::new(),
    };
    let kept = fill
        .take(vec!["a".to_string(), "b".to_string()], 1, &path_a)
        .unwrap();
    assert_eq!(kept, vec!["a".to_string()]);
    assert!(fill.open);
    let kept = fill
        .take(vec!["c".to_string(), "d".to_string()], 1, &path_a)
        .unwrap();
    assert_eq!(kept, vec!["c".to_string()]);
    assert_eq!(fill.continuation_paths, vec!["/a"]);
    assert!(fill.truncated);

    // Nothing to cut: no flag, no paths.
    let mut fill = BudgetFill {
        remaining: 1_000,
        open: true,
        truncated: false,
        continuation_paths: Vec::new(),
    };
    fill.take(vec!["a".to_string()], 10, &path_a).unwrap();
    assert!(!fill.truncated);
    assert!(fill.continuation_paths.is_empty());
}
