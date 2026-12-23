/*
 * tests/integration/typst_format_resources.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.2 of the format-extensions epic: a Typst extension's `format-resources` sit beside
 * the generated `.typ` during the compile and are removed afterward, never overwriting a file.
 */

//! A partial that does `read("res.txt")` and lists `res.txt` under `format-resources` renders
//! in Quarto 1 (copied beside the source) and must render in q2. q2 compiles the `.typ` in the
//! output directory, so the copy goes there, and it never overwrites an existing file.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{
    RenderToFileOptions, RenderToFileResult, render_document_to_file,
};
use quarto_core::typst_format_resources::{
    PlannedCopy, StagedCopies, extension_format_resources, plan_format_resource_copies,
    with_staged_copies,
};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

const MARKER: &str = "RES-MARKER-6-2";

/// A project with an `acme` Typst extension whose partial reads `res.txt` (listed under
/// `format-resources`), plus `doc.qmd` that selects `acme-typst`.
struct Fixture {
    _temp: TempDir,
    root: PathBuf,
}

fn fixture(extra_quarto_yml: &str, extra_ext_files: &[(&str, &str)], resources: &str) -> Fixture {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        &format!("quarto-required: \"^2\"\nproject:\n  type: default\n{extra_quarto_yml}"),
    );
    let ext = root.join("_extensions/acme");
    write(
        &ext.join("_extension.yml"),
        &format!(
            "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    typst:\n      toc: false\n      template-partials:\n        - typst-show.typ\n      format-resources: {resources}\n"
        ),
    );
    write(
        &ext.join("typst-show.typ"),
        "#let acme-res = read(\"res.txt\")\n#acme-res\n",
    );
    write(&ext.join("res.txt"), MARKER);
    for (name, body) in extra_ext_files {
        write(&ext.join(name), body);
    }
    write(&root.join("doc.qmd"), "---\ntitle: T\n---\n\nHello body.\n");
    Fixture { _temp: temp, root }
}

fn render(fx: &Fixture) -> Result<RenderToFileResult, quarto_core::QuartoError> {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&fx.root, runtime.as_ref()).unwrap();
    render_document_to_file(
        &fx.root.join("doc.qmd"),
        "acme-typst",
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some("acme-typst"),
    )
}

fn warning_codes(r: &RenderToFileResult) -> Vec<String> {
    r.render_output
        .diagnostics
        .iter()
        .filter_map(|d| d.code.clone())
        .collect()
}

#[test]
fn the_extension_resource_is_readable_during_the_compile() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let fx = fixture("", &[], "[res.txt]");
    let r = render(&fx).expect("the partial's read(\"res.txt\") must find the copy");
    assert!(std::fs::read(&r.output_path).unwrap().starts_with(b"%PDF"));
    assert!(
        !fx.root.join("res.txt").exists(),
        "the copy is removed after a successful compile"
    );
}

#[test]
fn project_with_output_dir_copies_into_the_output_dir_and_cleans_up() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let fx = fixture("  output-dir: _site\n", &[], "[res.txt]");
    let r = render(&fx).expect("render");
    assert!(r.output_path.starts_with(fx.root.join("_site")));
    assert!(!fx.root.join("_site/res.txt").exists());
    assert!(!fx.root.join("res.txt").exists());
}

#[test]
fn keep_typ_keeps_the_copies() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let fx = fixture("", &[], "[res.txt]");
    write(
        &fx.root.join("doc.qmd"),
        "---\ntitle: T\nkeep-typ: true\n---\n\nHello body.\n",
    );
    let r = render(&fx).expect("render");
    let dir = r.output_path.parent().unwrap();
    assert!(dir.join("doc.typ").exists(), "keep-typ keeps the .typ");
    assert_eq!(
        std::fs::read_to_string(dir.join("res.txt")).unwrap(),
        MARKER
    );
}

#[test]
fn a_different_existing_file_survives_and_warns() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let fx = fixture("", &[], "[res.txt]");
    write(&fx.root.join("res.txt"), "AUTHORS-OWN");
    // The extension's copy is not used, so the author's file is what the partial reads.
    let r = render(&fx).expect("render");
    assert_eq!(
        std::fs::read_to_string(fx.root.join("res.txt")).unwrap(),
        "AUTHORS-OWN"
    );
    assert!(
        warning_codes(&r).contains(&"Q-21-8".to_string()),
        "{:?}",
        r.render_output.diagnostics
    );
    let w = r
        .render_output
        .diagnostics
        .iter()
        .find(|d| d.code.as_deref() == Some("Q-21-8"))
        .unwrap();
    let text = format!("{w:?}");
    assert!(
        text.contains("res.txt") && text.contains("not used"),
        "{text}"
    );
}

#[test]
fn an_identical_existing_file_gives_no_warning_and_is_kept() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let fx = fixture("", &[], "[res.txt]");
    write(&fx.root.join("res.txt"), MARKER);
    let r = render(&fx).expect("render");
    assert!(!warning_codes(&r).contains(&"Q-21-8".to_string()));
    assert_eq!(
        std::fs::read_to_string(fx.root.join("res.txt")).unwrap(),
        MARKER
    );
}

// ----- pure functions -----

#[test]
fn plan_keeps_the_relative_layout_for_a_subdirectory_entry() {
    // q2 keeps `res/a.txt` as `res/a.txt`; Q1 copies flat to `a.txt`. Pinned here.
    let ext = Path::new("/ext/acme");
    let plan = plan_format_resource_copies(
        ext,
        &[ext.join("res.txt"), ext.join("res/a.txt")],
        Path::new("/out"),
    );
    assert_eq!(
        plan,
        vec![
            PlannedCopy {
                src: ext.join("res.txt"),
                relative: PathBuf::from("res.txt"),
                dest: Path::new("/out").join("res.txt"),
            },
            PlannedCopy {
                src: ext.join("res/a.txt"),
                relative: PathBuf::from("res/a.txt"),
                dest: Path::new("/out").join("res/a.txt"),
            },
        ]
    );
}

#[test]
fn plan_skips_files_outside_the_extension() {
    let plan = plan_format_resource_copies(
        Path::new("/ext/acme"),
        &[PathBuf::from("/elsewhere/x.txt")],
        Path::new("/out"),
    );
    assert!(plan.is_empty());
}

fn planned(dir: &Path, rels: &[&str]) -> (PathBuf, Vec<PlannedCopy>) {
    let ext = dir.join("ext");
    let out = dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let mut abs = Vec::new();
    for r in rels {
        write(&ext.join(r), &format!("ext:{r}"));
        abs.push(ext.join(r));
    }
    (out.clone(), plan_format_resource_copies(&ext, &abs, &out))
}

#[test]
fn guard_removes_only_what_it_created_after_failure() {
    let tmp = TempDir::new().unwrap();
    let (out, plan) = planned(tmp.path(), &["a.txt", "res/b.txt"]);
    let r = with_staged_copies(&plan, false, |s: &StagedCopies| {
        assert!(out.join("a.txt").exists() && out.join("res/b.txt").exists());
        assert_eq!(s.created.len(), 2);
        Err::<(), &str>("compile failed")
    })
    .unwrap();
    assert!(r.is_err());
    assert!(!out.join("a.txt").exists());
    assert!(!out.join("res").exists(), "created subdirectory is removed");
}

#[test]
fn guard_never_overwrites_and_never_removes_a_preexisting_file() {
    let tmp = TempDir::new().unwrap();
    let (out, plan) = planned(tmp.path(), &["a.txt", "same.txt", "c.txt"]);
    write(&out.join("a.txt"), "DIFFERENT");
    write(&out.join("same.txt"), "ext:same.txt");
    let r = with_staged_copies(&plan, false, |s: &StagedCopies| {
        assert_eq!(s.conflicts, vec![out.join("a.txt")]);
        assert_eq!(s.created, vec![out.join("c.txt")]);
        assert_eq!(
            std::fs::read_to_string(out.join("a.txt")).unwrap(),
            "DIFFERENT"
        );
        Err::<(), ()>(())
    })
    .unwrap();
    assert!(r.is_err());
    assert_eq!(
        std::fs::read_to_string(out.join("a.txt")).unwrap(),
        "DIFFERENT"
    );
    assert!(out.join("same.txt").exists());
    assert!(!out.join("c.txt").exists());
}

#[test]
fn keep_on_success_leaves_copies_but_not_after_failure() {
    let tmp = TempDir::new().unwrap();
    let (out, plan) = planned(tmp.path(), &["a.txt"]);
    with_staged_copies(&plan, true, |_| Ok::<(), ()>(()))
        .unwrap()
        .unwrap();
    assert!(out.join("a.txt").exists());
    std::fs::remove_file(out.join("a.txt")).unwrap();
    let _ = with_staged_copies(&plan, true, |_| Err::<(), ()>(())).unwrap();
    assert!(!out.join("a.txt").exists());
}

#[test]
fn guard_removes_copies_when_the_closure_panics() {
    let tmp = TempDir::new().unwrap();
    let (out, plan) = planned(tmp.path(), &["a.txt"]);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = with_staged_copies(&plan, false, |_| -> Result<(), ()> { panic!("boom") });
    }));
    assert!(res.is_err());
    assert!(!out.join("a.txt").exists());
}

#[test]
fn copy_source_is_the_extensions_bundle_not_the_documents_metadata() {
    let tmp = TempDir::new().unwrap();
    let ext_dir = tmp.path().join("_extensions/acme");
    write(
        &ext_dir.join("_extension.yml"),
        "contributes:\n  formats:\n    typst:\n      format-resources: [res.txt]\n",
    );
    write(&ext_dir.join("res.txt"), "x");
    let ext = quarto_core::extension::read_extension(
        &ext_dir.join("_extension.yml"),
        &NativeRuntime::new(),
    )
    .unwrap();
    assert_eq!(
        extension_format_resources(&ext, "typst"),
        vec![ext_dir.join("res.txt")]
    );
    assert!(extension_format_resources(&ext, "html").is_empty());
}

// ----- failed compile, with a fake typst -----

#[cfg(unix)]
fn fake_typst(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("typst");
    std::fs::write(
        &p,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'typst 0.14.0'; exit 0; fi\necho boom >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// A copy this stage created is removed after a failed compile. The fake `typst` exits 1.
#[cfg(unix)]
#[test]
fn a_failed_compile_removes_the_copies() {
    let fx = fixture("", &[], "[res.txt]");
    let bin_dir = fx._temp.path().join("bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let fake = fake_typst(&bin_dir);
    // SAFETY: nextest runs each test in its own process; no other thread reads the env here.
    unsafe { std::env::set_var("QUARTO_TYPST", &fake) };
    let r = render(&fx);
    assert!(r.is_err(), "the fake typst fails");
    assert!(!fx.root.join("res.txt").exists());
}

#[cfg(not(unix))]
#[test]
fn a_failed_compile_removes_the_copies() {
    // The fake `typst` is a shell script; the portable cleanup behavior is covered by
    // `guard_removes_only_what_it_created_after_failure`.
}
