//! CSS to Typst conversion of brand colors and font sizes (GH #1737).

use quarto_brand::{typst_color, typst_length};

#[test]
fn colors_become_exact_srgb() {
    for (css, typst) in [
        ("#b22222", "#b22222"),
        ("#B22222", "#b22222"),
        ("#abc", "#aabbcc"),
        ("rgb(250, 10, 10)", "#fa0a0a"),
        ("rgb(250 10 10)", "#fa0a0a"),
        ("hsl(120deg 50% 50%)", "#40bf40"),
        // Quarto 1 gives Typst's own red, #ff4136.
        ("red", "#ff0000"),
        ("Red", "#ff0000"),
        // Quarto 1 gives nil.
        ("rebeccapurple", "#663399"),
        (" white ", "#ffffff"),
    ] {
        assert_eq!(
            typst_color(css).as_deref(),
            Some(format!("rgb(\"{typst}\")").as_str()),
            "{css}"
        );
    }
}

#[test]
fn translucent_colors_keep_their_alpha() {
    assert_eq!(typst_color("#abcd").unwrap(), "rgb(\"#aabbccdd\")");
    assert_eq!(
        typst_color("rgba(0, 0, 0, 0.5)").unwrap(),
        "rgb(\"#00000080\")"
    );
    assert_eq!(typst_color("transparent").unwrap(), "rgb(\"#00000000\")");
}

#[test]
fn not_a_color() {
    for css in ["", "brand-blue", "#12345", "var(--x)", "#fff; x"] {
        assert_eq!(typst_color(css), None, "{css}");
    }
}

#[test]
fn lengths_become_typst_units() {
    for (css, typst) in [
        ("16px", "12pt"),
        ("11pt", "11pt"),
        ("1pc", "12pt"),
        ("0.5in", "0.5in"),
        ("1.5cm", "1.5cm"),
        ("4mm", "4mm"),
        ("1.2em", "1.2em"),
        ("90%", "0.9em"),
        ("0", "0pt"),
        ("17.6PX", "13.2pt"),
    ] {
        assert_eq!(typst_length(css, None).as_deref(), Some(typst), "{css}");
    }
}

#[test]
fn rem_is_relative_to_the_base_size() {
    assert_eq!(typst_length("0.9rem", Some("16px")).unwrap(), "10.8pt");
    assert_eq!(typst_length("2rem", Some("110%")).unwrap(), "2.2em");
    // A base size in rem has nothing to be relative to but the default size.
    assert_eq!(typst_length("2rem", Some("1.5rem")).unwrap(), "3em");
    assert_eq!(typst_length("2rem", None).unwrap(), "2em");
    assert_eq!(typst_length("2rem", Some("large")).unwrap(), "2em");
}

#[test]
fn not_a_typst_length() {
    for css in [
        "",
        "16",
        "px",
        "large",
        "2vw",
        "calc(1px + 2px)",
        "inf",
        "1 2px",
    ] {
        assert_eq!(typst_length(css, None), None, "{css}");
    }
}
