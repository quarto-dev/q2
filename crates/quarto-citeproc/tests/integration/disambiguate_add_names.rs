//! Names added to tell citations apart must not cut author lists in the
//! bibliography (GH #1755). Expected strings match pandoc 3.15.

use quarto_citeproc::{Citation, CitationItem, Processor, Reference};
use quarto_csl::parse_csl;

const CHICAGO: &str = include_str!("../../../pampa/resources/csl/chicago-author-date.csl");
const APA: &str = include_str!("../../../quarto-csl/test-data/apa.csl");

/// A style whose citations show one name from three authors up, with the given
/// et-al attributes on its bibliography.
fn style(bibliography_attrs: &str) -> String {
    format!(
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0">
  <info><title>Test</title><id>test</id><updated>2025-01-01T00:00:00+00:00</updated></info>
  <citation et-al-min="3" et-al-use-first="1" disambiguate-add-names="true">
    <layout prefix="(" suffix=")" delimiter="; "><names variable="author"><name form="short"/></names></layout>
  </citation>
  <bibliography {bibliography_attrs}>
    <layout><names variable="author"><name form="short"/></names></layout>
  </bibliography>
</style>"#
    )
}

fn reference(id: &str, title: &str, authors: [(&str, &str); 6]) -> Reference {
    let authors =
        authors.map(|(family, given)| format!(r#"{{"family":"{family}","given":"{given}"}}"#));
    serde_json::from_str(&format!(
        r#"{{"id":"{id}","type":"article-journal","title":"{title}",
            "container-title":"Cities","author":[{}],
            "issued":{{"date-parts":[[2025]]}}}}"#,
        authors.join(",")
    ))
    .unwrap()
}

/// Cite two six-author papers that share their first author and year.
/// Returns the citation and the two bibliography entries.
fn render(csl: &str) -> (String, Vec<String>) {
    let mut p = Processor::new(parse_csl(csl).unwrap());
    let [fu_h, fu_x, ye, wang, chen, zhao] = [
        ("Fu", "H."),
        ("Fu", "X."),
        ("Ye", "S."),
        ("Wang", "K."),
        ("Chen", "T."),
        ("Zhao", "J."),
    ];
    p.add_references([
        reference("a", "First paper", [fu_h, fu_x, ye, wang, chen, zhao]),
        reference("b", "Second paper", [fu_h, ye, fu_x, chen, zhao, wang]),
    ]);
    let items = ["a", "b"].map(|id| CitationItem {
        id: id.to_string(),
        ..Default::default()
    });
    let cite = Citation {
        items: items.to_vec(),
        ..Default::default()
    };
    let citation = p
        .process_citations_with_disambiguation(&[cite])
        .unwrap()
        .remove(0);
    let bibliography = p.generate_bibliography().unwrap();
    (citation, bibliography.into_iter().map(|e| e.1).collect())
}

#[test]
fn chicago_bibliography_lists_all_authors() {
    let (citation, bib) = render(CHICAGO);
    assert_eq!(citation, "(Fu, Fu, et al. 2025; Fu, Ye, et al. 2025)");
    assert!(
        bib[0].starts_with("Fu, H., X. Fu, S. Ye, K. Wang, T. Chen, and J. Zhao. 2025."),
        "{bib:?}"
    );
    assert!(
        bib[1].starts_with("Fu, H., S. Ye, X. Fu, T. Chen, J. Zhao, and K. Wang. 2025."),
        "{bib:?}"
    );
}

#[test]
fn apa_bibliography_lists_all_authors() {
    let (citation, bib) = render(APA);
    assert_eq!(citation, "(Fu, Fu, et al., 2025; Fu, Ye, et al., 2025)");
    assert!(
        bib[0].starts_with("Fu, H., Fu, X., Ye, S., Wang, K., Chen, T., & Zhao, J. (2025)."),
        "{bib:?}"
    );
    assert!(
        bib[1].starts_with("Fu, H., Ye, S., Fu, X., Chen, T., Zhao, J., & Wang, K. (2025)."),
        "{bib:?}"
    );
}

/// A bibliography that shortens long lists keeps its own `et-al-use-first`,
/// raised to the number of names the citation needs.
#[test]
fn bibliography_follows_its_own_et_al_rules() {
    let all = [
        "Fu, Fu, Ye, Wang, Chen, Zhao",
        "Fu, Ye, Fu, Chen, Zhao, Wang",
    ];
    for (attrs, expected) in [
        ("", all),
        (r#"et-al-min="7" et-al-use-first="1""#, all),
        (
            r#"et-al-min="4" et-al-use-first="3""#,
            ["Fu, Fu, Ye, et al.", "Fu, Ye, Fu, et al."],
        ),
        (
            r#"et-al-min="4" et-al-use-first="1""#,
            ["Fu, Fu, et al.", "Fu, Ye, et al."],
        ),
    ] {
        let (citation, bib) = render(&style(attrs));
        assert_eq!(citation, "(Fu, Fu, et al.; Fu, Ye, et al.)", "{attrs}");
        assert_eq!(bib, expected, "{attrs}");
    }
}
