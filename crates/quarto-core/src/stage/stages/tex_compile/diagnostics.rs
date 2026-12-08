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
use tinytex::log::{Hint, InstallFailure, SearchTerm};
use tinytex::{CompileError, InstallCause, InstallProblem, UpdateWarning};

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
    /// The root of the TeX distribution the compile ran against, when one was found: a format-load
    /// failure lists the format files under it.
    pub tex_root: Option<&'a Path>,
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
        tex_root: None,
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
        CompileError::EngineNotFound {
            tool,
            kind: tinytex::ToolKind::Auxiliary,
        } => DiagnosticMessageBuilder::error("A TeX tool was not found")
            .with_code("Q-28-16")
            .problem(format!(
                "Could not find `{tool}`, which builds the bibliography or index, so the PDF \
                 cannot be built."
            ))
            .add_hint(format!(
                "Install `{tool}` (for TinyTeX, `tlmgr install {tool}`), or make sure its \
                 directory is on your `PATH`. {INSTALL_DOCS}"
            ))
            .build(),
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
        CompileError::Detect(tinytex::detect::DetectError::InvalidSetting {
            setting,
            path,
            problem,
        }) => {
            let (title, name, hint) = match setting {
                tinytex::detect::Setting::TlmgrPath => (
                    "The configured `tlmgr` is not usable",
                    "The `tlmgr` path",
                    "Point it at the `tlmgr` of your TeX installation, or remove the setting so \
                     that Quarto looks for one itself.",
                ),
                _ => (
                    "The configured TeX directory is not usable",
                    "`TINYTEX_DIR`",
                    "Set it to the directory of a TinyTeX installation, or unset it so that \
                     Quarto searches for a TeX installation itself.",
                ),
            };
            DiagnosticMessageBuilder::error(title)
                .with_code("Q-28-15")
                .problem(format!("{name} is `{}`, but {problem}.", path.display()))
                .add_hint(format!("{hint} {INSTALL_DOCS}"))
                .build()
        }
        CompileError::ToolIncompatible {
            tool,
            output,
            exit_code,
            ..
        } => {
            let mut b = DiagnosticMessageBuilder::error("A TeX tool cannot run on this system")
                .with_code("Q-28-17")
                .problem(format!(
                    "`{tool}` cannot run: it extracts its architecture with `lipo \
                     -extract_family`, which this macOS `lipo` rejects (plk/biber#510)."
                ));
            if !output.trim().is_empty() {
                let status = exit_code.map_or(String::new(), |c| format!(" (exit status {c})"));
                b = b.add_detail(format!("`{tool}` printed{status}:\n{}", bounded(output)));
            }
            b.add_hint(
                "Reinstalling does not change this. Build the bibliography without `biber`: use \
                 `backend=bibtex` in biblatex, or natbib, until the upstream fix is released.",
            )
            .build()
        }
        CompileError::Latex {
            summary,
            hints,
            log,
            missing,
            stdout,
            stderr,
            exit_code,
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
            // What a post-mortem needs when the engine never wrote a log: how it ended, and what
            // it printed (its banner shows which engine and format it started).
            if let Some(code) = exit_code {
                b = b.add_detail(format!("The engine exited with status {code}."));
            }
            if log.is_none() && !ctx.tectonic {
                b = b.add_detail("The engine wrote no log file: it stopped before opening one.");
                let out = stdout.trim();
                if !out.is_empty() && out != body {
                    b = b.add_detail(format!("The engine printed:\n{}", bounded(out)));
                }
            }
            if is_format_load_failure(&[body, stdout, stderr])
                && let Some(report) = ctx.tex_root.and_then(format_file_report)
            {
                b = b.add_detail(report);
            }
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
        CompileError::PackageInstall {
            reason,
            source,
            problems,
            update_warnings,
            ..
        } if !problems.is_empty() => {
            package_install_with_causes(*reason, source, problems, update_warnings)
        }
        CompileError::PackageInstall { reason, source, .. } => {
            let (what, extra) = match reason {
                InstallFailure::InstallFailed => ("package installation error", None),
                InstallFailure::NoMatch => ("no matching packages", None),
                InstallFailure::TexLiveTooOld => (
                    "package installation error",
                    Some(
                        "This TeX Live is older than the remote repository, and `tlmgr` cannot \
                         update it to the new year. To get current packages, reinstall TinyTeX \
                         (or install the current TeX Live). To keep this tree, use the frozen \
                         archive for its year (`.../historic/systems/texlive/<year>/tlnet-final`) \
                         with `latex-tlmgr-opts: [\"--repository\", \"URL\"]`."
                            .to_string(),
                    ),
                ),
                _ => ("package installation error", None),
            };
            let code = if matches!(reason, InstallFailure::TexLiveTooOld) {
                "Q-28-13"
            } else {
                "Q-28-7"
            };
            let mut b = DiagnosticMessageBuilder::error("LaTeX package installation failed")
                .with_code(code)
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
                .add_hint(
                    "If packages were being installed, the TeX tree may be partly updated; the \
                     next build retries the installation.",
                )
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

/// Code 7 for an install that left packages missing, with the cause the crate recorded for each
/// group of them: a problem line naming the packages and the cause, the status and a bounded
/// excerpt of `tlmgr`'s stderr, any failed update that ran first, and a hint per cause.
fn package_install_with_causes(
    _reason: InstallFailure,
    _source: &tinytex::tlmgr::TlmgrError,
    problems: &[InstallProblem],
    update_warnings: &[UpdateWarning],
) -> DiagnosticMessage {
    let lines: Vec<String> = problems
        .iter()
        .map(|p| {
            let names = p
                .packages
                .iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ");
            if names.is_empty() {
                format!("Compilation failed: {}.", p.cause)
            } else {
                format!(
                    "Compilation failed: could not install {names}: {}.",
                    p.cause
                )
            }
        })
        .collect();
    let mut b = DiagnosticMessageBuilder::error("LaTeX package installation failed")
        .with_code(problems.iter().find_map(cause_code).unwrap_or("Q-28-7"))
        .problem(lines.join("\n"));
    for p in problems {
        b = b.add_detail(tlmgr_output(p.exit_code, &p.stderr, "tlmgr install"));
    }
    for w in update_warnings {
        b = b.add_detail(format!(
            "`tlmgr {}` failed first ({}).",
            w.args.join(" "),
            w.cause
        ));
        let out = tlmgr_output(
            w.exit_code,
            &w.stderr,
            &format!("tlmgr {}", w.args.join(" ")),
        );
        b = b.add_detail(out);
    }
    for p in problems {
        b = b.add_hint(install_cause_hint(p));
    }
    b.build()
}

/// The code of a cause that needs its own user action; `None` leaves the fallback `Q-28-7`.
fn cause_code(p: &InstallProblem) -> Option<&'static str> {
    match p.cause {
        InstallCause::ChecksumMismatch | InstallCause::DownloadFailed => Some("Q-28-11"),
        InstallCause::NoWritePermission => Some("Q-28-12"),
        InstallCause::TexLiveTooOld => Some("Q-28-13"),
        InstallCause::TlmgrOutdated => Some("Q-28-14"),
        _ => None,
    }
}

/// What a `tlmgr` call printed: its status line, then a bounded excerpt of stderr.
fn tlmgr_output(code: Option<i32>, stderr: &str, command: &str) -> String {
    let status = match code {
        Some(0) => format!("`{command}` exited 0 (success)."),
        Some(c) => format!("`{command}` ended with exit status {c}."),
        None => format!("`{command}` was stopped by a signal."),
    };
    if stderr.trim().is_empty() {
        status
    } else {
        format!("{status}\n{}", bounded(stderr))
    }
}

/// What the user can do about one cause.
fn install_cause_hint(p: &InstallProblem) -> String {
    let repo = p
        .repository
        .as_deref()
        .map_or("the repository in use".to_string(), |r| format!("`{r}`"));
    let per_run = "choose another repository for this run with \
                   `latex-tlmgr-opts: [\"--repository\", \"URL\"]`";
    match p.cause {
        InstallCause::NoWritePermission => "Quarto cannot change this TeX installation. Run it \
             as the user who owns the installation, or use a user-mode tree (run \
             `tlmgr init-usertree`, then set `latex-tlmgr-opts: [\"--usermode\"]`). Only \
             relocatable packages install into a user-mode tree."
            .to_string(),
        InstallCause::ChecksumMismatch => format!(
            "{repo} served a corrupt or incomplete file. A mirror part way through an update \
             does this: try again later, or {per_run}."
        ),
        InstallCause::DownloadFailed => format!(
            "Files could not be downloaded from {repo}. Check the network connection, try \
             again later, or {per_run}."
        ),
        InstallCause::TexLiveTooOld => {
            let frozen = p.frozen_year.map_or(String::new(), |y| {
                format!(
                    " To keep the installed TeX Live {y}, use its frozen archive: \
                     `https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{y}/tlnet-final` \
                     ({per_run})."
                )
            });
            format!(
                "This TeX Live is older than the repository, and `tlmgr` cannot update it to \
                 the new year. To get current packages, reinstall TinyTeX (or install the \
                 current TeX Live).{frozen}"
            )
        }
        InstallCause::NotInRepository => "The repository has no package of this name. Check \
             that the names are spelled correctly, and that the package belongs to TeX Live."
            .to_string(),
        InstallCause::SilentRejection => "`tlmgr` exited 0 without installing the package, \
             which happens when it cannot find the package file. See the output above."
            .to_string(),
        InstallCause::TlmgrOutdated => "`tlmgr` itself must be updated first. Run \
             `tlmgr update --self`, or run the TinyTeX updater script."
            .to_string(),
        _ => "See the excerpt above for the cause.".to_string(),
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

/// Whether the engine's output says it could not load its format file (a missing, truncated or
/// corrupt `.fmt`), as opposed to failing on the document.
fn is_format_load_failure(texts: &[&str]) -> bool {
    const MARKERS: [&str; 3] = [
        "Could not undump",
        "I can't find the format file",
        "Fatal format file error",
    ];
    texts.iter().any(|t| MARKERS.iter().any(|m| t.contains(m)))
}

/// The format files and LuaLaTeX's font database under `root` with their size and modification
/// time, one per line; `None` when there are none. `fmtutil` writes formats under
/// `texmf-var/web2c`, luaotfload its database under `texmf-var/luatex-cache`; a file rewritten
/// while the tests ran, or half-written when an engine read it, shows here by its time and size.
fn format_file_report(root: &Path) -> Option<String> {
    let mut found = Vec::new();
    let var = root.join("texmf-var");
    collect_tex_state(&var.join("web2c"), &["fmt"], &mut found, 0);
    collect_tex_state(
        &var.join("luatex-cache"),
        &["luc", "lua", "gz"],
        &mut found,
        0,
    );
    if found.is_empty() {
        return None;
    }
    found.sort();
    Some(format!(
        "Format and font-cache files under `{}`:\n{}",
        root.display(),
        found.join("\n")
    ))
}

fn collect_tex_state(dir: &Path, extensions: &[&str], out: &mut Vec<String>, depth: usize) {
    const MAX_DEPTH: usize = 6;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < MAX_DEPTH {
                collect_tex_state(&path, extensions, out, depth + 1);
            }
        } else if path
            .extension()
            .is_some_and(|e| extensions.iter().any(|x| e == *x))
        {
            let Ok(meta) = entry.metadata() else { continue };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or_else(
                    || "unknown time".to_string(),
                    |d| format!("{}.{:03} (unix time)", d.as_secs(), d.subsec_millis()),
                );
            out.push(format!(
                "  {}: {} bytes, modified {modified}",
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                meta.len()
            ));
        }
    }
}
