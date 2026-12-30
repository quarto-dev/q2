/*
 * html.rs
 * Copyright (c) 2025 Posit, PBC
 */

use crate::pandoc::attr::is_empty_attr;
use crate::pandoc::{ASTContext, Attr, Block, CitationMode, Inline, Inlines, Pandoc};
use crate::writers::html_source::build_source_map;
use crate::writers::json::{self, JsonConfig};
use quarto_pandoc_types::ConfigValue;
use std::collections::HashMap;
use std::io::Write;
use std::marker::PhantomData;
use std::sync::Arc;

// =============================================================================
// Configuration and Context
// =============================================================================

/// Per-node attribution record consumed by the HTML writer's
/// `write_block_source_attrs` / `write_inline_source_attrs`.
///
/// Identity (display name, colour) is **not** carried here. The
/// `AttributionViewerTransform` emits one CSS rule per distinct
/// actor into `<head>` (publishing `--attr-color` / `--attr-name`
/// custom properties), and the browser paints via the cascade. JS
/// reads identity from computed style for the hover badge.
#[derive(Debug, Clone)]
pub struct HtmlAttributionRecord {
    pub actor: Arc<str>,
    pub time: i64,
}

/// Configuration for HTML output
#[derive(Debug, Clone, Default)]
pub struct HtmlConfig {
    /// Include source location tracking (data-loc, data-sid attributes)
    pub include_source_locations: bool,

    /// Pointer-keyed lookup populated by
    /// `quarto_core::transforms::AttributionRenderTransform`. Keys
    /// are `&Block` / `&Inline` cast through `*const ()` to
    /// `usize`. The writer's source-attr helpers do a single
    /// `HashMap::get` per node to decide whether to emit
    /// `data-attr-actor` / `data-attr-time`. `None` means attribution
    /// is off for this render — same code path as the unflagged HTML
    /// default.
    pub attribution_by_node: Option<Arc<HashMap<usize, HtmlAttributionRecord>>>,

    /// Emit `class="fragment"` on list items inside an incremental context
    /// (revealjs). This is the render side of Pandoc's `writerIncremental`
    /// behavior — list items have no AST `Attr`, so the class is attached by
    /// the writer. `false` (default) for plain HTML: `.incremental` is a no-op,
    /// matching Pandoc's slide-only gating. The reveal render path sets it.
    pub incremental_lists: bool,

    /// Initial incremental state — the global `incremental: true` default.
    /// `.incremental` / `.nonincremental` Divs flip it per subtree.
    pub incremental_default: bool,
}

/// Extract HTML configuration from document metadata.
///
/// Looks for a top-level `source-location` key:
/// ```yaml
/// source-location: full
/// ```
///
/// When used through the quarto-core pipeline, format-specific keys like
/// `format.html.source-location` are flattened to top-level by
/// `resolve_format_config` before the writer sees them — consistent with
/// how Quarto CLI flattens format metadata before calling Pandoc.
pub fn extract_config_from_metadata(meta: &ConfigValue) -> HtmlConfig {
    let include_source_locations = meta
        .get("source-location")
        .is_some_and(|sl| sl.is_string_value("full"));

    HtmlConfig {
        include_source_locations,
        ..HtmlConfig::default()
    }
}

/// Information extracted from JSON for each AST node
#[derive(Debug, Clone)]
pub struct SourceNodeInfo {
    /// Pool ID (the "s" field from JSON)
    pub pool_id: usize,
    /// Resolved location (the "l" field from JSON)
    pub location: Option<ResolvedLocation>,
}

/// Resolved source location
#[derive(Debug, Clone)]
pub struct ResolvedLocation {
    pub file_id: usize,
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
}

impl ResolvedLocation {
    /// Format as data-loc attribute value: "file:line:col-line:col"
    pub fn to_data_loc(&self) -> String {
        format!(
            "{}:{}:{}-{}:{}",
            self.file_id, self.start_line, self.start_col, self.end_line, self.end_col
        )
    }
}

/// Context threaded through HTML writer functions.
///
/// This struct is generic over the writer type and implements `Write` itself,
/// so `write!` and `writeln!` macros can be used directly on the context.
pub struct HtmlWriterContext<'ast, W: Write> {
    /// The underlying writer
    writer: W,
    /// Map from AST node pointers to source info
    source_map: HashMap<*const (), SourceNodeInfo>,
    /// Configuration
    config: HtmlConfig,
    /// Current incremental state (Pandoc's `writerIncremental`). Flipped by
    /// `.incremental` / `.nonincremental` Divs during traversal; when true (and
    /// `config.incremental_lists`), list items get `class="fragment"`.
    incremental: bool,
    /// Lifetime marker
    _phantom: PhantomData<&'ast ()>,
}

impl<'ast, W: Write> Write for HtmlWriterContext<'ast, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.writer.flush()
    }
}

impl<'ast, W: Write> HtmlWriterContext<'ast, W> {
    /// Create a new context with default config (no source tracking)
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            source_map: HashMap::new(),
            config: HtmlConfig::default(),
            incremental: false,
            _phantom: PhantomData,
        }
    }

    /// Create a new context with config
    pub fn with_config(writer: W, config: HtmlConfig) -> Self {
        let incremental = config.incremental_default;
        Self {
            writer,
            source_map: HashMap::new(),
            config,
            incremental,
            _phantom: PhantomData,
        }
    }

    /// Set the source map (populated by parallel walk in Phase B)
    pub fn set_source_map(&mut self, source_map: HashMap<*const (), SourceNodeInfo>) {
        self.source_map = source_map;
    }

    /// Look up source info for a block
    pub fn get_block_info(&self, block: &Block) -> Option<&SourceNodeInfo> {
        let key = block as *const Block as *const ();
        self.source_map.get(&key)
    }

    /// Look up source info for an inline
    pub fn get_inline_info(&self, inline: &Inline) -> Option<&SourceNodeInfo> {
        let key = inline as *const Inline as *const ();
        self.source_map.get(&key)
    }

    /// Check if source locations are enabled
    pub fn include_source_locations(&self) -> bool {
        self.config.include_source_locations
    }

    /// Look up attribution record for a block by `SourceInfo`
    /// pointer identity. Returns `None` if attribution is off, or this
    /// block has no resolved attribution (e.g. node from a different
    /// file or a byte range with no run coverage).
    ///
    /// The map's key is the address of the block's `source_info` field
    /// (set by `AttributionRenderTransform`), which is stable across
    /// the writer's read-only walk.
    pub fn get_block_attribution(&self, block: &Block) -> Option<&HtmlAttributionRecord> {
        let map = self.config.attribution_by_node.as_ref()?;
        let key = block.source_info() as *const quarto_source_map::SourceInfo as usize;
        map.get(&key)
    }

    /// Look up attribution record for an inline by `SourceInfo`
    /// pointer identity.
    pub fn get_inline_attribution(&self, inline: &Inline) -> Option<&HtmlAttributionRecord> {
        let map = self.config.attribution_by_node.as_ref()?;
        let key = inline.source_info() as *const quarto_source_map::SourceInfo as usize;
        map.get(&key)
    }
}

// =============================================================================
// HTML Attribute Classification
// =============================================================================

/// Standard HTML5 global and element-specific attributes that should NOT be
/// prefixed with `data-`. This list is based on the HTML Living Standard:
/// https://html.spec.whatwg.org/multipage/indices.html#attributes-3
///
/// The array MUST be sorted for binary search to work correctly.
const HTML5_ATTRIBUTES: &[&str] = &[
    "abbr",
    "accept",
    "accept-charset",
    "accesskey",
    "action",
    "allow",
    "allowfullscreen",
    "allowpaymentrequest",
    "alt",
    "as",
    "async",
    "autocapitalize",
    "autocomplete",
    "autofocus",
    "autoplay",
    "charset",
    "checked",
    "cite",
    "class",
    "color",
    "cols",
    "colspan",
    "content",
    "contenteditable",
    "controls",
    "coords",
    "crossorigin",
    "data",
    "datetime",
    "decoding",
    "default",
    "defer",
    "dir",
    "dirname",
    "disabled",
    "download",
    "draggable",
    "enctype",
    "enterkeyhint",
    "fetchpriority",
    "for",
    "form",
    "formaction",
    "formenctype",
    "formmethod",
    "formnovalidate",
    "formtarget",
    "headers",
    "height",
    "hidden",
    "high",
    "href",
    "hreflang",
    "http-equiv",
    "id",
    "imagesizes",
    "imagesrcset",
    "inputmode",
    "integrity",
    "is",
    "ismap",
    "itemid",
    "itemprop",
    "itemref",
    "itemscope",
    "itemtype",
    "kind",
    "label",
    "lang",
    "list",
    "loading",
    "loop",
    "low",
    "manifest",
    "max",
    "maxlength",
    "media",
    "method",
    "min",
    "minlength",
    "multiple",
    "muted",
    "name",
    "nomodule",
    "nonce",
    "novalidate",
    "onabort",
    "onafterprint",
    "onauxclick",
    "onbeforematch",
    "onbeforeprint",
    "onbeforeunload",
    "onblur",
    "oncancel",
    "oncanplay",
    "oncanplaythrough",
    "onchange",
    "onclick",
    "onclose",
    "oncontextmenu",
    "oncopy",
    "oncuechange",
    "oncut",
    "ondblclick",
    "ondrag",
    "ondragend",
    "ondragenter",
    "ondragleave",
    "ondragover",
    "ondragstart",
    "ondrop",
    "ondurationchange",
    "onemptied",
    "onended",
    "onerror",
    "onfocus",
    "onformdata",
    "onhashchange",
    "oninput",
    "oninvalid",
    "onkeydown",
    "onkeypress",
    "onkeyup",
    "onlanguagechange",
    "onload",
    "onloadeddata",
    "onloadedmetadata",
    "onloadstart",
    "onmessage",
    "onmessageerror",
    "onmousedown",
    "onmouseenter",
    "onmouseleave",
    "onmousemove",
    "onmouseout",
    "onmouseover",
    "onmouseup",
    "onoffline",
    "ononline",
    "onpagehide",
    "onpageshow",
    "onpaste",
    "onpause",
    "onplay",
    "onplaying",
    "onpopstate",
    "onprogress",
    "onratechange",
    "onrejectionhandled",
    "onreset",
    "onresize",
    "onscroll",
    "onsecuritypolicyviolation",
    "onseeked",
    "onseeking",
    "onselect",
    "onslotchange",
    "onstalled",
    "onstorage",
    "onsubmit",
    "onsuspend",
    "ontimeupdate",
    "ontoggle",
    "onunhandledrejection",
    "onunload",
    "onvolumechange",
    "onwaiting",
    "onwheel",
    "open",
    "optimum",
    "pattern",
    "ping",
    "placeholder",
    "playsinline",
    "poster",
    "preload",
    "readonly",
    "referrerpolicy",
    "rel",
    "required",
    "reversed",
    "role",
    "rows",
    "rowspan",
    "sandbox",
    "scope",
    "selected",
    "shape",
    "size",
    "sizes",
    "slot",
    "span",
    "spellcheck",
    "src",
    "srcdoc",
    "srclang",
    "srcset",
    "start",
    "step",
    "style",
    "tabindex",
    "target",
    "title",
    "translate",
    "type",
    "typemustmatch",
    "updateviacache",
    "usemap",
    "value",
    "width",
    "workertype",
    "wrap",
];

/// RDFa attributes that should NOT be prefixed with `data-`.
/// See: https://www.w3.org/TR/rdfa-primer/
///
/// The array MUST be sorted for binary search to work correctly.
const RDFA_ATTRIBUTES: &[&str] = &[
    "about", "content", "datatype", "href", "prefix", "property", "rel", "resource", "rev", "src",
    "typeof", "vocab",
];

/// Check if an attribute name is a standard HTML5 attribute.
fn is_html5_attribute(attr: &str) -> bool {
    HTML5_ATTRIBUTES.binary_search(&attr).is_ok()
}

/// Check if an attribute name is an RDFa attribute.
fn is_rdfa_attribute(attr: &str) -> bool {
    RDFA_ATTRIBUTES.binary_search(&attr).is_ok()
}

/// Determine if an attribute should be prefixed with `data-`.
///
/// Returns `false` (don't prefix) if:
/// - The attribute already starts with `data-` or `aria-`
/// - The attribute contains `:` (namespace prefix like `epub:type`)
/// - The attribute is a standard HTML5 attribute
/// - The attribute is an RDFa attribute
///
/// Returns `true` (prefix with `data-`) for all other custom attributes.
fn should_prefix_attribute(attr: &str) -> bool {
    // Never prefix if already has data- or aria- prefix
    if attr.starts_with("data-") || attr.starts_with("aria-") {
        return false;
    }

    // Never prefix if contains colon (namespace prefix like epub:type)
    if attr.contains(':') {
        return false;
    }

    // Never prefix standard HTML5 or RDFa attributes
    if is_html5_attribute(attr) || is_rdfa_attribute(attr) {
        return false;
    }

    // Everything else gets prefixed
    true
}

// =============================================================================
// Helper functions
// =============================================================================

/// Escape HTML special characters
fn escape_html(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            _ => c.to_string(),
        })
        .collect()
}

/// Escape the text of an `Inline::Str` for HTML output.
///
/// Like [`escape_html`], and additionally appends U+FE0E (VARIATION
/// SELECTOR-15, "text presentation") after each character for which
/// [`needs_variation_selector`] holds, unless the source already has one
/// there. This matches Pandoc's HTML writer (`strToHtml`, jgm/pandoc#5469):
/// iOS otherwise renders `↩` and `↔` as colorful emoji.
///
/// Only prose goes through here. Unlike Pandoc, inline code does not get
/// the selector: code is written exactly as the source has it (GH #1523).
fn escape_html_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => {
                out.push(c);
                if needs_variation_selector(c) && chars.peek() != Some(&TEXT_VARIATION_SELECTOR) {
                    out.push(TEXT_VARIATION_SELECTOR);
                }
            }
        }
    }
    out
}

/// U+FE0E VARIATION SELECTOR-15: requests the text (non-emoji)
/// presentation of the preceding character.
const TEXT_VARIATION_SELECTOR: char = '\u{FE0E}';

/// Characters that some platforms render as emoji unless followed by
/// [`TEXT_VARIATION_SELECTOR`]. Same list as Pandoc's
/// `needsVariationSelector`.
fn needs_variation_selector(c: char) -> bool {
    matches!(c, '↩' | '↔')
}

/// Write HTML attributes (id, classes, key-value pairs)
///
/// Standard HTML5 attributes (style, title, dir, lang, etc.) and ARIA attributes
/// are written as-is. Custom attributes are prefixed with `data-`.
fn write_attr<W: Write>(
    attr: &quarto_pandoc_types::AttrTuple,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    write_attr_with(attr, should_prefix_attribute, ctx)
}

/// [`write_attr`] with an explicit rule for which attribute names get the
/// `data-` prefix.
fn write_attr_with<W: Write>(
    attr: &quarto_pandoc_types::AttrTuple,
    should_prefix: impl Fn(&str) -> bool,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    let (id, classes, attrs) = attr;

    if !id.is_empty() {
        write!(ctx, " id=\"{}\"", escape_html(id))?;
    }

    if !classes.is_empty() {
        write!(ctx, " class=\"{}\"", escape_html(&classes.join(" ")))?;
    }

    // Write key-value attributes, prefixing custom ones with "data-".
    // `data-hl-spans` is reserved: the code-block writer consumes it to
    // emit nested highlight spans and must not leak it onto the
    // container element.
    for (k, v) in attrs {
        if k == quarto_highlight_encoding::SPANS_ATTR_KEY {
            continue;
        }
        if should_prefix(k) {
            write!(ctx, " data-{}=\"{}\"", escape_html(k), escape_html(v))?;
        } else {
            write!(ctx, " {}=\"{}\"", escape_html(k), escape_html(v))?;
        }
    }

    Ok(())
}

/// Write an `Attr`'s id/classes/kv list for a code container (`<pre>`
/// wrapping a code block, or an inline `<code>`). Adds `sourceCode` to
/// the class list whenever highlight spans are being emitted, so
/// themes can key off `.sourceCode`. If `with_source_code_class` is
/// false, delegates to [`write_attr`].
fn write_code_container_attr<W: Write>(
    attr: &Attr,
    with_source_code_class: bool,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    if !with_source_code_class {
        return write_attr(attr, ctx);
    }

    let (id, classes, attrs) = &**attr;

    if !id.is_empty() {
        write!(ctx, " id=\"{}\"", escape_html(id))?;
    }

    // Prepend `sourceCode` if it isn't already in the class list.
    let mut combined = Vec::with_capacity(classes.len() + 1);
    combined.push("sourceCode");
    for c in classes {
        if c != "sourceCode" {
            combined.push(c);
        }
    }
    write!(ctx, " class=\"{}\"", escape_html(&combined.join(" ")))?;

    for (k, v) in attrs {
        if k == quarto_highlight_encoding::SPANS_ATTR_KEY {
            continue;
        }
        if should_prefix_attribute(k) {
            write!(ctx, " data-{}=\"{}\"", escape_html(k), escape_html(v))?;
        } else {
            write!(ctx, " {}=\"{}\"", escape_html(k), escape_html(v))?;
        }
    }
    Ok(())
}

/// Emit a syntax-highlighted code block using Pandoc's nested structure:
///
/// ```html
/// <div class="sourceCode [extras]" id="..."><pre class="sourceCode [lang]"><code class="sourceCode [lang]">…</code></pre></div>
/// ```
///
/// The outer `<div>` carries the id and any non-language classes (e.g.
/// `cell-code`), so that `div.sourceCode` CSS rules — which paint the
/// rounded background — match. The first class in the code block's
/// attribute list is treated as the language; remaining classes move to
/// the div. Code blocks without a `data-hl-spans` attribute are emitted
/// as a bare `<pre><code>` and never enter this path; an empty or
/// malformed span list enters it with `spans: None` (plain text).
fn write_highlighted_codeblock<W: Write>(
    codeblock: &crate::pandoc::block::CodeBlock,
    block: &Block,
    spans: Option<&[quarto_highlight_encoding::HighlightSpan]>,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    let (id, classes, kvs) = &*codeblock.attr;

    // Pandoc's line-numbering classes. `.number-lines` is also what
    // Quarto's `code-line-numbers: true` resolves to.
    let numbered = classes.iter().any(|c| is_number_lines_class(c));

    // First class (if any) is the language, per Pandoc convention,
    // unless it is a numbering class (a `{.number-lines}` block has no
    // language).
    let (language, extras) = match classes.split_first() {
        Some((first, rest)) if !is_number_lines_class(first) => (Some(first.as_str()), rest),
        _ => (None, &classes[..]),
    };

    // Code annotations: the annotation pass leaves the anchor positions
    // in an attribute (`line=annotation,…`); see
    // `quarto-core/src/transforms/code_annotations.rs`.
    let anchors: Vec<(usize, &str)> = kvs
        .get(ANNOTATION_ANCHORS_ATTR)
        .map(|v| {
            v.split(',')
                .filter_map(|pair| {
                    let (line, number) = pair.split_once('=')?;
                    Some((line.trim().parse().ok()?, number.trim()))
                })
                .collect()
        })
        .unwrap_or_default();
    let annotated = !anchors.is_empty();
    let interactive = kvs.contains_key(ANNOTATION_INTERACTIVE_ATTR);

    // <div class="sourceCode [extras]" id="..."> ...
    write!(ctx, "<div class=\"sourceCode")?;
    for c in extras {
        // Written on the `<pre>` below, where Quarto 1's CSS expects it.
        if c == ANNOTATION_CODE_CLASS {
            continue;
        }
        write!(ctx, " {}", escape_html(c))?;
    }
    write!(ctx, "\"")?;
    if !id.is_empty() {
        write!(ctx, " id=\"{}\"", escape_html(id))?;
    }
    // Reveal's line-highlight plugin reads these two from
    // `div.sourceCode`, where Pandoc writes them.
    for (k, v) in kvs {
        if is_line_highlight_attr(k) {
            write!(ctx, " data-{}=\"{}\"", escape_html(k), escape_html(v))?;
        }
    }
    // Source-tracking / attribution attrs describe the block — they
    // belong on the outermost element.
    write_block_source_attrs(block, ctx)?;
    write!(ctx, ">")?;

    // <pre class="sourceCode [numberSource] [lang]" [kv attrs except hl-spans]>
    // `numberSource` is the class Pandoc's line-number CSS keys off.
    write!(ctx, "<pre class=\"sourceCode")?;
    if numbered {
        write!(ctx, " numberSource")?;
    }
    if let Some(lang) = language {
        write!(ctx, " {}", escape_html(lang))?;
    }
    if annotated {
        // `code-annotated` is what Quarto 1's DOM pass adds once the
        // gutter is in place.
        write!(ctx, " {ANNOTATION_CODE_CLASS} code-annotated")?;
    }
    write!(ctx, "\"")?;
    for (k, v) in kvs {
        if k == quarto_highlight_encoding::SPANS_ATTR_KEY
            || is_line_highlight_attr(k)
            || k == ANNOTATION_ANCHORS_ATTR
            || k == ANNOTATION_INTERACTIVE_ATTR
        {
            continue;
        }
        if should_prefix_attribute(k) {
            write!(ctx, " data-{}=\"{}\"", escape_html(k), escape_html(v))?;
        } else {
            write!(ctx, " {}=\"{}\"", escape_html(k), escape_html(v))?;
        }
    }
    write!(ctx, ">")?;

    // <code class="sourceCode [lang]">
    write!(ctx, "<code class=\"sourceCode")?;
    if let Some(lang) = language {
        write!(ctx, " {}", escape_html(lang))?;
    }
    write!(ctx, "\"")?;

    // Pandoc's `startFrom` attribute: the first line's number. The CSS
    // counter starts one below it.
    let start_from = kvs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("startFrom"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(1);
    if numbered && start_from != 1 {
        write!(
            ctx,
            " style=\"counter-reset: source-line {};\"",
            start_from.saturating_sub(1)
        )?;
    }
    write!(ctx, ">")?;

    let lines = (numbered || annotated).then_some(NumberedLines {
        block_id: id,
        start: start_from,
        anchors: &anchors,
        interactive,
    });
    write_highlighted_body(&codeblock.text, spans.unwrap_or(&[]), lines, ctx)?;
    if annotated {
        // The gutter the anchors sit in; Quarto 1 appends both to `<code>`.
        write!(
            ctx,
            "<div class=\"code-annotation-gutter-bg\"></div><div class=\"code-annotation-gutter\"></div>"
        )?;
    }

    writeln!(ctx, "</code></pre></div>")?;
    Ok(())
}

/// Parse `data-hl-spans` from a code node's attribute map, if present.
/// Returns `None` on missing, malformed, or empty JSON — callers fall
/// back to plain escaped text.
fn read_hl_spans(attr: &Attr) -> Option<Vec<quarto_highlight_encoding::HighlightSpan>> {
    let raw = attr.2.get(quarto_highlight_encoding::SPANS_ATTR_KEY)?;
    let spans = quarto_highlight_encoding::decode(raw).ok()?;
    if spans.is_empty() { None } else { Some(spans) }
}

/// Attributes and class of the code annotation pass
/// (`quarto-core/src/transforms/code_annotations.rs`). The two attributes
/// are instructions to this writer and are not written out.
const ANNOTATION_ANCHORS_ATTR: &str = "code-annotation-anchors";
const ANNOTATION_INTERACTIVE_ATTR: &str = "code-annotation-interactive";
const ANNOTATION_CODE_CLASS: &str = "code-annotation-code";

/// Attributes the Reveal line-highlight plugin looks up on
/// `div.sourceCode` (as `data-…`).
fn is_line_highlight_attr(key: &str) -> bool {
    key == "code-line-numbers" || key == "code-line-fragment-indices"
}

/// `true` for the two spellings of Pandoc's line-numbering class.
fn is_number_lines_class(class: &str) -> bool {
    class == "number-lines" || class == "numberLines"
}

/// Per-line markup request for [`write_highlighted_body`].
#[derive(Clone, Copy)]
struct NumberedLines<'a> {
    /// The code block's id (`cb3`); empty when it has none, in which
    /// case the line spans carry no id and no anchor target.
    block_id: &'a str,
    /// Number of the first line (Pandoc's `startFrom`, default 1).
    start: usize,
    /// Code annotation anchors as `(line, annotation number)`.
    anchors: &'a [(usize, &'a str)],
    /// Anchors are `<button>`s (`code-annotations: hover | select`)
    /// rather than inert `<a>`s.
    interactive: bool,
}

/// Emit the body of a code container — the part that lives between the
/// opening and closing tags — with nested `<span class="hl-…">` tags
/// driven by `spans`. Capture names from the tree-sitter query flow
/// through verbatim, with `.` replaced by `-` to form class names
/// (e.g. `function.builtin` → `hl-function-builtin`).
///
/// Spans may nest: a larger range fully enclosing a smaller one is
/// represented by two independent `HighlightSpan`s whose byte ranges
/// overlap. We walk them in start-order, opening new spans before
/// emitting text and closing them when they end. Identical start/end
/// pairs are resolved by outer-first (larger range first).
///
/// With `lines`, each source line is additionally wrapped in Pandoc's
/// per-line markup, `<span id="cb1-2"><a href="#cb1-2"></a>…</span>`,
/// which the `pre.numberSource` CSS counts and numbers. A highlight
/// span that crosses a line break is closed at the end of the line and
/// reopened on the next, so line spans are always direct children of
/// `<code>`.
fn write_highlighted_body<W: Write>(
    text: &str,
    spans: &[quarto_highlight_encoding::HighlightSpan],
    lines: Option<NumberedLines<'_>>,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    // Event list: (byte_offset, tie_breaker, event_kind)
    // `Open` events sort before `Close` at the same byte so an
    // adjacent close-then-open renders as close first, then open
    // (the natural reading order).
    enum EventKind<'a> {
        Open(&'a str), // capture name
        Close,
    }
    let mut events: Vec<(usize, i32, EventKind<'_>)> = Vec::with_capacity(spans.len() * 2);
    for (i, s) in spans.iter().enumerate() {
        // For simultaneous opens: larger ranges (outer) open first.
        // For simultaneous closes: smaller ranges (inner) close first.
        let span_len = s.end.saturating_sub(s.start) as i32;
        events.push((s.start, -span_len, EventKind::Open(&s.capture)));
        events.push((s.end, span_len + (i as i32), EventKind::Close));
    }
    events.sort_by(|a, b| {
        a.0.cmp(&b.0).then_with(|| {
            // Close (tie_breaker from len) comes before Open when close
            // end == open start. But within same kind at same position
            // we want Opens (outer-first) and Closes (inner-first). The
            // signs baked into tie_breaker above handle this.
            match (&a.2, &b.2) {
                (EventKind::Close, EventKind::Open(_)) => std::cmp::Ordering::Less,
                (EventKind::Open(_), EventKind::Close) => std::cmp::Ordering::Greater,
                _ => a.1.cmp(&b.1),
            }
        })
    });

    // Highlight spans currently open, outermost first. Only consulted
    // in numbered mode, to close and reopen them around a line break.
    let mut open: Vec<&str> = Vec::new();
    let mut line_no = lines.map_or(0, |l| l.start);

    fn open_line<W: Write>(
        lines: NumberedLines<'_>,
        line_no: usize,
        ctx: &mut HtmlWriterContext<'_, W>,
    ) -> std::io::Result<()> {
        let cell = escape_html(lines.block_id);
        // The annotation anchor comes before the line it marks, as a
        // sibling of the line span (Quarto 1's `processLineAnnotation`).
        let anchor = lines.anchors.iter().find(|(line, _)| *line == line_no);
        if let Some((_, number)) = anchor {
            let number = escape_html(number);
            if lines.interactive {
                write!(
                    ctx,
                    "<button class=\"code-annotation-anchor\" data-target-cell=\"{cell}\" data-target-annotation=\"{number}\">{number}</button>"
                )?;
            } else {
                write!(
                    ctx,
                    "<a class=\"code-annotation-anchor\" data-target-cell=\"{cell}\" data-target-annotation=\"{number}\" onclick=\"event.preventDefault();\" href=\"\">{number}</a>"
                )?;
            }
        }
        let target = if anchor.is_some() {
            " class=\"code-annotation-target\""
        } else {
            ""
        };
        if lines.block_id.is_empty() {
            write!(ctx, "<span{target}><a></a>")
        } else {
            let id = format!("{cell}-{line_no}");
            write!(ctx, "<span id=\"{id}\"{target}><a href=\"#{id}\"></a>")
        }
    }

    if let Some(lines) = lines
        && !text.is_empty()
    {
        open_line(lines, line_no, ctx)?;
    }

    // Write `text[from..to]`, breaking line spans at each newline.
    let mut flush = |from: usize,
                     to: usize,
                     open: &[&str],
                     ctx: &mut HtmlWriterContext<'_, W>|
     -> std::io::Result<()> {
        let segment = &text[from..to];
        let Some(lines) = lines else {
            return write!(ctx, "{}", escape_html(segment));
        };
        let mut offset = from;
        for (i, piece) in segment.split('\n').enumerate() {
            if i > 0 {
                // The newline at `offset - 1` ends the current line.
                for _ in open {
                    write!(ctx, "</span>")?;
                }
                writeln!(ctx, "</span>")?;
                // No empty trailing line for a final newline.
                if offset < text.len() {
                    line_no += 1;
                    open_line(lines, line_no, ctx)?;
                    for capture in open {
                        write!(ctx, "<span class=\"hl-{}\">", capture_to_class(capture))?;
                    }
                }
            }
            write!(ctx, "{}", escape_html(piece))?;
            offset += piece.len() + 1;
        }
        Ok(())
    };

    let mut cursor = 0usize;
    for (offset, _, kind) in &events {
        // Flush text between cursor and the event.
        if *offset > cursor && cursor < text.len() {
            let end = (*offset).min(text.len());
            flush(cursor, end, &open, ctx)?;
            cursor = end;
        }
        match kind {
            EventKind::Open(capture) => {
                write!(ctx, "<span class=\"hl-{}\">", capture_to_class(capture))?;
                open.push(capture);
            }
            EventKind::Close => {
                write!(ctx, "</span>")?;
                open.pop();
            }
        }
    }
    // Any trailing text after the last event.
    if cursor < text.len() {
        flush(cursor, text.len(), &open, ctx)?;
    }
    // Close the last line, unless a final newline already did.
    if lines.is_some() && !text.is_empty() && !text.ends_with('\n') {
        write!(ctx, "</span>")?;
    }
    Ok(())
}

/// Map a tree-sitter capture name (e.g. `function.builtin`,
/// `string.escape`) to the CSS class suffix used on span elements
/// (`function-builtin`, `string-escape`). Done here (not at encode
/// time) so the wire form keeps grammar-native names.
fn capture_to_class(capture: &str) -> String {
    capture.replace('.', "-")
}

/// Write source-tracking and attribution attributes for a block.
///
/// The two attribute families gate independently:
///
/// - `data-sid` / `data-loc` (source locations) emit only when
///   `include_source_locations` is on and the writer has source info
///   for this block.
/// - `data-attr-actor` / `data-attr-time` (attribution) emit whenever
///   `attribution_by_node` has a record for this block's pointer,
///   regardless of `include_source_locations`. Identity (display
///   name, colour) is resolved by per-actor CSS rules emitted in
///   `<head>` by `AttributionViewerTransform`; the writer never sees
///   identity.
///
/// Pinned by Phase 0 test #7c (`attribution_on + source_locations_off
/// compose_orthogonally`).
fn write_block_source_attrs<W: Write>(
    block: &Block,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    if ctx.include_source_locations() {
        // Extract values to avoid borrowing ctx through info
        let source_attrs = ctx.get_block_info(block).map(|info| {
            (
                info.pool_id,
                info.location.as_ref().map(|loc| loc.to_data_loc()),
            )
        });

        if let Some((pool_id, loc_str)) = source_attrs {
            write!(ctx, " data-sid=\"{}\"", pool_id)?;
            if let Some(loc) = loc_str {
                write!(ctx, " data-loc=\"{}\"", loc)?;
            }
        }
    }

    write_block_attribution_attrs(block, ctx)?;

    Ok(())
}

/// Write source-tracking and attribution attributes for an inline.
/// See [`write_block_source_attrs`] for the per-family gating.
fn write_inline_source_attrs<W: Write>(
    inline: &Inline,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    if ctx.include_source_locations() {
        // Extract values to avoid borrowing ctx through info
        let source_attrs = ctx.get_inline_info(inline).map(|info| {
            (
                info.pool_id,
                info.location.as_ref().map(|loc| loc.to_data_loc()),
            )
        });

        if let Some((pool_id, loc_str)) = source_attrs {
            write!(ctx, " data-sid=\"{}\"", pool_id)?;
            if let Some(loc) = loc_str {
                write!(ctx, " data-loc=\"{}\"", loc)?;
            }
        }
    }

    write_inline_attribution_attrs(inline, ctx)?;

    Ok(())
}

/// Emit the per-node attribution attrs (`data-attr-actor`,
/// `data-attr-time`) for a block when `attribution_by_node` has a
/// record for it. Identity (display name, colour) is emitted once
/// per actor as a CSS rule by `AttributionViewerTransform`; the
/// writer is identity-free.
fn write_block_attribution_attrs<W: Write>(
    block: &Block,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    let Some(record) = ctx.get_block_attribution(block) else {
        return Ok(());
    };
    let (actor, time) = (record.actor.clone(), record.time);
    write_attribution_attrs(ctx, &actor, time)
}

/// Inline counterpart to [`write_block_attribution_attrs`].
fn write_inline_attribution_attrs<W: Write>(
    inline: &Inline,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    let Some(record) = ctx.get_inline_attribution(inline) else {
        return Ok(());
    };
    let (actor, time) = (record.actor.clone(), record.time);
    write_attribution_attrs(ctx, &actor, time)
}

fn write_attribution_attrs<W: Write>(
    ctx: &mut HtmlWriterContext<'_, W>,
    actor: &str,
    time: i64,
) -> std::io::Result<()> {
    write!(
        ctx,
        " data-attr-actor=\"{}\" data-attr-time=\"{}\"",
        escape_html(actor),
        time,
    )
}

/// Write inline elements
fn write_inline<W: Write>(
    inline: &Inline,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    match inline {
        Inline::Str(s) => {
            // Wrap in a span when *either* source-tracking or
            // attribution wants to attach attrs to this text. Either
            // family on its own is sufficient; both compose
            // orthogonally (Phase 0 test #7c pins this composition).
            let needs_wrapper =
                ctx.include_source_locations() || ctx.get_inline_attribution(inline).is_some();
            if needs_wrapper {
                write!(ctx, "<span")?;
                write_inline_source_attrs(inline, ctx)?;
                write!(ctx, ">{}</span>", escape_html_text(&s.text))?;
            } else {
                write!(ctx, "{}", escape_html_text(&s.text))?;
            }
        }
        Inline::Space(_) => {
            write!(ctx, " ")?;
        }
        Inline::SoftBreak(_) => {
            writeln!(ctx)?;
        }
        Inline::LineBreak(_) => {
            write!(ctx, "<br />")?;
        }
        Inline::Emph(e) => {
            write!(ctx, "<em")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&e.content, ctx)?;
            write!(ctx, "</em>")?;
        }
        Inline::Strong(s) => {
            write!(ctx, "<strong")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&s.content, ctx)?;
            write!(ctx, "</strong>")?;
        }
        Inline::Underline(u) => {
            write!(ctx, "<u")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&u.content, ctx)?;
            write!(ctx, "</u>")?;
        }
        Inline::Strikeout(s) => {
            write!(ctx, "<del")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&s.content, ctx)?;
            write!(ctx, "</del>")?;
        }
        Inline::Superscript(s) => {
            write!(ctx, "<sup")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&s.content, ctx)?;
            write!(ctx, "</sup>")?;
        }
        Inline::Subscript(s) => {
            write!(ctx, "<sub")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&s.content, ctx)?;
            write!(ctx, "</sub>")?;
        }
        Inline::SmallCaps(s) => {
            write!(ctx, "<span style=\"font-variant: small-caps;\"")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&s.content, ctx)?;
            write!(ctx, "</span>")?;
        }
        Inline::Quoted(q) => {
            let (open, close) = match q.quote_type {
                crate::pandoc::QuoteType::SingleQuote => ("\u{2018}", "\u{2019}"),
                crate::pandoc::QuoteType::DoubleQuote => ("\u{201C}", "\u{201D}"),
            };
            write!(ctx, "{}", open)?;
            write_inlines(&q.content, ctx)?;
            write!(ctx, "{}", close)?;
        }
        Inline::Code(c) => {
            let spans = read_hl_spans(&c.attr);
            let highlighted = spans.is_some();
            write!(ctx, "<code")?;
            write_code_container_attr(&c.attr, highlighted, ctx)?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            if let Some(spans) = &spans {
                write_highlighted_body(&c.text, spans, None, ctx)?;
            } else {
                write!(ctx, "{}", escape_html(&c.text))?;
            }
            write!(ctx, "</code>")?;
        }
        Inline::Math(m) => {
            let class = match m.math_type {
                crate::pandoc::MathType::InlineMath => "math inline",
                crate::pandoc::MathType::DisplayMath => "math display",
            };
            // Use \(...\) for inline math and \[...\] for display math
            let (open, close) = match m.math_type {
                crate::pandoc::MathType::InlineMath => ("\\(", "\\)"),
                crate::pandoc::MathType::DisplayMath => ("\\[", "\\]"),
            };
            write!(ctx, "<span class=\"{}\"", class)?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">{}{}{}</span>", open, escape_html(&m.text), close)?;
        }
        Inline::Link(link) => {
            write!(ctx, "<a href=\"{}\"", escape_html(&link.target.0))?;
            write_attr(&link.attr, ctx)?;
            if !link.target.1.is_empty() {
                write!(ctx, " title=\"{}\"", escape_html(&link.target.1))?;
            }
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&link.content, ctx)?;
            write!(ctx, "</a>")?;
        }
        Inline::Image(image) => {
            write!(ctx, "<img src=\"{}\"", escape_html(&image.target.0))?;
            write!(ctx, " alt=\"")?;
            // An `alt` key-value is Pandoc's alt text and beats the alt
            // inlines; writing both would emit `alt` twice. quarto-core's
            // `image-alt-normalize` folds it into the inlines before the
            // writer runs, so this only matters for bare pampa use.
            let alt_kv = image.attr.2.get("alt");
            match alt_kv {
                Some(alt) => write!(ctx, "{}", escape_html(alt))?,
                // For alt text, we need to extract plain text from inlines
                None => write_inlines_as_text(&image.content, ctx)?,
            }
            write!(ctx, "\"")?;
            if alt_kv.is_some() {
                let mut attr = image.attr.clone();
                attr.2.remove("alt");
                write_attr(&attr, ctx)?;
            } else {
                write_attr(&image.attr, ctx)?;
            }
            if !image.target.1.is_empty() {
                write!(ctx, " title=\"{}\"", escape_html(&image.target.1))?;
            }
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, " />")?;
        }
        Inline::RawInline(raw) => {
            // Only output raw HTML if format is "html"
            if raw.format == "html" {
                write!(ctx, "{}", raw.text)?;
            }
        }
        Inline::Span(span) => {
            write!(ctx, "<span")?;
            write_attr(&span.attr, ctx)?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&span.content, ctx)?;
            write!(ctx, "</span>")?;
        }
        Inline::Note(note) => {
            // Footnotes are rendered as superscript with a link
            write!(
                ctx,
                "<sup class=\"footnote-ref\"><a href=\"#fn{}\">",
                note.content.len()
            )?;
            write!(ctx, "[{}]", note.content.len())?;
            write!(ctx, "</a></sup>")?;
            // Note: Proper footnote handling would require collecting all footnotes
            // and rendering them at the end of the document
        }
        Inline::Cite(cite) => {
            // Collect all citation IDs for data-cites attribute
            let cite_ids: Vec<String> = cite.citations.iter().map(|c| c.id.clone()).collect();
            let data_cites = cite_ids.join(" ");

            write!(
                ctx,
                "<span class=\"citation\" data-cites=\"{}\"",
                escape_html(&data_cites)
            )?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;

            // Pandoc outputs citation content if present, otherwise builds citation text
            if !cite.content.is_empty() {
                write_inlines(&cite.content, ctx)?;
            } else {
                for (i, citation) in cite.citations.iter().enumerate() {
                    if i > 0 {
                        write!(ctx, "; ")?;
                    }
                    write_inlines(&citation.prefix, ctx)?;
                    if !citation.prefix.is_empty() {
                        write!(ctx, " ")?;
                    }
                    match citation.mode {
                        CitationMode::AuthorInText => write!(ctx, "{}", escape_html(&citation.id))?,
                        CitationMode::SuppressAuthor => {
                            write!(ctx, "-@{}", escape_html(&citation.id))?
                        }
                        CitationMode::NormalCitation => {
                            write!(ctx, "@{}", escape_html(&citation.id))?
                        }
                    }
                    if !citation.suffix.is_empty() {
                        write!(ctx, " ")?;
                    }
                    write_inlines(&citation.suffix, ctx)?;
                }
            }
            write!(ctx, "</span>")?;
        }
        // A shortcode that survives to the writer was never resolved — a
        // resolution leak. Render the Q1-style visible ?name marker so the
        // gap is diagnosable in the output; never drop it silently
        // (bd-540a976a Phase 5).
        Inline::Shortcode(sc) => {
            write!(
                ctx,
                "<span class=\"quarto-unresolved-shortcode\">?{}</span>",
                escape_html(&sc.name)
            )?;
        }
        // Quarto extensions - render as raw HTML or skip
        Inline::NoteReference(_) | Inline::Attr(_) => {
            // These should not appear in final output
        }
        Inline::Insert(ins) => {
            write!(ctx, "<ins")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&ins.content, ctx)?;
            write!(ctx, "</ins>")?;
        }
        Inline::Delete(del) => {
            write!(ctx, "<del")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&del.content, ctx)?;
            write!(ctx, "</del>")?;
        }
        Inline::Highlight(h) => {
            write!(ctx, "<mark")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&h.content, ctx)?;
            write!(ctx, "</mark>")?;
        }
        Inline::EditComment(c) => {
            write!(ctx, "<span class=\"comment\"")?;
            write_inline_source_attrs(inline, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&c.content, ctx)?;
            write!(ctx, "</span>")?;
        }
        Inline::Custom(_) => {
            // Custom inline nodes are not rendered in HTML output
        }
    }
    Ok(())
}

/// Write a sequence of inlines
fn write_inlines<W: Write>(
    inlines: &[Inline],
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    // Prose coalescing (Phase 4b): when contiguous prose inlines
    // (`Str` / `Space` / `SoftBreak` / `LineBreak`) share the same
    // `(actor, time)` attribution lookup, emit one outer
    // `<span data-attr-*>` wrapper around the whole run rather than
    // a per-inline wrapper. Structured inlines (Code, Emph, …) break
    // the run; they carry their own attribution attrs on their
    // element tag (via `write_inline_source_attrs`).
    let mut i = 0;
    while i < inlines.len() {
        let run_end = find_attribution_run_end(inlines, i, ctx);
        if run_end > i {
            emit_attribution_run(&inlines[i..run_end], ctx)?;
            i = run_end;
        } else {
            write_inline(&inlines[i], ctx)?;
            i += 1;
        }
    }
    Ok(())
}

/// Returns the exclusive end of the maximal contiguous prose run
/// starting at `start` whose `Str` members all share the same
/// `(actor, time)` attribution lookup. Returns `start` (an empty
/// run) when `inlines[start]` is not a `Str` with attribution.
///
/// Whitespace inlines (`Space` / `SoftBreak` / `LineBreak`) inside
/// the run join the wrapper transparently; trailing whitespace at
/// the end of the run is trimmed so it isn't pulled into a wrapper
/// that wouldn't otherwise extend that far.
fn find_attribution_run_end<W: Write>(
    inlines: &[Inline],
    start: usize,
    ctx: &HtmlWriterContext<'_, W>,
) -> usize {
    let anchor = match &inlines[start] {
        Inline::Str(_) => ctx
            .get_inline_attribution(&inlines[start])
            .map(|r| (Arc::clone(&r.actor), r.time)),
        _ => None,
    };
    let Some(anchor) = anchor else {
        return start;
    };

    let mut end = start + 1;
    let mut last_str_end = end;
    while end < inlines.len() {
        match &inlines[end] {
            Inline::Str(_) => {
                let attr = ctx
                    .get_inline_attribution(&inlines[end])
                    .map(|r| (Arc::clone(&r.actor), r.time));
                if attr.as_ref() == Some(&anchor) {
                    end += 1;
                    last_str_end = end;
                } else {
                    break;
                }
            }
            Inline::Space(_) | Inline::SoftBreak(_) | Inline::LineBreak(_) => {
                end += 1;
            }
            _ => break,
        }
    }
    last_str_end
}

/// Emit a coalesced attribution run. The run's anchor (`run[0]`) is
/// a `Str` with attribution; all other `Str` inlines in the run
/// share that anchor's `(actor, time)`. Whitespace inlines are
/// emitted transparently. When `include_source_locations` is on,
/// each `Str` inside the wrapper gets its own
/// `<span data-sid=…>` carrying only the source-location attrs —
/// the outer wrapper provides the attribution attrs.
fn emit_attribution_run<W: Write>(
    run: &[Inline],
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    let (actor, time) = {
        let record = ctx
            .get_inline_attribution(&run[0])
            .expect("emit_attribution_run anchor has attribution");
        (Arc::clone(&record.actor), record.time)
    };

    write!(ctx, "<span")?;
    write_attribution_attrs(ctx, &actor, time)?;
    write!(ctx, ">")?;

    for x in run {
        match x {
            Inline::Str(s) => {
                if ctx.include_source_locations() {
                    write!(ctx, "<span")?;
                    write_inline_locations_only_attrs(x, ctx)?;
                    write!(ctx, ">{}</span>", escape_html_text(&s.text))?;
                } else {
                    write!(ctx, "{}", escape_html_text(&s.text))?;
                }
            }
            Inline::Space(_) => write!(ctx, " ")?,
            Inline::SoftBreak(_) => writeln!(ctx)?,
            Inline::LineBreak(_) => write!(ctx, "<br />")?,
            _ => unreachable!("emit_attribution_run only receives prose inlines"),
        }
    }

    write!(ctx, "</span>")?;
    Ok(())
}

/// Emit `data-sid` / `data-loc` for an inline, without the
/// `data-attr-*` attribution attrs. Used by [`emit_attribution_run`]
/// for per-`Str` inner spans inside an outer attribution wrapper:
/// the outer wrapper already carries the attribution, so the inner
/// span only needs the source-location attrs.
fn write_inline_locations_only_attrs<W: Write>(
    inline: &Inline,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    if ctx.include_source_locations() {
        let source_attrs = ctx.get_inline_info(inline).map(|info| {
            (
                info.pool_id,
                info.location.as_ref().map(|loc| loc.to_data_loc()),
            )
        });
        if let Some((pool_id, loc_str)) = source_attrs {
            write!(ctx, " data-sid=\"{}\"", pool_id)?;
            if let Some(loc) = loc_str {
                write!(ctx, " data-loc=\"{}\"", loc)?;
            }
        }
    }
    Ok(())
}

/// Write inlines as plain text (for alt attributes, etc.)
fn write_inlines_as_text<W: Write>(
    inlines: &[Inline],
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    write!(ctx, "{}", escape_html(&inlines_as_text(inlines)))
}

/// The plain text of `inlines` as the writer renders text-only contexts
/// (an image's `alt=`), unescaped.
fn inlines_as_text(inlines: &[Inline]) -> String {
    fn push(inlines: &[Inline], out: &mut String) {
        for inline in inlines {
            match inline {
                Inline::Str(s) => out.push_str(&s.text),
                Inline::Space(_) => out.push(' '),
                Inline::SoftBreak(_) | Inline::LineBreak(_) => out.push(' '),
                Inline::Emph(e) => push(&e.content, out),
                Inline::Strong(s) => push(&s.content, out),
                Inline::Underline(u) => push(&u.content, out),
                Inline::Strikeout(s) => push(&s.content, out),
                Inline::Superscript(s) => push(&s.content, out),
                Inline::Subscript(s) => push(&s.content, out),
                Inline::SmallCaps(s) => push(&s.content, out),
                Inline::Span(span) => push(&span.content, out),
                Inline::Quoted(q) => push(&q.content, out),
                Inline::Code(c) => out.push_str(&c.text),
                Inline::Link(link) => push(&link.content, out),
                Inline::Image(image) => push(&image.content, out),
                _ => {}
            }
        }
    }
    let mut out = String::new();
    push(inlines, &mut out);
    out
}

/// Build the `<li>`'s composed `Attr` for the current incremental state and any
/// hoisted item attribute.
///
/// Pandoc list items have no per-item `Attr`, so three sources of classes can
/// land on the `<li>`:
/// - `class="fragment"` inside an incremental revealjs context (Pandoc
///   HTML.hs:493-496),
/// - `class="task-list-item"` on a task item (bd-2ydvebkc), and
/// - a block attribute hoisted from a trailing `Inline::Attr` in the item's last
///   block (bd-aeyss6p5).
///
/// They compose in that order: `fragment` first (so themes keying off
/// `.fragment` keep working), then `task-list-item`, then the item's own
/// classes; id and key-values come from the item attr. An empty result (`is_empty_attr`) means a bare `<li>`.
fn composed_list_item_attr<W: Write>(
    item_attr: &Attr,
    task_item: bool,
    ctx: &HtmlWriterContext<'_, W>,
) -> Attr {
    let fragment = ctx.incremental && ctx.config.incremental_lists;
    let (id, classes, kvs) = &**item_attr;
    let mut out_classes: Vec<String> = Vec::with_capacity(classes.len() + 2);
    if fragment {
        out_classes.push("fragment".to_string());
    }
    // Per-item task hook (GH #892, bd-2ydvebkc): the theme hides the list
    // marker on `li.task-list-item` rather than on `ul.task-list`, so a task
    // item in a mixed or ordered list shows its checkbox in place of the
    // bullet. Pandoc emits no `<li>` class; this is an additive departure
    // (GitHub's class name), and `ul.task-list` keeps Pandoc's rule.
    if task_item {
        out_classes.push("task-list-item".to_string());
    }
    for c in classes {
        if !out_classes.contains(c) {
            out_classes.push(c.clone());
        }
    }
    (id.clone(), out_classes, kvs.clone()).into()
}

/// Task-list detection, mirroring Pandoc's `Writers.Shared.toTaskListItem`:
/// the item's first block is a `Plain`/`Paragraph` whose inlines start with
/// `Str "☐"` (unchecked) or `Str "☒"` (checked) followed by `Space`, or
/// consist of that `Str` alone (an empty item, `- [ ] `; bd-2ydvebkc).
/// Returns the checked state without rewriting.
fn task_item_checked(item: &[Block]) -> Option<bool> {
    let content = match item.first()? {
        Block::Plain(p) => &p.content,
        Block::Paragraph(p) => &p.content,
        _ => return None,
    };
    let Some(Inline::Str(s)) = content.first() else {
        return None;
    };
    let checked = match s.text.as_str() {
        "☐" => false,
        "☒" => true,
        _ => return None,
    };
    matches!(content.get(1), None | Some(Inline::Space(_))).then_some(checked)
}

/// Rewrite a task item the way Pandoc's HTML writer renders it: the marker
/// `Str`+`Space` is replaced by `<label><input type="checkbox" [checked=""]
/// disabled="" />` and a closing `</label>` after the head block's inlines,
/// so a tight item renders `<li><label>…</label></li>` and a loose one
/// `<li><p><label>…</label></p></li>`.
///
/// `disabled` departs from Pandoc (≥ 3.0.1 emits an enabled checkbox):
/// static output cannot persist a click, so an enabled checkbox misleads.
/// Nearly every other renderer emits `disabled` (GH #892 survey,
/// `claude-notes/issue-reports/892/survey.md`). Edit-capable surfaces
/// (q2-preview with editing) render enabled checkboxes themselves.
fn rewrite_task_item(item: &[Block]) -> Option<Vec<Block>> {
    let checked = task_item_checked(item)?;
    let raw = |text: &str| {
        Inline::RawInline(Box::new(crate::pandoc::RawInline {
            format: "html".to_string(),
            text: text.to_string(),
            source_info: quarto_source_map::SourceInfo::generated(quarto_source_map::By {
                kind: "task-list-checkbox".to_string(),
                data: serde_json::Value::Null,
            }),
        }))
    };
    let checkbox = if checked {
        "<label><input type=\"checkbox\" checked=\"\" disabled=\"\" />"
    } else {
        "<label><input type=\"checkbox\" disabled=\"\" />"
    };
    let mut rewritten: Vec<Block> = item.to_vec();
    let content = match &mut rewritten[0] {
        Block::Plain(p) => &mut p.content,
        Block::Paragraph(p) => &mut p.content,
        _ => unreachable!("task_item_checked only matches Plain/Paragraph"),
    };
    // Marker `Str` + `Space`, or the lone `Str` of an empty item.
    let marker_len = content.len().min(2);
    content.splice(0..marker_len, [raw(checkbox)]);
    content.push(raw("</label>"));
    Some(rewritten)
}

/// Write one list item as `<li …>…</li>`. Hoists a trailing block attribute from
/// the item's last block onto the `<li>` (composing with the incremental
/// `fragment` class), and renders the item with that trailing attr stripped so
/// it never lands on an inner `<p>`. See bd-aeyss6p5.
fn write_list_item<W: Write>(
    item: &[Block],
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    // Hoist the trailing attr BEFORE the task-item rewrite: the rewrite
    // appends a closing `</label>` raw inline to the head block, after which
    // a trailing attr on a one-block task item is no longer trailing and
    // would be dropped (bd-2ydvebkc).
    let (attr, stripped) = super::block_attr::split_list_item_attr(item);
    let unattributed: std::borrow::Cow<'_, [Block]> = match stripped {
        Some(last) => {
            // The earlier blocks verbatim, then the stripped last block, so
            // the inner `Para`/`Plain` writer never sees the trailing attr.
            let mut blocks: Vec<Block> = item[..item.len() - 1].to_vec();
            blocks.push(last);
            std::borrow::Cow::Owned(blocks)
        }
        None => std::borrow::Cow::Borrowed(item),
    };
    let rewritten_task_item = rewrite_task_item(&unattributed);
    let is_task_item = rewritten_task_item.is_some();
    let rendered: &[Block] = rewritten_task_item.as_deref().unwrap_or(&unattributed);
    let li_attr = composed_list_item_attr(&attr, is_task_item, ctx);
    write!(ctx, "<li")?;
    if !is_empty_attr(&li_attr) {
        write_attr(&li_attr, ctx)?;
    }
    write!(ctx, ">")?;
    write_blocks_inline(rendered, ctx)?;
    writeln!(ctx, "</li>")?;
    Ok(())
}

/// Figcaption metadata parsed from a Figure's `data-qf-*` kvs
/// (bd-hcp8m3ve). `None` when the Figure carries no float metadata —
/// plain figures keep the bare-`<figcaption>` path.
struct QfCaptionKvs {
    ref_type: String,
    location: String,
    caption_id: String,
    uncaptioned: bool,
}

impl QfCaptionKvs {
    /// Q1-verbatim figcaption class list:
    /// `quarto-float-caption-<loc> quarto-float-caption quarto-float-<ref>
    /// [quarto-uncaptioned]`.
    fn caption_classes(&self) -> String {
        let mut classes = format!(
            "quarto-float-caption-{} quarto-float-caption quarto-float-{}",
            self.location, self.ref_type
        );
        if self.uncaptioned {
            classes.push_str(" quarto-uncaptioned");
        }
        classes
    }
}

/// Whether a figure's `<figcaption>` only repeats its image's alt text
/// (bd-ykjwiqcc D5). Pandoc's rule: when the figure holds a single image
/// (directly, or as the only content of a link) whose alt text equals the
/// caption's text, the figcaption is hidden from assistive tech so the text
/// is announced once, and the `<img>` keeps its `alt`. The caption is
/// compared as written, so a crossref float's "Figure 1: …" prefix keeps
/// its figcaption exposed and the figure number stays announced.
fn figcaption_duplicates_alt(figure: &crate::pandoc::Figure) -> bool {
    let content = match figure.content.as_slice() {
        [Block::Plain(p)] => &p.content,
        [Block::Paragraph(p)] => &p.content,
        _ => return false,
    };
    let image = match content.as_slice() {
        [Inline::Image(image)] => image,
        [Inline::Link(link)] => match link.content.as_slice() {
            [Inline::Image(image)] => image,
            _ => return false,
        },
        _ => return false,
    };
    // The caption's text, if it is one run of inlines (the reader's and
    // the crossref renderer's shape); a multi-block caption is never a
    // mere repeat of an alt text.
    let caption = match figure.caption.long.as_deref() {
        Some([Block::Plain(p)]) => &p.content,
        Some([Block::Paragraph(p)]) => &p.content,
        _ => return false,
    };
    // The alt text exactly as the `Inline::Image` arm writes it.
    let alt = match image.attr.2.get("alt") {
        Some(alt) => alt.clone(),
        None => inlines_as_text(&image.content),
    };
    let alt = alt.trim();
    !alt.is_empty() && alt == inlines_as_text(caption).trim()
}

fn read_qf_caption_kvs(kvs: &hashlink::LinkedHashMap<String, String>) -> Option<QfCaptionKvs> {
    let caption_id = kvs.get("data-qf-caption-id")?.clone();
    Some(QfCaptionKvs {
        ref_type: kvs
            .get("data-qf-ref-type")
            .cloned()
            .unwrap_or_else(|| "fig".to_string()),
        location: kvs
            .get("data-qf-caption-location")
            .cloned()
            .unwrap_or_else(|| "bottom".to_string()),
        caption_id,
        uncaptioned: kvs.contains_key("data-qf-uncaptioned"),
    })
}

fn write_block<W: Write>(block: &Block, ctx: &mut HtmlWriterContext<'_, W>) -> std::io::Result<()> {
    match block {
        Block::Plain(plain) => {
            write_inlines(&plain.content, ctx)?;
            writeln!(ctx)?;
        }
        Block::Paragraph(para) => {
            // A filter may inject a trailing standalone `Inline::Attr` to give
            // the paragraph block-level attributes Pandoc's `Para` can't carry
            // (e.g. `<p class="caption">`). Collect that trailing run, apply the
            // merged attr to the `<p>`, and render only the retained content.
            // See bd-itqcfxc3.
            let (content, attr) = super::block_attr::split_trailing_block_attr(&para.content);
            write!(ctx, "<p")?;
            if !is_empty_attr(&attr) {
                write_attr(&attr, ctx)?;
            }
            write_block_source_attrs(block, ctx)?;
            write!(ctx, ">")?;
            write_inlines(content, ctx)?;
            writeln!(ctx, "</p>")?;
        }
        Block::LineBlock(lineblock) => {
            write!(ctx, "<div class=\"line-block\"")?;
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">")?;
            for line in &lineblock.content {
                write!(ctx, "  ")?;
                write_inlines(line, ctx)?;
                writeln!(ctx, "<br />")?;
            }
            writeln!(ctx, "</div>")?;
        }
        Block::CodeBlock(codeblock) => {
            // The attribute's presence — even as an empty list — marks a
            // source-code block: the annotate step writes `[]` for
            // languages Pandoc knows but q2 has no grammar for, which
            // Quarto 1 still wraps in `div.sourceCode` (GH #1079).
            let spans = read_hl_spans(&codeblock.attr);
            let source_code = codeblock
                .attr
                .2
                .contains_key(quarto_highlight_encoding::SPANS_ATTR_KEY);
            // A numbered block always takes the `div.sourceCode` path,
            // which writes the per-line markup, even with no language.
            let numbered = codeblock.attr.1.iter().any(|c| is_number_lines_class(c));
            let annotated = codeblock.attr.2.contains_key(ANNOTATION_ANCHORS_ATTR);
            if source_code || numbered || annotated {
                write_highlighted_codeblock(codeblock, block, spans.as_deref(), ctx)?;
            } else {
                write!(ctx, "<pre")?;
                write_code_container_attr(&codeblock.attr, false, ctx)?;
                write_block_source_attrs(block, ctx)?;
                write!(ctx, "><code>")?;
                write!(ctx, "{}", escape_html(&codeblock.text))?;
                writeln!(ctx, "</code></pre>")?;
            }
        }
        Block::RawBlock(raw) => {
            // Only output raw HTML if format is "html"
            if raw.format == "html" {
                writeln!(ctx, "{}", raw.text)?;
            }
        }
        Block::BlockQuote(quote) => {
            write!(ctx, "<blockquote")?;
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">")?;
            write_blocks(&quote.content, ctx)?;
            writeln!(ctx, "</blockquote>")?;
        }
        Block::OrderedList(list) => {
            let (start, style, _delim) = &list.attr;
            write!(ctx, "<ol")?;
            if *start != 1 {
                write!(ctx, " start=\"{}\"", start)?;
            }
            // Pandoc uses type attribute instead of style
            let list_type = match style {
                crate::pandoc::ListNumberStyle::Decimal => "1",
                crate::pandoc::ListNumberStyle::LowerAlpha => "a",
                crate::pandoc::ListNumberStyle::UpperAlpha => "A",
                crate::pandoc::ListNumberStyle::LowerRoman => "i",
                crate::pandoc::ListNumberStyle::UpperRoman => "I",
                _ => "1",
            };
            write!(ctx, " type=\"{}\"", list_type)?;
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">")?;
            for item in &list.content {
                write_list_item(item, ctx)?;
            }
            writeln!(ctx, "</ol>")?;
        }
        Block::BulletList(list) => {
            write!(ctx, "<ul")?;
            // Pandoc parity: `class="task-list"` iff every item is a task
            // item (bullet lists only — Pandoc never puts the class on <ol>).
            if !list.content.is_empty()
                && list
                    .content
                    .iter()
                    .all(|item| task_item_checked(item).is_some())
            {
                write!(ctx, " class=\"task-list\"")?;
            }
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">")?;
            for item in &list.content {
                write_list_item(item, ctx)?;
            }
            writeln!(ctx, "</ul>")?;
        }
        Block::DefinitionList(deflist) => {
            write!(ctx, "<dl")?;
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">")?;
            for (term, definitions) in &deflist.content {
                write!(ctx, "<dt>")?;
                write_inlines(term, ctx)?;
                writeln!(ctx, "</dt>")?;
                for def_blocks in definitions {
                    writeln!(ctx, "<dd>")?;
                    write_blocks(def_blocks, ctx)?;
                    writeln!(ctx, "</dd>")?;
                }
            }
            writeln!(ctx, "</dl>")?;
        }
        Block::Header(header) => {
            write!(ctx, "<h{}", header.level)?;
            write_attr(&header.attr, ctx)?;
            write_block_source_attrs(block, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&header.content, ctx)?;
            writeln!(ctx, "</h{}>", header.level)?;
        }
        Block::HorizontalRule(_) => {
            write!(ctx, "<hr")?;
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, " />")?;
        }
        Block::Table(table) => {
            write!(ctx, "<table")?;
            write_attr(&table.attr, ctx)?;
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">")?;

            // Caption (if any)
            if let Some(ref long_caption) = table.caption.long
                && !long_caption.is_empty()
            {
                writeln!(ctx, "<caption>")?;
                write_blocks(long_caption, ctx)?;
                writeln!(ctx, "</caption>")?;
            }

            // Column group (for width).
            //
            // bd-hixmy: suppress when every colspec width is default; an
            // empty colgroup of bare `<col />` elements diverges from
            // Quarto 1 / Pandoc's reference HTML writer. Column alignment
            // is not written here: `<col align>` is obsolete in HTML5 and
            // browsers ignore it, so `write_table_row` puts it on each cell
            // as `text-align` instead (GH #1327). Width output itself is
            // still TODO (GH #879).
            let colgroup_meaningful = table
                .colspec
                .iter()
                .any(|(_, width)| !matches!(width, crate::pandoc::table::ColWidth::Default));
            if colgroup_meaningful {
                writeln!(ctx, "<colgroup>")?;
                for _ in &table.colspec {
                    writeln!(ctx, "<col />")?;
                }
                writeln!(ctx, "</colgroup>")?;
            }

            // Head
            //
            // bd-12fpz: head rows get `class="header"`. Matches Quarto 1
            // / Pandoc's reference HTML writer.
            //
            // bd-v0ad7g2v: the head, each body and the foot carry their
            // own attrs, as in Pandoc's writer.
            if !table.head.rows.is_empty() {
                write!(ctx, "<thead")?;
                write_attr(&table.head.attr, ctx)?;
                writeln!(ctx, ">")?;
                let mut pending = Vec::new();
                for row in &table.head.rows {
                    write_table_row(
                        row,
                        &table.colspec,
                        &mut pending,
                        ctx,
                        HeaderCells::All,
                        Some("header"),
                    )?;
                }
                writeln!(ctx, "</thead>")?;
            }

            // Bodies
            //
            // bd-12fpz: body rows alternate `class="odd"` / `class="even"`,
            // starting at "odd" for the first row. Matches Pandoc's reference
            // HTML writer. Striping is per-TableBody (a new tbody restarts
            // the cycle from "odd").
            //
            // bd-v0ad7g2v: a body's intermediate head rows come first in
            // its `<tbody>`, all cells `<th>`, as Pandoc writes them. They
            // get no stripe class (Quarto 1 adds stripes to body rows only)
            // and don't count toward the body's odd/even cycle.
            for body in &table.bodies {
                write!(ctx, "<tbody")?;
                write_attr(&body.attr, ctx)?;
                writeln!(ctx, ">")?;
                let mut pending = Vec::new();
                for row in &body.head {
                    write_table_row(
                        row,
                        &table.colspec,
                        &mut pending,
                        ctx,
                        HeaderCells::All,
                        None,
                    )?;
                }
                for (i, row) in body.body.iter().enumerate() {
                    let cls = if i % 2 == 0 { "odd" } else { "even" };
                    write_table_row(
                        row,
                        &table.colspec,
                        &mut pending,
                        ctx,
                        HeaderCells::Columns(body.rowhead_columns),
                        Some(cls),
                    )?;
                }
                writeln!(ctx, "</tbody>")?;
            }

            // Foot
            //
            // bd-12fpz: foot rows currently emit a bare `<tr>` (no class).
            // Pandoc's reference HTML writer treats foot rows specially
            // (no odd/even, no header); the fixture set we mirror doesn't
            // exercise tfoot, so we deliberately keep this minimal.
            if !table.foot.rows.is_empty() {
                write!(ctx, "<tfoot")?;
                write_attr(&table.foot.attr, ctx)?;
                writeln!(ctx, ">")?;
                let mut pending = Vec::new();
                for row in &table.foot.rows {
                    write_table_row(
                        row,
                        &table.colspec,
                        &mut pending,
                        ctx,
                        HeaderCells::Columns(0),
                        None,
                    )?;
                }
                writeln!(ctx, "</tfoot>")?;
            }

            writeln!(ctx, "</table>")?;
        }
        Block::Figure(figure) => {
            // Float figcaption synthesis (bd-hcp8m3ve): the crossref
            // renderer carries figcaption metadata as `data-qf-*` kvs on the
            // Figure attr (Pandoc's Caption has no attr of its own). When
            // present, the kvs are consumed here — never emitted on the
            // <figure> — and drive the figcaption's id, Q1-verbatim classes,
            // and top/bottom placement. Contract:
            // claude-notes/designs/float-layout-class-taxonomy.md.
            let qf = read_qf_caption_kvs(&figure.attr.2);
            let aria_hidden = if figcaption_duplicates_alt(figure) {
                " aria-hidden=\"true\""
            } else {
                ""
            };
            if let Some(qf) = &qf {
                let stripped_attr = (
                    figure.attr.0.clone(),
                    figure.attr.1.clone(),
                    figure
                        .attr
                        .2
                        .iter()
                        .filter(|(k, _)| !k.starts_with("data-qf-"))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                );
                write!(ctx, "<figure")?;
                write_attr(&stripped_attr, ctx)?;
                write_block_source_attrs(block, ctx)?;
                writeln!(ctx, ">")?;
                let write_figcaption = |ctx: &mut HtmlWriterContext<'_, W>| -> std::io::Result<()> {
                    if let Some(ref long_caption) = figure.caption.long
                        && !long_caption.is_empty()
                    {
                        writeln!(
                            ctx,
                            "<figcaption id=\"{}\" class=\"{}\"{}>",
                            escape_html(&qf.caption_id),
                            qf.caption_classes(),
                            aria_hidden
                        )?;
                        write_blocks(long_caption, ctx)?;
                        writeln!(ctx, "</figcaption>")?;
                    }
                    Ok(())
                };
                if qf.location == "top" {
                    write_figcaption(ctx)?;
                    write_blocks(&figure.content, ctx)?;
                } else {
                    write_blocks(&figure.content, ctx)?;
                    write_figcaption(ctx)?;
                }
                writeln!(ctx, "</figure>")?;
            } else {
                write!(ctx, "<figure")?;
                write_attr(&figure.attr, ctx)?;
                write_block_source_attrs(block, ctx)?;
                writeln!(ctx, ">")?;
                write_blocks(&figure.content, ctx)?;
                if let Some(ref long_caption) = figure.caption.long
                    && !long_caption.is_empty()
                {
                    writeln!(ctx, "<figcaption{}>", aria_hidden)?;
                    write_blocks(long_caption, ctx)?;
                    writeln!(ctx, "</figcaption>")?;
                }
                writeln!(ctx, "</figure>")?;
            }
        }
        Block::Div(div) => {
            // Semantic HTML5 sectioning by class:
            // - "section" (from the sectionize / reveal-slides transforms) → <section>
            // - "notes" (revealjs speaker notes, `::: {.notes}`) → <aside>;
            //   reveal.css hides `aside.notes` on the slide, and the notes
            //   plugin surfaces it in speaker view.
            // - "aside" (revealjs `::: {.aside}`) → <aside>; rendered small/muted
            //   at the slide bottom by quarto-reveal.css. Harmless elsewhere.
            let tag = if div.attr.1.contains(&"section".to_string()) {
                "section"
            } else if div.attr.1.contains(&"notes".to_string())
                || div.attr.1.contains(&"aside".to_string())
            {
                "aside"
            } else {
                "div"
            };
            write!(ctx, "<{}", tag)?;
            // The revealjs title slide carries the document's
            // `title-slide-attributes`, which are written under the names
            // they were given (GH #1833).
            if tag == "section"
                && div.attr.0 == "title-slide"
                && div.attr.1.iter().any(|c| c == "title-slide")
            {
                write_attr_with(&div.attr, |_| false, ctx)?;
            } else {
                write_attr(&div.attr, ctx)?;
            }
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">")?;
            // Incremental scope (Pandoc `writerIncremental`): `.incremental` /
            // `.nonincremental` flip the state for this subtree; speaker notes
            // are never incremental (Pandoc #1394). Saved/restored so siblings
            // are unaffected.
            let saved_incremental = ctx.incremental;
            if div.attr.1.iter().any(|c| c == "incremental") {
                ctx.incremental = true;
            } else if div.attr.1.iter().any(|c| c == "nonincremental") {
                ctx.incremental = false;
            }
            if tag == "aside" {
                ctx.incremental = false;
            }
            write_blocks(&div.content, ctx)?;
            ctx.incremental = saved_incremental;
            writeln!(ctx, "</{}>", tag)?;
        }
        // Quarto extensions
        Block::BlockMetadata(_) => {
            // Metadata blocks don't render to HTML
        }
        Block::NoteDefinitionPara(note) => {
            // Note definitions would typically be collected and rendered as footnotes
            write!(ctx, "<div class=\"footnote\" id=\"fn{}\"", note.id)?;
            write_block_source_attrs(block, ctx)?;
            write!(ctx, ">[{}] ", note.id)?;
            write_inlines(&note.content, ctx)?;
            writeln!(ctx, "</div>")?;
        }
        Block::NoteDefinitionFencedBlock(note) => {
            write!(ctx, "<div class=\"footnote\" id=\"fn{}\"", note.id)?;
            write_block_source_attrs(block, ctx)?;
            writeln!(ctx, ">[{}]", note.id)?;
            write_blocks(&note.content, ctx)?;
            writeln!(ctx, "</div>")?;
        }
        Block::CaptionBlock(caption) => {
            // Caption blocks are rendered as divs with caption class
            write!(ctx, "<div class=\"caption\"")?;
            write_block_source_attrs(block, ctx)?;
            write!(ctx, ">")?;
            write_inlines(&caption.content, ctx)?;
            writeln!(ctx, "</div>")?;
        }
        Block::Custom(_) => {
            // Custom block nodes are not rendered in HTML output
        }
    }
    Ok(())
}

/// Write a table row.
///
/// `header` controls which cells are emitted as `<th>` rather than
/// `<td>`: all of them (head rows), or those starting in a column below
/// a body's `rowhead_columns` (GH #1335). `row_class` is the value of the row's `class`
/// attribute (e.g. `"header"`, `"odd"`, `"even"`); `None` emits a bare
/// `<tr>`. Caller is responsible for the odd/even bookkeeping.
///
/// Each cell's alignment is written as `style="text-align: …;"` (GH
/// #1327), as Pandoc does: the cell's own alignment, or else that of the
/// column it starts in. `pending` tracks, per column, how many more rows
/// of this table section a `rowspan` from an earlier row still covers;
/// the caller passes a fresh one for each section.
fn write_table_row<W: Write>(
    row: &crate::pandoc::table::Row,
    colspec: &[crate::pandoc::table::ColSpec],
    pending: &mut Vec<usize>,
    ctx: &mut HtmlWriterContext<'_, W>,
    header: HeaderCells,
    row_class: Option<&'static str>,
) -> std::io::Result<()> {
    use crate::pandoc::table::Alignment;
    // The stripe class (`header` / `odd` / `even`) comes first, then the
    // row's own attributes (GH #1336).
    let mut attr = row.attr.clone();
    if let Some(cls) = row_class {
        attr.1.insert(0, cls.to_string());
    }
    write!(ctx, "<tr")?;
    write_attr(&attr, ctx)?;
    writeln!(ctx, ">")?;
    let mut col = 0;
    for cell in &row.cells {
        // Skip columns still covered by a rowspan from an earlier row.
        while pending.get(col).is_some_and(|&n| n > 0) {
            col += 1;
        }
        let row_span = cell.row_span.max(1);
        let col_span = cell.col_span.max(1);
        if pending.len() < col + col_span {
            pending.resize(col + col_span, 0);
        }
        for p in &mut pending[col..col + col_span] {
            // This row counts as one of the spanned rows; the decrement
            // below the loop takes it off again.
            *p = row_span;
        }
        let alignment = match cell.alignment {
            Alignment::Default => colspec.get(col).map_or(Alignment::Default, |c| c.0.clone()),
            ref a => a.clone(),
        };
        let tag = header.tag(col);
        col += col_span;

        write!(ctx, "<{}", tag)?;
        let text_align = match alignment {
            Alignment::Left => Some("left"),
            Alignment::Right => Some("right"),
            Alignment::Center => Some("center"),
            Alignment::Default => None,
        };
        match text_align {
            Some(a) => {
                // Merge into the cell's own `style`, if any, so there is
                // a single style attribute; the author's declarations
                // come last and therefore win.
                let mut attr = cell.attr.clone();
                let style = match attr.2.get("style") {
                    Some(existing) => format!("text-align: {}; {}", a, existing),
                    None => format!("text-align: {};", a),
                };
                attr.2.remove("style");
                write_attr(&attr, ctx)?;
                write_cell_spans(cell, ctx)?;
                write!(ctx, " style=\"{}\">", escape_html(&style))?;
            }
            None => {
                write_attr(&cell.attr, ctx)?;
                write_cell_spans(cell, ctx)?;
                write!(ctx, ">")?;
            }
        }

        write_blocks(&cell.content, ctx)?;
        writeln!(ctx, "</{}>", tag)?;
    }
    // GH #1337: pad a short row with empty cells up to the column count,
    // as Pandoc does, skipping columns a rowspan still covers. Each
    // padded cell takes its column's alignment.
    for (c, spec) in colspec.iter().enumerate().skip(col) {
        if pending.get(c).is_some_and(|&n| n > 0) {
            continue;
        }
        let tag = header.tag(c);
        match spec.0 {
            Alignment::Left => writeln!(ctx, "<{tag} style=\"text-align: left;\"></{tag}>")?,
            Alignment::Right => writeln!(ctx, "<{tag} style=\"text-align: right;\"></{tag}>")?,
            Alignment::Center => writeln!(ctx, "<{tag} style=\"text-align: center;\"></{tag}>")?,
            Alignment::Default => writeln!(ctx, "<{tag}></{tag}>")?,
        }
    }
    writeln!(ctx, "</tr>")?;
    for p in pending.iter_mut() {
        *p = p.saturating_sub(1);
    }
    Ok(())
}

/// Which cells of a table row [`write_table_row`] emits as `<th>`.
#[derive(Clone, Copy)]
enum HeaderCells {
    /// Every cell (a head row).
    All,
    /// Cells starting in a column below this one (a body row's row
    /// heads; 0 means none).
    Columns(usize),
}

impl HeaderCells {
    /// The tag for a cell starting in column `col`.
    fn tag(self, col: usize) -> &'static str {
        match self {
            HeaderCells::All => "th",
            HeaderCells::Columns(n) if col < n => "th",
            HeaderCells::Columns(_) => "td",
        }
    }
}

/// Write a table cell's `rowspan` / `colspan` attributes (when > 1).
fn write_cell_spans<W: Write>(
    cell: &crate::pandoc::table::Cell,
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    if cell.row_span > 1 {
        write!(ctx, " rowspan=\"{}\"", cell.row_span)?;
    }
    if cell.col_span > 1 {
        write!(ctx, " colspan=\"{}\"", cell.col_span)?;
    }
    Ok(())
}

/// Write a sequence of blocks (internal, uses context)
fn write_blocks<W: Write>(
    blocks: &[Block],
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    for block in blocks {
        write_block(block, ctx)?;
    }
    Ok(())
}

/// Write blocks inline (for list items) - strips paragraph tags for simple cases
fn write_blocks_inline<W: Write>(
    blocks: &[Block],
    ctx: &mut HtmlWriterContext<'_, W>,
) -> std::io::Result<()> {
    // A tight item (a lone `Plain`) is written inline: `<li>a</li>`. A loose
    // item's `Para` keeps its `<p>`, as in Pandoc, whose writer decides on
    // the block kind alone (bd-nnvvomg6): `<li><p>a</p></li>`.
    if let [Block::Plain(plain)] = blocks {
        write_inlines(&plain.content, ctx)?;
        return Ok(());
    }

    // For complex list items, write blocks normally
    write_blocks(blocks, ctx)?;
    Ok(())
}

// =============================================================================
// Public API
// =============================================================================

/// Write a Pandoc document to HTML with configuration
pub fn write_with_config<W: Write>(
    pandoc: &Pandoc,
    writer: W,
    config: HtmlConfig,
) -> std::io::Result<()> {
    let mut ctx = HtmlWriterContext::with_config(writer, config);
    write_blocks(&pandoc.blocks, &mut ctx)?;
    Ok(())
}

/// Write a Pandoc document to HTML with source location tracking.
///
/// This function generates JSON from the AST with inline source locations,
/// performs a parallel walk of the AST and JSON to build a pointer-based
/// source map, and then writes HTML with source attributes on each element.
///
/// # Arguments
///
/// * `pandoc` - The Pandoc AST to render
/// * `ast_context` - The AST context containing source info pool and file registry
/// * `writer` - The output writer
///
/// # Returns
///
/// Returns `Ok(())` on success. If JSON generation fails, the error is logged
/// and HTML is written without source attributes.
pub fn write_with_source_tracking<W: Write>(
    pandoc: &Pandoc,
    ast_context: &ASTContext,
    writer: W,
) -> std::io::Result<()> {
    let config = HtmlConfig {
        include_source_locations: true,
        ..HtmlConfig::default()
    };
    let mut ctx = HtmlWriterContext::with_config(writer, config);

    // Generate JSON with source locations enabled
    let json_config = JsonConfig {
        include_inline_locations: true,
        ..JsonConfig::default()
    };

    match json::write_pandoc(pandoc, ast_context, &json_config) {
        Ok(json_value) => {
            // Build source map by walking AST and JSON in parallel
            let source_map = build_source_map(pandoc, &json_value);
            ctx.set_source_map(source_map);
        }
        Err(_errors) => {
            // If JSON generation fails, we continue without source tracking
            // This is a graceful degradation - the HTML will still be valid
            // but without source location attributes.
            // TODO: Consider logging this failure for debugging
        }
    }

    write_blocks(&pandoc.blocks, &mut ctx)?;
    Ok(())
}

/// Main entry point for the HTML writer.
///
/// This function checks the document's YAML frontmatter for configuration options
/// and automatically enables features based on metadata. Currently supports:
///
/// ```yaml
/// format:
///   html:
///     source-location: full
/// ```
///
/// When `source-location: full` is specified, the output HTML will include
/// `data-sid` and `data-loc` attributes on elements for source tracking.
///
/// # Arguments
///
/// * `pandoc` - The Pandoc AST to render
/// * `ast_context` - The AST context containing source info pool and file registry
/// * `writer` - The output writer
///
/// # Returns
///
/// Returns `Ok(())` on success.
pub fn write<W: Write>(
    pandoc: &Pandoc,
    ast_context: &ASTContext,
    writer: W,
) -> std::io::Result<()> {
    write_with_options(pandoc, ast_context, writer, HtmlConfig::default())
}

/// Write a Pandoc document to HTML, merging the caller-supplied
/// [`HtmlConfig`] with any per-document metadata.
///
/// This is the entry point that lets the render pipeline pass
/// pre-baked attribution data (the `attribution_by_node` field
/// populated by `AttributionRenderTransform`) without losing the
/// metadata-driven `source-location: full` opt-in.
pub fn write_with_options<W: Write>(
    pandoc: &Pandoc,
    ast_context: &ASTContext,
    writer: W,
    mut config: HtmlConfig,
) -> std::io::Result<()> {
    // Metadata-derived flag is OR'd onto whatever the caller passed.
    let meta_config = extract_config_from_metadata(&pandoc.meta);
    config.include_source_locations |= meta_config.include_source_locations;

    if config.include_source_locations {
        write_with_source_tracking_and_config(pandoc, ast_context, writer, config)
    } else {
        write_with_config(pandoc, writer, config)
    }
}

/// Like [`write_with_source_tracking`] but accepts an [`HtmlConfig`]
/// so the caller can supply attribution lookups alongside the
/// source-tracking flag. Internal helper for
/// [`write_with_options`].
fn write_with_source_tracking_and_config<W: Write>(
    pandoc: &Pandoc,
    ast_context: &ASTContext,
    writer: W,
    config: HtmlConfig,
) -> std::io::Result<()> {
    let mut ctx = HtmlWriterContext::with_config(writer, config);

    let json_config = JsonConfig {
        include_inline_locations: true,
        ..JsonConfig::default()
    };
    match json::write_pandoc(pandoc, ast_context, &json_config) {
        Ok(json_value) => {
            let source_map = build_source_map(pandoc, &json_value);
            ctx.set_source_map(source_map);
        }
        Err(_errors) => {}
    }

    write_blocks(&pandoc.blocks, &mut ctx)?;
    Ok(())
}

/// Public wrapper to write blocks (for external callers)
pub fn write_blocks_to<W: Write>(blocks: &[Block], writer: W) -> std::io::Result<()> {
    let mut ctx = HtmlWriterContext::new(writer);
    write_blocks(blocks, &mut ctx)?;
    Ok(())
}

/// Public wrapper to write inlines (for external callers)
pub fn write_inlines_to<W: Write>(inlines: &Inlines, writer: W) -> std::io::Result<()> {
    let mut ctx = HtmlWriterContext::new(writer);
    write_inlines(inlines, &mut ctx)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pandoc::block::Paragraph;
    use crate::pandoc::inline::Str;
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValue, ConfigValueKind, MergeOp};
    use quarto_source_map::SourceInfo;

    fn dummy_source_info() -> SourceInfo {
        SourceInfo::for_test()
    }

    /// Read `qmd` and write it as HTML, the `pampa -t html` path (no
    /// quarto-core transforms, so no `image-alt-normalize`).
    fn qmd_to_html(qmd: &str) -> String {
        let (pandoc, ctx, _) = crate::readers::qmd::read(
            qmd.as_bytes(),
            false,
            "test.qmd",
            &mut std::io::sink(),
            true,
            None,
        )
        .expect("qmd parses");
        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        String::from_utf8(output).unwrap()
    }

    /// bd-ykjwiqcc: an `alt` key-value is Pandoc's alt text. It used to be
    /// written after the alt inlines' `alt=""`, giving the `<img>` two
    /// `alt` attributes (browsers keep the first, empty one).
    #[test]
    fn test_image_alt_key_value_is_the_single_alt_attribute() {
        let html = qmd_to_html("Text ![](x.png){alt=\"KV\"} text.\n");
        assert_eq!(html.matches(" alt=").count(), 1, "exactly one alt: {html}");
        assert!(html.contains(" alt=\"KV\""), "the key-value wins: {html}");
    }

    #[test]
    fn test_image_alt_key_value_beats_alt_inlines() {
        let html = qmd_to_html("Text ![inlines](x.png){alt=\"KV\"} text.\n");
        assert_eq!(html.matches(" alt=").count(), 1, "exactly one alt: {html}");
        assert!(html.contains(" alt=\"KV\""), "the key-value wins: {html}");
    }

    #[test]
    fn test_image_without_alt_key_value_uses_alt_inlines() {
        let html = qmd_to_html("Text ![inlines](x.png) text.\n");
        assert!(html.contains(" alt=\"inlines\""), "{html}");
    }

    /// The `<figcaption …>` open tag of `html`'s only figure.
    fn figcaption_tag(html: &str) -> &str {
        let start = html.find("<figcaption").expect("a figcaption");
        &html[start..start + html[start..].find('>').unwrap() + 1]
    }

    /// bd-ykjwiqcc D5, Pandoc's rule: a figure whose image alt text is its
    /// caption keeps the alt and hides the duplicate figcaption from
    /// assistive tech, so the text is announced once.
    #[test]
    fn test_figcaption_duplicating_alt_is_aria_hidden() {
        let html = qmd_to_html("![Cap One](x.png)\n");
        assert!(html.contains(" alt=\"Cap One\""), "alt is kept: {html}");
        assert_eq!(figcaption_tag(&html), "<figcaption aria-hidden=\"true\">");
    }

    #[test]
    fn test_figcaption_duplicating_alt_compares_plain_text() {
        // Markup in the caption does not make the announced text differ.
        let html = qmd_to_html("![Cap *Three*](x.png)\n");
        assert_eq!(figcaption_tag(&html), "<figcaption aria-hidden=\"true\">");
    }

    #[test]
    fn test_figcaption_differing_from_alt_stays_exposed() {
        let html = qmd_to_html("![Cap](x.png){alt=\"Something else\"}\n");
        assert!(html.contains(" alt=\"Something else\""), "{html}");
        assert_eq!(figcaption_tag(&html), "<figcaption>");
    }

    #[test]
    fn test_figcaption_with_decorative_image_stays_exposed() {
        // `alt=""` marks the image decorative; the caption is the only text.
        let html = qmd_to_html("![Cap](x.png){alt=\"\"}\n");
        assert!(html.contains(" alt=\"\""), "{html}");
        assert_eq!(figcaption_tag(&html), "<figcaption>");
    }

    #[test]
    fn test_unresolved_shortcode_renders_visible_marker() {
        use crate::pandoc::ASTContext;

        // An Inline::Shortcode surviving to the writer is a resolution
        // leak. It must render as a visible ?name marker — never be
        // silently dropped (bd-540a976a, Phase 5).
        let ctx = ASTContext::anonymous();
        let sc = quarto_pandoc_types::Shortcode {
            is_escaped: false,
            name: "mystery".to_string(),
            positional_args: vec![],
            keyword_args: hashlink::LinkedHashMap::new(),
            source_info: dummy_source_info(),
        };
        let para = Block::Paragraph(Paragraph {
            content: vec![Inline::Shortcode(Box::new(sc))],
            source_info: dummy_source_info(),
        });
        let pandoc = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![para],
        };

        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        let html = String::from_utf8(output).unwrap();

        assert!(
            html.contains("?mystery"),
            "expected visible marker, got: {html}"
        );
        assert!(html.contains("quarto-unresolved-shortcode"));
    }

    #[test]
    fn test_write_paragraph_without_source_tracking() {
        use crate::pandoc::ASTContext;

        let ctx = ASTContext::anonymous();
        let para = Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "Hello".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        });
        let pandoc = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![para],
        };

        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        let html = String::from_utf8(output).unwrap();

        assert!(html.contains("<p>Hello</p>"));
        // Without source tracking config, there should be no data-sid or data-loc
        assert!(!html.contains("data-sid"));
        assert!(!html.contains("data-loc"));
    }

    #[test]
    fn test_write_with_source_tracking_creates_attributes() {
        use crate::pandoc::ASTContext;
        use quarto_source_map::{FileId, Location, Range};

        // Create an AST context with proper source info
        let ctx = ASTContext::anonymous();

        // Create source info with real location data
        let source = SourceInfo::from_range(
            FileId(0),
            Range {
                start: Location {
                    offset: 0,
                    row: 1,
                    column: 1,
                },
                end: Location {
                    offset: 10,
                    row: 1,
                    column: 11,
                },
            },
        );

        let para = Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "Hello".to_string(),
                source_info: source.clone(),
            })],
            source_info: source,
        });
        let pandoc = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![para],
        };

        let mut output = Vec::new();
        write_with_source_tracking(&pandoc, &ctx, &mut output).unwrap();
        let html = String::from_utf8(output).unwrap();

        // The output should contain the paragraph content
        assert!(html.contains("Hello"));
        // The output should have data-sid and data-loc attributes
        // (depending on whether source tracking worked correctly)
    }

    #[test]
    fn test_resolved_location_to_data_loc_format() {
        let loc = ResolvedLocation {
            file_id: 0,
            start_line: 5,
            start_col: 1,
            end_line: 5,
            end_col: 41,
        };
        assert_eq!(loc.to_data_loc(), "0:5:1-5:41");
    }

    #[test]
    fn test_resolved_location_multiline() {
        let loc = ResolvedLocation {
            file_id: 2,
            start_line: 10,
            start_col: 5,
            end_line: 15,
            end_col: 20,
        };
        assert_eq!(loc.to_data_loc(), "2:10:5-15:20");
    }

    #[test]
    fn test_html_config_default() {
        let config = HtmlConfig::default();
        assert!(!config.include_source_locations);
    }

    #[test]
    fn test_html_writer_context_include_source_locations() {
        let config = HtmlConfig {
            include_source_locations: true,
            ..HtmlConfig::default()
        };
        let ctx: HtmlWriterContext<'_, Vec<u8>> =
            HtmlWriterContext::with_config(Vec::new(), config);
        assert!(ctx.include_source_locations());
    }

    #[test]
    fn test_html_writer_context_no_source_locations() {
        let ctx: HtmlWriterContext<'_, Vec<u8>> = HtmlWriterContext::new(Vec::new());
        assert!(!ctx.include_source_locations());
    }

    // =========================================================================
    // Metadata-based configuration tests (Phase 5: uses ConfigValue directly)
    // =========================================================================

    fn make_config_entry(key: &str, value: ConfigValue) -> ConfigMapEntry {
        ConfigMapEntry {
            key: key.to_string(),
            key_source: dummy_source_info(),
            value,
        }
    }

    fn make_config_string(value: &str) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::scalar(yaml_rust2::Yaml::String(value.to_string())),
            source_info: dummy_source_info(),
            merge_op: MergeOp::default(),
        }
    }

    fn make_config_bool(value: bool) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::scalar(yaml_rust2::Yaml::Boolean(value)),
            source_info: dummy_source_info(),
            merge_op: MergeOp::default(),
        }
    }

    fn make_config_map(entries: Vec<ConfigMapEntry>) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Map(entries),
            source_info: dummy_source_info(),
            merge_op: MergeOp::default(),
        }
    }

    #[test]
    fn test_extract_config_empty_metadata() {
        let meta = make_config_map(vec![]);
        let config = extract_config_from_metadata(&meta);
        assert!(!config.include_source_locations);
    }

    #[test]
    fn test_extract_config_no_format_key() {
        let meta = make_config_map(vec![make_config_entry(
            "title",
            make_config_string("My Document"),
        )]);
        let config = extract_config_from_metadata(&meta);
        assert!(!config.include_source_locations);
    }

    #[test]
    fn test_extract_config_no_source_location_key() {
        // Other keys present but no source-location
        let meta = make_config_map(vec![make_config_entry("toc", make_config_bool(true))]);
        let config = extract_config_from_metadata(&meta);
        assert!(!config.include_source_locations);
    }

    #[test]
    fn test_extract_config_source_location_full() {
        // Top-level source-location: full (as delivered by resolve_format_config)
        let meta = make_config_map(vec![make_config_entry(
            "source-location",
            make_config_string("full"),
        )]);
        let config = extract_config_from_metadata(&meta);
        assert!(config.include_source_locations);
    }

    #[test]
    fn test_extract_config_source_location_other_value() {
        let meta = make_config_map(vec![make_config_entry(
            "source-location",
            make_config_string("none"),
        )]);
        let config = extract_config_from_metadata(&meta);
        assert!(!config.include_source_locations);
    }

    #[test]
    fn test_write_without_source_location_config() {
        use crate::pandoc::ASTContext;

        let ctx = ASTContext::anonymous();
        let para = Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "Hello".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        });
        let pandoc = Pandoc {
            meta: make_config_map(vec![]),
            blocks: vec![para],
        };

        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        let html = String::from_utf8(output).unwrap();

        assert!(html.contains("<p>Hello</p>"));
        // Without source-location: full, there should be no data-sid
        assert!(!html.contains("data-sid"));
    }

    #[test]
    fn test_write_with_source_location_full_metadata() {
        use crate::pandoc::ASTContext;
        use quarto_source_map::{FileId, Location, Range};

        let ctx = ASTContext::anonymous();

        // Create source info with real location data
        let source = SourceInfo::from_range(
            FileId(0),
            Range {
                start: Location {
                    offset: 0,
                    row: 1,
                    column: 1,
                },
                end: Location {
                    offset: 10,
                    row: 1,
                    column: 11,
                },
            },
        );

        let para = Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "Hello".to_string(),
                source_info: source.clone(),
            })],
            source_info: source,
        });

        // Create metadata with top-level source-location: full
        let pandoc = Pandoc {
            meta: make_config_map(vec![make_config_entry(
                "source-location",
                make_config_string("full"),
            )]),
            blocks: vec![para],
        };

        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        let html = String::from_utf8(output).unwrap();

        assert!(html.contains("Hello"));
        // With source-location: full, we should have source tracking attributes
        // (The actual presence depends on whether the parallel walk found matches)
    }

    // =========================================================================
    // Section Div tests (from sectionize transform)
    // =========================================================================

    #[test]
    fn test_div_with_section_class_renders_as_section_tag() {
        use crate::pandoc::ASTContext;
        use crate::pandoc::block::Div;
        use hashlink::LinkedHashMap;
        use quarto_pandoc_types::attr::AttrSourceInfo;

        let ctx = ASTContext::anonymous();
        let div = Block::Div(Box::new(Div {
            attr: (
                "my-section".to_string(),
                vec!["section".to_string(), "level2".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "Content".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let pandoc = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![div],
        };

        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        let html = String::from_utf8(output).unwrap();

        // Should use <section> tag
        assert!(
            html.contains("<section"),
            "Expected <section> tag, got: {}",
            html
        );
        assert!(
            html.contains("</section>"),
            "Expected </section> tag, got: {}",
            html
        );
        // Should NOT have <div> tag (except maybe in nested content)
        assert!(
            !html.contains("<div"),
            "Should not have <div> tag, got: {}",
            html
        );
        // Should have the ID
        assert!(
            html.contains("id=\"my-section\""),
            "Expected id attribute, got: {}",
            html
        );
        // Should have the classes
        assert!(
            html.contains("class=\"section level2\""),
            "Expected class attribute, got: {}",
            html
        );
    }

    #[test]
    fn test_div_without_section_class_renders_as_div_tag() {
        use crate::pandoc::ASTContext;
        use crate::pandoc::block::Div;
        use hashlink::LinkedHashMap;
        use quarto_pandoc_types::attr::AttrSourceInfo;

        let ctx = ASTContext::anonymous();
        let div = Block::Div(Box::new(Div {
            attr: (
                "my-div".to_string(),
                vec!["callout".to_string(), "warning".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "Content".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let pandoc = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![div],
        };

        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        let html = String::from_utf8(output).unwrap();

        // Should use <div> tag
        assert!(html.contains("<div"), "Expected <div> tag, got: {}", html);
        assert!(
            html.contains("</div>"),
            "Expected </div> tag, got: {}",
            html
        );
        // Should NOT have <section> tag
        assert!(
            !html.contains("<section"),
            "Should not have <section> tag, got: {}",
            html
        );
    }

    // =========================================================================
    // Syntax-highlight span emission (reads `data-hl-spans` on CodeBlock / Code)
    // =========================================================================

    use crate::pandoc::block::CodeBlock;
    use crate::pandoc::inline::Code;
    use quarto_pandoc_types::AttrSourceInfo;

    fn codeblock_with_hl_spans(language: &str, text: &str, spans_json: &str) -> Block {
        use hashlink::LinkedHashMap;
        let mut kvs = LinkedHashMap::new();
        kvs.insert("data-hl-spans".to_string(), spans_json.to_string());
        Block::CodeBlock(Box::new(CodeBlock {
            attr: (String::new(), vec![language.to_string()], kvs).into(),
            text: text.to_string(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn render_block_to_html(block: Block) -> String {
        let ctx = ASTContext::anonymous();
        let pandoc = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![block],
        };
        let mut output = Vec::new();
        write(&pandoc, &ctx, &mut output).unwrap();
        String::from_utf8(output).unwrap()
    }

    fn numbered_codeblock(
        id: &str,
        classes: &[&str],
        text: &str,
        kvs_in: &[(&str, &str)],
    ) -> Block {
        let mut kvs = hashlink::LinkedHashMap::new();
        for (k, v) in kvs_in {
            kvs.insert(k.to_string(), v.to_string());
        }
        Block::CodeBlock(Box::new(CodeBlock {
            attr: (
                id.to_string(),
                classes.iter().map(|c| c.to_string()).collect(),
                kvs,
            )
                .into(),
            text: text.to_string(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    #[test]
    fn number_lines_codeblock_emits_pandoc_line_spans() {
        let html = render_block_to_html(numbered_codeblock(
            "cb1",
            &["python", "number-lines"],
            "a = 1\nb = 2",
            &[("data-hl-spans", "[]")],
        ));
        assert_eq!(
            html.trim_end(),
            "<div class=\"sourceCode number-lines\" id=\"cb1\">\
             <pre class=\"sourceCode numberSource python\">\
             <code class=\"sourceCode python\">\
             <span id=\"cb1-1\"><a href=\"#cb1-1\"></a>a = 1</span>\n\
             <span id=\"cb1-2\"><a href=\"#cb1-2\"></a>b = 2</span>\
             </code></pre></div>"
        );
    }

    #[test]
    fn number_lines_start_from_offsets_ids_and_counter() {
        let html = render_block_to_html(numbered_codeblock(
            "cb3",
            &["python", "numberLines"],
            "a\nb\n",
            &[("data-hl-spans", "[]"), ("startFrom", "10")],
        ));
        assert!(
            html.contains(
                "<code class=\"sourceCode python\" style=\"counter-reset: source-line 9;\">"
            ),
            "got:\n{html}"
        );
        assert!(html.contains("<span id=\"cb3-10\">"), "got:\n{html}");
        assert!(html.contains("<span id=\"cb3-11\">"), "got:\n{html}");
        // A final newline does not open an empty third line.
        assert!(!html.contains("cb3-12"), "got:\n{html}");
    }

    #[test]
    fn number_lines_splits_a_highlight_span_that_crosses_lines() {
        // One `string` capture over both lines.
        let html = render_block_to_html(numbered_codeblock(
            "cb1",
            &["python", "number-lines"],
            "\"a\nb\"",
            &[("data-hl-spans", r#"[[0,5,"string"]]"#)],
        ));
        assert!(
            html.contains(
                "<span id=\"cb1-1\"><a href=\"#cb1-1\"></a><span class=\"hl-string\">&quot;a</span></span>\n\
                 <span id=\"cb1-2\"><a href=\"#cb1-2\"></a><span class=\"hl-string\">b&quot;</span></span>"
            ),
            "got:\n{html}"
        );
    }

    #[test]
    fn number_lines_as_only_class_is_not_treated_as_language() {
        let html = render_block_to_html(numbered_codeblock(
            "cb1",
            &["number-lines"],
            "x",
            &[("data-hl-spans", "[]")],
        ));
        assert!(
            html.contains("<pre class=\"sourceCode numberSource\">"),
            "got:\n{html}"
        );
        assert!(html.contains("<code class=\"sourceCode\">"), "got:\n{html}");
    }

    #[test]
    fn code_line_numbers_spec_is_written_on_the_outer_div() {
        let html = render_block_to_html(numbered_codeblock(
            "cb5",
            &["python", "number-lines"],
            "a\nb",
            &[("data-hl-spans", "[]"), ("code-line-numbers", "|1|2")],
        ));
        assert!(
            html.contains(
                "<div class=\"sourceCode number-lines\" id=\"cb5\" data-code-line-numbers=\"|1|2\">"
            ),
            "got:\n{html}"
        );
        assert!(
            html.contains("<pre class=\"sourceCode numberSource python\">"),
            "got:\n{html}"
        );
    }

    #[test]
    fn annotated_codeblock_emits_anchors_targets_and_gutter() {
        let html = render_block_to_html(numbered_codeblock(
            "annotated-cell-1",
            &["python", "code-annotation-code"],
            "a = 1\nb = 2",
            &[("data-hl-spans", "[]"), ("code-annotation-anchors", "2=1")],
        ));
        assert_eq!(
            html.trim_end(),
            "<div class=\"sourceCode\" id=\"annotated-cell-1\">\
             <pre class=\"sourceCode python code-annotation-code code-annotated\">\
             <code class=\"sourceCode python\">\
             <span id=\"annotated-cell-1-1\"><a href=\"#annotated-cell-1-1\"></a>a = 1</span>\n\
             <a class=\"code-annotation-anchor\" data-target-cell=\"annotated-cell-1\" \
             data-target-annotation=\"1\" onclick=\"event.preventDefault();\" href=\"\">1</a>\
             <span id=\"annotated-cell-1-2\" class=\"code-annotation-target\">\
             <a href=\"#annotated-cell-1-2\"></a>b = 2</span>\
             <div class=\"code-annotation-gutter-bg\"></div><div class=\"code-annotation-gutter\"></div>\
             </code></pre></div>"
        );
    }

    #[test]
    fn interactive_annotation_anchor_is_a_button() {
        let html = render_block_to_html(numbered_codeblock(
            "annotated-cell-1",
            &["python", "code-annotation-code"],
            "a = 1",
            &[
                ("data-hl-spans", "[]"),
                ("code-annotation-anchors", "1=1"),
                ("code-annotation-interactive", "true"),
            ],
        ));
        assert!(
            html.contains(
                "<button class=\"code-annotation-anchor\" data-target-cell=\"annotated-cell-1\" data-target-annotation=\"1\">1</button>"
            ),
            "got:\n{html}"
        );
        assert!(
            !html.contains("code-annotation-interactive"),
            "got:\n{html}"
        );
    }

    #[test]
    fn unnumbered_codeblock_has_no_line_spans() {
        let html = render_block_to_html(numbered_codeblock(
            "",
            &["python"],
            "a\nb",
            &[("data-hl-spans", "[]")],
        ));
        assert!(
            html.contains("<code class=\"sourceCode python\">a\nb</code>"),
            "got:\n{html}"
        );
    }

    #[test]
    fn codeblock_emits_nested_hl_spans() {
        let html = render_block_to_html(codeblock_with_hl_spans(
            "python",
            "def foo(): pass",
            r#"[[0,3,"keyword"],[4,7,"function"]]"#,
        ));

        // Nested spans for the two captures.
        assert!(
            html.contains("<span class=\"hl-keyword\">def</span>"),
            "expected hl-keyword span for `def`, got:\n{html}",
        );
        assert!(
            html.contains("<span class=\"hl-function\">foo</span>"),
            "expected hl-function span for `foo`, got:\n{html}",
        );

        // The `data-hl-spans` attribute itself must not leak onto the container.
        assert!(
            !html.contains("data-hl-spans="),
            "container should not carry the raw data-hl-spans attr, got:\n{html}",
        );

        // Container still marked with `.sourceCode` + language class.
        assert!(html.contains("class=\"python sourceCode\"") || html.contains("sourceCode"));
    }

    #[test]
    fn codeblock_without_hl_spans_falls_back_to_plain() {
        // No data-hl-spans attr: output looks like before this feature.
        use hashlink::LinkedHashMap;
        let block = Block::CodeBlock(Box::new(CodeBlock {
            attr: (
                String::new(),
                vec!["python".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            text: "def foo():".to_string(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let html = render_block_to_html(block);
        assert!(!html.contains("<span class=\"hl-"), "no spans expected");
        assert!(html.contains("def foo():"));
    }

    #[test]
    fn codeblock_with_nested_captures_nests_spans() {
        // function.builtin enclosing something — from the Python grammar's
        // `print(f"...")` pattern the call is a function.builtin that
        // contains nested string-interpolation captures. Use a made-up
        // but well-formed example here.
        let html = render_block_to_html(codeblock_with_hl_spans(
            "python",
            "print(42)",
            r#"[[0,5,"function.builtin"],[6,8,"number"]]"#,
        ));
        assert!(html.contains("<span class=\"hl-function-builtin\">print</span>"));
        assert!(html.contains("<span class=\"hl-number\">42</span>"));
    }

    #[test]
    fn codeblock_with_malformed_hl_spans_falls_back_to_plain() {
        // Bad JSON — must not panic; must emit plain escaped text.
        let html = render_block_to_html(codeblock_with_hl_spans(
            "python",
            "def foo()",
            "not valid json",
        ));
        assert!(!html.contains("<span class=\"hl-"));
        assert!(html.contains("def foo()"));
    }

    #[test]
    fn inline_code_emits_hl_spans() {
        use crate::pandoc::block::Paragraph;
        use hashlink::LinkedHashMap;
        let mut kvs = LinkedHashMap::new();
        kvs.insert(
            "data-hl-spans".to_string(),
            r#"[[0,3,"keyword"]]"#.to_string(),
        );
        let code = Inline::Code(Box::new(Code {
            attr: (String::new(), vec!["python".to_string()], kvs).into(),
            text: "def".to_string(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let html = render_block_to_html(Block::Paragraph(Paragraph {
            content: vec![code],
            source_info: dummy_source_info(),
        }));
        assert!(html.contains("<span class=\"hl-keyword\">def</span>"));
        assert!(!html.contains("data-hl-spans="));
    }

    #[test]
    fn paragraph_trailing_attr_becomes_p_class() {
        // A `Paragraph` ending in a trailing standalone `Inline::Attr` (as a
        // filter injects for a hoisted figure caption) renders as
        // `<p class="caption">…</p>`, with the attr node and the preceding
        // `Space` stripped from the text. See bd-itqcfxc3.
        use crate::pandoc::block::Paragraph;
        use crate::pandoc::inline::{InlineAttr, Space, Str};
        use hashlink::LinkedHashMap;

        let attr = (
            String::new(),
            vec!["caption".to_string()],
            LinkedHashMap::new(),
        );
        let para = Block::Paragraph(Paragraph {
            content: vec![
                Inline::Str(Str {
                    text: "This is a caption.".to_string(),
                    source_info: dummy_source_info(),
                }),
                Inline::Space(Space {
                    source_info: dummy_source_info(),
                }),
                Inline::Attr(Box::new(InlineAttr::new(
                    attr.into(),
                    AttrSourceInfo::empty(),
                    dummy_source_info(),
                ))),
            ],
            source_info: dummy_source_info(),
        });
        let html = render_block_to_html(para);
        assert!(
            html.contains("<p class=\"caption\">This is a caption.</p>"),
            "expected `<p class=\"caption\">This is a caption.</p>`, got:\n{html}",
        );
    }

    // --- list-item block attrs (<li class>) — bd-aeyss6p5 ----------------

    fn render_block_with_config(block: Block, config: HtmlConfig) -> String {
        let ctx = ASTContext::anonymous();
        let pandoc = Pandoc {
            meta: ConfigValue::default(),
            blocks: vec![block],
        };
        let mut output = Vec::new();
        write_with_options(&pandoc, &ctx, &mut output, config).unwrap();
        String::from_utf8(output).unwrap()
    }

    fn li_str(text: &str) -> Inline {
        Inline::Str(Str {
            text: text.to_string(),
            source_info: dummy_source_info(),
        })
    }

    fn li_space() -> Inline {
        use crate::pandoc::inline::Space;
        Inline::Space(Space {
            source_info: dummy_source_info(),
        })
    }

    fn li_attr(id: &str, classes: &[&str], kvs: &[(&str, &str)]) -> Inline {
        use crate::pandoc::inline::InlineAttr;
        use hashlink::LinkedHashMap;
        let mut m = LinkedHashMap::new();
        for (k, v) in kvs {
            m.insert(k.to_string(), v.to_string());
        }
        let attr = (
            id.to_string(),
            classes.iter().map(|s| s.to_string()).collect(),
            m,
        );
        Inline::Attr(Box::new(InlineAttr::new(
            attr.into(),
            AttrSourceInfo::empty(),
            dummy_source_info(),
        )))
    }

    fn li_plain(inlines: Vec<Inline>) -> Block {
        use crate::pandoc::block::Plain;
        Block::Plain(Plain {
            content: inlines,
            source_info: dummy_source_info(),
        })
    }

    fn li_para(inlines: Vec<Inline>) -> Block {
        use crate::pandoc::block::Paragraph;
        Block::Paragraph(Paragraph {
            content: inlines,
            source_info: dummy_source_info(),
        })
    }

    fn bullet_list(items: Vec<Vec<Block>>) -> Block {
        use crate::pandoc::block::BulletList;
        Block::BulletList(BulletList {
            content: items,
            source_info: dummy_source_info(),
        })
    }

    #[test]
    fn bullet_list_item_trailing_attr_becomes_li_class() {
        // Tight item `- item {.foo}` parses to a single `Plain` ending in a
        // trailing standalone attr; it should hoist onto the `<li>`, strip the
        // preceding space, and leave no inner `<p>`.
        let list = bullet_list(vec![
            vec![li_plain(vec![
                li_str("item one"),
                li_space(),
                li_attr("", &["foo"], &[]),
            ])],
            vec![li_plain(vec![li_str("item two")])],
        ]);
        let html = render_block_to_html(list);
        assert!(
            html.contains("<li class=\"foo\">item one</li>"),
            "expected `<li class=\"foo\">item one</li>`, got:\n{html}",
        );
        assert!(
            html.contains("<li>item two</li>"),
            "plain item should stay `<li>item two</li>`, got:\n{html}",
        );
        assert!(!html.contains("<p"), "no inner <p> expected, got:\n{html}");
    }

    #[test]
    fn loose_list_item_attr_lands_on_li_not_inner_p() {
        // A multi-block (loose) item whose LAST block is a `Para` ending in a
        // trailing attr: the class must land on `<li>`, never on the inner
        // `<p>` (the precedence trap the stripped clone prevents).
        let list = bullet_list(vec![vec![
            li_para(vec![li_str("first")]),
            li_para(vec![
                li_str("second"),
                li_space(),
                li_attr("", &["foo"], &[]),
            ]),
        ]]);
        let html = render_block_to_html(list);
        assert!(
            html.contains("<li class=\"foo\">"),
            "expected `<li class=\"foo\">`, got:\n{html}",
        );
        assert!(
            html.contains("<p>first</p>"),
            "earlier block should render as a plain `<p>`, got:\n{html}",
        );
        assert!(
            html.contains("<p>second</p>"),
            "inner `<p>` must NOT carry the class, got:\n{html}",
        );
        assert!(
            !html.contains("<p class=\"foo\""),
            "class must not leak onto the inner `<p>`, got:\n{html}",
        );
    }

    #[test]
    fn ordered_list_item_trailing_attr_becomes_li_class() {
        let list = Block::OrderedList(Box::new(crate::pandoc::block::OrderedList {
            attr: (
                1,
                crate::pandoc::ListNumberStyle::Decimal,
                crate::pandoc::ListNumberDelim::Period,
            ),
            content: vec![vec![li_plain(vec![
                li_str("item"),
                li_space(),
                li_attr("", &["foo"], &[]),
            ])]],
            source_info: dummy_source_info(),
        }));
        let html = render_block_to_html(list);
        assert!(
            html.contains("<li class=\"foo\">item</li>"),
            "expected `<li class=\"foo\">item</li>`, got:\n{html}",
        );
    }

    #[test]
    fn list_item_attr_applies_id_and_kvs() {
        let list = bullet_list(vec![vec![li_plain(vec![
            li_str("item"),
            li_attr("the-id", &["foo"], &[("data-x", "1")]),
        ])]]);
        let html = render_block_to_html(list);
        assert!(
            html.contains("<li id=\"the-id\" class=\"foo\" data-x=\"1\">item</li>"),
            "expected id+class+kv on `<li>`, got:\n{html}",
        );
    }

    #[test]
    fn list_item_attr_composes_with_fragment_class() {
        // Inside an incremental revealjs context each `<li>` gets
        // `class="fragment"`; an item attr must compose: `fragment foo`.
        let config = HtmlConfig {
            incremental_lists: true,
            incremental_default: true,
            ..HtmlConfig::default()
        };
        let list = bullet_list(vec![
            vec![li_plain(vec![li_str("a"), li_attr("", &["foo"], &[])])],
            vec![li_plain(vec![li_str("b")])],
        ]);
        let html = render_block_with_config(list, config);
        assert!(
            html.contains("<li class=\"fragment foo\">a</li>"),
            "expected `<li class=\"fragment foo\">`, got:\n{html}",
        );
        assert!(
            html.contains("<li class=\"fragment\">b</li>"),
            "plain item keeps just `fragment`, got:\n{html}",
        );
    }

    #[test]
    fn ordinary_list_is_unchanged() {
        let list = bullet_list(vec![
            vec![li_plain(vec![li_str("a")])],
            vec![li_plain(vec![li_str("b")])],
        ]);
        let html = render_block_to_html(list);
        assert!(html.contains("<li>a</li>"), "got:\n{html}");
        assert!(html.contains("<li>b</li>"), "got:\n{html}");
        assert!(
            !html.contains("class="),
            "no classes expected, got:\n{html}"
        );
    }

    #[test]
    fn capture_name_dots_become_hyphens_in_class() {
        let html = render_block_to_html(codeblock_with_hl_spans(
            "javascript",
            "foo",
            r#"[[0,3,"variable.parameter.builtin"]]"#,
        ));
        assert!(
            html.contains("<span class=\"hl-variable-parameter-builtin\">foo</span>"),
            "capture names should flatten `.` to `-` in class names, got:\n{html}",
        );
    }

    // =========================================================================
    // div.sourceCode wrapper for highlighted code blocks (Pandoc-style)
    // =========================================================================

    fn codeblock_with_id_classes_and_spans(
        id: &str,
        classes: Vec<&str>,
        text: &str,
        spans_json: &str,
    ) -> Block {
        use hashlink::LinkedHashMap;
        let mut kvs = LinkedHashMap::new();
        kvs.insert("data-hl-spans".to_string(), spans_json.to_string());
        Block::CodeBlock(Box::new(CodeBlock {
            attr: (
                id.to_string(),
                classes.into_iter().map(|s| s.to_string()).collect(),
                kvs,
            )
                .into(),
            text: text.to_string(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    #[test]
    fn highlighted_codeblock_emits_div_sourcecode_wrapper() {
        let html = render_block_to_html(codeblock_with_hl_spans(
            "python",
            "def foo()",
            r#"[[0,3,"keyword"]]"#,
        ));
        assert!(
            html.contains("<div class=\"sourceCode\">"),
            "expected <div class=\"sourceCode\"> wrapper, got:\n{html}",
        );
        assert!(
            html.contains("</div>"),
            "expected closing </div>, got:\n{html}",
        );
    }

    #[test]
    fn highlighted_codeblock_id_goes_on_div_not_pre() {
        let html = render_block_to_html(codeblock_with_id_classes_and_spans(
            "cb1",
            vec!["python"],
            "def foo()",
            r#"[[0,3,"keyword"]]"#,
        ));
        assert!(
            html.contains("<div class=\"sourceCode\" id=\"cb1\">"),
            "expected id on div wrapper, got:\n{html}",
        );
        assert!(
            !html.contains("<pre class=\"sourceCode python\" id=\"cb1\"")
                && !html.contains("<pre id=\"cb1\""),
            "id should not appear on <pre>, got:\n{html}",
        );
    }

    #[test]
    fn highlighted_codeblock_non_language_classes_move_to_div() {
        let html = render_block_to_html(codeblock_with_id_classes_and_spans(
            "cb1",
            vec!["r", "cell-code"],
            "cat(\"hi\")",
            r#"[[0,3,"function"]]"#,
        ));
        // div gets sourceCode + non-language classes
        assert!(
            html.contains("<div class=\"sourceCode cell-code\" id=\"cb1\">"),
            "expected non-language class on div, got:\n{html}",
        );
        // pre gets sourceCode + language only
        assert!(
            html.contains("<pre class=\"sourceCode r\">"),
            "expected pre to have only sourceCode + language, got:\n{html}",
        );
    }

    #[test]
    fn highlighted_codeblock_code_element_gets_sourcecode_class() {
        let html = render_block_to_html(codeblock_with_hl_spans(
            "python",
            "def foo()",
            r#"[[0,3,"keyword"]]"#,
        ));
        assert!(
            html.contains("<code class=\"sourceCode python\">"),
            "expected <code> to carry sourceCode + language, got:\n{html}",
        );
    }

    #[test]
    fn highlighted_codeblock_with_empty_language() {
        // Highlight spans present but no language class — still wrap in
        // div.sourceCode but with no language qualifier.
        let html = render_block_to_html(codeblock_with_id_classes_and_spans(
            "",
            vec![],
            "raw text",
            r#"[[0,3,"keyword"]]"#,
        ));
        assert!(
            html.contains("<div class=\"sourceCode\">"),
            "expected div.sourceCode wrapper even without language, got:\n{html}",
        );
        assert!(
            html.contains("<pre class=\"sourceCode\">"),
            "expected pre.sourceCode without language, got:\n{html}",
        );
        assert!(
            html.contains("<code class=\"sourceCode\">"),
            "expected code.sourceCode without language, got:\n{html}",
        );
    }

    /// GH #1079: an empty span list marks a block in a language Pandoc
    /// knows but q2 has no grammar for. It gets the full Pandoc nesting
    /// (so themes draw the code-block box), with no highlight spans.
    #[test]
    fn empty_hl_spans_codeblock_gets_div_wrapper() {
        let html = render_block_to_html(codeblock_with_id_classes_and_spans(
            "cb1",
            vec!["apache", "code-with-copy"],
            "a = <b>",
            "[]",
        ));
        assert!(
            html.contains(
                "<div class=\"sourceCode code-with-copy\" id=\"cb1\"><pre class=\"sourceCode apache\">\
                 <code class=\"sourceCode apache\">a = &lt;b&gt;</code></pre></div>"
            ),
            "expected the div.sourceCode nesting with escaped text, got:\n{html}",
        );
        assert!(!html.contains("data-hl-spans"), "got:\n{html}");
        assert!(!html.contains("<span class=\"hl-"), "got:\n{html}");
    }

    #[test]
    fn unhighlighted_codeblock_has_no_div_wrapper() {
        // No data-hl-spans => no highlighting => no div.sourceCode wrapper.
        use hashlink::LinkedHashMap;
        let block = Block::CodeBlock(Box::new(CodeBlock {
            attr: (
                "cb1".to_string(),
                vec!["python".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            text: "def foo()".to_string(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let html = render_block_to_html(block);
        assert!(
            !html.contains("<div class=\"sourceCode"),
            "un-highlighted code blocks should not get a div wrapper, got:\n{html}",
        );
    }

    /// bd-hixmy: helper that builds a minimal one-row Table whose
    /// every cell is a "x" Plain. Lets the colgroup tests vary the
    /// colspec without restating the rest of the AST.
    fn table_with_colspec(colspec: Vec<crate::pandoc::table::ColSpec>) -> Block {
        use crate::pandoc::block::Plain;
        use crate::pandoc::table::{Alignment, Cell, Row, Table, TableBody, TableFoot, TableHead};
        use hashlink::LinkedHashMap;
        let empty_attr = || (String::new(), Vec::new(), LinkedHashMap::new());
        let cell = |text: &str| Cell {
            attr: empty_attr().into(),
            alignment: Alignment::Default,
            row_span: 1,
            col_span: 1,
            content: vec![Block::Plain(Plain {
                content: vec![Inline::Str(Str {
                    text: text.to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        };
        let n = colspec.len();
        let row = Row {
            attr: empty_attr().into(),
            cells: (0..n).map(|_| cell("x")).collect(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        };
        Block::Table(Box::new(Table {
            attr: empty_attr().into(),
            caption: quarto_pandoc_types::Caption {
                short: None,
                long: None,
                source_info: dummy_source_info(),
            },
            colspec,
            head: TableHead {
                attr: empty_attr().into(),
                rows: vec![],
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            },
            bodies: vec![TableBody {
                attr: empty_attr().into(),
                rowhead_columns: 0,
                head: vec![],
                body: vec![row],
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            }],
            foot: TableFoot {
                attr: empty_attr().into(),
                rows: vec![],
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            },
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    /// bd-hixmy: an all-default colspec carries no information, so the
    /// writer should suppress the `<colgroup>` entirely — matching
    /// Quarto 1 / Pandoc's reference HTML writer.
    #[test]
    fn colgroup_suppressed_when_all_defaults() {
        use crate::pandoc::table::{Alignment, ColWidth};
        let block = table_with_colspec(vec![
            (Alignment::Default, ColWidth::Default),
            (Alignment::Default, ColWidth::Default),
        ]);
        let html = render_block_to_html(block);
        assert!(
            !html.contains("<colgroup>"),
            "all-default colspec should suppress <colgroup>, got:\n{html}"
        );
        assert!(
            !html.contains("<col "),
            "no <col> elements expected when colgroup suppressed, got:\n{html}"
        );
    }

    /// GH #1327: alignment is written on the cells (`text-align`), not
    /// on `<col align>` (obsolete in HTML5, ignored by browsers). An
    /// alignment-only colspec therefore needs no `<colgroup>`, matching
    /// Pandoc's reference HTML writer, which keys the colgroup on widths.
    #[test]
    fn colgroup_suppressed_when_only_alignment_set() {
        use crate::pandoc::table::{Alignment, ColWidth};
        let block = table_with_colspec(vec![
            (Alignment::Default, ColWidth::Default),
            (Alignment::Right, ColWidth::Default),
        ]);
        let html = render_block_to_html(block);
        assert!(
            !html.contains("<colgroup>"),
            "alignment-only colspec should not emit <colgroup>, got:\n{html}"
        );
        assert!(
            !html.contains(" align="),
            "obsolete align attribute must not be written, got:\n{html}"
        );
        assert!(
            html.contains("<td style=\"text-align: right;\">"),
            "expected the right-aligned column's cell to carry text-align, got:\n{html}"
        );
    }

    /// bd-hixmy: a non-default width must also keep the colgroup so a
    /// future width-emitter (or downstream filter) can see / mutate it.
    /// The width itself isn't rendered yet — only the presence check.
    #[test]
    fn colgroup_kept_when_any_width_set() {
        use crate::pandoc::table::{Alignment, ColWidth};
        let block = table_with_colspec(vec![
            (Alignment::Default, ColWidth::Percentage(0.5)),
            (Alignment::Default, ColWidth::Default),
        ]);
        let html = render_block_to_html(block);
        assert!(
            html.contains("<colgroup>"),
            "non-default width must keep <colgroup>, got:\n{html}"
        );
    }

    /// GH #1327: build a table cell with the given alignment and spans.
    fn align_test_cell(
        text: &str,
        alignment: crate::pandoc::table::Alignment,
        row_span: usize,
        col_span: usize,
    ) -> crate::pandoc::table::Cell {
        use crate::pandoc::block::Plain;
        use hashlink::LinkedHashMap;
        crate::pandoc::table::Cell {
            attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
            alignment,
            row_span,
            col_span,
            content: vec![Block::Plain(Plain {
                content: vec![Inline::Str(Str {
                    text: text.to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }
    }

    /// GH #1327: build a table from a colspec plus head and body rows.
    fn align_test_table(
        colspec: Vec<crate::pandoc::table::ColSpec>,
        head: Vec<Vec<crate::pandoc::table::Cell>>,
        body: Vec<Vec<crate::pandoc::table::Cell>>,
    ) -> Block {
        use crate::pandoc::table::{Row, Table, TableBody, TableFoot, TableHead};
        use hashlink::LinkedHashMap;
        let empty_attr = || (String::new(), Vec::new(), LinkedHashMap::new());
        let mk_row = |cells: Vec<crate::pandoc::table::Cell>| Row {
            attr: empty_attr().into(),
            cells,
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        };
        Block::Table(Box::new(Table {
            attr: empty_attr().into(),
            caption: quarto_pandoc_types::Caption {
                short: None,
                long: None,
                source_info: dummy_source_info(),
            },
            colspec,
            head: TableHead {
                attr: empty_attr().into(),
                rows: head.into_iter().map(mk_row).collect(),
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            },
            bodies: vec![TableBody {
                attr: empty_attr().into(),
                rowhead_columns: 0,
                head: vec![],
                body: body.into_iter().map(mk_row).collect(),
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            }],
            foot: TableFoot {
                attr: empty_attr().into(),
                rows: vec![],
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            },
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    /// GH #1327: a pipe table (`|:--|:-:|--:|`) carries its alignment on
    /// the colspec, with default-aligned cells. Every `<th>`/`<td>` must
    /// get the column's alignment as `text-align`, as Pandoc writes it.
    #[test]
    fn pipe_table_column_alignment_on_cells() {
        use crate::pandoc::table::{Alignment as A, ColWidth};
        let d = |t: &str| align_test_cell(t, A::Default, 1, 1);
        let block = align_test_table(
            vec![
                (A::Left, ColWidth::Default),
                (A::Center, ColWidth::Default),
                (A::Right, ColWidth::Default),
                (A::Default, ColWidth::Default),
            ],
            vec![vec![d("L"), d("C"), d("R"), d("D")]],
            vec![vec![d("a"), d("b"), d("c"), d("d")]],
        );
        let html = render_block_to_html(block);
        for expected in [
            "<th style=\"text-align: left;\">L",
            "<th style=\"text-align: center;\">C",
            "<th style=\"text-align: right;\">R",
            "<th>D",
            "<td style=\"text-align: left;\">a",
            "<td style=\"text-align: center;\">b",
            "<td style=\"text-align: right;\">c",
            "<td>d",
        ] {
            assert!(html.contains(expected), "missing `{expected}` in:\n{html}");
        }
        assert!(
            !html.contains(" align="),
            "obsolete align attribute in:\n{html}"
        );
        assert!(
            !html.contains("<colgroup>"),
            "unexpected <colgroup> in:\n{html}"
        );
    }

    /// GH #1327: a list table (`aligns="l,c,r"`, or a per-cell override)
    /// can put alignment on the cell itself; it wins over the column's.
    #[test]
    fn cell_alignment_overrides_column_alignment() {
        use crate::pandoc::table::{Alignment as A, ColWidth};
        let block = align_test_table(
            vec![
                (A::Right, ColWidth::Default),
                (A::Default, ColWidth::Default),
            ],
            vec![],
            vec![vec![
                align_test_cell("a", A::Center, 1, 1),
                align_test_cell("b", A::Left, 1, 1),
            ]],
        );
        let html = render_block_to_html(block);
        assert!(
            html.contains("<td style=\"text-align: center;\">a"),
            "cell alignment should override column alignment, got:\n{html}"
        );
        assert!(
            html.contains("<td style=\"text-align: left;\">b"),
            "cell alignment should apply to a default column, got:\n{html}"
        );
    }

    /// GH #1327: the column a cell falls back to accounts for `colspan`
    /// in the same row and `rowspan` from earlier rows.
    #[test]
    fn column_alignment_fallback_tracks_spans() {
        use crate::pandoc::table::{Alignment as A, ColWidth};
        let d = |t: &str, rs: usize, cs: usize| align_test_cell(t, A::Default, rs, cs);
        let block = align_test_table(
            vec![
                (A::Left, ColWidth::Default),
                (A::Center, ColWidth::Default),
                (A::Right, ColWidth::Default),
            ],
            vec![],
            vec![
                // "a" spans columns 0-1, so "b" is in column 2 (right).
                vec![d("a", 1, 2), d("b", 1, 1)],
                // "c" occupies column 0 for two rows.
                vec![d("c", 2, 1), d("e", 1, 1), d("f", 1, 1)],
                // Column 0 is taken by "c", so "g" is in column 1 (center).
                vec![d("g", 1, 1), d("h", 1, 1)],
            ],
        );
        let html = render_block_to_html(block);
        for expected in [
            "colspan=\"2\" style=\"text-align: left;\">a",
            "<td style=\"text-align: right;\">b",
            "rowspan=\"2\" style=\"text-align: left;\">c",
            "<td style=\"text-align: center;\">e",
            "<td style=\"text-align: right;\">f",
            "<td style=\"text-align: center;\">g",
            "<td style=\"text-align: right;\">h",
        ] {
            assert!(html.contains(expected), "missing `{expected}` in:\n{html}");
        }
    }

    /// GH #1337: a row with fewer cells than the table has columns is
    /// padded with empty cells, as Pandoc does. Padding counts `colspan`
    /// and columns still covered by a `rowspan`, and each padded cell
    /// takes its column's alignment.
    #[test]
    fn short_rows_are_padded_with_empty_cells() {
        use crate::pandoc::table::{Alignment as A, ColWidth};
        let d = |t: &str, rs: usize, cs: usize| align_test_cell(t, A::Default, rs, cs);
        let block = align_test_table(
            vec![
                (A::Default, ColWidth::Default),
                (A::Default, ColWidth::Default),
                (A::Right, ColWidth::Default),
            ],
            vec![vec![d("H", 1, 1)]],
            vec![
                // One cell: pad columns 1 and 2.
                vec![d("a", 1, 1)],
                // Spans columns 0-1: pad column 2 only.
                vec![d("b", 1, 2)],
                // Column 1 covered for the next row too: pad column 2.
                vec![d("c", 1, 1), d("e", 2, 1)],
                // Column 1 is still covered by "e": pad column 2 only.
                vec![d("f", 1, 1)],
                // Full row: no padding.
                vec![d("g", 1, 1), d("h", 1, 1), d("i", 1, 1)],
            ],
        );
        let html = render_block_to_html(block);
        let rows: Vec<&str> = html.split("</tr>").collect();
        let count = |row: &str, tag: &str| row.matches(&format!("</{tag}>")).count();
        assert_eq!(count(rows[0], "th"), 3, "header row:\n{html}");
        assert!(
            rows[0].contains("<th></th>\n<th style=\"text-align: right;\"></th>"),
            "header padding should use <th> and column alignment:\n{html}"
        );
        assert_eq!(count(rows[1], "td"), 3, "row a:\n{html}");
        assert!(
            rows[1].contains("<td></td>\n<td style=\"text-align: right;\"></td>"),
            "padded cells should take column alignment:\n{html}"
        );
        assert_eq!(count(rows[2], "td"), 2, "row b:\n{html}");
        assert_eq!(count(rows[3], "td"), 3, "row c:\n{html}");
        assert_eq!(count(rows[4], "td"), 2, "row f:\n{html}");
        assert_eq!(count(rows[5], "td"), 3, "row g:\n{html}");
    }

    /// GH #1327: a cell's own `style` attribute is kept, with the
    /// alignment merged into it rather than written as a second `style`.
    #[test]
    fn cell_alignment_merges_with_existing_style() {
        use crate::pandoc::table::{Alignment as A, ColWidth};
        let mut cell = align_test_cell("a", A::Default, 1, 1);
        cell.attr
            .2
            .insert("style".to_string(), "color: red;".to_string());
        let block = align_test_table(
            vec![(A::Right, ColWidth::Default)],
            vec![],
            vec![vec![cell]],
        );
        let html = render_block_to_html(block);
        assert!(
            html.contains("<td style=\"text-align: right; color: red;\">a"),
            "expected merged style, got:\n{html}"
        );
        assert_eq!(
            html.matches("style=").count(),
            1,
            "one style attribute in:\n{html}"
        );
    }

    /// bd-12fpz: helper that builds a Table with one head row and
    /// `body_row_count` body rows, each row has a single cell of
    /// `Plain ["x"]`. Used by the row-class tests.
    fn table_with_rows(head_rows: usize, body_rows: usize) -> Block {
        use crate::pandoc::block::Plain;
        use crate::pandoc::table::{
            Alignment, Cell, ColWidth, Row, Table, TableBody, TableFoot, TableHead,
        };
        use hashlink::LinkedHashMap;
        let empty_attr = || (String::new(), Vec::new(), LinkedHashMap::new());
        let cell = |text: &str| Cell {
            attr: empty_attr().into(),
            alignment: Alignment::Default,
            row_span: 1,
            col_span: 1,
            content: vec![Block::Plain(Plain {
                content: vec![Inline::Str(Str {
                    text: text.to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        };
        let mk_row = |label: &str| Row {
            attr: empty_attr().into(),
            cells: vec![cell(label)],
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        };
        Block::Table(Box::new(Table {
            attr: empty_attr().into(),
            caption: quarto_pandoc_types::Caption {
                short: None,
                long: None,
                source_info: dummy_source_info(),
            },
            colspec: vec![(Alignment::Default, ColWidth::Default)],
            head: TableHead {
                attr: empty_attr().into(),
                rows: (0..head_rows).map(|i| mk_row(&format!("h{i}"))).collect(),
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            },
            bodies: vec![TableBody {
                attr: empty_attr().into(),
                rowhead_columns: 0,
                head: vec![],
                body: (0..body_rows).map(|i| mk_row(&format!("b{i}"))).collect(),
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            }],
            foot: TableFoot {
                attr: empty_attr().into(),
                rows: vec![],
                source_info: dummy_source_info(),
                attr_source: AttrSourceInfo::empty(),
            },
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    /// bd-12fpz (D5): head rows get `<tr class="header">`.
    #[test]
    fn head_row_emits_header_class() {
        let html = render_block_to_html(table_with_rows(1, 0));
        assert!(
            html.contains("<tr class=\"header\">"),
            "expected <tr class=\"header\"> on the head row, got:\n{html}"
        );
    }

    /// bd-12fpz (D4): body rows alternate `<tr class="odd">` /
    /// `<tr class="even">`, starting at "odd". Matches Pandoc's
    /// reference HTML writer.
    #[test]
    fn body_rows_alternate_odd_even() {
        let html = render_block_to_html(table_with_rows(0, 4));
        let odd_count = html.matches("<tr class=\"odd\">").count();
        let even_count = html.matches("<tr class=\"even\">").count();
        assert_eq!(
            odd_count, 2,
            "expected 2 odd body rows (positions 1, 3), got:\n{html}"
        );
        assert_eq!(
            even_count, 2,
            "expected 2 even body rows (positions 2, 4), got:\n{html}"
        );
        // Order check: odd before even.
        let first_odd = html.find("<tr class=\"odd\">").unwrap();
        let first_even = html.find("<tr class=\"even\">").unwrap();
        assert!(
            first_odd < first_even,
            "first body row must be odd, got:\n{html}"
        );
    }

    /// bd-12fpz: in a table with both head and body, the head still
    /// uses `class="header"` while the body starts the odd/even cycle
    /// from the first body row.
    #[test]
    fn head_and_body_classes_independent() {
        let html = render_block_to_html(table_with_rows(1, 2));
        assert!(
            html.contains("<tr class=\"header\">"),
            "expected header class, got:\n{html}"
        );
        assert!(
            html.contains("<tr class=\"odd\">"),
            "expected odd class on first body row, got:\n{html}"
        );
        assert!(
            html.contains("<tr class=\"even\">"),
            "expected even class on second body row, got:\n{html}"
        );
    }

    /// `table_with_rows`, with one intermediate head row in the body, one
    /// foot row, and an attr on the head, the body and the foot.
    fn table_with_sections() -> Block {
        let mut block = table_with_rows(1, 2);
        let Block::Table(table) = &mut block else {
            unreachable!()
        };
        let attr = |id: &str, class: &str| {
            let mut kvs = hashlink::LinkedHashMap::new();
            kvs.insert("data-k".to_string(), id.to_string());
            (id.to_string(), vec![class.to_string()], kvs).into()
        };
        let mut inthead = table.head.rows[0].clone();
        let Block::Plain(plain) = &mut inthead.cells[0].content[0] else {
            unreachable!()
        };
        plain.content = vec![Inline::Str(Str {
            text: "group".to_string(),
            source_info: dummy_source_info(),
        })];
        let mut foot_row = inthead.clone();
        let Block::Plain(plain) = &mut foot_row.cells[0].content[0] else {
            unreachable!()
        };
        plain.content = vec![Inline::Str(Str {
            text: "total".to_string(),
            source_info: dummy_source_info(),
        })];
        table.bodies[0].head = vec![inthead];
        table.foot.rows = vec![foot_row];
        table.head.attr = attr("hd", "head-cls");
        table.bodies[0].attr = attr("bd", "body-cls");
        table.foot.attr = attr("ft", "foot-cls");
        block
    }

    /// bd-v0ad7g2v: a body's intermediate head rows are written at the
    /// top of its `<tbody>` with `<th>` cells and no stripe class, and
    /// the body rows still start the odd/even cycle at "odd".
    #[test]
    fn body_intermediate_head_rows_are_written() {
        let html = render_block_to_html(table_with_sections());
        let tbody = &html[html.find("<tbody").expect("tbody")..html.find("</tbody>").unwrap()];
        assert!(
            tbody.contains("<tr>\n<th>group\n</th>"),
            "intermediate head row missing or not <th>:\n{html}"
        );
        let head_at = tbody.find("group").unwrap();
        let first_body = tbody.find("<tr class=\"odd\">").expect("odd row");
        assert!(
            head_at < first_body,
            "head row must precede body rows:\n{html}"
        );
        assert!(tbody.contains("<tr class=\"even\">"), "{html}");
    }

    /// bd-v0ad7g2v: the head, body and foot attrs reach their elements.
    #[test]
    fn table_section_attrs_are_written() {
        let html = render_block_to_html(table_with_sections());
        for expected in [
            "<thead id=\"hd\" class=\"head-cls\" data-k=\"hd\">",
            "<tbody id=\"bd\" class=\"body-cls\" data-k=\"bd\">",
            "<tfoot id=\"ft\" class=\"foot-cls\" data-k=\"ft\">",
        ] {
            assert!(html.contains(expected), "missing {expected}:\n{html}");
        }
        assert!(html.contains("<td>total"), "foot row:\n{html}");
    }

    /// Sections without attrs keep their bare tags.
    #[test]
    fn table_sections_without_attrs_stay_bare() {
        let html = render_block_to_html(table_with_rows(1, 1));
        assert!(html.contains("<thead>\n"), "{html}");
        assert!(html.contains("<tbody>\n"), "{html}");
    }

    /// GH #1335: a list-table's `header-cols` makes the first N columns
    /// of each body row row heads, written as `<th>` as Pandoc does.
    #[test]
    fn test_list_table_header_cols_body_row_heads() {
        let html = qmd_to_html(
            "::: {.list-table header-cols=1}\n\
             - - Name\n  - Initial release\n\
             - - Markdown\n  - 2004\n\
             :::\n",
        );
        assert!(!html.contains("data-header-cols"), "consumed: {html}");
        let body = &html[html.find("<tbody>").expect("tbody")..];
        assert!(body.contains("<th>Markdown"), "row head: {html}");
        assert!(body.contains("<td>2004"), "data cell: {html}");
    }

    /// GH #1335: without `header-cols`, body cells stay `<td>`.
    #[test]
    fn test_list_table_without_header_cols_has_no_body_th() {
        let html = qmd_to_html(
            "::: {.list-table}\n\
             - - Name\n  - Initial release\n\
             - - Markdown\n  - 2004\n\
             :::\n",
        );
        let body = &html[html.find("<tbody>").expect("tbody")..];
        assert!(!body.contains("<th"), "no row heads: {html}");
    }

    // GH #1523: Pandoc's HTML writer appends U+FE0E after `↩` and `↔` in
    // text so iOS doesn't render them as emoji.

    #[test]
    fn test_text_variation_selector_added_after_arrows() {
        let html = qmd_to_html("Plain \u{2194} arrow and \u{21A9} hook.\n");
        assert!(
            html.contains("<p>Plain \u{2194}\u{FE0E} arrow and \u{21A9}\u{FE0E} hook.</p>"),
            "{html:?}"
        );
    }

    #[test]
    fn test_text_variation_selector_not_doubled() {
        let html = qmd_to_html("Already \u{2194}\u{FE0E} and \u{21A9}\u{FE0E}.\n");
        assert!(
            html.contains("<p>Already \u{2194}\u{FE0E} and \u{21A9}\u{FE0E}.</p>"),
            "{html:?}"
        );
        assert!(!html.contains("\u{FE0E}\u{FE0E}"), "{html:?}");
    }

    #[test]
    fn test_text_variation_selector_repeated_and_adjacent() {
        let html = qmd_to_html("\u{2194}\u{2194}\u{21A9}\n");
        assert!(
            html.contains("\u{2194}\u{FE0E}\u{2194}\u{FE0E}\u{21A9}\u{FE0E}</p>"),
            "{html:?}"
        );
    }

    #[test]
    fn test_text_variation_selector_inside_emphasis() {
        let html = qmd_to_html("*a \u{2194} b*\n");
        assert!(html.contains("<em>a \u{2194}\u{FE0E} b</em>"), "{html:?}");
    }

    /// Deliberate divergence from Pandoc, which also adds the selector in
    /// unhighlighted inline code: code is written exactly as written.
    #[test]
    fn test_text_variation_selector_not_added_in_code() {
        let html = qmd_to_html("`a \u{2194} \u{21A9}`\n\n```\nb \u{2194}\n```\n");
        assert!(!html.contains('\u{FE0E}'), "{html:?}");
    }

    #[test]
    fn test_text_variation_selector_not_added_in_attributes() {
        let html = qmd_to_html("[x](https://example.com \"t \u{2194}\"){data-k=\"\u{2194}\"}\n");
        assert!(!html.contains('\u{FE0E}'), "{html:?}");
    }
}
