//! The per-format pandoc-defaults literal table and the pandoc-defaults
//! forwarding allow-list (P7 Task 4, `2026-09-18-pandoc-hybrid-P7-implementation.md`
//! Task 4, Finding 1/Finding 2).
//!
//! Two families of "pandoc-defaults" state live here, on purpose kept
//! distinct even though both ultimately become CLI args or filter-params
//! entries:
//!
//! - [`format_pandoc_defaults`] — literals Q2 already knows and always
//!   applies for a given base format (`page-width`, `output-divs`,
//!   `default-image-extension`), taken from Q1's `formats.ts`/
//!   `formats-shared.ts` at the pinned tag. `page-width`/`output-divs` are
//!   **not** pandoc CLI flags — Q1's own `layout.ts`/filter code reads them
//!   from `QUARTO_FILTER_PARAMS` (verified: `resources/pandoc-resources/filters/layout/wp.lua`'s
//!   `wpPageWidth()` reads `param("page-width", nil)`; `output-divs` is
//!   already a `QUARTO_FILTER_PARAMS` key in
//!   [`super::params::insert_active_filters`]). `default-image-extension`
//!   **is** a real pandoc CLI flag (`--default-image-extension`).
//! - [`PANDOC_DEFAULTS_ALLOW_LIST`] + [`build_forwarded_args`] — an
//!   **allow-list**, not a full `kPandocDefaultsKeys` pass-through
//!   (Finding 2): forward exactly the keys this plan names a v1 need for,
//!   each read from the document's already-format-resolved metadata.
//!   `number-sections`/`number-offset` are deliberately excluded — see
//!   `test_allow_list_excludes_number_sections` below and the epic's
//!   Missing-test-pass item 2.

use std::path::Path;

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::ConfigValue;
use quarto_pandoc_types::config_value::ConfigValueKind;

use crate::format::FormatIdentifier;
use crate::pandoc_request::PandocArg;
use crate::pandoc_target::PandocTarget;
use crate::stage::PipelineError;

/// The per-format pandoc-defaults literal table (Finding 1). Fields are
/// `None` when the format has no opinion (native/HTML-family formats never
/// reach this table — [`crate::stage::stages::PandocWriteStage`] is the only
/// caller).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FormatPandocDefaults {
    /// `QUARTO_FILTER_PARAMS["page-width"]` (inches) — read by the vendored
    /// layout Lua (`wp.lua`'s `wpPageWidth()`), not a pandoc CLI flag.
    pub page_width: Option<f64>,
    /// `QUARTO_FILTER_PARAMS["output-divs"]` override. `None` means "use
    /// the builder's own base default" (`true`,
    /// [`super::params::insert_active_filters`]).
    pub output_divs: Option<bool>,
    /// `--default-image-extension` — a real pandoc CLI flag.
    pub default_image_extension: Option<&'static str>,
}

/// Look up [`FormatPandocDefaults`] for a pandoc-hybrid base format.
///
/// Keyed by [`FormatIdentifier`], not the output-extension string
/// (long-tail Phase 1 wrinkle 1): extension keys collide for the tail —
/// `"xml"` would be both opendocument's wordprocessor defaults and
/// docbook's plaintext defaults, and Typst's extension is `"pdf"`, not
/// `"typst"`. The old `"docx" | "odt"` arm's Odt half returns together
/// with the `Odt` variant (long-tail Phase 2).
pub fn format_pandoc_defaults(id: FormatIdentifier) -> FormatPandocDefaults {
    match id {
        // TeX output epic plan 3.3: Quarto 1's `format-pdf.ts` sets `default-image-extension:
        // pdf` for every engine. (`beamer` shares it, plan 7.2; `context` has its own writer.)
        FormatIdentifier::Latex | FormatIdentifier::Pdf | FormatIdentifier::Beamer => {
            FormatPandocDefaults {
                page_width: None,
                output_divs: None,
                default_image_extension: Some("pdf"),
            }
        }
        FormatIdentifier::Docx => FormatPandocDefaults {
            page_width: Some(6.5),
            output_divs: None,
            default_image_extension: Some("png"),
        },
        FormatIdentifier::Pptx => FormatPandocDefaults {
            page_width: None,
            output_divs: Some(false),
            default_image_extension: Some("png"),
        },
        // Long-tail Phase 2 (Tier A): the wordprocessor trio (Q1's
        // `createWordprocessorFormat`; `rtfFormat()` shares the base) gets
        // the docx-shaped 6.5-inch page + png; fb2 (Q1's
        // `createEbookFormat`) is reflowable so no page-width, png only;
        // the 21 `plaintextFormat` variants are png-only too.
        FormatIdentifier::Odt | FormatIdentifier::Opendocument | FormatIdentifier::Rtf => {
            FormatPandocDefaults {
                page_width: Some(6.5),
                output_divs: None,
                default_image_extension: Some("png"),
            }
        }
        FormatIdentifier::Fb2
        | FormatIdentifier::Plain
        | FormatIdentifier::Rst
        | FormatIdentifier::Org
        | FormatIdentifier::Muse
        | FormatIdentifier::Ms
        | FormatIdentifier::Man
        | FormatIdentifier::Texinfo
        | FormatIdentifier::Tei
        | FormatIdentifier::Zimwiki
        | FormatIdentifier::Dokuwiki
        | FormatIdentifier::Haddock
        | FormatIdentifier::Json
        | FormatIdentifier::Native
        | FormatIdentifier::Icml
        | FormatIdentifier::Jira
        | FormatIdentifier::Mediawiki
        | FormatIdentifier::Xwiki
        | FormatIdentifier::Textile
        | FormatIdentifier::Docbook
        | FormatIdentifier::Docbook4
        | FormatIdentifier::Docbook5 => FormatPandocDefaults {
            page_width: None,
            output_divs: None,
            default_image_extension: Some("png"),
        },
        // Long-tail Phase 3 (Tier B): the markdown family. Q1's bare
        // `markdown` is `pandocMarkdownFormat()` — plaintext base, no
        // output-divs override — while every other `isMarkdownOutput`
        // flavor is `markdownFormat(displayName)`, which sets
        // `render: {output-divs: false}` (executed-cell output must not be
        // wrapped in a `::: cell` Div markdown writers can't express).
        // All nine inherit plaintextFormat's png image default; gfm and
        // commonmark join the table here after Phase 1 left them at the
        // no-op default.
        FormatIdentifier::Markdown => FormatPandocDefaults {
            page_width: None,
            output_divs: None,
            default_image_extension: Some("png"),
        },
        FormatIdentifier::MarkdownStrict
        | FormatIdentifier::MarkdownPhpExtra
        | FormatIdentifier::MarkdownGithub
        | FormatIdentifier::MarkdownMmd
        | FormatIdentifier::Markua
        | FormatIdentifier::CommonmarkX
        | FormatIdentifier::Gfm
        | FormatIdentifier::CommonMark => FormatPandocDefaults {
            page_width: None,
            output_divs: Some(false),
            default_image_extension: Some("png"),
        },
        // Long-tail Phase 5 (Tier D): the JS slide family
        // (`createHtmlPresentationFormat`) — png-only image default like
        // the plaintext tail; no page-width (decks have no pages) and no
        // output-divs override (the cell Div renders fine into HTML).
        FormatIdentifier::S5
        | FormatIdentifier::Dzslides
        | FormatIdentifier::Slidy
        | FormatIdentifier::Slideous => FormatPandocDefaults {
            page_width: None,
            output_divs: None,
            default_image_extension: Some("png"),
        },
        _ => FormatPandocDefaults::default(),
    }
}

/// The pandoc-defaults forwarding allow-list (Finding 2). Deliberately
/// **not** full `kPandocDefaultsKeys` pass-through — every key here has its
/// own bound test row in `2026-09-18-pandoc-hybrid-P7-implementation.md`
/// Task 4's Test Seam Spec. `number-sections`/`number-offset` are excluded
/// on purpose (Missing-test-pass item 2): Q1 itself deletes them for a
/// non-latex/typst/markdown target (`pandoc.ts:1044-1057` at the pinned
/// tag), so forwarding them here would produce a third, unaudited
/// behavior.
pub const PANDOC_DEFAULTS_ALLOW_LIST: &[&str] = &[
    "reference-doc",
    "template",
    "highlight-style",
    "toc",
    "toc-depth",
    "reference-location",
    "shift-heading-level-by",
    "slide-level",
];

/// The two path-shaped forwarded keys. Resolved to a document-relative
/// [`ConfigValueKind::Path`] at merge time by
/// [`crate::project::format_paths::FORMAT_PATH_KEYS`]'s
/// `MarkPolicy::ExistenceSilent` policy when the file exists; left as
/// `Scalar` (unresolved) when it does not, or when the layer is never
/// marked (extension formats) — see [`build_forwarded_args`]'s handling
/// of that case.
const PATH_SHAPED_ALLOW_LIST_KEYS: &[&str] = &["reference-doc", "template"];

/// Build the `Q-5-30` hard-error diagnostic for a `reference-doc`/`template`
/// entry whose declared file does not exist. Unlike `css`'s `Q-5-29` (a
/// warning — a missing stylesheet degrades gracefully), a missing
/// `reference-doc`/`template` cannot be handed to pandoc at all: **(measured)**
/// pandoc 3.11 exits 99 with a bare, span-free `File X not found in resource
/// path` if this diagnostic did not fire first.
fn missing_pandoc_path_error(key: &str, declared: &str, entry: &ConfigValue) -> DiagnosticMessage {
    DiagnosticMessageBuilder::error(format!("`{key}: {declared}` does not exist"))
        .with_code("Q-5-30")
        .with_location(entry.source_info.clone())
        .problem(format!(
            "The `{key}` entry names a file that does not exist, so pandoc \
             cannot use it. Resolved relative to the file that declared it \
             (or the project root, for a leading `/`)."
        ))
        .add_hint(format!(
            "Check the path in the `{key}` entry, or add the missing file."
        ))
        .build()
}

/// Build the pandoc CLI args for the allow-listed keys present in `meta`
/// (already the render's format-resolved metadata — `format:` scoping has
/// been flattened by the time [`crate::stage::stages::PandocWriteStage`]
/// runs), plus the per-format literal defaults
/// ([`format_pandoc_defaults`]'s `default_image_extension`).
///
/// `slide-level` is forwarded only for [`FormatIdentifier::Pptx`] (T4.3) —
/// pandoc accepts `--slide-level` for every writer, but Q1 never sets it
/// for docx, and forwarding it unconditionally would silently change docx
/// output the day a document declares `slide-level:` for an unrelated
/// reason (e.g. a shared `_metadata.yml`).
pub fn build_forwarded_args(
    stage_name: &str,
    path_ctx: &crate::config_paths::PathCtx<'_>,
    is_file: &dyn Fn(&Path) -> bool,
    meta: &ConfigValue,
    base_format: FormatIdentifier,
) -> Result<Vec<PandocArg>, PipelineError> {
    let mut args = Vec::new();
    // `None` for formats without a target (Pdf today): they take every
    // generic rule.
    let target = PandocTarget::for_identifier(base_format);
    let allows = |rule: fn(&PandocTarget) -> bool| target.as_ref().is_none_or(rule);

    for key in PATH_SHAPED_ALLOW_LIST_KEYS {
        // Typst has its own dedicated `--template` mechanism
        // (`pandoc_write::resolve_user_template_path` + copying the user's
        // file over the vendored 8-partial template directory, since
        // Pandoc's `$partial.typ()$` inclusion requires every partial to be
        // a sibling of the file passed via `--template`). Forwarding
        // `template` generically here as well would emit a second
        // `--template` pointing directly at the user's single file, which
        // — placed later in the pandoc invocation than typst's own flag —
        // would silently win and drop the vendored partials.
        if *key == "template" && !allows(PandocTarget::forwards_template) {
            continue;
        }
        let Some(value) = meta.get(key) else {
            continue;
        };
        match &value.value {
            // `FORMAT_PATH_KEYS`' `MarkPolicy::ExistenceSilent` resolves
            // this to a **document-relative** path at merge time. Pandoc
            // is spawned without a `current_dir` override
            // (`PandocWriteStage::run` inherits the process cwd), so
            // `resolve_config_path` turns it into an absolute path here;
            // it is never passed verbatim.
            ConfigValueKind::Path(_) => {
                let Some(path) = crate::config_paths::resolve_config_path(value, path_ctx)
                    .and_then(|r| r.file())
                else {
                    continue;
                };
                args.push(PandocArg::text(format!("--{key}")));
                args.push(PandocArg::Path(path));
            }
            // Unmarked: either the merge-time marking found no file, or
            // the value comes from a layer that is never marked (an
            // extension's `contributes.formats`, GH #1010). Resolve it
            // against its declaring file — the `_extension.yml` dir for
            // a bundled file — and forward it only if it exists there.
            _ => {
                if let Some(candidate) =
                    crate::config_paths::resolve_config_file_with(value, path_ctx, is_file)
                    && candidate.exists
                {
                    args.push(PandocArg::text(format!("--{key}")));
                    args.push(PandocArg::Path(candidate.path));
                    continue;
                }
                let declared = value.as_plain_text().unwrap_or_default();
                return Err(PipelineError::stage_error_with_diagnostics(
                    stage_name,
                    vec![missing_pandoc_path_error(key, &declared, value)],
                ));
            }
        }
    }

    // Typst's highlighting is owned by `typst_highlight`, which also
    // honors `syntax-highlighting:` and generates the definitions block.
    // The TeX family resolves highlighting in `pandoc_target::tex` (plan 3.3).
    if allows(PandocTarget::forwards_highlight_style)
        && !target
            .as_ref()
            .is_some_and(PandocTarget::resolves_tex_highlighting)
        && let Some(value) = meta.get("highlight-style")
        && let Some(v) = value.as_plain_text()
    {
        args.push(PandocArg::text("--highlight-style"));
        // A theme file (`.theme`/`.xml`) is a path: pandoc would resolve a
        // relative one against its cwd, which differs between native and
        // wasm, so resolve it against the file that declared it
        // (`crate::config_paths`). Built-in style names pass verbatim.
        let theme_file = (v.ends_with(".theme") || v.ends_with(".xml"))
            .then(|| crate::config_paths::resolve_config_path(value, path_ctx))
            .flatten()
            .and_then(|r| r.file());
        match theme_file {
            Some(path) => args.push(PandocArg::Path(path)),
            None => args.push(PandocArg::Text(v)),
        }
    }
    // Typst never consumes pandoc's own `--toc`/`--toc-depth`-driven
    // internal TOC-insertion (`WriterOptions.writerTableOfContents`/
    // `writerTOCDepth`) directly as a writer feature — both
    // `resources/pandoc-resources/formats/typst/pandoc/quarto/typst-template.typ` (Q2's own
    // default template) and every vendored extension's own `typst-show.typ`
    // (e.g. orange-book) read `toc`/`toc-depth` purely as
    // `$toc$`/`$toc-depth$` *template variables*, feeding a native Typst
    // `#outline(depth: toc_depth)` call directly. Forwarding a *bare*
    // `--toc-depth` CLI flag is therefore not just unnecessary but actively
    // harmful: pandoc's CLI parser hard-validates `--toc-depth` to 1-6
    // (verified directly), while Typst's own outline has no such cap — a
    // book with deep heading nesting (`orange-book`'s smoke-all fixture sets
    // `toc-depth: 17`) fails to render at all for a restriction that would
    // never have applied to it.
    //
    // This does NOT mean `$toc-depth$` is simply populated straight from
    // document metadata regardless of CLI flags, though — the vendored
    // `resources/pandoc-resources/filters/quarto-post/typst.lua`'s `Meta`
    // filter (ported from Q1) unconditionally *overwrites*
    // `meta["toc-depth"]` with `tostring(PANDOC_WRITER_OPTIONS["toc_depth"])`
    // before the template ever substitutes `$toc-depth$` — i.e. by
    // template-substitution time the value is pandoc's own *writer-options*
    // idea of toc-depth, not the document's raw metadata. And
    // `PANDOC_WRITER_OPTIONS.toc_depth` only reflects a value other than
    // pandoc's built-in default of 3 when it was populated via a real
    // `--toc-depth` CLI flag or a `--defaults` file — a bare `--metadata
    // toc-depth=N` does NOT propagate to it (verified empirically with
    // `pandoc -t typst --lua-filter=<probe>`). So skipping CLI forwarding
    // entirely (as below) silently resets any custom `toc-depth` back to 3;
    // [`crate::pandoc_target::typst::toc_defaults_yaml`] is the other half of this fix —
    // it threads the real value through a `--defaults` file instead, which
    // bypasses the CLI's 1-6 validation (confirmed: `pandoc --defaults=<yaml
    // with toc-depth: 17>` succeeds with no range check at all).
    if allows(PandocTarget::forwards_toc) {
        if meta.get("toc").and_then(|v| v.as_bool()) == Some(true) {
            args.push(PandocArg::text("--toc"));
        }
        if let Some(n) = meta.get("toc-depth").and_then(|v| v.as_int()) {
            args.push(PandocArg::text("--toc-depth"));
            args.push(PandocArg::text(n.to_string()));
        }
    }
    // Typst's `reference-location` values are consumed by the vendored Lua
    // filters via `QUARTO_FILTER_PARAMS`. Pandoc accepts only block/section/
    // document here, so forwarding `margin` both fails and bypasses the
    // Typst-specific behavior.
    // The TeX family also keeps `margin` away from Pandoc (it rejects it, and Quarto 1 strips it,
    // `filters.ts:419-431`); `block`, `section` and `document` still go to Pandoc.
    let is_tex = crate::tex_dispatch::is_tex_family(base_format);
    if allows(PandocTarget::forwards_reference_location)
        && let Some(v) = meta
            .get("reference-location")
            .and_then(|v| v.as_plain_text())
        && !(is_tex && v == "margin")
    {
        args.push(PandocArg::text("--reference-location"));
        args.push(PandocArg::text(v));
    }
    if let Some(n) = meta.get("shift-heading-level-by").and_then(|v| v.as_int()) {
        args.push(PandocArg::text("--shift-heading-level-by"));
        args.push(PandocArg::text(n.to_string()));
    }
    if base_format == FormatIdentifier::Pptx
        && let Some(n) = meta.get("slide-level").and_then(|v| v.as_int())
    {
        args.push(PandocArg::text("--slide-level"));
        args.push(PandocArg::text(n.to_string()));
    }
    // `top-level-division` is the chapter-boundary lever Typst and
    // LaTeX share (book-projects P2: a single-file book merge sets
    // `top-level-division: chapter`). Gated to those two writers for
    // the same reason `slide-level` is pptx-only.
    // Pdf has no target until the LaTeX target lands, but shares the rule.
    if (target.is_some_and(|t| t.forwards_top_level_division())
        || base_format == FormatIdentifier::Pdf)
        && let Some(v) = meta
            .get("top-level-division")
            .and_then(|v| v.as_plain_text())
    {
        args.push(PandocArg::text("--top-level-division"));
        args.push(PandocArg::text(v));
    }

    // The TeX family keeps the keys Quarto 1 keeps for it (`kPandocDefaultsKeys`; `pandoc.ts:1054-1065`
    // deletes `number-sections` and `number-offset` only for targets other than latex, typst and
    // markdown): numbering and `listings`.
    if is_tex {
        if meta.get("number-sections").and_then(|v| v.as_bool()) == Some(true) {
            args.push(PandocArg::text("--number-sections"));
        }
        if let Some(offset) = meta.get("number-offset") {
            let parts: Vec<String> = match offset.as_array() {
                Some(items) => items
                    .iter()
                    .filter_map(|v| v.as_int_lenient().map(|n| n.to_string()))
                    .collect(),
                None => offset
                    .as_int_lenient()
                    .map(|n| vec![n.to_string()])
                    .unwrap_or_default(),
            };
            if !parts.is_empty() {
                args.push(PandocArg::text("--number-offset"));
                args.push(PandocArg::text(parts.join(",")));
            }
        }
        if meta.get("listings").and_then(|v| v.as_bool()) == Some(true) {
            args.push(PandocArg::text("--listings"));
        }
        // Pandoc prints `\citep` (natbib) or `\autocite` (biblatex) for a `Cite` only when told
        // to (Quarto 1: `cite-method` in the defaults); the default, `citeproc`, needs nothing.
        // A resolved `Cite` prints its resolved text without a flag (plan 3.7).
        // The method is the shared rule (`crate::cite_method`), so `cite-method: natbib` with no
        // bibliography passes no flag, as in Quarto 1.
        match crate::cite_method::cite_method(meta, None).ok().flatten() {
            Some(crate::cite_method::CiteMethod::Natbib) => args.push(PandocArg::text("--natbib")),
            Some(crate::cite_method::CiteMethod::Biblatex) => {
                args.push(PandocArg::text("--biblatex"))
            }
            _ => {}
        }
    }

    if let Some(ext) = format_pandoc_defaults(base_format).default_image_extension {
        args.push(PandocArg::text("--default-image-extension"));
        args.push(PandocArg::text(ext));
    }

    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use quarto_source_map::SourceInfo;

    use std::path::Path;

    /// An existence probe under which no file exists.
    fn no_files(_: &Path) -> bool {
        false
    }

    /// No provenance: every value resolves against `/doc/dir`.
    fn test_ctx() -> crate::config_paths::PathCtx<'static> {
        crate::config_paths::PathCtx {
            source_context: None,
            project_dir: Path::new("/doc"),
            document_dir: Path::new("/doc/dir"),
        }
    }

    fn scalar_meta(entries: &[(&str, &str)]) -> ConfigValue {
        use quarto_pandoc_types::ConfigMapEntry;
        ConfigValue::new_map(
            entries
                .iter()
                .map(|(k, v)| ConfigMapEntry {
                    key: k.to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_string(*v, SourceInfo::for_test()),
                })
                .collect(),
            SourceInfo::for_test(),
        )
    }

    fn bool_meta(key: &str, value: bool) -> ConfigValue {
        use quarto_pandoc_types::ConfigMapEntry;
        ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: key.to_string(),
                key_source: SourceInfo::for_test(),
                value: ConfigValue::new_bool(value, SourceInfo::for_test()),
            }],
            SourceInfo::for_test(),
        )
    }

    fn int_value(n: i64) -> ConfigValue {
        ConfigValue::new_scalar(yaml_rust2::Yaml::Integer(n), SourceInfo::for_test())
    }

    /// T4.1: the per-format defaults table, keyed by
    /// [`FormatIdentifier`] (Phase 1 long-tail wrinkle 1: extension-string
    /// keys collide for the tail — `xml` would be both opendocument's
    /// wordprocessor defaults and docbook's plaintext defaults).
    #[test]
    fn test_format_defaults_table() {
        let docx = format_pandoc_defaults(FormatIdentifier::Docx);
        assert_eq!(docx.page_width, Some(6.5));
        assert_eq!(docx.default_image_extension, Some("png"));

        let pptx = format_pandoc_defaults(FormatIdentifier::Pptx);
        assert_eq!(pptx.output_divs, Some(false));
        assert_eq!(pptx.default_image_extension, Some("png"));

        for id in [
            FormatIdentifier::Html,
            // `Pdf` and `Latex` now have one (plan 3.3: `default-image-extension: pdf`,
            // `test_tex_default_image_extension_is_pdf`).
            FormatIdentifier::Epub,
            FormatIdentifier::Typst,
            FormatIdentifier::Revealjs,
        ] {
            assert_eq!(
                format_pandoc_defaults(id),
                FormatPandocDefaults::default(),
                "{id} must have no pandoc-defaults opinion"
            );
        }

        // Long-tail Phase 3 (Tier B): Q1's bare `markdown` is
        // `pandocMarkdownFormat()` — plaintextFormat with **no**
        // output-divs override, so the builder default (`true`) stays;
        // every other `isMarkdownOutput` flavor goes through
        // `markdownFormat(displayName)`, which sets
        // `render: {output-divs: false}`. All nine are png-image.
        let markdown = format_pandoc_defaults(FormatIdentifier::Markdown);
        assert_eq!(markdown.page_width, None);
        assert_eq!(markdown.output_divs, None);
        assert_eq!(markdown.default_image_extension, Some("png"));

        for id in [
            FormatIdentifier::MarkdownStrict,
            FormatIdentifier::MarkdownPhpExtra,
            FormatIdentifier::MarkdownGithub,
            FormatIdentifier::MarkdownMmd,
            FormatIdentifier::Markua,
            FormatIdentifier::CommonmarkX,
            FormatIdentifier::Gfm,
            FormatIdentifier::CommonMark,
        ] {
            let defaults = format_pandoc_defaults(id);
            assert_eq!(
                defaults.output_divs,
                Some(false),
                "output-divs for {id} (Q1 markdownFormat override)"
            );
            assert_eq!(defaults.page_width, None, "page-width for {id}");
            assert_eq!(
                defaults.default_image_extension,
                Some("png"),
                "default image extension for {id}"
            );
        }
    }

    /// Typst's highlighting is owned by `typst_highlight`; the generic
    /// `--highlight-style` forwarding must not also fire for it (a second,
    /// deprecated flag would fight the generated definitions), while other
    /// formats keep forwarding it.
    #[test]
    fn test_highlight_style_forwarding_is_typst_skipped() {
        let meta = scalar_meta(&[("highlight-style", "tango")]);
        let args_for =
            |id| build_forwarded_args("pandoc-write", &test_ctx(), &no_files, &meta, id).unwrap();
        let has_flag = |args: &[PandocArg]| {
            args.iter()
                .any(|a| a.to_string_lossy() == "--highlight-style")
        };
        assert!(has_flag(&args_for(FormatIdentifier::Docx)));
        assert!(!has_flag(&args_for(FormatIdentifier::Typst)));
        // The TeX family resolves highlighting itself (plan 3.3): no deprecated flag.
        for id in [
            FormatIdentifier::Latex,
            FormatIdentifier::Pdf,
            FormatIdentifier::Beamer,
            FormatIdentifier::Context,
        ] {
            assert!(!has_flag(&args_for(id)), "{id:?}");
        }
    }

    /// Phase 1 wrinkle 2: typst's `template` is owned by its dedicated
    /// vendored-partials mechanism, so `build_forwarded_args` must skip the
    /// generic `template` forwarding for Typst while still forwarding it
    /// for Docx — both polarities, or the skip is vacuous.
    #[test]
    fn test_template_forwarding_is_typst_skipped() {
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "template".to_string(),
                key_source: SourceInfo::for_test(),
                value: ConfigValue::new_path(
                    "custom-template.docx".to_string(),
                    SourceInfo::for_test(),
                ),
            }],
            SourceInfo::for_test(),
        );

        let docx_args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Docx,
        )
        .unwrap();
        assert!(
            docx_args
                .iter()
                .any(|a| a.to_string_lossy() == "--template"),
            "docx must forward --template: {docx_args:?}"
        );

        let typst_args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Typst,
        )
        .unwrap();
        assert!(
            !typst_args
                .iter()
                .any(|a| a.to_string_lossy() == "--template"),
            "typst's template is owned by the vendored-partials mechanism: {typst_args:?}"
        );
    }

    /// Plan 3.4: the TeX target owns `template` too. Its staging puts the user's template beside
    /// the vendored partials, so a second `--template` naming the user's file alone would win and
    /// drop them.
    #[test]
    fn test_template_forwarding_is_tex_skipped() {
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "template".to_string(),
                key_source: SourceInfo::for_test(),
                value: ConfigValue::new_path("custom.tex".to_string(), SourceInfo::for_test()),
            }],
            SourceInfo::for_test(),
        );
        let args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Latex,
        )
        .unwrap();
        assert!(
            !args.iter().any(|a| a.to_string_lossy() == "--template"),
            "latex's template is owned by the staged template tree: {args:?}"
        );
    }

    /// T4.2: the forwarding allow-list — the discriminator is the
    /// *excluded* keys (`citeproc`, `wrap`, `columns`), not just presence
    /// of the included ones (see the module's Refactor-induced-vacuity
    /// note in the plan: a test asserting only inclusion survives a full
    /// pass-through refactor). Also proves Typst's `reference-location` is
    /// carried through filter params, not forwarded as a Pandoc CLI flag.
    #[test]
    fn test_forwarding_is_allow_listed() {
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "highlight-style".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_string("pygments", SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "toc".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_bool(true, SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "toc-depth".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: int_value(2),
                },
                ConfigMapEntry {
                    key: "reference-location".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_string("section", SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "shift-heading-level-by".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: int_value(1),
                },
                // Non-allow-listed keys — must NOT be forwarded.
                ConfigMapEntry {
                    key: "citeproc".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_bool(true, SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "wrap".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_string("auto", SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "columns".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: int_value(72),
                },
            ],
            SourceInfo::for_test(),
        );

        let args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Docx,
        )
        .expect("no path-shaped keys present, must not error");
        let joined: Vec<String> = args
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();

        assert!(joined.contains(&"--highlight-style".to_string()));
        assert!(joined.contains(&"pygments".to_string()));
        assert!(joined.contains(&"--toc".to_string()));
        assert!(joined.contains(&"--toc-depth".to_string()));
        assert!(joined.contains(&"--reference-location".to_string()));
        assert!(joined.contains(&"--shift-heading-level-by".to_string()));

        let typst_args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &scalar_meta(&[("reference-location", "margin")]),
            FormatIdentifier::Typst,
        )
        .expect("Typst margin references are filter params, not CLI args");
        assert!(
            !typst_args
                .iter()
                .any(|arg| arg.to_string_lossy() == "--reference-location"),
            "Typst must not receive Pandoc's unsupported --reference-location margin: {typst_args:?}"
        );

        let docx_args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &scalar_meta(&[("reference-location", "section")]),
            FormatIdentifier::Docx,
        )
        .expect("valid Pandoc reference-location should still be forwarded");
        assert!(
            docx_args
                .iter()
                .any(|arg| arg.to_string_lossy() == "--reference-location"),
            "non-Typst formats must retain reference-location forwarding: {docx_args:?}"
        );

        assert!(
            !joined.iter().any(|a| a.contains("citeproc")),
            "citeproc must not be forwarded: {joined:?}"
        );
        assert!(
            !joined.iter().any(|a| a == "wrap" || a == "auto"),
            "wrap must not be forwarded: {joined:?}"
        );
        assert!(
            !joined.iter().any(|a| a == "columns" || a == "72"),
            "columns must not be forwarded: {joined:?}"
        );
    }

    /// Typst never consumes pandoc's own `--toc`/`--toc-depth`-driven TOC
    /// insertion — both Q2's own default `typst-template.typ` and every
    /// vendored extension's `typst-show.typ` read `toc`/`toc-depth` purely
    /// as template variables. Forwarding them is not just unnecessary but
    /// actively harmful: pandoc's CLI parser hard-validates `--toc-depth`
    /// to 1-6, but Typst's own native `#outline()` has no such cap (the
    /// `orange-book` smoke-all fixture legitimately sets `toc-depth: 17`).
    /// RED before the fix (both args forwarded, `17` included verbatim —
    /// would have made pandoc reject the invocation outright).
    #[test]
    fn test_toc_args_not_forwarded_for_typst() {
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "toc".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_bool(true, SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "toc-depth".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: int_value(17),
                },
            ],
            SourceInfo::for_test(),
        );

        let args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Typst,
        )
        .expect("no path-shaped keys present, must not error");
        let joined: Vec<String> = args
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();

        assert!(
            !joined
                .iter()
                .any(|a| a == "--toc" || a == "--toc-depth" || a == "17"),
            "toc/toc-depth must not be forwarded for Typst: {joined:?}"
        );
    }

    /// The other half of the Typst toc-depth fix: since a bare `--toc-depth`
    /// CLI flag is skipped (test above), the value must instead reach
    /// pandoc via a `--defaults` file, or `PANDOC_WRITER_OPTIONS.toc_depth`
    /// (and therefore the vendored `typst.lua`'s `meta["toc-depth"]`
    /// override) silently falls back to pandoc's built-in default of 3.
    #[test]
    fn test_typst_toc_defaults_yaml_carries_depth_past_pandoc_cli_cap() {
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "toc".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_bool(false, SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "toc-depth".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: int_value(17),
                },
            ],
            SourceInfo::for_test(),
        );

        let yaml =
            crate::pandoc_target::typst::toc_defaults_yaml(&meta).expect("toc-depth is present");
        assert!(yaml.contains("toc-depth: 17"), "{yaml}");
        assert!(yaml.contains("toc: false"), "{yaml}");
    }

    #[test]
    fn test_typst_toc_defaults_yaml_none_when_no_toc_keys_present() {
        let meta = ConfigValue::new_map(vec![], SourceInfo::for_test());
        assert!(crate::pandoc_target::typst::toc_defaults_yaml(&meta).is_none());
    }

    /// Negative control for the test above: a non-Typst Pandoc-hybrid
    /// format (docx here, matching `test_forwarding_is_allow_listed`'s own
    /// choice) still gets `--toc`/`--toc-depth` forwarded — pandoc's LaTeX/
    /// docx/pptx writers genuinely drive their own TOC insertion from these
    /// flags, unlike Typst.
    #[test]
    fn test_toc_args_still_forwarded_for_non_typst() {
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "toc".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_bool(true, SourceInfo::for_test()),
                },
                ConfigMapEntry {
                    key: "toc-depth".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: int_value(2),
                },
            ],
            SourceInfo::for_test(),
        );

        let args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Docx,
        )
        .expect("no path-shaped keys present, must not error");
        let joined: Vec<String> = args
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();

        assert!(joined.contains(&"--toc".to_string()));
        assert!(joined.contains(&"--toc-depth".to_string()));
        assert!(joined.contains(&"2".to_string()));
    }

    /// T4.3: `slide-level` is forwarded for pptx only.
    #[test]
    fn test_slide_level_is_pptx_only() {
        let meta = scalar_meta(&[]);
        // Use an int entry directly since scalar_meta only builds strings.
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "slide-level".to_string(),
                key_source: SourceInfo::for_test(),
                value: int_value(3),
            }],
            meta.source_info.clone(),
        );

        let pptx_args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Pptx,
        )
        .unwrap();
        assert!(
            pptx_args
                .iter()
                .any(|a| a.to_string_lossy() == "--slide-level")
        );

        let docx_args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Docx,
        )
        .unwrap();
        assert!(
            !docx_args
                .iter()
                .any(|a| a.to_string_lossy() == "--slide-level"),
            "docx must not receive --slide-level: {docx_args:?}"
        );
    }

    /// `top-level-division` is forwarded for typst and pdf only
    /// (book-projects P2: single-file book merges set
    /// `top-level-division: chapter` so the compiler treats each
    /// chapter's H1 as a true chapter boundary — the lever Typst and
    /// LaTeX share). Gated like `slide-level`: forwarding it
    /// unconditionally would hand an unaudited new flag to writers
    /// (docx, pptx, …) Q1 never sets it for.
    #[test]
    fn test_top_level_division_is_typst_and_pdf_only() {
        let meta = scalar_meta(&[("top-level-division", "chapter")]);

        for base in [FormatIdentifier::Typst, FormatIdentifier::Pdf] {
            let args =
                build_forwarded_args("pandoc-write", &test_ctx(), &no_files, &meta, base).unwrap();
            let joined: Vec<String> = args
                .iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            let pos = joined
                .iter()
                .position(|a| a == "--top-level-division")
                .unwrap_or_else(|| panic!("{base} must receive --top-level-division: {joined:?}"));
            assert_eq!(joined[pos + 1], "chapter");
        }

        for base in [FormatIdentifier::Docx, FormatIdentifier::Epub] {
            let args =
                build_forwarded_args("pandoc-write", &test_ctx(), &no_files, &meta, base).unwrap();
            assert!(
                !args
                    .iter()
                    .any(|a| a.to_string_lossy().contains("top-level-division")),
                "{base} must not receive --top-level-division: {args:?}"
            );
        }
    }

    /// T4.11 (Missing-test-pass item 2): `number-sections`/`number-offset`
    /// are never in the allow-list — Q1 deletes them itself for docx
    /// (neither latex, typst, nor markdown), so forwarding them would be a
    /// third, unaudited behavior.
    #[test]
    fn test_allow_list_excludes_number_sections() {
        assert!(!PANDOC_DEFAULTS_ALLOW_LIST.contains(&"number-sections"));
        assert!(!PANDOC_DEFAULTS_ALLOW_LIST.contains(&"number-offset"));
    }

    /// A `reference-doc` that resolved to a real `Path` is forwarded
    /// verbatim.
    #[test]
    fn test_reference_doc_path_forwarded() {
        use quarto_pandoc_types::ConfigMapEntry;
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "reference-doc".to_string(),
                key_source: SourceInfo::for_test(),
                value: ConfigValue::new_path("custom.docx".to_string(), SourceInfo::for_test()),
            }],
            SourceInfo::for_test(),
        );
        let args = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Docx,
        )
        .unwrap();
        let joined: Vec<String> = args
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            joined,
            vec![
                "--reference-doc",
                "/doc/custom.docx",
                "--default-image-extension",
                "png"
            ],
            "the pivot-form Path value resolves against the project root"
        );
    }

    /// The hard-error branch: a `reference-doc` that stayed `Scalar`
    /// (`FORMAT_PATH_KEYS`'s `ExistenceSilent` policy could not find the
    /// file) is a fatal `Q-5-30`, not a silent pass-through to pandoc.
    #[test]
    fn test_missing_reference_doc_is_fatal_q_5_30() {
        let meta = scalar_meta(&[("reference-doc", "missing.docx")]);
        let err = build_forwarded_args(
            "pandoc-write",
            &test_ctx(),
            &no_files,
            &meta,
            FormatIdentifier::Docx,
        )
        .expect_err("a missing reference-doc must be a hard error");
        let msg = err.to_string();
        assert!(
            msg.contains("missing.docx"),
            "error must name the missing file: {msg}"
        );
    }

    /// GH #1010: an extension format's `reference-doc` is never marked
    /// at merge time (the marking pass does not run for extension
    /// layers), so it arrives as a plain string. It must resolve
    /// against the directory of the `_extension.yml` that declared it,
    /// not be reported missing.
    #[test]
    fn test_extension_reference_doc_resolves_against_manifest_dir() {
        use quarto_pandoc_types::ConfigMapEntry;
        use quarto_source_map::SourceContext;

        let manifest = "/doc/_extensions/demo/_extension.yml";
        let manifest_id = quarto_yaml::file_id_for_filename(manifest);
        let mut sc = SourceContext::new();
        sc.add_file_with_id(manifest_id, manifest.to_string(), Some(String::new()));
        let path_ctx = crate::config_paths::PathCtx {
            source_context: Some(&sc),
            ..test_ctx()
        };
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "reference-doc".to_string(),
                key_source: SourceInfo::original(manifest_id, 0, 1),
                value: ConfigValue::new_string("ref.docx", SourceInfo::original(manifest_id, 0, 1)),
            }],
            SourceInfo::for_test(),
        );
        let bundled = Path::new("/doc/_extensions/demo/ref.docx");
        let is_file = |p: &Path| p == bundled;

        let args = build_forwarded_args(
            "pandoc-write",
            &path_ctx,
            &is_file,
            &meta,
            FormatIdentifier::Docx,
        )
        .expect("a bundled reference-doc must resolve");
        assert_eq!(args[0].to_string_lossy(), "--reference-doc");
        assert_eq!(args[1], PandocArg::Path(bundled.to_path_buf()));

        // The same string with no bundled file is still the hard error.
        let err = build_forwarded_args(
            "pandoc-write",
            &path_ctx,
            &no_files,
            &meta,
            FormatIdentifier::Docx,
        )
        .expect_err("a missing reference-doc must stay fatal");
        assert!(err.to_string().contains("ref.docx"), "{err}");
    }

    #[test]
    fn test_bool_meta_helper_smoke() {
        // Exercises the helper so `cargo clippy` doesn't flag it as unused
        // if a future edit trims the other callers.
        let meta = bool_meta("toc", true);
        assert_eq!(meta.get("toc").and_then(|v| v.as_bool()), Some(true));
    }

    // === long-tail Phase 2: Tier A bulk tail ===

    /// Deferred from Phase 1 wrinkle 1 as an explicit discrimination test:
    /// `docbook` and `opendocument` share the `xml` output extension but
    /// must get **different** defaults (plaintext `png`-only vs
    /// wordprocessor 6.5-inch + `png`). Keyed by `FormatIdentifier`, the
    /// table cannot collide; the old extension-keyed shape would.
    #[test]
    fn test_docbook_and_opendocument_share_extension_not_defaults() {
        let docbook = Format::resolve("docbook", &crate::early::EarlySettings::default()).unwrap();
        let opendocument =
            Format::resolve("opendocument", &crate::early::EarlySettings::default()).unwrap();
        assert_eq!(docbook.output_extension, "xml");
        assert_eq!(opendocument.output_extension, "xml");

        let docbook_defaults = format_pandoc_defaults(docbook.identifier);
        let opendocument_defaults = format_pandoc_defaults(opendocument.identifier);
        assert_eq!(
            opendocument_defaults.page_width,
            Some(6.5),
            "opendocument is a wordprocessor format"
        );
        assert_ne!(
            docbook_defaults, opendocument_defaults,
            "the shared .xml extension must not mean shared defaults"
        );
    }

    /// The wordprocessor trio (odt/opendocument/rtf — Q1's
    /// `createWordprocessorFormat` plus `rtfFormat()`'s base) gets
    /// `page-width: 6.5` + `default-image-extension: png`.
    #[test]
    fn test_tier_a_wordprocessor_defaults() {
        for name in ["odt", "opendocument", "rtf"] {
            let f = Format::resolve(name, &crate::early::EarlySettings::default()).unwrap();
            let defaults = format_pandoc_defaults(f.identifier);
            assert_eq!(defaults.page_width, Some(6.5), "page-width for {name}");
            assert_eq!(
                defaults.default_image_extension,
                Some("png"),
                "image extension for {name}"
            );
            assert_eq!(
                defaults.output_divs, None,
                "{name} must not override output-divs"
            );
        }
    }

    /// fb2 (Q1's `createEbookFormat`) gets `png` but **no** page-width —
    /// ebooks are reflowable, wordprocessors are not.
    #[test]
    fn test_tier_a_ebook_defaults() {
        let fb2 = format_pandoc_defaults(FormatIdentifier::try_from("fb2").unwrap());
        assert_eq!(fb2.default_image_extension, Some("png"));
        assert_eq!(fb2.page_width, None);
    }

    /// The 21 plaintext variants get `png` and nothing else — Q1's
    /// `plaintextFormat` sets `default-image-extension: png` and no
    /// page-width/output-divs opinion.
    #[test]
    fn test_tier_a_plaintext_defaults() {
        const PLAINTEXT: &[&str] = &[
            "plain",
            "rst",
            "org",
            "muse",
            "ms",
            "man",
            "texinfo",
            "tei",
            "zimwiki",
            "dokuwiki",
            "haddock",
            "json",
            "native",
            "icml",
            "jira",
            "mediawiki",
            "xwiki",
            "textile",
            "docbook",
            "docbook4",
            "docbook5",
        ];
        for name in PLAINTEXT {
            let f = Format::resolve(name, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("{name} must parse: {e}"));
            let defaults = format_pandoc_defaults(f.identifier);
            assert_eq!(
                defaults,
                FormatPandocDefaults {
                    page_width: None,
                    output_divs: None,
                    default_image_extension: Some("png"),
                },
                "defaults for {name}"
            );
        }
    }

    /// The single `--default-image-extension` sink (D2): one per-family row
    /// each of wordprocessor (odt), ebook (fb2), and plaintext (plain) gets
    /// `--default-image-extension png` from `build_forwarded_args` with an
    /// empty meta — and, for rtf, that `--standalone` does **not** come
    /// from here (it is `pandoc_invocation_args_for`'s job).
    #[test]
    fn test_tier_a_forwarded_args_emit_image_extension() {
        for name in ["odt", "fb2", "plain", "rtf"] {
            let f = Format::resolve(name, &crate::early::EarlySettings::default()).unwrap();
            let args = build_forwarded_args(
                "pandoc-write",
                &test_ctx(),
                &no_files,
                &scalar_meta(&[]),
                f.identifier,
            )
            .unwrap();
            let joined: Vec<String> = args
                .iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            assert_eq!(
                joined,
                vec!["--default-image-extension".to_string(), "png".to_string()],
                "forwarded args for {name} with empty meta"
            );
        }
    }

    // ---- TeX family (plan 3.3) ------------------------------------------

    fn bools_meta(entries: &[(&str, bool)]) -> ConfigValue {
        use quarto_pandoc_types::ConfigMapEntry;
        ConfigValue::new_map(
            entries
                .iter()
                .map(|(k, v)| ConfigMapEntry {
                    key: k.to_string(),
                    key_source: SourceInfo::for_test(),
                    value: ConfigValue::new_bool(*v, SourceInfo::for_test()),
                })
                .collect(),
            SourceInfo::for_test(),
        )
    }

    fn tex_args(meta: &ConfigValue, base: FormatIdentifier) -> Vec<String> {
        build_forwarded_args("test", &test_ctx(), &no_files, meta, base)
            .unwrap()
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect()
    }

    /// `default-image-extension: pdf` for the TeX family (`format-pdf.ts`).
    #[test]
    fn test_tex_default_image_extension_is_pdf() {
        for id in [
            FormatIdentifier::Latex,
            FormatIdentifier::Pdf,
            FormatIdentifier::Beamer,
        ] {
            assert_eq!(
                format_pandoc_defaults(id).default_image_extension,
                Some("pdf")
            );
        }
        let args = tex_args(&scalar_meta(&[]), FormatIdentifier::Latex);
        let at = args
            .iter()
            .position(|a| a == "--default-image-extension")
            .unwrap();
        assert_eq!(args[at + 1], "pdf");
    }

    /// Plan 3.7: `cite-method` reaches Pandoc as `--natbib` or `--biblatex` for the TeX family
    /// (the default, `citeproc`, needs no flag), and for no other target.
    #[test]
    fn test_tex_forwards_cite_method() {
        for (method, flag) in [("natbib", "--natbib"), ("biblatex", "--biblatex")] {
            // The method needs a bibliography (plan 5.3: Quarto 1's `citeMethod()`).
            let meta = scalar_meta(&[("bibliography", "r.bib"), ("cite-method", method)]);
            assert!(
                tex_args(&meta, FormatIdentifier::Latex)
                    .iter()
                    .any(|a| a == flag),
                "{method}"
            );
            assert!(
                !tex_args(&meta, FormatIdentifier::Typst)
                    .iter()
                    .any(|a| a == flag),
                "{method} on typst"
            );
        }
        let meta = scalar_meta(&[("bibliography", "r.bib"), ("cite-method", "citeproc")]);
        let args = tex_args(&meta, FormatIdentifier::Latex);
        assert!(!args.iter().any(|a| a == "--natbib" || a == "--biblatex"));
        // Edge case 2 (plan 5.3): natbib with no bibliography is no method, so no flag.
        let meta = scalar_meta(&[("cite-method", "natbib")]);
        let args = tex_args(&meta, FormatIdentifier::Latex);
        assert!(!args.iter().any(|a| a == "--natbib" || a == "--biblatex"));
    }

    /// Pandoc rejects `--reference-location=margin` (ran), and Quarto 1 strips it
    /// (`filters.ts:419-431`); the other values still go to Pandoc.
    #[test]
    fn test_tex_does_not_forward_reference_location_margin() {
        let args = tex_args(
            &scalar_meta(&[("reference-location", "margin")]),
            FormatIdentifier::Latex,
        );
        assert!(
            !args.iter().any(|a| a.contains("reference-location")),
            "{args:?}"
        );
        for value in ["block", "section", "document"] {
            let args = tex_args(
                &scalar_meta(&[("reference-location", value)]),
                FormatIdentifier::Latex,
            );
            let at = args
                .iter()
                .position(|a| a == "--reference-location")
                .unwrap();
            assert_eq!(args[at + 1], value);
        }
    }

    /// Quarto 1 deletes `number-sections` and `number-offset` for targets other than latex,
    /// typst and markdown (`pandoc.ts:1054-1065`), so it keeps them for the TeX family, as it
    /// keeps `top-level-division` and `listings` (`kPandocDefaultsKeys`).
    #[test]
    fn test_tex_forwards_numbering_division_and_listings() {
        let meta = {
            use quarto_pandoc_types::ConfigMapEntry;
            let si = SourceInfo::for_test;
            ConfigValue::new_map(
                vec![
                    ConfigMapEntry {
                        key: "number-sections".into(),
                        key_source: si(),
                        value: ConfigValue::new_bool(true, si()),
                    },
                    ConfigMapEntry {
                        key: "number-offset".into(),
                        key_source: si(),
                        value: ConfigValue::new_array(
                            vec![
                                ConfigValue::new_scalar(yaml_rust2::Yaml::Integer(1), si()),
                                ConfigValue::new_scalar(yaml_rust2::Yaml::Integer(0), si()),
                            ],
                            si(),
                        ),
                    },
                    ConfigMapEntry {
                        key: "top-level-division".into(),
                        key_source: si(),
                        value: ConfigValue::new_string("chapter", si()),
                    },
                    ConfigMapEntry {
                        key: "listings".into(),
                        key_source: si(),
                        value: ConfigValue::new_bool(true, si()),
                    },
                ],
                si(),
            )
        };
        for base in [FormatIdentifier::Latex, FormatIdentifier::Pdf] {
            let args = tex_args(&meta, base);
            assert!(
                args.contains(&"--number-sections".to_string()),
                "{base}: {args:?}"
            );
            let at = args.iter().position(|a| a == "--number-offset").unwrap();
            assert_eq!(args[at + 1], "1,0", "{base}");
            let at = args
                .iter()
                .position(|a| a == "--top-level-division")
                .unwrap();
            assert_eq!(args[at + 1], "chapter", "{base}");
            assert!(args.contains(&"--listings".to_string()), "{base}: {args:?}");
        }
        // Not for the other targets (the allow-list exclusion for docx stays).
        let args = tex_args(&meta, FormatIdentifier::Docx);
        for flag in ["--number-sections", "--number-offset", "--listings"] {
            assert!(!args.contains(&flag.to_string()), "docx: {args:?}");
        }
        // `number-sections: false` and `listings: false` are not flags.
        let off = bools_meta(&[("number-sections", false), ("listings", false)]);
        let args = tex_args(&off, FormatIdentifier::Latex);
        assert!(!args.contains(&"--number-sections".to_string()), "{args:?}");
        assert!(!args.contains(&"--listings".to_string()), "{args:?}");
    }
}
