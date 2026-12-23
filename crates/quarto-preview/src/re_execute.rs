//! `/api/preview/re-execute` endpoint (Phase C.5, bd-kw93.5).
//!
//! POST with body `{ "path": "rel/path.qmd" }`. Server validates the
//! path is tracked in the index, claims an in-flight slot, kicks off
//! a `record_capture` run on a blocking worker, writes the new
//! capture binary doc, and updates the sidecar entry with the new
//! `captureDocId` and `staleness: false`. Returns 202 with the new
//! `captureDocId` as soon as the slot is claimed; the actual work
//! finishes asynchronously and lands in the sidecar via the existing
//! samod sync.
//!
//! Concurrency: a process-wide `Mutex<HashSet<String>>` tracks the
//! set of paths currently being re-executed. A second POST for an
//! already-executing path gets a 409 Conflict.
//!
//! Per plan §Q-C5: auth is loopback-only (inherited from Phase A);
//! the handler doesn't add its own auth layer because the whole
//! server is bound to 127.0.0.1.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use quarto_core::engine::EngineRegistry;
use quarto_core::engine::preview_record::{CaptureRun, compute_source_inputs, record_capture_run};
use quarto_core::project::ProjectContext;
use quarto_core::record::RecordSource;
use quarto_error_reporting::DiagnosticMessageBuilder;
use quarto_hub::context::SharedContext;
use quarto_hub::index::{CaptureRef, CaptureState};
use quarto_system_runtime::SystemRuntime;
use serde::{Deserialize, Serialize};

use crate::cache::{lookup_cached_run, session_cache_key, store_run};
use crate::config::ReExecuteConfig;
use crate::diagnostics;
use crate::record_lookup::overlay_free;

/// Process-wide set of paths currently being re-executed. Used to
/// detect concurrent POSTs for the same path (→ 409). Lazy because
/// the handler may never be called.
static IN_FLIGHT: OnceLock<Arc<Mutex<HashSet<String>>>> = OnceLock::new();

fn in_flight() -> Arc<Mutex<HashSet<String>>> {
    IN_FLIGHT
        .get_or_init(|| Arc::new(Mutex::new(HashSet::new())))
        .clone()
}

/// Paths whose automatic re-execute was requested while a run for them was in flight. When the
/// run ends, the path's staleness is recomputed once, so a save that arrived during a run is
/// not lost (the run read the file before the save). Always locked after [`IN_FLIGHT`], and
/// only while that guard is held, so a request cannot slip in between a run's end and its
/// check.
static PENDING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn pending() -> &'static Mutex<HashSet<String>> {
    PENDING.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Test seam: clear the in-flight tracker. Called between tests so
/// state from one test doesn't leak into another.
#[cfg(test)]
pub(crate) fn reset_in_flight_for_tests() {
    if let Some(set) = IN_FLIGHT.get() {
        set.lock().unwrap().clear();
    }
    if let Some(set) = PENDING.get() {
        set.lock().unwrap().clear();
    }
}

#[derive(Debug, Deserialize)]
pub struct ReExecuteRequest {
    pub path: String,
}

#[derive(Debug, Serialize)]
pub struct ReExecuteAccepted {
    /// The samod document ID of the *previous* capture (still valid
    /// for replay while the new run is in flight). When the new
    /// capture lands, the sidecar updates and the SPA sees it via
    /// `onCapturesChange`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_capture_doc_id: Option<String>,
}

/// Axum handler for `POST /api/preview/re-execute`.
///
/// The [`ReExecuteConfig`] arrives as an axum `Extension` layered on by `lib.rs`.
pub async fn re_execute_handler(
    State(ctx): State<SharedContext>,
    cfg: Option<Extension<ReExecuteConfig>>,
    Json(body): Json<ReExecuteRequest>,
) -> Response {
    // Fail closed: without the config the handler cannot know whether the engine may run, and
    // it must not guess (it used to fall back to a temp directory and run anyway).
    let Some(Extension(cfg)) = cfg else {
        return (
            StatusCode::FORBIDDEN,
            "Re-execute is not configured on this server".to_string(),
        )
            .into_response();
    };
    re_execute_with_registry_and_cache(ctx, body, None, &cfg).await
}

/// Internal entry point that takes an engine_registry override.
/// Production uses `None` (default registry); tests substitute a
/// passthrough engine to exercise the full path without a real
/// jupyter/knitr runtime.
///
/// `cfg` carries the policy, the record sources, the writer gate and the Phase C.7 capture
/// cache root (typically `<data_dir>/captures/`).
pub(crate) async fn re_execute_with_registry_and_cache(
    ctx: SharedContext,
    body: ReExecuteRequest,
    registry: Option<Arc<EngineRegistry>>,
    cfg: &ReExecuteConfig,
) -> Response {
    let rel_path = body.path;

    // Path validation: must be tracked in the index. Files outside
    // the project (or unknown paths) → 400. This also implicitly
    // rejects empty / "." / ".." since none are in the index.
    if !ctx.index().has_file(&rel_path) {
        return (
            StatusCode::BAD_REQUEST,
            format!("Path '{rel_path}' is not in the project index"),
        )
            .into_response();
    }

    let previous_capture_doc_id = ctx
        .index()
        .get_capture(&rel_path)
        .map(|c| c.capture_doc_id.clone());

    match claim_and_spawn(ctx, rel_path.clone(), registry, cfg.clone(), false) {
        ClaimOutcome::Spawned => (
            StatusCode::ACCEPTED,
            Json(ReExecuteAccepted {
                previous_capture_doc_id,
            }),
        )
            .into_response(),
        ClaimOutcome::AlreadyInFlight => (
            StatusCode::CONFLICT,
            format!("Capture for '{rel_path}' is already being re-executed"),
        )
            .into_response(),
        ClaimOutcome::MarkRunningFailed(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to mark capture as running: {e}"),
        )
            .into_response(),
        ClaimOutcome::Refused => (StatusCode::FORBIDDEN, refusal_message(cfg)).into_response(),
    }
}

/// Why a re-execute was refused, naming the setting the user would change.
fn refusal_message(cfg: &ReExecuteConfig) -> String {
    if cfg.policy == crate::config::EnginePolicy::Off {
        "Re-execute is disabled: preview.engine is off".to_string()
    } else {
        "Re-execute is disabled: `engine` is not in this document's `execute: record-sources`, \
         so this preview never runs its code"
            .to_string()
    }
}

/// Auto-mode (Phase C.6) entry point: kick off a re-execute from the
/// file-watcher hook when the user's `preview.engine: auto` config
/// said so. Caller has already confirmed staleness; we only need to
/// claim the in-flight slot and spawn the worker.
///
/// This is the same machinery as the HTTP handler minus the response
/// shape. If a run is already in flight for this path the request is
/// remembered rather than dropped: a debounced flurry of edits collapses
/// to one engine run at a time per doc, and when that run ends the path's
/// staleness is recomputed once, so the newest edit still runs.
pub(crate) fn trigger_auto_re_execute(
    ctx: SharedContext,
    rel_path: String,
    registry: Option<Arc<EngineRegistry>>,
    cfg: ReExecuteConfig,
) {
    match claim_and_spawn(ctx, rel_path.clone(), registry, cfg, true) {
        ClaimOutcome::Spawned => {
            tracing::debug!(rel_path = %rel_path, "auto re-execute kicked off");
        }
        ClaimOutcome::AlreadyInFlight => {
            tracing::debug!(
                rel_path = %rel_path,
                "auto re-execute deferred: already in flight, will re-check when it ends"
            );
        }
        ClaimOutcome::MarkRunningFailed(e) => {
            tracing::warn!(rel_path = %rel_path, error = %e, "auto re-execute failed to mark running");
        }
        ClaimOutcome::Refused => {
            tracing::debug!(rel_path = %rel_path, "auto re-execute refused: the engine may not run");
        }
    }
}

enum ClaimOutcome {
    Spawned,
    AlreadyInFlight,
    MarkRunningFailed(String),
    /// The policy is `off` or `engine` is not in the record sources (epic decision 5).
    Refused,
}

/// Shared claim-and-spawn: validates that the in-flight slot is
/// available, marks the sidecar `state: running`, and spawns the
/// blocking engine worker. Returns the outcome so the caller can
/// shape the response (HTTP handler) or log (auto path).
///
/// `remember_if_busy` is the automatic path: a request that loses to a run in flight is put in
/// [`PENDING`] for the run's end to re-check. The HTTP handler answers 409 instead.
fn claim_and_spawn(
    ctx: SharedContext,
    rel_path: String,
    registry: Option<Arc<EngineRegistry>>,
    cfg: ReExecuteConfig,
    remember_if_busy: bool,
) -> ClaimOutcome {
    // The one guard every kernel start passes through: the HTTP handler (a share guest reaches
    // it through the tunnel) and the automatic path both come here. It sits before the in-flight
    // insert, so a refusal cannot leak the slot and answer 409 to every later POST.
    // Per document: its `execute: record-sources` (bounded by the host list under `--share`)
    // decides whether `engine` is in play. With no project root (standalone mode) only the
    // host list is known.
    let allowed = match ctx.storage().project_root() {
        Some(root) => cfg.allows_engine_for(&root.join(&rel_path)),
        None => cfg.allows_engine(),
    };
    if !allowed {
        return ClaimOutcome::Refused;
    }
    let in_flight_set = in_flight();
    {
        let mut guard = in_flight_set.lock().expect("in-flight mutex poisoned");
        if !guard.insert(rel_path.clone()) {
            if remember_if_busy {
                pending()
                    .lock()
                    .expect("pending mutex poisoned")
                    .insert(rel_path.clone());
            }
            return ClaimOutcome::AlreadyInFlight;
        }
    }

    if let Some(existing) = ctx.index().get_capture(&rel_path) {
        let running = CaptureRef {
            capture_doc_id: existing.capture_doc_id.clone(),
            staleness: existing.staleness,
            state: Some(CaptureState::Running),
            last_error: None,
        };
        if let Err(e) = ctx.index().set_capture(&rel_path, &running) {
            in_flight_set
                .lock()
                .expect("in-flight mutex poisoned")
                .remove(&rel_path);
            return ClaimOutcome::MarkRunningFailed(format!("{e}"));
        }
    }

    let ctx_for_task = ctx.clone();
    let rel_path_for_task = rel_path.clone();
    let in_flight_for_task = in_flight_set.clone();
    let registry_for_recheck = registry.clone();
    let cfg_for_recheck = cfg.clone();
    // The worker is a runtime task, with only the engine stage on the blocking pool. The
    // capture is written to samod (the `Repo::create` reply comes from samod's io loop, itself a
    // runtime task), so a worker that blocked a pool thread on that write could never finish
    // once the runtime began shutting down, and the runtime's drop would wait on it forever
    // (GH #1341). As a task, a shutdown drops it instead.
    tokio::spawn(async move {
        let result =
            perform_re_execute(ctx_for_task.clone(), &rel_path_for_task, registry, &cfg).await;
        // End of the run: release the slot and take any request that lost to it, under one
        // guard (see [`PENDING`]).
        let rerun = {
            let mut guard = in_flight_for_task.lock().expect("in-flight mutex poisoned");
            guard.remove(&rel_path_for_task);
            pending()
                .lock()
                .expect("pending mutex poisoned")
                .remove(&rel_path_for_task)
        };

        let succeeded = result.is_ok();
        if let Err(e) = result {
            let msg = e.clone();
            if let Some(existing) = ctx_for_task.index().get_capture(&rel_path_for_task) {
                let errored = CaptureRef {
                    capture_doc_id: existing.capture_doc_id.clone(),
                    staleness: existing.staleness,
                    state: Some(CaptureState::Error),
                    last_error: Some(msg.clone()),
                };
                let _ = ctx_for_task
                    .index()
                    .set_capture(&rel_path_for_task, &errored);
            }
            // bd-b9kzg: emit a structured diagnostic to the sink so
            // the SPA's diagnostics overlay can render the failure
            // alongside other page-scoped issues. The existing
            // `CaptureRef.last_error` write above continues to feed
            // the StaleCaptureOverlay (Phase C.5) — both surfaces
            // see engine errors today.
            if let Some(sink) = diagnostics::current_sink() {
                sink.emit(
                    &rel_path_for_task,
                    DiagnosticMessageBuilder::warning("Engine re-execute failed")
                        .with_code("Q-PREVIEW-RE-1")
                        .problem(msg.clone())
                        .build(),
                );
            } else {
                tracing::warn!(rel_path = %rel_path_for_task, error = %msg, "re-execute failed");
            }
        }

        // The run read the file before it ran, so a save that arrived meanwhile is not in the
        // capture it just wrote. Check the document once more when:
        //   - a request was queued during the run (`rerun`): under `auto` this re-runs it when
        //     it is stale, after a failed run too, since the failed run's input was the older
        //     text; or
        //   - the run succeeded: a save that undid the text being run compares equal to the
        //     capture still in the sidecar, so it reads fresh and queues nothing (GH #1340).
        //     The run then marked the document fresh over text it never saw. Comparing the
        //     file to the capture just written catches it.
        // A failed run with nothing queued is not re-checked, so a failing document does not
        // retry itself.
        if rerun || succeeded {
            // Staleness drives the render pipeline, whose futures are not `Send`, so it runs on
            // the blocking pool, as the whole worker used to. Detached: this task need not
            // wait for it.
            tokio::task::spawn_blocking(move || {
                let runtime: Arc<dyn SystemRuntime> =
                    Arc::new(crate::render_flags::native_runtime());
                if let Err(e) = pollster::block_on(crate::capture_driver::recompute_staleness(
                    ctx_for_task,
                    runtime,
                    &rel_path_for_task,
                    registry_for_recheck,
                    &cfg_for_recheck,
                )) {
                    tracing::warn!(rel_path = %rel_path_for_task, error = %e, "staleness re-check after re-execute failed");
                }
            });
        }
    });

    ClaimOutcome::Spawned
}

/// Drive the actual engine run, write the new binary doc, and
/// update the sidecar with the new captureDocId + state: idle.
///
/// The engine stage is blocking work and runs on the blocking pool; the samod write and the
/// sidecar update run here, on the runtime, so a shutdown drops them instead of waiting on
/// them (GH #1341).
async fn perform_re_execute(
    ctx: SharedContext,
    rel_path: &str,
    registry: Option<Arc<EngineRegistry>>,
    cfg: &ReExecuteConfig,
) -> Result<(), String> {
    let project_root = ctx
        .storage()
        .project_root()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "no project root (standalone mode?)".to_string())?;
    let abs_path = project_root.join(rel_path);
    let page = rel_path.to_string();

    // The blocking closure holds no `ctx`: nothing on the pool keeps the repo alive.
    let cfg_for_engine = cfg.clone();
    let run = tokio::task::spawn_blocking(move || {
        pollster::block_on(run_engine_stage(abs_path, &page, registry, &cfg_for_engine))
    })
    .await
    .map_err(|e| format!("re-execute worker failed: {e}"))??;

    let new_doc_id =
        crate::capture_driver::write_capture_doc_gated(&ctx, rel_path, &run, cfg.record_gate)
            .await
            .map_err(|e| format!("failed to store capture binary doc: {e}"))?;

    let updated = CaptureRef {
        capture_doc_id: new_doc_id,
        staleness: Some(false),
        state: Some(CaptureState::Idle),
        last_error: None,
    };
    ctx.index()
        .set_capture(rel_path, &updated)
        .map_err(|e| format!("failed to update sidecar: {e}"))?;

    Ok(())
}

/// The blocking half of a re-execute: compute the source inputs, run the engine (or take the
/// cached run), and store the run in the cache. Touches no hub state.
async fn run_engine_stage(
    abs_path: std::path::PathBuf,
    rel_path: &str,
    registry: Option<Arc<EngineRegistry>>,
    cfg: &ReExecuteConfig,
) -> Result<CaptureRun, String> {
    // The source side (project, inputs, cache key) is overlay-free, like staleness; the engine
    // runs under the session's `-M` overlay, and the run is made to describe the source again.
    let runtime: Arc<dyn SystemRuntime> = Arc::new(crate::render_flags::native_runtime());
    let engine_runtime = crate::render_flags::runtime_with_overlay();

    let project = ProjectContext::discover(&abs_path, runtime.as_ref())
        .map_err(|e| format!("project discovery failed: {e}"))?;

    let result = run_in_project(
        &project,
        &abs_path,
        runtime,
        engine_runtime,
        registry.clone(),
        cfg,
    )
    .await;
    diagnostics::report_registry_diagnostics(rel_path, &project, registry.as_deref());
    result
}

/// The body of [`run_engine_stage`], once the project is known.
async fn run_in_project(
    project: &ProjectContext,
    abs_path: &std::path::Path,
    runtime: Arc<dyn SystemRuntime>,
    engine_runtime: Arc<dyn SystemRuntime>,
    registry: Option<Arc<EngineRegistry>>,
    cfg: &ReExecuteConfig,
) -> Result<CaptureRun, String> {
    let sources = cfg.document_sources(abs_path, None)?.sources;
    let source = compute_source_inputs(abs_path, project, runtime.clone())
        .await
        .map_err(|e| format!("engine pipeline failed: {e}"))?;
    let key = session_cache_key(&source.input_qmd);

    // The cache answers a re-execute only when `cache` is one of this document's record sources.
    // Under `engine` alone a re-execute must run the engine: a cache hit (edit, save, undo,
    // save) would skip the run and leave the `.quarto` copy holding the undone outputs.
    let cached = if sources.iter().any(|s| matches!(s, RecordSource::Cache)) {
        lookup_cached_run(&cfg.cache_dir, &key)
    } else {
        None
    };
    let run = match cached {
        Some(run) => run,
        None => {
            let run = record_capture_run(abs_path, project, engine_runtime, registry)
                .await
                .map_err(|e| format!("engine pipeline failed: {e}"))?;
            let run = overlay_free(run, &source)?;
            store_run(&cfg.cache_dir, &key, &run);
            run
        }
    };
    if !run.has_content() {
        return Err("engine produced no capture (no code cells?)".to_string());
    }
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_system_runtime::NativeRuntime;
    use std::sync::Arc;

    use quarto_core::engine::{ExecuteResult, ExecutionContext, ExecutionEngine, ExecutionError};
    use quarto_hub::HubContext;
    use quarto_hub::context::HubConfig;
    use quarto_hub::storage::StorageManager;
    use tempfile::TempDir;

    struct PassthroughTestEngine;
    impl ExecutionEngine for PassthroughTestEngine {
        fn name(&self) -> &str {
            "test-passthrough"
        }
        fn execute(
            &self,
            input: &str,
            _ctx: &ExecutionContext,
        ) -> Result<ExecuteResult, ExecutionError> {
            let mut out = String::from(input);
            out.push_str("\n<!-- re-execute -->\n");
            Ok(ExecuteResult::passthrough(&out))
        }
        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> quarto_core::engine::LanguageClaim {
            if language == "test-passthrough" {
                quarto_core::engine::LanguageClaim::Primary(1)
            } else {
                quarto_core::engine::LanguageClaim::None
            }
        }
    }

    fn make_registry() -> Arc<EngineRegistry> {
        let mut r = EngineRegistry::new();
        r.register(Arc::new(PassthroughTestEngine));
        Arc::new(r)
    }

    async fn build_ctx_with_file(content: &str) -> (TempDir, SharedContext) {
        let project = TempDir::with_prefix("c5-test-").unwrap();
        let project_root = project.path().canonicalize().unwrap();
        std::fs::write(project_root.join("doc.qmd"), content).unwrap();
        let storage = StorageManager::new(&project_root).unwrap();
        let ctx = Arc::new(
            HubContext::new(storage, HubConfig::default())
                .await
                .unwrap(),
        );
        (project, ctx)
    }

    /// Spin up the eager-capture driver so the sidecar has a
    /// captureRef to operate on. (Some C.5 paths require an
    /// existing capture; others test the no-capture branch.)
    async fn seed_capture(ctx: SharedContext, cache_dir: &std::path::Path) {
        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let count = crate::capture_driver::record_eager_captures(
            ctx,
            runtime,
            Some(make_registry()),
            &crate::config::ReExecuteConfig::new(
                crate::config::EnginePolicy::Manual,
                cache_dir.to_path_buf(),
            ),
        )
        .await
        .unwrap();
        assert_eq!(count, 1, "fixture must seed a capture");
    }

    // ── RIU-2 Phase B3: the execution guard ───────────────────────────────

    const GUARD_DOC: &str = "---\nengine: test-passthrough\n---\n\n```{test-passthrough}\n1\n```\n";

    /// A passthrough engine that counts executions, to prove no engine ran.
    struct CountingEngine {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }
    impl ExecutionEngine for CountingEngine {
        fn name(&self) -> &str {
            "test-passthrough"
        }
        fn execute(
            &self,
            input: &str,
            _ctx: &ExecutionContext,
        ) -> Result<ExecuteResult, ExecutionError> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ExecuteResult::passthrough(input))
        }
        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> quarto_core::engine::LanguageClaim {
            if language == "test-passthrough" {
                quarto_core::engine::LanguageClaim::Primary(1)
            } else {
                quarto_core::engine::LanguageClaim::None
            }
        }
    }

    fn counting_registry() -> (Arc<EngineRegistry>, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut r = EngineRegistry::new();
        r.register(Arc::new(CountingEngine {
            calls: calls.clone(),
        }));
        (Arc::new(r), calls)
    }

    fn cfg_with(
        policy: crate::config::EnginePolicy,
        sources: Vec<quarto_core::record::RecordSource>,
        cache: &TempDir,
    ) -> ReExecuteConfig {
        let mut c = ReExecuteConfig::new(policy, cache.path().to_path_buf());
        c.sources = quarto_core::record::RecordSources::new(sources);
        c
    }

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Wait for the spawned re-execute to finish, yielding so the runtime can drive the samod
    /// repo the blocking worker writes to. A test that returns first deadlocks at runtime
    /// teardown: the worker needs the runtime the test body is shutting down.
    async fn wait_until_idle() {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !in_flight().lock().unwrap().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "re-execute never finished"
            );
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }

    async fn post(
        ctx: &SharedContext,
        registry: Arc<EngineRegistry>,
        cfg: &ReExecuteConfig,
    ) -> Response {
        re_execute_with_registry_and_cache(
            ctx.clone(),
            ReExecuteRequest {
                path: "doc.qmd".to_string(),
            },
            Some(registry),
            cfg,
        )
        .await
    }

    /// Re-execute runs the engine and does not consult the other sources: a `.quarto` record that
    /// would be chosen at start-up never replaces the fresh engine result.
    #[tokio::test]
    async fn re_execute_runs_the_engine_and_ignores_a_q2_record() {
        reset_in_flight_for_tests();
        let (tmp, ctx) = build_ctx_with_file(GUARD_DOC).await;
        let root = tmp.path().canonicalize().unwrap();
        let cache = TempDir::with_prefix("riu2-reexec-").unwrap();
        seed_capture(ctx.clone(), cache.path()).await;
        let initial = ctx.index().get_capture("doc.qmd").unwrap().capture_doc_id;

        // A `.quarto` record sits there, and the code changed, so the engine must run.
        let file = quarto_core::record::execution_record_path(&root, &root.join("doc.qmd"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let record = quarto_core::record::read_record(include_str!(
            "../../quarto-core/tests/fixtures/records/basic.json"
        ))
        .unwrap();
        std::fs::write(&file, quarto_core::record::write_record(&record).unwrap()).unwrap();
        std::fs::write(root.join("doc.qmd"), GUARD_DOC.replace("\n1\n", "\n2\n")).unwrap();

        let (registry, calls) = counting_registry();
        let cfg = ReExecuteConfig::new(
            crate::config::EnginePolicy::Manual,
            cache.path().to_path_buf(),
        );
        assert_eq!(
            post(&ctx, registry, &cfg).await.status(),
            StatusCode::ACCEPTED
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let e = ctx.index().get_capture("doc.qmd").unwrap();
            if e.state == Some(CaptureState::Idle) && e.capture_doc_id != initial {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "sidecar never updated"
            );
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        wait_until_idle().await;
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        let id = ctx.index().get_capture("doc.qmd").unwrap().capture_doc_id;
        let payload = crate::capture_driver::read_capture_from_doc(&ctx, &id)
            .await
            .unwrap();
        assert!(
            matches!(
                payload,
                quarto_core::pandoc_request::captures::CapturePayload::Legacy(_)
            ),
            "the engine's own result is published, not the q2 record"
        );
    }

    /// The sidecar is untouched by a refused request, and the in-flight slot was not claimed
    /// (a refusal after the insert would leak it and every later POST would answer 409).
    fn assert_untouched(ctx: &SharedContext, before: &CaptureRef) {
        let now = ctx.index().get_capture("doc.qmd").unwrap();
        assert_eq!(now.capture_doc_id, before.capture_doc_id);
        assert_ne!(now.state, Some(CaptureState::Running));
        assert!(
            in_flight().lock().unwrap().is_empty(),
            "a refusal must not claim the in-flight slot"
        );
    }

    #[tokio::test]
    async fn re_execute_post_is_refused_under_policy_off() {
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(GUARD_DOC).await;
        let cache = TempDir::with_prefix("riu2-guard-").unwrap();
        seed_capture(ctx.clone(), cache.path()).await;
        let before = ctx.index().get_capture("doc.qmd").unwrap();
        let (registry, calls) = counting_registry();

        let cfg = cfg_with(
            crate::config::EnginePolicy::Off,
            quarto_core::record::RecordSources::preview_default()
                .iter()
                .cloned()
                .collect(),
            &cache,
        );
        let response = post(&ctx, registry, &cfg).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let msg = body_text(response).await;
        assert!(msg.contains("preview.engine"), "{msg}");
        assert_untouched(&ctx, &before);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn re_execute_post_is_refused_when_engine_is_not_in_the_source_list() {
        use quarto_core::record::RecordSource;
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(GUARD_DOC).await;
        let cache = TempDir::with_prefix("riu2-guard-").unwrap();
        seed_capture(ctx.clone(), cache.path()).await;
        let before = ctx.index().get_capture("doc.qmd").unwrap();
        let (registry, calls) = counting_registry();

        let cfg = cfg_with(
            crate::config::EnginePolicy::Manual,
            vec![RecordSource::Cache, RecordSource::Q2],
            &cache,
        );
        let response = post(&ctx, registry, &cfg).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let msg = body_text(response).await;
        assert!(msg.contains("`execute: record-sources`"), "{msg}");
        assert_untouched(&ctx, &before);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// The automatic path reaches `claim_and_spawn` without the handler, so the guard must be
    /// there. With `engine` absent from the list no kernel starts after a staleness flip.
    #[tokio::test]
    async fn auto_re_execute_starts_nothing_without_engine_in_the_list() {
        use quarto_core::record::RecordSource;
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(GUARD_DOC).await;
        let cache = TempDir::with_prefix("riu2-guard-").unwrap();
        seed_capture(ctx.clone(), cache.path()).await;
        let before = ctx.index().get_capture("doc.qmd").unwrap();
        let (registry, calls) = counting_registry();

        let cfg = cfg_with(
            crate::config::EnginePolicy::Auto,
            vec![RecordSource::Cache],
            &cache,
        );
        trigger_auto_re_execute(ctx.clone(), "doc.qmd".to_string(), Some(registry), cfg);
        // A spawned worker would have flipped the sidecar and run the engine well inside this.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert_untouched(&ctx, &before);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// With `engine` in the list, `manual` still runs the engine.
    #[tokio::test]
    async fn re_execute_runs_when_the_policy_and_list_allow_it() {
        reset_in_flight_for_tests();
        let (tmp, ctx) = build_ctx_with_file(GUARD_DOC).await;
        let cache = TempDir::with_prefix("riu2-guard-").unwrap();
        seed_capture(ctx.clone(), cache.path()).await;
        // Change the code so the content-keyed cache misses; an identical document is a cache
        // hit and would (correctly) run no engine.
        std::fs::write(
            tmp.path().canonicalize().unwrap().join("doc.qmd"),
            GUARD_DOC.replace("\n1\n", "\n2\n"),
        )
        .unwrap();
        let (registry, calls) = counting_registry();
        let cfg = ReExecuteConfig::new(
            crate::config::EnginePolicy::Manual,
            cache.path().to_path_buf(),
        );
        let response = post(&ctx, registry, &cfg).await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while calls.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            assert!(std::time::Instant::now() < deadline, "engine never ran");
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        wait_until_idle().await;
    }

    /// Two configs in one process each follow their own; the old process-wide static made the
    /// first writer win for everyone.
    #[tokio::test]
    async fn two_configs_in_one_process_each_follow_their_own() {
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(GUARD_DOC).await;
        let cache = TempDir::with_prefix("riu2-guard-").unwrap();
        seed_capture(ctx.clone(), cache.path()).await;
        let (registry, _) = counting_registry();
        let off =
            ReExecuteConfig::new(crate::config::EnginePolicy::Off, cache.path().to_path_buf());
        let manual = ReExecuteConfig::new(
            crate::config::EnginePolicy::Manual,
            cache.path().to_path_buf(),
        );
        assert_eq!(
            post(&ctx, registry.clone(), &off).await.status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            post(&ctx, registry, &manual).await.status(),
            StatusCode::ACCEPTED
        );
        wait_until_idle().await;
    }

    /// A request that reaches the handler with no config extension is refused: it fails closed
    /// and never falls back to a temp directory.
    #[tokio::test]
    async fn the_handler_fails_closed_with_no_config() {
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(GUARD_DOC).await;
        let cache = TempDir::with_prefix("riu2-guard-").unwrap();
        seed_capture(ctx.clone(), cache.path()).await;
        let before = ctx.index().get_capture("doc.qmd").unwrap();
        let response = re_execute_handler(
            State(ctx.clone()),
            None,
            Json(ReExecuteRequest {
                path: "doc.qmd".to_string(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_untouched(&ctx, &before);
    }

    #[tokio::test]
    async fn re_execute_invalid_path_returns_400() {
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(
            "---\nengine: test-passthrough\n---\n\n```{test-passthrough}\n1\n```\n",
        )
        .await;
        let cache_tmp = TempDir::with_prefix("c5-cache-").unwrap();

        let response = re_execute_with_registry_and_cache(
            ctx,
            ReExecuteRequest {
                path: "nonexistent.qmd".to_string(),
            },
            Some(make_registry()),
            &ReExecuteConfig::new(
                crate::config::EnginePolicy::Manual,
                cache_tmp.path().to_path_buf(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn re_execute_returns_202_then_writes_new_capture() {
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(
            "---\nengine: test-passthrough\n---\n\n```{test-passthrough}\n1\n```\n",
        )
        .await;
        let cache_tmp = TempDir::with_prefix("c5-cache-").unwrap();
        seed_capture(ctx.clone(), cache_tmp.path()).await;

        let initial = ctx.index().get_capture("doc.qmd").unwrap();
        let initial_doc_id = initial.capture_doc_id.clone();

        let response = re_execute_with_registry_and_cache(
            ctx.clone(),
            ReExecuteRequest {
                path: "doc.qmd".to_string(),
            },
            Some(make_registry()),
            &ReExecuteConfig::new(
                crate::config::EnginePolicy::Manual,
                cache_tmp.path().to_path_buf(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);

        // The blocking worker is now running. Poll for the sidecar
        // to flip to state: idle with a new captureDocId.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let entry = ctx.index().get_capture("doc.qmd").unwrap();
            if entry.state == Some(CaptureState::Idle) && entry.capture_doc_id != initial_doc_id {
                break;
            }
            if std::time::Instant::now() >= deadline {
                panic!(
                    "sidecar did not update within 10s; still {:?} {:?}",
                    entry.state, entry.capture_doc_id
                );
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }

        let final_entry = ctx.index().get_capture("doc.qmd").unwrap();
        assert_eq!(final_entry.state, Some(CaptureState::Idle));
        assert_eq!(final_entry.staleness, Some(false));
        assert_eq!(final_entry.last_error, None);
        assert_ne!(final_entry.capture_doc_id, initial_doc_id);
    }

    /// PC8 — a failing engine on re-execute must flip the sidecar to
    /// `CaptureState::Error`, set `last_error`, and emit
    /// `Q-PREVIEW-RE-1` to the diagnostic sink.
    ///
    /// `FailingReExecuteEngine` shares the doc's declared engine name
    /// (`test-passthrough`) but always fails — it replaces the
    /// registry wholesale for the re-execute call (registry override
    /// is a full replacement, not a merge — see
    /// `quarto_core::engine::preview_record::record_capture`), so the
    /// seed run (which used the real `PassthroughTestEngine`) is
    /// unaffected. A separate cache dir for the re-execute call is
    /// REQUIRED: `record_capture_cached`'s key is
    /// `sha256(input_qmd)` only (content, not engine — cache.rs:150-163),
    /// and the doc's content is unchanged between seed and re-execute,
    /// so reusing the seed's cache dir would replay the cached
    /// SUCCESSFUL result and never invoke the failing engine.
    ///
    /// Fail-on-revert binding (see task-p3-report.md for the
    /// transcript): commenting out the `ctx_for_task.index().set_capture(&rel_path_for_task, &errored)`
    /// write turns the `CaptureState::Error`/`last_error` assertions
    /// RED (sidecar stays at whatever state `claim_and_spawn` set
    /// before the run — never reaches `Error`).
    struct FailingReExecuteEngine;
    impl ExecutionEngine for FailingReExecuteEngine {
        fn name(&self) -> &str {
            "test-passthrough"
        }
        fn execute(
            &self,
            _input: &str,
            _ctx: &ExecutionContext,
        ) -> Result<ExecuteResult, ExecutionError> {
            Err(ExecutionError::Other(
                "synthetic PC8 re-execute failure".to_string(),
            ))
        }
        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> quarto_core::engine::LanguageClaim {
            if language == "test-passthrough" {
                quarto_core::engine::LanguageClaim::Primary(1)
            } else {
                quarto_core::engine::LanguageClaim::None
            }
        }
    }

    fn make_failing_registry() -> Arc<EngineRegistry> {
        let mut r = EngineRegistry::new();
        r.register(Arc::new(FailingReExecuteEngine));
        Arc::new(r)
    }

    #[tokio::test]
    async fn pc8_re_execute_failure_sets_error_state_and_emits_diagnostic() {
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(
            "---\nengine: test-passthrough\n---\n\n```{test-passthrough}\n1\n```\n",
        )
        .await;
        let seed_cache = TempDir::with_prefix("c8-seed-cache-").unwrap();
        seed_capture(ctx.clone(), seed_cache.path()).await;

        let initial = ctx.index().get_capture("doc.qmd").unwrap();
        let initial_doc_id = initial.capture_doc_id.clone();

        let sink = Arc::new(diagnostics::DiagnosticSink::new());
        diagnostics::set_sink(sink.clone());

        // A fresh cache dir forces a miss — see the doc comment above.
        let re_execute_cache = TempDir::with_prefix("c8-reexec-cache-").unwrap();
        let response = re_execute_with_registry_and_cache(
            ctx.clone(),
            ReExecuteRequest {
                path: "doc.qmd".to_string(),
            },
            Some(make_failing_registry()),
            &ReExecuteConfig::new(
                crate::config::EnginePolicy::Manual,
                re_execute_cache.path().to_path_buf(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let final_entry = loop {
            let entry = ctx.index().get_capture("doc.qmd").unwrap();
            if entry.state == Some(CaptureState::Error) {
                break entry;
            }
            if std::time::Instant::now() >= deadline {
                panic!(
                    "sidecar did not reach CaptureState::Error within 10s; still {:?}",
                    entry
                );
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        };

        assert_eq!(
            final_entry.capture_doc_id, initial_doc_id,
            "a failed re-execute must not replace the previous (still-valid) capture doc"
        );
        let last_error = final_entry
            .last_error
            .as_deref()
            .expect("last_error must be set on a failed re-execute");
        assert!(
            last_error.contains("synthetic PC8 re-execute failure"),
            "last_error should surface the engine's message; got: {last_error}"
        );

        let diags = sink.get_for_page("doc.qmd");
        assert_eq!(
            diags.len(),
            1,
            "exactly one diagnostic expected for doc.qmd; got {diags:?}"
        );
        assert_eq!(diags[0].code.as_deref(), Some("Q-PREVIEW-RE-1"));
    }

    #[tokio::test]
    async fn re_execute_concurrent_returns_409() {
        reset_in_flight_for_tests();
        let (_tmp, ctx) = build_ctx_with_file(
            "---\nengine: test-passthrough\n---\n\n```{test-passthrough}\n1\n```\n",
        )
        .await;
        let cache_tmp = TempDir::with_prefix("c5-cache-").unwrap();
        seed_capture(ctx.clone(), cache_tmp.path()).await;

        // Manually claim the in-flight slot, then call the handler;
        // it should return 409 without queuing another run.
        in_flight().lock().unwrap().insert("doc.qmd".to_string());

        let response = re_execute_with_registry_and_cache(
            ctx,
            ReExecuteRequest {
                path: "doc.qmd".to_string(),
            },
            Some(make_registry()),
            &ReExecuteConfig::new(
                crate::config::EnginePolicy::Manual,
                cache_tmp.path().to_path_buf(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
}
