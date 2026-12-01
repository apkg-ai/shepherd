use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Replay AAD component. serde_json's default map is key-ordered, so the body
/// serialization is already canonical.
pub fn canonical_request_hash(method: &str, path: &str, body: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(method.as_bytes());
    hasher.update(b"\n");
    hasher.update(path.as_bytes());
    hasher.update(b"\n");
    hasher.update(body.to_string().as_bytes());
    URL_SAFE_NO_PAD.encode(hasher.finalize())
}

/// Replay hash of a top-level JSON object too large to hold in memory. Each
/// member gets its own digest as it streams, so member order and whitespace
/// never change the result, while any change to a parsed value does.
pub struct StreamingRequestHash {
    prefix: Sha256,
    members: BTreeMap<String, Sha256>,
}

impl StreamingRequestHash {
    pub fn new(method: &str, path: &str) -> Self {
        let mut prefix = Sha256::new();
        prefix.update(method.as_bytes());
        prefix.update(b"\n");
        prefix.update(path.as_bytes());
        prefix.update(b"\n");
        Self {
            prefix,
            members: BTreeMap::new(),
        }
    }

    /// A member whose value is not an array.
    pub fn value(&mut self, member: &str, value: &Value) {
        let mut digest = Sha256::new_with_prefix(b"v");
        digest.update(value.to_string().as_bytes());
        self.members.insert(member.to_owned(), digest);
    }

    /// Opens an array member; its elements follow through [`Self::element`].
    pub fn array(&mut self, member: &str) {
        self.members
            .insert(member.to_owned(), Sha256::new_with_prefix(b"a"));
    }

    pub fn element(&mut self, member: &str, value: &Value) {
        let digest = self
            .members
            .entry(member.to_owned())
            .or_insert_with(|| Sha256::new_with_prefix(b"a"));
        digest.update(value.to_string().as_bytes());
        digest.update(b"\n");
    }

    pub fn finish(self) -> String {
        let mut hasher = self.prefix;
        for (member, digest) in self.members {
            hasher.update(member.as_bytes());
            hasher.update(b"\0");
            hasher.update(digest.finalize());
        }
        URL_SAFE_NO_PAD.encode(hasher.finalize())
    }
}

#[cfg(test)]
mod tests;
