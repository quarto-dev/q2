/*
 * tests/integration/single_file_parent_refs.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! GH #1757: a single file (no `_quarto.yml`) rendered next to its source
//! keeps a leading `../` in image and link targets, because the output sees
//! the same parent folder as the source. The fixture is `docs/test.qmd`
//! with a figure in the sibling `output/` folder.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::project::ProjectContext;
use quarto_core::project::index::ProjectIndex;
use quarto_core::render_to_file::{
    RenderToFileOptions, RenderToFileResult, render_document_to_file,
};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// 1x1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc, 0xcf, 0xc0, 0x50,
    0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Write `docs/test.qmd` with `body` and `output/x.png` under a fresh
/// directory. Returns the guard, the canonical root and the document.
fn fixture(body: &str) -> (TempDir, PathBuf, PathBuf) {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::create_dir_all(root.join("output")).unwrap();
    std::fs::write(root.join("output/x.png"), PNG).unwrap();
    let input = root.join("docs/test.qmd");
    std::fs::write(&input, format!("---\ntitle: Test\n---\n\n{body}\n")).unwrap();
    (dir, root, input)
}

/// Render `input` as `q2 render` does: `output_dir` is `--output-dir`, and a
/// project index is attached, since body links are only rewritten with one.
fn render(input: &Path, format: &str, output_dir: Option<&Path>) -> RenderToFileResult {
    let options = RenderToFileOptions {
        quiet: true,
        ..Default::default()
    };
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project =
        ProjectContext::discover_with_output_dir(input, runtime.as_ref(), None, output_dir)
            .unwrap();
    assert!(project.is_single_file);
    render_document_to_file(
        input,
        format,
        &options,
        Some(&project),
        runtime,
        Some(Arc::new(ProjectIndex::new(Vec::new()))),
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("{format} render failed: {e}"))
}

fn codes(result: &RenderToFileResult) -> Vec<&str> {
    result
        .render_output
        .diagnostics
        .iter()
        .filter_map(|d| d.code.as_deref())
        .collect()
}

#[test]
fn html_keeps_parent_refs_in_images_and_links() {
    let (_guard, root, input) =
        fixture("![Caption](../output/x.png){#fig-x}\n\n[link](../output/x.png)");
    let result = render(&input, "html", None);
    let html = std::fs::read_to_string(root.join("docs/test.html")).unwrap();
    assert!(html.contains("src=\"../output/x.png\""), "{html}");
    assert!(html.contains("href=\"../output/x.png\""), "{html}");
    assert!(
        !codes(&result).contains(&"Q-5-6"),
        "{:?}",
        result.render_output.diagnostics
    );
    // Nothing is copied: the source file stays intact and is not duplicated.
    assert_eq!(std::fs::read(root.join("output/x.png")).unwrap(), PNG);
    assert!(!root.join("docs/output").exists());
}

/// A missing image in the parent folder still warns.
#[test]
fn html_still_warns_about_a_missing_image_in_a_parent_folder() {
    let (_guard, root, input) = fixture("![Caption](../output/missing.png)");
    let result = render(&input, "html", None);
    let html = std::fs::read_to_string(root.join("docs/test.html")).unwrap();
    assert!(html.contains("src=\"../output/missing.png\""), "{html}");
    assert!(codes(&result).contains(&"Q-5-6"));
}

/// `--output-dir` is a separate question (GH #1757): the
/// target is still clamped at the document's folder there.
#[test]
fn html_in_another_output_folder_is_unchanged() {
    let (_guard, root, input) = fixture("![Caption](../output/x.png)");
    let out = root.join("elsewhere");
    render(&input, "html", Some(&out));
    let html = std::fs::read_to_string(out.join("test.html")).unwrap();
    assert!(html.contains("src=\"output/x.png\""), "{html}");
}

#[test]
fn docx_embeds_an_image_from_a_parent_folder() {
    if !Command::new("pandoc")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("SKIP: `pandoc` not found on PATH");
        return;
    }
    let (_guard, root, input) = fixture("![Caption](../output/x.png){#fig-x}");
    let result = render(&input, "docx", None);
    let bad: Vec<_> = codes(&result)
        .into_iter()
        .filter(|c| matches!(*c, "Q-5-6" | "Q-11-1"))
        .collect();
    assert!(bad.is_empty(), "{:?}", result.render_output.diagnostics);

    let file = std::fs::File::open(root.join("docs/test.docx")).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let embedded = (0..zip.len()).any(|i| {
        let mut bytes = Vec::new();
        zip.by_index(i).unwrap().read_to_end(&mut bytes).unwrap();
        bytes == PNG
    });
    assert!(embedded, "the image must be embedded in the docx");
}
