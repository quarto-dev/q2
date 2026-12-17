//! Plan 6.8b, phase 1: the wording of every success warning, from hand-built `Diagnostics`
//! values (no TeX needed).

use quarto_error_reporting::DiagnosticMessage;
use tinytex::Diagnostics;

use super::*;

const KEEP_HINT: &str = "latex-clean: false";

fn ctx(clean: bool) -> WarningContext {
    WarningContext { max_runs: 3, clean }
}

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

fn all(d: &Diagnostics, clean: bool) -> Vec<String> {
    success_warnings(d, &ctx(clean)).iter().map(shown).collect()
}

#[test]
fn a_clean_success_has_no_warnings() {
    assert!(all(&Diagnostics::default(), true).is_empty());
}

#[test]
fn every_warning_is_a_warning_without_a_code() {
    let mut d = Diagnostics::default();
    d.warnings = vec!["LaTeX Warning: x".into()];
    d.max_runs_reached = true;
    d.missing_hyphenation = vec!["hyph-xx".into()];
    d.bibliography_failed = Some("bibtex: boom".into());
    d.notices = vec!["fmtutil failed".into()];
    for w in success_warnings(&d, &ctx(true)) {
        assert!(w.code.is_none(), "{w:?}");
        assert_eq!(w.kind, quarto_error_reporting::DiagnosticKind::Warning);
    }
}

#[test]
fn crate_warnings_are_listed_verbatim_with_the_keep_hint() {
    let mut d = Diagnostics::default();
    d.warnings = vec![
        "LaTeX Warning: Reference `x' undefined".into(),
        "Package foo Warning: bar".into(),
    ];
    let out = all(&d, true);
    assert_eq!(out.len(), 2, "{out:?}");
    assert!(out[0].contains("Reference `x' undefined"), "{out:?}");
    assert!(out[1].contains("Package foo Warning: bar"), "{out:?}");
    assert!(out.iter().all(|s| s.contains(KEEP_HINT)), "{out:?}");
}

#[test]
fn the_keep_hint_is_dropped_when_the_log_is_already_kept() {
    let mut d = Diagnostics::default();
    d.warnings = vec!["LaTeX Warning: x".into()];
    let out = all(&d, false);
    assert!(!out[0].contains(KEEP_HINT), "{out:?}");
}

#[test]
fn missing_alt_text_names_the_images_and_points_to_fig_alt() {
    let mut d = Diagnostics::default();
    d.accessibility.missing_alt_text = vec!["a.png".into(), "b.png".into()];
    let out = all(&d, true);
    assert_eq!(out.len(), 1);
    assert!(
        out[0].contains("PDF accessibility: Missing alt text for image(s): a.png, b.png."),
        "{out:?}"
    );
    assert!(out[0].contains("fig-alt"), "{out:?}");
}

#[test]
fn missing_language_points_to_lang() {
    let mut d = Diagnostics::default();
    d.accessibility.missing_language = true;
    let out = all(&d, true);
    assert_eq!(out.len(), 1);
    assert!(
        out[0].contains("PDF accessibility: Document language not set."),
        "{out:?}"
    );
    assert!(out[0].contains("lang: en"), "{out:?}");
}

#[test]
fn other_accessibility_warnings_are_prefixed_one_each() {
    let mut d = Diagnostics::default();
    d.accessibility.other_warnings = vec!["tagpdf one".into(), "tagpdf two".into()];
    let out = all(&d, true);
    assert_eq!(out.len(), 2);
    assert!(out[0].contains("PDF accessibility: tagpdf one"), "{out:?}");
    assert!(out[1].contains("PDF accessibility: tagpdf two"), "{out:?}");
}

#[test]
fn hyphenation_lists_every_file_in_one_warning() {
    let mut d = Diagnostics::default();
    d.missing_hyphenation = vec!["a".into(), "b".into()];
    let out = all(&d, true);
    assert_eq!(out.len(), 1);
    assert!(
        out[0].contains("Possibly missing hyphenation file: 'a', 'b'."),
        "{out:?}"
    );
    assert!(out[0].contains(KEEP_HINT), "{out:?}");
}

#[test]
fn max_runs_prints_the_configured_value() {
    let mut d = Diagnostics::default();
    d.max_runs_reached = true;
    let out = all(&d, true);
    assert_eq!(out.len(), 1);
    assert!(
        out[0].contains("maximum number of runs (3) reached"),
        "{out:?}"
    );
}

#[test]
fn bibliography_failure_names_the_tool_line_and_hint() {
    let mut d = Diagnostics::default();
    d.bibliography_failed = Some("bibtex: I couldn't open style file\nsecond line".into());
    let out = all(&d, true);
    assert_eq!(out.len(), 1);
    assert!(
        out[0].contains("bibtex: I couldn't open style file"),
        "{out:?}"
    );
    assert!(!out[0].contains("second line"), "first line only: {out:?}");
    assert!(out[0].contains("citations may be unresolved"), "{out:?}");
    assert!(out[0].contains(KEEP_HINT), "{out:?}");
}

#[test]
fn notices_are_printed_as_warnings() {
    let mut d = Diagnostics::default();
    d.notices = vec!["fmtutil failed after the package update".into()];
    let out = all(&d, true);
    assert_eq!(out.len(), 1);
    assert!(
        out[0].contains("fmtutil failed after the package update"),
        "{out:?}"
    );
}

#[test]
fn the_order_is_fixed() {
    let mut d = Diagnostics::default();
    d.notices = vec!["NOTICE".into()];
    d.max_runs_reached = true;
    d.bibliography_failed = Some("BIB".into());
    d.missing_hyphenation = vec!["HYPH".into()];
    d.accessibility.missing_language = true;
    d.warnings = vec!["CRATE".into()];
    let joined = all(&d, true).join("\n--\n");
    let pos = |s: &str| joined.find(s).unwrap_or_else(|| panic!("{s} in {joined}"));
    let order = [
        "CRATE",
        "language not set",
        "HYPH",
        "BIB",
        "maximum number",
        "NOTICE",
    ];
    let positions: Vec<usize> = order.iter().map(|s| pos(s)).collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "{positions:?}\n{joined}"
    );
}
