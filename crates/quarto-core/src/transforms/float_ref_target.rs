/*
 * transforms/float_ref_target.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Sugar transform: canonicalize float crossref targets into
 * CustomNode("FloatRefTarget").
 */

//! Sugar transform that produces the canonical crossref float target shape.
//!
//! This transform runs in the **normalization** phase (see plan D3) and
//! rewrites anything that a user (or pre-engine sugaring, or an engine)
//! wrote in "Div-with-crossref-id" style into a single canonical custom
//! node type: `CustomNode("FloatRefTarget", ..)`. Doing this once up front
//! means every downstream transform — indexing, resolution, back-end
//! rendering — only has to match one shape.
//!
//! ## Recognized input shapes
//!
//! Per plan 1.2, five author-facing shapes collapse to the same canonical
//! node:
//!
//! 1. `Div(#<ref>-..)` containing arbitrary content plus an optional
//!    trailing paragraph that becomes the caption. The bare `Div` form is
//!    the most common author-written shape.
//! 2. `Figure(#<ref>-..)` — `![caption](img){#fig-..}` Markdown. Pandoc's
//!    native `Figure` already separates content from caption; we just lift
//!    them into the custom node.
//! 3. `Div(#<ref>-..) > Figure` — user wrote a Div but its only block is a
//!    Figure. The outer id wins; the inner Figure is flattened into the
//!    custom node's slots.
//! 4. `Div(#tbl-..) > Table` — standard table crossref. The Table's own
//!    caption becomes the target's caption; the Table stays as content.
//! 5. `CodeBlock(#lst-.. lst-cap=..)` — the attribute-form listing (fenced
//!    code block whose id classifies as `lst` and which carries an
//!    `lst-cap` attribute; see `classify_codeblock`). Q1's
//!    `parsefiguredivs.lua` handles this shape in Lua, but converting it
//!    here — before crossref indexing — is what makes `@lst-..` in-text
//!    references resolve; the Lua filters run after the index is built.
//!    The cell-option form (`#| label:` / `#| lst-cap:`) is desugared
//!    earlier by `codeblock_shorthand` into shape 1 and needs no arm here.
//!
//! A fifth shape, engine-emitted figure divs, matches shape (3) or (1)
//! post-engine and is therefore handled by the same code paths. When the div
//! is (or wraps) a labelled engine cell with display output, the float covers
//! only that output: [`split_engine_cell`] leaves the echoed code in the cell,
//! ahead of the float (GH #1664).
//!
//! ## Output
//!
//! A `CustomNode("FloatRefTarget")` with:
//!
//! - `attr`: the original block's attributes, preserving the identifier.
//! - `plain_data`:
//!   ```json
//!   {
//!     "ref_type":   "<prefix>",
//!     "kind":       "<display name>",
//!     "identifier": "<full id>"
//!   }
//!   ```
//! - `slots`:
//!   - `"content"`: [`Slot::Blocks`] — the body blocks (image, table,
//!     whatever). Empty is allowed.
//!   - `"caption_long"`: [`Slot::Blocks`] — present iff the original shape
//!     had a caption. Its **first block is always a `Plain`**: a caption
//!     authored as a trailing paragraph (div form, `#| fig-cap` cells)
//!     arrives as a `Paragraph` and is canonicalized here, while
//!     Pandoc-native `Figure` / `Table` captions are `Plain` already. One
//!     shape for every float form means every consumer (the crossref
//!     renderer's prefix step, the index, the HTML writer's `<figcaption>`)
//!     behaves identically regardless of how the float was written — and
//!     the writer emits bare inlines inside `<figcaption>`, as Q1 does.
//!     Any trailing blocks are kept as authored. Consumers must still accept
//!     a leading `Paragraph` defensively: Lua filters and the JSON reader can
//!     hand the pipeline either. (bd-n3sark9b; Q1's own IR is *not*
//!     canonical — its div-form caption stays a `Para` — so this is a
//!     deliberate, documented divergence for filter authors: bd-t0qt409i.)
//!   - `"caption_short"`: [`Slot::Inlines`] — present iff the original
//!     shape carried a short caption (e.g. Figure.caption.short or a
//!     `fig-scap` attribute). Not yet populated in Phase 1; a later task
//!     will wire `fig-scap` / `tbl-scap` extraction.
//!
//! `plain_data.order` is *not* set here — the [`CrossrefIndexTransform`]
//! fills it during the crossref phase.

use pampa::pandoc::meta::parse_config_string_as_markdown;
use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::attr::{Attr, AttrSourceInfo};
use quarto_pandoc_types::block::{Block, Blocks, CodeBlock, Div, Figure, Paragraph, Plain};
use quarto_pandoc_types::custom::{CustomNode, Slot};
use quarto_pandoc_types::inline::{Image, Inline, Inlines, Link, Str};
use quarto_pandoc_types::pandoc::Pandoc;
use serde_json::json;

use crate::Result;
use crate::crossref::{FLOAT_REF_TARGET, RefTypeRegistry};
use crate::render::RenderContext;
use crate::transform::{AstTransform, TransformPhase};

/// Transform that sugars float crossref targets into
/// `CustomNode("FloatRefTarget")`.
pub struct FloatRefTargetSugarTransform;

impl FloatRefTargetSugarTransform {
    pub fn new() -> Self {
        Self
    }
}

impl Default for FloatRefTargetSugarTransform {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait(?Send)]
impl AstTransform for FloatRefTargetSugarTransform {
    fn name(&self) -> &str {
        "float-ref-target-sugar"
    }

    fn phase(&self) -> TransformPhase {
        TransformPhase::Normalization
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        // If no registry is set up (e.g. unit tests or a WASM path that
        // bypassed the pre-engine stage), we have nothing to match against.
        // A missing registry is not an error — just a no-op.
        let Some(registry) = ctx.ref_type_registry.as_ref() else {
            return Ok(());
        };
        let tex = crate::tex_dispatch::is_tex_family(ctx.format.identifier);
        transform_blocks(&mut ast.blocks, registry, tex, &mut ctx.diagnostics);
        Ok(())
    }
}

/// Walk a block list, sugaring float-ref targets in place.
fn transform_blocks(
    blocks: &mut Vec<Block>,
    reg: &RefTypeRegistry,
    tex: bool,
    diagnostics: &mut Vec<DiagnosticMessage>,
) {
    for block in blocks.iter_mut() {
        transform_block(block, reg, tex, diagnostics);
    }
}

/// Walk one block: first recurse into children, then check this node itself
/// for crossref-target shape. Bottom-up order matters for nested crossref
/// targets (a figure inside a larger document region).
fn transform_block(
    block: &mut Block,
    reg: &RefTypeRegistry,
    tex: bool,
    diagnostics: &mut Vec<DiagnosticMessage>,
) {
    // Desugar the bare-table caption form into the canonical float Div first,
    // so the uniform `Block::Div` classifier below handles it exactly like the
    // `::: {#tbl-…}` authoring form (bd-4ly7ne01).
    maybe_wrap_bare_table_into_div(block, reg);

    // A labelled engine cell keeps its code; only its display output becomes
    // the float. Splitting before the recursion leaves an ordinary float Div
    // inside the cell for the classifier below to find.
    if let Block::Div(div) = block {
        split_engine_cell(div, reg);
    }

    // Q1 `kable_raw_latex_fixups`: a `tbl-` cell holding a raw kable
    // longtable hands its label and caption to a Table float built from the
    // raw text. It runs before the recursion so the generic raw-table arm
    // never sees (and warns about) kable's `tab:` label.
    if tex
        && let Block::Div(div) = block
        && let Some(def) = classify_div(&div.attr, reg).filter(|def| def.ref_type == "tbl")
    {
        let id = div.attr.0.clone();
        let mut matches = 0usize;
        kable_raw_latex_fixups(&mut div.content, def, &mut matches);
        if matches == 1 {
            // The lifted float is the target; the div must not repeat its
            // identifier (LaTeX rejects duplicate labels).
            div.attr.0.clear();
            // The engine's cell div repeats the id (pre-engine sugaring
            // wraps it in the `tbl-` div); it must not become a second
            // float around the lifted one.
            strip_div_ids(&mut div.content, &id);
        } else if matches > 1 {
            // Several tables become subfloats and may need unique ids.
            rename_kable_duplicates(&mut div.content, &id);
        }
    }

    // Recurse into children first.
    match block {
        Block::BlockQuote(bq) => transform_blocks(&mut bq.content, reg, tex, diagnostics),
        Block::OrderedList(ol) => {
            for item in &mut ol.content {
                transform_blocks(item, reg, tex, diagnostics);
            }
        }
        Block::BulletList(bl) => {
            for item in &mut bl.content {
                transform_blocks(item, reg, tex, diagnostics);
            }
        }
        Block::DefinitionList(dl) => {
            for (_term, defs) in &mut dl.content {
                for def in defs {
                    transform_blocks(def, reg, tex, diagnostics);
                }
            }
        }
        Block::Figure(fig) => transform_blocks(&mut fig.content, reg, tex, diagnostics),
        Block::Div(div) => transform_blocks(&mut div.content, reg, tex, diagnostics),
        Block::Custom(custom) => {
            // Crossref targets can nest inside other custom nodes
            // (e.g. a figure inside a callout). Recurse through slots.
            for (_name, slot) in &mut custom.slots {
                match slot {
                    Slot::Block(b) => transform_block(b, reg, tex, diagnostics),
                    Slot::Blocks(bs) => transform_blocks(bs, reg, tex, diagnostics),
                    _ => {}
                }
            }
        }
        _ => {}
    }

    // Now check this block itself. Replace in place iff we recognize a
    // crossref target shape.
    let converted = match block {
        Block::Div(div) => classify_div(&div.attr, reg).map(|def| {
            convert_div(
                std::mem::replace(
                    div,
                    Div {
                        attr: empty_attr(),
                        content: Vec::new(),
                        source_info: div.source_info.clone(),
                        attr_source: AttrSourceInfo::empty(),
                    },
                ),
                def,
                diagnostics,
            )
        }),
        Block::Figure(fig) => classify_fig(&fig.attr, reg).map(|def| {
            convert_figure(
                std::mem::replace(
                    fig,
                    Figure {
                        attr: empty_attr(),
                        caption: quarto_pandoc_types::caption::Caption {
                            short: None,
                            long: None,
                            source_info: fig.caption.source_info.clone(),
                        },
                        content: Vec::new(),
                        source_info: fig.source_info.clone(),
                        attr_source: AttrSourceInfo::empty(),
                    },
                ),
                def,
            )
        }),
        Block::CodeBlock(cb) => classify_codeblock(cb, reg).map(|(def, caption_value)| {
            convert_codeblock(
                std::mem::replace(
                    cb,
                    CodeBlock {
                        attr: empty_attr(),
                        text: String::new(),
                        source_info: cb.source_info.clone(),
                        attr_source: AttrSourceInfo::empty(),
                    },
                ),
                def,
                caption_value,
                diagnostics,
            )
        }),
        Block::Paragraph(p) => classify_linked_image(p, reg).map(|def| {
            convert_linked_image(std::mem::take(&mut p.content), p.source_info.clone(), def)
        }),
        Block::RawBlock(raw) if tex => convert_raw_latex_table(raw, reg, diagnostics),
        _ => None,
    };

    if let Some(custom) = converted {
        *block = Block::Custom(Box::new(custom));
    }
}

/// Classify a Div's attributes: if its id is a crossref target, return the
/// matching [`RefTypeDef`].
///
/// A div carrying the `section` class is never a float target: that's the
/// wrapper `SectionizeTransform` puts around every section, and the `sec`
/// prefix match on it was accidental — it produced bottom-up,
/// caption-stealing `@sec-` registration (book-projects P0, Amendment A).
/// Section headers are registered by `CrossrefIndexTransform` directly.
/// Bare `::: {#sec-x}` divs *without* the class keep the float path.
fn classify_div<'r>(
    attr: &Attr,
    reg: &'r RefTypeRegistry,
) -> Option<&'r crate::crossref::RefTypeDef> {
    if attr.1.iter().any(|c| c == "section") {
        return None;
    }
    let id = attr.0.as_str();
    // Callout prefixes are `Block` categories, not floats: Q1's
    // `parsefiguredivs.lua` skips them (`kind ~= "float"`). A real callout
    // Div was already converted by `CalloutTransform`; one that remains
    // (e.g. a plain `#nte-p` Div or `.callout-mytype`) stays a plain Div.
    reg.classify_cite_id(id)
        .filter(|def| !CALLOUT_REF_TYPES.contains(&def.ref_type.as_str()))
}

/// Ref-type prefixes of callouts, which are not float categories.
const CALLOUT_REF_TYPES: &[&str] = &["nte", "wrn", "tip", "imp", "cau"];

/// Classify a Figure's attributes: if its id is a crossref target, return
/// the matching [`RefTypeDef`].
fn classify_fig<'r>(
    attr: &Attr,
    reg: &'r RefTypeRegistry,
) -> Option<&'r crate::crossref::RefTypeDef> {
    let id = attr.0.as_str();
    reg.classify_cite_id(id)
}

/// Classify a CodeBlock for the *attribute-form* listing sugar — Q1's
/// `parsefiguredivs.lua` `CodeBlock` handler. The id must classify as the
/// `lst` ref-type and an `lst-cap` attribute must be present; only then is
/// the code block a float. Returns the ref-type def and the caption value.
///
/// (The cell-option form — `#| label:` / `#| lst-cap:` — is desugared
/// earlier by `codeblock_shorthand` into a wrapper Div and arrives here as
/// shape 1; this arm is the only handler for the `{#lst-… lst-cap=…}`
/// attribute form. Before it existed, attribute-form listings were converted
/// only by the vendored Lua filters, which run *after* crossref indexing, so
/// `@lst-…` in-text references never resolved.)
fn classify_codeblock<'r>(
    cb: &CodeBlock,
    reg: &'r RefTypeRegistry,
) -> Option<(&'r crate::crossref::RefTypeDef, String)> {
    let def = reg.classify_cite_id(&cb.attr.0)?;
    if def.ref_type != "lst" {
        return None;
    }
    let caption = cb.attr.2.get("lst-cap")?.clone();
    Some((def, caption))
}

/// Convert an attribute-form listing CodeBlock into a FloatRefTarget,
/// mirroring Q1's `parsefiguredivs.lua` `CodeBlock` handler: the id moves
/// onto the float node (classes and any remaining attributes ride along),
/// the inner code block keeps its classes/attributes but loses the id so
/// nothing matches it again downstream, `lst-cap` is consumed off both, and
/// the caption value is parsed as markdown (`string_to_quarto_ast_blocks`).
fn convert_codeblock(
    cb: CodeBlock,
    def: &crate::crossref::RefTypeDef,
    caption_value: String,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> CustomNode {
    let source_info = cb.source_info.clone();

    let mut attr = cb.attr.clone();
    let identifier = attr.0.clone();
    attr.2.remove("lst-cap");

    let mut inner = cb;
    inner.attr.0 = String::new();
    inner.attr.2.remove("lst-cap");

    let inlines = caption_inlines_from_markdown(&caption_value, &source_info, diagnostics);

    let mut node = CustomNode::new(FLOAT_REF_TARGET, attr, source_info);
    node.plain_data = json!({
        "ref_type":   def.ref_type,
        "kind":       def.kind,
        "identifier": identifier,
    });
    node.slots.insert(
        "content".into(),
        Slot::Blocks(vec![Block::CodeBlock(Box::new(inner))]),
    );
    node.slots.insert(
        "caption_long".into(),
        Slot::Blocks(vec![Block::Plain(Plain {
            content: inlines,
            source_info: node.source_info.clone(),
        })]),
    );
    node
}

/// Fallback caption inlines: the caption text, verbatim.
fn literal_caption_inlines(text: &str, source_info: &quarto_source_map::SourceInfo) -> Inlines {
    vec![Inline::Str(Str {
        text: text.to_string(),
        source_info: source_info.clone(),
    })]
}

fn empty_attr() -> Attr {
    use hashlink::LinkedHashMap;
    (String::new(), Vec::new(), LinkedHashMap::new()).into()
}

/// Desugar the `: caption {#tbl-…}` pipe-table syntax into the canonical float
/// Div shape `Div(#tbl-…) > Table`.
///
/// That syntax parses to a *bare* `Block::Table` carrying the crossref id on
/// its own `attr` (the table also owns its caption). There is no wrapping Div,
/// so the uniform `classify_div`/`convert_div` path never sees it. We wrap it:
/// the id (and any classes/kvs) move onto a new `Div`, leaving the `Table`
/// anonymous — exactly the shape the `::: {#tbl-…}` authoring form produces, and
/// what `convert_div`'s `[Block::Table(_)]` arm already handles (it keeps the
/// table as content and lifts its caption). Moving the id off the table avoids
/// emitting a duplicate `id` in the output.
///
/// No-op unless `block` is a `Table` whose non-empty id classifies as a
/// crossref ref-type (so plain captioned tables without a `#…` id are
/// untouched). bd-4ly7ne01.
fn maybe_wrap_bare_table_into_div(block: &mut Block, reg: &RefTypeRegistry) {
    // Extract the Div attr while the `table` borrow is live; the match arm
    // returns (ending the borrow) before we move the whole table.
    let (div_attr, div_attr_source, source_info) = match block {
        Block::Table(table)
            if !table.attr.0.is_empty() && reg.classify_cite_id(&table.attr.0).is_some() =>
        {
            (
                std::mem::replace(&mut table.attr, empty_attr()),
                std::mem::replace(&mut table.attr_source, AttrSourceInfo::empty()),
                table.source_info.clone(),
            )
        }
        _ => return,
    };
    // Replace the block with a Div (consuming the now-anonymous Table), then
    // move the Table into the Div's content.
    let table_block = std::mem::replace(
        block,
        Block::Div(Box::new(Div {
            attr: div_attr,
            content: Vec::new(),
            source_info,
            attr_source: div_attr_source,
        })),
    );
    if let Block::Div(div) = block {
        div.content.push(table_block);
    }
}

/// Attributes that make a panel out of a cell. Such a cell stays whole: the
/// layout transform takes it apart itself.
const LAYOUT_ATTRS: &[&str] = &["layout", "layout-ncol", "layout-nrow"];

/// Rewrite a labelled engine cell so that the float holds only its display
/// output and caption, and everything else (the echoed code, stdout, ...)
/// stays in the cell ahead of it. Mirrors Q1's `parsefiguredivs.lua`
/// `parse_float_div`. Inside the float, code is centered and cannot break
/// across pages in Typst (GH #1664).
///
/// The label reaches this transform in one of two places:
///
/// - on a Div around the cell, `Div(#fig-x) > [Div.cell, caption]`, which is
///   what `codeblock_shorthand` makes of `#| label: fig-x`. Such a Div has no
///   `attr_source`, unlike one the author wrote around a cell by hand
///   (`::: {#fig-x}`), whose whole content is the figure, as in Q1;
/// - on the cell itself, `Div(#fig-x .cell)`.
///
/// Both become `Div.cell > [code, .., Div(#fig-x) > [display.., caption]]`.
///
/// Listings are left alone (the code is the float), and so are cells with a
/// layout or without a `.cell-output-display`.
fn split_engine_cell(div: &mut Div, reg: &RefTypeRegistry) {
    let Some(def) = classify_div(&div.attr, reg).filter(|def| def.ref_type != "lst") else {
        return;
    };
    let has_class = |d: &Div, class: &str| d.attr.1.iter().any(|c| c == class);
    let is_display = |b: &Block| matches!(b, Block::Div(d) if has_class(d, "cell-output-display"));
    let can_split = |cell: &Div| {
        has_class(cell, "cell")
            && !LAYOUT_ATTRS
                .iter()
                .any(|key| cell.attr.2.contains_key(*key))
            && cell.content.iter().any(is_display)
    };

    // `float` starts out as the Div that carries the label, minus the cell.
    let (mut cell, mut float) = if can_split(div) {
        let mut cell = div.clone();
        let mut float = Div {
            content: Vec::new(),
            ..div.clone()
        };
        float.attr.1.retain(|c| c != "cell");
        if matches!(cell.content.last(), Some(Block::Paragraph(_))) {
            float.content.extend(cell.content.pop());
        }
        // The float's own options must not be emitted on the cell as well.
        let prefix = format!("{}-", def.ref_type);
        cell.attr.2.retain(|key, _| !key.starts_with(&prefix));
        cell.attr.0.clear();
        cell.attr_source = AttrSourceInfo::empty();
        (cell, float)
    } else if div.attr_source.id.is_none()
        && !LAYOUT_ATTRS.iter().any(|key| div.attr.2.contains_key(*key))
        && let [Block::Div(inner)] | [Block::Div(inner), Block::Paragraph(_)] =
            div.content.as_slice()
        && can_split(inner)
    {
        let mut float = div.clone();
        let Block::Div(mut cell) = float.content.remove(0) else {
            unreachable!("matched a Div above");
        };
        // Some engines repeat the label on the cell.
        if cell.attr.0 == float.attr.0 {
            cell.attr.0.clear();
        }
        (*cell, float)
    } else {
        return;
    };

    // `column: margin` and the like place the float, not the code.
    for class in cell.attr.1.iter().filter(|c| c.starts_with("column-")) {
        if !float.attr.1.contains(class) {
            float.attr.1.push(class.clone());
        }
    }
    cell.attr.1.retain(|c| !c.starts_with("column-"));

    let (displays, rest): (Blocks, Blocks) = cell.content.into_iter().partition(is_display);
    float.content.splice(0..0, displays);
    cell.content = coalesce_code_blocks(rest);
    cell.content.push(Block::Div(Box::new(float)));
    *div = cell;
}

/// Join neighbouring code blocks that have the same attributes: the output
/// that separated them has moved into the float. Q1's `coalesce_code_blocks`.
///
/// The joined block keeps the first one's `source_info`: it is the key under
/// which `CodeBlockGenerateTransform` stored the block's decorations (copy
/// button, folding), which a combined span would not match.
fn coalesce_code_blocks(blocks: Blocks) -> Blocks {
    let mut out: Blocks = Vec::with_capacity(blocks.len());
    for block in blocks {
        if let Block::CodeBlock(next) = &block
            && let Some(Block::CodeBlock(prev)) = out.last_mut()
            && prev.attr == next.attr
        {
            prev.text.push('\n');
            prev.text.push_str(&next.text);
        } else {
            out.push(block);
        }
    }
    out
}

/// Canonicalize a float caption to the slot contract documented in the
/// module doc: a leading `Paragraph` becomes a `Plain` with the same inlines
/// and source info; any other leading block, and every trailing block, is
/// left untouched.
fn canonicalize_caption(mut caption: Blocks) -> Blocks {
    if matches!(caption.first(), Some(Block::Paragraph(_))) {
        let Block::Paragraph(para) = caption.remove(0) else {
            unreachable!("matched Paragraph above");
        };
        caption.insert(
            0,
            Block::Plain(Plain {
                content: para.content,
                source_info: para.source_info,
            }),
        );
    }
    caption
}

/// Recursively clear any block or inline attribute id equal to
/// `identifier`, wherever it occurs inside `blocks`.
///
/// `label_reinject` (bd-2lxj10z0) hands an engine (knitr) the crossref
/// label it would otherwise never see, so the engine can derive the
/// right output filename (`fig-cars-1.svg`, not `unnamed-chunk-1-1.svg`).
/// But an engine that receives a label may also emit its *own*
/// already-labeled output for that chunk — e.g. knitr's rendered
/// markdown for a `#| fig-cap` chunk attaches the label directly to the
/// image it emits (`![](fig-cars-1.svg){#fig-cars}`), nested inside the
/// engine's own output-wrapper divs. `quarto_ast_reconcile::reconcile`
/// then slots that whole subtree into this Div/Figure's content in place
/// of the plain pre-engine `CodeBlock`, so the identifier this
/// `FloatRefTarget` is about to claim can already be sitting on a block
/// or inline several levels down in `content` — confirmed by rendering
/// `crates/quarto/tests/smoke-all/typst/orange-book/chapter1.qmd`'s
/// `fig-cars` chunk and inspecting the reconciled AST: the leaked id
/// landed on an `Image` nested two `Div`s deep. Left in place, the Typst
/// writer emits `<fig-cars>` a second time there and Typst rejects the
/// document for a duplicate label. Since crossref identifiers are unique
/// document-wide, any match found here — anywhere in `content` — can only
/// be this leaked echo, never an unrelated element that legitimately
/// shares the id.
fn clear_matching_id(blocks: &mut Blocks, identifier: &str) {
    clear_blocks(blocks, identifier);
}

/// Clear `identifier` from a list of blocks, splicing away any nested
/// `Custom(FloatRefTarget)` echo entirely rather than just blanking its id.
///
/// A leaked echo that is itself wrapped in a Div/Figure carrying the same
/// crossref id (the table/figure case, as opposed to the bare-`Image` case)
/// gets independently classified and promoted to `Custom(FloatRefTarget)` by
/// this transform's bottom-up walk *before* the ancestor claiming the same
/// id is processed. By the time [`clear_matching_id`] runs on the ancestor's
/// content, blanking the echo's `attr.0` is not enough: Lua's
/// `crossref_mark_subfloats()` (`crossref/preprocess.lua`) matches nested
/// floats by *custom-node type*, not by identifier, so a stray
/// `Custom(FloatRefTarget)` — id or no id — still gets counted as a subfloat
/// and routes the parent through Typst's subfloat/`#note(quarto_super(...))`
/// path instead of the plain single-float `#notefigure(...)` path. Splicing
/// the echo's own `content` slot in its place removes the duplicate float
/// entirely, matching what a single, correctly-labeled float should look
/// like.
fn clear_blocks(blocks: &mut Blocks, identifier: &str) {
    let mut i = 0;
    while i < blocks.len() {
        let is_leaked_float_echo = matches!(
            &blocks[i],
            Block::Custom(c) if c.attr.0 == identifier && c.type_name == FLOAT_REF_TARGET
        );
        if is_leaked_float_echo {
            let Block::Custom(custom) = blocks.remove(i) else {
                unreachable!()
            };
            let mut replacement = custom
                .slots
                .into_iter()
                .find_map(|(name, slot)| match (name.as_str(), slot) {
                    ("content", Slot::Blocks(bs)) => Some(bs),
                    _ => None,
                })
                .unwrap_or_default();
            clear_blocks(&mut replacement, identifier);
            let n = replacement.len();
            blocks.splice(i..i, replacement);
            i += n;
            continue;
        }
        clear_block(&mut blocks[i], identifier);
        i += 1;
    }
}

/// Clear `identifier` from a single block (and recurse into its children).
/// Used both by [`clear_blocks`] for non-echo elements and for slot shapes
/// (`Slot::Block`) that hold exactly one block and so can't be spliced.
fn clear_block(block: &mut Block, identifier: &str) {
    fn clear_inlines(inlines: &mut [Inline], identifier: &str) {
        for inline in inlines {
            match inline {
                Inline::Span(s) => {
                    if s.attr.0 == identifier {
                        s.attr.0 = String::new();
                    }
                    clear_inlines(&mut s.content, identifier);
                }
                Inline::Link(l) => {
                    if l.attr.0 == identifier {
                        l.attr.0 = String::new();
                    }
                    clear_inlines(&mut l.content, identifier);
                }
                Inline::Image(i) => {
                    if i.attr.0 == identifier {
                        i.attr.0 = String::new();
                    }
                    clear_inlines(&mut i.content, identifier);
                }
                Inline::Emph(e) => clear_inlines(&mut e.content, identifier),
                Inline::Underline(u) => clear_inlines(&mut u.content, identifier),
                Inline::Strong(s) => clear_inlines(&mut s.content, identifier),
                Inline::Strikeout(s) => clear_inlines(&mut s.content, identifier),
                Inline::Superscript(s) => clear_inlines(&mut s.content, identifier),
                Inline::Subscript(s) => clear_inlines(&mut s.content, identifier),
                Inline::SmallCaps(s) => clear_inlines(&mut s.content, identifier),
                Inline::Quoted(q) => clear_inlines(&mut q.content, identifier),
                Inline::Note(n) => clear_blocks(&mut n.content, identifier),
                _ => {}
            }
        }
    }
    match block {
        Block::Div(d) => {
            if d.attr.0 == identifier {
                d.attr.0 = String::new();
            }
            clear_blocks(&mut d.content, identifier);
        }
        Block::Figure(f) => {
            if f.attr.0 == identifier {
                f.attr.0 = String::new();
            }
            clear_blocks(&mut f.content, identifier);
            if let Some(long) = &mut f.caption.long {
                clear_blocks(long, identifier);
            }
        }
        Block::CodeBlock(cb) if cb.attr.0 == identifier => {
            cb.attr.0 = String::new();
        }
        Block::BlockQuote(bq) => clear_blocks(&mut bq.content, identifier),
        Block::OrderedList(ol) => {
            for item in &mut ol.content {
                clear_blocks(item, identifier);
            }
        }
        Block::BulletList(bl) => {
            for item in &mut bl.content {
                clear_blocks(item, identifier);
            }
        }
        Block::DefinitionList(dl) => {
            for (term, defs) in &mut dl.content {
                clear_inlines(term, identifier);
                for def in defs {
                    clear_blocks(def, identifier);
                }
            }
        }
        Block::Paragraph(p) => clear_inlines(&mut p.content, identifier),
        Block::Plain(p) => clear_inlines(&mut p.content, identifier),
        Block::Header(h) => {
            if h.attr.0 == identifier {
                h.attr.0 = String::new();
            }
            clear_inlines(&mut h.content, identifier);
        }
        Block::LineBlock(lb) => {
            for line in &mut lb.content {
                clear_inlines(line, identifier);
            }
        }
        Block::Table(t) if t.attr.0 == identifier => {
            t.attr.0 = String::new();
        }
        Block::Custom(c) => {
            if c.attr.0 == identifier {
                c.attr.0 = String::new();
            }
            for (_name, slot) in c.slots.iter_mut() {
                match slot {
                    Slot::Block(b) => clear_block(b, identifier),
                    Slot::Blocks(bs) => clear_blocks(bs, identifier),
                    Slot::Inline(i) => clear_inlines(std::slice::from_mut(&mut **i), identifier),
                    Slot::Inlines(is) => clear_inlines(is, identifier),
                }
            }
        }
        _ => {}
    }
}

/// Build the canonical `FloatRefTarget` node from already-split parts.
///
/// The single construction tail shared by [`convert_div`],
/// [`convert_figure`], [`convert_linked_image`] and the raw-table arm, so
/// the shapes cannot drift apart (plan 1.1). The identifier is `attr.0`;
/// it is scrubbed from `content` ([`clear_matching_id`]) and the caption
/// is canonicalized ([`canonicalize_caption`]) here. Empty captions leave
/// no slot.
fn build_float_node(
    def: &crate::crossref::RefTypeDef,
    attr: Attr,
    source_info: quarto_source_map::SourceInfo,
    mut content: Blocks,
    caption_long: Blocks,
    caption_short: Option<Inlines>,
) -> CustomNode {
    let mut attr = attr;
    let identifier = attr.0.clone();
    hoist_subfloat_options(&mut attr, &mut content);
    clear_matching_id(&mut content, &identifier);

    let mut node = CustomNode::new(FLOAT_REF_TARGET, attr, source_info);
    node.plain_data = json!({
        "ref_type":   def.ref_type,
        "kind":       def.kind,
        "identifier": identifier,
    });
    node.slots.insert("content".into(), Slot::Blocks(content));
    if !caption_long.is_empty() {
        node.slots.insert(
            "caption_long".into(),
            Slot::Blocks(canonicalize_caption(caption_long)),
        );
    }
    if let Some(short) = caption_short
        && !short.is_empty()
    {
        node.slots
            .insert("caption_short".into(), Slot::Inlines(short));
    }
    node
}

/// Float options that a subfloat hands to its parent.
const SUBFLOAT_HOISTED_OPTIONS: &[&str] = &["fig-pos", "fig-env"];

/// Move `fig-pos` and `fig-env` from every subfloat below this float to the
/// float itself, overwriting its own value and removing the attribute from
/// the subfloat. Mirrors Q1's `parsefiguredivs.lua:152-179` (`construct`),
/// which pulls from every nested `FloatRefTarget` (`_quarto.ast.walk`), not
/// only direct children. Nested floats are already `FloatRefTarget` nodes:
/// `transform_block` recurses into content before it classifies the
/// enclosing node.
///
/// Q1 also turns an engine chunk's own identified image
/// (`![](x.png){#fig-plot fig-pos="t"}` inside the `#fig-plot` div) into a
/// nested float, whose options are then pulled the same way. q2 builds no
/// float for that image (its id repeats the parent's and is scrubbed by
/// [`clear_matching_id`]), so the options are read off the image directly.
/// This must run before the scrub, which removes the id that identifies it.
fn hoist_subfloat_options(attr: &mut Attr, content: &mut Blocks) {
    let identifier = attr.0.clone();
    for block in content.iter_mut() {
        hoist_from_block(attr, block, &identifier);
    }
}

fn pull_options(from: &mut Attr, into: &mut Attr) {
    for key in SUBFLOAT_HOISTED_OPTIONS {
        if let Some(value) = from.2.remove(*key) {
            into.2.insert((*key).to_string(), value);
        }
    }
}

fn hoist_from_block(attr: &mut Attr, block: &mut Block, identifier: &str) {
    match block {
        Block::Custom(child) => {
            if child.type_name == FLOAT_REF_TARGET {
                pull_options(&mut child.attr, attr);
            }
            for (_name, slot) in &mut child.slots {
                match slot {
                    Slot::Block(b) => hoist_from_block(attr, b, identifier),
                    Slot::Blocks(bs) => {
                        for b in bs {
                            hoist_from_block(attr, b, identifier);
                        }
                    }
                    _ => {}
                }
            }
        }
        Block::Div(d) => {
            for b in &mut d.content {
                hoist_from_block(attr, b, identifier);
            }
        }
        Block::BlockQuote(bq) => {
            for b in &mut bq.content {
                hoist_from_block(attr, b, identifier);
            }
        }
        Block::Figure(fig) => {
            for b in &mut fig.content {
                hoist_from_block(attr, b, identifier);
            }
        }
        Block::Paragraph(Paragraph { content, .. }) | Block::Plain(Plain { content, .. }) => {
            if let [Inline::Image(image)] = content.as_mut_slice()
                && !identifier.is_empty()
                && image.attr.0 == identifier
            {
                pull_options(&mut image.attr, attr);
            }
        }
        _ => {}
    }
}

/// Read the `<ref>-cap` attribute (`tbl-cap`, `fig-cap`, `lst-cap`) off a
/// float div's `Attr`, removing it so it is not emitted as `data-<ref>-cap`.
/// The text is markdown, as in Q1 (`string_to_quarto_ast_inlines`).
/// Returns the caption as a single `Plain`, or `None` when absent or empty.
fn take_cap_attribute(
    attr: &mut Attr,
    ref_type: &str,
    source_info: &quarto_source_map::SourceInfo,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Option<Blocks> {
    let text = attr.2.remove(&format!("{ref_type}-cap"))?;
    if text.trim().is_empty() {
        return None;
    }
    Some(vec![Block::Plain(Plain {
        content: caption_inlines_from_markdown(&text, source_info, diagnostics),
        source_info: source_info.clone(),
    })])
}

/// Parse caption text as markdown into inlines (literal text on failure).
fn caption_inlines_from_markdown(
    text: &str,
    source_info: &quarto_source_map::SourceInfo,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Inlines {
    match parse_config_string_as_markdown(text, source_info, diagnostics) {
        quarto_pandoc_types::ConfigValueKind::PandocInlines(inlines) => inlines,
        quarto_pandoc_types::ConfigValueKind::PandocBlocks(blocks) => blocks
            .into_iter()
            .find_map(|b| match b {
                Block::Paragraph(p) => Some(p.content),
                Block::Plain(p) => Some(p.content),
                _ => None,
            })
            .unwrap_or_else(|| literal_caption_inlines(text, source_info)),
        _ => literal_caption_inlines(text, source_info),
    }
}

/// The `Link` and `Image` of a paragraph that holds nothing but a link
/// around a single image: `Para[Link[Image]]` (Q1 `discoverLinkedFigure`).
fn linked_image_parts(p: &Paragraph) -> Option<(&Link, &Image)> {
    let [Inline::Link(link)] = p.content.as_slice() else {
        return None;
    };
    let [Inline::Image(image)] = link.content.as_slice() else {
        return None;
    };
    Some((link, image))
}

/// Classify `Para[Link[Image]]`: a float iff the image has an id that is a
/// registered crossref target. Not gated by format and independent of the
/// caption, as in Q1 (`parsefiguredivs.lua:643-673`).
fn classify_linked_image<'r>(
    p: &Paragraph,
    reg: &'r RefTypeRegistry,
) -> Option<&'r crate::crossref::RefTypeDef> {
    let (_, image) = linked_image_parts(p)?;
    if image.attr.0.is_empty() {
        return None;
    }
    reg.classify_cite_id(&image.attr.0)
}

/// Convert a classified `Para[Link[Image]]` into a float. The link stays
/// around the image (as `Plain` content); the image's alt text becomes the
/// caption and stays as alt text; the image's and link's classes and
/// attributes merge onto the float, the link's last (Q1 `merge_attrs`),
/// except the image geometry keys, which stay on the image as for the
/// `Figure` arm.
fn convert_linked_image(
    content: Inlines,
    source_info: quarto_source_map::SourceInfo,
    def: &crate::crossref::RefTypeDef,
) -> CustomNode {
    let [Inline::Link(link)] = content.as_slice() else {
        unreachable!("classify_linked_image matched Para[Link[Image]]");
    };
    let [Inline::Image(image)] = link.content.as_slice() else {
        unreachable!("classify_linked_image matched Para[Link[Image]]");
    };
    let mut attr = empty_attr();
    attr.0 = image.attr.0.clone();
    for from in [&image.attr, &link.attr] {
        for class in &from.1 {
            if !attr.1.contains(class) {
                attr.1.push(class.clone());
            }
        }
        for (key, value) in from.2.iter() {
            if !IMAGE_ATTRS_NOT_MERGED_TO_FLOAT.contains(&key.as_str()) {
                attr.2.insert(key.clone(), value.clone());
            }
        }
    }
    let caption_long = if image.content.is_empty() {
        Vec::new()
    } else {
        vec![Block::Plain(Plain {
            content: image.content.clone(),
            source_info: source_info.clone(),
        })]
    };
    let body = vec![Block::Plain(Plain {
        content,
        source_info: source_info.clone(),
    })];
    build_float_node(def, attr, source_info, body, caption_long, None)
}

/// Find the first `\command{arg}` (Quarto 1's `(\\command{([^}]+)})`)
/// in `text`: returns the byte range of the whole command and its
/// argument. The argument is matched with balanced braces (Q1's pattern
/// stops at the first `}`, which truncates a caption holding `\textbf{x}`).
fn find_latex_command<'t>(
    text: &'t str,
    command: &str,
) -> Option<(std::ops::Range<usize>, &'t str)> {
    let open = format!("\\{command}{{");
    let start = text.find(&open)?;
    let arg_start = start + open.len();
    let mut depth = 1usize;
    for (i, c) in text[arg_start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let arg_end = arg_start + i;
                    return (arg_end > arg_start)
                        .then(|| (start..arg_end + 1, &text[arg_start..arg_end]));
                }
            }
            _ => {}
        }
    }
    None
}

/// Find Quarto 1's `({#([^}]+)})` attribute identifier in `text`.
fn find_attr_identifier(text: &str) -> Option<(std::ops::Range<usize>, &str)> {
    let start = text.find("{#")?;
    let end = start + text[start..].find('}')?;
    (end > start + 2).then(|| (start..end + 1, &text[start + 2..end]))
}

/// `true` if `text` holds a `\begin{env}` ... `\end{env}` pair, in order.
fn has_latex_env(text: &str, env: &str) -> bool {
    match text.find(&format!("\\begin{{{env}}}")) {
        Some(b) => text[b..].contains(&format!("\\end{{{env}}}")),
        None => false,
    }
}

/// Strip a `\begin{table}[pos]` ... `\end{table}` wrapper, returning the
/// body (Q1 `latexTableEnvPatterns`: the pattern with a position first, so
/// `[htbp]` disappears with the environment).
fn strip_latex_table_env(text: &str) -> Option<&str> {
    let begin = text.find("\\begin{table}")?;
    let after_begin = begin + "\\begin{table}".len();
    let body_start = match text[after_begin..].strip_prefix('[') {
        Some(rest) => match rest.find(']') {
            Some(close) => after_begin + 1 + close + 1,
            None => after_begin,
        },
        None => after_begin,
    };
    let end = body_start + text[body_start..].rfind("\\end{table}")?;
    Some(&text[body_start..end])
}

/// Q1's `kable_raw_latex_fixups` (`parsefiguredivs.lua:81-127`): walk
/// `blocks` and turn each raw LaTeX `longtable` that holds a `\label` or a
/// `\caption` into a Table float. Both commands are lifted out of the raw
/// text; kable's `tab:` label prefix is dropped. Counts the floats built.
fn kable_raw_latex_fixups(
    blocks: &mut Blocks,
    def: &crate::crossref::RefTypeDef,
    matches: &mut usize,
) {
    for block in blocks.iter_mut() {
        match block {
            Block::RawBlock(raw)
                if matches!(raw.format.as_str(), "latex" | "tex")
                    && has_latex_env(&raw.text, "longtable") =>
            {
                let mut text = raw.text.clone();
                let label = find_latex_command(&text, "label").map(|(r, id)| (r, id.to_string()));
                if let Some((range, _)) = &label {
                    text.replace_range(range.clone(), "");
                }
                let caption = find_latex_command(&text, "caption").map(|(r, c)| (r, c.to_string()));
                if let Some((range, _)) = &caption {
                    text.replace_range(range.clone(), "");
                }
                if label.is_none() && caption.is_none() {
                    continue;
                }
                let identifier = label
                    .map(|(_, id)| id.strip_prefix("tab:").unwrap_or(&id).to_string())
                    .unwrap_or_default();
                let source_info = raw.source_info.clone();
                let mut attr = empty_attr();
                attr.0 = identifier;
                let caption_blocks = caption
                    .map(|(_, c)| {
                        vec![Block::RawBlock(Box::new(
                            quarto_pandoc_types::block::RawBlock {
                                format: "latex".to_string(),
                                text: c,
                                source_info: source_info.clone(),
                            },
                        ))]
                    })
                    .unwrap_or_default();
                let content = vec![Block::RawBlock(Box::new(
                    quarto_pandoc_types::block::RawBlock {
                        format: raw.format.clone(),
                        text,
                        source_info: source_info.clone(),
                    },
                ))];
                let node = build_float_node(def, attr, source_info, content, caption_blocks, None);
                *matches += 1;
                *block = Block::Custom(Box::new(node));
            }
            Block::Div(d) => kable_raw_latex_fixups(&mut d.content, def, matches),
            Block::BlockQuote(bq) => kable_raw_latex_fixups(&mut bq.content, def, matches),
            _ => {}
        }
    }
}

/// Clear `identifier` from every nested `Div` (not from float nodes).
fn strip_div_ids(blocks: &mut Blocks, identifier: &str) {
    for block in blocks.iter_mut() {
        match block {
            Block::Div(d) => {
                if d.attr.0 == identifier {
                    d.attr.0.clear();
                }
                strip_div_ids(&mut d.content, identifier);
            }
            Block::BlockQuote(bq) => strip_div_ids(&mut bq.content, identifier),
            _ => {}
        }
    }
}

/// Q1's counter pass after several kable fixups: a lifted float whose id
/// equals the cell's gets `-<n>` appended.
fn rename_kable_duplicates(blocks: &mut Blocks, identifier: &str) {
    fn walk(blocks: &mut Blocks, identifier: &str, counter: &mut usize) {
        for block in blocks.iter_mut() {
            match block {
                Block::Custom(c) if c.type_name == FLOAT_REF_TARGET => {
                    *counter += 1;
                    if c.attr.0 == identifier {
                        let new_id = format!("{identifier}-{counter}");
                        c.attr.0 = new_id.clone();
                        c.plain_data["identifier"] = json!(new_id);
                    }
                }
                Block::Div(d) => walk(&mut d.content, identifier, counter),
                Block::BlockQuote(bq) => walk(&mut bq.content, identifier, counter),
                _ => {}
            }
        }
    }
    walk(blocks, identifier, &mut 0);
}

/// Q1's `parsefiguredivs.lua` `RawBlock` handler (`:727-806`), LaTeX
/// output only: a raw LaTeX block holding a `\label` (or `{#id}`), a
/// `\caption` and a `tabular` or `longtable` becomes a Table float whose
/// content is the raw table body (label, caption and any `table`
/// environment removed; the writer re-emits its own) and whose caption is
/// raw LaTeX. A label that is not a `tbl-` id warns and leaves the block
/// alone.
fn convert_raw_latex_table(
    raw: &quarto_pandoc_types::block::RawBlock,
    reg: &RefTypeRegistry,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Option<CustomNode> {
    if !matches!(raw.format.as_str(), "latex" | "tex") {
        return None;
    }
    let text = raw.text.as_str();
    let has_id =
        find_latex_command(text, "label").is_some() || find_attr_identifier(text).is_some();
    if !has_id || find_latex_command(text, "caption").is_none() {
        return None;
    }
    if !has_latex_env(text, "longtable") && !has_latex_env(text, "tabular") {
        return None;
    }

    let mut rest = text.to_string();
    let identifier = if let Some((range, id)) = find_latex_command(&rest, "label") {
        let id = id.to_string();
        rest.replace_range(range, "");
        id
    } else {
        let (range, id) = find_attr_identifier(&rest)?;
        let id = id.to_string();
        rest.replace_range(range, "");
        id
    };

    // Q1 `refType`: the prefix before the first `-` must be `tbl`.
    let def = reg
        .classify_cite_id(&identifier)
        .filter(|def| def.ref_type == "tbl");
    let Some(def) = def else {
        diagnostics.push(DiagnosticMessage::warning(format!(
            "Raw LaTeX table found with non-tbl label: {identifier}\nWon't be able to cross-reference this table using Quarto's native crossref system."
        )));
        return None;
    };

    let (range, caption) = find_latex_command(&rest, "caption")?;
    let caption = caption.to_string();
    rest.replace_range(range, "");
    let body = match strip_latex_table_env(&rest) {
        Some(inner) => inner.to_string(),
        None => rest,
    };

    let source_info = raw.source_info.clone();
    let mut attr = empty_attr();
    attr.0 = identifier;
    let caption_block = Block::RawBlock(Box::new(quarto_pandoc_types::block::RawBlock {
        format: "latex".to_string(),
        text: caption,
        source_info: source_info.clone(),
    }));
    let content = vec![Block::RawBlock(Box::new(
        quarto_pandoc_types::block::RawBlock {
            format: raw.format.clone(),
            text: body,
            source_info: source_info.clone(),
        },
    ))];
    Some(build_float_node(
        def,
        attr,
        source_info,
        content,
        vec![caption_block],
        None,
    ))
}

/// Convert a `Div` that we already know is a crossref target into a
/// FloatRefTarget custom node.
///
/// Shape handling:
/// - If the Div contains *exactly one* block and it's a `Figure`, flatten:
///   the Figure's content becomes the target's content slot, and the
///   Figure's caption becomes the target's caption. The Div's id wins
///   over the Figure's inner id (which is typically absent).
/// - If the Div contains *exactly one* block and it's a `Table`, keep the
///   Table as content and extract its caption as the target's caption.
/// - Otherwise, the last `Paragraph` becomes the caption (Q1 convention),
///   and the remaining blocks become content. Divs with no trailing para
///   still produce a target — just with no caption.
///
/// Whichever shape applies, [`clear_matching_id`] then scrubs the chosen
/// `content` of this identifier wherever it recurs — see that function's
/// doc comment for why an engine-executed chunk can hand back its own
/// label buried inside the content it's about to become.
fn convert_div(
    div: Div,
    def: &crate::crossref::RefTypeDef,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> CustomNode {
    let source_info = div.source_info.clone();
    let mut attr = div.attr.clone();

    let mut content_blocks = div.content;

    let (content, caption_long, caption_short) = match content_blocks.as_slice() {
        [Block::Figure(_)] => {
            // Flatten Div > Figure. Move Figure's content/caption up.
            let Block::Figure(fig) = content_blocks.remove(0) else {
                unreachable!()
            };
            let caption_long = fig.caption.long.unwrap_or_default();
            let caption_short = fig.caption.short;
            (fig.content, caption_long, caption_short)
        }
        [Block::Table(_)] => {
            // Surface the table's caption onto the target (numbered
            // rendering, resolver link text), then clear the Table's own
            // copy — matching Q1, which does the same at parse time
            // (`quarto-pre/parsefiguredivs.lua`: `table.caption =
            // pandoc.Caption{}` at L280, `el.caption.long =
            // pandoc.Blocks({})` at L544).
            //
            // This must happen here, at construction time, not only in
            // `crossref_render.rs`'s later HTML-DOM elision: the
            // `Bucket::B4` classification means `crossref-render` does
            // not survive to the Pandoc cut at all, so a docx/pptx
            // render's FloatRefTarget content reaches the vendored Lua
            // filters with whatever caption state it had *here* —
            // uncleared, it duplicated the caption in the rendered docx
            // (once via the Table's own native caption, once via the
            // Lua filter's numbered rendering). Measured via `cargo run
            // --bin q2 -- render <table-with-caption> --to docx`, which
            // produced two "My Caption" paragraphs in the output
            // `word/document.xml`.
            let Block::Table(mut table) = content_blocks.remove(0) else {
                unreachable!()
            };
            let mut caption_long = table.caption.long.clone().unwrap_or_default();
            let mut caption_short = table.caption.short.clone();
            // `<ref>-cap` outranks the table's own caption (Q1 order).
            if let Some(cap) =
                take_cap_attribute(&mut attr, &def.ref_type, &source_info, diagnostics)
            {
                caption_long = cap;
                caption_short = None;
            }
            table.caption.long = None;
            table.caption.short = None;
            (vec![Block::Table(table)], caption_long, caption_short)
        }
        _ => {
            // General case: last Paragraph becomes caption (Q1's
            // `refCaptionFromDiv`). It is canonicalized to Plain when the
            // slot is filled below.
            // Only when the div has more than one child (`common/refs.lua`
            // `refCaptionFromDiv`); a lone paragraph is the content.
            let long = match content_blocks.last() {
                Some(Block::Paragraph(_)) if content_blocks.len() > 1 => {
                    vec![content_blocks.pop().unwrap()]
                }
                _ => Vec::new(),
            };
            (content_blocks, long, None)
        }
    };
    // Fall back to `<ref>-cap` when nothing else gave a caption; strip the
    // key either way so it is not emitted as `data-<ref>-cap`.
    let cap_attr = take_cap_attribute(&mut attr, &def.ref_type, &source_info, diagnostics);
    let (caption_long, caption_short) = if caption_long.is_empty() {
        match cap_attr {
            Some(cap) => (cap, None),
            None => (caption_long, caption_short),
        }
    } else {
        (caption_long, caption_short)
    };
    build_float_node(def, attr, source_info, content, caption_long, caption_short)
}

/// Attribute keys that stay on the inner `Image` rather than being copied up
/// onto the enclosing float's `Attr`: they affect how the image itself is
/// sized, not how the float is placed/classified. Mirrors Q1's
/// `parsefiguredivs.lua` `attributes_to_not_merge = {"width", "height"}`.
const IMAGE_ATTRS_NOT_MERGED_TO_FLOAT: &[&str] = &["width", "height"];

/// Pandoc's markdown reader, when it auto-promotes a solo captioned image
/// (`![cap](src){#fig-x .column-margin key=val}`) into a native `Figure`
/// block, puts only the identifier on the `Figure`'s own `Attr` — classes
/// and non-geometry attributes (e.g. `.column-margin`, `cap-location=…`)
/// stay on the inner `Image`. Verified directly: `echo '![CAP](x.svg){#fig-x
/// .column-margin width=100%}' | pandoc -f markdown -t json` emits
/// `Figure`'s attr as `["fig-x", [], []]` and the `Image`'s as `["",
/// ["column-margin"], [["width","100%"]]]`.
///
/// Without this merge, every float classifier that inspects the
/// FloatRefTarget's own classes/attributes (margin placement, cap-location)
/// silently sees none of them for this authoring shape — the bug behind
/// missing `#notefigure(...)` emission for plain `![cap](src){.column-margin}`
/// figures. Mirrors Q1's `parsefiguredivs.lua` `Figure` handler, which does
/// the same merge (despite its own stale comment claiming classes aren't
/// merged — the code there inserts them regardless).
fn merge_image_attrs_into_figure_attr(attr: &mut Attr, content: &Blocks) {
    let [Block::Plain(plain)] = content.as_slice() else {
        return;
    };
    let [Inline::Image(image)] = plain.content.as_slice() else {
        return;
    };
    for class in &image.attr.1 {
        if !attr.1.contains(class) {
            attr.1.push(class.clone());
        }
    }
    for (key, value) in image.attr.2.iter() {
        if !IMAGE_ATTRS_NOT_MERGED_TO_FLOAT.contains(&key.as_str()) {
            attr.2.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
}

/// Convert a `Figure` that we already know is a crossref target (its id
/// matches a registered ref-type) into a FloatRefTarget custom node.
fn convert_figure(fig: Figure, def: &crate::crossref::RefTypeDef) -> CustomNode {
    let source_info = fig.source_info.clone();
    let mut attr = fig.attr.clone();

    let content: Blocks = fig.content;
    merge_image_attrs_into_figure_attr(&mut attr, &content);
    let caption_long = fig.caption.long.unwrap_or_default();
    let caption_short = fig.caption.short;
    build_float_node(def, attr, source_info, content, caption_long, caption_short)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crossref::crossref_target_view;
    use hashlink::LinkedHashMap;
    use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
    use quarto_pandoc_types::block::{CodeBlock, Div, Figure, Paragraph, Plain};
    use quarto_pandoc_types::caption::Caption;
    use quarto_pandoc_types::inline::{Image, Inline, Str};
    use quarto_source_map::{FileId, SourceInfo};

    fn si() -> SourceInfo {
        SourceInfo::original(FileId(0), 0, 0)
    }

    fn attr_id(id: &str) -> Attr {
        (id.to_string(), Vec::new(), LinkedHashMap::new()).into()
    }

    #[test]
    fn classify_div_skips_callout_prefixes() {
        let reg = RefTypeRegistry::builtin();
        for id in ["nte-a", "wrn-a", "tip-a", "imp-a", "cau-a"] {
            assert!(classify_div(&attr_id(id), &reg).is_none(), "{id}");
        }
        assert_eq!(
            classify_div(&attr_id("fig-a"), &reg).unwrap().ref_type,
            "fig"
        );
        assert_eq!(
            classify_div(&attr_id("thm-a"), &reg).unwrap().ref_type,
            "thm"
        );
    }

    fn str_inline(s: &str) -> Inline {
        Inline::Str(Str {
            text: s.to_string(),
            source_info: si(),
        })
    }

    fn para(text: &str) -> Block {
        Block::Paragraph(Paragraph {
            content: vec![str_inline(text)],
            source_info: si(),
        })
    }

    fn image_figure_content(classes: Vec<&str>, attributes: Vec<(&str, &str)>) -> Block {
        let mut attrs = LinkedHashMap::new();
        for (k, v) in attributes {
            attrs.insert(k.to_string(), v.to_string());
        }
        Block::Plain(Plain {
            content: vec![Inline::Image(Box::new(Image {
                attr: (
                    String::new(),
                    classes.into_iter().map(String::from).collect(),
                    attrs,
                )
                    .into(),
                content: vec![str_inline("cap")],
                target: ("img.svg".to_string(), String::new()),
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
                target_source: TargetSourceInfo::empty(),
            }))],
            source_info: si(),
        })
    }

    fn code(lang: &str, body: &str) -> Block {
        Block::CodeBlock(Box::new(CodeBlock {
            attr: (String::new(), vec![lang.into()], LinkedHashMap::new()).into(),
            text: body.to_string(),
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn run_transform(blocks: Vec<Block>, reg: &RefTypeRegistry) -> Vec<Block> {
        run_transform_for(blocks, reg, false).0
    }

    /// Run the transform for a TeX-family (`tex = true`) or other output,
    /// returning the blocks and the diagnostics it emitted.
    fn run_transform_for(
        blocks: Vec<Block>,
        reg: &RefTypeRegistry,
        tex: bool,
    ) -> (Vec<Block>, Vec<DiagnosticMessage>) {
        let mut blocks = blocks;
        let mut diagnostics = Vec::new();
        transform_blocks(&mut blocks, reg, tex, &mut diagnostics);
        (blocks, diagnostics)
    }

    #[test]
    fn div_with_trailing_paragraph_becomes_float_ref_target() {
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: attr_id("fig-hello"),
            content: vec![code("python", "pyplot.show()"), para("Hello, world.")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        assert_eq!(out.len(), 1);

        let view = crossref_target_view(&out[0]).expect("is a float-ref target");
        assert_eq!(view.identifier, "fig-hello");
        assert_eq!(view.ref_type, "fig");
        assert_eq!(view.kind, "Figure");

        let Block::Custom(node) = &out[0] else {
            panic!("expected custom node");
        };
        // Content: the code block only (caption was stripped).
        let Slot::Blocks(content) = node.slots.get("content").unwrap() else {
            panic!("content slot not a Blocks");
        };
        assert_eq!(content.len(), 1);
        assert!(matches!(content[0], Block::CodeBlock(_)));

        // Caption long: the trailing paragraph, canonicalized to `Plain`
        // (bd-n3sark9b — every float form presents the same caption shape).
        let Slot::Blocks(cap) = node.slots.get("caption_long").unwrap() else {
            panic!("caption_long slot not a Blocks");
        };
        assert_eq!(cap.len(), 1);
        match &cap[0] {
            Block::Plain(p) => {
                assert_eq!(p.content.len(), 1);
                assert!(matches!(&p.content[0], Inline::Str(s) if s.text == "Hello, world."));
            }
            other => panic!("caption first block should be Plain, got {:?}", other),
        }
    }

    #[test]
    fn section_div_is_not_sugared() {
        // Book-projects P0 (Amendment A): a `Div#sec-*.section` — the wrapper
        // SectionizeTransform puts around every section — is not a float.
        // The `sec` prefix match on sectionized divs was accidental and
        // produced bottom-up, caption-stealing registration; section headers
        // are registered by CrossrefIndexTransform directly instead.
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: (
                "sec-x".to_string(),
                vec!["section".to_string(), "level1".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![para("body")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        let Block::Div(d) = &out[0] else {
            panic!("section div must stay a Div, got {:?}", out[0]);
        };
        assert_eq!(d.attr.0, "sec-x");
        assert!(d.attr.1.contains(&"section".to_string()));
    }

    #[test]
    fn floats_inside_section_divs_still_sugar() {
        // Excluding `.section` divs must not shield their contents: a figure
        // div nested inside a section is still a crossref target.
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: (
                "sec-x".to_string(),
                vec!["section".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![Block::Div(Box::new(Div {
                attr: attr_id("fig-inner"),
                content: vec![code("python", "1+1"), para("Inner cap")],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            }))],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        let Block::Div(section) = &out[0] else {
            panic!("section div must stay a Div, got {:?}", out[0]);
        };
        let view =
            crossref_target_view(&section.content[0]).expect("inner figure is a float target");
        assert_eq!(view.identifier, "fig-inner");
        assert_eq!(view.ref_type, "fig");
    }

    #[test]
    fn bare_sec_div_without_section_class_still_sugars() {
        // Conservative scope: a bare `::: {#sec-x}` div *without* the
        // `section` class keeps today's float-path behavior. Q1's treatment
        // of that shape is its own question, not P0's.
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: attr_id("sec-x"),
            content: vec![para("body")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        let view = crossref_target_view(&out[0]).expect("bare sec div is a target");
        assert_eq!(view.ref_type, "sec");
    }

    /// Assert the target's `caption_long` starts with a `Plain` whose first
    /// inline is `Str(text)`.
    fn assert_plain_caption(node: &CustomNode, text: &str) {
        let Slot::Blocks(cap) = node.slots.get("caption_long").expect("caption_long slot") else {
            panic!("caption_long slot not a Blocks");
        };
        match cap.first() {
            Some(Block::Plain(p)) => {
                assert!(
                    matches!(&p.content[0], Inline::Str(s) if s.text == text),
                    "caption inlines: {:?}",
                    p.content
                );
            }
            other => panic!("caption first block should be Plain, got {:?}", other),
        }
    }

    #[test]
    fn div_over_table_with_paragraph_caption_canonicalizes_to_plain() {
        // A Table whose caption.long starts with a Paragraph (possible from
        // Lua filters or the JSON reader; Pandoc itself emits Plain).
        use quarto_pandoc_types::table::{Table, TableFoot, TableHead};
        let reg = RefTypeRegistry::builtin();
        let table = Block::Table(Box::new(Table {
            attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
            caption: Caption {
                short: None,
                long: Some(vec![para("Numbers")]),
                source_info: si(),
            },
            colspec: vec![],
            head: TableHead {
                attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
                rows: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            },
            bodies: vec![],
            foot: TableFoot {
                attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
                rows: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            },
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let div = Block::Div(Box::new(Div {
            attr: attr_id("tbl-nums"),
            content: vec![table],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        let Block::Custom(node) = &out[0] else {
            panic!("expected custom node");
        };
        assert_plain_caption(node, "Numbers");
    }

    #[test]
    fn div_without_trailing_paragraph_has_no_caption_slot() {
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: attr_id("fig-no-cap"),
            content: vec![code("python", "pyplot.show()")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        let Block::Custom(node) = &out[0] else {
            panic!("expected custom node");
        };
        assert!(node.slots.get("caption_long").is_none());
        assert!(node.slots.get("caption_short").is_none());
    }

    #[test]
    fn figure_with_id_becomes_float_ref_target() {
        let reg = RefTypeRegistry::builtin();
        let fig = Block::Figure(Box::new(Figure {
            attr: attr_id("fig-plain"),
            caption: Caption {
                short: None,
                long: Some(vec![para("Caption from Figure.")]),
                source_info: si(),
            },
            content: vec![para("image placeholder")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![fig], &reg);
        let view = crossref_target_view(&out[0]).expect("is a target");
        assert_eq!(view.identifier, "fig-plain");
        let Block::Custom(node) = &out[0] else {
            panic!();
        };
        // A Paragraph caption on a native Figure is canonicalized to Plain too.
        assert_plain_caption(node, "Caption from Figure.");
    }

    /// Pandoc's markdown reader puts `.column-margin` and other non-geometry
    /// attributes from `![cap](src){#fig-x .column-margin key=val}` on the
    /// inner `Image`, not on the `Figure` itself (verified directly against
    /// `pandoc -f markdown -t json`). Without merging them up, the
    /// FloatRefTarget ends up with no classes/attributes at all, and every
    /// downstream margin/cap-location classifier (which inspects the
    /// float's own `Attr`) silently treats it as a plain, non-margin float —
    /// the bug behind missing `#notefigure(...)` emission for this authoring
    /// shape (P5 Group 2).
    #[test]
    fn figure_image_classes_and_attributes_merge_onto_float() {
        let reg = RefTypeRegistry::builtin();
        let fig = Block::Figure(Box::new(Figure {
            attr: attr_id("fig-margin"),
            caption: Caption {
                short: None,
                long: Some(vec![para("MARGIN-FIG-CAP")]),
                source_info: si(),
            },
            content: vec![image_figure_content(
                vec!["column-margin"],
                vec![("width", "100%"), ("cap-location", "margin")],
            )],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![fig], &reg);
        let Block::Custom(node) = &out[0] else {
            panic!("expected FloatRefTarget");
        };
        assert!(
            node.attr.1.contains(&"column-margin".to_string()),
            "expected .column-margin to be merged onto the float's classes, got {:?}",
            node.attr.1
        );
        assert_eq!(
            node.attr.2.get("cap-location").map(String::as_str),
            Some("margin"),
            "expected cap-location to be merged onto the float's attributes"
        );
        assert_eq!(
            node.attr.2.get("width"),
            None,
            "width/height must stay on the Image, not be duplicated onto the float"
        );
    }

    /// A `Div(#tbl-..) > Table` float must surface the Table's caption
    /// onto the target *and* clear the Table's own copy — otherwise a
    /// docx/pptx render duplicates it, since `crossref-render`
    /// (`Bucket::B4`) never runs for the Pandoc-tail and can't elide it
    /// downstream the way it does for the HTML float DOM. Measured via
    /// `cargo run --bin q2 -- render <table-with-caption> --to docx`,
    /// which produced two "My Caption" paragraphs in the output
    /// `word/document.xml` before this fix.
    #[test]
    fn div_over_table_clears_the_tables_own_caption() {
        use quarto_pandoc_types::table::{Table, TableBody, TableFoot, TableHead};
        let table = Block::Table(Box::new(Table {
            attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
            caption: Caption {
                short: None,
                long: Some(vec![para("My Caption")]),
                source_info: si(),
            },
            colspec: vec![],
            head: TableHead {
                attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
                rows: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            },
            bodies: vec![TableBody {
                attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
                rowhead_columns: 0,
                head: vec![],
                body: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            }],
            foot: TableFoot {
                attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
                rows: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            },
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: attr_id("tbl-one"),
            content: vec![table],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        let Block::Custom(node) = &out[0] else {
            panic!("expected custom node");
        };

        // The target's own caption still carries the text (unchanged
        // behavior — resolvers/numbering still need it).
        let Slot::Blocks(cap) = node.slots.get("caption_long").unwrap() else {
            panic!("caption_long slot not a Blocks");
        };
        assert!(
            format!("{cap:?}").contains("My Caption"),
            "target's caption_long should carry the text: {cap:?}"
        );

        // ...but the Table inside "content" must no longer carry it.
        let Slot::Blocks(content) = node.slots.get("content").unwrap() else {
            panic!("content slot not a Blocks");
        };
        let Block::Table(t) = &content[0] else {
            panic!("expected the table in content");
        };
        assert!(
            t.caption.long.as_ref().is_none_or(|b| b.is_empty()),
            "the table's own caption must be cleared once surfaced onto the target, \
             else a docx/pptx render duplicates it: {:?}",
            t.caption.long
        );
    }

    #[test]
    fn div_over_figure_flattens_to_single_target() {
        let reg = RefTypeRegistry::builtin();
        let inner_fig = Block::Figure(Box::new(Figure {
            attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
            caption: Caption {
                short: None,
                long: Some(vec![para("inner cap")]),
                source_info: si(),
            },
            content: vec![para("image")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let div = Block::Div(Box::new(Div {
            attr: attr_id("fig-outer"),
            content: vec![inner_fig],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        assert_eq!(out.len(), 1);
        let view = crossref_target_view(&out[0]).expect("is a target");
        assert_eq!(view.identifier, "fig-outer");
        let Block::Custom(node) = &out[0] else {
            panic!();
        };
        let Slot::Blocks(content) = node.slots.get("content").unwrap() else {
            panic!();
        };
        assert_eq!(content.len(), 1);
        assert!(matches!(&content[0], Block::Paragraph(p) if p.content.len() == 1));
        // The inner Figure's Paragraph caption is canonicalized to Plain.
        assert_plain_caption(node, "inner cap");
    }

    #[test]
    fn div_without_crossref_id_left_alone() {
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: attr_id("just-a-div"),
            content: vec![para("content")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div.clone()], &reg);
        assert_eq!(out, vec![div]);
    }

    #[test]
    fn citation_shaped_id_not_mistaken_for_crossref() {
        let reg = RefTypeRegistry::builtin();
        let div = Block::Div(Box::new(Div {
            attr: attr_id("smithfoo-2020"),
            content: vec![para("biblio-looking div")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div.clone()], &reg);
        assert_eq!(out, vec![div]);
    }

    #[test]
    fn nested_crossref_target_sugared() {
        let reg = RefTypeRegistry::builtin();
        let inner = Block::Div(Box::new(Div {
            attr: attr_id("fig-nested"),
            content: vec![code("python", "x=1"), para("cap")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let outer = Block::Div(Box::new(Div {
            attr: (
                String::new(),
                vec!["callout-note".into()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![inner],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![outer], &reg);
        let Block::Div(outer_div) = &out[0] else {
            panic!("outer remains a Div");
        };
        let view = crossref_target_view(&outer_div.content[0]).expect("inner sugared");
        assert_eq!(view.identifier, "fig-nested");
    }

    #[test]
    fn custom_category_honored_if_registered() {
        let mut reg = RefTypeRegistry::builtin();
        reg.register_custom("dia", "Diagram", None).unwrap();
        let div = Block::Div(Box::new(Div {
            attr: attr_id("dia-one"),
            content: vec![para("diagram caption")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![div], &reg);
        let view = crossref_target_view(&out[0]).expect("is a target");
        assert_eq!(view.ref_type, "dia");
        assert_eq!(view.kind, "Diagram");
    }

    /// Q1's `parsefiguredivs.lua` `CodeBlock` handler: a fenced code block
    /// whose id classifies as `lst` and which carries an `lst-cap` attribute
    /// is a float — the id moves onto the float node, the inner code block
    /// loses it, and `lst-cap` becomes the caption. Before the transform
    /// handled this shape, only the cell-option form (`#| label:` /
    /// `#| lst-cap:`) was indexed, so `@lst-*` in-text references never
    /// resolved (P3 torture-test finding).
    #[test]
    fn attribute_form_listing_code_block_sugars_to_float_ref_target() {
        let reg = RefTypeRegistry::builtin();
        let mut kvs = LinkedHashMap::new();
        kvs.insert("lst-cap".to_string(), "Hello World in Python".to_string());
        let cb = Block::CodeBlock(Box::new(CodeBlock {
            attr: ("lst-hello".to_string(), vec!["python".to_string()], kvs).into(),
            text: "def hello():\n    print(\"Hello, World!\")\n".to_string(),
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![cb], &reg);
        let Block::Custom(node) = &out[0] else {
            panic!(
                "attribute-form listing code block must sugar to a float target, got {:?}",
                out[0]
            );
        };
        let view = crossref_target_view(&out[0]).expect("is a float-ref target");
        assert_eq!(view.identifier, "lst-hello");
        assert_eq!(view.ref_type, "lst");
        assert_eq!(view.kind, "Listing");

        // The id moved off the inner code block (Q1: the code block keeps
        // its classes and attributes but loses the identifier).
        let Slot::Blocks(content) = node.slots.get("content").unwrap() else {
            panic!("content slot not a Blocks");
        };
        let Block::CodeBlock(inner) = &content[0] else {
            panic!("expected the code block in content, got {:?}", content[0]);
        };
        assert_eq!(inner.attr.0, "", "inner code block loses its id");
        assert_eq!(inner.attr.1, vec!["python".to_string()]);
        assert!(
            !inner.attr.2.contains_key("lst-cap"),
            "lst-cap is consumed into the caption"
        );

        // The node's own attr preserves classes but not the consumed key.
        assert_eq!(node.attr.0, "lst-hello");
        assert_eq!(node.attr.1, vec!["python".to_string()]);
        assert!(!node.attr.2.contains_key("lst-cap"));

        // Caption: the lst-cap value, parsed as markdown, canonicalized
        // to a leading Plain like every other float form. The parse splits
        // words into separate Str/Space inlines — reconstruct to compare.
        let Slot::Blocks(cap) = node.slots.get("caption_long").unwrap() else {
            panic!("caption_long slot not a Blocks");
        };
        let Block::Plain(p) = &cap[0] else {
            panic!("caption first block should be Plain, got {:?}", cap[0]);
        };
        let joined: String = p
            .content
            .iter()
            .map(|i| match i {
                Inline::Str(s) => s.text.clone(),
                Inline::Space(_) => " ".to_string(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(
            joined, "Hello World in Python",
            "caption inlines: {:?}",
            p.content
        );
    }

    /// Q1: `if caption == nil then return nil end` — a bare `#lst-*` id
    /// without an `lst-cap` attribute stays an ordinary code block.
    #[test]
    fn code_block_without_lst_cap_is_not_sugared() {
        let reg = RefTypeRegistry::builtin();
        let cb = Block::CodeBlock(Box::new(CodeBlock {
            attr: attr_id("lst-nocap"),
            text: "1 + 1\n".to_string(),
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![cb], &reg);
        assert!(
            matches!(&out[0], Block::CodeBlock(_)),
            "a #lst-* code block without lst-cap must stay a code block, got {:?}",
            out[0]
        );
    }

    /// Q1 fidelity: only `lst` — a `#fig-*` id on a code block is not a
    /// float even with a `fig-cap` attribute present.
    #[test]
    fn non_lst_code_block_with_cap_attribute_is_not_sugared() {
        let reg = RefTypeRegistry::builtin();
        let mut kvs = LinkedHashMap::new();
        kvs.insert("fig-cap".to_string(), "Not a float".to_string());
        let cb = Block::CodeBlock(Box::new(CodeBlock {
            attr: ("fig-cb".to_string(), vec!["python".to_string()], kvs).into(),
            text: "1\n".to_string(),
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run_transform(vec![cb], &reg);
        assert!(
            matches!(&out[0], Block::CodeBlock(_)),
            "a #fig-* code block must not sugar, got {:?}",
            out[0]
        );
    }

    // ----- Plan 1.1: linked-image and raw-table classifier arms -----

    use quarto_pandoc_types::block::RawBlock;
    use quarto_pandoc_types::inline::Link;

    /// `[![caption](img.png){id .classes key=val}](https://example.com){link_attr}`
    /// as the paragraph the parser produces.
    fn linked_image_para(
        image_id: &str,
        caption: &str,
        image_classes: Vec<&str>,
        image_attrs: Vec<(&str, &str)>,
        link_classes: Vec<&str>,
        link_attrs: Vec<(&str, &str)>,
    ) -> Block {
        fn attr_of(id: &str, classes: Vec<&str>, kvs: Vec<(&str, &str)>) -> Attr {
            let mut map = LinkedHashMap::new();
            for (k, v) in kvs {
                map.insert(k.to_string(), v.to_string());
            }
            (
                id.to_string(),
                classes.into_iter().map(String::from).collect(),
                map,
            )
                .into()
        }
        let alt = if caption.is_empty() {
            Vec::new()
        } else {
            vec![str_inline(caption)]
        };
        let image = Inline::Image(Box::new(Image {
            attr: attr_of(image_id, image_classes, image_attrs),
            content: alt,
            target: ("img.png".to_string(), String::new()),
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
            target_source: TargetSourceInfo::empty(),
        }));
        Block::Paragraph(Paragraph {
            content: vec![Inline::Link(Box::new(Link {
                attr: attr_of("", link_classes, link_attrs),
                content: vec![image],
                target: ("https://example.com".to_string(), String::new()),
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
                target_source: TargetSourceInfo::empty(),
            }))],
            source_info: si(),
        })
    }

    fn simple_linked_image(id: &str, caption: &str) -> Block {
        linked_image_para(id, caption, vec![], vec![], vec![], vec![])
    }

    fn slot_blocks<'a>(node: &'a CustomNode, name: &str) -> &'a Blocks {
        match node.slots.get(name) {
            Some(Slot::Blocks(bs)) => bs,
            other => panic!("slot {name} is not Blocks: {other:?}"),
        }
    }

    fn float_node(block: &Block) -> &CustomNode {
        match block {
            Block::Custom(c) if c.type_name == FLOAT_REF_TARGET => c,
            other => panic!("expected FloatRefTarget, got {other:?}"),
        }
    }

    /// The `Image` inside the float's `Plain[Link[Image]]` content.
    fn linked_image_of(node: &CustomNode) -> (&Link, &Image) {
        let [Block::Plain(plain)] = slot_blocks(node, "content").as_slice() else {
            panic!("content is not a single Plain");
        };
        let [Inline::Link(link)] = plain.content.as_slice() else {
            panic!("content is not a single Link");
        };
        let [Inline::Image(image)] = link.content.as_slice() else {
            panic!("link does not hold a single Image");
        };
        (link, image)
    }

    #[test]
    fn linked_image_with_id_and_caption_becomes_figure_float() {
        let reg = RefTypeRegistry::builtin();
        let out = run_transform(vec![simple_linked_image("fig-foo", "A caption")], &reg);
        assert_eq!(out.len(), 1);
        let view = crossref_target_view(&out[0]).expect("linked image is a float target");
        assert_eq!(view.identifier, "fig-foo");
        assert_eq!(view.ref_type, "fig");
        assert_eq!(view.kind, "Figure");
        let node = float_node(&out[0]);
        assert_plain_caption(node, "A caption");
        // The link stays around the image, and the id moved to the float.
        let (link, image) = linked_image_of(node);
        assert_eq!(link.target.0, "https://example.com");
        assert_eq!(image.attr.0, "", "image id is cleared");
        assert_eq!(node.attr.0, "fig-foo");
    }

    #[test]
    fn linked_image_keeps_its_caption_as_alt_text() {
        let reg = RefTypeRegistry::builtin();
        let out = run_transform(vec![simple_linked_image("fig-foo", "A caption")], &reg);
        let (_, image) = linked_image_of(float_node(&out[0]));
        assert!(
            matches!(image.content.as_slice(), [Inline::Str(s)] if s.text == "A caption"),
            "alt text: {:?}",
            image.content
        );
    }

    #[test]
    fn linked_image_with_id_and_empty_caption_still_becomes_float() {
        // Q1 (`parsefiguredivs.lua:643-673`) requires a caption only for
        // the id-less branch.
        let reg = RefTypeRegistry::builtin();
        let out = run_transform(vec![simple_linked_image("fig-foo", "")], &reg);
        crossref_target_view(&out[0]).expect("id-bearing linked image is a float");
        let node = float_node(&out[0]);
        assert!(
            !node.slots.contains_key("caption_long"),
            "empty caption leaves no caption slot"
        );
    }

    #[test]
    fn linked_image_without_id_is_untouched_whatever_its_caption() {
        let reg = RefTypeRegistry::builtin();
        for caption in ["A caption", ""] {
            let block = simple_linked_image("", caption);
            let out = run_transform(vec![block.clone()], &reg);
            assert_eq!(out, vec![block], "caption {caption:?}");
        }
    }

    #[test]
    fn linked_image_with_unregistered_id_is_untouched() {
        let reg = RefTypeRegistry::builtin();
        for id in ["zzz-foo", "plain", "fig"] {
            let block = simple_linked_image(id, "A caption");
            let out = run_transform(vec![block.clone()], &reg);
            assert_eq!(out, vec![block], "id {id:?}");
        }
    }

    #[test]
    fn linked_image_with_tbl_id_is_a_table_kind_float() {
        let reg = RefTypeRegistry::builtin();
        let out = run_transform(vec![simple_linked_image("tbl-foo", "A table")], &reg);
        let view = crossref_target_view(&out[0]).expect("float target");
        assert_eq!(view.ref_type, "tbl");
        assert_eq!(view.kind, "Table");
    }

    #[test]
    fn linked_image_merges_image_and_link_attributes_onto_float() {
        let reg = RefTypeRegistry::builtin();
        let block = linked_image_para(
            "fig-foo",
            "cap",
            vec!["from-image"],
            vec![("fig-pos", "h"), ("width", "50%"), ("shared", "image")],
            vec!["from-link"],
            vec![("cap-location", "top"), ("shared", "link")],
        );
        let out = run_transform(vec![block], &reg);
        let node = float_node(&out[0]);
        assert!(node.attr.1.contains(&"from-image".to_string()));
        assert!(node.attr.1.contains(&"from-link".to_string()));
        assert_eq!(node.attr.2.get("fig-pos").map(String::as_str), Some("h"));
        assert_eq!(
            node.attr.2.get("cap-location").map(String::as_str),
            Some("top")
        );
        // The link's attributes are merged last, as in Q1's `merge_attrs`.
        assert_eq!(node.attr.2.get("shared").map(String::as_str), Some("link"));
        // Geometry stays on the image, as for the Figure arm.
        assert!(!node.attr.2.contains_key("width"));
        let (_, image) = linked_image_of(node);
        assert_eq!(image.attr.2.get("width").map(String::as_str), Some("50%"));
    }

    #[test]
    fn paragraph_with_text_around_a_linked_image_is_untouched() {
        let reg = RefTypeRegistry::builtin();
        let Block::Paragraph(mut p) = simple_linked_image("fig-foo", "cap") else {
            unreachable!()
        };
        p.content.insert(0, str_inline("See: "));
        let block = Block::Paragraph(p);
        let out = run_transform(vec![block.clone()], &reg);
        assert_eq!(out, vec![block]);
    }

    #[test]
    fn linked_image_float_is_found_inside_a_blockquote() {
        let reg = RefTypeRegistry::builtin();
        let bq = Block::BlockQuote(quarto_pandoc_types::block::BlockQuote {
            content: vec![simple_linked_image("fig-foo", "cap")],
            source_info: si(),
        });
        let out = run_transform(vec![bq], &reg);
        let Block::BlockQuote(bq) = &out[0] else {
            panic!("blockquote stays");
        };
        crossref_target_view(&bq.content[0]).expect("nested linked image is a float");
    }

    fn raw_latex(text: &str) -> Block {
        Block::RawBlock(Box::new(RawBlock {
            format: "latex".to_string(),
            text: text.to_string(),
            source_info: si(),
        }))
    }

    const RAW_TABULAR: &str = "\\begin{tabular}{lc}\n a & b\\\\\n\\end{tabular}";

    fn raw_text(block: &Block) -> &str {
        match block {
            Block::RawBlock(r) => &r.text,
            other => panic!("expected RawBlock, got {other:?}"),
        }
    }

    #[test]
    fn raw_latex_table_with_label_and_caption_becomes_table_float() {
        let reg = RefTypeRegistry::builtin();
        let raw = raw_latex(&format!(
            "\\begin{{table}}\n\\caption{{My caption}}\\label{{tbl-mod}}\n{RAW_TABULAR}\n\\end{{table}}"
        ));
        let (out, diags) = run_transform_for(vec![raw], &reg, true);
        assert!(diags.is_empty(), "no diagnostics: {diags:?}");
        let view = crossref_target_view(&out[0]).expect("raw table is a float target");
        assert_eq!(view.identifier, "tbl-mod");
        assert_eq!(view.ref_type, "tbl");
        assert_eq!(view.kind, "Table");
        let node = float_node(&out[0]);
        // The caption is raw LaTeX.
        let [Block::RawBlock(cap)] = slot_blocks(node, "caption_long").as_slice() else {
            panic!("caption is not a single RawBlock");
        };
        assert_eq!(cap.format, "latex");
        assert_eq!(cap.text, "My caption");
        // The content is the tabular, with label, caption and the table
        // environment gone.
        let [content] = slot_blocks(node, "content").as_slice() else {
            panic!("content is not a single block");
        };
        let text = raw_text(content);
        assert!(text.contains("\\begin{tabular}"), "content: {text}");
        assert!(!text.contains("\\label"), "content: {text}");
        assert!(!text.contains("\\caption"), "content: {text}");
        assert!(!text.contains("\\begin{table}"), "content: {text}");
        assert!(!text.contains("\\end{table}"), "content: {text}");
    }

    #[test]
    fn raw_latex_table_label_inside_caption_is_found() {
        // `latex-raw-table-env-1`: `\caption{\label{tbl-mod} no title}`.
        let reg = RefTypeRegistry::builtin();
        let raw = raw_latex(&format!(
            "\\begin{{table}}\n   \\caption{{\\label{{tbl-mod}} no title}}\n   \\centering\n   {RAW_TABULAR}\n\\end{{table}}"
        ));
        let (out, diags) = run_transform_for(vec![raw], &reg, true);
        assert!(diags.is_empty(), "no diagnostics: {diags:?}");
        let node = float_node(&out[0]);
        assert_eq!(node.attr.0, "tbl-mod");
        let [Block::RawBlock(cap)] = slot_blocks(node, "caption_long").as_slice() else {
            panic!("caption is not a single RawBlock");
        };
        assert_eq!(cap.text.trim(), "no title");
    }

    #[test]
    fn raw_latex_table_drops_position_option_with_the_environment() {
        // `latex-raw-table-env-2`: `\begin{table}[htbp]` must disappear.
        let reg = RefTypeRegistry::builtin();
        let raw = raw_latex(&format!(
            "\\begin{{table}}[htbp]\n\\caption{{\\label{{tbl-mod}} no title}}\n{RAW_TABULAR}\n\\end{{table}}"
        ));
        let (out, _) = run_transform_for(vec![raw], &reg, true);
        let node = float_node(&out[0]);
        let [content] = slot_blocks(node, "content").as_slice() else {
            panic!("content is not a single block");
        };
        let text = raw_text(content);
        assert!(!text.contains("htbp"), "content: {text}");
        assert!(text.contains("\\begin{tabular}"), "content: {text}");
    }

    #[test]
    fn raw_latex_longtable_with_attr_identifier_converts() {
        let reg = RefTypeRegistry::builtin();
        let raw =
            raw_latex("\\caption{Long}{#tbl-long}\n\\begin{longtable}{l}\na\\\\\n\\end{longtable}");
        let (out, _) = run_transform_for(vec![raw], &reg, true);
        let node = float_node(&out[0]);
        assert_eq!(node.attr.0, "tbl-long");
        let [content] = slot_blocks(node, "content").as_slice() else {
            panic!("content is not a single block");
        };
        let text = raw_text(content);
        assert!(text.contains("\\begin{longtable}"), "content: {text}");
        assert!(!text.contains("{#tbl-long}"), "content: {text}");
    }

    const KABLE_LONGTABLE: &str = "\\begin{longtable}[t]{r|r}\n\n\\hline\nspeed & dist\\\\\n\\hline\n\n\n\\caption{\\label{tab:tbl-cars}T7 HELLO CARS}\\\\\n\n\\end{longtable}";

    fn tbl_cell_div(id: &str, content: Vec<Block>) -> Block {
        Block::Div(Box::new(Div {
            attr: (
                id.to_string(),
                vec!["cell".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content,
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    /// Collect every float node in `blocks`, depth-first.
    fn collect_floats(blocks: &[Block], out: &mut Vec<CustomNode>) {
        for b in blocks {
            match b {
                Block::Custom(c) if c.type_name == FLOAT_REF_TARGET => out.push((**c).clone()),
                Block::Div(d) => collect_floats(&d.content, out),
                _ => {}
            }
        }
    }

    #[test]
    fn kable_longtable_in_tbl_cell_keeps_caption_and_strips_tab_prefix() {
        // Q1 `kable_raw_latex_fixups` (`parsefiguredivs.lua:81-127`).
        let reg = RefTypeRegistry::builtin();
        let cell = tbl_cell_div("tbl-cars", vec![raw_latex(KABLE_LONGTABLE)]);
        let (out, diags) = run_transform_for(vec![cell], &reg, true);
        assert!(diags.is_empty(), "no diagnostics: {diags:?}");
        let mut floats = Vec::new();
        collect_floats(&out, &mut floats);
        assert_eq!(
            floats.len(),
            1,
            "exactly one float (no duplicate id): {out:?}"
        );
        let node = &floats[0];
        assert_eq!(node.plain_data["identifier"], "tbl-cars");
        let [Block::RawBlock(cap)] = slot_blocks(node, "caption_long").as_slice() else {
            panic!("caption is not a single RawBlock");
        };
        assert_eq!(cap.text, "T7 HELLO CARS");
        let [content] = slot_blocks(node, "content").as_slice() else {
            panic!("content is not a single block");
        };
        let text = raw_text(content);
        assert!(text.contains("\\begin{longtable}"), "content: {text}");
        assert!(
            !text.contains("\\caption") && !text.contains("\\label"),
            "content: {text}"
        );
    }

    #[test]
    fn kable_float_replaces_the_outer_cell_float() {
        // Q1 `skip_outer_reftarget`: the div keeps no identifier.
        let reg = RefTypeRegistry::builtin();
        let cell = tbl_cell_div("tbl-cars", vec![raw_latex(KABLE_LONGTABLE)]);
        let (out, _) = run_transform_for(vec![cell], &reg, true);
        let Block::Div(d) = &out[0] else {
            panic!("outer stays a Div: {out:?}");
        };
        assert_eq!(d.attr.0, "", "outer identifier is stripped");
    }

    #[test]
    fn kable_float_survives_the_sugared_wrapper_around_the_engine_cell() {
        // Pre-engine sugaring wraps a `#| label: tbl-x` cell in a `tbl-x`
        // div, so the same id sits on two nested divs.
        let reg = RefTypeRegistry::builtin();
        let output = Block::Div(Box::new(Div {
            attr: (
                String::new(),
                vec!["cell-output-display".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![raw_latex(KABLE_LONGTABLE)],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let wrapped = tbl_cell_div("tbl-cars", vec![tbl_cell_div("tbl-cars", vec![output])]);
        let (out, diags) = run_transform_for(vec![wrapped], &reg, true);
        assert!(diags.is_empty(), "no diagnostics: {diags:?}");
        let mut floats = Vec::new();
        collect_floats(&out, &mut floats);
        assert_eq!(floats.len(), 1, "one float only: {out:?}");
        let [Block::RawBlock(cap)] = slot_blocks(&floats[0], "caption_long").as_slice() else {
            panic!("caption missing");
        };
        assert_eq!(cap.text, "T7 HELLO CARS");
    }

    #[test]
    fn kable_fixup_is_limited_to_tbl_cells_and_tex_output() {
        let reg = RefTypeRegistry::builtin();
        let cell = tbl_cell_div("tbl-cars", vec![raw_latex(KABLE_LONGTABLE)]);
        let (out, _) = run_transform_for(vec![cell], &reg, false);
        let Block::Custom(_) = &out[0] else {
            panic!("non-tex output keeps the ordinary cell float: {out:?}");
        };
    }

    #[test]
    fn raw_latex_table_with_non_tbl_label_warns_and_is_skipped() {
        let reg = RefTypeRegistry::builtin();
        let raw = raw_latex(&format!(
            "\\caption{{Cap}}\\label{{tab:foo}}\n{RAW_TABULAR}"
        ));
        let (out, diags) = run_transform_for(vec![raw.clone()], &reg, true);
        assert_eq!(out, vec![raw], "block is left alone");
        assert_eq!(diags.len(), 1, "one warning: {diags:?}");
        assert!(
            diags[0].title.contains("non-tbl label"),
            "warning: {:?}",
            diags[0]
        );
    }

    #[test]
    fn raw_latex_table_missing_pieces_is_untouched() {
        let reg = RefTypeRegistry::builtin();
        let cases = [
            // no caption
            format!("\\label{{tbl-a}}\n{RAW_TABULAR}"),
            // no label or attr id
            format!("\\caption{{Cap}}\n{RAW_TABULAR}"),
            // no tabular or longtable
            "\\caption{Cap}\\label{tbl-a}\nplain".to_string(),
        ];
        for text in cases {
            let raw = raw_latex(&text);
            let (out, diags) = run_transform_for(vec![raw.clone()], &reg, true);
            assert_eq!(out, vec![raw], "text {text:?}");
            assert!(diags.is_empty(), "text {text:?}: {diags:?}");
        }
    }

    #[test]
    fn raw_latex_table_arm_is_gated_to_tex_output() {
        let reg = RefTypeRegistry::builtin();
        let raw = raw_latex(&format!(
            "\\caption{{Cap}}\\label{{tbl-mod}}\n{RAW_TABULAR}"
        ));
        let (out, diags) = run_transform_for(vec![raw.clone()], &reg, false);
        assert_eq!(out, vec![raw]);
        assert!(diags.is_empty());
    }

    #[test]
    fn non_latex_raw_block_is_untouched_in_tex_output() {
        let reg = RefTypeRegistry::builtin();
        let raw = Block::RawBlock(Box::new(RawBlock {
            format: "html".to_string(),
            text: format!("\\caption{{Cap}}\\label{{tbl-mod}}\n{RAW_TABULAR}"),
            source_info: si(),
        }));
        let (out, _) = run_transform_for(vec![raw.clone()], &reg, true);
        assert_eq!(out, vec![raw]);
    }

    #[test]
    fn shared_builder_gives_equal_nodes_for_figure_div_and_linked_image() {
        // The same id, caption and attributes through the three shapes give
        // equal nodes except for `content`.
        let reg = RefTypeRegistry::builtin();
        let attrs = |id: &str| -> Attr {
            let mut m = LinkedHashMap::new();
            m.insert("fig-pos".to_string(), "h".to_string());
            (id.to_string(), vec!["extra".to_string()], m).into()
        };
        let caption_inlines = vec![str_inline("Same caption")];

        let figure = Block::Figure(Box::new(Figure {
            attr: attrs("fig-same"),
            caption: Caption {
                short: None,
                long: Some(vec![Block::Plain(Plain {
                    content: caption_inlines.clone(),
                    source_info: si(),
                })]),
                source_info: si(),
            },
            content: vec![image_figure_content(vec![], vec![])],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let div = Block::Div(Box::new(Div {
            attr: attrs("fig-same"),
            content: vec![
                image_figure_content(vec![], vec![]),
                Block::Paragraph(Paragraph {
                    content: caption_inlines,
                    source_info: si(),
                }),
            ],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let linked = linked_image_para(
            "fig-same",
            "Same caption",
            vec!["extra"],
            vec![("fig-pos", "h")],
            vec![],
            vec![],
        );

        let out = run_transform(vec![figure, div, linked], &reg);
        let nodes: Vec<&CustomNode> = out.iter().map(float_node).collect();
        for n in &nodes[1..] {
            assert_eq!(n.attr, nodes[0].attr);
            assert_eq!(n.plain_data, nodes[0].plain_data);
            assert_eq!(
                n.slots.get("caption_long"),
                nodes[0].slots.get("caption_long")
            );
            assert_eq!(
                n.slots.get("caption_short"),
                nodes[0].slots.get("caption_short")
            );
        }
    }

    // ---- plan 2.2: `<ref>-cap` attribute and the subfloat option copy ----

    fn empty_table() -> Block {
        use quarto_pandoc_types::table::{Table, TableBody, TableFoot, TableHead};
        let a = || -> Attr { (String::new(), Vec::new(), LinkedHashMap::new()).into() };
        Block::Table(Box::new(Table {
            attr: a(),
            caption: Caption {
                short: None,
                long: None,
                source_info: si(),
            },
            colspec: vec![],
            head: TableHead {
                attr: a(),
                rows: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            },
            bodies: vec![TableBody {
                attr: a(),
                rowhead_columns: 0,
                head: vec![],
                body: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            }],
            foot: TableFoot {
                attr: a(),
                rows: vec![],
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
            },
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn div_with(id: &str, classes: &[&str], attrs: &[(&str, &str)], content: Vec<Block>) -> Block {
        let mut map = LinkedHashMap::new();
        for (k, v) in attrs {
            map.insert(k.to_string(), v.to_string());
        }
        Block::Div(Box::new(Div {
            attr: (
                id.to_string(),
                classes.iter().map(|c| c.to_string()).collect(),
                map,
            )
                .into(),
            content,
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn image_para() -> Block {
        Block::Paragraph(Paragraph {
            content: vec![Inline::Image(Box::new(Image {
                attr: (String::new(), Vec::new(), LinkedHashMap::new()).into(),
                content: vec![],
                target: ("img.png".to_string(), String::new()),
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
                target_source: TargetSourceInfo::empty(),
            }))],
            source_info: si(),
        })
    }

    #[test]
    fn tbl_cap_attribute_is_the_caption_of_a_lone_table_div() {
        let reg = RefTypeRegistry::builtin();
        let div = div_with(
            "tbl-c",
            &[],
            &[("tbl-cap", "My caption")],
            vec![empty_table()],
        );
        let out = run_transform(vec![div], &reg);
        let node = float_node(&out[0]);
        assert_plain_caption(node, "My");
        assert!(
            !node.attr.2.contains_key("tbl-cap"),
            "tbl-cap must be consumed so it is not emitted as data-tbl-cap: {:?}",
            node.attr.2
        );
    }

    #[test]
    fn tbl_cap_on_a_cell_div_is_read() {
        let reg = RefTypeRegistry::builtin();
        let inner = div_with("", &["cell-output-display"], &[], vec![empty_table()]);
        let div = div_with(
            "tbl-c6",
            &["cell"],
            &[("tbl-cap", "CAP6 caption")],
            vec![inner],
        );
        let out = run_transform(vec![div], &reg);
        let node = float_node(&plain_div(&out[0]).content[0]);
        assert_plain_caption(node, "CAP6");
        assert!(!node.attr.2.contains_key("tbl-cap"));
    }

    #[test]
    fn tbl_cap_text_is_parsed_as_markdown() {
        let reg = RefTypeRegistry::builtin();
        let div = div_with(
            "tbl-c",
            &[],
            &[("tbl-cap", "a *word*")],
            vec![empty_table()],
        );
        let out = run_transform(vec![div], &reg);
        let node = float_node(&out[0]);
        let cap = format!("{:?}", slot_blocks(node, "caption_long"));
        assert!(cap.contains("Emph"), "expected an Emph inline: {cap}");
    }

    #[test]
    fn fig_cap_with_a_lone_image_paragraph_keeps_the_paragraph_as_content() {
        let reg = RefTypeRegistry::builtin();
        let div = div_with(
            "fig-y",
            &[],
            &[("fig-cap", "Fig caption")],
            vec![image_para()],
        );
        let out = run_transform(vec![div], &reg);
        let node = float_node(&out[0]);
        assert_eq!(slot_blocks(node, "content").len(), 1, "image stays content");
        assert_plain_caption(node, "Fig");
        assert!(!node.attr.2.contains_key("fig-cap"));
    }

    #[test]
    fn single_paragraph_div_without_cap_attribute_has_content_and_no_caption() {
        // Quarto 1's `refCaptionFromDiv` takes the last paragraph only when
        // the div has more than one child.
        let reg = RefTypeRegistry::builtin();
        let div = div_with("fig-z", &[], &[], vec![image_para()]);
        let out = run_transform(vec![div], &reg);
        let node = float_node(&out[0]);
        assert_eq!(slot_blocks(node, "content").len(), 1);
        assert!(node.slots.get("caption_long").is_none());
    }

    #[test]
    fn last_paragraph_is_still_the_caption_when_the_div_has_several_blocks() {
        let reg = RefTypeRegistry::builtin();
        let div = div_with("fig-w", &[], &[], vec![image_para(), para("Trailing")]);
        let out = run_transform(vec![div], &reg);
        let node = float_node(&out[0]);
        assert_eq!(slot_blocks(node, "content").len(), 1);
        assert_plain_caption(node, "Trailing");
    }

    #[test]
    fn trailing_paragraph_wins_over_the_cap_attribute() {
        let reg = RefTypeRegistry::builtin();
        let div = div_with(
            "fig-v",
            &[],
            &[("fig-cap", "Attr")],
            vec![image_para(), para("Trailing")],
        );
        let out = run_transform(vec![div], &reg);
        assert_plain_caption(float_node(&out[0]), "Trailing");
    }

    #[test]
    fn subfloat_fig_pos_overwrites_the_parents_and_leaves_the_subfloat() {
        let reg = RefTypeRegistry::builtin();
        let sub = |id: &str| {
            div_with(
                id,
                &[],
                &[("fig-pos", "t")],
                vec![image_para(), para("sub")],
            )
        };
        let div = div_with(
            "fig-outer",
            &[],
            &[("fig-pos", "b")],
            vec![sub("fig-a"), sub("fig-b"), para("Outer caption")],
        );
        let out = run_transform(vec![div], &reg);
        let node = float_node(&out[0]);
        assert_eq!(
            node.attr.2.get("fig-pos").map(String::as_str),
            Some("t"),
            "the subfloat value overwrites the parent's own"
        );
        for b in slot_blocks(node, "content") {
            if let Block::Custom(c) = b {
                assert!(
                    !c.attr.2.contains_key("fig-pos"),
                    "fig-pos is removed from the subfloat"
                );
            }
        }
    }

    #[test]
    fn subfloat_fig_env_reaches_the_parent_too() {
        let reg = RefTypeRegistry::builtin();
        let sub = div_with(
            "fig-a",
            &[],
            &[("fig-env", "figure*")],
            vec![image_para(), para("s")],
        );
        let div = div_with("fig-outer", &[], &[], vec![sub, para("Outer")]);
        let out = run_transform(vec![div], &reg);
        let node = float_node(&out[0]);
        assert_eq!(
            node.attr.2.get("fig-env").map(String::as_str),
            Some("figure*")
        );
    }

    #[test]
    fn engine_cell_image_with_the_floats_own_id_hands_fig_pos_to_the_float() {
        // knitr shape: `::: {#fig-plot}` > `.cell` > `.cell-output-display` >
        // `![](x.pdf){#fig-plot fig-pos="t"}`, then the caption paragraph.
        let reg = RefTypeRegistry::builtin();
        let mut attrs = LinkedHashMap::new();
        attrs.insert("fig-pos".to_string(), "t".to_string());
        let img = Block::Paragraph(Paragraph {
            content: vec![Inline::Image(Box::new(Image {
                attr: ("fig-plot".to_string(), Vec::new(), attrs).into(),
                content: vec![],
                target: ("x.pdf".to_string(), String::new()),
                source_info: si(),
                attr_source: AttrSourceInfo::empty(),
                target_source: TargetSourceInfo::empty(),
            }))],
            source_info: si(),
        });
        let display = div_with("", &["cell-output-display"], &[], vec![img]);
        let cell = div_with("", &["cell"], &[], vec![display]);
        let div = div_with("fig-plot", &[], &[], vec![cell, para("Simple plot")]);
        let out = run_transform(vec![div], &reg);
        let node = float_node(&plain_div(&out[0]).content[0]);
        assert_eq!(node.attr.2.get("fig-pos").map(String::as_str), Some("t"));
    }

    /// The wrapper Div `codeblock_shorthand` puts around a labelled cell:
    /// like `div_with`, but the point is that its `attr_source` is empty.
    fn sugared_wrapper(id: &str, attrs: &[(&str, &str)], cell: Block) -> Block {
        div_with(id, &[], attrs, vec![cell, para("Caption")])
    }

    fn display(content: Block) -> Block {
        div_with("", &["cell-output-display"], &[], vec![content])
    }

    fn plain_div(block: &Block) -> &Div {
        let Block::Div(d) = block else {
            panic!("expected a Div, got {block:?}");
        };
        d
    }

    fn classes(attr: &Attr) -> Vec<&str> {
        attr.1.iter().map(String::as_str).collect()
    }

    /// GH #1664, Quarto 1's `parse_float_div`: a labelled cell keeps its
    /// code, and only its display output goes in the float.
    #[test]
    fn labelled_cell_keeps_its_code_ahead_of_the_float() {
        let reg = RefTypeRegistry::builtin();
        for (id, output) in [("fig-plot", image_para()), ("tbl-x", empty_table())] {
            let cell = div_with(
                "",
                &["cell"],
                &[("data-n", "1")],
                vec![code("r", "plot(1:3)"), display(output)],
            );
            let out = run_transform(vec![sugared_wrapper(id, &[], cell)], &reg);
            let cell = plain_div(&out[0]);
            assert_eq!(cell.attr.0, "");
            assert_eq!(classes(&cell.attr), ["cell"]);
            assert_eq!(cell.attr.2.get("data-n").map(String::as_str), Some("1"));
            let [Block::CodeBlock(_), float] = cell.content.as_slice() else {
                panic!("expected [code, float], got {:?}", cell.content);
            };
            let node = float_node(float);
            assert_eq!(node.plain_data["identifier"], id);
            assert_plain_caption(node, "Caption");
            let [output] = slot_blocks(node, "content").as_slice() else {
                panic!("the float holds only the display output: {node:?}");
            };
            assert_eq!(classes(&plain_div(output).attr), ["cell-output-display"]);
        }
    }

    /// knitr labels the `.cell` of a table chunk (and of a subcaption
    /// chunk) itself; there must still be one float, with one identifier.
    #[test]
    fn engine_labelled_cell_is_split_with_or_without_the_wrapper() {
        let reg = RefTypeRegistry::builtin();
        let cell = |extra: Vec<Block>| {
            let mut content = vec![code("r", "kable(x)"), display(empty_table())];
            content.extend(extra);
            div_with("tbl-x", &["cell"], &[("tbl-pos", "t")], content)
        };
        for input in [
            cell(vec![para("Caption")]),
            sugared_wrapper("tbl-x", &[], cell(vec![])),
        ] {
            let out = run_transform(vec![input], &reg);
            let outer = plain_div(&out[0]);
            assert_eq!(outer.attr.0, "", "the float carries the identifier");
            assert!(matches!(outer.content[0], Block::CodeBlock(_)));
            let mut floats = Vec::new();
            collect_floats(&out, &mut floats);
            assert_eq!(floats.len(), 1, "{out:?}");
            assert_plain_caption(&floats[0], "Caption");
            assert!(!floats[0].attr.1.contains(&"cell".to_string()));
        }
    }

    #[test]
    fn attribute_caption_of_a_split_cell_is_consumed() {
        let reg = RefTypeRegistry::builtin();
        let cell = div_with(
            "tbl-x",
            &["cell"],
            &[("tbl-cap", "Cap"), ("tbl-subcap", "[]"), ("data-n", "1")],
            vec![display(empty_table())],
        );
        let out = run_transform(vec![cell], &reg);
        let cell = plain_div(&out[0]);
        let keys: Vec<_> = cell.attr.2.keys().map(String::as_str).collect();
        assert_eq!(keys, ["data-n"], "float options leave the cell");
        assert_plain_caption(float_node(&cell.content[0]), "Cap");
    }

    /// `column:` places the figure, not the code.
    #[test]
    fn column_class_of_a_split_cell_moves_to_the_float() {
        let reg = RefTypeRegistry::builtin();
        let cell = div_with(
            "",
            &["cell", "column-margin"],
            &[],
            vec![code("r", "plot(1)"), display(image_para())],
        );
        let out = run_transform(vec![sugared_wrapper("fig-m", &[], cell)], &reg);
        let cell = plain_div(&out[0]);
        assert_eq!(classes(&cell.attr), ["cell"]);
        assert_eq!(
            classes(&float_node(&cell.content[1]).attr),
            ["column-margin"]
        );
    }

    /// Two code blocks that end up side by side once the output between them
    /// is gone are one block, as in Quarto 1 (`coalesce_code_blocks`).
    #[test]
    fn code_blocks_left_adjacent_by_the_split_are_joined() {
        let reg = RefTypeRegistry::builtin();
        let cell = div_with(
            "",
            &["cell"],
            &[],
            vec![
                code("r", "a"),
                display(empty_table()),
                code("r", "b"),
                display(empty_table()),
            ],
        );
        let out = run_transform(vec![sugared_wrapper("tbl-x", &[], cell)], &reg);
        let [Block::CodeBlock(joined), float] = plain_div(&out[0]).content.as_slice() else {
            panic!("expected [code, float], got {out:?}");
        };
        assert_eq!(joined.text, "a\nb");
        assert_eq!(slot_blocks(float_node(float), "content").len(), 2);
    }

    /// Cells that are not split: a layout cell, a listing, a cell with no
    /// display output, and a cell the author put in a figure Div by hand.
    #[test]
    fn other_floats_keep_the_whole_cell() {
        let reg = RefTypeRegistry::builtin();
        let cell = |attrs: &[(&str, &str)], with_display: bool| {
            let mut content = vec![code("r", "plot(1)")];
            if with_display {
                content.push(display(image_para()));
            }
            div_with("", &["cell"], attrs, content)
        };
        let mut authored = sugared_wrapper("fig-a", &[], cell(&[], true));
        if let Block::Div(d) = &mut authored {
            d.attr_source.id = Some(si());
        }
        for input in [
            sugared_wrapper("fig-a", &[], cell(&[("layout-ncol", "2")], true)),
            sugared_wrapper("fig-a", &[("layout", "[[1]]")], cell(&[], true)),
            sugared_wrapper("lst-a", &[], cell(&[], true)),
            sugared_wrapper("fig-a", &[], cell(&[], false)),
            authored,
        ] {
            let out = run_transform(vec![input], &reg);
            let node = float_node(&out[0]);
            let [inner] = slot_blocks(node, "content").as_slice() else {
                panic!("expected the cell alone: {node:?}");
            };
            assert_eq!(classes(&plain_div(inner).attr), ["cell"]);
        }
    }
}
