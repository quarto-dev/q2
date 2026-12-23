//! Extension facts: the properties of a rendered output that a format
//! extension is responsible for, captured once from Quarto 1 and compared with
//! Q2's output in CI.
//!
//! Plan: `claude-notes/plans/2026-12-21-format-extensions-epic/08.2-extension-facts-plumbing.md`.
//! Q1 is never needed in CI and no rendered output is committed (the
//! `committed-render-output` lint flags tracked `.html`). A fixture directory
//! `crates/quarto-core/tests/fixtures/extensions/<name>/` holds a `facts.toml`
//! ([`FixtureFacts`]) naming the document and one facts file per output
//! ([`FactsEntry`]), written by `cargo xtask capture-extension-facts <name>`
//! and read by `check_facts` in `crates/quarto-core/tests/integration/extension_facts.rs`.
//!
//! # The facts format
//!
//! Plain text, one property per line as `<key>: <value>`, sorted and
//! deduplicated, so a facts file diffs cleanly and order never matters. Three
//! extractors, one per output [`Kind`]:
//!
//! - HTML ([`html_facts`]): `title`, `meta` (by `name`/`property`/`charset`),
//!   `class` (every class token in the document) and `resource` (the file name
//!   of each `<link href>`, `<script src>` and `<img src>`).
//! - TeX ([`tex_facts`]): the preamble lines that start with `\documentclass`,
//!   `\usepackage`, `\RequirePackage`, `\bibliographystyle`, `\journal` or
//!   `\geometry`, as `tex: <line>`.
//! - Typst ([`typst_facts_from_text`], [`typst_facts_from_pdf`]): the lines of
//!   the PDF's extracted text, as `line: <text>`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use scraper::{Html, Selector};
use serde::Deserialize;

/// The file in a fixture directory that lists its documents and facts files.
pub const FACTS_MANIFEST: &str = "facts.toml";

/// Which extractor a facts file was produced with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// An HTML output; see [`html_facts`].
    Html,
    /// A `.tex` output; see [`tex_facts`].
    Tex,
    /// A Typst PDF output, as extracted text; see [`typst_facts_from_text`].
    Typst,
}

/// Preamble line prefixes [`tex_facts`] keeps.
const TEX_PREFIXES: &[&str] = &[
    "\\documentclass",
    "\\usepackage",
    "\\RequirePackage",
    "\\bibliographystyle",
    "\\journal",
    "\\geometry",
];

fn finish(lines: BTreeSet<String>) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l);
        out.push('\n');
    }
    out
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The file name of a resource reference: no query, fragment or directories.
/// `None` for an empty reference, a `data:` URI or a bare fragment.
fn resource_name(reference: &str) -> Option<String> {
    let r = reference.trim();
    if r.is_empty() || r.starts_with("data:") || r.starts_with('#') {
        return None;
    }
    let r = r.split(['?', '#']).next().unwrap_or(r);
    let name = r.rsplit('/').next().unwrap_or(r);
    (!name.is_empty()).then(|| name.to_string())
}

/// Facts of an HTML output: title, meta tags, classes, resource names.
pub fn html_facts(html: &str) -> String {
    let doc = Html::parse_document(html);
    let mut lines = BTreeSet::new();
    let sel = |s: &str| Selector::parse(s).expect("valid selector");

    for t in doc.select(&sel("title")) {
        let text = collapse_ws(&t.text().collect::<String>());
        lines.insert(format!("title: {text}"));
    }
    for m in doc.select(&sel("meta")) {
        let v = m.value();
        let content = collapse_ws(v.attr("content").unwrap_or(""));
        if let Some(name) = v.attr("name") {
            lines.insert(format!("meta: name={name} content={content}"));
        } else if let Some(prop) = v.attr("property") {
            lines.insert(format!("meta: property={prop} content={content}"));
        } else if let Some(cs) = v.attr("charset") {
            lines.insert(format!("meta: charset={cs}"));
        }
    }
    for el in doc.select(&sel("*")) {
        for c in el.value().classes() {
            lines.insert(format!("class: {c}"));
        }
    }
    for (selector, attr) in [("link", "href"), ("script", "src"), ("img", "src")] {
        for el in doc.select(&sel(selector)) {
            if let Some(name) = el.value().attr(attr).and_then(resource_name) {
                lines.insert(format!("resource: {name}"));
            }
        }
    }
    finish(lines)
}

/// Facts of a `.tex` output: the selected preamble lines (everything before
/// `\begin{document}`).
pub fn tex_facts(tex: &str) -> String {
    let preamble = tex.split("\\begin{document}").next().unwrap_or(tex);
    let mut lines = BTreeSet::new();
    let mut it = preamble.lines().map(str::trim);
    while let Some(l) = it.next() {
        if !TEX_PREFIXES.iter().any(|p| l.starts_with(p)) {
            continue;
        }
        // An option list can span lines (`\documentclass[` ... `]{cls}`):
        // join continuation lines until the brackets balance.
        let mut joined = l.to_string();
        while joined.matches('[').count() > joined.matches(']').count() {
            match it.next() {
                Some(next) => {
                    joined.push(' ');
                    joined.push_str(next);
                }
                None => break,
            }
        }
        lines.insert(format!("tex: {}", collapse_ws(&joined)));
    }
    finish(lines)
}

/// Facts of a Typst PDF's extracted text: its non-empty lines, whitespace
/// collapsed.
pub fn typst_facts_from_text(text: &str) -> String {
    let lines = text
        .lines()
        .map(collapse_ws)
        .filter(|l| !l.is_empty())
        .map(|l| format!("line: {l}"))
        .collect();
    finish(lines)
}

/// [`typst_facts_from_text`] over the text of the PDF at `path`.
#[cfg(feature = "pdf")]
pub fn typst_facts_from_pdf(path: &Path) -> Result<String, String> {
    let text = pdf_extract::extract_text(path)
        .map_err(|e| format!("{}: cannot extract PDF text: {e}", path.display()))?;
    Ok(typst_facts_from_text(&text))
}

/// Extract the facts of `kind` from an output's text (for [`Kind::Typst`], the
/// PDF's extracted text).
pub fn extract_facts(kind: Kind, text: &str) -> String {
    match kind {
        Kind::Html => html_facts(text),
        Kind::Tex => tex_facts(text),
        Kind::Typst => typst_facts_from_text(text),
    }
}

fn fact_lines(s: &str) -> BTreeSet<&str> {
    s.lines().filter(|l| !l.starts_with('#')).collect()
}

/// Compare Q2's facts with the captured ones. The error names every line that
/// is missing from Q2's output (`-`) or extra in it (`+`).
///
/// Lines starting with `#` are comments (the capture's provenance header) and
/// are ignored on both sides.
pub fn compare_facts(expected: &str, actual: &str) -> Result<(), String> {
    let exp: BTreeSet<&str> = fact_lines(expected);
    let act: BTreeSet<&str> = fact_lines(actual);
    if exp == act {
        return Ok(());
    }
    let mut msg = String::from("facts differ (- Quarto 1 facts only, + Q2 output only):\n");
    for l in exp.difference(&act) {
        msg.push_str(&format!("- {l}\n"));
    }
    for l in act.difference(&exp) {
        msg.push_str(&format!("+ {l}\n"));
    }
    Err(msg)
}

/// One captured output of a fixture: rendered to `to`, reduced with `kind`,
/// stored in `facts`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactsEntry {
    /// The format name passed to `render` (`html`, `latex`, `typst`).
    pub to: String,
    pub kind: Kind,
    /// The facts file, relative to the fixture directory (`elsevier.q1.facts`).
    pub facts: String,
    /// Keep only the fact lines that start with one of these prefixes
    /// (`tex: \documentclass`, `class: csl-`); empty keeps every line. A fixture
    /// uses it to compare extension effects only, leaving out the page chrome
    /// and preamble that differ between Quarto 1 and Q2 for reasons that have
    /// nothing to do with extensions. Applied to both sides: when capturing
    /// and when comparing.
    #[serde(default)]
    pub keep: Vec<String>,
}

/// A fixture directory's `facts.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureFacts {
    /// The document to render, relative to the fixture directory.
    pub document: String,
    /// Where the extension files came from (the pinned commit), for the log.
    #[serde(default)]
    pub extension: String,
    #[serde(rename = "output")]
    pub outputs: Vec<FactsEntry>,
}

/// The command that recaptures a fixture's facts, named in every missing-file
/// message.
pub fn recapture_command(fixture: &str) -> String {
    format!("cargo xtask capture-extension-facts {fixture}")
}

impl FixtureFacts {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// Load `<fixture_dir>/facts.toml`.
    pub fn load(fixture_dir: &Path) -> Result<Self, String> {
        let path = fixture_dir.join(FACTS_MANIFEST);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

impl FactsEntry {
    /// `facts` reduced to the lines [`FactsEntry::keep`] selects.
    pub fn select(&self, facts: &str) -> String {
        if self.keep.is_empty() {
            return facts.to_string();
        }
        let mut out = String::new();
        for l in facts.lines() {
            if self.keep.iter().any(|p| l.starts_with(p.as_str())) {
                out.push_str(l);
                out.push('\n');
            }
        }
        out
    }

    pub fn path(&self, fixture_dir: &Path) -> PathBuf {
        fixture_dir.join(&self.facts)
    }

    /// Read the captured facts. A missing file fails with a message that
    /// names the recapture command.
    pub fn read(&self, fixture_dir: &Path) -> Result<String, String> {
        let path = self.path(fixture_dir);
        let name = fixture_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("<name>");
        std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "{}: {e}; capture it with `{}` (needs Quarto 1 on PATH)",
                path.display(),
                recapture_command(name)
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: &str = r#"<!DOCTYPE html><html><head>
<meta charset="utf-8"><meta name="author" content="Ada  Lovelace">
<meta property="og:title" content="T">
<title>My   Title</title>
<link href="site_libs/bootstrap/bootstrap.min.css?v=1" rel="stylesheet">
<script src="https://cdn.example/x/mathjax.js#frag"></script>
<script src="data:text/javascript;base64,AAAA"></script>
</head><body class="a b"><div class="b c"><img src="img/fig.png"></div></body></html>"#;

    #[test]
    fn html_facts_extract_title_meta_classes_resources() {
        assert_eq!(
            html_facts(HTML),
            "class: a\nclass: b\nclass: c\nmeta: charset=utf-8\n\
meta: name=author content=Ada Lovelace\nmeta: property=og:title content=T\n\
resource: bootstrap.min.css\nresource: fig.png\nresource: mathjax.js\ntitle: My Title\n"
        );
    }

    #[test]
    fn tex_facts_keep_selected_preamble_lines_only() {
        let tex = "\\documentclass[3p]{elsarticle}\n\\usepackage{amsmath}\n\
\\newcommand{\\x}{y}\n  \\journal{Nuclear Physics B}\n\\begin{document}\n\
\\usepackage{late}\n\\end{document}\n";
        assert_eq!(
            tex_facts(tex),
            "tex: \\documentclass[3p]{elsarticle}\ntex: \\journal{Nuclear Physics B}\n\
tex: \\usepackage{amsmath}\n"
        );
    }

    #[test]
    fn tex_facts_join_a_multiline_option_list() {
        let tex = "\\documentclass[\n  a4paper,\n  11pt\n]{article}\n\\begin{document}\n";
        assert_eq!(
            tex_facts(tex),
            "tex: \\documentclass[ a4paper, 11pt ]{article}\n"
        );
    }

    #[test]
    fn typst_facts_are_whitespace_collapsed_lines() {
        assert_eq!(
            typst_facts_from_text("Title  here\n\n  Abstract \nTitle here\n"),
            "line: Abstract\nline: Title here\n"
        );
    }

    #[test]
    fn comparison_passes_on_exact_match() {
        let f = html_facts(HTML);
        assert_eq!(compare_facts(&f, &f), Ok(()));
    }

    #[test]
    fn comparison_names_the_altered_line() {
        let expected = "class: a\ntitle: Old\n";
        let err = compare_facts(expected, "class: a\ntitle: New\n").unwrap_err();
        assert!(err.contains("- title: Old"), "{err}");
        assert!(err.contains("+ title: New"), "{err}");
        assert!(!err.contains("class: a"), "{err}");
    }

    #[test]
    fn comparison_ignores_comment_lines() {
        assert_eq!(
            compare_facts("# captured from Quarto 1\nclass: a\n", "class: a\n"),
            Ok(())
        );
    }

    #[test]
    fn manifest_parses_and_rejects_unknown_keys() {
        let f = FixtureFacts::parse(
            "document = \"a.qmd\"\n[[output]]\nto = \"html\"\nkind = \"html\"\nfacts = \"a.q1.facts\"\n",
        )
        .unwrap();
        assert_eq!(f.outputs[0].kind, Kind::Html);
        assert!(
            FixtureFacts::parse(
                "document='a'\nbogus=1\n[[output]]\nto='x'\nkind='tex'\nfacts='f'\n"
            )
            .is_err()
        );
    }

    #[test]
    fn keep_selects_lines_by_prefix_and_empty_keeps_all() {
        let all = FixtureFacts::parse(
            "document = \"a.qmd\"\n[[output]]\nto = \"html\"\nkind = \"html\"\nfacts = \"f\"\n",
        )
        .unwrap();
        let facts = "class: csl-entry\nclass: nav-link\nmeta: charset=utf-8\n";
        assert_eq!(all.outputs[0].select(facts), facts);
        let some = FixtureFacts::parse(
            "document = \"a.qmd\"\n[[output]]\nto = \"html\"\nkind = \"html\"\nfacts = \"f\"\nkeep = [\"class: csl-\", \"meta: \"]\n",
        )
        .unwrap();
        assert_eq!(
            some.outputs[0].select(facts),
            "class: csl-entry\nmeta: charset=utf-8\n"
        );
    }

    #[test]
    fn missing_facts_file_names_the_recapture_command() {
        let dir = std::env::temp_dir()
            .join("ext-facts-missing")
            .join("elsevier");
        std::fs::create_dir_all(&dir).unwrap();
        let entry = FactsEntry {
            to: "html".into(),
            kind: Kind::Html,
            facts: "elsevier.q1.facts".into(),
            keep: Vec::new(),
        };
        let err = entry.read(&dir).unwrap_err();
        assert!(
            err.contains("cargo xtask capture-extension-facts elsevier"),
            "{err}"
        );
    }

    #[test]
    fn loader_reads_manifest_and_facts_file() {
        let dir = std::env::temp_dir().join("ext-facts-load").join("fx");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(FACTS_MANIFEST),
            "document = \"fx.qmd\"\n[[output]]\nto = \"latex\"\nkind = \"tex\"\nfacts = \"fx.q1.facts\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("fx.q1.facts"), "tex: x\n").unwrap();
        let m = FixtureFacts::load(&dir).unwrap();
        assert_eq!(m.document, "fx.qmd");
        assert_eq!(m.outputs[0].read(&dir).unwrap(), "tex: x\n");
    }
}
