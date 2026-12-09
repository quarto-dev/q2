/*
 * tex_goldens/corpus.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The initial TeX fixture documents (plan 6.3b).
 */

//! The documents plan 6.3b ported or wrote into the corpus layout of plan 6.3a.
//!
//! Plan 6.3b owns these topics: `auto-install`, `annotations`, `babel`, `bibliography`,
//! `callouts`, `eps`, `floats`, `fonts`, `index`, `margin`, `plain`, `remote-image`, `svg`, and
//! the one `pdf-standard` document `pdf-standard-env` (the other `pdf-standard` document and its
//! module belong to plan 3.6). Each document renders as `.tex` through the real Pandoc-hybrid
//! stage list truncated after `pandoc-write` (the writer's output before any fixup, so the
//! goldens survive plan 4.1), and the writer's output is snapshotted as `tex_<topic>__<name>.snap`.
//!
//! **Gates.** A manifest gate says what a document needs for its *PDF build* (`compile`,
//! `ghostscript`) or for rendering at all (`network`, `rsvg-convert`). Only the second kind
//! decides whether the `.tex` render runs here ([`render_skip_reason`]); the PDF build is the
//! gated tier of plans 6.5a, 6.11 and 7.4. Documents that live in a subdirectory of their topic
//! (`svg/<case>/index.qmd`) are rendered from a temporary copy of that subdirectory, so the
//! SVG conversion's side file `<stem>.pdf` never lands in the source tree and a stale `.pdf`
//! cannot change a result.
//!
//! **The SVG conversion is not exercised here.** `quarto-post/pdf-images.lua` converts an SVG
//! to a `.pdf` (under `<stem>_files/mediabag/`) for any TeX output, but it tests
//! `_quarto.file.exists(image.src)` against the Pandoc child's working directory, which is the
//! process directory until plan 6.5a sets it to the source directory. A test process runs in the
//! crate directory, so the `svg` goldens below keep `\includesvg`; plan 6.5a changes them and
//! adds the gated subfolder fixture. Run from the document's directory, the real binary does
//! convert (recorded in this plan's end-to-end evidence).

use super::*;
use quarto_test::fixture_manifest::load_manifest;

/// A document of the corpus: topic, path in the topic directory, and the snapshot name.
struct Doc {
    topic: &'static str,
    path: &'static str,
    name: &'static str,
    /// The format of the run (`latex`: a `pdf` run needs a TeX engine, plan 6.5a).
    format: &'static str,
    /// Text the writer's output must contain.
    has: &'static [&'static str],
    /// Text the writer's output must not contain.
    lacks: &'static [&'static str],
}

const DOCS: &[Doc] = &[
    Doc {
        topic: "bibliography",
        path: "biblatex.qmd",
        name: "biblatex",
        format: "latex",
        has: &["\\autocite", "\\documentclass"],
        lacks: &["\\citep{"],
    },
    Doc {
        topic: "bibliography",
        path: "natbib.qmd",
        name: "natbib",
        format: "latex",
        has: &["\\citep{adami2020}", "\\citet{allaire}"],
        lacks: &["\\autocite"],
    },
    Doc {
        topic: "bibliography",
        path: "citeproc.qmd",
        name: "citeproc",
        format: "latex",
        has: &["Adami"],
        lacks: &["\\citep{adami2020}", "\\autocite"],
    },
    Doc {
        topic: "bibliography",
        path: "refs-div-natbib.qmd",
        name: "refs-div-natbib",
        format: "latex",
        has: &["\\citep{knuth84}", "refs"],
        lacks: &[],
    },
    Doc {
        topic: "bibliography",
        path: "refs-div-biblatex.qmd",
        name: "refs-div-biblatex",
        format: "latex",
        has: &["\\autocite{knuth84}", "refs"],
        lacks: &[],
    },
    Doc {
        topic: "bibliography",
        path: "table-citation.qmd",
        name: "table-citation",
        format: "latex",
        has: &["\\citep{knuth84}", "\\begin{longtable}"],
        lacks: &[],
    },
    Doc {
        topic: "index",
        path: "make-index.qmd",
        name: "make-index",
        format: "latex",
        has: &["\\index{Raw Index}", "\\printindex", "\\makeindex"],
        lacks: &[],
    },
    Doc {
        topic: "index",
        path: "make-index-custom.qmd",
        name: "make-index-custom",
        format: "latex",
        has: &["\\index{Bibliography}", "\\printindex"],
        lacks: &[],
    },
    Doc {
        topic: "babel",
        path: "babel.qmd",
        name: "babel",
        format: "latex",
        has: &[
            "\\usepackage[french]{babel}",
            "\\languagename",
            "\\index{Clowns}",
        ],
        lacks: &[],
    },
    Doc {
        topic: "eps",
        path: "estopdf.qmd",
        name: "estopdf",
        format: "latex",
        has: &["\\usepackage{epstopdf}", "soccer.eps"],
        lacks: &[],
    },
    Doc {
        topic: "fonts",
        path: "missing-font.qmd",
        name: "missing-font",
        format: "latex",
        has: &["\\usepackage{fontawesome}", "\\faApple"],
        lacks: &[],
    },
    Doc {
        topic: "auto-install",
        path: "all.qmd",
        name: "all",
        format: "latex",
        has: &["\\usepackage{fontawesome5}", "\\faAirbnb", "\\printindex"],
        lacks: &[],
    },
    Doc {
        topic: "plain",
        path: "plain.qmd",
        name: "plain",
        format: "latex",
        has: &["Hello World", "\\begin{document}"],
        lacks: &[],
    },
    Doc {
        topic: "pdf-standard",
        path: "pdf-standard-env.qmd",
        name: "pdf-standard-env",
        format: "latex",
        has: &["PDF Standard from Environment Variable"],
        lacks: &["\\DocumentMetadata"],
    },
    Doc {
        topic: "svg",
        path: "with-rsvg/index.qmd",
        name: "with-rsvg",
        format: "latex",
        has: &["\\includesvg", "simple-svg.svg"],
        lacks: &[],
    },
    Doc {
        topic: "svg",
        path: "with-rsvg-with-pdf/index.qmd",
        name: "with-rsvg-with-pdf",
        format: "latex",
        has: &["\\includesvg", "simple-svg.svg"],
        lacks: &[],
    },
    Doc {
        topic: "svg",
        path: "without-rsvg-no-pdf/index.qmd",
        name: "without-rsvg-no-pdf",
        format: "latex",
        has: &["\\includesvg", "test-no-pdf"],
        lacks: &[],
    },
    Doc {
        topic: "remote-image",
        path: "remote-image.qmd",
        name: "remote-image",
        format: "latex",
        has: &["\\includegraphics"],
        lacks: &["https://"],
    },
    Doc {
        topic: "callouts",
        path: "callouts-figures.qmd",
        name: "callouts-figures",
        format: "latex",
        has: &["\\begin{tcolorbox}", "\\begin{figure}", "\\includegraphics"],
        lacks: &[],
    },
    Doc {
        topic: "floats",
        path: "floats-crossrefs.qmd",
        name: "floats-crossrefs",
        format: "latex",
        has: &[
            "\\begin{figure}",
            "\\begin{longtable}",
            "Figure~\\ref{fig-one}",
            "Table~\\ref{tbl-one}",
        ],
        lacks: &[],
    },
    Doc {
        topic: "margin",
        path: "margin-content.qmd",
        name: "margin-content",
        format: "latex",
        has: &["Margin note text.", "\\marginnote"],
        lacks: &[],
    },
    Doc {
        topic: "annotations",
        path: "annotations-on.qmd",
        name: "annotations-on",
        format: "latex",
        has: &["Sets x."],
        lacks: &[],
    },
    Doc {
        topic: "annotations",
        path: "annotations-off.qmd",
        name: "annotations-off",
        format: "latex",
        has: &["Sets x."],
        lacks: &[],
    },
];

/// Gates that decide whether the `.tex` render runs (the others gate the PDF build).
const RENDER_GATES: &[&str] = &["network", "rsvg-convert"];

/// Why the `.tex` render of a document with these manifest `gates` is skipped here.
fn render_skip_reason(gates: &[String]) -> Option<String> {
    skip_reason(&render_gates(gates))
}

/// The manifest `gates` that decide the `.tex` render.
fn render_gates(gates: &[String]) -> Vec<&str> {
    gates
        .iter()
        .map(String::as_str)
        .filter(|g| RENDER_GATES.contains(g))
        .collect()
}

fn manifest_gates(doc: &Doc) -> Vec<String> {
    load_manifest(&fixtures_dir().join(doc.topic))
        .unwrap_or_else(|e| panic!("manifest of `{}`: {e}", doc.topic))
        .into_iter()
        .find(|e| e.path == doc.path)
        .unwrap_or_else(|| panic!("{}/{} is not in its manifest", doc.topic, doc.path))
        .gates
}

/// Render `doc` from a temporary copy of its directory; `None` when a gate is closed.
fn render(doc: &Doc) -> Option<String> {
    let gates = manifest_gates(doc);
    if skip_for(&render_gates(&gates)) {
        return None;
    }
    let temp = tempfile::TempDir::new().unwrap();
    let topic_dir = fixtures_dir().join(doc.topic);
    let rel = Path::new(doc.path);
    let (dir, file) = match rel.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(sub) => (topic_dir.join(sub), rel.file_name().unwrap()),
        None => (topic_dir.clone(), rel.as_os_str()),
    };
    copy_dir(&dir, temp.path());
    Some(render_dir_to_tex_before_fixup(
        temp.path(),
        &file.to_string_lossy(),
        doc.format,
        None,
    ))
}

#[test]
fn every_document_renders_as_tex_with_its_markers() {
    for doc in DOCS {
        let Some(tex) = render(doc) else { continue };
        assert!(
            tex.contains("\\begin{document}"),
            "{}/{}: not a .tex document:\n{tex}",
            doc.topic,
            doc.path
        );
        for want in doc.has {
            assert!(
                tex.contains(want),
                "{}/{}: `{want}` missing:\n{tex}",
                doc.topic,
                doc.path
            );
        }
        for bad in doc.lacks {
            assert!(
                !tex.contains(bad),
                "{}/{}: unexpected `{bad}`:\n{tex}",
                doc.topic,
                doc.path
            );
        }
        assert_tex_snapshot(doc.topic, doc.name, &tex);
    }
}

/// The test lists the corpus through the manifests: every `.qmd` of an owned topic is in `DOCS`.
#[test]
fn docs_table_matches_the_manifests() {
    let mut topics: Vec<&str> = DOCS.iter().map(|d| d.topic).collect();
    topics.sort_unstable();
    topics.dedup();
    for topic in topics {
        let listed: Vec<String> = load_manifest(&fixtures_dir().join(topic))
            .unwrap_or_else(|e| panic!("manifest of `{topic}`: {e}"))
            .into_iter()
            .map(|e| e.path)
            .collect();
        for doc in DOCS.iter().filter(|d| d.topic == topic) {
            assert!(listed.iter().any(|p| p == doc.path), "{topic}/{}", doc.path);
        }
        if topic != "pdf-standard" {
            for p in &listed {
                assert!(
                    DOCS.iter().any(|d| d.topic == topic && d.path == p),
                    "{topic}/{p} is in the manifest but not in DOCS"
                );
            }
        }
    }
}

#[test]
fn gates_follow_the_plan() {
    let gates = |topic: &str, path: &str| {
        let doc = DOCS
            .iter()
            .find(|d| d.topic == topic && d.path == path)
            .unwrap();
        manifest_gates(doc)
    };
    assert_eq!(gates("remote-image", "remote-image.qmd"), ["network"]);
    assert!(gates("svg", "with-rsvg/index.qmd").contains(&"rsvg-convert".to_string()));
    assert!(gates("svg", "with-rsvg/index.qmd").contains(&"compile".to_string()));
    assert!(gates("eps", "estopdf.qmd").contains(&"ghostscript".to_string()));
    assert!(gates("bibliography", "biblatex.qmd").contains(&"compile".to_string()));
    assert!(gates("bibliography", "refs-div-natbib.qmd").is_empty());
    assert!(gates("callouts", "callouts-figures.qmd").is_empty());
}

/// The PDF-build gates never close the `.tex` render; the two render gates do when their tool
/// or network is absent. Run in a child process so this process's environment stays untouched.
#[test]
fn render_gates_skip_when_the_tool_or_network_is_absent() {
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args([
            "--exact",
            "tex_goldens::corpus::absent_tool_child",
            "--nocapture",
        ])
        .env("QUARTO_NO_NETWORK", "1")
        .env("PATH", "")
        .env("CORPUS_CHILD", "1")
        .env_remove("QUARTO_REQUIRE_TEX")
        // The scheduled CI run sets QUARTO_REQUIRE_NETWORK=1, which makes the closed network
        // gate a panic instead of a skip (bd-eo2yetnp).
        .env_remove("QUARTO_REQUIRE_NETWORK")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn absent_tool_child() {
    if std::env::var("CORPUS_CHILD").is_err() {
        return;
    }
    let s = |v: &[&str]| v.iter().map(|g| g.to_string()).collect::<Vec<_>>();
    assert_eq!(render_skip_reason(&s(&["compile", "ghostscript"])), None);
    assert!(render_skip_reason(&s(&["network"])).is_some());
    assert!(render_skip_reason(&s(&["compile", "rsvg-convert"])).is_some());
}

/// A render of an SVG fixture leaves the source tree as it found it (the conversion writes
/// `<stem>.pdf` beside the SVG and removes it afterwards).
#[test]
fn svg_render_leaves_the_source_tree_clean() {
    let before = list_files(&fixtures_dir().join("svg"));
    for doc in DOCS.iter().filter(|d| d.topic == "svg") {
        let _ = render(doc);
    }
    assert_eq!(before, list_files(&fixtures_dir().join("svg")));
}

fn list_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            out.extend(list_files(&p));
        } else {
            out.push(p.to_string_lossy().into_owned());
        }
    }
    out.sort();
    out
}
