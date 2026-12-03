use crate::support::read_fixture_json;
use quarto_git_epochs::decide::plain_commits;

#[test]
fn every_fixture_row() {
    let rows = read_fixture_json("decision-tables/plain-commits.json");
    let rows = rows.as_array().unwrap();
    assert!(rows.len() >= 8);
    for r in rows {
        let log: Vec<String> = serde_json::from_value(r["reflog"].clone()).unwrap();
        assert_eq!(
            plain_commits(Some(&log)),
            r["expected"].as_bool().unwrap(),
            "{}",
            r["id"]
        );
    }
}

#[test]
fn no_reflog_is_false() {
    assert!(!plain_commits(None));
}
