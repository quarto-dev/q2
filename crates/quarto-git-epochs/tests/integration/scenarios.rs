//! Runs every scenario step list in `fixtures/scenarios` against a real temp repo with the real git and
//! compares the classifier's verdict after each step. The simulated peer treats a `write` step as the
//! author's editor edit (synced at once); git steps change the disk without syncing. After each git step the
//! peer decides, then re-baselines. Set `SCENARIO_TRACE=1` to print every step's verdict.
//! Colocated-jj scenarios run when `jj` is on PATH and skip with a message otherwise.

use crate::support::{
    apply_file_step, content_key, fixtures_dir, git, put, read_key, run_git_step, temp_dir,
};
use quarto_git_epochs::classify::{ChangedFile, ClassifyInput, Peer, Verdict, classify};
use quarto_git_epochs::probe::{
    ControllerProbe, GitProbe, ProbeOptions, ReflogMark, SubprocessProbe,
};
use std::collections::HashMap;
use std::process::Command;

struct Outcome {
    step: String,
    verdict: &'static str,
}

fn verdict_name(v: Verdict) -> &'static str {
    match v {
        Verdict::Commit => "commit",
        Verdict::Checkout => "checkout",
    }
}

fn run_scenario(s: &serde_json::Value) -> Vec<Outcome> {
    let (_t, dir) = temp_dir();
    let id = s["id"].as_str().unwrap();
    let trace = std::env::var("SCENARIO_TRACE").as_deref() == Ok("1");
    let probe = SubprocessProbe::new(ProbeOptions::new(&dir));
    let mut synced: HashMap<String, String> = HashMap::new();
    let mut last_blobs: HashMap<String, String> = HashMap::new();
    let mut last_head: Option<String> = None;
    let mut mark: Option<ReflogMark> = None;
    let mut out = Vec::new();

    for step in s["steps"].as_array().unwrap() {
        let label = step
            .get("git")
            .map(|g| g.to_string())
            .or_else(|| step["write"]["path"].as_str().map(str::to_string))
            .or_else(|| step["remove"].as_str().map(str::to_string))
            .or_else(|| step["writeBinary"]["path"].as_str().map(str::to_string))
            .unwrap_or_default();
        if apply_file_step(&dir, step, &mut synced) {
            continue;
        }
        run_git_step(&dir, id, &label, step);

        let head = probe.head_sha().unwrap();
        let verdict: &'static str = if head.is_none() || !probe.cheap_state().markers.is_empty() {
            "none" // unborn, or the gate is closed: no decision yet
        } else {
            let slice = probe.reflog_since(mark.as_ref()).unwrap();
            let n = slice.as_ref().map_or(0, |s| s.subjects.len());
            if head == last_head && n == 0 {
                "none"
            } else {
                let tracked = probe.ls_tree().unwrap();
                let blobs = probe
                    .cat_blobs(&tracked.iter().map(|t| t.blob.clone()).collect::<Vec<_>>())
                    .unwrap();
                let mut changed = Vec::new();
                let mut next_blobs = HashMap::new();
                let mut next_synced = HashMap::new();
                for t in &tracked {
                    next_blobs.insert(t.path.clone(), t.blob.clone());
                    let disk = read_key(&dir, &t.path);
                    next_synced.insert(t.path.clone(), disk.clone());
                    let was = synced.get(&t.path).cloned().unwrap_or_default();
                    if last_blobs.get(&t.path) != Some(&t.blob) || disk != was {
                        changed.push(ChangedFile {
                            path: t.path.clone(),
                            disk,
                            synced: was,
                            blob: content_key(&blobs[&t.blob]),
                        });
                    }
                }
                // A file that left the tree (a checkout removed it) is a change too: its disk is gone, its doc is not.
                for p in last_blobs.keys() {
                    if next_blobs.contains_key(p) {
                        continue;
                    }
                    let disk = read_key(&dir, p);
                    let was = synced.get(p).cloned().unwrap_or_default();
                    if disk != was {
                        changed.push(ChangedFile {
                            path: p.clone(),
                            disk,
                            synced: was,
                            blob: String::new(),
                        });
                    }
                    synced.remove(p);
                }
                let v = classify(&ClassifyInput {
                    peer: Peer::Extension,
                    reflog: slice.as_ref().map(|s| s.subjects.clone()),
                    changed: changed.clone(),
                });
                last_blobs = next_blobs;
                synced.extend(next_synced);
                if let Some(t) = slice.and_then(|s| s.tail) {
                    mark = Some(t);
                }
                last_head = head.clone();
                if trace {
                    eprintln!(
                        "  {id}: {label} -> {} changed={:?}",
                        verdict_name(v),
                        changed.iter().map(|c| &c.path).collect::<Vec<_>>()
                    );
                }
                verdict_name(v)
            }
        };
        if head != last_head {
            last_head = head;
        }
        if trace && verdict == "none" {
            eprintln!("  {id}: {label} -> none");
        }
        if let Some(e) = step.get("expect") {
            assert_eq!(
                verdict,
                e["verdict"].as_str().unwrap(),
                "{id}: after {label}"
            );
        }
        out.push(Outcome {
            step: label,
            verdict,
        });
    }
    out
}

#[test]
fn every_scenario_file_runs_against_real_git() {
    let mut files: Vec<_> = std::fs::read_dir(fixtures_dir().join("scenarios"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 11, "found {} scenarios", files.len());
    for f in files {
        let s: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        // A scenario that declares `peers` is for the peer interpreters (GS-4, GS-5), not for
        // this simulated runner. Skip before the run: the length assertion below needs results.
        if s.get("peers").is_some() {
            continue;
        }
        let results = run_scenario(&s);
        let expected = s["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x.get("expect").is_some())
            .count();
        assert!(results.len() >= expected, "{}", f.display());
        assert!(
            results
                .iter()
                .all(|o| !o.step.is_empty() && !o.verdict.is_empty())
        );
    }
}

fn has_jj() -> bool {
    Command::new("jj")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Under colocated jj every changed file takes the step 5 fallback verdict; the controller reports the
/// colocation so the caller can apply it.
#[test]
fn a_real_colocated_jj_repository_is_detected() {
    if !has_jj() {
        eprintln!("skipping: jj is not on PATH");
        return;
    }
    let (_t, dir) = temp_dir();
    crate::support::init_repo(&dir);
    put(&dir, "a.qmd", b"1\n");
    crate::support::commit_all(&dir, "base");
    let out = Command::new("jj")
        .args(["git", "init", "--colocate"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success());
    let p = SubprocessProbe::new(ProbeOptions::new(&dir));
    p.head_sha().unwrap();
    assert!(p.is_colocated_jj());
    let _ = git(&dir, &["status", "--short"]);
}
