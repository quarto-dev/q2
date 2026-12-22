/*
 * extension_writer_seam.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 3.4 of the format-extensions epic: a format extension whose format key ends in
 * `.lua` (a custom Pandoc writer) fails with Q-16-19 instead of `Unknown format`.
 */

use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

fn write_file(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn render(dir: &Path, args: &[&str]) -> Output {
    Command::new(Q2_BIN)
        .current_dir(dir)
        .env("RUST_BACKTRACE", "0")
        .env_remove("QUARTO_PROFILE")
        .arg("render")
        .args(args)
        .output()
        .expect("spawn q2")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn project(manifest_formats: &str) -> TempDir {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    write_file(&root.join("_quarto.yml"), "project:\n  type: default\n");
    write_file(
        &root.join("_extensions/acme/_extension.yml"),
        &format!("title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n{manifest_formats}"),
    );
    write_file(&root.join("doc.qmd"), "---\ntitle: T\n---\n\nText.\n");
    tmp
}

#[test]
fn lua_format_key_gives_custom_writer_error() {
    let tmp = project("    pub.lua:\n      toc: true\n");
    let out = render(tmp.path(), &["doc.qmd", "--to", "acme-pub.lua"]);
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    assert!(t.contains("Q-16-19"), "{t}");
    assert!(t.contains("acme") && t.contains("pub.lua"), "{t}");
    assert!(!t.contains("Unknown format"), "{t}");
}

#[test]
fn unknown_name_without_such_extension_key_stays_unknown_format() {
    let tmp = project("    html:\n      toc: true\n");
    let out = render(tmp.path(), &["doc.qmd", "--to", "acme-pub.lua"]);
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    assert!(t.contains("Unknown format"), "{t}");
    assert!(!t.contains("Q-16-19"), "{t}");
}
