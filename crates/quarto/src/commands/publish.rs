//! Publish command — CLI surface.
//!
//! This module is intentionally thin: parse args, validate flag
//! combinations, build the `PublishInput` / `PublishUx` /
//! `PublishRenderer` / `PublishHost` quartet, and hand off to
//! `quarto_publish::execute`. The actual publish flow (provider
//! lookup, prepare → commit → verify) lives in the `quarto-publish`
//! crate.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use async_trait::async_trait;
use clap::Parser;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::project::render_scripts;
use quarto_core::{Format, ProjectContext, RenderToFileOptions};
use quarto_publish::cli::{PublishCli, validate_and_resolve};
use quarto_publish::renderer::{PublishRenderFlags, PublishRenderer, SourceInput, SourceInventory};
use quarto_publish::types::{PublishError, PublishFiles, PublishInput, PublishKind};
use quarto_publish::{ExecuteArgs, NativeHost, ProviderRegistry, execute as run_publish};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// `q2 publish <provider> …` — one clap subcommand per built-in
/// provider, so each provider documents (`q2 publish <provider>
/// --help`) and validates its own flags. Names that are not built in
/// fall through to [`PublishTarget::External`] and are looked up in
/// the runtime [`ProviderRegistry`] (the seam for extension-defined
/// providers), taking the common flags plus generic `-P key=value`
/// options.
#[derive(clap::Subcommand, Debug)]
pub enum PublishTarget {
    /// Publish to GitHub Pages (push the rendered site to a `gh-pages` branch)
    #[command(name = "gh-pages")]
    GhPages(GhPagesArgs),

    /// Publish to Posit Connect (also accepts Quarto 1's name, `connect`)
    ///
    /// Credentials come from --server/--api-key, else CONNECT_SERVER +
    /// CONNECT_API_KEY, else the posit CLI's login (`posit connect
    /// login`, read with `posit connect token`; set
    /// QUARTO_NO_POSIT_CLI=1 to skip it), else an account saved by
    /// Quarto 1. Options can also be set under `publish: posit-connect:`
    /// in _quarto.yml.
    #[command(name = "posit-connect", visible_alias = "connect")]
    PositConnect(PositConnectArgs),

    /// A provider that is not built in (looked up at runtime)
    #[command(external_subcommand)]
    External(Vec<String>),
}

/// Flags every provider accepts.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct CommonPublishArgs {
    /// Document or project to publish (defaults to the current directory)
    pub path: Option<String>,

    /// Do not render before publishing
    #[arg(long = "no-render", action = clap::ArgAction::SetTrue)]
    pub no_render: bool,

    /// Do not prompt for input (errors if input is required)
    #[arg(long = "no-prompt", action = clap::ArgAction::SetTrue)]
    pub no_prompt: bool,

    /// Do not open the browser to the published URL
    #[arg(long = "no-browser", action = clap::ArgAction::SetTrue)]
    pub no_browser: bool,

    /// Do not wait for the deployment to be live (incompatible
    /// with --browser; pass --no-browser too)
    #[arg(long = "no-wait", action = clap::ArgAction::SetTrue)]
    pub no_wait: bool,

    /// Run prepare + render but do not push or upload anything
    #[arg(long = "dry-run", action = clap::ArgAction::SetTrue)]
    pub dry_run: bool,

    /// Active project profile(s) (comma-separated or repeated).
    #[arg(long)]
    pub profile: Vec<String>,

    /// Emit machine-readable output (implies --no-prompt;
    /// final PublishOutcome on stdout, NDJSON events on stderr)
    #[arg(long, action = clap::ArgAction::SetTrue)]
    pub json: bool,

    /// Print only warnings and errors (no progress or informational
    /// messages). The final outcome still goes to stdout
    #[arg(long, action = clap::ArgAction::SetTrue)]
    pub quiet: bool,
}

/// `q2 publish gh-pages` flags (no provider-specific ones yet).
#[derive(clap::Args, Debug, Clone)]
pub struct GhPagesArgs {
    #[command(flatten)]
    pub common: CommonPublishArgs,
}

/// How `q2 publish posit-connect` publishes.
#[derive(clap::ValueEnum, Debug, Clone, Copy)]
pub enum ConnectModeArg {
    /// Render locally and upload the output (works with any Connect)
    Rendered,
    /// Upload the sources for Connect to render with Quarto 2 (not yet available)
    Source,
}

/// `q2 publish posit-connect` flags.
#[derive(clap::Args, Debug, Clone)]
pub struct PositConnectArgs {
    #[command(flatten)]
    pub common: CommonPublishArgs,

    /// Publish rendered output (default) or sources
    #[arg(long, value_enum)]
    pub mode: Option<ConnectModeArg>,

    /// Connect server URL (e.g. https://connect.example.com)
    #[arg(long)]
    pub server: Option<String>,

    /// Connect API key (used for this publish only; prefer CONNECT_API_KEY)
    #[arg(long = "api-key", visible_alias = "token", value_name = "KEY")]
    pub api_key: Option<String>,

    /// GUID of existing content to publish to (not recorded in _publish.yml)
    #[arg(long, value_name = "GUID")]
    pub id: Option<String>,

    /// Content title (defaults to the site or document title)
    #[arg(long)]
    pub title: Option<String>,

    /// Write the source manifest.json into the project and stop (no
    /// upload, no credentials needed). Implies --mode source; commit the
    /// file to publish from git on Connect
    #[arg(long = "write-manifest")]
    pub write_manifest: bool,
}

impl PositConnectArgs {
    /// The flags the user passed, as `provider_options` keys.
    fn provider_options(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut m = serde_json::Map::new();
        if self.write_manifest {
            m.insert("write-manifest".into(), true.into());
            if self.mode.is_none() {
                m.insert("mode".into(), "source".into());
            }
        }
        if let Some(mode) = self.mode {
            let mode = match mode {
                ConnectModeArg::Rendered => "rendered",
                ConnectModeArg::Source => "source",
            };
            m.insert("mode".into(), mode.into());
        }
        for (key, value) in [
            ("server", &self.server),
            ("api-key", &self.api_key),
            ("id", &self.id),
            ("title", &self.title),
        ] {
            if let Some(v) = value {
                m.insert(key.into(), v.clone().into());
            }
        }
        m
    }
}

/// Flags for a runtime-registered provider: the common ones plus
/// untyped `-P key=value` options that land in `provider_options`.
#[derive(clap::Parser, Debug)]
#[command(no_binary_name = true)]
struct ExternalArgs {
    #[command(flatten)]
    common: CommonPublishArgs,

    /// Provider option, as KEY=VALUE (repeatable). VALUE is read as a
    /// YAML scalar, so `-P wait=false` passes a boolean
    #[arg(short = 'P', long = "option", value_name = "KEY=VALUE")]
    options: Vec<String>,
}

/// A parsed `q2 publish` invocation, provider-agnostic.
struct PublishInvocation {
    provider: String,
    common: CommonPublishArgs,
    /// Provider-specific flags the user actually passed (omitted
    /// flags must be absent, so they don't mask `_quarto.yml`).
    provider_cli_options: serde_json::Map<String, serde_json::Value>,
}

impl PublishInvocation {
    fn from_target(target: PublishTarget) -> Result<Self> {
        match target {
            PublishTarget::GhPages(args) => Ok(Self {
                provider: "gh-pages".to_string(),
                common: args.common,
                provider_cli_options: serde_json::Map::new(),
            }),
            PublishTarget::PositConnect(args) => Ok(Self {
                provider: "posit-connect".to_string(),
                provider_cli_options: args.provider_options(),
                common: args.common,
            }),
            PublishTarget::External(argv) => {
                let mut argv = argv.into_iter();
                let provider = argv
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("missing provider name"))?;
                let parsed = ExternalArgs::try_parse_from(argv)
                    .map_err(|e| anyhow::anyhow!("q2 publish {provider}: {e}"))?;
                Ok(Self {
                    provider,
                    common: parsed.common,
                    provider_cli_options: parse_key_value_options(&parsed.options)?,
                })
            }
        }
    }
}

/// Parse `-P key=value` options; values are YAML scalars.
fn parse_key_value_options(
    options: &[String],
) -> Result<serde_json::Map<String, serde_json::Value>> {
    let mut map = serde_json::Map::new();
    for opt in options {
        let (key, value) = opt
            .split_once('=')
            .ok_or_else(|| anyhow::anyhow!("-P {opt}: expected KEY=VALUE"))?;
        if key.is_empty() {
            anyhow::bail!("-P {opt}: empty KEY");
        }
        let value: serde_json::Value = serde_yaml::from_str::<serde_json::Value>(value)
            .ok()
            .filter(|v| !v.is_object() && !v.is_array())
            .unwrap_or_else(|| serde_json::Value::String(value.to_string()));
        map.insert(key.to_string(), value);
    }
    Ok(map)
}

/// Execute the `quarto publish` command.
pub fn execute(target: Option<PublishTarget>) -> Result<()> {
    // No interactive provider picker yet.
    let target = target.ok_or_else(|| {
        anyhow::anyhow!(
            "Specify a provider, e.g. `q2 publish gh-pages`. \
             Available providers: {}",
            ProviderRegistry::with_builtins().known_names().join(", ")
        )
    })?;
    let PublishInvocation {
        provider: provider_name,
        common: args,
        provider_cli_options,
    } = PublishInvocation::from_target(target)?;

    // Resolve flag combinations.
    let cli = PublishCli {
        render: if args.no_render { Some(false) } else { None },
        prompt: if args.no_prompt { Some(false) } else { None },
        browser: if args.no_browser { Some(false) } else { None },
        wait: if args.no_wait { Some(false) } else { None },
        dry_run: args.dry_run,
        json: args.json,
    };
    let validated = validate_and_resolve(cli).map_err(|e| anyhow::anyhow!("{}", e))?;
    let ux = validated.ux;

    let registry = ProviderRegistry::with_builtins();
    let provider = registry.find(&provider_name).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown provider '{provider_name}'. Available providers: {}",
            registry.known_names().join(", ")
        )
    })?;

    // Resolve the path to publish.
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let cwd = runtime
        .cwd()
        .map_err(|e| anyhow::anyhow!("failed to get current directory: {e}"))?;
    let path = match args.path {
        Some(p) => {
            let p = PathBuf::from(p);
            if p.is_absolute() { p } else { cwd.join(p) }
        }
        None => cwd.clone(),
    };

    let profile_selection: Option<Vec<String>> =
        quarto_core::project::project_profile::cli_selection(&args.profile).map(<[String]>::to_vec);
    let project = ProjectContext::discover_with_profile(
        &path,
        runtime.as_ref(),
        profile_selection.as_deref(),
    )
    .context("failed to discover project context for publish")?;

    let project_dir = project.dir.clone();
    let metadata = project.config.metadata.as_ref();
    let (kind, source) = publish_kind_and_source(&project, &path)?;
    let title = match kind {
        PublishKind::Site => derive_title(&project, &project_dir),
        PublishKind::Document => document_title(&source),
    };
    let slug = simple_slug(&title);
    let site_url = quarto_core::project::website_config::website_site_url(
        metadata.unwrap_or(&Default::default()),
    );
    let provider_options = quarto_publish::config::merge_provider_options(
        provider_cli_options,
        metadata,
        provider.name(),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;

    let input = PublishInput {
        project_dir: project_dir.clone(),
        kind,
        title,
        slug,
        site_url,
        source,
        provider_options,
    };

    // Construct host and renderer. Coded diagnostics follow the
    // project's `diagnostics:` policy (`_quarto.yml` only: they are
    // about the publish as a whole).
    let host = NativeHost::new(ux.json)
        .with_quiet(args.quiet)
        .with_diagnostic_policy(
            quarto_core::diagnostic_policy::DiagnosticPolicy::for_project(&project.config),
        );
    let renderer = ProjectPublishRenderer {
        project_dir: project_dir.clone(),
        kind,
        runtime: runtime.clone(),
        profile_selection,
    };

    // `posit-connect --write-manifest` writes the source manifest and
    // stops: no credentials, no network, so it bypasses the publish flow.
    if provider.name() == quarto_publish::posit_connect::PROVIDER_NAME {
        let opts: quarto_publish::posit_connect::ConnectOptions = input
            .provider_options_as(quarto_publish::posit_connect::PROVIDER_NAME)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if opts.write_manifest {
            if opts.mode != quarto_publish::posit_connect::ConnectMode::Source {
                anyhow::bail!(
                    "--write-manifest writes a source manifest; it cannot be combined with --mode rendered"
                );
            }
            let (path, plan) = pollster::block_on(
                quarto_publish::posit_connect::write_source_manifest(&renderer),
            )
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            if ux.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "manifest": path.display().to_string(),
                        "files": plan.files.len(),
                        "bytes": plan.bytes,
                        "primary": plan.primary,
                        "engines": plan.engines,
                        "quarto_version": plan.quarto_version,
                        "requires": plan.requires,
                    })
                );
            } else {
                println!(
                    "Wrote {} ({} files; Connect renders {} with Quarto {}).",
                    path.display(),
                    plan.files.len(),
                    plan.primary,
                    plan.requires
                );
            }
            return Ok(());
        }
    }

    // Surface validation notes (e.g. dry-run silently turning
    // browser off).
    if !ux.json && !args.quiet {
        for note in &validated.notes {
            eprintln!("{note}");
        }
    }

    // Drive the publish.
    let outcome = pollster::block_on(run_publish(ExecuteArgs {
        provider_name: provider.name().to_string(),
        input,
        ux: ux.clone(),
        registry: &registry,
        renderer: &renderer,
        host: &host,
    }));

    match outcome {
        Ok(outcome) => {
            // Outcome goes to stdout (machine consumers can read it
            // without parsing through stderr noise).
            println!("{}", host.render_outcome(&outcome));
            Ok(())
        }
        Err(e) => {
            if ux.json {
                let payload = serde_json::json!({
                    "error": {
                        "code": e.code(),
                        "provider": e.provider(),
                        "message": e.to_string(),
                    }
                });
                println!("{payload}");
                std::process::exit(1);
            } else {
                Err(anyhow::anyhow!("{}", e))
            }
        }
    }
}

/// Decide what is being published, and which path keys its
/// `_publish.yml` entry.
///
/// A real project (a `_quarto.yml` was found) publishes as a site,
/// keyed by the project directory. Anything else publishes as a
/// document, keyed by the document file: the given path when it is a
/// file, or the only input of a directory that has exactly one (Q1's
/// rule; more than one is an error). The test is the config file, not
/// `is_single_file`: discovering a bare directory yields a
/// directory-shaped context whose "output dir" is the working tree
/// itself, and publishing that as a site swept up `.git/`.
fn publish_kind_and_source(
    project: &ProjectContext,
    path: &std::path::Path,
) -> Result<(PublishKind, PathBuf)> {
    if project.config.config_path.is_some() {
        return Ok((PublishKind::Site, project.dir.clone()));
    }
    if path.is_file() {
        return Ok((PublishKind::Document, path.to_path_buf()));
    }
    match project.files.as_slice() {
        [only] => Ok((PublishKind::Document, only.input.clone())),
        [] => anyhow::bail!("nothing to publish in {}", path.display()),
        _ => anyhow::bail!(
            "{} has several documents and no _quarto.yml; pass the document to publish \
             (e.g. `q2 publish <provider> report.qmd`)",
            path.display()
        ),
    }
}

/// Title for a single-document publish: the front matter's plain
/// `title:` string (Q1 parity), else the file stem.
fn document_title(source: &std::path::Path) -> String {
    let from_front_matter = std::fs::read_to_string(source)
        .ok()
        .and_then(|text| quarto_core::format::extract_yaml_frontmatter(&text))
        .and_then(|yaml| serde_yaml::from_str::<serde_yaml::Value>(&yaml).ok())
        .and_then(|v| v.get("title").and_then(|t| t.as_str()).map(str::to_string))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    from_front_matter.unwrap_or_else(|| {
        source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .to_string()
    })
}

/// Derive a site title from project config or directory name.
fn derive_title(project: &ProjectContext, project_dir: &std::path::Path) -> String {
    if let Some(meta) = project.config.metadata.as_ref()
        && let Some(t) = quarto_core::project::website_config::website_title(meta)
    {
        return t;
    }
    project_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string()
}

/// Lossy-but-fine slug derivation. Phase 1 doesn't need
/// gfm-identifier exactness — providers that care will sanitize
/// further.
fn simple_slug(title: &str) -> String {
    let mut s = String::new();
    let mut last_dash = false;
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !s.is_empty() {
            s.push('-');
            last_dash = true;
        }
    }
    if s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() {
        "untitled".to_string()
    } else {
        s
    }
}

/// `PublishRenderer` impl that drives the project pipeline.
///
/// Derives `PublishFiles` from the `ProjectRenderSummary` (the
/// orchestrator's concrete output paths) — *not* from a filesystem
/// walk. This is the load-bearing design choice that makes the
/// trait WASM-portable in the future (a browser-side renderer has
/// no filesystem to walk).
struct ProjectPublishRenderer {
    project_dir: PathBuf,
    /// Site or single document; decides how support files are found
    /// (see the end of `render`).
    kind: PublishKind,
    runtime: Arc<dyn SystemRuntime>,
    /// `--profile` selection, carried so the render-time (re-)discovery
    /// resolves the same project profiles as the top-level discovery
    /// (bd-fu16z22k).
    profile_selection: Option<Vec<String>>,
}

#[async_trait]
impl PublishRenderer for ProjectPublishRenderer {
    async fn render(&self, _flags: &PublishRenderFlags) -> Result<PublishFiles, PublishError> {
        // We block in-place here because ProjectPipeline isn't
        // Send-friendly yet (uses internal !Send state in some of
        // the Pass-1 plumbing). pollster::block_on inside the async
        // fn is fine — we're already inside pollster's event loop
        // at the top level, but ProjectPipeline.run() returns its
        // own future that is sync-friendly.
        //
        // FIXME(bd-t3ny Phase 2): once ProjectPipeline is fully
        // Send + Sync, replace this with a normal `.await`.
        let project_dir = self.project_dir.clone();
        let runtime = self.runtime.clone();
        let profile_selection = self.profile_selection.clone();
        let kind = self.kind;

        let result: Result<PublishFiles, PublishError> = pollster::block_on(async move {
            let mut project = ProjectContext::discover_with_profile(
                &project_dir,
                runtime.as_ref(),
                profile_selection.as_deref(),
            )
            .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;

            // bd-w348iu63: run `project.pre-render` scripts before
            // the pipeline, then re-discover so script-created
            // inputs are rendered and config edits are honored
            // (`project.type` / `project.output-dir` changes are
            // forbidden). Same bracket as `q2 render`'s
            // `execute_project`; a publish renders the full project.
            if !project.config.pre_render_scripts.is_empty() {
                let input_files =
                    publish_relative_paths(project.files.iter().map(|f| &f.input), &project.dir);
                let script_env = quarto_core::project::environment::subprocess_env_for_project(
                    runtime.as_ref(),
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
                    render_all: true,
                    quiet: false,
                    file_count: input_files.len(),
                    project_env: &script_env,
                };
                render_scripts::run_render_scripts(
                    render_scripts::ScriptPhase::PreRender,
                    &project.config.pre_render_scripts,
                    &ctx,
                    &input_files,
                )
                .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;

                let re_project = ProjectContext::discover_with_profile(
                    &project_dir,
                    runtime.as_ref(),
                    profile_selection.as_deref(),
                )
                .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;
                render_scripts::check_forbidden_mutations(&project.config, &re_project.config)
                    .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;
                project = re_project;
            }

            let project_type = project_type_for(&project);
            let format = Format::from_format_string("html")
                .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;
            let format_str = format.identifier.to_string();
            let options = RenderToFileOptions::default();
            let mut pipeline = ProjectPipeline::new(
                &mut project,
                project_type,
                format,
                &format_str,
                &options,
                runtime.clone(),
            );
            let summary = pipeline
                .run_with_book_support()
                .await
                .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;

            // bd-w348iu63: `project.post-render` scripts run after
            // the render, before the publish upload — files they add
            // to the output dir are picked up by the sidecar walk
            // below. `QUARTO_PROJECT_OUTPUT_FILES` lists the actual
            // pipeline outputs, project-relative.
            if !project.config.post_render_scripts.is_empty() {
                let output_files = publish_relative_paths(
                    summary.outputs.iter().map(|o| &o.output_path),
                    &project.dir,
                );
                let script_env = quarto_core::project::environment::subprocess_env_for_project(
                    runtime.as_ref(),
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
                    render_all: true,
                    quiet: false,
                    file_count: summary.outputs.len(),
                    project_env: &script_env,
                };
                render_scripts::run_render_scripts(
                    render_scripts::ScriptPhase::PostRender,
                    &project.config.post_render_scripts,
                    &ctx,
                    &output_files,
                )
                .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;
            }

            // Translate the summary into PublishFiles by collecting
            // each output path relative to the project's output dir.
            let output_dir = project.output_dir.clone();
            let mut files: Vec<String> = Vec::with_capacity(summary.outputs.len());
            for o in &summary.outputs {
                let rel = o
                    .output_path
                    .strip_prefix(&output_dir)
                    .unwrap_or(&o.output_path)
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push(rel);
            }

            // bd-o8pr Phase 4: prefer the render manifest when
            // present. The orchestrator emits
            // `.quarto/render-manifest.json` listing every published
            // resource (with origin metadata) right after the copy
            // step. Reading it here is cheap, gives us the resource
            // entries directly (no dir-walk filtering needed), and
            // means the contract between render and publish is
            // explicit. The manifest's `output` paths are project-
            // relative inside `output_dir`, so they slot into
            // `files` without further math.
            //
            // Falls back to dir-walk when the manifest is absent
            // (renders from a Quarto version older than this one).
            let manifest_path = project
                .dir
                .join(quarto_core::project_resources::RenderManifest::FILENAME);
            let used_manifest = if manifest_path.exists() {
                match std::fs::read_to_string(&manifest_path).ok().and_then(|s| {
                    quarto_core::project_resources::RenderManifest::from_json(&s).ok()
                }) {
                    Some(manifest) => {
                        for r in &manifest.resources {
                            files.push(r.output.clone());
                        }
                        true
                    }
                    None => false,
                }
            } else {
                false
            };

            // Sidecar files (themes, JS deps under site_libs/, etc.)
            // are *not* in the manifest's `resources` array — they
            // live in the artifact store and are flushed separately.
            // Walk the output dir to pick them up. (The walk is
            // bounded to the orchestrator's own output dir, not the
            // user's working tree.)
            //
            // A single document renders next to its source, so its
            // "output dir" *is* the user's working tree: walk only each
            // output's `<stem>_files/` support directory instead.
            match kind {
                PublishKind::Site => collect_sidecar_files(&output_dir, &mut files)
                    .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?,
                PublishKind::Document => {
                    for o in &summary.outputs {
                        let Some(stem) = o.output_path.file_stem() else {
                            continue;
                        };
                        let support = o
                            .output_path
                            .with_file_name(format!("{}_files", stem.to_string_lossy()));
                        if support.is_dir() {
                            let mut support_files = Vec::new();
                            collect_sidecar_files(&support, &mut support_files)
                                .map_err(|e| PublishError::Other(anyhow::anyhow!("{e}")))?;
                            let prefix = support
                                .strip_prefix(&output_dir)
                                .unwrap_or(&support)
                                .to_string_lossy()
                                .replace('\\', "/");
                            files
                                .extend(support_files.into_iter().map(|f| format!("{prefix}/{f}")));
                        }
                    }
                }
            }

            tracing::debug!(
                "publish: {} files via {} (output_dir={})",
                files.len(),
                if used_manifest {
                    "manifest + dir-walk for sidecars"
                } else {
                    "dir-walk only"
                },
                output_dir.display()
            );

            // Dedup (stable order).
            let mut seen = std::collections::HashSet::new();
            files.retain(|f| seen.insert(f.clone()));

            let root_file = root_file_for(&files);
            Ok(PublishFiles {
                base_dir: output_dir,
                root_file,
                files,
            })
        });

        result
    }

    /// Pass 1 only (a dry run): which documents a render would render
    /// and their engines, without executing code or writing output.
    async fn inventory(&self) -> Result<SourceInventory, PublishError> {
        let project_dir = self.project_dir.clone();
        let runtime = self.runtime.clone();
        let profile_selection = self.profile_selection.clone();
        // Same blocking bridge as `render` (ProjectPipeline is not Send).
        pollster::block_on(async move {
            let err = |e: &dyn std::fmt::Display| PublishError::Other(anyhow::anyhow!("{e}"));
            let mut project = ProjectContext::discover_with_profile(
                &project_dir,
                runtime.as_ref(),
                profile_selection.as_deref(),
            )
            .map_err(|e| err(&e))?;
            let has_config = project.config.config_path.is_some();
            let project_type = project.config.project_kind.as_str().to_string();
            let quarto_required = project
                .config
                .declared_quarto_required
                .as_ref()
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let output_dir = project
                .output_dir
                .strip_prefix(&project.dir)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .filter(|p| !p.is_empty());
            let dir = project.dir.clone();

            let project_kind = project_type_for(&project);
            let format = Format::from_format_string("html").map_err(|e| err(&e))?;
            let format_str = format.identifier.to_string();
            let options = RenderToFileOptions::default();
            let mut pipeline = ProjectPipeline::new(
                &mut project,
                project_kind,
                format,
                &format_str,
                &options,
                runtime.clone(),
            )
            .with_dry_run(true);
            let summary = pipeline
                .run_with_book_support()
                .await
                .map_err(|e| err(&e))?;
            let report = summary.dry_run.unwrap_or_default();
            let inputs = report
                .would_render
                .into_iter()
                .map(|f| SourceInput {
                    path: f
                        .input
                        .strip_prefix(&dir)
                        .unwrap_or(&f.input)
                        .to_string_lossy()
                        .replace('\\', "/"),
                    engines: f.engines,
                    languages: f.engine_languages,
                    failed: f.failed,
                })
                .collect::<Vec<_>>();
            let uses_jupyter = inputs
                .iter()
                .any(|i| i.engines.iter().flatten().any(|e| e == "jupyter"));
            let python = if uses_jupyter {
                local_jupyter_python()
            } else {
                None
            };
            Ok(SourceInventory {
                project_dir: dir,
                has_config,
                project_type,
                output_dir,
                quarto_required,
                quarto_version: quarto_util::version::cli_version().to_string(),
                inputs,
                python,
            })
        })
    }
}

/// The Python behind the Jupyter kernel a local render would use for
/// Python code: the same pick as the Jupyter engine's
/// `kernel_for_language` (a Python kernelspec inside `$VIRTUAL_ENV` when
/// there is one, else the first Python kernelspec found). `None` when
/// there is no Python kernel or its interpreter cannot be run.
///
/// Kernelspec discovery runs `jupyter --paths` through tokio's process
/// API, so it gets its own small runtime: the publish command is
/// driven by `pollster`, which has no reactor.
fn local_jupyter_python() -> Option<quarto_publish::renderer::PythonEnvironment> {
    let specs = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?
        .block_on(quarto_core::engine::jupyter::list_kernelspecs());
    let python_specs: Vec<_> = specs
        .iter()
        .filter(|k| k.language.eq_ignore_ascii_case("python"))
        .collect();
    let venv = std::env::var("VIRTUAL_ENV").ok().filter(|v| !v.is_empty());
    let kernel = venv
        .as_deref()
        .and_then(|v| {
            python_specs
                .iter()
                .find(|k| k.path.to_string_lossy().contains(v))
        })
        .or_else(|| python_specs.first())?;
    let interpreter = kernel.spec.kernelspec.argv.first()?;
    let run = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new(interpreter)
            .args(args)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let version = quarto_publish::posit_connect::python::parse_python_version(&run(&[
        "-c",
        "import platform; print(platform.python_version())",
    ])?)?;
    let pip_version = run(&["-m", "pip", "--version"])
        .and_then(|o| quarto_publish::posit_connect::python::parse_pip_version(&o));
    Some(quarto_publish::renderer::PythonEnvironment {
        version,
        pip_version,
    })
}

/// The "front page" of a publish: `index.html` when present (a site,
/// or a document named `index`), else the first HTML file, else the
/// first file (Q1's document rule: first HTML, then first PDF, then
/// first output — PDF-first ordering lands with document publishing,
/// bd-9bx1od3e).
fn root_file_for(files: &[String]) -> String {
    if files.iter().any(|f| f == "index.html") {
        return "index.html".to_string();
    }
    files
        .iter()
        .find(|f| f.ends_with(".html") && !f.contains('/'))
        .or_else(|| files.first())
        .cloned()
        .unwrap_or_else(|| "index.html".to_string())
}

/// Make each path relative to `base` for the render-script file-list
/// contract (paths outside `base` pass through unchanged).
fn publish_relative_paths<'a>(
    paths: impl Iterator<Item = &'a PathBuf>,
    base: &std::path::Path,
) -> Vec<PathBuf> {
    paths
        .map(|p| {
            p.strip_prefix(base)
                .map_or_else(|_| p.clone(), |r| r.to_path_buf())
        })
        .collect()
}

/// Walk `output_dir` and append every regular file (relative,
/// forward-slash) to `files`.
fn collect_sidecar_files(output_dir: &std::path::Path, files: &mut Vec<String>) -> Result<()> {
    if !output_dir.exists() {
        return Ok(());
    }
    let mut stack = vec![output_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).context("reading output dir")? {
            let entry = entry?;
            let p = entry.path();
            let ft = entry.file_type()?;
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() {
                let rel = p
                    .strip_prefix(output_dir)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push(rel);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_slug_lowercases_and_dashes() {
        assert_eq!(simple_slug("Hello World"), "hello-world");
        assert_eq!(simple_slug("Title!! With  Spaces"), "title-with-spaces");
        assert_eq!(simple_slug("123 ABC"), "123-abc");
    }

    #[test]
    fn root_file_prefers_index_then_top_level_html_then_first() {
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(root_file_for(&v(&["a.html", "index.html"])), "index.html");
        assert_eq!(
            root_file_for(&v(&["report_files/x.html", "report.html"])),
            "report.html"
        );
        assert_eq!(root_file_for(&v(&["report.pdf"])), "report.pdf");
        assert_eq!(root_file_for(&[]), "index.html");
    }

    #[test]
    fn key_value_options_parse_yaml_scalars() {
        let m = parse_key_value_options(&[
            "wait=false".to_string(),
            "count=3".to_string(),
            "server=https://x.example/".to_string(),
            "list=[1,2]".to_string(),
        ])
        .unwrap();
        assert_eq!(m["wait"], serde_json::json!(false));
        assert_eq!(m["count"], serde_json::json!(3));
        assert_eq!(m["server"], serde_json::json!("https://x.example/"));
        // Non-scalars stay strings: -P is for scalar options.
        assert_eq!(m["list"], serde_json::json!("[1,2]"));
        assert!(parse_key_value_options(&["novalue".to_string()]).is_err());
        assert!(parse_key_value_options(&["=x".to_string()]).is_err());
    }

    #[test]
    fn publish_target_parses_gh_pages_and_external_providers() {
        #[derive(clap::Parser)]
        struct Root {
            #[command(subcommand)]
            target: Option<PublishTarget>,
        }
        let root =
            Root::try_parse_from(["publish", "gh-pages", "site", "--dry-run", "--json"]).unwrap();
        let inv = PublishInvocation::from_target(root.target.unwrap()).unwrap();
        assert_eq!(inv.provider, "gh-pages");
        assert_eq!(inv.common.path.as_deref(), Some("site"));
        assert!(inv.common.dry_run && inv.common.json);
        assert!(inv.provider_cli_options.is_empty());

        let root = Root::try_parse_from([
            "publish",
            "my-host",
            "doc.qmd",
            "-P",
            "wait=false",
            "--no-render",
        ])
        .unwrap();
        let inv = PublishInvocation::from_target(root.target.unwrap()).unwrap();
        assert_eq!(inv.provider, "my-host");
        assert_eq!(inv.common.path.as_deref(), Some("doc.qmd"));
        assert!(inv.common.no_render);
        assert_eq!(inv.provider_cli_options["wait"], serde_json::json!(false));

        let root = Root::try_parse_from([
            "publish",
            "connect",
            "--server",
            "c.example",
            "--token",
            "k",
            "--mode",
            "rendered",
        ])
        .unwrap();
        let inv = PublishInvocation::from_target(root.target.unwrap()).unwrap();
        assert_eq!(inv.provider, "posit-connect");
        assert_eq!(
            serde_json::Value::Object(inv.provider_cli_options),
            serde_json::json!({"mode": "rendered", "server": "c.example", "api-key": "k"})
        );

        // Built-in subcommands reject flags they don't define.
        assert!(Root::try_parse_from(["publish", "gh-pages", "-P", "x=1"]).is_err());
    }

    #[test]
    fn document_title_reads_front_matter_then_falls_back_to_stem() {
        let dir = tempfile::TempDir::new().unwrap();
        let titled = dir.path().join("report.qmd");
        std::fs::write(&titled, "---\ntitle: Quarterly Report\n---\n\nBody\n").unwrap();
        assert_eq!(document_title(&titled), "Quarterly Report");
        let untitled = dir.path().join("notes.qmd");
        std::fs::write(&untitled, "Body\n").unwrap();
        assert_eq!(document_title(&untitled), "notes");
    }

    #[test]
    fn simple_slug_handles_empty_and_punctuation() {
        assert_eq!(simple_slug(""), "untitled");
        assert_eq!(simple_slug("!!!"), "untitled");
        assert_eq!(simple_slug("---"), "untitled");
    }

    /// bd-o8pr Phase 4: declared resources (project YAML +
    /// document YAML + Lua filter) flow through the orchestrator
    /// into `PublishFiles.files` via the render manifest.
    ///
    /// Exercises the production `ProjectPublishRenderer::render`
    /// path against a tiny on-disk project.
    // Multi-threaded runtime needed because `UserFiltersStage`
    // calls `tokio::task::block_in_place` for the (non-Send) Lua
    // engine, which is only valid on multi-thread.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn declared_resources_appear_in_publish_files() {
        let temp = tempfile::TempDir::new().unwrap();
        let project_dir = temp
            .path()
            .canonicalize()
            .unwrap_or_else(|_| temp.path().to_path_buf());

        // Project-level + document-level + Lua-filter-declared.
        std::fs::write(
            project_dir.join("_quarto.yml"),
            "project:\n  type: website\n  resources:\n    - extras/notes.txt\n",
        )
        .unwrap();
        std::fs::create_dir_all(project_dir.join("extras")).unwrap();
        std::fs::write(project_dir.join("extras/notes.txt"), "ok\n").unwrap();
        std::fs::create_dir_all(project_dir.join("blob")).unwrap();
        std::fs::write(project_dir.join("blob/info.txt"), "post-blob\n").unwrap();
        std::fs::write(project_dir.join("from-filter.txt"), "filter contents\n").unwrap();
        std::fs::write(
            project_dir.join("addres.lua"),
            "local r=false\nfunction Para(p)\n  if not r then\n    quarto.doc.add_resource('from-filter.txt')\n    r=true\n  end\n  return p\nend\n",
        )
        .unwrap();
        std::fs::write(
            project_dir.join("doc.qmd"),
            "---\ntitle: Doc\nresources:\n  - blob/info.txt\nfilters:\n  - addres.lua\n---\n\nBody.\n",
        )
        .unwrap();

        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let renderer = ProjectPublishRenderer {
            project_dir: project_dir.clone(),
            kind: PublishKind::Site,
            runtime,
            profile_selection: None,
        };

        let files = renderer
            .render(&PublishRenderFlags::default())
            .await
            .expect("render");

        for expected in &["extras/notes.txt", "blob/info.txt", "from-filter.txt"] {
            assert!(
                files.files.iter().any(|f| f == expected),
                "publish file list should include '{}', got: {:?}",
                expected,
                files.files
            );
        }
        // The rendered HTML output is in there too.
        assert!(
            files.files.iter().any(|f| f == "doc.html"),
            "rendered doc.html should be in publish files, got: {:?}",
            files.files
        );
    }
}
