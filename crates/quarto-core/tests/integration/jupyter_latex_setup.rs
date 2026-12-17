/*
 * tests/integration/jupyter_latex_setup.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 9.7: against a real Python kernel, a `pdf` document's Matplotlib figure arrives
 * in the execution record as `application/pdf` and a pandas DataFrame as `text/latex`.
 * Skips, with a stated reason, when there is no Jupyter runtime or Python kernelspec,
 * or when `python3` on the PATH lacks `matplotlib` or `pandas` (CI installs pandas but
 * not Matplotlib, so the figure assertion runs only where Matplotlib exists).
 */

#![cfg(not(target_arch = "wasm32"))]

use tempfile::TempDir;

use quarto_core::engine::EngineRegistry;
use quarto_core::engine::jupyter::list_kernelspecs;
use quarto_core::stage::stages::ENGINE_CAPTURE_KIND;

use crate::engine_stage_driver::{AuxRecorder, run_engine_stage_as};

fn python_kernel_available() -> bool {
    EngineRegistry::default()
        .get("jupyter")
        .is_some_and(|e| e.is_available())
        && tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(list_kernelspecs())
            .iter()
            .any(|s| s.language.eq_ignore_ascii_case("python"))
}

fn python_has(module: &str) -> bool {
    std::process::Command::new("python3")
        .args(["-c", &format!("import {module}")])
        .output()
        .is_ok_and(|o| o.status.success())
}

const DOC: &str = "---\ntitle: t\nengine: jupyter\n---\n\n\
    ```{python}\n\
    import pandas as pd\n\
    pd.DataFrame({'a': [1, 2]})\n\
    ```\n\n\
    ```{python}\n\
    import matplotlib\n\
    matplotlib.use('module://matplotlib_inline.backend_inline')\n\
    import matplotlib.pyplot as plt\n\
    plt.plot([1, 2, 3])\n\
    plt.show()\n\
    ```\n";

fn record_json(format: &str, doc: &str) -> String {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("doc.qmd");
    std::fs::write(&input, doc).unwrap();
    let observer = AuxRecorder::arc(true);
    run_engine_stage_as(&input, format, observer.clone(), None).expect("the engine stage runs");
    assert_eq!(observer.events_of(ENGINE_CAPTURE_KIND).len(), 1);
    serde_json::to_string(&observer.record()).unwrap()
}

fn require(reason_for: &str, ok: bool, what: &str) -> bool {
    if !ok {
        eprintln!("SKIP: {what} — {reason_for}");
    }
    ok
}

#[test]
fn pdf_target_gets_latex_tables_and_pdf_figures_from_a_python_kernel() {
    let name = "pdf_target_gets_latex_tables_and_pdf_figures_from_a_python_kernel";
    if !require(
        name,
        python_kernel_available(),
        "no Jupyter runtime or Python kernelspec",
    ) || !require(name, python_has("pandas"), "python3 lacks pandas")
    {
        return;
    }
    let record = record_json("pdf", DOC);
    assert!(record.contains("text/latex"), "no text/latex in: {record}");
    if require(name, python_has("matplotlib"), "python3 lacks matplotlib") {
        assert!(
            record.contains("application/pdf"),
            "no application/pdf in: {record}"
        );
    }
}

#[test]
fn html_target_is_unchanged() {
    let name = "html_target_is_unchanged";
    if !require(
        name,
        python_kernel_available(),
        "no Jupyter runtime or Python kernelspec",
    ) || !require(name, python_has("pandas"), "python3 lacks pandas")
    {
        return;
    }
    let record = record_json("html", DOC);
    assert!(
        !record.contains("text/latex"),
        "html got text/latex: {record}"
    );
}
