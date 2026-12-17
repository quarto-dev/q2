/*
 * tests/listing_pipeline.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Integration tests for L3 listings end-to-end through
 * `ProjectPipeline`. See
 * `claude-notes/plans/2026-05-06-listings-L3-resolve-transform.md`
 * §"TDD phase 6 — Pipeline wiring + e2e".
 */

//! End-to-end integration tests for listings.
//!
//! Each test writes a fixture project to a temp dir, drives it
//! through the full `ProjectPipeline`, then inspects the rendered
//! HTML for the listing host page. Same shape as the navbar /
//! sidebar pipeline tests.

use std::path::PathBuf;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn canonical(path: &std::path::Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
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

fn runtime_arc() -> Arc<dyn SystemRuntime> {
    Arc::new(NativeRuntime::new())
}

fn html_format() -> Format {
    Format::html()
}

/// Drive a fresh project through the full Pass-1/Pass-2 pipeline.
/// Returns the project dir + the rendered HTML for each output
/// keyed by its file stem.
fn render_project(fixture: impl FnOnce(&std::path::Path)) -> (PathBuf, Vec<(String, String)>) {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    fixture(&project_dir);

    let runtime = runtime_arc();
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
        html_format(),
        "html",
        &options,
        runtime.clone(),
    );
    let summary = pollster::block_on(pipeline.run()).expect("pipeline");
    assert!(
        summary.pass1_failures.is_empty() && summary.pass2_failures.is_empty(),
        "unexpected failures: pass1={:?} pass2={:?}",
        summary.pass1_failures,
        summary.pass2_failures,
    );

    std::mem::forget(temp);

    let outputs: Vec<(String, String)> = summary
        .outputs
        .iter()
        .map(|out| {
            let stem = out
                .output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            let html = read(&out.output_path);
            (stem, html)
        })
        .collect();
    (project_dir, outputs)
}

fn html_for<'a>(outputs: &'a [(String, String)], stem: &str) -> &'a str {
    outputs.iter().find(|(s, _)| s == stem).map_or_else(
        || panic!("no output for stem `{}`", stem),
        |(_, h)| h.as_str(),
    )
}

/// L3 phase 6 §"e2e CLI verification" — exact-fixture render on
/// the standard four-file blog setup. Default sort is Q1's
/// `order asc, title asc` (bd-listing-declared-order-3ixcvc4o):
/// Third carries `order: 1` so it leads; First and Second have no
/// `order:` and follow in title-asc order. (Dates are set so the
/// pre-fix date-desc default would produce a different order.)
#[test]
fn default_listing_renders_three_posts_in_default_order() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Blog\nlisting: default\nformat: html\n---\n\n# Posts\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nauthor: Alice\nformat: html\n---\n\nFirst body.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second\ndate: 2026-02-20\nauthor: Bob\nformat: html\n---\n\nSecond body.\n",
        );
        write(
            &p.join("posts/c.qmd"),
            "---\ntitle: Third\ndate: 2026-03-05\nauthor: Carol\ndescription: Third desc.\norder: 1\nformat: html\n---\n\nThird body.\n",
        );
    });

    let host = html_for(&outputs, "index");

    // Listing wrapper Div with Q1's container id for the synthesized
    // listing id (`listing-` + `listing`) and the data-listing-rendered
    // marker.
    assert!(
        host.contains(r#"id="listing-listing""#),
        "expected listing wrapper id; got:\n{}",
        host
    );
    assert!(
        host.contains(r#"data-listing-rendered="1""#),
        "expected idempotency marker; got:\n{}",
        host
    );
    // Inner default-listing list.
    assert!(host.contains("quarto-listing-default"));

    // All three post titles appear, with hrefs pointing at the
    // rendered output files (relative to the host page).
    assert!(host.contains(r#"href="a.html""#) || host.contains(r#"href="posts/a.html""#));
    assert!(host.contains(r#"href="b.html""#) || host.contains(r#"href="posts/b.html""#));
    assert!(host.contains(r#"href="c.html""#) || host.contains(r#"href="posts/c.html""#));
    assert!(host.contains("First"));
    assert!(host.contains("Second"));
    assert!(host.contains("Third"));

    // Default sort = order asc, title asc → Third (order: 1) leads;
    // First and Second (no order:) follow in title-asc order. Find
    // the three title positions and assert the ordering.
    let p_third = host.find("Third").expect("Third missing");
    let p_second = host.find("Second").expect("Second missing");
    let p_first = host.find("First").expect("First missing");
    assert!(
        p_third < p_first && p_first < p_second,
        "expected default ordering (Third, First, Second); positions: third={}, first={}, second={}",
        p_third,
        p_first,
        p_second
    );

    // L7 ran during `WebsiteProjectType::post_render`: the
    // description envelope markers are stripped from the rendered
    // host. First and Second have no `description:`, so their region
    // holds the engine-rendered first paragraph; Third's explicit
    // `description:` is authored and stays as written
    // (bd-listing-description-precedence-x4bh6w3m).
    assert!(
        !host.contains("desc-begin(5A0113B34292)"),
        "L7 should have stripped description begin markers; got: {host}"
    );
    assert!(
        !host.contains("desc-end(5A0113B34292)"),
        "L7 should have stripped description end markers"
    );
    assert!(
        host.contains("First body.") && host.contains("Second body."),
        "L7 should substitute the engine first paragraphs; got: {host}"
    );
    assert!(
        host.contains("Third desc.") && !host.contains("Third body."),
        "an explicit description is final, not replaced; got: {host}"
    );

    // Authors and dates flow through.
    assert!(host.contains("Alice"));
    assert!(host.contains("Bob"));
    assert!(host.contains("Carol"));
    // Dates are pre-formatted at record-build with the `medium`
    // default (bd-13f821l5).
    assert!(host.contains("Jan 15, 2026"));
}

/// bd-listing-declared-order-3ixcvc4o: a curated `contents:` list
/// with `sort: false` renders in declared order (Q1 semantics).
/// Same shape as the committed minimal repro at
/// `claude-notes/plans/listing-declared-order-investigation/repro/`:
/// bravo is declared first but sorts after alpha both alphabetically
/// and by project-index order, so only declaration-order handling
/// can put it first. (Item files have distinct stems because the
/// harness keys outputs by file stem.)
#[test]
fn declared_contents_order_preserved_with_sort_false() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Home\nlisting:\n  id: things\n  type: default\n  sort: false\n  contents:\n    - bravo.qmd\n    - alpha.qmd\nformat: html\n---\n\n::: {#things}\n:::\n",
        );
        write(
            &p.join("alpha.qmd"),
            "---\ntitle: Alpha Page\nformat: html\n---\n\nAlpha body.\n",
        );
        write(
            &p.join("bravo.qmd"),
            "---\ntitle: Bravo Page\nformat: html\n---\n\nBravo body.\n",
        );
    });

    let host = html_for(&outputs, "index");
    let p_bravo = host.find("Bravo Page").expect("Bravo Page missing");
    let p_alpha = host.find("Alpha Page").expect("Alpha Page missing");
    assert!(
        p_bravo < p_alpha,
        "declared order (Bravo, Alpha) must be preserved; positions: bravo={}, alpha={}",
        p_bravo,
        p_alpha
    );
}

/// Listing item links must travel through `LinkRewriteTransform`.
/// The listing render emits `.qmd` source-path links (body-link
/// convention); LinkRewriteTransform then rewrites them to
/// page-relative output URLs via the resolver.
///
/// This is what hub-client's iframe interceptor relies on: in
/// native CLI the page-relative `.html` form lets the browser
/// load the file directly; in the WASM/VFS path the rewrite
/// produces an artifact-rooted URL hub-client reverse-maps back
/// to `.qmd` for in-app navigation. Either way, the listing must
/// not skip the rewrite by emitting raw `output_href` values.
#[test]
fn listing_item_links_are_page_relative_after_link_rewrite() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Blog\nlisting: default\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nformat: html\n---\n\nBody.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second\ndate: 2026-02-15\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");

    // The host is at posts/index.html and the items are siblings,
    // so the rewriter should produce bare leaf hrefs (e.g.
    // `a.html`), NOT project-relative `posts/a.html`. The latter
    // form is what we get if the listing skipped rewrite by
    // emitting `output_href` directly.
    assert!(
        host.contains(r#"href="a.html""#),
        "expected page-relative `a.html` href (post-LinkRewrite); got:\n{}",
        host
    );
    assert!(
        host.contains(r#"href="b.html""#),
        "expected page-relative `b.html` href (post-LinkRewrite); got:\n{}",
        host
    );

    // The unrewritten form must NOT appear — that would indicate
    // the listing skipped LinkRewriteTransform by emitting raw
    // `output_href` (`posts/a.html`).
    assert!(
        !host.contains(r#"href="posts/a.html""#),
        "found unrewritten `posts/a.html` — listing items skipped LinkRewriteTransform; got:\n{}",
        host
    );
}

#[test]
fn grid_type_emits_grid_classes() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Blog\nlisting:\n  type: grid\nformat: html\n---\n\n# Posts\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    assert!(host.contains("quarto-listing-grid"));
    assert!(host.contains("quarto-grid-item"));
    assert!(host.contains("quarto-listing-cols-3"));
}

#[test]
fn table_type_emits_listing_table_wrapper() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Blog\nlisting:\n  type: table\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nauthor: Alice\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    assert!(host.contains("quarto-listing-table-wrapper"));
    // Header row present.
    assert!(host.contains("Title"));
    // Row data present.
    assert!(host.contains("First"));
    assert!(host.contains("Alice"));
    // Dates are pre-formatted at record-build with the `medium`
    // default (bd-13f821l5).
    assert!(host.contains("Jan 15, 2026"));
}

/// bd-listing-table-fields-peg1w3b3 e2e: `fields:` selects the
/// column set and `field-display-names:` renames headers (the
/// Posit Connect docs "How To" case). Items lacking date/author
/// must not produce extra columns.
#[test]
fn table_fields_and_display_names_render_single_column() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Guides\nlisting:\n  id: guides\n  type: table\n  fields: [title]\n  field-display-names:\n    title: \"How To\"\nformat: html\n---\n\n::: {#guides}\n:::\n",
        );
        // Neither item has date or author.
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First guide\nformat: html\n---\n\nBody A.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second guide\nformat: html\n---\n\nBody B.\n",
        );
    });

    let host = html_for(&outputs, "index");
    assert!(host.contains("quarto-listing-table-wrapper"));
    // Exactly one column, renamed via field-display-names.
    assert_eq!(
        host.matches("<th>").count(),
        1,
        "expected exactly one table header cell; got:\n{}",
        host
    );
    assert!(
        host.contains("How To"),
        "expected `How To` display-name header; got:\n{}",
        host
    );
    assert!(
        !host.contains("<th>Title") && !host.contains("<th>Date") && !host.contains("<th>Author"),
        "hardcoded Title/Date/Author headers leaked; got:\n{}",
        host
    );
    // Both items link to their pages.
    assert!(host.contains("First guide") && host.contains("Second guide"));
    assert!(host.contains(r#"href="a.html""#) && host.contains(r#"href="b.html""#));
    // Each item is its own table row: 1 header + 2 body rows. (The
    // doctemplate resolver chomps a partial's final newline, so a
    // naive `$items:item-table()$` merges all rows into one — the
    // listing template must iterate with per-row separation.)
    assert_eq!(
        host.matches("<tr").count(),
        3,
        "expected one header row + one row per item; got:\n{}",
        host
    );
    assert!(
        !host.contains("<td>|"),
        "leaked pipe chars indicate merged table rows; got:\n{}",
        host
    );
}

/// bd-listing-table-fields-peg1w3b3 e2e: with no author-supplied
/// `fields:`, the table default set `[date, title, author]` is
/// presence-filtered against the items (Q1 parity) — items with no
/// author ⇒ no Author column — and keeps Q1's Date-before-Title
/// column order.
#[test]
fn table_default_fields_presence_filtered_and_ordered() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Blog\nlisting:\n  type: table\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nformat: html\n---\n\nBody.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second\ndate: 2026-02-20\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    assert_eq!(
        host.matches("<th>").count(),
        2,
        "expected Date + Title columns only; got:\n{}",
        host
    );
    assert!(
        !host.contains("<th>Author"),
        "Author column must be presence-filtered out; got:\n{}",
        host
    );
    let p_date = host.find("<th>Date").expect("Date header missing");
    let p_title = host.find("<th>Title").expect("Title header missing");
    assert!(
        p_date < p_title,
        "expected Q1 column order Date | Title; positions: date={p_date}, title={p_title}"
    );
    // Cell data flows through: formatted date + linked titles.
    assert!(host.contains("Jan 15, 2026") && host.contains("Feb 20, 2026"));
    assert!(host.contains(r#"href="a.html""#) && host.contains(r#"href="b.html""#));
    // One header row + one row per item (see the row-separation
    // note in table_fields_and_display_names_render_single_column).
    assert_eq!(
        host.matches("<tr").count(),
        3,
        "expected one header row + one row per item; got:\n{}",
        host
    );
}

#[test]
fn explicit_slot_div_id_is_filled() {
    // When the host page contains a Div with id matching
    // listing.id, the render transform fills that slot in place
    // rather than appending a fresh wrapper.
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            r#"---
title: Blog
listing:
  id: my-blog
  type: default
format: html
---

# Heading

::: {#my-blog}
:::

# After
"#,
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    // The slot is renamed to Q1's container id `listing-<id>`
    // (bd-nbv80e33), carries the data-listing-rendered marker, and
    // the listing items live *inside* it (between Heading and After
    // in source order).
    assert!(host.contains(r#"id="listing-my-blog""#), "{host}");
    assert!(!host.contains(r#"id="my-blog""#), "{host}");
    assert!(host.contains(r#"data-listing-rendered="1""#));
    assert!(host.contains("First"));
    let p_heading = host.find("Heading").expect("Heading missing");
    let p_first = host.find("First").expect("First missing");
    let p_after = host.find("After").expect("After missing");
    assert!(
        p_heading < p_first && p_first < p_after,
        "expected First inside the slot, between Heading and After"
    );
}

#[test]
fn vendored_js_artifacts_emit_script_tags_and_land_under_site_libs() {
    // Phase 7: list.min.js + quarto-listing.js are registered as
    // Project-scoped artifacts when at least one listing is
    // rendered, picked up by `<script>` auto-emission via the
    // `js:` artifact-key prefix, and flushed to
    // `_site/site_libs/listing/<file>.js` by
    // `flush_project_artifacts`.
    let (project_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Blog\nlisting: default\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: A\ndate: 2026-01-01\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    // Both `<script>` tags appear in the rendered HTML, with
    // depth-relative paths (the listing host is at posts/index.html
    // so the path walks up one directory).
    assert!(
        host.contains(r#"src="../site_libs/listing/list.min.js?v="#)
            || host.contains(r#"src="site_libs/listing/list.min.js?v="#),
        "expected list.min.js script tag in host HTML; got:\n{}",
        host
    );
    assert!(
        host.contains(r#"src="../site_libs/listing/quarto-listing.js?v="#)
            || host.contains(r#"src="site_libs/listing/quarto-listing.js?v="#),
        "expected quarto-listing.js script tag in host HTML; got:\n{}",
        host
    );
    // The flushed bytes land at the resolver-determined location.
    let list_js = project_dir.join("_site/site_libs/listing/list.min.js");
    let quarto_listing_js = project_dir.join("_site/site_libs/listing/quarto-listing.js");
    assert!(
        list_js.exists(),
        "list.min.js missing at {}",
        list_js.display()
    );
    assert!(
        quarto_listing_js.exists(),
        "quarto-listing.js missing at {}",
        quarto_listing_js.display()
    );
    // Sanity: the bytes match what we vendored. list.min.js's
    // first-line marker is the `var List=function...` declaration
    // (or similar) that the third-party file ships with.
    let bytes = std::fs::read(&list_js).unwrap();
    assert!(
        bytes.len() > 1000,
        "list.min.js body unexpectedly small: {} bytes",
        bytes.len()
    );
}

/// bd-nbv80e33: end to end, a paginated default listing with
/// categories carries everything List.js and `quarto-listing.js` read
/// back, under ids that agree with each other: the container
/// `#listing-listing` (Q1's id for a lone listing), the items'
/// `data-*` attrs, the pagination `<nav>` inside the container, and an
/// init script naming that container. The script must reach the page
/// verbatim (a raw-HTML block, not escaped text).
#[test]
fn paginated_listing_with_categories_carries_the_listjs_bootstrap() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Listing\nlisting:\n  contents: posts\n  page-size: 2\n  categories: true\nformat: html\n---\n",
        );
        for i in 1..=3 {
            write(
                &p.join(format!("posts/p{i}.qmd")),
                &format!(
                    "---\ntitle: Post {i}\ndate: 2026-01-0{i}\ncategories: [cat{i}, shared]\nformat: html\n---\n\nBody {i}.\n"
                ),
            );
        }
    });
    let host = html_for(&outputs, "index");

    // The container, with Q1's id and classes.
    let container = host
        .find(r#"id="listing-listing""#)
        .unwrap_or_else(|| panic!("no #listing-listing container:\n{host}"));
    let container_tag = &host[host[..container].rfind('<').unwrap()..];
    let container_tag = &container_tag[..container_tag.find('>').unwrap()];
    for class in ["quarto-listing", "quarto-listing-container-default"] {
        assert!(container_tag.contains(class), "{class}: {container_tag}");
    }

    // Item attrs: one data-index per item, base64 categories
    // (btoa(encodeURIComponent("cat1,shared"))), date sort values.
    for i in 0..3 {
        assert!(
            host.contains(&format!(r#"data-index="{i}""#)),
            "item {i}:\n{host}"
        );
    }
    assert!(
        host.contains(r#"data-categories="Y2F0MSUyQ3NoYXJlZA==""#),
        "{host}"
    );
    assert!(
        host.contains(r#"data-listing-date-sort="1767225600000""#),
        "{host}"
    );

    // Pagination nav and script, inside the container (after it opens).
    let nav = host
        .find(r#"<nav id="listing-pagination" class="listing-pagination""#)
        .unwrap_or_else(|| panic!("no pagination nav:\n{host}"));
    let script = host
        .find(r#"new List("listing-listing", options)"#)
        .unwrap_or_else(|| panic!("no List.js init script:\n{host}"));
    assert!(
        container < nav && nav < script,
        "order: container, nav, script"
    );
    assert!(host.contains(r#""page":2"#), "{host}");
    assert_eq!(
        host.matches("new List(").count(),
        1,
        "one script per listing"
    );
    assert!(
        !host.contains("new List(&quot;"),
        "script must not be HTML-escaped:\n{host}"
    );

    // The libraries it calls are linked from the page head.
    let list_js = host
        .find("site_libs/listing/list.min.js")
        .expect("list.min.js linked");
    assert!(list_js < container, "List.js is loaded before the listing");
}

#[test]
fn include_filter_drops_non_matching_items() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            r#"---
title: Blog
listing:
  type: default
  include:
    - author: Alice
format: html
---
"#,
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\nauthor: Alice\nformat: html\n---\n\nBody.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second\nauthor: Bob\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    // Alice's post present.
    assert!(host.contains("First"));
    assert!(host.contains("Alice"));
    // Bob's filtered out.
    assert!(
        !host.contains("Second"),
        "Bob's post should be filtered out; got:\n{}",
        host
    );
    assert!(!host.contains("Bob"));
}

/// L5 plan §"Tests" #38 — end-to-end CLI verification that
/// per-item category chips and the right-margin categories sidebar
/// both land in the rendered HTML when the listing has
/// `categories: true`. Drives the same `ProjectPipeline` the CLI's
/// `render` command runs.
#[test]
fn listing_with_categories_renders_chips_and_sidebar_e2e() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            r#"---
title: Blog
toc: true
listing:
  type: default
  categories: true
format: html
---

# Posts
"#,
        );
        // Three posts with overlapping categories; total
        // resolved item count = 3.
        // - rust appears on a, b → count 2
        // - design appears on a → count 1
        // - elm appears on c → count 1
        write(
            &p.join("posts/a.qmd"),
            r#"---
title: First
date: 2026-01-15
categories: [rust, design]
format: html
---

First body.
"#,
        );
        write(
            &p.join("posts/b.qmd"),
            r#"---
title: Second
date: 2026-02-20
categories: [rust]
format: html
---

Second body.
"#,
        );
        write(
            &p.join("posts/c.qmd"),
            r#"---
title: Third
date: 2026-03-05
categories: [elm]
format: html
---

Third body.
"#,
        );
    });

    let host = html_for(&outputs, "index");

    // Per-item category chips: each post's listing entry carries a
    // `<div class="listing-categories">` block with one
    // `<div class="listing-category">` per category.
    let chip_count = host.matches(r#"<div class="listing-category""#).count();
    // a: 2 chips (rust, design), b: 1 (rust), c: 1 (elm) = 4 total.
    assert_eq!(
        chip_count, 4,
        "expected 4 per-item chips across the three posts; got {chip_count}.\nHTML:\n{host}"
    );

    // The sidebar's distinct pills: one per unique category name
    // plus the leading "All" pill in default mode = 4 pills.
    // Locate the sidebar wrapper first to scope the count.
    let sidebar_open = host
        .find(r#"<div class="quarto-listing-category category-default">"#)
        .expect("expected sidebar container in rendered HTML");
    let sidebar_close = host[sidebar_open..]
        .find("</div>\n</div>")
        .map_or(host.len(), |i| sidebar_open + i);
    let sidebar_html = &host[sidebar_open..sidebar_close];
    // 1 All pill + 3 distinct categories = 4 sidebar pills with
    // the `<div class="category"` shape (note: per-item chips use
    // `<div class="listing-category"` so this scope-discriminant
    // is reliable).
    let sidebar_pills = sidebar_html.matches(r#"<div class="category""#).count();
    assert_eq!(
        sidebar_pills, 4,
        "expected 4 sidebar pills (All + 3 categories); got {sidebar_pills}.\nSidebar:\n{sidebar_html}"
    );
    assert!(
        sidebar_html.contains(">All "),
        "expected leading All pill in default mode; got: {sidebar_html}"
    );
    // Counts: rust=2, design=1, elm=1, All=3.
    assert!(sidebar_html.contains(r#"<span class="quarto-category-count">(3)</span>"#));
    assert!(sidebar_html.contains(r#"<span class="quarto-category-count">(2)</span>"#));
    assert_eq!(
        sidebar_html
            .matches(r#"<span class="quarto-category-count">(1)</span>"#)
            .count(),
        2,
        "expected two count(1) pills (design + elm)"
    );

    // Sidebar wrapper id (#quarto-margin-sidebar) is present —
    // confirms the FULL_HTML_TEMPLATE branch is opening the
    // sidebar via the new margin_categories path.
    assert!(
        host.contains(r#"<div id="quarto-margin-sidebar""#),
        "expected #quarto-margin-sidebar wrapper; got:\n{host}"
    );
    // Categories heading present.
    assert!(host.contains(r#"<h5 class="quarto-listing-category-title">Categories</h5>"#));

    // L5 must not perturb L3's artifact-store wiring: the
    // vendored quarto-listing.js script reference still appears
    // in the rendered HTML (the click handler that consumes the
    // markup we emit).
    assert!(
        host.contains("quarto-listing.js"),
        "L5 must not perturb L3's quarto-listing.js artifact wiring; got:\n{host}"
    );
}

/// GH #1610: `categories: numbered` is Quarto 1's documented name for
/// the counted list. Q2 parsed it as disabled, so the page got no
/// sidebar at all. The fixture is the issue's repro.
#[test]
fn listing_with_categories_numbered_renders_counted_sidebar_e2e() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: t\nformat: html\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Home\nlisting:\n  contents: posts\n  categories: numbered\n---\n",
        );
        write(
            &p.join("posts/a/index.qmd"),
            "---\ntitle: A\ndate: 2026-01-01\ncategories: [x, y]\n---\n",
        );
        write(
            &p.join("posts/b/index.qmd"),
            "---\ntitle: B\ndate: 2026-01-02\ncategories: [x]\n---\n",
        );
    });

    let host = html_for(&outputs, "index");
    let sidebar = extract_sidebar_block(host);
    assert!(
        sidebar.contains(r#"<div class="quarto-listing-category category-default">"#),
        "expected the counted (category-default) sidebar; got:\n{sidebar}"
    );
    for pill in [
        r#"<div class="category" data-category="">All <span class="quarto-category-count">(2)</span></div>"#,
        r#"<div class="category" data-category="eA==">x <span class="quarto-category-count">(2)</span></div>"#,
        r#"<div class="category" data-category="eQ==">y <span class="quarto-category-count">(1)</span></div>"#,
    ] {
        assert!(
            sidebar.contains(pill),
            "missing {pill}; sidebar:\n{sidebar}"
        );
    }
    assert!(
        host.contains(r#"<div id="quarto-margin-sidebar""#),
        "expected #quarto-margin-sidebar wrapper; got:\n{host}"
    );
}

// ─────────── L5 snapshot tests #30–33 ──────────────────────────────
//
// Snapshot only the L5-owned subsets of the rendered HTML — the
// per-item chip blocks and the right-margin categories sidebar
// block — not the whole 30+ KB rendered page. Locks the canonical
// emit byte-for-byte while staying robust against unrelated changes
// (theme tweaks, navbar updates, code-highlight CSS, etc.).
//
// Snapshots live at `crates/quarto-core/tests/integration/snapshots/`
// per insta's default convention (the binary name `integration`
// becomes part of the snapshot filename prefix).

/// Extract every `<div class="listing-categories">…</div>` block
/// from the rendered HTML in document order, joined by blank lines.
/// Returns "(no chip blocks)" if none are present.
fn extract_chip_blocks(html: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let needle_open = r#"<div class="listing-categories">"#;
    let mut cursor = 0usize;
    while let Some(rel) = html[cursor..].find(needle_open) {
        let start = cursor + rel;
        // Locate the matching `</div>` closer for the chip block.
        // The block's *internal* `<div class="listing-category">` chips
        // each have their own `</div>`; the wrapper closer is the LAST
        // `</div>` before the next `<div` at the same indentation. Q1's
        // chip block is one line per chip + outer `</div>`, but the
        // doctemplate output reflows whitespace. We match the wrapper
        // by counting `<div` opens and `</div>` closes from the start
        // of the wrapper.
        let mut depth = 0i32;
        let mut pos = start;
        let block_end = loop {
            let next_open = html[pos..].find("<div").map(|i| pos + i);
            let next_close = html[pos..].find("</div>").map(|i| pos + i);
            match (next_open, next_close) {
                (Some(o), Some(c)) if o < c => {
                    depth += 1;
                    pos = o + 4;
                }
                (_, Some(c)) => {
                    depth -= 1;
                    pos = c + 6;
                    if depth == 0 {
                        break c + 6;
                    }
                }
                _ => break html.len(),
            }
        };
        out.push(html[start..block_end].trim_end());
        cursor = block_end;
    }
    if out.is_empty() {
        return "(no chip blocks)".to_string();
    }
    out.join("\n\n")
}

/// Extract the right-margin categories sidebar block — the heading
/// plus the container div. Returns "(no sidebar)" if absent.
///
/// We slice by locating the heading and walking forward through
/// the container's matching closer. Robust to whitespace because
/// we depth-count `<div` / `</div>` tokens.
fn extract_sidebar_block(html: &str) -> String {
    let heading_marker = r#"<h5 class="quarto-listing-category-title">"#;
    let Some(h_start) = html.find(heading_marker) else {
        return "(no sidebar)".to_string();
    };
    // Find the container open right after the heading closer.
    let after_heading = h_start + heading_marker.len();
    let h_close = html[after_heading..]
        .find("</h5>")
        .map_or(html.len(), |i| after_heading + i + "</h5>".len());
    let container_marker = r#"<div class="quarto-listing-category"#;
    let Some(rel) = html[h_close..].find(container_marker) else {
        return html[h_start..h_close].to_string();
    };
    let container_start = h_close + rel;
    // Depth-walk to find the matching `</div>`.
    let mut depth = 0i32;
    let mut pos = container_start;
    let container_end = loop {
        let next_open = html[pos..].find("<div").map(|i| pos + i);
        let next_close = html[pos..].find("</div>").map(|i| pos + i);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                pos = o + 4;
            }
            (_, Some(c)) => {
                depth -= 1;
                pos = c + 6;
                if depth == 0 {
                    break c + 6;
                }
            }
            _ => break html.len(),
        }
    };
    html[h_start..container_end].to_string()
}

/// Compose the L5-owned slice of the rendered output: chip blocks,
/// then a separator, then the sidebar. Used as the snapshot input
/// for tests #30–32.
fn l5_owned_slice(html: &str) -> String {
    format!(
        "=== chip blocks ===\n{}\n\n=== sidebar ===\n{}\n",
        extract_chip_blocks(html),
        extract_sidebar_block(html),
    )
}

// L5 plan §"Tests" #30 — default mode, three posts, snapshot the
// chip blocks + sidebar.
#[test]
fn snapshot_builtin_default_with_categories_default_mode() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            r#"---
title: Blog
listing:
  type: default
  categories: true
format: html
---
"#,
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\ncategories: [rust, design]\nformat: html\n---\nFirst body.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second\ndate: 2026-02-20\ncategories: [rust]\nformat: html\n---\nSecond body.\n",
        );
        write(
            &p.join("posts/c.qmd"),
            "---\ntitle: Third\ndate: 2026-03-05\ncategories: [elm]\nformat: html\n---\nThird body.\n",
        );
    });
    let host = html_for(&outputs, "index");
    insta::assert_snapshot!(l5_owned_slice(host));
}

// L5 plan §"Tests" #31 — cloud mode.
#[test]
fn snapshot_builtin_default_with_categories_cloud_mode() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            r#"---
title: Blog
listing:
  type: default
  categories: cloud
format: html
---
"#,
        );
        // Counts skewed so the cloud sizing is visibly different
        // across categories: rust=3 (largest), design=1, elm=1.
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\ncategories: [rust, design]\nformat: html\n---\nFirst body.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second\ndate: 2026-02-20\ncategories: [rust]\nformat: html\n---\nSecond body.\n",
        );
        write(
            &p.join("posts/c.qmd"),
            "---\ntitle: Third\ndate: 2026-03-05\ncategories: [elm, rust]\nformat: html\n---\nThird body.\n",
        );
    });
    let host = html_for(&outputs, "index");
    insta::assert_snapshot!(l5_owned_slice(host));
}

// L5 plan §"Tests" #32 — unnumbered mode.
#[test]
fn snapshot_builtin_default_with_categories_unnumbered_mode() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("posts/index.qmd"),
            r#"---
title: Blog
listing:
  type: default
  categories: unnumbered
format: html
---
"#,
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\ncategories: [rust, design]\nformat: html\n---\nFirst body.\n",
        );
        write(
            &p.join("posts/b.qmd"),
            "---\ntitle: Second\ndate: 2026-02-20\ncategories: [rust]\nformat: html\n---\nSecond body.\n",
        );
        write(
            &p.join("posts/c.qmd"),
            "---\ntitle: Third\ndate: 2026-03-05\ncategories: [elm]\nformat: html\n---\nThird body.\n",
        );
    });
    let host = html_for(&outputs, "index");
    insta::assert_snapshot!(l5_owned_slice(host));
}

// L5 plan §"Tests" #33 — two listings on one page, both with
// `categories: default`, aggregate sidebar should union both
// listings' categories. Snapshots the sidebar only since chips
// are scattered across two listing blocks (each chip block
// itself is covered by tests #30–32 + #38).
#[test]
fn snapshot_page_with_two_listings_aggregates_sidebar() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        // Single host page with two listings. Each listing's
        // `contents:` glob points at a different sub-dir so we
        // get a clean partition.
        write(
            &p.join("hub.qmd"),
            r#"---
title: Hub
listing:
  - id: posts
    type: default
    contents: "posts/*.qmd"
    categories: true
  - id: notes
    type: default
    contents: "notes/*.qmd"
    categories: true
format: html
---
"#,
        );
        // Posts: rust + design.
        write(
            &p.join("posts/p1.qmd"),
            "---\ntitle: P1\ndate: 2026-01-01\ncategories: [rust, design]\nformat: html\n---\nBody.\n",
        );
        write(
            &p.join("posts/p2.qmd"),
            "---\ntitle: P2\ndate: 2026-01-02\ncategories: [rust]\nformat: html\n---\nBody.\n",
        );
        // Notes: design + elm. design overlaps with posts; elm is
        // unique to notes; the sidebar should union all three.
        write(
            &p.join("notes/n1.qmd"),
            "---\ntitle: N1\ndate: 2026-02-01\ncategories: [design, elm]\nformat: html\n---\nBody.\n",
        );
        write(
            &p.join("notes/n2.qmd"),
            "---\ntitle: N2\ndate: 2026-02-02\ncategories: [elm]\nformat: html\n---\nBody.\n",
        );
    });
    let host = html_for(&outputs, "hub");
    insta::assert_snapshot!(extract_sidebar_block(host));
}

/// A post's author-supplied front-matter `image:` is document-
/// relative (Q1 semantics). The listing host page must emit a src
/// that resolves from the host, and the file must be copied into
/// the output tree even though no page body references it. The
/// same project-relative form is what the RSS feed builder expects
/// (`build_item_image` joins it with the project dir). See
/// bd-qv2lsab0.
#[test]
fn front_matter_image_is_rebased_and_copied() {
    let (dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"Blog\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  contents: posts\nformat: html\n---\n",
        );
        write(
            &p.join("posts/first.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nimage: \"cover.png\"\nformat: html\n---\n\nBody.\n",
        );
        // Content is irrelevant to the copy machinery; any bytes do.
        write(&p.join("posts/cover.png"), "not-really-a-png");
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains(r#"src="posts/cover.png""#),
        "front-matter image src must be rebased to resolve from the host page; got:\n{}",
        host
    );
    assert!(
        !host.contains(r#"src="cover.png""#),
        "raw document-relative src must not leak into the host page"
    );
    assert!(
        dir.join("_site/posts/cover.png").exists(),
        "front-matter image must be copied into the output tree"
    );
}

/// Same rebase, nested host: a listing page *inside* posts/ whose
/// item images live beside the items. Host-relative src, no
/// `posts/` prefix.
#[test]
fn front_matter_image_rebase_nested_host() {
    let (dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"Blog\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Home\nformat: html\n---\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Posts\nlisting:\n  contents: \"*.qmd\"\nformat: html\n---\n",
        );
        write(
            &p.join("posts/first.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nimage: \"cover.png\"\nformat: html\n---\n\nBody.\n",
        );
        write(&p.join("posts/cover.png"), "not-really-a-png");
    });

    // Two outputs share the stem `index`; find the posts one by content.
    let host = outputs
        .iter()
        .find(|(_, h)| h.contains("quarto-listing"))
        .map(|(_, h)| h.as_str())
        .expect("posts listing output");
    assert!(
        host.contains(r#"src="cover.png""#),
        "nested host: src must be host-relative; got:\n{}",
        host
    );
    assert!(dir.join("_site/posts/cover.png").exists());
}

/// bd-epk8cmdl: a front-matter `image: /assets/…` is site-root
/// relative — the same project-relative path as `assets/…` — so it is
/// relativized per host page and copied, instead of being passed
/// through as a host-absolute link that breaks under a deploy subpath.
#[test]
fn front_matter_rooted_image_anchors_at_project_root() {
    let (dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"Blog\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Home\nformat: html\n---\n",
        );
        write(
            &p.join("posts/index.qmd"),
            "---\ntitle: Posts\nlisting:\n  contents: \"*.qmd\"\nformat: html\n---\n",
        );
        write(
            &p.join("posts/first.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\nimage: \"/assets/cover.png\"\nformat: html\n---\n\nBody.\n",
        );
        write(&p.join("assets/cover.png"), "not-really-a-png");
    });

    let host = outputs
        .iter()
        .find(|(_, h)| h.contains("quarto-listing"))
        .map(|(_, h)| h.as_str())
        .expect("posts listing output");
    assert!(
        host.contains(r#"src="../assets/cover.png""#),
        "rooted image src must be relativized to the nested host; got:\n{}",
        host
    );
    assert!(
        !host.contains(r#"src="/assets/cover.png""#),
        "host-absolute src must not survive into the page"
    );
    assert!(
        dir.join("_site/assets/cover.png").exists(),
        "rooted front-matter image must be copied into the output tree"
    );
}

/// The listing SCSS layer must reach the *rendered site's* theme CSS
/// (bd-57y4). quarto-sass unit tests can't see whether the pipeline
/// wired the layer; this is the brand_render.rs-shaped guard. The
/// layer is unconditional (Q1 parity), so any HTML render carries it —
/// asserted here on a listing project where it visibly matters.
#[test]
fn listing_css_rules_land_in_rendered_theme_css() {
    let (dir, _outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"Blog\"\nformat:\n  html:\n    theme: cosmo\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  contents: posts\nformat: html\n---\n",
        );
        write(
            &p.join("posts/first.qmd"),
            "---\ntitle: First\ndate: 2026-01-15\ncategories: [news]\nformat: html\n---\n\nBody.\n",
        );
    });

    let mut css = String::new();
    for entry in walkdir::WalkDir::new(dir.join("_site"))
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.path().extension().and_then(|e| e.to_str()) == Some("css") {
            css.push_str(&read(entry.path()));
        }
    }
    assert!(
        css.contains(".quarto-listing"),
        "rendered theme CSS must contain .quarto-listing rules"
    );
    assert!(
        css.contains(".listing-category"),
        "rendered theme CSS must contain category-chip rules"
    );
}

// ─────────────────────────────────────────────────────────────────
// bd-listing-ellipsis-no-matching-l963osy1: hidden "No matching
// items" placeholder + derived-description ellipsis.
//
// The 62-char fixture sentence below truncates at
// `max-description-length: 40` to exactly
// "alpha bravo charlie delta echo foxtrot…" under Q1's
// `truncateText(s, 40, "space")` (first 40 chars, drop one, cut at
// the last space, append `…`).
// ─────────────────────────────────────────────────────────────────

const LONG_SENTENCE: &str = "alpha bravo charlie delta echo foxtrot golf hotel india juliet";
const TRUNCATED_SENTENCE: &str = "alpha bravo charlie delta echo foxtrot…";

/// Default-type listing page: emits the hidden no-matching
/// placeholder (Q1's `_pagination.ejs.md` parity) and the derived
/// description ends with `…`.
///
/// The post has no `description:`, so the description is derived from
/// its first paragraph and truncated at `max-description-length`
/// (bd-listing-default-no-derived-desc-m0wrr8ty).
#[test]
fn default_listing_emits_no_matching_placeholder_and_derived_ellipsis() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  contents: posts\n  max-description-length: 40\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            &format!("---\ntitle: Alpha\ndate: 2026-01-01\nformat: html\n---\n\n{LONG_SENTENCE}\n"),
        );
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains(r#"class="listing-no-matching d-none""#),
        "expected hidden no-matching placeholder div; got:\n{}",
        host
    );
    assert!(
        host.contains("No matching items"),
        "expected default-English no-matching text; got:\n{}",
        host
    );
    assert!(
        host.contains(TRUNCATED_SENTENCE),
        "expected derived description truncated with ellipsis; got:\n{}",
        host
    );
}

/// Custom-template listing (the Connect-docs cookbook shape from the
/// strand's repro): the no-matching placeholder and the derived-
/// description ellipsis both apply to `type: custom` too. Unlike the
/// default template, the repro template emits the description
/// envelope markers unconditionally, so this path is independent of
/// the `$if(description)$` guard and the precedence bug.
#[test]
fn custom_listing_emits_no_matching_placeholder_and_derived_ellipsis() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Custom Listing\nlisting:\n  type: custom\n  template: listing.template\n  contents: posts\n  max-description-length: 40\nformat: html\n---\n",
        );
        write(
            &p.join("listing.template"),
            "$for(items)$\n[$items.title$]($items.path$)\n\n::: {.listing-description}\n```{=html}\n$items.description-placeholder-begin$\n```\n\n$if(items.description)$\n$items.description$\n$endif$\n\n```{=html}\n$items.description-placeholder-end$\n```\n:::\n\n$endfor$\n",
        );
        write(
            &p.join("posts/a.qmd"),
            &format!("---\ntitle: Alpha\nformat: html\n---\n\n{LONG_SENTENCE}\n"),
        );
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains(r#"class="listing-no-matching d-none""#),
        "expected hidden no-matching placeholder div on custom listing; got:\n{}",
        host
    );
    assert!(
        host.contains("No matching items"),
        "expected no-matching text on custom listing; got:\n{}",
        host
    );
    assert!(
        host.contains(TRUNCATED_SENTENCE),
        "expected derived description truncated with ellipsis; got:\n{}",
        host
    );
    // The envelope markers themselves must be gone.
    assert!(
        !host.contains("desc-begin(5A0113B34292)") && !host.contains("desc-end(5A0113B34292)"),
        "description envelope markers must be stripped"
    );
}

/// The placeholder text is localized: `lang: de` renders the
/// `listing-page-no-matches` term from `_language-de.yml`
/// ("Keine Treffer"), not the English default.
#[test]
fn no_matching_placeholder_is_localized() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nlang: de\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  contents: posts\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: Alpha\ndate: 2026-01-01\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains(r#"class="listing-no-matching d-none""#),
        "expected hidden no-matching placeholder div; got:\n{}",
        host
    );
    assert!(
        host.contains("Keine Treffer"),
        "expected German no-matching text under lang: de; got:\n{}",
        host
    );
    assert!(
        !host.contains("No matching items"),
        "English fallback must not appear when lang: de provides the term"
    );
}

/// bd-pcmdb7qg: an explicit `description:` is truncated at the
/// listing's `max-description-length` (with `…`), Q1 parity. The
/// post body is heading-only so no derived paragraph exists — the
/// post-render substitution keeps the template fallback, which is
/// the binding-truncated explicit description.
#[test]
fn explicit_description_truncated_at_max_length() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  contents: posts\n  max-description-length: 40\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            &format!(
                "---\ntitle: Alpha\ndate: 2026-01-01\ndescription: \"{LONG_SENTENCE}\"\nformat: html\n---\n\n# Heading only\n"
            ),
        );
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains(TRUNCATED_SENTENCE),
        "expected explicit description truncated with ellipsis; got:\n{}",
        host
    );
    assert!(
        !host.contains("golf hotel india juliet"),
        "explicit description must not appear untruncated"
    );
}

/// bd-pcmdb7qg: `max-description-length: 0` disables explicit-
/// description truncation (Q1 treats 0 as missing).
#[test]
fn explicit_description_untruncated_when_max_length_zero() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  contents: posts\n  max-description-length: 0\nformat: html\n---\n",
        );
        write(
            &p.join("posts/a.qmd"),
            &format!(
                "---\ntitle: Alpha\ndate: 2026-01-01\ndescription: \"{LONG_SENTENCE}\"\nformat: html\n---\n\n# Heading only\n"
            ),
        );
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains(LONG_SENTENCE),
        "expected full explicit description with truncation disabled; got:\n{}",
        host
    );
}

// ─────────────────────────────────────────────────────────────────
// L10 — contract tests for the idioms the migration docs teach
// (bd-hzsi). These lock behaviour that
// `docs/guides/projects/listing-templates.qmd` asserts. All three
// pass against unmodified production code: they exist so the
// documented idioms cannot silently rot, and so the two *silent*
// failure modes (raw HTML is neither link-rewritten nor
// resource-collected) stay pinned as deliberate contract rather
// than drifting into accidental "fixes".
// ─────────────────────────────────────────────────────────────────

/// The custom-template spelling the docs use is `$it.<key>$` inside
/// `$for(items)$` (`$items.<key>$` is an accepted alias, covered by
/// `custom_listing_emits_no_matching_placeholder_and_derived_ellipsis`).
/// This pins the documented spelling *and* the documented envelope
/// shape: the `description-placeholder-begin`/`-end` markers are
/// emitted **unconditionally**, outside the `$if(it.description)$`
/// guard, so an item with no front-matter `description:` still gets
/// a post-render first-paragraph preview. The built-ins gate the
/// whole envelope on `$if(description)$` and therefore do *not*
/// get this; a custom template can do better, which is the point
/// the docs make.
#[test]
fn custom_template_it_spelling_derives_description_without_front_matter() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  type: custom\n  template: card.template\n  contents: posts\nformat: html\n---\n",
        );
        // Exactly the shape documented in the "Descriptions and the
        // placeholder envelope" section: markers unconditional, the
        // explicit-description fallback guarded.
        write(
            &p.join("card.template"),
            "$for(items)$\n[$it.title$]($it.path$)\n\n::: {.listing-description}\n```{=html}\n$it.description-placeholder-begin$\n```\n\n$if(it.description)$\n$it.description$\n$endif$\n\n```{=html}\n$it.description-placeholder-end$\n```\n:::\n\n$endfor$\n",
        );
        // No `description:` in front matter — the preview must come
        // from the rendered page's first paragraph.
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: Alpha\nformat: html\n---\n\nDerived from the first paragraph.\n",
        );
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains("Derived from the first paragraph."),
        "unconditional envelope must yield a derived description for an item \
         with no front-matter `description:`; got:\n{}",
        host
    );
    assert!(
        !host.contains("desc-begin(5A0113B34292)") && !host.contains("desc-end(5A0113B34292)"),
        "envelope markers must be stripped from the output; got:\n{}",
        host
    );
}

/// The #1 porting trap, pinned in both directions: a markdown link
/// built from `$it.path$` is rewritten by `LinkRewriteTransform` to
/// the output URL, while a raw-HTML anchor over the same value is
/// not — `Inline::RawInline` is a no-op leaf in that transform
/// (`transforms/link_rewrite.rs`). Quarto 1's EJS received
/// already-resolved `.html` hrefs and raw HTML was the norm there,
/// so a carried-over template ships a dead `.qmd` href with no
/// diagnostic.
#[test]
fn custom_template_markdown_anchor_is_rewritten_raw_anchor_is_not() {
    let (_dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            "---\ntitle: Blog\nlisting:\n  type: custom\n  template: card.template\n  contents: posts\nformat: html\n---\n",
        );
        write(
            &p.join("card.template"),
            "$for(items)$\nmd: [$it.title$]($it.path$)\n\nraw: `<a href=\"$it.path$\">$it.title$</a>`{=html}\n\n$endfor$\n",
        );
        write(
            &p.join("posts/a.qmd"),
            "---\ntitle: Alpha\nformat: html\n---\n\nBody.\n",
        );
    });

    let host = html_for(&outputs, "index");
    assert!(
        host.contains(r#"href="posts/a.html""#),
        "markdown link must be rewritten to the output URL; got:\n{}",
        host
    );
    // Deliberate, documented behaviour — not a bug to be "fixed"
    // without also updating listing-templates.qmd and paths.qmd.
    assert!(
        host.contains(r#"href="posts/a.qmd""#),
        "raw-HTML anchor must pass through unrewritten (RawInline is a no-op \
         leaf in LinkRewriteTransform); got:\n{}",
        host
    );
}

/// The same split costs *two* things for images rather than one: a
/// markdown image is rewritten **and** collected for copying, while
/// a raw `<img>` is neither — so the asset never reaches the output
/// tree at all and the `src` 404s.
///
/// The two image paths come from inline-record fields on purpose.
/// When the image is an item *document's* own front-matter `image:`,
/// that page's render copies it regardless (see
/// `front_matter_image_is_rebased_and_copied`), which **masks** the
/// bug — the raw-`<img>` template appears to work. Record and custom
/// fields have no such second copier, which is where it bites.
#[test]
fn custom_template_markdown_image_is_copied_raw_image_is_not() {
    let (dir, outputs) = render_project(|p| {
        write(
            &p.join("_quarto.yml"),
            "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
        );
        write(
            &p.join("index.qmd"),
            concat!(
                "---\ntitle: Blog\nlisting:\n  type: custom\n  template: card.template\n",
                "  contents:\n",
                "    - title: MdItem\n      href: https://example.com/md\n      pic-md: images/md.png\n",
                "    - title: RawItem\n      href: https://example.com/raw\n      pic-raw: images/raw.png\n",
                "format: html\n---\n"
            ),
        );
        write(
            &p.join("card.template"),
            "$for(items)$\n$if(it.pic-md)$md: ![]($it.pic-md$)$endif$\n$if(it.pic-raw)$raw: `<img src=\"$it.pic-raw$\">`{=html}$endif$\n\n$endfor$\n",
        );
        write(&p.join("images/md.png"), "not-really-a-png");
        write(&p.join("images/raw.png"), "not-really-a-png");
    });

    let host = html_for(&outputs, "index");
    // Both render a src; the difference is invisible in the HTML.
    assert!(
        host.contains(r#"src="images/md.png""#) && host.contains(r#"src="images/raw.png""#),
        "both forms must emit a src (the failure is not visible in the markup); got:\n{}",
        host
    );
    assert!(
        dir.join("_site/images/md.png").exists(),
        "markdown image must be collected and copied into the output tree"
    );
    // Deliberate, documented behaviour — see the doc-comment above.
    assert!(
        !dir.join("_site/images/raw.png").exists(),
        "raw-HTML <img> must not be collected (RawInline is a no-op leaf in \
         ResourceCollector), so the asset never reaches the output tree"
    );
}

/// Element depth (count of unclosed `<div>`s) at each opening
/// `<div class="<class>…">` in `html`, in document order.
fn div_depths_of(html: &str, class: &str) -> Vec<usize> {
    let needle = format!(r#"<div class="{class}"#);
    html.match_indices(&needle)
        .map(|(at, _)| {
            let before = &html[..at];
            before.matches("<div").count() - before.matches("</div").count()
        })
        .collect()
}

/// Write a website whose `index.qmd` lists `n` trivial docs with a
/// listing of type `kind`.
fn many_items_fixture(p: &std::path::Path, kind: &str, n: usize) {
    write(
        &p.join("_quarto.yml"),
        "project:\n  type: website\n  output-dir: _site\nwebsite:\n  title: \"My Site\"\n",
    );
    write(
        &p.join("index.qmd"),
        &format!("---\ntitle: Home\nlisting:\n  type: {kind}\n  contents: \"p/*.qmd\"\n---\n"),
    );
    for i in 1..=n {
        write(
            &p.join(format!("p/d{i:03}.qmd")),
            &format!("---\ntitle: \"Doc {i:03}\"\n---\n\nHello world\n"),
        );
    }
}

/// bd-mlmkev01: the item partials end in `:::`, and doctemplate
/// strips a partial's final newline, so `$items:item-default()$`
/// glued each item's closing fence onto the next item's opening
/// fence and every item nested one level deeper than the last.
/// Items must be siblings.
#[test]
fn default_and_grid_items_are_siblings() {
    for (kind, item_class) in [("default", "quarto-post"), ("grid", "g-col-1")] {
        let (_dir, outputs) = render_project(|p| many_items_fixture(p, kind, 3));
        let depths = div_depths_of(html_for(&outputs, "index"), item_class);
        assert_eq!(depths.len(), 3, "{kind}: expected 3 items, got {depths:?}");
        assert!(
            depths.iter().all(|d| *d == depths[0]),
            "{kind}: listing items must be siblings at one depth, got {depths:?}"
        );
    }
}

/// bd-mlmkev01: with per-item nesting, ~90 items exceeded the
/// parser's 99-level limit and the whole listing was dropped.
#[test]
fn default_and_grid_listings_with_120_items_render_every_item() {
    for (kind, item_class) in [("default", "quarto-post"), ("grid", "g-col-1")] {
        let (_dir, outputs) = render_project(|p| many_items_fixture(p, kind, 120));
        let depths = div_depths_of(html_for(&outputs, "index"), item_class);
        assert_eq!(
            depths.len(),
            120,
            "{kind}: expected all 120 items in the listing"
        );
    }
}
