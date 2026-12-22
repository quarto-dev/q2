/*
 * tests/integration/extension_discovery_once.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 3.1a of the format-extensions epic: a render discovers extensions once per document,
 * from the document's directory up to the project root, and prints each Q-16-1 warning once.
 */

//! Each test renders a real document through `render_document_to_file`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tempfile::TempDir;

use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{
    RenderToFileOptions, RenderToFileResult, render_document_to_file,
};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// Forwards every [`SystemRuntime`] method to a [`NativeRuntime`] and counts scans of `_extensions` directories.
struct CountingRuntime {
    inner: NativeRuntime,
    scans: Arc<AtomicUsize>,
    /// Only directories under this directory count (the built-in extension roots are scanned too).
    root: PathBuf,
}

#[async_trait::async_trait]
impl SystemRuntime for CountingRuntime {
    fn file_read(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
        self.inner.file_read(p)
    }
    fn file_write(&self, p: &Path, c: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.file_write(p, c)
    }
    fn path_exists(
        &self,
        p: &Path,
        k: Option<quarto_system_runtime::PathKind>,
    ) -> quarto_system_runtime::RuntimeResult<bool> {
        self.inner.path_exists(p, k)
    }
    fn canonicalize(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<PathBuf> {
        self.inner.canonicalize(p)
    }
    fn path_metadata(
        &self,
        p: &Path,
    ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
        self.inner.path_metadata(p)
    }
    fn file_copy(&self, s: &Path, d: &Path) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.file_copy(s, d)
    }
    fn path_rename(&self, o: &Path, n: &Path) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.path_rename(o, n)
    }
    fn file_remove(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.file_remove(p)
    }
    fn dir_create(&self, p: &Path, r: bool) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.dir_create(p, r)
    }
    fn dir_remove(&self, p: &Path, r: bool) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.dir_remove(p, r)
    }
    fn dir_list(&self, p: &Path) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
        if p.starts_with(&self.root) && p.file_name().is_some_and(|n| n == "_extensions") {
            self.scans.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.dir_list(p)
    }
    fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
        self.inner.cwd()
    }
    fn temp_dir(
        &self,
        t: &str,
    ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::TempDir> {
        self.inner.temp_dir(t)
    }
    fn exec_pipe(
        &self,
        c: &str,
        a: &[&str],
        s: &[u8],
    ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
        self.inner.exec_pipe(c, a, s)
    }
    fn exec_command(
        &self,
        c: &str,
        a: &[&str],
        s: Option<&[u8]>,
    ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
        self.inner.exec_command(c, a, s)
    }
    fn env_get(&self, n: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
        self.inner.env_get(n)
    }
    fn env_all(
        &self,
    ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>> {
        self.inner.env_all()
    }
    async fn fetch_url(&self, u: &str) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
        self.inner.fetch_url(u).await
    }
    fn os_name(&self) -> &'static str {
        self.inner.os_name()
    }
    fn arch(&self) -> &'static str {
        self.inner.arch()
    }
    fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
        self.inner.cpu_time()
    }
    fn xdg_dir(
        &self,
        k: quarto_system_runtime::XdgDirKind,
        s: Option<&Path>,
    ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
        self.inner.xdg_dir(k, s)
    }
    fn stdout_write(&self, d: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.stdout_write(d)
    }
    fn stderr_write(&self, d: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
        self.inner.stderr_write(d)
    }
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

const GOOD: &str =
    "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    html:\n      toc: true\n";
const BROKEN: &str = "title: [unclosed\n";

struct Rendered {
    result: RenderToFileResult,
    scans: usize,
}

/// Render `doc` (a path relative to the project root) in the project at `root`, counting the
/// directory scans the render itself makes (the project was discovered before the count starts).
fn render(root: &Path, doc: &str, format: &str) -> Result<Rendered, String> {
    let reads = Arc::new(AtomicUsize::new(0));
    let runtime: Arc<dyn SystemRuntime> = Arc::new(CountingRuntime {
        inner: NativeRuntime::new(),
        scans: reads.clone(),
        root: root.to_path_buf(),
    });
    let project = ProjectContext::discover(root, runtime.as_ref()).unwrap();
    reads.store(0, Ordering::SeqCst);
    let doc: PathBuf = root.join(doc);
    let result = render_document_to_file(
        &doc,
        format,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some(format),
    )
    .map_err(|e| format!("{e:?}"))?;
    Ok(Rendered {
        result,
        scans: reads.load(Ordering::SeqCst),
    })
}

fn project(extensions: &[(&str, &str, &str)], docs: &[&str]) -> (TempDir, PathBuf) {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    for (dir, name, manifest) in extensions {
        write(
            &root
                .join(dir)
                .join("_extensions")
                .join(name)
                .join("_extension.yml"),
            manifest,
        );
    }
    for doc in docs {
        write(&root.join(doc), "---\ntitle: T\n---\n\nText.\n");
    }
    (temp, root)
}

fn q16_1_count(r: &Rendered) -> usize {
    r.result
        .render_output
        .diagnostics
        .iter()
        .filter(|d| d.code.as_deref() == Some("Q-16-1"))
        .count()
}

#[test]
fn a_render_scans_each_extensions_directory_once() {
    let (_t, root) = project(&[(".", "acme", GOOD)], &["doc.qmd"]);
    let r = render(&root, "doc.qmd", "html").expect("renders");
    assert_eq!(
        r.scans, 1,
        "each _extensions directory is scanned once per render"
    );
}

#[test]
fn a_broken_extension_warns_once_in_a_project_render() {
    let (_t, root) = project(&[(".", "acme", BROKEN)], &["doc.qmd"]);
    let project_warnings = {
        let runtime = NativeRuntime::new();
        let p = ProjectContext::discover(&root, &runtime).unwrap();
        p.config
            .config_diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("Q-16-1"))
            .count()
    };
    let r = render(&root, "doc.qmd", "html").expect("renders");
    assert_eq!(
        project_warnings + q16_1_count(&r),
        1,
        "project pass reported {project_warnings}, document pass {}",
        q16_1_count(&r)
    );
}

#[test]
fn extensions_are_scoped_to_the_documents_directory_chain() {
    let (_t, root) = project(
        &[(".", "acme1", GOOD), ("sub", "acme2", GOOD)],
        &["doc.qmd", "sub/doc.qmd", "sub/deeper/doc.qmd"],
    );
    // acme2 lives only in sub/_extensions: visible from sub/ and below, not from the root.
    let err = render(&root, "doc.qmd", "acme2-html")
        .err()
        .expect("root cannot see acme2");
    assert!(err.contains("Q-16-14"), "{err}");
    render(&root, "sub/doc.qmd", "acme2-html").expect("sub sees acme2");
    render(&root, "sub/deeper/doc.qmd", "acme2-html").expect("sub/deeper sees acme2");
    // acme1 lives at the root: visible everywhere below it.
    render(&root, "sub/deeper/doc.qmd", "acme1-html").expect("sub/deeper sees the root's acme1");
}

// ---- Plan 3.1b: the other pipeline entry points -------------------------------------------
//
// Decision (recorded at each call too): every remaining `StageContext::new` caller is its own
// entry point with no render above it to share a list with, so each discovers once per call.
// These tests pin "once per call" so a second scan inside one entry point shows up.

fn counting(root: &Path) -> (Arc<dyn SystemRuntime>, Arc<AtomicUsize>) {
    let scans = Arc::new(AtomicUsize::new(0));
    let runtime: Arc<dyn SystemRuntime> = Arc::new(CountingRuntime {
        inner: NativeRuntime::new(),
        scans: scans.clone(),
        root: root.to_path_buf(),
    });
    (runtime, scans)
}

#[tokio::test]
async fn preview_record_capture_discovers_once() {
    let (_t, root) = project(&[(".", "acme", GOOD)], &["doc.qmd"]);
    let (runtime, scans) = counting(&root);
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    scans.store(0, Ordering::SeqCst);
    quarto_core::engine::preview_record::record_capture_run(
        &root.join("doc.qmd"),
        &project,
        runtime,
        None,
    )
    .await
    .expect("capture runs");
    assert_eq!(scans.load(Ordering::SeqCst), 1, "one discovery per capture");
}

#[tokio::test]
async fn preview_record_source_inputs_discovers_once() {
    let (_t, root) = project(&[(".", "acme", GOOD)], &["doc.qmd"]);
    let (runtime, scans) = counting(&root);
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    scans.store(0, Ordering::SeqCst);
    quarto_core::engine::preview_record::compute_source_inputs(
        &root.join("doc.qmd"),
        &project,
        runtime,
    )
    .await
    .expect("source inputs compute");
    assert_eq!(
        scans.load(Ordering::SeqCst),
        1,
        "one discovery per computation"
    );
}
