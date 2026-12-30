/*
 * wasm-quarto-hub-client
 * Copyright (c) 2025 Posit, PBC
 *
 * WASM client for quarto-hub web frontend.
 * Provides VFS management and document rendering capabilities.
 */

// C stdlib shims for wasm32 (malloc, fprintf, snprintf, etc.) are provided
// by the wasm-c-shim crate. The extern crate ensures it's linked even though
// no Rust code references it — the symbols are consumed by C code at link time.
#[cfg(target_arch = "wasm32")]
extern crate wasm_c_shim;

use wasm_c_shim::LuaThrow;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use quarto_core::overlay_runtime::RenderOverlay;
use quarto_core::pipeline::render_qmd_to_preview_ast_with_capture;
use quarto_core::project::drafts::RenderAudience;
use quarto_core::project::render_scripts::RenderHost;
use quarto_core::{
    render_qmd_to_html, BinaryDependencies, DocumentInfo, Format, HtmlRenderConfig, ProjectConfig,
    ProjectContext, QuartoError, RenderContext, RenderOptions, ResourceResolverContext,
};
use quarto_error_reporting::{
    diagnostic_to_json, with_source_file, DiagnosticMessage, JsonDiagnostic, JsonPass1Failure,
};
use quarto_pandoc_types::ConfigValue;
use quarto_sass::{
    compile_theme_css, ThemeConfig, ThemeContext, BOOTSTRAP_RESOURCES, RESOURCE_PATH_PREFIX,
};
use quarto_source_map::SourceContext;
use quarto_system_runtime::{SystemRuntime, WasmRuntime};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

// Global runtime instance for VFS operations.
// Stored as Arc so it can be shared with the rendering pipeline.
static RUNTIME: OnceLock<Arc<WasmRuntime>> = OnceLock::new();

/// Get a reference to the global VFS runtime for direct method calls.
fn get_runtime() -> &'static WasmRuntime {
    get_runtime_arc()
}

/// Get a clone of the global VFS runtime as `Arc<dyn SystemRuntime>`
/// for passing into the rendering pipeline.
fn get_runtime_arc() -> &'static Arc<WasmRuntime> {
    RUNTIME.get_or_init(|| {
        let runtime = WasmRuntime::new();
        // Populate VFS with embedded Bootstrap SCSS resources
        populate_vfs_with_embedded_resources(&runtime);
        Arc::new(runtime)
    })
}

/// The runtime for one render: the global VFS runtime wrapped in `overlay`
/// when there is one (format-resolution epic FR12). Every wasm render entry
/// that creates a render's runtime calls this once, before its first
/// `ProjectContext::discover`, and hands the result down; nothing below an
/// entry wraps again. `None` is the global runtime itself.
fn render_runtime(overlay: Option<&Arc<RenderOverlay>>) -> Arc<dyn SystemRuntime> {
    let base = Arc::clone(get_runtime_arc()) as Arc<dyn SystemRuntime>;
    match overlay {
        Some(overlay) => overlay.apply(base),
        None => base,
    }
}

/// Populate the VFS with embedded resources.
///
/// This makes the following available in the VFS:
/// - Bootstrap 5.3.1 SCSS files under `/__quarto_resources__/bootstrap/scss/`
/// - Built-in extensions under `/__quarto_resources__/extensions/`
/// - Vendored extension-subtree payloads under
///   `/__quarto_resources__/extension-subtrees/`
fn populate_vfs_with_embedded_resources(runtime: &WasmRuntime) {
    // Bootstrap SCSS resources
    let prefix = format!("{}/bootstrap/scss", RESOURCE_PATH_PREFIX);
    for file_path in BOOTSTRAP_RESOURCES.file_paths() {
        let vfs_path = format!("{}/{}", prefix, file_path);
        if let Some(content) = BOOTSTRAP_RESOURCES.read(Path::new(file_path)) {
            runtime.add_file(Path::new(&vfs_path), content.to_vec());
        }
    }

    // Built-in extensions
    populate_builtin_extensions(runtime);

    // Vendored extension-subtree payloads (bd-13gnwplg's extension-subtree
    // infrastructure): orange-book and julia-engine, one per-subtree
    // `_extensions/` dir each — see `populate_extension_subtrees`.
    populate_extension_subtrees(runtime);
}

/// Populate the VFS with built-in extensions from the embedded directory.
fn populate_builtin_extensions(runtime: &WasmRuntime) {
    use include_dir::Dir;

    static EXTENSIONS_DIR: &Dir = &quarto_resources::EXTENSIONS_DIR;

    let prefix = format!("{}/extensions", RESOURCE_PATH_PREFIX);
    populate_dir_recursive(runtime, EXTENSIONS_DIR, &prefix);
}

/// Populate the VFS with vendored extension-subtree payloads. Mirrors
/// [`populate_builtin_extensions`], but embeds **per-subtree `_extensions/`
/// dirs only** — never the whole vendored repo (its tests/CI config would
/// bloat the WASM blob; see `resources/extension-subtrees/README.md`).
///
/// One static per entry in
/// [`quarto_core::extension::EXTENSION_SUBTREE_NAMES`], which is also what
/// `builtin_extension_subtree_roots` reads on this target — keep the two in
/// sync when adding a subtree.
fn populate_extension_subtrees(runtime: &WasmRuntime) {
    use include_dir::Dir;

    // orange-book (quarto_core::extension::EXTENSION_SUBTREE_NAMES[0])
    static ORANGE_BOOK_SUBTREE_DIR: &Dir =
        &quarto_resources::EXTENSION_SUBTREES_ORANGE_BOOK_EXTENSIONS_DIR;
    let orange_book_prefix = format!(
        "{}/extension-subtrees/orange-book/_extensions",
        RESOURCE_PATH_PREFIX
    );
    populate_dir_recursive(runtime, ORANGE_BOOK_SUBTREE_DIR, &orange_book_prefix);

    // julia-engine (quarto_core::extension::EXTENSION_SUBTREE_NAMES[1])
    static JULIA_ENGINE_SUBTREE_DIR: &Dir =
        &quarto_resources::EXTENSION_SUBTREES_JULIA_ENGINE_EXTENSIONS_DIR;
    let julia_engine_prefix = format!(
        "{}/extension-subtrees/julia-engine/_extensions",
        RESOURCE_PATH_PREFIX
    );
    populate_dir_recursive(runtime, JULIA_ENGINE_SUBTREE_DIR, &julia_engine_prefix);
}

/// Recursively add all files from an embedded directory to the VFS.
fn populate_dir_recursive(runtime: &WasmRuntime, dir: &include_dir::Dir<'_>, prefix: &str) {
    for file in dir.files() {
        let vfs_path = format!("{}/{}", prefix, file.path().display());
        runtime.add_file(Path::new(&vfs_path), file.contents().to_vec());
    }
    for subdir in dir.dirs() {
        populate_dir_recursive(runtime, subdir, prefix);
    }
}

#[wasm_bindgen(start)]
pub fn init() {
    // NOTE: we deliberately do NOT install `quarto-error-catalog` here. The
    // catalog only supplies docs URLs / titles, and the WASM render bridge
    // never surfaces them — the `JsonDiagnostic` wire shape has no `docs_url`
    // field, so diagnostics flow out code-only regardless. Installing it would
    // `include_str!` the 46 KB `error_catalog.json` (plus provider code) into
    // the bundle, pushing the WASM past hub-client's 35 MiB PWA precache limit
    // (`vite.config.ts` `maximumFileSizeToCacheInBytes`) for zero functional
    // gain. This is a legitimate "embedder installs nothing → EmptyCatalog"
    // choice in the cross-package error-code discipline. The native `q2`
    // binary, which has no bundle constraint, does install it. If the preview
    // ever needs docs URLs, add a `docs_url` field to `JsonDiagnostic`, install
    // here, and raise the precache limit deliberately.

    // Install console_error_panic_hook as the base, then wrap it to
    // filter out expected Lua control-flow panics (see `LuaThrow` above).
    // Without this wrapper, every pcall-caught Lua error would leave a
    // full panic stack trace in console.error.
    //
    // See claude-notes/plans/2026-04-16-suppress-lua-panic-noise.md
    console_error_panic_hook::set_once();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.payload().downcast_ref::<LuaThrow>().is_some() {
            return;
        }
        default_hook(info);
    }));
}

/// Basic unwind test — no Lua, just catch_unwind.
#[wasm_bindgen]
pub fn test_unwind() -> String {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        panic!("test panic");
    })) {
        Ok(()) => "no panic (unexpected)".to_string(),
        Err(_) => "caught panic successfully".to_string(),
    }
}

/// Test function: create a Lua VM and run a simple script.
/// Returns the result string or an error message.
#[wasm_bindgen]
pub fn test_lua(script: &str) -> String {
    pampa::lua_wasm_test(script)
}

/// Test entry point: validates that mlua's `async` feature works on wasm32.
/// Returns "ok:async_result" on success or "error:<msg>" on failure.
#[wasm_bindgen]
pub async fn test_lua_async() -> String {
    pampa::lua_wasm_async_test().await
}

/// Test entry point for Phase 3 of syntax highlighting — consumed by
/// `hub-client/tests/wasm-highlight.vitest.ts`. Not used in production.
///
/// Calls through to `quarto_highlight::highlight()`, which is the same
/// `Registry::global().highlight()` → `tree_sitter_highlight::Highlighter`
/// path the native CLI uses. The return value is the JSON triple-array
/// encoding that ends up in the `data-hl-spans` attribute, so if this
/// matches the native golden output for the same `(class, source)`
/// input, the native and WASM highlight paths are equivalent.
///
/// Returns:
///   - `Ok(Some(json))` when the class resolves to a built-in grammar
///     and highlighting succeeds;
///   - `Ok(None)` when the class is not registered (matches native
///     fall-through behavior);
///   - `Err(msg)` if the underlying Highlighter errored — propagated
///     back to JS as a thrown exception via wasm-bindgen.
#[wasm_bindgen]
pub fn quarto_highlight_for_test(
    language_class: &str,
    source: &str,
) -> Result<Option<String>, JsValue> {
    quarto_highlight::highlight(language_class, source)
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

// ============================================================================
// USER-GRAMMAR BRIDGE (Phase 4.3)
// ============================================================================

/// JS-interop user-grammar provider. JS constructs one of these via
/// `new JsUserGrammars()`, registers highlight callbacks per language
/// class via `register(class, fn)`, and hands the handle to
/// `render_qmd` (or the test-only `quarto_highlight_with_user_for_test`).
///
/// The registered callback has signature
///   `(class: string, source: string) => string | null | undefined`
/// where the return value is either the JSON triple-array encoding
/// expected in `data-hl-spans` or a nullish value meaning "no spans to
/// emit for this input" (maps to `Ok(None)` on the Rust side).
#[wasm_bindgen]
pub struct JsUserGrammars {
    grammars: std::collections::HashMap<String, js_sys::Function>,
}

#[wasm_bindgen]
impl JsUserGrammars {
    #[wasm_bindgen(constructor)]
    pub fn new() -> JsUserGrammars {
        JsUserGrammars {
            grammars: std::collections::HashMap::new(),
        }
    }

    /// Register a highlight callback for a given language class. If a
    /// callback was already registered for `language_class`, it is
    /// replaced — this matches the "user grammar wins on collision"
    /// semantics of the native loader.
    pub fn register(&mut self, language_class: &str, highlight_fn: js_sys::Function) {
        self.grammars
            .insert(language_class.to_string(), highlight_fn);
    }
}

impl Default for JsUserGrammars {
    fn default() -> Self {
        Self::new()
    }
}

impl quarto_highlight::UserGrammarProvider for JsUserGrammars {
    fn contains(&self, class: &str) -> bool {
        self.grammars.contains_key(class)
    }

    fn highlight(
        &mut self,
        class: &str,
        source: &str,
    ) -> Result<Option<String>, quarto_highlight::HighlightError> {
        let Some(func) = self.grammars.get(class) else {
            return Ok(None);
        };
        let this = JsValue::NULL;
        let result = func
            .call2(&this, &JsValue::from_str(class), &JsValue::from_str(source))
            .map_err(|e| {
                // JS exceptions are not convertible to Display directly;
                // extract a reasonable message via JSON.stringify fallback.
                let msg = js_sys::JSON::stringify(&e)
                    .map(|s| s.as_string().unwrap_or_else(|| "<unstringifiable>".into()))
                    .unwrap_or_else(|_| "<unknown JS error>".into());
                quarto_highlight::HighlightError::Provider(format!(
                    "JS user-grammar callback for `{}` threw: {}",
                    class, msg
                ))
            })?;

        if result.is_null() || result.is_undefined() {
            return Ok(None);
        }
        match result.as_string() {
            Some(json) => Ok(Some(json)),
            None => Err(quarto_highlight::HighlightError::Provider(format!(
                "JS user-grammar callback for `{}` returned non-string non-null: {:?}",
                class, result
            ))),
        }
    }
}

/// Test entry point for Phase 4.3 — consumed by
/// `hub-client/src/services/userGrammarBridge.wasm.test.ts`.
///
/// Calls the bridge's `UserGrammarProvider::highlight` directly. Unlike
/// the full `render_qmd` path, this does no AST walking — it's the
/// narrowest verification that the JS callback is invoked correctly
/// and its return value flows back through wasm-bindgen as expected.
#[wasm_bindgen]
pub fn quarto_highlight_with_user_for_test(
    language_class: &str,
    source: &str,
    user: &mut JsUserGrammars,
) -> Result<Option<String>, JsValue> {
    use quarto_highlight::UserGrammarProvider;
    if user.contains(language_class) {
        user.highlight(language_class, source)
            .map_err(|e| JsValue::from_str(&e.to_string()))
    } else {
        Ok(None)
    }
}

// ============================================================================
// RESPONSE TYPES
// ============================================================================

#[derive(Serialize, Deserialize)]
struct VfsResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
}

impl VfsResponse {
    fn ok() -> String {
        serde_json::to_string(&VfsResponse {
            success: true,
            error: None,
            files: None,
            content: None,
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&VfsResponse {
            success: false,
            error: Some(msg.to_string()),
            files: None,
            content: None,
        })
        .unwrap()
    }

    fn with_files(paths: Vec<String>) -> String {
        serde_json::to_string(&VfsResponse {
            success: true,
            error: None,
            files: Some(paths),
            content: None,
        })
        .unwrap()
    }

    fn with_content(text: String) -> String {
        serde_json::to_string(&VfsResponse {
            success: true,
            error: None,
            files: None,
            content: Some(text),
        })
        .unwrap()
    }
}

// ============================================================================
// VFS MANAGEMENT API
// ============================================================================

/// Add a text file to the virtual filesystem.
///
/// # Arguments
/// * `path` - File path (e.g., "index.qmd" or "chapters/intro.qmd")
/// * `content` - File content as UTF-8 string
///
/// # Returns
/// JSON: `{ "success": true }` or `{ "success": false, "error": "..." }`
#[wasm_bindgen]
pub fn vfs_add_file(path: &str, content: &str) -> String {
    get_runtime().add_file(Path::new(path), content.as_bytes().to_vec());
    VfsResponse::ok()
}

/// Add a binary file to the virtual filesystem.
///
/// # Arguments
/// * `path` - File path
/// * `content` - File content as bytes (Uint8Array from JS)
///
/// # Returns
/// JSON: `{ "success": true }` or `{ "success": false, "error": "..." }`
#[wasm_bindgen]
pub fn vfs_add_binary_file(path: &str, content: &[u8]) -> String {
    get_runtime().add_file(Path::new(path), content.to_vec());
    VfsResponse::ok()
}

/// Remove a file from the virtual filesystem.
///
/// # Arguments
/// * `path` - File path to remove
///
/// # Returns
/// JSON: `{ "success": true }` or `{ "success": false, "error": "File not found" }`
#[wasm_bindgen]
pub fn vfs_remove_file(path: &str) -> String {
    if get_runtime().remove_file(Path::new(path)) {
        VfsResponse::ok()
    } else {
        VfsResponse::error("File not found")
    }
}

/// List all files in the virtual filesystem.
///
/// # Returns
/// JSON: `{ "success": true, "files": ["path1", "path2", ...] }`
#[wasm_bindgen]
pub fn vfs_list_files() -> String {
    let files = get_runtime().list_files();
    let paths: Vec<String> = files
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    VfsResponse::with_files(paths)
}

/// Clear user files from the virtual filesystem.
///
/// This clears project files while preserving embedded resources
/// (Bootstrap SCSS files under `/__quarto_resources__/`).
///
/// # ⚠️  Session-teardown only
///
/// **Do not call between renders.** Phase 9 (hub-client project
/// rendering) makes the VFS load-bearing across renders:
/// `WebsiteProjectType::post_render` flushes Project-scoped
/// artifacts (theme CSS, shared JS) to
/// `/.quarto/project-artifacts/...`, and the iframe post-processor
/// reads those entries back from VFS by absolute path. Clearing
/// mid-session loses these artifacts and breaks the next preview
/// (broken `<link rel="stylesheet">` to theme CSS, missing
/// quarto-nav JS).
///
/// Safe call sites: session disconnect, project switch, end-to-end
/// test teardown. See
/// `claude-notes/plans/2026-04-27-websites-phase-9.md` §Decision 7.
///
/// # Returns
/// JSON: `{ "success": true }`
#[wasm_bindgen]
pub fn vfs_clear() -> String {
    get_runtime().clear_user_files(RESOURCE_PATH_PREFIX);
    VfsResponse::ok()
}

/// Set runtime metadata for the configuration merge pipeline.
///
/// Runtime metadata is merged as the highest-precedence layer, above project,
/// directory, and document metadata. This allows the host environment to inject
/// settings like `format.html.source-location: full` for scroll sync.
///
/// # Arguments
/// * `yaml` - YAML string with metadata to inject, or empty string to clear
///
/// # Returns
/// JSON: `{ "success": true }` or `{ "success": false, "error": "..." }`
///
/// # Example
///
/// ```javascript
/// vfs_set_runtime_metadata("format:\n  html:\n    source-location: full\n");
/// ```
#[wasm_bindgen]
pub fn vfs_set_runtime_metadata(yaml: &str) -> String {
    if yaml.is_empty() {
        get_runtime().set_runtime_metadata(None);
        return VfsResponse::ok();
    }

    match serde_yaml::from_str::<serde_json::Value>(yaml) {
        Ok(value) => {
            if value.is_object() {
                get_runtime().set_runtime_metadata(Some(value));
                VfsResponse::ok()
            } else {
                VfsResponse::error("Runtime metadata must be a YAML mapping")
            }
        }
        Err(e) => VfsResponse::error(&format!("Failed to parse YAML: {}", e)),
    }
}

/// Get the current runtime metadata.
///
/// # Returns
/// JSON: `{ "success": true, "content": "..." }` with YAML string,
/// or `{ "success": true, "content": null }` if no metadata is set
#[wasm_bindgen]
pub fn vfs_get_runtime_metadata() -> String {
    match get_runtime().get_runtime_metadata() {
        Some(value) => match serde_yaml::to_string(&value) {
            Ok(yaml) => VfsResponse::with_content(yaml),
            Err(e) => VfsResponse::error(&format!("Failed to serialize metadata: {}", e)),
        },
        None => serde_json::to_string(&serde_json::json!({
            "success": true,
            "content": null
        }))
        .unwrap(),
    }
}

/// Read a text file from the virtual filesystem.
///
/// # Arguments
/// * `path` - File path to read
///
/// # Returns
/// JSON: `{ "success": true, "content": "..." }` or `{ "success": false, "error": "..." }`
#[wasm_bindgen]
pub fn vfs_read_file(path: &str) -> String {
    let runtime = get_runtime();

    match runtime.file_read(Path::new(path)) {
        Ok(content) => match String::from_utf8(content) {
            Ok(text) => VfsResponse::with_content(text),
            Err(_) => VfsResponse::error("File is not valid UTF-8"),
        },
        Err(e) => VfsResponse::error(&format!("Failed to read file: {}", e)),
    }
}

/// Read a binary file from the virtual filesystem.
///
/// Returns the content as base64-encoded string, suitable for data URLs.
///
/// # Arguments
/// * `path` - File path to read
///
/// # Returns
/// JSON: `{ "success": true, "content": "<base64>" }` or `{ "success": false, "error": "..." }`
#[wasm_bindgen]
pub fn vfs_read_binary_file(path: &str) -> String {
    use base64::Engine;
    let runtime = get_runtime();

    match runtime.file_read(Path::new(path)) {
        Ok(content) => {
            let base64_content = base64::engine::general_purpose::STANDARD.encode(&content);
            VfsResponse::with_content(base64_content)
        }
        Err(e) => VfsResponse::error(&format!("Failed to read file: {}", e)),
    }
}

// ============================================================================
// DIAGNOSTIC TYPES FOR JSON TRANSPORT
// ============================================================================
//
// The JSON wire shape (`JsonDiagnostic`, `JsonDiagnosticDetail`,
// `JsonPass1Failure`) plus the per-diagnostic `diagnostic_to_json`
// helper and the `with_source_file` tagger now live in
// `quarto_error_reporting::json`, shared with `quarto-preview`'s
// server-side diagnostics endpoint (bd-b9kzg). Local helpers that
// build on those primitives stay below.

/// Convert a list of [`FileFailure`]s into wire-shape
/// [`JsonPass1Failure`]s, attaching structured diagnostics when
/// the failure came from a [`ParseError`](quarto_core::error::ParseError).
/// Used to surface non-active-page Pass-1 failures to the
/// hub-client overlay (bd-rqba).
fn pass1_failures_to_json(
    failures: &[quarto_core::project::orchestrator::FileFailure],
) -> Vec<JsonPass1Failure> {
    failures
        .iter()
        .map(|failure| {
            let source_file = failure.input.to_string_lossy().into_owned();
            let diagnostics = match &failure.source_context {
                Some(ctx) => diagnostics_to_json(&failure.diagnostics, ctx)
                    .into_iter()
                    .map(|d| with_source_file(d, source_file.clone()))
                    .collect(),
                None => Vec::new(),
            };
            JsonPass1Failure::new(source_file, failure.error.clone(), diagnostics)
        })
        .collect()
}

/// Convert a slice of DiagnosticMessages to JsonDiagnostics.
fn diagnostics_to_json(diags: &[DiagnosticMessage], ctx: &SourceContext) -> Vec<JsonDiagnostic> {
    diags.iter().map(|d| diagnostic_to_json(d, ctx)).collect()
}

// ============================================================================
// RENDERING API
// ============================================================================

/// `skip_serializing_if` predicate for the default-false `is_slides` flag.
fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Serialize, Default)]
struct RenderResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// Rendered HTML for the active page. Populated by the
    /// HTML-pipeline branch (single-doc and project-active),
    /// `None` for q2-preview / error responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    html: Option<String>,
    /// Serialized Pandoc AST JSON for the q2-preview format.
    /// Populated by the q2-preview pipeline branch (added in a
    /// later commit), `None` for HTML / error responses. The JS
    /// layer dispatches on which of `html` / `ast_json` is
    /// present.
    #[serde(skip_serializing_if = "Option::is_none")]
    ast_json: Option<String>,
    /// The format the render actually ran with — `Format::target_format`
    /// after detection and any `prefer_preview_format` substitution
    /// (e.g. `q2-preview` for a document with no `format:` key rendered
    /// with the knob on; `q2-html-render` or `pdf` for a render that
    /// came back as `html`). Lets a host explain *why* a response
    /// carries `html` rather than `ast_json` (bd-kltzdhle, D5) without
    /// re-parsing the front matter in JS. `None` on error responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    /// True when `ast_json` is a `format: revealjs` deck (preview
    /// pseudo-format `q2-slides`). The SPA renders the section AST with a
    /// reveal shell (`.reveal/.slides` + reveal.js) instead of the plain
    /// q2-preview html mirror. Absent (false) for ordinary q2-preview.
    #[serde(skip_serializing_if = "is_false")]
    is_slides: bool,
    /// Untransformed Pandoc AST JSON — the `qmd_to_pandoc` output
    /// captured immediately after `ParseDocumentStage`, before any
    /// `AstTransformsStage`. Populated alongside `ast_json` for capture-armed
    /// q2-preview renders; `None` for capture-off, HTML, and error responses.
    /// Round-tripped to the frontend as the baseline for
    /// `apply_node_edit` (target-incremental-writes Phase 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    untransformed_ast_json: Option<String>,
    /// Structured diagnostics (errors) with line/column information for Monaco.
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostics: Option<Vec<JsonDiagnostic>>,
    /// Structured warnings with line/column information for Monaco.
    #[serde(skip_serializing_if = "Option::is_none")]
    warnings: Option<Vec<JsonDiagnostic>>,
    /// Pass-1 failures for project files other than the active
    /// page (bd-rqba). Carries the structured parse diagnostic so
    /// the overlay can show "about.qmd had a parse error" with
    /// line/column rather than the misleading
    /// "Sidebar references missing document information for 'about.qmd'" alone.
    /// Decision D1: dedicated field — engine policy-free, consumer
    /// chooses strict vs lenient.
    #[serde(skip_serializing_if = "Option::is_none")]
    pass1_failures: Option<Vec<JsonPass1Failure>>,
    /// Compiled theme CSS fingerprint (Plan 2A item 11). Pulled from
    /// the `css:theme:<fingerprint>` artifact key produced by
    /// `CompileThemeCssStage`. The hub-client iframe wrapper uses
    /// this to dedupe theme CSS posts: if the fingerprint hasn't
    /// changed, the parent skips the blob-URL re-mint cycle.
    /// `None` for renders that produced no theme artifact (q2-debug,
    /// errors, single-doc renders without a `theme:` YAML key).
    #[serde(skip_serializing_if = "Option::is_none")]
    theme_fingerprint: Option<String>,
    /// Editorial-comment summary for the active page (bd-0rsk07il,
    /// GH #445): every outstanding comment from the page's Pass-1
    /// `DocumentProfile`, in source order, with 1-based Monaco
    /// positions (see `quarto_core::document_profile::JsonComment`).
    /// The hub-client comment-toggle badge reads `comments.length`.
    /// `None` when the document has no comments and on error
    /// responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    comments: Option<Vec<quarto_core::document_profile::JsonComment>>,
}

/// Build the `RenderResponse.comments` summary from a document
/// profile: the transport form of each comment, or `None` when the
/// profile is absent (pipeline stopped early) or has no comments
/// (keeps the wire payload compact — consumers treat absent as
/// zero).
fn comments_to_json(
    profile: Option<&quarto_core::document_profile::DocumentProfile>,
    ctx: &SourceContext,
) -> Option<Vec<quarto_core::document_profile::JsonComment>> {
    let profile = profile?;
    if profile.comments.is_empty() {
        return None;
    }
    Some(profile.comments.iter().map(|c| c.to_json(ctx)).collect())
}

/// Create a minimal project context for WASM rendering.
fn create_wasm_project_context(path: &Path) -> ProjectContext {
    let dir = path.parent().unwrap_or(Path::new("/")).to_path_buf();
    ProjectContext {
        dir: dir.clone(),
        config: ProjectConfig::default(),
        is_single_file: true,
        files: vec![DocumentInfo::from_path(path)],
        output_dir: dir,

        ..Default::default()
    }
}

/// Map a format string for `q2 preview`'s default-format substitution.
///
/// `quarto preview` treats `html` — which is also the default when no
/// `format:` key is present in the YAML — as a request for the
/// `q2-preview` pipeline (AST-iframe rendering), so a bare markdown
/// file with no frontmatter previews live. Explicit non-html formats
/// (`q2-slides`, `q2-debug`, `acm-html`, …) pass through unchanged.
///
/// The substitution lives here rather than in the CLI shim so the
/// dispatch in `render_*_to_response` sees a stable format string and
/// doesn't need a parallel preview-mode branch.
fn map_format_for_preview(format_str: &str) -> &str {
    match format_str {
        "html" => "q2-preview",
        // `format: revealjs` previews as `q2-slides`: same AST/preview
        // pipeline_kind (so the response carries `ast_json`), but the reveal
        // slide tree is built and the SPA renders it with a reveal shell.
        "revealjs" => "q2-slides",
        // `format: dashboard` previews as `q2-dashboard`: the dashboard
        // lowering in its preview mode, rendered by the React preview.
        "dashboard" => "q2-dashboard",
        // `format: emiljs` previews as `q2-emiljs`: the deck's Markdown and
        // its source map ride in the AST's metadata, and the React preview
        // hands them to emil.js's own renderer.
        "emiljs" => "q2-emiljs",
        other => other,
    }
}

/// Coerce a *preview* pseudo-format to the HTML-output format its
/// printable version should render as — the inverse of
/// [`map_format_for_preview`], used by [`render_printable`].
///
/// `q2-preview → html` (a normal HTML page) and `q2-slides → revealjs`
/// (so the reveal deck **assembler** runs — note this is *not*
/// `builtin_pseudo_format`'s `html` base, which would drop the deck).
/// The developer views `q2-debug`/`q2-sandboxed-preview`, and the
/// hub-client full-DOM opt-out `q2-html-render`, fall back to `html`.
/// Non-preview formats (including `revealjs` and `html` themselves)
/// pass through unchanged so they render via their own HTML pipeline.
fn coerce_format_for_print(format_str: &str) -> &str {
    match format_str {
        "q2-preview" | "q2-debug" | "q2-sandboxed-preview" | "q2-html-render" => "html",
        "q2-slides" => "revealjs",
        "q2-dashboard" => "dashboard",
        "q2-emiljs" => "emiljs",
        other => other,
    }
}

/// The format a document names in its **own** front matter: the first `format:`
/// key, else `html`. Only for entries that have no path (so no project to
/// resolve against): `parse_qmd_to_ast*` and the path-less `render_qmd_content`'s
/// synthetic project. Every path-bearing entry calls [`resolve_entry_format`].
fn front_matter_format(content: &str) -> String {
    use quarto_core::format_resolution::format_keys_of;
    quarto_core::metadata_layers::document_layer_from_content(content)
        .get("format")
        .map(format_keys_of)
        .and_then(|keys| keys.into_iter().next())
        .unwrap_or_else(|| "html".to_string())
}

/// The format of the document at `path` for a render entry: the one resolver
/// (`quarto_core::format_resolution`) over the document text, the
/// `_metadata.yml` chain, the project and the runtime layer. The request is
/// for a chapter, the browser preview's scope, so a chapter's own `format:`
/// wins over the project's even in a book. `requested` is the call's `to` (the
/// live viewer's `--to`), which wins over both (FR2); every entry but the
/// viewer's passes `None`.
fn resolve_entry_format(
    project: &ProjectContext,
    path: &Path,
    content: &str,
    requested: Option<&str>,
    runtime: &dyn SystemRuntime,
) -> String {
    quarto_core::format_resolution::resolve_document_format(
        project,
        path,
        Some(content),
        &quarto_core::format_resolution::ScopeRequest::chapter(),
        requested,
        runtime,
    )
    .key
}

/// Parse QMD content to Pandoc AST JSON using the unified pipeline.
///
/// This function uses the same pipeline infrastructure as `render_qmd_to_html`,
/// ensuring feature parity. It runs through:
/// 1. ParseDocumentStage - Parse QMD to Pandoc AST
/// 2. EngineExecutionStage - Execute code cells (passes through in WASM)
/// 3. AstTransformsStage - Apply Quarto transforms (callouts, metadata, etc.)
///
/// # Arguments
/// * `content` - QMD source text
///
/// # Returns
/// A JS object (not a JSON string; see [`ast_response_to_js`]) with:
/// - `success`: true/false
/// - `ast`: the Pandoc AST as a JSON string (on success)
/// - `error`: Error message (on failure)
/// - `diagnostics`: Structured error diagnostics with line/column info
/// - `warnings`: Structured warning diagnostics with line/column info
///
/// Equivalent to
/// [`parse_qmd_to_ast_with_attribution(content, None)`](parse_qmd_to_ast_with_attribution).
/// Kept as a separate entry point for callers that have no attribution
/// to ship and want the simpler signature.
#[wasm_bindgen]
pub async fn parse_qmd_to_ast(content: &str) -> JsValue {
    parse_qmd_to_ast_with_attribution(content, None).await
}

/// Parse QMD content to Pandoc AST JSON, optionally with attribution.
///
/// When `attribution_json` is `Some(s)`, the JSON string is wrapped in
/// a [`PreBuiltAttributionProvider`] and installed on the
/// `RenderContext`; `AttributionGenerateTransform` and
/// `AttributionRenderTransform` are then invoked **directly** on the
/// AST after the existing 3-stage parse (NOT via the full
/// `AstTransformsStage`, which would also fire every other transform
/// on the q2-debug surface). When `None`, the result is byte-identical
/// to [`parse_qmd_to_ast`] for every fixture — same code path, no
/// provider installed, no transforms fire.
///
/// # Byte-identicality invariant
///
/// `parse_qmd_to_ast(content)` is byte-identical to
/// `parse_qmd_to_ast_with_attribution(content, None)` for every
/// fixture. A regression on the `None` branch would break *all*
/// renders, not just attribution ones.
///
/// [`PreBuiltAttributionProvider`]:
///     quarto_core::attribution::PreBuiltAttributionProvider
#[wasm_bindgen]
pub async fn parse_qmd_to_ast_with_attribution(
    content: &str,
    attribution_json: Option<String>,
) -> JsValue {
    // Create a virtual path for this content
    let path = Path::new("/input.qmd");

    // Create project context
    let project = create_wasm_project_context(path);
    let doc = DocumentInfo::from_path(path);
    let binaries = BinaryDependencies::new();

    let format_str = front_matter_format(content);
    let early = quarto_core::early::resolve_discovering(
        &project,
        get_runtime(),
        path,
        content,
        &format_str,
    );
    let format = match Format::resolve(&format_str, &early) {
        Ok(f) => f,
        Err(e) => {
            return ast_response_to_js(AstResponse {
                success: false,
                ast: None,
                qmd: None,
                error: Some(e.to_string()),
                diagnostics: None,
                warnings: None,
            });
        }
    };

    let options = RenderOptions {
        verbose: false,
        execute: false,
        use_freeze: false,
        output_path: None,
    };

    let mut ctx = RenderContext::new(&project, &doc, &format, &binaries).with_options(options);

    // Install the prebuilt provider before the pipeline runs. JSON
    // parse + interning is lazy inside `build()`, so this is cheap and
    // infallible at construction time; any payload error surfaces
    // through `AttributionGenerateTransform`'s diagnostics path.
    if let Some(json) = attribution_json {
        ctx.attribution_provider = Some(Arc::new(
            quarto_core::attribution::PreBuiltAttributionProvider::new(json),
        ));
    }

    // Share the global VFS runtime with the pipeline
    let runtime_arc: Arc<dyn SystemRuntime> =
        Arc::clone(get_runtime_arc()) as Arc<dyn SystemRuntime>;

    let result = quarto_core::pipeline::parse_qmd_to_ast(
        content.as_bytes(),
        "/input.qmd",
        &mut ctx,
        runtime_arc,
    )
    .await;

    let mut output = match result {
        Ok(out) => out,
        Err(e) => {
            // Extract structured diagnostics from parse errors
            let (error_msg, diagnostics) = match &e {
                QuartoError::Parse(parse_error) => {
                    let diags =
                        diagnostics_to_json(&parse_error.diagnostics, &parse_error.source_context);
                    (e.to_string(), Some(diags))
                }
                _ => (e.to_string(), None),
            };

            return ast_response_to_js(AstResponse {
                success: false,
                error: Some(error_msg),
                ast: None,
                qmd: None,
                diagnostics,
                warnings: None,
            });
        }
    };

    // Direct-invocation flow: when the provider is installed, run
    // both attribution transforms on the parsed AST *outside* the
    // `AstTransformsStage` so the rest of the q2-debug pipeline
    // (callouts/sectionize/etc.) doesn't suddenly fire on this
    // surface. The transforms read/write only `RenderContext`.
    if ctx.attribution_provider.is_some() {
        use quarto_core::transform::AstTransform;
        use quarto_core::transforms::{AttributionGenerateTransform, AttributionRenderTransform};
        if let Err(e) = AttributionGenerateTransform::new()
            .transform(&mut output.ast, &mut ctx)
            .await
        {
            return ast_response_to_js(AstResponse {
                success: false,
                error: Some(format!("attribution generate failed: {e}")),
                ast: None,
                qmd: None,
                diagnostics: None,
                warnings: None,
            });
        }
        if let Err(e) = AttributionRenderTransform::new()
            .transform(&mut output.ast, &mut ctx)
            .await
        {
            return ast_response_to_js(AstResponse {
                success: false,
                error: Some(format!("attribution render failed: {e}")),
                ast: None,
                qmd: None,
                diagnostics: None,
                warnings: None,
            });
        }
    }

    // Create an ASTContext from the SourceContext returned by the pipeline
    let ast_context = pampa::pandoc::ASTContext {
        filenames: vec!["/input.qmd".to_string()],
        example_list_counter: std::cell::Cell::new(1),
        source_context: output.source_context.clone(),
        parent_source_info: None,
        file_id: quarto_source_map::FileId(0),
    };

    // Serialize the AST to JSON using pampa's writer. When attribution
    // ran, forward `ctx.format_options.json` into JsonConfig so the
    // streaming writer emits `astContext.attribution` and
    // `astContext.attributionActors`. Off-path (provider absent), both
    // fields stay `None` and the JSON output is byte-identical to the
    // unflagged path (Phase 0 test #10).
    let (attribution_by_node, attribution_actors) =
        quarto_core::attribution::json_attribution_fields(&ctx.format_options.json);
    let json_config = pampa::writers::json::JsonConfig {
        include_inline_locations: true,
        attribution_by_node,
        attribution_actors,
        ..Default::default()
    };

    // Stream the AST JSON straight to a JS string (see `JsStringSink`).
    let mut sink = JsStringSink::new();
    if let Err(e) =
        pampa::writers::json::write_with_config(&output.ast, &ast_context, &mut sink, &json_config)
    {
        return ast_response_to_js(AstResponse {
            success: false,
            error: Some(format!("Failed to serialize AST: {:?}", e)),
            ast: None,
            qmd: None,
            diagnostics: None,
            warnings: None,
        });
    }
    let ast_json = sink.finish();

    // Convert warnings to structured JSON with line/column info.
    // Attribution diagnostics collected on `ctx.diagnostics` are
    // surfaced through the same channel.
    let mut warnings = diagnostics_to_json(&output.warnings, &output.source_context);
    if !ctx.diagnostics.is_empty() {
        warnings.extend(diagnostics_to_json(
            &ctx.diagnostics,
            &output.source_context,
        ));
    }
    ast_response_with_ast_to_js(
        AstResponse {
            success: true,
            error: None,
            ast: None,
            qmd: None,
            diagnostics: None,
            warnings: if warnings.is_empty() {
                None
            } else {
                Some(warnings)
            },
        },
        Some(ast_json),
    )
}

/// Render a QMD file from the virtual filesystem.
///
/// # Arguments
/// * `path` - Path to the QMD file in VFS (e.g., "index.qmd")
/// * `user_grammars` - Optional user-grammar provider. If present, the
///   render pipeline consults it for any code block whose language class
///   the provider recognizes, before falling back to built-in grammars.
///   The value is consumed by this call; JS callers typically construct
///   a fresh `JsUserGrammars` per render (re-registering from an in-JS
///   cache of loaded grammars is cheap).
///
/// # Returns
/// JSON: `{ "success": true, "html": "..." }` or `{ "success": false, "error": "...", "diagnostics": [...] }`
#[wasm_bindgen]
pub async fn render_qmd(path: &str, user_grammars: Option<JsUserGrammars>) -> String {
    render_qmd_with_overlay(path, user_grammars, None).await
}

/// [`render_qmd`] with a per-render overlay (FR12); the exported entry passes
/// `None`.
async fn render_qmd_with_overlay(
    path: &str,
    user_grammars: Option<JsUserGrammars>,
    overlay: Option<Arc<RenderOverlay>>,
) -> String {
    let runtime_arc = render_runtime(overlay.as_ref());
    let runtime = runtime_arc.as_ref();
    let path = Path::new(path);

    // Read the file from VFS
    let content = match runtime.file_read(path) {
        Ok(bytes) => bytes,
        Err(e) => return error_response(format!("Failed to read file: {}", e)),
    };

    // Discover project context from VFS (finds _quarto.yml in parent directories)
    let project = match ProjectContext::discover(path, runtime) {
        Ok(p) => p,
        Err(e) => return error_response(format!("Failed to discover project context: {}", e)),
    };

    render_single_doc_to_response(
        path,
        &content,
        &project,
        user_grammars,
        false,
        Default::default(),
        None,
        None,
        None,
        true,
        runtime_arc.clone(),
    )
    .await
}

/// Render the **printable** form of a document: a standalone HTML page
/// (or reveal deck) suitable for opening as a bare top-level browser tab
/// and printing (issue #315, bd-vhdknrvl).
///
/// The live preview renders `format: q2-preview` / `format: q2-slides`
/// through the React/AST pipeline (no standalone document to print).
/// This export instead **coerces the preview format to its HTML-output
/// equivalent** (`q2-preview → html`, `q2-slides → revealjs`; see
/// [`coerce_format_for_print`]) and renders through the HTML pipeline
/// **with the document's real path**, so relative image `src`s resolve
/// against the document directory (they are preserved verbatim in the
/// output for the JS-side `makeSelfContainedHtml` inliner to embed).
///
/// The returned document still references its generated artifacts
/// (theme CSS, reveal.js, fonts) as `/.quarto/project-artifacts/…` VFS
/// URLs; the caller runs `makeSelfContainedHtml` to inline them before
/// opening the tab.
///
/// # Returns
/// JSON: `{ "success": true, "html": "...", "is_slides": <bool>, ... }`
/// or `{ "success": false, "error": "...", "diagnostics": [...] }`.
#[wasm_bindgen]
pub async fn render_printable(path: &str, user_grammars: Option<JsUserGrammars>) -> String {
    render_printable_with_overlay(path, user_grammars, None).await
}

/// [`render_printable`] with a per-render overlay (FR12).
async fn render_printable_with_overlay(
    path: &str,
    user_grammars: Option<JsUserGrammars>,
    overlay: Option<Arc<RenderOverlay>>,
) -> String {
    let runtime_arc = render_runtime(overlay.as_ref());
    let runtime = runtime_arc.as_ref();
    let path = Path::new(path);

    let content = match runtime.file_read(path) {
        Ok(bytes) => bytes,
        Err(e) => return error_response(format!("Failed to read file: {}", e)),
    };

    let project = match ProjectContext::discover(path, runtime) {
        Ok(p) => p,
        Err(e) => return error_response(format!("Failed to discover project context: {}", e)),
    };

    let detected = resolve_entry_format(
        &project,
        path,
        std::str::from_utf8(&content).unwrap_or(""),
        None,
        runtime,
    );
    let printable_format = coerce_format_for_print(&detected).to_string();

    render_single_doc_to_response(
        path,
        &content,
        &project,
        user_grammars,
        false,
        Default::default(),
        None,
        Some(&printable_format),
        None,
        true,
        runtime_arc.clone(),
    )
    .await
}

/// Render QMD content directly (without reading from VFS).
///
/// # Arguments
/// * `content` - QMD source text
/// * `_template_bundle` - Optional template bundle JSON (currently unused, reserved for future use)
/// * `user_grammars` - Optional user-grammar provider; same semantics as
///   for [`render_qmd`]. Consumed by the call.
///
/// # Returns
/// JSON: `{ "success": true, "html": "..." }` or `{ "success": false, "error": "...", "diagnostics": [...] }`
#[wasm_bindgen]
pub async fn render_qmd_content(
    content: &str,
    _template_bundle: &str,
    user_grammars: Option<JsUserGrammars>,
) -> String {
    // Synthetic path for path-less render. Source diagnostics
    // surface as `/input.qmd` to the JS layer.
    let path = Path::new("/input.qmd");
    let project = create_wasm_project_context(path);
    render_single_doc_to_response(
        path,
        content.as_bytes(),
        &project,
        user_grammars,
        false,
        Default::default(),
        None,
        None,
        None,
        true,
        // No overlay on the path-less render: it has no project to resolve.
        render_runtime(None),
    )
    .await
}

/// Render a single page **in the context of its surrounding project**.
///
/// Phase 9 entry point used by the hub-client live preview.
/// Equivalent to
/// [`render_page_in_project_with_attribution(path, user_grammars, None, None, None, None)`](render_page_in_project_with_attribution).
/// Kept as a separate entry point for callers that have no
/// attribution payload or capture to ship and want the simpler signature.
#[wasm_bindgen]
pub async fn render_page_in_project(path: &str, user_grammars: Option<JsUserGrammars>) -> String {
    render_page_in_project_with_attribution(path, user_grammars, None, None, None, None).await
}

/// Render a single page **in the context of its surrounding project**,
/// optionally with attribution data.
///
/// Phase 9 entry point used by the hub-client live preview. The
/// flow:
///
/// 1. Read the source from VFS.
/// 2. Discover the project context (walks parent dirs for
///    `_quarto.yml`).
/// 3. **Single-file** (no `_quarto.yml` ancestor) → fall through
///    to the existing single-doc render path. Output is byte-
///    identical to `render_qmd` when `attribution_json` is `None`.
/// 4. **Multi-file project** → drive `ProjectPipeline` with the
///    WASM `RenderToHtmlRenderer` (HTML) or
///    `RenderToPreviewAstRenderer` (q2-preview) and
///    `RenderMode::ActivePage(…)`. Pass-1 runs over every project
///    file (cache-backed via the Phase-8 `cache_get`/`cache_set`
///    infra), `pre_render` runs, Pass-2 renders just the active
///    page, and `post_render` flushes Project-scoped artifacts to
///    VFS via the same resolver Pass-2 used.
///
/// When `attribution_json` is `Some(s)`, the JSON string is wrapped
/// in a [`PreBuiltAttributionProvider`] and installed on the active
/// page's `RenderContext`; the attribution-generate and
/// attribution-render transforms (registered in the q2-preview
/// transform pipeline) fire from inside the pipeline, populating
/// `astContext.attribution` and `astContext.attributionActors` on
/// the resulting AST JSON. When `None`, the result is byte-identical
/// to [`render_page_in_project`] for every fixture — same code path,
/// no provider installed, no transforms surface attribution data.
///
/// # Byte-identicality invariant
///
/// `render_page_in_project(path, user_grammars)` is byte-identical
/// to `render_page_in_project_with_attribution(path, user_grammars,
/// None, None, None)` for every fixture. A regression on the all-`None`
/// branch would break *all* q2-preview renders, not just attributed
/// or capture-spliced ones.
///
/// In both branches the response shape is the same `RenderResponse`
/// JSON `render_qmd` returns today — the JS layer doesn't need a
/// new type.
///
/// # Arguments
/// * `path` - Path to the active QMD file in VFS.
/// * `user_grammars` - Optional user-grammar provider; same
///   semantics as for [`render_qmd`].
/// * `attribution_json` - Optional serialized transport JSON. Same
///   shape as the payload accepted by
///   [`parse_qmd_to_ast_with_attribution`].
/// * `capture_gz_json` - Optional gzipped-JSON `EngineCapture[]`
///   (bd-sfet3264), same wire format as [`render_page_for_preview`].
///   When present, the q2-preview pipeline's `CaptureSpliceStage`
///   folds the recorded engine output into the AST. `None` renders
///   code cells as source.
/// * `prefer_preview_format` - When `Some(true)`, apply the `q2 preview`
///   default-format substitution ([`map_format_for_preview`]:
///   `html → q2-preview`, `revealjs → q2-slides`) before dispatch, so a
///   document with no `format:` key renders through the q2-preview
///   pipeline and returns `ast_json`. This is how hub-client makes
///   q2-preview its default renderer (bd-kltzdhle) while keeping
///   [`RenderHost::HubClient`] — [`render_page_for_preview`] hard-codes
///   the native-preview host, which would wrongly suppress the Q-5-12
///   render-scripts warning in the browser. `None` / `Some(false)` keep
///   the detected format: byte-identical to the pre-knob behaviour.
///
/// [`PreBuiltAttributionProvider`]:
///     quarto_core::attribution::PreBuiltAttributionProvider
#[wasm_bindgen]
pub async fn render_page_in_project_with_attribution(
    path: &str,
    user_grammars: Option<JsUserGrammars>,
    attribution_json: Option<String>,
    // bd-sfet3264 (Phase 1A): optional recorded engine capture sequence,
    // gzipped JSON of `EngineCapture[]` — the same wire format the capture
    // binary doc holds and that `render_page_for_preview` consumes. hub-client
    // threads it from the IndexDocument's capture sidecar so executed engine
    // output is spliced in *without* losing attribution. `None` is
    // byte-identical to the pre-feature behaviour for every existing caller.
    capture_gz_json: Option<Vec<u8>>,
    // bd-kltzdhle: `Option<bool>` rather than `bool` so a JS caller that
    // omits the argument (`undefined`) is explicitly `None` → `false`,
    // instead of relying on the ToInt32 coercion of `undefined`.
    prefer_preview_format: Option<bool>,
    // Phase 3B1: `{ captureUntransformedAst?: boolean }`. Omitted options or
    // flag preserve the capture-on raw-WASM contract.
    options: Option<JsValue>,
) -> String {
    let capture_untransformed_ast = match parse_capture_untransformed_ast(options) {
        Ok(capture) => capture,
        Err(e) => return error_response(e),
    };
    render_page_in_project_with_overlay(
        path,
        user_grammars,
        attribution_json,
        capture_gz_json,
        prefer_preview_format,
        capture_untransformed_ast,
        None,
    )
    .await
}

/// [`render_page_in_project_with_attribution`] with a per-render overlay
/// (FR12).
async fn render_page_in_project_with_overlay(
    path: &str,
    user_grammars: Option<JsUserGrammars>,
    attribution_json: Option<String>,
    capture_gz_json: Option<Vec<u8>>,
    prefer_preview_format: Option<bool>,
    capture_untransformed_ast: bool,
    overlay: Option<Arc<RenderOverlay>>,
) -> String {
    let prefer_preview_format = prefer_preview_format.unwrap_or(false);
    let runtime_arc = render_runtime(overlay.as_ref());
    let runtime = runtime_arc.as_ref();
    let path_buf = std::path::PathBuf::from(path);
    let path = path_buf.as_path();

    // Read the file from VFS up front. Both branches need it.
    let content = match runtime.file_read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            return error_response(format!("Failed to read file: {}", e));
        }
    };

    // Deserialize the gzipped JSON capture sequence (empty when absent).
    // Both render branches thread it into the q2-preview pipeline's
    // `CaptureSpliceStage` alongside attribution; the non-preview branch
    // ignores it. Same parsing as `render_page_for_preview`.
    let captures = match parse_capture_from(capture_gz_json, &path.to_string_lossy()) {
        Ok(caps) => caps,
        Err(e) => {
            return error_response(format!("Failed to parse capture: {}", e));
        }
    };

    // Discover from the active path first to find any
    // `_quarto.yml` ancestor and learn whether this is a
    // single-file or multi-file project.
    let project = match ProjectContext::discover(path, runtime) {
        Ok(p) => p,
        Err(e) => {
            return error_response(format!("Failed to discover project context: {}", e));
        }
    };

    // Single-file: no `_quarto.yml` was found in any ancestor.
    // Behavior is byte-identical to `render_qmd` — same single-doc
    // pipeline, same VFS-root resolver, same VFS artifact dump.
    if project.is_single_file {
        return render_single_doc_to_response(
            path,
            &content,
            &project,
            user_grammars,
            prefer_preview_format,
            captures,
            attribution_json,
            None,
            None,
            capture_untransformed_ast,
            runtime_arc.clone(),
        )
        .await;
    }

    // Multi-doc project. The discover-from-file form returns a
    // project whose `files` is just `[active]`, which would
    // starve Pass-1 of every sibling's profile and break the
    // sidebar's title resolution / cross-doc link rewriter.
    // Re-discover from the project root so we get the full
    // sibling list.
    let project = match ProjectContext::discover(&project.dir, runtime) {
        Ok(p) => p,
        Err(e) => {
            return error_response(format!("Failed to enumerate project files: {}", e));
        }
    };
    render_project_active_page_to_response(
        &path_buf,
        &content,
        project,
        user_grammars,
        prefer_preview_format,
        RenderHost::HubClient,
        captures,
        attribution_json,
        None,
        capture_untransformed_ast,
        runtime_arc.clone(),
    )
    .await
}

/// Like [`render_page_in_project`], but applies the `q2 preview`
/// format-default substitution: a document with no explicit
/// `format:` key (which the format resolver reports as
/// `html`) renders through the q2-preview pipeline and returns
/// `ast_json`. Explicit non-html formats are honoured as-is.
///
/// The `q2 preview` SPA calls this entry point. hub-client gets the
/// same substitution through the `prefer_preview_format` argument of
/// [`render_page_in_project_with_attribution`] instead (bd-kltzdhle):
/// this entry point hard-codes [`RenderHost::NativePreview`], which is
/// only right for the SPA.
///
/// Phase C.4 (bd-kw93.3): if `capture_gz_json` is provided — gzipped
/// JSON bytes of a [`EngineCapture`], the same wire format Phase C.1
/// writes to the capture binary doc — the WASM constructs an
/// [`EngineRegistry::with_replay`] from it. `EngineExecutionStage` then
/// routes calls to [`quarto_core::engine::ReplayEngine`] for the
/// captured engine name; everything else (markdown, future engines)
/// stays on the default registry. The SPA reads the capture binary
/// doc out of the IndexDocument's capture sidecar (V2 schema, C.3)
/// and threads it through this argument.
///
/// `options` (optional, trailing) is `{ to?: string, metadata?: Record<string,
/// unknown>, captureUntransformedAst?: boolean }`: the live viewer's `--to`
/// (the requested format, which wins over the document's and the project's),
/// `-M` (the render's runtime metadata layer), and the per-render baseline
/// capture gate. Absent options or capture flag preserve capture-on behavior.
#[wasm_bindgen]
pub async fn render_page_for_preview(
    path: &str,
    user_grammars: Option<JsUserGrammars>,
    capture_gz_json: Option<Vec<u8>>,
    options: Option<JsValue>,
) -> String {
    // The viewer's `to` / `metadata` (F8-D2): `metadata` is this call's
    // runtime layer, like every other overlay (FR12); `to` is the requested
    // format. Both are per call, so two renders cannot see each other's.
    let options = match parse_preview_options(options) {
        Ok(o) => o,
        Err(e) => return error_response(e),
    };
    let capture_untransformed_ast = options.capture_untransformed_ast.unwrap_or(true);
    let overlay = overlay_with_metadata(None, options.metadata);
    render_page_for_preview_with_overlay(
        path,
        user_grammars,
        capture_gz_json,
        overlay,
        options.to.as_deref(),
        capture_untransformed_ast,
    )
    .await
}

/// [`render_page_for_preview`] with a per-render overlay (FR12) and the
/// requested format.
async fn render_page_for_preview_with_overlay(
    path: &str,
    user_grammars: Option<JsUserGrammars>,
    capture_gz_json: Option<Vec<u8>>,
    overlay: Option<Arc<RenderOverlay>>,
    requested_format: Option<&str>,
    capture_untransformed_ast: bool,
) -> String {
    let runtime_arc = render_runtime(overlay.as_ref());
    let runtime = runtime_arc.as_ref();
    let path_buf = std::path::PathBuf::from(path);
    let path = path_buf.as_path();

    let content = match runtime.file_read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            return error_response(format!("Failed to read file: {}", e));
        }
    };

    // bd-lucp: deserialize the gzipped JSON capture into an
    // `EngineCapture`. Both render branches (single-doc + project)
    // thread this into the q2-preview pipeline's
    // `CaptureSpliceStage` rather than constructing a
    // `ReplayEngine`-bearing registry; `ReplayEngine` remains the
    // bd-45yw regression-testing tool and is not on this path.
    let captures = match parse_capture_from(capture_gz_json, &path.to_string_lossy()) {
        Ok(caps) => caps,
        Err(e) => {
            return error_response(format!("Failed to parse capture: {}", e));
        }
    };

    let project = match ProjectContext::discover(path, runtime) {
        Ok(p) => p,
        Err(e) => {
            return error_response(format!("Failed to discover project context: {}", e));
        }
    };

    if project.is_single_file {
        return render_single_doc_to_response(
            path,
            &content,
            &project,
            user_grammars,
            true,
            captures,
            None,
            None,
            requested_format,
            capture_untransformed_ast,
            runtime_arc.clone(),
        )
        .await;
    }

    let project = match ProjectContext::discover(&project.dir, runtime) {
        Ok(p) => p,
        Err(e) => {
            return error_response(format!("Failed to enumerate project files: {}", e));
        }
    };
    render_project_active_page_to_response(
        &path_buf,
        &content,
        project,
        user_grammars,
        true,
        RenderHost::NativePreview,
        captures,
        None,
        requested_format,
        capture_untransformed_ast,
        runtime_arc.clone(),
    )
    .await
}

/// Ungzip + parse a capture payload into the ordered sequence of
/// [`EngineCapture`](quarto_trace::EngineCapture)s the preview can present
/// (one per engine that ran server-side; bd-5yff4). `None`/empty input → empty
/// vec, for symmetry with WASM/JS callers that may pass an empty
/// `Uint8Array` to mean "no capture."
///
/// The payload is dispatched on its shape by
/// [`parse_capture_payload`](quarto_core::pandoc_request::captures::parse_capture_payload)
/// (EXR-13): a legacy capture, or an engine execution record (EXR-14 presents it by
/// unit hash). `path` names the document in notices.
///
/// bd-lucp: the preview path consumes these via `CaptureSpliceStage`,
/// not `ReplayEngine` — see
/// `claude-notes/plans/2026-05-18-q2-preview-project-replay-engine.md`.
fn parse_capture_from(
    capture_gz_json: Option<Vec<u8>>,
    path: &str,
) -> Result<quarto_core::pandoc_request::captures::CapturePayload, String> {
    quarto_core::pandoc_request::captures::parse_capture_payload(capture_gz_json.as_deref(), path)
}

// ============================================================================
// PANDOC REQUEST EXPORTS (pandoc-wasm epic, request phase R2)
// ============================================================================
//
// The Rust side builds everything one pandoc.wasm run needs (argv, env,
// files, resource bytes) and hands it to the host as data; see
// `claude-notes/designs/pandoc-wasm-architecture.md`. Unlike every other
// export, `render_pandoc_request` and `get_pandoc_share_tree` return JS
// objects, not JSON strings, because they carry bytes: `serde-wasm-bindgen`
// is not a dependency (it would turn `Vec<u8>` into number arrays), so the
// scalar parts go through `JSON.parse` and the byte fields are built with
// `js_sys::Uint8Array` (a copy, never a view of wasm memory, so the host
// may transfer it).

/// `[{ path, bytes: Uint8Array }]`.
fn request_files_to_js(files: &[quarto_core::pandoc_request::RequestFile]) -> js_sys::Array {
    let out = js_sys::Array::new();
    for file in files {
        let item = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&item, &"path".into(), &JsValue::from_str(&file.path));
        let _ = js_sys::Reflect::set(
            &item,
            &"bytes".into(),
            &js_sys::Uint8Array::from(file.bytes.as_slice()).into(),
        );
        out.push(&item);
    }
    out
}

/// The request as a JS object: every field JSON-compatible except `files`,
/// `resource_refs` and `extension_typst_packages`, whose bytes are `Uint8Array`s.
fn pandoc_request_to_js(
    request: &quarto_core::pandoc_request::PandocRequest,
) -> Result<JsValue, JsValue> {
    let mut value = serde_json::to_value(request).map_err(|e| JsValue::from_str(&e.to_string()))?;
    if let Some(object) = value.as_object_mut() {
        object.remove("files");
        object.remove("resource_refs");
        object.remove("extension_typst_packages");
    }
    let js = js_sys::JSON::parse(&value.to_string())?;
    js_sys::Reflect::set(&js, &"files".into(), &request_files_to_js(&request.files))?;
    js_sys::Reflect::set(
        &js,
        &"resource_refs".into(),
        &request_files_to_js(&request.resource_refs),
    )?;
    // Absent when empty, as in the JSON form, so a request without extension packages is unchanged.
    if !request.extension_typst_packages.is_empty() {
        js_sys::Reflect::set(
            &js,
            &"extension_typst_packages".into(),
            &request_files_to_js(&request.extension_typst_packages),
        )?;
    }
    Ok(js)
}

/// The `render_pandoc_request` response envelope as a JS object.
fn pandoc_request_envelope(
    success: bool,
    error: Option<String>,
    diagnostics: Vec<JsonDiagnostic>,
    request: Option<&quarto_core::pandoc_request::PandocRequest>,
    unexecuted_cells: usize,
    book: Option<&quarto_core::pandoc_request::render::BookOutcomeInfo>,
) -> JsValue {
    #[derive(Serialize)]
    struct BookStats {
        /// `book` (the whole book) or `chapter` (the active page alone).
        scope: &'static str,
        /// File-bearing items in the book's render list.
        chapters: usize,
    }
    #[derive(Serialize)]
    struct Stats {
        /// Code cells with no cached result (shown as source).
        unexecuted_cells: usize,
        /// `null` outside a book project and on early failures.
        book: Option<BookStats>,
    }
    #[derive(Serialize)]
    struct Envelope {
        success: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        diagnostics: Vec<JsonDiagnostic>,
        stats: Stats,
    }
    let json = serde_json::to_string(&Envelope {
        success,
        error,
        diagnostics,
        stats: Stats {
            unexecuted_cells,
            book: book.map(|b| BookStats {
                scope: match b.scope {
                    quarto_core::pandoc_request::render::ResolvedBookScope::Book => "book",
                    quarto_core::pandoc_request::render::ResolvedBookScope::Chapter => "chapter",
                    quarto_core::pandoc_request::render::ResolvedBookScope::NoBook => "none",
                },
                chapters: b.chapters,
            }),
        },
    })
    .unwrap();
    let js = js_sys::JSON::parse(&json).unwrap();
    if let Some(request) = request {
        match pandoc_request_to_js(request) {
            Ok(request_js) => {
                let _ = js_sys::Reflect::set(&js, &"request".into(), &request_js);
            }
            Err(e) => {
                let _ = js_sys::Reflect::set(&js, &"success".into(), &JsValue::FALSE);
                let _ = js_sys::Reflect::set(
                    &js,
                    &"error".into(),
                    &JsValue::from_str(&format!(
                        "failed to build the pandoc request: {}",
                        e.as_string().unwrap_or_default()
                    )),
                );
            }
        }
    }
    js
}

/// Build the pandoc request for the document at `path`, rendered to `format`
/// (a key of [`get_pandoc_formats`]). Async because the pipeline is; once
/// remote images land (R6) it also fetches. Returns the envelope
/// `{ success, error?, diagnostics, stats: { unexecuted_cells, book }, request? }`;
/// a document with errors and an active path absent from the VFS return no
/// `request`. A document inside a `_quarto.yml` project renders as the
/// project's active page (R7): the request carries that page alone, with the
/// project's metadata and `format:` layers applied. For a book chapter
/// requested as typst, pdf, epub or docx with `options.metadata` `{ 'book-scope': 'book' }` the request
/// is the whole book (R9); with `'chapter'` or no `book-scope` (the active page
/// is the target, so it defaults to the chapter) it is the chapter alone, as
/// pptx always is. A page that is not a chapter is delivered alone
/// with the `Q-5-41` notice (`stats.book.scope` `'none'`), or, for `'book'`,
/// the `Q-5-48` warning. `stats.book` is `{ scope: 'book' | 'chapter' | 'none', chapters }`
/// in a book project, else `null`.
///
/// `options` (optional, trailing) is `{ metadata?: Record<string, unknown>,
/// attributionJson?: string (the active file's authorship, stamped onto docx
/// comments and tracked changes; ignored by a whole-book request),
/// capturesByPath?: Record<string, Uint8Array>, onProgress?: (index, total,
/// file) => void | Promise<void> }`. `capturesByPath` maps a chapter's
/// `/`-normalized path relative to the VFS project root to its capture blob
/// (`capture_gz_json` serves the active page when the request is
/// chapter-alone). `onProgress` is awaited before each chapter of a book
/// render; the loop also yields to the event loop there, so an
/// `abort_signal` abort lands between chapters. If `onProgress` rejects the
/// call fails with that error.
///
/// `source_date_epoch` is seconds, as an `f64` because an `i64` would cross
/// as a BigInt and a JS number would throw. `capture_gz_json` is read the way
/// `render_page_for_preview` reads it and spliced in before engine execution;
/// `stats.unexecuted_cells` counts the code cells it left without results.
/// `abort_signal` ties the downloads of remote images to the click (D8.5).
#[wasm_bindgen]
pub async fn render_pandoc_request(
    path: &str,
    format: &str,
    source_date_epoch: Option<f64>,
    capture_gz_json: Option<Vec<u8>>,
    typst_available_fonts: Option<Vec<String>>,
    abort_signal: Option<JsValue>,
    options: Option<JsValue>,
) -> JsValue {
    render_pandoc_request_with_overlay(
        path,
        format,
        source_date_epoch,
        capture_gz_json,
        typst_available_fonts,
        abort_signal,
        options,
        None,
    )
    .await
}

/// [`render_pandoc_request`] with a per-render overlay (FR12); the request's
/// `metadata` is merged into it.
#[allow(clippy::too_many_arguments)]
async fn render_pandoc_request_with_overlay(
    path: &str,
    format: &str,
    source_date_epoch: Option<f64>,
    capture_gz_json: Option<Vec<u8>>,
    typst_available_fonts: Option<Vec<String>>,
    abort_signal: Option<JsValue>,
    options: Option<JsValue>,
    overlay: Option<Arc<RenderOverlay>>,
) -> JsValue {
    let fail =
        |message: String| pandoc_request_envelope(false, Some(message), Vec::new(), None, 0, None);
    let mut options = match parse_request_options(options) {
        Ok(o) => o,
        Err(e) => return fail(e),
    };
    // The request's `metadata` is this call's runtime layer (F4-D1). It rides
    // in the overlay, never in process state, so two overlapping renders with
    // different `metadata` cannot see each other's (F4-D5: the process-wide
    // `vfs_set_runtime_metadata` stays underneath it).
    let overlay = overlay_with_metadata(overlay, options.metadata.take());
    // Click-time snapshot: every read in this request, including the ones
    // after the first remote-image `await`, goes through this copy, so the
    // Automerge sync mutating the live VFS cannot change what the request
    // carries. It is dropped when the call ends.
    // `abort_signal` (an `AbortSignal`, optional) stops its remote-image
    // downloads when the click is cancelled.
    let snapshot = Arc::new(
        get_runtime()
            .snapshot()
            .with_abort_signal(abort_signal.clone().unwrap_or(JsValue::UNDEFINED)),
    );
    // The snapshot is this request's runtime; the overlay wraps it here, once,
    // before the project is discovered.
    let runtime_arc: Arc<dyn SystemRuntime> = match &overlay {
        Some(overlay) => overlay.apply(Arc::clone(&snapshot) as Arc<dyn SystemRuntime>),
        None => Arc::clone(&snapshot) as Arc<dyn SystemRuntime>,
    };
    let runtime = runtime_arc.as_ref();
    let path_buf = std::path::PathBuf::from(path);

    let content = match runtime.file_read(&path_buf) {
        Ok(bytes) => bytes,
        Err(e) => return fail(format!("Failed to read file: {}", e)),
    };
    let captures = match parse_capture_from(capture_gz_json, &path) {
        Ok(caps) => caps,
        Err(e) => return fail(format!("Failed to parse capture: {}", e)),
    };
    let project = match ProjectContext::discover(&path_buf, runtime) {
        Ok(p) => p,
        Err(e) => return fail(format!("Failed to discover project context: {}", e)),
    };

    let hooks = JsBookHooks {
        on_progress: options.on_progress,
        abort_signal: abort_signal.unwrap_or(JsValue::UNDEFINED),
        rejection: RefCell::new(None),
    };
    let mut outcome = quarto_core::pandoc_request::render::render_pandoc_request(
        quarto_core::pandoc_request::render::PandocRequestInput {
            path: &path_buf,
            content: &content,
            format,
            declared_format: options.declared_format.as_deref(),
            project: &project,
            source_date_epoch: source_date_epoch
                .filter(|s| s.is_finite())
                .map(|s| s as i64),
            captures,
            typst_available_fonts,
            captures_by_path: options.captures_by_path,
            capture_error: None,
            hooks: Some(&hooks),
            // The hub prelude's resolver, as every other render installs it.
            resolver: Some(ResourceResolverContext::vfs_root(
                "/.quarto/project-artifacts",
            )),
            attribution: options.attribution_json.map(|json| {
                Arc::new(quarto_core::attribution::PreBuiltAttributionProvider::new(
                    json,
                )) as Arc<dyn quarto_core::attribution::AttributionSourceProvider>
            }),
        },
        runtime_arc.clone(),
    )
    .await;

    // Project render scripts cannot run in the browser. Unlike the preview's
    // once-per-session warning, a download says so every time: its
    // diagnostics are the click's whole report.
    if !project.is_single_file {
        outcome.diagnostics.extend(
            quarto_core::project::render_scripts::render_scripts_unsupported_diagnostic(
                RenderHost::HubClient,
                &project.config,
            ),
        );
    }

    // Each chapter's diagnostics resolve against that chapter's own source
    // context; the book-level ones (merged passes) stay unlocatable.
    let mut diagnostics: Vec<JsonDiagnostic> = Vec::new();
    if let Some(book) = &outcome.book {
        for chapter in &book.chapter_diagnostics {
            diagnostics.extend(diagnostics_to_json(
                &chapter.diagnostics,
                &chapter.source_context,
            ));
        }
    }
    diagnostics.extend(diagnostics_to_json(
        &outcome.diagnostics,
        &outcome.source_context,
    ));
    // A rejecting `onProgress` cancels the loop; its error is the result.
    if let Some(rejection) = hooks.rejection.borrow_mut().take() {
        return fail(format!("onProgress failed: {rejection}"));
    }
    pandoc_request_envelope(
        outcome.request.is_some(),
        outcome.error,
        diagnostics,
        outcome.request.as_ref(),
        outcome.unexecuted_cells,
        outcome.book.as_ref(),
    )
}

/// `overlay` with the request's `metadata` merged on top of its own (objects
/// recursively, the request wins).
fn overlay_with_metadata(
    overlay: Option<Arc<RenderOverlay>>,
    metadata: Option<serde_json::Value>,
) -> Option<Arc<RenderOverlay>> {
    let Some(metadata) = metadata else {
        return overlay;
    };
    let mut merged = overlay.as_deref().cloned().unwrap_or_default();
    merged.metadata = quarto_core::overlay_runtime::merge_runtime_metadata(
        merged.metadata.take(),
        Some(&metadata),
    );
    Some(Arc::new(merged))
}

/// The unpacked `options` object of [`render_pandoc_request`].
struct RequestOptions {
    /// The call's runtime-layer metadata (a JSON object), e.g.
    /// `{"book-scope": "chapter"}`.
    metadata: Option<serde_json::Value>,
    /// The viewer's requested format (`--to`), accepted beside `metadata`
    /// so one options shape serves every entry. A pandoc request already
    /// names its output format positionally, so nothing reads it here.
    #[allow(dead_code)]
    to: Option<String>,
    captures_by_path: std::collections::BTreeMap<String, Vec<u8>>,
    on_progress: Option<js_sys::Function>,
    /// The transport JSON of `parse_qmd_to_ast_with_attribution`, for the
    /// active file.
    attribution_json: Option<String>,
    /// The document's own declared format (`acme-typst`), so a `typst-pdf` request builds the
    /// owning extension's Typst format and not the bare `typst` (plan 6.3).
    declared_format: Option<String>,
}

/// A JS value as the JSON object it must be (`options.metadata`). It crosses
/// through `JSON.stringify` (no `serde-wasm-bindgen` here), so only
/// JSON-representable values survive, as on the native routes.
fn metadata_object(value: &JsValue) -> Result<serde_json::Value, String> {
    const MESSAGE: &str = "options.metadata must be a JSON object";
    if !value.is_object() || js_sys::Array::is_array(value) {
        return Err(MESSAGE.to_string());
    }
    let json = js_sys::JSON::stringify(value)
        .ok()
        .and_then(|s| s.as_string())
        .ok_or_else(|| "options.metadata is not JSON-serialisable".to_string())?;
    match serde_json::from_str::<serde_json::Value>(&json) {
        Ok(object @ serde_json::Value::Object(_)) => Ok(object),
        _ => Err(MESSAGE.to_string()),
    }
}

/// `options.to`: the requested format, a non-empty string when present.
fn get_to(options: &JsValue) -> Result<Option<String>, String> {
    let to = js_sys::Reflect::get(options, &"to".into()).unwrap_or(JsValue::UNDEFINED);
    if to.is_undefined() || to.is_null() {
        return Ok(None);
    }
    match to.as_string() {
        Some(s) if !s.is_empty() => Ok(Some(s)),
        _ => Err("options.to must be a non-empty string".to_string()),
    }
}

fn get_capture_untransformed_ast(options: &JsValue) -> Result<Option<bool>, String> {
    let capture = js_sys::Reflect::get(options, &"captureUntransformedAst".into())
        .unwrap_or(JsValue::UNDEFINED);
    if capture.is_undefined() || capture.is_null() {
        return Ok(None);
    }
    capture
        .as_bool()
        .map(Some)
        .ok_or_else(|| "options.captureUntransformedAst must be a boolean".to_string())
}

fn parse_capture_untransformed_ast(options: Option<JsValue>) -> Result<bool, String> {
    let Some(options) = options.filter(|o| !o.is_undefined() && !o.is_null()) else {
        return Ok(true);
    };
    if !options.is_object() {
        return Err("options must be an object".to_string());
    }
    Ok(get_capture_untransformed_ast(&options)?.unwrap_or(true))
}

/// The `{ to?, metadata?, captureUntransformedAst? }` options of
/// [`render_page_for_preview`] and the metadata and format of
/// [`resolve_pandoc_formats`].
#[derive(Default)]
struct PreviewOptions {
    to: Option<String>,
    metadata: Option<serde_json::Value>,
    capture_untransformed_ast: Option<bool>,
}

fn parse_preview_options(options: Option<JsValue>) -> Result<PreviewOptions, String> {
    let mut out = PreviewOptions::default();
    let Some(options) = options.filter(|o| !o.is_undefined() && !o.is_null()) else {
        return Ok(out);
    };
    if !options.is_object() {
        return Err("options must be an object".to_string());
    }
    out.to = get_to(&options)?;
    let metadata = js_sys::Reflect::get(&options, &"metadata".into()).unwrap_or(JsValue::UNDEFINED);
    if !metadata.is_undefined() && !metadata.is_null() {
        out.metadata = Some(metadata_object(&metadata)?);
    }
    out.capture_untransformed_ast = get_capture_untransformed_ast(&options)?;
    Ok(out)
}

/// Unpack by hand: `serde-wasm-bindgen` is not a dependency, and a
/// `Uint8Array` is read with `Uint8Array::new` (an `instanceof` check can
/// fail across realms).
fn parse_request_options(options: Option<JsValue>) -> Result<RequestOptions, String> {
    let mut out = RequestOptions {
        metadata: None,
        to: None,
        captures_by_path: Default::default(),
        on_progress: None,
        attribution_json: None,
        declared_format: None,
    };
    let Some(options) = options.filter(|o| !o.is_undefined() && !o.is_null()) else {
        return Ok(out);
    };
    if !options.is_object() {
        return Err("options must be an object".to_string());
    }
    let get = |key: &str| js_sys::Reflect::get(&options, &key.into()).unwrap_or(JsValue::UNDEFINED);
    let metadata = get("metadata");
    if !metadata.is_undefined() && !metadata.is_null() {
        out.metadata = Some(metadata_object(&metadata)?);
    }
    out.to = get_to(&options)?;
    let captures = get("capturesByPath");
    if !captures.is_undefined() && !captures.is_null() {
        if !captures.is_object() {
            return Err("options.capturesByPath must be an object".to_string());
        }
        for key in js_sys::Object::keys(&captures.clone().into()).iter() {
            let Some(name) = key.as_string() else {
                continue;
            };
            let value = js_sys::Reflect::get(&captures, &key).unwrap_or(JsValue::UNDEFINED);
            if value.is_undefined() || value.is_null() {
                continue;
            }
            out.captures_by_path
                .insert(name, js_sys::Uint8Array::new(&value).to_vec());
        }
    }
    let attribution_json = get("attributionJson");
    if !attribution_json.is_undefined() && !attribution_json.is_null() {
        out.attribution_json = Some(
            attribution_json
                .as_string()
                .ok_or_else(|| "options.attributionJson must be a string".to_string())?,
        );
    }
    let declared_format = get("declaredFormat");
    if !declared_format.is_undefined() && !declared_format.is_null() {
        out.declared_format = Some(
            declared_format
                .as_string()
                .filter(|f| !f.is_empty())
                .ok_or_else(|| "options.declaredFormat must be a non-empty string".to_string())?,
        );
    }
    let on_progress = get("onProgress");
    if !on_progress.is_undefined() && !on_progress.is_null() {
        out.on_progress = Some(
            on_progress
                .dyn_into::<js_sys::Function>()
                .map_err(|_| "options.onProgress must be a function".to_string())?,
        );
    }
    Ok(out)
}

/// The chapter loop's host hook: reports progress, yields to the event loop
/// (wasm futures with no real `await` never would, so neither a status update
/// nor an `AbortSignal.abort()` could be delivered mid-loop), and cancels on
/// abort or when `onProgress` rejects.
struct JsBookHooks {
    on_progress: Option<js_sys::Function>,
    abort_signal: JsValue,
    /// The message of a rejected `onProgress`, taken by the export.
    rejection: RefCell<Option<String>>,
}

impl JsBookHooks {
    fn aborted(&self) -> bool {
        !self.abort_signal.is_undefined()
            && !self.abort_signal.is_null()
            && js_sys::Reflect::get(&self.abort_signal, &"aborted".into())
                .map(|v| v.is_truthy())
                .unwrap_or(false)
    }
}

/// A macrotask turn: resolves from a `MessageChannel` message, not
/// `setTimeout` (no timer clamping) and not `js_sys::Function::new_no_args`
/// (that is `eval`).
async fn yield_to_event_loop() {
    let Ok(channel) = web_sys::MessageChannel::new() else {
        return;
    };
    let (port1, port2) = (channel.port1(), channel.port2());
    let receiver = port1.clone();
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let callback = Closure::once_into_js(move || {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        });
        receiver.set_onmessage(Some(callback.unchecked_ref()));
    });
    if port2.post_message(&JsValue::NULL).is_ok() {
        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
    }
    // An open port keeps a Node event loop alive.
    port1.close();
    port2.close();
}

#[async_trait::async_trait(?Send)]
impl quarto_core::project::book::BookRenderHooks for JsBookHooks {
    async fn before_chapter(
        &self,
        index: usize,
        total: usize,
        file: &str,
    ) -> Result<(), quarto_core::project::book::Cancelled> {
        use quarto_core::project::book::Cancelled;
        if self.aborted() {
            return Err(Cancelled);
        }
        if let Some(on_progress) = &self.on_progress {
            let result = on_progress.call3(
                &JsValue::UNDEFINED,
                &JsValue::from_f64(index as f64),
                &JsValue::from_f64(total as f64),
                &JsValue::from_str(file),
            );
            let settled = match result {
                Ok(value) => wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&value))
                    .await
                    .map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(e) = settled {
                let message = e
                    .dyn_ref::<js_sys::Error>()
                    .map(|err| String::from(err.message()))
                    .or_else(|| e.as_string())
                    .unwrap_or_else(|| "unknown error".to_string());
                *self.rejection.borrow_mut() = Some(message);
                return Err(Cancelled);
            }
        }
        yield_to_event_loop().await;
        if self.aborted() {
            return Err(Cancelled);
        }
        Ok(())
    }
}

/// SHA-256 identifying the share tree (`request.share_tree_version`). The
/// host re-reads [`get_pandoc_share_tree`] only when this changes.
#[wasm_bindgen]
pub fn get_pandoc_share_tree_version() -> String {
    quarto_core::pandoc_request::share_tree_version().to_string()
}

/// `{ share_tree_version, files: [{ path, bytes: Uint8Array }] }`, paths
/// relative to `request.share_tree_path`.
#[wasm_bindgen]
pub fn get_pandoc_share_tree() -> JsValue {
    let files: Vec<quarto_core::pandoc_request::RequestFile> =
        quarto_core::pandoc_request::share_tree_entries()
            .iter()
            .map(|e| quarto_core::pandoc_request::RequestFile {
                path: e.rel_path.clone(),
                bytes: e.bytes.to_vec(),
            })
            .collect();
    let out = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &out,
        &"share_tree_version".into(),
        &JsValue::from_str(quarto_core::pandoc_request::share_tree_version()),
    );
    let _ = js_sys::Reflect::set(&out, &"files".into(), &request_files_to_js(&files));
    out.into()
}

/// SHA-256 identifying the typst assets (`get_typst_assets`). Separate from
/// the pandoc share tree: only a PDF compile reads them.
#[wasm_bindgen]
pub fn get_typst_assets_version() -> String {
    quarto_core::pandoc_request::typst_assets_version().to_string()
}

/// `{ typst_assets_version, files: [{ path, bytes: Uint8Array }] }`: the
/// vendored typst packages and Font Awesome fonts, paths relative to a
/// package-cache root (`packages/preview/<name>/<version>/...`) and a font
/// directory (`fonts/...`).
#[wasm_bindgen]
pub fn get_typst_assets() -> JsValue {
    let files: Vec<quarto_core::pandoc_request::RequestFile> =
        quarto_core::pandoc_request::typst_asset_entries()
            .iter()
            .map(|e| quarto_core::pandoc_request::RequestFile {
                path: e.rel_path.clone(),
                bytes: e.bytes.to_vec(),
            })
            .collect();
    let out = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &out,
        &"typst_assets_version".into(),
        &JsValue::from_str(quarto_core::pandoc_request::typst_assets_version()),
    );
    let _ = js_sys::Reflect::set(&out, &"files".into(), &request_files_to_js(&files));
    out.into()
}

/// The first line of the `.typ` a `post: compile_typst` request compiles:
/// pins the document date to `source_date_epoch` (seconds, UTC) so the PDF
/// does not depend on the clock. Empty when the epoch is out of range.
#[wasm_bindgen]
pub fn typst_date_prelude(source_date_epoch: f64) -> String {
    quarto_core::pandoc_request::typst_date_prelude(source_date_epoch as i64).unwrap_or_default()
}

/// Classify a finished pandoc run. Returns JSON
/// `{ success, diagnostics }`: on a zero exit the `Q-11-1` warnings found on
/// stderr; otherwise the `Q-20-3` error carrying `json_path` (the request's
/// virtual input path, not claimed to be retained) and the stderr verbatim.
/// `status` is a description such as `"exit status: 64"`.
#[wasm_bindgen]
pub fn classify_pandoc_completion(
    stage_name: &str,
    success: bool,
    status: &str,
    stderr: &str,
    json_path: &str,
) -> String {
    let _ = stage_name;
    let diagnostics: Vec<DiagnosticMessage> = if success {
        quarto_core::pandoc_filters::diagnostics::classify_pandoc_stderr(stderr)
    } else {
        vec![
            quarto_core::pandoc_filters::diagnostics::nonzero_exit_diagnostic(
                status,
                stderr,
                Path::new(json_path),
                false,
            ),
        ]
    };
    serde_json::to_string(&serde_json::json!({
        "success": success,
        "diagnostics": diagnostics_to_json(&diagnostics, &SourceContext::default()),
    }))
    .unwrap()
}

/// JSON `{ formats: [{ key, label, extension, mime, available, hidden }] }`:
/// the formats pandoc.wasm can produce, in menu order (D8). `hidden` rows are
/// accepted by `render_pandoc_request` but not offered (none today; `pdf` was, until H8).
#[wasm_bindgen]
pub fn get_pandoc_formats() -> String {
    serde_json::to_string(&serde_json::json!({
        "formats": quarto_core::pandoc_request::formats::PANDOC_FORMATS,
    }))
    .unwrap()
}

// ============================================================================
// DOCUMENT IMPORT (epic `2026-10-03-document-import-epic.md`, interface 2)
// ============================================================================
//
// Thin wrappers over `quarto_core::import`. Rust owns everything about an import except
// running pandoc and handling image bytes (I9): none of these takes or returns image bytes.

/// JSON `{ formats: [{ id, label, extensions, mime_types }], max_source_bytes }`: the formats
/// the importer reads and the source size cap. The single source for the picker's `accept`
/// filter, drop interception and the size check (I19); TS keeps no copy.
#[wasm_bindgen]
pub fn get_import_formats() -> String {
    quarto_core::import::formats::format_table_json().to_string()
}

fn import_diagnostics_json(diags: &[DiagnosticMessage]) -> serde_json::Value {
    serde_json::to_value(diagnostics_to_json(diags, &SourceContext::default()))
        .unwrap_or_else(|_| serde_json::json!([]))
}

/// Validate a source file and build its pandoc request. JSON
/// `{ success, diagnostics, format?, request?, share_tree?, source_path? }`. The extension is
/// checked first (Q-24-1, case-insensitive), then `size` (Q-24-2); with an empty `sha256_hex`
/// that is all (validation only: no `request`). Otherwise `size` must be the length of the
/// bytes actually read, and the response carries the request, the empty share tree it uses
/// and the source's virtual path. `size` is an `f64` because a `u64` would cross as a BigInt.
#[wasm_bindgen]
pub fn prepare_import(file_name: &str, size: f64, sha256_hex: &str) -> String {
    if !size.is_finite() || size < 0.0 {
        let diags = vec![quarto_core::import::report::internal_error(
            "the source's size is not a non-negative number",
        )];
        return serde_json::json!({
            "success": false,
            "diagnostics": import_diagnostics_json(&diags),
        })
        .to_string();
    }
    let outcome = quarto_core::import::request::prepare_import(file_name, size as u64, sha256_hex);
    let mut out = serde_json::json!({
        "success": outcome.success,
        "diagnostics": import_diagnostics_json(&outcome.diagnostics),
    });
    if let Some(format) = outcome.format {
        out["format"] = format.into();
    }
    if let Some(request) = &outcome.request {
        out["request"] = serde_json::to_value(request).unwrap_or(serde_json::Value::Null);
    }
    if let Some(tree) = &outcome.share_tree {
        out["share_tree"] = serde_json::to_value(tree).unwrap_or(serde_json::Value::Null);
    }
    if let Some(path) = outcome.source_path {
        out["source_path"] = path.into();
    }
    out.to_string()
}

/// Turn pandoc's JSON into qmd. JSON `{ success, diagnostics, qmd?, media_plan? }` with
/// `media_plan: [{ pandoc_path, project_path }]`. `target_qmd_path` and every
/// `project_path` are project-relative, `/`-separated, with no leading slash.
/// `media_manifest_json` is the interface-2 manifest. `format` is the pandoc reader name
/// `prepare_import` returned; it is optional and only `pptx` changes the output (I6).
/// A fatal error (Q-24-12) is `success: false` with no `qmd`.
#[wasm_bindgen]
pub fn finish_import(
    json_text: &str,
    stderr: &str,
    target_qmd_path: &str,
    media_manifest_json: &str,
    format: Option<String>,
) -> String {
    let outcome = quarto_core::import::finish_import(
        json_text,
        stderr,
        target_qmd_path,
        media_manifest_json,
        format.as_deref(),
    );
    let mut out = serde_json::json!({
        "success": outcome.success,
        "diagnostics": import_diagnostics_json(&outcome.diagnostics),
    });
    if let Some(qmd) = outcome.qmd {
        out["qmd"] = qmd.into();
    }
    if let Some(plan) = &outcome.media_plan {
        out["media_plan"] = serde_json::to_value(plan).unwrap_or(serde_json::Value::Null);
    }
    out.to_string()
}

/// Turn a failed import run into Q-24 diagnostics. JSON `{ diagnostics }`. `kind` is the
/// host's `RunFailureKind`; `status` is `null` when pandoc didn't exit (crash, timeout).
#[wasm_bindgen]
pub fn classify_import_failure(kind: &str, status: Option<i32>, stderr: &str) -> String {
    let diagnostics = quarto_core::import::classify_import_failure(kind, status, stderr);
    serde_json::json!({ "diagnostics": import_diagnostics_json(&diagnostics) }).to_string()
}

thread_local! {
    /// Discovered projects, keyed by the directory the lookup started from and
    /// valid for one VFS generation (`VirtualFileSystem::generation`). A
    /// document's editor buffer is resolved on every keystroke; discovery
    /// (reading and parsing `_quarto.yml`, listing the project) must not be.
    static PROJECT_CACHE: RefCell<std::collections::HashMap<std::path::PathBuf, (u64, Rc<ProjectContext>)>> =
        RefCell::new(std::collections::HashMap::new());
    /// (hits, misses) of [`PROJECT_CACHE`], for the wasm tests.
    static PROJECT_CACHE_STATS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
}

/// The project around `path`, discovered once per VFS generation.
fn cached_project(path: &Path) -> Result<Rc<ProjectContext>, String> {
    let runtime = get_runtime();
    let generation = runtime.vfs_generation();
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    if let Some(project) = PROJECT_CACHE.with(|c| {
        c.borrow()
            .get(&dir)
            .filter(|(g, _)| *g == generation)
            .map(|(_, p)| Rc::clone(p))
    }) {
        PROJECT_CACHE_STATS.with(|s| s.set((s.get().0 + 1, s.get().1)));
        return Ok(project);
    }
    // A buffer whose file is not in the VFS yet (a just-created document) is discovered from its
    // directory: discovery from a file needs the file to exist.
    let start = if runtime.is_file(path).unwrap_or(false) {
        path
    } else {
        dir.as_path()
    };
    let project = Rc::new(
        ProjectContext::discover(start, runtime)
            .map_err(|e| format!("Failed to discover project context: {e}"))?,
    );
    PROJECT_CACHE_STATS.with(|s| s.set((s.get().0, s.get().1 + 1)));
    PROJECT_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        // Entries of an older generation can never be used again.
        c.retain(|_, (g, _)| *g == generation);
        c.insert(dir, (generation, Rc::clone(&project)));
    });
    Ok(project)
}

/// `{ hits, misses }` of the resolver's project cache. Test support.
#[wasm_bindgen]
pub fn project_cache_stats() -> String {
    let (hits, misses) = PROJECT_CACHE_STATS.with(|s| s.get());
    serde_json::json!({ "hits": hits, "misses": misses }).to_string()
}

/// Options of [`resolve_pandoc_formats`]: the editor buffer, the requested
/// format (`to`) and the call's runtime metadata (F8-D2).
#[derive(Default)]
struct ResolveFormatsOptions {
    content_override: Option<String>,
    to: Option<String>,
    metadata: Option<serde_json::Value>,
    /// The host has the native render route (the `q2 preview` embed and viewer): a native-only
    /// format (`latex-pdf`) resolves as a download instead of `neither` (plan 8.5a).
    native_render: bool,
}

fn parse_resolve_formats_options(
    options: Option<JsValue>,
) -> Result<ResolveFormatsOptions, String> {
    let mut out = ResolveFormatsOptions::default();
    let Some(options) = options.filter(|o| !o.is_undefined() && !o.is_null()) else {
        return Ok(out);
    };
    if !options.is_object() {
        return Err("options must be an object".to_string());
    }
    let content =
        js_sys::Reflect::get(&options, &"contentOverride".into()).unwrap_or(JsValue::UNDEFINED);
    if !content.is_undefined() && !content.is_null() {
        out.content_override = Some(
            content
                .as_string()
                .ok_or_else(|| "options.contentOverride must be a string".to_string())?,
        );
    }
    let native =
        js_sys::Reflect::get(&options, &"nativeRender".into()).unwrap_or(JsValue::UNDEFINED);
    if !native.is_undefined() && !native.is_null() {
        out.native_render = native
            .as_bool()
            .ok_or_else(|| "options.nativeRender must be a boolean".to_string())?;
    }
    let PreviewOptions { to, metadata, .. } = parse_preview_options(Some(options))?;
    out.to = to;
    out.metadata = metadata;
    Ok(out)
}

/// The project-aware format resolver (D8.7), the same resolver the render
/// entries use: the document's own `format:` keys (the first is its format),
/// else the `_metadata.yml` chain's, else the surrounding `_quarto.yml`'s, else
/// `html`. The request is for a chapter (the preview's scope).
///
/// `options.contentOverride` is the editor buffer: when present its front
/// matter is read instead of the VFS copy of `path`. `options.nativeRender`
/// (boolean) says the host has the native render route, so `latex-pdf` resolves
/// as a `download` instead of `neither`.
///
/// JSON `{ success, error?, source, key, class, pseudoFormat, scope, formats:
/// [{ key, class }], book }` with `source` one of `document | project |
/// default`, `class` one of `preview | download | neither`, and `key`/`class`
/// the document's own resolved format (`formats[0]`; a `typst` document
/// resolves to `typst-pdf`). `pseudoFormat` is the format the live preview
/// renders `key` with, or `null`. `formats` keeps every declared key.
#[wasm_bindgen]
pub fn resolve_pandoc_formats(path: &str, options: Option<JsValue>) -> String {
    let error = |error: String| serde_json::json!({ "success": false, "error": error }).to_string();
    let options = match parse_resolve_formats_options(options) {
        Ok(o) => o,
        Err(e) => return error(e),
    };
    let path = Path::new(path);
    // `metadata` is this call's runtime layer, in an overlay as everywhere
    // (FR12), so it is never process state.
    let overlay = overlay_with_metadata(None, options.metadata);
    let runtime_arc = render_runtime(overlay.as_ref());
    let runtime = runtime_arc.as_ref();
    let content = match options.content_override {
        Some(c) => c,
        None => match runtime.file_read_string(path) {
            Ok(c) => c,
            Err(e) => return error(format!("Failed to read file: {e}")),
        },
    };
    let project = match cached_project(path) {
        Ok(p) => p,
        Err(e) => return error(e),
    };
    let resolved = quarto_core::pandoc_request::formats::resolve_document_formats_in_with(
        &project,
        path,
        &content,
        runtime,
        options.to.as_deref(),
        options.native_render,
    );
    let mut value = serde_json::to_value(&resolved).unwrap();
    value["success"] = serde_json::Value::Bool(true);
    if let Some(first) = resolved.formats.first() {
        value["key"] = first.key.clone().into();
        value["class"] = serde_json::to_value(first.class).unwrap();
        value["pseudoFormat"] =
            quarto_core::pandoc_request::formats::preview_pseudo_format(&first.key).into();
    }
    value["scope"] = "chapter".into();
    value.to_string()
}

/// Single-doc render path — used by `render_qmd` directly and by
/// `render_page_in_project` when no `_quarto.yml` ancestor exists.
///
/// `prefer_preview_format` is `true` only when the call originates
/// from `render_page_for_preview`; in that mode `html` (including the
/// no-frontmatter default) maps to `q2-preview`.
/// `attribution_json`, when `Some`, is a serialized
/// [`quarto_core::attribution::types::TransportAttributionData`]
/// shipped by the hub-client. Installed on `ctx.attribution_provider`
/// so [`quarto_core::transforms::AttributionGenerateTransform`] +
/// [`quarto_core::transforms::AttributionRenderTransform`] fire from
/// inside the pipeline (they're registered in
/// [`quarto_core::pipeline::build_q2_preview_transform_pipeline`]).
/// `None` is byte-identical to today's output for every existing caller.
///
/// Returns the [`RenderResponse`] JSON string the JS layer expects.
async fn render_single_doc_to_response(
    path: &Path,
    content: &[u8],
    project: &ProjectContext,
    user_grammars: Option<JsUserGrammars>,
    prefer_preview_format: bool,
    // bd-lucp / bd-5yff4: recorded engine capture sequence for the
    // preview-time AST-splice path (one per engine, in order). Forwarded
    // to `render_qmd_to_preview_ast` (which folds them through
    // `CaptureSpliceStage`) on the preview branch. The HTML branch
    // ignores it (HTML renders don't consume captures in the WASM today —
    // `q2 render` natively runs engines instead).
    captures: quarto_core::pandoc_request::captures::CapturePayload,
    attribution_json: Option<String>,
    // When `Some`, use this format string verbatim instead of detecting
    // it from the content (and instead of `prefer_preview_format`
    // mapping). Used by `render_printable`, which coerces a preview
    // pseudo-format to its HTML-output equivalent so the HTML branch
    // runs. `None` preserves the detect-and-maybe-map behavior.
    format_override: Option<&str>,
    // The requested format (`to`; the live viewer's `--to`), which wins over
    // the document's and the project's (FR2). `None` for every other entry.
    requested_format: Option<&str>,
    // Whether to run the separate parent-less parse and return its JSON.
    capture_untransformed_ast: bool,
    // The render's runtime, already wrapped in the request's overlay by the
    // entry that created it (FR12); this function never wraps.
    runtime_arc: Arc<dyn SystemRuntime>,
) -> String {
    let doc = DocumentInfo::from_path(path);
    let binaries = BinaryDependencies::new();

    let content_str = std::str::from_utf8(content).unwrap_or("");
    let format_str = if let Some(ov) = format_override {
        ov.to_string()
    } else {
        let detected = resolve_entry_format(
            project,
            path,
            content_str,
            requested_format,
            runtime_arc.as_ref(),
        );
        if prefer_preview_format {
            map_format_for_preview(&detected).to_string()
        } else {
            detected
        }
    };
    let early = quarto_core::early::resolve_discovering(
        project,
        runtime_arc.as_ref(),
        path,
        content_str,
        &format_str,
    );
    let format = match Format::resolve(&format_str, &early) {
        Ok(f) => f,
        Err(e) => return error_response(e.to_string()),
    };

    let options = RenderOptions {
        verbose: false,
        execute: false,
        use_freeze: false,
        output_path: None,
    };

    let mut ctx = RenderContext::new(project, &doc, &format, &binaries).with_options(options);
    if let Some(provider) = user_grammars {
        ctx.user_grammar_provider = Some(std::rc::Rc::new(std::cell::RefCell::new(provider)));
    }
    if let Some(json) = attribution_json {
        ctx.attribution_provider = Some(Arc::new(
            quarto_core::attribution::PreBuiltAttributionProvider::new(json),
        ));
    }

    // Phase 5 VFS-root resolver — every artifact resolves under
    // `/.quarto/project-artifacts/...` so the post-processor can
    // read them from VFS at the matching path.
    let resolver = ResourceResolverContext::vfs_root("/.quarto/project-artifacts");
    ctx.resource_resolver = Some(resolver.clone());
    let source_name = path.to_string_lossy();

    // Dispatch on `format.pipeline_kind`: q2-preview runs the
    // q2-preview entry point and returns AST JSON; everything else
    // runs the HTML pipeline. Both branches share the same prelude
    // (RenderContext + resolver) and tail (VFS artifact flush +
    // RenderResponse construction with `skip_serializing_if = None`
    // on the unused payload field).
    let (html, ast_json, untransformed_ast_json, diagnostics, source_context) = match format
        .pipeline_kind
    {
        Some("preview") => {
            match render_qmd_to_preview_ast_with_capture(
                content,
                &source_name,
                &mut ctx,
                runtime_arc,
                None,
                captures,
                capture_untransformed_ast,
            )
            .await
            {
                Ok(out) => (
                    None,
                    Some(out.ast_json),
                    out.untransformed_ast_json,
                    out.diagnostics,
                    out.source_context,
                ),
                Err(e) => return render_error_response(e),
            }
        }
        _ => {
            // bd-uy4uygha: splice server-recorded captures into the HTML render
            // (hub-client's default `format: html` preview), the same way the
            // `preview` branch above does for the AST path.
            let config = HtmlRenderConfig::with_resolver(resolver.clone()).with_payload(captures);
            match render_qmd_to_html(content, &source_name, &mut ctx, &config, runtime_arc).await {
                Ok(out) => (
                    Some(out.html),
                    None,
                    None,
                    out.diagnostics,
                    out.source_context,
                ),
                Err(e) => return render_error_response(e),
            }
        }
    };

    // Populate VFS with artifacts — Phase 5 routes both
    // page- and project-scope artifacts under the same
    // synthetic root in vfs_root mode. Format-agnostic: both the
    // HTML pipeline's `RenderHtmlBodyStage` and the q2-preview
    // pipeline's `ResourceCollectorTransform` accumulate artifacts
    // on `ctx.artifacts` using the same resolver, so the iframe
    // (HTML or AST-iframe) finds the bytes at the matching VFS
    // path either way.
    //
    // The shared flush carries the bd-3gtn empty-content skip
    // (manifest entries must never be written) and the bd-q3bxnq2e
    // change-detection (byte-identical re-writes are skipped, so
    // unchanged theme CSS / fonts / JS are not re-cloned per
    // keystroke). See `quarto_core::artifact_flush`.
    let runtime = get_runtime();
    runtime.with_vfs_mut(|vfs| {
        quarto_core::flush_artifacts_to_vfs(&ctx.artifacts, &resolver, vfs);
    });

    let warnings = diagnostics_to_json(&diagnostics, &source_context);
    let theme_fingerprint = extract_theme_fingerprint(&ctx.artifacts);
    // bd-0rsk07il: the profile was bridged onto the RenderContext by
    // `run_pipeline` (via the `UnwrapProfileStage` stash).
    let comments = comments_to_json(ctx.document_profile.as_ref(), &source_context);
    serde_json::to_string(&RenderResponse {
        success: true,
        error: None,
        html,
        ast_json,
        format: Some(format.target_format.clone()),
        is_slides: format.target_format == "q2-slides",
        untransformed_ast_json,
        diagnostics: None,
        warnings: if warnings.is_empty() {
            None
        } else {
            Some(warnings)
        },
        pass1_failures: None,
        theme_fingerprint,
        comments,
    })
    .unwrap()
}

/// Pull the compiled theme fingerprint out of the artifact store. The
/// `CompileThemeCssStage` keys its artifact `css:theme:<fingerprint>`;
/// we recover the fingerprint from the suffix without re-hashing CSS
/// bytes. Returns `None` if no theme artifact was produced (q2-debug,
/// errors, single-doc renders without a `theme:` YAML key).
fn extract_theme_fingerprint(store: &quarto_core::ArtifactStore) -> Option<String> {
    store
        .get_by_prefix("css:theme:")
        .first()
        .and_then(|(key, _)| key.strip_prefix("css:theme:"))
        .map(|s| s.to_string())
}

/// Project-scoped render path — drives the orchestrator with
/// `RenderToHtmlRenderer` to produce just the active page in the
/// context of its surrounding project (sidebar, navbar, cross-doc
/// links, deduplicated theme CSS).
///
/// `attribution_json` is plumbed through to
/// `RenderToPreviewAstRenderer::with_attribution` on the q2-preview
/// branch (the active-page ctx is constructed inside the renderer's
/// `render()`, so installing the provider from here is impossible —
/// the builder is the attachment point). Ignored on the HTML
/// branch (q2-preview is the only consumer of attribution wire data
/// for v1; HTML CLI uses `data-attr-*` inline markup via a separate
/// transform).
async fn render_project_active_page_to_response(
    active_path: &Path,
    content: &[u8],
    mut project: ProjectContext,
    user_grammars: Option<JsUserGrammars>,
    prefer_preview_format: bool,
    // bd-pq72bplh: which application is driving this render. Decides
    // host-dependent diagnostics (Q-5-12) — deliberately separate from
    // `prefer_preview_format`, which is about format substitution and
    // only happens to correlate with the caller today.
    host: RenderHost,
    // bd-lucp / bd-5yff4: recorded engine capture sequence attached to
    // the q2-preview pass-2 renderer (one per engine, in order).
    // `RenderToPreviewAstRenderer::with_captures` threads them into every
    // per-doc `render_qmd_to_preview_ast` call; [`CaptureSpliceStage`]
    // inside the q2-preview pipeline folds the splices. The non-preview
    // branch ignores it.
    captures: quarto_core::pandoc_request::captures::CapturePayload,
    attribution_json: Option<String>,
    // The requested format (`to`), as for `render_single_doc_to_response`.
    requested_format: Option<&str>,
    // Whether this response owns an untransformed-AST capture. Project pass 2
    // remains capture-off regardless of this response-level flag.
    capture_untransformed_ast: bool,
    // The render's runtime, already wrapped in the request's overlay by the
    // entry that created it (FR12); this function never wraps.
    runtime_arc: Arc<dyn SystemRuntime>,
) -> String {
    use quarto_core::project::orchestrator::{project_type_for, ProjectPipeline, RenderMode};
    use quarto_core::project::pass2_renderer::{
        Pass2Payload, RenderToHtmlRenderer, RenderToPreviewAstRenderer,
    };

    // Detect format from the *active* file's content. (Pass 1 in
    // the orchestrator re-reads each file's bytes — for the active
    // file, those bytes are the freshly-edited buffer in VFS.)
    let active_bytes = match runtime_arc.file_read(active_path) {
        Ok(b) => b,
        Err(e) => return error_response(format!("Failed to read active file: {}", e)),
    };
    let content_str = std::str::from_utf8(&active_bytes).unwrap_or("");
    let detected = resolve_entry_format(
        &project,
        active_path,
        content_str,
        requested_format,
        runtime_arc.as_ref(),
    );
    let format_str = if prefer_preview_format {
        map_format_for_preview(&detected).to_string()
    } else {
        detected
    };
    let early = quarto_core::early::resolve_discovering(
        &project,
        runtime_arc.as_ref(),
        active_path,
        content_str,
        &format_str,
    );
    let format = match Format::resolve(&format_str, &early) {
        Ok(f) => f,
        Err(e) => return error_response(e.to_string()),
    };

    // Wrap once so both pipeline branches can clone the same `Rc`
    // into their renderer (bd-izfv). Plan 1's dispatch-on-`pipeline_kind`
    // refactor moved the `RenderToHtmlRenderer::new(...)` call into the
    // `_ =>` arm; the bd-izfv fix lives here as the per-renderer
    // attachment.
    let user_grammars_rc: Option<Rc<RefCell<JsUserGrammars>>> =
        user_grammars.map(|g| Rc::new(RefCell::new(g)));

    let project_type = project_type_for(&project);

    // Canonicalize the active path so it matches the form
    // `project.files` was filled with (Pass-2's `RenderMode::ActivePage`
    // filter compares absolute-path equality against `DocumentInfo.input`).
    let active_canonical = runtime_arc
        .canonicalize(active_path)
        .unwrap_or_else(|_| active_path.to_path_buf());

    // Dispatch on `format.pipeline_kind`. `pipeline_kind` is
    // `Option<&'static str>` (Copy), so reading it doesn't move
    // `format`, leaving it free to consume in the chosen branch.
    // Both renderers have `type Output = WasmPassTwoOutput;`
    // (commit 2's enum-payload payoff), so the resulting
    // `ProjectRenderSummary<WasmPassTwoOutput>` unifies across
    // arms and the downstream summary-handling code is shared.
    let kind = format.pipeline_kind;
    // Captured before `format` is moved into the pipeline below; signals the
    // SPA to render the AST with a reveal shell (Phase 1P).
    let is_slides = format.target_format == "q2-slides";
    // Likewise captured before the move: reported on the response so hosts
    // can tell which format the render actually ran with (bd-kltzdhle).
    let resolved_format = format.target_format.clone();
    let summary = match kind {
        Some("preview") => {
            let mut renderer = RenderToPreviewAstRenderer::new("/.quarto/project-artifacts");
            // bd-lucp / bd-5yff4: when captures are present, attach the
            // sequence to the renderer so `CaptureSpliceStage` (inserted
            // by `build_q2_preview_pipeline_stages`) can fold the recorded
            // engine output blocks into each per-doc AST.
            if !captures.is_empty() {
                renderer = renderer.with_captures(captures);
            }
            if let Some(json) = attribution_json {
                renderer = renderer.with_attribution(json);
            }
            let mut pipeline = ProjectPipeline::with_renderer(
                &mut project,
                project_type,
                format,
                format_str,
                runtime_arc,
                renderer,
            )
            .with_mode(RenderMode::ActivePage(active_canonical.clone()))
            // Every hub-client render is an authoring view: drafts are
            // always visible (bd-2hy80x1j, `project::drafts`).
            .with_audience(RenderAudience::Authoring);
            match pipeline.run().await {
                Ok(s) => s,
                Err(e) => return render_error_response(e),
            }
        }
        _ => {
            let mut renderer = RenderToHtmlRenderer::new("/.quarto/project-artifacts");
            if let Some(ref provider) = user_grammars_rc {
                renderer = renderer.with_user_grammars(provider.clone());
            }
            // bd-uy4uygha: splice the active page's captures into its HTML the
            // same way the `preview` branch does for the AST path.
            renderer = renderer.with_captures(captures);
            let mut pipeline = ProjectPipeline::with_renderer(
                &mut project,
                project_type,
                format,
                format_str,
                runtime_arc,
                renderer,
            )
            .with_mode(RenderMode::ActivePage(active_canonical.clone()))
            // Every hub-client render is an authoring view: drafts are
            // always visible (bd-2hy80x1j, `project::drafts`).
            .with_audience(RenderAudience::Authoring);
            match pipeline.run().await {
                Ok(s) => s,
                Err(e) => return render_error_response(e),
            }
        }
    };

    // Locate the active page's output. With `RenderMode::ActivePage`
    // the orchestrator emits exactly one entry — the active page.
    let active_output = match summary.outputs.into_iter().next() {
        Some(o) => o,
        None => {
            // No output. Three reasons in priority order:
            //   1. The active page itself failed Pass-1 (parse
            //      error / metadata error). The orchestrator
            //      drops the page from the index and Pass-2
            //      never sees it. Surface the structured
            //      diagnostics so the overlay can show the
            //      parse error instead of a generic message
            //      (bd-mwtf).
            //   2. Pass-2 failed (rare for the active-page
            //      mode but possible for renderer errors).
            //   3. Genuinely empty — fall through to the
            //      catch-all message.
            if let Some(failure) = summary
                .pass1_failures
                .iter()
                .find(|f| f.input == active_canonical)
            {
                return pass_failure_response("Pass 1", failure);
            }
            if let Some(failure) = summary.pass2_failures.into_iter().next() {
                return error_response(format!(
                    "Pass 2 failed for {}: {}",
                    failure.input.display(),
                    failure.error
                ));
            }
            return error_response("Project render produced no output for the active page");
        }
    };

    // Populate VFS with the active page's Page-scoped artifacts.
    // (Project-scoped artifacts were already flushed to VFS by
    // `WebsiteProjectType::post_render` → `flush_project_artifacts`
    // via the WASM renderer's vfs_root resolver.)
    //
    // The shared flush carries the bd-3gtn empty-content skip and the
    // bd-q3bxnq2e byte-identical-skip; see
    // `quarto_core::artifact_flush` and the matching call in
    // `render_single_doc_to_response`.
    let runtime = get_runtime();
    let resolver = ResourceResolverContext::vfs_root("/.quarto/project-artifacts");
    runtime.with_vfs_mut(|vfs| {
        quarto_core::flush_artifacts_to_vfs(&active_output.page_artifacts, &resolver, vfs);
    });

    // Per-page diagnostics + project-level diagnostics flow into a
    // single `warnings` array (Phase 9 §Decision 12). The JS layer
    // converts these to Monaco markers.
    let mut all_diags = active_output.diagnostics.clone();
    all_diags.extend(summary.project_diagnostics);
    // bd-w348iu63: project render scripts can't run in the browser —
    // surface a one-time warning instead of silently ignoring them.
    // bd-pq72bplh: host-dependent — `q2 preview`'s native server runs
    // pre-render scripts at boot, so only the hub host warns.
    if let Some(diag) = render_scripts_unsupported_once(host, &project.config) {
        all_diags.push(diag);
    }
    let warnings = diagnostics_to_json(&all_diags, &active_output.source_context);

    // Plan 2A item 11: theme fingerprint is captured at the
    // pass-2 renderer level (before drain_project_scoped) and
    // stashed on `WasmPassTwoOutput`. Surviving both website-merge
    // and default-project-flush paths.
    let theme_fingerprint_from_output = active_output.theme_fingerprint.clone();

    // bd-0rsk07il: the active page's profile travels on the Pass-2
    // output (captured from the per-page RenderContext by the
    // renderer); its comment summary rides the response.
    let comments = comments_to_json(
        active_output.document_profile.as_ref(),
        &active_output.source_context,
    );

    // Pass-1 failures for non-active-page files (bd-rqba). The
    // active page's own Pass-1 failure shortcuts above via
    // `pass_failure_response`, so anything reaching this branch
    // belongs to a sibling. Surface them as a dedicated
    // `pass1_failures` field — D1 in the plan: engine stays
    // policy-free, the hub-client / preview consumer renders them
    // as warnings while the CLI consumer (bd-creo) treats them
    // as a non-zero exit.
    let pass1_failures = pass1_failures_to_json(&summary.pass1_failures);

    // Dispatch on the renderer's payload shape: HTML render fills
    // `html`, q2-preview render (added in a later commit) fills
    // `ast_json`. The shared orchestrator code above doesn't care
    // which.
    let (html, ast_json) = match active_output.payload {
        Pass2Payload::Html(s) => (Some(s), None),
        Pass2Payload::AstJson(s) => (None, Some(s)),
    };

    // Capture the untransformed AST for the active page when this is an armed
    // q2-preview render (ast_json is populated). The filter keeps the false
    // path from parsing or serializing at all. Same capture logic as
    // quarto_core::pipeline::capture_untransformed_ast_json.
    let source_name = active_path.to_string_lossy();
    let untransformed_ast_json = ast_json
        .as_ref()
        .filter(|_| capture_untransformed_ast)
        .and_then(|_| {
            use pampa::wasm_entry_points::qmd_to_pandoc;
            use pampa::writers::json::{write_with_config, JsonConfig};
            let (ast, context) = qmd_to_pandoc(content).ok()?;
            let ast_ctx = pampa::pandoc::ASTContext {
                filenames: vec![source_name.to_string()],
                example_list_counter: std::cell::Cell::new(1),
                source_context: context.source_context.clone(),
                parent_source_info: None,
                file_id: quarto_source_map::FileId(0),
            };
            let json_config = JsonConfig {
                include_inline_locations: true,
                ..Default::default()
            };
            let mut buf = Vec::new();
            write_with_config(&ast, &ast_ctx, &mut buf, &json_config).ok()?;
            String::from_utf8(buf).ok()
        });

    serde_json::to_string(&RenderResponse {
        success: true,
        error: None,
        html,
        ast_json,
        format: Some(resolved_format),
        is_slides,
        untransformed_ast_json,
        diagnostics: None,
        warnings: if warnings.is_empty() {
            None
        } else {
            Some(warnings)
        },
        pass1_failures: if pass1_failures.is_empty() {
            None
        } else {
            Some(pass1_failures)
        },
        theme_fingerprint: theme_fingerprint_from_output,
        comments,
    })
    .unwrap()
}

/// bd-w348iu63 / bd-pq72bplh: once-per-session Q-5-12 warning when the
/// project declares `project.pre-render` / `project.post-render`
/// scripts the current host cannot run. The host-dependent decision
/// and message live in
/// [`quarto_core::project::render_scripts::render_scripts_unsupported_diagnostic`]
/// (pure: [`RenderHost::NativePreview`] never warns, because `q2
/// preview`'s native server ran the pre-render scripts at boot); this
/// wrapper adds the once-per-session gate. Returns `None` when the
/// host/config combination doesn't warrant a warning or the warning
/// already fired. WASM is single-threaded, but `AtomicBool` keeps the
/// static safe by construction.
fn render_scripts_unsupported_once(
    host: RenderHost,
    config: &ProjectConfig,
) -> Option<DiagnosticMessage> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WARNED: AtomicBool = AtomicBool::new(false);
    let diag =
        quarto_core::project::render_scripts::render_scripts_unsupported_diagnostic(host, config)?;
    if WARNED.swap(true, Ordering::Relaxed) {
        return None;
    }
    Some(diag)
}

/// Build a `success: false` response with no diagnostics.
fn error_response(msg: impl Into<String>) -> String {
    serde_json::to_string(&RenderResponse {
        success: false,
        error: Some(msg.into()),
        html: None,
        ast_json: None,
        format: None,
        is_slides: false,
        untransformed_ast_json: None,
        diagnostics: None,
        warnings: None,
        pass1_failures: None,
        theme_fingerprint: None,
        comments: None,
    })
    .unwrap()
}

/// Build a `success: false` response, attaching parser diagnostics
/// when available.
fn render_error_response(e: QuartoError) -> String {
    let (error_msg, diagnostics) = match &e {
        QuartoError::Parse(parse_error) => {
            let diags = diagnostics_to_json(&parse_error.diagnostics, &parse_error.source_context);
            (e.to_string(), Some(diags))
        }
        _ => (e.to_string(), None),
    };
    serde_json::to_string(&RenderResponse {
        success: false,
        error: Some(error_msg),
        html: None,
        ast_json: None,
        format: None,
        is_slides: false,
        untransformed_ast_json: None,
        diagnostics,
        warnings: None,
        pass1_failures: None,
        theme_fingerprint: None,
        comments: None,
    })
    .unwrap()
}

/// Build a `success: false` response from a [`FileFailure`] when a
/// project-render pass dropped the active page (Pass-1 parse error
/// or Pass-2 render error). The structured diagnostics, when
/// present, become Monaco markers + the in-app preview overlay
/// snippet (bd-mwtf).
///
/// `phase` is a short label like "Pass 1" / "Pass 2" prepended to
/// the error string.
fn pass_failure_response(
    phase: &str,
    failure: &quarto_core::project::orchestrator::FileFailure,
) -> String {
    let diagnostics = match &failure.source_context {
        Some(ctx) if !failure.diagnostics.is_empty() => {
            Some(diagnostics_to_json(&failure.diagnostics, ctx))
        }
        _ => None,
    };
    serde_json::to_string(&RenderResponse {
        success: false,
        error: Some(format!(
            "{} failed for {}: {}",
            phase,
            failure.input.display(),
            failure.error
        )),
        html: None,
        ast_json: None,
        format: None,
        is_slides: false,
        untransformed_ast_json: None,
        diagnostics,
        warnings: None,
        pass1_failures: None,
        theme_fingerprint: None,
        comments: None,
    })
    .unwrap()
}

/// Get a built-in template as a JSON bundle.
///
/// # Arguments
/// * `name` - Template name ("html5" or "plain")
///
/// # Returns
/// Template bundle JSON or `{ "error": "..." }`
#[wasm_bindgen]
pub fn get_builtin_template(name: &str) -> String {
    pampa::wasm_entry_points::get_builtin_template_json(name)
}

// ============================================================================
// PROJECT CREATION API
// ============================================================================
//
// These functions provide the WASM entry points for creating new Quarto projects.
// They use the quarto-project-create crate, which renders its scaffold templates
// with quarto-doctemplate (pure Rust — no JS bridge involved).

use quarto_project_create::{
    choices_for, choices_grouped_by_path, create_project_from_choice, CreateFromChoiceOptions,
    ScaffoldedFile, Surface,
};

/// A project choice for JSON serialization.
#[derive(Serialize)]
struct JsonProjectChoice {
    /// Unique identifier (e.g., "website", "blog")
    id: String,
    /// Display name (e.g., "Website", "Blog")
    name: String,
    /// Short description
    description: String,
    /// Seeded into a new user's "Examples / Templates" collection (bd-3fwtdhil)
    seed: bool,
    /// Hierarchical group labels for the New menu (bd-q33ylfxf)
    path: Vec<String>,
}

/// A described group of choices (bd-q33ylfxf): the New menu shows
/// `description` as subtext under the group's item.
#[derive(Serialize)]
struct JsonChoiceGroup {
    path: Vec<String>,
    description: String,
}

/// Response for get_project_choices().
#[derive(Serialize)]
struct ProjectChoicesResponse {
    success: bool,
    choices: Vec<JsonProjectChoice>,
    /// Only the groups the registry describes.
    groups: Vec<JsonChoiceGroup>,
}

/// A project file for JSON serialization.
#[derive(Serialize)]
struct JsonProjectFile {
    /// Relative path within the project
    path: String,
    /// Content type: "text" or "binary"
    content_type: String,
    /// File content (string for text, base64 for binary)
    content: String,
    /// MIME type (only for binary files)
    #[serde(skip_serializing_if = "Option::is_none")]
    mime_type: Option<String>,
}

/// Response for create_project().
#[derive(Serialize)]
struct CreateProjectResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<JsonProjectFile>>,
}

impl CreateProjectResponse {
    fn error(msg: &str) -> String {
        serde_json::to_string(&CreateProjectResponse {
            success: false,
            error: Some(msg.to_string()),
            files: None,
        })
        .unwrap()
    }

    fn ok(files: Vec<JsonProjectFile>) -> String {
        serde_json::to_string(&CreateProjectResponse {
            success: true,
            error: None,
            files: Some(files),
        })
        .unwrap()
    }
}

/// Get available project choices for the Create Project UI.
///
/// Returns a list of project types that can be created. Each choice has
/// an id, display name, and description suitable for showing in a dropdown
/// or selection list.
///
/// # Returns
/// JSON: `{ "success": true, "choices": [{ "id": "website", "name": "Website", "description": "..." }, ...] }`
///
/// # Example
/// ```javascript
/// const response = JSON.parse(get_project_choices());
/// // Show choices in a dropdown
/// response.choices.forEach(choice => {
///     dropdown.addOption(choice.id, choice.name);
/// });
/// ```
#[wasm_bindgen]
pub fn get_project_choices() -> String {
    // The hub surface: every implemented choice, including the ones
    // `q2 create project` deliberately hides (bd-d147nkqx).
    let choices: Vec<JsonProjectChoice> = choices_for(Surface::Hub)
        .into_iter()
        .map(|c| JsonProjectChoice {
            id: c.id,
            name: c.name,
            description: c.description,
            seed: c.seed,
            path: c.path,
        })
        .collect();
    let groups: Vec<JsonChoiceGroup> = choices_grouped_by_path(Surface::Hub)
        .into_iter()
        .filter_map(|g| {
            g.description.map(|d| JsonChoiceGroup {
                path: g.path,
                description: d.to_string(),
            })
        })
        .collect();

    serde_json::to_string(&ProjectChoicesResponse {
        success: true,
        choices,
        groups,
    })
    .unwrap()
}

/// Create a new Quarto project.
///
/// Creates a project scaffold based on the selected choice and title.
/// Returns a list of files with their paths and contents.
///
/// For text files, content is returned as a UTF-8 string.
/// For binary files, content is returned as a base64-encoded string.
///
/// # Arguments
/// * `choice_id` - The project choice ID (from get_project_choices)
/// * `title` - The project title (used in _quarto.yml and document titles)
///
/// # Returns
/// JSON: `{ "success": true, "files": [...] }` or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const response = JSON.parse(create_project("website", "My Website"));
/// if (response.success) {
///     for (const file of response.files) {
///         if (file.content_type === "text") {
///             await createTextDocument(file.path, file.content);
///         } else {
///             const bytes = base64ToUint8Array(file.content);
///             await createBinaryDocument(file.path, bytes, file.mime_type);
///         }
///     }
/// }
/// ```
#[wasm_bindgen]
pub fn create_project(choice_id: &str, title: &str) -> String {
    use base64::Engine;

    // Create project options
    let options = CreateFromChoiceOptions::new(choice_id, title);

    // Create the project
    match create_project_from_choice(options) {
        Ok(files) => {
            let json_files: Vec<JsonProjectFile> = files
                .into_iter()
                .map(|f| match f {
                    ScaffoldedFile::Text { path, content } => JsonProjectFile {
                        path: path.to_string_lossy().to_string(),
                        content_type: "text".to_string(),
                        content,
                        mime_type: None,
                    },
                    ScaffoldedFile::Binary {
                        path,
                        content,
                        mime_type,
                    } => JsonProjectFile {
                        path: path.to_string_lossy().to_string(),
                        content_type: "binary".to_string(),
                        content: base64::engine::general_purpose::STANDARD.encode(&content),
                        mime_type: Some(mime_type),
                    },
                })
                .collect();

            CreateProjectResponse::ok(json_files)
        }
        Err(e) => CreateProjectResponse::error(&e.to_string()),
    }
}

// ============================================================================
// LSP INTELLIGENCE API
// ============================================================================
//
// These functions provide the WASM entry points for language intelligence
// features (document symbols, diagnostics, folding ranges).
//
// They use quarto-lsp-core which is transport-agnostic and compiles to both
// native and WASM targets.

use quarto_lsp_core::{
    analyze_document, get_semantic_tokens, Document, DocumentAnalysisJson, SemanticToken,
    QMD_TOKEN_LEGEND,
};

/// Response for LSP analyze_document().
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LspAnalyzeResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    symbols: Option<Vec<quarto_lsp_core::Symbol>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    folding_ranges: Option<Vec<quarto_lsp_core::FoldingRange>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostics: Option<Vec<quarto_lsp_core::Diagnostic>>,
}

impl LspAnalyzeResponse {
    fn ok(analysis: DocumentAnalysisJson) -> String {
        serde_json::to_string(&LspAnalyzeResponse {
            success: true,
            error: None,
            symbols: Some(analysis.symbols),
            folding_ranges: Some(analysis.folding_ranges),
            diagnostics: Some(analysis.diagnostics),
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&LspAnalyzeResponse {
            success: false,
            error: Some(msg.to_string()),
            symbols: None,
            folding_ranges: None,
            diagnostics: None,
        })
        .unwrap()
    }
}

/// Response for LSP get_symbols().
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LspSymbolsResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    symbols: Option<Vec<quarto_lsp_core::Symbol>>,
}

impl LspSymbolsResponse {
    fn ok(symbols: Vec<quarto_lsp_core::Symbol>) -> String {
        serde_json::to_string(&LspSymbolsResponse {
            success: true,
            error: None,
            symbols: Some(symbols),
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&LspSymbolsResponse {
            success: false,
            error: Some(msg.to_string()),
            symbols: None,
        })
        .unwrap()
    }
}

/// Response for LSP get_folding_ranges().
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LspFoldingRangesResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    folding_ranges: Option<Vec<quarto_lsp_core::FoldingRange>>,
}

impl LspFoldingRangesResponse {
    fn ok(ranges: Vec<quarto_lsp_core::FoldingRange>) -> String {
        serde_json::to_string(&LspFoldingRangesResponse {
            success: true,
            error: None,
            folding_ranges: Some(ranges),
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&LspFoldingRangesResponse {
            success: false,
            error: Some(msg.to_string()),
            folding_ranges: None,
        })
        .unwrap()
    }
}

/// Response for LSP get_diagnostics().
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LspDiagnosticsResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostics: Option<Vec<quarto_lsp_core::Diagnostic>>,
}

impl LspDiagnosticsResponse {
    fn ok(diagnostics: Vec<quarto_lsp_core::Diagnostic>) -> String {
        serde_json::to_string(&LspDiagnosticsResponse {
            success: true,
            error: None,
            diagnostics: Some(diagnostics),
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&LspDiagnosticsResponse {
            success: false,
            error: Some(msg.to_string()),
            diagnostics: None,
        })
        .unwrap()
    }
}

/// Response for LSP get_semantic_tokens().
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LspSemanticTokensResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens: Option<Vec<SemanticToken>>,
}

impl LspSemanticTokensResponse {
    fn ok(tokens: Vec<SemanticToken>) -> String {
        serde_json::to_string(&LspSemanticTokensResponse {
            success: true,
            error: None,
            tokens: Some(tokens),
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&LspSemanticTokensResponse {
            success: false,
            error: Some(msg.to_string()),
            tokens: None,
        })
        .unwrap()
    }
}

/// Analyze a document in the VFS, returning all intelligence data.
///
/// This is the primary entry point for hub-client intelligence.
/// Performs a single parse and extracts symbols, folding ranges, and diagnostics.
///
/// # Arguments
/// * `path` - Path to the file in VFS (e.g., "index.qmd")
///
/// # Returns
/// JSON: `{ "success": true, "symbols": [...], "foldingRanges": [...], "diagnostics": [...] }`
/// or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const result = JSON.parse(lsp_analyze_document("index.qmd"));
/// if (result.success) {
///     console.log("Symbols:", result.symbols);
///     console.log("Folding ranges:", result.foldingRanges);
///     console.log("Diagnostics:", result.diagnostics);
/// }
/// ```
#[wasm_bindgen]
pub fn lsp_analyze_document(path: &str) -> String {
    let runtime = get_runtime();
    let file_path = Path::new(path);

    // Read the file from VFS
    let content = match runtime.file_read(file_path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return LspAnalyzeResponse::error("File is not valid UTF-8"),
        },
        Err(e) => return LspAnalyzeResponse::error(&format!("Failed to read file: {}", e)),
    };

    // Create document and analyze
    let doc = Document::new(path, &content);
    let analysis = analyze_document(&doc);

    // Convert to JSON-serializable format
    let json_analysis: DocumentAnalysisJson = analysis.into();
    LspAnalyzeResponse::ok(json_analysis)
}

/// Get document symbols for a file in the VFS.
///
/// Convenience wrapper around lsp_analyze_document() for callers
/// who only need symbols.
///
/// # Arguments
/// * `path` - Path to the file in VFS (e.g., "index.qmd")
///
/// # Returns
/// JSON: `{ "success": true, "symbols": [...] }` or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const result = JSON.parse(lsp_get_symbols("index.qmd"));
/// if (result.success) {
///     for (const symbol of result.symbols) {
///         console.log(symbol.name, symbol.kind);
///     }
/// }
/// ```
#[wasm_bindgen]
pub fn lsp_get_symbols(path: &str) -> String {
    let runtime = get_runtime();
    let file_path = Path::new(path);

    // Read the file from VFS
    let content = match runtime.file_read(file_path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return LspSymbolsResponse::error("File is not valid UTF-8"),
        },
        Err(e) => return LspSymbolsResponse::error(&format!("Failed to read file: {}", e)),
    };

    // Create document and analyze
    let doc = Document::new(path, &content);
    let analysis = analyze_document(&doc);

    LspSymbolsResponse::ok(analysis.symbols)
}

/// Get folding ranges for a file in the VFS.
///
/// Folding ranges include:
/// - YAML frontmatter (`---` to `---`)
/// - Code cells (` ```{lang}` to ` ``` `)
/// - Sections (header to next same-level-or-higher header)
///
/// # Arguments
/// * `path` - Path to the file in VFS (e.g., "index.qmd")
///
/// # Returns
/// JSON: `{ "success": true, "foldingRanges": [...] }` or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const result = JSON.parse(lsp_get_folding_ranges("index.qmd"));
/// if (result.success) {
///     for (const range of result.foldingRanges) {
///         console.log(`Fold: line ${range.startLine} to ${range.endLine}`);
///     }
/// }
/// ```
#[wasm_bindgen]
pub fn lsp_get_folding_ranges(path: &str) -> String {
    let runtime = get_runtime();
    let file_path = Path::new(path);

    // Read the file from VFS
    let content = match runtime.file_read(file_path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return LspFoldingRangesResponse::error("File is not valid UTF-8"),
        },
        Err(e) => return LspFoldingRangesResponse::error(&format!("Failed to read file: {}", e)),
    };

    // Create document and analyze
    let doc = Document::new(path, &content);
    let analysis = analyze_document(&doc);

    LspFoldingRangesResponse::ok(analysis.folding_ranges)
}

/// Get diagnostics for a file in the VFS.
///
/// Returns rich diagnostics matching quarto-error-reporting::DiagnosticMessage
/// structure, including title, problem, hints, and details.
///
/// # Arguments
/// * `path` - Path to the file in VFS (e.g., "index.qmd")
///
/// # Returns
/// JSON: `{ "success": true, "diagnostics": [...] }` or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const result = JSON.parse(lsp_get_diagnostics("index.qmd"));
/// if (result.success) {
///     for (const diag of result.diagnostics) {
///         console.log(`${diag.severity}: ${diag.title}`);
///         if (diag.problem) console.log(`  Problem: ${diag.problem.content}`);
///         for (const hint of diag.hints) {
///             console.log(`  Hint: ${hint.content}`);
///         }
///     }
/// }
/// ```
#[wasm_bindgen]
pub fn lsp_get_diagnostics(path: &str) -> String {
    let runtime = get_runtime();
    let file_path = Path::new(path);

    // Read the file from VFS
    let content = match runtime.file_read(file_path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return LspDiagnosticsResponse::error("File is not valid UTF-8"),
        },
        Err(e) => return LspDiagnosticsResponse::error(&format!("Failed to read file: {}", e)),
    };

    // Create document and analyze
    let doc = Document::new(path, &content);
    let analysis = analyze_document(&doc);

    LspDiagnosticsResponse::ok(analysis.diagnostics)
}

/// Get semantic tokens for a file in the VFS — drives Monaco's
/// `DocumentSemanticTokensProvider` for `.qmd` syntax highlighting (qmd
/// structure + frontmatter YAML + code-cell interiors).
///
/// Tokens are absolute `{ line, character, length, tokenType, modifiers }`
/// (UTF-16 code units); the client delta-encodes them into Monaco's 5-tuple
/// form. `tokenType` indexes [`lsp_get_token_legend`].
///
/// # Arguments
/// * `path` - Path to the file in VFS (e.g., "index.qmd")
///
/// # Returns
/// JSON: `{ "success": true, "tokens": [...] }` or `{ "success": false, "error": "..." }`.
/// An empty document yields `{ "success": true, "tokens": [] }`. Never panics
/// across the boundary and never returns a partial/garbage list.
#[wasm_bindgen]
pub fn lsp_get_semantic_tokens(path: &str) -> String {
    let runtime = get_runtime();
    let file_path = Path::new(path);

    let content = match runtime.file_read(file_path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return LspSemanticTokensResponse::error("File is not valid UTF-8"),
        },
        Err(e) => return LspSemanticTokensResponse::error(&format!("Failed to read file: {}", e)),
    };

    let doc = Document::new(path, &content);
    LspSemanticTokensResponse::ok(get_semantic_tokens(&doc))
}

/// Return the Monaco token-type legend (`QMD_TOKEN_LEGEND`) as a JSON array.
///
/// Rust is the source of truth. This export is the **drift-guard test oracle**,
/// not what the provider's `getLegend()` calls — that reads a checked-in TS
/// constant synchronously (the WASM module is initialised lazily, after the
/// provider is registered). A hub-client test asserts the TS constant
/// deep-equals this.
#[wasm_bindgen]
pub fn lsp_get_token_legend() -> String {
    serde_json::to_string(QMD_TOKEN_LEGEND).unwrap()
}

// ============================================================================
// SASS COMPILATION API
// ============================================================================
//
// These functions provide direct access to SASS compilation for use with
// JavaScript-side caching. The hub-client can call these functions and
// implement LRU caching in IndexedDB around the compilation results.

/// Response for SASS compilation.
#[derive(Serialize)]
struct SassCompileResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl SassCompileResponse {
    fn ok(css: String) -> String {
        serde_json::to_string(&SassCompileResponse {
            success: true,
            css: Some(css),
            error: None,
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&SassCompileResponse {
            success: false,
            css: None,
            error: Some(msg.to_string()),
        })
        .unwrap()
    }
}

/// Check if SASS compilation is available.
///
/// # Returns
/// `true` if SASS compilation is available, `false` otherwise.
#[wasm_bindgen]
pub fn sass_available() -> bool {
    get_runtime().sass_available()
}

/// Get the name of the SASS compiler being used.
///
/// # Returns
/// The compiler name (e.g., "dart-sass") or null if not available.
#[wasm_bindgen]
pub fn sass_compiler_name() -> Option<String> {
    get_runtime().sass_compiler_name().map(|s| s.to_string())
}

/// Compile SCSS to CSS.
///
/// This function compiles SCSS source code to CSS using dart-sass (via the JS bridge).
/// The result can be cached by the JavaScript caller to avoid recompilation.
///
/// # Arguments
/// * `scss` - The SCSS source code to compile
/// * `minified` - Whether to produce minified output
/// * `load_paths_json` - JSON array of additional load paths for @use/@import resolution
///
/// # Returns
/// JSON: `{ "success": true, "css": "..." }` or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const result = JSON.parse(await compile_scss(
///     "$primary: blue; .btn { color: $primary; }",
///     false,
///     '["/__quarto_resources__/bootstrap/scss"]'
/// ));
/// if (result.success) {
///     console.log("Compiled CSS:", result.css);
/// } else {
///     console.error("Compilation failed:", result.error);
/// }
/// ```
#[wasm_bindgen]
pub async fn compile_scss(scss: &str, minified: bool, load_paths_json: &str) -> String {
    use std::path::PathBuf;

    let runtime = get_runtime();

    // Check if SASS is available
    if !runtime.sass_available() {
        return SassCompileResponse::error("SASS compilation is not available");
    }

    // Parse load paths from JSON
    let load_paths: Vec<PathBuf> = match serde_json::from_str::<Vec<String>>(load_paths_json) {
        Ok(paths) => paths.into_iter().map(PathBuf::from).collect(),
        Err(e) => {
            return SassCompileResponse::error(&format!("Invalid load_paths JSON: {}", e));
        }
    };

    // Compile SCSS
    match runtime.compile_sass(scss, &load_paths, minified).await {
        Ok(out) => SassCompileResponse::ok(out.css),
        Err(e) => SassCompileResponse::error(&format!("{}", e)),
    }
}

/// Compile SCSS with default Bootstrap load paths.
///
/// Convenience function that automatically includes the embedded Bootstrap SCSS
/// in the load paths. Use this when compiling SCSS that depends on Bootstrap.
///
/// # Arguments
/// * `scss` - The SCSS source code to compile
/// * `minified` - Whether to produce minified output
///
/// # Returns
/// JSON: `{ "success": true, "css": "..." }` or `{ "success": false, "error": "..." }`
#[wasm_bindgen]
pub async fn compile_scss_with_bootstrap(scss: &str, minified: bool) -> String {
    // Default load path includes embedded Bootstrap SCSS
    let load_paths = format!("[\"{}/bootstrap/scss\"]", RESOURCE_PATH_PREFIX);
    compile_scss(scss, minified, &load_paths).await
}

/// Compile CSS for a specific theme name.
///
/// Convenience function for compiling a single built-in Bootswatch theme.
/// Use this when you know the exact theme name (e.g., from a UI selection).
///
/// # Arguments
/// * `theme_name` - The Bootswatch theme name (e.g., "cosmo", "darkly", "flatly")
/// * `minified` - Whether to produce minified output
///
/// # Returns
/// JSON: `{ "success": true, "css": "..." }` or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const result = JSON.parse(await compile_theme_css_by_name("cosmo", true));
/// if (result.success) {
///     applyThemeCSS(result.css);
/// }
/// ```
#[wasm_bindgen]
pub async fn compile_theme_css_by_name(theme_name: &str, minified: bool) -> String {
    use quarto_sass::themes::ThemeSpec;

    let runtime = get_runtime();

    // Check if SASS is available
    if !runtime.sass_available() {
        return SassCompileResponse::error("SASS compilation is not available");
    }

    // Parse theme spec
    let theme_spec = match ThemeSpec::parse(theme_name) {
        Ok(spec) => spec,
        Err(e) => return SassCompileResponse::error(&format!("Invalid theme: {}", e)),
    };

    // Create theme config
    let theme_config = ThemeConfig::new(vec![theme_spec], minified);

    // Create theme context
    let context = ThemeContext::new(std::path::PathBuf::from("/"), runtime);

    // Compile CSS
    match compile_theme_css(&theme_config, &context).await {
        Ok(out) => SassCompileResponse::ok(out.css),
        Err(e) => SassCompileResponse::error(&format!("SASS compilation failed: {}", e)),
    }
}

/// Compile default Bootstrap CSS (no theme customization).
///
/// Use this when you need basic Bootstrap styling without any Bootswatch theme.
/// This is what gets used when no theme is specified in the document.
///
/// # Arguments
/// * `minified` - Whether to produce minified output
///
/// # Returns
/// JSON: `{ "success": true, "css": "..." }` or `{ "success": false, "error": "..." }`
///
/// # Example
/// ```javascript
/// const result = JSON.parse(await compile_default_bootstrap_css(true));
/// if (result.success) {
///     applyThemeCSS(result.css);
/// }
/// ```
#[wasm_bindgen]
pub async fn compile_default_bootstrap_css(minified: bool) -> String {
    let runtime = get_runtime();

    // Check if SASS is available
    if !runtime.sass_available() {
        return SassCompileResponse::error("SASS compilation is not available");
    }

    // Create default theme config (no themes, just Bootstrap)
    let theme_config = ThemeConfig::default_bootstrap();
    let theme_config = ThemeConfig::new(theme_config.themes, minified);

    // Create theme context
    let context = ThemeContext::new(std::path::PathBuf::from("/"), runtime);

    // Compile CSS
    match compile_theme_css(&theme_config, &context).await {
        Ok(out) => SassCompileResponse::ok(out.css),
        Err(e) => SassCompileResponse::error(&format!("SASS compilation failed: {}", e)),
    }
}

// =============================================================================
// QMD PARSING AND AST CONVERSION API
// =============================================================================

/// Response type for parse/write operations.
#[derive(Serialize)]
struct AstResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    ast: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    qmd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// Structured diagnostics (errors) with line/column information for Monaco.
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostics: Option<Vec<JsonDiagnostic>>,
    /// Structured warnings with line/column information for Monaco.
    #[serde(skip_serializing_if = "Option::is_none")]
    warnings: Option<Vec<JsonDiagnostic>>,
}

/// Turn an [`AstResponse`] into the JS object the parse entry points return.
///
/// The parse entry points used to return the response as one JSON string,
/// with the AST JSON as a string field inside it. That escaped the whole
/// AST JSON into a second, larger copy inside WASM memory (9.1 MiB on top
/// of 7.3 MiB for a 188 KiB document, and 37% of the call's peak memory),
/// and made the client parse the outer document just to get the inner
/// string back. Here the small fields still travel as JSON, but `ast` is
/// handed to JS as a string directly, so it is never escaped or copied
/// within WASM. The object has the same fields, with the same types, that
/// parsing the old string gave. See bd-fz5ls4vq and
/// `claude-notes/plans/2026-11-12-ast-string-storage-study.md`.
fn ast_response_to_js(response: AstResponse) -> JsValue {
    ast_response_with_ast_to_js(response, None)
}

/// [`ast_response_to_js`], with the `ast` field supplied as a JS string
/// (from a [`JsStringSink`]) instead of through `response.ast`.
fn ast_response_with_ast_to_js(
    mut response: AstResponse,
    ast: Option<js_sys::JsString>,
) -> JsValue {
    let rust_ast = response.ast.take();
    let envelope = serde_json::to_string(&response).unwrap_or_default();
    let object = js_sys::JSON::parse(&envelope).unwrap_or_else(|_| js_sys::Object::new().into());
    let ast: Option<JsValue> = ast
        .map(JsValue::from)
        .or_else(|| rust_ast.map(|s| JsValue::from_str(&s)));
    if let Some(ast) = ast {
        // Cannot fail: `object` is a plain object created just above.
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("ast"), &ast);
    }
    object
}

/// An `io::Write` that hands its output to JavaScript in pieces and joins
/// them there, so a large document never sits in WASM memory.
///
/// Writing the AST JSON into a `Vec<u8>` needs one contiguous buffer of the
/// whole size, grown by doubling. WASM memory never shrinks and its
/// allocator cannot move blocks, so those multi-megabyte buffers set the
/// module's memory high-water mark and fragment it across re-parses (an
/// editing session re-parses on every keystroke). This sink keeps one
/// small buffer, flushes it to a JS string whenever it fills, and
/// concatenates the pieces on the JS side. See bd-fz5ls4vq.
struct JsStringSink {
    buf: Vec<u8>,
    parts: js_sys::Array,
}

impl JsStringSink {
    const CHUNK: usize = 64 * 1024;

    fn new() -> Self {
        JsStringSink {
            buf: Vec::with_capacity(Self::CHUNK + 4096),
            parts: js_sys::Array::new(),
        }
    }

    /// Move the longest valid UTF-8 prefix of the buffer to JS, keeping any
    /// trailing partial character for the next flush.
    fn flush_chunk(&mut self) {
        let valid = match std::str::from_utf8(&self.buf) {
            Ok(text) => text.len(),
            Err(e) => e.valid_up_to(),
        };
        if valid == 0 {
            return;
        }
        // The prefix was just validated.
        let text = unsafe { std::str::from_utf8_unchecked(&self.buf[..valid]) };
        self.parts.push(&JsValue::from_str(text));
        self.buf.drain(..valid);
    }

    /// The whole output as one JS string.
    fn finish(mut self) -> js_sys::JsString {
        self.flush_chunk();
        self.parts.join("")
    }
}

impl std::io::Write for JsStringSink {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(data);
        if self.buf.len() >= Self::CHUNK {
            self.flush_chunk();
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Parse QMD content and return the Pandoc JSON AST.
///
/// This is the WASM equivalent of `pampa -f qmd -t json`.
///
/// # Arguments
/// * `content` - QMD source text
///
/// # Returns
/// A JS object (not a JSON string; see [`ast_response_to_js`]):
/// `{ success: true, ast: "<json-ast-string>" }`
/// or `{ success: false, error: "...", diagnostics: [...] }`
///
/// The `ast` field contains the JSON-serialized Pandoc AST with source info,
/// matching the `RustQmdJson` TypeScript type from `@quarto/annotated-qmd`.
#[wasm_bindgen]
pub fn parse_qmd_content(content: &str) -> JsValue {
    use pampa::wasm_entry_points::qmd_to_pandoc;
    use pampa::writers::json::{write_with_config, JsonConfig};

    match qmd_to_pandoc(content.as_bytes()) {
        Ok((pandoc, context)) => {
            let mut sink = JsStringSink::new();
            let config = JsonConfig {
                include_inline_locations: false,
                ..JsonConfig::default()
            };
            match write_with_config(&pandoc, &context, &mut sink, &config) {
                Ok(_) => ast_response_with_ast_to_js(
                    AstResponse {
                        success: true,
                        ast: None,
                        qmd: None,
                        error: None,
                        diagnostics: None,
                        warnings: None,
                    },
                    Some(sink.finish()),
                ),
                Err(diags) => {
                    let diagnostics = diagnostics_to_json(&diags, &context.source_context);
                    ast_response_to_js(AstResponse {
                        success: false,
                        ast: None,
                        qmd: None,
                        error: Some("Failed to serialize AST to JSON".to_string()),
                        diagnostics: Some(diagnostics),
                        warnings: None,
                    })
                }
            }
        }
        Err(error_strings) => {
            // qmd_to_pandoc returns Vec<String> for backward compat
            let error_msg = error_strings.join("\n");
            ast_response_to_js(AstResponse {
                success: false,
                ast: None,
                qmd: None,
                error: Some(error_msg),
                diagnostics: None,
                warnings: None,
            })
        }
    }
}

/// Convert a Pandoc JSON AST back to QMD source text.
///
/// This is the WASM equivalent of `pampa -f json -t qmd`.
///
/// # Arguments
/// * `ast_json` - JSON-serialized Pandoc AST (as produced by `parse_qmd_content`)
///
/// # Returns
/// JSON: `{ "success": true, "qmd": "<qmd-text>" }`
/// or `{ "success": false, "error": "..." }`
#[wasm_bindgen]
pub fn ast_to_qmd(ast_json: &str) -> String {
    use pampa::readers::json::read as json_read;
    use pampa::writers::qmd::write as qmd_write;

    let mut cursor = std::io::Cursor::new(ast_json.as_bytes());
    match json_read(&mut cursor) {
        Ok((pandoc, _context)) => {
            let mut buf = Vec::new();
            match qmd_write(&pandoc, &mut buf) {
                Ok(_) => {
                    let qmd_text = String::from_utf8(buf).unwrap_or_default();
                    serde_json::to_string(&AstResponse {
                        success: true,
                        ast: None,
                        qmd: Some(qmd_text),
                        error: None,
                        diagnostics: None,
                        warnings: None,
                    })
                    .unwrap()
                }
                Err(diags) => {
                    let error_msg = diags
                        .iter()
                        .map(|d| {
                            d.to_text_with_options(
                                None,
                                &quarto_error_reporting::TextRenderOptions::plain(),
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    serde_json::to_string(&AstResponse {
                        success: false,
                        ast: None,
                        qmd: None,
                        error: Some(format!("Failed to write QMD: {}", error_msg)),
                        diagnostics: None,
                        warnings: None,
                    })
                    .unwrap()
                }
            }
        }
        Err(e) => serde_json::to_string(&AstResponse {
            success: false,
            ast: None,
            qmd: None,
            error: Some(format!("Failed to parse JSON AST: {}", e)),
            diagnostics: None,
            warnings: None,
        })
        .unwrap(),
    }
}

/// Incrementally write a modified AST back to QMD, preserving unchanged
/// portions of the original source text verbatim.
///
/// Deserializes the caller-supplied **baseline** AST (the AST whose
/// source spans line up byte-for-byte with `original_qmd`) and computes
/// a reconciliation plan against the new AST. Plan 7 removed the
/// internal re-parse: previously the bridge re-parsed `original_qmd`
/// to recover spans, which lost any provenance the host had already
/// attached to the baseline (e.g. `preimage_in` after a prior
/// incremental edit). Now the caller is responsible for the
/// baseline-tier contract.
///
/// # Arguments
/// * `original_qmd` - The original QMD source text
/// * `baseline_ast_json` - JSON-serialized Pandoc AST whose source
///   spans correspond to `original_qmd`. **Must be the same tier as
///   `new_ast_json`** (e.g. both `parse`-tier or both
///   `parse+sugar`-tier). Mixing tiers will mis-anchor reconciliation
///   and corrupt the write.
/// * `new_ast_json` - JSON-serialized Pandoc AST representing the
///   modified document, in the same tier as `baseline_ast_json`.
///
/// # Returns
/// JSON: `{ "success": true, "qmd": "<result-qmd-text>" }`
/// or `{ "success": false, "error": "...", "diagnostics": [...] }`
#[wasm_bindgen]
pub fn incremental_write_qmd(original_qmd: &str, new_ast_json: &str) -> String {
    use pampa::readers::json::read as json_read;
    use pampa::wasm_entry_points::qmd_to_pandoc;
    use pampa::writers::incremental::incremental_write;
    use quarto_ast_reconcile::compute_reconciliation;

    // Step 1: Parse original QMD to get AST with accurate source spans
    let (original_ast, _original_context) = match qmd_to_pandoc(original_qmd.as_bytes()) {
        Ok(result) => result,
        Err(error_strings) => {
            let error_msg = error_strings.join("\n");
            return serde_json::to_string(&AstResponse {
                success: false,
                ast: None,
                qmd: None,
                error: Some(format!("Failed to parse original QMD: {}", error_msg)),
                diagnostics: None,
                warnings: None,
            })
            .unwrap();
        }
    };

    // Step 2: Deserialize new AST from JSON
    let mut cursor = std::io::Cursor::new(new_ast_json.as_bytes());
    let (new_ast, _new_context) = match json_read(&mut cursor) {
        Ok(result) => result,
        Err(e) => {
            return serde_json::to_string(&AstResponse {
                success: false,
                ast: None,
                qmd: None,
                error: Some(format!("Failed to parse new AST JSON: {}", e)),
                diagnostics: None,
                warnings: None,
            })
            .unwrap();
        }
    };

    // Step 3: Compute reconciliation plan
    let plan = compute_reconciliation(&original_ast, &new_ast);

    // Step 4: Incremental write
    match incremental_write(original_qmd, &original_ast, &new_ast, &plan) {
        Ok(result_qmd) => serde_json::to_string(&AstResponse {
            success: true,
            ast: None,
            qmd: Some(result_qmd),
            error: None,
            diagnostics: None,
            warnings: None,
        })
        .unwrap(),
        Err(diags) => {
            let error_msg = diags
                .iter()
                .map(|d| {
                    d.to_text_with_options(
                        None,
                        &quarto_error_reporting::TextRenderOptions::plain(),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            serde_json::to_string(&AstResponse {
                success: false,
                ast: None,
                qmd: None,
                error: Some(format!("Incremental write failed: {}", error_msg)),
                diagnostics: None,
                warnings: None,
            })
            .unwrap()
        }
    }
}

// ============================================================================
// NODE EDIT (target-incremental-writes Phase 3)
// ============================================================================

/// Splice a pure replacement subtree into the untransformed AST at the
/// destination block and produce new QMD.
///
/// This is the backend half of the editable-preview write-back path.  The
/// frontend holds `untransformedAst` from the last render (Phase 1), resolves
/// the edited node's pool-id to a `SourceInfo` value, calls
/// `parse_qmd_content(newText)` to obtain a pure replacement subtree, and
/// passes all three to this function.
///
/// # Arguments
/// * `content`                       — original QMD source text
/// * `untransformed_ast_json`        — the render's own pre-pipeline AST JSON
/// * `destination_source_info_json`  — JSON-serialized `SourceInfo` VALUE of
///                                     the edited node (not a bare pool id)
/// * `modified_subtree_json`         — full Pandoc JSON of replacement block(s)
///
/// # Returns
/// `{ "success": true, "qmd": "..." }` or `{ "success": false, "error": "..." }`
#[wasm_bindgen]
pub fn apply_node_edit(
    content: &str,
    untransformed_ast_json: &str,
    destination_source_info_json: &str,
    modified_subtree_json: &str,
) -> String {
    match pampa::apply_node_edit::apply_node_edit(
        content,
        untransformed_ast_json,
        destination_source_info_json,
        modified_subtree_json,
    ) {
        Ok(qmd) => serde_json::to_string(&AstResponse {
            success: true,
            ast: None,
            qmd: Some(qmd),
            error: None,
            diagnostics: None,
            warnings: None,
        })
        .unwrap(),
        Err(e) => serde_json::to_string(&AstResponse {
            success: false,
            ast: None,
            qmd: None,
            error: Some(e.to_string()),
            diagnostics: None,
            warnings: None,
        })
        .unwrap(),
    }
}

// ============================================================================
// EMIL.JS DECK EDITS
// ============================================================================

/// Carry an edit of an emil.js deck back to the document it was written
/// from (`format: emiljs`; see `quarto_core::emiljs::reverse`).
///
/// # Arguments
/// * `qmd`          — the document the deck was written from
/// * `sidecar_json` — the deck's source map, as the preview shipped it
/// * `old_md`       — the deck's Markdown, as the preview shipped it
/// * `new_md`       — the deck's Markdown after the edit
///
/// # Returns
/// `{ "success": true, "qmd": "...", "edits": [{ "start", "end", "text" }] }`
/// with the edits in UTF-16 code units of `qmd`, or
/// `{ "success": false, "error": "...", "hint": "..." }` for an edit that has
/// no place in the document.
#[wasm_bindgen]
pub fn emiljs_reverse(qmd: &str, sidecar_json: &str, old_md: &str, new_md: &str) -> String {
    quarto_core::emiljs::reverse::reverse_json(qmd, sidecar_json, old_md, new_md)
}

// ============================================================================
// NESTED BUFFER REGENERATION
// ============================================================================

/// Regenerate clean QMD buffers for every block that:
///   (1) has a prefixing ancestor (BlockQuote / BulletList / OrderedList /
///       DefinitionList), AND
///   (2) is multi-line in source.
///
/// Used by the nesting-cursor mode of the block editor so the frontend can
/// edit a nested block without the container's `> ` or list-indent prefix.
///
/// # Arguments
/// * `content`               — raw QMD source text
/// * `untransformed_ast_json` — pre-pipeline Pandoc JSON for `content`
///
/// # Returns
/// A JSON object `{ "<siKey>": "<cleanQmd>", ... }`.
/// Returns `"{}"` on any error so the caller always receives a parseable object.
#[wasm_bindgen]
pub fn regenerate_nested_buffers(content: &str, untransformed_ast_json: &str) -> String {
    pampa::regenerate_nested_buffers::regenerate_nested_buffers(content, untransformed_ast_json)
        .unwrap_or_else(|_| "{}".to_string())
}

// ============================================================================
// TEMPLATE PROCESSING
// ============================================================================

/// Response type for template preparation.
#[derive(Serialize)]
struct PrepareTemplateResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    template_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stripped_content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl PrepareTemplateResponse {
    fn success(template_name: Option<String>, stripped_content: String) -> String {
        serde_json::to_string(&PrepareTemplateResponse {
            success: true,
            template_name,
            stripped_content: Some(stripped_content),
            error: None,
        })
        .unwrap()
    }

    fn error(msg: &str) -> String {
        serde_json::to_string(&PrepareTemplateResponse {
            success: false,
            template_name: None,
            stripped_content: None,
            error: Some(msg.to_string()),
        })
        .unwrap()
    }
}

/// Process a template file: extract template-name and produce stripped content.
///
/// This function parses a QMD template file, extracts the `template-name` metadata
/// field (if present), removes it from the document metadata, and re-serializes
/// the document to QMD format.
///
/// # Arguments
/// * `content` - The QMD source text of the template
///
/// # Returns
/// JSON response:
/// - Success: `{ "success": true, "template_name": "..." | null, "stripped_content": "..." }`
/// - Error: `{ "success": false, "error": "..." }`
///
/// The `template_name` field is `null` if no `template-name` metadata was found.
/// The `stripped_content` contains the template with `template-name` removed from
/// the YAML frontmatter.
#[wasm_bindgen]
pub fn prepare_template(content: &str) -> String {
    use pampa::wasm_entry_points::qmd_to_pandoc;
    use pampa::writers::qmd::write as qmd_write;

    // Step 1: Parse QMD to Pandoc AST
    let (mut pandoc, _context) = match qmd_to_pandoc(content.as_bytes()) {
        Ok(result) => result,
        Err(error_strings) => {
            return PrepareTemplateResponse::error(&format!(
                "Failed to parse template: {}",
                error_strings.join("; ")
            ));
        }
    };

    // Step 2: Extract and remove template-name from metadata
    let template_name = extract_and_remove_template_name(&mut pandoc.meta);

    // Step 3: Re-serialize to QMD
    let mut buf = Vec::new();
    match qmd_write(&pandoc, &mut buf) {
        Ok(_) => {}
        Err(diags) => {
            let error_msg = diags
                .iter()
                .map(|d| {
                    d.to_text_with_options(
                        None,
                        &quarto_error_reporting::TextRenderOptions::plain(),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            return PrepareTemplateResponse::error(&format!(
                "Failed to write template: {}",
                error_msg
            ));
        }
    }

    let stripped_content = match String::from_utf8(buf) {
        Ok(s) => s,
        Err(e) => {
            return PrepareTemplateResponse::error(&format!("Invalid UTF-8 in output: {}", e));
        }
    };

    PrepareTemplateResponse::success(template_name, stripped_content)
}

/// Extract the `template-name` field from metadata and remove it.
///
/// If the metadata is a Map and contains a `template-name` key, this function:
/// 1. Extracts the value as plain text
/// 2. Removes the entry from the map
/// 3. Returns the extracted value
///
/// Returns `None` if metadata is not a Map or doesn't contain `template-name`.
fn extract_and_remove_template_name(meta: &mut ConfigValue) -> Option<String> {
    use quarto_pandoc_types::config_value::ConfigValueKind;

    if let ConfigValueKind::Map(entries) = &mut meta.value {
        // Find and extract the template-name value
        let mut template_name = None;

        // Find the index of template-name entry
        let idx = entries.iter().position(|e| e.key == "template-name");

        if let Some(idx) = idx {
            // Extract the value before removing
            template_name = entries[idx].value.as_plain_text();
            // Remove the entry
            entries.remove(idx);
        }

        template_name
    } else {
        None
    }
}
