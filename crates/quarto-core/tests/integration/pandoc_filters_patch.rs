//! What the vendored filter tree must hold for the crossref and docx fixups
//! that q2 once carried as patches on Quarto 1's filters.
//!
//! P3's crossref-numbering patch (upstream PR quarto-dev/quarto-cli#14913) is
//! now in quarto-pandoc-resources itself, so no vendored file carries a patch
//! marker. #15077's `render_docx_fixups` backport (bd-ykjwiqcc) went the same
//! way when the pin moved to Quarto 1 `v1.12.4`, which contains it verbatim.

use std::path::{Path, PathBuf};

use walkdir::WalkDir;

/// The prefix of a comment marking a patch q2 carries on a Quarto 1 file.
const MARKER_PREFIX: &str = "QUARTO-PATCH(upstream PR quarto-dev/quarto-cli#";

fn filters_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crate dir has a parent")
        .parent()
        .expect("crates/ has a parent")
        .join("resources/pandoc-resources/filters")
}

fn read_filter(rel: &str) -> String {
    let path = filters_root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path:?}: {e}"))
}

/// T6.1a: a change to a Quarto 1 file belongs in quarto-pandoc-resources, not
/// in a marked patch here.
///
/// Revert hunk: add a `QUARTO-PATCH(upstream PR ...)` comment to any vendored
/// Lua file -> this goes RED.
#[test]
fn test_no_vendored_file_carries_a_patch_marker() {
    let root = filters_root();
    assert!(root.is_dir(), "{root:?} should be a directory");

    let mut files_with_marker: Vec<String> = Vec::new();
    for entry in WalkDir::new(&root) {
        let entry = entry.expect("walking the vendored filters tree should not fail");
        let path = entry.path();
        if !entry.file_type().is_file() || path.extension().and_then(|e| e.to_str()) != Some("lua")
        {
            continue;
        }
        let content = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed to read {path:?}: {e}"));
        if content.contains(MARKER_PREFIX) {
            let rel = path
                .strip_prefix(&root)
                .expect("walked path is under root")
                .to_string_lossy()
                .replace('\\', "/");
            files_with_marker.push(rel);
        }
    }
    assert_eq!(files_with_marker, Vec::<String>::new());
}

#[test]
fn test_docx_fixups_is_registered() {
    assert!(
        read_filter("quarto-post/docx.lua").contains("function render_docx_fixups()"),
        "quarto-post/docx.lua lost render_docx_fixups -- is the vendored tree older than #15077?"
    );
    assert!(
        read_filter("modules/default_groups.lua").contains(
            "entry(\"post-render-docx-fixups\", function() return render_docx_fixups() end)"
        ),
        "default_groups.lua no longer registers post-render-docx-fixups"
    );
}

/// T6.1b: the crossref gate, structurally. The loader leaves the crossref
/// segment out unless Quarto numbers, and q2's profile refuses external
/// numbering for LaTeX and Typst, whose output would not compile.
///
/// Revert hunk: re-vendor the loader without the gate, or drop the profile's
/// assertion -> one of the assertions below goes RED.
#[test]
fn test_crossref_assignment_gate_converted() {
    let loader = read_filter("modules/filter_loader.lua");
    assert!(
        loader.contains("modes.crossref_numbering ~= \"internal\"")
            && loader.contains("runs.crossref = nil"),
        "the loader should leave crossref out unless Quarto numbers"
    );
    assert!(
        !read_filter("main.lua").contains("if enableCrossRef then"),
        "main.lua still contains the old bare `if enableCrossRef then` gate \
         -- did a re-vendor overwrite the change?"
    );
    let profile = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("filter-host/filters/modules/quarto-host-profile.lua"),
    )
    .expect("q2's host profile");
    assert!(
        profile.contains("crossref-numbering: external is not currently supported"),
        "q2's profile should refuse external numbering for LaTeX and Typst"
    );
}

/// T6.1c: the vendored tree's whole gate surface, exhaustively. The shared
/// renderers ask the `crossref_numbering` mode, so only the mode's default
/// reads `enable-crossref`.
///
/// Revert hunk: re-vendor `floatreftarget.lua`, `callouts.lua` or
/// `layout/ipynb.lua` from a tree that reads the param -> the occurrence-set
/// assertion below goes RED with the new site named.
#[test]
fn test_enable_crossref_param_reads_are_exhaustively_allow_listed() {
    for rel in [
        "customnodes/floatreftarget.lua",
        "modules/callouts.lua",
        "layout/ipynb.lua",
    ] {
        assert!(
            read_filter(rel).contains("crossref_present()"),
            "{rel} should call _quarto.modules.crossref_numbering.crossref_present()"
        );
    }

    const ALLOWED_OCCURRENCES: &[(&str, usize)] = &[("modules/host.lua", 1)];

    let needle = "param(\"enable-crossref\"";
    let root = filters_root();
    let mut actual: Vec<(String, usize)> = Vec::new();
    for entry in WalkDir::new(&root) {
        let entry = entry.expect("walking the vendored filters tree should not fail");
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("lua") {
            continue;
        }
        let content = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed to read {path:?}: {e}"));
        let count = content.matches(needle).count();
        if count > 0 {
            let rel = path
                .strip_prefix(&root)
                .expect("walked path is under root")
                .to_string_lossy()
                .replace('\\', "/");
            actual.push((rel, count));
        }
    }
    actual.sort();

    let mut expected: Vec<(String, usize)> = ALLOWED_OCCURRENCES
        .iter()
        .map(|(f, n)| (f.to_string(), *n))
        .collect();
    expected.sort();

    assert_eq!(
        actual, expected,
        "the set of remaining direct `param(\"enable-crossref\"` reads in the \
         vendored tree no longer matches the allow-list -- a new site was \
         either added (needs converting or allow-listing) or removed \
         (shrink the allow-list)"
    );
}
