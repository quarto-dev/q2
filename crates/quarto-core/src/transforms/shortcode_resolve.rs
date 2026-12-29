/*
 * shortcode_resolve.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Transform that resolves shortcodes in the AST.
 */

//! Shortcode resolution transform.
//!
//! This transform processes shortcodes (`{{< name args... >}}`) in the document AST,
//! replacing them with their resolved content.
//!
//! ## Built-in Shortcodes
//!
//! Currently supported:
//! - `meta` - Insert metadata values from document frontmatter
//!
//! ## Error Handling
//!
//! When a shortcode fails to resolve (e.g., missing metadata key), the transform:
//! 1. Emits a diagnostic warning with source location for IDE integration
//! 2. Renders visible error content (e.g., `?meta:keyname`) matching TS Quarto behavior
//!
//! ## Pipeline Order
//!
//! This transform should run early in the pipeline, after `CalloutResolveTransform`
//! and before `MetadataNormalizeTransform`, so that:
//! - Shortcodes in callout content are resolved after callouts are processed
//! - Metadata normalization sees resolved content, not shortcode placeholders

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::attr::Attr;
use quarto_pandoc_types::block::{
    Block, BlockQuote, BulletList, DefinitionList, Div, Figure, Header, LineBlock, OrderedList,
    Paragraph, Plain,
};
use quarto_pandoc_types::config_value::{ConfigValue, ConfigValueKind};
use quarto_pandoc_types::inline::{
    Emph, Image, Inline, Inlines, Link, Note, SmallCaps, Span, Str, Strikeout, Strong, Subscript,
    Superscript, Underline,
};
use quarto_pandoc_types::pandoc::Pandoc;
use quarto_pandoc_types::shortcode::{Shortcode, ShortcodeArg};
use quarto_pandoc_types::table::Table;
use quarto_source_map::{Anchor, By, SourceInfo};
use smallvec::smallvec;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use quarto_analysis::AnalysisContext;

use crate::Result;
use crate::extension::types::Extension;
use crate::project::environment::EnvSnapshot;
use crate::render::RenderContext;
use crate::transform::{AstTransform, TransformPhase};
use quarto_system_runtime::SystemRuntime;

/// Error information for shortcode resolution failures.
pub struct ShortcodeError {
    /// Error key for visible output (e.g., "meta:title")
    pub key: String,
    /// Full diagnostic message with source location
    pub diagnostic: DiagnosticMessage,
}

/// Result of resolving a shortcode.
pub enum ShortcodeResult {
    /// Resolved to inline content
    Inlines(Vec<Inline>),
    /// Resolved to block content (for block-context shortcodes)
    Blocks(Vec<Block>),
    /// Error - renders visible content AND emits diagnostic
    Error(ShortcodeError),
    /// Shortcode should be preserved as literal text (e.g., escaped shortcodes)
    Preserve,
}

/// Context passed to shortcode handlers.
pub struct ShortcodeContext<'a> {
    /// Document metadata
    pub metadata: &'a ConfigValue,
    /// Source info for the shortcode (for error reporting)
    pub source_info: &'a SourceInfo,
}

/// Whether the shortcode is being resolved in block or inline context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionContext {
    /// Shortcode is the sole content of a Para/Plain — may return Blocks
    Block,
    /// Shortcode is inline among other content — must return Inlines
    Inline,
    /// Shortcode sits in a plain-text field (link/image target, attribute
    /// value, code text) — Lua handlers see context `"text"` and may
    /// return a bare string, which is what makes `![]({{< placeholder >}})`
    /// yield a usable `src`. Built-in handlers treat it like `Inline`.
    Text,
}

/// Trait for shortcode handlers.
///
/// Each built-in shortcode (meta, var, env, etc.) implements this trait.
pub trait ShortcodeHandler: Send + Sync {
    /// The shortcode name (e.g., "meta", "var", "env")
    fn name(&self) -> &str;

    /// Resolve the shortcode to content.
    fn resolve(
        &self,
        shortcode: &Shortcode,
        ctx: &ShortcodeContext,
        resolution_ctx: ResolutionContext,
    ) -> ShortcodeResult;
}

/// Handler for the `meta` shortcode.
///
/// Usage: `{{< meta key >}}` or `{{< meta key.subkey >}}`
///
/// Reads values from document metadata (YAML frontmatter) and inserts
/// them as inline content. Supports dot notation for nested values.
pub struct MetaShortcodeHandler;

impl ShortcodeHandler for MetaShortcodeHandler {
    fn name(&self) -> &str {
        "meta"
    }

    fn resolve(
        &self,
        shortcode: &Shortcode,
        ctx: &ShortcodeContext,
        _resolution_ctx: ResolutionContext,
    ) -> ShortcodeResult {
        // Get the key from positional args
        let key = match shortcode.positional_args.first() {
            Some(ShortcodeArg::String(s)) => s.clone(),
            _ => {
                let diagnostic = DiagnosticMessageBuilder::warning("Missing shortcode argument")
                    .problem("The `meta` shortcode requires a metadata key")
                    .add_hint("Use `{{< meta key >}}` where `key` is a metadata field name")
                    .with_location(ctx.source_info.clone())
                    .build();
                return ShortcodeResult::Error(ShortcodeError {
                    key: "meta".to_string(),
                    diagnostic,
                });
            }
        };

        // Look up value in metadata (supports dot notation via ConfigValue::get_nested)
        match ctx.metadata.get_nested(&key) {
            Some(value) => ShortcodeResult::Inlines(config_value_to_inlines(value)),
            None => {
                let diagnostic = DiagnosticMessageBuilder::warning("Unknown metadata key")
                    .with_code("Q-16-5")
                    .problem(format!("Metadata key `{}` not found in document", key))
                    .add_hint("Check that the key exists in your YAML frontmatter")
                    .with_location(ctx.source_info.clone())
                    .build();
                ShortcodeResult::Error(ShortcodeError {
                    key: format!("meta:{}", key),
                    diagnostic,
                })
            }
        }
    }
}

/// Convert a scalar positional argument to its string form.
fn positional_arg_to_string(arg: &ShortcodeArg) -> Option<String> {
    match arg {
        ShortcodeArg::String(s) => Some(s.clone()),
        ShortcodeArg::Number(n) => Some(n.to_string()),
        ShortcodeArg::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Built-in handler for `{{< env NAME >}}` / `{{< env NAME fallback >}}`.
///
/// Reads the render's environment snapshot
/// ([`crate::stage::StageContext::env_snapshot`], built once per document
/// by [`crate::project::environment::snapshot_environment`]): the real
/// process environment, then the project's `_environment` files for keys
/// the real environment lacks, then `QUARTO_PROFILE` forced to the
/// normalized active profile list (bd-fu16z22k) — the same map Lua
/// filters and shortcode scripts see through `os.getenv`, so the two can
/// never disagree. The optional second positional argument is the
/// fallback (Q1 1.5, #8316); unset everywhere with no fallback is a
/// Q-16-5 warning (Q1 warned and emitted `?env`).
///
/// Without a snapshot (a pipeline built outside a `StageContext`, as in
/// unit tests) the handler reads the real process environment directly.
pub struct EnvShortcodeHandler {
    env: Option<Arc<EnvSnapshot>>,
}

impl EnvShortcodeHandler {
    pub fn new(env: Option<Arc<EnvSnapshot>>) -> Self {
        Self { env }
    }
}

impl ShortcodeHandler for EnvShortcodeHandler {
    fn name(&self) -> &str {
        "env"
    }

    fn resolve(
        &self,
        shortcode: &Shortcode,
        ctx: &ShortcodeContext,
        _resolution_ctx: ResolutionContext,
    ) -> ShortcodeResult {
        let Some(name) = shortcode
            .positional_args
            .first()
            .and_then(positional_arg_to_string)
        else {
            let diagnostic = DiagnosticMessageBuilder::warning("Missing shortcode argument")
                .problem("The `env` shortcode requires an environment variable name")
                .add_hint("Use `{{< env NAME >}}` or `{{< env NAME fallback >}}`")
                .with_location(ctx.source_info.clone())
                .build();
            return ShortcodeResult::Error(ShortcodeError {
                key: "env".to_string(),
                diagnostic,
            });
        };

        let value = match &self.env {
            Some(env) => env.get(&name).cloned(),
            None => std::env::var(&name).ok(),
        }
        .or_else(|| {
            shortcode
                .positional_args
                .get(1)
                .and_then(positional_arg_to_string)
        });

        match value {
            Some(text) => ShortcodeResult::Inlines(vec![Inline::Str(Str {
                text,
                source_info: ctx.source_info.clone(),
            })]),
            None => {
                let diagnostic = DiagnosticMessageBuilder::warning("Environment variable not set")
                    .with_code("Q-16-5")
                    .problem(format!(
                        "Environment variable `{}` is not set and no fallback was given",
                        name
                    ))
                    .add_hint(
                        "Set the variable, define it in the project's `_environment` \
                         file, or pass a fallback: `{{< env NAME fallback >}}`",
                    )
                    .with_location(ctx.source_info.clone())
                    .build();
                ShortcodeResult::Error(ShortcodeError {
                    key: format!("env:{}", name),
                    diagnostic,
                })
            }
        }
    }
}

/// Built-in handler for `{{< var key >}}` — reads `_variables.yml` from the
/// project root (project-scoped, like Q1). Values are parsed as document
/// metadata, so markdown variable values render as markdown.
pub struct VarShortcodeHandler {
    variables: Option<ConfigValue>,
}

impl VarShortcodeHandler {
    pub fn new(variables: Option<ConfigValue>) -> Self {
        Self { variables }
    }
}

impl ShortcodeHandler for VarShortcodeHandler {
    fn name(&self) -> &str {
        "var"
    }

    fn resolve(
        &self,
        shortcode: &Shortcode,
        ctx: &ShortcodeContext,
        _resolution_ctx: ResolutionContext,
    ) -> ShortcodeResult {
        let Some(key) = shortcode
            .positional_args
            .first()
            .and_then(positional_arg_to_string)
        else {
            let diagnostic = DiagnosticMessageBuilder::warning("Missing shortcode argument")
                .problem("The `var` shortcode requires a variable name")
                .add_hint("Use `{{< var key >}}` where `key` is defined in `_variables.yml`")
                .with_location(ctx.source_info.clone())
                .build();
            return ShortcodeResult::Error(ShortcodeError {
                key: "var".to_string(),
                diagnostic,
            });
        };

        match self
            .variables
            .as_ref()
            .and_then(|vars| vars.get_nested(&key))
        {
            Some(value) => ShortcodeResult::Inlines(config_value_to_inlines(value)),
            None => {
                let diagnostic = DiagnosticMessageBuilder::warning("Unknown variable")
                    .with_code("Q-16-5")
                    .problem(format!(
                        "Variable `{}` is not defined in `_variables.yml`",
                        key
                    ))
                    .add_hint(
                        "Define the variable in `_variables.yml` next to `_quarto.yml` (variables are project-scoped)",
                    )
                    .with_location(ctx.source_info.clone())
                    .build();
                ShortcodeResult::Error(ShortcodeError {
                    key: format!("var:{}", key),
                    diagnostic,
                })
            }
        }
    }
}

/// Convert a ConfigValue to inline content.
///
/// The synthesized `Inline::Str` instances reuse the input
/// `ConfigValue`'s own `source_info` — the bytes effectively come
/// from the YAML value being interpolated. Plan 7f Phase 6.5
/// switched these from `SourceInfo::default()`; the canonical
/// `stamp_block`/`stamp_inline` enrichment pass (further down in
/// this file) wraps the result with the shortcode token's
/// `Invocation` anchor.
fn config_value_to_inlines(value: &ConfigValue) -> Vec<Inline> {
    // Use helper methods on ConfigValue for scalar types
    if let Some(s) = value.as_str() {
        return vec![Inline::Str(Str {
            text: s.to_string(),
            source_info: value.source_info.clone(),
        })];
    }

    if let Some(b) = value.as_bool() {
        return vec![Inline::Str(Str {
            text: b.to_string(),
            source_info: value.source_info.clone(),
        })];
    }

    if let Some(n) = value.as_int() {
        return vec![Inline::Str(Str {
            text: n.to_string(),
            source_info: value.source_info.clone(),
        })];
    }

    // Handle specific ConfigValueKind variants
    match &value.value {
        ConfigValueKind::PandocInlines(inlines) => inlines.clone(),
        ConfigValueKind::PandocBlocks(blocks) => {
            // For blocks in inline context, flatten to plain text
            // This matches TS Quarto behavior
            flatten_blocks_to_inlines(blocks, &value.source_info)
        }
        // Scalar that wasn't captured by helpers (e.g., float, null)
        ConfigValueKind::Scalar { .. } => {
            if let Some(plain) = value.as_plain_text() {
                vec![Inline::Str(Str {
                    text: plain,
                    source_info: value.source_info.clone(),
                })]
            } else {
                vec![Inline::Str(Str {
                    text: String::new(),
                    source_info: value.source_info.clone(),
                })]
            }
        }
        // Arrays and maps - not suitable for inline context
        ConfigValueKind::Array(_) | ConfigValueKind::Map(_) => vec![Inline::Str(Str {
            text: "?invalid meta type".to_string(),
            source_info: value.source_info.clone(),
        })],
        // Path, Glob, Expr were handled by as_str() above
        ConfigValueKind::Path(_) | ConfigValueKind::Glob(_) | ConfigValueKind::Expr(_) => {
            // This shouldn't be reached since as_str() handles these
            vec![Inline::Str(Str {
                text: "?invalid meta type".to_string(),
                source_info: value.source_info.clone(),
            })]
        }
    }
}

/// Flatten blocks to inlines (extracts text content). The inter-paragraph
/// `Space` reuses the surrounding `ConfigValue.source_info` so the
/// synthesized separator is still attributable.
fn flatten_blocks_to_inlines(blocks: &[Block], value_source: &SourceInfo) -> Vec<Inline> {
    let mut result = Vec::new();
    for block in blocks {
        match block {
            Block::Plain(plain) => result.extend(plain.content.clone()),
            Block::Paragraph(para) => {
                if !result.is_empty() {
                    // Add space between paragraphs
                    result.push(Inline::Space(quarto_pandoc_types::inline::Space {
                        source_info: value_source.clone(),
                    }));
                }
                result.extend(para.content.clone());
            }
            // For other block types, recursively extract inlines
            _ => {
                // Skip complex blocks - they don't make sense in inline context
            }
        }
    }
    result
}

/// Lua engine plus one-shot extension-activation state.
///
/// The `extensions_loaded` flag lives with the engine (not the transform) so a
/// freshly created engine can never observe a stale "already loaded" marker
/// from a previous document.
pub struct LuaEngineState {
    engine: pampa::lua::LuaShortcodeEngine,
    /// Whether every discovered extension's `contributes.shortcodes` scripts
    /// have been loaded into this engine. Set on the first dispatch that
    /// reaches the Lua stage.
    extensions_loaded: bool,
}

/// Transform that resolves shortcodes in the AST.
///
/// Supports both built-in Rust handlers and Lua shortcode scripts loaded from
/// extensions or user-specified paths.
///
/// The `LuaShortcodeEngine` (which holds a `!Send + !Sync` Lua state) is created
/// inside `transform()` as a stack-local variable, never stored as a field.
pub struct ShortcodeResolveTransform {
    handlers: Vec<Box<dyn ShortcodeHandler>>,
    /// Shortcode script paths from merged metadata (absolute)
    lua_shortcode_paths: Vec<PathBuf>,
    /// Extensions for name-based shortcode lookup
    extensions: Vec<Extension>,
    /// System runtime for reading Lua files
    runtime: Option<Arc<dyn SystemRuntime>>,
    /// The render's environment snapshot, for the Lua shortcode engine's
    /// `os.getenv` (through `HostContext`). The `env` handler holds the
    /// same `Arc`. `None` outside a `StageContext`-driven render.
    env_snapshot: Option<Arc<EnvSnapshot>>,
    /// Target format string (e.g., "html") for Lua FORMAT global
    target_format: String,
}

impl ShortcodeResolveTransform {
    /// Create a new shortcode resolve transform with default handlers only.
    /// Used in tests that don't need Lua support.
    pub fn new() -> Self {
        Self {
            handlers: Self::builtin_handlers(None, None),
            lua_shortcode_paths: Vec::new(),
            extensions: Vec::new(),
            runtime: None,
            target_format: String::new(),
            env_snapshot: None,
        }
    }

    /// The built-in Rust handlers: `meta`, `env` (fed by the render's
    /// environment snapshot), and `var` (fed by the project's
    /// `_variables.yml`, when present).
    fn builtin_handlers(
        variables: Option<ConfigValue>,
        env: Option<Arc<EnvSnapshot>>,
    ) -> Vec<Box<dyn ShortcodeHandler>> {
        vec![
            Box::new(MetaShortcodeHandler),
            Box::new(EnvShortcodeHandler::new(env)),
            Box::new(VarShortcodeHandler::new(variables)),
        ]
    }

    /// Create a shortcode resolve transform with Lua support.
    ///
    /// The `LuaShortcodeEngine` is NOT created here (it's `!Send + !Sync`).
    /// It is created on the stack inside `transform()`.
    pub fn with_lua_support(
        lua_shortcode_paths: Vec<PathBuf>,
        extensions: Vec<Extension>,
        runtime: Arc<dyn SystemRuntime>,
        target_format: String,
        variables: Option<ConfigValue>,
        env_snapshot: Option<Arc<EnvSnapshot>>,
    ) -> Self {
        Self {
            handlers: Self::builtin_handlers(variables, env_snapshot.clone()),
            lua_shortcode_paths,
            extensions,
            runtime: Some(runtime),
            target_format,
            env_snapshot,
        }
    }

    /// Resolve a shortcode using the appropriate handler.
    ///
    /// Priority: built-in Rust handlers > loaded Lua handlers > extension name lookup.
    ///
    /// All `ShortcodeResult::Inlines`/`Blocks` outcomes flow through this single
    /// funnel and are post-walked by `stamp_shortcode_anchors`, which stamps each
    /// returned node with `Generated { by: shortcode(name), from: [Invocation -> ctx.source_info] }`
    /// (and enriches any Lua filter-attached source_info). `Preserve` and `Error`
    /// outcomes do not need stamping — `Preserve` becomes a literal Str via
    /// `shortcode_to_literal` and `Error` becomes a visible error via
    /// `make_error_inline`; both sites carry the token's `Original` source_info
    /// directly.
    async fn resolve_shortcode(
        &self,
        shortcode: &Shortcode,
        ctx: &ShortcodeContext<'_>,
        resolution_ctx: ResolutionContext,
        lua_engine: &mut Option<LuaEngineState>,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> ShortcodeResult {
        let mut result = self
            .dispatch_shortcode(shortcode, ctx, resolution_ctx, lua_engine, diagnostics)
            .await;
        stamp_shortcode_anchors(&mut result, &shortcode.name, ctx.source_info);
        result
    }

    /// Inner dispatch — picks the handler and returns the raw result. Wrapped by
    /// [`resolve_shortcode`], which post-walks the result to stamp Invocation
    /// anchors.
    async fn dispatch_shortcode(
        &self,
        shortcode: &Shortcode,
        ctx: &ShortcodeContext<'_>,
        resolution_ctx: ResolutionContext,
        lua_engine: &mut Option<LuaEngineState>,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> ShortcodeResult {
        // Handle escaped shortcodes - preserve as literal text
        if shortcode.is_escaped {
            return ShortcodeResult::Preserve;
        }

        // Resolve nested shortcode arguments bottom-up (TS Quarto semantics):
        // each `ShortcodeArg::Shortcode` is dispatched and its result
        // stringified before the outer handler runs, so the outer handler
        // sees a plain string argument.
        let resolved_holder;
        let shortcode = if has_nested_shortcode_args(shortcode) {
            resolved_holder = self
                .resolve_nested_args(shortcode, ctx, lua_engine, diagnostics)
                .await;
            &resolved_holder
        } else {
            shortcode
        };

        // 1. Try built-in Rust handlers first
        for handler in &self.handlers {
            if handler.name() == shortcode.name {
                return handler.resolve(shortcode, ctx, resolution_ctx);
            }
        }

        // 2. Lua handlers. On the first dispatch that reaches the Lua stage,
        //    eagerly load every discovered extension's shortcode scripts.
        //    Handler names come from the Lua table keys (or harvested globals),
        //    decoupled from the extension id — an extension named
        //    `quarto-tiers` may contribute a shortcode named `tier`, so
        //    lookup-by-extension-name cannot work. Load order determines
        //    same-name precedence (later registration wins): document
        //    `shortcodes:` scripts (loaded at engine creation), then
        //    extensions in discovery order (built-ins first, more-local
        //    last). Rust built-in handlers (step 1) always win.
        if let Some(state) = lua_engine.as_mut() {
            if !state.extensions_loaded {
                state.extensions_loaded = true;
                for ext in &self.extensions {
                    for script_path in &ext.contributes.shortcodes {
                        if let Err(e) = state.engine.load_script(script_path).await {
                            // A broken script must not hijack the triggering
                            // shortcode's result (it may resolve from another
                            // extension); warn with the extension and script
                            // named as the cause, and keep loading the rest.
                            diagnostics.push(
                                DiagnosticMessageBuilder::warning("Shortcode script error")
                                    .with_code("Q-16-2")
                                    .problem(format!(
                                        "Failed to load shortcode script `{}` from extension `{}`: {}",
                                        script_path.display(),
                                        ext.id,
                                        e
                                    ))
                                    .with_location(ctx.source_info.clone())
                                    .build(),
                            );
                        }
                    }
                }
            }
            if state.engine.has_handler(&shortcode.name) {
                return dispatch_lua_shortcode(
                    &mut state.engine,
                    shortcode,
                    ctx,
                    resolution_ctx,
                    diagnostics,
                )
                .await;
            }
        }

        // Declared foreign shortcodes (e.g. Hugo's) pass through verbatim.
        // Unlike Q1 — which silently passed through anything unknown — the
        // passthrough set is an explicit declaration in metadata:
        //
        //   shortcode-passthrough: [ref, figure]
        //
        // (Plan D1: explicit declaration over inference; everything not
        // declared gets a source-mapped Q-16-3 warning below.)
        if passthrough_names(ctx.metadata).contains(&shortcode.name) {
            return ShortcodeResult::Preserve;
        }

        // `include` is not a ShortcodeResolve handler: includes are
        // expanded — at every block-list position (bd-1fz3vh99) — and
        // failed ones removed by IncludeExpansionStage before
        // transforms run. Any `include` still present here is inline
        // among other content, the one unsupported position. "Unknown
        // shortcode / check for typos" would be wrong for a name we do
        // know; say what actually happened (bd-qpvoamvu).
        if shortcode.name == "include" {
            let diagnostic = DiagnosticMessageBuilder::warning("Include not expanded")
                .with_code("Q-17-4")
                .problem(
                    "This `include` shortcode is in a position where includes are not expanded",
                )
                .add_hint(
                    "Put the include shortcode in its own paragraph, surrounded by blank lines",
                )
                .with_location(ctx.source_info.clone())
                .build();
            return ShortcodeResult::Error(ShortcodeError {
                key: shortcode.name.clone(),
                diagnostic,
            });
        }

        // Unknown shortcode - create error with diagnostic
        let diagnostic = DiagnosticMessageBuilder::warning("Unknown shortcode")
            .with_code("Q-16-3")
            .problem(format!("Shortcode `{}` is not recognized", shortcode.name))
            .add_hint("Check the shortcode name for typos")
            .with_location(ctx.source_info.clone())
            .build();
        ShortcodeResult::Error(ShortcodeError {
            key: shortcode.name.clone(),
            diagnostic,
        })
    }

    /// Produce a copy of `shortcode` with every nested shortcode argument
    /// dispatched and replaced by its stringified result.
    ///
    /// Mirrors TS Quarto's bottom-up traversal: the inner shortcode resolves
    /// first (in inline context) and the outer handler receives the
    /// stringified result as an ordinary string argument. An inner shortcode
    /// that errors contributes an empty string (its diagnostic is still
    /// emitted); an escaped inner shortcode contributes its literal
    /// `{{< … >}}` text.
    async fn resolve_nested_args(
        &self,
        shortcode: &Shortcode,
        ctx: &ShortcodeContext<'_>,
        lua_engine: &mut Option<LuaEngineState>,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> Shortcode {
        let mut resolved = shortcode.clone();
        for arg in resolved.positional_args.iter_mut() {
            self.resolve_nested_arg(arg, ctx, lua_engine, diagnostics)
                .await;
        }
        // The CST currently coerces keyword-argument values to strings, but
        // the AST type permits nested shortcodes here; handle them the same
        // way rather than silently dropping (see also the shortcode_to_span
        // kv-arg hardening in pampa).
        let keys: Vec<String> = resolved.keyword_args.keys().cloned().collect();
        for key in keys {
            if let Some(arg) = resolved.keyword_args.get_mut(&key) {
                self.resolve_nested_arg(arg, ctx, lua_engine, diagnostics)
                    .await;
            }
        }
        resolved
    }

    /// Replace one `ShortcodeArg::Shortcode` with its stringified resolution.
    async fn resolve_nested_arg(
        &self,
        arg: &mut ShortcodeArg,
        ctx: &ShortcodeContext<'_>,
        lua_engine: &mut Option<LuaEngineState>,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) {
        let ShortcodeArg::Shortcode(inner) = arg else {
            return;
        };
        let inner = inner.clone();
        if inner.is_escaped {
            if let Inline::Str(s) = shortcode_to_literal(&inner) {
                *arg = ShortcodeArg::String(s.text);
            }
            return;
        }
        let inner_ctx = ShortcodeContext {
            metadata: ctx.metadata,
            source_info: &inner.source_info,
        };
        // Box the recursive call: dispatch_shortcode -> resolve_nested_args
        // -> resolve_nested_arg -> dispatch_shortcode is async recursion.
        let result = Box::pin(self.dispatch_shortcode(
            &inner,
            &inner_ctx,
            ResolutionContext::Inline,
            lua_engine,
            diagnostics,
        ))
        .await;
        let text = match result {
            ShortcodeResult::Inlines(inlines) => {
                crate::transforms::metadata_normalize::inlines_to_plain_text(&inlines)
            }
            ShortcodeResult::Blocks(blocks) => {
                let inlines = flatten_blocks_to_inlines(&blocks, &inner.source_info);
                crate::transforms::metadata_normalize::inlines_to_plain_text(&inlines)
            }
            ShortcodeResult::Error(error) => {
                diagnostics.push(error.diagnostic);
                String::new()
            }
            ShortcodeResult::Preserve => {
                if let Inline::Str(s) = shortcode_to_literal(&inner) {
                    s.text
                } else {
                    String::new()
                }
            }
        };
        *arg = ShortcodeArg::String(text);
    }
}

/// Shortcode names declared for verbatim passthrough via the
/// `shortcode-passthrough` metadata key.
fn passthrough_names(metadata: &ConfigValue) -> Vec<String> {
    metadata
        .get("shortcode-passthrough")
        .and_then(|v| v.as_array())
        .map(|items| items.iter().filter_map(|i| i.as_plain_text()).collect())
        .unwrap_or_default()
}

/// Does this shortcode carry any nested shortcode arguments (positional or
/// keyword)?
fn has_nested_shortcode_args(shortcode: &Shortcode) -> bool {
    shortcode
        .positional_args
        .iter()
        .any(|a| matches!(a, ShortcodeArg::Shortcode(_)))
        || shortcode
            .keyword_args
            .values()
            .any(|a| matches!(a, ShortcodeArg::Shortcode(_)))
}

impl Default for ShortcodeResolveTransform {
    fn default() -> Self {
        Self::new()
    }
}

/// Dispatch a shortcode call to the Lua engine and convert the result.
///
/// Diagnostics the handler raised during the call (`quarto.warn`,
/// `quarto.log.warning`, …) are drained into `diagnostics` right away and
/// located at this invocation — see [`locate_at_invocation`].
async fn dispatch_lua_shortcode(
    engine: &mut pampa::lua::LuaShortcodeEngine,
    shortcode: &Shortcode,
    ctx: &ShortcodeContext<'_>,
    resolution_ctx: ResolutionContext,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> ShortcodeResult {
    let args = shortcode_to_lua_args(shortcode, ctx.metadata);
    let call_ctx = match resolution_ctx {
        ResolutionContext::Block => pampa::lua::ShortcodeCallContext::Block,
        ResolutionContext::Inline => pampa::lua::ShortcodeCallContext::Inline,
        ResolutionContext::Text => pampa::lua::ShortcodeCallContext::Text,
    };
    let result = engine.call(&shortcode.name, &args, call_ctx).await;
    // A failed drain leaves the entries for the end-of-transform extraction.
    if let Ok(raised) = engine.take_diagnostics() {
        diagnostics.extend(
            raised
                .into_iter()
                .map(|d| locate_at_invocation(d, &shortcode.name, ctx.source_info)),
        );
    }
    match result {
        Some(result) => lua_result_to_shortcode_result(result, ctx.source_info),
        None => {
            let diagnostic = DiagnosticMessageBuilder::warning("Shortcode handler not found")
                .with_code("Q-16-3")
                .problem(format!(
                    "Lua handler for shortcode `{}` was not found",
                    shortcode.name
                ))
                .with_location(ctx.source_info.clone())
                .build();
            ShortcodeResult::Error(ShortcodeError {
                key: shortcode.name.clone(),
                diagnostic,
            })
        }
    }
}

/// Point a diagnostic a Lua shortcode handler raised at the shortcode's
/// invocation in the document (bd-28bvg9ab).
///
/// Without an element, `quarto.warn` / `quarto.log.warning` locate the
/// diagnostic at the calling Lua line — a `Generated { by: filter }` the
/// renderer cannot map to a file position, so the user would get no hint of
/// *which* `{{< kbd … >}}` was wrong. Such a location (or none) is replaced
/// by the invocation span, and the Lua line is kept as a note. A location
/// that already maps into a source (e.g. `quarto.warn(msg, el)` with an
/// element from the document) is left alone.
fn locate_at_invocation(
    mut diag: DiagnosticMessage,
    name: &str,
    invocation: &SourceInfo,
) -> DiagnosticMessage {
    let lua_site = match &diag.location {
        None => None,
        Some(SourceInfo::Generated(g)) if g.from.is_empty() => {
            if g.by.kind == "filter" {
                let path = g.by.data.get("filter_path").and_then(|v| v.as_str());
                let line = g.by.data.get("line").and_then(|v| v.as_u64());
                path.map(|p| match line {
                    Some(l) if l > 0 => format!("{p}:{l}"),
                    _ => p.to_string(),
                })
            } else {
                None
            }
        }
        Some(_) => return diag,
    };
    diag.location = Some(invocation.clone());
    let note = match lua_site {
        Some(site) => format!("Raised by the `{name}` shortcode handler at `{site}`"),
        None => format!("Raised by the `{name}` shortcode handler"),
    };
    diag.details.push(quarto_error_reporting::DetailItem {
        kind: quarto_error_reporting::DetailKind::Note,
        content: note.into(),
        location: None,
    });
    diag
}

/// Convert a q2 `Shortcode` to pampa's `ShortcodeArgs` for Lua dispatch.
fn shortcode_to_lua_args(
    shortcode: &Shortcode,
    metadata: &ConfigValue,
) -> pampa::lua::ShortcodeArgs {
    let positional: Vec<String> = shortcode
        .positional_args
        .iter()
        .filter_map(|arg| match arg {
            ShortcodeArg::String(s) => Some(s.clone()),
            ShortcodeArg::Number(n) => Some(n.to_string()),
            ShortcodeArg::Boolean(b) => Some(b.to_string()),
            _ => None,
        })
        .collect();

    let keyword: Vec<(String, String)> = shortcode
        .keyword_args
        .iter()
        .filter_map(|(key, value)| match value {
            ShortcodeArg::String(s) => Some((key.clone(), s.clone())),
            ShortcodeArg::Number(n) => Some((key.clone(), n.to_string())),
            ShortcodeArg::Boolean(b) => Some((key.clone(), b.to_string())),
            _ => None,
        })
        .collect();

    // Forward the full metadata tree; pampa converts it to nested Lua tables
    // with native scalar types (so a handler gating on a boolean/numeric flag
    // — e.g. `video` reading `auto-stretch: false`, bd-5b21rbaq — sees the
    // real value) plus Q1's dotted-string lookup fallback.
    pampa::lua::ShortcodeArgs {
        positional,
        keyword,
        metadata: metadata.clone(),
    }
}

/// Convert a pampa `LuaShortcodeResult` back to a q2 `ShortcodeResult`.
fn lua_result_to_shortcode_result(
    result: pampa::lua::LuaShortcodeResult,
    source_info: &SourceInfo,
) -> ShortcodeResult {
    match result {
        pampa::lua::LuaShortcodeResult::Inlines(inlines) => ShortcodeResult::Inlines(inlines),
        pampa::lua::LuaShortcodeResult::Blocks(blocks) => ShortcodeResult::Blocks(blocks),
        pampa::lua::LuaShortcodeResult::Text(text) => {
            // Reuse the shortcode token's range; the stamper pass that
            // wraps this result then attaches the `Invocation` anchor.
            ShortcodeResult::Inlines(vec![Inline::Str(Str {
                text,
                source_info: source_info.clone(),
            })])
        }
        pampa::lua::LuaShortcodeResult::Error(msg) => {
            let diagnostic = DiagnosticMessageBuilder::warning("Shortcode error")
                .problem(msg)
                .with_location(source_info.clone())
                .build();
            ShortcodeResult::Error(ShortcodeError {
                key: "lua-shortcode".to_string(),
                diagnostic,
            })
        }
    }
}

/// After every shortcode handler dispatch, stamp Invocation provenance on the
/// returned nodes. Recurses into nested AST so every block and inline gets the
/// anchor.
///
/// Enrichment rules (per Plan 6 §"Lua-shortcode enrichment"):
/// - If the existing source_info is `Generated { by: filter, ... }` (Lua's
///   `filter_source_info` auto-attach), promote `by.kind` to `"shortcode"` and
///   move the `filter_path`/`line` data fields into `lua_path`/`lua_line`,
///   then append the Invocation anchor.
/// - Otherwise, replace with a fresh `Generated { by: shortcode(name),
///   from: [Invocation] }`.
fn stamp_shortcode_anchors(
    result: &mut ShortcodeResult,
    shortcode_name: &str,
    token_si: &SourceInfo,
) {
    let token_arc = Arc::new(token_si.clone());
    match result {
        ShortcodeResult::Inlines(inlines) => {
            for inline in inlines.iter_mut() {
                stamp_inline(inline, shortcode_name, &token_arc);
            }
        }
        ShortcodeResult::Blocks(blocks) => {
            for block in blocks.iter_mut() {
                stamp_block(block, shortcode_name, &token_arc);
            }
        }
        ShortcodeResult::Preserve | ShortcodeResult::Error(_) => {}
    }
}

/// [`stamp_inline`] over a list.
fn stamp_inlines(inlines: &mut Inlines, name: &str, token_arc: &Arc<SourceInfo>) {
    for child in inlines.iter_mut() {
        stamp_inline(child, name, token_arc);
    }
}

/// Stamp the Invocation anchor on a single inline and recurse into its children.
fn stamp_inline(inline: &mut Inline, name: &str, token_arc: &Arc<SourceInfo>) {
    let new_si = enrich_or_create(inline.source_info(), name, token_arc);
    *inline.source_info_mut() = new_si;
    match inline {
        Inline::Emph(Emph { content, .. })
        | Inline::Underline(Underline { content, .. })
        | Inline::Strong(Strong { content, .. })
        | Inline::Strikeout(Strikeout { content, .. })
        | Inline::Superscript(Superscript { content, .. })
        | Inline::Subscript(Subscript { content, .. })
        | Inline::SmallCaps(SmallCaps { content, .. }) => stamp_inlines(content, name, token_arc),
        Inline::Insert(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Delete(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Highlight(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Quoted(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Cite(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Link(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Image(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Span(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::EditComment(n) => stamp_inlines(&mut n.content, name, token_arc),
        Inline::Note(Note { content, .. }) => {
            for child in content.iter_mut() {
                stamp_block(child, name, token_arc);
            }
        }
        Inline::Custom(custom) => {
            for slot in custom.slots.values_mut() {
                match slot {
                    quarto_pandoc_types::custom::Slot::Inline(i) => {
                        stamp_inline(i, name, token_arc);
                    }
                    quarto_pandoc_types::custom::Slot::Inlines(is) => {
                        for child in is.iter_mut() {
                            stamp_inline(child, name, token_arc);
                        }
                    }
                    quarto_pandoc_types::custom::Slot::Block(b) => {
                        stamp_block(b, name, token_arc);
                    }
                    quarto_pandoc_types::custom::Slot::Blocks(bs) => {
                        for child in bs.iter_mut() {
                            stamp_block(child, name, token_arc);
                        }
                    }
                }
            }
        }
        // Leaves — no nested AST to walk.
        Inline::Str(_)
        | Inline::Code(_)
        | Inline::Space(_)
        | Inline::SoftBreak(_)
        | Inline::LineBreak(_)
        | Inline::Math(_)
        | Inline::RawInline(_)
        | Inline::Shortcode(_)
        | Inline::NoteReference(_)
        | Inline::Attr(_) => {}
    }
}

/// Stamp the Invocation anchor on a single block and recurse into its children.
fn stamp_block(block: &mut Block, name: &str, token_arc: &Arc<SourceInfo>) {
    let new_si = enrich_or_create(block.source_info(), name, token_arc);
    *block.source_info_mut() = new_si;
    match block {
        Block::Plain(Plain { content, .. }) | Block::Paragraph(Paragraph { content, .. }) => {
            for child in content.iter_mut() {
                stamp_inline(child, name, token_arc);
            }
        }
        Block::LineBlock(LineBlock { content, .. }) => {
            for line in content.iter_mut() {
                for child in line.iter_mut() {
                    stamp_inline(child, name, token_arc);
                }
            }
        }
        Block::Header(header) => {
            let Header { content, .. } = &mut **header;
            for child in content.iter_mut() {
                stamp_inline(child, name, token_arc);
            }
        }
        Block::BlockQuote(BlockQuote { content, .. }) => {
            for child in content.iter_mut() {
                stamp_block(child, name, token_arc);
            }
        }
        Block::OrderedList(_) | Block::BulletList(_) => {
            // `OrderedList` is boxed in `Block` and `BulletList` is not, so
            // one or-pattern cannot bind `content` for both.
            let content = match block {
                Block::OrderedList(list) => &mut list.content,
                Block::BulletList(list) => &mut list.content,
                _ => unreachable!("outer arm matched a list"),
            };
            for item in content.iter_mut() {
                for child in item.iter_mut() {
                    stamp_block(child, name, token_arc);
                }
            }
        }
        Block::DefinitionList(DefinitionList { content, .. }) => {
            for (term, defs) in content.iter_mut() {
                for child in term.iter_mut() {
                    stamp_inline(child, name, token_arc);
                }
                for def in defs.iter_mut() {
                    for child in def.iter_mut() {
                        stamp_block(child, name, token_arc);
                    }
                }
            }
        }
        Block::Figure(figure) => {
            let Figure {
                content, caption, ..
            } = &mut **figure;
            for child in content.iter_mut() {
                stamp_block(child, name, token_arc);
            }
            if let Some(short) = caption.short.as_mut() {
                for child in short.iter_mut() {
                    stamp_inline(child, name, token_arc);
                }
            }
            if let Some(long) = caption.long.as_mut() {
                for child in long.iter_mut() {
                    stamp_block(child, name, token_arc);
                }
            }
        }
        Block::Div(div) => {
            let Div { content, .. } = &mut **div;
            for child in content.iter_mut() {
                stamp_block(child, name, token_arc);
            }
        }
        Block::Table(table) => {
            let Table {
                caption,
                head,
                bodies,
                foot,
                ..
            } = &mut **table;
            if let Some(short) = caption.short.as_mut() {
                for child in short.iter_mut() {
                    stamp_inline(child, name, token_arc);
                }
            }
            if let Some(long) = caption.long.as_mut() {
                for child in long.iter_mut() {
                    stamp_block(child, name, token_arc);
                }
            }
            for row in head.rows.iter_mut() {
                for cell in row.cells.iter_mut() {
                    for child in cell.content.iter_mut() {
                        stamp_block(child, name, token_arc);
                    }
                }
            }
            for body in bodies.iter_mut() {
                for row in body.body.iter_mut() {
                    for cell in row.cells.iter_mut() {
                        for child in cell.content.iter_mut() {
                            stamp_block(child, name, token_arc);
                        }
                    }
                }
            }
            for row in foot.rows.iter_mut() {
                for cell in row.cells.iter_mut() {
                    for child in cell.content.iter_mut() {
                        stamp_block(child, name, token_arc);
                    }
                }
            }
        }
        Block::Custom(custom) => {
            for slot in custom.slots.values_mut() {
                match slot {
                    quarto_pandoc_types::custom::Slot::Inline(i) => {
                        stamp_inline(i, name, token_arc);
                    }
                    quarto_pandoc_types::custom::Slot::Inlines(is) => {
                        for child in is.iter_mut() {
                            stamp_inline(child, name, token_arc);
                        }
                    }
                    quarto_pandoc_types::custom::Slot::Block(b) => {
                        stamp_block(b, name, token_arc);
                    }
                    quarto_pandoc_types::custom::Slot::Blocks(bs) => {
                        for child in bs.iter_mut() {
                            stamp_block(child, name, token_arc);
                        }
                    }
                }
            }
        }
        // Leaves — no nested AST to walk.
        Block::NoteDefinitionPara(def) => {
            for child in def.content.iter_mut() {
                stamp_inline(child, name, token_arc);
            }
        }
        Block::NoteDefinitionFencedBlock(def) => {
            for child in def.content.iter_mut() {
                stamp_block(child, name, token_arc);
            }
        }
        Block::CodeBlock(_)
        | Block::RawBlock(_)
        | Block::HorizontalRule(_)
        | Block::BlockMetadata(_)
        | Block::CaptionBlock(_) => {}
    }
}

/// Build the `SourceInfo` for a freshly-resolved shortcode node.
///
/// If the existing source_info is `Generated { by: filter, ... }` (a Lua
/// auto-attach from `filter_source_info`), promote the kind to `"shortcode"`
/// and migrate the `filter_path`/`line` data fields into `lua_path`/`lua_line`,
/// preserving the Lua-side dispatch precision alongside the new shortcode
/// context. Otherwise, mint a fresh `Generated { by: shortcode(name), ... }`.
///
/// In both branches, append an Invocation anchor pointing at the shortcode
/// token's source range (`token_arc`).
///
/// NOTE: the `filter_path`/`line` reads below are temporary. When
/// **bd-36fr9** (Lua-file registration in `SourceContext`) lands, those
/// fields move out of `by.data` and into a typed `Dispatch` anchor inside
/// `from`. This branch will then read the existing Dispatch anchor and copy
/// it alongside the Invocation.
///
/// NOTE: **bd-129m3** (ValueSource anchor stamping for `meta` / `var`
/// shortcodes) is the integration point for appending a second anchor
/// when the metadata loader threads per-key source-info through.
fn enrich_or_create(existing: &SourceInfo, name: &str, token_arc: &Arc<SourceInfo>) -> SourceInfo {
    let by = match existing {
        SourceInfo::Generated(g) if g.by.kind == "filter" => {
            let by = &g.by;
            let lua_path = by.data.get("filter_path").cloned();
            let lua_line = by.data.get("line").cloned();
            let mut data = serde_json::json!({ "name": name });
            if let Some(p) = lua_path {
                data["lua_path"] = p;
            }
            if let Some(l) = lua_line {
                data["lua_line"] = l;
            }
            By {
                kind: "shortcode".to_string(),
                data,
            }
        }
        _ => By::shortcode(name),
    };
    SourceInfo::generated_with(by, smallvec![Anchor::invocation(Arc::clone(token_arc))])
}

/// Extract shortcode paths from merged metadata.
///
/// After metadata merge, `meta["shortcodes"]` contains an array of paths
/// (either `ConfigValueKind::Path` from extensions or plain strings from
/// `_quarto.yml`, a `_metadata.yml` or front matter). Each resolves
/// against the file that declared it (`crate::config_paths`, bd-lwvumpfk).
pub fn extract_shortcode_paths(
    meta: &ConfigValue,
    ctx: &crate::config_paths::PathCtx<'_>,
) -> Vec<PathBuf> {
    let Some(sc_val) = meta.get("shortcodes") else {
        return vec![];
    };
    let Some(items) = sc_val.as_array() else {
        return vec![];
    };
    items
        .iter()
        .filter_map(|item| crate::config_paths::resolve_config_path(item, ctx))
        .filter_map(|r| r.file())
        .collect()
}

#[async_trait::async_trait(?Send)]
impl AstTransform for ShortcodeResolveTransform {
    fn name(&self) -> &str {
        "shortcode-resolve"
    }

    fn phase(&self) -> TransformPhase {
        TransformPhase::Normalization
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        // Collect diagnostics during traversal
        let mut diagnostics: Vec<DiagnosticMessage> = Vec::new();

        // Create Lua engine on the stack if we have paths, extensions, or a runtime.
        // The engine is !Send + !Sync so it cannot be stored as a field.
        let mut lua_engine = if (!self.lua_shortcode_paths.is_empty()
            || !self.extensions.is_empty())
            && let Some(runtime) = self.runtime.as_ref()
        {
            let runtime = runtime.clone();
            let mut lua_options = crate::lmd::lua_options_for_document(
                ctx.project,
                runtime.as_ref(),
                ctx.document,
                ctx.output_path(),
                self.env_snapshot.clone(),
                ctx.format.base_format(),
                &ast.meta,
                ctx.format,
            );
            // A brand that does not load is reported by the stage that applies
            // it (theme CSS, or the Pandoc writer).
            lua_options.host.brand = crate::lua_brand::document_brand_modes(
                &ast.meta,
                ctx.source_context,
                ctx.project,
                ctx.document,
                runtime.as_ref(),
            )
            .ok()
            .flatten()
            .map(|m| crate::lua_brand::host_brand(&m, &ctx.project.dir, ctx.format));
            match pampa::lua::LuaShortcodeEngine::new_with(
                &self.target_format,
                runtime,
                &lua_options,
            ) {
                Ok(mut engine) => {
                    // Load scripts from metadata-specified paths. These load
                    // before extension scripts, so a same-named extension
                    // handler overrides a document-level one (Q1 precedence).
                    for path in &self.lua_shortcode_paths {
                        if let Err(e) = engine.load_script(path).await {
                            diagnostics.push(
                                DiagnosticMessageBuilder::warning("Shortcode script error")
                                    .with_code("Q-16-2")
                                    .problem(format!(
                                        "Failed to load shortcode script `{}`: {}",
                                        path.display(),
                                        e
                                    ))
                                    .build(),
                            );
                        }
                    }
                    Some(LuaEngineState {
                        engine,
                        extensions_loaded: false,
                    })
                }
                Err(e) => {
                    diagnostics.push(
                        DiagnosticMessageBuilder::warning("Lua shortcode engine error")
                            .problem(format!("Failed to create Lua shortcode engine: {}", e))
                            .build(),
                    );
                    None
                }
            }
        } else {
            None
        };

        // Normalize dates before anything can read them, so `{{< meta date >}}`
        // sees the formatted value (Q1's pre-Pandoc rewrite). The date inputs
        // resolve first so a date may itself be written with a shortcode.
        if let Some(runtime) = self.runtime.as_ref() {
            let authored = ast.meta.clone();
            for key in crate::transforms::date_normalize::DATE_INPUT_KEYS {
                if let Some(value) = ast.meta.get_path_mut(&[key]) {
                    resolve_config_value(value, self, &authored, &mut diagnostics, &mut lua_engine)
                        .await;
                }
            }
            crate::transforms::date_normalize::normalize_dates(
                &mut ast.meta,
                ctx,
                runtime.as_ref(),
            );
        }

        // Resolve shortcodes in metadata values first (Q1 parity: the
        // filter traversal walks `doc.meta` — jog.lua:173 — so shortcodes
        // resolve in ALL metadata values, not a blessed set). Handler
        // lookups during the meta walk read a pre-walk snapshot: a value
        // referencing another metadata key sees that key's authored
        // (unresolved) form, which keeps resolution order-independent.
        // Running meta before blocks means body-level `{{< meta k >}}`
        // lookups observe already-resolved metadata values.
        let meta_snapshot = ast.meta.clone();
        resolve_config_value(
            &mut ast.meta,
            self,
            &meta_snapshot,
            &mut diagnostics,
            &mut lua_engine,
        )
        .await;

        // Resolve shortcodes in all blocks
        resolve_blocks(
            &mut ast.blocks,
            self,
            &ast.meta,
            &mut diagnostics,
            &mut lua_engine,
        )
        .await;

        // Expand shortcodes *textually* in the resolved include slots
        // (`rendered.includes.*`, written by IncludeResolveStage before
        // any transform ran). Include files are HTML, not qmd — Q1
        // substitutes shortcodes in them without markdown parsing, and
        // so do we. Handler lookups see the fully-resolved metadata
        // (both walks above have completed).
        let resolved_meta = ast.meta.clone();
        expand_include_slot_shortcodes(
            &mut ast.meta,
            self,
            &resolved_meta,
            &mut diagnostics,
            &mut lua_engine,
        )
        .await;

        // Extract Lua-registered data before the engine is dropped
        if let Some(state) = lua_engine.as_mut() {
            let engine = &mut state.engine;
            // Extract diagnostics from quarto.warn()/quarto.error()
            match engine.extract_diagnostics() {
                Ok(lua_diags) => diagnostics.extend(lua_diags),
                Err(e) => diagnostics.push(
                    DiagnosticMessageBuilder::warning("Lua extraction error")
                        .problem(format!("Failed to extract Lua diagnostics: {}", e))
                        .build(),
                ),
            }

            // Extract HTML dependencies and store as artifacts
            match engine.extract_html_dependencies() {
                Ok(deps) => {
                    if let Some(ref runtime) = self.runtime {
                        crate::dependency::store_html_dependencies(
                            deps,
                            &mut ctx.artifacts,
                            runtime.as_ref(),
                            &mut diagnostics,
                        );
                    }
                }
                Err(e) => diagnostics.push(
                    DiagnosticMessageBuilder::warning("Lua extraction error")
                        .problem(format!("Failed to extract HTML dependencies: {}", e))
                        .build(),
                ),
            }

            // Extract text includes and push onto context
            match engine.extract_text_includes() {
                Ok(includes) => {
                    crate::dependency::push_text_includes(includes, &mut ctx.includes);
                }
                Err(e) => diagnostics.push(
                    DiagnosticMessageBuilder::warning("Lua extraction error")
                        .problem(format!("Failed to extract text includes: {}", e))
                        .build(),
                ),
            }

            // The text `pandoc.read` parsed in the handlers; registered in
            // the document by `AstTransformsStage` (GH #884).
            ctx.read_sources.extend(engine.take_read_sources());

            // Surface handler-name shadowing as informational diagnostics
            // (D4). Info level on purpose: overriding a built-in extension
            // is a supported pattern, so this must not trip
            // warnings-as-errors or the smoke suite's default assertion.
            for event in engine.take_shadow_events() {
                diagnostics.push(
                    DiagnosticMessageBuilder::info("Shortcode handler shadowed")
                        .with_code("Q-16-4")
                        .problem(format!(
                            "Shortcode handler `{}` from `{}` is overridden by `{}` (later registration wins)",
                            event.handler, event.previous_script, event.new_script
                        ))
                        .build(),
                );
            }
        }

        // Add any diagnostics to the render context
        for diagnostic in diagnostics {
            ctx.add_diagnostic(diagnostic);
        }

        Ok(())
    }
}

/// Resolve shortcodes inside a metadata `ConfigValue` tree.
///
/// Walks every `PandocInlines` / `PandocBlocks` value (recursing through
/// maps and arrays) and runs the ordinary inline/block shortcode
/// resolution on each. Scalars, paths, globs, and exprs are left alone —
/// plain YAML strings are not shortcode-bearing unless something parsed
/// them as markdown first (document frontmatter always is; project-config
/// presentation keys are via `ConfigMarkdownTransform`).
///
/// `metadata` is the handler-lookup context — callers pass a pre-walk
/// snapshot of the full metadata so `{{< meta k >}}` inside a metadata
/// value resolves against authored values, independent of walk order.
fn resolve_config_value<'a>(
    value: &'a mut ConfigValue,
    transform: &'a ShortcodeResolveTransform,
    metadata: &'a ConfigValue,
    diagnostics: &'a mut Vec<DiagnosticMessage>,
    lua_engine: &'a mut Option<LuaEngineState>,
) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async move {
        match &mut value.value {
            ConfigValueKind::PandocInlines(inlines) => {
                resolve_inlines(inlines, transform, metadata, diagnostics, lua_engine).await;
            }
            ConfigValueKind::PandocBlocks(blocks) => {
                resolve_blocks(blocks, transform, metadata, diagnostics, lua_engine).await;
            }
            ConfigValueKind::Array(items) => {
                for item in items {
                    resolve_config_value(item, transform, metadata, diagnostics, lua_engine).await;
                }
            }
            ConfigValueKind::Map(entries) => {
                for entry in entries {
                    resolve_config_value(
                        &mut entry.value,
                        transform,
                        metadata,
                        diagnostics,
                        lua_engine,
                    )
                    .await;
                }
            }
            ConfigValueKind::Scalar { .. }
            | ConfigValueKind::Path(_)
            | ConfigValueKind::Glob(_)
            | ConfigValueKind::Expr(_) => {}
        }
    })
}

/// Expand shortcodes textually in the `rendered.includes.{header,
/// before-body, after-body}` string arrays.
///
/// Text context (Q1's `apply_code_shortcode` analog): results are
/// stringified, escaped shortcodes come out in single-brace literal
/// form, and errors follow the body-text policy — a plain `?key`
/// marker in the text plus the handler's diagnostic. (No markup in the
/// marker: these strings land in arbitrary HTML positions.)
async fn expand_include_slot_shortcodes(
    meta: &mut ConfigValue,
    transform: &ShortcodeResolveTransform,
    handler_meta: &ConfigValue,
    diagnostics: &mut Vec<DiagnosticMessage>,
    lua_engine: &mut Option<LuaEngineState>,
) {
    for slot in ["header", "before-body", "after-body"] {
        let Some(slot_value) = meta.get_path_mut(&["rendered", "includes", slot]) else {
            continue;
        };
        let ConfigValueKind::Array(items) = &mut slot_value.value else {
            continue;
        };
        for item in items {
            let ConfigValueKind::Scalar {
                yaml: yaml_rust2::Yaml::String(text),
                ..
            } = &item.value
            else {
                continue;
            };
            let Some(segments) = crate::transforms::parse_text_shortcodes(text, &item.source_info)
            else {
                continue;
            };
            let expanded = expand_text_segments(
                segments,
                transform,
                handler_meta,
                &item.source_info,
                diagnostics,
                lua_engine,
                UnhandledInclude::Report,
            )
            .await;
            item.value = ConfigValueKind::scalar(yaml_rust2::Yaml::String(expanded));
        }
    }
}

/// What a text context does with an `include` shortcode that reached
/// this transform — i.e. one `IncludeExpansionStage` did not expand.
#[derive(Clone, Copy, PartialEq, Eq)]
enum UnhandledInclude {
    /// Emit the `?include` marker and the Q-17-4 diagnostic. Correct
    /// where the include really was dropped and contributes nothing.
    Report,
    /// Emit the shortcode's source text verbatim.
    ///
    /// Used for **code text**, where `?include` would corrupt a listing
    /// (bd-include-in-code-block-f8mvtczn). Every include that occupies
    /// a whole line of a fence is expanded back at stage 3; one still
    /// here shares its line with code, which the line-strict rule
    /// deliberately does not treat as an include — so the author's
    /// literal text is what belongs in the output. Q1 does the same,
    /// and silently: its `isBlockShortcode` never matches the line, so
    /// nothing touches it.
    Preserve,
}

/// Stringify a parsed segment list, dispatching each shortcode through
/// the transform's handler registry.
async fn expand_text_segments(
    segments: Vec<crate::transforms::TextSegment>,
    transform: &ShortcodeResolveTransform,
    handler_meta: &ConfigValue,
    source_info: &SourceInfo,
    diagnostics: &mut Vec<DiagnosticMessage>,
    lua_engine: &mut Option<LuaEngineState>,
    unhandled_include: UnhandledInclude,
) -> String {
    use crate::transforms::TextSegment;

    let mut out = String::new();
    for segment in segments {
        match segment {
            TextSegment::Literal(text) => out.push_str(&text),
            TextSegment::Shortcode(shortcode) => {
                let ctx = ShortcodeContext {
                    metadata: handler_meta,
                    source_info,
                };
                let result = transform
                    .dispatch_shortcode(
                        &shortcode,
                        &ctx,
                        ResolutionContext::Text,
                        lua_engine,
                        diagnostics,
                    )
                    .await;
                match result {
                    ShortcodeResult::Inlines(inlines) => out.push_str(
                        &crate::transforms::metadata_normalize::inlines_to_plain_text(&inlines),
                    ),
                    ShortcodeResult::Blocks(blocks) => {
                        let inlines = flatten_blocks_to_inlines(&blocks, source_info);
                        out.push_str(
                            &crate::transforms::metadata_normalize::inlines_to_plain_text(&inlines),
                        );
                    }
                    ShortcodeResult::Error(error) => {
                        if unhandled_include == UnhandledInclude::Preserve && error.key == "include"
                        {
                            // Code text: print what the author wrote.
                            // See `UnhandledInclude`.
                            out.push_str(&pampa::writers::qmd::shortcode_source_text(&shortcode));
                        } else {
                            diagnostics.push(error.diagnostic);
                            out.push('?');
                            out.push_str(&error.key);
                        }
                    }
                    ShortcodeResult::Preserve => {
                        out.push_str(&pampa::writers::qmd::shortcode_source_text(&shortcode));
                    }
                }
            }
        }
    }
    out
}

/// True when a code element opts out of text-level shortcode
/// substitution (Q1's `code_handler` guards): engine-produced cell
/// code (`.cell-code` — the engine already processed the text, so it
/// must print as-is) or an explicit `shortcodes="false"` attribute
/// (the documented technique for displaying shortcode syntax).
///
/// Shared with `IncludeExpansionStage`, which honors the same opt-out
/// when splicing a `{{< include … >}}` inside a code fence
/// (bd-include-in-code-block-f8mvtczn) — one predicate so the two
/// passes cannot disagree about which fences are off-limits. Note the
/// `.cell-code` half is unreachable from that earlier stage (the class
/// is written later, by the engine); it is included anyway so the
/// definition stays single-sourced.
pub(crate) fn code_shortcode_opt_out(attr: &Attr) -> bool {
    attr.1.iter().any(|class| class == "cell-code")
        || attr.2.get("shortcodes").is_some_and(|v| v == "false")
}

/// Expand `{{< … >}}` occurrences in a plain-text field in place:
/// code/raw/math text, attribute values, link/image targets
/// (bd-fz6gwfq0; Q1's `apply_code_shortcode` analog). No-op when the
/// text contains no shortcode candidates.
async fn expand_text_in_place(
    text: &mut String,
    transform: &ShortcodeResolveTransform,
    metadata: &ConfigValue,
    source_info: &SourceInfo,
    diagnostics: &mut Vec<DiagnosticMessage>,
    lua_engine: &mut Option<LuaEngineState>,
    unhandled_include: UnhandledInclude,
) {
    if let Some(segments) = crate::transforms::parse_text_shortcodes(text, source_info) {
        *text = expand_text_segments(
            segments,
            transform,
            metadata,
            source_info,
            diagnostics,
            lua_engine,
            unhandled_include,
        )
        .await;
    }
}

/// Expand shortcodes in attribute *values* (Q1's `attr_handler`
/// expands values only — never the id or classes).
async fn expand_attr_value_shortcodes(
    attr: &mut Attr,
    transform: &ShortcodeResolveTransform,
    metadata: &ConfigValue,
    source_info: &SourceInfo,
    diagnostics: &mut Vec<DiagnosticMessage>,
    lua_engine: &mut Option<LuaEngineState>,
) {
    for (_key, value) in attr.2.iter_mut() {
        expand_text_in_place(
            value,
            transform,
            metadata,
            source_info,
            diagnostics,
            lua_engine,
            UnhandledInclude::Report,
        )
        .await;
    }
}

/// Resolve shortcodes in a vector of blocks.
///
/// Uses index-based iteration because block-context shortcodes can splice
/// multiple blocks in place of a single Para/Plain.
///
/// Returns a boxed future because this function is mutually recursive with
/// `resolve_block`, `resolve_inlines`, and `recurse_inline`.
fn resolve_blocks<'a>(
    blocks: &'a mut Vec<Block>,
    transform: &'a ShortcodeResolveTransform,
    metadata: &'a ConfigValue,
    diagnostics: &'a mut Vec<DiagnosticMessage>,
    lua_engine: &'a mut Option<LuaEngineState>,
) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async move {
        let mut i = 0;
        while i < blocks.len() {
            // Check for block-context shortcode: Para/Plain with exactly one non-escaped Shortcode
            if let Some(shortcode) = single_shortcode_in_para_or_plain(&blocks[i]) {
                let shortcode_owned = shortcode.clone();
                let ctx = ShortcodeContext {
                    metadata,
                    source_info: &shortcode_owned.source_info,
                };
                match transform
                    .resolve_shortcode(
                        &shortcode_owned,
                        &ctx,
                        ResolutionContext::Block,
                        lua_engine,
                        diagnostics,
                    )
                    .await
                {
                    ShortcodeResult::Blocks(new_blocks) => {
                        // An empty result removes the paragraph; `i` then
                        // already points at the next block, so don't skip it.
                        let n = new_blocks.len();
                        blocks.splice(i..=i, new_blocks);
                        i += n;
                        continue;
                    }
                    ShortcodeResult::Inlines(inlines) if inlines.is_empty() => {
                        // Empty result in block context (e.g. an empty Lua
                        // `Blocks({})`, which is indistinguishable from empty
                        // Inlines): remove the paragraph, as Quarto 1 does.
                        blocks.remove(i);
                        continue;
                    }
                    ShortcodeResult::Inlines(inlines) => {
                        replace_shortcode_in_block(&mut blocks[i], inlines);
                        i += 1;
                        continue;
                    }
                    ShortcodeResult::Error(error) => {
                        diagnostics.push(error.diagnostic);
                        let error_inline =
                            make_error_inline(&error.key, &shortcode_owned.source_info);
                        replace_shortcode_in_block(&mut blocks[i], vec![error_inline]);
                        i += 1;
                        continue;
                    }
                    ShortcodeResult::Preserve => {
                        let literal = shortcode_to_literal(&shortcode_owned);
                        replace_shortcode_in_block(&mut blocks[i], vec![literal]);
                        i += 1;
                        continue;
                    }
                }
            }
            // General case: recurse into block
            resolve_block(&mut blocks[i], transform, metadata, diagnostics, lua_engine).await;
            i += 1;
        }
    })
}

/// Check if a block is a Para/Plain with exactly one non-escaped Shortcode inline.
fn single_shortcode_in_para_or_plain(block: &Block) -> Option<&Shortcode> {
    let content = match block {
        Block::Paragraph(Paragraph { content, .. }) | Block::Plain(Plain { content, .. }) => {
            content
        }
        _ => return None,
    };
    if content.len() != 1 {
        return None;
    }
    match &content[0] {
        Inline::Shortcode(sc) if !sc.is_escaped => Some(sc),
        _ => None,
    }
}

/// Replace the single Shortcode inline in a Para/Plain with the given inlines.
fn replace_shortcode_in_block(block: &mut Block, inlines: Vec<Inline>) {
    match block {
        Block::Paragraph(Paragraph { content, .. }) | Block::Plain(Plain { content, .. }) => {
            *content = inlines;
        }
        _ => {}
    }
}

/// Resolve shortcodes in a single block.
///
/// Returns a boxed future because this function is mutually recursive with
/// `resolve_blocks`, `resolve_inlines`, and `recurse_inline`.
fn resolve_block<'a>(
    block: &'a mut Block,
    transform: &'a ShortcodeResolveTransform,
    metadata: &'a ConfigValue,
    diagnostics: &'a mut Vec<DiagnosticMessage>,
    lua_engine: &'a mut Option<LuaEngineState>,
) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async move {
        match block {
            Block::Plain(Plain { content, .. }) | Block::Paragraph(Paragraph { content, .. }) => {
                resolve_inlines(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Block::LineBlock(LineBlock { content, .. }) => {
                for line in content {
                    resolve_inlines(line, transform, metadata, diagnostics, lua_engine).await;
                }
            }
            Block::Header(header) => {
                let Header {
                    attr,
                    content,
                    source_info,
                    ..
                } = &mut **header;
                expand_attr_value_shortcodes(
                    attr,
                    transform,
                    metadata,
                    source_info,
                    diagnostics,
                    lua_engine,
                )
                .await;
                resolve_inlines(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Block::BlockQuote(BlockQuote { content, .. }) => {
                resolve_blocks(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Block::OrderedList(ordered_list) => {
                let OrderedList { content, .. } = &mut **ordered_list;
                for item in content {
                    resolve_blocks(item, transform, metadata, diagnostics, lua_engine).await;
                }
            }
            Block::BulletList(BulletList { content, .. }) => {
                for item in content {
                    resolve_blocks(item, transform, metadata, diagnostics, lua_engine).await;
                }
            }
            Block::DefinitionList(DefinitionList { content, .. }) => {
                for (term, defs) in content {
                    resolve_inlines(term, transform, metadata, diagnostics, lua_engine).await;
                    for def in defs {
                        resolve_blocks(def, transform, metadata, diagnostics, lua_engine).await;
                    }
                }
            }
            Block::Figure(figure) => {
                let Figure {
                    content, caption, ..
                } = &mut **figure;
                resolve_blocks(content, transform, metadata, diagnostics, lua_engine).await;
                if let Some(short) = &mut caption.short {
                    resolve_inlines(short, transform, metadata, diagnostics, lua_engine).await;
                }
                if let Some(long) = &mut caption.long {
                    resolve_blocks(long, transform, metadata, diagnostics, lua_engine).await;
                }
            }
            Block::Div(div) => {
                let Div {
                    attr,
                    content,
                    source_info,
                    ..
                } = &mut **div;
                expand_attr_value_shortcodes(
                    attr,
                    transform,
                    metadata,
                    source_info,
                    diagnostics,
                    lua_engine,
                )
                .await;
                resolve_blocks(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Block::Table(table) => {
                let Table {
                    caption,
                    head,
                    bodies,
                    foot,
                    ..
                } = &mut **table;
                // Table caption
                if let Some(short) = &mut caption.short {
                    resolve_inlines(short, transform, metadata, diagnostics, lua_engine).await;
                }
                if let Some(long) = &mut caption.long {
                    resolve_blocks(long, transform, metadata, diagnostics, lua_engine).await;
                }
                // Table head
                for row in &mut head.rows {
                    for cell in &mut row.cells {
                        resolve_blocks(
                            &mut cell.content,
                            transform,
                            metadata,
                            diagnostics,
                            lua_engine,
                        )
                        .await;
                    }
                }
                // Table bodies
                for body in bodies {
                    for row in &mut body.body {
                        for cell in &mut row.cells {
                            resolve_blocks(
                                &mut cell.content,
                                transform,
                                metadata,
                                diagnostics,
                                lua_engine,
                            )
                            .await;
                        }
                    }
                }
                // Table foot
                for row in &mut foot.rows {
                    for cell in &mut row.cells {
                        resolve_blocks(
                            &mut cell.content,
                            transform,
                            metadata,
                            diagnostics,
                            lua_engine,
                        )
                        .await;
                    }
                }
            }
            Block::Custom(custom) => {
                // Resolve shortcodes in custom node slots
                for slot in custom.slots.values_mut() {
                    match slot {
                        quarto_pandoc_types::custom::Slot::Block(b) => {
                            resolve_block(b, transform, metadata, diagnostics, lua_engine).await;
                        }
                        quarto_pandoc_types::custom::Slot::Blocks(bs) => {
                            resolve_blocks(bs, transform, metadata, diagnostics, lua_engine).await;
                        }
                        quarto_pandoc_types::custom::Slot::Inline(i) => {
                            let mut inlines = vec![i.as_ref().clone()];
                            resolve_inlines(
                                &mut inlines,
                                transform,
                                metadata,
                                diagnostics,
                                lua_engine,
                            )
                            .await;
                            if inlines.len() == 1 {
                                **i = inlines.pop().unwrap();
                            }
                            // If resolution produced multiple inlines, we can't put them
                            // back into a single Inline slot - keep the original
                        }
                        quarto_pandoc_types::custom::Slot::Inlines(is) => {
                            resolve_inlines(is, transform, metadata, diagnostics, lua_engine).await;
                        }
                    }
                }
            }
            // Text contexts — Q1 substitutes shortcodes textually in
            // code and raw text (`apply_code_shortcode`; bd-fz6gwfq0).
            Block::CodeBlock(code_block) => {
                // Q1 expands no code-block attribute values, with one
                // exception in effect: `lst-cap` becomes the listing
                // caption (parsed after this pass by
                // `FloatRefTargetSugarTransform`), where Q1 expands
                // shortcodes. Expand just that value (bd-xjg7vl6c).
                if let Some(cap) = code_block.attr.2.get_mut("lst-cap") {
                    expand_text_in_place(
                        cap,
                        transform,
                        metadata,
                        &code_block.source_info,
                        diagnostics,
                        lua_engine,
                        UnhandledInclude::Report,
                    )
                    .await;
                }
                if !code_shortcode_opt_out(&code_block.attr) {
                    expand_text_in_place(
                        &mut code_block.text,
                        transform,
                        metadata,
                        &code_block.source_info,
                        diagnostics,
                        lua_engine,
                        UnhandledInclude::Preserve,
                    )
                    .await;
                }
            }
            Block::RawBlock(raw_block) => {
                expand_text_in_place(
                    &mut raw_block.text,
                    transform,
                    metadata,
                    &raw_block.source_info,
                    diagnostics,
                    lua_engine,
                    UnhandledInclude::Report,
                )
                .await;
            }
            // Footnote definitions (`[^id]: …` and the fenced `::: ^id`
            // form) become `Inline::Note`s in `FootnotesTransform`, which
            // runs after this pass and moves the content over unchanged,
            // so they must be resolved here (bd-xjg7vl6c).
            Block::NoteDefinitionPara(def) => {
                resolve_inlines(
                    &mut def.content,
                    transform,
                    metadata,
                    diagnostics,
                    lua_engine,
                )
                .await;
            }
            Block::NoteDefinitionFencedBlock(def) => {
                resolve_blocks(
                    &mut def.content,
                    transform,
                    metadata,
                    diagnostics,
                    lua_engine,
                )
                .await;
            }
            // These blocks don't contain inlines that could have shortcodes
            Block::HorizontalRule(_) | Block::BlockMetadata(_) | Block::CaptionBlock(_) => {}
        }
    })
}

/// Resolve shortcodes in a vector of inlines.
///
/// Returns a boxed future because this function is mutually recursive with
/// `resolve_blocks`, `resolve_block`, and `recurse_inline`.
fn resolve_inlines<'a>(
    inlines: &'a mut Vec<Inline>,
    transform: &'a ShortcodeResolveTransform,
    metadata: &'a ConfigValue,
    diagnostics: &'a mut Vec<DiagnosticMessage>,
    lua_engine: &'a mut Option<LuaEngineState>,
) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async move {
        let mut i = 0;
        while i < inlines.len() {
            if let Inline::Shortcode(shortcode) = &inlines[i] {
                let shortcode_owned = shortcode.clone();
                let shortcode_ctx = ShortcodeContext {
                    metadata,
                    source_info: &shortcode_owned.source_info,
                };

                match transform
                    .resolve_shortcode(
                        &shortcode_owned,
                        &shortcode_ctx,
                        ResolutionContext::Inline,
                        lua_engine,
                        diagnostics,
                    )
                    .await
                {
                    ShortcodeResult::Inlines(replacement) => {
                        // Replace shortcode with resolved inlines
                        let replacement_len = replacement.len();
                        inlines.splice(i..=i, replacement);
                        // Advance past the replacement (they shouldn't contain shortcodes,
                        // but even if they do, we don't want infinite loops)
                        i += replacement_len.max(1);
                    }
                    ShortcodeResult::Blocks(blocks) => {
                        // Graceful degradation: flatten blocks to inlines
                        // (Q1's blocks_to_inlines behavior). When flattening
                        // loses ALL the output (e.g. video's raw HTML block
                        // inside a sentence), that silent vanishing is
                        // undiagnosable — warn with the position named
                        // (bd-u145dg3y).
                        let replacement =
                            flatten_blocks_to_inlines(&blocks, &shortcode_owned.source_info);
                        if replacement.is_empty() && !blocks.is_empty() {
                            diagnostics.push(
                                DiagnosticMessageBuilder::warning(
                                    "Block shortcode output dropped in inline position",
                                )
                                .with_code("Q-16-6")
                                .problem(format!(
                                    "The `{}` shortcode produced block-level output that cannot be placed in inline position; it was dropped",
                                    shortcode_owned.name
                                ))
                                .add_hint(
                                    "Put the shortcode in its own paragraph, surrounded by blank lines",
                                )
                                .with_location(shortcode_owned.source_info.clone())
                                .build(),
                            );
                        }
                        let replacement_len = replacement.len();
                        inlines.splice(i..=i, replacement);
                        i += replacement_len.max(1);
                    }
                    ShortcodeResult::Error(error) => {
                        // Emit diagnostic
                        diagnostics.push(error.diagnostic);
                        // Replace with visible error (TS Quarto style)
                        let error_inline =
                            make_error_inline(&error.key, &shortcode_owned.source_info);
                        inlines[i] = error_inline;
                        i += 1;
                    }
                    ShortcodeResult::Preserve => {
                        // Convert escaped shortcode to literal text
                        let literal = shortcode_to_literal(&shortcode_owned);
                        inlines[i] = literal;
                        i += 1;
                    }
                }
            } else {
                // Recurse into inline containers
                recurse_inline(
                    &mut inlines[i],
                    transform,
                    metadata,
                    diagnostics,
                    lua_engine,
                )
                .await;
                i += 1;
            }
        }
    })
}

/// Recurse into an inline element to resolve nested shortcodes.
///
/// Returns a boxed future because this function is mutually recursive with
/// `resolve_blocks`, `resolve_block`, and `resolve_inlines`.
fn recurse_inline<'a>(
    inline: &'a mut Inline,
    transform: &'a ShortcodeResolveTransform,
    metadata: &'a ConfigValue,
    diagnostics: &'a mut Vec<DiagnosticMessage>,
    lua_engine: &'a mut Option<LuaEngineState>,
) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async move {
        match inline {
            Inline::Emph(Emph { content, .. })
            | Inline::Underline(Underline { content, .. })
            | Inline::Strong(Strong { content, .. })
            | Inline::Strikeout(Strikeout { content, .. })
            | Inline::Superscript(Superscript { content, .. })
            | Inline::Subscript(Subscript { content, .. })
            | Inline::SmallCaps(SmallCaps { content, .. }) => {
                resolve_inlines(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Insert(n) => {
                resolve_inlines(&mut n.content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Delete(n) => {
                resolve_inlines(&mut n.content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Highlight(n) => {
                resolve_inlines(&mut n.content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Quoted(n) => {
                resolve_inlines(&mut n.content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Cite(n) => {
                resolve_inlines(&mut n.content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Link(_) | Inline::Image(_) => {
                // `Link` and `Image` are boxed in `Inline`, so one or-pattern
                // cannot destructure both; pick the fields apart here.
                let (attr, content, target, source_info) = match inline {
                    Inline::Link(link) => {
                        let Link {
                            attr,
                            content,
                            target,
                            source_info,
                            ..
                        } = &mut **link;
                        (attr, content, target, source_info)
                    }
                    Inline::Image(image) => {
                        let Image {
                            attr,
                            content,
                            target,
                            source_info,
                            ..
                        } = &mut **image;
                        (attr, content, target, source_info)
                    }
                    _ => unreachable!("outer arm matched Link or Image"),
                };
                expand_attr_value_shortcodes(
                    attr,
                    transform,
                    metadata,
                    source_info,
                    diagnostics,
                    lua_engine,
                )
                .await;
                // Q1 expands the link target / image src (not the title).
                expand_text_in_place(
                    &mut target.0,
                    transform,
                    metadata,
                    source_info,
                    diagnostics,
                    lua_engine,
                    UnhandledInclude::Report,
                )
                .await;
                resolve_inlines(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Note(Note { content, .. }) => {
                resolve_blocks(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Span(span) => {
                let Span {
                    attr,
                    content,
                    source_info,
                    ..
                } = &mut **span;
                expand_attr_value_shortcodes(
                    attr,
                    transform,
                    metadata,
                    source_info,
                    diagnostics,
                    lua_engine,
                )
                .await;
                resolve_inlines(content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::EditComment(n) => {
                resolve_inlines(&mut n.content, transform, metadata, diagnostics, lua_engine).await;
            }
            Inline::Custom(custom) => {
                // Resolve shortcodes in custom inline node slots
                for slot in custom.slots.values_mut() {
                    match slot {
                        quarto_pandoc_types::custom::Slot::Inlines(is) => {
                            resolve_inlines(is, transform, metadata, diagnostics, lua_engine).await;
                        }
                        quarto_pandoc_types::custom::Slot::Inline(i) => {
                            let mut inlines = vec![i.as_ref().clone()];
                            resolve_inlines(
                                &mut inlines,
                                transform,
                                metadata,
                                diagnostics,
                                lua_engine,
                            )
                            .await;
                            if inlines.len() == 1 {
                                **i = inlines.pop().unwrap();
                            }
                        }
                        quarto_pandoc_types::custom::Slot::Blocks(bs) => {
                            resolve_blocks(bs, transform, metadata, diagnostics, lua_engine).await;
                        }
                        quarto_pandoc_types::custom::Slot::Block(b) => {
                            resolve_block(b, transform, metadata, diagnostics, lua_engine).await;
                        }
                    }
                }
            }
            // Text contexts — Q1 substitutes shortcodes textually in
            // code, raw, and math text (`apply_code_shortcode`;
            // bd-fz6gwfq0).
            Inline::Code(code) => {
                if !code_shortcode_opt_out(&code.attr) {
                    expand_text_in_place(
                        &mut code.text,
                        transform,
                        metadata,
                        &code.source_info,
                        diagnostics,
                        lua_engine,
                        UnhandledInclude::Preserve,
                    )
                    .await;
                }
            }
            Inline::RawInline(raw) => {
                expand_text_in_place(
                    &mut raw.text,
                    transform,
                    metadata,
                    &raw.source_info,
                    diagnostics,
                    lua_engine,
                    UnhandledInclude::Report,
                )
                .await;
            }
            Inline::Math(math) => {
                expand_text_in_place(
                    &mut math.text,
                    transform,
                    metadata,
                    &math.source_info,
                    diagnostics,
                    lua_engine,
                    UnhandledInclude::Report,
                )
                .await;
            }
            // These inlines don't contain nested content
            Inline::Str(_)
            | Inline::Space(_)
            | Inline::SoftBreak(_)
            | Inline::LineBreak(_)
            | Inline::Shortcode(_)
            | Inline::NoteReference(_)
            | Inline::Attr(_) => {}
        }
    })
}

/// Create visible error inline: Strong("?key")
///
/// Both the inner Str and outer Strong carry the shortcode token's original
/// `source_info` (not `Generated`). The error region is treated as normal
/// editable user-source content — Plan 7's `is_atomic_kind()` does not fire on
/// Original, so the incremental writer Verbatim-copies the original token
/// bytes on round-trip. The Strong-wraps-Str overlap is structurally parallel
/// to the footnote `<sup>` case (Plan 7 §footnotes).
fn make_error_inline(key: &str, token_source_info: &SourceInfo) -> Inline {
    Inline::Strong(Strong {
        content: vec![Inline::Str(Str {
            text: format!("?{}", key),
            source_info: token_source_info.clone(),
        })],
        source_info: token_source_info.clone(),
    })
}

/// Convert an escaped shortcode to literal text.
///
/// For `{{{< meta title >}}}`, this produces `{{< meta title >}}`. The
/// resulting `Str` carries the shortcode token's original `source_info`
/// (an Original), so Plan 7's `is_atomic_kind()` does not fire — round-trip
/// through the incremental writer verbatim-copies the source bytes.
fn shortcode_to_literal(shortcode: &Shortcode) -> Inline {
    let mut text = String::from("{{< ");
    text.push_str(&shortcode.name);

    for arg in &shortcode.positional_args {
        text.push(' ');
        match arg {
            ShortcodeArg::String(s) => {
                // Quote strings that contain spaces
                if s.contains(' ') {
                    text.push('"');
                    text.push_str(s);
                    text.push('"');
                } else {
                    text.push_str(s);
                }
            }
            ShortcodeArg::Number(n) => {
                text.push_str(&n.to_string());
            }
            ShortcodeArg::Boolean(b) => {
                text.push_str(&b.to_string());
            }
            ShortcodeArg::Shortcode(sc) => {
                // Nested shortcode - just use name for now
                text.push_str("{{< ");
                text.push_str(&sc.name);
                text.push_str(" >}}");
            }
            ShortcodeArg::KeyValue(_) => {
                text.push_str("{...}");
            }
        }
    }

    for (key, value) in &shortcode.keyword_args {
        text.push(' ');
        text.push_str(key);
        text.push('=');
        match value {
            ShortcodeArg::String(s) => {
                text.push('"');
                text.push_str(s);
                text.push('"');
            }
            ShortcodeArg::Number(n) => {
                text.push_str(&n.to_string());
            }
            ShortcodeArg::Boolean(b) => {
                text.push_str(&b.to_string());
            }
            ShortcodeArg::Shortcode(sc) => {
                text.push_str("{{< ");
                text.push_str(&sc.name);
                text.push_str(" >}}");
            }
            ShortcodeArg::KeyValue(_) => {
                text.push_str("{...}");
            }
        }
    }

    text.push_str(" >}}");

    Inline::Str(Str {
        text,
        source_info: shortcode.source_info.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
    use crate::render::BinaryDependencies;
    use quarto_pandoc_types::config_value::ConfigMapEntry;
    use quarto_source_map::{FileId, Location, Range};
    use std::path::PathBuf;

    fn dummy_source_info() -> SourceInfo {
        SourceInfo::from_range(
            FileId(0),
            Range {
                start: Location {
                    offset: 0,
                    row: 0,
                    column: 0,
                },
                end: Location {
                    offset: 0,
                    row: 0,
                    column: 0,
                },
            },
        )
    }

    fn make_test_project() -> ProjectContext {
        ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![DocumentInfo::from_path("/project/doc.qmd")],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        }
    }

    fn make_shortcode(name: &str, args: Vec<&str>) -> Shortcode {
        Shortcode {
            is_escaped: false,
            name: name.to_string(),
            positional_args: args
                .into_iter()
                .map(|s| ShortcodeArg::String(s.to_string()))
                .collect(),
            keyword_args: hashlink::LinkedHashMap::new(),
            source_info: dummy_source_info(),
        }
    }

    fn make_map_entry(key: &str, value: ConfigValue) -> ConfigMapEntry {
        ConfigMapEntry {
            key: key.to_string(),
            key_source: dummy_source_info(),
            value,
        }
    }

    #[test]
    fn test_transform_name() {
        let transform = ShortcodeResolveTransform::new();
        assert_eq!(transform.name(), "shortcode-resolve");
    }

    // Note: Tests for get_nested metadata lookup are in quarto-pandoc-types
    // (ConfigValue::get_nested), so we don't duplicate them here.

    #[test]
    fn test_config_value_to_inlines_string() {
        let value = ConfigValue::new_string("Hello", dummy_source_info());
        let inlines = config_value_to_inlines(&value);
        assert_eq!(inlines.len(), 1);
        if let Inline::Str(s) = &inlines[0] {
            assert_eq!(s.text, "Hello");
        } else {
            panic!("Expected Str inline");
        }
    }

    #[test]
    fn test_config_value_to_inlines_bool() {
        let value = ConfigValue::new_bool(true, dummy_source_info());
        let inlines = config_value_to_inlines(&value);
        assert_eq!(inlines.len(), 1);
        if let Inline::Str(s) = &inlines[0] {
            assert_eq!(s.text, "true");
        } else {
            panic!("Expected Str inline");
        }
    }

    fn snapshot(pairs: &[(&str, &str)]) -> Option<Arc<EnvSnapshot>> {
        Some(Arc::new(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        ))
    }

    fn resolve_env(handler: &EnvShortcodeHandler, args: Vec<&str>) -> ShortcodeResult {
        let meta = ConfigValue::new_map(vec![], dummy_source_info());
        let shortcode = make_shortcode("env", args);
        let ctx = ShortcodeContext {
            metadata: &meta,
            source_info: &shortcode.source_info,
        };
        handler.resolve(&shortcode, &ctx, ResolutionContext::Inline)
    }

    fn expect_str(result: ShortcodeResult) -> String {
        match result {
            ShortcodeResult::Inlines(inlines) => {
                let Inline::Str(s) = &inlines[0] else {
                    panic!("expected Str");
                };
                s.text.clone()
            }
            other => panic!("Expected Inlines, got {:?}", std::mem::discriminant(&other)),
        }
    }

    #[test]
    fn test_env_shortcode_handler_set_and_fallback() {
        // The snapshot is the whole environment: a key in it wins over the
        // fallback, a key missing from it falls back (Q1 1.5), and missing
        // with no fallback is the Q-16-5 error. The real process
        // environment is never consulted when a snapshot is present.
        let handler = EnvShortcodeHandler::new(snapshot(&[("QUARTO_TEST_ENV_SC", "env-value")]));
        assert_eq!(
            expect_str(resolve_env(
                &handler,
                vec!["QUARTO_TEST_ENV_SC", "fallback"]
            )),
            "env-value"
        );
        assert_eq!(
            expect_str(resolve_env(
                &handler,
                vec!["QUARTO_TEST_ENV_SC_UNSET", "fallback"]
            )),
            "fallback"
        );
        assert_eq!(
            expect_str(resolve_env(&handler, vec!["PATH", "not-from-the-process"])),
            "not-from-the-process"
        );
        match resolve_env(&handler, vec!["QUARTO_TEST_ENV_SC_UNSET"]) {
            ShortcodeResult::Error(err) => {
                assert_eq!(err.key, "env:QUARTO_TEST_ENV_SC_UNSET");
                assert!(format!("{:?}", err.diagnostic).contains("Q-16-5"));
            }
            _ => panic!("Expected Error"),
        }
    }

    #[test]
    fn test_env_shortcode_snapshot_carries_profile_and_file_values() {
        // The layering (real env beats `_environment`, `QUARTO_PROFILE` is
        // the normalized active list) is `snapshot_environment`'s job and
        // is tested there; the handler just reads what it was given.
        let snap = Arc::new(crate::project::environment::snapshot_environment(
            [("QUARTO_PROFILE".to_string(), "stale-raw-value".to_string())]
                .into_iter()
                .collect(),
            &[(
                "QUARTO_TEST_ENVFILE_ONLY".to_string(),
                "from-file".to_string(),
            )]
            .into_iter()
            .collect(),
            Some("advanced,production"),
        ));
        let handler = EnvShortcodeHandler::new(Some(snap));
        assert_eq!(
            expect_str(resolve_env(&handler, vec!["QUARTO_PROFILE"])),
            "advanced,production"
        );
        assert_eq!(
            expect_str(resolve_env(
                &handler,
                vec!["QUARTO_TEST_ENVFILE_ONLY", "fallback"]
            )),
            "from-file"
        );
    }

    #[test]
    fn test_env_shortcode_without_snapshot_reads_the_process_environment() {
        // No `StageContext` (unit tests, custom pipelines): the real
        // environment is the only source, as before the snapshot existed.
        // SAFETY: test-local variable name; nextest runs each test in its
        // own process, so no cross-test env races.
        unsafe { std::env::set_var("QUARTO_TEST_ENV_SC_NOSNAP", "from-real-env") };
        let handler = EnvShortcodeHandler::new(None);
        assert_eq!(
            expect_str(resolve_env(
                &handler,
                vec!["QUARTO_TEST_ENV_SC_NOSNAP", "fallback"]
            )),
            "from-real-env"
        );
        assert_eq!(
            expect_str(resolve_env(
                &handler,
                vec!["QUARTO_TEST_ENV_SC_NOSNAP_UNSET", "fb"]
            )),
            "fb"
        );
    }

    #[test]
    fn test_var_shortcode_handler_lookup_and_unknown() {
        let vars = ConfigValue::new_map(
            vec![make_map_entry(
                "nested",
                ConfigValue::new_map(
                    vec![make_map_entry(
                        "key",
                        ConfigValue::new_string("nested-value", dummy_source_info()),
                    )],
                    dummy_source_info(),
                ),
            )],
            dummy_source_info(),
        );
        let handler = VarShortcodeHandler::new(Some(vars));
        let meta = ConfigValue::new_map(vec![], dummy_source_info());

        let shortcode = make_shortcode("var", vec!["nested.key"]);
        let ctx = ShortcodeContext {
            metadata: &meta,
            source_info: &shortcode.source_info,
        };
        match handler.resolve(&shortcode, &ctx, ResolutionContext::Inline) {
            ShortcodeResult::Inlines(inlines) => {
                let Inline::Str(s) = &inlines[0] else {
                    panic!("expected Str");
                };
                assert_eq!(s.text, "nested-value");
            }
            _ => panic!("Expected Inlines"),
        }

        let shortcode = make_shortcode("var", vec!["missing"]);
        let ctx = ShortcodeContext {
            metadata: &meta,
            source_info: &shortcode.source_info,
        };
        match handler.resolve(&shortcode, &ctx, ResolutionContext::Inline) {
            ShortcodeResult::Error(err) => {
                assert_eq!(err.key, "var:missing");
                assert!(format!("{:?}", err.diagnostic).contains("Q-16-5"));
            }
            _ => panic!("Expected Error"),
        }
    }

    #[test]
    fn test_meta_shortcode_handler_success() {
        let handler = MetaShortcodeHandler;
        let shortcode = make_shortcode("meta", vec!["title"]);

        let meta = ConfigValue::new_map(
            vec![make_map_entry(
                "title",
                ConfigValue::new_string("My Title", dummy_source_info()),
            )],
            dummy_source_info(),
        );

        let ctx = ShortcodeContext {
            metadata: &meta,
            source_info: &shortcode.source_info,
        };

        let result = handler.resolve(&shortcode, &ctx, ResolutionContext::Inline);
        match result {
            ShortcodeResult::Inlines(inlines) => {
                assert_eq!(inlines.len(), 1);
                if let Inline::Str(s) = &inlines[0] {
                    assert_eq!(s.text, "My Title");
                } else {
                    panic!("Expected Str inline");
                }
            }
            _ => panic!("Expected Inlines result"),
        }
    }

    #[test]
    fn test_meta_shortcode_handler_missing_key() {
        let handler = MetaShortcodeHandler;
        let shortcode = make_shortcode("meta", vec!["nonexistent"]);

        let meta = ConfigValue::new_map(
            vec![make_map_entry(
                "title",
                ConfigValue::new_string("My Title", dummy_source_info()),
            )],
            dummy_source_info(),
        );

        let ctx = ShortcodeContext {
            metadata: &meta,
            source_info: &shortcode.source_info,
        };

        let result = handler.resolve(&shortcode, &ctx, ResolutionContext::Inline);
        match result {
            ShortcodeResult::Error(err) => {
                assert_eq!(err.key, "meta:nonexistent");
            }
            _ => panic!("Expected Error result"),
        }
    }

    #[test]
    fn test_meta_shortcode_handler_missing_arg() {
        let handler = MetaShortcodeHandler;
        let shortcode = make_shortcode("meta", vec![]);

        let meta = ConfigValue::default();

        let ctx = ShortcodeContext {
            metadata: &meta,
            source_info: &shortcode.source_info,
        };

        let result = handler.resolve(&shortcode, &ctx, ResolutionContext::Inline);
        match result {
            ShortcodeResult::Error(err) => {
                assert_eq!(err.key, "meta");
            }
            _ => panic!("Expected Error result"),
        }
    }

    #[tokio::test]
    async fn test_resolve_escaped_shortcode() {
        let transform = ShortcodeResolveTransform::new();

        let shortcode = Shortcode {
            is_escaped: true,
            name: "meta".to_string(),
            positional_args: vec![ShortcodeArg::String("title".to_string())],
            keyword_args: hashlink::LinkedHashMap::new(),
            source_info: dummy_source_info(),
        };

        let ctx = ShortcodeContext {
            metadata: &ConfigValue::default(),
            source_info: &shortcode.source_info,
        };

        let result = transform
            .resolve_shortcode(
                &shortcode,
                &ctx,
                ResolutionContext::Inline,
                &mut None,
                &mut Vec::new(),
            )
            .await;
        assert!(matches!(result, ShortcodeResult::Preserve));
    }

    #[tokio::test]
    async fn test_resolve_unknown_shortcode() {
        let transform = ShortcodeResolveTransform::new();

        let shortcode = make_shortcode("unknown", vec![]);

        let ctx = ShortcodeContext {
            metadata: &ConfigValue::default(),
            source_info: &shortcode.source_info,
        };

        let result = transform
            .resolve_shortcode(
                &shortcode,
                &ctx,
                ResolutionContext::Inline,
                &mut None,
                &mut Vec::new(),
            )
            .await;
        match result {
            ShortcodeResult::Error(err) => {
                assert_eq!(err.key, "unknown");
            }
            _ => panic!("Expected Error result"),
        }
    }

    #[test]
    fn test_make_error_inline() {
        let token_si = dummy_source_info();
        let inline = make_error_inline("meta:title", &token_si);
        match inline {
            Inline::Strong(strong) => {
                assert_eq!(strong.content.len(), 1);
                // Both layers carry the token's source_info (not Default, not Generated).
                assert_eq!(&strong.source_info, &token_si);
                if let Inline::Str(s) = &strong.content[0] {
                    assert_eq!(s.text, "?meta:title");
                    assert_eq!(&s.source_info, &token_si);
                } else {
                    panic!("Expected Str inline");
                }
            }
            _ => panic!("Expected Strong inline"),
        }
    }

    #[test]
    fn test_shortcode_to_literal() {
        let shortcode = make_shortcode("meta", vec!["title"]);
        let literal = shortcode_to_literal(&shortcode);
        if let Inline::Str(s) = literal {
            assert_eq!(s.text, "{{< meta title >}}");
        } else {
            panic!("Expected Str inline");
        }
    }

    #[tokio::test]
    async fn test_full_transform() {
        let transform = ShortcodeResolveTransform::new();

        // Create AST with a shortcode
        let mut ast = Pandoc {
            meta: ConfigValue::new_map(
                vec![make_map_entry(
                    "title",
                    ConfigValue::new_string("Test Title", dummy_source_info()),
                )],
                dummy_source_info(),
            ),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![
                    Inline::Str(Str {
                        text: "Title: ".to_string(),
                        source_info: dummy_source_info(),
                    }),
                    Inline::Shortcode(Box::new(make_shortcode("meta", vec!["title"]))),
                ],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Verify shortcode was resolved
        if let Block::Paragraph(para) = &ast.blocks[0] {
            assert_eq!(para.content.len(), 2);
            if let Inline::Str(s) = &para.content[1] {
                assert_eq!(s.text, "Test Title");
            } else {
                panic!("Expected Str inline, got {:?}", para.content[1]);
            }
        } else {
            panic!("Expected Paragraph");
        }

        // Verify no warnings were emitted
        assert!(ctx.diagnostics.is_empty());
    }

    #[tokio::test]
    async fn test_full_transform_with_error() {
        let transform = ShortcodeResolveTransform::new();

        // Create AST with a shortcode referencing missing key
        let mut ast = Pandoc {
            meta: ConfigValue::new_map(
                vec![make_map_entry(
                    "title",
                    ConfigValue::new_string("Test Title", dummy_source_info()),
                )],
                dummy_source_info(),
            ),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Shortcode(Box::new(make_shortcode(
                    "meta",
                    vec!["missing"],
                )))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Verify error inline was inserted
        if let Block::Paragraph(para) = &ast.blocks[0] {
            assert_eq!(para.content.len(), 1);
            if let Inline::Strong(strong) = &para.content[0] {
                if let Inline::Str(s) = &strong.content[0] {
                    assert_eq!(s.text, "?meta:missing");
                } else {
                    panic!("Expected Str inline");
                }
            } else {
                panic!("Expected Strong inline");
            }
        } else {
            panic!("Expected Paragraph");
        }

        // Verify warning was emitted
        assert_eq!(ctx.diagnostics.len(), 1);
    }

    /// A test handler that returns Blocks when in block context.
    struct BlockTestHandler;
    impl ShortcodeHandler for BlockTestHandler {
        fn name(&self) -> &str {
            "block-test"
        }
        fn resolve(
            &self,
            _shortcode: &Shortcode,
            _ctx: &ShortcodeContext,
            resolution_ctx: ResolutionContext,
        ) -> ShortcodeResult {
            match resolution_ctx {
                ResolutionContext::Block => ShortcodeResult::Blocks(vec![Block::HorizontalRule(
                    quarto_pandoc_types::block::HorizontalRule {
                        source_info: SourceInfo::for_test(),
                    },
                )]),
                ResolutionContext::Inline | ResolutionContext::Text => {
                    ShortcodeResult::Inlines(vec![Inline::Str(Str {
                        text: "inline-fallback".to_string(),
                        source_info: SourceInfo::for_test(),
                    })])
                }
            }
        }
    }

    #[tokio::test]
    async fn test_block_shortcode_replaces_para() {
        let transform = ShortcodeResolveTransform {
            handlers: vec![Box::new(BlockTestHandler)],
            lua_shortcode_paths: Vec::new(),
            extensions: Vec::new(),
            runtime: None,
            target_format: String::new(),
            env_snapshot: None,
        };

        let mut ast = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Shortcode(Box::new(make_shortcode(
                    "block-test",
                    vec![],
                )))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // The Para should be replaced by a HorizontalRule
        assert_eq!(ast.blocks.len(), 1);
        assert!(
            matches!(&ast.blocks[0], Block::HorizontalRule(_)),
            "Expected HorizontalRule, got {:?}",
            ast.blocks[0]
        );
    }

    #[tokio::test]
    async fn test_inline_shortcode_in_para_stays_inline() {
        let transform = ShortcodeResolveTransform {
            handlers: vec![Box::new(BlockTestHandler)],
            lua_shortcode_paths: Vec::new(),
            extensions: Vec::new(),
            runtime: None,
            target_format: String::new(),
            env_snapshot: None,
        };

        // Para with text + shortcode — not a block-context shortcode
        let mut ast = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![
                    Inline::Str(Str {
                        text: "Before: ".to_string(),
                        source_info: dummy_source_info(),
                    }),
                    Inline::Shortcode(Box::new(make_shortcode("block-test", vec![]))),
                ],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Should remain a Paragraph with resolved inline content
        assert_eq!(ast.blocks.len(), 1);
        if let Block::Paragraph(para) = &ast.blocks[0] {
            assert_eq!(para.content.len(), 2);
            if let Inline::Str(s) = &para.content[1] {
                assert_eq!(s.text, "inline-fallback");
            } else {
                panic!("Expected Str inline, got {:?}", para.content[1]);
            }
        } else {
            panic!("Expected Paragraph");
        }
    }

    /// Handler that always returns Blocks regardless of context.
    struct AlwaysBlockHandler;
    impl ShortcodeHandler for AlwaysBlockHandler {
        fn name(&self) -> &str {
            "always-block"
        }
        fn resolve(
            &self,
            _shortcode: &Shortcode,
            _ctx: &ShortcodeContext,
            _resolution_ctx: ResolutionContext,
        ) -> ShortcodeResult {
            ShortcodeResult::Blocks(vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "from-block".to_string(),
                    source_info: SourceInfo::for_test(),
                })],
                source_info: SourceInfo::for_test(),
            })])
        }
    }

    #[tokio::test]
    async fn test_block_result_in_inline_context() {
        let transform = ShortcodeResolveTransform {
            handlers: vec![Box::new(AlwaysBlockHandler)],
            lua_shortcode_paths: Vec::new(),
            extensions: Vec::new(),
            runtime: None,
            target_format: String::new(),
            env_snapshot: None,
        };

        // Para with text + shortcode — inline context, handler returns Blocks
        let mut ast = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![
                    Inline::Str(Str {
                        text: "Before: ".to_string(),
                        source_info: dummy_source_info(),
                    }),
                    Inline::Shortcode(Box::new(make_shortcode("always-block", vec![]))),
                ],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Blocks should be flattened to inlines
        if let Block::Paragraph(para) = &ast.blocks[0] {
            assert_eq!(para.content.len(), 2);
            if let Inline::Str(s) = &para.content[1] {
                assert_eq!(s.text, "from-block");
            } else {
                panic!("Expected Str inline, got {:?}", para.content[1]);
            }
        } else {
            panic!("Expected Paragraph");
        }
    }

    #[tokio::test]
    async fn test_escaped_shortcode_block_context() {
        let transform = ShortcodeResolveTransform {
            handlers: vec![Box::new(MetaShortcodeHandler)],
            lua_shortcode_paths: Vec::new(),
            extensions: Vec::new(),
            runtime: None,
            target_format: String::new(),
            env_snapshot: None,
        };

        // Escaped shortcode alone in Para — should preserve as literal
        let mut ast = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Shortcode(Box::new(Shortcode {
                    is_escaped: true,
                    name: "meta".to_string(),
                    positional_args: vec![ShortcodeArg::String("title".to_string())],
                    keyword_args: hashlink::LinkedHashMap::new(),
                    source_info: dummy_source_info(),
                }))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Should be converted to literal text in the Para
        if let Block::Paragraph(para) = &ast.blocks[0] {
            assert_eq!(para.content.len(), 1);
            if let Inline::Str(s) = &para.content[0] {
                assert_eq!(s.text, "{{< meta title >}}");
            } else {
                panic!("Expected Str inline, got {:?}", para.content[0]);
            }
        } else {
            panic!("Expected Paragraph");
        }
    }

    // === Lua integration tests (3.4.6) ===
    // These tests require the native Lua runtime
    #[cfg(not(target_arch = "wasm32"))]
    /// Tests for the metadata walk and the text-level include-slot
    /// expansion (bd-shortcodes-in-metadata-bp06aub8).
    mod meta_and_include_walks {
        use super::*;
        use crate::format::Format;
        use crate::render::BinaryDependencies;
        use quarto_pandoc_types::ConfigValue;

        fn entry(key: &str, value: ConfigValue) -> ConfigMapEntry {
            ConfigMapEntry {
                key: key.to_string(),
                key_source: dummy_source_info(),
                value,
            }
        }

        fn s(text: &str) -> ConfigValue {
            ConfigValue::new_string(text.to_string(), dummy_source_info())
        }

        /// meta = { version: "9.9.9", subtitle: PandocInlines[Str "Sub ", Shortcode(meta <key>)] }
        fn meta_with_subtitle_shortcode(key: &str) -> ConfigValue {
            let subtitle = ConfigValue {
                value: ConfigValueKind::PandocInlines(vec![
                    Inline::Str(Str {
                        text: "Sub ".to_string(),
                        source_info: dummy_source_info(),
                    }),
                    Inline::Shortcode(Box::new(make_shortcode("meta", vec![key]))),
                ]),
                source_info: dummy_source_info(),
                merge_op: Default::default(),
            };
            ConfigValue::new_map(
                vec![entry("version", s("9.9.9")), entry("subtitle", subtitle)],
                dummy_source_info(),
            )
        }

        async fn run_transform(ast: &mut Pandoc) -> Vec<DiagnosticMessage> {
            let transform = ShortcodeResolveTransform::new();
            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
            transform.transform(ast, &mut ctx).await.unwrap();
            ctx.diagnostics.clone()
        }

        fn subtitle_text(meta: &ConfigValue) -> String {
            let ConfigValueKind::PandocInlines(inlines) =
                &meta.get("subtitle").expect("subtitle").value
            else {
                panic!("subtitle should stay PandocInlines");
            };
            crate::transforms::metadata_normalize::inlines_to_plain_text(inlines)
        }

        #[tokio::test]
        async fn meta_walk_resolves_shortcode_in_metadata_value() {
            let mut ast = Pandoc {
                meta: meta_with_subtitle_shortcode("version"),
                blocks: vec![],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(subtitle_text(&ast.meta), "Sub 9.9.9");
            assert!(diags.is_empty(), "unexpected diagnostics: {:?}", diags);
        }

        #[tokio::test]
        async fn meta_walk_unresolved_marks_and_warns_q16_5() {
            let mut ast = Pandoc {
                meta: meta_with_subtitle_shortcode("nope"),
                blocks: vec![],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(subtitle_text(&ast.meta), "Sub ?meta:nope");
            assert!(
                diags.iter().any(|d| format!("{:?}", d).contains("Q-16-5")),
                "expected a Q-16-5 diagnostic; got: {:?}",
                diags
            );
        }

        fn meta_with_include_slot(text: &str) -> ConfigValue {
            let includes = ConfigValue::new_map(
                vec![entry(
                    "includes",
                    ConfigValue::new_map(
                        vec![entry(
                            "before-body",
                            ConfigValue::new_array(vec![s(text)], dummy_source_info()),
                        )],
                        dummy_source_info(),
                    ),
                )],
                dummy_source_info(),
            );
            ConfigValue::new_map(
                vec![entry("version", s("9.9.9")), entry("rendered", includes)],
                dummy_source_info(),
            )
        }

        fn include_slot_text(meta: &ConfigValue) -> String {
            let slot = meta
                .get_path(&["rendered", "includes", "before-body"])
                .expect("slot");
            let ConfigValueKind::Array(items) = &slot.value else {
                panic!("slot should be an array");
            };
            items[0].as_plain_text().expect("string item")
        }

        #[tokio::test]
        async fn include_slot_expands_shortcode_textually() {
            let mut ast = Pandoc {
                meta: meta_with_include_slot("<div>V {{< meta version >}}</div>"),
                blocks: vec![],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(include_slot_text(&ast.meta), "<div>V 9.9.9</div>");
            assert!(diags.is_empty(), "unexpected diagnostics: {:?}", diags);
        }

        #[tokio::test]
        async fn include_slot_unresolved_marks_and_warns_q16_5() {
            let mut ast = Pandoc {
                meta: meta_with_include_slot("<div>{{< meta nope >}}</div>"),
                blocks: vec![],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(include_slot_text(&ast.meta), "<div>?meta:nope</div>");
            assert!(
                diags.iter().any(|d| format!("{:?}", d).contains("Q-16-5")),
                "expected a Q-16-5 diagnostic; got: {:?}",
                diags
            );
        }

        #[tokio::test]
        async fn include_slot_escaped_shortcode_unescapes_once() {
            let mut ast = Pandoc {
                meta: meta_with_include_slot("<div>{{{< meta version >}}}</div>"),
                blocks: vec![],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(
                include_slot_text(&ast.meta),
                "<div>{{< meta version >}}</div>"
            );
            assert!(diags.is_empty(), "unexpected diagnostics: {:?}", diags);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Tests for text-level substitution in code/attr contexts
    /// (bd-fz6gwfq0): the opt-outs and unresolved policy that the
    /// integration tests (`shortcode_text_contexts.rs`) can't observe
    /// directly.
    mod text_context_walks {
        use super::*;
        use crate::format::Format;
        use crate::render::BinaryDependencies;
        use quarto_pandoc_types::attr::AttrSourceInfo;
        use quarto_pandoc_types::block::CodeBlock;
        use quarto_pandoc_types::config_value::ConfigMapEntry;

        fn meta_with_version() -> ConfigValue {
            ConfigValue::new_map(
                vec![ConfigMapEntry {
                    key: "version".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("9.9.9".to_string(), dummy_source_info()),
                }],
                dummy_source_info(),
            )
        }

        fn code_block(classes: Vec<&str>, attributes: Vec<(&str, &str)>, text: &str) -> Block {
            let mut kvs = hashlink::LinkedHashMap::new();
            for (k, v) in attributes {
                kvs.insert(k.to_string(), v.to_string());
            }
            Block::CodeBlock(Box::new(CodeBlock {
                attr: (
                    String::new(),
                    classes.into_iter().map(String::from).collect(),
                    kvs,
                )
                    .into(),
                text: text.to_string(),
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            }))
        }

        fn code_text(block: &Block) -> &str {
            match block {
                Block::CodeBlock(cb) => &cb.text,
                other => panic!("expected CodeBlock, got {:?}", other),
            }
        }

        async fn run_transform(ast: &mut Pandoc) -> Vec<DiagnosticMessage> {
            let transform = ShortcodeResolveTransform::new();
            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
            transform.transform(ast, &mut ctx).await.unwrap();
            ctx.diagnostics.clone()
        }

        /// Engine-produced cell code (`.cell-code`) must print as-is —
        /// the engine already processed the text (Q1 parity).
        #[tokio::test]
        async fn cell_code_class_skips_expansion() {
            let mut ast = Pandoc {
                meta: meta_with_version(),
                blocks: vec![code_block(
                    vec!["python", "cell-code"],
                    vec![],
                    "print('{{< meta version >}}')",
                )],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(code_text(&ast.blocks[0]), "print('{{< meta version >}}')");
            assert!(diags.is_empty(), "unexpected diagnostics: {:?}", diags);
        }

        /// `shortcodes="false"` opts a block out without diagnostics.
        #[tokio::test]
        async fn shortcodes_false_attribute_skips_expansion() {
            let mut ast = Pandoc {
                meta: meta_with_version(),
                blocks: vec![code_block(
                    vec!["markdown"],
                    vec![("shortcodes", "false")],
                    "v: {{< meta version >}}",
                )],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(code_text(&ast.blocks[0]), "v: {{< meta version >}}");
            assert!(diags.is_empty(), "unexpected diagnostics: {:?}", diags);
        }

        /// Unresolved shortcodes in code text leave the `?key` marker
        /// AND warn with Q-16-5 (q2 policy — louder than Q1's silent
        /// leave-literal, since q2 has source mapping).
        #[tokio::test]
        async fn code_block_unresolved_marks_and_warns_q16_5() {
            let mut ast = Pandoc {
                meta: meta_with_version(),
                blocks: vec![code_block(vec![], vec![], "v: {{< meta nope >}}")],
            };
            let diags = run_transform(&mut ast).await;
            assert_eq!(code_text(&ast.blocks[0]), "v: ?meta:nope");
            assert!(
                diags.iter().any(|d| format!("{:?}", d).contains("Q-16-5")),
                "expected a Q-16-5 diagnostic; got: {:?}",
                diags
            );
        }

        /// Attribute expansion touches values only — never id or
        /// classes (Q1's `attr_handler` walks `el.attributes` alone).
        #[tokio::test]
        async fn attr_expansion_leaves_id_and_classes_alone() {
            let mut kvs = hashlink::LinkedHashMap::new();
            kvs.insert(
                "data-version".to_string(),
                "{{< meta version >}}".to_string(),
            );
            let mut ast = Pandoc {
                meta: meta_with_version(),
                blocks: vec![Block::Div(Box::new(Div {
                    attr: (
                        "{{< meta version >}}".to_string(),
                        vec!["{{< meta version >}}".to_string()],
                        kvs,
                    )
                        .into(),
                    content: vec![],
                    source_info: dummy_source_info(),
                    attr_source: AttrSourceInfo::empty(),
                }))],
            };
            let diags = run_transform(&mut ast).await;
            let Block::Div(div) = &ast.blocks[0] else {
                panic!("expected Div");
            };
            assert_eq!(div.attr.0, "{{< meta version >}}", "id must not expand");
            assert_eq!(
                div.attr.1[0], "{{< meta version >}}",
                "classes must not expand"
            );
            assert_eq!(
                div.attr.2.get("data-version").map(String::as_str),
                Some("9.9.9"),
                "attribute value must expand"
            );
            assert!(diags.is_empty(), "unexpected diagnostics: {:?}", diags);
        }
    }

    mod lua_integration {
        use super::*;
        use crate::extension::types::{Contributes, Extension, ExtensionId};
        use std::io::Write;
        use tempfile::TempDir;

        fn make_runtime() -> Arc<dyn quarto_system_runtime::SystemRuntime> {
            Arc::new(quarto_system_runtime::NativeRuntime::new())
        }

        fn write_lua_script(dir: &std::path::Path, name: &str, content: &str) -> PathBuf {
            let path = dir.join(name);
            let mut f = std::fs::File::create(&path).unwrap();
            f.write_all(content.as_bytes()).unwrap();
            path
        }

        fn make_extension(name: &str, shortcode_paths: Vec<PathBuf>) -> Extension {
            Extension {
                id: ExtensionId::new(name),
                title: Some(name.to_string()),
                author: None,
                version: None,
                quarto_required: None,
                path: PathBuf::from("/extensions").join(name),
                contributes: Contributes {
                    shortcodes: shortcode_paths,
                    ..Default::default()
                },
            }
        }

        /// A Lua-provided shortcode resolves inside an include slot via
        /// the transform's existing (conditionally-created) engine —
        /// the include text-level pass dispatches through the same
        /// registry as body content.
        #[tokio::test]
        async fn test_lua_shortcode_in_include_slot() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "hello.lua",
                r#"return { hello = function(args) return "Hello from Lua" end }"#,
            );

            let runtime = make_runtime();
            let transform = ShortcodeResolveTransform::with_lua_support(
                vec![script_path],
                Vec::new(),
                runtime,
                "html".to_string(),
                None,
                None,
            );

            let entry = |key: &str, value: ConfigValue| ConfigMapEntry {
                key: key.to_string(),
                key_source: dummy_source_info(),
                value,
            };
            let s = |text: &str| ConfigValue::new_string(text.to_string(), dummy_source_info());
            let meta = ConfigValue::new_map(
                vec![entry(
                    "rendered",
                    ConfigValue::new_map(
                        vec![entry(
                            "includes",
                            ConfigValue::new_map(
                                vec![entry(
                                    "header",
                                    ConfigValue::new_array(
                                        vec![s("<div>{{< hello >}}</div>")],
                                        dummy_source_info(),
                                    ),
                                )],
                                dummy_source_info(),
                            ),
                        )],
                        dummy_source_info(),
                    ),
                )],
                dummy_source_info(),
            );
            let mut ast = Pandoc {
                meta,
                blocks: vec![],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
            transform.transform(&mut ast, &mut ctx).await.unwrap();

            let slot = ast
                .meta
                .get_path(&["rendered", "includes", "header"])
                .expect("slot");
            let ConfigValueKind::Array(items) = &slot.value else {
                panic!("slot should be an array");
            };
            assert_eq!(
                items[0].as_plain_text().as_deref(),
                Some("<div>Hello from Lua</div>")
            );
            assert!(
                ctx.diagnostics.is_empty(),
                "unexpected diagnostics: {:?}",
                ctx.diagnostics
            );
        }

        #[tokio::test]
        async fn test_lua_shortcode_from_metadata_paths() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "hello.lua",
                r#"return { hello = function(args) return "Hello from Lua" end }"#,
            );

            let runtime = make_runtime();
            let transform = ShortcodeResolveTransform::with_lua_support(
                vec![script_path],
                Vec::new(),
                runtime,
                "html".to_string(),
                None,
                None,
            );

            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode("hello", vec![])))],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            if let Block::Paragraph(para) = &ast.blocks[0] {
                if let Inline::Str(s) = &para.content[0] {
                    assert_eq!(s.text, "Hello from Lua");
                } else {
                    panic!("Expected Str inline, got {:?}", para.content[0]);
                }
            } else {
                panic!("Expected Paragraph");
            }
            assert!(ctx.diagnostics.is_empty());
        }

        /// GH #884: a handler that returns `pandoc.read` output hands the
        /// text the call parsed to `ctx.read_sources`, for
        /// `AstTransformsStage` to register. The re-stamp that roots the
        /// returned nodes at the shortcode invocation leaves nested spans
        /// alone (here a class's span); those are rooted in that text.
        #[tokio::test]
        async fn lua_shortcode_pandoc_read_hands_its_text_to_the_context() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "read.lua",
                "return { read = function(args)\n  \
                 return pandoc.read('`x`{.c}', 'markdown').blocks[1].content\n\
                 end }",
            );

            let transform = ShortcodeResolveTransform::with_lua_support(
                vec![script_path],
                Vec::new(),
                make_runtime(),
                "html".to_string(),
                None,
                None,
            );
            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode("read", vec![])))],
                    source_info: dummy_source_info(),
                })],
            };
            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            assert_eq!(ctx.read_sources.len(), 1, "{:?}", ctx.read_sources);
            let source = &ctx.read_sources[0];
            assert_eq!(source.content, "`x`{.c}\n");
            assert!(
                source.label.ends_with("read.lua[pandoc.read, line 2]"),
                "label: {}",
                source.label
            );

            let Block::Paragraph(para) = &ast.blocks[0] else {
                panic!("Expected Paragraph");
            };
            let Inline::Code(code) = &para.content[0] else {
                panic!("Expected Code, got {:?}", para.content[0]);
            };
            let class_span = code.attr_source.classes[0]
                .as_ref()
                .expect("the class carries a span");
            assert_eq!(class_span.root_file_id(), Some(source.file_id));
        }

        /// A block-context shortcode returning an empty `Blocks({})` removes
        /// its paragraph (as Quarto 1 does) and does not skip the next block
        /// (GH #1453).
        #[tokio::test]
        async fn test_lua_empty_blocks_removes_paragraph() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "empty.lua",
                r#"return { empty = function() return pandoc.Blocks({}) end }"#,
            );
            let transform = ShortcodeResolveTransform::with_lua_support(
                vec![script_path],
                Vec::new(),
                make_runtime(),
                "html".to_string(),
                None,
                None,
            );
            let para = |inline: Inline| {
                Block::Paragraph(Paragraph {
                    content: vec![inline],
                    source_info: dummy_source_info(),
                })
            };
            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![
                    para(Inline::Shortcode(Box::new(make_shortcode("empty", vec![])))),
                    para(Inline::Shortcode(Box::new(make_shortcode("empty", vec![])))),
                    para(Inline::Str(Str {
                        text: "After".to_string(),
                        source_info: dummy_source_info(),
                    })),
                ],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
            transform.transform(&mut ast, &mut ctx).await.unwrap();

            assert_eq!(ast.blocks.len(), 1, "got {:?}", ast.blocks);
            let Block::Paragraph(p) = &ast.blocks[0] else {
                panic!("expected Paragraph");
            };
            assert!(matches!(&p.content[0], Inline::Str(s) if s.text == "After"));
            assert!(ctx.diagnostics.is_empty());
        }

        #[tokio::test]
        async fn test_lua_shortcode_by_extension_name() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "greet.lua",
                r#"return { greet = function(args) return "Extension greeting" end }"#,
            );

            let ext = make_extension("greet", vec![script_path]);
            let runtime = make_runtime();

            // No metadata paths — extension discovered by name
            let transform = ShortcodeResolveTransform::with_lua_support(
                Vec::new(),
                vec![ext],
                runtime,
                "html".to_string(),
                None,
                None,
            );

            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode("greet", vec![])))],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            if let Block::Paragraph(para) = &ast.blocks[0] {
                if let Inline::Str(s) = &para.content[0] {
                    assert_eq!(s.text, "Extension greeting");
                } else {
                    panic!("Expected Str inline, got {:?}", para.content[0]);
                }
            } else {
                panic!("Expected Paragraph");
            }
            assert!(ctx.diagnostics.is_empty());
        }

        /// bd-28bvg9ab: a handler's `quarto.log.warning` / `quarto.warn`
        /// becomes a warning located at the shortcode invocation (the Lua
        /// line it came from is kept as a note), one per call.
        #[tokio::test]
        async fn lua_shortcode_warnings_are_located_at_the_invocation() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "kbdish.lua",
                "return { kbdish = function(args)\n  quarto.log.warning(\"unknown os name\")\n  quarto.warn(\"also warned\")\n  return \"k\"\nend }\n",
            );

            let transform = ShortcodeResolveTransform::with_lua_support(
                Vec::new(),
                vec![make_extension("kbdish", vec![script_path])],
                make_runtime(),
                "html".to_string(),
                None,
                None,
            );

            let first_si = SourceInfo::original(FileId(0), 10, 25);
            let second_si = SourceInfo::original(FileId(0), 40, 55);
            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![
                        Inline::Shortcode(Box::new(make_shortcode_with_si(
                            "kbdish",
                            vec![],
                            first_si.clone(),
                        ))),
                        Inline::Shortcode(Box::new(make_shortcode_with_si(
                            "kbdish",
                            vec![],
                            second_si.clone(),
                        ))),
                    ],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            let got: Vec<(&str, Option<&SourceInfo>)> = ctx
                .diagnostics
                .iter()
                .map(|d| (d.title.as_str(), d.location.as_ref()))
                .collect();
            assert_eq!(
                got,
                vec![
                    ("unknown os name", Some(&first_si)),
                    ("also warned", Some(&first_si)),
                    ("unknown os name", Some(&second_si)),
                    ("also warned", Some(&second_si)),
                ]
            );
            for d in &ctx.diagnostics {
                assert_eq!(d.kind, quarto_error_reporting::DiagnosticKind::Warning);
                let note = d.details.last().expect("a note naming the Lua line");
                let text = format!("{:?}", note.content);
                assert!(text.contains("`kbdish` shortcode handler"), "{text}");
                assert!(text.contains("kbdish.lua:"), "{text}");
            }
        }

        #[tokio::test]
        async fn test_rust_handler_overrides_lua() {
            let tmp = TempDir::new().unwrap();
            // Lua script defines a "meta" handler that should be ignored
            let script_path = write_lua_script(
                tmp.path(),
                "meta.lua",
                r#"return { meta = function(args) return "FROM LUA" end }"#,
            );

            let runtime = make_runtime();
            let transform = ShortcodeResolveTransform::with_lua_support(
                vec![script_path],
                Vec::new(),
                runtime,
                "html".to_string(),
                None,
                None,
            );

            let meta = ConfigValue::new_map(
                vec![make_map_entry(
                    "title",
                    ConfigValue::new_string("Rust Title", dummy_source_info()),
                )],
                dummy_source_info(),
            );

            let mut ast = Pandoc {
                meta,
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode(
                        "meta",
                        vec!["title"],
                    )))],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            // Built-in Rust handler should win over Lua
            if let Block::Paragraph(para) = &ast.blocks[0] {
                if let Inline::Str(s) = &para.content[0] {
                    assert_eq!(s.text, "Rust Title");
                } else {
                    panic!("Expected Str inline, got {:?}", para.content[0]);
                }
            } else {
                panic!("Expected Paragraph");
            }
        }

        #[tokio::test]
        async fn test_unknown_shortcode_error() {
            let runtime = make_runtime();
            let transform = ShortcodeResolveTransform::with_lua_support(
                Vec::new(),
                Vec::new(),
                runtime,
                "html".to_string(),
                None,
                None,
            );

            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode(
                        "nonexistent",
                        vec![],
                    )))],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            // Should produce error inline
            if let Block::Paragraph(para) = &ast.blocks[0] {
                if let Inline::Strong(strong) = &para.content[0] {
                    if let Inline::Str(s) = &strong.content[0] {
                        assert_eq!(s.text, "?nonexistent");
                    } else {
                        panic!("Expected Str in Strong");
                    }
                } else {
                    panic!("Expected Strong inline, got {:?}", para.content[0]);
                }
            } else {
                panic!("Expected Paragraph");
            }
            assert_eq!(ctx.diagnostics.len(), 1);
        }

        #[tokio::test]
        async fn test_extension_shortcode_block_context() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "break.lua",
                r#"return { ["break"] = function(args) return pandoc.HorizontalRule() end }"#,
            );

            let ext = make_extension("break", vec![script_path]);
            let runtime = make_runtime();

            let transform = ShortcodeResolveTransform::with_lua_support(
                Vec::new(),
                vec![ext],
                runtime,
                "html".to_string(),
                None,
                None,
            );

            // Shortcode alone in Para → block context
            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode("break", vec![])))],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            // Para should be replaced by HorizontalRule
            assert_eq!(ast.blocks.len(), 1);
            assert!(
                matches!(&ast.blocks[0], Block::HorizontalRule(_)),
                "Expected HorizontalRule, got {:?}",
                ast.blocks[0]
            );
            assert!(ctx.diagnostics.is_empty());
        }

        #[tokio::test]
        async fn test_full_transform_block_shortcode_rawblock() {
            let tmp = TempDir::new().unwrap();
            let script_path = write_lua_script(
                tmp.path(),
                "pagebreak.lua",
                r#"return { pagebreak = function(args) return pandoc.RawBlock("html", "<hr class=\"page-break\">") end }"#,
            );

            let runtime = make_runtime();
            let transform = ShortcodeResolveTransform::with_lua_support(
                vec![script_path],
                Vec::new(),
                runtime,
                "html".to_string(),
                None,
                None,
            );

            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode(
                        "pagebreak",
                        vec![],
                    )))],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

            transform.transform(&mut ast, &mut ctx).await.unwrap();

            // Para should be replaced by RawBlock
            assert_eq!(ast.blocks.len(), 1);
            match &ast.blocks[0] {
                Block::RawBlock(rb) => {
                    assert_eq!(rb.format, "html");
                    assert!(rb.text.contains("page-break"));
                }
                other => panic!("Expected RawBlock, got {:?}", other),
            }
            assert!(ctx.diagnostics.is_empty());
        }

        /// Plan 6 §"Lua-shortcode enrichment": when a Lua handler returns a
        /// *typed* Inline (e.g. `pandoc.Str(...)`), the filter_source_info
        /// auto-attach gives it `Generated { by: filter, data: { filter_path,
        /// line } }`. The resolver's post-walk should then promote this to
        /// `Generated { by: shortcode, data: { name, lua_path, lua_line },
        /// from: [Invocation] }` — kind promoted, fields renamed, anchor
        /// appended.
        #[tokio::test]
        async fn lua_shortcode_typed_return_enriched_to_shortcode_kind() {
            let tmp = TempDir::new().unwrap();
            // Note: pandoc.Str(...) returns a typed Lua userdata that the
            // Lua engine's filter_source_info auto-attach picks up.
            let script_path = write_lua_script(
                tmp.path(),
                "typed.lua",
                r#"return { typed = function(args) return pandoc.Str("Hello typed") end }"#,
            );

            let runtime = make_runtime();
            let transform = ShortcodeResolveTransform::with_lua_support(
                vec![script_path.clone()],
                Vec::new(),
                runtime,
                "html".to_string(),
                None,
                None,
            );

            let tok = token_si();
            let mut ast = Pandoc {
                meta: ConfigValue::default(),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![Inline::Shortcode(Box::new(make_shortcode_with_si(
                        "typed",
                        vec![],
                        tok.clone(),
                    )))],
                    source_info: dummy_source_info(),
                })],
            };

            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
            transform.transform(&mut ast, &mut ctx).await.unwrap();

            let Block::Paragraph(para) = &ast.blocks[0] else {
                panic!("Expected Paragraph");
            };
            let Inline::Str(s) = &para.content[0] else {
                panic!("Expected resolved Str, got {:?}", &para.content[0]);
            };
            assert_eq!(s.text, "Hello typed");
            match &s.source_info {
                SourceInfo::Generated(g) => {
                    let quarto_source_map::Generated { by, from } = &**g;
                    // Kind promoted to "shortcode", NOT "filter".
                    assert_eq!(
                        by.kind, "shortcode",
                        "kind should be promoted from filter to shortcode"
                    );
                    // Name is the shortcode name.
                    assert_eq!(by.data.get("name").and_then(|v| v.as_str()), Some("typed"));
                    // filter_path → lua_path
                    let lua_path = by
                        .data
                        .get("lua_path")
                        .and_then(|v| v.as_str())
                        .expect("lua_path should be preserved from filter_path");
                    assert!(
                        lua_path.contains("typed.lua"),
                        "lua_path {:?} should reference the script",
                        lua_path
                    );
                    // line → lua_line
                    let lua_line = by
                        .data
                        .get("lua_line")
                        .and_then(|v| v.as_u64())
                        .expect("lua_line should be preserved from line");
                    assert!(lua_line >= 1, "lua_line should be positive");
                    // Invocation anchor points at the token.
                    assert_eq!(from.len(), 1);
                    assert_eq!(from[0].role, quarto_source_map::AnchorRole::Invocation);
                    assert_eq!(&*from[0].source_info, &tok);
                }
                other => panic!("Expected Generated, got {:?}", other),
            }
        }
    }

    // === Plan 6: shortcode-resolution provenance shape tests ===

    /// A test handler that returns a Strong wrapping a Str — exercises
    /// the multi-inline / nested-container stamping path.
    struct MultiInlineTestHandler;
    impl ShortcodeHandler for MultiInlineTestHandler {
        fn name(&self) -> &str {
            "multi"
        }
        fn resolve(
            &self,
            _shortcode: &Shortcode,
            _ctx: &ShortcodeContext,
            _resolution_ctx: ResolutionContext,
        ) -> ShortcodeResult {
            ShortcodeResult::Inlines(vec![
                Inline::Strong(Strong {
                    content: vec![Inline::Str(Str {
                        text: "Bold".into(),
                        source_info: SourceInfo::for_test(),
                    })],
                    source_info: SourceInfo::for_test(),
                }),
                Inline::Space(quarto_pandoc_types::inline::Space {
                    source_info: SourceInfo::for_test(),
                }),
                Inline::Str(Str {
                    text: "Title".into(),
                    source_info: SourceInfo::for_test(),
                }),
            ])
        }
    }

    /// Distinct token source_info so we can check Invocation anchors
    /// point at the *shortcode token*, not at the default.
    fn token_si() -> SourceInfo {
        SourceInfo::original(FileId(0), 100, 130)
    }

    fn make_shortcode_with_si(name: &str, args: Vec<&str>, si: SourceInfo) -> Shortcode {
        Shortcode {
            is_escaped: false,
            name: name.to_string(),
            positional_args: args
                .into_iter()
                .map(|s| ShortcodeArg::String(s.to_string()))
                .collect(),
            keyword_args: hashlink::LinkedHashMap::new(),
            source_info: si,
        }
    }

    fn make_escaped_shortcode_with_si(name: &str, si: SourceInfo) -> Shortcode {
        Shortcode {
            is_escaped: true,
            name: name.to_string(),
            positional_args: vec![],
            keyword_args: hashlink::LinkedHashMap::new(),
            source_info: si,
        }
    }

    /// Resolved Str from a meta shortcode carries
    /// Generated { by: shortcode("meta"), from: [Invocation -> token_si] }.
    #[tokio::test]
    async fn shortcode_resolution_has_generated_with_invocation_anchor() {
        let transform = ShortcodeResolveTransform::new();
        let tok = token_si();
        let mut ast = Pandoc {
            meta: ConfigValue::new_map(
                vec![make_map_entry(
                    "title",
                    ConfigValue::new_string("Test Title", dummy_source_info()),
                )],
                dummy_source_info(),
            ),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Shortcode(Box::new(make_shortcode_with_si(
                    "meta",
                    vec!["title"],
                    tok.clone(),
                )))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        let Block::Paragraph(para) = &ast.blocks[0] else {
            panic!("Expected Paragraph");
        };
        let Inline::Str(s) = &para.content[0] else {
            panic!("Expected resolved Str");
        };
        assert_eq!(s.text, "Test Title");
        match &s.source_info {
            SourceInfo::Generated(g) => {
                let quarto_source_map::Generated { by, from } = &**g;
                assert_eq!(by.kind, "shortcode");
                assert_eq!(by.data.get("name").and_then(|v| v.as_str()), Some("meta"));
                assert_eq!(from.len(), 1);
                assert_eq!(from[0].role, quarto_source_map::AnchorRole::Invocation);
                assert_eq!(&*from[0].source_info, &tok);
            }
            other => panic!("Expected Generated, got {:?}", other),
        }
    }

    /// Multi-inline resolution (Strong[Str], Space, Str) — every node gets
    /// stamped with the same Invocation anchor source_info.
    #[tokio::test]
    async fn multi_inline_shortcode_resolution_shares_invocation_source() {
        let mut transform = ShortcodeResolveTransform::new();
        transform.handlers.push(Box::new(MultiInlineTestHandler));
        let tok = token_si();
        let mut ast = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Shortcode(Box::new(make_shortcode_with_si(
                    "multi",
                    vec![],
                    tok.clone(),
                )))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        let Block::Paragraph(para) = &ast.blocks[0] else {
            panic!("Expected Paragraph");
        };
        assert_eq!(para.content.len(), 3);

        // Helper: extract the Invocation source_info from an inline.
        fn invocation_si(inline: &Inline) -> &SourceInfo {
            match inline.source_info() {
                SourceInfo::Generated(g) => {
                    let quarto_source_map::Generated { by, from } = &**g;
                    assert_eq!(by.kind, "shortcode", "Got by.kind = {:?}", by.kind);
                    assert_eq!(from.len(), 1);
                    assert_eq!(from[0].role, quarto_source_map::AnchorRole::Invocation);
                    &from[0].source_info
                }
                other => panic!("Expected Generated, got {:?}", other),
            }
        }

        let strong_si = invocation_si(&para.content[0]);
        let space_si = invocation_si(&para.content[1]);
        let str_si = invocation_si(&para.content[2]);
        assert_eq!(strong_si, &tok);
        assert_eq!(space_si, &tok);
        assert_eq!(str_si, &tok);
        // The Strong's inner Str must also be stamped.
        let Inline::Strong(strong) = &para.content[0] else {
            panic!("Expected Strong");
        };
        let inner_si = invocation_si(&strong.content[0]);
        assert_eq!(inner_si, &tok);
    }

    /// Escaped shortcode resolves to a literal Str whose source_info is
    /// the token's Original (NOT Generated) — Plan 7's is_atomic_kind()
    /// does not fire on round-trip.
    #[tokio::test]
    async fn escaped_shortcode_keeps_original_source_info() {
        let transform = ShortcodeResolveTransform::new();
        let tok = token_si();
        let mut ast = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Shortcode(Box::new(make_escaped_shortcode_with_si(
                    "meta",
                    tok.clone(),
                )))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        let Block::Paragraph(para) = &ast.blocks[0] else {
            panic!("Expected Paragraph");
        };
        let Inline::Str(s) = &para.content[0] else {
            panic!("Expected literal Str");
        };
        // Source_info is Original (the token's bytes), not Generated.
        match &s.source_info {
            SourceInfo::Original { .. } => {}
            other => panic!("Expected Original, got {:?}", other),
        }
        assert_eq!(&s.source_info, &tok);
    }

    /// Unknown shortcode resolves to Strong[Str("?name")] with both
    /// layers carrying the token's Original source_info (NOT Generated,
    /// NOT Default).
    #[tokio::test]
    async fn unknown_shortcode_error_uses_token_source_info() {
        let transform = ShortcodeResolveTransform::new();
        let tok = token_si();
        let mut ast = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Shortcode(Box::new(make_shortcode_with_si(
                    "bogus",
                    vec![],
                    tok.clone(),
                )))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        let Block::Paragraph(para) = &ast.blocks[0] else {
            panic!("Expected Paragraph");
        };
        let Inline::Strong(strong) = &para.content[0] else {
            panic!("Expected Strong");
        };
        assert!(matches!(strong.source_info, SourceInfo::Original { .. }));
        assert_eq!(&strong.source_info, &tok);
        let Inline::Str(inner) = &strong.content[0] else {
            panic!("Expected inner Str");
        };
        assert!(matches!(inner.source_info, SourceInfo::Original { .. }));
        assert_eq!(&inner.source_info, &tok);
        assert_eq!(inner.text, "?bogus");
    }

    /// Plan 6 source_info-determinism: running the transform twice on
    /// the same input produces structurally-identical ASTs (every
    /// Generated.by, every Generated.from[], and every Original
    /// SourceInfo is ==-equal across runs).
    #[tokio::test]
    async fn shortcode_resolution_is_deterministic() {
        async fn run_once() -> Pandoc {
            let mut transform = ShortcodeResolveTransform::new();
            transform.handlers.push(Box::new(MultiInlineTestHandler));
            let tok = token_si();
            let mut ast = Pandoc {
                meta: ConfigValue::new_map(
                    vec![make_map_entry(
                        "title",
                        ConfigValue::new_string("Title", dummy_source_info()),
                    )],
                    dummy_source_info(),
                ),
                blocks: vec![Block::Paragraph(Paragraph {
                    content: vec![
                        Inline::Shortcode(Box::new(make_shortcode_with_si(
                            "meta",
                            vec!["title"],
                            tok.clone(),
                        ))),
                        Inline::Shortcode(Box::new(make_shortcode_with_si("multi", vec![], tok))),
                    ],
                    source_info: dummy_source_info(),
                })],
            };
            let project = make_test_project();
            let doc = DocumentInfo::from_path("/project/doc.qmd");
            let format = Format::html();
            let binaries = BinaryDependencies::new();
            let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
            transform.transform(&mut ast, &mut ctx).await.unwrap();
            ast
        }

        let a = run_once().await;
        let b = run_once().await;
        // Pandoc, Block, Inline, and SourceInfo all derive PartialEq —
        // == compares structurally, including every Generated.by /
        // Generated.from[] and every Original byte range.
        assert_eq!(a, b, "Plan-6 stamper must be deterministic across runs");
    }

    /// Audit-completion test: after Plan 6's stamping pass, the AST
    /// should contain no `Generated { by: shortcode, from: [] }` nodes
    /// (the required-anchor invariant: every shortcode-resolved node
    /// carries an Invocation anchor).
    #[tokio::test]
    async fn shortcode_resolution_required_anchor_invariant() {
        let mut transform = ShortcodeResolveTransform::new();
        transform.handlers.push(Box::new(MultiInlineTestHandler));
        let tok = token_si();
        let mut ast = Pandoc {
            meta: ConfigValue::new_map(
                vec![make_map_entry(
                    "title",
                    ConfigValue::new_string("Title", dummy_source_info()),
                )],
                dummy_source_info(),
            ),
            blocks: vec![Block::Paragraph(Paragraph {
                content: vec![
                    Inline::Shortcode(Box::new(make_shortcode_with_si(
                        "meta",
                        vec!["title"],
                        tok.clone(),
                    ))),
                    Inline::Shortcode(Box::new(make_shortcode_with_si(
                        "multi",
                        vec![],
                        tok.clone(),
                    ))),
                ],
                source_info: dummy_source_info(),
            })],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Walk every inline in the AST and assert: any
        // Generated{by.kind=="shortcode"} carries at least one Invocation.
        fn check_inline(inline: &Inline) {
            if let SourceInfo::Generated(g) = inline.source_info()
                && g.by.kind == "shortcode"
            {
                assert!(
                    g.from
                        .iter()
                        .any(|a| a.role == quarto_source_map::AnchorRole::Invocation),
                    "Generated{{by:shortcode}} missing Invocation anchor"
                );
            }
            // Recurse into children for the common containers exercised here.
            if let Inline::Strong(s) = inline {
                for c in &s.content {
                    check_inline(c);
                }
            }
        }

        for block in &ast.blocks {
            if let Block::Paragraph(p) = block {
                for inline in &p.content {
                    check_inline(inline);
                }
            }
        }
    }
}
