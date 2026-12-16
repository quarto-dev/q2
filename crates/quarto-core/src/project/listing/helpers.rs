/*
 * project/listing/helpers.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! Pre-rendered helper strings for listing items.
//!
//! doctemplate has no function-call surface, so the per-item
//! TemplateValue::Map carries a handful of pre-rendered HTML
//! strings the templates can splice with `$item.<helper>$`.
//! These replace Q1's `listing.utilities.*` calls.
//!
//! All helpers return strings (possibly empty) — never `None`. The
//! template uses `$if(<helper>)$` to decide whether to emit
//! surrounding markup; an empty string is falsy and skips the
//! surrounding block.

use base64::Engine;

use quarto_pandoc_types::inline::{
    Cite, Code, Emph, Highlight, Inline, Inlines, Insert, Link, Quoted, SmallCaps, Span, Str,
    Strikeout, Strong, Subscript, Superscript, Underline,
};
use quarto_pandoc_types::inlines_to_plain_text;
use quarto_source_map::{By, SourceInfo};

use super::config::{ColumnType, Listing, ListingType};
use super::item::ListingItem;
use super::placeholders;
use crate::dates::parse_date;

/// Build the `<img>` HTML string for a listing item, or an empty
/// string when no image was discovered. No `srcset`, no responsive
/// sizing — Q1 produces the same shape for static `image:` values.
///
/// Mirrors Q1's `utilities.img` (`website-listing-template.ts`): the
/// listing's `image-height` becomes an inline `style="height: …;"`,
/// and grid items add `card-img` (`item-grid.ejs.md`). Without the
/// height a large image renders at full size (GH #1155).
///
/// The template emits this verbatim (e.g. inside a `<a>` thumbnail
/// wrapper) so the markup must already be self-contained HTML.
pub fn image_html(item: &ListingItem, listing: &Listing, host_dir: &str) -> String {
    let Some(src) = item.image.as_deref() else {
        return String::new();
    };
    // `item.image` is project-relative after hydration's rebase
    // (bd-qv2lsab0); the emitted src must resolve from the host
    // page. Remote/absolute forms pass through.
    let src = host_relative_url(src, host_dir);
    let src = src.as_str();
    let alt = item
        .image_alt
        .as_deref()
        .unwrap_or("")
        .replace('"', "&quot;");
    let lazy = item
        .image_lazy_loading
        .unwrap_or_else(|| listing.image_lazy_loading.unwrap_or(true));
    let lazy_attr = if lazy { r#" loading="lazy""# } else { "" };
    let class = if listing.kind == ListingType::Grid {
        "thumbnail-image card-img"
    } else {
        "thumbnail-image"
    };
    format!(
        r#"<img src="{}" class="{}"{} alt="{}"{}>"#,
        escape_attr(src),
        class,
        image_height_style(listing.image_height.as_deref()),
        alt,
        lazy_attr
    )
}

/// The inline ` style="height: …;"` attribute (leading space
/// included) for a listing's `image-height`, or an empty string when
/// unset. Shared by the item `<img>`, the empty placeholder div, and
/// the L7-substituted `<img>` so all three size alike, as in Q1.
pub(crate) fn image_height_style(height: Option<&str>) -> String {
    match height.map(str::trim).filter(|h| !h.is_empty()) {
        Some(h) => format!(r#" style="height: {};""#, escape_attr(h)),
        None => String::new(),
    }
}

/// The empty-thumbnail placeholder div for an item with no image —
/// Q1's `emptyDiv(height)` (`website-listing-read.ts`).
pub fn image_placeholder_html(listing: &Listing) -> String {
    format!(
        r#"<div class="listing-item-img-placeholder card-img-top"{}>&nbsp;</div>"#,
        image_height_style(listing.image_height.as_deref())
    )
}

/// Convert a project-relative URL to a host-page-relative one.
/// `host_dir` is the host page's project-relative directory
/// (empty at the project root). Walks up out of the host dir with
/// `..` segments when the target is not beneath it. Remote URLs and
/// `data:` URIs pass through unchanged. A leading `/` is
/// site-root-relative — the same project-relative path (decision 4
/// of bd-root-relative-paths-design-fc5pvkcv; bd-epk8cmdl) — so it
/// relativizes like the bare form.
pub(crate) fn host_relative_url(project_relative: &str, host_dir: &str) -> String {
    if quarto_util::is_external_url(project_relative) {
        return project_relative.to_string();
    }
    // Dropping empty segments also strips the site-root `/`.
    let target_segs: Vec<&str> = project_relative
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if host_dir.is_empty() {
        return target_segs.join("/");
    }
    let host_segs: Vec<&str> = host_dir.split('/').filter(|s| !s.is_empty()).collect();
    let common = host_segs
        .iter()
        .zip(target_segs.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<&str> = std::iter::repeat_n("..", host_segs.len() - common).collect();
    out.extend(&target_segs[common..]);
    out.join("/")
}

/// True for src values that name somewhere outside the project tree:
/// remote URLs, protocol-relative URLs, and `data:` URIs — the
/// workspace's one classifier, [`quarto_util::is_external_url`].
///
/// A leading `/` is **not** external: in URL space it means the site
/// root, i.e. the same project-relative path as the bare form, for an
/// image `src` exactly as for a record's `path:` (decision 4 of
/// bd-root-relative-paths-design-fc5pvkcv; bd-epk8cmdl). The hydration
/// rebase, host-relativization, and the copy-intent registration all
/// share this predicate so they agree on what "local" means
/// (bd-qv2lsab0).
pub(crate) fn is_remote_src(src: &str) -> bool {
    quarto_util::is_external_url(src)
}

/// Build the per-item `data-*` attributes the client-side list reads
/// — Q1's `utilities.metadataAttrs` (`website-listing-template.ts`):
///
/// - `data-index` — the item's position, List.js's "default order"
///   sort key;
/// - `data-categories` — the categories joined with `,` and encoded
///   with Q1's `b64EncodeUnicode`, which `quarto-listing.js`'s
///   category filter decodes (omitted when the item has none);
/// - `data-listing-<field>-sort` — for each date / number / minutes
///   typed field (`listing.field_types`) the item has a value for, a
///   value that sorts correctly as text: epoch milliseconds for dates,
///   the number otherwise. Values that don't parse are left out.
///
/// The string is attribute syntax shared by HTML and qmd, so the
/// built-in item templates splice it into the item div's `{…}`
/// (`listjs` emits the List.js `valueNames` that read it back). Every
/// value is base64 or a number, so none needs escaping.
pub fn metadata_attrs(item: &ListingItem, item_index: usize, listing: &Listing) -> String {
    let mut parts = vec![format!(r#"data-index="{item_index}""#)];
    if !item.categories.is_empty() {
        parts.push(format!(
            r#"data-categories="{}""#,
            b64_encode_unicode(&item.categories.join(","))
        ));
    }
    for (field, ty) in &listing.field_types {
        let is_attr_safe = field
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !is_attr_safe {
            continue;
        }
        if let Some(value) = sort_value(item, field, *ty) {
            parts.push(format!(r#"data-{}="{value}""#, sort_attr_name(field)));
        }
    }
    parts.join(" ")
}

/// The List.js value name (and, prefixed with `data-`, the item
/// attribute) carrying `field`'s sortable value — Q1's
/// `sortAttrValue`.
pub fn sort_attr_name(field: &str) -> String {
    format!("listing-{field}-sort")
}

/// A typed field's value in a form that sorts correctly as text (Q1
/// `resolveItemForTemplate`): epoch milliseconds for dates, the number
/// for number / minutes. `None` for string-typed fields, absent
/// values, and values that don't parse as the declared type.
fn sort_value(item: &ListingItem, field: &str, ty: ColumnType) -> Option<String> {
    let raw: Option<String> = match field {
        "date" => item.date.clone(),
        "date-modified" | "file-modified" => item.date_modified.clone(),
        "reading-time" => item.reading_time_minutes.map(|n| n.to_string()),
        "word-count" => item.word_count.map(|n| n.to_string()),
        _ => item.extra.get(field).and_then(|v| v.as_plain_text()),
    };
    let raw = raw?;
    match ty {
        ColumnType::Date => parse_date(&raw).map(|d| d.unix_millis().to_string()),
        ColumnType::Number | ColumnType::Minutes => {
            let n: f64 = raw.trim().parse().ok().filter(|n: &f64| n.is_finite())?;
            Some(n.to_string())
        }
        ColumnType::String => None,
    }
}

/// Build the description envelope's begin marker for an item.
///
/// L3 emits this just before the L1 fallback `$description$` block
/// in the listing item template; L7's post-render upgrade scans
/// for the begin/end pair and substitutes the engine-rendered first
/// paragraph between them when available, or strips just the
/// markers (keeping the L1 fallback) when not. Both states render
/// correctly — see the L1 safeguard contract.
pub fn description_placeholder_begin(item: &ListingItem, listing: &Listing) -> String {
    placeholders::description_placeholder_begin(
        listing.max_description_length,
        item.target.output_href().unwrap_or(""),
        item.target.source_path(),
    )
}

/// Build the description envelope's end marker. Token-only; paired
/// with the begin marker via the L7 regex.
pub fn description_placeholder_end() -> String {
    placeholders::description_placeholder_end()
}

/// Build the image envelope's begin marker for an item.
///
/// `idx` is the item's index in the listing (used by Q1's interactive
/// JS for stable per-item ids; carried verbatim through the marker).
///
/// The marker carries the listing's configured `image-placeholder:`
/// URL base64-encoded with [`base64::engine::general_purpose::URL_SAFE_NO_PAD`].
/// Empty when the listing has no `image-placeholder:` set; the L7
/// substitution then falls through to the empty-div placeholder.
/// Embedding it here means L7 doesn't have to walk source profiles
/// to find listing config at substitution time — see plan
/// §"Architecture: image-placeholder cascade in detail".
///
/// `attrs` follows Q1's emission shape
/// `progressive=false, height=<image-height>, lazy=true`. The height
/// reaches the substituted `<img>` (GH #1155); wiring
/// `listing.image_lazy_loading` through is a follow-up. `]` and `,`
/// would break the marker's attrs grammar, so they are dropped from
/// the height (no CSS length needs them).
pub fn image_placeholder_begin(item: &ListingItem, listing: &Listing, idx: usize) -> String {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let height: String = listing
        .image_height
        .as_deref()
        .unwrap_or("")
        .chars()
        .filter(|c| !matches!(c, ']' | ','))
        .collect();
    let attrs = format!("progressive=false, height={}, lazy=true", height.trim());
    let b64_default = listing
        .image_placeholder
        .as_deref()
        .map(|url| URL_SAFE_NO_PAD.encode(url.as_bytes()))
        .unwrap_or_default();
    placeholders::image_placeholder_begin(
        &listing.id,
        idx,
        item.target.output_href().unwrap_or(""),
        &attrs,
        &b64_default,
    )
}

/// Build the image envelope's end marker. Token-only; paired with
/// the begin marker via the L7 regex.
pub fn image_placeholder_end() -> String {
    placeholders::image_placeholder_end()
}

/// Build the per-item categories chip block. Empty when the item has
/// no categories (the template's `$if(category-html)$` guard skips
/// the surrounding markup).
///
/// Mirrors Q1's `item-default.ejs.md` per-item category emission
/// (lines 67–73): a wrapping `<div class="listing-categories">` and
/// one `<div class="listing-category">` per category, each with an
/// `onclick` that calls `window.quartoListingCategory(<b64>)`.
///
/// The `<b64>` argument matches Q1's `b64EncodeUnicode`
/// (`btoa(encodeURIComponent(s))`) so the vendored
/// `quarto-listing.js` decoder (`decodeURIComponent(atob(b64))`)
/// round-trips correctly for non-ASCII categories. See `bd-754f` for
/// the planned review of this scheme.
pub fn category_html(item: &ListingItem) -> String {
    if item.categories.is_empty() {
        return String::new();
    }
    let mut s = String::from(r#"<div class="listing-categories">"#);
    for cat in &item.categories {
        let b64 = b64_encode_unicode(cat);
        s.push_str(&format!(
            r#"<div class="listing-category" onclick="window.quartoListingCategory('{}'); return false;">{}</div>"#,
            escape_attr(&b64),
            html_escape_text(cat),
        ));
    }
    s.push_str("</div>");
    s
}

/// Mirror Q1's `b64EncodeUnicode` from `core/base64.ts`:
/// `btoa(encodeURIComponent(s))`. The vendored `quarto-listing.js`
/// decodes with `decodeURIComponent(atob(b64))`, so the Rust side
/// must percent-encode UTF-8 before base64-encoding.
fn b64_encode_unicode(s: &str) -> String {
    let percent = encode_uri_component(s);
    base64::engine::general_purpose::STANDARD.encode(percent.as_bytes())
}

/// JavaScript-compatible `encodeURIComponent`. Encodes every UTF-8
/// byte as `%XX` except the unreserved set:
/// `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.as_bytes() {
        let b = *byte;
        let unreserved = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if unreserved {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub(crate) fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Escape text content for HTML. We don't strictly need `"` / `'`
/// escaping in PCDATA, but escaping them too keeps the output safe
/// inside ambiguous contexts (e.g. when the text is later embedded
/// in attributes by a Lua filter).
fn html_escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Q1-parity word-boundary truncation: a direct port of quarto-cli's
/// `truncateText(s, n, "space")` (`src/core/text.ts`). Single source
/// of truth for every listing-side truncation — the derived-
/// description reader, the feed reader, and explicit-description
/// records all delegate here so their cut points can never diverge
/// (bd-listing-ellipsis-no-matching-l963osy1).
///
/// Semantics, all Q1-observable and kept exactly:
/// - A string of *fewer* than `max` chars is returned unchanged. A
///   string of exactly `max` chars IS truncated (Q1's `trimLength`
///   compares with strict `<`). That holds for explicit
///   descriptions; the first-paragraph readers (preview and feed)
///   keep exactly-`max` text whole before calling here, matching
///   Q1's `truncateNode` (GH #1068).
/// - Truncation takes the first `max` chars, drops one more (Q1's
///   `trimAtSpace` shortens before searching), cuts at the last
///   `' '` when its index is > 0 (a space at index 0 is not a
///   boundary; no space at all → hard cut), strips one trailing
///   `,` / `/` / `:`, and appends `…`.
/// - `max == 0` returns the string unchanged (callers treat 0 as
///   "truncation disabled"; this makes the helper safe either way).
///
/// Deliberate divergence: positions count Rust `char`s where JS
/// counts UTF-16 code units, so cut points differ on non-BMP input
/// (and a surrogate pair can never be split).
pub(crate) fn truncate_text_at_space(s: &str, max: usize) -> String {
    if max == 0 || s.chars().count() < max {
        return s.to_string();
    }
    // First `max` chars minus one. `char_indices` boundaries make
    // the byte slice safe for any multi-byte content; the guard
    // above ensures the char at position `max - 1` exists.
    let end = s
        .char_indices()
        .nth(max - 1)
        .map_or(s.len(), |(byte_idx, _)| byte_idx);
    let window: &str = &s[..end];
    // Q1's `trimSpace`: cut at the last space only when its index
    // is > 0. A space is ASCII, so byte index 0 ⇔ char index 0 and
    // slicing at it is always char-boundary-safe.
    let cut: &str = match window.rfind(' ') {
        Some(idx) if idx > 0 => &window[..idx],
        _ => window,
    };
    // Q1's `trimEnd`: strip one trailing `,` / `/` / `:` (ASCII,
    // so the one-byte slice is safe).
    let trimmed = match cut.chars().last() {
        Some(',' | '/' | ':') => &cut[..cut.len() - 1],
        _ => cut,
    };
    format!("{trimmed}…")
}

/// [`truncate_text_at_space`] for markdown prose kept as inlines
/// (bd-8a9eum6p, plan D7).
///
/// The cut point comes from the string algorithm applied to the
/// plain-text projection, so a description with no markup truncates
/// exactly as before. The inlines are then cut after that many
/// plain-text characters, keeping every wrapper (emphasis, code, ...)
/// that starts before the cut, and `…` is appended. Text inside `Str`
/// and `Code` may be cut mid-run; `Math` and `Image` are kept whole or
/// not at all, since half a formula or half an alt text is not
/// meaningful — so a cut that lands in one ends slightly early.
pub(crate) fn truncate_inlines_at_space(inlines: &[Inline], max: usize) -> Inlines {
    let plain = inlines_to_plain_text(inlines);
    if max == 0 || plain.chars().count() < max {
        return inlines.to_vec();
    }
    // `truncate_text_at_space` always appends exactly one `…`.
    let keep = truncate_text_at_space(&plain, max).chars().count() - 1;
    let mut budget = keep;
    let mut out = take_plain_prefix(inlines, &mut budget);
    out.push(Inline::Str(Str {
        text: "…".to_string(),
        source_info: SourceInfo::generated(By::unknown()),
    }));
    out
}

/// The longest prefix of `inlines` whose plain-text projection (as
/// [`inlines_to_plain_text`] computes it) is at most `budget` chars;
/// decrements `budget` by what it kept.
///
/// Exhaustive on purpose, like `strip_links_and_notes`: each variant's
/// contribution here must agree with `inlines_to_plain_text`.
fn take_plain_prefix(inlines: &[Inline], budget: &mut usize) -> Inlines {
    /// Keep at most `budget` chars of `text`.
    fn cut(text: &str, budget: &mut usize) -> String {
        let n = text.chars().count();
        if n <= *budget {
            *budget -= n;
            text.to_string()
        } else {
            let kept = text.chars().take(*budget).collect();
            *budget = 0;
            kept
        }
    }
    /// Keep `inline` whole if its `n` chars fit, else stop here.
    fn whole(inline: &Inline, n: usize, budget: &mut usize, out: &mut Inlines) {
        if n <= *budget {
            *budget -= n;
            out.push(inline.clone());
        } else {
            *budget = 0;
        }
    }
    macro_rules! container {
        ($out:ident, $variant:ident, $node:ident, $budget:ident) => {
            $out.push(Inline::$variant(
                $variant {
                    content: take_plain_prefix(&$node.content, $budget),
                    ..$variant::clone($node)
                }
                .into(),
            ))
        };
    }
    let mut out = Inlines::new();
    for inline in inlines {
        if *budget == 0 {
            break;
        }
        match inline {
            Inline::Str(s) => out.push(Inline::Str(Str {
                text: cut(&s.text, budget),
                ..s.clone()
            })),
            Inline::Code(c) => out.push(Inline::Code(Box::new(Code {
                text: cut(&c.text, budget),
                ..Code::clone(c)
            }))),
            Inline::Space(_) | Inline::SoftBreak(_) | Inline::LineBreak(_) => {
                whole(inline, 1, budget, &mut out)
            }
            Inline::Math(m) => whole(inline, m.text.chars().count(), budget, &mut out),
            Inline::Image(i) => whole(
                inline,
                inlines_to_plain_text(&i.content).chars().count(),
                budget,
                &mut out,
            ),
            Inline::Emph(e) => container!(out, Emph, e, budget),
            Inline::Underline(u) => container!(out, Underline, u, budget),
            Inline::Strong(s) => container!(out, Strong, s, budget),
            Inline::Strikeout(s) => container!(out, Strikeout, s, budget),
            Inline::Superscript(s) => container!(out, Superscript, s, budget),
            Inline::Subscript(s) => container!(out, Subscript, s, budget),
            Inline::SmallCaps(s) => container!(out, SmallCaps, s, budget),
            Inline::Quoted(q) => container!(out, Quoted, q, budget),
            Inline::Cite(c) => container!(out, Cite, c, budget),
            Inline::Link(l) => container!(out, Link, l, budget),
            Inline::Span(s) => container!(out, Span, s, budget),
            Inline::Insert(i) => container!(out, Insert, i, budget),
            Inline::Highlight(h) => container!(out, Highlight, h, budget),
            // No plain text: kept when they come before the cut.
            Inline::Note(_)
            | Inline::NoteReference(_)
            | Inline::RawInline(_)
            | Inline::Shortcode(_)
            | Inline::Attr(_)
            | Inline::Delete(_)
            | Inline::EditComment(_)
            | Inline::Custom(_) => out.push(inline.clone()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_inlines(md: &str) -> Inlines {
        let mut sink = std::io::sink();
        let (doc, _, _) =
            pampa::readers::qmd::read(md.as_bytes(), false, "t.qmd", &mut sink, true, None)
                .expect("parse");
        match doc.blocks.as_slice() {
            [quarto_pandoc_types::block::Block::Paragraph(p)] => p.content.clone(),
            other => panic!("not one paragraph: {other:?}"),
        }
    }

    // D7: on text without markup the inline cut is the string cut.
    #[test]
    fn truncate_inlines_matches_string_cut_on_plain_text() {
        let samples = [
            "The quick brown fox jumps over the lazy dog.",
            "Short.",
            "Alpha, beta: gamma/delta epsilon zeta eta theta",
            "Supercalifragilisticexpialidocious and more",
        ];
        for text in samples {
            let inlines = quarto_pandoc_types::inline::split_string_to_inlines(text);
            for max in [0, 1, 5, 10, 17, 20, 30, 200] {
                assert_eq!(
                    inlines_to_plain_text(&truncate_inlines_at_space(&inlines, max)),
                    truncate_text_at_space(text, max),
                    "`{text}` at {max}"
                );
            }
        }
    }

    #[test]
    fn truncate_inlines_keeps_markup_before_the_cut() {
        let inlines = parse_inlines("The *quick brown* fox `jumps_over` the lazy dog.");
        let cut = truncate_inlines_at_space(&inlines, 20);
        assert_eq!(inlines_to_plain_text(&cut), "The quick brown…");
        assert!(
            cut.iter().any(|i| matches!(i, Inline::Emph(e)
                if inlines_to_plain_text(&e.content) == "quick brown")),
            "{cut:?}"
        );
        // A cut inside a code span (at a space in its text) keeps the
        // code span, shortened.
        let inlines = parse_inlines("Run `cargo xtask verify now` today");
        let cut = truncate_inlines_at_space(&inlines, 20);
        assert_eq!(inlines_to_plain_text(&cut), "Run cargo xtask…");
        assert!(
            cut.iter()
                .any(|i| matches!(i, Inline::Code(c) if c.text == "cargo xtask")),
            "{cut:?}"
        );
    }

    #[test]
    fn truncate_inlines_never_splits_math() {
        let inlines = parse_inlines("See $a+b+c+d+e$ here");
        let cut = truncate_inlines_at_space(&inlines, 10);
        assert!(
            !cut.iter().any(|i| matches!(i, Inline::Math(_))),
            "math that does not fit is dropped whole: {cut:?}"
        );
        assert!(inlines_to_plain_text(&cut).ends_with('…'));
    }
    use crate::project::listing::config::{Listing, ListingType};
    use crate::project::listing::item::{ItemOrigin, ItemTarget, ListingItem};
    use std::collections::BTreeMap;

    fn make_item_with_image(image: Option<&str>) -> ListingItem {
        ListingItem {
            description_source: crate::project::listing::FieldSource::Absent,
            image_source: crate::project::listing::FieldSource::Absent,
            title: crate::document_profile::text("Title"),
            subtitle: None,
            description: None,
            author: None,
            authors: vec![],
            date: None,
            date_modified: None,
            categories: vec![],
            image: image.map(String::from),
            image_alt: None,
            image_lazy_loading: None,
            reading_time_minutes: None,
            word_count: None,
            order: None,
            target: ItemTarget::document("posts/foo.qmd", "posts/foo.html"),
            origin: ItemOrigin::Document,
            extra: BTreeMap::new(),
        }
    }

    fn make_listing() -> Listing {
        Listing {
            id: "listing-1".to_string(),
            kind: ListingType::Default,
            max_description_length: 175,
            ..Listing::default()
        }
    }

    #[test]
    fn image_html_when_image_present() {
        let item = make_item_with_image(Some("img.png"));
        let html = image_html(&item, &make_listing(), "");
        assert!(html.contains(r#"src="img.png""#));
        assert!(html.contains(r#"class="thumbnail-image""#));
        assert!(html.contains(r#"loading="lazy""#));
    }

    #[test]
    fn image_html_grid_carries_height_style_and_card_img() {
        // Q1's grid `<img>`: `class="thumbnail-image card-img"` plus an
        // inline `style="height: <image-height>;"` (GH #1155).
        let item = make_item_with_image(Some("img.png"));
        let mut listing = make_listing();
        listing.kind = ListingType::Grid;
        listing.image_height = Some("150px".to_string());
        let html = image_html(&item, &listing, "");
        assert!(
            html.contains(r#"class="thumbnail-image card-img""#),
            "got: {html}"
        );
        assert!(html.contains(r#"style="height: 150px;""#), "got: {html}");
    }

    #[test]
    fn image_html_default_type_has_no_card_img_and_style_only_when_set() {
        let item = make_item_with_image(Some("img.png"));
        let mut listing = make_listing();
        let html = image_html(&item, &listing, "");
        assert!(!html.contains("card-img"), "got: {html}");
        assert!(!html.contains("style="), "got: {html}");
        listing.image_height = Some("80px".to_string());
        let html = image_html(&item, &listing, "");
        assert!(html.contains(r#"style="height: 80px;""#), "got: {html}");
    }

    #[test]
    fn image_placeholder_html_carries_height_style() {
        let mut listing = make_listing();
        assert_eq!(
            image_placeholder_html(&listing),
            r#"<div class="listing-item-img-placeholder card-img-top">&nbsp;</div>"#
        );
        listing.image_height = Some("150px".to_string());
        assert_eq!(
            image_placeholder_html(&listing),
            r#"<div class="listing-item-img-placeholder card-img-top" style="height: 150px;">&nbsp;</div>"#
        );
    }

    #[test]
    fn image_placeholder_begin_carries_image_height() {
        let item = make_item_with_image(None);
        let mut listing = make_listing();
        listing.image_height = Some("150px".to_string());
        let comment = image_placeholder_begin(&item, &listing, 4);
        assert!(
            comment.contains("[progressive=false, height=150px, lazy=true]"),
            "got: {comment}"
        );
    }

    #[test]
    fn image_html_empty_when_no_image() {
        let item = make_item_with_image(None);
        assert_eq!(image_html(&item, &make_listing(), ""), "");
    }

    #[test]
    fn image_html_escapes_attribute_chars() {
        let mut item = make_item_with_image(Some("a&b.png"));
        item.image_alt = Some(r#"some "alt" text"#.to_string());
        let html = image_html(&item, &make_listing(), "");
        assert!(html.contains(r#"src="a&amp;b.png""#));
        assert!(html.contains(r#"alt="some &quot;alt&quot; text""#));
    }

    #[test]
    fn image_html_relativizes_against_host_dir() {
        // Project-relative image, host inside the same dir → bare name.
        let item = make_item_with_image(Some("posts/cover.png"));
        let html = image_html(&item, &make_listing(), "posts");
        assert!(html.contains(r#"src="cover.png""#), "got: {html}");
        // Host at project root → project-relative passes through.
        let html = image_html(&item, &make_listing(), "");
        assert!(html.contains(r#"src="posts/cover.png""#), "got: {html}");
    }

    #[test]
    fn host_relative_url_walks_up_with_dotdot() {
        assert_eq!(
            host_relative_url("shared/x.png", "posts"),
            "../shared/x.png"
        );
        assert_eq!(host_relative_url("posts/a/x.png", "posts/b"), "../a/x.png");
        assert_eq!(
            host_relative_url("https://example.com/x.png", "posts"),
            "https://example.com/x.png"
        );
        // A leading `/` is the site root: relativized like the bare form.
        assert_eq!(host_relative_url("/abs.png", "posts"), "../abs.png");
        assert_eq!(host_relative_url("/abs.png", ""), "abs.png");
        assert_eq!(
            host_relative_url("data:image/png;base64,AAAA", "posts"),
            "data:image/png;base64,AAAA"
        );
    }

    /// A listing with the type defaults applied — the field types
    /// that decide which `data-listing-<field>-sort` attrs exist.
    fn hydrated_listing() -> Listing {
        let mut l = make_listing();
        crate::project::listing::config::apply_type_defaults(&mut l);
        l
    }

    #[test]
    fn metadata_attrs_includes_index() {
        let item = make_item_with_image(None);
        let attrs = metadata_attrs(&item, 7, &hydrated_listing());
        assert!(attrs.contains(r#"data-index="7""#), "{attrs}");
    }

    // bd-nbv80e33: quarto-listing.js reads the item's categories as
    // `decodeURIComponent(atob(value)).split(",")`, so the attr carries
    // Q1's `b64EncodeUnicode(categories.join(","))`.
    #[test]
    fn metadata_attrs_categories_are_b64_of_uri_encoded_join() {
        let mut item = make_item_with_image(None);
        item.categories = vec!["rust".to_string(), "café".to_string()];
        let attrs = metadata_attrs(&item, 0, &hydrated_listing());
        // btoa(encodeURIComponent("rust,café")) == btoa("rust%2Ccaf%C3%A9")
        assert!(
            attrs.contains(r#"data-categories="cnVzdCUyQ2NhZiVDMyVBOQ==""#),
            "{attrs}"
        );
    }

    #[test]
    fn metadata_attrs_omits_categories_when_absent() {
        let item = make_item_with_image(None);
        let attrs = metadata_attrs(&item, 0, &hydrated_listing());
        assert!(!attrs.contains("data-categories"), "{attrs}");
    }

    // Q1 `metadataAttrs`: every date/number/minutes-typed field the
    // item has carries a sortable value in `data-listing-<field>-sort`
    // — epoch milliseconds for dates, the number itself otherwise.
    #[test]
    fn metadata_attrs_carry_sort_values_for_typed_fields() {
        let mut item = make_item_with_image(None);
        item.date = Some("2026-01-02".to_string());
        item.date_modified = Some("2026-01-03T00:00:01Z".to_string());
        item.reading_time_minutes = Some(4);
        item.word_count = Some(812);
        let attrs = metadata_attrs(&item, 0, &hydrated_listing());
        assert!(
            attrs.contains(r#"data-listing-date-sort="1767312000000""#),
            "{attrs}"
        );
        assert!(
            attrs.contains(r#"data-listing-date-modified-sort="1767398401000""#),
            "{attrs}"
        );
        assert!(
            attrs.contains(r#"data-listing-file-modified-sort="1767398401000""#),
            "{attrs}"
        );
        assert!(
            attrs.contains(r#"data-listing-reading-time-sort="4""#),
            "{attrs}"
        );
        assert!(
            attrs.contains(r#"data-listing-word-count-sort="812""#),
            "{attrs}"
        );
    }

    #[test]
    fn metadata_attrs_skip_sort_values_the_item_lacks_or_cannot_parse() {
        let mut item = make_item_with_image(None);
        item.date = Some("someday".to_string());
        let attrs = metadata_attrs(&item, 0, &hydrated_listing());
        assert!(!attrs.contains("-sort="), "{attrs}");
    }

    // An author `field-types:` entry makes a custom field sortable;
    // a value that is not a number is skipped rather than emitted.
    #[test]
    fn metadata_attrs_sort_values_for_author_typed_custom_fields() {
        let mut listing = hydrated_listing();
        listing.field_types.insert(
            "rank".to_string(),
            crate::project::listing::config::ColumnType::Number,
        );
        listing.field_types.insert(
            "label".to_string(),
            crate::project::listing::config::ColumnType::Number,
        );
        let mut item = make_item_with_image(None);
        item.extra.insert(
            "rank".to_string(),
            quarto_pandoc_types::ConfigValue::new_string(
                "12",
                quarto_source_map::SourceInfo::for_test(),
            ),
        );
        item.extra.insert(
            "label".to_string(),
            quarto_pandoc_types::ConfigValue::new_string(
                "x\"y",
                quarto_source_map::SourceInfo::for_test(),
            ),
        );
        let attrs = metadata_attrs(&item, 0, &listing);
        assert!(attrs.contains(r#"data-listing-rank-sort="12""#), "{attrs}");
        assert!(!attrs.contains("data-listing-label-sort"), "{attrs}");
    }

    #[test]
    fn description_placeholder_begin_carries_max_len_source_and_href() {
        let item = make_item_with_image(None);
        let comment = description_placeholder_begin(&item, &make_listing());
        assert_eq!(
            comment,
            "<!-- desc-begin(5A0113B34292)[max=175][source=cG9zdHMvZm9vLnFtZA]:posts/foo.html -->"
        );
    }

    #[test]
    fn description_placeholder_end_is_token_only() {
        // No item / listing args: end marker is token-only.
        let comment = description_placeholder_end();
        assert_eq!(comment, "<!-- desc-end(5A0113B34292) -->");
    }

    #[test]
    fn image_placeholder_begin_emits_static_attrs_when_no_default() {
        let item = make_item_with_image(None);
        let listing = make_listing(); // image_placeholder: None
        let comment = image_placeholder_begin(&item, &listing, 4);
        // Verify the attrs string + listing-id + idx + href and that
        // the b64-default segment is empty.
        assert_eq!(
            comment,
            "<!-- img-begin(9CEB782EFEE6)[progressive=false, height=, lazy=true]:listing-1:4:posts/foo.html: -->"
        );
    }

    #[test]
    fn image_placeholder_begin_b64_encodes_listing_default_url() {
        use base64::Engine;
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let item = make_item_with_image(None);
        let mut listing = make_listing();
        listing.image_placeholder = Some("assets/site/default.png".to_string());
        let comment = image_placeholder_begin(&item, &listing, 0);
        let expected_b64 = URL_SAFE_NO_PAD.encode("assets/site/default.png".as_bytes());
        // The b64 of the URL must appear verbatim at the trailing
        // `:b64 -->` slot.
        let expected_suffix = format!(":{} -->", expected_b64);
        assert!(
            comment.ends_with(&expected_suffix),
            "expected marker to end with `{}`, got: {}",
            expected_suffix,
            comment
        );
    }

    #[test]
    fn image_placeholder_end_is_token_only() {
        let comment = image_placeholder_end();
        assert_eq!(comment, "<!-- img-end(9CEB782EFEE6) -->");
    }

    fn make_item_with_categories(categories: Vec<&str>) -> ListingItem {
        let mut item = make_item_with_image(None);
        item.categories = categories.into_iter().map(String::from).collect();
        item
    }

    // L5 plan §"Tests" #1
    #[test]
    fn category_html_empty_when_item_has_no_categories() {
        let item = make_item_with_image(None);
        assert_eq!(category_html(&item), "");
    }

    // L5 plan §"Tests" #2
    #[test]
    fn category_html_emits_one_div_per_category() {
        let item = make_item_with_categories(vec!["rust", "design"]);
        let html = category_html(&item);
        // Outer wrapper
        assert!(html.starts_with(r#"<div class="listing-categories">"#));
        assert!(html.ends_with("</div>"));
        // Two listing-category chips
        assert_eq!(html.matches(r#"<div class="listing-category""#).count(), 2);
        // Both display strings present
        assert!(html.contains(">rust<"));
        assert!(html.contains(">design<"));
    }

    // L5 plan §"Tests" #3 — Q1-compatible encoding round-trip
    // Q1's `b64EncodeUnicode` is `btoa(encodeURIComponent(s))`, decoded
    // by `decodeURIComponent(atob(b64))` in the vendored quarto-listing.js.
    #[test]
    fn category_html_b64_encodes_handler_arg() {
        // Non-ASCII: "café" -> encodeURIComponent -> "caf%C3%A9" -> btoa -> Y2FmJUMzJUE5
        let item = make_item_with_categories(vec!["café"]);
        let html = category_html(&item);
        assert!(
            html.contains(r#"window.quartoListingCategory('Y2FmJUMzJUE5')"#),
            "expected Q1-style b64(percent-encoded UTF-8); got: {html}"
        );

        // ASCII-only: "rust" -> "rust" -> btoa -> cnVzdA==
        // (locks the ASCII path; identical under raw-bytes encoding too)
        let item = make_item_with_categories(vec!["rust"]);
        let html = category_html(&item);
        assert!(
            html.contains(r#"window.quartoListingCategory('cnVzdA==')"#),
            "expected ASCII b64; got: {html}"
        );
    }

    // L5 plan §"Tests" #4
    #[test]
    fn category_html_html_escapes_display_text() {
        let item = make_item_with_categories(vec!["<script>"]);
        let html = category_html(&item);
        assert!(html.contains("&lt;script&gt;"));
        // No unescaped `<script>` substring anywhere in the output.
        assert!(
            !html.contains("<script>"),
            "raw <script> must not appear; got: {html}"
        );
    }

    // Lock down the JS-encodeURIComponent compatible encoder. JS's
    // encodeURIComponent unreserved set is: A-Z a-z 0-9 - _ . ! ~ * ' ( )
    #[test]
    fn encode_uri_component_unreserved_passes_through() {
        // Every char in the unreserved set is preserved verbatim.
        let unreserved = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.!~*'()";
        assert_eq!(encode_uri_component(unreserved), unreserved);
    }

    #[test]
    fn encode_uri_component_reserved_ascii_percent_encoded() {
        // A handful of important reserved chars. Compare to Node:
        //   > encodeURIComponent(' "%/:;<=>?@[\\]^`{|}')
        //   '%20%22%25%2F%3A%3B%3C%3D%3E%3F%40%5B%5C%5D%5E%60%7B%7C%7D'
        assert_eq!(encode_uri_component(" "), "%20");
        assert_eq!(encode_uri_component("/"), "%2F");
        assert_eq!(encode_uri_component(":"), "%3A");
        assert_eq!(encode_uri_component("&"), "%26");
        assert_eq!(encode_uri_component("="), "%3D");
        assert_eq!(encode_uri_component("%"), "%25");
        assert_eq!(encode_uri_component("\""), "%22");
        assert_eq!(encode_uri_component("\\"), "%5C");
        assert_eq!(encode_uri_component("{}"), "%7B%7D");
    }

    #[test]
    fn encode_uri_component_utf8_bytes_percent_encoded() {
        // "é" is U+00E9 → UTF-8 bytes 0xC3 0xA9 → "%C3%A9"
        assert_eq!(encode_uri_component("é"), "%C3%A9");
        // "café" combines unreserved + reserved
        assert_eq!(encode_uri_component("café"), "caf%C3%A9");
        // "✓" is U+2713 → UTF-8 0xE2 0x9C 0x93 → "%E2%9C%93"
        assert_eq!(encode_uri_component("✓"), "%E2%9C%93");
    }

    #[test]
    fn b64_encode_unicode_matches_q1() {
        // Q1's b64EncodeUnicode("café") -> btoa("caf%C3%A9") -> "Y2FmJUMzJUE5"
        assert_eq!(b64_encode_unicode("café"), "Y2FmJUMzJUE5");
        // Empty string round-trips to empty.
        assert_eq!(b64_encode_unicode(""), "");
        // ASCII unreserved: btoa("rust") -> "cnVzdA=="
        assert_eq!(b64_encode_unicode("rust"), "cnVzdA==");
    }
}
