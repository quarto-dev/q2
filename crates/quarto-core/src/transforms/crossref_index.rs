/*
 * transforms/crossref_index.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Build the per-document crossref index.
 */

//! Build the per-document crossref index.
//!
//! This transform runs in the **crossref phase** (see plan D3), after
//! `FloatRefTargetSugarTransform` has canonicalized every float crossref
//! target into [`CustomNode("FloatRefTarget")`](crate::crossref::FLOAT_REF_TARGET).
//! It walks the AST in document order and:
//!
//! 1. Tracks a section counter stack driven by `Header` blocks. The stack
//!    is the same thing the reader would say is "section 1.2.3".
//! 2. For each crossref target it sees, assigns an [`Order`] with the
//!    current section snapshot and a ref-type-scoped 1-based counter.
//! 3. Stashes the assigned order back into the custom node's
//!    `plain_data.order` so renderers can read it without looking up the
//!    index.
//! 4. Populates [`CrossrefIndex::entries`] with a [`CrossrefEntry`] per
//!    target. Duplicates are recorded as a diagnostic and the first
//!    occurrence wins (this mirrors what a reader will actually see when
//!    resolving `@id` — if two targets share an id, only one can be
//!    linked to).
//! 5. At the end, publishes the index as a trace entry via
//!    [`PipelineObserver::on_auxiliary_data`] under
//!    [`TRACE_KIND_CROSSREF_INDEX`], so the trace viewer and tests can
//!    inspect the structured index independently of the rendered HTML.
//!
//! ## Scope
//!
//! Phase 1 implements single-file, flat numbering (no chapters, no
//! appendix-aware renumbering). Subfloats and appendix behavior are
//! deferred to follow-up tasks (see plan notes).

use quarto_analysis::AnalysisContext;
use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::block::{Block, Blocks, Header};
use quarto_pandoc_types::custom::{CustomNode, Slot};
use quarto_pandoc_types::inline::{Inline, Inlines};
use quarto_pandoc_types::pandoc::Pandoc;
use serde_json::json;

use crate::Result;
use crate::crossref::{
    CrossrefEntry, CrossrefIndex, Order, TRACE_KIND_CROSSREF_INDEX, format_section_number,
};
use crate::render::RenderContext;
use crate::transform::{AstTransform, TransformPhase};

/// Transform that builds the per-document crossref index.
pub struct CrossrefIndexTransform;

impl CrossrefIndexTransform {
    pub fn new() -> Self {
        Self
    }
}

impl Default for CrossrefIndexTransform {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait(?Send)]
impl AstTransform for CrossrefIndexTransform {
    fn name(&self) -> &str {
        "crossref-index"
    }

    fn phase(&self) -> TransformPhase {
        TransformPhase::Crossref
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        // If no index was seeded by the pre-engine stage, create one here
        // so transforms that bypass the full pipeline still get an index.
        if ctx.crossref_index.is_none() {
            ctx.crossref_index = Some(CrossrefIndex::new(quarto_source_map::FileId(0)));
        }
        let mut index = ctx.crossref_index.take().unwrap();

        // Book-projects P0: a chapter rendered standalone seeds the section
        // counter with its chapter number (`sections = [n-1]`, so the first
        // H1 becomes `n`), reproducing Q1's per-file section offsets. Guard
        // on an untouched stack so a pre-seeded index is never clobbered.
        //
        // When `BookChapterTitleTransform` has moved the chapter heading
        // into the title block, there is no H1 left to advance the
        // counter: the chapter is already open, so the stack starts at
        // `[n]` and the first section becomes `n.1`.
        let lifted = ctx.lifted_chapter_title.clone();
        if let Some(seed) = &ctx.chapter_seed
            && index.sections.is_empty()
        {
            if lifted.is_some() {
                index.sections = vec![seed.chapter_number];
            } else if seed.chapter_number > 1 {
                index.sections = vec![seed.chapter_number - 1];
            }
        }

        // Q1's `crossref.maxHeading` (options.lua + normalize/flags.lua):
        // 1 when `crossref.chapters` is set, 7 otherwise, then the minimum
        // over every header's level (unnumbered headers included — flags.lua
        // doesn't discriminate). Pre-scanned so the number stash (visible
        // numbering) and `format_section_number` see the final value.
        let chapters = ast
            .meta
            .get("crossref")
            .and_then(|c| c.get("chapters"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        index.max_heading = compute_max_heading(&ast.blocks, chapters);

        // sections.lua: the visible-number stash is gated on `number-sections`
        // (default off) and `number-depth` (default 6) — independent of the
        // `sec`-target registration above, which is unconditional.
        let number_sections = ast
            .meta
            .get("number-sections")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let number_depth = ast
            .meta
            .get("number-depth")
            .and_then(|v| v.as_int_lenient())
            .map_or(6, |n| n.max(0) as u32);

        let mut walker = Walker {
            index: &mut index,
            diagnostics: Vec::new(),
            registry: ctx.ref_type_registry.clone(),
            // Gates the HTML-only `number` kv stash below (see
            // `visit_header`); `sec`-target registration itself is
            // unconditional — there is no live Lua filter chain that
            // resolves `@sec-` for any other format.
            html: ctx.format.identifier.is_html_based(),
            docx: ctx.format.identifier == crate::format::FormatIdentifier::Docx,
            // Q1 marks every entry with the per-file appendix state; with
            // per-file seeds the whole file shares it.
            appendix: ctx.chapter_seed.as_ref().is_some_and(|s| s.is_appendix),
            seeded: ctx.chapter_seed.is_some(),
            book: None,
            section_ids: Vec::new(),
            // A chapter seed implies chapters mode (see `format_crossref_number`).
            chapters: chapters || ctx.chapter_seed.is_some(),
            number_sections,
            number_depth,
            unnumbered_book_page: ctx.project.book_render_items.as_ref().is_some_and(|items| {
                crate::project::book::render_item::render_item_for_input(
                    &ctx.project.dir,
                    items,
                    &ctx.document.input,
                )
                .is_some_and(|item| item.number.is_none())
            }),
        };
        // The lifted chapter heading registers as the heading itself did:
        // recorded always, and a `sec-` id of a numbered chapter becomes a
        // crossref target at the chapter's own section path.
        if let Some(lifted) = &lifted
            && let Some(id) = &lifted.id
        {
            walker.index.headings.push(crate::crossref::HeadingRecord {
                identifier: Some(id.clone()),
                level: 1,
                section: walker.index.sections.clone(),
                source_info: lifted.source_info.clone(),
            });
            let is_sec = walker
                .registry
                .as_ref()
                .and_then(|r| r.classify_cite_id(id))
                .is_some_and(|def| def.ref_type == "sec");
            if is_sec && ctx.chapter_seed.is_some() {
                walker.index_target(
                    id.clone(),
                    "sec".to_string(),
                    Some(lifted.content.clone()),
                    &lifted.source_info,
                );
            }
        }
        walker.visit_blocks(&mut ast.blocks);
        let diagnostics = walker.diagnostics;

        // Push diagnostics to context.
        for diag in diagnostics {
            ctx.add_diagnostic(diag);
        }

        // Publish the index to the trace observer. Errors here are
        // intentionally silent — a serialization failure should not break
        // a render (and our types are guaranteed to serialize).
        if let Ok(payload) = serde_json::to_value(&index) {
            ctx.observer
                .on_auxiliary_data(self.name(), 0, TRACE_KIND_CROSSREF_INDEX, &payload);
        }

        ctx.crossref_index = Some(index);
        Ok(())
    }
}

/// Walker state carried through the AST traversal.
struct Walker<'a> {
    index: &'a mut CrossrefIndex,
    diagnostics: Vec<DiagnosticMessage>,
    /// The document's ref-type registry; used to recognize `sec`-classifying
    /// header ids. `None` only in contexts that never installed one.
    registry: Option<crate::crossref::RefTypeRegistry>,
    /// Native-HTML-family render. Only gates the visible `number` kv stash
    /// (see `visit_header`); `sec`-target registration runs regardless.
    html: bool,
    /// Docx stamps the same `number` kv; `DocxHeadingNumbersTransform`
    /// turns it into heading text.
    docx: bool,
    /// Per-file appendix state from the chapter seed (Q1's
    /// `currentFileMetadataState().appendix`).
    appendix: bool,
    /// A chapter seed is present (standalone book chapter): its display
    /// numbers come from the seed, so entries carry no chapter component.
    seeded: bool,
    /// Chapter, appendix and numbered state of the merged-book heading seen
    /// last (plan 2.1), read from its `quarto-book-item-*` attributes. A
    /// heading the merge did not stamp (inside a list, figure or callout)
    /// inherits it positionally. `None` outside a merged book, where the
    /// seed (`appendix`) and the `unnumbered` class decide as before.
    book: Option<BookItemState>,
    /// Ids of enclosing `Div.section` wrappers, innermost last.
    /// `SectionizeTransform` (Normalization phase) moves each header's id
    /// onto its section div and empties the header's own id, so
    /// `visit_header` recovers its target id from here when it has none.
    section_ids: Vec<String>,
    /// `crossref.chapters` from document metadata. In chapters mode every
    /// numbered level-1 heading starts a chapter and restarts the per-type
    /// counters (Q1: `sections.lua` -> `indexNextChapter`).
    chapters: bool,
    /// `number-sections` document metadata (default off) — gates the
    /// visible `number` kv stash, independent of `sec`-target registration.
    number_sections: bool,
    /// `number-depth` document metadata (default 6) — a header deeper than
    /// this never gets the visible `number` kv, even with `number-sections`.
    number_depth: u32,
    /// Whether the document is a book page without a chapter number: an
    /// `.unnumbered` chapter (a preface) or a part page. Q1 turns
    /// `number-sections` off for such a page, so none of its headings
    /// shows a number.
    unnumbered_book_page: bool,
}

/// The state `project::book::merge` stamps on every heading of a merged
/// book, the AST form of Quarto 1's `currentFileMetadataState()`.
#[derive(Debug, Clone, Copy)]
struct BookItemState {
    /// The item has a chapter number. A stamped heading without one (a home
    /// page, a part, the appendix divider, an unnumbered chapter) is
    /// unnumbered at every level and advances no counter.
    numbered: bool,
    /// The item is an appendix chapter.
    appendix: bool,
}

impl BookItemState {
    /// The state a heading's own attributes declare; `None` for a heading
    /// the merge did not stamp.
    fn of_header(header: &Header) -> Option<Self> {
        let kv = &header.attr.2;
        kv.contains_key("quarto-book-item-type").then(|| Self {
            numbered: kv.contains_key("quarto-book-item-number"),
            appendix: kv.contains_key("quarto-book-item-appendix"),
        })
    }
}

impl<'a> Walker<'a> {
    /// Whether the heading or float being visited is in an appendix chapter
    /// whose letter is known. In a merged book an appendix chapter that
    /// comes before the first numbered one (an unnumbered appendix first)
    /// has no letter to continue from, so it counts as main matter.
    fn in_appendix(&self) -> bool {
        match self.book {
            Some(state) => state.appendix && self.index.appendix_start.is_some(),
            None => self.appendix,
        }
    }

    fn visit_blocks(&mut self, blocks: &mut Blocks) {
        for block in blocks.iter_mut() {
            self.visit_block(block);
        }
    }

    fn visit_block(&mut self, block: &mut Block) {
        match block {
            Block::Header(h) => {
                // The reveal title slide's `<h1 class="title">`
                // (`RevealSlidesTransform`) stands in for Quarto 1's
                // template-built title, which is not a document heading:
                // it is not numbered, indexed or a `sec` target. Its
                // inlines may still hold references.
                if !self.is_reveal_title_heading(h) {
                    self.visit_header(h);
                }
                self.visit_inlines(&mut h.content);
            }
            Block::Paragraph(p) => self.visit_inlines(&mut p.content),
            Block::Plain(p) => self.visit_inlines(&mut p.content),
            Block::LineBlock(lb) => {
                for line in &mut lb.content {
                    self.visit_inlines(line);
                }
            }
            Block::Div(div) => {
                // Track section-div ids while descending so a header whose
                // id sectionize moved onto its wrapper can still register.
                if div.attr.1.iter().any(|c| c == "section") {
                    self.section_ids.push(div.attr.0.clone());
                    self.visit_blocks(&mut div.content);
                    self.section_ids.pop();
                } else {
                    self.visit_blocks(&mut div.content);
                }
            }
            Block::BlockQuote(bq) => self.visit_blocks(&mut bq.content),
            Block::OrderedList(ol) => {
                for item in &mut ol.content {
                    self.visit_blocks(item);
                }
            }
            Block::BulletList(bl) => {
                for item in &mut bl.content {
                    self.visit_blocks(item);
                }
            }
            Block::DefinitionList(dl) => {
                for (term, defs) in &mut dl.content {
                    self.visit_inlines(term);
                    for def in defs {
                        self.visit_blocks(def);
                    }
                }
            }
            Block::Figure(fig) => {
                self.visit_blocks(&mut fig.content);
                if let Some(long) = fig.caption.long.as_mut() {
                    self.visit_blocks(long);
                }
                if let Some(short) = fig.caption.short.as_mut() {
                    self.visit_inlines(short);
                }
            }
            Block::Custom(node) => self.visit_custom(node),
            _ => {}
        }
    }

    fn visit_inlines(&mut self, inlines: &mut Inlines) {
        for inline in inlines.iter_mut() {
            self.visit_inline(inline);
        }
    }

    fn visit_inline(&mut self, inline: &mut Inline) {
        // Recurse into container inlines.
        match inline {
            Inline::Emph(e) => self.visit_inlines(&mut e.content),
            Inline::Underline(u) => self.visit_inlines(&mut u.content),
            Inline::Strong(s) => self.visit_inlines(&mut s.content),
            Inline::Strikeout(s) => self.visit_inlines(&mut s.content),
            Inline::Superscript(s) => self.visit_inlines(&mut s.content),
            Inline::Subscript(s) => self.visit_inlines(&mut s.content),
            Inline::SmallCaps(s) => self.visit_inlines(&mut s.content),
            Inline::Quoted(q) => self.visit_inlines(&mut q.content),
            Inline::Link(l) => self.visit_inlines(&mut l.content),
            Inline::Image(i) => self.visit_inlines(&mut i.content),
            Inline::Note(n) => self.visit_blocks(&mut n.content),
            Inline::Span(s) => self.visit_inlines(&mut s.content),
            Inline::Insert(i) => self.visit_inlines(&mut i.content),
            Inline::Delete(d) => self.visit_inlines(&mut d.content),
            Inline::Highlight(h) => self.visit_inlines(&mut h.content),
            Inline::Custom(node) => {
                // Recurse into slots first.
                for (_k, slot) in node.slots.iter_mut() {
                    match slot {
                        Slot::Block(b) => self.visit_block(b),
                        Slot::Blocks(bs) => self.visit_blocks(bs),
                        Slot::Inline(i) => self.visit_inline(i),
                        Slot::Inlines(is) => self.visit_inlines(is),
                    }
                }
                // Index inline custom nodes with crossref triple.
                if has_crossref_plain_data(node) {
                    self.index_custom_target(node);
                }
            }
            _ => {}
        }
    }

    /// The title heading of the reveal title slide: class `title`, directly
    /// inside `section#title-slide`.
    fn is_reveal_title_heading(&self, header: &Header) -> bool {
        self.section_ids
            .last()
            .is_some_and(|id| id == "title-slide")
            && header.attr.1.iter().any(|c| c == "title")
    }

    fn visit_header(&mut self, header: &mut Header) {
        // Port of sections.lua's Header handler, in its exact order:
        // index the heading unconditionally, THEN early-return on
        // `.unnumbered` before any counter or registration logic.
        if let Some(state) = BookItemState::of_header(header) {
            self.book = Some(state);
        }
        let unnumbered = header.attr.1.iter().any(|c| c == "unnumbered")
            || self.book.is_some_and(|b| !b.numbered);
        if !unnumbered {
            advance_sections(&mut self.index.sections, header.level);
            // The merge restarts appendix numbering at 1 while `section[0]`
            // keeps counting chapters: remember where the appendix began so
            // letters can be computed from it (D11).
            if header.level == 1
                && self.index.appendix_start.is_none()
                && self.book.is_some_and(|b| b.appendix)
            {
                self.index.appendix_start = self.index.sections.first().copied();
            }
        }
        // Record the heading; needed for cross-file book fixup in future
        // phases, and cheap to collect here. Numbered headings get their
        // own (post-advance) path; unnumbered ones the enclosing path.
        // The header's own id wins when present (pandoc-hybrid pipeline,
        // where sectionize doesn't run; blockquoted headers, which
        // sectionize doesn't descend into); otherwise fall back to the
        // innermost enclosing section div's id — sound because sectionize
        // makes every header it touches the first child of its own section
        // div with an empty id.
        let identifier = if !header.attr.0.is_empty() {
            Some(header.attr.0.clone())
        } else {
            self.section_ids
                .iter()
                .rev()
                .find(|id| !id.is_empty())
                .cloned()
        };
        self.index.headings.push(crate::crossref::HeadingRecord {
            identifier: identifier.clone(),
            level: header.level as u8,
            section: self.index.sections.clone(),
            source_info: header.source_info.clone(),
        });
        if unnumbered {
            return;
        }
        // sections.lua:32-37: a numbered level-1 heading in chapters mode
        // calls `indexNextChapter` before its own `sec` entry is indexed.
        // The Rust counters pre-increment, so zero is Q1's reset to one.
        if self.chapters && header.level == 1 {
            for counter in self.index.next_order.values_mut() {
                *counter = 0;
            }
        }
        // Book-projects P0 / sections.lua: stash the visible section number
        // as a `number` kv (the HTML writer emits it as `data-number` for
        // free) — gated only on `number-sections`/`number-depth`, and
        // deliberately placed before the identifier/`sec`-target checks
        // below, since Q1 stashes this for every numbered header regardless
        // of whether it's also an `@sec-` target. HTML-only: non-HTML
        // writers (Typst, pandoc-hybrid docx/pptx/etc.) do their own native
        // heading numbering and never consume this kv.
        if (self.html || self.docx)
            && self.number_sections
            && (header.level as u32) <= self.number_depth
            && !self.unnumbered_book_page
        {
            header.attr.2.insert(
                "number".to_string(),
                format_section_number(
                    &self.index.sections,
                    self.index.max_heading,
                    self.in_appendix(),
                    self.index.appendix_start,
                ),
            );
            if self.docx && self.in_appendix() {
                header.attr.2.insert(
                    super::docx_heading_numbers::APPENDIX_ATTR.to_string(),
                    "true".to_string(),
                );
            }
        }
        // Register `sec`-classifying ids as crossref targets — this, not
        // `number-sections`, is what makes `@sec-` refs resolve (Q1
        // registers unconditionally for every format; only visible
        // numbering above is HTML-only). There is no live Lua filter chain
        // in q2's current architecture that resolves `@sec-` for
        // pandoc-hybrid formats independently — crossref resolution is
        // fully native Rust regardless of writer — so this must run
        // unconditionally too, not just for HTML.
        let Some(identifier) = identifier else { return };
        let is_sec = self
            .registry
            .as_ref()
            .and_then(|r| r.classify_cite_id(&identifier))
            .is_some_and(|def| def.ref_type == "sec");
        if !is_sec {
            return;
        }
        self.index_target(
            identifier,
            "sec".to_string(),
            Some(header.content.clone()),
            &header.source_info,
        );
    }

    fn visit_custom(&mut self, node: &mut CustomNode) {
        // Recurse into child blocks first so nested targets are indexed
        // in document order.
        for (_name, slot) in node.slots.iter_mut() {
            match slot {
                Slot::Block(b) => self.visit_block(b),
                Slot::Blocks(bs) => self.visit_blocks(bs),
                _ => {}
            }
        }
        // Any custom node that carries the standard crossref triple
        // (ref_type + kind + non-empty identifier) is eligible for
        // indexing. Today that's `FloatRefTarget` and `Theorem`;
        // Callouts with crossref ids get it via the callout annotation
        // pass. We inline the predicate rather than call
        // `crossref_target_view` to avoid synthesizing a Block just for
        // the check.
        if has_crossref_plain_data(node) {
            self.index_custom_target(node);
        }
    }

    fn index_custom_target(&mut self, node: &mut CustomNode) {
        let identifier = node.attr.0.clone();
        if identifier.is_empty() {
            return;
        }

        let ref_type = match node.plain_data.get("ref_type").and_then(|v| v.as_str()) {
            Some(s) => s.to_string(),
            None => return,
        };

        let caption = extract_caption_inlines(node);
        let source_info = node.source_info.clone();
        let Some(order) = self.index_target(identifier, ref_type, caption, &source_info) else {
            return; // duplicate id; diagnostic already emitted
        };

        // Write the order back into the node so renderers don't need to
        // round-trip through the index. `plain_data.order` is an object
        // `{ "section": [...], "order": n }` — same shape as `Order` itself.
        //
        // Plan 2.2 (D13): in a chapters-mode merged book the object also
        // carries `chapter`, the chapter component of the display number
        // (`"2"` or an appendix letter), which the vendored Lua composes as
        // `chapter.order`. The key is absent otherwise, so a single
        // document's wire shape is unchanged.
        let chapter = self
            .index
            .entries
            .get(&node.attr.0)
            .and_then(|e| e.chapter.clone());
        if let Some(obj) = node.plain_data.as_object_mut() {
            let mut value = json!({
                "section": order.section,
                "order": order.order,
            });
            if let Some(chapter) = chapter {
                value["chapter"] = json!(chapter);
            }
            obj.insert("order".into(), value);
        }
    }

    /// Shared registration path for every crossref target kind (float
    /// custom nodes, theorem nodes, and — book-projects P0 — `sec`-typed
    /// headers). Duplicate-id check (first occurrence wins, Q-15-1
    /// diagnostic), per-ref-type counter advance, `CrossrefEntry`
    /// construction and insert. Returns the assigned [`Order`] so callers
    /// with a node can write it back into `plain_data`; `None` on a
    /// duplicate.
    fn index_target(
        &mut self,
        identifier: String,
        ref_type: String,
        caption: Option<Inlines>,
        source_info: &quarto_source_map::SourceInfo,
    ) -> Option<Order> {
        // Duplicate id check: skip numbering the duplicate.
        if self.index.entries.contains_key(&identifier) {
            let existing_src = self.index.entries[&identifier].source_info.clone();
            self.diagnostics.push(duplicate_id_diagnostic(
                &identifier,
                &existing_src,
                source_info,
            ));
            return None;
        }

        // Increment the per-ref-type counter.
        let order_num = {
            let counter = self.index.next_order.entry(ref_type.clone()).or_insert(0);
            *counter += 1;
            *counter
        };

        let order = Order {
            section: self.index.sections.clone(),
            order: order_num,
        };

        // The chapter component of the display number (plan 2.1): the live
        // chapter as text, or its appendix letter. A seeded standalone
        // chapter takes it from the seed instead.
        // Only a merged book (headings stamped with `quarto-book-item-*`)
        // has chapter state the Lua counters cannot see; a single document
        // keeps Q1's own Lua logic, `chapters-alpha` included.
        let chapter = if self.chapters && !self.seeded && self.book.is_some() {
            self.index
                .sections
                .first()
                .copied()
                .filter(|&n| n > 0)
                .map(|n| {
                    crate::crossref::format_chapter_index(
                        n,
                        self.in_appendix(),
                        self.index.appendix_start,
                    )
                })
        } else {
            None
        };

        let entry = CrossrefEntry {
            identifier: identifier.clone(),
            ref_type,
            parent: None, // subfloats deferred
            order: order.clone(),
            caption,
            in_appendix: self.in_appendix(),
            chapter,
            source_info: source_info.clone(),
        };
        self.index.insert(entry);
        Some(order)
    }
}

/// True if `node` carries the standard crossref triple in `plain_data`
/// (non-empty `identifier` on attr, plus `ref_type` and `kind` strings
/// in `plain_data`). Mirrors what `crossref_target_view` checks, but
/// avoids synthesizing a `Block` for the query.
fn has_crossref_plain_data(node: &CustomNode) -> bool {
    if node.attr.0.is_empty() {
        return false;
    }
    let has_ref_type = node
        .plain_data
        .get("ref_type")
        .and_then(|v| v.as_str())
        .is_some();
    let has_kind = node
        .plain_data
        .get("kind")
        .and_then(|v| v.as_str())
        .is_some();
    has_ref_type && has_kind
}

/// Advance the section counter stack when a header of `level` is seen.
fn advance_sections(sections: &mut Vec<u32>, level: usize) {
    if sections.len() > level {
        sections.truncate(level);
    }
    while sections.len() < level {
        sections.push(0);
    }
    if let Some(last) = sections.last_mut() {
        *last += 1;
    }
}

/// Q1's `crossref.maxHeading` (options.lua + normalize/flags.lua): 1 when
/// `crossref.chapters` is set, 7 otherwise, then the minimum over every
/// header's level anywhere in the document.
fn compute_max_heading(blocks: &Blocks, chapters: bool) -> u32 {
    let mut max = if chapters { 1 } else { 7 };
    scan_min_header_level(blocks, &mut max);
    max
}

fn scan_min_header_level(blocks: &Blocks, min: &mut u32) {
    for block in blocks.iter() {
        scan_block(block, min);
    }
}

fn scan_block(block: &Block, min: &mut u32) {
    match block {
        Block::Header(h) => *min = (*min).min(h.level as u32),
        Block::Div(d) => scan_min_header_level(&d.content, min),
        Block::BlockQuote(bq) => scan_min_header_level(&bq.content, min),
        Block::OrderedList(ol) => {
            for item in &ol.content {
                scan_min_header_level(item, min);
            }
        }
        Block::BulletList(bl) => {
            for item in &bl.content {
                scan_min_header_level(item, min);
            }
        }
        Block::DefinitionList(dl) => {
            for (_term, defs) in &dl.content {
                for def in defs {
                    scan_min_header_level(def, min);
                }
            }
        }
        Block::Figure(fig) => scan_min_header_level(&fig.content, min),
        Block::Custom(node) => {
            for (_name, slot) in node.slots.iter() {
                match slot {
                    Slot::Block(b) => scan_block(b, min),
                    Slot::Blocks(bs) => scan_min_header_level(bs, min),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Pull caption inlines out of a FloatRefTarget custom node for use as
/// link text when `@id` is resolved.
///
/// Prefers `caption_short` (a short form authored by the user). Falls back
/// to the inlines of `caption_long`'s first inline-bearing block — a
/// `Paragraph` (div-form trailing paragraph) or a `Plain` (Pandoc-native
/// `Figure` / `Table` captions). Matching Paragraph only used to leave
/// every attr-form figure and every table without an indexed caption
/// (bd-n3sark9b).
fn extract_caption_inlines(node: &CustomNode) -> Option<quarto_pandoc_types::inline::Inlines> {
    if let Some(Slot::Inlines(short)) = node.slots.get("caption_short")
        && !short.is_empty()
    {
        return Some(short.clone());
    }
    if let Some(Slot::Blocks(long)) = node.slots.get("caption_long") {
        for block in long {
            match block {
                Block::Paragraph(p) => return Some(p.content.clone()),
                Block::Plain(p) => return Some(p.content.clone()),
                _ => {}
            }
        }
    }
    None
}

/// Build the `Q-15-1` diagnostic for a crossref id defined more than
/// once (bd-rr6qzcvu).
///
/// `first` is the occurrence already in the index; `second` is the
/// duplicate the indexer is about to skip. The primary location points
/// at `second` (the duplicate the user just added); a located detail
/// points back at `first`, so the renderer underlines both sites.
fn duplicate_id_diagnostic(
    id: &str,
    first: &quarto_source_map::SourceInfo,
    second: &quarto_source_map::SourceInfo,
) -> DiagnosticMessage {
    quarto_error_reporting::DiagnosticMessageBuilder::error("Duplicate crossref identifier")
        .with_code("Q-15-1")
        .with_location(second.clone())
        .problem(format!(
            "The crossref identifier `{id}` is defined more than once. Each \
             crossref id must be unique within a document so a reference like \
             `@{id}` resolves to exactly one target."
        ))
        .add_detail_at("first defined here", first.clone())
        .add_hint("Give one of the targets a different `label:` (or `#id`).")
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crossref::RefTypeRegistry;
    use crate::transforms::FloatRefTargetSugarTransform;
    use hashlink::LinkedHashMap;
    use quarto_pandoc_types::attr::{Attr, AttrSourceInfo};
    use quarto_pandoc_types::block::{Block, CodeBlock, Div, Header, Paragraph};
    use quarto_pandoc_types::inline::{Inline, Str};
    use quarto_source_map::{FileId, SourceInfo};

    fn si() -> SourceInfo {
        SourceInfo::original(FileId(0), 0, 0)
    }

    fn attr_id(id: &str) -> Attr {
        (id.to_string(), Vec::new(), LinkedHashMap::new()).into()
    }

    fn header(level: usize, id: &str, text: &str) -> Block {
        Block::Header(Box::new(Header {
            level,
            attr: attr_id(id),
            content: vec![Inline::Str(Str {
                text: text.to_string(),
                source_info: si(),
            })],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn header_with_class(level: usize, id: &str, class: &str, text: &str) -> Block {
        Block::Header(Box::new(Header {
            level,
            attr: (
                id.to_string(),
                vec![class.to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![Inline::Str(Str {
                text: text.to_string(),
                source_info: si(),
            })],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn fig_div(id: &str, caption: &str) -> Block {
        Block::Div(Box::new(Div {
            attr: attr_id(id),
            content: vec![
                Block::CodeBlock(Box::new(CodeBlock {
                    attr: (String::new(), vec!["python".into()], LinkedHashMap::new()).into(),
                    text: "x=1".into(),
                    source_info: si(),
                    attr_source: AttrSourceInfo::empty(),
                })),
                Block::Paragraph(Paragraph {
                    content: vec![Inline::Str(Str {
                        text: caption.into(),
                        source_info: si(),
                    })],
                    source_info: si(),
                }),
            ],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn para(text: &str) -> Block {
        Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: text.into(),
                source_info: si(),
            })],
            source_info: si(),
        })
    }

    /// The shape `SectionizeTransform` produces: a `Div#id.section.levelN`
    /// whose first child is the header with its id moved onto the div (the
    /// header's own id is empty).
    fn section_div(id: &str, level: usize, children: Vec<Block>) -> Block {
        Block::Div(Box::new(Div {
            attr: (
                id.to_string(),
                vec!["section".to_string(), format!("level{level}")],
                LinkedHashMap::new(),
            )
                .into(),
            content: children,
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    /// Run sugaring + indexing end-to-end on a block list and return the
    /// resulting (ast, index, diagnostics).
    async fn run(blocks: Vec<Block>) -> (Pandoc, CrossrefIndex, Vec<DiagnosticMessage>) {
        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
        use crate::render::{BinaryDependencies, RenderContext};
        use std::path::PathBuf;

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        ctx.ref_type_registry = Some(RefTypeRegistry::builtin());
        ctx.crossref_index = Some(CrossrefIndex::new(FileId(0)));

        let mut ast = Pandoc {
            meta: quarto_pandoc_types::ConfigValue::default(),
            blocks,
        };

        FloatRefTargetSugarTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        CrossrefIndexTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();

        (ast, ctx.crossref_index.unwrap(), ctx.diagnostics)
    }

    /// Like `run`, but with an explicit `ChapterSeed` (book-projects P0:
    /// chapters seed the section counter and mark entries `in_appendix`).
    async fn run_with_seed(
        blocks: Vec<Block>,
        seed: crate::render::ChapterSeed,
    ) -> (Pandoc, CrossrefIndex, Vec<DiagnosticMessage>) {
        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
        use crate::render::{BinaryDependencies, RenderContext};
        use std::path::PathBuf;

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        ctx.ref_type_registry = Some(RefTypeRegistry::builtin());
        ctx.crossref_index = Some(CrossrefIndex::new(FileId(0)));
        ctx.chapter_seed = Some(seed);

        let mut ast = Pandoc {
            meta: quarto_pandoc_types::ConfigValue::default(),
            blocks,
        };

        FloatRefTargetSugarTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        CrossrefIndexTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();

        (ast, ctx.crossref_index.unwrap(), ctx.diagnostics)
    }

    /// Like `run`, but with an explicit output format — used to pin the
    /// HTML-only gating of sec-target registration (the pandoc-hybrid
    /// pipeline also runs crossref-index, and registering there would let
    /// resolve consume `@sec-` cites before the vendored Lua sees them).
    async fn run_with_format(
        blocks: Vec<Block>,
        format: crate::format::Format,
    ) -> (Pandoc, CrossrefIndex, Vec<DiagnosticMessage>) {
        run_with_format_and_meta(blocks, format, quarto_pandoc_types::ConfigValue::default()).await
    }

    /// `run_with_format` with explicit document metadata (P0's
    /// number-sections gating tests need both knobs at once).
    async fn run_with_format_and_meta(
        blocks: Vec<Block>,
        format: crate::format::Format,
        meta: quarto_pandoc_types::ConfigValue,
    ) -> (Pandoc, CrossrefIndex, Vec<DiagnosticMessage>) {
        use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
        use crate::render::{BinaryDependencies, RenderContext};
        use std::path::PathBuf;

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        ctx.ref_type_registry = Some(RefTypeRegistry::builtin());
        ctx.crossref_index = Some(CrossrefIndex::new(FileId(0)));

        let mut ast = Pandoc { meta, blocks };

        FloatRefTargetSugarTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        CrossrefIndexTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();

        (ast, ctx.crossref_index.unwrap(), ctx.diagnostics)
    }

    /// Like `run`, but with explicit document metadata — used to pin the
    /// `crossref.chapters` effect on `max_heading` (book-projects P0).
    async fn run_with_meta(
        blocks: Vec<Block>,
        meta: quarto_pandoc_types::ConfigValue,
    ) -> (Pandoc, CrossrefIndex, Vec<DiagnosticMessage>) {
        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
        use crate::render::{BinaryDependencies, RenderContext};
        use std::path::PathBuf;

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        ctx.ref_type_registry = Some(RefTypeRegistry::builtin());
        ctx.crossref_index = Some(CrossrefIndex::new(FileId(0)));

        let mut ast = Pandoc { meta, blocks };

        FloatRefTargetSugarTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        CrossrefIndexTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();

        (ast, ctx.crossref_index.unwrap(), ctx.diagnostics)
    }

    fn chapters_meta(v: bool) -> quarto_pandoc_types::ConfigValue {
        use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
        let entry = |key: &str, value: ConfigValue| ConfigMapEntry {
            key: key.to_string(),
            key_source: si(),
            value,
        };
        ConfigValue::new_map(
            vec![entry(
                "crossref",
                ConfigValue::new_map(
                    vec![entry("chapters", ConfigValue::new_bool(v, si()))],
                    si(),
                ),
            )],
            si(),
        )
    }

    // ── P0: headers register as `sec` crossref targets ──────────────
    //
    // sections.lua registers every numbered (non-`.unnumbered`) header
    // whose id classifies as `sec`, regardless of `number-sections` —
    // registration is what makes `@sec-` refs resolve; only the *visible*
    // numbering is gated on the option.

    /// `number-sections: <v>` document metadata (top-level key).
    fn number_sections_meta(v: bool) -> quarto_pandoc_types::ConfigValue {
        use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
        ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "number-sections".to_string(),
                key_source: si(),
                value: ConfigValue::new_bool(v, si()),
            }],
            si(),
        )
    }

    #[tokio::test]
    async fn number_attr_stashed_only_with_number_sections() {
        // sections.lua: with `number-sections` on (and level within
        // number-depth), every numbered header carries a `number` kv the
        // HTML writer emits as `data-number`. Off by default.
        let blocks = || vec![header(1, "sec-a", "A"), header(2, "sec-b", "B")];

        let (ast, _idx, _d) = run_with_meta(blocks(), number_sections_meta(true)).await;
        let Block::Header(h1) = &ast.blocks[0] else {
            panic!()
        };
        assert_eq!(h1.attr.2.get("number").map(String::as_str), Some("1"));
        let Block::Header(h2) = &ast.blocks[1] else {
            panic!()
        };
        assert_eq!(h2.attr.2.get("number").map(String::as_str), Some("1.1"));

        let (ast, _idx, _d) = run(blocks()).await;
        let Block::Header(h1) = &ast.blocks[0] else {
            panic!()
        };
        assert!(
            h1.attr.2.get("number").is_none(),
            "no number kv without number-sections"
        );
    }

    #[tokio::test]
    async fn number_attr_skips_unnumbered_and_non_html() {
        // Unnumbered headers never get a number (the early-return precedes
        // the stash, as in sections.lua).
        let (ast, _idx, _d) = run_with_meta(
            vec![
                header_with_class(1, "sec-u", "unnumbered", "U"),
                header(1, "sec-a", "A"),
            ],
            number_sections_meta(true),
        )
        .await;
        let Block::Header(u) = &ast.blocks[0] else {
            panic!()
        };
        assert!(u.attr.2.get("number").is_none());
        let Block::Header(a) = &ast.blocks[1] else {
            panic!()
        };
        assert_eq!(a.attr.2.get("number").map(String::as_str), Some("1"));

        // Pandoc-hybrid formats never get the stash — their numbering is
        // the vendored Lua filters' job (or the writer's).
        let (ast, _idx, _d) = run_with_format_and_meta(
            vec![header(1, "sec-a", "A")],
            crate::format::Format::pdf(),
            number_sections_meta(true),
        )
        .await;
        let Block::Header(h) = &ast.blocks[0] else {
            panic!()
        };
        assert!(
            h.attr.2.get("number").is_none(),
            "number stash is native-HTML-only"
        );
    }

    #[tokio::test]
    async fn headers_register_as_sec_targets() {
        let (_ast, idx, diags) = run(vec![
            header(1, "sec-intro", "Intro"),
            header(2, "sec-deep", "Deep"),
            header(1, "sec-next", "Next"),
            header(1, "introduction", "No prefix"),
        ])
        .await;
        assert!(diags.is_empty(), "diagnostics: {diags:?}");
        let intro = idx.get("sec-intro").expect("sec-intro registered");
        assert_eq!(intro.ref_type, "sec");
        assert_eq!(intro.order.section, vec![1]);
        assert_eq!(intro.order.order, 1);
        let deep = idx.get("sec-deep").expect("sec-deep registered");
        assert_eq!(deep.order.section, vec![1, 1]);
        let next = idx.get("sec-next").expect("sec-next registered");
        assert_eq!(next.order.section, vec![2]);
        assert!(
            idx.get("introduction").is_none(),
            "ids that don't classify as sec are not registered"
        );
        // The header's content inlines become the entry's caption (link
        // text source for cross-file refs, P5).
        let caption = intro.caption.as_ref().expect("caption from header");
        assert!(
            matches!(&caption[0], Inline::Str(s) if s.text == "Intro"),
            "caption: {caption:?}"
        );
    }

    #[tokio::test]
    async fn sectionized_headers_register_with_section_div_ids() {
        // Amendment A: in the real native-HTML pipeline, SectionizeTransform
        // has moved every header id onto its `Div.section` wrapper by the
        // time this transform runs — the header's own id is empty. The
        // walker recovers the id from the innermost enclosing section div,
        // and numbering follows document order across nesting.
        let (ast, idx, diags) = run(vec![
            section_div(
                "sec-intro",
                1,
                vec![
                    header(1, "", "Intro"),
                    para("body"),
                    section_div("sec-deep", 2, vec![header(2, "", "Deep")]),
                ],
            ),
            section_div("sec-next", 1, vec![header(1, "", "Next")]),
        ])
        .await;
        assert!(diags.is_empty(), "diagnostics: {diags:?}");
        assert_eq!(idx.get("sec-intro").unwrap().order.section, vec![1]);
        assert_eq!(idx.get("sec-deep").unwrap().order.section, vec![1, 1]);
        assert_eq!(idx.get("sec-next").unwrap().order.section, vec![2]);
        // The section divs survive sugaring as Divs (never FloatRefTargets).
        assert!(
            matches!(&ast.blocks[0], Block::Div(d) if d.attr.0 == "sec-intro"),
            "section div stays a Div: {:?}",
            ast.blocks[0]
        );
        // The recovered ids also land on the headings records (P4/P5's
        // cross-file link fixup keys off them).
        assert!(
            idx.headings
                .iter()
                .any(|h| h.identifier.as_deref() == Some("sec-deep")),
            "heading recorded with its section div's id: {:?}",
            idx.headings
        );
    }

    #[tokio::test]
    async fn unnumbered_header_skips_numbering_but_is_recorded() {
        // sections.lua's order of operations: indexAddHeading runs
        // unconditionally, THEN the .unnumbered early-return skips the
        // counter advance and sec registration.
        let (_ast, idx, diags) = run(vec![
            header(1, "sec-first", "First"),
            header_with_class(1, "sec-unnum", "unnumbered", "Unnumbered"),
            header(1, "sec-second", "Second"),
        ])
        .await;
        assert!(diags.is_empty(), "diagnostics: {diags:?}");
        assert!(
            idx.get("sec-unnum").is_none(),
            "unnumbered headings are not registered as sec targets"
        );
        assert_eq!(
            idx.get("sec-second").unwrap().order.section,
            vec![2],
            "the unnumbered heading must not advance the section counter"
        );
        assert!(
            idx.headings
                .iter()
                .any(|h| h.identifier.as_deref() == Some("sec-unnum")),
            "unnumbered headings are still recorded in index.headings \
             (cross-file link fixup needs every chapter's heading)"
        );
    }

    #[tokio::test]
    async fn chapter_seed_offsets_section_numbering() {
        // The P4 contract: a chapter rendered standalone starts its
        // counter at its chapter number (seed sections = [n-1]).
        let (_ast, idx, diags) = run_with_seed(
            vec![header(1, "sec-a", "A"), header(2, "sec-b", "B")],
            crate::render::ChapterSeed {
                chapter_number: 2,
                is_appendix: false,
            },
        )
        .await;
        assert!(diags.is_empty(), "diagnostics: {diags:?}");
        assert_eq!(idx.get("sec-a").unwrap().order.section, vec![2]);
        assert_eq!(idx.get("sec-b").unwrap().order.section, vec![2, 1]);
    }

    #[tokio::test]
    async fn appendix_seed_marks_entries_in_appendix() {
        let (_ast, idx, diags) = run_with_seed(
            vec![header(1, "sec-app", "Appendix")],
            crate::render::ChapterSeed {
                chapter_number: 1,
                is_appendix: true,
            },
        )
        .await;
        assert!(diags.is_empty(), "diagnostics: {diags:?}");
        assert!(
            idx.get("sec-app").unwrap().in_appendix,
            "entries registered under an appendix seed are marked in_appendix"
        );
        // Ordinary (unseeded) documents never mark entries in_appendix.
        let (_ast, idx, _) = run(vec![header(1, "sec-plain", "Plain")]).await;
        assert!(!idx.get("sec-plain").unwrap().in_appendix);
    }

    #[tokio::test]
    async fn sec_registration_is_format_agnostic() {
        // `sec`-target registration must run for every format, not just
        // HTML: q2's crossref resolution is fully native Rust with no live
        // Lua filter chain that resolves `@sec-` for pandoc-hybrid or
        // unimplemented (e.g. PDF) writers. Only the *visible* `number` kv
        // stash (see `number_attr_skips_unnumbered_and_non_html`) is
        // HTML-only.
        let (_ast, idx, _diags) =
            run_with_format(vec![header(1, "sec-a", "A")], crate::format::Format::pdf()).await;
        assert!(
            idx.get("sec-a").is_some(),
            "sec targets must register regardless of format"
        );
        // The section counter still advances for every format — floats get
        // section-relative numbers from it.
        let (_ast, idx, _diags) = run_with_format(
            vec![header(1, "intro", "Intro"), fig_div("fig-x", "cap")],
            crate::format::Format::pdf(),
        )
        .await;
        assert_eq!(idx.get("fig-x").unwrap().order.section, vec![1]);
    }

    #[tokio::test]
    async fn max_heading_tracks_shallowest_header_level() {
        // Port of Q1's maxHeading (crossref/options.lua +
        // normalize/flags.lua): min(7, min header level), forced to 1 when
        // `crossref.chapters` is set.
        let (_a, idx, _d) = run(vec![header(2, "sec-a", "A"), header(3, "sec-b", "B")]).await;
        assert_eq!(idx.max_heading, 2, "H2-led document");
        let (_a, idx, _d) = run(vec![header(2, "sec-a", "A"), header(1, "sec-b", "B")]).await;
        assert_eq!(idx.max_heading, 1, "a later H1 still lowers the scan");
        let (_a, idx, _d) = run_with_meta(vec![header(2, "sec-a", "A")], chapters_meta(true)).await;
        assert_eq!(idx.max_heading, 1, "chapters forces 1");
        let (_a, idx, _d) = run(vec![para("no headers")]).await;
        assert_eq!(idx.max_heading, 7, "headerless document keeps the cap");
    }

    #[tokio::test]
    async fn assigns_order_to_single_figure() {
        let (ast, idx, diags) = run(vec![fig_div("fig-one", "Cap 1")]).await;
        assert!(diags.is_empty());
        assert_eq!(idx.entries.len(), 1);
        let entry = idx.get("fig-one").unwrap();
        assert_eq!(entry.ref_type, "fig");
        assert_eq!(entry.order.order, 1);
        assert!(entry.order.section.is_empty());

        // And the order is written into the node's plain_data too.
        let Block::Custom(node) = &ast.blocks[0] else {
            panic!();
        };
        assert_eq!(
            node.plain_data.get("order").unwrap().get("order").unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn counts_per_ref_type() {
        let (_, idx, _) = run(vec![
            fig_div("fig-one", "f1"),
            fig_div("fig-two", "f2"),
            // tbl has its own counter — wrap in a tbl-prefix div.
            Block::Div(Box::new(Div {
                attr: attr_id("tbl-one"),
                content: vec![Block::Paragraph(Paragraph {
                    content: vec![],
                    source_info: si(),
                })],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            })),
        ])
        .await;
        assert_eq!(idx.get("fig-one").unwrap().order.order, 1);
        assert_eq!(idx.get("fig-two").unwrap().order.order, 2);
        assert_eq!(idx.get("tbl-one").unwrap().order.order, 1);
    }

    #[tokio::test]
    async fn captures_section_path() {
        let (_, idx, _) = run(vec![
            header(1, "intro", "Intro"),
            fig_div("fig-in-intro", "cap"),
            header(1, "methods", "Methods"),
            header(2, "details", "Details"),
            fig_div("fig-in-details", "cap"),
        ])
        .await;
        assert_eq!(idx.get("fig-in-intro").unwrap().order.section, vec![1]);
        assert_eq!(idx.get("fig-in-details").unwrap().order.section, vec![2, 1]);
    }

    #[tokio::test]
    async fn duplicate_id_emits_diagnostic_and_keeps_first() {
        let (_, idx, diags) = run(vec![
            fig_div("fig-dup", "first caption"),
            fig_div("fig-dup", "second caption"),
        ])
        .await;
        assert_eq!(diags.len(), 1);
        // Only the first entry is in the index.
        assert_eq!(idx.entries.len(), 1);
    }

    // bd-rr6qzcvu: the duplicate-id diagnostic must be a structured,
    // coded, located diagnostic — not a bare string. It carries `Q-15-1`,
    // a primary location (the duplicate occurrence), and a detail located
    // at the first occurrence, so the renderer underlines both sites.
    #[tokio::test]
    async fn duplicate_id_diagnostic_is_coded_and_located() {
        use quarto_error_reporting::DiagnosticKind;

        let (_, _idx, diags) = run(vec![
            fig_div("fig-dup", "first caption"),
            fig_div("fig-dup", "second caption"),
        ])
        .await;
        assert_eq!(diags.len(), 1);
        let diag = &diags[0];

        assert_eq!(diag.code.as_deref(), Some("Q-15-1"), "must carry the code");
        assert_eq!(diag.kind, DiagnosticKind::Error, "duplicate ids are errors");
        assert!(
            diag.location.is_some(),
            "must have a primary location (the duplicate occurrence)"
        );
        assert!(
            diag.details.iter().any(|d| d.location.is_some()),
            "must point at the first occurrence via a located detail"
        );
        // The offending id is still named, for users reading the bare text.
        let text = diag.to_text(None);
        assert!(
            text.contains("fig-dup"),
            "diagnostic text must name the duplicate id; got: {text}"
        );
    }

    #[test]
    fn section_stack_algo_basic() {
        let mut s = Vec::new();
        advance_sections(&mut s, 1);
        assert_eq!(s, vec![1]);
        advance_sections(&mut s, 1);
        assert_eq!(s, vec![2]);
        advance_sections(&mut s, 2);
        assert_eq!(s, vec![2, 1]);
        advance_sections(&mut s, 3);
        assert_eq!(s, vec![2, 1, 1]);
        advance_sections(&mut s, 3);
        assert_eq!(s, vec![2, 1, 2]);
        advance_sections(&mut s, 2);
        assert_eq!(s, vec![2, 2]);
        advance_sections(&mut s, 1);
        assert_eq!(s, vec![3]);
    }

    #[test]
    fn section_stack_skips_levels() {
        // H1 then H3 without an H2: level-2 entry is implicit-zero, which
        // is... a reader convention, not a crossref correctness concern.
        // We mirror the classic behavior: pad with zeros, then increment.
        let mut s = Vec::new();
        advance_sections(&mut s, 1);
        advance_sections(&mut s, 3);
        assert_eq!(s, vec![1, 0, 1]);
    }

    #[tokio::test]
    async fn caption_inlines_recorded_from_plain_caption() {
        // bd-n3sark9b: a Plain-first caption_long (what `![cap](img){#fig-x}`
        // and Table captions produce) must still populate the index
        // entry's caption, not leave it `None`.
        let mut node = CustomNode::new("FloatRefTarget", attr_id("fig-plain"), si());
        node.plain_data = serde_json::json!({
            "ref_type": "fig",
            "kind": "Figure",
            "identifier": "fig-plain",
        });
        node.slots.insert("content".into(), Slot::Blocks(vec![]));
        node.slots.insert(
            "caption_long".into(),
            Slot::Blocks(vec![Block::Plain(quarto_pandoc_types::block::Plain {
                content: vec![Inline::Str(Str {
                    text: "Plain caption".into(),
                    source_info: si(),
                })],
                source_info: si(),
            })]),
        );
        let caption = extract_caption_inlines(&node).expect("caption inlines from Plain");
        assert_eq!(caption.len(), 1);
        match &caption[0] {
            Inline::Str(s) => assert_eq!(s.text, "Plain caption"),
            other => panic!("unexpected inline {other:?}"),
        }
    }

    #[tokio::test]
    async fn caption_inlines_recorded_on_entry() {
        let (_, idx, _) = run(vec![fig_div("fig-caption", "Hello caption")]).await;
        let entry = idx.get("fig-caption").unwrap();
        let caption = entry.caption.as_ref().expect("caption inlines recorded");
        assert_eq!(caption.len(), 1);
        match &caption[0] {
            Inline::Str(s) => assert_eq!(s.text, "Hello caption"),
            other => panic!("expected Str, got {:?}", other),
        }
    }

    /// Run equation label sugaring + float sugaring + indexing.
    async fn run_with_equations(
        blocks: Vec<Block>,
    ) -> (Pandoc, CrossrefIndex, Vec<DiagnosticMessage>) {
        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
        use crate::render::{BinaryDependencies, RenderContext};
        use crate::transforms::EquationLabelTransform;
        use std::path::PathBuf;

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        ctx.ref_type_registry = Some(RefTypeRegistry::builtin());
        ctx.crossref_index = Some(CrossrefIndex::new(FileId(0)));

        let mut ast = Pandoc {
            meta: quarto_pandoc_types::ConfigValue::default(),
            blocks,
        };

        FloatRefTargetSugarTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        EquationLabelTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        CrossrefIndexTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();

        (ast, ctx.crossref_index.unwrap(), ctx.diagnostics)
    }

    fn eq_para(id: &str, math_text: &str) -> Block {
        use quarto_pandoc_types::inline::{Math, MathType, Span};
        Block::Paragraph(Paragraph {
            content: vec![Inline::Span(Box::new(Span {
                attr: (
                    id.to_string(),
                    vec!["quarto-math-with-attribute".to_string()],
                    LinkedHashMap::new(),
                )
                    .into(),
                content: vec![Inline::Math(Box::new(Math {
                    math_type: MathType::DisplayMath,
                    text: math_text.to_string(),
                    source_info: si(),
                    text_source: None,
                }))],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            }))],
            source_info: si(),
        })
    }

    #[tokio::test]
    async fn indexes_labelled_equation() {
        let (_, idx, diags) = run_with_equations(vec![eq_para("eq-einstein", "e = mc^2")]).await;
        assert!(diags.is_empty(), "no diagnostics: {:?}", diags);
        assert_eq!(idx.entries.len(), 1);
        let entry = idx.get("eq-einstein").unwrap();
        assert_eq!(entry.ref_type, "eq");
        assert_eq!(entry.order.order, 1);
    }

    #[tokio::test]
    async fn equation_counter_independent_from_figures() {
        let (_, idx, _) = run_with_equations(vec![
            fig_div("fig-one", "f1"),
            eq_para("eq-first", "x^2"),
            fig_div("fig-two", "f2"),
            eq_para("eq-second", "y^2"),
        ])
        .await;
        assert_eq!(idx.get("fig-one").unwrap().order.order, 1);
        assert_eq!(idx.get("fig-two").unwrap().order.order, 2);
        assert_eq!(idx.get("eq-first").unwrap().order.order, 1);
        assert_eq!(idx.get("eq-second").unwrap().order.order, 2);
    }

    #[tokio::test]
    async fn equation_captures_section_path() {
        let (_, idx, _) = run_with_equations(vec![
            header(1, "sec1", "Section 1"),
            eq_para("eq-a", "a"),
            header(2, "sec1-1", "Section 1.1"),
            eq_para("eq-b", "b"),
        ])
        .await;
        assert_eq!(idx.get("eq-a").unwrap().order.section, vec![1]);
        assert_eq!(idx.get("eq-b").unwrap().order.section, vec![1, 1]);
    }
    // ── Plan 1.1: per-chapter counter reset (chapters mode) ─────────

    fn tbl_div(id: &str) -> Block {
        Block::Div(Box::new(Div {
            attr: attr_id(id),
            content: vec![Block::Paragraph(Paragraph {
                content: vec![],
                source_info: si(),
            })],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn two_chapter_blocks() -> Vec<Block> {
        vec![
            header(1, "sec-one", "One"),
            fig_div("fig-a", "a"),
            tbl_div("tbl-a"),
            fig_div("fig-a2", "a2"),
            header(1, "sec-two", "Two"),
            fig_div("fig-b", "b"),
            tbl_div("tbl-b"),
            header(2, "sec-two-sub", "Sub"),
        ]
    }

    #[tokio::test]
    async fn chapters_mode_resets_counters_at_each_h1() {
        let (_a, idx, _d) = run_with_meta(two_chapter_blocks(), chapters_meta(true)).await;
        let o = |id: &str| {
            let e = idx.get(id).unwrap();
            (e.order.section.clone(), e.order.order)
        };
        assert_eq!(o("fig-a"), (vec![1], 1));
        assert_eq!(o("fig-a2"), (vec![1], 2));
        assert_eq!(o("fig-b"), (vec![2], 1));
        assert_eq!(o("tbl-a"), (vec![1], 1));
        assert_eq!(o("tbl-b"), (vec![2], 1));
        // `sec` counters reset too (Q1 resets nextOrder for every type).
        assert_eq!(o("sec-one").1, 1);
        assert_eq!(o("sec-two").1, 1, "sec order restarts at the new chapter");
        assert_eq!(o("sec-two-sub"), (vec![2, 1], 2));
    }

    #[tokio::test]
    async fn without_chapters_mode_counters_run_on() {
        let (_a, idx, _d) = run(two_chapter_blocks()).await;
        assert_eq!(idx.get("fig-b").unwrap().order.order, 3);
        assert_eq!(idx.get("tbl-b").unwrap().order.order, 2);
        let (_a, idx, _d) = run_with_meta(two_chapter_blocks(), chapters_meta(false)).await;
        assert_eq!(idx.get("fig-b").unwrap().order.order, 3);
    }

    #[tokio::test]
    async fn unnumbered_h1_does_not_reset_in_chapters_mode() {
        let (_a, idx, _d) = run_with_meta(
            vec![
                header(1, "sec-one", "One"),
                fig_div("fig-a", "a"),
                header_with_class(1, "sec-u", "unnumbered", "U"),
                fig_div("fig-after", "after"),
            ],
            chapters_meta(true),
        )
        .await;
        let e = idx.get("fig-after").unwrap();
        assert_eq!(e.order.section, vec![1], "continues the previous chapter");
        assert_eq!(e.order.order, 2, "counter is not reset");
    }

    #[tokio::test]
    async fn leading_unnumbered_h1_then_h2_has_chapter_zero() {
        // Q1 prints `Figure 1` (not `0.1`) for this shape; the display
        // layer keys on `section[0] == 0`, so the index must record it.
        let (_a, idx, _d) = run_with_meta(
            vec![
                header_with_class(1, "sec-u", "unnumbered", "U"),
                header(2, "sec-s", "S"),
                fig_div("fig-x", "x"),
            ],
            chapters_meta(true),
        )
        .await;
        let e = idx.get("fig-x").unwrap();
        assert_eq!(e.order.section, vec![0, 1]);
        assert_eq!(e.order.order, 1);
    }

    // ── Plan 2.1: merged-book numbering from `quarto-book-item-*` ────
    //
    // A merged book document carries each chapter's kind, number and
    // appendix state on its headings (`project::book::merge`). The index
    // reads them in place of Quarto 1's `currentFileMetadataState()`.

    use crate::project::book::merge::merge_book_chapters;
    use crate::project::book::render_item::{BookRenderItem, BookRenderItemKind};

    /// One merged-book item and the blocks of its chapter body. The
    /// body's first header becomes the chapter heading, as in the merge.
    struct Item {
        kind: BookRenderItemKind,
        file: Option<&'static str>,
        number: Option<u32>,
        text: Option<&'static str>,
        blocks: Vec<Block>,
    }

    fn home(blocks: Vec<Block>) -> Item {
        Item {
            kind: BookRenderItemKind::Index,
            file: Some("index.qmd"),
            number: None,
            text: None,
            blocks,
        }
    }

    fn chapter(file: &'static str, number: Option<u32>, blocks: Vec<Block>) -> Item {
        Item {
            kind: BookRenderItemKind::Chapter,
            file: Some(file),
            number,
            text: None,
            blocks,
        }
    }

    fn part(title: &'static str) -> Item {
        Item {
            kind: BookRenderItemKind::Part,
            file: None,
            number: None,
            text: Some(title),
            blocks: vec![],
        }
    }

    fn appendix_divider() -> Item {
        Item {
            kind: BookRenderItemKind::Appendix,
            file: None,
            number: None,
            text: Some("Appendices {.unnumbered}"),
            blocks: vec![],
        }
    }

    fn appendix(file: &'static str, number: Option<u32>, blocks: Vec<Block>) -> Item {
        Item {
            kind: BookRenderItemKind::Appendix,
            file: Some(file),
            number,
            text: None,
            blocks,
        }
    }

    fn merged(items: Vec<Item>) -> Vec<Block> {
        let chapters = items
            .into_iter()
            .map(|i| {
                let item = BookRenderItem {
                    kind: i.kind,
                    depth: 0,
                    text: i.text.map(str::to_string),
                    file: i.file.map(std::path::PathBuf::from),
                    number: i.number,
                    heading_title: None,
                };
                let pandoc = Pandoc {
                    meta: quarto_pandoc_types::ConfigValue::default(),
                    blocks: i.blocks,
                };
                (item, pandoc)
            })
            .collect();
        merge_book_chapters(chapters, quarto_pandoc_types::ConfigValue::default(), None).blocks
    }

    /// Book defaults (`number-sections` and `crossref.chapters` on), as
    /// `apply_format_defaults` seeds them for a book project.
    fn book_meta() -> quarto_pandoc_types::ConfigValue {
        let mut meta = quarto_pandoc_types::ConfigValue::default();
        crate::project::book::config::apply_format_defaults(&mut meta);
        meta
    }

    async fn run_book(
        items: Vec<Item>,
        meta: quarto_pandoc_types::ConfigValue,
    ) -> (Pandoc, CrossrefIndex) {
        let (ast, idx, _d) =
            run_with_format_and_meta(merged(items), crate::format::Format::html(), meta).await;
        (ast, idx)
    }

    fn find_header<'a>(blocks: &'a [Block], id: &str) -> Option<&'a Header> {
        for b in blocks {
            match b {
                Block::Header(h) if h.attr.0 == id => return Some(h),
                Block::Div(d) => {
                    if let Some(h) = find_header(&d.content, id) {
                        return Some(h);
                    }
                }
                Block::BulletList(bl) => {
                    for item in &bl.content {
                        if let Some(h) = find_header(item, id) {
                            return Some(h);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The visible number stamped on the heading with `id`.
    fn heading_number(ast: &Pandoc, id: &str) -> Option<String> {
        find_header(&ast.blocks, id)
            .unwrap_or_else(|| panic!("no heading #{id}"))
            .attr
            .2
            .get("number")
            .cloned()
    }

    fn chapter_of(idx: &CrossrefIndex, id: &str) -> Option<String> {
        idx.get(id)
            .unwrap_or_else(|| panic!("no entry {id}"))
            .chapter
            .clone()
    }

    fn section_of(idx: &CrossrefIndex, id: &str) -> (Vec<u32>, u32) {
        let e = idx.get(id).unwrap_or_else(|| panic!("no entry {id}"));
        (e.order.section.clone(), e.order.order)
    }

    /// Home page, a part, three chapters (the second with an extra
    /// top-level heading), the appendix divider and two appendix chapters.
    fn full_book() -> Vec<Item> {
        vec![
            home(vec![
                header(1, "sec-home", "Home"),
                fig_div("fig-home", "h"),
            ]),
            part("Part I"),
            chapter(
                "one.qmd",
                Some(1),
                vec![
                    header(1, "sec-one", "One"),
                    fig_div("fig-one", "1"),
                    header(2, "sec-one-sub", "Sub"),
                    fig_div("fig-one-sub", "1b"),
                ],
            ),
            chapter(
                "two.qmd",
                Some(2),
                vec![
                    header(1, "sec-two", "Two"),
                    fig_div("fig-two", "2"),
                    header(1, "sec-extra", "Extra top-level"),
                    fig_div("fig-extra", "e"),
                ],
            ),
            chapter(
                "three.qmd",
                Some(3),
                vec![header(1, "sec-three", "Three"), fig_div("fig-three", "3")],
            ),
            appendix_divider(),
            appendix(
                "a1.qmd",
                Some(1),
                vec![
                    header(1, "sec-app1", "App One"),
                    fig_div("fig-app1", "a1"),
                    header(2, "sec-app1-sub", "App sub"),
                ],
            ),
            appendix(
                "a2.qmd",
                Some(2),
                vec![header(1, "sec-app2", "App Two"), fig_div("fig-app2", "a2")],
            ),
        ]
    }

    /// A crossref-eligible custom node (`FloatRefTarget`, `Theorem`,
    /// `Equation`, `Callout` all carry this plain_data triple).
    fn target_node(id: &str, ref_type: &str, kind: &str) -> Block {
        let mut node = CustomNode::new(kind, attr_id(id), si());
        node.plain_data = serde_json::json!({
            "ref_type": ref_type,
            "kind": kind,
            "identifier": id,
        });
        node.slots.insert("content".into(), Slot::Blocks(vec![]));
        Block::Custom(Box::new(node))
    }

    fn find_target<'a>(blocks: &'a [Block], id: &str) -> Option<&'a CustomNode> {
        for b in blocks {
            match b {
                Block::Custom(n) if n.attr.0 == id => return Some(n),
                Block::Div(d) => {
                    if let Some(n) = find_target(&d.content, id) {
                        return Some(n);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn wire_order(ast: &Pandoc, id: &str) -> serde_json::Value {
        find_target(&ast.blocks, id)
            .unwrap_or_else(|| panic!("no target #{id}"))
            .plain_data
            .get("order")
            .unwrap_or_else(|| panic!("no order on #{id}"))
            .clone()
    }

    /// Plan 2.2: the chapter component rides inside `plain_data.order` for
    /// every target kind, so the Lua shim can compose `chapter.order`.
    #[tokio::test]
    async fn merged_book_wire_order_carries_chapter_component() {
        let items = vec![
            home(vec![
                header(1, "sec-home", "Home"),
                target_node("fig-home", "fig", "FloatRefTarget"),
            ]),
            part("Part I"),
            chapter(
                "one.qmd",
                Some(1),
                vec![
                    header(1, "sec-one", "One"),
                    target_node("fig-one", "fig", "FloatRefTarget"),
                    target_node("thm-one", "thm", "Theorem"),
                    target_node("eq-one", "eq", "Equation"),
                    target_node("nte-one", "nte", "Callout"),
                ],
            ),
            appendix_divider(),
            appendix(
                "a1.qmd",
                Some(1),
                vec![
                    header(1, "sec-app1", "App One"),
                    target_node("fig-app1", "fig", "FloatRefTarget"),
                    target_node("thm-app1", "thm", "Theorem"),
                    target_node("eq-app1", "eq", "Equation"),
                    target_node("nte-app1", "nte", "Callout"),
                ],
            ),
        ];
        let (ast, _idx) = run_book(items, book_meta()).await;
        // Before any numbered chapter: no component, and the key is absent
        // (the exact-shape assertions on single documents rely on that).
        let home = wire_order(&ast, "fig-home");
        assert!(home.get("chapter").is_none(), "{home}");
        for id in ["fig-one", "thm-one", "eq-one", "nte-one"] {
            assert_eq!(wire_order(&ast, id)["chapter"], "1", "{id}");
        }
        for id in ["fig-app1", "thm-app1", "eq-app1", "nte-app1"] {
            assert_eq!(wire_order(&ast, id)["chapter"], "A", "{id}");
        }
    }

    #[tokio::test]
    async fn single_document_wire_order_has_no_chapter_key() {
        let (ast, _idx, _d) = run(vec![target_node("fig-a", "fig", "FloatRefTarget")]).await;
        let order = wire_order(&ast, "fig-a");
        assert_eq!(order, serde_json::json!({"section": [], "order": 1}));
    }

    #[tokio::test]
    async fn merged_book_counts_chapters_sequentially_and_resets_counters() {
        let (ast, idx) = run_book(full_book(), book_meta()).await;
        assert_eq!(section_of(&idx, "fig-one"), (vec![1], 1));
        assert_eq!(chapter_of(&idx, "fig-one").as_deref(), Some("1"));
        assert_eq!(section_of(&idx, "fig-one-sub"), (vec![1, 1], 2));
        assert_eq!(section_of(&idx, "fig-two"), (vec![2], 1));
        // A second numbered H1 advances the chapter and resets the
        // counters (Quarto 1 oracle: `Extra top-level` is the next chapter
        // and `Three` the one after).
        assert_eq!(section_of(&idx, "fig-extra"), (vec![3], 1));
        assert_eq!(section_of(&idx, "fig-three"), (vec![4], 1));
        assert_eq!(chapter_of(&idx, "fig-three").as_deref(), Some("4"));
        assert_eq!(heading_number(&ast, "sec-one").as_deref(), Some("1"));
        assert_eq!(heading_number(&ast, "sec-one-sub").as_deref(), Some("1.1"));
        assert_eq!(heading_number(&ast, "sec-extra").as_deref(), Some("3"));
        assert_eq!(heading_number(&ast, "sec-three").as_deref(), Some("4"));
    }

    #[tokio::test]
    async fn merged_book_appendix_letters_restart_at_a() {
        // The merge restarts appendix numbering at 1 while the index keeps
        // counting chapters sequentially (D11): the first appendix chapter
        // is the fifth heading counted here, so a plain count would say E.
        let (ast, idx) = run_book(full_book(), book_meta()).await;
        assert_eq!(idx.appendix_start, Some(5));
        assert_eq!(section_of(&idx, "fig-app1"), (vec![5], 1));
        assert_eq!(chapter_of(&idx, "fig-app1").as_deref(), Some("A"));
        assert!(idx.get("fig-app1").unwrap().in_appendix);
        assert_eq!(chapter_of(&idx, "fig-app2").as_deref(), Some("B"));
        assert!(!idx.get("fig-three").unwrap().in_appendix);
        assert_eq!(heading_number(&ast, "sec-app1").as_deref(), Some("A"));
        assert_eq!(heading_number(&ast, "sec-app1-sub").as_deref(), Some("A.1"));
        assert_eq!(heading_number(&ast, "sec-app2").as_deref(), Some("B"));
        assert!(idx.get("sec-app1").unwrap().in_appendix);
    }

    #[tokio::test]
    async fn merged_book_unnumbered_items_do_not_count() {
        let (ast, idx) = run_book(full_book(), book_meta()).await;
        // The home page (type `index`, no number), the part heading and
        // the appendix divider take no number and advance nothing.
        assert_eq!(heading_number(&ast, "sec-home"), None);
        assert!(idx.get("sec-home").is_none(), "unnumbered: no sec target");
        // A float in the home page before any numbered chapter has no
        // chapter component (Quarto 1: `Figure 1`), and the first numbered
        // chapter's float is `1.1`.
        assert_eq!(chapter_of(&idx, "fig-home"), None);
        assert_eq!(section_of(&idx, "fig-home").1, 1);
        assert_eq!(section_of(&idx, "fig-one"), (vec![1], 1));
        // The unnumbered home page does not stop `@sec-one` reading
        // chapter 1.
        assert_eq!(idx.get("sec-one").unwrap().order.section, vec![1]);
    }

    #[tokio::test]
    async fn merged_book_unnumbered_chapter_continues_previous_chapter() {
        let (ast, idx) = run_book(
            vec![
                chapter(
                    "one.qmd",
                    Some(1),
                    vec![header(1, "sec-one", "One"), fig_div("fig-one", "1")],
                ),
                chapter(
                    "pre.qmd",
                    None,
                    vec![
                        header(1, "sec-un", "Unnumbered"),
                        fig_div("fig-un", "u"),
                        header(2, "sec-un-sub", "Sub of unnumbered"),
                        fig_div("fig-un2", "u2"),
                    ],
                ),
                chapter(
                    "two.qmd",
                    Some(2),
                    vec![header(1, "sec-two", "Two"), fig_div("fig-two", "2")],
                ),
            ],
            book_meta(),
        )
        .await;
        // Every heading of the unnumbered chapter, at any level, is bare
        // and advances nothing; its floats continue chapter 1's counter.
        assert_eq!(heading_number(&ast, "sec-un"), None);
        assert_eq!(heading_number(&ast, "sec-un-sub"), None);
        assert_eq!(section_of(&idx, "fig-un"), (vec![1], 2));
        assert_eq!(chapter_of(&idx, "fig-un").as_deref(), Some("1"));
        assert_eq!(section_of(&idx, "fig-un2"), (vec![1], 3));
        assert_eq!(heading_number(&ast, "sec-two").as_deref(), Some("2"));
        assert_eq!(section_of(&idx, "fig-two"), (vec![2], 1));
    }

    #[tokio::test]
    async fn merged_book_unstamped_nested_heading_inherits_position() {
        // `stamp_headers` recurses only through Div and BlockQuote, so a
        // heading inside a list carries no `quarto-book-item-*`: it takes
        // the state of the last stamped heading before it.
        let nested = |id: &str, level: usize| {
            Block::BulletList(quarto_pandoc_types::block::BulletList {
                content: vec![vec![header(level, id, "Nested")]],
                source_info: si(),
            })
        };
        let (ast, idx) = run_book(
            vec![
                chapter(
                    "one.qmd",
                    Some(1),
                    vec![header(1, "sec-one", "One"), nested("sec-nested-one", 2)],
                ),
                chapter(
                    "pre.qmd",
                    None,
                    vec![header(1, "sec-un", "Un"), nested("sec-nested-un", 2)],
                ),
                appendix_divider(),
                appendix(
                    "a1.qmd",
                    Some(1),
                    vec![header(1, "sec-app", "App"), nested("sec-nested-app", 2)],
                ),
            ],
            book_meta(),
        )
        .await;
        assert_eq!(
            heading_number(&ast, "sec-nested-one").as_deref(),
            Some("1.1")
        );
        assert_eq!(heading_number(&ast, "sec-nested-un"), None);
        assert_eq!(
            heading_number(&ast, "sec-nested-app").as_deref(),
            Some("A.1")
        );
        assert!(idx.get("sec-nested-app").unwrap().in_appendix);
    }

    #[tokio::test]
    async fn merged_book_second_appendix_h1_and_unnumbered_appendix() {
        // Decided (owner, 2026-12-05): one sequential letter for headings,
        // floats and references. Quarto 1 gives the heading letters of the
        // right-hand column below different values (it mixes two counters,
        // quarto-dev/quarto-cli#15473); floats and references agree.
        //
        //   item                    heading  float
        //   App One                 A        A.1
        //   second H1 of App One    B        B.1
        //   unnumbered appendix     -        B.2
        //   App Two                 C        C.1
        //   App Three               D        D.1
        let (ast, idx) = run_book(
            vec![
                chapter("one.qmd", Some(1), vec![header(1, "sec-one", "One")]),
                appendix_divider(),
                appendix(
                    "a1.qmd",
                    Some(1),
                    vec![
                        header(1, "sec-a1", "App One"),
                        fig_div("fig-a1", "a1"),
                        header(1, "sec-a1b", "Second H1"),
                        fig_div("fig-a1b", "a1b"),
                        header(2, "sec-a1b-sub", "Sub of second"),
                    ],
                ),
                appendix(
                    "un.qmd",
                    None,
                    vec![
                        header(1, "sec-aun", "Unnumbered app"),
                        fig_div("fig-aun", "au"),
                    ],
                ),
                appendix(
                    "a2.qmd",
                    Some(2),
                    vec![header(1, "sec-a2", "App Two"), fig_div("fig-a2", "a2")],
                ),
                appendix(
                    "a3.qmd",
                    Some(3),
                    vec![header(1, "sec-a3", "App Three"), fig_div("fig-a3", "a3")],
                ),
            ],
            book_meta(),
        )
        .await;
        let h = |id: &str| heading_number(&ast, id);
        assert_eq!(h("sec-a1").as_deref(), Some("A"));
        assert_eq!(h("sec-a1b").as_deref(), Some("B"));
        // Quarto 1 prints `A.1` here (same defect) but `Section B.1` for
        // the reference; q2 agrees with the reference.
        assert_eq!(h("sec-a1b-sub").as_deref(), Some("B.1"));
        assert_eq!(h("sec-aun"), None);
        assert_eq!(h("sec-a2").as_deref(), Some("C"));
        assert_eq!(h("sec-a3").as_deref(), Some("D"));
        let float = |id: &str| (chapter_of(&idx, id).unwrap(), section_of(&idx, id).1);
        assert_eq!(float("fig-a1"), ("A".to_string(), 1));
        assert_eq!(float("fig-a1b"), ("B".to_string(), 1));
        assert_eq!(float("fig-aun"), ("B".to_string(), 2));
        assert_eq!(float("fig-a2"), ("C".to_string(), 1));
        assert_eq!(float("fig-a3"), ("D".to_string(), 1));
    }

    #[tokio::test]
    async fn merged_book_unnumbered_appendix_between_numbered_ones() {
        let (ast, idx) = run_book(
            vec![
                chapter("one.qmd", Some(1), vec![header(1, "sec-one", "One")]),
                appendix_divider(),
                appendix("a1.qmd", Some(1), vec![header(1, "sec-a1", "A1")]),
                appendix("un.qmd", None, vec![header(1, "sec-aun", "AU")]),
                appendix("a2.qmd", Some(2), vec![header(1, "sec-a2", "A2")]),
            ],
            book_meta(),
        )
        .await;
        assert_eq!(heading_number(&ast, "sec-aun"), None);
        assert_eq!(heading_number(&ast, "sec-a2").as_deref(), Some("B"));
        assert!(idx.get("sec-a2").unwrap().in_appendix);
    }

    #[tokio::test]
    async fn merged_book_chapters_false_keeps_headings_without_chapter_component() {
        let mut meta = book_meta();
        meta.insert_path(
            &["crossref", "chapters"],
            quarto_pandoc_types::ConfigValue::new_bool(false, si()),
        );
        let (ast, idx) = run_book(full_book(), meta).await;
        assert_eq!(heading_number(&ast, "sec-one").as_deref(), Some("1"));
        assert_eq!(heading_number(&ast, "sec-app1").as_deref(), Some("A"));
        assert_eq!(heading_number(&ast, "sec-app1-sub").as_deref(), Some("A.1"));
        assert_eq!(chapter_of(&idx, "fig-two"), None);
        // Without chapters mode the counters run on across the book.
        assert!(section_of(&idx, "fig-two").1 > 1);
    }

    #[tokio::test]
    async fn merged_book_number_sections_false_leaves_headings_bare() {
        let mut meta = book_meta();
        meta.insert_path(
            &["number-sections"],
            quarto_pandoc_types::ConfigValue::new_bool(false, si()),
        );
        let (ast, idx) = run_book(full_book(), meta).await;
        assert_eq!(heading_number(&ast, "sec-one"), None);
        assert_eq!(heading_number(&ast, "sec-app1"), None);
        // The chapter components are unchanged.
        assert_eq!(chapter_of(&idx, "fig-two").as_deref(), Some("2"));
        assert_eq!(chapter_of(&idx, "fig-app1").as_deref(), Some("A"));
    }

    #[tokio::test]
    async fn merged_book_references_and_numbered_index_count_as_chapters() {
        let (_ast, idx) = run_book(
            vec![
                Item {
                    kind: BookRenderItemKind::Index,
                    file: Some("index.qmd"),
                    number: Some(1),
                    text: None,
                    blocks: vec![header(1, "sec-home", "Home"), fig_div("fig-home", "h")],
                },
                chapter(
                    "two.qmd",
                    Some(2),
                    vec![header(1, "sec-two", "Two"), fig_div("fig-two", "2")],
                ),
                Item {
                    kind: BookRenderItemKind::References,
                    file: Some("references.qmd"),
                    number: Some(3),
                    text: None,
                    blocks: vec![
                        header(1, "sec-refs", "References"),
                        fig_div("fig-refs", "r"),
                    ],
                },
            ],
            book_meta(),
        )
        .await;
        assert_eq!(chapter_of(&idx, "fig-home").as_deref(), Some("1"));
        assert_eq!(chapter_of(&idx, "fig-two").as_deref(), Some("2"));
        assert_eq!(chapter_of(&idx, "fig-refs").as_deref(), Some("3"));
    }

    #[test]
    fn book_defaults_turn_chapters_on_without_a_crossref_key() {
        // The book default supplies `crossref.chapters`, so a book needs no
        // key of its own.
        let meta = book_meta();
        assert_eq!(
            meta.get_path(&["crossref", "chapters"])
                .and_then(|v| v.as_bool()),
            Some(true)
        );
    }

    #[tokio::test]
    async fn first_chapter_front_matter_decides_numbering_for_the_whole_book() {
        // The merged metadata is the first chapter's (Quarto 1 and q2
        // alike), so `number-sections: false` there applies book-wide, and
        // another chapter's own front matter never reaches the index.
        let mut meta = book_meta();
        meta.insert_path(
            &["number-sections"],
            quarto_pandoc_types::ConfigValue::new_bool(false, si()),
        );
        let (ast, _idx) = run_book(full_book(), meta).await;
        assert_eq!(heading_number(&ast, "sec-two"), None);
        assert_eq!(heading_number(&ast, "sec-three"), None);
    }
}
