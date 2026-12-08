//! Hub context - shared state for the server
//!
//! Contains the automerge repo and storage manager.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use automerge::{Automerge, ObjType, ROOT, transaction::Transactable};
use axum::http::StatusCode;
use axum_jwt_auth::JwtDecoder;
use samod::storage::TokioFilesystemStorage;
use samod::{AcceptorHandle, Repo, ShareConfig};
use tokio::sync::Mutex;
use tracing::{debug, info, warn};

use crate::auth::{self, AuthConfig, AuthState, OidcClaims};
use crate::discovery::ProjectFiles;
use crate::error::Result;
use crate::index::{IndexDocument, load_or_create_index};
use crate::peer::spawn_peer_connection;
use crate::resource::{create_binary_document, detect_mime_type};
use crate::revocation::{RevocationLedger, RevocationStatus};
use crate::session::{SessionKeys, SessionLifetimes, VerifiedSession};
use crate::storage::StorageManager;
use crate::sync::{
    DiskWritePolicy, IndexPaths, SyncAllResult, SyncResult, resolves_inside, sync_all_documents,
    sync_file_by_path,
};
use crate::sync_state::SyncState;
use crate::upstream::{HubSharePolicy, UpstreamConfig};
use crate::watch::WatchFilter;

/// Configuration for the hub.
#[derive(Debug)]
pub struct HubConfig {
    /// Port to listen on
    pub port: u16,

    /// Host to bind to
    pub host: String,

    /// URLs of sync servers to peer with
    pub peers: Vec<String>,

    /// Periodic filesystem sync interval in seconds.
    /// Set to None to disable periodic sync.
    /// Default: 30 seconds.
    pub sync_interval_secs: Option<u64>,

    /// Enable filesystem watching for real-time sync.
    /// When enabled, changes to .qmd files are detected and synced immediately.
    /// Default: true.
    pub watch_enabled: bool,

    /// Debounce duration for filesystem events in milliseconds.
    /// Default: 500ms.
    pub watch_debounce_ms: u64,

    /// Which files surface as watch events. See [`WatchFilter`].
    /// Default: `WatchFilter::SourcesOnly` (hub behaviour: `.qmd` + `.md`).
    /// `quarto-preview` overrides this to `WatchFilter::PreviewBroad`
    /// so config + asset edits trigger re-render.
    pub watch_filter: WatchFilter,

    /// Single-file mode for `q2 preview` (bd-tnm3k): when `Some`,
    /// discovery skips the project walk and indexes only this one
    /// file (relative to `project_root`), and the watcher subscribes
    /// to just that file instead of the project root.
    ///
    /// The absolute target path used by the watcher is reconstructed
    /// inside `run_server_with` as `project_root.join(single_file)`,
    /// so the caller must supply a non-empty relative path that
    /// resolves to an existing `.qmd` file under `project_root`.
    pub single_file: Option<PathBuf>,

    /// Resources-scoped `.html` files to sync into the VFS as text
    /// (project-root-relative paths). (bd-kjrpya2d)
    ///
    /// `q2 preview` populates this with the `.html` files made visible
    /// by `project.resources:` (resolved upstream in `quarto-preview`,
    /// which has `quarto-core`), so embedded example decks land in the
    /// VFS source and the preview iframe post-processor can inline them.
    /// The bare `discover` walk can't find `.html` on its own; this is
    /// how the resolved set reaches [`ProjectFiles::with_resource_files`].
    /// Empty for the standalone `quarto hub` server.
    pub resource_files: Vec<PathBuf>,

    /// Single-file mode (bd-kpuweafo): binary **asset** siblings the deck
    /// references (project-root-relative paths), e.g. `![](./img.png)`.
    ///
    /// Single-file mode does not walk the directory (the `bd-tnm3k` safety
    /// property), so the bare `single_file` discovery never finds these.
    /// `q2 preview` resolves them upstream in `quarto-preview` (which has the
    /// qmd parser) via `config::resolve_single_file_assets` and injects them
    /// here so they reach [`ProjectFiles::with_binary_files`] and flow through
    /// the same automerge → VFS → blob-URL path project mode uses. Empty for
    /// project mode (the dir walk finds binaries) and the `quarto hub` server.
    pub single_file_assets: Vec<PathBuf>,

    /// Single-file mode (bd-9cyza5vy): included `.qmd` files the deck pulls in
    /// via `{{< include >}}` (transitively), project-root-relative.
    ///
    /// Single-file mode does not walk the directory, so the bare `single_file`
    /// discovery never finds these. `q2 preview` resolves the deck's transitive
    /// include closure upstream in `quarto-preview` (which has the qmd parser)
    /// via `config::resolve_single_file_deps` and injects them here so they reach
    /// [`ProjectFiles::with_text_deps`] — synced into the VFS as text (readable
    /// by the WASM include-expansion stage) but kept out of `qmd_files` (invisible
    /// dependencies). Empty for project mode and the `quarto hub` server.
    pub single_file_text_deps: Vec<PathBuf>,

    /// OAuth2 auth configuration. None = auth disabled.
    pub auth_config: Option<AuthConfig>,

    /// Allow auth without TLS (local dev). When true, the `Secure` flag is
    /// omitted from auth cookies so browsers send them over plain HTTP.
    pub allow_insecure_auth: bool,

    /// Register `GET /` as the samod ws upgrade endpoint.
    ///
    /// Default: `true`. The `quarto hub` CLI keeps it true for
    /// sync.automerge.org compatibility (the convention is that
    /// `/` is the upgrade path). `quarto preview` sets it false so
    /// its embedded SPA can own `/` for `index.html`; samod still
    /// works at `/ws`, which hub-client and the q2-preview SPA both
    /// already use as their canonical connect path.
    pub register_root_ws: bool,

    /// Whether automerge document changes may be written back to files on
    /// disk. See [`DiskWritePolicy`].
    ///
    /// Default: `WriteBack` (the hub's collaborative semantics). `q2 preview`
    /// sets `ReadOnly` unless `--allow-edit` is given, so browser-originated
    /// document changes can never modify the user's files.
    pub disk_write_policy: DiskWritePolicy,

    /// User-facing line printed to stdout when Ctrl-C initiates
    /// shutdown (bd-wj9smyxg).
    ///
    /// The hub's own "initiating graceful shutdown" line is
    /// `tracing::info`, hidden at the CLI's default filter — so
    /// without this the process just vanished. The signal-listener
    /// task prints it (after a blank line) *before* forwarding the
    /// shutdown signal: the print is on the shutdown critical path,
    /// so teardown can never exit the process before the line
    /// appears. (A detached listener task races exactly that and
    /// lost in CI.) SIGTERM only logs.
    ///
    /// Default: `None` — nothing printed, library-embedding callers
    /// keep stdout clean.
    pub shutdown_message: Option<String>,

    /// Unix domain socket transport (bd-kosgkxjt): when `Some`, the
    /// hub listens **exclusively** on this filesystem socket and binds
    /// no TCP listener. The CLI resolves a bare `--socket-path` to the
    /// convention path before the server sees the config, so this is
    /// always a concrete path. Unix only; `run_server_with` errors on
    /// other platforms. Cannot be combined with `auth_config` (UDS is
    /// unauthenticated local-trusted).
    ///
    /// Default: `None` — TCP+WS exactly as before.
    pub socket_path: Option<PathBuf>,

    /// Trusted-proxy shape: group granted access to the socket —
    /// parent dir `0750` and socket `0660`, group-owned by this group
    /// (when the hub created the dir). Requires `socket_path`.
    pub socket_group: Option<String>,

    /// Trusted-proxy shape: uids accepted at the accept-time peer-uid
    /// check beyond the hub's own uid (the proxy's uid). Requires
    /// `socket_path`.
    pub socket_allow_uid: Vec<u32>,

    /// Mirror an existing project from another sync server
    /// (bd-yq3awhmw). The hub dials the upstream before loading the
    /// index, loads the upstream project's index instead of creating one,
    /// and requests missing documents from the upstream. See
    /// [`crate::upstream`].
    ///
    /// In project mode the hub also syncs the upstream project with the
    /// local directory (`q2 hub --upstream`): it checks the directory may
    /// attach ([`crate::upstream::check_attach`]), records the upstream in
    /// `hub.json`, and adds files created on disk while it runs.
    ///
    /// Default: `None`.
    pub upstream: Option<UpstreamConfig>,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            port: 3000,
            host: "127.0.0.1".to_string(),
            peers: Vec::new(),
            sync_interval_secs: Some(30),
            watch_enabled: true,
            watch_debounce_ms: 500,
            watch_filter: WatchFilter::default(),
            single_file: None,
            resource_files: Vec::new(),
            single_file_assets: Vec::new(),
            single_file_text_deps: Vec::new(),
            auth_config: None,
            allow_insecure_auth: false,
            register_root_ws: true,
            disk_write_policy: DiskWritePolicy::default(),
            shutdown_message: None,
            socket_path: None,
            socket_group: None,
            socket_allow_uid: Vec::new(),
            upstream: None,
        }
    }
}

/// The hub's samod share policy (bd-jvag5d4w): read-write, but **never
/// announce**. samod's default (`ShareConfig::read_write()`) announces every
/// loaded document ID to every connected peer; the hub instead serves only
/// the documents an authenticated peer actively requests. A named seam so
/// the announce-off guard in the unit tests pins the security-critical
/// value by its fields.
pub(crate) fn hub_share_policy() -> ShareConfig {
    ShareConfig::read_write().with_announce(false)
}

/// Shared context for the hub server.
///
/// This is wrapped in `Arc` and shared across all request handlers.
/// The struct is Clone-friendly: samod::Repo wraps Arc internally,
/// and StorageManager is wrapped in Arc at the SharedContext level.
///
/// Supports two modes:
/// - **Project mode**: Discovers files, syncs with filesystem, watches for changes.
/// - **Standalone mode**: Pure sync server with no local project files.
pub struct HubContext {
    /// Storage manager (holds lockfile, manages directories)
    storage: StorageManager,

    /// Discovered project files (None in standalone mode)
    project_files: Option<ProjectFiles>,

    /// samod Repo - handles document storage, sync, and concurrency internally.
    /// Clone is cheap: Repo wraps Arc<Mutex<Inner>>.
    repo: Repo,

    /// Acceptor handle for inbound WebSocket connections.
    acceptor: AcceptorHandle,

    /// The project index document (maps file paths to document IDs)
    index: IndexDocument,

    /// Sync state for filesystem synchronization (protected by Mutex for interior mutability).
    /// None in standalone mode (no filesystem to sync with).
    sync_state: Option<Mutex<SyncState>>,

    /// OAuth2 auth configuration (immutable after startup). None = auth disabled.
    auth_config: Option<AuthConfig>,

    /// Auth state: JWT decoder + JWKS refresh handle. Initialized once
    /// at server startup when auth is configured. Using OnceLock because
    /// it's set after construction but before the server accepts requests.
    auth_state: OnceLock<AuthState>,

    /// Whether insecure (HTTP) auth is allowed. When true, `Secure` flag
    /// is omitted from auth cookies.
    allow_insecure_auth: bool,

    /// Session-token signing/verification keys, derived from the storage
    /// manager's session secret at startup.
    session_keys: SessionKeys,

    /// Sliding-session lifetime configuration (idle + absolute caps),
    /// resolved from the environment at startup.
    session_lifetimes: SessionLifetimes,

    /// Revocation-event store (`revocations.json`): per-`sub`
    /// `not_before` entries from logout-everywhere plus operator bans.
    revocations: RevocationLedger,

    /// See [`HubConfig::register_root_ws`]. Stashed on the context so
    /// `build_router` can consult it after `HubContext::new` consumes
    /// the originating `HubConfig`.
    register_root_ws: bool,

    /// See [`HubConfig::disk_write_policy`]. Applied to every filesystem
    /// sync this context performs (initial, periodic, watcher-triggered).
    disk_write_policy: DiskWritePolicy,

    /// Add files created on disk while the hub runs to the index, so they
    /// reach the upstream. Set for a project-mode hub with an upstream.
    adopt_new_files: bool,

    /// The listener serves only this machine's own clients (see
    /// [`HubContext::local_clients_only`]).
    local_clients_only: bool,

    /// Which index entries a sync may touch on disk: project files only
    /// when remote collaborators write the index (an upstream project).
    index_paths: IndexPaths,

    /// Index keys already reported as not project files, so the periodic
    /// sync warns about each once.
    unsupported_reported: std::sync::Mutex<std::collections::HashSet<String>>,

    /// The address the TCP listener bound, set once right after the bind.
    /// With `HubConfig::port` 0 this is how a caller learns the port the
    /// system picked. Unset in unix-socket mode and before the bind.
    local_addr: OnceLock<std::net::SocketAddr>,
}

impl HubContext {
    /// Create a new hub context.
    ///
    /// In project mode (when `StorageManager` has a project root):
    /// 1. Discovers project files on the filesystem
    /// 2. Initializes the samod Repo with filesystem storage
    /// 3. Loads or creates the index document
    /// 4. Reconciles discovered files with the index
    /// 5. Performs initial filesystem sync
    ///
    /// In standalone mode (no project root):
    /// 1. Initializes the samod Repo with filesystem storage
    /// 2. Loads or creates the index document
    /// 3. Spawns peer connections
    pub async fn new(mut storage: StorageManager, mut config: HubConfig) -> Result<Self> {
        let project_root = storage.project_root().map(|p| p.to_path_buf());

        // Discover project files (only in project mode). bd-tnm3k:
        // single-file mode skips the WalkDir entirely — the relative
        // path is already known, and walking the parent directory
        // would index sibling files the user didn't ask for.
        let project_files = if let Some(ref project_root) = project_root {
            let files = match config.single_file.as_ref() {
                // bd-ggvq1j68: single-file mode skips the WalkDir, but a deck
                // that references `brand: _brand.yml` needs that sibling in the
                // VFS. Pick up the conventionally-named brand file next to the
                // target without walking the directory (stays narrow).
                Some(rel) => ProjectFiles::single_file(rel.clone())
                    .with_config_siblings(project_root, rel)
                    // bd-kpuweafo: sync the sibling images the deck references
                    // (resolved upstream by quarto-preview) so they reach the
                    // VFS like project mode, without walking the directory.
                    .with_binary_files(config.single_file_assets.clone())
                    // bd-9cyza5vy: sync the deck's transitive `{{< include >}}`
                    // closure as invisible text deps (also resolved upstream)
                    // so includes expand in the WASM pipeline.
                    .with_text_deps(config.single_file_text_deps.clone()),
                // bd-kjrpya2d: the bare walk can't see resources-scoped
                // `.html` (it falls through every category), so the
                // caller-resolved set is injected here to ride the text
                // sync path into the VFS.
                None => ProjectFiles::discover(project_root)
                    .with_resource_files(config.resource_files.clone()),
            };
            info!(
                qmd_count = files.qmd_files.len(),
                config_count = files.config_files.len(),
                binary_count = files.binary_files.len(),
                extension_count = files.extension_files.len(),
                source_count = files.source_files.len(),
                resource_count = files.resource_files.len(),
                text_dep_count = files.text_dep_files.len(),
                "Discovered project files"
            );
            Some(files)
        } else {
            info!("Standalone mode: skipping file discovery");
            None
        };

        // Initialize samod repo with filesystem storage
        let automerge_dir = storage.automerge_dir();
        info!(automerge_dir = %automerge_dir.display(), "Initializing samod repo");

        // With an authenticated upstream, the hub fetches any document a
        // client asks for with the user's token. Unless the hub
        // authenticates its own clients, or listens on a unix socket
        // (which the file system protects), the listener must serve this
        // machine only: bound to loopback, and closed to web pages (the
        // router's guard, `server::local_clients_guard`).
        let local_clients_only = config
            .upstream
            .as_ref()
            .is_some_and(|u| u.token_source.is_some())
            && config.auth_config.is_none()
            && config.socket_path.is_none();
        if local_clients_only && !crate::dialer::is_loopback_host(&config.host) {
            return Err(crate::error::Error::Server(format!(
                "refusing to listen on {} while syncing with an authenticated upstream: \
                 anyone who can reach the listener could use your token. Listen on \
                 127.0.0.1 (the default) or on a unix socket (--socket)",
                config.host
            )));
        }

        let samod_storage = TokioFilesystemStorage::new(&automerge_dir);

        // bd-yq3awhmw: `hub_share_policy()` for every peer, except peers
        // recorded as the upstream (none unless `config.upstream` is set).
        // A standalone mirror has no disk to protect, so
        // `DiskWritePolicy::ReadOnly` (no --allow-edit) instead makes its
        // browser clients read-only: their edits never reach the upstream.
        let share_policy = if config.upstream.is_some()
            && project_root.is_none()
            && config.disk_write_policy == DiskWritePolicy::ReadOnly
        {
            HubSharePolicy::read_only_clients()
        } else {
            HubSharePolicy::default()
        };
        let builder = Repo::build_tokio()
            .with_storage(samod_storage)
            .with_share_policy(share_policy.clone());

        let repo = builder.load().await;

        // Create an acceptor for inbound WebSocket connections
        let acceptor_url: url::Url = format!("ws://{}:{}", config.host, config.port)
            .parse()
            .expect("valid acceptor URL");
        let acceptor = repo
            .make_acceptor(acceptor_url)
            .map_err(|_| crate::error::Error::Server("repo is stopped".to_string()))?;

        info!("samod repo initialized");

        let index = if let Some(upstream) = &config.upstream {
            // bd-yq3awhmw: dial the upstream and record its peer id before
            // the lookup (samod does not revive a completed `find()`), then
            // load its index. Never create one: a missing upstream index is
            // an error, not an empty project.
            crate::upstream::connect_upstream(&repo, upstream, &share_policy).await?;
            let index = crate::upstream::load_upstream_index(&repo, &upstream.index_doc_id).await?;
            // Not the id: it is a bearer token to the upstream.
            info!("Loaded upstream project index");
            crate::upstream::prefetch_files(&repo, &index);
            if let (Some(root), Some(files)) = (&project_root, &project_files) {
                crate::upstream::check_attach(
                    &repo,
                    &index,
                    upstream,
                    storage.upstream(),
                    files,
                    root,
                )
                .await?;
            }
            index
        } else {
            // Load or create the index document
            let existing_index_id = storage.index_document_id();
            let (index, new_index_id) = load_or_create_index(&repo, existing_index_id).await?;

            // If we created a new index, persist the ID
            if let Some(new_id) = new_index_id {
                storage.set_index_document_id(&new_id)?;
                info!(index_doc_id = %new_id, "Created and persisted new index document");
            }
            index
        };

        // An upstream index is written by remote collaborators, so only
        // its project files are read from or written to disk.
        let index_paths = if config.upstream.is_some() {
            IndexPaths::ProjectFiles
        } else {
            IndexPaths::Any
        };
        let unsupported_reported = std::sync::Mutex::default();

        // Reconcile discovered files with the index and perform initial sync
        // (only in project mode)
        let sync_state =
            if let (Some(project_root), Some(project_files)) = (&project_root, &project_files) {
                let reconciled =
                    reconcile_files_with_index(&repo, &index, project_files, project_root).await?;
                if reconciled > 0 {
                    info!(count = reconciled, "Reconciled new files with index");
                }

                // Initialize sync state from hub directory
                let mut sync_state = SyncState::load(storage.hub_dir())?;

                // Perform initial sync on startup
                let sync_result = sync_all_documents(
                    &repo,
                    &index,
                    project_root,
                    &mut sync_state,
                    config.disk_write_policy,
                    index_paths,
                )
                .await;
                report_unsupported(&unsupported_reported, &sync_result);

                info!(
                    synced = sync_result.total_synced(),
                    errors = sync_result.errors.len(),
                    "Initial filesystem sync complete"
                );

                // Recorded only now, so a directory whose attach failed is
                // checked again next time.
                if let Some(upstream) = &config.upstream {
                    storage.set_upstream(crate::storage::StoredUpstream {
                        url: upstream.url.clone(),
                        index_document_id: index.document_id(),
                        record: upstream.record.clone(),
                    })?;
                }

                Some(Mutex::new(sync_state))
            } else {
                info!("Standalone mode: skipping file reconciliation and initial sync");
                None
            };

        // Spawn background tasks to connect to configured peers
        for peer_url in &config.peers {
            info!(url = %peer_url, "Starting peer connection");
            spawn_peer_connection(repo.clone(), peer_url.clone());
        }

        let auth_config = config.auth_config.take();
        let allow_insecure_auth = config.allow_insecure_auth;
        let register_root_ws = config.register_root_ws;
        let disk_write_policy = config.disk_write_policy;
        let adopt_new_files = config.upstream.is_some() && project_root.is_some();

        let session_lifetimes =
            SessionLifetimes::from_env().map_err(crate::error::Error::Server)?;
        // Graceful rotation (C5b): verify under current + previous kid
        // during the overlap window (= one idle timeout); sign always
        // under current. No previous configured (or window lapsed) →
        // single-key ring; that absence is also the emergency-rotation
        // mode (immediate global invalidation).
        let session_keys = match crate::storage::resolve_previous_session_secret(
            storage.config(),
            session_lifetimes.idle_secs,
            crate::session::unix_now(),
        )? {
            Some(previous) => SessionKeys::with_previous(*storage.session_secret(), previous),
            None => SessionKeys::new(*storage.session_secret()),
        };
        let revocations = RevocationLedger::load(
            storage.hub_dir(),
            session_lifetimes.absolute_secs,
            crate::session::unix_now(),
        )?;

        Ok(Self {
            storage,
            project_files,
            repo,
            acceptor,
            index,
            sync_state,
            auth_config,
            auth_state: OnceLock::new(),
            allow_insecure_auth,
            session_keys,
            session_lifetimes,
            revocations,
            register_root_ws,
            disk_write_policy,
            adopt_new_files,
            local_clients_only,
            index_paths,
            unsupported_reported,
            local_addr: OnceLock::new(),
        })
    }

    /// Stop the samod repo, waiting for every pending storage write to finish.
    ///
    /// samod persists document changes on background tasks; dropping the
    /// context abandons them. Call this before dropping (or reopening the
    /// same data dir) when a just-made change must be on disk.
    pub async fn shutdown(&self) {
        self.repo.stop().await;
    }

    /// Returns whether this hub is running in project mode (has a local project).
    pub fn has_project(&self) -> bool {
        self.storage.project_root().is_some()
    }

    /// Get reference to storage manager.
    pub fn storage(&self) -> &StorageManager {
        &self.storage
    }

    /// Returns the server secret bytes for HMAC actor ID derivation.
    pub fn server_secret_bytes(&self) -> &[u8] {
        self.storage.server_secret()
    }

    /// Get discovered project files (None in standalone mode).
    pub fn project_files(&self) -> Option<&ProjectFiles> {
        self.project_files.as_ref()
    }

    /// Get reference to the samod repo.
    pub fn repo(&self) -> &Repo {
        &self.repo
    }

    /// Get reference to the acceptor handle for inbound connections.
    pub fn acceptor(&self) -> &AcceptorHandle {
        &self.acceptor
    }

    /// Get reference to the index document.
    pub fn index(&self) -> &IndexDocument {
        &self.index
    }

    /// Perform a full sync of all documents with the filesystem.
    ///
    /// In standalone mode, this is a no-op (returns a default result with no synced documents).
    /// In project mode, syncs all documents to disk.
    pub async fn sync_all(&self) -> SyncAllResult {
        let Some(ref project_root) = self.storage.project_root().map(|p| p.to_path_buf()) else {
            return SyncAllResult::default();
        };
        let Some(ref sync_state_mutex) = self.sync_state else {
            return SyncAllResult::default();
        };
        let mut sync_state = sync_state_mutex.lock().await;
        if self.adopt_new_files {
            // Files created on disk that the watcher does not report (it
            // reports sources only), such as images and `_quarto.yml`.
            let files = ProjectFiles::discover(project_root);
            match reconcile_files_with_index(&self.repo, &self.index, &files, project_root).await {
                Ok(0) => {}
                Ok(added) => info!(count = added, "Added new files to the index"),
                Err(e) => warn!(error = %e, "Failed to add new files to the index"),
            }
        }
        let result = sync_all_documents(
            &self.repo,
            &self.index,
            project_root,
            &mut sync_state,
            self.disk_write_policy,
            self.index_paths,
        )
        .await;
        report_unsupported(&self.unsupported_reported, &result);
        result
    }

    /// Sync a single file by its path.
    ///
    /// This is called when the filesystem watcher detects a file change.
    /// In standalone mode, this is a no-op (returns Ok(None)).
    ///
    /// # Arguments
    /// * `file_path` - Absolute path to the changed file
    ///
    /// # Returns
    /// * `Ok(Some(SyncResult))` - Sync succeeded
    /// * `Ok(None)` - File is not tracked (not in index), or standalone mode
    /// * `Err(Error)` - Sync failed
    pub async fn sync_file(&self, file_path: &std::path::Path) -> Result<Option<SyncResult>> {
        let Some(project_root) = self.storage.project_root().map(|p| p.to_path_buf()) else {
            return Ok(None);
        };
        let Some(ref sync_state_mutex) = self.sync_state else {
            return Ok(None);
        };
        let mut sync_state = sync_state_mutex.lock().await;
        if self.adopt_new_files
            && let Some(added) = self.adopt_file(file_path, &project_root).await?
        {
            return Ok(Some(added));
        }
        sync_file_by_path(
            &self.repo,
            &self.index,
            file_path,
            &project_root,
            &mut sync_state,
            self.disk_write_policy,
            self.index_paths,
        )
        .await
    }

    /// Add `file_path`, created on disk while the hub runs, to the index
    /// when it is a project file the index lacks. `Ok(None)` when there is
    /// nothing to add.
    async fn adopt_file(
        &self,
        file_path: &Path,
        project_root: &Path,
    ) -> Result<Option<SyncResult>> {
        let Ok(rel) = file_path.strip_prefix(project_root) else {
            return Ok(None);
        };
        if self.index.has_file(&quarto_util::to_forward_slashes(rel)) {
            return Ok(None);
        }
        let Some(class) = crate::discovery::classify(rel) else {
            return Ok(None);
        };
        let binary = matches!(
            class,
            crate::discovery::FileClass::Binary | crate::discovery::FileClass::ExtensionBinary
        );
        let Ok(real_root) = std::fs::canonicalize(project_root) else {
            return Ok(None);
        };
        let Some(new_len) = add_file_to_index(
            &self.repo,
            &self.index,
            rel,
            project_root,
            &real_root,
            binary,
        )
        .await?
        else {
            return Ok(None);
        };
        info!(path = %rel.display(), "Added a new file to the index");
        Ok(Some(SyncResult::FilesystemChanged { new_len }))
    }

    /// Whether the TCP listener serves only this machine's own clients: a
    /// hub with an authenticated upstream that does not authenticate its
    /// clients. The router then refuses requests from web pages and
    /// rebound host names.
    pub fn local_clients_only(&self) -> bool {
        self.local_clients_only
    }

    /// Get the auth configuration, if auth is enabled.
    pub fn auth_config(&self) -> Option<&AuthConfig> {
        self.auth_config.as_ref()
    }

    /// Store the auth state (decoder + refresh task handle).
    /// Called once during server startup in `build_router`.
    pub fn set_auth_state(&self, state: AuthState) -> std::result::Result<(), &'static str> {
        self.auth_state
            .set(state)
            .map_err(|_| "auth_state already initialized")
    }

    /// Whether [`set_auth_state`](Self::set_auth_state) has already
    /// installed an [`AuthState`]. Used by [`crate::server::build_router_with_state`]
    /// to skip the OIDC-discovery initialization path when a caller
    /// (notably integration tests built against a mock OIDC provider
    /// on `http://`) has supplied the decoder out-of-band.
    pub fn auth_state_initialized(&self) -> bool {
        self.auth_state.get().is_some()
    }

    /// Whether auth cookies should omit the `Secure` flag (HTTP dev mode).
    pub fn allow_insecure_auth(&self) -> bool {
        self.allow_insecure_auth
    }

    /// The address the TCP listener is bound to, once it is bound. A
    /// server that fires `on_ready` has bound it (see `run_server_with`).
    pub fn local_addr(&self) -> Option<std::net::SocketAddr> {
        self.local_addr.get().copied()
    }

    /// Record the bound TCP address. Called once by the server after the bind.
    pub(crate) fn set_local_addr(&self, addr: std::net::SocketAddr) {
        let _ = self.local_addr.set(addr);
    }

    /// See [`HubConfig::register_root_ws`].
    pub fn register_root_ws(&self) -> bool {
        self.register_root_ws
    }

    /// Validate a **Google ID token** against JWKS and return its
    /// claims. Returns `Err` when auth is disabled (there are no claims
    /// to return).
    ///
    /// Since the sliding-sessions cutover this is never a request-
    /// credential path by itself: it is reachable only from the Bearer
    /// branch of [`Self::authenticate_credential`] and from the
    /// mint-time validation in `auth_callback`/`auth_session`, whose
    /// input is a fresh Google credential from the request body — never
    /// the cookie (that path is [`Self::authenticate_session`]).
    ///
    /// Mint-time semantics: the revocation ledger is **skipped** here
    /// (see [`RevocationEnforcement::Skip`]) — bans gate mint
    /// explicitly in the handlers, and the `min_auth_time` clamp
    /// handles `not_before` floors so same-second re-login after a
    /// logout-everywhere keeps working.
    pub async fn authenticate_claims(
        &self,
        token: Option<&str>,
    ) -> std::result::Result<OidcClaims, StatusCode> {
        self.authenticate_claims_for_kind(token, "unknown", RevocationEnforcement::Skip)
            .await
    }

    /// Variant of [`authenticate_claims`] that records the
    /// `credential_kind` (`"bearer"` / `"unknown"`) on every audit
    /// event, as required by Phase 2 of the device-flow plan, and lets
    /// the caller pick the revocation-ledger posture (request
    /// credentials enforce; mint-time validation skips).
    pub async fn authenticate_claims_for_kind(
        &self,
        token: Option<&str>,
        credential_kind: &'static str,
        revocation: RevocationEnforcement,
    ) -> std::result::Result<OidcClaims, StatusCode> {
        let auth_config = self.auth_config().ok_or_else(|| {
            tracing::event!(
                target: "quarto_hub::audit",
                tracing::Level::WARN,
                action = "auth_fail",
                outcome = "deny",
                credential_kind = credential_kind,
                detail = "auth_disabled",
            );
            StatusCode::UNAUTHORIZED
        })?;

        let token = token.ok_or_else(|| {
            tracing::event!(
                target: "quarto_hub::audit",
                tracing::Level::INFO,
                action = "auth_fail",
                outcome = "deny",
                credential_kind = credential_kind,
                detail = "missing_credential",
            );
            StatusCode::UNAUTHORIZED
        })?;
        let auth_state = self
            .auth_state
            .get()
            .expect("auth_state is always present when auth is configured");

        // JwtDecoder<T>::decode returns TokenData<T>. The T parameter
        // lives on the trait, so we use a type annotation (not turbofish)
        // to select OidcClaims.
        let token_data: jsonwebtoken::TokenData<OidcClaims> =
            auth_state.decoder.decode(token).await.map_err(|err| {
                // Bearer/JWT failures never reach OidcClaims, so we
                // identify the event by `detail` rather than `sub`.
                let detail = format!("jwt_decode:{err}");
                tracing::event!(
                    target: "quarto_hub::audit",
                    tracing::Level::INFO,
                    action = "auth_fail",
                    outcome = "deny",
                    credential_kind = credential_kind,
                    detail = %detail,
                );
                StatusCode::UNAUTHORIZED
            })?;

        // OIDC §3.1.3.7 azp rule + future-iat rejection — gaps the
        // jsonwebtoken validator does not cover. The audience list
        // matches the one used when building the validator, so any
        // azp ∈ allowed_audiences is by construction one we already
        // accept.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        if let Err(status) =
            auth::validate_azp_and_iat(&token_data.claims, auth_state.audiences().iter(), now, 60)
        {
            tracing::event!(
                target: "quarto_hub::audit",
                tracing::Level::INFO,
                action = "auth_fail",
                outcome = "deny",
                credential_kind = credential_kind,
                sub = %token_data.claims.sub,
                detail = "azp_or_iat_rejected",
            );
            return Err(status);
        }

        if let Err(status) = auth::check_allowlists(&token_data.claims, auth_config) {
            // 401 = unverified email; 403 = good creds, not in allowlist.
            // The plan's audit test expects detail=user_not_allowlisted
            // for the 403 case so a downstream log-aggregator can
            // distinguish identity policy from credential policy.
            let detail = if status == StatusCode::FORBIDDEN {
                "user_not_allowlisted"
            } else {
                "email_not_verified"
            };
            tracing::event!(
                target: "quarto_hub::audit",
                tracing::Level::INFO,
                action = "auth_fail",
                outcome = "deny",
                credential_kind = credential_kind,
                sub = %token_data.claims.sub,
                detail = detail,
            );
            return Err(status);
        }

        // Revocation ledger on the request-credential path (bd-jkih1ql7):
        // bans and logout-everywhere floors must bite Bearer credentials
        // too. Anchored at the token's `iat`; a missing `iat` (the type
        // admits it, OIDC requires it) fails closed against any
        // `not_before` entry. Must run before the `auth_ok` emission —
        // an allow-then-deny pair for one request would corrupt the
        // audit log.
        if revocation == RevocationEnforcement::Enforce {
            let anchor = token_data.claims.iat.unwrap_or(0);
            match self.revocations.check(&token_data.claims.sub, anchor).await {
                RevocationStatus::Banned => {
                    tracing::event!(
                        target: "quarto_hub::audit",
                        tracing::Level::INFO,
                        action = "auth_fail",
                        outcome = "deny",
                        credential_kind = credential_kind,
                        sub = %token_data.claims.sub,
                        detail = "user_banned",
                    );
                    return Err(StatusCode::FORBIDDEN);
                }
                RevocationStatus::Revoked => {
                    // Deliberately not `session_revoked` — it isn't a
                    // session; the dead thing is the Bearer token itself.
                    tracing::event!(
                        target: "quarto_hub::audit",
                        tracing::Level::INFO,
                        action = "auth_fail",
                        outcome = "deny",
                        credential_kind = credential_kind,
                        sub = %token_data.claims.sub,
                        detail = "bearer_revoked",
                    );
                    return Err(StatusCode::UNAUTHORIZED);
                }
                RevocationStatus::Ok => {}
            }
        }

        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::INFO,
            action = "auth_ok",
            outcome = "allow",
            credential_kind = credential_kind,
            sub = %token_data.claims.sub,
        );
        Ok(token_data.claims)
    }

    /// Session key material for minting/verifying hub session cookies.
    pub fn session_keys(&self) -> &SessionKeys {
        &self.session_keys
    }

    /// Sliding-session lifetime configuration.
    pub fn session_lifetimes(&self) -> SessionLifetimes {
        self.session_lifetimes
    }

    /// The revocation-event store (logout-everywhere + bans).
    pub fn revocations(&self) -> &RevocationLedger {
        &self.revocations
    }

    /// Whether verified session claims still pass the per-request
    /// policy checks (allowlist + revocation/ban) — the silent variant
    /// used by the sliding re-issue layer, which must never extend a
    /// session that would fail authentication but has already had its
    /// authoritative auth decision audit-logged by the handler path.
    pub async fn session_policy_ok(&self, claims: &crate::session::SessionClaims) -> bool {
        let Some(auth_config) = self.auth_config() else {
            return false;
        };
        if auth::check_allowlists_for(&claims.email, claims.email_verified, auth_config).is_err() {
            return false;
        }
        self.revocations.check(&claims.sub, claims.auth_time).await == RevocationStatus::Ok
    }

    /// Verify a hub-minted session token (the Cookie credential path).
    ///
    /// Beyond the cryptographic/lifetime checks in
    /// [`crate::session::verify_session`], this re-runs the allowlist
    /// check on the session claims (`email`, `email_verified` stamped at
    /// mint) — allowlist removal bites on the user's next request, not
    /// at absolute expiry. Failures are audit-logged distinguishably
    /// (`session_kid_mismatch` / `session_expired` /
    /// `session_absolute_cap` / `session_tampered`); token contents are
    /// never logged.
    pub async fn authenticate_session(
        &self,
        token: &str,
    ) -> std::result::Result<VerifiedSession, StatusCode> {
        let auth_config = self.auth_config().ok_or_else(|| {
            tracing::event!(
                target: "quarto_hub::audit",
                tracing::Level::WARN,
                action = "auth_fail",
                outcome = "deny",
                credential_kind = "cookie",
                detail = "auth_disabled",
            );
            StatusCode::UNAUTHORIZED
        })?;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);

        let verified =
            crate::session::verify_session(&self.session_keys, self.session_lifetimes, token, now)
                .map_err(|err| {
                    let detail = format!("session_{}", err.audit_class());
                    tracing::event!(
                        target: "quarto_hub::audit",
                        tracing::Level::INFO,
                        action = "auth_fail",
                        outcome = "deny",
                        credential_kind = "cookie",
                        detail = %detail,
                    );
                    StatusCode::UNAUTHORIZED
                })?;

        // Revocation events (§3): bans dominate; a logout-everywhere
        // event kills every token whose auth_time predates it.
        match self
            .revocations
            .check(&verified.claims.sub, verified.claims.auth_time)
            .await
        {
            RevocationStatus::Banned => {
                tracing::event!(
                    target: "quarto_hub::audit",
                    tracing::Level::INFO,
                    action = "auth_fail",
                    outcome = "deny",
                    credential_kind = "cookie",
                    sub = %verified.claims.sub,
                    detail = "user_banned",
                );
                return Err(StatusCode::FORBIDDEN);
            }
            RevocationStatus::Revoked => {
                tracing::event!(
                    target: "quarto_hub::audit",
                    tracing::Level::INFO,
                    action = "auth_fail",
                    outcome = "deny",
                    credential_kind = "cookie",
                    sub = %verified.claims.sub,
                    detail = "session_revoked",
                );
                return Err(StatusCode::UNAUTHORIZED);
            }
            RevocationStatus::Ok => {}
        }

        // Per-request allowlist re-check on the session claims (§5).
        if let Err(status) = auth::check_allowlists_for(
            &verified.claims.email,
            verified.claims.email_verified,
            auth_config,
        ) {
            let detail = if status == StatusCode::FORBIDDEN {
                "user_not_allowlisted"
            } else {
                "email_not_verified"
            };
            tracing::event!(
                target: "quarto_hub::audit",
                tracing::Level::INFO,
                action = "auth_fail",
                outcome = "deny",
                credential_kind = "cookie",
                sub = %verified.claims.sub,
                detail = detail,
            );
            return Err(status);
        }

        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::INFO,
            action = "auth_ok",
            outcome = "allow",
            credential_kind = "cookie",
            sub = %verified.claims.sub,
        );
        Ok(verified)
    }

    /// Central credential dispatch (§5): each credential kind gets its
    /// own pinned verification path — the token itself never selects
    /// how it is verified.
    ///
    /// * `Cookie` → hub-session HS256 verify ([`Self::authenticate_session`]).
    /// * `Bearer` → Google ID token via JWKS, unchanged (the MCP path).
    pub async fn authenticate_credential(
        &self,
        credential: &crate::server::Credential,
    ) -> std::result::Result<AuthenticatedUser, StatusCode> {
        match credential {
            crate::server::Credential::Cookie(token) => self
                .authenticate_session(token)
                .await
                .map(AuthenticatedUser::Session),
            crate::server::Credential::Bearer(token) => self
                .authenticate_claims_for_kind(
                    Some(token),
                    crate::server::CredentialKind::Bearer.label(),
                    RevocationEnforcement::Enforce,
                )
                .await
                .map(AuthenticatedUser::Google),
        }
    }
}

/// Whether [`HubContext::authenticate_claims_for_kind`] enforces the
/// revocation ledger (bans + `not_before` floors) on the validated
/// claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevocationEnforcement {
    /// Request-credential path (the Bearer arm of
    /// [`HubContext::authenticate_credential`]): a banned `sub` is 403,
    /// an `iat` below the user's `not_before` floor is 401.
    Enforce,
    /// Mint-time validation (`auth_callback` / `auth_session`): bans
    /// gate mint explicitly in the handlers, and the `min_auth_time`
    /// clamp handles the floor — a raw `iat` check here would break
    /// same-second re-login after logout-everywhere.
    Skip,
}

/// A successfully validated request credential, tagged with the path
/// that verified it.
#[derive(Debug, Clone)]
pub enum AuthenticatedUser {
    /// Cookie path: hub-minted session token.
    Session(VerifiedSession),
    /// Bearer path: Google ID token verified against JWKS (MCP clients).
    Google(OidcClaims),
}

impl AuthenticatedUser {
    pub fn email(&self) -> &str {
        match self {
            AuthenticatedUser::Session(v) => &v.claims.email,
            AuthenticatedUser::Google(c) => &c.email,
        }
    }

    /// The JWT `sub` claim. (Named `subject` to avoid colliding with
    /// `std::ops::Sub::sub` in method resolution/lints.)
    pub fn subject(&self) -> &str {
        match self {
            AuthenticatedUser::Session(v) => &v.claims.sub,
            AuthenticatedUser::Google(c) => &c.sub,
        }
    }
}

/// Type alias for the shared context used in axum handlers.
pub type SharedContext = Arc<HubContext>;

/// Reconcile discovered files with the index document.
///
/// For each file in `project_files` that is not already in the index:
/// - Read the file content from disk
/// - Create a new automerge document (Text for text files, Binary for binary files)
/// - Add the mapping to the index
///
/// Returns the number of new files added.
async fn reconcile_files_with_index(
    repo: &Repo,
    index: &IndexDocument,
    project_files: &ProjectFiles,
    project_root: &Path,
) -> Result<usize> {
    let mut added = 0;
    let Ok(real_root) = std::fs::canonicalize(project_root) else {
        warn!(root = %project_root.display(), "Project root not canonicalizable, adding no files");
        return Ok(0);
    };
    // Text files (config + qmd), then binary files.
    let files = project_files
        .text_files()
        .map(|p| (p, false))
        .chain(project_files.binary_files.iter().map(|p| (p, true)));
    for (file_path, binary) in files {
        if add_file_to_index(repo, index, file_path, project_root, &real_root, binary)
            .await?
            .is_some()
        {
            added += 1;
        }
    }
    Ok(added)
}

/// Create a document for the project file at `file_path` (relative to
/// `project_root`, whose canonical form is `real_root`) and add it to the
/// index, unless the index already has it. `Ok(Some(len))` is the length
/// of the content added; `Ok(None)` when the file was already there, is
/// not a file inside the project, or could not be read. Only a stopped
/// repo or an index write is an error.
async fn add_file_to_index(
    repo: &Repo,
    index: &IndexDocument,
    file_path: &Path,
    project_root: &Path,
    real_root: &Path,
    binary: bool,
) -> Result<Option<usize>> {
    // Index keys are `/`-separated on every platform (GH #1349).
    let path_str = quarto_util::to_forward_slashes(file_path);
    if index.has_file(&path_str) {
        debug!(path = %path_str, "File already in index");
        return Ok(None);
    }
    let full_path = project_root.join(file_path);
    // The same containment as every later sync of the file
    // (`resolves_inside`): a symlink that leaves the project, the file
    // itself or a directory on the way to it, must never have its target
    // read into a document.
    if !resolves_inside(real_root, &full_path) || !full_path.is_file() {
        debug!(path = %path_str, "Not a file inside the project, skipping");
        return Ok(None);
    }

    let (doc, content_len) = if binary {
        let file_content = match std::fs::read(&full_path) {
            Ok(content) => content,
            Err(e) => {
                warn!(path = %path_str, error = %e, "Failed to read binary file, skipping");
                return Ok(None);
            }
        };
        // Detect MIME type from content and filename
        let mime_type = detect_mime_type(&file_content, full_path.to_str());
        match create_binary_document(&file_content, &mime_type) {
            Ok(doc) => (doc, file_content.len()),
            Err(e) => {
                warn!(path = %path_str, error = ?e, "Failed to create binary document, skipping");
                return Ok(None);
            }
        }
    } else {
        let file_content = match std::fs::read_to_string(&full_path) {
            Ok(content) => content,
            Err(e) => {
                warn!(path = %path_str, error = %e, "Failed to read text file, skipping");
                return Ok(None);
            }
        };
        // A Text object at ROOT.text initialized from the file content
        let mut doc = Automerge::new();
        if let Err(e) = doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            let text_obj = tx.put_object(ROOT, "text", ObjType::Text)?;
            tx.update_text(&text_obj, &file_content)?;
            Ok(())
        }) {
            warn!(path = %path_str, error = ?e, "Failed to initialize text document, skipping");
            return Ok(None);
        }
        (doc, file_content.len())
    };

    let doc_handle = repo
        .create(doc)
        .await
        .map_err(|_| crate::error::Error::IndexDocument("repo is stopped".to_string()))?;
    let doc_id = doc_handle.document_id().to_string();
    index.add_file(&path_str, &doc_id)?;
    debug!(path = %path_str, binary, content_len, "Added new file to index");
    Ok(Some(content_len))
}

/// Warn, once per key, about index entries a sync left alone because they
/// do not name project files.
fn report_unsupported(
    reported: &std::sync::Mutex<std::collections::HashSet<String>>,
    result: &SyncAllResult,
) {
    let mut reported = reported.lock().expect("reported set poisoned");
    for path in &result.unsupported {
        if reported.insert(path.clone()) {
            warn!(
                %path,
                "The upstream project lists a path that is not a project file; \
                 it is not synced with this directory"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// bd-jvag5d4w: the hub's samod share policy is security-critical. samod
    /// 0.16's default (`ShareConfig::read_write()`) announces every document
    /// ID to every connected peer; the hub must serve only what peers
    /// actively request. Pin the value by its **fields**, not by equality
    /// with the upstream constructor expression — comparing against
    /// `ShareConfig::read_write().with_announce(false)` would track an
    /// upstream semantic change instead of catching it.
    #[test]
    fn hub_share_policy_is_read_write_without_announce() {
        use samod::ShareAccess;

        let policy = hub_share_policy();
        assert!(
            matches!(policy.access, ShareAccess::ReadWrite),
            "hub share policy must allow read-write access; got {:?}",
            policy.access
        );
        assert!(
            !policy.announce,
            "hub share policy must not announce document IDs to peers"
        );
    }

    #[tokio::test]
    async fn test_hub_context_standalone_mode() {
        let temp = TempDir::new().unwrap();
        let data_dir = temp.path().join("hub-data");

        let storage = StorageManager::new_standalone(&data_dir).unwrap();
        let config = HubConfig::default();

        let ctx = HubContext::new(storage, config).await.unwrap();

        // Should be in standalone mode
        assert!(!ctx.has_project());
        assert!(ctx.project_files().is_none());

        // Repo and index should still be initialized
        let files = ctx.index().get_all_files();
        assert!(files.is_empty()); // No files discovered in standalone mode

        // sync_all should be a no-op
        let result = ctx.sync_all().await;
        assert_eq!(result.total_synced(), 0);
    }

    /// GH #1349: discovery keyed nested files with the native path, so on Windows the index held
    /// `posts\\_metadata.yml` and a lookup by `posts/_metadata.yml` missed. Keys must be
    /// `/`-separated on every platform. On a POSIX host a backslash in a file name stands in for
    /// the Windows separator: it is the same string `to_string_lossy` gives there.
    #[tokio::test]
    async fn discovery_indexes_nested_files_with_forward_slash_keys() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path().join("project");
        std::fs::create_dir(&project_root).unwrap();
        std::fs::write(project_root.join("index.qmd"), "# Hello").unwrap();
        // The `\` is a file-name character on Unix (a stand-in for the Windows
        // separator) and a real separator on Windows, where `d00` must exist.
        for name in ["d00\\f0000.qmd", "d00\\img.png"] {
            std::fs::create_dir_all(project_root.join(name).parent().unwrap()).unwrap();
        }
        std::fs::write(project_root.join("d00\\f0000.qmd"), "# Nested").unwrap();
        std::fs::write(
            project_root.join("d00\\img.png"),
            [0x89, b'P', b'N', b'G', 0, 1, 2],
        )
        .unwrap();

        let storage = StorageManager::new(&project_root).unwrap();
        let ctx = HubContext::new(storage, HubConfig::default())
            .await
            .unwrap();

        let mut keys: Vec<String> = ctx.index().get_all_files().into_keys().collect();
        keys.sort();
        assert!(
            keys.iter().all(|k| !k.contains('\\')),
            "index keys must use `/`, saw {keys:?}"
        );
        assert!(keys.contains(&"d00/f0000.qmd".to_string()), "{keys:?}");
        assert!(keys.contains(&"d00/img.png".to_string()), "{keys:?}");
    }

    #[tokio::test]
    async fn test_hub_context_project_mode() {
        let temp = TempDir::new().unwrap();

        // Create a qmd file
        std::fs::write(temp.path().join("index.qmd"), "# Hello").unwrap();

        let storage = StorageManager::new(temp.path()).unwrap();
        let config = HubConfig::default();

        let ctx = HubContext::new(storage, config).await.unwrap();

        // Should be in project mode
        assert!(ctx.has_project());
        assert!(ctx.project_files().is_some());

        let pf = ctx.project_files().unwrap();
        assert_eq!(pf.qmd_files.len(), 1);

        // File should be in the index
        let files = ctx.index().get_all_files();
        assert_eq!(files.len(), 1);
    }

    /// A capture ref written just before the context is dropped must survive
    /// a restart on the same data dir. samod persists on background tasks that
    /// `drop` abandons, so `shutdown()` has to wait for them. Without it this
    /// failed intermittently under load (the flaky preview restart test).
    #[tokio::test]
    async fn capture_ref_survives_restart_after_shutdown() {
        let project = TempDir::new().unwrap();
        let data = TempDir::new().unwrap();
        std::fs::write(project.path().join("index.qmd"), "# Hello").unwrap();
        let open = || StorageManager::new_with_data_dir(project.path(), data.path()).unwrap();
        let ctx = HubContext::new(open(), HubConfig::default()).await.unwrap();
        let cap = crate::index::CaptureRef {
            capture_doc_id: "cap-doc".to_string(),
            staleness: Some(false),
            state: None,
            last_error: None,
        };
        ctx.index().set_capture("index.qmd", &cap).unwrap();
        ctx.shutdown().await;
        drop(ctx);
        let ctx = HubContext::new(open(), HubConfig::default()).await.unwrap();
        assert!(ctx.index().has_capture("index.qmd"));
    }

    /// bd-9cyza5vy: in single-file mode, included `.qmd` injected via
    /// `single_file_text_deps` must be synced into the index as invisible text
    /// deps — present in the VFS (so includes expand) but NOT in `qmd_files`.
    #[tokio::test]
    async fn test_single_file_mode_syncs_text_deps_invisibly() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("main.qmd"), "{{< include part.qmd >}}\n").unwrap();
        std::fs::write(temp.path().join("part.qmd"), "## Included\n").unwrap();

        let storage = StorageManager::new(temp.path()).unwrap();
        let config = HubConfig {
            single_file: Some(PathBuf::from("main.qmd")),
            single_file_text_deps: vec![PathBuf::from("part.qmd")],
            ..HubConfig::default()
        };

        let ctx = HubContext::new(storage, config).await.unwrap();

        let pf = ctx.project_files().unwrap();
        // The deck is the only nav qmd; the include is an invisible text dep.
        assert_eq!(pf.qmd_files, vec![PathBuf::from("main.qmd")]);
        assert_eq!(pf.text_dep_files, vec![PathBuf::from("part.qmd")]);

        // Both reach the index (so both are in the VFS for include expansion).
        let files = ctx.index().get_all_files();
        assert!(
            files.iter().any(|(f, _)| f.as_str() == "main.qmd"),
            "deck missing from index: {files:?}"
        );
        assert!(
            files.iter().any(|(f, _)| f.as_str() == "part.qmd"),
            "included text dep missing from index: {files:?}"
        );
    }

    /// Build an automerge text document with the given content.
    fn text_doc(content: &str) -> Automerge {
        let mut doc = Automerge::new();
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            let text_obj = tx.put_object(ROOT, "text", ObjType::Text)?;
            tx.update_text(&text_obj, content)?;
            Ok(())
        })
        .unwrap();
        doc
    }

    /// A poisoned index key with `..` must not let an attacker overwrite a file
    /// outside the project root. Routes through the real `sync_all()` path.
    #[tokio::test]
    async fn sync_all_rejects_parent_traversal_write() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path().join("project");
        std::fs::create_dir(&project_root).unwrap();
        std::fs::write(project_root.join("index.qmd"), "# Hello").unwrap();

        // Victim file *outside* the root (so `.exists()` would pass).
        let victim = temp.path().join("victim.txt");
        std::fs::write(&victim, "original").unwrap();

        let storage = StorageManager::new(&project_root).unwrap();
        let ctx = HubContext::new(storage, HubConfig::default())
            .await
            .unwrap();

        // Poison the index exactly as a malicious wire client would: `add_file`
        // performs no containment by design, so this is a faithful attack model.
        let doc = ctx.repo().create(text_doc("PWNED")).await.unwrap();
        ctx.index()
            .add_file("../victim.txt", &doc.document_id().to_string())
            .unwrap();

        let result = ctx.sync_all().await;

        assert_eq!(result.rejected, 1, "poisoned entry must be rejected");
        assert_eq!(
            std::fs::read_to_string(&victim).unwrap(),
            "original",
            "victim file outside root must be untouched"
        );
        // Legitimate file still syncs.
        assert!(result.total_synced() >= 1);
    }

    /// A symlink *inside* the root pointing outward must not let a poisoned key
    /// with no `..` (passes the lexical check) write through it.
    #[cfg(unix)]
    #[tokio::test]
    async fn sync_all_rejects_symlink_escape_write() {
        let temp = TempDir::new().unwrap();
        let project_root = temp.path().join("project");
        std::fs::create_dir(&project_root).unwrap();
        std::fs::write(project_root.join("index.qmd"), "# Hello").unwrap();

        // Victim dir + file outside the root.
        let outside = temp.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        let victim = outside.join("victim.txt");
        std::fs::write(&victim, "original").unwrap();

        // `project/assets` is a symlink to the outside dir.
        std::os::unix::fs::symlink(&outside, project_root.join("assets")).unwrap();

        let storage = StorageManager::new(&project_root).unwrap();
        let ctx = HubContext::new(storage, HubConfig::default())
            .await
            .unwrap();

        // Key `assets/victim.txt` has no `..` — lexical check passes; only the
        // canonicalize + starts_with check catches the symlink escape.
        let doc = ctx.repo().create(text_doc("PWNED")).await.unwrap();
        ctx.index()
            .add_file("assets/victim.txt", &doc.document_id().to_string())
            .unwrap();

        let result = ctx.sync_all().await;

        assert_eq!(result.rejected, 1, "symlink-escape entry must be rejected");
        assert_eq!(
            std::fs::read_to_string(&victim).unwrap(),
            "original",
            "victim file reachable via symlink must be untouched"
        );
    }
}
