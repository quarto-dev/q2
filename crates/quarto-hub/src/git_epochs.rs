//! Git-aware sync for the hub (GE-3, epic `2026-11-18-git-epochs-epic.md`).
//!
//! With [`GitTracking::Track`] the hub is a git-aware disk peer:
//!
//! - **The gate (G5).** `HubContext::sync_all` and `sync_file` ask the controller's synchronous `check()`
//!   first and skip everything while git is mid-operation. The same object is the [`SyncGate`] each sync
//!   pass consults again after reading a file and before it merges or writes.
//! - **The registry (G6, G17).** The hub creates the sidecar doc, writes the `repo` entry, and registers every
//!   participating file's doc under its blob at startup, only when the disk blob equals the HEAD blob.
//! - **Decisions (G2, G8, G9).** When the controller reports a decision, the hub classifies it. A commit moves
//!   registry entries forward and touches no index entry. A checkout runs the arrival rule per file, writes
//!   each sync checkpoint, and then changes the index once (flips, unlists, relists, new files).
//!
//! With [`GitTracking::Ignore`] (the default) none of this runs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use automerge::{Automerge, ChangeHash, ROOT, ReadDoc, transaction::Transactable};
use quarto_git_epochs::arrival::{
    ArrivalAction, ArrivalCaseInput, ArrivalCaseKind, Attached, Kind, Peer, Policy, arrival_case,
    normalize_text,
};
use quarto_git_epochs::baseline::disk_eq_synced;
use quarto_git_epochs::controller::{
    Action, Controller, ControllerOptions, Decision, GateMode, GateReason,
};
use quarto_git_epochs::decide::{
    DecideAction, DecideInput, DecideOutput, Role, Row, decide, plain_commits,
};
use quarto_git_epochs::numbers::{
    CLIENT_UNAVAILABLE_TIMEOUT_MS, CONTROLLER_TICK_PENDING_MS, MTIME_SKIP_MS,
};
use quarto_git_epochs::probe::{ControllerProbe, GitProbe, ProbeOptions, SubprocessProbe};
use quarto_git_epochs::registry::doc as regdoc;
use quarto_git_epochs::registry::{self, Entry, RegistryOp, RegistryView};
use quarto_git_epochs::vocabulary::{DISCARD_CHANGE_MESSAGE, EventKind};
use quarto_util::to_forward_slashes;
use samod::{DocHandle, DocumentId, Repo};
use serde::Serialize;
use sha1::{Digest, Sha1};
use tracing::{debug, info, warn};

use crate::context::HubContext;
use crate::error::{Error, Result};
use crate::index::{IndexDocument, RepoIdentity};
use crate::resource::{
    self, compute_hash, create_binary_document, detect_mime_type, read_binary_content,
};
use crate::server::OnFileChangedCallback;
use crate::sync::{
    CommitInfo, DiskWritePolicy, NoGate, SyncGate, SyncResult, sync_binary_document_gated,
    sync_document_gated,
};
use crate::sync_state::{SyncState, sha256_hash};

/// Whether the hub follows git (`--git track`, GE-4). Default: ignore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitTracking {
    #[default]
    Ignore,
    Track,
}

/// One entry of the status route's decision list (G33): what the hub did, when, to which files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionRecord {
    /// A shared event name (`flipped`, `joined`, `seeded`, `moved-forward`, ...).
    pub kind: String,
    pub time_ms: u64,
    pub files: Vec<String>,
    /// The decision row (`"1"` to `"6"`), or `"-"` for a forced re-evaluation, which runs no decision.
    pub row: String,
    /// The arrival case (`create`, `attach`, or `join`); `None` for a decision that did not arrive.
    pub arrival: Option<String>,
}

/// What `GET /api/preview/git-status` reports (GE-4 serves it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitStatus {
    pub tracking: bool,
    pub paused: bool,
    pub pending: bool,
    pub markers: Vec<String>,
    /// At most the last 20 decisions, oldest first.
    pub decisions: Vec<DecisionRecord>,
}

const DECISION_HISTORY: usize = 20;

/// Seams for tests (and for GE-4 and GE-13). Production code never sets them.
#[derive(Default)]
pub struct GitTestHooks {
    /// Runs after a sync reads a file (the argument is the relative path), before the gate is asked again.
    pub after_read: Mutex<Option<Box<dyn FnMut(&str) + Send>>>,
    /// Ordering log: `checkpoint:<path>` for each checkpoint, then `index`, then `registry`.
    pub events: Mutex<Vec<String>>,
    /// When it returns true for a path, attaching that file's canonical doc fails.
    pub fail_attach: Mutex<Option<Box<dyn Fn(&str) -> bool + Send>>>,
    /// When it returns an error kind for a path, reading that file fails with it.
    pub fail_read: Mutex<Option<Box<dyn Fn(&str) -> Option<std::io::ErrorKind> + Send>>>,
    /// Attach wait override in milliseconds; 0 means the default.
    pub attach_timeout_ms: AtomicU64,
    /// While set, `git_tick_at` does nothing: a decision stays pending for a test to inspect.
    pub hold_decisions: AtomicBool,
    /// Canonical-doc fetches in flight right now (arrival waits on all of them at once).
    pub attach_in_flight: AtomicUsize,
    /// The most canonical-doc fetches that were in flight together. A count, not a clock: it is 3 for three docs fetched
    /// concurrently and 1 if they were fetched one after another, whatever the load on the machine.
    pub attach_max_in_flight: AtomicUsize,
    /// Test-only row log (decision rows of the per-file decision): one group per non-forced decision in which at
    /// least one candidate ran. A group holds `(path, row)` for every participating file of that decision, the
    /// row spelled as `Row::as_str` (`"1"` to `"6"`), and `-` for a file that was not a candidate (or that the
    /// decision dropped). Never cleared by the hub. It stays a test-only log (not the status route's decision ring)
    /// because rows 1 and `-` produce no ring record, and recording one per file per decision would flood the
    /// 20-entry ring (every `git add` changes the index and decides every file).
    pub rows: Mutex<Vec<Vec<(String, String)>>>,
    /// Relative paths whose document loses its sync checkpoint at the start of the next `switch`, so a test can
    /// build a file with no usable baseline. Drained when read.
    pub forget_checkpoint: Mutex<Vec<String>>,
    /// Incremented by [`GitEpochs::request_decision`]: the decisions the hub itself asked for (the disk-event
    /// backstop and the stale-blob guard). The controller's own triggers do not count.
    pub decisions_requested: AtomicUsize,
    /// While set, the `cat_blobs` call in `switch` fails (the `cands.clear()` path).
    pub fail_cat_blobs: AtomicBool,
    /// For a path it returns true for, `switch` leaves `blob_found` false.
    pub missing_blob: Mutex<Option<Box<dyn Fn(&str) -> bool + Send>>>,
    /// While set, `switch` behaves as if the sidecar did not exist.
    pub no_sidecar: AtomicBool,
    /// Runs with the relative path after the decision measured the disk and before arrival creates, writes, or
    /// registers anything for the file: a test writes new text from it (the disk guard, decision AQ).
    pub before_arrival_write: Mutex<Option<Box<dyn FnMut(&str) + Send>>>,
}

/// Counts one canonical-doc fetch as in flight until it is dropped.
struct InFlight<'a>(&'a GitTestHooks);

impl<'a> InFlight<'a> {
    fn new(hooks: &'a GitTestHooks) -> Self {
        let now = hooks.attach_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        hooks.attach_max_in_flight.fetch_max(now, Ordering::SeqCst);
        InFlight(hooks)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.attach_in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

/// One synced file's attachment on the hub (decision AU). `blob` is the blob at which a row was last applied to
/// this path; a file that a decision skips or fails to handle keeps its old value.
///
/// The contract's fourth event that clears an attach blob (the sidecar document is replaced) does not exist on the
/// hub: `ensure_sidecar` caches the first sidecar handle and never adopts a replacement, so the blob only ever
/// changes through a row or a relabel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HubAttachment {
    /// The document the index lists for the path.
    pub doc: String,
    pub blob: String,
    /// `Some`: this peer holds the registry key (path, blob, doc) at that generation.
    pub generation: Option<i64>,
}

/// The hub's git state. Lives in an `Arc` inside [`HubContext`].
pub struct GitEpochs {
    project_root: PathBuf,
    probe: Arc<SubprocessProbe>,
    controller: Mutex<Controller<SubprocessProbe>>,
    drive: tokio::sync::Mutex<()>,
    deciding: AtomicBool,
    last_closed_ms: AtomicU64,
    startup_pending: AtomicBool,
    sidecar: Mutex<Option<DocHandle>>,
    /// The heads of the sidecar view `reevaluate` last processed (at startup, the heads read together with the
    /// view). A change after these heads that is not in `own_changes` is a foreign change and triggers a
    /// re-evaluation.
    sidecar_seen: Mutex<Vec<ChangeHash>>,
    /// Hashes of the sidecar changes this hub wrote itself and `reevaluate` has not yet moved past. An own write
    /// never triggers a re-evaluation, but a foreign change that lands between a decision's view and its own write
    /// does: heads alone cannot tell the two apart, because a peer's change depends on every change it has seen.
    own_changes: Mutex<HashSet<ChangeHash>>,
    /// path -> the attachment of each synced file (decision AU).
    attachments: Mutex<BTreeMap<String, HubAttachment>>,
    /// path -> the blob HEAD had at the last decision (or startup). A cache for the stale-blob guard only: `decide`
    /// never reads it, and a file with no attachment is not participating (decision BF).
    head_blobs: Mutex<BTreeMap<String, String>>,
    /// path -> the checkpoint hash (or `stale:<head blob>`) the backstop last requested a decision for. Lets the
    /// ordinary merge proceed when a decision ran for the same checkpoint without advancing it.
    backstop_latch: Mutex<HashMap<String, String>>,
    decisions: Mutex<VecDeque<DecisionRecord>>,
    callback: Mutex<Option<OnFileChangedCallback>>,
    pub hooks: GitTestHooks,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Git's blob id of `bytes` (the hash `git hash-object` prints, computed without running git, so no clean
/// filter runs; G4).
pub fn blob_id(bytes: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", bytes.len()).as_bytes());
    h.update(bytes);
    hex::encode(h.finalize())
}

/// True when the disk bytes are the HEAD blob, allowing for line endings on both sides: the disk as read, with CRLF
/// folded to LF, and with LF expanded to CRLF, each against the blob id (decision K; a CRLF blob committed under
/// `autocrlf=false` matches an LF disk, and an LF blob matches a CRLF disk).
fn disk_is_blob(bytes: &[u8], blob: &str) -> bool {
    if blob_id(bytes) == blob {
        return true;
    }
    let text = String::from_utf8_lossy(bytes);
    let lf = text.replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    blob_id(lf.as_bytes()) == blob || blob_id(crlf.as_bytes()) == blob
}

fn kind_of(path: &str) -> Kind {
    match quarto_project_files::discovery::classify(Path::new(path)) {
        Some(class) => {
            if class.is_text() {
                Kind::Text
            } else {
                Kind::Binary
            }
        }
        None => {
            let binary = Path::new(path)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(resource::is_binary_extension);
            if binary { Kind::Binary } else { Kind::Text }
        }
    }
}

fn new_text_doc(text: &str) -> Result<Automerge> {
    let mut doc = Automerge::new();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        let text_obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
        tx.update_text(&text_obj, text)?;
        Ok(())
    })
    .map_err(|e| Error::Sync(format!("failed to initialize text document: {e:?}")))?;
    Ok(doc)
}

fn doc_text(h: &DocHandle) -> Option<String> {
    h.with_document(|d| {
        let (_, obj) = d.get(ROOT, "text").ok().flatten()?;
        d.text(&obj).ok()
    })
}

fn doc_bytes(h: &DocHandle) -> Option<Vec<u8>> {
    h.with_document(|d| read_binary_content(d))
}

fn sidecar_view(h: &DocHandle) -> RegistryView {
    h.with_document(|d| regdoc::view_of(&*d))
}

/// Applies `ops` as one change and returns that change's hash (`None` for no ops, or when nothing changed).
fn sidecar_apply(h: &DocHandle, ops: &[RegistryOp]) -> Result<Option<ChangeHash>> {
    if ops.is_empty() {
        return Ok(None);
    }
    h.with_document(|d| {
        d.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, ops);
            Ok(())
        })
        .map(|success| success.hash)
        .map_err(|e| Error::Sync(format!("failed to update the sidecar: {e:?}")))
    })
}

fn bare_doc_id(id: &str) -> &str {
    id.strip_prefix("automerge:").unwrap_or(id)
}

async fn find_doc(repo: &Repo, id: &str, wait: Duration) -> Option<DocHandle> {
    let doc_id = DocumentId::from_str(bare_doc_id(id)).ok()?;
    match tokio::time::timeout(wait, repo.find(doc_id)).await {
        Ok(Ok(Some(handle))) => Some(handle),
        _ => None,
    }
}

fn set_checkpoint(ss: &mut SyncState, h: &DocHandle, hash: &str) {
    let heads = h.with_document(|d| d.get_heads());
    ss.set_checkpoint(&h.document_id().to_string(), &heads, hash);
}

impl GitEpochs {
    /// Builds the controller for the project directory and records its baseline (HEAD, reflog).
    pub fn new(project_root: &Path) -> Arc<Self> {
        let opts = ProbeOptions::new(project_root);
        let mut controller = Controller::new(
            SubprocessProbe::new(opts.clone()),
            ControllerOptions::default(),
        );
        controller.init();
        Arc::new(GitEpochs {
            project_root: project_root.to_path_buf(),
            probe: Arc::new(SubprocessProbe::new(opts)),
            controller: Mutex::new(controller),
            drive: tokio::sync::Mutex::new(()),
            deciding: AtomicBool::new(false),
            last_closed_ms: AtomicU64::new(0),
            startup_pending: AtomicBool::new(false),
            sidecar: Mutex::new(None),
            sidecar_seen: Mutex::new(Vec::new()),
            own_changes: Mutex::new(HashSet::new()),
            attachments: Mutex::new(BTreeMap::new()),
            head_blobs: Mutex::new(BTreeMap::new()),
            backstop_latch: Mutex::new(HashMap::new()),
            decisions: Mutex::new(VecDeque::new()),
            callback: Mutex::new(None),
            hooks: GitTestHooks::default(),
        })
    }

    /// False when git is missing, refused the repository, or the repository has no commits.
    pub fn is_active(&self) -> bool {
        self.controller.lock().unwrap().check(now_ms()).mode != GateMode::Off
    }

    pub fn set_callback(&self, cb: OnFileChangedCallback) {
        *self.callback.lock().unwrap() = Some(cb);
    }

    fn rel(&self, path: &Path) -> String {
        match path.strip_prefix(&self.project_root) {
            Ok(rel) => to_forward_slashes(rel),
            Err(_) => to_forward_slashes(path),
        }
    }

    /// Synchronous: markers and the reflog tail, no subprocess (G1, G5).
    pub fn gate_closed(&self) -> bool {
        let now = now_ms();
        let state = self.controller.lock().unwrap().check(now);
        let closed = state.mode == GateMode::Closed || self.deciding.load(Ordering::SeqCst);
        if closed {
            self.last_closed_ms.store(now, Ordering::SeqCst);
        }
        closed
    }

    pub fn status(&self) -> GitStatus {
        let state = self.controller.lock().unwrap().check(now_ms());
        GitStatus {
            tracking: state.mode != GateMode::Off,
            paused: !state.markers.is_empty(),
            pending: state.pending || self.deciding.load(Ordering::SeqCst),
            markers: state.markers,
            decisions: self.decisions.lock().unwrap().iter().cloned().collect(),
        }
    }

    // ---------------------------------------------------------------- attachments (decision AU)

    /// Replaces every field of the path's attachment at once.
    pub(crate) fn attach(&self, path: &str, doc: &str, blob: &str, generation: Option<i64>) {
        self.attachments.lock().unwrap().insert(
            path.to_string(),
            HubAttachment {
                doc: doc.to_string(),
                blob: blob.to_string(),
                generation,
            },
        );
    }

    /// Sets `blob` and `generation` together; a no-op without an entry.
    pub(crate) fn relabeled(&self, path: &str, blob: &str, generation: Option<i64>) {
        if let Some(a) = self.attachments.lock().unwrap().get_mut(path) {
            a.blob = blob.to_string();
            a.generation = generation;
        }
    }

    /// Removes the path's attachment.
    pub(crate) fn forget(&self, path: &str) {
        self.attachments.lock().unwrap().remove(path);
    }

    /// The path's attachment as `(doc, blob, generation)` (tests read it; GS-8's status route will too).
    pub fn attachment(&self, path: &str) -> Option<(String, String, Option<i64>)> {
        self.attachments
            .lock()
            .unwrap()
            .get(path)
            .map(|a| (a.doc.clone(), a.blob.clone(), a.generation))
    }

    pub(crate) fn attachments(&self) -> BTreeMap<String, HubAttachment> {
        self.attachments.lock().unwrap().clone()
    }

    fn event(&self, what: String) {
        self.hooks.events.lock().unwrap().push(what);
    }

    fn attach_timeout(&self) -> Duration {
        match self.hooks.attach_timeout_ms.load(Ordering::SeqCst) {
            0 => Duration::from_millis(CLIENT_UNAVAILABLE_TIMEOUT_MS),
            ms => Duration::from_millis(ms),
        }
    }

    /// The sidecar doc handle once it exists (tests and the status route read the registry through it).
    pub fn sidecar_doc(&self) -> Option<DocHandle> {
        self.sidecar()
    }

    fn sidecar(&self) -> Option<DocHandle> {
        self.sidecar.lock().unwrap().clone()
    }

    /// Records the hash of a sidecar change this hub just wrote, so `reevaluate` does not treat it as foreign.
    fn note_own_sidecar_write(&self, hash: Option<ChangeHash>) {
        if let Some(hash) = hash {
            self.own_changes.lock().unwrap().insert(hash);
        }
    }

    fn record(&self, rec: DecisionRecord) {
        let mut q = self.decisions.lock().unwrap();
        q.push_back(rec);
        while q.len() > DECISION_HISTORY {
            q.pop_front();
        }
    }

    /// Called for a watcher event: a write the hub itself made (disk hash equal to the checkpoint hash) does
    /// not restart the quiet window (G1).
    pub fn note_activity(&self, rel: &str, own_write: bool, at_ms: u64) {
        if !own_write {
            self.controller.lock().unwrap().note_activity(rel, at_ms);
        }
    }

    // ---------------------------------------------------------------- startup

    /// Creates or finds the sidecar, writes the `repo` entry, and registers every participating file whose
    /// disk blob equals its HEAD blob (put-if-absent). Returns false when it could not run yet.
    pub(crate) async fn startup(&self, repo: &Repo, index: &IndexDocument) -> bool {
        if !self.is_active() {
            return true;
        }
        let tracked = match self.probe.ls_tree_listing() {
            Ok(t) => t.participating,
            Err(e) => {
                warn!(error = %e, "git epochs: cannot list tracked files; registry not populated");
                return true;
            }
        };
        if let (Ok(roots), Ok(prefix)) = (self.probe.root_commits(), self.probe.show_prefix()) {
            let identity = RepoIdentity { roots, prefix };
            if index.repo_identity().as_ref() != Some(&identity)
                && let Err(e) = index.set_repo_identity(&identity)
            {
                warn!(error = %e, "git epochs: failed to write the repo entry");
            }
        }
        *self.head_blobs.lock().unwrap() = tracked
            .iter()
            .map(|t| (t.path.clone(), t.blob.clone()))
            .collect();
        if self.probe.cheap_state().reflog.is_none() {
            info!(
                "git epochs: the repository keeps no reflog, so a plain commit is not recognized as one; it is \
                 detected at the next trigger and relabeled as a rewrite"
            );
        }
        let Some(sidecar) = self.ensure_sidecar(repo, index).await else {
            return true;
        };
        let files = index.get_all_files();
        let (view, heads) = sidecar.with_document(|d| (regdoc::view_of(&*d), d.get_heads()));
        *self.sidecar_seen.lock().unwrap() = heads;
        let mut ops = Vec::new();
        let mut attached: BTreeMap<String, HubAttachment> = BTreeMap::new();
        for tf in &tracked {
            let Some(doc) = files.get(&tf.path) else {
                continue;
            };
            let mut att = HubAttachment {
                doc: doc.clone(),
                blob: tf.blob.clone(),
                generation: None,
            };
            let Ok(bytes) = std::fs::read(self.project_root.join(&tf.path)) else {
                attached.insert(tf.path.clone(), att);
                continue;
            };
            if !disk_is_blob(&bytes, &tf.blob) {
                // dirty: stays unregistered until a commit-type decision
                attached.insert(tf.path.clone(), att);
                continue;
            }
            let generation = registry::next_generation(&view, &tf.path);
            let entry = Entry {
                path: tf.path.clone(),
                blob: tf.blob.clone(),
                doc: doc.clone(),
                generation,
            };
            let planned = registry::plan_register(&view, &entry);
            att.generation = if planned.is_empty() {
                // Already registered: take the generation of the exact key.
                view.entries
                    .iter()
                    .find(|e| e.path == tf.path && e.blob == tf.blob && &e.doc == doc)
                    .map(|e| e.generation)
            } else {
                Some(generation)
            };
            attached.insert(tf.path.clone(), att);
            ops.extend(planned);
        }
        match sidecar_apply(&sidecar, &ops) {
            Ok(hash) => self.note_own_sidecar_write(hash),
            Err(e) => warn!(error = %e, "git epochs: failed to register startup entries"),
        }
        *self.attachments.lock().unwrap() = attached;
        info!(
            registered = ops.len(),
            "git epochs: startup registration done"
        );
        true
    }

    async fn ensure_sidecar(&self, repo: &Repo, index: &IndexDocument) -> Option<DocHandle> {
        if let Some(h) = self.sidecar() {
            return Some(h);
        }
        let handle = match index.epochs_doc_id() {
            Some(id) => match find_doc(repo, &id, self.attach_timeout()).await {
                Some(h) => h,
                None => {
                    warn!(doc_id = %id, "git epochs: the sidecar doc is unavailable; ordinary sync only");
                    return None;
                }
            },
            None => {
                let doc = match Automerge::load(&regdoc::create_sidecar().save()) {
                    Ok(d) => d,
                    Err(e) => {
                        warn!(error = ?e, "git epochs: cannot build the sidecar doc");
                        return None;
                    }
                };
                let h = repo.create(doc).await.ok()?;
                if let Err(e) = index.set_epochs_doc_id(&h.document_id().to_string()) {
                    warn!(error = %e, "git epochs: cannot write the sidecar pointer");
                    return None;
                }
                h
            }
        };
        *self.sidecar.lock().unwrap() = Some(handle.clone());
        Some(handle)
    }

    // ---------------------------------------------------------------- driving

    /// One controller tick at `now_ms`; applies a decision when one comes. Returns the delay before the
    /// next tick in milliseconds.
    pub(crate) async fn tick(self: &Arc<Self>, ctx: &Arc<HubContext>, now_ms: u64) -> u64 {
        if self.hooks.hold_decisions.load(Ordering::SeqCst) {
            return CONTROLLER_TICK_PENDING_MS;
        }
        let _drive = self.drive.lock().await;
        let result = {
            let mut c = self.controller.lock().unwrap();
            let r = c.tick(now_ms);
            if !r.actions.is_empty() {
                self.deciding.store(true, Ordering::SeqCst);
            }
            r
        };
        for action in result.actions {
            let Action::Decision(d) = action;
            self.apply_decision(ctx, d).await;
            self.deciding.store(false, Ordering::SeqCst);
        }
        if self.startup_pending.load(Ordering::SeqCst) && !self.gate_closed() {
            ctx.git_run_startup().await;
        }
        if !self.gate_closed() {
            self.reevaluate(ctx).await;
        }
        result.next_tick_ms
    }

    /// Asks the controller for a decision as if a trigger had fired (GS-19b's `request_decision`).
    pub(crate) fn request_decision(&self) {
        self.hooks
            .decisions_requested
            .fetch_add(1, Ordering::SeqCst);
        self.controller.lock().unwrap().request_decision(now_ms());
    }

    /// Test seam: drops the checkpoints of the paths a test listed in `forget_checkpoint`. Drained when read. Called
    /// at the start of `switch` and of `HubContext::sync_all`.
    pub(crate) fn drain_forgotten_checkpoints(
        &self,
        ss: &mut SyncState,
        index_files: &HashMap<String, String>,
    ) {
        let forgotten = std::mem::take(&mut *self.hooks.forget_checkpoint.lock().unwrap());
        for rel in forgotten {
            if let Some(doc) = index_files.get(&rel) {
                ss.remove_checkpoint(doc);
            }
        }
    }

    /// Requests a decision unless the latch already holds `key` for the path. Returns true when it requested.
    fn request_once(&self, rel: &str, key: String) -> bool {
        {
            let mut latch = self.backstop_latch.lock().unwrap();
            if latch.get(rel) == Some(&key) {
                return false;
            }
            latch.insert(rel.to_string(), key);
        }
        self.request_decision();
        true
    }

    pub(crate) fn mark_startup_pending(&self) {
        self.startup_pending.store(true, Ordering::SeqCst);
    }

    pub(crate) fn is_startup_pending(&self) -> bool {
        self.startup_pending.load(Ordering::SeqCst)
    }

    pub(crate) fn clear_startup_pending(&self) {
        self.startup_pending.store(false, Ordering::SeqCst);
    }

    // ---------------------------------------------------------------- decisions

    async fn apply_decision(self: &Arc<Self>, ctx: &Arc<HubContext>, d: Decision) {
        let tracked: BTreeMap<String, String> = d
            .tracked
            .iter()
            .map(|t| (t.path.clone(), t.blob.clone()))
            .collect();
        // A decision runs for every candidate even when the reflog is empty and no blob changed: rows 1 and 2
        // apply (`git restore` produces exactly that decision).
        *self.head_blobs.lock().unwrap() = tracked.clone();
        let input = SwitchInput {
            tracked,
            tree_paths: d.tree_paths.iter().cloned().collect(),
            force: None,
            reflog: d.reflog.clone(),
            jj: d.jj,
        };
        self.switch(ctx, input).await;
    }

    /// After a foreign sidecar change (decisions G, L, and P): an attached, registered document that lost the
    /// canonical tie and whose file is clean goes through arrival, and an attached document whose key another peer
    /// removed is registered again while the hub's HEAD blob for the path is still the attached blob. A document
    /// with no generation (row 6, or created under `ReadOnly`) is left alone. The hub's own sidecar writes never
    /// trigger it. `tick` calls this only while the gate is open, so a change that lands during a decision waits.
    async fn reevaluate(self: &Arc<Self>, ctx: &Arc<HubContext>) {
        let Some(sidecar) = self.sidecar() else {
            return;
        };
        // The heads, the view, and the foreign test in one call: `sidecar_seen` is set to **these** heads and never
        // to the heads at the end of the work, so a change that lands meanwhile is seen next time.
        let (heads, view, foreign) = sidecar.with_document(|d| {
            let seen = self.sidecar_seen.lock().unwrap().clone();
            let own = self.own_changes.lock().unwrap();
            let foreign = d
                .get_changes(&seen)
                .iter()
                .any(|c| !own.contains(&c.hash()));
            (d.get_heads(), regdoc::view_of(&*d), foreign)
        });
        if !foreign {
            self.advance_sidecar_seen(&sidecar, heads);
            return;
        }
        let attachments = self.attachments();
        let head_blobs = self.head_blobs.lock().unwrap().clone();
        let files = ctx.index().get_all_files();
        let mut force: Vec<String> = Vec::new();
        let mut repair_ops = Vec::new();
        for (path, a) in &attachments {
            // A row 6 document or an unregistered one is left alone (V2).
            let Some(generation) = a.generation else {
                continue;
            };
            // The last decision skipped or failed the file; the next decision handles it.
            let Some(head_blob) = head_blobs.get(path).filter(|b| *b == &a.blob) else {
                continue;
            };
            if registry::needs_reevaluation(&view, path, &a.doc, &a.blob) {
                // A document that lost the tie to one live under another path is that document's fork
                // (arrival registers a fork at `max + 1`, so it always loses). Arriving again would only fork
                // again on every foreign change, so it stays.
                let forked = registry::canonical(&view, path, &a.blob)
                    .is_some_and(|c| files.iter().any(|(p, d)| d == &c.doc && p != path));
                // Only a clean file arrives; a dirty owner keeps its document until the next decision.
                let abs = self.project_root.join(path);
                if !forked
                    && self
                        .read_disk(path, &abs)
                        .is_ok_and(|b| disk_is_blob(&b, &a.blob))
                {
                    force.push(path.clone());
                }
                continue;
            }
            repair_ops.extend(registry::plan_repair_attached(
                &view, path, &a.blob, head_blob, &a.doc, generation,
            ));
        }
        match sidecar_apply(&sidecar, &repair_ops) {
            Ok(hash) => self.note_own_sidecar_write(hash),
            Err(e) => warn!(error = %e, "git epochs: repair failed"),
        }
        self.advance_sidecar_seen(&sidecar, heads);
        if !force.is_empty() {
            let tracked: BTreeMap<String, String> = force
                .iter()
                .filter_map(|p| attachments.get(p).map(|a| (p.clone(), a.blob.clone())))
                .collect();
            let input = SwitchInput {
                tracked,
                tree_paths: BTreeSet::new(),
                force: Some(force),
                reflog: None,
                jj: false,
            };
            self.switch(ctx, input).await;
        }
    }

    /// Moves `sidecar_seen` to `heads` and forgets the own changes it has passed.
    fn advance_sidecar_seen(&self, sidecar: &DocHandle, heads: Vec<ChangeHash>) {
        sidecar.with_document(|d| {
            let after: HashSet<ChangeHash> =
                d.get_changes(&heads).iter().map(|c| c.hash()).collect();
            self.own_changes
                .lock()
                .unwrap()
                .retain(|h| after.contains(h));
        });
        *self.sidecar_seen.lock().unwrap() = heads;
    }

    async fn switch(self: &Arc<Self>, ctx: &Arc<HubContext>, input: SwitchInput) {
        let sidecar = if self.hooks.no_sidecar.load(Ordering::SeqCst) {
            None
        } else {
            self.sidecar()
        };
        let Some(sidecar) = sidecar else {
            warn!("git epochs: no sidecar; the decision falls back to ordinary sync");
            return;
        };
        let Some(ss_mutex) = ctx.sync_state_mutex() else {
            return;
        };
        let repo = ctx.repo();
        let index = ctx.index();
        let policy = ctx.disk_write_policy();
        let SwitchInput {
            tracked,
            tree_paths,
            force,
            reflog,
            jj,
        } = input;
        let reeval = force.is_some();
        let index_files = index.get_all_files();
        let view = sidecar_view(&sidecar);
        let attachments = self.attachments();
        let arrival_policy = match policy {
            DiskWritePolicy::ReadOnly => Policy::ReadOnly,
            DiskWritePolicy::WriteBack => Policy::WriteBack,
        };

        // Checkpoints (content hash and heads), read once and briefly. The test seam first drops the checkpoints
        // of the listed paths.
        let snapshot: HashMap<String, (String, Option<Vec<automerge::ChangeHash>>)> = {
            let mut ss = ss_mutex.lock().await;
            self.drain_forgotten_checkpoints(&mut ss, &index_files);
            let all: Vec<(String, String)> = ss
                .all_checkpoints()
                .iter()
                .map(|(k, v)| (k.clone(), v.last_sync_content_hash.clone()))
                .collect();
            all.into_iter()
                .map(|(k, hash)| {
                    let heads = ss.get_heads(&k);
                    (k, (hash, heads))
                })
                .collect()
        };

        // The documents the index lists for the files to decide. The validity check reads their history; row 2
        // merges into them later.
        let paths: Vec<String> = match &force {
            Some(f) => f.clone(),
            None => tracked.keys().cloned().collect(),
        };
        let wait = self.attach_timeout();
        let cur_ids: BTreeSet<String> = paths
            .iter()
            .filter(|p| tracked.contains_key(*p))
            .filter_map(|p| index_files.get(p).cloned())
            .collect();
        let cur_handles: HashMap<String, DocHandle> = futures::future::join_all(
            cur_ids
                .iter()
                .map(|id| async move { (id.clone(), find_doc(repo, id, wait).await) }),
        )
        .await
        .into_iter()
        .filter_map(|(id, h)| h.map(|h| (id, h)))
        .collect();

        // One `decide` call per file against the checkpoint (the contract's table). A re-evaluation skips it.
        let plain = !jj && plain_commits(reflog.as_deref());
        let mut row_log: BTreeMap<String, String> = tracked
            .keys()
            .map(|p| (p.clone(), "-".to_string()))
            .collect();
        let mut cands: Vec<Cand> = Vec::new();
        for path in paths {
            let Some(blob) = tracked.get(&path) else {
                continue;
            };
            let cur = index_files.get(&path).cloned();
            let kind = kind_of(&path);
            let abs = self.project_root.join(&path);
            let disk = match self.read_disk(&path, &abs) {
                Ok(b) => b,
                Err(e) => {
                    warn!(path = %path, error = %e, "git epochs: cannot read the file; ordinary sync for it");
                    continue;
                }
            };
            let disk_hash = hash_of(kind, &disk);
            // The checkpoint is a usable baseline only when every head resolves in the document's history (decisions
            // H and U). The hash is never compared with the text at the heads: under `ReadOnly` the checkpoint
            // pairs the current heads with the disk hash. A document that cannot be fetched has no usable baseline.
            let synced_hash = cur.as_ref().and_then(|d| {
                let (hash, heads) = snapshot.get(d)?;
                let h = cur_handles.get(d)?;
                let heads = heads.as_ref()?;
                let known = h
                    .with_document(|doc| heads.iter().all(|x| doc.get_change_by_hash(x).is_some()));
                known.then(|| hash.clone())
            });
            let decision = if reeval {
                None
            } else {
                // No checkpoint means no usable baseline (decisions H, U, AK): the blob counts as changed and
                // nothing is merged; the same holds for a checkpoint whose heads are not in the document's history.
                let has_baseline = synced_hash.is_some();
                let blob_changed =
                    !has_baseline || attachments.get(&path).is_none_or(|a| &a.blob != blob);
                let out = decide(&DecideInput {
                    peer: Peer::Hub,
                    role: Role::Owner,
                    policy: Some(arrival_policy),
                    blob_changed,
                    plain_commits: plain && has_baseline,
                    disk_eq_synced: synced_hash
                        .as_ref()
                        .is_some_and(|h| disk_eq_synced(&disk, kind, h)),
                    disk_eq_blob: disk_is_blob(&disk, blob),
                    jj,
                    stay_detached: false,
                });
                if out.is_none() {
                    continue;
                }
                out
            };
            let relistable = registry::canonical(&view, &path, blob).is_some();
            let discoverable =
                quarto_project_files::discovery::classify(Path::new(&path)).is_some();
            if cur.is_none() && !relistable && !discoverable {
                continue;
            }
            if let Some(d) = &decision {
                row_log.insert(path.clone(), d.row.as_str().to_string());
            }
            cands.push(Cand {
                path,
                blob: blob.clone(),
                cur,
                kind,
                disk,
                disk_hash,
                decision,
                blob_bytes: Vec::new(),
                blob_found: false,
            });
        }
        let had_candidates = !cands.is_empty();

        // Files git removed: unlist, keep the doc in the registry (G13). Only files with an attachment count.
        let mut removes: Vec<String> = if reeval {
            vec![]
        } else {
            index_files
                .keys()
                .filter(|p| attachments.contains_key(*p) && !tree_paths.contains(*p))
                .cloned()
                .collect()
        };
        removes.sort(); // the index map iterates in no fixed order

        // Blob content, one `cat-file --batch`.
        if !cands.is_empty() {
            let ids: Vec<String> = cands.iter().map(|c| c.blob.clone()).collect();
            let me = self.clone();
            let blobs = if self.hooks.fail_cat_blobs.load(Ordering::SeqCst) {
                Err("injected cat_blobs failure".to_string())
            } else {
                tokio::task::spawn_blocking(move || me.probe.cat_blobs(&ids))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|e| e.to_string()))
            };
            match blobs {
                Ok(map) => {
                    for c in &mut cands {
                        let missing = self
                            .hooks
                            .missing_blob
                            .lock()
                            .unwrap()
                            .as_ref()
                            .is_some_and(|f| f(&c.path));
                        if !missing && let Some(b) = map.get(&c.blob) {
                            c.blob_bytes = b.clone();
                            c.blob_found = true;
                        }
                    }
                }
                Err(e) => {
                    warn!(error = %e, "git epochs: cannot read blobs; ordinary sync");
                    cands.clear();
                    for v in row_log.values_mut() {
                        *v = "-".to_string();
                    }
                }
            }
        }

        let mut reg_ops: Vec<RegistryOp> = Vec::new();
        let mut puts: Vec<(String, String)> = Vec::new();
        let mut stale: Vec<String> = Vec::new();
        let mut records: BTreeMap<(String, String, Option<&'static str>), Vec<String>> =
            BTreeMap::new();
        // The attachment each applied row sets, written after the index and registry writes (decision AU).
        let mut applied: Vec<Applied> = Vec::new();

        // Which docs another path already lists, for the fork rule (G12).
        let collisions = registry::case_collisions(&view);
        // Fetch every canonical doc the arrivals need concurrently; the wait is one cap, not one per doc.
        let want: BTreeSet<String> = cands
            .iter()
            .filter(|c| c.arrives_in(&view))
            .filter_map(|c| registry::canonical(&view, &c.path, &c.blob).map(|e| e.doc.clone()))
            .collect();
        let fetched: Vec<(String, Option<DocHandle>)> =
            futures::future::join_all(want.iter().map(|id| async move {
                let _in_flight = InFlight::new(&self.hooks);
                (id.clone(), find_doc(repo, id, wait).await)
            }))
            .await;
        let handles: HashMap<String, Option<DocHandle>> = fetched.into_iter().collect();

        // One guard for every row: row 2 and row 3 files are synced under it.
        let mut ss = ss_mutex.lock().await;
        for c in &cands {
            let row = c.decision.map(|d| d.row);
            let done = match c.decision.map(|d| d.action) {
                // Row 1: ordinary sync. Row 2 (`discarded`): the owner's deletion merges into the document the
                // index lists, inside the decision and through the ungated sync, before the notice goes out.
                Some(DecideAction::OrdinarySync) => {
                    if row == Some(Row::R2) {
                        let discard = CommitInfo {
                            message: Some(DISCARD_CHANGE_MESSAGE.to_string()),
                            time: Some(
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map_or(0, |d| d.as_secs() as i64),
                            ),
                        };
                        let merged = match c.cur.as_ref().and_then(|d| cur_handles.get(d)) {
                            Some(h) => {
                                match self.sync_in_decision(&mut ss, h, c, policy, Some(&discard)) {
                                    Ok(_) => true,
                                    Err(e) => {
                                        warn!(path = %c.path, error = %e, "git epochs: the discard merge failed for this file; ordinary sync");
                                        false
                                    }
                                }
                            }
                            None => {
                                warn!(path = %c.path, "git epochs: the file's document is unavailable; ordinary sync");
                                false
                            }
                        };
                        if merged {
                            records
                                .entry((
                                    EventKind::Discarded.as_str().to_string(),
                                    "2".to_string(),
                                    None,
                                ))
                                .or_default()
                                .push(c.path.clone());
                        }
                    }
                    continue;
                }
                // Rows 3 and 4 relabel (decision AD), unless row 4 arrives (decision N, handled below).
                Some(DecideAction::Relabel) if !c.arrives_in(&view) => {
                    let Some(doc) = &c.cur else { continue };
                    // Row 3 syncs the file before it relabels it: the edit made inside the sync interval is in
                    // the document before the registry key moves. Row 4's disk equals the checkpoint.
                    if row == Some(Row::R3) {
                        let merged = match cur_handles.get(doc) {
                            Some(h) => match self.sync_in_decision(&mut ss, h, c, policy, None) {
                                Ok(_) => true,
                                Err(e) => {
                                    warn!(path = %c.path, error = %e, "git epochs: the pre-relabel merge failed for this file; ordinary sync");
                                    false
                                }
                            },
                            None => {
                                warn!(path = %c.path, "git epochs: the file's document is unavailable; ordinary sync");
                                false
                            }
                        };
                        if !merged {
                            continue;
                        }
                    }
                    let att = attachments.get(&c.path);
                    let old = att.map(|a| a.blob.clone()).unwrap_or_default();
                    let plan = registry::plan_relabel(&view, &c.path, &old, &c.blob, doc);
                    reg_ops.extend(plan.ops);
                    records
                        .entry((
                            EventKind::MovedForward.as_str().to_string(),
                            row.map_or_else(|| "-".to_string(), |r| r.as_str().to_string()),
                            None,
                        ))
                        .or_default()
                        .push(c.path.clone());
                    applied.push(Applied {
                        path: c.path.clone(),
                        doc: doc.clone(),
                        blob: c.blob.clone(),
                        generation: plan.generation.or(att.and_then(|a| a.generation)),
                        relabel: att.is_some(),
                    });
                    continue;
                }
                Some(DecideAction::CreateFlipSeeded) => {
                    self.seed_from_disk(repo, &mut ss, c, row.unwrap_or(Row::R6))
                        .await
                }
                Some(DecideAction::Arrive | DecideAction::Relabel) | None => {
                    self.arrive_one(
                        repo,
                        &mut ss,
                        policy,
                        jj,
                        &view,
                        &collisions,
                        &index_files,
                        &handles,
                        c,
                    )
                    .await
                }
                Some(DecideAction::DetachNotice | DecideAction::DetachAsk) => {
                    debug_assert!(false, "the hub is always the owner");
                    continue;
                }
            };
            match done {
                Ok(Some(done)) => {
                    reg_ops.extend(done.reg_ops);
                    if let Some(doc) = &done.doc {
                        applied.push(Applied {
                            path: c.path.clone(),
                            doc: doc.clone(),
                            blob: c.blob.clone(),
                            generation: done.generation,
                            relabel: false,
                        });
                    }
                    if let Some(doc) = done.flip {
                        if index_files.get(&c.path) != Some(&doc) {
                            puts.push((c.path.clone(), doc));
                        }
                        stale.push(c.path.clone());
                    }
                    if let Some(event) = done.event {
                        // The disk guard's row 6 wins over the decision's row; a re-evaluation has no row and is
                        // labeled `-`.
                        let step = done
                            .step
                            .map(str::to_string)
                            .or_else(|| row.map(|r| r.as_str().to_string()))
                            .unwrap_or_else(|| "-".to_string());
                        records
                            .entry((event.as_str().to_string(), step, done.case.map(case_name)))
                            .or_default()
                            .push(c.path.clone());
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    warn!(path = %c.path, error = %e, "git epochs: switch failed for this file; ordinary sync");
                }
            }
        }
        if let Err(e) = ss.save() {
            warn!(error = %e, "git epochs: failed to save sync state");
        }
        drop(ss);

        // One index change per switch (G13).
        self.event("index".to_string());
        if let Err(e) = index.apply_switch(&puts, &removes, &stale) {
            warn!(error = %e, "git epochs: failed to apply the switch to the index");
        }
        // Registry changes follow the pointer.
        self.event("registry".to_string());
        match sidecar_apply(&sidecar, &reg_ops) {
            Ok(hash) => self.note_own_sidecar_write(hash),
            Err(e) => warn!(error = %e, "git epochs: failed to update the registry"),
        }

        // The attachments, per applied row only: a skipped or failed file keeps its old blob.
        for a in applied {
            if a.relabel {
                self.relabeled(&a.path, &a.blob, a.generation);
            } else {
                self.attach(&a.path, &a.doc, &a.blob, a.generation);
            }
        }
        if !reeval {
            // A file git removed from the tree loses its attachment; one that merely stopped participating
            // is still in the tree and keeps it.
            for path in attachments.keys() {
                if !tree_paths.contains(path) {
                    self.forget(path);
                }
            }
            if had_candidates {
                self.hooks
                    .rows
                    .lock()
                    .unwrap()
                    .push(row_log.into_iter().collect());
            }
        }

        let cb = self.callback.lock().unwrap().clone();
        if let Some(cb) = cb {
            for (path, _) in &puts {
                cb(ctx.clone(), self.project_root.join(path));
            }
        }

        let now = now_ms();
        for ((kind, row, case), files) in records {
            self.record(DecisionRecord {
                kind,
                time_ms: now,
                files,
                row,
                arrival: case.map(str::to_string),
            });
        }
        if !removes.is_empty() {
            debug!(
                count = removes.len(),
                "git epochs: unlisted files git removed"
            );
        }
    }

    /// Row 6, and row 5 under jj: a new document from the disk, its checkpoint, the flip, unregistered (F-31). The
    /// attachment keeps **HEAD's** blob, so the next decision sees `blobChanged` false and does not create the
    /// document again (defect V2).
    async fn seed_from_disk(
        &self,
        repo: &Repo,
        ss: &mut SyncState,
        c: &Cand,
        row: Row,
    ) -> Result<Option<Done>> {
        let h = self.create_doc(repo, c).await?;
        let doc_id = h.document_id().to_string();
        self.checkpoint(ss, &h, c, &c.disk_hash);
        Ok(Some(Done {
            flip: Some(doc_id.clone()),
            doc: Some(doc_id),
            generation: None,
            reg_ops: Vec::new(),
            event: Some(EventKind::Seeded),
            step: Some(row.as_str()),
            case: None,
        }))
    }

    fn read_disk(&self, rel: &str, abs: &Path) -> std::io::Result<Vec<u8>> {
        if let Some(f) = self.hooks.fail_read.lock().unwrap().as_ref()
            && let Some(kind) = f(rel)
        {
            return Err(std::io::Error::from(kind));
        }
        std::fs::read(abs)
    }

    /// The arrival rule for one file (G9). `Ok(None)` means nothing to do; `Err` falls back to ordinary sync.
    #[allow(clippy::too_many_arguments)]
    async fn arrive_one(
        &self,
        repo: &Repo,
        ss: &mut SyncState,
        policy: DiskWritePolicy,
        jj: bool,
        view: &RegistryView,
        collisions: &BTreeSet<String>,
        index_files: &HashMap<String, String>,
        handles: &HashMap<String, Option<DocHandle>>,
        c: &Cand,
    ) -> Result<Option<Done>> {
        let canon = registry::canonical(view, &c.path, &c.blob).cloned();
        if canon.is_some()
            && let Some(f) = self.hooks.fail_attach.lock().unwrap().as_ref()
            && f(&c.path)
        {
            return Err(Error::Sync("attaching the canonical doc failed".into()));
        }
        if !c.blob_found {
            return Err(Error::Sync("blob content unavailable".into()));
        }
        let canon_handle = canon
            .as_ref()
            .and_then(|e| handles.get(&e.doc).cloned().flatten());
        let unavailable = canon.is_some() && canon_handle.is_none();
        let attached = match (&c.cur, &canon) {
            (None, _) => Attached::None,
            (Some(cur), Some(e)) if cur == &e.doc => Attached::Canonical,
            (Some(_), _) => Attached::Other,
        };
        let doc_content = canon_handle.as_ref().and_then(|h| match c.kind {
            Kind::Text => doc_text(h).map(|t| normalize_text(&t)),
            Kind::Binary => doc_bytes(h).map(|b| compute_hash(&b)),
        });
        let disk_cmp = match c.kind {
            Kind::Text => normalize_text(&String::from_utf8_lossy(&c.disk)),
            Kind::Binary => compute_hash(&c.disk),
        };
        let blob_cmp = match c.kind {
            Kind::Text => normalize_text(&String::from_utf8_lossy(&c.blob_bytes)),
            Kind::Binary => compute_hash(&c.blob_bytes),
        };
        let live_elsewhere = canon
            .as_ref()
            .is_some_and(|e| index_files.iter().any(|(p, d)| d == &e.doc && p != &c.path));
        let arrival_policy = Some(match policy {
            DiskWritePolicy::ReadOnly => Policy::ReadOnly,
            DiskWritePolicy::WriteBack => Policy::WriteBack,
        });
        let case_collision = collisions.contains(&c.path);
        // Arrival goes through `arrival_case`, which assumes the disk equals the blob (row 5). The disk guard below
        // covers an edit made after the caller measured the disk, for a decision and a re-evaluation alike.
        let out = arrival_case(&ArrivalCaseInput {
            peer: Peer::Hub,
            role: Role::Owner,
            policy: arrival_policy,
            kind: c.kind,
            disk: disk_cmp.clone(),
            doc: doc_content.clone(),
            attached,
            canonical_unavailable: unavailable,
            live_under_other_path: live_elsewhere,
            fork_syncs: Some(true),
            case_collision,
        });
        let (action, event, case) = (out.action, out.event, Some(out.case));
        let generation = registry::next_generation(view, &c.path);
        let mut guarded: Option<Cand> = None;
        if action != ArrivalAction::OrdinarySync {
            // The disk guard (decision AQ): an edit made after the decision measured the disk must not be
            // overwritten, nor become the baseline of a document it is not in. Re-read under the caller's
            // `ss_mutex` guard, so the checkpoint written afterward matches what was read.
            if let Some(f) = self.hooks.before_arrival_write.lock().unwrap().as_mut() {
                f(&c.path);
            }
            let abs = self.project_root.join(&c.path);
            let disk = self
                .read_disk(&c.path, &abs)
                .map_err(|e| Error::Sync(format!("cannot re-read {}: {e}", c.path)))?;
            if !disk_is_blob(&disk, &c.blob) {
                let mut updated = c.clone();
                updated.disk_hash = hash_of(c.kind, &disk);
                updated.disk = disk;
                guarded = Some(updated);
            }
        }
        if let Some(updated) = guarded {
            // Row 6 for this file: a document from the text just read, unregistered.
            return self.seed_from_disk(repo, ss, &updated, Row::R6).await;
        }
        let disk_is_head = disk_cmp == blob_cmp;
        let abs = self.project_root.join(&c.path);
        let mut done = Done {
            flip: None,
            doc: None,
            generation: None,
            reg_ops: Vec::new(),
            event,
            step: None,
            case,
        };

        match action {
            ArrivalAction::CreateFromDisk
            | ArrivalAction::WaitFiveSecondsThenCreate
            | ArrivalAction::CreateFromDiskUnregistered => {
                let h = self.create_doc(repo, c).await?;
                let doc_id = h.document_id().to_string();
                self.checkpoint(ss, &h, c, &c.disk_hash);
                let register =
                    action != ArrivalAction::CreateFromDiskUnregistered && !jj && disk_is_head;
                if register {
                    done.generation = Some(generation);
                    done.reg_ops.push(RegistryOp::Put {
                        key: registry::registry_key(&c.path, &c.blob, &doc_id)
                            .map_err(|e| Error::Sync(e.to_string()))?,
                        generation,
                    });
                }
                done.doc = Some(doc_id.clone());
                done.flip = Some(doc_id);
            }
            ArrivalAction::AttachSilently => {
                let h = canon_handle.ok_or_else(|| Error::Sync("canonical doc missing".into()))?;
                self.checkpoint(ss, &h, c, &c.disk_hash);
                done.doc = Some(h.document_id().to_string());
                done.generation = canon.as_ref().map(|e| e.generation);
                done.flip = Some(h.document_id().to_string());
            }
            ArrivalAction::JoinAndWarn | ArrivalAction::JoinWithNotice => {
                let h = canon_handle.ok_or_else(|| Error::Sync("canonical doc missing".into()))?;
                warn!(
                    path = %c.path,
                    "git epochs: the canonical doc holds live edits not in git; joined it and wrote its text to disk"
                );
                let hash = self.write_doc_to_disk(&h, c, &abs, policy)?;
                self.checkpoint(ss, &h, c, &hash);
                done.doc = Some(h.document_id().to_string());
                done.generation = canon.as_ref().map(|e| e.generation);
                done.flip = Some(h.document_id().to_string());
            }
            ArrivalAction::ForkThenAttach | ArrivalAction::CreateFromContentNoHistory => {
                let source =
                    canon_handle.ok_or_else(|| Error::Sync("canonical doc missing".into()))?;
                let h = if action == ArrivalAction::ForkThenAttach {
                    let forked = source.with_document(|d| d.fork());
                    repo.create(forked)
                        .await
                        .map_err(|_| Error::Sync("repo is stopped".into()))?
                } else {
                    let doc = match c.kind {
                        Kind::Text => new_text_doc(&doc_text(&source).unwrap_or_default())?,
                        Kind::Binary => {
                            let bytes = doc_bytes(&source).unwrap_or_default();
                            create_binary_document(
                                &bytes,
                                &detect_mime_type(&bytes, Some(&c.path)),
                            )?
                        }
                    };
                    repo.create(doc)
                        .await
                        .map_err(|_| Error::Sync("repo is stopped".into()))?
                };
                let doc_id = h.document_id().to_string();
                let hash = self.write_doc_to_disk(&h, c, &abs, policy)?;
                self.checkpoint(ss, &h, c, &hash);
                done.generation = Some(generation);
                done.reg_ops.push(RegistryOp::Put {
                    key: registry::registry_key(&c.path, &c.blob, &doc_id)
                        .map_err(|e| Error::Sync(e.to_string()))?,
                    generation,
                });
                done.doc = Some(doc_id.clone());
                done.flip = Some(doc_id);
            }
            ArrivalAction::OrdinarySync => {
                done.event = None;
            }
            ArrivalAction::DetachAndAsk => {
                // `arrival_case` never returns this: the hub is always the owner.
                debug_assert!(false, "unreachable arrival action {:?}", action);
                return Err(Error::Sync("unexpected arrival action".into()));
            }
        }
        Ok(Some(done))
    }

    /// Merges the candidate's disk content into its document through the ungated sync (the decision holds
    /// `deciding`, so a gate-passing call would return `Skipped`). Advances the checkpoint.
    fn sync_in_decision(
        &self,
        ss: &mut SyncState,
        h: &DocHandle,
        c: &Cand,
        policy: DiskWritePolicy,
        commit: Option<&CommitInfo>,
    ) -> Result<SyncResult> {
        let abs = self.project_root.join(&c.path);
        let result = match c.kind {
            Kind::Text => sync_document_gated(h, &abs, ss, policy, &NoGate, commit),
            Kind::Binary => sync_binary_document_gated(h, &abs, ss, policy, &NoGate, commit),
        };
        self.event(format!("sync:{}", c.path));
        result
    }

    fn checkpoint(&self, ss: &mut SyncState, h: &DocHandle, c: &Cand, hash: &str) {
        let _ = c.kind;
        self.event(format!("checkpoint:{}", c.path));
        set_checkpoint(ss, h, hash);
    }

    async fn create_doc(&self, repo: &Repo, c: &Cand) -> Result<DocHandle> {
        let doc = match c.kind {
            Kind::Text => new_text_doc(&String::from_utf8_lossy(&c.disk))?,
            Kind::Binary => {
                create_binary_document(&c.disk, &detect_mime_type(&c.disk, Some(&c.path)))?
            }
        };
        repo.create(doc)
            .await
            .map_err(|_| Error::Sync("repo is stopped".into()))
    }

    /// Under `WriteBack`, makes the disk equal the doc and returns the content hash the checkpoint records.
    /// Under `ReadOnly` the disk is never written, so the checkpoint records the disk hash.
    fn write_doc_to_disk(
        &self,
        h: &DocHandle,
        c: &Cand,
        abs: &Path,
        policy: DiskWritePolicy,
    ) -> Result<String> {
        let (bytes, hash) = match c.kind {
            Kind::Text => {
                let t = doc_text(h).unwrap_or_default();
                let hash = sha256_hash(&t);
                (t.into_bytes(), hash)
            }
            Kind::Binary => {
                let b = doc_bytes(h).unwrap_or_default();
                let hash = compute_hash(&b);
                (b, hash)
            }
        };
        if hash == c.disk_hash || normalize_equal(c, &bytes) {
            return Ok(c.disk_hash.clone());
        }
        if policy == DiskWritePolicy::ReadOnly {
            return Ok(c.disk_hash.clone());
        }
        std::fs::write(abs, &bytes)
            .map_err(|e| Error::Sync(format!("failed to write {}: {e}", abs.display())))?;
        Ok(hash)
    }
}

fn normalize_equal(c: &Cand, doc_bytes: &[u8]) -> bool {
    match c.kind {
        Kind::Text => {
            normalize_text(&String::from_utf8_lossy(doc_bytes))
                == normalize_text(&String::from_utf8_lossy(&c.disk))
        }
        Kind::Binary => false,
    }
}

fn hash_of(kind: Kind, bytes: &[u8]) -> String {
    match kind {
        Kind::Text => sha256_hash(&String::from_utf8_lossy(bytes)),
        Kind::Binary => compute_hash(bytes),
    }
}

struct SwitchInput {
    tracked: BTreeMap<String, String>,
    /// Every regular-file path in the tree at the new HEAD, including files that do not participate (those
    /// with a `filter`, `ident`, or `working-tree-encoding` attribute). A file leaves the index only when git
    /// removed it from this set, not when it merely stopped participating. Empty for a re-evaluation, which
    /// computes no removals.
    tree_paths: BTreeSet<String>,
    /// Re-evaluation of these paths only (no removals, no classification).
    force: Option<Vec<String>>,
    reflog: Option<Vec<String>>,
    jj: bool,
}

impl Cand {
    /// True when the file takes the arrival path: row 5, a re-evaluation, or row 4 where another document is
    /// canonical at the new blob (decision N).
    fn arrives_in(&self, view: &RegistryView) -> bool {
        match self.decision {
            None => true,
            Some(d) if d.action == DecideAction::Arrive => true,
            Some(d) if d.action == DecideAction::Relabel && d.arrive_if_canonical_elsewhere => {
                registry::canonical(view, &self.path, &self.blob)
                    .is_some_and(|e| self.cur.as_ref() != Some(&e.doc))
            }
            Some(_) => false,
        }
    }
}

#[derive(Clone)]
struct Cand {
    path: String,
    blob: String,
    cur: Option<String>,
    kind: Kind,
    disk: Vec<u8>,
    disk_hash: String,
    /// The decision's output; `None` for a re-evaluation, which always arrives.
    decision: Option<DecideOutput>,
    blob_bytes: Vec<u8>,
    blob_found: bool,
}

struct Done {
    flip: Option<String>,
    /// The document attached to the path after this arrival (`None`: the attachment is left as it is).
    doc: Option<String>,
    /// The generation this peer holds for `(path, blob, doc)`; `None` for an unregistered document.
    generation: Option<i64>,
    reg_ops: Vec<RegistryOp>,
    event: Option<EventKind>,
    /// The row that labels the record when the disk guard fell back to row 6; `None` when the decision's row (or `-`
    /// for a re-evaluation) is the label.
    step: Option<&'static str>,
    /// The arrival case (decision path only); GS-8's status route reads it.
    case: Option<ArrivalCaseKind>,
}

fn case_name(c: ArrivalCaseKind) -> &'static str {
    match c {
        ArrivalCaseKind::Create => "create",
        ArrivalCaseKind::Attach => "attach",
        ArrivalCaseKind::Join => "join",
    }
}

/// The attachment an applied row sets.
struct Applied {
    path: String,
    doc: String,
    blob: String,
    generation: Option<i64>,
    /// Rows 3 and 4 relabel an existing attachment; GS-6b-1 passes the generation the relabel registered.
    relabel: bool,
}

impl SyncGate for GitEpochs {
    fn closed(&self) -> bool {
        self.gate_closed()
    }

    fn closed_after_read(&self, path: &Path) -> bool {
        let rel = self.rel(path);
        if let Some(f) = self.hooks.after_read.lock().unwrap().as_mut() {
            f(&rel);
        }
        self.gate_closed()
    }

    fn backstop_after_read(&self, path: &Path, disk: &[u8], checkpoint_hash: Option<&str>) -> bool {
        // While a decision is in progress or the gate is closed, skip without requesting anything, so one event
        // never schedules a second, empty decision.
        if self.gate_closed() {
            return true;
        }
        let rel = self.rel(path);
        let Some(att) = self.attachments.lock().unwrap().get(&rel).cloned() else {
            return false;
        };
        // Decision BF: an attachment on an old blob while HEAD's moved means a decision dropped the file. Never merge
        // git's rewrite into the old document; ask for a decision once per HEAD blob.
        let head = self.head_blobs.lock().unwrap().get(&rel).cloned();
        if let Some(head) = head
            && head != att.blob
        {
            self.request_once(&rel, format!("stale:{head}"));
            return true;
        }
        let Some(checkpoint) = checkpoint_hash else {
            return false;
        };
        if !disk_is_blob(disk, &att.blob) || disk_eq_synced(disk, kind_of(&rel), checkpoint) {
            return false;
        }
        // The disk is the blob and differs from the checkpoint: a discard that left no reflog entry. When a decision
        // already ran for this checkpoint without advancing it, the ordinary merge proceeds.
        self.request_once(&rel, checkpoint.to_string())
    }

    fn skip_file(&self, path: &Path) -> bool {
        // Git releases `index.lock` slightly before it writes the reflog, so for a moment after the gate
        // was closed a freshly rewritten file is left for the next tick (G1, Gate 0 item 7).
        let recently_closed =
            now_ms().saturating_sub(self.last_closed_ms.load(Ordering::SeqCst)) < 2_000;
        if !recently_closed {
            return false;
        }
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_millis(MTIME_SKIP_MS))
    }

    fn read_text(&self, path: &Path) -> std::io::Result<String> {
        self.read_disk(&self.rel(path), path).and_then(|b| {
            String::from_utf8(b)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.utf8_error()))
        })
    }

    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.read_disk(&self.rel(path), path)
    }
}

/// The reason the controller is off, for a startup log line.
pub fn off_reason_text(reason: GateReason) -> &'static str {
    match reason {
        GateReason::GitMissing => "git is missing or refused this directory",
        GateReason::Unborn => "the repository has no commits",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_is_blob_folds_line_endings_both_ways() {
        let lf = b"a\nb\n";
        let crlf = b"a\r\nb\r\n";
        assert!(disk_is_blob(crlf, &blob_id(lf)), "CRLF disk, LF blob");
        assert!(disk_is_blob(lf, &blob_id(crlf)), "LF disk, CRLF blob");
        assert!(disk_is_blob(lf, &blob_id(lf)));
        assert!(!disk_is_blob(b"other\n", &blob_id(lf)));
    }
}
