//! Servers saved by the posit CLI (`posit connect add`, `posit connect
//! login`) and by rsconnect-python (`rsconnect add`, `rsconnect login`).
//!
//! The posit CLI wraps rsconnect-python, so both keep their servers in
//! rsconnect-python's `servers.json`, under a per-platform config
//! directory (`rsconnect/metadata.py`, `config_dirname`). q2 reads this
//! file and never writes it. It uses the Posit Connect entries that
//! hold an API key or an OAuth login; the token for a login comes from
//! `posit connect token` ([`super::posit_cli`]). Plans:
//! `claude-notes/plans/2026-12-09-connect-rsconnect-python-credentials.md`,
//! `claude-notes/plans/2026-12-10-connect-posit-cli.md`.
//!
//! The file is a JSON object keyed by nickname:
//!
//! ```json
//! { "prod": { "name": "prod", "url": "https://connect.example.com",
//!             "api_key": "…", "insecure": false, "ca_cert": null,
//!             "default": true } }
//! ```
//!
//! It also holds Connect Cloud, Snowflake and shinyapps.io entries.
//! rsconnect-python tells the kinds apart by which keys are present
//! (`ServerStore.set`), and so does [`read_servers`].

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Setting this environment variable to any non-empty value stops q2
/// from reading the posit CLI's servers and from running `posit`.
pub const DISABLE_ENV: &str = "QUARTO_NO_POSIT_CLI";

/// The platform rules of `metadata.config_dirname`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
    Other,
}

impl Platform {
    /// The platform this binary was built for.
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Other
        }
    }
}

/// rsconnect-python's config directory, following
/// `metadata.config_dirname`:
///
/// - macOS: `$HOME/Library/Application Support/rsconnect-python`;
/// - Linux: `$XDG_CONFIG_HOME/rsconnect-python`, else
///   `$HOME/.rsconnect-python` (not `~/.config`);
/// - Windows: `%APPDATA%\rsconnect-python`, else
///   `$HOME\.rsconnect-python`;
/// - elsewhere: `$HOME/.rsconnect-python`.
///
/// Python uses the dot-directory whenever the base directory *is* the
/// home directory, so `XDG_CONFIG_HOME=$HOME` also gives
/// `~/.rsconnect-python`. `HOME` comes from `env` (on Windows too, as
/// in Python); `home_fallback` is used when it is unset. `None` when
/// there is no home directory at all.
pub fn config_dir_from(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<String>,
    home_fallback: Option<PathBuf>,
) -> Option<PathBuf> {
    let var = |name: &str| env(name).filter(|v| !v.is_empty());
    let home = var("HOME").map(PathBuf::from).or(home_fallback)?;
    let base = match platform {
        Platform::MacOs => home.join("Library").join("Application Support"),
        Platform::Linux => var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.clone()),
        Platform::Windows => var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.clone()),
        Platform::Other => home.clone(),
    };
    Some(if base == home {
        base.join(".rsconnect-python")
    } else {
        base.join("rsconnect-python")
    })
}

/// `<config_dir>/servers.json`.
pub fn servers_path(config_dir: &Path) -> PathBuf {
    config_dir.join("servers.json")
}

/// The `servers.json` this process would read: `None` when
/// [`DISABLE_ENV`] is set or there is no home directory.
pub fn servers_file_from_process() -> Option<PathBuf> {
    let env = |name: &str| std::env::var(name).ok();
    if env(DISABLE_ENV).is_some_and(|v| !v.is_empty()) {
        return None;
    }
    config_dir_from(Platform::current(), &env, dirs::home_dir()).map(|d| servers_path(&d))
}

/// How a saved Connect server authenticates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerAuth {
    /// An API key, saved in the file.
    ApiKey(String),
    /// An OAuth login, whose tokens are in the OS keyring;
    /// `posit connect token` prints them.
    OauthLogin,
}

/// One usable entry: a Posit Connect server with an API key or an
/// OAuth login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsconnectServer {
    pub nickname: String,
    pub url: String,
    pub auth: ServerAuth,
    /// `insecure: true` (skip TLS verification). q2 does not apply it.
    pub insecure: bool,
    /// A `ca_cert` (PEM contents) is set. q2 does not apply it.
    pub has_ca_cert: bool,
    /// Marked as the default server.
    pub default: bool,
}

/// Read `servers.json`: its usable entries, sorted by nickname. A
/// missing file is no servers. `Err` when the file exists but can't be read or isn't a
/// JSON object; the caller warns (Q-29-2) and goes on without it. An
/// entry with an unexpected shape is skipped on its own.
pub fn read_servers(path: &Path) -> Result<Vec<RsconnectServer>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(e) => return Err(format!("could not read it: {e}")),
    };
    parse_servers(&text)
}

/// [`read_servers`] on the file's contents.
pub fn parse_servers(text: &str) -> Result<Vec<RsconnectServer>, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("it is not valid JSON: {e}"))?;
    let Value::Object(entries) = value else {
        return Err("it is not a JSON object of saved servers".to_string());
    };
    let mut found: Vec<RsconnectServer> = entries
        .iter()
        .filter_map(|(key, entry)| match entry {
            Value::Object(entry) => classify(key, entry),
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.nickname.cmp(&b.nickname));
    Ok(found)
}

/// The usable server an entry describes, if any, following the marker
/// keys `ServerStore.set` writes (Snowflake, then Connect Cloud, then an
/// API key, then an OAuth login; anything else is shinyapps.io).
fn classify(key: &str, entry: &Map<String, Value>) -> Option<RsconnectServer> {
    let string = |name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    let present = |name: &str| entry.get(name).is_some_and(|v| !v.is_null());
    if present("snowflake_connection_name") || present("connect_cloud_account_name") {
        return None;
    }
    let url = string("url")?;
    let auth = if let Some(api_key) = string("api_key") {
        ServerAuth::ApiKey(api_key.to_string())
    } else if string("oauth_client_id").is_some() {
        ServerAuth::OauthLogin
    } else {
        return None;
    };
    Some(RsconnectServer {
        nickname: string("name").unwrap_or(key).to_string(),
        url: url.to_string(),
        auth,
        insecure: entry.get("insecure").and_then(Value::as_bool) == Some(true),
        has_ca_cert: string("ca_cert").is_some(),
        default: entry.get("default").and_then(Value::as_bool) == Some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        }
    }

    fn dir(platform: Platform, pairs: &[(&str, &str)]) -> Option<PathBuf> {
        config_dir_from(platform, &env_of(pairs), None)
    }

    #[test]
    fn macos_uses_application_support() {
        assert_eq!(
            dir(Platform::MacOs, &[("HOME", "/Users/ann")]),
            Some(
                PathBuf::from("/Users/ann")
                    .join("Library")
                    .join("Application Support")
                    .join("rsconnect-python")
            )
        );
    }

    #[test]
    fn linux_uses_xdg_config_home_else_a_home_dot_directory() {
        assert_eq!(
            dir(
                Platform::Linux,
                &[("HOME", "/home/ann"), ("XDG_CONFIG_HOME", "/cfg")]
            ),
            Some(PathBuf::from("/cfg").join("rsconnect-python"))
        );
        // Not ~/.config: rsconnect-python falls back to the home dir.
        assert_eq!(
            dir(Platform::Linux, &[("HOME", "/home/ann")]),
            Some(PathBuf::from("/home/ann").join(".rsconnect-python"))
        );
        // An empty XDG_CONFIG_HOME counts as unset.
        assert_eq!(
            dir(
                Platform::Linux,
                &[("HOME", "/home/ann"), ("XDG_CONFIG_HOME", "")]
            ),
            Some(PathBuf::from("/home/ann").join(".rsconnect-python"))
        );
        // A base dir equal to HOME gives the dot-directory, as in Python.
        assert_eq!(
            dir(
                Platform::Linux,
                &[("HOME", "/home/ann"), ("XDG_CONFIG_HOME", "/home/ann")]
            ),
            Some(PathBuf::from("/home/ann").join(".rsconnect-python"))
        );
    }

    #[test]
    fn windows_uses_appdata_else_a_home_dot_directory() {
        assert_eq!(
            dir(
                Platform::Windows,
                &[("HOME", "C:/Users/ann"), ("APPDATA", "C:/AppData")]
            ),
            Some(PathBuf::from("C:/AppData").join("rsconnect-python"))
        );
        assert_eq!(
            dir(Platform::Windows, &[("HOME", "C:/Users/ann")]),
            Some(PathBuf::from("C:/Users/ann").join(".rsconnect-python"))
        );
    }

    #[test]
    fn other_platforms_use_a_home_dot_directory() {
        assert_eq!(
            dir(Platform::Other, &[("HOME", "/home/ann")]),
            Some(PathBuf::from("/home/ann").join(".rsconnect-python"))
        );
    }

    #[test]
    fn home_falls_back_and_can_be_missing() {
        assert_eq!(
            config_dir_from(
                Platform::Linux,
                &env_of(&[]),
                Some(PathBuf::from("/fallback"))
            ),
            Some(PathBuf::from("/fallback").join(".rsconnect-python"))
        );
        assert_eq!(dir(Platform::Linux, &[]), None);
    }

    /// Entry shapes as rsconnect-python's `ServerStore.set` writes them
    /// (external-sources/rsconnect-python at 7d06ebe8b).
    const MIXED: &str = r#"{
      "prod": {"name": "prod", "url": "https://connect.example.com",
               "api_key": "k-prod", "insecure": false, "ca_cert": null,
               "default": true},
      "dev": {"name": "dev", "url": "http://localhost:3939",
              "api_key": "k-dev", "insecure": true,
              "ca_cert": "-----BEGIN CERTIFICATE-----\n…"},
      "cloud": {"name": "cloud", "url": "https://api.connect.posit.cloud",
                "connect_cloud_account_name": "me",
                "connect_cloud_account_id": "abc"},
      "snow": {"name": "snow", "url": "https://x.snowflakecomputing.app",
               "snowflake_connection_name": "conn", "api_key": "k-snow"},
      "sso": {"name": "sso", "url": "https://sso.example.com",
              "oauth_client_id": "cid", "insecure": true, "ca_cert": null,
              "default": true},
      "shiny": {"name": "shiny", "url": "https://api.shinyapps.io",
                "account_name": "ann", "token": "t", "secret": "s"},
      "future": {"name": "future", "url": "https://f.example.com",
                 "api_key": "k-future", "some_new_field": [1, 2]},
      "broken": {"name": "broken", "url": 42, "api_key": "k"},
      "not-an-object": 7
    }"#;

    #[test]
    fn only_connect_api_key_and_oauth_entries_are_used() {
        let found = parse_servers(MIXED).unwrap();
        let names: Vec<&str> = found.iter().map(|s| s.nickname.as_str()).collect();
        assert_eq!(names, vec!["dev", "future", "prod", "sso"]);
        let prod = &found[2];
        assert_eq!(prod.url, "https://connect.example.com");
        assert_eq!(prod.auth, ServerAuth::ApiKey("k-prod".into()));
        assert!(prod.default && !prod.insecure && !prod.has_ca_cert);
        let dev = &found[0];
        assert!(dev.insecure && dev.has_ca_cert && !dev.default);
        assert_eq!(
            found[3],
            RsconnectServer {
                nickname: "sso".into(),
                url: "https://sso.example.com".into(),
                auth: ServerAuth::OauthLogin,
                insecure: true,
                has_ca_cert: false,
                default: true,
            }
        );
    }

    #[test]
    fn empty_object_and_unparseable_files() {
        assert_eq!(parse_servers("{}").unwrap(), Vec::new());
        assert!(
            parse_servers("{not json")
                .unwrap_err()
                .contains("not valid JSON")
        );
        assert!(
            parse_servers("[]")
                .unwrap_err()
                .contains("not a JSON object")
        );
        assert!(parse_servers("").unwrap_err().contains("not valid JSON"));
    }

    #[test]
    fn missing_file_is_no_servers() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = servers_path(dir.path());
        assert_eq!(read_servers(&path).unwrap(), Vec::new());
        std::fs::write(&path, MIXED).unwrap();
        assert_eq!(read_servers(&path).unwrap().len(), 4);
    }
}
