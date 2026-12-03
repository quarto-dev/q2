//! Replays every scenario that declares no `peers` through `decide` on a simulated extension peer that has only a
//! reflog (no index trigger), and checks each step's `expect.rows`. The trigger is "decide after every git step",
//! because the index trigger is outside this plan and a `stash pop` leaves no reflog entry; this checks the table,
//! not the gate. A scenario that declares `peers` is for the peer interpreters and is skipped.

use crate::support::{
    apply_file_step, content_key, fixtures_dir, read_key, run_git_step, temp_dir,
};
use quarto_git_epochs::arrival::Policy;
use quarto_git_epochs::classify::Peer;
use quarto_git_epochs::decide::{DecideInput, Role, decide, plain_commits};
use quarto_git_epochs::probe::{
    ControllerProbe, GitProbe, ProbeOptions, ReflogMark, SubprocessProbe,
};
use std::collections::HashMap;

fn run(s: &serde_json::Value) -> usize {
    let (_t, dir) = temp_dir();
    let id = s["id"].as_str().unwrap();
    let probe = SubprocessProbe::new(ProbeOptions::new(&dir));
    // Per file: the blob at the last applied row, and the last synced text key.
    let mut applied: HashMap<String, String> = HashMap::new();
    let mut synced: HashMap<String, String> = HashMap::new();
    let mut mark: Option<ReflogMark> = None;
    let mut checked = 0;

    for step in s["steps"].as_array().unwrap() {
        if apply_file_step(&dir, step, &mut synced) {
            continue;
        }
        let label = step["git"].to_string();
        run_git_step(&dir, id, &label, step);

        let head = probe.head_sha().unwrap();
        let mut rows: HashMap<String, &'static str> = HashMap::new();
        // A closed gate (an operation in progress) or an unborn HEAD decides nothing.
        if head.is_some() && probe.cheap_state().markers.is_empty() {
            let slice = probe.reflog_since(mark.as_ref()).unwrap();
            let plain = plain_commits(slice.as_ref().map(|s| s.subjects.as_slice()));
            let tracked = probe.ls_tree().unwrap();
            let blobs = probe
                .cat_blobs(&tracked.iter().map(|t| t.blob.clone()).collect::<Vec<_>>())
                .unwrap();
            // A file git removed leaves the tree, and its attachment goes with it.
            applied.retain(|p, _| tracked.iter().any(|t| &t.path == p));
            synced.retain(|p, _| tracked.iter().any(|t| &t.path == p));
            for t in &tracked {
                // The absent-disk rule: nothing to compare, the attachment stays as it is.
                if !dir.join(&t.path).exists() {
                    continue;
                }
                let disk = read_key(&dir, &t.path);
                let input = DecideInput {
                    peer: Peer::Extension,
                    role: Role::Owner,
                    policy: None::<Policy>,
                    blob_changed: applied.get(&t.path) != Some(&t.blob),
                    plain_commits: plain,
                    disk_eq_synced: synced.get(&t.path) == Some(&disk),
                    disk_eq_blob: disk == content_key(&blobs[&t.blob]),
                    jj: false,
                    stay_detached: false,
                };
                match decide(&input) {
                    None => {
                        rows.insert(t.path.clone(), "-");
                    }
                    Some(out) => {
                        rows.insert(t.path.clone(), out.row.as_str());
                        // Every row ends with the disk synced; rows 3 to 6 apply the new blob.
                        synced.insert(t.path.clone(), disk);
                        if input.blob_changed {
                            applied.insert(t.path.clone(), t.blob.clone());
                        }
                    }
                }
            }
            if let Some(t) = slice.and_then(|s| s.tail) {
                mark = Some(t);
            }
        }
        if let Some(want) = step.get("expect").and_then(|e| e.get("rows")) {
            for (path, row) in want.as_object().unwrap() {
                let got = rows.get(path).copied().unwrap_or("-");
                assert_eq!(got, row.as_str().unwrap(), "{id}: {path} after {label}");
                checked += 1;
            }
        }
    }
    checked
}

#[test]
fn every_peerless_scenario_decides_as_declared() {
    let mut files: Vec<_> = std::fs::read_dir(fixtures_dir().join("scenarios"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let mut total = 0;
    let mut ran = 0;
    for f in files {
        let s: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        if s.get("peers").is_some() {
            continue;
        }
        total += run(&s);
        ran += 1;
    }
    assert!(ran > 0, "no peerless scenario ran");
    assert!(total > 0, "no row expectation was checked");
}
