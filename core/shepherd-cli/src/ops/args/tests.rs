use shepherd_client::types::EntityStatus;

use super::*;

#[test]
fn contract_enums_parse_from_their_wire_spelling() {
    assert_eq!(wire::<EntityStatus>("open").unwrap(), EntityStatus::Open);
    let err = wire::<EntityStatus>("bogus").unwrap_err();
    assert!(err.contains("bogus"), "{err}");
}
