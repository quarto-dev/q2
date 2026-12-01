//! Plan 6.8a, phase 1: one test per `CompileError` variant (hand-built values, no TeX needed),
//! asserting the code and the wording, plus the log-path and excerpt rules.

use std::io;
use std::path::{Path, PathBuf};

use quarto_error_reporting::DiagnosticMessage;
use tinytex::CompileError;
use tinytex::log::{Hint, InstallFailure, SearchTerm};
use tinytex::tlmgr::TlmgrError;

use super::super::StopReason;
use super::super::context::ContextError;
use super::*;
use crate::stage::PipelineError;

const PROJECT: &str = "/work/proj";

fn ctx(auto_install: bool, stop: Option<StopReason>) -> FailureContext<'static> {
    FailureContext {
        tex_path: Path::new("/work/proj/chapters/doc.tex"),
        project_dir: Path::new(PROJECT),
        auto_install,
        shared: false,
        package_manager: true,
        tectonic: false,
        stop,
    }
}

/// Engine-only mode: the engines come from `PATH` and no `tlmgr` was found (plan 6.10).
fn ctx_without_package_manager(auto_install: bool) -> FailureContext<'static> {
    FailureContext {
        package_manager: false,
        ..ctx(auto_install, None)
    }
}

fn diagnostic_of(err: PipelineError) -> DiagnosticMessage {
    match err {
        PipelineError::StageError {
            mut diagnostics, ..
        } => {
            assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
            diagnostics.remove(0)
        }
        other => panic!("not a stage error: {other:?}"),
    }
}

fn failure(err: &CompileError) -> DiagnosticMessage {
    failure_with(err, &ctx(true, None))
}

fn failure_with(err: &CompileError, c: &FailureContext<'_>) -> DiagnosticMessage {
    diagnostic_of(compile_failure("tex-compile", c, err))
}

/// Everything a user sees, as one string.
fn shown(d: &DiagnosticMessage) -> String {
    let mut s = d.title.clone();
    if let Some(p) = &d.problem {
        s.push('\n');
        s.push_str(p.as_str());
    }
    for detail in &d.details {
        s.push('\n');
        s.push_str(detail.content.as_str());
    }
    for h in &d.hints {
        s.push('\n');
        s.push_str(h.as_str());
    }
    s
}

fn latex(summary: Option<&str>, hints: Vec<Hint>, missing: Vec<SearchTerm>) -> CompileError {
    CompileError::Latex {
        summary: summary.map(str::to_string),
        hints,
        log: Some(PathBuf::from("/work/proj/chapters/doc.log")),
        missing,
        stdout: String::new(),
        stderr: String::new(),
        exit_code: Some(1),
    }
}

fn install(reason: InstallFailure, source: TlmgrError) -> CompileError {
    CompileError::PackageInstall {
        reason,
        source,
        packages: Vec::new(),
        problems: Vec::new(),
        update_warnings: Vec::new(),
    }
}

fn command_failed() -> TlmgrError {
    TlmgrError::Command {
        program: "tlmgr".into(),
        args: vec!["install".into(), "pgfplots".into()],
        code: Some(1),
        stderr: "tlmgr: cannot connect".into(),
    }
}

#[test]
fn engine_not_found_is_code_4_and_names_the_tool() {
    let d = failure(&CompileError::EngineNotFound {
        tool: "xelatex".into(),
        kind: tinytex::ToolKind::Engine,
    });
    assert_eq!(d.code.as_deref(), Some("Q-28-4"));
    assert!(shown(&d).contains("xelatex"), "{}", shown(&d));
}

#[test]
fn no_tex_installation_is_code_5_and_points_at_the_install_docs_not_q2_install() {
    let d = failure(&CompileError::NoTexInstallation);
    assert_eq!(d.code.as_deref(), Some("Q-28-5"));
    let s = shown(&d);
    assert!(s.contains("TeX installation"), "{s}");
    assert!(!s.contains("q2 install"), "{s}");
}

#[test]
fn latex_failure_is_code_6_with_the_summary_hints_and_log() {
    let d = failure(&latex(
        Some("Undefined control sequence.\nl.7 \\foo"),
        vec![Hint::InlineMath],
        vec![],
    ));
    assert_eq!(d.code.as_deref(), Some("Q-28-6"));
    let s = shown(&d);
    assert!(s.contains("Undefined control sequence."), "{s}");
    assert!(s.contains("l.7 \\foo"), "{s}");
    assert!(s.contains("$ $"), "the inline-math hint: {s}");
}

#[test]
fn latex_failure_without_a_summary_still_says_the_engine_failed() {
    let d = failure(&latex(None, vec![], vec![]));
    assert_eq!(d.code.as_deref(), Some("Q-28-6"));
    assert!(shown(&d).contains("TeX engine failed"), "{}", shown(&d));
}

#[test]
fn every_hint_has_quarto_1_wording() {
    let cases = [
        (Hint::UnsupportedUnicode, "XeLaTeX"),
        (Hint::InlineMath, "around an expression"),
        (Hint::Ghostscript, "GhostScript is likely required"),
        (
            Hint::GhostscriptMisconfigured,
            "installed and configured properly",
        ),
        (Hint::LuaotfloadFallback, "ghostscript-never"),
    ];
    for (hint, needle) in cases {
        let needle = if needle == "ghostscript-never" {
            "luaotfload"
        } else {
            needle
        };
        let d = failure(&latex(Some("x"), vec![hint], vec![]));
        assert!(shown(&d).contains(needle), "{hint:?}: {}", shown(&d));
        assert!(!d.hints.is_empty(), "{hint:?} becomes an add_hint line");
    }
}

#[test]
fn a_summary_with_no_bang_block_is_the_message_body_and_hints_follow() {
    let d = failure(&latex(
        Some("A font fallback triggered a known luaotfload bug."),
        vec![Hint::LuaotfloadFallback],
        vec![],
    ));
    let p = d.problem.as_ref().unwrap().as_str();
    assert!(p.contains("known luaotfload bug"), "{p}");
    assert!(!d.hints.is_empty());
}

#[test]
fn no_output_is_code_6_with_its_own_line() {
    let d = failure(&CompileError::NoOutput);
    assert_eq!(d.code.as_deref(), Some("Q-28-6"));
    assert!(
        shown(&d).contains("the engine finished but wrote no PDF"),
        "{}",
        shown(&d)
    );
}

#[test]
fn package_install_reasons_have_one_wording_each() {
    let failed = failure(&install(InstallFailure::InstallFailed, command_failed()));
    assert_eq!(failed.code.as_deref(), Some("Q-28-7"));
    assert!(
        shown(&failed).contains("package installation error"),
        "{}",
        shown(&failed)
    );

    let no_match = failure(&install(InstallFailure::NoMatch, command_failed()));
    assert_eq!(no_match.code.as_deref(), Some("Q-28-7"));
    assert!(
        shown(&no_match).contains("no matching packages"),
        "{}",
        shown(&no_match)
    );

    let old = failure(&install(
        InstallFailure::TexLiveTooOld,
        TlmgrError::TexLiveTooOld {
            local: 2022,
            remote: 2025,
        },
    ));
    assert_eq!(old.code.as_deref(), Some("Q-28-7"));
    let s = shown(&old);
    assert!(
        s.contains(
            "Your TexLive version is not updated enough to connect to the remote repository"
        ),
        "{s}"
    );
    assert!(
        s.contains("older than the remote repository"),
        "the underlying tlmgr message: {s}"
    );
}

#[test]
fn missing_packages_with_installation_disabled_is_code_7_naming_them() {
    let d = failure_with(
        &latex(
            Some("File `pgfplots.sty' not found."),
            vec![],
            vec![
                SearchTerm::File("/pgfplots.sty".into()),
                SearchTerm::Package("fandol".into()),
            ],
        ),
        &ctx(false, None),
    );
    assert_eq!(d.code.as_deref(), Some("Q-28-7"));
    let s = shown(&d);
    assert!(
        s.contains("missing packages (automatic installation disabled)"),
        "{s}"
    );
    assert!(
        s.contains("pgfplots.sty") && !s.contains("/pgfplots.sty"),
        "{s}"
    );
    assert!(s.contains("fandol"), "{s}");
    assert!(s.contains("latex-auto-install: true"), "{s}");
}

/// Plan 8.4: a guest cannot turn installation on, so the shared-preview hint says who can.
#[test]
fn missing_packages_in_a_shared_preview_say_installation_is_off_for_shared_previews() {
    let c = FailureContext {
        shared: true,
        ..ctx(false, None)
    };
    let d = failure_with(
        &latex(None, vec![], vec![SearchTerm::Package("fandol".into())]),
        &c,
    );
    let s = shown(&d);
    assert_eq!(d.code.as_deref(), Some("Q-28-7"), "{s}");
    assert!(
        s.to_lowercase()
            .contains("installation is off for shared previews"),
        "{s}"
    );
    assert!(!s.contains("Set `latex-auto-install: true`"), "{s}");
}

#[test]
fn missing_packages_with_installation_on_stay_code_6() {
    let d = failure_with(
        &latex(Some("x"), vec![], vec![SearchTerm::File("/a.sty".into())]),
        &ctx(true, None),
    );
    assert_eq!(d.code.as_deref(), Some("Q-28-6"));
}

#[test]
fn bibliography_and_index_failures_are_code_8() {
    let bib = failure(&CompileError::Bibliography {
        engine: "bibtex".into(),
        log_excerpt: "I couldn't open style file x.bst".into(),
        log: Some(PathBuf::from("/work/proj/chapters/doc.blg")),
    });
    assert_eq!(bib.code.as_deref(), Some("Q-28-8"));
    let s = shown(&bib);
    assert!(s.contains("error generating bibliography"), "{s}");
    assert!(s.contains("doc.blg"), "{s}");
    assert!(s.contains("x.bst"), "{s}");

    let idx = failure(&CompileError::Index {
        log_excerpt: "Index file not found".into(),
        log: None,
    });
    assert_eq!(idx.code.as_deref(), Some("Q-28-8"));
    assert!(shown(&idx).contains("index"), "{}", shown(&idx));
}

#[test]
fn cancelled_is_code_10_and_a_deadline_kill_says_timed_out() {
    let cancelled = failure_with(
        &CompileError::Cancelled,
        &ctx(true, Some(StopReason::Cancelled)),
    );
    assert_eq!(cancelled.code.as_deref(), Some("Q-28-10"));
    assert!(
        shown(&cancelled).contains("cancelled"),
        "{}",
        shown(&cancelled)
    );

    let timed = failure_with(
        &CompileError::Cancelled,
        &ctx(true, Some(StopReason::TimedOut)),
    );
    assert_eq!(timed.code.as_deref(), Some("Q-28-10"));
    assert!(shown(&timed).contains("timed out"), "{}", shown(&timed));

    let unknown = failure_with(&CompileError::Cancelled, &ctx(true, None));
    assert!(shown(&unknown).contains("cancelled"), "{}", shown(&unknown));
}

#[test]
fn io_is_an_uncoded_stage_error_naming_the_path() {
    let d = failure(&CompileError::Io(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "denied",
    )));
    assert!(d.code.is_none());
    let s = shown(&d);
    assert!(s.contains("doc.tex"), "{s}");
    assert!(s.contains("denied"), "{s}");
}

#[test]
fn invalid_request_is_an_internal_error() {
    let d = failure(&CompileError::InvalidRequest {
        message: "min_runs > max_runs".into(),
    });
    assert_eq!(d.code.as_deref(), Some("Q-0-1"));
    assert!(shown(&d).contains("min_runs > max_runs"), "{}", shown(&d));
}

#[test]
fn the_log_path_is_project_relative_and_no_build_directory_is_named() {
    let d = failure(&latex(Some("boom"), vec![], vec![]));
    let s = shown(&d);
    let expected = Path::new("chapters").join("doc.log");
    assert!(s.contains(&expected.display().to_string()), "{s}");
    assert!(!s.contains(PROJECT), "no absolute prefix: {s}");
    assert!(!s.to_lowercase().contains("build directory"), "{s}");
}

#[test]
fn a_log_outside_the_project_keeps_its_full_path() {
    let err = CompileError::Latex {
        summary: Some("boom".into()),
        hints: vec![],
        log: Some(PathBuf::from("/elsewhere/out/doc.log")),
        missing: vec![],
        stdout: String::new(),
        stderr: String::new(),
        exit_code: Some(1),
    };
    let s = shown(&failure(&err));
    assert!(
        s.contains(&Path::new("/elsewhere/out/doc.log").display().to_string()),
        "{s}"
    );
}

#[test]
fn a_long_excerpt_is_bounded() {
    let long: String = (0..500).map(|i| format!("line {i}\n")).collect();
    let d = failure(&latex(Some(&long), vec![], vec![]));
    let s = shown(&d);
    assert!(s.contains("line 0"), "{s}");
    assert!(!s.contains("line 499"), "bounded: {} bytes", s.len());
    assert!(s.contains("doc.log"), "the log path survives the cut: {s}");
}

// ---------------------------------------------------------------------------
// Plan 7.3: the ConTeXt run shares the codes of the LaTeX compile
// ---------------------------------------------------------------------------

fn context(err: ContextError) -> DiagnosticMessage {
    diagnostic_of(context_failure("tex-compile", &err))
}

#[test]
fn a_missing_context_is_code_4_and_names_the_install() {
    let d = context(ContextError::NotFound(PathBuf::from("context")));
    assert_eq!(d.code.as_deref(), Some("Q-28-4"));
    let s = shown(&d);
    assert!(s.contains("Could not find `context`"), "{s}");
    assert!(s.contains("tlmgr install context"), "{s}");
}

#[test]
fn a_failed_context_run_is_code_6_with_the_status_and_the_bounded_output() {
    let long: String = (0..500).map(|i| format!("line {i}\n")).collect();
    let d = context(ContextError::Failed {
        code: Some(1),
        output: long,
    });
    assert_eq!(d.code.as_deref(), Some("Q-28-6"));
    let s = shown(&d);
    assert!(s.contains("exited with status 1"), "{s}");
    assert!(s.contains("line 0"), "{s}");
    assert!(!s.contains("line 499"), "bounded: {} bytes", s.len());
    let signalled = context(ContextError::Failed {
        code: None,
        output: String::new(),
    });
    assert!(shown(&signalled).contains("stopped by a signal"));
}

#[test]
fn context_without_a_pdf_is_code_6() {
    let d = context(ContextError::NoPdf(PathBuf::from("/w/doc.pdf")));
    assert_eq!(d.code.as_deref(), Some("Q-28-6"));
    assert!(shown(&d).contains("wrote no PDF"));
}

#[test]
fn a_stopped_context_run_is_code_10_and_says_which() {
    let cancelled = context(ContextError::Stopped(StopReason::Cancelled));
    assert_eq!(cancelled.code.as_deref(), Some("Q-28-10"));
    assert!(shown(&cancelled).contains("cancelled"));
    let timed_out = context(ContextError::Stopped(StopReason::TimedOut));
    assert_eq!(timed_out.code.as_deref(), Some("Q-28-10"));
    assert!(shown(&timed_out).contains("timed out"));
}

#[test]
fn an_unrunnable_context_is_uncoded() {
    let d = context(ContextError::Io(io::Error::other("boom")));
    assert_eq!(d.code, None);
    assert!(shown(&d).contains("boom"));
}

// ---- plan 6.10: tectonic and engine-only mode ----

/// A missing `tectonic` names every place the compile looked, so the user can fix the right one.
#[test]
fn a_missing_tectonic_is_code_4_and_names_where_it_looked() {
    let d = failure(&CompileError::EngineNotFound {
        tool: "tectonic".to_string(),
        kind: tinytex::ToolKind::Engine,
    });
    let text = shown(&d);
    assert_eq!(d.code.as_deref(), Some("Q-28-4"), "{text}");
    assert!(text.contains("`tectonic`"), "{text}");
    for place in ["PATH", "latex-tinytex", "TINYTEX_DIR"] {
        assert!(text.contains(place), "names {place}: {text}");
    }
    assert!(
        text.contains("tectonic-typesetting.github.io"),
        "says where to get it: {text}"
    );
}

/// Another engine's `EngineNotFound` keeps its own wording and does not mention tectonic.
#[test]
fn a_missing_latex_engine_does_not_mention_tectonic() {
    let d = failure(&CompileError::EngineNotFound {
        tool: "xelatex".to_string(),
        kind: tinytex::ToolKind::Engine,
    });
    let text = shown(&d);
    assert!(!text.contains("tectonic"), "{text}");
}

/// Tectonic writes no `.log`: the crate hands back `log: None`, so no log path is named, and the
/// tool's own stderr is the excerpt.
#[test]
fn a_failed_tectonic_compile_is_code_6_with_stderr_and_no_log_path() {
    let err = CompileError::Latex {
        summary: None,
        hints: Vec::new(),
        log: None,
        missing: Vec::new(),
        stdout: String::new(),
        stderr: "error: doc.tex:7: Undefined control sequence\nerror: halted on potentially-recoverable error as specified".to_string(),
        exit_code: Some(1),
    };
    let d = failure(&err);
    let text = shown(&d);
    assert_eq!(d.code.as_deref(), Some("Q-28-6"), "{text}");
    assert!(text.contains("Undefined control sequence"), "{text}");
    assert!(!text.contains(".log"), "no invented log path: {text}");
    assert!(!text.contains("for more information"), "{text}");
}

/// A summary from a log still wins over stderr, and an empty stderr falls back to the plain line.
#[test]
fn stderr_is_the_excerpt_only_when_there_is_no_summary() {
    let with_summary = CompileError::Latex {
        summary: Some("! Missing $ inserted.".to_string()),
        hints: Vec::new(),
        log: None,
        missing: Vec::new(),
        stdout: String::new(),
        stderr: "noise on stderr".to_string(),
        exit_code: Some(1),
    };
    let text = shown(&failure(&with_summary));
    assert!(text.contains("Missing $ inserted"), "{text}");
    assert!(!text.contains("noise on stderr"), "{text}");

    let bare = CompileError::Latex {
        summary: None,
        hints: Vec::new(),
        log: None,
        missing: Vec::new(),
        stdout: String::new(),
        stderr: "  \n".to_string(),
        exit_code: Some(1),
    };
    assert!(shown(&failure(&bare)).contains("The TeX engine failed."));
}

/// Engine-only mode with installation on: no `tlmgr` was found, so the missing package is code 7
/// worded as a missing package manager (the crate cannot install without one).
#[test]
fn missing_packages_without_a_package_manager_is_code_7_naming_it() {
    let err = latex(
        None,
        Vec::new(),
        vec![SearchTerm::File("/q2nosuch.sty".into())],
    );
    let d = failure_with(&err, &ctx_without_package_manager(true));
    let text = shown(&d);
    assert_eq!(d.code.as_deref(), Some("Q-28-7"), "{text}");
    assert!(
        text.contains("no package manager found for this distribution"),
        "{text}"
    );
    assert!(text.contains("q2nosuch.sty"), "{text}");
}

/// With installation off too, the no-package-manager wording wins: advising
/// `latex-auto-install: true` could not help.
#[test]
fn the_package_manager_wording_wins_over_the_disabled_wording() {
    let err = latex(
        None,
        Vec::new(),
        vec![SearchTerm::File("/q2nosuch.sty".into())],
    );
    let text = shown(&failure_with(&err, &ctx_without_package_manager(false)));
    assert!(
        text.contains("no package manager found for this distribution"),
        "{text}"
    );
    assert!(!text.contains("latex-auto-install: true"), "{text}");
    assert!(!text.contains("automatic installation disabled"), "{text}");
}

/// Without missing packages the package manager does not matter: a plain LaTeX error stays code 6.
#[test]
fn a_plain_latex_error_in_engine_only_mode_stays_code_6() {
    let err = latex(Some("! Missing $ inserted."), Vec::new(), Vec::new());
    let d = failure_with(&err, &ctx_without_package_manager(true));
    assert_eq!(d.code.as_deref(), Some("Q-28-6"));
}

/// With no distribution the crate cannot tell a missing `tectonic` from a missing TeX
/// installation and reports `NoTexInstallation`. Tectonic needs no distribution, so for it the
/// useful message is the engine's own code 4, not "install TinyTeX".
#[test]
fn no_tex_installation_with_tectonic_is_the_tectonic_code_4() {
    let c = FailureContext {
        tectonic: true,
        ..ctx(true, None)
    };
    let d = failure_with(&CompileError::NoTexInstallation, &c);
    let text = shown(&d);
    assert_eq!(d.code.as_deref(), Some("Q-28-4"), "{text}");
    for place in ["`tectonic`", "PATH", "latex-tinytex", "TINYTEX_DIR"] {
        assert!(text.contains(place), "names {place}: {text}");
    }
    // Any other engine keeps code 5.
    let d = failure(&CompileError::NoTexInstallation);
    assert_eq!(d.code.as_deref(), Some("Q-28-5"));
}

// ---- plan 10.2: the diagnostics link to the installation guide ----

/// Every diagnostic that sends the user to the TeX installation guide names the page, so the
/// pointer is a path `q2 agents-info` can open and not a vague phrase (plan 10.2).
#[test]
fn install_guide_pointers_name_the_page() {
    const PAGE: &str = "guides/formats/pdf/installing-tex";
    let no_tex = failure(&CompileError::NoTexInstallation);
    let no_engine = failure(&CompileError::EngineNotFound {
        tool: "xelatex".into(),
        kind: tinytex::ToolKind::Engine,
    });
    let no_tectonic = failure(&CompileError::EngineNotFound {
        tool: "tectonic".into(),
        kind: tinytex::ToolKind::Engine,
    });
    for d in [&no_tex, &no_engine, &no_tectonic] {
        assert!(shown(d).contains(PAGE), "{}", shown(d));
    }
    let no_context = context(ContextError::NotFound(PathBuf::from("context")));
    assert!(shown(&no_context).contains(PAGE), "{}", shown(&no_context));
}
