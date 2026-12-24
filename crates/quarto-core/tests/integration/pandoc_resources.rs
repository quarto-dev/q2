//! What q2 embeds from the `quarto-pandoc-resources` subtree and from its own
//! filter-host directory: only the five resource trees, and no two sources
//! produce the same share-tree path.

use std::collections::BTreeMap;
use std::path::Path;

use include_dir::{Dir, DirEntry};
use quarto_core::pandoc_filters::{
    BEAMER_TEMPLATE_DIR, DATADIR_DIR, FILTER_HOST_DIR, FILTERS_DIR, FORMATS_DOCX_DIR,
    LATEX_TEMPLATE_DIR, TYPST_TEMPLATE_DIR,
};
use quarto_core::pandoc_request::share_tree_entries;

fn paths(dir: &Dir<'_>, prefix: &str, out: &mut Vec<String>) {
    for entry in dir.entries() {
        match entry {
            DirEntry::Dir(d) => paths(d, prefix, out),
            DirEntry::File(f) => out.push(format!(
                "{prefix}/{}",
                f.path().to_string_lossy().replace('\\', "/")
            )),
        }
    }
}

/// The paths that more than one source produces, comparing without case
/// (Windows extracts onto a case-insensitive filesystem).
fn collisions(sources: &[String]) -> Vec<Vec<&str>> {
    let mut by_lower: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for path in sources {
        by_lower.entry(path.to_lowercase()).or_default().push(path);
    }
    by_lower.into_values().filter(|v| v.len() > 1).collect()
}

#[test]
fn the_share_tree_sources_never_collide() {
    let mut all = Vec::new();
    paths(FILTERS_DIR, "filters", &mut all);
    paths(DATADIR_DIR, "pandoc/datadir", &mut all);
    paths(FORMATS_DOCX_DIR, "formats/docx", &mut all);
    paths(FILTER_HOST_DIR, "filters", &mut all);
    assert_eq!(collisions(&all), Vec::<Vec<&str>>::new());
    assert_eq!(share_tree_entries().len(), all.len());
}

#[test]
fn collisions_are_found_without_case() {
    let sources = ["filters/A.lua", "filters/a.lua", "filters/b.lua"].map(String::from);
    assert_eq!(collisions(&sources), [["filters/A.lua", "filters/a.lua"]]);
}

#[test]
fn the_host_directory_is_in_the_share_tree() {
    for path in ["filters/quarto2-shim.lua", "filters/quarto2-shim-probe.lua"] {
        assert!(
            share_tree_entries().iter().any(|e| e.rel_path == path),
            "{path}"
        );
    }
}

#[test]
fn only_the_resource_trees_are_embedded() {
    let subtree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/pandoc-resources");
    // Present in the subtree, so their absence below means something.
    for rel in ["tests/unit-lua", "CONTRACT.md", "PINS.toml", "scripts"] {
        assert!(subtree.join(rel).exists(), "{rel} is not in the subtree");
    }
    let mut embedded = Vec::new();
    for dir in [
        FILTERS_DIR,
        DATADIR_DIR,
        TYPST_TEMPLATE_DIR,
        LATEX_TEMPLATE_DIR,
        BEAMER_TEMPLATE_DIR,
    ] {
        paths(dir, "", &mut embedded);
    }
    for path in embedded {
        for name in ["unit-lua", "CONTRACT.md", "PINS.toml", "NOTICE"] {
            assert!(!path.contains(name), "{path} is embedded");
        }
    }
}
