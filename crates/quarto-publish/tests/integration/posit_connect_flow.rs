//! End-to-end Posit Connect publish flow against a fake Connect.
//!
//! `FakeConnect` is a `PublishHost` whose `http` answers the Connect
//! API from an in-memory model (content items, bundles, tasks) and
//! records every request. The flow runs through `execute()`, so CLI-level
//! sequencing (authorize → record → prepare → commit) is covered too.

use std::collections::VecDeque;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use quarto_publish::host::{HttpBody, HttpRequest, HttpResponse, PublishHost};
use quarto_publish::posit_connect::posit_cli::{PositTokenError, PositTokenSource};
use quarto_publish::posit_connect::{CredentialEnvironment, PositConnectProvider};
use quarto_publish::renderer::{PublishRenderFlags, PublishRenderer, SourceInput, SourceInventory};
use quarto_publish::types::{
    PublishError, PublishEvent, PublishFiles, PublishInput, PublishKind, PublishOutcome, PublishUx,
};
use quarto_publish::{ExecuteArgs, ProviderRegistry, execute};

const SERVER: &str = "https://connect.example/";
const KEY: &str = "sekrit-key";

// ── fake Connect ────────────────────────────────────────────────────

#[derive(Default)]
struct FakeState {
    /// "METHOD path" of every request, in order.
    log: Vec<String>,
    /// Authorization header of every request.
    auth: Vec<Option<String>>,
    /// Existing content guids.
    content: Vec<String>,
    /// How many `POST content` attempts answer 409 before succeeding.
    name_conflicts: usize,
    /// Names tried on `POST content`.
    names: Vec<String>,
    /// Bytes of each uploaded bundle.
    bundles: Vec<Vec<u8>>,
    /// Task polls to answer, in order.
    task_polls: VecDeque<serde_json::Value>,
    user_role: String,
    /// Authorization headers `GET user` accepts; empty means only
    /// `Key {KEY}`.
    accepted_auth: Vec<String>,
    events: Vec<PublishEvent>,
    opened: Vec<String>,
}

#[derive(Clone)]
struct FakeConnect(Arc<Mutex<FakeState>>);

impl FakeConnect {
    fn new() -> Self {
        let state = FakeState {
            user_role: "publisher".into(),
            task_polls: VecDeque::from([
                serde_json::json!({"output": ["Building static content...", "Deploying"], "finished": false, "last": 2}),
                serde_json::json!({"output": ["Done."], "finished": true, "code": 0, "last": 3}),
            ]),
            ..Default::default()
        };
        Self(Arc::new(Mutex::new(state)))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.0.lock().unwrap()
    }

    fn requests(&self) -> Vec<String> {
        self.state().log.clone()
    }

    /// Codes of the diagnostics emitted, in order.
    fn diagnostic_codes(&self) -> Vec<String> {
        self.state()
            .events
            .iter()
            .filter_map(|e| match e {
                PublishEvent::Diagnostic { diagnostic } => diagnostic.code.clone(),
                _ => None,
            })
            .collect()
    }

    fn notes(&self) -> Vec<String> {
        self.state()
            .events
            .iter()
            .filter_map(|e| match e {
                PublishEvent::Note { message } => Some(message.clone()),
                _ => None,
            })
            .collect()
    }
}

fn json(status: u16, v: serde_json::Value) -> HttpResponse {
    HttpResponse {
        status,
        body: serde_json::to_vec(&v).unwrap(),
    }
}

fn content_json(guid: &str) -> serde_json::Value {
    serde_json::json!({
        "guid": guid,
        "title": "Old title",
        "content_url": format!("{SERVER}content/{guid}/"),
        "dashboard_url": format!("{SERVER}connect/#/apps/{guid}"),
    })
}

#[async_trait]
impl PublishHost for FakeConnect {
    async fn emit(&self, event: PublishEvent) {
        self.state().events.push(event);
    }
    async fn open_url(&self, url: &str) -> Result<(), anyhow::Error> {
        self.state().opened.push(url.to_string());
        Ok(())
    }
    async fn http_get(&self, _url: &str) -> Result<HttpResponse, anyhow::Error> {
        unreachable!("Connect uses http()")
    }
    async fn http(&self, req: HttpRequest) -> Result<HttpResponse, anyhow::Error> {
        let path = req
            .url
            .strip_prefix(&format!("{SERVER}__api__/v1/"))
            .unwrap_or_else(|| panic!("unexpected URL {}", req.url))
            .to_string();
        let mut s = self.state();
        s.log.push(format!("{} {path}", req.method.as_str()));
        s.auth
            .push(req.header_value("Authorization").map(str::to_string));
        let segments: Vec<&str> = path.split(['/', '?']).collect();
        Ok(match (req.method.as_str(), segments.as_slice()) {
            ("GET", ["user"]) => {
                let given = req.header_value("Authorization").unwrap_or_default();
                let accepted = if s.accepted_auth.is_empty() {
                    given == format!("Key {KEY}")
                } else {
                    s.accepted_auth.iter().any(|a| a == given)
                };
                if !accepted {
                    return Ok(json(401, serde_json::json!({"error": "bad key"})));
                }
                let role = s.user_role.clone();
                json(
                    200,
                    serde_json::json!({"username": "ann", "user_role": role}),
                )
            }
            ("GET", ["content", guid]) => {
                if s.content.iter().any(|g| g == guid) {
                    json(200, content_json(guid))
                } else {
                    json(
                        404,
                        serde_json::json!({"code": 4, "error": "Content not found"}),
                    )
                }
            }
            ("POST", ["content"]) => {
                let HttpBody::Json { value } = &req.body else {
                    panic!("POST content without JSON")
                };
                s.names.push(value["name"].as_str().unwrap().to_string());
                if s.name_conflicts > 0 {
                    s.name_conflicts -= 1;
                    return Ok(json(409, serde_json::json!({"error": "name in use"})));
                }
                s.content.push("new-guid".into());
                json(200, content_json("new-guid"))
            }
            ("PATCH", ["content", guid]) => json(200, content_json(guid)),
            ("POST", ["content", _guid, "bundles"]) => {
                let HttpBody::File { path, content_type } = &req.body else {
                    panic!("bundle upload must stream a file")
                };
                assert_eq!(content_type, "application/gzip");
                s.bundles.push(std::fs::read(path).unwrap());
                json(200, serde_json::json!({"id": "b-1"}))
            }
            ("POST", ["content", _guid, "deploy"]) => {
                let HttpBody::Json { value } = &req.body else {
                    panic!("deploy without JSON")
                };
                assert_eq!(value["bundle_id"], "b-1");
                json(200, serde_json::json!({"task_id": "t-1"}))
            }
            ("GET", ["tasks", "t-1", _query]) => {
                let poll = s
                    .task_polls
                    .pop_front()
                    .expect("unexpected extra task poll");
                json(200, poll)
            }
            other => panic!("unexpected request {other:?}"),
        })
    }
}

// ── fixture ────────────────────────────────────────────────────────

struct FakeRenderer {
    out: PathBuf,
    calls: Arc<Mutex<usize>>,
}

#[async_trait]
impl PublishRenderer for FakeRenderer {
    async fn render(&self, _flags: &PublishRenderFlags) -> Result<PublishFiles, PublishError> {
        *self.calls.lock().unwrap() += 1;
        Ok(PublishFiles {
            base_dir: self.out.clone(),
            root_file: "index.html".into(),
            files: vec!["index.html".into(), "site_libs/s.css".into()],
        })
    }

    /// The fixture project (`site/`, output in `site/_site`).
    async fn inventory(&self) -> Result<SourceInventory, PublishError> {
        let project_dir = self.out.parent().unwrap().to_path_buf();
        Ok(SourceInventory {
            project_dir,
            has_config: true,
            project_type: "website".into(),
            output_dir: Some("_site".into()),
            quarto_required: Some("^2.0.49".into()),
            quarto_version: "2.0.49".into(),
            inputs: vec![SourceInput {
                path: "index.qmd".into(),
                engines: Some(vec![]),
                languages: vec![],
                failed: false,
            }],
            python: None,
        })
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    project: PathBuf,
    renderer: FakeRenderer,
}

fn fixture() -> Fixture {
    let dir = tempfile::TempDir::new().unwrap();
    let project = dir.path().join("site");
    let out = project.join("_site");
    std::fs::create_dir_all(out.join("site_libs")).unwrap();
    std::fs::write(out.join("index.html"), "<h1>Hi</h1>").unwrap();
    std::fs::write(out.join("site_libs").join("s.css"), "body{}").unwrap();
    Fixture {
        renderer: FakeRenderer {
            out,
            calls: Arc::new(Mutex::new(0)),
        },
        project,
        _dir: dir,
    }
}

fn input(f: &Fixture, options: serde_json::Value) -> PublishInput {
    PublishInput {
        project_dir: f.project.clone(),
        kind: PublishKind::Site,
        title: "My Site".into(),
        slug: "my-site".into(),
        site_url: None,
        source: f.project.clone(),
        provider_options: options,
    }
}

fn env_credentials() -> CredentialEnvironment {
    CredentialEnvironment {
        server: Some(SERVER.into()),
        api_key: Some(KEY.into()),
        accounts_file: None,
        rsconnect_servers_file: None,
        posit_tokens: None,
    }
}

fn publish(
    f: &Fixture,
    host: &FakeConnect,
    options: serde_json::Value,
    ux: PublishUx,
) -> Result<PublishOutcome, PublishError> {
    publish_with_env(f, host, env_credentials(), options, ux)
}

fn publish_with_env(
    f: &Fixture,
    host: &FakeConnect,
    env: CredentialEnvironment,
    options: serde_json::Value,
    ux: PublishUx,
) -> Result<PublishOutcome, PublishError> {
    let mut registry = ProviderRegistry::empty();
    registry.register(Arc::new(PositConnectProvider::with_environment(env)));
    pollster::block_on(execute(ExecuteArgs {
        provider_name: "posit-connect".into(),
        input: input(f, options),
        ux,
        registry: &registry,
        renderer: &f.renderer,
        host,
    }))
}

fn ux() -> PublishUx {
    PublishUx {
        prompt: false,
        browser: false,
        ..PublishUx::default()
    }
}

fn publish_yml(f: &Fixture) -> String {
    std::fs::read_to_string(f.project.join("_publish.yml")).unwrap_or_default()
}

fn bundle_entries(bytes: &[u8]) -> Vec<(String, String)> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut out = Vec::new();
    for e in archive.entries().unwrap() {
        let mut e = e.unwrap();
        let name = e.path().unwrap().to_string_lossy().into_owned();
        let mut body = String::new();
        e.read_to_string(&mut body).unwrap();
        out.push((name, body));
    }
    out.sort();
    out
}

// ── tests ──────────────────────────────────────────────────────────

#[test]
fn first_publish_creates_content_uploads_deploys_and_records() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let outcome = publish(&f, &host, serde_json::json!({}), ux()).unwrap();

    assert_eq!(
        host.requests(),
        vec![
            "GET user",
            "POST content",
            "POST content/new-guid/bundles",
            "POST content/new-guid/deploy",
            "GET tasks/t-1?first=0&wait=1",
            "GET tasks/t-1?first=2&wait=1",
        ]
    );
    let s = host.state();
    assert!(
        s.auth
            .iter()
            .all(|a| a.as_deref() == Some("Key sekrit-key"))
    );
    assert_eq!(s.names.len(), 1);
    assert!(s.names[0].starts_with("my-site-") && s.names[0].len() == "my-site-".len() + 4);

    let entries = bundle_entries(&s.bundles[0]);
    let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        vec!["index.html", "manifest.json", "site_libs/s.css"]
    );
    let manifest: serde_json::Value = serde_json::from_str(&entries[1].1).unwrap();
    assert_eq!(manifest["metadata"]["appmode"], "static");
    assert_eq!(manifest["metadata"]["primary_html"], "index.html");
    assert_eq!(manifest["metadata"]["content_category"], "site");
    assert!(manifest["files"]["site_libs/s.css"]["checksum"].is_string());
    drop(s);

    assert!(outcome.verified);
    assert_eq!(
        outcome.url.unwrap().as_str(),
        "https://connect.example/content/new-guid/"
    );
    assert_eq!(outcome.summary.deploy_id.as_deref(), Some("b-1"));
    let notes = host.notes();
    assert!(
        notes.contains(&"Building static content...".to_string()),
        "{notes:?}"
    );
    assert!(notes.contains(&"Done.".to_string()));

    let yml = publish_yml(&f);
    assert!(yml.contains("source: project"), "{yml}");
    assert!(yml.contains("connect:"), "{yml}");
    assert!(yml.contains("id: new-guid"), "{yml}");
}

#[test]
fn republish_updates_recorded_content_without_creating() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    std::fs::write(
        f.project.join("_publish.yml"),
        "- source: project\n  connect:\n    - id: old-guid\n      url: https://connect.example/content/old-guid/\n",
    )
    .unwrap();
    let host = FakeConnect::new();
    host.state().content.push("old-guid".into());
    let outcome = publish(&f, &host, serde_json::json!({}), ux()).unwrap();
    let reqs = host.requests();
    assert_eq!(reqs[0..2], ["GET user", "GET content/old-guid"]);
    assert!(!reqs.contains(&"POST content".to_string()), "{reqs:?}");
    assert!(reqs.contains(&"POST content/old-guid/bundles".to_string()));
    assert_eq!(outcome.record.unwrap().id, "old-guid");
    // Still a single record.
    assert_eq!(publish_yml(&f).matches("id: old-guid").count(), 1);
}

#[test]
fn explicit_title_retitles_existing_content() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().content.push("g".into());
    publish(
        &f,
        &host,
        serde_json::json!({"id": "g", "title": "New title"}),
        ux(),
    )
    .unwrap();
    assert!(host.requests().contains(&"PATCH content/g".to_string()));
}

#[test]
fn explicit_id_is_not_recorded() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().content.push("g".into());
    publish(&f, &host, serde_json::json!({"id": "g"}), ux()).unwrap();
    assert!(!f.project.join("_publish.yml").exists());
}

#[test]
fn name_collision_retries_with_a_new_suffix() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().name_conflicts = 2;
    publish(&f, &host, serde_json::json!({}), ux()).unwrap();
    let names = host.state().names.clone();
    assert_eq!(names.len(), 3);
    assert!(names.iter().all(|n| n.starts_with("my-site-")));
}

#[test]
fn stale_record_fails_before_rendering() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let err = publish(&f, &host, serde_json::json!({"id": "gone"}), ux()).unwrap_err();
    assert_eq!(err.code(), "Q-PUBLISH-NOT-FOUND");
    assert!(err.to_string().contains("gone"), "{err}");
    assert_eq!(*f.renderer.calls.lock().unwrap(), 0);
}

#[test]
fn failed_deploy_task_reports_code_and_log_tail() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().task_polls = VecDeque::from([serde_json::json!({
        "output": ["step 1", "kaboom"], "finished": true, "code": 1,
        "error": "Bundle deploy failed", "last": 2
    })]);
    let err = publish(&f, &host, serde_json::json!({}), ux()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("code 1") && msg.contains("Bundle deploy failed") && msg.contains("kaboom"),
        "{msg}"
    );
    // The content exists, so the record was still written.
    assert!(publish_yml(&f).contains("new-guid"));
}

#[test]
fn no_wait_starts_the_deploy_and_returns() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let outcome = publish(
        &f,
        &host,
        serde_json::json!({}),
        PublishUx {
            wait: false,
            ..ux()
        },
    )
    .unwrap();
    assert!(!outcome.verified);
    assert!(!host.requests().iter().any(|r| r.starts_with("GET tasks")));
    assert!(host.notes().iter().any(|n| n.contains("task t-1")));
}

#[test]
fn dry_run_makes_only_read_only_requests() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let outcome = publish(
        &f,
        &host,
        serde_json::json!({}),
        PublishUx {
            dry_run: true,
            ..ux()
        },
    )
    .unwrap();
    assert!(outcome.dry_run);
    assert_eq!(host.requests(), vec!["GET user"]);
    assert_eq!(*f.renderer.calls.lock().unwrap(), 1);
    assert!(!f.project.join("_publish.yml").exists());
}

#[test]
fn viewer_accounts_are_rejected() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().user_role = "viewer".into();
    let err = publish(&f, &host, serde_json::json!({}), ux()).unwrap_err();
    assert_eq!(err.code(), "Q-PUBLISH-UNAUTHORIZED");
    assert!(err.to_string().contains("viewer"), "{err}");
}

#[test]
fn bad_api_key_is_unauthorized() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let err = publish(
        &f,
        &host,
        serde_json::json!({"server": SERVER, "api-key": "wrong"}),
        ux(),
    )
    .unwrap_err();
    assert_eq!(err.code(), "Q-PUBLISH-UNAUTHORIZED");
    assert!(err.to_string().contains("401"), "{err}");
}

fn write_sources(f: &Fixture) {
    std::fs::write(
        f.project.join("_quarto.yml"),
        "project:\n  type: website\nquarto-required: \"^2.0.49\"\n",
    )
    .unwrap();
    std::fs::write(f.project.join("index.qmd"), "# Hi\n").unwrap();
    std::fs::create_dir_all(f.project.join("_freeze/index")).unwrap();
    std::fs::write(f.project.join("_freeze/index/x.json"), "{}").unwrap();
    std::fs::create_dir_all(f.project.join(".quarto")).unwrap();
    std::fs::write(f.project.join(".quarto/junk"), "x").unwrap();
}

#[test]
fn source_mode_uploads_sources_with_a_quarto2_manifest_and_does_not_render() {
    let f = fixture();
    write_sources(&f);
    let host = FakeConnect::new();
    let outcome = publish(&f, &host, serde_json::json!({"mode": "source"}), ux()).unwrap();
    assert!(outcome.verified);
    assert_eq!(
        *f.renderer.calls.lock().unwrap(),
        0,
        "source mode must not render"
    );

    let s = host.state();
    let entries = bundle_entries(&s.bundles[0]);
    let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "_freeze/index/x.json",
            "_quarto.yml",
            "index.qmd",
            "manifest.json"
        ]
    );
    let manifest: serde_json::Value = serde_json::from_str(
        &entries
            .iter()
            .find(|(n, _)| n == "manifest.json")
            .unwrap()
            .1,
    )
    .unwrap();
    assert_eq!(manifest["metadata"]["appmode"], "quarto-static");
    assert_eq!(manifest["metadata"]["primary_rmd"], "index.qmd");
    assert_eq!(manifest["quarto"]["version"], "2.0.49");
    assert_eq!(
        manifest["quarto"]["engines"],
        serde_json::json!(["markdown"])
    );
    assert_eq!(manifest["environment"]["quarto"]["requires"], ">=2.0.49,<3");
    drop(s);
    assert!(
        host.notes()
            .iter()
            .any(|n| n.contains("Source bundle: 3 files"))
    );
}

#[test]
fn write_manifest_writes_into_the_project_offline() {
    let f = fixture();
    write_sources(&f);
    let (path, plan) = pollster::block_on(quarto_publish::posit_connect::write_source_manifest(
        &f.renderer,
    ))
    .unwrap();
    assert_eq!(path, f.project.join("manifest.json"));
    assert_eq!(plan.files.len(), 3);
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["metadata"]["appmode"], "quarto-static");
    // A second run does not pick up the first manifest as a source file.
    let (_, plan) = pollster::block_on(quarto_publish::posit_connect::write_source_manifest(
        &f.renderer,
    ))
    .unwrap();
    assert!(!plan.files.contains(&"manifest.json".to_string()));
}

#[test]
fn browser_opens_the_dashboard() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    publish(
        &f,
        &host,
        serde_json::json!({}),
        PublishUx {
            browser: true,
            ..ux()
        },
    )
    .unwrap();
    assert_eq!(
        host.state().opened,
        vec!["https://connect.example/connect/#/apps/new-guid"]
    );
}

#[test]
fn no_render_is_refused_in_rendered_mode_and_harmless_in_source_mode() {
    let f = fixture();
    write_sources(&f);
    let host = FakeConnect::new();
    let no_render = PublishUx {
        render: false,
        ..ux()
    };
    let err = publish(&f, &host, serde_json::json!({}), no_render.clone()).unwrap_err();
    assert!(err.to_string().contains("--no-render"), "{err}");
    publish(&f, &host, serde_json::json!({"mode": "source"}), no_render).unwrap();
    assert_eq!(*f.renderer.calls.lock().unwrap(), 0);
}

// ── servers saved by the posit CLI (rsconnect-python's store) ──────

/// A credential environment with only a `servers.json` (no environment
/// variables, no Q1 accounts).
fn rsconnect_env(dir: &std::path::Path, servers_json: &str) -> CredentialEnvironment {
    let path = dir.join("servers.json");
    std::fs::write(&path, servers_json).unwrap();
    CredentialEnvironment {
        server: None,
        api_key: None,
        accounts_file: None,
        rsconnect_servers_file: Some(path),
        posit_tokens: None,
    }
}

#[test]
fn publishes_with_an_api_key_saved_by_the_posit_cli() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    // URL as rsconnect-python saves it: no trailing slash.
    let env = rsconnect_env(
        f._dir.path(),
        &format!(
            r#"{{"prod": {{"name": "prod", "url": "https://connect.example",
                "api_key": "{KEY}", "insecure": false, "ca_cert": null}}}}"#
        ),
    );
    publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap();
    assert!(
        host.state()
            .auth
            .iter()
            .all(|a| a.as_deref() == Some("Key sekrit-key"))
    );
    assert_eq!(host.diagnostic_codes(), vec!["Q-29-1"]);
}

#[test]
fn ignored_tls_settings_are_warned_about() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let env = rsconnect_env(
        f._dir.path(),
        &format!(
            r#"{{"prod": {{"name": "prod", "url": "https://connect.example",
                "api_key": "{KEY}", "insecure": true, "ca_cert": "PEM"}}}}"#
        ),
    );
    publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap();
    assert_eq!(host.diagnostic_codes(), vec!["Q-29-1", "Q-29-3"]);
}

#[test]
fn an_unreadable_servers_json_is_a_warning_not_a_failure() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let env = CredentialEnvironment {
        rsconnect_servers_file: rsconnect_env(f._dir.path(), "{not json").rsconnect_servers_file,
        ..env_credentials()
    };
    publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap();
    assert_eq!(host.diagnostic_codes(), vec!["Q-29-2"]);
}

#[test]
fn environment_credentials_emit_no_posit_cli_info() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let env = CredentialEnvironment {
        rsconnect_servers_file: rsconnect_env(
            f._dir.path(),
            r#"{"prod": {"name": "prod", "url": "https://connect.example", "api_key": "other"}}"#,
        )
        .rsconnect_servers_file,
        ..env_credentials()
    };
    publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap();
    assert!(host.diagnostic_codes().is_empty());
}

// ── OAuth logins saved by `posit connect login` ────────────────────

/// A `servers.json` holding one OAuth login, `sso`, for [`SERVER`].
const OAUTH_SERVERS: &str = r#"{"sso": {"name": "sso", "url": "https://connect.example",
    "oauth_client_id": "cid", "insecure": false, "ca_cert": null}}"#;

/// Stands in for `posit connect token`: hands out `tokens` in order and
/// records each call as `(nickname, refresh)`.
#[derive(Debug, Default)]
struct FakeTokens {
    tokens: Mutex<VecDeque<Result<String, PositTokenError>>>,
    calls: Mutex<Vec<(String, bool)>>,
}

impl FakeTokens {
    fn new(tokens: Vec<Result<String, PositTokenError>>) -> Arc<Self> {
        Arc::new(Self {
            tokens: Mutex::new(tokens.into()),
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> Vec<(String, bool)> {
        self.calls.lock().unwrap().clone()
    }
}

impl PositTokenSource for FakeTokens {
    fn token(&self, nickname: &str, refresh: bool) -> Result<String, PositTokenError> {
        self.calls
            .lock()
            .unwrap()
            .push((nickname.to_string(), refresh));
        self.tokens
            .lock()
            .unwrap()
            .pop_front()
            .expect("no more fake tokens")
    }
}

fn oauth_env(dir: &std::path::Path, tokens: Arc<FakeTokens>) -> CredentialEnvironment {
    CredentialEnvironment {
        posit_tokens: Some(tokens),
        ..rsconnect_env(dir, OAUTH_SERVERS)
    }
}

#[test]
fn publishes_with_an_oauth_login_saved_by_the_posit_cli() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().accepted_auth = vec!["Bearer tok-1".into()];
    let tokens = FakeTokens::new(vec![Ok("tok-1".into())]);
    let env = oauth_env(f._dir.path(), tokens.clone());
    publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap();
    assert_eq!(tokens.calls(), vec![("sso".to_string(), false)]);
    let auth = host.state().auth.clone();
    assert!(auth.len() > 3, "{auth:?}");
    assert!(
        auth.iter().all(|a| a.as_deref() == Some("Bearer tok-1")),
        "{auth:?}"
    );
    assert_eq!(host.diagnostic_codes(), vec!["Q-29-1"]);
}

#[test]
fn a_refused_oauth_token_is_refreshed_once() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().accepted_auth = vec!["Bearer fresh".into()];
    let tokens = FakeTokens::new(vec![Ok("stale".into()), Ok("fresh".into())]);
    let env = oauth_env(f._dir.path(), tokens.clone());
    publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap();
    assert_eq!(
        tokens.calls(),
        vec![("sso".to_string(), false), ("sso".to_string(), true)]
    );
    let auth = host.state().auth.clone();
    assert_eq!(auth[0].as_deref(), Some("Bearer stale"));
    assert!(
        auth[1..]
            .iter()
            .all(|a| a.as_deref() == Some("Bearer fresh")),
        "{auth:?}"
    );
}

#[test]
fn a_refreshed_token_that_is_refused_too_is_unauthorized() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    host.state().accepted_auth = vec!["Bearer never".into()];
    let tokens = FakeTokens::new(vec![Ok("a".into()), Ok("b".into())]);
    let env = oauth_env(f._dir.path(), tokens.clone());
    let err = publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap_err();
    assert!(matches!(err, PublishError::Unauthorized { .. }), "{err}");
    assert_eq!(tokens.calls().len(), 2);
    assert_eq!(host.requests(), vec!["GET user", "GET user"]);
}

#[test]
fn an_oauth_login_that_must_sign_in_again_names_posit_connect_login() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let tokens = FakeTokens::new(vec![Err(PositTokenError::LoginRequired(
        "Error: refresh token expired".into(),
    ))]);
    let env = oauth_env(f._dir.path(), tokens);
    let err = publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(matches!(err, PublishError::Unauthorized { .. }), "{msg}");
    assert!(
        msg.contains("posit connect login --server https://connect.example"),
        "{msg}"
    );
    assert!(host.requests().is_empty());
}

#[test]
fn an_oauth_login_without_the_posit_cli_is_explained() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    let tokens = FakeTokens::new(vec![Err(PositTokenError::NotInstalled)]);
    let env = oauth_env(f._dir.path(), tokens);
    let err = publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(
        msg.contains("`posit`") && msg.contains("--api-key"),
        "{msg}"
    );
}

#[test]
fn an_oauth_login_is_not_used_when_posit_is_turned_off() {
    let f = fixture();
    std::fs::create_dir_all(&f.project).unwrap();
    let host = FakeConnect::new();
    // `posit_tokens: None` is what QUARTO_NO_POSIT_CLI gives (together
    // with not reading servers.json at all); with the file still read,
    // the login is named but cannot be used.
    let env = rsconnect_env(f._dir.path(), OAUTH_SERVERS);
    let err = publish_with_env(&f, &host, env, serde_json::json!({}), ux()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("sso (posit CLI)"), "{msg}");
}
