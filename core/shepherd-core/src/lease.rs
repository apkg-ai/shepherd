use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

const LEASE_TOKEN_BYTES: usize = 32;

pub fn generate_lease_token() -> String {
    let mut bytes = [0u8; LEASE_TOKEN_BYTES];
    getrandom::fill(&mut bytes).expect("system RNG is available");
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn lease_hash(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

pub fn verify_lease(provided_token: &str, stored_hash: &str) -> bool {
    let computed = lease_hash(provided_token);
    computed.as_bytes().ct_eq(stored_hash.as_bytes()).into()
}

#[cfg(test)]
mod tests;
