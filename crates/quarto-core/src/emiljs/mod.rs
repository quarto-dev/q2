/*
 * emiljs/mod.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! `format: emiljs`: emil.js slide decks.
//!
//! emil.js (`external-sources/emil.js`) is a slide library whose only input is
//! a Markdown file and whose only HTML producer is its own compiler. Q2
//! therefore does not write deck HTML. The forward pass ends in an
//! *intermediate* file in emil.js's Markdown dialect, and emil.js builds the
//! deck from it:
//!
//! ```text
//! deck.qmd ──▶ deck-emiljs.md ──emil.js──▶ deck.html
//! ```
//!
//! - [`deck`] splits the document into slides and writes the intermediate.
//! - [`dialect`] writes one block in the dialect.
//! - [`build`] runs the vendored emil.js build in a Node subprocess (native
//!   only).
//! - [`stage`] is the pipeline stage that ties them together.
//!
//! Plan: `claude-notes/plans/2026-12-29-emiljs-format.md` (bd-hl0wpunb).
//! Reference implementation: Quarto 1's `format: emiljs`
//! (`external-sources/quarto-cli-emiljs`, `src/resources/filters/quarto-post/emiljs.lua`).

#[cfg(not(target_arch = "wasm32"))]
pub mod build;
pub mod deck;
pub mod dialect;
pub mod stage;

pub use deck::{DeckOptions, Intermediate, write_deck};

/// Stages of the HTML pipeline that an emil.js render drops. emil.js draws
/// the deck itself, so nothing that prepares or writes Q2's own HTML runs:
/// no theme CSS, no Bootstrap or other runtime scripts, no highlighting or
/// math conversion (emil.js does both from the source), no HTML body, no
/// template.
///
/// `render-html-body` and `apply-template` are replaced by
/// [`stage::EmiljsRenderStage`], which takes the AST and returns the deck.
pub const EMILJS_STAGE_EXCLUDED: &[&str] = &[
    "appendix-bibliography",
    "compile-theme-css",
    "search-capture",
    "bootstrap-js",
    "clipboard-js",
    "tabsets-js",
    "dashboard-js",
    "code-highlight",
    "equation-number",
    "math-js",
    "math-ml",
    "render-html-body",
    "apply-template",
];

/// Transforms an emil.js render keeps, out of `build_transform_pipeline`'s
/// full list. This is an allow-list on purpose: emil.js renders callouts,
/// tabsets, columns, code and math from their Markdown source, so the
/// transforms that turn those into HTML-shaped nodes must not run, and a
/// transform added to the HTML pipeline later should not reach a deck by
/// default.
///
/// What stays is what only Quarto can do: conditional content, shortcodes,
/// metadata normalization, and the diagnostics about the source.
pub const EMILJS_TRANSFORM_KEPT: &[&str] = &[
    "conditional-content",
    "reference-link-diagnostics",
    "brace-diagram-cell-diagnostics",
    "config-markdown",
    "shortcode-resolve",
    "metadata-normalize",
];
