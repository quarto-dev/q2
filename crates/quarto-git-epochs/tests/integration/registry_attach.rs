use crate::support::read_fixture_json;
use quarto_git_epochs::registry::{
    Entry, RegistryOp, RegistryView, needs_reevaluation, parse_key, plan_relabel,
    plan_repair_attached,
};

fn apply(v: &RegistryView, ops: &[RegistryOp]) -> Vec<Entry> {
    let mut entries = v.entries.clone();
    for op in ops {
        match op {
            RegistryOp::Put { key, generation } => {
                let p = parse_key(key).unwrap();
                entries.retain(|e| !(e.path == p.path && e.blob == p.blob && e.doc == p.doc));
                entries.push(Entry {
                    path: p.path,
                    blob: p.blob,
                    doc: p.doc,
                    generation: *generation,
                });
            }
            RegistryOp::Delete { key } => {
                let p = parse_key(key).unwrap();
                entries.retain(|e| !(e.path == p.path && e.blob == p.blob && e.doc == p.doc));
            }
            RegistryOp::Retire { .. } => panic!("unexpected retire"),
        }
    }
    entries.sort_by(|a, b| (&a.path, &a.blob, &a.doc).cmp(&(&b.path, &b.blob, &b.doc)));
    entries
}

#[test]
fn every_fixture_row() {
    let rows = read_fixture_json("decision-tables/registry-attach.json");
    let rows = rows.as_array().unwrap();
    assert!(rows.len() >= 10);
    for r in rows {
        let id = r["id"].as_str().unwrap();
        let entries: Vec<Entry> = serde_json::from_value(r["entries"].clone()).unwrap();
        let v = RegistryView {
            entries,
            retired: vec![],
        };
        let a = &r["args"];
        let s = |k: &str| a[k].as_str().unwrap().to_string();
        let expected = &r["expected"];
        let sorted = |mut e: Vec<Entry>| {
            e.sort_by(|a, b| (&a.path, &a.blob, &a.doc).cmp(&(&b.path, &b.blob, &b.doc)));
            e
        };
        match r["op"].as_str().unwrap() {
            "repair" => {
                // A null `attachBlob` is an attachment with no key to repair (a TypeScript state). The Rust
                // function takes a `&str`, and its caller makes the same "no attach blob, no repair" decision
                // before calling, so the row asserts only that nothing is expected.
                if a["attachBlob"].is_null() {
                    assert!(expected["entries"].as_array().unwrap().is_empty(), "{id}");
                    continue;
                }
                let ops = plan_repair_attached(
                    &v,
                    &s("path"),
                    &s("attachBlob"),
                    &s("currentBlob"),
                    &s("doc"),
                    a["generation"].as_i64().unwrap(),
                );
                let want: Vec<Entry> = serde_json::from_value(expected["entries"].clone()).unwrap();
                assert_eq!(apply(&v, &ops), sorted(want), "{id}");
            }
            "relabel" => {
                let plan = plan_relabel(&v, &s("path"), &s("oldBlob"), &s("newBlob"), &s("doc"));
                let want: Vec<Entry> = serde_json::from_value(expected["entries"].clone()).unwrap();
                let after = apply(&v, &plan.ops);
                assert_eq!(after, sorted(want), "{id}");
                assert_eq!(
                    plan.generation,
                    expected["registeredGeneration"].as_i64(),
                    "{id}: generation"
                );
            }
            "needsReevaluation" => {
                assert_eq!(
                    needs_reevaluation(&v, &s("path"), &s("attachedDoc"), &s("blob")),
                    expected.as_bool().unwrap(),
                    "{id}"
                );
            }
            other => panic!("{id}: unknown op {other}"),
        }
    }
}

#[test]
fn relabel_of_equal_blobs_plans_nothing() {
    let v = RegistryView::default();
    let p = plan_relabel(&v, "a.qmd", "b1", "b1", "docA");
    assert!(p.ops.is_empty());
    assert_eq!(p.generation, None);
}
