/*
 * render.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Render command implementation
 */

//! Render command implementation.
//!
//! This module implements the `quarto render` command, which renders
//! QMD files to various output formats.
//!
//! The actual render logic is in `quarto_core::render_to_file`. This module
//! handles CLI-specific concerns: argument parsing, console output, target
//! classification, and `--clean-cache` execution.
//!
//! ## Phase 8.4 surface
//!
//! - [`classify_inputs`] turns raw CLI argument strings into a
//!   [`RenderTarget`] (Mode A / Mode B / single-doc / error). Pure
//!   over a `&dyn SystemRuntime`, easy to unit-test.
//! - [`run_clean_cache`] wipes the Pass-1 profile cache and the
//!   nav-config-hash sentinel before a render. No-op if the runtime
//!   has no cache directory configured.
//! - [`render_summary_line`] computes the trailing
//!   `"N of M rendered"` line, suppressed for single-file renders.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use tracing::info;

use quarto_core::attribution::AttributionMode;
use quarto_core::project::ProjectKind;
use quarto_core::project::orchestrator::{
    DiagnosticCounts, ProjectPipeline, RenderMode, project_type_for,
};
use quarto_core::project::render_scripts;
use quarto_core::{Format, ProjectContext, QuartoError, RenderToFileOptions};
use quarto_util::output_style::StreamStyle;

use crate::commands::terminal_style::{stderr_text_options, text_render_options};
use quarto_error_reporting::{
    CoalescedDiagnostic, DiagnosticMessage, DiagnosticMessageBuilder, JsonDiagnostic,
    JsonPass1Failure, TextRenderOptions, diagnostic_to_json_with_options, with_source_file,
};
use quarto_source_map::SourceContext;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// The first render of a `q2 preview --static` session
/// (bd-static-first-page-rgtdljr8): the one page the browser is about to
/// ask for, so that it can be shown while the rest of the project
/// renders. The page is rendered alone, without the pages that depend
/// on it, which leaves the output directory incomplete: the caller
/// renders the whole project right afterwards.
///
/// Which page that is can only be decided once the project is
/// discovered, so the render decides ([`first_page_of`]), and it renders
/// the whole project after all when one page first would be no gain or
/// not safe. The report's [`RenderTarget`] says which happened.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FirstPage {
    /// The page the session was started on. `None` is the page `/`
    /// shows: the project's root `index`, else its first file.
    pub requested: Option<PathBuf>,
}

/// The page a [`FirstPage`] render renders alone, or `None` to render
/// the whole project:
///
/// - a project with render scripts, when they run (`run_scripts`): they
///   run once per render, and the full render that follows would run
///   them a second time;
/// - a book or a manuscript, whose pages are not rendered one by one;
/// - a requested page that is not an input of the project;
/// - a project of one page.
fn first_page_of(
    project: &ProjectContext,
    first: &FirstPage,
    run_scripts: bool,
) -> Option<PathBuf> {
    let has_scripts = !project.config.pre_render_scripts.is_empty()
        || !project.config.post_render_scripts.is_empty();
    if run_scripts && has_scripts {
        return None;
    }
    if !matches!(
        project.project_kind(),
        ProjectKind::Website | ProjectKind::Default
    ) {
        return None;
    }
    if project.files.len() < 2 {
        return None;
    }
    let mut inputs = project.files.iter().map(|f| &f.input);
    match &first.requested {
        Some(page) => inputs.find(|input| *input == page).cloned(),
        None => inputs
            .clone()
            .find(|input| {
                input.parent() == Some(project.dir.as_path())
                    && input.file_stem().is_some_and(|stem| stem == "index")
            })
            .or_else(|| inputs.next())
            .cloned(),
    }
}

/// Arguments for the render command.
#[derive(Debug, Default, Clone)]
pub struct RenderArgs {
    /// Input paths (zero or more). Each is a `.qmd` file, a
    /// directory, or (after the shell has expanded it) the result of
    /// a glob. An empty `inputs` means "render the project rooted at
    /// the current working directory."
    pub inputs: Vec<String>,
    /// Output format.
    pub to: Option<String>,
    /// Output file path.
    pub output: Option<String>,
    /// Output directory.
    pub output_dir: Option<String>,
    /// Wipe the Pass-1 profile cache (`<project>/.quarto/cache/profiles/`)
    /// and the `nav-config-hash` sentinel before rendering. The `sass/`
    /// namespace is preserved.
    pub clean_cache: bool,
    /// Suppress console output.
    pub quiet: bool,
    /// Replay engine output from a recorded trace file instead of
    /// running the real engine (bd-45yw). When `Some`, the path is
    /// loaded via `quarto_trace::read::read_trace` and the recorded
    /// `EngineCapture` is plumbed through `RenderToFileOptions`.
    /// Falls through to the `QUARTO_REPLAY` env var if `None`.
    pub replay: Option<String>,
    /// Leave intermediate files in place (`keep-md: true` for every format, and for TeX output
    /// `keep-tex: true` and `latex-clean: false`; see [`debug_overlay_args`]).
    pub debug: bool,
    /// Resolved attribution mode from the `--attribution=<value>`
    /// flag. `None` means "absent — defer to YAML." Phase 3c.
    pub attribution: Option<AttributionMode>,
    /// Emit diagnostics as NDJSON on stderr instead of human-readable
    /// ariadne text (bd-iey8o). Each emitted line carries a `$schema`
    /// field; the schema docs live in the `schemas/` directory of the
    /// external `quarto-error-reporting` crate. Exit codes are
    /// unchanged.
    pub json_errors: bool,
    /// Stop rendering as soon as the first per-document error occurs
    /// (Pass-1 or Pass-2), instead of best-effort rendering everything.
    /// Threaded into the orchestrator via
    /// [`ProjectPipeline::with_fail_fast`]. Useful for an iterative
    /// fix loop. Exit code is unchanged (any failure → non-zero).
    pub fail_fast: bool,
    /// Treat warnings as errors (bd-yjs54ptg, GH #220). Warning
    /// diagnostics are promoted to error severity on the completed
    /// [`ProjectRenderSummary`](quarto_core::project::orchestrator::ProjectRenderSummary)
    /// before anything is printed, so the text path, `--json-errors`,
    /// the counts clause, and the exit code all see errors. The render
    /// itself is unaffected: everything still renders, then the
    /// command fails. Orthogonal to `fail_fast`, which keeps meaning
    /// "stop at first *failure*" — a promoted warning does not stop
    /// the render.
    pub strict: bool,
    /// Skip the project's `pre-render` / `post-render` scripts
    /// (bd-w348iu63). The render itself is unaffected.
    pub no_render_scripts: bool,
    /// `--profile` values (comma-separated or repeated). Non-empty
    /// replaces `QUARTO_PROFILE` entirely; empty means "not given"
    /// (bd-fu16z22k). See
    /// [`quarto_core::project::project_profile::cli_selection`].
    pub profile: Vec<String>,
    /// Which documents may execute code (bd-sl79jjiq). `q2 render`
    /// always uses the default (`All`); `q2 preview --static` narrows
    /// it to the pages being viewed. Not a CLI flag.
    pub execution_policy: quarto_core::engine::ExecutionPolicy,
    /// Who the render is for (bd-2hy80x1j). `q2 render` uses the
    /// default (`Reading`, so `draft-mode` applies); `q2 preview
    /// --static` is an authoring view and shows every draft. Not a CLI
    /// flag.
    pub audience: quarto_core::project::drafts::RenderAudience,
    /// Where a website render leaves its search build instead of running
    /// it (bd-static-first-page-rgtdljr8). `q2 render` leaves this
    /// `None` and builds the index before returning; `q2 preview
    /// --static` serves the pages first and runs the job behind them.
    /// Not a CLI flag.
    pub deferred_search: Option<quarto_core::project::search::DeferredSearch>,
    /// Render one page of the project named by `inputs` instead of all
    /// of it, when the project has one worth rendering alone: see
    /// [`FirstPage`]. Not a CLI flag.
    pub first_page: Option<FirstPage>,
    /// `-M/--metadata KEY:VALUE` arguments, unparsed. Parsed by
    /// [`quarto_core::metadata_flag`] into the render's runtime overlay.
    pub metadata: Vec<String>,
    /// `--dry-run` (bd-render-dry-run-dyiq7d08): stop after Pass 1 and
    /// the project's `pre_render` hook, report every diagnostic, write
    /// nothing. Skips `pre-render` / `post-render` scripts. See
    /// [`ProjectPipeline::with_dry_run`].
    pub dry_run: bool,
    /// The global `-v` count. Read only by `--dry-run`, which lists the
    /// files a render would produce when it is at least 1.
    pub verbose: u8,
}

impl RenderArgs {
    /// Whether non-diagnostic console output is suppressed: progress
    /// lines, engine progress, and render-script chatter. `--quiet`
    /// asks for that directly; `--json-errors` implies it, because its
    /// stderr is reserved for NDJSON a consumer must be able to parse
    /// line by line (bd-gnw9asuo).
    pub fn console_quiet(&self) -> bool {
        self.quiet || self.json_errors
    }
}

/// What to render after argument classification.
///
/// Produced by [`classify_inputs`]; consumed by [`execute`] to pick a
/// dispatch path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderTarget {
    /// A single `.qmd` file with no surrounding `_quarto.yml`. Falls
    /// through to the existing single-document render path.
    SingleDoc(PathBuf),
    /// Render the entire project rooted at `project_dir` (Mode A in
    /// the Phase 8 vocabulary).
    FullProject { project_dir: PathBuf },
    /// Render exactly `targets` inside `project_dir` (Mode B). Each
    /// path in `targets` is absolute and corresponds to a member of
    /// the project's render-list-filtered file list.
    Subset {
        project_dir: PathBuf,
        targets: Vec<PathBuf>,
    },
}

/// Errors surfaced by [`classify_inputs`].
///
/// Each variant carries enough structured context that the CLI layer
/// can format a clear, actionable message. Tests pin the variants
/// rather than the rendered strings.
#[derive(Debug)]
pub enum DispatchError {
    /// One of the input paths does not exist on disk.
    PathNotFound(PathBuf),
    /// No path arguments were provided and the cwd is not a project
    /// (no `_quarto.yml` found walking upward). The user has to name
    /// at least one file.
    NoInputAndNoProject(PathBuf),
    /// More than one input was provided and none are inside a
    /// `_quarto.yml`-rooted project. We require "one project per
    /// render" — see Phase 8.4 design log.
    MultiArgNonProject,
    /// Inputs resolved to two different project roots. We render one
    /// project at a time.
    MultiProjectArgs { first: PathBuf, second: PathBuf },
    /// An explicit `.qmd` argument is excluded from the project's
    /// render list (`project.render` glob match, or excluded by the
    /// underscore/hidden/README rules in [`discover_project_files`]).
    NotInRenderList { path: PathBuf, project_dir: PathBuf },
    /// A directory or glob argument expanded to zero renderable files
    /// after the project's render list is applied.
    NoRenderableMatches { path: PathBuf },
    /// Project discovery failed with a structured parse diagnostic
    /// (e.g. an invalid `_quarto.yml`, or Q-5-17 unknown
    /// `project.type`). Kept structured (bd-y56u1gl7) so the text
    /// path can print the rendered diagnostic bare and the
    /// `--json-errors` path can emit the real per-diagnostic codes
    /// and locations instead of a stringified Q-7-8 envelope.
    DiscoverParse(quarto_core::ParseError),
    /// Project discovery failed for unrelated, unstructured reasons
    /// (I/O error, etc.).
    Discover(String),
}

/// Convert a discovery-stage [`QuartoError`] into a
/// [`DispatchError`], preserving structured diagnostics
/// (bd-y56u1gl7). Used at the `ProjectContext::discover` call
/// sites; runtime-level errors (`path_exists`, `canonicalize`,
/// `is_dir`) are not `QuartoError`s and keep the plain
/// `Discover(String)` mapping.
fn discover_error(e: QuartoError) -> DispatchError {
    match e {
        QuartoError::Parse(pe) => DispatchError::DiscoverParse(pe),
        other => DispatchError::Discover(other.to_string()),
    }
}

impl std::fmt::Display for DispatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DispatchError::PathNotFound(p) => {
                write!(f, "Input path does not exist: {}", p.display())
            }
            DispatchError::NoInputAndNoProject(cwd) => write!(
                f,
                "No input given and no `_quarto.yml` found at or above {}",
                cwd.display()
            ),
            DispatchError::MultiArgNonProject => write!(
                f,
                "Multiple input paths require a project (a `_quarto.yml` rooted directory). \
                 To render a single standalone file, pass exactly one path."
            ),
            DispatchError::MultiProjectArgs { first, second } => write!(
                f,
                "Input paths span more than one project: {} and {}. \
                 Render one project at a time.",
                first.display(),
                second.display()
            ),
            DispatchError::NotInRenderList { path, project_dir } => write!(
                f,
                "{} is excluded from the render list of project {} ({}).",
                path.display(),
                project_dir.display(),
                render_list_exclusion_hint(path),
            ),
            DispatchError::NoRenderableMatches { path } => {
                write!(f, "No renderable source files matched: {}", path.display())
            }
            // The rendered ParseError is self-describing (it opens
            // with its own `Error: [Q-N-M]` header) — no prefix.
            DispatchError::DiscoverParse(pe) => write!(f, "{pe}"),
            DispatchError::Discover(msg) => write!(f, "Project discovery failed: {msg}"),
        }
    }
}

impl std::error::Error for DispatchError {}

/// Why is this input outside the render list, and what should the
/// user do about it? For `.md` inputs the overwhelmingly likely
/// cause is the opt-in policy (bd-6d2wj4zp) — `.md` renders only
/// when a `project.render` pattern matches it — so the generic
/// underscore/hidden advice would mislead. Shared by the
/// [`DispatchError`] `Display` impl and the `Q-7-6` diagnostic.
fn render_list_exclusion_hint(path: &std::path::Path) -> &'static str {
    if path.extension().and_then(|e| e.to_str()) == Some("md") {
        "`.md` files render only when matched by a `project.render` pattern \
         such as `\"**/*.md\"` in `_quarto.yml`"
    } else {
        "check `project.render` in `_quarto.yml` and the underscore/hidden \
         file conventions"
    }
}

/// Classify CLI input strings into a [`RenderTarget`].
///
/// `cwd` is the working directory the CLI was invoked from. When
/// `inputs` is empty, project discovery starts there. When `inputs`
/// is non-empty, each is resolved relative to `cwd` and canonicalized
/// before further processing.
///
/// The function is pure over the runtime — no global state, no cache
/// or output writes. All filesystem access goes through `runtime`.
pub fn classify_inputs(
    inputs: &[String],
    cwd: &Path,
    runtime: &dyn SystemRuntime,
    profile_selection: Option<&[String]>,
) -> std::result::Result<RenderTarget, DispatchError> {
    if inputs.is_empty() {
        return classify_no_inputs(cwd, runtime, profile_selection);
    }

    // Step 1: canonicalize each input and verify it exists.
    let resolved: Vec<PathBuf> = inputs
        .iter()
        .map(|s| {
            let p = path_relative_to(s, cwd);
            let exists = runtime
                .path_exists(&p, None)
                .map_err(|e| DispatchError::Discover(e.to_string()))?;
            if !exists {
                return Err(DispatchError::PathNotFound(p));
            }
            runtime
                .canonicalize(&p)
                .map_err(|e| DispatchError::Discover(e.to_string()))
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;

    // Step 2: discover each input's project root and verify uniformity.
    // For each input, walk up looking for `_quarto.yml`. None ⇒ no
    // project. We require all inputs to either share one project, or
    // (single-arg case) sit alone outside any project.
    let mut shared_project: Option<PathBuf> = None;
    let mut any_outside_project = false;
    for r in &resolved {
        let ctx = ProjectContext::discover_with_profile(r, runtime, profile_selection)
            .map_err(discover_error)?;
        // `is_single_file` only fires for *file* inputs with no
        // surrounding `_quarto.yml`. A *directory* input never trips
        // it, even when no config exists — so we re-check the
        // filesystem for a real project marker.
        if !is_real_project(&ctx, runtime) {
            any_outside_project = true;
            if let Some(p) = &shared_project {
                return Err(DispatchError::MultiProjectArgs {
                    first: p.clone(),
                    second: r.clone(),
                });
            }
        } else {
            match &shared_project {
                None => shared_project = Some(ctx.dir.clone()),
                Some(p) if p == &ctx.dir => {}
                Some(p) => {
                    return Err(DispatchError::MultiProjectArgs {
                        first: p.clone(),
                        second: ctx.dir.clone(),
                    });
                }
            }
        }
    }

    // If any input lives outside a project, it must be the *only*
    // input. (Mixed "in-project" and "outside-project" inputs were
    // rejected by the MultiProjectArgs check above when the in-project
    // case appeared first; symmetric rejection here for the order
    // where outside-project comes first.)
    if any_outside_project {
        if resolved.len() > 1 {
            return Err(DispatchError::MultiArgNonProject);
        }
        // Single arg outside any project: a renderable source file
        // (`.qmd` or `.md` — bd-6d2wj4zp) as the single-doc
        // fallthrough. Directories outside any project are not a
        // meaningful render target — we error. Note the extension is
        // not checked here: any file becomes a SingleDoc, and
        // non-source files fail downstream at parse.
        let only = &resolved[0];
        let is_dir = runtime
            .is_dir(only)
            .map_err(|e| DispatchError::Discover(e.to_string()))?;
        if is_dir {
            return Err(DispatchError::NoRenderableMatches { path: only.clone() });
        }
        return Ok(RenderTarget::SingleDoc(only.clone()));
    }

    // All inputs are inside one project.
    let project_dir = shared_project.expect("shared_project set when no inputs are outside");

    // Re-discover from the project root to get the full
    // render-list-filtered file list. (Per-input `discover` only fills
    // `files` with that one input.)
    let project = ProjectContext::discover_with_profile(&project_dir, runtime, profile_selection)
        .map_err(discover_error)?;
    let project_files: Vec<PathBuf> = project.files.iter().map(|f| f.input.clone()).collect();

    // Step 3: expand each input into the set of project files it
    // covers, intersected with the render list.
    let mut targets: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut full_project_arg = false;
    for r in &resolved {
        let is_dir = runtime
            .is_dir(r)
            .map_err(|e| DispatchError::Discover(e.to_string()))?;
        if is_dir {
            // Directory pointing at the project root → Mode A.
            if r == &project_dir {
                full_project_arg = true;
                continue;
            }
            // Subdirectory → render-list-filtered set under it.
            let mut matched = 0usize;
            for f in &project_files {
                if path_starts_with(f, r) && seen.insert(f.clone()) {
                    targets.push(f.clone());
                    matched += 1;
                }
            }
            if matched == 0 {
                return Err(DispatchError::NoRenderableMatches { path: r.clone() });
            }
        } else {
            // File arg. Must be in the project's render-list-filtered
            // file list.
            if !project_files.iter().any(|p| p == r) {
                return Err(DispatchError::NotInRenderList {
                    path: r.clone(),
                    project_dir: project_dir.clone(),
                });
            }
            if seen.insert(r.clone()) {
                targets.push(r.clone());
            }
        }
    }

    // If any arg pointed at the project root, treat the whole call as
    // Mode A. (Mixing "project-root" and "subset" args is a confused
    // request; the project-root arg dominates because it's the more
    // inclusive intent.)
    if full_project_arg {
        return Ok(RenderTarget::FullProject { project_dir });
    }

    // If the targets cover the entire project, also collapse to Mode A.
    // Mode-B-with-all-files is functionally identical but goes through
    // the dependency-graph augmentation, which is wasted work.
    // A Book project is the exception: whether naming every file is the same
    // as rendering the book depends on each file's format and on which files
    // are chapters, which the orchestrator decides (it knows formats; this
    // function stays pure).
    if targets.len() == project_files.len() && project.project_kind() != ProjectKind::Book {
        return Ok(RenderTarget::FullProject { project_dir });
    }

    Ok(RenderTarget::Subset {
        project_dir,
        targets,
    })
}

fn classify_no_inputs(
    cwd: &Path,
    runtime: &dyn SystemRuntime,
    profile_selection: Option<&[String]>,
) -> std::result::Result<RenderTarget, DispatchError> {
    let cwd_canon = runtime
        .canonicalize(cwd)
        .map_err(|e| DispatchError::Discover(e.to_string()))?;

    // Check cheaply for an ancestor `_quarto.yml` before delegating
    // to `ProjectContext::discover`. Without this short-circuit
    // (bd-nmkmi), `discover` would fall through to
    // `discover_project_files`, which recursively walks the cwd
    // collecting `.qmd` files — a multi-second freeze in any
    // directory containing a large unrelated tree (e.g. `target/`),
    // and the walk's output is then thrown away when we discover
    // there is no project anyway.
    let Some(project_root) = find_project_root_upward(&cwd_canon, runtime)? else {
        return Err(DispatchError::NoInputAndNoProject(cwd_canon));
    };

    let project = ProjectContext::discover_with_profile(&project_root, runtime, profile_selection)
        .map_err(discover_error)?;
    Ok(RenderTarget::FullProject {
        project_dir: project.dir,
    })
}

/// Walk `start` and its ancestors looking for a project config
/// (`_quarto.yml` or `_quarto.yaml`). Returns the directory that
/// contains the first match, or `None` if the filesystem root is
/// reached without one.
///
/// A thin wrapper over the shared walk,
/// `quarto_core::project::discovery::find_project_root` (parsing-free,
/// `path_exists`-only). `classify_no_inputs` uses it to gate the
/// expensive directory walk that `ProjectContext::discover` would
/// otherwise perform on a project-less cwd.
pub(crate) fn find_project_root_upward(
    start: &Path,
    runtime: &dyn SystemRuntime,
) -> std::result::Result<Option<PathBuf>, DispatchError> {
    quarto_core::project::discovery::find_project_root(start, runtime)
        .map(|found| found.map(|(dir, _config)| dir))
        .map_err(|e| DispatchError::Discover(e.to_string()))
}

/// True when a real `_quarto.yml` (or `_quarto.yaml`) sits at the
/// discovered project root. `ProjectContext::discover(dir)` returns
/// `is_single_file = false` for any *directory* input, even one with
/// no config — so `is_single_file` alone can't tell us whether we're
/// inside a real project. We re-check the filesystem.
fn is_real_project(project: &ProjectContext, runtime: &dyn SystemRuntime) -> bool {
    let yml = project.dir.join("_quarto.yml");
    let yaml = project.dir.join("_quarto.yaml");
    runtime.path_exists(&yml, None).unwrap_or(false)
        || runtime.path_exists(&yaml, None).unwrap_or(false)
}

fn path_relative_to(s: &str, cwd: &Path) -> PathBuf {
    let p = PathBuf::from(s);
    if p.is_absolute() { p } else { cwd.join(p) }
}

fn path_starts_with(child: &Path, ancestor: &Path) -> bool {
    let mut c = child.components();
    for a in ancestor.components() {
        match c.next() {
            Some(seg) if seg == a => {}
            _ => return false,
        }
    }
    true
}

/// Wipe the Pass-1 profile cache and the nav-config-hash sentinel.
///
/// Preserves the `sass/` namespace (Phase 5 SCSS pre-compile cache —
/// expensive and almost never the source of incorrectness). No-op if
/// the runtime has no cache directory.
///
/// `project_dir` is the project root; the nav-config-hash file lives
/// at `<project_dir>/.quarto/cache/nav-config-hash`. Failure to remove
/// a missing nav-config-hash file is not an error.
pub fn run_clean_cache(
    runtime: &dyn SystemRuntime,
    project_dir: &Path,
) -> std::result::Result<(), String> {
    pollster::block_on(async {
        runtime
            .cache_clear_namespace("profiles")
            .await
            .map_err(|e| format!("failed to clear profile cache: {e}"))?;
        let hash_path = project_dir.join(".quarto/cache/nav-config-hash");
        let exists = runtime
            .path_exists(&hash_path, None)
            .map_err(|e| format!("failed to check nav-config-hash path: {e}"))?;
        if exists {
            runtime
                .file_remove(&hash_path)
                .map_err(|e| format!("failed to remove nav-config-hash: {e}"))?;
        }
        Ok::<(), String>(())
    })
}

/// Compute the trailing summary line for a render.
///
/// Returns `None` for single-file renders: the per-file output path is
/// already obvious. Multi-file projects always get a summary line, even
/// when zero pages rendered (e.g. all skipped due to errors).
pub fn render_summary_line(
    is_single_file: bool,
    total_files: usize,
    rendered: usize,
    output_dir: &Path,
) -> Option<String> {
    if is_single_file {
        return None;
    }
    Some(format!(
        "Rendered {rendered} of {total_files} files to {}",
        output_dir.display()
    ))
}

/// Format the trailing "N errors, M warnings" clause for a render
/// summary (bd-ooleh), or `None` when the run was clean.
///
/// Counts are diagnostic-level (see [`DiagnosticCounts`]) — an estimate
/// of how many problems remain before a clean build. A zero count drops
/// its clause entirely: `"3 errors"` on its own when there are no
/// warnings, `"5 warnings"` on its own when there are no errors.
///
/// When `color` is true the error count is rendered red and the warning
/// count yellow (raw ANSI SGR codes, matching the diagnostic palette).
/// Callers pass `false` for non-tty, `NO_COLOR`, or `--json-errors`.
fn format_counts_clause(counts: &DiagnosticCounts, color: bool) -> Option<String> {
    if counts.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if counts.errors > 0 {
        parts.push(colorize(
            &count_phrase(counts.errors, "error"),
            ANSI_RED,
            color,
        ));
    }
    if counts.warnings > 0 {
        parts.push(colorize(
            &count_phrase(counts.warnings, "warning"),
            ANSI_YELLOW,
            color,
        ));
    }
    Some(parts.join(", "))
}

/// `"1 error"` / `"2 errors"` — English pluralization for a count noun.
fn count_phrase(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

const ANSI_RED: &str = "31";
const ANSI_YELLOW: &str = "33";

/// Wrap `text` in an ANSI SGR color code when `color` is true; return it
/// unchanged otherwise.
fn colorize(text: &str, sgr_code: &str, color: bool) -> String {
    if color {
        format!("\x1b[{sgr_code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// Whether the error/warning summary should use ANSI color on stderr:
/// the process-wide output style decided in `main` (bd-be8ve52f).
/// (`--json-errors` suppression is handled separately at the call site.)
fn stderr_use_color() -> bool {
    quarto_util::output_style::get().stderr.color
}

/// bd-45yw: resolve the replay activation source and load the trace.
///
/// `cli_replay` is the value of `--replay`. If `None`, falls through
/// to the `QUARTO_REPLAY` environment variable. If neither is set,
/// returns `Ok(None)` — replay is inactive.
///
/// Returns a hard error (no fallback) if:
/// - The trace file cannot be read (missing path, permission denied,
///   malformed JSON).
/// - The trace lacks any `engine_captures` — replaying a trace that was
///   recorded without engine capture would silently behave like the
///   markdown engine, which is exactly the kind of "silent degradation"
///   the hard-fail policy guards against.
///
/// Returns the captures in execution order (one per engine that ran);
/// an empty vec means replay is inactive (no `--replay` / `QUARTO_REPLAY`).
fn load_replay_captures(cli_replay: Option<&str>) -> Result<Vec<quarto_trace::EngineCapture>> {
    let path_str = match cli_replay {
        Some(p) => Some(p.to_string()),
        None => std::env::var("QUARTO_REPLAY").ok(),
    };
    let Some(path_str) = path_str else {
        return Ok(Vec::new());
    };

    let path = PathBuf::from(&path_str);
    let trace = quarto_trace::read::read_trace(&path).with_context(|| {
        format!(
            "Failed to load replay trace from {}. \
             Pass a path to a quarto trace JSON file (the kind produced by `trace: true`).",
            path.display()
        )
    })?;

    if trace.engine_captures.is_empty() {
        return Err(anyhow::anyhow!(
            "Trace file {} has no `engine_captures`. \
             Re-record the trace from a real engine run with `trace: true` set.",
            path.display()
        ));
    }

    Ok(trace.engine_captures)
}

/// Execute the render command.
/// Everything `q2 render` decides once the pipeline finishes, minus the
/// decision to exit the process (bd-sl79jjiq Phase 1).
///
/// [`execute`] turns a report into stderr output and an exit code;
/// `q2 preview --static` keeps the report, serves `output_dir`, and
/// calls [`render_once`] again on every change. The split is what lets
/// one process render repeatedly: nothing on the [`render_once`] path
/// calls `std::process::exit`.
// Consumed by `preview_static` from Phase 3 of the plan on; until then
// only `execute` and the tests read it.
#[allow(dead_code)]
#[derive(Debug)]
pub struct RenderReport {
    /// What was rendered: a single document, a whole project, or a
    /// subset of one.
    pub target: RenderTarget,
    /// The project root (the input's directory for a single document).
    pub project_dir: PathBuf,
    /// Where outputs landed — a static server's root.
    pub output_dir: PathBuf,
    /// The format string the render resolved to (`"html"`,
    /// `"revealjs"`, …).
    pub format_str: String,
    /// The project's own format key: the project's `format:` plus a requested
    /// format (`--to`, `-M format:`), whatever each named file resolved to.
    pub project_format_key: String,
    /// Whether the project is a book (the re-render policy of `--static`
    /// differs for a book that consolidates into one file).
    pub project_is_book: bool,
    /// Number of inputs the project pipeline considered (the "M" in
    /// "Rendered N of M"). `None` for a single-document render, which
    /// prints no such line.
    pub total_files: Option<usize>,
    /// Every input the project considers (its render-list-filtered
    /// file list), whether or not this render touched it. A
    /// single-document render lists just the document.
    pub inputs: Vec<PathBuf>,
    /// The orchestrator's summary: outputs, failures, diagnostics.
    pub summary: quarto_core::project::orchestrator::ProjectRenderSummary,
    /// Config files whose bytes restore config-anchored source
    /// snippets at print time (`_quarto.yml`, profiles, extension
    /// manifests). See [`attach_config_source`].
    pub config_sources: Vec<PathBuf>,
    /// What [`should_exit_nonzero`] said, after `--strict` promotion.
    pub exit_nonzero: bool,
}

#[allow(dead_code)]
impl RenderReport {
    /// `(input, output)` pairs for every page that rendered, in
    /// `project.files` order.
    pub fn outputs(&self) -> Vec<(PathBuf, PathBuf)> {
        self.summary
            .outputs
            .iter()
            .map(|o| (o.input_path.clone(), o.output_path.clone()))
            .collect()
    }

    /// Inputs that failed Pass 1 or Pass 2 (no output written for them).
    pub fn failed_inputs(&self) -> Vec<PathBuf> {
        self.summary
            .pass1_failures
            .iter()
            .chain(self.summary.pass2_failures.iter())
            .map(|f| f.input.clone())
            .collect()
    }

    /// Error / warning totals across the whole render (bd-ooleh).
    pub fn diagnostic_counts(&self) -> DiagnosticCounts {
        self.summary.diagnostic_counts()
    }

    /// Inputs that resolved to a code-executing engine but rendered
    /// with their cells inert because the `ExecutionPolicy` excluded
    /// them (bd-sl79jjiq Phase 3b).
    pub fn unexecuted_inputs(&self) -> std::collections::BTreeSet<PathBuf> {
        self.summary
            .outputs
            .iter()
            .filter(|o| o.render_output.execution_skipped)
            .map(|o| o.input_path.clone())
            .collect()
    }

    /// The diagnostics exactly as `q2 render` prints them (per-page
    /// diagnostics included, i.e. the non-`--quiet` form), decorated as
    /// `style` allows. [`StreamStyle::PLAIN`] gives text with no ANSI
    /// escapes and no OSC 8 hyperlinks, for consumers that are not a
    /// terminal.
    pub fn diagnostics_text(&self, style: StreamStyle) -> String {
        format_render_diagnostics_text(&self.summary, false, &self.config_sources, style)
    }
}

/// `q2 render` would have stopped before rendering (or, for
/// [`Self::Scripts`], while running a render script). Each variant maps
/// to exactly the message and exit code [`execute`] produced before the
/// [`render_once`] split.
#[derive(Debug)]
pub enum RenderAbort {
    /// Input classification failed (`Q-7-N`, or a config parse error
    /// discovered while locating the project).
    Dispatch(DispatchError),
    /// The pipeline itself returned a parse error (a broken
    /// `_quarto.yml` read during the render, say). `input` is the
    /// document for a single-document render, `None` for a project.
    Parse {
        error: quarto_core::ParseError,
        input: Option<PathBuf>,
    },
    /// A `pre-render` / `post-render` script failed or made a
    /// forbidden config mutation.
    Scripts(quarto_core::ParseError),
    /// Anything else (unsupported format, unreadable replay trace,
    /// project discovery failure, an orchestrator error).
    Other(anyhow::Error),
}

impl RenderAbort {
    /// What `q2 render` prints for this abort in text mode, decorated
    /// per `opts` (the stderr style for a terminal, plain for the
    /// browser). Parse diagnostics carry their own `Error: [Q-N-M]`
    /// header; the rest get the `Error:` prefix `main` would have added.
    pub fn user_message(&self, opts: &TextRenderOptions) -> String {
        match self {
            RenderAbort::Dispatch(DispatchError::DiscoverParse(pe)) => pe.render_with(opts),
            RenderAbort::Dispatch(e) => format!("Error: {e}"),
            RenderAbort::Parse { error, .. } => error.render_with(opts),
            RenderAbort::Scripts(pe) => pe.render_with(opts),
            RenderAbort::Other(e) => format!("Error: {e:#}"),
        }
    }
}

/// The CLI's handling of a [`RenderAbort`], unchanged from before the
/// [`render_once`] split: the structured cases print themselves (text
/// or `--json-errors`) and exit 1; the rest come back as the error for
/// `main` to print. `q2 preview --static` uses it for its boot render,
/// which fails exactly the way `q2 render` would.
pub(crate) fn exit_with_abort(abort: RenderAbort, args: &RenderArgs) -> anyhow::Error {
    match abort {
        RenderAbort::Dispatch(e) => {
            // Under --json-errors, surface the structured DispatchError
            // as a JsonDiagnostic on stderr before exiting so machine
            // consumers can discriminate by code (Q-7-2..8).
            if args.json_errors {
                emit_dispatch_error_json(&e);
                std::process::exit(1);
            }
            // A structured parse diagnostic prints bare — it carries
            // its own `Error: [Q-N-M]` header and source snippet.
            // Routing it through anyhow would stack a second
            // `Error:` prefix on top (bd-y56u1gl7). Mirrors the
            // `RenderAbort::Parse` arm below.
            if let DispatchError::DiscoverParse(pe) = &e {
                eprintln!("{}", pe.render_with(&stderr_text_options()));
                std::process::exit(1);
            }
            anyhow::anyhow!("{}", e)
        }
        RenderAbort::Parse { error, input } => {
            if args.json_errors {
                emit_parse_error_json(&error, input.as_deref());
            } else {
                eprintln!("{}", error.render_with(&stderr_text_options()));
            }
            std::process::exit(1);
        }
        RenderAbort::Scripts(parse_error) => exit_with_parse_error(parse_error, args),
        RenderAbort::Other(e) => e,
    }
}

pub fn execute(args: RenderArgs) -> Result<()> {
    let mut present = |report: &RenderReport| present_report(report, &args);
    let start = std::time::Instant::now();
    let result = render_once(&args, &mut present);
    // The `perf.step` lines print from `present`, before post-render
    // scripts; this one closes the account. Against the sum of the steps
    // it shows how much of the render no step names
    // (bd-static-first-page-rgtdljr8).
    if std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        eprintln!("perf.render total_ms={}", start.elapsed().as_millis());
    }
    match result {
        Ok(report) => {
            if report.exit_nonzero {
                std::process::exit(1);
            }
            Ok(())
        }
        Err(abort) => Err(exit_with_abort(abort, &args)),
    }
}

/// The terminal presentation of a finished render: diagnostics (text
/// or `--json-errors`), then the "Rendered N of M" line or the bare
/// counts clause. Runs from inside [`render_once`], after the pipeline
/// and before post-render scripts, so stderr ordering is unchanged
/// from before the split.
pub(crate) fn present_report(report: &RenderReport, args: &RenderArgs) {
    print_render_diagnostics(&report.summary, args, &report.config_sources);
    if let Some(dry_run) = &report.summary.dry_run {
        present_dry_run(report, dry_run, args);
        return;
    }
    match report.total_files {
        Some(total_files) => {
            let rendered = report.summary.outputs.len();
            if let Some(mut line) =
                render_summary_line(false, total_files, rendered, &report.output_dir)
            {
                // bd-ooleh: augment the existing summary line with the total
                // error/warning counts when there is something to report.
                // Suppressed under `--json-errors` (machine consumers tally for
                // themselves); the clean-run case drops the clause entirely.
                if !args.json_errors
                    && let Some(clause) =
                        format_counts_clause(&report.diagnostic_counts(), stderr_use_color())
                {
                    line = format!("{line} — {clause}");
                }
                quarto_util::user_status!(args.console_quiet(), "{}", line);
            }
        }
        None => {
            // bd-ooleh: a single-file render has no "Rendered N of M" line to
            // augment, so the error/warning counts get their own line — printed
            // only when there is something to report (clean runs stay silent)
            // and never under the machine-readable `--json-errors` path.
            if !args.json_errors
                && let Some(clause) =
                    format_counts_clause(&report.diagnostic_counts(), stderr_use_color())
            {
                quarto_util::user_status!(args.console_quiet(), "{}", clause);
            }
        }
    }
}

/// The end of a `--dry-run` (bd-render-dry-run-dyiq7d08), after the
/// diagnostics: under `--json-errors`, the one JSON summary object on
/// stdout; otherwise the `-v` would-render list and the `Checked N
/// files` line on stderr. Unlike a render, a single file gets the line
/// too, so a clean dry run says so instead of printing nothing.
fn present_dry_run(
    report: &RenderReport,
    dry_run: &quarto_core::project::orchestrator::DryRunReport,
    args: &RenderArgs,
) {
    use super::render_dry_run;
    let counts = report.diagnostic_counts();
    if args.json_errors {
        let summary = render_dry_run::json_summary(&render_dry_run::SummaryInputs {
            report: dry_run,
            counts,
            project_dir: &report.project_dir,
            format: &report.project_format_key,
            strict: args.strict,
            stopped_early: report.summary.stopped_early,
            list_files: args.verbose > 0,
            wire_path,
        });
        match serde_json::to_string(&summary) {
            Ok(line) => println!("{line}"),
            Err(e) => eprintln!("(internal: failed to serialize the dry-run summary: {e})"),
        }
        return;
    }
    if args.verbose > 0 && !report.summary.stopped_early {
        for line in render_dry_run::would_render_lines(&dry_run.would_render, &report.project_dir) {
            quarto_util::user_status!(args.console_quiet(), "{}", line);
        }
    }
    let mut line = render_dry_run::summary_line(dry_run);
    match format_counts_clause(&counts, stderr_use_color()) {
        Some(clause) => line = format!("{line} — {clause}"),
        None => line.push_str(" — no problems found"),
    }
    quarto_util::user_status!(args.console_quiet(), "{}", line);
}

/// Render once, in process, and return what happened.
///
/// This is `execute` without the exit codes: every early exit of the
/// old command is a [`RenderAbort`] variant, and every completed render
/// — clean, warnings, or per-page failures — is an `Ok` report. The
/// `present` callback runs exactly once, with the finished report,
/// after the pipeline and *before* post-render scripts; `execute`
/// prints from there so the terminal output keeps its old ordering,
/// and `q2 preview --static` records the report for the browser.
///
/// Progress lines (`Rendering project: …`) still print through
/// `user_status!` as the render runs; `--quiet` or `--json-errors` silences them.
pub fn render_once(
    args: &RenderArgs,
    present: &mut dyn FnMut(&RenderReport),
) -> std::result::Result<RenderReport, RenderAbort> {
    // Create the system runtime. The render's format is not decided here: it
    // depends on the project, which `render_single_doc` and `render_project`
    // discover (F5a-D1).
    let runtime = NativeRuntime::new();

    let cwd = runtime.cwd().map_err(|e| {
        RenderAbort::Other(anyhow::anyhow!("Failed to get current directory: {}", e))
    })?;

    // Classify inputs into a render target.
    let target = quarto_core::project::perf_steps::time_step("classify", &runtime, || {
        classify_inputs(
            &args.inputs,
            &cwd,
            &runtime,
            quarto_core::project::project_profile::cli_selection(&args.profile),
        )
    })
    .map_err(RenderAbort::Dispatch)?;

    // `-M KEY:VALUE`: the runtime metadata layer for this render.
    let overlay = quarto_core::metadata_flag::overlay_from_metadata_flags(&debug_overlay_args(
        &args.metadata,
        args.debug,
    ))
    .map_err(|e| RenderAbort::Other(anyhow::anyhow!(e)))?;

    // bd-45yw: load replay capture if --replay <path> or
    // QUARTO_REPLAY=<path> is set. Hard-fail on read errors and on
    // traces missing engine_capture so investigators don't waste
    // time on a silently-degraded replay.
    let replay_captures =
        load_replay_captures(args.replay.as_deref()).map_err(RenderAbort::Other)?;

    // Set up render options
    let options = RenderToFileOptions {
        // Absolutised against the cwd: a relative path would otherwise be
        // re-interpreted against the project dir by the resolvers and by
        // the typst/pandoc children (which run in other directories).
        output_path: args.output.as_ref().map(|p| cwd.join(p)),
        // `--output-dir` is not a render option: it replaces the project's
        // output directory at discovery (`output_dir` below), so every
        // consumer of `ProjectContext::output_dir` sees it (GH #1438).
        output_dir: None,
        quiet: args.console_quiet(),
        replay_captures,
        engine_registry_override: None,
        execution_policy: args.execution_policy.clone(),
        audience: args.audience,
        // Phase 3c: CLI override-only for v1 (YAML reading is deferred
        // until project YAML schema work; the resolver matrix is still
        // exercised end-to-end by Phase 0 test #9b).
        attribution: args.attribution,
        attribution_json: None,
        chapter_seed: None,
        source_override: None,
        // `q2 render` never times out or cancels a long typst or pandoc run.
        cancellation: None,
        child_deadline: None,
        tex_deadline: None,
        tex_preview: false,
        // `q2 render` logs the TeX progress (plan 6.7).
        tex_progress: None,
        tex_policy: Default::default(),
        capture_materialize_dir: None,
        requested_artifact: None,
        captures: Default::default(),
        overlay,
        // `execute: record-sources` is read per document inside the render; no option sets it.
        record_sources: Default::default(),
    };

    // Absolutised against the cwd, like `output_path` above.
    let output_dir = args.output_dir.as_ref().map(|p| cwd.join(p));
    let output_dir = output_dir.as_deref();
    match target {
        RenderTarget::SingleDoc(input) => {
            render_single_doc(input, args, &options, output_dir, present)
        }
        RenderTarget::FullProject { project_dir } => {
            render_project(project_dir, None, args, &options, output_dir, present)
        }
        RenderTarget::Subset {
            project_dir,
            targets,
        } => render_project(
            project_dir,
            Some(targets),
            args,
            &options,
            output_dir,
            present,
        ),
    }
}

/// `-v` echo of the resolved project-profile activation set with
/// per-profile provenance (bd-fu16z22k). Deliberately absent from
/// normal output (Q1 parity: profiles are never announced); shows at
/// `-v` because `verbose_to_filter(1)` enables `quarto=info`.
fn echo_active_profiles(project: &ProjectContext) {
    let active = &project.config.active_config_profiles;
    if active.is_empty() {
        return;
    }
    let described: Vec<String> = active
        .iter()
        .map(|p| format!("{} (from {})", p.name, p.source.describe()))
        .collect();
    tracing::info!("active project profiles: {}", described.join(", "));
}

/// Wrap `runtime` in the options' overlay, if any. Called by the functions
/// that create a render's runtime, once each (FR12).
fn apply_overlay(
    options: &RenderToFileOptions,
    runtime: Arc<dyn SystemRuntime>,
) -> Arc<dyn SystemRuntime> {
    match &options.overlay {
        Some(overlay) => overlay.apply(runtime),
        None => runtime,
    }
}

fn render_single_doc(
    input: PathBuf,
    args: &RenderArgs,
    options: &RenderToFileOptions,
    output_dir: Option<&Path>,
    present: &mut dyn FnMut(&RenderReport),
) -> std::result::Result<RenderReport, RenderAbort> {
    // This function creates the render's runtime, so it applies the overlay.
    let runtime_arc: Arc<dyn SystemRuntime> =
        apply_overlay(options, Arc::new(NativeRuntime::new()));
    let mut project = ProjectContext::discover_with_output_dir(
        &input,
        runtime_arc.as_ref(),
        quarto_core::project::project_profile::cli_selection(&args.profile),
        output_dir,
    )
    .context("Failed to discover project context")
    .map_err(RenderAbort::Other)?;
    echo_active_profiles(&project);
    // Captured before the pipeline mutably borrows `project`; used to
    // restore config-anchored source snippets at print time. Manifests
    // included: merged values can anchor in an extension's
    // `_extension.yml` (bd-r64mj1aa).
    let config_path = project.config.config_path.clone();
    let config_sources: Vec<PathBuf> = config_path
        .iter()
        .cloned()
        .chain(project.config.profile_config_paths.iter().cloned())
        .chain(project.config.extension_manifest_paths.iter().cloned())
        .collect();

    quarto_util::user_status!(
        args.console_quiet(),
        "{} single file: {}",
        if args.dry_run {
            "Checking"
        } else {
            "Rendering"
        },
        input.display()
    );

    let resolved = resolve_render_formats(
        &project,
        &RenderMode::ActivePage(input.clone()),
        args,
        runtime_arc.as_ref(),
        Some(&input),
    )?;
    let project_type = project_type_for(&project);
    let format_str = resolved.format.identifier.to_string();
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        resolved.format.clone(),
        &format_str,
        options,
        runtime_arc.clone(),
    )
    .with_format_override(args.to.clone())
    .with_fail_fast(args.fail_fast)
    .with_dry_run(args.dry_run);
    if resolved.is_book {
        pipeline = pipeline.with_project_format(resolved.project_format.clone());
    }

    // bd-hxhnnlzs: one kernel scope for the whole pipeline run, so any
    // kernel still alive when it ends is shut down. Each document's kernel
    // is its own and is shut down when the document finishes
    // (bd-i7yz08uh). Scoped to the `block_on` (not the surrounding
    // function) because callers may `std::process::exit` afterwards,
    // which skips destructors — the scope must close before any exit.
    let run_result = {
        let _kernel_scope = quarto_core::engine::jupyter::kernel_scope();
        pollster::block_on(pipeline.run_with_book_support())
    };
    let mut summary = match run_result {
        Ok(s) => s,
        Err(QuartoError::Parse(parse_error)) => {
            return Err(RenderAbort::Parse {
                error: parse_error,
                input: Some(input),
            });
        }
        Err(e) => return Err(RenderAbort::Other(anyhow::anyhow!("{}", e))),
    };

    if args.strict {
        summary.promote_warnings_to_errors();
    }
    let exit_nonzero = should_exit_nonzero(&summary, args.strict);

    let report = RenderReport {
        target: RenderTarget::SingleDoc(input.clone()),
        project_dir: project.dir.clone(),
        // Already `--output-dir` when given: discovery applied it
        // (GH #1133, GH #1438).
        output_dir: project.output_dir.clone(),
        format_str,
        project_format_key: resolved.project_format_key,
        project_is_book: resolved.is_book,
        total_files: None,
        inputs: vec![input],
        summary,
        config_sources,
        exit_nonzero,
    };
    present(&report);
    Ok(report)
}

fn render_project(
    project_dir: PathBuf,
    targets: Option<Vec<PathBuf>>,
    args: &RenderArgs,
    options: &RenderToFileOptions,
    output_dir: Option<&Path>,
    present: &mut dyn FnMut(&RenderReport),
) -> std::result::Result<RenderReport, RenderAbort> {
    // Build a runtime with cache_dir wired up — same as the pre-Phase-8
    // single-file vs project shape decision.
    let runtime_arc: Arc<dyn SystemRuntime> = apply_overlay(
        options,
        Arc::new(NativeRuntime::with_cache_dir(
            project_dir.join(".quarto/cache"),
        )),
    );

    if args.clean_cache {
        run_clean_cache(runtime_arc.as_ref(), &project_dir)
            .map_err(|e| RenderAbort::Other(anyhow::anyhow!("{e}")))?;
    }

    let mut project =
        quarto_core::project::perf_steps::time_step("discovery", runtime_arc.as_ref(), || {
            ProjectContext::discover_with_output_dir(
                &project_dir,
                runtime_arc.as_ref(),
                quarto_core::project::project_profile::cli_selection(&args.profile),
                output_dir,
            )
        })
        .context("Failed to discover project context")
        .map_err(RenderAbort::Other)?;
    // A dry run never runs scripts: they are arbitrary user code that may
    // write files (bd-render-dry-run-dyiq7d08).
    let run_scripts = !args.no_render_scripts && !args.dry_run;
    // The static preview's first render: one page, when there is one
    // worth rendering alone. The full render that follows says
    // everything this one would say about the project, so this one says
    // nothing (`announce`).
    let first_page = match (&targets, &args.first_page) {
        (None, Some(first)) => first_page_of(&project, first, run_scripts),
        _ => None,
    };
    let announce = first_page.is_none();
    let targets = match &first_page {
        Some(page) => Some(vec![page.clone()]),
        None => targets,
    };
    if announce {
        echo_active_profiles(&project);
    }
    // Captured before the pipeline mutably borrows `project`; used to
    // restore config-anchored source snippets at print time. Manifests
    // included: merged values can anchor in an extension's
    // `_extension.yml` (bd-r64mj1aa).
    let config_path = project.config.config_path.clone();
    let config_sources: Vec<PathBuf> = config_path
        .iter()
        .cloned()
        .chain(project.config.profile_config_paths.iter().cloned())
        .chain(project.config.extension_manifest_paths.iter().cloned())
        .collect();

    // bd-w348iu63: warn about the likely `pre_render` / `post_render`
    // misspellings (Q2 has no schema layer; unknown keys are
    // otherwise silently ignored). bd-ad7i1pc6: also warn when the
    // project kind (book/manuscript) renders with default behavior,
    // and surface config-parse diagnostics (ambiguous / incomplete
    // project-type extensions) once per run.
    let config_ctx = config_source_context(&config_sources).unwrap_or_default();
    // These never reach the render summary, so the project's
    // `diagnostics:` policy is applied here (bd-i72u0l3v). They are about
    // the project config, so no narrower scope applies.
    let mut config_diagnostics: Vec<_> =
        render_scripts::underscore_typo_diagnostics(&project.config)
            .into_iter()
            .chain(quarto_core::project::project_kind_diagnostics(
                &project.config,
            ))
            .chain(project.config.config_diagnostics.iter().cloned())
            .collect();
    quarto_core::diagnostic_policy::DiagnosticPolicy::for_project(&project.config)
        .apply(&mut config_diagnostics);
    if !announce {
        config_diagnostics.clear();
    }
    for diagnostic in config_diagnostics {
        // `emit_cli_diagnostic` guards both forms. The text form passes
        // `None` as its `SourceContext`, which never reaches a renderer,
        // so its byte-slicing path is unreachable today: in the locked
        // `quarto-error-reporting` 0.2.2, `to_text_with_renderer`
        // (`diagnostic.rs:442`) gates the excerpt renderer on
        // `(has_any_location, Some(ctx))` (`:460-481`) and falls through
        // to the structured-text branch (`:486`) when `ctx` is `None`.
        // The `--json-errors` form does bind `config_ctx` (so a located
        // diagnostic gets coordinates and names its config file), and
        // its pre-rendered snippet is a real slicing site.
        emit_cli_diagnostic(
            &diagnostic,
            args,
            &config_ctx,
            project.config.config_path.as_deref(),
        );
    }

    // bd-w348iu63: run `project.pre-render` scripts, then re-discover
    // the project so script-created inputs and config edits are
    // picked up. `project.type` / `project.output-dir` changes are
    // forbidden (Q1-compatible mutation guard).
    let render_all = targets.is_none();
    let target = match &targets {
        None => RenderTarget::FullProject {
            project_dir: project_dir.clone(),
        },
        Some(t) => RenderTarget::Subset {
            project_dir: project_dir.clone(),
            targets: t.clone(),
        },
    };
    if run_scripts && !project.config.pre_render_scripts.is_empty() {
        let input_files = match targets.as_deref() {
            Some(t) => paths_relative_to(t.iter(), &project.dir),
            None => paths_relative_to(project.files.iter().map(|f| &f.input), &project.dir),
        };
        let script_env = quarto_core::project::environment::subprocess_env_for_project(
            runtime_arc.as_ref(),
            &project,
        );
        let ctx = render_scripts::RenderScriptsContext {
            project_dir: &project.dir,
            output_dir: &project.output_dir,
            config_path: project.config.config_path.as_deref(),
            extension_manifest_paths: &project.config.extension_manifest_paths,
            profile_config_paths: &project.config.profile_config_paths,
            quarto_profile: quarto_core::project::project_profile::quarto_profile_env_value(
                &project.config.active_config_profiles,
            ),
            render_all,
            quiet: args.console_quiet(),
            file_count: input_files.len(),
            project_env: &script_env,
        };
        render_scripts::run_render_scripts(
            render_scripts::ScriptPhase::PreRender,
            &project.config.pre_render_scripts,
            &ctx,
            &input_files,
        )
        .map_err(RenderAbort::Scripts)?;

        let re_project = ProjectContext::discover_with_output_dir(
            &project_dir,
            runtime_arc.as_ref(),
            quarto_core::project::project_profile::cli_selection(&args.profile),
            output_dir,
        )
        .context("Failed to re-discover project context after pre-render scripts")
        .map_err(RenderAbort::Other)?;
        render_scripts::check_forbidden_mutations(&project.config, &re_project.config)
            .map_err(RenderAbort::Scripts)?;
        project = re_project;
    }

    quarto_util::user_status!(
        args.console_quiet() || !announce,
        "{} project: {} (type: {})",
        if args.dry_run {
            "Checking"
        } else {
            "Rendering"
        },
        project.dir.display(),
        project.project_type_label()
    );

    // The project is final (any pre-render script has run and the project was
    // re-discovered): decide the format here (F5a-D1).
    let mode = match &targets {
        None => RenderMode::Full,
        Some(t) => RenderMode::Subset(t.iter().cloned().collect()),
    };
    let resolved = resolve_render_formats(&project, &mode, args, runtime_arc.as_ref(), None)?;
    let format_str = resolved.format.target_format.clone();

    let project_type = project_type_for(&project);
    let total_files = project.files.len();
    let inputs: Vec<PathBuf> = project.files.iter().map(|f| f.input.clone()).collect();

    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        resolved.format.clone(),
        &format_str,
        options,
        runtime_arc.clone(),
    )
    .with_format_override(args.to.clone())
    .with_fail_fast(args.fail_fast)
    .with_dry_run(args.dry_run);
    if resolved.is_book {
        pipeline = pipeline.with_project_format(resolved.project_format.clone());
    }

    if matches!(mode, RenderMode::Subset(_)) {
        pipeline = pipeline.with_mode(mode);
    }
    if let Some(slot) = &args.deferred_search {
        pipeline = pipeline.with_deferred_search(slot.clone());
    }
    if first_page.is_some() {
        pipeline = pipeline.with_exact_subset();
    }

    // bd-hxhnnlzs: one kernel scope for the whole project render, so any
    // kernel still alive when it ends is shut down. Each document runs on
    // its own kernel, shut down when the document finishes (bd-i7yz08uh).
    // Scoped to the `block_on` because callers may `std::process::exit`
    // afterwards, which skips destructors.
    let run_result = {
        let _kernel_scope = quarto_core::engine::jupyter::kernel_scope();
        pollster::block_on(pipeline.run_with_book_support())
    };
    let mut summary = match run_result {
        Ok(s) => s,
        Err(QuartoError::Parse(parse_error)) => {
            return Err(RenderAbort::Parse {
                error: parse_error,
                input: None,
            });
        }
        Err(e) => return Err(RenderAbort::Other(anyhow::anyhow!("{}", e))),
    };

    if args.strict {
        summary.promote_warnings_to_errors();
    }
    let exit_nonzero = should_exit_nonzero(&summary, args.strict);

    let report = RenderReport {
        target,
        project_dir: project.dir.clone(),
        // Already `--output-dir` when given: discovery applied it
        // (GH #1133, GH #1438).
        output_dir: project.output_dir.clone(),
        format_str,
        project_format_key: resolved.project_format_key,
        project_is_book: resolved.is_book,
        total_files: Some(total_files),
        inputs,
        summary,
        config_sources,
        exit_nonzero,
    };
    present(&report);

    if report.exit_nonzero {
        return Ok(report);
    }

    // bd-w348iu63: run `project.post-render` scripts at the very end,
    // only after a successful render (Q1-compatible: render errors
    // skip them). The env is computed fresh from the actual results —
    // `QUARTO_PROJECT_OUTPUT_FILES` lists what the pipeline really
    // produced — fixing Q1's stale-env wart.
    if run_scripts && !project.config.post_render_scripts.is_empty() {
        let output_files = paths_relative_to(
            report.summary.outputs.iter().map(|o| &o.output_path),
            &project.dir,
        );
        let script_env = quarto_core::project::environment::subprocess_env_for_project(
            runtime_arc.as_ref(),
            &project,
        );
        let ctx = render_scripts::RenderScriptsContext {
            project_dir: &project.dir,
            output_dir: &project.output_dir,
            config_path: project.config.config_path.as_deref(),
            extension_manifest_paths: &project.config.extension_manifest_paths,
            profile_config_paths: &project.config.profile_config_paths,
            quarto_profile: quarto_core::project::project_profile::quarto_profile_env_value(
                &project.config.active_config_profiles,
            ),
            render_all,
            quiet: args.console_quiet(),
            file_count: total_files,
            project_env: &script_env,
        };
        render_scripts::run_render_scripts(
            render_scripts::ScriptPhase::PostRender,
            &project.config.post_render_scripts,
            &ctx,
            &output_files,
        )
        .map_err(RenderAbort::Scripts)?;
    }
    Ok(report)
}

/// Make each path relative to `base` (paths already relative, or
/// outside `base`, pass through unchanged). Used for the
/// `QUARTO_PROJECT_INPUT_FILES` / `QUARTO_PROJECT_OUTPUT_FILES`
/// script contract, which promises project-relative paths.
fn paths_relative_to<'a>(paths: impl Iterator<Item = &'a PathBuf>, base: &Path) -> Vec<PathBuf> {
    paths
        .map(|p| {
            p.strip_prefix(base)
                .map_or_else(|_| p.clone(), |r| r.to_path_buf())
        })
        .collect()
}

/// Print a render-script [`ParseError`](quarto_core::error::ParseError)
/// through the same channel the pipeline's parse errors use
/// (ariadne text, or NDJSON under `--json-errors`) and exit non-zero.
fn exit_with_parse_error(parse_error: quarto_core::ParseError, args: &RenderArgs) -> ! {
    if args.json_errors {
        emit_parse_error_json(&parse_error, None);
    } else {
        eprintln!("{}", parse_error.render_with(&stderr_text_options()));
    }
    std::process::exit(1);
}

/// Strict exit policy for `quarto render` (Decision D1, bd-creo).
///
/// Any file that failed Pass-1 (parse / metadata error) or Pass-2
/// (renderer error) forces a non-zero exit. The orchestrator itself
/// stays policy-free — partial-progress leniency lives in the
/// `quarto preview` / hub-client consumer, not here.
///
/// Beyond failures, the gate reads
/// [`ProjectRenderSummary::diagnostic_counts`], which aggregates
/// every diagnostic source: project-level diagnostics (e.g.
/// `Q-PROJECT-EMPTY` — bd-h736), failure diagnostics, and
/// per-document diagnostics on *successful* outputs (bd-zcjtaz78 —
/// e.g. a duplicate crossref id, `Q-15-1`, where the render
/// completes but the user was shown `Error:`). Any error-severity
/// diagnostic anywhere forces a non-zero exit; the render output is
/// still written, only the exit code reflects the reported error.
///
/// Under `--strict` (bd-yjs54ptg), warnings have already been
/// promoted to errors on the summary, so they trip the same error
/// check; the explicit warnings arm merely keeps the gate correct if
/// a caller forgets to promote. `Info` / `Note` never affect the
/// exit code.
fn should_exit_nonzero<O: quarto_core::project::orchestrator::OutputDiagnostics>(
    summary: &quarto_core::project::orchestrator::ProjectRenderSummary<O>,
    strict: bool,
) -> bool {
    if summary.has_failures() {
        return true;
    }
    let counts = summary.diagnostic_counts();
    counts.errors > 0 || (strict && counts.warnings > 0)
}

fn print_render_diagnostics(
    summary: &quarto_core::project::orchestrator::ProjectRenderSummary,
    args: &RenderArgs,
    config_sources: &[PathBuf],
) {
    if args.json_errors {
        print_render_diagnostics_json(summary, config_sources);
    } else {
        eprint!(
            "{}",
            format_render_diagnostics_text(
                summary,
                args.quiet,
                config_sources,
                quarto_util::output_style::get().stderr,
            )
        );
        // Per-file output line stays on `tracing::info!` (opt-in via
        // `-v`); enumerating every file is too noisy for a large
        // site, and the post-render summary covers the common case.
        if !args.quiet {
            for result in &summary.outputs {
                info!("Output: {}", result.output_path.display());
            }
        }
    }

    // bd-c5u2g: emit per-process engine-discovery counters when
    // QUARTO_PERF_STATS=1. No-op otherwise. Placed before any
    // subsequent process::exit so the gauge always lands.
    quarto_core::engine::print_discovery_stats_if_enabled();
    // bd-m7x9s: pass-1 docs / threads_used / wall_ms gauge.
    quarto_core::project::orchestrator::print_pass1_stats_if_enabled();
    // bd-3gj56: pass-2 docs / threads_used / wall_ms gauge.
    quarto_core::project::orchestrator::print_pass2_stats_if_enabled();
    // bd-static-first-page-rgtdljr8: per-step wall time of the head and tail.
    quarto_core::project::perf_steps::print_step_stats_if_enabled();
    // Plan 6 Phase 5: pass-1 engine-resolution lifted/fell_through gauge.
    quarto_core::project::orchestrator::print_pass1_engine_resolution_stats_if_enabled();
    // bd-fq44dlnm: SCSS cache hits / grass compiles gauge.
    quarto_core::stage::stages::print_sass_stats_if_enabled();
}

/// Text path: the existing ariadne-formatted output. Kept verbatim
/// from before bd-iey8o; the only change is that the perf-stats
/// emission moved one level up into `print_render_diagnostics`.
/// bd-mg3ckvp7 Phase 4: a config-anchored diagnostic (e.g. a Q-13-2
/// navbar miss) carries a location whose FileId is quarto_yaml's hash
/// of the config path, but per-document `SourceContext`s never
/// register that file — so the ariadne snippet silently dropped and
/// the warning named no source at all. Best-effort repair at print
/// time: when the group's location doesn't resolve in its carried
/// context and the FileId matches the project config file, register
/// the config's content under that id so the snippet renders. Any
/// failure (no config, hash mismatch, unreadable file) leaves the
/// group unchanged — span-less render, exactly as before.
/// A [`SourceContext`] holding the project's `_quarto.yml`, so
/// project-level diagnostics anchored in it (a `project.render`
/// pattern that matched nothing, say) render an Ariadne snippet
/// instead of a bare byte offset.
///
/// The FileId is the one `quarto_yaml::parse_file` derived by hashing
/// the config path, which is what the diagnostics' `SourceInfo`
/// carries — the same trick [`attach_config_source`] plays for
/// coalesced per-page diagnostics.
fn config_source_context(candidates: &[PathBuf]) -> Option<SourceContext> {
    if candidates.is_empty() {
        return None;
    }
    let mut ctx = SourceContext::new();
    let mut registered = false;
    for path in candidates {
        registered |= quarto_core::config_sources::register_config_source(&mut ctx, path);
    }
    registered.then_some(ctx)
}

/// Diagnostic code of the per-page "brand file not referenced" warning,
/// which the summary prints once (bd-yl1bpj82).
const UNREFERENCED_BRAND_CODE: &str = "Q-5-37";

/// Split the per-page Q-5-37 diagnostics out of `entries` and collapse
/// them into one group (representative = the first, affected files = every
/// page that carried one), reusing the coalescer's "Affected files:" tail.
/// Returns the remaining entries untouched. `None` when no page warned.
fn collapse_unreferenced_brand<I>(
    entries: I,
) -> (
    Option<CoalescedDiagnostic>,
    Vec<(PathBuf, DiagnosticMessage, Option<SourceContext>)>,
)
where
    I: IntoIterator<Item = (PathBuf, DiagnosticMessage, Option<SourceContext>)>,
{
    let (brand, rest): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|(_, d, _)| d.code.as_deref() == Some(UNREFERENCED_BRAND_CODE));
    let group = brand
        .first()
        .map(|(_, representative, _)| CoalescedDiagnostic {
            representative: representative.clone(),
            source_context: None,
            affected_files: brand.iter().map(|(p, _, _)| p.clone()).collect(),
        });
    (group, rest)
}

fn attach_config_source(group: &mut CoalescedDiagnostic, candidates: &[PathBuf]) {
    let Some(loc) = group.representative.location.as_ref() else {
        return;
    };
    // Candidate-matched: only the file whose re-derived FileId equals
    // the diagnostic's resolved id gets registered (bind_config_source
    // no-ops when the group's own context already resolves the id, and
    // never binds a non-match). Candidates cover `_quarto.yml` plus
    // every discovered extension manifest (bd-r64mj1aa).
    let ctx = group.source_context.get_or_insert_with(SourceContext::new);
    quarto_core::config_sources::bind_config_source(
        ctx,
        loc,
        candidates.iter().map(PathBuf::as_path),
    );
}

// ====================================================================
// Panic boundary around per-diagnostic rendering (Task E1,
// bd-ariadne-config-span-char-boundary-panic-rkqmhzrg Phase 5)
//
// The panic this hardens against is not reachable today — Phases
// 1-4 of the epic already floor the bad source offsets that used to
// reach `quarto-error-reporting`'s renderers, and that crate now
// clamps to char boundaries itself. This section hardens the
// *class*: a diagnostic render that aborts an already-successful
// render (and discards every diagnostic queued behind it) is
// disproportionate however a bad offset might arise in the future.
// ====================================================================

/// Test-only fault-injection seam for [`render_diagnostic_guarded`].
///
/// Armed by setting `QUARTO_FAULT_INJECT_DIAGNOSTIC_RENDER=<N>`
/// (0-based): the Nth diagnostic rendered through
/// `render_diagnostic_guarded` in this process panics deliberately,
/// so tests can exercise the `catch_unwind` boundary without a real
/// bad source offset.
///
/// `cfg(debug_assertions)`-gated so arming it is structurally
/// impossible in a release build: the function — and every call to
/// it, since the call sites are gated the same way — does not exist
/// in that build. This is not a runtime check that could be left
/// armed by accident; the code is absent.
#[cfg(debug_assertions)]
static FAULT_INJECT_DIAGNOSTIC_RENDER_COUNTER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(debug_assertions)]
fn fault_inject_diagnostic_render(code: Option<&str>) {
    let Ok(raw) = std::env::var("QUARTO_FAULT_INJECT_DIAGNOSTIC_RENDER") else {
        return;
    };
    let Ok(target) = raw.parse::<usize>() else {
        return;
    };
    let seen =
        FAULT_INJECT_DIAGNOSTIC_RENDER_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if seen == target {
        panic!(
            "fault injection: QUARTO_FAULT_INJECT_DIAGNOSTIC_RENDER={target} (diagnostic {})",
            code.unwrap_or("<unknown>")
        );
    }
}

/// Render one diagnostic inside a panic boundary.
///
/// A diagnostic render (ariadne text, or JSON conversion under
/// `--json-errors`) runs after the render it describes has already
/// completed and its output already written — see the call sites in
/// `execute_single_doc` / `execute_project`, both of which call
/// `print_render_diagnostics` after the pipeline run and before
/// `should_exit_nonzero`. A panic while rendering *one* diagnostic
/// must not abort that already-successful render, nor discard every
/// diagnostic queued behind it.
///
/// Wraps exactly the render call passed in `render` — never any
/// surrounding mutation (e.g. [`attach_config_source`]'s `&mut`
/// binding, which callers run *before* calling this) — matching the
/// `catch_unwind(AssertUnwindSafe(..))` prior art in
/// `pass2_renderer.rs` / `orchestrator.rs`. Unlike that prior art, no
/// `AssertUnwindSafe` is needed here: every closure passed in only
/// borrows `&CoalescedDiagnostic` / `&DiagnosticMessage` /
/// `&SourceContext`, none of which carry interior mutability, so
/// they satisfy `UnwindSafe` on their own (verified by this function
/// compiling with an explicit, non-asserted `UnwindSafe` bound).
///
/// On a caught panic the diagnostic is dropped and a loud "internal
/// error rendering diagnostic `<code>`" line takes its place on
/// stderr — surfaced, not swallowed, but survivable. (The default
/// panic hook also prints its own `thread '...' panicked at ...`
/// line first; that is left in place, not suppressed.)
fn render_diagnostic_guarded<T>(
    code: Option<&str>,
    render: impl FnOnce() -> T + std::panic::UnwindSafe,
) -> Option<T> {
    match std::panic::catch_unwind(move || {
        #[cfg(debug_assertions)]
        fault_inject_diagnostic_render(code);
        render()
    }) {
        Ok(value) => Some(value),
        Err(_) => {
            eprintln!(
                "internal error rendering diagnostic {}",
                code.unwrap_or("<unknown>")
            );
            None
        }
    }
}

/// The path to name in a `while rendering <file>` line for a failed page,
/// or `None` when the rendered diagnostic already names it.
///
/// bd-render-failure-unattributed-yxe0v7th. A failed page is rendered by
/// [`CoalescedDiagnostic::to_text`], which names files *only* through the
/// diagnostic's own span — and deliberately omits the `Affected files:` tail
/// for singleton groups. So a page can die without the transcript containing
/// its name anywhere. Two ways that happens:
///
/// - **The span does not resolve.** Either the diagnostic carries no location
///   (an engine execution failure — `Error: Execution failed in knitr: R
///   process failed`), or it is bound to a buffer whose length it exceeds. The
///   ariadne renderer bails, *and* `to_text`'s `at <file>:<row>:<col>` fallback
///   is skipped along with it, leaving a bare title and problem statement.
/// - **The span resolves to a different file.** Engine-output parse errors
///   legitimately point into `<stem>.<engine>.rmarkdown`, not the `.qmd` the
///   author wrote. The frame is correct and worth showing, but on its own it
///   never tells the author which page to open.
///
/// Returns `None` for the ordinary case — a span resolving to the page being
/// rendered — so well-attributed output stays byte-identical. Also `None` for
/// multi-file groups, which already list their pages in the `Affected files:`
/// tail.
///
/// The resolution performed here mirrors `render_ariadne_source_context`:
/// root file id, then `map_offset(0, ctx)` (a *relative* offset — 0 is the
/// start of the span). If that pair succeeds, a frame renders; if it fails,
/// nothing does.
fn failure_attribution_line(group: &quarto_error_reporting::CoalescedDiagnostic) -> Option<String> {
    // A multi-file group prints an `Affected files:` tail already.
    if group.affected_files.len() != 1 {
        return None;
    }
    let input = group.affected_files.first()?;

    // Mirror `to_text_with_renderer`'s choice of location: the main one, else
    // the first located detail.
    let location = group.representative.location.as_ref().or_else(|| {
        group
            .representative
            .details
            .iter()
            .find_map(|d| d.location.as_ref())
    });

    let named = location
        .zip(group.source_context.as_ref())
        .and_then(|(loc, ctx)| {
            // Both must succeed for a frame to render.
            loc.map_offset(0, ctx)?;
            let file = ctx.get_file(loc.root_file_id()?)?;
            Some(file.path.clone())
        });

    // Compare on forward-slashed strings, not raw `Path`s. Registered paths
    // reach the source context in mixed conventions — the engine intermediate
    // is normalized through `quarto_util::to_forward_slashes`, while
    // `FileFailure.input` is a native `PathBuf`. On Windows a raw comparison
    // would never match, so every ordinary parse error would sprout a
    // redundant attribution line there and nowhere else.
    let input_key = quarto_util::to_forward_slashes(input);
    match named {
        // The frame names the very page that failed — nothing to add.
        Some(path) if path.replace('\\', "/") == input_key => None,
        // Resolves elsewhere (an engine intermediate), or not at all.
        _ => Some(input.display().to_string()),
    }
}

/// The text form of a render's diagnostics, decorated as `style`
/// allows: what `q2 render` prints on stderr (the process's resolved
/// stderr style, bd-be8ve52f), or the same content with no ANSI color
/// and no OSC 8 hyperlinks ([`StreamStyle::PLAIN`]). One function,
/// so the terminal and `q2 preview --static`'s browser overlay cannot
/// drift apart (bd-sl79jjiq Phase 1).
///
/// Kept verbatim from before bd-iey8o apart from returning a `String`;
/// the perf-stats emission lives one level up in
/// [`print_render_diagnostics`].
/// bd-mg3ckvp7 Phase 4: a config-anchored diagnostic (e.g. a Q-13-2
/// navbar miss) carries a location whose FileId is quarto_yaml's hash
/// of the config path, but per-document `SourceContext`s never
/// register that file — so the ariadne snippet silently dropped and
/// the warning named no source at all. Best-effort repair at print
/// time: when the group's location doesn't resolve in its carried
/// context and the FileId matches the project config file, register
/// the config's content under that id so the snippet renders. Any
/// failure (no config, hash mismatch, unreadable file) leaves the
/// group unchanged — span-less render, exactly as before.
fn format_render_diagnostics_text(
    summary: &quarto_core::project::orchestrator::ProjectRenderSummary,
    quiet: bool,
    config_sources: &[PathBuf],
    style: StreamStyle,
) -> String {
    let opts = text_render_options(style);
    let mut out = String::new();
    let mut line = |text: &str| {
        out.push_str(text);
        out.push('\n');
    };

    for failure in &summary.pass1_failures {
        // A full render reports the file as skipped by the profile pass;
        // a dry run checks exactly that pass, so the failure is the
        // finding itself (bd-render-dry-run-dyiq7d08).
        let prefix = if summary.dry_run.is_some() {
            "error:"
        } else {
            "warning: profile-pass skipped"
        };
        line(&format!(
            "{prefix} {}: {}",
            failure.input.display(),
            failure_error_text(failure, &opts)
        ));
    }
    // bd-9hlja: coalesce pass2_failures whose structured diagnostics
    // share a source location, so a single bad key in _quarto.yml
    // emits one report listing affected pages rather than N copies.
    // Non-structured failures (no diagnostics) take the legacy
    // single-line form as before.
    {
        use quarto_error_reporting::coalesce_by_source;

        let mut legacy_failures: Vec<&_> = Vec::new();
        let entries = summary
            .pass2_failures
            .iter()
            .filter(|f| {
                if f.diagnostics.is_empty() {
                    legacy_failures.push(*f);
                    false
                } else {
                    true
                }
            })
            .flat_map(|f| {
                f.diagnostics
                    .iter()
                    .map(move |d| (f.input.clone(), d.clone(), f.source_context.clone()))
            });
        for group in coalesce_by_source(entries) {
            let code = group.representative.code.as_deref();
            if let Some(text) =
                render_diagnostic_guarded(code, || group.to_text_with_options(&opts))
            {
                // bd-render-failure-unattributed-yxe0v7th: guarantee the
                // failing page is named even when the diagnostic's own span
                // cannot do it (or names an engine intermediate instead).
                if let Some(path) = failure_attribution_line(&group) {
                    line(&format!("error: while rendering {}", path));
                }
                line(&text);
            }
        }
        for failure in legacy_failures {
            line(&format!(
                "error: {}: {}",
                failure.input.display(),
                failure_error_text(failure, &opts)
            ));
        }
    }
    let project_ctx = config_source_context(config_sources);
    for diagnostic in &summary.project_diagnostics {
        let code = diagnostic.code.as_deref();
        if let Some(text) = render_diagnostic_guarded(code, || {
            diagnostic.to_text_with_options(project_ctx.as_ref(), &opts)
        }) {
            line(&text);
        }
    }

    // bd-mg3ckvp7: per-page diagnostics from *successful* renders go
    // through the same source-location coalescer as pass2_failures, so
    // a problem anchored in a shared file (a broken navbar href in
    // `_quarto.yml`, a bad shortcode in a shared include) emits once
    // with an "Affected files:" tail instead of once per page.
    // Coalescing is print-only: `diagnostic_counts()` / `--strict`
    // promotion ran on the un-coalesced per-page diagnostics above.
    if !quiet {
        use quarto_error_reporting::coalesce_by_source;

        let output_entries = summary.outputs.iter().flat_map(|result| {
            result.render_output.diagnostics.iter().map(|d| {
                (
                    result.input_path.clone(),
                    d.clone(),
                    Some(result.render_output.source_context.clone()),
                )
            })
        });
        // A dry run's Pass-1 warnings (no outputs exist) take the same
        // path: one report per shared location, an "Affected files:" tail.
        let pass1_entries = summary.pass1_diagnostics.iter().flat_map(|file| {
            file.diagnostics.iter().map(|d| {
                (
                    file.input.clone(),
                    d.clone(),
                    Some(file.source_context.clone()),
                )
            })
        });
        let entries = output_entries.chain(pass1_entries);
        // Q-5-37 (unreferenced brand file) is emitted once per page but
        // is one project-wide problem with no source span, so the
        // location coalescer would print it once per page.
        let (brand_group, entries) = collapse_unreferenced_brand(entries);
        let mut groups = coalesce_by_source(entries);
        groups.extend(brand_group);
        for mut group in groups {
            attach_config_source(&mut group, config_sources);
            let code = group.representative.code.as_deref();
            if let Some(text) =
                render_diagnostic_guarded(code, || group.to_text_with_options(&opts))
            {
                line(&text);
            }
        }
    }

    // bd-gi25b: when `--fail-fast` cut the render short, tell the user
    // the report isn't exhaustive. Only the text path carries this
    // note — the `--json-errors` path gets no extra field (a
    // programmatic caller passing `--fail-fast` already knows the
    // semantics).
    if summary.stopped_early {
        line("note: stopped at first error (--fail-fast); remaining files not checked");
    }

    out
}

/// Remove terminal escape sequences: CSI (`ESC [ … <final byte>`, the
/// SGR color codes) and OSC (`ESC ] … BEL` or `ESC ] … ESC \`, the OSC 8
/// hyperlinks). Any other two-byte escape is dropped with its
/// introducer. Text outside escapes is untouched.
pub(crate) fn strip_ansi_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                // Parameter and intermediate bytes run 0x20..=0x3F; the
                // sequence ends at the first byte in 0x40..=0x7E.
                for c in chars.by_ref() {
                    if ('\x40'..='\x7e').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                let mut prev_was_esc = false;
                for c in chars.by_ref() {
                    if c == '\x07' || (prev_was_esc && c == '\\') {
                        break;
                    }
                    prev_was_esc = c == '\x1b';
                }
            }
            Some(_) | None => {}
        }
    }
    out
}

/// The `-M` arguments of a render: the user's, then (for `--debug`) the keys it implies. Quarto 1
/// forces `keep-md`, `keep-tex` and `keep-typ` into the merged format metadata in debug mode
/// (`config/metadata.ts:129-134`); q2 states them in the runtime overlay, last so that an
/// explicit `-M latex-clean:true` does not undo the flag. `keep-md` applies to every format;
/// `keep-tex` and `latex-clean` are read only by the TeX compile (plan 6.5b), so other formats
/// are unaffected by them. `keep-typ` stays with `bd-pyxh7mit`.
fn debug_overlay_args(metadata: &[String], debug: bool) -> Vec<String> {
    let mut all = metadata.to_vec();
    if debug {
        all.push("keep-tex:true".to_string());
        all.push("latex-clean:false".to_string());
        all.push("keep-md:true".to_string());
    }
    all
}

/// Resolve format string to Format (without metadata)
pub(crate) fn resolve_format(format_str: &str) -> Result<Format> {
    Format::resolve(format_str, &quarto_core::early::EarlySettings::default())
        .map_err(|e| anyhow::anyhow!("{}", e))
}

/// The error for a format string that does not parse (plan 3.4). When it names a
/// `.lua` format key of an extension visible to a rendered document (the per-document list,
/// not the project's), the error is Q-16-19; otherwise it is the resolver's own `err`. The
/// resolver itself stays extension-free.
fn custom_writer_error(
    project: &ProjectContext,
    key: &str,
    documents: &[PathBuf],
    runtime: &dyn SystemRuntime,
    err: anyhow::Error,
) -> anyhow::Error {
    // With no named document the project's own directory stands in as the input.
    let fallback = [project.dir.join("_quarto.yml")];
    let inputs = if documents.is_empty() {
        &fallback[..]
    } else {
        documents
    };
    for input in inputs {
        let discovered =
            quarto_core::extension::discover_document_extensions(input, project, runtime);
        if let Some((extension, format_key)) =
            quarto_core::extension::custom_writer_format(key, &discovered.extensions)
        {
            let diagnostic = quarto_error_reporting::DiagnosticMessageBuilder::error(
                "Custom writer formats are not supported",
            )
            .with_code("Q-16-19")
            .problem(format!(
                "The extension '{extension}' provides the format `{format_key}`, which uses a \
                 custom Lua writer. Quarto 2 does not support custom writer formats yet."
            ))
            .add_hint("Choose another format the extension provides, or a built-in format.")
            .build();
            return anyhow::anyhow!("{}", diagnostic.to_text(None));
        }
    }
    err
}

/// What the format resolver decided for one render (F5a-D1).
struct ResolvedRender {
    /// The dispatch format: the project's for a whole-book render, otherwise
    /// the one named document's, or the project's when no single document is
    /// named.
    format: Format,
    project_format: Format,
    project_format_key: String,
    is_book: bool,
}

/// Decide the render's formats once the project is final (FR1-FR4, FR11,
/// FR18): the requested scope, the project's format, and each named file's
/// format. Refuses a format no render path supports (for every file that will
/// be named, before any render starts) and warns, once per distinct list,
/// when a layer declares several formats and none was requested (Q-20-8).
/// `runtime` must be the render's own (overlaid) runtime.
fn resolve_render_formats(
    project: &ProjectContext,
    mode: &RenderMode,
    args: &RenderArgs,
    runtime: &dyn SystemRuntime,
    single_input: Option<&Path>,
) -> std::result::Result<ResolvedRender, RenderAbort> {
    use quarto_core::format_resolution::{
        FormatResolution, resolve_document_format, resolve_project_format, resolve_render_scope,
    };

    let request = resolve_render_scope(project, mode, runtime);
    let to = args.to.as_deref();
    let project_resolution = resolve_project_format(project, &request, to, runtime);
    let is_book = project.project_kind() == ProjectKind::Book;
    let whole_book = is_book && request.value == quarto_core::BookScope::Book;

    let named: Vec<PathBuf> = match mode {
        RenderMode::ActivePage(page) => vec![page.clone()],
        RenderMode::Subset(set) => {
            let mut files: Vec<PathBuf> = set.iter().cloned().collect();
            files.sort();
            files
        }
        RenderMode::Full => Vec::new(),
    };
    let documents: Vec<FormatResolution> = if whole_book {
        Vec::new()
    } else {
        named
            .iter()
            .map(|path| resolve_document_format(project, path, None, &request, to, runtime))
            .collect()
    };
    let dispatch = match documents.as_slice() {
        [only] => only.clone(),
        _ => project_resolution.clone(),
    };

    // The refusal gate: every format a render will use, all judged before any
    // render starts.
    let mut judged: Vec<&FormatResolution> = vec![&dispatch];
    judged.extend(documents.iter());
    for resolution in judged {
        let format = match resolve_format(&resolution.key) {
            Ok(format) => format,
            Err(err) => {
                return Err(RenderAbort::Other(custom_writer_error(
                    project,
                    &resolution.key,
                    &named,
                    runtime,
                    err,
                )));
            }
        };
        // Native formats (HTML, revealjs) render in-process. Every
        // pandoc-hybrid format (`FormatIdentifier::is_pandoc_hybrid`) routes
        // through Pandoc via `render_qmd_to_pandoc`. Only non-hybrid,
        // non-native formats (future enum additions that have not yet gained a
        // pandoc target) are refused here.
        if !format.identifier.is_native() && !format.identifier.is_pandoc_hybrid() {
            return Err(RenderAbort::Other(anyhow::anyhow!(
                "Format '{}' is not yet supported.",
                format.identifier
            )));
        }
    }

    // Q-20-8: a layer declared several formats and this render picked one.
    let mut warned: Vec<(&[String], &str)> = Vec::new();
    for resolution in std::iter::once(&dispatch).chain(documents.iter()) {
        if resolution.requested {
            continue;
        }
        let entry = (resolution.all_keys.as_slice(), resolution.key.as_str());
        if warned.contains(&entry) {
            continue;
        }
        warned.push(entry);
        for diagnostic in
            quarto_core::format::multi_format_diagnostics(&resolution.all_keys, &resolution.key)
        {
            emit_cli_diagnostic(&diagnostic, args, &SourceContext::new(), single_input);
        }
    }

    let format = resolve_format(&dispatch.key).map_err(RenderAbort::Other)?;
    let project_format = resolve_format(&project_resolution.key).map_err(RenderAbort::Other)?;
    Ok(ResolvedRender {
        format,
        project_format,
        project_format_key: project_resolution.key,
        is_book,
    })
}

// ====================================================================
// --json-errors emission (bd-iey8o)
//
// All functions in this section write one JSON object per line to
// stderr. The wire shapes are `JsonDiagnostic` and `JsonPass1Failure`
// from `quarto-error-reporting`; each emitted object carries a
// `$schema` field pointing at the JSON Schema in the `schemas/`
// directory of the external `quarto-error-reporting` crate
// (posit-dev/quarto-error-reporting).
//
// Stdout is NEVER written by this module — the render outputs still
// go to disk (or to stdout via `--output -`); the diagnostics stream
// is stderr-only so machine consumers can split clearly.
// ====================================================================

/// Convert `diag` to its `JsonDiagnostic` wire form, with
/// `source_file` attributed (bd-gnw9asuo). Every `--json-errors`
/// conversion in this module goes through here, so a located record
/// always says which file its coordinates are in.
///
/// `rendered` is drawn plain, with no SGR color and no OSC-8 hyperlinks
/// (bd-ckbqmupi): the stream is for jq pipelines and agents, not a
/// terminal. Hyperlink targets travel structurally (`source_file`,
/// `origin.notebook_path`).
///
/// `fallback` is the file the caller knows the diagnostic is about
/// (the page being rendered, the project config); see
/// [`json_source_file`] for when it applies.
fn diagnostic_json(
    diag: &DiagnosticMessage,
    ctx: &SourceContext,
    fallback: Option<&Path>,
) -> JsonDiagnostic {
    let json = diagnostic_to_json_with_options(diag, ctx, &TextRenderOptions::plain());
    match json_source_file(diag, ctx, fallback) {
        Some(source_file) => with_source_file(json, source_file),
        None => json,
    }
}

/// The `source_file` for `diag`: the file its `start_line` /
/// `start_column` refer to.
///
/// That is not always the caller's file — a page render can report a
/// warning located in `_quarto.yml` (raw HTML in a page footer, say),
/// and tagging it with the page would point the coordinates at the
/// wrong file. So the file comes from the diagnostic's own location,
/// resolved through the same `SourceContext` (and the same
/// `map_offset(0, ..)`) that `diagnostic_to_json` uses for the
/// coordinates, following the rule `quarto-error-reporting` uses for
/// its text hyperlinks (`hyperlink_target`):
///
/// - a notebook-cell virtual file reports its notebook (the record's
///   `origin` carries the cell);
/// - a file on disk reports its own path;
/// - a resolved file that is not on disk (in-memory content) reports
///   nothing, since there is no file the coordinates could be opened in.
///
/// Only when there is no location, or it does not resolve, does the
/// caller's `fallback` apply: the record then has no coordinates, and
/// the fallback names the file it is about. Paths are absolute.
fn json_source_file(
    diag: &DiagnosticMessage,
    ctx: &SourceContext,
    fallback: Option<&Path>,
) -> Option<String> {
    let resolved = diag
        .location
        .as_ref()
        .and_then(|loc| loc.map_offset(0, ctx))
        .and_then(|mapped| ctx.get_file(mapped.file_id));
    let path = match resolved {
        Some(file) => match &file.metadata.origin {
            Some(quarto_source_map::FileOrigin::NotebookCell { notebook_path, .. }) => {
                PathBuf::from(notebook_path)
            }
            None => {
                let path = PathBuf::from(&file.path);
                if !path.exists() {
                    return None;
                }
                path
            }
        },
        None => fallback?.to_path_buf(),
    };
    Some(wire_path(&path))
}

/// A path as `--json-errors` spells it: absolute, without resolving
/// symlinks (`std::path::absolute` keeps the plain form on Windows,
/// unlike `canonicalize`'s `\\?\` prefix).
pub(crate) fn wire_path(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

/// A file failure's message, rendered with `opts`.
///
/// A failure with structured diagnostics is re-rendered from them, in
/// the same order and with the same separator as `ParseError::render`
/// (which produced `failure.error` with the default options), so the
/// result honors `opts`. A failure without them has only an opaque
/// message: it is plain text for every `QuartoError` variant today but
/// can embed text rendered elsewhere, so it is sanitized when `opts`
/// asks for no color.
fn failure_error_text(
    failure: &quarto_core::project::orchestrator::FileFailure,
    opts: &TextRenderOptions,
) -> String {
    match &failure.source_context {
        Some(ctx) if !failure.diagnostics.is_empty() => failure
            .diagnostics
            .iter()
            .filter_map(|d| {
                render_diagnostic_guarded(d.code.as_deref(), || {
                    d.to_text_with_options(Some(ctx), opts)
                })
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ if !opts.enable_color => strip_ansi_escapes(&failure.error),
        _ => failure.error.clone(),
    }
}

/// Print a diagnostic the CLI raises itself, outside the render
/// summary: ariadne text normally, one NDJSON record under
/// `--json-errors`. `ctx` resolves its location for the JSON record
/// (the text form keeps rendering span-less, as it always has);
/// `fallback` is the file it is about.
fn emit_cli_diagnostic(
    diagnostic: &DiagnosticMessage,
    args: &RenderArgs,
    ctx: &SourceContext,
    fallback: Option<&Path>,
) {
    let code = diagnostic.code.as_deref();
    if args.json_errors {
        if let Some(json) =
            render_diagnostic_guarded(code, || diagnostic_json(diagnostic, ctx, fallback))
        {
            emit_json_line(&json);
        }
    } else if let Some(text) = render_diagnostic_guarded(code, || {
        diagnostic.to_text_with_options(None, &stderr_text_options())
    }) {
        eprintln!("{}", text);
    }
}

/// JSON branch of `print_render_diagnostics`. Mirrors the structure
/// of the text branch (one source of diagnostics at a time) but
/// emits NDJSON instead.
fn print_render_diagnostics_json(
    summary: &quarto_core::project::orchestrator::ProjectRenderSummary,
    config_sources: &[PathBuf],
) {
    // Pass-1 failures: emit one JsonPass1Failure per failure. If the
    // failure has structured diagnostics + a source context, attach
    // them in JsonDiagnostic form (each attributed to its file). If
    // not, the wrapper still carries the source_file and error
    // string so the agent can route the error.
    for failure in &summary.pass1_failures {
        let diagnostics: Vec<JsonDiagnostic> = match &failure.source_context {
            Some(ctx) => failure
                .diagnostics
                .iter()
                .filter_map(|d| {
                    let code = d.code.as_deref();
                    render_diagnostic_guarded(code, || {
                        diagnostic_json(d, ctx, Some(&failure.input))
                    })
                })
                .collect(),
            None => Vec::new(),
        };
        emit_json_line(&JsonPass1Failure::new(
            wire_path(&failure.input),
            failure_error_text(failure, &TextRenderOptions::plain()),
            diagnostics,
        ));
    }

    // Pass-2 failures: emit each structured diagnostic as its own
    // JsonDiagnostic line. For failures with no structured
    // diagnostics, synthesize a single JsonDiagnostic from the
    // error string and the input path.
    for failure in &summary.pass2_failures {
        if failure.diagnostics.is_empty() {
            let diag = DiagnosticMessageBuilder::error("Render failed")
                .problem(failure_error_text(failure, &TextRenderOptions::plain()))
                .build();
            let code = diag.code.as_deref();
            if let Some(json) = render_diagnostic_guarded(code, || {
                diagnostic_json(&diag, &SourceContext::new(), Some(&failure.input))
            }) {
                emit_json_line(&json);
            }
            continue;
        }
        let ctx_owned;
        let ctx_ref: &SourceContext = match &failure.source_context {
            Some(c) => c,
            None => {
                ctx_owned = SourceContext::new();
                &ctx_owned
            }
        };
        for d in &failure.diagnostics {
            let code = d.code.as_deref();
            if let Some(json) = render_diagnostic_guarded(code, || {
                diagnostic_json(d, ctx_ref, Some(&failure.input))
            }) {
                emit_json_line(&json);
            }
        }
    }

    // Project-level diagnostics. Most (e.g. Q-PROJECT-EMPTY) are pure
    // project-scope with no span; those anchored in `_quarto.yml`
    // (the `project.render` glob diagnostics, Q-5-13/14/15) resolve
    // through the config's source context, which also attributes them
    // to `_quarto.yml`. Span-less ones are about the project as a
    // whole, so they name no file.
    let project_ctx = config_source_context(config_sources).unwrap_or_default();
    for diagnostic in &summary.project_diagnostics {
        let code = diagnostic.code.as_deref();
        if let Some(json) =
            render_diagnostic_guarded(code, || diagnostic_json(diagnostic, &project_ctx, None))
        {
            emit_json_line(&json);
        }
    }

    // A dry run's Pass-1 warnings on files that parsed: the same
    // JsonDiagnostic records a real render emits for them from Pass 2.
    for file in &summary.pass1_diagnostics {
        for d in &file.diagnostics {
            let code = d.code.as_deref();
            if let Some(json) = render_diagnostic_guarded(code, || {
                diagnostic_json(d, &file.source_context, Some(&file.input))
            }) {
                emit_json_line(&json);
            }
        }
    }

    // Per-page render diagnostics on successful outputs, attributed
    // to the file their location resolves into, else to the page.
    for result in &summary.outputs {
        for d in &result.render_output.diagnostics {
            let code = d.code.as_deref();
            if let Some(json) = render_diagnostic_guarded(code, || {
                diagnostic_json(
                    d,
                    &result.render_output.source_context,
                    Some(&result.input_path),
                )
            }) {
                emit_json_line(&json);
            }
        }
    }
}

/// Emit a `QuartoError::Parse` as one or more JSON diagnostics on
/// stderr. Each attached structured diagnostic becomes its own
/// `JsonDiagnostic` line, attributed by [`diagnostic_json`] (`input`
/// is the fallback file, when known). If the parse error has no structured
/// diagnostics, a single synthetic diagnostic is emitted from
/// the error string so callers still get a JSON line.
fn emit_parse_error_json(parse_error: &quarto_core::ParseError, input: Option<&Path>) {
    // Preserve any source context we can; ParseError owns one.
    let ctx = &parse_error.source_context;
    if parse_error.diagnostics.is_empty() {
        let diag = DiagnosticMessageBuilder::error("Parse error")
            .problem(parse_error.to_string())
            .build();
        emit_json_line(&diagnostic_json(&diag, ctx, input));
        return;
    }
    for d in &parse_error.diagnostics {
        emit_json_line(&diagnostic_json(d, ctx, input));
    }
}

/// Map a `DispatchError` to a `DiagnosticMessage` carrying its
/// `Q-7-N` code, then emit on stderr as one JSON line.
///
/// Codes are catalog entries in
/// `crates/quarto-error-catalog/error_catalog.json` — keep them
/// in sync.
fn emit_dispatch_error_json(e: &DispatchError) {
    // Structured parse diagnostics emit their real per-diagnostic
    // codes and source locations (bd-y56u1gl7); everything else gets
    // its Q-7-N classification.
    if let DispatchError::DiscoverParse(pe) = e {
        emit_parse_error_json(pe, None);
        return;
    }
    emit_json_line(&diagnostic_json(
        &dispatch_error_to_diagnostic(e),
        &SourceContext::new(),
        None,
    ));
}

fn dispatch_error_to_diagnostic(e: &DispatchError) -> DiagnosticMessage {
    match e {
        DispatchError::PathNotFound(p) => DiagnosticMessageBuilder::error("Input Path Not Found")
            .with_code("Q-7-2")
            .problem(format!("Input path does not exist: {}", p.display()))
            .add_hint("Check the path is correct and exists relative to the current directory.")
            .build(),
        DispatchError::NoInputAndNoProject(cwd) => {
            DiagnosticMessageBuilder::error("No Input and No Project")
                .with_code("Q-7-3")
                .problem(format!(
                    "No input given and no `_quarto.yml` found at or above {}",
                    cwd.display()
                ))
                .add_hint("Pass at least one `.qmd` path, or run from inside a Quarto project.")
                .build()
        }
        DispatchError::MultiArgNonProject => {
            DiagnosticMessageBuilder::error("Multiple Inputs Without a Project")
                .with_code("Q-7-4")
                .problem(
                    "Multiple input paths require a project (a `_quarto.yml`-rooted directory). \
                     To render a single standalone file, pass exactly one path."
                        .to_string(),
                )
                .build()
        }
        DispatchError::MultiProjectArgs { first, second } => {
            DiagnosticMessageBuilder::error("Inputs Span Multiple Projects")
                .with_code("Q-7-5")
                .problem(format!(
                    "Input paths span more than one project: {} and {}. \
                     Render one project at a time.",
                    first.display(),
                    second.display()
                ))
                .build()
        }
        DispatchError::NotInRenderList { path, project_dir } => {
            DiagnosticMessageBuilder::error("Input Excluded From Render List")
                .with_code("Q-7-6")
                .problem(format!(
                    "{} is excluded from the render list of project {}.",
                    path.display(),
                    project_dir.display()
                ))
                .add_hint(format!("{}.", render_list_exclusion_hint(path)))
                .build()
        }
        DispatchError::NoRenderableMatches { path } => {
            DiagnosticMessageBuilder::error("No Renderable Files Matched")
                .with_code("Q-7-7")
                .problem(format!(
                    "No renderable source files matched: {}",
                    path.display()
                ))
                .build()
        }
        // Normally unreachable through `emit_dispatch_error_json`
        // (which routes DiscoverParse to `emit_parse_error_json` for
        // multi-diagnostic + source-context fidelity); kept total so
        // direct callers still get the leading real diagnostic
        // rather than a stringified wrapper.
        DispatchError::DiscoverParse(pe) => pe.diagnostics.first().cloned().unwrap_or_else(|| {
            DiagnosticMessageBuilder::error("Project Discovery Failed")
                .with_code("Q-7-8")
                .problem(format!("Project discovery failed: {pe}"))
                .build()
        }),
        DispatchError::Discover(msg) => DiagnosticMessageBuilder::error("Project Discovery Failed")
            .with_code("Q-7-8")
            .problem(format!("Project discovery failed: {msg}"))
            .build(),
    }
}

/// Write one `serde_json` value to stderr followed by a newline.
/// Compact (single-line) JSON — that's the NDJSON contract.
fn emit_json_line<T: serde::Serialize>(value: &T) {
    match serde_json::to_string(value) {
        Ok(line) => eprintln!("{line}"),
        Err(e) => {
            // Should be impossible: our wire types are derived Serialize
            // structs with String / Option / Vec fields. Surface the
            // failure as plain text on stderr so it's still observable.
            eprintln!("(internal: failed to serialize diagnostic for --json-errors: {e})");
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn debug_appends_the_keep_keys_and_latex_clean_false_after_the_users_flags() {
        let user = vec!["latex-clean:true".to_string()];
        assert_eq!(debug_overlay_args(&user, false), user);
        assert_eq!(
            debug_overlay_args(&user, true),
            [
                "latex-clean:true",
                "keep-tex:true",
                "latex-clean:false",
                "keep-md:true"
            ]
        );
    }

    use super::*;

    use quarto_error_reporting::DiagnosticMessageBuilder;
    use quarto_error_reporting::coalesce::CoalescedDiagnostic;
    use quarto_source_map::SourceContext;

    /// bd-render-failure-unattributed-yxe0v7th.
    ///
    /// `format_render_diagnostics_text` names the failing file only for
    /// `legacy_failures` (failures with no structured diagnostics). Every
    /// other failure is rendered by `CoalescedDiagnostic::to_text()`, which
    /// relies entirely on the diagnostic's own span — and deliberately omits
    /// the `Affected files:` tail for singleton groups. So when the span
    /// cannot be resolved, or resolves to a file that is *not* the document
    /// being rendered (an engine intermediate), the known-good
    /// `FileFailure.input` is discarded and nothing names the page.
    ///
    /// These tests pin `failure_attribution_line`, the predicate that
    /// decides when to restore it.
    fn entry(file: &str, code: &str) -> (PathBuf, DiagnosticMessage, Option<SourceContext>) {
        (
            PathBuf::from(file),
            DiagnosticMessageBuilder::warning("w")
                .with_code(code)
                .build(),
            None,
        )
    }

    #[test]
    fn unreferenced_brand_collapses_to_one_group_listing_every_page() {
        let (group, rest) = collapse_unreferenced_brand(vec![
            entry("a.qmd", "Q-5-37"),
            entry("b.qmd", "Q-2-1"),
            entry("c.qmd", "Q-5-37"),
        ]);
        let group = group.expect("a brand group");
        assert_eq!(
            group.affected_files,
            vec![PathBuf::from("a.qmd"), PathBuf::from("c.qmd")]
        );
        assert!(group.to_text().contains("Affected files: a.qmd, c.qmd"));
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].1.code.as_deref(), Some("Q-2-1"));
    }

    #[test]
    fn no_brand_group_when_no_page_warned() {
        let (group, rest) = collapse_unreferenced_brand(vec![entry("a.qmd", "Q-2-1")]);
        assert!(group.is_none());
        assert_eq!(rest.len(), 1);
    }

    fn group(
        diagnostic: quarto_error_reporting::DiagnosticMessage,
        ctx: Option<SourceContext>,
        files: &[&str],
    ) -> CoalescedDiagnostic {
        CoalescedDiagnostic {
            representative: diagnostic,
            source_context: ctx,
            affected_files: files.iter().map(PathBuf::from).collect(),
        }
    }

    fn located_in(
        path: &str,
        content: &str,
        offset: usize,
    ) -> (quarto_error_reporting::DiagnosticMessage, SourceContext) {
        let mut ctx = SourceContext::new();
        let id = ctx.add_file(path.to_string(), Some(content.to_string()));
        let info = quarto_source_map::SourceInfo::from_range(
            id,
            quarto_source_map::Range {
                start: quarto_source_map::Location {
                    offset,
                    row: 0,
                    column: offset,
                },
                end: quarto_source_map::Location {
                    offset: offset + 1,
                    row: 0,
                    column: offset + 1,
                },
            },
        );
        let diag = DiagnosticMessageBuilder::error("Boom")
            .with_location(info)
            .build();
        (diag, ctx)
    }

    /// A diagnostic with no location at all (shape 2: the knitr
    /// execution failure, `location: None`). Nothing in the rendered text
    /// can name the page, so the attribution line must be supplied.
    #[test]
    fn attribution_added_for_location_less_diagnostic() {
        let diag =
            DiagnosticMessageBuilder::error("Execution failed in knitr: R process failed").build();
        let g = group(diag, None, &["/project/failing.qmd"]);

        assert_eq!(
            failure_attribution_line(&g).as_deref(),
            Some("/project/failing.qmd"),
        );
    }

    /// A diagnostic whose span resolves to the very file being rendered —
    /// the ordinary parse error. The ariadne frame already names it, so no
    /// extra line (existing output and its snapshots stay byte-identical).
    #[test]
    fn attribution_omitted_when_frame_already_names_the_file() {
        let (diag, ctx) = located_in("/project/bad.qmd", "hello world\n", 3);
        let g = group(diag, Some(ctx), &["/project/bad.qmd"]);

        assert_eq!(failure_attribution_line(&g), None);
    }

    /// Shape 1 after the engine-execution fix: the span legitimately
    /// resolves, but to the engine's `.rmarkdown` intermediate rather than
    /// the `.qmd` the user wrote. The frame is correct and useful, but the
    /// user still needs to be told which page died.
    #[test]
    fn attribution_added_when_frame_names_an_engine_intermediate() {
        let (diag, ctx) = located_in("/project/knit.knitr.rmarkdown", "{{< fa size=1x >}}\n", 3);
        let g = group(diag, Some(ctx), &["/project/knit.qmd"]);

        assert_eq!(
            failure_attribution_line(&g).as_deref(),
            Some("/project/knit.qmd"),
        );
    }

    /// A span pointing past the end of the file it is bound to does not
    /// resolve, so no frame renders — the exact silent-failure shape the
    /// strand reports. Attribution must be supplied.
    #[test]
    fn attribution_added_when_span_does_not_resolve() {
        let (diag, ctx) = located_in("/project/knit.qmd", "short\n", 4716);
        let g = group(diag, Some(ctx), &["/project/knit.qmd"]);

        assert_eq!(
            failure_attribution_line(&g).as_deref(),
            Some("/project/knit.qmd"),
        );
    }

    /// Registered paths reach the source context in mixed separator
    /// conventions — the engine intermediate is normalized through
    /// `to_forward_slashes`, while `FileFailure.input` stays a native
    /// `PathBuf`. Matching must survive that, or on Windows every ordinary
    /// parse error would gain a redundant attribution line.
    #[test]
    fn attribution_matching_is_separator_insensitive() {
        let (diag, ctx) = located_in("C:/project/bad.qmd", "hello world\n", 3);
        let g = group(diag, Some(ctx), &[r"C:\project\bad.qmd"]);

        assert_eq!(failure_attribution_line(&g), None);
    }

    /// A multi-file group already lists its pages in the `Affected files:`
    /// tail, so it needs no additional attribution line.
    #[test]
    fn attribution_omitted_for_multi_file_group() {
        let diag = DiagnosticMessageBuilder::error("Shared problem").build();
        let g = group(diag, None, &["/project/a.qmd", "/project/b.qmd"]);

        assert_eq!(failure_attribution_line(&g), None);
    }
    use quarto_core::FormatIdentifier;
    use quarto_system_runtime::NativeRuntime;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::TempDir;

    /// Forwards every [`SystemRuntime`] method to an inner
    /// [`NativeRuntime`] but counts `dir_list` invocations.
    ///
    /// Used by `classify_no_inputs_does_not_walk_cwd` (bd-nmkmi) to
    /// assert that the no-project short-circuit avoids the recursive
    /// `.qmd` scan. Pattern adapted from
    /// `quarto_core::project::listing::post_render_upgrade::substitute::tests::CountingRuntime`.
    struct RecordingRuntime {
        inner: NativeRuntime,
        dir_list_count: Arc<AtomicUsize>,
    }

    impl RecordingRuntime {
        fn new() -> Self {
            Self {
                inner: NativeRuntime::new(),
                dir_list_count: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn dir_list_count(&self) -> usize {
            self.dir_list_count.load(Ordering::SeqCst)
        }
    }

    #[async_trait::async_trait]
    impl quarto_system_runtime::SystemRuntime for RecordingRuntime {
        fn file_read(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            self.inner.file_read(p)
        }
        fn file_write(&self, p: &Path, c: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.file_write(p, c)
        }
        fn path_exists(
            &self,
            p: &Path,
            k: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            self.inner.path_exists(p, k)
        }
        fn canonicalize(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            self.inner.canonicalize(p)
        }
        fn path_metadata(
            &self,
            p: &Path,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
            self.inner.path_metadata(p)
        }
        fn file_copy(&self, s: &Path, d: &Path) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.file_copy(s, d)
        }
        fn path_rename(&self, o: &Path, n: &Path) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.path_rename(o, n)
        }
        fn file_remove(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.file_remove(p)
        }
        fn dir_create(&self, p: &Path, r: bool) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.dir_create(p, r)
        }
        fn dir_remove(&self, p: &Path, r: bool) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.dir_remove(p, r)
        }
        fn dir_list(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
            self.dir_list_count.fetch_add(1, Ordering::SeqCst);
            self.inner.dir_list(p)
        }
        fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            self.inner.cwd()
        }
        fn temp_dir(
            &self,
            t: &str,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::TempDir> {
            self.inner.temp_dir(t)
        }
        fn exec_pipe(
            &self,
            c: &str,
            a: &[&str],
            s: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            self.inner.exec_pipe(c, a, s)
        }
        fn exec_command(
            &self,
            c: &str,
            a: &[&str],
            s: Option<&[u8]>,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
            self.inner.exec_command(c, a, s)
        }
        fn env_get(&self, n: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
            self.inner.env_get(n)
        }
        fn env_all(
            &self,
        ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
        {
            self.inner.env_all()
        }
        async fn fetch_url(
            &self,
            u: &str,
        ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
            self.inner.fetch_url(u).await
        }
        fn os_name(&self) -> &'static str {
            self.inner.os_name()
        }
        fn arch(&self) -> &'static str {
            self.inner.arch()
        }
        fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
            self.inner.cpu_time()
        }
        fn xdg_dir(
            &self,
            k: quarto_system_runtime::XdgDirKind,
            s: Option<&Path>,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            self.inner.xdg_dir(k, s)
        }
        fn stdout_write(&self, d: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.stdout_write(d)
        }
        fn stderr_write(&self, d: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.stderr_write(d)
        }
    }

    // === Format helpers (pre-existing) =====================================

    #[test]
    fn test_resolve_format_html() {
        let format = resolve_format("html").unwrap();
        assert_eq!(format.identifier, FormatIdentifier::Html);
        assert_eq!(format.output_extension, "html");
        assert!(format.native_pipeline);
    }

    #[test]
    fn test_resolve_format_pdf() {
        let format = resolve_format("pdf").unwrap();
        assert_eq!(format.identifier, FormatIdentifier::Pdf);
        assert_eq!(format.output_extension, "pdf");
        assert!(!format.native_pipeline);
    }

    #[test]
    fn test_resolve_format_unknown() {
        // from_format_string returns an error for unknown formats
        assert!(resolve_format("unknown").is_err());
    }

    // === classify_inputs tests =============================================

    // Same function the runtime seam uses, so expected paths share its spelling.
    fn canonical(p: &Path) -> PathBuf {
        quarto_system_runtime::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
    }

    fn write_file(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
    }

    /// Build a website project with the listed `.qmd` paths (each
    /// path is relative to the project root). Optional `render`
    /// patterns go into `_quarto.yml`.
    fn make_project(temp: &TempDir, files: &[&str], render_patterns: Option<&[&str]>) -> PathBuf {
        let dir = canonical(temp.path());
        let yml = if let Some(globs) = render_patterns {
            let listed = globs
                .iter()
                .map(|g| format!("    - {g}"))
                .collect::<Vec<_>>()
                .join("\n");
            format!("project:\n  type: website\n  output-dir: _site\n  render:\n{listed}\n")
        } else {
            "project:\n  type: website\n  output-dir: _site\n".to_string()
        };
        write_file(&dir.join("_quarto.yml"), &yml);
        for f in files {
            write_file(
                &dir.join(f),
                &format!("---\ntitle: {f}\n---\n\nContent of {f}.\n"),
            );
        }
        dir
    }

    /// Build a `type: default` project (no `output-dir`, so the
    /// resolved output dir equals the project root). Mirrors the
    /// minimal `_quarto.yml` users hand-write.
    fn make_default_project(temp: &TempDir, files: &[&str]) -> PathBuf {
        let dir = canonical(temp.path());
        write_file(&dir.join("_quarto.yml"), "project:\n  type: default\n");
        for f in files {
            write_file(
                &dir.join(f),
                &format!("---\ntitle: {f}\n---\n\nContent of {f}.\n"),
            );
        }
        dir
    }

    /// Build a loose directory (no `_quarto.yml`) with the listed
    /// `.qmd` files.
    fn make_loose_dir(temp: &TempDir, files: &[&str]) -> PathBuf {
        let dir = canonical(temp.path());
        for f in files {
            write_file(
                &dir.join(f),
                &format!("---\ntitle: {f}\n---\n\nContent of {f}.\n"),
            );
        }
        dir
    }

    #[test]
    fn classify_no_args_in_project_returns_full_project() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["index.qmd", "about.qmd"], None);
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&[], &project, &runtime, None).unwrap();
        assert_eq!(
            target,
            RenderTarget::FullProject {
                project_dir: project.clone()
            }
        );
    }

    /// bd-y56u1gl7: a structured parse error from project discovery
    /// (here: Q-5-17 unknown `project.type`) must survive
    /// classification as a `ParseError`, not be flattened into the
    /// `Discover(String)` variant.
    #[test]
    fn classify_project_with_unknown_type_yields_structured_parse_error() {
        let temp = TempDir::new().unwrap();
        let dir = canonical(temp.path());
        write_file(&dir.join("_quarto.yml"), "project:\n  type: posit-docs\n");
        write_file(&dir.join("index.qmd"), "---\ntitle: x\n---\n");
        let runtime = NativeRuntime::new();
        let err = classify_inputs(&[], &dir, &runtime, None).unwrap_err();
        let DispatchError::DiscoverParse(pe) = err else {
            panic!("expected DiscoverParse, got {err:?}");
        };
        assert_eq!(pe.diagnostics.len(), 1);
        assert_eq!(pe.diagnostics[0].code.as_deref(), Some("Q-5-17"));
    }

    #[test]
    fn classify_no_args_outside_project_errors() {
        let temp = TempDir::new().unwrap();
        let dir = make_loose_dir(&temp, &["foo.qmd"]);
        let runtime = NativeRuntime::new();
        let err = classify_inputs(&[], &dir, &runtime, None).unwrap_err();
        assert!(
            matches!(err, DispatchError::NoInputAndNoProject(_)),
            "expected NoInputAndNoProject, got {err:?}"
        );
    }

    /// bd-nmkmi regression: `q2 render` with no args in a directory
    /// that has no ancestor `_quarto.yml` must not walk the cwd
    /// looking for `.qmd` files. The walk's output is discarded; the
    /// result is always `NoInputAndNoProject`. In a large tree this
    /// walk was the user-observed multi-second "freeze."
    ///
    /// The assertion is that `dir_list` is never invoked — a
    /// wall-clock-independent expression of "no directory scan
    /// happened."
    #[test]
    fn classify_no_inputs_does_not_walk_cwd() {
        let temp = TempDir::new().unwrap();
        let dir = canonical(temp.path());
        // Populate a subdirectory so a stray walker would have
        // something to descend into. Pre-fix, `dir_list_count`
        // observes at least 2 (cwd + `sub/`). Post-fix it's exactly 0.
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        write_file(&dir.join("sub/decoy.qmd"), "---\ntitle: decoy\n---\n");

        let runtime = RecordingRuntime::new();
        let err = classify_inputs(&[], &dir, &runtime, None).unwrap_err();
        assert!(
            matches!(err, DispatchError::NoInputAndNoProject(_)),
            "expected NoInputAndNoProject, got {err:?}"
        );
        assert_eq!(
            runtime.dir_list_count(),
            0,
            "classify_no_inputs should short-circuit before walking the cwd \
             when no ancestor `_quarto.yml` exists; observed {} dir_list call(s)",
            runtime.dir_list_count(),
        );
    }

    /// bd-nmkmi regression sanity: when `q2 render` is run with no
    /// args from a subdirectory of a real project, classification
    /// still walks up to the project root and returns `FullProject`.
    /// The short-circuit must not break this case.
    #[test]
    fn classify_no_args_from_project_subdir_returns_full_project() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["index.qmd", "sub/a.qmd", "sub/sub2/b.qmd"], None);
        let nested = project.join("sub").join("sub2");
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&[], &nested, &runtime, None).unwrap();
        assert_eq!(
            target,
            RenderTarget::FullProject {
                project_dir: project,
            }
        );
    }

    #[test]
    fn classify_one_qmd_in_project_returns_subset() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["index.qmd", "about.qmd"], None);
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&["about.qmd".into()], &project, &runtime, None).unwrap();
        assert_eq!(
            target,
            RenderTarget::Subset {
                project_dir: project.clone(),
                targets: vec![project.join("about.qmd")],
            }
        );
    }

    #[test]
    fn classify_one_qmd_outside_project_returns_single_doc() {
        let temp = TempDir::new().unwrap();
        let dir = make_loose_dir(&temp, &["foo.qmd"]);
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&["foo.qmd".into()], &dir, &runtime, None).unwrap();
        assert_eq!(target, RenderTarget::SingleDoc(dir.join("foo.qmd")));
    }

    #[test]
    fn classify_directory_pointing_at_project_root_returns_full_project() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["index.qmd", "about.qmd"], None);
        let cwd = canonical(temp.path()); // any cwd
        let runtime = NativeRuntime::new();
        let target = classify_inputs(
            &[project.to_string_lossy().into_owned()],
            &cwd,
            &runtime,
            None,
        )
        .unwrap();
        assert_eq!(
            target,
            RenderTarget::FullProject {
                project_dir: project
            }
        );
    }

    #[test]
    fn classify_subdirectory_returns_subset() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["top.qmd", "sub/a.qmd", "sub/b.qmd"], None);
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&["sub".into()], &project, &runtime, None).unwrap();
        match target {
            RenderTarget::Subset {
                project_dir,
                targets,
            } => {
                assert_eq!(project_dir, project);
                let mut names: Vec<_> = targets
                    .iter()
                    .map(|p| {
                        p.strip_prefix(&project)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/")
                    })
                    .collect();
                names.sort();
                assert_eq!(names, vec!["sub/a.qmd", "sub/b.qmd"]);
            }
            other => panic!("expected Subset, got {other:?}"),
        }
    }

    #[test]
    fn classify_multiple_qmd_returns_subset_union() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["a.qmd", "b.qmd", "c.qmd"], None);
        let runtime = NativeRuntime::new();
        let target =
            classify_inputs(&["a.qmd".into(), "b.qmd".into()], &project, &runtime, None).unwrap();
        match target {
            RenderTarget::Subset {
                project_dir,
                targets,
            } => {
                assert_eq!(project_dir, project);
                let mut names: Vec<_> = targets
                    .iter()
                    .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                assert_eq!(names, vec!["a.qmd", "b.qmd"]);
            }
            other => panic!("expected Subset, got {other:?}"),
        }
    }

    #[test]
    fn classify_qmd_excluded_by_render_list_errors() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["a.qmd", "b.qmd"], Some(&["a.qmd"]));
        let runtime = NativeRuntime::new();
        let err = classify_inputs(&["b.qmd".into()], &project, &runtime, None).unwrap_err();
        match err {
            DispatchError::NotInRenderList { path, project_dir } => {
                assert_eq!(path, project.join("b.qmd"));
                assert_eq!(project_dir, project);
            }
            other => panic!("expected NotInRenderList, got {other:?}"),
        }
    }

    /// Recursively copy `src` into `dst` (dst is created). Used by T8b to
    /// install the committed echo-engine extension fixture
    /// (`crates/quarto-core/tests/fixtures/extensions/echo-engine`) into a
    /// temp project's `_extensions/`.
    fn copy_dir(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let from = entry.path();
            let to = dst.join(entry.file_name());
            if from.is_dir() {
                copy_dir(&from, &to);
            } else {
                std::fs::copy(&from, &to).unwrap();
            }
        }
    }

    /// An engine-claimed extension passes gate 1 and is admitted by
    /// `classify_inputs` **when a `render:` pattern selects it**.
    ///
    /// Preserves the original T8b intent (engine extensions are not rejected
    /// out of hand) under the discovery rule that supersedes runbook D1:
    /// auto-discovery is `**/*.qmd` only, so the pattern is what puts `a.echo`
    /// into `project.files`.
    ///
    /// Named revert: drop the `.echo` extension from the discovery-set union
    /// (`RenderableExtensions::fixed()` in `project/mod.rs`'s `discover`) and
    /// `a.echo` fails gate 1 even with the pattern -> `NotInRenderList` -> RED.
    #[test]
    fn classify_echo_file_admitted_when_listed_in_render() {
        let (dir, _temp) = echo_project_with_render(Some(
            "project:\n  type: default\n  render:\n    - \"**/*.qmd\"\n    - \"**/*.echo\"\n",
        ));
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&["a.echo".into()], &dir, &runtime, None)
            .unwrap_or_else(|e| panic!("a listed a.echo must be admitted: {e:?}"));
        match target {
            RenderTarget::Subset {
                project_dir,
                targets,
            } => {
                assert_eq!(project_dir, dir);
                assert_eq!(targets, vec![dir.join("a.echo")]);
            }
            other => panic!("expected Subset admitting a.echo, got {other:?}"),
        }
    }

    /// Without a `render:` pattern, an explicitly-named engine-claimed file is
    /// refused — exactly as `.md` and `_partial.qmd` already are.
    ///
    /// This is a BEHAVIOR CHANGE introduced by superseding D1, not a
    /// pre-existing wart: under D1 `.echo` was auto-discovered, so
    /// `q2 render a.echo` worked. It documents the consequence rather than
    /// endorsing it — whether q2 should render an explicitly-named file that
    /// no pattern selects is an open question (Quarto 1 does, silently, with
    /// output written beside the source). If that question is answered
    /// "render it", this test changes with that work.
    #[test]
    fn classify_unlisted_echo_file_is_refused() {
        let (dir, _temp) = echo_project_with_render(None);
        let runtime = NativeRuntime::new();
        let err = classify_inputs(&["a.echo".into()], &dir, &runtime, None)
            .expect_err("an unlisted a.echo must be refused, like an unlisted .md");
        assert!(
            matches!(err, DispatchError::NotInRenderList { .. }),
            "expected NotInRenderList, got {err:?}"
        );
    }

    /// Shared fixture for the two tests above: a project with the committed
    /// echo-engine extension installed and one `a.echo` file. `render` is the
    /// full `_quarto.yml` body, or `None` for the bare default.
    fn echo_project_with_render(render: Option<&str>) -> (PathBuf, TempDir) {
        let temp = TempDir::new().unwrap();
        let dir = canonical(temp.path());
        write_file(
            &dir.join("_quarto.yml"),
            render.unwrap_or("project:\n  type: default\n"),
        );
        write_file(
            &dir.join("index.qmd"),
            "---\ntitle: Index\n---\n\nContent.\n",
        );
        let fixture_ext = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../quarto-core/tests/fixtures/extensions/echo-engine");
        assert!(
            fixture_ext.exists(),
            "echo-engine fixture missing: {}",
            fixture_ext.display()
        );
        copy_dir(&fixture_ext, &dir.join("_extensions/echo-engine"));
        // The committed bundle is deleted (plan1c3: hermetic fixtures are
        // regenerated at test time). These classify-only paths never execute
        // the engine — they only need the bundle to EXIST for
        // `build_engine_registry`'s bundle-exists guard.
        write_file(
            &dir.join("_extensions/echo-engine/dist/echo-engine.js"),
            "// stub for registry existence check\n",
        );
        write_file(&dir.join("a.echo"), "Whole-file echo body.\n");
        (dir, temp)
    }

    #[test]
    fn classify_underscore_qmd_errors() {
        // `_partial.qmd` is excluded by discovery's underscore rule
        // and should surface as NotInRenderList — same UX as
        // render-list-excluded.
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["main.qmd", "_partial.qmd"], None);
        let runtime = NativeRuntime::new();
        let err = classify_inputs(&["_partial.qmd".into()], &project, &runtime, None).unwrap_err();
        assert!(
            matches!(err, DispatchError::NotInRenderList { .. }),
            "expected NotInRenderList, got {err:?}"
        );
    }

    #[test]
    fn classify_directory_with_no_qmd_errors() {
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["main.qmd"], None);
        // Empty subdirectory.
        std::fs::create_dir_all(project.join("empty")).unwrap();
        let runtime = NativeRuntime::new();
        let err = classify_inputs(&["empty".into()], &project, &runtime, None).unwrap_err();
        match err {
            DispatchError::NoRenderableMatches { path } => {
                assert_eq!(path, project.join("empty"));
            }
            other => panic!("expected NoRenderableMatches, got {other:?}"),
        }
    }

    #[test]
    fn classify_multi_arg_spans_two_projects_errors() {
        let temp1 = TempDir::new().unwrap();
        let temp2 = TempDir::new().unwrap();
        let p1 = make_project(&temp1, &["a.qmd"], None);
        let p2 = make_project(&temp2, &["b.qmd"], None);
        let cwd = canonical(temp1.path());
        let runtime = NativeRuntime::new();
        let err = classify_inputs(
            &[
                p1.join("a.qmd").to_string_lossy().into_owned(),
                p2.join("b.qmd").to_string_lossy().into_owned(),
            ],
            &cwd,
            &runtime,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, DispatchError::MultiProjectArgs { .. }),
            "expected MultiProjectArgs, got {err:?}"
        );
    }

    #[test]
    fn classify_multi_arg_outside_project_errors() {
        let temp = TempDir::new().unwrap();
        let dir = make_loose_dir(&temp, &["a.qmd", "b.qmd"]);
        let runtime = NativeRuntime::new();
        let err =
            classify_inputs(&["a.qmd".into(), "b.qmd".into()], &dir, &runtime, None).unwrap_err();
        assert!(
            matches!(err, DispatchError::MultiArgNonProject),
            "expected MultiArgNonProject, got {err:?}"
        );
    }

    #[test]
    fn classify_nonexistent_path_errors() {
        let temp = TempDir::new().unwrap();
        let dir = canonical(temp.path());
        let runtime = NativeRuntime::new();
        let err =
            classify_inputs(&["does-not-exist.qmd".into()], &dir, &runtime, None).unwrap_err();
        assert!(
            matches!(err, DispatchError::PathNotFound(_)),
            "expected PathNotFound, got {err:?}"
        );
    }

    #[test]
    fn classify_one_qmd_in_default_project_succeeds() {
        // Regression for the post-websites-merge bug: a
        // `_quarto.yml` with `project: { type: default }` (no
        // explicit render list, no output-dir) used to make
        // discovery exclude every file because `output_dir` defaults
        // to the project root and the walker rejected anything that
        // started with the output dir. After the fix, naming the only
        // `.qmd` in the project should classify successfully — and
        // because that file is the entire project file list, it
        // collapses to FullProject.
        let temp = TempDir::new().unwrap();
        let project = make_default_project(&temp, &["index.qmd"]);
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&["index.qmd".into()], &project, &runtime, None).unwrap();
        assert_eq!(
            target,
            RenderTarget::FullProject {
                project_dir: project,
            },
        );
    }

    #[test]
    fn classify_no_args_in_default_project_returns_full_project() {
        // Companion to `classify_one_qmd_in_default_project_succeeds`:
        // running `q2 render` with no args inside a default project
        // returns FullProject. Pre-fix this also "succeeded" but with
        // an empty file list, so the subsequent render silently
        // produced no output. The classification step itself looks
        // identical; the empty-render-set diagnostic in Phase 2 will
        // catch the silent-no-output case downstream.
        let temp = TempDir::new().unwrap();
        let project = make_default_project(&temp, &["index.qmd", "about.qmd"]);
        let runtime = NativeRuntime::new();
        let target = classify_inputs(&[], &project, &runtime, None).unwrap();
        assert_eq!(
            target,
            RenderTarget::FullProject {
                project_dir: project,
            },
        );
    }

    #[test]
    fn classify_subset_covering_all_files_collapses_to_full_project() {
        // If the user names every file in the project explicitly, we
        // collapse to FullProject (Mode A). It's functionally
        // identical and avoids the dependency-graph augmentation cost.
        let temp = TempDir::new().unwrap();
        let project = make_project(&temp, &["a.qmd", "b.qmd"], None);
        let runtime = NativeRuntime::new();
        let target =
            classify_inputs(&["a.qmd".into(), "b.qmd".into()], &project, &runtime, None).unwrap();
        assert_eq!(
            target,
            RenderTarget::FullProject {
                project_dir: project
            }
        );
    }

    #[test]
    fn classify_subset_covering_all_files_of_a_book_stays_a_subset() {
        // A Book project is the exception to the collapse: whether naming
        // every file is the whole-book render depends on the files' formats
        // and on which are chapters, which the orchestrator decides.
        let temp = TempDir::new().unwrap();
        let dir = canonical(temp.path());
        write_file(
            &dir.join("_quarto.yml"),
            "project:\n  type: book\nbook:\n  title: B\n  chapters:\n    - a.qmd\n    - b.qmd\n",
        );
        for f in ["a.qmd", "b.qmd"] {
            write_file(&dir.join(f), "# H\n");
        }
        let runtime = NativeRuntime::new();
        let target =
            classify_inputs(&["a.qmd".into(), "b.qmd".into()], &dir, &runtime, None).unwrap();
        assert!(
            matches!(&target, RenderTarget::Subset { targets, .. } if targets.len() == 2),
            "{target:?}"
        );
    }

    // === run_clean_cache tests =============================================

    /// Helper: write a fake profile-cache file under
    /// `<project>/.quarto/cache/profiles/<key>` so we can verify it's
    /// gone after `run_clean_cache`.
    fn populate_profile_cache(project_dir: &Path, key: &str, bytes: &[u8]) {
        let p = project_dir.join(".quarto/cache/profiles").join(key);
        write_file(&p, "");
        std::fs::write(&p, bytes).unwrap();
    }

    fn populate_sass_cache(project_dir: &Path, key: &str, bytes: &[u8]) {
        let p = project_dir.join(".quarto/cache/sass").join(key);
        write_file(&p, "");
        std::fs::write(&p, bytes).unwrap();
    }

    fn write_nav_config_hash(project_dir: &Path, contents: &str) {
        let p = project_dir.join(".quarto/cache/nav-config-hash");
        write_file(&p, contents);
    }

    #[test]
    fn clean_cache_wipes_profiles_namespace() {
        let temp = TempDir::new().unwrap();
        let project = canonical(temp.path());
        populate_profile_cache(&project, "abc123", b"profile-bytes");
        let profile_path = project.join(".quarto/cache/profiles/abc123");
        assert!(
            profile_path.exists(),
            "fixture: profile cache file should exist"
        );

        let runtime = NativeRuntime::with_cache_dir(project.join(".quarto/cache"));
        run_clean_cache(&runtime, &project).unwrap();

        assert!(
            !profile_path.exists(),
            "profile cache file should be removed"
        );
    }

    #[test]
    fn clean_cache_removes_nav_config_hash_when_present() {
        let temp = TempDir::new().unwrap();
        let project = canonical(temp.path());
        write_nav_config_hash(&project, "deadbeef");
        let hash_path = project.join(".quarto/cache/nav-config-hash");
        assert!(hash_path.exists());

        let runtime = NativeRuntime::with_cache_dir(project.join(".quarto/cache"));
        run_clean_cache(&runtime, &project).unwrap();

        assert!(!hash_path.exists(), "nav-config-hash should be removed");
    }

    #[test]
    fn clean_cache_no_op_on_missing_nav_config_hash() {
        let temp = TempDir::new().unwrap();
        let project = canonical(temp.path());
        // No nav-config-hash file written.
        let runtime = NativeRuntime::with_cache_dir(project.join(".quarto/cache"));
        // Should succeed without error.
        run_clean_cache(&runtime, &project).unwrap();
    }

    #[test]
    fn clean_cache_preserves_sass_namespace() {
        let temp = TempDir::new().unwrap();
        let project = canonical(temp.path());
        populate_profile_cache(&project, "p1", b"p");
        populate_sass_cache(&project, "s1", b"s");

        let runtime = NativeRuntime::with_cache_dir(project.join(".quarto/cache"));
        run_clean_cache(&runtime, &project).unwrap();

        assert!(
            !project.join(".quarto/cache/profiles/p1").exists(),
            "profiles entry should be removed"
        );
        assert!(
            project.join(".quarto/cache/sass/s1").exists(),
            "sass entry should be preserved"
        );
    }

    // === render_summary_line tests =========================================

    #[test]
    fn summary_line_none_for_single_file() {
        assert_eq!(render_summary_line(true, 1, 1, Path::new("/tmp/out")), None);
    }

    #[test]
    fn summary_line_for_multi_file_project_full() {
        assert_eq!(
            render_summary_line(false, 5, 5, Path::new("/tmp/_site")),
            Some("Rendered 5 of 5 files to /tmp/_site".to_string())
        );
    }

    #[test]
    fn summary_line_for_multi_file_project_partial() {
        assert_eq!(
            render_summary_line(false, 5, 1, Path::new("/tmp/_site")),
            Some("Rendered 1 of 5 files to /tmp/_site".to_string())
        );
    }

    #[test]
    fn summary_line_zero_rendered_still_emits() {
        // All pages failed Pass-2 — rendered=0. Still informative.
        assert_eq!(
            render_summary_line(false, 3, 0, Path::new("/tmp/_site")),
            Some("Rendered 0 of 3 files to /tmp/_site".to_string())
        );
    }

    // === bd-ooleh: error/warning counts clause ============================

    fn counts(errors: usize, warnings: usize) -> DiagnosticCounts {
        DiagnosticCounts { errors, warnings }
    }

    #[test]
    fn counts_clause_none_when_clean() {
        assert_eq!(format_counts_clause(&counts(0, 0), false), None);
        assert_eq!(format_counts_clause(&counts(0, 0), true), None);
    }

    #[test]
    fn counts_clause_errors_only() {
        assert_eq!(
            format_counts_clause(&counts(1, 0), false),
            Some("1 error".to_string())
        );
        assert_eq!(
            format_counts_clause(&counts(3, 0), false),
            Some("3 errors".to_string())
        );
    }

    #[test]
    fn counts_clause_warnings_only() {
        assert_eq!(
            format_counts_clause(&counts(0, 1), false),
            Some("1 warning".to_string())
        );
        assert_eq!(
            format_counts_clause(&counts(0, 5), false),
            Some("5 warnings".to_string())
        );
    }

    #[test]
    fn counts_clause_both_errors_and_warnings() {
        assert_eq!(
            format_counts_clause(&counts(3, 5), false),
            Some("3 errors, 5 warnings".to_string())
        );
    }

    #[test]
    fn counts_clause_singular_plural_edges() {
        assert_eq!(
            format_counts_clause(&counts(1, 1), false),
            Some("1 error, 1 warning".to_string())
        );
        assert_eq!(
            format_counts_clause(&counts(2, 1), false),
            Some("2 errors, 1 warning".to_string())
        );
    }

    #[test]
    fn counts_clause_color_wraps_counts_in_ansi() {
        // Errors red (31), warnings yellow (33), each reset (0).
        let clause = format_counts_clause(&counts(2, 1), true).unwrap();
        assert!(
            clause.contains("\x1b[31m2 errors\x1b[0m"),
            "got: {clause:?}"
        );
        assert!(
            clause.contains("\x1b[33m1 warning\x1b[0m"),
            "got: {clause:?}"
        );
    }

    #[test]
    fn counts_clause_no_color_has_no_ansi() {
        let clause = format_counts_clause(&counts(2, 1), false).unwrap();
        assert!(!clause.contains('\x1b'), "got: {clause:?}");
    }

    // === bd-yjs54ptg (GH #220): --strict exit gate ===

    use quarto_core::project::orchestrator::ProjectRenderSummary;
    use quarto_error_reporting::DiagnosticMessage;

    /// Build a summary carrying only project-level diagnostics.
    /// `RenderToFileResult` (the default `O`) has no `Default`, so
    /// the fields are spelled out; per-output coverage lives in the
    /// orchestrator's own `promote_warnings_*` tests and the
    /// strict_mode integration tests.
    fn summary_with(project_diagnostics: Vec<DiagnosticMessage>) -> ProjectRenderSummary {
        ProjectRenderSummary {
            outputs: Vec::new(),
            pass1_failures: Vec::new(),
            pass2_failures: Vec::new(),
            project_diagnostics,
            stopped_early: false,
            pass1_diagnostics: Vec::new(),
            dry_run: None,
        }
    }

    /// A warning-carrying summary: exit 0 without strict, exit
    /// non-zero with it.
    #[test]
    fn exit_gate_warning_only_respects_strict() {
        let summary = summary_with(vec![DiagnosticMessage::warning("w")]);
        assert!(!should_exit_nonzero(&summary, false));
        // The defensive warnings-arm bites even without promotion.
        assert!(should_exit_nonzero(&summary, true));
    }

    #[test]
    fn exit_gate_promoted_summary_fails_under_strict() {
        let mut summary = summary_with(vec![DiagnosticMessage::warning("w")]);
        summary.promote_warnings_to_errors();
        assert!(should_exit_nonzero(&summary, true));
        // Promotion produced a real error, so even the non-strict
        // gate fails on it (project-level errors already gate).
        assert!(should_exit_nonzero(&summary, false));
    }

    #[test]
    fn exit_gate_clean_summary_passes_under_strict() {
        let summary = summary_with(Vec::new());
        assert!(!should_exit_nonzero(&summary, true));
    }

    #[test]
    fn exit_gate_info_only_passes_under_strict() {
        let summary = summary_with(vec![DiagnosticMessage::info("i")]);
        assert!(!should_exit_nonzero(&summary, true));
    }

    // === bd-zcjtaz78: per-output error diagnostics gate the exit ===

    use quarto_core::project::orchestrator::OutputDiagnostics;

    /// Output stub carrying only diagnostics, so the gate can be
    /// tested against per-document diagnostics on successful renders
    /// without building a full `RenderToFileResult`.
    struct StubOutput {
        diagnostics: Vec<DiagnosticMessage>,
    }

    impl OutputDiagnostics for StubOutput {
        fn diagnostics(&self) -> &[DiagnosticMessage] {
            &self.diagnostics
        }

        fn diagnostics_mut(&mut self) -> &mut [DiagnosticMessage] {
            &mut self.diagnostics
        }

        fn diagnostic_scope(
            &mut self,
        ) -> Option<quarto_core::project::orchestrator::OutputDiagnosticScope<'_>> {
            None
        }
    }

    fn summary_with_output(
        diagnostics: Vec<DiagnosticMessage>,
    ) -> ProjectRenderSummary<StubOutput> {
        ProjectRenderSummary {
            outputs: vec![StubOutput { diagnostics }],
            pass1_failures: Vec::new(),
            pass2_failures: Vec::new(),
            project_diagnostics: Vec::new(),
            stopped_early: false,
            pass1_diagnostics: Vec::new(),
            dry_run: None,
        }
    }

    /// The bd-zcjtaz78 fix: an error diagnostic on a *successful*
    /// output fails the gate even without `--strict`.
    #[test]
    fn exit_gate_output_error_fails_without_strict() {
        let summary = summary_with_output(vec![DiagnosticMessage::error("e")]);
        assert!(should_exit_nonzero(&summary, false));
        assert!(should_exit_nonzero(&summary, true));
    }

    /// Per-output warnings keep the pre-fix behavior: exit 0 unless
    /// `--strict`.
    #[test]
    fn exit_gate_output_warning_gates_only_under_strict() {
        let summary = summary_with_output(vec![DiagnosticMessage::warning("w")]);
        assert!(!should_exit_nonzero(&summary, false));
        assert!(should_exit_nonzero(&summary, true));
    }

    /// Per-output info/note never gate.
    #[test]
    fn exit_gate_output_info_never_gates() {
        let summary = summary_with_output(vec![DiagnosticMessage::info("i")]);
        assert!(!should_exit_nonzero(&summary, false));
        assert!(!should_exit_nonzero(&summary, true));
    }
}

/// Phase 1 of `q2 preview --static` (bd-sl79jjiq): `render_once` is the
/// in-process, loop-safe form of `execute`. It must never exit the
/// process, and it must hand back everything the CLI presents so that
/// `execute` stays byte-identical on stderr.
#[cfg(test)]
mod render_once_tests {
    use super::*;
    use tempfile::TempDir;

    fn write(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
    }

    /// A two-page website in a fresh tempdir. Returns the canonical root.
    fn website(temp: &TempDir) -> PathBuf {
        let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        write(
            &dir.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: website\nwebsite:\n  title: Base\n",
        );
        write(&dir.join("index.qmd"), "---\ntitle: Home\n---\n\nHello.\n");
        write(&dir.join("about.qmd"), "---\ntitle: About\n---\n\nAbout.\n");
        dir
    }

    fn args_for(input: &Path) -> RenderArgs {
        RenderArgs {
            inputs: vec![input.to_string_lossy().into_owned()],
            quiet: true,
            ..RenderArgs::default()
        }
    }

    fn quiet_presenter() -> impl FnMut(&RenderReport) {
        |_| {}
    }

    // ── The static preview's first render (bd-static-first-page-rgtdljr8) ──

    fn first_page_args(dir: &Path, requested: Option<PathBuf>) -> RenderArgs {
        RenderArgs {
            first_page: Some(FirstPage { requested }),
            ..args_for(dir)
        }
    }

    fn discovered(dir: &Path) -> ProjectContext {
        ProjectContext::discover(dir, &NativeRuntime::new()).expect("discover")
    }

    #[test]
    fn a_first_page_render_writes_the_root_index_and_nothing_else() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        let report =
            render_once(&first_page_args(&dir, None), &mut quiet_presenter()).expect("render ok");

        assert_eq!(
            report.target,
            RenderTarget::Subset {
                project_dir: dir.clone(),
                targets: vec![dir.join("index.qmd")],
            },
            "the report says which page was chosen"
        );
        assert_eq!(
            report.outputs(),
            vec![(dir.join("index.qmd"), dir.join("_site/index.html"))]
        );
        assert!(!dir.join("_site/about.html").exists());
        assert_eq!(
            report.inputs.len(),
            2,
            "the report still lists every input of the project"
        );
    }

    #[test]
    fn a_first_page_render_writes_the_requested_page() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        let args = first_page_args(&dir, Some(dir.join("about.qmd")));
        let report = render_once(&args, &mut quiet_presenter()).expect("render ok");

        assert_eq!(
            report.outputs(),
            vec![(dir.join("about.qmd"), dir.join("_site/about.html"))]
        );
        assert!(!dir.join("_site/index.html").exists());
    }

    /// `/` then redirects to the first page rendered, so that is the one
    /// to render first.
    #[test]
    fn without_a_root_index_the_first_page_is_the_projects_first_file() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        std::fs::remove_file(dir.join("index.qmd")).unwrap();
        write(&dir.join("sub/index.qmd"), "---\ntitle: Sub\n---\n\nSub.\n");
        let project = discovered(&dir);
        let first = project.files[0].input.clone();

        assert_eq!(
            first_page_of(&project, &FirstPage::default(), true),
            Some(first),
            "an index in a subdirectory is not the site's index"
        );
    }

    /// Where one page first is no gain or not safe, the render is whole,
    /// and its report says so.
    #[test]
    fn a_first_page_render_is_whole_when_one_page_first_would_not_do() {
        // A page that is not one of the project's inputs.
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        write(&dir.join("_draft.qmd"), "Not rendered.\n");
        let args = first_page_args(&dir, Some(dir.join("_draft.qmd")));
        let report = render_once(&args, &mut quiet_presenter()).expect("render ok");
        assert!(matches!(report.target, RenderTarget::FullProject { .. }));
        assert_eq!(report.outputs().len(), 2);

        // Render scripts run once per render: a second render right after
        // the first would run them twice.
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        write(
            &dir.join("_quarto.yml"),
            "project:\n  type: website\n  post-render: finish.py\n",
        );
        let project = discovered(&dir);
        assert_eq!(first_page_of(&project, &FirstPage::default(), true), None);
        assert_eq!(
            first_page_of(&project, &FirstPage::default(), false),
            Some(dir.join("index.qmd")),
            "with scripts turned off there is nothing to run twice"
        );

        // A book is rendered as a whole.
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        write(
            &dir.join("_quarto.yml"),
            "project:\n  type: book\nbook:\n  title: B\n  chapters:\n    - index.qmd\n    - about.qmd\n",
        );
        assert_eq!(
            first_page_of(&discovered(&dir), &FirstPage::default(), true),
            None
        );

        // One page: the whole project is that page.
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        std::fs::remove_file(dir.join("about.qmd")).unwrap();
        assert_eq!(
            first_page_of(&discovered(&dir), &FirstPage::default(), true),
            None
        );
    }

    #[test]
    fn project_render_reports_output_dir_and_input_output_pairs() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        let report = render_once(&args_for(&dir), &mut quiet_presenter()).expect("render ok");

        assert_eq!(report.output_dir, dir.join("_site"));
        assert_eq!(report.project_dir, dir);
        assert!(matches!(report.target, RenderTarget::FullProject { .. }));
        assert!(!report.exit_nonzero);
        assert!(report.failed_inputs().is_empty());
        assert_eq!(report.diagnostic_counts(), DiagnosticCounts::default());

        let mut pairs = report.outputs();
        pairs.sort();
        assert_eq!(
            pairs,
            vec![
                (dir.join("about.qmd"), dir.join("_site").join("about.html")),
                (dir.join("index.qmd"), dir.join("_site").join("index.html")),
            ]
        );
        assert!(dir.join("_site/index.html").exists());
    }

    /// GH #1133: `--output-dir` overrides the project's `output-dir`
    /// for the page *and* its support files, and the report names it.
    #[test]
    fn output_dir_flag_overrides_project_output_dir() {
        let temp = TempDir::new().unwrap();
        let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        write(
            &dir.join("_quarto.yml"),
            "project:\n  type: default\n  output-dir: _site\n",
        );
        let doc = dir.join("index.qmd");
        write(&doc, "---\ntitle: Hello\n---\n\nHello.\n");
        let out = dir.join("out");
        let args = RenderArgs {
            output_dir: Some(out.to_string_lossy().into_owned()),
            ..args_for(&doc)
        };
        let report = render_once(&args, &mut quiet_presenter()).expect("render ok");

        assert!(
            !report.exit_nonzero,
            "render failed: {}",
            report.diagnostics_text(StreamStyle::PLAIN)
        );
        assert_eq!(report.output_dir, out);
        assert_eq!(
            report.outputs(),
            vec![(doc.clone(), out.join("index.html"))]
        );
        assert!(out.join("index.html").exists());
        assert!(out.join("index_files").is_dir());
        assert!(!dir.join("_site").exists(), "_site must stay untouched");
    }

    /// A project with `output-dir: _site` whose pages write support files
    /// that do *not* go through the page's resource resolver: config-declared
    /// logos (dashboard, revealjs), listing item images, `project.resources`,
    /// and a page in a subdirectory. Each of them read `project.output_dir`
    /// directly, so before GH #1438 they ignored `--output-dir`.
    fn output_dir_flag_project(temp: &TempDir) -> PathBuf {
        let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"/>\n";
        write(
            &dir.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  output-dir: _site\n  resources:\n    - data.csv\n",
        );
        write(&dir.join("logo.svg"), svg);
        write(&dir.join("img.svg"), svg);
        write(&dir.join("data.csv"), "a,b\n1,2\n");
        write(
            &dir.join("dashboard.qmd"),
            "---\ntitle: Dash\nformat:\n  dashboard:\n    logo: logo.svg\n    logo-alt: Logo\n---\n\nHello.\n",
        );
        write(
            &dir.join("slides.qmd"),
            "---\ntitle: Slides\nformat:\n  revealjs:\n    logo: logo.svg\n---\n\n## One\n\nHi.\n",
        );
        write(
            &dir.join("posts/p1.qmd"),
            "---\ntitle: Post\nimage: ../img.svg\n---\n\nPost.\n",
        );
        write(
            &dir.join("listing.qmd"),
            "---\ntitle: Listing\nlisting:\n  contents: posts\n---\n",
        );
        write(
            &dir.join("docs/nested.qmd"),
            "---\ntitle: Nested\n---\n\n![](../img.svg)\n",
        );
        dir
    }

    fn render_with_output_dir(input: &Path, out: &Path) -> RenderReport {
        let args = RenderArgs {
            output_dir: Some(out.to_string_lossy().into_owned()),
            ..args_for(input)
        };
        let report = render_once(&args, &mut quiet_presenter()).expect("render ok");
        assert!(
            !report.exit_nonzero,
            "render failed: {}",
            report.diagnostics_text(StreamStyle::PLAIN)
        );
        report
    }

    /// GH #1438: the issue's repro — a dashboard `logo` follows
    /// `--output-dir` instead of targeting the project `output-dir`.
    #[test]
    fn output_dir_flag_carries_dashboard_logo() {
        let temp = TempDir::new().unwrap();
        let dir = output_dir_flag_project(&temp);
        let out = dir.join("out");
        let report = render_with_output_dir(&dir.join("dashboard.qmd"), &out);

        assert_eq!(report.output_dir, out);
        assert!(out.join("dashboard.html").exists());
        assert!(out.join("logo.svg").exists());
        assert!(!dir.join("_site").exists(), "_site must stay untouched");
    }

    /// GH #1438: a page in a subdirectory keeps that subdirectory under
    /// `--output-dir`, as it does under the project `output-dir`.
    #[test]
    fn output_dir_flag_keeps_page_subdirectory() {
        let temp = TempDir::new().unwrap();
        let dir = output_dir_flag_project(&temp);
        let out = dir.join("out");
        let doc = dir.join("docs/nested.qmd");
        let report = render_with_output_dir(&doc, &out);

        assert_eq!(
            report.outputs(),
            vec![(doc.clone(), out.join("docs").join("nested.html"))]
        );
        assert!(out.join("img.svg").exists());
        assert!(!dir.join("_site").exists(), "_site must stay untouched");
    }

    /// GH #1438: a full project render with `--output-dir` writes the
    /// same tree it would write under the project `output-dir`, every
    /// support file included, and never touches `_site`.
    #[test]
    fn output_dir_flag_project_render_mirrors_project_output_dir() {
        let temp = TempDir::new().unwrap();
        let dir = output_dir_flag_project(&temp);
        let out = dir.join("out");
        let report = render_with_output_dir(&dir, &out);

        assert_eq!(report.output_dir, out);
        let mut pairs = report.outputs();
        pairs.sort();
        assert_eq!(
            pairs,
            vec![
                (dir.join("dashboard.qmd"), out.join("dashboard.html")),
                (dir.join("docs/nested.qmd"), out.join("docs/nested.html")),
                (dir.join("listing.qmd"), out.join("listing.html")),
                (dir.join("posts/p1.qmd"), out.join("posts/p1.html")),
                (dir.join("slides.qmd"), out.join("slides.html")),
            ]
        );
        for support in ["logo.svg", "img.svg", "data.csv"] {
            assert!(out.join(support).exists(), "missing out/{support}");
        }
        assert!(!dir.join("_site").exists(), "_site must stay untouched");
    }

    #[test]
    fn single_document_outside_a_project_renders_beside_the_source() {
        let temp = TempDir::new().unwrap();
        let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = dir.join("doc.qmd");
        write(&doc, "---\ntitle: Doc\n---\n\nBody.\n");
        let report = render_once(&args_for(&doc), &mut quiet_presenter()).expect("render ok");

        assert!(matches!(report.target, RenderTarget::SingleDoc(_)));
        assert_eq!(report.output_dir, dir);
        assert_eq!(report.outputs(), vec![(doc.clone(), dir.join("doc.html"))]);
        assert!(!report.exit_nonzero);
    }

    /// `--output-dir` outside any project: the page and its support
    /// files land directly in the flag's directory (GH #1438 moved the
    /// flag from the render options to discovery; this is unchanged).
    #[test]
    fn single_document_outside_a_project_honours_output_dir_flag() {
        let temp = TempDir::new().unwrap();
        let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let doc = dir.join("sub/doc.qmd");
        write(&doc, "---\ntitle: Doc\n---\n\n![](img.svg)\n");
        write(
            &dir.join("sub/img.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n",
        );
        let out = dir.join("out");
        let report = render_with_output_dir(&doc, &out);

        assert!(matches!(report.target, RenderTarget::SingleDoc(_)));
        assert_eq!(report.output_dir, out);
        assert_eq!(report.outputs(), vec![(doc.clone(), out.join("doc.html"))]);
        assert!(out.join("img.svg").exists());
        assert!(out.join("doc_files").is_dir());
    }

    /// The whole point: a page that fails must come back as data, not
    /// as `process::exit(1)`. The other pages still render.
    #[test]
    fn page_error_is_reported_not_fatal() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        write(
            &dir.join("bad.qmd"),
            "---\ntitle: [unclosed\n---\n\nBroken.\n",
        );
        let report = render_once(&args_for(&dir), &mut quiet_presenter()).expect("render ok");

        assert!(
            report.exit_nonzero,
            "an error diagnostic must fail the exit gate"
        );
        assert_eq!(report.diagnostic_counts().errors, 1);
        assert!(
            dir.join("_site/index.html").exists(),
            "good pages still render"
        );

        let text = report.diagnostics_text(StreamStyle::PLAIN);
        // Q-1-1 "YAML Syntax Error" (was the generic Q-0-99 until bd-x30aq7ae).
        assert!(
            text.contains("Q-1-1"),
            "diagnostics text carries the code: {text}"
        );
        assert!(
            text.contains("bad.qmd"),
            "diagnostics text names the page: {text}"
        );
        assert!(
            !text.contains("\x1b["),
            "color=false must yield no ANSI escapes: {text:?}"
        );
        assert!(
            report
                .diagnostics_text(StreamStyle {
                    color: true,
                    hyperlinks: true
                })
                .contains("\x1b["),
            "color=true keeps the terminal colors"
        );
    }

    /// The presenter runs exactly once, with the same report the
    /// caller receives, and before post-render scripts (which is why
    /// it is a callback at all).
    #[test]
    fn presenter_sees_the_report_once_before_return() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        let mut seen: Vec<PathBuf> = Vec::new();
        let report = render_once(&args_for(&dir), &mut |r: &RenderReport| {
            seen.push(r.output_dir.clone())
        })
        .expect("render ok");
        assert_eq!(seen, vec![report.output_dir.clone()]);
    }

    #[test]
    fn broken_project_config_aborts_with_a_dispatch_error() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        write(&dir.join("_quarto.yml"), "project:\n  type: [unclosed\n");
        let err = render_once(&args_for(&dir), &mut quiet_presenter()).expect_err("must abort");
        // A YAML syntax error surfaces as the generic `Discover` variant
        // (a structured `DiscoverParse` needs quarto-yaml's diagnostics);
        // the contract here is only that it is an *abort*, not an exit.
        assert!(matches!(err, RenderAbort::Dispatch(_)), "got {err:?}");
    }

    #[test]
    fn missing_input_aborts_with_path_not_found() {
        let temp = TempDir::new().unwrap();
        let missing = temp.path().canonicalize().unwrap().join("nope.qmd");
        let err = render_once(&args_for(&missing), &mut quiet_presenter()).expect_err("must abort");
        assert!(
            matches!(err, RenderAbort::Dispatch(DispatchError::PathNotFound(_))),
            "got {err:?}"
        );
    }

    #[test]
    fn strip_ansi_removes_sgr_and_osc8_sequences() {
        assert_eq!(strip_ansi_escapes("plain text"), "plain text");
        assert_eq!(
            strip_ansi_escapes("\x1b[31mError:\x1b[0m [Q-1-2] \x1b[38;5;246m\u{256d}\x1b[0m"),
            "Error: [Q-1-2] \u{256d}"
        );
        // OSC 8 hyperlink, ESC-backslash terminated (what ariadne emits).
        assert_eq!(
            strip_ansi_escapes("\x1b]8;;file:///a/b.qmd#5:26\x1b\\/a/b.qmd:5:26\x1b]8;;\x1b\\ ]"),
            "/a/b.qmd:5:26 ]"
        );
        // BEL-terminated OSC.
        assert_eq!(strip_ansi_escapes("\x1b]0;title\x07after"), "after");
        // A dangling introducer at the end of input must not panic.
        assert_eq!(strip_ansi_escapes("end\x1b"), "end");
        assert_eq!(strip_ansi_escapes("end\x1b["), "end");
    }

    #[test]
    fn unsupported_format_aborts_before_any_render() {
        let temp = TempDir::new().unwrap();
        let dir = website(&temp);
        // Every known format is now native or pandoc-hybrid (plan 7.3 admitted the last one,
        // `context`; `beamer` went in plan 7.2, `pdf` in plan 6.5a, `gfm` in the long-tail Phase 1
        // gate change), so the refusal gate has no format to refuse today. What this pins is the
        // property the gate shares with an unresolvable format: the render aborts before any
        // document is rendered. An unknown format name stands in.
        let args = RenderArgs {
            to: Some("no-such-format".to_string()),
            ..args_for(&dir)
        };
        let err = render_once(&args, &mut quiet_presenter()).expect_err("must abort");
        assert!(matches!(err, RenderAbort::Other(_)), "got {err:?}");
        assert!(!dir.join("_site").exists(), "nothing rendered");
    }
}
