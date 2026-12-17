//! R dependencies for knitr content in source bundles, from `renv.lock`.
//!
//! Connect turns a manifest's `packages` into a `packrat.lock` and
//! installs from it (`src/connect/manifest/convert.go`:
//! `buildPackratPackage`, `buildRepos`). Per package it reads only:
//!
//! - `Source` — the repository *name* (`CRAN`, `RSPM`, …), or `github` /
//!   `gitlab` / `bitbucket` for packages installed from a git host;
//! - `Repository` — that repository's URL (may be empty: Connect then
//!   tries every repository it knows);
//! - `description.{Package, Version}`, `description.{Depends, Imports,
//!   LinkingTo}` (dependency edges among the manifest's packages), and
//!   the `Remote*` / `Github*` fields of git-hosted packages.
//!
//! An `renv.lock` has all of that, so q2 builds the section without
//! running R. rsconnect produces the same shape
//! (`R/bundlePackageRenv.R`, `standardizeRenvPackage`), but resolves
//! repository URLs with `available.packages()` and reads full
//! DESCRIPTIONs from the installed library; here the URL comes from the
//! lockfile's own `R.Repositories`, and `Requirements` stands in for
//! `Imports` when the lockfile does not carry DESCRIPTION fields.
//!
//! Not supported (refused with a message): Bioconductor packages, and
//! packages installed from a local source or of unknown origin — Connect
//! cannot reinstall those from the manifest.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Packages q2's knitr engine itself loads; a lockfile must pin them.
pub const REQUIRED_PACKAGES: &[&str] = &["knitr", "rmarkdown", "jsonlite"];

/// One `packages` entry of a manifest (rsconnect's field casing; Connect
/// matches JSON keys case-insensitively).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestPackage {
    #[serde(rename = "Source")]
    pub source: String,
    #[serde(rename = "Repository")]
    pub repository: String,
    pub description: BTreeMap<String, String>,
}

/// What a lockfile contributes to a manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RDependencies {
    /// `R.Version` (manifest `platform`).
    pub r_version: String,
    /// `environment.r.requires`: `~=X.Y.0` (rsconnect's rule).
    pub requires: String,
    pub packages: BTreeMap<String, ManifestPackage>,
}

/// Lockfile fields that are bookkeeping, not DESCRIPTION fields.
const NON_DESCRIPTION_FIELDS: &[&str] = &["Source", "Repository", "Hash", "Requirements"];

/// Convert an `renv.lock`. Errors are user-facing.
pub fn dependencies_from_lockfile(text: &str) -> Result<RDependencies, String> {
    let lock: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("renv.lock is not valid JSON: {e}"))?;
    let r_version = lock
        .pointer("/R/Version")
        .and_then(|v| v.as_str())
        .ok_or("renv.lock has no R.Version")?
        .to_string();
    let repos: BTreeMap<String, String> = lock
        .pointer("/R/Repositories")
        .and_then(|v| v.as_array())
        .map(|rs| {
            rs.iter()
                .filter_map(|r| {
                    Some((
                        r.get("Name")?.as_str()?.to_string(),
                        r.get("URL")?.as_str()?.trim_end_matches('/').to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let records = lock
        .get("Packages")
        .and_then(|v| v.as_object())
        .ok_or("renv.lock has no Packages")?;

    let mut packages = BTreeMap::new();
    let mut unsupported: Vec<String> = Vec::new();
    for (name, record) in records {
        match convert_package(name, record, &repos) {
            Ok(p) => {
                packages.insert(name.clone(), p);
            }
            Err(why) => unsupported.push(format!("{name} ({why})")),
        }
    }
    if !unsupported.is_empty() {
        return Err(format!(
            "Connect cannot install these packages from renv.lock: {}. Install them from a \
             package repository (CRAN, Posit Package Manager) or a git host, then run \
             renv::snapshot()",
            unsupported.join(", ")
        ));
    }
    let missing: Vec<&str> = REQUIRED_PACKAGES
        .iter()
        .copied()
        .filter(|p| !packages.contains_key(*p))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "renv.lock does not include {}, which q2 needs to run knitr on Connect. Install \
             them in the project library and run renv::snapshot()",
            missing.join(", ")
        ));
    }
    let requires = r_requires(&r_version)
        .ok_or_else(|| format!("renv.lock has an unusable R.Version \"{r_version}\""))?;
    Ok(RDependencies {
        r_version,
        requires,
        packages,
    })
}

fn convert_package(
    name: &str,
    record: &serde_json::Value,
    repos: &BTreeMap<String, String>,
) -> Result<ManifestPackage, String> {
    let field = |k: &str| record.get(k).and_then(|v| v.as_str());
    let source = field("Source").unwrap_or("unknown");
    let (source, repository) = match source {
        "Repository" => {
            let repo = field("Repository").ok_or("no Repository recorded")?;
            (
                repo.to_string(),
                repos.get(repo).cloned().unwrap_or_default(),
            )
        }
        "GitHub" | "GitLab" | "Bitbucket" => (source.to_ascii_lowercase(), String::new()),
        "Bioconductor" => return Err("Bioconductor is not supported yet".to_string()),
        "Local" => return Err("installed from a local source".to_string()),
        other => return Err(format!("source \"{other}\"")),
    };

    let mut description = BTreeMap::new();
    if let Some(obj) = record.as_object() {
        for (k, v) in obj {
            if NON_DESCRIPTION_FIELDS.contains(&k.as_str()) {
                continue;
            }
            match v {
                serde_json::Value::String(s) => {
                    description.insert(k.clone(), s.clone());
                }
                // Newer lockfiles store some DESCRIPTION fields as arrays.
                serde_json::Value::Array(items) => {
                    let parts: Vec<&str> = items.iter().filter_map(|i| i.as_str()).collect();
                    if !parts.is_empty() {
                        description.insert(k.clone(), parts.join(", "));
                    }
                }
                _ => {}
            }
        }
    }
    description
        .entry("Package".to_string())
        .or_insert_with(|| name.to_string());
    if !description.contains_key("Version") {
        return Err("no Version recorded".to_string());
    }
    let has_edges = ["Depends", "Imports", "LinkingTo"]
        .iter()
        .any(|k| description.contains_key(*k));
    if !has_edges && let Some(reqs) = record.get("Requirements").and_then(|r| r.as_array()) {
        let reqs: Vec<&str> = reqs.iter().filter_map(|r| r.as_str()).collect();
        if !reqs.is_empty() {
            description.insert("Imports".to_string(), reqs.join(", "));
        }
    }
    // pak records `RemoteType: standard` for plain repository installs;
    // rsconnect drops those Remote* fields so Connect does not treat the
    // package as git-hosted.
    if description.get("RemoteType").map(String::as_str) == Some("standard") {
        description.retain(|k, _| !k.starts_with("Remote"));
    }
    Ok(ManifestPackage {
        source,
        repository,
        description,
    })
}

/// `4.5.2` → `~=4.5.0` (rsconnect: the R version from renv.lock pinned
/// to its minor series).
fn r_requires(version: &str) -> Option<String> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    Some(format!("~={major}.{minor}.0"))
}

/// rsconnect's `.Rprofile` treatment: lines that activate renv or
/// packrat would fail on Connect (the `renv/` and `packrat/` dirs are not
/// shipped) and are commented out in the bundled copy. Returns `None`
/// when nothing needs changing.
pub fn neutralize_rprofile(text: &str) -> Option<String> {
    let mut changed = false;
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            let t = line.trim_start();
            let activates = !t.starts_with('#')
                && ((t.contains("source(") && t.contains("renv/activate.R"))
                    || (t.contains("source(") && t.contains("packrat/init.R")));
            if activates {
                changed = true;
                format!("# Line commented out by q2 publish (renv/packrat are not bundled): {line}")
            } else {
                line.to_string()
            }
        })
        .collect();
    changed.then(|| {
        let mut out = lines.join("\n");
        if text.ends_with('\n') {
            out.push('\n');
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = r#"{
      "R": {
        "Version": "4.5.2",
        "Repositories": [
          {"Name": "CRAN", "URL": "https://cloud.r-project.org/"},
          {"Name": "PPM", "URL": "https://packagemanager.posit.co/cran/latest"}
        ]
      },
      "Packages": {
        "knitr": {
          "Package": "knitr", "Version": "1.50", "Source": "Repository",
          "Repository": "CRAN", "Requirements": ["evaluate", "xfun", "yaml"], "Hash": "abc"
        },
        "rmarkdown": {
          "Package": "rmarkdown", "Version": "2.30", "Source": "Repository",
          "Repository": "PPM", "Imports": ["knitr", "jsonlite (>= 1.0)"], "Hash": "def"
        },
        "jsonlite": {
          "Package": "jsonlite", "Version": "2.0.0", "Source": "Repository",
          "Repository": "CRAN", "RemoteType": "standard", "RemoteSha": "2.0.0"
        },
        "mypkg": {
          "Package": "mypkg", "Version": "0.1.0", "Source": "GitHub",
          "RemoteType": "github", "RemoteHost": "api.github.com",
          "RemoteUsername": "me", "RemoteRepo": "mypkg", "RemoteRef": "main",
          "RemoteSha": "0123abc"
        }
      }
    }"#;

    #[test]
    fn lockfile_converts_to_connect_packages() {
        let deps = dependencies_from_lockfile(LOCK).unwrap();
        assert_eq!(deps.r_version, "4.5.2");
        assert_eq!(deps.requires, "~=4.5.0");

        let knitr = &deps.packages["knitr"];
        assert_eq!(knitr.source, "CRAN");
        assert_eq!(knitr.repository, "https://cloud.r-project.org");
        assert_eq!(knitr.description["Version"], "1.50");
        // Requirements stand in for Imports; Hash/Source/Repository are not DESCRIPTION fields.
        assert_eq!(knitr.description["Imports"], "evaluate, xfun, yaml");
        assert!(!knitr.description.contains_key("Hash"));
        assert!(!knitr.description.contains_key("Source"));

        let rmd = &deps.packages["rmarkdown"];
        assert_eq!(rmd.source, "PPM");
        assert_eq!(
            rmd.repository,
            "https://packagemanager.posit.co/cran/latest"
        );
        assert_eq!(rmd.description["Imports"], "knitr, jsonlite (>= 1.0)");

        // RemoteType: standard → Remote* dropped.
        let json = &deps.packages["jsonlite"];
        assert!(!json.description.keys().any(|k| k.starts_with("Remote")));

        let gh = &deps.packages["mypkg"];
        assert_eq!(gh.source, "github");
        assert_eq!(gh.repository, "");
        assert_eq!(gh.description["RemoteSha"], "0123abc");
        assert_eq!(gh.description["RemoteRepo"], "mypkg");

        let v = serde_json::to_value(&deps.packages["knitr"]).unwrap();
        assert_eq!(v["Source"], "CRAN");
        assert_eq!(v["description"]["Package"], "knitr");
    }

    #[test]
    fn unsupported_sources_and_missing_packages_are_refused() {
        let local = LOCK.replace(
            r#""mypkg": {
          "Package": "mypkg", "Version": "0.1.0", "Source": "GitHub","#,
            r#""mypkg": {
          "Package": "mypkg", "Version": "0.1.0", "Source": "Local","#,
        );
        let err = dependencies_from_lockfile(&local).unwrap_err();
        assert!(
            err.contains("mypkg (installed from a local source)"),
            "{err}"
        );

        let no_rmd = r#"{"R": {"Version": "4.5.2", "Repositories": []}, "Packages": {
          "knitr": {"Package": "knitr", "Version": "1.50", "Source": "Repository", "Repository": "CRAN"}}}"#;
        let err = dependencies_from_lockfile(no_rmd).unwrap_err();
        assert!(
            err.contains("rmarkdown, jsonlite") && err.contains("renv::snapshot()"),
            "{err}"
        );

        assert!(
            dependencies_from_lockfile("{nope")
                .unwrap_err()
                .contains("not valid JSON")
        );
        assert!(
            dependencies_from_lockfile(r#"{"Packages": {}}"#)
                .unwrap_err()
                .contains("R.Version")
        );
    }

    #[test]
    fn rprofile_renv_activation_is_commented_out() {
        let text =
            "options(digits = 4)\nsource(\"renv/activate.R\")\n# source(\"renv/activate.R\")\n";
        let out = neutralize_rprofile(text).unwrap();
        assert_eq!(
            out,
            "options(digits = 4)\n# Line commented out by q2 publish (renv/packrat are not bundled): source(\"renv/activate.R\")\n# source(\"renv/activate.R\")\n"
        );
        assert_eq!(neutralize_rprofile("options(digits = 4)\n"), None);
    }
}
