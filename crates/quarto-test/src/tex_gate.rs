/*
 * quarto-test/src/tex_gate.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The gate for tests that need a real TeX installation (plan 6.1).
 */

//! The TeX gate: one rule for every test that needs a real TeX engine,
//! `rsvg-convert` or `tectonic`.
//!
//! The repository's convention for tools that tests need is to fail loudly
//! rather than skip (a soft skip once let a red build go unnoticed, GH #250).
//! TeX is heavy to install and a contributor working elsewhere should not
//! need it, so this gate has one deliberate difference: a missing tool
//! **skips with a visible reason**, unless `QUARTO_REQUIRE_TEX=1`, where it
//! **panics**. CI always sets the variable. `cargo xtask verify` sets it when
//! it finds a complete toolset.
//!
//! The gate has no dependency on the fixture runner: the fixture tier (plan
//! 6.3a) and the smoke tier (plan 6.12) put the same function in front of
//! their documents.
//!
//! ## Probe order for the TeX engine (plan 6.5a)
//!
//! The gate asks the `tinytex` crate's `find`, the function `TexCompileStage` calls, so a
//! document the gate lets run is a document the compile can build:
//!
//! 1. A TinyTeX under `TINYTEX_DIR`, else in its platform-standard directory
//!    (`~/Library/TinyTeX`, `~/.TinyTeX`, `%APPDATA%/TinyTeX`), recognized by its `tlmgr`.
//! 2. Otherwise a distribution whose `tlmgr` is on `PATH` (and, on macOS,
//!    `/Library/TeX/texbin`).
//! 3. With neither, the compile runs the tools from `PATH`, so a `pdflatex` on `PATH` counts.
//!
//! When a distribution is found the engine must be in its `bin` directory: the compile looks
//! nowhere else. On the development machine TinyTeX is installed under
//! `~/Library/TinyTeX/bin/universal-darwin` and is not on `PATH`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A tool a TeX-dependent test needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// A TeX engine (`pdflatex`; the TinyTeX tree carries the rest).
    TexEngine,
    /// `rsvg-convert`, called by the vendored `quarto-post/pdf-images.lua`.
    RsvgConvert,
    /// `tectonic`, the self-contained engine (plan 6.10).
    Tectonic,
    /// `context`, the ConTeXt launcher (plan 6.2). Installed into the same
    /// TinyTeX tree as the engines, so it is probed there too.
    Context,
    /// `verapdf`, the PDF/UA validator (plan 5.1). Looked up on `PATH` only.
    Verapdf,
}

impl Tool {
    fn binary(self) -> &'static str {
        match self {
            Tool::TexEngine => "pdflatex",
            Tool::RsvgConvert => "rsvg-convert",
            Tool::Tectonic => "tectonic",
            Tool::Context => "context",
            Tool::Verapdf => "verapdf",
        }
    }

    /// Whether the tool ships in a TinyTeX tree (so is probed there).
    fn in_tinytex(self) -> bool {
        matches!(self, Tool::TexEngine | Tool::Context)
    }
}

/// What the gate decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TexGate {
    /// Every requested tool was found. `engine_dir` is the directory holding
    /// the TeX binaries when the engine is not on `PATH` (the caller adds it
    /// to the child's `PATH`); `None` when `PATH` already has it or the tool
    /// list has no engine.
    Run {
        /// Directory with the TeX binaries, when not already on `PATH`.
        engine_dir: Option<PathBuf>,
        /// Non-fatal findings, for example a `biber` that does not run.
        warnings: Vec<String>,
    },
    /// A tool is missing and `QUARTO_REQUIRE_TEX` is not set.
    Skip {
        /// Which tools are missing and where each was looked for.
        reason: String,
    },
}

/// The environment the probe reads, injectable so tests never touch the real
/// `PATH` or home directory.
#[derive(Debug, Clone, Default)]
pub struct ProbeEnv {
    /// The directories of `PATH`.
    pub path_dirs: Vec<PathBuf>,
    /// `TINYTEX_DIR`.
    pub tinytex_dir: Option<PathBuf>,
    /// The home directory.
    pub home: Option<PathBuf>,
    /// `%APPDATA%`.
    pub appdata: Option<PathBuf>,
    /// Extra directories the crate's `find` reads after `PATH` (macOS `/Library/TeX/texbin`).
    pub extra_dirs: Vec<PathBuf>,
}

impl ProbeEnv {
    /// The real process environment.
    pub fn from_process() -> Self {
        ProbeEnv {
            path_dirs: std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect())
                .unwrap_or_default(),
            tinytex_dir: std::env::var_os("TINYTEX_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            home: std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from),
            appdata: std::env::var_os("APPDATA").map(PathBuf::from),
            extra_dirs: if cfg!(target_os = "macos") {
                vec![PathBuf::from("/Library/TeX/texbin")]
            } else {
                Vec::new()
            },
        }
    }

    /// The distribution the compile's `find` picks in this environment, or the error the
    /// compile reports (a `TINYTEX_DIR` that names no TinyTeX).
    pub fn distribution(
        &self,
    ) -> Result<Option<tinytex::Distribution>, tinytex::detect::DetectError> {
        // `Config` is `#[non_exhaustive]`: set the field on a default.
        let mut cfg = tinytex::Config::default();
        cfg.install_dir = self.tinytex_dir.clone();
        let host = tinytex::detect::HostEnv {
            os: if cfg!(windows) {
                tinytex::detect::HostOs::Windows
            } else if cfg!(target_os = "macos") {
                tinytex::detect::HostOs::MacOs
            } else {
                tinytex::detect::HostOs::Linux
            },
            home: self.home.clone(),
            appdata: self
                .appdata
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            program_data: None,
        };
        let path = std::env::join_paths(&self.path_dirs).ok();
        tinytex::detect::find_with(&cfg, &host, path.as_deref(), &self.extra_dirs)
    }
}

/// Where a tool was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// On `PATH`.
    OnPath,
    /// In this directory, which is not on `PATH`.
    InDir(PathBuf),
}

fn exe_name(binary: &str) -> OsString {
    OsString::from(format!("{binary}{}", std::env::consts::EXE_SUFFIX))
}

fn has_binary(dir: &Path, binary: &str) -> bool {
    dir.join(exe_name(binary)).is_file()
}

/// The candidate TinyTeX roots, in probe order, with a label for messages.
fn tinytex_roots(env: &ProbeEnv) -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    if let Some(d) = &env.tinytex_dir {
        roots.push(("TINYTEX_DIR".to_string(), d.clone()));
    }
    if let Some(home) = &env.home {
        roots.push(("~/Library/TinyTeX".into(), home.join("Library/TinyTeX")));
        roots.push(("~/.TinyTeX".into(), home.join(".TinyTeX")));
    }
    if let Some(appdata) = &env.appdata {
        roots.push(("%APPDATA%/TinyTeX".into(), appdata.join("TinyTeX")));
    }
    roots
}

/// Look for `tool` through the probe order. Tools other than the TeX engine
/// are looked for on `PATH` only.
///
/// # Panics
///
/// When `TINYTEX_DIR` names no TinyTeX, whatever `QUARTO_REQUIRE_TEX` says: the compile
/// reports that as an error, and a run that skipped or fell through to the TeX on `PATH` could
/// compile against the real tree when a sandbox copy was meant.
pub fn probe_tool(tool: Tool, env: &ProbeEnv) -> Option<Found> {
    let binary = tool.binary();
    // A tool of the TeX tree comes from the distribution the compile would find; the compile
    // looks nowhere else once it has one.
    if tool.in_tinytex()
        && let Some(dist) = env
            .distribution()
            .unwrap_or_else(|e| panic!("TeX gate: {e}"))
    {
        let dir = dist.bin_dir;
        return has_binary(&dir, binary).then(|| {
            if env.path_dirs.contains(&dir) {
                Found::OnPath
            } else {
                Found::InDir(dir)
            }
        });
    }
    // No distribution (or a tool outside the tree): the tools from `PATH`.
    env.path_dirs
        .iter()
        .any(|d| has_binary(d, binary))
        .then_some(Found::OnPath)
}

/// Where `tool` was looked for, for a skip message.
fn searched(tool: Tool, env: &ProbeEnv) -> String {
    let mut places = vec!["PATH".to_string()];
    if tool.in_tinytex() {
        for (label, root) in tinytex_roots(env) {
            places.push(format!("{label} ({})", root.display()));
        }
    }
    format!("{} (looked in {})", tool.binary(), places.join(", "))
}

/// The pure decision: probe every tool and report the missing ones.
///
/// Returns the engine directory when the engine was found off `PATH`, or the
/// list of missing tools with where each was looked for.
pub fn evaluate(tools: &[Tool], env: &ProbeEnv) -> Result<Option<PathBuf>, Vec<String>> {
    let mut engine_dir = None;
    let mut missing = Vec::new();
    for &tool in tools {
        match probe_tool(tool, env) {
            Some(Found::InDir(d)) if tool.in_tinytex() => engine_dir = Some(d),
            Some(_) => {}
            None => missing.push(searched(tool, env)),
        }
    }
    if missing.is_empty() {
        Ok(engine_dir)
    } else {
        Err(missing)
    }
}

/// The value of `QUARTO_REQUIRE_TEX` meaning "required".
pub fn require_tex_from_env() -> bool {
    std::env::var("QUARTO_REQUIRE_TEX").is_ok_and(|v| v == "1")
}

/// The non-panicking gate over an explicit environment and `require` flag.
pub fn status_in(tools: &[Tool], env: &ProbeEnv, require: bool) -> TexGate {
    match evaluate(tools, env) {
        Ok(engine_dir) => {
            let mut warnings = Vec::new();
            if tools.contains(&Tool::TexEngine)
                && let Some(w) = biber_warning(engine_dir.as_deref())
            {
                warnings.push(w);
            }
            TexGate::Run {
                engine_dir,
                warnings,
            }
        }
        Err(missing) => {
            let reason = format!(
                "TeX tooling missing: {}{}",
                missing.join("; "),
                if require {
                    ""
                } else {
                    ". Set QUARTO_REQUIRE_TEX=1 to fail instead of skipping"
                }
            );
            TexGate::Skip { reason }
        }
    }
}

/// The non-panicking status form: returns the reason a run would skip.
pub fn tex_gate_status(tools: &[Tool]) -> TexGate {
    status_in(tools, &ProbeEnv::from_process(), require_tex_from_env())
}

/// The gate. Returns [`TexGate::Run`] when every listed tool is found and
/// [`TexGate::Skip`] (after printing the reason to stderr) when one is
/// missing. Panics instead of skipping when `QUARTO_REQUIRE_TEX=1`.
pub fn tex_gate(tools: &[Tool]) -> TexGate {
    gate_in(tools, &ProbeEnv::from_process(), require_tex_from_env())
}

/// [`tex_gate`] over an explicit environment and `require` flag.
pub fn gate_in(tools: &[Tool], env: &ProbeEnv, require: bool) -> TexGate {
    let status = status_in(tools, env, require);
    match &status {
        TexGate::Skip { reason } if require => {
            panic!("QUARTO_REQUIRE_TEX=1 but {reason}");
        }
        TexGate::Skip { reason } => eprintln!("SKIPPED (TeX gate): {reason}"),
        TexGate::Run { warnings, .. } => {
            for w in warnings {
                eprintln!("warning (TeX gate): {w}");
            }
        }
    }
    status
}

/// `biber --version` must run: a TinyTeX tree can look complete and still
/// break every biblatex fixture (the install on the development machine
/// prints `usage: lipo`). Returns a warning when it does not.
fn biber_warning(engine_dir: Option<&Path>) -> Option<String> {
    let mut cmd = match engine_dir {
        Some(d) if has_binary(d, "biber") => Command::new(d.join(exe_name("biber"))),
        _ => Command::new("biber"),
    };
    match cmd.arg("--version").output() {
        Ok(o) if o.status.success() => None,
        Ok(o) => Some(format!(
            "`biber --version` failed ({}); biblatex fixtures cannot run",
            String::from_utf8_lossy(if o.stderr.is_empty() {
                &o.stdout
            } else {
                &o.stderr
            })
            .lines()
            .next()
            .unwrap_or("no output")
        )),
        // No biber at all is not this warning's business.
        Err(_) => None,
    }
}

/// The child's `PATH` with `dir` in front, when the gate found the tools off
/// `PATH`.
fn path_with(dir: Option<&Path>) -> std::io::Result<Option<OsString>> {
    let Some(d) = dir else { return Ok(None) };
    let mut paths = vec![d.to_path_buf()];
    if let Some(p) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&p));
    }
    std::env::join_paths(paths)
        .map(Some)
        .map_err(std::io::Error::other)
}

/// Compile `source` (a complete LaTeX document) in `dir` with `pdflatex`,
/// returning the PDF path. The caller has passed the gate; `engine_dir` is
/// the value the gate returned.
pub fn compile_pdf(
    dir: &Path,
    source: &str,
    engine_dir: Option<&Path>,
) -> std::io::Result<PathBuf> {
    std::fs::write(dir.join("doc.tex"), source)?;
    let mut cmd = Command::new("pdflatex");
    cmd.current_dir(dir)
        .args(["-interaction=nonstopmode", "-halt-on-error", "doc.tex"]);
    if let Some(path) = path_with(engine_dir)? {
        cmd.env("PATH", path);
    }
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!(
            "pdflatex failed:\n{}",
            String::from_utf8_lossy(&out.stdout)
        )));
    }
    Ok(dir.join("doc.pdf"))
}

/// Compile `source` (a ConTeXt document) in `dir` the way Quarto 1 does:
/// `context doc.tex --purgeall --batchmode`, run from the document's
/// directory (`output-tex.ts:198-228` at v1.11.6). Plan 7.3 runs this recipe.
/// Returns the PDF path. The caller has passed the gate.
pub fn compile_context(
    dir: &Path,
    source: &str,
    engine_dir: Option<&Path>,
) -> std::io::Result<PathBuf> {
    std::fs::write(dir.join("doc.tex"), source)?;
    let mut cmd = Command::new("context");
    cmd.current_dir(dir)
        .args(["doc.tex", "--purgeall", "--batchmode"]);
    if let Some(path) = path_with(engine_dir)? {
        cmd.env("PATH", path);
    }
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!(
            "context failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(dir.join("doc.pdf"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn touch(dir: &Path, binary: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(exe_name(binary)), "").unwrap();
    }

    /// A TinyTeX `bin` directory as the crate recognizes it: an executable `tlmgr` beside the
    /// binary under test.
    fn touch_tinytex_bin(dir: &Path, binary: &str) {
        touch(dir, binary);
        // The crate looks for `tlmgr.bat` on Windows and an executable `tlmgr` elsewhere.
        if cfg!(windows) {
            fs::write(dir.join("tlmgr.bat"), "").unwrap();
        } else {
            touch(dir, "tlmgr");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tlmgr = dir.join(exe_name("tlmgr"));
            fs::set_permissions(tlmgr, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn empty_env() -> ProbeEnv {
        ProbeEnv::default()
    }

    #[test]
    fn absent_and_not_required_skips_with_reason() {
        let gate = gate_in(&[Tool::TexEngine], &empty_env(), false);
        match gate {
            TexGate::Skip { reason } => {
                assert!(reason.contains("pdflatex"), "{reason}");
                assert!(reason.contains("PATH"), "{reason}");
                assert!(reason.contains("QUARTO_REQUIRE_TEX"), "{reason}");
            }
            other => panic!("expected skip, got {other:?}"),
        }
    }

    #[test]
    #[should_panic(expected = "QUARTO_REQUIRE_TEX=1")]
    fn absent_and_required_panics() {
        gate_in(&[Tool::TexEngine], &empty_env(), true);
    }

    #[test]
    fn status_form_never_panics_even_when_required() {
        let status = status_in(&[Tool::TexEngine], &empty_env(), true);
        assert!(matches!(status, TexGate::Skip { .. }));
    }

    #[test]
    fn engine_on_path_counts() {
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "pdflatex");
        let env = ProbeEnv {
            path_dirs: vec![tmp.path().to_path_buf()],
            ..empty_env()
        };
        assert_eq!(probe_tool(Tool::TexEngine, &env), Some(Found::OnPath));
        assert_eq!(evaluate(&[Tool::TexEngine], &env), Ok(None));
    }

    #[test]
    fn tinytex_dir_is_found_by_its_tlmgr() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("tt/bin/x86_64-linux");
        touch_tinytex_bin(&bin, "pdflatex");
        let env = ProbeEnv {
            tinytex_dir: Some(tmp.path().join("tt")),
            ..empty_env()
        };
        assert_eq!(
            probe_tool(Tool::TexEngine, &env),
            Some(Found::InDir(bin.clone()))
        );
        assert_eq!(evaluate(&[Tool::TexEngine], &env), Ok(Some(bin)));
    }

    #[test]
    fn the_platform_standard_directory_is_found() {
        // The crate knows the running host's default install directory only.
        let tmp = tempfile::tempdir().unwrap();
        let (rel, env): (&str, ProbeEnv) = if cfg!(windows) {
            (
                "TinyTeX",
                ProbeEnv {
                    appdata: Some(tmp.path().to_path_buf()),
                    ..empty_env()
                },
            )
        } else {
            (
                if cfg!(target_os = "macos") {
                    "Library/TinyTeX"
                } else {
                    ".TinyTeX"
                },
                ProbeEnv {
                    home: Some(tmp.path().to_path_buf()),
                    ..empty_env()
                },
            )
        };
        let bin = tmp.path().join(rel).join("bin/universal-darwin");
        touch_tinytex_bin(&bin, "pdflatex");
        assert_eq!(probe_tool(Tool::TexEngine, &env), Some(Found::InDir(bin)));
    }

    /// The crate prefers TinyTeX over `PATH` (`Prefer::TinyTeX`), so the gate does too: the
    /// compile would use the TinyTeX engine, whatever `PATH` holds.
    #[test]
    fn tinytex_dir_wins_over_a_bare_engine_on_path() {
        let tmp = tempfile::tempdir().unwrap();
        let on_path = tmp.path().join("p");
        touch(&on_path, "pdflatex");
        let bin = tmp.path().join("tt/bin/a");
        touch_tinytex_bin(&bin, "pdflatex");
        let env = ProbeEnv {
            path_dirs: vec![on_path],
            tinytex_dir: Some(tmp.path().join("tt")),
            ..empty_env()
        };
        assert_eq!(probe_tool(Tool::TexEngine, &env), Some(Found::InDir(bin)));
    }

    /// Plan 6.5a: a distribution without the engine is a missing engine, because the compile
    /// looks nowhere else once it has found a distribution, even if `PATH` has one.
    #[test]
    fn a_distribution_without_the_engine_is_not_rescued_by_path() {
        let tmp = tempfile::tempdir().unwrap();
        let on_path = tmp.path().join("p");
        touch(&on_path, "pdflatex");
        let bin = tmp.path().join("tt/bin/a");
        touch_tinytex_bin(&bin, "xelatex");
        let env = ProbeEnv {
            path_dirs: vec![on_path],
            tinytex_dir: Some(tmp.path().join("tt")),
            ..empty_env()
        };
        assert_eq!(probe_tool(Tool::TexEngine, &env), None);
    }

    /// Plan 6.5a: the gate and the compile find the same distribution in a temporary layout,
    /// so a document the gate lets run is a document the compile can build.
    #[test]
    fn the_gate_and_the_compile_find_the_same_distribution() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("tt/bin/x86_64-linux");
        touch_tinytex_bin(&bin, "pdflatex");
        let env = ProbeEnv {
            tinytex_dir: Some(tmp.path().join("tt")),
            ..empty_env()
        };
        let mut cfg = tinytex::Config::default();
        cfg.install_dir = Some(tmp.path().join("tt"));
        let host = tinytex::detect::HostEnv {
            os: tinytex::detect::HostOs::Linux,
            home: None,
            appdata: None,
            program_data: None,
        };
        let compile = tinytex::detect::find_with(&cfg, &host, None, &[])
            .unwrap()
            .map(|d| d.bin_dir);
        assert_eq!(compile.as_deref(), Some(bin.as_path()));
        assert_eq!(evaluate(&[Tool::TexEngine], &env), Ok(Some(bin)));
    }

    /// A `TINYTEX_DIR` that names no TinyTeX fails the gate: the run must not skip, and must not
    /// fall through to the TeX on `PATH`, because a broken sandbox copy would then run tests
    /// against the real tree (robustness plan, Phase 4's q2 half).
    #[test]
    #[should_panic(expected = "TINYTEX_DIR")]
    fn an_invalid_tinytex_dir_fails_the_gate() {
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "pdflatex");
        let env = ProbeEnv {
            tinytex_dir: Some(tmp.path().join("no-such-tinytex")),
            path_dirs: vec![tmp.path().to_path_buf()],
            ..empty_env()
        };
        let _ = evaluate(&[Tool::TexEngine], &env);
    }

    #[test]
    fn other_tools_are_path_only_and_any_missing_one_fails() {
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "pdflatex");
        touch(tmp.path(), "rsvg-convert");
        let env = ProbeEnv {
            path_dirs: vec![tmp.path().to_path_buf()],
            ..empty_env()
        };
        assert!(evaluate(&[Tool::TexEngine, Tool::RsvgConvert], &env).is_ok());
        let err =
            evaluate(&[Tool::TexEngine, Tool::RsvgConvert, Tool::Tectonic], &env).unwrap_err();
        assert_eq!(err.len(), 1);
        assert!(err[0].contains("tectonic"), "{err:?}");
    }

    /// `QUARTO_REQUIRE_TEX=1` makes the absence of *any* listed tool fail,
    /// not only the engine.
    #[test]
    #[should_panic(expected = "tectonic")]
    fn required_panics_for_a_missing_non_engine_tool() {
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "pdflatex");
        let env = ProbeEnv {
            path_dirs: vec![tmp.path().to_path_buf()],
            ..empty_env()
        };
        gate_in(&[Tool::TexEngine, Tool::Tectonic], &env, true);
    }

    /// Plan 5.1: `verapdf` is a `PATH`-only tool, like `rsvg-convert`.
    #[test]
    fn verapdf_is_a_path_only_tool() {
        let tmp = tempfile::tempdir().unwrap();
        let env = ProbeEnv {
            path_dirs: vec![tmp.path().to_path_buf()],
            ..empty_env()
        };
        assert_eq!(probe_tool(Tool::Verapdf, &env), None);
        let err = evaluate(&[Tool::Verapdf], &env).unwrap_err();
        assert!(err[0].contains("verapdf"), "{err:?}");
        touch(tmp.path(), "verapdf");
        assert_eq!(probe_tool(Tool::Verapdf, &env), Some(Found::OnPath));
        assert_eq!(evaluate(&[Tool::Verapdf], &env), Ok(None));
    }

    #[test]
    fn skip_message_names_where_tinytex_was_looked_for() {
        let env = ProbeEnv {
            home: Some(PathBuf::from("/h")),
            ..empty_env()
        };
        let TexGate::Skip { reason } = status_in(&[Tool::TexEngine], &env, false) else {
            panic!("expected skip");
        };
        assert!(reason.contains("~/Library/TinyTeX"), "{reason}");
        assert!(reason.contains("~/.TinyTeX"), "{reason}");
    }

    /// Plan 6.2: `context` is found beside the engine in a TinyTeX tree, and
    /// `QUARTO_REQUIRE_TEX=1` fails when it is the missing tool.
    #[test]
    fn context_is_probed_in_tinytex_and_required_when_listed() {
        let home = tempfile::tempdir().unwrap();
        let env = ProbeEnv {
            tinytex_dir: Some(home.path().join("tt")),
            ..empty_env()
        };
        let bin = home.path().join("tt/bin/x86_64-linux");
        touch_tinytex_bin(&bin, "pdflatex");
        assert_eq!(probe_tool(Tool::Context, &env), None);
        let TexGate::Skip { reason: msg } = status_in(&[Tool::Context], &env, true) else {
            panic!("expected the gate to refuse a missing context");
        };
        assert!(msg.contains("context"), "{msg}");
        touch(&bin, "context");
        assert_eq!(probe_tool(Tool::Context, &env), Some(Found::InDir(bin)));
    }
}
