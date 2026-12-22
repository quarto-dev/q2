//! Plan 6.3: the browser's request route builds an extension's Typst format. The host sends the
//! document's declared format (`acme-typst`) beside `format: typst-pdf`, so the route resolves
//! the extension and its template partials apply instead of the bare `typst` format's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::pandoc_request::render::{
    PandocRequestInput, PandocRequestOutcome, render_pandoc_request,
};
use quarto_core::project::ProjectContext;
use quarto_system_runtime::NativeRuntime;

const MARKER: &str = "// ACME-PARTIAL-6-3";

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A document selecting `acme-typst`, beside an `acme` extension whose partial carries [`MARKER`].
fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("q2-p63-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    write(
        &root.join("_extensions/acme/_extension.yml"),
        b"title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    typst:\n      template-partials:\n        - typst-show.typ\n",
    );
    write(
        &root.join("_extensions/acme/typst-show.typ"),
        format!("{MARKER}\n").as_bytes(),
    );
    write(
        &root.join("doc.qmd"),
        b"---\ntitle: T\nformat: acme-typst\n---\n\n# Hi\n",
    );
    (dir, root)
}

fn render(root: &Path, declared: Option<&str>) -> PandocRequestOutcome {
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
            format: "typst-pdf",
            project: &project,
            source_date_epoch: Some(1_700_000_000),
            captures: Vec::new().into(),
            typst_available_fonts: None,
            resolver: None,
        },
        runtime,
    ))
}

fn partial(outcome: &PandocRequestOutcome) -> Option<String> {
    let request = outcome.request.as_ref()?;
    request
        .files
        .iter()
        .find(|f| f.path.ends_with("/pandoc-typst-template/typst-show.typ"))
        .map(|f| String::from_utf8_lossy(&f.bytes).into_owned())
}

#[test]
fn the_declared_extension_format_applies_its_partials() {
    let (_guard, root) = fixture();
    let out = render(&root, Some("acme-typst"));
    assert!(out.error.is_none(), "{:?}", out.error);
    let text = partial(&out).expect("a staged typst-show.typ");
    assert!(text.contains(MARKER), "{text}");
}

#[test]
fn without_a_declared_format_the_bare_typst_partials_apply() {
    let (_guard, root) = fixture();
    let out = render(&root, None);
    assert!(out.error.is_none(), "{:?}", out.error);
    let text = partial(&out).expect("a staged typst-show.typ");
    assert!(
        !text.contains(MARKER),
        "bare typst must not use acme's partial"
    );
}
