/*
 * quarto-test/src/assertions/latex_pdf_tests.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 7.5: the PDF assertions against PDFs that a real LaTeX engine wrote.
 */

//! Characterization tests of the three PDF assertions on LaTeX output.
//!
//! Until the TeX epic the assertions saw only Typst PDFs. Quarto 1's
//! `ensurePdfRegexMatches` reads text through `pdftotext`; q2's reads it in
//! process with `pdf_extract`, so the two can differ. These tests compile one
//! small document with a real engine and pin what q2 returns for each case
//! Quarto 1's three documents with `ensurePdfRegexMatches` (the
//! `margin-citations` tier) and the `pdf-standard` tier depend on.
//!
//! Every test is gated by [`tex_gate`]: a machine without a TeX engine skips
//! with a notice, and `QUARTO_REQUIRE_TEX=1` makes the skip a failure.
//!
//! ## What the tests found (recorded for plan 7.5)
//!
//! - **Ligatures.** With Latin Modern (Pandoc's template) they extract as
//!   letters. pdfTeX with `T1` and no `lmodern` has no `ToUnicode` map, so
//!   `pdf_extract` returns accents for `ff`, `fi`, `fl` and `ffi` where
//!   `pdftotext` returns letters; see
//!   [`ligatures_without_a_tounicode_map_come_out_as_accents`]. Not normalized:
//!   the accents are ambiguous. LuaTeX and XeTeX write a map and extract cleanly.
//! - **Untagged PDF.** `ensurePdfTextPositions` reports "no MCID" for text in
//!   an untagged PDF unless the selector says `role: Decoration` (or `Page`),
//!   exactly as Quarto 1 does.
//! - **Tagged PDF** (`pdf-standard: ua-2`, so `\DocumentMetadata` with
//!   `tagging=on`): positions resolve through the structure tree. The role
//!   names are LaTeX's, not Typst's: a heading is reported as role `P` under
//!   `lualatex` with KOMA-Script's `scrartcl`, not `H1`.
//! - **Info dictionary.** `Title`, `Author`, `Subject` and `Keywords` come from
//!   `hyperref`; `Producer` names the engine, never Quarto.

use std::path::{Path, PathBuf};
use std::process::Command;

use pdf_extract::{Document, Object};

use super::{Assertion, EnsurePdfMetadata, EnsurePdfRegexMatches, EnsurePdfTextPositions};
use super::{PdfMetadataExpectation, VerifyContext};
use crate::tex_gate::{TexGate, Tool, tex_gate};

/// Compile `source` with `engine` (`pdflatex` or `lualatex`) twice, so cross
/// references and the table of contents resolve. Returns the PDF path.
fn compile(engine: &str, dir: &Path, source: &str, engine_dir: Option<&Path>) -> PathBuf {
    std::fs::write(dir.join("doc.tex"), source).unwrap();
    let mut dirs: Vec<PathBuf> = engine_dir.map(Path::to_path_buf).into_iter().collect();
    dirs.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path = std::env::join_paths(dirs).unwrap();
    for _ in 0..2 {
        let out = Command::new(engine)
            .current_dir(dir)
            .env("PATH", &path)
            .args(["-interaction=nonstopmode", "-halt-on-error", "doc.tex"])
            .output()
            .unwrap_or_else(|e| panic!("could not run {engine}: {e}"));
        // The console output cuts off at "see the transcript file", and the
        // `mktexpk` diagnostics for a missing bitmap font are in `doc.log`
        // (the Windows `Font ecrm1000 at 600 not found` failure in run 47201891987),
        // so a failure carries stderr and the tail of the log too.
        assert!(
            out.status.success(),
            "{engine} failed:\n{}\n--- stderr ---\n{}\n--- end of doc.log ---\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
            log_tail(&dir.join("doc.log"), 60)
        );
    }
    dir.join("doc.pdf")
}

/// The last `n` lines of a TeX transcript, or a note when it cannot be read.
fn log_tail(log: &Path, n: usize) -> String {
    match std::fs::read(log) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().collect();
            lines[lines.len().saturating_sub(n)..].join("\n")
        }
        Err(e) => format!("(no transcript at {}: {e})", log.display()),
    }
}

fn context_for(pdf: &Path) -> VerifyContext {
    VerifyContext {
        output_path: pdf.to_path_buf(),
        input_path: pdf.with_extension("tex"),
        format: "pdf".to_string(),
        render_error: None,
        messages: Vec::new(),
    }
}

fn positions(yaml: &str) -> EnsurePdfTextPositions {
    let value: serde_yaml::Value = serde_yaml::from_str(yaml).unwrap();
    EnsurePdfTextPositions::new(&value).unwrap()
}

fn info_field(pdf: &Path, key: &[u8]) -> Option<String> {
    let doc = Document::load(pdf).unwrap();
    let info = match doc.trailer.get(b"Info").ok()? {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok()?.clone(),
        Object::Dictionary(d) => d.clone(),
        _ => return None,
    };
    match info.get(key).ok()? {
        Object::String(bytes, _) => {
            if bytes.starts_with(&[0xfe, 0xff]) {
                let units: Vec<u16> = bytes[2..]
                    .chunks_exact(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                Some(String::from_utf16_lossy(&units))
            } else {
                Some(bytes.iter().map(|&b| b as char).collect())
            }
        }
        _ => None,
    }
}

const LAYOUT_DOC: &str = r"\documentclass{article}
\usepackage[T1]{fontenc}
\usepackage{hyperref}
\begin{document}
\tableofcontents
\section{First heading}\label{sec:first}
The office offers fi, fl and ffi ligatures. See Section~\ref{sec:first}.\footnote{FOOTNOTE-MARKER text.}

\begin{figure}[h]
\centering
\rule{1cm}{1cm}
\caption{CAPTION-MARKER text}
\end{figure}

\hyphenpenalty=0 \tolerance=10000
\begin{minipage}{3cm}
Incomprehensibilities Internationalization
\end{minipage}
\end{document}
";

#[test]
fn extraction_of_layout_text() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let pdf = compile("pdflatex", tmp.path(), LAYOUT_DOC, engine_dir.as_deref());
    let text = pdf_extract::extract_text(&pdf).unwrap();
    // Printed so that a failure shows what the extractor returned.
    eprintln!("--- extracted ---\n{text}\n--- end ---");

    // The table of contents keeps the heading and its page number.
    assert!(text.contains("1 First heading 1"), "{text:?}");
    // Numbered heading, resolved cross reference, footnote text, caption.
    assert!(text.contains("1 First heading\n"), "{text:?}");
    assert!(text.contains("See Section 1."), "{text:?}");
    assert!(text.contains("FOOTNOTE-MARKER text."), "{text:?}");
    assert!(text.contains("Figure 1: CAPTION-MARKER text"), "{text:?}");
    // A hyphenated line break stays split: the extractor keeps the hyphen and
    // the newline (`pdftotext` does too), so a regex cannot match the word whole.
    assert!(text.contains("Internationaliza-\ntion"), "{text:?}");
}

/// What Pandoc's template loads (`T1` and Latin Modern) extracts cleanly:
/// the ligature glyphs carry their letters, as in `pdftotext`.
#[test]
fn ligatures_extract_with_latin_modern() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let source = "\\documentclass{article}\\usepackage[T1]{fontenc}\\usepackage{lmodern}\n\\begin{document}\n\
        The office offers fine floors.\n\\end{document}\n";
    let pdf = compile("pdflatex", tmp.path(), source, engine_dir.as_deref());
    let assertion = EnsurePdfRegexMatches::new(
        vec!["office offers fine floors".to_string()],
        vec!["NO-SUCH-TEXT".to_string()],
    )
    .unwrap();
    assertion.verify(&context_for(&pdf)).unwrap();
}

/// The one place q2's extractor differs from `pdftotext`: `T1` without
/// `lmodern` (a document that overrides the template's font setup) has no
/// `ToUnicode` map for the `ff`, `fi`, `fl` and `ffi` glyphs, so `pdf_extract`
/// returns accent characters where `pdftotext` reads the glyph names and
/// returns letters. The accents are ambiguous, so `normalize_pdf_text` does not
/// rewrite them; a document whose regex needs such a word loads Latin Modern
/// or avoids the ligature (`glyphtounicode` does not help this font).
#[test]
fn ligatures_without_a_tounicode_map_come_out_as_accents() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let plain = "\\documentclass{article}\\usepackage[T1]{fontenc}\n\\begin{document}\n\
        The office offers fine floors.\n\\end{document}\n";
    let pdf = compile("pdflatex", tmp.path(), plain, engine_dir.as_deref());
    let text = pdf_extract::extract_text(&pdf).unwrap();
    assert!(!text.contains("office"), "{text:?}");
    assert!(text.contains("o\u{2da}ce o\u{2d9}ers"), "{text:?}");
}

#[test]
fn regex_assertion_matches_footnote_and_reference_text() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let pdf = compile("pdflatex", tmp.path(), LAYOUT_DOC, engine_dir.as_deref());
    let assertion = EnsurePdfRegexMatches::new(
        vec!["FOOTNOTE-MARKER".to_string(), "Section 1".to_string()],
        vec!["NO-SUCH-TEXT".to_string()],
    )
    .unwrap();
    assertion.verify(&context_for(&pdf)).unwrap();
}

#[test]
fn positions_need_decoration_on_an_untagged_pdf() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let source = "\\documentclass{article}\\begin{document}\n\
        POS-ALPHA-UNIQUE\n\n\\bigskip\\bigskip\n\nPOS-BETA-UNIQUE\n\\end{document}\n";
    let pdf = compile("pdflatex", tmp.path(), source, engine_dir.as_deref());

    let plain = positions(
        "- - subject: POS-ALPHA-UNIQUE\n    relation: above\n    object: POS-BETA-UNIQUE\n",
    );
    let err = plain.verify(&context_for(&pdf)).unwrap_err().to_string();
    assert!(
        err.contains("no MCID"),
        "expected the no-MCID error, got: {err}"
    );

    let decorated = positions(
        "- - subject: {text: POS-ALPHA-UNIQUE, role: Decoration}\n    relation: above\n    object: {text: POS-BETA-UNIQUE, role: Decoration}\n",
    );
    decorated.verify(&context_for(&pdf)).unwrap();
}

#[test]
fn positions_resolve_through_the_structure_tree_of_a_tagged_pdf() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let source = "\\DocumentMetadata{lang=en, pdfstandard=ua-2, tagging=on}\n\
        \\documentclass{article}\n\\usepackage{hyperref}\n\\title{Tagged}\n\\begin{document}\n\
        \\section{TAG-HEADING-UNIQUE}\nTAG-BODY-UNIQUE paragraph.\n\\end{document}\n";
    let pdf = compile("lualatex", tmp.path(), source, engine_dir.as_deref());

    // Position without a role: tagged text has an MCID, so it resolves.
    let spatial = positions(
        "- - subject: TAG-HEADING-UNIQUE\n    relation: above\n    object: TAG-BODY-UNIQUE\n",
    );
    spatial.verify(&context_for(&pdf)).unwrap();

    // A heading's structure role in LaTeX's tag tree is `H1` for `article`.
    // (KOMA-Script's `scrartcl`, which Pandoc's template uses, reports `P`;
    // plan 7.5's smoke documents run that case through the real binary.)
    let role = positions(
        "- - subject: {text: TAG-HEADING-UNIQUE, role: H1}\n    relation: above\n    object: TAG-BODY-UNIQUE\n",
    );
    role.verify(&context_for(&pdf)).unwrap();
}

#[test]
fn info_dictionary_of_a_latex_pdf() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let source = "\\documentclass{article}\n\
        \\usepackage[pdftitle={Meta title},pdfauthor={Ada Lovelace},pdfsubject={Meta subject},\
        pdfkeywords={alpha, beta},pdfcreator={Creator X}]{hyperref}\n\
        \\begin{document}Body.\\end{document}\n";
    let pdf = compile("pdflatex", tmp.path(), source, engine_dir.as_deref());

    assert_eq!(info_field(&pdf, b"Title").as_deref(), Some("Meta title"));
    assert_eq!(info_field(&pdf, b"Author").as_deref(), Some("Ada Lovelace"));
    assert_eq!(
        info_field(&pdf, b"Subject").as_deref(),
        Some("Meta subject")
    );
    assert_eq!(
        info_field(&pdf, b"Keywords").as_deref(),
        Some("alpha, beta")
    );
    let producer = info_field(&pdf, b"Producer").unwrap_or_default();
    assert!(
        producer.contains("TeX"),
        "LaTeX's Producer names the engine, got {producer:?}"
    );
    assert!(!producer.contains("Quarto"), "{producer:?}");

    // The assertion the smoke documents use reads these four fields.
    let assertion = EnsurePdfMetadata::new(PdfMetadataExpectation {
        title: Some("Meta title".to_string()),
        author: Some("Ada Lovelace".to_string()),
        keywords: vec!["alpha".to_string(), "beta".to_string()],
        creator: Some("Creator X".to_string()),
    });
    assertion.verify(&context_for(&pdf)).unwrap();
}
