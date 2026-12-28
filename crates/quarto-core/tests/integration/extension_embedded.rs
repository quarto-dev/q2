/*
 * tests/integration/extension_embedded.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Format-extensions plan 1.3: embedded extensions (G16).
 */

//! A format extension that embeds another under its own `_extensions/`
//! directory and names it in `filters:`, `shortcodes:` or
//! `revealjs-plugins:`.

use std::path::{Path, PathBuf};

use tempfile::TempDir;

use quarto_core::extension::discover::discover_extensions;
use quarto_core::extension::read_extension;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind};
use quarto_system_runtime::NativeRuntime;

fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap() {
        let e = e.unwrap();
        let to = dst.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}

/// Copy the committed fixture; returns the temp dir and `acme`'s directory.
fn fixture() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/extensions/format-embedded/_extensions");
    copy_tree(&src, &tmp.path().join("_extensions"));
    let acme = tmp.path().join("_extensions/acme");
    (tmp, acme)
}

/// A scratch `acme` whose manifest is `yaml`, with the fixture's embedded `fancy`.
fn fixture_with_manifest(yaml: &str) -> (TempDir, PathBuf) {
    let (tmp, acme) = fixture();
    std::fs::write(acme.join("_extension.yml"), yaml).unwrap();
    (tmp, acme)
}

fn list_paths(cv: &ConfigValue, key: &str) -> Vec<String> {
    cv.get(key)
        .unwrap_or_else(|| panic!("no {key}"))
        .as_array()
        .unwrap()
        .iter()
        .map(|i| match &i.value {
            ConfigValueKind::Path(s) => s.clone(),
            ConfigValueKind::Map(_) => match &i.get("path").unwrap().value {
                ConfigValueKind::Path(s) => {
                    format!("{s}@{}", i.get("at").unwrap().as_plain_text().unwrap())
                }
                _ => panic!("map path not a Path"),
            },
            _ => panic!("not a path: {:?}", i.value),
        })
        .collect()
}

fn read(acme: &Path) -> quarto_core::error::Result<quarto_core::extension::Extension> {
    read_extension(&acme.join("_extension.yml"), &NativeRuntime::new())
}

// (a) names expand to the embedded extension's own paths, relative to the outer extension.
#[test]
fn embedded_names_expand_in_filters_and_shortcodes() {
    let (_t, acme) = fixture();
    let ext = read(&acme).expect("loads");
    let html = &ext.contributes.formats["html"];
    let fancy = "_extensions/quarto-ext/fancy".to_string();
    let filters = list_paths(html, "filters");
    assert_eq!(filters.len(), 2, "{filters:?}");
    assert!(
        filters[0].starts_with(&fancy) && filters[0].ends_with("fancy-filter.lua"),
        "{filters:?}"
    );
    // (c) the embedded filter's own `at` survives.
    assert!(
        filters[1].ends_with("late-filter.lua@post-quarto"),
        "{filters:?}"
    );
    let sc = list_paths(html, "shortcodes");
    assert_eq!(sc.len(), 1);
    assert!(
        sc[0].starts_with(&fancy) && sc[0].ends_with("fancy.lua"),
        "{sc:?}"
    );
}

// (b) unresolvable names fail the load with Q1's cause.
#[test]
fn unresolvable_filter_name_fails() {
    let (_t, acme) = fixture_with_manifest(
        "contributes:\n  formats:\n    html:\n      filters:\n        - nope/missing\n",
    );
    let err = read(&acme).unwrap_err().to_string();
    assert!(
        err.contains("Failed to resolve referenced filter nope/missing - path does not exist."),
        "{err}"
    );
}

#[test]
fn unresolvable_shortcode_name_fails() {
    let (_t, acme) = fixture_with_manifest(
        "contributes:\n  formats:\n    html:\n      shortcodes:\n        - nope/missing\n",
    );
    let err = read(&acme).unwrap_err().to_string();
    assert!(
        err.contains("Failed to resolve referenced shortcode nope/missing - path does not exist."),
        "{err}"
    );
}

// (b2) object entries are only path-checked, never looked up as extensions.
#[test]
fn object_entry_naming_embedded_extension_fails_with_hint() {
    let (_t, acme) = fixture_with_manifest(
        "contributes:\n  formats:\n    html:\n      filters:\n        - path: quarto-ext/fancy\n          at: post-quarto\n",
    );
    let err = read(&acme).unwrap_err().to_string();
    assert!(
        err.contains("Failed to resolve referenced filter quarto-ext/fancy - path does not exist."),
        "{err}"
    );
    assert!(err.contains("q2 add --embed"), "{err}");
}

// (d) the embedded extension is not a top-level extension.
#[test]
fn embedded_extension_is_not_discovered_top_level() {
    let (tmp, _acme) = fixture();
    let (exts, _diags) = discover_extensions(
        &tmp.path().join("doc.qmd"),
        Some(tmp.path()),
        &[],
        &NativeRuntime::new(),
    );
    let names: Vec<String> = exts.iter().map(|e| e.id.name.clone()).collect();
    assert_eq!(names, vec!["acme".to_string()], "{names:?}");
}

// (e) revealjs-plugins.
#[test]
fn unresolvable_revealjs_plugin_name_fails() {
    let (_t, acme) = fixture_with_manifest(
        "contributes:\n  formats:\n    revealjs:\n      revealjs-plugins:\n        - nope/missing\n",
    );
    let err = read(&acme).unwrap_err().to_string();
    assert!(
        err.contains(
            "Failed to resolve referenced revealjs-plugin nope/missing - path does not exist."
        ),
        "{err}"
    );
}

#[test]
fn embedded_revealjs_plugin_name_is_accepted() {
    let (_t, acme) = fixture_with_manifest(
        "contributes:\n  formats:\n    revealjs:\n      revealjs-plugins:\n        - quarto-ext/fancy\n",
    );
    read(&acme).expect("embedded name resolves");
}

// (g) an embedded extension that contributes only revealjs-plugins (GH #1715).

const OUTER_WITH_PLUGIN: &str = "contributes:\n  formats:\n    html:\n      toc: true\n      toc-title: Contents from the extension\n    revealjs:\n      revealjs-plugins:\n        - plug\n";

/// `acme` lists the embedded extension `tester/plug`, which contributes only a plugin.
fn fixture_with_plugin_only_embed() -> (TempDir, PathBuf) {
    let (tmp, acme) = fixture_with_manifest(OUTER_WITH_PLUGIN);
    let plug = acme.join("_extensions/tester/plug");
    std::fs::create_dir_all(&plug).unwrap();
    std::fs::write(
        plug.join("_extension.yml"),
        "title: Plug\ncontributes:\n  revealjs-plugins:\n    - name: Plug\n      script: plug.js\n",
    )
    .unwrap();
    std::fs::write(
        plug.join("plug.js"),
        "window.Plug = { id: 'Plug', init: function () {} };\n",
    )
    .unwrap();
    (tmp, acme)
}

#[test]
fn embedded_plugin_only_extension_resolves() {
    let (_t, acme) = fixture_with_plugin_only_embed();
    let ext = read(&acme).expect("outer extension loads");
    assert!(ext.contributes.formats.contains_key("html"));

    let plug = read(&acme.join("_extensions/tester/plug")).expect("plugin-only extension loads");
    assert_eq!(plug.contributes.revealjs_plugins.len(), 1);
}

#[test]
fn empty_revealjs_plugins_contributes_nothing() {
    let (_t, acme) = fixture_with_manifest("contributes:\n  revealjs-plugins: []\n");
    let err = read(&acme).unwrap_err().to_string();
    assert!(err.contains("at least one of"), "{err}");
    assert!(err.contains("revealjs-plugins"), "{err}");
}

#[test]
fn render_formats_of_extension_embedding_plugin_only_extension() {
    let (tmp, _acme) = fixture_with_plugin_only_embed();
    let doc = "---\ntitle: T\n---\n\n## Section\n\nBody.\n";

    let html = render(tmp.path(), doc, "acme-html");
    let out = std::fs::read_to_string(&html.output_path).unwrap();
    assert!(out.contains("Contents from the extension"), "{out}");

    let reveal = render(tmp.path(), doc, "acme-revealjs");
    let codes: Vec<_> = reveal
        .render_output
        .diagnostics
        .iter()
        .filter_map(|d| d.code.as_deref())
        .collect();
    assert_eq!(codes, vec!["Q-16-18"]);
}

// ---- render-level: (a) filter and shortcode applied, (c)/(f) `at:` ordering ----

fn render_html(root: &Path, doc: &str) -> String {
    std::fs::read_to_string(render(root, doc, "acme-html").output_path).unwrap()
}

fn render(root: &Path, doc: &str, target: &str) -> quarto_core::render_to_file::RenderToFileResult {
    use quarto_core::ProjectContext;
    use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
    use quarto_system_runtime::SystemRuntime;
    use std::sync::Arc;

    let input = root.join("doc.qmd");
    std::fs::write(&input, doc).unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&input, runtime.as_ref()).unwrap();
    render_document_to_file(
        &input,
        target,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("render must succeed: {e}"))
}

const USER_FILTER: &str = "function Pandoc(doc)\n  doc.blocks:insert(pandoc.Para({pandoc.Str('USER-FILTER-RAN')}))\n  return doc\nend\n";

#[test]
fn render_applies_embedded_filters_and_shortcode_with_at_order() {
    let (tmp, _acme) = fixture();
    std::fs::write(tmp.path().join("user.lua"), USER_FILTER).unwrap();
    let html = render_html(
        tmp.path(),
        "---\nfilters:\n  - user.lua\n---\n\n# Hi\n\nShortcode: {{< fancy >}}\n",
    );
    assert!(html.contains("Shortcode: FANCY"), "{html}");
    let at = |m: &str| {
        html.find(m)
            .unwrap_or_else(|| panic!("{m} missing: {html}"))
    };
    // The embedded filter's own `at: post-quarto` keeps it after the user filter.
    assert!(at("USER-FILTER-RAN") < at("LATE-FILTER-RAN"));
    assert!(html.contains("EARLY-FILTER-RAN"));
}

#[test]
fn render_per_format_filter_at_pre_quarto_runs_before_user_filter() {
    let (tmp, acme) = fixture_with_manifest(
        "contributes:\n  formats:\n    html:\n      filters:\n        - path: pre.lua\n          at: pre-quarto\n",
    );
    std::fs::write(
        acme.join("pre.lua"),
        USER_FILTER.replace("USER-FILTER-RAN", "PRE-FILTER-RAN"),
    )
    .unwrap();
    std::fs::write(tmp.path().join("user.lua"), USER_FILTER).unwrap();
    let html = render_html(tmp.path(), "---\nfilters:\n  - user.lua\n---\n\n# Hi\n");
    let at = |m: &str| {
        html.find(m)
            .unwrap_or_else(|| panic!("{m} missing: {html}"))
    };
    assert!(at("PRE-FILTER-RAN") < at("USER-FILTER-RAN"));
}
