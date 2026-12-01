//! `manifest.json` for Posit Connect bundles.
//!
//! Connect parses this with `src/connect/manifest/manifest.go`. Only
//! the fields Connect reads are modelled; `files` is informational on
//! Connect's side (it is not parsed) but rsconnect and Q1 always write
//! it, and it documents exactly what the bundle holds.
//!
//! Two shapes:
//!
//! - [`static_manifest`]: rendered output, the manifest Q1 writes
//!   (`quarto-cli/src/publish/common/bundle.ts`), minus Q1's fake
//!   `platform: "4.2.0"`, which Connect only consults for R content.
//! - [`source_manifest`]: sources for Connect to render
//!   (`appmode: quarto-static`, as rsconnect writes), plus
//!   `quarto.{version, engines}` and `environment.quarto.requires`.
//!   Connect picks the Quarto *family* from the major of
//!   `quarto.version` (Connect `src/connect/quarto/family.go`), then an
//!   installation matching `requires`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::types::PublishKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub locale: String,
    /// R version; only meaningful for content that needs R.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    pub metadata: Metadata,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto: Option<QuartoSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python: Option<PythonSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<Environment>,
    /// Always serialized (as `null` when absent), like Q1/rsconnect.
    pub packages: Option<serde_json::Value>,
    pub files: BTreeMap<String, FileEntry>,
    pub users: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub appmode: String,
    pub primary_rmd: Option<String>,
    pub primary_html: Option<String>,
    pub content_category: Option<String>,
    pub has_parameters: bool,
}

/// `quarto`: the Quarto that wrote the manifest and the engines the
/// content needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuartoSection {
    pub version: String,
    pub engines: Vec<String>,
}

/// `python`: the interpreter Connect provisions and how it installs
/// packages (rsconnect's shape). Its presence is what makes Connect
/// build a Python environment for Quarto content (`HasPython()`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PythonSection {
    pub version: String,
    pub package_manager: PackageManager,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageManager {
    /// Always `pip` (Connect's manifest contract).
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub package_file: String,
}

/// `environment`: runtime requirements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub quarto: RuntimeRequirement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python: Option<RuntimeRequirement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<RuntimeRequirement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeRequirement {
    /// A PEP 440 specifier set, e.g. `>=2,<3`.
    pub requires: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Lowercase hex MD5 of the file's bytes.
    pub checksum: String,
}

/// The manifest for rendered (pre-built) content: Connect serves the
/// files as-is, with `primary_html` as the default page.
pub fn static_manifest(
    root_file: &str,
    kind: PublishKind,
    files: BTreeMap<String, FileEntry>,
) -> Manifest {
    Manifest {
        version: 1,
        locale: "en_US".to_string(),
        platform: None,
        metadata: Metadata {
            appmode: "static".to_string(),
            primary_rmd: None,
            primary_html: Some(root_file.to_string()),
            content_category: match kind {
                PublishKind::Site => Some("site".to_string()),
                PublishKind::Document => None,
            },
            has_parameters: false,
        },
        quarto: None,
        python: None,
        environment: None,
        packages: None,
        files,
        users: None,
    }
}

/// The manifest for sources Connect renders with q2.
pub fn source_manifest(
    plan: &super::source::SourcePlan,
    files: BTreeMap<String, FileEntry>,
) -> Manifest {
    Manifest {
        version: 1,
        locale: "en_US".to_string(),
        platform: plan.r.as_ref().map(|r| r.r_version.clone()),
        metadata: Metadata {
            appmode: "quarto-static".to_string(),
            primary_rmd: Some(plan.primary.clone()),
            primary_html: None,
            content_category: plan.content_category.clone(),
            has_parameters: false,
        },
        quarto: Some(QuartoSection {
            version: plan.quarto_version.clone(),
            engines: plan.engines.clone(),
        }),
        python: plan.python.as_ref().map(|py| PythonSection {
            version: py.version.clone(),
            package_manager: PackageManager {
                name: "pip".to_string(),
                version: py.pip_version.clone(),
                package_file: py.package_file.clone(),
            },
        }),
        environment: Some(Environment {
            quarto: RuntimeRequirement {
                requires: plan.requires.clone(),
            },
            python: plan
                .python
                .as_ref()
                .and_then(|py| py.requires.clone())
                .map(|requires| RuntimeRequirement { requires }),
            r: plan.r.as_ref().map(|r| RuntimeRequirement {
                requires: r.requires.clone(),
            }),
        }),
        packages: plan
            .r
            .as_ref()
            .map(|r| serde_json::to_value(&r.packages).expect("packages serialize")),
        files,
        users: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_site_manifest_matches_q1_shape() {
        let mut files = BTreeMap::new();
        files.insert(
            "index.html".to_string(),
            FileEntry {
                checksum: "d41d8cd98f00b204e9800998ecf8427e".into(),
            },
        );
        let m = static_manifest("index.html", PublishKind::Site, files);
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "version": 1,
                "locale": "en_US",
                "metadata": {
                    "appmode": "static",
                    "primary_rmd": null,
                    "primary_html": "index.html",
                    "content_category": "site",
                    "has_parameters": false
                },
                "packages": null,
                "files": {"index.html": {"checksum": "d41d8cd98f00b204e9800998ecf8427e"}},
                "users": null
            })
        );
    }

    #[test]
    fn source_manifest_declares_quarto2() {
        let plan = crate::posit_connect::source::SourcePlan {
            files: vec!["index.qmd".into()],
            bytes: 1,
            primary: "index.qmd".into(),
            content_category: Some("site".into()),
            quarto_version: "2.0.49".into(),
            engines: vec!["markdown".into()],
            requires: ">=2,<3".into(),
            python: None,
            r: None,
            overrides: Default::default(),
        };
        let mut files = BTreeMap::new();
        files.insert(
            "index.qmd".to_string(),
            FileEntry {
                checksum: "abc".into(),
            },
        );
        let v = serde_json::to_value(source_manifest(&plan, files)).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "version": 1,
                "locale": "en_US",
                "metadata": {
                    "appmode": "quarto-static",
                    "primary_rmd": "index.qmd",
                    "primary_html": null,
                    "content_category": "site",
                    "has_parameters": false
                },
                "quarto": {"version": "2.0.49", "engines": ["markdown"]},
                "environment": {"quarto": {"requires": ">=2,<3"}},
                "packages": null,
                "files": {"index.qmd": {"checksum": "abc"}},
                "users": null
            })
        );
    }

    #[test]
    fn source_manifest_for_jupyter_has_python_sections() {
        let plan = crate::posit_connect::source::SourcePlan {
            files: vec![],
            bytes: 0,
            primary: "index.qmd".into(),
            content_category: None,
            quarto_version: "2.0.49".into(),
            engines: vec!["jupyter".into()],
            requires: ">=2,<3".into(),
            python: Some(crate::posit_connect::source::SourcePython {
                version: "3.12.4".into(),
                pip_version: Some("24.0".into()),
                package_file: "requirements.txt".into(),
                requires: Some("~=3.12.0".into()),
            }),
            r: None,
            overrides: Default::default(),
        };
        let v = serde_json::to_value(source_manifest(&plan, BTreeMap::new())).unwrap();
        assert_eq!(
            v["python"],
            serde_json::json!({
                "version": "3.12.4",
                "package_manager": {"name": "pip", "version": "24.0", "package_file": "requirements.txt"}
            })
        );
        assert_eq!(
            v["environment"],
            serde_json::json!({"quarto": {"requires": ">=2,<3"}, "python": {"requires": "~=3.12.0"}})
        );
        assert_eq!(v["quarto"]["engines"], serde_json::json!(["jupyter"]));
    }

    #[test]
    fn static_document_manifest_has_no_content_category() {
        let m = static_manifest("report.html", PublishKind::Document, BTreeMap::new());
        assert_eq!(m.metadata.content_category, None);
        assert_eq!(m.metadata.primary_html.as_deref(), Some("report.html"));
    }
}
