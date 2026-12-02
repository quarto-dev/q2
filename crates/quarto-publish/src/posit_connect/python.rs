//! Python details for Jupyter content in source bundles.
//!
//! `environment.python.requires` follows rsconnect
//! (`inst/resources/pyproject.py`, `detect_python_version_requirement`):
//! the first usable value of
//!
//! 1. `.python-version` — a bare version becomes a compatible-release
//!    pin on `X.Y` (`3.12` / `3.12.4` → `~=3.12.0`; `3` → `~=3.0`), a
//!    value with a PEP 440 operator is kept, `3.12.*` → `==3.12.*`;
//! 2. `pyproject.toml` `[project] requires-python`, as written;
//! 3. `setup.cfg` `[options] python_requires`, as written.
//!
//! Unusable values (implementation names such as `pypy@3.10`,
//! prereleases, garbage) are skipped, as rsconnect does.

use std::path::Path;

/// Detect the project's Python version requirement, if it declares one.
pub fn detect_python_requires(project_dir: &Path) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(project_dir.join(".python-version")) {
        let first = text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'));
        if let Some(r) = first.and_then(adapt_python_version) {
            return Some(r);
        }
    }
    if let Ok(text) = std::fs::read_to_string(project_dir.join("pyproject.toml"))
        && let Ok(doc) = text.parse::<toml::Table>()
        && let Some(r) = doc
            .get("project")
            .and_then(|p| p.get("requires-python"))
            .and_then(|r| r.as_str())
            .map(str::trim)
            .filter(|r| valid_specifier_set(r))
    {
        return Some(r.to_string());
    }
    if let Ok(text) = std::fs::read_to_string(project_dir.join("setup.cfg"))
        && let Some(r) = setup_cfg_python_requires(&text).filter(|r| valid_specifier_set(r))
    {
        return Some(r);
    }
    None
}

const OPERATORS: &[&str] = &["===", "==", "!=", "<=", ">=", "~=", "<", ">"];

/// rsconnect's `adapt_python_requires`, for `.python-version` values.
fn adapt_python_version(value: &str) -> Option<String> {
    let mut out = Vec::new();
    for c in value.split(',').map(str::trim) {
        if c.contains(['@', '-', '/']) || c.contains(['a', 'b']) || c.contains("rc") {
            return None;
        }
        if OPERATORS.iter().any(|op| c.starts_with(op)) {
            if !valid_specifier_set(c) {
                return None;
            }
            out.push(c.to_string());
            continue;
        }
        let parts: Vec<&str> = c.split('.').collect();
        if parts.is_empty()
            || parts.len() > 3
            || !parts
                .iter()
                .all(|p| *p == "*" || (!p.is_empty() && p.chars().all(|ch| ch.is_ascii_digit())))
        {
            return None;
        }
        if c.contains('*') {
            out.push(format!("=={c}"));
        } else {
            let mut base: Vec<&str> = parts.iter().take(2).copied().collect();
            base.push("0");
            out.push(format!("~={}", base.join(".")));
        }
    }
    (!out.is_empty()).then(|| out.join(","))
}

/// A loose check that `s` is a PEP 440 specifier set Connect can parse:
/// comma-separated `<op><version>` clauses.
fn valid_specifier_set(s: &str) -> bool {
    !s.is_empty()
        && s.split(',').map(str::trim).all(|c| {
            OPERATORS.iter().any(|op| {
                c.strip_prefix(op).is_some_and(|v| {
                    let v = v.trim();
                    !v.is_empty()
                        && v.split('.').all(|p| {
                            p == "*" || (!p.is_empty() && p.chars().all(|ch| ch.is_ascii_digit()))
                        })
                })
            })
        })
}

/// `python_requires` under `[options]` in a setup.cfg.
fn setup_cfg_python_requires(text: &str) -> Option<String> {
    let mut in_options = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_options = line == "[options]";
            continue;
        }
        if in_options
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "python_requires"
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// Parse `Python 3.12.4` (or a bare `3.12.4`) into `3.12.4`.
pub fn parse_python_version(output: &str) -> Option<String> {
    let v = output.trim().trim_start_matches("Python").trim();
    let parts: Vec<&str> = v.split('.').collect();
    (parts.len() >= 2
        && parts
            .iter()
            .take(3)
            .all(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty()))
    .then(|| parts.iter().take(3).copied().collect::<Vec<_>>().join("."))
}

/// Parse `pip 24.0 from /…` into `24.0`.
pub fn parse_pip_version(output: &str) -> Option<String> {
    output
        .split_whitespace()
        .nth(1)
        .filter(|_| output.trim_start().starts_with("pip "))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(files: &[(&str, &str)]) -> tempfile::TempDir {
        let t = tempfile::TempDir::new().unwrap();
        for (name, text) in files {
            std::fs::write(t.path().join(name), text).unwrap();
        }
        t
    }

    #[test]
    fn python_version_file_is_adapted_like_rsconnect() {
        assert_eq!(adapt_python_version("3.12").as_deref(), Some("~=3.12.0"));
        assert_eq!(adapt_python_version("3.12.4").as_deref(), Some("~=3.12.0"));
        assert_eq!(adapt_python_version("3").as_deref(), Some("~=3.0"));
        assert_eq!(adapt_python_version("3.12.*").as_deref(), Some("==3.12.*"));
        assert_eq!(
            adapt_python_version(">=3.10,<3.13").as_deref(),
            Some(">=3.10,<3.13")
        );
        assert_eq!(adapt_python_version("pypy@3.10"), None);
        assert_eq!(adapt_python_version("3.13.0rc1"), None);
        assert_eq!(adapt_python_version("cpython-3.12"), None);
    }

    #[test]
    fn detection_order_is_python_version_then_pyproject_then_setup_cfg() {
        let t = dir_with(&[
            (".python-version", "3.11\n"),
            ("pyproject.toml", "[project]\nrequires-python = \">=3.9\"\n"),
        ]);
        assert_eq!(
            detect_python_requires(t.path()).as_deref(),
            Some("~=3.11.0")
        );

        let t = dir_with(&[(
            "pyproject.toml",
            "[project]\nname = \"x\"\nrequires-python = \">=3.9\"\n",
        )]);
        assert_eq!(detect_python_requires(t.path()).as_deref(), Some(">=3.9"));

        let t = dir_with(&[(
            "setup.cfg",
            "[metadata]\nname = x\n[options]\npython_requires = >=3.8\n",
        )]);
        assert_eq!(detect_python_requires(t.path()).as_deref(), Some(">=3.8"));

        // An unusable .python-version falls through to pyproject.toml.
        let t = dir_with(&[
            (".python-version", "pypy@3.10\n"),
            (
                "pyproject.toml",
                "[project]\nrequires-python = \">=3.10\"\n",
            ),
        ]);
        assert_eq!(detect_python_requires(t.path()).as_deref(), Some(">=3.10"));

        assert_eq!(detect_python_requires(dir_with(&[]).path()), None);
    }

    #[test]
    fn interpreter_output_parsing() {
        assert_eq!(
            parse_python_version("Python 3.12.4\n").as_deref(),
            Some("3.12.4")
        );
        assert_eq!(parse_python_version("3.11.15").as_deref(), Some("3.11.15"));
        assert_eq!(parse_python_version("garbage"), None);
        assert_eq!(
            parse_pip_version("pip 24.0 from /usr/lib/python3/site-packages/pip (python 3.12)")
                .as_deref(),
            Some("24.0")
        );
        assert_eq!(parse_pip_version("No module named pip"), None);
    }
}
