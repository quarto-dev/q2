//! `PublishHost` — the side-effect surface providers receive.
//!
//! All UI, network, and process-spawn affordances that providers
//! need go through this trait. Keeping them here means:
//!
//! - Tests can inject a recording host instead of touching the
//!   network or opening browsers.
//! - A future WASM-bridged provider receives a browser-flavored
//!   host (`window.open`, `fetch`, modal prompts) without needing
//!   any other shape change.
//! - Process exec is *deliberately not* on this trait: native-only
//!   providers (gh-pages → `git`) call `Command` directly inside
//!   their impls. WASM providers naturally lack the affordance.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::sync::{Arc, Mutex};

use quarto_core::diagnostic_policy::DiagnosticPolicy;

use crate::types::{PublishEvent, PublishOutcome};

/// Side-effect surface for a provider.
#[async_trait]
pub trait PublishHost: Send + Sync {
    /// Emit a progress event. The native host renders these as
    /// human-readable lines (or NDJSON under `--json`); a future
    /// WASM host can pipe them into the UI.
    async fn emit(&self, event: PublishEvent);

    /// Open a URL in the user's browser. May fail or be a no-op
    /// (e.g. headless environments). Errors are non-fatal — the
    /// caller logs and proceeds.
    async fn open_url(&self, url: &str) -> Result<(), anyhow::Error>;

    /// Perform a GET against `url`, returning (status, body). Used
    /// by `verify` for the `.nojekyll` poll. Implementations may
    /// short-circuit network IO in tests.
    async fn http_get(&self, url: &str) -> Result<HttpResponse, anyhow::Error>;

    /// Perform an arbitrary HTTP request (API-shaped providers such as
    /// Posit Connect). Non-2xx statuses are **not** errors: they come
    /// back as an `Ok` response so the provider can map 401/404/409 to
    /// its own handling. `Err` means the request never completed
    /// (DNS, TLS, connection, reading the body).
    ///
    /// The default implementation refuses, so hosts that only exist to
    /// exercise `http_get`-based providers need not implement it.
    async fn http(&self, request: HttpRequest) -> Result<HttpResponse, anyhow::Error> {
        Err(anyhow::anyhow!(
            "this publish host does not support {} requests (to {})",
            request.method.as_str(),
            request.url
        ))
    }
}

/// Minimal HTTP response shape — providers don't need headers, just
/// status + body.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// True for a 2xx status.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Parse the body as JSON.
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, anyhow::Error> {
        serde_json::from_slice(&self.body)
            .map_err(|e| anyhow::anyhow!("invalid JSON in HTTP {} response: {e}", self.status))
    }
}

/// HTTP method for [`PublishHost::http`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Patch => "PATCH",
            HttpMethod::Delete => "DELETE",
        }
    }
}

/// Request body for [`PublishHost::http`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum HttpBody {
    /// No body.
    Empty,
    /// A JSON document (`Content-Type: application/json`).
    Json { value: serde_json::Value },
    /// In-memory bytes with an explicit content type.
    Bytes { content_type: String, data: Vec<u8> },
    /// A file streamed from disk with an explicit content type — for
    /// bundle uploads, which can be far larger than we want to hold
    /// in memory.
    File {
        content_type: String,
        path: std::path::PathBuf,
    },
}

/// Default cap on a response body read by [`PublishHost::http`].
pub const DEFAULT_MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;

/// A request for [`PublishHost::http`].
///
/// `Debug` redacts the values of credential-bearing headers
/// (`Authorization`, `X-Rsc-Authorization`, anything containing
/// `token` or `key`), so requests can be traced without leaking
/// secrets. Hosts must never log header values themselves.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: HttpBody,
    /// Responses larger than this are an error, not a truncation.
    pub max_response_bytes: u64,
}

impl HttpRequest {
    pub fn new(method: HttpMethod, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: HttpBody::Empty,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Get, url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Post, url)
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn json(mut self, value: serde_json::Value) -> Self {
        self.body = HttpBody::Json { value };
        self
    }

    pub fn body(mut self, body: HttpBody) -> Self {
        self.body = body;
        self
    }

    pub fn max_response_bytes(mut self, n: u64) -> Self {
        self.max_response_bytes = n;
        self
    }

    /// The value of header `name` (case-insensitive), if set.
    pub fn header_value(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Whether a header's value must be redacted from debug output.
fn is_sensitive_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "authorization"
        || n == "x-rsc-authorization"
        || n == "cookie"
        || n.contains("token")
        || n.contains("key")
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(k, v)| {
                let v = if is_sensitive_header(k) {
                    "<redacted>"
                } else {
                    v.as_str()
                };
                (k.as_str(), v)
            })
            .collect();
        let body = match &self.body {
            HttpBody::Empty => "empty".to_string(),
            HttpBody::Json { .. } => "json".to_string(),
            HttpBody::Bytes { content_type, data } => {
                format!("{} bytes of {content_type}", data.len())
            }
            HttpBody::File { content_type, path } => {
                format!("file {} ({content_type})", path.display())
            }
        };
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &headers)
            .field("body", &body)
            .field("max_response_bytes", &self.max_response_bytes)
            .finish()
    }
}

impl HttpResponse {
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Native (CLI) implementation of `PublishHost`.
///
/// Browser-open uses the platform default opener (`open`,
/// `xdg-open`, `cmd /c start`). HTTP via `ureq` (sync, leaner than
/// `reqwest`). Events go to stderr — human-readable by default,
/// NDJSON when `json_output` is set.
///
/// **Phase 0:** the HTTP and browser methods are minimal stubs that
/// return errors so the unimplemented providers don't accidentally
/// "succeed" by making a real network call. Phase 1 fleshes them
/// out alongside the gh-pages `verify` step.
pub struct NativeHost {
    json_output: bool,
    /// `--quiet`: drop events [`PublishEvent::hidden_by_quiet`] names.
    quiet: bool,
    /// The project's `diagnostics:` policy (`_quarto.yml`); coded
    /// diagnostics it turns off are dropped.
    policy: DiagnosticPolicy,
    /// Captured events for testing. None in production. Only events
    /// that pass the `quiet` / policy filters are captured.
    captured: Option<Arc<Mutex<Vec<PublishEvent>>>>,
}

impl NativeHost {
    pub fn new(json_output: bool) -> Self {
        Self {
            json_output,
            quiet: false,
            policy: DiagnosticPolicy::default(),
            captured: None,
        }
    }

    /// Hide progress events, notes and `info` diagnostics (`--quiet`).
    pub fn with_quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }

    /// Drop coded diagnostics that `policy` turns off.
    pub fn with_diagnostic_policy(mut self, policy: DiagnosticPolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Whether `event` reaches the user (and the recording, if any).
    pub fn should_emit(&self, event: &PublishEvent) -> bool {
        if self.quiet && event.hidden_by_quiet() {
            return false;
        }
        if let PublishEvent::Diagnostic { diagnostic } = event {
            let mut one = vec![diagnostic.clone()];
            self.policy.apply(&mut one);
            return !one.is_empty();
        }
        true
    }

    /// Build a host that records every emitted event into a shared
    /// vector. Returns the host plus the shared handle so a test
    /// can inspect what was emitted.
    pub fn recording() -> (Self, Arc<Mutex<Vec<PublishEvent>>>) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                captured: Some(captured.clone()),
                ..Self::new(false)
            },
            captured,
        )
    }

    pub fn json_output(&self) -> bool {
        self.json_output
    }

    /// Render an event to stderr. Pulled out so tests can pin the
    /// emitted shape without driving the trait.
    pub fn render_event(&self, event: &PublishEvent) -> String {
        if self.json_output {
            // A diagnostic uses the same JSON shape as `--json-errors`
            // elsewhere (`DiagnosticMessage::to_json`).
            if let PublishEvent::Diagnostic { diagnostic } = event {
                return serde_json::json!({
                    "kind": "diagnostic",
                    "diagnostic": diagnostic.to_json(),
                })
                .to_string();
            }
            // NDJSON: one JSON object per line, no trailing newline
            // (the caller adds one).
            serde_json::to_string(event).unwrap_or_else(|e| {
                format!(
                    "{{\"kind\":\"event-serialization-error\",\"error\":{}}}",
                    serde_json::to_string(&e.to_string()).unwrap()
                )
            })
        } else {
            human_event(event)
        }
    }

    /// Render the final outcome on stdout. Called by the top-level
    /// driver, not by providers.
    pub fn render_outcome(&self, outcome: &PublishOutcome) -> String {
        if self.json_output {
            serde_json::to_string(outcome).unwrap_or_else(|e| {
                format!(
                    "{{\"error\":{{\"code\":\"Q-PUBLISH-OTHER\",\"message\":{}}}}}",
                    serde_json::to_string(&e.to_string()).unwrap()
                )
            })
        } else {
            human_outcome(outcome)
        }
    }
}

#[async_trait]
impl PublishHost for NativeHost {
    async fn emit(&self, event: PublishEvent) {
        if !self.should_emit(&event) {
            return;
        }
        if let Some(captured) = &self.captured {
            captured.lock().unwrap().push(event.clone());
        }
        eprintln!("{}", self.render_event(&event));
    }

    async fn open_url(&self, url: &str) -> Result<(), anyhow::Error> {
        platform_open_url(url)
    }

    async fn http_get(&self, url: &str) -> Result<HttpResponse, anyhow::Error> {
        // The `.nojekyll` probe only needs a small body, but a 404
        // page can be a full HTML document; 1 MiB is ample for both.
        self.http(HttpRequest::get(url).max_response_bytes(1024 * 1024))
            .await
    }

    async fn http(&self, request: HttpRequest) -> Result<HttpResponse, anyhow::Error> {
        // ureq is sync; we're inside an `async fn` driven by
        // pollster, so the blocking call is fine — pulling in tokio +
        // reqwest would be much heavier for the handful of requests a
        // publish makes. The scoped thread keeps a slow request from
        // tying up the caller's stack frame (as before).
        std::thread::scope(|s| {
            s.spawn(|| native_http(&request))
                .join()
                .map_err(|_| anyhow::anyhow!("http request panicked"))?
        })
    }
}

/// Execute `request` with ureq. 4xx/5xx come back as `Ok` (ureq's
/// default turns them into `Err(StatusCode)`, which would hide the
/// status from providers; it also meant the gh-pages probe classified
/// a 5xx as a transient error rather than a failure).
fn native_http(request: &HttpRequest) -> Result<HttpResponse, anyhow::Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let url = request.url.as_str();

    macro_rules! with_headers {
        ($builder:expr) => {{
            let mut b = $builder;
            for (k, v) in &request.headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b
        }};
    }
    macro_rules! send_body {
        ($builder:expr) => {{
            let b = with_headers!($builder);
            match &request.body {
                HttpBody::Empty => b.send_empty(),
                HttpBody::Json { value } => b
                    .header("Content-Type", "application/json")
                    .send(serde_json::to_vec(value)?),
                HttpBody::Bytes { content_type, data } => {
                    b.header("Content-Type", content_type.as_str()).send(data)
                }
                HttpBody::File { content_type, path } => {
                    let file = std::fs::File::open(path).map_err(|e| {
                        anyhow::anyhow!("could not open {} for upload: {e}", path.display())
                    })?;
                    b.header("Content-Type", content_type.as_str()).send(file)
                }
            }
        }};
    }

    let result = match request.method {
        HttpMethod::Get | HttpMethod::Delete => {
            if request.body != HttpBody::Empty {
                return Err(anyhow::anyhow!(
                    "{} requests cannot carry a body",
                    request.method.as_str()
                ));
            }
            let b = match request.method {
                HttpMethod::Get => agent.get(url),
                _ => agent.delete(url),
            };
            with_headers!(b).call()
        }
        HttpMethod::Post => send_body!(agent.post(url)),
        HttpMethod::Put => send_body!(agent.put(url)),
        HttpMethod::Patch => send_body!(agent.patch(url)),
    };

    let resp = result.map_err(|e| anyhow::anyhow!("{} {url}: {e}", request.method.as_str()))?;
    let status: u16 = resp.status().into();
    let mut body = Vec::new();
    resp.into_body()
        .into_reader()
        .take(request.max_response_bytes + 1)
        .read_to_end(&mut body)?;
    if body.len() as u64 > request.max_response_bytes {
        return Err(anyhow::anyhow!(
            "{} {url}: response body exceeds {} bytes",
            request.method.as_str(),
            request.max_response_bytes
        ));
    }
    Ok(HttpResponse { status, body })
}

/// Open `url` in the platform's default browser.
fn platform_open_url(url: &str) -> Result<(), anyhow::Error> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = url;
        return Err(anyhow::anyhow!("no platform browser opener available"));
    }
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    {
        let status = cmd.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "browser opener exited non-zero (code {:?})",
                status.code()
            ))
        }
    }
}

fn human_event(event: &PublishEvent) -> String {
    use PublishEvent::*;
    match event {
        RenderStart => "Rendering for publish...".to_string(),
        RenderProgress { rendered, total } => {
            format!("Rendered {rendered} of {total}")
        }
        RenderComplete => "Render complete.".to_string(),
        PrepareStart { provider } => format!("Preparing {provider} publish..."),
        Plan { provider, actions } => {
            let mut s = format!("Plan for {provider}:\n");
            for a in actions {
                s.push_str("  - ");
                s.push_str(&human_action(a));
                s.push('\n');
            }
            // Trim trailing newline.
            s.trim_end().to_string()
        }
        CommitStart { provider } => format!("Committing {provider} publish..."),
        CommitComplete { provider } => format!("Committed {provider} publish."),
        DeployWaiting { url } => format!("Waiting for deploy to be live at {url}..."),
        DeployVerified { url } => format!("Deploy verified live at {url}."),
        Note { message } => message.clone(),
        Diagnostic { diagnostic } => {
            let style = quarto_util::output_style::get().stderr;
            let options = quarto_error_reporting::TextRenderOptions::default()
                .color(style.color)
                .hyperlinks(style.hyperlinks);
            diagnostic
                .to_text_with_options(None, &options)
                .trim_end()
                .to_string()
        }
    }
}

fn human_action(action: &crate::types::PublishAction) -> String {
    use crate::types::PublishAction::*;
    match action {
        Render { project_dir } => format!("Render {}", project_dir.display()),
        CreateRemoteBranch { branch } => format!("Create remote branch '{branch}'"),
        PushBranch {
            remote,
            branch,
            commit,
        } => format!("Push commit {commit} to {remote}/{branch}"),
        UploadFiles { count, bytes } => {
            format!("Upload {count} files ({bytes} bytes)")
        }
        WaitForDeploy { url, timeout_secs } => {
            format!("Wait up to {timeout_secs}s for deploy at {url}")
        }
        Note { message } => message.clone(),
    }
}

fn human_outcome(outcome: &PublishOutcome) -> String {
    let mut s = String::new();
    if outcome.dry_run {
        s.push_str(&format!(
            "Dry-run for {}: would have published.\n",
            outcome.provider
        ));
    } else {
        s.push_str(&format!("Published via {}.\n", outcome.provider));
    }
    if let Some(url) = &outcome.url {
        s.push_str(&format!("URL: {url}\n"));
    }
    if let Some(commit) = &outcome.summary.commit {
        s.push_str(&format!("Commit: {commit}\n"));
    }
    s.push_str(&format!(
        "Files: {} ({} bytes)\n",
        outcome.summary.file_count, outcome.summary.bytes
    ));
    if outcome.verified {
        s.push_str("Deploy verified live.\n");
    }
    s.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::*;
    use quarto_error_reporting::DiagnosticMessage;
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
    use quarto_source_map::{By, SourceInfo};

    fn info(code: &str) -> PublishEvent {
        PublishEvent::diagnostic(DiagnosticMessage::info(format!("info {code}")).with_code(code))
    }

    fn warning(code: &str) -> PublishEvent {
        PublishEvent::diagnostic(
            DiagnosticMessage::warning(format!("warning {code}")).with_code(code),
        )
    }

    /// The policy of `diagnostics: { <code>: off }`.
    fn policy_turning_off(code: &str) -> DiagnosticPolicy {
        let src = || SourceInfo::generated(By::programmatic_config());
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "diagnostics".into(),
                key_source: src(),
                value: ConfigValue::new_map(
                    vec![ConfigMapEntry {
                        key: code.into(),
                        key_source: src(),
                        value: ConfigValue::new_string("off", src()),
                    }],
                    src(),
                ),
            }],
            src(),
        );
        let (policy, problems) = DiagnosticPolicy::from_metadata(&meta);
        assert!(problems.is_empty(), "{problems:?}");
        policy
    }

    #[test]
    fn quiet_hides_progress_notes_and_info_but_not_warnings() {
        let host = NativeHost::new(false).with_quiet(true);
        assert!(!host.should_emit(&PublishEvent::RenderStart));
        assert!(!host.should_emit(&PublishEvent::Note {
            message: "m".into()
        }));
        assert!(!host.should_emit(&info("Q-29-1")));
        assert!(host.should_emit(&warning("Q-29-999")));
        let loud = NativeHost::new(false);
        assert!(loud.should_emit(&PublishEvent::RenderStart));
        assert!(loud.should_emit(&info("Q-29-1")));
    }

    #[test]
    fn the_diagnostics_policy_drops_codes_it_turns_off() {
        let host = NativeHost::new(false).with_diagnostic_policy(policy_turning_off("Q-29-1"));
        assert!(!host.should_emit(&info("Q-29-1")));
        assert!(host.should_emit(&warning("Q-29-999")));
        assert!(host.should_emit(&PublishEvent::RenderStart));
        // Errors are never suppressed.
        let error = PublishEvent::diagnostic(DiagnosticMessage::error("e").with_code("Q-29-1"));
        assert!(host.should_emit(&error));
    }

    #[test]
    fn recording_captures_only_what_is_emitted() {
        let (host, captured) = NativeHost::recording();
        let host = host.with_quiet(true);
        pollster::block_on(host.emit(info("Q-29-1")));
        pollster::block_on(host.emit(warning("Q-29-999")));
        let codes: Vec<_> = captured
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                PublishEvent::Diagnostic { diagnostic } => diagnostic.code.clone(),
                _ => None,
            })
            .collect();
        assert_eq!(codes, vec!["Q-29-999"]);
    }

    #[test]
    fn diagnostics_render_as_text_and_as_ndjson() {
        let event = info("Q-29-1");
        let text = NativeHost::new(false).render_event(&event);
        assert!(text.contains("info Q-29-1"), "{text}");
        assert!(text.contains("Q-29-1"), "{text}");
        let line = NativeHost::new(true).render_event(&event);
        assert!(!line.contains('\n'));
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["kind"], "diagnostic");
        assert_eq!(v["diagnostic"]["kind"], "info");
        assert_eq!(v["diagnostic"]["code"], "Q-29-1");
    }

    #[test]
    fn render_event_in_json_mode_emits_one_line_of_ndjson() {
        let host = NativeHost::new(true);
        let line = host.render_event(&PublishEvent::RenderProgress {
            rendered: 3,
            total: 10,
        });
        assert!(!line.contains('\n'), "got {line}");
        let parsed: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["kind"], "render-progress");
        assert_eq!(parsed["rendered"], 3);
        assert_eq!(parsed["total"], 10);
    }

    #[test]
    fn render_event_in_human_mode_emits_human_text() {
        let host = NativeHost::new(false);
        let line = host.render_event(&PublishEvent::RenderProgress {
            rendered: 3,
            total: 10,
        });
        assert_eq!(line, "Rendered 3 of 10");
    }

    #[test]
    fn render_outcome_in_json_mode_serializes_outcome() {
        let host = NativeHost::new(true);
        let outcome = PublishOutcome {
            provider: "gh-pages".into(),
            record: None,
            url: Some("https://example.com/".parse().unwrap()),
            admin_url: None,
            summary: PublishSummary {
                commit: Some("abc123".into()),
                deploy_id: None,
                file_count: 5,
                bytes: 1024,
            },
            verified: true,
            dry_run: false,
        };
        let line = host.render_outcome(&outcome);
        let parsed: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["provider"], "gh-pages");
        assert_eq!(parsed["url"], "https://example.com/");
        assert_eq!(parsed["summary"]["commit"], "abc123");
        assert_eq!(parsed["summary"]["file_count"], 5);
        assert_eq!(parsed["summary"]["bytes"], 1024);
        assert_eq!(parsed["verified"], true);
        assert_eq!(parsed["dry_run"], false);
    }

    #[test]
    fn render_outcome_in_human_mode_includes_url_and_commit() {
        let host = NativeHost::new(false);
        let outcome = PublishOutcome {
            provider: "gh-pages".into(),
            record: None,
            url: Some("https://example.com/".parse().unwrap()),
            admin_url: None,
            summary: PublishSummary {
                commit: Some("abc123".into()),
                deploy_id: None,
                file_count: 5,
                bytes: 1024,
            },
            verified: true,
            dry_run: false,
        };
        let text = host.render_outcome(&outcome);
        assert!(text.contains("Published via gh-pages"));
        assert!(text.contains("https://example.com/"));
        assert!(text.contains("abc123"));
        assert!(text.contains("5"));
        assert!(text.contains("1024"));
        assert!(text.contains("Deploy verified live"));
    }

    #[test]
    fn dry_run_outcome_says_dry_run() {
        let host = NativeHost::new(false);
        let outcome = PublishOutcome::dry_run(
            "gh-pages",
            PublishSummary {
                commit: Some("abc123".into()),
                deploy_id: None,
                file_count: 5,
                bytes: 1024,
            },
            None,
        );
        let text = host.render_outcome(&outcome);
        assert!(text.contains("Dry-run for gh-pages"));
    }

    #[test]
    fn recording_host_captures_emitted_events() {
        let (host, captured) = NativeHost::recording();
        // Run async via pollster.
        pollster::block_on(async {
            host.emit(PublishEvent::RenderStart).await;
            host.emit(PublishEvent::RenderComplete).await;
        });
        let events = captured.lock().unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(events[0], PublishEvent::RenderStart));
        assert!(matches!(events[1], PublishEvent::RenderComplete));
    }

    #[test]
    fn http_request_debug_redacts_credentials() {
        let req = HttpRequest::get("https://connect.example/__api__/v1/user")
            .header("Authorization", "Key s3cret")
            .header("X-Api-Token", "t0ken")
            .header("Accept", "application/json");
        let dbg = format!("{req:?}");
        assert!(!dbg.contains("s3cret"), "{dbg}");
        assert!(!dbg.contains("t0ken"), "{dbg}");
        assert!(dbg.contains("application/json"), "{dbg}");
        assert!(dbg.contains("<redacted>"), "{dbg}");
    }

    #[test]
    fn default_http_impl_refuses() {
        struct GetOnly;
        #[async_trait]
        impl PublishHost for GetOnly {
            async fn emit(&self, _event: PublishEvent) {}
            async fn open_url(&self, _url: &str) -> Result<(), anyhow::Error> {
                Ok(())
            }
            async fn http_get(&self, _url: &str) -> Result<HttpResponse, anyhow::Error> {
                unreachable!()
            }
        }
        let err = pollster::block_on(GetOnly.http(HttpRequest::post("https://x/"))).unwrap_err();
        assert!(err.to_string().contains("does not support POST"), "{err}");
    }

    /// One-shot HTTP/1.1 server on loopback: captures the raw request
    /// and replies with `status` + `body`. Portable (plain TCP).
    fn one_shot_server(
        status: u16,
        body: &'static str,
    ) -> (String, std::thread::JoinHandle<String>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            // Read headers, then Content-Length bytes of body.
            loop {
                let n = stream.read(&mut chunk).unwrap();
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(idx) = text.find("\r\n\r\n") {
                    let len = text[..idx]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if buf.len() >= idx + 4 + len || n == 0 {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&buf).to_string()
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn native_http_posts_json_with_headers() {
        let (base, server) = one_shot_server(200, r#"{"ok":true}"#);
        let host = NativeHost::new(false);
        let req = HttpRequest::post(format!("{base}/__api__/v1/content"))
            .header("Authorization", "Key abc")
            .json(serde_json::json!({"name": "site"}));
        let resp = pollster::block_on(host.http(req)).unwrap();
        assert!(resp.is_success());
        let v: serde_json::Value = resp.json().unwrap();
        assert_eq!(v["ok"], true);
        let raw = server.join().unwrap();
        assert!(raw.starts_with("POST /__api__/v1/content "), "{raw}");
        assert!(raw.contains("authorization: Key abc") || raw.contains("Authorization: Key abc"));
        assert!(
            raw.to_ascii_lowercase()
                .contains("content-type: application/json")
        );
        assert!(raw.ends_with(r#"{"name":"site"}"#), "{raw}");
    }

    #[test]
    fn native_http_returns_error_statuses_as_ok() {
        let (base, server) = one_shot_server(404, "nope");
        let host = NativeHost::new(false);
        let resp = pollster::block_on(host.http_get(&format!("{base}/missing"))).unwrap();
        assert_eq!(resp.status, 404);
        assert!(!resp.is_success());
        assert_eq!(resp.body_text(), "nope");
        server.join().unwrap();
    }

    #[test]
    fn native_http_streams_file_body() {
        let (base, server) = one_shot_server(200, "{}");
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("bundle.tar.gz");
        std::fs::write(&path, b"BUNDLEBYTES").unwrap();
        let host = NativeHost::new(false);
        let req = HttpRequest::post(format!("{base}/bundles")).body(HttpBody::File {
            content_type: "application/gzip".into(),
            path,
        });
        pollster::block_on(host.http(req)).unwrap();
        let raw = server.join().unwrap();
        assert!(
            raw.to_ascii_lowercase()
                .contains("content-type: application/gzip")
        );
        assert!(raw.ends_with("BUNDLEBYTES"), "{raw}");
    }

    #[test]
    fn native_http_rejects_oversized_response() {
        let (base, server) = one_shot_server(200, "0123456789");
        let host = NativeHost::new(false);
        let err = pollster::block_on(
            host.http(HttpRequest::get(format!("{base}/")).max_response_bytes(4)),
        )
        .unwrap_err();
        assert!(err.to_string().contains("exceeds 4 bytes"), "{err}");
        server.join().unwrap();
    }
}
