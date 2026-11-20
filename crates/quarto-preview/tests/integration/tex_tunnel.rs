//! Plan 8.8: the TeX routes across the live-share tunnel. A real preview server (with
//! `share: true`, as the CLI sets it under `--share`) sits behind a hermetic tunnel, and a guest
//! talks to `/api/preview/pdf` and `/api/preview/status` through the guest port. The tunnel splices
//! raw bytes, so both routes must answer as they do directly, and the host's policy (plan 8.4,
//! D34) applies to the guest's request. Needs pandoc and a TeX engine for the PDF tests (they
//! skip with a reason, or panic under `QUARTO_REQUIRE_TEX=1`); the status test needs neither.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use quarto_hub::HubContext;
use quarto_p2p::{EndpointPreset, TunnelClient, TunnelClientConfig, TunnelHost, TunnelHostConfig};
use quarto_preview::{PreviewConfig, run_with_on_ready};
use quarto_test::{TexGate, Tool, tex_gate};
use serde_json::json;
use tokio::sync::oneshot;

use super::render_routes_support::have;

const DOC: &str = "---\ntitle: T\nformat: pdf\n---\n\nHello across the tunnel.\n";

/// A shared host plus a guest port in front of it. Dropping it aborts the server.
struct Shared {
    host_port: u16,
    guest: std::net::SocketAddr,
    root: PathBuf,
    _handle: tokio::task::JoinHandle<anyhow::Result<()>>,
    _client: quarto_p2p::TunnelClientHandle,
    _host: quarto_p2p::TunnelHostHandle,
    _project: tempfile::TempDir,
    _data: tempfile::TempDir,
}

fn free_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").expect("probe bind");
    l.local_addr().unwrap().port()
}

async fn share_boot(files: &[(&str, &str)]) -> Shared {
    let project = tempfile::TempDir::with_prefix("q2-tex-tunnel-proj-").unwrap();
    let root = project.path().canonicalize().unwrap();
    for (name, content) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let data = tempfile::TempDir::with_prefix("q2-tex-tunnel-data-").unwrap();
    let port = free_port();
    let config = PreviewConfig {
        render: Default::default(),
        upstream: None,
        host: "127.0.0.1".to_string(),
        port,
        project_root: Some(root.clone()),
        single_file: None,
        data_dir: data.path().to_path_buf(),
        spa_dir_override: None,
        engine_registry: None,
        engine_policy: quarto_preview::config::EnginePolicy::Off,
        record_sources: quarto_core::record::RecordSources::preview_default(),
        tex_deadline: Some(quarto_preview::DEFAULT_TEX_DEADLINE),
        resource_html_files: Vec::new(),
        cache_dir: None,
        allow_edit: false,
        share: true,
        ui: Default::default(),
    };
    let (tx, rx) = oneshot::channel::<Arc<HubContext>>();
    let mut tx = Some(tx);
    let handle = tokio::spawn(async move {
        run_with_on_ready(config, move |ctx| {
            if let Some(tx) = tx.take() {
                let _ = tx.send(ctx);
            }
        })
        .await
    });
    tokio::time::timeout(Duration::from_secs(10), rx)
        .await
        .expect("server reached on_ready within 10s")
        .expect("on_ready fired");

    let (ticket, host) = TunnelHost::spawn(
        TunnelHostConfig {
            preset: EndpointPreset::HermeticLoopback,
            ..Default::default()
        },
        ([127, 0, 0, 1], port).into(),
    )
    .await
    .expect("spawn tunnel host");
    let (guest, client) = TunnelClient::bind(
        TunnelClientConfig {
            preset: EndpointPreset::HermeticLoopback,
        },
        ticket,
        "127.0.0.1:0".parse().unwrap(),
    )
    .await
    .expect("bind tunnel client");
    Shared {
        host_port: port,
        guest,
        root,
        _handle: handle,
        _client: client,
        _host: host,
        _project: project,
        _data: data,
    }
}

/// Puts the TeX engine directory on this test process's `PATH` (nextest runs one test per
/// process); `false` when pandoc or TeX is missing and the test must skip.
fn gated() -> bool {
    if !have("pandoc") {
        eprintln!("SKIP: `pandoc` is not on PATH");
        return false;
    }
    match tex_gate(&[Tool::TexEngine]) {
        TexGate::Run { engine_dir, .. } => {
            if let Some(dir) = engine_dir {
                let mut paths = vec![dir];
                paths.extend(std::env::split_paths(
                    &std::env::var_os("PATH").unwrap_or_default(),
                ));
                // SAFETY: single-purpose test process, no other thread reads PATH yet.
                unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
            }
            true
        }
        TexGate::Skip { .. } => false,
    }
}

async fn get_json(base: &str, route: &str) -> serde_json::Value {
    reqwest::get(format!("{base}{route}"))
        .await
        .expect("GET")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("json")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_status_route_crosses_the_tunnel_unchanged() {
    let s = share_boot(&[("doc.qmd", DOC)]).await;
    let route = "/api/preview/status?path=doc.qmd";
    let through = get_json(&format!("http://{}", s.guest), route).await;
    let direct = get_json(&format!("http://127.0.0.1:{}", s.host_port), route).await;
    assert_eq!(through, json!({ "state": "idle" }));
    assert_eq!(through, direct, "the tunnel adds nothing to the answer");

    // A path the index does not know is refused through the tunnel as it is directly, so a guest
    // cannot probe other paths.
    let unknown = reqwest::get(format!(
        "http://{}/api/preview/status?path=nope.qmd",
        s.guest
    ))
    .await
    .expect("GET");
    assert!(unknown.status().is_client_error(), "{}", unknown.status());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_pdf_request_crosses_the_tunnel_and_builds_on_the_host() {
    if !gated() {
        return;
    }
    let s = share_boot(&[("doc.qmd", DOC)]).await;
    let response = reqwest::Client::new()
        .post(format!("http://{}/api/preview/pdf", s.guest))
        .json(&json!({ "path": "doc.qmd", "content": DOC }))
        .send()
        .await
        .expect("POST through tunnel");
    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(response.headers()["content-type"], "application/pdf");
    let body = response.bytes().await.unwrap();
    assert_eq!(&body[..4], b"%PDF");
    // The host's own TeX did the work, in the host's project directory.
    assert!(s.root.join("doc.pdf").exists());
}

/// D34 through the tunnel: a guest document that sets an executable-choosing key gets a notice
/// naming the layer, and the key is not honored (plan 8.4's policy, observed by a guest).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_hosts_policy_applies_to_a_guests_request() {
    if !gated() {
        return;
    }
    let doc = "---\ntitle: T\nformat:\n  pdf:\n    latex-auto-install: true\n    pdf-engine-opt: -shell-escape\n---\n\nHello.\n";
    let s = share_boot(&[("doc.qmd", doc)]).await;
    let response = reqwest::Client::new()
        .post(format!("http://{}/api/preview/pdf", s.guest))
        .json(&json!({ "path": "doc.qmd", "content": doc }))
        .send()
        .await
        .expect("POST through tunnel");
    assert_eq!(response.status().as_u16(), 200);
    let header = response
        .headers()
        .get("x-q2-diagnostics")
        .expect("the ignored values come back as diagnostics")
        .to_str()
        .unwrap()
        .to_string();
    let decoded = percent_encoding::percent_decode_str(&header)
        .decode_utf8_lossy()
        .into_owned();
    assert!(
        decoded.contains("latex-auto-install") && decoded.contains("pdf-engine-opt"),
        "notices name both ignored keys: {decoded}"
    );
}
