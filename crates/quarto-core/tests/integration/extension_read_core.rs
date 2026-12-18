/*
 * tests/integration/extension_read_core.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Format-extensions plan 1.2: the singular `contributes.format` (G4), the
 * `default` format value (G14), `format-resources` globs (G13) and
 * `quarto-required`.
 */

//! Reading `_extension.yml`: singular format, `default`, globs and
//! `quarto-required`.

use std::path::{Path, PathBuf};

use tempfile::TempDir;

use quarto_core::extension::discover::discover_extensions;
use quarto_core::extension::read_extension;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind};
use quarto_system_runtime::NativeRuntime;

fn write_ext(tmp: &TempDir, yaml: &str, assets: &[&str]) -> PathBuf {
    let dir = tmp.path().join("_extensions/fmt");
    std::fs::create_dir_all(&dir).unwrap();
    for a in assets {
        let p = dir.join(a);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x\n").unwrap();
    }
    let f = dir.join("_extension.yml");
    std::fs::write(&f, yaml).unwrap();
    f
}

fn bool_key(cv: &ConfigValue, key: &str) -> Option<bool> {
    cv.get(key).and_then(|v| v.as_bool())
}

fn resource_strings(cv: &ConfigValue) -> Vec<String> {
    cv.get("format-resources")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|i| match &i.value {
            ConfigValueKind::Path(s) => format!("path:{s}"),
            _ => format!("raw:{}", i.as_plain_text().unwrap()),
        })
        .collect()
}

#[test]
fn singular_format_key_loads() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(
        &tmp,
        "title: T\ncontributes:\n  format:\n    html:\n      toc: true\n",
        &[],
    );
    let ext = read_extension(&f, &NativeRuntime::new()).expect("singular format loads");
    assert_eq!(
        bool_key(&ext.contributes.formats["html"], "toc"),
        Some(true)
    );
}

/// Passes before the change (q2 ignored the singular key); kept as a
/// regression test for "plural wins, no merge".
#[test]
fn plural_formats_wins_over_singular_without_merging() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(
        &tmp,
        "contributes:\n  formats:\n    html:\n      toc: true\n  format:\n    html:\n      number-sections: true\n",
        &[],
    );
    let ext = read_extension(&f, &NativeRuntime::new()).unwrap();
    let html = &ext.contributes.formats["html"];
    assert_eq!(bool_key(html, "toc"), Some(true));
    assert!(html.get("number-sections").is_none());
}

#[test]
fn default_format_value_still_merges_common() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(
        &tmp,
        "contributes:\n  formats:\n    common:\n      toc: true\n    html: default\n",
        &[],
    );
    let ext = read_extension(&f, &NativeRuntime::new()).unwrap();
    assert_eq!(
        bool_key(&ext.contributes.formats["html"], "toc"),
        Some(true)
    );
}

#[test]
fn format_resources_glob_expands_sorted() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(
        &tmp,
        "contributes:\n  formats:\n    html:\n      format-resources: [\"res/*.txt\"]\n",
        &["res/b.txt", "res/a.txt", "res/c.png"],
    );
    let ext = read_extension(&f, &NativeRuntime::new()).unwrap();
    assert_eq!(
        resource_strings(&ext.contributes.formats["html"]),
        vec!["path:res/a.txt", "path:res/b.txt"]
    );
}

#[test]
fn format_resources_nothing_matches_keeps_raw() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(
        &tmp,
        "contributes:\n  formats:\n    html:\n      format-resources: [\"res/*.txt\"]\n",
        &[],
    );
    let ext = read_extension(&f, &NativeRuntime::new()).unwrap();
    assert_eq!(
        resource_strings(&ext.contributes.formats["html"]),
        vec!["raw:res/*.txt"]
    );
}

#[test]
fn format_resources_mixed_list_drops_unmatched_entry() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(
        &tmp,
        "contributes:\n  formats:\n    html:\n      format-resources: [\"res/*.txt\", \"gone/*.txt\"]\n",
        &["res/a.txt"],
    );
    let ext = read_extension(&f, &NativeRuntime::new()).unwrap();
    assert_eq!(
        resource_strings(&ext.contributes.formats["html"]),
        vec!["path:res/a.txt"]
    );
}

fn required_manifest(range: &str) -> String {
    format!(
        "title: Fancy\nquarto-required: \"{range}\"\ncontributes:\n  formats:\n    html:\n      toc: true\n"
    )
}

#[test]
fn quarto_required_satisfied_loads() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(&tmp, &required_manifest(">=1.4.0"), &[]);
    read_extension(&f, &NativeRuntime::new()).expect("loads");
}

#[test]
fn quarto_required_excluding_q2_fails_with_q1_message() {
    for range in [">=99", "<2"] {
        let tmp = TempDir::new().unwrap();
        let f = write_ext(&tmp, &required_manifest(range), &[]);
        let err = read_extension(&f, &NativeRuntime::new())
            .expect_err(range)
            .to_string();
        assert!(
            err.contains("The extension Fancy is incompatible with this quarto version."),
            "{err}"
        );
        assert!(
            err.contains(&format!("Extension requires: {range}")),
            "{err}"
        );
        assert!(err.contains("Quarto version: "), "{err}");
    }
}

#[test]
fn quarto_required_unparseable_is_load_error() {
    let tmp = TempDir::new().unwrap();
    let f = write_ext(&tmp, &required_manifest("garbage"), &[]);
    let err = read_extension(&f, &NativeRuntime::new())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("TypeError: Invalid comparator: garbage"),
        "{err}"
    );
}

#[test]
fn quarto_required_refusal_surfaces_as_q_16_1_naming_the_range() {
    let tmp = TempDir::new().unwrap();
    write_ext(&tmp, &required_manifest(">=99"), &[]);
    let input: &Path = &tmp.path().join("doc.qmd");
    let (exts, diags) = discover_extensions(input, Some(tmp.path()), &[], &NativeRuntime::new());
    assert!(exts.is_empty());
    let text = format!("{diags:?}");
    assert!(text.contains("Q-16-1"), "{text}");
    assert!(text.contains(">=99"), "{text}");
}
