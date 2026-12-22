//! `POST /api/preview/pdf` for a TeX-family document against a real preview server, real
//! pandoc and a real TeX engine (plan 8.1). Skips with a reason when either is absent
//! (`QUARTO_REQUIRE_TEX=1` makes the TeX gate panic instead).

use quarto_test::Tool;
use serde_json::json;

use super::render_routes_support::{Server, boot, have, post, preview_out_is_clean};
use super::tex_tunnel::share_boot;

const DOC: &str = "---\ntitle: T\nformat: pdf\n---\n\nHello TeX.\n";

/// The TeX engine directory on `PATH` for this test process (nextest runs each test in its
/// own process), or `None` when the test must skip.
fn gated() -> bool {
    if !have("pandoc") {
        quarto_test::skip_tex("pandoc", "`pandoc` is not on PATH");
        return false;
    }
    let Some(engine_dir) = quarto_test::tex_gate_or_skip(&[Tool::TexEngine]) else {
        return false;
    };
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

/// Plan 8.6 of the format-extensions epic: an extension's `<ext>-pdf` compiles through the
/// preview route under the shared-host policy, with the class its `format-resources` lists
/// (plan 5.1) on the TeX search path. `fresclass` is a class TinyTeX does not ship.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_extension_latex_format_finds_its_class_under_the_shared_host_policy() {
    if !gated() {
        return;
    }
    let manifest = include_str!(
        "../../../quarto-core/tests/fixtures/extensions/format-resources-cls/_extensions/fres/_extension.yml"
    );
    let class = include_str!(
        "../../../quarto-core/tests/fixtures/extensions/format-resources-cls/_extensions/fres/fresclass.cls"
    );
    // `latex-clean: false` keeps the log, which names the class TeX read.
    let doc = "---\ntitle: T\nformat:\n  fres-pdf:\n    latex-clean: false\n---\n\nHello TeX.\n";
    let server = share_boot(&[
        ("_quarto.yml", "project:\n  type: default\n"),
        ("_extensions/fres/_extension.yml", manifest),
        ("_extensions/fres/fresclass.cls", class),
        ("doc.qmd", doc),
    ])
    .await;

    let response = reqwest::Client::new()
        .post(format!(
            "http://127.0.0.1:{}/api/preview/pdf",
            server.host_port
        ))
        .json(&json!({ "path": "doc.qmd", "content": doc }))
        .send()
        .await
        .expect("POST");
    let status = response.status().as_u16();
    let body = response.bytes().await.unwrap();
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(&body[..4], b"%PDF");
    let log = std::fs::read(server.root.join("doc.log")).expect("latex-clean: false keeps the log");
    assert!(
        String::from_utf8_lossy(&log).contains("fresclass.cls"),
        "the compile read the extension's class"
    );
}
