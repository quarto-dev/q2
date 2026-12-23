//! Plan 5.2 of the format extensions epic: `quarto.doc.cite_method()`,
//! `citeMethod()` and `pdf_engine()` reach user and extension Lua filters
//! with Quarto 1's values (`filters.ts` `citeMethod()`, lines 813-850 at
//! Quarto 1 99.9.9).

use std::path::Path;
use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

const PROBE: &str = r#"
function Pandoc(doc)
  local cm = quarto.doc.cite_method()
  local alias = quarto.doc.citeMethod()
  doc.blocks:insert(pandoc.Para{pandoc.Str(
    "CM=" .. tostring(cm) .. ";ALIAS=" .. tostring(alias) ..
    ";ENGINE=" .. tostring(quarto.doc.pdf_engine()) .. ";")})
  return doc
end
"#;

const REFS: &str = r#"[{"id":"knuth1984","type":"book","title":"The TeXbook","author":[{"family":"Knuth","given":"Donald"}],"issued":{"date-parts":[[1984]]}}]"#;

const BIB: &str = "@book{knuth1984, title={The TeXbook}, author={Knuth, Donald}, year={1984}}\n";

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

/// Renders `front` (YAML front matter body) as `format` with the probe
/// filter and returns the output text.
fn probe(front: &str, format: &str) -> String {
    let temp = TempDir::new().unwrap();
    let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
    write(&dir.join("probe.lua"), PROBE);
    write(&dir.join("refs.json"), REFS);
    write(&dir.join("refs.bib"), BIB);
    let input = dir.join("doc.qmd");
    write(
        &input,
        &format!("---\ntitle: T\nfilters:\n  - probe.lua\n{front}---\n\nBody.\n"),
    );
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let result = render_document_to_file(
        &input,
        format,
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("render failed: {e:?}"));
    // A Typst render compiles to PDF; `keep-typ: true` leaves the source beside it.
    let readable = if format == "typst" {
        result.output_path.with_extension("typ")
    } else {
        result.output_path.clone()
    };
    std::fs::read_to_string(&readable)
        .unwrap_or_else(|e| panic!("reading {}: {e}", readable.display()))
}

fn cm(front: &str) -> String {
    let out = probe(front, "html");
    let start = out
        .find("CM=")
        .unwrap_or_else(|| panic!("no probe in {out}"));
    let end = out[start..].find(";ALIAS").unwrap() + start;
    out[start + 3..end].to_string()
}

#[test]
fn no_bibliography_gives_nil() {
    assert_eq!(cm(""), "nil");
}

#[test]
fn a_bibliography_alone_gives_citeproc() {
    assert_eq!(cm("bibliography: refs.json\n"), "citeproc");
}

#[test]
fn citeproc_true_alone_gives_citeproc() {
    assert_eq!(cm("citeproc: true\n"), "citeproc");
}

#[test]
fn a_bibliography_with_natbib_gives_natbib() {
    assert_eq!(
        cm("bibliography: refs.json\ncite-method: natbib\n"),
        "natbib"
    );
}

#[test]
fn natbib_without_a_bibliography_gives_nil() {
    assert_eq!(cm("cite-method: natbib\n"), "nil");
}

#[test]
fn a_bibliography_with_citeproc_false_gives_nil() {
    assert_eq!(cm("bibliography: refs.json\nciteproc: false\n"), "nil");
}

#[test]
fn the_alias_matches_and_the_html_engine_is_pdflatex() {
    let out = probe("bibliography: refs.json\n", "html");
    assert!(
        out.contains("CM=citeproc;ALIAS=citeproc;ENGINE=pdflatex;"),
        "{out}"
    );
}

#[test]
fn typst_defaults_citeproc_off_and_reports_pdflatex() {
    let out = probe("bibliography: refs.bib\nkeep-typ: true\n", "typst");
    assert!(out.contains("CM=nil;ALIAS=nil;ENGINE=pdflatex;"), "{out}");
}

/// Plan 5.3: the Typst blob keeps its value. Only `citeproc: true` gives `citeproc` for
/// Typst, because Quarto 1's Typst writer defaults `citeproc: false`
/// (`format-typst.ts` line 67).
#[test]
fn typst_citeproc_true_gives_citeproc() {
    let out = probe(
        "bibliography: refs.bib\nciteproc: true\nkeep-typ: true\n",
        "typst",
    );
    assert!(
        out.contains("CM=citeproc;ALIAS=citeproc;ENGINE=pdflatex;"),
        "{out}"
    );
}

/// Plan 5.3: `citeproc: true` together with an explicit `cite-method` is an error for every
/// format, as in Quarto 1 (`bibEngine`, `config/pdf.ts` lines 20-31, has no format gating).
#[test]
fn citeproc_true_with_an_engine_is_an_error_for_every_format() {
    for format in ["html", "typst"] {
        let temp = TempDir::new().unwrap();
        let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        write(&dir.join("refs.bib"), BIB);
        let input = dir.join("doc.qmd");
        write(
            &input,
            "---\ntitle: T\nbibliography: refs.bib\nciteproc: true\ncite-method: natbib\n---\n\nBody.\n",
        );
        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let result = render_document_to_file(
            &input,
            format,
            &RenderToFileOptions::default(),
            None,
            runtime,
            None,
            None,
            None,
        );
        let err = result.expect_err(&format!("{format} should fail on the conflict"));
        let text = format!("{err:?}");
        assert!(
            text.contains("Conflicting citation settings"),
            "{format}: {text}"
        );
    }
}
