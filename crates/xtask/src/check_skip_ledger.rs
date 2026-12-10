//! `cargo xtask check-skip-ledger <ledger>`: fail when a test skipped itself for a reason the
//! allowlist does not permit.
//!
//! Tests that cannot run record `gate=<id> <reason>` lines in the file named by
//! `QUARTO_SKIP_LEDGER` (see `quarto_test::skip_ledger`). CI runs this after nextest, with
//! `if: always()`, so a skip that would hide a lost TeX engine, network, or jupyter fails the
//! job instead. Only the `gate=` token is matched; the reason is free text for the human.
//!
//! A missing ledger file is an empty ledger: a run with no skips writes nothing.
//!
//! The allowlist (`.github/skip-ledger-allowlist.txt`) has one gate per line, `<id> <reason>`,
//! with `#` comments and blank lines. The reason is required: an allowed skip is a decision,
//! and the reason is where it is recorded. `--allowlist` may be given more than once, and the
//! gates of every list are allowed: CI's push and PR runs add
//! `.github/skip-ledger-allowlist-pr.txt`, which permits the `network` gate they close on
//! purpose (bd-eo2yetnp).

use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The default allowlist, relative to the repository root.
pub const DEFAULT_ALLOWLIST: &str = ".github/skip-ledger-allowlist.txt";

/// One ledger line the check refuses.
#[derive(Debug, PartialEq, Eq)]
pub struct Violation {
    /// 1-based line number in the ledger.
    pub line: usize,
    /// The offending ledger line.
    pub text: String,
    /// Why it is refused.
    pub why: String,
}

/// Parse the allowlist into `gate -> reason`.
pub fn parse_allowlist(text: &str) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (gate, reason) = match line.split_once(char::is_whitespace) {
            Some((g, r)) if !r.trim().is_empty() => (g, r.trim()),
            _ => bail!("line {}: `{line}` needs a reason after the gate id", i + 1),
        };
        if out.insert(gate.to_owned(), reason.to_owned()).is_some() {
            bail!("line {}: gate `{gate}` is listed twice", i + 1);
        }
    }
    Ok(out)
}

/// Parse several allowlists, each labeled for errors, into one `gate -> reason` map. A gate
/// listed in two of them is an error: each permitted skip has one recorded reason.
pub fn merge_allowlists(lists: &[(&str, &str)]) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (label, text) in lists {
        let parsed = parse_allowlist(text).with_context(|| format!("parse allowlist {label}"))?;
        for (gate, reason) in parsed {
            if out.contains_key(&gate) {
                bail!("gate `{gate}` of allowlist {label} is already in an earlier allowlist");
            }
            out.insert(gate, reason);
        }
    }
    Ok(out)
}

/// The ledger lines whose gate is not in `allow`, or that carry no `gate=` token.
pub fn check(ledger: &str, allow: &BTreeMap<String, String>) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, text) in ledger.lines().enumerate() {
        let why = match text.strip_prefix("gate=") {
            None => Some("no leading `gate=<id>` token".to_owned()),
            Some(rest) => {
                // The token ends at the first whitespace; the reason is never matched.
                let gate = rest.split(char::is_whitespace).next().unwrap_or("");
                if gate.is_empty() {
                    Some("empty gate id".to_owned())
                } else if allow.contains_key(gate) {
                    None
                } else {
                    Some(format!("gate `{gate}` is not on the allowlist"))
                }
            }
        };
        if let Some(why) = why {
            out.push(Violation {
                line: i + 1,
                text: text.to_owned(),
                why,
            });
        }
    }
    out
}

/// Read the files, check, print each violation, and fail if there is one.
pub fn run(ledger: &Path, allowlists: &[PathBuf]) -> Result<()> {
    let mut texts = Vec::new();
    for path in allowlists {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read allowlist {}", path.display()))?;
        texts.push((path.display().to_string(), text));
    }
    let labeled: Vec<(&str, &str)> = texts
        .iter()
        .map(|(l, t)| (l.as_str(), t.as_str()))
        .collect();
    let allow = merge_allowlists(&labeled)?;
    let allowlist_names = texts
        .iter()
        .map(|(l, _)| l.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let ledger_text = match std::fs::read_to_string(ledger) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("read ledger {}", ledger.display())),
    };
    let violations = check(&ledger_text, &allow);
    let total = ledger_text.lines().count();
    if violations.is_empty() {
        println!(
            "check-skip-ledger: {total} skip(s) recorded, all on the allowlist ({} gate(s) allowed)",
            allow.len()
        );
        return Ok(());
    }
    for v in &violations {
        eprintln!(
            "check-skip-ledger: line {}: {}\n    {}",
            v.line, v.why, v.text
        );
    }
    bail!(
        "{} of {total} recorded skip(s) are not on the allowlist ({})",
        violations.len(),
        allowlist_names
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow() -> BTreeMap<String, String> {
        parse_allowlist("# comment\n\nr-knitr  CI installs no R\nghostscript CI installs no gs\n")
            .unwrap()
    }

    #[test]
    fn the_allowlist_maps_each_gate_to_its_reason() {
        let a = allow();
        assert_eq!(a.len(), 2);
        assert_eq!(a["r-knitr"], "CI installs no R");
        assert_eq!(a["ghostscript"], "CI installs no gs");
    }

    #[test]
    fn an_allowlist_entry_without_a_reason_is_an_error() {
        assert!(parse_allowlist("r-knitr\n").is_err());
        assert!(parse_allowlist("r-knitr   \n").is_err());
    }

    #[test]
    fn a_duplicate_allowlist_entry_is_an_error() {
        assert!(parse_allowlist("a why\na again\n").is_err());
    }

    #[test]
    fn an_empty_ledger_passes() {
        assert!(check("", &allow()).is_empty());
    }

    #[test]
    fn allowed_gates_pass() {
        let ledger = "gate=r-knitr no Rscript at /usr/bin\ngate=ghostscript gs 10.2 missing\n";
        assert!(check(ledger, &allow()).is_empty());
    }

    #[test]
    fn a_gate_not_on_the_allowlist_fails_with_its_line_number() {
        let ledger = "gate=r-knitr fine\ngate=tex-engine no xelatex\n";
        let v = check(ledger, &allow());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].line, 2);
        assert!(v[0].text.contains("tex-engine"), "{v:?}");
    }

    #[test]
    fn only_the_gate_token_is_matched_not_the_reason() {
        // A reason that names an allowed gate must not let a disallowed gate through.
        let ledger = "gate=tex-engine skipped; see gate=r-knitr\n";
        assert_eq!(check(ledger, &allow()).len(), 1);
        // A gate that merely starts with an allowed id is a different gate.
        assert_eq!(check("gate=r-knitr-extra x\n", &allow()).len(), 1);
    }

    #[test]
    fn a_line_without_a_gate_token_fails() {
        for bad in ["SKIP: no R", "gate= empty", "  gate=r-knitr indented"] {
            assert_eq!(check(bad, &allow()).len(), 1, "{bad:?}");
        }
        // `gate= r-knitr` must not be read as the allowed gate `r-knitr`.
        let v = check("gate= r-knitr", &allow());
        assert_eq!(v[0].why, "empty gate id");
    }

    /// PR runs pass a second allowlist that permits only `network` (bd-eo2yetnp); the scheduled
    /// run passes the default one alone.
    #[test]
    fn gates_from_every_allowlist_are_allowed() {
        let a = merge_allowlists(&[
            ("base", "r-knitr CI installs no R\n"),
            ("pr", "network PR runs close the network\n"),
        ])
        .unwrap();
        assert!(check("gate=r-knitr x\ngate=network y\n", &a).is_empty());
    }

    #[test]
    fn a_gate_listed_in_two_allowlists_is_an_error() {
        let err = merge_allowlists(&[("base", "network why\n"), ("pr", "network again\n")])
            .unwrap_err()
            .to_string();
        assert!(err.contains("network") && err.contains("pr"), "{err}");
    }

    #[test]
    fn run_reads_every_allowlist_it_is_given() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        let base = dir.path().join("base.txt");
        let pr = dir.path().join("pr.txt");
        std::fs::write(&ledger, "gate=r-knitr x\ngate=network y\n").unwrap();
        std::fs::write(&base, "r-knitr CI installs no R\n").unwrap();
        std::fs::write(&pr, "network PR runs close the network\n").unwrap();
        assert!(run(&ledger, &[base.clone()]).is_err());
        assert!(run(&ledger, &[base, pr]).is_ok());
    }

    #[test]
    fn a_token_with_no_reason_is_still_a_valid_line() {
        assert!(check("gate=r-knitr\ngate=r-knitr \n", &allow()).is_empty());
    }
}
