//! `author:` front matter must reach the title block of TeX output.
//!
//! Regression: `\author{}` came out empty for every author form in
//! `latex`, `pdf`, and `beamer`, while `pdfauthor` and `\date` were fine.
//! These tests render through the real binary path
//! (`render_document_to_file`) and read the `.tex` it writes.

use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn render_tex(format: &str, front_matter: &str) -> String {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let input = dir.join("f.qmd");
    std::fs::write(
        &input,
        format!("---\ntitle: T\n{front_matter}\n---\n\nBody.\n"),
    )
    .unwrap();
    let out = dir.join("f.tex");
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let options = RenderToFileOptions {
        output_path: Some(out.clone()),
        ..Default::default()
    };
    render_document_to_file(&input, format, &options, None, runtime, None, None, None)
        .unwrap_or_else(|e| panic!("{format} render should succeed: {e:?}"));
    read(&out)
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).expect("tex output readable")
}

/// The argument of the first `\author{...}` (brace-balanced).
fn author_arg(tex: &str) -> String {
    let start = tex.find("\\author{").expect("no \\author in output") + "\\author{".len();
    let mut depth = 1;
    let mut end = start;
    for (i, c) in tex[start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = start + i;
                    break;
                }
            }
            _ => {}
        }
    }
    tex[start..end].to_string()
}

#[test]
fn latex_single_author_string_reaches_author_command() {
    let tex = render_tex("latex", "author: Norah Jones");
    assert!(
        author_arg(&tex).contains("Norah Jones"),
        "\\author is empty or wrong:\n{tex}"
    );
}

#[test]
fn latex_author_list_reaches_author_command() {
    let tex = render_tex("latex", "author:\n  - Norah Jones\n  - Albert Einstein");
    let a = author_arg(&tex);
    assert!(
        a.contains("Norah Jones") && a.contains("Albert Einstein"),
        "got {a:?}"
    );
}

#[test]
fn beamer_author_reaches_author_command() {
    // Beamer compiles to a PDF, so read the TeX the pipeline hands to the compiler.
    let tex = crate::tex_goldens::render_to_tex_before_fixup(
        "---\ntitle: T\nauthor: Norah Jones\n---\n\n## Frame\n\nBody.\n",
        "beamer",
    );
    assert!(author_arg(&tex).contains("Norah Jones"), "got:\n{tex}");
}

#[test]
fn latex_author_map_with_affiliation_reaches_author_command() {
    let tex = render_tex(
        "latex",
        "author:\n  - name: Norah Jones\n    affiliation: Example University",
    );
    assert!(author_arg(&tex).contains("Norah Jones"), "got:\n{tex}");
}
