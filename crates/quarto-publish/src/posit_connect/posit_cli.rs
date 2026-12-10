//! Access tokens from the posit CLI's login (`posit connect login`).
//!
//! q2 asks the CLI, never its files: `posit connect token --format json`
//! prints `{"access_token", "token_type", "server"}` for the CLI's
//! default server, or with `--server <url>` for that one (with or
//! without a trailing slash). It prints the stored token without
//! contacting the server. After the server refuses it, `--refresh` gets
//! a new one. Exit status 4 means there is no login to use: none saved
//! for that server, or the server refused it. `q2 hub --connect`
//! relies on the same command (`quarto_hub::connect::posit_token_source`).
//! Plan: `claude-notes/plans/2026-12-10-connect-posit-cli.md`.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;

/// Setting this environment variable to any non-empty value stops q2
/// from running `posit`.
pub const DISABLE_ENV: &str = "QUARTO_NO_POSIT_CLI";

/// The exit status with which `posit connect token` says there is no
/// login to use: none saved for the server, or the server refused it.
pub const LOGIN_REQUIRED_EXIT_CODE: i32 = 4;

/// How long one `posit connect token` run may take. `--refresh`
/// contacts the server, and a hung command must not hang the publish.
pub const TIMEOUT: Duration = Duration::from_secs(60);

/// A token the CLI printed.
#[derive(Clone, PartialEq, Eq)]
pub struct PositToken {
    /// The bearer token.
    pub access_token: String,
    /// The server it is for, as the CLI reports it.
    pub server: String,
}

impl std::fmt::Debug for PositToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PositToken")
            .field("access_token", &"<redacted>")
            .field("server", &self.server)
            .finish()
    }
}

/// Why there is no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PositTokenError {
    /// Exit status 4: no login for the server, or the server refused it.
    /// Carries what the command said.
    LoginRequired(String),
    /// There is no `posit` command on `PATH`.
    NotInstalled,
    /// Anything else: a failed run, a timeout, output q2 can't read.
    Failed(String),
}

/// Something that hands out access tokens for the posit CLI's logins.
/// Injected through [`super::CredentialEnvironment`], so tests never
/// run `posit`.
pub trait PositTokenSource: std::fmt::Debug + Send + Sync {
    /// The token for `server`, or for the CLI's default server when
    /// `None`; with `refresh`, a new one (the server refused the last).
    fn token(&self, server: Option<&str>, refresh: bool) -> Result<PositToken, PositTokenError>;
}

/// Runs `posit connect token`.
#[derive(Debug, Clone)]
pub struct PositCli {
    program: String,
    timeout: Duration,
}

impl Default for PositCli {
    fn default() -> Self {
        Self {
            program: "posit".to_string(),
            timeout: TIMEOUT,
        }
    }
}

impl PositCli {
    /// Run `program` instead of `posit` (tests).
    pub fn with_program(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            ..Self::default()
        }
    }

    /// `None` when [`DISABLE_ENV`] is set.
    pub fn from_process() -> Option<Self> {
        let disabled = std::env::var(DISABLE_ENV).is_ok_and(|v| !v.is_empty());
        (!disabled).then(Self::default)
    }
}

impl PositTokenSource for PositCli {
    fn token(&self, server: Option<&str>, refresh: bool) -> Result<PositToken, PositTokenError> {
        with_each_spelling(server, |server| self.run(server, refresh))
    }
}

/// `posit connect token --server` matches the saved URL exactly, so
/// `https://c.example/` misses a login saved as `https://c.example`
/// (posit 0.3.0). Ask with the URL as given, then with the trailing
/// slash added or dropped when the first answer is "no login". When
/// both say so, the first answer is the one returned: a refresh asks
/// with the CLI's own spelling first (the `server` it reported), so its
/// answer is the one about the saved login, such as "rejected the
/// stored OAuth credentials". `q2 hub`'s `posit_token_source` also
/// tries both spellings.
pub fn with_each_spelling(
    server: Option<&str>,
    mut ask: impl FnMut(Option<&str>) -> Result<PositToken, PositTokenError>,
) -> Result<PositToken, PositTokenError> {
    let Some(server) = server else {
        return ask(None);
    };
    let other = match server.strip_suffix('/') {
        Some(bare) => bare.to_string(),
        None => format!("{server}/"),
    };
    match ask(Some(server)) {
        Err(PositTokenError::LoginRequired(said)) => match ask(Some(&other)) {
            Err(PositTokenError::LoginRequired(_)) => Err(PositTokenError::LoginRequired(said)),
            other_answer => other_answer,
        },
        answer => answer,
    }
}

impl PositCli {
    /// One run of `posit connect token`.
    fn run(&self, server: Option<&str>, refresh: bool) -> Result<PositToken, PositTokenError> {
        let mut command = Command::new(&self.program);
        command.args(token_args(server, refresh));
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(PositTokenError::NotInstalled);
            }
            Err(e) => {
                return Err(PositTokenError::Failed(format!(
                    "could not run `{}`: {e}",
                    self.program
                )));
            }
        };
        // Read both pipes on their own threads so a chatty command
        // can't fill one and block.
        let read_all = |pipe: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(mut pipe) = pipe {
                    let _ = pipe.read_to_end(&mut bytes);
                }
                String::from_utf8_lossy(&bytes).into_owned()
            })
        };
        let stdout = read_all(child.stdout.take().map(|p| Box::new(p) as _));
        let stderr = read_all(child.stderr.take().map(|p| Box::new(p) as _));
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() >= self.timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(PositTokenError::Failed(format!(
                        "`{} connect token` did not finish within {} seconds",
                        self.program,
                        self.timeout.as_secs()
                    )));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(PositTokenError::Failed(e.to_string())),
            }
        };
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        interpret(status.code(), &stdout, &stderr)
    }
}

/// `connect token --format json [--server <server>] [--refresh]`.
pub fn token_args(server: Option<&str>, refresh: bool) -> Vec<String> {
    let mut args: Vec<String> = ["connect", "token", "--format", "json"]
        .map(String::from)
        .to_vec();
    if let Some(server) = server {
        args.extend(["--server".to_string(), server.to_string()]);
    }
    if refresh {
        args.push("--refresh".to_string());
    }
    args
}

#[derive(Deserialize)]
struct TokenJson {
    access_token: String,
    server: String,
}

/// Turn a finished run into a token or an error. `code` is `None` when
/// the process was killed by a signal. The command's message is kept
/// without its `Error: ` prefix, since q2 quotes it inside its own.
pub fn interpret(
    code: Option<i32>,
    stdout: &str,
    stderr: &str,
) -> Result<PositToken, PositTokenError> {
    let said = stderr.trim();
    let said = said.strip_prefix("Error: ").unwrap_or(said).to_string();
    match code {
        Some(0) => {
            let parsed: TokenJson = serde_json::from_str(stdout.trim()).map_err(|e| {
                PositTokenError::Failed(format!(
                    "`posit connect token --format json` printed something q2 can't read: {e}"
                ))
            })?;
            if parsed.access_token.is_empty() || parsed.server.is_empty() {
                return Err(PositTokenError::Failed(
                    "`posit connect token` printed no token".to_string(),
                ));
            }
            Ok(PositToken {
                access_token: parsed.access_token,
                server: parsed.server,
            })
        }
        Some(LOGIN_REQUIRED_EXIT_CODE) => Err(PositTokenError::LoginRequired(said)),
        Some(code) => Err(PositTokenError::Failed(if said.is_empty() {
            format!("`posit connect token` exited with status {code}")
        } else {
            said
        })),
        None => Err(PositTokenError::Failed(
            "`posit connect token` was killed by a signal".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_ask_for_json_and_name_the_server_and_a_refresh() {
        assert_eq!(
            token_args(None, false),
            vec!["connect", "token", "--format", "json"]
        );
        assert_eq!(
            token_args(Some("https://c.example/"), true),
            vec![
                "connect",
                "token",
                "--format",
                "json",
                "--server",
                "https://c.example/",
                "--refresh"
            ]
        );
    }

    #[test]
    fn success_is_the_token_and_its_server() {
        let out =
            r#"{"access_token": "tok", "token_type": "Bearer", "server": "https://c.example/"}"#;
        assert_eq!(
            interpret(Some(0), &format!("{out}\n"), ""),
            Ok(PositToken {
                access_token: "tok".into(),
                server: "https://c.example/".into(),
            })
        );
        assert!(matches!(
            interpret(Some(0), "tok\n", ""),
            Err(PositTokenError::Failed(m)) if m.contains("can't read")
        ));
        assert!(matches!(
            interpret(
                Some(0),
                r#"{"access_token": "", "server": "https://c/"}"#,
                ""
            ),
            Err(PositTokenError::Failed(_))
        ));
    }

    #[test]
    fn exit_four_means_sign_in_again() {
        assert_eq!(
            interpret(Some(4), "", "Error: Run 'posit connect login'.\n"),
            Err(PositTokenError::LoginRequired(
                "Run 'posit connect login'.".to_string()
            ))
        );
    }

    #[test]
    fn other_failures_carry_what_the_command_said() {
        assert_eq!(
            interpret(Some(1), "", "Error: server unreachable\n"),
            Err(PositTokenError::Failed("server unreachable".to_string()))
        );
        assert!(matches!(
            interpret(Some(1), "", ""),
            Err(PositTokenError::Failed(m)) if m.contains("status 1")
        ));
        assert!(matches!(
            interpret(None, "", ""),
            Err(PositTokenError::Failed(_))
        ));
    }

    #[test]
    fn a_server_is_asked_for_with_and_without_its_trailing_slash() {
        let found = |at: &'static str| {
            move |server: Option<&str>| match server {
                Some(s) if s == at => Ok(PositToken {
                    access_token: "tok".into(),
                    server: at.into(),
                }),
                other => Err(PositTokenError::LoginRequired(format!(
                    "none for {other:?}"
                ))),
            }
        };
        let mut asked = Vec::new();
        let answer = with_each_spelling(Some("https://c.example/"), |s| {
            asked.push(s.map(str::to_string));
            found("https://c.example")(s)
        });
        assert_eq!(answer.unwrap().server, "https://c.example");
        assert_eq!(
            asked,
            vec![
                Some("https://c.example/".to_string()),
                Some("https://c.example".to_string())
            ]
        );
        // Found at once: asked once.
        let mut calls = 0;
        with_each_spelling(Some("https://c.example/"), |s| {
            calls += 1;
            found("https://c.example/")(s)
        })
        .unwrap();
        assert_eq!(calls, 1);
        // Neither: the first answer.
        assert_eq!(
            with_each_spelling(Some("https://c.example"), found("https://x/")),
            Err(PositTokenError::LoginRequired(
                "none for Some(\"https://c.example\")".into()
            ))
        );
        // Other errors are not retried.
        let mut calls = 0;
        let answer = with_each_spelling(Some("https://c.example"), |_| {
            calls += 1;
            Err(PositTokenError::Failed("boom".into()))
        });
        assert_eq!(
            (answer, calls),
            (Err(PositTokenError::Failed("boom".into())), 1)
        );
        // No server: asked once, for the default.
        let mut asked = Vec::new();
        let _ = with_each_spelling(None, |s| {
            asked.push(s.map(str::to_string));
            found("https://c.example/")(s)
        });
        assert_eq!(asked, vec![None]);
    }

    #[test]
    fn a_missing_program_is_not_installed() {
        let cli = PositCli::with_program("q2-test-no-such-posit-command");
        assert_eq!(cli.token(None, false), Err(PositTokenError::NotInstalled));
    }
}
