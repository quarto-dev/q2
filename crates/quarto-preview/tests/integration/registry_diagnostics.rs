//! The engine registry's warnings reach each page's diagnostic list (GH #576).
//!
//! The project's engine extension claims `.echo` without a processor, so
//! registry construction raises `Q-16-10`. The extension's bundle is a stub, so
//! the page's engine run fails, with or without Node on `PATH`. Both the eager
//! capture and a re-execute must leave exactly one `Q-16-10` on the page.

use std::time::{Duration, Instant};

use quarto_preview::{PreviewConfig, diagnostics};

use crate::boot_support::boot_preview;

fn write(root: &std::path::Path, rel: &str, contents: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// Poll the sink until `page` carries `count` diagnostics with `code`.
async fn wait_for_code(page: &str, code: &str, count: usize) {
    let sink = diagnostics::current_sink().expect("server boot registered a sink");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let found = sink.get_for_page(page);
        if found
            .iter()
            .filter(|d| d.code.as_deref() == Some(code))
            .count()
            >= count
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{page} never carried {count} {code} diagnostic(s); got {found:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn count_code(page: &str, code: &str) -> usize {
    diagnostics::current_sink()
        .expect("sink")
        .get_for_page(page)
        .iter()
        .filter(|d| d.code.as_deref() == Some(code))
        .count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn registry_warnings_reach_the_page_list_once() {
    let project = tempfile::TempDir::with_prefix("q2-preview-registry-diag-").unwrap();
    let root = project.path();
    write(
        root,
        "_extensions/echo/_extension.yml",
        "title: Echo\nauthor: Test\nversion: 0.1.0\ncontributes:\n  engines:\n    \
         - path: echo.js\n      name: echo\n      claims:\n        echo: true\n      \
         file-extensions: [\".echo\"]\n      claims-files:\n        - .echo\n",
    );
    write(root, "_extensions/echo/echo.js", "// stub\n");
    write(
        root,
        "_quarto.yml",
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    // `a-prose.qmd` sorts first, so the driver is done with it by the time
    // `page.qmd` has its diagnostics.
    write(root, "a-prose.qmd", "---\ntitle: P\n---\n\nProse only.\n");
    write(
        root,
        "page.qmd",
        "---\ntitle: T\n---\n\n```{echo}\nhi\n```\n",
    );

    let data = tempfile::TempDir::with_prefix("q2-preview-registry-diag-data-").unwrap();
    let config = PreviewConfig {
        render: Default::default(),
        upstream: None,
        host: "127.0.0.1".to_string(),
        port: 0,
        project_root: Some(root.to_path_buf()),
        single_file: None,
        initial_page: None,
        data_dir: data.path().to_path_buf(),
        spa_dir_override: None,
        engine_registry: None,
        engine_policy: Default::default(),
        record_sources: quarto_core::record::RecordSources::preview_default(),
        tex_deadline: Some(quarto_preview::DEFAULT_TEX_DEADLINE),
        resource_html_files: Vec::new(),
        cache_dir: None,
        allow_edit: false,
        share: false,
        ui: Default::default(),
    };
    let booted = boot_preview(config, Duration::from_secs(30)).await;

    // The eager capture fails on the stub bundle.
    wait_for_code("page.qmd", "Q-PREVIEW-CAP-1", 1).await;
    wait_for_code("page.qmd", "Q-16-10", 1).await;
    assert_eq!(count_code("page.qmd", "Q-16-10"), 1);
    // A page with no code runs no engine.
    assert_eq!(count_code("a-prose.qmd", "Q-16-10"), 0);

    // Run the page again: the warning doesn't stack.
    let response = reqwest::Client::new()
        .post(format!(
            "http://127.0.0.1:{}/api/preview/re-execute",
            booted.port
        ))
        .json(&serde_json::json!({ "path": "page.qmd" }))
        .send()
        .await
        .expect("POST re-execute");
    assert_eq!(response.status(), 202);
    wait_for_code("page.qmd", "Q-PREVIEW-RE-1", 1).await;
    assert_eq!(count_code("page.qmd", "Q-16-10"), 1);

    booted.handle.abort();
}
