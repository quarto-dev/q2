//! The website search index of a static-preview session, built behind
//! the pages instead of in front of them (bd-static-first-page-rgtdljr8).
//!
//! On a large site the Pagefind bundle takes longer to build than every
//! page takes to render, and no page needs it in order to be displayed.
//! So a session renders with
//! [`ProjectPipeline::with_deferred_search`](quarto_core::project::orchestrator::ProjectPipeline::with_deferred_search):
//! each render returns as soon as its pages can be served and leaves a
//! [`SearchJob`] behind, and this module runs those jobs one at a time on
//! their own thread while the session serves, watches and re-renders.
//!
//! The reader of a page sees one of three things when they search:
//! the index of this render; for a few seconds after an edit, the index
//! of the previous one; or, when there is no index at all yet or it is
//! being replaced on disk, the [`SearchGate`]'s "being built" answer.

use std::time::Instant;

use quarto_core::project::search::DeferredSearch;
use quarto_core::project::search::writer::SearchJob;
use quarto_preview::static_mode::SearchGate;
use quarto_system_runtime::NativeRuntime;
use tracing::{debug, warn};

/// Which job runs next. Pure bookkeeping, generic so it is tested
/// without building an index.
///
/// At most one job runs at a time: two would write the same directory.
/// At most one waits: a job carries every page of the site, so a newer
/// one makes an older one that has not started pointless.
#[derive(Debug)]
pub(super) struct SearchQueue<J> {
    waiting: Option<J>,
    running: bool,
    /// Whether the index on disk is known to match the last render: a
    /// job this session ran has completed and none was queued since.
    /// False at the start of a session, whatever is on disk, because an
    /// earlier session may have been stopped with a job unfinished.
    current: bool,
}

impl<J> Default for SearchQueue<J> {
    fn default() -> Self {
        Self {
            waiting: None,
            running: false,
            current: false,
        }
    }
}

impl<J> SearchQueue<J> {
    /// A render finished and left `job`. `changed` is whether that
    /// render changed what the index covers. Returns the job to start
    /// now, if any.
    ///
    /// An unchanged job is dropped when the index is current, and also
    /// when a job is running or waiting: that one already carries the
    /// same pages.
    pub(super) fn offer(&mut self, job: J, changed: bool) -> Option<J> {
        let nothing_under_way = !self.running && self.waiting.is_none();
        if changed || (!self.current && nothing_under_way) {
            self.waiting = Some(job);
            self.current = false;
        }
        self.start_waiting()
    }

    /// The running job ended. Returns the job to start now, if any.
    pub(super) fn finished(&mut self, ok: bool) -> Option<J> {
        self.running = false;
        // A failed job leaves the index stale: the next render's job
        // runs even if that render changes nothing.
        self.current = ok && self.waiting.is_none();
        self.start_waiting()
    }

    pub(super) fn is_idle(&self) -> bool {
        !self.running && self.waiting.is_none()
    }

    fn start_waiting(&mut self) -> Option<J> {
        if self.running {
            return None;
        }
        let job = self.waiting.take()?;
        self.running = true;
        Some(job)
    }
}

/// Runs a session's search jobs and keeps the server's [`SearchGate`]
/// in step with what is on disk.
pub(super) struct SearchIndexer {
    slot: DeferredSearch,
    gate: SearchGate,
    queue: SearchQueue<SearchJob>,
    done_tx: tokio::sync::mpsc::UnboundedSender<bool>,
    done_rx: tokio::sync::mpsc::UnboundedReceiver<bool>,
}

impl SearchIndexer {
    pub(super) fn new() -> Self {
        let (done_tx, done_rx) = tokio::sync::mpsc::unbounded_channel();
        Self {
            slot: DeferredSearch::default(),
            gate: SearchGate::default(),
            queue: SearchQueue::default(),
            done_tx,
            done_rx,
        }
    }

    /// The slot every render of the session leaves its job in.
    pub(super) fn slot(&self) -> DeferredSearch {
        self.slot.clone()
    }

    /// The gate for the session's server.
    pub(super) fn gate(&self) -> SearchGate {
        self.gate.clone()
    }

    /// A render ended; `reported` is whether it ran to a report (it did
    /// not abort or panic). Takes the job it left, if any.
    pub(super) fn after_render(&mut self, reported: bool) {
        match self.slot.take() {
            Some(job) => {
                if let Some(rel) = index_dir_url(&job) {
                    self.gate.set_index_dir(&rel);
                }
                let changed = job.changed();
                if let Some(job) = self.queue.offer(job, changed) {
                    self.start(job);
                }
            }
            // A render that got as far as its report and left no job has
            // no index to build (search is off, or this is not a
            // website): nothing is coming, so nothing is held back.
            None if reported && self.queue.is_idle() => self.gate.set_available(true),
            None => {}
        }
    }

    /// A re-render reported errors. Its pages stay as the last good
    /// render left them, and so does the index: the job this render
    /// left (which no longer covers the pages that failed) is dropped.
    /// The next clean render sees those pages' captures as changed and
    /// rebuilds.
    pub(super) fn after_failed_render(&mut self) {
        drop(self.slot.take());
    }

    /// Resolves when the running job ends. Pending while none runs.
    pub(super) async fn job_ended(&mut self) -> bool {
        // The indexer holds a sender, so `recv` never yields `None`.
        self.done_rx.recv().await.unwrap_or(false)
    }

    /// The job [`Self::job_ended`] reported is done; start the next.
    pub(super) fn after_job(&mut self, ok: bool) {
        if let Some(job) = self.queue.finished(ok) {
            self.start(job);
        }
    }

    fn start(&mut self, job: SearchJob) {
        let runtime = NativeRuntime::new();
        // With an index from an earlier render on disk, searches keep
        // answering from it (stale by one edit) until the new one is
        // written. Without one there is nothing to answer from.
        if !job.has_index_on_disk(&runtime) {
            self.gate.set_available(false);
        }
        let gate = self.gate.clone();
        let done_tx = self.done_tx.clone();
        // A plain thread, not `spawn_blocking`: dropping the tokio
        // runtime waits for its blocking tasks, and Ctrl-C should not
        // wait seconds for an index nobody will read. A thread still
        // running at exit is cut off; the next session rebuilds
        // (`SearchQueue::current` starts false).
        let spawned = std::thread::Builder::new()
            .name("q2-preview-search".into())
            .spawn(move || {
                let started = Instant::now();
                let ok = run_job(job, &gate, &runtime);
                super::record_latency_value("preview.search", "search_ms", started.elapsed());
                let _ = done_tx.send(ok);
            });
        if let Err(e) = spawned {
            warn!(error = %e, "could not start the search indexer thread; search is stale");
            self.gate.set_available(true);
            let _ = self.done_tx.send(false);
        }
    }
}

/// Build, then write. The gate is shut for exactly the write: before
/// it the old index is whole, after it the new one is.
fn run_job(job: SearchJob, gate: &SearchGate, runtime: &NativeRuntime) -> bool {
    let built = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.build())) {
        Ok(Ok(built)) => built,
        Ok(Err(message)) => {
            eprintln!(
                "Warning: could not build the website search index: {message}. \
                 Pages are served, but search will not work."
            );
            gate.set_available(true);
            return false;
        }
        Err(_) => {
            eprintln!("Warning: the website search indexer panicked; search will not work.");
            gate.set_available(true);
            return false;
        }
    };
    gate.set_available(false);
    let written = built.write(runtime);
    // Open again even after a failed write: a 503 that never ends would
    // say "being built" about an index nobody is building.
    gate.set_available(true);
    match written {
        Ok(()) => {
            debug!("search index written");
            true
        }
        Err(e) => {
            eprintln!("Warning: could not write the website search index: {e}");
            false
        }
    }
}

/// `site_libs/quarto-search`: the index directory as a URL path under
/// the server root.
fn index_dir_url(job: &SearchJob) -> Option<String> {
    let rel = job.search_lib_dir().strip_prefix(job.output_dir()).ok()?;
    Some(quarto_util::to_forward_slashes(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_job_of_a_session_runs_even_when_nothing_changed() {
        // An earlier session may have left the capture cache ahead of
        // the index on disk; only a job we ran proves they agree.
        let mut q = SearchQueue::default();
        assert_eq!(q.offer("boot", false), Some("boot"));
    }

    #[test]
    fn an_unchanged_job_is_dropped_once_the_index_is_current() {
        let mut q = SearchQueue::default();
        assert_eq!(q.offer("boot", true), Some("boot"));
        assert_eq!(q.finished(true), None);
        assert_eq!(q.offer("same", false), None);
        assert!(q.is_idle());
    }

    #[test]
    fn a_changed_job_runs_at_once_when_idle() {
        let mut q = SearchQueue::default();
        q.offer("boot", true);
        q.finished(true);
        assert_eq!(q.offer("edit", true), Some("edit"));
    }

    #[test]
    fn a_changed_job_waits_for_the_running_one_and_the_newest_wins() {
        let mut q = SearchQueue::default();
        assert_eq!(q.offer("boot", true), Some("boot"));
        assert_eq!(q.offer("edit 1", true), None, "one job at a time");
        assert_eq!(q.offer("edit 2", true), None);
        assert!(!q.is_idle());
        assert_eq!(q.finished(true), Some("edit 2"), "edit 1 was superseded");
        assert_eq!(q.finished(true), None);
        assert!(q.is_idle());
    }

    #[test]
    fn an_unchanged_job_does_not_displace_or_follow_one_under_way() {
        let mut q = SearchQueue::default();
        assert_eq!(q.offer("boot", true), Some("boot"));
        // The running job already carries these pages.
        assert_eq!(q.offer("same", false), None);
        assert_eq!(q.finished(true), None);
        assert!(q.is_idle());
        // And the index is current afterwards.
        assert_eq!(q.offer("same again", false), None);
    }

    #[test]
    fn a_failed_job_makes_the_next_render_rebuild_even_unchanged() {
        let mut q = SearchQueue::default();
        q.offer("boot", true);
        assert_eq!(q.finished(false), None);
        assert_eq!(q.offer("same", false), Some("same"));
    }

    #[test]
    fn the_index_is_not_current_while_a_newer_job_waits() {
        let mut q = SearchQueue::default();
        q.offer("boot", true);
        q.offer("edit", true);
        assert_eq!(q.finished(true), Some("edit"));
        // "edit" fails: nothing current, so an unchanged render rebuilds.
        assert_eq!(q.finished(false), None);
        assert_eq!(q.offer("same", false), Some("same"));
    }
}
