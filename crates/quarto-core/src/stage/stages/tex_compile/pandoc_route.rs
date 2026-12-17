/*
 * stage/stages/tex_compile/pandoc_route.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.9 of the TeX output epic: `latex-auto-mk: false`, the Pandoc-built route (D15).
 */

//! The Pandoc-built route: Pandoc runs the TeX engine itself and writes the final `.pdf`.
//!
//! Quarto 1 leaves the build to Pandoc when `latex-auto-mk` is `false`, and so does q2.
//! [`TexCompileStage`](super::TexCompileStage) never sees this route (no `TexJob` is created),
//! and `TexFixupStage` skips itself, because the fixups need a `.tex` file that Pandoc compiles
//! in its own temporary directory. What this module adds to the `PandocWriteStage` run is
//! everything the route needs around the child:
//!
//! - [`resolve`] finds the engine through the `tinytex` crate and words a missing engine as
//!   q2's own `tex` error, so the user never sees Pandoc's generic "not found, please select a
//!   different --pdf-engine";
//! - [`apply`] adds `--pdf-engine=<absolute path>` (and one `--pdf-engine-opt` per option) to
//!   the request's argv and the distribution's `bin` directory to its `PATH`;
//! - [`ignored_keys_notice`] names the settings that only q2's own compile loop reads.
//!
//! Pandoc's loop is at most four engine runs with `-halt-on-error`, and no bibliography, index
//! or package-installation step (`PDF.hs`, `runTeXProgram`), so a missing package ends in
//! Pandoc's own error (`Q-20-3`) with its stderr, and q2 adds no hint to it.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::ConfigValue;
use tinytex::detect::{HostEnv, HostOs};
use tinytex::{CompileError, Config, Engine};

use super::config_map::string_list;
use super::diagnostics::{FailureContext, diagnostic};

/// The keys that only route Ours reads: Pandoc runs no bibliography, index or `tlmgr` step,
/// compiles in its own temporary directory, and takes the engine from `--pdf-engine`.
///
/// `latex-output-dir` is in the list: Quarto 1 passes it to `latexmk` only (`pdf.ts`), and the
/// Pandoc-built recipe has no such option. `keep-tex` is in the list because no `.tex` is
/// written beside the source on this route (Pandoc keeps it in a temporary directory).
pub(super) const IGNORED_KEYS: &[&str] = &[
    "latex-min-runs",
    "latex-max-runs",
    "latex-clean",
    "latex-makeindex",
    "latex-makeindex-opts",
    "latex-input-paths",
    "latex-output-dir",
    "keep-tex",
    "latex-auto-install",
    "latex-tlmgr-opts",
    "latex-tinytex",
];

/// The settings the document sets explicitly (not a generated default) that this route ignores,
/// in [`IGNORED_KEYS`] order.
pub(super) fn ignored_keys(meta: &ConfigValue) -> Vec<&'static str> {
    IGNORED_KEYS
        .iter()
        .copied()
        .filter(|key| {
            meta.get(key).is_some_and(|v| {
                !matches!(v.source_info, quarto_source_map::SourceInfo::Generated(_))
            })
        })
        .collect()
}

/// A quiet notice (info, not a warning) naming the ignored settings, or `None` when the
/// document sets none.
pub fn ignored_keys_notice(meta: &ConfigValue) -> Option<DiagnosticMessage> {
    let keys = ignored_keys(meta);
    if keys.is_empty() {
        return None;
    }
    let list = keys
        .iter()
        .map(|k| format!("`{k}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(
        DiagnosticMessageBuilder::info("Settings ignored with `latex-auto-mk: false`")
            .problem(format!(
                "Pandoc builds the PDF, so these settings are ignored: {list}."
            ))
            .add_hint("Remove `latex-auto-mk: false` to build with Quarto's own LaTeX loop.")
            .build(),
    )
}

/// An engine found for Pandoc to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundEngine {
    /// The absolute path of the engine's executable.
    pub program: PathBuf,
    /// The `PATH` for the Pandoc child: the engine's directory in front of the inherited
    /// `PATH`, so the tools the engine itself starts (`kpsewhich`, `luatex` helpers) resolve.
    pub path_env: OsString,
}

/// The executable named `name` in `dir`, with the extensions Windows adds.
fn find_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".bat", ".cmd"]
    } else {
        &[""]
    };
    exts.iter()
        .map(|e| dir.join(format!("{name}{e}")))
        .find(|p| p.is_file())
}

/// Find `engine` the way the compile does: in the distribution the crate locates under
/// `config`, else on the process `PATH`. `Err` is the `tinytex` error the diagnostic words:
/// [`CompileError::EngineNotFound`] when a distribution is found without the engine,
/// [`CompileError::NoTexInstallation`] when nothing TeX-like is found at all.
pub fn resolve(engine: Engine, config: &Config) -> Result<FoundEngine, CompileError> {
    let host = HostEnv::current();
    let path = std::env::var_os("PATH");
    let extra: &[PathBuf] = if host.os == HostOs::MacOs {
        &[PathBuf::from("/Library/TeX/texbin")]
    } else {
        &[]
    };
    resolve_with(engine, config, &host, path.as_deref(), extra)
}

/// [`resolve`] over injected host facts, `PATH` and extra directories (the crate's
/// `detect::find_with`), so a test can describe a machine.
pub fn resolve_with(
    engine: Engine,
    config: &Config,
    host: &HostEnv,
    path_var: Option<&OsStr>,
    extra: &[PathBuf],
) -> Result<FoundEngine, CompileError> {
    let name = engine.program();
    let inherited = path_var.map(OsString::from).unwrap_or_default();
    if let Some(dist) = tinytex::detect::find_with(config, host, path_var, extra)? {
        let Some(program) = find_in_dir(&dist.bin_dir, name) else {
            return Err(CompileError::EngineNotFound {
                tool: name.to_string(),
                kind: tinytex::ToolKind::Engine,
            });
        };
        let mut dirs = vec![dist.bin_dir.clone()];
        dirs.extend(std::env::split_paths(&inherited));
        return Ok(FoundEngine {
            program,
            path_env: std::env::join_paths(dirs).unwrap_or(inherited),
        });
    }
    // No distribution: a bare engine on `PATH` still works (a system install without `tlmgr`).
    for dir in std::env::split_paths(&inherited) {
        if let Some(program) = find_in_dir(&dir, name) {
            return Ok(FoundEngine {
                program,
                path_env: inherited,
            });
        }
    }
    Err(CompileError::NoTexInstallation)
}

/// The diagnostic for a failed [`resolve`], with q2's `tex` code and wording. `tectonic` is
/// whether the engine is `tectonic`, which needs no distribution (plan 6.10). No package is
/// involved before Pandoc runs, so the package manager does not matter here.
pub fn resolve_failure(
    err: &CompileError,
    tex_path: &Path,
    project_dir: &Path,
    tectonic: bool,
) -> DiagnosticMessage {
    diagnostic(
        &FailureContext {
            tex_path,
            project_dir,
            auto_install: false,
            shared: false,
            package_manager: true,
            tectonic,
            tex_root: None,
            stop: None,
        },
        err,
    )
}

/// Rewrite Pandoc's argv for this route: `--pdf-engine=<program>` and one
/// `--pdf-engine-opt=<opt>` per option, placed before `-o`, the slot of the output flags.
///
/// Returns `false` (and changes nothing) when the argv has no `-o`.
pub fn apply_to_argv(argv: &mut Vec<String>, program: &Path, engine_opts: &[String]) -> bool {
    let Some(at) = argv.iter().position(|a| a == "-o") else {
        return false;
    };
    let mut flags = vec![format!("--pdf-engine={}", program.display())];
    flags.extend(engine_opts.iter().map(|o| format!("--pdf-engine-opt={o}")));
    argv.splice(at..at, flags);
    true
}

/// The engine options of the document: `pdf-engine-opts`, then `pdf-engine-opt` (the order of
/// the Ours route, `config_map::build`).
pub fn engine_opts(meta: &ConfigValue) -> Vec<String> {
    let mut opts = string_list(meta, "pdf-engine-opts");
    opts.extend(string_list(meta, "pdf-engine-opt"));
    opts
}

/// Everything the route changes in a prepared request, before the child runs.
///
/// Checks that the early and merged engine settings agree (`tex` code 3, as route Ours does),
/// finds the engine through the crate (a missing one is q2's own `tex` error, code 4 or 5),
/// adds `--pdf-engine` and the engine options to the argv and the engine's directory to the
/// child's `PATH`, recomputes the job id (the environment is part of it), and reports the
/// ignored-keys notice.
pub(crate) fn prepare_request(
    stage: &str,
    request: &mut crate::pandoc_request::PandocRequest,
    meta: &ConfigValue,
    ctx: &mut crate::stage::StageContext,
) -> Result<(), crate::stage::PipelineError> {
    use crate::pandoc_target::PandocTarget;
    use crate::stage::PipelineError;
    use crate::tex_dispatch::{check_engine_agreement, explicit_merged_engine};

    let fail = |d: DiagnosticMessage| PipelineError::stage_error_with_diagnostics(stage, vec![d]);
    let (early_engine, early) = match ctx.format.pandoc_target {
        Some(PandocTarget::Tex(tex)) => (tex.early_engine, tex.early_settings()),
        _ => (None, Default::default()),
    };
    let merged_engine = explicit_merged_engine(meta);
    let merged_auto_mk = meta
        .get("latex-auto-mk")
        .filter(|v| !matches!(v.source_info, quarto_source_map::SourceInfo::Generated(_)))
        .and_then(|v| v.as_bool());
    check_engine_agreement(&early, merged_engine.as_deref(), merged_auto_mk).map_err(fail)?;

    let name = super::engine_name(early_engine, merged_engine);
    let Some(engine) = super::engine_for(&name) else {
        return Err(PipelineError::stage_error(
            stage,
            format!("`pdf-engine: {name}` cannot build a PDF with the LaTeX route"),
        ));
    };
    let tex_path = ctx.output_path().with_extension("tex");
    let found = resolve(engine, &Config::from_env()).map_err(|e| {
        fail(resolve_failure(
            &e,
            &tex_path,
            &ctx.project.dir,
            engine == Engine::Tectonic,
        ))
    })?;
    if !apply_to_argv(
        &mut request.argv,
        &found.program,
        &ctx.tex_policy.cap_engine_args(engine_opts(meta)),
    ) {
        return Err(PipelineError::stage_error(
            stage,
            "the Pandoc request has no output flag to place `--pdf-engine` before",
        ));
    }
    request.env.insert(
        "PATH".to_string(),
        found.path_env.to_string_lossy().into_owned(),
    );
    request.job_id = request.compute_job_id();
    if let Some(notice) = ignored_keys_notice(meta) {
        ctx.add_diagnostic(notice);
    }
    Ok(())
}

/// The error for a render cancelled while it waited for another TeX build (code 10, the same as
/// a kill).
pub(crate) fn cancelled_waiting(
    stage: &str,
    ctx: &crate::stage::StageContext,
) -> crate::stage::PipelineError {
    let tex_path = ctx.output_path().with_extension("tex");
    super::diagnostics::compile_failure(
        stage,
        &FailureContext {
            tex_path: &tex_path,
            project_dir: &ctx.project.dir,
            auto_install: false,
            shared: false,
            package_manager: true,
            tectonic: false,
            tex_root: None,
            stop: Some(super::StopReason::Cancelled),
        },
        &CompileError::Cancelled,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::ConfigValue;

    fn meta(yaml: &str) -> ConfigValue {
        let parsed = quarto_yaml::parse(yaml).unwrap();
        let mut d = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
        pampa::pandoc::yaml_to_config_value(
            parsed,
            quarto_config::InterpretationContext::DocumentMetadata,
            &mut d,
        )
    }

    #[test]
    fn the_notice_names_each_ignored_key_the_document_sets() {
        let m = meta(
            "latex-min-runs: 2\nlatex-clean: false\nkeep-tex: true\nlatex-output-dir: out\ntitle: T\n",
        );
        assert_eq!(
            ignored_keys(&m),
            [
                "latex-min-runs",
                "latex-clean",
                "latex-output-dir",
                "keep-tex"
            ]
        );
        let notice = ignored_keys_notice(&m).expect("a notice");
        let text = format!("{notice:?}");
        for key in [
            "latex-min-runs",
            "latex-clean",
            "latex-output-dir",
            "keep-tex",
        ] {
            assert!(text.contains(key), "{key}: {text}");
        }
        assert!(notice.code.is_none(), "an uncoded notice");
    }

    #[test]
    fn no_ignored_key_means_no_notice() {
        let m = meta("title: T\nlatex-auto-mk: false\npdf-engine-opts: [-shell-escape]\n");
        assert!(ignored_keys(&m).is_empty());
        assert!(ignored_keys_notice(&m).is_none());
    }

    #[test]
    fn the_engine_flags_go_before_the_output_flag() {
        let mut argv: Vec<String> = ["pandoc", "-f", "json", "-o", "/x/doc.pdf", "in.json"]
            .map(String::from)
            .to_vec();
        assert!(apply_to_argv(
            &mut argv,
            Path::new("/tex/bin/xelatex"),
            &["-shell-escape".to_string()],
        ));
        assert_eq!(
            argv,
            [
                "pandoc",
                "-f",
                "json",
                "--pdf-engine=/tex/bin/xelatex",
                "--pdf-engine-opt=-shell-escape",
                "-o",
                "/x/doc.pdf",
                "in.json"
            ]
        );
        let mut none = vec!["pandoc".to_string()];
        assert!(!apply_to_argv(&mut none, Path::new("x"), &[]));
        assert_eq!(none, ["pandoc"]);
    }

    #[test]
    fn engine_options_follow_the_ours_route_order() {
        let m = meta("pdf-engine-opts: [-a, -b]\npdf-engine-opt: -c\n");
        assert_eq!(engine_opts(&m), ["-a", "-b", "-c"]);
    }

    /// The crate treats a `tlmgr` as present only when it is executable (Unix permission bits).
    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(not(unix))]
    fn make_executable(_path: &Path) {}

    fn fake_engine(dir: &Path, name: &str) -> PathBuf {
        let file = dir.join(if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        });
        std::fs::write(&file, b"").unwrap();
        make_executable(&file);
        file
    }

    /// With no distribution the engine is found on `PATH`, and the child's `PATH` is unchanged.
    #[test]
    fn a_bare_engine_on_path_is_found() {
        let tmp = tempfile::TempDir::new().unwrap();
        let bin = tmp.path().canonicalize().unwrap();
        let program = fake_engine(&bin, "xelatex");
        let config = Config::default();
        let path = std::env::join_paths([&bin]).unwrap();
        let found = resolve_with(Engine::XeLatex, &config, &bare_host(), Some(&path), &[])
            .expect("found on PATH");
        assert_eq!(found.program, program);
        assert_eq!(found.path_env, path);
    }

    #[test]
    fn nothing_anywhere_is_no_tex_installation() {
        let tmp = tempfile::TempDir::new().unwrap();
        let empty = std::env::join_paths([tmp.path()]).unwrap();
        let config = Config::default();
        let err =
            resolve_with(Engine::XeLatex, &config, &bare_host(), Some(&empty), &[]).unwrap_err();
        assert!(matches!(err, CompileError::NoTexInstallation), "{err:?}");
        let d = resolve_failure(&err, Path::new("doc.tex"), Path::new("."), false);
        assert_eq!(d.code.as_deref(), Some("Q-28-5"));
    }

    /// Tectonic needs no distribution: with none found, the failure is the engine's own code 4
    /// (plan 6.10), not "install TinyTeX".
    #[test]
    fn nothing_anywhere_for_tectonic_is_code_4() {
        let tmp = tempfile::TempDir::new().unwrap();
        let empty = std::env::join_paths([tmp.path()]).unwrap();
        let err = resolve_with(
            Engine::Tectonic,
            &Config::default(),
            &bare_host(),
            Some(&empty),
            &[],
        )
        .unwrap_err();
        let d = resolve_failure(&err, Path::new("doc.tex"), Path::new("."), true);
        assert_eq!(d.code.as_deref(), Some("Q-28-4"));
    }

    /// A distribution that lacks the engine is code 4, not a silent fall back to `PATH`.
    #[test]
    fn a_distribution_without_the_engine_is_code_4() {
        let tmp = tempfile::TempDir::new().unwrap();
        let bin = tmp.path().canonicalize().unwrap();
        let tlmgr = fake_engine(&bin, "tlmgr");
        let mut config = Config::default();
        config.tlmgr_path = Some(tlmgr);
        let err = resolve_with(Engine::XeLatex, &config, &bare_host(), None, &[]).unwrap_err();
        assert!(
            matches!(&err, CompileError::EngineNotFound { tool, .. } if tool == "xelatex"),
            "{err:?}"
        );
        let d = resolve_failure(&err, Path::new("doc.tex"), Path::new("."), false);
        assert_eq!(d.code.as_deref(), Some("Q-28-4"));
    }

    /// An invalid `TINYTEX_DIR` is an error naming the setting and the path, not the engine on
    /// `PATH` (robustness plan, Phase 4's q2 half). `tex_engine_available` reads it as `false`.
    #[test]
    fn an_invalid_install_dir_is_an_error_not_the_engine_on_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        let bin = tmp.path().canonicalize().unwrap();
        fake_engine(&bin, "pdflatex");
        let missing = bin.join("no-such-tinytex");
        let mut config = Config::default();
        config.install_dir = Some(missing.clone());
        let path = std::env::join_paths([&bin]).unwrap();
        let err =
            resolve_with(Engine::PdfLatex, &config, &bare_host(), Some(&path), &[]).unwrap_err();
        assert!(
            matches!(
                &err,
                CompileError::Detect(tinytex::detect::DetectError::InvalidSetting { .. })
            ),
            "{err:?}"
        );
        let d = resolve_failure(&err, Path::new("doc.tex"), Path::new("."), false);
        let text = d
            .problem
            .as_ref()
            .map(|p| p.as_str().to_string())
            .unwrap_or_default();
        assert!(text.contains("TINYTEX_DIR"), "{text}");
        assert!(text.contains(&missing.display().to_string()), "{text}");
    }

    /// The distribution's directory goes in front of the inherited `PATH`.
    #[test]
    fn the_distribution_directory_leads_the_child_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        let bin = tmp.path().canonicalize().unwrap();
        let tlmgr = fake_engine(&bin, "tlmgr");
        let program = fake_engine(&bin, "lualatex");
        let mut config = Config::default();
        config.tlmgr_path = Some(tlmgr);
        let inherited = std::env::join_paths(["/somewhere/else"]).unwrap();
        let found = resolve_with(
            Engine::LuaLatex,
            &config,
            &bare_host(),
            Some(&inherited),
            &[],
        )
        .unwrap();
        assert_eq!(found.program, program);
        let dirs: Vec<PathBuf> = std::env::split_paths(&found.path_env).collect();
        assert_eq!(dirs, [bin, PathBuf::from("/somewhere/else")]);
    }

    /// A host with no home directory, so no default TinyTeX directory exists to find.
    fn bare_host() -> HostEnv {
        HostEnv {
            os: HostOs::Linux,
            home: None,
            appdata: None,
            program_data: None,
        }
    }
}
