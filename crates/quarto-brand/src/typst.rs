//! CSS values as Typst expressions.
//!
//! A Lua filter that writes raw Typst needs a brand color or font size it can
//! paste into the source. Quarto 1 converts them in Lua (`typst_css.lua`),
//! which knows only hex, `rgb()` and the CSS names Typst also has, and lets
//! Typst's own palette win (`red` is `#ff4136` there). Here the `color` crate
//! parses the full CSS color syntax and the result is always the exact sRGB
//! value.

use color::{AlphaColor, Srgb, parse_color};

/// `css` as a Typst color: `rgb("#rrggbb")`, or `rgb("#rrggbbaa")` when it is
/// not opaque. `None` when it is not a CSS color.
pub fn typst_color(css: &str) -> Option<String> {
    let color: AlphaColor<Srgb> = parse_color(css.trim()).ok()?.to_alpha_color();
    let c = color.to_rgba8();
    Some(if c.a == 255 {
        format!("rgb(\"#{:02x}{:02x}{:02x}\")", c.r, c.g, c.b)
    } else {
        format!("rgb(\"#{:02x}{:02x}{:02x}{:02x}\")", c.r, c.g, c.b, c.a)
    })
}

/// `css` as a Typst length. `None` when it is not a length Typst can express
/// (`2vw`, `calc(...)`).
///
/// - Typst has no `px`: CSS defines it as 0.75pt.
/// - A percentage is a font size relative to the enclosing one, so `em`.
/// - `rem` is relative to the document's font size. `base_size` is that size
///   in CSS, the brand's `typography.base.size`; without one, or when it is
///   not a length, `rem` becomes `em`.
pub fn typst_length(css: &str, base_size: Option<&str>) -> Option<String> {
    let (value, unit) = typst_length_parts(css, base_size)?;
    // Rounding keeps float noise (`13.200000000000001pt`) out of the source.
    let value = (value * 1e4).round() / 1e4;
    Some(format!("{value}{unit}"))
}

fn typst_length_parts(css: &str, base_size: Option<&str>) -> Option<(f64, &'static str)> {
    let css = css.trim();
    let digits = css.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let value: f64 = digits.parse().ok()?;
    Some(match css[digits.len()..].to_ascii_lowercase().as_str() {
        "" if value == 0.0 => (0.0, "pt"),
        "pt" => (value, "pt"),
        "px" => (value * 0.75, "pt"),
        "pc" => (value * 12.0, "pt"),
        "in" => (value, "in"),
        "cm" => (value, "cm"),
        "mm" => (value, "mm"),
        "em" => (value, "em"),
        "%" => (value / 100.0, "em"),
        "rem" => match base_size.and_then(|base| typst_length_parts(base, None)) {
            Some((base, unit)) => (value * base, unit),
            None => (value, "em"),
        },
        _ => return None,
    })
}
