//! Render documents and websites with Quarto's own built-in themes, and check
//! that the fonts their CSS refers to are published beside it.

#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn options() -> RenderToFileOptions {
    RenderToFileOptions {
        quiet: true,
        ..Default::default()
    }
}

/// Every CSS file under `root` whose text mentions a bundled font.
fn css_with_fonts(root: &Path) -> Vec<(PathBuf, String)> {
    let mut found: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "css"))
        .map(|e| {
            let css = std::fs::read_to_string(e.path()).unwrap();
            (e.path().to_path_buf(), css)
        })
        .filter(|(_, css)| css.contains("fonts/IBMPlexMono"))
        .collect();
    found.sort();
    found
}

/// Assert that each `fonts/…` URL in `css` names a real woff2 file.
fn assert_fonts_resolve(css_path: &Path, css: &str) {
    let urls: Vec<&str> = css
        .match_indices("fonts/")
        .map(|(i, _)| css[i..].split(['"', '\'', ')']).next().unwrap())
        .collect();
    assert!(!urls.is_empty());
    for url in urls {
        let file = css_path.parent().unwrap().join(url);
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        assert_eq!(&bytes[..4], b"wOF2", "{}", file.display());
    }
}

fn render_website(files: &[(&str, &str)]) -> PathBuf {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    for (path, contents) in files {
        write(&dir.join(path), contents);
    }
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(&dir, runtime.as_ref()).unwrap();
    let project_type = project_type_for(&project);
    let options = options();
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        Format::html(),
        "html",
        &options,
        runtime.clone(),
    );
    let summary = pollster::block_on(pipeline.run()).expect("pipeline");
    assert!(summary.pass1_failures.is_empty() && summary.pass2_failures.is_empty());
    // Kept until the process exits, so that the caller can read the output.
    std::mem::forget(temp);
    dir.join("_site")
}

#[test]
fn a_single_document_gets_its_theme_fonts() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  html:\n    theme: moss\n---\n\nText.\n",
    );
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    render_to_file(&dir.join("doc.qmd"), "html", &options(), runtime).unwrap();

    let css = css_with_fonts(&dir);
    assert_eq!(css.len(), 1);
    assert_fonts_resolve(&css[0].0, &css[0].1);
    let fonts = css[0].0.parent().unwrap().join("fonts");
    assert!(fonts.join("literata-latin-opsz-normal.woff2").is_file());
    assert!(fonts.join("literata-LICENSE.txt").is_file());
    // Only this theme's fonts.
    assert!(!fonts.join("newsreader-latin-opsz-normal.woff2").exists());
}

#[test]
fn a_website_shares_the_fonts_of_a_light_and_dark_pair() {
    let site = render_website(&[
        (
            "_quarto.yml",
            "project:\n  type: website\nformat:\n  html:\n    theme:\n      light: clay\n      dark: clay\n",
        ),
        ("index.qmd", "---\ntitle: Home\n---\n\nHello.\n"),
        ("posts/one.qmd", "---\ntitle: One\n---\n\nPost.\n"),
    ]);
    let css = css_with_fonts(&site);
    assert_eq!(css.len(), 2, "one light and one dark stylesheet");
    for (path, text) in &css {
        assert_eq!(path.parent().unwrap(), site.join("site_libs/quarto"));
        assert_fonts_resolve(path, text);
    }
    let (dark, light): (Vec<_>, Vec<_>) = css.iter().partition(|(path, _)| {
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .contains("-dark-")
    });
    assert!(light[0].1.contains("--bs-body-bg: #fff"));
    assert!(dark[0].1.contains("--bs-body-bg: #171412"));
}

#[test]
fn other_themes_publish_no_fonts() {
    let site = render_website(&[
        (
            "_quarto.yml",
            "project:\n  type: website\nformat:\n  html:\n    theme: cosmo\n",
        ),
        ("index.qmd", "---\ntitle: Home\n---\n\nHello.\n"),
    ]);
    assert!(!site.join("site_libs/quarto/fonts").exists());
}

#[test]
fn a_brand_font_with_the_name_of_a_theme_font_is_an_error() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    write(&dir.join("_quarto.yml"), "project:\n  type: default\n");
    write(
        &dir.join("literata-latin-opsz-normal.woff2"),
        "not the same file",
    );
    write(
        &dir.join("_brand.yml"),
        "typography:\n  fonts:\n    - family: Mine\n      source: file\n      files:\n        - path: literata-latin-opsz-normal.woff2\n",
    );
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nbrand: _brand.yml\nformat:\n  html:\n    theme: moss\n---\n\nText.\n",
    );
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let error = render_to_file(&dir.join("doc.qmd"), "html", &options(), runtime)
        .map(|_| ())
        .unwrap_err();
    assert!(format!("{error:?}").contains("Q-14-10"), "{error:?}");
}

#[test]
fn a_page_without_a_theme_gets_clay() {
    let render = |front_matter: &str| {
        let site = render_website(&[
            ("_quarto.yml", "project:\n  type: website\n"),
            (
                "index.qmd",
                &format!("---\ntitle: Home\n{front_matter}---\n\nHello.\n"),
            ),
        ]);
        let css = css_with_fonts(&site);
        assert_eq!(css.len(), 1, "{front_matter:?}");
        assert_fonts_resolve(&css[0].0, &css[0].1);
        css[0].1.clone()
    };
    let unset = render("");
    assert!(unset.contains("Newsreader"));
    assert_eq!(unset, render("theme: default\n"));
    assert_eq!(unset, render("theme: clay\n"));
}
