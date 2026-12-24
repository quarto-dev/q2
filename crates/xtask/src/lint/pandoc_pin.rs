//! Lint rule: the pandoc version pin agrees everywhere it's recorded.
//!
//! The Pandoc-hybrid docx/pptx leg pins a specific pandoc version
//! (`PANDOC_PIN` in `crates/quarto-core/src/pandoc_filters/mod.rs`), but
//! that number is *recorded* independently in four places: the two CI
//! workflows' `PANDOC_VERSION` env var (which installs an exact release),
//! `crates/xtask/src/dev_setup.rs`'s advisory `PANDOC_HYBRID_MIN_VERSION`
//! constant, and the `[pandoc]` table of `dev-docs/pandoc-resources-pins.toml`. Nothing
//! reconciled these before this rule — a routine `PANDOC_VERSION` bump in CI
//! could silently drift from the floor the Pandoc-hybrid `L`-tier tests
//! actually require, or vice versa.
//!
//! `PANDOC_PIN` is the authority; every other location must equal it
//! exactly (not merely "at least").

use std::path::Path;

use anyhow::Result;

use super::Violation;

const RULE_NAME: &str = "pandoc-pin-agreement";

const MOD_RS_REL: &str = "crates/quarto-core/src/pandoc_filters/mod.rs";
const DEV_SETUP_REL: &str = "crates/xtask/src/dev_setup.rs";
const PINS_REL: &str = "dev-docs/pandoc-resources-pins.toml";
const WORKFLOW_RELS: &[&str] = &[
    ".github/workflows/test-suite.yml",
    ".github/workflows/ts-test-suite.yml",
];

/// Run the repo-level pandoc-pin-agreement check.
///
/// `workspace_root` anchors every file this rule reads, so tests can point
/// it at a synthetic tree instead of the real one.
pub fn check(workspace_root: &Path) -> Result<Vec<Violation>> {
    let mod_rs_path = workspace_root.join(MOD_RS_REL);
    let mod_rs = match read(&mod_rs_path) {
        Ok(text) => text,
        Err(violation) => return Ok(vec![violation]),
    };
    let Some((pin, pin_line)) = find_quoted_const(&mod_rs, "PANDOC_PIN") else {
        return Ok(vec![Violation {
            file: mod_rs_path,
            line: 1,
            column: 1,
            rule: RULE_NAME,
            message: "could not find a `PANDOC_PIN: &str = \"...\"` constant".to_string(),
            suggestion: None,
        }]);
    };

    let mut violations = Vec::new();

    for workflow_rel in WORKFLOW_RELS {
        let path = workspace_root.join(workflow_rel);
        let content = match read(&path) {
            Ok(text) => text,
            Err(violation) => {
                violations.push(violation);
                continue;
            }
        };
        match find_quoted_const(&content, "PANDOC_VERSION") {
            None => violations.push(Violation {
                file: path,
                line: 1,
                column: 1,
                rule: RULE_NAME,
                message: format!(
                    "could not find a `PANDOC_VERSION: \"...\"` line in {workflow_rel}"
                ),
                suggestion: None,
            }),
            Some((version, _)) if version == pin => {}
            Some((version, line)) => violations.push(Violation {
                file: path,
                line,
                column: 1,
                rule: RULE_NAME,
                message: format!(
                    "{workflow_rel}'s PANDOC_VERSION is {version:?}, but PANDOC_PIN at \
                     {MOD_RS_REL}:{pin_line} is {pin:?}"
                ),
                suggestion: Some(format!("Set PANDOC_VERSION: \"{pin}\"")),
            }),
        }
    }

    let dev_setup_path = workspace_root.join(DEV_SETUP_REL);
    match read(&dev_setup_path) {
        Err(violation) => violations.push(violation),
        Ok(dev_setup) => match find_tuple_const(&dev_setup, "PANDOC_HYBRID_MIN_VERSION") {
            None => violations.push(Violation {
                file: dev_setup_path,
                line: 1,
                column: 1,
                rule: RULE_NAME,
                message: format!(
                    "could not find a `PANDOC_HYBRID_MIN_VERSION: (u32, u32) = (...)` constant in \
                 {DEV_SETUP_REL}"
                ),
                suggestion: None,
            }),
            // The tuple is a (major, minor) floor; the pin may carry a patch
            // level (`3.12.1`), which the floor deliberately does not record.
            Some((major, minor, _)) if pin_major_minor(&pin) == format!("{major}.{minor}") => {}
            Some((major, minor, line)) => violations.push(Violation {
                file: dev_setup_path,
                line,
                column: 1,
                rule: RULE_NAME,
                message: format!(
                    "{DEV_SETUP_REL}'s PANDOC_HYBRID_MIN_VERSION is ({major}, {minor}), but \
                 PANDOC_PIN at {MOD_RS_REL}:{pin_line} is {pin:?}"
                ),
                suggestion: Some(format!(
                    "Set PANDOC_HYBRID_MIN_VERSION: (u32, u32) = ({}, {})",
                    pin.split('.').next().unwrap_or(""),
                    pin.split('.').nth(1).unwrap_or("")
                )),
            }),
        },
    }

    let pins_path = workspace_root.join(PINS_REL);
    match read(&pins_path) {
        Err(violation) => violations.push(violation),
        Ok(pins) => match find_pins_pandoc_version(&pins) {
            None => violations.push(Violation {
                file: pins_path,
                line: 1,
                column: 1,
                rule: RULE_NAME,
                message: format!("could not find `version` under [pandoc] in {PINS_REL}"),
                suggestion: None,
            }),
            Some((version, _)) if version == pin => {}
            Some((version, line)) => violations.push(Violation {
                file: pins_path,
                line,
                column: 1,
                rule: RULE_NAME,
                message: format!(
                    "{PINS_REL}'s pandoc version is {version:?}, but PANDOC_PIN at \
                     {MOD_RS_REL}:{pin_line} is {pin:?}"
                ),
                suggestion: Some(format!("Set [pandoc] version = \"{pin}\"")),
            }),
        },
    }

    Ok(violations)
}

/// A file's text, or a violation naming the file when it cannot be read, so
/// that one missing file does not hide the other lints.
fn read(path: &Path) -> std::result::Result<String, Violation> {
    std::fs::read_to_string(path).map_err(|e| Violation {
        file: path.to_path_buf(),
        line: 1,
        column: 1,
        rule: RULE_NAME,
        message: format!("cannot read {}: {e}", path.display()),
        suggestion: None,
    })
}

/// Finds the first line naming `name` immediately followed (on that same
/// line) by a `"..."`-quoted value — matches both a Rust
/// `const {name}: &str = "..."` declaration and a YAML `{name}: "..."` env
/// entry — and returns the quoted value plus its 1-based line number.
/// Skips (rather than bailing on) a line that names `name` but has no
/// quoted value on it, e.g. a later `${name}` shell interpolation.
fn find_quoted_const(source: &str, name: &str) -> Option<(String, usize)> {
    for (idx, line) in source.lines().enumerate() {
        let Some(name_pos) = line.find(name) else {
            continue;
        };
        let rest = &line[name_pos + name.len()..];
        let Some(quote_start) = rest.find('"') else {
            continue;
        };
        let quote_rest = &rest[quote_start + 1..];
        let Some(quote_end) = quote_rest.find('"') else {
            continue;
        };
        return Some((quote_rest[..quote_end].to_string(), idx + 1));
    }
    None
}

/// Finds `{name}: (u32, u32) = (MAJOR, MINOR)` and returns the parsed tuple
/// plus its 1-based line number.
fn find_tuple_const(source: &str, name: &str) -> Option<(u32, u32, usize)> {
    let needle = format!("{name}: (u32, u32) = (");
    for (idx, line) in source.lines().enumerate() {
        let Some(pos) = line.find(&needle) else {
            continue;
        };
        let rest = &line[pos + needle.len()..];
        let end = rest.find(')')?;
        let mut parts = rest[..end].split(',').map(str::trim);
        let major: u32 = parts.next()?.parse().ok()?;
        let minor: u32 = parts.next()?.parse().ok()?;
        return Some((major, minor, idx + 1));
    }
    None
}

/// Finds `version = "X.Y"` in the `[pandoc]` table of the pins file, with its
/// 1-based line number.
fn find_pins_pandoc_version(source: &str) -> Option<(String, usize)> {
    let mut in_pandoc = false;
    for (idx, line) in source.lines().enumerate() {
        if line.starts_with('[') {
            in_pandoc = line.trim_end() == "[pandoc]";
        } else if in_pandoc && line.starts_with("version") {
            let value = line.split('"').nth(1)?;
            return Some((value.to_string(), idx + 1));
        }
    }
    None
}

/// `major.minor` of a version pin (`"3.12.1"` → `"3.12"`, `"3.11"` → `"3.11"`).
fn pin_major_minor(pin: &str) -> String {
    pin.split('.').take(2).collect::<Vec<_>>().join(".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_tree(
        dir: &Path,
        pin: &str,
        workflow_version: &str,
        dev_setup_floor: &str,
        pins_version: &str,
    ) {
        fs::create_dir_all(dir.join("crates/quarto-core/src/pandoc_filters")).unwrap();
        fs::write(
            dir.join(MOD_RS_REL),
            format!("pub const PANDOC_PIN: &str = \"{pin}\";\n"),
        )
        .unwrap();

        fs::create_dir_all(dir.join(".github/workflows")).unwrap();
        for workflow_rel in WORKFLOW_RELS {
            fs::write(
                dir.join(workflow_rel),
                format!("env:\n  PANDOC_VERSION: \"{workflow_version}\"\n"),
            )
            .unwrap();
        }

        fs::create_dir_all(dir.join("crates/xtask/src")).unwrap();
        let (major, minor) = dev_setup_floor.split_once('.').unwrap();
        fs::write(
            dir.join(DEV_SETUP_REL),
            format!("const PANDOC_HYBRID_MIN_VERSION: (u32, u32) = ({major}, {minor});\n"),
        )
        .unwrap();

        fs::create_dir_all(dir.join("dev-docs")).unwrap();
        fs::write(
            dir.join(PINS_REL),
            format!("[subtree]\ncommit = \"x\"\n\n[pandoc]\nversion = \"{pins_version}\"\n"),
        )
        .unwrap();
    }

    /// T7.4: all four values agreeing produces zero violations.
    #[test]
    fn test_pandoc_pin_agrees_everywhere() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "3.10", "3.10", "3.10", "3.10");

        let violations = check(dir.path()).unwrap();
        assert!(
            violations.is_empty(),
            "unexpected violations: {violations:?}"
        );
    }

    /// T7.4 revert hunk: reverting a CI workflow's `PANDOC_VERSION` back to
    /// an older value makes this RED.
    #[test]
    fn test_stale_workflow_version_is_flagged() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "3.10", "3.8.3", "3.10", "3.10");

        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("test-suite.yml") && v.message.contains("3.8.3")),
            "expected a violation naming the stale workflow version: {violations:?}"
        );
    }

    /// Any one of the four values changed independently is flagged —
    /// exercises the dev-setup and pins-file arms specifically.
    #[test]
    fn test_stale_dev_setup_floor_and_pins_are_each_flagged() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "3.10", "3.10", "3.6", "3.9");

        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("dev_setup.rs") && v.message.contains("(3, 6)")),
            "expected a violation naming the stale dev_setup.rs floor: {violations:?}"
        );
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("pandoc-resources-pins.toml")
                    && v.message.contains("\"3.9\"")),
            "expected a violation naming the stale pins version: {violations:?}"
        );
    }

    /// A patch-level pin (`3.12.1`) agrees with a `(3, 12)` floor: the floor
    /// records only major.minor. Exact-pin locations must still match the
    /// full patch version.
    #[test]
    fn test_patch_level_pin_matches_major_minor_floor() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "3.12.1", "3.12.1", "3.12", "3.12.1");
        let violations = check(dir.path()).unwrap();
        assert!(
            violations.is_empty(),
            "unexpected violations: {violations:?}"
        );

        write_tree(dir.path(), "3.12.1", "3.12", "3.11", "3.12.1");
        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("test-suite.yml") && v.message.contains("\"3.12\"")),
            "a workflow pinned to 3.12 must not satisfy a 3.12.1 pin: {violations:?}"
        );
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("dev_setup.rs") && v.message.contains("(3, 11)")),
            "a (3, 11) floor must not satisfy a 3.12.1 pin: {violations:?}"
        );
    }

    /// Positive-direction check against the real tree — the tests above
    /// prove the rule discriminates; this proves the real tree is clean.
    #[test]
    fn test_real_tree_pins_agree() {
        let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let violations = check(&workspace_root).unwrap();
        assert!(
            violations.is_empty(),
            "unexpected violations: {violations:?}"
        );
    }

    /// A missing file is a violation that names it, not an error that stops
    /// the other lints.
    #[test]
    fn test_missing_files_are_violations() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "3.10", "3.10", "3.10", "3.10");
        fs::remove_file(dir.path().join(PINS_REL)).unwrap();
        fs::remove_file(dir.path().join(DEV_SETUP_REL)).unwrap();

        let violations = check(dir.path()).unwrap();
        for name in ["pandoc-resources-pins.toml", "dev_setup.rs"] {
            assert!(
                violations.iter().any(|v| v.file.ends_with(name)),
                "{name}: {violations:?}"
            );
        }
    }
}
