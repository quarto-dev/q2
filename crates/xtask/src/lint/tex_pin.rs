//! Lint rule: the TinyTeX version pin agrees everywhere it is recorded.
//!
//! The TeX tests run against a pinned TinyTeX. The pin is recorded in three
//! places: the CI workflow's `TINYTEX_VERSION` env var (which installs an
//! exact release), the `TINYTEX_VERSION` constant in
//! `crates/xtask/src/dev_setup.rs`, and the setup section of
//! `dev-docs/tex.md` (the README of this pin; not under `resources/`, whose
//! files the `vendored-registry` rule requires a registry entry for).
//! Modeled on `pandoc_pin.rs`, but with the workflow as the authority and no
//! floor semantics: every location must equal the workflow's value exactly.
//! Typst and tectonic are not lint-pinned (typst's macOS leg installs it with
//! `brew install typst`), so this rule is a new precedent, not a copy.
//! Plan: `claude-notes/plans/2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md`.

use std::path::Path;

use anyhow::{Context, Result};

use super::Violation;

const RULE_NAME: &str = "tinytex-pin-agreement";

const WORKFLOW_REL: &str = ".github/workflows/test-suite.yml";
const DEV_SETUP_REL: &str = "crates/xtask/src/dev_setup.rs";
const DOCS_REL: &str = "dev-docs/tex.md";
const E2E_WORKFLOW_REL: &str = ".github/workflows/q2-preview-spa-e2e.yml";

/// Run the repo-level tinytex-pin-agreement check. `workspace_root` anchors
/// every file the rule reads, so tests can point it at a synthetic tree.
pub fn check(workspace_root: &Path) -> Result<Vec<Violation>> {
    let workflow_path = workspace_root.join(WORKFLOW_REL);
    let workflow = std::fs::read_to_string(&workflow_path)
        .with_context(|| format!("reading {}", workflow_path.display()))?;
    let Some((pin, pin_line)) = find_after(&workflow, "TINYTEX_VERSION:", '"', '"') else {
        return Ok(vec![violation(
            workflow_path,
            1,
            format!("could not find a `TINYTEX_VERSION: \"...\"` line in {WORKFLOW_REL}"),
            None,
        )]);
    };

    let mut violations = Vec::new();

    let dev_setup_path = workspace_root.join(DEV_SETUP_REL);
    let dev_setup = std::fs::read_to_string(&dev_setup_path)
        .with_context(|| format!("reading {}", dev_setup_path.display()))?;
    match find_after(&dev_setup, "TINYTEX_VERSION: &str =", '"', '"') {
        None => violations.push(violation(
            dev_setup_path,
            1,
            format!(
                "could not find a `TINYTEX_VERSION: &str = \"...\"` constant in {DEV_SETUP_REL}"
            ),
            None,
        )),
        Some((v, _)) if v == pin => {}
        Some((v, line)) => violations.push(violation(
            dev_setup_path,
            line,
            format!(
                "{DEV_SETUP_REL}'s TINYTEX_VERSION is {v:?}, but the workflow's at \
                 {WORKFLOW_REL}:{pin_line} is {pin:?}"
            ),
            Some(format!("Set TINYTEX_VERSION: &str = \"{pin}\"")),
        )),
    }

    let docs_path = workspace_root.join(DOCS_REL);
    let docs = std::fs::read_to_string(&docs_path)
        .with_context(|| format!("reading {}", docs_path.display()))?;
    match find_after(&docs, "TinyTeX version: ", '`', '`') {
        None => violations.push(violation(
            docs_path,
            1,
            format!("could not find a `TinyTeX version: \\`...\\`` line in {DOCS_REL}"),
            None,
        )),
        Some((v, _)) if v == pin => {}
        Some((v, line)) => violations.push(violation(
            docs_path,
            line,
            format!(
                "{DOCS_REL}'s recorded TinyTeX version is {v:?}, but the workflow's at \
                 {WORKFLOW_REL}:{pin_line} is {pin:?}"
            ),
            Some(format!("Set `TinyTeX version: \\`{pin}\\``")),
        )),
    }

    // The preview e2e workflow (plan 6.11) copies the pins and installs TeX
    // through the shared `setup-tex` action. TECTONIC_VERSION has no other
    // lint, so it is compared here too.
    let e2e_path = workspace_root.join(E2E_WORKFLOW_REL);
    let e2e = std::fs::read_to_string(&e2e_path)
        .with_context(|| format!("reading {}", e2e_path.display()))?;
    for key in ["TINYTEX_VERSION:", "TECTONIC_VERSION:"] {
        let name = key.trim_end_matches(':');
        let want = find_after(&workflow, key, '"', '"');
        let have = find_after(&e2e, key, '"', '"');
        match (want, have) {
            (Some((w, wline)), Some((h, _))) if w != h => violations.push(violation(
                e2e_path.clone(),
                find_after(&e2e, key, '"', '"').map_or(1, |(_, l)| l),
                format!(
                    "{E2E_WORKFLOW_REL}'s {name} is {h:?}, but the workflow's at \
                     {WORKFLOW_REL}:{wline} is {w:?}"
                ),
                Some(format!("Set {name}: \"{w}\"")),
            )),
            (Some(_), None) => violations.push(violation(
                e2e_path.clone(),
                1,
                format!("could not find a `{name}: \"...\"` line in {E2E_WORKFLOW_REL}"),
                None,
            )),
            _ => {}
        }
    }

    Ok(violations)
}

fn violation(
    file: std::path::PathBuf,
    line: usize,
    message: String,
    suggestion: Option<String>,
) -> Violation {
    Violation {
        file,
        line,
        column: 1,
        rule: RULE_NAME,
        message,
        suggestion,
    }
}

/// The first line containing `needle`, then the text between the next `open`
/// and `close` characters after it; with its 1-based line number. Skips lines
/// where `needle` has no delimited value after it (a `${VAR}` interpolation).
fn find_after(source: &str, needle: &str, open: char, close: char) -> Option<(String, usize)> {
    for (idx, line) in source.lines().enumerate() {
        let Some(pos) = line.find(needle) else {
            continue;
        };
        let rest = &line[pos + needle.len()..];
        let Some(start) = rest.find(open) else {
            continue;
        };
        let value = &rest[start + open.len_utf8()..];
        let Some(end) = value.find(close) else {
            continue;
        };
        return Some((value[..end].to_string(), idx + 1));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_tree(dir: &Path, workflow: &str, dev_setup: &str, docs: &str) {
        fs::create_dir_all(dir.join(".github/workflows")).unwrap();
        fs::write(
            dir.join(WORKFLOW_REL),
            format!("env:\n  TINYTEX_VERSION: \"{workflow}\"\n  TECTONIC_VERSION: \"0.17.0\"\n"),
        )
        .unwrap();
        write_e2e(dir, workflow, "0.17.0");
        fs::create_dir_all(dir.join("crates/xtask/src")).unwrap();
        fs::write(
            dir.join(DEV_SETUP_REL),
            format!("pub(crate) const TINYTEX_VERSION: &str = \"{dev_setup}\";\n"),
        )
        .unwrap();
        fs::create_dir_all(dir.join("dev-docs")).unwrap();
        fs::write(dir.join(DOCS_REL), format!("- TinyTeX version: `{docs}`\n")).unwrap();
    }

    fn write_e2e(dir: &Path, tinytex: &str, tectonic: &str) {
        fs::write(
            dir.join(E2E_WORKFLOW_REL),
            format!("env:\n  TINYTEX_VERSION: \"{tinytex}\"\n  TECTONIC_VERSION: \"{tectonic}\"\n"),
        )
        .unwrap();
    }

    /// Plan 6.11: the preview e2e workflow copies the pins (it installs TeX
    /// through the shared action), so a stale copy is flagged.
    #[test]
    fn stale_e2e_workflow_pins_are_flagged() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
        write_e2e(dir.path(), "v2026.10", "0.16.0");
        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("q2-preview-spa-e2e.yml")
                    && v.message.contains("TINYTEX_VERSION")),
            "{violations:?}"
        );
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("q2-preview-spa-e2e.yml")
                    && v.message.contains("TECTONIC_VERSION")),
            "{violations:?}"
        );
    }

    #[test]
    fn agreeing_pins_produce_no_violations() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
        let violations = check(dir.path()).unwrap();
        assert!(violations.is_empty(), "unexpected: {violations:?}");
    }

    #[test]
    fn stale_dev_setup_and_docs_are_each_flagged() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.10", "v2026.09");
        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("dev_setup.rs") && v.message.contains("v2026.10")),
            "{violations:?}"
        );
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("tex.md") && v.message.contains("v2026.09")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_missing_workflow_pin_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
        fs::write(dir.path().join(WORKFLOW_REL), "env:\n  OTHER: \"1\"\n").unwrap();
        let violations = check(dir.path()).unwrap();
        assert_eq!(violations.len(), 1);
        assert!(violations[0].message.contains("could not find"));
    }

    /// Positive-direction check against the real tree.
    #[test]
    fn real_tree_pins_agree() {
        let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let violations = check(&workspace_root).unwrap();
        assert!(violations.is_empty(), "unexpected: {violations:?}");
    }
}
