//! TeX atom spacing in MathML (bd-n6mibah4, bd-5ymx1ekd).
//!
//! MathML Core spaces `mo` elements from its operator dictionary, which
//! knows nothing of TeX's atom classes. These tests pin where the writer has
//! to step in. Expected widths are the TeXbook's (p. 170): thin is 3mu,
//! medium 4mu, thick 5mu; 18mu is 1em.

use quarto_math::mathml::to_mathml;
use quarto_math::normalize::{Mode, normalize};
use quarto_math::spec::Spec;

/// The row's children, with `<mspace width="0.1667em">` written as `·` and
/// U+2061 as `ƒ` so the expectations stay readable.
fn row(text: &str, mode: Mode) -> String {
    let full = to_mathml(&normalize(text, mode, Spec::builtin()));
    let start = full.find("<semantics><mrow>").expect("a row") + "<semantics><mrow>".len();
    let end = full.find("</mrow><annotation").expect("annotation");
    full[start..end]
        .replace(r#"<mspace width="0.1667em"></mspace>"#, "·")
        .replace("<mo>\u{2061}</mo>", "ƒ")
}

fn inline(text: &str) -> String {
    row(text, Mode::Inline)
}

fn display(text: &str) -> String {
    row(text, Mode::Display)
}

const TIGHT_BAR: &str = r#"<mo stretchy="false" lspace="0" rspace="0">|</mo>"#;

#[test]
fn functions_get_a_thin_space_beside_ordinary_atoms() {
    assert_eq!(inline(r"\sin x"), "<mi>sin</mi>ƒ·<mi>x</mi>");
    assert_eq!(inline(r"2 \sin x"), "<mn>2</mn>·<mi>sin</mi>ƒ·<mi>x</mi>");
    assert_eq!(
        inline(r"\sin\cos x"),
        "<mi>sin</mi>ƒ·<mi>cos</mi>ƒ·<mi>x</mi>"
    );
    assert_eq!(
        inline(r"a \operatorname{foo} b"),
        "<mi>a</mi>·<mi>foo</mi>ƒ·<mi>b</mi>"
    );
    // The space goes outside the scripts.
    assert_eq!(
        inline(r"a \log_2 x"),
        "<mi>a</mi>·<msub><mi>log</mi><mn>2</mn></msub>ƒ·<mi>x</mi>"
    );
    // TeX keeps this space in script style.
    assert_eq!(
        inline(r"e^{2 \log x}"),
        "<msup><mi>e</mi><mrow><mn>2</mn>·<mi>log</mi>ƒ·<mi>x</mi></mrow></msup>"
    );
}

#[test]
fn functions_stay_tight_at_edges_and_delimiters() {
    // No stray space before a leading name (texmath #257) or after a last one.
    assert_eq!(inline(r"\ln"), "<mi>ln</mi>ƒ");
    let open = r#"<mo stretchy="false">(</mo>"#;
    let close = r#"<mo stretchy="false">)</mo>"#;
    assert_eq!(
        inline(r"\log(x)"),
        format!("<mi>log</mi>ƒ{open}<mi>x</mi>{close}")
    );
    assert_eq!(
        inline(r"(\log x)"),
        format!("{open}<mi>log</mi>ƒ·<mi>x</mi>{close}")
    );
    assert_eq!(
        inline(r"(a)\log x"),
        format!("{open}<mi>a</mi>{close}·<mi>log</mi>ƒ·<mi>x</mi>")
    );
    // Relations, binary operators and punctuation bring their own space.
    assert_eq!(
        inline(r"y = \log x"),
        "<mi>y</mi><mo>=</mo><mi>log</mi>ƒ·<mi>x</mi>"
    );
    assert_eq!(
        inline(r"\sin x + \cos y"),
        "<mi>sin</mi>ƒ·<mi>x</mi><mo>+</mo><mi>cos</mi>ƒ·<mi>y</mi>"
    );
    assert_eq!(inline(r"\sum \log x"), "<mo>∑</mo><mi>log</mi>ƒ·<mi>x</mi>");
    assert_eq!(inline(r"\max = 3"), "<mi>max</mi>ƒ<mo>=</mo><mn>3</mn>");
    // The author's own space does not replace TeX's.
    assert_eq!(inline(r"\sin\, x"), r"<mi>sin</mi>ƒ··<mi>x</mi>");
}

#[test]
fn a_function_before_bars_and_left_right() {
    assert_eq!(
        inline(r"\log|x|"),
        format!("<mi>log</mi>ƒ·{TIGHT_BAR}<mi>x</mi>{TIGHT_BAR}")
    );
    // `\lvert` opens, so it sits against the name.
    assert_eq!(
        inline(r"\log\lvert x\rvert"),
        format!("<mi>log</mi>ƒ{TIGHT_BAR}<mi>x</mi>{TIGHT_BAR}")
    );
    // `\left…\right` is an Inner atom.
    assert!(inline(r"\log\left(x\right)").starts_with("<mi>log</mi>ƒ·<mrow>"));
    assert!(inline(r"2\left(x\right)").starts_with("<mn>2</mn>·<mrow>"));
}

#[test]
fn ordinary_symbols_are_identifiers() {
    for (tex, text) in [
        (r"\infty", "∞"),
        (r"\emptyset", "∅"),
        (r"\top", "⊤"),
        (r"\bot", "⊥"),
        (r"\triangle", "△"),
        (r"\sharp", "♯"),
        (r"\partial", "∂"),
        (r"\vdots", "⋮"),
        ("∞", "∞"),
    ] {
        assert_eq!(
            inline(&format!("a {tex} b")),
            format!("<mi>a</mi><mi>{text}</mi><mi>b</mi>"),
            "{tex}"
        );
    }
    // A relation or binary operator with the same look stays an operator.
    assert_eq!(inline(r"a \perp b"), "<mi>a</mi><mo>⟂</mo><mi>b</mi>");
    assert_eq!(
        inline(r"a \bigtriangleup b"),
        "<mi>a</mi><mo>△</mo><mi>b</mi>"
    );
}

#[test]
fn bars_slashes_and_colons() {
    assert_eq!(
        inline("2|x|"),
        format!("<mn>2</mn>{TIGHT_BAR}<mi>x</mi>{TIGHT_BAR}")
    );
    assert_eq!(
        inline("a/b"),
        r#"<mi>a</mi><mo stretchy="false" lspace="0" rspace="0">/</mo><mi>b</mi>"#
    );
    // `:` is a relation, `\colon` is punctuation.
    assert_eq!(
        inline("a : b"),
        r#"<mi>a</mi><mo lspace="0.2778em" rspace="0.2778em">:</mo><mi>b</mi>"#
    );
    assert_eq!(
        inline(r"f \colon A"),
        r#"<mi>f</mi><mo lspace="0.1111em" rspace="0.3333em">:</mo><mi>A</mi>"#
    );
    // Relations lose their space in script style.
    assert_eq!(
        inline("A_{1:n}"),
        r#"<msub><mi>A</mi><mrow><mn>1</mn><mo lspace="0" rspace="0">:</mo><mi>n</mi></mrow></msub>"#
    );
}

#[test]
fn dots_are_inner_atoms() {
    let dots = |c| format!(r#"<mo lspace="0" rspace="0">{c}</mo>"#);
    assert_eq!(
        inline(r"a \cdots b"),
        format!("<mi>a</mi>·{}·<mi>b</mi>", dots("⋯"))
    );
    assert_eq!(
        inline(r"a + \cdots + b"),
        format!("<mi>a</mi><mo>+</mo>{}<mo>+</mo><mi>b</mi>", dots("⋯"))
    );
    assert_eq!(
        inline(r"1, \ldots, n"),
        format!("<mn>1</mn><mo>,</mo>{}·<mo>,</mo><mi>n</mi>", dots("…"))
    );
    assert_eq!(
        inline(r"x_{1 \ldots n}"),
        format!(
            "<msub><mi>x</mi><mrow><mn>1</mn>{}<mi>n</mi></mrow></msub>",
            dots("…")
        )
    );
}

#[test]
fn a_binary_operator_without_a_left_operand_is_a_sign() {
    let minus = r#"<mo form="prefix">−</mo>"#;
    assert_eq!(
        inline("x = -y"),
        format!("<mi>x</mi><mo>=</mo>{minus}<mi>y</mi>")
    );
    assert_eq!(
        inline(r"\sin -x"),
        format!("<mi>sin</mi>ƒ·{minus}<mi>x</mi>")
    );
    assert_eq!(
        inline("f(-x)"),
        format!(
            r#"<mi>f</mi><mo stretchy="false">(</mo>{minus}<mi>x</mi><mo stretchy="false">)</mo>"#
        )
    );
    // MathML already treats a leading sign as a prefix.
    assert_eq!(inline("-x"), "<mo>−</mo><mi>x</mi>");
    assert_eq!(inline("a - b"), "<mi>a</mi><mo>−</mo><mi>b</mi>");
    // Nothing on the right either.
    assert_eq!(
        inline("0^{a+}"),
        r#"<msup><mn>0</mn><mrow><mi>a</mi><mo lspace="0" rspace="0">+</mo></mrow></msup>"#
    );
}

#[test]
fn braces_make_an_operator_ordinary() {
    assert_eq!(
        inline("1{,}000"),
        r#"<mn>1</mn><mrow><mo lspace="0" rspace="0">,</mo></mrow><mn>000</mn>"#
    );
    assert_eq!(
        inline("a{=}b"),
        r#"<mi>a</mi><mrow><mo lspace="0" rspace="0">=</mo></mrow><mi>b</mi>"#
    );
}

#[test]
fn class_commands_set_the_class() {
    let spaced = |w: &str, body: &str| {
        format!(
            r#"<mi>a</mi><mrow><mspace width="{w}"></mspace>{body}<mspace width="{w}"></mspace></mrow><mi>b</mi>"#
        )
    };
    assert_eq!(inline(r"a \mathrel{R} b"), spaced("0.2778em", "<mi>R</mi>"));
    assert_eq!(inline(r"a \mathbin{R} b"), spaced("0.2222em", "<mi>R</mi>"));
    assert_eq!(
        inline(r"a \mathbin{\#} b"),
        r#"<mi>a</mi><mo lspace="0.2222em" rspace="0.2222em">#</mo><mi>b</mi>"#
    );
    assert_eq!(
        inline(r"a \mathord{=} b"),
        r#"<mi>a</mi><mo lspace="0" rspace="0">=</mo><mi>b</mi>"#
    );
    assert_eq!(
        inline(r"A \bigm| B"),
        r#"<mi>A</mi><mo stretchy="false" lspace="0.2778em" rspace="0.2778em">|</mo><mi>B</mi>"#
    );
    let op = inline(r"a \mathop{\mathrm{foo}} b");
    assert!(
        op.starts_with("<mi>a</mi>·<mrow>") && op.ends_with("</mrow>·<mi>b</mi>"),
        "{op}"
    );
}

#[test]
fn mod_family_follows_amsmath() {
    let space = |em: &str| format!(r#"<mspace width="{em}em"></mspace>"#);
    let word = "<mtext>mod</mtext>";
    let thirds = space("0.3333");
    assert_eq!(
        inline(r"a \mod n"),
        format!(
            "<mi>a</mi><mrow>{}{word}{thirds}</mrow><mi>n</mi>",
            space("0.6667")
        )
    );
    assert_eq!(
        display(r"a \mod n"),
        format!(
            "<mi>a</mi><mrow>{}{word}{thirds}</mrow><mi>n</mi>",
            space("1")
        )
    );
    let (open, close) = (
        r#"<mo stretchy="false">(</mo>"#,
        r#"<mo stretchy="false">)</mo>"#,
    );
    assert_eq!(
        inline(r"a \pmod{n}"),
        format!(
            "<mi>a</mi><mrow>{}{open}{word}{thirds}<mi>n</mi>{close}</mrow>",
            space("0.4444")
        )
    );
    assert_eq!(
        inline(r"a \pod n"),
        format!(
            "<mi>a</mi><mrow>{}{open}<mi>n</mi>{close}</mrow>",
            space("0.4444")
        )
    );
}

#[test]
fn spec_text_is_the_glyph_not_typst_source() {
    assert_eq!(inline(r"\surd"), "<mi>√</mi>");
    assert_eq!(inline(r"\injlim"), "<mi>inj lim</mi>ƒ");
    // Typst writes these arrows as ASCII shorthands (`=>`).
    for (tex, glyph) in [
        (r"\Rightarrow", "⇒"),
        (r"\leftrightarrow", "↔"),
        (r"\longrightarrow", "⟶"),
        (r"\Longleftrightarrow", "⟺"),
        (r"\mathellipsis", "…"),
    ] {
        let out = inline(tex);
        assert!(out.contains(&format!(">{glyph}</mo>")), "{tex}: {out}");
    }
}
