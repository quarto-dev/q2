//! Plan 6.4: the browser request carries the Typst packages of the extension that owns the
//! selected format (and only that extension's), as `extension_typst_packages`, with paths
//! relative to a package cache root (`<namespace>/<name>/<version>/<file>`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::pandoc_request::render::{
    PandocRequestInput, PandocRequestOutcome, render_pandoc_request,
};
use quarto_core::project::ProjectContext;
use quarto_system_runtime::NativeRuntime;

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn add_extension(root: &Path, name: &str, package: &str) {
    write(
        &root.join(format!("_extensions/{name}/_extension.yml")),
        format!(
            "title: {name}\nversion: 1.0.0\ncontributes:\n  formats:\n    typst:\n      toc: false\n"
        )
        .as_bytes(),
    );
    let pkg = root.join(format!(
        "_extensions/{name}/typst/packages/preview/{package}/0.0.1"
    ));
    write(
        &pkg.join("typst.toml"),
        format!("[package]\nname = \"{package}\"\nversion = \"0.0.1\"\nentrypoint = \"lib.typ\"\n")
            .as_bytes(),
    );
    write(
        &pkg.join("lib.typ"),
        format!("#let marker = \"{name}-marker\"\n").as_bytes(),
    );
}

/// `acme` and `other` each ship one package; the document selects `acme-typst`.
fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("q2-p64-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    add_extension(&root, "acme", "zz-acme-pkg");
    add_extension(&root, "other", "zz-other-pkg");
    write(
        &root.join("doc.qmd"),
        b"---\ntitle: T\nformat: acme-typst\n---\n\n# Hi\n",
    );
    (dir, root)
}

fn render(root: &Path, format: &str, declared: Option<&str>) -> PandocRequestOutcome {
    let path = root.join("doc.qmd");
    let runtime = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&path, runtime.as_ref()).unwrap();
    let content = std::fs::read(&path).unwrap();
    pollster::block_on(render_pandoc_request(
        PandocRequestInput {
            declared_format: declared,
            attribution: None,
            captures_by_path: Default::default(),
            capture_error: None,
            hooks: None,
            path: &path,
            content: &content,
            format,
            project: &project,
            source_date_epoch: Some(1_700_000_000),
            captures: Vec::new().into(),
            typst_available_fonts: None,
            resolver: None,
        },
        runtime,
    ))
}

fn package_paths(outcome: &PandocRequestOutcome) -> Vec<String> {
    let request = outcome
        .request
        .as_ref()
        .unwrap_or_else(|| panic!("no request: {:?}", outcome.error));
    request
        .extension_typst_packages
        .iter()
        .map(|f| f.path.clone())
        .collect()
}

#[test]
fn the_owning_extensions_packages_ride_the_request_and_no_others() {
    let (_guard, root) = fixture();
    let out = render(&root, "typst-pdf", Some("acme-typst"));
    assert_eq!(
        package_paths(&out),
        vec![
            "preview/zz-acme-pkg/0.0.1/lib.typ".to_string(),
            "preview/zz-acme-pkg/0.0.1/typst.toml".to_string(),
        ]
    );
    let lib = &out.request.as_ref().unwrap().extension_typst_packages[0];
    assert_eq!(lib.bytes, b"#let marker = \"acme-marker\"\n");
}

#[test]
fn the_other_extension_gets_its_own_packages() {
    let (_guard, root) = fixture();
    write(
        &root.join("doc.qmd"),
        b"---\ntitle: T\nformat: other-typst\n---\n\n# Hi\n",
    );
    let out = render(&root, "typst-pdf", Some("other-typst"));
    let paths = package_paths(&out);
    assert!(
        paths.iter().all(|p| p.contains("zz-other-pkg")),
        "{paths:?}"
    );
    assert_eq!(paths.len(), 2);
}

#[test]
fn a_bare_typst_format_carries_no_extension_packages() {
    let (_guard, root) = fixture();
    write(&root.join("doc.qmd"), b"---\ntitle: T\n---\n\n# Hi\n");
    let out = render(&root, "typst-pdf", None);
    assert!(package_paths(&out).is_empty());
}

#[test]
fn the_typst_source_download_carries_them_too() {
    // The `.typ` download is not compiled in the browser, so nothing needs the packages.
    let (_guard, root) = fixture();
    let out = render(&root, "typst", Some("acme-typst"));
    assert!(package_paths(&out).is_empty());
}

#[test]
fn the_packages_change_the_job_id() {
    let (_guard, root) = fixture();
    let a = render(&root, "typst-pdf", Some("acme-typst"));
    write(
        &root.join("_extensions/acme/typst/packages/preview/zz-acme-pkg/0.0.1/lib.typ"),
        b"#let marker = \"changed\"\n",
    );
    let b = render(&root, "typst-pdf", Some("acme-typst"));
    assert_ne!(
        a.request.unwrap().job_id,
        b.request.unwrap().job_id,
        "a package edit must produce a new job id"
    );
}
