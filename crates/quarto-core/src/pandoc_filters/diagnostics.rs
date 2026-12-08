//! Classification of a completed `pandoc` subprocess's stderr into
//! diagnostics.
//!
//! Pure — no subprocess, no filesystem. [`super::super::stage::stages`]'s
//! `PandocWriteStage` (`crates/quarto-core/src/stage/stages/pandoc_write.rs`)
//! owns the unconditional-capture wiring and the temp-JSON retention
//! decision; this module owns only the string classification and the
//! `Q-20-3` error shape, so it stays unit-testable without a real pandoc.
//!
//! See `claude-notes/plans/2026-09-18-pandoc-hybrid-P4-implementation.md`
//! Task 10.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

use crate::stage::PipelineError;

/// Matches an ANSI SGR escape sequence (`\x1b[<params>m`) — not a full
/// terminal-control parser, just enough to strip the color codes Q1's
/// `lunacolors.lua` wraps every `quarto.warn()`/`quarto.error()` call in
/// unconditionally (no TTY check).
static ANSI_SGR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*m").expect("valid regex"));

/// Strips ANSI SGR escape sequences from a single line.
fn strip_ansi(line: &str) -> std::borrow::Cow<'_, str> {
    ANSI_SGR.replace_all(line, "")
}

/// Strips ANSI SGR escape sequences from a whole text.
pub fn strip_ansi_codes(text: &str) -> String {
    ANSI_SGR.replace_all(text, "").into_owned()
}

/// Extracts warning-shaped lines from a completed pandoc invocation's
/// stderr, re-emitting each as a `Q-11-1` ("Lua Filter Diagnostic")
/// warning — the same code `quarto.warn()` itself emits
/// (`crates/pampa/src/lua/diagnostics.rs`), reused here because the shape
/// matches: both are free-text diagnostics surfaced from inside the Lua
/// filter chain.
///
/// Two independent producers emit warning-shaped lines, and both must be
/// recognized:
///
/// - **pandoc's own logger** prefixes with `[WARNING]` (e.g. "Could not
///   fetch resource ...").
/// - **Q1's vendored `quarto.warn()`** (`filters/common/log.lua:24`) writes
///   `lunacolors.yellow("WARNING (" .. caller_info .. ") " .. message ..
///   "\n")`, and `lunacolors.yellow` (`filters/common/lunacolors.lua`)
///   wraps unconditionally in ANSI SGR codes — so the raw line looks like
///   `\x1b[33mWARNING (file:line) message`, matching neither `[WARNING]`
///   nor bare `WARNING` before stripping. (The trailing `\x1b[39m` reset
///   lands on its own line, since the message's `"\n"` is embedded inside
///   the colored text, before the closing escape.)
///
/// Not all stderr is warning-shaped: with `QUARTO_FILTER_DEPENDENCY_FILE`
/// unset, a zero-exit render dumps ~35 KB of `init.lua` source with no
/// warning prefix (Task 2's T2.4 covers the production cause). Lines that
/// match neither shape are dropped, not surfaced.
pub fn classify_pandoc_stderr(stderr: &str) -> Vec<DiagnosticMessage> {
    pandoc_warning_texts(stderr, false)
        .into_iter()
        .map(|text| {
            // bd-3ln6nhld: the deferred Typst key check reads like the
            // in-process `Q-23-2` warning, not like a Lua log line.
            if let Some((_, problem)) = text.split_once(DEFERRED_KEY_CHECK_PREFIX) {
                return DiagnosticMessageBuilder::warning("Citation Key Not Found")
                    .with_code("Q-23-2")
                    .problem(problem.trim().to_string())
                    .add_hint(
                        "Check the key for a typo, or add the reference to a file listed in \
                         `bibliography`.",
                    )
                    .build();
            }
            let code = shim_warning_code(&text).unwrap_or("Q-11-1");
            DiagnosticMessageBuilder::warning(text)
                .with_code(code)
                .build()
        })
        .collect()
}

/// The warning-shaped entries of a pandoc invocation's stderr, ANSI codes stripped: the raw
/// texts, for callers that choose their own diagnostic codes ([`classify_pandoc_stderr`]
/// here, document import's Q-24-4).
///
/// An entry starts at a `[WARNING]` or `WARNING (` line. With `join_continuations`, the
/// non-empty lines that follow it (up to the next bracketed log line or a blank line) are
/// part of the same entry, joined by a space; without it each entry is one line.
pub fn pandoc_warning_texts(stderr: &str, join_continuations: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for line in stderr.lines() {
        let stripped = strip_ansi(line);
        if stripped.starts_with("[WARNING]") || stripped.starts_with("WARNING (") {
            // A Lua `warn("\nmsg")` leaves a header with no message text; the
            // message is on the following lines, so fold those in regardless.
            open = join_continuations || warning_header_is_empty(&stripped);
            out.push(stripped.into_owned());
        } else if open && !stripped.trim().is_empty() && !stripped.starts_with('[') {
            if let Some(last) = out.last_mut() {
                last.push(' ');
                last.push_str(stripped.trim());
            }
        } else {
            open = false;
        }
    }
    out
}

/// Whether a warning line is only its header (`[WARNING]` or `WARNING (file:line)`), with no
/// message text after it.
fn warning_header_is_empty(line: &str) -> bool {
    let line = line.trim_end();
    line == "[WARNING]" || (line.starts_with("WARNING (") && line.ends_with(')'))
}

/// Recognizes the wire-format shim's own warning-shaped messages
/// (`quarto2-shim.lua`'s `warn(...)` calls, P5 Task 6) by a fixed
/// substring in the message text, and maps each to its own catalog code
/// rather than the generic `Q-11-1` every other warning-shaped line gets.
/// Every other Lua-filter warning (pandoc's own `[WARNING]` lines, Q1's
/// `quarto.warn()` calls elsewhere in the vendored tree) still falls
/// through to `Q-11-1` unchanged.
/// The prefix of the deferred Typst citation-key check's warnings
/// (`typst_citations::deferred_key_check_filter`, bd-3ln6nhld).
pub(crate) const DEFERRED_KEY_CHECK_PREFIX: &str = "q2-citation-key-check: ";

fn shim_warning_code(message: &str) -> Option<&'static str> {
    if message.contains("quarto2-shim: unrecognized custom node type") {
        Some("Q-20-5")
    } else if message.contains("quarto2-shim: callout")
        && message.contains("no registered crossref category")
    {
        Some("Q-20-6")
    } else if message.contains("quarto2-shim: theorem")
        && message.contains("no theorem type registered")
    {
        Some("Q-20-7")
    } else {
        None
    }
}

/// Builds the `Q-20-3` error for a nonzero pandoc exit.
///
/// `status_desc` and `stderr` are both folded into the diagnostic's
/// *title*, not its `problem` field: `PipelineError`'s `Display` only ever
/// surfaces `diagnostics[0].title` (`crates/quarto-core/src/stage/error.rs`),
/// so putting the verbatim stderr there is what makes it visible to a
/// caller that only calls `.to_string()` on the returned error — which is
/// exactly the acceptance criterion ("an error whose payload contains the
/// pandoc stderr verbatim").
pub fn nonzero_exit_error(
    stage_name: &str,
    status_desc: &str,
    stderr: &str,
    retained_json_path: &Path,
) -> PipelineError {
    PipelineError::stage_error_with_diagnostics(
        stage_name,
        vec![nonzero_exit_diagnostic(
            status_desc,
            stderr,
            retained_json_path,
            true,
        )],
    )
}

/// The `Q-20-3` diagnostic itself. `json_retained` says whether the input
/// JSON really is left on disk at `json_path`: native keeps it for
/// debugging, but a browser run's path lives in a throwaway virtual
/// filesystem, so claiming it was "retained" would be false (the path is
/// still named, as the id the request carried).
pub fn nonzero_exit_diagnostic(
    status_desc: &str,
    stderr: &str,
    json_path: &Path,
    json_retained: bool,
) -> DiagnosticMessage {
    let message = if json_retained {
        format!(
            "pandoc exited with {status_desc}; input JSON retained at {}:\n{stderr}",
            json_path.display()
        )
    } else {
        format!(
            "pandoc exited with {status_desc} (input JSON {}):\n{stderr}",
            json_path.display()
        )
    };
    DiagnosticMessageBuilder::error(message)
        .with_code("Q-20-3")
        .build()
}

/// Decides how to handle a completed pandoc invocation's exit status and
/// captured stderr — the corrected policy (commit `0b295831e`): capture
/// stderr **unconditionally**, not only on failure.
///
/// On success, classifies `[WARNING]`-shaped stderr lines as `Q-11-1`
/// diagnostics via [`classify_pandoc_stderr`] (may return an empty `Vec`).
/// On failure, builds the `Q-20-3` error via [`nonzero_exit_error`],
/// wrapping stderr verbatim and naming `json_path`.
///
/// `success`/`status_desc` are taken separately rather than as a single
/// `std::process::ExitStatus` so this function stays platform-neutral and
/// directly unit-testable with injected values (see
/// `crates/quarto-core/tests/integration/pandoc_transport.rs` T10.1-T10.5).
pub fn classify_pandoc_completion(
    stage_name: &str,
    success: bool,
    status_desc: &str,
    stderr: &str,
    json_path: &Path,
) -> Result<Vec<DiagnosticMessage>, PipelineError> {
    // Native keeps the input JSON on failure (see `retain_temp_json_unless_success`).
    classify_pandoc_completion_with(stage_name, success, status_desc, stderr, json_path, true)
}

/// [`classify_pandoc_completion`] with the retention fact supplied by the
/// caller (see [`nonzero_exit_diagnostic`]).
pub fn classify_pandoc_completion_with(
    stage_name: &str,
    success: bool,
    status_desc: &str,
    stderr: &str,
    json_path: &Path,
    json_retained: bool,
) -> Result<Vec<DiagnosticMessage>, PipelineError> {
    if success {
        Ok(classify_pandoc_stderr(stderr))
    } else {
        Err(PipelineError::stage_error_with_diagnostics(
            stage_name,
            vec![nonzero_exit_diagnostic(
                status_desc,
                stderr,
                json_path,
                json_retained,
            )],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_error_reporting::DiagnosticKind;

    /// R2: a non-zero exit from a browser run is `Q-20-3` carrying the
    /// (virtual) `json_path`, without the native "retained at" claim, and
    /// the verbatim stderr.
    #[test]
    fn test_virtual_json_path_is_not_claimed_retained() {
        let path = Path::new("/__q2_share__/pandoc-input.json");
        let diag = nonzero_exit_diagnostic("exit status: 64", "boom\n", path, false);
        assert_eq!(diag.code.as_deref(), Some("Q-20-3"));
        assert!(diag.title.contains("/__q2_share__/pandoc-input.json"));
        assert!(!diag.title.contains("retained"), "{}", diag.title);
        assert!(diag.title.contains("boom"));
        let native = nonzero_exit_diagnostic("exit status: 64", "boom\n", path, true);
        assert!(native.title.contains("input JSON retained at"));
    }

    /// bd-3ln6nhld: the deferred Typst key check's `warn()` keeps the
    /// citation code `Q-23-2`; other Q1 `warn()` lines stay `Q-11-1`.
    #[test]
    fn test_deferred_citation_key_warning_is_q_23_2() {
        let stderr = "\x1b[33mWARNING (q2-citation-key-check.lua:31) q2-citation-key-check: no reference has the citation key `typo`, so the citation renders as `typo?`.\n\x1b[39m\n\x1b[33mWARNING (other.lua:1) something else\n\x1b[39m\n";
        let diags = classify_pandoc_stderr(stderr);
        assert_eq!(diags.len(), 2, "{diags:?}");
        assert_eq!(diags[0].code.as_deref(), Some("Q-23-2"));
        assert_eq!(diags[0].title, "Citation Key Not Found");
        let problem = format!("{:?}", diags[0].problem);
        assert!(problem.contains("`typo`"), "{problem}");
        assert!(!problem.contains("WARNING"), "{problem}");
        assert_eq!(diags[1].code.as_deref(), Some("Q-11-1"));
    }

    /// R2: warnings on a zero exit are `Q-11-1`, same as native.
    #[test]
    fn test_with_variant_classifies_warnings_on_success() {
        let diags = classify_pandoc_completion_with(
            "pandoc-write",
            true,
            "exit status: 0",
            "[WARNING] Could not fetch resource a.png\n",
            Path::new("/x.json"),
            false,
        )
        .unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code.as_deref(), Some("Q-11-1"));
    }

    /// The shared helper behind both callers: one entry per warning line by default; with
    /// `join_continuations` the indented lines that follow are part of the entry, a blank
    /// or bracketed line ends it, and unprefixed noise is dropped either way.
    #[test]
    fn test_pandoc_warning_texts_joins_continuations_only_when_asked() {
        let stderr = "noise\n[WARNING] first\n  more of first\n\nstray\n[WARNING] second\n[INFO] x\n  not a continuation\n";
        assert_eq!(
            pandoc_warning_texts(stderr, false),
            ["[WARNING] first", "[WARNING] second"]
        );
        assert_eq!(
            pandoc_warning_texts(stderr, true),
            ["[WARNING] first more of first", "[WARNING] second"]
        );
        // `classify_pandoc_stderr` keeps its one-line-per-warning behaviour.
        assert_eq!(classify_pandoc_stderr(stderr).len(), 2);
    }

    /// A Lua `warn()` message that starts with a newline leaves an empty header line; the
    /// message on the following lines must not be lost (GH #1465).
    #[test]
    fn test_warning_with_leading_newline_keeps_message() {
        let stderr =
            "\x1b[33mWARNING (f.lua:186) \nEmitting a placeholder\nOutput format json\n\x1b[39m\n";
        let diags = classify_pandoc_stderr(stderr);
        assert_eq!(diags.len(), 1);
        assert_eq!(
            diags[0].title,
            "WARNING (f.lua:186)  Emitting a placeholder Output format json"
        );
    }

    /// T10.1 (pure half): a single `[WARNING]` line produces exactly one
    /// `Q-11-1` warning diagnostic, carrying the line verbatim.
    ///
    /// The `if !status.success()` guard this task removes lives in
    /// `pandoc_write.rs`'s `classify_pandoc_completion`, not here — this
    /// test binds the classifier itself; `pandoc_write.rs`'s own
    /// `test_warning_on_successful_render_is_surfaced` binds the guard.
    #[test]
    fn test_warning_line_becomes_q11_1_diagnostic() {
        let diags = classify_pandoc_stderr(
            "[WARNING] Could not fetch resource img.png: replacing image with description\n",
        );

        assert_eq!(diags.len(), 1, "expected exactly one diagnostic");
        assert_eq!(diags[0].kind, DiagnosticKind::Warning);
        assert_eq!(diags[0].code.as_deref(), Some("Q-11-1"));
        assert!(
            diags[0]
                .title
                .contains("Could not fetch resource img.png: replacing image with description"),
            "expected the diagnostic to carry the warning line verbatim, got: {}",
            diags[0].title
        );
    }

    /// Finding 1 (final review): Q1's real `quarto.warn()`
    /// (`filters/common/log.lua:24`) wraps its message in
    /// `lunacolors.yellow`, so the raw stderr line looks like
    /// `\x1b[33mWARNING (file:line) message`, not `[WARNING] message`. The
    /// pre-fix classifier (bare `line.starts_with("[WARNING]")`) dropped
    /// every real Q1 warning silently.
    ///
    /// Revert hunk: removing the `strip_ansi` call (matching directly
    /// against the raw line) makes this RED, since the leading
    /// `\x1b[33m` escape means the raw line starts with neither
    /// `[WARNING]` nor `WARNING (`.
    #[test]
    fn test_ansi_wrapped_q1_warning_becomes_q11_1_diagnostic() {
        let stderr = "\x1b[33mWARNING (crossref/refs.lua:128) Unable to resolve crossref @fig-nope\n\x1b[39m";
        let diags = classify_pandoc_stderr(stderr);

        assert_eq!(diags.len(), 1, "expected exactly one diagnostic");
        assert_eq!(diags[0].kind, DiagnosticKind::Warning);
        assert_eq!(diags[0].code.as_deref(), Some("Q-11-1"));
        assert!(
            diags[0]
                .title
                .contains("Unable to resolve crossref @fig-nope"),
            "expected the diagnostic to carry the warning message with ANSI codes \
             stripped, got: {}",
            diags[0].title
        );
        assert!(
            !diags[0].title.contains('\x1b'),
            "expected the diagnostic title to be free of raw ANSI escapes, got: {:?}",
            diags[0].title
        );
    }

    /// T10.6: empty stderr on a clean render produces zero diagnostics —
    /// no spurious noise.
    ///
    /// Revert hunk: a classifier that emits a diagnostic per line
    /// unconditionally (rather than filtering on the `[WARNING]` prefix)
    /// makes this RED, since an empty string still yields one empty-line
    /// "line" under some splitting strategies; more generally, feeding
    /// non-`[WARNING]` stderr through such a classifier would also
    /// incorrectly produce diagnostics.
    #[test]
    fn test_clean_stderr_produces_no_diagnostics() {
        let diags = classify_pandoc_stderr("");
        assert!(diags.is_empty(), "expected zero diagnostics, got {diags:?}");

        // Also: non-`[WARNING]` noise (the measured ~35KB init.lua dump
        // shape) must not be surfaced either.
        let diags = classify_pandoc_stderr("some/init/lua/source/dump/with/no/warning/marker\n");
        assert!(
            diags.is_empty(),
            "expected non-[WARNING] stderr to be dropped, got {diags:?}"
        );
    }

    /// T10.2: the nonzero-exit handler wraps every line of stderr
    /// verbatim into the returned error's displayed text — not merely a
    /// substring like "stack traceback", which would pass even for a
    /// truncated capture.
    ///
    /// Revert hunk: replacing the `.title` construction with a generic
    /// "pandoc failed" message (dropping `stderr` from the title) makes
    /// this RED, since `PipelineError`'s `Display` only ever surfaces
    /// `diagnostics[0].title`.
    #[test]
    fn test_nonzero_exit_wraps_stderr_verbatim() {
        let traceback = "lua: /share/filters/main.lua:735: attempt to index a nil value\n\
             stack traceback:\n\
             \t[C]: in function 'error'\n\
             \t/share/pandoc/datadir/init.lua:42: in function <init.lua:40>";

        let err = nonzero_exit_error(
            "pandoc-write",
            "exit status: 83",
            traceback,
            Path::new("/tmp/quarto-pandoc-input.json"),
        );

        let rendered = err.to_string();
        for line in traceback.lines() {
            assert!(
                rendered.contains(line),
                "expected rendered error to contain line {line:?} verbatim, got:\n{rendered}"
            );
        }
    }

    /// The `Q-20-3` error also names the retained temp JSON path, so a
    /// caller reading only the error text (not inspecting the filesystem)
    /// still knows where to look.
    #[test]
    fn test_nonzero_exit_error_names_retained_json_path() {
        let err = nonzero_exit_error(
            "pandoc-write",
            "exit status: 83",
            "boom",
            Path::new("/tmp/quarto-pandoc-input-abc123.json"),
        );
        assert!(
            err.to_string()
                .contains("/tmp/quarto-pandoc-input-abc123.json"),
            "expected the error to name the retained JSON path, got: {err}"
        );
    }
}
