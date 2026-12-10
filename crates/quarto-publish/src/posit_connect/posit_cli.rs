//! Access tokens for OAuth logins saved by the posit CLI
//! (`posit connect login`).
//!
//! `posit connect token --name <nickname>` prints the stored access
//! token without contacting the server. After the server refuses it,
//! `--refresh` gets a new one. Exit status 4 means the user must sign in
//! again. `q2 hub --connect` relies on the same contract
//! (`quarto_hub::connect::posit_token_source`). Plan:
//! `claude-notes/plans/2026-12-10-connect-posit-cli.md`.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The exit status with which `posit connect token` says the user must
/// sign in again: no stored OAuth credentials, or the server refused
/// them.
pub const LOGIN_REQUIRED_EXIT_CODE: i32 = 4;

/// How long one `posit connect token` run may take. `--refresh`
/// contacts the server, and a hung command must not hang the publish.
pub const TIMEOUT: Duration = Duration::from_secs(60);

/// Why there is no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PositTokenError {
    /// Exit status 4: the user must run `posit connect login` again.
    /// Carries what the command printed on stderr.
    LoginRequired(String),
    /// There is no `posit` command on `PATH`.
    NotInstalled,
    /// Anything else: a failed run, a timeout, empty output.
    Failed(String),
}

/// Something that hands out access tokens for saved OAuth logins.
/// Injected through [`super::CredentialEnvironment`], so tests never
/// run `posit`.
pub trait PositTokenSource: std::fmt::Debug + Send + Sync {
    /// The access token for the login saved as `nickname`; with
    /// `refresh`, a new one (the server refused the last).
    fn token(&self, nickname: &str, refresh: bool) -> Result<String, PositTokenError>;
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
}

impl PositTokenSource for PositCli {
    fn token(&self, nickname: &str, refresh: bool) -> Result<String, PositTokenError> {
        let mut command = Command::new(&self.program);
        command.args(token_args(nickname, refresh));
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

/// `connect token --name <nickname> [--refresh]`.
pub fn token_args(nickname: &str, refresh: bool) -> Vec<String> {
    let mut args: Vec<String> = ["connect", "token", "--name", nickname]
        .map(String::from)
        .to_vec();
    if refresh {
        args.push("--refresh".to_string());
    }
    args
}

/// Turn a finished run into a token or an error. `code` is `None` when
/// the process was killed by a signal. The command's message is kept
/// without its `Error: ` prefix, since q2 quotes it inside its own.
pub fn interpret(code: Option<i32>, stdout: &str, stderr: &str) -> Result<String, PositTokenError> {
    let said = stderr.trim();
    let said = said.strip_prefix("Error: ").unwrap_or(said).to_string();
    match code {
        Some(0) => {
            let token = stdout.trim();
            if token.is_empty() {
                Err(PositTokenError::Failed(
                    "`posit connect token` printed no token".to_string(),
                ))
            } else {
                Ok(token.to_string())
            }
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
    fn args_name_the_login_and_ask_for_a_refresh() {
        assert_eq!(
            token_args("prod", false),
            vec!["connect", "token", "--name", "prod"]
        );
        assert_eq!(
            token_args("prod", true),
            vec!["connect", "token", "--name", "prod", "--refresh"]
        );
    }

    #[test]
    fn success_is_the_trimmed_token() {
        assert_eq!(interpret(Some(0), "tok\n", ""), Ok("tok".to_string()));
        assert!(matches!(
            interpret(Some(0), "  \n", ""),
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
    fn a_missing_program_is_not_installed() {
        let cli = PositCli::with_program("q2-test-no-such-posit-command");
        assert_eq!(cli.token("prod", false), Err(PositTokenError::NotInstalled));
    }
}
