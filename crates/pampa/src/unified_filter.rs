/*
 * unified_filter.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Unified filter infrastructure for pampa.
 *
 * This module provides a single filter abstraction that supports:
 * - Lua filters (*.lua files)
 * - JSON filters (external executables)
 * - Built-in filters (e.g., "citeproc")
 *
 * Filters are applied in the order specified on the command line,
 * allowing interleaving of different filter types.
 */

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_error_reporting::DiagnosticMessage;

use quarto_system_runtime::{RuntimeError, SystemRuntime};

use crate::attribution::AttributionLookup;
use crate::pandoc::Pandoc;
use crate::pandoc::ast_context::ASTContext;

#[cfg(feature = "lua-filter")]
use crate::lua::{DependencyAttachment, HtmlDependency, TextInclude};

/// Output from applying filters to a document.
///
/// Contains the filtered document, context, diagnostics, and any HTML dependencies
/// or text includes registered via the `quarto.doc` API during Lua filter execution.
pub struct FilterOutput {
    pub pandoc: Pandoc,
    pub context: ASTContext,
    pub diagnostics: Vec<DiagnosticMessage>,
    /// HTML dependencies (CSS/JS files) registered via `quarto.doc.add_html_dependency()`.
    /// Only populated by Lua filters.
    #[cfg(feature = "lua-filter")]
    pub html_dependencies: Vec<HtmlDependency>,
    /// Files passed to `quarto.doc.attach_to_dependency()`, already merged
    /// into `html_dependencies` where the dependency is known.
    /// Only populated by Lua filters.
    #[cfg(feature = "lua-filter")]
    pub dependency_attachments: Vec<DependencyAttachment>,
    /// Text includes registered via `quarto.doc.include_text()`.
    /// Only populated by Lua filters.
    #[cfg(feature = "lua-filter")]
    pub text_includes: Vec<TextInclude>,
    /// Raw paths registered via `quarto.doc.add_resource(path)`
    /// (`bd-o8pr` Phase 3). Only populated by Lua filters.
    #[cfg(feature = "lua-filter")]
    pub resources: Vec<PathBuf>,
    /// Paths registered via `quarto.doc.add_format_resource(path)` (plan 5.4).
    #[cfg(feature = "lua-filter")]
    pub format_resources: Vec<PathBuf>,
    /// Virtual files `pandoc.read` minted during Lua filters (GH #884), already
    /// registered in `context.source_context`. Only populated by Lua filters.
    #[cfg(feature = "lua-filter")]
    pub read_sources: Vec<crate::lua::ReadSource>,
    /// Book-projects P6: this chapter's harvested citation manifest,
    /// populated only by the built-in `Citeproc` filter (`None` for Lua/JSON
    /// filters and for a `Citeproc` pass that resolved no citations).
    pub citation_manifest: Option<crate::citeproc_filter::ChapterCitationManifest>,
}

/// A filter specification parsed from a command-line argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterSpec {
    /// Built-in citeproc filter for citation processing.
    Citeproc,
    /// Lua filter (file ending in .lua).
    Lua(PathBuf),
    /// JSON filter (external executable).
    Json(PathBuf),
}

impl FilterSpec {
    /// Parse a filter specification from a string.
    ///
    /// The filter type is determined by the argument:
    /// - `"citeproc"` → Built-in citeproc filter
    /// - Ends with `.lua` → Lua filter
    /// - Everything else → JSON filter (external executable)
    pub fn parse(s: &str) -> Self {
        if s == "citeproc" {
            FilterSpec::Citeproc
        } else if s.ends_with(".lua") {
            FilterSpec::Lua(PathBuf::from(s))
        } else {
            FilterSpec::Json(PathBuf::from(s))
        }
    }

    /// Get a human-readable description of the filter type.
    pub fn type_name(&self) -> &'static str {
        match self {
            FilterSpec::Citeproc => "citeproc",
            FilterSpec::Lua(_) => "Lua",
            FilterSpec::Json(_) => "JSON",
        }
    }
}

impl std::fmt::Display for FilterSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FilterSpec::Citeproc => write!(f, "citeproc"),
            FilterSpec::Lua(path) => write!(f, "{}", path.display()),
            FilterSpec::Json(path) => write!(f, "{}", path.display()),
        }
    }
}

/// Errors that can occur during filter execution.
#[derive(Debug)]
pub enum FilterError {
    /// Error from a JSON filter.
    #[cfg(feature = "json-filter")]
    JsonFilter(crate::json_filter::JsonFilterError),
    /// Error from a Lua filter.
    #[cfg(feature = "lua-filter")]
    LuaFilter(crate::lua::LuaFilterError),
    /// Error from the citeproc filter.
    CiteprocFilter(CiteprocFilterError),
    /// Filter type not available (feature not enabled).
    FilterNotAvailable(String),
}

impl std::fmt::Display for FilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "json-filter")]
            FilterError::JsonFilter(e) => write!(f, "{}", e),
            #[cfg(feature = "lua-filter")]
            FilterError::LuaFilter(e) => write!(f, "{}", e),
            FilterError::CiteprocFilter(e) => write!(f, "{}", e),
            FilterError::FilterNotAvailable(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for FilterError {}

#[cfg(feature = "json-filter")]
impl From<crate::json_filter::JsonFilterError> for FilterError {
    fn from(e: crate::json_filter::JsonFilterError) -> Self {
        FilterError::JsonFilter(e)
    }
}

#[cfg(feature = "lua-filter")]
impl From<crate::lua::LuaFilterError> for FilterError {
    fn from(e: crate::lua::LuaFilterError) -> Self {
        FilterError::LuaFilter(e)
    }
}

impl From<CiteprocFilterError> for FilterError {
    fn from(e: CiteprocFilterError) -> Self {
        FilterError::CiteprocFilter(e)
    }
}

/// Errors specific to the citeproc filter.
#[derive(Debug)]
pub enum CiteprocFilterError {
    /// Bibliography file not found or unreadable.
    BibliographyNotFound(PathBuf, RuntimeError),
    /// Failed to parse bibliography file.
    BibliographyParseError(PathBuf, String),
    /// CSL style file not found or unreadable.
    StyleNotFound(PathBuf, RuntimeError),
    /// Failed to parse CSL style.
    StyleParseError(PathBuf, String),
    /// Citation processing error.
    ProcessingError(String),
    /// No bibliography specified in document metadata.
    NoBibliography,
}

/// The underlying cause of a failed read. An I/O error prints bare (as it did
/// when the files were read with `std::fs`, so the message is unchanged on
/// native); any other runtime error keeps its own prefix.
fn runtime_cause(err: &RuntimeError) -> String {
    match err {
        RuntimeError::Io(e) => e.to_string(),
        other => other.to_string(),
    }
}

impl std::fmt::Display for CiteprocFilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CiteprocFilterError::BibliographyNotFound(path, err) => {
                write!(
                    f,
                    "Bibliography file '{}' not found: {}",
                    path.display(),
                    runtime_cause(err)
                )
            }
            CiteprocFilterError::BibliographyParseError(path, err) => {
                write!(
                    f,
                    "Failed to parse bibliography '{}': {}",
                    path.display(),
                    err
                )
            }
            CiteprocFilterError::StyleNotFound(path, err) => {
                write!(
                    f,
                    "CSL style file '{}' not found: {}",
                    path.display(),
                    runtime_cause(err)
                )
            }
            CiteprocFilterError::StyleParseError(path, err) => {
                write!(f, "Failed to parse CSL style '{}': {}", path.display(), err)
            }
            CiteprocFilterError::ProcessingError(err) => {
                write!(f, "Citation processing error: {}", err)
            }
            CiteprocFilterError::NoBibliography => {
                write!(f, "No bibliography specified in document metadata")
            }
        }
    }
}

impl std::error::Error for CiteprocFilterError {}

/// Apply a filter to a Pandoc document.
///
/// Returns the filtered document, updated context, diagnostics, and
/// any HTML dependencies or text includes (from Lua filters only).
///
/// The `attribution` handle is forwarded to Lua filters — see
/// [`crate::lua::apply_lua_filter`] for the contract. Non-Lua
/// filters (Citeproc, JSON) ignore the handle.
///
/// `base_dir` is the directory the citeproc filter resolves relative
/// `bibliography`/`csl` paths against (bd-oqoozmtr). Quarto's metadata
/// merge stores those values project-root-relative (bd-okqrjh8v), so
/// quarto-core passes the project root; the pampa CLI passes the input
/// file's directory. Filters that never touch the filesystem ignore it.
pub async fn apply_filter(
    pandoc: Pandoc,
    context: ASTContext,
    filter: &FilterSpec,
    target_format: &str,
    runtime: Arc<dyn SystemRuntime>,
    attribution: Option<Arc<dyn AttributionLookup>>,
    base_dir: &Path,
) -> Result<FilterOutput, FilterError> {
    apply_filter_with(
        pandoc,
        context,
        filter,
        target_format,
        runtime,
        attribution,
        base_dir,
        &crate::lua_options::LuaOptions::default(),
    )
    .await
}

/// [`apply_filter`] with source dialects a Lua filter's `require` may load
/// (bd-76ogq4ew). Non-Lua filters ignore them.
#[allow(clippy::too_many_arguments)]
pub async fn apply_filter_with(
    pandoc: Pandoc,
    context: ASTContext,
    filter: &FilterSpec,
    target_format: &str,
    runtime: Arc<dyn SystemRuntime>,
    attribution: Option<Arc<dyn AttributionLookup>>,
    base_dir: &Path,
    options: &crate::lua_options::LuaOptions,
) -> Result<FilterOutput, FilterError> {
    match filter {
        FilterSpec::Citeproc => {
            let (new_pandoc, new_context, diagnostics, citation_manifest) =
                crate::citeproc_filter::apply_citeproc_filter_with(
                    pandoc,
                    context,
                    target_format,
                    options.keep_resolved_cites,
                    base_dir,
                    runtime.as_ref(),
                )?;
            Ok(FilterOutput {
                pandoc: new_pandoc,
                context: new_context,
                diagnostics,
                #[cfg(feature = "lua-filter")]
                html_dependencies: Vec::new(),
                #[cfg(feature = "lua-filter")]
                dependency_attachments: Vec::new(),
                #[cfg(feature = "lua-filter")]
                text_includes: Vec::new(),
                #[cfg(feature = "lua-filter")]
                resources: Vec::new(),
                #[cfg(feature = "lua-filter")]
                format_resources: Vec::new(),
                #[cfg(feature = "lua-filter")]
                read_sources: Vec::new(),
                citation_manifest,
            })
        }

        #[cfg(feature = "lua-filter")]
        FilterSpec::Lua(path) => {
            let lua_output = crate::lua::apply_lua_filters_with(
                pandoc,
                context,
                &[path.clone()],
                target_format,
                runtime,
                attribution,
                options,
            )
            .await?;
            Ok(FilterOutput {
                pandoc: lua_output.pandoc,
                context: lua_output.context,
                diagnostics: lua_output.diagnostics,
                html_dependencies: lua_output.html_dependencies,
                dependency_attachments: lua_output.dependency_attachments,
                text_includes: lua_output.text_includes,
                resources: lua_output.resources,
                format_resources: lua_output.format_resources,
                read_sources: lua_output.read_sources,
                citation_manifest: None,
            })
        }

        #[cfg(not(feature = "lua-filter"))]
        FilterSpec::Lua(path) => Err(FilterError::FilterNotAvailable(format!(
            "Lua filter support not enabled: {}",
            path.display()
        ))),

        #[cfg(feature = "json-filter")]
        FilterSpec::Json(path) => {
            let (new_pandoc, new_context, diagnostics) =
                crate::json_filter::apply_json_filter(&pandoc, &context, path, target_format)?;
            Ok(FilterOutput {
                pandoc: new_pandoc,
                context: new_context,
                diagnostics,
                #[cfg(feature = "lua-filter")]
                html_dependencies: Vec::new(),
                #[cfg(feature = "lua-filter")]
                dependency_attachments: Vec::new(),
                #[cfg(feature = "lua-filter")]
                text_includes: Vec::new(),
                #[cfg(feature = "lua-filter")]
                resources: Vec::new(),
                #[cfg(feature = "lua-filter")]
                format_resources: Vec::new(),
                #[cfg(feature = "lua-filter")]
                read_sources: Vec::new(),
                citation_manifest: None,
            })
        }

        #[cfg(not(feature = "json-filter"))]
        FilterSpec::Json(path) => Err(FilterError::FilterNotAvailable(format!(
            "JSON filter support not enabled: {}",
            path.display()
        ))),
    }
}

/// Apply multiple filters in sequence.
///
/// Filters are applied in the order provided. The output of each
/// filter becomes the input to the next. Diagnostics, HTML
/// dependencies, and text includes are accumulated across all filter
/// passes. The `attribution` handle is threaded through every Lua
/// pass so the `quarto.attribution.*` host binding is alive;
/// `quarto-core`'s
/// [`UserFiltersStage`](../../quarto_core/stage/stages/struct.UserFiltersStage.html)
/// routes through this function for both pre and post passes.
pub async fn apply_filters(
    pandoc: Pandoc,
    context: ASTContext,
    filters: &[FilterSpec],
    target_format: &str,
    runtime: Arc<dyn SystemRuntime>,
    attribution: Option<Arc<dyn AttributionLookup>>,
    base_dir: &Path,
) -> Result<FilterOutput, FilterError> {
    apply_filters_with(
        pandoc,
        context,
        filters,
        target_format,
        runtime,
        attribution,
        base_dir,
        &crate::lua_options::LuaOptions::default(),
    )
    .await
}

/// [`apply_filters`] with source dialects available to every Lua filter's
/// `require` (bd-76ogq4ew).
#[allow(clippy::too_many_arguments)]
pub async fn apply_filters_with(
    pandoc: Pandoc,
    context: ASTContext,
    filters: &[FilterSpec],
    target_format: &str,
    runtime: Arc<dyn SystemRuntime>,
    attribution: Option<Arc<dyn AttributionLookup>>,
    base_dir: &Path,
    options: &crate::lua_options::LuaOptions,
) -> Result<FilterOutput, FilterError> {
    let mut current_pandoc = pandoc;
    let mut current_context = context;
    let mut all_diagnostics = Vec::new();
    #[cfg(feature = "lua-filter")]
    let mut all_html_dependencies = Vec::new();
    #[cfg(feature = "lua-filter")]
    let mut all_dependency_attachments = Vec::new();
    #[cfg(feature = "lua-filter")]
    let mut all_text_includes = Vec::new();
    #[cfg(feature = "lua-filter")]
    let mut all_resources = Vec::new();
    #[cfg(feature = "lua-filter")]
    let mut all_format_resources = Vec::new();
    #[cfg(feature = "lua-filter")]
    let mut all_read_sources = Vec::new();
    let mut citation_manifest = None;

    for filter in filters {
        let output = apply_filter_with(
            current_pandoc,
            current_context,
            filter,
            target_format,
            runtime.clone(),
            attribution.clone(),
            base_dir,
            options,
        )
        .await?;
        current_pandoc = output.pandoc;
        current_context = output.context;
        all_diagnostics.extend(output.diagnostics);
        #[cfg(feature = "lua-filter")]
        all_html_dependencies.extend(output.html_dependencies);
        #[cfg(feature = "lua-filter")]
        all_dependency_attachments.extend(output.dependency_attachments);
        #[cfg(feature = "lua-filter")]
        all_text_includes.extend(output.text_includes);
        #[cfg(feature = "lua-filter")]
        all_resources.extend(output.resources);
        #[cfg(feature = "lua-filter")]
        all_format_resources.extend(output.format_resources);
        #[cfg(feature = "lua-filter")]
        all_read_sources.extend(output.read_sources);
        if output.citation_manifest.is_some() {
            citation_manifest = output.citation_manifest;
        }
    }
    // Each filter runs in its own Lua state, so a file attached to another
    // filter's dependency is matched only now, whatever their order (GH #1720).
    #[cfg(feature = "lua-filter")]
    crate::lua::merge_dependency_attachments(
        &mut all_html_dependencies,
        &all_dependency_attachments,
    );

    Ok(FilterOutput {
        pandoc: current_pandoc,
        context: current_context,
        diagnostics: all_diagnostics,
        #[cfg(feature = "lua-filter")]
        html_dependencies: all_html_dependencies,
        #[cfg(feature = "lua-filter")]
        dependency_attachments: all_dependency_attachments,
        #[cfg(feature = "lua-filter")]
        text_includes: all_text_includes,
        #[cfg(feature = "lua-filter")]
        resources: all_resources,
        #[cfg(feature = "lua-filter")]
        format_resources: all_format_resources,
        #[cfg(feature = "lua-filter")]
        read_sources: all_read_sources,
        citation_manifest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_citeproc() {
        assert_eq!(FilterSpec::parse("citeproc"), FilterSpec::Citeproc);
    }

    #[test]
    fn test_parse_lua_filter() {
        assert_eq!(
            FilterSpec::parse("my-filter.lua"),
            FilterSpec::Lua(PathBuf::from("my-filter.lua"))
        );
        assert_eq!(
            FilterSpec::parse("./path/to/filter.lua"),
            FilterSpec::Lua(PathBuf::from("./path/to/filter.lua"))
        );
        assert_eq!(
            FilterSpec::parse("/absolute/path.lua"),
            FilterSpec::Lua(PathBuf::from("/absolute/path.lua"))
        );
    }

    #[test]
    fn test_parse_json_filter() {
        assert_eq!(
            FilterSpec::parse("my-filter.py"),
            FilterSpec::Json(PathBuf::from("my-filter.py"))
        );
        assert_eq!(
            FilterSpec::parse("./filter"),
            FilterSpec::Json(PathBuf::from("./filter"))
        );
        assert_eq!(
            FilterSpec::parse("/usr/bin/pandoc-filter"),
            FilterSpec::Json(PathBuf::from("/usr/bin/pandoc-filter"))
        );
    }

    #[test]
    fn test_type_name() {
        assert_eq!(FilterSpec::Citeproc.type_name(), "citeproc");
        assert_eq!(FilterSpec::Lua(PathBuf::from("x.lua")).type_name(), "Lua");
        assert_eq!(FilterSpec::Json(PathBuf::from("x.py")).type_name(), "JSON");
    }

    #[test]
    fn test_display() {
        assert_eq!(format!("{}", FilterSpec::Citeproc), "citeproc");
        assert_eq!(
            format!("{}", FilterSpec::Lua(PathBuf::from("my.lua"))),
            "my.lua"
        );
        assert_eq!(
            format!("{}", FilterSpec::Json(PathBuf::from("my.py"))),
            "my.py"
        );
    }

    // Tests for CiteprocFilterError Display implementations
    #[test]
    fn test_citeproc_error_bibliography_not_found() {
        let err = CiteprocFilterError::BibliographyNotFound(
            PathBuf::from("/path/to/refs.bib"),
            RuntimeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "file not found",
            )),
        );
        let msg = format!("{}", err);
        assert!(msg.contains("Bibliography file"));
        assert!(msg.contains("/path/to/refs.bib"));
        assert!(msg.contains("not found"));
    }

    #[test]
    fn test_citeproc_error_bibliography_parse_error() {
        let err = CiteprocFilterError::BibliographyParseError(
            PathBuf::from("/path/to/bad.bib"),
            "invalid entry at line 42".to_string(),
        );
        let msg = format!("{}", err);
        assert!(msg.contains("Failed to parse bibliography"));
        assert!(msg.contains("/path/to/bad.bib"));
        assert!(msg.contains("invalid entry at line 42"));
    }

    #[test]
    fn test_citeproc_error_style_not_found() {
        let err = CiteprocFilterError::StyleNotFound(
            PathBuf::from("/path/to/style.csl"),
            RuntimeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "file not found",
            )),
        );
        let msg = format!("{}", err);
        assert!(msg.contains("CSL style file"));
        assert!(msg.contains("/path/to/style.csl"));
        assert!(msg.contains("not found"));
    }

    #[test]
    fn test_citeproc_error_style_parse_error() {
        let err = CiteprocFilterError::StyleParseError(
            PathBuf::from("/path/to/bad.csl"),
            "invalid XML at line 10".to_string(),
        );
        let msg = format!("{}", err);
        assert!(msg.contains("Failed to parse CSL style"));
        assert!(msg.contains("/path/to/bad.csl"));
        assert!(msg.contains("invalid XML at line 10"));
    }

    #[test]
    fn test_citeproc_error_processing_error() {
        let err =
            CiteprocFilterError::ProcessingError("undefined citation key: smith2020".to_string());
        let msg = format!("{}", err);
        assert!(msg.contains("Citation processing error"));
        assert!(msg.contains("undefined citation key: smith2020"));
    }

    #[test]
    fn test_citeproc_error_no_bibliography() {
        let err = CiteprocFilterError::NoBibliography;
        let msg = format!("{}", err);
        assert!(msg.contains("No bibliography specified"));
    }

    #[test]
    fn test_citeproc_error_is_std_error() {
        // Verify CiteprocFilterError implements std::error::Error
        let err: Box<dyn std::error::Error> = Box::new(CiteprocFilterError::NoBibliography);
        assert!(err.to_string().contains("No bibliography"));
    }

    // Tests for FilterError Display implementations
    #[test]
    fn test_filter_error_citeproc() {
        let inner = CiteprocFilterError::NoBibliography;
        let err = FilterError::CiteprocFilter(inner);
        let msg = format!("{}", err);
        assert!(msg.contains("No bibliography"));
    }

    #[test]
    fn test_filter_error_not_available() {
        let err = FilterError::FilterNotAvailable("Lua filter support not enabled".to_string());
        let msg = format!("{}", err);
        assert!(msg.contains("Lua filter support not enabled"));
    }

    #[test]
    fn test_filter_error_is_std_error() {
        // Verify FilterError implements std::error::Error
        let err: Box<dyn std::error::Error> =
            Box::new(FilterError::FilterNotAvailable("test".to_string()));
        assert!(err.to_string().contains("test"));
    }

    #[test]
    fn test_filter_error_from_citeproc() {
        // Test From<CiteprocFilterError> for FilterError
        let citeproc_err = CiteprocFilterError::NoBibliography;
        let filter_err: FilterError = citeproc_err.into();
        assert!(matches!(filter_err, FilterError::CiteprocFilter(_)));
    }

    #[cfg(feature = "json-filter")]
    #[test]
    fn test_filter_error_json_filter() {
        use crate::json_filter::JsonFilterError;
        // Test with InvalidUtf8Output variant
        let inner = JsonFilterError::InvalidUtf8Output(PathBuf::from("/path/to/filter"));
        let err = FilterError::JsonFilter(inner);
        let msg = format!("{}", err);
        assert!(msg.contains("/path/to/filter"));
    }

    #[cfg(feature = "json-filter")]
    #[test]
    fn test_filter_error_from_json_filter() {
        use crate::json_filter::JsonFilterError;
        // Test From<JsonFilterError> for FilterError
        let json_err = JsonFilterError::SerializationError("test error".to_string());
        let filter_err: FilterError = json_err.into();
        assert!(matches!(filter_err, FilterError::JsonFilter(_)));
    }

    #[cfg(feature = "lua-filter")]
    #[test]
    fn test_filter_error_lua_filter() {
        use crate::lua::LuaFilterError;
        // Test with InvalidReturn variant
        let inner = LuaFilterError::InvalidReturn("expected Pandoc, got nil".to_string());
        let err = FilterError::LuaFilter(inner);
        let msg = format!("{}", err);
        assert!(msg.contains("expected Pandoc"));
    }

    #[cfg(feature = "lua-filter")]
    #[test]
    fn test_filter_error_from_lua_filter() {
        use crate::lua::LuaFilterError;
        // Test From<LuaFilterError> for FilterError
        let lua_err = LuaFilterError::InvalidReturn("test".to_string());
        let filter_err: FilterError = lua_err.into();
        assert!(matches!(filter_err, FilterError::LuaFilter(_)));
    }
}
