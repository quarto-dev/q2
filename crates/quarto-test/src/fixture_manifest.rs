/*
 * quarto-test/src/fixture_manifest.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The manifest check of the TeX fixture corpus (plan 6.3a).
 */

//! The manifest check for a directory of fixture documents.
//!
//! A fixture topic directory holds `.qmd` documents and one `manifest.toml`
//! that lists them:
//!
//! ```toml
//! [[fixture]]
//! path = "smoke.qmd"          # relative to the directory, `/` separators
//! gates = ["network"]         # optional; names from `KNOWN_GATES`
//! ```
//!
//! Further keys per entry (`feature`, `plan`, `expect-fail`, `requires`, ...)
//! are allowed and ignored here; the plans that own them check them
//! (plan 6.12 compares `expect-fail` and `requires` with the document).
//!
//! The check enforces three rules: every `.qmd` under the directory is listed,
//! every entry names an existing file, and every gate is a known name. The
//! corpus lives in two trees that share this checker: the golden inputs
//! (`quarto-core/tests/fixtures/tex/<topic>/`) and the smoke documents that
//! carry gates (`quarto/tests/smoke-all/tex/{new,q1}/`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The gate names a manifest entry may use.
///
/// - `network`: the document fetches a remote resource.
/// - `rsvg-convert`: the document converts SVG (the vendored `pdf-images.lua`).
/// - `compile`: the document needs a TeX engine to build a PDF.
/// - `ghostscript`: the document needs `gs` (the EPS conversion, `estopdf`).
/// - `r-knitr`: the document runs knitr (plan 9.6).
/// - `jupyter`: the document runs a Python kernel with `ipykernel`,
///   `matplotlib` and `pandas` (plan 9.6).
/// - `context`: the document needs the `context` binary to build a PDF (plan 7.3).
pub const KNOWN_GATES: &[&str] = &[
    "network",
    "rsvg-convert",
    "compile",
    "ghostscript",
    "r-knitr",
    "jupyter",
    "context",
];

/// The file name of a manifest.
pub const MANIFEST_NAME: &str = "manifest.toml";

/// One `[[fixture]]` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    /// Path of the document relative to the manifest's directory.
    pub path: String,
    /// Gates the document needs; a subset of [`KNOWN_GATES`].
    pub gates: Vec<String>,
    /// The `expect-fail` reason recorded per test key (plan 6.12), as
    /// `expect-fail = { pdf = "plan 6.5a: ..." }`.
    pub expect_fail: BTreeMap<String, String>,
    /// The tools the document's `tests.run.requires` names.
    pub requires: Vec<String>,
    /// `split-of = "<path>"`: this document is the expected-failure twin of
    /// another entry, split off by the LaTeX test audit (plan 3.2) so that the
    /// original keeps only live assertions. The twin carries the failing ones
    /// under its own `expect-fail` tag.
    pub split_of: Option<String>,
}

/// Parse the text of a manifest. Structural problems come back as messages.
pub fn parse_manifest(text: &str) -> Result<Vec<ManifestEntry>, String> {
    let doc: toml::Table = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    let Some(fixtures) = doc.get("fixture") else {
        return Ok(Vec::new());
    };
    let items = fixtures
        .as_array()
        .ok_or("`fixture` must be an array of tables (`[[fixture]]`)")?;
    let mut entries = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let table = item
            .as_table()
            .ok_or_else(|| format!("fixture #{} is not a table", i + 1))?;
        let path = table
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("fixture #{} has no string `path`", i + 1))?
            .to_string();
        let mut gates = Vec::new();
        if let Some(g) = table.get("gates") {
            let arr = g
                .as_array()
                .ok_or_else(|| format!("`gates` of {path} must be an array of strings"))?;
            for gate in arr {
                let name = gate
                    .as_str()
                    .ok_or_else(|| format!("`gates` of {path} must be an array of strings"))?;
                gates.push(name.to_string());
            }
        }
        let mut expect_fail = BTreeMap::new();
        if let Some(table) = table.get("expect-fail") {
            let table = table.as_table().ok_or_else(|| {
                format!("`expect-fail` of {path} must be a table of test key = reason")
            })?;
            for (key, reason) in table {
                let reason = reason
                    .as_str()
                    .ok_or_else(|| format!("`expect-fail.{key}` of {path} must be a string"))?;
                expect_fail.insert(key.clone(), reason.to_string());
            }
        }
        let mut requires = Vec::new();
        if let Some(r) = table.get("requires") {
            let arr = r
                .as_array()
                .ok_or_else(|| format!("`requires` of {path} must be an array of strings"))?;
            for item in arr {
                let name = item
                    .as_str()
                    .ok_or_else(|| format!("`requires` of {path} must be an array of strings"))?;
                requires.push(name.to_string());
            }
        }
        let split_of = match table.get("split-of") {
            None => None,
            Some(v) => Some(
                v.as_str()
                    .ok_or_else(|| format!("`split-of` of {path} must be a string"))?
                    .to_string(),
            ),
        };
        entries.push(ManifestEntry {
            path,
            gates,
            expect_fail,
            requires,
            split_of,
        });
    }
    Ok(entries)
}

/// Read and parse `dir/manifest.toml`.
pub fn load_manifest(dir: &Path) -> Result<Vec<ManifestEntry>, String> {
    let file = dir.join(MANIFEST_NAME);
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    parse_manifest(&text).map_err(|e| format!("{}: {e}", file.display()))
}

/// Every `.qmd` under `dir`, as `/`-separated paths relative to `dir`.
fn qmd_files(dir: &Path) -> Result<BTreeSet<String>, String> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeSet<String>) -> Result<(), String> {
        let read =
            std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        for entry in read {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                walk(base, &path, out)?;
            } else if path.extension().is_some_and(|e| e == "qmd") {
                let rel = path.strip_prefix(base).map_err(|e| e.to_string())?;
                let parts: Vec<_> = rel.iter().map(|c| c.to_string_lossy()).collect();
                out.insert(parts.join("/"));
            }
        }
        Ok(())
    }
    let mut out = BTreeSet::new();
    walk(dir, dir, &mut out)?;
    Ok(out)
}

/// Check one directory against its manifest. Returns one message per problem
/// (empty when the directory is consistent).
pub fn check_manifest_dir(dir: &Path) -> Vec<String> {
    let entries = match load_manifest(dir) {
        Ok(e) => e,
        Err(e) => return vec![e],
    };
    let on_disk = match qmd_files(dir) {
        Ok(f) => f,
        Err(e) => return vec![e],
    };
    let mut problems = Vec::new();
    let mut listed = BTreeSet::new();
    for entry in &entries {
        if !listed.insert(entry.path.clone()) {
            problems.push(format!("{}: {} is listed twice", dir.display(), entry.path));
        }
        if !dir.join(&entry.path).is_file() {
            problems.push(format!(
                "{}: manifest entry {} does not exist",
                dir.display(),
                entry.path
            ));
        }
        if let Some(original) = &entry.split_of {
            if !entries.iter().any(|e| &e.path == original) {
                problems.push(format!(
                    "{}: {} split-of `{original}` is not listed",
                    dir.display(),
                    entry.path
                ));
            }
            if entry.expect_fail.is_empty() {
                problems.push(format!(
                    "{}: {} is a split twin without an expect-fail tag of its own",
                    dir.display(),
                    entry.path
                ));
            }
        }
        for gate in &entry.gates {
            if !KNOWN_GATES.contains(&gate.as_str()) {
                problems.push(format!(
                    "{}: {} names unknown gate `{gate}` (known: {})",
                    dir.display(),
                    entry.path,
                    KNOWN_GATES.join(", ")
                ));
            }
        }
    }
    for file in on_disk.difference(&listed) {
        problems.push(format!(
            "{}: {file} is not listed in {MANIFEST_NAME}",
            dir.display()
        ));
    }
    problems
}

/// The YAML front matter of a document, parsed.
fn front_matter(text: &str) -> Result<serde_yaml::Value, String> {
    // A Windows checkout may turn the fixtures' LF endings into CRLF.
    let text = &text.replace("\r\n", "\n");
    let rest = text.strip_prefix("---\n").ok_or("no YAML front matter")?;
    let end = rest
        .find("\n---\n")
        .or_else(|| rest.strip_suffix("\n---").map(str::len))
        .ok_or("unterminated YAML front matter")?;
    serde_yaml::from_str(&rest[..end]).map_err(|e| format!("front matter is not YAML: {e}"))
}

/// Check that every document's `expect-fail` tags and `tests.run.requires`
/// equal the manifest's record of them (plan 6.12): the manifest is the list
/// a feature plan reads to know which tags it must remove, so the two must
/// not drift. One message per difference.
pub fn check_document_records(dir: &Path) -> Vec<String> {
    let entries = match load_manifest(dir) {
        Ok(e) => e,
        Err(e) => return vec![e],
    };
    let mut problems = Vec::new();
    for entry in &entries {
        let file = dir.join(&entry.path);
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue; // `check_manifest_dir` reports the missing file
        };
        let meta = match front_matter(&text) {
            Ok(m) => m,
            Err(e) => {
                problems.push(format!("{}: {e}", file.display()));
                continue;
            }
        };
        let tests = meta
            .get("_quarto")
            .and_then(|q| q.get("tests"))
            .and_then(|t| t.as_mapping());
        let mut tagged = BTreeMap::new();
        let mut requires = Vec::new();
        for (key, value) in tests.into_iter().flatten() {
            let Some(key) = key.as_str() else { continue };
            if key == "run" {
                if let Some(r) = value.get("requires") {
                    requires = match r {
                        serde_yaml::Value::String(s) => vec![s.clone()],
                        serde_yaml::Value::Sequence(items) => items
                            .iter()
                            .filter_map(|i| i.as_str().map(str::to_string))
                            .collect(),
                        _ => Vec::new(),
                    };
                }
            } else if let Some(reason) = value.get("expect-fail").and_then(|r| r.as_str()) {
                tagged.insert(key.to_string(), reason.to_string());
            }
        }
        if tagged != entry.expect_fail {
            problems.push(format!(
                "{}: expect-fail in the document is {tagged:?} but the manifest records {:?}",
                file.display(),
                entry.expect_fail
            ));
        }
        if requires != entry.requires {
            problems.push(format!(
                "{}: requires in the document is {requires:?} but the manifest records {:?}",
                file.display(),
                entry.requires
            ));
        }
    }
    problems
}

/// True for a topic name: lowercase ASCII words joined by single `-`.
pub fn is_topic_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Check a corpus tree: `root/<topic>/...`. Every immediate subdirectory is a
/// topic with a valid name and a consistent manifest; no document sits
/// directly in `root`. A missing `root` is a problem. Returns the topic names
/// found and the problems.
pub fn check_manifest_tree(root: &Path) -> (Vec<String>, Vec<String>) {
    let mut topics = Vec::new();
    let mut problems = Vec::new();
    let read = match std::fs::read_dir(root) {
        Ok(r) => r,
        Err(e) => {
            problems.push(format!("cannot read {}: {e}", root.display()));
            return (topics, problems);
        }
    };
    let mut paths: Vec<_> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if !is_topic_name(&name) {
                problems.push(format!(
                    "{}: `{name}` is not a topic name (lowercase words joined by `-`)",
                    root.display()
                ));
            }
            problems.extend(check_manifest_dir(&path));
            topics.push(name);
        } else if path.extension().is_some_and(|e| e == "qmd") {
            problems.push(format!(
                "{}: document sits outside a topic directory",
                path.display()
            ));
        }
    }
    (topics, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn consistent_directory_has_no_problems() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "a.qmd", "x");
        write(t.path(), "sub/b.qmd", "x");
        write(
            t.path(),
            MANIFEST_NAME,
            "[[fixture]]\npath = \"a.qmd\"\n[[fixture]]\npath = \"sub/b.qmd\"\ngates = [\"network\", \"compile\"]\nplan = \"3.2\"\n",
        );
        assert_eq!(check_manifest_dir(t.path()), Vec::<String>::new());
        let entries = load_manifest(t.path()).unwrap();
        assert_eq!(entries[1].gates, ["network", "compile"]);
    }

    #[test]
    fn unlisted_document_is_reported() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "a.qmd", "x");
        write(t.path(), "extra.qmd", "x");
        write(t.path(), MANIFEST_NAME, "[[fixture]]\npath = \"a.qmd\"\n");
        let p = check_manifest_dir(t.path());
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("extra.qmd is not listed"), "{p:?}");
    }

    #[test]
    fn missing_file_duplicate_and_unknown_gate_are_reported() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "a.qmd", "x");
        write(
            t.path(),
            MANIFEST_NAME,
            "[[fixture]]\npath = \"a.qmd\"\ngates = [\"wifi\"]\n[[fixture]]\npath = \"a.qmd\"\n[[fixture]]\npath = \"gone.qmd\"\n",
        );
        let p = check_manifest_dir(t.path()).join("\n");
        assert!(p.contains("listed twice"), "{p}");
        assert!(p.contains("gone.qmd does not exist"), "{p}");
        assert!(p.contains("unknown gate `wifi`"), "{p}");
    }

    #[test]
    fn split_twin_must_name_a_listed_original_and_carry_its_own_tag() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "a.qmd", "x");
        write(t.path(), "a-xfail.qmd", "x");
        write(
            t.path(),
            MANIFEST_NAME,
            "[[fixture]]\npath = \"a.qmd\"\n[[fixture]]\npath = \"a-xfail.qmd\"\nsplit-of = \"a.qmd\"\nexpect-fail = { latex = \"plan 4.2: x\" }\n",
        );
        assert_eq!(check_manifest_dir(t.path()), Vec::<String>::new());
        let entries = load_manifest(t.path()).unwrap();
        assert_eq!(entries[0].split_of, None);
        assert_eq!(entries[1].split_of.as_deref(), Some("a.qmd"));

        // A twin of an unlisted original, and a twin with no tag of its own.
        write(
            t.path(),
            MANIFEST_NAME,
            "[[fixture]]\npath = \"a.qmd\"\n[[fixture]]\npath = \"a-xfail.qmd\"\nsplit-of = \"nope.qmd\"\n",
        );
        let p = check_manifest_dir(t.path()).join("\n");
        assert!(p.contains("split-of `nope.qmd` is not listed"), "{p}");
        assert!(
            p.contains("a-xfail.qmd is a split twin without an expect-fail"),
            "{p}"
        );
    }

    #[test]
    fn missing_or_malformed_manifest_is_reported() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "a.qmd", "x");
        assert!(check_manifest_dir(t.path())[0].contains("cannot read"));
        write(t.path(), MANIFEST_NAME, "[[fixture]]\nno_path = 1\n");
        assert!(check_manifest_dir(t.path())[0].contains("no string `path`"));
        write(t.path(), MANIFEST_NAME, "fixture = 3\n");
        assert!(check_manifest_dir(t.path())[0].contains("array of tables"));
    }

    #[test]
    fn tree_checks_every_topic_and_stray_documents() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "good/a.qmd", "x");
        write(
            t.path(),
            "good/manifest.toml",
            "[[fixture]]\npath = \"a.qmd\"\n",
        );
        write(t.path(), "Bad_Topic/a.qmd", "x");
        write(
            t.path(),
            "Bad_Topic/manifest.toml",
            "[[fixture]]\npath = \"a.qmd\"\n",
        );
        write(t.path(), "stray.qmd", "x");
        let (topics, problems) = check_manifest_tree(t.path());
        assert_eq!(topics, ["Bad_Topic", "good"]);
        let p = problems.join("\n");
        assert!(p.contains("`Bad_Topic` is not a topic name"), "{p}");
        assert!(p.contains("stray.qmd: document sits outside"), "{p}");
        assert_eq!(problems.len(), 2, "{p}");
    }

    #[test]
    fn topic_names() {
        for ok in ["smoke", "fixup-floats", "pdf-standard", "r2"] {
            assert!(is_topic_name(ok), "{ok}");
        }
        for bad in ["", "-a", "a-", "a--b", "A", "a_b", "a b"] {
            assert!(!is_topic_name(bad), "{bad}");
        }
    }

    /// A Windows checkout may convert fixtures to CRLF; the front matter reads the same.
    #[test]
    fn front_matter_reads_crlf_line_endings() {
        let lf = front_matter("---\ntitle: b\n---\n\nx\n").unwrap();
        let crlf = front_matter("---\r\ntitle: b\r\n---\r\n\r\nx\r\n").unwrap();
        assert_eq!(lf, crlf);
        assert!(front_matter("---\r\ntitle: b\r\n---").is_ok());
    }

    #[test]
    fn document_records_must_match_the_manifest() {
        let dir = tempfile::TempDir::new().unwrap();
        write(
            dir.path(),
            "a.qmd",
            "---\n_quarto:\n  tests:\n    run:\n      requires: [rsvg-convert]\n    pdf:\n      expect-fail: \"plan 6.5a: compile\"\n---\n\nx\n",
        );
        write(dir.path(), "b.qmd", "---\ntitle: b\n---\n\nx\n");
        write(
            dir.path(),
            MANIFEST_NAME,
            "[[fixture]]\npath = \"a.qmd\"\nrequires = [\"rsvg-convert\"]\nexpect-fail = { pdf = \"plan 6.5a: compile\" }\n\n[[fixture]]\npath = \"b.qmd\"\n",
        );
        assert_eq!(check_document_records(dir.path()), Vec::<String>::new());

        // Drift in either direction is reported.
        write(
            dir.path(),
            MANIFEST_NAME,
            "[[fixture]]\npath = \"a.qmd\"\nexpect-fail = { pdf = \"plan 6.5a: other\" }\n\n[[fixture]]\npath = \"b.qmd\"\nexpect-fail = { latex = \"plan 4.2: x\" }\n",
        );
        let problems = check_document_records(dir.path());
        assert_eq!(problems.len(), 3, "{problems:?}");
    }
}
