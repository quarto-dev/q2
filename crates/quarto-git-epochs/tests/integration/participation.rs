//! Participation attributes (R1): files with a `filter`, `ident`, or `working-tree-encoding` attribute do not
//! participate, because blobs are read without filters and such a file never equals its blob.

use crate::support::{commit_all, git, init_repo, put, temp_dir};
use quarto_git_epochs::probe::{ControllerProbe, ProbeOptions, SubprocessProbe};

fn probe(dir: &std::path::Path) -> SubprocessProbe {
    SubprocessProbe::new(ProbeOptions::new(dir))
}

fn paths(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn filter_ident_and_encoding_attributes_mark_a_file_and_a_plain_file_is_not_marked() {
    let (_t, dir) = temp_dir();
    init_repo(&dir);
    git(&dir, &["config", "filter.fake.clean", "cat"]);
    git(&dir, &["config", "filter.fake.smudge", "cat"]);
    put(
        &dir,
        ".gitattributes",
        b"filtered.qmd filter=fake\nident.qmd ident\nenc.qmd working-tree-encoding=utf-16\nunset.qmd -filter\nother.qmd text\n",
    );
    for f in ["filtered", "ident", "unset", "other", "plain"] {
        put(&dir, &format!("{f}.qmd"), b"x\n");
    }
    // UTF-16 with a BOM, as git requires for `working-tree-encoding=utf-16`.
    put(&dir, "enc.qmd", &[0xFF, 0xFE, b'x', 0, b'\n', 0]);
    commit_all(&dir, "base");
    let marked = probe(&dir)
        .filter_attributes(&paths(&[
            "filtered.qmd",
            "ident.qmd",
            "enc.qmd",
            "unset.qmd",
            "other.qmd",
            "plain.qmd",
        ]))
        .unwrap();
    let got: Vec<&str> = marked.iter().map(String::as_str).collect();
    assert_eq!(got, ["enc.qmd", "filtered.qmd", "ident.qmd"]);
}

#[test]
fn an_empty_path_list_marks_nothing_without_running_git() {
    let (_t, dir) = temp_dir();
    assert!(probe(&dir).filter_attributes(&[]).unwrap().is_empty());
}

#[test]
fn the_listing_splits_participating_files_from_all_paths() {
    let (_t, dir) = temp_dir();
    init_repo(&dir);
    put(&dir, ".gitattributes", b"big.qmd filter=fake\n");
    put(&dir, "big.qmd", b"x\n");
    put(&dir, "a.qmd", b"y\n");
    commit_all(&dir, "base");
    let p = probe(&dir);
    let listing = p.ls_tree_listing().unwrap();
    let part: Vec<&str> = listing
        .participating
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(part, [".gitattributes", "a.qmd"]);
    assert_eq!(listing.all_paths, [".gitattributes", "a.qmd", "big.qmd"]);
    let tree: Vec<String> = p.ls_tree().unwrap().into_iter().map(|f| f.path).collect();
    assert_eq!(tree, [".gitattributes", "a.qmd"]);
}
