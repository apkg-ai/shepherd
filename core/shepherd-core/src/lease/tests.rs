use super::*;

#[test]
fn generated_tokens_are_32_random_bytes_base64url() {
    let first = generate_lease_token();
    let second = generate_lease_token();
    assert_ne!(first, second);
    let decoded = URL_SAFE_NO_PAD.decode(&first).unwrap();
    assert_eq!(decoded.len(), LEASE_TOKEN_BYTES);
}

#[test]
fn lease_hash_is_deterministic_sha256() {
    let token = generate_lease_token();
    let hash = lease_hash(&token);
    assert_eq!(hash, lease_hash(&token));
    assert_ne!(hash, lease_hash("different-token"));
}

#[test]
fn verify_lease_accepts_correct_and_rejects_wrong() {
    let token = generate_lease_token();
    let hash = lease_hash(&token);
    assert!(verify_lease(&token, &hash));
    assert!(!verify_lease("wrong-token", &hash));
    assert!(!verify_lease(&token, "wrong-hash"));
}
