/*
 * css_refs.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Find the local files a stylesheet refers to.
 */

//! Local file references in a stylesheet: `url(...)` targets and
//! `@import` targets that name a file next to the stylesheet rather than a
//! URL, a data URI, or a root-absolute path.
//!
//! Used by [`crate::dependency::store_html_dependencies`] to copy the
//! fonts and images an HTML dependency's stylesheet needs (issue #1412).
//! It reads the stylesheet file being copied, never rendered HTML. Quarto 1
//! does the same scan at copy time (`processCssFile` in
//! `src/command/render/pandoc-dependencies-html.ts`); its user-stylesheet
//! counterpart (`bd-dxp854dw`) is the intended second consumer.

/// One local reference found in a stylesheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CssReference {
    /// The reference as written, without any `?query` or `#fragment`
    /// suffix (`font.eot?#iefix` → `font.eot`).
    pub target: String,
    /// `@import` of another stylesheet, which must be scanned in turn.
    pub is_import: bool,
    /// For a `url()` inside an `@font-face` rule's `src` descriptor, the
    /// index of that rule (0-based, in source order). The targets of one
    /// rule's `src` are a fallback list — the browser uses the first that
    /// loads — so only a rule with *no* existing target is a problem.
    pub font_face: Option<usize>,
}

use std::sync::LazyLock;

use regex::Regex;

/// `@import "x.css"`, `@import 'x.css'`, `@import url(x.css)` (any quoting).
static IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)@import\s+(?:url\(\s*(?:"([^"]*)"|'([^']*)'|([^)"'\s]*))\s*\)|"([^"]*)"|'([^']*)')"#,
    )
    .expect("valid regex")
});

/// `url(x)`, `url("x")`, `url('x')`.
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)url\(\s*(?:"([^"]*)"|'([^']*)'|([^)"'\s]*))\s*\)"#).expect("valid regex")
});

static FONT_FACE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)@font-face\s*\{").expect("valid regex"));

/// A `src` descriptor at the start of a declaration inside a rule body.
static SRC_DESCRIPTOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[;{\s])src\s*:").expect("valid regex"));

/// A URL scheme (`data:`, `https:`, …).
static SCHEME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.\-]*:").expect("valid regex"));

/// The local file references in `css`, in source order, each distinct
/// reference once.
pub fn local_references(css: &str) -> Vec<CssReference> {
    let css = blank_comments(css);
    let src_spans = font_face_src_spans(&css);

    // (byte offset, raw target, is_import)
    let mut found: Vec<(usize, String, bool)> = Vec::new();
    let mut import_spans: Vec<(usize, usize)> = Vec::new();
    for caps in IMPORT.captures_iter(&css) {
        let whole = caps.get(0).expect("match");
        import_spans.push((whole.start(), whole.end()));
        if let Some(target) = (1..=5).find_map(|i| caps.get(i)) {
            found.push((whole.start(), target.as_str().to_string(), true));
        }
    }
    for caps in URL.captures_iter(&css) {
        let whole = caps.get(0).expect("match");
        if import_spans
            .iter()
            .any(|&(s, e)| whole.start() >= s && whole.start() < e)
        {
            continue;
        }
        if let Some(target) = (1..=3).find_map(|i| caps.get(i)) {
            found.push((whole.start(), target.as_str().to_string(), false));
        }
    }
    found.sort_by_key(|(offset, _, _)| *offset);

    let mut references: Vec<CssReference> = Vec::new();
    for (offset, raw, is_import) in found {
        let Some(target) = local_target(&raw) else {
            continue;
        };
        let font_face = if is_import {
            None
        } else {
            src_spans
                .iter()
                .find(|&&(s, e, _)| offset >= s && offset < e)
                .map(|&(_, _, rule)| rule)
        };
        let reference = CssReference {
            target,
            is_import,
            font_face,
        };
        if !references.contains(&reference) {
            references.push(reference);
        }
    }
    references
}

/// `raw` without its `?query`/`#fragment`, if it names a local file
/// relative to the stylesheet: not empty, no scheme, not `//host`, not
/// fragment-only, not root-absolute.
fn local_target(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with('/') || raw.starts_with('#') || SCHEME.is_match(raw) {
        return None;
    }
    let end = raw.find(['?', '#']).unwrap_or(raw.len());
    let target = &raw[..end];
    (!target.is_empty()).then(|| target.to_string())
}

/// `css` with every `/* ... */` comment replaced by spaces of the same byte
/// length, so offsets stay valid. Comment markers inside strings are kept.
fn blank_comments(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == b'\\' {
                    i += 1;
                } else if b == q {
                    quote = None;
                }
                i += 1;
            }
            None if b == b'"' || b == b'\'' => {
                quote = Some(b);
                i += 1;
            }
            None if b == b'/' && bytes.get(i + 1) == Some(&b'*') => {
                let end = css[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |e| i + 2 + e + 2);
                // Every byte of the comment becomes a space, including all
                // bytes of any multi-byte character, so the result stays
                // valid UTF-8.
                out[i..end].fill(b' ');
                i = end;
            }
            None => i += 1,
        }
    }
    String::from_utf8(out).expect("blanked comments are ASCII spaces")
}

/// `(start, end, rule index)` for the value of every `src` descriptor of
/// every `@font-face` rule.
fn font_face_src_spans(css: &str) -> Vec<(usize, usize, usize)> {
    let mut spans = Vec::new();
    for (rule, m) in FONT_FACE.find_iter(css).enumerate() {
        let body_start = m.end();
        let body_end = css[body_start..]
            .find('}')
            .map_or(css.len(), |e| body_start + e);
        let body = &css[body_start..body_end];
        for src in SRC_DESCRIPTOR.find_iter(body) {
            let value_start = body_start + src.end();
            let value_end = css[value_start..body_end]
                .find(';')
                .map_or(body_end, |e| value_start + e);
            spans.push((value_start, value_end, rule));
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(target: &str) -> CssReference {
        CssReference {
            target: target.to_string(),
            is_import: false,
            font_face: None,
        }
    }

    fn import(target: &str) -> CssReference {
        CssReference {
            is_import: true,
            ..url(target)
        }
    }

    fn font(target: &str, rule: usize) -> CssReference {
        CssReference {
            font_face: Some(rule),
            ..url(target)
        }
    }

    #[test]
    fn finds_quoted_and_unquoted_url_targets() {
        let css = r#"
            a { background: url(img/a.png); }
            b { background: url("img/b.png"); }
            c { background: url( 'img/c.png' ); }
        "#;
        assert_eq!(
            local_references(css),
            vec![url("img/a.png"), url("img/b.png"), url("img/c.png")]
        );
    }

    #[test]
    fn finds_import_targets_in_both_forms() {
        let css = r#"
            @import "base.css";
            @import url(theme/dark.css) screen;
            @import 'print.css' print;
        "#;
        assert_eq!(
            local_references(css),
            vec![
                import("base.css"),
                import("theme/dark.css"),
                import("print.css")
            ]
        );
    }

    #[test]
    fn strips_query_and_fragment() {
        let css = r#"a { background: url(a.svg#icon); } b { background: url("b.eot?#iefix"); }"#;
        assert_eq!(local_references(css), vec![url("a.svg"), url("b.eot")]);
    }

    #[test]
    fn ignores_non_local_targets() {
        let css = r#"
            a { background: url(data:image/png;base64,AAAA); }
            b { background: url("https://example.com/x.png"); }
            c { background: url(//cdn.example.com/x.png); }
            d { fill: url(#gradient); }
            e { background: url(/site/x.png); }
            f { background: url(""); }
            @import "http://example.com/x.css";
        "#;
        assert_eq!(local_references(css), vec![]);
    }

    #[test]
    fn ignores_references_inside_comments() {
        let css = "/* url(old.png) @import 'old.css'; */ a { background: url(new.png); }";
        assert_eq!(local_references(css), vec![url("new.png")]);
    }

    #[test]
    fn reports_each_distinct_reference_once() {
        let css = "a { background: url(x.png); } b { background: url('x.png'); }";
        assert_eq!(local_references(css), vec![url("x.png")]);
    }

    #[test]
    fn groups_font_face_src_targets_by_rule() {
        let css = r#"
            @font-face {
              font-family: "A";
              src: url(a.eot);
              src: url(a.eot?#iefix) format("embedded-opentype"),
                   url(a.woff2) format("woff2");
            }
            body { background: url(bg.png); }
            @font-face {
              font-family: "B";
              src: local("B"), url(fonts/b.woff2) format("woff2");
            }
        "#;
        assert_eq!(
            local_references(css),
            vec![
                font("a.eot", 0),
                font("a.woff2", 0),
                url("bg.png"),
                font("fonts/b.woff2", 1),
            ]
        );
    }

    /// A `url()` in an `@font-face` rule outside `src` (rare, but legal for
    /// unknown descriptors) is not part of the fallback list.
    #[test]
    fn font_face_url_outside_src_is_not_grouped() {
        let css = r#"@font-face { font-family: "A"; x-icon: url(i.png); src: url(a.woff2); }"#;
        assert_eq!(
            local_references(css),
            vec![url("i.png"), font("a.woff2", 0)]
        );
    }
}
