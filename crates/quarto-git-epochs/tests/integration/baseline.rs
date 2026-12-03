use crate::support::read_fixture_json;
use quarto_git_epochs::arrival::Kind;
use quarto_git_epochs::baseline::disk_eq_synced;

#[test]
fn every_fixture_row() {
    let rows = read_fixture_json("decision-tables/baseline.json");
    let rows = rows.as_array().unwrap();
    assert!(rows.len() >= 5);
    for r in rows {
        let id = r["id"].as_str().unwrap();
        let kind: Kind = serde_json::from_value(r["kind"].clone()).unwrap();
        let disk = r["disk"].as_str().unwrap();
        let bytes = match kind {
            Kind::Text => disk.as_bytes().to_vec(),
            Kind::Binary => hex::decode(disk).unwrap(),
        };
        let hash = r["checkpointHash"].as_str().unwrap();
        assert_eq!(
            disk_eq_synced(&bytes, kind, hash),
            r["expected"]["diskEqSynced"].as_bool().unwrap(),
            "{id}"
        );
    }
}

#[test]
fn binary_accepts_a_bare_hex_checkpoint() {
    use sha2::{Digest, Sha256};
    let bytes = [0u8, 1, 2, 255];
    let bare = hex::encode(Sha256::digest(bytes));
    assert!(disk_eq_synced(&bytes, Kind::Binary, &bare));
    assert!(!disk_eq_synced(&bytes[..3], Kind::Binary, &bare));
}
