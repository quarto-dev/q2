//! q2's host profile (`filter-host/filters/modules/quarto-host-profile.lua`):
//! it resolves to the same list as no profile, classifies every entry of the
//! repo's default list against the pruning ledger, and fails loudly when it
//! cannot be loaded. See `dev-docs/filter-host.md`.
//!
//! Needs a `pandoc` at or above the floor on `PATH`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use std::sync::Arc;

use serde_json::{Value, json};

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

use quarto_core::pandoc_filters::diagnostics::classify_pandoc_completion;
use quarto_core::pandoc_filters::harness::{
    assert_pandoc_available, extract_share, run_main_lua_in_share,
};
use quarto_core::pandoc_filters::params_codec::decode_params_blob;
use quarto_core::pandoc_request::{
    HOST_PROFILE_ENTRY, ShareEntry, assert_host_profile_present, share_tree_entries,
};

/// The formats that build a pandoc request. html, revealjs and dashboard are
/// native in q2, so they have no filter list to classify.
const FORMATS: &[&str] = &[
    "docx", "pptx", "epub", "typst", "gfm", "odt", "latex", "beamer",
];
const TEX_FAMILY: &[&str] = &["latex", "beamer"];

const EMPTY_AST: &str = r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[]}"#;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn host_dir() -> PathBuf {
    manifest_dir().join("filter-host")
}

fn read_json(path: PathBuf) -> Value {
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

fn recordings() -> PathBuf {
    manifest_dir().join("tests/fixtures/pandoc-recordings/recordings")
}

/// Every recording's decoded params blob, by recording name.
fn blobs() -> &'static BTreeMap<String, Value> {
    static BLOBS: OnceLock<BTreeMap<String, Value>> = OnceLock::new();
    BLOBS.get_or_init(|| {
        std::fs::read_dir(recordings())
            .unwrap()
            .map(|e| e.unwrap())
            .filter(|e| e.file_type().unwrap().is_dir())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let env = e.path().join("env.json");
                if !env.is_file() {
                    return None;
                }
                let encoded = read_json(env)["QUARTO_FILTER_PARAMS"].as_str()?.to_string();
                let blob = serde_json::from_str(&decode_params_blob(&encoded).unwrap()).unwrap();
                Some((name, blob))
            })
            .collect()
    })
}

fn blob_for(format: &str) -> &'static Value {
    blobs()
        .get(&format!("features-{format}"))
        .or_else(|| {
            blobs()
                .iter()
                .find(|(name, _)| name.ends_with(&format!("-{format}")))
                .map(|(_, blob)| blob)
        })
        .unwrap_or_else(|| panic!("no recording has a {format} params blob"))
}

fn modules(share: &Path) -> PathBuf {
    share.join("filters").join("modules")
}

/// The dump of one run of `main.lua`. The dump is written before any filter is
/// constructed, so it does not depend on the render succeeding.
fn dump_in(share: &Path, format: &str, blob: &Value) -> Value {
    let work = tempfile::tempdir().unwrap();
    let dump = work.path().join("dump.json");
    let outcome = run_main_lua_in_share(
        share,
        EMPTY_AST,
        format,
        &blob.to_string(),
        &work.path().join("out"),
        &[("QUARTO_HOST_DUMP", &dump)],
    );
    assert!(
        dump.is_file(),
        "no dump for {format}: {}\n{}",
        outcome.status,
        outcome.stderr
    );
    read_json(dump)
}

/// The names the dumped list runs, bundles expanded to their members.
fn listed(dump: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for row in dump["list"].as_array().unwrap() {
        if row["kind"] == "marker" {
            continue;
        }
        match row["members"].as_array() {
            Some(members) => out.extend(members.iter().map(|m| m.as_str().unwrap().to_string())),
            None => out.push(row["name"].as_str().unwrap().to_string()),
        }
    }
    out
}

/// The repo's schema, as `profile_contract.lua` returns it.
fn contract() -> &'static Value {
    static CONTRACT: OnceLock<Value> = OnceLock::new();
    CONTRACT.get_or_init(|| {
        let share = extract_share();
        lua_json(&format!(
            "print(pandoc.json.encode(dofile({})))",
            lua_path(&modules(share.path()).join("profile_contract.lua"))
        ))
    })
}

fn lua_path(path: &Path) -> String {
    format!("{:?}", path.to_string_lossy().replace('\\', "/"))
}

/// Runs a `pandoc lua` script; returns `(success, stdout, stderr)`.
fn pandoc_lua(script: &str) -> (bool, String, String) {
    assert_pandoc_available();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("script.lua");
    std::fs::write(&file, script).unwrap();
    let output = std::process::Command::new("pandoc")
        .arg("lua")
        .arg(&file)
        .output()
        .expect("failed to execute pandoc lua");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn lua_json(script: &str) -> Value {
    let (ok, stdout, stderr) = pandoc_lua(script);
    assert!(ok, "{stderr}");
    serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"))
}

/// A script that loads the profile chunk outside `main.lua`, with `param`
/// reading `params` and a stand-in shim group.
fn profile_script(share: &Path, params: &str, body: &str) -> String {
    format!(
        "PANDOC_SCRIPT_FILE = {main}\n\
         local params = {params}\n\
         function param(key, default)\n\
         \x20 local v = params[key]\n\
         \x20 if v == nil then return default end\n\
         \x20 return v\n\
         end\n\
         quarto_pandoc_shim_filters = {{}}\n\
         local profile = dofile({profile})\n\
         {body}\n",
        main = lua_path(&share.join("filters").join("main.lua")),
        profile = lua_path(&modules(share).join("quarto-host-profile.lua")),
    )
}

// ---------------------------------------------------------------------
// Identity
// ---------------------------------------------------------------------

/// A list without the entries `excluded` leaves out of every render.
fn without_excluded(list: &Value, excluded: &Value) -> Value {
    let gone: BTreeSet<&str> = excluded
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, row)| row["when"].is_null() && row["formats"].is_null())
        .map(|(name, _)| name.as_str())
        .collect();
    let rows = list.as_array().unwrap().iter();
    let kept = rows.filter(|r| !gone.contains(r["name"].as_str().unwrap_or_default()));
    Value::Array(kept.cloned().collect())
}

/// A dump's list without the entries of `segment`.
fn without_segment(list: &Value, registry: &Value, segment: &str) -> Value {
    let names: BTreeSet<&str> = registry
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["segment"] == segment)
        .filter_map(|r| r["name"].as_str())
        .collect();
    let rows = list.as_array().unwrap().iter();
    let kept = rows.filter(|r| {
        let name = r["name"].as_str().unwrap_or_default();
        !names
            .iter()
            .any(|c| *c == name || c.starts_with(&format!("{name}/")))
    });
    Value::Array(kept.cloned().collect())
}

/// The profile resolves to the list that runs without it, element for element,
/// plus its shim segment and except for what its `excluded` table leaves out. Only the profile knows that
/// q2 numbers the external formats itself, so for those it also leaves out the
/// crossref segment.
///
/// Revert hunk: drop one name from the profile's assembly.
#[test]
fn the_profile_resolves_to_the_default_chain() {
    assert_pandoc_available();
    let with = extract_share();
    let without = extract_share();
    std::fs::remove_file(modules(without.path()).join("quarto-host-profile.lua")).unwrap();

    for format in FORMATS {
        let blob = blob_for(format);
        let a = dump_in(with.path(), format, blob);
        let b = dump_in(without.path(), format, blob);
        assert_eq!(a["has_profile"], true, "{format}");
        assert_eq!(b["has_profile"], false, "{format}");
        let mut expected = without_excluded(&b["list"], &a["excluded"]);
        if a["modes"]["crossref_numbering"] == "external" {
            assert_eq!(b["modes"]["crossref_numbering"], "internal", "{format}");
            expected = without_segment(&expected, &b["registry"], "crossref");
        } else {
            assert_eq!(a["modes"], b["modes"], "{format}");
        }
        // Only the profile has a shim segment; the ordering tests place it.
        let shared = without_segment(&a["list"], &a["registry"], "shim");
        assert_ne!(shared, a["list"], "{format}: the profile adds no shim");
        assert_eq!(shared, expected, "{format}");
    }
}

// ---------------------------------------------------------------------
// Classification
// ---------------------------------------------------------------------

/// The names the ledger classifies: a last row that is bootstrap, on the
/// latest corpus or `kept`, and the members of a whole-bundle removal.
fn classified(ledger: &str) -> BTreeSet<String> {
    let rows: Vec<Value> = ledger
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let latest = rows
        .iter()
        .rev()
        .filter_map(|r| r["corpus_id"].as_str())
        .find(|c| *c != "bootstrap");
    let mut last = BTreeMap::new();
    for row in &rows {
        last.insert(row["entry"].as_str().unwrap(), row);
    }
    let mut out = BTreeSet::new();
    for (name, row) in last {
        let corpus = row["corpus_id"].as_str().unwrap();
        if corpus != "bootstrap" && Some(corpus) != latest && row["verdict"] != "kept" {
            continue;
        }
        match row["members_removed"].as_array() {
            Some(members) => out.extend(
                members
                    .iter()
                    .map(|m| format!("{name}/{}", m.as_str().unwrap())),
            ),
            None => {
                out.insert(name.to_string());
            }
        }
    }
    out
}

fn unclassified_message(name: &str) -> String {
    format!(
        "entry '{name}' is in the repo's default list but neither classified in the ledger nor \
         excluded; append a row for '{name}' to crates/quarto-core/filter-host/ledger.jsonl and run \
         cargo xtask gen-excluded, or exclude it with its required fields; see CONTRACT.md, \
         Contributing"
    )
}

fn dropped_message(name: &str) -> String {
    let (bundle, member) = name.split_once('/').unwrap_or((name, name));
    format!(
        "profile drops member '{member}' of '{bundle}' that the repo no longer defines; update \
         crates/quarto-core/filter-host/filters/modules/quarto-host-profile.lua or the ledger"
    )
}

/// Every error of one resolved list against the excluded table and the ledger.
/// `conditions` are the `when` parameters that are set for this resolution.
fn classify(dump: &Value, ledger: &str, format: &str, conditions: &[&str]) -> Vec<String> {
    let classified = classified(ledger);
    let listed: BTreeSet<String> = listed(dump).into_iter().collect();
    let excluded = dump["excluded"].as_object().cloned().unwrap_or_default();
    let required: Vec<&str> = dump["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let registry = dump["registry"].as_array().unwrap();
    let internal = dump["modes"]["crossref_numbering"] == "internal";

    let applies = |name: &str| {
        excluded.get(name).is_some_and(|row| {
            if let Some(formats) = row["formats"].as_array() {
                formats.iter().any(|f| f == format)
            } else if let Some(param) = row["when"]["param"].as_str() {
                conditions.contains(&param)
            } else {
                true
            }
        })
    };

    let mut errors = Vec::new();
    for row in registry.iter().filter(|r| r["origin"] == "default") {
        let name = row["name"].as_str().unwrap();
        if applies(name) {
            continue;
        }
        let gated = row["segment"] == "crossref" && !internal;
        if !classified.contains(name) || !(listed.contains(name) || gated) {
            errors.push(unclassified_message(name));
        }
    }
    for name in &required {
        if excluded.contains_key(*name) {
            errors.push(format!("required entry '{name}' is excluded"));
        } else if !listed.contains(*name) {
            errors.push(format!("required entry '{name}' is missing"));
        }
    }
    let names: BTreeSet<&str> = registry
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    for (name, row) in &excluded {
        if !names.contains(name.as_str()) {
            errors.push(dropped_message(name));
        }
        if row["formats"].is_null() && row["when"].is_null() && listed.contains(name) {
            errors.push(format!(
                "'{name}' is both in the profile's assembly and in the excluded table"
            ));
        }
    }
    errors
}

fn ledger() -> String {
    std::fs::read_to_string(host_dir().join("ledger.jsonl")).unwrap()
}

/// Revert hunk: delete a ledger row, or drop a name from the assembly.
#[test]
fn every_default_entry_is_classified() {
    assert_pandoc_available();
    let share = extract_share();
    let ledger = ledger();
    for format in FORMATS {
        let dump = dump_in(share.path(), format, blob_for(format));
        let mut conditions: BTreeSet<String> = BTreeSet::new();
        for row in dump["excluded"].as_object().into_iter().flatten() {
            if let Some(param) = row.1["when"]["param"].as_str() {
                conditions.insert(param.to_string());
            }
        }
        let errors = classify(&dump, &ledger, format, &[]);
        assert!(errors.is_empty(), "{format}: {errors:#?}");
        for param in conditions {
            let mut blob = blob_for(format).clone();
            blob[&param] = json!(true);
            let dump = dump_in(share.path(), format, &blob);
            let errors = classify(&dump, &ledger, format, &[&param]);
            assert!(errors.is_empty(), "{format} with {param}: {errors:#?}");
        }
    }
}

/// A dump of three entries, one of them required, for the rules that the real
/// list does not exercise while the ledger is all `kept`.
fn small_dump(listed: &[&str], excluded: Value) -> Value {
    let entry =
        |name: &str, segment: &str| json!({"name": name, "origin": "default", "segment": segment});
    json!({
        "modes": {"crossref_numbering": "external"},
        "required": ["flags"],
        "excluded": excluded,
        "registry": [entry("flags", "pre"), entry("b/x", "pre"), entry("c", "crossref")],
        "list": listed.iter().map(|n| json!({"name": n, "kind": "entry"})).collect::<Vec<_>>(),
    })
}

fn rows(names: &[(&str, &str, &str)]) -> String {
    names
        .iter()
        .map(|(entry, verdict, corpus)| {
            format!(
                "{}\n",
                json!({"entry": entry, "verdict": verdict, "corpus_id": corpus})
            )
        })
        .collect()
}

const ALL_KEPT: &[(&str, &str, &str)] = &[
    ("flags", "kept", "bootstrap"),
    ("b/x", "kept", "bootstrap"),
    ("c", "kept", "bootstrap"),
];

#[test]
fn classification_fails_with_its_messages() {
    let ledger = rows(ALL_KEPT);
    let ok = small_dump(&["flags", "b/x"], json!({}));
    assert_eq!(classify(&ok, &ledger, "docx", &[]), Vec::<String>::new());

    // the external-numbering gate licenses `c`, the crossref entry, only
    let missing = small_dump(&["flags"], json!({}));
    assert_eq!(
        classify(&missing, &ledger, "docx", &[]),
        [unclassified_message("b/x")]
    );
    let mut internal = ok.clone();
    internal["modes"]["crossref_numbering"] = json!("internal");
    assert_eq!(
        classify(&internal, &ledger, "docx", &[]),
        [unclassified_message("c")]
    );

    // no ledger row
    assert_eq!(
        classify(&ok, &rows(&ALL_KEPT[..1]), "docx", &[]),
        [unclassified_message("b/x"), unclassified_message("c")]
    );
    // a removal judged on an older corpus is stale
    let stale = rows(&[
        ("flags", "kept", "c1"),
        ("b/x", "removed", "c1"),
        ("c", "kept", "c2"),
    ]);
    assert_eq!(
        classify(&ok, &stale, "docx", &[]),
        [unclassified_message("b/x")]
    );

    // a row with `formats` applies to those formats only
    let by_format = small_dump(&["flags"], json!({"b/x": {"formats": ["typst"]}}));
    assert_eq!(
        classify(&by_format, &ledger, "typst", &[]),
        Vec::<String>::new()
    );
    assert_eq!(
        classify(&by_format, &ledger, "docx", &[]),
        [unclassified_message("b/x")]
    );
    // a row with `when` applies when its parameter is set
    let by_when = small_dump(
        &["flags"],
        json!({"b/x": {"when": {"param": "single-file-book"}}}),
    );
    assert_eq!(
        classify(&by_when, &ledger, "docx", &["single-file-book"]),
        Vec::<String>::new()
    );
    assert_eq!(
        classify(&by_when, &ledger, "docx", &[]),
        [unclassified_message("b/x")]
    );

    // required names
    let excluded_required = small_dump(&["b/x"], json!({"flags": {"formats": ["epub"]}}));
    assert_eq!(
        classify(&excluded_required, &ledger, "docx", &[])
            .last()
            .unwrap(),
        "required entry 'flags' is excluded"
    );
    assert!(
        classify(&small_dump(&["b/x"], json!({})), &ledger, "docx", &[])
            .contains(&"required entry 'flags' is missing".to_string())
    );

    // both listed and excluded
    let both = small_dump(&["flags", "b/x"], json!({"b/x": {"status": "inert"}}));
    assert_eq!(
        classify(&both, &ledger, "docx", &[]),
        ["'b/x' is both in the profile's assembly and in the excluded table"]
    );
    let gone = small_dump(&["flags", "b/x"], json!({"b/y": {"status": "inert"}}));
    assert_eq!(
        classify(&gone, &ledger, "docx", &[]),
        [dropped_message("b/y")]
    );
}

/// An `excluded` entry gated on a parameter must not be given that parameter
/// by the front end, unless it is excluded only `when` the parameter is set. Flag gates are computed in Lua from the document, so each
/// needs its own render test; none exists, so none may be excluded yet.
fn gate_errors(excluded: &Value, blobs: &BTreeMap<String, Value>) -> Vec<String> {
    let mut errors = Vec::new();
    for (name, row) in excluded.as_object().into_iter().flatten() {
        if let Some(param) = row["gate"]["param"].as_str()
            && row["when"]["param"].as_str() != Some(param)
        {
            for (recording, blob) in blobs {
                if !blob[param].is_null() && blob[param] != json!(false) {
                    errors.push(format!(
                        "'{name}' is inert, but {recording} supplies '{param}'"
                    ));
                }
            }
        }
        if !row["gate"]["flag"].is_null() {
            errors.push(format!(
                "'{name}' is gated on a flag and has no render test"
            ));
        }
    }
    errors
}

#[test]
fn excluded_gates_are_not_supplied() {
    assert_pandoc_available();
    let share = extract_share();
    let dump = dump_in(share.path(), "docx", blob_for("docx"));
    assert_eq!(
        gate_errors(&dump["excluded"], blobs()),
        Vec::<String>::new()
    );

    let synthetic = json!({
        "a": {"gate": {"param": "single-file-book"}},
        "b": {"gate": {"flag": "has_x"}},
        "c": {"gate": {"param": "single-file-book"}, "when": {"param": "single-file-book"}},
    });
    let errors = gate_errors(&synthetic, blobs());
    assert!(
        errors.iter().any(|e| e.contains("book-typst")),
        "{errors:?}"
    );
    assert!(errors.iter().any(|e| e.contains("flag")), "{errors:?}");
    assert!(!errors.iter().any(|e| e.starts_with("'c'")), "{errors:?}");
}

// ---------------------------------------------------------------------
// Ordering and the TeX markers
// ---------------------------------------------------------------------

#[test]
fn every_resolved_list_keeps_the_ordering_rows() {
    assert_pandoc_available();
    let share = extract_share();
    let pairs = contract()["ordering"].as_array().unwrap();
    for format in FORMATS {
        let names = listed(&dump_in(share.path(), format, blob_for(format)));
        let at = |name: &str| names.iter().position(|n| n == name);
        for pair in pairs {
            let (before, after) = (
                pair["before"].as_str().unwrap(),
                pair["after"].as_str().unwrap(),
            );
            if let (Some(a), Some(b)) = (at(before), at(after)) {
                assert!(a < b, "{format}: {before} must run before {after}");
            }
        }
        let shim = at("quarto2-wire-shim").expect("the shim runs");
        assert!(
            shim > at("init-knitr-syntax-fixup").unwrap(),
            "{format}: the shim follows init"
        );
        assert!(
            shim < at("normalize-draft").unwrap(),
            "{format}: the shim precedes normalize"
        );
    }
}

/// Each TeX marker the postprocessor resolves is emitted by an entry that
/// every TeX-family list runs.
///
/// Revert hunk: drop one of the entries from the profile.
#[test]
fn tex_markers_are_emitted_by_listed_entries() {
    assert_pandoc_available();
    let mapping = read_json(host_dir().join("tex-markers.json"));
    let mapping = mapping.as_object().unwrap();
    assert_eq!(mapping.len(), 8, "six marker pairs fill eight slots");

    let lua: String = share_tree_entries()
        .iter()
        .filter(|e| e.rel_path.starts_with("filters/") && e.rel_path.ends_with(".lua"))
        .map(|e| String::from_utf8_lossy(e.bytes).into_owned())
        .collect();
    let slots = std::fs::read_to_string(manifest_dir().join("src/tex_fixup/mod.rs")).unwrap();

    let share = extract_share();
    let lists: Vec<Vec<String>> = TEX_FAMILY
        .iter()
        .map(|f| listed(&dump_in(share.path(), f, blob_for(f))))
        .collect();
    for (slot, row) in mapping {
        assert!(
            slots.contains(&format!("\"{slot}\"")),
            "unknown slot {slot}"
        );
        let token = row["token"].as_str().unwrap();
        assert!(lua.contains(token), "no filter emits {token}");
        for entry in row["lua_entries"].as_array().unwrap() {
            let entry = entry.as_str().unwrap();
            for (format, list) in TEX_FAMILY.iter().zip(&lists) {
                assert!(
                    list.iter().any(|n| n == entry),
                    "{format} does not run {entry}, which emits the {slot} marker"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------
// The contract
// ---------------------------------------------------------------------

/// The `api_version` q2's profile was last checked against.
const PROFILE_API_RECORDED_AGAINST: u64 = 1;

#[test]
fn the_profile_fits_the_schema() {
    let share = extract_share();
    let profile = lua_json(&profile_script(
        share.path(),
        "{}",
        "local keys = {}\n\
         for k in pairs(profile) do table.insert(keys, k) end\n\
         print(pandoc.json.encode({ keys = keys, api_version = profile.api_version }))",
    ));
    let allowed = contract()["profile_keys"].as_array().unwrap();
    for key in profile["keys"].as_array().unwrap() {
        assert!(allowed.contains(key), "{key} is not in the schema");
    }
    assert_eq!(contract()["api_version"], PROFILE_API_RECORDED_AGAINST);
    assert_eq!(profile["api_version"], PROFILE_API_RECORDED_AGAINST);
}

/// The keys q2 supplies: those of the recorded blobs, and the literal keys the
/// params code inserts.
fn supplied_keys() -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = blobs()
        .values()
        .flat_map(|blob| blob.as_object().unwrap().keys().cloned())
        .collect();
    let literal = regex::Regex::new(r#"insert\(\s*"([A-Za-z0-9_-]+)""#).unwrap();
    for entry in std::fs::read_dir(manifest_dir().join("src/pandoc_filters")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(path).unwrap();
            keys.extend(literal.captures_iter(&text).map(|c| c[1].to_string()));
        }
    }
    keys
}

/// Whether `supplied` answers the schema's `key`, which may hold a `*`.
fn answers(key: &str, supplied: &str) -> bool {
    match key.split_once('*') {
        Some((head, tail)) => {
            supplied.len() >= head.len() + tail.len()
                && supplied.starts_with(head)
                && supplied.ends_with(tail)
        }
        None => key == supplied,
    }
}

/// Every parameter the filters read is supplied by q2, or listed with an owner
/// and a reason.
#[test]
fn every_param_is_supplied_or_listed() {
    let unsupplied = read_json(host_dir().join("unsupplied-params.json"));
    let unsupplied = unsupplied.as_object().unwrap();
    for (key, row) in unsupplied {
        for field in ["owner", "reason"] {
            assert!(
                row[field].as_str().is_some_and(|s| !s.is_empty()),
                "{key} lacks {field}"
            );
        }
    }
    let supplied = supplied_keys();
    let mut missing = Vec::new();
    let mut schema_keys = BTreeSet::new();
    for row in contract()["params"].as_array().unwrap() {
        let key = row["key"].as_str().unwrap();
        schema_keys.insert(key);
        if !supplied.iter().any(|s| answers(key, s)) && !unsupplied.contains_key(key) {
            missing.push(key);
        }
    }
    assert!(
        missing.is_empty(),
        "the filters read parameters that q2 neither supplies nor lists in \
         filter-host/unsupplied-params.json: {missing:?}"
    );
    for key in unsupplied.keys() {
        assert!(
            schema_keys.contains(key.as_str()),
            "{key} is listed as unsupplied, but no filter reads it"
        );
        assert!(
            !supplied.iter().any(|s| answers(key, s)),
            "{key} is listed as unsupplied, but q2 supplies it"
        );
    }
}

/// The shared filters inline CSS with Quarto 1's `juice` script, which q2 does
/// not ship, so q2's profile supplies the service: the HTML goes through the q2
/// binary, and is left as it is when there is none.
#[test]
fn inline_css_goes_through_the_q2_binary() {
    assert_pandoc_available();
    let share = extract_share();
    let body = "\
local calls = {}
pandoc.pipe = function(cmd, args, input)
  table.insert(calls, cmd .. ' ' .. table.concat(args, ' '))
  return 'inlined ' .. input
end
local inline_css = profile.services.inline_css
quarto = { config = { cli_path = function() return nil end },
           log = { error = function() end } }
print(inline_css('<p>'))
quarto.config.cli_path = function() return 'q2-bin' end
print(inline_css('<p>'))
pandoc.pipe = function() error('boom') end
print(inline_css('<p>'))
print(table.concat(calls, ';'))
";
    let (ok, stdout, stderr) = pandoc_lua(&profile_script(share.path(), "{}", body));
    assert!(ok, "{stderr}");
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        ["<p>", "inlined <p>", "<p>", "q2-bin call inline-css",]
    );
}

/// The external-numbering guard for LaTeX and Typst is q2's.
#[test]
fn external_numbering_on_tex_or_typst_fails_in_the_profile() {
    let share = extract_share();
    for latex in [true, false] {
        let body = format!(
            "FORMAT = 'x'\n\
             profile.assembly({{ mode = profile.modes, param = param, FORMAT = FORMAT,\n\
             \x20 format = {{ isLatexOutput = function() return {latex} end,\n\
             \x20            isTypstOutput = function() return {typst} end }} }})",
            typst = !latex
        );
        let (ok, _, stderr) = pandoc_lua(&profile_script(
            share.path(),
            "{ ['crossref-numbering'] = 'external' }",
            &body,
        ));
        assert!(!ok);
        assert!(
            stderr.contains("crossref-numbering: external is not currently supported"),
            "{stderr}"
        );
    }
}

/// The shim reads a mode only inside a handler: at load time the loader has not
/// configured the profile's modes yet.
#[test]
fn the_shim_reads_no_mode_at_load() {
    let share = extract_share();
    let shim = share.path().join("filters").join("quarto2-shim.lua");
    let source = std::fs::read_to_string(&shim).unwrap();
    assert!(
        source.contains("_quarto.host.mode(\"crossref_numbering\")"),
        "the shim reads the crossref numbering mode"
    );
    assert!(!source.contains("assign_crossref_numbers"));
    let (ok, _, stderr) = pandoc_lua(&format!(
        "_quarto = {{ host = {{ mode = function() assert(false, 'mode read at load') end }} }}\n\
         quarto = {{ json = {{}} }}\n\
         dofile({})",
        lua_path(&shim)
    ));
    assert!(ok, "{stderr}");

    let modes = contract()["modes"].as_object().unwrap();
    let reads = regex::Regex::new(r#"_quarto\.host\.(mode|service)\(([^)]*)\)"#).unwrap();
    for read in reads.captures_iter(&source) {
        let name = read[2].trim_matches('"');
        assert_eq!(&read[1], "mode", "the shim reads no service");
        assert!(modes.contains_key(name), "unknown mode {name}");
    }
}

/// What the shim reads of Quarto 1's Lua state: each read is still in the shim,
/// and the filters still define it. The global functions are pinned by their
/// arities in `pandoc_shim`.
#[test]
fn the_shims_quarto_reads_are_pinned() {
    // (text in the shim, file of the filters, text defining it there)
    const READS: &[(&str, &str, &str)] = &[
        (
            "indexAddEntry(",
            "crossref/index.lua",
            "function indexAddEntry(",
        ),
        (
            "crossref.index.entries",
            "crossref/index.lua",
            "crossref.index.entries",
        ),
        (
            "crossref.categories.by_ref_type",
            "mainstateinit.lua",
            "by_ref_type",
        ),
        (
            "custom_ref_command",
            "crossref/custom.lua",
            "custom_ref_command =",
        ),
        (
            "crossref.using_theorems",
            "mainstateinit.lua",
            "using_theorems",
        ),
        ("crossref.maxHeading", "crossref/options.lua", "maxHeading"),
        (
            "renderEquation(eq, label, alt,",
            "crossref/equations.lua",
            "function renderEquation(eq, label, alt, order)",
        ),
        (
            "refNumberOption",
            "crossref/format.lua",
            "function refNumberOption(",
        ),
    ];
    let share = extract_share();
    let filters = share.path().join("filters");
    let shim = std::fs::read_to_string(filters.join("quarto2-shim.lua")).unwrap();
    for (read, file, definition) in READS {
        assert!(shim.contains(read), "the shim no longer reads {read}");
        let text = std::fs::read_to_string(filters.join(file)).unwrap();
        assert!(
            text.contains(definition),
            "{file} no longer defines {definition}"
        );
    }
}

// ---------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------

/// What a user sees when the profile `source` replaces q2's: the failure of a
/// docx run, classified as a render classifies it.
fn loader_failure(source: &str) -> String {
    let share = extract_share();
    std::fs::write(
        modules(share.path()).join("quarto-host-profile.lua"),
        source,
    )
    .unwrap();
    let work = tempfile::tempdir().unwrap();
    let outcome = run_main_lua_in_share(
        share.path(),
        EMPTY_AST,
        "docx",
        &blob_for("docx").to_string(),
        &work.path().join("out"),
        &[],
    );
    assert!(!outcome.status.success(), "{}", outcome.stderr);
    let error = classify_pandoc_completion(
        "pandoc",
        false,
        &outcome.status.to_string(),
        &outcome.stderr,
        &work.path().join("input.json"),
    )
    .expect_err("a non-zero exit is an error");
    format!("{error:?}")
}

fn assert_loader_failure(source: &str, message: &str) {
    let report = loader_failure(source);
    assert!(report.contains("Q-20-3"), "{report}");
    assert!(report.contains("quarto-host-profile: "), "{report}");
    assert!(report.contains(message), "expected {message:?} in {report}");
}

#[test]
fn a_profile_with_a_syntax_error_is_q_20_3() {
    assert_loader_failure("return {", "cannot load quarto-host-profile.lua");
}

#[test]
fn a_profile_that_is_not_a_table_is_q_20_3() {
    assert_loader_failure("return 5", "did not return a table");
}

#[test]
fn a_profile_that_raises_is_q_20_3() {
    assert_loader_failure("assert(false, 'boom') return {}", "failed: ");
}

#[test]
fn a_profile_of_another_api_version_is_q_20_3() {
    assert_loader_failure(
        "return { api_version = 99 }",
        "this indicates a Quarto build inconsistency; please report",
    );
}

#[test]
fn a_profile_with_an_unknown_mode_is_q_20_3() {
    assert_loader_failure(
        "return { api_version = 1, assembly = function() return {} end, modes = { nope = 'x' } }",
        "unknown mode 'nope'",
    );
}

#[test]
fn a_profile_that_registers_twice_is_q_20_3() {
    assert_loader_failure(
        "return { api_version = 1, assembly = function() return {} end, register = function(host)\n\
         \x20 host.add_entry({ name = 'flags', filter = {} })\n\
         end }",
        "registered twice",
    );
}

#[test]
fn a_share_tree_without_the_profile_is_an_internal_error() {
    let entry = |path: &str| ShareEntry {
        rel_path: path.to_string(),
        bytes: b"",
    };
    assert!(assert_host_profile_present(&[entry(HOST_PROFILE_ENTRY)]).is_ok());
    assert!(assert_host_profile_present(share_tree_entries()).is_ok());
    let error = assert_host_profile_present(&[entry("filters/main.lua")]).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("Q-0-1"));
    assert!(
        format!("{error:?}").contains(
            "embedded filter tree lacks filters/modules/quarto-host-profile.lua; rebuild the \
             embeds (cargo xtask build-all) or re-pull the subtree (cargo xtask \
             pull-pandoc-resources pull --from <clone> --ref <tag-or-sha>)"
        ),
        "{error:?}"
    );
}

/// Loading the profile leaves `package.path` as it was, with or without one.
#[test]
fn loading_the_profile_leaves_package_path_alone() {
    let mut seen = Vec::new();
    for present in [true, false] {
        let share = extract_share();
        if !present {
            std::fs::remove_file(modules(share.path()).join("quarto-host-profile.lua")).unwrap();
        }
        let main = share.path().join("filters").join("main.lua");
        let source = std::fs::read_to_string(&main).unwrap();
        let build = "local quarto_filter_list = quarto_filter_loader.build()\n";
        assert!(source.contains(build));
        let report = "io.stderr:write('PATH ' .. tostring(package.path == before) .. '\\n')\n";
        std::fs::write(
            &main,
            source.replace(
                build,
                &format!("local before = package.path\n{build}{report}"),
            ),
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let outcome = run_main_lua_in_share(
            share.path(),
            EMPTY_AST,
            "docx",
            &blob_for("docx").to_string(),
            &work.path().join("out"),
            &[],
        );
        assert!(outcome.stderr.contains("PATH true"), "{}", outcome.stderr);
        seen.push(present);
    }
    assert_eq!(seen, [true, false]);
}

// ---------------------------------------------------------------------
// Real renders
// ---------------------------------------------------------------------

fn render_docx(source: &str, files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    for (name, contents) in files {
        std::fs::write(dir.join(name), contents).unwrap();
    }
    let input = dir.join("f.qmd");
    std::fs::write(&input, source).unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    render_document_to_file(
        &input,
        "docx",
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .expect("docx render should succeed");
    (temp, dir)
}

/// An exported `QUARTO_HOST_DUMP` never makes a render write a file.
#[test]
fn a_render_ignores_an_exported_dump_variable() {
    assert_pandoc_available();
    let dump = tempfile::tempdir().unwrap();
    let path = dump.path().join("dump.json");
    // SAFETY: nextest runs each test in its own process, and nothing else
    // reads the environment before the render below.
    unsafe { std::env::set_var("QUARTO_HOST_DUMP", &path) };
    let _rendered = render_docx("Hello.\n", &[]);
    assert!(!path.exists(), "the render wrote a dump");
}

#[test]
fn every_entry_point_marker_is_in_every_list() {
    assert_pandoc_available();
    let share = extract_share();
    for format in FORMATS {
        let dump = dump_in(share.path(), format, blob_for(format));
        let markers: Vec<&str> = dump["list"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["kind"] == "marker")
            .map(|r| r["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            markers,
            [
                "pre-ast",
                "post-ast",
                "pre-quarto",
                "post-quarto",
                "pre-render",
                "post-render",
                "pre-finalize",
                "post-finalize"
            ],
            "{format}"
        );
    }
}

/// User filters run at their markers through q2's profile. A filter named like
/// a registry entry is injected by path and collides with nothing.
///
/// The JSON filter is a shell script, so the test is Unix only.
#[cfg(unix)]
#[test]
fn user_filters_run_at_their_entry_points() {
    use std::os::unix::fs::PermissionsExt;
    assert_pandoc_available();
    let log = tempfile::tempdir().unwrap();
    let log = log.path().join("order.txt");
    let lua = format!(
        "return {{ {{ Pandoc = function(doc)\n\
         \x20 local f = assert(io.open({}, 'a'))\n\
         \x20 f:write('lua\\n')\n\
         \x20 f:close()\n\
         end }} }}\n",
        lua_path(&log)
    );
    let script = format!("#!/bin/sh\necho json >> '{}'\nexec cat\n", log.display());

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let exe = dir.join("second.sh");
    std::fs::write(&exe, script).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("normalize.lua"), lua).unwrap();
    // declared in the reverse of the order they run
    let input = dir.join("f.qmd");
    std::fs::write(
        &input,
        "---\nfilters:\n  - at: post-render\n    type: json\n    path: second.sh\n  \
         - at: pre-quarto\n    path: normalize.lua\n---\n\nHello.\n",
    )
    .unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    render_document_to_file(
        &input,
        "docx",
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .expect("docx render should succeed");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "lua\njson\n");
}

// ---------------------------------------------------------------------
// Replays (Unix only, as the replay oracle is)
// ---------------------------------------------------------------------

#[cfg(unix)]
mod replays {
    use super::*;
    use crate::pandoc_replay_identity::pandoc_is_pinned;
    use quarto_pandoc_recording::replay::{
        Overrides, ReplayResult, canonical_work_dir, replay_with,
    };

    fn copy_tree(from: &Path, to: &Path) {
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

    fn replay_in(recording: &Path, share: &Path, work_name: &str) -> ReplayResult {
        let work = canonical_work_dir(work_name);
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).unwrap();
        let overrides = Overrides {
            share_dir: Some(share.to_path_buf()),
            ..Overrides::default()
        };
        replay_with(
            recording,
            &recordings(),
            Path::new("pandoc"),
            &work,
            &overrides,
        )
        .unwrap()
    }

    /// A profile in pandoc's working directory is not q2's and is never loaded.
    ///
    /// Revert hunk: load the profile with `require` in the loader.
    #[test]
    fn a_stray_profile_in_the_working_directory_is_ignored() {
        if !pandoc_is_pinned() {
            eprintln!("SKIPPED: the replay needs pandoc at the pin");
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let recording = temp.path().join("crossrefs-docx");
        copy_tree(&recordings().join("crossrefs-docx"), &recording);
        let stray = recording.join("fs/modules/quarto-host-profile.lua");
        std::fs::create_dir_all(stray.parent().unwrap()).unwrap();
        std::fs::write(stray, "assert(false, 'STRAY PROFILE LOADED')").unwrap();

        let share = extract_share();
        let result = replay_in(&recording, share.path(), "stray-profile");
        assert_eq!(result.status, 0, "{}", result.stderr);
        assert!(!result.stderr.contains("STRAY"), "{}", result.stderr);
    }

    /// Dropping `resource_refs_image` for a single-file book leaves the other
    /// members of its bundle running. The profile drops it through the
    /// excluded table's `when` row; a copy without the row keeps it, which
    /// anchors the image twice.
    #[test]
    fn a_profile_can_drop_one_member_of_a_bundle() {
        if !pandoc_is_pinned() {
            eprintln!("SKIPPED: the replay needs pandoc at the pin");
            return;
        }
        let run = |drop: bool| {
            let share = extract_share();
            if !drop {
                let excluded = modules(share.path()).join("quarto-host-excluded.lua");
                let source = std::fs::read_to_string(&excluded).unwrap();
                let row = "[\"init-metadata-resource-refs/resource_refs_image\"]";
                assert!(source.contains(row), "the row 9 exclusion moved");
                std::fs::write(&excluded, source.replace(row, "[\"unused\"]")).unwrap();
            }
            replay_in(
                &recordings().join("book-typst"),
                share.path(),
                if drop { "drop-member" } else { "keep-member" },
            )
        };
        let kept = run(false);
        let dropped = run(true);
        assert_eq!(dropped.status, 0, "{}", dropped.stderr);
        assert!(
            dropped.output == dropped.reference,
            "dropping the member matches the recording"
        );
        assert!(
            kept.output != kept.reference,
            "keeping it anchors the image twice"
        );
    }
}
