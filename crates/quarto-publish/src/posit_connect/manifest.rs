//! `manifest.json` for Posit Connect bundles.
//!
//! Connect parses this with `src/connect/manifest/manifest.go`. Only
//! the fields Connect reads are modelled; `files` is informational on
//! Connect's side (it is not parsed) but rsconnect and Q1 always write
//! it, and it documents exactly what the bundle holds.
//!
//! P1 builds the `static` manifest Q1 writes
//! (`quarto-cli/src/publish/common/bundle.ts`), minus Q1's fake
//! `platform: "4.2.0"`, which Connect only consults for R content. P2
//! adds the `quarto-static` (source) manifest on the same struct.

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
        packages: None,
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
    fn static_document_manifest_has_no_content_category() {
        let m = static_manifest("report.html", PublishKind::Document, BTreeMap::new());
        assert_eq!(m.metadata.content_category, None);
        assert_eq!(m.metadata.primary_html.as_deref(), Some("report.html"));
    }
}
