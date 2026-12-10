//! Servers saved by rsconnect-python (`rsconnect add`).
//!
//! rsconnect-python keeps them in `servers.json`, under a per-platform
//! config directory (`rsconnect/metadata.py`, `config_dirname`). q2
//! reads this file, never writes it, and uses only the entries that
//! hold a Posit Connect API key. Plan:
//! `claude-notes/plans/2026-12-09-connect-rsconnect-python-credentials.md`.
//!
//! The file is a JSON object keyed by nickname:
//!
//! ```json
//! { "prod": { "name": "prod", "url": "https://connect.example.com",
//!             "api_key": "…", "insecure": false, "ca_cert": null,
//!             "default": true } }
//! ```
//!
//! It also holds Connect Cloud, Snowflake, shinyapps.io and Connect
//! OAuth-login entries. rsconnect-python tells them apart by which keys
//! are present (`ServerStore.set`), and so does [`read_servers`].

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Setting this environment variable to any non-empty value stops q2
/// from reading rsconnect-python's servers.
pub const DISABLE_ENV: &str = "QUARTO_NO_RSCONNECT_PYTHON";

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

/// One usable entry: a Posit Connect server with an API key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsconnectServer {
    pub nickname: String,
    pub url: String,
    pub api_key: String,
    /// `insecure: true` (skip TLS verification). q2 does not apply it.
    pub insecure: bool,
    /// A `ca_cert` (PEM contents) is set. q2 does not apply it.
    pub has_ca_cert: bool,
    /// Marked as rsconnect-python's default server.
    pub default: bool,
}

/// A Connect entry with an OAuth login and no API key, which q2 cannot
/// use yet; kept so an error can name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OauthOnlyServer {
    pub nickname: String,
    pub url: String,
}

/// What [`read_servers`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RsconnectServers {
    /// Usable entries, sorted by nickname.
    pub servers: Vec<RsconnectServer>,
    /// OAuth-login Connect entries, sorted by nickname.
    pub oauth_only: Vec<OauthOnlyServer>,
}

/// Read rsconnect-python's `servers.json`. A missing file is no
/// servers. `Err` when the file exists but can't be read or isn't a
/// JSON object; the caller warns (Q-29-2) and goes on without it. An
/// entry with an unexpected shape is skipped on its own.
pub fn read_servers(path: &Path) -> Result<RsconnectServers, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RsconnectServers::default());
        }
        Err(e) => return Err(format!("could not read it: {e}")),
    };
    parse_servers(&text)
}

/// [`read_servers`] on the file's contents.
pub fn parse_servers(text: &str) -> Result<RsconnectServers, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("it is not valid JSON: {e}"))?;
    let Value::Object(entries) = value else {
        return Err("it is not a JSON object of saved servers".to_string());
    };
    let mut found = RsconnectServers::default();
    for (key, entry) in &entries {
        let Value::Object(entry) = entry else {
            continue;
        };
        classify(key, entry, &mut found);
    }
    found.servers.sort_by(|a, b| a.nickname.cmp(&b.nickname));
    found.oauth_only.sort_by(|a, b| a.nickname.cmp(&b.nickname));
    Ok(found)
}

/// Sort one entry into `found`, following the marker keys
/// `ServerStore.set` writes (Snowflake, then Connect Cloud, then an API
/// key, then an OAuth login; anything else is shinyapps.io).
fn classify(key: &str, entry: &Map<String, Value>, found: &mut RsconnectServers) {
    let string = |name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    let present = |name: &str| entry.get(name).is_some_and(|v| !v.is_null());
    if present("snowflake_connection_name") || present("connect_cloud_account_name") {
        return;
    }
    let Some(url) = string("url") else {
        return;
    };
    let nickname = string("name").unwrap_or(key).to_string();
    if let Some(api_key) = string("api_key") {
        found.servers.push(RsconnectServer {
            nickname,
            url: url.to_string(),
            api_key: api_key.to_string(),
            insecure: entry.get("insecure").and_then(Value::as_bool) == Some(true),
            has_ca_cert: string("ca_cert").is_some(),
            default: entry.get("default").and_then(Value::as_bool) == Some(true),
        });
    } else if string("oauth_client_id").is_some() {
        found.oauth_only.push(OauthOnlyServer {
            nickname,
            url: url.to_string(),
        });
    }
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
              "oauth_client_id": "cid", "insecure": false, "ca_cert": null},
      "shiny": {"name": "shiny", "url": "https://api.shinyapps.io",
                "account_name": "ann", "token": "t", "secret": "s"},
      "future": {"name": "future", "url": "https://f.example.com",
                 "api_key": "k-future", "some_new_field": [1, 2]},
      "broken": {"name": "broken", "url": 42, "api_key": "k"},
      "not-an-object": 7
    }"#;

    #[test]
    fn only_connect_api_key_entries_are_used() {
        let found = parse_servers(MIXED).unwrap();
        let names: Vec<&str> = found.servers.iter().map(|s| s.nickname.as_str()).collect();
        assert_eq!(names, vec!["dev", "future", "prod"]);
        let prod = &found.servers[2];
        assert_eq!(prod.url, "https://connect.example.com");
        assert_eq!(prod.api_key, "k-prod");
        assert!(prod.default && !prod.insecure && !prod.has_ca_cert);
        let dev = &found.servers[0];
        assert!(dev.insecure && dev.has_ca_cert && !dev.default);
        assert_eq!(
            found.oauth_only,
            vec![OauthOnlyServer {
                nickname: "sso".into(),
                url: "https://sso.example.com".into()
            }]
        );
    }

    #[test]
    fn empty_object_and_unparseable_files() {
        assert_eq!(parse_servers("{}").unwrap(), RsconnectServers::default());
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
        assert_eq!(read_servers(&path).unwrap(), RsconnectServers::default());
        std::fs::write(&path, MIXED).unwrap();
        assert_eq!(read_servers(&path).unwrap().servers.len(), 3);
    }
}
