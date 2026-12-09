/*
 * tex_matrix.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 7.4 of the TeX output epic: the end-to-end fixture matrix.
 */

//! The TeX family end to end through the real `q2` binary (plan 7.4): the fixture corpus of
//! plans 6.3b, 4.x and 7.3 compiled to PDF, plus the command-line and project cases the
//! corpus cannot express as a document.
//!
//! Every test that needs a tool passes through a gate: it skips with a visible reason when the
//! tool is missing, and fails when `QUARTO_REQUIRE_TEX=1` (plan 6.1's rule). The tests that
//! change the TeX tree (they remove or install packages) live in the `tex_mutates_tree` module
//! so nextest runs them alone (`.config/nextest.toml`). They run only inside a disposable copy
//! of a TeX tree that passes the fail-closed gate of `quarto_test::tex_sandbox`
//! (`cargo xtask tex-sandbox -- -E 'test(/tex_mutates_tree::/)'`, or CI's copy step), because
//! the protocol forbids changing a developer's TinyTeX. `QUARTO_REQUIRE_TEX`, `CI` and
//! `QUARTO_TEX_ALLOW_MUTATION` are not permission to mutate a tree.
//!
//! Rows of the matrix that earlier plans already test are named in the table in
//! `claude-notes/plans/2026-11-18-tex-output-epic/07.4-end-to-end-fixture-matrix.md`.

use std::path::{Path, PathBuf};
use std::process::Command;

use quarto_test::Tool;
use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

/// A 1x1 PNG for the documents written inline.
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
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

fn text(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// [`text`] plus the tail of every `.log` in `dir`: the render's error says only "The TeX engine
/// failed", and a CI runner's temporary directory is gone once the test ends.
fn text_and_logs(out: &std::process::Output, dir: &Path) -> String {
    let mut all = text(out);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x == "log")
            && let Ok(log) = std::fs::read_to_string(&path)
        {
            let lines: Vec<&str> = log.lines().collect();
            let tail = lines[lines.len().saturating_sub(40)..].join("\n");
            all.push_str(&format!(
                "\n--- {} (last 40 lines) ---\n{tail}\n",
                path.display()
            ));
        }
    }
    all
}

/// The entries (files and directories) directly inside `dir`, sorted.
fn entries_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn has(dir: &Path, name: &str) -> bool {
    dir.join(name).exists()
}

fn pdf_text(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(bytes.starts_with(b"%PDF-"), "not a PDF: {}", path.display());
    pdf_extract::extract_text(path).expect("extract the PDF text")
}

/// The gate for a test that needs a TeX engine: `None` (skip) when TeX is missing, else the
/// engine directory (itself `None` when the engines are on `PATH`).
fn engine() -> Option<Option<PathBuf>> {
    quarto_test::tex_gate_or_skip(&[Tool::TexEngine])
}

/// `PATH` with the engine directory in front.
fn path_with(engine_dir: Option<&Path>) -> std::ffi::OsString {
    let mut paths: Vec<PathBuf> = engine_dir.map(Path::to_path_buf).into_iter().collect();
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    std::env::join_paths(paths).unwrap()
}

/// `q2 <args>` from `cwd`, with the engine directory in front of `PATH` and `env` added.
fn q2_with(
    cwd: &Path,
    engine_dir: Option<&Path>,
    args: &[&str],
    env: &[(&str, &str)],
) -> std::process::Output {
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(cwd).args(args);
    cmd.env("PATH", path_with(engine_dir));
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn q2")
}

fn render(cwd: &Path, engine_dir: Option<&Path>, args: &[&str]) -> std::process::Output {
    let mut full = vec!["render"];
    full.extend_from_slice(args);
    q2_with(cwd, engine_dir, &full, &[])
}

/// Whether `bin args` runs and exits 0 with the engine directory on `PATH`.
fn tool_runs(engine_dir: Option<&Path>, bin: &str, args: &[&str]) -> bool {
    Command::new(bin)
        .args(args)
        .env("PATH", path_with(engine_dir))
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The shared rule for an extra tool a test needs beyond the engine: absent means skip, and
/// `QUARTO_REQUIRE_TEX=1` makes it a failure, so a CI leg that lost the tool goes red.
fn tool_available(gate: &str, present: bool, what: &str) -> bool {
    if present {
        return true;
    }
    // Fails under `QUARTO_REQUIRE_TEX=1`; otherwise ledgers `gate=<gate>`.
    quarto_test::skip_tex(gate, &format!("{what} is missing"));
    false
}

/// What a biblatex test does about `biber`.
#[derive(Debug, PartialEq, Eq)]
enum BiberGate {
    Run,
    /// A platform whose `biber` is known not to start: ledger the skip and never fail.
    KnownBrokenSkip,
    /// `biber` is missing or broken: skip, but fail under `QUARTO_REQUIRE_TEX=1`.
    RequiredSkip,
}

/// The decision over whether `biber --version` ran and whether this is macOS.
///
/// TeX Live's macOS `biber` 2.24 (r81398) is built for macOS 27, so it aborts at startup on
/// the macos-26 runner (`dyld: Symbol not found: _dup3`), and the SourceForge build fails the
/// same way (plk/biber#581). No fixed binary exists, so CI cannot satisfy this gate on macOS.
/// TODO: drop the macOS arm when plk/biber#581 is fixed and TeX Live ships the fix.
fn biber_gate(runs: bool, macos: bool) -> BiberGate {
    match (runs, macos) {
        (true, _) => BiberGate::Run,
        (false, true) => BiberGate::KnownBrokenSkip,
        (false, false) => BiberGate::RequiredSkip,
    }
}

/// Whether a biblatex test can run: `biber` must start. Skips are ledgered (see [`biber_gate`]).
fn biber_usable(engine_dir: Option<&Path>) -> bool {
    let runs = tool_runs(engine_dir, "biber", &["--version"]);
    match biber_gate(runs, cfg!(target_os = "macos")) {
        BiberGate::Run => true,
        BiberGate::KnownBrokenSkip => {
            quarto_test::skip_allowed(
                "biber-broken-macos",
                "`biber --version` fails on macOS (plk/biber#581)",
            );
            false
        }
        BiberGate::RequiredSkip => tool_available("biber", false, "a working `biber`"),
    }
}

/// A copy of one fixture topic directory of `quarto-core` in a temporary directory, so a run
/// never leaves a file in the source tree.
fn fixture(topic: &str) -> (TempDir, PathBuf) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quarto-core/tests/fixtures/tex")
        .join(topic);
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    copy_dir(&src, &dir);
    (tmp, dir)
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap() {
        let e = e.unwrap();
        let to = dst.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), &to).unwrap();
        }
    }
}

/// Render `doc` of fixture `topic` to PDF; assert it succeeds and return the directory and the
/// PDF text, with the whole output kept for the failure message.
fn build_fixture(topic: &str, doc: &str, engine_dir: Option<&Path>) -> (TempDir, PathBuf, String) {
    let (tmp, dir) = fixture(topic);
    let out = render(&dir, engine_dir, &[doc, "--to", "pdf"]);
    assert!(
        out.status.success(),
        "{topic}/{doc}: {}",
        text_and_logs(&out, &dir)
    );
    let pdf = dir.join(Path::new(doc).with_extension("pdf"));
    let t = pdf_text(&pdf);
    (tmp, dir, t)
}

fn assert_contains_all(haystack: &str, needles: &[&str], what: &str) {
    for n in needles {
        assert!(haystack.contains(n), "{what}: missing {n:?} in\n{haystack}");
    }
}

// ---- the corpus fixtures, compiled ----

#[test]
fn plain_document_builds_and_leaves_only_the_pdf() {
    let Some(engine_dir) = engine() else { return };
    let (_tmp, dir, t) = build_fixture("plain", "plain.qmd", engine_dir.as_deref());
    assert!(has(&dir, "plain.pdf") && !has(&dir, "plain.tex") && !has(&dir, "plain.log"));
    assert!(!t.trim().is_empty());
}

#[test]
fn natbib_and_citeproc_bibliographies_print_the_references() {
    let Some(engine_dir) = engine() else { return };
    for doc in ["natbib.qmd", "citeproc.qmd"] {
        let (_tmp, _dir, t) = build_fixture("bibliography", doc, engine_dir.as_deref());
        // The reference list names the cited works (citeproc title-cases the title), and no
        // citation is left unresolved.
        assert_contains_all(
            &t.replace("Fragility", "fragility"),
            &["Adami", "Risk of fragility"],
            doc,
        );
        assert!(!t.contains("(?)") && !t.contains("[?]"), "{doc}:\n{t}");
    }
}

#[test]
fn biblatex_bibliography_prints_the_references() {
    let Some(engine_dir) = engine() else { return };
    // `biber` in the TinyTeX 2025 of the development machine prints `usage: lipo` and cannot run.
    if !biber_usable(engine_dir.as_deref()) {
        return;
    }
    let (_tmp, _dir, t) = build_fixture("bibliography", "biblatex.qmd", engine_dir.as_deref());
    assert_contains_all(&t, &["Adami", "Risk of fragility"], "biblatex");
}

#[test]
fn margin_citations_build_under_each_cite_method() {
    let Some(engine_dir) = engine() else { return };
    let mut biber = None;
    for (doc, needs_biber) in [
        ("margin-natbib.qmd", false),
        ("margin-citeproc.qmd", false),
        ("margin-biblatex.qmd", true),
    ] {
        if needs_biber && !*biber.get_or_insert_with(|| biber_usable(engine_dir.as_deref())) {
            continue;
        }
        let (_tmp, _dir, t) = build_fixture("fixup-bibliography", doc, engine_dir.as_deref());
        // The margin carries the entry, so the title appears beside the text.
        assert_contains_all(&t, &["Knuth", "well known"], doc);
    }
}

#[test]
fn index_builds_with_makeindex() {
    let Some(engine_dir) = engine() else { return };
    let (_tmp, dir, t) = build_fixture("index", "make-index.qmd", engine_dir.as_deref());
    assert_contains_all(&t, &["Raw Index", "Cool Index"], "make-index");
    assert!(!has(&dir, "make-index.idx") && !has(&dir, "make-index.ind"));
}

#[test]
fn eps_image_converts_to_pdf() {
    let Some(engine_dir) = engine() else { return };
    // CI installs no Ghostscript (`.github/skip-ledger-allowlist.txt`), so its absence is an
    // allowed skip, not `QUARTO_REQUIRE_TEX`'s failure.
    if !tool_runs(engine_dir.as_deref(), "gs", &["-v"]) {
        quarto_test::skip_allowed("ghostscript", "ghostscript is missing");
        return;
    }
    let (_tmp, dir, _t) = build_fixture("eps", "estopdf.qmd", engine_dir.as_deref());
    assert!(has(&dir, "estopdf.pdf"));
}

#[test]
fn callouts_with_figures_build() {
    let Some(engine_dir) = engine() else { return };
    let (_tmp, _dir, t) = build_fixture("callouts", "callouts-figures.qmd", engine_dir.as_deref());
    assert_contains_all(
        &t,
        &["A note with a figure", "A warning", "Figure 1"],
        "callouts",
    );
}

#[test]
fn floats_with_crossrefs_resolve_numbers() {
    let Some(engine_dir) = engine() else { return };
    let (_tmp, _dir, t) =
        build_fixture("fixup-floats", "bottom-caption.qmd", engine_dir.as_deref());
    assert_contains_all(&t, &["Table 1", "A bottom caption"], "bottom-caption");
    assert!(!t.contains("??"), "unresolved reference:\n{t}");
}

#[test]
fn margin_content_builds() {
    let Some(engine_dir) = engine() else { return };
    let (_tmp, _dir, t) = build_fixture("margin", "margin-content.qmd", engine_dir.as_deref());
    assert_contains_all(&t, &["Margin note text", "A margin figure"], "margin");
}

#[test]
fn code_annotations_build() {
    let Some(engine_dir) = engine() else { return };
    let (_tmp, _dir, t) = build_fixture(
        "fixup-annotations",
        "highlighted.qmd",
        engine_dir.as_deref(),
    );
    assert_contains_all(&t, &["Sets x.", "Sets y and z."], "annotations");
}

#[test]
fn svg_converts_with_rsvg_and_leaves_no_file_beside_the_source() {
    let Some(engine_dir) = engine() else { return };
    if !tool_available(
        "rsvg-convert",
        tool_runs(engine_dir.as_deref(), "rsvg-convert", &["--version"]),
        "`rsvg-convert`",
    ) {
        return;
    }
    let (_tmp, dir) = fixture("svg/with-rsvg");
    let out = render(&dir, engine_dir.as_deref(), &["index.qmd", "--to", "pdf"]);
    assert!(out.status.success(), "{}", text_and_logs(&out, &dir));
    assert!(has(&dir, "index.pdf"), "{:?}", entries_in(&dir));
    assert!(
        !has(&dir, "simple-svg.pdf"),
        "the converted SVG was left beside the source: {:?}",
        entries_in(&dir)
    );
}

#[test]
fn pdf_standard_environment_variable_reaches_the_tex() {
    let Some(engine_dir) = engine() else { return };
    let (_tmp, dir) = fixture("pdf-standard");
    let out = q2_with(
        &dir,
        engine_dir.as_deref(),
        &["render", "pdf-standard-env.qmd", "--to", "pdf"],
        &[("QUARTO_PDF_STANDARD", "ua-2")],
    );
    assert!(out.status.success(), "{}", text(&out));
    let tex = std::fs::read_to_string(dir.join("pdf-standard-env.tex"))
        .unwrap_or_else(|e| panic!("keep-tex left no .tex: {e}\n{}", text(&out)));
    // The standard reaches the document class as a tagging request.
    assert!(
        tex.contains("pdfstandard") || tex.contains("tagging"),
        "QUARTO_PDF_STANDARD=ua-2 left no mark in the .tex:\n{tex}"
    );
}

// ---- command line, options and projects ----

fn inline_doc(extra_yaml: &str) -> String {
    format!("---\ntitle: Matrix\nformat:\n  pdf:\n{extra_yaml}---\n\nMatrixBodyMarker.\n")
}

/// `--pdf-engine` and `--pdf-engine-opt` go after `--` (plan 6.6), as Pandoc arguments.
#[test]
fn pdf_engine_after_the_double_dash_selects_the_engine() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(&dir.join("doc.qmd"), inline_doc("    latex-clean: false\n"));
    let out = render(
        &dir,
        engine_dir.as_deref(),
        &["doc.qmd", "--to", "pdf", "--", "--pdf-engine", "lualatex"],
    );
    assert!(out.status.success(), "{}", text_and_logs(&out, &dir));
    assert!(pdf_text(&dir.join("doc.pdf")).contains("MatrixBodyMarker"));
    // The default engine is not LuaTeX, so the log's banner names the engine that ran.
    let log = std::fs::read_to_string(dir.join("doc.log")).unwrap();
    assert!(log.contains("LuaHBTeX") || log.contains("LuaTeX"), "{log}");
}

#[test]
fn pdf_engine_opt_after_the_double_dash_reaches_the_engine() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(&dir.join("doc.qmd"), inline_doc("    latex-clean: false\n"));
    let out = render(
        &dir,
        engine_dir.as_deref(),
        &[
            "doc.qmd",
            "--to",
            "pdf",
            "--",
            "--pdf-engine-opt",
            "-recorder",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    // `-recorder` makes the engine write `<stem>.fls`.
    assert!(
        has(&dir, "doc.fls"),
        "--pdf-engine-opt -recorder had no effect: {:?}\n{}",
        entries_in(&dir),
        text(&out)
    );
}

#[test]
fn latex_auto_mk_false_builds_without_latexmk() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: Matrix\nlatex-auto-mk: false\nformat: pdf\n---\n\nMatrixBodyMarker.\n",
    );
    // A `PATH` with no `latexmk`: the engine directory holds it, so run with the engines
    // reached through a directory of symlinks that omits it.
    let Some(engine_only) = engines_without_latexmk(engine_dir.as_deref(), tmp.path()) else {
        if cfg!(windows) {
            // Windows TeX finds its tree from the executable's own location, so a directory
            // of links to the engines would not work; no `PATH` can omit just `latexmk`.
            quarto_test::skip_allowed(
                "hide-latexmk",
                "a Windows TeX tree cannot be reached through links that omit latexmk",
            );
        } else {
            quarto_test::skip_tex(
                "engine-dir",
                "the engine directory cannot be found to hide latexmk",
            );
        }
        return;
    };
    // The rewritten `PATH` drops every directory that holds `latexmk`. On a runner whose TeX
    // links sit beside pandoc (macOS: `/usr/local/bin`) that drops pandoc too, so name it.
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(&dir)
        .args(["render", "doc.qmd", "--to", "pdf"])
        .env("PATH", engine_only);
    if let Some(pandoc) = find_on_path("pandoc") {
        cmd.env("QUARTO_PANDOC", pandoc);
    }
    let out = cmd.output().expect("spawn q2");
    assert!(out.status.success(), "{}", text(&out));
    assert!(pdf_text(&dir.join("doc.pdf")).contains("MatrixBodyMarker"));
}

/// A `PATH` value whose first entry links the engines, `bibtex` and `makeindex` but not
/// `latexmk`, followed by the rest of `PATH` minus every directory that has `latexmk`.
#[cfg(unix)]
fn engines_without_latexmk(
    engine_dir: Option<&Path>,
    scratch: &Path,
) -> Option<std::ffi::OsString> {
    let real = engine_dir
        .map(Path::to_path_buf)
        .or_else(|| find_on_path("pdflatex").and_then(|p| p.parent().map(Path::to_path_buf)))?;
    let links = scratch.join("engine-links");
    std::fs::create_dir_all(&links).unwrap();
    for e in std::fs::read_dir(&real).ok()?.flatten() {
        let name = e.file_name();
        if name == "latexmk" {
            continue;
        }
        let _ = std::os::unix::fs::symlink(e.path(), links.join(&name));
    }
    let mut dirs = vec![links];
    for d in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        if !d.join("latexmk").exists() && d != real {
            dirs.push(d);
        }
    }
    Some(std::env::join_paths(dirs).unwrap())
}

#[cfg(not(unix))]
fn engines_without_latexmk(_: Option<&Path>, _: &Path) -> Option<std::ffi::OsString> {
    None
}

// Not gated: the test above and the unix helper both call it. On Windows it matches only an
// extensionless file, but the test returns before that, because the helper yields `None`.
fn find_on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

#[test]
fn output_ext_tex_writes_the_tex_and_builds_no_pdf() {
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: Matrix\nformat:\n  pdf:\n    output-ext: tex\n---\n\nMatrixBodyMarker.\n",
    );
    // No engine is needed: the document stops at the `.tex`.
    let out = render(&dir, None, &["doc.qmd", "--to", "pdf"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        has(&dir, "doc.tex") && !has(&dir, "doc.pdf"),
        "{:?}",
        entries_in(&dir)
    );
    let tex = std::fs::read_to_string(dir.join("doc.tex")).unwrap();
    assert!(tex.contains("MatrixBodyMarker"), "{tex}");
}

/// A remote image is fetched by the vendored Lua into `<stem>_files/mediabag/` and the PDF
/// builds. The corpus fixture `remote-image/remote-image.qmd` fetches a `dot.png` whose IDAT
/// checksum is wrong (every engine's libpng rejects it, `readpng: internal error`), so it only
/// serves the `.tex` tier; this document fetches a valid PNG of the same Quarto 1 tag.
#[test]
fn a_remote_image_is_fetched_and_the_pdf_builds() {
    let Some(engine_dir) = engine() else { return };
    if !network_open() {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("remote.qmd"),
        "---\ntitle: Remote\nformat: pdf\n---\n\n![RemoteCaption](https://raw.githubusercontent.com/quarto-dev/quarto-cli/v1.11.6/src/resources/formats/docx/note.png){width=1cm}\n",
    );
    let out = render(&dir, engine_dir.as_deref(), &["remote.qmd"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(pdf_text(&dir.join("remote.pdf")).contains("RemoteCaption"));
    // The fetch went through the vendored Lua's mediabag (D43), so the PNG is on disk beside the
    // document, and the `.tex` never reached the compile with the URL: the Lua filter's `FORMAT`
    // gate (`quarto.doc.is_format("pdf")`) saw the plain writer name.
    let mediabag = dir.join("remote_files").join("mediabag");
    let fetched: Vec<_> = std::fs::read_dir(&mediabag)
        .unwrap_or_else(|e| panic!("no {}: {e}; {:?}", mediabag.display(), entries_in(&dir)))
        .filter_map(|e| e.ok())
        .map(|e| e.file_name())
        .collect();
    assert!(
        fetched
            .iter()
            .any(|n| n.to_string_lossy().ends_with(".png")),
        "{fetched:?}"
    );
}

/// The network gate for the remote-image test ([`quarto_test::network`]): a closed gate
/// ledgers a `network` skip, or fails under `QUARTO_REQUIRE_NETWORK=1`.
fn network_open() -> bool {
    match quarto_test::network::network_closed("raw.githubusercontent.com:443") {
        None => true,
        Some(why) => {
            quarto_test::skip_network(&why);
            false
        }
    }
}

#[test]
fn a_beamer_document_compiles_to_a_pdf() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("slides.qmd"),
        "---\ntitle: Slides\nformat: beamer\n---\n\n## First frame\n\nBeamerFrameMarker.\n\n## Second frame\n\n- one\n- two\n",
    );
    let out = render(&dir, engine_dir.as_deref(), &["slides.qmd"]);
    assert!(out.status.success(), "{}", text(&out));
    let t = pdf_text(&dir.join("slides.pdf"));
    assert_contains_all(
        &t,
        &["First frame", "BeamerFrameMarker", "Second frame"],
        "beamer",
    );
}

#[test]
fn a_context_document_compiles_to_a_pdf() {
    let Some(ctx) = quarto_test::tex_gate_or_skip(&[Tool::TexEngine, Tool::Context]) else {
        return;
    };
    let (_tmp, dir) = fixture("context");
    let out = render(&dir, ctx.as_deref(), &["context-pdf.qmd"]);
    assert!(out.status.success(), "{}", text(&out));
    let pdf = entries_in(&dir)
        .into_iter()
        .find(|n| n.ends_with(".pdf"))
        .unwrap_or_else(|| panic!("no PDF: {:?}\n{}", entries_in(&dir), text(&out)));
    assert!(!pdf_text(&dir.join(pdf)).trim().is_empty());
}

/// A project of three PDF documents rendered in one invocation: the builds run one after the
/// other under the compile lock (plan 6.7), and each document gets its PDF.
#[test]
fn a_project_of_many_pdf_documents_builds_them_all() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("_quarto.yml"),
        "project:\n  type: default\nformat: pdf\n",
    );
    for n in ["one", "two", "three"] {
        write(
            &dir.join(format!("{n}.qmd")),
            format!("---\ntitle: Doc {n}\n---\n\nProjectMarker-{n}.\n"),
        );
    }
    let out = render(&dir, engine_dir.as_deref(), &[]);
    assert!(out.status.success(), "{}", text(&out));
    for n in ["one", "two", "three"] {
        let pdf = [
            dir.join(format!("{n}.pdf")),
            dir.join("_site").join(format!("{n}.pdf")),
        ]
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("no PDF for {n}: {:?}\n{}", entries_in(&dir), text(&out)));
        assert!(pdf_text(&pdf).contains(&format!("ProjectMarker-{n}")));
    }
}

/// A book project with `format: pdf` renders as one PDF holding every chapter, and a chapter
/// still builds alone. (`pptx` covers the whole-book refusal, `Q-5-33`.)
#[test]
fn a_book_with_pdf_builds_as_a_whole_and_a_chapter_builds_alone() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("_quarto.yml"),
        "project:\n  type: book\nbook:\n  title: A Book\n  chapters:\n    - index.qmd\n    - chapter.qmd\nformat: pdf\n",
    );
    write(&dir.join("index.qmd"), "# Preface\n\nBookIndexMarker.\n");
    write(
        &dir.join("chapter.qmd"),
        "# Chapter\n\nBookChapterMarker.\n",
    );

    let whole = render(&dir, engine_dir.as_deref(), &[]);
    assert!(whole.status.success(), "{}", text(&whole));
    assert!(!text(&whole).contains("Q-5-33"), "{}", text(&whole));
    let book_pdf = std::fs::read_dir(dir.join("_book"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "pdf"))
        .unwrap_or_else(|| panic!("no book PDF: {:?}\n{}", entries_in(&dir), text(&whole)));
    let book_text = pdf_text(&book_pdf);
    assert!(book_text.contains("BookIndexMarker"), "{book_text}");
    assert!(book_text.contains("BookChapterMarker"), "{book_text}");

    let one = render(&dir, engine_dir.as_deref(), &["chapter.qmd", "--to", "pdf"]);
    assert!(one.status.success(), "{}", text(&one));
    let pdf = [
        dir.join("chapter.pdf"),
        dir.join("_book").join("chapter.pdf"),
    ]
    .into_iter()
    .find(|p| p.exists())
    .unwrap_or_else(|| panic!("no chapter PDF: {:?}\n{}", entries_in(&dir), text(&one)));
    assert!(pdf_text(&pdf).contains("BookChapterMarker"));
}

fn subfolder_bibliography_project(dir: &Path, project: bool) {
    if project {
        write(&dir.join("_quarto.yml"), "project:\n  type: default\n");
    }
    write(&dir.join("sub/fig.png"), PNG_1X1);
    write(
        &dir.join("sub/refs.bib"),
        "@book{knuth84,\n  author = {Donald E. Knuth},\n  title = {The {TeX}book},\n  publisher = {Addison-Wesley},\n  year = {1984}\n}\n",
    );
    write(
        &dir.join("sub/doc.qmd"),
        "---\ntitle: Sub\nformat: pdf\nbibliography: refs.bib\ncite-method: natbib\n---\n\n![SubFigureCaption](fig.png){#fig-a}\n\nSee @fig-a and [@knuth84].\n",
    );
}

fn assert_subfolder_bibliography_builds(dir: &Path, engine_dir: Option<&Path>) {
    let out = render(dir, engine_dir, &["sub/doc.qmd"]);
    // The log sits beside the document, in `sub/`; CI run 47477558811 lost it on macOS.
    assert!(
        out.status.success(),
        "{}",
        text_and_logs(&out, &dir.join("sub"))
    );
    let pdf = [dir.join("sub/doc.pdf"), dir.join("_site/sub/doc.pdf")]
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("no PDF: {:?}\n{}", entries_in(dir), text(&out)));
    let t = pdf_text(&pdf);
    assert_contains_all(&t, &["SubFigureCaption", "Knuth"], "subfolder");
    assert!(!t.contains("[?]"), "unresolved citation:\n{t}");
}

/// A document in a subfolder (no project) with an image and a bibliography, built in place:
/// bibtex runs in the document's directory and finds the `.bib` beside it.
#[test]
fn a_subfolder_document_builds_its_image_and_bibliography_in_place() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    subfolder_bibliography_project(&dir, false);
    assert_subfolder_bibliography_builds(&dir, engine_dir.as_deref());
}

/// The same document inside a project: the `.tex` names the `.bib` project-relative
/// (`sub/refs.bib`) while bibtex runs in `sub/`.
#[test]
#[ignore = "bd-tcussooz: the .tex writes \\bibliography{sub/refs.bib} inside a project"]
fn a_project_subfolder_document_builds_its_bibliography_in_place() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    subfolder_bibliography_project(&dir, true);
    assert_subfolder_bibliography_builds(&dir, engine_dir.as_deref());
}

/// Plan 6.10 and 6.5b's tests already run `tectonic`, `keep-tex`, `latex-clean: false`,
/// `--debug` and `latex-output-dir` through the binary (`tex_engines`, `tex_output_opt_ins`);
/// this guard fails if a matrix row's owner test disappears.
#[test]
fn rows_owned_by_earlier_plans_still_have_their_tests() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/integration");
    for (file, needle) in [
        ("tex_engines.rs", "fn tectonic_builds_the_fixture"),
        (
            "tex_output_opt_ins.rs",
            "fn keep_tex_true_leaves_the_tex_beside_the_source",
        ),
        (
            "tex_output_opt_ins.rs",
            "fn latex_clean_false_leaves_the_auxiliary_files_and_the_log",
        ),
        (
            "tex_output_opt_ins.rs",
            "fn debug_implies_keep_tex_and_latex_clean_false",
        ),
        (
            "tex_output_opt_ins.rs",
            "fn latex_output_dir_holds_the_pdf_when_no_output_is_requested",
        ),
        (
            "tex_pdf_render.rs",
            "fn a_subfolder_document_finds_its_relative_input_and_image",
        ),
        (
            "tex_pdf_render.rs",
            "fn the_context_family_builds_with_one_context_run",
        ),
    ] {
        let src = std::fs::read_to_string(here.join(file)).unwrap();
        assert!(src.contains(needle), "{file} lost `{needle}`");
    }
}

/// Tests that change the TeX tree: they remove or install packages, so nextest runs each one
/// alone (module name `tex_mutates_tree`, `.config/nextest.toml`). Each runs only inside a
/// disposable copy that passes the gate of `quarto_test::tex_sandbox`, and spawns `q2` through
/// the sandbox's cleared environment, so neither the install nor any `PATH` lookup can reach a
/// developer's own TinyTeX. Without a sandbox they skip, or fail under
/// `QUARTO_REQUIRE_SANDBOX=1`. They install from the tree's repository, so they also take the
/// network gate first: CI's push and PR runs close it (`QUARTO_NO_NETWORK=1`) and the scheduled
/// run requires it (`QUARTO_REQUIRE_NETWORK=1`; bd-eo2yetnp).
mod tex_mutates_tree {
    use super::*;
    use quarto_test::tex_sandbox::{self, Sandbox};

    /// Render `doc` of fixture `topic` to PDF through `q2` in the sandbox's environment; assert
    /// it succeeds and return the directory and the PDF text.
    fn build_in_sandbox(sb: &Sandbox, topic: &str, doc: &str) -> (TempDir, PathBuf, String) {
        let (tmp, dir) = fixture(topic);
        let out = sb
            .command(Q2_BIN)
            .current_dir(&dir)
            .args(["render", doc, "--to", "pdf"])
            .output()
            .expect("spawn q2");
        assert!(out.status.success(), "{topic}/{doc}: {}", text(&out));
        let t = pdf_text(&dir.join(Path::new(doc).with_extension("pdf")));
        (tmp, dir, t)
    }

    /// Remove `package` from the sandbox, then build `doc` of fixture `topic` with
    /// [`build_in_sandbox`] and assert that the render installed `package` again.
    ///
    /// For a package the CI tree carries because other tests need it (`fontawesome5`, which the
    /// callouts load; `.github/tinytex-packages.txt`), so an auto-install fixture still starts
    /// without it, as Quarto 1's `all.Rmd` does (bd-eo2yetnp).
    fn build_after_removing(
        sb: &Sandbox,
        topic: &str,
        doc: &str,
        package: &str,
    ) -> (TempDir, PathBuf, String) {
        sb.remove_packages(&[package]);
        assert!(!sb.is_installed(package), "{package} is still installed");
        let built = build_in_sandbox(sb, topic, doc);
        assert!(
            sb.is_installed(package),
            "{topic}/{doc} did not install {package}"
        );
        built
    }

    /// A missing LaTeX package (`fontawesome`) is installed on demand and the build succeeds.
    #[test]
    fn a_missing_font_package_is_installed_and_the_document_builds() {
        if !quarto_test::network::install_network_or_skip() {
            return;
        }
        let Some(sb) =
            tex_sandbox::gate("a_missing_font_package_is_installed_and_the_document_builds")
        else {
            return;
        };
        let (_tmp, dir, _t) = build_in_sandbox(&sb, "fonts", "missing-font.qmd");
        assert!(has(&dir, "missing-font.pdf"));
    }

    /// Quarto 1's `all.Rmd`: packages, a language and hyphenation file are installed on demand
    /// and the document builds with an index and a bibliography.
    #[test]
    fn the_auto_install_recovery_fixture_builds_after_packages_are_removed() {
        if !quarto_test::network::install_network_or_skip() {
            return;
        }
        let Some(sb) = tex_sandbox::gate(
            "the_auto_install_recovery_fixture_builds_after_packages_are_removed",
        ) else {
            return;
        };
        let (_tmp, dir, t) = build_after_removing(&sb, "auto-install", "all.qmd", "fontawesome5");
        assert!(has(&dir, "all.pdf"));
        assert_contains_all(&t, &["Bibliography Testing"], "all");
    }

    /// `latex-makeindex: texindy` with options (`--debug markup`) under LuaTeX: the index tool
    /// is installed on demand (`texindy` is in the `xindy` package, which the CI tree lacks).
    #[test]
    fn a_custom_index_command_is_installed_and_builds() {
        if !quarto_test::network::install_network_or_skip() {
            return;
        }
        let Some(sb) = tex_sandbox::gate("a_custom_index_command_is_installed_and_builds") else {
            return;
        };
        let (_tmp, _dir, t) = build_in_sandbox(&sb, "index", "make-index-custom.qmd");
        assert_contains_all(&t, &["Bibliography", "Latin"], "make-index-custom");
    }

    /// The babel fixture: the `french` language and its hyphenation file come on demand.
    #[test]
    fn the_babel_fixture_installs_its_language_and_builds() {
        if !quarto_test::network::install_network_or_skip() {
            return;
        }
        let Some(sb) = tex_sandbox::gate("the_babel_fixture_installs_its_language_and_builds")
        else {
            return;
        };
        let (_tmp, dir, _t) = build_after_removing(&sb, "babel", "babel.qmd", "fontawesome5");
        assert!(has(&dir, "babel.pdf"));
    }
}

mod biber_gate_tests {
    use super::{BiberGate, biber_gate};

    #[test]
    fn a_biber_that_runs_is_used_on_every_platform() {
        assert_eq!(biber_gate(true, true), BiberGate::Run);
        assert_eq!(biber_gate(true, false), BiberGate::Run);
    }

    #[test]
    fn a_biber_that_fails_on_macos_is_a_ledgered_skip_that_never_fails() {
        // TeX Live's macOS biber 2.24 (r81398) is built for macOS 27 and does not start on
        // the macos-26 runner (plk/biber#581), and no fixed binary exists yet.
        assert_eq!(biber_gate(false, true), BiberGate::KnownBrokenSkip);
    }

    #[test]
    fn a_biber_that_fails_elsewhere_is_a_skip_that_fails_under_require_tex() {
        assert_eq!(biber_gate(false, false), BiberGate::RequiredSkip);
    }
}
