//! What the static server serves, when the server exists before the
//! render that decides it (bd-static-first-page-rgtdljr8).
//!
//! `q2 preview --static` opens its port and the browser first and
//! renders second, so the wait for the first page overlaps the browser
//! starting up instead of preceding it. Until that render reports, the
//! server knows neither the output directory nor which file the
//! requested page became. A [`SiteGate`] carries that knowledge from the
//! session to the server, and holds requests while it is missing:
//!
//! - **Booting**: nothing to serve yet. Every request waits.
//! - **Settling**: the requested page is up and the rest of the project
//!   is rendering behind it. Files that exist are served; a request for
//!   one that does not waits for that render, because it may be about to
//!   be written (another page, or an image copied at the end).
//! - **Open**: the ordinary static server.
//! - **Closed**: the session is ending. Waiting requests are released,
//!   since graceful shutdown would otherwise wait for them; when the
//!   session ends because its first render could not run, they are
//!   released with the reason, so the browser tab that was opened ahead
//!   of the render says why it has no page.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::watch;

/// What a session's first render decided about the site it serves.
/// Paths other than `root` are relative to it, with forward slashes.
#[derive(Debug, Clone, Default)]
pub struct ServedSite {
    /// The output directory.
    pub root: PathBuf,
    /// The page the session was started on, when it was started on one:
    /// where [`OPEN_PATH`](super::OPEN_PATH) sends the browser. `None`
    /// sends it to `/`.
    pub requested_page: Option<String>,
    /// Where `/` goes when `root` has no `index.html`.
    pub default_file: Option<String>,
}

/// [`ServedSite`] as the server reads it.
#[derive(Debug)]
pub(super) struct Site {
    pub(super) root: Arc<Path>,
    pub(super) requested_page: Option<Arc<str>>,
    pub(super) default_file: Option<Arc<str>>,
}

#[derive(Debug, Clone)]
enum Phase {
    Booting,
    Settling(Arc<Site>),
    Open(Arc<Site>),
    /// With the reason, when the first render could not run.
    Closed(Option<Arc<str>>),
}

/// Why there is no site to serve: the gate closed, with
/// [`SiteGate::fail`]'s reason if that is how.
#[derive(Debug)]
pub(super) struct Closed(pub(super) Option<Arc<str>>);

/// See the module docs. Cheap to clone; all clones share one state.
#[derive(Debug, Clone)]
pub struct SiteGate(Arc<watch::Sender<Phase>>);

impl Default for SiteGate {
    fn default() -> Self {
        Self::new()
    }
}

impl SiteGate {
    /// A gate with nothing to serve yet.
    pub fn new() -> Self {
        Self(Arc::new(watch::channel(Phase::Booting).0))
    }

    /// A gate that is open from the start: the server of a site that is
    /// already rendered.
    pub(super) fn open(root: PathBuf, default_file: Option<String>) -> Self {
        let gate = Self::new();
        gate.serve(
            ServedSite {
                root,
                requested_page: None,
                default_file,
            },
            false,
        );
        gate
    }

    /// The first render reported: serve `site`. With `settling`, more
    /// of the project is still being rendered into it; call
    /// [`Self::settled`] when that ends.
    pub fn serve(&self, site: ServedSite, settling: bool) {
        let site = Arc::new(Site {
            root: Arc::from(site.root),
            requested_page: site.requested_page.map(Into::into),
            default_file: site.default_file.map(Into::into),
        });
        self.0.send_replace(if settling {
            Phase::Settling(site)
        } else {
            Phase::Open(site)
        });
    }

    /// The render behind the first page ended, however it ended. A
    /// no-op unless the gate is settling.
    pub fn settled(&self) {
        self.0.send_if_modified(|phase| match phase {
            Phase::Settling(site) => {
                *phase = Phase::Open(site.clone());
                true
            }
            _ => false,
        });
    }

    /// The session is ending. Irreversible.
    pub fn close(&self) {
        self.0.send_if_modified(|phase| {
            if matches!(phase, Phase::Closed(_)) {
                return false;
            }
            *phase = Phase::Closed(None);
            true
        });
    }

    /// The session is ending because its first render could not run:
    /// `reason` is what a waiting request is answered with. Irreversible.
    pub fn fail(&self, reason: String) {
        self.0.send_replace(Phase::Closed(Some(reason.into())));
    }

    /// The site, once there is one.
    pub(super) async fn site(&self) -> Result<Arc<Site>, Closed> {
        let mut rx = self.0.subscribe();
        // The sender lives in `self`, so `wait_for` cannot fail.
        let Ok(phase) = rx.wait_for(|phase| !matches!(phase, Phase::Booting)).await else {
            return Err(Closed(None));
        };
        match &*phase {
            Phase::Settling(site) | Phase::Open(site) => Ok(site.clone()),
            Phase::Closed(reason) => Err(Closed(reason.clone())),
            Phase::Booting => Err(Closed(None)),
        }
    }

    pub(super) fn is_settling(&self) -> bool {
        matches!(&*self.0.borrow(), Phase::Settling(_))
    }

    /// Resolves once the gate is no longer settling.
    pub(super) async fn wait_settled(&self) {
        let mut rx = self.0.subscribe();
        let _ = rx
            .wait_for(|phase| !matches!(phase, Phase::Settling(_)))
            .await;
    }
}
