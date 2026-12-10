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

/// Q-29-1 (info): the publish uses a Posit Connect API key saved by
/// rsconnect-python (`rsconnect add`).
pub const RSCONNECT_PYTHON_CREDENTIAL: &str = "Q-29-1";
/// Q-29-2 (warning): rsconnect-python's `servers.json` could not be
/// read, so its saved servers were ignored.
pub const RSCONNECT_PYTHON_UNREADABLE: &str = "Q-29-2";
/// Q-29-3 (warning): the rsconnect-python server entry in use has TLS
/// settings (`insecure`, `ca_cert`) that q2 does not apply.
pub const RSCONNECT_PYTHON_TLS_IGNORED: &str = "Q-29-3";

/// Q-29-1.
pub fn rsconnect_python_credential(nickname: &str, server: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::info("Using Posit Connect credentials saved by rsconnect-python")
        .with_code(RSCONNECT_PYTHON_CREDENTIAL)
        .problem(format!(
            "Publishing to {server} with the API key rsconnect-python saved as `{nickname}`."
        ))
        .build()
}

/// Q-29-2.
pub fn rsconnect_python_unreadable(path: &Path, reason: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning("rsconnect-python's server list could not be read")
        .with_code(RSCONNECT_PYTHON_UNREADABLE)
        .problem(format!(
            "`{}` could not be read, so the servers saved in it were ignored.",
            path.display()
        ))
        .add_detail(reason.to_string())
        .build()
}

/// Q-29-3. `settings` names the ignored settings, e.g. `insecure`.
pub fn rsconnect_python_tls_ignored(nickname: &str, settings: &[&str]) -> DiagnosticMessage {
    let list = settings
        .iter()
        .map(|s| format!("`{s}`"))
        .collect::<Vec<_>>()
        .join(" and ");
    DiagnosticMessageBuilder::warning("TLS settings saved by rsconnect-python are ignored")
        .with_code(RSCONNECT_PYTHON_TLS_IGNORED)
        .problem(format!(
            "The rsconnect-python server `{nickname}` sets {list}, which q2 does not apply."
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
        let d = rsconnect_python_credential("prod", "https://c.example/");
        assert_eq!(d.code.as_deref(), Some("Q-29-1"));
        assert_eq!(d.kind, DiagnosticKind::Info);

        let d = rsconnect_python_unreadable(Path::new("servers.json"), "bad json");
        assert_eq!(d.code.as_deref(), Some("Q-29-2"));
        assert_eq!(d.kind, DiagnosticKind::Warning);

        let d = rsconnect_python_tls_ignored("prod", &["insecure", "ca_cert"]);
        assert_eq!(d.code.as_deref(), Some("Q-29-3"));
        assert_eq!(d.kind, DiagnosticKind::Warning);
        let text = d.to_text(None);
        assert!(text.contains("`insecure` and `ca_cert`"), "{text}");
    }
}
