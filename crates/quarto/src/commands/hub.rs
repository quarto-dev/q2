//! Hub command - collaborative editing server
//!
//! This command starts the Quarto Hub server, which provides real-time
//! collaborative editing for Quarto projects using Automerge CRDTs.
//!
//! By default, `quarto hub` watches the current directory (or `--project` path).
//! Use `--no-project` to run as a standalone sync server without a local project.
//!
//! With `--upstream`, the project directory is kept in sync with a project on
//! another hub, such as a Quarto Hub project on Posit Connect; see
//! `claude-notes/plans/2026-12-07-hub-sync-with-connect.md`.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use quarto_hub::connect;
use quarto_hub::dialer::{CommandTokenSource, StaticTokenSource, TokenSource};
use quarto_hub::storage::StoredUpstream;
use quarto_hub::upstream::{UpstreamConfig, UpstreamRecord};
use quarto_hub::{StorageManager, auth, context::HubConfig, default_standalone_data_dir, server};
use tracing::info;

/// The environment variable holding a bearer token for the upstream, the
/// alternative to `--token`.
const TOKEN_ENV: &str = "Q2_HUB_UPSTREAM_TOKEN";

/// Arguments for the hub command.
pub struct HubArgs {
    pub project: Option<PathBuf>,
    pub no_project: bool,
    pub data_dir: Option<PathBuf>,
    pub port: u16,
    pub host: String,
    pub peers: Vec<String>,
    pub upstream: UpstreamArgs,
    pub sync_interval: u64,
    pub no_watch: bool,
    pub watch_debounce: u64,
    pub oidc_client_id: Option<String>,
    pub oidc_issuer: String,
    pub oidc_image_domains: Vec<String>,
    pub behind_tls_proxy: bool,
    pub allow_insecure_auth: bool,
    pub allowed_emails: Option<Vec<String>>,
    pub allowed_domains: Option<Vec<String>>,
    /// Additional OAuth client IDs accepted as JWT audiences alongside
    /// `oidc_client_id` (Plan §Phase 2 — hub-mcp device flow).
    pub additional_audiences: Vec<String>,
    /// Unix domain socket transport (bd-kosgkxjt): `None` = TCP+WS;
    /// `Some(None)` = UDS at the convention path; `Some(Some(p))` = UDS
    /// at `p`. Exclusive — no TCP listener in UDS mode.
    pub socket_path: Option<Option<PathBuf>>,
    pub socket_group: Option<String>,
    pub socket_allow_uid: Vec<u32>,
}

/// The options choosing an upstream project to sync with.
#[derive(Debug, Default, Clone)]
pub struct UpstreamArgs {
    /// `--upstream`: the upstream hub's sync URL.
    pub url: Option<String>,
    /// `--upstream-index`: the project's index id or share URL.
    pub index: Option<String>,
    /// `--connect`: a Posit Connect server.
    pub connect: Option<String>,
    /// `--content`: the Connect content's GUID, or a URL holding it.
    pub content: Option<String>,
    /// `--token-command`, unsplit.
    pub token_command: Option<String>,
    /// `--token`, or `$Q2_HUB_UPSTREAM_TOKEN` when an upstream applies.
    pub token: Option<String>,
}

impl UpstreamArgs {
    /// Whether these options ask for a new upstream, as opposed to resuming
    /// the recorded one.
    fn names_upstream(&self) -> bool {
        self.url.is_some() || self.connect.is_some()
    }
}

/// Decide which upstream, if any, the hub syncs with: the one named on the
/// command line, else the one recorded in `hub.json`. `env_token` is
/// `$Q2_HUB_UPSTREAM_TOKEN`, used when no `--token` or token command is
/// given.
fn resolve_upstream(
    args: &UpstreamArgs,
    recorded: Option<&StoredUpstream>,
    env_token: Option<String>,
) -> Result<Option<UpstreamConfig>> {
    let token_command = args
        .token_command
        .as_deref()
        .map(split_command)
        .transpose()?;

    let (url, index_doc_id, mut record) = if let Some(url) = &args.url {
        let index = args
            .index
            .as_deref()
            .context("--upstream needs --upstream-index")?;
        let index_doc_id = super::preview::parse_project_ref(index).map_err(|_| {
            anyhow::anyhow!(
                "--upstream-index expects a project index document id or a share URL \
                 (…/#/share/<id>?…), got `{index}`"
            )
        })?;
        (url.clone(), index_doc_id, UpstreamRecord::default())
    } else if let Some(recorded) = recorded {
        (
            recorded.url.clone(),
            recorded.index_document_id.clone(),
            recorded.record.clone(),
        )
    } else {
        if args.token.is_some() || args.token_command.is_some() {
            anyhow::bail!(
                "--token and --token-command need --upstream (or a directory that already \
                 syncs with an upstream project)"
            );
        }
        return Ok(None);
    };

    // A token command given now replaces the recorded one.
    if token_command.is_some() {
        record.token_command = token_command;
    }
    let token_source = choose_token_source(args, &record, env_token)?;

    Ok(Some(UpstreamConfig {
        url,
        index_doc_id,
        token_source,
        record,
    }))
}

/// Where the upstream's tokens come from, in order: `--token`, a token
/// command (given or recorded), `$Q2_HUB_UPSTREAM_TOKEN`, then `posit
/// connect token` for a Connect server. None for an unauthenticated
/// upstream.
fn choose_token_source(
    args: &UpstreamArgs,
    record: &UpstreamRecord,
    env_token: Option<String>,
) -> Result<Option<Arc<dyn TokenSource>>> {
    let token = args.token.clone().or_else(|| {
        // The environment token yields to a token command, given or recorded.
        if record.token_command.is_some() {
            None
        } else {
            env_token.filter(|t| !t.trim().is_empty())
        }
    });
    if let Some(token) = token {
        // A fixed token cannot change, so its first refusal is final.
        return Ok(Some(Arc::new(StaticTokenSource::strict(token.trim()))));
    }
    if let Some(command) = &record.token_command {
        return Ok(Some(Arc::new(
            CommandTokenSource::new(command.clone()).map_err(|e| anyhow::anyhow!(e))?,
        )));
    }
    if let Some(server) = &record.connect_server {
        let server = parse_connect_server(server)?;
        return Ok(Some(Arc::new(connect::posit_token_source(&server))));
    }
    Ok(None)
}

/// A `--connect` value as a URL: http(s), no query or fragment.
fn parse_connect_server(server: &str) -> Result<url::Url> {
    let url = url::Url::parse(server.trim())
        .with_context(|| format!("--connect expects a Connect server URL, got `{server}`"))?;
    if !matches!(url.scheme(), "http" | "https") {
        anyhow::bail!("--connect expects an http:// or https:// URL, got `{server}`");
    }
    let mut url = url;
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// The upstream for `--connect <server> --content <guid>`: check the caller
/// may sync the content and look its project up on Connect
/// ([`connect::open_content`]).
async fn resolve_connect(
    args: &UpstreamArgs,
    server: &str,
    env_token: Option<String>,
) -> Result<UpstreamConfig> {
    let server = parse_connect_server(server)?;
    let content = args.content.as_deref().context("--connect needs --content")?;
    let guid = connect::find_guid(content)
        .with_context(|| format!("--content expects a content GUID or a URL holding one, got `{content}`"))?
        .to_string();
    let record = UpstreamRecord {
        token_command: args
            .token_command
            .as_deref()
            .map(split_command)
            .transpose()?,
        connect_server: Some(server.as_str().trim_end_matches('/').to_string()),
        connect_content_guid: Some(guid.clone()),
    };
    let token_source =
        choose_token_source(args, &record, env_token)?.expect("a Connect server has a token source");
    info!(server = %server, content = %guid, "Looking up the Quarto Hub project on Connect");
    let project = connect::open_content(&server, &guid, token_source.as_ref()).await?;
    Ok(UpstreamConfig {
        url: project.sync_url,
        index_doc_id: project.index_doc_id,
        token_source: Some(token_source),
        record,
    })
}

/// Split a `--token-command` value into a program and its arguments, the
/// way a POSIX shell would.
fn split_command(command: &str) -> Result<Vec<String>> {
    match shlex::split(command) {
        Some(words) if !words.is_empty() => Ok(words),
        Some(_) => anyhow::bail!("--token-command is empty"),
        None => anyhow::bail!("--token-command has unbalanced quotes: {command}"),
    }
}

/// Execute the hub command.
///
/// This starts a collaborative editing server for the given project.
/// The server provides:
/// - HTTP/WebSocket API for document synchronization
/// - Automerge-based CRDT document management
/// - Filesystem watching and sync (in project mode)
/// - Peering with remote sync servers
pub fn execute(args: HubArgs) -> Result<()> {
    // Build async runtime and run the server
    // We create a full tokio runtime (not pollster::block_on) because
    // the hub server needs multi-threaded async for websockets, file
    // watching, and peer connections.
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(run_hub(args))
}

async fn run_hub(args: HubArgs) -> Result<()> {
    // Mode roots, needed both for storage and for resolving a bare
    // --socket-path to the convention location.
    let (project_root, standalone_data_dir) = if args.no_project {
        // Standalone mode: pure sync server
        if args.project.is_some() {
            anyhow::bail!("--no-project and --project are mutually exclusive");
        }
        (
            None,
            Some(
                args.data_dir
                    .clone()
                    .unwrap_or_else(default_standalone_data_dir),
            ),
        )
    } else {
        // Project mode (default for `quarto hub`): watch a local project
        if args.data_dir.is_some() {
            anyhow::bail!(
                "--data-dir requires --no-project. \
                 In project mode, data is stored in <project>/.quarto/hub/"
            );
        }
        let root = args
            .project
            .clone()
            .unwrap_or_else(|| std::env::current_dir().expect("Failed to get current directory"));
        // Syncing with an upstream may start from a directory that does
        // not exist yet: the project is cloned into it.
        if args.upstream.names_upstream() && !root.exists() {
            std::fs::create_dir_all(&root)
                .with_context(|| format!("creating project directory {}", root.display()))?;
        }
        (
            Some(
                quarto_system_runtime::canonicalize(&root)
                    .expect("Failed to canonicalize project root"),
            ),
            None,
        )
    };

    // UDS mode (bd-kosgkxjt): resolve and validate before storage
    // touches the disk, so a rejected combination fails fast.
    let socket_path = match &args.socket_path {
        None => None,
        Some(explicit) => {
            quarto_hub::unix_socket::validate_socket_platform().map_err(|e| anyhow::anyhow!(e))?;
            quarto_hub::unix_socket::validate_socket_args(true, args.oidc_client_id.as_deref())
                .map_err(|e| anyhow::anyhow!(e))?;
            let convention_dir = match (&project_root, &standalone_data_dir) {
                (Some(root), None) => root.join(".quarto").join("hub"),
                (None, Some(data_dir)) => data_dir.clone(),
                _ => unreachable!("mode roots are exclusive"),
            };
            let requested = explicit
                .clone()
                .unwrap_or_else(|| convention_dir.join("hub.sock"));
            let effective =
                quarto_hub::unix_socket::apply_sun_path_guard(&requested, &convention_dir)?;
            if effective != requested {
                info!(
                    requested = %requested.display(),
                    effective = %effective.display(),
                    "Socket path exceeds sun_path; using hashed fallback"
                );
            }
            Some(effective)
        }
    };

    // Initialize storage based on mode
    let mut storage = if let Some(project_root) = &project_root {
        info!(project_root = %project_root.display(), "Starting hub (project mode)");
        StorageManager::new(project_root)?
    } else {
        let data_dir = standalone_data_dir.as_ref().unwrap();
        info!(data_dir = %data_dir.display(), "Starting hub (standalone sync mode)");
        StorageManager::new_standalone(data_dir)?
    };

    // The upstream: from the command line, else recorded in hub.json
    // (project mode only; clap rejects the options with --no-project).
    let env_token = std::env::var(TOKEN_ENV).ok();
    let upstream = if project_root.is_none() {
        None
    } else if let Some(server) = &args.upstream.connect {
        Some(resolve_connect(&args.upstream, server, env_token).await?)
    } else {
        resolve_upstream(&args.upstream, storage.upstream(), env_token)?
    };
    if let Some(upstream) = &upstream {
        info!(
            url = %upstream.url,
            authenticated = upstream.token_source.is_some(),
            "Syncing the project with an upstream hub"
        );
    }

    // Determine peers: CLI peers override stored peers
    let peers = if !args.peers.is_empty() {
        // CLI peers provided - use them and persist
        storage.set_peers(args.peers.clone())?;
        info!(peers = ?args.peers, "Using peers from CLI (persisted to hub.json)");
        args.peers
    } else {
        // Use stored peers
        let stored_peers = storage.peers().to_vec();
        if !stored_peers.is_empty() {
            info!(peers = ?stored_peers, "Using peers from hub.json");
        }
        stored_peers
    };

    // Validate TLS configuration when auth is enabled
    auth::validate_tls_config(
        args.oidc_client_id.as_deref(),
        args.behind_tls_proxy,
        args.allow_insecure_auth,
    )
    .map_err(|e| anyhow::anyhow!(e))?;

    // Build auth config if OIDC client ID is provided
    let auth_config = args
        .oidc_client_id
        .map(|client_id| {
            auth::AuthConfig::new(
                client_id,
                args.additional_audiences,
                args.oidc_issuer,
                args.oidc_image_domains,
                args.allowed_emails,
                args.allowed_domains,
                args.allow_insecure_auth,
            )
        })
        .transpose()
        .map_err(|e| anyhow::anyhow!(e))?;

    // Configure and run server
    let sync_interval_secs = if args.sync_interval == 0 {
        None
    } else {
        Some(args.sync_interval)
    };

    let config = HubConfig {
        port: args.port,
        host: args.host,
        peers,
        sync_interval_secs,
        watch_enabled: !args.no_watch,
        watch_debounce_ms: args.watch_debounce,
        watch_filter: Default::default(),
        single_file: None,
        // Standalone `quarto hub` server: resources-scoped `.html` sync
        // is a preview-only concern (bd-kjrpya2d).
        resource_files: Vec::new(),
        // Single-file asset sync is a preview-only concern (bd-kpuweafo).
        single_file_assets: Vec::new(),
        single_file_text_deps: Vec::new(),
        auth_config,
        allow_insecure_auth: args.allow_insecure_auth,
        // `quarto hub` keeps the sync.automerge.org-style `/` ws path
        // for upstream compatibility. `quarto preview` will set this
        // false so its SPA can own `/`.
        register_root_ws: true,
        // The collaborative hub always persists document changes to disk.
        disk_write_policy: quarto_hub::sync::DiskWritePolicy::WriteBack,
        // Long-running server: shutdown acknowledgment stays in the
        // tracing log, nothing user-facing on stdout.
        shutdown_message: None,
        socket_path,
        socket_group: args.socket_group.clone(),
        socket_allow_uid: args.socket_allow_uid.clone(),
        upstream,
    };

    server::run_server(storage, config).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "2xKqHg7Wn3Ub8mRtYp4Lc9VdJfE1";

    fn recorded(record: UpstreamRecord) -> StoredUpstream {
        StoredUpstream {
            url: "wss://old.example.com/ws".to_string(),
            index_document_id: ID.to_string(),
            record,
        }
    }

    #[test]
    fn no_options_and_nothing_recorded_is_no_upstream() {
        let got = resolve_upstream(&UpstreamArgs::default(), None, None).unwrap();
        assert!(got.is_none());
    }

    #[test]
    fn the_environment_token_alone_does_not_ask_for_an_upstream() {
        let got =
            resolve_upstream(&UpstreamArgs::default(), None, Some("tok".to_string())).unwrap();
        assert!(got.is_none());
    }

    #[test]
    fn a_token_option_without_an_upstream_is_an_error() {
        let args = UpstreamArgs {
            token_command: Some("print-token".to_string()),
            ..UpstreamArgs::default()
        };
        assert!(resolve_upstream(&args, None, None).is_err());
    }

    #[test]
    fn upstream_options_name_the_upstream_and_accept_a_share_url() {
        let args = UpstreamArgs {
            url: Some("wss://hub.example.com/ws".to_string()),
            index: Some(format!("https://x.example.com/#/share/{ID}?file=a.qmd")),
            token_command: Some("posit connect token --server 'https://c.example.com'".into()),
            ..UpstreamArgs::default()
        };
        let got = resolve_upstream(&args, None, None).unwrap().unwrap();
        assert_eq!(got.url, "wss://hub.example.com/ws");
        assert_eq!(got.index_doc_id, ID);
        assert!(got.token_source.is_some());
        assert_eq!(
            got.record.token_command,
            Some(
                ["posit", "connect", "token", "--server", "https://c.example.com"]
                    .map(String::from)
                    .to_vec()
            )
        );
    }

    #[test]
    fn a_bad_index_is_an_error_naming_the_option() {
        let args = UpstreamArgs {
            url: Some("wss://hub.example.com/ws".to_string()),
            index: Some("not an id".to_string()),
            ..UpstreamArgs::default()
        };
        let err = resolve_upstream(&args, None, None).unwrap_err();
        assert!(err.to_string().contains("--upstream-index"), "{err}");
    }

    #[test]
    fn the_command_line_upstream_wins_over_the_recorded_one() {
        let args = UpstreamArgs {
            url: Some("wss://new.example.com/ws".to_string()),
            index: Some(ID.to_string()),
            ..UpstreamArgs::default()
        };
        let rec = recorded(UpstreamRecord {
            token_command: Some(vec!["old-command".to_string()]),
            ..UpstreamRecord::default()
        });
        let got = resolve_upstream(&args, Some(&rec), None).unwrap().unwrap();
        assert_eq!(got.url, "wss://new.example.com/ws");
        // The record describes the new options only.
        assert_eq!(got.record, UpstreamRecord::default());
        assert!(got.token_source.is_none());
    }

    #[test]
    fn a_recorded_upstream_resumes_with_its_token_command() {
        let rec = recorded(UpstreamRecord {
            token_command: Some(vec!["print-token".to_string()]),
            ..UpstreamRecord::default()
        });
        let got = resolve_upstream(&UpstreamArgs::default(), Some(&rec), Some("env".into()))
            .unwrap()
            .unwrap();
        assert_eq!(got.url, rec.url);
        assert_eq!(got.index_doc_id, ID);
        assert_eq!(got.record, rec.record);
        assert!(got.token_source.is_some());
    }

    #[test]
    fn a_new_token_command_replaces_the_recorded_one() {
        let rec = recorded(UpstreamRecord {
            token_command: Some(vec!["old".to_string()]),
            ..UpstreamRecord::default()
        });
        let args = UpstreamArgs {
            token_command: Some("new --flag".to_string()),
            ..UpstreamArgs::default()
        };
        let got = resolve_upstream(&args, Some(&rec), None).unwrap().unwrap();
        assert_eq!(
            got.record.token_command,
            Some(vec!["new".to_string(), "--flag".to_string()])
        );
    }

    #[tokio::test]
    async fn the_environment_token_is_used_when_nothing_else_supplies_one() {
        let rec = recorded(UpstreamRecord::default());
        let got = resolve_upstream(&UpstreamArgs::default(), Some(&rec), Some(" env-tok\n".into()))
            .unwrap()
            .unwrap();
        let token = got.token_source.unwrap().fresh_bearer().await.unwrap();
        assert_eq!(token, "env-tok");
        assert_eq!(got.record, UpstreamRecord::default(), "a token is never recorded");
    }

    #[test]
    fn unbalanced_quotes_in_the_token_command_are_an_error() {
        assert!(split_command("posit 'connect").is_err());
        assert!(split_command("   ").is_err());
    }

    #[test]
    fn a_recorded_connect_upstream_resumes_with_posit_tokens() {
        let rec = recorded(UpstreamRecord {
            connect_server: Some("https://c.example.com".to_string()),
            connect_content_guid: Some("0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0".to_string()),
            ..UpstreamRecord::default()
        });
        let got = resolve_upstream(&UpstreamArgs::default(), Some(&rec), None)
            .unwrap()
            .unwrap();
        assert!(got.token_source.is_some());
        assert_eq!(got.record, rec.record);
    }

    #[tokio::test]
    async fn the_environment_token_wins_over_posit_for_connect() {
        let record = UpstreamRecord {
            connect_server: Some("https://c.example.com".to_string()),
            ..UpstreamRecord::default()
        };
        let source =
            choose_token_source(&UpstreamArgs::default(), &record, Some("api-key".into()))
                .unwrap()
                .unwrap();
        assert_eq!(source.fresh_bearer().await.unwrap(), "api-key");
    }

    #[test]
    fn connect_servers_must_be_http() {
        assert!(parse_connect_server("https://c.example.com/").is_ok());
        assert!(parse_connect_server("wss://c.example.com/").is_err());
        assert!(parse_connect_server("c.example.com").is_err());
        assert_eq!(
            parse_connect_server("https://c.example.com/rsc/?x=1#/apps")
                .unwrap()
                .as_str(),
            "https://c.example.com/rsc/"
        );
    }
}
