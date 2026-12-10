/*
 * tests/breadcrumbs_pipeline.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Integration tests for website breadcrumbs
 * (bd-breadcrumbs-missing-1vpuqh34): the title-block
 * `.quarto-title-breadcrumbs` trail, end-to-end through
 * `ProjectPipeline`.
 */

//! Every test writes a small website fixture to a temp dir, drives it
//! through the real `ProjectPipeline`, then inspects the rendered
//! HTML — same harness shape as `sidebar_pipeline.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn canonical(path: &std::path::Path) -> PathBuf {
    quarto_system_runtime::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn write(path: &std::path::Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {}", path.display(), e))
}

/// Build and render a website project fixture. Returns the map of
/// `project-relative output href → rendered HTML` (href, not stem —
/// breadcrumb fixtures have several `index.html` at different depths).
fn render_project(fixture: impl FnOnce(&std::path::Path)) -> Vec<(String, String)> {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    fixture(&project_dir);

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(&project_dir, runtime.as_ref()).unwrap();
    assert!(
        !project.is_single_file,
        "test expected a multi-file project"
    );

    let options = RenderToFileOptions::default();
    let project_type = project_type_for(&project);
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        Format::html(),
        "html",
        &options,
        runtime.clone(),
    );
    let summary = pollster::block_on(pipeline.run()).expect("pipeline");
    assert!(
        summary.pass1_failures.is_empty() && summary.pass2_failures.is_empty(),
        "unexpected failures: pass1={:?} pass2={:?}",
        summary.pass1_failures,
        summary.pass2_failures
    );
    std::mem::forget(temp); // keep files alive for inspection

    let site_root = project_dir.join("_site");
    summary
        .outputs
        .iter()
        .map(|out| {
            let href = out
                .output_path
                .strip_prefix(&site_root)
                .unwrap_or(&out.output_path)
                .to_string_lossy()
                .replace('\\', "/");
            (href, read(&out.output_path))
        })
        .collect()
}

fn find_html<'a>(outputs: &'a [(String, String)], href: &str) -> &'a str {
    &outputs
        .iter()
        .find(|(h, _)| h == href)
        .unwrap_or_else(|| {
            panic!(
                "no output for href '{}'; got: {:?}",
                href,
                outputs.iter().map(|(h, _)| h).collect::<Vec<_>>()
            )
        })
        .1
}

/// The standard fixture: a two-level nested sidebar,
/// `guide/advanced/deep.qmd` sitting inside `Guide > Advanced`.
fn nested_fixture(project_dir: &std::path::Path, quarto_yml_extra: &str) {
    write(
        &project_dir.join("_quarto.yml"),
        &format!(
            "project:\n  type: website\n  output-dir: _site\n\
             website:\n  title: Site\n{}  sidebar:\n    contents:\n      - index.qmd\n      - section: Guide\n        contents:\n          - guide/intro.qmd\n          - section: Advanced\n            contents:\n              - guide/advanced/deep.qmd\n",
            quarto_yml_extra
        ),
    );
    write(
        &project_dir.join("index.qmd"),
        "---\ntitle: Home\n---\n\nWelcome.\n",
    );
    write(
        &project_dir.join("guide/intro.qmd"),
        "---\ntitle: Intro\n---\n\nIntro.\n",
    );
    write(
        &project_dir.join("guide/advanced/deep.qmd"),
        "---\ntitle: Deep Page\n---\n\nDeep content.\n",
    );
}

/// A deep page renders the title-block breadcrumb trail: sections
/// (borrowing their first child's href, page-relativized) then the
/// current page as the final linked crumb.
#[test]
fn breadcrumbs_render_on_deep_page_with_resolved_hrefs() {
    let outputs = render_project(|dir| nested_fixture(dir, ""));
    let html = find_html(&outputs, "guide/advanced/deep.html");

    assert!(
        html.contains("quarto-title-breadcrumbs"),
        "deep page should carry title-block breadcrumbs; got:\n{}",
        html
    );
    assert!(
        html.contains("aria-label=\"Breadcrumbs\""),
        "breadcrumb nav needs the aria label"
    );
    // Section crumb "Guide" borrows guide/intro.qmd → ../intro.html
    // relative to guide/advanced/deep.html.
    assert!(
        html.contains("<li class=\"breadcrumb-item\"><a href=\"../intro.html\">Guide</a></li>"),
        "section crumb should borrow first child's href, page-relative; got:\n{}",
        breadcrumb_region(html)
    );
    // Section crumb "Advanced" borrows deep.qmd → deep.html (sibling).
    assert!(
        html.contains("<li class=\"breadcrumb-item\"><a href=\"deep.html\">Advanced</a></li>"),
        "inner section crumb borrows its first child; got:\n{}",
        breadcrumb_region(html)
    );
    // The current page is the final, linked crumb (Q1 parity).
    assert!(
        html.contains("<li class=\"breadcrumb-item\"><a href=\"deep.html\">Deep Page</a></li>"),
        "current page should be the final linked crumb; got:\n{}",
        breadcrumb_region(html)
    );
}

fn breadcrumb_region(html: &str) -> &str {
    html.split("quarto-page-breadcrumbs").nth(1).unwrap_or(html)
}

/// `bread-crumbs: false` at site level suppresses the trail.
#[test]
fn breadcrumbs_site_config_false_suppresses() {
    let outputs = render_project(|dir| nested_fixture(dir, "  bread-crumbs: false\n"));
    let html = find_html(&outputs, "guide/advanced/deep.html");
    assert!(
        !html.contains("quarto-page-breadcrumbs"),
        "bread-crumbs: false must suppress the trail"
    );
}

/// Page-level `bread-crumbs: false` suppresses just that page.
#[test]
fn breadcrumbs_page_level_false_suppresses() {
    let outputs = render_project(|dir| {
        nested_fixture(dir, "");
        write(
            &dir.join("guide/advanced/deep.qmd"),
            "---\ntitle: Deep Page\nbread-crumbs: false\n---\n\nDeep content.\n",
        );
    });
    let html = find_html(&outputs, "guide/advanced/deep.html");
    assert!(
        !html.contains("quarto-page-breadcrumbs"),
        "page-level bread-crumbs: false must suppress the trail"
    );
    // Other pages keep theirs.
    let intro = find_html(&outputs, "guide/intro.html");
    assert!(
        intro.contains("quarto-page-breadcrumbs"),
        "other pages keep their trail"
    );
}

/// A top-level page (trail length 1 — just itself) gets no
/// title-block trail (Q1 renders that instance only when the trail
/// has more than one crumb).
///
/// Narrowed for bd-26bf3j1y: this originally asserted on
/// `quarto-page-breadcrumbs`, which was unambiguous when the
/// title-block instance was the only one. The mobile secondary-nav
/// instance shares that base class and DOES render at one crumb (Q1
/// parity, verified against rendered Q1 output), so the assertion now
/// names the title-block-only class. The property under test — the
/// `> 1` gate on the title-block instance — is unchanged.
#[test]
fn breadcrumbs_absent_on_top_level_page() {
    let outputs = render_project(|dir| nested_fixture(dir, ""));
    let html = find_html(&outputs, "index.html");
    assert!(
        !html.contains("quarto-title-breadcrumbs"),
        "length-1 trail must not render the title-block instance"
    );
}

/// No sidebar → no breadcrumbs (nothing to derive a trail from).
#[test]
fn breadcrumbs_absent_without_sidebar() {
    let outputs = render_project(|dir| {
        write(
            &dir.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: Site\n",
        );
        write(&dir.join("index.qmd"), "---\ntitle: Home\n---\n\nHi.\n");
        write(&dir.join("about.qmd"), "---\ntitle: About\n---\n\nHi.\n");
    });
    for (_, html) in &outputs {
        assert!(
            !html.contains("quarto-page-breadcrumbs"),
            "no sidebar, no breadcrumbs"
        );
    }
}

/// A section with its own explicit href links the crumb to that href
/// (no borrowing).
#[test]
fn breadcrumbs_section_with_own_href_links_it() {
    let outputs = render_project(|dir| {
        write(
            &dir.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\n\
             website:\n  title: Site\n  sidebar:\n    contents:\n      - index.qmd\n      - section: Guide\n        href: guide/intro.qmd\n        contents:\n          - guide/deep.qmd\n",
        );
        write(&dir.join("index.qmd"), "---\ntitle: Home\n---\n\nHi.\n");
        write(
            &dir.join("guide/intro.qmd"),
            "---\ntitle: Intro\n---\n\nIntro.\n",
        );
        write(
            &dir.join("guide/deep.qmd"),
            "---\ntitle: Deep\n---\n\nDeep.\n",
        );
    });
    let html = find_html(&outputs, "guide/deep.html");
    assert!(
        html.contains("<li class=\"breadcrumb-item\"><a href=\"intro.html\">Guide</a></li>"),
        "section crumb uses its own href when present; got:\n{}",
        breadcrumb_region(html)
    );
}

/// GH #1546 (bd-xygsu15r): a sidebar `section:` title is inline
/// markdown, in the sidebar and in the breadcrumbs, as in Quarto 1.
/// An image in the title resolves page-relative on both surfaces.
/// Section ids come from the entry's position, not its text, so they
/// are the same as for a plain-text title.
#[test]
fn section_title_markdown_renders_in_sidebar_and_breadcrumbs() {
    let outputs = render_project(|dir| {
        write(
            &dir.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\n\
             website:\n  title: Site\n  sidebar:\n    contents:\n      - index.qmd\n      - section: \"![](/images/dot.svg){.sidebar-icon}__Guides__\"\n        contents:\n          - guide/first.qmd\n      - section: \"**Bold** and *italic*\"\n        contents:\n          - guide/second.qmd\n",
        );
        write(&dir.join("index.qmd"), "---\ntitle: Home\n---\n\nHi.\n");
        write(
            &dir.join("guide/first.qmd"),
            "---\ntitle: First\n---\n\nFirst.\n",
        );
        write(
            &dir.join("guide/second.qmd"),
            "---\ntitle: Second\n---\n\nSecond.\n",
        );
        write(
            &dir.join("images/dot.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"/>",
        );
    });
    let html = find_html(&outputs, "guide/first.html");

    assert!(
        !html.contains("__Guides__") && !html.contains("**Bold**"),
        "section markdown must not appear literally; got:\n{}",
        html
    );
    // Sidebar: the ids are positional and unchanged by the markup.
    assert!(
        html.contains(
            "<span class=\"menu-text\" id=\"quarto-sidebar-section-2-label\"><strong>Bold</strong> and <em>italic</em></span>"
        ),
        "sidebar section title should render as markdown; got:\n{}",
        html
    );
    let guides_label = html
        .split("id=\"quarto-sidebar-section-1-label\">")
        .nth(1)
        .and_then(|rest| rest.split("</span>").next())
        .unwrap_or_else(|| panic!("no section-1 label; got:\n{}", html));
    assert!(
        guides_label.contains("src=\"../images/dot.svg\"")
            && guides_label.contains("<strong>Guides</strong>"),
        "sidebar section image should be page-relative; got: {}",
        guides_label
    );
    // Breadcrumbs: same markup, same page-relative image, in both the
    // title-block and the mobile secondary-nav instance.
    let crumb_open = "<li class=\"breadcrumb-item\"><a href=\"first.html\">";
    let guides_crumbs: Vec<&str> = html
        .split(crumb_open)
        .skip(1)
        .filter_map(|rest| rest.split("</a></li>").next())
        .filter(|crumb| crumb.contains("Guides"))
        .collect();
    assert_eq!(
        guides_crumbs.len(),
        2,
        "expected a Guides crumb in each breadcrumb instance; got:\n{}",
        html
    );
    for crumb in guides_crumbs {
        assert!(
            crumb.contains("src=\"../images/dot.svg\"")
                && crumb.contains("<strong>Guides</strong>"),
            "breadcrumb section image should be page-relative; got: {}",
            crumb
        );
    }
}
