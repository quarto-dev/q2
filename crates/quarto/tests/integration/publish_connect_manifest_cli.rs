//! `q2 publish posit-connect --write-manifest` end to end: the source
//! manifest is built from a real Pass 1 (engines resolved without
//! executing anything) and written offline — no credentials, no
//! network (bd-um0i0hy0).

use std::path::Path;
use std::process::Command;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// Run `--write-manifest --json` in `dir`, with no Connect credentials
/// in the environment. Returns (success, stdout, stderr).
fn write_manifest(dir: &Path) -> (bool, String, String) {
    let out = Command::new(Q2_BIN)
        .args(["publish", "posit-connect", "--write-manifest", "--json"])
        .current_dir(dir)
        .env_remove("CONNECT_SERVER")
        .env_remove("CONNECT_API_KEY")
        .output()
        .expect("q2 runs");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn markdown_website_gets_a_quarto2_source_manifest() {
    let t = tempfile::TempDir::new().unwrap();
    let d = t.path();
    write(
        d,
        "_quarto.yml",
        "project:\n  type: website\nquarto-required: \"^2\"\nwebsite:\n  title: T\n",
    );
    write(d, "index.qmd", "---\ntitle: Home\n---\n\nHello\n");
    write(d, "about.qmd", "---\ntitle: About\n---\n\nAbout\n");
    write(d, "_site/stale.html", "old output");
    write(d, ".quarto/cache/x", "cache");

    let (ok, stdout, stderr) = write_manifest(d);
    assert!(ok, "stderr: {stderr}");
    let summary: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(summary["files"], 3);

    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["metadata"]["appmode"], "quarto-static");
    assert_eq!(manifest["metadata"]["primary_rmd"], "index.qmd");
    assert_eq!(manifest["metadata"]["content_category"], "site");
    assert_eq!(
        manifest["quarto"]["engines"],
        serde_json::json!(["markdown"])
    );
    assert_eq!(
        manifest["quarto"]["version"]
            .as_str()
            .unwrap()
            .split('.')
            .next(),
        Some("2")
    );
    assert_eq!(manifest["environment"]["quarto"]["requires"], ">=2,<3");
    let files: Vec<&String> = manifest["files"].as_object().unwrap().keys().collect();
    assert_eq!(files, vec!["_quarto.yml", "about.qmd", "index.qmd"]);
}

#[test]
fn r_code_is_detected_and_refused_for_now() {
    let t = tempfile::TempDir::new().unwrap();
    let d = t.path();
    write(
        d,
        "_quarto.yml",
        "project:\n  type: default\nquarto-required: \"^2\"\n",
    );
    write(d, "doc.qmd", "```{r}\n1 + 1\n```\n");
    let (ok, _stdout, stderr) = write_manifest(d);
    assert!(!ok, "knitr should be refused");
    assert!(stderr.contains("knitr"), "{stderr}");
    assert!(!d.join("manifest.json").exists());
}

/// Python code is detected as Jupyter content, which needs a
/// requirements.txt. (Whether a manifest is then written depends on a
/// local Jupyter kernel, which CI need not have; the unit tests in
/// quarto-publish cover that half.)
#[test]
fn python_code_needs_a_requirements_file() {
    let t = tempfile::TempDir::new().unwrap();
    let d = t.path();
    write(
        d,
        "_quarto.yml",
        "project:\n  type: default\nquarto-required: \"^2\"\n",
    );
    write(d, "doc.qmd", "```{python}\n1 + 1\n```\n");
    let (ok, _stdout, stderr) = write_manifest(d);
    assert!(!ok);
    assert!(
        stderr.contains("uses Jupyter") && stderr.contains("requirements.txt"),
        "{stderr}"
    );
    assert!(!d.join("manifest.json").exists());
}

#[test]
fn quarto1_projects_and_bare_documents_are_refused() {
    let t = tempfile::TempDir::new().unwrap();
    let d = t.path();
    write(
        d,
        "_quarto.yml",
        "project:\n  type: default\nquarto-required: \">=1.4 <2\"\n",
    );
    write(d, "a.qmd", "Hi\n");
    let (ok, _, stderr) = write_manifest(d);
    assert!(!ok && stderr.contains("admits no Quarto 2"), "{stderr}");

    let t = tempfile::TempDir::new().unwrap();
    write(t.path(), "solo.qmd", "Hi\n");
    let (ok, _, stderr) = write_manifest(t.path());
    assert!(!ok && stderr.contains("needs a project"), "{stderr}");
}
