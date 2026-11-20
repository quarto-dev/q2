//! `POST /api/preview/pdf` for a TeX-family document against a real preview server, real
//! pandoc and a real TeX engine (plan 8.1). Skips with a reason when either is absent
//! (`QUARTO_REQUIRE_TEX=1` makes the TeX gate panic instead).

use quarto_test::{TexGate, Tool, tex_gate};
use serde_json::json;

use super::render_routes_support::{Server, boot, have, post, preview_out_is_clean};

const DOC: &str = "---\ntitle: T\nformat: pdf\n---\n\nHello TeX.\n";

/// The TeX engine directory on `PATH` for this test process (nextest runs each test in its
/// own process), or `None` when the test must skip.
fn gated() -> bool {
    if !have("pandoc") {
        eprintln!("SKIP: `pandoc` is not on PATH");
        return false;
    }
    match tex_gate(&[Tool::TexEngine]) {
        TexGate::Run { engine_dir, .. } => {
            if let Some(dir) = engine_dir {
                let mut paths = vec![dir];
                paths.extend(std::env::split_paths(
                    &std::env::var_os("PATH").unwrap_or_default(),
                ));
                // SAFETY: the test process is single-purpose and no other thread reads PATH yet.
                unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
            }
            true
        }
        TexGate::Skip { .. } => false,
    }
}

async fn server_with(files: &[(&str, &str)]) -> Server {
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, c)| (*n, c.as_bytes())).collect();
    boot(&files).await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pdf_route_returns_a_real_tex_pdf_built_in_place() {
    if !gated() {
        return;
    }
    let server = server_with(&[("sub/doc.qmd", DOC)]).await;
    let reply = post(
        &server,
        "/api/preview/pdf",
        json!({ "path": "sub/doc.qmd", "content": DOC }),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(&reply.body[..4], b"%PDF");
    assert_eq!(reply.headers["content-type"], "application/pdf");
    assert!(preview_out_is_clean(&server.root), "no request directory");
    // In place: the PDF is where `q2 render` writes it, and the `.tex` is not kept.
    assert!(server.root.join("sub/doc.pdf").exists());
    assert!(!server.root.join("sub/doc.tex").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn keep_tex_and_latex_output_dir_are_ignored_but_latex_clean_false_is_honored() {
    if !gated() {
        return;
    }
    let doc = "---\ntitle: T\nformat:\n  pdf:\n    keep-tex: true\n    latex-output-dir: build\n    latex-clean: false\n---\n\nHello TeX.\n";
    let server = server_with(&[("doc.qmd", doc)]).await;
    let reply = post(
        &server,
        "/api/preview/pdf",
        json!({ "path": "doc.qmd", "content": doc }),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(&reply.body[..4], b"%PDF");
    assert!(
        !server.root.join("build").exists(),
        "latex-output-dir is ignored"
    );
    assert!(!server.root.join("doc.tex").exists(), "keep-tex is ignored");
    assert!(
        server.root.join("doc.aux").exists() || server.root.join("doc.log").exists(),
        "latex-clean: false keeps the auxiliary files beside the source"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn output_ext_tex_still_returns_a_pdf() {
    if !gated() {
        return;
    }
    let doc = "---\ntitle: T\nformat:\n  pdf:\n    output-ext: tex\n---\n\nHello TeX.\n";
    let server = server_with(&[("doc.qmd", doc)]).await;
    let reply = post(
        &server,
        "/api/preview/pdf",
        json!({ "path": "doc.qmd", "content": doc }),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(&reply.body[..4], b"%PDF");
}

/// Plan 8.9 (D48): the download route's `latex-pdf` key returns a PDF for a document of any own
/// format (the caller's key beats the document's), built in place like the preview does.
#[tokio::test(flavor = "multi_thread")]
async fn the_download_route_builds_a_pdf_for_latex_pdf_whatever_the_own_format() {
    if !gated() {
        return;
    }
    let html_doc = "---\ntitle: T\n---\n\nHello TeX.\n";
    let server = server_with(&[("sub/doc.qmd", html_doc)]).await;
    let reply = post(
        &server,
        "/api/preview/render",
        json!({ "path": "sub/doc.qmd", "format": "latex-pdf", "content": html_doc }),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(&reply.body[..4], b"%PDF");
    assert_eq!(reply.headers["content-type"], "application/pdf");
    assert!(
        reply.disposition().contains("filename=\"doc.pdf\""),
        "{}",
        reply.disposition()
    );
    assert!(preview_out_is_clean(&server.root), "no request directory");
    assert!(server.root.join("sub/doc.pdf").exists());
}
