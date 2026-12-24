//! The `QUARTO_FILTER_PARAMS` builder: Q2's re-derivation of Q1 TypeScript's
//! `quartoFilterParams`/`layoutFilterParams`/`crossrefFilterParams` family
//! (`src/command/render/filters.ts:128-201`, `layout.ts:23`,
//! `crossref.ts:27`, all at tag `v1.11.3`), plus two keys measurement shows
//! are structurally required even though Q1's own semantics reads them as
//! N/A (`quarto-filters`) or as a caller-supplied row (`language`) — see
//! `claude-notes/plans/2026-09-18-pandoc-hybrid-P4-implementation.md`
//! Findings for Gordon, items 1 and 2.
//!
//! Deliberate seam: [`FilterParamsBuilder`] takes `&Format`/`&ProjectContext`
//! rather than the full `&RenderContext` — the pieces the builder actually
//! needs, without pulling in `ArtifactStore` or other render-only state.
//! Task 9's `PandocWriteStage` constructs these from a real `RenderContext`.
//!
//! The `crossref-<type>-title`/`-prefix` family lives in
//! [`super::crossref_params`] (Task 5) and is wired in via [`build`]; the
//! [`FilterParamsContributor`] extension point is for *callers* (P7's
//! per-format extras), not for Q2's own built-in key families.

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::crossref::RefTypeRegistry;
use crate::format::{Format, FormatIdentifier};
use crate::language::LanguageTerms;
use crate::project::ProjectContext;

/// Extension point for callers to add or override keys after the core
/// builder runs — mirroring Q1's own spread order (`filters.ts:186`,
/// `...filterParams` applied after `...quartoFilterParams`, i.e. the
/// caller-supplied row wins on conflicts).
pub trait FilterParamsContributor {
    fn contribute(&self, blob: &mut Map<String, Value>);
}

/// The 5 docx callout-icon params (P7 Task 4). `docxCalloutImage` in the
/// vendored `callouts.lua` reads `param("icon-" .. type, nil)` for each
/// callout type and returns `nil` (icon-less, but a successful render) when
/// unset — see `resources/pandoc-resources/filters/modules/callouts.lua`.
/// `share_dir` is the directory that has a `formats/docx/<name>.png` child:
/// either the per-render extracted share tree
/// (`PandocWriteStage`'s real wiring) or the checked-in `resources/`
/// directory directly (this module's own unit test — see
/// [`format_defaults`](super::format_defaults) module docs for why the two
/// share one relative shape).
pub struct DocxCalloutIconsContributor {
    pub share_dir: PathBuf,
}

/// The 5 callout types `docxCalloutImage` looks up by
/// `"icon-" .. type` — one PNG each, vendored at
/// `resources/formats/docx/<name>.png`.
pub const DOCX_CALLOUT_ICON_NAMES: &[&str] = &["note", "tip", "warning", "caution", "important"];

impl FilterParamsContributor for DocxCalloutIconsContributor {
    fn contribute(&self, blob: &mut Map<String, Value>) {
        for name in DOCX_CALLOUT_ICON_NAMES {
            let path = self
                .share_dir
                .join("formats")
                .join("docx")
                .join(format!("{name}.png"));
            blob.insert(
                format!("icon-{name}"),
                json!(path.to_string_lossy().into_owned()),
            );
        }
    }
}

/// The `single-file-book` filter param (book-projects P2/P3, plan
/// "Decisions" #23.1) — gates `book-cleanup.lua`'s part handling,
/// `book-numbering.lua`'s counter-reset generation, and (moot once
/// cross-chapter links are already `#<id>`-shaped) `book-links.lua`.
/// Registered as a contributor, not a core key, so it only ever appears
/// for an actual single-file book-merge target — never for an ordinary
/// render, which must not see the key at all.
pub struct BookSingleFileContributor;

impl FilterParamsContributor for BookSingleFileContributor {
    fn contribute(&self, blob: &mut Map<String, Value>) {
        blob.insert("single-file-book".to_string(), json!(true));
    }
}

/// One `Position::Post` user filter forwarded into `main.lua`'s own
/// entry-point mechanism (book-projects P2b), paired with the exact Q1
/// entry-point name TS Quarto's `at:` declared for it.
pub struct EntryPointFilter {
    pub at: &'static str,
    pub path: PathBuf,
    /// `"lua"` or `"json"` — mirrors `emulatedfilter.lua`'s
    /// `make_wrapped_user_filters`/`inject_user_filters_at_entry_points`
    /// dispatch, which reads an explicit `type` field.
    pub filter_type: &'static str,
}

/// Forwards `Position::Post` user filters into `quarto-filters.entryPoints`
/// for a Pandoc-hybrid render (book-projects P2b), overriding the empty
/// default `insert_quarto_filters` sets in `build()`.
///
/// `UserFiltersStage::post()` no longer runs these filters itself on a
/// Pandoc-hybrid leg (see its own module docs) — pampa's Lua engine never
/// implemented the Q1-ported pure-Lua helpers
/// (`quarto.utils.file_metadata_filter`, `quarto.utils.combineFilters`)
/// some extension filters rely on, so they crash there. `main.lua`'s own
/// filter chain has always had these helpers, via `common/{filemetadata,
/// pandoc}.lua`. Built directly from `ResolvedFilters::post`/
/// `post_entry_points` (`crate::filter_resolve`) — no new classification,
/// just a different destination for the same bucket.
pub struct QuartoFilterEntryPointsContributor {
    pub entry_points: Vec<EntryPointFilter>,
}

impl FilterParamsContributor for QuartoFilterEntryPointsContributor {
    fn contribute(&self, blob: &mut Map<String, Value>) {
        let entry_points: Vec<Value> = self
            .entry_points
            .iter()
            .map(|ep| {
                json!({
                    "at": ep.at,
                    "path": ep.path.to_string_lossy(),
                    "type": ep.filter_type,
                })
            })
            .collect();
        blob.insert(
            "quarto-filters".to_string(),
            json!({ "entryPoints": entry_points }),
        );
    }
}

/// Builds the `QUARTO_FILTER_PARAMS` blob for one Pandoc-leg render.
pub struct FilterParamsBuilder<'a> {
    format: &'a Format,
    project: &'a ProjectContext,
    ref_type_registry: Option<&'a RefTypeRegistry>,
    language: &'a LanguageTerms,
    results_file: PathBuf,
    mediabag_dir: PathBuf,
    typst_binary: Option<&'a std::path::Path>,
    contributors: Vec<Box<dyn FilterParamsContributor>>,
}

impl<'a> FilterParamsBuilder<'a> {
    pub fn new(
        format: &'a Format,
        project: &'a ProjectContext,
        ref_type_registry: Option<&'a RefTypeRegistry>,
        language: &'a LanguageTerms,
        results_file: PathBuf,
        mediabag_dir: PathBuf,
    ) -> Self {
        Self {
            format,
            project,
            ref_type_registry,
            language,
            results_file,
            mediabag_dir,
            typst_binary: None,
            contributors: Vec::new(),
        }
    }

    /// The `typst` binary path, if known, feeding
    /// `quarto-environment.paths.Typst`. Not required — Route R's Pandoc leg
    /// doesn't need `typst` for docx/pptx; the key still needs a (possibly
    /// empty) value because `init.lua`'s accessor indexes `.paths` directly.
    pub fn with_typst_binary(mut self, path: Option<&'a std::path::Path>) -> Self {
        self.typst_binary = path;
        self
    }

    /// Registers a caller-supplied contributor (P7's per-format extras).
    /// Contributors run after every core key family, in registration order,
    /// and may override a core key.
    pub fn with_contributor(mut self, contributor: Box<dyn FilterParamsContributor>) -> Self {
        self.contributors.push(contributor);
        self
    }

    pub fn build(&self) -> Value {
        let mut blob = Map::new();

        insert_format_identifier(&mut blob, self.format);
        insert_active_filters(&mut blob, self.format);
        insert_quarto_filters(&mut blob);
        insert_project_keys(&mut blob, self.project);
        insert_language(&mut blob, self.language);
        if let Some(registry) = self.ref_type_registry {
            super::crossref_params::insert_crossref_title_prefix_family(
                &mut blob,
                registry,
                self.language,
            );
        }
        // After the registry family: a key already in the blob keeps its value.
        insert_language_filter_params(&mut blob, self.language);
        insert_numbering_params(&mut blob);
        insert_crossref_numbering_mode(&mut blob, self.format);
        insert_top_level_literals(&mut blob, &self.results_file, self.typst_binary);
        insert_mediabag_dir(&mut blob, &self.mediabag_dir);

        for contributor in &self.contributors {
            contributor.contribute(&mut blob);
        }

        Value::Object(blob)
    }
}

/// `format-identifier: { base-format, target-format }` — `filters.ts:663`'s
/// `options.format.identifier`/`options.format.formatExtras`-derived pair,
/// re-derived from Q2's own [`Format`]. `base-format` is the canonical
/// format *name* ([`FormatIdentifier::canonical_name`], e.g. `"docx"`,
/// `"typst"`) — long-tail Phase 1 wrinkle 2: this used to send the output
/// *extension*, so Typst advertised `"pdf"` and extension-based `format:`
/// scoping in extensions could never match the base format. `target-format`
/// is the possibly-extended format string (`Format::target_format`, e.g.
/// `"acm-docx"`).
fn insert_format_identifier(blob: &mut Map<String, Value>, format: &Format) {
    blob.insert(
        "format-identifier".to_string(),
        json!({
            "base-format": format.identifier.canonical_name(),
            "target-format": format.target_format,
        }),
    );
}

/// `enable-crossref`, `output-divs`, `active-filters`, `page-width` —
/// structural literals from the Task 4 worked example, with `output-divs`
/// and `page-width` overridable per format
/// ([`super::format_defaults::format_pandoc_defaults`], P7 Task 4 Finding
/// 1). Neither is a pandoc CLI flag — both are read from
/// `QUARTO_FILTER_PARAMS` by the vendored layout Lua (`page-width` by
/// `wp.lua`'s `wpPageWidth()`). Q2's crossref/normalization/AST-pipeline
/// features are always active for the Pandoc leg, so `enable-crossref`/
/// `active-filters` stay constants, not derived from render options.
fn insert_active_filters(blob: &mut Map<String, Value>, format: &Format) {
    let defaults = super::format_defaults::format_pandoc_defaults(format.identifier);
    blob.insert("enable-crossref".to_string(), json!(true));
    blob.insert(
        "output-divs".to_string(),
        json!(defaults.output_divs.unwrap_or(true)),
    );
    blob.insert(
        "active-filters".to_string(),
        json!({
            "normalization": true,
            "crossref": true,
            "jats_subarticle": false,
        }),
    );
    if let Some(page_width) = defaults.page_width {
        blob.insert("page-width".to_string(), json!(page_width));
    }
}

/// `quarto-filters: { entryPoints: [] }` — structurally required
/// (`main.lua:810` `inject_user_filters_at_entry_points`,
/// `ast/emulatedfilter.lua:45` indexes `.entryPoints` with no default) even
/// though Q2 runs user filters itself and never populates entry points; see
/// Findings for Gordon, item 2.
fn insert_quarto_filters(blob: &mut Map<String, Value>) {
    blob.insert("quarto-filters".to_string(), json!({ "entryPoints": [] }));
}

/// `crossref-index-file` and `project-output-dir`, present only for a real
/// (non-single-file) project. `init.lua` joins the latter onto
/// `QUARTO_PROJECT_DIR` to get `quarto.project.output_directory`; being
/// absolute, it replaces the project directory in that join.
///
/// Mirrors `filters.ts:663`'s unconditional dereference of
/// `options.project.isSingleFile` — Q2's [`ProjectContext::is_single_file`]
/// already models the same synthetic-project value Q1's TS side requires,
/// so no separate "synthetic project" type is needed.
fn insert_project_keys(blob: &mut Map<String, Value>, project: &ProjectContext) {
    if !project.is_single_file {
        let index_file = project.dir.join(".quarto").join("crossref-index.json");
        blob.insert(
            "crossref-index-file".to_string(),
            json!(index_file.to_string_lossy()),
        );
        blob.insert(
            "project-output-dir".to_string(),
            json!(project.output_dir.to_string_lossy()),
        );
    }
}

/// `language: { ...all resolved terms... }` — structurally required
/// (`layout/manuscript.lua:29-30` indexes `param("language", nil)`
/// unconditionally at construction time). Q2 already vendors the full
/// upstream locale set (`resources/language/_language*.yml`), so
/// [`LanguageTerms`] needs no new data; see Findings for Gordon, item 1.
fn insert_language(blob: &mut Map<String, Value>, language: &LanguageTerms) {
    let mut obj = Map::new();
    for (key, entry) in language.iter() {
        obj.insert(key.to_string(), json!(entry.value));
    }
    blob.insert("language".to_string(), Value::Object(obj));
}

/// Top-level language terms for the vendored Lua's `param(key, default)`.
///
/// Mirrors Quarto 1's `languageFilterParams` (`filters.ts:466-495`, v1.12.3):
/// `toc-title-document`, `code-summary`, and every term whose key starts
/// with `callout-`, `crossref-`, or `environment-` go to the **top level** of
/// the blob (the whole table also stays under `language`). Without them every
/// such lookup returns its English default, so `lang: de` and `language:`
/// overrides never reach the LaTeX `\contentsname` or the callout titles.
///
/// A key already in the blob is skipped, so the ref-type registry's
/// `crossref-<type>-title` and `-prefix` values keep priority; call this
/// after [`super::crossref_params::insert_crossref_title_prefix_family`].
fn insert_language_filter_params(blob: &mut Map<String, Value>, language: &LanguageTerms) {
    for (key, entry) in language.iter() {
        let wanted = key == "toc-title-document"
            || key == "code-summary"
            || key.starts_with("callout-")
            || key.starts_with("crossref-")
            || key.starts_with("environment-");
        if wanted && !blob.contains_key(key) {
            blob.insert(key.to_string(), json!(entry.value));
        }
    }
}

/// `number-sections`, `number-offset`, `number-depth` — required for API
/// completeness (Q1's own `quartoFilterParams` always includes them) but
/// inert under external crossref mode, since the only Lua that reads them
/// beyond the safe `param(key, default)` calls already scattered through
/// the tree (`quarto_crossref_filters`, gated at `main.lua:775`) never runs.
/// See the design doc's number-sections decision (2026-09-18) and the
/// plan's Missing-test pass item 4.
fn insert_numbering_params(blob: &mut Map<String, Value>) {
    blob.insert("number-sections".to_string(), json!(false));
    blob.insert("number-offset".to_string(), json!([] as [i64; 0]));
    blob.insert("number-depth".to_string(), json!(6));
}

/// `crossref-numbering: "external"` — Pandoc-leg profiles only (P6 Task 1).
///
/// P5's wire-format shim already assigns every Route-R node's `.order` from
/// Q2's own `CrossrefIndexTransform` before this render starts. Without this
/// key, Q1's own `quarto_crossref_filters` auto-indexer group
/// (`main.lua:775`'s `assignCrossrefNumbers` predicate, gated by P3's
/// upstream patch) stays active and unconditionally *overwrites* that
/// pre-assigned order — `crossref_theorems()`/`crossref_figures()`/
/// `crossref_callouts()` all call `add_crossref`, which always calls
/// `indexNextOrder` with no idempotency check against an existing value.
/// For a flat single-element fixture the two counters happen to agree (both
/// start from 1 in document order), which is why this went unnoticed until
/// a discriminating fixture was built — but for any real multi-element
/// document, or a `CrossrefResolvedRef` citing a Route-R element's
/// Q2-resolved number, the two can silently disagree (bd-fzqykm0n).
///
/// Every non-Pandoc profile omits the key entirely, deliberately not
/// `"quarto"` — emitting the literal Q1 default would make
/// `param("crossref-numbering", "quarto")`'s own default branch
/// unreachable and untested (P3's companion already logged that trade-off
/// for the value pair this key introduces).
///
/// **Docx/Pptx/Odt/Gfm only — not every `Pandoc(_)` profile.** `main.lua:757-771`'s
/// own fail-fast guard rejects `crossref-numbering: external` combined with
/// a LaTeX/Typst target ("only docx, odt, and pptx are supported"), and for
/// good reason: external mode skips the *entire* `quarto_crossref_filters`
/// group (not just number-assignment), including `resolveRefs` — the code
/// that emits Typst's `#ref(<label>, supplement: [...])`
/// (`crossref/refs.lua:89-91`). Typst (and eventually LaTeX) computes its
/// own crossref numbers natively at compile time; Q2 has no `.order` to
/// protect there, so Q1's own crossref group must run unsuppressed
/// (pandoc-hybrid-typst Phase 1, cross-session finding from the
/// `explore/latex-typst-numbering-influence` investigation). Odt joins at
/// long-tail Phase 2 (wrinkle 6): the vendored `floatreftarget.lua:670`
/// renderer reads pre-assigned `.order` for odt too. The rest of Tier A
/// hits the placeholder float renderer — no `.order` to protect — so the
/// key stays unset for them (see
/// `test_tier_a_placeholder_renderers_omit_crossref_numbering`). Long-tail
/// Phase 3 (Tier B, wrinkle 6 completion): `Gfm` joins — the vendored
/// `floatreftarget.lua:1191` renderer resolves float refs for gfm too.
fn insert_crossref_numbering_mode(blob: &mut Map<String, Value>, format: &Format) {
    if matches!(
        format.identifier,
        FormatIdentifier::Docx
            | FormatIdentifier::Pptx
            | FormatIdentifier::Odt
            | FormatIdentifier::Gfm
        // Long-tail Phase 5 (Tier D): Q1's `createHtmlPresentationFormat`
        // family renders float refs through the vendored filter too.
            | FormatIdentifier::S5
            | FormatIdentifier::Dzslides
            | FormatIdentifier::Slidy
            | FormatIdentifier::Slideous
    ) {
        blob.insert("crossref-numbering".to_string(), json!("external"));
    }
}

static CLI_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Registers the `q2` executable that filters may shell back into, exposed
/// to them as the `quarto-cli-path` param. Only the real CLI binary should
/// call this: in-process callers (tests, library users) must leave it unset,
/// because their `current_exe()` is not a `q2` and would mis-handle the
/// subcommands filters send it. Set-once; later calls are ignored.
pub fn set_cli_path(path: PathBuf) {
    let _ = CLI_PATH.set(path);
}

/// `results-file`, `execution-engine`, `quarto-environment` — top-level
/// literals from the Task 4 worked example. `execution-engine` is a
/// placeholder constant: by the time a document reaches the Pandoc leg, any
/// real computation (`knitr`/`jupyter`) has already executed upstream, and
/// `main.lua:244`'s only consumer (`param("execution-engine") ==
/// "knitr"`) degrades safely to `false` for any other value — so
/// `"markdown"` (Q2's pass-through, non-computational default) is correct
/// for every render this epic's scope covers. `quarto-environment.paths`'s
/// `Rscript` has no Q2 equivalent yet (irrelevant to docx/pptx); both
/// accessors in `init.lua` are called lazily, not at load time, so an empty
/// string is safe. `TinyTexBinDir` comes from [`tinytex_bin_dir`].
fn insert_top_level_literals(
    blob: &mut Map<String, Value>,
    results_file: &std::path::Path,
    typst_binary: Option<&std::path::Path>,
) {
    blob.insert(
        "results-file".to_string(),
        json!(results_file.to_string_lossy()),
    );
    blob.insert("execution-engine".to_string(), json!("markdown"));
    // `quarto.config.cli_path()` in `init.lua`. Filters that shell back into
    // the CLI use it; `normalize/astpipeline.lua` pipes raw HTML tables
    // through `<cli> call inline-css` (the q2 stand-in for Q1's juice step).
    // Absent unless the CLI registered itself (see `set_cli_path`).
    if let Some(cli) = CLI_PATH.get() {
        blob.insert("quarto-cli-path".to_string(), json!(cli.to_string_lossy()));
    }
    blob.insert(
        "quarto-environment".to_string(),
        json!({
            "paths": {
                "Rscript": "",
                "TinyTexBinDir": tinytex_bin_dir(),
                "Typst": typst_binary.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            }
        }),
    );
}

/// The TinyTeX `bin/<arch>` directory for the `TinyTexBinDir` param, or `""`.
///
/// Quarto 1 fills this from `tinyTexBinDir()`; the vendored Lua reads it
/// through `quarto.paths.tinytex_bin_dir()` ("undefined, look in `PATH`"
/// when empty). Cached per process: the param is built on every render of
/// every format, including formats that never compile LaTeX, and
/// `find_tinytex` hits the filesystem. The cache never expires, so a TinyTeX
/// installed while `q2 preview` runs is not seen until it restarts; that is
/// acceptable because only extensions read the param.
fn tinytex_bin_dir() -> &'static str {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        #[cfg(not(target_arch = "wasm32"))]
        {
            tinytex_bin_dir_uncached(&tinytex::Config::from_env())
        }
        #[cfg(target_arch = "wasm32")]
        {
            String::new()
        }
    })
}

/// The uncached lookup behind [`tinytex_bin_dir`]: filesystem only (no
/// `PATH`, no spawned process), empty when no TinyTeX is found. Takes the
/// configuration explicitly so tests can see both states. An invalid
/// `TINYTEX_DIR` is empty too, logged at `debug`: every Pandoc-hybrid render
/// builds this param, HTML included, and must not fail over a TeX setting (a
/// PDF compile reports it).
#[cfg(not(target_arch = "wasm32"))]
fn tinytex_bin_dir_uncached(cfg: &tinytex::Config) -> String {
    tinytex::detect::find_tinytex(cfg)
        .unwrap_or_else(|e| {
            tracing::debug!("no TinyTeX bin directory for extensions: {e}");
            None
        })
        .map(|d| d.bin_dir.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `mediabag-dir` — always present for every Pandoc-hybrid render, mirroring
/// Q1's unconditional `render.ts:119-120` assignment. Read by
/// `modules/mediabag.lua`'s `write_mediabag_entry`, called from
/// `quarto-finalize/mediabag.lua`'s `Image` handler — a filter that runs
/// unconditionally in the finalize chain for *every* format
/// (`main.lua:598`), gated only at the call site to skip Office formats
/// (`isWordProcessorOutput`/`isPowerPointOutput`), which scoop up mediabag
/// files themselves. Before this, `param("mediabag-dir", nil)` returned
/// `nil` for any format, so any render with an image pandoc resolved into
/// its mediabag (a remote-fetched URL, or a `data:` URI) crashed inside
/// `pandoc.path.join{nil, src}` — not typst-specific, confirmed by the
/// unconditional call site above. `_quarto.file.write`'s underlying
/// `write_file` (`pandoc/datadir/init.lua:707-708`) already calls
/// `pandoc.system.make_directory(..., true)` before writing, so the
/// directory does not need to be created ahead of time here — only a
/// non-nil path needs to reach the filter. The directory sits at
/// `<output-dir>/<stem>_files/mediabag`, alongside the render's actual
/// output file, so no separate copy step is needed to get it to its final
/// location.
fn insert_mediabag_dir(blob: &mut Map<String, Value>, mediabag_dir: &std::path::Path) {
    blob.insert(
        "mediabag-dir".to_string(),
        json!(mediabag_dir.to_string_lossy()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use crate::crossref::RefTypeRegistry;
    use crate::language::resolve_language;
    use crate::project::{DocumentInfo, ProjectContext};

    fn fixture_project(is_single_file: bool) -> ProjectContext {
        ProjectContext {
            dir: PathBuf::from("/project"),
            is_single_file,
            files: vec![DocumentInfo::from_path("/project/doc.qmd")],
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        }
    }

    fn fixture_language() -> LanguageTerms {
        resolve_language("en", &[])
    }

    fn fixture_builder<'a>(
        format: &'a Format,
        project: &'a ProjectContext,
        registry: &'a RefTypeRegistry,
        language: &'a LanguageTerms,
    ) -> FilterParamsBuilder<'a> {
        FilterParamsBuilder::new(
            format,
            project,
            Some(registry),
            language,
            PathBuf::from("/tmp/quarto-pandoc-results.json"),
            PathBuf::from("/project/doc_files/mediabag"),
        )
    }

    /// T4.1: the built blob's *key set* (not values — values include
    /// absolute temp paths and the 111-key language bag, which would make a
    /// value snapshot unstable) is snapshotted.
    ///
    /// Revert hunk: removing any one contributor call in `build` (e.g.
    /// `insert_quarto_filters`) changes the sorted key list and this
    /// snapshot goes RED.
    #[test]
    fn test_params_blob_key_set_snapshot() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let builder = fixture_builder(&format, &project, &registry, &language);

        let blob = builder.build();
        let obj = blob.as_object().expect("blob is a JSON object");
        let mut keys: Vec<&str> = obj.keys().map(|k| k.as_str()).collect();
        keys.sort_unstable();

        insta::assert_debug_snapshot!(keys);
    }

    /// T4.2: `crossref-index-file` is absent for a single-file "project"
    /// and present otherwise — both polarities, which is what makes this a
    /// discriminator rather than a presence check.
    ///
    /// Revert hunk: removing the `if !project.is_single_file` guard (always
    /// inserting the key) makes the single-file half RED.
    #[test]
    fn test_single_file_project_omits_crossref_index() {
        let format = Format::docx();
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        let single = fixture_project(true);
        let blob = fixture_builder(&format, &single, &registry, &language).build();
        assert!(
            !blob
                .as_object()
                .unwrap()
                .contains_key("crossref-index-file")
        );

        let multi = fixture_project(false);
        let blob = fixture_builder(&format, &multi, &registry, &language).build();
        assert!(
            blob.as_object()
                .unwrap()
                .contains_key("crossref-index-file")
        );
    }

    /// GH #1696: `init.lua` joins `project-output-dir` onto the project
    /// directory to get `quarto.project.output_directory`.
    #[test]
    fn test_project_output_dir_only_for_a_project() {
        let format = Format::docx();
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        let mut multi = fixture_project(false);
        multi.output_dir = PathBuf::from("/project/_book");
        let blob = fixture_builder(&format, &multi, &registry, &language).build();
        assert_eq!(blob["project-output-dir"], "/project/_book");

        let single = fixture_project(true);
        let blob = fixture_builder(&format, &single, &registry, &language).build();
        assert!(blob.get("project-output-dir").is_none());
    }

    /// T4.3: `quarto-filters.entryPoints` is an empty JSON array
    /// (type-checked, not just non-null).
    ///
    /// Revert hunk: removing `insert_quarto_filters`'s call makes the
    /// `blob["quarto-filters"]` index panic (key absent).
    #[test]
    fn test_quarto_filters_is_an_empty_entrypoints_bag() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        let entry_points = blob["quarto-filters"]["entryPoints"]
            .as_array()
            .expect("entryPoints should be an array");
        assert_eq!(entry_points.len(), 0);
    }

    /// T4.5: the `language` bag has `>= 100` keys (111 today; `>= 100`
    /// avoids reddening on a routine locale addition) and contains two
    /// named keys known to be indexed unconditionally downstream
    /// (`manuscript.lua`, `authors.lua`).
    ///
    /// Revert hunk: removing `insert_language`'s call makes the
    /// `blob["language"]` index panic (key absent).
    #[test]
    fn test_language_bag_is_complete() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        let lang_obj = blob["language"].as_object().expect("language is an object");
        assert!(
            lang_obj.len() >= 100,
            "expected >= 100 language keys, got {}",
            lang_obj.len()
        );
        assert!(lang_obj.contains_key("source-notebooks-prefix"));
        assert!(lang_obj.contains_key("title-block-author-single"));
    }

    /// Plan 6.1: Quarto 1's `languageFilterParams` puts the localized
    /// `toc-title-document`, `code-summary`, and every `callout-*`,
    /// `crossref-*`, and `environment-*` term at the **top level** of the
    /// blob, where the vendored Lua's `param("<key>", default)` reads them.
    /// A `language:` override must reach those keys.
    ///
    /// Revert hunk: removing the `insert_language_filter_params` call makes
    /// every assertion RED (the keys are only under `language`).
    #[test]
    fn test_language_terms_are_top_level_filter_params() {
        use crate::language::{StructuredTermLayer, TermEntry};
        use quarto_source_map::SourceInfo;

        let mut layer = StructuredTermLayer::default();
        layer.terms.insert(
            "callout-tip-title".to_string(),
            TermEntry {
                value: "Custom tip".to_string(),
                source: SourceInfo::for_test(),
            },
        );
        let language = resolve_language("de", &[layer]);
        let format = Format::pdf();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        assert_eq!(blob["toc-title-document"], "Inhaltsverzeichnis");
        assert_eq!(blob["callout-tip-title"], "Custom tip");
        assert!(blob["environment-proof-title"].is_string());
        assert!(blob["code-summary"].is_string());
    }

    /// Plan 6.1 negative control: the ref-type registry keeps priority, so
    /// the `crossref-<type>-title` and `-prefix` values are exactly what
    /// `insert_crossref_title_prefix_family` writes on its own.
    #[test]
    fn test_registry_family_keeps_priority_over_language_terms() {
        let language = fixture_language();
        let format = Format::pdf();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        let mut expected = Map::new();
        super::super::crossref_params::insert_crossref_title_prefix_family(
            &mut expected,
            &registry,
            &language,
        );
        assert!(!expected.is_empty());
        for (key, value) in &expected {
            assert_eq!(&blob[key.as_str()], value, "{key} changed");
        }
    }

    /// T4.8: keys deferred to P7 or later are not stubbed out early.
    ///
    /// Revert hunk: adding a stub contributor call for any of these keys
    /// (e.g. `ipynb-title-block-template`) makes this RED.
    #[test]
    fn test_deferred_keys_are_not_stubbed() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();
        let obj = blob.as_object().unwrap();

        for key in [
            "ipynb-title-block-template",
            "jats-subarticle-id",
            "notebook-context",
            "cites-index-file",
            "quarto-custom-format",
            "reference-location",
        ] {
            assert!(!obj.contains_key(key), "unexpected key {key} in blob");
        }
    }

    /// T4.9: the inert numbering params are present for API completeness
    /// (design decision 2026-09-18) even though nothing currently reads
    /// them under external crossref mode.
    ///
    /// Revert hunk: removing `insert_numbering_params`'s call makes
    /// `blob["number-depth"]` index panic (key absent).
    #[test]
    fn test_inert_numbering_params_are_still_emitted() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();
        let obj = blob.as_object().unwrap();

        assert!(obj.contains_key("number-sections"));
        assert!(obj.contains_key("number-offset"));
        assert!(obj.contains_key("number-depth"));
    }

    /// T4.10: a registered contributor's keys reach the built blob, and can
    /// override a core key — matching Q1's spread order (`filters.ts:186`).
    ///
    /// Revert hunk: removing the contributor loop in `build` makes the
    /// presence assertion RED; moving the loop *before* the core inserts
    /// makes the override assertion RED.
    #[test]
    fn test_format_contributor_extension_point() {
        struct Probe;
        impl FilterParamsContributor for Probe {
            fn contribute(&self, blob: &mut Map<String, Value>) {
                blob.insert("t4-probe".to_string(), json!(1));
                blob.insert("execution-engine".to_string(), json!("overridden"));
            }
        }

        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = FilterParamsBuilder::new(
            &format,
            &project,
            Some(&registry),
            &language,
            PathBuf::from("/tmp/quarto-pandoc-results.json"),
            PathBuf::from("/project/doc_files/mediabag"),
        )
        .with_contributor(Box::new(Probe))
        .build();

        assert_eq!(blob["t4-probe"], json!(1));
        assert_eq!(blob["execution-engine"], json!("overridden"));
    }

    /// P6 T1.1: `crossref-numbering: "external"` is present for a docx
    /// profile, suppressing Q1's own crossref auto-indexer (`main.lua:775`'s
    /// `assignCrossrefNumbers` predicate, P3) so it never clobbers the
    /// wire-format shim's pre-assigned `.order` (bd-fzqykm0n).
    ///
    /// Revert hunk: removing the `crossref-numbering` insertion under the
    /// `Docx | Pptx` arm makes this RED (key absent).
    #[test]
    fn test_pandoc_profile_sets_external_crossref_numbering() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        assert_eq!(blob["crossref-numbering"], json!("external"));
    }

    /// P6 T1.2: non-Pandoc profiles (native HTML render/preview) never see
    /// the key at all — not `"quarto"` — so Q1's own
    /// `param("crossref-numbering", "quarto")` default stays the reachable,
    /// tested code path. This builder is only ever wired into the Pandoc
    /// leg in production (`PandocWriteStage`), so this row exercises the
    /// function directly with a non-Pandoc `Format` to prove the gate, not
    /// just the insert.
    ///
    /// Revert hunk: hoisting the insertion out of the `Docx | Pptx`-only
    /// gate (making it unconditional) makes this RED.
    #[test]
    fn test_non_pandoc_profile_omits_crossref_numbering() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        for target_format in ["html", "q2-preview"] {
            let format = Format::resolve(target_format, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("failed to build Format for {target_format}: {e}"));
            let blob = fixture_builder(&format, &project, &registry, &language).build();
            assert!(
                !blob.as_object().unwrap().contains_key("crossref-numbering"),
                "expected no crossref-numbering key for {target_format}, got {blob}"
            );
        }
    }

    /// pandoc-hybrid-typst Phase 1: a Typst `Format` must **not** get
    /// `crossref-numbering: "external"`. Typst has no Route-R pre-assigned
    /// `.order` to protect — it uses Route N, and the whole point of
    /// external numbering (suppressing Q1's own `quarto_crossref_filters`
    /// auto-indexer group) is backwards for typst, which *needs* that group
    /// to run: `crossref/refs.lua`'s `#ref(<label>, supplement: ...)`
    /// emission (Q1's actual typst crossref mechanism, confirmed against
    /// `filters/main.lua:757-771`'s own fail-fast guard, which rejects
    /// `crossref-numbering: external` combined with a Typst/LaTeX target
    /// outright — "only docx, odt, and pptx are supported"). Before this
    /// fix, `insert_crossref_numbering_mode` set the key for *any*
    /// `PipelineProfile::Pandoc(_)`, which made every Typst render hit that
    /// fail-fast guard unconditionally (crossref-less documents included,
    /// since `enable-crossref`'s structural-literal default is `true`).
    ///
    /// Revert hunk: widening the identifier match back to "every
    /// `Pandoc(_)` profile" makes this RED.
    #[test]
    fn test_typst_profile_omits_crossref_numbering() {
        let format = Format::resolve("typst", &crate::early::EarlySettings::default()).unwrap();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        assert!(
            !blob.as_object().unwrap().contains_key("crossref-numbering"),
            "typst must not get crossref-numbering: external, got {blob}"
        );
    }

    /// Plan 3.2: the `latex` leg is Route N like typst and epub. Q1's own crossref filters number
    /// the floats (the vendored `main.lua` rejects `crossref-numbering: external` for a LaTeX
    /// target), so the blob carries no `crossref-numbering` key, and
    /// `format-identifier.base-format` is the canonical name `latex`.
    #[test]
    fn test_latex_profile_omits_crossref_numbering() {
        let format = Format::resolve("latex", &crate::early::EarlySettings::default()).unwrap();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();
        assert!(
            !blob.as_object().unwrap().contains_key("crossref-numbering"),
            "latex must not get crossref-numbering: external, got {blob}"
        );
        assert_eq!(
            blob["format-identifier"]["base-format"],
            serde_json::json!("latex")
        );
    }

    /// Phase 1 (long-tail formats) wrinkle 2 regression:
    /// `format-identifier.base-format` is the identifier's canonical name,
    /// **not** the output extension. Typst's extension is `pdf` — sending
    /// `"pdf"` made the vendored `_format.lua`'s base-format checks
    /// misclassify every typst render (the latent bug this fixes). An
    /// extension-style format (`acm-docx`) still canonicalizes to its base.
    #[test]
    fn test_format_identifier_base_format_is_canonical_name() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        for (fmt, expected) in [
            ("typst", "typst"),
            ("docx", "docx"),
            ("pptx", "pptx"),
            ("acm-docx", "docx"),
            ("gfm", "gfm"),
        ] {
            let format = Format::resolve(fmt, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("failed to build Format for {fmt}: {e}"));
            let blob = fixture_builder(&format, &project, &registry, &language).build();
            assert_eq!(
                blob["format-identifier"]["base-format"],
                json!(expected),
                "base-format for {fmt} must be the canonical name {expected}"
            );
        }
    }

    /// T4.11: `results-file` is an absolute path and `quarto-environment`
    /// carries the three expected `paths` keys.
    ///
    /// Revert hunk: removing `insert_top_level_literals`'s call makes the
    /// `blob["results-file"]` index panic (key absent).
    #[test]
    fn test_top_level_literals() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        let results_file = blob["results-file"].as_str().unwrap();
        assert!(std::path::Path::new(results_file).is_absolute());

        let paths = blob["quarto-environment"]["paths"]
            .as_object()
            .expect("quarto-environment.paths should be an object");
        assert!(paths.contains_key("Rscript"));
        assert!(paths.contains_key("TinyTexBinDir"));
        assert!(paths.contains_key("Typst"));
    }

    /// A fake TinyTeX tree `<root>/bin/<arch>/tlmgr`; returns the bin dir.
    #[cfg(not(target_arch = "wasm32"))]
    fn fake_tinytex(root: &Path) -> PathBuf {
        let bin = root.join("bin").join("fake-arch");
        std::fs::create_dir_all(&bin).unwrap();
        let tlmgr = bin.join(if cfg!(windows) { "tlmgr.bat" } else { "tlmgr" });
        std::fs::write(&tlmgr, "").unwrap();
        make_executable(&tlmgr);
        bin
    }

    #[cfg(all(not(target_arch = "wasm32"), unix))]
    fn make_executable(p: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(all(not(target_arch = "wasm32"), not(unix)))]
    fn make_executable(_p: &Path) {}

    #[cfg(not(target_arch = "wasm32"))]
    fn config_with_install_dir(dir: &Path) -> tinytex::Config {
        let mut cfg = tinytex::Config::default();
        cfg.install_dir = Some(dir.to_path_buf());
        cfg
    }

    /// The lookup fills the value when a TinyTeX tree exists.
    ///
    /// Revert hunk: returning `String::new()` unconditionally fails this.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn test_tinytex_bin_dir_uncached_found() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = fake_tinytex(tmp.path());
        let got = tinytex_bin_dir_uncached(&config_with_install_dir(tmp.path()));
        assert_eq!(Path::new(&got), bin);
    }

    /// The lookup is empty when the install directory holds no TinyTeX.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn test_tinytex_bin_dir_uncached_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            tinytex_bin_dir_uncached(&config_with_install_dir(tmp.path())),
            ""
        );
    }

    /// The cached accessor answers the same twice (a process sees one state).
    #[test]
    fn test_tinytex_bin_dir_cached_is_stable() {
        assert_eq!(tinytex_bin_dir(), tinytex_bin_dir());
    }

    /// The blob's nested `TinyTexBinDir` carries the accessor's value, not a
    /// constant (the key-presence guard above cannot tell the difference).
    #[test]
    fn test_blob_tinytex_bin_dir_value() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();
        assert_eq!(
            blob["quarto-environment"]["paths"]["TinyTexBinDir"],
            json!(tinytex_bin_dir())
        );
    }

    /// `quarto-cli-path` is emitted only once the CLI registers itself, so
    /// in-process callers never point filters at a non-`q2` executable.
    ///
    /// Revert hunk: emitting it unconditionally (e.g. from `current_exe()`)
    /// makes the first assertion fail; dropping the `set_cli_path` plumbing
    /// makes the second one fail. This is the only test that calls
    /// `set_cli_path` (set-once per process), so the "absent" check runs
    /// first in the same test.
    #[test]
    fn test_cli_path_only_present_once_registered() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        let blob = fixture_builder(&format, &project, &registry, &language).build();
        assert!(blob.get("quarto-cli-path").is_none());

        set_cli_path(PathBuf::from("/opt/q2/bin/q2"));
        let blob = fixture_builder(&format, &project, &registry, &language).build();
        assert_eq!(blob["quarto-cli-path"], "/opt/q2/bin/q2");
    }

    /// `mediabag-dir` is present for every format, docx included — the
    /// gate against Office formats lives in the Lua call site
    /// (`quarto-finalize/mediabag.lua`'s `Image` handler), not in whether
    /// the param is emitted. Before this, no format ever emitted the key,
    /// so `modules/mediabag.lua`'s `write_mediabag_entry` crashed on
    /// `pandoc.path.join{nil, src}` the first time any non-Office render
    /// resolved an image into pandoc's mediabag.
    ///
    /// Revert hunk: removing `insert_mediabag_dir`'s call in `build` makes
    /// the `blob["mediabag-dir"]` index panic (key absent).
    #[test]
    fn test_mediabag_dir_present_for_every_format() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        for target_format in ["docx", "pptx", "typst", "odt"] {
            let format = Format::resolve(target_format, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("failed to build Format for {target_format}: {e}"));
            let blob = fixture_builder(&format, &project, &registry, &language).build();
            let mediabag_dir = blob["mediabag-dir"].as_str().unwrap_or_else(|| {
                panic!("mediabag-dir missing or not a string for {target_format}")
            });
            assert!(
                mediabag_dir.ends_with("doc_files/mediabag")
                    || mediabag_dir.ends_with("doc_files\\mediabag"),
                "expected mediabag-dir to point at a <stem>_files/mediabag directory, got {mediabag_dir}"
            );
        }
    }

    /// P7 T4.1: `output-divs`/`page-width` are per-format
    /// (`format_defaults::format_pandoc_defaults`), not the flat constant
    /// they used to be.
    #[test]
    fn test_output_divs_and_page_width_are_per_format() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        let docx = Format::docx();
        let blob = fixture_builder(&docx, &project, &registry, &language).build();
        assert_eq!(blob["output-divs"], json!(true));
        assert_eq!(blob["page-width"], json!(6.5));

        let pptx =
            Format::resolve("pptx", &crate::early::EarlySettings::default()).expect("pptx format");
        let blob = fixture_builder(&pptx, &project, &registry, &language).build();
        assert_eq!(blob["output-divs"], json!(false));
        assert!(
            blob.as_object().unwrap().get("page-width").is_none(),
            "pptx has no page-width entry in Task 4's table"
        );
    }

    /// book-projects P2: `single-file-book` gates `book-cleanup.lua`'s part
    /// handling, `book-numbering.lua`'s counter-reset generation, and
    /// `book-links.lua` — set only via `BookSingleFileContributor`, never a
    /// core key (a non-book render must never see it at all).
    #[test]
    fn test_book_single_file_contributor_sets_flag() {
        let mut blob = Map::new();
        BookSingleFileContributor.contribute(&mut blob);
        assert_eq!(blob["single-file-book"], json!(true));
    }

    /// The flip side: without the contributor registered, no render (book
    /// or otherwise) sees the key at all.
    #[test]
    fn test_single_file_book_key_absent_without_contributor() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();
        assert!(
            !blob.as_object().unwrap().contains_key("single-file-book"),
            "single-file-book must only appear when BookSingleFileContributor is registered"
        );
    }

    /// book-projects P2b: `QuartoFilterEntryPointsContributor` overrides
    /// the core builder's empty `quarto-filters.entryPoints` default with
    /// exactly the entries it was given — no reclassification, no
    /// dropped/reordered filters — mirroring `at`/`path`/`type` field
    /// names `emulatedfilter.lua`'s `inject_user_filters_at_entry_points`
    /// reads.
    ///
    /// Revert hunk: removing the contributor's `blob.insert` call leaves
    /// the core's empty default in place, making the length assertion RED.
    #[test]
    fn test_quarto_filter_entry_points_contributor_overrides_empty_default() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language)
            .with_contributor(Box::new(QuartoFilterEntryPointsContributor {
                entry_points: vec![
                    EntryPointFilter {
                        at: "post-quarto",
                        path: PathBuf::from("/ext/orange-book.lua"),
                        filter_type: "lua",
                    },
                    EntryPointFilter {
                        at: "pre-render",
                        path: PathBuf::from("/ext/other.lua"),
                        filter_type: "lua",
                    },
                ],
            }))
            .build();

        let entry_points = blob["quarto-filters"]["entryPoints"]
            .as_array()
            .expect("entryPoints should be an array");
        assert_eq!(entry_points.len(), 2);
        assert_eq!(entry_points[0]["at"], json!("post-quarto"));
        assert_eq!(entry_points[0]["path"], json!("/ext/orange-book.lua"));
        assert_eq!(entry_points[0]["type"], json!("lua"));
        assert_eq!(entry_points[1]["at"], json!("pre-render"));
        assert_eq!(entry_points[1]["path"], json!("/ext/other.lua"));
    }

    /// The flip side: without the contributor registered, every render
    /// keeps seeing the empty default T4.3 already covers — this test
    /// exists so the pairing (present ⇄ absent) is explicit at the same
    /// call site as the contributor itself.
    #[test]
    fn test_quarto_filter_entry_points_empty_without_contributor() {
        let format = Format::docx();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();
        let entry_points = blob["quarto-filters"]["entryPoints"]
            .as_array()
            .expect("entryPoints should be an array");
        assert!(entry_points.is_empty());
    }

    /// P7 T4.8: all 5 docx callout-icon params are present and each points
    /// at an existing file under `resources/formats/docx/`. The failure
    /// this guards is silent: `docxCalloutImage` returns `nil` when unset,
    /// the render still succeeds, and callouts simply have no icons.
    #[test]
    fn test_docx_callout_icons_present() {
        let resources_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
        let contributor = DocxCalloutIconsContributor {
            share_dir: resources_dir,
        };
        let mut blob = Map::new();
        contributor.contribute(&mut blob);

        for name in DOCX_CALLOUT_ICON_NAMES {
            let key = format!("icon-{name}");
            let path_str = blob
                .get(&key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .as_str()
                .unwrap_or_else(|| panic!("{key} is not a string"));
            assert!(
                Path::new(path_str).is_file(),
                "{key} names a file that does not exist: {path_str}"
            );
        }
    }

    // === long-tail Phase 2: Tier A bulk tail ===

    /// Deferred from Phase 1 wrinkle 6: odt joins docx/pptx in getting
    /// `crossref-numbering: "external"` — the vendored
    /// `floatreftarget.lua:670` renderer reads pre-assigned `.order` for
    /// odt too, so Q1's own auto-indexer must be suppressed exactly as for
    /// docx. This is the test whose insertion arm ships with the `Odt`
    /// variant, per the plan's test-order rule.
    ///
    /// Revert hunk: dropping `Odt` from the
    /// `Docx | Pptx | Odt` gate in `insert_crossref_numbering_mode` makes
    /// this RED.
    #[test]
    fn test_odt_profile_sets_external_crossref_numbering() {
        let format = Format::resolve("odt", &crate::early::EarlySettings::default()).unwrap();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        assert_eq!(
            blob["crossref-numbering"],
            json!("external"),
            "odt must suppress Q1's auto-indexer via crossref-numbering: external"
        );
    }

    /// The rest of Tier A must **not** get the key: rtf/fb2/plain/docbook
    /// all hit the placeholder float renderer (no pre-assigned `.order` to
    /// protect), and adding the key for them would trip
    /// `main.lua`'s fail-fast guard semantics for formats Q1 does not
    /// support under external numbering. Asserted here so a future
    /// "helpfully generalize the gate" edit goes red instead of silently
    /// mis-suppressing Q1's crossref indexer for 20+ formats.
    #[test]
    fn test_tier_a_placeholder_renderers_omit_crossref_numbering() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        for target_format in ["rtf", "fb2", "plain", "docbook"] {
            let format = Format::resolve(target_format, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("failed to build Format for {target_format}: {e}"));
            let blob = fixture_builder(&format, &project, &registry, &language).build();
            assert!(
                !blob.as_object().unwrap().contains_key("crossref-numbering"),
                "expected no crossref-numbering key for {target_format}, got {blob}"
            );
        }
    }

    /// The wordprocessor page-width flows through the blob (odt), while a
    /// plaintext sibling sharing the `xml` extension (docbook) gets no
    /// page-width entry — the blob-level half of
    /// `format_defaults::tests::test_docbook_and_opendocument_share_extension_not_defaults`.
    #[test]
    fn test_odt_blob_has_page_width_docbook_does_not() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        let odt = Format::resolve("odt", &crate::early::EarlySettings::default()).unwrap();
        let blob = fixture_builder(&odt, &project, &registry, &language).build();
        assert_eq!(blob["page-width"], json!(6.5));

        let docbook = Format::resolve("docbook", &crate::early::EarlySettings::default()).unwrap();
        let blob = fixture_builder(&docbook, &project, &registry, &language).build();
        assert!(
            blob.as_object().unwrap().get("page-width").is_none(),
            "docbook (plaintext family) must have no page-width entry"
        );
    }

    // === long-tail Phase 3: Tier B markdown family ===

    /// The plan's Phase 3 test spec, blob half: `output-divs` is `false` in
    /// the params blob for every Tier B flavor except bare `markdown`
    /// (Q1 parity — `markdownFormat(displayName)` sets
    /// `render: {output-divs: false}` on eight of the nine
    /// `isMarkdownOutput` flavors; `pandocMarkdownFormat()` for bare
    /// markdown leaves it, so the builder default `true` stays). Executed
    /// cells must arrive as plain paragraphs in markdown-family output, not
    /// wrapped in a `::: cell` Div no markdown writer can express.
    ///
    /// Revert hunk: deleting the markdown-family rows from
    /// `format_pandoc_defaults` makes every non-markdown assertion here RED.
    #[test]
    fn test_tier_b_output_divs_per_format() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        let markdown =
            Format::resolve("markdown", &crate::early::EarlySettings::default()).unwrap();
        let blob = fixture_builder(&markdown, &project, &registry, &language).build();
        assert_eq!(
            blob["output-divs"],
            json!(true),
            "bare markdown keeps Q1's pandocMarkdownFormat output-divs default"
        );

        for target_format in [
            "markdown_strict",
            "markdown_phpextra",
            "markdown_github",
            "markdown_mmd",
            "markua",
            "commonmark_x",
            "gfm",
            "commonmark",
        ] {
            let format = Format::resolve(target_format, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("failed to build Format for {target_format}: {e}"));
            let blob = fixture_builder(&format, &project, &registry, &language).build();
            assert_eq!(
                blob["output-divs"],
                json!(false),
                "output-divs must be false for {target_format} (Q1 markdownFormat override)"
            );
        }
    }

    /// Wrinkle 6 completion: gfm joins docx/pptx/odt in getting
    /// `crossref-numbering: "external"` — the vendored
    /// `floatreftarget.lua:1191` renderer resolves float refs for gfm too,
    /// so Q1's auto-indexer must be suppressed the same way.
    ///
    /// Revert hunk: dropping `Gfm` from `insert_crossref_numbering_mode`'s
    /// gate makes this RED.
    #[test]
    fn test_gfm_sets_external_crossref_numbering() {
        let format = Format::resolve("gfm", &crate::early::EarlySettings::default()).unwrap();
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();
        let blob = fixture_builder(&format, &project, &registry, &language).build();

        assert_eq!(
            blob["crossref-numbering"],
            json!("external"),
            "gfm must suppress Q1's auto-indexer via crossref-numbering: external"
        );
    }

    /// Long-tail Phase 5: the Tier D JS slide formats join
    /// gfm/docx/pptx/odt in getting `crossref-numbering: "external"` —
    /// Q1's `createHtmlPresentationFormat` family renders float refs via
    /// the vendored filter, so the auto-indexer must be suppressed the
    /// same way.
    ///
    /// Revert hunk: dropping the Tier D arm from
    /// `insert_crossref_numbering_mode` makes this RED.
    #[test]
    fn test_tier_d_sets_external_crossref_numbering() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        for target_format in ["s5", "dzslides", "slidy", "slideous"] {
            let format = Format::resolve(target_format, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("failed to build Format for {target_format}: {e}"));
            let blob = fixture_builder(&format, &project, &registry, &language).build();
            assert_eq!(
                blob["crossref-numbering"],
                json!("external"),
                "{target_format} must suppress Q1's auto-indexer via crossref-numbering: external"
            );
        }
    }

    /// The other markdown flavors hit the placeholder float renderer (no
    /// pre-assigned `.order` to protect), so the key stays unset — same
    /// polarity guard as `test_tier_a_placeholder_renderers_omit_crossref_numbering`.
    /// (The vendored `main.lua:757-771` fail-fast guard only rejects
    /// LaTeX/Typst targets, so omitting the key here is a semantics choice,
    /// not a guard accommodation.)
    ///
    /// Revert hunk: generalizing the gate to "every markdown flavor" makes
    /// this RED.
    #[test]
    fn test_markdown_commonmark_omit_crossref_numbering() {
        let project = fixture_project(true);
        let registry = RefTypeRegistry::builtin();
        let language = fixture_language();

        for target_format in ["markdown", "commonmark"] {
            let format = Format::resolve(target_format, &crate::early::EarlySettings::default())
                .unwrap_or_else(|e| panic!("failed to build Format for {target_format}: {e}"));
            let blob = fixture_builder(&format, &project, &registry, &language).build();
            assert!(
                !blob.as_object().unwrap().contains_key("crossref-numbering"),
                "expected no crossref-numbering key for {target_format}, got {blob}"
            );
        }
    }
}
