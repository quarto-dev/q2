//! Filesystem synchronization for quarto-hub
//!
//! This module implements the core sync algorithm that keeps automerge documents
//! and filesystem files in sync. The algorithm uses a fork-and-merge pattern
//! that handles all sync scenarios uniformly:
//!
//! - No changes: both automerge and filesystem unchanged
//! - Automerge changed: remote edits received, filesystem unchanged
//! - Filesystem changed: local file edited, automerge unchanged
//! - Both changed: true divergence requiring CRDT merge
//! - First run: no prior sync checkpoint
//!
//! Binary files use simpler semantics: last-writer-wins based on content hash.

use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

use automerge::{ROOT, ReadDoc, transaction::Transactable};
use samod::{DocHandle, DocumentId, Repo};
use tracing::{debug, info, warn};

use crate::error::{Error, Result};
use crate::index::IndexDocument;
use crate::resource::{
    self, DocumentType, compute_hash, detect_document_type, detect_mime_type, read_binary_content,
    read_content_hash,
};
use crate::sync_state::{SyncState, sha256_hash};

/// Policy controlling the automerge → filesystem direction of sync.
///
/// The disk → automerge direction is never gated: filesystem changes always
/// flow into the document so connected clients see fresh content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskWritePolicy {
    /// Bidirectional sync (hub default): merged automerge content is written
    /// back to the file when it differs from what's on disk.
    ///
    /// Under this policy an index entry whose disk file is missing AND whose
    /// doc has no sync checkpoint is treated as VFS-created and materialized
    /// on disk (see `sync_all_documents`). Load-bearing invariant: a
    /// checkpoint is recorded only after a doc was successfully synced (or
    /// created) on disk, so "no checkpoint" ⇔ "never on disk" ⇔ VFS-created.
    #[default]
    WriteBack,
    /// The file on disk is authoritative; document changes are never written
    /// to disk (`q2 preview` without `--allow-edit`). Text documents keep
    /// remote changes merged in until the next filesystem edit converges the
    /// document back to disk content; binary documents are reverted to the
    /// filesystem content immediately.
    ReadOnly,
}

/// Hooks the git gate (GE-3, G5) and the tests thread through a sync pass.
///
/// A sync reads the file, then asks [`SyncGate::closed_after_read`] before it
/// merges anything or writes the disk, so a git marker that appears between the
/// read and the write wins. The reads sit behind this seam so a test can inject
/// the sharing violation Windows reports for a file git holds open.
pub trait SyncGate: Sync {
    /// Whether the gate is closed right now (markers set or a decision pending).
    fn closed(&self) -> bool {
        false
    }

    /// Called after `path` was read and before anything merges or is written.
    /// Returning `true` skips the file with no change to the doc or the disk.
    fn closed_after_read(&self, _path: &Path) -> bool {
        false
    }

    /// Called right after `closed_after_read` returned false, with the bytes just read (for text,
    /// `fs_content.as_bytes()`) and the checkpoint's content hash if one exists. Returning `true` skips the
    /// file with no change to the doc or the disk. The hub uses it for the disk-event backstop.
    fn backstop_after_read(
        &self,
        _path: &Path,
        _disk: &[u8],
        _checkpoint_hash: Option<&str>,
    ) -> bool {
        false
    }

    /// Whether the periodic pass leaves `path` for the next tick (recently
    /// modified right after a git operation, G1).
    fn skip_file(&self, _path: &Path) -> bool {
        false
    }

    fn read_text(&self, path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        std::fs::read(path)
    }
}

/// The gate for a hub that does not track git: always open, plain reads.
pub struct NoGate;

impl SyncGate for NoGate {}

/// Synchronize a single document with its corresponding filesystem file.
///
/// This implements the unified sync algorithm:
/// 1. Get sync checkpoint (use current heads if none exists or invalid)
/// 2. Read filesystem content
/// 3. Fork at sync checkpoint (with fallback if fork_at fails)
/// 4. Apply filesystem content to fork (update_text handles diff internally)
/// 5. Merge fork back into main document
/// 6. Write merged state back to filesystem (skipped under
///    [`DiskWritePolicy::ReadOnly`], where disk stays authoritative)
/// 7. Update sync checkpoint
///
/// Steps 3-5 are skipped under [`DiskWritePolicy::ReadOnly`] when the
/// filesystem content is unchanged since the last checkpoint: with no
/// disk delta there is nothing to merge, and applying the stale (never
/// written-back) disk content would revert live doc-side edits.
///
/// # Arguments
/// * `doc_handle` - Handle to the automerge document
/// * `file_path` - Path to the filesystem file
/// * `sync_state` - Mutable reference to sync state for reading/updating checkpoints
/// * `policy` - Whether merged automerge content may be written back to disk
///
/// # Returns
/// * `Ok(SyncResult)` - Summary of what happened during sync
/// * `Err(Error)` - If sync failed (file not readable, automerge error, etc.)
pub fn sync_document(
    doc_handle: &DocHandle,
    file_path: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
) -> Result<SyncResult> {
    sync_document_gated(doc_handle, file_path, sync_state, policy, &NoGate, None)
}

/// Optional metadata for the change an ordinary sync commits (only the owner's row 2 merge sets it).
#[derive(Clone, Debug, Default)]
pub struct CommitInfo {
    pub message: Option<String>,
    /// Unix seconds.
    pub time: Option<i64>,
}

/// The transaction options for a sync's commit: the defaults, plus the message and time when present.
fn commit_options(commit: Option<&CommitInfo>) -> automerge::transaction::CommitOptions {
    let mut opts = automerge::transaction::CommitOptions::default();
    if let Some(c) = commit {
        if let Some(m) = &c.message {
            opts = opts.with_message(m.clone());
        }
        if let Some(t) = c.time {
            opts = opts.with_time(t);
        }
    }
    opts
}

/// [`sync_document`] behind a [`SyncGate`].
///
/// The read-then-write gap stays (decision BO): the file is read, the gate asked, and only then is the merge written,
/// so a git rewrite between the read and the write can still be overwritten. It is accepted for the hub (git's write
/// window is milliseconds; the 500 ms `skip_file` guard and the second gate check mitigate it).
pub fn sync_document_gated(
    doc_handle: &DocHandle,
    file_path: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
    gate: &dyn SyncGate,
    commit: Option<&CommitInfo>,
) -> Result<SyncResult> {
    let doc_id = doc_handle.document_id().to_string();

    // Read filesystem content first (outside of with_document to avoid holding lock while doing IO)
    let fs_content = gate.read_text(file_path).map_err(|e| {
        Error::Sync(format!(
            "failed to read file {}: {}",
            file_path.display(),
            e
        ))
    })?;
    if gate.closed_after_read(file_path)
        || gate.backstop_after_read(
            file_path,
            fs_content.as_bytes(),
            sync_state.get_content_hash(&doc_id),
        )
    {
        return Ok(SyncResult::Skipped);
    }

    let result = doc_handle.with_document(|doc| {
        // 1. Get sync checkpoint (use current heads if none exists or invalid)
        let checkpoint_heads = sync_state.get_heads(&doc_id);
        let last_sync_heads = checkpoint_heads
            .filter(|heads| {
                // Validate that all checkpoint heads exist in document history
                heads.iter().all(|h| doc.get_change_by_hash(h).is_some())
            })
            .unwrap_or_else(|| doc.get_heads());

        let current_heads = doc.get_heads();
        let heads_unchanged = last_sync_heads == current_heads;

        // Check if filesystem content matches what we synced last time
        let last_content_hash = sync_state.get_content_hash(&doc_id);
        let fs_content_hash = sha256_hash(&fs_content);
        let fs_unchanged = last_content_hash == Some(fs_content_hash.as_str());

        // Early exit: if nothing changed, we're done
        if heads_unchanged && fs_unchanged {
            debug!(doc_id = %doc_id, "No changes detected, skipping sync");
            return Ok(SyncResult::NoChanges);
        }

        // Steps 3-5 merge the filesystem delta into the document.
        // They must only run when the filesystem actually changed:
        // the fork-apply rewrites the fork from its checkpoint state
        // to the current disk content, and under ReadOnly the
        // checkpoint pairs current heads with the *disk* hash (the
        // file is never written back), so the doc state at those
        // heads has diverged from the disk content. Applying that
        // stale disk content anyway would manufacture a revert of
        // every doc-side edit older than the previous checkpoint,
        // and merging it would delete those edits from the live
        // document (the `--ui editor` ephemeral-editing clobber).
        // With no disk delta there is nothing to merge; the
        // checkpoint update below still advances the heads so the
        // next sync doesn't re-fire. WriteBack is unaffected: its
        // checkpoint always pairs heads with the content written
        // back, so the fork-apply is a no-op when only the doc
        // changed — but running it keeps the merged-content read
        // below honest, so the gate is ReadOnly-specific.
        let merge_fs_delta = !fs_unchanged || policy == DiskWritePolicy::WriteBack;
        if merge_fs_delta {
            // 3. Fork at sync checkpoint (with fallback if fork_at fails)
            let mut forked = doc.fork_at(&last_sync_heads).unwrap_or_else(|e| {
                warn!(
                    doc_id = %doc_id,
                    error = %e,
                    "fork_at failed, falling back to current state"
                );
                doc.fork()
            });

            // 4. Apply filesystem content to fork
            let text_obj = forked
                .get(ROOT, "text")
                .map_err(|e| Error::Sync(format!("failed to get text object: {:?}", e)))?
                .ok_or_else(|| {
                    Error::Sync(format!(
                        "document {} has no text field - was it initialized correctly?",
                        doc_id
                    ))
                })?
                .1;

            forked
                .transact_with::<_, _, automerge::AutomergeError, _>(
                    |_| commit_options(commit),
                    |tx| {
                        tx.update_text(&text_obj, &fs_content)?;
                        Ok(())
                    },
                )
                .map_err(|e| Error::Sync(format!("failed to update text in fork: {:?}", e)))?;

            // 5. Merge fork back into main document
            doc.merge(&mut forked)
                .map_err(|e| Error::Sync(format!("failed to merge fork: {:?}", e)))?;
        }

        // 6. Read merged content and write back to filesystem
        let merged_text_obj = doc
            .get(ROOT, "text")
            .map_err(|e| Error::Sync(format!("failed to get merged text object: {:?}", e)))?
            .ok_or_else(|| Error::Sync("merged document has no text field".to_string()))?
            .1;

        let merged_content = doc
            .text(&merged_text_obj)
            .map_err(|e| Error::Sync(format!("failed to read merged text: {:?}", e)))?;

        // Determine what kind of sync happened
        let result_type = if !heads_unchanged && !fs_unchanged {
            SyncResult::BothChanged {
                merged_len: merged_content.len(),
            }
        } else if !heads_unchanged {
            SyncResult::AutomergeChanged {
                new_len: merged_content.len(),
            }
        } else {
            SyncResult::FilesystemChanged {
                new_len: merged_content.len(),
            }
        };

        // Write merged content back to filesystem (only if it differs and
        // the policy allows the automerge → disk direction)
        let merged_content_hash = sha256_hash(&merged_content);
        if merged_content_hash != fs_content_hash {
            match policy {
                DiskWritePolicy::WriteBack => {
                    std::fs::write(file_path, &merged_content).map_err(|e| {
                        Error::Sync(format!(
                            "failed to write merged content to {}: {}",
                            file_path.display(),
                            e
                        ))
                    })?;
                    debug!(
                        doc_id = %doc_id,
                        path = %file_path.display(),
                        "Wrote merged content to filesystem"
                    );
                }
                DiskWritePolicy::ReadOnly => {
                    debug!(
                        doc_id = %doc_id,
                        path = %file_path.display(),
                        "Disk write-back disabled; file left untouched"
                    );
                }
            }
        }

        // 7. Update sync checkpoint. Under ReadOnly the file was not
        // written, so the checkpoint must record the hash of what is
        // actually on disk — otherwise the next sync would misread the
        // unchanged file as a fresh filesystem edit.
        let checkpoint_hash = match policy {
            DiskWritePolicy::WriteBack => &merged_content_hash,
            DiskWritePolicy::ReadOnly => &fs_content_hash,
        };
        let new_heads = doc.get_heads();
        sync_state.set_checkpoint(&doc_id, &new_heads, checkpoint_hash);

        Ok(result_type)
    });

    match &result {
        Ok(SyncResult::Skipped) => {}
        Ok(SyncResult::NoChanges) => {
            debug!(doc_id = %doc_id, path = %file_path.display(), "Sync complete: no changes");
        }
        Ok(SyncResult::AutomergeChanged { new_len }) => {
            debug!(
                doc_id = %doc_id,
                path = %file_path.display(),
                new_len = new_len,
                "Sync complete: automerge → filesystem"
            );
        }
        Ok(SyncResult::FilesystemChanged { new_len }) => {
            debug!(
                doc_id = %doc_id,
                path = %file_path.display(),
                new_len = new_len,
                "Sync complete: filesystem → automerge"
            );
        }
        Ok(SyncResult::BothChanged { merged_len }) => {
            debug!(
                doc_id = %doc_id,
                path = %file_path.display(),
                merged_len = merged_len,
                "Sync complete: merged divergent changes"
            );
        }
        Err(e) => {
            warn!(
                doc_id = %doc_id,
                path = %file_path.display(),
                error = %e,
                "Sync failed"
            );
        }
    }

    result
}

/// Synchronize a binary document with its corresponding filesystem file.
///
/// Binary files use simpler last-writer-wins semantics:
/// - If filesystem hash differs from document hash, update the one that changed
/// - If both changed since checkpoint, filesystem wins (local edits take precedence)
/// - No CRDT merging for binary content
///
/// # Arguments
/// * `doc_handle` - Handle to the automerge document
/// * `file_path` - Path to the filesystem file
/// * `sync_state` - Mutable reference to sync state
///
/// # Returns
/// * `Ok(SyncResult)` - Summary of what happened during sync
/// * `Err(Error)` - If sync failed
pub fn sync_binary_document(
    doc_handle: &DocHandle,
    file_path: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
) -> Result<SyncResult> {
    sync_binary_document_gated(doc_handle, file_path, sync_state, policy, &NoGate, None)
}

/// [`sync_binary_document`] behind a [`SyncGate`].
pub fn sync_binary_document_gated(
    doc_handle: &DocHandle,
    file_path: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
    gate: &dyn SyncGate,
    commit: Option<&CommitInfo>,
) -> Result<SyncResult> {
    let doc_id = doc_handle.document_id().to_string();

    // Read filesystem content
    let fs_content = gate.read_bytes(file_path).map_err(|e| {
        Error::Sync(format!(
            "failed to read binary file {}: {}",
            file_path.display(),
            e
        ))
    })?;
    if gate.closed_after_read(file_path)
        || gate.backstop_after_read(file_path, &fs_content, sync_state.get_content_hash(&doc_id))
    {
        return Ok(SyncResult::Skipped);
    }
    let fs_hash = compute_hash(&fs_content);

    let result = doc_handle.with_document(|doc| {
        // Get document content hash
        let doc_hash = read_content_hash(doc);

        // Get last synced hash from checkpoint
        let checkpoint_hash = sync_state.get_content_hash(&doc_id);

        // Determine what changed
        let doc_unchanged = doc_hash.as_deref() == checkpoint_hash;
        let fs_unchanged = checkpoint_hash == Some(fs_hash.as_str());

        // Early exit: no changes
        if doc_unchanged && fs_unchanged {
            debug!(doc_id = %doc_id, "No changes detected in binary file, skipping sync");
            return Ok(SyncResult::NoChanges);
        }

        // Determine sync direction. Under ReadOnly the automerge → disk
        // direction is forbidden: a document-only change is reverted to the
        // filesystem content instead (binary has no merge, so leaving the
        // divergence in place would re-trigger on every periodic sync).
        let doc_to_disk = !doc_unchanged && fs_unchanged && policy == DiskWritePolicy::WriteBack;
        let (result_type, final_content, final_hash) = if doc_to_disk {
            // Document changed, filesystem unchanged -> write doc to filesystem
            let content = read_binary_content(doc).ok_or_else(|| {
                Error::Sync(format!(
                    "failed to read binary content from document {}",
                    doc_id
                ))
            })?;
            let hash = doc_hash.unwrap_or_else(|| compute_hash(&content));
            (
                SyncResult::AutomergeChanged {
                    new_len: content.len(),
                },
                content,
                hash,
            )
        } else {
            // Filesystem changed (or both changed) -> filesystem wins
            // For binary files, we don't have meaningful merge, so local edits take precedence
            let result_type = if !doc_unchanged && !fs_unchanged {
                SyncResult::BothChanged {
                    merged_len: fs_content.len(),
                }
            } else if !doc_unchanged {
                // ReadOnly revert of a document-only change: report the
                // automerge side as the one that changed, but the content
                // that wins is the filesystem's.
                SyncResult::AutomergeChanged {
                    new_len: fs_content.len(),
                }
            } else {
                SyncResult::FilesystemChanged {
                    new_len: fs_content.len(),
                }
            };

            // Update document with filesystem content
            let mime_type = detect_mime_type(&fs_content, file_path.to_str());
            doc.transact_with::<_, _, automerge::AutomergeError, _>(
                |_| commit_options(commit),
                |tx| {
                    tx.put(ROOT, "content", fs_content.clone())?;
                    tx.put(ROOT, "mimeType", mime_type)?;
                    tx.put(ROOT, "hash", fs_hash.clone())?;
                    Ok(())
                },
            )
            .map_err(|e| Error::Sync(format!("failed to update binary document: {:?}", e)))?;

            (result_type, fs_content, fs_hash)
        };

        // Write to filesystem if needed (only in the doc → disk direction;
        // a ReadOnly revert also reports AutomergeChanged but must not write)
        if doc_to_disk {
            std::fs::write(file_path, &final_content).map_err(|e| {
                Error::Sync(format!(
                    "failed to write binary content to {}: {}",
                    file_path.display(),
                    e
                ))
            })?;
            debug!(
                doc_id = %doc_id,
                path = %file_path.display(),
                "Wrote binary content to filesystem"
            );
        }

        // Update sync checkpoint
        let new_heads = doc.get_heads();
        sync_state.set_checkpoint(&doc_id, &new_heads, &final_hash);

        Ok(result_type)
    });

    match &result {
        Ok(SyncResult::Skipped) => {}
        Ok(SyncResult::NoChanges) => {
            debug!(doc_id = %doc_id, path = %file_path.display(), "Binary sync: no changes");
        }
        Ok(SyncResult::AutomergeChanged { new_len }) => {
            debug!(
                doc_id = %doc_id,
                path = %file_path.display(),
                new_len = new_len,
                "Binary sync: automerge → filesystem"
            );
        }
        Ok(SyncResult::FilesystemChanged { new_len }) => {
            debug!(
                doc_id = %doc_id,
                path = %file_path.display(),
                new_len = new_len,
                "Binary sync: filesystem → automerge"
            );
        }
        Ok(SyncResult::BothChanged { merged_len }) => {
            debug!(
                doc_id = %doc_id,
                path = %file_path.display(),
                merged_len = merged_len,
                "Binary sync: both changed, filesystem wins"
            );
        }
        Err(e) => {
            warn!(
                doc_id = %doc_id,
                path = %file_path.display(),
                error = %e,
                "Binary sync failed"
            );
        }
    }

    result
}

/// Synchronize a document based on its type (text or binary).
///
/// Detects the document type and dispatches to the appropriate sync function.
pub fn sync_document_auto(
    doc_handle: &DocHandle,
    file_path: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
) -> Result<SyncResult> {
    sync_document_auto_gated(doc_handle, file_path, sync_state, policy, &NoGate)
}

/// [`sync_document_auto`] behind a [`SyncGate`].
pub fn sync_document_auto_gated(
    doc_handle: &DocHandle,
    file_path: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
    gate: &dyn SyncGate,
) -> Result<SyncResult> {
    let doc_type = doc_handle.with_document(|doc| detect_document_type(doc));

    let binary = match doc_type {
        DocumentType::Text => false,
        DocumentType::Binary => true,
        // Try to infer from file extension
        DocumentType::Invalid => file_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(resource::is_binary_extension),
    };
    if binary {
        sync_binary_document_gated(doc_handle, file_path, sync_state, policy, gate, None)
    } else {
        sync_document_gated(doc_handle, file_path, sync_state, policy, gate, None)
    }
}

/// Synchronize a single file by its path.
///
/// This looks up the document ID for the given file path in the index,
/// then syncs that document with the filesystem.
///
/// # Arguments
/// * `repo` - The samod Repo containing document handles
/// * `index` - The index document mapping file paths to document IDs
/// * `file_path` - Absolute path to the file
/// * `project_root` - Root directory of the project
/// * `sync_state` - Mutable reference to sync state
///
/// # Returns
/// * `Ok(Some(SyncResult))` - Sync succeeded
/// * `Ok(None)` - File is not in the index (not tracked)
/// * `Err(Error)` - Sync failed
pub async fn sync_file_by_path(
    repo: &Repo,
    index: &IndexDocument,
    file_path: &Path,
    project_root: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
) -> Result<Option<SyncResult>> {
    sync_file_by_path_gated(
        repo,
        index,
        file_path,
        project_root,
        sync_state,
        policy,
        &NoGate,
    )
    .await
}

/// [`sync_file_by_path`] behind a [`SyncGate`].
pub async fn sync_file_by_path_gated(
    repo: &Repo,
    index: &IndexDocument,
    file_path: &Path,
    project_root: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
    gate: &dyn SyncGate,
) -> Result<Option<SyncResult>> {
    if gate.closed() {
        return Ok(Some(SyncResult::Skipped));
    }
    // Convert absolute path to relative path for index lookup
    let relative_path = match file_path.strip_prefix(project_root) {
        // Index keys are `/`-separated on every platform (GH #1349); a native key never matches.
        Ok(rel) => quarto_util::to_forward_slashes(rel),
        Err(_) => {
            debug!(
                path = %file_path.display(),
                project_root = %project_root.display(),
                "File path not under project root"
            );
            return Ok(None);
        }
    };

    // Look up document ID in index
    let doc_id_str = match index.get_file(&relative_path) {
        Some(id) => id,
        None => {
            debug!(path = %relative_path, "File not in index, skipping sync");
            return Ok(None);
        }
    };

    // Parse document ID
    let doc_id = match DocumentId::from_str(&doc_id_str) {
        Ok(id) => id,
        Err(e) => {
            return Err(Error::Sync(format!(
                "invalid document ID in index for {}: {}",
                relative_path, e
            )));
        }
    };

    // Find document in repo
    let doc_handle = match repo.find(doc_id).await {
        Ok(Some(handle)) => handle,
        Ok(None) => {
            return Err(Error::Sync(format!(
                "document {} not found in repo for file {}",
                doc_id_str, relative_path
            )));
        }
        Err(_stopped) => {
            return Err(Error::Sync("repo is stopped".to_string()));
        }
    };

    // Sync the document (auto-detects text vs binary)
    let result = sync_document_auto_gated(&doc_handle, file_path, sync_state, policy, gate)?;

    // Save sync state
    sync_state.save()?;

    Ok(Some(result))
}

/// Join an index-relative path onto `project_root`, rejecting anything that
/// could escape the root. Returns the joined absolute path, or `None` if the
/// relative path is unsafe.
///
/// Rejects absolute paths, Windows path prefixes (drive/UNC), `RootDir`, and
/// any `..` that pops above the root. Allows ordinary nested paths and `.`.
/// Pure lexical check — no filesystem access.
fn contained_join(project_root: &Path, rel: &str) -> Option<PathBuf> {
    // Every backslash is rejected up front: on POSIX it is an ordinary
    // character, so the component walk below would see `a\..\..\x` as one
    // harmless segment, but a Windows peer reads it as a traversal (G36).
    if rel.contains('\\') {
        return None;
    }
    let mut folded = Vec::new();
    for component in Path::new(rel).components() {
        match component {
            // Absolute or rooted (incl. Windows drive/UNC) → escape.
            Component::Prefix(_) | Component::RootDir => return None,
            // `..` pops a segment; popping above the root is an escape.
            Component::ParentDir => {
                folded.pop()?;
            }
            Component::CurDir => {}
            Component::Normal(seg) => {
                if !is_safe_segment(seg) {
                    return None;
                }
                folded.push(seg)
            }
        }
    }
    // Empty fold resolves to project_root itself (a directory); we only ever
    // want a file strictly under the root.
    if folded.is_empty() {
        return None;
    }
    Some(
        folded
            .iter()
            .fold(project_root.to_path_buf(), |mut p, seg| {
                p.push(seg);
                p
            }),
    )
}

/// Segment names the hub never reads or writes through an index key (G36):
/// git's metadata, the hub's own state, and the editor settings directory
/// (a write there is a code-execution vector). Compared case-insensitively.
const RESERVED_SEGMENTS: [&str; 3] = [".git", ".quarto-hub", ".vscode"];

/// Whether one normal path segment is acceptable: not reserved, no `:`
/// (drive letters and NTFS alternate data streams), and no trailing dot or
/// space (Windows strips them, so `.git.` names `.git`).
fn is_safe_segment(seg: &std::ffi::OsStr) -> bool {
    let Some(seg) = seg.to_str() else {
        return false;
    };
    if seg.contains(':') || seg.ends_with('.') || seg.ends_with(' ') {
        return false;
    }
    !RESERVED_SEGMENTS
        .iter()
        .any(|reserved| seg.eq_ignore_ascii_case(reserved))
}

/// [`contained_join`] plus a filesystem walk: rejects the key when an
/// existing ancestor below the root is a symlink or junction. Ancestors that
/// do not exist yet are fine, since there is nothing to follow.
fn contained_join_checked(project_root: &Path, rel: &str) -> Option<PathBuf> {
    let joined = contained_join(project_root, rel)?;
    let below_root = joined.strip_prefix(project_root).ok()?;
    let mut cur = project_root.to_path_buf();
    let mut comps: Vec<_> = below_root.components().collect();
    comps.pop(); // the file itself is checked by the canonicalize guard
    for comp in comps {
        cur.push(comp);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) if meta.file_type().is_symlink() => return None,
            Ok(_) => {}
            Err(_) => break, // missing from here down
        }
    }
    Some(joined)
}

/// Synchronize all documents in the index with their corresponding filesystem files.
///
/// This iterates over all files in the index, finds the corresponding automerge
/// document, and syncs each one. Errors on individual documents are logged and
/// collected, but don't stop processing of other documents.
///
/// # Arguments
/// * `repo` - The samod Repo containing document handles
/// * `index` - The index document mapping file paths to document IDs
/// * `project_root` - Root directory of the project (file paths are relative to this)
/// * `sync_state` - Mutable reference to sync state for reading/updating checkpoints
///
/// # Returns
/// * `SyncAllResult` - Summary of sync results for all documents
pub async fn sync_all_documents(
    repo: &Repo,
    index: &IndexDocument,
    project_root: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
) -> SyncAllResult {
    sync_all_documents_gated(repo, index, project_root, sync_state, policy, &NoGate).await
}

/// [`sync_all_documents`] behind a [`SyncGate`]: nothing is read or written
/// while the gate is closed, and the gate is asked again before each file.
pub async fn sync_all_documents_gated(
    repo: &Repo,
    index: &IndexDocument,
    project_root: &Path,
    sync_state: &mut SyncState,
    policy: DiskWritePolicy,
    gate: &dyn SyncGate,
) -> SyncAllResult {
    let mut result = SyncAllResult::default();
    if gate.closed() {
        result.skipped += index.get_all_files().len();
        return result;
    }

    // Get all file mappings from the index
    let files = index.get_all_files();

    debug!(count = files.len(), "Starting sync of all documents");

    // Canonicalize the root once (loop-invariant) for the symlink-escape check.
    // Fail closed: if it fails, reject every write this cycle with one log line
    // rather than flooding per-entry attack-signal warns.
    let Ok(real_root) = std::fs::canonicalize(project_root) else {
        tracing::error!(
            root = %project_root.display(),
            "project root not canonicalizable, rejecting all index writes this cycle"
        );
        result.rejected = files.len();
        return result;
    };

    for (file_path_str, doc_id_str) in &files {
        // Reject index keys that escape the root (traversal / absolute / rooted).
        let Some(file_path) = contained_join_checked(project_root, file_path_str) else {
            warn!(path = %file_path_str, "Index path escapes project root, rejecting");
            result.rejected += 1;
            continue;
        };
        if gate.closed() || gate.skip_file(&file_path) {
            result.skipped += 1;
            continue;
        }

        // Check if file exists. A missing disk file under an index entry is
        // one of two things, distinguished by the sync checkpoint:
        //
        // - **VFS-created**: a share guest created the file (New File dialog
        //   / asset upload). The doc and index entry synced to the hub, but
        //   no sync ever ran for the doc, so it has no checkpoint. Under
        //   WriteBack (`--allow-edit`), create the file on disk.
        // - **Deleted on disk**: the file synced before (a checkpoint
        //   exists) and was later deleted. Skip — never resurrect it from
        //   its automerge doc.
        //
        // Load-bearing invariant (also pinned on `DiskWritePolicy::WriteBack`):
        // `SyncState` records a checkpoint only after a doc was successfully
        // synced or created on disk, so "no checkpoint" ⇔ "never on disk".
        // If sync-state.json is lost, previously-deleted files are recreated
        // once — the chosen failure direction (data appears, not disappears).
        //
        // Known limitation: a client-side rename reuses the same doc_id under
        // the new path, so the renamed file HAS a checkpoint and is classified
        // deleted-on-disk — the new path is not created (unchanged from before
        // this branch existed).
        if !file_path.exists() {
            if policy == DiskWritePolicy::WriteBack && !sync_state.has_checkpoint(doc_id_str) {
                // VFS-created file: materialize it on disk. The skip decision
                // above needed neither parse nor find (deleted entries stay in
                // the index permanently and must skip cheaply), so the create
                // branch does its own.
                let doc_id = match DocumentId::from_str(doc_id_str) {
                    Ok(id) => id,
                    Err(e) => {
                        warn!(
                            doc_id = %doc_id_str,
                            error = %e,
                            "Invalid document ID in index, skipping"
                        );
                        result.errors.push(SyncError {
                            file_path: file_path_str.clone(),
                            doc_id: doc_id_str.clone(),
                            error: format!("invalid document ID: {}", e),
                        });
                        continue;
                    }
                };
                let doc_handle = match repo.find(doc_id).await {
                    Ok(Some(handle)) => handle,
                    Ok(None) => {
                        warn!(
                            path = %file_path_str,
                            doc_id = %doc_id_str,
                            "Document not found in repo, skipping sync"
                        );
                        result.errors.push(SyncError {
                            file_path: file_path_str.clone(),
                            doc_id: doc_id_str.clone(),
                            error: "document not found in repo".to_string(),
                        });
                        continue;
                    }
                    Err(_stopped) => {
                        warn!("Repo is stopped, aborting sync");
                        result.errors.push(SyncError {
                            file_path: file_path_str.clone(),
                            doc_id: doc_id_str.clone(),
                            error: "repo is stopped".to_string(),
                        });
                        break;
                    }
                };
                match create_file_from_document(&doc_handle, &file_path, &real_root, sync_state) {
                    Ok(CreateFileOutcome::Created) => {
                        info!(
                            path = %file_path_str,
                            doc_id = %doc_id_str,
                            "Created new file on disk from VFS document"
                        );
                        result.automerge_changed += 1;
                    }
                    Ok(CreateFileOutcome::Rejected) => {
                        warn!(path = %file_path_str, "Index path resolves outside project root, rejecting");
                        result.rejected += 1;
                    }
                    Err(e) => {
                        warn!(
                            path = %file_path_str,
                            doc_id = %doc_id_str,
                            error = %e,
                            "Failed to create file from VFS document"
                        );
                        result.errors.push(SyncError {
                            file_path: file_path_str.clone(),
                            doc_id: doc_id_str.clone(),
                            error: e.to_string(),
                        });
                    }
                }
            } else {
                // Deleted on disk (has checkpoint) → warn: genuine deletion
                // signal. VFS-only file under ReadOnly (no checkpoint) →
                // debug: expected in an ephemeral session where nothing
                // persists by design.
                if sync_state.has_checkpoint(doc_id_str) {
                    warn!(
                        path = %file_path_str,
                        doc_id = %doc_id_str,
                        "File not found on disk, skipping sync"
                    );
                } else {
                    debug!(
                        path = %file_path_str,
                        doc_id = %doc_id_str,
                        "File not found on disk, skipping sync (read-only policy)"
                    );
                }
                result.skipped += 1;
            }
            continue;
        }

        // Parse document ID
        let doc_id = match DocumentId::from_str(doc_id_str) {
            Ok(id) => id,
            Err(e) => {
                warn!(
                    doc_id = %doc_id_str,
                    error = %e,
                    "Invalid document ID in index, skipping"
                );
                result.errors.push(SyncError {
                    file_path: file_path_str.clone(),
                    doc_id: doc_id_str.clone(),
                    error: format!("invalid document ID: {}", e),
                });
                continue;
            }
        };

        // Find the document in the repo
        let doc_handle = match repo.find(doc_id).await {
            Ok(Some(handle)) => handle,
            Ok(None) => {
                warn!(
                    path = %file_path_str,
                    doc_id = %doc_id_str,
                    "Document not found in repo, skipping sync"
                );
                result.errors.push(SyncError {
                    file_path: file_path_str.clone(),
                    doc_id: doc_id_str.clone(),
                    error: "document not found in repo".to_string(),
                });
                continue;
            }
            Err(_stopped) => {
                warn!("Repo is stopped, aborting sync");
                result.errors.push(SyncError {
                    file_path: file_path_str.clone(),
                    doc_id: doc_id_str.clone(),
                    error: "repo is stopped".to_string(),
                });
                break;
            }
        };

        // Symlink-escape check, placed immediately before the synchronous
        // write (no `.await` between here and it) to minimize the TOCTOU
        // window. `.exists()` above guarantees the target exists, so plain
        // canonicalize suffices. Rejects keys traversing a symlink that
        // points outside the root.
        match std::fs::canonicalize(&file_path) {
            Ok(real) if real.starts_with(&real_root) => {}
            _ => {
                warn!(path = %file_path_str, "Index path resolves outside project root, rejecting");
                result.rejected += 1;
                continue;
            }
        }

        // Sync the document (auto-detects text vs binary)
        match sync_document_auto_gated(&doc_handle, &file_path, sync_state, policy, gate) {
            Ok(sync_result) => match sync_result {
                SyncResult::Skipped => result.skipped += 1,
                SyncResult::NoChanges => result.no_changes += 1,
                SyncResult::AutomergeChanged { .. } => result.automerge_changed += 1,
                SyncResult::FilesystemChanged { .. } => result.filesystem_changed += 1,
                SyncResult::BothChanged { .. } => result.both_changed += 1,
            },
            Err(e) => {
                result.errors.push(SyncError {
                    file_path: file_path_str.clone(),
                    doc_id: doc_id_str.clone(),
                    error: e.to_string(),
                });
            }
        }
    }

    // Save sync state after processing all documents
    if let Err(e) = sync_state.save() {
        warn!(error = %e, "Failed to save sync state");
    }

    debug!(
        no_changes = result.no_changes,
        automerge_changed = result.automerge_changed,
        filesystem_changed = result.filesystem_changed,
        both_changed = result.both_changed,
        errors = result.errors.len(),
        skipped = result.skipped,
        rejected = result.rejected,
        "Sync complete"
    );

    result
}

/// Outcome of [`create_file_from_document`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreateFileOutcome {
    /// The file was created on disk and the sync checkpoint set.
    Created,
    /// Containment failed: an ancestor symlink resolves outside the project
    /// root. Nothing was written; the caller counts this as rejected.
    Rejected,
}

/// Create a missing disk file from its automerge document (VFS-created files
/// under `--allow-edit`).
///
/// This is a dedicated creation path, not a reuse of [`sync_document`] /
/// [`sync_binary_document`]: those read the disk file up front, so a
/// placeholder-then-delegate approach backfires — for binary docs,
/// filesystem-wins would clobber the doc with the empty placeholder.
///
/// Containment matches the existing write-back path's posture: walk up from
/// `file_path` to the nearest *existing* ancestor, canonicalize it, and
/// require `starts_with(real_root)` — a pre-existing in-project symlink
/// pointing outside the root resolves outside and is rejected.
/// (`contained_join` remains the lexical first pass, in the caller.) The
/// residual check/use window is the same class the write-back path accepts
/// and is reachable only by a local process already inside the trust
/// boundary — the VFS has no symlink concept, so a share guest can neither
/// plant a symlink nor reach the race.
///
/// On success the checkpoint is set from the doc's current heads and the
/// written content's hash, so the next sync is a `NoChanges` no-op —
/// including the watcher event the write itself triggers (no write → watch
/// → sync → write loop).
fn create_file_from_document(
    doc_handle: &DocHandle,
    file_path: &Path,
    real_root: &Path,
    sync_state: &mut SyncState,
) -> Result<CreateFileOutcome> {
    // Containment: canonicalize the nearest existing ancestor (the file
    // itself does not exist yet) and require it to stay under the root.
    // The walk terminates at `project_root` at the latest: `file_path` is
    // lexically under it (`contained_join`) and the root canonicalized fine
    // at the top of `sync_all_documents`.
    let mut ancestor = file_path;
    let contained = loop {
        match std::fs::canonicalize(ancestor) {
            Ok(real) => break real.starts_with(real_root),
            Err(_) => match ancestor.parent() {
                Some(parent) => ancestor = parent,
                None => break false,
            },
        }
    };
    if !contained {
        return Ok(CreateFileOutcome::Rejected);
    }

    // Dispatch text vs. binary exactly as `sync_document_auto` does:
    // `Invalid` falls back to extension inference.
    let is_binary = match doc_handle.with_document(|doc| detect_document_type(doc)) {
        DocumentType::Text => false,
        DocumentType::Binary => true,
        DocumentType::Invalid => file_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(resource::is_binary_extension),
    };

    let (content, hash) = doc_handle.with_document(|doc| -> Result<(Vec<u8>, String)> {
        if is_binary {
            let content = read_binary_content(doc).ok_or_else(|| {
                Error::Sync(format!(
                    "failed to read binary content from document {}",
                    doc_handle.document_id()
                ))
            })?;
            let hash = read_content_hash(doc).unwrap_or_else(|| compute_hash(&content));
            Ok((content, hash))
        } else {
            let (_, text_obj) = doc
                .get(ROOT, "text")
                .map_err(|e| Error::Sync(format!("failed to get text object: {:?}", e)))?
                .ok_or_else(|| {
                    Error::Sync(format!(
                        "document {} has no text field - was it initialized correctly?",
                        doc_handle.document_id()
                    ))
                })?;
            let text = doc
                .text(&text_obj)
                .map_err(|e| Error::Sync(format!("failed to read text: {:?}", e)))?;
            let hash = sha256_hash(&text);
            Ok((text.into_bytes(), hash))
        }
    })?;

    if let Some(parent) = file_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            Error::Sync(format!(
                "failed to create parent directories for {}: {}",
                file_path.display(),
                e
            ))
        })?;
    }
    std::fs::write(file_path, &content).map_err(|e| {
        Error::Sync(format!(
            "failed to write new file {}: {}",
            file_path.display(),
            e
        ))
    })?;

    let doc_id = doc_handle.document_id().to_string();
    let heads = doc_handle.with_document(|doc| doc.get_heads());
    sync_state.set_checkpoint(&doc_id, &heads, &hash);

    Ok(CreateFileOutcome::Created)
}

/// Summary of sync results for all documents.
#[derive(Debug, Clone, Default)]
pub struct SyncAllResult {
    /// Number of documents with no changes
    pub no_changes: usize,

    /// Number of documents where automerge changed and was written to filesystem
    pub automerge_changed: usize,

    /// Number of documents where filesystem changed and was synced to automerge
    pub filesystem_changed: usize,

    /// Number of documents where both changed and were merged
    pub both_changed: usize,

    /// Number of documents skipped (e.g., file not found)
    pub skipped: usize,

    /// Number of index entries rejected for path containment (traversal /
    /// absolute / symlink-escape). Neither synced nor counted as changes.
    pub rejected: usize,

    /// Errors encountered during sync
    pub errors: Vec<SyncError>,
}

impl SyncAllResult {
    /// Total number of documents successfully synced
    pub fn total_synced(&self) -> usize {
        self.no_changes + self.automerge_changed + self.filesystem_changed + self.both_changed
    }

    /// Whether any documents actually changed during this sync — i.e.
    /// automerge → filesystem, filesystem → automerge, or both. Excludes
    /// `no_changes` (idempotent checks) and `skipped` (files missing on
    /// disk, which the per-file loop already `warn!`s about). Useful as
    /// the gate on summary log lines that should fire only when work
    /// actually happened.
    pub fn has_changes(&self) -> bool {
        self.automerge_changed + self.filesystem_changed + self.both_changed > 0
    }

    /// Whether any errors occurred
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Error that occurred during sync of a single document.
#[derive(Debug, Clone)]
pub struct SyncError {
    /// File path (relative to project root)
    pub file_path: String,

    /// Document ID (bs58-encoded)
    pub doc_id: String,

    /// Error message
    pub error: String,
}

/// Result of a sync operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncResult {
    /// The git gate was closed (or closed after the read): nothing merged,
    /// nothing written.
    Skipped,

    /// No changes detected - both automerge and filesystem unchanged since last sync.
    NoChanges,

    /// Automerge had changes (from remote peers), filesystem was unchanged.
    /// Content was written from automerge to filesystem.
    AutomergeChanged { new_len: usize },

    /// Filesystem had changes, automerge was unchanged.
    /// Content was read from filesystem into automerge.
    FilesystemChanged { new_len: usize },

    /// Both automerge and filesystem had changes.
    /// Changes were merged using CRDT semantics.
    BothChanged { merged_len: usize },
}

#[cfg(test)]
mod tests {
    use super::*;
    use automerge::{Automerge, ObjType};
    use samod::Repo;
    use samod::storage::InMemoryStorage;
    use tempfile::TempDir;

    #[test]
    fn has_changes_only_counts_real_changes() {
        // no_changes is bookkeeping — files that were checked but didn't
        // need syncing. It must NOT make has_changes() true; otherwise the
        // periodic-sync gate fires on every tick.
        let r = SyncAllResult {
            no_changes: 5,
            ..Default::default()
        };
        assert!(!r.has_changes());
        assert_eq!(r.total_synced(), 5);

        // automerge_changed, filesystem_changed, both_changed each
        // independently flip has_changes().
        let r = SyncAllResult {
            automerge_changed: 1,
            ..Default::default()
        };
        assert!(r.has_changes());

        let r = SyncAllResult {
            filesystem_changed: 1,
            ..Default::default()
        };
        assert!(r.has_changes());

        let r = SyncAllResult {
            both_changed: 1,
            ..Default::default()
        };
        assert!(r.has_changes());

        // Skipped + errors are reported elsewhere; has_changes() is
        // strictly about "did syncing produce a state change?".
        let r = SyncAllResult {
            skipped: 3,
            ..Default::default()
        };
        assert!(!r.has_changes());
    }

    // ===== contained_join lexical containment =====

    #[test]
    fn contained_join_accepts_ordinary_nested_paths() {
        let root = Path::new("/project");
        assert_eq!(
            contained_join(root, "index.qmd"),
            Some(root.join("index.qmd"))
        );
        assert_eq!(
            contained_join(root, "chapters/intro.qmd"),
            Some(root.join("chapters/intro.qmd"))
        );
        // `.` components are ignored.
        assert_eq!(
            contained_join(root, "a/./b.qmd"),
            Some(root.join("a/b.qmd"))
        );
    }

    #[test]
    fn contained_join_accepts_internal_parent_that_stays_in_root() {
        let root = Path::new("/project");
        assert_eq!(contained_join(root, "a/../b.qmd"), Some(root.join("b.qmd")));
    }

    #[test]
    fn contained_join_rejects_parent_escape() {
        let root = Path::new("/project");
        assert_eq!(contained_join(root, "../escape.txt"), None);
        assert_eq!(contained_join(root, "a/../../escape.txt"), None);
    }

    #[test]
    fn contained_join_rejects_absolute_unix() {
        let root = Path::new("/project");
        assert_eq!(contained_join(root, "/etc/passwd"), None);
    }

    #[test]
    fn contained_join_rejects_rooted_and_windows_prefixed() {
        let root = Path::new("/project");
        // Leading slash → RootDir component on every platform.
        assert_eq!(contained_join(root, "/x"), None);
        // Windows drive / UNC prefixes parse as Component::Prefix on Windows;
        // on Unix the backslash forms are a single Normal segment (no escape),
        // so only assert the reject where the prefix is actually recognized.
        #[cfg(windows)]
        {
            assert_eq!(contained_join(root, r"C:\x"), None);
            assert_eq!(contained_join(root, r"\\?\C:\x"), None);
        }
    }

    #[test]
    fn contained_join_rejects_paths_folding_to_root() {
        let root = Path::new("/project");
        // All resolve to project_root itself (a directory), never a file under it.
        assert_eq!(contained_join(root, ""), None);
        assert_eq!(contained_join(root, "."), None);
        assert_eq!(contained_join(root, "a/.."), None);
        assert_eq!(contained_join(root, "a/b/../.."), None);
    }

    // ===== G36: reserved segments, backslashes, odd segment shapes =====

    #[test]
    fn contained_join_rejects_reserved_segments_case_insensitively() {
        let root = Path::new("/project");
        for rel in [
            ".git/hooks/h",
            ".GIT/config",
            "a/.git/x",
            ".quarto-hub/x",
            ".Quarto-Hub/x",
            ".vscode/tasks.json",
            "sub/.VSCode/tasks.json",
        ] {
            assert_eq!(contained_join(root, rel), None, "{rel}");
        }
        // Names that merely contain a reserved name stay legal.
        assert!(contained_join(root, "git/x.qmd").is_some());
        assert!(contained_join(root, ".gitignore").is_some());
        assert!(contained_join(root, "a.vscode/x.qmd").is_some());
    }

    #[test]
    fn contained_join_rejects_every_backslash() {
        // On POSIX a backslash is an ordinary character, so a lexical
        // component walk sees one segment; the product check must reject it.
        let root = Path::new("/project");
        for rel in [r"a\b", r"C:\x", r"a\..\..\x", r"\x", r"x\"] {
            assert_eq!(contained_join(root, rel), None, "{rel}");
        }
    }

    #[test]
    fn contained_join_rejects_colon_and_trailing_dot_or_space_segments() {
        let root = Path::new("/project");
        for rel in [
            "a:b.qmd", "dir/C:", "a./x.qmd", "x/b.", "x/b ", ".git.", ".git ",
        ] {
            assert_eq!(contained_join(root, rel), None, "{rel}");
        }
        assert!(contained_join(root, "a.b/c d.qmd").is_some());
    }

    #[cfg(unix)]
    #[test]
    fn existing_symlinked_parent_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        std::fs::create_dir_all(root.join("real")).unwrap();

        assert_eq!(contained_join_checked(&root, "link/x.qmd"), None);
        assert!(contained_join_checked(&root, "real/x.qmd").is_some());
        // A parent that does not exist yet is fine: nothing to follow.
        assert!(contained_join_checked(&root, "new/dir/x.qmd").is_some());
    }

    /// Index keys as paths: forward slashes, drive and UNC forms, long paths, case (Windows run item a4, W4).
    mod path_keys {
        use super::*;
        use quarto_git_epochs::registry::{self, Entry, RegistryView};

        fn key_of(root: &Path, joined: &Path) -> String {
            joined
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_str().unwrap().to_string())
                .collect::<Vec<_>>()
                .join("/")
        }

        #[test]
        fn drive_letter_and_unc_forms_are_rejected_on_every_platform() {
            let tmp = TempDir::new().unwrap();
            for rel in [
                "C:/x.qmd",
                "c:x.qmd",
                r"C:\x.qmd",
                "//server/share/x.qmd",
                r"\\server\share\x.qmd",
                r"\\?\C:\x.qmd",
                "a/C:/x.qmd",
            ] {
                assert_eq!(contained_join(tmp.path(), rel), None, "{rel}");
                assert_eq!(contained_join_checked(tmp.path(), rel), None, "{rel}");
            }
        }

        #[test]
        fn a_native_root_with_a_drive_or_unc_prefix_joins_keys_with_forward_slashes() {
            // The root is whatever the platform's temp directory is: `C:\...` on Windows, `/var/...` elsewhere.
            let tmp = TempDir::new().unwrap();
            let root = tmp.path().canonicalize().unwrap();
            let joined = contained_join_checked(&root, "chapters/part one/intro.qmd").unwrap();
            assert!(joined.starts_with(&root));
            assert_eq!(key_of(&root, &joined), "chapters/part one/intro.qmd");
            // The key never carries a native separator, even where `join` produced one.
            assert!(!key_of(&root, &joined).contains('\\'));
        }

        #[test]
        fn a_path_longer_than_260_characters_round_trips_through_disk() {
            let tmp = TempDir::new().unwrap();
            let root = tmp.path().canonicalize().unwrap();
            let seg = "s".repeat(60);
            let rel = format!("{seg}/{seg}/{seg}/{seg}/{seg}/leaf.qmd");
            assert!(rel.len() > 260, "{}", rel.len());
            let joined = contained_join_checked(&root, &rel).unwrap();
            assert!(joined.as_os_str().len() > 260);
            std::fs::create_dir_all(joined.parent().unwrap()).unwrap();
            std::fs::write(&joined, b"long\n").unwrap();
            assert_eq!(std::fs::read(&joined).unwrap(), b"long\n");
            assert_eq!(key_of(&root, &joined), rel);
        }

        #[test]
        fn keys_keep_their_case_and_a_case_pair_is_flagged_as_a_collision() {
            let tmp = TempDir::new().unwrap();
            let upper = contained_join(tmp.path(), "Notes/A.qmd").unwrap();
            let lower = contained_join(tmp.path(), "notes/a.qmd").unwrap();
            // The join does not fold case, so on a case-insensitive file system these name one file; the
            // registry rule (G12) is what keeps them from being treated as two live documents.
            assert_ne!(upper, lower);
            let entry = |path: &str, doc: &str| Entry {
                path: path.into(),
                blob: "b".into(),
                doc: doc.into(),
                generation: 0,
            };
            let view = RegistryView {
                entries: vec![entry("Notes/A.qmd", "d1"), entry("notes/a.qmd", "d2")],
            };
            let flagged = registry::case_collisions(&view);
            assert!(flagged.contains("Notes/A.qmd") && flagged.contains("notes/a.qmd"));
            let unrelated = RegistryView {
                entries: vec![entry("a.qmd", "d1"), entry("b.qmd", "d2")],
            };
            assert!(registry::case_collisions(&unrelated).is_empty());
        }
    }

    /// Helper to create a test repo
    async fn create_test_repo() -> Repo {
        Repo::build_tokio()
            .with_storage(InMemoryStorage::new())
            .load()
            .await
    }

    /// Helper to create a document with text content
    fn create_doc_with_text(content: &str) -> Automerge {
        let mut doc = Automerge::new();
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            let text_obj = tx.put_object(ROOT, "text", ObjType::Text)?;
            tx.update_text(&text_obj, content)?;
            Ok(())
        })
        .unwrap();
        doc
    }

    /// Helper to read text from doc handle
    fn read_text_from_handle(handle: &DocHandle) -> String {
        handle.with_document(|doc| {
            let (_, text_obj) = doc.get(ROOT, "text").unwrap().unwrap();
            doc.text(&text_obj).unwrap()
        })
    }

    /// Helper to update text in doc handle
    fn update_text_in_handle(handle: &DocHandle, content: &str) {
        handle.with_document(|doc| {
            let (_, text_obj) = doc.get(ROOT, "text").unwrap().unwrap();
            doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                tx.update_text(&text_obj, content)?;
                Ok(())
            })
            .unwrap();
        });
    }

    /// GH #1349: the watcher hands `sync_file_by_path` a native path; the index key is
    /// `/`-separated. On POSIX a backslash in the file name stands in for the Windows separator.
    #[tokio::test]
    async fn sync_file_by_path_finds_a_nested_file_by_its_forward_slash_key() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path();
        let file = project_root.join("d00\\f.qmd");
        // `\` is a file-name character on Unix and a separator on Windows.
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "nested").unwrap();

        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();
        let handle = repo.create(create_doc_with_text("nested")).await.unwrap();
        index
            .add_file("d00/f.qmd", &handle.document_id().to_string())
            .unwrap();
        let mut sync_state = SyncState::load(project_root).unwrap();

        let result = sync_file_by_path(
            &repo,
            &index,
            &file,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await
        .unwrap();
        assert!(
            result.is_some(),
            "the nested file must be found in the index"
        );
    }

    #[tokio::test]
    async fn test_sync_no_changes() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create document with content
        let doc = create_doc_with_text("Hello, world!");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Create file with same content
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Hello, world!").unwrap();

        // Create sync state and set initial checkpoint
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Hello, world!"));

        // Sync should detect no changes
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert_eq!(result, SyncResult::NoChanges);

        // Content should be unchanged
        assert_eq!(read_text_from_handle(&handle), "Hello, world!");
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Hello, world!"
        );
    }

    #[tokio::test]
    async fn test_sync_filesystem_changed() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create document with content
        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Create file with different (newer) content
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Modified by filesystem").unwrap();

        // Create sync state with checkpoint at original state
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Original content"));

        // Sync should pull filesystem changes into automerge
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::FilesystemChanged { .. }));

        // Both should now have filesystem content
        assert_eq!(read_text_from_handle(&handle), "Modified by filesystem");
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Modified by filesystem"
        );
    }

    #[tokio::test]
    async fn test_sync_automerge_changed() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create document with initial content
        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Record checkpoint at initial state
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let initial_heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &initial_heads, &sha256_hash("Original content"));

        // Create file with original content (filesystem unchanged)
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Original content").unwrap();

        // Modify automerge document (simulating remote peer changes)
        update_text_in_handle(&handle, "Modified by automerge");

        // Sync should push automerge changes to filesystem
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::AutomergeChanged { .. }));

        // Both should now have automerge content
        assert_eq!(read_text_from_handle(&handle), "Modified by automerge");
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Modified by automerge"
        );
    }

    #[tokio::test]
    async fn test_sync_both_changed() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create document with initial content
        let doc = create_doc_with_text("Line one\nLine two");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Record checkpoint at initial state
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let initial_heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &initial_heads, &sha256_hash("Line one\nLine two"));

        // Create file with different changes
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Line one\nLine two - fs edit").unwrap();

        // Modify automerge document differently
        update_text_in_handle(&handle, "Line one - am edit\nLine two");

        // Sync should merge both changes
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::BothChanged { .. }));

        // Both should have merged content (exact result depends on CRDT merge)
        let merged = read_text_from_handle(&handle);
        let file_content = std::fs::read_to_string(&file_path).unwrap();

        // They should be the same after sync
        assert_eq!(merged, file_content);

        // And should contain elements from both edits (CRDT merge behavior)
        // The exact merge result depends on automerge's CRDT semantics
        assert!(!merged.is_empty());
    }

    #[tokio::test]
    async fn test_sync_first_run_no_checkpoint() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create document with content
        let doc = create_doc_with_text("Initial content");
        let handle = repo.create(doc).await.unwrap();

        // Create file with same content
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Initial content").unwrap();

        // Create sync state WITHOUT any checkpoint (first run scenario)
        let mut sync_state = SyncState::load(temp.path()).unwrap();

        // Sync should work even without prior checkpoint
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();

        // Should detect as filesystem changed (since no checkpoint means we treat
        // current heads as checkpoint, and file content differs from... wait, file
        // content is same as doc content, so it should actually be no-change
        // after the first "sync" establishes the checkpoint)
        //
        // Actually on first run:
        // - checkpoint_heads will be None, so we use current heads
        // - fs_content will match doc content (both "Initial content")
        // - But we don't have a checkpoint hash, so fs_unchanged will be false
        // So it will detect as "filesystem changed" even though content is same
        //
        // This is acceptable - the first sync establishes the checkpoint
        assert!(
            matches!(result, SyncResult::NoChanges)
                || matches!(result, SyncResult::FilesystemChanged { .. })
        );

        // After sync, checkpoint should be set
        let doc_id = handle.document_id().to_string();
        assert!(sync_state.has_checkpoint(&doc_id));
    }

    #[tokio::test]
    async fn test_sync_all_documents() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path();

        // Create project structure with multiple files
        std::fs::write(project_root.join("file1.qmd"), "Content 1").unwrap();
        std::fs::write(project_root.join("file2.qmd"), "Content 2").unwrap();
        std::fs::create_dir(project_root.join("subdir")).unwrap();
        std::fs::write(project_root.join("subdir/file3.qmd"), "Content 3").unwrap();

        let repo = create_test_repo().await;

        // Create index and add files (simulating what reconcile_files_with_index does)
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        // Create documents for each file and add to index
        for (path, content) in [
            ("file1.qmd", "Content 1"),
            ("file2.qmd", "Content 2"),
            ("subdir/file3.qmd", "Content 3"),
        ] {
            let doc = create_doc_with_text(content);
            let handle = repo.create(doc).await.unwrap();
            let doc_id = handle.document_id().to_string();
            index.add_file(path, &doc_id).unwrap();
        }

        // Create sync state
        let mut sync_state = SyncState::load(project_root).unwrap();

        // Sync all documents
        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;

        // All 3 documents should be synced (first run, so filesystem_changed)
        assert_eq!(result.total_synced(), 3);
        assert!(!result.has_errors());

        // Now sync again - should all be no_changes
        let result2 = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;
        assert_eq!(result2.no_changes, 3);
        assert_eq!(result2.total_synced(), 3);
    }

    #[tokio::test]
    async fn sync_all_skips_deleted_file_under_writeback() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path();

        std::fs::write(project_root.join("existing.qmd"), "I exist").unwrap();

        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let doc = create_doc_with_text("I exist");
        let handle = repo.create(doc).await.unwrap();
        index
            .add_file("existing.qmd", &handle.document_id().to_string())
            .unwrap();

        let mut sync_state = SyncState::load(project_root).unwrap();

        // First sync establishes the checkpoint for the doc.
        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;
        assert_eq!(result.total_synced(), 1);
        assert!(!result.has_errors());

        // Delete the file on disk. The entry has a checkpoint, so this is
        // the deleted-on-disk case the missing-file guard exists for: the
        // entry must keep skipping and the file must NOT be resurrected
        // from its automerge doc.
        std::fs::remove_file(project_root.join("existing.qmd")).unwrap();
        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;
        assert_eq!(result.skipped, 1);
        assert!(!result.has_errors());
        assert!(!project_root.join("existing.qmd").exists());
    }

    // ========== VFS-created file write-back tests ==========
    //
    // A share guest who creates a file (New File dialog / asset upload)
    // produces an index entry + automerge doc with no disk file and no sync
    // checkpoint. Under WriteBack (`--allow-edit`) the hub must create the
    // file on disk; under ReadOnly nothing persists by design.

    #[tokio::test]
    async fn sync_all_creates_vfs_only_text_file_under_writeback() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path();

        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        // VFS-created file: index entry and doc exist, but nothing is on
        // disk and no checkpoint was ever recorded for the doc.
        let doc = create_doc_with_text("# Hello from the VFS\n");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();
        index.add_file("guest-notes.qmd", &doc_id).unwrap();

        let mut sync_state = SyncState::load(project_root).unwrap();

        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;

        let file_path = project_root.join("guest-notes.qmd");
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "# Hello from the VFS\n"
        );
        assert_eq!(result.automerge_changed, 1);
        assert_eq!(result.skipped, 0);
        assert!(!result.has_errors());
        assert!(sync_state.has_checkpoint(&doc_id));

        // Creation sets the checkpoint, so the next sync is a no-op — this
        // also pins the watcher-echo case: the hub's own write must not
        // re-trigger a sync.
        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;
        assert_eq!(result.no_changes, 1);
        assert!(!result.has_changes());
    }

    #[tokio::test]
    async fn sync_all_creates_vfs_only_binary_file_under_writeback() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path();

        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        // Guest asset upload: binary doc, no disk file, no checkpoint.
        let content = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]; // PNG header
        let doc = create_doc_with_binary(&content, "image/png");
        let handle = repo.create(doc).await.unwrap();
        index
            .add_file("upload.png", &handle.document_id().to_string())
            .unwrap();

        let mut sync_state = SyncState::load(project_root).unwrap();

        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;

        assert_eq!(result.automerge_changed, 1);
        assert!(!result.has_errors());
        assert_eq!(
            std::fs::read(project_root.join("upload.png")).unwrap(),
            content
        );
    }

    #[tokio::test]
    async fn sync_all_creates_nested_parent_dirs() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path();

        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let doc = create_doc_with_text("# New chapter\n");
        let handle = repo.create(doc).await.unwrap();
        index
            .add_file("chapters/new/intro.qmd", &handle.document_id().to_string())
            .unwrap();

        let mut sync_state = SyncState::load(project_root).unwrap();

        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;

        assert_eq!(result.automerge_changed, 1);
        assert!(!result.has_errors());
        assert_eq!(
            std::fs::read_to_string(project_root.join("chapters/new/intro.qmd")).unwrap(),
            "# New chapter\n"
        );
    }

    #[tokio::test]
    async fn sync_all_skips_vfs_only_file_under_readonly() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path();

        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let doc = create_doc_with_text("ephemeral");
        let handle = repo.create(doc).await.unwrap();
        index
            .add_file("guest-notes.qmd", &handle.document_id().to_string())
            .unwrap();

        let mut sync_state = SyncState::load(project_root).unwrap();

        // ReadOnly (no `--allow-edit`): nothing persists by design — the
        // VFS-only file is skipped and never hits disk.
        let result = sync_all_documents(
            &repo,
            &index,
            project_root,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .await;

        assert_eq!(result.skipped, 1);
        assert!(!result.has_errors());
        assert!(!project_root.join("guest-notes.qmd").exists());
    }

    /// A VFS-create whose path traverses an in-root symlink pointing outside
    /// the root must be rejected (nearest-existing-ancestor canonicalize
    /// fails the `starts_with(real_root)` check), never created outside.
    #[cfg(unix)]
    #[tokio::test]
    async fn sync_all_create_rejects_symlink_escape() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path().join("project");
        std::fs::create_dir(&project_root).unwrap();

        // Victim dir outside the root; `project/linked` symlinks to it.
        let outside = temp.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, project_root.join("linked")).unwrap();

        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        // No `..` in the key — the lexical check passes; only the
        // canonicalize + starts_with check catches the escape.
        let doc = create_doc_with_text("PWNED");
        let handle = repo.create(doc).await.unwrap();
        index
            .add_file("linked/evil.qmd", &handle.document_id().to_string())
            .unwrap();

        let mut sync_state = SyncState::load(&project_root).unwrap();

        let result = sync_all_documents(
            &repo,
            &index,
            &project_root,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .await;

        assert_eq!(result.rejected, 1, "symlink-escape create must be rejected");
        assert!(
            !outside.join("evil.qmd").exists(),
            "nothing may be written outside the project root"
        );
    }

    // ========== Binary file sync tests ==========

    /// Helper to create a binary document
    fn create_doc_with_binary(content: &[u8], mime_type: &str) -> Automerge {
        crate::resource::create_binary_document(content, mime_type).unwrap()
    }

    /// Helper to read binary content from doc handle
    fn read_binary_from_handle(handle: &DocHandle) -> Vec<u8> {
        handle.with_document(|doc| crate::resource::read_binary_content(doc).unwrap())
    }

    /// Helper to update binary content in doc handle
    fn update_binary_in_handle(handle: &DocHandle, content: &[u8], mime_type: &str) {
        handle.with_document(|doc| {
            doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                tx.put(ROOT, "content", content.to_vec())?;
                tx.put(ROOT, "mimeType", mime_type)?;
                tx.put(ROOT, "hash", compute_hash(content))?;
                Ok(())
            })
            .unwrap();
        });
    }

    #[tokio::test]
    async fn test_sync_binary_no_changes() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create binary document with content
        let binary_content = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]; // PNG header
        let doc = create_doc_with_binary(&binary_content, "image/png");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Create file with same content
        let file_path = temp.path().join("image.png");
        std::fs::write(&file_path, &binary_content).unwrap();

        // Create sync state and set initial checkpoint
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let content_hash = compute_hash(&binary_content);
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &content_hash);

        // Sync should detect no changes
        let result = sync_binary_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert_eq!(result, SyncResult::NoChanges);

        // Content should be unchanged
        assert_eq!(read_binary_from_handle(&handle), binary_content);
        assert_eq!(std::fs::read(&file_path).unwrap(), binary_content);
    }

    #[tokio::test]
    async fn test_sync_binary_filesystem_changed() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create binary document
        let original_content = vec![0x89, 0x50, 0x4E, 0x47]; // short PNG-like header
        let doc = create_doc_with_binary(&original_content, "image/png");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Create file with modified content
        let modified_content = vec![0xFF, 0xD8, 0xFF, 0xE0]; // JPEG header
        let file_path = temp.path().join("image.jpg");
        std::fs::write(&file_path, &modified_content).unwrap();

        // Create sync state with checkpoint at original state
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &compute_hash(&original_content));

        // Sync should update document from filesystem
        let result = sync_binary_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::FilesystemChanged { .. }));

        // Document should have new content
        assert_eq!(read_binary_from_handle(&handle), modified_content);
    }

    #[tokio::test]
    async fn test_sync_binary_automerge_changed() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create binary document with initial content
        let original_content = vec![0x89, 0x50, 0x4E, 0x47];
        let doc = create_doc_with_binary(&original_content, "image/png");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Create file with original content (unchanged)
        let file_path = temp.path().join("image.png");
        std::fs::write(&file_path, &original_content).unwrap();

        // Record checkpoint at initial state
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let initial_heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &initial_heads, &compute_hash(&original_content));

        // Modify document (simulating remote peer changes)
        let new_content = vec![0xFF, 0xD8, 0xFF, 0xE0];
        update_binary_in_handle(&handle, &new_content, "image/jpeg");

        // Sync should push document changes to filesystem
        let result = sync_binary_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::AutomergeChanged { .. }));

        // File should have new content
        assert_eq!(std::fs::read(&file_path).unwrap(), new_content);
    }

    #[tokio::test]
    async fn test_sync_binary_both_changed_filesystem_wins() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create binary document
        let original_content = vec![0x00, 0x01, 0x02, 0x03];
        let doc = create_doc_with_binary(&original_content, "application/octet-stream");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        // Record checkpoint
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let initial_heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &initial_heads, &compute_hash(&original_content));

        // Modify filesystem
        let fs_content = vec![0x10, 0x11, 0x12, 0x13];
        let file_path = temp.path().join("data.bin");
        std::fs::write(&file_path, &fs_content).unwrap();

        // Modify document differently
        let doc_content = vec![0x20, 0x21, 0x22, 0x23];
        update_binary_in_handle(&handle, &doc_content, "application/octet-stream");

        // Sync should pick filesystem (last-writer-wins for binary)
        let result = sync_binary_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::BothChanged { .. }));

        // Filesystem content wins
        assert_eq!(read_binary_from_handle(&handle), fs_content);
        assert_eq!(std::fs::read(&file_path).unwrap(), fs_content);
    }

    #[tokio::test]
    async fn test_sync_document_auto_dispatches_text() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create text document
        let doc = create_doc_with_text("Hello text");
        let handle = repo.create(doc).await.unwrap();

        // Create file
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Hello text").unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();

        // sync_document_auto should work for text documents
        let result = sync_document_auto(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        );
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_sync_document_auto_dispatches_binary() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create binary document
        let content = vec![0x89, 0x50, 0x4E, 0x47];
        let doc = create_doc_with_binary(&content, "image/png");
        let handle = repo.create(doc).await.unwrap();

        // Create file
        let file_path = temp.path().join("image.png");
        std::fs::write(&file_path, &content).unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();

        // sync_document_auto should work for binary documents
        let result = sync_document_auto(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        );
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_sync_document_auto_uses_extension_fallback() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create an empty/invalid document (neither text nor content field)
        let mut doc = Automerge::new();
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            tx.put(ROOT, "other_field", "something")?;
            Ok(())
        })
        .unwrap();
        let handle = repo.create(doc).await.unwrap();

        // Create a .png file (should use binary sync based on extension)
        let content = vec![0x89, 0x50, 0x4E, 0x47];
        let file_path = temp.path().join("image.png");
        std::fs::write(&file_path, &content).unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();

        // sync_document_auto should fall back to extension-based detection
        // For binary extension with .png, it should use binary sync which
        // will update the empty document with the filesystem content
        let result = sync_document_auto(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        );
        assert!(result.is_ok());

        // After sync, document should have the binary content
        let doc_content = read_binary_from_handle(&handle);
        assert_eq!(doc_content, content);
    }

    #[tokio::test]
    async fn test_sync_document_auto_text_extension_fallback() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Create an empty/invalid document (neither text nor content field)
        let mut doc = Automerge::new();
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            tx.put(ROOT, "other_field", "something")?;
            Ok(())
        })
        .unwrap();
        let handle = repo.create(doc).await.unwrap();

        // Create a .qmd file (should use text sync based on extension)
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "# Hello").unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();

        // sync_document_auto should fall back to extension-based detection
        // For text extension .qmd, it should attempt text sync which will fail
        // because the document has no "text" field
        let result = sync_document_auto(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        );
        assert!(result.is_err());
    }

    // ========== DiskWritePolicy::ReadOnly tests (bd-ov4gqk3m) ==========

    #[tokio::test]
    async fn test_sync_readonly_automerge_change_not_written_to_disk() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Original content").unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Original content"));

        // Simulate a browser-originated document edit
        update_text_in_handle(&handle, "Modified by automerge");

        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::AutomergeChanged { .. }));

        // The file on disk must be untouched; the doc keeps its change.
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Original content"
        );
        assert_eq!(read_text_from_handle(&handle), "Modified by automerge");
    }

    #[tokio::test]
    async fn test_sync_readonly_repeat_sync_is_stable() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Original content").unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Original content"));

        update_text_in_handle(&handle, "Modified by automerge");

        // First sync absorbs the doc change without touching disk...
        sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();

        // ...and every subsequent sync is a no-op (no churn from the
        // 5-second periodic loop), with the file still untouched.
        let second = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert_eq!(second, SyncResult::NoChanges);
        let third = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert_eq!(third, SyncResult::NoChanges);
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Original content"
        );
    }

    #[tokio::test]
    async fn test_sync_readonly_repeated_doc_edits_are_not_clobbered() {
        // Repro for the `--ui editor --share` clobber (ephemeral editing
        // under ReadOnly): with the disk untouched, successive periodic
        // syncs must preserve ALL doc-side edits, not just the latest.
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Original content").unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Original content"));

        // First browser edit; the first periodic sync absorbs it (disk
        // untouched, doc keeps the change).
        update_text_in_handle(&handle, "Original content\nedit-1");
        sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert_eq!(read_text_from_handle(&handle), "Original content\nedit-1");

        // A second browser edit lands before the next periodic sync. The
        // disk has NOT changed, so this sync must leave both edits intact.
        update_text_in_handle(&handle, "Original content\nedit-1\nedit-2");
        sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert_eq!(
            read_text_from_handle(&handle),
            "Original content\nedit-1\nedit-2",
            "the second periodic sync clobbered the first edit"
        );
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Original content"
        );
    }

    #[tokio::test]
    async fn test_sync_readonly_filesystem_change_syncs_to_doc() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Modified by filesystem").unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Original content"));

        // The disk → automerge direction must be unaffected by ReadOnly.
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::FilesystemChanged { .. }));
        assert_eq!(read_text_from_handle(&handle), "Modified by filesystem");
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Modified by filesystem"
        );
    }

    #[tokio::test]
    async fn test_sync_readonly_disk_edit_converges_doc_to_disk() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Original content").unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Original content"));

        // A doc-side edit is absorbed (file untouched)...
        update_text_in_handle(&handle, "Rogue browser edit");
        sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();

        // ...then the user edits the file on disk. Disk is authoritative:
        // the next sync converges the document back to exactly the disk
        // content, discarding the doc-side edit rather than merging it.
        std::fs::write(&file_path, "Original content, user addition").unwrap();
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::FilesystemChanged { .. }));
        assert_eq!(
            read_text_from_handle(&handle),
            "Original content, user addition"
        );
        assert_eq!(
            std::fs::read_to_string(&file_path).unwrap(),
            "Original content, user addition"
        );
    }

    #[tokio::test]
    async fn test_sync_binary_readonly_doc_change_reverts_to_filesystem() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        let original = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        let doc = create_doc_with_binary(&original, "image/png");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();

        let file_path = temp.path().join("image.png");
        std::fs::write(&file_path, &original).unwrap();

        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &compute_hash(&original));

        // Simulate a remote binary update
        let remote = vec![0xFF, 0xD8, 0xFF, 0xE0];
        update_binary_in_handle(&handle, &remote, "image/jpeg");

        // ReadOnly: the file must not be written; the document is reverted
        // to the filesystem content (binary has no merge, so divergence
        // would otherwise re-trigger every periodic sync).
        let result = sync_binary_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert!(!matches!(result, SyncResult::NoChanges));
        assert_eq!(std::fs::read(&file_path).unwrap(), original);
        assert_eq!(read_binary_from_handle(&handle), original);

        // And the cycle terminates: next sync is a no-op.
        let second = sync_binary_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::ReadOnly,
        )
        .unwrap();
        assert_eq!(second, SyncResult::NoChanges);
    }

    /// Assert every change in the document's history decodes with
    /// `author: null` (D8 audit helper — see the test below).
    fn assert_all_changes_authorless(handle: &DocHandle) {
        handle.with_document(|doc| {
            let changes = doc.get_changes(&[]);
            assert!(
                !changes.is_empty(),
                "expected at least one change in the document history"
            );
            for change in &changes {
                assert!(
                    change.author().is_none(),
                    "server-written change must carry no author (seq {})",
                    change.seq(),
                );
            }
        });
    }

    /// D8 audit: filesystem import/update writes stay authorless.
    ///
    /// The hub's sync paths write on behalf of no signed-in user, so —
    /// like the index-document writes — they carry no automerge author
    /// metadata (plan 2026-09-30-automerge-author-id-transition, D8).
    /// Pin: every change a filesystem→document sync produces decodes
    /// with `author: null`, making a future `LoadOptions::author` on
    /// this path a deliberate, test-visible act.
    #[tokio::test]
    async fn server_sync_writes_carry_no_author() {
        let temp = TempDir::new().unwrap();
        let repo = create_test_repo().await;

        // Text path: filesystem delta merged into the document
        // (fork / update_text / merge).
        let doc = create_doc_with_text("Original content");
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();
        let file_path = temp.path().join("test.qmd");
        std::fs::write(&file_path, "Modified by filesystem").unwrap();
        let mut sync_state = SyncState::load(temp.path()).unwrap();
        let heads = handle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&doc_id, &heads, &sha256_hash("Original content"));
        let result = sync_document(
            &handle,
            &file_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::FilesystemChanged { .. }));
        assert_all_changes_authorless(&handle);

        // Binary path: same discipline on the content/mimeType/hash
        // writes.
        let original_content = vec![0x89, 0x50, 0x4E, 0x47];
        let bdoc = create_doc_with_binary(&original_content, "image/png");
        let bhandle = repo.create(bdoc).await.unwrap();
        let bdoc_id = bhandle.document_id().to_string();
        let modified_content = vec![0xFF, 0xD8, 0xFF, 0xE0];
        let bfile_path = temp.path().join("image.jpg");
        std::fs::write(&bfile_path, &modified_content).unwrap();
        let bheads = bhandle.with_document(|doc| doc.get_heads());
        sync_state.set_checkpoint(&bdoc_id, &bheads, &compute_hash(&original_content));
        let result = sync_binary_document(
            &bhandle,
            &bfile_path,
            &mut sync_state,
            DiskWritePolicy::WriteBack,
        )
        .unwrap();
        assert!(matches!(result, SyncResult::FilesystemChanged { .. }));
        assert_all_changes_authorless(&bhandle);
    }
}
