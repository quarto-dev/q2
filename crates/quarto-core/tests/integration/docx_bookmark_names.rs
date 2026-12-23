/*
 * tests/integration/docx_bookmark_names.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1649: a docx bookmark is named after the id it marks (`fig-plot` is
 * `_fig_plot`), and links use the same name. Pandoc's docx writer adds the
 * leading `_`. An id with no safe readable name keeps Pandoc's hash.
 */

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use regex::Regex;
use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// Bookmark names and internal link anchors, in document order (footnotes
/// after the body).
struct Names {
    bookmarks: Vec<String>,
    anchors: Vec<String>,
}

impl Names {
    fn has(&self, name: &str) -> bool {
        self.bookmarks.iter().any(|b| b == name)
    }

    fn assert_all_links_resolve(&self) {
        for anchor in &self.anchors {
            assert!(
                self.has(anchor),
                "no bookmark for anchor {anchor}: {:?}",
                self.bookmarks
            );
        }
    }
}

fn render(qmd: &str) -> Names {
    let temp = TempDir::new().unwrap();
    let input = temp.path().join("doc.qmd");
    std::fs::write(&input, qmd).unwrap();
    let image = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/pandoc-recordings/sources/images/img/square.png");
    std::fs::copy(image, temp.path().join("a.png")).unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let output = render_document_to_file(
        &input,
        "docx",
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("render to docx: {e:?}"))
    .output_path;

    let mut zip = zip::ZipArchive::new(std::fs::File::open(output).unwrap()).unwrap();
    let mut xml = String::new();
    for part in ["word/document.xml", "word/footnotes.xml"] {
        zip.by_name(part).unwrap().read_to_string(&mut xml).unwrap();
    }
    let all = |pattern: &str| {
        Regex::new(pattern)
            .unwrap()
            .captures_iter(&xml)
            .map(|c| c[1].to_string())
            .collect()
    };
    Names {
        bookmarks: all(r#"<w:bookmarkStart [^>]*w:name="([^"]*)""#),
        anchors: all(r#"<w:hyperlink [^>]*w:anchor="([^"]*)""#),
    }
}

fn is_hash(name: &str) -> bool {
    Regex::new("^_[0-9a-f]{39}$").unwrap().is_match(name)
}

#[test]
fn docx_bookmarks_are_named_after_their_ids() {
    let names = render(
        r#"---
title: T
format: docx
abstract: "See [the introduction](#sec-intro)."
---

# Introduction {#sec-intro}

![A figure](a.png){#fig-plot}

| a | b |
|---|---|
| 1 | 2 |

: A table {#tbl-cars}

$$
x = 1
$$ {#eq-one}

::: {#thm-line}
A theorem.
:::

See @fig-plot, @tbl-cars, @eq-one, @thm-line, [a link](#sec-intro) and a note.^[In @fig-plot.]
"#,
    );
    for name in [
        "_sec_intro",
        "_fig_plot",
        "_tbl_cars",
        "_eq_one",
        "_thm_line",
    ] {
        assert!(names.has(name), "no {name} in {:?}", names.bookmarks);
        assert!(
            names.anchors.iter().any(|a| a == name),
            "no link to {name}: {:?}",
            names.anchors
        );
    }
    // The figure is linked from the body and from the footnote, the section
    // from the body and from the abstract.
    for name in ["_fig_plot", "_sec_intro"] {
        assert_eq!(names.anchors.iter().filter(|a| *a == name).count(), 2);
    }
    names.assert_all_links_resolve();
}

/// Word compares bookmark names without case, so `fig-Case` and `fig-case`
/// collide too. Which ids fall back doesn't depend on their order.
#[test]
fn docx_bookmarks_that_would_collide_keep_a_hash() {
    let names = render(
        "---\ntitle: T\nformat: docx\n---\n\n\
         [a]{#one-two} [b]{#one_two} [c]{#x-Case} [d]{#x-case} [e]{#other-id}\n\n\
         [a](#one-two) [b](#one_two) [c](#x-Case) [d](#x-case) [e](#other-id)\n",
    );
    let [a, b, c, d, e] = names.anchors.as_slice() else {
        panic!("expected five links: {:?}", names.anchors);
    };
    assert_eq!(b, "_one_two");
    assert_eq!(e, "_other_id");
    for hashed in [a, c, d] {
        assert!(is_hash(hashed), "{hashed}");
    }
    // Nothing but the five ids is bookmarked (no internal Div leaks through).
    assert_eq!(names.bookmarks, names.anchors);
    let unique: std::collections::BTreeSet<_> = names.anchors.iter().collect();
    assert_eq!(unique.len(), 5, "{:?}", names.anchors);
    names.assert_all_links_resolve();
}

/// Word's limit is 40 characters, one of which is Pandoc's `_`.
#[test]
fn docx_bookmarks_over_words_length_limit_keep_a_hash() {
    let fits = format!("x-{}", "a".repeat(37));
    let too_long = format!("y-{}", "a".repeat(38));
    let names = render(&format!(
        "---\ntitle: T\nformat: docx\n---\n\n\
         [a]{{#{fits}}} [b]{{#{too_long}}}\n\n[a](#{fits}) [b](#{too_long})\n"
    ));
    assert_eq!(names.anchors[0], format!("_x_{}", "a".repeat(37)));
    assert!(is_hash(&names.anchors[1]), "{}", names.anchors[1]);
    names.assert_all_links_resolve();
}
