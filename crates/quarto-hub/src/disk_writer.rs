//! Write edits from peers to the project directory shortly after they
//! arrive, instead of waiting for the periodic sync.
//!
//! Edits made on disk reach the documents through the file watcher within
//! moments. Edits made by peers (a browser, an upstream hub) change the
//! documents, and before this task reached disk only on the periodic sync
//! (`--sync-interval`, 30 s by default). This task subscribes to the
//! `changes()` stream of the index and of every file document, and syncs a
//! file once its document has been quiet for [`QUIET`] (at most
//! [`MAX_WAIT`] after its first change). The periodic sync stays, as a
//! fallback.
//!
//! Syncing a file from disk into its document changes the document too,
//! so the task hears about its own work; the next sync of that file finds
//! nothing to do, so nothing loops.
//!
//! See `claude-notes/plans/2026-12-08-hub-prompt-disk-writes.md`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use futures::StreamExt;
use samod::DocumentId;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tracing::{debug, warn};

use crate::context::SharedContext;

/// How long a document must go without changes before it is written.
const QUIET: Duration = Duration::from_millis(200);

/// The longest a changed document waits to be written, however often it
/// keeps changing: a file being typed into is written about this often.
const MAX_WAIT: Duration = Duration::from_secs(1);

/// The longest wait between attempts to find a file's document, which may
/// be listed in the index before it arrives from the peer that made it.
const MAX_FIND_BACKOFF: Duration = Duration::from_secs(5);

/// What changed.
enum Changed {
    /// The index document: its file set may differ.
    Index,
    /// The document of this project-relative path (`/`-separated, as in
    /// the index).
    File(String),
}

/// Sync files to disk as their documents change, until `shutdown_rx`
/// says true. Without a project there is nothing to write: it only waits.
pub async fn run_disk_writer(ctx: SharedContext, mut shutdown_rx: watch::Receiver<bool>) {
    let Some(root) = ctx.storage().project_root().map(Path::to_path_buf) else {
        let _ = shutdown_rx.wait_for(|&stop| stop).await;
        return;
    };

    let (tx, mut rx) = mpsc::unbounded_channel();
    let index_task = {
        let mut changes = ctx.index().handle().changes();
        let tx = tx.clone();
        tokio::spawn(async move {
            while changes.next().await.is_some() {
                if tx.send(Changed::Index).is_err() {
                    break;
                }
            }
        })
    };
    let mut subscriptions = Subscriptions::default();
    subscriptions.refresh(&ctx, &tx);

    let mut index_changed = false;
    let mut files: HashSet<String> = HashSet::new();
    // When to write: QUIET after the last change, MAX_WAIT after the first.
    let mut due: Option<(Instant, Instant)> = None;

    loop {
        let wake = due.map(|(quiet, max)| quiet.min(max));
        tokio::select! {
            changed = rx.recv() => {
                let Some(changed) = changed else { break };
                match changed {
                    Changed::Index => index_changed = true,
                    Changed::File(path) => {
                        files.insert(path);
                    }
                }
                let now = Instant::now();
                due = Some(match due {
                    None => (now + QUIET, now + MAX_WAIT),
                    Some((_, max)) => (now + QUIET, max),
                });
            }
            () = sleep_until(wake) => {
                due = None;
                let file_set_changed =
                    std::mem::take(&mut index_changed) && subscriptions.refresh(&ctx, &tx);
                write(&ctx, &root, std::mem::take(&mut files), file_set_changed).await;
            }
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }

    index_task.abort();
    subscriptions.clear();
    debug!("Disk writer stopped");
}

/// Sleep until `when`, or forever without one.
async fn sleep_until(when: Option<Instant>) {
    match when {
        Some(when) => tokio::time::sleep_until(when).await,
        None => std::future::pending().await,
    }
}

/// Write the changed `files` to disk. A full sync when the index's file
/// set changed or a file is not on disk yet: only it creates files.
async fn write(ctx: &SharedContext, root: &Path, files: HashSet<String>, file_set_changed: bool) {
    let paths: Vec<PathBuf> = files.iter().map(|rel| absolute(root, rel)).collect();
    if file_set_changed || paths.iter().any(|path| !path.exists()) {
        let result = ctx.sync_all().await;
        debug!(
            automerge_changed = result.automerge_changed,
            both_changed = result.both_changed,
            errors = result.errors.len(),
            "Wrote peer edits to disk (full sync)"
        );
        return;
    }
    for path in paths {
        match ctx.sync_file(&path).await {
            Ok(Some(result)) => {
                debug!(path = %path.display(), result = ?result, "Wrote peer edits to disk");
            }
            Ok(None) => {}
            Err(e) => warn!(path = %path.display(), error = %e, "Failed to sync file"),
        }
    }
}

/// `rel`, an index path, under `root`, one component at a time so that it
/// gets native separators.
fn absolute(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// One task per file document, forwarding its changes.
#[derive(Default)]
struct Subscriptions {
    /// Index path → (document id, the task listening to it).
    by_path: HashMap<String, (String, JoinHandle<()>)>,
}

impl Subscriptions {
    /// Listen to the documents the index lists now, and stop listening to
    /// the others. True when the file set differs from the last call's.
    fn refresh(&mut self, ctx: &SharedContext, tx: &mpsc::UnboundedSender<Changed>) -> bool {
        let files = ctx.index().get_all_files();
        let mut changed = false;
        self.by_path.retain(|path, (doc_id, task)| {
            let keep = files.get(path) == Some(doc_id);
            if !keep {
                task.abort();
                changed = true;
            }
            keep
        });
        for (path, doc_id) in files {
            if self.by_path.contains_key(&path) {
                continue;
            }
            changed = true;
            let task = tokio::spawn(forward_changes(
                ctx.clone(),
                doc_id.clone(),
                path.clone(),
                tx.clone(),
            ));
            self.by_path.insert(path, (doc_id, task));
        }
        changed
    }

    fn clear(&mut self) {
        for (_, (_, task)) in self.by_path.drain() {
            task.abort();
        }
    }
}

/// Find the document of `path` and send [`Changed::File`] on each of its
/// changes. Its document may not have arrived yet, so finding it is
/// retried; once found, one change is sent for the content it came with.
async fn forward_changes(
    ctx: SharedContext,
    doc_id: String,
    path: String,
    tx: mpsc::UnboundedSender<Changed>,
) {
    let bare = doc_id.strip_prefix("automerge:").unwrap_or(&doc_id);
    let Ok(id) = DocumentId::from_str(bare) else {
        warn!(path = %path, "The index lists an invalid document id");
        return;
    };
    let mut backoff = Duration::from_millis(100);
    let handle = loop {
        match ctx.repo().find(id.clone()).await {
            Ok(Some(handle)) => break handle,
            Ok(None) => {
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_FIND_BACKOFF);
            }
            Err(_stopped) => return,
        }
    };
    let mut changes = handle.changes();
    if tx.send(Changed::File(path.clone())).is_err() {
        return;
    }
    while changes.next().await.is_some() {
        if tx.send(Changed::File(path.clone())).is_err() {
            return;
        }
    }
}
