//! The emil.js live preview (`q2-emiljs`, plan
//! `claude-notes/plans/2026-12-29-emiljs-format.md`, Phase 5): the preview
//! pipeline lowers the document as the render does and leaves the deck's
//! Markdown, its source map and its theme files' CSS in the AST's metadata,
//! for emil.js's React renderer. No Node.js is involved.

use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::emiljs::reverse::{apply_edits, reverse};
use quarto_core::emiljs::sidecar::Sidecar;
use quarto_core::format::Format;
use quarto_core::pipeline::render_qmd_to_preview_ast;
use quarto_core::project::{DocumentInfo, ProjectContext};
use quarto_core::render::{BinaryDependencies, RenderContext};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

const DECK: &str = "---
title: Preview Deck
format:
  emiljs:
    theme: [dark, custom.scss]
---

## One

First _paragraph_.

::: {.callout-note}
A note.
:::

## Two

- a
- b
";

struct Preview {
    ast: serde_json::Value,
    warnings: usize,
}

impl Preview {
    /// A string under the `emiljs-preview` metadata key.
    fn entry(&self, key: &str) -> Option<String> {
        let entries = &self.ast["meta"]["emiljs-preview"]["c"];
        let value = &entries[key];
        assert!(
            value.is_null() || value["t"] == "MetaString",
            "{key} must travel as a plain string, not parsed Markdown: {value}"
        );
        value["c"].as_str().map(str::to_string)
    }
}

fn preview(dir: &Path, qmd: &str) -> Preview {
    let path = dir.join("deck.qmd");
    std::fs::write(&path, qmd).unwrap();
    let project = ProjectContext {
        dir: dir.to_path_buf(),
        config: quarto_core::project::ProjectConfig::default(),
        is_single_file: true,
        files: vec![DocumentInfo::from_path(&path)],
        output_dir: dir.to_path_buf(),
        ..Default::default()
    };
    let doc = DocumentInfo::from_path(&path);
    let format = Format::resolve("q2-emiljs", &quarto_core::early::EarlySettings::default())
        .expect("pseudo-format");
    let binaries = BinaryDependencies::new();
    let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
    let cache = TempDir::new().unwrap();
    let runtime: Arc<dyn SystemRuntime> =
        Arc::new(NativeRuntime::with_cache_dir(cache.path().to_path_buf()));
    let out = pollster::block_on(render_qmd_to_preview_ast(
        qmd.as_bytes(),
        &path.to_string_lossy(),
        &mut ctx,
        runtime,
        None,
        vec![].into(),
    ))
    .expect("q2-emiljs preview render");
    Preview {
        ast: serde_json::from_str(&out.ast_json).expect("ast json"),
        warnings: out.diagnostics.len(),
    }
}

#[test]
fn preview_carries_the_deck_its_map_and_its_theme() {
    let temp = TempDir::new().unwrap();
    std::fs::write(
        temp.path().join("custom.scss"),
        "$c: rgb(4, 5, 6);\n.slide { h2 { outline-color: $c; } }\n",
    )
    .unwrap();
    let preview = preview(temp.path(), DECK);
    assert_eq!(preview.warnings, 0);

    let markdown = preview.entry("markdown").expect("the deck");
    assert!(
        markdown.starts_with("---\ntitle: Preview Deck\n"),
        "{markdown}"
    );
    // The bundled theme is named; the Sass file is not, since emil.js could
    // not read it. Its CSS comes separately.
    assert!(markdown.contains("theme: dark\n"), "{markdown}");
    assert!(markdown.contains("\n\n***\n\n## Two\n"), "{markdown}");
    assert!(markdown.contains("First _paragraph_."), "{markdown}");
    let css = preview.entry("theme-css").expect("the theme's CSS");
    assert!(css.contains("rgb(4, 5, 6)"), "{css}");

    // The map describes this Markdown and this document.
    let sidecar = Sidecar::from_json(&preview.entry("sidecar").expect("the map")).unwrap();
    sidecar.check(DECK, &markdown).expect("a consistent map");

    // Where each slide starts in the document, for the editor's cursor:
    // `## One` is on line 7 (0-based), `## Two` on line 15.
    assert_eq!(preview.entry("slide-lines").as_deref(), Some("7,15"));
}

/// What Quarto Hub does with the preview: an edit of the deck's Markdown,
/// through the map the preview shipped, becomes an edit of the document.
#[test]
fn preview_output_feeds_the_reverse_pass() {
    let temp = TempDir::new().unwrap();
    let qmd = DECK.replace("    theme: [dark, custom.scss]\n", "    theme: dark\n");
    let before = preview(temp.path(), &qmd);
    let markdown = before.entry("markdown").unwrap();
    let sidecar = Sidecar::from_json(&before.entry("sidecar").unwrap()).unwrap();

    let edited = markdown.replace("First _paragraph_.", "First **bold** paragraph.");
    let edits = reverse(&qmd, &sidecar, &markdown, &edited).expect("an edit Quarto can place");
    let new_qmd = apply_edits(&qmd, &edits);
    assert!(new_qmd.contains("First **bold** paragraph."), "{new_qmd}");

    // And the preview of the new document is the edited deck.
    let after = preview(temp.path(), &new_qmd);
    assert_eq!(after.entry("markdown").unwrap(), edited);
}

/// A theme that cannot be compiled is a warning in the preview; the deck is
/// still there.
#[test]
fn broken_theme_keeps_the_deck_on_screen() {
    let temp = TempDir::new().unwrap();
    std::fs::write(
        temp.path().join("custom.scss"),
        ".slide { color: $nope; }\n",
    )
    .unwrap();
    let preview = preview(temp.path(), DECK);
    assert!(preview.entry("markdown").is_some());
    assert!(preview.entry("theme-css").is_none());
    assert_eq!(preview.warnings, 1);
}
