//! Upstream mirroring: a standalone hub that serves an existing project
//! from another sync server (bd-yq3awhmw).
//!
//! `q2 preview --hub-url <ws> --project <id>` runs its embedded hub in
//! standalone mode and dials the remote hub as an *upstream* peer. The
//! browser keeps talking to the local `/ws`; the local hub fetches the
//! project's documents from the upstream on demand and relays changes in
//! both directions.
//!
//! The one non-obvious piece is the share policy. The hub's policy turns
//! `announce` off for every peer (bd-jvag5d4w), and in samod `announce` also
//! gates *requesting* a missing document (`can_request = can_write &&
//! announce`). With that policy the local hub would never ask the upstream
//! for anything, and never push documents the browser created. So
//! [`HubSharePolicy`] keeps `announce` off for every peer except the ones
//! recorded as the upstream. A hub with no upstream records none, so its
//! behaviour is unchanged.
//!
//! Peer ids are self-asserted by the transport, so a client that claims the
//! upstream's peer id gets announcements too. A client that can reach the
//! listener can therefore read the project without knowing a document id.
//! The preview binds loopback by default, and its mirror holds no
//! credential.
//!
//! An upstream may require a bearer token, as Connect's quartohub
//! satellite does: [`UpstreamConfig::token_source`] then dials with a
//! [`BearerDialer`], which asks for a token on every (re)connect. A token
//! is never sent unencrypted to another machine
//! ([`crate::dialer::check_token_transport`]). Document ids are bearer
//! tokens to such an upstream, so this module never logs them.
//!
//! A hub with an authenticated upstream fetches whatever a client asks for
//! with the user's token, so its listener serves this machine's own clients
//! only: it must bind loopback, and it refuses web pages and rebound host
//! names (`HubContext::local_clients_only`). Other users of a shared machine
//! can still connect to a loopback port; a unix socket (`--socket`) keeps
//! them out.
//!
//! The upstream project's index is written by everyone who may sync the
//! project, so its paths are not trusted: only project files are read from
//! or written to the local directory ([`crate::sync::IndexPaths`]).
//!
//! See `claude-notes/plans/2026-11-13-preview-against-remote-hub.md` and
//! `claude-notes/plans/2026-12-07-hub-sync-with-connect.md`.

use std::collections::HashSet;
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures::StreamExt;
use samod::{
    BackoffConfig, DialerEvent, DialerHandle, DocumentId, PeerId, Repo, ShareConfig, SharePolicy,
};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use crate::dialer::{BearerDialer, BearerFuture, TokenSource, TransportError};
use crate::discovery::ProjectFiles;
use crate::error::{Error, Result};
use crate::index::IndexDocument;
use crate::resource::{DocumentType, detect_document_type, read_binary_content};
use crate::storage::StoredUpstream;

/// How long to wait for the first upstream handshake before giving up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// An upstream sync server that a hub mirrors.
#[derive(Clone)]
pub struct UpstreamConfig {
    /// `ws://` or `wss://` URL of the upstream sync endpoint.
    pub url: String,
    /// The upstream project's index document id, bare or `automerge:`-prefixed.
    pub index_doc_id: String,
    /// Where bearer tokens for the upstream come from. `None` dials without
    /// authentication (`q2 preview --hub-url`).
    pub token_source: Option<Arc<dyn TokenSource>>,
    /// How the caller found this upstream. A project-mode hub saves it in
    /// `hub.json` with the URL and index id once it has attached, so that a
    /// later `q2 hub` in the directory can resume it.
    pub record: UpstreamRecord,
}

impl std::fmt::Debug for UpstreamConfig {
    // By hand: the token source is not Debug, and the index id is a bearer
    // token to the upstream, so it is left out too.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpstreamConfig")
            .field("url", &self.url)
            .field("authenticated", &self.token_source.is_some())
            .field("record", &self.record)
            .finish_non_exhaustive()
    }
}

/// How a project-mode hub got its upstream, beyond the URL and index id:
/// what `q2 hub` needs to resume it. Saved in `hub.json`.
///
/// Never holds a token, nor a command that prints one. `hub.json` sits in
/// the project directory, which may come from an archive or a repository,
/// so nothing in it may run a program or choose where a credential goes: a
/// Connect upstream is resolved again from the server on every start, and
/// any other authenticated upstream needs its token source given again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamRecord {
    /// The upstream was dialed with a bearer token, so resuming needs a
    /// token source.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub authenticated: bool,
    /// The Posit Connect server (`--connect`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_server: Option<String>,
    /// The Connect content GUID (`--content`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_content_guid: Option<String>,
}

/// The hub's samod share policy, aware of upstream peers.
///
/// Every peer gets [`crate::context::hub_share_policy`] (read-write,
/// announce off) except peers recorded as the upstream, which get
/// read-write with announce on, so the hub requests missing documents
/// from them and pushes local documents to them.
///
/// A read-only mirror ([`HubSharePolicy::read_only_clients`]) gives the
/// non-upstream peers (the browsers) read-only access instead: they receive
/// every change, and the hub ignores theirs, so nothing they type reaches the
/// upstream. That is `q2 preview --hub-url` without `--allow-edit`.
#[derive(Clone, Default)]
pub struct HubSharePolicy {
    upstream_peers: Arc<RwLock<HashSet<PeerId>>>,
    read_only_clients: bool,
}

impl HubSharePolicy {
    /// A policy whose non-upstream peers may read but not write.
    pub fn read_only_clients() -> Self {
        Self {
            read_only_clients: true,
            ..Self::default()
        }
    }

    /// Record `peer_id` as an upstream peer. Decisions are made per
    /// (document, peer) subscription, which samod restarts per connection,
    /// so a peer must be recorded before documents are requested over it.
    pub fn add_upstream_peer(&self, peer_id: PeerId) {
        self.upstream_peers
            .write()
            .expect("upstream peer set poisoned")
            .insert(peer_id);
    }

    fn decide(&self, peer_id: &PeerId) -> ShareConfig {
        let is_upstream = self
            .upstream_peers
            .read()
            .expect("upstream peer set poisoned")
            .contains(peer_id);
        if is_upstream {
            ShareConfig::read_write()
        } else if self.read_only_clients {
            ShareConfig::read_only().with_announce(false)
        } else {
            crate::context::hub_share_policy()
        }
    }
}

impl SharePolicy for HubSharePolicy {
    fn share(
        &self,
        _doc_id: DocumentId,
        peer_id: PeerId,
    ) -> impl futures::Stream<Item = ShareConfig> + Send + 'static {
        futures::stream::iter([self.decide(&peer_id)])
    }
}

/// Dial the upstream, wait for the first handshake, and record its peer id
/// with `policy` (on this and every later reconnect).
///
/// Must complete before the upstream index is looked up: samod does not
/// revive a `find()` that completed while the upstream was still unknown.
///
/// With a token source, a refused token fails fast when the source gives up
/// ([`TransportError::LoginRequired`]); otherwise it is retried until
/// [`CONNECT_TIMEOUT`], and the error then says the token was refused.
/// Later, a source giving up stops the dialer for good, and the hub logs an
/// error saying what to do; it keeps serving its local clients.
pub async fn connect_upstream(
    repo: &Repo,
    upstream: &UpstreamConfig,
    policy: &HubSharePolicy,
) -> Result<()> {
    let url: samod::Url = upstream
        .url
        .parse()
        .map_err(|e| Error::Server(format!("invalid upstream URL {}: {e}", upstream.url)))?;
    if !matches!(url.scheme(), "ws" | "wss") {
        return Err(Error::Server(format!(
            "upstream URL must be ws:// or wss://, got {}",
            upstream.url
        )));
    }
    let stopped = |_| Error::Server("repo is stopped".to_string());
    match &upstream.token_source {
        Some(source) => {
            crate::dialer::check_token_transport(&url).map_err(Error::Server)?;
            let observed = Arc::new(ObservedTokenSource::new(source.clone()));
            let dialer = Arc::new(BearerDialer::new(url.clone(), observed.clone()));
            let handle = repo
                .dial(BackoffConfig::default(), dialer)
                .map_err(stopped)?;
            await_upstream(handle, url, policy, Some(observed)).await
        }
        None => {
            let handle = repo
                .dial_websocket(url.clone(), BackoffConfig::default())
                .map_err(stopped)?;
            await_upstream(handle, url, policy, None).await
        }
    }
}

/// Watch `handle`'s events for the life of the hub, and wait for its first
/// handshake.
async fn await_upstream<E>(
    handle: DialerHandle<E>,
    url: samod::Url,
    policy: &HubSharePolicy,
    observed: Option<Arc<ObservedTokenSource>>,
) -> Result<()>
where
    E: std::error::Error + Send + Sync + 'static,
{
    // The first handshake's peer id comes from `established()` below; this
    // task records the peer id of every later reconnect (an upstream
    // restart may present a new one). The handle moves into the task, and
    // dropping it would not stop the dialer anyway.
    let established = handle.established();
    let reconnect_policy = policy.clone();
    let log_url = url.clone();
    let task_observed = observed.clone();
    tokio::spawn(async move {
        let mut events = handle.events();
        while let Some(event) = events.next().await {
            match event {
                DialerEvent::Connected { peer_info } => {
                    info!(url = %log_url, peer_id = %peer_info.peer_id, "upstream connected");
                    reconnect_policy.add_upstream_peer(peer_info.peer_id);
                }
                DialerEvent::Disconnected { reason } => {
                    warn!(url = %log_url, %reason, "upstream disconnected; reconnecting");
                }
                DialerEvent::PermanentFailure | DialerEvent::MaxRetriesReached => {
                    let why = task_observed
                        .as_ref()
                        .and_then(|o| o.login_required())
                        .unwrap_or_else(|| "the connection cannot be retried".to_string());
                    error!(
                        url = %log_url,
                        "stopped syncing with the upstream: {why}. Local edits stay on disk \
                         and reach the upstream once q2 hub is restarted"
                    );
                }
                _ => {}
            }
        }
    });

    let peer_info = match tokio::time::timeout(CONNECT_TIMEOUT, established).await {
        Ok(Ok(info)) => info,
        Ok(Err(e)) => {
            return Err(Error::Server(format!(
                "could not connect to upstream {url}: {e}"
            )));
        }
        Err(_) => {
            let refused = observed.as_ref().is_some_and(|o| o.was_refused());
            let why = if refused {
                format!(
                    "the upstream refused the token (HTTP 401) on every attempt for {}s",
                    CONNECT_TIMEOUT.as_secs()
                )
            } else {
                format!("timed out after {}s", CONNECT_TIMEOUT.as_secs())
            };
            return Err(Error::Server(format!(
                "could not connect to upstream {url}: {why}"
            )));
        }
    };
    policy.add_upstream_peer(peer_info.peer_id.clone());
    info!(url = %url, peer_id = %peer_info.peer_id, "upstream handshake complete");
    Ok(())
}

/// Wraps the caller's token source to remember what the dialer cannot
/// report: whether the upstream refused a token, and why the source gave
/// up. samod's dialer events carry no error.
struct ObservedTokenSource {
    inner: Arc<dyn TokenSource>,
    refused: std::sync::atomic::AtomicBool,
    login_required: Arc<RwLock<Option<String>>>,
}

impl ObservedTokenSource {
    fn new(inner: Arc<dyn TokenSource>) -> Self {
        Self {
            inner,
            refused: std::sync::atomic::AtomicBool::new(false),
            login_required: Arc::default(),
        }
    }

    fn was_refused(&self) -> bool {
        self.refused.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn login_required(&self) -> Option<String> {
        self.login_required
            .read()
            .expect("token state poisoned")
            .clone()
    }
}

impl TokenSource for ObservedTokenSource {
    fn fresh_bearer(&self) -> BearerFuture {
        let fetch = self.inner.fresh_bearer();
        let login_required = self.login_required.clone();
        Box::pin(async move {
            let result = fetch.await;
            if let Err(TransportError::LoginRequired(why)) = &result {
                *login_required.write().expect("token state poisoned") = Some(why.clone());
            }
            result
        })
    }

    fn note_unauthorized(&self) {
        self.refused
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.inner.note_unauthorized();
    }
}

/// Fetch the upstream project's index document. Never creates one: a
/// missing index is an error, not an empty project.
pub async fn load_upstream_index(repo: &Repo, index_doc_id: &str) -> Result<IndexDocument> {
    let bare = index_doc_id
        .strip_prefix("automerge:")
        .unwrap_or(index_doc_id);
    IndexDocument::load(repo, bare).await?.ok_or_else(|| {
        Error::IndexDocument(
            "the upstream hub does not have this project index document".to_string(),
        )
    })
}

/// Fetch every file document listed in the index in the background, so
/// the browser's first requests find them already local instead of
/// racing the upstream fetch (the local hub answers "unavailable" while
/// it is still fetching).
pub fn prefetch_files(repo: &Repo, index: &IndexDocument) {
    let files = index.get_all_files();
    info!(count = files.len(), "prefetching upstream file documents");
    for (path, doc_id) in files {
        let bare = doc_id
            .strip_prefix("automerge:")
            .unwrap_or(&doc_id)
            .to_string();
        let Ok(id) = DocumentId::from_str(&bare) else {
            warn!(%path, "index entry has an invalid document id");
            continue;
        };
        let repo = repo.clone();
        tokio::spawn(async move {
            match repo.find(id).await {
                Ok(Some(_)) => {}
                Ok(None) => warn!(%path, "upstream file document unavailable"),
                Err(_) => {}
            }
        });
    }
}

/// How many problem files [`check_attach`] lists before summarizing.
const ATTACH_PROBLEMS_SHOWN: usize = 10;

/// Decide whether the project directory `root` may sync with `upstream`,
/// whose index is `index`, before any file is synced either way.
///
/// - Attached before to this project (`recorded` has its index id):
///   resume, an ordinary two-way sync.
/// - Attached before to another project: refuse.
/// - Never attached: allowed when the directory has no project files (a
///   clone), when the upstream project has none (a push), or when every
///   local project file is in the upstream project with the same content.
///   Otherwise refuse, listing the files. Syncing would replace the
///   project's copies with the local ones, or upload files nobody chose to
///   share, which is the failure this exists to prevent.
///
/// Only project files count ([`ProjectFiles::discover`]: hidden
/// directories such as `.git/`, `_site/` and `node_modules/` are skipped),
/// on both sides: the sync that follows touches nothing else
/// ([`crate::sync::IndexPaths::ProjectFiles`]), so an upstream entry that
/// is not a project file cannot make a local file match or differ.
pub async fn check_attach(
    repo: &Repo,
    index: &IndexDocument,
    upstream: &UpstreamConfig,
    recorded: Option<&StoredUpstream>,
    files: &ProjectFiles,
    root: &Path,
) -> Result<()> {
    let wanted = upstream
        .index_doc_id
        .strip_prefix("automerge:")
        .unwrap_or(&upstream.index_doc_id);
    if let Some(recorded) = recorded {
        if recorded.index_document_id == wanted {
            return Ok(());
        }
        return Err(Error::AttachRefused(format!(
            "{} already syncs with a different upstream project ({}). Use another \
             directory, or remove the `upstream` entry from its .quarto/hub/hub.json \
             to attach it to this one",
            root.display(),
            recorded.url
        )));
    }

    let upstream_files = index.get_all_files();
    let local: Vec<(&std::path::PathBuf, bool)> = files
        .text_files()
        .map(|p| (p, false))
        .chain(files.binary_files.iter().map(|p| (p, true)))
        .collect();
    if upstream_files.is_empty() || local.is_empty() {
        return Ok(());
    }

    let real_root = std::fs::canonicalize(root)
        .map_err(|e| Error::AttachRefused(format!("cannot resolve {}: {e}", root.display())))?;
    let mut problems = Vec::new();
    for (path, binary) in local {
        let key = quarto_util::to_forward_slashes(path);
        // A file that resolves outside the project (a symlink that leaves
        // it) is never synced, so it does not gate attaching. One that
        // resolves inside is synced, symlink or not, and is compared.
        if !crate::sync::resolves_inside(&real_root, &root.join(path)) {
            continue;
        }
        let Some(doc_id) = upstream_files.get(&key) else {
            problems.push(format!("{key}: not in the upstream project"));
            continue;
        };
        match document_matches_file(repo, doc_id, &root.join(path), binary).await {
            Ok(true) => {}
            Ok(false) => problems.push(format!("{key}: differs from the upstream copy")),
            Err(why) => problems.push(format!("{key}: {why}")),
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    problems.sort();
    let mut list = problems
        .iter()
        .take(ATTACH_PROBLEMS_SHOWN)
        .map(|p| format!("\n  {p}"))
        .collect::<String>();
    if problems.len() > ATTACH_PROBLEMS_SHOWN {
        list.push_str(&format!(
            "\n  and {} more",
            problems.len() - ATTACH_PROBLEMS_SHOWN
        ));
    }
    Err(Error::AttachRefused(format!(
        "refusing to sync {} with the upstream project: it has never synced with it, \
         and its files do not match the project's:{list}\n\
         Syncing would replace the project's files with these. Sync into an empty \
         directory instead, or move these files out of the way and try again",
        root.display()
    )))
}

/// Whether the upstream document `doc_id` holds exactly the content of the
/// file at `path`. `Err` says why they could not be compared.
async fn document_matches_file(
    repo: &Repo,
    doc_id: &str,
    path: &Path,
    binary: bool,
) -> std::result::Result<bool, String> {
    let bare = doc_id.strip_prefix("automerge:").unwrap_or(doc_id);
    let id = DocumentId::from_str(bare).map_err(|_| "invalid document id in the index")?;
    let handle = match repo.find(id).await {
        Ok(Some(handle)) => handle,
        Ok(None) => return Err("could not be fetched from the upstream".to_string()),
        Err(_) => return Err("the hub stopped".to_string()),
    };
    let disk = std::fs::read(path).map_err(|e| format!("could not be read: {e}"))?;
    Ok(handle.with_document(|doc| {
        use automerge::ReadDoc;
        match detect_document_type(doc) {
            DocumentType::Text if !binary => doc
                .get(automerge::ROOT, "text")
                .ok()
                .flatten()
                .and_then(|(_, obj)| doc.text(&obj).ok())
                .is_some_and(|text| text.as_bytes() == disk.as_slice()),
            DocumentType::Binary if binary => {
                read_binary_content(doc).is_some_and(|content| content == disk)
            }
            _ => false,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use samod::storage::InMemoryStorage;

    /// The index id is a bearer token to the upstream; errors must not
    /// carry it into logs and bug reports.
    #[tokio::test]
    async fn a_missing_index_error_does_not_name_the_document_id() {
        // A real document id, but one this repo has never seen.
        let elsewhere = Repo::build_tokio()
            .with_storage(InMemoryStorage::new())
            .load()
            .await;
        let id = elsewhere
            .create(automerge::Automerge::new())
            .await
            .unwrap()
            .document_id()
            .to_string();

        let repo = Repo::build_tokio()
            .with_storage(InMemoryStorage::new())
            .load()
            .await;
        let err = match load_upstream_index(&repo, &id).await {
            Ok(_) => panic!("a missing index must be an error"),
            Err(err) => err,
        };
        assert!(!err.to_string().contains(&id), "error names the id: {err}");
    }

    #[tokio::test]
    async fn a_token_is_not_sent_to_an_upstream_in_cleartext() {
        let repo = Repo::build_tokio()
            .with_storage(InMemoryStorage::new())
            .load()
            .await;
        let upstream = UpstreamConfig {
            url: "ws://192.0.2.10/ws".to_string(),
            index_doc_id: "abc".to_string(),
            token_source: Some(Arc::new(crate::dialer::StaticTokenSource::new("tok"))),
            record: UpstreamRecord::default(),
        };
        let started = std::time::Instant::now();
        let err = connect_upstream(&repo, &upstream, &HubSharePolicy::default())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("wss://"), "{err}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "refused before dialing"
        );
    }
}
