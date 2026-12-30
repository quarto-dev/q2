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

/// A 1x1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

/// A local theme file is found although emil.js builds elsewhere, and its
/// CSS ends up in the deck.
#[test]
fn local_theme_file_is_used() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("custom.css"),
        ".slide { outline-color: rgb(1, 2, 3); }\n",
    );
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat:\n  emiljs:\n    theme: [dark, custom.css]\n    keep-emiljs: \
         true\n---\n\n## One\n",
    );
    let html = render(temp.path());
    assert!(html.contains("rgb(1, 2, 3)"), "theme CSS not in the deck");
    let intermediate = std::fs::read_to_string(temp.path().join("deck-emiljs.md")).unwrap();
    assert!(
        intermediate.contains("theme:\n- dark\n- custom.css\n"),
        "{intermediate}"
    );
}

/// `embed-resources: true` inlines a local image; without it the image stays
/// a reference.
#[test]
fn embed_resources_inlines_local_images() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("pic.png"), PNG).unwrap();
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat:\n  emiljs:\n    embed-resources: true\n---\n\n## One\n\nText \
         ![Alt](pic.png) more.\n",
    );
    let html = render(temp.path());
    assert!(html.contains("data:image/png;base64,"), "image not inlined");
    assert!(!html.contains(r#"src="pic.png""#));
    // Nothing is left behind in the document's folder.
    let mut names: Vec<String> = std::fs::read_dir(temp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with(".quarto") || n.starts_with(".quarto-emiljs-"))
        .collect();
    names.sort();
    assert_eq!(names, ["deck.html", "deck.qmd", "pic.png"]);
}

/// A Sass theme is compiled by Quarto; emil.js is given the CSS, and the
/// intermediate does not name the file emil.js could not read.
#[test]
fn scss_theme_is_compiled() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    write(
        &temp.path().join("custom.scss"),
        "$c: rgb(4, 5, 6);\n.slide { h2 { outline-color: $c; } }\n",
    );
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nformat:\n  emiljs:\n    theme: [dark, custom.scss]\n    keep-emiljs: \
         true\n---\n\n## One\n",
    );
    let html = render(temp.path());
    assert!(
        html.contains("rgb(4, 5, 6)"),
        "compiled CSS not in the deck"
    );
    assert!(!html.contains("$c"));
    let intermediate = std::fs::read_to_string(temp.path().join("deck-emiljs.md")).unwrap();
    assert!(intermediate.contains("theme: dark\n"), "{intermediate}");
    // The compiled CSS was a temporary file.
    let leftovers: Vec<String> = std::fs::read_dir(temp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".quarto-emiljs-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

/// `_brand.yml` reaches the deck as emil.js tokens, fonts and a logo.
#[test]
fn brand_reaches_the_deck() {
    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("logo.png"), PNG).unwrap();
    write(
        &temp.path().join("_brand.yml"),
        "color:\n  palette:\n    navy: \"#1d3557\"\n  background: \"#fdfcf7\"\n  primary: \
         navy\ntypography:\n  headings:\n    weight: 700\nlogo:\n  medium:\n    path: \
         logo.png\n    alt: Acme\n",
    );
    write(
        &temp.path().join("deck.qmd"),
        "---\ntitle: D\nbrand: _brand.yml\nformat:\n  emiljs:\n    style:\n      bg: \
         \"#000000\"\n---\n\n## One\n",
    );
    let html = render(temp.path());
    // The document's own token wins; the brand fills in the rest.
    assert!(html.contains("--emiljs-bg: #000000"), "document style lost");
    assert!(html.contains("--emiljs-accent: #1d3557"), "brand accent");
    assert!(html.contains("--emiljs-header-weight: 700"));
    assert!(html.contains(r#"src="logo.png" alt="Acme""#), "brand logo");
}

/// A website can hold a deck: the site's pages link to it, the deck's own
/// link to a page of the site points at that page's output, its image and
/// the brand's logo are copied into the output directory, and its theme
/// file is found although the metadata merge spells that path from the
/// project root.
#[test]
fn deck_in_a_website() {
    use quarto_core::format::Format;
    use quarto_core::project::ProjectContext;
    use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};

    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let talks = dir.join("talks");
    std::fs::create_dir(&talks).unwrap();
    write(
        &dir.join("_quarto.yml"),
        "project:\n  type: website\nwebsite:\n  title: Site\n  navbar:\n    left:\n      - \
         index.qmd\n      - talks/deck.qmd\nbrand: _brand.yml\n",
    );
    write(&dir.join("_brand.yml"), "logo:\n  medium: logo.png\n");
    std::fs::write(dir.join("logo.png"), PNG).unwrap();
    write(
        &dir.join("index.qmd"),
        "---\ntitle: Home\n---\n\nThe [deck](talks/deck.qmd).\n",
    );
    write(
        &talks.join("custom.css"),
        ".slide { outline-color: rgb(1, 2, 3); }\n",
    );
    std::fs::write(talks.join("pic.png"), PNG).unwrap();
    write(
        &talks.join("deck.qmd"),
        "---\ntitle: Deck\nformat:\n  emiljs:\n    theme: [default, custom.css]\n---\n\n## \
         One\n\nBack [home](../index.qmd). Text ![Alt](pic.png) more.\n",
    );

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(&dir, runtime.as_ref()).unwrap();
    let options = RenderToFileOptions {
        quiet: true,
        ..Default::default()
    };
    let project_type = project_type_for(&project);
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        Format::html(),
        "html",
        &options,
        runtime.clone(),
    );
    let summary = pollster::block_on(pipeline.run()).expect("project render");
    assert!(
        summary.pass1_failures.is_empty() && summary.pass2_failures.is_empty(),
        "pass1={:?} pass2={:?}",
        summary.pass1_failures,
        summary.pass2_failures
    );

    let site = dir.join("_site");
    let index = std::fs::read_to_string(site.join("index.html")).unwrap();
    assert!(
        index.contains(r#"href="talks/deck.html""#),
        "site links to the deck"
    );

    let deck = std::fs::read_to_string(site.join("talks").join("deck.html")).unwrap();
    assert!(deck.contains(r#"<section class="slide""#), "not a deck");
    assert!(
        !deck.contains("navbar"),
        "the deck has the site's navigation"
    );
    assert!(
        deck.contains(r#"href="../index.html""#),
        "link not rewritten"
    );
    assert!(deck.contains("rgb(1, 2, 3)"), "theme file not used");
    assert!(deck.contains(r#"src="../logo.png""#), "brand logo");
    assert!(
        site.join("talks").join("pic.png").exists(),
        "image not copied"
    );
    assert!(site.join("logo.png").exists(), "brand logo not copied");
}

/// Copying a block's source text into the deck in place of writing it anew
/// (the sidecar's `verbatim` segments) must not change what emil.js builds.
#[test]
fn verbatim_copying_does_not_change_the_deck() {
    use quarto_core::emiljs::build::build_deck;
    use quarto_core::emiljs::deck::{DeckOptions, write_deck, write_deck_mapped};

    if !node_available_for_tests() {
        return;
    }
    let corpus = [
        ("prose", include_str!("fixtures/emiljs/prose.qmd")),
        ("layout", include_str!("fixtures/emiljs/layout.qmd")),
    ];
    for (name, qmd) in corpus {
        let (pandoc, _, _) = pampa::readers::qmd::read(
            qmd.as_bytes(),
            false,
            "deck.qmd",
            &mut std::io::sink(),
            true,
            None,
        )
        .expect("parse");
        let options = DeckOptions::from_meta(&pandoc.meta);
        let text = qmd.to_string();
        let source = move |id: usize| (id == 0).then(|| text.clone());
        let written = write_deck(&pandoc, &options, &source);
        let copied = write_deck_mapped(&pandoc, &options, &source, Some(0));
        assert_ne!(
            written.markdown, copied.markdown,
            "{name}: nothing was copied, so the test shows nothing"
        );
        let a = build_deck(&written.markdown, None, None).expect("build written");
        let b = build_deck(&copied.markdown, None, None).expect("build copied");
        assert_eq!(a.html, b.html, "{name}:\n{}", copied.markdown);
    }
}

/// `keep-emiljs: true` keeps the sidecar with the intermediate, and the two
/// agree with each other and with the document.
#[test]
fn kept_sidecar_describes_the_kept_intermediate() {
    use quarto_core::emiljs::sidecar::{SegmentKind, Sidecar};

    if !node_available_for_tests() {
        return;
    }
    let temp = tempfile::TempDir::new().unwrap();
    let qmd = "---\ntitle: D\nformat:\n  emiljs:\n    keep-emiljs: true\n---\n\n## One\n\nSome \
               _text_ here.\n\n## Two\n\n- a\n- b\n";
    write(&temp.path().join("deck.qmd"), qmd);
    render(temp.path());
    let markdown = std::fs::read_to_string(temp.path().join("deck-emiljs.md")).unwrap();
    let sidecar = Sidecar::from_json(
        &std::fs::read_to_string(temp.path().join("deck-emiljs.map.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(sidecar.source.path, "deck.qmd");
    assert_eq!(sidecar.output.path, "deck-emiljs.md");
    sidecar.check(qmd, &markdown).unwrap();
    let copied: Vec<&str> = sidecar
        .segments
        .iter()
        .filter(|s| s.kind == SegmentKind::Verbatim)
        .map(|s| &markdown[s.out.0..s.out.1])
        .collect();
    assert_eq!(
        copied,
        ["## One", "Some _text_ here.", "## Two", "- a\n- b"]
    );
}
