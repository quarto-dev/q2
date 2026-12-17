//! The embedded vendored latex template tree must equal its sha256 manifest
//! (`resources/pandoc-filters/latex-template.sha256`), which records the 23
//! files of Quarto 1 v1.11.6 `src/resources/formats/pdf/pandoc/` (plan 3.1).

use std::collections::BTreeMap;

use quarto_core::pandoc_filters::LATEX_TEMPLATE_DIR;
use sha2::{Digest, Sha256};

const MANIFEST: &str = include_str!("../../../../resources/pandoc-filters/latex-template.sha256");

fn manifest() -> BTreeMap<String, String> {
    MANIFEST
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let (hash, name) = l.split_once("  ").expect("`<sha256>  <name>` line");
            (name.to_string(), hash.to_string())
        })
        .collect()
}

fn embedded() -> BTreeMap<String, String> {
    LATEX_TEMPLATE_DIR
        .files()
        .map(|f| {
            let name = f.path().to_str().unwrap().to_string();
            (name, hex::encode(Sha256::digest(f.contents())))
        })
        .collect()
}

#[test]
fn embedded_tree_equals_manifest() {
    assert_eq!(embedded(), manifest());
}

#[test]
fn tree_is_flat_with_23_files() {
    assert_eq!(
        LATEX_TEMPLATE_DIR.dirs().count(),
        0,
        "partials must be flat"
    );
    assert_eq!(LATEX_TEMPLATE_DIR.files().count(), 23);
    assert!(LATEX_TEMPLATE_DIR.get_file("template.tex").is_some());
    for skipped in ["latex.template", "latex.common"] {
        assert!(LATEX_TEMPLATE_DIR.get_file(skipped).is_none());
    }
}

#[test]
fn extract_latex_template_writes_every_file() {
    let dir = tempfile::tempdir().unwrap();
    quarto_core::pandoc_filters::bundle::extract_latex_template(dir.path()).unwrap();
    for name in manifest().keys() {
        assert!(dir.path().join(name).is_file(), "{name} not extracted");
    }
}
