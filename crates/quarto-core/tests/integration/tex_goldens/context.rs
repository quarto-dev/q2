/*
 * tex_goldens/context.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `context` topic (plan 7.3): ConTeXt source and the ConTeXt-engine PDF through the real
 * Pandoc-hybrid stage list.
 */

//! Goldens and checks for the `context` writer: `format: context` (source, route None) and
//! `format: pdf` with `pdf-engine: context` (the writer of route Ours). ConTeXt has no template
//! tree, no fixups and none of the LaTeX defaults, so the checks pin what must be *absent* as
//! much as what is present. Snapshots: `tex_context__*.snap`. The PDF build is gated on the
//! `context` binary (plan 6.2): a missing binary skips, and `QUARTO_REQUIRE_TEX=1` fails.

use super::*;

const TOPIC: &str = "context";

fn early_context() -> EarlySettings {
    EarlySettings {
        pdf_engine: Some("context".to_string()),
        ..Default::default()
    }
}

/// The ConTeXt source of `qmd` as `format` (no early settings), before any later stage.
fn render(front_matter: &str, body: &str, format: &str) -> String {
    render_to_tex_before_fixup(&format!("---\n{front_matter}\n---\n\n{body}\n"), format)
}

/// The writer's output of `qmd` as `pdf` with `pdf-engine: context`.
fn render_pdf_route(qmd: &str, files: &[(&str, &str)]) -> String {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("doc.qmd"), qmd).unwrap();
    for (name, text) in files {
        std::fs::write(temp.path().join(name), text).unwrap();
    }
    try_render_dir_through_early(temp.path(), "doc.qmd", "pdf", &early_context(), None, false)
        .unwrap_or_else(|e| panic!("pipeline through pandoc-write: {e}"))
        .0
}

const BODY: &str = "# Introduction\n\nText with *emphasis* and **strong**.\n\n::: {.callout-note}\n## A note\n\nThe callout body.\n:::\n";

#[test]
fn source_document_golden() {
    let tex = render("title: ConTeXt source", BODY, "context");
    assert_tex_snapshot(TOPIC, "source", &tex);
}

#[test]
fn the_source_is_a_context_document() {
    let tex = render("title: T", BODY, "context");
    assert!(tex.contains("\\starttext"), "{tex}");
    assert!(tex.contains("\\stoptext"), "{tex}");
    assert!(!tex.contains("\\documentclass"), "{tex}");
}

/// `format: context` takes none of the LaTeX extras (decision D13: the family comes from the
/// format, not from Quarto 1's accident of inheriting them): no link colors, no `graphics` or
/// `block-headings` variables, and no LaTeX `pdf-engine` default in the metadata.
#[test]
fn no_latex_defaults_leak_into_the_source() {
    let tex = render(
        "title: T",
        "See [a link](https://example.com).\n",
        "context",
    );
    assert!(!tex.contains("color=blue"), "{tex}");
    assert!(!tex.contains("colorlinks"), "{tex}");
    assert!(!tex.contains("lualatex"), "{tex}");
}

/// The `pdf` format with `pdf-engine: context` writes the same ConTeXt, beside the source.
#[test]
fn the_pdf_route_writes_context_source_beside_the_document() {
    let tex = render_pdf_route(
        &format!("---\ntitle: T\nformat:\n  pdf:\n    pdf-engine: context\n---\n\n{BODY}"),
        &[],
    );
    assert!(tex.contains("\\starttext"), "{tex}");
    assert!(!tex.contains("\\documentclass"), "{tex}");
}

/// Plan 7.3: the filters run for `FORMAT == "context"`, and a callout renders without LaTeX raw
/// blocks leaking (Pandoc's ConTeXt writer ignores `{=latex}` raw blocks; the vendored Lua has
/// no ConTeXt branch, so the generic renderers produce the callout).
#[test]
fn filters_run_for_the_context_format_and_no_latex_leaks() {
    let probe = "function Pandoc(doc)\n  doc.blocks:insert(pandoc.Para{pandoc.Str('FORMAT-IS-' .. FORMAT)})\n  return doc\nend\n";
    let qmd = format!(
        "---\ntitle: T\nfilters:\n  - probe.lua\nformat:\n  pdf:\n    pdf-engine: context\n---\n\n{BODY}"
    );
    let tex = render_pdf_route(&qmd, &[("probe.lua", probe)]);
    assert!(tex.contains("FORMAT-IS-context"), "{tex}");
    assert!(tex.contains("The callout body."), "{tex}");
    for leaked in [
        "tcolorbox",
        "\\begin{",
        "\\end{",
        "\\textbf{",
        "callout-note",
    ] {
        assert!(!tex.contains(leaked), "`{leaked}` leaked:\n{tex}");
    }
}

/// The document's `include-in-header` file reaches the ConTeXt preamble once, as a `context` raw
/// block (Pandoc's ConTeXt template prints `header-includes`, and its writer drops `{=latex}`
/// blocks, which is what the LaTeX fold would have produced).
#[test]
fn include_in_header_reaches_the_context_preamble_once() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("pre.tex"), "\\setupbodyfont[12pt]\n").unwrap();
    std::fs::write(
        temp.path().join("doc.qmd"),
        "---\ntitle: T\ninclude-in-header: pre.tex\n---\n\nBody.\n",
    )
    .unwrap();
    let tex = render_dir_to_tex_before_fixup(temp.path(), "doc.qmd", "context", None);
    assert_eq!(tex.matches("\\setupbodyfont[12pt]").count(), 1, "{tex}");
}

/// `format: context` writes the source as the deliverable: its stage list ends with the write,
/// with no fixup and no compile; the `pdf` list is unchanged.
#[test]
fn the_context_stage_list_ends_with_the_write() {
    use quarto_core::format::FormatIdentifier;
    use quarto_core::pipeline::build_pandoc_pipeline_stages;
    let names = |id| -> Vec<String> {
        build_pandoc_pipeline_stages(id)
            .iter()
            .map(|s| s.name().to_string())
            .collect()
    };
    let context = names(FormatIdentifier::Context);
    assert_eq!(context.last().map(String::as_str), Some("pandoc-write"));
    assert!(!context.contains(&"tex-fixup".to_string()), "{context:?}");
    assert!(!context.contains(&"tex-compile".to_string()), "{context:?}");
    let pdf = names(FormatIdentifier::Pdf);
    assert_eq!(pdf.last().map(String::as_str), Some("tex-compile"));
}

/// The fixtures of this topic are listed, and the source fixture renders as ConTeXt.
#[test]
fn the_fixtures_are_listed_and_the_source_fixture_renders() {
    let entries = load_manifest(&fixtures_dir().join(TOPIC)).unwrap();
    let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, ["context-source.qmd", "context-pdf.qmd"]);
    let tex = render_fixture_to_tex_before_fixup(TOPIC, "context-source", "context");
    assert!(tex.contains("\\starttext"), "{tex}");
    assert!(tex.contains("The callout body."), "{tex}");
}

use quarto_test::fixture_manifest::load_manifest;

/// Put a fake `context` (a shell script that records how it was run and writes the PDF) first on
/// `PATH` for this process, and return the directory that holds its records. The real binary is
/// not needed to pin the recipe through the real stage list.
#[cfg(unix)]
fn install_fake_context(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = bin.join("context");
    std::fs::write(
        &script,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$FAKE_CONTEXT_LOG/args.txt\"\npwd > \"$FAKE_CONTEXT_LOG/cwd.txt\"\nstem=\"${1%.tex}\"\necho '%PDF-fake' > \"$stem.pdf\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    // SAFETY: nextest runs each test in its own process, so no other thread reads the
    // environment.
    unsafe {
        std::env::set_var("PATH", std::env::join_paths(paths).unwrap());
        std::env::set_var("FAKE_CONTEXT_LOG", dir);
    }
}

/// The whole `pdf` route with `pdf-engine: context`, through the real stage list with a fake
/// `context` on `PATH`: the recipe's argument vector (the input, the document's
/// `pdf-engine-opts`, then `--purgeall --batchmode`), the document's directory as the working
/// directory, `latex-output-dir` ignored, and the delivery of the PDF with the `.tex` removed.
#[cfg(unix)]
#[test]
fn the_pdf_route_runs_the_context_recipe() {
    let temp = tempfile::TempDir::new().unwrap();
    let logs = tempfile::TempDir::new().unwrap();
    install_fake_context(logs.path());
    std::fs::write(
        temp.path().join("doc.qmd"),
        "---\ntitle: T\npdf-engine-opts:\n  - !str --synctex\nlatex-output-dir: build\n---\n\nBody.\n",
    )
    .unwrap();
    let output = render_dir_full(temp.path(), "doc.qmd", "pdf", &early_context())
        .unwrap_or_else(|e| panic!("full pipeline: {e}"));
    let dir = temp.path().canonicalize().unwrap();
    assert_eq!(output, dir.join("out.pdf"));
    assert!(output.is_file(), "the PDF was not delivered");
    assert!(!dir.join("doc.tex").exists(), "the .tex stays");
    assert!(
        !dir.join("build").exists(),
        "latex-output-dir applied to ConTeXt"
    );
    let args = std::fs::read_to_string(logs.path().join("args.txt")).unwrap();
    assert_eq!(
        args.lines().collect::<Vec<_>>(),
        ["doc.tex", "--synctex", "--purgeall", "--batchmode"]
    );
    let cwd = std::fs::read_to_string(logs.path().join("cwd.txt")).unwrap();
    assert_eq!(Path::new(cwd.trim()).canonicalize().unwrap(), dir);
}

/// `keep-tex: true` keeps the ConTeXt source beside the document.
#[cfg(unix)]
#[test]
fn keep_tex_keeps_the_context_source() {
    let temp = tempfile::TempDir::new().unwrap();
    let logs = tempfile::TempDir::new().unwrap();
    install_fake_context(logs.path());
    std::fs::write(
        temp.path().join("doc.qmd"),
        "---\ntitle: T\nkeep-tex: true\n---\n\nBody.\n",
    )
    .unwrap();
    render_dir_full(temp.path(), "doc.qmd", "pdf", &early_context())
        .unwrap_or_else(|e| panic!("full pipeline: {e}"));
    let tex = std::fs::read_to_string(temp.path().join("doc.tex")).unwrap();
    assert!(tex.contains("\\starttext"), "{tex}");
}

/// A real build (gated on the `context` binary): the `.tex` fixture's PDF appears at the
/// requested path, the intermediate `.tex` is gone, and `--purgeall` left no `.tuc`.
#[test]
fn the_pdf_fixture_builds_with_the_context_binary() {
    use quarto_test::{TexGate, Tool, tex_gate};
    let engine_dir = match tex_gate(&[Tool::Context]) {
        TexGate::Skip { reason } => {
            eprintln!("SKIPPED (TeX gate): {reason}");
            return;
        }
        TexGate::Run { engine_dir, .. } => engine_dir,
    };
    if let Some(dir) = engine_dir {
        let mut paths = vec![dir];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        // SAFETY: nextest runs each test in its own process, so no other thread reads the
        // environment.
        unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
    }
    let temp = tempfile::TempDir::new().unwrap();
    copy_dir(&fixtures_dir().join(TOPIC), temp.path());
    let dir = temp.path().canonicalize().unwrap();
    let output = render_dir_full(&dir, "context-pdf.qmd", "pdf", &early_context())
        .unwrap_or_else(|e| panic!("full pipeline: {e}"));
    let bytes = std::fs::read(&output).unwrap_or_else(|e| panic!("{}: {e}", output.display()));
    assert!(bytes.starts_with(b"%PDF"), "not a PDF");
    assert!(!dir.join("context-pdf.tex").exists(), "the .tex stays");
    assert!(
        !dir.join("context-pdf.tuc").exists(),
        "--purgeall left a .tuc"
    );
}
