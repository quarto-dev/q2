/*
 * project_resources.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * User- and engine-declared project resources (bd-o8pr).
 */

//! User-declared additional files for a project render (`bd-o8pr`).
//!
//! Three declaration channels (see
//! `claude-notes/plans/2026-05-03-project-resources.md`):
//!
//! 1. **Project metadata** — `project.resources:` in `_quarto.yml`,
//!    parsed into [`crate::project::ProjectConfig::resources`].
//! 2. **Document metadata** — `resources:` in document YAML
//!    frontmatter, captured into
//!    [`crate::document_profile::DocumentProfile::resources`] at
//!    profile freeze time. Frozen.
//! 3. **Engine and Lua filter** (Phase 2 / Phase 3) — accumulated
//!    into a `DocumentResourceReport` by a late-pipeline collector
//!    stage.
//! 4. **Auto-discovery** (bd-twfep08m) — local files that Markdown
//!    links point at, appended to `meta.resources` by
//!    [`crate::transforms::LinkResourceDiscoveryTransform`] and
//!    reported as [`ResourceOrigin::AutoDiscovery`] if they survive the
//!    post filters. See
//!    `claude-notes/plans/2026-10-29-linked-resource-discovery.md`.
//!
//! This module owns the type definitions and the glob/path helpers.
//! The wiring into the render pipeline lives in
//! [`crate::project::orchestrator`] and the per-project-type
//! `post_render` hooks.

use std::path::{Path, PathBuf};

use quarto_source_map::{By, SourceInfo};
use quarto_system_runtime::SystemRuntime;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::glob::{BaseDirContext, GlobOptions, PatternSet, RawGlob, resolve_patterns};

// ─────────────────────────────────────────────────────────────────────
// Types
// ─────────────────────────────────────────────────────────────────────

/// Where a resource declaration originated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ResourceOrigin {
    /// `project.resources:` in `_quarto.yml`.
    ProjectMetadata,
    /// `resources:` in a document's YAML frontmatter.
    DocumentMetadata { source: PathBuf },
    /// Returned by an engine via `ExecuteResult.supporting_files`.
    Engine { engine: String, source: PathBuf },
    /// Added by a Lua filter via `quarto.doc.add_resource(path)`.
    LuaFilter { source: PathBuf },
    /// Found by a built-in walker over the document (bd-twfep08m):
    /// today, the targets of Markdown links to local files. The field
    /// is `via`, not `kind`, because `kind` is this enum's serde tag.
    AutoDiscovery {
        via: AutoDiscoveryKind,
        source: PathBuf,
    },
}

/// What a built-in walker found a resource through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutoDiscoveryKind {
    /// The target of a Markdown `Link` node
    /// ([`crate::transforms::LinkResourceDiscoveryTransform`]).
    Link,
}

/// Where the resource's output path is anchored.
///
/// - `Project`: anchored at `output_dir` root. Author declarations in
///   `_quarto.yml` use this scope.
/// - `Page { source }`: anchored at the document's output dir. Doc
///   YAML, engine, and Lua-filter declarations use this scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "lowercase")]
pub enum ResourceScope {
    Project,
    Page { source: PathBuf },
}

/// One resource entry resolved to an absolute on-disk source path
/// and a project-relative output path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedResource {
    /// Absolute path of the source file on disk.
    pub source: PathBuf,
    /// Output path relative to `output_dir`, forward-slash separated.
    pub output_relative: String,
    /// Where this declaration came from.
    pub origin: ResourceOrigin,
    /// Where the output path is anchored.
    pub scope: ResourceScope,
}

// ─────────────────────────────────────────────────────────────────────
// Raw YAML pattern + source info (bd-c1et2)
// ─────────────────────────────────────────────────────────────────────

/// A user-declared resource pattern with the YAML source location it
/// came from. The `source_info` is preserved through `expand_patterns`
/// into [`ResourceError`] variants so an error can be rendered as a
/// tidyverse-style diagnostic with an Ariadne span pointing at the
/// offending scalar in `_quarto.yml` or in a document header.
///
/// Carries the same `SourceInfo` value that the originating
/// [`quarto_pandoc_types::ConfigValue`] scalar held, with no
/// reinterpretation — line/column resolution happens at render time
/// against a [`quarto_source_map::SourceContext`] built from the file
/// on disk (see [`resource_error_to_diagnostic`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawResourcePattern {
    /// The raw pattern as written by the user (e.g.
    /// `"/docs/foo.json"`, `"data/*.csv"`, `"../escape"`).
    pub pattern: String,
    /// Source location of the YAML scalar that supplied
    /// [`pattern`](Self::pattern). [`SourceInfo::default`] is allowed
    /// for synthetic patterns (engine-generated, tests); diagnostics
    /// just degrade to a span-less message in that case.
    pub source_info: SourceInfo,
}

impl RawResourcePattern {
    /// Construct a pattern with the given source info.
    pub fn new(pattern: impl Into<String>, source_info: SourceInfo) -> Self {
        Self {
            pattern: pattern.into(),
            source_info,
        }
    }

    /// Construct a pattern with no source info. Use only in tests or
    /// for synthetic patterns that have no on-disk origin.
    pub fn without_source(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            source_info: SourceInfo::generated(By::unknown()),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum ResourceError {
    #[error(
        "resource path '{pattern}' resolves outside the project root '{project_root}'. \
         Project resources must live within the project directory."
    )]
    OutOfProject {
        pattern: String,
        project_root: PathBuf,
        /// Where this pattern appeared in YAML; preserved so the
        /// orchestrator can render an Ariadne-spanned diagnostic.
        /// [`SourceInfo::default`] when the pattern was synthetic.
        source_info: SourceInfo,
    },

    #[error("invalid glob pattern '{pattern}': {message}")]
    InvalidGlob {
        pattern: String,
        /// Why the glob engine rejected it.
        message: String,
        source_info: SourceInfo,
    },

    #[error("error walking glob matches for '{pattern}': {message}")]
    GlobWalk {
        pattern: String,
        /// Which directory could not be read, and why.
        message: String,
        source_info: SourceInfo,
    },
}

impl ResourceError {
    /// The source location of the YAML scalar that produced this
    /// error, for diagnostic rendering. Returns
    /// [`SourceInfo::default`] when the pattern was synthetic.
    pub fn source_info(&self) -> &SourceInfo {
        match self {
            ResourceError::OutOfProject { source_info, .. }
            | ResourceError::InvalidGlob { source_info, .. }
            | ResourceError::GlobWalk { source_info, .. } => source_info,
        }
    }

    /// The raw pattern string as the user wrote it.
    pub fn pattern(&self) -> &str {
        match self {
            ResourceError::OutOfProject { pattern, .. }
            | ResourceError::InvalidGlob { pattern, .. }
            | ResourceError::GlobWalk { pattern, .. } => pattern,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// YAML extraction
// ─────────────────────────────────────────────────────────────────────

/// Read a `resources:` field from a `ConfigValue`, accepting either a
/// list of strings or a single scalar (Q1 parity). Returns
/// [`RawResourcePattern`]s carrying each scalar's source location;
/// glob/path expansion happens later via [`expand_patterns`].
///
/// The per-entry `source_info` is the scalar's own [`SourceInfo`] —
/// for an array form the spans point at each item, for the
/// shorthand-scalar form the single span covers the lone string.
pub fn extract_resource_patterns(
    meta: &quarto_pandoc_types::ConfigValue,
    key_path: &[&str],
) -> Vec<RawResourcePattern> {
    let mut cur = meta;
    for key in key_path {
        match cur.get(key) {
            Some(v) => cur = v,
            None => return Vec::new(),
        }
    }
    if let Some(arr) = cur.as_array() {
        arr.iter()
            .filter_map(|v| {
                v.as_plain_text().map(|s| RawResourcePattern {
                    pattern: s,
                    source_info: v.source_info.clone(),
                })
            })
            .collect()
    } else if let Some(s) = cur.as_plain_text() {
        vec![RawResourcePattern {
            pattern: s,
            source_info: cur.source_info.clone(),
        }]
    } else {
        Vec::new()
    }
}

// ─────────────────────────────────────────────────────────────────────
// Glob expansion + path validation
// ─────────────────────────────────────────────────────────────────────

/// Resolve a document's declared `resources:` patterns to
/// project-relative form, against the directory of the file each was
/// written in (bd-mt7a6uc4).
///
/// Called from `DocumentProfileStage`, the one place with the
/// document's [`SourceContext`] in scope. Patterns that escape the
/// project root or fail to compile are dropped here; the post-render
/// collector reports what survives, and the escape/compile cases keep
/// their existing `Q-5-1` / `Q-5-2` treatment at expansion time for
/// project-level patterns.
pub fn resolve_declared_resource_globs(
    patterns: &[RawResourcePattern],
    source_context: Option<&quarto_source_map::SourceContext>,
    project_dir: &Path,
    host_dir: &str,
) -> (crate::glob::GlobResolution, Vec<RejectedResourcePattern>) {
    let resolution = resolve_patterns(
        patterns
            .iter()
            .map(|r| RawGlob::new(r.pattern.clone(), r.source_info.clone())),
        &BaseDirContext {
            source_context,
            project_dir,
            fallback_dir: host_dir,
        },
        &GlobOptions::RESOURCES,
    );

    // Rejections travel *with* the profile rather than being reported
    // here. Profiles are cached: a diagnostic emitted at
    // profile-extraction time would vanish on the next render, when
    // the cache serves the profile and the stage never runs. The
    // collector reports these every render instead.
    let mut rejected = Vec::new();
    for escaped in &resolution.escaped {
        rejected.push(RejectedResourcePattern {
            pattern: escaped.raw.clone(),
            reason: ResourceRejection::OutsideProject,
            source_info: escaped.source.clone(),
        });
    }
    for invalid in &resolution.invalid {
        rejected.push(RejectedResourcePattern {
            pattern: invalid.raw.clone(),
            reason: ResourceRejection::InvalidGlob {
                message: invalid.message.clone(),
            },
            source_info: invalid.source.clone(),
        });
    }

    (resolution, rejected)
}

/// A declared `resources:` pattern that resolution could not use.
///
/// Carried on [`DocumentProfile`](crate::document_profile::DocumentProfile)
/// so the post-render collector can report it on every render, not
/// just the one that populated the profile cache.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RejectedResourcePattern {
    /// The pattern as the author wrote it.
    pub pattern: String,
    /// Why it was rejected.
    pub reason: ResourceRejection,
    /// The YAML scalar it came from.
    pub source_info: SourceInfo,
}

/// Why a declared `resources:` pattern could not be used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ResourceRejection {
    /// Normalizing the pattern climbed above the project root.
    OutsideProject,
    /// The glob engine rejected the pattern.
    InvalidGlob {
        /// The engine's reason.
        message: String,
    },
}

impl RejectedResourcePattern {
    /// The error this rejection becomes when the collector reports
    /// it — `Q-5-1` or `Q-5-2`, with the original YAML span.
    pub fn into_error(self, project_root: &Path) -> ResourceError {
        match self.reason {
            ResourceRejection::OutsideProject => ResourceError::OutOfProject {
                pattern: self.pattern,
                project_root: project_root.to_path_buf(),
                source_info: self.source_info,
            },
            ResourceRejection::InvalidGlob { message } => ResourceError::InvalidGlob {
                pattern: self.pattern,
                message,
                source_info: self.source_info,
            },
        }
    }
}

/// Expand already-resolved patterns into resources.
///
/// The document-level path uses this directly:
/// `DocumentProfileStage` resolved those patterns against their
/// declaring files (where the `SourceContext` was in scope), so
/// re-resolving here against the host document's directory would
/// undo exactly the fix bd-mt7a6uc4 makes.
pub fn expand_resolved(
    project_root: &Path,
    globs: &[crate::glob::GlobPattern],
    sources: &[SourceInfo],
    runtime: &dyn quarto_system_runtime::SystemRuntime,
    make_origin: impl FnMut() -> ResourceOrigin,
    scope: ResourceScope,
) -> Result<Vec<ResolvedResource>, ResourceError> {
    expand_resolved_reporting(
        project_root,
        globs,
        sources,
        runtime,
        &mut Vec::new(),
        make_origin,
        scope,
    )
}

/// [`expand_resolved`], additionally reporting glob patterns that
/// matched no files (`Q-5-16`).
///
/// A *literal* pattern that matches nothing is not reported here —
/// it resolves to itself and the copy step names it, which is the
/// better message ("declared resource does not exist"). Only glob
/// patterns, where there is no single file to name, need this.
pub fn expand_resolved_reporting(
    project_root: &Path,
    globs: &[crate::glob::GlobPattern],
    sources: &[SourceInfo],
    runtime: &dyn quarto_system_runtime::SystemRuntime,
    diagnostics: &mut Vec<quarto_error_reporting::DiagnosticMessage>,
    mut make_origin: impl FnMut() -> ResourceOrigin,
    scope: ResourceScope,
) -> Result<Vec<ResolvedResource>, ResourceError> {
    let excluder = PatternSet::compile(globs, &GlobOptions::RESOURCES).map_err(|e| {
        ResourceError::InvalidGlob {
            pattern: e.pattern.clone(),
            message: e.message.clone(),
            source_info: SourceInfo::generated(By::programmatic_config()),
        }
    })?;

    let mut out = Vec::new();
    for (index, glob) in globs.iter().enumerate() {
        if glob.negated {
            continue;
        }
        // Sources are aligned with `globs` (see
        // `GlobResolution::sources`); fall back only if a caller
        // passed a short list.
        let provenance = sources
            .get(index)
            .cloned()
            .unwrap_or_else(|| SourceInfo::generated(By::programmatic_config()));
        let before = out.len();
        for source in expand_one(project_root, glob, &provenance, runtime)? {
            let Ok(relative) = source.strip_prefix(project_root) else {
                continue;
            };
            let rel = crate::glob::path_to_forward_slashes(relative);
            if excluder.excluded(&rel) {
                continue;
            }
            out.push(ResolvedResource {
                source,
                output_relative: rel,
                origin: make_origin(),
                scope: scope.clone(),
            });
        }
        if out.len() == before && crate::glob::has_metacharacters(&glob.pattern) {
            diagnostics.push(
                crate::glob::diagnostics::matched_nothing(
                    "Q-5-16",
                    "`resources:`",
                    &glob.pattern,
                    &provenance,
                )
                .build(),
            );
        }
    }
    Ok(out)
}

pub fn expand_patterns(
    project_root: &Path,
    anchor: &Path,
    patterns: &[RawResourcePattern],
    runtime: &dyn quarto_system_runtime::SystemRuntime,
    mut make_origin: impl FnMut() -> ResourceOrigin,
    scope: ResourceScope,
) -> Result<Vec<ResolvedResource>, ResourceError> {
    let resolution = resolve_resource_patterns(project_root, anchor, patterns)?;

    // Exclusions apply to everything the positives produced,
    // regardless of where the `!` entry was written.
    // Cannot fail — `resolve_resource_patterns` compiled every
    // pattern it returned — but the error path stays honest rather
    // than unwrapping.
    let excluder =
        PatternSet::compile(&resolution.globs, &GlobOptions::RESOURCES).map_err(|e| {
            let provenance = resolution
                .iter()
                .find(|(g, _)| g.pattern == e.pattern)
                .map_or_else(
                    || SourceInfo::generated(By::programmatic_config()),
                    |(_, s)| s.clone(),
                );
            ResourceError::InvalidGlob {
                pattern: e.pattern.clone(),
                message: e.message.clone(),
                source_info: provenance,
            }
        })?;

    let mut out = Vec::new();
    for (glob, provenance) in resolution.positives() {
        for source in expand_one(project_root, glob, provenance, runtime)? {
            let Ok(relative) = source.strip_prefix(project_root) else {
                continue;
            };
            let rel = crate::glob::path_to_forward_slashes(relative);
            if excluder.excluded(&rel) {
                continue;
            }
            out.push(ResolvedResource {
                source,
                output_relative: rel,
                origin: make_origin(),
                scope: scope.clone(),
            });
        }
    }
    Ok(out)
}

/// Resolve raw `resources:` entries to project-relative patterns.
///
/// Base directory is `anchor` (the project root for
/// `project.resources`, the declaring file's directory for a
/// document's `resources:`); a leading `/` re-anchors at the project
/// root. Patterns that escape the root or fail to compile become
/// [`ResourceError`]s so the existing `Q-5-1` / `Q-5-2` diagnostics
/// keep firing, with the same YAML spans as before.
fn resolve_resource_patterns(
    project_root: &Path,
    anchor: &Path,
    patterns: &[RawResourcePattern],
) -> Result<crate::glob::GlobResolution, ResourceError> {
    let fallback_dir = anchor
        .strip_prefix(project_root)
        .map(crate::glob::path_to_forward_slashes)
        .unwrap_or_default();

    let resolution = resolve_patterns(
        patterns
            .iter()
            .map(|r| RawGlob::new(r.pattern.clone(), r.source_info.clone())),
        &BaseDirContext {
            source_context: None,
            project_dir: project_root,
            fallback_dir: &fallback_dir,
        },
        &GlobOptions::RESOURCES,
    );

    if let Some(escaped) = resolution.escaped.first() {
        return Err(ResourceError::OutOfProject {
            pattern: escaped.raw.clone(),
            project_root: project_root.to_path_buf(),
            source_info: escaped.source.clone(),
        });
    }
    if let Some(invalid) = resolution.invalid.first() {
        return Err(ResourceError::InvalidGlob {
            pattern: invalid.raw.clone(),
            message: invalid.message.clone(),
            source_info: invalid.source.clone(),
        });
    }
    Ok(resolution)
}

/// Files contributed by one positive pattern.
///
/// Two shapes, deliberately kept apart:
///
/// - A **literal path that is not an existing directory** resolves to
///   itself, *even if it does not exist*. Declaring a resource that
///   is missing is a mistake worth reporting, and the copy step
///   reports it by name ("Declared resource … does not exist on
///   disk"). Routing it through the matcher instead would turn that
///   into a silent no-match.
/// - Everything else — globs, and literals naming a directory —
///   expands through [`crate::glob::expand`], which walks via the
///   runtime and applies the directory rule (`data` means everything
///   beneath `data/`).
fn expand_one(
    project_root: &Path,
    glob: &crate::glob::GlobPattern,
    provenance: &SourceInfo,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> Result<Vec<PathBuf>, ResourceError> {
    let absolute = project_root.join(&glob.pattern);
    let is_literal = !crate::glob::has_metacharacters(&glob.pattern);
    let is_dir = runtime.is_dir(&absolute).unwrap_or(false);

    if is_literal && !is_dir {
        return Ok(vec![canonicalize_within_project(
            project_root,
            &absolute,
            &glob.pattern,
            provenance,
            runtime,
        )?]);
    }

    let matched = crate::glob::expand(
        std::slice::from_ref(glob),
        project_root,
        runtime,
        &GlobOptions::RESOURCES,
    )
    .map_err(|e| match e {
        crate::glob::GlobExpandError::Compile(c) => ResourceError::InvalidGlob {
            pattern: c.pattern,
            message: c.message,
            source_info: provenance.clone(),
        },
        crate::glob::GlobExpandError::Walk { path, message } => ResourceError::GlobWalk {
            pattern: glob.pattern.clone(),
            message: format!("{}: {message}", path.display()),
            source_info: provenance.clone(),
        },
    })?;

    matched
        .into_iter()
        .map(|path| {
            canonicalize_within_project(project_root, &path, &glob.pattern, provenance, runtime)
        })
        .collect()
}

fn canonicalize_within_project(
    project_root: &Path,
    path: &Path,
    pattern: &str,
    source_info: &SourceInfo,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> Result<PathBuf, ResourceError> {
    // Best-effort canonicalization: if the file doesn't exist yet
    // (literal-path case for a file the user just declared but hasn't
    // created), fall back to lexical normalization. Either way the
    // out-of-project check uses the same prefix comparison.
    //
    // Goes through the runtime rather than `Path::canonicalize` so
    // this works against the hub-client VFS as well as a real
    // filesystem. On native it still resolves symlinks, which is what
    // makes the containment check catch a symlink pointing out of the
    // project.
    let canonical = runtime
        .canonicalize(path)
        .unwrap_or_else(|_| lexical_normalize(path));
    if !canonical.starts_with(project_root) {
        return Err(ResourceError::OutOfProject {
            pattern: pattern.to_string(),
            project_root: project_root.to_path_buf(),
            source_info: source_info.clone(),
        });
    }
    Ok(canonical)
}

/// Lexical (no-I/O) normalization that resolves `.` and `..`
/// components without consulting the filesystem. Used as a fallback
/// for paths that don't yet exist on disk.
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        use std::path::Component;
        match component {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────
// Per-document resource report (engine + Lua-filter channels)
// ─────────────────────────────────────────────────────────────────────

/// One entry contributed to a document's [`DocumentResourceReport`]
/// by an engine or a Lua filter.
///
/// Stays raw (not yet resolved against the project root) so that the
/// resolution + out-of-project check happen in one place
/// ([`resolve_reported_resources`]). The `origin` already records who
/// added the entry, which is preserved in the resolved
/// [`ResolvedResource`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedResource {
    /// Path the engine or filter handed us. Absolute or relative —
    /// the resolver anchors relatives at the document's parent
    /// directory.
    pub raw_path: PathBuf,
    /// Where this entry came from. Carries the document source path
    /// so engine/filter contributions are still attributable after
    /// being merged into the project-wide list.
    pub origin: ResourceOrigin,
}

/// Per-document accumulator drained by the orchestrator after each
/// Pass-2 render.
///
/// Engines push to this from [`crate::stage::stages::EngineExecutionStage`]
/// after [`crate::engine::ExecuteResult::supporting_files`] is
/// returned. Lua filters (Phase 3) push from
/// `quarto.doc.add_resource(path)` via the standard sidecar drain.
///
/// The orchestrator resolves entries against the project root and
/// the document's parent directory, then merges with the static-
/// channel list before the copy step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentResourceReport {
    pub entries: Vec<ReportedResource>,
}

impl DocumentResourceReport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Append every supporting-file path produced by an engine,
    /// tagged with that engine's name.
    ///
    /// Some engines (e.g. julia-engine, a faithful Q1 port) report a
    /// supporting *directory* rather than individual files — Q1's
    /// `supporting: [<stem>_files]` convention. [`DocumentResourceReport`]
    /// stays file-only (downstream `resolve_reported_resources` /
    /// `copy_resources_to_output_dir` never learned to walk directories,
    /// and `SystemRuntime::file_copy` errors on a directory source), so
    /// any reported path that resolves to an on-disk directory is
    /// expanded here into its contained files (recursively), each
    /// added as its own entry with the same [`ResourceOrigin::Engine`]
    /// origin. Plain files and non-existent paths are added unchanged
    /// (existing behavior) — bd-677297ca.
    pub fn add_engine_files(
        &mut self,
        engine_name: &str,
        doc_source: &Path,
        runtime: &dyn SystemRuntime,
        files: impl IntoIterator<Item = PathBuf>,
    ) {
        let doc_dir = doc_source
            .parent()
            .map_or_else(|| PathBuf::from(""), Path::to_path_buf);
        let push_file = |entries: &mut Vec<ReportedResource>, raw_path: PathBuf| {
            entries.push(ReportedResource {
                raw_path,
                origin: ResourceOrigin::Engine {
                    engine: engine_name.to_string(),
                    source: doc_source.to_path_buf(),
                },
            });
        };
        for file in files {
            let absolute = if file.is_absolute() {
                file.clone()
            } else {
                doc_dir.join(&file)
            };
            match runtime.is_dir(&absolute) {
                Ok(true) => {
                    // Expand recursively into contained FILES — the
                    // report stays file-only. Walk with an explicit
                    // stack (not recursion) so depth is unbounded by
                    // the call stack.
                    //
                    // `is_dir` follows symlinks, so a cyclic symlink
                    // inside the reported dir (e.g. one pointing back at
                    // its own parent) would otherwise make this loop
                    // pathologically (bounded only by the OS's symlink
                    // ELOOP limit, but still visiting the same real
                    // directory dozens of times). Guard by canonicalizing
                    // each directory before pushing it and skipping
                    // anything already visited.
                    let mut visited = std::collections::HashSet::new();
                    if let Ok(canon) = runtime.canonicalize(&absolute) {
                        visited.insert(canon);
                    }
                    let mut stack = vec![absolute];
                    while let Some(dir) = stack.pop() {
                        let Ok(children) = runtime.dir_list(&dir) else {
                            // Unreadable directory: nothing to expand;
                            // skip rather than fail the whole report.
                            tracing::warn!(
                                dir = %dir.display(),
                                "add_engine_files: skipping unreadable supporting subdirectory"
                            );
                            continue;
                        };
                        for child in children {
                            match runtime.is_dir(&child) {
                                Ok(true) => {
                                    let already_visited = match runtime.canonicalize(&child) {
                                        Ok(canon) => !visited.insert(canon),
                                        // Can't resolve (e.g. a broken or
                                        // directly self-referencing
                                        // symlink) — don't recurse into
                                        // it, but don't silently drop it
                                        // as a "file" either.
                                        Err(_) => true,
                                    };
                                    if !already_visited {
                                        stack.push(child);
                                    }
                                }
                                _ => push_file(&mut self.entries, child),
                            }
                        }
                    }
                }
                _ => {
                    // Not a directory (a plain file, or doesn't exist
                    // on disk — `resolve_reported_resources` / the
                    // copy step surface a clear error for that case).
                    // Preserve the original (possibly relative) path.
                    push_file(&mut self.entries, file);
                }
            }
        }
    }

    /// Append every path supplied by a Lua filter (Phase 3).
    pub fn add_lua_filter_files(
        &mut self,
        doc_source: &Path,
        files: impl IntoIterator<Item = PathBuf>,
    ) {
        for file in files {
            self.entries.push(ReportedResource {
                raw_path: file,
                origin: ResourceOrigin::LuaFilter {
                    source: doc_source.to_path_buf(),
                },
            });
        }
    }

    /// Append every path a built-in walker discovered (bd-twfep08m).
    pub fn add_discovered_files(
        &mut self,
        via: AutoDiscoveryKind,
        doc_source: &Path,
        files: impl IntoIterator<Item = PathBuf>,
    ) {
        for file in files {
            self.entries.push(ReportedResource {
                raw_path: file,
                origin: ResourceOrigin::AutoDiscovery {
                    via,
                    source: doc_source.to_path_buf(),
                },
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Resolve a [`DocumentResourceReport`] against the project root.
/// Each entry becomes a [`ResolvedResource`] anchored at the
/// document's parent dir (for relative paths) or used as-is (for
/// absolute paths), validated for project-root containment.
///
/// The doc source is pulled from each entry's `origin`, so a single
/// call can resolve a report containing entries from multiple
/// originating documents (although in practice each report is per-doc).
pub fn resolve_reported_resources(
    project_root: &Path,
    report: &DocumentResourceReport,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> Result<Vec<ResolvedResource>, ResourceError> {
    let mut out = Vec::with_capacity(report.entries.len());
    for entry in &report.entries {
        let doc_source = match &entry.origin {
            ResourceOrigin::Engine { source, .. }
            | ResourceOrigin::LuaFilter { source }
            | ResourceOrigin::AutoDiscovery { source, .. }
            | ResourceOrigin::DocumentMetadata { source } => source.clone(),
            ResourceOrigin::ProjectMetadata => project_root.to_path_buf(),
        };
        let doc_dir = doc_source
            .parent()
            .map_or_else(|| project_root.to_path_buf(), Path::to_path_buf);

        let raw_str = entry.raw_path.to_string_lossy();
        let absolute = if entry.raw_path.is_absolute() {
            entry.raw_path.clone()
        } else {
            doc_dir.join(&entry.raw_path)
        };
        // Engine/Lua-filter entries don't have a YAML source location;
        // diagnostics degrade to a span-less message. Plan 7f follow-up
        // beads issue: refactor `canonicalize_within_project` to take
        // `Option<&SourceInfo>` so this site doesn't need a sentinel.
        let canonical = canonicalize_within_project(
            project_root,
            &absolute,
            &raw_str,
            &SourceInfo::generated(By::unknown()),
            runtime,
        )?;
        let rel = canonical
            .strip_prefix(project_root)
            .expect("canonicalize_within_project verified containment")
            .to_string_lossy()
            .replace('\\', "/");
        out.push(ResolvedResource {
            source: canonical,
            output_relative: rel,
            origin: entry.origin.clone(),
            scope: ResourceScope::Page { source: doc_source },
        });
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────
// High-level collection (static channel)
// ─────────────────────────────────────────────────────────────────────

/// Collect every static-channel resource declared by the project and
/// its documents (`bd-o8pr`, Phase 1).
///
/// "Static channel" means: declarations frozen by the time the
/// pipeline reaches the collector — i.e. project YAML
/// (`project.resources:`) and document YAML (`resources:`).
/// Engine and Lua-filter channels (Phases 2 and 3) merge their
/// contributions into the same vector via the
/// `DocumentResourceReport` mechanism.
///
/// Errors out if any pattern resolves outside the project root —
/// that's a design choice for v1; see plan §"Out-of-project
/// resources".
pub fn collect_static_resources(
    project: &crate::project::ProjectContext,
    index: &crate::project::index::ProjectIndex,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> Result<Vec<ResolvedResource>, ResourceError> {
    let project_root = &project.dir;
    let mut out = Vec::new();

    // Project-level: anchor = project root, scope = Project.
    out.extend(expand_patterns(
        project_root,
        project_root,
        &project.config.resources,
        runtime,
        || ResourceOrigin::ProjectMetadata,
        ResourceScope::Project,
    )?);

    // Document-level: the profile carries patterns already resolved
    // against their declaring files (bd-mt7a6uc4), so there is no
    // anchor to apply here.
    for profile in index.profiles() {
        if profile.resource_globs.is_empty() {
            continue;
        }
        let doc_source_abs = if profile.source_path.is_absolute() {
            profile.source_path.clone()
        } else {
            project_root.join(&profile.source_path)
        };
        out.extend(expand_resolved(
            project_root,
            &profile.resource_globs,
            &profile.resource_glob_sources,
            runtime,
            || ResourceOrigin::DocumentMetadata {
                source: doc_source_abs.clone(),
            },
            ResourceScope::Page {
                source: doc_source_abs.clone(),
            },
        )?);
    }

    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────
// Diagnostic-aware variants (bd-c1et2)
// ─────────────────────────────────────────────────────────────────────

/// The shared diagnostic body for a [`ResourceError`]: title, code,
/// location, and problem statement — everything except the
/// [`SourceContext`] binding, which differs by provenance (see
/// [`resource_error_to_parse_error`] vs.
/// [`resource_error_to_config_parse_error`]).
fn resource_error_diagnostic(
    err: &ResourceError,
) -> quarto_error_reporting::DiagnosticMessageBuilder {
    use quarto_error_reporting::DiagnosticMessageBuilder;

    match err {
        ResourceError::OutOfProject {
            pattern,
            project_root,
            source_info,
        } => DiagnosticMessageBuilder::error(
            "Resource path resolves outside the project root",
        )
        .with_code("Q-5-1")
        .with_location(source_info.clone())
        .problem(format!(
            "Pattern `{}` resolves outside `{}`. Project resources must live within the project directory.",
            pattern,
            project_root.display()
        ))
        .add_info(
            "A leading `/` is project-root-relative — e.g. `/docs/foo.json` means `<project>/docs/foo.json`. \
             To reference files outside the project, copy them in or use `copy:` (Q1: not yet supported).",
        ),

        ResourceError::InvalidGlob {
            pattern,
            message,
            source_info,
        } => DiagnosticMessageBuilder::error("Invalid glob pattern in `resources:`")
            .with_code("Q-5-2")
            .with_location(source_info.clone())
            .problem(format!("`{}` is not a valid glob: {}", pattern, message)),

        ResourceError::GlobWalk {
            pattern,
            message,
            source_info,
        } => DiagnosticMessageBuilder::error("Failed walking glob matches for `resources:`")
            .with_code("Q-5-3")
            .with_location(source_info.clone())
            .problem(format!("Walking `{}` failed: {}", pattern, message)),
    }
}

/// Document-level variant of
/// [`resource_error_to_config_parse_error`] (bd-x113wg9v): a
/// document's effective `resources:` list is *merged* metadata, so an
/// entry can be declared in the document's own front matter (spans
/// rooted at the doc parse context's dense `FileId(0)`), inherited
/// from a directory `_metadata.yml` layer or `_quarto.yml`, or
/// contributed by an extension manifest (all three: quarto-yaml
/// filename-hash FileIds). The candidate list carries both id schemes
/// via [`crate::config_sources::bind_source_candidates`]; the first
/// id match is bound, an inherited match gets an info line naming the
/// declaring file, and no match degrades span-less — never a wrong
/// span. (The predecessor bound `doc_source` unconditionally,
/// rendering a `_metadata.yml` entry's offsets against the `.qmd`'s
/// text.)
pub fn resource_error_to_doc_parse_error(
    err: ResourceError,
    doc_source: &Path,
    project: &crate::project::ProjectContext,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> crate::error::ParseError {
    use quarto_source_map::{FileId, SourceContext};

    let config = &project.config;
    let layer_paths =
        crate::project::directory_metadata_paths_for_document(project, doc_source, runtime);
    let hash = |p: &Path| quarto_yaml::file_id_for_filename(&p.to_string_lossy());

    let mut source_context = SourceContext::new();
    let candidates = std::iter::once((FileId(0), doc_source))
        .chain(config.config_path.as_deref().map(|p| (hash(p), p)))
        .chain(
            config
                .profile_config_paths
                .iter()
                .map(|p| (hash(p), p.as_path())),
        )
        .chain(
            config
                .extension_manifest_paths
                .iter()
                .flat_map(|p| crate::config_sources::config_file_ids(p)),
        )
        .chain(layer_paths.iter().map(|p| (hash(p), p.as_path())));
    let matched = crate::config_sources::bind_source_candidates(
        &mut source_context,
        err.source_info(),
        candidates,
    );

    let mut builder = resource_error_diagnostic(&err);
    if let Some(path) = matched
        && path != doc_source
    {
        builder = builder.add_info(format!(
            "This `resources` entry is inherited from `{}`, not declared in `{}`.",
            path.display(),
            doc_source.display()
        ));
    }
    crate::error::ParseError::new(vec![builder.build()], source_context)
}

/// Project-level variant of [`resource_error_to_parse_error`]
/// (bd-p86nlm92): `project.resources` entries can be contributed by
/// an extension (`contributes.metadata.project.resources`), so the
/// error's SourceInfo may point into an `_extension.yml` rather than
/// the project's `_quarto.yml`. The right file is chosen by FileId
/// match via [`crate::config_sources::bind_config_source`]; when the
/// pattern comes from an extension manifest, an info line says so.
/// No match ⇒ span-less degradation, never a wrong span.
pub fn resource_error_to_config_parse_error(
    err: ResourceError,
    config: &crate::project::ProjectConfig,
) -> crate::error::ParseError {
    use quarto_source_map::SourceContext;

    let mut source_context = SourceContext::new();
    let candidates = config
        .config_path
        .as_deref()
        .into_iter()
        .chain(config.profile_config_paths.iter().map(PathBuf::as_path))
        .chain(config.extension_manifest_paths.iter().map(PathBuf::as_path));
    let matched = crate::config_sources::bind_config_source(
        &mut source_context,
        err.source_info(),
        candidates,
    );

    let mut builder = resource_error_diagnostic(&err);
    if let Some(path) = matched
        && config.config_path.as_deref() != Some(path)
    {
        builder = builder.add_info(format!(
            "This `resources` entry is contributed by the extension manifest `{}` \
             (`contributes.metadata.project`), not by your project configuration file.",
            path.display()
        ));
    }
    crate::error::ParseError::new(vec![builder.build()], source_context)
}

/// Diagnostic-aware variant of [`collect_static_resources`]. Same
/// result on success; on error returns a fully-rendered
/// [`crate::error::ParseError`] with the YAML span attached.
///
/// Splits the project-level and per-document calls so each error can
/// be attributed to the right source file (`_quarto.yml` vs. the
/// declaring `.qmd`).
pub fn collect_static_resources_with_diagnostics(
    project: &crate::project::ProjectContext,
    index: &crate::project::index::ProjectIndex,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
    diagnostics: &mut Vec<quarto_error_reporting::DiagnosticMessage>,
) -> Result<Vec<ResolvedResource>, crate::error::ParseError> {
    let project_root = &project.dir;
    let mut out = Vec::new();

    // Project-level. Errors point into the config file that declared
    // the pattern — `_quarto.yml` or a contributing extension's
    // `_extension.yml` (bd-p86nlm92).
    if let Err(e) = (|| -> Result<(), ResourceError> {
        let resolution =
            resolve_resource_patterns(project_root, project_root, &project.config.resources)?;
        out.extend(expand_resolved_reporting(
            project_root,
            &resolution.globs,
            &resolution.sources,
            runtime,
            diagnostics,
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )?);
        Ok(())
    })() {
        return Err(resource_error_to_config_parse_error(e, &project.config));
    }

    // Document-level. Errors point into the doc that declared the
    // bad pattern.
    for profile in index.profiles() {
        let doc_source_abs = if profile.source_path.is_absolute() {
            profile.source_path.clone()
        } else {
            project_root.join(&profile.source_path)
        };

        // Patterns resolution rejected are reported every render,
        // from the profile (cached or not), against the document
        // that declared them.
        if let Some(rejected) = profile.rejected_resources.first() {
            return Err(resource_error_to_doc_parse_error(
                rejected.clone().into_error(project_root),
                &doc_source_abs,
                project,
                runtime,
            ));
        }
        if profile.resource_globs.is_empty() {
            continue;
        }

        if let Err(e) = (|| -> Result<(), ResourceError> {
            out.extend(expand_resolved_reporting(
                project_root,
                &profile.resource_globs,
                &profile.resource_glob_sources,
                runtime,
                diagnostics,
                || ResourceOrigin::DocumentMetadata {
                    source: doc_source_abs.clone(),
                },
                ResourceScope::Page {
                    source: doc_source_abs.clone(),
                },
            )?);
            Ok(())
        })() {
            return Err(resource_error_to_doc_parse_error(
                e,
                &doc_source_abs,
                project,
                runtime,
            ));
        }
    }

    Ok(out)
}

/// Copy resolved resources into `output_dir`, preserving each entry's
/// project-relative output path. Creates parent directories as
/// needed. Skips entries whose source equals their destination
/// (degenerate case for `output_dir` inside the project), and entries
/// whose destination already got the same source: pages that inherit a
/// `resources:` entry from `_metadata.yml` each contribute one.
#[cfg(not(target_arch = "wasm32"))]
pub fn copy_resources_to_output_dir(
    resources: &[ResolvedResource],
    output_dir: &Path,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> crate::Result<()> {
    let mut copied: std::collections::HashMap<&str, &Path> = std::collections::HashMap::new();
    for entry in resources {
        let previous = copied.insert(&entry.output_relative, &entry.source);
        if previous == Some(entry.source.as_path()) {
            continue;
        }
        let dst = output_dir.join(&entry.output_relative);
        // Source missing? Convert to a clear error before file_copy
        // produces a less-friendly one.
        let exists = runtime.path_exists(&entry.source, None).map_err(|e| {
            crate::error::QuartoError::other(format!(
                "Failed to probe resource '{}': {}",
                entry.source.display(),
                e
            ))
        })?;
        if !exists {
            return Err(crate::error::QuartoError::other(format!(
                "Declared resource '{}' does not exist on disk",
                entry.source.display()
            )));
        }
        if same_canonical_path(&entry.source, &dst) {
            continue;
        }
        if let Some(parent) = dst.parent() {
            runtime.dir_create(parent, true).map_err(|e| {
                crate::error::QuartoError::other(format!(
                    "Failed to create resource output directory '{}': {}",
                    parent.display(),
                    e
                ))
            })?;
        }
        runtime.file_copy(&entry.source, &dst).map_err(|e| {
            crate::error::QuartoError::other(format!(
                "Failed to copy resource {} → {}: {}",
                entry.source.display(),
                dst.display(),
                e
            ))
        })?;
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn same_canonical_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

// ─────────────────────────────────────────────────────────────────────
// Render manifest (Phase 4)
// ─────────────────────────────────────────────────────────────────────

/// One entry in the manifest's `resources` array. Mirrors
/// [`ResolvedResource`] in serializable form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestResource {
    /// Project-relative source path, forward-slash separated.
    pub source: String,
    /// Project-relative output path inside `output_dir`,
    /// forward-slash separated.
    pub output: String,
    /// Where this entry came from. Same enum as
    /// [`ResourceOrigin`], preserved for diagnostics.
    pub origin: ResourceOrigin,
}

/// The shape written to `.quarto/render-manifest.json` after every
/// project render. The canonical input to `quarto publish`.
///
/// Schema is intentionally permissive: extra fields are ignored by
/// consumers, so we can add fields without breaking older `quarto
/// publish` versions. `version` is the schema version, bumped only
/// for breaking changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderManifest {
    pub version: u32,
    /// Project-relative paths of every primary rendered output
    /// (e.g. `index.html`, `posts/foo.html`).
    pub rendered_files: Vec<String>,
    /// Project-relative paths of every resource published with the
    /// site, plus the origin metadata.
    pub resources: Vec<ManifestResource>,
}

impl RenderManifest {
    pub const VERSION: u32 = 1;
    pub const FILENAME: &'static str = ".quarto/render-manifest.json";

    pub fn new(
        project_root: &Path,
        rendered_files: Vec<String>,
        resources: &[ResolvedResource],
    ) -> Self {
        let resources = resources
            .iter()
            .map(|r| ManifestResource {
                source: project_relative_str(&r.source, Some(project_root))
                    .unwrap_or_else(|| r.source.to_string_lossy().replace('\\', "/")),
                output: r.output_relative.clone(),
                origin: r.origin.clone(),
            })
            .collect();
        Self {
            version: Self::VERSION,
            rendered_files,
            resources,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }
}

/// Compute a project-relative path string. If the path can be made
/// relative to `project_root` (and a root was supplied), return that.
/// Otherwise return the absolute string for diagnostics. Always
/// forward-slash separated.
fn project_relative_str(path: &Path, project_root: Option<&Path>) -> Option<String> {
    project_root
        .and_then(|root| path.strip_prefix(root).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
}

/// Write the manifest to `<project_dir>/.quarto/render-manifest.json`.
/// Native-only (the in-browser renderer doesn't have a project dir).
#[cfg(not(target_arch = "wasm32"))]
pub fn write_render_manifest(
    project_dir: &Path,
    manifest: &RenderManifest,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> crate::Result<()> {
    let path = project_dir.join(RenderManifest::FILENAME);
    if let Some(parent) = path.parent() {
        runtime.dir_create(parent, true).map_err(|e| {
            crate::error::QuartoError::other(format!(
                "Failed to create .quarto directory '{}': {}",
                parent.display(),
                e
            ))
        })?;
    }
    let json = manifest.to_json_pretty().map_err(|e| {
        crate::error::QuartoError::other(format!("Failed to serialize render manifest: {}", e))
    })?;
    runtime.file_write(&path, json.as_bytes()).map_err(|e| {
        crate::error::QuartoError::other(format!(
            "Failed to write render manifest '{}': {}",
            path.display(),
            e
        ))
    })?;
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {

    /// Tests exercise the real filesystem (temp dirs), so the native
    /// runtime is the right stand-in; expansion itself never calls
    /// `std::fs` directly.
    fn rt() -> quarto_system_runtime::NativeRuntime {
        quarto_system_runtime::NativeRuntime::new()
    }
    use super::*;
    use quarto_system_runtime::NativeRuntime;
    use tempfile::TempDir;

    fn touch(path: &Path) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(path, b"x").unwrap();
    }

    /// Test helper: build a `RawResourcePattern` with no source info.
    /// Tests that exercise [`expand_patterns`] don't depend on source
    /// info; tests that *do* care construct `RawResourcePattern`
    /// directly with the relevant [`SourceInfo`].
    fn raw(pattern: &str) -> RawResourcePattern {
        RawResourcePattern::without_source(pattern)
    }

    /// Test helper: collect pattern strings out of an extract result,
    /// dropping source info for value-only assertions.
    fn just_patterns(v: &[RawResourcePattern]) -> Vec<String> {
        v.iter().map(|r| r.pattern.clone()).collect()
    }

    #[test]
    fn looks_like_glob_basic() {
        // Metacharacter detection now lives in the shared glob API;
        // `resources:` uses it to decide literal-path vs pattern.
        use crate::glob::has_metacharacters;
        assert!(has_metacharacters("data/*.csv"));
        assert!(has_metacharacters("img/?.png"));
        assert!(has_metacharacters("[ab].txt"));
        assert!(!has_metacharacters("plain.txt"));
        assert!(!has_metacharacters("data/file.csv"));
    }

    #[test]
    fn expand_literal_path() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("a.txt"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("a.txt")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "a.txt");
        assert_eq!(
            resolved[0].source,
            quarto_system_runtime::canonicalize(&root.join("a.txt")).unwrap()
        );
    }

    /// D3: `!` excludes. Before bd-mt7a6uc4 this entry fell through
    /// to the literal-path branch and **aborted the render** with
    /// "Declared resource '<root>/!data/secret.csv' does not exist on
    /// disk" — while still publishing the file it was meant to
    /// exclude (Phase 0 fixture f2b).
    #[test]
    fn negation_excludes_a_glob_match() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("data/public.csv"));
        touch(&root.join("data/secret.csv"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("data/*.csv"), raw("!data/secret.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();

        let rels: Vec<&str> = resolved
            .iter()
            .map(|r| r.output_relative.as_str())
            .collect();
        assert_eq!(rels, vec!["data/public.csv"]);
    }

    #[test]
    fn negation_excludes_from_a_literal_directory() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("data/public.csv"));
        touch(&root.join("data/secret.csv"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("data"), raw("!data/secret.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();

        let rels: Vec<&str> = resolved
            .iter()
            .map(|r| r.output_relative.as_str())
            .collect();
        assert_eq!(rels, vec!["data/public.csv"]);
    }

    #[test]
    fn negation_is_order_independent() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("data/public.csv"));
        touch(&root.join("data/secret.csv"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("!data/secret.csv"), raw("data/*.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();

        let rels: Vec<&str> = resolved
            .iter()
            .map(|r| r.output_relative.as_str())
            .collect();
        assert_eq!(rels, vec!["data/public.csv"]);
    }

    /// A negated pattern can also exclude a whole directory.
    #[test]
    fn negated_directory_excludes_everything_beneath() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("data/keep.csv"));
        touch(&root.join("data/drafts/wip.csv"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("data"), raw("!data/drafts")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();

        let rels: Vec<&str> = resolved
            .iter()
            .map(|r| r.output_relative.as_str())
            .collect();
        assert_eq!(rels, vec!["data/keep.csv"]);
    }

    /// A declared literal that does not exist still resolves to
    /// itself, so the copy step can report it by name. Routing it
    /// through the matcher would have turned a reported mistake into
    /// a silent no-match.
    #[test]
    fn missing_literal_still_resolves_for_the_copy_step_to_report() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("data/absent.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();

        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "data/absent.csv");
    }

    /// An invalid glob is reported against the YAML span it came
    /// from, not a synthetic default (Q-5-2).
    #[test]
    fn invalid_glob_carries_its_source_span() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();

        let err = expand_patterns(
            &root,
            &root,
            &[raw("a**b.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap_err();

        assert!(matches!(err, ResourceError::InvalidGlob { .. }), "{err:?}");
        assert_eq!(err.pattern(), "a**b.csv");
    }

    #[test]
    fn expand_glob() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("data/a.csv"));
        touch(&root.join("data/b.csv"));
        touch(&root.join("data/skip.txt"));

        let mut resolved = expand_patterns(
            &root,
            &root,
            &[raw("data/*.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        resolved.sort_by(|a, b| a.output_relative.cmp(&b.output_relative));
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].output_relative, "data/a.csv");
        assert_eq!(resolved[1].output_relative, "data/b.csv");
    }

    #[test]
    fn glob_skips_directories() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        std::fs::create_dir_all(root.join("data/sub")).unwrap();
        touch(&root.join("data/file.txt"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("data/*")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "data/file.txt");
    }

    #[test]
    fn out_of_project_literal_is_error() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();

        let err = expand_patterns(
            &root,
            &root,
            &[raw("../outside.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap_err();
        assert!(matches!(err, ResourceError::OutOfProject { .. }));
    }

    // === Leading-slash patterns are project-root-relative ===
    //
    // Quarto YAML convention (matching TS Quarto): a `resources:`
    // entry beginning with `/` is anchored at the project root,
    // *not* the filesystem root. See bd-wlza2.

    #[test]
    fn expand_leading_slash_literal_is_project_relative() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("data/a.txt"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("/data/a.txt")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "data/a.txt");
        assert_eq!(
            resolved[0].source,
            quarto_system_runtime::canonicalize(&root.join("data/a.txt")).unwrap()
        );
    }

    #[test]
    fn expand_leading_slash_glob_is_project_relative() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("data/a.csv"));
        touch(&root.join("data/b.csv"));

        let mut resolved = expand_patterns(
            &root,
            &root,
            &[raw("/data/*.csv")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        resolved.sort_by(|a, b| a.output_relative.cmp(&b.output_relative));
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].output_relative, "data/a.csv");
        assert_eq!(resolved[1].output_relative, "data/b.csv");
    }

    #[test]
    fn expand_leading_slash_doc_pattern_anchors_to_project_root_not_doc_dir() {
        // A doc under <root>/posts/ declares "/shared.js" — that's the
        // project-root-relative `<root>/shared.js`, not `<root>/posts/shared.js`.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc_dir = root.join("posts");
        std::fs::create_dir_all(&doc_dir).unwrap();
        touch(&root.join("shared.js"));

        let doc_source = doc_dir.join("foo.qmd");
        let resolved = expand_patterns(
            &root,
            &doc_dir,
            &[raw("/shared.js")],
            &rt(),
            || ResourceOrigin::DocumentMetadata {
                source: doc_source.clone(),
            },
            ResourceScope::Page {
                source: doc_source.clone(),
            },
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "shared.js");
        assert_eq!(
            resolved[0].source,
            quarto_system_runtime::canonicalize(&root.join("shared.js")).unwrap()
        );
    }

    #[test]
    fn engine_report_absolute_path_keeps_filesystem_absolute_semantics() {
        // Regression guard: the leading-`/` normalization is YAML-only.
        // Engine and Lua-filter channels still pass real on-disk
        // absolute paths and must NOT be stripped/reinterpreted.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = root.join("posts/foo.qmd");
        std::fs::create_dir_all(doc.parent().unwrap()).unwrap();
        let supporting = root.join("posts/foo_files/data.png");
        touch(&supporting);

        // `supporting` is filesystem-absolute (e.g. /tmp/.../posts/foo_files/data.png)
        // — the engine channel uses it as-is.
        let mut report = DocumentResourceReport::new();
        let runtime = NativeRuntime::new();
        report.add_engine_files("stub", &doc, &runtime, [supporting.clone()]);

        let resolved = resolve_reported_resources(&root, &report, &rt()).unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].source, supporting);
        assert_eq!(resolved[0].output_relative, "posts/foo_files/data.png");
    }

    // === Directory resources expand recursively ===
    //
    // TS Quarto parity (see external-sources/quarto-cli/src/core/path.ts:269-278):
    // a literal `resources:` entry that resolves to an existing
    // directory is equivalent to the recursive glob `dir/**/*`.
    // Trailing-slash and bare-directory forms are equivalent. See
    // bd-47w7o.

    fn touch_many(root: &Path, rel_paths: &[&str]) {
        for rel in rel_paths {
            touch(&root.join(rel));
        }
    }

    fn sorted_output_relatives(resolved: &[ResolvedResource]) -> Vec<String> {
        let mut v: Vec<String> = resolved.iter().map(|r| r.output_relative.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn expand_literal_directory_recursively_enumerates_files() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch_many(&root, &["demo/a.html", "demo/sub/b.css", "demo/sub/c.png"]);

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("demo")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(
            sorted_output_relatives(&resolved),
            vec![
                "demo/a.html".to_string(),
                "demo/sub/b.css".to_string(),
                "demo/sub/c.png".to_string(),
            ]
        );
    }

    #[test]
    fn expand_literal_directory_with_trailing_slash_works() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch_many(&root, &["demo/a.html", "demo/sub/b.css", "demo/sub/c.png"]);

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("demo/")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(
            sorted_output_relatives(&resolved),
            vec![
                "demo/a.html".to_string(),
                "demo/sub/b.css".to_string(),
                "demo/sub/c.png".to_string(),
            ]
        );
    }

    #[test]
    fn expand_leading_slash_directory_recursively_enumerates_files() {
        // Composes the bd-wlza2 leading-`/` rule with the bd-47w7o
        // directory-expansion rule. Mirrors the quarto-web case:
        // a project-level `"/demo"` entry resolves to a directory,
        // expanded to every file inside.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch_many(&root, &["demo/a.html", "demo/sub/b.css"]);

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("/demo")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(
            sorted_output_relatives(&resolved),
            vec!["demo/a.html".to_string(), "demo/sub/b.css".to_string()]
        );
    }

    #[test]
    fn expand_literal_directory_with_only_empty_subdir_yields_no_resources() {
        // The directory itself and any nested subdirs must NOT appear
        // as resources; only files do. An empty `sub/` produces zero
        // entries.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        std::fs::create_dir_all(root.join("demo/sub")).unwrap();

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("demo")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert!(
            resolved.is_empty(),
            "expected no entries for a directory containing only an empty subdir; got: {:?}",
            sorted_output_relatives(&resolved)
        );
    }

    #[test]
    fn expand_literal_nonexistent_path_returns_single_entry() {
        // Regression: a missing file is NOT silently dropped. Today
        // we hand back the unresolved (lexically-normalized) path; the
        // downstream copy step then surfaces the
        // "does not exist on disk" error to the user.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("missing.txt")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "missing.txt");
    }

    #[test]
    fn expand_literal_file_unchanged_after_directory_support() {
        // Regression for the file case under the same code path that
        // now also handles directories. Mirrors `expand_literal_path`
        // but is placed here so a directory-detect regression doesn't
        // silently break the file case.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        touch(&root.join("a.txt"));

        let resolved = expand_patterns(
            &root,
            &root,
            &[raw("a.txt")],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "a.txt");
        assert_eq!(
            resolved[0].source,
            quarto_system_runtime::canonicalize(&root.join("a.txt")).unwrap()
        );
    }

    #[test]
    fn doc_anchor_resolves_relative_to_doc_dir() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc_dir = root.join("posts");
        std::fs::create_dir_all(&doc_dir).unwrap();
        touch(&doc_dir.join("data/extra.html"));

        let doc_source = doc_dir.join("foo.qmd");
        let resolved = expand_patterns(
            &root,
            &doc_dir,
            &[raw("data/extra.html")],
            &rt(),
            || ResourceOrigin::DocumentMetadata {
                source: doc_source.clone(),
            },
            ResourceScope::Page {
                source: doc_source.clone(),
            },
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "posts/data/extra.html");
    }

    #[test]
    fn extract_patterns_scalar() {
        use quarto_pandoc_types::ConfigValue;
        let scalar = ConfigValue::from_path(&["resources"], "x.txt");
        assert_eq!(
            just_patterns(&extract_resource_patterns(&scalar, &["resources"])),
            vec!["x.txt".to_string()]
        );
    }

    #[test]
    fn extract_patterns_nested_path() {
        use quarto_pandoc_types::ConfigValue;
        let cv = ConfigValue::from_path(&["project", "resources"], "x.txt");
        assert_eq!(
            just_patterns(&extract_resource_patterns(&cv, &["project", "resources"])),
            vec!["x.txt".to_string()]
        );
        // missing
        assert!(extract_resource_patterns(&cv, &["project", "missing"]).is_empty());
    }

    // === bd-c1et2: source_info preservation ===

    fn synthetic_source_info(start: usize, end: usize) -> SourceInfo {
        SourceInfo::Original {
            file_id: quarto_source_map::FileId(42),
            start_offset: start,
            end_offset: end,
        }
    }

    #[test]
    fn extract_resource_patterns_preserves_source_info_per_array_item() {
        // Given a `resources:` array of two scalars with distinct
        // SourceInfo, extract_resource_patterns must keep each
        // scalar's source location alongside its pattern.
        use quarto_pandoc_types::ConfigValue;
        use quarto_pandoc_types::config_value::ConfigMapEntry;

        let si_first = synthetic_source_info(100, 110);
        let si_second = synthetic_source_info(200, 215);
        let array = ConfigValue::new_array(
            vec![
                ConfigValue::new_string("first.txt", si_first.clone()),
                ConfigValue::new_string("second.txt", si_second.clone()),
            ],
            SourceInfo::for_test(),
        );
        let outer = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "resources".into(),
                key_source: SourceInfo::for_test(),
                value: array,
            }],
            SourceInfo::for_test(),
        );

        let extracted = extract_resource_patterns(&outer, &["resources"]);
        assert_eq!(extracted.len(), 2);
        assert_eq!(extracted[0].pattern, "first.txt");
        assert_eq!(extracted[0].source_info, si_first);
        assert_eq!(extracted[1].pattern, "second.txt");
        assert_eq!(extracted[1].source_info, si_second);
    }

    #[test]
    fn extract_resource_patterns_preserves_source_info_for_scalar_shorthand() {
        // Single-scalar shorthand: `resources: x.txt` — the scalar's
        // own SourceInfo should be on the lone returned entry.
        use quarto_pandoc_types::ConfigValue;
        use quarto_pandoc_types::config_value::ConfigMapEntry;

        let si = synthetic_source_info(50, 56);
        let scalar = ConfigValue::new_string("x.txt", si.clone());
        let outer = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "resources".into(),
                key_source: SourceInfo::for_test(),
                value: scalar,
            }],
            SourceInfo::for_test(),
        );

        let extracted = extract_resource_patterns(&outer, &["resources"]);
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].pattern, "x.txt");
        assert_eq!(extracted[0].source_info, si);
    }

    #[test]
    fn resource_error_codes_are_registered_in_catalog() {
        // Belt-and-braces: every code emitted by
        // `resource_error_to_parse_error` should be findable in the
        // shared error catalog. If a future change adds a new variant
        // and forgets to register a code, this test fails loudly.
        // Query the catalog data directly (the codes live in
        // `quarto-error-catalog` now, not in `quarto-error-reporting`).
        for code in ["Q-5-1", "Q-5-2", "Q-5-3"] {
            let info = quarto_error_catalog::ERROR_CATALOG.get(code);
            assert!(
                info.is_some(),
                "code {} is not registered in error_catalog.json",
                code
            );
            assert_eq!(
                info.unwrap().subsystem,
                "project",
                "code {} should be under the 'project' subsystem",
                code
            );
        }
    }

    #[test]
    fn out_of_project_error_renders_as_diagnostic_with_yaml_span() {
        // T3: end-to-end through the diagnostic helper. Given an
        // out-of-project pattern with a real YAML file on disk:
        // - the resulting ParseError carries the SourceInfo
        // - rendered text contains the title, the Q-RSC-1 code, the
        //   leading-`/` hint, *and* an Ariadne span showing the
        //   exact YAML line.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let yaml_path = root.join("_quarto.yml");
        // Hand-crafted contents so we can compute the byte offsets
        // pointed to by the SourceInfo. The pattern lives on line 2,
        // and spans the quoted string excluding the dash/space prefix.
        let contents = "resources:\n  - \"../escape.csv\"\n";
        std::fs::write(&yaml_path, contents).unwrap();

        // Compute a SourceInfo for the pattern scalar. Hash the YAML
        // filename the same way `quarto_yaml::parse_file` does so the
        // diagnostic helper can look it up by FileId.
        let filename = yaml_path.to_string_lossy().to_string();
        let file_id = {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            let mut hasher = DefaultHasher::new();
            filename.hash(&mut hasher);
            quarto_source_map::FileId(hasher.finish() as usize)
        };
        let pattern_start = contents.find("\"../escape.csv\"").unwrap();
        let pattern_end = pattern_start + "\"../escape.csv\"".len();
        let si = SourceInfo::Original {
            file_id,
            start_offset: pattern_start,
            end_offset: pattern_end,
        };

        let err = expand_patterns(
            &root,
            &root,
            &[RawResourcePattern::new("../escape.csv", si.clone())],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap_err();

        let config = crate::project::ProjectConfig {
            config_path: Some(yaml_path.clone()),
            ..Default::default()
        };
        let parse_err = resource_error_to_config_parse_error(err, &config);
        assert_eq!(parse_err.diagnostics.len(), 1);
        let d = &parse_err.diagnostics[0];
        assert_eq!(d.code.as_deref(), Some("Q-5-1"));
        assert!(
            d.title.as_str().contains("outside the project root"),
            "title was: {}",
            d.title.as_str()
        );
        assert_eq!(d.location.as_ref(), Some(&si));

        // Render to text WITHOUT hyperlinks so the snapshot is
        // path-independent. The Ariadne snippet should at least
        // include the pattern text and the leading-`/` info hint.
        let opts = quarto_error_reporting::TextRenderOptions::default().hyperlinks(false);
        let rendered = d.to_text_with_options(Some(&parse_err.source_context), &opts);
        assert!(
            rendered.contains("Q-5-1"),
            "rendered output missing code Q-5-1:\n{}",
            rendered
        );
        assert!(
            rendered.contains("../escape.csv"),
            "rendered output missing pattern:\n{}",
            rendered
        );
        assert!(
            rendered.contains("project-root-relative"),
            "rendered output missing leading-/ info hint:\n{}",
            rendered
        );
    }

    #[test]
    fn expand_patterns_out_of_project_error_carries_source_info() {
        // T2: when expand_patterns rejects a pattern that escapes the
        // project root, the resulting ResourceError carries the
        // SourceInfo we passed in via RawResourcePattern. The
        // orchestrator's diagnostic-rendering path reads this back.
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let si = synthetic_source_info(300, 314);

        let err = expand_patterns(
            &root,
            &root,
            &[RawResourcePattern::new("../escape.csv", si.clone())],
            &rt(),
            || ResourceOrigin::ProjectMetadata,
            ResourceScope::Project,
        )
        .unwrap_err();

        match &err {
            ResourceError::OutOfProject {
                pattern,
                source_info,
                ..
            } => {
                assert_eq!(pattern, "../escape.csv");
                assert_eq!(source_info, &si);
            }
            other => panic!("expected OutOfProject, got {:?}", other),
        }
        // Accessor method also surfaces the same SourceInfo.
        assert_eq!(err.source_info(), &si);
        assert_eq!(err.pattern(), "../escape.csv");
    }

    // === DocumentResourceReport / resolve_reported_resources ===

    #[test]
    fn resolve_engine_report_absolute_paths() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = root.join("posts/foo.qmd");
        std::fs::create_dir_all(doc.parent().unwrap()).unwrap();
        let supporting = root.join("posts/foo_files/figure-html/cell-1.png");
        touch(&supporting);

        let mut report = DocumentResourceReport::new();
        let runtime = NativeRuntime::new();
        report.add_engine_files("knitr", &doc, &runtime, [supporting.clone()]);

        let resolved = resolve_reported_resources(&root, &report, &rt()).unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].source, supporting);
        assert_eq!(
            resolved[0].output_relative,
            "posts/foo_files/figure-html/cell-1.png"
        );
        assert!(matches!(
            resolved[0].origin,
            ResourceOrigin::Engine { ref engine, .. } if engine == "knitr"
        ));
    }

    #[test]
    fn resolve_engine_report_relative_paths_anchored_at_doc_dir() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = root.join("posts/foo.qmd");
        std::fs::create_dir_all(doc.parent().unwrap()).unwrap();
        let supporting = root.join("posts/extras/data.csv");
        touch(&supporting);

        let mut report = DocumentResourceReport::new();
        let runtime = NativeRuntime::new();
        report.add_engine_files(
            "stub",
            &doc,
            &runtime,
            [PathBuf::from("extras/data.csv")], // relative
        );

        let resolved = resolve_reported_resources(&root, &report, &rt()).unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].output_relative, "posts/extras/data.csv");
    }

    #[test]
    fn resolve_lua_filter_report_carries_origin() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = root.join("a.qmd");
        let supporting = root.join("from-filter.txt");
        touch(&supporting);

        let mut report = DocumentResourceReport::new();
        report.add_lua_filter_files(&doc, [supporting.clone()]);

        let resolved = resolve_reported_resources(&root, &report, &rt()).unwrap();
        assert_eq!(resolved.len(), 1);
        assert!(matches!(
            resolved[0].origin,
            ResourceOrigin::LuaFilter { ref source } if source == &doc
        ));
    }

    #[test]
    fn resolve_engine_report_out_of_project_errors() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = root.join("a.qmd");

        let mut report = DocumentResourceReport::new();
        let runtime = NativeRuntime::new();
        report.add_engine_files("stub", &doc, &runtime, [PathBuf::from("../escape.csv")]);

        let err = resolve_reported_resources(&root, &report, &rt()).unwrap_err();
        assert!(matches!(err, ResourceError::OutOfProject { .. }));
    }

    // === Directory supporting entries expand into their contained files ===
    //
    // julia-engine (a faithful Q1 port) reports its supporting entry as a
    // whole `<stem>_files` DIRECTORY (Q1's `supporting: [dir]` convention),
    // not individual files. `DocumentResourceReport` is file-only —
    // `resolve_reported_resources` never walks directories, and
    // `copy_resources_to_output_dir` calls `SystemRuntime::file_copy` on
    // each resolved entry, which errors on a directory source ("the source
    // path is neither a regular file nor a symlink"). `add_engine_files`
    // must expand any reported directory into its contained files
    // (recursively) at report time so the report — and everything
    // downstream — stays file-only. bd-677297ca.
    #[test]
    fn add_engine_files_expands_supporting_directory_into_contained_files() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = root.join("plot.qmd");
        // Nested two levels deep, mirroring julia-engine's real layout:
        // plot_files/figure-html/cell-1.png.
        let nested_file = root.join("plot_files/figure-html/cell-1.png");
        touch(&nested_file);
        // A second file directly inside the reported dir (one level deep)
        // so the walk is proven to collect files at multiple depths, not
        // just the deepest one.
        let shallow_file = root.join("plot_files/direct.txt");
        touch(&shallow_file);

        let mut report = DocumentResourceReport::new();
        let runtime = NativeRuntime::new();
        // The engine reports the DIRECTORY, not the files inside it —
        // this is julia-engine's actual `supporting_files` shape.
        report.add_engine_files(
            "julia",
            &doc,
            &runtime,
            [PathBuf::from("plot_files")], // relative dir, anchored at doc_dir
        );

        let mut raw_paths: Vec<PathBuf> =
            report.entries.iter().map(|e| e.raw_path.clone()).collect();
        raw_paths.sort();
        assert_eq!(
            raw_paths,
            vec![shallow_file.clone(), nested_file.clone()],
            "the reported directory must be expanded into its contained \
             FILES, not kept as a single directory entry"
        );
        for entry in &report.entries {
            assert!(
                matches!(
                    &entry.origin,
                    ResourceOrigin::Engine { engine, source } if engine == "julia" && source == &doc
                ),
                "expanded entries must keep the originating engine + doc source"
            );
        }

        // And resolution must succeed end-to-end (this is exactly what
        // previously failed downstream in copy_resources_to_output_dir).
        let resolved = resolve_reported_resources(&root, &report, &rt()).unwrap();
        let mut resolved_relatives: Vec<String> =
            resolved.iter().map(|r| r.output_relative.clone()).collect();
        resolved_relatives.sort();
        assert_eq!(
            resolved_relatives,
            vec![
                "plot_files/direct.txt".to_string(),
                "plot_files/figure-html/cell-1.png".to_string(),
            ]
        );
    }

    // === Symlink-cycle guard (Minor finding, 4H review) ===
    //
    // `NativeRuntime::is_dir` follows symlinks, and the explicit-stack walk
    // above has no visited-set: a cyclic symlink inside an engine-reported
    // supporting dir (e.g. a symlink that points back at its own parent
    // directory) makes `dir_list` keep re-listing the same directory
    // forever. Guarded by canonicalizing each directory before pushing it
    // onto the walk stack and skipping any directory already visited.

    /// Create a self-referencing symlink `dir/cycle -> dir`: walking into
    /// `dir/cycle` lists `dir`'s own contents again (including `cycle`
    /// itself), which is exactly the shape that makes a naive explicit-stack
    /// walk loop forever.
    #[cfg(unix)]
    fn make_self_referencing_symlink(dir: &Path) {
        std::os::unix::fs::symlink(dir, dir.join("cycle")).unwrap();
    }

    /// No-op on non-unix: creating directory symlinks typically requires
    /// elevated privileges on Windows, so the cyclic-walk fixture is
    /// unix-only (`.claude/rules/cross-platform.md`). The test below
    /// degrades to a plain (non-cyclic) walk there, which still exercises
    /// `add_engine_files` without proving the guard — the guard itself is
    /// exercised on unix CI/dev machines.
    #[cfg(not(unix))]
    fn make_self_referencing_symlink(_dir: &Path) {}

    #[test]
    fn add_engine_files_terminates_on_self_referencing_symlink_cycle() {
        let temp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = root.join("plot.qmd");
        let supporting_dir = root.join("plot_files");
        std::fs::create_dir_all(&supporting_dir).unwrap();
        // A real file, so we can prove the walk still finds real content
        // despite the cycle.
        let real_file = supporting_dir.join("cell-1.png");
        touch(&real_file);
        make_self_referencing_symlink(&supporting_dir);

        // Run the walk on a background thread and bound the wait: an
        // unguarded walk loops forever on the cycle (proven RED below), so
        // we must not let a regression hang the whole test process.
        let (tx, rx) = std::sync::mpsc::channel();
        let doc_for_thread = doc.clone();
        std::thread::spawn(move || {
            let runtime = NativeRuntime::new();
            let mut report = DocumentResourceReport::new();
            report.add_engine_files(
                "julia",
                &doc_for_thread,
                &runtime,
                [PathBuf::from("plot_files")],
            );
            // Ignore send errors: if the receiver already timed out and
            // dropped, there's nothing left to report to.
            let _ = tx.send(report);
        });

        let report = rx.recv_timeout(std::time::Duration::from_secs(5)).expect(
            "add_engine_files must terminate within 5s even with a \
                 cyclic symlink in the reported supporting directory \
                 (symlink-cycle guard regression — see bd-677297ca follow-up)",
        );

        let raw_paths: Vec<PathBuf> = report.entries.iter().map(|e| e.raw_path.clone()).collect();
        #[cfg(unix)]
        assert_eq!(
            raw_paths,
            vec![real_file],
            "the walk must collect the real file and must NOT recurse into \
             the self-referencing symlink"
        );
        #[cfg(not(unix))]
        {
            // No cycle was created on this platform; just confirm the real
            // file is still found.
            assert_eq!(raw_paths, vec![real_file]);
        }
    }
}
