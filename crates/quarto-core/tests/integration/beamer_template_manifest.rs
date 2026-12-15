//! The embedded vendored beamer template tree must equal its sha256 manifest
//! (`resources/pandoc-filters/beamer-template.sha256`), which records the 22
//! files of Quarto 1 v1.11.6 `src/resources/formats/beamer/pandoc/` (plan 7.1).

use std::collections::BTreeMap;

use quarto_core::pandoc_filters::BEAMER_TEMPLATE_DIR;
use sha2::{Digest, Sha256};

const MANIFEST: &str = include_str!("../../../../resources/pandoc-filters/beamer-template.sha256");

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
    BEAMER_TEMPLATE_DIR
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
fn tree_is_flat_with_22_files() {
    assert_eq!(
        BEAMER_TEMPLATE_DIR.dirs().count(),
        0,
        "partials must be flat"
    );
    assert_eq!(BEAMER_TEMPLATE_DIR.files().count(), 22);
    assert!(BEAMER_TEMPLATE_DIR.get_file("template.tex").is_some());
    assert!(
        BEAMER_TEMPLATE_DIR
            .get_file("document-metadata.latex")
            .is_none(),
        "the beamer tree has no document-metadata partial"
    );
    for skipped in ["beamer.template", "latex.common"] {
        assert!(BEAMER_TEMPLATE_DIR.get_file(skipped).is_none());
    }
}

#[test]
fn extract_beamer_template_writes_every_file() {
    let dir = tempfile::tempdir().unwrap();
    quarto_core::pandoc_filters::bundle::extract_beamer_template(dir.path()).unwrap();
    for name in manifest().keys() {
        assert!(dir.path().join(name).is_file(), "{name} not extracted");
    }
}
