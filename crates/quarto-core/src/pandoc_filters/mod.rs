//! Vendored Quarto 1 pandoc filters embedded at compile time.

use include_dir::include_dir;

// Native-only: `bundle` materializes the embedded trees to disk via
// `tempfile` (not available on wasm32-unknown-unknown, no real filesystem),
// and `harness` shells out to a real `pandoc` subprocess via
// `std::process::Command` (not meaningful in the WASM hub-client preview).
// Neither has a legitimate WASM use case — this is test/dev-harness
// infrastructure only. Mirrors the `embedded` module gate in
// `crate::resources`.
pub mod author_names;
#[cfg(not(target_arch = "wasm32"))]
pub mod bundle;
mod crossref_params;
// Pure (no subprocess, no filesystem): `classify_pandoc_completion` is shared
// with the wasm host, which hands back `(success, status, stderr)`.
pub mod diagnostics;
pub mod format_defaults;
#[cfg(not(target_arch = "wasm32"))]
pub mod harness;
pub mod image_alt_encode;
pub mod meta_coerce;
pub mod params;
pub mod params_codec;
pub mod tex_params;
pub mod typst_brand;
pub mod typst_highlight;
pub mod typst_params;
pub mod version;

pub const QUARTO_CLI_PIN: &str = "v1.11.6";
pub const PANDOC_PIN: &str = "3.13";

pub static FILTERS_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/pandoc-filters/filters");
pub static DATADIR_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/pandoc-filters/pandoc/datadir");

/// Static per-format `--include-in-header` resources (currently just the
/// epub follow-on's two CSS files), vendored from Q1's
/// `src/resources/formats/` per the External Sources Policy.
pub static FORMATS_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/formats");
/// The 5 docx callout-icon PNGs (P7 Task 4), vendored from
/// `src/resources/formats/docx/` (v1.11.3; unchanged through v1.11.6) — outside P4's traced
/// `src/resources/filters/` vendoring closure, so extracted into the share
/// tree separately by [`bundle::extract_share_tree`].
pub static FORMATS_DOCX_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/formats/docx");
/// The 8 vendored typst doctemplate partials (pandoc-hybrid-typst Phase 1
/// template vendoring), flat — Pandoc's `$partial.typ()$` inclusion syntax
/// resolves relative to the main template's own directory, so all 8 must
/// stay siblings. See `typst_brand`/`typst_params` for the filter-param
/// side of typst support; this is the template-text side.
pub static TYPST_TEMPLATE_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/pandoc-filters/typst-template");

/// The 23 vendored Quarto 1 latex template files (`template.tex`, 15
/// Quarto-division `.tex` partials, 7 Pandoc-division `.latex` partials),
/// flat, from `src/resources/formats/pdf/pandoc/` at [`QUARTO_CLI_PIN`]. They
/// override Pandoc's built-in partials by name; Pandoc resolves
/// `$partial()$` relative to the template's own directory, so they stay
/// siblings. Checked against `resources/pandoc-filters/latex-template.sha256`
/// by the `latex_template_manifest` test. Not yet wired into a render
/// (plan 3.4 stages them).
pub static LATEX_TEMPLATE_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/pandoc-filters/latex-template");

/// The 22 vendored Quarto 1 beamer template files (`template.tex` plus the
/// same partials as the pdf tree, minus `document-metadata`), flat, from
/// `src/resources/formats/beamer/pandoc/` at [`QUARTO_CLI_PIN`]. Same
/// mechanism as [`LATEX_TEMPLATE_DIR`]. Checked against
/// `resources/pandoc-filters/beamer-template.sha256` by the
/// `beamer_template_manifest` test. Not yet wired into a render (plan 7.2).
pub static BEAMER_TEMPLATE_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/pandoc-filters/beamer-template");

/// The vendored typst packages (fontawesome/marginalia/octique/orange-book/
/// showybox/theorion) + embedded Font Awesome fonts (pandoc-hybrid-typst
/// Phase 1 package/font vendoring, plus orange-book for hermetic book
/// renders — bd-qr8ryv79), staged unconditionally by Phase 2's
/// `TypstCompileStage` — `resources/typst-packages/packages/preview/<name>/
/// <version>/` and `resources/typst-packages/fonts/`. See
/// `resources/typst-packages/README.md`.
pub static TYPST_PACKAGES_DIR: include_dir::Dir =
    include_dir!("$CARGO_MANIFEST_DIR/../../resources/typst-packages");
