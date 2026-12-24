//! `cargo xtask pandoc-resources-lag`: the staleness alarm for the Quarto 1
//! resources q2 vendors.
//!
//! `check` counts the commits on Quarto 1's `main` that touch the six vendored
//! paths since the commit q2 records, and reports a warning when the count is
//! above [`THRESHOLD`]. A warning is not a failure: `check` still succeeds.
//! `file` turns a warning into one labeled GitHub issue, updating it if it is
//! already open. The two are separate so that the job that reads Quarto 1 needs
//! no write permission. Only
//! `.github/workflows/pandoc-resources-pull-check.yml` calls them.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The Quarto 1 paths q2's vendored resources come from. A commit that touches
/// none of them does not make q2 stale.
pub const Q1_PATHS: [&str; 6] = [
    "src/resources/filters",
    "src/resources/pandoc/datadir",
    "src/resources/formats/typst/pandoc/quarto",
    "src/resources/formats/pdf/pandoc",
    "src/resources/formats/beamer/pandoc",
    "tests/unit-lua",
];

/// The alarm warns when the lag is above this many commits. The age of the
/// recorded commit is deliberately not a trigger.
pub const THRESHOLD: u64 = 10;

/// Label of the one issue a warning opens.
const LABEL: &str = "pandoc-resources-lag";
const ISSUE_TITLE: &str = "Vendored Quarto 1 resources are behind quarto-cli";
const Q1_URL: &str = "https://github.com/quarto-dev/quarto-cli";

#[derive(clap::Subcommand)]
pub enum Action {
    /// Measure the lag. Succeeds whether or not it warns.
    Check {
        /// The Quarto 1 commit to count from. Defaults to the one the
        /// `quarto-pandoc-resources` subtree records in its `PINS.toml`.
        #[arg(long)]
        recorded: Option<String>,
        /// Repository to clone (blobless, no checkout).
        #[arg(long, default_value = Q1_URL)]
        q1_url: String,
        /// Write the report as JSON here.
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Open or update the issue for a warning report written by `check`.
    /// Needs `gh` with `issues: write` (set `GH_REPO` outside a checkout).
    File {
        #[arg(long)]
        report: PathBuf,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub recorded: String,
    pub head: String,
    pub lag: u64,
    pub warn: bool,
    /// State of the check on the shared repo's `import-dry-run` workflow.
    pub import_dry_run: String,
}

/// Runs `gh`; a trait so tests can stand in for GitHub.
pub trait Gh {
    fn run(&mut self, args: &[&str]) -> Result<String>;
}

struct RealGh;

impl Gh for RealGh {
    fn run(&mut self, args: &[&str]) -> Result<String> {
        output(Command::new("gh").args(args))
    }
}

pub fn run(action: Action) -> Result<()> {
    match action {
        Action::Check {
            recorded,
            q1_url,
            report,
        } => {
            let recorded = match recorded {
                Some(commit) => commit,
                None => recorded_commit(&crate::pull_extension_subtree::subtree_root()?)?,
            };
            let result = check(&q1_url, &recorded)?;
            println!("{}", summary(&result));
            if let Some(path) = report {
                std::fs::write(&path, serde_json::to_string(&result)?)
                    .with_context(|| format!("writing {}", path.display()))?;
            }
            write_actions_files(&result)
        }
        Action::File { report } => {
            let text = std::fs::read_to_string(&report)
                .with_context(|| format!("reading {}", report.display()))?;
            file_issue(&mut RealGh, &serde_json::from_str(&text)?)
        }
    }
}

/// The Quarto 1 commit the subtree's `PINS.toml` records.
pub fn recorded_commit(root: &Path) -> Result<String> {
    let path = root
        .join(crate::pull_pandoc_resources::PREFIX)
        .join("PINS.toml");
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let pins: toml::Table = text
        .parse()
        .with_context(|| format!("parsing {}", path.display()))?;
    pins.get("quarto-cli")
        .and_then(|q| q.get("commit"))
        .and_then(|c| c.as_str())
        .map(str::to_string)
        .context("PINS.toml has no quarto-cli.commit")
}

/// Clone `q1_url` without blobs and measure how far `recorded` is behind it.
pub fn check(q1_url: &str, recorded: &str) -> Result<Report> {
    let dir = tempfile::tempdir()?;
    let q1 = dir.path().join("q1");
    // Blobless: counting needs only commits and trees. `--no-checkout` skips
    // the working tree, which would fetch the blobs again.
    output(
        Command::new("git")
            .args(["clone", "--quiet", "--filter=blob:none", "--no-checkout"])
            .arg(q1_url)
            .arg(&q1),
    )?;
    let git = |args: &[&str]| output(Command::new("git").arg("-C").arg(&q1).args(args));
    // `origin/HEAD` is the upstream default branch, `main` for quarto-cli.
    let head = git(&["rev-parse", "origin/HEAD"])?;
    let range = format!("{recorded}..{head}");
    let mut args = vec!["rev-list", "--count", range.as_str(), "--"];
    args.extend(Q1_PATHS);
    let lag: u64 = git(&args)?.parse().context("rev-list --count output")?;
    Ok(Report {
        recorded: recorded.to_string(),
        head,
        lag,
        warn: lag > THRESHOLD,
        import_dry_run: "skipped: quarto-pandoc-resources is not public yet".to_string(),
    })
}

/// Open the labeled issue for a warning, or update the open one.
pub fn file_issue(gh: &mut dyn Gh, report: &Report) -> Result<()> {
    if !report.warn {
        return Ok(());
    }
    // `--force` creates the label or updates it; `issue create --label` fails
    // on a label that does not exist.
    gh.run(&[
        "label",
        "create",
        LABEL,
        "--force",
        "--color",
        "FBCA04",
        "--description",
        "Vendored Quarto 1 resources are stale",
    ])?;
    let open = gh.run(&[
        "issue", "list", "--label", LABEL, "--state", "open", "--json", "number", "--limit", "1",
    ])?;
    let open: Vec<serde_json::Value> =
        serde_json::from_str(&open).context("parsing `gh issue list`")?;
    let body = issue_body(report);
    match open.first().and_then(|issue| issue["number"].as_u64()) {
        Some(number) => gh.run(&["issue", "edit", &number.to_string(), "--body", &body])?,
        None => gh.run(&[
            "issue",
            "create",
            "--title",
            ISSUE_TITLE,
            "--label",
            LABEL,
            "--body",
            &body,
        ])?,
    };
    Ok(())
}

fn issue_body(report: &Report) -> String {
    let paths: String = Q1_PATHS.iter().map(|p| format!("- `{p}`\n")).collect();
    format!(
        "{}\n\nPaths counted:\n\n{paths}\nImport the changes from {Q1_URL}/compare/{}...{}. \
         Also check that the scheduled import workflow of the shared repository is still enabled: \
         GitHub disables schedules after 60 days without activity.\n\n\
         This issue is updated by `.github/workflows/pandoc-resources-pull-check.yml`; \
         close it after the import.",
        summary(report),
        report.recorded,
        report.head
    )
}

fn summary(report: &Report) -> String {
    let verdict = if report.warn { "WARNING" } else { "ok" };
    format!(
        "{verdict}: {} commit(s) on quarto-cli main touch the vendored paths since {} (threshold: more than {THRESHOLD}).\nquarto-cli main: {}\nimport-dry-run check: {}",
        report.lag, report.recorded, report.head, report.import_dry_run
    )
}

/// Pass the result to the workflow: the step summary, and the outputs the
/// issue-filing job reads.
fn write_actions_files(report: &Report) -> Result<()> {
    let append = |var: &str, text: String| -> Result<()> {
        if let Some(path) = std::env::var_os(var) {
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(Path::new(&path))
                .with_context(|| format!("opening ${var}"))?;
            writeln!(file, "{text}")?;
        }
        Ok(())
    };
    append("GITHUB_STEP_SUMMARY", summary(report))?;
    append(
        "GITHUB_OUTPUT",
        format!(
            "warn={}\nreport={}",
            report.warn,
            serde_json::to_string(report)?
        ),
    )
}

fn output(command: &mut Command) -> Result<String> {
    let out = command
        .output()
        .with_context(|| format!("starting {command:?}"))?;
    if !out.status.success() {
        bail!(
            "{command:?} failed ({}):\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn git(repo: &Path, args: &[&str]) -> String {
        output(
            Command::new("git")
                .arg("-C")
                .arg(repo)
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.com",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.autocrlf=false",
                ])
                .args(args)
                // A frozen base far older than any "stale by age" window.
                .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
                .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00Z"),
        )
        .unwrap()
    }

    fn commit(repo: &Path, file: &str, content: &str) {
        let path = repo.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", file]);
    }

    /// A stand-in for quarto-cli with one commit, and that commit's sha.
    fn fixture() -> (TempDir, String) {
        let dir = TempDir::new().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        commit(dir.path(), "README.md", "base");
        let base = git(dir.path(), &["rev-parse", "HEAD"]);
        (dir, base)
    }

    fn check_fixture(dir: &TempDir, base: &str) -> Report {
        check(dir.path().to_str().unwrap(), base).unwrap()
    }

    fn commit_to_filters(dir: &TempDir, count: u64) {
        for i in 0..count {
            commit(dir.path(), "src/resources/filters/main.lua", &i.to_string());
        }
    }

    #[test]
    fn counts_each_vendored_path_and_nothing_else() {
        let (dir, base) = fixture();
        for path in Q1_PATHS {
            commit(dir.path(), &format!("{path}/file"), "x");
        }
        for path in [
            "src/resources/formats/typst/pandoc/other",
            "src/resources/formats/html/pandoc/file",
            "tests/docs/file",
        ] {
            commit(dir.path(), path, "x");
        }
        let report = check_fixture(&dir, &base);
        assert_eq!(report.lag, 6);
        assert_eq!(report.head, git(dir.path(), &["rev-parse", "HEAD"]));
    }

    #[test]
    fn silent_with_no_lag_however_old_the_base() {
        let (dir, base) = fixture();
        let report = check_fixture(&dir, &base);
        assert_eq!((report.lag, report.warn), (0, false));
    }

    #[test]
    fn silent_at_the_threshold_and_warns_above_it() {
        let (dir, base) = fixture();
        commit_to_filters(&dir, THRESHOLD);
        let report = check_fixture(&dir, &base);
        assert_eq!((report.lag, report.warn), (10, false));

        commit(dir.path(), "tests/unit-lua/a.test.lua", "x");
        let report = check_fixture(&dir, &base);
        assert_eq!((report.lag, report.warn), (11, true));
    }

    #[test]
    fn an_unknown_recorded_commit_is_an_error() {
        let (dir, _) = fixture();
        let unknown = "0123456789012345678901234567890123456789";
        assert!(check(dir.path().to_str().unwrap(), unknown).is_err());
    }

    #[test]
    fn import_dry_run_check_is_skipped_until_the_repo_is_public() {
        let (dir, base) = fixture();
        let report = check_fixture(&dir, &base);
        assert!(report.import_dry_run.starts_with("skipped"), "{report:?}");
        assert!(!report.warn);
    }

    /// GitHub as far as `file_issue` sees it: a label set and open issues.
    #[derive(Default)]
    struct FakeGh {
        labels: Vec<String>,
        issues: Vec<String>,
        edits: usize,
    }

    impl Gh for FakeGh {
        fn run(&mut self, args: &[&str]) -> Result<String> {
            let value = |flag: &str| {
                let at = args.iter().position(|a| *a == flag).unwrap();
                args[at + 1].to_string()
            };
            match (args[0], args[1]) {
                ("label", "create") => {
                    assert!(args.contains(&"--force"));
                    self.labels.push(args[2].to_string());
                    Ok(String::new())
                }
                ("issue", "list") => Ok(if self.issues.is_empty() {
                    "[]".into()
                } else {
                    r#"[{"number":1}]"#.into()
                }),
                ("issue", "create") => {
                    assert!(self.labels.contains(&value("--label")));
                    self.issues.push(value("--body"));
                    Ok(String::new())
                }
                ("issue", "edit") => {
                    assert_eq!(args[2], "1");
                    self.issues[0] = value("--body");
                    self.edits += 1;
                    Ok(String::new())
                }
                other => panic!("unexpected gh call {other:?}"),
            }
        }
    }

    fn report(lag: u64) -> Report {
        Report {
            recorded: "base".into(),
            head: "head".into(),
            lag,
            warn: lag > THRESHOLD,
            import_dry_run: "skipped".into(),
        }
    }

    #[test]
    fn a_warning_opens_one_issue_and_the_next_run_updates_it() {
        let mut gh = FakeGh::default();
        file_issue(&mut gh, &report(11)).unwrap();
        file_issue(&mut gh, &report(12)).unwrap();
        assert_eq!((gh.issues.len(), gh.edits), (1, 1));
        assert!(gh.issues[0].contains("12 commit(s)"), "{}", gh.issues[0]);
    }

    #[test]
    fn no_warning_touches_nothing() {
        let mut gh = FakeGh::default();
        file_issue(&mut gh, &report(10)).unwrap();
        assert!(gh.labels.is_empty() && gh.issues.is_empty());
    }

    #[test]
    fn the_recorded_commit_comes_from_the_subtree_pins() {
        let dir = TempDir::new().unwrap();
        let pins = dir.path().join(crate::pull_pandoc_resources::PREFIX);
        std::fs::create_dir_all(&pins).unwrap();
        std::fs::write(
            pins.join("PINS.toml"),
            "schema = 1\n[quarto-cli]\ncommit = \"abc\"\n",
        )
        .unwrap();
        assert_eq!(recorded_commit(dir.path()).unwrap(), "abc");
    }
}
