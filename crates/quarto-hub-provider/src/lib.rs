//! Connect a native `q2` process to a hub's automerge session as a
//! code-execution provider (bd-sfet3264, Phase 3).
//!
//! The hybrid architecture (D1=C): a Node child owns the OAuth/keyring auth
//! and streams Bearer tokens; this Rust side owns the automerge sync + (later,
//! Phase 4) the engine execution. It joins the hub as a samod **client peer**
//! by dialing the remote `/ws` with a [`BearerDialer`] that injects an
//! `Authorization: Bearer <jwt>` header — re-fetched on every (re)connect from
//! a [`TokenSource`].
//!
//! Phase 3 deliverable is narrow: join an authenticated hub, `find()` the
//! index document, and list the project files. Execution, the capability
//! beacon, and temp-dir materialization land in Phase 4.

mod consent;
mod exec_channel;
mod execute;
mod join;
mod materialize;
mod token_bridge;

pub use consent::{
    AlwaysAccept, AlwaysReject, ConsentDecision, ConsentGate, InteractivePrompt, parse_prompt_line,
    stdin_is_terminal,
};
// The dialers and token sources live in `quarto-hub`, which needs them to
// dial an authenticated upstream (`q2 hub --upstream`).
pub use exec_channel::{BEACON_INTERVAL, BEACON_TIMEOUT, ExecMessage, parse_exec_message};
pub use execute::{CAPTURE_MIME_TYPE, ExecOutcome, Provider};
pub use join::{JoinConfig, dial_hub, join, join_and_list_files, join_with_dialer};
pub use materialize::materialize_project;
pub use quarto_core::record::overlay_free_run;
pub use quarto_hub::dialer::{
    BearerDialer, BearerFuture, CommandTokenSource, HeaderDialer, StaticTokenSource, TokenSource,
    TransportError,
};
pub use token_bridge::NodeBridge;

/// Errors from joining a hub as an execution provider.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// Failed to build or perform the websocket handshake (bad header).
    #[error("websocket handshake error: {0}")]
    Handshake(String),

    /// The websocket URL can never form a valid handshake request (e.g. a
    /// non-ws(s) scheme). The URL is fixed at dialer construction, so
    /// retrying can never succeed — this surfaces as a permanent dial
    /// failure, not a retry (bd-q96fhj3q).
    #[error("invalid websocket url: {0} (the server URL must use ws:// or wss://)")]
    InvalidUrl(String),

    /// A transport-level protocol violation (e.g. a text frame on the sync
    /// socket, or a send/receive error).
    #[error("sync transport error: {0}")]
    Protocol(String),

    /// The auth bridge could not provide a token.
    #[error("token error: {0}")]
    Token(String),

    /// The samod repo was stopped (or could not be reached).
    #[error("repo error: {0}")]
    Repo(String),

    /// The index document could not be found or loaded.
    #[error("index document error: {0}")]
    Index(String),
}

impl From<TransportError> for ProviderError {
    fn from(err: TransportError) -> Self {
        match err {
            TransportError::Handshake(m) => ProviderError::Handshake(m),
            TransportError::InvalidUrl(m) => ProviderError::InvalidUrl(m),
            TransportError::Protocol(m) => ProviderError::Protocol(m),
            TransportError::Token(m) | TransportError::LoginRequired(m) => ProviderError::Token(m),
            err @ TransportError::Unauthorized => ProviderError::Handshake(err.to_string()),
        }
    }
}
