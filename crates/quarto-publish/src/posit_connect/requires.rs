//! `environment.quarto.requires` for source bundles.
//!
//! Connect matches `requires` with **PEP 440** specifiers (comma-separated
//! clauses; `>= <= > < == != ~=`; prereleases excluded), while a project
//! declares its Quarto with **npm semver** in `quarto-required` (bd-gw8fmaz3:
//! `quarto-required: "^2"`). This module translates the simple npm forms
//! and falls back to `>=2,<3` for anything else — every range that admits
//! only 2.x is a subset of that, so the fallback never sends content to an
//! installation the project rejects on major version (it may pick an older
//! 2.x than a narrower range would).
//!
//! Avoid `~=2.0.N` in output: in PEP 440 that is `>=2.0.N,<2.1`, which q2's
//! release numbering (2.0.x, bumping the patch) would outgrow.

use quarto_util::quarto_required::classify_quarto_required;

/// Everything a 2.x project accepts.
pub const DEFAULT_REQUIRES: &str = ">=2,<3";

/// Why a project cannot be published as Quarto 2 source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotQuarto2(pub String);

/// The `requires` string for a project whose `_quarto.yml` declares
/// `quarto_required` (or nothing).
///
/// Errors when the range admits no 2.x at all (a Quarto 1 project):
/// Connect would route it to Quarto 1, which is not what a q2 source
/// publish means. A range that admits both majors, an invalid range, or
/// no declaration all yield [`DEFAULT_REQUIRES`] (q2 already warns about
/// those, Q-5-53…56).
pub fn quarto_requires(quarto_required: Option<&str>) -> Result<String, NotQuarto2> {
    let Some(range) = quarto_required else {
        return Ok(DEFAULT_REQUIRES.to_string());
    };
    let Ok(coverage) = classify_quarto_required(range) else {
        return Ok(DEFAULT_REQUIRES.to_string());
    };
    if !coverage.quarto2 {
        return Err(NotQuarto2(format!(
            "_quarto.yml declares quarto-required: \"{range}\", which admits no Quarto 2 \
             version; Connect would render it with Quarto 1. Use `--mode rendered`, or declare \
             quarto-required: \"^2\""
        )));
    }
    if !coverage.targets_quarto2_only() {
        return Ok(DEFAULT_REQUIRES.to_string());
    }
    Ok(npm_to_pep440(range).unwrap_or_else(|| DEFAULT_REQUIRES.to_string()))
}

/// Translate a single npm comparator set (no `||`, no hyphen ranges,
/// no prereleases) to PEP 440, or `None` when it uses anything else.
fn npm_to_pep440(range: &str) -> Option<String> {
    if range.contains("||") || range.contains(" - ") || range.contains('-') || range.contains('+') {
        return None;
    }
    // Glue detached operators to their versions: `>= 2.0` → `>=2.0`.
    let mut tokens: Vec<String> = Vec::new();
    for tok in range.split_whitespace() {
        match tokens.last_mut() {
            Some(prev) if is_bare_operator(prev) => prev.push_str(tok),
            _ => tokens.push(tok.to_string()),
        }
    }
    let mut clauses = Vec::new();
    for tok in &tokens {
        clauses.extend(translate_comparator(tok)?);
    }
    (!clauses.is_empty()).then(|| clauses.join(","))
}

fn is_bare_operator(tok: &str) -> bool {
    matches!(tok, ">=" | "<=" | ">" | "<" | "=" | "^" | "~")
}

/// `[major, minor?, patch?]`, `None` for wildcard components (`x`, `*`).
/// Trailing wildcards end the version (`2.x` = `[2]`).
fn parse_partial(v: &str) -> Option<Vec<u64>> {
    let v = v.strip_prefix('v').unwrap_or(v);
    let mut parts = Vec::new();
    for c in v.split('.') {
        if matches!(c, "x" | "X" | "*") {
            break;
        }
        parts.push(c.parse::<u64>().ok()?);
    }
    (!parts.is_empty() && parts.len() <= 3 && v.split('.').count() <= 3).then_some(parts)
}

fn dotted(parts: &[u64]) -> String {
    parts
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

/// Exclusive upper bound of a partial version (`2` → `3`, `2.1` → `2.2`).
fn bump(parts: &[u64]) -> String {
    let mut up = parts.to_vec();
    if up.len() > 2 {
        up.truncate(2);
    }
    *up.last_mut().unwrap() += 1;
    dotted(&up)
}

fn translate_comparator(tok: &str) -> Option<Vec<String>> {
    for op in [">=", "<=", ">", "<"] {
        if let Some(v) = tok.strip_prefix(op) {
            let parts = parse_partial(v)?;
            return Some(vec![format!("{op}{}", dotted(&parts))]);
        }
    }
    if let Some(v) = tok.strip_prefix('^') {
        let parts = parse_partial(v)?;
        // ^0.x has different semantics; q2 ranges are all ≥ 2.
        if parts[0] == 0 {
            return None;
        }
        return Some(vec![
            format!(">={}", dotted(&parts)),
            format!("<{}", parts[0] + 1),
        ]);
    }
    if let Some(v) = tok.strip_prefix('~') {
        let parts = parse_partial(v)?;
        let upper = if parts.len() == 1 {
            format!("{}", parts[0] + 1)
        } else {
            bump(&parts[..2])
        };
        return Some(vec![format!(">={}", dotted(&parts)), format!("<{upper}")]);
    }
    let v = tok.strip_prefix('=').unwrap_or(tok);
    let parts = parse_partial(v)?;
    if parts.len() == 3 {
        Some(vec![format!("=={}", dotted(&parts))])
    } else {
        Some(vec![
            format!(">={}", dotted(&parts)),
            format!("<{}", bump(&parts)),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(r: &str) -> String {
        quarto_requires(Some(r)).unwrap()
    }

    #[test]
    fn no_declaration_uses_the_default() {
        assert_eq!(quarto_requires(None).unwrap(), ">=2,<3");
    }

    #[test]
    fn caret_tilde_and_partials_translate() {
        assert_eq!(req("^2"), ">=2,<3");
        assert_eq!(req("^2.0.49"), ">=2.0.49,<3");
        assert_eq!(req("~2.1"), ">=2.1,<2.2");
        assert_eq!(req("~2"), ">=2,<3");
        assert_eq!(req("2.x"), ">=2,<3");
        assert_eq!(req("2"), ">=2,<3");
        assert_eq!(req("2.1.x"), ">=2.1,<2.2");
        assert_eq!(req("2.0.49"), "==2.0.49");
        assert_eq!(req("=2.0.49"), "==2.0.49");
    }

    #[test]
    fn comparator_sets_translate_with_detached_operators() {
        assert_eq!(req(">=2.0.49 <3"), ">=2.0.49,<3");
        assert_eq!(req(">= 2.0.49 < 3.0.0"), ">=2.0.49,<3.0.0");
    }

    #[test]
    fn complex_ranges_fall_back_to_the_default() {
        assert_eq!(req("^2.0.0 || ^2.5.0"), ">=2,<3");
        assert_eq!(req("2.0.0 - 2.9.0"), ">=2,<3");
        assert_eq!(req(">=2.0.0-alpha <3"), ">=2,<3");
    }

    #[test]
    fn ranges_admitting_both_majors_or_invalid_use_the_default() {
        assert_eq!(req(">=1.4"), ">=2,<3");
        assert_eq!(req("not a range"), ">=2,<3");
    }

    #[test]
    fn quarto1_only_ranges_are_refused() {
        let err = quarto_requires(Some("^1.4")).unwrap_err();
        assert!(
            err.0.contains("admits no Quarto 2") && err.0.contains("--mode rendered"),
            "{err:?}"
        );
    }
}
