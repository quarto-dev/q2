/*
 * stage/stages/compile_theme_css.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Compile theme CSS and store as pipeline artifact.
 */

//! Compile theme CSS from merged metadata.
//!
//! This stage reads the format-flattened metadata (produced by
//! [`MetadataMergeStage`]), extracts the theme configuration, compiles
//! SCSS to CSS, and stores the result as a Project-scoped artifact
//! keyed `css:theme:<fingerprint>` (Phase 5). The fingerprint is
//! derived from the *output* CSS bytes so two compilations producing
//! identical output share an artifact (deduplication across pages
//! that use the same theme), while different output produces
//! different keys (multi-theme websites coexist).
//!
//! Behavior by theme value (mirrors Quarto 1):
//!
//! - Theme **absent**: compile the default Bootstrap + Quarto customization
//!   layer. Produces a fully functional Bootstrap stylesheet ready for
//!   navbar / footer / TOC rendering.
//! - `theme: none`: ship the static lightweight `DEFAULT_CSS` without any
//!   Bootstrap. Opt-out for users who want minimal output.
//! - `theme: cosmo` (or any other name/array): compile the named theme(s)
//!   layered on top of Bootstrap + Quarto.
//!
//! Compilation results are cached via the `SystemRuntime` cache interface
//! to avoid expensive recompilation.

use std::path::PathBuf;

use async_trait::async_trait;
use quarto_config::resolve_website_value;
use quarto_pandoc_types::ConfigValue;
use quarto_sass::{CSS_BUILD_ID, SassLayer, ThemeConfig, ThemeContext, compile_default_css};
use quarto_system_runtime::{
    PathKind, SASS_CACHE_BUDGET_BYTES, SystemRuntime, cache_get_lru, cache_set_lru,
    ensure_namespace_version,
};

use crate::artifact::{Artifact, ArtifactScope};
use crate::project::ProjectKind;
use crate::resources::DEFAULT_CSS;
use crate::stage::{
    EventLevel, PipelineData, PipelineDataKind, PipelineError, PipelineStage, StageContext,
};
use crate::trace_event;

/// Build a SCSS layer of `$variable: value;` assignments derived from
/// per-document / project metadata.
///
/// The returned layer slots into `assemble_with_user_layers` as the
/// **last** user layer, which `merge_layers()` then promotes to the
/// front of the merged-defaults section. That places its assignments
/// before the framework's `$variable: ... !default;` declarations, so
/// they win the `!default` race without needing `!default` themselves.
///
/// **Currently emits:**
///
/// - `$sidebar-border` for the website's first sidebar. Mirrors Q1's
///   `format-html-scss.ts` — defaults to `(style == "docked")`. Phase
///   3 of the bd-k8y0 plan adds an explicit `sidebar.border:` YAML
///   knob and threads it through here.
///
/// - `$sidebar-bg-as-page: true` for a floating sidebar, and for any
///   sidebar beside a navbar, unless `sidebar.background:` is
///   set. Same Q1 source; `sidebar.background:` itself is not threaded
///   here yet.
///
/// Multi-sidebar projects pick the **first** sidebar's setting, matching
/// Q1's per-format behavior. A future pass that wants per-sidebar
/// borders would need a different mechanism (the `$sidebar-border` rule
/// is global by selector).
///
/// Returns an empty layer when no relevant metadata is present.
pub fn derive_doc_scss_layer(meta: &ConfigValue) -> SassLayer {
    use quarto_navigation::{Sidebar, SidebarStyle};

    let mut defaults = String::new();

    if let Some(sidebar_cv) = resolve_website_value(meta, "sidebar") {
        let sidebars = Sidebar::parse_list_from_config(&sidebar_cv);
        if let Some(first) = sidebars.first() {
            // Q1 parity: explicit `sidebar.border:` wins; absent → default
            // to `(style == Docked)`. See `format-html-scss.ts:631-642`.
            let border = first
                .border
                .unwrap_or(matches!(first.style, SidebarStyle::Docked));
            defaults.push_str(&format!("$sidebar-border: {};\n", border));

            // Q1 parity (`format-html-scss.ts`, same block): with no
            // explicit `sidebar.background:`, a floating sidebar, and any
            // sidebar on a site with a navbar, takes the page background.
            // Only a docked sidebar with no navbar keeps the framework
            // default (`$light`, the grey panel). Emitted as a flag: this
            // layer is merged ahead of the theme, where `$body-bg` is not
            // known yet, so `_bootstrap-variables.scss` resolves the
            // colour. A theme that sets `$sidebar-bg` itself still wins.
            let has_navbar = resolve_website_value(meta, "navbar").is_some();
            if first.background.is_none()
                && (matches!(first.style, SidebarStyle::Floating) || has_navbar)
            {
                defaults.push_str("$sidebar-bg-as-page: true;\n");
            }
        }
    }

    // Q1's `code-block-bg` / `code-block-color` metadata keys
    // (`pandocVariablesToThemeDefaults`). Emitted unconditionally
    // (no `!default`): doc vars land at the top of the merged
    // defaults band, so this is what lets one YAML line beat a
    // highlight palette's `$code-block-bg: … !default` under the
    // palette-wins policy (bd-hl-theme-translator-2mdgh4k6).
    // `code-block-bg` also accepts booleans (`false` disables the
    // background, `true` restores the theme-derived default).
    for (key, var, allow_bool) in [
        ("code-block-bg", "code-block-bg", true),
        ("code-block-color", "code-block-color", false),
    ] {
        let Some(value) = meta.get(key) else {
            continue;
        };
        if allow_bool && let Some(b) = value.as_bool() {
            defaults.push_str(&format!("${var}: {b};\n"));
            continue;
        }
        if let Some(text) = value.as_plain_text()
            && quarto_sass::highlight_theme::is_safe_css_value(&text)
        {
            defaults.push_str(&format!("${var}: {text};\n"));
        }
    }

    SassLayer {
        defaults,
        ..Default::default()
    }
}

/// The one rule from Q1's `resources/projects/book/book.scss`, shipped by
/// `bookScssBundle()` (book.ts) as an extra sass layer on every
/// Bootstrap-based HTML page of a book project: it colors the decorated
/// sidebar chapter numbers in the body color. The literal is embedded here
/// rather than referenced from `external-sources/` (repo policy). Content
/// changes stay cache-safe because non-empty `doc_vars.rules` is hashed
/// into the compile's cache key (see `cache_key`).
const BOOK_SCSS_RULES: &str = "\
.sidebar-item .chapter-number {
  color: $body-color;
}
";

/// Name of the cache namespace used for compiled SCSS CSS output.
const SASS_CACHE_NAMESPACE: &str = "sass";

/// Perf gauge for the SCSS compile path (bd-fq44dlnm). Counted
/// unconditionally (atomic increments are cheap), printed only under
/// `QUARTO_PERF_STATS=1` by [`print_sass_stats_if_enabled`]. Atomics
/// because Pass 2 runs this stage from rayon workers concurrently.
///
/// - `hits`: variant served from the runtime `sass` cache.
/// - `compiles`: variant that went through grass (cache miss, or
///   caching disabled for this document).
/// - `uncached`: variants compiled with `cache_ok == false` (subset of
///   `compiles`); a nonzero value with a themed project means the
///   cache is not even being consulted.
/// - `stale`: the key matched an entry but its import manifest did not
///   (an `@import`ed partial changed — bd-m3hga05o); subset of
///   `compiles`. Distinguishes "the theme file changed" (a key miss)
///   from "a file it imports changed".
mod sass_perf {
    use std::sync::atomic::AtomicUsize;
    pub static HITS: AtomicUsize = AtomicUsize::new(0);
    pub static COMPILES: AtomicUsize = AtomicUsize::new(0);
    pub static UNCACHED: AtomicUsize = AtomicUsize::new(0);
    pub static STALE: AtomicUsize = AtomicUsize::new(0);
}

/// A snapshot of the [`sass_perf`] counters (process-wide, monotonic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SassPerfCounters {
    pub hits: usize,
    pub compiles: usize,
    pub uncached: usize,
    pub stale: usize,
}

/// Read the [`sass_perf`] counters. Tests use this to assert *why* a
/// variant compiled (key miss vs. stale manifest); `q2 render` prints
/// the same numbers via [`print_sass_stats_if_enabled`].
pub fn sass_perf_counters() -> SassPerfCounters {
    use std::sync::atomic::Ordering::Relaxed;
    SassPerfCounters {
        hits: sass_perf::HITS.load(Relaxed),
        compiles: sass_perf::COMPILES.load(Relaxed),
        uncached: sass_perf::UNCACHED.load(Relaxed),
        stale: sass_perf::STALE.load(Relaxed),
    }
}

/// Print `perf.sass hits=N compiles=N uncached=N stale=N` to stderr
/// when `QUARTO_PERF_STATS=1`. Call once at the end of a top-level
/// command (`q2 render`), like the other `perf.*` gauges. With a
/// project-wide theme, a healthy render shows `compiles` in the low
/// single digits (one per variant) and `hits` ≈ 2 × documents;
/// `compiles` tracking the document count means the cache key is
/// varying per document (the 2026-09-13 Connect-docs profile: 78 % of
/// serial render time).
pub fn print_sass_stats_if_enabled() {
    if !std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        return;
    }
    let c = sass_perf_counters();
    eprintln!(
        "perf.sass hits={} compiles={} uncached={} stale={}",
        c.hits, c.compiles, c.uncached, c.stale,
    );
}

/// Fixed cache key for the default (no-theme) compiled CSS. The
/// minified flag distinguishes minified from expanded output; the
/// generational purge ([`ensure_sass_cache_ready`]) keyed on
/// [`CSS_BUILD_ID`] handles all other invalidation cases
/// automatically. No manual `_vN` suffix needed — the build ID
/// changes whenever any SCSS resource OR any Rust source in
/// `crates/quarto-sass/src/` changes.
const DEFAULT_CACHE_KEY_MINIFIED: &str = "default_minified";
const DEFAULT_CACHE_KEY_EXPANDED: &str = "default_expanded";

fn default_cache_key(minified: bool) -> &'static str {
    if minified {
        DEFAULT_CACHE_KEY_MINIFIED
    } else {
        DEFAULT_CACHE_KEY_EXPANDED
    }
}

/// Format tag of the values stored in the `sass` namespace. Bumped when
/// the envelope layout changes so the generational purge clears the
/// old entries in one go rather than each reading as a miss.
const SASS_CACHE_FORMAT: &str = "env1";

/// The version sentinel the `sass` namespace is stamped with:
/// [`CSS_BUILD_ID`] (any SCSS resource or `quarto-sass` source change)
/// plus the value format tag (any envelope change).
pub fn sass_cache_version() -> Vec<u8> {
    format!("{CSS_BUILD_ID}:{SASS_CACHE_FORMAT}").into_bytes()
}

/// Run the generational-purge check on the `sass` namespace.
///
/// Called once per stage run (not memoized). On WASM this adds a single
/// IndexedDB read per render — negligible compared to the 100-500 ms
/// compile cost the caching prevents, and the simplicity is worth it
/// (memoization keyed by process-scope was considered but leaked state
/// between tests and between runtimes). Returns `false` if the cache
/// layer errors out; callers fall through to compile-without-caching.
async fn ensure_sass_cache_ready(runtime: &dyn SystemRuntime) -> bool {
    ensure_namespace_version(runtime, SASS_CACHE_NAMESPACE, &sass_cache_version())
        .await
        .is_ok()
}

// ── Cache-value envelope: import manifest + CSS (bd-m3hga05o) ────────
//
// The cache *key* is a function of what is known before compiling: the
// top-level theme file's contents, the doc-vars, the flags. What the
// theme `@import`s is only known once the compiler has resolved it, so
// it cannot be in the key — and without it, editing a partial served
// the previous compile's CSS until the user deleted the cache by hand.
//
// So every value in the `sass` namespace is an envelope:
//
//     q2-sass-cache-v1

//     <JSON array of {path, sha256}>

//     <CSS bytes>
//
// The manifest lists the files the compile that produced the CSS loaded
// through the runtime (the import closure; embedded resources are
// covered by the key and excluded), each with the SHA-256 of its
// contents at compile time. A lookup re-reads every listed file and
// serves the CSS only if all hashes still match; otherwise it compiles
// again, which yields the current closure, and overwrites the entry.
//
// Trusting the *previous* closure is sound because imports are declared
// inside the files being hashed: for the closure to change, some listed
// file must change, which fails validation. The one gap is a new file
// that would now shadow an existing import path with no listed file
// changing (a negative dependency); the normalized path in the key
// rules out the cross-directory case, and the rest is documented in
// `claude-notes/plans/2026-09-14-scss-cache-import-closure.md`.

/// Magic first line of an enveloped cache value.
const CACHE_ENVELOPE_HEADER: &str = "q2-sass-cache-v1";

/// One file of the import closure a cached compile depended on.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ManifestEntry {
    /// The path the compiler loaded the file by, forward-slashed. Read
    /// back through `SystemRuntime::file_read` on validation.
    pub path: String,
    /// Lowercase hex SHA-256 of the file's contents at compile time.
    pub sha256: String,
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

/// Build the manifest for a compile that loaded `loaded_files` through
/// `runtime`. Embedded resource paths are skipped. A file that cannot
/// be read back (unexpected — the compiler just read it) gets an empty
/// hash, which never matches, so the entry is re-validated as stale on
/// every lookup rather than trusted.
fn build_manifest(runtime: &dyn SystemRuntime, loaded_files: &[PathBuf]) -> Vec<ManifestEntry> {
    loaded_files
        .iter()
        .filter(|p| !p.starts_with(quarto_sass::RESOURCE_PATH_PREFIX))
        .map(|p| ManifestEntry {
            path: quarto_util::to_forward_slashes(p),
            sha256: runtime
                .file_read(p)
                .map(|bytes| sha256_hex(&bytes))
                .unwrap_or_default(),
        })
        .collect()
}

/// `true` when every file in `manifest` still hashes to what the cached
/// compile saw. Any unreadable or changed file makes the entry stale.
fn manifest_is_current(runtime: &dyn SystemRuntime, manifest: &[ManifestEntry]) -> bool {
    manifest.iter().all(|entry| {
        runtime
            .file_read(std::path::Path::new(&entry.path))
            .is_ok_and(|bytes| sha256_hex(&bytes) == entry.sha256)
    })
}

/// Serialize `(manifest, css)` into one cache value.
fn encode_cache_value(manifest: &[ManifestEntry], css: &[u8]) -> Vec<u8> {
    let json = serde_json::to_string(manifest).expect("manifest entries serialize");
    let mut out = Vec::with_capacity(CACHE_ENVELOPE_HEADER.len() + json.len() + css.len() + 2);
    out.extend_from_slice(CACHE_ENVELOPE_HEADER.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(json.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(css);
    out
}

/// Split a cache value back into its manifest and CSS bytes. `None`
/// for anything that is not a well-formed envelope (a pre-envelope raw
/// CSS entry, a truncated write) — the caller treats that as a miss.
fn decode_cache_value(bytes: &[u8]) -> Option<(Vec<ManifestEntry>, &[u8])> {
    let header_end = bytes.iter().position(|&b| b == b'\n')?;
    if &bytes[..header_end] != CACHE_ENVELOPE_HEADER.as_bytes() {
        return None;
    }
    let rest = &bytes[header_end + 1..];
    let json_end = rest.iter().position(|&b| b == b'\n')?;
    let manifest: Vec<ManifestEntry> = serde_json::from_slice(&rest[..json_end]).ok()?;
    Some((manifest, &rest[json_end + 1..]))
}

/// The compiled CSS of the default theme ([`quarto_sass::DEFAULT_THEME`])
/// with its cache key, kept for the life of the process. The hub renders on
/// every keystroke, and its persistent cache can be missing (no IndexedDB).
/// Plain Bootstrap has the same in `quarto_sass::compile_default_css`.
static DEFAULT_THEME_CSS: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();

/// Whether a variant is the default theme with nothing added, the one bundle
/// that [`DEFAULT_THEME_CSS`] holds.
fn is_default_theme_bundle(config: &ThemeConfig, doc_vars: &SassLayer) -> bool {
    matches!(
        config.themes.as_slice(),
        [quarto_sass::ThemeSpec::BuiltIn(theme)] if *theme == quarto_sass::DEFAULT_THEME
    ) && doc_vars.is_empty()
        && config.title_block_layer
        && config.highlight_style.is_none()
        && !config.dashboard_layer
        && config.listing_layer
}

/// Why a cache lookup did not produce CSS.
enum CacheMiss {
    /// No entry under the key, an undecodable entry, or a cache error.
    Absent,
    /// An entry whose import manifest no longer matches the files.
    Stale,
}

/// Look `key` up in the `sass` namespace and return its CSS if the
/// entry decodes and its manifest is still current.
async fn cache_lookup_css(runtime: &dyn SystemRuntime, key: &str) -> Result<String, CacheMiss> {
    let Ok(Some(bytes)) = cache_get_lru(runtime, SASS_CACHE_NAMESPACE, key).await else {
        return Err(CacheMiss::Absent);
    };
    let Some((manifest, css)) = decode_cache_value(&bytes) else {
        return Err(CacheMiss::Absent);
    };
    if !manifest_is_current(runtime, &manifest) {
        return Err(CacheMiss::Stale);
    }
    String::from_utf8(css.to_vec()).map_err(|_| CacheMiss::Absent)
}

/// Store `css` under `key` with the manifest of `loaded_files`
/// (best-effort: cache errors are not surfaced).
async fn cache_store_css(
    runtime: &dyn SystemRuntime,
    key: &str,
    css: &str,
    loaded_files: &[PathBuf],
) {
    let manifest = build_manifest(runtime, loaded_files);
    let _ = cache_set_lru(
        runtime,
        SASS_CACHE_NAMESPACE,
        key,
        &encode_cache_value(&manifest, css.as_bytes()),
        SASS_CACHE_BUDGET_BYTES,
    )
    .await;
}

/// Compile theme CSS and store as a pipeline artifact.
///
/// This stage:
/// 1. Extracts `ThemeConfig` from merged metadata (`doc.ast.meta`)
/// 2. If no theme: stores `DEFAULT_CSS` and returns
/// 3. If themed: assembles SCSS, checks cache, compiles if needed
/// 4. Stores result as `"css:theme:<fingerprint>"` Project-scoped artifact
///
/// The stage passes `DocumentAst` through unchanged — it only produces
/// a side-effect artifact.
///
/// # Caching
///
/// The cache key is `sha256(assembled_scss + ":minified=" + minified)`.
/// Cache hits skip compilation entirely. Cache errors are non-fatal
/// (best-effort caching).
pub struct CompileThemeCssStage;

impl CompileThemeCssStage {
    pub fn new() -> Self {
        Self
    }
}

impl Default for CompileThemeCssStage {
    fn default() -> Self {
        Self::new()
    }
}

/// Compute a cache key from theme specifications, the SCSS resources hash,
/// custom file contents, and any per-document SCSS variable assignments.
///
/// The key is `SHA256(SCSS_RESOURCES_HASH + theme_identities +
/// custom_file_contents + doc_vars + minified)`. Built-in themes contribute
/// only their name (content is already covered by `SCSS_RESOURCES_HASH`).
/// Custom themes contribute their resolved path and file contents. The
/// path is the one `ThemeContext::resolve_path` returns — lexically
/// normalized, so the per-document spellings the metadata merge
/// produces for one file (`../theme.scss` vs `../../theme.scss`) share
/// a key (bd-79c4do6g). The files a custom theme `@import`s are **not**
/// in the key: they are only known after compiling, so they travel in
/// the cached value's manifest instead and are validated on lookup
/// (bd-m3hga05o; see the envelope section above). The path stays in the
/// key anyway — it keeps two directories with same-text themes apart
/// without a manifest read.
/// `doc_vars` contributes its serialized `defaults` string so two
/// documents with different per-document variables (e.g. docked vs.
/// floating sidebar → different `$sidebar-border`) get distinct keys
/// and don't alias each other in the runtime cache.
fn cache_key(
    theme_config: &ThemeConfig,
    theme_context: &ThemeContext<'_>,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
    doc_vars: &SassLayer,
) -> Result<String, String> {
    use quarto_sass::{SCSS_RESOURCES_HASH, ThemeSpec};
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();

    // Include the build-time hash of all built-in SCSS resources
    hasher.update(SCSS_RESOURCES_HASH.as_bytes());

    // Include each theme's identity and (for custom themes) content
    for spec in &theme_config.themes {
        match spec {
            ThemeSpec::BuiltIn(theme) => {
                hasher.update(b"builtin:");
                hasher.update(theme.name().as_bytes());
            }
            ThemeSpec::Custom(path) => {
                let resolved = theme_context.resolve_path(path);
                hasher.update(b"custom:");
                hasher.update(resolved.to_string_lossy().as_bytes());
                hasher.update(b"\n");
                // Read custom file contents for the key
                let contents = runtime.file_read(&resolved).map_err(|e| {
                    format!("failed to read custom theme {}: {}", resolved.display(), e)
                })?;
                hasher.update(&contents);
            }
            ThemeSpec::Brand => {
                hasher.update(b"brand:");
                // Hash the resolved brand's YAML serialization (so any
                // brand change → different key). When the brand is
                // absent here we still hash the marker — `compile_with_doc_vars`
                // will fail downstream, and the failure path bypasses
                // the cache.
                //
                // Deliberately NOT keyed on the document's location:
                // a brand's `@font-face` URLs are the constant
                // `fonts/<name>` (bd-ve916wr8), so the compiled CSS is
                // the same for every page. The font *names* are part
                // of the YAML, so renaming a file does invalidate.
                if let Some(brand) = theme_context.brand() {
                    let yaml = serde_yaml::to_string(brand)
                        .map_err(|e| format!("serialize brand for cache key: {e}"))?;
                    hasher.update(yaml.as_bytes());
                }
            }
        }
        hasher.update(b"\n");
    }

    // Include doc-vars layer's defaults. We hash the defaults section
    // because that's the only section `derive_doc_scss_layer` populates
    // today; if we ever start emitting rules / mixins from metadata,
    // this hash should grow accordingly.
    hasher.update(b"doc_vars:");
    hasher.update(doc_vars.defaults.as_bytes());
    hasher.update(b"\n");

    // …and its rules section, when non-empty: the book-projects rules
    // layer (`BOOK_SCSS_RULES`, appended by `run` for book projects)
    // must discriminate the key, or a cached non-book compile of the
    // same themes/doc-vars would serve the book page without the rule
    // (and a cached book compile would leak the rule into non-book
    // pages). Hashed only when non-empty so every existing (rules-free)
    // cache key — and its cache entries — stay valid.
    if !doc_vars.rules.is_empty() {
        hasher.update(b"doc_rules:");
        hasher.update(doc_vars.rules.as_bytes());
        hasher.update(b"\n");
    }

    // Include the highlight palette (bd-0pic6 phase B): the same theme
    // list compiles differently under different `highlight-style`
    // values, so the palette name must discriminate cache entries.
    hasher.update(b"highlight:");
    if let Some(style) = &theme_config.highlight_style {
        hasher.update(style.name.as_bytes());
    }
    hasher.update(b"\n");

    // Include minification flag
    hasher.update(if theme_config.minified { b"1" } else { b"0" });

    // Include the title-block-layer flag (`title-block-style:
    // plain|none` compiles a bundle without that layer — bd-gx9cic8z
    // P6); without this, a plain doc and a default doc would collide
    // on the same cache entry.
    hasher.update(if theme_config.title_block_layer {
        b"tb1"
    } else {
        b"tb0"
    });

    // Dashboards compile extra layers (bslib + quarto-dashboard.scss).
    // Hashed only when set, so every non-dashboard key is unchanged.
    if theme_config.dashboard_layer {
        hasher.update(b"db1");
    }
    // Hashed only when cleared, for the same reason.
    if !theme_config.listing_layer {
        hasher.update(b"nl1");
    }

    let hash = hasher.finalize();
    Ok(hex::encode(hash))
}

#[async_trait(?Send)]
impl PipelineStage for CompileThemeCssStage {
    fn name(&self) -> &str {
        "compile-theme-css"
    }

    fn input_kind(&self) -> PipelineDataKind {
        PipelineDataKind::DocumentAst
    }

    fn output_kind(&self) -> PipelineDataKind {
        PipelineDataKind::DocumentAst
    }

    async fn run(
        &self,
        input: PipelineData,
        ctx: &mut StageContext,
    ) -> Result<PipelineData, PipelineError> {
        let PipelineData::DocumentAst(mut doc) = input else {
            return Err(PipelineError::unexpected_input(
                self.name(),
                self.input_kind(),
                input.kind(),
            ));
        };

        // The span of the whole `theme:` value. Compile failures carry
        // no location of their own (grass points into the assembled
        // bundle), so their structured diagnostic anchors here
        // (bd-jsvetdea). `None` for documents without a `theme:` key.
        let theme_location = doc.ast.meta.get("theme").map(|v| v.source_info.clone());

        // `format: revealjs` uses its own reveal.js CSS + theme, not Bootstrap.
        // A reveal theme name like `white` is not a Bootswatch theme — running
        // the Bootstrap path would mis-validate it. Instead, register reveal's
        // vendored assets as linkable `Project`-scoped artifacts so they share
        // one copy across decks via `site_libs` (bd-jij5gge2), then skip the
        // Bootstrap compilation.
        //
        // The gate is `is_revealjs_target(target_format)`, NOT
        // `identifier == Revealjs`: `q2 preview` of a reveal deck runs the
        // `q2-slides` pseudo-format whose `FormatIdentifier` is `Html`
        // (`format.rs`). Gating on the identifier would route the preview into
        // the Bootstrap branch and never apply the reveal theme (bd-y259zb57).
        // `is_revealjs_target` is true for `revealjs` (render), `q2-slides`
        // (preview), and extension formats based on revealjs
        // (`demo-revealjs`, GH #1034), so render output stays byte-identical.
        if crate::format::is_revealjs_target(&ctx.format.target_format) {
            // Resolve `theme:` into SCSS theme layers (built-in reveal themes
            // and/or user `.scss` files). An unresolvable theme (unknown name /
            // missing file) is a user configuration error — fail loudly rather
            // than silently render the wrong theme.
            let mut resolution = crate::revealjs::resolve_reveal_theme(
                &doc.ast.meta,
                &ctx.project.dir,
                ctx.runtime.as_ref(),
            )
            .map_err(|e| PipelineError::stage_error(self.name(), e.to_string()))?;

            // `_brand.yml` integration: resolve the brand into SCSS layers and
            // append them LAST (highest priority) so brand colors/typography
            // override the built-in theme. Relative `brand:` paths resolve
            // against the file that declared them (`crate::config_paths`),
            // mirroring the HTML path. Reveal resolves
            // brand on its own because the Bootstrap `ThemeConfig` theme path
            // rejects reveal theme names.
            // The resolver closure borrows `ctx` and `doc`; keep it in
            // its own scope so the match arms below can use `ctx`.
            let reveal_brand = {
                let brand_path_ctx = crate::config_paths::PathCtx::for_document(
                    Some(&doc.source_context),
                    &ctx.project.dir,
                    &ctx.document.input,
                );
                let resolve_brand_path =
                    crate::config_paths::brand_path_resolver(&doc.ast.meta, brand_path_ctx);
                quarto_sass::resolve_brand(&doc.ast.meta, ctx.runtime.as_ref(), &resolve_brand_path)
            };
            let brand_layers = match reveal_brand.map_err(|e| {
                PipelineError::Structured(crate::theme_diagnostic::sass_error_to_parse_error(
                    &e,
                    &theme_error_candidates(ctx),
                ))
            })? {
                Some(brand) => {
                    // Reveal's theme CSS lives under `revealjs/`, so its
                    // `source: file` fonts publish to `revealjs/fonts/`
                    // (bd-ve916wr8) — same contract as the Bootstrap path.
                    let runtime = ctx.runtime.clone();
                    let warnings = crate::brand_fonts::publish_brand_fonts(
                        &mut ctx.artifacts,
                        runtime.as_ref(),
                        &ctx.project.dir,
                        &[&brand],
                        REVEAL_THEME_ARTIFACT_DIR,
                    )
                    .map_err(PipelineError::Structured)?;
                    ctx.add_diagnostics(warnings);
                    quarto_sass::brand_to_layers(&brand.brand).map_err(|e| {
                        PipelineError::Structured(
                            crate::theme_diagnostic::sass_error_to_parse_error(
                                &e,
                                &theme_error_candidates(ctx),
                            ),
                        )
                    })?
                }
                None => Vec::new(),
            };
            resolution.layers.extend(brand_layers);

            // Compile Quarto's reveal theme (single unified SCSS pass, D1) and
            // register it as the theme-slot artifact (keyed by content
            // fingerprint). A compile failure is a structured hard error
            // (Q-14-6), same as the Bootstrap path — it used to fall back
            // to the vendored stock theme with only a trace-level warning,
            // which no CLI observer receives (bd-jsvetdea).
            // The deck's syntax-highlight palettes: `highlight-style:` when
            // set, else Quarto 1's default for a deck (`arrow`). Which half
            // of an adaptive pair applies is decided in the compiled SCSS,
            // from the slide background.
            let highlight = quarto_sass::RevealHighlightStyle::from_config_value(&doc.ast.meta)
                .map_err(|e| {
                    PipelineError::Structured(crate::theme_diagnostic::sass_error_to_parse_error(
                        &e,
                        &theme_error_candidates(ctx),
                    ))
                })?;
            warn_unknown_highlight_styles(ctx, [Some(&highlight.light), Some(&highlight.dark)]);

            let compiled = compile_reveal(
                ctx,
                true,
                &resolution.layers,
                &resolution.load_paths,
                &highlight,
            )
            .await
            .map_err(|e| structured_compile_error(ctx, &e, theme_location.clone()))?;
            // Render (`revealjs`) links the full vendored asset set
            // (reset/reveal/theme/quarto-reveal + reveal.js) via `site_libs`;
            // the assembler emits `<link>`s in cascade order. Preview
            // (`q2-slides`) instead delivers ONLY the compiled theme through
            // the standard `css:theme:<fp>` → styles.css artifact that the SPA
            // already consumes (`Q2PreviewIframe` → `UPDATE_THEME`): the SPA
            // bundles reset/reveal/quarto-reveal itself, so the linkable
            // `css:revealjs:*` set is unnecessary there. This reuses the HTML
            // preview's theme transport verbatim — no preview-specific WASM
            // plumbing (bd-y259zb57).
            if ctx.format.target_format == "q2-slides" {
                store_css(ctx, compiled);
            } else {
                crate::revealjs::register_reveal_assets(&mut ctx.artifacts, Some(&compiled));
            }
            return Ok(PipelineData::DocumentAst(doc));
        }

        // Extract theme config from merged metadata.
        //
        // Any error here is a **user-facing configuration error**
        // (malformed `theme:`, `brand:` token without a `brand:` key,
        // unknown theme name, etc.). When we know the offending
        // value lives in `_quarto.yml`, we lift the error into a
        // structured ariadne diagnostic via `theme_diagnostic` so
        // the user gets a code (Q-14-1) and a source span. When the
        // source file is unknown (single-file renders, brand
        // resolution failures without a config path), we fall back
        // to the legacy stage-error path so the message still lands
        // even without a span.
        let mut theme_config = match ThemeConfig::from_config_value(&doc.ast.meta) {
            Ok(c) => c,
            Err(e) => {
                let pe = crate::theme_diagnostic::sass_error_to_parse_error(
                    &e,
                    &theme_error_candidates(ctx),
                );
                return Err(PipelineError::Structured(pe));
            }
        };

        // Dashboards add bslib's component SCSS and the dashboard Sass
        // layer (dashboard plan D4). Keyed on the base format, not the
        // identifier, so a dashboard preview pseudo-format can map onto it.
        theme_config.dashboard_layer = ctx.format.base_format() == "dashboard";
        // Q1 compiles the listing bundle into website pages only; a
        // standalone dashboard without it keeps Bootstrap's light card
        // headers (the listing layer's `$card-cap-bg` default is darker).
        theme_config.listing_layer = !theme_config.dashboard_layer
            || ctx.project.config.project_kind == crate::project::ProjectKind::Website;

        // `theme: pandoc` (Quarto 1's Bootstrap-free page) is not
        // implemented: quarto-sass drops the entry, so the page gets
        // plain Bootstrap. Say so once per entry (Q-14-12, GH #1036).
        for location in quarto_sass::ignored_pandoc_themes(&doc.ast.meta) {
            ctx.add_diagnostic(
                quarto_error_reporting::DiagnosticMessageBuilder::warning(
                    "`theme: pandoc` is not supported",
                )
                .with_code("Q-14-12")
                .problem(
                    "Quarto 2 does not implement the Bootstrap-free `pandoc` theme yet; \
                     the entry is ignored and the page uses plain Bootstrap.",
                )
                .add_hint(
                    "Use `theme: none` to drop Bootstrap entirely, or \
                     `theme: quarto-1-default` for plain Bootstrap?",
                )
                .with_location(location)
                .build(),
            );
        }

        // ── Variant-aware compilation (bd-0pic6, phase A2) ─────────
        // The light variant always compiles. A `theme: {light: …,
        // dark: …}` map additionally compiles the dark half — through
        // the exact same pure pipeline, via the projected
        // `dark_variant()` config — into its own `css:theme-dark:*`
        // artifact. The interim Q-14-3 warning (bd-o76p01wb) is
        // retired: nothing is ignored anymore.

        // Unknown `highlight-style:` names fall back to the default
        // palette inside quarto-sass; make the fallback loud with one
        // Q-14-5 warning per distinct unknown name (bd-0pic6 phase B —
        // same data-then-diagnostic split as the theme codes).
        warn_unknown_highlight_styles(
            ctx,
            [
                theme_config.highlight_style.as_ref(),
                theme_config
                    .dark
                    .as_ref()
                    .and_then(|d| d.highlight_style.as_ref()),
            ],
        );

        // Per-document SCSS variables layer (Phase 2 of bd-k8y0),
        // shared by both variants. Today this is just
        // `$sidebar-border` from `website.sidebar.style`; the same
        // hook is the home for future `$sidebar-bg`, `$navbar-bg`,
        // etc. injections — see `derive_doc_scss_layer`.
        let mut doc_vars = derive_doc_scss_layer(&doc.ast.meta);

        // book-projects P4: Q1's `bookScssBundle()` adds one extra rules
        // layer to every Bootstrap-based HTML page of a book project —
        // `.sidebar-item .chapter-number { color: $body-color; }` — so
        // the decorated sidebar chapter numbers render in the body
        // color. Ported as rules on the doc-vars layer: as the last
        // user layer its rules section compiles after every Bootstrap
        // default, so `$body-color` resolves. Variant suppression
        // (`theme: none`) returns DEFAULT_CSS before this layer is ever
        // compiled, matching Q1's `formatHasBootstrap` gate in spirit;
        // revealjs targets returned above for the same reason.
        if ctx.project.project_kind() == ProjectKind::Book {
            doc_vars.rules.push_str(BOOK_SCSS_RULES);
        }

        // Ensure the sass namespace matches the current SCSS
        // resources generation — only worth the roundtrip when some
        // variant actually compiles. `false` → compile without
        // caching.
        let cache_ok = if theme_config.ships_bootstrap() {
            ensure_sass_cache_ready(ctx.runtime.as_ref()).await
        } else {
            false
        };

        // Resolve every brand and attach any dark variant the brand
        // *content* calls for (bd-0pic6 phase C + the unified split,
        // bd-unified-brand-split-ep49amad): the brand file is read
        // ONCE, parsed as a unified brand ({light:, dark:} values
        // allowed), and split — the light variant compiles with the
        // light half, the dark variant with the dark half; a brand
        // whose content enables dark mode synthesizes the dark
        // variant right here. I/O happens here. Failures are
        // user-facing configuration errors (missing `_brand.yml`,
        // invalid YAML, unknown brand shape, an invalid font weight) —
        // propagate them as structured diagnostics, same as the
        // `from_config_value` error path above: `Q-14-1` for shape
        // errors (span-less: `_brand.yml` values carry no source
        // info), `Q-14-8` for an invalid weight (with a span into
        // `_brand.yml`, bd-5fseopxy).
        let resolved = {
            // The resolver closure borrows `ctx` and `doc`; keep it in
            // its own scope so the code below can use `ctx` mutably.
            let brand_path_ctx = crate::config_paths::PathCtx::for_document(
                Some(&doc.source_context),
                &ctx.project.dir,
                &ctx.document.input,
            );
            let resolve_brand_path =
                crate::config_paths::brand_path_resolver(&doc.ast.meta, brand_path_ctx);
            theme_config.resolve_variants(ctx.runtime.as_ref(), &resolve_brand_path)
        }
        .map_err(|e| {
            PipelineError::Structured(crate::theme_diagnostic::sass_error_to_parse_error(
                &e,
                &theme_error_candidates(ctx),
            ))
        })?;
        let theme_config = &resolved.config;

        // The ThemeContexts borrow a local Arc clone of the runtime
        // (not `ctx`) so `ctx` stays mutably borrowable inside
        // `variant_css`.
        let runtime = ctx.runtime.clone();
        // Publish every `source: file` brand font beside the theme CSS
        // (bd-ve916wr8): the SCSS layer references `fonts/<name>`, and
        // these artifacts are what make that URL resolve. Light and
        // dark brands both contribute; a same-name/different-bytes
        // clash is a hard `Q-14-10` error, a missing file or an
        // unsupported key only warns.
        let brands: Vec<&quarto_brand::ResolvedBrand> = resolved
            .light_brand
            .iter()
            .chain(resolved.dark_brand.iter())
            .collect();
        if !brands.is_empty() {
            let warnings = crate::brand_fonts::publish_brand_fonts(
                &mut ctx.artifacts,
                runtime.as_ref(),
                &ctx.project.dir,
                &brands,
                theme_artifact_dir(ctx.project.is_single_file),
            )
            .map_err(PipelineError::Structured)?;
            ctx.add_diagnostics(warnings);
        }

        // The fonts that ship with Quarto's own themes go to the same place.
        // Both variants use the same files, so a pair stores them once.
        let dark_config = theme_config.dark_variant();
        for config in std::iter::once(theme_config).chain(dark_config.as_ref()) {
            crate::brand_fonts::publish_theme_fonts(
                &mut ctx.artifacts,
                &config.themes,
                theme_artifact_dir(ctx.project.is_single_file),
            )
            .map_err(PipelineError::Structured)?;
        }

        // Marked theme entries are in pivot (project-root-relative) form
        // (bd-okqrjh8v), so the context's base is the project root.
        let mut theme_context = ThemeContext::new(ctx.project.dir.clone(), runtime.as_ref());
        if let Some(rb) = resolved.light_brand.as_ref() {
            theme_context = theme_context.with_brand(&rb.brand);
        }

        let light_css = variant_css(
            ctx,
            theme_config,
            &theme_context,
            &doc_vars,
            cache_ok,
            theme_location.as_ref(),
        )
        .await?;

        if let Some(dark_cfg) = dark_config {
            let mut dark_context = ThemeContext::new(ctx.project.dir.clone(), runtime.as_ref());
            if let Some(rb) = resolved.dark_brand.as_ref() {
                dark_context = dark_context.with_brand(&rb.brand);
            }
            let dark_css = variant_css(
                ctx,
                &dark_cfg,
                &dark_context,
                &doc_vars,
                cache_ok,
                theme_location.as_ref(),
            )
            .await?;
            let dark_is_default = theme_config.dark.as_ref().is_some_and(|d| d.is_default);
            store_variant_pair(ctx, light_css, dark_css, dark_is_default);
            // Record the pair decision where the downstream consumers
            // can read it (`rendered.theme.dark-is-default`). The
            // color-mode script/meta (ApplyTemplateStage) and the
            // navbar toggle (AstTransformsStage) both run after this
            // stage but cannot re-derive a CONTENT-driven dark
            // variant from config alone — this key is the single
            // source of truth; their config re-derivation remains
            // only as a fallback for pipelines that skip this stage.
            let si = doc.ast.meta.source_info.clone();
            doc.ast.meta.insert_path(
                &["rendered", "theme", "dark-is-default"],
                quarto_pandoc_types::ConfigValue::new_bool(dark_is_default, si),
            );
        } else {
            // Single variant: plain, attribute-free link — byte-identical
            // to the pre-light/dark output.
            store_css(ctx, light_css);
        }

        Ok(PipelineData::DocumentAst(doc))
    }
}

/// Produce the compiled CSS for ONE variant (the top-level light
/// config, or the projection `ThemeConfig::dark_variant()` of the
/// dark half). Pure with respect to artifacts — the caller stores the
/// result under the variant's key — but reads/writes the runtime CSS
/// cache and emits trace events.
///
/// Error contract: every failure is a structured hard error.
/// Dangling custom themes are Q-14-4; a theme file without layer
/// markers is Q-14-7; any other compile failure (grass / dart-sass,
/// on the themed *or* the default-bundle path) is Q-14-6, anchored at
/// `theme_location` — the whole `theme:` value — since the compiler
/// only knows lines of the assembled bundle. Compile failures used to
/// degrade to `DEFAULT_CSS` with a trace-level warning that no CLI
/// observer receives, so a one-line unit mistake in a user theme
/// silently shipped an unstyled page (bd-jsvetdea, bd-qmpygp02,
/// decision recorded in bd-36vmz7nk).
async fn variant_css(
    ctx: &mut StageContext,
    variant_config: &ThemeConfig,
    theme_context: &ThemeContext<'_>,
    doc_vars: &SassLayer,
    cache_ok: bool,
    theme_location: Option<&quarto_source_map::SourceInfo>,
) -> Result<String, PipelineError> {
    // `theme: none` (for this variant) → the static lightweight
    // DEFAULT_CSS without compiling Bootstrap. Explicit opt-out.
    if variant_config.suppress_bootstrap {
        trace_event!(
            ctx,
            EventLevel::Debug,
            "theme: none set, using static DEFAULT_CSS"
        );
        return Ok(DEFAULT_CSS.to_string());
    }

    // Fast path: no themes, no doc-derived variables, no
    // highlight-style, and the default layer set (title-block layer
    // included). Use the shared, cached default-CSS bundle. This
    // preserves byte-identity with prior behavior for plain documents
    // (no website / no sidebar). `title-block-style: plain|none` docs
    // and `highlight-style:` docs take the fingerprinted path below so
    // their non-default bundles get their own cache keys.
    if !variant_config.has_themes()
        && doc_vars.is_empty()
        && variant_config.title_block_layer
        && variant_config.highlight_style.is_none()
        && !variant_config.dashboard_layer
        && variant_config.listing_layer
    {
        // Try the runtime cache first (cross-session persistence). The
        // default bundle loads nothing through the runtime, so its
        // manifest is empty and validation is trivial.
        if cache_ok
            && let Ok(css) = cache_lookup_css(
                ctx.runtime.as_ref(),
                default_cache_key(variant_config.minified),
            )
            .await
        {
            trace_event!(ctx, EventLevel::Debug, "cache hit for default CSS");
            sass_perf::HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Ok(css);
        }

        trace_event!(
            ctx,
            EventLevel::Debug,
            "plain Bootstrap / no doc-vars, compiling the shared Bootstrap + Quarto layer"
        );
        sass_perf::COMPILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if !cache_ok {
            sass_perf::UNCACHED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        return match compile_default(ctx, variant_config.minified).await {
            Ok(css) => {
                if cache_ok {
                    cache_store_css(
                        ctx.runtime.as_ref(),
                        default_cache_key(variant_config.minified),
                        &css,
                        &[],
                    )
                    .await;
                }
                Ok(css)
            }
            // No user input is in this bundle, so a failure here is a
            // Quarto bug or a broken install — still a hard error, not
            // a silent downgrade to the static DEFAULT_CSS.
            Err(e) => Err(structured_compile_error(ctx, &e, theme_location.cloned())),
        };
    }

    // Themed and/or doc-vars-bearing path: compute fingerprinted cache
    // key (factors in theme identities + doc-vars), check the runtime
    // cache, then compile via `compile_with_doc_vars` on miss.
    //
    // Up-front validation: every custom theme entry must resolve
    // to a real file (bd-of20unsb). Before this check, a dangling
    // entry surfaced only as a compile failure swallowed by the
    // DEFAULT_CSS fallback below — silently dropping the *entire*
    // theme list, valid entries included. A dangling entry is a
    // user-facing configuration error, so it gets the same
    // structured hard-error treatment as the `from_config_value`
    // path in `run`: Q-14-4, with a span at the offending `theme:`
    // entry (the dark half's entries carry their own locations).
    for (i, spec) in variant_config.themes.iter().enumerate() {
        let Some(path) = spec.as_custom() else {
            continue;
        };
        let resolved_path = theme_context.resolve_path(path);
        let exists = ctx
            .runtime
            .path_exists(&resolved_path, Some(PathKind::File))
            .unwrap_or(false);
        if !exists {
            let err = quarto_sass::SassError::CustomThemeNotFound {
                path: resolved_path,
                location: variant_config.theme_locations.get(i).cloned().flatten(),
            };
            let pe = crate::theme_diagnostic::sass_error_to_parse_error(
                &err,
                &theme_error_candidates(ctx),
            );
            return Err(PipelineError::Structured(pe));
        }
    }

    let key = match cache_key(
        variant_config,
        theme_context,
        ctx.runtime.as_ref(),
        doc_vars,
    ) {
        Ok(k) => k,
        Err(e) => {
            trace_event!(
                ctx,
                EventLevel::Warn,
                "failed to compute cache key: {}, compiling without cache",
                e
            );
            // Fall through with no cache key — will compile without caching
            String::new()
        }
    };

    // Check cache (best-effort — errors are non-fatal). A key hit whose
    // import manifest no longer matches is a miss too (an `@import`ed
    // partial changed); counted separately so the gauge can tell the
    // two apart.
    if cache_ok && !key.is_empty() {
        match cache_lookup_css(ctx.runtime.as_ref(), &key).await {
            Ok(css) => {
                trace_event!(
                    ctx,
                    EventLevel::Debug,
                    "cache hit for theme CSS (key={})",
                    key
                );
                sass_perf::HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return Ok(css);
            }
            Err(CacheMiss::Stale) => {
                trace_event!(
                    ctx,
                    EventLevel::Debug,
                    "cached theme CSS is stale: an imported file changed (key={})",
                    key
                );
                sass_perf::STALE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Err(CacheMiss::Absent) => {}
        }
    }

    let default_bundle = !key.is_empty() && is_default_theme_bundle(variant_config, doc_vars);
    if default_bundle
        && let Some((cached_key, css)) = DEFAULT_THEME_CSS.get()
        && *cached_key == key
    {
        trace_event!(ctx, EventLevel::Debug, "reusing the default theme's CSS");
        sass_perf::HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if cache_ok {
            // The bundle has no user files, so its manifest is empty.
            cache_store_css(ctx.runtime.as_ref(), &key, css, &[]).await;
        }
        return Ok(css.clone());
    }

    trace_event!(
        ctx,
        EventLevel::Debug,
        "compiling theme CSS ({} themes, doc_vars={} bytes, key={})",
        variant_config.themes.len(),
        doc_vars.defaults.len(),
        key
    );

    sass_perf::COMPILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if !cache_ok || key.is_empty() {
        sass_perf::UNCACHED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    match compile_with_doc_vars_via_runtime(ctx, variant_config, theme_context, doc_vars).await {
        Ok(out) => {
            // Store in cache (best-effort, skip if no key or cache
            // unavailable), with the import closure this compile loaded.
            if cache_ok && !key.is_empty() {
                cache_store_css(ctx.runtime.as_ref(), &key, &out.css, &out.loaded_files).await;
            }
            if default_bundle {
                let _ = DEFAULT_THEME_CSS.set((key, out.css.clone()));
            }
            Ok(out.css)
        }
        Err(e) => {
            let e = attach_entry_location(e, variant_config, theme_context);
            Err(structured_compile_error(ctx, &e, theme_location.cloned()))
        }
    }
}

/// Lift a compile-path [`quarto_sass::SassError`] into the structured
/// hard error every theme failure is (bd-jsvetdea): Q-14-6 / Q-14-7
/// via `theme_diagnostic`, anchored at `location` (the whole `theme:`
/// value) when the error carries no span of its own.
fn structured_compile_error(
    ctx: &StageContext,
    err: &quarto_sass::SassError,
    location: Option<quarto_source_map::SourceInfo>,
) -> PipelineError {
    let pe = crate::theme_diagnostic::sass_error_to_parse_error_at(
        err,
        location,
        &theme_error_candidates(ctx),
    );
    PipelineError::Structured(pe)
}

/// Give an [`quarto_sass::SassError::InvalidScssFile`] the span of the
/// `theme:` entry that named it, when its resolved path matches one of
/// the variant's custom entries (the loader only knows the path). Any
/// other error, or an unmatched path, passes through unchanged and
/// falls back to the whole-`theme:` anchor.
fn attach_entry_location(
    err: quarto_sass::SassError,
    config: &ThemeConfig,
    context: &ThemeContext<'_>,
) -> quarto_sass::SassError {
    let entry_location = match &err {
        quarto_sass::SassError::InvalidScssFile {
            path,
            location: None,
        } => config.themes.iter().enumerate().find_map(|(i, spec)| {
            let custom = spec.as_custom()?;
            if context.resolve_path(custom) == *path {
                config.theme_locations.get(i).cloned().flatten()
            } else {
                None
            }
        }),
        _ => None,
    };
    match entry_location {
        Some(loc) => err.with_location(loc),
        None => err,
    }
}

/// FileId candidates for rendering a theme-config diagnostic's source
/// span. The merged `theme:` value can live in the project's
/// `_quarto.yml`, the document's own frontmatter, a directory
/// `_metadata.yml` layer, or a contributing extension's
/// `_extension.yml` (bd-r64mj1aa) — two FileId schemes:
///
/// - Standalone YAML files use the parser's hash-based FileId (via
///   `quarto_yaml::file_id_for_filename`).
/// - The document uses pampa's primary `FileId(0)`.
fn theme_error_candidates(
    ctx: &StageContext,
) -> Vec<(quarto_source_map::FileId, std::path::PathBuf)> {
    let hash = |p: &std::path::Path| quarto_yaml::file_id_for_filename(&p.to_string_lossy());
    let mut candidates: Vec<(quarto_source_map::FileId, std::path::PathBuf)> = Vec::new();
    if let Some(p) = ctx.project.config.config_path.as_deref() {
        candidates.push((hash(p), p.to_path_buf()));
    }
    candidates.push((quarto_source_map::FileId(0), ctx.document.input.clone()));
    // Project-profile overlays / `_quarto.yml.local` (bd-fu16z22k):
    // a merged `theme:` can be written in any of them.
    for p in &ctx.project.config.profile_config_paths {
        candidates.push((hash(p), p.clone()));
    }
    for p in &ctx.project.config.extension_manifest_paths {
        for (id, path) in crate::config_sources::config_file_ids(p) {
            candidates.push((id, path.to_path_buf()));
        }
    }
    for p in crate::project::directory_metadata_paths_for_document(
        &ctx.project,
        &ctx.document.input,
        ctx.runtime.as_ref(),
    ) {
        let fid = hash(&p);
        candidates.push((fid, p));
    }
    candidates
}

/// Length of the theme fingerprint hex prefix used in artifact
/// keys and on-disk filenames. 16 hex chars = 64 bits = ample
/// collision resistance for the small set of distinct themes a
/// single project will produce.
const THEME_FINGERPRINT_LEN: usize = 16;

/// Compute a stable, content-derived fingerprint for a compiled
/// theme CSS string. Two compilations producing identical bytes
/// produce identical fingerprints; the merge layer
/// ([`crate::artifact::ArtifactStore::merge_into_project`])
/// dedupes those into a single shared artifact.
///
/// Hashing the *output* (rather than the inputs) sidesteps the
/// "did we hash everything that affects the result?" problem:
/// the SCSS pipeline can normalize / canonicalize inputs in any
/// order it likes, and identical CSS output → identical
/// fingerprint by construction.
///
/// See `claude-notes/plans/2026-04-24-websites-phase-5.md`
/// Decision 9.
pub fn theme_fingerprint(css: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(css.as_bytes());
    let hash = hasher.finalize();
    let hex = hex::encode(hash);
    hex[..THEME_FINGERPRINT_LEN].to_string()
}

/// Build the artifact key + relative on-disk path from a theme
/// CSS fingerprint.
///
/// **Path naming differs by project type** to preserve byte-
/// identical single-doc behavior (see Phase 5 Decision 10):
///
/// - **Single-doc** (`is_single_file == true`): path is the bare
///   `styles.css`, mirroring the pre-Phase-5 layout. Single-doc
///   renders only ever produce one theme per render call, so a
///   non-fingerprinted name is unambiguous.
/// - **Multi-doc / website**: path is
///   `quarto/quarto-theme-<fingerprint>.css`, namespaced under
///   `quarto/` so multi-theme websites can coexist.
///
/// The artifact **key** is fingerprint-keyed in both cases so
/// the project-merge dedup works whenever two pages emit the
/// same theme bytes.
fn theme_artifact_key_and_path(fingerprint: &str, single_doc: bool) -> (String, PathBuf) {
    let key = format!("css:theme:{}", fingerprint);
    let path = if single_doc {
        PathBuf::from("styles.css")
    } else {
        PathBuf::from(format!(
            "{}/quarto-theme-{}.css",
            theme_artifact_dir(false),
            fingerprint
        ))
    };
    (key, path)
}

/// Directory (relative to the lib dir) the Bootstrap theme CSS is
/// published in: the bare resource dir for a single document, `quarto/`
/// for a project. Published brand fonts sit in `fonts/` under the same
/// directory so the theme's `fonts/<name>` URLs resolve
/// (`crate::brand_fonts`).
fn theme_artifact_dir(single_doc: bool) -> &'static str {
    if single_doc { "" } else { "quarto" }
}

/// The reveal counterpart of [`theme_artifact_dir`]: reveal assets are
/// registered under `revealjs/` (`crate::revealjs::assemble`).
const REVEAL_THEME_ARTIFACT_DIR: &str = "revealjs";

/// Dark-variant analog of [`theme_artifact_key_and_path`]. The key
/// prefix is `css:theme-dark:` — deliberately NOT an extension of
/// `css:theme:` (`'-' != ':'`), so every existing
/// `get_by_prefix("css:theme:")` consumer (preview transport, wasm
/// `extract_theme_fingerprint`, test assertions) keeps selecting the
/// light variant untouched.
fn dark_theme_artifact_key_and_path(fingerprint: &str, single_doc: bool) -> (String, PathBuf) {
    let key = format!("css:theme-dark:{}", fingerprint);
    let path = if single_doc {
        PathBuf::from("styles-dark.css")
    } else {
        PathBuf::from(format!("quarto/quarto-theme-dark-{}.css", fingerprint))
    };
    (key, path)
}

fn store_css(ctx: &mut StageContext, css: String) {
    let fingerprint = theme_fingerprint(&css);
    let (key, path) = theme_artifact_key_and_path(&fingerprint, ctx.project.is_single_file);
    ctx.artifacts.store(
        key,
        Artifact::from_string(css, "text/css")
            .with_path(path)
            .with_scope(ArtifactScope::Project),
    );
}

/// Whether a compiled theme CSS is dark, per the `/*! dark */`
/// sentinel comment the vendored `_bootstrap-rules.scss` emits when
/// `blackness($body-bg)` crosses the threshold (Q1's mechanism —
/// `cssHasDarkModeSentinel`). Handles custom-SCSS variants that a
/// `BuiltInTheme::is_dark()` check could not (e.g. quarto-web's
/// `[cosmo, theme-dark.scss]` dark half).
fn css_is_dark(css: &str) -> bool {
    css.contains("/*! dark */")
}

/// Emission order for the light/dark link trio (see
/// [`crate::artifact::Artifact::link_order`]): light, then dark, then
/// the trailing default copy. HTML dependencies come after them
/// (`DEPENDENCY_LINK_ORDER_BASE` in `dependency.rs`).
const THEME_LINK_ORDER_LIGHT: i32 = 10;
const THEME_LINK_ORDER_DARK: i32 = 20;
const THEME_LINK_ORDER_EXTRA: i32 = 30;

/// Store the light/dark variant pair with Q1's link attributes and
/// FOUC-safe ordering (bd-0pic6 A3):
///
/// - light: `class="quarto-color-scheme" id="quarto-bootstrap"
///   data-mode="…"` — the primary sheet, never disabled by the toggle.
/// - dark: `class="quarto-color-scheme quarto-color-alternate"` — the
///   alternate sheet, layered ON TOP of light when active.
/// - author-default-light additionally re-links the light file LAST
///   with `class="quarto-color-scheme-extra"` (class replaces, so the
///   toggle's `.quarto-color-scheme` selectors skip it): pre-toggle
///   paint and no-JS browsers land on the default variant because the
///   last enabled sheet wins the cascade. Author-default-dark needs no
///   copy — dark already loads last.
///
/// `data-mode` comes from each sheet's compiled darkness sentinel, not
/// its slot: the toggle syncs `body.quarto-light`/`quarto-dark` from
/// the active sheet's actual darkness (Q1 semantics).
fn store_variant_pair(
    ctx: &mut StageContext,
    light_css: String,
    dark_css: String,
    dark_is_default: bool,
) {
    let single_doc = ctx.project.is_single_file;
    let light_mode = if css_is_dark(&light_css) {
        "dark"
    } else {
        "light"
    };
    let dark_mode = if css_is_dark(&dark_css) {
        "dark"
    } else {
        "light"
    };

    let light_fp = theme_fingerprint(&light_css);
    let (light_key, light_path) = theme_artifact_key_and_path(&light_fp, single_doc);
    let dark_fp = theme_fingerprint(&dark_css);
    let (dark_key, dark_path) = dark_theme_artifact_key_and_path(&dark_fp, single_doc);

    if !dark_is_default {
        let extra_key = format!("css:theme-extra:{}", light_fp);
        ctx.artifacts.store(
            extra_key,
            Artifact::from_string(light_css.clone(), "text/css")
                .with_path(light_path.clone())
                .with_scope(ArtifactScope::Project)
                .with_link_attribs([
                    ("class", "quarto-color-scheme-extra"),
                    ("id", "quarto-bootstrap"),
                    ("data-mode", light_mode),
                ])
                .with_link_order(THEME_LINK_ORDER_EXTRA),
        );
    }

    ctx.artifacts.store(
        light_key,
        Artifact::from_string(light_css, "text/css")
            .with_path(light_path)
            .with_scope(ArtifactScope::Project)
            .with_link_attribs([
                ("class", "quarto-color-scheme"),
                ("id", "quarto-bootstrap"),
                ("data-mode", light_mode),
            ])
            .with_link_order(THEME_LINK_ORDER_LIGHT),
    );

    ctx.artifacts.store(
        dark_key,
        Artifact::from_string(dark_css, "text/css")
            .with_path(dark_path)
            .with_scope(ArtifactScope::Project)
            .with_link_attribs([
                ("class", "quarto-color-scheme quarto-color-alternate"),
                ("id", "quarto-bootstrap"),
                ("data-mode", dark_mode),
            ])
            .with_link_order(THEME_LINK_ORDER_DARK),
    );
}

/// Compile assembled SCSS to CSS.
///
/// Uses `compile_scss_with_embedded` on native (sync, via grass) and
/// `runtime.compile_sass` on WASM (async, via dart-sass JS bridge).
/// Compile the default Bootstrap + Quarto layer (no Bootswatch theme).
///
/// Native uses `grass` in-process (sync); WASM uses the dart-sass JS bridge
/// (async). This wrapper gives the stage one call site.
#[cfg(not(target_arch = "wasm32"))]
async fn compile_default(
    ctx: &StageContext,
    minified: bool,
) -> Result<String, quarto_sass::SassError> {
    compile_default_css(ctx.runtime.as_ref(), minified)
}

#[cfg(target_arch = "wasm32")]
async fn compile_default(
    ctx: &StageContext,
    minified: bool,
) -> Result<String, quarto_sass::SassError> {
    compile_default_css(ctx.runtime.as_ref(), minified).await
}

/// Warn once (Q-14-5) for each distinct `highlight-style:` name that is not
/// a shipped palette. quarto-sass falls back to the default palette for such
/// a name without saying so; this makes the fallback loud (bd-0pic6 phase B —
/// same data-then-diagnostic split as the theme codes).
fn warn_unknown_highlight_styles(
    ctx: &mut StageContext,
    styles: [Option<&quarto_sass::HighlightStyle>; 2],
) {
    let mut warned: Vec<&str> = Vec::new();
    for style in styles.into_iter().flatten() {
        if quarto_sass::is_known_highlight_palette(&style.name)
            || warned.contains(&style.name.as_str())
        {
            continue;
        }
        warned.push(style.name.as_str());
        let mut builder =
            quarto_error_reporting::DiagnosticMessageBuilder::warning("Unknown highlight style")
                .with_code("Q-14-5")
                .problem(format!(
                    "`highlight-style: {}` does not name a highlight palette \
                     shipped with Quarto; the default palette is used instead.",
                    style.name
                ))
                .add_hint(format!(
                    "Available palettes: {}. Adaptive names resolve per theme \
                     variant; explicit `<name>-light` / `<name>-dark` forms \
                     are also accepted.",
                    quarto_sass::known_highlight_palettes().join(", ")
                ));
        if let Some(loc) = &style.location {
            builder = builder.with_location(loc.clone());
        }
        ctx.add_diagnostic(builder.build());
    }
}

/// Compile Quarto's reveal.js theme CSS. Native uses `grass` in-process (sync);
/// WASM uses the dart-sass JS bridge (async). This wrapper gives the reveal
/// branch one call site. See `quarto_sass::compile_reveal_theme_css`.
#[cfg(not(target_arch = "wasm32"))]
async fn compile_reveal(
    ctx: &StageContext,
    minified: bool,
    theme_layers: &[SassLayer],
    load_paths: &[PathBuf],
    highlight: &quarto_sass::RevealHighlightStyle,
) -> Result<String, quarto_sass::SassError> {
    quarto_sass::compile_reveal_theme_css(
        ctx.runtime.as_ref(),
        minified,
        theme_layers,
        load_paths,
        Some(highlight),
    )
}

#[cfg(target_arch = "wasm32")]
async fn compile_reveal(
    ctx: &StageContext,
    minified: bool,
    theme_layers: &[SassLayer],
    load_paths: &[PathBuf],
    highlight: &quarto_sass::RevealHighlightStyle,
) -> Result<String, quarto_sass::SassError> {
    quarto_sass::compile_reveal_theme_css(
        ctx.runtime.as_ref(),
        minified,
        theme_layers,
        load_paths,
        Some(highlight),
    )
    .await
}

/// Compile a (possibly themed) bundle plus an optional doc-derived
/// SassLayer. Native is sync (`grass`); WASM is async (dart-sass JS
/// bridge). This wrapper gives the stage a single call site.
#[cfg(not(target_arch = "wasm32"))]
async fn compile_with_doc_vars_via_runtime(
    ctx: &StageContext,
    theme_config: &ThemeConfig,
    theme_context: &ThemeContext<'_>,
    doc_vars: &SassLayer,
) -> Result<quarto_sass::SassOutput, quarto_sass::SassError> {
    let _ = ctx; // runtime is captured inside theme_context
    quarto_sass::compile_with_doc_vars(theme_config, theme_context, doc_vars)
}

#[cfg(target_arch = "wasm32")]
async fn compile_with_doc_vars_via_runtime(
    ctx: &StageContext,
    theme_config: &ThemeConfig,
    theme_context: &ThemeContext<'_>,
    doc_vars: &SassLayer,
) -> Result<quarto_sass::SassOutput, quarto_sass::SassError> {
    let _ = ctx; // runtime is captured inside theme_context
    quarto_sass::compile_with_doc_vars(theme_config, theme_context, doc_vars).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use crate::project::{DocumentInfo, ProjectContext};
    use crate::stage::DocumentAst;
    use quarto_pandoc_types::pandoc::Pandoc;
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValue, ConfigValueKind};
    use quarto_sass::ThemeSpec;
    use quarto_source_map::{SourceContext, SourceInfo};
    use quarto_system_runtime::TempDir;
    use std::sync::Arc;
    use yaml_rust2::Yaml;

    // ── Test helpers ─────────────────────────────────────────────────

    fn make_stage_context(runtime: Arc<dyn quarto_system_runtime::SystemRuntime>) -> StageContext {
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();
        StageContext::new(runtime, format, project, doc).unwrap()
    }

    /// Stage context for the reveal **preview** pseudo-format (`q2-slides`).
    /// Its `FormatIdentifier` is `Html` (see `format.rs`), so this exercises
    /// the divergence the reveal-branch gate must handle via
    /// `is_revealjs_target(target_format)` rather than the identifier.
    fn make_q2_slides_stage_context(
        runtime: Arc<dyn quarto_system_runtime::SystemRuntime>,
    ) -> StageContext {
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::resolve("q2-slides", &crate::early::EarlySettings::default()).unwrap();
        StageContext::new(runtime, format, project, doc).unwrap()
    }

    fn make_doc_ast(meta: ConfigValue) -> PipelineData {
        PipelineData::DocumentAst(DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        })
    }

    fn empty_meta() -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Map(vec![]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    fn meta_with_theme(theme: &str) -> ConfigValue {
        let theme_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String(theme.to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Metadata with the Q1 light/dark map form:
    /// `theme: {light: [<light>], dark: [<dark>]}` (bd-o76p01wb).
    fn meta_with_light_dark_theme(light: &str, dark: &str) -> ConfigValue {
        let list = |name: &str| ConfigValue {
            value: ConfigValueKind::Array(vec![ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String(name.to_string())),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            }]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let entry = |key: &str, value: ConfigValue| ConfigMapEntry {
            key: key.to_string(),
            key_source: SourceInfo::for_test(),
            value,
        };
        let theme_value = ConfigValue {
            value: ConfigValueKind::Map(vec![
                entry("light", list(light)),
                entry("dark", list(dark)),
            ]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        ConfigValue {
            value: ConfigValueKind::Map(vec![entry("theme", theme_value)]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Locate the (single) `css:theme:*` artifact stored by
    /// [`CompileThemeCssStage`] and return its content as a string.
    /// Phase 5 retires the singleton `"css:default"` key in favor
    /// of fingerprint-keyed artifacts.
    fn get_css_artifact(ctx: &StageContext) -> String {
        let entries: Vec<_> = ctx.artifacts.get_by_prefix("css:theme:");
        assert_eq!(
            entries.len(),
            1,
            "expected exactly one css:theme:* artifact, found {}",
            entries.len()
        );
        let artifact = entries[0].1;
        assert_eq!(artifact.scope, ArtifactScope::Project);
        String::from_utf8(artifact.content.clone()).expect("CSS should be valid UTF-8")
    }

    /// The dark-variant artifact (`css:theme-dark:*`). Note the key
    /// prefix deliberately does NOT match `css:theme:` — every
    /// existing light-only consumer keeps selecting the light variant
    /// untouched.
    fn get_dark_css_artifact(ctx: &StageContext) -> String {
        let entries: Vec<_> = ctx.artifacts.get_by_prefix("css:theme-dark:");
        assert_eq!(
            entries.len(),
            1,
            "expected exactly one css:theme-dark:* artifact, found {}",
            entries.len()
        );
        let artifact = entries[0].1;
        assert_eq!(artifact.scope, ArtifactScope::Project);
        String::from_utf8(artifact.content.clone()).expect("CSS should be valid UTF-8")
    }

    // ── Mock runtime ─────────────────────────────────────────────────

    struct MockRuntime;

    #[async_trait::async_trait]
    impl quarto_system_runtime::SystemRuntime for MockRuntime {
        fn file_read(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            Ok(vec![])
        }
        fn file_write(
            &self,
            _path: &std::path::Path,
            _contents: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn path_exists(
            &self,
            _path: &std::path::Path,
            _kind: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            Ok(true)
        }
        fn canonicalize(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(path.to_path_buf())
        }
        fn path_metadata(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
            unimplemented!()
        }
        fn file_copy(
            &self,
            _src: &std::path::Path,
            _dst: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn path_rename(
            &self,
            _old: &std::path::Path,
            _new: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn file_remove(&self, _path: &std::path::Path) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn dir_create(
            &self,
            _path: &std::path::Path,
            _recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn dir_remove(
            &self,
            _path: &std::path::Path,
            _recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn dir_list(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
            Ok(vec![])
        }
        fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(PathBuf::from("/"))
        }
        fn temp_dir(&self, _template: &str) -> quarto_system_runtime::RuntimeResult<TempDir> {
            Ok(TempDir::new(PathBuf::from("/nonexistent/q2-mock-temp-dir")))
        }
        fn exec_pipe(
            &self,
            _command: &str,
            _args: &[&str],
            _stdin: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            Ok(vec![])
        }
        fn exec_command(
            &self,
            _command: &str,
            _args: &[&str],
            _stdin: Option<&[u8]>,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
            Ok(quarto_system_runtime::CommandOutput {
                code: 0,
                stdout: vec![],
                stderr: vec![],
            })
        }
        fn env_get(&self, _name: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
            Ok(None)
        }
        fn env_all(
            &self,
        ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
        {
            Ok(std::collections::HashMap::new())
        }
        async fn fetch_url(
            &self,
            _url: &str,
        ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
            Err(quarto_system_runtime::RuntimeError::NotSupported(
                "mock".to_string(),
            ))
        }
        fn os_name(&self) -> &'static str {
            "mock"
        }
        fn arch(&self) -> &'static str {
            "mock"
        }
        fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
            Ok(0)
        }
        fn xdg_dir(
            &self,
            _kind: quarto_system_runtime::XdgDirKind,
            _subpath: Option<&std::path::Path>,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(PathBuf::from("/xdg"))
        }
        fn stdout_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn stderr_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
    }

    // ── Tests ────────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_no_theme_compiles_default_bootstrap() {
        // Q1 parity: when `theme:` is absent, compile the full Bootstrap +
        // Quarto customization layer. The old behavior (static 244-line
        // DEFAULT_CSS) is now gated behind the explicit `theme: none`
        // opt-out.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(empty_meta());
        let output = stage.run(input, &mut ctx).await.unwrap();
        assert!(output.into_document_ast().is_some());

        let css = get_css_artifact(&ctx);
        assert_ne!(
            css, DEFAULT_CSS,
            "missing theme must produce compiled Bootstrap, not static DEFAULT_CSS"
        );
        assert!(
            css.contains(".navbar"),
            "compiled default CSS should include Bootstrap .navbar rules"
        );
        assert!(
            css.contains(".btn"),
            "compiled default CSS should include Bootstrap .btn rules"
        );
    }

    #[tokio::test]
    async fn test_theme_none_preserves_static_default_css() {
        // `theme: none` is the explicit opt-out from Bootstrap — the stage
        // ships the lightweight static DEFAULT_CSS instead of compiling
        // anything.
        let runtime = Arc::new(MockRuntime);
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(meta_with_theme("none"));
        let output = stage.run(input, &mut ctx).await.unwrap();
        assert!(output.into_document_ast().is_some());

        let css = get_css_artifact(&ctx);
        assert_eq!(css, DEFAULT_CSS);
    }

    #[tokio::test]
    async fn test_builtin_theme_compiles_css() {
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(meta_with_theme("cosmo"));
        let output = stage.run(input, &mut ctx).await.unwrap();

        assert!(output.into_document_ast().is_some());

        let css = get_css_artifact(&ctx);
        // Should NOT be the static default
        assert_ne!(css, DEFAULT_CSS);
        // Should be real compiled Bootstrap CSS
        assert!(css.contains(".btn"), "compiled CSS should contain .btn");
        assert!(
            css.contains(".container"),
            "compiled CSS should contain .container"
        );
    }

    #[tokio::test]
    async fn default_theme_compiles_plain_bootstrap_without_warning() {
        // `theme: quarto-1-default` is plain Bootstrap, which Quarto 1
        // called `default` (GH #1036).
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        stage
            .run(make_doc_ast(meta_with_theme("quarto-1-default")), &mut ctx)
            .await
            .expect("`theme: quarto-1-default` must not fail the stage");

        let css = get_css_artifact(&ctx);
        assert_ne!(css, DEFAULT_CSS);
        assert!(css.contains(".btn"), "plain Bootstrap expected");
        assert!(
            ctx.diagnostics.is_empty(),
            "no diagnostics expected: {:?}",
            ctx.diagnostics
        );
    }

    #[tokio::test]
    async fn pandoc_theme_warns_and_compiles_plain_bootstrap() {
        // GH #1036: `theme: pandoc` is not implemented; the entry is
        // ignored (plain Bootstrap) with one Q-14-12 warning.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        stage
            .run(make_doc_ast(meta_with_theme("pandoc")), &mut ctx)
            .await
            .expect("`theme: pandoc` must not fail the stage");

        let css = get_css_artifact(&ctx);
        assert!(css.contains(".btn"), "plain Bootstrap expected");
        let codes: Vec<_> = ctx
            .diagnostics
            .iter()
            .filter_map(|d| d.code.as_deref())
            .collect();
        assert_eq!(codes, vec!["Q-14-12"], "diagnostics: {:?}", ctx.diagnostics);
    }

    #[tokio::test]
    async fn light_dark_theme_map_compiles_both_variants() {
        // bd-0pic6 phase A2: the Q1 `theme: {light: […], dark: […]}`
        // map form compiles BOTH variants — the light half into the
        // `css:theme:*` artifact, the dark half into `css:theme-dark:*`.
        // The interim Q-14-3 warning is retired: nothing is ignored.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(meta_with_light_dark_theme("cosmo", "darkly"));
        let output = stage
            .run(input, &mut ctx)
            .await
            .expect("light/dark map form must not fail the stage");
        assert!(output.into_document_ast().is_some());

        let css = get_css_artifact(&ctx);
        assert_ne!(
            css, DEFAULT_CSS,
            "light half must be compiled, not fallback"
        );
        assert!(
            css.contains(".btn"),
            "light half must produce real Bootstrap CSS"
        );
        assert!(
            css.contains("color-scheme:light") || css.contains("color-scheme: light"),
            "cosmo-based light variant must declare color-scheme light (D1a)"
        );

        let dark_css = get_dark_css_artifact(&ctx);
        assert!(
            dark_css.contains(".btn"),
            "dark half must produce real Bootstrap CSS"
        );
        assert!(
            dark_css.contains("color-scheme:dark") || dark_css.contains("color-scheme: dark"),
            "darkly-based dark variant must declare color-scheme dark (D1a)"
        );
        assert_ne!(css, dark_css, "the two variants must differ");

        assert!(
            !ctx.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("Q-14-3")),
            "Q-14-3 is retired: the dark half compiles, nothing is ignored; \
             diagnostics: {:?}",
            ctx.diagnostics
        );
    }

    #[tokio::test]
    async fn plain_theme_produces_no_dark_artifact() {
        // A non-map theme must not grow a dark artifact.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(meta_with_theme("cosmo"));
        stage.run(input, &mut ctx).await.unwrap();

        let _ = get_css_artifact(&ctx); // exactly one light artifact
        assert!(
            ctx.artifacts.get_by_prefix("css:theme-dark:").is_empty(),
            "plain theme must not produce a css:theme-dark:* artifact"
        );
    }

    #[tokio::test]
    async fn reveal_preview_delivers_compiled_theme_via_css_theme_artifact() {
        // L2.1 (bd-y259zb57): `q2 preview` of a `format: revealjs` deck runs the
        // `q2-slides` pseudo-format, whose `FormatIdentifier` is `Html`. The old
        // gate (`identifier == Revealjs`) therefore took the Bootstrap branch and
        // shipped Bootstrap CSS — so the preview never applied the Quarto reveal
        // theme (centered + uppercase stock defaults). The reveal branch must
        // fire for `q2-slides` and deliver the compiled reveal theme through the
        // standard `css:theme:<fp>` transport the SPA already consumes.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_q2_slides_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        // Empty metadata → the default reveal theme.
        let input = make_doc_ast(empty_meta());
        let output = stage.run(input, &mut ctx).await.unwrap();
        assert!(output.into_document_ast().is_some());

        // The theme is delivered via `css:theme:<fp>` (→ styles.css), the same
        // artifact + path the SPA's `Q2PreviewIframe`/`UPDATE_THEME` transport
        // reads — no preview-specific WASM plumbing required.
        let css = get_css_artifact(&ctx);
        assert!(
            css.contains(".reveal"),
            "preview must compile the reveal theme (scoped under .reveal), got Bootstrap?"
        );
        assert!(
            !css.contains(".navbar"),
            "preview reveal theme must NOT be Bootstrap (.navbar present)"
        );
        // Bug 1: the default reveal theme @imports Source Sans Pro from Google.
        assert!(
            css.contains("Source Sans Pro"),
            "compiled default reveal theme should reference Source Sans Pro"
        );

        // Preview ships ONLY the theme through `css:theme:` — it does not need
        // the linkable `css:revealjs:*` asset set (the SPA bundles reset/reveal/
        // quarto-reveal itself); that set is the render path's concern.
        assert!(
            ctx.artifacts.get_by_prefix("css:revealjs:").is_empty(),
            "preview should not register linkable css:revealjs:* assets"
        );
    }

    #[tokio::test]
    async fn test_cache_hit_skips_compilation() {
        // Use a NativeRuntime with a temp cache dir, pre-populate cache
        let temp = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(temp.path().to_path_buf()),
        );

        // First run: compiles and caches
        let mut ctx = make_stage_context(runtime.clone());
        let stage = CompileThemeCssStage::new();
        let input = make_doc_ast(meta_with_theme("cosmo"));
        stage.run(input, &mut ctx).await.unwrap();
        let first_css = get_css_artifact(&ctx);
        assert_ne!(first_css, DEFAULT_CSS);

        // Second run: should get same CSS from cache
        let mut ctx2 = make_stage_context(runtime);
        let input2 = make_doc_ast(meta_with_theme("cosmo"));
        stage.run(input2, &mut ctx2).await.unwrap();
        let second_css = get_css_artifact(&ctx2);

        assert_eq!(first_css, second_css);
    }

    #[tokio::test]
    async fn default_theme_compiles_once_without_a_runtime_cache() {
        // The hub renders on every keystroke, and a browser may have no
        // persistent cache, as here.
        let stage = CompileThemeCssStage::new();
        let mut css = Vec::new();
        let before = sass_perf_counters();
        for meta in [empty_meta(), meta_with_theme("clay")] {
            let mut ctx = make_stage_context(Arc::new(quarto_system_runtime::NativeRuntime::new()));
            stage.run(make_doc_ast(meta), &mut ctx).await.unwrap();
            css.push(get_css_artifact(&ctx));
        }
        assert_eq!(sass_perf_counters().compiles - before.compiles, 1);
        assert!(css[0].contains("Newsreader"));
        assert_eq!(css[0], css[1]);

        // Another theme is not served from it.
        let mut ctx = make_stage_context(Arc::new(quarto_system_runtime::NativeRuntime::new()));
        let meta = meta_with_theme("moss");
        stage.run(make_doc_ast(meta), &mut ctx).await.unwrap();
        assert_ne!(get_css_artifact(&ctx), css[0]);
    }

    #[tokio::test]
    async fn test_plain_bootstrap_path_writes_runtime_cache() {
        // After a successful first compile, the default-cache key and the
        // version sentinel should both be present in the runtime cache.
        // Proves the no-theme path routes through cache_set_lru +
        // ensure_namespace_version, so a cold-start second session will
        // find it.
        let temp = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(temp.path().to_path_buf()),
        );

        let mut ctx = make_stage_context(runtime.clone());
        let stage = CompileThemeCssStage::new();
        stage
            .run(make_doc_ast(meta_with_theme("quarto-1-default")), &mut ctx)
            .await
            .unwrap();

        // Default-key entry present after the compile.
        let cached =
            pollster::block_on(runtime.cache_get("sass", DEFAULT_CACHE_KEY_MINIFIED)).unwrap();
        assert!(
            cached.is_some(),
            "no-theme path should populate the default cache entry"
        );
        // Version sentinel written by the generational-purge helper.
        let version =
            pollster::block_on(runtime.cache_get("sass", quarto_system_runtime::CACHE_VERSION_KEY))
                .unwrap();
        assert_eq!(version.as_deref(), Some(sass_cache_version().as_slice()));
    }

    #[tokio::test]
    async fn test_plain_bootstrap_path_uses_cached_value_on_subsequent_run() {
        // Pre-populating the cache with a recognizable sentinel string
        // makes a second-run hit observable: the stage must return the
        // sentinel unchanged rather than recompiling.
        let temp = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(temp.path().to_path_buf()),
        );

        // Seed the namespace with the correct version and a sentinel entry.
        pollster::block_on(runtime.cache_set(
            "sass",
            quarto_system_runtime::CACHE_VERSION_KEY,
            &sass_cache_version(),
        ))
        .unwrap();
        // Seeded in the stored envelope form (empty import manifest:
        // the default bundle loads nothing through the runtime).
        const SENTINEL: &str = "/* cached sentinel */";
        pollster::block_on(quarto_system_runtime::cache_set_lru(
            runtime.as_ref(),
            "sass",
            DEFAULT_CACHE_KEY_MINIFIED,
            &encode_cache_value(&[], SENTINEL.as_bytes()),
            quarto_system_runtime::SASS_CACHE_BUDGET_BYTES,
        ))
        .unwrap();

        let mut ctx = make_stage_context(runtime.clone());
        let stage = CompileThemeCssStage::new();
        stage
            .run(make_doc_ast(meta_with_theme("quarto-1-default")), &mut ctx)
            .await
            .unwrap();

        let css = get_css_artifact(&ctx);
        assert_eq!(
            css, SENTINEL,
            "no-theme path must reuse the cached value instead of recompiling"
        );
    }

    #[tokio::test]
    async fn test_rust_side_change_invalidates_default_cache_via_build_id() {
        // Regression guard for the Phase 3 syntax-highlighting bug. The
        // original incident:
        //
        //   1. Old Quarto assembled default CSS without `highlight.scss`
        //      and stored it under `"default_minified"` in IndexedDB,
        //      with the namespace version sentinel set to
        //      `SCSS_RESOURCES_HASH` (hash of `.scss` files only).
        //   2. We changed `compile_default_css` (Rust) to also load
        //      `highlight_layer`. No `.scss` file changed, so
        //      `SCSS_RESOURCES_HASH` was identical across the upgrade.
        //   3. On next render, the generational purge compared the
        //      stored sentinel to the (unchanged) hash, saw a match,
        //      and left the stale entry in place. Users got served the
        //      pre-fix CSS missing the `.hl-*` rules.
        //
        // The fix is to key the generational purge on `CSS_BUILD_ID`
        // instead of `SCSS_RESOURCES_HASH`. `CSS_BUILD_ID` combines the
        // SCSS hash with a hash of every `.rs` file under
        // `crates/quarto-sass/src/`, so any Rust edit that could affect
        // the compiled CSS automatically bumps the sentinel and triggers
        // a namespace purge on next load. No manual version knob.
        //
        // This test simulates the same setup as the original incident:
        // a previous deploy's CSS cached under the current key, but
        // tagged with an OLD build-id. The generational purge must wipe
        // it on first load despite the cache key itself being
        // unchanged.
        let temp = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(temp.path().to_path_buf()),
        );

        pollster::block_on(runtime.cache_set(
            "sass",
            quarto_system_runtime::CACHE_VERSION_KEY,
            b"previous-deploy-build-id",
        ))
        .unwrap();
        const STALE: &str = "/* stale: pre-Rust-edit default CSS without .hl-* rules */";
        pollster::block_on(quarto_system_runtime::cache_set_lru(
            runtime.as_ref(),
            "sass",
            DEFAULT_CACHE_KEY_MINIFIED,
            STALE.as_bytes(),
            quarto_system_runtime::SASS_CACHE_BUDGET_BYTES,
        ))
        .unwrap();

        let mut ctx = make_stage_context(runtime.clone());
        let stage = CompileThemeCssStage::new();
        stage
            .run(make_doc_ast(empty_meta()), &mut ctx)
            .await
            .unwrap();

        // Build-id mismatch → namespace purged → stale entry gone →
        // stage recompiled. Output must be the new CSS, not the stale
        // sentinel, and must include the highlight-layer rules.
        let css = get_css_artifact(&ctx);
        assert_ne!(
            css, STALE,
            "stage must not serve stale CSS after a Rust-side change",
        );
        assert!(
            css.contains(".hl-keyword"),
            "recompiled default CSS must include .hl-* rules from highlight.scss",
        );

        // Version sentinel was rewritten to the current build-id.
        let version =
            pollster::block_on(runtime.cache_get("sass", quarto_system_runtime::CACHE_VERSION_KEY))
                .unwrap();
        assert_eq!(
            version.as_deref(),
            Some(sass_cache_version().as_slice()),
            "generational purge must rewrite the sentinel to the current CSS_BUILD_ID",
        );
    }

    #[tokio::test]
    async fn test_stale_generation_purges_old_default_entry() {
        // If a stored cache entry was produced for a different SCSS
        // generation (e.g., we bumped Bootstrap), the generational purge
        // must clear it on first use.
        let temp = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(temp.path().to_path_buf()),
        );

        // Seed with a stale version + a leftover stale entry.
        pollster::block_on(runtime.cache_set(
            "sass",
            quarto_system_runtime::CACHE_VERSION_KEY,
            b"stale-hash-from-an-older-quarto",
        ))
        .unwrap();
        pollster::block_on(runtime.cache_set(
            "sass",
            DEFAULT_CACHE_KEY_MINIFIED,
            b"/* stale css */",
        ))
        .unwrap();

        let mut ctx = make_stage_context(runtime.clone());
        let stage = CompileThemeCssStage::new();
        stage
            .run(make_doc_ast(empty_meta()), &mut ctx)
            .await
            .unwrap();

        // The stored CSS must NOT be the stale sentinel — the stage had to
        // recompile after the purge cleared it.
        let css = get_css_artifact(&ctx);
        assert_ne!(css, "/* stale css */");
        // Fresh compile produces real Bootstrap CSS.
        assert!(css.contains(".navbar"));
        // And the version sentinel was rewritten to the current hash.
        let version =
            pollster::block_on(runtime.cache_get("sass", quarto_system_runtime::CACHE_VERSION_KEY))
                .unwrap();
        assert_eq!(version.as_deref(), Some(sass_cache_version().as_slice()));
    }

    #[tokio::test]
    async fn test_invalid_theme_produces_loud_error() {
        // Q2 treats configuration errors as user-facing failures
        // rather than silently shipping DEFAULT_CSS. An unknown theme
        // name is a typo in the user's YAML and we want them to know.
        // This replaces the previous silent-fallback test that paired
        // with the now-removed swallow path.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(meta_with_theme("nonexistent"));
        let err = stage
            .run(input, &mut ctx)
            .await
            .expect_err("unknown theme should fail loudly");
        let msg = err.to_string();
        assert!(
            msg.to_lowercase().contains("nonexistent")
                || msg.to_lowercase().contains("unknown theme"),
            "error should mention the offending theme, got: {msg}"
        );
    }

    #[tokio::test]
    async fn test_null_theme_compiles_default_bootstrap() {
        // `theme: null` is treated identically to "theme absent": compile
        // the default Bootstrap + Quarto layer. (Historically this test
        // paired with MockRuntime and relied on compilation-failure fallback
        // producing DEFAULT_CSS; after the Q1-parity change it asserts the
        // real behavior on a real runtime.)
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        // theme: null
        let theme_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::Null),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };
        let meta = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let input = make_doc_ast(meta);
        stage.run(input, &mut ctx).await.unwrap();

        let css = get_css_artifact(&ctx);
        assert_ne!(
            css, DEFAULT_CSS,
            "null theme must compile default Bootstrap, not fall through to static CSS"
        );
        assert!(
            css.contains(".navbar"),
            "null-theme compiled CSS should include Bootstrap .navbar"
        );
    }

    /// Helper to create a theme array metadata (e.g., `theme: [cosmo, custom.scss]`)
    fn meta_with_theme_array(themes: &[&str]) -> ConfigValue {
        let items: Vec<ConfigValue> = themes
            .iter()
            .map(|s| ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String(s.to_string())),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            })
            .collect();

        let theme_value = ConfigValue {
            value: ConfigValueKind::Array(items),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Helper to create a doc_ast with a custom document path (for custom theme resolution)
    fn make_doc_ast_at(path: &str, meta: ConfigValue) -> PipelineData {
        PipelineData::DocumentAst(DocumentAst {
            path: PathBuf::from(path),
            ast: Pandoc {
                meta,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        })
    }

    /// Helper to create a stage context with a custom project dir
    fn make_stage_context_at(
        runtime: Arc<dyn quarto_system_runtime::SystemRuntime>,
        project_dir: &str,
    ) -> StageContext {
        let project = ProjectContext {
            dir: PathBuf::from(project_dir),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from(project_dir),

            ..Default::default()
        };
        let doc_path = format!("{}/test.qmd", project_dir);
        let doc = DocumentInfo::from_path(&doc_path);
        let format = Format::html();
        StageContext::new(runtime, format, project, doc).unwrap()
    }

    /// Like [`make_stage_context`], but with a specific project kind —
    /// the gate for the book-projects `book.scss` rules layer.
    fn make_stage_context_with_kind(
        runtime: Arc<dyn quarto_system_runtime::SystemRuntime>,
        kind: crate::project::ProjectKind,
    ) -> StageContext {
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig {
                project_kind: kind,
                ..Default::default()
            },
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();
        StageContext::new(runtime, format, project, doc).unwrap()
    }

    #[tokio::test]
    async fn book_project_compiles_book_scss_rules_into_theme_css() {
        // P4: Q1's `bookScssBundle()` ships `.sidebar-item .chapter-number
        // { color: $body-color; }` on every Bootstrap-based HTML page of a
        // book project. The port compiles the rule into the theme CSS
        // (as rules on the doc-vars layer), with `$body-color` resolved
        // by the surrounding Bootstrap compile — a hard compile error if
        // it ever stops resolving.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context_with_kind(runtime, crate::project::ProjectKind::Book);
        let stage = CompileThemeCssStage::new();
        stage
            .run(make_doc_ast(empty_meta()), &mut ctx)
            .await
            .unwrap();

        let css = get_css_artifact(&ctx);
        let Some(idx) = css.find(".sidebar-item .chapter-number") else {
            panic!(
                "book-project theme CSS must carry the book.scss rule: {}",
                &css[..css.len().min(500)]
            );
        };
        let window_end = (idx + 200).min(css.len());
        assert!(
            css[idx..window_end].contains("color:"),
            "the book rule must carry a resolved color declaration: {}",
            &css[idx..window_end]
        );
    }

    #[tokio::test]
    async fn non_book_project_does_not_gain_book_scss_rules() {
        // The rule is book-gated: an otherwise identical non-book compile
        // must not grow it (websites have `.sidebar-item` too, but no
        // decorated chapter numbers to color).
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();
        stage
            .run(make_doc_ast(empty_meta()), &mut ctx)
            .await
            .unwrap();

        let css = get_css_artifact(&ctx);
        assert!(
            !css.contains(".sidebar-item .chapter-number"),
            "non-book theme CSS must not gain the book.scss rule"
        );
    }

    #[tokio::test]
    async fn test_builtin_plus_custom_theme_array() {
        // Use the quarto-sass test fixture directory as the "document dir"
        let fixture_dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../quarto-sass/test-fixtures/custom");
        let fixture_dir = fixture_dir.canonicalize().unwrap();
        let doc_path = fixture_dir.join("test.qmd");

        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context_at(runtime, fixture_dir.to_str().unwrap());
        let stage = CompileThemeCssStage::new();

        // theme: [cosmo, override.scss]
        let meta = meta_with_theme_array(&["cosmo", "override.scss"]);
        let input = make_doc_ast_at(doc_path.to_str().unwrap(), meta);
        let output = stage.run(input, &mut ctx).await.unwrap();

        assert!(output.into_document_ast().is_some());

        let css = get_css_artifact(&ctx);
        // Should NOT be the static default
        assert_ne!(
            css, DEFAULT_CSS,
            "should compile themed CSS, not fall back to default"
        );
        // Should have Bootstrap classes (from cosmo)
        assert!(css.contains(".btn"), "compiled CSS should contain .btn");
        // Should have the custom rule from override.scss
        assert!(
            css.contains(".custom-rule"),
            "compiled CSS should contain .custom-rule from override.scss"
        );
    }

    // ── Compile failures are structured hard errors (bd-jsvetdea) ────

    /// A well-formed layered theme whose one variable breaks the
    /// Bootstrap grid arithmetic (`calc(... - 3em)` on a `rem` value
    /// makes grass raise "Incompatible units px and rem"). This is the
    /// bd-jsvetdea repro verbatim.
    const BAD_UNITS_SCSS: &str = "/*-- scss:defaults --*/\n$grid-body-width: 52rem;\n";

    /// A file that exists but has no `/*-- scss:... --*/` layer marker
    /// (bd-qmpygp02).
    const NO_MARKERS_SCSS: &str = ".plain-marker { color: #0a1b2c; }\n";

    /// Write theme files into a fresh temp dir; returns the guard and
    /// the canonical dir path (macOS `/tmp` is a symlink, and the stage
    /// resolves custom themes against the document dir).
    fn temp_theme_dir(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::TempDir::new().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        for (name, contents) in files {
            std::fs::write(dir.join(name), contents).unwrap();
        }
        (temp, dir)
    }

    /// `theme: {light: [..], dark: [..]}` with arbitrary lists on each
    /// side (the single-name helper above cannot express a custom
    /// entry in the dark half).
    fn meta_with_light_dark_theme_lists(light: &[&str], dark: &[&str]) -> ConfigValue {
        let list = |names: &[&str]| ConfigValue {
            value: ConfigValueKind::Array(
                names
                    .iter()
                    .map(|s| ConfigValue {
                        value: ConfigValueKind::scalar(Yaml::String(s.to_string())),
                        source_info: SourceInfo::for_test(),
                        merge_op: quarto_pandoc_types::MergeOp::Concat,
                    })
                    .collect(),
            ),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let entry = |key: &str, value: ConfigValue| ConfigMapEntry {
            key: key.to_string(),
            key_source: SourceInfo::for_test(),
            value,
        };
        let theme_value = ConfigValue {
            value: ConfigValueKind::Map(vec![
                entry("light", list(light)),
                entry("dark", list(dark)),
            ]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        ConfigValue {
            value: ConfigValueKind::Map(vec![entry("theme", theme_value)]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Unwrap a `PipelineError::Structured` carrying exactly one
    /// diagnostic with the given code; returns its rendered text.
    fn expect_structured(err: PipelineError, code: &str) -> String {
        match err {
            PipelineError::Structured(pe) => {
                assert_eq!(
                    pe.diagnostics.len(),
                    1,
                    "expected exactly one diagnostic, got {:?}",
                    pe.diagnostics
                );
                let d = &pe.diagnostics[0];
                assert_eq!(
                    d.code.as_deref(),
                    Some(code),
                    "diagnostic: {}",
                    d.to_text(None)
                );
                let opts = quarto_error_reporting::TextRenderOptions::default().hyperlinks(false);
                d.to_text_with_options(Some(&pe.source_context), &opts)
            }
            other => panic!("expected PipelineError::Structured, got: {other}"),
        }
    }

    fn assert_no_theme_artifacts(ctx: &StageContext) {
        assert!(
            ctx.artifacts.get_by_prefix("css:theme:").is_empty(),
            "a failed compile must not store a css:theme:* artifact"
        );
        assert!(
            ctx.artifacts.get_by_prefix("css:theme-dark:").is_empty(),
            "a failed compile must not store a css:theme-dark:* artifact"
        );
    }

    #[tokio::test]
    async fn test_theme_compile_error_is_structured_q146() {
        // bd-jsvetdea: before the fix the Err arm returned
        // Ok(DEFAULT_CSS) and the render reported success. A grass
        // failure with a user theme in the bundle must be a Q-14-6
        // hard error carrying the grass text.
        let (_temp, dir) = temp_theme_dir(&[("bad.scss", BAD_UNITS_SCSS)]);
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context_at(runtime, dir.to_str().unwrap());
        let stage = CompileThemeCssStage::new();

        let meta = meta_with_theme_array(&["cosmo", "bad.scss"]);
        let input = make_doc_ast_at(dir.join("test.qmd").to_str().unwrap(), meta);
        let err = stage
            .run(input, &mut ctx)
            .await
            .expect_err("a theme compile failure must fail the stage");

        let text = expect_structured(err, "Q-14-6");
        assert!(
            text.contains("Incompatible units px and rem"),
            "diagnostic must carry the grass message:\n{text}"
        );
        assert_no_theme_artifacts(&ctx);
    }

    #[tokio::test]
    async fn test_dark_variant_compile_error_is_structured_q146() {
        // The per-variant split (bd-0pic6 A2) used to ship *light*
        // DEFAULT_CSS under the dark key when the dark half failed.
        // A dark-half failure is the same hard error, and neither
        // variant's artifact is stored.
        let (_temp, dir) = temp_theme_dir(&[("bad.scss", BAD_UNITS_SCSS)]);
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context_at(runtime, dir.to_str().unwrap());
        let stage = CompileThemeCssStage::new();

        let meta = meta_with_light_dark_theme_lists(&["cosmo"], &["darkly", "bad.scss"]);
        let input = make_doc_ast_at(dir.join("test.qmd").to_str().unwrap(), meta);
        let err = stage
            .run(input, &mut ctx)
            .await
            .expect_err("a dark-variant compile failure must fail the stage");

        let text = expect_structured(err, "Q-14-6");
        assert!(
            text.contains("Incompatible units px and rem"),
            "diagnostic must carry the grass message:\n{text}"
        );
        assert_no_theme_artifacts(&ctx);
    }

    #[tokio::test]
    async fn test_theme_without_layer_markers_is_structured_q147() {
        // bd-qmpygp02: a theme file that exists but has no layer
        // markers was swallowed by the same Err arm. It is a Q-14-7
        // hard error naming the file.
        let (_temp, dir) = temp_theme_dir(&[("nomarkers.scss", NO_MARKERS_SCSS)]);
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context_at(runtime, dir.to_str().unwrap());
        let stage = CompileThemeCssStage::new();

        let meta = meta_with_theme_array(&["cosmo", "nomarkers.scss"]);
        let input = make_doc_ast_at(dir.join("test.qmd").to_str().unwrap(), meta);
        let err = stage
            .run(input, &mut ctx)
            .await
            .expect_err("a theme file without layer markers must fail the stage");

        let text = expect_structured(err, "Q-14-7");
        assert!(
            text.contains("nomarkers.scss"),
            "diagnostic must name the offending file:\n{text}"
        );
        assert_no_theme_artifacts(&ctx);
    }

    fn make_builtin_config(theme: &str, minified: bool) -> ThemeConfig {
        let spec = ThemeSpec::parse(theme).unwrap();
        ThemeConfig {
            themes: vec![spec],
            minified,
            ..ThemeConfig::default_bootstrap()
        }
    }

    fn make_custom_config(path: &str, minified: bool) -> ThemeConfig {
        ThemeConfig {
            themes: vec![ThemeSpec::Custom(PathBuf::from(path))],
            minified,
            ..ThemeConfig::default_bootstrap()
        }
    }

    #[test]
    fn test_cache_key_deterministic() {
        let runtime = MockRuntime;
        let config = make_builtin_config("cosmo", true);
        let ctx = ThemeContext::new(PathBuf::from("/project"), &runtime);
        let key1 = cache_key(&config, &ctx, &runtime, &SassLayer::default()).unwrap();
        let key2 = cache_key(&config, &ctx, &runtime, &SassLayer::default()).unwrap();
        assert_eq!(key1, key2);
        // SHA-256 hex should be 64 chars
        assert_eq!(key1.len(), 64);
    }

    #[test]
    fn test_cache_key_differs_for_minified() {
        let runtime = MockRuntime;
        let config_min = make_builtin_config("cosmo", true);
        let config_nomin = make_builtin_config("cosmo", false);
        let ctx = ThemeContext::new(PathBuf::from("/project"), &runtime);
        let key_min = cache_key(&config_min, &ctx, &runtime, &SassLayer::default()).unwrap();
        let key_nomin = cache_key(&config_nomin, &ctx, &runtime, &SassLayer::default()).unwrap();
        assert_ne!(key_min, key_nomin);
    }

    #[test]
    fn test_cache_key_differs_for_different_themes() {
        let runtime = MockRuntime;
        let config_cosmo = make_builtin_config("cosmo", true);
        let config_darkly = make_builtin_config("darkly", true);
        let ctx = ThemeContext::new(PathBuf::from("/project"), &runtime);
        let key1 = cache_key(&config_cosmo, &ctx, &runtime, &SassLayer::default()).unwrap();
        let key2 = cache_key(&config_darkly, &ctx, &runtime, &SassLayer::default()).unwrap();
        assert_ne!(key1, key2);
    }

    /// Two *different* files with identical contents must keep
    /// distinct keys: `a/theme.scss` and `b/theme.scss` can both say
    /// `@import "_colors"` and mean different partials. The partials
    /// are validated through the cached value's manifest (bd-m3hga05o),
    /// so this is no longer load-bearing for correctness, but the
    /// (normalized) path keeps the two entries apart without a manifest
    /// read. MockRuntime returns empty bytes for every read, so only the
    /// path differs.
    #[test]
    fn test_cache_key_distinct_files_with_same_content_stay_distinct() {
        let runtime = MockRuntime;
        let config_a = make_custom_config("a/theme.scss", true);
        let config_b = make_custom_config("b/theme.scss", true);
        let ctx = ThemeContext::new(PathBuf::from("/project"), &runtime);
        let key_a = cache_key(&config_a, &ctx, &runtime, &SassLayer::default()).unwrap();
        let key_b = cache_key(&config_b, &ctx, &runtime, &SassLayer::default()).unwrap();
        assert_ne!(key_a, key_b);
    }

    /// bd-79c4do6g: the metadata merge rewrites a project-level
    /// `theme: [theme.scss]` to a document-relative spelling per
    /// document (`../theme.scss`, `../../theme.scss`, …), and the key
    /// used to hash that spelling verbatim — one cache entry per
    /// document directory for one file (97 % miss rate on the Connect
    /// docs). The *same file* reached from different document dirs
    /// must produce *one* key.
    #[test]
    fn test_cache_key_same_file_from_different_document_dirs() {
        let runtime = MockRuntime;
        let cases = [
            ("/project", "theme.scss"),
            ("/project/a", "../theme.scss"),
            ("/project/a/b", "../../theme.scss"),
            ("/project/a/b", "./../../theme.scss"),
        ];
        let keys: Vec<String> = cases
            .iter()
            .map(|(doc_dir, spelling)| {
                let ctx = ThemeContext::new(PathBuf::from(doc_dir), &runtime);
                let config = make_custom_config(spelling, true);
                cache_key(&config, &ctx, &runtime, &SassLayer::default()).unwrap()
            })
            .collect();
        for (i, key) in keys.iter().enumerate() {
            assert_eq!(
                key, &keys[0],
                "spelling {:?} from {:?} must share the root spelling's key",
                cases[i].1, cases[i].0
            );
        }
    }

    #[test]
    fn test_cache_key_custom_file_different_content() {
        // Create a runtime that returns different content for different files
        struct ContentRuntime;
        #[async_trait::async_trait]
        impl quarto_system_runtime::SystemRuntime for ContentRuntime {
            fn file_read(
                &self,
                path: &std::path::Path,
            ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
                // Return content based on filename
                Ok(path.to_string_lossy().as_bytes().to_vec())
            }
            fn file_write(
                &self,
                _path: &std::path::Path,
                _contents: &[u8],
            ) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
            fn path_exists(
                &self,
                _path: &std::path::Path,
                _kind: Option<quarto_system_runtime::PathKind>,
            ) -> quarto_system_runtime::RuntimeResult<bool> {
                Ok(true)
            }
            fn canonicalize(
                &self,
                path: &std::path::Path,
            ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
                Ok(path.to_path_buf())
            }
            fn path_metadata(
                &self,
                _path: &std::path::Path,
            ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata>
            {
                unimplemented!()
            }
            fn file_copy(
                &self,
                _src: &std::path::Path,
                _dst: &std::path::Path,
            ) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
            fn path_rename(
                &self,
                _old: &std::path::Path,
                _new: &std::path::Path,
            ) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
            fn file_remove(
                &self,
                _path: &std::path::Path,
            ) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
            fn dir_create(
                &self,
                _path: &std::path::Path,
                _recursive: bool,
            ) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
            fn dir_remove(
                &self,
                _path: &std::path::Path,
                _recursive: bool,
            ) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
            fn dir_list(
                &self,
                _path: &std::path::Path,
            ) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
                Ok(vec![])
            }
            fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
                Ok(PathBuf::from("/"))
            }
            fn temp_dir(&self, _template: &str) -> quarto_system_runtime::RuntimeResult<TempDir> {
                Ok(TempDir::new(PathBuf::from("/nonexistent/q2-mock-temp-dir")))
            }
            fn exec_pipe(
                &self,
                _command: &str,
                _args: &[&str],
                _stdin: &[u8],
            ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
                Ok(vec![])
            }
            fn exec_command(
                &self,
                _command: &str,
                _args: &[&str],
                _stdin: Option<&[u8]>,
            ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput>
            {
                Ok(quarto_system_runtime::CommandOutput {
                    code: 0,
                    stdout: vec![],
                    stderr: vec![],
                })
            }
            fn env_get(&self, _name: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
                Ok(None)
            }
            fn env_all(
                &self,
            ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
            {
                Ok(std::collections::HashMap::new())
            }
            async fn fetch_url(
                &self,
                _url: &str,
            ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
                Err(quarto_system_runtime::RuntimeError::NotSupported(
                    "mock".to_string(),
                ))
            }
            fn os_name(&self) -> &'static str {
                "mock"
            }
            fn arch(&self) -> &'static str {
                "mock"
            }
            fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
                Ok(0)
            }
            fn xdg_dir(
                &self,
                _kind: quarto_system_runtime::XdgDirKind,
                _subpath: Option<&std::path::Path>,
            ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
                Ok(PathBuf::from("/xdg"))
            }
            fn stdout_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
            fn stderr_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
                Ok(())
            }
        }

        // Same file path but runtime returns path-based content
        let runtime = ContentRuntime;
        let config = make_custom_config("theme.scss", true);
        let ctx = ThemeContext::new(PathBuf::from("/project"), &runtime);
        let key1 = cache_key(&config, &ctx, &runtime, &SassLayer::default()).unwrap();

        // Same config, same runtime → same key (deterministic)
        let key2 = cache_key(&config, &ctx, &runtime, &SassLayer::default()).unwrap();
        assert_eq!(key1, key2);
    }

    // === Phase 5 Decision 9: theme fingerprinting ===

    /// Plan test 15a: identical CSS bytes produce identical
    /// fingerprints across calls.
    #[test]
    fn fingerprint_stable_for_identical_inputs() {
        let css = "body { color: red; }";
        let fp1 = theme_fingerprint(css);
        let fp2 = theme_fingerprint(css);
        assert_eq!(fp1, fp2);
        assert_eq!(fp1.len(), THEME_FINGERPRINT_LEN);
    }

    /// Plan test 15b: different CSS outputs produce different
    /// fingerprints (collision-resistance sanity).
    #[test]
    fn fingerprint_differs_for_different_themes() {
        let cosmo_like = ".btn-primary { background: #2780e3; }";
        let darkly_like = ".btn-primary { background: #375a7f; }";
        assert_ne!(
            theme_fingerprint(cosmo_like),
            theme_fingerprint(darkly_like)
        );
    }

    /// Plan test 15c: adding additional rules (analogous to a
    /// user SCSS layer added on top of `cosmo`) changes the
    /// fingerprint. Demonstrates that the fingerprint reacts to
    /// any output change without needing to enumerate every
    /// possible input source.
    #[test]
    fn fingerprint_differs_for_added_scss_layer() {
        let base = ".btn { padding: 0.5rem; }";
        let with_layer = ".btn { padding: 0.5rem; } .custom-rule { color: rebeccapurple; }";
        assert_ne!(theme_fingerprint(base), theme_fingerprint(with_layer));
    }

    /// Plan test 15d: under content-based fingerprinting, two
    /// inputs that produce *byte-equal* CSS outputs (e.g. SCSS
    /// pipelines that canonicalize whitespace, list ordering,
    /// or selector ordering) get the same fingerprint regardless
    /// of how the input differed. This is the key property that
    /// makes the dedup work in practice without a brittle
    /// per-input canonicalization layer.
    #[test]
    fn fingerprint_input_canonicalization() {
        // Whatever upstream did to produce these strings, if both
        // emerge byte-identical from the SCSS pipeline, the
        // fingerprint must agree.
        let a = ".btn{color:red}";
        let b = ".btn{color:red}";
        assert_eq!(theme_fingerprint(a), theme_fingerprint(b));
    }

    /// Sanity: the artifact key/path helper produces the
    /// documented namespace + filename shape (Decision 5) and
    /// honors the single-doc flattening rule (Decision 10).
    #[test]
    fn theme_artifact_key_and_path_shape() {
        let (key_w, path_w) = theme_artifact_key_and_path("abc123", false);
        assert_eq!(key_w, "css:theme:abc123");
        assert_eq!(path_w, PathBuf::from("quarto/quarto-theme-abc123.css"));

        let (key_s, path_s) = theme_artifact_key_and_path("abc123", true);
        assert_eq!(
            key_s, "css:theme:abc123",
            "key is fingerprint-derived in both modes",
        );
        assert_eq!(
            path_s,
            PathBuf::from("styles.css"),
            "single-doc path is the bare styles.css for byte-identity",
        );
    }

    #[test]
    fn test_cache_key_builtin_no_file_reads() {
        // Built-in themes should not cause file reads. MockRuntime returns
        // Ok(vec![]) for file_read, but we verify the key is valid and
        // doesn't depend on file content.
        let runtime = MockRuntime;
        let config = make_builtin_config("cosmo", true);
        let ctx = ThemeContext::new(PathBuf::from("/project"), &runtime);
        let key = cache_key(&config, &ctx, &runtime, &SassLayer::default()).unwrap();
        assert_eq!(key.len(), 64); // SHA-256 hex
    }

    // ── Phase 2 of bd-k8y0: doc-derived SCSS variables seam ──────────

    /// Build a `website.sidebar:` ConfigValue with the given style as a
    /// single-sidebar list. Used by the doc-vars + stage-level tests.
    fn meta_with_website_sidebar_style(style: &str) -> ConfigValue {
        // Inner sidebar object: { id: "guide", style: "<style>" }
        let style_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String(style.to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let id_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String("guide".to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let sidebar_obj = ConfigValue {
            value: ConfigValueKind::Map(vec![
                ConfigMapEntry {
                    key: "id".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: id_value,
                },
                ConfigMapEntry {
                    key: "style".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: style_value,
                },
            ]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        // website.sidebar = [ sidebar_obj ]
        let sidebar_array = ConfigValue {
            value: ConfigValueKind::Array(vec![sidebar_obj]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let mut meta = empty_meta();
        meta.insert_path(&["website", "sidebar"], sidebar_array);
        meta
    }

    #[test]
    fn doc_scss_layer_empty_meta_is_empty() {
        let layer = derive_doc_scss_layer(&empty_meta());
        assert!(
            layer.is_empty(),
            "empty metadata should produce an empty SassLayer"
        );
    }

    /// Build metadata with a top-level scalar entry.
    fn meta_with_scalar(key: &str, value: Yaml) -> ConfigValue {
        let mut meta = empty_meta();
        meta.insert_path(
            &[key],
            ConfigValue {
                value: ConfigValueKind::scalar(value),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
        );
        meta
    }

    #[test]
    fn doc_scss_layer_code_block_bg_and_color_strings() {
        // Q1 parity: `code-block-bg` / `code-block-color` document
        // metadata land as unconditional assignments at the top of the
        // defaults band, beating any highlight palette's `!default`
        // (the one-line escape hatch from the palette-wins policy —
        // bd-hl-theme-translator-2mdgh4k6).
        let mut meta = meta_with_scalar("code-block-bg", Yaml::String("#f5f5f6".to_string()));
        meta.insert_path(
            &["code-block-color"],
            ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String("#333334".to_string())),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
        );
        let layer = derive_doc_scss_layer(&meta);
        assert!(
            layer.defaults.contains("$code-block-bg: #f5f5f6;"),
            "got: {:?}",
            layer.defaults
        );
        assert!(
            layer.defaults.contains("$code-block-color: #333334;"),
            "got: {:?}",
            layer.defaults
        );
        assert!(
            !layer.defaults.contains("!default"),
            "doc-vars assignments must be unconditional, got: {:?}",
            layer.defaults
        );
    }

    #[test]
    fn doc_scss_layer_code_block_bg_boolean() {
        // `code-block-bg: false` disables the background;
        // `code-block-bg: true` restores the theme-derived default.
        // Both flow through as SCSS booleans (the `@if $code-block-bg`
        // / `type_of == color` branches in _bootstrap-rules.scss).
        let layer = derive_doc_scss_layer(&meta_with_scalar("code-block-bg", Yaml::Boolean(false)));
        assert!(
            layer.defaults.contains("$code-block-bg: false;"),
            "got: {:?}",
            layer.defaults
        );
        let layer = derive_doc_scss_layer(&meta_with_scalar("code-block-bg", Yaml::Boolean(true)));
        assert!(
            layer.defaults.contains("$code-block-bg: true;"),
            "got: {:?}",
            layer.defaults
        );
    }

    #[test]
    fn doc_scss_layer_code_block_bg_unsafe_value_skipped() {
        // A value that could smuggle SCSS syntax is dropped rather
        // than spliced into the stylesheet.
        let layer = derive_doc_scss_layer(&meta_with_scalar(
            "code-block-bg",
            Yaml::String("#fff; } body { display: none".to_string()),
        ));
        assert!(
            !layer.defaults.contains("code-block-bg"),
            "unsafe value must be skipped, got: {:?}",
            layer.defaults
        );
    }

    #[test]
    fn doc_scss_layer_docked_sidebar_emits_border_true() {
        let meta = meta_with_website_sidebar_style("docked");
        let layer = derive_doc_scss_layer(&meta);
        assert!(
            layer.defaults.contains("$sidebar-border: true;"),
            "docked sidebar should emit `$sidebar-border: true;`, got defaults: {:?}",
            layer.defaults
        );
        // Must NOT have `!default` — Q1 emits unconditional assignments
        // so they win against the framework's `false !default`.
        assert!(
            !layer.defaults.contains("!default"),
            "doc-vars assignments must be unconditional (no !default), got: {:?}",
            layer.defaults
        );
    }

    #[test]
    fn doc_scss_layer_floating_sidebar_emits_border_false() {
        let meta = meta_with_website_sidebar_style("floating");
        let layer = derive_doc_scss_layer(&meta);
        assert!(
            layer.defaults.contains("$sidebar-border: false;"),
            "floating sidebar should emit `$sidebar-border: false;`, got defaults: {:?}",
            layer.defaults
        );
    }

    /// The flag written for a sidebar that takes the page background.
    const SIDEBAR_BG_AS_PAGE: &str = "$sidebar-bg-as-page: true;";

    /// `meta` with a `website.navbar` added.
    fn with_navbar(mut meta: ConfigValue) -> ConfigValue {
        meta.insert_path(
            &["website", "navbar"],
            ConfigValue::new_map(vec![], SourceInfo::for_test()),
        );
        meta
    }

    /// `meta` with `background:` set on its first sidebar.
    fn with_sidebar_background(mut meta: ConfigValue, color: &str) -> ConfigValue {
        let mut sidebars = meta
            .get_path(&["website", "sidebar"])
            .and_then(|s| s.as_array())
            .map(|a| a.to_vec())
            .unwrap();
        sidebars[0].insert_path(
            &["background"],
            ConfigValue::new_string(color, SourceInfo::for_test()),
        );
        meta.insert_path(
            &["website", "sidebar"],
            ConfigValue::new_array(sidebars, SourceInfo::for_test()),
        );
        meta
    }

    // Quarto 1's sidebar background (`format-html-scss.ts`, the
    // `sidebar.style === "floating" || navbar` branch), one test per case.
    // Measured on Quarto 1.9.38: floating -> page background; docked with
    // no navbar -> `$light`; either style with a navbar -> page background.

    #[test]
    fn doc_scss_layer_floating_sidebar_takes_the_page_background() {
        let layer = derive_doc_scss_layer(&meta_with_website_sidebar_style("floating"));
        assert!(
            layer.defaults.contains(SIDEBAR_BG_AS_PAGE),
            "got: {:?}",
            layer.defaults
        );
    }

    #[test]
    fn doc_scss_layer_docked_sidebar_without_navbar_keeps_the_default_background() {
        let layer = derive_doc_scss_layer(&meta_with_website_sidebar_style("docked"));
        assert!(
            !layer.defaults.contains("$sidebar-bg-as-page"),
            "a docked sidebar with no navbar keeps the framework's `$light` panel, got: {:?}",
            layer.defaults
        );
    }

    #[test]
    fn doc_scss_layer_sidebar_beside_a_navbar_takes_the_page_background() {
        for style in ["docked", "floating"] {
            let layer = derive_doc_scss_layer(&with_navbar(meta_with_website_sidebar_style(style)));
            assert!(
                layer.defaults.contains(SIDEBAR_BG_AS_PAGE),
                "{style} sidebar beside a navbar, got: {:?}",
                layer.defaults
            );
        }
    }

    #[test]
    fn doc_scss_layer_explicit_sidebar_background_is_left_alone() {
        let layer = derive_doc_scss_layer(&with_sidebar_background(
            meta_with_website_sidebar_style("floating"),
            "dark",
        ));
        assert!(
            !layer.defaults.contains("$sidebar-bg-as-page"),
            "an explicit `background:` is the author's choice, got: {:?}",
            layer.defaults
        );
    }

    /// Build a `website.sidebar:` ConfigValue with `style` AND an
    /// explicit `border:` boolean. Used to test the Q1 override:
    /// `sidebar.border` wins over the implicit `style == docked` default.
    fn meta_with_website_sidebar_style_and_border(style: &str, border: bool) -> ConfigValue {
        let style_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String(style.to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let border_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::Boolean(border)),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let id_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String("guide".to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let sidebar_obj = ConfigValue {
            value: ConfigValueKind::Map(vec![
                ConfigMapEntry {
                    key: "id".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: id_value,
                },
                ConfigMapEntry {
                    key: "style".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: style_value,
                },
                ConfigMapEntry {
                    key: "border".to_string(),
                    key_source: SourceInfo::for_test(),
                    value: border_value,
                },
            ]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let sidebar_array = ConfigValue {
            value: ConfigValueKind::Array(vec![sidebar_obj]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let mut meta = empty_meta();
        meta.insert_path(&["website", "sidebar"], sidebar_array);
        meta
    }

    #[test]
    fn doc_scss_layer_explicit_border_true_overrides_floating_default() {
        // Floating sidebars default to no border, but `border: true`
        // forces it on. This is the Q1 override path.
        let meta = meta_with_website_sidebar_style_and_border("floating", true);
        let layer = derive_doc_scss_layer(&meta);
        assert!(
            layer.defaults.contains("$sidebar-border: true;"),
            "explicit `border: true` must win over `style: floating`, got defaults: {:?}",
            layer.defaults
        );
    }

    #[test]
    fn doc_scss_layer_explicit_border_false_overrides_docked_default() {
        // Docked sidebars default to border on, but `border: false` suppresses.
        let meta = meta_with_website_sidebar_style_and_border("docked", false);
        let layer = derive_doc_scss_layer(&meta);
        assert!(
            layer.defaults.contains("$sidebar-border: false;"),
            "explicit `border: false` must win over `style: docked`, got defaults: {:?}",
            layer.defaults
        );
    }

    /// bd-jjep / bd-telo — the doc-vars seam also accepts a top-level
    /// `sidebar:` (not just nested `website.sidebar`), matching the
    /// resolver path used by `SidebarGenerateTransform` and
    /// `resolve_sidebar_membership`. Without this, the SCSS variables
    /// would diverge from the rendered sidebar.
    #[test]
    fn doc_scss_layer_top_level_sidebar_picks_up_style() {
        // Same shape as `meta_with_website_sidebar_style("docked")`,
        // but stored at the top level instead of under `website:`.
        let style_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String("docked".to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let sidebar_obj = ConfigValue {
            value: ConfigValueKind::Map(vec![ConfigMapEntry {
                key: "style".to_string(),
                key_source: SourceInfo::for_test(),
                value: style_value,
            }]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let sidebar_array = ConfigValue {
            value: ConfigValueKind::Array(vec![sidebar_obj]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let mut meta = empty_meta();
        meta.insert_path(&["sidebar"], sidebar_array);

        let layer = derive_doc_scss_layer(&meta);
        assert!(
            layer.defaults.contains("$sidebar-border: true;"),
            "top-level docked sidebar should emit `$sidebar-border: true;`, got defaults: {:?}",
            layer.defaults
        );
    }

    #[tokio::test]
    async fn stage_omits_sidebar_border_rule_when_docked_overrides_to_false() {
        // End-to-end: an explicit `border: false` on a docked sidebar
        // must suppress the rule, even though the implicit default would
        // emit it.
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(meta_with_website_sidebar_style_and_border("docked", false));
        stage.run(input, &mut ctx).await.unwrap();

        let css = get_css_artifact(&ctx);
        assert!(
            !has_sidebar_border_rule(&css),
            "explicit `border: false` must suppress the sidebar-border rule"
        );
    }

    /// Does the compiled CSS carry the `$sidebar-border` separator rule?
    ///
    /// Detects the rule by its `border-right` declaration, not by its
    /// selector. bd-26bf3j1y added a second rule on a selector that
    /// *contains* `.sidebar.sidebar-navigation:not(.rollup)` (the
    /// sidebar background, `nav.`-prefixed), so a bare substring search
    /// for the selector no longer distinguishes the two.
    fn has_sidebar_border_rule(css: &str) -> bool {
        let needle = ".sidebar.sidebar-navigation:not(.rollup)";
        let mut from = 0;
        while let Some(rel) = css[from..].find(needle) {
            let at = from + rel;
            let body_end = css[at..].find('}').map_or(css.len(), |i| at + i);
            if css[at..body_end].contains("border-right") {
                return true;
            }
            from = at + needle.len();
        }
        false
    }

    /// End-to-end stage test for Phase 2 of bd-k8y0: a document whose
    /// merged metadata declares a docked website sidebar should produce
    /// theme CSS that includes the sidebar-border rule.
    #[tokio::test]
    async fn stage_emits_sidebar_border_rule_for_docked_sidebar() {
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(meta_with_website_sidebar_style("docked"));
        stage.run(input, &mut ctx).await.unwrap();

        let css = get_css_artifact(&ctx);
        assert!(
            has_sidebar_border_rule(&css),
            "stage CSS for a docked sidebar must include the sidebar-border rule"
        );
        let idx = css
            .find(".sidebar.sidebar-navigation:not(.rollup){border-right")
            .or_else(|| css.find(".sidebar.sidebar-navigation:not(.rollup) {"))
            .unwrap();
        let tail = &css[idx..idx.saturating_add(400).min(css.len())];
        assert!(
            tail.contains("border-right:1px solid") || tail.contains("border-right: 1px solid"),
            "rule must declare border-right:1px solid, got: {}",
            tail
        );
        assert!(tail.contains("!important"), "rule must carry !important");
    }

    /// Sanity: a doc with NO website sidebar must NOT emit the
    /// sidebar-border rule. Guards against accidentally hardcoding.
    #[tokio::test]
    async fn stage_does_not_emit_sidebar_border_rule_for_plain_doc() {
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
            Arc::new(quarto_system_runtime::NativeRuntime::new());
        let mut ctx = make_stage_context(runtime);
        let stage = CompileThemeCssStage::new();

        let input = make_doc_ast(empty_meta());
        stage.run(input, &mut ctx).await.unwrap();

        let css = get_css_artifact(&ctx);
        assert!(
            !has_sidebar_border_rule(&css),
            "plain doc (no website sidebar) must not emit sidebar-border rule"
        );
    }

    /// Cache-correctness: two docs whose only difference is sidebar
    /// style must produce DIFFERENT CSS — i.e. the cache key must
    /// distinguish them. Without this, the no-theme path's fixed
    /// `default_minified` key would alias them and the second doc
    /// would get the first doc's CSS.
    #[tokio::test]
    async fn stage_distinguishes_docked_vs_floating_in_cache() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(temp.path().to_path_buf()),
        );
        let stage = CompileThemeCssStage::new();

        // First: docked
        let mut ctx_d = make_stage_context(runtime.clone());
        stage
            .run(
                make_doc_ast(meta_with_website_sidebar_style("docked")),
                &mut ctx_d,
            )
            .await
            .unwrap();
        let css_docked = get_css_artifact(&ctx_d);

        // Second: floating, same project/runtime — must NOT alias
        let mut ctx_f = make_stage_context(runtime);
        stage
            .run(
                make_doc_ast(meta_with_website_sidebar_style("floating")),
                &mut ctx_f,
            )
            .await
            .unwrap();
        let css_floating = get_css_artifact(&ctx_f);

        assert_ne!(
            css_docked, css_floating,
            "docked and floating sidebars must produce different CSS — cache aliasing!"
        );
        assert!(
            has_sidebar_border_rule(&css_docked),
            "docked CSS should have the rule"
        );
        assert!(
            !has_sidebar_border_rule(&css_floating),
            "floating CSS should NOT have the rule"
        );
    }

    // ── bd-m3hga05o: imported partials must invalidate the cache ─────

    /// A custom theme that reaches a colour through `@import`; the
    /// partial is the only file that changes between runs.
    const IMPORTING_THEME_SCSS: &str = "/*-- scss:defaults --*/\n@import \"colors\";\n\n/*-- scss:rules --*/\n.partial-guard { color: $partial-fg; }\n";

    /// Run the stage once against `dir/test.qmd` with `theme: [theme.scss]`
    /// and return the compiled CSS.
    async fn compile_importing_theme(
        runtime: &Arc<dyn quarto_system_runtime::SystemRuntime>,
        dir: &std::path::Path,
    ) -> Result<String, PipelineError> {
        let mut ctx = make_stage_context_at(runtime.clone(), dir.to_str().unwrap());
        let stage = CompileThemeCssStage::new();
        let input = make_doc_ast_at(
            dir.join("test.qmd").to_str().unwrap(),
            meta_with_theme_array(&["theme.scss"]),
        );
        stage.run(input, &mut ctx).await?;
        Ok(get_css_artifact(&ctx))
    }

    /// The cache key hashes only the top-level theme file, so editing a
    /// partial it `@import`s used to serve the previous compile's CSS
    /// until the user deleted `.quarto/cache/sass` by hand. The second
    /// run must see the partial's new colour.
    #[tokio::test]
    async fn test_editing_an_imported_partial_invalidates_the_cache() {
        let (_guard, dir) = temp_theme_dir(&[
            ("theme.scss", IMPORTING_THEME_SCSS),
            ("_colors.scss", "$partial-fg: #123457;\n"),
        ]);
        let cache = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(cache.path().to_path_buf()),
        );

        let first = compile_importing_theme(&runtime, &dir).await.unwrap();
        assert!(
            first.contains("#123457"),
            "first compile must carry the partial's colour"
        );

        std::fs::write(dir.join("_colors.scss"), "$partial-fg: #abcdef;\n").unwrap();
        let second = compile_importing_theme(&runtime, &dir).await.unwrap();
        assert!(
            second.contains("#abcdef"),
            "editing the imported partial must miss the cache and recompile; got the stale colour"
        );
        assert!(!second.contains("#123457"));

        // Unchanged inputs still hit: same CSS, and the entry was
        // overwritten under the same key rather than added beside it.
        let third = compile_importing_theme(&runtime, &dir).await.unwrap();
        assert_eq!(second, third);
        let entries: Vec<String> = std::fs::read_dir(cache.path().join("sass"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n != "_lru_index" && n != "_version")
            .collect();
        assert_eq!(
            entries.len(),
            1,
            "the top-level key is unchanged, so the edit overwrites one entry; got {entries:?}"
        );
    }

    /// Deleting a partial the cached compile depended on must not serve
    /// the cached CSS either: the recompile fails the way a fresh
    /// render would.
    #[tokio::test]
    async fn test_removing_an_imported_partial_invalidates_the_cache() {
        let (_guard, dir) = temp_theme_dir(&[
            ("theme.scss", IMPORTING_THEME_SCSS),
            ("_colors.scss", "$partial-fg: #123457;\n"),
        ]);
        let cache = tempfile::TempDir::new().unwrap();
        let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> = Arc::new(
            quarto_system_runtime::NativeRuntime::with_cache_dir(cache.path().to_path_buf()),
        );
        compile_importing_theme(&runtime, &dir).await.unwrap();

        std::fs::remove_file(dir.join("_colors.scss")).unwrap();
        let result = compile_importing_theme(&runtime, &dir).await;
        assert!(
            result.is_err(),
            "with the partial gone the theme no longer compiles; a cache hit would hide that"
        );
    }

    // ── Cache-value envelope (manifest + CSS) ────────────────────────

    #[test]
    fn test_cache_envelope_round_trips_manifest_and_css() {
        let manifest = vec![
            ManifestEntry {
                path: "_colors.scss".to_string(),
                sha256: "ab".repeat(32),
            },
            ManifestEntry {
                path: "sub/_more.scss".to_string(),
                sha256: "cd".repeat(32),
            },
        ];
        let css = ".x{color:#123457}\n/* not a header: q2-sass-cache-v1 */";
        let bytes = encode_cache_value(&manifest, css.as_bytes());
        let (decoded_manifest, decoded_css) = decode_cache_value(&bytes).expect("decodes");
        assert_eq!(decoded_manifest, manifest);
        assert_eq!(decoded_css, css.as_bytes());
    }

    #[test]
    fn test_cache_envelope_empty_manifest_round_trips() {
        let css = b"body{margin:0}";
        let bytes = encode_cache_value(&[], css);
        let (manifest, decoded_css) = decode_cache_value(&bytes).expect("decodes");
        assert!(manifest.is_empty());
        assert_eq!(decoded_css, css);
    }

    /// A pre-envelope entry (raw CSS bytes) or garbage must read as a
    /// miss, never as CSS with an empty manifest.
    #[test]
    fn test_cache_envelope_rejects_legacy_and_malformed_values() {
        assert!(decode_cache_value(b"body{margin:0}").is_none());
        assert!(decode_cache_value(b"").is_none());
        assert!(decode_cache_value(b"q2-sass-cache-v1\nnot json\nbody{}").is_none());
        assert!(
            decode_cache_value(b"q2-sass-cache-v1\n[]").is_none(),
            "missing CSS separator"
        );
    }

    /// Manifest validation re-reads every listed file through the
    /// runtime: current when all hashes match, stale on any mismatch or
    /// unreadable file.
    #[test]
    fn test_manifest_validation_against_runtime_contents() {
        let (_guard, dir) =
            temp_theme_dir(&[("_colors.scss", "$c: red;"), ("_sizes.scss", "$s: 1px;")]);
        let rt = quarto_system_runtime::NativeRuntime::new();
        let colors = dir.join("_colors.scss");
        let sizes = dir.join("_sizes.scss");

        let current = build_manifest(&rt, &[colors.clone(), sizes.clone()]);
        assert_eq!(current.len(), 2);
        assert_eq!(current[0].path, quarto_util::to_forward_slashes(&colors));
        assert_eq!(current[0].sha256, sha256_hex(b"$c: red;"));
        assert!(manifest_is_current(&rt, &current));

        let mut edited = current.clone();
        edited[1].sha256 = sha256_hex(b"$s: 2px;");
        assert!(
            !manifest_is_current(&rt, &edited),
            "a changed hash is stale"
        );

        let mut missing = current.clone();
        missing.push(ManifestEntry {
            path: quarto_util::to_forward_slashes(&dir.join("_gone.scss")),
            sha256: sha256_hex(b""),
        });
        assert!(
            !manifest_is_current(&rt, &missing),
            "an unreadable file is stale"
        );

        assert!(
            manifest_is_current(&rt, &[]),
            "an empty manifest is trivially current"
        );

        // An edit on disk is what a lookup must notice.
        std::fs::write(&sizes, "$s: 2px;").unwrap();
        assert!(!manifest_is_current(&rt, &current));
        assert!(manifest_is_current(&rt, &edited));
    }

    /// Embedded resources never enter the manifest: they are covered by
    /// `SCSS_RESOURCES_HASH` in the key, and the runtime cannot read
    /// them back.
    #[test]
    fn test_build_manifest_skips_embedded_resource_paths() {
        let rt = MockRuntime;
        let manifest = build_manifest(
            &rt,
            &[
                PathBuf::from(format!(
                    "{}/bootstrap/scss/_variables.scss",
                    quarto_sass::RESOURCE_PATH_PREFIX
                )),
                PathBuf::from("_colors.scss"),
            ],
        );
        let paths: Vec<&str> = manifest.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, vec!["_colors.scss"]);
    }
}
