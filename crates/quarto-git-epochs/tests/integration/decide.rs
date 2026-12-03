use crate::support::read_fixture_json;
use quarto_git_epochs::decide::{DecideAction, DecideInput, decide};
use quarto_git_epochs::vocabulary::EventKind;
use serde_json::Value;

#[derive(serde::Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Expected {
    row: String,
    action: Option<DecideAction>,
    event: Option<EventKind>,
    arrive_if_canonical_elsewhere: Option<bool>,
}

#[test]
fn every_fixture_row() {
    let rows = read_fixture_json("decision-tables/decide.json");
    let rows = rows.as_array().unwrap();
    assert!(rows.len() >= 20);
    for r in rows {
        let id = r["id"].as_str().unwrap().to_string();
        let mut obj = r.as_object().unwrap().clone();
        obj.remove("id");
        let expected: Expected = serde_json::from_value(obj.remove("expected").unwrap()).unwrap();
        let input: DecideInput = serde_json::from_value(Value::Object(obj)).unwrap();
        let got = decide(&input);
        let row = got.map_or("-", |o| o.row.as_str());
        assert_eq!(row, expected.row, "{id}: row");
        if let Some(o) = got {
            assert_eq!(Some(o.action), expected.action, "{id}: action");
            assert_eq!(o.event, expected.event, "{id}: event");
            if let Some(a) = expected.arrive_if_canonical_elsewhere {
                assert_eq!(o.arrive_if_canonical_elsewhere, a, "{id}: arrive");
            } else {
                assert!(!o.arrive_if_canonical_elsewhere, "{id}: arrive unset");
            }
        }
    }
}
