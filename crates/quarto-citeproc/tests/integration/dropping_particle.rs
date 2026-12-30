//! "Jan Dijk" and "Jan van Dijk" ("van" as a dropping particle) are different
//! people, so given names tell them apart, not year suffixes (GH #1764).
//! The expected strings are pandoc's output for the same input.

use quarto_citeproc::{Citation, CitationItem, Processor, Reference};
use quarto_csl::parse_csl;

const APA: &str = include_str!("../../../quarto-csl/test-data/apa.csl");
const APA_RULE: &str = r#"givenname-disambiguation-rule="primary-name""#;

/// The APA style with another `givenname-disambiguation-rule`.
fn apa_with_rule(rule: &str) -> String {
    assert!(APA.contains(APA_RULE));
    APA.replace(
        APA_RULE,
        &format!(r#"givenname-disambiguation-rule="{rule}""#),
    )
}

fn book(id: &str, authors: &str) -> Reference {
    serde_json::from_str(&format!(
        r#"{{"id":"{id}","type":"book","title":"Book {id}","publisher":"P",
            "author":[{authors}],"issued":{{"date-parts":[[2026]]}}}}"#
    ))
    .unwrap()
}

const JAN_DIJK: &str = r#"{"family":"Dijk","given":"Jan"}"#;
const JAN_VAN_DIJK: &str = r#"{"family":"Dijk","given":"Jan","dropping-particle":"van"}"#;
const PIET_VAN_DIJK: &str = r#"{"family":"Dijk","given":"Piet","dropping-particle":"van"}"#;

/// Cite two books, one citation each. Returns the citations and the
/// bibliography entries.
fn render(style: &str, authors: [&str; 2]) -> (Vec<String>, Vec<String>) {
    let mut p = Processor::new(parse_csl(style).unwrap());
    p.add_references([book("a", authors[0]), book("b", authors[1])]);
    let cites = ["a", "b"].map(|id| Citation {
        items: vec![CitationItem {
            id: id.to_string(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let cites = p.process_citations_with_disambiguation(&cites).unwrap();
    let bib = p.generate_bibliography().unwrap();
    (cites, bib.into_iter().map(|(_, entry)| entry).collect())
}

#[test]
fn dropping_particle_adds_given_names_instead_of_year_suffixes() {
    for rule in ["primary-name", "all-names", "by-cite"] {
        let (cites, bib) = render(&apa_with_rule(rule), [JAN_DIJK, JAN_VAN_DIJK]);
        assert_eq!(
            cites,
            ["(Jan Dijk, 2026)", "(Jan van Dijk, 2026)"],
            "{rule}"
        );
        assert!(bib[0].starts_with("Dijk, Jan. (2026)."), "{rule}: {bib:?}");
        assert!(
            bib[1].starts_with("Dijk, Jan van. (2026)."),
            "{rule}: {bib:?}"
        );
    }
}

/// The primary author already tells the works apart, so the by-cite rule must
/// not expand "et al." to reach the second author.
#[test]
fn dropping_particle_keeps_et_al_short() {
    let rest = r#"{"family":"Bb","given":"B"},{"family":"Cc","given":"C"},
        {"family":"Dd","given":"D"},{"family":"Ee","given":"E"}"#;
    let first = format!(r#"{JAN_DIJK},{{"family":"Aa","given":"A"}},{rest}"#);
    let second = format!(r#"{JAN_VAN_DIJK},{{"family":"Xx","given":"A"}},{rest}"#);
    for rule in ["primary-name", "all-names", "by-cite"] {
        let (cites, _) = render(&apa_with_rule(rule), [&first, &second]);
        assert_eq!(
            cites,
            ["(Jan Dijk et al., 2026)", "(Jan van Dijk et al., 2026)"],
            "{rule}"
        );
    }
}

/// Initials are enough when they already differ.
#[test]
fn dropping_particle_with_different_initials_adds_initials() {
    let (cites, _) = render(APA, [JAN_DIJK, PIET_VAN_DIJK]);
    assert_eq!(cites, ["(J. Dijk, 2026)", "(P. van Dijk, 2026)"]);
}

/// The `-with-initials` rules never add full given names, so the year suffix
/// remains the only way to tell these apart.
#[test]
fn dropping_particle_with_initials_rule_keeps_year_suffixes() {
    let (cites, _) = render(
        &apa_with_rule("primary-name-with-initials"),
        [JAN_DIJK, JAN_VAN_DIJK],
    );
    assert_eq!(cites, ["(Dijk, 2026a)", "(Dijk, 2026b)"]);
}

/// The same person twice still gets year suffixes.
#[test]
fn same_dropping_particle_keeps_year_suffixes() {
    let (cites, _) = render(APA, [JAN_VAN_DIJK, JAN_VAN_DIJK]);
    assert_eq!(cites, ["(Dijk, 2026a)", "(Dijk, 2026b)"]);
}
