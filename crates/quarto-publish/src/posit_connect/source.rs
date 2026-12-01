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
    /// Set when the content uses the `jupyter` engine.
    pub python: Option<SourcePython>,
    /// Set when the content uses the `knitr` engine (from `renv.lock`).
    pub r: Option<super::renv::RDependencies>,
    /// Bundle-only file contents (see [`super::bundle::Overrides`]).
    pub overrides: super::bundle::Overrides,
}

/// What the manifest's `python` and `environment.python` say.
#[derive(Debug, Clone, PartialEq)]
pub struct SourcePython {
    pub version: String,
    pub pip_version: Option<String>,
    /// The dependency file in the bundle (`requirements.txt`).
    pub package_file: String,
    pub requires: Option<String>,
}

/// The dependency file Connect installs from for Jupyter content.
pub const REQUIREMENTS_FILE: &str = "requirements.txt";

/// The lockfile R dependencies come from for knitr content.
pub const RENV_LOCK_FILE: &str = "renv.lock";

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
        .filter(|e| !matches!(*e, "markdown" | "jupyter" | "knitr"))
        .collect();
    if !unsupported.is_empty() {
        return Err(format!(
            "--mode source does not support the {} engine(s) (markdown, jupyter and knitr only); \
             publish with --mode rendered",
            unsupported.join(", ")
        ));
    }

    let primary = ["index.qmd", "index.md", "index.ipynb"]
        .iter()
        .find(|p| inv.inputs.iter().any(|i| i.path == **p))
        .map(|p| p.to_string())
        .unwrap_or_else(|| inv.inputs[0].path.clone());

    let (files, bytes) = collect_source_files(&inv.project_dir, inv.output_dir.as_deref())?;
    let python = if engines.iter().any(|e| e == "jupyter") {
        Some(plan_python(inv, &files)?)
    } else {
        None
    };
    let mut overrides = super::bundle::Overrides::new();
    let r = if engines.iter().any(|e| e == "knitr") {
        Some(plan_r(inv, &files, &mut overrides)?)
    } else {
        None
    };

    Ok(SourcePlan {
        files,
        bytes,
        primary,
        content_category: matches!(inv.project_type.as_str(), "website" | "book")
            .then(|| "site".to_string()),
        quarto_version: inv.quarto_version.clone(),
        engines,
        requires,
        python,
        r,
        overrides,
    })
}

/// knitr content: Connect provisions R and installs the manifest's
/// `packages`, which come from the project's `renv.lock` (q2 never
/// snapshots the library itself). An `.Rprofile` that activates renv is
/// neutralized in the bundle, as rsconnect does: `renv/` is not shipped.
fn plan_r(
    inv: &SourceInventory,
    files: &[String],
    overrides: &mut super::bundle::Overrides,
) -> Result<super::renv::RDependencies, String> {
    let knitr_python = inv
        .inputs
        .iter()
        .flat_map(|i| &i.languages)
        .any(|(lang, engine)| engine == "knitr" && lang == "python");
    if knitr_python {
        return Err(
            "--mode source does not support Python chunks run by knitr (reticulate) yet; \
             publish with --mode rendered"
                .to_string(),
        );
    }
    if !files.iter().any(|f| f == RENV_LOCK_FILE) {
        return Err(format!(
            "this project uses knitr, so Connect needs an {RENV_LOCK_FILE} at the project root \
             pinning its R packages (run renv::init() or renv::snapshot() in the project). \
             q2 does not snapshot your library for you"
        ));
    }
    let text = std::fs::read_to_string(inv.project_dir.join(RENV_LOCK_FILE))
        .map_err(|e| format!("reading {RENV_LOCK_FILE}: {e}"))?;
    let deps = super::renv::dependencies_from_lockfile(&text)?;
    if files.iter().any(|f| f == ".Rprofile")
        && let Ok(rprofile) = std::fs::read_to_string(inv.project_dir.join(".Rprofile"))
        && let Some(neutral) = super::renv::neutralize_rprofile(&rprofile)
    {
        overrides.insert(".Rprofile".to_string(), neutral.into_bytes());
    }
    Ok(deps)
}

/// Jupyter content: Connect builds a virtualenv from `requirements.txt`
/// (adding `jupyter` itself) and registers its kernel, for Python only.
/// The local render's Python decides which version Connect provisions.
/// (Working assumption, plan §2b.4: q2 on Connect finds that venv's
/// `jupyter` on the PATH.)
fn plan_python(inv: &SourceInventory, files: &[String]) -> Result<SourcePython, String> {
    let mut other_languages: Vec<String> = inv
        .inputs
        .iter()
        .flat_map(|i| &i.languages)
        .filter(|(lang, engine)| engine == "jupyter" && lang != "python")
        .map(|(lang, _)| lang.clone())
        .collect();
    other_languages.sort();
    other_languages.dedup();
    if !other_languages.is_empty() {
        return Err(format!(
            "--mode source supports Jupyter content in Python only (Connect provisions Python \
             environments); this project runs {} through Jupyter. Publish with --mode rendered",
            other_languages.join(", ")
        ));
    }
    if !files.iter().any(|f| f == REQUIREMENTS_FILE) {
        return Err(format!(
            "this project uses Jupyter, so Connect needs a {REQUIREMENTS_FILE} at the project \
             root listing the Python packages it imports (for example, run \
             `pip freeze > {REQUIREMENTS_FILE}` in the environment you render with). q2 does not \
             snapshot your environment for you"
        ));
    }
    let local = inv.python.as_ref().ok_or_else(|| {
        "this project uses Jupyter, but no local Python Jupyter kernel was found, so the Python \
         version for Connect is unknown. Install one (`python3 -m pip install jupyter`), or \
         activate the environment you render with"
            .to_string()
    })?;
    Ok(SourcePython {
        version: local.version.clone(),
        pip_version: local.pip_version.clone(),
        package_file: REQUIREMENTS_FILE.to_string(),
        requires: super::python::detect_python_requires(&inv.project_dir),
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
            python: None,
            inputs: vec![
                SourceInput {
                    path: "about.qmd".into(),
                    engines: Some(vec![]),
                    languages: vec![],
                    failed: false,
                },
                SourceInput {
                    path: "index.qmd".into(),
                    engines: Some(vec![]),
                    languages: vec![],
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
            languages: vec![],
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
        inv.inputs[0].engines = Some(vec!["julia".into()]);
        let err = plan_source_bundle(&inv).unwrap_err();
        assert!(
            err.contains("julia") && err.contains("--mode rendered"),
            "{err}"
        );
    }

    const LOCK: &str = r#"{"R": {"Version": "4.5.2", "Repositories": [{"Name": "CRAN", "URL": "https://cloud.r-project.org"}]},
      "Packages": {
        "knitr": {"Package": "knitr", "Version": "1.50", "Source": "Repository", "Repository": "CRAN"},
        "rmarkdown": {"Package": "rmarkdown", "Version": "2.30", "Source": "Repository", "Repository": "CRAN"},
        "jsonlite": {"Package": "jsonlite", "Version": "2.0.0", "Source": "Repository", "Repository": "CRAN"}}}"#;

    fn knitr_inventory(dir: &Path) -> SourceInventory {
        let mut inv = inventory(dir);
        inv.inputs[1].engines = Some(vec!["knitr".into()]);
        inv.inputs[1].languages = vec![("r".into(), "knitr".into())];
        inv
    }

    #[test]
    fn knitr_plan_reads_renv_lock_and_neutralizes_rprofile() {
        let t = tempfile::TempDir::new().unwrap();
        for f in ["_quarto.yml", "index.qmd", "about.qmd", "renv/activate.R"] {
            touch(t.path(), f);
        }
        fs::write(t.path().join("renv.lock"), LOCK).unwrap();
        fs::write(t.path().join(".Rprofile"), "source(\"renv/activate.R\")\n").unwrap();
        let plan = plan_source_bundle(&knitr_inventory(t.path())).unwrap();
        assert_eq!(plan.engines, vec!["knitr"]);
        let r = plan.r.unwrap();
        assert_eq!(r.r_version, "4.5.2");
        assert_eq!(r.packages["knitr"].source, "CRAN");
        assert!(plan.files.contains(&"renv.lock".to_string()));
        assert!(!plan.files.iter().any(|f| f.starts_with("renv/")));
        assert!(
            String::from_utf8(plan.overrides[".Rprofile"].clone())
                .unwrap()
                .starts_with("# Line commented out by q2 publish")
        );
    }

    #[test]
    fn knitr_guards() {
        let t = tempfile::TempDir::new().unwrap();
        for f in ["_quarto.yml", "index.qmd", "about.qmd"] {
            touch(t.path(), f);
        }
        let err = plan_source_bundle(&knitr_inventory(t.path())).unwrap_err();
        assert!(
            err.contains("renv.lock") && err.contains("renv::snapshot()"),
            "{err}"
        );

        fs::write(t.path().join("renv.lock"), LOCK).unwrap();
        let mut inv = knitr_inventory(t.path());
        inv.inputs[1]
            .languages
            .push(("python".into(), "knitr".into()));
        assert!(plan_source_bundle(&inv).unwrap_err().contains("reticulate"));
    }

    fn jupyter_inventory(dir: &Path) -> SourceInventory {
        let mut inv = inventory(dir);
        inv.inputs[1].engines = Some(vec!["jupyter".into()]);
        inv.inputs[1].languages = vec![("python".into(), "jupyter".into())];
        inv.python = Some(crate::renderer::PythonEnvironment {
            version: "3.12.4".into(),
            pip_version: Some("24.0".into()),
        });
        inv
    }

    #[test]
    fn jupyter_plan_records_python_and_requirements() {
        let t = tempfile::TempDir::new().unwrap();
        for f in ["_quarto.yml", "index.qmd", "about.qmd", "requirements.txt"] {
            touch(t.path(), f);
        }
        fs::write(t.path().join(".python-version"), "3.12\n").unwrap();
        let plan = plan_source_bundle(&jupyter_inventory(t.path())).unwrap();
        assert_eq!(plan.engines, vec!["jupyter"]);
        assert_eq!(
            plan.python,
            Some(SourcePython {
                version: "3.12.4".into(),
                pip_version: Some("24.0".into()),
                package_file: "requirements.txt".into(),
                requires: Some("~=3.12.0".into()),
            })
        );
        assert!(plan.files.contains(&"requirements.txt".to_string()));
        assert!(plan.files.contains(&".python-version".to_string()));
    }

    #[test]
    fn jupyter_guards() {
        let t = tempfile::TempDir::new().unwrap();
        for f in ["_quarto.yml", "index.qmd", "about.qmd"] {
            touch(t.path(), f);
        }
        let err = plan_source_bundle(&jupyter_inventory(t.path())).unwrap_err();
        assert!(
            err.contains("requirements.txt") && err.contains("pip freeze"),
            "{err}"
        );

        touch(t.path(), "requirements.txt");
        let mut inv = jupyter_inventory(t.path());
        inv.python = None;
        assert!(
            plan_source_bundle(&inv)
                .unwrap_err()
                .contains("no local Python Jupyter kernel")
        );

        let mut inv = jupyter_inventory(t.path());
        inv.inputs[1]
            .languages
            .push(("julia".into(), "jupyter".into()));
        let err = plan_source_bundle(&inv).unwrap_err();
        assert!(
            err.contains("Python only") && err.contains("julia"),
            "{err}"
        );
    }
}
