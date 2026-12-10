//! `PositConnectProvider` — publish to Posit Connect.
//!
//! Plan: `claude-notes/plans/2026-12-01-publish-posit-connect.md`.
//!
//! Two modes (`--mode`, or `publish.posit-connect.mode` in
//! `_quarto.yml`):
//!
//! - **`rendered`** (default; Q1 parity): render locally, upload the
//!   output as an `appmode: static` bundle. Works on every Connect.
//! - **`source`**: upload sources + a `quarto-static` manifest and let
//!   Connect render with q2 ([`source`], [`requires`], [`python`]).
//!   Projects only (a `_quarto.yml`); engines `markdown`, `jupyter`
//!   (Python kernels, with a `requirements.txt`) and `knitr` (with an
//!   `renv.lock`, [`renv`]). `--write-manifest` writes the manifest into the
//!   project without publishing (for Connect's git-backed content).
//!
//! Flow (Q1's `rsconnect.ts`, restructured into prepare → commit):
//!
//! - `authorize_token`: resolve a credential ([`accounts`]), get an
//!   access token for a saved OAuth login ([`posit_cli`]), and check it
//!   with `GET user` (viewers cannot publish).
//! - `publish_record`: the `connect` entry for this source in
//!   `_publish.yml`, or `--id`.
//! - `prepare`: re-check an existing target (`GET content/{guid}`),
//!   render, build the bundle in a temp dir. Read-only on the server.
//! - `commit`: create the content if needed (name = slug + 4 hex, retry
//!   on 409), upload the bundle, start the deploy, record the target in
//!   `_publish.yml` (unless `--id` was given, as in Q1), and — unless
//!   `--no-wait` — follow the deploy task, streaming its log.

pub mod accounts;
pub mod bundle;
pub mod client;
pub mod manifest;
pub mod posit_cli;
pub mod python;
pub mod renv;
pub mod requires;
pub mod rsconnect_python;
pub mod source;

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;

use crate::common::errors::unable_to_publish;
use crate::common::publish_yml::{read_publish_deployments, write_publish_deployment};
use crate::host::PublishHost;
use crate::provider::{PreparedPublish, PublishProvider};
use crate::renderer::{PublishRenderFlags, PublishRenderer};
use crate::types::{
    AccountToken, PublishAction, PublishDestination, PublishError, PublishEvent, PublishInput,
    PublishOutcome, PublishRecord, PublishSummary, PublishUx,
};

use crate::diagnostics;
use accounts::{
    Credential, CredentialOrigin, CredentialSources, SavedCredential, SavedSource, Secret,
    normalize_server, resolve_credential,
};
use client::{ConnectAuth, ConnectClient, Content, CreateResult};
use posit_cli::{PositCli, PositTokenError, PositTokenSource};

pub const PROVIDER_NAME: &str = "posit-connect";
pub const PROVIDER_DESCRIPTION: &str = "Posit Connect";
/// Q1's provider name; also the `_publish.yml` key, so records are
/// shared with Q1.
pub const Q1_NAME: &str = "connect";

pub const SERVER_ENV: &str = "CONNECT_SERVER";
pub const API_KEY_ENV: &str = "CONNECT_API_KEY";

/// How content is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectMode {
    /// Upload rendered output (`appmode: static`).
    #[default]
    Rendered,
    /// Upload sources for Connect to render (P2).
    Source,
}

/// `provider_options` for Posit Connect (CLI flags over
/// `publish.posit-connect` in `_quarto.yml`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ConnectOptions {
    #[serde(default)]
    pub mode: ConnectMode,
    pub server: Option<String>,
    pub api_key: Option<String>,
    /// Content GUID to publish to (skips `_publish.yml`, and is not
    /// recorded there — Q1 parity).
    pub id: Option<String>,
    /// Content title (new content; also updates existing content).
    pub title: Option<String>,
    /// Write `manifest.json` into the project instead of publishing
    /// (source mode). Handled by the CLI via [`write_source_manifest`].
    #[serde(default)]
    pub write_manifest: bool,
}

/// Where the provider reads credentials from. Injected so tests never
/// touch the real environment or the user's saved accounts.
#[derive(Debug, Clone, Default)]
pub struct CredentialEnvironment {
    pub server: Option<String>,
    pub api_key: Option<String>,
    /// Path of Q1's `accounts.json`; `None` = no saved accounts.
    pub accounts_file: Option<PathBuf>,
    /// Path of the posit CLI's (rsconnect-python's) `servers.json`;
    /// `None` = don't read it (also what `QUARTO_NO_POSIT_CLI` gives).
    pub rsconnect_servers_file: Option<PathBuf>,
    /// Access tokens for the OAuth logins in that file (`posit connect
    /// token`); `None` = such logins can't be used (also what
    /// `QUARTO_NO_POSIT_CLI` gives).
    pub posit_tokens: Option<Arc<dyn PositTokenSource>>,
}

impl CredentialEnvironment {
    /// The process environment, the Quarto data dir, and the posit
    /// CLI's config dir and command.
    pub fn from_process() -> Self {
        let servers_file = rsconnect_python::servers_file_from_process();
        // Both come from the posit CLI, and QUARTO_NO_POSIT_CLI turns
        // off both; `servers_file` is `None` exactly then (or with no
        // home directory, when there is nothing to run `posit` for).
        let posit_tokens = servers_file
            .as_ref()
            .map(|_| Arc::new(PositCli::default()) as Arc<dyn PositTokenSource>);
        Self {
            server: std::env::var(SERVER_ENV).ok(),
            api_key: std::env::var(API_KEY_ENV).ok(),
            accounts_file: quarto_util::data_dir::quarto_data_dir()
                .ok()
                .map(|d| accounts::accounts_path(&d)),
            rsconnect_servers_file: servers_file,
            posit_tokens,
        }
    }

    /// The access token for the posit CLI login `nickname` (on
    /// `server`, for messages); with `refresh`, a new one.
    fn posit_token(
        &self,
        nickname: &str,
        server: &str,
        refresh: bool,
    ) -> Result<String, PublishError> {
        let unauthorized = |message: String| PublishError::Unauthorized {
            provider: PROVIDER_NAME,
            source: anyhow::anyhow!(message),
        };
        let bare = server.trim_end_matches('/');
        let Some(tokens) = &self.posit_tokens else {
            return Err(unauthorized(format!(
                "{nickname} (posit CLI) on {server} is an OAuth login, and q2 is not using the \
                 posit CLI ({}); pass --api-key or set CONNECT_SERVER and CONNECT_API_KEY",
                rsconnect_python::DISABLE_ENV
            )));
        };
        tokens.token(nickname, refresh).map_err(|e| match e {
            PositTokenError::LoginRequired(said) => unauthorized(format!(
                "you are not signed in to {bare} (posit CLI login `{nickname}`): run \
                 `posit connect login --server {bare}`{}",
                if said.is_empty() {
                    String::new()
                } else {
                    format!(" ({said})")
                }
            )),
            PositTokenError::NotInstalled => unauthorized(format!(
                "{nickname} (posit CLI) on {server} is an OAuth login, which needs the `posit` \
                 command to get an access token, and it is not on PATH. Install the posit CLI \
                 (https://github.com/posit-dev/posit-cli), or pass --api-key"
            )),
            PositTokenError::Failed(said) => unauthorized(format!(
                "could not get an access token for {nickname} (posit CLI) on {server} from \
                 `posit connect token`: {said}"
            )),
        })
    }
}

pub struct PositConnectProvider {
    /// `None` reads the process environment when credentials are
    /// needed — not at construction, so registering the provider (every
    /// `q2 publish`, any provider) has no side effects.
    env: Option<CredentialEnvironment>,
}

impl PositConnectProvider {
    pub fn new() -> Self {
        Self { env: None }
    }

    pub fn with_environment(env: CredentialEnvironment) -> Self {
        Self { env: Some(env) }
    }

    fn credential_environment(&self) -> CredentialEnvironment {
        self.env
            .clone()
            .unwrap_or_else(CredentialEnvironment::from_process)
    }
}

impl Default for PositConnectProvider {
    fn default() -> Self {
        Self::new()
    }
}

/// State carried from `prepare` to `commit`.
struct ConnectState {
    server: String,
    /// The `Authorization` header value.
    authorization: String,
    /// Existing content being updated; `None` creates new content.
    existing: Option<Content>,
    title: String,
    /// Explicit title to apply to existing content.
    retitle: Option<String>,
    slug: String,
    record_source: PathBuf,
    /// False under `--id` (Q1 does not record explicit-id publishes).
    write_record: bool,
    wait: bool,
    bundle_path: PathBuf,
    file_count: usize,
    bytes: u64,
    /// Owns the bundle's temp dir; removed on drop (incl. dry runs).
    _bundle_dir: tempfile::TempDir,
}

fn options(input: &PublishInput) -> Result<ConnectOptions, PublishError> {
    input.provider_options_as::<ConnectOptions>(PROVIDER_NAME)
}

#[async_trait]
impl PublishProvider for PositConnectProvider {
    fn name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn description(&self) -> &'static str {
        PROVIDER_DESCRIPTION
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[Q1_NAME]
    }

    fn record_key(&self) -> &'static str {
        Q1_NAME
    }

    fn requires_server(&self) -> bool {
        true
    }

    /// Mode-dependent, so checked in `prepare`: rendered mode needs a
    /// render; source mode never renders locally.
    fn requires_render(&self) -> bool {
        false
    }

    async fn publish_record(
        &self,
        input: &PublishInput,
        _host: &dyn PublishHost,
    ) -> Result<Option<PublishRecord>, PublishError> {
        let opts = options(input)?;
        if let Some(id) = opts.id {
            return Ok(Some(PublishRecord {
                id,
                url: None,
                code: None,
            }));
        }
        let deployments = read_publish_deployments(&input.source)?;
        let records = deployments
            .records
            .get(Q1_NAME)
            .cloned()
            .unwrap_or_default();
        // With an explicit server, prefer that server's record.
        let server = opts.server.as_deref().map(normalize_server);
        let chosen = match &server {
            Some(s) => records
                .iter()
                .find(|r| r.url.as_deref().is_some_and(|u| u.starts_with(s.as_str())))
                .cloned(),
            None => records.first().cloned(),
        };
        Ok(chosen)
    }

    async fn authorize_token(
        &self,
        input: &PublishInput,
        host: &dyn PublishHost,
    ) -> Result<Option<AccountToken>, PublishError> {
        let opts = options(input)?;
        let target = self.publish_record(input, host).await?;
        let env = self.credential_environment();
        let mut saved: Vec<SavedCredential> = match &env.accounts_file {
            Some(path) => accounts::read_accounts(path)
                .map_err(|m| unable_to_publish(PROVIDER_NAME, m))?
                .into_iter()
                .map(SavedCredential::from)
                .collect(),
            None => Vec::new(),
        };
        // The posit CLI's file belongs to another tool: if it is broken,
        // warn and go on without it (Q-29-2).
        if let Some(path) = &env.rsconnect_servers_file {
            match rsconnect_python::read_servers(path) {
                Ok(found) => {
                    saved.extend(found.into_iter().map(SavedCredential::from));
                }
                Err(reason) => {
                    host.emit(PublishEvent::diagnostic(diagnostics::posit_cli_unreadable(
                        path, &reason,
                    )))
                    .await;
                }
            }
        }
        let credential = resolve_credential(&CredentialSources {
            cli_server: opts.server.clone(),
            cli_api_key: opts.api_key.clone(),
            env_server: env.server.clone(),
            env_api_key: env.api_key.clone(),
            saved,
            target_url: target.and_then(|r| r.url),
        })
        .map_err(|m| PublishError::Unauthorized {
            provider: PROVIDER_NAME,
            source: anyhow::anyhow!(m),
        })?;

        let (auth, user) = check_credential(host, &env, &credential).await?;
        if user.user_role.as_deref() == Some("viewer") {
            return Err(PublishError::Unauthorized {
                provider: PROVIDER_NAME,
                source: anyhow::anyhow!(
                    "{} is a viewer on {}; publishing needs a publisher or administrator account",
                    user.username,
                    credential.server
                ),
            });
        }
        // Say so when the credential came from the posit CLI (Q-29-1),
        // once the server has accepted it.
        if let CredentialOrigin::Saved(SavedSource::PositCli {
            nickname,
            insecure,
            has_ca_cert,
            ..
        }) = &credential.origin
        {
            host.emit(PublishEvent::diagnostic(diagnostics::posit_cli_credential(
                nickname,
                &credential.server,
                matches!(credential.secret, Secret::PositLogin { .. }),
            )))
            .await;
            let ignored: Vec<&str> = [(*insecure, "insecure"), (*has_ca_cert, "ca_cert")]
                .into_iter()
                .filter_map(|(set, name)| set.then_some(name))
                .collect();
            if !ignored.is_empty() {
                host.emit(PublishEvent::diagnostic(
                    diagnostics::posit_cli_tls_ignored(nickname, &ignored),
                ))
                .await;
            }
        }
        let name = match &credential.origin {
            CredentialOrigin::Environment => API_KEY_ENV.to_string(),
            CredentialOrigin::CommandLine | CredentialOrigin::Saved { .. } => user.username,
        };
        // For this provider the token is the whole `Authorization`
        // header value, so `prepare` keeps the scheme (`Key`/`Bearer`).
        Ok(Some(AccountToken::Authorized {
            name,
            server: Some(credential.server),
            token: auth.header_value(),
        }))
    }

    async fn prepare(
        &self,
        account: &AccountToken,
        input: &PublishInput,
        renderer: &dyn PublishRenderer,
        ux: &PublishUx,
        host: &dyn PublishHost,
        target: Option<&PublishRecord>,
    ) -> Result<PreparedPublish, PublishError> {
        let opts = options(input)?;
        let AccountToken::Authorized {
            server: Some(server),
            token,
            ..
        } = account
        else {
            return Err(PublishError::Unauthorized {
                provider: PROVIDER_NAME,
                source: anyhow::anyhow!("no Posit Connect credentials"),
            });
        };
        let client = ConnectClient::new(host, server, token);

        // Re-check the target before rendering: a stale record should
        // fail fast, not after a long render.
        let existing = match target {
            Some(record) => match client.get_content(&record.id).await? {
                Some(content) => Some(content),
                None => {
                    return Err(PublishError::NotFound {
                        provider: PROVIDER_NAME,
                        source: anyhow::anyhow!(
                            "content {} was not found on {server}. If it was deleted, remove its \
                             `connect` entry from _publish.yml to publish as new content{}",
                            record.id,
                            if opts.id.is_some() {
                                " (or drop --id)"
                            } else {
                                ""
                            }
                        ),
                    });
                }
            },
            None => None,
        };

        let (files, manifest, overrides) = match opts.mode {
            ConnectMode::Rendered => {
                if !ux.render {
                    return Err(unable_to_publish(
                        PROVIDER_NAME,
                        "--mode rendered publishes a fresh render; --no-render is only \
                         meaningful with --mode source (which never renders locally)",
                    ));
                }
                let (files, manifest) = rendered_bundle_parts(input, renderer, host).await?;
                (files, manifest, bundle::Overrides::new())
            }
            ConnectMode::Source => {
                let (plan, files, manifest) = source_bundle_parts(renderer).await?;
                let overrides = plan.overrides.clone();
                host.emit(PublishEvent::Note {
                    message: format!(
                        "Source bundle: {} files; Connect renders {} with Quarto {} ({})",
                        plan.files.len(),
                        plan.primary,
                        plan.quarto_version,
                        plan.requires
                    ),
                })
                .await;
                (files, manifest, overrides)
            }
        };

        let bundle_dir = tempfile::Builder::new()
            .prefix("quarto-connect-bundle-")
            .tempdir()
            .map_err(|e| PublishError::Other(anyhow::anyhow!("creating bundle dir: {e}")))?;
        let bundle_path = bundle_dir.path().join("bundle.tar.gz");
        let summary =
            bundle::write_bundle_with(&files.base_dir, &manifest, &overrides, &bundle_path)
                .map_err(|e| PublishError::Other(anyhow::anyhow!("writing bundle: {e}")))?;

        let title = opts.title.clone().unwrap_or_else(|| input.title.clone());
        let retitle = opts.title.clone().filter(|t| {
            existing
                .as_ref()
                .is_some_and(|c| c.title.as_deref() != Some(t.as_str()))
        });

        let mut plan = Vec::new();
        match &existing {
            Some(c) => plan.push(PublishAction::Note {
                message: format!("Update content {} on {server}", c.guid),
            }),
            None => plan.push(PublishAction::Note {
                message: format!("Create new content \"{title}\" on {server}"),
            }),
        }
        if let Some(t) = &retitle {
            plan.push(PublishAction::Note {
                message: format!("Set title to \"{t}\""),
            });
        }
        plan.push(PublishAction::UploadFiles {
            count: summary.file_count,
            bytes: summary.bytes,
        });
        plan.push(PublishAction::Note {
            message: format!(
                "Deploy the bundle ({} bytes compressed){}",
                summary.bundle_bytes,
                if ux.wait {
                    " and wait for it to finish"
                } else {
                    ""
                }
            ),
        });

        let destination_url = existing.as_ref().and_then(|c| c.content_url.clone());
        let state = ConnectState {
            server: server.clone(),
            authorization: token.clone(),
            existing,
            title,
            retitle,
            slug: input.slug.clone(),
            record_source: input.source.clone(),
            write_record: opts.id.is_none(),
            wait: ux.wait,
            bundle_path,
            file_count: summary.file_count,
            bytes: summary.bytes,
            _bundle_dir: bundle_dir,
        };

        Ok(PreparedPublish {
            provider: PROVIDER_NAME,
            staging_dir: state
                .bundle_path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_default(),
            files,
            destination: PublishDestination {
                provider: PROVIDER_NAME.to_string(),
                description: format!("{PROVIDER_DESCRIPTION} at {server}"),
                url: destination_url,
            },
            plan,
            provider_state: Box::new(state),
        })
    }

    async fn commit(
        &self,
        prepared: PreparedPublish,
        host: &dyn PublishHost,
    ) -> Result<PublishOutcome, PublishError> {
        let state = prepared
            .provider_state
            .downcast::<ConnectState>()
            .map_err(|_| {
                PublishError::Other(anyhow::anyhow!("posit-connect: wrong prepared state"))
            })?;
        let client = ConnectClient::new(host, &state.server, &state.authorization);

        let content = match &state.existing {
            Some(c) => c.clone(),
            None => create_content(&client, &state.slug, &state.title).await?,
        };
        if let Some(title) = &state.retitle {
            client.set_title(&content.guid, title).await?;
        }

        let bundle = client
            .upload_bundle(&content.guid, &state.bundle_path)
            .await?;
        let deploy = client.deploy(&content.guid, &bundle.id).await?;

        let record = PublishRecord {
            id: content.guid.clone(),
            url: content.content_url.clone(),
            code: None,
        };
        // Record before waiting: the content exists now, so a failed or
        // interrupted deploy should still re-publish to it next time.
        if state.write_record {
            write_publish_deployment(&state.record_source, Q1_NAME, &record)?;
        }

        let verified = if state.wait {
            follow_task(&client, host, &deploy.task_id).await?;
            true
        } else {
            host.emit(PublishEvent::Note {
                message: format!(
                    "Deploy started (task {}); not waiting for it to finish.",
                    deploy.task_id
                ),
            })
            .await;
            false
        };

        Ok(PublishOutcome {
            provider: PROVIDER_NAME.to_string(),
            record: Some(record),
            url: content
                .content_url
                .as_deref()
                .and_then(|u| url::Url::parse(u).ok()),
            admin_url: content
                .dashboard_url
                .as_deref()
                .and_then(|u| url::Url::parse(u).ok()),
            summary: PublishSummary {
                commit: None,
                deploy_id: Some(bundle.id),
                file_count: state.file_count,
                bytes: state.bytes,
            },
            verified,
            dry_run: false,
        })
    }
}

/// Render locally; the files are the output, the manifest `static`.
async fn rendered_bundle_parts(
    input: &PublishInput,
    renderer: &dyn PublishRenderer,
    host: &dyn PublishHost,
) -> Result<(crate::types::PublishFiles, manifest::Manifest), PublishError> {
    host.emit(PublishEvent::RenderStart).await;
    let files = renderer
        .render(&PublishRenderFlags {
            site_url: input.site_url.clone(),
        })
        .await?;
    host.emit(PublishEvent::RenderComplete).await;
    if files.files.is_empty() {
        return Err(unable_to_publish(
            PROVIDER_NAME,
            "the render produced no files to publish",
        ));
    }
    let checksums = bundle::checksum_files(&files.base_dir, &files.files)
        .map_err(|e| unable_to_publish(PROVIDER_NAME, format!("reading rendered output: {e}")))?;
    let manifest = manifest::static_manifest(&files.root_file, input.kind, checksums);
    Ok((files, manifest))
}

/// Inventory the sources (no render); the files are the project, the
/// manifest `quarto-static`.
async fn source_bundle_parts(
    renderer: &dyn PublishRenderer,
) -> Result<
    (
        source::SourcePlan,
        crate::types::PublishFiles,
        manifest::Manifest,
    ),
    PublishError,
> {
    let inventory = renderer.inventory().await?;
    let plan =
        source::plan_source_bundle(&inventory).map_err(|m| unable_to_publish(PROVIDER_NAME, m))?;
    let checksums =
        bundle::checksum_files_with(&inventory.project_dir, &plan.files, &plan.overrides)
            .map_err(|e| unable_to_publish(PROVIDER_NAME, format!("reading sources: {e}")))?;
    let manifest = manifest::source_manifest(&plan, checksums);
    let files = crate::types::PublishFiles {
        base_dir: inventory.project_dir.clone(),
        root_file: plan.primary.clone(),
        files: plan.files.clone(),
    };
    Ok((plan, files, manifest))
}

/// `--write-manifest`: write the source manifest to
/// Check `credential` with `GET user`. For a posit CLI login, get its
/// access token first, and once more with `--refresh` if the server
/// refuses it (`posit connect token` prints the stored token without
/// checking it, so it may have expired).
async fn check_credential(
    host: &dyn PublishHost,
    env: &CredentialEnvironment,
    credential: &Credential,
) -> Result<(ConnectAuth, client::User), PublishError> {
    let server = &credential.server;
    let whoami = |auth: &ConnectAuth| {
        let authorization = auth.header_value();
        async move {
            ConnectClient::new(host, server, &authorization)
                .whoami()
                .await
        }
    };
    match &credential.secret {
        Secret::ApiKey(key) => {
            let auth = ConnectAuth::ApiKey(key.clone());
            let user = whoami(&auth).await?;
            Ok((auth, user))
        }
        Secret::PositLogin { nickname } => {
            let auth = ConnectAuth::Bearer(env.posit_token(nickname, server, false)?);
            match whoami(&auth).await {
                Err(PublishError::Unauthorized { .. }) => {
                    let auth = ConnectAuth::Bearer(env.posit_token(nickname, server, true)?);
                    let user = whoami(&auth).await?;
                    Ok((auth, user))
                }
                result => Ok((auth, result?)),
            }
        }
    }
}

/// `<project>/manifest.json` (rsconnect's `writeManifest()`), without
/// credentials or network. Committed, it lets Connect publish the
/// project from git. Returns the path written and the plan.
pub async fn write_source_manifest(
    renderer: &dyn PublishRenderer,
) -> Result<(PathBuf, source::SourcePlan), PublishError> {
    let (plan, files, manifest) = source_bundle_parts(renderer).await?;
    let path = files.base_dir.join("manifest.json");
    let mut json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| PublishError::Other(anyhow::anyhow!("serializing manifest: {e}")))?;
    json.push('\n');
    std::fs::write(&path, json).map_err(|e| {
        unable_to_publish(
            PROVIDER_NAME,
            format!("could not write {}: {e}", path.display()),
        )
    })?;
    Ok((path, plan))
}

/// Create content named `<slug>-<4 hex>`, retrying on a name collision
/// (Q1: `createContent` loop).
async fn create_content(
    client: &ConnectClient<'_>,
    slug: &str,
    title: &str,
) -> Result<Content, PublishError> {
    const ATTEMPTS: usize = 5;
    for _ in 0..ATTEMPTS {
        let name = content_name(slug, &uuid::Uuid::new_v4().simple().to_string()[..4]);
        match client.create_content(&name, title).await? {
            CreateResult::Created(c) => return Ok(c),
            CreateResult::NameTaken => continue,
        }
    }
    Err(unable_to_publish(
        PROVIDER_NAME,
        format!("could not find a free content name for \"{slug}\" after {ATTEMPTS} attempts"),
    ))
}

/// A Connect content `name`: 3–64 of `[A-Za-z0-9_-]`. The slug is
/// reduced to that alphabet and shortened to leave room for the suffix.
fn content_name(slug: &str, suffix: &str) -> String {
    let mut base: String = slug
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    base.truncate(64 - 1 - suffix.len());
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "content" } else { base };
    format!("{base}-{suffix}")
}

/// Long-poll the deploy task to completion, echoing its log.
async fn follow_task(
    client: &ConnectClient<'_>,
    host: &dyn PublishHost,
    task_id: &str,
) -> Result<(), PublishError> {
    let mut first = 0u64;
    let mut tail: Vec<String> = Vec::new();
    loop {
        let task = client.poll_task(task_id, first).await?;
        for line in &task.output {
            host.emit(PublishEvent::Note {
                message: line.clone(),
            })
            .await;
            tail.push(line.clone());
            if tail.len() > 20 {
                tail.remove(0);
            }
        }
        if let Some(last) = task.last {
            first = last;
        }
        if task.finished {
            return match task.code {
                None | Some(0) => Ok(()),
                Some(code) => Err(unable_to_publish(
                    PROVIDER_NAME,
                    format!(
                        "the deploy failed (code {code}): {}{}",
                        task.error.unwrap_or_default(),
                        if tail.is_empty() {
                            String::new()
                        } else {
                            format!("\nLast output:\n{}", tail.join("\n"))
                        }
                    ),
                )),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_name_fits_connect_rules() {
        assert_eq!(content_name("my-site", "a1b2"), "my-site-a1b2");
        assert_eq!(content_name("héllo wörld", "a1b2"), "h-llo-w-rld-a1b2");
        assert_eq!(content_name("", "a1b2"), "content-a1b2");
        let long = content_name(&"x".repeat(100), "a1b2");
        assert_eq!(long.len(), 64);
        assert!(long.ends_with("-a1b2"));
    }

    #[test]
    fn options_default_to_rendered_and_reject_unknown_keys() {
        let o: ConnectOptions = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(o.mode, ConnectMode::Rendered);
        let o: ConnectOptions =
            serde_json::from_value(serde_json::json!({"mode": "source", "api-key": "k"})).unwrap();
        assert_eq!(o.mode, ConnectMode::Source);
        assert_eq!(o.api_key.as_deref(), Some("k"));
        assert!(
            serde_json::from_value::<ConnectOptions>(serde_json::json!({"sever": "x"})).is_err()
        );
    }
}
