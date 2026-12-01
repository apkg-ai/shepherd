//! Request decoding that refuses unknown keys. The generated types ignore them,
//! so a typo would vanish here instead of reaching the daemon's 422.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Parses exactly one JSON document into `T`; errors name each dropped key by its JSON path.
pub fn from_str<T: DeserializeOwned>(raw: &str) -> Result<T, String> {
    let mut unknown = Vec::new();
    let mut json = serde_json::Deserializer::from_str(raw);
    let body = serde_ignored::deserialize(&mut json, |path| record(&mut unknown, &path))
        .and_then(|body| json.end().map(|()| body))
        .map_err(|err| err.to_string())?;
    refuse(unknown).map(|()| body)
}

/// Converts an already-parsed value into `T`; errors name each dropped key by its JSON path.
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    let mut unknown = Vec::new();
    let body = serde_ignored::deserialize(value, |path| record(&mut unknown, &path))
        .map_err(|err| err.to_string())?;
    refuse(unknown).map(|()| body)
}

fn record(unknown: &mut Vec<String>, path: &serde_ignored::Path) {
    unknown.push(format!("`{}`", dotted(path)));
}

fn refuse(unknown: Vec<String>) -> Result<(), String> {
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(format!("not in the contract: {}", unknown.join(", ")))
    }
}

/// The JSON path as written in the input: Option and newtype hops are not keys.
fn dotted(path: &serde_ignored::Path) -> String {
    use serde_ignored::Path;
    match path {
        Path::Root => String::new(),
        Path::Map { parent, key } => match dotted(parent) {
            prefix if prefix.is_empty() => key.clone(),
            prefix => format!("{prefix}.{key}"),
        },
        Path::Seq { parent, index } => format!("{}[{index}]", dotted(parent)),
        Path::Some { parent }
        | Path::NewtypeStruct { parent }
        | Path::NewtypeVariant { parent } => dotted(parent),
    }
}

#[cfg(test)]
mod tests;
