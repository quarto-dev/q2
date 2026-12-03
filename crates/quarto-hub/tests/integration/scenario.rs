//! The Rust interpreter for the shared JSON scenarios (GS-5). It plays the step lists in
//! `ts-packages/quarto-git-epochs/fixtures/scenarios` through the hub rig (`support::Rig`): a real in-process
//! `HubContext` (watcher off) over a temporary git repository. It checks document text, disk text, and the
//! pointer (the index's document id for a path).
//!
//! The hub has no restart harness, no storage wrapper, and no buffers (decision BT), so a scenario with an
//! untagged **extension-only** step is skipped as a whole, with a reason that names the step kind. Steps tagged
//! `peer: clone` (or `owner`) are skipped as steps.
//!
//! `expect.rows` is checked against the hub's test-only row log (`GitTestHooks.rows`): before each step the log is
//! cleared, and after the step (and its settle) every listed `(path, row)` must equal the last group. A step
//! whose listed rows are all `-` passes on an empty log; any other expectation on an empty log fails with "no
//! decision ran".

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use automerge::{Automerge, ROOT, transaction::Transactable};
use quarto_git_epochs::registry::doc as regdoc;
use quarto_git_epochs::registry::{self, RegistryOp};
use quarto_hub::sync::DiskWritePolicy;
use serde_json::Value;
use tempfile::TempDir;

use super::support::{Rig, git};

/// Step kinds only the extension (clone peer) can run (`EXTENSION_ONLY_STEPS` in `fixtures.test.ts`).
pub const EXTENSION_ONLY_STEPS: [&str; 8] = [
    "restart",
    "kill",
    "bufferOpen",
    "bufferType",
    "bufferSave",
    "bufferClose",
    "bufferRevert",
    "bufferOverwrite",
];

/// Keys of a step that are not its kind.
const META_KEYS: [&str; 3] = ["peer", "expect", "expectFail"];

/// Steps whose `expect.rows` the hub cannot meet yet, as `(step prefix, enabling plan)`. The `git stash pop` of
/// `stash-and-pop` writes no reflog entry, so `apply_decision`'s early return treats its decision as quiet and logs
/// no row; GS-6a-2 replaces that return and removes this entry.
const ROW_GAPS: &[(&str, &str)] = &[(
    "stash-and-pop step 10 ",
    "GS-6a-2: the early return of apply_decision",
)];

/// What running a scenario did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ran,
    /// Skipped as a whole, with the reason.
    Skipped(String),
}

pub fn scenarios_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ts-packages/quarto-git-epochs/fixtures/scenarios")
}

/// Every scenario file, by file name.
pub fn load_all() -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(scenarios_dir()).expect("scenarios dir") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "json") {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let text = std::fs::read_to_string(&path).unwrap();
            out.insert(name, serde_json::from_str(&text).unwrap());
        }
    }
    out
}

/// Whether the scenario declares the hub as a peer.
pub fn is_hub_scenario(s: &Value) -> bool {
    s["peers"]
        .as_array()
        .is_some_and(|p| p.iter().any(|x| x == "hub"))
}

pub fn step_kind(step: &Value) -> &str {
    let kinds: Vec<&String> = step
        .as_object()
        .expect("a step is an object")
        .keys()
        .filter(|k| !META_KEYS.contains(&k.as_str()))
        .collect();
    assert_eq!(kinds.len(), 1, "a step names exactly one kind: {step}");
    kinds[0]
}

/// The steps the hub plays: those not tagged for another peer.
pub fn hub_steps(s: &Value) -> Vec<&Value> {
    s["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .filter(|st| matches!(st["peer"].as_str(), None | Some("hub")))
        .collect()
}

/// The reason the hub cannot play this scenario, when it contains an extension-only step it would have to play.
pub fn skip_reason(s: &Value) -> Option<String> {
    hub_steps(s)
        .into_iter()
        .map(step_kind)
        .find(|k| EXTENSION_ONLY_STEPS.contains(k))
        .map(|k| format!("the hub cannot play the extension-only step `{k}`"))
}

/// Runs a git step without asserting success; returns whether it succeeded.
fn git_ok(dir: &Path, args: &[String]) -> bool {
    std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git runs")
        .status
        .success()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("an array of strings")
        .iter()
        .map(|x| x.as_str().expect("a string").to_string())
        .collect()
}

/// A filesystem write, as `write`, `writeBinary`, and `remove` do it. None fires a file event.
fn fs_step(dir: &Path, step: &Value) {
    let put = |rel: &str, bytes: &[u8]| {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    };
    match step_kind(step) {
        "write" => put(
            step["write"]["path"].as_str().unwrap(),
            step["write"]["content"].as_str().unwrap().as_bytes(),
        ),
        "writeBinary" => {
            let hex = step["writeBinary"]["hex"].as_str().unwrap();
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            put(step["writeBinary"]["path"].as_str().unwrap(), &bytes);
        }
        "remove" => {
            let _ = std::fs::remove_file(dir.join(step["remove"].as_str().unwrap()));
        }
        other => unreachable!("not a filesystem step: {other}"),
    }
}

fn is_commit(step: &Value) -> bool {
    step["git"]
        .as_array()
        .is_some_and(|g| g.first().is_some_and(|c| c == "commit"))
}

/// A document holding `text`, created in the hub's own repo (a foreign peer's document, as the registry sees it).
async fn new_foreign_doc(rig: &Rig, text: &str) -> String {
    let mut doc = Automerge::new();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        let obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
        tx.update_text(&obj, text)?;
        Ok(())
    })
    .unwrap();
    rig.ctx
        .repo()
        .create(doc)
        .await
        .unwrap()
        .document_id()
        .to_string()
}

fn apply_registry(rig: &Rig, ops: Vec<RegistryOp>) {
    rig.sidecar().with_document(|s| {
        s.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &ops);
            Ok(())
        })
        .unwrap();
    });
}

/// `sync`: the periodic pass leaves a file written in the last 500 ms for the next tick (G1), so wait past
/// that, then run two full syncs. `Rig::settle` only ticks the git controller and is not enough.
async fn sync(rig: &Rig) {
    tokio::time::sleep(Duration::from_millis(700)).await;
    rig.ctx.sync_all().await;
    rig.ctx.sync_all().await;
}

async fn play(rig: &Rig, step: &Value, at: &str) {
    match step_kind(step) {
        "git" => {
            let ok = git_ok(&rig.dir, &strings(&step["git"]));
            if step["expectFail"].as_bool().unwrap_or(false) {
                assert!(!ok, "{at}: git {} was expected to fail", step["git"]);
            } else {
                assert!(ok, "{at}: git {} failed", step["git"]);
            }
            rig.settle().await;
        }
        "write" | "writeBinary" | "remove" => fs_step(&rig.dir, step),
        "docEdit" => {
            let a = &step["docEdit"];
            let id = rig.doc_id(a["path"].as_str().unwrap());
            rig.edit_doc(&id, a["content"].as_str().unwrap()).await;
        }
        // The hub has no file watcher in these tests; the next `sync` reads the disk.
        "fsEvent" => {}
        "sync" => sync(rig).await,
        "peerRegister" => {
            let a = &step["peerRegister"];
            let path = a["path"].as_str().unwrap();
            let blob = rig.blob_of(a["at"].as_str().unwrap(), path);
            let generation = a["gen"]
                .as_i64()
                .unwrap_or_else(|| registry::next_generation(&rig.view(), path));
            let doc = match a["doc"].as_str().unwrap() {
                "current" => rig.doc_id(path),
                "new" => new_foreign_doc(rig, a["text"].as_str().unwrap_or("")).await,
                other => panic!("{at}: peerRegister doc is `current` or `new`, not {other}"),
            };
            apply_registry(
                rig,
                vec![RegistryOp::Put {
                    key: registry::registry_key(path, &blob, &doc).unwrap(),
                    generation,
                }],
            );
            rig.settle().await;
        }
        "peerRelabel" => {
            let a = &step["peerRelabel"];
            let path = a["path"].as_str().unwrap();
            let from = rig.blob_of(a["from"].as_str().unwrap(), path);
            let to = rig.blob_of(a["to"].as_str().unwrap(), path);
            let doc = rig.doc_id(path);
            let view = rig.view();
            let held = view
                .entries
                .iter()
                .find(|e| e.path == path && e.blob == from && e.doc == doc)
                .map_or(0, |e| e.generation);
            // Decision AD: another document at the target keeps `max + 1`; otherwise the generation stays.
            let other_at_target = view
                .entries
                .iter()
                .any(|e| e.path == path && e.blob == to && e.doc != doc);
            let generation = if other_at_target {
                registry::next_generation(&view, path)
            } else {
                held
            };
            apply_registry(
                rig,
                vec![
                    RegistryOp::Delete {
                        key: registry::registry_key(path, &from, &doc).unwrap(),
                    },
                    RegistryOp::Put {
                        key: registry::registry_key(path, &to, &doc).unwrap(),
                        generation,
                    },
                ],
            );
            rig.settle().await;
        }
        other => panic!("{at}: the hub has no handler for step kind `{other}`"),
    }
}

fn crlf(t: &str) -> String {
    t.replace("\r\n", "\n")
}

async fn check(rig: &Rig, step: &Value, before: &BTreeMap<String, String>, at: &str) {
    let ex = &step["expect"];
    if ex.is_null() {
        return;
    }
    let gap = ROW_GAPS.iter().find(|(prefix, _)| at.starts_with(prefix));
    if gap.is_none()
        && let Some(rows) = ex["rows"].as_object()
    {
        let log = rig
            .ctx
            .git_epochs()
            .expect("tracking")
            .hooks
            .rows
            .lock()
            .unwrap()
            .clone();
        match log.last() {
            None => assert!(
                rows.values().all(|v| v == "-"),
                "{at}: no decision ran, but rows {rows:?} were expected"
            ),
            Some(group) => {
                for (path, want) in rows {
                    let got = group
                        .iter()
                        .find(|(p, _)| p == path)
                        .map_or("-", |(_, r)| r.as_str());
                    assert_eq!(got, want.as_str().unwrap(), "{at}: row of `{path}`");
                }
            }
        }
    }
    for (path, want) in ex["doc"].as_object().into_iter().flatten() {
        assert_eq!(
            crlf(&rig.text(path).await),
            crlf(want.as_str().unwrap()),
            "{at}: doc `{path}`"
        );
    }
    for (path, want) in ex["disk"].as_object().into_iter().flatten() {
        let got = std::fs::read_to_string(rig.dir.join(path)).ok();
        assert_eq!(
            got.as_deref().map(crlf),
            want.as_str().map(crlf),
            "{at}: disk `{path}`"
        );
    }
    if let Some(map) = ex["pointer"].as_object() {
        for (path, want) in map {
            let was = before.get(path);
            let same = was.is_some() && rig.ctx.index().get_file(path).as_ref() == was;
            assert_eq!(
                same,
                want == "same",
                "{at}: pointer for `{path}` expected {want}"
            );
        }
    }
    if let Some(want) = ex["pointer"].as_str() {
        for (path, was) in before {
            let same = rig.ctx.index().get_file(path).as_ref() == Some(was);
            assert_eq!(
                same,
                want == "same",
                "{at}: pointer for `{path}` expected {want}"
            );
        }
    }
}

pub async fn run(scenario: &Value) -> Outcome {
    if let Some(reason) = skip_reason(scenario) {
        return Outcome::Skipped(reason);
    }
    let id = scenario["id"].as_str().unwrap_or("?");
    let steps = hub_steps(scenario);
    let first_commit = steps
        .iter()
        .position(|s| is_commit(s))
        .unwrap_or_else(|| panic!("scenario `{id}` has no `git commit` to end its setup"));

    // Setup: plain git in a fresh directory, up to and including the first commit.
    let project = TempDir::new().unwrap();
    let dir = project.path().canonicalize().unwrap();
    for step in &steps[..=first_commit] {
        match step_kind(step) {
            "git" => {
                let args = strings(&step["git"]);
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                git(&dir, &refs);
            }
            "write" | "writeBinary" | "remove" => fs_step(&dir, step),
            other => panic!(
                "scenario `{id}`: setup step `{other}` is not allowed before the first commit"
            ),
        }
    }
    let rig = Rig::adopt(project, DiskWritePolicy::WriteBack).await;

    for (i, step) in steps.iter().enumerate().skip(first_commit + 1) {
        let at = format!("{id} step {i} ({})", step_kind(step));
        let before: BTreeMap<String, String> =
            rig.ctx.index().get_all_files().into_iter().collect();
        rig.ctx
            .git_epochs()
            .expect("tracking")
            .hooks
            .rows
            .lock()
            .unwrap()
            .clear();
        play(&rig, step, &at).await;
        rig.settle().await;
        check(&rig, step, &before, &at).await;
    }
    Outcome::Ran
}

// ------------------------------------------------------------------------------------------ tests

/// Scenarios that expect behavior later plans deliver, each with its enabling plan.
const SKIP_LIST: &[(&str, &str)] = &[(
    "blob-changed-while-skipped.json",
    "GS-6a-1 and GS-6b-2 (it expects `pointer: flipped` and a row 5; GS-6b-2 removes this entry)",
)];

fn hub_scenarios() -> Vec<(String, Value)> {
    load_all()
        .into_iter()
        .filter(|(_, s)| is_hub_scenario(s))
        .collect()
}

#[tokio::test]
async fn every_hub_scenario_runs() {
    let all = hub_scenarios();
    assert!(
        all.iter().any(|(n, _)| n == "runner-smoke.json"),
        "the smoke scenario is a hub scenario"
    );
    for (name, why) in SKIP_LIST {
        assert!(
            all.iter().any(|(n, _)| n == name),
            "the skip list names {name} ({why}), which is not a hub scenario"
        );
    }
    let (mut ran, mut skipped) = (Vec::new(), 0);
    for (name, s) in &all {
        if SKIP_LIST.iter().any(|(n, _)| n == name) {
            continue;
        }
        match run(s).await {
            Outcome::Ran => ran.push(name.clone()),
            Outcome::Skipped(reason) => {
                assert!(
                    reason.contains('`'),
                    "{name}: the reason names the step kind: {reason}"
                );
                skipped += 1;
            }
        }
    }
    assert!(ran.contains(&"runner-smoke.json".to_string()), "{ran:?}");
    assert_eq!(skipped, extension_only_scenario_count(), "{ran:?}");
}

/// Counts, straight from the files, the hub scenarios with an untagged (or hub-tagged) extension-only step.
fn extension_only_scenario_count() -> usize {
    hub_scenarios()
        .iter()
        .filter(|(name, s)| {
            !SKIP_LIST.iter().any(|(n, _)| n == name)
                && s["steps"].as_array().unwrap().iter().any(|st| {
                    matches!(st["peer"].as_str(), None | Some("hub"))
                        && EXTENSION_ONLY_STEPS
                            .iter()
                            .any(|k| st.as_object().unwrap().contains_key(*k))
                })
        })
        .count()
}

#[test]
fn the_skipped_count_equals_the_scenario_files_with_an_extension_only_step() {
    let by_reason = hub_scenarios()
        .iter()
        .filter(|(name, s)| !SKIP_LIST.iter().any(|(n, _)| n == name) && skip_reason(s).is_some())
        .count();
    assert_eq!(by_reason, extension_only_scenario_count());
}

#[test]
fn skip_reasons_name_the_step_kind_and_clone_steps_do_not_skip() {
    let kill: Value = serde_json::json!({"id": "x", "peers": ["hub"], "steps": [{"kill": true}]});
    assert!(skip_reason(&kill).unwrap().contains("`kill`"));
    let tagged: Value = serde_json::json!({"id": "x", "peers": ["hub", "clone"], "steps": [{"restart": true, "peer": "clone"}]});
    assert_eq!(skip_reason(&tagged), None);
}

#[tokio::test]
#[should_panic(expected = "row of `a.qmd`")]
async fn a_wrong_expected_row_fails_the_interpreter() {
    let mut s = load_all().remove("runner-smoke.json").unwrap();
    // After the doc edit and its sync the log is empty, so use the git step instead: a plain commit is row 3.
    let steps = s["steps"].as_array_mut().unwrap();
    steps.push(serde_json::json!({"write": {"path": "a.qmd", "content": "one\nlater\n"}}));
    steps.push(serde_json::json!({"sync": true}));
    steps.push(
        serde_json::json!({"git": ["commit", "-qam", "later"], "expect": {"rows": {"a.qmd": "5"}}}),
    );
    run(&s).await;
}
