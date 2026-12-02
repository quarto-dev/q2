/*
 * tex_pdf_render.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.5a of the TeX output epic: `q2 render --to pdf` through the real binary.
 */

//! `format: pdf` end to end (plan 6.5a): the in-place build of Quarto 1's recipe, driven through
//! the `q2` binary. The tests that need a TeX engine pass through [`quarto_test::tex_gate`]: they
//! skip with a visible reason when TeX is missing, and fail when `QUARTO_REQUIRE_TEX=1`.
//!
//! The interim error of route Pandoc (D49) needs no engine: the refusal comes before Pandoc
//! runs. Plan 7.3 removed the one for the ConTeXt family.

use std::path::{Path, PathBuf};
use std::process::Command;

use quarto_test::Tool;
use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

/// A 1x1 PNG, for the relative-image fixture.
const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc, 0xcf, 0xc0, 0x50,
    0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn write(path: &Path, contents: impl AsRef<[u8]>) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn canonical(p: &Path) -> PathBuf {
    // `dunce`: on Windows `canonicalize` gives a `\\?\` path, which breaks `USERPROFILE`.
    dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// `q2 render <args>` from `cwd`, with the engine directory (when the gate found it off `PATH`)
/// in front of `PATH`.
fn q2(cwd: &Path, engine_dir: Option<&Path>, args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(cwd).arg("render").args(args);
    if let Some(dir) = engine_dir {
        let mut paths = vec![dir.to_path_buf()];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(paths).unwrap());
    }
    cmd.output().expect("spawn q2")
}

fn text(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The files (not directories) directly inside `dir`, sorted.
fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn pdf_text(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(bytes.starts_with(b"%PDF-"), "not a PDF: {}", path.display());
    pdf_extract::extract_text(path).expect("extract the PDF text")
}

/// The gate for the tests that build a PDF: `None` when TeX is missing and the test skips.
fn engine() -> Option<Option<PathBuf>> {
    quarto_test::tex_gate_or_skip(&[Tool::TexEngine])
}

/// The success path: the PDF is built beside the source, renamed to the requested path, and
/// nothing else is left (the `.tex`, `.aux` and `.log` are gone).
#[test]
fn pdf_builds_in_place_and_leaves_only_the_pdf() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: Hello\nformat: pdf\n---\n\n## Intro\n\nBodyTextMarker with *emphasis*.\n",
    );
    let out = q2(&dir, engine_dir.as_deref(), &["doc.qmd", "--to", "pdf"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(files_in(&dir), ["doc.pdf", "doc.qmd"], "{}", text(&out));
    assert!(
        pdf_text(&dir.join("doc.pdf")).contains("BodyTextMarker"),
        "{}",
        text(&out)
    );
}

/// The case in-place builds exist for: a document in a subfolder, rendered from the root, with a
/// relative `\input` and a relative image. TeX does not search `TEXINPUTS` for `../` names, so
/// this works only because the engine's working directory is the document's directory.
#[test]
fn a_subfolder_document_finds_its_relative_input_and_image() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let root = canonical(tmp.path());
    write(
        &root.join("shared/part.tex"),
        "SharedPartMarker from the sibling folder.\n",
    );
    write(&root.join("sub/figs/a.png"), PNG_1X1);
    write(
        &root.join("sub/doc.qmd"),
        "---\ntitle: Sub\nformat: pdf\n---\n\n```{=latex}\n\\input{../shared/part}\n```\n\n![A figure](figs/a.png)\n",
    );
    let out = q2(
        &root,
        engine_dir.as_deref(),
        &["sub/doc.qmd", "--to", "pdf"],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        pdf_text(&root.join("sub/doc.pdf")).contains("SharedPartMarker"),
        "{}",
        text(&out)
    );
    let stray: Vec<String> = files_in(&root.join("sub"))
        .into_iter()
        .filter(|f| f.ends_with(".tex") || f.ends_with(".aux") || f.ends_with(".log"))
        .collect();
    assert!(stray.is_empty(), "stray build files: {stray:?}");
}

/// The vendored `pdf-images.lua` tests `file.exists(image.src)` and writes converted SVGs relative
/// to Pandoc's working directory, so a document in a subfolder rendered from the project root
/// finds `figs/a.svg` only because the Pandoc child runs in the source's directory (Quarto 1
/// `pandoc.ts:380`). Needs `rsvg-convert`.
#[test]
fn a_subfolder_svg_is_converted_relative_to_the_source() {
    let Some(engine_dir) = quarto_test::tex_gate_or_skip(&[Tool::TexEngine, Tool::RsvgConvert])
    else {
        return;
    };
    let tmp = TempDir::new().unwrap();
    let root = canonical(tmp.path());
    write(
        &root.join("sub/figs/a.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"><rect width=\"40\" height=\"40\" fill=\"red\"/></svg>\n",
    );
    write(
        &root.join("sub/doc.qmd"),
        "---\ntitle: Svg\nformat: pdf\n---\n\nSvgBodyMarker.\n\n![A vector figure](figs/a.svg)\n",
    );
    let out = q2(
        &root,
        engine_dir.as_deref(),
        &["sub/doc.qmd", "--to", "pdf"],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        pdf_text(&root.join("sub/doc.pdf")).contains("SvgBodyMarker"),
        "{}",
        text(&out)
    );
    assert!(
        !text(&out).contains("rsvg-convert"),
        "the converter should have found the SVG: {}",
        text(&out)
    );
}

/// A project `output-dir`: the PDF reaches the output tree by rename, and neither the `.tex`
/// nor any auxiliary file is copied or left there.
#[test]
fn a_project_output_dir_receives_only_the_pdf() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let root = canonical(tmp.path());
    write(&root.join("_quarto.yml"), "project:\n  output-dir: out\n");
    write(
        &root.join("doc.qmd"),
        "---\ntitle: Out\nformat: pdf\n---\n\nOutDirMarker.\n",
    );
    let out = q2(&root, engine_dir.as_deref(), &["--to", "pdf"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(files_in(&root.join("out")), ["doc.pdf"], "{}", text(&out));
    assert!(pdf_text(&root.join("out/doc.pdf")).contains("OutDirMarker"));
    let stray: Vec<String> = files_in(&root)
        .into_iter()
        .filter(|f| f.ends_with(".tex") || f.ends_with(".aux") || f.ends_with(".log"))
        .collect();
    assert!(
        stray.is_empty(),
        "stray build files in the source tree: {stray:?}"
    );
}

/// `latex-auto-mk: false` (plan 6.9): Pandoc builds the PDF itself. No `.tex` is left beside the
/// source (Pandoc compiles in its own temporary directory), no fixup runs, and the keys that
/// only q2's compile loop reads are named in a quiet notice.
#[test]
fn the_pandoc_route_builds_the_pdf_and_names_the_ignored_keys() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  pdf:\n    latex-auto-mk: false\n    latex-min-runs: 2\n    latex-clean: false\n---\n\nPandocRouteMarker.\n",
    );
    let out = q2(&dir, engine_dir.as_deref(), &["doc.qmd", "--to", "pdf"]);
    let all = text(&out);
    assert!(out.status.success(), "{all}");
    assert_eq!(files_in(&dir), ["doc.pdf", "doc.qmd"], "{all}");
    assert!(
        pdf_text(&dir.join("doc.pdf")).contains("PandocRouteMarker"),
        "{all}"
    );
    assert!(
        all.contains("latex-min-runs"),
        "the notice names the key: {all}"
    );
    assert!(
        all.contains("latex-clean"),
        "the notice names the key: {all}"
    );
    assert!(!all.contains("not yet implemented"), "{all}");
}

/// Without any ignored key there is no notice.
#[test]
fn the_pandoc_route_is_silent_when_no_ignored_key_is_set() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  pdf:\n    latex-auto-mk: false\n---\n\nQuietMarker.\n",
    );
    let out = q2(&dir, engine_dir.as_deref(), &["doc.qmd", "--to", "pdf"]);
    let all = text(&out);
    assert!(out.status.success(), "{all}");
    assert!(!all.contains("ignored"), "no notice: {all}");
}

/// A relative `\input` and an image beside the document build through the Pandoc route, which
/// needs the Pandoc child's working directory to be the document's directory.
#[test]
fn the_pandoc_route_finds_a_relative_input_and_image() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let root = canonical(tmp.path());
    write(
        &root.join("shared/part.tex"),
        "SharedPartMarker from the sibling folder.\n",
    );
    write(&root.join("sub/figs/a.png"), PNG_1X1);
    write(
        &root.join("sub/doc.qmd"),
        "---\ntitle: Sub\nformat:\n  pdf:\n    latex-auto-mk: false\n---\n\n```{=latex}\n\\input{../shared/part}\n```\n\n![A figure](figs/a.png)\n",
    );
    let out = q2(
        &root,
        engine_dir.as_deref(),
        &["sub/doc.qmd", "--to", "pdf"],
    );
    let all = text(&out);
    assert!(out.status.success(), "{all}");
    assert!(
        pdf_text(&root.join("sub/doc.pdf")).contains("SharedPartMarker"),
        "{all}"
    );
    assert_eq!(files_in(&root.join("sub")), ["doc.pdf", "doc.qmd"], "{all}");
}

/// A missing package on this route ends in Pandoc's own failure, `Q-20-3`, with its stderr and
/// no hint of q2's (the route has no auto-install).
#[test]
fn the_pandoc_route_reports_a_missing_package_as_pandocs_own_error() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  pdf:\n    latex-auto-mk: false\n    include-in-header:\n      - text: \\usepackage{q2nosuchpackage}\n---\n\nBody.\n",
    );
    let out = q2(&dir, engine_dir.as_deref(), &["doc.qmd", "--to", "pdf"]);
    let all = text(&out);
    assert!(!out.status.success(), "{all}");
    assert!(all.contains("Q-20-3"), "{all}");
    assert!(
        all.contains("q2nosuchpackage.sty"),
        "Pandoc's stderr: {all}"
    );
    assert!(!all.contains("latex-auto-install"), "no q2 hint: {all}");
    assert!(!all.contains("Q-28-7"), "{all}");
}

/// With no TeX at all, q2's own `tex` error (code 4 or 5) comes before Pandoc's generic "not
/// found, please select a different --pdf-engine".
#[test]
fn the_pandoc_route_without_tex_gives_q2s_own_error_first() {
    let Some(pandoc) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| {
            d.join(if cfg!(windows) {
                "pandoc.exe"
            } else {
                "pandoc"
            })
        })
        .find(|p| p.is_file())
    else {
        quarto_test::skip_tex("pandoc", "pandoc is not on PATH");
        return;
    };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  pdf:\n    latex-auto-mk: false\n---\n\nHi.\n",
    );
    let out = Command::new(Q2_BIN)
        .current_dir(&dir)
        .args(["render", "doc.qmd", "--to", "pdf"])
        .env("PATH", "")
        .env("QUARTO_PANDOC", pandoc)
        .env("HOME", &dir)
        // Windows looks for TinyTeX under `%APPDATA%\TinyTeX`, where CI installs it.
        .env("USERPROFILE", &dir)
        .env("APPDATA", &dir)
        // CI points TINYTEX_DIR at its TeX tree, which would let the render find TeX.
        .env_remove("TINYTEX_DIR")
        .output()
        .expect("spawn q2");
    let all = text(&out);
    assert!(!out.status.success(), "{all}");
    assert!(all.contains("Q-28-4") || all.contains("Q-28-5"), "{all}");
    assert!(!all.contains("please select a different"), "{all}");
    assert!(!all.contains("not yet implemented"), "{all}");
}

/// Removing the interim error leaves the refusals of plans 2.1 and 2.2 as they were: an engine
/// outside the set, a path, and `typst` are still `Q-28-1` on the Pandoc route.
#[test]
fn the_pandoc_route_keeps_the_engine_refusals() {
    for engine_value in ["wkhtmltopdf", "/usr/bin/xelatex", "typst"] {
        let tmp = TempDir::new().unwrap();
        let dir = canonical(tmp.path());
        write(
            &dir.join("doc.qmd"),
            format!(
                "---\ntitle: T\nformat:\n  pdf:\n    latex-auto-mk: false\n    pdf-engine: {engine_value}\n---\n\nhi\n"
            ),
        );
        let out = q2(&dir, None, &["doc.qmd", "--to", "pdf"]);
        assert!(!out.status.success(), "{}", text(&out));
        assert!(
            text(&out).contains("Q-28-1"),
            "{engine_value}: {}",
            text(&out)
        );
    }
}

/// `pdf-engine: context` is the ConTeXt family (plan 7.3): one `context` run from the document's
/// directory, the PDF delivered and the `.tex` removed. A fake `context` (a script that records
/// its arguments and writes the PDF) stands in for the binary, so the recipe through the real
/// `q2` is pinned on every machine; the real binary has its own gated test
/// (`tex_goldens::context`).
#[cfg(unix)]
#[test]
fn the_context_family_builds_with_one_context_run() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    let bin = dir.join("fakebin");
    write(
        &bin.join("context"),
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > ../args.txt\n\
         pwd > ../cwd.txt\nstem=\"${1%.tex}\"\necho '%PDF-fake' > \"$stem.pdf\"\n",
    );
    std::fs::set_permissions(bin.join("context"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let work = dir.join("work");
    write(
        &work.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  pdf:\n    pdf-engine: context\n---\n\nhi\n",
    );
    let out = q2(&work, Some(&bin), &["doc.qmd", "--to", "pdf"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(files_in(&work), ["doc.pdf", "doc.qmd"], "{}", text(&out));
    let args = std::fs::read_to_string(dir.join("args.txt")).unwrap();
    assert_eq!(
        args.lines().collect::<Vec<_>>(),
        ["doc.tex", "--purgeall", "--batchmode"]
    );
    let cwd = std::fs::read_to_string(dir.join("cwd.txt")).unwrap();
    assert_eq!(canonical(Path::new(cwd.trim())), work);
}

/// An engine outside the dispatch's set stays a coded refusal (Q-28-1), "not supported".
#[test]
fn an_unknown_engine_is_still_a_coded_refusal() {
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  pdf:\n    pdf-engine: wkhtmltopdf\n---\n\nhi\n",
    );
    let out = q2(&dir, None, &["doc.qmd", "--to", "pdf"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Q-28-1"), "{}", text(&out));
}
