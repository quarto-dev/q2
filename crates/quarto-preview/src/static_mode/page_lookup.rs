//! Page lookup for `q2 preview --static` (bd-0eu69rf6; plan
//! `claude-notes/plans/2026-12-15-resolve-preview-page.md`): "which page
//! of this session is the source file `path`?", asked over HTTP at
//! [`PAGE_PATH`] or by `q2 lsp` (`quarto/resolvePreviewPage`).
//!
//! The answer lives in the session's render loop, which knows what the
//! last render wrote and can render more, so the route does not compute
//! it: it sends a [`PageRequest`] down the [`PageLookup`] channel and waits
//! for the [`PageAnswer`]. The loop lives in the `q2` binary
//! (`crates/quarto/src/commands/preview_static.rs`).

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::{mpsc, oneshot};

/// The lookup route, under the server's reserved prefix.
pub const PAGE_PATH: &str = "/__q2-preview/page";

/// How long the route waits for an answer by default. A `wait` lookup
/// can take a render; past this the route answers 504 and the render
/// carries on, so a retry finds the page.
pub const DEFAULT_PAGE_WAIT_LIMIT: Duration = Duration::from_secs(60);

/// What the session knows about a source file's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageStatus {
    /// The last render wrote a page for it; [`PageAnswer::path`] is set.
    Rendered,
    /// It is an input of the session, but no render has written its page
    /// yet, and the request did not ask for one (or the session never
    /// re-renders).
    NoPage,
    /// Rendering it would not produce a page of this session: outside the
    /// project, excluded from it, not a document, or not a file.
    NotAnInput,
    /// The render the request asked for finished without its page.
    RenderFailed,
}

/// The session's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageAnswer {
    pub status: PageStatus,
    /// The page's URL path relative to the server's origin
    /// (`/plans/foo.html`), percent-encoded. Set exactly when `status` is
    /// [`PageStatus::Rendered`].
    pub path: Option<String>,
}

impl PageAnswer {
    pub fn rendered(path: String) -> Self {
        Self {
            status: PageStatus::Rendered,
            path: Some(path),
        }
    }

    pub fn without_page(status: PageStatus) -> Self {
        Self { status, path: None }
    }
}

/// One lookup, sent to the session loop.
#[derive(Debug)]
pub struct PageRequest {
    /// The source file, absolute, as the caller wrote it. The loop
    /// canonicalizes it.
    pub path: PathBuf,
    /// When the session has not rendered the file: render it first and
    /// answer afterwards.
    pub wait: bool,
    /// Where the answer goes. Dropped unanswered when the session stops.
    pub reply: oneshot::Sender<PageAnswer>,
}

/// The route's end of the lookup channel.
#[derive(Debug, Clone)]
pub struct PageLookup {
    pub requests: mpsc::Sender<PageRequest>,
    /// How long the route waits for an answer before answering 504.
    pub wait_limit: Duration,
}

impl PageLookup {
    pub fn new(requests: mpsc::Sender<PageRequest>) -> Self {
        Self {
            requests,
            wait_limit: DEFAULT_PAGE_WAIT_LIMIT,
        }
    }

    /// Ask the session and wait for its answer, at most `wait_limit`.
    pub async fn ask(&self, path: PathBuf, wait: bool) -> Result<PageAnswer, LookupError> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(PageRequest { path, wait, reply })
            .await
            .map_err(|_| LookupError::SessionStopped)?;
        match tokio::time::timeout(self.wait_limit, answer).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(_)) => Err(LookupError::SessionStopped),
            Err(_) => Err(LookupError::Timeout),
        }
    }
}

/// Why a lookup got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupError {
    /// The session stopped (or dropped the request) before answering.
    SessionStopped,
    /// No answer within the wait limit.
    Timeout,
}
