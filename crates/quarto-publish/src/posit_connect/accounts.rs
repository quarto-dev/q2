//! Posit Connect credentials: where they come from and which one a
//! publish uses.
//!
//! Sources, in order:
//!
//! 1. `--api-key` (+ `--server`, or the server of the existing
//!    `_publish.yml` record): used for this run only, never saved.
//! 2. `CONNECT_SERVER` + `CONNECT_API_KEY`.
//! 3. The posit CLI's login (`posit connect login`), through `posit
//!    connect token` ([`super::posit_cli`]): for the publish's target
//!    server when it has one, else for the CLI's default server. q2
//!    asks the CLI and never reads its files.
//! 4. Accounts saved by Quarto 1: `<quarto data dir>/publish/accounts/
//!    connect/accounts.json`, a JSON array of `{username, server, key}`.
//!    q2 resolves the same data dir as Q1, so they work for both. If
//!    several fit, the publish asks for `--server`.
//!
//! When the publish has a target server (from `--server`, or from the
//! URL of an existing record), an environment, posit CLI or saved
//! credential is only used if it belongs to that server.
//!
//! Resolution is a function over [`CredentialSources`], with the posit
//! CLI injected, so every branch is unit-tested without touching the
//! environment, the disk or `posit`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::client::ConnectAuth;
use super::posit_cli::{PositTokenError, PositTokenSource};

/// One saved account (Q1's `accounts.json` record shape).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectAccount {
    pub username: String,
    pub server: String,
    pub key: String,
}

/// `<data_dir>/publish/accounts/connect/accounts.json`.
pub fn accounts_path(data_dir: &Path) -> PathBuf {
    data_dir
        .join("publish")
        .join("accounts")
        .join("connect")
        .join("accounts.json")
}

/// Read saved accounts. A missing file is no accounts; a malformed one
/// is an error (silently ignoring it would hide the user's accounts).
pub fn read_accounts(path: &Path) -> Result<Vec<ConnectAccount>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("could not read {}: {e}", path.display())),
    };
    serde_json::from_str(&text)
        .map_err(|e| format!("{} is not a valid accounts file: {e}", path.display()))
}

/// Normalize a server URL the way Q1 does
/// (`ensureProtocolAndTrailingSlash`): add `https://` when there is no
/// scheme, and a trailing `/`.
pub fn normalize_server(server: &str) -> String {
    let s = server.trim();
    let mut s = if s.contains("://") {
        s.to_string()
    } else {
        format!("https://{s}")
    };
    if !s.ends_with('/') {
        s.push('/');
    }
    s
}

/// Everything credential resolution looks at.
#[derive(Debug, Clone, Default)]
pub struct CredentialSources {
    /// `--server`.
    pub cli_server: Option<String>,
    /// `--api-key`.
    pub cli_api_key: Option<String>,
    /// `CONNECT_SERVER`.
    pub env_server: Option<String>,
    /// `CONNECT_API_KEY`.
    pub env_api_key: Option<String>,
    /// The posit CLI; `None` = don't ask it (`QUARTO_NO_POSIT_CLI`).
    pub posit: Option<Arc<dyn PositTokenSource>>,
    /// Accounts saved by Quarto 1.
    pub accounts: Vec<ConnectAccount>,
    /// `url` of the `_publish.yml` record being re-published, if any
    /// (a content URL under the server).
    pub target_url: Option<String>,
}

/// Where the chosen credential came from (for messages and
/// `AccountToken` naming).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialOrigin {
    CommandLine,
    Environment,
    /// The posit CLI's login, through `posit connect token`.
    PositCli {
        /// The server as the CLI spells it, to ask again with
        /// `--refresh`.
        cli_server: String,
    },
    /// Quarto 1's (or q2's) `accounts.json`.
    Quarto1 {
        username: String,
    },
}

/// The credential a publish uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential {
    /// Normalized (scheme + trailing slash).
    pub server: String,
    pub auth: ConnectAuth,
    pub origin: CredentialOrigin,
}

/// Pick the credential for this publish, or explain why there is none.
/// Runs the posit CLI (once) when it gets that far.
pub fn resolve_credential(src: &CredentialSources) -> Result<Credential, String> {
    let cli_server = src.cli_server.as_deref().map(normalize_server);
    // Does `server` belong to this publish's target, if it has one?
    let fits_target = |server: &str| -> bool {
        if let Some(cli) = &cli_server {
            return cli == server;
        }
        match &src.target_url {
            Some(url) => url.starts_with(server),
            None => true,
        }
    };
    // The target's server, when the publish has one.
    let target_server = cli_server
        .clone()
        .or_else(|| src.target_url.as_deref().and_then(server_of));

    // 1. Explicit key.
    if let Some(key) = src.cli_api_key.as_deref().filter(|k| !k.is_empty()) {
        let server = target_server
            .clone()
            .or_else(|| src.env_server.as_deref().map(normalize_server))
            .ok_or_else(|| {
                "--api-key needs a server: pass --server (or set CONNECT_SERVER)".to_string()
            })?;
        return Ok(Credential {
            server,
            auth: ConnectAuth::ApiKey(key.to_string()),
            origin: CredentialOrigin::CommandLine,
        });
    }

    // 2. Environment.
    if let (Some(server), Some(key)) = (src.env_server.as_deref(), src.env_api_key.as_deref())
        && !server.is_empty()
        && !key.is_empty()
    {
        let server = normalize_server(server);
        if fits_target(&server) {
            return Ok(Credential {
                server,
                auth: ConnectAuth::ApiKey(key.to_string()),
                origin: CredentialOrigin::Environment,
            });
        }
    }

    // 3. The posit CLI's login. Not being installed or having no login
    // is no error here; what it said is kept for the final message.
    let mut posit_said: Option<String> = None;
    if let Some(posit) = &src.posit {
        match posit.token(target_server.as_deref(), false) {
            Ok(token) => {
                let server = normalize_server(&token.server);
                if fits_target(&server) {
                    return Ok(Credential {
                        server,
                        auth: ConnectAuth::Bearer(token.access_token),
                        origin: CredentialOrigin::PositCli {
                            cli_server: token.server,
                        },
                    });
                }
            }
            Err(PositTokenError::NotInstalled) => {}
            Err(PositTokenError::LoginRequired(said) | PositTokenError::Failed(said)) => {
                posit_said = Some(said).filter(|s| !s.is_empty());
            }
        }
    }

    // 4. Quarto 1's accounts. The same key for the same server counts
    // once.
    let mut candidates: Vec<&ConnectAccount> = Vec::new();
    for a in src
        .accounts
        .iter()
        .filter(|a| !a.key.is_empty() && fits_target(&normalize_server(&a.server)))
    {
        let server = normalize_server(&a.server);
        if !candidates
            .iter()
            .any(|seen| normalize_server(&seen.server) == server && seen.key == a.key)
        {
            candidates.push(a);
        }
    }
    match candidates.as_slice() {
        [one] => Ok(Credential {
            server: normalize_server(&one.server),
            auth: ConnectAuth::ApiKey(one.key.clone()),
            origin: CredentialOrigin::Quarto1 {
                username: one.username.clone(),
            },
        }),
        [] => Err(no_credentials_message(
            target_server.as_deref(),
            posit_said.as_deref(),
        )),
        many => {
            let list: Vec<String> = many
                .iter()
                .map(|a| {
                    format!(
                        "{} (Quarto 1) on {}",
                        a.username,
                        normalize_server(&a.server)
                    )
                })
                .collect();
            Err(format!(
                "several saved Posit Connect accounts could be used ({}); pass --server \
                 to choose (and --api-key if one server has several accounts)",
                list.join(", ")
            ))
        }
    }
}

fn no_credentials_message(target: Option<&str>, posit_said: Option<&str>) -> String {
    let login = format!(
        "posit connect login --server {}",
        target.map_or("<url>", |t| t.trim_end_matches('/'))
    );
    let mut message = format!(
        "no Posit Connect credentials found. Sign in with `{login}`, set CONNECT_SERVER and \
         CONNECT_API_KEY, or pass --server and --api-key"
    );
    if let Some(said) = posit_said {
        message.push_str(&format!(" (`posit connect token`: {said})"));
    }
    message
}

/// The server a record's content URL belongs to: everything up to its
/// `content/` segment (Connect's content URLs are
/// `{server}content/{guid}/`, so a server under a path prefix keeps
/// it), else `https://host[:port]/`.
pub fn server_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    parsed.host_str()?;
    let path = parsed.path();
    let prefix = match path.rfind("/content/") {
        Some(i) => &path[..=i],
        None => "/",
    };
    Some(format!("{}{prefix}", parsed.origin().ascii_serialization()))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::super::posit_cli::PositToken;
    use super::*;

    fn acct(user: &str, server: &str) -> ConnectAccount {
        ConnectAccount {
            username: user.into(),
            server: server.into(),
            key: format!("key-{user}"),
        }
    }

    /// A posit CLI with logins for some servers (normalized URLs), the
    /// first of them its default. Records the `--server` of each call.
    #[derive(Debug, Default)]
    struct FakePosit {
        logins: Vec<&'static str>,
        not_installed: bool,
        asked: Mutex<Vec<Option<String>>>,
    }

    impl FakePosit {
        fn with(logins: &[&'static str]) -> Arc<Self> {
            Arc::new(Self {
                logins: logins.to_vec(),
                ..Default::default()
            })
        }

        fn asked(&self) -> Vec<Option<String>> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl PositTokenSource for FakePosit {
        fn token(
            &self,
            server: Option<&str>,
            _refresh: bool,
        ) -> Result<PositToken, PositTokenError> {
            self.asked.lock().unwrap().push(server.map(str::to_string));
            if self.not_installed {
                return Err(PositTokenError::NotInstalled);
            }
            let found = match server {
                Some(s) => self.logins.iter().find(|l| normalize_server(s) == **l),
                None => self.logins.first(),
            };
            match found {
                Some(login) => Ok(PositToken {
                    access_token: format!("tok@{login}"),
                    server: login.to_string(),
                }),
                None => Err(PositTokenError::LoginRequired(format!(
                    "No saved credentials for {}.",
                    server.unwrap_or("the default server")
                ))),
            }
        }
    }

    fn key(c: &Credential) -> &str {
        match &c.auth {
            ConnectAuth::ApiKey(k) => k,
            ConnectAuth::Bearer(_) => panic!("not an API key: {c:?}"),
        }
    }

    #[test]
    fn normalize_adds_scheme_and_slash() {
        assert_eq!(
            normalize_server("connect.example.com"),
            "https://connect.example.com/"
        );
        assert_eq!(
            normalize_server("http://localhost:3939"),
            "http://localhost:3939/"
        );
        assert_eq!(
            normalize_server("https://c.example/rsc/"),
            "https://c.example/rsc/"
        );
    }

    #[test]
    fn server_of_keeps_a_path_prefix_and_a_port() {
        assert_eq!(
            server_of("https://c.example/rsc/content/abc/").as_deref(),
            Some("https://c.example/rsc/")
        );
        assert_eq!(
            server_of("https://c.example:8443/content/abc/").as_deref(),
            Some("https://c.example:8443/")
        );
        assert_eq!(
            server_of("https://c.example/my-vanity-url/").as_deref(),
            Some("https://c.example/")
        );
        assert_eq!(server_of("not a url"), None);
    }

    #[test]
    fn cli_key_wins_and_uses_cli_server() {
        let posit = FakePosit::with(&["https://c.example/"]);
        let src = CredentialSources {
            cli_server: Some("c.example".into()),
            cli_api_key: Some("k".into()),
            env_server: Some("https://other/".into()),
            env_api_key: Some("ek".into()),
            posit: Some(posit.clone()),
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(c.server, "https://c.example/");
        assert_eq!(key(&c), "k");
        assert_eq!(c.origin, CredentialOrigin::CommandLine);
        assert!(posit.asked().is_empty(), "posit is not run");
    }

    #[test]
    fn cli_key_without_any_server_is_an_error() {
        let src = CredentialSources {
            cli_api_key: Some("k".into()),
            ..Default::default()
        };
        assert!(resolve_credential(&src).unwrap_err().contains("--server"));
    }

    #[test]
    fn cli_key_takes_server_from_target_record() {
        let src = CredentialSources {
            cli_api_key: Some("k".into()),
            target_url: Some("https://c.example/rsc/content/abc/".into()),
            ..Default::default()
        };
        assert_eq!(
            resolve_credential(&src).unwrap().server,
            "https://c.example/rsc/"
        );
    }

    #[test]
    fn environment_is_used_when_it_fits_the_target() {
        let posit = FakePosit::with(&["https://c.example/"]);
        let src = CredentialSources {
            env_server: Some("https://c.example".into()),
            env_api_key: Some("ek".into()),
            target_url: Some("https://c.example/content/abc/".into()),
            posit: Some(posit.clone()),
            accounts: vec![acct("ann", "https://c.example/")],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(c.origin, CredentialOrigin::Environment);
        assert_eq!(key(&c), "ek");
        assert!(posit.asked().is_empty(), "posit is not run");
    }

    #[test]
    fn posit_default_login_is_used_without_a_target() {
        let posit = FakePosit::with(&["https://p.example/"]);
        let src = CredentialSources {
            posit: Some(posit.clone()),
            accounts: vec![acct("ann", "https://a/")],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(
            c.origin,
            CredentialOrigin::PositCli {
                cli_server: "https://p.example/".into()
            }
        );
        assert_eq!(c.server, "https://p.example/");
        assert_eq!(c.auth, ConnectAuth::Bearer("tok@https://p.example/".into()));
        assert_eq!(posit.asked(), vec![None]);
    }

    #[test]
    fn posit_is_asked_for_the_target_server() {
        let posit = FakePosit::with(&["https://p.example/", "https://c.example/rsc/"]);
        let src = CredentialSources {
            target_url: Some("https://c.example/rsc/content/abc/".into()),
            posit: Some(posit.clone()),
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(c.server, "https://c.example/rsc/");
        assert_eq!(posit.asked(), vec![Some("https://c.example/rsc/".into())]);

        let posit = FakePosit::with(&["https://p.example/", "https://b.example/"]);
        let src = CredentialSources {
            cli_server: Some("b.example".into()),
            posit: Some(posit.clone()),
            ..Default::default()
        };
        assert_eq!(
            resolve_credential(&src).unwrap().server,
            "https://b.example/"
        );
        assert_eq!(posit.asked(), vec![Some("https://b.example/".into())]);
    }

    #[test]
    fn environment_for_another_server_falls_through() {
        let src = CredentialSources {
            env_server: Some("https://other.example".into()),
            env_api_key: Some("ek".into()),
            target_url: Some("https://c.example/content/abc/".into()),
            posit: Some(FakePosit::with(&["https://c.example/"])),
            ..Default::default()
        };
        assert!(matches!(
            resolve_credential(&src).unwrap().origin,
            CredentialOrigin::PositCli { .. }
        ));
    }

    #[test]
    fn quarto1_accounts_are_used_when_posit_has_no_login() {
        let posit = FakePosit::with(&["https://p.example/"]);
        let src = CredentialSources {
            target_url: Some("https://c.example/content/abc/".into()),
            posit: Some(posit.clone()),
            accounts: vec![acct("ann", "https://c.example/"), acct("bob", "https://x/")],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(
            c.origin,
            CredentialOrigin::Quarto1 {
                username: "ann".into()
            }
        );
        assert_eq!(posit.asked(), vec![Some("https://c.example/".into())]);
    }

    #[test]
    fn quarto1_accounts_are_used_when_posit_is_missing_or_off() {
        let not_installed = Arc::new(FakePosit {
            not_installed: true,
            ..Default::default()
        });
        for posit in [Some(not_installed as Arc<dyn PositTokenSource>), None] {
            let src = CredentialSources {
                posit,
                accounts: vec![acct("ann", "c.example")],
                ..Default::default()
            };
            let c = resolve_credential(&src).unwrap();
            assert_eq!(c.server, "https://c.example/");
            assert_eq!(key(&c), "key-ann");
        }
    }

    #[test]
    fn several_saved_accounts_without_a_target_ask_for_server() {
        let src = CredentialSources {
            accounts: vec![acct("ann", "https://a/"), acct("bob", "https://b/")],
            ..Default::default()
        };
        let err = resolve_credential(&src).unwrap_err();
        assert!(
            err.contains("--server") && err.contains("ann (Quarto 1) on https://a/"),
            "{err}"
        );
    }

    #[test]
    fn cli_server_selects_among_saved_accounts() {
        let src = CredentialSources {
            cli_server: Some("b".into()),
            accounts: vec![acct("ann", "https://a/"), acct("bob", "https://b/")],
            ..Default::default()
        };
        assert_eq!(key(&resolve_credential(&src).unwrap()), "key-bob");
    }

    #[test]
    fn saved_account_under_a_path_prefix_matches_its_content_urls() {
        let src = CredentialSources {
            target_url: Some("https://c.example/rsc/content/abc/".into()),
            accounts: vec![
                acct("ann", "https://c.example/rsc/"),
                acct("bob", "https://x/"),
            ],
            ..Default::default()
        };
        assert_eq!(key(&resolve_credential(&src).unwrap()), "key-ann");
    }

    #[test]
    fn the_same_account_twice_counts_once() {
        let src = CredentialSources {
            accounts: vec![acct("ann", "https://c.example"), acct("ann", "c.example/")],
            ..Default::default()
        };
        assert_eq!(key(&resolve_credential(&src).unwrap()), "key-ann");
    }

    #[test]
    fn nothing_available_names_every_way_in_and_what_posit_said() {
        let err = resolve_credential(&CredentialSources::default()).unwrap_err();
        assert!(
            err.contains("posit connect login --server <url>")
                && err.contains("CONNECT_SERVER")
                && err.contains("CONNECT_API_KEY"),
            "{err}"
        );
        let src = CredentialSources {
            target_url: Some("https://c.example/content/abc/".into()),
            posit: Some(FakePosit::with(&[])),
            ..Default::default()
        };
        let err = resolve_credential(&src).unwrap_err();
        assert!(
            err.contains("posit connect login --server https://c.example`")
                && err.contains("No saved credentials for https://c.example/."),
            "{err}"
        );
    }

    #[test]
    fn read_accounts_handles_missing_valid_and_malformed_files() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = accounts_path(dir.path());
        assert!(read_accounts(&path).unwrap().is_empty());

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // The exact shape Q1 writes (pretty-printed array).
        std::fs::write(
            &path,
            r#"[
  {
    "username": "ann",
    "server": "https://c.example/",
    "key": "abc"
  }
]"#,
        )
        .unwrap();
        assert_eq!(
            read_accounts(&path).unwrap(),
            vec![ConnectAccount {
                username: "ann".into(),
                server: "https://c.example/".into(),
                key: "abc".into(),
            }]
        );

        std::fs::write(&path, "{not json").unwrap();
        assert!(
            read_accounts(&path)
                .unwrap_err()
                .contains("not a valid accounts file")
        );
    }
}
