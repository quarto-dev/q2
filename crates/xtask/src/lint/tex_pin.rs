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
//! The package repository (`TINYTEX_REPOSITORY`) is pinned the same way: the workflow is the
//! authority, the preview e2e workflow and the `Package repository:` line of `dev-docs/tex.md`
//! must equal it, and a redirector host is a violation. The fallback mirror
//! (`TINYTEX_FALLBACK_REPOSITORY`, used by `setup-tex` when the primary stalls; bd-eo2yetnp) is
//! pinned the same way, against a `Fallback package repository:` line, and must differ from the
//! primary.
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
            docs_path.clone(),
            1,
            format!("could not find a `TinyTeX version: \\`...\\`` line in {DOCS_REL}"),
            None,
        )),
        Some((v, _)) if v == pin => {}
        Some((v, line)) => violations.push(violation(
            docs_path.clone(),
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

    // The package repository `tlmgr` reads. A redirector (`mirror.ctan.org`) sends each run to a
    // different mirror, and one of them served a corrupt `ocgx2` that exited 0, leaving an
    // incomplete tree. The pin is one host, and every place that records it agrees.
    let sources = RepoSources {
        workflow: &workflow,
        workflow_path: &workflow_path,
        e2e: &e2e,
        e2e_path: &e2e_path,
        docs: &docs,
        docs_path: &docs_path,
    };
    let primary = check_repository(
        &sources,
        "TINYTEX_REPOSITORY",
        "Package repository: ",
        "package repository",
        &mut violations,
    );
    // The mirror `setup-tex` retries from when the primary stalls (bd-eo2yetnp), pinned the same
    // way. One on the primary's host is no fallback: a stalled host stalls it too, whatever the
    // path.
    let fallback = check_repository(
        &sources,
        "TINYTEX_FALLBACK_REPOSITORY",
        "Fallback package repository: ",
        "fallback package repository",
        &mut violations,
    );
    if let (Some((p, _)), Some((f, line))) = (primary, fallback)
        && host(&p) == host(&f)
    {
        let h = host(&p);
        violations.push(violation(
            workflow_path.clone(),
            line,
            format!(
                "{WORKFLOW_REL}'s TINYTEX_FALLBACK_REPOSITORY {f:?} is on the same host as \
                 TINYTEX_REPOSITORY ({h}), so it cannot stand in when that mirror stalls"
            ),
            Some("Pin a second mirror host (see dev-docs/tex.md)".to_string()),
        ));
    }

    Ok(violations)
}

/// The three files that record a repository pin, with their paths.
struct RepoSources<'a> {
    workflow: &'a str,
    workflow_path: &'a Path,
    e2e: &'a str,
    e2e_path: &'a Path,
    docs: &'a str,
    docs_path: &'a Path,
}

/// Check one repository pin: the workflow's `key` is present and not a redirector, and the e2e
/// workflow's `key` and the docs line starting with `docs_needle` equal it. Returns the
/// workflow's value and line.
fn check_repository(
    src: &RepoSources,
    key: &str,
    docs_needle: &str,
    docs_label: &str,
    violations: &mut Vec<Violation>,
) -> Option<(String, usize)> {
    let needle = format!("{key}:");
    let Some((repo, repo_line)) = find_after(src.workflow, &needle, '"', '"') else {
        violations.push(violation(
            src.workflow_path.to_path_buf(),
            1,
            format!("could not find a `{key}: \"...\"` line in {WORKFLOW_REL}"),
            None,
        ));
        return None;
    };
    if is_redirector(&repo) {
        violations.push(violation(
            src.workflow_path.to_path_buf(),
            repo_line,
            format!(
                "{WORKFLOW_REL}'s {key} {repo:?} is a redirector, which can serve a different \
                 mirror on each run"
            ),
            Some("Pin one mirror host (see dev-docs/tex.md)".to_string()),
        ));
    }
    match find_after(src.e2e, &needle, '"', '"') {
        None => violations.push(violation(
            src.e2e_path.to_path_buf(),
            1,
            format!("could not find a `{key}: \"...\"` line in {E2E_WORKFLOW_REL}"),
            None,
        )),
        Some((h, _)) if h == repo => {}
        Some((h, line)) => violations.push(violation(
            src.e2e_path.to_path_buf(),
            line,
            format!(
                "{E2E_WORKFLOW_REL}'s {key} is {h:?}, but the workflow's at \
                 {WORKFLOW_REL}:{repo_line} is {repo:?}"
            ),
            Some(format!("Set {key}: \"{repo}\"")),
        )),
    }
    let docs_key = docs_needle.trim_end();
    match find_after(src.docs, docs_needle, '`', '`') {
        None => violations.push(violation(
            src.docs_path.to_path_buf(),
            1,
            format!("could not find a `{docs_key} \\`...\\`` line in {DOCS_REL}"),
            None,
        )),
        Some((d, _)) if d == repo => {}
        Some((d, line)) => violations.push(violation(
            src.docs_path.to_path_buf(),
            line,
            format!(
                "{DOCS_REL}'s recorded {docs_label} is {d:?}, but the workflow's at \
                 {WORKFLOW_REL}:{repo_line} is {repo:?}"
            ),
            Some(format!("Set `{docs_key} \\`{repo}\\``")),
        )),
    }
    Some((repo, repo_line))
}

/// `url`'s host (with any non-default port), lowercased: host names compare
/// case-insensitively, and `:443`/`:80` name the same server as no port.
fn host(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
    let default_port = match scheme.to_ascii_lowercase().as_str() {
        "https" => ":443",
        "http" => ":80",
        _ => return host,
    };
    host.strip_suffix(default_port)
        .map_or(host.clone(), str::to_string)
}

/// Whether `url`'s host is a CTAN redirector.
fn is_redirector(url: &str) -> bool {
    matches!(host(url).as_str(), "mirror.ctan.org" | "mirrors.ctan.org")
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

    const REPO: &str = "https://mirror.example.edu/pub/CTAN/systems/texlive/tlnet";
    const FALLBACK: &str = "https://fallback.example.org/CTAN/systems/texlive/tlnet";

    fn write_tree(dir: &Path, workflow: &str, dev_setup: &str, docs: &str) {
        fs::create_dir_all(dir.join(".github/workflows")).unwrap();
        fs::write(
            dir.join(WORKFLOW_REL),
            format!(
                "env:\n  TINYTEX_VERSION: \"{workflow}\"\n  TECTONIC_VERSION: \"0.17.0\"\n  \
                 TINYTEX_REPOSITORY: \"{REPO}\"\n  \
                 TINYTEX_FALLBACK_REPOSITORY: \"{FALLBACK}\"\n"
            ),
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
        fs::write(
            dir.join(DOCS_REL),
            format!(
                "- TinyTeX version: `{docs}`\n- Package repository: `{REPO}` (pinned)\n\
                 - Fallback package repository: `{FALLBACK}`\n"
            ),
        )
        .unwrap();
    }

    /// Replace the repository recorded in the workflow, the e2e workflow, and the docs.
    fn write_repository(dir: &Path, workflow: &str, e2e: &str, docs: &str) {
        fs::write(
            dir.join(WORKFLOW_REL),
            format!(
                "env:\n  TINYTEX_VERSION: \"v2026.11\"\n  TECTONIC_VERSION: \"0.17.0\"\n  \
                 TINYTEX_REPOSITORY: \"{workflow}\"\n  \
                 TINYTEX_FALLBACK_REPOSITORY: \"{FALLBACK}\"\n"
            ),
        )
        .unwrap();
        fs::write(
            dir.join(E2E_WORKFLOW_REL),
            format!(
                "env:\n  TINYTEX_VERSION: \"v2026.11\"\n  TECTONIC_VERSION: \"0.17.0\"\n  \
                 TINYTEX_REPOSITORY: \"{e2e}\"\n  \
                 TINYTEX_FALLBACK_REPOSITORY: \"{FALLBACK}\"\n"
            ),
        )
        .unwrap();
        fs::write(
            dir.join(DOCS_REL),
            format!(
                "- TinyTeX version: `v2026.11`\n- Package repository: `{docs}` (pinned)\n\
                 - Fallback package repository: `{FALLBACK}`\n"
            ),
        )
        .unwrap();
    }

    fn write_e2e(dir: &Path, tinytex: &str, tectonic: &str) {
        fs::write(
            dir.join(E2E_WORKFLOW_REL),
            format!(
                "env:\n  TINYTEX_VERSION: \"{tinytex}\"\n  TECTONIC_VERSION: \"{tectonic}\"\n  \
                 TINYTEX_REPOSITORY: \"{REPO}\"\n  \
                 TINYTEX_FALLBACK_REPOSITORY: \"{FALLBACK}\"\n"
            ),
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

    /// The mirror is pinned to one host, and every place that records it agrees.
    #[test]
    fn a_stale_e2e_repository_is_flagged() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
        write_repository(dir.path(), REPO, "https://other.example.org/tlnet", REPO);
        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("q2-preview-spa-e2e.yml")
                    && v.message.contains("TINYTEX_REPOSITORY")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_stale_docs_repository_is_flagged() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
        write_repository(dir.path(), REPO, REPO, "https://other.example.org/tlnet");
        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("tex.md") && v.message.contains("repository")),
            "{violations:?}"
        );
    }

    /// A redirector hands each run a different mirror, one of which served a corrupt download
    /// that exited 0, so it must not be the pin.
    #[test]
    fn a_redirector_repository_is_flagged() {
        for host in ["mirror.ctan.org", "mirrors.ctan.org"] {
            let dir = tempfile::tempdir().unwrap();
            write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
            let url = format!("https://{host}/systems/texlive/tlnet");
            write_repository(dir.path(), &url, &url, &url);
            let violations = check(dir.path()).unwrap();
            assert!(
                violations.iter().any(|v| v.message.contains("redirector")),
                "{host}: {violations:?}"
            );
        }
    }

    #[test]
    fn a_missing_workflow_repository_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
        fs::write(
            dir.path().join(WORKFLOW_REL),
            "env:\n  TINYTEX_VERSION: \"v2026.11\"\n  TECTONIC_VERSION: \"0.17.0\"\n",
        )
        .unwrap();
        let violations = check(dir.path()).unwrap();
        assert!(
            violations
                .iter()
                .any(|v| v.message.contains("could not find")
                    && v.message.contains("TINYTEX_REPOSITORY")),
            "{violations:?}"
        );
    }

    /// Replace the fallback repository recorded in the workflow, the e2e workflow, and the docs
    /// (the primary stays `REPO` everywhere).
    fn write_fallback(dir: &Path, workflow: Option<&str>, e2e: &str, docs: &str) {
        let workflow_line = workflow
            .map(|w| format!("  TINYTEX_FALLBACK_REPOSITORY: \"{w}\"\n"))
            .unwrap_or_default();
        fs::write(
            dir.join(WORKFLOW_REL),
            format!(
                "env:\n  TINYTEX_VERSION: \"v2026.11\"\n  TECTONIC_VERSION: \"0.17.0\"\n  \
                 TINYTEX_REPOSITORY: \"{REPO}\"\n{workflow_line}"
            ),
        )
        .unwrap();
        fs::write(
            dir.join(E2E_WORKFLOW_REL),
            format!(
                "env:\n  TINYTEX_VERSION: \"v2026.11\"\n  TECTONIC_VERSION: \"0.17.0\"\n  \
                 TINYTEX_REPOSITORY: \"{REPO}\"\n  TINYTEX_FALLBACK_REPOSITORY: \"{e2e}\"\n"
            ),
        )
        .unwrap();
        fs::write(
            dir.join(DOCS_REL),
            format!(
                "- TinyTeX version: `v2026.11`\n- Package repository: `{REPO}` (pinned)\n\
                 - Fallback package repository: `{docs}`\n"
            ),
        )
        .unwrap();
    }

    fn fallback_violations(workflow: Option<&str>, e2e: &str, docs: &str) -> Vec<Violation> {
        let dir = tempfile::tempdir().unwrap();
        write_tree(dir.path(), "v2026.11", "v2026.11", "v2026.11");
        write_fallback(dir.path(), workflow, e2e, docs);
        check(dir.path()).unwrap()
    }

    /// The setup action falls back to a second pinned mirror when the primary stalls
    /// (bd-eo2yetnp), so the fallback is pinned the same way as the primary.
    #[test]
    fn a_missing_workflow_fallback_is_reported() {
        let violations = fallback_violations(None, FALLBACK, FALLBACK);
        assert!(
            violations
                .iter()
                .any(|v| v.message.contains("could not find")
                    && v.message.contains("TINYTEX_FALLBACK_REPOSITORY")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_stale_e2e_fallback_is_flagged() {
        let violations =
            fallback_violations(Some(FALLBACK), "https://other.example.org/t", FALLBACK);
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("q2-preview-spa-e2e.yml")
                    && v.message.contains("TINYTEX_FALLBACK_REPOSITORY")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_stale_docs_fallback_is_flagged() {
        let violations =
            fallback_violations(Some(FALLBACK), FALLBACK, "https://other.example.org/t");
        assert!(
            violations
                .iter()
                .any(|v| v.file.ends_with("tex.md") && v.message.contains("fallback")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_redirector_fallback_is_flagged() {
        let url = "https://mirror.ctan.org/systems/texlive/tlnet";
        let violations = fallback_violations(Some(url), url, url);
        assert!(
            violations
                .iter()
                .any(|v| v.message.contains("TINYTEX_FALLBACK_REPOSITORY")
                    && v.message.contains("redirector")),
            "{violations:?}"
        );
    }

    /// A fallback equal to the primary is no fallback: a stalled primary stalls it too.
    #[test]
    fn a_fallback_equal_to_the_primary_is_flagged() {
        let violations = fallback_violations(Some(REPO), REPO, REPO);
        assert!(
            violations
                .iter()
                .any(|v| v.message.contains("same host as TINYTEX_REPOSITORY")),
            "{violations:?}"
        );
    }

    /// Nor is another URL on the primary's host (a trailing slash, another path, other case).
    #[test]
    fn a_fallback_on_the_primary_host_is_flagged() {
        let same_host = "https://Mirror.Example.edu/pub/CTAN/systems/texlive/tlnet/";
        let violations = fallback_violations(Some(same_host), same_host, same_host);
        assert!(
            violations
                .iter()
                .any(|v| v.message.contains("same host as TINYTEX_REPOSITORY")),
            "{violations:?}"
        );
    }

    #[test]
    fn hosts_are_compared_without_path_or_case() {
        assert_eq!(
            host("https://Mirror.Example.edu/a/b/"),
            "mirror.example.edu"
        );
        assert_eq!(host("https://tlnet.yihui.org"), "tlnet.yihui.org");
        assert_eq!(host("http://h.example.org:8080/t"), "h.example.org:8080");
        assert_eq!(host("https://tlnet.yihui.org:443/"), "tlnet.yihui.org");
        assert_eq!(host("http://h.example.org:80/t"), "h.example.org");
        assert_eq!(host("http://h.example.org:443/t"), "h.example.org:443");
    }

    /// Positive-direction check against the real tree.
    #[test]
    fn real_tree_pins_agree() {
        let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let violations = check(&workspace_root).unwrap();
        assert!(violations.is_empty(), "unexpected: {violations:?}");
    }
}
