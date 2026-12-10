//! Coded diagnostics for `q2 publish` (the `Q-29` "publish" subsystem).
//!
//! Each code has a catalog entry in
//! `crates/quarto-error-catalog/error_catalog.json` and a page under
//! `docs/errors/publish/`. Providers emit these through
//! [`crate::types::PublishEvent::Diagnostic`]. The native host drops
//! the ones the project's `diagnostics:` policy (in `_quarto.yml`)
//! turns off, and `--quiet` hides the `info` ones.

use std::path::Path;

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

/// Q-29-1 (info): the publish uses a Posit Connect API key or OAuth
/// login saved by the posit CLI (`posit connect add`, `posit connect
/// login`) or rsconnect-python, which share one store.
pub const POSIT_CLI_CREDENTIAL: &str = "Q-29-1";
/// Q-29-2 (warning): the posit CLI's `servers.json` could not be read,
/// so its saved servers were ignored.
pub const POSIT_CLI_UNREADABLE: &str = "Q-29-2";
/// Q-29-3 (warning): the posit CLI server entry in use has TLS settings
/// (`insecure`, `ca_cert`) that q2 does not apply.
pub const POSIT_CLI_TLS_IGNORED: &str = "Q-29-3";

/// Q-29-1. `login`: an OAuth login rather than an API key.
pub fn posit_cli_credential(nickname: &str, server: &str, login: bool) -> DiagnosticMessage {
    let what = if login { "OAuth login" } else { "API key" };
    DiagnosticMessageBuilder::info("Using Posit Connect credentials saved by the posit CLI")
        .with_code(POSIT_CLI_CREDENTIAL)
        .problem(format!(
            "Publishing to {server} with the {what} the posit CLI saved as `{nickname}`."
        ))
        .build()
}

/// Q-29-2.
pub fn posit_cli_unreadable(path: &Path, reason: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning("The posit CLI's server list could not be read")
        .with_code(POSIT_CLI_UNREADABLE)
        .problem(format!(
            "`{}` could not be read, so the servers saved in it were ignored.",
            path.display()
        ))
        .add_detail(reason.to_string())
        .build()
}

/// Q-29-3. `settings` names the ignored settings, e.g. `insecure`.
pub fn posit_cli_tls_ignored(nickname: &str, settings: &[&str]) -> DiagnosticMessage {
    let list = settings
        .iter()
        .map(|s| format!("`{s}`"))
        .collect::<Vec<_>>()
        .join(" and ");
    DiagnosticMessageBuilder::warning("TLS settings saved by the posit CLI are ignored")
        .with_code(POSIT_CLI_TLS_IGNORED)
        .problem(format!(
            "The posit CLI server `{nickname}` sets {list}, which q2 does not apply."
        ))
        .add_hint("If the connection fails a TLS check, install the server's CA certificate in the system trust store?")
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_error_reporting::DiagnosticKind;

    #[test]
    fn codes_and_severities() {
        let d = posit_cli_credential("prod", "https://c.example/", false);
        assert_eq!(d.code.as_deref(), Some("Q-29-1"));
        assert_eq!(d.kind, DiagnosticKind::Info);
        assert!(d.to_text(None).contains("API key"));
        let d = posit_cli_credential("sso", "https://c.example/", true);
        assert!(d.to_text(None).contains("OAuth login"));

        let d = posit_cli_unreadable(Path::new("servers.json"), "bad json");
        assert_eq!(d.code.as_deref(), Some("Q-29-2"));
        assert_eq!(d.kind, DiagnosticKind::Warning);

        let d = posit_cli_tls_ignored("prod", &["insecure", "ca_cert"]);
        assert_eq!(d.code.as_deref(), Some("Q-29-3"));
        assert_eq!(d.kind, DiagnosticKind::Warning);
        let text = d.to_text(None);
        assert!(text.contains("`insecure` and `ca_cert`"), "{text}");
    }
}
