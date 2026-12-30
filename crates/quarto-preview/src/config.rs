//! Preview-server configuration knobs that aren't covered by
//! [`PreviewConfig`](crate::PreviewConfig) — currently the
//! `preview.engine` policy (Phase C.6, bd-kw93.6).
//!
//! The policy flows through `MetadataMergeStage` like any other key
//! (so per-doc YAML frontmatter and `_quarto.yml` both contribute);
//! the *consumer* of the resolved value is the
//! [`capture_driver`](crate::capture_driver), not the pipeline.
//! Plan §C.6.
//!
//! The CLI reads `_quarto.yml` once at session start via
//! [`read_engine_policy_from_project`] and stashes the result in
//! `PreviewConfig`. Re-reading on `_quarto.yml` changes is a Phase D
//! follow-up; for the MVP the policy is fixed for the lifetime of
//! the `q2 preview` invocation.

use quarto_pandoc_types::ConfigValue;
use quarto_system_runtime::SystemRuntime;

/// Everything the re-execute paths and the capture driver need to know about *whether and how*
/// the engine may run, built once at start-up in `lib.rs` and carried to the HTTP handler as an
/// axum `Extension` (it replaces the process-wide `CACHE_DIR` static, whose first writer won).
///
/// The writer gate is read from the environment where this is built and nowhere else, so a test
/// builds a config with the gate it wants and never touches the process environment.
#[derive(Debug, Clone)]
pub struct ReExecuteConfig {
    /// `preview.engine`: `off` forbids every engine run.
    pub policy: EnginePolicy,
    /// The host's record sources: the preview default, or the value of `-M
    /// 'execute: {record-sources: ...}'`. A document's `execute: record-sources` overrides it
    /// (see [`Self::document_sources`]); when `share` is set it is the **ceiling** a document
    /// may only reorder or narrow. Re-execute needs `engine` in the resolved list (epic
    /// decision 5).
    pub sources: quarto_core::record::RecordSources,
    /// A `--share` session: guests reach the render routes and re-execute, so a document is not
    /// trusted to widen the host's list.
    pub share: bool,
    /// The writer gate (`QUARTO_ENGINE_RECORD_WRITE`), read once at start-up.
    pub record_gate: bool,
    /// The capture cache root (`<data_dir>/captures/` unless overridden).
    pub cache_dir: std::path::PathBuf,
}

impl ReExecuteConfig {
    /// The preview defaults for `policy` and `cache_dir`, writer gate off. Tests and the
    /// production path (which sets the gate and the list explicitly) start here.
    pub fn new(policy: EnginePolicy, cache_dir: std::path::PathBuf) -> Self {
        Self {
            policy,
            sources: quarto_core::record::RecordSources::preview_default(),
            share: false,
            record_gate: false,
            cache_dir,
        }
    }

    /// The same config with the writer gate set (tests choose it; production reads the
    /// environment once in `lib.rs`).
    pub fn with_gate(mut self, record_gate: bool) -> Self {
        self.record_gate = record_gate;
        self
    }

    /// Whether any engine run may start: the policy is not `off` **and** `engine` is in the
    /// source list. The one question `claim_and_spawn` asks before it claims a slot.
    pub fn allows_engine(&self) -> bool {
        engine_can_run(self.policy, &self.sources)
    }

    /// The record sources for one document: its `execute: record-sources` read before any
    /// pipeline (project, directory, front matter, then `-M`), else the host list. With `share`
    /// the host list is a ceiling the document may only reorder or narrow. The notes (what was
    /// ignored and why) come back for the caller to put on the page.
    pub fn document_sources(
        &self,
        abs_path: &std::path::Path,
        content: Option<&str>,
    ) -> Result<quarto_core::record::ResolvedSources, String> {
        use quarto_core::record::{CommandSources, Trust, resolve_record_sources};
        let runtime = crate::render_flags::runtime_with_overlay();
        let project = quarto_core::project::ProjectContext::discover(abs_path, runtime.as_ref())
            .map_err(|e| format!("project discovery failed: {e}"))?;
        let trust = if self.share {
            Trust::Ceiling {
                allowed: &self.sources,
            }
        } else {
            Trust::Override
        };
        let mut resolved = resolve_record_sources(
            &project,
            abs_path,
            content,
            runtime.as_ref(),
            &CommandSources::PREVIEW,
            trust,
        )
        .map_err(|e| e.to_string())?;
        if resolved.origin.is_none() {
            resolved.sources = self.sources.clone();
        }
        Ok(resolved)
    }

    /// Whether an engine run may start for `abs_path`: the policy is not `off` and `engine` is
    /// in the document's list. A document whose key cannot be read refuses (fail closed).
    pub fn allows_engine_for(&self, abs_path: &std::path::Path) -> bool {
        self.policy != EnginePolicy::Off
            && self
                .document_sources(abs_path, None)
                .is_ok_and(|r| r.sources.contains_engine())
    }
}

/// The one rule for "may an engine run": the policy is not `off` and `engine` is in the
/// source list. The re-execute guard and the `--share` banner's "guests can re-run" claim both
/// ask it, so a guest is told what the guard will actually allow.
pub fn engine_can_run(policy: EnginePolicy, sources: &quarto_core::record::RecordSources) -> bool {
    policy != EnginePolicy::Off && sources.contains_engine()
}

#[cfg(test)]
mod engine_can_run_tests {
    use super::*;
    use quarto_core::record::{RecordSource, RecordSources};

    #[test]
    fn needs_both_a_policy_that_is_not_off_and_engine_in_the_list() {
        let with = RecordSources::new(vec![RecordSource::Cache, RecordSource::Engine]);
        let without = RecordSources::new(vec![RecordSource::Cache, RecordSource::Positron]);
        assert!(engine_can_run(EnginePolicy::Manual, &with));
        assert!(engine_can_run(EnginePolicy::Auto, &with));
        assert!(!engine_can_run(EnginePolicy::Off, &with));
        assert!(!engine_can_run(EnginePolicy::Manual, &without));
        assert!(!engine_can_run(EnginePolicy::Auto, &without));
    }
}

#[cfg(test)]
mod document_sources_tests {
    use super::*;
    use quarto_core::record::{RecordSource as S, RecordSources};

    fn doc_with(key: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let doc = root.join("doc.qmd");
        std::fs::write(
            &doc,
            format!(
                "---\nexecute:\n  record-sources: \"{key}\"\n---\n\n```{{python}}\nx = 1\n```\n"
            ),
        )
        .unwrap();
        (tmp, doc)
    }

    fn cfg(share: bool, host: Vec<S>) -> ReExecuteConfig {
        let mut c = ReExecuteConfig::new(EnginePolicy::Manual, std::path::PathBuf::from("/unused"));
        c.share = share;
        c.sources = RecordSources::new(host);
        c
    }

    /// Without `--share` the document key is an ordinary setting: it replaces the host list.
    #[test]
    fn without_share_the_document_key_overrides_the_host_list() {
        let (_t, doc) = doc_with("q2");
        let c = cfg(false, vec![S::Cache, S::Engine]);
        let r = c.document_sources(&doc, None).unwrap();
        assert_eq!(r.sources.as_slice(), [S::Q2]);
        assert!(r.notes.is_empty());
        assert!(!c.allows_engine_for(&doc), "the document dropped `engine`");
        let (_t, doc) = doc_with("positron,engine");
        assert!(c.allows_engine_for(&doc));
    }

    /// With `--share` the host list is a ceiling: the document may not add `positron`, and
    /// `allows_engine_for` follows the ceiling.
    #[test]
    fn with_share_a_document_key_outside_the_ceiling_is_ignored_with_a_warning() {
        let (_t, doc) = doc_with("positron,engine");
        let c = cfg(true, vec![S::Cache, S::Engine]);
        let r = c.document_sources(&doc, None).unwrap();
        assert_eq!(r.sources.as_slice(), [S::Engine]);
        assert_eq!(r.notes.len(), 1);
        assert!(r.notes[0].warning && r.notes[0].text.contains("positron"));
        assert!(c.allows_engine_for(&doc));
        // The ceiling has no `engine`: the document cannot bring it back.
        let c = cfg(true, vec![S::Cache]);
        assert!(!c.allows_engine_for(&doc));
    }

    /// A document with no key gets the host list, shared or not (this is also what the tests
    /// that set `sources` directly rely on).
    #[test]
    fn a_document_without_the_key_gets_the_host_list() {
        let tmp = tempfile::tempdir().unwrap();
        let doc = tmp.path().canonicalize().unwrap().join("d.qmd");
        std::fs::write(&doc, "---\ntitle: T\n---\n\nbody\n").unwrap();
        for share in [false, true] {
            let c = cfg(share, vec![S::Positron, S::Engine]);
            let r = c.document_sources(&doc, None).unwrap();
            assert_eq!(
                r.sources.as_slice(),
                [S::Positron, S::Engine],
                "share {share}"
            );
        }
    }

    /// A key that cannot be read fails closed: no engine run starts.
    #[test]
    fn an_unknown_entry_refuses_the_engine() {
        let (_t, doc) = doc_with("engine,bogus");
        let c = cfg(false, vec![S::Engine]);
        assert!(c.document_sources(&doc, None).is_err());
        assert!(!c.allows_engine_for(&doc));
    }
}

/// What the preview server should do with engine execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnginePolicy {
    /// Eager capture on first sight; server detects staleness on edit
    /// and surfaces it via the SPA overlay; user must click
    /// "Re-execute" (POST /api/preview/re-execute). Phase C.5 default.
    #[default]
    Manual,
    /// Eager capture on first sight; server automatically re-executes
    /// on every settled code-cell change. No user opt-in required.
    Auto,
    /// Server never executes. C.1's eager run is skipped, the
    /// file-watcher staleness hook is a no-op, and code cells render
    /// as inert source in the SPA.
    Off,
}

/// Parse an `EnginePolicy` from a resolved metadata `ConfigValue`.
///
/// Looks up `preview.engine`. Unknown values, missing keys, or
/// unrecognized types all yield [`EnginePolicy::Manual`] — the
/// safe-default policy that matches the pre-C.6 behaviour.
///
/// Note: YAML's `off` and `no` are parsed as bools, not strings, by
/// the YAML loader. We accept both the bool form (`false` → Off) and
/// the string form (`"off"`/`"none"` → Off).
pub fn read_engine_policy_from_metadata(meta: &ConfigValue) -> EnginePolicy {
    let Some(value) = meta.get_path(&["preview", "engine"]) else {
        return EnginePolicy::Manual;
    };
    if let Some(s) = value.as_str() {
        return parse_policy_str(s);
    }
    if let Some(b) = value.as_bool() {
        return if b {
            // `engine: true` doesn't have a natural meaning; treat as
            // Manual (safe default) rather than Auto, since enabling
            // auto-execution should require an explicit opt-in.
            EnginePolicy::Manual
        } else {
            EnginePolicy::Off
        };
    }
    EnginePolicy::Manual
}

/// The session's `preview.engine`: the `-M` overlay's value when it carries one, else
/// `from_project` (what `_quarto.yml` said, or `Manual` for a standalone document). `-M` wins
/// over `_quarto.yml`, the same precedence it has for `record-sources`.
///
/// A string maps as [`read_engine_policy_from_metadata`] maps it; a boolean likewise (`false`
/// is `off`, `true` is `manual`). Unlike the lenient project read, a value `-M` names that
/// is not one of those is an error, as an unknown `record-sources` entry is: a typo on the
/// command line must not silently fall back to a policy the user did not ask for.
pub fn engine_policy_with_overlay(
    from_project: EnginePolicy,
    overlay: Option<&serde_json::Value>,
) -> Result<EnginePolicy, String> {
    let Some(value) = overlay
        .and_then(|o| o.get("preview"))
        .and_then(|p| p.get("engine"))
    else {
        return Ok(from_project);
    };
    let refused = || {
        format!("`-M preview.engine` must be `auto`, `manual` or `off` (or a boolean); got {value}")
    };
    match value {
        serde_json::Value::Bool(false) => Ok(EnginePolicy::Off),
        serde_json::Value::Bool(true) => Ok(EnginePolicy::Manual),
        serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(EnginePolicy::Auto),
            "manual" => Ok(EnginePolicy::Manual),
            "off" | "false" | "none" | "no" => Ok(EnginePolicy::Off),
            _ => Err(refused()),
        },
        _ => Err(refused()),
    }
}

fn parse_policy_str(s: &str) -> EnginePolicy {
    match s.trim().to_ascii_lowercase().as_str() {
        "auto" => EnginePolicy::Auto,
        "off" | "false" | "none" | "no" => EnginePolicy::Off,
        // "manual" + everything else falls back to Manual. The plan
        // §Q-C5 doesn't enumerate aliases; this is conservative and
        // matches "don't auto-execute under any ambiguity."
        _ => EnginePolicy::Manual,
    }
}

/// Quarto 1's `project: preview:` keys (its schema's `project-preview`
/// object), read as defaults for `q2 preview --static`; the CLI flags
/// override them (bd-sl79jjiq Phase 4). `None` means "not set".
///
/// `timeout` and `serve` are Q1 keys this mode does not implement;
/// they are listed in [`Self::unsupported`] so the driver can warn
/// once instead of silently ignoring a project's configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StaticPreviewDefaults {
    pub port: Option<u16>,
    pub host: Option<String>,
    pub browser: Option<bool>,
    pub watch_inputs: Option<bool>,
    pub navigate: Option<bool>,
    /// Q1 keys present in the block that `--static` ignores, in the
    /// order they appear.
    pub unsupported: Vec<String>,
}

/// A boolean from YAML `true`/`false` or the plain text of one (the
/// front-matter path stores bare scalars as inlines).
fn bool_lenient(value: &ConfigValue) -> Option<bool> {
    value.as_bool().or_else(
        || match value.as_plain_text()?.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "on" => Some(true),
            "false" | "no" | "off" => Some(false),
            _ => None,
        },
    )
}

/// Read `project.preview.*` from resolved metadata. Missing or
/// unparseable values are `None`, never an error.
pub fn read_static_preview_defaults(meta: &ConfigValue) -> StaticPreviewDefaults {
    let Some(block) = meta.get_path(&["project", "preview"]) else {
        return StaticPreviewDefaults::default();
    };
    let port = block
        .get("port")
        .and_then(ConfigValue::as_int_lenient)
        .and_then(|p| u16::try_from(p).ok());
    let host = block
        .get("host")
        .and_then(ConfigValue::as_plain_text)
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty());
    let browser = block.get("browser").and_then(bool_lenient);
    let watch_inputs = block.get("watch-inputs").and_then(bool_lenient);
    let navigate = block.get("navigate").and_then(bool_lenient);
    let unsupported = block
        .as_map_entries()
        .map(|entries| {
            entries
                .iter()
                .map(|e| e.key.as_str())
                .filter(|k| matches!(*k, "timeout" | "serve"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    StaticPreviewDefaults {
        port,
        host,
        browser,
        watch_inputs,
        navigate,
        unsupported,
    }
}

/// [`read_static_preview_defaults`] against the project rooted at
/// `project_root` (`_quarto.yml` and its overlays). No project, or no
/// config: all `None`.
pub fn read_static_preview_defaults_from_project(
    project_root: &std::path::Path,
    runtime: &dyn SystemRuntime,
    profile: Option<&[String]>,
) -> StaticPreviewDefaults {
    let Ok(project) =
        quarto_core::project::ProjectContext::discover_with_profile(project_root, runtime, profile)
    else {
        return StaticPreviewDefaults::default();
    };
    let Some(meta) = project.config.metadata.as_ref() else {
        return StaticPreviewDefaults::default();
    };
    read_static_preview_defaults(meta)
}

/// Read the engine policy from the project's `_quarto.yml` (if any).
///
/// Discovers the project context rooted at `project_root` using
/// `ProjectContext::discover`, which already handles single-file
/// projects (no `_quarto.yml` → returns the default policy).
///
/// Returns [`EnginePolicy::Manual`] if discovery fails or no project
/// metadata is present — the same safe default as a value-level
/// fallback.
pub fn read_engine_policy_from_project(
    project_root: &std::path::Path,
    runtime: &dyn SystemRuntime,
    profile: Option<&[String]>,
) -> EnginePolicy {
    let Ok(project) =
        quarto_core::project::ProjectContext::discover_with_profile(project_root, runtime, profile)
    else {
        return EnginePolicy::Manual;
    };
    let Some(meta) = project.config.metadata.as_ref() else {
        return EnginePolicy::Manual;
    };
    read_engine_policy_from_metadata(meta)
}

/// Resolve the `.html` files made visible by the project's
/// `project.resources:` declarations, as project-root-relative paths
/// (forward-slash separated) suitable for the hub's VFS source layer.
/// (bd-kjrpya2d, part 2)
///
/// Embedded example decks (`.embed-example-iframe`) are declared as
/// project resources so `q2 render` copies them into `_site/`. In
/// `q2 preview` the page renders in-browser via WASM with no disk
/// server, so the deck must instead live in the VFS *source* tree —
/// where the iframe post-processor's source-path fallback
/// (`readArtifactOrSource`) reads it. The bare hub discovery walk can't
/// see `.html` (it falls through every category), so we resolve the
/// resources-scoped set here — `quarto-preview` has `quarto-core`,
/// `quarto-hub` does not — and inject it via
/// `HubConfig::resource_files` → `ProjectFiles::with_resource_files`.
///
/// **Best-effort.** Discovery failure, absence of `_quarto.yml`, an
/// empty/absent `resources:`, or a pattern that fails to expand all
/// yield an empty list — preview must still start. Genuine resource
/// errors surface at render time through the normal pipeline; this is
/// only a sync-availability convenience, not a validation gate.
///
/// **Scope note (bd-teh4hbli).** Restricting the synced `.html` to the
/// `resources:` set is the interim trust boundary: `resources:` is a
/// *publish* control, not an *upload* control. The hardening strand
/// decouples "what may upload to a sync server" from `resources:`.
pub fn resolve_project_resource_html(
    project_root: &std::path::Path,
    runtime: &dyn SystemRuntime,
    profile: Option<&[String]>,
) -> Vec<std::path::PathBuf> {
    use quarto_core::project_resources::{ResourceOrigin, ResourceScope, expand_patterns};

    let Ok(project) =
        quarto_core::project::ProjectContext::discover_with_profile(project_root, runtime, profile)
    else {
        return Vec::new();
    };
    let patterns = &project.config.resources;
    if patterns.is_empty() {
        return Vec::new();
    }

    // Project-scope patterns are anchored at the (canonical) project
    // root that `ProjectContext::discover` resolved.
    let root = project.dir.as_path();
    let Ok(resolved) = expand_patterns(
        root,
        root,
        patterns,
        runtime,
        || ResourceOrigin::ProjectMetadata,
        ResourceScope::Project,
    ) else {
        return Vec::new();
    };

    let mut html: Vec<std::path::PathBuf> = resolved
        .into_iter()
        .filter(|r| {
            std::path::Path::new(&r.output_relative)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("html"))
        })
        // `output_relative` is the project-relative source path,
        // forward-slash separated — exactly the VFS source key.
        .map(|r| std::path::PathBuf::from(r.output_relative))
        .collect();
    html.sort();
    html.dedup();
    html
}

/// Resolve the project's **full** `resources:` set to `(output-relative URL
/// path, absolute source path on disk)` pairs. (bd-kjrpya2d)
///
/// Unlike [`resolve_project_resource_html`] (which filters to `.html` for the
/// VFS-source text sync), this returns *every* declared resource file — the
/// deck HTML **and** its `slides_files/…` sidecar assets — so the preview hub
/// can SERVE them on disk at the artifact-rooted path the embed iframe requests
/// (`/.quarto/project-artifacts/<output-relative>`). Decks now LINK their
/// assets (reveal.js linked-assets, bd-jij5gge2), so they must be served, not
/// inlined.
///
/// Best-effort + scoped to the declared `resources:` set — the same publish
/// trust boundary as `resolve_project_resource_html` (bd-teh4hbli). The
/// `output_relative` is project-relative + forward-slash separated, matching
/// both the artifact URL suffix and `expand_patterns`' containment guarantee.
/// This serving is CLI/disk-only; diskless hub-client needs the service-worker
/// over the VFS (separate workstream).
pub fn resolve_project_resource_files(
    project_root: &std::path::Path,
    runtime: &dyn SystemRuntime,
    profile: Option<&[String]>,
) -> Vec<(String, std::path::PathBuf)> {
    use quarto_core::project_resources::{ResourceOrigin, ResourceScope, expand_patterns};

    let Ok(project) =
        quarto_core::project::ProjectContext::discover_with_profile(project_root, runtime, profile)
    else {
        return Vec::new();
    };
    let patterns = &project.config.resources;
    if patterns.is_empty() {
        return Vec::new();
    }

    let root = project.dir.as_path();
    let Ok(resolved) = expand_patterns(
        root,
        root,
        patterns,
        runtime,
        || ResourceOrigin::ProjectMetadata,
        ResourceScope::Project,
    ) else {
        return Vec::new();
    };

    resolved
        .into_iter()
        .map(|r| (r.output_relative, r.source))
        .collect()
}

/// The transitive static dependency closure of a single-file deck — the
/// sibling files `q2 preview deck.qmd` must sync into the preview VFS so the
/// deck renders like `q2 render` / project-mode preview, without walking the
/// deck's directory (the `bd-tnm3k` safety property). Supersedes the earlier
/// direct-image-only resolution (bd-kpuweafo): the closure now also includes
/// `{{< include >}}`d `.qmd` files (transitively) and the images referenced
/// *inside* them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SingleFileDeps {
    /// Text dependencies (project-root-relative), synced as **text** without
    /// surfacing in the render list: included `.qmd` files, declared
    /// `render-components:` `.tsx` overrides (GH #402 / bd-ue80chl0), and
    /// custom `theme:` files with their partials (bd-3zm8g9ep). The field
    /// name predates the last two; all ride the same
    /// `single_file_text_deps` channel into discovery's `text_dep_files`.
    pub qmd_files: Vec<std::path::PathBuf>,
    /// Referenced image assets (project-root-relative). Synced as **binary**.
    pub binary_files: Vec<std::path::PathBuf>,
}

/// Resolve a single-file deck's full transitive static dependency closure
/// (bd-9cyza5vy) by running the renderer's **own** `ParseDocumentStage` +
/// `IncludeExpansionStage` natively against the real filesystem, then reading
/// back the files the renderer actually consumed.
///
/// Reusing the real stages (rather than re-deriving include resolution in a
/// parallel walker) keeps the preview's path-resolution semantics in exact
/// lock-step with render — including the un-retargeted image anchor *and* the
/// nested-include anchor (a latent render bug, bd-udrn0q47, which this resolver
/// will track automatically once it is fixed). See
/// `claude-notes/research/2026-06-16-include-shortcode-path-resolution.md`.
///
/// - **Includes** come from `DocumentAst::recorded_includes` — the exact set of
///   files the stage spliced, transitively, with the stage's own cycle
///   detection. Each is canonical-absolute; we re-express it project-root-
///   relative and drop anything that escapes the deck dir.
/// - **Images** come from `collect_referenced_asset_urls` over the *expanded*
///   AST, resolved relative to the **deck dir** (the same anchor
///   `ResourceCollectorTransform` uses — render parity for free).
/// - **Theme files** come from [`theme_files_read`]: the files the renderer's
///   own theme stages read.
///
/// `single_file_rel` is the deck path relative to `project_root` (its parent
/// directory in single-file mode). On any parse / IO error this returns an
/// empty closure — a missing dependency just renders broken, exactly as before.
pub fn resolve_single_file_deps(
    project_root: &std::path::Path,
    single_file_rel: &std::path::Path,
    runtime: std::sync::Arc<dyn SystemRuntime>,
) -> SingleFileDeps {
    use std::path::{Path, PathBuf};

    use quarto_core::project::{DocumentInfo, ProjectContext};
    use quarto_core::stage::{
        LoadedSource, ParseDocumentStage, PipelineData, PipelineStage, StageContext,
        expand_document_includes,
    };

    let abs_deck = project_root.join(single_file_rel);
    let Ok(source) = runtime.file_read(&abs_deck) else {
        return SingleFileDeps::default();
    };

    // Build a single-file render context and run the renderer's OWN parse +
    // include-expansion stages natively. Reusing the real stages keeps path
    // resolution identical to `q2 render` (see the module + research notes).
    let Ok(project) = ProjectContext::single_file(&abs_deck, runtime.as_ref()) else {
        return SingleFileDeps::default();
    };
    let document = DocumentInfo::from_path(&abs_deck);
    // Extension discovery (plan 3.1b, G2): the watch-set resolver is a separate pass from the
    // render it feeds, so `StageContext::new` discovers once here; failed-load ids are ignored.
    let Ok(mut ctx) = StageContext::new(
        runtime.clone(),
        quarto_core::Format::html(),
        project,
        document,
    ) else {
        return SingleFileDeps::default();
    };

    // The stage `run` futures are `?Send`; drive them on this thread without a
    // tokio runtime (the same pattern `quarto-preview` uses elsewhere). Include
    // expansion reads included files through `ctx.runtime` (the native FS).
    let parse = ParseDocumentStage;
    let parsed = pollster::block_on(parse.run(
        PipelineData::LoadedSource(LoadedSource::new(abs_deck.clone(), source)),
        &mut ctx,
    ));
    let Ok(PipelineData::DocumentAst(mut doc)) = parsed else {
        return SingleFileDeps::default();
    };

    // An include that cannot supply its content fails the *render*
    // (bd-include-parse-failure-dropped-u4rdjxru) but must not empty the
    // *watch set*: a broken include is precisely when the author is
    // editing the included file, and dropping it here would mean the fix
    // never re-triggers a render. `expand_document_includes` populates
    // `recorded_includes` for every file the walk touched either way, so
    // the failure is deliberately ignored.
    let _ = expand_document_includes(&mut doc, &mut ctx);

    // Spelled through the shared function: `expand_patterns` below checks
    // containment against runtime-canonical matches.
    let canonical_root = quarto_system_runtime::canonicalize(project_root)
        .unwrap_or_else(|_| project_root.to_path_buf());

    // Re-express a canonical absolute path as project-root-relative, keeping
    // only existing files that stay under the deck dir (no `../` escape).
    let to_in_tree_rel = |canon: PathBuf| -> Option<PathBuf> {
        if !canon.is_file() || !canon.starts_with(&canonical_root) {
            return None;
        }
        canon
            .strip_prefix(&canonical_root)
            .ok()
            .map(Path::to_path_buf)
    };

    // Text deps: the `.qmd` files the stage actually spliced (transitive,
    // cycle-truncated). `IncludeEntry::path` is canonical-absolute.
    let mut qmd_files: Vec<PathBuf> = Vec::new();
    let mut seen_qmd = std::collections::HashSet::new();
    for entry in &doc.recorded_includes {
        let Ok(canon) = quarto_system_runtime::canonicalize(&entry.path) else {
            continue;
        };
        if let Some(rel) = to_in_tree_rel(canon)
            && seen_qmd.insert(rel.clone())
        {
            qmd_files.push(rel);
        }
    }

    // Binary deps: images referenced by the EXPANDED AST, resolved relative to
    // the deck dir (matches `ResourceCollectorTransform`'s anchor — render
    // parity, including images that came from included files).
    let deck_dir = single_file_rel.parent().unwrap_or_else(|| Path::new(""));
    let mut binary_files: Vec<PathBuf> = Vec::new();
    let mut seen_bin = std::collections::HashSet::new();
    for url in quarto_core::transforms::collect_referenced_asset_urls(&doc.ast.blocks) {
        let ext = Path::new(&url)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        if !quarto_hub::resource::is_binary_extension(ext) {
            continue;
        }
        let Ok(canon) =
            quarto_system_runtime::canonicalize(&project_root.join(deck_dir).join(&url))
        else {
            continue;
        };
        if let Some(rel) = to_in_tree_rel(canon)
            && seen_bin.insert(rel.clone())
        {
            binary_files.push(rel);
        }
    }

    // Document-declared `resources:` (bd-k5rxujiy Layer 1). The AST image walk
    // above can only see `Image` nodes; assets referenced through metadata or
    // raw HTML — `logo:`, footer images, shortcode/CSS `url()` refs — are
    // invisible to it. `resources:` is the author's explicit declaration of
    // exactly those files (the same one `q2 render` / publish uses, and the
    // sync upload trust boundary — see `resources_scoped_html_files` above), so
    // we honor it here too: expand the patterns (globs included) against the
    // deck dir, the same anchor as the image walk, and fold the matches into
    // the binary closure so they sync into the preview VFS.
    //
    // Note: this gets the bytes into the VFS (Layer 1). A raw `<img src=…>`
    // still needs its `src` rewritten to the minted blob URL to actually load
    // (Layer 2 — `preview-renderer` asset manifest); see the plan.
    {
        use quarto_core::project_resources::{
            ResourceOrigin, ResourceScope, expand_patterns, extract_resource_patterns,
        };
        let patterns = extract_resource_patterns(&doc.ast.meta, &["resources"]);
        if !patterns.is_empty() {
            // Anchor relative patterns at the deck dir (render parity with the
            // image walk); contain + relativize against the canonical root, so
            // the resulting keys match the VFS source keys produced above.
            let anchor = canonical_root.join(deck_dir);
            if let Ok(resolved) = expand_patterns(
                &canonical_root,
                &anchor,
                &patterns,
                runtime.as_ref(),
                || ResourceOrigin::DocumentMetadata {
                    source: abs_deck.clone(),
                },
                ResourceScope::Page {
                    source: abs_deck.clone(),
                },
            ) {
                for r in resolved {
                    let rel = PathBuf::from(&r.output_relative);
                    if seen_bin.insert(rel.clone()) {
                        binary_files.push(rel);
                    }
                }
            }
        }
    }

    // `render-components:` TSX overrides (GH #402 / bd-ue80chl0 Phase 3).
    // Project-mode preview syncs `.tsx` via hub discovery's dir walk;
    // single-file mode has no walk, so the declared entries must join the
    // closure here or the SPA's parent half has nothing to read — exactly
    // the silent hub-client/CLI divergence GH #402 is about. Entries
    // resolve like the TS side's `resolveComponentPath`: relative to the
    // declaring document's directory; a leading `/` means the (synthetic,
    // deck-dir) project root, never the filesystem root — see
    // `claude-notes/designs/path-resolution-model.md`. Missing, escaping,
    // and non-`.tsx` entries are dropped fail-soft: the SPA surfaces a
    // missing component as a render warning; the closure just declines to
    // sync it. They land in `qmd_files` (the text-dep channel) so they
    // sync as text AND enroll in the watcher (`all_files()`), matching
    // project mode's live `.tsx` editing.
    if let Some(arr) = doc
        .ast
        .meta
        .get("render-components")
        .and_then(|v| v.as_array())
    {
        for entry in arr {
            let Some(raw) = entry.as_plain_text() else {
                continue;
            };
            let is_tsx = Path::new(&raw)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("tsx"));
            if !is_tsx {
                continue;
            }
            let joined = match raw.strip_prefix('/') {
                Some(rest) => project_root.join(rest),
                None => project_root.join(deck_dir).join(&raw),
            };
            let Ok(canon) = quarto_system_runtime::canonicalize(&joined) else {
                continue;
            };
            if let Some(rel) = to_in_tree_rel(canon)
                && seen_qmd.insert(rel.clone())
            {
                qmd_files.push(rel);
            }
        }
    }

    // Custom `theme:` files and the partials they import. Last, because it
    // consumes the document.
    for path in theme_files_read(doc, &ctx) {
        let Ok(canon) = quarto_system_runtime::canonicalize(&path) else {
            continue;
        };
        if let Some(rel) = to_in_tree_rel(canon)
            && seen_qmd.insert(rel.clone())
        {
            qmd_files.push(rel);
        }
    }

    qmd_files.sort();
    binary_files.sort();
    SingleFileDeps {
        qmd_files,
        binary_files,
    }
}

/// The style files the renderer reads for `doc`'s custom theme (bd-3zm8g9ep).
///
/// Runs the renderer's own metadata merge and theme compile, and records what
/// they read. That covers `@import`ed partials, light/dark pairs and reveal
/// decks without a second import resolver. A failing compile still counts:
/// the files read up to the failure are the ones the author is about to fix.
///
/// Returns nothing, and compiles nothing, when no `theme:` entry is a file.
fn theme_files_read(
    doc: quarto_core::stage::DocumentAst,
    ctx: &quarto_core::stage::StageContext,
) -> Vec<std::path::PathBuf> {
    use std::sync::Arc;

    use quarto_core::Format;
    use quarto_core::format::format_key_from_config_value;
    use quarto_core::stage::{
        CompileThemeCssStage, MetadataMergeStage, PipelineData, PipelineStage, StageContext,
    };

    // `theme:` is read for the format the preview shows: the document's own
    // when it is an HTML one (reveal decks resolve themes differently).
    let format = doc
        .ast
        .meta
        .get("format")
        .and_then(format_key_from_config_value)
        .and_then(|key| Format::from_format_string(&key).ok())
        .filter(Format::is_html)
        .unwrap_or_else(Format::html);

    let recorder = Arc::new(crate::read_recorder::ReadRecorder::new(ctx.runtime.clone()));
    let Ok(mut ctx) = StageContext::new(
        recorder.clone(),
        format,
        ctx.project.clone(),
        ctx.document.clone(),
    ) else {
        return Vec::new();
    };
    let merged =
        pollster::block_on(MetadataMergeStage::new().run(PipelineData::DocumentAst(doc), &mut ctx));
    let Ok(PipelineData::DocumentAst(doc)) = merged else {
        return Vec::new();
    };
    if !doc.ast.meta.get("theme").is_some_and(names_a_style_file) {
        return Vec::new();
    }
    if ctx.format.identifier == quarto_core::format::FormatIdentifier::Emiljs {
        // An emil.js deck has no theme-compile stage: the stage that writes
        // the deck for the preview reads the theme files (and compiles the
        // Sass ones, which reads their partials).
        let _ = pollster::block_on(
            quarto_core::emiljs::stage::EmiljsPreviewStage
                .run(PipelineData::DocumentAst(doc), &mut ctx),
        );
    } else {
        let _ = pollster::block_on(
            CompileThemeCssStage::new().run(PipelineData::DocumentAst(doc), &mut ctx),
        );
    }
    recorder
        .reads()
        .into_iter()
        .filter(|path| is_style_file(path))
        .collect()
}

/// Whether a `theme:` value (a name, a list, or a light/dark map of either)
/// names a file rather than only built-in themes.
fn names_a_style_file(theme: &quarto_pandoc_types::ConfigValue) -> bool {
    if let Some(items) = theme.as_array() {
        items.iter().any(names_a_style_file)
    } else if let Some(entries) = theme.as_map_entries() {
        entries.iter().any(|e| names_a_style_file(&e.value))
    } else {
        theme
            .as_plain_text()
            .is_some_and(|text| is_style_file(std::path::Path::new(&text)))
    }
}

fn is_style_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["scss", "sass", "css"].contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::ConfigValue;
    use quarto_system_runtime::NativeRuntime;
    use tempfile::TempDir;

    fn meta_with_preview_engine(value: &str) -> ConfigValue {
        // `from_path(&["preview", "engine"], v)` builds: `preview: { engine: v }`.
        ConfigValue::from_path(&["preview", "engine"], value)
    }

    // ── resolve_single_file_deps (bd-9cyza5vy) ──────────────────────

    use std::sync::Arc;

    fn native_arc() -> Arc<dyn SystemRuntime> {
        Arc::new(NativeRuntime::new())
    }

    /// An image referenced *inside* an included file is part of the closure —
    /// the include `.qmd` is a text dep, the image is a binary dep. (This is
    /// the exact gap the strand reported: in single-file preview, includes and
    /// their images both used to be missing.)
    #[test]
    fn single_file_deps_include_and_image_inside_include() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::write(root.join("inc.png"), b"\x89PNG\r\n").unwrap();
        std::fs::write(
            root.join("part.qmd"),
            "## Included Section\n\n![](inc.png)\n",
        )
        .unwrap();
        std::fs::write(
            root.join("main.qmd"),
            "---\ntitle: T\n---\n\n{{< include part.qmd >}}\n",
        )
        .unwrap();

        let deps = resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        assert_eq!(
            deps,
            SingleFileDeps {
                qmd_files: vec![std::path::PathBuf::from("part.qmd")],
                binary_files: vec![std::path::PathBuf::from("inc.png")],
            }
        );
    }

    /// A document `resources:` declaration is honored in single-file preview
    /// (bd-k5rxujiy Layer 1): declared files land in `binary_files` even when
    /// nothing in the AST references them — the `logo:` / raw-HTML / shortcode
    /// case the AST image walker can't see.
    #[test]
    fn single_file_deps_includes_declared_resources() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::write(root.join("logo.svg"), b"<svg/>").unwrap();
        std::fs::write(
            root.join("main.qmd"),
            "---\ntitle: T\nlogo: logo.svg\nresources:\n  - logo.svg\n---\n\n# Hi\n",
        )
        .unwrap();

        let deps = resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        assert!(
            deps.binary_files
                .contains(&std::path::PathBuf::from("logo.svg")),
            "declared resource logo.svg should sync into the VFS; got {:?}",
            deps.binary_files,
        );
    }

    /// `resources:` accepts globs — reuses the publish-path `expand_patterns`,
    /// so a `*.svg` pattern pulls every matching sibling into the closure.
    #[test]
    fn single_file_deps_resources_glob() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::write(root.join("a.svg"), b"<svg/>").unwrap();
        std::fs::write(root.join("b.svg"), b"<svg/>").unwrap();
        std::fs::write(
            root.join("main.qmd"),
            "---\ntitle: T\nresources:\n  - \"*.svg\"\n---\n\n# Hi\n",
        )
        .unwrap();

        let mut deps =
            resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        deps.binary_files.sort();
        assert_eq!(
            deps.binary_files,
            vec![
                std::path::PathBuf::from("a.svg"),
                std::path::PathBuf::from("b.svg"),
            ],
        );
    }

    /// Includes are followed transitively: `main → a → b`, and an image in `b`
    /// is collected. All three deps (a.qmd, b.qmd, the image) appear.
    #[test]
    fn single_file_deps_transitive_includes_and_images() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::write(root.join("c.png"), b"\x89PNG\r\n").unwrap();
        std::fs::write(root.join("b.qmd"), "From B\n\n![](c.png)\n").unwrap();
        std::fs::write(root.join("a.qmd"), "From A\n\n{{< include b.qmd >}}\n").unwrap();
        std::fs::write(root.join("main.qmd"), "{{< include a.qmd >}}\n").unwrap();

        let mut deps =
            resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        deps.qmd_files.sort();
        assert_eq!(
            deps,
            SingleFileDeps {
                qmd_files: vec![
                    std::path::PathBuf::from("a.qmd"),
                    std::path::PathBuf::from("b.qmd"),
                ],
                binary_files: vec![std::path::PathBuf::from("c.png")],
            }
        );
    }

    /// Render parity: an image written inside a *subdirectory* include resolves
    /// relative to the **deck dir**, not the include's dir (the "no
    /// retargeting" design — see the research note). Here `img.png` exists at
    /// BOTH the deck root and `sub/`; the closure must pick the **root** one.
    #[test]
    fn single_file_deps_image_in_subdir_include_anchored_at_deck_dir() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("img.png"), b"ROOT").unwrap();
        std::fs::write(root.join("sub/img.png"), b"SUB").unwrap();
        std::fs::write(root.join("sub/part.qmd"), "Part\n\n![](img.png)\n").unwrap();
        std::fs::write(root.join("main.qmd"), "{{< include sub/part.qmd >}}\n").unwrap();

        let deps = resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        assert_eq!(
            deps.binary_files,
            vec![std::path::PathBuf::from("img.png")],
            "image inside a subdir include must resolve to the DECK dir (img.png), \
             not the include's dir (sub/img.png) — render parity / no retargeting"
        );
        assert_eq!(
            deps.qmd_files,
            vec![std::path::PathBuf::from("sub/part.qmd")]
        );
    }

    /// `render-components:` TSX entries are part of the single-file closure
    /// (GH #402 / bd-ue80chl0 Phase 3): they sync as **text** deps so the
    /// SPA's parent half can read + transpile them, and they enroll in the
    /// watcher. Relative entries anchor at the deck dir; a leading `/` means
    /// the (synthetic, deck-dir) project root — never the filesystem root
    /// (path-resolution contract, `path-resolution-model.md`).
    #[test]
    fn single_file_deps_render_components_tsx() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::create_dir(root.join("components")).unwrap();
        std::fs::write(root.join("overrides.tsx"), "export const Para = 1;\n").unwrap();
        std::fs::write(
            root.join("components/extra.tsx"),
            "export const Callout = 1;\n",
        )
        .unwrap();
        std::fs::write(
            root.join("main.qmd"),
            "---\ntitle: T\nrender-components:\n  - overrides.tsx\n  - /components/extra.tsx\n---\n\n# Hi\n",
        )
        .unwrap();

        let deps = resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        assert_eq!(
            deps.qmd_files,
            vec![
                std::path::PathBuf::from("components/extra.tsx"),
                std::path::PathBuf::from("overrides.tsx"),
            ],
            "render-components TSX must sync as text deps (sorted); got {:?}",
            deps.qmd_files,
        );
    }

    /// Missing, escaping (`../`), and non-`.tsx` `render-components` entries
    /// are dropped without error — same fail-soft posture as includes/images.
    /// The parent half reports the missing file as a render warning; the
    /// closure just declines to sync it.
    #[test]
    fn single_file_deps_render_components_drops_missing_escaping_and_non_tsx() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        // A real file OUTSIDE the deck dir that must NOT be pulled in.
        std::fs::write(root.join("secret.tsx"), "export const X = 1;\n").unwrap();
        let deck_dir = root.join("deck");
        std::fs::create_dir(&deck_dir).unwrap();
        std::fs::write(deck_dir.join("notes.txt"), "not a component\n").unwrap();
        std::fs::write(
            deck_dir.join("main.qmd"),
            "---\ntitle: T\nrender-components:\n  - missing.tsx\n  - ../secret.tsx\n  - notes.txt\n---\n\n# Hi\n",
        )
        .unwrap();

        let deps =
            resolve_single_file_deps(&deck_dir, std::path::Path::new("main.qmd"), native_arc());
        assert!(
            deps.qmd_files.is_empty(),
            "missing/escaping/non-tsx entries must all be dropped; got {:?}",
            deps.qmd_files,
        );
    }

    /// Write `files` into a fresh deck dir and resolve `main.qmd`'s closure.
    fn deps_of(files: &[(&str, &str)]) -> SingleFileDeps {
        let temp = TempDir::new().unwrap();
        for (rel, text) in files {
            let path = temp.path().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        resolve_single_file_deps(temp.path(), std::path::Path::new("main.qmd"), native_arc())
    }

    fn paths(rels: &[&str]) -> Vec<std::path::PathBuf> {
        rels.iter().map(std::path::PathBuf::from).collect()
    }

    /// A custom `theme:` file and everything it imports, transitively, are
    /// text deps (bd-3zm8g9ep). Without them the preview fails with Q-14-4.
    /// Files the theme does not import stay out.
    #[test]
    fn single_file_deps_theme_and_nested_partials() {
        let deps = deps_of(&[
            (
                "main.qmd",
                "---\ntitle: T\nformat:\n  html:\n    theme: [cosmo, theme.scss]\n---\n\nHi\n",
            ),
            (
                "theme.scss",
                "/*-- scss:defaults --*/\n@import \"parts/colors\";\n$body-bg: $bg;\n",
            ),
            ("parts/_colors.scss", "@import \"base\";\n$bg: $base-bg;\n"),
            ("parts/_base.scss", "$base-bg: #ff0102;\n"),
            ("unrelated.scss", "$x: 1;\n"),
        ]);
        assert_eq!(
            deps.qmd_files,
            paths(&["parts/_base.scss", "parts/_colors.scss", "theme.scss"])
        );
        assert!(deps.binary_files.is_empty());
    }

    /// Both halves of a light/dark theme are deps.
    #[test]
    fn single_file_deps_light_dark_theme() {
        let deps = deps_of(&[
            (
                "main.qmd",
                "---\nformat:\n  html:\n    theme:\n      light: light.scss\n      dark: [darkly, dark.scss]\n---\n\nHi\n",
            ),
            (
                "light.scss",
                "/*-- scss:defaults --*/\n$body-bg: #fefefe;\n",
            ),
            ("dark.scss", "/*-- scss:defaults --*/\n$body-bg: #010101;\n"),
        ]);
        assert_eq!(deps.qmd_files, paths(&["dark.scss", "light.scss"]));
    }

    /// A reveal deck's theme goes through its own resolver, which rejects
    /// Bootstrap names and accepts reveal ones.
    #[test]
    fn single_file_deps_revealjs_theme() {
        let deps = deps_of(&[
            (
                "main.qmd",
                "---\nformat:\n  revealjs:\n    theme: [dracula, deck.scss]\n---\n\n## Hi\n",
            ),
            (
                "deck.scss",
                "/*-- scss:defaults --*/\n@import \"colors\";\n$body-bg: $bg;\n",
            ),
            ("_colors.scss", "$bg: #ff0102;\n"),
        ]);
        assert_eq!(deps.qmd_files, paths(&["_colors.scss", "deck.scss"]));
    }

    /// An emil.js deck's theme files are read by the stage that writes the
    /// deck; a bundled theme's name (`dark`) is not a file.
    #[test]
    fn single_file_deps_emiljs_theme() {
        let deps = deps_of(&[
            (
                "main.qmd",
                "---\nformat:\n  emiljs:\n    theme: [dark, deck.scss, extra.css]\n---\n\n## Hi\n",
            ),
            ("deck.scss", "@import \"colors\";\n.slide { color: $fg; }\n"),
            ("_colors.scss", "$fg: #ff0102;\n"),
            ("extra.css", ".slide { margin: 0; }\n"),
        ]);
        assert_eq!(
            deps.qmd_files,
            paths(&["_colors.scss", "deck.scss", "extra.css"])
        );
    }

    /// A theme that does not compile still yields the files that were read:
    /// they are what the author is about to fix, so they must be watched.
    #[test]
    fn single_file_deps_survive_a_broken_theme() {
        let main = (
            "main.qmd",
            "---\nformat:\n  html:\n    theme: theme.scss\n---\n\nHi\n",
        );
        let deps = deps_of(&[
            main,
            (
                "theme.scss",
                "/*-- scss:defaults --*/\n@import \"colors\";\n@import \"gone\";\n",
            ),
            ("_colors.scss", "$bg: #ff0102;\n"),
        ]);
        assert_eq!(deps.qmd_files, paths(&["_colors.scss", "theme.scss"]));

        let deps = deps_of(&[main, ("theme.scss", "/*-- scss:defaults --*/\n$a: (;\n")]);
        assert_eq!(deps.qmd_files, paths(&["theme.scss"]));
    }

    /// Theme files outside the deck dir are not synced, like every other dep.
    #[test]
    fn single_file_deps_theme_guard_drops_escapes() {
        let temp = TempDir::new().unwrap();
        let deck_dir = temp.path().join("deck");
        std::fs::create_dir(&deck_dir).unwrap();
        std::fs::write(temp.path().join("shared.scss"), "/*-- scss:defaults --*/\n").unwrap();
        std::fs::write(
            deck_dir.join("main.qmd"),
            "---\nformat:\n  html:\n    theme: ../shared.scss\n---\n\nHi\n",
        )
        .unwrap();
        let deps =
            resolve_single_file_deps(&deck_dir, std::path::Path::new("main.qmd"), native_arc());
        assert_eq!(deps, SingleFileDeps::default());
    }

    /// A document whose include cannot be resolved still yields its other
    /// dependencies. The render fails in that state
    /// (bd-include-parse-failure-dropped-u4rdjxru), but the watch set is
    /// what lets the author's fix re-trigger a render — emptying it would
    /// strand the preview on the broken version.
    #[test]
    fn single_file_deps_survive_an_unresolvable_include() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::write(root.join("good.qmd"), "![pic](logo.png)\n").unwrap();
        std::fs::write(root.join("logo.png"), b"\x89PNG\r\n").unwrap();
        std::fs::write(
            root.join("main.qmd"),
            "{{< include good.qmd >}}\n\n{{< include gone.qmd >}}\n",
        )
        .unwrap();

        let deps = resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        assert_eq!(
            deps.qmd_files,
            vec![std::path::PathBuf::from("good.qmd")],
            "the resolvable include must still be watched; got {:?}",
            deps.qmd_files,
        );
        assert_eq!(
            deps.binary_files,
            vec![std::path::PathBuf::from("logo.png")],
            "deps reached through the resolvable include must survive too; got {:?}",
            deps.binary_files,
        );
    }

    /// A self-referential include terminates (the stage's own cycle detection)
    /// and records the included file exactly once.
    #[test]
    fn single_file_deps_cycle_terminates() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        // a.qmd includes itself.
        std::fs::write(root.join("a.qmd"), "From A\n\n{{< include a.qmd >}}\n").unwrap();
        std::fs::write(root.join("main.qmd"), "{{< include a.qmd >}}\n").unwrap();

        let deps = resolve_single_file_deps(root, std::path::Path::new("main.qmd"), native_arc());
        assert_eq!(deps.qmd_files, vec![std::path::PathBuf::from("a.qmd")]);
        assert!(deps.binary_files.is_empty());
    }

    /// The under-deck-dir guard drops `../` escapes (both include and image),
    /// missing files, and external URLs — nothing outside the deck dir is
    /// synced even if it exists.
    #[test]
    fn single_file_deps_guard_drops_escapes_missing_and_external() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        // Real files OUTSIDE the deck dir that must NOT be pulled in.
        std::fs::write(root.join("secret.png"), b"\x89PNG\r\n").unwrap();
        std::fs::write(root.join("escape.qmd"), "secret include\n").unwrap();
        let deck_dir = root.join("deck");
        std::fs::create_dir(&deck_dir).unwrap();
        std::fs::write(
            deck_dir.join("main.qmd"),
            "{{< include ../escape.qmd >}}\n\n\
             ![a](../secret.png)\n\n\
             ![b](./missing.png)\n\n\
             ![c](https://example.com/r.png)\n",
        )
        .unwrap();

        // project_root is the deck's own dir in single-file mode.
        let deps =
            resolve_single_file_deps(&deck_dir, std::path::Path::new("main.qmd"), native_arc());
        assert_eq!(
            deps,
            SingleFileDeps::default(),
            "escapes, missing, and external refs are all dropped; got {deps:?}"
        );
    }

    /// The deck's own direct image (no include involved) is still collected —
    /// `resolve_single_file_deps` is a superset of the old direct-image path.
    #[test]
    fn single_file_deps_collects_deck_own_direct_image() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::write(root.join("logo.png"), b"\x89PNG\r\n").unwrap();
        std::fs::write(root.join("deck.qmd"), "![ok](logo.png)\n").unwrap();

        let deps = resolve_single_file_deps(root, std::path::Path::new("deck.qmd"), native_arc());
        assert_eq!(
            deps,
            SingleFileDeps {
                qmd_files: vec![],
                binary_files: vec![std::path::PathBuf::from("logo.png")],
            }
        );
    }

    #[test]
    fn missing_key_defaults_to_manual() {
        // A metadata blob without `preview.engine` → Manual.
        let meta = ConfigValue::from_path(&["title"], "Whatever");
        assert_eq!(
            read_engine_policy_from_metadata(&meta),
            EnginePolicy::Manual
        );
    }

    #[test]
    fn manual_value_parses() {
        let meta = meta_with_preview_engine("manual");
        assert_eq!(
            read_engine_policy_from_metadata(&meta),
            EnginePolicy::Manual
        );
    }

    #[test]
    fn auto_value_parses() {
        let meta = meta_with_preview_engine("auto");
        assert_eq!(read_engine_policy_from_metadata(&meta), EnginePolicy::Auto);
    }

    #[test]
    fn off_value_parses() {
        let meta = meta_with_preview_engine("off");
        assert_eq!(read_engine_policy_from_metadata(&meta), EnginePolicy::Off);
    }

    #[test]
    fn case_insensitive_match() {
        assert_eq!(
            read_engine_policy_from_metadata(&meta_with_preview_engine("AUTO")),
            EnginePolicy::Auto
        );
        assert_eq!(
            read_engine_policy_from_metadata(&meta_with_preview_engine("Off")),
            EnginePolicy::Off
        );
    }

    #[test]
    fn unknown_value_falls_back_to_manual() {
        let meta = meta_with_preview_engine("nonsense");
        assert_eq!(
            read_engine_policy_from_metadata(&meta),
            EnginePolicy::Manual
        );
    }

    #[test]
    fn read_from_project_no_quarto_yml_is_manual() {
        // No _quarto.yml in the project root: single-file pseudo-project,
        // no metadata, fall back to Manual.
        let temp = TempDir::with_prefix("c6-config-").unwrap();
        let runtime = NativeRuntime::new();
        assert_eq!(
            read_engine_policy_from_project(temp.path(), &runtime, None),
            EnginePolicy::Manual
        );
    }

    #[test]
    fn readers_honor_the_profile_selection() {
        let temp = TempDir::with_prefix("c6-config-profile-").unwrap();
        std::fs::write(
            temp.path().join("_quarto.yml"),
            "project:\n  type: website\n",
        )
        .unwrap();
        std::fs::write(
            temp.path().join("_quarto-off.yml"),
            "preview:\n  engine: off\nproject:\n  preview:\n    port: 4321\n",
        )
        .unwrap();
        let runtime = NativeRuntime::new();
        let off = ["off".to_string()];
        assert_eq!(
            read_engine_policy_from_project(temp.path(), &runtime, None),
            EnginePolicy::Manual
        );
        assert_eq!(
            read_engine_policy_from_project(temp.path(), &runtime, Some(&off)),
            EnginePolicy::Off
        );
        assert_eq!(
            read_static_preview_defaults_from_project(temp.path(), &runtime, None).port,
            None
        );
        assert_eq!(
            read_static_preview_defaults_from_project(temp.path(), &runtime, Some(&off)).port,
            Some(4321)
        );
    }

    #[test]
    fn read_from_project_with_auto_quarto_yml() {
        let temp = TempDir::with_prefix("c6-config-auto-").unwrap();
        std::fs::write(
            temp.path().join("_quarto.yml"),
            "preview:\n  engine: auto\n",
        )
        .unwrap();
        let runtime = NativeRuntime::new();
        assert_eq!(
            read_engine_policy_from_project(temp.path(), &runtime, None),
            EnginePolicy::Auto
        );
    }

    #[test]
    fn read_from_project_with_off_quarto_yml() {
        let temp = TempDir::with_prefix("c6-config-off-").unwrap();
        std::fs::write(temp.path().join("_quarto.yml"), "preview:\n  engine: off\n").unwrap();
        let runtime = NativeRuntime::new();
        assert_eq!(
            read_engine_policy_from_project(temp.path(), &runtime, None),
            EnginePolicy::Off
        );
    }

    // ── resolve_project_resource_html (bd-kjrpya2d, part 2) ──────────

    #[test]
    fn resource_html_empty_without_quarto_yml() {
        let temp = TempDir::with_prefix("kj-res-none-").unwrap();
        std::fs::write(temp.path().join("slides.html"), "<html></html>").unwrap();
        let runtime = NativeRuntime::new();
        // No `_quarto.yml` → no project `resources:` → nothing synced.
        assert!(resolve_project_resource_html(temp.path(), &runtime, None).is_empty());
    }

    #[test]
    fn resource_html_empty_when_resources_absent() {
        let temp = TempDir::with_prefix("kj-res-absent-").unwrap();
        std::fs::write(
            temp.path().join("_quarto.yml"),
            "project:\n  type: website\n",
        )
        .unwrap();
        std::fs::write(temp.path().join("slides.html"), "<html></html>").unwrap();
        let runtime = NativeRuntime::new();
        // `.html` is NOT auto-synced just because it exists — only the
        // resources-scoped set is (bd-teh4hbli trust boundary).
        assert!(resolve_project_resource_html(temp.path(), &runtime, None).is_empty());
    }

    #[test]
    fn resource_html_resolves_directory_pattern_html_only() {
        let temp = TempDir::with_prefix("kj-res-dir-").unwrap();
        std::fs::write(
            temp.path().join("_quarto.yml"),
            "project:\n  type: website\n  resources:\n    - examples\n",
        )
        .unwrap();
        std::fs::create_dir(temp.path().join("examples")).unwrap();
        std::fs::write(
            temp.path().join("examples/slides.html"),
            "<html><body>deck</body></html>",
        )
        .unwrap();
        // A non-html resource in the same dir must be excluded — the
        // deck's images flow through the binary asset walker, not here.
        std::fs::write(temp.path().join("examples/logo.png"), [0x89, 0x50]).unwrap();

        let runtime = NativeRuntime::new();
        let html = resolve_project_resource_html(temp.path(), &runtime, None);
        assert_eq!(html, vec![std::path::PathBuf::from("examples/slides.html")]);
    }

    #[test]
    fn resource_html_resolves_explicit_glob() {
        let temp = TempDir::with_prefix("kj-res-glob-").unwrap();
        std::fs::write(
            temp.path().join("_quarto.yml"),
            "project:\n  type: website\n  resources:\n    - \"decks/*.html\"\n",
        )
        .unwrap();
        std::fs::create_dir(temp.path().join("decks")).unwrap();
        std::fs::write(temp.path().join("decks/a.html"), "<html>a</html>").unwrap();
        std::fs::write(temp.path().join("decks/b.html"), "<html>b</html>").unwrap();

        let runtime = NativeRuntime::new();
        let html = resolve_project_resource_html(temp.path(), &runtime, None);
        assert_eq!(
            html,
            vec![
                std::path::PathBuf::from("decks/a.html"),
                std::path::PathBuf::from("decks/b.html"),
            ]
        );
    }

    #[test]
    fn resource_files_resolves_full_set_with_disk_paths() {
        // The disk-serve route needs EVERY declared resource file (the deck
        // HTML *and* its slides_files/ sidecars), mapped to its absolute
        // source path — not just the .html.
        let temp = TempDir::with_prefix("kj-res-files-").unwrap();
        std::fs::write(
            temp.path().join("_quarto.yml"),
            "project:\n  type: website\n  resources:\n    - examples\n",
        )
        .unwrap();
        std::fs::create_dir_all(temp.path().join("examples/d/slides_files/revealjs")).unwrap();
        std::fs::write(temp.path().join("examples/d/slides.html"), "<html></html>").unwrap();
        std::fs::write(
            temp.path()
                .join("examples/d/slides_files/revealjs/reveal.js"),
            "/*js*/",
        )
        .unwrap();
        std::fs::write(
            temp.path()
                .join("examples/d/slides_files/revealjs/reveal.css"),
            "/*css*/",
        )
        .unwrap();

        let runtime = NativeRuntime::new();
        let mut files = resolve_project_resource_files(temp.path(), &runtime, None);
        files.sort_by(|a, b| a.0.cmp(&b.0));

        let rels: Vec<&str> = files.iter().map(|(r, _)| r.as_str()).collect();
        assert_eq!(
            rels,
            vec![
                "examples/d/slides.html",
                "examples/d/slides_files/revealjs/reveal.css",
                "examples/d/slides_files/revealjs/reveal.js",
            ],
            "must include the deck HTML AND its slides_files sidecars"
        );
        // Each maps to a real, readable absolute source path.
        for (rel, disk) in &files {
            assert!(
                disk.is_absolute(),
                "{rel} → non-absolute disk path {disk:?}"
            );
            assert!(disk.is_file(), "{rel} → {disk:?} is not a file");
        }
        // Spot-check one maps to the right on-disk file.
        let js = files
            .iter()
            .find(|(r, _)| r == "examples/d/slides_files/revealjs/reveal.js")
            .unwrap();
        assert_eq!(std::fs::read_to_string(&js.1).unwrap(), "/*js*/");
    }
}

/// Phase 4 of `q2 preview --static` (bd-sl79jjiq): Quarto 1's
/// `project: preview:` keys as defaults the CLI flags override.
#[cfg(test)]
mod static_preview_defaults_tests {
    use super::*;

    use quarto_pandoc_types::ConfigMapEntry;
    use quarto_source_map::{By, SourceInfo};

    fn map(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        let si = SourceInfo::generated(By::programmatic_config());
        ConfigValue::new_map(
            entries
                .into_iter()
                .map(|(key, value)| ConfigMapEntry {
                    key: key.to_string(),
                    key_source: si.clone(),
                    value,
                })
                .collect(),
            si,
        )
    }

    /// `project: { preview: { <key>: <value>, … } }` with string
    /// scalars, which is how bare front-matter values arrive.
    fn meta(pairs: &[(&str, &str)]) -> ConfigValue {
        let preview = map(pairs
            .iter()
            .map(|(k, v)| (*k, ConfigValue::from_path(&[], v)))
            .collect());
        map(vec![("project", map(vec![("preview", preview)]))])
    }

    #[test]
    fn absent_block_yields_all_none_and_nothing_ignored() {
        let d = read_static_preview_defaults(&ConfigValue::from_path(&["title"], "t"));
        assert_eq!(d, StaticPreviewDefaults::default());
        assert!(d.unsupported.is_empty());
    }

    #[test]
    fn every_supported_key_is_read() {
        let d = read_static_preview_defaults(&meta(&[
            ("port", "4321"),
            ("host", "0.0.0.0"),
            ("browser", "false"),
            ("watch-inputs", "false"),
            ("navigate", "false"),
        ]));
        assert_eq!(d.port, Some(4321));
        assert_eq!(d.host.as_deref(), Some("0.0.0.0"));
        assert_eq!(d.browser, Some(false));
        assert_eq!(d.watch_inputs, Some(false));
        assert_eq!(d.navigate, Some(false));
        assert!(d.unsupported.is_empty());
    }

    #[test]
    fn unsupported_q1_keys_are_reported_by_name() {
        let d = read_static_preview_defaults(&meta(&[("timeout", "300"), ("port", "1")]));
        assert_eq!(d.unsupported, vec!["timeout".to_string()]);
        let serve = map(vec![("cmd", ConfigValue::from_path(&[], "npm run dev"))]);
        let preview = map(vec![
            ("port", ConfigValue::from_path(&[], "1")),
            ("serve", serve),
        ]);
        let m = map(vec![("project", map(vec![("preview", preview)]))]);
        let d = read_static_preview_defaults(&m);
        assert_eq!(d.unsupported, vec!["serve".to_string()]);
    }

    #[test]
    fn unparseable_values_are_ignored_not_fatal() {
        let d = read_static_preview_defaults(&meta(&[("port", "lots"), ("browser", "maybe")]));
        assert_eq!(d.port, None);
        assert_eq!(d.browser, None);
    }
}

#[cfg(test)]
mod engine_policy_overlay_tests {
    use super::*;
    use serde_json::json;

    fn resolve(project: EnginePolicy, overlay: serde_json::Value) -> Result<EnginePolicy, String> {
        engine_policy_with_overlay(project, Some(&overlay))
    }

    /// No `-M`, or a `-M` without `preview.engine`, leaves the project's policy alone.
    #[test]
    fn without_a_preview_engine_key_the_project_policy_stands() {
        for p in [EnginePolicy::Manual, EnginePolicy::Auto, EnginePolicy::Off] {
            assert_eq!(engine_policy_with_overlay(p, None), Ok(p));
            assert_eq!(resolve(p, json!({"execute": {"record": true}})), Ok(p));
            assert_eq!(resolve(p, json!({"preview": {"port": 4000}})), Ok(p));
        }
    }

    /// A standalone document has no `_quarto.yml`, so the project policy is `Manual` and `-M`
    /// is the only way to ask for `auto`.
    #[test]
    fn a_standalone_document_can_ask_for_auto() {
        assert_eq!(
            resolve(EnginePolicy::Manual, json!({"preview": {"engine": "auto"}})),
            Ok(EnginePolicy::Auto)
        );
    }

    #[test]
    fn minus_m_wins_over_the_project() {
        let auto = json!({"preview": {"engine": "auto"}});
        let off = json!({"preview": {"engine": "off"}});
        let manual = json!({"preview": {"engine": "manual"}});
        assert_eq!(resolve(EnginePolicy::Off, auto), Ok(EnginePolicy::Auto));
        assert_eq!(resolve(EnginePolicy::Auto, off), Ok(EnginePolicy::Off));
        assert_eq!(
            resolve(EnginePolicy::Auto, manual),
            Ok(EnginePolicy::Manual)
        );
    }

    /// The boolean forms (YAML reads a bare `off` or `no` as `false`), and the string aliases
    /// the project read accepts.
    #[test]
    fn the_boolean_and_alias_forms_map_as_the_project_read_maps_them() {
        let engine =
            |v: serde_json::Value| resolve(EnginePolicy::Auto, json!({"preview": {"engine": v}}));
        assert_eq!(engine(json!(false)), Ok(EnginePolicy::Off));
        assert_eq!(engine(json!(true)), Ok(EnginePolicy::Manual));
        for alias in ["off", "none", "no", "false", "OFF"] {
            assert_eq!(engine(json!(alias)), Ok(EnginePolicy::Off), "{alias}");
        }
        assert_eq!(engine(json!(" Auto ")), Ok(EnginePolicy::Auto));
    }

    /// An unknown value is an error naming the key and the accepted values.
    #[test]
    fn an_unknown_value_is_an_error() {
        for bad in [json!("autoo"), json!(3), json!(null), json!(["auto"])] {
            let err = resolve(
                EnginePolicy::Manual,
                json!({"preview": {"engine": bad.clone()}}),
            )
            .expect_err(&format!("{bad} must be refused"));
            assert!(err.contains("preview.engine"), "{err}");
            assert!(err.contains("auto"), "{err}");
        }
    }
}
