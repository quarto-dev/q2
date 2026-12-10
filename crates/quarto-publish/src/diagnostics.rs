//! Coded diagnostics for `q2 publish` (the `Q-29` "publish" subsystem).
//!
//! Each code has a catalog entry in
//! `crates/quarto-error-catalog/error_catalog.json` and a page under
//! `docs/errors/publish/`. Providers emit these through
//! [`crate::types::PublishEvent::Diagnostic`]. The native host drops
//! the ones the project's `diagnostics:` policy (in `_quarto.yml`)
//! turns off, and `--quiet` hides the `info` ones.

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

/// Q-29-1 (info): the publish uses the posit CLI's login (`posit
/// connect login`), through `posit connect token`.
pub const POSIT_CLI_CREDENTIAL: &str = "Q-29-1";

/// Q-29-1.
pub fn posit_cli_credential(server: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::info("Using the posit CLI's Posit Connect login")
        .with_code(POSIT_CLI_CREDENTIAL)
        .problem(format!(
            "Publishing to {server} with the login the posit CLI keeps for it."
        ))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_error_reporting::DiagnosticKind;

    #[test]
    fn code_and_severity() {
        let d = posit_cli_credential("https://c.example/");
        assert_eq!(d.code.as_deref(), Some("Q-29-1"));
        assert_eq!(d.kind, DiagnosticKind::Info);
        assert!(d.to_text(None).contains("https://c.example/"));
    }
}
