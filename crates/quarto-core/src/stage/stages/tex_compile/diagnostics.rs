/*
 * stage/stages/tex_compile/diagnostics.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.8a of the TeX output epic.
 */

//! Words every [`CompileError`] of the `tinytex` crate as a q2 diagnostic.
//!
//! The crate returns structured data and never words anything (design section 5); this module
//! owns the wording of every variant and every [`Hint`], with Quarto 1's text as the starting
//! point (`parse-error.ts` for the hints, `pdf.ts` for the stage wording, `pkgmgr.ts` for the
//! "older than remote repository" message). The codes are the `tex` subsystem's 4 to 8 and 10.

use std::path::Path;

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use tinytex::CompileError;
use tinytex::log::{Hint, InstallFailure, SearchTerm};

use super::StopReason;
use super::context::ContextError;
use crate::stage::PipelineError;

/// What the wording needs beyond the error itself.
pub struct FailureContext<'a> {
    /// The `.tex` the compile started from; `Io` names it.
    pub tex_path: &'a Path,
    /// The project directory, against which the log path is made relative.
    pub project_dir: &'a Path,
    /// Whether the request let the crate install packages (`latex-auto-install`).
    pub auto_install: bool,
    /// The preview is shared (`--share`): the guest cannot turn installation on (plan 8.4, D34).
    pub shared: bool,
    /// Whether a package manager (`tlmgr`) was found for the distribution. `false` in
    /// engine-only mode (plan 6.10, D18): the engines come from `PATH` and nothing can install.
    pub package_manager: bool,
    /// Whether the engine is `tectonic`, which needs no TeX distribution (plan 6.10).
    pub tectonic: bool,
    /// Why the exec adapter stopped the compile, when it did.
    pub stop: Option<StopReason>,
}

/// The most lines of a log excerpt a diagnostic carries; the log path points at the rest.
const MAX_EXCERPT_LINES: usize = 40;
/// The most bytes of a log excerpt a diagnostic carries.
const MAX_EXCERPT_BYTES: usize = 4000;

const INSTALL_DOCS: &str = "See the TeX installation guide in the Quarto 2 documentation \
                            (`q2 agents-info guides/formats/pdf/installing-tex.md`).";

/// The stage error for a failed compile.
pub fn compile_failure(stage: &str, ctx: &FailureContext<'_>, err: &CompileError) -> PipelineError {
    PipelineError::stage_error_with_diagnostics(stage, vec![diagnostic(ctx, err)])
}

/// The stage error for a TeX setting that names no usable TeX, found before the compile starts
/// (the LaTeX compile and ConTeXt). It names the setting and the path.
pub fn detect_failure(
    stage: &str,
    tex_path: &Path,
    project_dir: &Path,
    err: tinytex::detect::DetectError,
) -> PipelineError {
    let ctx = FailureContext {
        tex_path,
        project_dir,
        auto_install: false,
        shared: false,
        package_manager: false,
        tectonic: false,
        stop: None,
    };
    compile_failure(stage, &ctx, &CompileError::Detect(err))
}

/// The diagnostic for `err`: its code, wording, hints and log path.
pub fn diagnostic(ctx: &FailureContext<'_>, err: &CompileError) -> DiagnosticMessage {
    match err {
        CompileError::EngineNotFound { tool, .. } if tool == super::tectonic::TOOL => {
            super::tectonic::not_found()
        }
        CompileError::EngineNotFound { tool, .. } => {
            DiagnosticMessageBuilder::error("TeX engine not found")
                .with_code("Q-28-4")
                .problem(format!(
                    "Could not find `{tool}`, so the PDF cannot be built."
                ))
                .add_hint(format!(
                    "Install a TeX distribution that provides `{tool}`, or choose another \
                     `pdf-engine`. {INSTALL_DOCS}"
                ))
                .build()
        }
        // With no distribution the crate reports a missing engine of any kind this way; tectonic
        // is not part of a distribution, so its message is the engine's own.
        CompileError::NoTexInstallation if ctx.tectonic => super::tectonic::not_found(),
        CompileError::NoTexInstallation => {
            DiagnosticMessageBuilder::error("No TeX installation found")
                .with_code("Q-28-5")
                .problem("No TeX installation was found, so the PDF cannot be built.")
                .add_hint(format!(
                    "Install TinyTeX or another TeX distribution. {INSTALL_DOCS}"
                ))
                .build()
        }
        CompileError::Latex {
            summary,
            hints,
            log,
            missing,
            stderr,
            ..
        } => {
            // Engine-only mode comes first: with no package manager, `latex-auto-install: true`
            // would not help either.
            if !missing.is_empty() && !ctx.package_manager {
                return missing_packages_no_manager(ctx, missing, log.as_deref());
            }
            if !missing.is_empty() && !ctx.auto_install {
                return missing_packages_disabled(ctx, missing, log.as_deref());
            }
            // No log summary (tectonic writes no log): the tool's own stderr is the evidence.
            let body = match summary.as_deref() {
                Some(summary) => summary,
                None if !stderr.trim().is_empty() => stderr.trim(),
                None => "The TeX engine failed.",
            };
            let mut b = DiagnosticMessageBuilder::error("LaTeX compilation failed")
                .with_code("Q-28-6")
                .problem(bounded(body));
            for hint in hints {
                b = b.add_hint(hint_text(*hint));
            }
            with_log(ctx, b, log.as_deref()).build()
        }
        CompileError::NoOutput => DiagnosticMessageBuilder::error("LaTeX compilation failed")
            .with_code("Q-28-6")
            .problem("Compilation failed: the engine finished but wrote no PDF.")
            .add_hint("Check that the document produces at least one page of output.")
            .build(),
        CompileError::PackageInstall { reason, source, .. } => {
            let (what, extra) = match reason {
                InstallFailure::InstallFailed => ("package installation error", None),
                InstallFailure::NoMatch => ("no matching packages", None),
                InstallFailure::TexLiveTooOld => (
                    "package installation error",
                    Some(
                        "Your TexLive version is not updated enough to connect to the remote \
                         repository and download packages. Please update your installation \
                         of TexLive or TinyTeX."
                            .to_string(),
                    ),
                ),
                _ => ("package installation error", None),
            };
            let mut b = DiagnosticMessageBuilder::error("LaTeX package installation failed")
                .with_code("Q-28-7")
                .problem(format!("Compilation failed: {what}."));
            if let Some(extra) = extra {
                b = b.add_detail(extra);
            }
            b.add_detail(source.to_string()).build()
        }
        CompileError::Bibliography {
            engine,
            log_excerpt,
            log,
        } => {
            let mut b = DiagnosticMessageBuilder::error("Bibliography or index failed")
                .with_code("Q-28-8")
                .problem(format!(
                    "Compilation failed: error generating bibliography with `{engine}`."
                ));
            if !log_excerpt.trim().is_empty() {
                b = b.add_detail(bounded(log_excerpt));
            }
            with_log(ctx, b, log.as_deref()).build()
        }
        CompileError::Index { log_excerpt, log } => {
            let mut b = DiagnosticMessageBuilder::error("Bibliography or index failed")
                .with_code("Q-28-8")
                .problem("Compilation failed: error generating index.");
            if !log_excerpt.trim().is_empty() {
                b = b.add_detail(bounded(log_excerpt));
            }
            with_log(ctx, b, log.as_deref()).build()
        }
        CompileError::Cancelled => {
            let problem = match ctx.stop {
                Some(StopReason::TimedOut) => "The TeX compile timed out.",
                _ => "The TeX compile was cancelled.",
            };
            DiagnosticMessageBuilder::error("TeX compile stopped")
                .with_code("Q-28-10")
                .problem(problem)
                .build()
        }
        CompileError::InvalidRequest { message } => {
            DiagnosticMessageBuilder::error("Internal error")
                .with_code("Q-0-1")
                .problem(format!(
                    "Quarto built a TeX compile request the compiler rejects: {message}"
                ))
                .add_hint("This is a bug in Quarto. Please report it.")
                .build()
        }
        CompileError::Io(e) => DiagnosticMessageBuilder::error("The TeX build could not run")
            .problem(format!("Building `{}` failed: {e}", ctx.tex_path.display()))
            .build(),
        // `CompileError` is non-exhaustive: a variant a later crate release adds still gets a
        // plain failure naming its own message until it is worded here.
        other => DiagnosticMessageBuilder::error("The TeX engine failed")
            .problem(other.to_string())
            .build(),
    }
}

/// The stage error for a failed ConTeXt run (plan 7.3). It shares the codes of the LaTeX compile
/// where the meaning is the same: `Q-28-4` for a `context` that cannot be found, `Q-28-6` for a
/// run that fails or writes no PDF, and `Q-28-10` for a cancel or timeout. The log is not kept
/// (`--purgeall`), so the diagnostic carries what `context` printed, bounded.
pub fn context_failure(stage: &str, err: &ContextError) -> PipelineError {
    PipelineError::stage_error_with_diagnostics(stage, vec![context_diagnostic(err)])
}

fn context_diagnostic(err: &ContextError) -> DiagnosticMessage {
    match err {
        ContextError::Stopped(reason) => {
            let problem = match reason {
                StopReason::TimedOut => "The ConTeXt run timed out.",
                StopReason::Cancelled => "The ConTeXt run was cancelled.",
            };
            DiagnosticMessageBuilder::error("TeX compile stopped")
                .with_code("Q-28-10")
                .problem(problem)
                .build()
        }
        ContextError::NotFound(program) => DiagnosticMessageBuilder::error("TeX engine not found")
            .with_code("Q-28-4")
            .problem(format!(
                "Could not find `{}`, so the PDF cannot be built.",
                program.display()
            ))
            .add_hint(format!(
                "Install ConTeXt (for TinyTeX, `tlmgr install context`) and make sure `context` \
                 is on your `PATH`, or choose a LaTeX `pdf-engine`. {INSTALL_DOCS}"
            ))
            .build(),
        ContextError::Failed { code, output } => {
            let status = code.map_or("was stopped by a signal".to_string(), |c| {
                format!("exited with status {c}")
            });
            let mut b = DiagnosticMessageBuilder::error("ConTeXt compilation failed")
                .with_code("Q-28-6")
                .problem(format!("`context` {status}."));
            if !output.trim().is_empty() {
                b = b.add_detail(bounded(output));
            }
            b.build()
        }
        ContextError::NoPdf(pdf) => DiagnosticMessageBuilder::error("ConTeXt compilation failed")
            .with_code("Q-28-6")
            .problem(format!(
                "Compilation failed: `context` finished but wrote no PDF ({}).",
                pdf.display()
            ))
            .add_hint("Check that the document produces at least one page of output.")
            .build(),
        ContextError::Io(e) => DiagnosticMessageBuilder::error("The TeX build could not run")
            .problem(format!("Running `context` failed: {e}"))
            .build(),
    }
}

/// Code 7 in engine-only mode (plan 6.10, D18): the engines run from `PATH`, no `tlmgr` was
/// found, so nothing can install the missing packages whatever `latex-auto-install` says.
fn missing_packages_no_manager(
    ctx: &FailureContext<'_>,
    missing: &[SearchTerm],
    log: Option<&Path>,
) -> DiagnosticMessage {
    let names: Vec<String> = missing.iter().map(ToString::to_string).collect();
    let b = DiagnosticMessageBuilder::error("LaTeX package installation failed")
        .with_code("Q-28-7")
        .problem("Compilation failed: no package manager found for this distribution.")
        .add_detail(format!("Missing: {}", names.join(", ")))
        .add_hint(
            "Quarto compiled with the TeX engines found on your `PATH` and cannot install \
             packages for this distribution. Install the missing packages yourself, or use \
             TinyTeX.",
        );
    with_log(ctx, b, log).build()
}

fn missing_packages_disabled(
    ctx: &FailureContext<'_>,
    missing: &[SearchTerm],
    log: Option<&Path>,
) -> DiagnosticMessage {
    let names: Vec<String> = missing.iter().map(ToString::to_string).collect();
    let b = DiagnosticMessageBuilder::error("LaTeX package installation failed")
        .with_code("Q-28-7")
        .problem("Compilation failed: missing packages (automatic installation disabled).")
        .add_detail(format!("Missing: {}", names.join(", ")))
        .add_hint(if ctx.shared {
            "Installation is off for shared previews. Ask the host to install the packages, \
             or to start the preview with `-M latex-auto-install:true`."
        } else {
            "Set `latex-auto-install: true` to let Quarto install them, or install them \
             yourself with `tlmgr install`."
        });
    with_log(ctx, b, log).build()
}

/// Adds the project-relative log path as the last hint.
fn with_log(
    ctx: &FailureContext<'_>,
    b: DiagnosticMessageBuilder,
    log: Option<&Path>,
) -> DiagnosticMessageBuilder {
    match log {
        Some(log) => b.add_hint(format!(
            "See `{}` for more information.",
            display_path(ctx.project_dir, log)
        )),
        None => b,
    }
}

/// `log` relative to the project when it is inside it, else as given.
fn display_path(project_dir: &Path, log: &Path) -> String {
    let relative = log
        .strip_prefix(project_dir)
        .ok()
        .map(Path::to_path_buf)
        .or_else(|| {
            let (p, l) = (project_dir.canonicalize().ok()?, log.canonicalize().ok()?);
            l.strip_prefix(p).ok().map(Path::to_path_buf)
        });
    relative.as_deref().unwrap_or(log).display().to_string()
}

/// Cuts `text` to [`MAX_EXCERPT_LINES`] lines and [`MAX_EXCERPT_BYTES`] bytes.
fn bounded(text: &str) -> String {
    let mut out = String::new();
    let mut cut = false;
    for (i, line) in text.lines().enumerate() {
        if i >= MAX_EXCERPT_LINES || out.len() + line.len() + 1 > MAX_EXCERPT_BYTES {
            cut = true;
            break;
        }
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    if cut {
        out.push_str("\n...");
    }
    out
}

/// The wording of a [`Hint`] (Quarto 1's `parse-error.ts` text).
fn hint_text(hint: Hint) -> &'static str {
    match hint {
        Hint::UnsupportedUnicode => {
            "Possible unsupported unicode character in this configuration. Perhaps try another \
             LaTeX engine (for example XeLaTeX)."
        }
        Hint::InlineMath => "You may need to put $ $ around an expression in this file.",
        Hint::Ghostscript => {
            "GhostScript is likely required to compile this document. Please be sure GhostScript \
             (https://ghostscript.com) is installed and try again."
        }
        Hint::GhostscriptMisconfigured => {
            "GhostScript is likely required to compile this document. Please be sure GhostScript \
             (https://ghostscript.com) is installed and configured properly and try again."
        }
        Hint::LuaotfloadFallback => {
            "A font fallback (for example `mainfontfallback` or `monofontfallback`) triggered a \
             known luaotfload bug on this TeX Live version, which crashes LuaLaTeX before a PDF \
             is produced. Until it is fixed upstream, set a single font that covers the \
             required glyphs (for example `monofont: JuliaMono`) instead of a fallback list. \
             See https://github.com/latex3/luaotfload/issues/331"
        }
        // `Hint` is non-exhaustive.
        _ => "See the log for details.",
    }
}

#[cfg(test)]
mod tests;
