//! Plan 1.6: the resolved `PandocTarget` is attached to `Format` through one
//! constructor, `Format::resolve`, so a call site that forgets it fails a test
//! instead of surfacing in a hand test.

use std::path::Path;
use std::sync::Arc;

use quarto_core::early::EarlySettings;
use quarto_core::format::{Format, FormatIdentifier, FormatResolveError};
use quarto_core::pandoc_target::PandocTarget;
use quarto_core::pipeline::{build_pandoc_request_stages, run_pipeline};
use quarto_core::project::{DocumentInfo, ProjectContext};
use quarto_core::render::{BinaryDependencies, RenderContext};

const DOC: &[u8] = b"---\ntitle: T\n---\n\n# Hi\n\nSome *text*.\n";

/// Run the pre-write pipeline with `PandocPrepareStage` over `format` and
/// return the pipeline result as a string error on failure.
fn run_prepare(format: &Format) -> Result<(), String> {
    let dir = Path::new("/nonexistent/proj");
    let input = dir.join("doc.qmd");
    let project = ProjectContext {
        dir: dir.to_path_buf(),
        is_single_file: true,
        files: vec![DocumentInfo::from_path(&input)],
        output_dir: dir.to_path_buf(),
        ..Default::default()
    };
    let doc = DocumentInfo::from_path(&input)
        .with_output(dir.join(format!("doc.{}", format.output_extension)));
    let binaries = BinaryDependencies::new();
    let mut ctx = RenderContext::new(&project, &doc, format, &binaries);
    let stages = build_pandoc_request_stages(Vec::new().into());
    let runtime = Arc::new(quarto_system_runtime::NativeRuntime::new());
    pollster::block_on(run_pipeline(
        DOC,
        &input.to_string_lossy(),
        &mut ctx,
        runtime,
        stages,
    ))
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[test]
fn prepare_fails_when_a_hybrid_format_has_no_target() {
    // `from_format_string` leaves the target unattached.
    let bare = Format::from_format_string("typst").unwrap();
    let err = run_prepare(&bare).expect_err("a hybrid format without a target must not prepare");
    assert!(
        err.contains("pandoc target") && err.contains("Format::resolve"),
        "error names the missing target and the constructor: {err}"
    );
}

#[test]
fn prepare_succeeds_for_a_resolved_hybrid_format() {
    let resolved = Format::resolve("typst", &EarlySettings::default()).unwrap();
    run_prepare(&resolved).expect("a resolved format prepares");
}

#[test]
fn from_format_string_never_attaches_a_target() {
    for id in FormatIdentifier::ALL {
        let f = Format::from_format_string(id.as_str()).unwrap();
        assert!(f.pandoc_target.is_none(), "{}", id.as_str());
    }
}

#[test]
fn resolve_attaches_the_target_for_every_hybrid_identifier_and_none_otherwise() {
    for id in FormatIdentifier::ALL {
        let f = Format::resolve(id.as_str(), &EarlySettings::default()).unwrap();
        assert_eq!(
            f.pandoc_target,
            PandocTarget::for_identifier(*id),
            "{}",
            id.as_str()
        );
        assert_eq!(f.pandoc_target.is_some(), id.is_pandoc_hybrid());
    }
}

#[test]
fn resolve_attaches_the_target_for_extension_and_unknown_formats() {
    let f = Format::resolve("acme-typst", &EarlySettings::default()).unwrap();
    assert_eq!(f.pandoc_target, Some(PandocTarget::Typst));
    let f = Format::resolve("q2-preview", &EarlySettings::default()).unwrap();
    assert_eq!(f.pandoc_target, None);
    match Format::resolve("no-such-format", &EarlySettings::default()) {
        Err(FormatResolveError::Unknown(msg)) => assert_eq!(msg, "Unknown format: no-such-format"),
        other => panic!("expected Unknown, got {other:?}"),
    }
}

/// Files that build a render `Format` and so must use `Format::resolve`.
const RESOLVE_SITES: &[&str] = &[
    "quarto-core/src/render_to_file.rs",
    "quarto-core/src/pandoc_request/render.rs",
    "quarto-core/src/project/orchestrator.rs",
    "quarto-core/src/project/book/multi_file_html.rs",
    "quarto-preview/src/render_helper.rs",
    "quarto-test/src/runner.rs",
    "quarto/src/commands/render.rs",
    "wasm-quarto-hub-client/src/lib.rs",
];

/// The only production files that may still call
/// `Format::from_format_string`. A new site fails
/// `every_from_format_string_call_site_is_accounted_for`: route it through
/// `Format::resolve` (and list it above), or list it here with the reason it
/// never reaches a pandoc-hybrid stage: each one only probes a format's
/// identifier or extension, or renders through the native pipeline.
const NEVER_HYBRID: &[&str] = &[
    "quarto-core/src/pandoc_request/formats.rs",
    "quarto-core/src/engine/preview_record.rs",
    "quarto-core/src/project/book/static_analyzer.rs",
    "quarto/src/commands/get_config.rs",
    "quarto/src/commands/publish.rs",
    "quarto-lsp-core/src/analysis.rs",
    // Hands the format to `analyze_in_project`, which runs the analysis
    // pipeline (ingest and profile), never a pandoc-hybrid stage.
    "quarto-lsp-project/src/session.rs",
    "perf-harness/src/bin/parse_corpus.rs",
    "perf-harness/src/bin/parse_qmd_to_ast.rs",
    "perf-harness/src/bin/vfs_flush.rs",
];

fn production_part(src: &str) -> &str {
    // Test modules sit at the end of a file; `#[cfg(test)]` starts them.
    let cut = src
        .lines()
        .scan(0usize, |off, l| {
            let at = *off;
            *off += l.len() + 1;
            Some((at, l))
        })
        .find(|(_, l)| {
            let t = l.trim();
            t.starts_with("#[cfg(") && t.contains("test") && !t.contains("not(test")
        });
    cut.map_or(src, |(at, _)| &src[..at])
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn every_from_format_string_call_site_is_accounted_for() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates).unwrap().flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            collect(&src, &mut files);
        }
    }
    let mut found = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(crates)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "quarto-core/src/format.rs" || rel.ends_with("/tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        if production_part(&text).contains("Format::from_format_string(") {
            found.push(rel);
        }
    }
    found.sort();
    let unlisted: Vec<_> = found
        .iter()
        .filter(|f| !NEVER_HYBRID.contains(&f.as_str()))
        .collect();
    let stale: Vec<_> = NEVER_HYBRID
        .iter()
        .filter(|f| !found.iter().any(|g| g == **f))
        .collect();
    assert!(
        unlisted.is_empty() && stale.is_empty(),
        "unlisted call sites: {unlisted:?}; stale rows: {stale:?}"
    );
}

#[test]
fn every_resolve_site_calls_the_constructor() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for file in RESOLVE_SITES {
        let text = std::fs::read_to_string(crates.join(file)).unwrap();
        assert!(
            production_part(&text).contains("Format::resolve("),
            "{file} is listed as a resolve site but never calls Format::resolve"
        );
    }
}
