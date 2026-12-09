//! Index document management
//!
//! The index document is a special automerge document that stores the mapping
//! from file paths (relative to project root) to automerge document IDs, plus
//! (V2+) a sidecar map of recorded engine captures keyed by the same paths.
//!
//! Structure:
//! ```text
//! ROOT
//! ├── files: Map<String, String>     // path -> document_id (bs58-encoded)
//! └── captures: Map<String, Map>     // path -> CaptureRef (V2+)
//!     where each CaptureRef map has:
//!       captureDocId: String       (required)
//!       staleness:    bool         (optional)
//!       state:        String       (optional — "idle" | "running" | "error")
//!       lastError:    String       (optional)
//! ```

use std::collections::HashMap;
use std::str::FromStr;

use automerge::{Automerge, ObjType, ROOT, ReadDoc, transaction::Transactable};
use samod::{DocHandle, DocumentId, Repo};
use tracing::{debug, info, warn};

use crate::error::{Error, Result};

/// Key in the ROOT map where file mappings are stored.
const FILES_KEY: &str = "files";

/// Key in the ROOT map where the capture sidecar lives (V2+).
const CAPTURES_KEY: &str = "captures";

/// Server-side state of an engine capture, mirrored in the sidecar.
///
/// Stored as a short string in automerge so the SPA can read it without
/// a discriminant; serialized as JSON `"idle"`/`"running"`/`"error"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureState {
    Idle,
    Running,
    Error,
}

impl CaptureState {
    fn as_str(&self) -> &'static str {
        match self {
            CaptureState::Idle => "idle",
            CaptureState::Running => "running",
            CaptureState::Error => "error",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "idle" => Some(CaptureState::Idle),
            "running" => Some(CaptureState::Running),
            "error" => Some(CaptureState::Error),
            _ => None,
        }
    }
}

/// Rust mirror of the TS `CaptureRef` shape in `@quarto/quarto-automerge-schema`.
///
/// Optional fields are omitted from the automerge map when None so V2 docs
/// without a recorded state remain forward-compatible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRef {
    pub capture_doc_id: String,
    pub staleness: Option<bool>,
    pub state: Option<CaptureState>,
    pub last_error: Option<String>,
}

/// Field names within a per-path capture sidecar entry. Kept in sync with
/// the TS `CaptureRef` interface in `@quarto/quarto-automerge-schema`.
mod capture_field {
    pub const CAPTURE_DOC_ID: &str = "captureDocId";
    pub const STALENESS: &str = "staleness";
    pub const STATE: &str = "state";
    pub const LAST_ERROR: &str = "lastError";
}

/// Handle to the project index document.
///
/// This wraps a samod DocHandle and provides a typed interface for
/// managing the path -> document_id mapping.
pub struct IndexDocument {
    handle: DocHandle,
}

impl IndexDocument {
    /// Load an existing index document by ID.
    pub async fn load(repo: &Repo, doc_id_str: &str) -> Result<Option<Self>> {
        let doc_id = DocumentId::from_str(doc_id_str)
            .map_err(|e| Error::IndexDocument(format!("invalid document ID: {}", e)))?;

        match repo.find(doc_id).await {
            Ok(Some(handle)) => {
                // Not the id: to an authenticated upstream it is a bearer
                // token, so it stays out of the log.
                info!("Loaded existing index document");
                Ok(Some(Self { handle }))
            }
            Ok(None) => {
                warn!("Index document not found in storage");
                Ok(None)
            }
            Err(_stopped) => Err(Error::IndexDocument("repo is stopped".to_string())),
        }
    }

    /// Create a new index document.
    ///
    /// Returns the new IndexDocument and its document ID as a string.
    pub async fn create(repo: &Repo) -> Result<(Self, String)> {
        // Create the initial document structure
        let mut doc = Automerge::new();
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            // Create the files map at ROOT
            tx.put_object(ROOT, FILES_KEY, ObjType::Map)?;
            Ok(())
        })
        .map_err(|e| Error::IndexDocument(format!("failed to initialize index: {:?}", e)))?;

        // Create the document in the repo
        let handle = repo
            .create(doc)
            .await
            .map_err(|_stopped| Error::IndexDocument("repo is stopped".to_string()))?;

        let doc_id_str = handle.document_id().to_string();
        info!(doc_id = %doc_id_str, "Created new index document");

        Ok((Self { handle }, doc_id_str))
    }

    /// Get the document ID as a string (bs58-encoded).
    pub fn document_id(&self) -> String {
        self.handle.document_id().to_string()
    }

    /// Get all file mappings from the index.
    ///
    /// Returns a map from relative file paths to document IDs (as strings).
    pub fn get_all_files(&self) -> HashMap<String, String> {
        self.handle.with_document(|doc| {
            let mut files = HashMap::new();

            // Get the files map object
            if let Some((_, files_obj)) = doc.get(ROOT, FILES_KEY).ok().flatten() {
                // Collect keys first to avoid borrow issues
                let keys: Vec<String> = doc.keys(&files_obj).collect();

                // Iterate over all keys in the map
                for key in keys {
                    if let Some(doc_id) = read_str_or_text(doc, &files_obj, &key) {
                        files.insert(key, doc_id);
                    }
                }
            }

            files
        })
    }

    /// Add a file mapping to the index.
    ///
    /// - `path`: Relative path to the file (e.g., "chapters/intro.qmd")
    /// - `doc_id`: The document ID for this file (bs58-encoded string)
    pub fn add_file(&self, path: &str, doc_id: &str) -> Result<()> {
        self.handle.with_document(|doc| {
            doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                // Get or create the files map
                let files_obj = match tx.get(ROOT, FILES_KEY)? {
                    Some((_, obj)) => obj,
                    None => tx.put_object(ROOT, FILES_KEY, ObjType::Map)?,
                };

                // Add the mapping
                tx.put(files_obj, path, doc_id)?;
                Ok(())
            })
            .map(|_success| ()) // Extract () from Success<()>
            .map_err(|e| Error::IndexDocument(format!("failed to add file: {:?}", e)))
        })
    }

    /// Remove a file mapping from the index.
    pub fn remove_file(&self, path: &str) -> Result<()> {
        self.handle.with_document(|doc| {
            doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                if let Some((_, files_obj)) = tx.get(ROOT, FILES_KEY)? {
                    tx.delete(files_obj, path)?;
                }
                Ok(())
            })
            .map(|_success| ()) // Extract () from Success<()>
            .map_err(|e| Error::IndexDocument(format!("failed to remove file: {:?}", e)))
        })
    }

    /// Check if a file path exists in the index.
    pub fn has_file(&self, path: &str) -> bool {
        self.handle.with_document(|doc| {
            if let Some((_, files_obj)) = doc.get(ROOT, FILES_KEY).ok().flatten() {
                doc.get(files_obj, path).ok().flatten().is_some()
            } else {
                false
            }
        })
    }

    /// Get the document ID for a specific file path.
    pub fn get_file(&self, path: &str) -> Option<String> {
        self.handle.with_document(|doc| {
            let (_, files_obj) = doc.get(ROOT, FILES_KEY).ok().flatten()?;
            read_str_or_text(doc, &files_obj, path)
        })
    }

    /// Get the underlying DocHandle for advanced operations.
    pub fn handle(&self) -> &DocHandle {
        &self.handle
    }

    /// Read all capture sidecar entries from the index. Returns an empty
    /// map when the `captures` key is absent (V0/V1 docs that haven't
    /// been written-to since the V2 schema landed).
    pub fn get_all_captures(&self) -> HashMap<String, CaptureRef> {
        self.handle.with_document(|doc| {
            let mut out = HashMap::new();
            let Some((_, captures_obj)) = doc.get(ROOT, CAPTURES_KEY).ok().flatten() else {
                return out;
            };
            let paths: Vec<String> = doc.keys(&captures_obj).collect();
            for path in paths {
                if let Some((_, entry_obj)) = doc.get(&captures_obj, &path).ok().flatten()
                    && let Some(cap) = read_capture_entry(doc, &entry_obj)
                {
                    out.insert(path, cap);
                }
            }
            out
        })
    }

    /// Read the capture sidecar entry for a single path.
    pub fn get_capture(&self, path: &str) -> Option<CaptureRef> {
        self.handle.with_document(|doc| {
            let (_, captures_obj) = doc.get(ROOT, CAPTURES_KEY).ok().flatten()?;
            let (_, entry_obj) = doc.get(&captures_obj, path).ok().flatten()?;
            read_capture_entry(doc, &entry_obj)
        })
    }

    /// Test whether the sidecar has an entry for the given path.
    pub fn has_capture(&self, path: &str) -> bool {
        self.handle.with_document(|doc| {
            let Some((_, captures_obj)) = doc.get(ROOT, CAPTURES_KEY).ok().flatten() else {
                return false;
            };
            doc.get(&captures_obj, path).ok().flatten().is_some()
        })
    }

    /// Insert or overwrite a capture sidecar entry. Creates the `captures`
    /// map on the ROOT object on first use (lazy V2 migration of legacy
    /// docs — opening for read remains a no-op).
    pub fn set_capture(&self, path: &str, capture: &CaptureRef) -> Result<()> {
        self.handle.with_document(|doc| {
            doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                put_capture_entry(tx, path, capture)
            })
            .map(|_| ())
            .map_err(|e| Error::IndexDocument(format!("failed to set capture: {:?}", e)))
        })
    }

    /// Read-modify-write one capture sidecar entry atomically: `f` sees the entry as it is
    /// now (`None` when absent) and returns the entry to store, or `None` to leave it as it
    /// is. Nothing else can write the index between the read and the write, so a caller that
    /// decided what to write from an older read can check that the entry is still the one it
    /// read. Returns whether it wrote.
    pub fn update_capture(
        &self,
        path: &str,
        f: impl FnOnce(Option<CaptureRef>) -> Option<CaptureRef>,
    ) -> Result<bool> {
        self.handle.with_document(|doc| {
            let current = doc
                .get(ROOT, CAPTURES_KEY)
                .ok()
                .flatten()
                .and_then(|(_, captures_obj)| doc.get(&captures_obj, path).ok().flatten())
                .and_then(|(_, entry_obj)| read_capture_entry(doc, &entry_obj));
            let Some(next) = f(current) else {
                return Ok(false);
            };
            doc.transact::<_, _, automerge::AutomergeError>(|tx| put_capture_entry(tx, path, &next))
                .map(|_| true)
                .map_err(|e| Error::IndexDocument(format!("failed to update capture: {:?}", e)))
        })
    }

    /// Delete a capture sidecar entry, if present.
    pub fn remove_capture(&self, path: &str) -> Result<()> {
        self.handle.with_document(|doc| {
            doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                if let Some((_, captures_obj)) = tx.get(ROOT, CAPTURES_KEY)?
                    && tx.get(&captures_obj, path)?.is_some()
                {
                    tx.delete(&captures_obj, path)?;
                }
                Ok(())
            })
            .map(|_| ())
            .map_err(|e| Error::IndexDocument(format!("failed to remove capture: {:?}", e)))
        })
    }
}

/// Read a string-valued map entry that may be stored as EITHER a scalar `Str`
/// OR an automerge `Text` object.
///
/// hub-client (`@automerge/automerge` 3.x, via `automerge-repo`) stores plain
/// string map-values — including the file-document ids in the `files` map — as
/// `Text` objects, not scalar strings (a `doc.files[path] = id` assignment
/// becomes a collaborative `Text`). A Rust reader using `Value::as_str()` alone
/// silently drops the `Text` form, so a project *created in hub-client* reads as
/// having **zero files** — which broke `q2 provide-hub` materialization
/// (bd-bm0vaetl). Rust-authored docs (project-mode hub) keep using the scalar
/// form; this accepts both. Same class of bug as the `metadata-as-str` lint.
fn read_str_or_text<D: ReadDoc>(doc: &D, obj: &automerge::ObjId, key: &str) -> Option<String> {
    let (value, id) = doc.get(obj, key).ok().flatten()?;
    if let Some(s) = value.as_str() {
        return Some(s.to_string());
    }
    if matches!(value, automerge::Value::Object(ObjType::Text)) {
        return doc.text(&id).ok();
    }
    None
}

/// Read a single CaptureRef out of an automerge entry map.
/// Returns None when the required `captureDocId` field is absent
/// (treated as a corrupt entry — caller may ignore or log).
/// Overwrite one capture entry inside a transaction: delete-then-create, so no optional
/// field of the previous entry survives. Creates the `captures` map on first use.
fn put_capture_entry(
    tx: &mut impl Transactable,
    path: &str,
    capture: &CaptureRef,
) -> std::result::Result<(), automerge::AutomergeError> {
    let captures_obj = match tx.get(ROOT, CAPTURES_KEY)? {
        Some((_, obj)) => obj,
        None => tx.put_object(ROOT, CAPTURES_KEY, ObjType::Map)?,
    };
    if tx.get(&captures_obj, path)?.is_some() {
        tx.delete(&captures_obj, path)?;
    }
    let entry_obj = tx.put_object(&captures_obj, path, ObjType::Map)?;
    tx.put(
        &entry_obj,
        capture_field::CAPTURE_DOC_ID,
        capture.capture_doc_id.as_str(),
    )?;
    if let Some(stale) = capture.staleness {
        tx.put(&entry_obj, capture_field::STALENESS, stale)?;
    }
    if let Some(state) = capture.state {
        tx.put(&entry_obj, capture_field::STATE, state.as_str())?;
    }
    if let Some(err) = &capture.last_error {
        tx.put(&entry_obj, capture_field::LAST_ERROR, err.as_str())?;
    }
    Ok(())
}

fn read_capture_entry<D: ReadDoc>(doc: &D, entry_obj: &automerge::ObjId) -> Option<CaptureRef> {
    let (capture_doc_id_val, _) = doc
        .get(entry_obj, capture_field::CAPTURE_DOC_ID)
        .ok()
        .flatten()?;
    let capture_doc_id = capture_doc_id_val.as_str()?.to_string();

    let staleness = doc
        .get(entry_obj, capture_field::STALENESS)
        .ok()
        .flatten()
        .and_then(|(v, _)| v.as_bool());

    let state = doc
        .get(entry_obj, capture_field::STATE)
        .ok()
        .flatten()
        .and_then(|(v, _)| v.as_str().and_then(CaptureState::from_str));

    let last_error = doc
        .get(entry_obj, capture_field::LAST_ERROR)
        .ok()
        .flatten()
        .and_then(|(v, _)| v.as_str().map(|s| s.to_string()));

    Some(CaptureRef {
        capture_doc_id,
        staleness,
        state,
        last_error,
    })
}

/// Load or create the index document.
///
/// This is the main entry point for index document lifecycle management.
/// - If `doc_id_str` is Some, attempts to load the existing document
/// - If loading fails or `doc_id_str` is None, creates a new document
///
/// Returns the IndexDocument and optionally the new document ID if one was created.
pub async fn load_or_create_index(
    repo: &Repo,
    doc_id_str: Option<&str>,
) -> Result<(IndexDocument, Option<String>)> {
    // Try to load existing index if we have an ID
    if let Some(id) = doc_id_str {
        if let Some(index) = IndexDocument::load(repo, id).await? {
            debug!(doc_id = %id, "Using existing index document");
            return Ok((index, None));
        }
        // If load returned None, the document wasn't found - create a new one
        warn!(doc_id = %id, "Index document ID was set but document not found, creating new");
    }

    // Create a new index document
    let (index, new_doc_id) = IndexDocument::create(repo).await?;
    Ok((index, Some(new_doc_id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use samod::storage::InMemoryStorage;

    async fn create_test_repo() -> Repo {
        Repo::build_tokio()
            .with_storage(InMemoryStorage::new())
            .load()
            .await
    }

    #[tokio::test]
    async fn test_create_index_document() {
        let repo = create_test_repo().await;

        let (index, doc_id) = IndexDocument::create(&repo).await.unwrap();

        assert!(!doc_id.is_empty());
        assert_eq!(index.document_id(), doc_id);

        // Should have empty files map
        let files = index.get_all_files();
        assert!(files.is_empty());
    }

    #[tokio::test]
    async fn test_add_and_get_files() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        // Add some files
        index.add_file("index.qmd", "doc-id-1").unwrap();
        index.add_file("chapters/intro.qmd", "doc-id-2").unwrap();

        // Check they exist
        assert!(index.has_file("index.qmd"));
        assert!(index.has_file("chapters/intro.qmd"));
        assert!(!index.has_file("nonexistent.qmd"));

        // Get specific file
        assert_eq!(index.get_file("index.qmd"), Some("doc-id-1".to_string()));

        // Get all files
        let files = index.get_all_files();
        assert_eq!(files.len(), 2);
        assert_eq!(files.get("index.qmd"), Some(&"doc-id-1".to_string()));
        assert_eq!(
            files.get("chapters/intro.qmd"),
            Some(&"doc-id-2".to_string())
        );
    }

    #[tokio::test]
    async fn get_all_files_reads_text_valued_ids() {
        // hub-client (@automerge/automerge 3.x) stores files[path] = docId as a
        // Text object, not a scalar string. get_all_files/get_file must read
        // both forms, or a project created in hub-client reads as zero files
        // and `q2 provide-hub` materializes nothing (bd-bm0vaetl).
        let repo = create_test_repo().await;

        let mut doc = Automerge::new();
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            let files = tx.put_object(ROOT, FILES_KEY, ObjType::Map)?;
            // JS style: the id is a Text object.
            let t = tx.put_object(&files, "index.qmd", ObjType::Text)?;
            tx.update_text(&t, "doc-id-from-js")?;
            // Rust style: the id is a scalar string.
            tx.put(&files, "about.qmd", "doc-id-from-rust")?;
            Ok(())
        })
        .unwrap();
        let handle = repo.create(doc).await.unwrap();
        let doc_id = handle.document_id().to_string();
        let index = IndexDocument::load(&repo, &doc_id).await.unwrap().unwrap();

        let files = index.get_all_files();
        assert_eq!(files.len(), 2, "both the Text and scalar ids must be read");
        assert_eq!(files.get("index.qmd"), Some(&"doc-id-from-js".to_string()));
        assert_eq!(
            files.get("about.qmd"),
            Some(&"doc-id-from-rust".to_string())
        );

        assert_eq!(
            index.get_file("index.qmd"),
            Some("doc-id-from-js".to_string())
        );
        assert!(index.has_file("index.qmd"));
    }

    #[tokio::test]
    async fn test_remove_file() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        index.add_file("index.qmd", "doc-id-1").unwrap();
        assert!(index.has_file("index.qmd"));

        index.remove_file("index.qmd").unwrap();
        assert!(!index.has_file("index.qmd"));
    }

    #[tokio::test]
    async fn test_load_existing_index() {
        let repo = create_test_repo().await;

        // Create an index and add some data
        let (index1, doc_id) = IndexDocument::create(&repo).await.unwrap();
        index1.add_file("test.qmd", "doc-123").unwrap();

        // Load it again by ID
        let index2 = IndexDocument::load(&repo, &doc_id).await.unwrap().unwrap();

        // Should have the same data
        assert_eq!(index2.get_file("test.qmd"), Some("doc-123".to_string()));
    }

    #[tokio::test]
    async fn test_load_or_create_new() {
        let repo = create_test_repo().await;

        let (index, new_id) = load_or_create_index(&repo, None).await.unwrap();

        // Should have created a new document
        assert!(new_id.is_some());
        assert_eq!(index.document_id(), new_id.unwrap());
    }

    #[tokio::test]
    async fn test_captures_initially_empty() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let captures = index.get_all_captures();
        assert!(captures.is_empty());
        assert!(!index.has_capture("index.qmd"));
        assert_eq!(index.get_capture("index.qmd"), None);
    }

    #[tokio::test]
    async fn test_set_and_get_capture() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let cap = CaptureRef {
            capture_doc_id: "cap-doc-1".to_string(),
            staleness: None,
            state: Some(CaptureState::Idle),
            last_error: None,
        };
        index.set_capture("index.qmd", &cap).unwrap();

        assert!(index.has_capture("index.qmd"));
        let got = index.get_capture("index.qmd").unwrap();
        assert_eq!(got.capture_doc_id, "cap-doc-1");
        assert_eq!(got.state, Some(CaptureState::Idle));
        assert_eq!(got.staleness, None);
        assert_eq!(got.last_error, None);
    }

    #[tokio::test]
    async fn test_update_capture_sees_the_current_entry_and_may_decline() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        // Absent: the closure sees None and may create the entry.
        let created = index
            .update_capture("index.qmd", |current| {
                assert_eq!(current, None);
                Some(CaptureRef {
                    capture_doc_id: "cap-1".to_string(),
                    staleness: Some(true),
                    state: Some(CaptureState::Running),
                    last_error: Some("old".to_string()),
                })
            })
            .unwrap();
        assert!(created);

        // Declining leaves the entry untouched.
        assert!(!index.update_capture("index.qmd", |_| None).unwrap());
        assert_eq!(
            index.get_capture("index.qmd").unwrap().capture_doc_id,
            "cap-1"
        );

        // A write replaces the whole entry, so a dropped optional field is gone.
        let wrote = index
            .update_capture("index.qmd", |current| {
                let current = current.unwrap();
                assert_eq!(current.capture_doc_id, "cap-1");
                Some(CaptureRef {
                    staleness: Some(false),
                    last_error: None,
                    ..current
                })
            })
            .unwrap();
        assert!(wrote);
        let got = index.get_capture("index.qmd").unwrap();
        assert_eq!(got.staleness, Some(false));
        assert_eq!(got.state, Some(CaptureState::Running));
        assert_eq!(got.last_error, None);
    }

    #[tokio::test]
    async fn test_set_capture_with_all_fields_roundtrips() {
        let repo = create_test_repo().await;
        let (index, doc_id) = IndexDocument::create(&repo).await.unwrap();

        let cap = CaptureRef {
            capture_doc_id: "cap-doc-2".to_string(),
            staleness: Some(true),
            state: Some(CaptureState::Error),
            last_error: Some("engine timed out".to_string()),
        };
        index.set_capture("posts/post1.qmd", &cap).unwrap();

        // Load via a fresh handle to verify it survives an automerge roundtrip
        let reloaded = IndexDocument::load(&repo, &doc_id).await.unwrap().unwrap();
        let got = reloaded.get_capture("posts/post1.qmd").unwrap();
        assert_eq!(got.capture_doc_id, "cap-doc-2");
        assert_eq!(got.staleness, Some(true));
        assert_eq!(got.state, Some(CaptureState::Error));
        assert_eq!(got.last_error, Some("engine timed out".to_string()));
    }

    #[tokio::test]
    async fn test_overwrite_capture() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let cap1 = CaptureRef {
            capture_doc_id: "cap-doc-1".to_string(),
            staleness: None,
            state: Some(CaptureState::Running),
            last_error: None,
        };
        index.set_capture("index.qmd", &cap1).unwrap();

        let cap2 = CaptureRef {
            capture_doc_id: "cap-doc-2".to_string(),
            staleness: Some(false),
            state: Some(CaptureState::Idle),
            last_error: None,
        };
        index.set_capture("index.qmd", &cap2).unwrap();

        let got = index.get_capture("index.qmd").unwrap();
        assert_eq!(got.capture_doc_id, "cap-doc-2");
        assert_eq!(got.state, Some(CaptureState::Idle));
    }

    #[tokio::test]
    async fn test_remove_capture() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let cap = CaptureRef {
            capture_doc_id: "cap-doc-1".to_string(),
            staleness: None,
            state: None,
            last_error: None,
        };
        index.set_capture("index.qmd", &cap).unwrap();
        assert!(index.has_capture("index.qmd"));

        index.remove_capture("index.qmd").unwrap();
        assert!(!index.has_capture("index.qmd"));
        assert_eq!(index.get_capture("index.qmd"), None);
    }

    #[tokio::test]
    async fn test_get_all_captures() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        let cap_a = CaptureRef {
            capture_doc_id: "cap-a".to_string(),
            staleness: None,
            state: None,
            last_error: None,
        };
        let cap_b = CaptureRef {
            capture_doc_id: "cap-b".to_string(),
            staleness: Some(true),
            state: Some(CaptureState::Running),
            last_error: None,
        };
        index.set_capture("a.qmd", &cap_a).unwrap();
        index.set_capture("b.qmd", &cap_b).unwrap();

        let all = index.get_all_captures();
        assert_eq!(all.len(), 2);
        assert_eq!(all["a.qmd"].capture_doc_id, "cap-a");
        assert_eq!(all["b.qmd"].capture_doc_id, "cap-b");
        assert_eq!(all["b.qmd"].state, Some(CaptureState::Running));
    }

    #[tokio::test]
    async fn test_files_and_captures_are_independent_maps() {
        // The sidecar (captures) is keyed by the same path as files
        // but the maps are independent — removing a file does not
        // automatically remove its capture entry, and vice versa.
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        index.add_file("index.qmd", "doc-id-1").unwrap();
        let cap = CaptureRef {
            capture_doc_id: "cap-1".to_string(),
            staleness: None,
            state: None,
            last_error: None,
        };
        index.set_capture("index.qmd", &cap).unwrap();

        index.remove_file("index.qmd").unwrap();
        assert!(!index.has_file("index.qmd"));
        // Capture sidecar entry is still present — caller is responsible
        // for cleaning it up alongside the file (tracked as a risk in
        // the Phase C plan §Risks #3).
        assert!(index.has_capture("index.qmd"));
    }

    #[tokio::test]
    async fn test_load_or_create_existing() {
        let repo = create_test_repo().await;

        // Create an index first
        let (index1, doc_id) = IndexDocument::create(&repo).await.unwrap();
        index1.add_file("existing.qmd", "existing-doc").unwrap();

        // Load it via load_or_create
        let (index2, new_id) = load_or_create_index(&repo, Some(&doc_id)).await.unwrap();

        // Should have loaded existing (no new ID)
        assert!(new_id.is_none());
        assert_eq!(
            index2.get_file("existing.qmd"),
            Some("existing-doc".to_string())
        );
    }

    /// D8 audit: hub-server writes stay authorless.
    ///
    /// Server-authored changes (files map, capture sidecar) do not
    /// originate from a signed-in or locally identified user, and the
    /// author-ID transition deliberately mints no synthetic "hub" author
    /// (plan 2026-09-30-automerge-author-id-transition, D8). Every change
    /// the server writes must therefore decode with `author: null` —
    /// attribution readers fall back to the actor. Pinning that here
    /// makes a future `LoadOptions::author` / `set_author` on a server
    /// write path a deliberate, test-visible act.
    #[tokio::test]
    async fn server_writes_carry_no_author() {
        let repo = create_test_repo().await;
        let (index, _) = IndexDocument::create(&repo).await.unwrap();

        // Drive every server write path on the index document: files
        // map (add/remove) and capture sidecar (set/remove).
        index.add_file("index.qmd", "doc-id-1").unwrap();
        index.add_file("chapters/intro.qmd", "doc-id-2").unwrap();
        let cap = CaptureRef {
            capture_doc_id: "cap-doc-1".to_string(),
            staleness: None,
            state: Some(CaptureState::Idle),
            last_error: None,
        };
        index.set_capture("index.qmd", &cap).unwrap();
        index.remove_file("chapters/intro.qmd").unwrap();
        index.remove_capture("index.qmd").unwrap();

        index.handle().with_document(|doc| {
            let changes = doc.get_changes(&[]);
            assert!(
                changes.len() >= 5,
                "expected the writes above to have produced changes, got {}",
                changes.len()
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
}
