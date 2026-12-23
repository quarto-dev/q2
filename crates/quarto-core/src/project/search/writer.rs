/*
 * project/search/writer.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Post-render search index writes (bd-eip0naf4).
 */

//! The emit half of website search: turn the capture records of a
//! render into the Pagefind bundle, its manifest, and `search.json`.
//!
//! In two steps. [`plan_search_index`] runs from
//! `WebsiteProjectType::post_resources`, after every other producer of
//! output-dir files: it refreshes the capture cache and returns a
//! [`SearchJob`]. The job builds and writes the index; `q2 render` runs
//! it at once, and `q2 preview --static` runs it after the render has
//! returned, so pages are served without waiting for it
//! (bd-static-first-page-rgtdljr8). Together they write:
//!
//! - `<output>/<lib_dir>/quarto-search/pagefind/…` — the bundle from
//!   [`build_bundle`](super::index_writer::build_bundle). The directory
//!   is replaced wholesale on every run: chunk and fragment names are
//!   content hashes, so stale files from a previous run would
//!   otherwise accumulate.
//! - `<output>/<lib_dir>/quarto-search/manifest.json` — what a
//!   federated parent reads before merging this site's index
//!   ([`SearchManifest`]).
//! - `<output>/search.json` — Quarto 1's record array
//!   ([`super::records`]), only when
//!   [`SearchOptions::search_json`](super::SearchOptions::search_json)
//!   is on (by default: when Algolia is configured). Otherwise the
//!   records are not even extracted: on a large site they cost more
//!   than the Pagefind bundle, and q2's own search box never reads
//!   them.
//!
//! ## Incremental renders
//!
//! A `RenderMode::Subset` render re-renders some pages; the index must
//! still cover the rest. The writer keeps one cache file per indexed
//! page under `<project>/.quarto/search/pages/`, holding the page's
//! [`CaptureRecord`]:
//!
//! - a page captured this run refreshes its cache file (or deletes it,
//!   for a [`CaptureRecord::Excluded`] page — the page rendered and
//!   opted out, so a cache entry from before the opt-out is stale);
//! - a page without a record this run (not rendered) is read from its
//!   cache file;
//! - cache files for pages no longer in the project are deleted.
//!
//! Pages that were neither rendered nor cached are summarized in one
//! informational note (they join the index on the next full render).
//!
//! ## Turning search off
//!
//! `website.search: false` removes the outputs a previous run wrote
//! (`<lib_dir>/quarto-search/`, and `search.json` as below) so a site
//! cannot keep serving an index it no longer maintains.
//!
//! When `search.json` is not wanted, or a run has no pages to index,
//! a `search.json` left by a previous run is removed **if it is
//! unchanged since this writer wrote it**: `.quarto/search/state.json`
//! records the SHA-256 of the bytes written, and a file whose contents
//! differ (or that the state does not mention) is left alone. This is
//! a best-effort courtesy for this one file, not a general guarantee
//! about files in the output directory.

#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_system_runtime::{PathKind, SystemRuntime};
use sha2::{Digest, Sha256};

use crate::Result;
use crate::artifact::ArtifactStore;
use crate::error::QuartoError;
use crate::project::ProjectContext;
use crate::project::index::ProjectIndex;

use super::capture::{
    CaptureRecord, PageCapture, artifact_key, profile_is_indexable, synthesize_document,
};
use super::index_writer::{Bundle, IndexPage, build_bundle};
use super::records::extract_records;
use super::{PAGEFIND_BUNDLE_SUBDIR, SEARCH_LIB_SUBDIR, resolve_website_search};

/// `manifest.json` next to the bundle. Read by a federated parent
/// before it merges this site's index (plan: "Federated search across
/// sites", constraint 1).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SearchManifest {
    /// Manifest format version.
    pub version: u32,
    /// The Quarto version that wrote the bundle.
    pub quarto: String,
    /// The Pagefind version (index format and runtime) of the bundle.
    /// A parent must not merge a bundle whose version differs from its
    /// own runtime's.
    pub pagefind: String,
    /// Site title, the default result context for merged hits.
    pub title: Option<String>,
    /// Languages present in the bundle (`pagefind-entry.json`).
    pub languages: Vec<String>,
    /// Bundle directory relative to this manifest.
    pub bundle: String,
    /// Indexed page count.
    pub pages: usize,
}

pub const MANIFEST_VERSION: u32 = 1;

/// `.quarto/search/state.json`: what this writer produced outside its
/// own lib subdirectory, so it can clean up when search (or
/// `search.json`) is turned off.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct WriterState {
    version: u32,
    /// Version 1 only: `search.json` at the output root was written by
    /// us. Kept so a site rendered by a v1 writer has its file removed
    /// once when `search.json` turns off; v2 writes `false`.
    #[serde(default)]
    search_json: bool,
    /// SHA-256 (hex) of the `search.json` bytes this writer last wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    search_json_sha256: Option<String>,
}

const STATE_VERSION: u32 = 2;

/// Where a site's search index lives. Owned, so a [`SearchJob`] can
/// outlive the render that planned it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SearchPaths {
    project_dir: PathBuf,
    output_dir: PathBuf,
    /// `<output>/<lib_dir>/quarto-search`.
    search_lib: PathBuf,
}

impl SearchPaths {
    fn new(project: &ProjectContext, lib_dir: &str) -> Self {
        Self {
            project_dir: project.dir.clone(),
            output_dir: project.output_dir.clone(),
            search_lib: project.output_dir.join(lib_dir).join(SEARCH_LIB_SUBDIR),
        }
    }

    fn state_dir(&self) -> PathBuf {
        self.project_dir.join(".quarto").join("search")
    }

    fn cache_dir(&self) -> PathBuf {
        self.state_dir().join("pages")
    }

    fn state_path(&self) -> PathBuf {
        self.state_dir().join("state.json")
    }

    fn cache_file_for(&self, href: &str) -> PathBuf {
        let digest = Sha256::digest(href.as_bytes());
        self.cache_dir()
            .join(format!("{}.json", &hex::encode(digest)[..24]))
    }

    fn bundle_dir(&self) -> PathBuf {
        self.search_lib.join(PAGEFIND_BUNDLE_SUBDIR)
    }

    fn manifest_path(&self) -> PathBuf {
        self.search_lib.join("manifest.json")
    }
}

fn io_err(what: &str, path: &Path, err: impl std::fmt::Display) -> QuartoError {
    QuartoError::Io(std::io::Error::other(format!(
        "search index: could not {what} `{}`: {err}",
        path.display()
    )))
}

fn read_state(paths: &SearchPaths, runtime: &dyn SystemRuntime) -> WriterState {
    runtime
        .file_read(&paths.state_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_state(
    paths: &SearchPaths,
    runtime: &dyn SystemRuntime,
    search_json_sha256: Option<String>,
) -> Result<()> {
    let state = WriterState {
        version: STATE_VERSION,
        search_json: false,
        search_json_sha256,
    };
    let state_file = paths.state_path();
    runtime
        .file_write(
            &state_file,
            serde_json::to_string(&state)
                .expect("state serializes")
                .as_bytes(),
        )
        .map_err(|e| io_err("write", &state_file, e))
}

/// Remove `<output>/search.json` if `state` says this writer wrote it
/// and (for a v2 state) its bytes are unchanged since. See the module
/// docs, "Turning search off".
fn remove_own_search_json(
    paths: &SearchPaths,
    state: &WriterState,
    runtime: &dyn SystemRuntime,
) -> Result<()> {
    let path = paths.output_dir.join("search.json");
    let ours = match &state.search_json_sha256 {
        Some(expected) => runtime
            .file_read(&path)
            .is_ok_and(|bytes| &hex::encode(Sha256::digest(&bytes)) == expected),
        None => state.search_json,
    };
    if ours {
        remove_if_present(&path, runtime)?;
    }
    Ok(())
}

/// Remove `path` if it exists; `Ok(true)` when something was removed.
fn remove_if_present(path: &Path, runtime: &dyn SystemRuntime) -> Result<bool> {
    match runtime.path_exists(path, None) {
        Ok(true) => {
            let is_dir = runtime
                .path_exists(path, Some(PathKind::Directory))
                .unwrap_or(false);
            if is_dir {
                runtime
                    .dir_remove(path, true)
                    .map_err(|e| io_err("remove", path, e))?;
            } else {
                runtime
                    .file_remove(path)
                    .map_err(|e| io_err("remove", path, e))?;
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Remove everything a previous run wrote. Used when search is off.
fn remove_outputs(paths: &SearchPaths, runtime: &dyn SystemRuntime) -> Result<()> {
    let state = read_state(paths, runtime);
    remove_if_present(&paths.search_lib, runtime)?;
    remove_own_search_json(paths, &state, runtime)?;
    remove_if_present(&paths.state_dir(), runtime)?;
    Ok(())
}

/// The cheap, render-bound half of the search write: refresh the
/// per-page capture cache from this run's artifacts and gather every
/// indexable page. Returns the [`SearchJob`] that builds and writes the
/// index from them, or `None` when there is no index to write (not a
/// website, or search is off, in which case earlier outputs are removed
/// here).
///
/// Split from the build so `q2 preview --static` can serve pages while
/// the index, which dominates a large site's render, is built behind
/// them (bd-static-first-page-rgtdljr8). The job owns everything it
/// needs and touches neither the capture cache nor any page, so it may
/// run after the render that planned it has returned.
pub(crate) fn plan_search_index(
    project: &ProjectContext,
    index: &ProjectIndex,
    project_artifacts: &ArtifactStore,
    lib_dir: &str,
    runtime: &dyn SystemRuntime,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Result<Option<SearchJob>> {
    let Some(meta) = project.config.metadata.as_ref() else {
        return Ok(None);
    };
    let paths = SearchPaths::new(project, lib_dir);
    let Some(opts) = resolve_website_search(meta, diagnostics) else {
        remove_outputs(&paths, runtime)?;
        return Ok(None);
    };

    // ── Collect this run's pages: fresh captures, else the cache. ──
    let cache = paths.cache_dir();
    let mut pages: Vec<PageCapture> = Vec::new();
    let mut live_cache_files: Vec<PathBuf> = Vec::new();
    // Whether this run changed what the index covers: a capture that
    // differs from the cached one, or a page that left the index.
    let mut changed = false;
    // Pages neither rendered this run nor cached: expected on a Subset
    // render of a site that has never been fully rendered, so this is
    // one informational note, not a warning per page (a warning would
    // fail `--strict` hundreds of times over on `q2 render page.qmd`).
    let mut missing: Vec<String> = Vec::new();
    for profile in index.profiles() {
        let href = &profile.output_href;
        let cache_file = paths.cache_file_for(href);
        if !profile_is_indexable(index, profile) {
            changed |= remove_if_present(&cache_file, runtime)?;
            continue;
        }
        match project_artifacts.get(&artifact_key(href)) {
            Some(artifact) => match CaptureRecord::from_json(&artifact.as_string()) {
                Some(CaptureRecord::Page(page)) => {
                    let capture = artifact.as_string();
                    let cached = runtime.file_read(&cache_file).ok();
                    if cached.as_deref() != Some(capture.as_bytes()) {
                        changed = true;
                        runtime
                            .file_write(&cache_file, capture.as_bytes())
                            .map_err(|e| io_err("write", &cache_file, e))?;
                    }
                    live_cache_files.push(cache_file);
                    pages.push(page);
                }
                // Rendered this run and opted out, or unreadable:
                // either way the page is not in the index now.
                Some(CaptureRecord::Excluded) | None => {
                    changed |= remove_if_present(&cache_file, runtime)?;
                }
            },
            None => {
                // Not rendered this run: reuse the previous capture.
                match runtime
                    .file_read(&cache_file)
                    .ok()
                    .and_then(|bytes| CaptureRecord::from_json(&String::from_utf8_lossy(&bytes)))
                {
                    Some(CaptureRecord::Page(page)) => {
                        live_cache_files.push(cache_file);
                        pages.push(page);
                    }
                    _ => missing.push(href.clone()),
                }
            }
        }
    }
    if !missing.is_empty() {
        let shown: Vec<&str> = missing.iter().take(3).map(String::as_str).collect();
        let more = missing.len().saturating_sub(shown.len());
        diagnostics.push(
            DiagnosticMessageBuilder::info(format!(
                "Search index is missing {} page{} not rendered in this run",
                missing.len(),
                if missing.len() == 1 { "" } else { "s" }
            ))
            .problem(format!(
                "{}{} were neither rendered this run nor captured by a previous one; \
                 they join the index on the next full render.",
                shown.join(", "),
                if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                }
            ))
            .build(),
        );
    }
    // Prune cache files for pages that left the project.
    if let Ok(entries) = runtime.dir_list(&cache) {
        for entry in entries {
            if entry.extension().is_some_and(|e| e == "json")
                && !live_cache_files.iter().any(|keep| keep == &entry)
            {
                changed |= remove_if_present(&entry, runtime)?;
            }
        }
    }
    pages.sort_by(|a, b| a.href.cmp(&b.href));

    Ok(Some(SearchJob {
        paths,
        pages,
        search_json: opts.search_json,
        title: crate::project::website_config::website_title(meta),
        changed,
    }))
}

/// Where a render leaves its [`SearchJob`] when the caller asked to run
/// it itself (`ProjectPipeline::with_deferred_search`). Shared: the
/// caller keeps one clone and takes the job after the render returns.
#[derive(Debug, Clone, Default)]
pub struct DeferredSearch(std::sync::Arc<std::sync::Mutex<Option<SearchJob>>>);

impl DeferredSearch {
    /// Replace the slot's contents with this render's job (or with
    /// nothing, when the render has no index to build).
    pub(crate) fn put(&self, job: Option<SearchJob>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = job;
    }

    /// Take the job out, leaving the slot empty.
    pub fn take(&self) -> Option<SearchJob> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// The expensive half of the search write: build the Pagefind bundle
/// from the planned pages, then write it. See [`plan_search_index`].
#[derive(Debug, Clone)]
pub struct SearchJob {
    paths: SearchPaths,
    pages: Vec<PageCapture>,
    search_json: bool,
    title: Option<String>,
    changed: bool,
}

impl SearchJob {
    /// Whether the render that planned this job changed what the index
    /// covers, compared with the capture cache it found. `false` does
    /// *not* mean the bundle on disk is current: an earlier job may
    /// never have run. A caller that skips unchanged jobs must itself
    /// know that the last job it was given completed.
    pub fn changed(&self) -> bool {
        self.changed
    }

    /// `<output>/<lib_dir>/quarto-search`: the directory holding the
    /// manifest and the bundle, the only files a job writes besides
    /// `<output>/search.json`.
    pub fn search_lib_dir(&self) -> &Path {
        &self.paths.search_lib
    }

    /// The output directory the job writes under.
    pub fn output_dir(&self) -> &Path {
        &self.paths.output_dir
    }

    /// Whether a manifest from an earlier job is on disk, i.e. whether
    /// there is an index (possibly stale) to search meanwhile.
    pub fn has_index_on_disk(&self, runtime: &dyn SystemRuntime) -> bool {
        runtime
            .path_exists(&self.paths.manifest_path(), None)
            .unwrap_or(false)
    }

    /// Build the bundle in memory. No file is read or written, so the
    /// index on disk stays whole and searchable while this runs. `Err`
    /// is Pagefind's message.
    pub fn build(self) -> std::result::Result<BuiltSearch, String> {
        let index_pages: Vec<IndexPage> = self
            .pages
            .iter()
            .map(|p| IndexPage {
                url: p.href.clone(),
                html: synthesize_document(p),
            })
            .collect();
        // Pagefind's indexing is single-threaded for most of its run (each
        // `add_html_file` holds the index lock while it parses the page), so
        // when `search.json` is wanted, extract its records on a second
        // thread meanwhile; that took ~1 s on a 1600-page site, all on the
        // critical path. `QUARTO_JOBS=1` keeps everything on this thread.
        // Extraction is pure (no I/O), so doing it before the bundle result
        // is known only wastes work on the error path.
        let pages = &self.pages;
        let (bundle_result, early_records) =
            if self.search_json && crate::project::orchestrator::worker_count() > 1 {
                std::thread::scope(|scope| {
                    let extraction =
                        scope.spawn(|| pages.iter().flat_map(extract_records).collect::<Vec<_>>());
                    let bundle_result = build_bundle(index_pages);
                    let records = extraction
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                    (bundle_result, Some(records))
                })
            } else {
                (build_bundle(index_pages), None)
            };
        let bundle = bundle_result?;
        let records_json = self.search_json.then(|| {
            let records: Vec<_> = early_records
                .unwrap_or_else(|| self.pages.iter().flat_map(extract_records).collect());
            serde_json::to_string_pretty(&records).expect("records serialize")
        });
        Ok(BuiltSearch {
            paths: self.paths,
            page_count: self.pages.len(),
            title: self.title,
            bundle,
            records_json,
        })
    }

    /// [`Self::build`] then [`BuiltSearch::write`]. A bundle that cannot
    /// be built is a warning, not an error: the site rendered.
    pub fn run(
        self,
        runtime: &dyn SystemRuntime,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> Result<()> {
        match self.build() {
            Ok(built) => built.write(runtime),
            Err(err) => {
                diagnostics.push(build_failure_warning(&err));
                Ok(())
            }
        }
    }
}

/// The warning for a bundle Pagefind could not build.
pub fn build_failure_warning(err: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning("Could not build the website search index")
        .problem(format!(
            "{err}. The site rendered, but search will not work."
        ))
        .build()
}

/// A built index, not yet on disk. See [`SearchJob::build`].
#[derive(Debug, Clone)]
pub struct BuiltSearch {
    paths: SearchPaths,
    page_count: usize,
    title: Option<String>,
    bundle: Bundle,
    /// `search.json`, when wanted.
    records_json: Option<String>,
}

impl BuiltSearch {
    /// Write the bundle (replaced wholesale), the manifest and
    /// `search.json`. Between the first removal and the last write the
    /// directory holds neither the old index nor the new one.
    pub fn write(self, runtime: &dyn SystemRuntime) -> Result<()> {
        let paths = &self.paths;
        let bundle_dir = paths.bundle_dir();
        remove_if_present(&bundle_dir, runtime)?;
        if self.page_count == 0 {
            // Nothing to search: leave no bundle behind, like Quarto 1
            // (which never wrote an empty search.json).
            remove_if_present(&paths.search_lib, runtime)?;
            remove_own_search_json(paths, &read_state(paths, runtime), runtime)?;
            return write_state(paths, runtime, None);
        }
        for file in &self.bundle.files {
            let path = bundle_dir.join(&file.path);
            runtime
                .file_write(&path, &file.contents)
                .map_err(|e| io_err("write", &path, e))?;
        }

        let languages = self
            .bundle
            .files
            .iter()
            .find(|f| f.path.to_string_lossy() == "pagefind-entry.json")
            .and_then(|f| serde_json::from_slice::<serde_json::Value>(&f.contents).ok())
            .and_then(|entry| {
                entry["languages"]
                    .as_object()
                    .map(|langs| langs.keys().cloned().collect::<Vec<_>>())
            })
            .unwrap_or_default();
        let manifest = SearchManifest {
            version: MANIFEST_VERSION,
            quarto: crate::version().to_string(),
            pagefind: self.bundle.pagefind_version.clone(),
            title: self.title.clone(),
            languages,
            bundle: format!("{PAGEFIND_BUNDLE_SUBDIR}/"),
            pages: self.page_count,
        };
        let manifest_path = paths.manifest_path();
        let manifest_json = serde_json::to_string_pretty(&manifest).expect("manifest serializes");
        runtime
            .file_write(&manifest_path, manifest_json.as_bytes())
            .map_err(|e| io_err("write", &manifest_path, e))?;

        let Some(records_json) = &self.records_json else {
            remove_own_search_json(paths, &read_state(paths, runtime), runtime)?;
            return write_state(paths, runtime, None);
        };
        let search_json_path = paths.output_dir.join("search.json");
        runtime
            .file_write(&search_json_path, records_json.as_bytes())
            .map_err(|e| io_err("write", &search_json_path, e))?;
        write_state(
            paths,
            runtime,
            Some(hex::encode(Sha256::digest(records_json.as_bytes()))),
        )
    }
}
