/*
 * tests/integration/emiljs_format.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * `format: emiljs` (bd-hl0wpunb, Phase 1): the forward pass.
 */

//! A deck render from end to end: the document is lowered to emil.js's
//! Markdown dialect (the *intermediate*, kept with `keep-emiljs: true`) and
//! the vendored emil.js build turns it into the HTML.
//!
//! These tests run emil.js in Node. Without a usable Node they return early
//! (and panic under `QUARTO_CI=1`, so CI cannot skip them); the lowering
//! itself is unit-tested without Node in `quarto_core::emiljs`.

use std::path::Path;
use std::sync::Arc;

use quarto_core::engine::ts_process::node_available_for_tests;
use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap();
}

fn try_render(
    dir: &Path,
    format: &str,
) -> Result<quarto_core::render_to_file::RenderToFileResult, String> {
    let options = RenderToFileOptions {
        quiet: true,
        ..Default::default()
    };
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    render_to_file(&dir.join("deck.qmd"), format, &options, runtime).map_err(|e| format!("{e:?}"))
}

fn render(dir: &Path) -> String {
    let result = try_render(dir, "emiljs").unwrap_or_else(|e| panic!("emiljs render failed: {e}"));
    assert_eq!(
        result.output_path.extension().and_then(|e| e.to_str()),
        Some("html")
    );
    std::fs::read_to_string(&result.output_path).unwrap()
}

#[test]
fn deck_is_built_by_emiljs_from_the_kept_intermediate() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: My deck\nauthor: Someone\nformat:\n  emiljs:\n    theme: dark\n    \
         keep-emiljs: true\nfooter: Foot\n---\n\n## First\n\n---\n_scope: lexical\nvariant: \
         title\n---\n\nHello *world*.\n\n## Second\n\n::: {.columns}\n::: {.column \
         width=\"40%\"}\nLeft\n:::\n::: {.column}\nRight\n:::\n:::\n",
    );
    let html = render(temp.path());

    // What emil.js was given: its own document keys only, the slide's
    // options above its heading without `_scope`, `***` between slides, and
    // an outer fence longer than the ones inside it.
    let intermediate = std::fs::read_to_string(temp.path().join("deck-emiljs.md")).unwrap();
    assert_eq!(
        intermediate,
        "---\ntitle: My deck\ntheme: dark\ndefaults:\n  footer: Foot\n---\n\n---\nvariant: \
         title\n---\n\n## First\n\nHello *world*.\n\n***\n\n## Second\n\n:::: {.columns}\n::: \
         {.column width=40}\nLeft\n:::\n\n::: {.column}\nRight\n:::\n::::\n"
    );

    // What emil.js built from it.
    assert!(html.contains("<title>My deck</title>"), "no title");
    assert!(html.contains(r#"id="s1""#) && html.contains(r#"id="s2""#));
    assert!(!html.contains(r#"id="s3""#), "more than two slides");
    assert!(html.contains(r#"data-variant="title""#));
    assert!(html.contains("Hello <em>world</em>."));
    assert!(!html.contains("Someone"), "author is not a deck key");
}

#[test]
fn intermediate_is_not_kept_by_default() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat: emiljs\n---\n\n## One\n\nBody.\n",
    );
    let html = render(temp.path());
    assert!(html.contains("Body."));
    assert!(!temp.path().join("deck-emiljs.md").exists());
}

/// Local images stay references that resolve beside the deck, although
/// emil.js builds the deck in a temporary folder.
#[test]
fn local_image_reference_is_kept_relative() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat: emiljs\n---\n\n## One\n\nText ![Alt](img/pic.png) more.\n",
    );
    let html = render(temp.path());
    assert!(html.contains(r#"src="img/pic.png""#), "image src rewritten");
}

/// emil.js rejects a slide option it does not know. The render fails with
/// emil.js's own message under Q-30-2.
#[test]
fn rejected_deck_fails_with_emiljs_message() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat: emiljs\n---\n\n## One\n\n---\n_scope: lexical\nnot-an-option: \
         1\n---\n\nBody.\n",
    );
    let error = try_render(temp.path(), "emiljs").expect_err("render should fail");
    assert!(error.contains("Q-30-2"), "{error}");
    assert!(error.contains("not-an-option"), "{error}");
}

/// The deck is Markdown until emil.js builds it, so a filter sees
/// `FORMAT == "emiljs"`: `is_format("html")` is false, and what a filter
/// writes goes through the lowering like the author's own text.
#[test]
fn lua_filter_sees_the_emiljs_format() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("probe.lua"),
        r#"
function Pandoc(doc)
  local s = "FORMAT=" .. FORMAT
    .. " html=" .. tostring(quarto.doc.is_format("html"))
    .. " emiljs=" .. tostring(quarto.doc.is_format("emiljs"))
  doc.blocks:insert(pandoc.Para(pandoc.Str(s)))
  return doc
end
"#,
    );
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat: emiljs\nfilters:\n  - probe.lua\n---\n\n## One\n\nBody.\n",
    );
    let html = render(temp.path());
    assert!(
        html.contains("FORMAT=emiljs html=false emiljs=true"),
        "probe text not found"
    );
}

/// `slide-level: 0` is Quarto 1's rule: only a top-level rule starts a slide.
#[test]
fn slide_level_zero_keeps_headings_inside_slides() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat:\n  emiljs:\n    slide-level: 0\n---\n\n## One\n\n## Still \
         one\n\n***\n\n## Two\n",
    );
    let html = render(temp.path());
    assert!(html.contains(r#"id="s2""#));
    assert!(!html.contains(r#"id="s3""#), "headings split slides");
}
