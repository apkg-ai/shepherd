//! Human-readable output: one generic layout for every response shape.

use serde_json::{Map, Value};

const COLUMNS: [&str; 7] = [
    "id", "title", "name", "label", "status", "phase", "revision",
];
const MAX_CELL: usize = 60;

/// Stored text reaches the terminal here, so control characters other than line breaks are escaped.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' => c.to_string(),
            c if c.is_control() => c.escape_unicode().to_string(),
            c => c.to_string(),
        })
        .collect()
}

pub fn human(value: &Value) -> String {
    match value {
        Value::Object(map) => match map.get("items") {
            Some(Value::Array(items)) => page(items, map.get("next_cursor")),
            _ => fields(map, "").join("\n"),
        },
        other => text(other),
    }
}

fn page(items: &[Value], next_cursor: Option<&Value>) -> String {
    let columns: Vec<&str> = COLUMNS
        .into_iter()
        .filter(|column| items.iter().any(|item| item.get(column).is_some()))
        .collect();
    let mut lines = if items.is_empty() {
        vec!["(no items)".to_string()]
    } else if columns.is_empty() {
        items
            .iter()
            .map(|item| printable(&item.to_string()))
            .collect()
    } else {
        table(items, &columns)
    };
    if let Some(Value::String(cursor)) = next_cursor {
        lines.push(format!("next cursor: {}", printable(cursor)));
    }
    lines.join("\n")
}

fn table(items: &[Value], columns: &[&str]) -> Vec<String> {
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|item| {
            columns
                .iter()
                .map(|column| item.get(column).map(cell).unwrap_or_default())
                .collect()
        })
        .collect();
    let widths: Vec<usize> = (0..columns.len())
        .map(|n| {
            rows.iter()
                .map(|row| row[n].chars().count())
                .chain([columns[n].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let header: Vec<String> = columns.iter().map(|column| column.to_string()).collect();
    std::iter::once(&header)
        .chain(&rows)
        .map(|row| {
            row.iter()
                .zip(&widths)
                .map(|(value, width)| format!("{value:<width$}"))
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end()
                .to_string()
        })
        .collect()
}

fn cell(value: &Value) -> String {
    let full = text(value);
    match full.char_indices().nth(MAX_CELL) {
        Some((end, _)) => format!("{}…", &full[..end]),
        None => full,
    }
}

/// `key: value` lines with dotted nested keys; eligibility reasons print one message per line.
fn fields(map: &Map<String, Value>, prefix: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for (key, value) in map {
        let key = format!("{prefix}{}", printable(key));
        match value {
            Value::Object(inner) => lines.extend(fields(inner, &format!("{key}."))),
            Value::Array(items)
                if !items.is_empty() && items.iter().all(|item| item.get("message").is_some()) =>
            {
                lines.extend(
                    items
                        .iter()
                        .map(|item| format!("{key}: - {}", text(&item["message"]))),
                );
            }
            Value::Array(items) if items.iter().any(Value::is_object) => {
                lines.push(format!("{key}: ({} items)", items.len()));
            }
            other => lines.push(format!("{key}: {}", text(other))),
        }
    }
    lines
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => printable(&s.replace('\n', " ")),
        Value::Null => "-".to_string(),
        Value::Array(items) if items.is_empty() => "-".to_string(),
        Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests;
