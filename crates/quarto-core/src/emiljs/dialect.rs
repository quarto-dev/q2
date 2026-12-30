/*
 * emiljs/dialect.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! Writes blocks in emil.js's Markdown dialect.
//!
//! The dialect is close to qmd: fenced divs, bracketed spans and `{...}`
//! attributes are Pandoc's. So leaf blocks go through pampa's qmd writer.
//! This module writes what differs:
//!
//! - **Fenced divs.** emil.js needs an outer fence to be longer than the
//!   fences inside it; with equal counts it silently builds another structure
//!   (posit-dev/emil.js#606). Each div gets three colons plus one per level of
//!   div nested inside it.
//! - **Attributes.** emil.js reserves bare `left`/`top`/`width`/`height` for
//!   positioning and reads them as numbers, so simple values are written
//!   unquoted. An unquoted comma is kept too (`crop=25,0,25,0`): the editor
//!   does not read the quoted form (posit-dev/emil.js#607).
//! - **Raw HTML.** A block becomes a `{=html}` fence, which emil.js passes
//!   through. Inline HTML is written as is; the qmd writer's
//!   `` `<b>`{=html} `` form is not read by emil.js.
//! - **Code blocks** keep their language and nothing else.
//! - **Rules** inside a block are `<hr>`: a `***` line is a slide break and a
//!   `---` line opens YAML.
//!
//! The fixups follow Quarto 1's `quarto-post/emiljs.lua`.
//!
//! ## Verbatim copying
//!
//! Every reformatted byte is a byte the reverse pass (canvas edit back to
//! qmd) has to explain. So where the author's own text already says the
//! same thing in the dialect, [`DialectWriter::write_blocks_mapped`] copies
//! it instead of writing the block anew, and records which is which in
//! [`super::sidecar`] segments. A block is copied when it comes from the
//! main file and either
//!
//! - writing it gives its source text exactly, or
//! - it uses only syntax the two dialects share (paragraphs, headings,
//!   lists, quotes; emphasis, code, math, links, spans), its text is spelled
//!   in the source as it is in the tree (no smart punctuation, no entities),
//!   and its source text alone parses back to the same block.
//!
//! The second test is what catches a block a transform changed (a link
//! rewritten to `.html`, a resolved shortcode): its source no longer says
//! what the tree says.

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::attr::AttrTuple;
use quarto_pandoc_types::block::{Block, Div, Paragraph};
use quarto_pandoc_types::inline::{Inline, Inlines, Str};
use quarto_source_map::SourceInfo;

use super::sidecar::{Piece, Span};

/// Private-use characters that bracket a placeholder for text the qmd writer
/// must not touch (inline raw HTML). The writer sees an ordinary `Str`; the
/// placeholder is replaced after writing.
const HOLE_OPEN: char = '\u{E000}';
const HOLE_CLOSE: char = '\u{E001}';

/// State for one deck: diagnostics, each reported once per kind (a long deck
/// would otherwise repeat the same message), and the verbatim text behind
/// each placeholder.
#[derive(Default)]
pub struct DialectWriter {
    pub diagnostics: Vec<DiagnosticMessage>,
    reported: Vec<&'static str>,
    holes: Vec<String>,
}

impl DialectWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Report an unsupported construct once per deck.
    pub fn warn_once(
        &mut self,
        kind: &'static str,
        code: &str,
        title: &str,
        problem: String,
        hint: Option<&str>,
        at: &SourceInfo,
    ) {
        if self.reported.contains(&kind) {
            return;
        }
        self.reported.push(kind);
        let mut b = DiagnosticMessageBuilder::warning(title)
            .with_code(code)
            .with_location(at.clone())
            .problem(problem);
        if let Some(h) = hint {
            b = b.add_hint(h);
        }
        self.diagnostics.push(b.build());
    }

    /// Write a run of blocks, separated by blank lines. No trailing newline.
    pub fn write_blocks(&mut self, blocks: &[Block]) -> String {
        let mut parts: Vec<String> = Vec::new();
        for block in blocks {
            let text = self.write_block(block);
            if !text.is_empty() {
                parts.push(text);
            }
        }
        parts.join("\n\n")
    }

    /// Write one block. No trailing newline; empty when the block writes
    /// nothing.
    pub fn write_block(&mut self, block: &Block) -> String {
        match block {
            Block::Div(div) => self.write_div(div),
            Block::CodeBlock(cb) => {
                let attr = clean_attr(&cb.attr, false);
                let lang = attr.1.first().cloned().unwrap_or_default();
                fenced(&lang, &cb.text)
            }
            Block::RawBlock(raw) => {
                if raw.format == "html" {
                    fenced("{=html}", raw.text.trim_end_matches('\n'))
                } else if raw.format == "markdown" || raw.format == "emiljs" {
                    raw.text.trim_end_matches('\n').to_string()
                } else {
                    String::new()
                }
            }
            Block::HorizontalRule(_) => "<hr>".to_string(),
            Block::Figure(_) => {
                let lowered = self.lower_figure(block);
                self.write_blocks(&lowered)
            }
            Block::BlockMetadata(mb) => {
                self.warn_once(
                    "metadata-position",
                    "Q-30-3",
                    "Metadata block is not slide options",
                    "A metadata block that is not at the start of a slide was left out of the deck."
                        .to_string(),
                    Some(
                        "Slide options go right after the slide's heading, or first in a slide \
                         that has no heading.",
                    ),
                    &mb.source_info,
                );
                String::new()
            }
            Block::Custom(node) => {
                let type_name = node.type_name.clone();
                self.warn_once(
                    "custom-node",
                    "Q-30-4",
                    "Construct not supported in emil.js decks",
                    format!("A `{type_name}` block was left out of the deck."),
                    None,
                    &node.source_info,
                );
                String::new()
            }
            other => self.write_leaf(other),
        }
    }

    fn write_div(&mut self, div: &Div) -> String {
        let mut attr = clean_attr(&div.attr, true);
        if attr.1.iter().any(|c| c == "column" || c == "row") {
            fix_percent_width(&mut attr);
        }
        let is_step = attr.1.iter().any(|c| c == "step");
        // Quarto leaves empty wrappers behind. An empty step is the
        // exception: it is a gate emil.js reads (SPEC A45).
        if div.content.is_empty() && !is_step {
            return String::new();
        }
        // A float as `crossref-render` leaves it: content, then the numbered
        // caption as the last paragraph. emil.js attaches a `{.caption}`
        // paragraph to the block before it, so the wrapper goes and the
        // caption is marked.
        if CAPTIONED_DIV_PREFIXES
            .iter()
            .any(|p| div.attr.0.starts_with(p))
            && div.content.len() >= 2
            && let Some(Block::Paragraph(caption)) = div.content.last()
        {
            let mut content: Vec<Block> = div.content[..div.content.len() - 1].to_vec();
            let mut inlines = caption.content.clone();
            inlines.push(self.hole(" {.caption}".to_string(), caption.source_info.clone()));
            content.push(Block::Paragraph(Paragraph {
                content: inlines,
                source_info: caption.source_info.clone(),
            }));
            return self.write_blocks(&content);
        }
        let callout = attr
            .1
            .iter()
            .find_map(|c| c.strip_prefix("callout-"))
            .filter(|kind| CALLOUT_KINDS.contains(kind))
            .map(str::to_string);
        let body = match callout {
            Some(kind) => {
                let content = self.lower_callout(div, &kind, &mut attr);
                self.write_blocks(&content)
            }
            None => self.write_blocks(&div.content),
        };
        if attr.0.is_empty() && attr.1.is_empty() && attr.2.is_empty() {
            return body;
        }
        let fence = ":".repeat(fence_length(&body));
        if body.is_empty() {
            format!("{fence} {}\n{fence}", write_attr(&attr))
        } else {
            format!("{fence} {}\n{body}\n{fence}", write_attr(&attr))
        }
    }

    /// A callout's title is a `{.callout-title}` paragraph in emil.js. In
    /// qmd it is a leading heading or a `title` attribute, and a callout
    /// without one is titled by its kind ("Note"), as Quarto does.
    fn lower_callout(&mut self, div: &Div, kind: &str, attr: &mut AttrTuple) -> Vec<Block> {
        let mut dropped = false;
        for key in ["appearance", "icon", "collapse"] {
            dropped |= attr.2.remove(key).is_some();
        }
        if dropped {
            self.warn_once(
                "callout-options",
                "Q-30-4",
                "Callout options are not supported in emil.js decks",
                "The callout options `appearance`, `icon` and `collapse` were ignored.".to_string(),
                None,
                &div.source_info,
            );
        }
        let mut content: Vec<Block> = div.content.clone();
        let mut title: Inlines = Vec::new();
        if let Some(text) = attr.2.remove("title") {
            title.push(Inline::Str(Str {
                text,
                source_info: div.source_info.clone(),
            }));
        } else if let Some(Block::Header(h)) = content.first() {
            title = h.content.clone();
            content.remove(0);
        } else {
            let mut name = kind.to_string();
            if let Some(first) = name.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            title.push(Inline::Str(Str {
                text: name,
                source_info: div.source_info.clone(),
            }));
        }
        title.push(self.hole(" {.callout-title}".to_string(), div.source_info.clone()));
        content.insert(
            0,
            Block::Paragraph(Paragraph {
                content: title,
                source_info: div.source_info.clone(),
            }),
        );
        content
    }

    /// A figure becomes its content followed by a `{.caption}` paragraph,
    /// which emil.js merges into `<figure>` and `<figcaption>` (SPEC A29).
    /// The qmd writer would print the figure as `![caption](src)`, where
    /// emil.js reads the bracketed text as alt text only.
    fn lower_figure(&mut self, block: &Block) -> Vec<Block> {
        let Block::Figure(fig) = block else {
            return vec![block.clone()];
        };
        let mut out: Vec<Block> = Vec::new();
        for inner in &fig.content {
            out.push(match inner {
                Block::Plain(p) => Block::Paragraph(Paragraph {
                    content: p.content.clone(),
                    source_info: p.source_info.clone(),
                }),
                other => other.clone(),
            });
        }
        let caption: Inlines = fig
            .caption
            .long
            .iter()
            .flatten()
            .flat_map(|b| match b {
                Block::Plain(p) => p.content.clone(),
                Block::Paragraph(p) => p.content.clone(),
                _ => Vec::new(),
            })
            .collect();
        if !caption.is_empty() {
            let mut content = caption;
            content.push(self.hole(" {.caption}".to_string(), fig.source_info.clone()));
            out.push(Block::Paragraph(Paragraph {
                content,
                source_info: fig.source_info.clone(),
            }));
        }
        out
    }

    /// A block the qmd writer handles, after the fixups its inlines and
    /// nested blocks need.
    fn write_leaf(&mut self, block: &Block) -> String {
        let mut block = block.clone();
        self.fix_block(&mut block);
        let mut buf = Vec::new();
        // A lone image: the qmd writer respells its alt text as `fig-alt`,
        // so that qmd does not re-read it as a captioned figure. emil.js has
        // no such rule and wants the alt text in the brackets.
        let lone_image = match &block {
            Block::Paragraph(p) => match p.content.as_slice() {
                [image @ Inline::Image(_)] => Some(image),
                _ => None,
            },
            _ => None,
        };
        let written = match lone_image {
            Some(image) => pampa::writers::qmd::write_single_inline(image, &mut buf),
            None => pampa::writers::qmd::write_single_block(&block, &mut buf),
        };
        if let Err(diags) = written {
            self.diagnostics.extend(diags);
            return String::new();
        }
        let text = String::from_utf8_lossy(&buf);
        self.fill_holes(text.trim_end_matches('\n'))
    }

    fn fill_holes(&self, text: &str) -> String {
        if !text.contains(HOLE_OPEN) {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find(HOLE_OPEN) {
            out.push_str(&rest[..start]);
            let after = &rest[start + HOLE_OPEN.len_utf8()..];
            match after.find(HOLE_CLOSE) {
                Some(end) => {
                    if let Some(hole) = after[..end]
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| self.holes.get(i))
                    {
                        out.push_str(hole);
                    }
                    rest = &after[end + HOLE_CLOSE.len_utf8()..];
                }
                None => {
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }

    fn hole(&mut self, text: String, source_info: SourceInfo) -> Inline {
        let index = self.holes.len();
        self.holes.push(text);
        Inline::Str(Str {
            text: format!("{HOLE_OPEN}{index}{HOLE_CLOSE}"),
            source_info,
        })
    }

    fn fix_blocks(&mut self, blocks: &mut Vec<Block>) {
        for block in blocks.iter_mut() {
            self.fix_block(block);
        }
    }

    fn fix_block(&mut self, block: &mut Block) {
        match block {
            Block::Plain(p) => self.fix_inlines(&mut p.content),
            Block::Paragraph(p) => self.fix_inlines(&mut p.content),
            Block::Header(h) => {
                h.attr = clean_attr(&h.attr, true).into();
                self.fix_inlines(&mut h.content);
            }
            Block::LineBlock(lb) => {
                for line in lb.content.iter_mut() {
                    self.fix_inlines(line);
                }
            }
            Block::BlockQuote(bq) => self.fix_blocks(&mut bq.content),
            Block::BulletList(l) => {
                for item in l.content.iter_mut() {
                    self.fix_blocks(item);
                }
            }
            Block::OrderedList(l) => {
                for item in l.content.iter_mut() {
                    self.fix_blocks(item);
                }
            }
            Block::DefinitionList(dl) => {
                for (term, defs) in dl.content.iter_mut() {
                    self.fix_inlines(term);
                    for def in defs.iter_mut() {
                        self.fix_blocks(def);
                    }
                }
            }
            Block::Figure(_) => {
                // A figure inside a list or quote keeps the qmd form, with
                // its image fixed.
                if let Block::Figure(fig) = block {
                    self.fix_blocks(&mut fig.content);
                }
            }
            Block::Div(div) => {
                // A div inside a list or quote: the qmd writer writes it, so
                // nested fences there keep equal colon counts. The attribute
                // fixups still apply.
                div.attr = clean_attr(&div.attr, true).into();
                self.fix_blocks(&mut div.content);
            }
            Block::CodeBlock(cb) => {
                let attr = clean_attr(&cb.attr, false);
                let lang = attr.1.first().cloned();
                cb.attr = (
                    String::new(),
                    lang.into_iter().collect(),
                    Default::default(),
                )
                    .into();
            }
            Block::RawBlock(raw) if raw.format == "html" => {
                let text = fenced("{=html}", raw.text.trim_end_matches('\n'));
                let hole = self.hole(text, raw.source_info.clone());
                *block = Block::Paragraph(Paragraph {
                    content: vec![hole],
                    source_info: raw.source_info.clone(),
                });
            }
            Block::HorizontalRule(hr) => {
                let hole = self.hole("<hr>".to_string(), hr.source_info.clone());
                *block = Block::Paragraph(Paragraph {
                    content: vec![hole],
                    source_info: hr.source_info.clone(),
                });
            }
            _ => {}
        }
    }

    fn fix_inlines(&mut self, inlines: &mut Inlines) {
        let mut out: Inlines = Vec::with_capacity(inlines.len());
        for mut inline in std::mem::take(inlines) {
            match &mut inline {
                Inline::RawInline(raw) => {
                    if raw.format == "html" {
                        let hole = self.hole(raw.text.clone(), raw.source_info.clone());
                        out.push(hole);
                    }
                    continue;
                }
                Inline::Note(note) => {
                    self.warn_once(
                        "footnote",
                        "Q-30-5",
                        "Footnotes are not supported in emil.js decks",
                        "The footnotes in this deck were removed.".to_string(),
                        Some("Put the note in an aside at the end of the slide: `::: {.aside}`."),
                        &note.source_info,
                    );
                    continue;
                }
                Inline::NoteReference(_) => continue,
                Inline::Image(img) => {
                    // `fig-alt` is the alt text when the author gave one.
                    if let Some(alt) = img.attr.2.get("fig-alt").filter(|a| !a.is_empty()) {
                        img.content = vec![Inline::Str(Str {
                            text: alt.clone(),
                            source_info: img.source_info.clone(),
                        })];
                    }
                    img.attr = fix_image_attr(&img.attr).into();
                    self.fix_inlines(&mut img.content);
                }
                Inline::Link(link) => {
                    // A resolved cross reference ("Figure 1"). A deck has
                    // no page to jump within, so it is written as its text
                    // (as Quarto 1 does).
                    if link.attr.1.iter().any(|c| c == "quarto-xref") {
                        let mut content = std::mem::take(&mut link.content);
                        self.fix_inlines(&mut content);
                        out.extend(content);
                        continue;
                    }
                    link.attr = clean_attr(&link.attr, false).into();
                    self.fix_inlines(&mut link.content);
                }
                Inline::Span(span) => {
                    span.attr = clean_attr(&span.attr, true).into();
                    self.fix_inlines(&mut span.content);
                }
                Inline::Code(code) => {
                    code.attr = clean_attr(&code.attr, false).into();
                }
                Inline::Emph(x) => self.fix_inlines(&mut x.content),
                Inline::Underline(x) => self.fix_inlines(&mut x.content),
                Inline::Strong(x) => self.fix_inlines(&mut x.content),
                Inline::Strikeout(x) => self.fix_inlines(&mut x.content),
                Inline::Superscript(x) => self.fix_inlines(&mut x.content),
                Inline::Subscript(x) => self.fix_inlines(&mut x.content),
                Inline::SmallCaps(x) => self.fix_inlines(&mut x.content),
                Inline::Quoted(x) => self.fix_inlines(&mut x.content),
                _ => {}
            }
            out.push(inline);
        }
        *inlines = out;
    }
}

/// The main source file: the one whose text can be copied into the deck.
pub struct MainSource<'a> {
    pub file_id: usize,
    pub text: &'a str,
}

impl MainSource<'_> {
    /// The range of this file that `info` covers, without the blank space
    /// around it. `None` when `info` is from another file or is not one
    /// range.
    pub fn range(&self, info: &SourceInfo) -> Option<Span> {
        let (file_id, start, end) = info.resolve_byte_range()?;
        if file_id != self.file_id {
            return None;
        }
        let slice = self.text.get(start..end)?;
        let lead = slice.len() - slice.trim_start_matches(['\n', '\r']).len();
        let body = slice.trim_end();
        if body.len() <= lead {
            return None;
        }
        Some(Span(start + lead, start + body.len()))
    }

    fn slice(&self, span: Span) -> &str {
        &self.text[span.0..span.1]
    }
}

impl DialectWriter {
    /// [`Self::write_blocks`], with the segments that say where each range
    /// came from. With `main`, blocks whose source text is already right are
    /// copied (see the module docs); without it the text is the same as
    /// `write_blocks` gives.
    pub fn write_blocks_mapped(&mut self, blocks: &[Block], main: Option<&MainSource>) -> Piece {
        let mut out = Piece::default();
        for block in blocks {
            let piece = self.write_block_mapped(block, main);
            if piece.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push_glue("\n\n");
            }
            out.push(piece);
        }
        out
    }

    /// One block, mapped.
    pub fn write_block_mapped(&mut self, block: &Block, main: Option<&MainSource>) -> Piece {
        let info = block.source_info();
        let range = main.and_then(|m| m.range(info));
        if let (Some(main), Some(span)) = (main, range)
            && is_verbatim(block, main.slice(span))
        {
            return Piece::verbatim(main.slice(span), span);
        }
        if let Block::Div(div) = block
            && let Some(piece) = self.write_div_mapped(div, main, range)
        {
            return piece;
        }
        let text = self.write_block(block);
        match range {
            // Made by something Quarto ran at this place: a shortcode, a
            // code cell.
            Some(span) if matches!(info, SourceInfo::Generated { .. }) => {
                Piece::opaque(&text, "generated", Some(span))
            }
            Some(span) => Piece::derived(&text, "written", Some(span)),
            None => Piece::opaque(&text, "generated", None),
        }
    }

    /// A div that is written as a fence around its children, with the
    /// children mapped one by one. `None` for the divs that are lowered as a
    /// whole (callouts, floats) or dropped.
    fn write_div_mapped(
        &mut self,
        div: &Div,
        main: Option<&MainSource>,
        range: Option<Span>,
    ) -> Option<Piece> {
        let mut attr = clean_attr(&div.attr, true);
        if attr.1.iter().any(|c| c == "column" || c == "row") {
            fix_percent_width(&mut attr);
        }
        if div.content.is_empty() {
            return None;
        }
        let is_float = CAPTIONED_DIV_PREFIXES
            .iter()
            .any(|p| div.attr.0.starts_with(p));
        let is_callout = attr
            .1
            .iter()
            .filter_map(|c| c.strip_prefix("callout-"))
            .any(|kind| CALLOUT_KINDS.contains(&kind));
        if is_float || is_callout {
            return None;
        }
        let body = self.write_blocks_mapped(&div.content, main);
        if attr.0.is_empty() && attr.1.is_empty() && attr.2.is_empty() {
            return Some(body);
        }
        let fence = ":".repeat(fence_length(&body.text));
        let (open_src, close_src) = match (main, range) {
            (Some(main), Some(span)) => fence_lines(main.slice(span), span),
            _ => (None, None),
        };
        let mut out = Piece::derived(
            &format!("{fence} {}", write_attr(&attr)),
            "div-open",
            open_src,
        );
        out.push_glue("\n");
        if !body.is_empty() {
            out.push(body);
            out.push_glue("\n");
        }
        out.push(Piece::derived(&fence, "div-close", close_src));
        Some(out)
    }
}

/// The opening and closing fence lines of a div's source text, as ranges of
/// the file. `None` when the text is not a fenced div (a div a transform
/// made keeps the range of what it was made from).
fn fence_lines(slice: &str, span: Span) -> (Option<Span>, Option<Span>) {
    let is_fence = |line: &str| line.trim_start().starts_with(":::");
    let first_end = slice.find('\n').unwrap_or(slice.len());
    let last_start = slice.rfind('\n').map_or(0, |i| i + 1);
    let first = slice[..first_end].trim_end();
    let last = &slice[last_start..];
    if last_start == 0 || !is_fence(first) || !is_fence(last) {
        return (None, None);
    }
    if !last.trim().chars().all(|c| c == ':') {
        return (None, None);
    }
    (
        Some(Span(span.0, span.0 + first.len())),
        Some(Span(span.0 + last_start, span.1)),
    )
}

/// Whether `slice`, the source text of `block`, can stand in the deck in
/// place of the written block. See the module docs.
pub(super) fn is_verbatim(block: &Block, slice: &str) -> bool {
    if slice.is_empty() || slice.contains(HOLE_OPEN) {
        return false;
    }
    // A scratch writer: this is a question, and must leave no diagnostics.
    let written = DialectWriter::new().write_block(block);
    if written.is_empty() {
        return false;
    }
    if written == slice {
        return true;
    }
    if !shared_syntax(block) || !text_is_literal(block, slice) {
        return false;
    }
    // With its line end: the reader needs one to see an attribute that
    // closes the last line.
    let Ok((parsed, _, _)) = pampa::readers::qmd::read(
        format!("{slice}\n").as_bytes(),
        false,
        "<verbatim>",
        &mut std::io::sink(),
        true,
        None,
    ) else {
        return false;
    };
    let [one] = parsed.blocks.as_slice() else {
        return false;
    };
    DialectWriter::new().write_block(one) == written
}

/// Whether `block` uses only syntax that reads the same in qmd and in
/// emil.js's dialect.
fn shared_syntax(block: &Block) -> bool {
    match block {
        Block::Paragraph(p) => shared_inlines(&p.content),
        Block::Plain(p) => shared_inlines(&p.content),
        Block::Header(h) => unchanged_by_cleaning(&h.attr, true) && shared_inlines(&h.content),
        Block::BulletList(l) => l.content.iter().flatten().all(shared_syntax),
        Block::OrderedList(l) => l.content.iter().flatten().all(shared_syntax),
        Block::BlockQuote(bq) => bq.content.iter().all(shared_syntax),
        _ => false,
    }
}

fn shared_inlines(inlines: &Inlines) -> bool {
    inlines.iter().all(|inline| match inline {
        Inline::Str(_) | Inline::Space(_) | Inline::SoftBreak(_) | Inline::Math(_) => true,
        // A trailing `{.step}` or `{.caption}`: emil.js reads it as qmd does.
        Inline::Attr(_) => true,
        Inline::Emph(x) => shared_inlines(&x.content),
        Inline::Strong(x) => shared_inlines(&x.content),
        Inline::Strikeout(x) => shared_inlines(&x.content),
        Inline::Quoted(x) => shared_inlines(&x.content),
        Inline::Code(code) => is_empty_attr(&code.attr),
        Inline::Link(link) => is_empty_attr(&link.attr) && shared_inlines(&link.content),
        Inline::Span(span) => {
            unchanged_by_cleaning(&span.attr, true) && shared_inlines(&span.content)
        }
        Inline::RawInline(raw) => raw.format == "html",
        _ => false,
    })
}

fn is_empty_attr(attr: &AttrTuple) -> bool {
    attr.0.is_empty() && attr.1.is_empty() && attr.2.is_empty()
}

/// Whether [`clean_attr`] keeps all of `attr`.
fn unchanged_by_cleaning(attr: &AttrTuple, keep_id: bool) -> bool {
    let cleaned = clean_attr(attr, keep_id);
    cleaned.0 == attr.0 && cleaned.1.len() == attr.1.len() && cleaned.2.len() == attr.2.len()
}

/// Whether every piece of text in `block` is spelled in `slice` as it is in
/// the tree. Smart punctuation and entities are not: the reader turned `--`
/// into a dash, and emil.js would not.
fn text_is_literal(block: &Block, slice: &str) -> bool {
    fn inlines(items: &Inlines, slice: &str) -> bool {
        items.iter().all(|inline| match inline {
            Inline::Str(s) => slice.contains(s.text.as_str()),
            Inline::Emph(x) => inlines(&x.content, slice),
            Inline::Strong(x) => inlines(&x.content, slice),
            Inline::Strikeout(x) => inlines(&x.content, slice),
            Inline::Quoted(x) => inlines(&x.content, slice),
            Inline::Link(x) => inlines(&x.content, slice),
            Inline::Span(x) => inlines(&x.content, slice),
            _ => true,
        })
    }
    match block {
        Block::Paragraph(p) => inlines(&p.content, slice),
        Block::Plain(p) => inlines(&p.content, slice),
        Block::Header(h) => inlines(&h.content, slice),
        Block::BulletList(l) => l
            .content
            .iter()
            .flatten()
            .all(|b| text_is_literal(b, slice)),
        Block::OrderedList(l) => l
            .content
            .iter()
            .flatten()
            .all(|b| text_is_literal(b, slice)),
        Block::BlockQuote(bq) => bq.content.iter().all(|b| text_is_literal(b, slice)),
        _ => true,
    }
}

/// The callout kinds Quarto and emil.js share.
const CALLOUT_KINDS: &[&str] = &["note", "tip", "warning", "caution", "important"];

/// The colon count for a fence around `body`: one more than the longest
/// fence line inside it, and at least three. Measured on the written text,
/// so wrappers that were dropped on the way do not count. A colon line in a
/// code block makes the fence longer than it has to be, which is harmless.
fn fence_length(body: &str) -> usize {
    let longest = body
        .lines()
        .map(|line| line.trim_start().chars().take_while(|c| *c == ':').count())
        .filter(|n| *n >= 3)
        .max()
        .unwrap_or(2);
    longest + 1
}

/// Reference types whose float is a div that ends in its caption paragraph
/// after `crossref-render` (figures are native `Figure` blocks instead).
const CAPTIONED_DIV_PREFIXES: &[&str] = &["tbl-", "lst-", "fig-"];

/// A fenced block whose fence is longer than any run of backticks inside.
fn fenced(info: &str, text: &str) -> String {
    let mut longest = 2;
    let mut run = 0;
    for ch in text.chars() {
        if ch == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat(longest + 1);
    format!("{fence}{info}\n{text}\n{fence}")
}

/// Classes Quarto adds for its own HTML, which mean nothing to emil.js.
fn is_internal_class(class: &str) -> bool {
    matches!(class, "cell" | "sourceCode" | "hidden" | "number-lines")
        || class.starts_with("cell-")
        || class.starts_with("quarto-")
        || class.starts_with("fig-")
        || class.starts_with("layout")
        || class.starts_with("column-")
}

/// Attribute keys Quarto reads itself. emil.js would reject some of them and
/// ignore the rest.
fn is_internal_key(key: &str) -> bool {
    [
        "fig-", "tbl-", "lst-", "layout", "cap-", "code-", "ref-", "output", "quarto-",
    ]
    .iter()
    .any(|prefix| key.starts_with(prefix))
}

/// The author's own id, classes and attributes.
pub fn clean_attr(attr: &AttrTuple, keep_id: bool) -> AttrTuple {
    let id = if keep_id {
        attr.0.clone()
    } else {
        String::new()
    };
    let classes = attr
        .1
        .iter()
        .filter(|c| !is_internal_class(c))
        .cloned()
        .collect();
    let mut kvs = attr.2.clone();
    kvs.retain(|k, _| !is_internal_key(k));
    (id, classes, kvs)
}

/// `.column` and `.row` sizes are a percentage in Quarto (`width="40%"`) and
/// a bare number in emil.js.
fn fix_percent_width(attr: &mut AttrTuple) {
    if let Some(width) = attr.2.get("width").cloned()
        && let Some(number) = width.strip_suffix('%')
    {
        attr.2
            .insert("width".to_string(), number.trim().to_string());
    }
}

/// Alt text and size of an image. emil.js reserves bare `width` and `height`
/// for positioning (0 to 100), so an image's size is written as inline CSS.
fn fix_image_attr(attr: &AttrTuple) -> AttrTuple {
    let mut css: Vec<String> = Vec::new();
    for key in ["width", "height"] {
        if let Some(value) = attr.2.get(key) {
            let value = if value.chars().all(|c| c.is_ascii_digit() || c == '.') {
                format!("{value}px")
            } else {
                value.clone()
            };
            css.push(format!("{key}: {value}"));
        }
    }
    if let Some(style) = attr.2.get("style") {
        let style = style.trim().trim_end_matches(';').trim();
        if !style.is_empty() {
            css.push(style.to_string());
        }
    }
    let mut out = clean_attr(attr, false);
    for key in ["alt", "width", "height", "style"] {
        out.2.remove(key);
    }
    if !css.is_empty() {
        out.2.insert("style".to_string(), css.join("; "));
    }
    out
}

/// `{#id .class key=value}`. A value is quoted unless it is made of
/// characters that need no quotes in emil.js's attribute reader.
pub fn write_attr(attr: &AttrTuple) -> String {
    let mut tokens: Vec<String> = Vec::new();
    if !attr.0.is_empty() {
        tokens.push(format!("#{}", attr.0));
    }
    for class in &attr.1 {
        tokens.push(format!(".{class}"));
    }
    for (key, value) in attr.2.iter() {
        let bare = !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ',' | '-' | '%'));
        if bare {
            tokens.push(format!("{key}={value}"));
        } else {
            tokens.push(format!("{key}=\"{}\"", value.replace('"', "&quot;")));
        }
    }
    format!("{{{}}}", tokens.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(qmd: &str) -> Vec<Block> {
        let (pandoc, _ctx, _diags) = pampa::readers::qmd::read(
            qmd.as_bytes(),
            false,
            "t.qmd",
            &mut std::io::sink(),
            true,
            None,
        )
        .expect("parse");
        pandoc.blocks
    }

    fn write(qmd: &str) -> String {
        DialectWriter::new().write_blocks(&blocks(qmd))
    }

    #[test]
    fn nested_divs_get_longer_outer_fences() {
        let out = write(
            "::: {.columns}\n::: {.column width=\"40%\"}\nLeft\n:::\n\n::: {.column}\nRight\n:::\n:::\n",
        );
        assert_eq!(
            out,
            ":::: {.columns}\n::: {.column width=40}\nLeft\n:::\n\n::: {.column}\nRight\n:::\n::::"
        );
    }

    #[test]
    fn position_attributes_are_unquoted() {
        let out = write("::: {left=10 top=20 width=30 height=40}\nBody\n:::\n");
        assert_eq!(out, "::: {left=10 top=20 width=30 height=40}\nBody\n:::");
    }

    #[test]
    fn values_with_spaces_are_quoted() {
        let out = write("::: {.box data-label=\"A label\"}\nBody\n:::\n");
        assert_eq!(out, "::: {.box data-label=\"A label\"}\nBody\n:::");
    }

    #[test]
    fn empty_step_div_is_kept_and_other_empty_divs_dropped() {
        assert_eq!(
            write("::: {.step for=\"#chart\"}\n:::\n"),
            "::: {.step for=\"#chart\"}\n:::"
        );
        assert_eq!(write("::: {.foo}\n:::\n"), "");
    }

    #[test]
    fn code_block_keeps_only_its_language() {
        let out = write("```{.python .cell-code filename=\"a.py\"}\nprint(1)\n```\n");
        assert_eq!(out, "```python\nprint(1)\n```");
    }

    #[test]
    fn code_block_fence_outgrows_its_content() {
        let out = write("````markdown\n```r\nx\n```\n````\n");
        assert_eq!(out, "````markdown\n```r\nx\n```\n````");
    }

    #[test]
    fn raw_html_block_is_a_fence_and_inline_html_is_verbatim() {
        let out = write(
            "```{=html}\n<video src=\"a.mp4\"></video>\n```\n\nSome `<b>`{=html}bold`</b>`{=html} text.\n",
        );
        assert_eq!(
            out,
            "```{=html}\n<video src=\"a.mp4\"></video>\n```\n\nSome <b>bold</b> text."
        );
    }

    #[test]
    fn image_size_becomes_css() {
        let out = write("Text ![Alt](a.png){width=300} more.\n");
        assert_eq!(out, "Text ![Alt](a.png){style=\"width: 300px\"} more.");
    }

    #[test]
    fn figure_becomes_image_and_caption_paragraph() {
        let out = write("![A caption](a.png){fig-alt=\"Described\"}\n");
        assert_eq!(out, "![Described](a.png)\n\nA caption {.caption}");
        // No caption, no figure: an image paragraph stays one.
        assert_eq!(write("![](b.png)\n"), "![](b.png)");
    }

    #[test]
    fn caption_and_step_attributes_pass_through() {
        assert_eq!(write("Signups {.caption}\n"), "Signups {.caption}");
        assert_eq!(write("- One {.step}\n- Two\n"), "* One {.step}\n* Two");
    }

    #[test]
    fn callout_title_is_a_callout_title_paragraph() {
        assert_eq!(
            write("::: {.callout-note}\n## Heads up\n\nBody\n:::\n"),
            "::: {.callout-note}\nHeads up {.callout-title}\n\nBody\n:::"
        );
        assert_eq!(
            write("::: {.callout-tip title=\"From an attribute\"}\nBody\n:::\n"),
            "::: {.callout-tip}\nFrom an attribute {.callout-title}\n\nBody\n:::"
        );
        assert_eq!(
            write("::: {.callout-warning}\nBody\n:::\n"),
            "::: {.callout-warning}\nWarning {.callout-title}\n\nBody\n:::"
        );
    }

    #[test]
    fn callout_options_are_dropped_with_a_warning() {
        let mut w = DialectWriter::new();
        let out = w.write_blocks(&blocks(
            "::: {.callout-note collapse=\"true\"}\nBody\n:::\n",
        ));
        assert_eq!(
            out,
            "::: {.callout-note}\nNote {.callout-title}\n\nBody\n:::"
        );
        assert_eq!(w.diagnostics[0].code.as_deref(), Some("Q-30-4"));
    }

    #[test]
    fn dropped_wrappers_do_not_lengthen_the_fence() {
        let out = write("::: {.box}\n::: {.cell}\n::: {.cell-output}\nBody\n:::\n:::\n:::\n");
        assert_eq!(out, "::: {.box}\nBody\n:::");
    }

    /// Write `qmd` with verbatim copying and return the text with each
    /// segment's kind, checking the segments on the way.
    fn mapped(qmd: &str) -> Vec<(String, String)> {
        use crate::emiljs::sidecar::{SegmentKind, check_segments};
        let main = MainSource {
            file_id: 0,
            text: qmd,
        };
        let piece = DialectWriter::new().write_blocks_mapped(&blocks(qmd), Some(&main));
        // The mapped text never differs from the plain one except by
        // copying, and with no source it does not differ at all.
        let plain = DialectWriter::new().write_blocks_mapped(&blocks(qmd), None);
        assert_eq!(plain.text, write(qmd));
        let mut full = piece.clone();
        full.push_glue("");
        check_segments(&piece.segments, qmd, &piece.text).expect("segments");
        piece
            .segments
            .iter()
            .filter(|s| s.kind != SegmentKind::Glue)
            .map(|s| {
                let kind = match s.kind {
                    SegmentKind::Verbatim => "verbatim".to_string(),
                    SegmentKind::Derived => s.lens.clone().unwrap_or_default(),
                    SegmentKind::Opaque => format!("opaque:{}", s.by.clone().unwrap_or_default()),
                    SegmentKind::Glue => unreachable!(),
                };
                (kind, piece.text[s.out.0..s.out.1].to_string())
            })
            .collect()
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn plain_blocks_are_copied_with_the_authors_spelling() {
        // `_x_`, a `-` list and a hard-wrapped paragraph are all respelled
        // by the writer; copied, they stay as typed.
        let qmd = "Some _emphasis_ and\na second line.\n\n- one\n- two\n\n> quoted\n";
        assert_eq!(
            mapped(qmd),
            pairs(&[
                ("verbatim", "Some _emphasis_ and\na second line."),
                ("verbatim", "- one\n- two"),
                ("verbatim", "> quoted"),
            ])
        );
    }

    #[test]
    fn step_list_is_copied() {
        assert_eq!(
            mapped("- Eat eggs {.step}\n- Drink coffee {.step}\n"),
            pairs(&[("verbatim", "- Eat eggs {.step}\n- Drink coffee {.step}")])
        );
    }

    #[test]
    fn lowered_blocks_are_written_not_copied() {
        // A footnote is removed, a callout is rewritten, smart punctuation
        // is not what emil.js would read.
        let qmd = "One^[note].\n\n::: {.callout-note}\nBody\n:::\n\nA&nbsp;B\n";
        let got = mapped(qmd);
        assert_eq!(got[0], ("written".to_string(), "One.".to_string()));
        assert_eq!(got[1].0, "written");
        assert!(got[1].1.contains("{.callout-title}"));
        assert_eq!(got[2].0, "written");
    }

    #[test]
    fn div_children_are_mapped_inside_a_rewritten_fence() {
        let qmd = "::: {.columns}\n::: {.column width=\"40%\"}\nLeft _side_\n:::\n:::\n";
        assert_eq!(
            mapped(qmd),
            pairs(&[
                ("div-open", ":::: {.columns}"),
                ("div-open", "::: {.column width=40}"),
                ("verbatim", "Left _side_"),
                ("div-close", ":::"),
                ("div-close", "::::"),
            ])
        );
    }

    #[test]
    fn a_div_already_in_the_dialect_is_copied_whole() {
        let qmd = "::: {left=10 top=30 width=45}\nGet in bed.\n:::\n";
        assert_eq!(mapped(qmd), pairs(&[("verbatim", qmd.trim_end())]));
    }

    #[test]
    fn rule_inside_a_div_is_html() {
        let out = write("::: {.box}\nA\n\n***\n\nB\n:::\n");
        assert_eq!(out, "::: {.box}\nA\n\n<hr>\n\nB\n:::");
    }

    #[test]
    fn footnote_is_removed_with_one_warning() {
        let mut w = DialectWriter::new();
        let out = w.write_blocks(&blocks("One^[first] two^[second].\n"));
        assert_eq!(out, "One two.");
        assert_eq!(w.diagnostics.len(), 1);
        assert_eq!(w.diagnostics[0].code.as_deref(), Some("Q-30-5"));
    }

    #[test]
    fn internal_classes_are_stripped_and_bare_wrappers_unwrapped() {
        let out = write("::: {.cell .quarto-layout-panel}\nBody\n:::\n");
        assert_eq!(out, "Body");
    }
}
