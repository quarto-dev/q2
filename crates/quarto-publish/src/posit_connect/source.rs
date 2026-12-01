//! Source bundles (`--mode source`): what to upload so Connect can
//! render the project itself with q2.
//!
//! The file set is the project directory, filtered like rsconnect's
//! `listDeploymentFiles` / `ignoreBundleFiles` (`R/bundleFiles.R`):
//!
//! - always-ignored names at any depth: `.git`, `.svn`, `.quarto`,
//!   `renv`, `packrat`, `rsconnect`, `rsconnect-python`, `node_modules`,
//!   `.npm`, `__pycache__`, `app_cache`, `.Rproj.user`, `.Rhistory`,
//!   `.DS_Store`, `.gitignore`, `*.Rproj`, names starting or ending
//!   with `~`, and Python virtualenvs (a dir with `bin/python` or
//!   `Scripts/python.exe`);
//! - at the root: `manifest.json` (the bundle carries its own),
//!   `_publish.yml` (local deploy history), and `.env` (secrets do not
//!   belong in a bundle; use Connect's environment variables);
//! - the project's output dir (Connect renders it);
//! - exact names listed in a directory's `.rscignore` (rsconnect's
//!   per-directory ignore file; no wildcards), which is itself skipped.
//!
//! `_freeze/` is kept, so frozen computations are reused on the server.
//! Symlinked directories are not followed. Limits (rsconnect's
//! defaults): 10 000 files, 5 GiB.

use std::path::Path;

use crate::renderer::SourceInventory;

use super::requires::quarto_requires;

pub const MAX_FILES: usize = 10_000;
pub const MAX_BYTES: u64 = 5 * 1024 * 1024 * 1024;

const IGNORED_ANYWHERE: &[&str] = &[
    ".git",
    ".svn",
    ".quarto",
    "renv",
    "packrat",
    "rsconnect",
    "rsconnect-python",
    "node_modules",
    ".npm",
    "__pycache__",
    "app_cache",
    ".Rproj.user",
    ".Rhistory",
    ".DS_Store",
    ".gitignore",
    ".rscignore",
];
const IGNORED_AT_ROOT: &[&str] = &["manifest.json", "_publish.yml", "_publish.yaml", ".env"];

/// Everything a source bundle needs except the file checksums.
#[derive(Debug, Clone, PartialEq)]
pub struct SourcePlan {
    /// Project-relative, forward-slash, sorted.
    pub files: Vec<String>,
    pub bytes: u64,
    pub primary: String,
    pub content_category: Option<String>,
    pub quarto_version: String,
    pub engines: Vec<String>,
    pub requires: String,
}

/// Check that `inv` can be published as q2 source and work out the
/// bundle contents. Errors are user-facing.
pub fn plan_source_bundle(inv: &SourceInventory) -> Result<SourcePlan, String> {
    let major = inv
        .quarto_version
        .split('.')
        .next()
        .and_then(|m| m.parse::<u64>().ok())
        .unwrap_or(0);
    if major < 2 {
        return Err(format!(
            "this q2 reports version {}; Connect routes content by the major version of the \
             Quarto that wrote the manifest and would render it with Quarto 1. Use q2 2.0 or \
             newer for --mode source",
            inv.quarto_version
        ));
    }
    if !inv.has_config {
        return Err(
            "--mode source needs a project: Connect renders the bundle with `q2 render`, which \
             needs a _quarto.yml for a directory. Add a _quarto.yml (with quarto-required: \"^2\"), \
             or publish this document with --mode rendered"
                .to_string(),
        );
    }
    let requires = quarto_requires(inv.quarto_required.as_deref()).map_err(|e| e.0)?;

    let failed: Vec<&str> = inv
        .inputs
        .iter()
        .filter(|i| i.failed)
        .map(|i| i.path.as_str())
        .collect();
    if !failed.is_empty() {
        return Err(format!(
            "these files fail to profile, so Connect's render would fail too: {}. \
             Run `q2 render --dry-run` for details",
            failed.join(", ")
        ));
    }
    if inv.inputs.is_empty() {
        return Err("the project has no documents to render".to_string());
    }

    // An input with no engines is one Pass 1 could not decide without
    // loading an engine: guessing `markdown` would ship a manifest that
    // under-declares what Connect must install.
    let undecided: Vec<&str> = inv
        .inputs
        .iter()
        .filter(|i| i.engines.is_none())
        .map(|i| i.path.as_str())
        .collect();
    if !undecided.is_empty() {
        return Err(format!(
            "could not determine the engine of {} without running it; publish with \
             --mode rendered",
            undecided.join(", ")
        ));
    }
    let mut engines: Vec<String> = Vec::new();
    for e in inv.inputs.iter().flat_map(|i| i.engines.iter().flatten()) {
        if !engines.contains(e) {
            engines.push(e.clone());
        }
    }
    // Documents without executable code render with the markdown engine
    // (rsconnect's `quarto inspect` reports `markdown` for them).
    if engines.is_empty() {
        engines.push("markdown".to_string());
    }
    let unsupported: Vec<&str> = engines
        .iter()
        .map(String::as_str)
        .filter(|e| *e != "markdown")
        .collect();
    if !unsupported.is_empty() {
        return Err(format!(
            "--mode source does not support the {} engine(s) yet (only documents without \
             executable code); publish with --mode rendered",
            unsupported.join(", ")
        ));
    }

    let primary = ["index.qmd", "index.md", "index.ipynb"]
        .iter()
        .find(|p| inv.inputs.iter().any(|i| i.path == **p))
        .map(|p| p.to_string())
        .unwrap_or_else(|| inv.inputs[0].path.clone());

    let (files, bytes) = collect_source_files(&inv.project_dir, inv.output_dir.as_deref())?;

    Ok(SourcePlan {
        files,
        bytes,
        primary,
        content_category: matches!(inv.project_type.as_str(), "website" | "book")
            .then(|| "site".to_string()),
        quarto_version: inv.quarto_version.clone(),
        engines,
        requires,
    })
}

/// Walk `project_dir` with the ignore rules above. Returns sorted
/// forward-slash relative paths and their total size.
pub fn collect_source_files(
    project_dir: &Path,
    output_dir: Option<&str>,
) -> Result<(Vec<String>, u64), String> {
    let output_dir = output_dir
        .map(|o| o.trim_matches('/'))
        .filter(|o| !o.is_empty() && *o != ".");
    let mut files = Vec::new();
    let mut bytes = 0u64;
    let mut stack: Vec<(std::path::PathBuf, String)> =
        vec![(project_dir.to_path_buf(), String::new())];
    while let Some((dir, rel_dir)) = stack.pop() {
        let local_ignores = read_rscignore(&dir);
        let entries =
            std::fs::read_dir(&dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("reading {}: {e}", dir.display()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if rel_dir.is_empty() {
                name.clone()
            } else {
                format!("{rel_dir}/{name}")
            };
            if is_ignored(&name, rel_dir.is_empty(), &local_ignores)
                || output_dir.is_some_and(|o| rel == o)
            {
                continue;
            }
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|e| format!("reading {}: {e}", path.display()))?;
            if file_type.is_dir() {
                if !is_virtualenv(&path) {
                    stack.push((path, rel));
                }
            } else if file_type.is_file() || (file_type.is_symlink() && path.is_file()) {
                bytes += std::fs::metadata(&path)
                    .map_err(|e| format!("reading {}: {e}", path.display()))?
                    .len();
                files.push(rel);
                if files.len() > MAX_FILES {
                    return Err(format!(
                        "the project has more than {MAX_FILES} files to upload; list what to \
                         leave out in a .rscignore file"
                    ));
                }
                if bytes > MAX_BYTES {
                    return Err(
                        "the project is larger than 5 GiB; list what to leave out in a \
                         .rscignore file"
                            .to_string(),
                    );
                }
            }
        }
    }
    files.sort();
    Ok((files, bytes))
}

fn is_ignored(name: &str, at_root: bool, local: &[String]) -> bool {
    IGNORED_ANYWHERE.contains(&name)
        || (at_root && IGNORED_AT_ROOT.contains(&name))
        || name.ends_with(".Rproj")
        || name.starts_with('~')
        || name.ends_with('~')
        || local.iter().any(|l| l == name)
}

fn is_virtualenv(dir: &Path) -> bool {
    dir.join("bin").join("python").exists() || dir.join("Scripts").join("python.exe").exists()
}

fn read_rscignore(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(".rscignore"))
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| l.trim_end_matches('/').to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::SourceInput;
    use std::fs;

    fn touch(root: &Path, rel: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }

    fn inventory(dir: &Path) -> SourceInventory {
        SourceInventory {
            project_dir: dir.to_path_buf(),
            has_config: true,
            project_type: "website".into(),
            output_dir: Some("_site".into()),
            quarto_required: Some("^2".into()),
            quarto_version: "2.0.49".into(),
            inputs: vec![
                SourceInput {
                    path: "about.qmd".into(),
                    engines: Some(vec![]),
                    failed: false,
                },
                SourceInput {
                    path: "index.qmd".into(),
                    engines: Some(vec![]),
                    failed: false,
                },
            ],
        }
    }

    #[test]
    fn walk_applies_ignore_rules_and_keeps_freeze() {
        let t = tempfile::TempDir::new().unwrap();
        let d = t.path();
        for f in [
            "_quarto.yml",
            "index.qmd",
            "about.qmd",
            "_freeze/index/execute-results/html.json",
            "_extensions/x/_extension.yml",
            "images/a.png",
            "_site/index.html",
            ".quarto/cache/x",
            ".git/HEAD",
            "renv/activate.R",
            "renv.lock",
            "manifest.json",
            "_publish.yml",
            ".env",
            "sub/manifest.json",
            "proj.Rproj",
            "notes.md~",
            "venv/bin/python",
            "venv/lib/site.py",
            "data/big.csv",
            "data/keep.csv",
            "data/.rscignore",
        ] {
            touch(d, f);
        }
        fs::write(d.join("data/.rscignore"), "big.csv\n# comment\n").unwrap();
        let (files, bytes) = collect_source_files(d, Some("_site")).unwrap();
        assert_eq!(
            files,
            vec![
                "_extensions/x/_extension.yml",
                "_freeze/index/execute-results/html.json",
                "_quarto.yml",
                "about.qmd",
                "data/keep.csv",
                "images/a.png",
                "index.qmd",
                "renv.lock",
                "sub/manifest.json",
            ]
        );
        assert_eq!(bytes, files.len() as u64);
    }

    #[test]
    fn plan_for_a_markdown_website() {
        let t = tempfile::TempDir::new().unwrap();
        for f in ["_quarto.yml", "index.qmd", "about.qmd"] {
            touch(t.path(), f);
        }
        let plan = plan_source_bundle(&inventory(t.path())).unwrap();
        assert_eq!(plan.primary, "index.qmd");
        assert_eq!(plan.content_category.as_deref(), Some("site"));
        assert_eq!(plan.engines, vec!["markdown"]);
        assert_eq!(plan.requires, ">=2,<3");
        assert_eq!(plan.quarto_version, "2.0.49");
        assert_eq!(plan.files, vec!["_quarto.yml", "about.qmd", "index.qmd"]);
    }

    #[test]
    fn primary_falls_back_to_first_input_and_default_projects_have_no_category() {
        let t = tempfile::TempDir::new().unwrap();
        touch(t.path(), "report.qmd");
        let mut inv = inventory(t.path());
        inv.project_type = "default".into();
        inv.inputs = vec![SourceInput {
            path: "report.qmd".into(),
            engines: Some(vec![]),
            failed: false,
        }];
        let plan = plan_source_bundle(&inv).unwrap();
        assert_eq!(plan.primary, "report.qmd");
        assert_eq!(plan.content_category, None);
        assert_eq!(plan.engines, vec!["markdown"]);

        inv.inputs[0].engines = None;
        let err = plan_source_bundle(&inv).unwrap_err();
        assert!(
            err.contains("could not determine the engine of report.qmd"),
            "{err}"
        );
    }

    #[test]
    fn guards_refuse_with_actionable_messages() {
        let t = tempfile::TempDir::new().unwrap();
        let base = inventory(t.path());

        let mut inv = base.clone();
        inv.quarto_version = "0.48.0".into();
        assert!(plan_source_bundle(&inv).unwrap_err().contains("0.48.0"));

        let mut inv = base.clone();
        inv.has_config = false;
        assert!(
            plan_source_bundle(&inv)
                .unwrap_err()
                .contains("_quarto.yml")
        );

        let mut inv = base.clone();
        inv.quarto_required = Some("^1.4".into());
        assert!(
            plan_source_bundle(&inv)
                .unwrap_err()
                .contains("admits no Quarto 2")
        );

        let mut inv = base.clone();
        inv.inputs[1].failed = true;
        assert!(plan_source_bundle(&inv).unwrap_err().contains("index.qmd"));

        let mut inv = base.clone();
        inv.inputs[0].engines = Some(vec!["jupyter".into()]);
        let err = plan_source_bundle(&inv).unwrap_err();
        assert!(
            err.contains("jupyter") && err.contains("--mode rendered"),
            "{err}"
        );
    }
}
