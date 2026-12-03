/*
 * tex_goldens/mod.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The golden tier of the TeX fixture corpus (plan 6.3a; the layout rules are
 * in claude-notes/plans/2026-11-18-tex-output-epic/06.3a-fixture-corpus-layout.md).
 */

//! Golden tests for the TeX writers: one module per fixture topic.
//!
//! **Layout.**
//!
//! - Inputs: `tests/fixtures/tex/<topic>/<name>.qmd`, listed with their gates
//!   in that topic's `manifest.toml`.
//! - Snapshots: plain-text `.tex` in `tests/integration/snapshots/`, named
//!   `tex_<topic>__<name>.snap` (use [`assert_tex_snapshot`]).
//! - Modules: `tex_goldens/<topic>.rs`, declared below by the plan that owns
//!   the topic. Each plan owns distinct topics, so the only line two plans
//!   share is its own `mod` declaration here. Keep the list alphabetized.
//!
//! **Gates.** A fixture whose manifest entry lists a gate runs only where the
//! gate is open; [`skip_reason`] says why not. The default tier never fails
//! for an absent optional tool, except under `QUARTO_REQUIRE_TEX=1`, where the
//! TeX gate panics (plan 6.1).

use std::path::PathBuf;

pub mod beamer;
pub mod citations;
pub mod context;
pub mod corpus;
pub mod fixup_annotations;
pub mod fixup_bibliography;
pub mod fixup_floats;
pub mod fixup_framework;
pub mod fixup_margin;
pub mod knitr;
pub mod koma;
pub mod latex_slice;
pub mod layout;
pub mod pdf_standard;
pub mod template_staging;

/// Root of the golden inputs.
pub fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tex")
}

/// Path of a fixture document.
pub fn fixture_path(topic: &str, name: &str) -> PathBuf {
    fixtures_dir().join(topic).join(format!("{name}.qmd"))
}

fn snapshots_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/integration/snapshots")
}

/// Assert `text` against the snapshot `tex_<topic>__<name>.snap`.
///
/// The snapshot path is pinned to `tests/integration/snapshots` and the module
/// prefix is off, as in `pandoc_goldens.rs`, so the file name is exactly the
/// one above. The only normalization is paths: a temporary directory in the
/// text becomes `[TMPDIR]`. The `%quarto-define-uuid:` GUIDs are
/// deterministic and need none.
pub fn assert_tex_snapshot(topic: &str, name: &str, text: &str) {
    let mut settings = insta::Settings::clone_current();
    settings.set_snapshot_path(snapshots_dir());
    settings.set_prepend_module_to_snapshot(false);
    let _guard = settings.bind_to_scope();
    insta::assert_snapshot!(format!("tex_{topic}__{name}"), normalize_paths(text));
}

/// Replace temporary directories in `text` with `[TMPDIR]`: macOS
/// (`/var/folders/.../T/.tmpXXXX`, possibly under `/private`), Linux
/// (`/tmp/.tmpXXXX`) and Windows (`...\\Temp\\.tmpXXXX`).
/// (`insta`'s `filters` feature is not enabled in this workspace.)
pub fn normalize_paths(text: &str) -> String {
    use regex::Regex;
    let unix =
        Regex::new(r"(?:/private)?/(?:var/folders/[^/]+/[^/]+/T|tmp)/\.tmp[A-Za-z0-9]+").unwrap();
    // `\\` or `/` separators, and the `//?/` prefix of a canonical path written into the `.tex`.
    let win = Regex::new(r"(?://\?/)?[A-Za-z]:[\\/][^\s]*[\\/]Temp[\\/]\.tmp[A-Za-z0-9]+").unwrap();
    let text = unix.replace_all(text, "[TMPDIR]");
    win.replace_all(&text, "[TMPDIR]").replace("\r\n", "\n")
}

/// Why a fixture with these manifest `gates` should be skipped here, or `None`
/// when every gate is open.
///
/// `compile`, `context` and `rsvg-convert` go through plan 6.1's TeX gate (which panics
/// under `QUARTO_REQUIRE_TEX=1` when a tool is missing). `network`, `ghostscript`,
/// `r-knitr` and `jupyter` are probed here; `QUARTO_NO_NETWORK=1` closes the network
/// gate without probing.
pub fn skip_reason(gates: &[&str]) -> Option<String> {
    skip_gate(gates).map(|(_, why)| why)
}

/// Whether a closed `gate` is one CI is allowed to leave closed (a tool it does not provide, or
/// a kernel whose absence the allowlist decides), so the skip only ledgers. Every other gate is
/// a precondition CI must satisfy: its skip fails under `QUARTO_REQUIRE_TEX=1`.
pub fn gate_skip_is_ledger_only(gate: &str) -> bool {
    matches!(gate, "r-knitr" | "ghostscript" | "jupyter")
}

/// Skip the calling test when a gate is closed: ledger the skip under the closed gate's id
/// (`skip_allowed` for a ledger-only gate, else `skip_tex`) and return `true`.
pub fn skip_for(gates: &[&str]) -> bool {
    let Some((gate, why)) = skip_gate(gates) else {
        return false;
    };
    if gate_skip_is_ledger_only(gate) {
        quarto_test::skip_allowed(gate, &why);
    } else {
        quarto_test::skip_tex(gate, &why);
    }
    true
}

/// [`skip_reason`] plus the id of the gate that is closed: the manifest gate name, or
/// `tex-gate` for the TeX tools (`compile`, `context`, `rsvg-convert`), which are judged together.
pub fn skip_gate(gates: &[&str]) -> Option<(&'static str, String)> {
    use quarto_test::{TexGate, Tool, tex_gate};
    let mut tools = Vec::new();
    for gate in gates {
        match *gate {
            "compile" => tools.push(Tool::TexEngine),
            "context" => tools.push(Tool::Context),
            "rsvg-convert" => tools.push(Tool::RsvgConvert),
            "network" => {
                if let Some(why) = network_closed() {
                    return Some(("network", why));
                }
            }
            "ghostscript" => {
                if !command_ok("gs", &["--version"]) {
                    return Some(("ghostscript", "ghostscript gate: `gs` not available".into()));
                }
            }
            "r-knitr" => {
                if !command_ok("Rscript", &["-e", "library(knitr)"]) {
                    return Some((
                        "r-knitr",
                        "r-knitr gate: Rscript with knitr not available".into(),
                    ));
                }
            }
            "jupyter" => {
                // A Windows venv (CI's `uv sync`) has `python.exe` but no `python3.exe`.
                let probe = ["-c", "import ipykernel, matplotlib, pandas"];
                if !(command_ok("python3", &probe)
                    || (cfg!(windows) && command_ok("python", &probe)))
                {
                    return Some((
                        "jupyter",
                        "jupyter gate: python3 with ipykernel, matplotlib and pandas not available"
                            .into(),
                    ));
                }
            }
            other => {
                panic!("unknown gate `{other}` (see quarto_test::fixture_manifest::KNOWN_GATES)")
            }
        }
    }
    if tools.is_empty() {
        return None;
    }
    match tex_gate(&tools) {
        TexGate::Skip { reason } => Some(("tex-gate", reason)),
        _ => None,
    }
}

fn command_ok(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The `host:port` the install contacts, from the tree's `tlpkg/texlive.tlpdb`
/// (the `depend opt_location:<url>` line, which is `tlmgr`'s repository).
pub fn repository_endpoint(tlpdb: &str) -> Option<String> {
    let url = tlpdb
        .lines()
        .find_map(|l| l.trim().strip_prefix("depend opt_location:"))?;
    let (default_port, rest) = if let Some(r) = url.strip_prefix("https://") {
        (443, r)
    } else {
        (80, url.strip_prefix("http://")?)
    };
    let authority = rest.split('/').next().filter(|a| !a.is_empty())?;
    Some(if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:{default_port}")
    })
}

/// The endpoint to probe: the repository recorded by the TinyTeX tree the compile would use
/// (a read of one file; no `tlmgr` call, which would write into the tree), else the
/// redirector CI installs from.
fn install_endpoint() -> String {
    quarto_test::tex_gate::ProbeEnv::from_process()
        .distribution()
        .ok()
        .flatten()
        .and_then(|d| d.root)
        .and_then(|root| std::fs::read_to_string(root.join("tlpkg").join("texlive.tlpdb")).ok())
        .and_then(|text| repository_endpoint(&text))
        .unwrap_or_else(|| "mirror.ctan.org:443".to_string())
}

/// `Some(reason)` when the network the on-demand install needs is closed. Under
/// `QUARTO_REQUIRE_TEX=1` a closed network is a precondition CI must satisfy, so it panics
/// instead of skipping.
fn network_closed() -> Option<String> {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    let why = if std::env::var("QUARTO_NO_NETWORK").is_ok_and(|v| v == "1") {
        Some("network gate: QUARTO_NO_NETWORK=1".to_string())
    } else {
        let endpoint = install_endpoint();
        let reachable = endpoint
            .to_socket_addrs()
            .ok()
            .and_then(|mut a| a.next())
            .is_some_and(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok());
        (!reachable).then(|| format!("network gate: {endpoint} is not reachable"))
    };
    if let Some(why) = &why
        && quarto_test::tex_gate::require_tex_from_env()
    {
        panic!("{why} (QUARTO_REQUIRE_TEX=1 requires it)");
    }
    why
}

// ---------------------------------------------------------------------------
// The writer output before any fixup (plan 3.2)
// ---------------------------------------------------------------------------

use std::path::Path;
use std::sync::Arc;

use quarto_core::early::EarlySettings;
use quarto_core::engine::EngineRegistry;
use quarto_core::format::Format;
use quarto_core::pipeline::{build_pandoc_pipeline_stages, run_pipeline};
use quarto_core::project::{DocumentInfo, ProjectContext};
use quarto_core::render::{BinaryDependencies, RenderContext};

/// Render the document `doc_name` in `dir` as `format` through the real Pandoc-hybrid stage
/// list truncated **after `pandoc-write`**, and return the `.tex` text.
///
/// The truncation is the point (plan 3.2 owns this helper): the text is the writer's output
/// before any fixup, so goldens taken through it stay the same when plan 4.1 appends
/// `TexFixupStage` to the `latex` list, and plan 4.1 and the processor plans reuse it.
/// `engines` registers probe engines (for a test that needs an engine's header includes).
pub fn render_dir_to_tex_before_fixup(
    dir: &Path,
    doc_name: &str,
    format: &str,
    engines: Option<Arc<EngineRegistry>>,
) -> String {
    try_render_dir_to_tex_before_fixup(dir, doc_name, format, engines)
        .unwrap_or_else(|e| panic!("pipeline through pandoc-write: {e}"))
}

/// [`render_dir_to_tex_before_fixup`] that returns the pipeline error text instead of panicking
/// (plan 3.4: a missing template partial is an error a test asserts on).
pub fn try_render_dir_to_tex_before_fixup(
    dir: &Path,
    doc_name: &str,
    format: &str,
    engines: Option<Arc<EngineRegistry>>,
) -> Result<String, String> {
    try_render_dir_with_diagnostics(dir, doc_name, format, engines).map(|(tex, _)| tex)
}

/// [`try_render_dir_to_tex_before_fixup`] that also returns the pipeline's diagnostics
/// (plan 3.7: a test asserts on a coded warning).
pub fn try_render_dir_with_diagnostics(
    dir: &Path,
    doc_name: &str,
    format: &str,
    engines: Option<Arc<EngineRegistry>>,
) -> Result<(String, Vec<quarto_error_reporting::DiagnosticMessage>), String> {
    try_render_dir_through(dir, doc_name, format, engines, false)
}

/// Plan 4.1: the `.tex` text after the **whole** stage list, `TexFixupStage` included. The
/// processor plans' unit-level tests need no Pandoc; their end-to-end goldens use this.
pub fn render_to_tex_with_fixup(qmd: &str, format: &str) -> String {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("doc.qmd"), qmd).unwrap();
    try_render_dir_through(temp.path(), "doc.qmd", format, None, true)
        .unwrap_or_else(|e| panic!("pipeline through tex-fixup: {e}"))
        .0
}

/// Shared body: `through_fixup` runs the full list, otherwise the list stops after `pandoc-write`.
pub fn try_render_dir_through(
    dir: &Path,
    doc_name: &str,
    format: &str,
    engines: Option<Arc<EngineRegistry>>,
    through_fixup: bool,
) -> Result<(String, Vec<quarto_error_reporting::DiagnosticMessage>), String> {
    try_render_dir_through_early(
        dir,
        doc_name,
        format,
        &EarlySettings::default(),
        engines,
        through_fixup,
    )
}

/// [`try_render_dir_through`] with the document's early settings (plan 7.3: `pdf-engine:
/// context` chooses the ConTeXt writer for `pdf` before the pipeline starts).
pub fn try_render_dir_through_early(
    dir: &Path,
    doc_name: &str,
    format: &str,
    early: &EarlySettings,
    engines: Option<Arc<EngineRegistry>>,
    through_fixup: bool,
) -> Result<(String, Vec<quarto_error_reporting::DiagnosticMessage>), String> {
    let (input, output, diagnostics) =
        run_stage_list(dir, doc_name, format, early, engines, through_fixup)?;
    // Route Ours (`pdf`, `beamer`) writes `<stem>.tex` beside the source (plan 6.5a); the other
    // routes write the final path.
    let beside = input.with_extension("tex");
    let path = if output.exists() { output } else { beside };
    let tex = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    // Pandoc writes the platform's line ending (CRLF on Windows); the fixup stage and the
    // snapshots use LF. TeX reads both, so the goldens compare LF.
    Ok((tex.replace("\r\n", "\n"), diagnostics))
}

/// Run the whole Pandoc-hybrid stage list (compile included) and return the output path, which
/// is the built file (plan 7.3: the PDF of the gated ConTeXt test).
pub fn render_dir_full(
    dir: &Path,
    doc_name: &str,
    format: &str,
    early: &EarlySettings,
) -> Result<PathBuf, String> {
    run_stage_list(dir, doc_name, format, early, None, true).map(|(_, output, _)| output)
}

type StageRun = (
    PathBuf,
    PathBuf,
    Vec<quarto_error_reporting::DiagnosticMessage>,
);

/// Run the stage list (cut after `pandoc-write` unless `full`) and return the input path, the
/// requested output path and the diagnostics.
fn run_stage_list(
    dir: &Path,
    doc_name: &str,
    format: &str,
    early: &EarlySettings,
    engines: Option<Arc<EngineRegistry>>,
    full: bool,
) -> Result<StageRun, String> {
    let through_fixup = full;
    let dir = dir.canonicalize().unwrap();
    let input = dir.join(doc_name);
    let project = ProjectContext {
        dir: dir.clone(),
        is_single_file: true,
        files: vec![DocumentInfo::from_path(&input)],
        output_dir: dir.clone(),
        ..Default::default()
    };
    let format =
        Format::resolve(format, early).unwrap_or_else(|e| panic!("format `{format}`: {e}"));
    let output = dir.join(format!("out.{}", format.output_extension));
    let doc = DocumentInfo::from_path(&input).with_output(output.clone());
    let binaries = BinaryDependencies::new();
    let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
    ctx.engine_registry_override = engines;
    let stages = build_pandoc_pipeline_stages(format.identifier);
    let end = stages
        .iter()
        .position(|s| s.name() == "pandoc-write")
        .expect("pandoc-write in the Pandoc stage list");
    let stages: Vec<_> = if through_fixup {
        stages
    } else {
        stages.into_iter().take(end + 1).collect()
    };
    let content = std::fs::read(&input).unwrap();
    let runtime = Arc::new(quarto_system_runtime::NativeRuntime::new());
    let (_, diagnostics) = pollster::block_on(run_pipeline(
        &content,
        &input.to_string_lossy(),
        &mut ctx,
        runtime,
        stages,
    ))
    .map_err(|e| e.to_string())?;
    Ok((input, output, diagnostics))
}

/// [`render_to_tex_before_fixup`] that also returns the diagnostics.
pub fn render_to_tex_with_diagnostics(
    qmd: &str,
    format: &str,
    files: &[(&str, &str)],
) -> (String, Vec<quarto_error_reporting::DiagnosticMessage>) {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("doc.qmd"), qmd).unwrap();
    for (name, text) in files {
        std::fs::write(temp.path().join(name), text).unwrap();
    }
    try_render_dir_with_diagnostics(temp.path(), "doc.qmd", format, None)
        .unwrap_or_else(|e| panic!("pipeline through pandoc-write: {e}"))
}

/// [`render_dir_to_tex_before_fixup`] for a document given as text (written to `doc.qmd` in a
/// fresh temporary directory).
pub fn render_to_tex_before_fixup(qmd: &str, format: &str) -> String {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("doc.qmd"), qmd).unwrap();
    render_dir_to_tex_before_fixup(temp.path(), "doc.qmd", format, None)
}

/// [`render_dir_to_tex_before_fixup`] for the fixture `<topic>/<name>.qmd`: the topic directory
/// is copied beside the document, so its bibliography and images resolve.
pub fn render_fixture_to_tex_before_fixup(topic: &str, name: &str, format: &str) -> String {
    let temp = tempfile::TempDir::new().unwrap();
    copy_dir(&fixtures_dir().join(topic), temp.path());
    render_dir_to_tex_before_fixup(temp.path(), &format!("{name}.qmd"), format, None)
}

fn copy_dir(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.path().is_dir() {
            std::fs::create_dir_all(&dest).unwrap();
            copy_dir(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}

#[cfg(test)]
mod normalize_paths_tests {
    use super::normalize_paths;

    #[test]
    fn a_windows_temp_dir_in_any_spelling_becomes_the_placeholder() {
        // Backslashes (a native diagnostic) and forward slashes with the `//?/` verbatim prefix
        // (a canonical path written into the `.tex`) name the same directory.
        for dir in [
            r"C:\Users\runneradmin\AppData\Local\Temp\.tmpU357WU",
            "C:/Users/runneradmin/AppData/Local/Temp/.tmpU357WU",
            "//?/C:/Users/runneradmin/AppData/Local/Temp/.tmpU357WU",
        ] {
            let text = format!("{{{dir}/out_files/dot.png}}");
            assert_eq!(
                normalize_paths(&text),
                "{[TMPDIR]/out_files/dot.png}",
                "{dir}"
            );
        }
    }
}
