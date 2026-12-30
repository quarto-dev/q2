//! `after-collapse-delimiter` (#1808). The expected citations are pandoc's.

use quarto_citeproc::{Citation, CitationItem, Processor, Reference};
use quarto_csl::parse_csl;

const CHICAGO: &str = include_str!("../../../pampa/resources/csl/chicago-author-date.csl");

/// A style whose layout delimiter is ` | `, with `options` on `<citation>`.
fn style(options: &str, cite: &str) -> String {
    format!(
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0">
          <info><id>x</id><title>x</title><updated>2026-01-01T00:00:00+00:00</updated></info>
          <citation {options}>
            <layout prefix="(" suffix=")" delimiter=" | ">
              <group delimiter=", ">{cite}<text variable="locator"/></group>
            </layout>
          </citation>
        </style>"#
    )
}

fn author_date(options: &str) -> String {
    style(
        &format!(r#"disambiguate-add-year-suffix="true" {options}"#),
        r#"<group delimiter=" ">
             <names variable="author"><name form="short"/></names>
             <date variable="issued"><date-part name="year"/></date>
           </group>"#,
    )
}

fn reference(id: &str, family: &str, year: i32) -> Reference {
    serde_json::from_value(serde_json::json!({
        "id": id, "type": "book", "title": id,
        "author": [{"family": family, "given": "Jane"}],
        "issued": {"date-parts": [[year]]}
    }))
    .unwrap()
}

fn item(id: &str) -> CitationItem {
    CitationItem {
        id: id.to_string(),
        ..Default::default()
    }
}

fn at(id: &str, locator: &str) -> CitationItem {
    CitationItem {
        locator: Some(locator.to_string()),
        ..item(id)
    }
}

/// `a` and `b` are by Smith in 2026, `c` by Smith in 2020; `j` and `k` are by
/// others. Citation numbers follow that order. Only the cited works are loaded,
/// as in a document, because uncited ones take part in disambiguation.
fn cite(csl: &str, items: Vec<CitationItem>) -> String {
    let mut p = Processor::new(parse_csl(csl).unwrap());
    let works = [
        reference("a", "Smith", 2026),
        reference("b", "Smith", 2026),
        reference("c", "Smith", 2020),
        reference("j", "Jones", 2000),
        reference("k", "Brown", 2001),
    ];
    p.add_references(
        works
            .into_iter()
            .filter(|work| items.iter().any(|item| item.id == work.id)),
    );
    for id in ["a", "b", "c", "j", "k"] {
        p.get_initial_citation_number(id);
    }
    let citation = Citation {
        items,
        ..Default::default()
    };
    p.process_citations_with_disambiguation(&[citation])
        .unwrap()
        .remove(0)
}

#[test]
fn chicago_separates_works_with_locators_by_semicolon() {
    let cite = |items| cite(CHICAGO, items);
    assert_eq!(
        cite(vec![at("a", "4"), at("b", "5")]),
        "(Smith 2026a, 4; 2026b, 5)"
    );
    // One locator is enough to switch the whole group.
    assert_eq!(
        cite(vec![item("a"), item("b"), at("c", "5"), item("j")]),
        "(Smith 2026a; 2026b; 2020, 5; Jones 2000)"
    );
    // A prefix on the first work doesn't stop the group from collapsing.
    let see_a = CitationItem {
        prefix: Some("see".to_string()),
        ..at("a", "4")
    };
    assert_eq!(
        cite(vec![see_a, at("b", "5")]),
        "(see Smith 2026a, 4; 2026b, 5)"
    );
    assert_eq!(cite(vec![item("a"), item("b")]), "(Smith 2026a, 2026b)");
}

#[test]
fn year_collapse_uses_it_after_every_group() {
    let csl = author_date(r#"collapse="year" after-collapse-delimiter=" # ""#);
    assert_eq!(
        cite(&csl, vec![item("a"), item("c"), item("j"), item("k")]),
        "(Smith 2026, 2020 # Jones 2000 # Brown 2001)"
    );
}

#[test]
fn year_suffix_collapse_uses_it_after_collapsed_groups_only() {
    let csl = author_date(
        r#"collapse="year-suffix" cite-group-delimiter="/" after-collapse-delimiter=" # ""#,
    );
    let all = || ["a", "b", "c", "j", "k"].map(item).to_vec();
    assert_eq!(
        cite(&csl, all()),
        "(Smith 2026a/b # 2020 # Jones 2000 | Brown 2001)"
    );
    assert_eq!(
        cite(&csl, vec![item("a"), item("c"), item("j")]),
        "(Smith 2026/2020 # Jones 2000)"
    );
}

#[test]
fn it_defaults_to_the_layout_delimiter() {
    let year = author_date(r#"collapse="year" cite-group-delimiter="/""#);
    assert_eq!(
        cite(&year, vec![at("a", "4"), at("c", "5"), item("j")]),
        "(Smith 2026, 4 | 2020, 5 | Jones 2000)"
    );
    let suffix = author_date(r#"collapse="year-suffix" cite-group-delimiter="/""#);
    assert_eq!(
        cite(&suffix, vec![item("a"), item("b"), item("c"), item("j")]),
        "(Smith 2026a/b | 2020 | Jones 2000)"
    );
}

#[test]
fn numeric_styles_use_it_after_a_range() {
    let csl = style(
        r#"collapse="citation-number" after-collapse-delimiter=" # ""#,
        r#"<text variable="citation-number"/>"#,
    );
    assert_eq!(
        cite(&csl, ["a", "b", "c", "k", "j"].map(item).to_vec()),
        "(1–3 # 5 | 4)"
    );
    assert_eq!(
        cite(&csl, ["a", "b", "k"].map(item).to_vec()),
        "(1 | 2 | 5)"
    );
}
