/*
 * copy_ledger.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * One render's record of the resource copies it has finished.
 *
 * Plan: claude-notes/plans/2026-12-22-dedupe-shared-resource-copies.md
 */

//! [`CopyLedger`]: copy a shared resource once per render, not once per page.
//!
//! Every page of a website flushes its own
//! [`OutputSink`](crate::output_sink::OutputSink), and pages render in
//! parallel. A stylesheet or image that all of them use reaches each of
//! those sinks. The ledger is shared by the sinks of one render: the first
//! page to need a file copies it, a page that needs it at the same moment
//! waits for that copy, and later pages skip it.
//!
//! Access to one destination is exclusive, because on Windows two
//! overlapping copies to one file fail with a sharing violation (os error
//! 32; GH #1638). Different destinations never wait for each other.
//!
//! # Lifetime
//!
//! A ledger must not outlive one render: the next render has to copy again,
//! because the output directory may have changed in between. The orchestrator
//! puts a fresh one on
//! [`ProjectContext::copy_ledger`](crate::project::ProjectContext::copy_ledger)
//! for each pass 2 and takes it away afterwards.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use quarto_system_runtime::{RuntimeResult, SystemRuntime};

/// The copy that produced a destination's current content.
#[derive(Debug, PartialEq, Eq)]
struct FinishedCopy {
    src: PathBuf,
    dest: PathBuf,
    /// The source's size and modification time just before the copy. A
    /// page's code can regenerate a file that another page already copied,
    /// and that new version has to be copied too.
    size: u64,
    modified: SystemTime,
}

type Slot = Arc<Mutex<Option<FinishedCopy>>>;

/// Finished copies of one render, by destination. See the module docs.
#[derive(Debug, Default)]
pub struct CopyLedger {
    slots: Mutex<HashMap<String, Slot>>,
}

impl CopyLedger {
    /// Copy `src` to `dest` unless `dest` already holds this version of
    /// `src`. Returns whether a copy ran.
    ///
    /// A failed copy is not recorded, so the next page that needs the file
    /// tries again and reports its own error.
    pub(crate) fn copy(
        &self,
        runtime: &dyn SystemRuntime,
        src: &Path,
        dest: &Path,
    ) -> RuntimeResult<bool> {
        let slot = self.slot(dest);
        let mut finished = lock(&slot);
        let wanted = describe(runtime, src, dest);
        if wanted.is_some() && *finished == wanted {
            return Ok(false);
        }
        *finished = None;
        runtime.file_copy(src, dest)?;
        *finished = wanted;
        Ok(true)
    }

    /// Write `bytes` to `dest`. A later copy to `dest` runs even if the same
    /// copy ran before this write.
    pub(crate) fn write(
        &self,
        runtime: &dyn SystemRuntime,
        dest: &Path,
        bytes: &[u8],
    ) -> RuntimeResult<()> {
        let slot = self.slot(dest);
        let mut finished = lock(&slot);
        *finished = None;
        runtime.file_write(dest, bytes)
    }

    fn slot(&self, dest: &Path) -> Slot {
        // Lowercase, so two spellings of one file on a case-insensitive
        // filesystem share a slot. On a case-sensitive one they are two
        // files; `FinishedCopy::dest` keeps them apart.
        let key = dest.to_string_lossy().to_lowercase();
        Arc::clone(lock(&self.slots).entry(key).or_default())
    }
}

/// `None` when the runtime reports no modification time (the browser's
/// virtual filesystem): then a changed source cannot be recognized, and
/// every copy has to run.
fn describe(runtime: &dyn SystemRuntime, src: &Path, dest: &Path) -> Option<FinishedCopy> {
    let metadata = runtime.path_metadata(src).ok()?;
    Some(FinishedCopy {
        src: src.to_path_buf(),
        dest: dest.to_path_buf(),
        size: metadata.size,
        modified: metadata.modified?,
    })
}

/// Lock, ignoring poison: a slot is cleared before its copy starts, so a
/// panic during the copy leaves it saying "not copied".
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use crate::output_sink::OutputSink;
    use crate::project::ProjectContext;
    use crate::project::orchestrator::{ProjectPipeline, project_type_for};
    use crate::project_resources::RenderManifest;
    use crate::render_to_file::RenderToFileOptions;
    use quarto_system_runtime::{CommandOutput, NativeRuntime, PathKind, PathMetadata, XdgDirKind};
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use tempfile::TempDir;

    /// A temp dir and its canonical path.
    fn temp_root() -> (TempDir, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let root = quarto_system_runtime::canonicalize(tmp.path()).unwrap();
        (tmp, root)
    }

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn copies_an_unchanged_source_once() {
        let (_tmp, root) = temp_root();
        let (src, dest) = (root.join("a.txt"), root.join("out/a.txt"));
        write(&src, "a");
        let (ledger, runtime) = (CopyLedger::default(), CopyProbeRuntime::default());

        assert!(ledger.copy(&runtime, &src, &dest).unwrap());
        assert!(!ledger.copy(&runtime, &src, &dest).unwrap());
        assert_eq!(runtime.copies_to(&dest), 1);
    }

    #[test]
    fn copies_again_when_the_source_changed() {
        let (_tmp, root) = temp_root();
        let (src, dest) = (root.join("a.txt"), root.join("out/a.txt"));
        let (ledger, runtime) = (CopyLedger::default(), CopyProbeRuntime::default());

        write(&src, "old");
        ledger.copy(&runtime, &src, &dest).unwrap();
        // Same size, so only the modification time tells them apart.
        write(&src, "new");
        std::fs::File::options()
            .write(true)
            .open(&src)
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();

        assert!(ledger.copy(&runtime, &src, &dest).unwrap());
        assert_eq!(read(&dest), "new");
    }

    #[test]
    fn last_source_wins_for_a_shared_destination() {
        let (_tmp, root) = temp_root();
        let (a, b, dest) = (root.join("a"), root.join("b"), root.join("out/x"));
        write(&a, "a");
        write(&b, "b");
        let (ledger, runtime) = (CopyLedger::default(), CopyProbeRuntime::default());

        for (src, expected) in [(&a, "a"), (&b, "b"), (&a, "a")] {
            assert!(ledger.copy(&runtime, src, &dest).unwrap());
            assert_eq!(read(&dest), expected);
        }
    }

    #[test]
    fn a_failed_copy_is_tried_again() {
        let (_tmp, root) = temp_root();
        let (src, dest) = (root.join("a.txt"), root.join("out/a.txt"));
        write(&src, "a");
        let (ledger, runtime) = (CopyLedger::default(), CopyProbeRuntime::default());

        runtime.fail_next_copy.store(true, Ordering::SeqCst);
        assert!(ledger.copy(&runtime, &src, &dest).is_err());
        assert!(ledger.copy(&runtime, &src, &dest).unwrap());
        assert_eq!(read(&dest), "a");
    }

    #[test]
    fn a_write_to_the_destination_makes_the_next_copy_run() {
        let (_tmp, root) = temp_root();
        let (src, dest) = (root.join("a.txt"), root.join("out/a.txt"));
        write(&src, "a");
        let (ledger, runtime) = (CopyLedger::default(), CopyProbeRuntime::default());

        ledger.copy(&runtime, &src, &dest).unwrap();
        ledger.write(&runtime, &dest, b"page output").unwrap();
        assert!(ledger.copy(&runtime, &src, &dest).unwrap());
        assert_eq!(read(&dest), "a");
    }

    #[test]
    fn destinations_that_differ_in_case_are_both_copied() {
        let (_tmp, root) = temp_root();
        let src = root.join("a.txt");
        write(&src, "a");
        let (ledger, runtime) = (CopyLedger::default(), CopyProbeRuntime::default());

        for name in ["out/x.txt", "out/X.txt"] {
            assert!(ledger.copy(&runtime, &src, &root.join(name)).unwrap());
            assert_eq!(read(&root.join(name)), "a");
        }
    }

    /// GH #1638: on Windows, overlapping copies to one file fail with os
    /// error 32. Each thread copies a different source, so none is skipped.
    #[test]
    fn concurrent_flushes_never_overlap_copies_to_same_dest() {
        let (_tmp, root) = temp_root();
        let site = root.join("_site");
        let ledger = Arc::new(CopyLedger::default());
        let runtime = CopyProbeRuntime {
            copy_delay: Duration::from_millis(50),
            ..Default::default()
        };

        std::thread::scope(|scope| {
            for i in 0..4 {
                let src = root.join(format!("{i}.svg"));
                write(&src, "<svg/>");
                let (site, ledger, runtime) = (site.clone(), Arc::clone(&ledger), &runtime);
                scope.spawn(move || {
                    let mut sink = OutputSink::new([site.clone()]).with_copy_ledger(Some(ledger));
                    sink.copy(src, site.join("square.svg")).unwrap();
                    sink.flush(runtime).unwrap();
                });
            }
        });

        assert_eq!(runtime.copies_to(&site.join("square.svg")), 4);
        assert!(!runtime.overlapped.load(Ordering::SeqCst));
    }

    const PAGES: usize = 6;

    /// A website whose pages all use one stylesheet and one image, and
    /// inherit one `resources:` entry.
    fn shared_resources_site(root: &Path) {
        write(
            &root.join("_quarto.yml"),
            "project:\n  type: website\nformat:\n  html:\n    css: styles.css\n",
        );
        write(&root.join("styles.css"), "body {}\n");
        write(&root.join("index.qmd"), "---\ntitle: Home\n---\n\nHome.\n");
        write(&root.join("docs/_metadata.yml"), "resources: [file.txt]\n");
        write(&root.join("docs/file.txt"), "x\n");
        write(&root.join("docs/shared.svg"), "<svg/>");
        for i in 0..PAGES {
            write(
                &root.join(format!("docs/p{i}.qmd")),
                &format!("---\ntitle: P{i}\n---\n\n![shared](shared.svg)\n"),
            );
        }
    }

    fn render(project: &mut ProjectContext, runtime: &Arc<CopyProbeRuntime>, jobs: usize) {
        let options = RenderToFileOptions::default();
        let project_type = project_type_for(project);
        let runtime: Arc<dyn SystemRuntime> = runtime.clone();
        let mut pipeline = ProjectPipeline::new(
            project,
            project_type,
            Format::html(),
            "html",
            &options,
            runtime,
        )
        .with_jobs(jobs);
        let summary = pollster::block_on(pipeline.run()).unwrap();
        assert!(summary.pass1_failures.is_empty() && summary.pass2_failures.is_empty());
        assert_eq!(summary.outputs.len(), PAGES + 1);
    }

    fn assert_shared_files_copied_once_per_render(jobs: usize) {
        let (_tmp, root) = temp_root();
        shared_resources_site(&root);
        let runtime = Arc::new(CopyProbeRuntime::default());
        let mut project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
        let site = project.output_dir.clone();

        render(&mut project, &runtime, jobs);
        for name in ["styles.css", "docs/shared.svg", "docs/file.txt"] {
            assert_eq!(runtime.copies_to(&site.join(name)), 1, "{name}");
        }

        // The same project value, rendered again: a file deleted from the
        // output in between has to come back.
        std::fs::remove_file(site.join("docs/shared.svg")).unwrap();
        render(&mut project, &runtime, jobs);
        assert_eq!(runtime.copies_to(&site.join("docs/shared.svg")), 2);
        assert_eq!(read(&site.join("docs/shared.svg")), "<svg/>");
        assert!(project.copy_ledger.is_none());

        // The manifest still says which documents declared the resource.
        let manifest = read(&root.join(RenderManifest::FILENAME));
        let manifest = RenderManifest::from_json(&manifest).unwrap();
        let declared = manifest
            .resources
            .iter()
            .filter(|r| r.output == "docs/file.txt");
        assert_eq!(declared.count(), PAGES);
    }

    #[test]
    fn parallel_render_copies_shared_files_once() {
        assert_shared_files_copied_once_per_render(4);
    }

    #[test]
    fn serial_render_copies_shared_files_once() {
        assert_shared_files_copied_once_per_render(1);
    }

    /// Delegates to [`NativeRuntime`] and watches `file_copy`: counts copies
    /// per destination, records overlapping copies to one destination, and
    /// can fail one on request.
    #[derive(Default)]
    struct CopyProbeRuntime {
        inner: NativeRuntime,
        copy_delay: Duration,
        fail_next_copy: AtomicBool,
        overlapped: AtomicBool,
        in_flight: Mutex<HashSet<PathBuf>>,
        copies: Mutex<HashMap<PathBuf, usize>>,
    }

    impl CopyProbeRuntime {
        fn copies_to(&self, dest: &Path) -> usize {
            lock(&self.copies).get(dest).copied().unwrap_or(0)
        }
    }

    #[async_trait::async_trait]
    impl SystemRuntime for CopyProbeRuntime {
        fn file_copy(&self, src: &Path, dst: &Path) -> RuntimeResult<()> {
            if self.fail_next_copy.swap(false, Ordering::SeqCst) {
                return Err(std::io::Error::other("injected copy failure").into());
            }
            if !lock(&self.in_flight).insert(dst.to_path_buf()) {
                self.overlapped.store(true, Ordering::SeqCst);
            }
            std::thread::sleep(self.copy_delay);
            let result = self.inner.file_copy(src, dst);
            lock(&self.in_flight).remove(dst);
            *lock(&self.copies).entry(dst.to_path_buf()).or_default() += 1;
            result
        }
        fn file_read(&self, path: &Path) -> RuntimeResult<Vec<u8>> {
            self.inner.file_read(path)
        }
        fn file_write(&self, path: &Path, contents: &[u8]) -> RuntimeResult<()> {
            self.inner.file_write(path, contents)
        }
        fn path_exists(&self, path: &Path, kind: Option<PathKind>) -> RuntimeResult<bool> {
            self.inner.path_exists(path, kind)
        }
        fn canonicalize(&self, path: &Path) -> RuntimeResult<PathBuf> {
            self.inner.canonicalize(path)
        }
        fn path_metadata(&self, path: &Path) -> RuntimeResult<PathMetadata> {
            self.inner.path_metadata(path)
        }
        fn path_rename(&self, old: &Path, new: &Path) -> RuntimeResult<()> {
            self.inner.path_rename(old, new)
        }
        fn file_remove(&self, path: &Path) -> RuntimeResult<()> {
            self.inner.file_remove(path)
        }
        fn dir_create(&self, path: &Path, recursive: bool) -> RuntimeResult<()> {
            self.inner.dir_create(path, recursive)
        }
        fn dir_remove(&self, path: &Path, recursive: bool) -> RuntimeResult<()> {
            self.inner.dir_remove(path, recursive)
        }
        fn dir_list(&self, path: &Path) -> RuntimeResult<Vec<PathBuf>> {
            self.inner.dir_list(path)
        }
        fn cwd(&self) -> RuntimeResult<PathBuf> {
            self.inner.cwd()
        }
        fn temp_dir(&self, template: &str) -> RuntimeResult<quarto_system_runtime::TempDir> {
            self.inner.temp_dir(template)
        }
        fn exec_pipe(&self, command: &str, args: &[&str], stdin: &[u8]) -> RuntimeResult<Vec<u8>> {
            self.inner.exec_pipe(command, args, stdin)
        }
        fn exec_command(
            &self,
            command: &str,
            args: &[&str],
            stdin: Option<&[u8]>,
        ) -> RuntimeResult<CommandOutput> {
            self.inner.exec_command(command, args, stdin)
        }
        fn env_get(&self, name: &str) -> RuntimeResult<Option<String>> {
            self.inner.env_get(name)
        }
        fn env_all(&self) -> RuntimeResult<HashMap<String, String>> {
            self.inner.env_all()
        }
        async fn fetch_url(&self, url: &str) -> RuntimeResult<(Vec<u8>, String)> {
            self.inner.fetch_url(url).await
        }
        fn os_name(&self) -> &'static str {
            self.inner.os_name()
        }
        fn arch(&self) -> &'static str {
            self.inner.arch()
        }
        fn cpu_time(&self) -> RuntimeResult<u64> {
            self.inner.cpu_time()
        }
        fn xdg_dir(&self, kind: XdgDirKind, subpath: Option<&Path>) -> RuntimeResult<PathBuf> {
            self.inner.xdg_dir(kind, subpath)
        }
        fn stdout_write(&self, data: &[u8]) -> RuntimeResult<()> {
            self.inner.stdout_write(data)
        }
        fn stderr_write(&self, data: &[u8]) -> RuntimeResult<()> {
            self.inner.stderr_write(data)
        }
    }
}
