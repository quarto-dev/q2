use crate::support::read_fixture_json;
use quarto_git_epochs::arrival::{ArrivalAction, ArrivalCaseInput, ArrivalCaseKind, arrival_case};
use quarto_git_epochs::vocabulary::EventKind;
use serde_json::Value;

#[derive(serde::Deserialize)]
struct Expected {
    case: ArrivalCaseKind,
    action: ArrivalAction,
    event: Option<EventKind>,
}

#[test]
fn every_fixture_row() {
    let rows = read_fixture_json("decision-tables/arrival-cases.json");
    let rows = rows.as_array().unwrap();
    assert!(rows.len() >= 17);
    for r in rows {
        let id = r["id"].as_str().unwrap().to_string();
        let mut obj = r.as_object().unwrap().clone();
        obj.remove("id");
        let e: Expected = serde_json::from_value(obj.remove("expected").unwrap()).unwrap();
        let input: ArrivalCaseInput = serde_json::from_value(Value::Object(obj)).unwrap();
        let out = arrival_case(&input);
        assert_eq!(out.case, e.case, "{id}: case");
        assert_eq!(out.action, e.action, "{id}: action");
        assert_eq!(out.event, e.event, "{id}: event");
    }
}
