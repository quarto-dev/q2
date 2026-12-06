//! Plan 4.1's tests: the slot order for table of flag combinations (from `pdfLatexPostProcessor`,
//! `format-pdf.ts:387-474`) and the `processLines` contract (`format-pdf.ts:487-522`).

use super::*;
use Slot::*;
use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
use quarto_source_map::SourceInfo;

fn file_si() -> SourceInfo {
    SourceInfo::original(quarto_source_map::FileId(0), 0, 1)
}

fn meta(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
    ConfigValue::new_map(
        entries
            .into_iter()
            .map(|(k, value)| ConfigMapEntry {
                key: k.to_string(),
                key_source: SourceInfo::for_test(),
                value,
            })
            .collect(),
        SourceInfo::for_test(),
    )
}

fn s(v: &str) -> ConfigValue {
    ConfigValue::new_string(v, file_si())
}

fn pass1(flags: &FixupFlags) -> Vec<Slot> {
    slots(&pass1_processors(flags, &Rc::default()))
}

/// The four always-registered slots that open pass 1.
const HEAD: [Slot; 4] = [Sidecaption, CalloutFloatHold, TableColumnMargin, Guids];

#[test]
fn pass_1_order_follows_the_registration_conditions() {
    let base = FixupFlags::default();
    let with = |f: &dyn Fn(&mut FixupFlags)| {
        let mut flags = base.clone();
        f(&mut flags);
        flags
    };
    #[rustfmt::skip]
    let table: Vec<(&str, FixupFlags, Vec<Slot>)> = vec![
        ("nothing set", base.clone(),
         [&HEAD[..], &[CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        ("biblatex", with(&|f| f.cite_method = CiteMethod::Biblatex),
         [&HEAD[..], &[BiblatexRefsDiv, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        ("natbib", with(&|f| f.cite_method = CiteMethod::Natbib),
         [&HEAD[..], &[NatbibRefsDiv, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        ("biblatex, margin cites",
         with(&|f| { f.cite_method = CiteMethod::Biblatex; f.margin_citations = true }),
         [&HEAD[..], &[BiblatexRefsDiv, SuppressBiblatexBibliography, BiblatexCite, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        ("natbib, margin cites",
         with(&|f| { f.cite_method = CiteMethod::Natbib; f.margin_citations = true }),
         [&HEAD[..], &[NatbibRefsDiv, SuppressNatbibBibliography, NatbibCite, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        ("citeproc, margin cites", with(&|f| f.margin_citations = true),
         [&HEAD[..], &[IndexAndSuppressCiteprocBibliography, CleanReferencesChapter, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        ("bottom table captions", with(&|f| f.table_caption = CapLoc::Bottom),
         [&HEAD[..], &[LongtableBottomCaption, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        // The sidenote conversion precedes the caption-footnote lifter.
        ("margin references", with(&|f| f.margin_references = true),
         [&HEAD[..], &[SideNote, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
        ("code annotations off", with(&|f| f.code_annotations = false),
         [&HEAD[..], &[CaptionFootnote, TableSidenote]].concat()),
        ("everything",
         with(&|f| {
             f.cite_method = CiteMethod::Natbib;
             f.margin_citations = true;
             f.table_caption = CapLoc::Bottom;
             f.margin_references = true;
         }),
         [&HEAD[..], &[NatbibRefsDiv, SuppressNatbibBibliography, NatbibCite, LongtableBottomCaption, SideNote, CaptionFootnote, CodeAnnotation, CodeListAnnotation, TableSidenote]].concat()),
    ];
    for (name, flags, want) in table {
        assert_eq!(pass1(&flags), want, "{name}");
    }
}

#[test]
fn pass_2_has_the_longtable_sidenote_slot_and_the_citeproc_slot_only_with_entries() {
    let flags = FixupFlags::default();
    let cites: RenderedCites = Rc::default();
    assert_eq!(
        slots(&pass2_processors(&flags, &cites)),
        vec![LongtableSidenote]
    );
    cites
        .borrow_mut()
        .insert("key".into(), vec!["entry".into()]);
    assert_eq!(
        slots(&pass2_processors(&flags, &cites)),
        vec![LongtableSidenote, PlaceCiteprocBibliography]
    );
}

#[test]
fn flags_are_read_from_merged_metadata() {
    let m = meta(vec![
        ("cite-method", s("natbib")),
        ("citation-location", s("margin")),
        ("reference-location", s("margin")),
        ("tbl-cap-location", s("bottom")),
        ("code-annotations", s("none")),
        (
            "bibliography",
            ConfigValue::new_array(vec![s("a.bib"), s("b.bib")], file_si()),
        ),
    ]);
    assert_eq!(
        FixupFlags::from_meta(&m),
        FixupFlags {
            cite_method: CiteMethod::Natbib,
            bibliography: vec!["a.bib".into(), "b.bib".into()],
            margin_citations: true,
            table_caption: CapLoc::Bottom,
            margin_references: true,
            code_annotations: false,
        }
    );
    assert_eq!(FixupFlags::from_meta(&meta(vec![])), FixupFlags::default());
    // `false` and a scalar `bibliography` and an unknown cite method.
    let m = meta(vec![
        ("code-annotations", ConfigValue::new_bool(false, file_si())),
        ("bibliography", s("one.bib")),
        ("cite-method", s("citeproc")),
        ("reference-location", s("section")),
    ]);
    let flags = FixupFlags::from_meta(&m);
    assert!(!flags.code_annotations);
    assert_eq!(flags.bibliography, vec!["one.bib".to_string()]);
    assert_eq!(flags.cite_method, CiteMethod::Citeproc);
    assert!(!flags.margin_references);
    // `code-annotations: hover` keeps annotations on.
    let m = meta(vec![("code-annotations", s("hover"))]);
    assert!(FixupFlags::from_meta(&m).code_annotations);
}

// ---- the line-processor contract ------------------------------------------------------

/// A scripted processor that records what it saw.
struct Probe {
    seen: Rc<RefCell<Vec<String>>>,
    act: fn(&str) -> Result<Option<String>, FixupError>,
}

impl LineProcessor for Probe {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        self.seen.borrow_mut().push(line.to_string());
        (self.act)(line)
    }
}

fn probe(
    act: fn(&str) -> Result<Option<String>, FixupError>,
) -> (Registered, Rc<RefCell<Vec<String>>>) {
    let seen: Rc<RefCell<Vec<String>>> = Rc::default();
    (
        Registered {
            slot: Slot::Guids,
            processor: Box::new(Probe {
                seen: seen.clone(),
                act,
            }),
        },
        seen,
    )
}

#[test]
fn a_processor_sees_one_line_without_its_terminator() {
    let (p, seen) = probe(|l| Ok(Some(l.to_string())));
    let (out, r) = process_lines("a\r\nb\nc\n", &mut [p]);
    assert!(r.is_ok());
    assert_eq!(*seen.borrow(), vec!["a", "b", "c"]);
    assert_eq!(out, "a\nb\nc\n");
}

#[test]
fn an_eaten_line_is_not_seen_by_later_processors() {
    let (eat, _) = probe(|l| Ok((l != "gone").then(|| l.to_string())));
    let (after, seen) = probe(|l| Ok(Some(l.to_string())));
    let (out, _) = process_lines("keep\ngone\nalso\n", &mut [eat, after]);
    assert_eq!(*seen.borrow(), vec!["keep", "also"]);
    assert_eq!(out, "keep\nalso\n");
}

#[test]
fn a_replacement_is_not_split() {
    let (first, _) = probe(|l| {
        Ok(Some(if l == "x" {
            "one\ntwo".into()
        } else {
            l.into()
        }))
    });
    let (second, seen) = probe(|l| Ok(Some(l.to_string())));
    let (out, _) = process_lines("x\ny\n", &mut [first, second]);
    assert_eq!(
        *seen.borrow(),
        vec!["one\ntwo", "y"],
        "one multi-line 'line'"
    );
    assert_eq!(out, "one\ntwo\ny\n");
}

#[test]
fn every_output_line_ends_with_a_newline() {
    let (out, _) = process_lines("no final newline", &mut []);
    assert_eq!(out, "no final newline\n");
    let (out, _) = process_lines("", &mut []);
    assert_eq!(out, "");
}

#[test]
fn a_failure_keeps_the_lines_processed_so_far() {
    let (p, _) = probe(|l| {
        if l == "boom" {
            Err(FixupError("bad line".into()))
        } else {
            Ok(Some(l.to_uppercase()))
        }
    });
    let (out, r) = process_lines("a\nb\nboom\nnever\n", &mut [p]);
    assert_eq!(out, "A\nB\n");
    assert_eq!(r, Err(FixupError("bad line".into())));
}

#[test]
fn processor_state_is_per_pass() {
    // Each pass builds its own processors, so state never crosses from pass 1 to pass 2: the
    // two lists hold different slots, and every call builds fresh ones.
    let flags = FixupFlags::default();
    let cites: RenderedCites = Rc::default();
    cites.borrow_mut().insert("k".into(), vec!["v".into()]);
    let one = slots(&pass1_processors(&flags, &cites));
    let two = slots(&pass2_processors(&flags, &cites));
    assert!(one.iter().all(|s| !two.contains(s)), "{one:?} vs {two:?}");
    let mut fresh = pass1_processors(&flags, &cites);
    let (_, r) = process_lines("x\n", &mut fresh);
    assert!(r.is_ok());
    assert_eq!(slots(&pass1_processors(&flags, &cites)), one);
}

// ---- the stage's all-empty behavior -----------------------------------------------------

#[test]
fn all_slots_empty_leaves_an_lf_file_that_ends_in_a_newline_unchanged() {
    let text = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";
    for flags in [
        FixupFlags::default(),
        FixupFlags {
            cite_method: CiteMethod::Biblatex,
            margin_citations: true,
            table_caption: CapLoc::Bottom,
            margin_references: true,
            ..FixupFlags::default()
        },
    ] {
        let (out, r) = fixup_tex(text, &flags);
        assert!(r.is_ok());
        assert_eq!(out, text);
    }
}

/// The unclosed-brace case Quarto 1 gets wrong: its `processSideNotes` never advances for a
/// `\sidenote{\footnotesize ` with no closing brace and spins forever. The sidenote processors
/// arrive in plan 4.4; this pins the contract that the pass terminates and leaves the text
/// unchanged.
#[test]
fn an_unclosed_sidenote_brace_terminates_and_leaves_the_text_unchanged() {
    let text = "\\begin{table}\n\\sidenote{\\footnotesize never closed\n\\end{table}\n";
    let flags = FixupFlags {
        margin_references: true,
        ..FixupFlags::default()
    };
    let (out, r) = fixup_tex(text, &flags);
    assert!(r.is_ok());
    assert_eq!(out, text);
}
