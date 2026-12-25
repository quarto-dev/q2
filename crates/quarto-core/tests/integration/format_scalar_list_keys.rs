/*
 * tests/integration/format_scalar_list_keys.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 2.2 of the format extensions epic (G20 part b): one string reads as
 * a one-element list for eight keys, per layer, before the merge.
 */

//! Quarto 1's `fixupMergeableScalars` turns a string into a one-element list
//! on each config before merging, for `bibliography`, `css`, `header-includes`,
//! `include-before`, `include-after`, `include-in-header`,
//! `include-before-body` and `include-after-body`. So a project value and a
//! document value combine (project first), and a Lua filter sees a list.
//!
//! Every test renders through `render_document_to_file`, the entry point
//! `q2 render` uses, in a project directory with a real `_quarto.yml`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

/// Render `doc.qmd` of a project made of `files` and return the HTML.
fn render(files: &[(&str, &str)]) -> String {
    let temp = TempDir::new().unwrap();
    let dir: PathBuf = temp.path().canonicalize().unwrap();
    for (name, content) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&dir, runtime.as_ref()).unwrap();
    let result = render_document_to_file(
        &dir.join("doc.qmd"),
        "html",
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        None,
    )
    .expect("render must succeed");
    read(&result.output_path)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("expected {}: {e}", path.display()))
}

fn head(html: &str) -> &str {
    let start = html.find("<head").expect("<head>");
    let end = html.find("</head>").expect("</head>");
    &html[start..end]
}

fn pos(haystack: &str, needle: &str) -> usize {
    haystack
        .find(needle)
        .unwrap_or_else(|| panic!("missing {needle:?} in:\n{haystack}"))
}

/// The stylesheet `<link>` lines of an HTML document, in order.
fn stylesheet_links(html: &str) -> Vec<&str> {
    html.lines()
        .filter(|l| l.contains(r#"rel="stylesheet""#))
        .map(str::trim)
        .collect()
}

const PROJECT: &str = "project:\n  title: t\n";

// ── css ──────────────────────────────────────────────────────────

#[test]
fn project_css_and_document_css_both_link_project_first() {
    let html = render(&[
        ("_quarto.yml", "project:\n  title: t\ncss: a.css\n"),
        ("a.css", "body { --a: 1; }\n"),
        ("b.css", "body { --b: 1; }\n"),
        ("doc.qmd", "---\ntitle: T\ncss: b.css\n---\n\nHi\n"),
    ]);
    let links = stylesheet_links(&html).join("\n");
    assert!(
        pos(&links, r#""a.css""#) < pos(&links, r#""b.css""#),
        "both links, project first:\n{links}"
    );
}

#[test]
fn format_html_css_in_both_layers_joins() {
    let html = render(&[
        (
            "_quarto.yml",
            "project:\n  title: t\nformat:\n  html:\n    css: a.css\n",
        ),
        ("a.css", "body { --a: 1; }\n"),
        ("b.css", "body { --b: 1; }\n"),
        (
            "doc.qmd",
            "---\ntitle: T\nformat:\n  html:\n    css: b.css\n---\n\nHi\n",
        ),
    ]);
    let links = stylesheet_links(&html).join("\n");
    assert!(
        pos(&links, r#""a.css""#) < pos(&links, r#""b.css""#),
        "both links, project first:\n{links}"
    );
}

/// The within-layer case: a top-level `css` and a `format.html.css` in one
/// file join (normalization runs before the layer is flattened).
#[test]
fn top_level_css_and_format_css_in_one_file_join() {
    let html = render(&[
        ("_quarto.yml", PROJECT),
        ("a.css", "body { --a: 1; }\n"),
        ("b.css", "body { --b: 1; }\n"),
        (
            "doc.qmd",
            "---\ntitle: T\ncss: a.css\nformat:\n  html:\n    css: b.css\n---\n\nHi\n",
        ),
    ]);
    let links = stylesheet_links(&html).join("\n");
    assert!(
        pos(&links, r#""a.css""#) < pos(&links, r#""b.css""#),
        "both links, top level first:\n{links}"
    );
}

/// Q1 drops an exact duplicate (run 2026-12-21: project `css: a.css` plus
/// document `css: a.css` links one stylesheet), so q2 does too.
#[test]
fn an_exact_duplicate_css_links_once() {
    let html = render(&[
        ("_quarto.yml", "project:\n  title: t\ncss: a.css\n"),
        ("a.css", "body { --a: 1; }\n"),
        ("doc.qmd", "---\ntitle: T\ncss: a.css\n---\n\nHi\n"),
    ]);
    let links = stylesheet_links(&html);
    assert_eq!(
        links.iter().filter(|l| l.contains("a.css")).count(),
        1,
        "{links:#?}"
    );
}

// ── bibliography ─────────────────────────────────────────────────

const BIB_P: &str = "@book{pkey,\n  author = {Projectauthor, Ann},\n  title = {Project Book},\n  year = {2001},\n  publisher = {P}\n}\n";
const BIB_R: &str = "@book{rkey,\n  author = {Documentauthor, Bob},\n  title = {Document Book},\n  year = {2002},\n  publisher = {P}\n}\n";

#[test]
fn project_and_document_bibliography_both_reach_citeproc() {
    let html = render(&[
        ("_quarto.yml", "project:\n  title: t\nbibliography: p.bib\n"),
        ("p.bib", BIB_P),
        ("r.bib", BIB_R),
        (
            "doc.qmd",
            "---\ntitle: T\nbibliography: r.bib\n---\n\nSee @pkey and @rkey.\n",
        ),
    ]);
    assert!(html.contains("Projectauthor"), "project bib:\n{html}");
    assert!(html.contains("Documentauthor"), "document bib:\n{html}");
}

/// A Lua `Pandoc` filter that writes the Lua type of a metadata key and its
/// length into the body.
const PROBE_FILTER: &str = r#"function Pandoc(doc)
  for _, key in ipairs({'bibliography', 'header-includes'}) do
    local v = doc.meta[key]
    local t = v and pandoc.utils.type(v) or 'nil'
    local n = (t == 'List') and #v or -1
    doc.blocks:insert(pandoc.Para{pandoc.Str('PROBE-' .. key .. '=' .. t .. '/' .. n)})
  end
  return doc
end
"#;

#[test]
fn one_string_bibliography_and_header_includes_are_lists_to_a_lua_filter() {
    let html = render(&[
        ("_quarto.yml", PROJECT),
        ("p.bib", BIB_P),
        ("probe.lua", PROBE_FILTER),
        (
            "doc.qmd",
            "---\ntitle: T\nfilters: [probe.lua]\nbibliography: p.bib\nheader-includes: '<meta name=\"hi\">'\n---\n\nHi\n",
        ),
    ]);
    assert!(
        html.contains("PROBE-bibliography=List/1"),
        "bibliography is a one-element list:\n{html}"
    );
    assert!(
        html.contains("PROBE-header-includes=List/1"),
        "header-includes is a one-element list:\n{html}"
    );
}

// ── the include keys ─────────────────────────────────────────────

#[test]
fn header_includes_in_both_layers_both_reach_head() {
    let html = render(&[
        (
            "_quarto.yml",
            "project:\n  title: t\nheader-includes: '<meta name=\"proj-hi\">'\n",
        ),
        (
            "doc.qmd",
            "---\ntitle: T\nheader-includes: '<meta name=\"doc-hi\">'\n---\n\nHi\n",
        ),
    ]);
    let h = head(&html);
    assert!(
        pos(h, r#"name="proj-hi""#) < pos(h, r#"name="doc-hi""#),
        "both, project first:\n{h}"
    );
}

#[test]
fn include_in_header_in_both_layers_both_reach_head() {
    let html = render(&[
        (
            "_quarto.yml",
            "project:\n  title: t\ninclude-in-header: ph.html\n",
        ),
        ("ph.html", "<meta name=\"proj-inh\">\n"),
        ("dh.html", "<meta name=\"doc-inh\">\n"),
        (
            "doc.qmd",
            "---\ntitle: T\ninclude-in-header: dh.html\n---\n\nHi\n",
        ),
    ]);
    let h = head(&html);
    assert!(
        pos(h, r#"name="proj-inh""#) < pos(h, r#"name="doc-inh""#),
        "both, project first:\n{h}"
    );
}

#[test]
fn include_before_body_in_both_layers_both_reach_body() {
    let html = render(&[
        (
            "_quarto.yml",
            "project:\n  title: t\ninclude-before-body: pb.html\n",
        ),
        ("pb.html", "<p id=\"proj-ibb\">p</p>\n"),
        ("db.html", "<p id=\"doc-ibb\">d</p>\n"),
        (
            "doc.qmd",
            "---\ntitle: T\ninclude-before-body: db.html\n---\n\nHi\n",
        ),
    ]);
    assert!(
        pos(&html, "proj-ibb") < pos(&html, "doc-ibb"),
        "both, project first:\n{html}"
    );
}

#[test]
fn include_after_body_in_both_layers_both_reach_body() {
    let html = render(&[
        (
            "_quarto.yml",
            "project:\n  title: t\ninclude-after-body: pa.html\n",
        ),
        ("pa.html", "<p id=\"proj-iab\">p</p>\n"),
        ("da.html", "<p id=\"doc-iab\">d</p>\n"),
        (
            "doc.qmd",
            "---\ntitle: T\ninclude-after-body: da.html\n---\n\nHi\n",
        ),
    ]);
    assert!(
        pos(&html, "proj-iab") < pos(&html, "doc-iab"),
        "both, project first:\n{html}"
    );
}

#[test]
fn include_before_and_after_in_both_layers_both_reach_body() {
    let html = render(&[
        (
            "_quarto.yml",
            "project:\n  title: t\ninclude-before: '<p id=\"proj-ib\">p</p>'\ninclude-after: '<p id=\"proj-ia\">p</p>'\n",
        ),
        (
            "doc.qmd",
            "---\ntitle: T\ninclude-before: '<p id=\"doc-ib\">d</p>'\ninclude-after: '<p id=\"doc-ia\">d</p>'\n---\n\nHi\n",
        ),
    ]);
    assert!(pos(&html, "proj-ib") < pos(&html, "doc-ib"), "{html}");
    assert!(pos(&html, "proj-ia") < pos(&html, "doc-ia"), "{html}");
}
