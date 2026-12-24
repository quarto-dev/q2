//! The identity oracle (QPR plan 4a): replays every committed recording of a
//! native pandoc run against the **live** share tree and the live staged
//! templates, and requires the output (and the normalized stderr) to equal
//! the baseline recorded before any refactor.
//!
//! The recordings hold the real inputs and the native references; the filters
//! under test are the ones embedded in this build. A refactor of the filter
//! tree, the Typst or TeX templates, or epub's `pandoc-formats/` that changes
//! one output byte fails here.
//!
//! Unix only (outputs embed the fixed replay path) and skipped, loudly, without
//! pandoc at `PANDOC_PIN` on `PATH` (decision 101: every citing plan records
//! the replayed count, never just "green").
//!
//! `expected-diffs.toml` beside the recordings lists the fix-class commits
//! that legitimately change a baseline recording (decision 142).

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use quarto_core::pandoc_filters::bundle::extract_share_tree;
use quarto_core::pandoc_filters::{
    BEAMER_TEMPLATE_DIR, FORMATS_DIR, LATEX_TEMPLATE_DIR, PANDOC_PIN, TEMPLATE_REFERENCE_COPIES,
    TYPST_TEMPLATE_DIR,
};
use quarto_pandoc_recording::replay::{Overrides, canonical_work_dir, replay_with};

fn set_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pandoc-recordings/recordings")
}

pub fn pandoc_is_pinned() -> bool {
    std::process::Command::new("pandoc")
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(|l| l.trim() == format!("pandoc {PANDOC_PIN}"))
        })
        .unwrap_or(false)
}

/// The staged template directories a request writes under the temp root, by
/// the directory name the recordings use.
pub struct Templates(pub BTreeMap<String, PathBuf>);

fn write_dir(dir: &include_dir::Dir<'static>, dest: &Path) {
    for entry in dir.entries() {
        match entry {
            include_dir::DirEntry::Dir(d) => write_dir(d, dest),
            include_dir::DirEntry::File(f)
                if TEMPLATE_REFERENCE_COPIES
                    .iter()
                    .any(|r| f.path() == Path::new(r)) => {}
            include_dir::DirEntry::File(f) => {
                let to = dest.join(f.path());
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::write(to, f.contents()).unwrap();
            }
        }
    }
}

fn copy_dir(from: &Path, to: &Path) {
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry.unwrap();
        let dest = to.join(entry.path().strip_prefix(from).unwrap());
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(dest).unwrap();
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}

/// The live share tree and templates, staged under `root`.
pub fn stage_live(root: &Path) -> (PathBuf, Templates) {
    let share = root.join("share");
    std::fs::create_dir_all(&share).unwrap();
    extract_share_tree(&share).unwrap();
    let mut templates = BTreeMap::new();
    for (name, dir) in [
        ("pandoc-typst-template", TYPST_TEMPLATE_DIR),
        ("pandoc-tex-template", LATEX_TEMPLATE_DIR),
        ("pandoc-beamer-template", BEAMER_TEMPLATE_DIR),
    ] {
        let dest = root.join("templates").join(name);
        std::fs::create_dir_all(&dest).unwrap();
        write_dir(dir, &dest);
        templates.insert(name.to_string(), dest);
    }
    // epub reads two files of the embedded `formats/` tree, staged at
    // `<tmp>/pandoc-formats/formats/<rel>` (`epub_extra_args`).
    let dest = root.join("templates/pandoc-formats");
    for rel in ["html/styles-callout.html", "epub/styles.html"] {
        let to = dest.join("formats").join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, FORMATS_DIR.get_file(rel).unwrap().contents()).unwrap();
    }
    templates.insert("pandoc-formats".to_string(), dest);
    (share, Templates(templates))
}

/// One recording's verdict.
pub struct Outcome {
    pub name: String,
    pub format: String,
    /// What differs from the baseline: `bytes`, `stderr`, or a run failure.
    pub failures: Vec<String>,
}

/// The template files of `recorded` that an extension supplied (a book's
/// orange-book partials), which the recording also holds under its resource
/// cache copy. The live vendored templates never replace these.
fn extension_templates(rec: &Path, recorded: &Path) -> Vec<(std::ffi::OsString, Vec<u8>)> {
    let mut cached: BTreeMap<std::ffi::OsString, Vec<Vec<u8>>> = BTreeMap::new();
    for root in std::fs::read_dir(rec.join("fs")).unwrap() {
        let root = root.unwrap().path();
        let name = root.file_name().unwrap().to_string_lossy().into_owned();
        if !name.starts_with("__q2_cache_") {
            continue;
        }
        for entry in walkdir::WalkDir::new(&root) {
            let entry = entry.unwrap();
            if entry.file_type().is_file() {
                cached
                    .entry(entry.file_name().to_os_string())
                    .or_default()
                    .push(std::fs::read(entry.path()).unwrap());
            }
        }
    }
    if cached.is_empty() {
        return Vec::new();
    }
    std::fs::read_dir(recorded)
        .unwrap()
        .filter_map(|e| {
            let e = e.unwrap();
            let bytes = std::fs::read(e.path()).ok()?;
            cached
                .get(&e.file_name())
                .is_some_and(|c| c.contains(&bytes))
                .then(|| (e.file_name(), bytes))
        })
        .collect()
}

fn strip_ansi(s: &str) -> String {
    regex::Regex::new("\u{1b}\\[[0-9;]*m")
        .unwrap()
        .replace_all(s, "")
        .into_owned()
}

/// Puts the replay's real roots back to the recording's placeholders and drops
/// ANSI codes, so stderr compares with the recorded `stderr.txt`.
fn normalize_stderr(stderr: &str, name: &str) -> String {
    let work = canonical_work_dir(name);
    let mut out = strip_ansi(stderr);
    for root in ["__q2_tmp__", "__q2_share__", "__q2_doc__", "__q2_out__"] {
        out = out.replace(
            &work.join(root).to_string_lossy().into_owned(),
            &format!("/{root}"),
        );
    }
    out.trim().to_string()
}

fn extraction(ext: &str, bytes: &[u8]) -> String {
    match ext {
        "epub" => quarto_output_extract::epub::extract_epub(bytes)
            .unwrap()
            .to_string(),
        other => panic!("no extractor for .{other}"),
    }
}

fn format_of(name: &str) -> &str {
    name.rsplit('-').next().unwrap()
}

/// What q2 now sends that the recordings predate. Recapturing them would
/// replace the baseline, so the replay adds it: `editorial-marks` on every
/// Typst request (the template's guard), and `epub:type="appendix"` on an EPUB
/// book's appendix chapters (`stamp_epub_appendix`, which the filter no longer
/// sets).
fn q2_args(format: &str) -> Vec<String> {
    match format {
        "typst" => vec!["--metadata".to_string(), "editorial-marks=true".to_string()],
        _ => Vec::new(),
    }
}

fn stamp_recorded_appendix(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            if map.get("t").and_then(|t| t.as_str()) == Some("Header")
                && map["c"][0] == 1
                && let Some(kv) = map.get_mut("c").and_then(|c| c[1][2].as_array_mut())
                && kv.iter().any(|p| p[0] == "quarto-book-item-appendix")
            {
                kv.push(serde_json::json!(["epub:type", "appendix"]));
            }
            map.values_mut().for_each(stamp_recorded_appendix);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(stamp_recorded_appendix),
        _ => {}
    }
}

/// A copy of `rec` under `overlay` whose input carries what q2 now stamps.
fn with_q2_input(rec: &Path, overlay: &Path, format: &str) -> PathBuf {
    let input = rec.join("fs/__q2_tmp__/pandoc-input.json");
    if format != "epub" || !input.is_file() {
        return rec.to_path_buf();
    }
    let dest = overlay.join("recording");
    copy_dir(rec, &dest);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&input).unwrap()).unwrap();
    stamp_recorded_appendix(&mut json);
    std::fs::write(
        dest.join("fs/__q2_tmp__/pandoc-input.json"),
        serde_json::to_vec(&json).unwrap(),
    )
    .unwrap();
    dest
}

/// Replays every recording against `share` and `templates`, as q2 sends them
/// today. `args_for(name)` adds pandoc arguments for one recording.
pub fn run_identity(
    share: &Path,
    templates: &Templates,
    args_for: &dyn Fn(&str) -> Vec<String>,
) -> Vec<Outcome> {
    run_identity_over(share, templates, args_for, &|_| true)
}

/// [`run_identity`] restricted to the recordings `wanted` accepts.
pub fn run_identity_over(
    share: &Path,
    templates: &Templates,
    args_for: &dyn Fn(&str) -> Vec<String>,
    wanted: &dyn Fn(&str) -> bool,
) -> Vec<Outcome> {
    replay_recordings(share, templates, args_for, wanted, true)
}

/// `q2_inputs` is false only for the controls that show what the replay loses
/// without [`q2_args`] and [`with_q2_input`].
fn replay_recordings(
    share: &Path,
    templates: &Templates,
    args_for: &dyn Fn(&str) -> Vec<String>,
    wanted: &dyn Fn(&str) -> bool,
    q2_inputs: bool,
) -> Vec<Outcome> {
    let root = set_root();
    let work_root = quarto_pandoc_recording::rewrite::list_recordings(&root).unwrap();
    let mut outcomes = Vec::new();
    for rec in work_root
        .into_iter()
        .filter(|r| wanted(&r.file_name().unwrap().to_string_lossy()))
    {
        let name = rec.file_name().unwrap().to_string_lossy().into_owned();
        let format = format_of(&name).to_string();
        let mut failures = Vec::new();
        let overlay = tempfile::tempdir().unwrap();
        let template_dirs = templates
            .0
            .iter()
            .filter(|(n, _)| rec.join("fs/__q2_tmp__").join(n).is_dir())
            .map(|(n, d)| {
                let kept = extension_templates(&rec, &rec.join("fs/__q2_tmp__").join(n));
                if kept.is_empty() {
                    return (n.clone(), d.clone());
                }
                let merged = overlay.path().join(n);
                copy_dir(d, &merged);
                for (file, bytes) in kept {
                    std::fs::write(merged.join(file), bytes).unwrap();
                }
                (n.clone(), merged)
            })
            .collect();
        let mut args = args_for(&name);
        let replayed = if q2_inputs {
            args.extend(q2_args(&format));
            with_q2_input(&rec, overlay.path(), &format)
        } else {
            rec.clone()
        };
        let overrides = Overrides {
            args,
            share_dir: Some(share.to_path_buf()),
            template_dirs,
            ..Overrides::default()
        };
        let work = canonical_work_dir(&name);
        match replay_with(&replayed, &root, Path::new("pandoc"), &work, &overrides) {
            Err(e) => failures.push(format!("replay failed: {e:#}")),
            Ok(res) => {
                if res.status != 0 {
                    failures.push(format!("pandoc exited {}: {}", res.status, res.stderr));
                }
                let reference = res.reference.expect("recording has a reference");
                match res.output {
                    None => failures.push("no output written".to_string()),
                    Some(out) if format == "epub" => {
                        if extraction("epub", &out) != extraction("epub", &reference) {
                            failures.push("bytes".to_string());
                        }
                    }
                    Some(out) => {
                        if out != reference {
                            failures.push("bytes".to_string());
                        }
                    }
                }
                let recorded = std::fs::read_to_string(rec.join("stderr.txt"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if normalize_stderr(&res.stderr, &name) != recorded {
                    failures.push("stderr".to_string());
                }
            }
        }
        outcomes.push(Outcome {
            name,
            format,
            failures,
        });
    }
    outcomes
}

#[derive(serde::Deserialize, Default)]
struct ExpectedDiffs {
    #[serde(default)]
    diff: Vec<ExpectedDiff>,
}

#[derive(serde::Deserialize)]
struct ExpectedDiff {
    recording: String,
    format: String,
    commit: String,
    reason: String,
}

fn expected_diffs() -> Vec<ExpectedDiff> {
    match std::fs::read_to_string(set_root().join("expected-diffs.toml")) {
        Ok(text) => toml::from_str::<ExpectedDiffs>(&text).unwrap().diff,
        Err(_) => Vec::new(),
    }
}

/// Panics unless the outcomes are exactly the expected ones; returns the
/// number of recordings replayed.
pub fn assert_identity(outcomes: &[Outcome]) -> usize {
    let expected = expected_diffs();
    let mut problems = Vec::new();
    for o in outcomes {
        let listed = expected
            .iter()
            .find(|e| e.recording == o.name && e.format == o.format);
        match (o.failures.is_empty(), listed) {
            (true, None) => {}
            (false, None) => problems.push(format!("{}: {}", o.name, o.failures.join(", "))),
            (false, Some(_)) => {}
            (true, Some(e)) => problems.push(format!(
                "{}: expected-diffs.toml names it (commit {}: {}) but it no longer differs; delete the stale entry",
                o.name, e.commit, e.reason
            )),
        }
    }
    assert!(
        problems.is_empty(),
        "identity oracle failed for {} of {} recordings:\n{}",
        problems.len(),
        outcomes.len(),
        problems.join("\n")
    );
    outcomes.len()
}

fn corpus_size() -> usize {
    quarto_pandoc_recording::corpus::read(&set_root())
        .unwrap()
        .len()
}

fn live_outcomes(scratch: &Path) -> Option<Vec<Outcome>> {
    if !pandoc_is_pinned() {
        eprintln!(
            "SKIPPED: pandoc {PANDOC_PIN} is not on PATH; the identity oracle replayed 0 recordings"
        );
        return None;
    }
    let (share, templates) = stage_live(scratch);
    Some(run_identity(&share, &templates, &|_| Vec::new()))
}

/// The harness's own correctness test: the unchanged live tree reproduces
/// every baseline recording.
#[test]
fn live_tree_reproduces_every_recording() {
    let scratch = tempfile::tempdir().unwrap();
    if let Some(outcomes) = live_outcomes(scratch.path()) {
        let n = assert_identity(&outcomes);
        assert_eq!(n, corpus_size());
        eprintln!("pandoc_replay_identity: replayed {n} of {n} recordings, stderr included");
    }
}

fn failed(outcomes: &[Outcome], what: &str) -> Vec<String> {
    outcomes
        .iter()
        .filter(|o| o.failures.iter().any(|f| f == what))
        .map(|o| o.name.clone())
        .collect()
}

/// The controls for [`q2_args`] and [`with_q2_input`]: without them the Typst
/// recordings lose the editorial-mark functions and the EPUB book its appendix
/// mark.
#[test]
fn without_q2_inputs_typst_and_the_epub_book_differ() {
    if !pandoc_is_pinned() {
        eprintln!("SKIPPED: pandoc {PANDOC_PIN} is not on PATH");
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let (share, templates) = stage_live(scratch.path());
    let outcomes = replay_recordings(
        &share,
        &templates,
        &|_| Vec::new(),
        &|name| name.ends_with("-typst") || name == "book-epub",
        false,
    );
    let bytes = failed(&outcomes, "bytes");
    assert_eq!(bytes.len(), outcomes.len(), "{bytes:?}");
}

/// A stderr-only change passes a bytes-only oracle; this one must fail all of
/// them.
#[test]
fn a_stderr_only_change_fails_every_recording() {
    if !pandoc_is_pinned() {
        eprintln!("SKIPPED: pandoc {PANDOC_PIN} is not on PATH");
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let (share, templates) = stage_live(scratch.path());
    let main_lua = share.join("filters/main.lua");
    let mut text = std::fs::read_to_string(&main_lua).unwrap();
    text.insert_str(0, "io.stderr:write(\"WARN extra\\n\")\n");
    std::fs::write(&main_lua, text).unwrap();
    let outcomes = run_identity(&share, &templates, &|_| Vec::new());
    assert_eq!(
        failed(&outcomes, "stderr").len(),
        corpus_size(),
        "{:?}",
        outcomes.iter().map(|o| &o.failures).collect::<Vec<_>>()
    );
    assert!(
        failed(&outcomes, "bytes").is_empty(),
        "stderr-only change moved bytes"
    );
}

/// A content edit to a staged Typst partial fails exactly the Typst recordings.
#[test]
fn a_typst_partial_edit_fails_the_typst_recordings() {
    if !pandoc_is_pinned() {
        eprintln!("SKIPPED: pandoc {PANDOC_PIN} is not on PATH");
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let (share, templates) = stage_live(scratch.path());
    let partial = templates.0["pandoc-typst-template"].join("definitions.typ");
    let mut text = std::fs::read_to_string(&partial).unwrap();
    text.push_str("\n#let q2-mutation = 1\n// mutated\n");
    // a visible change: define a callout style the document uses
    text.insert_str(0, "// mutated\n");
    std::fs::write(&partial, text).unwrap();
    let outcomes = run_identity(&share, &templates, &|_| Vec::new());
    let bytes = failed(&outcomes, "bytes");
    assert!(
        !bytes.is_empty() && bytes.iter().all(|n| n.ends_with("-typst")),
        "only typst may differ: {bytes:?}"
    );
}

/// A content edit to the live filter tree (the docx callout border
/// color) fails the callouts-docx recording.
#[test]
fn a_filter_content_edit_fails_the_recordings_it_reaches() {
    if !pandoc_is_pinned() {
        eprintln!("SKIPPED: pandoc {PANDOC_PIN} is not on PATH");
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let (share, templates) = stage_live(scratch.path());
    let target = share.join("filters/modules/callouts.lua");
    let text = std::fs::read_to_string(&target).unwrap();
    let needle =
        "return callout_attrs[type].color\nend\n\nlocal function htmlBackgroundColorForType";
    assert!(text.contains(needle), "mutation anchor moved");
    std::fs::write(
        &target,
        text.replace(
            needle,
            "return 'FF00FF'\nend\n\nlocal function htmlBackgroundColorForType",
        ),
    )
    .unwrap();
    let outcomes = run_identity(&share, &templates, &|_| Vec::new());
    let bytes = failed(&outcomes, "bytes");
    assert!(
        bytes.iter().any(|n| n == "callouts-docx"),
        "callout edit went unnoticed: {bytes:?}"
    );
}
