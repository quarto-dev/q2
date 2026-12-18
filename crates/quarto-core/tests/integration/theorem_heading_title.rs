/*
 * tests/integration/theorem_heading_title.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1474: a heading opening a theorem or proof div is its title in HTML
 * output, as it already is in docx.
 */

//! End-to-end tests for the leading-heading title of theorem and proof
//! divs. The HTML profiles run `sectionize`; the heading must be consumed
//! as the title before sectionize wraps it in a section.

use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

const SOURCE: &str = "::: {#thm-a}
## Pythagoras
$a^2 + b^2 = c^2$.
:::

::: {.proof}
## Of the claim
Trivial.
:::
";

fn render(source: &str, format: &str) -> String {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    std::fs::write(dir.join("doc.qmd"), source).unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let result = render_to_file(
        &dir.join("doc.qmd"),
        format,
        &RenderToFileOptions::default(),
        runtime,
    )
    .expect("render");
    std::fs::read_to_string(&result.output_path).expect("read output")
}

const NAMED_SOURCE: &str = "::: {#thm-a name=\"Pythagoras\"}
$a^2 + b^2 = c^2$.
:::

::: {.proof name=\"Of the claim\"}
Trivial.
:::
";

/// The page body with whitespace runs collapsed, so layout differences
/// between the two sources do not matter.
fn normalized_body(html: &str) -> String {
    let start = html
        .find("<main")
        .or_else(|| html.find("class=\"slides\""))
        .expect("<main or slides container in output");
    let main = &html[start..];
    let end = main.find("</main>").or_else(|| main.find("</body>"));
    main[..end.expect("end of body in output")]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A leading heading renders exactly like the `name=` attribute, which is
/// the established way to title a theorem or proof.
fn check(format: &str, number_sections: bool) {
    let front = if number_sections {
        "---
number-sections: true
---

"
    } else {
        ""
    };
    let heading = normalized_body(&render(&format!("{front}{SOURCE}"), format));
    let named = normalized_body(&render(&format!("{front}{NAMED_SOURCE}"), format));
    let label = format!("{format}, number-sections={number_sections}");
    assert!(
        !heading.contains("<h2"),
        "{label}: the leading headings must become titles, not <h2>:
{heading}"
    );
    assert!(
        format == "revealjs" || !heading.contains("<section"),
        "{label}: the leading headings must not become sections:
{heading}"
    );
    assert!(
        heading.contains(THEOREM_TITLE),
        "{label}: expected the theorem title {THEOREM_TITLE}:
{heading}"
    );
    // The proof's title is only checked for presence: how q2 renders a
    // proof title still differs from Quarto 1 (#1474), for the heading and
    // the name= form alike.
    assert!(
        heading.contains("Of the claim"),
        "{label}: the proof heading text must be kept as its title:
{heading}"
    );
    assert_eq!(
        heading, named,
        "{label}: heading form differs from name= form"
    );
}

/// The title Quarto 1 renders for the theorem, with or without numbered
/// sections.
const THEOREM_TITLE: &str =
    "<span class=\"theorem-title\"><strong>Theorem 1 (Pythagoras)</strong></span>";

#[test]
fn html_leading_heading_is_title() {
    check("html", false);
}

#[test]
fn html_leading_heading_is_title_with_number_sections() {
    check("html", true);
}

/// Revealjs already took the heading as the title before this fix (slide
/// construction only splits top-level blocks); this guards that.
#[test]
fn revealjs_leading_heading_is_title() {
    check("revealjs", false);
}

/// Quarto 1 takes a leading heading of any level as the title, not only `##`.
#[test]
fn html_leading_level3_heading_is_title() {
    let html = normalized_body(&render(
        "::: {#thm-a}
### Pythagoras
$a^2 + b^2 = c^2$.
:::
",
        "html",
    ));
    assert!(
        !html.contains("<h3"),
        "the leading heading must become the title, not <h3>:
{html}"
    );
    assert!(
        html.contains(THEOREM_TITLE),
        "expected the theorem title {THEOREM_TITLE}:
{html}"
    );
}
