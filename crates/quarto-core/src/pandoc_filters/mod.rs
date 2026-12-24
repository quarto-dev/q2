//! Vendored Quarto 1 pandoc filters embedded at compile time.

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

/// The Quarto 1 commit the vendored filters and templates are taken from
/// (tag `v1.12.4`; decision 66 of the QPR epic records pins as 40-character shas).
pub const QUARTO_CLI_PIN: &str = "4550edb47a9e666dfdb4cfa4e19ce96706a04899";
pub const PANDOC_PIN: &str = "3.13";

pub static FILTERS_DIR: &include_dir::Dir = &quarto_resources::PANDOC_RESOURCES_FILTERS_DIR;
pub static DATADIR_DIR: &include_dir::Dir = &quarto_resources::PANDOC_RESOURCES_PANDOC_DATADIR_DIR;

/// q2's own additions to the share tree (the wire-format shim and its test
/// probe), extracted under the same `filters/` root as [`FILTERS_DIR`]. Each
/// file is listed in `dev-docs/pandoc-resources-pins.toml`.
static FILTER_HOST: include_dir::Dir =
    include_dir::include_dir!("$CARGO_MANIFEST_DIR/filter-host/filters");
pub static FILTER_HOST_DIR: &include_dir::Dir = &FILTER_HOST;

/// Pandoc's own templates, which Quarto 1 keeps beside its partials as the
/// baseline for a pandoc bump. q2 never stages them: `latex.common` would
/// shadow Pandoc's partial.
pub const TEMPLATE_REFERENCE_COPIES: &[&str] =
    &["beamer.template", "latex.common", "latex.template"];

/// The files of a flat template tree that q2 stages: all but the reference
/// copies.
pub fn template_files(
    dir: &include_dir::Dir<'static>,
) -> impl Iterator<Item = &'static include_dir::File<'static>> {
    dir.files().filter(|f| {
        !f.path()
            .to_str()
            .is_some_and(|name| TEMPLATE_REFERENCE_COPIES.contains(&name))
    })
}

/// Static per-format `--include-in-header` resources (currently just the
/// epub follow-on's two CSS files), vendored from Q1's
/// `src/resources/formats/` per the External Sources Policy.
pub static FORMATS_DIR: &include_dir::Dir = &quarto_resources::FORMATS_DIR;
/// The 5 docx callout-icon PNGs (P7 Task 4), vendored from
/// `src/resources/formats/docx/` (v1.11.3; unchanged through v1.11.6) — outside P4's traced
/// `src/resources/filters/` vendoring closure, so extracted into the share
/// tree separately by [`bundle::extract_share_tree`].
pub static FORMATS_DOCX_DIR: &include_dir::Dir = &quarto_resources::FORMATS_DOCX_DIR;
/// The typst doctemplate partials, flat: Pandoc's `$partial.typ()$` resolves
/// relative to the main template's own directory, so they stay siblings. See
/// `typst_brand`/`typst_params` for the filter-param side of typst support.
pub static TYPST_TEMPLATE_DIR: &include_dir::Dir =
    &quarto_resources::PANDOC_RESOURCES_FORMATS_TYPST_PANDOC_QUARTO_DIR;

/// The latex `template.tex` and its Quarto-division `.tex` and Pandoc-division
/// `.latex` partials, flat, beside Pandoc's reference copies (skipped by
/// [`template_files`]). They override Pandoc's built-in partials by name;
/// Pandoc resolves `$partial()$` relative to the template's own directory, so
/// they stay siblings. Checked against
/// `tests/fixtures/pandoc-templates/latex-template.sha256` by the
/// `latex_template_manifest` test.
pub static LATEX_TEMPLATE_DIR: &include_dir::Dir =
    &quarto_resources::PANDOC_RESOURCES_FORMATS_PDF_PANDOC_DIR;

/// The beamer counterpart of [`LATEX_TEMPLATE_DIR`], without
/// `document-metadata`, checked by the `beamer_template_manifest` test.
pub static BEAMER_TEMPLATE_DIR: &include_dir::Dir =
    &quarto_resources::PANDOC_RESOURCES_FORMATS_BEAMER_PANDOC_DIR;

/// The vendored typst packages (fontawesome/marginalia/octique/orange-book/
/// showybox/theorion) + embedded Font Awesome fonts (pandoc-hybrid-typst
/// Phase 1 package/font vendoring, plus orange-book for hermetic book
/// renders — bd-qr8ryv79), staged unconditionally by Phase 2's
/// `TypstCompileStage` — `resources/typst-packages/packages/preview/<name>/
/// <version>/` and `resources/typst-packages/fonts/`. See
/// `resources/typst-packages/README.md`.
pub static TYPST_PACKAGES_DIR: &include_dir::Dir = &quarto_resources::TYPST_PACKAGES_DIR;
