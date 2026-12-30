//! Two distinct references sharing author + year, cited in one cluster, must
//! be disambiguated with year suffixes (bd-bkcgdee7).

use quarto_citeproc::{Citation, CitationItem, Processor, Reference};
use quarto_csl::parse_csl;

const CHICAGO: &str = include_str!("../../../pampa/resources/csl/chicago-author-date.csl");

fn reference(id: &str) -> Reference {
    serde_json::from_str(&format!(
        r#"{{"id":"{id}","type":"article-journal","title":"Coefficient alpha",
            "author":[{{"family":"Cronbach","given":"Lee J."}}],
            "issued":{{"date-parts":[[1951]]}}}}"#
    ))
    .unwrap()
}

fn item(id: &str) -> CitationItem {
    CitationItem {
        id: id.to_string(),
        ..Default::default()
    }
}

#[test]
fn same_author_year_in_one_cluster_gets_year_suffixes() {
    let mut p = Processor::new(parse_csl(CHICAGO).unwrap());
    p.add_references([reference("a"), reference("b")]);
    let cite = Citation {
        items: vec![item("a"), item("b")],
        ..Default::default()
    };
    let out = p.process_citations_with_disambiguation(&[cite]).unwrap();
    assert_eq!(out, ["(Cronbach 1951a, 1951b)"]);
}

/// `@a` (normal) and `@b` (author-in-text, as pandoc's bare `@id` syntax
/// produces) share author and year: the in-text cite must still count toward
/// disambiguation.
#[test]
fn author_in_text_cite_takes_part_in_disambiguation() {
    let mut p = Processor::new(parse_csl(CHICAGO).unwrap());
    p.add_references([reference("a"), reference("b")]);
    let cite = |id: &str, author_only: bool, n: i32| Citation {
        id: None,
        note_number: Some(n),
        items: vec![CitationItem {
            suppress_author: Some(false),
            author_only: Some(author_only),
            ..item(id)
        }],
    };
    let out = p
        .process_citations_with_disambiguation(&[cite("a", false, 1), cite("b", true, 2)])
        .unwrap();
    assert_eq!(out, ["(Cronbach 1951a)", "Cronbach (1951b)"]);
    let bib = p.generate_bibliography().unwrap();
    assert!(bib[0].1.contains("1951a"), "{bib:?}");
    assert!(bib[1].1.contains("1951b"), "{bib:?}");
}

/// Render one single-item citation per `(author JSON, title)`, all from 2026,
/// each with its own locator.
fn cite_2026(works: &[(&str, &str)]) -> Vec<String> {
    let mut p = Processor::new(parse_csl(CHICAGO).unwrap());
    let mut citations = Vec::new();
    for (i, (author, title)) in works.iter().enumerate() {
        let id = format!("ref{i}");
        let reference = format!(
            r#"{{"id":"{id}","type":"book","title":"{title}","author":{author},
                "issued":{{"date-parts":[[2026]]}}}}"#
        );
        p.add_references([serde_json::from_str::<Reference>(&reference).unwrap()]);
        citations.push(Citation {
            items: vec![CitationItem {
                locator: Some((i + 1).to_string()),
                label: Some("page".to_string()),
                ..item(&id)
            }],
            ..Default::default()
        });
    }
    p.process_citations_with_disambiguation(&citations).unwrap()
}

const ARUP: &str = r#"[{"literal":"Arup"}]"#;
const EC: &str = r#"[{"literal":"European Commission"}]"#;
const SMITH: &str = r#"[{"family":"Smith","given":"Jane"}]"#;

// Expected strings below are pandoc 3.15's (issue #1754).

#[test]
fn different_organisations_get_no_year_suffix() {
    assert_eq!(
        cite_2026(&[(ARUP, "One"), (EC, "Two"), (SMITH, "Three")]),
        [
            "(Arup 2026, 1)",
            "(European Commission 2026, 2)",
            "(Smith 2026, 3)"
        ]
    );
}

#[test]
fn same_organisation_keeps_year_suffixes() {
    assert_eq!(
        cite_2026(&[(ARUP, "One"), (EC, "Two"), (EC, "Three")]),
        [
            "(Arup 2026, 1)",
            // Suffixes follow bibliography order: "Three" sorts before "Two".
            "(European Commission 2026b, 2)",
            "(European Commission 2026a, 3)",
        ]
    );
}

#[test]
fn organisations_with_the_same_coauthor_get_no_year_suffix() {
    let arup_smith = r#"[{"literal":"Arup"},{"family":"Smith","given":"Jane"}]"#;
    let ec_smith = r#"[{"literal":"European Commission"},{"family":"Smith","given":"Jane"}]"#;
    assert_eq!(
        cite_2026(&[(arup_smith, "One"), (ec_smith, "Two")]),
        [
            "(Arup and Smith 2026, 1)",
            "(European Commission and Smith 2026, 2)",
        ]
    );
}

#[test]
fn works_without_author_get_year_suffixes_only_for_the_same_title() {
    assert_eq!(
        cite_2026(&[("[]", "Alpha"), ("[]", "Beta"), ("[]", "Beta")]),
        [
            "(*Alpha* 2026, 1)",
            "(*Beta* 2026a, 2)",
            "(*Beta* 2026b, 3)"
        ]
    );
}

#[test]
fn suppress_author_cites_take_part_in_disambiguation() {
    let mut p = Processor::new(parse_csl(CHICAGO).unwrap());
    p.add_references([reference("a"), reference("b")]);
    let cite = |id: &str| Citation {
        items: vec![CitationItem {
            suppress_author: Some(true),
            ..item(id)
        }],
        ..Default::default()
    };
    let out = p
        .process_citations_with_disambiguation(&[cite("a"), cite("b")])
        .unwrap();
    assert_eq!(out, ["(1951a)", "(1951b)"]);
}

/// Cite `ref0` of `works` (`(author JSON, title)`, all from 2026) with
/// `locator`; the other works are loaded but not cited, as `nocite` leaves
/// them. Returns the citation and the sorted bibliography entries.
fn cite_first_of(works: &[(&str, &str)], locator: Option<&str>) -> (String, Vec<String>) {
    let mut p = Processor::new(parse_csl(CHICAGO).unwrap());
    for (i, (author, title)) in works.iter().enumerate() {
        let reference = format!(
            r#"{{"id":"ref{i}","type":"book","title":"{title}","author":{author},
                "issued":{{"date-parts":[[2026]]}}}}"#
        );
        p.add_reference(serde_json::from_str(&reference).unwrap());
    }
    let cite = Citation {
        items: vec![CitationItem {
            locator: locator.map(str::to_string),
            label: locator.map(|_| "page".to_string()),
            ..item("ref0")
        }],
        ..Default::default()
    };
    let mut out = p.process_citations_with_disambiguation(&[cite]).unwrap();
    assert_eq!(out.len(), 1, "uncited works must not add outputs: {out:?}");
    let bib = p.generate_bibliography().unwrap();
    (
        out.remove(0),
        bib.into_iter().map(|(_, entry)| entry).collect(),
    )
}

// Uncited works take part in disambiguation (issue #1763). Expected strings
// below are pandoc 3.13's.

#[test]
fn uncited_work_takes_part_in_disambiguation() {
    let works = [(SMITH, "First"), (SMITH, "Second")];
    let bib = [
        "Smith, Jane. 2026a. *First*.",
        "Smith, Jane. 2026b. *Second*.",
    ];
    for (locator, expected) in [(None, "(Smith 2026a)"), (Some("3"), "(Smith 2026a, 3)")] {
        let (cite, entries) = cite_first_of(&works, locator);
        assert_eq!(cite, expected);
        assert_eq!(entries, bib);
    }
}

/// Suffixes follow bibliography order, so the cited work can be the "b".
#[test]
fn uncited_work_sorting_first_gets_the_first_suffix() {
    let (cite, _) = cite_first_of(&[(SMITH, "Second"), (SMITH, "First")], None);
    assert_eq!(cite, "(Smith 2026b)");
}

#[test]
fn uncited_works_alone_get_year_suffixes() {
    let mut p = Processor::new(parse_csl(CHICAGO).unwrap());
    p.add_references([reference("a"), reference("b")]);
    let out = p.process_citations_with_disambiguation(&[]).unwrap();
    assert!(out.is_empty(), "{out:?}");
    let bib = p.generate_bibliography().unwrap();
    assert!(bib[0].1.contains("1951a"), "{bib:?}");
    assert!(bib[1].1.contains("1951b"), "{bib:?}");
}

#[test]
fn uncited_work_by_the_same_organisation_gets_a_year_suffix() {
    let (cite, _) = cite_first_of(&[(ARUP, "First"), (ARUP, "Second")], None);
    assert_eq!(cite, "(Arup 2026a)");
}

#[test]
fn unrelated_uncited_works_add_no_year_suffix() {
    // Another organisation, and works with no author at all.
    let (cite, _) = cite_first_of(&[(ARUP, "First"), (EC, "Second")], None);
    assert_eq!(cite, "(Arup 2026)");
    let (cite, _) = cite_first_of(&[("[]", "First"), ("[]", "Second")], None);
    assert_eq!(cite, "(*First* 2026)");
}

#[test]
fn uncited_work_by_an_organisation_cited_with_a_locator_gets_a_year_suffix() {
    let (cite, _) = cite_first_of(&[(ARUP, "First"), (ARUP, "Second")], Some("3"));
    assert_eq!(cite, "(Arup 2026a, 3)");
}

#[test]
fn uncited_work_is_compared_with_a_suppress_author_cite() {
    let mut p = Processor::new(parse_csl(CHICAGO).unwrap());
    p.add_references([reference("a"), reference("b")]);
    let cite = Citation {
        items: vec![CitationItem {
            suppress_author: Some(true),
            ..item("a")
        }],
        ..Default::default()
    };
    let out = p.process_citations_with_disambiguation(&[cite]).unwrap();
    assert_eq!(out, ["(1951a)"]);
}
