//! Posit Connect credentials: where they come from and which one a
//! publish uses.
//!
//! Sources, in order (Q1 parity, `quarto-cli/src/publish/rsconnect/`):
//!
//! 1. `--api-key` (+ `--server`, or the server of the existing
//!    `_publish.yml` record): used for this run only, never saved.
//! 2. `CONNECT_SERVER` + `CONNECT_API_KEY`.
//! 3. Saved credentials, from two places, in one pool:
//!    - Q1's file, `<quarto data dir>/publish/accounts/connect/accounts.json`
//!      — a JSON array of `{username, server, key}`. q2 resolves the same
//!      data dir as Q1, so accounts saved by either tool work for both.
//!      (P1 only reads it; saving accounts comes with interactive login,
//!      P4.)
//!    - rsconnect-python's `servers.json` ([`super::rsconnect_python`]),
//!      the servers saved with `rsconnect add`. Read-only.
//!
//!    The same key for the same server in both counts once (the Q1
//!    entry is kept). When several saved credentials fit, the one
//!    rsconnect-python marks as its default wins; otherwise the publish
//!    asks for `--server`.
//!
//! When the publish has a target server (from `--server`, or from the
//! URL of an existing record), an environment or saved credential is
//! only used if it belongs to that server.
//!
//! Resolution is a pure function over [`CredentialSources`] so every
//! branch is unit-tested without touching the environment or disk.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::rsconnect_python::{OauthOnlyServer, RsconnectServer};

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
    /// Saved credentials: Q1's accounts first, then rsconnect-python's
    /// servers (the order duplicates are resolved in).
    pub saved: Vec<SavedCredential>,
    /// rsconnect-python Connect entries with an OAuth login only, which
    /// q2 can't use; named in the error when nothing else fits.
    pub oauth_only: Vec<OauthOnlyServer>,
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
    Saved(SavedSource),
}

/// Which tool saved a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedSource {
    /// Quarto 1's (or q2's) `accounts.json`.
    Quarto1 { username: String },
    /// rsconnect-python's `servers.json`.
    RsconnectPython {
        nickname: String,
        /// `insecure: true` is set (q2 ignores it; Q-29-3).
        insecure: bool,
        /// A `ca_cert` is set (q2 ignores it; Q-29-3).
        has_ca_cert: bool,
        /// rsconnect-python's default server.
        default: bool,
    },
}

impl SavedSource {
    /// `ann (Quarto 1)`, `prod (rsconnect-python)`.
    fn label(&self) -> String {
        match self {
            SavedSource::Quarto1 { username } => format!("{username} (Quarto 1)"),
            SavedSource::RsconnectPython { nickname, .. } => {
                format!("{nickname} (rsconnect-python)")
            }
        }
    }

    fn is_rsconnect_default(&self) -> bool {
        matches!(self, SavedSource::RsconnectPython { default: true, .. })
    }
}

/// One saved credential, whichever tool saved it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedCredential {
    /// As saved (normalized when compared).
    pub server: String,
    pub api_key: String,
    pub source: SavedSource,
}

impl From<ConnectAccount> for SavedCredential {
    fn from(a: ConnectAccount) -> Self {
        Self {
            server: a.server,
            api_key: a.key,
            source: SavedSource::Quarto1 {
                username: a.username,
            },
        }
    }
}

impl From<RsconnectServer> for SavedCredential {
    fn from(s: RsconnectServer) -> Self {
        Self {
            server: s.url,
            api_key: s.api_key,
            source: SavedSource::RsconnectPython {
                nickname: s.nickname,
                insecure: s.insecure,
                has_ca_cert: s.has_ca_cert,
                default: s.default,
            },
        }
    }
}

/// The credential a publish uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential {
    /// Normalized (scheme + trailing slash).
    pub server: String,
    pub api_key: String,
    pub origin: CredentialOrigin,
}

/// Pick the credential for this publish, or explain why there is none.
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

    // 1. Explicit key.
    if let Some(key) = src.cli_api_key.as_deref().filter(|k| !k.is_empty()) {
        let server = cli_server
            .clone()
            .or_else(|| src.target_url.as_deref().and_then(origin_of))
            .or_else(|| src.env_server.as_deref().map(normalize_server))
            .ok_or_else(|| {
                "--api-key needs a server: pass --server (or set CONNECT_SERVER)".to_string()
            })?;
        return Ok(Credential {
            server,
            api_key: key.to_string(),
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
                api_key: key.to_string(),
                origin: CredentialOrigin::Environment,
            });
        }
    }

    // 3. Saved credentials (Q1 and rsconnect-python, one pool). The
    // same key for the same server counts once; the first (Q1) wins.
    let mut candidates: Vec<&SavedCredential> = Vec::new();
    for c in src
        .saved
        .iter()
        .filter(|c| !c.api_key.is_empty() && fits_target(&normalize_server(&c.server)))
    {
        let server = normalize_server(&c.server);
        if !candidates
            .iter()
            .any(|seen| normalize_server(&seen.server) == server && seen.api_key == c.api_key)
        {
            candidates.push(c);
        }
    }
    let chosen = match candidates.as_slice() {
        [one] => Some(*one),
        [] => None,
        many => {
            let defaults: Vec<&&SavedCredential> = many
                .iter()
                .filter(|c| c.source.is_rsconnect_default())
                .collect();
            match defaults.as_slice() {
                [one] => Some(**one),
                _ => {
                    let list: Vec<String> = many
                        .iter()
                        .map(|c| format!("{} on {}", c.source.label(), normalize_server(&c.server)))
                        .collect();
                    return Err(format!(
                        "several saved Posit Connect accounts could be used ({}); pass --server \
                         to choose (and --api-key if one server has several accounts)",
                        list.join(", ")
                    ));
                }
            }
        }
    };
    if let Some(c) = chosen {
        return Ok(Credential {
            server: normalize_server(&c.server),
            api_key: c.api_key.clone(),
            origin: CredentialOrigin::Saved(c.source.clone()),
        });
    }

    let target = cli_server.as_deref().or(src.target_url.as_deref());
    if let Some(oauth) = src
        .oauth_only
        .iter()
        .find(|o| fits_target(&normalize_server(&o.url)))
    {
        return Err(format!(
            "{} (rsconnect-python) on {} uses an OAuth login, which q2 can't use yet; \
             pass --api-key or set CONNECT_SERVER and CONNECT_API_KEY",
            oauth.nickname,
            normalize_server(&oauth.url)
        ));
    }
    Err(no_credentials_message(target))
}

fn no_credentials_message(target: Option<&str>) -> String {
    let base = "no Posit Connect credentials found. Set CONNECT_SERVER and CONNECT_API_KEY, \
                pass --server and --api-key, or save the server with `rsconnect add`";
    match target {
        Some(t) => format!("{base} (for {t})"),
        None => base.to_string(),
    }
}

/// `https://host[:port]/` of a URL (for deriving the server from a
/// record's content URL when only a key was given). Connect servers
/// mounted under a path prefix need an explicit `--server`.
fn origin_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    Some(match parsed.port() {
        Some(port) => format!("{}://{host}:{port}/", parsed.scheme()),
        None => format!("{}://{host}/", parsed.scheme()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(user: &str, server: &str) -> SavedCredential {
        ConnectAccount {
            username: user.into(),
            server: server.into(),
            key: format!("key-{user}"),
        }
        .into()
    }

    fn rsc(nickname: &str, url: &str, key: &str, default: bool) -> SavedCredential {
        RsconnectServer {
            nickname: nickname.into(),
            url: url.into(),
            api_key: key.into(),
            insecure: false,
            has_ca_cert: false,
            default,
        }
        .into()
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
    fn cli_key_wins_and_uses_cli_server() {
        let src = CredentialSources {
            cli_server: Some("c.example".into()),
            cli_api_key: Some("k".into()),
            env_server: Some("https://other/".into()),
            env_api_key: Some("ek".into()),
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(c.server, "https://c.example/");
        assert_eq!(c.api_key, "k");
        assert_eq!(c.origin, CredentialOrigin::CommandLine);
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
            target_url: Some("https://c.example:8443/content/abc/".into()),
            ..Default::default()
        };
        assert_eq!(
            resolve_credential(&src).unwrap().server,
            "https://c.example:8443/"
        );
    }

    #[test]
    fn environment_is_used_when_it_fits_the_target() {
        let src = CredentialSources {
            env_server: Some("https://c.example".into()),
            env_api_key: Some("ek".into()),
            target_url: Some("https://c.example/content/abc/".into()),
            saved: vec![acct("ann", "https://c.example/")],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(c.origin, CredentialOrigin::Environment);
        assert_eq!(c.api_key, "ek");
    }

    #[test]
    fn environment_for_another_server_falls_through_to_saved() {
        let src = CredentialSources {
            env_server: Some("https://other.example".into()),
            env_api_key: Some("ek".into()),
            target_url: Some("https://c.example/content/abc/".into()),
            saved: vec![acct("ann", "https://c.example/"), acct("bob", "https://x/")],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(
            c.origin,
            CredentialOrigin::Saved(SavedSource::Quarto1 {
                username: "ann".into()
            })
        );
    }

    #[test]
    fn single_saved_account_is_used_without_a_target() {
        let src = CredentialSources {
            saved: vec![acct("ann", "c.example")],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(c.server, "https://c.example/");
        assert_eq!(c.api_key, "key-ann");
    }

    #[test]
    fn several_saved_accounts_without_a_target_ask_for_server() {
        let src = CredentialSources {
            saved: vec![acct("ann", "https://a/"), acct("bob", "https://b/")],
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
            saved: vec![acct("ann", "https://a/"), acct("bob", "https://b/")],
            ..Default::default()
        };
        assert_eq!(resolve_credential(&src).unwrap().api_key, "key-bob");
    }

    #[test]
    fn saved_account_under_a_path_prefix_matches_its_content_urls() {
        let src = CredentialSources {
            target_url: Some("https://c.example/rsc/content/abc/".into()),
            saved: vec![
                acct("ann", "https://c.example/rsc/"),
                acct("bob", "https://x/"),
            ],
            ..Default::default()
        };
        assert_eq!(resolve_credential(&src).unwrap().api_key, "key-ann");
    }

    #[test]
    fn nothing_available_names_the_env_vars() {
        let err = resolve_credential(&CredentialSources::default()).unwrap_err();
        assert!(
            err.contains("CONNECT_SERVER") && err.contains("CONNECT_API_KEY"),
            "{err}"
        );
    }

    #[test]
    fn rsconnect_python_server_is_used_when_it_is_the_only_one() {
        let src = CredentialSources {
            saved: vec![rsc("prod", "https://c.example", "k", false)],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        assert_eq!(c.server, "https://c.example/");
        assert_eq!(c.api_key, "k");
        assert!(matches!(
            c.origin,
            CredentialOrigin::Saved(SavedSource::RsconnectPython { ref nickname, .. })
                if nickname == "prod"
        ));
    }

    #[test]
    fn environment_still_wins_over_rsconnect_python() {
        let src = CredentialSources {
            env_server: Some("https://c.example".into()),
            env_api_key: Some("ek".into()),
            saved: vec![rsc("prod", "https://c.example", "k", true)],
            ..Default::default()
        };
        assert_eq!(
            resolve_credential(&src).unwrap().origin,
            CredentialOrigin::Environment
        );
    }

    #[test]
    fn quarto1_and_rsconnect_python_share_one_pool() {
        let src = CredentialSources {
            saved: vec![
                acct("ann", "https://a/"),
                rsc("prod", "https://b", "k", false),
            ],
            ..Default::default()
        };
        let err = resolve_credential(&src).unwrap_err();
        assert!(
            err.contains("ann (Quarto 1) on https://a/")
                && err.contains("prod (rsconnect-python) on https://b/"),
            "{err}"
        );
        // --server picks among them.
        let src = CredentialSources {
            cli_server: Some("https://b".into()),
            ..src
        };
        assert_eq!(resolve_credential(&src).unwrap().api_key, "k");
    }

    #[test]
    fn the_same_key_saved_by_both_tools_counts_once() {
        let src = CredentialSources {
            saved: vec![
                acct("ann", "https://c.example/"),
                rsc("prod", "https://c.example", "key-ann", false),
            ],
            ..Default::default()
        };
        let c = resolve_credential(&src).unwrap();
        // The Q1 entry is kept, so no rsconnect-python info is due.
        assert_eq!(
            c.origin,
            CredentialOrigin::Saved(SavedSource::Quarto1 {
                username: "ann".into()
            })
        );
    }

    #[test]
    fn rsconnect_default_breaks_ties() {
        let saved = vec![
            acct("ann", "https://a/"),
            rsc("dev", "https://b", "k-dev", false),
            rsc("prod", "https://b", "k-prod", true),
        ];
        // No target: the default wins over everything that fits.
        let src = CredentialSources {
            saved: saved.clone(),
            ..Default::default()
        };
        assert_eq!(resolve_credential(&src).unwrap().api_key, "k-prod");
        // A target with two keys on it: the default one.
        let src = CredentialSources {
            target_url: Some("https://b/content/abc/".into()),
            saved: saved.clone(),
            ..Default::default()
        };
        assert_eq!(resolve_credential(&src).unwrap().api_key, "k-prod");
        // A target the default does not belong to: it plays no part.
        let src = CredentialSources {
            cli_server: Some("https://a/".into()),
            saved,
            ..Default::default()
        };
        assert_eq!(resolve_credential(&src).unwrap().api_key, "key-ann");
    }

    #[test]
    fn several_without_a_default_still_ask_for_server() {
        let src = CredentialSources {
            target_url: Some("https://b/content/abc/".into()),
            saved: vec![
                rsc("dev", "https://b", "k-dev", false),
                rsc("prod", "https://b", "k-prod", false),
            ],
            ..Default::default()
        };
        let err = resolve_credential(&src).unwrap_err();
        assert!(err.contains("dev (rsconnect-python)"), "{err}");
    }

    #[test]
    fn rsconnect_server_under_a_path_prefix_matches_its_content_urls() {
        let src = CredentialSources {
            target_url: Some("https://c.example/rsc/content/abc/".into()),
            saved: vec![
                rsc("prefixed", "https://c.example/rsc", "k-p", false),
                rsc("other", "https://x", "k-x", false),
            ],
            ..Default::default()
        };
        assert_eq!(resolve_credential(&src).unwrap().api_key, "k-p");
    }

    #[test]
    fn an_oauth_only_entry_is_named_when_nothing_else_fits() {
        let src = CredentialSources {
            target_url: Some("https://sso.example/content/abc/".into()),
            oauth_only: vec![OauthOnlyServer {
                nickname: "sso".into(),
                url: "https://sso.example".into(),
            }],
            ..Default::default()
        };
        let err = resolve_credential(&src).unwrap_err();
        assert!(
            err.contains("sso (rsconnect-python)") && err.contains("OAuth"),
            "{err}"
        );
        // One for another server is not mentioned.
        let src = CredentialSources {
            target_url: Some("https://c.example/content/abc/".into()),
            ..src
        };
        assert!(
            !resolve_credential(&src).unwrap_err().contains("OAuth"),
            "OAuth entry for another server must not be named"
        );
    }

    #[test]
    fn no_credentials_mentions_rsconnect_add() {
        let err = resolve_credential(&CredentialSources::default()).unwrap_err();
        assert!(err.contains("rsconnect add"), "{err}");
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
