/*
 * postprocess.rs
 * Copyright (c) 2025 Posit, PBC
 */

// =============================================================================
// Sugar/Desugar Transform Registry
// =============================================================================
//
// This module contains "desugar" transforms applied during QMD reading (postprocessing).
// Each transform has a corresponding "sugar" transform in writers/qmd.rs applied during
// writing. Any changes to these transforms must consider the incremental writer
// (writers::incremental), which relies on the safe-rewrite-boundary assumption.
//
// Two of the three transforms below, plus the implicit-figure conversion in
// `postprocess()`'s paragraph handler, are the *structural desugaring set*: shape
// rewrites that an author can also produce by constructing nodes, and that every
// non-reader AST entry point (lmd cell results, `pandoc.read(…, "json")`, pampa's
// `--from json`, document import) is promised. The per-node rewrites live in
// `pandoc::desugar` (`desugar_div`, `implicit_figure`) and are shared with this
// pass; the reusable traversal is `pandoc::desugar::desugar_blocks`. Everything
// else in `postprocess()` is concrete-syntax clean-up that only makes sense on
// reader output. See dev-docs/syntax-notes.md § Structural desugaring contract.
//
// Transform          | Read (desugar)                      | Write (sugar)                        | Sugared form uses
//                    |                                     |                                      | indentation boundaries?
// -------------------|-------------------------------------|--------------------------------------|------------------------
// list-table         | Div(.list-table) → Table            | Table → Div(.list-table) or pipe     | Yes (BulletList inside div)
//                    | transform_list_table_div()          | write_table() / write_list_table()   |
// -------------------|-------------------------------------|--------------------------------------|------------------------
// definition-list    | Div(.definition-list) →             | DefinitionList →                     | Yes (BulletList inside div)
//                    | DefinitionList                      | Div(.definition-list)                |
//                    | transform_definition_list_div()     | write_definitionlist()               |
// -------------------|-------------------------------------|--------------------------------------|------------------------
//
// INCREMENTAL WRITER COUPLING:
// Both transforms' sugared forms are always fully rewritten by the incremental writer
// (never incrementally spliced), so Option A reconciliation (post-desugared ASTs) is safe.
// If adding a new sugar/desugar transform, document whether the sugared form uses
// indentation boundaries. If it does NOT, evaluate whether Option A reconciliation can
// correctly splice the sugared form — it may require switching to Option B (pre-desugared
// reconciliation). See: claude-notes/plans/2026-02-07-incremental-writer.md
// =============================================================================

use crate::filter_context::FilterContext;
use crate::filters::{
    Filter, FilterReturn::FilterResult, FilterReturn::Unchanged, topdown_traverse,
};
use crate::pandoc::desugar::{desugar_div, implicit_figure};
use crate::pandoc::location::empty_source_info;
use crate::pandoc::treesitter_utils::pipe_table::has_cell_count_mismatch;
use crate::pandoc::{
    Attr, Block, Blocks, Caption, DefinitionList, Div, Inline, Inlines, Pandoc, Paragraph, Plain,
    Space, Span, Str, Superscript, is_empty_attr,
};
use crate::utils::autoid;
use crate::utils::diagnostic_collector::DiagnosticCollector;
use hashlink::LinkedHashMap;
use quarto_error_reporting::DiagnosticMessageBuilder;
use quarto_pandoc_types::AttrSourceInfo;
use quarto_pandoc_types::table::{
    Alignment, Cell, ColSpec, ColWidth, Row, Table, TableBody, TableFoot, TableHead,
};
use quarto_source_map::{By, FileId, SourceInfo};
use std::cell::RefCell;
use std::collections::HashSet;

/// Result of validating a list-table div
#[derive(Debug)]
pub enum ListTableValidation {
    /// Div is a valid list-table and can be transformed
    Valid,
    /// Div doesn't have 'list-table' class (not an error, just skip)
    NotListTable,
    /// Div has 'list-table' class but has invalid structure
    Invalid {
        reason: String,
        location: SourceInfo,
    },
}

/// Validate that a div has the structure required for a list-table.
///
/// Valid structure:
/// - Div must have the "list-table" or "list-table-body" class
/// - Div must contain at least one block, with the last block being a BulletList
/// - Blocks before the BulletList (if any) form the caption
/// - The outer BulletList represents rows
/// - Each row item must contain exactly one block which is a BulletList (the cells),
///   optionally preceded by a block holding only an empty Span (the row's
///   attributes; see [`row_attr_span`])
/// - Or the block is a table, which starts a new table body (GH #1334; see
///   [`is_table_body_row`]): a nested list-table div, itself valid and
///   without bodies of its own, or a Table. A body can't have a caption,
///   bodies of its own or a foot.
///
/// Returns:
/// - `Valid` if the div can be transformed to a Table
/// - `NotListTable` if the div doesn't have the list-table class
/// - `Invalid` with reason and location if the structure is malformed
pub(crate) fn validate_list_table_div(div: &Div) -> ListTableValidation {
    if !is_list_table_div(div) {
        return ListTableValidation::NotListTable;
    }
    match validate_list_table_structure(div, false) {
        Ok(()) => ListTableValidation::Valid,
        Err((reason, location)) => ListTableValidation::Invalid { reason, location },
    }
}

/// The class that makes a div a list-table.
const LIST_TABLE_CLASS: &str = "list-table";

/// A list-table whose `header-rows` defaults to 0. As a row of a
/// list-table it is one of the table's bodies; on its own it is a table
/// (pandoc-ext/list-table, GH #1334).
const LIST_TABLE_BODY_CLASS: &str = "list-table-body";

fn is_list_table_div(div: &Div) -> bool {
    div.attr
        .1
        .iter()
        .any(|c| c == LIST_TABLE_CLASS || c == LIST_TABLE_BODY_CLASS)
}

/// A list-table row that is itself a table starts a new table body
/// (pandoc-ext/list-table: "If a list row is a table […], its rows become
/// a new table body", GH #1334). The table is a nested list-table div or a
/// table the reader already built (a pipe or grid table).
fn is_table_body_row(block: &Block) -> bool {
    match block {
        Block::Table(_) => true,
        Block::Div(div) => is_list_table_div(div),
        _ => false,
    }
}

/// Split a list-table row into its row-attribute block (GH #1336), if it
/// has one, and the rest: the cell list, or a table body.
fn split_row_attr(row_blocks: &[Block]) -> (Option<&Block>, &[Block]) {
    match row_blocks {
        [first, rest @ ..] if !rest.is_empty() && row_attr_span(first).is_some() => {
            (Some(first), rest)
        }
        _ => (None, row_blocks),
    }
}

/// A non-negative count attribute of a list-table div (`header-rows`,
/// `header-cols`, `footer-rows`), if it is set and parses.
fn list_table_count(div: &Div, key: &str) -> Option<usize> {
    div.attr.2.get(key).and_then(|v| v.parse().ok())
}

/// The structure check of [`validate_list_table_div`]. `nested` is set
/// for a list-table that is a body of another one, which can't have
/// bodies of its own.
fn validate_list_table_structure(div: &Div, nested: bool) -> Result<(), (String, SourceInfo)> {
    // Must contain at least one block
    if div.content.is_empty() {
        return Err((
            "list-table div must contain at least one bullet list".to_string(),
            div.source_info.clone(),
        ));
    }

    // Last block must be a BulletList (the rows)
    let last_block = div.content.last().unwrap();
    let Block::BulletList(rows_list) = last_block else {
        return Err((
            "list-table div's last block must be a bullet list (the rows)".to_string(),
            last_block.source_info().clone(),
        ));
    };

    // Each row item must contain exactly one block: a BulletList (the
    // cells) or a table (a new body).
    for (row_idx, row_blocks) in rows_list.content.iter().enumerate() {
        let row = row_idx + 1;
        // A leading row-attribute span is not part of the cells (GH #1336).
        let (_, row_blocks) = split_row_attr(row_blocks);
        // Each row should have exactly one block
        if row_blocks.len() != 1 {
            let location = if row_blocks.is_empty() {
                rows_list.source_info.clone()
            } else {
                row_blocks[0].source_info().clone()
            };
            return Err((
                format!(
                    "row {} in list-table must contain exactly one bullet list (the cells) or one table (a table body), found {} blocks",
                    row,
                    row_blocks.len()
                ),
                location,
            ));
        }

        let block = &row_blocks[0];
        if is_table_body_row(block) {
            if nested {
                return Err((
                    format!(
                        "row {} is a table inside a table body; table bodies can't contain other table bodies",
                        row
                    ),
                    block.source_info().clone(),
                ));
            }
            validate_table_body_row(block, row)?;
            continue;
        }

        // Otherwise the block must be a BulletList (the cells)
        let Block::BulletList(_cells_list) = block else {
            return Err((
                format!(
                    "row {} in list-table must contain a bullet list of cells, or a table",
                    row
                ),
                block.source_info().clone(),
            ));
        };
    }

    Ok(())
}

/// Check a list-table row that is a table body. As in
/// pandoc-ext/list-table, a body can't have a caption or bodies of its
/// own; it can't have a foot either, since only the table has one.
fn validate_table_body_row(block: &Block, row: usize) -> Result<(), (String, SourceInfo)> {
    let caption_error = |location: SourceInfo| {
        Err((
            format!(
                "the table body in row {} has a caption; table bodies can't have captions",
                row
            ),
            location,
        ))
    };
    let foot_error = |location: SourceInfo| {
        Err((
            format!(
                "the table body in row {} has foot rows; only the whole table can have a foot",
                row
            ),
            location,
        ))
    };
    match block {
        Block::Div(div) => {
            validate_list_table_structure(div, true)?;
            if div.content.len() > 1 {
                return caption_error(div.content[0].source_info().clone());
            }
            if list_table_count(div, "footer-rows").unwrap_or(0) > 0 {
                return foot_error(div.source_info.clone());
            }
        }
        Block::Table(table) => {
            let has_caption = table.caption.long.as_ref().is_some_and(|b| !b.is_empty())
                || table.caption.short.as_ref().is_some_and(|i| !i.is_empty());
            if has_caption {
                return caption_error(table.source_info.clone());
            }
            if table.bodies.len() > 1 {
                return Err((
                    format!(
                        "the table in row {} has several bodies; table bodies can't contain other table bodies",
                        row
                    ),
                    table.source_info.clone(),
                ));
            }
            if !table.foot.rows.is_empty() {
                return foot_error(table.source_info.clone());
            }
        }
        _ => unreachable!("checked by is_table_body_row"),
    }
    Ok(())
}

/// An option on a list-table's table body that has no effect (GH
/// #1334): a row-attribute span before the body, or `aligns`/`widths` on
/// a nested list-table, since columns belong to the whole table.
pub(crate) struct IgnoredTableBodyOption {
    pub location: SourceInfo,
    pub problem: String,
    pub hint: String,
}

/// Find the [`IgnoredTableBodyOption`]s of a valid list-table div.
pub(crate) fn find_ignored_table_body_options(div: &Div) -> Vec<IgnoredTableBodyOption> {
    let mut found = Vec::new();
    let Some(Block::BulletList(rows)) = div.content.last() else {
        return found;
    };
    for row_blocks in &rows.content {
        let (attr_block, rest) = split_row_attr(row_blocks);
        let [body] = rest else { continue };
        if !is_table_body_row(body) {
            continue;
        }
        if let Some(attr_block) = attr_block {
            found.push(IgnoredTableBodyOption {
                location: attr_block.source_info().clone(),
                problem: "This row is a table body, so the attributes before it are ignored."
                    .to_string(),
                hint: "Put the attributes on the table body: `::: {.list-table-body ...}`?"
                    .to_string(),
            });
        }
        let Block::Div(body_div) = body else { continue };
        for (idx, (key, _)) in body_div.attr.2.iter().enumerate() {
            if key != "aligns" && key != "widths" {
                continue;
            }
            let location = body_div
                .attr_source
                .attributes
                .get(idx)
                .and_then(|(k, _)| k.clone())
                .unwrap_or_else(|| body_div.source_info.clone());
            found.push(IgnoredTableBodyOption {
                location,
                problem: format!(
                    "`{key}` on a table body is ignored: columns belong to the whole table."
                ),
                hint: format!("Set `{key}` on the outer `.list-table` div?"),
            });
        }
    }
    found
}

/// The row-attribute span of a list-table row, if `block` is one.
///
/// pandoc-ext/list-table: "If the first block element of a table row
/// contains (only) an empty Span, it is removed and its attributes are
/// transferred to the table row." (GH #1336)
fn row_attr_span(block: &Block) -> Option<&Span> {
    let inlines = match block {
        Block::Plain(plain) => &plain.content,
        Block::Paragraph(para) => &para.content,
        _ => return None,
    };
    match inlines.as_slice() {
        [Inline::Span(span)] if span.content.is_empty() => Some(span),
        _ => None,
    }
}

/// Parse alignment string ("l,c,r,d") into a vector of Alignment
fn parse_alignments(aligns_str: &str) -> Vec<Alignment> {
    aligns_str
        .split(',')
        .map(|s| match s.trim() {
            "l" => Alignment::Left,
            "c" => Alignment::Center,
            "r" => Alignment::Right,
            _ => Alignment::Default,
        })
        .collect()
}

/// Parse widths string ("1,2,1") into a vector of ColWidth
fn parse_widths(widths_str: &str) -> Vec<ColWidth> {
    widths_str
        .split(',')
        .map(|s| {
            if let Ok(ratio) = s.trim().parse::<f64>() {
                if ratio > 0.0 {
                    // Widths in list-table are ratios; we'll normalize them later
                    ColWidth::Percentage(ratio)
                } else {
                    ColWidth::Default
                }
            } else {
                ColWidth::Default
            }
        })
        .collect()
}

/// Parse alignment character to Alignment
fn char_to_alignment(c: &str) -> Alignment {
    match c {
        "l" => Alignment::Left,
        "c" => Alignment::Center,
        "r" => Alignment::Right,
        _ => Alignment::Default,
    }
}

/// Cell attributes extracted from an empty span at the start of a cell
struct CellAttrs {
    colspan: usize,
    rowspan: usize,
    alignment: Alignment,
    /// The span's id, classes and other key-value pairs, which go on the
    /// cell's own attr (bd-ujmhufrf), as pandoc-ext/list-table does: "its
    /// attributes are transferred to the cell". `colspan`, `rowspan` and
    /// `align` are consumed into the fields above instead.
    attr: Attr,
    attr_source: AttrSourceInfo,
}

/// Extract cell attributes from the first inline of the first block if it's an empty span.
/// Returns the extracted attributes and mutates the blocks to remove the attribute span.
fn extract_cell_attrs(blocks: &mut Blocks) -> CellAttrs {
    let mut attrs = CellAttrs {
        colspan: 1,
        rowspan: 1,
        alignment: Alignment::Default,
        attr: empty_table_attr(),
        attr_source: empty_attr_source(),
    };

    let content = match blocks.first_mut() {
        Some(Block::Plain(plain)) => &mut plain.content,
        Some(Block::Paragraph(para)) => &mut para.content,
        _ => return attrs,
    };
    if !matches!(content.first(), Some(Inline::Span(span)) if span.content.is_empty()) {
        return attrs;
    }
    let Inline::Span(span) = content.remove(0) else {
        unreachable!("checked above");
    };
    // Also remove any leading space that might follow the span
    if let Some(Inline::Space(_)) = content.first() {
        content.remove(0);
    }

    // Split the span's kvs into the reserved ones and the ones the cell
    // keeps, filtering the source sidecar in step so it stays positionally
    // aligned with the attr (a short sidecar is padded with `None`).
    let (id, classes, kvs) = span.attr.into_tuple();
    let source = span.attr_source.into_parts();
    let kv_sources = source
        .attributes
        .into_iter()
        .chain(std::iter::repeat((None, None)));
    let mut cell_kvs: LinkedHashMap<String, String> = LinkedHashMap::new();
    let mut cell_kv_sources = Vec::new();
    for ((key, value), kv_source) in kvs.into_iter().zip(kv_sources) {
        match key.as_str() {
            "colspan" => {
                if let Ok(v) = value.parse::<usize>() {
                    attrs.colspan = v.max(1);
                }
            }
            "rowspan" => {
                if let Ok(v) = value.parse::<usize>() {
                    attrs.rowspan = v.max(1);
                }
            }
            "align" => {
                attrs.alignment = char_to_alignment(&value);
            }
            _ => {
                cell_kvs.insert(key, value);
                cell_kv_sources.push(kv_source);
            }
        }
    }
    let class_sources: Vec<Option<SourceInfo>> = source
        .classes
        .into_iter()
        .chain(std::iter::repeat(None))
        .take(classes.len())
        .collect();
    attrs.attr = (id, classes, cell_kvs).into();
    attrs.attr_source = AttrSourceInfo::new(source.id, class_sources, cell_kv_sources);
    attrs
}

/// A list-table cell that starts with a *non-empty* span carrying
/// `colspan`/`rowspan` (`[text]{colspan=2}`). `extract_cell_attrs` only
/// reads an empty span (`[]{colspan=2} text`), so the attributes stay on
/// an ordinary span and the cell is not merged (GH #1338).
pub(crate) struct MisplacedCellSpanAttrs {
    /// The span's location.
    pub location: SourceInfo,
    /// The span's `colspan`/`rowspan` attributes, as `key=value` pairs.
    pub attrs: String,
    /// The span's content as plain text.
    pub text: String,
}

/// Find the cells of a valid list-table div that hit
/// [`MisplacedCellSpanAttrs`], including in its table bodies (GH #1334),
/// which the table's own transform consumes. List-tables inside cells are
/// not searched; the desugaring traversal reaches them on its own.
pub(crate) fn find_misplaced_cell_span_attrs(div: &Div) -> Vec<MisplacedCellSpanAttrs> {
    let mut found = Vec::new();
    collect_misplaced_cell_span_attrs(div, &mut found);
    found
}

fn collect_misplaced_cell_span_attrs(div: &Div, found: &mut Vec<MisplacedCellSpanAttrs>) {
    let Some(Block::BulletList(rows)) = div.content.last() else {
        return;
    };
    let mut cells: Vec<&Blocks> = Vec::new();
    for row in &rows.content {
        match split_row_attr(row).1 {
            [Block::BulletList(row_cells)] => cells.extend(row_cells.content.iter()),
            [Block::Div(body)] if is_list_table_div(body) => {
                collect_misplaced_cell_span_attrs(body, found)
            }
            _ => {}
        }
    }
    for cell in cells {
        let first_inline = match cell.first() {
            Some(Block::Plain(plain)) => plain.content.first(),
            Some(Block::Paragraph(para)) => para.content.first(),
            _ => None,
        };
        let Some(Inline::Span(span)) = first_inline else {
            continue;
        };
        if span.content.is_empty() {
            continue;
        }
        let attrs: Vec<String> = span
            .attr
            .2
            .iter()
            .filter(|(k, _)| k.as_str() == "colspan" || k.as_str() == "rowspan")
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        if attrs.is_empty() {
            continue;
        }
        found.push(MisplacedCellSpanAttrs {
            location: span.source_info.clone(),
            attrs: attrs.join(" "),
            text: quarto_pandoc_types::config_value::inlines_to_plain_text(&span.content),
        });
    }
}

/// Create an empty Attr
fn empty_table_attr() -> Attr {
    (String::new(), Vec::new(), LinkedHashMap::new()).into()
}

/// Compute a tight hull `SourceInfo` spanning from `first.start` to `last.end`.
///
/// Used for list-table cell source_info when a cell has multiple content
/// blocks (the cell must contain all its children — P4 tiling / containment
/// check (b)), and for caption-extended table spans in `section.rs` /
/// `pipe_table.rs` (bd-t3enk8gq).
///
/// How it fuses two spans: same-file check via `root_file_id`, file-absolute
/// offsets via `preimage_in` (raw `start_offset()`/`end_offset()` are
/// parent-relative for Substrings and the sentinel 0 for Concat/Generated,
/// so they are never the right read here), and a lossless `combine()`
/// fallback when the inputs don't share a file or don't both resolve.
///
/// **This is not the sanctioned way to build a hull, and the `Original` it
/// returns is not a byte-identity claim.** An earlier revision of this
/// comment called it "the only correct way to fuse two spans into one
/// `Original`". That is false under the provenance audit's accessor rule
/// (`claude-notes/research/2026-08-21-provenance-audit-findings.md` § 1),
/// which reads: file id → `root_file_id()`; positions → `map_offset`; **a
/// hull → the `map_offset(0)` / `map_offset(length())` pair; never
/// `preimage_in` for a hull.** Corrected 2026-08-23 (Plan 3 Phase 2,
/// `bd-mxa44voa`) — the same retraction Phase 1 had to make at
/// `writers/incremental.rs`. Migrating the three sites onto the `map_offset`
/// pair is `bd-ostgyku0`; it is a behaviour change with snapshot risk, which
/// is why a comments-only phase corrected the claim and left the code.
///
/// # Drift amplifier — an ordering constraint, not a bug
///
/// (Provenance audit, `claude-notes/research/2026-08-21-provenance-audit-findings.md`
/// § 4. Two sibling sites carry the same note: `contiguous_hull_for_run` and
/// `math_with_attr_span_source_info`.)
///
/// > Drift amplifiers collapse `preimage_in()` results into a flat
/// > `SourceInfo::original`, freezing any upstream drift and discarding the
/// > provenance chain. An ordering constraint, not a bug: fix producers before
/// > these consumers or the fix silently does not reach the output.
///
/// Mechanically: the two numbers `preimage_in` reports are baked into a fresh
/// `Original` and the inputs' chains are dropped. Whatever offsets the
/// producers were carrying at that moment become the answer, with nothing left
/// downstream to say where they came from or that they were ever derived. A
/// producer whose offsets drift therefore yields a *confidently wrong* flat
/// range here rather than a traceable one, and no consumer-side change can
/// recover what the flattening already discarded. So: **when a producer's
/// provenance is fixed, verify the fix upstream of this call** — this
/// function's output cannot distinguish a corrected producer from an
/// uncorrected one.
///
/// The tension to keep in view: `preimage_in` on a `Concat` supplies an
/// **offset claim, not a byte-identity claim**
/// (`quarto-source-map-0.1.3/src/source_info.rs:410-457` — "a `Some(hull)`
/// licenses *locating* … it does not license *copying*"), while the
/// `Original` this returns reads downstream as both. § 4 triages the site as
/// safe by shape; that verdict is about the inputs this function is reached
/// with today, not a property of the flattening. Since 0.1.2 `preimage_in`
/// also *refuses* for a `Substring` over a `Concat`, so those inputs silently
/// take the coarse `combine()` fallback where the `map_offset` pair would
/// have produced a tight hull — the other half of what `bd-ostgyku0` fixes.
pub(crate) fn hull_source_infos(first: &SourceInfo, last: &SourceInfo) -> SourceInfo {
    let fid = first.root_file_id();
    let last_fid = last.root_file_id();
    match (fid, last_fid) {
        (Some(f1), Some(f2)) if f1 == f2 => {
            let start = first.preimage_in(f1).map(|r| r.start);
            let end = last.preimage_in(f2).map(|r| r.end);
            match (start, end) {
                (Some(s), Some(e)) => SourceInfo::original(f1, s, e),
                _ => first.combine(last),
            }
        }
        _ => first.combine(last),
    }
}

/// Create an empty AttrSourceInfo
fn empty_attr_source() -> AttrSourceInfo {
    AttrSourceInfo::empty()
}

/// The attr sidecar for an inline editorial mark lowered to a Span: the
/// mark's `quarto-*` class is prepended to the user's classes, so a `None`
/// source is prepended to keep `classes` aligned with `attr.1` (the
/// marker bytes are not available here). The user's own id/class/kv
/// sources are kept.
fn with_synthesized_leading_class(mut attr_source: AttrSourceInfo) -> AttrSourceInfo {
    attr_source.classes.insert(0, None);
    attr_source
}

/// Transform a valid list-table div into a Table block.
///
/// PRECONDITION: div must pass validate_list_table_div() check with Valid result.
pub(crate) fn transform_list_table_div(div: Div) -> Block {
    Block::Table(Box::new(build_list_table(div)))
}

/// A table body as [`build_list_table`] collects it, before `header-rows`
/// and `footer-rows` take their rows off the first and last body.
struct PendingBody {
    attr: Attr,
    attr_source: AttrSourceInfo,
    /// The body's own `header-cols`; `None` takes the table's.
    rowhead_columns: Option<usize>,
    /// Intermediate head rows (`TableBody.head`).
    head: Vec<Row>,
    rows: Vec<Row>,
    /// The nested table this body came from; `None` for the rows before
    /// the first nested table, which use the table's own source.
    source_info: Option<SourceInfo>,
}

impl PendingBody {
    fn rows_before_first_nested_table() -> Self {
        PendingBody {
            attr: empty_table_attr(),
            attr_source: empty_attr_source(),
            rowhead_columns: None,
            head: Vec::new(),
            rows: Vec::new(),
            source_info: None,
        }
    }

    /// The body that a list-table row holding a table starts (GH #1334).
    /// Its attributes are the nested table's. Its intermediate head is
    /// the nested table's head, which pandoc-ext/list-table drops instead;
    /// for a nested `.list-table-body` that is its `header-rows` (default
    /// 0), for a pipe table its header row.
    fn from_nested_table(block: Block) -> Self {
        match block {
            Block::Div(div) => {
                let rowhead_columns = list_table_count(&div, "header-cols");
                let source_info = div.source_info.clone();
                let table = build_list_table(*div);
                PendingBody {
                    attr: table.attr,
                    attr_source: table.attr_source,
                    rowhead_columns,
                    head: table.head.rows,
                    rows: table.bodies.into_iter().flat_map(|b| b.body).collect(),
                    source_info: Some(source_info),
                }
            }
            Block::Table(table) => {
                let table = *table;
                let mut head = table.head.rows;
                let mut rows = Vec::new();
                for body in table.bodies {
                    head.extend(body.head);
                    rows.extend(body.body);
                }
                PendingBody {
                    attr: table.attr,
                    attr_source: table.attr_source,
                    rowhead_columns: None,
                    head,
                    rows,
                    source_info: Some(table.source_info),
                }
            }
            _ => unreachable!("checked by is_table_body_row"),
        }
    }
}

/// Build the Table of a valid list-table div.
fn build_list_table(div: Div) -> Table {
    let source_info = div.source_info.clone();

    // bd-fyb4z: default `header-rows` to 1 (not 0) so a bare list-table
    // promotes its first row to `<thead>`, matching Quarto 1. Explicit
    // `header-rows="0"` opts back into the no-header behavior. A
    // `.list-table-body` defaults to 0, as in pandoc-ext/list-table
    // (GH #1334).
    let default_header_rows = if div.attr.1.iter().any(|c| c == LIST_TABLE_CLASS) {
        1
    } else {
        0
    };
    let header_rows = list_table_count(&div, "header-rows").unwrap_or(default_header_rows);

    // GH #1335: `header-cols` (default 0) makes the first N columns of
    // the body row heads, as in pandoc-ext/list-table. Unlike there, it
    // applies to every body, not just the first (GH #1334); a nested
    // body can set its own.
    let header_cols = list_table_count(&div, "header-cols").unwrap_or(0);

    // bd-j3azqw1a: `footer-rows` (default 0, a q2 extension; the
    // pandoc-ext/list-table filter has none) makes the last N rows the
    // table foot.
    let footer_rows = list_table_count(&div, "footer-rows").unwrap_or(0);

    let aligns_str = div.attr.2.get("aligns").map(|v| v.as_str());
    let widths_str = div.attr.2.get("widths").map(|v| v.as_str());

    // Build table attr from div attr, excluding list-table specific
    // attributes. The AttrSourceInfo sidecar is filtered in step so its
    // `classes`/`attributes` stay positionally aligned with the attr
    // (bd-nq3ed2im); a short or empty sidecar is padded with `None`.
    let table_id = div.attr.0.clone();
    let class_sources = div
        .attr_source
        .classes
        .iter()
        .cloned()
        .chain(std::iter::repeat(None));
    let (table_classes, table_class_sources): (Vec<String>, Vec<Option<SourceInfo>>) = div
        .attr
        .1
        .iter()
        .cloned()
        .zip(class_sources)
        .filter(|(c, _)| c != LIST_TABLE_CLASS && c != LIST_TABLE_BODY_CLASS)
        .unzip();
    let kv_sources = div
        .attr_source
        .attributes
        .iter()
        .cloned()
        .chain(std::iter::repeat((None, None)));
    let mut table_kvs: LinkedHashMap<String, String> = LinkedHashMap::new();
    let mut table_kv_sources = Vec::new();
    for ((k, v), kv_source) in div.attr.2.iter().zip(kv_sources) {
        if !matches!(
            k.as_str(),
            "header-rows" | "header-cols" | "footer-rows" | "aligns" | "widths"
        ) {
            table_kvs.insert(k.clone(), v.clone());
            table_kv_sources.push(kv_source);
        }
    }
    let table_attr = (table_id, table_classes, table_kvs);
    let table_attr_source = AttrSourceInfo::new(
        div.attr_source.id.clone(),
        table_class_sources,
        table_kv_sources,
    );

    // Split content: caption blocks vs the rows BulletList
    let mut content = div.content;
    let rows_bullet_list = content.pop().unwrap(); // Last block is the BulletList (validated)
    let caption_blocks = content; // Everything else is caption

    // Build caption
    let caption = if caption_blocks.is_empty() {
        Caption {
            short: None,
            long: None,
            source_info: empty_source_info(),
        }
    } else {
        Caption {
            short: None,
            long: Some(caption_blocks),
            source_info: source_info.clone(),
        }
    };

    // Extract the rows from the outer BulletList
    let Block::BulletList(outer_list) = rows_bullet_list else {
        panic!("Expected BulletList after validation");
    };

    // Process each row. A row that is a table starts a new body (GH
    // #1334); as in pandoc-ext/list-table, the rows after it join that
    // body.
    let mut bodies: Vec<PendingBody> = vec![PendingBody::rows_before_first_nested_table()];

    for row_blocks in outer_list.content {
        // Each row is a BulletList of cells or a table, optionally
        // preceded by a row-attribute span (validated)
        let mut row_blocks = row_blocks.into_iter();
        let mut first = row_blocks.next().unwrap();
        let mut row_attr_block = None;
        if row_attr_span(&first).is_some()
            && let Some(next) = row_blocks.next()
        {
            row_attr_block = Some(std::mem::replace(&mut first, next));
        }

        if is_table_body_row(&first) {
            // A row-attribute span before a body is ignored (it warns,
            // see `find_ignored_table_body_options`), as in
            // pandoc-ext/list-table. The nested table replaces the
            // current body only if that is the still-empty body before
            // the first nested table.
            let current = bodies.last().unwrap();
            let nested = PendingBody::from_nested_table(first);
            if current.source_info.is_none() && current.rows.is_empty() {
                *bodies.last_mut().unwrap() = nested;
            } else {
                bodies.push(nested);
            }
            continue;
        }

        let (row_attr, row_attr_source, attr_block_source) = match row_attr_block {
            Some(block) => {
                let Some(span) = row_attr_span(&block) else {
                    unreachable!("checked above");
                };
                (
                    span.attr.clone(),
                    span.attr_source.clone(),
                    Some(block.source_info().clone()),
                )
            }
            None => (empty_table_attr(), empty_attr_source(), None),
        };
        let Block::BulletList(cells_list) = first else {
            panic!("Expected BulletList for cells after validation");
        };

        // A row with an attribute span must contain the span's attr
        // sources too (containment check b), so hull it with the cells.
        let row_source_info = match &attr_block_source {
            Some(span_source) => hull_source_infos(span_source, &cells_list.source_info),
            None => cells_list.source_info.clone(),
        };
        let mut cells: Vec<Cell> = Vec::new();

        for mut cell_blocks in cells_list.content {
            // Extract cell attributes from empty span if present
            let cell_attrs = extract_cell_attrs(&mut cell_blocks);

            let cell_source_info = if cell_blocks.is_empty() {
                cells_list.source_info.clone()
            } else {
                // Hull from first block start to last block end: a cell with
                // multiple blocks must contain all of them (containment check b).
                hull_source_infos(
                    cell_blocks.first().unwrap().source_info(),
                    cell_blocks.last().unwrap().source_info(),
                )
            };

            cells.push(Cell {
                attr: cell_attrs.attr,
                alignment: cell_attrs.alignment,
                row_span: cell_attrs.rowspan,
                col_span: cell_attrs.colspan,
                content: cell_blocks,
                source_info: cell_source_info,
                attr_source: cell_attrs.attr_source,
            });
        }

        bodies.last_mut().unwrap().rows.push(Row {
            attr: row_attr,
            cells,
            source_info: row_source_info,
            attr_source: row_attr_source,
        });
    }

    // Track max columns (accounting for colspan)
    let num_cols: usize = bodies
        .iter()
        .flat_map(|b| b.head.iter().chain(b.rows.iter()))
        .map(|row| row.cells.iter().map(|c| c.col_span).sum())
        .max()
        .unwrap_or(0);

    // Build colspec from aligns and widths
    let alignments = aligns_str.map(parse_alignments).unwrap_or_default();
    let widths = widths_str.map(parse_widths).unwrap_or_default();

    // Normalize widths to percentages that sum to 1.0
    let normalized_widths: Vec<ColWidth> = if widths.is_empty() {
        vec![ColWidth::Default; num_cols]
    } else {
        let total: f64 = widths
            .iter()
            .map(|w| match w {
                ColWidth::Percentage(p) => *p,
                ColWidth::Default => 1.0,
            })
            .sum();

        widths
            .iter()
            .map(|w| match w {
                ColWidth::Percentage(p) if total > 0.0 => ColWidth::Percentage(*p / total),
                _ => ColWidth::Default,
            })
            .collect()
    };

    // Build colspec (alignment, width) pairs
    let colspec: Vec<ColSpec> = (0..num_cols)
        .map(|i| {
            let align = alignments.get(i).cloned().unwrap_or(Alignment::Default);
            let width = normalized_widths
                .get(i)
                .cloned()
                .unwrap_or(ColWidth::Default);
            (align, width)
        })
        .collect();

    // The head rows come off the front of the first body, as in
    // pandoc-ext/list-table. A count larger than the rows there means no
    // head.
    let first_rows = &mut bodies.first_mut().unwrap().rows;
    let head_rows = if header_rows > 0 && header_rows <= first_rows.len() {
        first_rows.drain(..header_rows).collect()
    } else {
        Vec::new()
    };

    // The foot rows come off the end of the last body. As with
    // `header-rows`, a count larger than the rows left means no foot.
    let last_rows = &mut bodies.last_mut().unwrap().rows;
    let foot_rows = if footer_rows > 0 && footer_rows <= last_rows.len() {
        let split = last_rows.len() - footer_rows;
        last_rows.split_off(split)
    } else {
        Vec::new()
    };

    // Build TableHead
    let head = TableHead {
        attr: empty_table_attr(),
        rows: head_rows,
        source_info: source_info.clone(),
        attr_source: empty_attr_source(),
    };

    // A body left with no rows is dropped, as in pandoc-ext/list-table.
    let bodies = bodies
        .into_iter()
        .filter(|b| !b.head.is_empty() || !b.rows.is_empty())
        .map(|b| TableBody {
            attr: b.attr,
            rowhead_columns: b.rowhead_columns.unwrap_or(header_cols),
            head: b.head,
            body: b.rows,
            source_info: b.source_info.unwrap_or_else(|| source_info.clone()),
            attr_source: b.attr_source,
        })
        .collect();

    let foot = TableFoot {
        attr: empty_table_attr(),
        rows: foot_rows,
        source_info: source_info.clone(),
        attr_source: empty_attr_source(),
    };

    Table {
        attr: table_attr.into(),
        caption,
        colspec,
        head,
        bodies,
        foot,
        source_info,
        attr_source: table_attr_source,
    }
}

/// Pop a trailing `Inline::Attr` off a table caption's inlines and merge it
/// into the table's own attr: kvs override, classes append (deduplicated),
/// and the id is used only if the table has none. Returns the caption
/// inlines without the attribute (and without the space before it).
fn take_caption_attr(
    table: &mut quarto_pandoc_types::table::Table,
    mut content: Inlines,
) -> Inlines {
    if !matches!(content.last(), Some(Inline::Attr(_))) {
        return content;
    }
    let Some(Inline::Attr(inline_attr)) = content.pop() else {
        unreachable!("checked above");
    };
    let content = trim_inlines(content).0;
    let (id, classes, kvs) = inline_attr.attr.into_tuple();
    let source = inline_attr.attr_source.into_parts();

    // Pad the source vectors so a short (or empty) AttrSourceInfo never
    // drops a value; a missing source is just `None`.
    let kv_sources = source
        .attributes
        .into_iter()
        .chain(std::iter::repeat((None, None)));
    for ((key, value), kv_source) in kvs.into_iter().zip(kv_sources) {
        table.attr.2.insert(key, value);
        table.attr_source.attributes.push(kv_source);
    }
    let class_sources = source.classes.into_iter().chain(std::iter::repeat(None));
    for (class, class_source) in classes.into_iter().zip(class_sources) {
        if !table.attr.1.contains(&class) {
            table.attr.1.push(class);
            table.attr_source.classes.push(class_source);
        }
    }
    if table.attr.0.is_empty() && !id.is_empty() {
        table.attr.0 = id;
        if table.attr_source.id.is_none() {
            table.attr_source.id = source.id;
        }
    }
    content
}

/// Trim leading and trailing spaces from inlines
pub fn trim_inlines(inlines: Inlines) -> (Inlines, bool) {
    let mut result: Inlines = Vec::new();
    let mut at_start = true;
    let mut space_run: Inlines = Vec::new();
    let mut changed = false;
    for inline in inlines {
        match &inline {
            Inline::Space(_) if at_start => {
                // skip leading spaces
                changed = true;
            }
            Inline::Space(_) => {
                // collect spaces
                space_run.push(inline);
            }
            _ => {
                result.append(&mut space_run);
                result.push(inline);
                at_start = false;
            }
        }
    }
    if !space_run.is_empty() {
        changed = true;
    }
    (result, changed)
}

/// Convert trailing LineBreak to literal backslash for CommonMark compatibility.
///
/// Per CommonMark spec (lines 9362-9391), hard line breaks do NOT work at the end
/// of a block element. A backslash at the end of a paragraph or header should
/// produce a literal "\", not a LineBreak.
///
/// Example: `foo\` at end of paragraph → `<p>foo\</p>` (literal backslash)
///
/// Returns true if a conversion was made.
pub fn convert_trailing_linebreak_to_str(inlines: &mut Inlines) -> bool {
    if let Some(Inline::LineBreak(lb)) = inlines.last() {
        let source_info = lb.source_info.clone();
        inlines.pop();
        inlines.push(Inline::Str(Str {
            text: "\\".to_string(),
            source_info,
        }));
        true
    } else {
        false
    }
}

/// List of known abbreviations
const ABBREVIATIONS: &[&str] = &[
    "Mr.", "Mrs.", "Ms.", "Capt.", "Dr.", "Prof.", "Gen.", "Gov.", "e.g.", "i.e.", "Sgt.", "St.",
    "vol.", "vs.", "Sen.", "Rep.", "Pres.", "Hon.", "Rev.", "Ph.D.", "M.D.", "M.A.", "p.", "pp.",
    "ch.", "chap.", "sec.", "cf.", "cp.",
];

/// Check if a text string is a known abbreviation
fn is_abbreviation(text: &str) -> bool {
    ABBREVIATIONS.contains(&text)
}

/// Check if text ends with an abbreviation AND has a valid word boundary before it
/// A valid boundary means the abbreviation is either at the start of the string,
/// or preceded by a non-alphanumeric character (punctuation is OK, letters/digits are not)
fn has_valid_abbrev_boundary(text: &str, abbrev: &str) -> bool {
    if !text.ends_with(abbrev) {
        return false;
    }

    // Check if there's a valid word boundary before the abbreviation
    if text.len() == abbrev.len() {
        return true; // abbreviation is the entire string
    }

    // Get the prefix before the abbreviation
    let prefix = &text[..text.len() - abbrev.len()];

    // Check the last character of the prefix - must not be alphanumeric
    if let Some(last_char) = prefix.chars().last() {
        !last_char.is_alphanumeric()
    } else {
        true
    }
}

/// Check if a text string ends with a known abbreviation
fn ends_with_abbreviation(text: &str) -> bool {
    // Every entry in ABBREVIATIONS ends with '.', so this cheap check
    // rules out almost every Str before the per-abbreviation scan.
    text.ends_with('.')
        && ABBREVIATIONS
            .iter()
            .any(|abbrev| has_valid_abbrev_boundary(text, abbrev))
}

/// Coalesce Str nodes that end with abbreviations with following words
/// This matches Pandoc's behavior of keeping abbreviations with the next word
/// Compute a contiguous `SourceInfo` hull for a run of merged inlines.
///
/// `run` is the complete slice of consumed inlines (e.g. `inlines[i..j]`,
/// including the starting Str and any intermediate Space/Str nodes). Each
/// element's `source_info` is resolved via `resolve_byte_range()`; if all
/// elements resolve to the same file AND consecutive ranges are byte-adjacent
/// (`ranges[k].end == ranges[k+1].start`), the function returns a single tight
/// `Original` range covering the whole run.
///
/// Falls back to `run[0].source_info().combine(run.last().source_info())` when
/// the source-contiguity check fails (e.g. inlines from different files or with
/// non-adjacent ranges — in those cases the Concat behavior is correct).
///
/// Safety guard (R2, Plan 7g Phase 4b): the contiguity check ensures the hull
/// never swallows bytes that belong to other nodes.
///
/// # Drift amplifier — an ordering constraint, not a bug
///
/// Same constraint as [`hull_source_infos`], which carries the full note
/// (provenance audit § 4): the flat `Original` returned on the contiguous
/// path freezes whatever offsets the run's producers reported and discards
/// their provenance chains. Fix producers before this consumer, and verify a
/// producer's provenance fix upstream of this call — the hull returned here
/// cannot distinguish a corrected producer from an uncorrected one.
///
/// Building the hull from `preimage_in` rather than the
/// `map_offset(0)`/`map_offset(length())` pair is off the accessor rule
/// (findings § 1); see [`hull_source_infos`] for why that is latent here.
/// Migration: `bd-ostgyku0`.
fn contiguous_hull_for_run(run: &[Inline]) -> SourceInfo {
    if run.is_empty() {
        return SourceInfo::generated(By::tree_sitter_postprocess());
    }
    if run.len() == 1 {
        return run[0].source_info().clone();
    }
    // Use root_file_id() from the first element to get a target FileId, then
    // resolve each element with preimage_in(fid). Unlike resolve_byte_range(),
    // preimage_in() handles contiguous Concat correctly (returns Some(hull)).
    let Some(fid) = run[0].source_info().root_file_id() else {
        return run[0]
            .source_info()
            .combine(run.last().unwrap().source_info());
    };
    let ranges: Option<Vec<std::ops::Range<usize>>> = run
        .iter()
        .map(|il| il.source_info().preimage_in(fid))
        .collect();
    let Some(ranges) = ranges else {
        return run[0]
            .source_info()
            .combine(run.last().unwrap().source_info());
    };
    // All consecutive ranges must be byte-adjacent.
    if ranges.windows(2).all(|w| w[0].end == w[1].start) {
        SourceInfo::original(fid, ranges[0].start, ranges.last().unwrap().end)
    } else {
        run[0]
            .source_info()
            .combine(run.last().unwrap().source_info())
    }
}

/// Returns (result, did_coalesce) tuple
pub fn coalesce_abbreviations(inlines: Vec<Inline>) -> (Vec<Inline>, bool) {
    // Fast path: coalescing only starts at a Str that ends with an
    // abbreviation. When there is none, the loop below would rebuild an
    // element-for-element identical list (deep-cloning every non-Str
    // inline on the way), so hand the input back untouched.
    if !inlines
        .iter()
        .any(|inline| matches!(inline, Inline::Str(s) if ends_with_abbreviation(&s.text)))
    {
        return (inlines, false);
    }
    let mut result: Vec<Inline> = Vec::new();
    let mut i = 0;
    // Accumulates whether *any* Str coalesced (the function's return value,
    // consumed by the fixpoint loop in the caller). The per-Str decision uses
    // a separate flag reset each iteration — see below.
    let mut any_coalesce = false;

    while i < inlines.len() {
        if let Inline::Str(ref str_inline) = inlines[i] {
            let mut current_text = str_inline.text.clone();
            let start_info = str_inline.source_info.clone();
            let mut j = i + 1;
            // MUST be reset per Str. Hoisting this out of the loop is a bug:
            // once any Str coalesces, every *subsequent* Str would take the
            // `combine` branch below — i.e. `combine(self, self)` on a Str that
            // didn't coalesce — yielding a doubled-self Concat with
            // start_offset()==0, end_offset()==2*len, preimage_in()==None.
            let mut did_coalesce = false;

            // Check if current text ends with an abbreviation
            if ends_with_abbreviation(&current_text) {
                let original_j = j;
                // Coalesce with following Space + Str
                while j + 1 < inlines.len() {
                    if let (Inline::Space(_space_info), Inline::Str(next_str)) =
                        (&inlines[j], &inlines[j + 1])
                    {
                        // Coalesce with non-breaking space (U+00A0) to match Pandoc
                        current_text.push('\u{00A0}');
                        current_text.push_str(&next_str.text);
                        j += 2;
                        did_coalesce = true;

                        // If this word also ends with an abbreviation, continue coalescing
                        // Otherwise, stop after this word
                        if !ends_with_abbreviation(&current_text) {
                            break;
                        }
                    } else {
                        break;
                    }
                }

                // If we didn't coalesce with any Str nodes but have a Space following
                // the abbreviation, include the space in the abbreviation to match Pandoc
                if j == original_j && j < inlines.len() && matches!(inlines[j], Inline::Space(_)) {
                    current_text.push('\u{00A0}');
                    j += 1;
                    did_coalesce = true;
                }
            }

            // Create the Str node (possibly coalesced).
            // Use a contiguous hull when all elements in the merged run are
            // source-adjacent — avoids WhitespaceGapConcat (Plan 7g Phase 4b).
            let source_info = if did_coalesce {
                contiguous_hull_for_run(&inlines[i..j])
            } else {
                start_info
            };
            any_coalesce |= did_coalesce;

            result.push(Inline::Str(Str {
                text: current_text,
                source_info,
            }));
            i = j;
        } else {
            result.push(inlines[i].clone());
            i += 1;
        }
    }

    (result, any_coalesce)
}

/// Validate that a div has the structure required for a definition list.
///
/// Valid structure:
/// - Div must have "definition-list" class
/// - Div must contain exactly one block, which must be a BulletList
/// - Each item in the BulletList must have:
///   - Exactly two blocks
///   - First block must be Plain or Paragraph (contains the term)
///   - Second block must be a BulletList (contains the definitions)
///
/// Returns true if valid, false otherwise.
pub(crate) fn is_valid_definition_list_div(div: &Div) -> bool {
    // Check if div has "definition-list" class
    if !div.attr.1.contains(&"definition-list".to_string()) {
        return false;
    }

    // Must contain exactly one block
    if div.content.len() != 1 {
        // FUTURE: issue linter warning: "definition-list div must contain exactly one bullet list"
        return false;
    }

    // That block must be a BulletList
    let Block::BulletList(bullet_list) = &div.content[0] else {
        // FUTURE: issue linter warning: "definition-list div must contain a bullet list"
        return false;
    };

    // Check each item in the bullet list
    for item_blocks in &bullet_list.content {
        // Each item must have exactly 2 blocks
        if item_blocks.len() != 2 {
            // FUTURE: issue linter warning: "each definition list item must have a term and a nested bullet list"
            return false;
        }

        // First block must be Plain or Paragraph
        match &item_blocks[0] {
            Block::Plain(_) | Block::Paragraph(_) => {}
            _ => {
                // FUTURE: issue linter warning: "definition list term must be Plain or Paragraph"
                return false;
            }
        }

        // Second block must be BulletList
        if !matches!(&item_blocks[1], Block::BulletList(_)) {
            // FUTURE: issue linter warning: "definitions must be in a nested bullet list"
            return false;
        }
    }

    true
}

/// Transform a valid definition-list div into a DefinitionList block.
///
/// PRECONDITION: div must pass is_valid_definition_list_div() check.
/// This function uses unwrap() liberally since the structure has been pre-validated.
pub(crate) fn transform_definition_list_div(div: Div) -> Block {
    // Extract the bullet list (validated to exist)
    let Block::BulletList(bullet_list) = div.content.into_iter().next().unwrap() else {
        panic!("BulletList expected after validation");
    };

    // Transform each item into (term, definitions) tuple
    let mut definition_items: Vec<(Inlines, Vec<crate::pandoc::block::Blocks>)> = Vec::new();

    for mut item_blocks in bullet_list.content {
        // Extract term from first block (Plain or Paragraph)
        let mut term_inlines = match item_blocks.remove(0) {
            Block::Plain(plain) => plain.content,
            Block::Paragraph(para) => para.content,
            _ => panic!("Plain or Paragraph expected after validation"),
        };
        // `* []` is the empty-term placeholder the qmd writer emits, as for
        // an empty bullet item: a lone empty, attribute-free span.
        if let [Inline::Span(span)] = term_inlines.as_slice()
            && span.content.is_empty()
            && is_empty_attr(&span.attr)
        {
            term_inlines.clear();
        }

        // Extract definitions from second block (BulletList)
        let Block::BulletList(definitions_list) = item_blocks.remove(0) else {
            panic!("BulletList expected after validation");
        };

        // Each item in the definitions bullet list is a definition (Vec<Block>)
        definition_items.push((term_inlines, definitions_list.content));
    }

    // Preserve source location from the original div
    Block::DefinitionList(DefinitionList {
        content: definition_items,
        source_info: div.source_info,
    })
}

/// Is `line` a fence opener carrying Quarto 1's doubled-brace escape?
///
/// This is the narrow predicate `^\s*`{3,}\{\{` — a line that is *itself* a
/// fence opener whose info string starts with doubled braces. Matching the
/// opener **position** rather than "the body contains `{{`" is what keeps the
/// false-positive surface empty: the Jinja/template counter-case that shaped
/// the original design (`{{ name }}`, `{{ request.headers[...] }}`) always
/// sits on ordinary content lines, never at an opener.
fn is_doubled_brace_fence_opener(line: &str) -> bool {
    let trimmed = line.trim_start();
    let backticks = trimmed.bytes().take_while(|b| *b == b'`').count();
    backticks >= 3 && trimmed[backticks..].starts_with("{{")
}

/// The language named by a doubled-brace opener line, e.g. `python` for
/// ```` ```{{python}} ````. Returns `None` when the braces wrap something
/// that is not a bare identifier-ish token, in which case the caller falls
/// back to generic advice.
fn doubled_brace_opener_language(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let backticks = trimmed.bytes().take_while(|b| *b == b'`').count();
    let info = trimmed[backticks..].trim_end();
    let lang = info.trim_start_matches('{').trim_end_matches('}');
    if lang.is_empty() || lang.contains(['{', '}', '`']) || lang.contains(char::is_whitespace) {
        None
    } else {
        Some(lang.to_string())
    }
}

/// The block's byte range **in this parse's own input buffer**, or `None`
/// when the span is not a direct slice of it.
///
/// `resolve_byte_range` is deliberately *not* used here. Under a recursive
/// parse of an embedded string (config values, `!md` metadata, Lua-filter
/// config values) spans are rerooted through a parent `SourceInfo`, and
/// resolving would compose the offsets into the **parent's** file — a
/// different buffer from the `input_bytes` we are about to index, which
/// would slice unrelated text and point the diagnostic at the wrong place.
/// The uncomposed `start_offset`/`end_offset` are the offsets into this
/// parse's input in both cases.
fn parse_local_range(info: &SourceInfo) -> Option<(usize, usize)> {
    match info {
        SourceInfo::Original {
            start_offset,
            end_offset,
            ..
        }
        | SourceInfo::Substring {
            start_offset,
            end_offset,
            ..
        } => Some((*start_offset, *end_offset)),
        // Concat/Generated have no single contiguous slice of the input.
        SourceInfo::Concat { .. } | SourceInfo::Generated(_) => None,
    }
}

/// Whether a no-table caption begins with a list marker in its definition
/// body. Tree-sitter parses the following indented list as a sibling block; it
/// needs a literal fallback too, or its items would survive as a parsed list.
fn caption_has_list_definition_body(text: &str) -> bool {
    let Some(body) = text.strip_prefix(':') else {
        return false;
    };
    let body = body.trim_start();
    if ["- ", "+ ", "* "]
        .iter()
        .any(|marker| body.starts_with(marker))
    {
        return true;
    }

    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0
        && matches!(body.as_bytes().get(digits), Some(b'.' | b')'))
        && body.as_bytes().get(digits + 1) == Some(&b' ')
}

/// Apply post-processing transformations to the Pandoc AST
///
/// `input_bytes` is the document text the AST's offsets are relative to. It
/// is needed to locate diagnostics *inside* a block's body — a `CodeBlock`
/// carries its body in `text`, but `text` has no offset relationship to the
/// block's span (the span includes the fence lines), so pointing at a body
/// line means reading the block's own source slice.
pub fn postprocess(
    doc: Pandoc,
    input_bytes: &[u8],
    error_collector: &mut DiagnosticCollector,
) -> Result<Pandoc, ()> {
    let result = {
        // Wrap error_collector in RefCell for interior mutability across multiple closures
        let error_collector_ref = RefCell::new(error_collector);

        // Every header id in use so far, explicit or generated. Explicit ids
        // further down are not anticipated; Pandoc doesn't either.
        let mut used_ids: HashSet<String> = HashSet::new();
        // Track citation count for numbering
        let mut citation_counter: usize = 0;

        let mut filter = Filter::new()
            .with_cite(|mut cite, _ctx| {
                // Increment citation counter for each Cite element
                citation_counter += 1;
                // Update all citations in this Cite element with the current counter
                for citation in &mut cite.citations {
                    citation.note_num = citation_counter;
                }
                // Return Unchanged to allow recursion into cite content while avoiding re-filtering
                Unchanged(cite)
            })
            .with_superscript(|mut superscript, _ctx| {
                let (content, changed) = trim_inlines(superscript.content);
                if !changed {
                    Unchanged(Superscript {
                        content,
                        ..superscript
                    })
                } else {
                    superscript.content = content;
                    FilterResult(vec![Inline::Superscript(superscript)], true)
                }
            })
            // add attribute to headers that have them.
            .with_header(move |mut header, _ctx| {
                // Convert trailing LineBreak to literal backslash (CommonMark spec)
                // Per spec, hard line breaks don't work at end of block elements
                let trailing_lb_converted = convert_trailing_linebreak_to_str(&mut header.content);

                let is_last_attr = header
                    .content
                    .last()
                    .is_some_and(|v| matches!(v, Inline::Attr(_)));
                if !is_last_attr {
                    let mut attr = header.attr.clone();
                    if attr.0.is_empty() {
                        let base_id = autoid::auto_generated_id(&header.content);

                        attr.0 = autoid::claim_unique_id(base_id, &mut used_ids);
                        if !is_empty_attr(&attr) || trailing_lb_converted {
                            header.attr = attr;
                            FilterResult(vec![Block::Header(Box::new(header))], true)
                        } else {
                            Unchanged(header)
                        }
                    } else {
                        // Record the explicit id. A header reaches this on its
                        // second visit, after the branch below has moved its
                        // `Inline::Attr` onto it. (So does one whose id was
                        // generated above; recording that again is a no-op.)
                        used_ids.insert(attr.0.clone());
                        if trailing_lb_converted {
                            FilterResult(vec![Block::Header(Box::new(header))], true)
                        } else {
                            Unchanged(header)
                        }
                    }
                } else {
                    let Some(Inline::Attr(inline_attr)) = header.content.pop() else {
                        panic!("shouldn't happen, header should have an attribute at this point");
                    };
                    header.attr = inline_attr.attr;
                    header.attr_source = inline_attr.attr_source;
                    header.content = trim_inlines(header.content).0;
                    FilterResult(vec![Block::Header(Box::new(header))], true)
                }
            })
            // attempt to desugar single-image paragraphs into figures
            // also convert trailing LineBreak to literal backslash (CommonMark spec)
            .with_paragraph(|mut para, _ctx| {
                // Convert trailing LineBreak to literal backslash (CommonMark spec)
                // Per spec, hard line breaks don't work at end of block elements
                let trailing_lb_converted = convert_trailing_linebreak_to_str(&mut para.content);

                // Item 3 of the structural desugaring set (`pandoc::desugar`):
                // a single-image paragraph with alt text is a figure.
                if let Some(figure) = implicit_figure(&para) {
                    return FilterResult(vec![Block::Figure(Box::new(figure))], true);
                }

                // Not a figure conversion case, but may have converted trailing LineBreak
                if trailing_lb_converted {
                    FilterResult(vec![Block::Paragraph(para)], true)
                } else {
                    Unchanged(para)
                }
            })
            // Convert trailing LineBreak in Plain blocks (used in tight lists)
            .with_plain(|mut plain, _ctx| {
                // Convert trailing LineBreak to literal backslash (CommonMark spec)
                // Per spec, hard line breaks don't work at end of block elements
                let trailing_lb_converted = convert_trailing_linebreak_to_str(&mut plain.content);
                if trailing_lb_converted {
                    FilterResult(vec![Block::Plain(plain)], true)
                } else {
                    Unchanged(plain)
                }
            })
            // Items 1 and 2 of the structural desugaring set (`pandoc::desugar`):
            // list-table divs to Table blocks, definition-list divs to
            // DefinitionList blocks. `Unchanged` makes the traversal descend
            // into the new block's content without re-visiting the block
            // itself (see `desugar_div`).
            .with_block(|block, _ctx| match block {
                Block::Div(div) => {
                    Unchanged(desugar_div(*div, &mut error_collector_ref.borrow_mut()))
                }
                other => Unchanged(other),
            })
            // Warn on doubled-brace fence openers (Quarto 1's display escape,
            // e.g. ```{{python}}). A class beginning with `{{` can only arise
            // from such an opener: attribute-form openers ({python}, {.foo})
            // parse into single-brace or bare classes, and fence *content* is
            // never a class. Q2 deliberately does not support the escape
            // (bd-escaped-executable-fence-uuvv37pk); the block is left as-is
            // and renders as literal code.
            .with_code_block(|code_block, _ctx| {
                let mut warned = false;
                for (i, class) in code_block.attr.1.iter().enumerate() {
                    if !class.starts_with("{{") {
                        continue;
                    }
                    let location = code_block
                        .attr_source
                        .classes
                        .get(i)
                        .and_then(|s| s.clone())
                        .unwrap_or_else(|| code_block.source_info.clone());
                    let lang = class.trim_start_matches('{').trim_end_matches('}');
                    let execute_hint = if lang.is_empty() || lang.contains(['{', '}']) {
                        "To execute the cell, write the language with single braces, e.g. `{python}`.".to_string()
                    } else {
                        format!("To execute the cell, write single braces: `{{{}}}`.", lang)
                    };
                    error_collector_ref.borrow_mut().add(
                        DiagnosticMessageBuilder::warning(
                            "Doubled curly braces are not supported",
                        )
                        .with_code("Q-2-50")
                        .with_location(location)
                        .problem(format!(
                            "Quarto 2 does not treat doubled curly braces as an escape, so `{}` is not a language specifier; this block renders as literal code.",
                            class
                        ))
                        .add_hint(execute_hint)
                        .add_hint(
                            "To display the cell, wrap it in a `markdown` code block and write single braces; fenced code blocks are displayed verbatim.",
                        )
                        .build(),
                    );
                    warned = true;
                    break;
                }

                // Second site: a doubled-brace opener *nested inside* a
                // display fence. This is the form the real corpus uses --- the
                // escape exists to SHOW a cell without running it, and showing
                // a cell means wrapping it in an outer fence, so the escape
                // essentially only ever appears nested. Measured on the Posit
                // Connect docs port: 61 openers in 7 files, 61 of 61 nested,
                // 0 top level (bd-q250-nested-fence-blind-spot-t68z1lsw).
                //
                // Nested openers are fence *content*, so they never become a
                // class and the loop above cannot see them. We scan the
                // block's own source slice rather than `code_block.text`
                // because an offset into `text` has no relationship to the
                // block's span --- the span includes the fence lines --- and a
                // confidently wrong location is worse than none.
                //
                // The scan is deliberately NOT gated on the outer block's
                // language. Gating on `markdown` would be tighter in
                // principle, but on the measured corpus it selects exactly the
                // same set, and an author who writes a doubled-brace opener
                // inside a `text` or unlabelled display fence has the same
                // problem.
                if !warned
                    && let Some((start, end)) = parse_local_range(&code_block.source_info)
                    && let Some(block_src) = input_bytes.get(start..end)
                    && let Ok(block_src) = std::str::from_utf8(block_src)
                {
                    // Skip the block's own opening fence line: if *it* carried
                    // doubled braces the class loop above already reported it.
                    let body_start = match block_src.find('\n') {
                        Some(nl) => nl + 1,
                        None => block_src.len(),
                    };
                    let mut offset = body_start;
                    for line in block_src[body_start..].split_inclusive('\n') {
                        let line_text = line.strip_suffix('\n').unwrap_or(line);
                        if is_doubled_brace_fence_opener(line_text) {
                            let lang = doubled_brace_opener_language(line_text);
                            let execute_hint = match &lang {
                                Some(lang) => format!(
                                    "Write single braces: `{{{}}}`. The enclosing display block already shows the cell verbatim, so it will not run.",
                                    lang
                                ),
                                None => "Write the language with single braces, e.g. `{python}`. The enclosing display block already shows the cell verbatim, so it will not run.".to_string(),
                            };
                            error_collector_ref.borrow_mut().add(
                                DiagnosticMessageBuilder::warning(
                                    "Doubled curly braces are not supported",
                                )
                                .with_code("Q-2-50")
                                .with_location(SourceInfo::substring(
                                    code_block.source_info.clone(),
                                    offset,
                                    offset + line_text.len(),
                                ))
                                // The opener is NOT wrapped in backticks here:
                                // it begins with backticks itself, and nesting
                                // them renders as ````{{python}}` --- noise
                                // exactly where the message needs to be clear.
                                // The snippet underlines the line anyway.
                                .problem(format!(
                                    "Quarto 2 does not treat doubled curly braces as an escape, so the opener {} is displayed exactly as written; readers are shown a fence opener that is not valid Quarto syntax.",
                                    line_text.trim()
                                ))
                                .add_hint(execute_hint)
                                .add_hint(
                                    "Quarto 1 doubled the braces to keep a displayed cell from running. Quarto 2 does not need the escape: a fenced block's contents are displayed verbatim.",
                                )
                                .build(),
                            );
                            // One warning per block, matching the class path:
                            // a page showing several cells should not produce
                            // a wall of identical diagnostics.
                            break;
                        }
                        offset += line.len();
                    }
                }

                Unchanged(code_block)
            })
            // Remove single empty spans from bullet list items
            // This allows `* []` to create truly empty list items in the AST
            .with_bullet_list(|mut bullet_list, _ctx| {
                let mut changed = false;
                for item in &mut bullet_list.content {
                    // Check if item has exactly one block
                    if item.len() == 1 {
                        // Check if that block is Plain or Paragraph with single empty Span
                        let should_clear = match &item[0] {
                            Block::Plain(plain) => {
                                plain.content.len() == 1
                                    && matches!(&plain.content[0], Inline::Span(span)
                                        if span.content.is_empty() && is_empty_attr(&span.attr))
                            }
                            Block::Paragraph(para) => {
                                para.content.len() == 1
                                    && matches!(&para.content[0], Inline::Span(span)
                                        if span.content.is_empty() && is_empty_attr(&span.attr))
                            }
                            _ => false,
                        };

                        if should_clear {
                            // Clear the content to make it truly empty
                            match &mut item[0] {
                                Block::Plain(plain) => {
                                    plain.content.clear();
                                    changed = true;
                                }
                                Block::Paragraph(para) => {
                                    para.content.clear();
                                    changed = true;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                if changed {
                    FilterResult(vec![Block::BulletList(bullet_list)], true)
                } else {
                    Unchanged(bullet_list)
                }
            })
            // Fix table captions that were parsed as last row (no blank line before caption)
            .with_table(|mut table, _ctx| {
                // Check if caption is empty
                let caption_is_empty = table.caption.long.is_none()
                    || table
                        .caption
                        .long
                        .as_ref()
                        .is_none_or(|blocks| blocks.is_empty());

                if !caption_is_empty || table.bodies.is_empty() {
                    return Unchanged(table);
                }

                // Get the last body and check if it has rows
                let last_body = table.bodies.last_mut().unwrap();
                if last_body.body.is_empty() {
                    return Unchanged(table);
                }

                // Check if last row has exactly one cell
                let last_row = last_body.body.last().unwrap();
                if last_row.cells.len() != 1 {
                    return Unchanged(table);
                }

                // Check if cell has exactly one Plain block
                let cell = &last_row.cells[0];
                if cell.content.len() != 1 {
                    return Unchanged(table);
                }

                let Block::Plain(plain) = &cell.content[0] else {
                    return Unchanged(table);
                };

                // Check if Plain starts with Str that begins with ":"
                if plain.content.is_empty() {
                    return Unchanged(table);
                }

                let starts_with_colon = match &plain.content[0] {
                    Inline::Str(s) => s.text.starts_with(':'),
                    _ => false,
                };

                if !starts_with_colon {
                    return Unchanged(table);
                }

                // Pattern matched! Transform the table.
                // Remove the last row and extract its content
                let caption_row = last_body.body.pop().unwrap();
                let caption_cell = &caption_row.cells[0];
                let Block::Plain(caption_plain) = &caption_cell.content[0] else {
                    unreachable!("Already checked this is Plain");
                };

                let mut caption_inlines = caption_plain.content.clone();

                // Strip leading ":" from first Str
                if let Some(Inline::Str(first_str)) = caption_inlines.first_mut() {
                    // Remove leading ":" and trim whitespace
                    first_str.text = first_str
                        .text
                        .strip_prefix(':')
                        .unwrap_or(&first_str.text)
                        .trim_start()
                        .to_string();

                    // If the string is now empty, remove it
                    if first_str.text.is_empty() {
                        caption_inlines.remove(0);
                        // Also remove following Space if present
                        if matches!(caption_inlines.first(), Some(Inline::Space(_))) {
                            caption_inlines.remove(0);
                        }
                    }
                }

                // A trailing `{...}` attribute block belongs to the table, as on
                // the blank-line caption path (bd-hfghrqvh: product-doc-theme's
                // `:Caption {.striped .hover}` directly under its table).
                let caption_inlines = take_caption_attr(&mut table, caption_inlines);

                // Create the caption
                table.caption = Caption {
                    short: None,
                    long: Some(vec![Block::Plain(Plain {
                        content: caption_inlines,
                        source_info: caption_row.source_info.clone(),
                    })]),
                    source_info: caption_row.source_info.clone(),
                };

                // Return the transformed table
                FilterResult(vec![Block::Table(Box::new(table))], false)
            })
            // NOTE: We intentionally do NOT convert shortcodes to spans here.
            // Shortcodes remain as Inline::Shortcode so that ShortcodeResolveTransform
            // in quarto-core can resolve them. The shortcode_to_span conversion is only
            // needed for Lua filter compatibility, which happens separately if needed.
            // Lower a named footnote reference `[^id]` into an empty Span
            // carrying class `quarto-note-reference` and a `reference-id` kv,
            // so the AST round-trips through standard Pandoc JSON (which has
            // no `NoteReference` inline). The matching consumer that resolves
            // this Span back into a footnote reference is
            // `FootnotesTransform` in quarto-core
            // (`crates/quarto-core/src/transforms/footnotes.rs`, the
            // `Inline::Span` arm of `process_inline`). Keep the class/kv names
            // in sync with that consumer. (bd-po3gn41h)
            .with_note_reference(|note_ref, _ctx| {
                let mut kv = LinkedHashMap::new();
                kv.insert("reference-id".to_string(), note_ref.id.clone());
                FilterResult(
                    vec![Inline::Span(Box::new(Span {
                        attr: (String::new(), vec!["quarto-note-reference".to_string()], kv).into(),
                        content: vec![],
                        source_info: note_ref.source_info,
                        // Both the class and the kv are synthesized; `None`
                        // placeholders keep the sidecar aligned (bd-nq3ed2im).
                        attr_source: crate::pandoc::attr::AttrSourceInfo::new(None, vec![None], vec![(None, None)]),
                    }))],
                    false,
                )
            })
            .with_insert(|insert, _ctx| {
                let (content, _changed) = trim_inlines(insert.content);
                let mut classes = vec!["quarto-insert".to_string()];
                let (id, old_classes, kvs) = insert.attr.into_tuple();
                classes.extend(old_classes);
                FilterResult(
                    vec![Inline::Span(Box::new(Span {
                        attr: (id, classes, kvs).into(),
                        content,
                        source_info: insert.source_info,
                        attr_source: with_synthesized_leading_class(insert.attr_source),
                    }))],
                    true,
                )
            })
            .with_delete(|delete, _ctx| {
                let (content, _changed) = trim_inlines(delete.content);
                let mut classes = vec!["quarto-delete".to_string()];
                let (id, old_classes, kvs) = delete.attr.into_tuple();
                classes.extend(old_classes);
                FilterResult(
                    vec![Inline::Span(Box::new(Span {
                        attr: (id, classes, kvs).into(),
                        content,
                        source_info: delete.source_info,
                        attr_source: with_synthesized_leading_class(delete.attr_source),
                    }))],
                    true,
                )
            })
            .with_highlight(|highlight, _ctx| {
                let (content, _changed) = trim_inlines(highlight.content);
                let mut classes = vec!["quarto-highlight".to_string()];
                let (id, old_classes, kvs) = highlight.attr.into_tuple();
                classes.extend(old_classes);
                FilterResult(
                    vec![Inline::Span(Box::new(Span {
                        attr: (id, classes, kvs).into(),
                        content,
                        source_info: highlight.source_info,
                        attr_source: with_synthesized_leading_class(highlight.attr_source),
                    }))],
                    true,
                )
            })
            .with_edit_comment(|edit_comment, _ctx| {
                let (content, _changed) = trim_inlines(edit_comment.content);
                let mut classes = vec!["quarto-edit-comment".to_string()];
                let (id, old_classes, kvs) = edit_comment.attr.into_tuple();
                classes.extend(old_classes);
                FilterResult(
                    vec![Inline::Span(Box::new(Span {
                        attr: (id, classes, kvs).into(),
                        content,
                        source_info: edit_comment.source_info,
                        attr_source: with_synthesized_leading_class(edit_comment.attr_source),
                    }))],
                    true,
                )
            })
            .with_inlines(|inlines, _ctx| {
                // Combined filter: Handle LineBreak + SoftBreak cleanup, Math + Attr pattern, then citation suffix pattern

                // Step 0: Remove SoftBreaks that immediately follow LineBreaks
                // This fixes an issue where tree-sitter emits both break types when
                // a hard break (backslash-newline) is present. Pandoc only emits LineBreak
                // in this case, so we match that behavior by dropping the redundant SoftBreak.
                // Its span moves to the LineBreak, which otherwise covers only the backslash:
                // the incremental writer rebuilds a block from its kept inlines' spans, so
                // the newline would vanish on any sibling edit (GH #965).
                // Move the inlines through rather than cloning them: this
                // closure runs on every inline vector in the document, and
                // a deep clone here was paid once per ancestor level.
                let mut break_cleaned = Vec::with_capacity(inlines.len());
                let mut skip_next_softbreak = false;
                for inline in inlines {
                    if skip_next_softbreak && let Inline::SoftBreak(soft_break) = &inline {
                        if let Some(Inline::LineBreak(line_break)) = break_cleaned.last_mut() {
                            line_break.source_info =
                                line_break.source_info.combine(&soft_break.source_info);
                        }
                        skip_next_softbreak = false;
                        continue;
                    }
                    skip_next_softbreak = matches!(inline, Inline::LineBreak(_));
                    break_cleaned.push(inline);
                }

                // Step 1: Handle Math nodes followed by Attr (process on break_cleaned)
                // Pattern: Math, Space (optional), Attr -> Span with "quarto-math-with-attribute" class
                let mut math_processed = Vec::with_capacity(break_cleaned.len());
                let mut i = 0;
                // Fast path: the pattern below needs an `Attr`, so a vector
                // without one moves through untouched (no per-element clone).
                let has_attr = break_cleaned.iter().any(|x| matches!(x, Inline::Attr(_)));
                if !has_attr {
                    math_processed = break_cleaned;
                    break_cleaned = Vec::new();
                }

                while i < break_cleaned.len() {
                    if let Inline::Math(math) = &break_cleaned[i] {
                        // Check if followed by Space then Attr, or just Attr
                        let has_space = i + 1 < break_cleaned.len()
                            && matches!(break_cleaned[i + 1], Inline::Space(_));
                        let attr_idx = if has_space { i + 2 } else { i + 1 };

                        if attr_idx < break_cleaned.len()
                            && let Inline::Attr(inline_attr) = &break_cleaned[attr_idx]
                        {
                            // Found Math + (Space?) + Attr pattern
                            // Wrap Math in a Span with the attribute
                            let mut classes = vec!["quarto-math-with-attribute".to_string()];
                            classes.extend(inline_attr.attr.1.clone());

                            math_processed.push(Inline::Span(Box::new(Span {
                                attr: (
                                    inline_attr.attr.0.clone(),
                                    classes,
                                    inline_attr.attr.2.clone(),
                                ).into(),
                                content: vec![Inline::Math(math.clone())],
                                source_info: math_with_attr_span_source_info(
                                    &math.source_info,
                                    &inline_attr.source_info,
                                    &inline_attr.attr_source,
                                ),
                                attr_source: with_synthesized_leading_class(
                                    inline_attr.attr_source.clone(),
                                ),
                            })));

                            // Skip the Math, optional Space, and Attr
                            i = attr_idx + 1;
                            continue;
                        }
                    }

                    // Not a Math + Attr pattern, add as is
                    math_processed.push(break_cleaned[i].clone());
                    i += 1;
                }

                // Step 2: Handle citation suffix pattern on the math-processed result
                let mut result = vec![];
                // states in this state machine:
                // 0. normal state, where we just collect inlines
                // 1. we just saw a valid cite (only one citation, no prefix or suffix)
                // 2. from 1, we then saw a space
                // 3. from 2, we then saw a span with only Strs and Spaces.
                //
                //    Here, we emit the cite and add the span content to the cite suffix.
                let mut state = 0;
                let mut pending_cite: Option<crate::pandoc::inline::Cite> = None;
                let mut pending_space: Option<crate::pandoc::inline::Space> = None;

                for inline in math_processed {
                    match state {
                        0 => {
                            // Normal state - check if we see a valid cite
                            if let Inline::Cite(cite) = &inline {
                                if cite.citations.len() == 1
                                    && cite.citations[0].prefix.is_empty()
                                    && cite.citations[0].suffix.is_empty()
                                {
                                    // Valid cite - transition to state 1
                                    state = 1;
                                    pending_cite = Some(*cite.clone());
                                } else {
                                    // Not a simple cite, just add it
                                    result.push(inline);
                                }
                            } else {
                                result.push(inline);
                            }
                        }
                        1 => {
                            // Just saw a valid cite - check for space
                            if let Inline::Space(space) = inline {
                                // Save the space and transition to state 2
                                pending_space = Some(space);
                                state = 2;
                            } else {
                                // Not a space, emit pending cite and reset
                                if let Some(cite) = pending_cite.take() {
                                    result.push(Inline::Cite(Box::new(cite)));
                                }
                                result.push(inline);
                                state = 0;
                            }
                        }
                        2 => {
                            // After cite and space - check for span with only Strs and Spaces
                            if let Inline::Span(span) = &inline {
                                // Check if span contains only Str and Space inlines
                                let is_valid_suffix = span
                                    .content
                                    .iter()
                                    .all(|i| matches!(i, Inline::Str(_) | Inline::Space(_)));

                                if is_valid_suffix {
                                    // State 3 - merge span content into cite suffix
                                    if let Some(mut cite) = pending_cite.take() {
                                        // Add span content to the citation's suffix
                                        cite.citations[0].suffix = span.content.clone();

                                        // Update the content field to include the rendered suffix with brackets
                                        // Pandoc breaks up the bracketed suffix text by spaces, with the opening
                                        // bracket attached to the first word and closing bracket to the last word
                                        // e.g., "@knuth [p. 33]" becomes: Str("@knuth"), Space, Str("[p."), Space, Str("33]")
                                        cite.content.push(Inline::Space(Space {
                                            // Synthetic Space: inserted to separate citation from suffix.
                                            // Plan 6 §"tree-sitter postprocess" — Generated, no preimage.
                                            source_info: SourceInfo::generated(By::tree_sitter_postprocess()),
                                        }));

                                        // The span content may have been merged into a single string, so we need to
                                        // intelligently break it up to match Pandoc's behavior
                                        let mut bracketed_content: Vec<Inline> = vec![];
                                        for inline in &span.content {
                                            if let Inline::Str(s) = inline {
                                                // Split the string by spaces and create Str/Space inlines
                                                let words: Vec<&str> = s.text.split(' ').collect();
                                                for (i, word) in words.iter().enumerate() {
                                                    if i > 0 {
                                                        bracketed_content.push(Inline::Space(
                                                            Space {
                                                                source_info: empty_source_info(),
                                                            },
                                                        ));
                                                    }
                                                    if !word.is_empty() {
                                                        bracketed_content.push(Inline::Str(Str {
                                                            text: (*word).to_string(),
                                                            source_info: s.source_info.clone(),
                                                        }));
                                                    }
                                                }
                                            } else {
                                                bracketed_content.push(inline.clone());
                                            }
                                        }

                                        // Now add brackets to the first and last Str elements
                                        if !bracketed_content.is_empty() {
                                            // Prepend "[" to the first Str element
                                            if let Some(Inline::Str(first_str)) =
                                                bracketed_content.first_mut()
                                            {
                                                first_str.text = format!("[{}", first_str.text);
                                            }
                                            // Append "]" to the last Str element (search from the end)
                                            for i in (0..bracketed_content.len()).rev() {
                                                if let Inline::Str(last_str) =
                                                    &mut bracketed_content[i]
                                                {
                                                    last_str.text = format!("{}]", last_str.text);
                                                    break;
                                                }
                                            }
                                        }

                                        cite.content.extend(bracketed_content);
                                        // Extend Cite's source_info to cover the suffix
                                        // span (P4 containment: parent must contain its
                                        // children). The suffix Strs carry the span's
                                        // range which is outside the original cite range.
                                        cite.source_info =
                                            hull_source_infos(&cite.source_info, &span.source_info);
                                        result.push(Inline::Cite(Box::new(cite)));
                                    }
                                    state = 0;
                                } else {
                                    // Invalid span, emit pending cite, space, and span
                                    if let Some(cite) = pending_cite.take() {
                                        result.push(Inline::Cite(Box::new(cite)));
                                    }
                                    if let Some(space) = pending_space.take() {
                                        result.push(Inline::Space(space));
                                    }
                                    result.push(inline);
                                    state = 0;
                                }
                            } else {
                                // Not a span, emit pending cite, space, and current inline
                                if let Some(cite) = pending_cite.take() {
                                    result.push(Inline::Cite(Box::new(cite)));
                                }
                                if let Some(space) = pending_space.take() {
                                    result.push(Inline::Space(space));
                                }
                                result.push(inline);
                                state = 0;
                            }
                        }
                        _ => unreachable!("Invalid state: {}", state),
                    }
                }

                // Handle any pending cite at the end
                if let Some(cite) = pending_cite {
                    result.push(Inline::Cite(Box::new(cite)));
                    if state == 2
                        && let Some(space) = pending_space
                    {
                        result.push(Inline::Space(space));
                    }
                }

                FilterResult(result, true)
            })
            .with_attr(|attr, _ctx| {
                // TODO: Add source location when attr has it
                error_collector_ref.borrow_mut().error(format!(
                    "Found attr in postprocess: {:?} - this should have been removed",
                    attr
                ));
                FilterResult(vec![], false)
            })
            .with_blocks(|blocks, _ctx| {
                // Process CaptionBlock nodes: attach to preceding tables or issue warnings
                let mut result: Blocks = Vec::new();
                let mut blocks = blocks.into_iter().peekable();

                while let Some(block) = blocks.next() {
                    // Check if current block is a CaptionBlock
                    if let Block::CaptionBlock(caption_block) = block {
                        // Look for a preceding Table
                        if let Some(Block::Table(table)) = result.last_mut() {
                            let caption_content =
                                take_caption_attr(table, caption_block.content.clone());

                            // Attach caption to the table (with Attr removed from content)
                            table.caption = Caption {
                                short: None,
                                long: Some(vec![Block::Plain(Plain {
                                    content: caption_content,
                                    source_info: caption_block.source_info.clone(),
                                })]),
                                source_info: caption_block.source_info.clone(),
                            };

                            // Extend table's source range to include the caption
                            // This ensures that caption attributes are within the table's bounds
                            table.source_info =
                                table.source_info.combine(&caption_block.source_info);

                            // Don't add the CaptionBlock to the result (it's now attached)
                        } else {
                            let previous_was_definition_term = result.last().is_some_and(|block| {
                                match block {
                                    Block::Paragraph(paragraph) => {
                                        !matches!(
                                            paragraph.content.as_slice(),
                                            [Inline::Image(_)]
                                        )
                                    }
                                    Block::Plain(plain) => {
                                        !matches!(plain.content.as_slice(), [Inline::Image(_)])
                                    }
                                    _ => false,
                                }
                            });
                            let source_info = caption_block.source_info.clone();
                            let fallback_content = || {
                                let mut content = vec![Inline::Str(Str {
                                    text: ":".to_string(),
                                    source_info: source_info.clone(),
                                })];
                                content.extend(caption_block.content.clone());
                                content
                            };
                            let emit_generic_warning = |collector: &mut DiagnosticCollector| {
                                collector.warn_at(
                                    "Caption found without a preceding table".to_string(),
                                    source_info.clone(),
                                );
                            };
                            let line_text = parse_local_range(&source_info)
                                .and_then(|(start, end)| input_bytes.get(start..end))
                                .map(|line_bytes| {
                                    String::from_utf8_lossy(line_bytes)
                                        .trim_end_matches(['\r', '\n'])
                                        .to_string()
                                });
                            let Some(line_text) = line_text else {
                                // Keep parsed content even when its source is generated,
                                // discontiguous, or outside the input buffer.
                                result.push(Block::Paragraph(Paragraph {
                                    content: fallback_content(),
                                    source_info: source_info.clone(),
                                }));
                                emit_generic_warning(&mut error_collector_ref.borrow_mut());
                                continue;
                            };
                            let line_text = if line_text.starts_with(':') {
                                line_text
                            } else {
                                format!(":{line_text}")
                            };
                            let has_list_definition_body =
                                caption_has_list_definition_body(&line_text);
                            let literal = Inline::Str(Str {
                                text: line_text,
                                source_info: source_info.clone(),
                            });
                            // A broken pipe table was already reported at its
                            // header row, so its caption needs no warning.
                            let previous_was_broken_table = result.last().is_some_and(|block| {
                                has_cell_count_mismatch(
                                    block.source_info(),
                                    &error_collector_ref.borrow(),
                                )
                            });
                            if previous_was_broken_table {
                                // No warning
                            } else if previous_was_definition_term {
                                error_collector_ref.borrow_mut().add(
                                    DiagnosticMessageBuilder::warning(
                                        "Pandoc definition lists are not supported",
                                    )
                                    .with_code("Q-2-54")
                                    .with_location(source_info.clone())
                                    .problem(
                                        "This line follows a term and is parsed as a table caption. The line renders as literal text instead of a definition.",
                                    )
                                    .add_hint(
                                        "Use the supported `::: {.definition-list}` form, with one bullet per term and a nested bullet per definition.",
                                    )
                                    .add_hint(
                                        "If the colon is intentional literal text, escape it as `\\:`.",
                                    )
                                    .add_hint(
                                        "Run `qmd-syntax-helper convert -r definition-lists` to migrate definition lists automatically.",
                                    )
                                    .build(),
                                );
                            } else {
                                emit_generic_warning(&mut error_collector_ref.borrow_mut());
                            }
                            result.push(Block::Paragraph(Paragraph {
                                content: vec![literal],
                                source_info,
                            }));
                            if has_list_definition_body
                                && matches!(
                                    blocks.peek(),
                                    Some(Block::BulletList(_) | Block::OrderedList(_))
                                )
                            {
                                let list = blocks.next().expect("peeked list block");
                                let list_source = list.source_info().clone();
                                let list_text = parse_local_range(&list_source)
                                    .and_then(|(start, end)| input_bytes.get(start..end))
                                    .map(|bytes| {
                                        String::from_utf8_lossy(bytes)
                                            .trim_end_matches(['\r', '\n'])
                                            .to_string()
                                    });
                                if let Some(text) = list_text {
                                    result.push(Block::Paragraph(Paragraph {
                                        content: vec![Inline::Str(Str {
                                            text,
                                            source_info: list_source.clone(),
                                        })],
                                        source_info: list_source,
                                    }));
                                } else {
                                    result.push(list);
                                }
                            }
                        }
                    } else {
                        // Not a CaptionBlock, add it to result
                        result.push(block);
                    }
                }

                FilterResult(result, true)
            });
        let mut ctx = FilterContext::new();
        let pandoc_result = topdown_traverse(doc, &mut filter, &mut ctx);

        // Check if any errors were collected (before moving out of RefCell)
        let has_errors = error_collector_ref.borrow().has_errors();

        (pandoc_result, has_errors)
    };

    // Return based on whether errors were found
    if result.1 { Err(()) } else { Ok(result.0) }
}

/// Merge consecutive Str inlines.
///
/// Smart typography (dashes, ellipsis, apostrophes) is applied earlier, per
/// prose-str node, by `apply_smart_typography` — NOT here. Doing it per node is
/// what keeps escaped runs literal: `a\-\-b` arrives as separate single-hyphen
/// nodes, so merging them afterwards yields `a--b` rather than an en dash.
pub fn merge_strs(pandoc: Pandoc) -> Pandoc {
    let mut ctx = FilterContext::new();
    topdown_traverse(
        pandoc,
        &mut Filter::new().with_inlines(|inlines, _ctx| {
            let mut current_str: Option<String> = None;
            let mut current_source_info: Option<quarto_source_map::SourceInfo> = None;
            let mut result: Inlines = Vec::with_capacity(inlines.len());
            let mut did_merge = false;
            for inline in inlines {
                match inline {
                    Inline::Str(s) => {
                        if let Some(ref mut current) = current_str {
                            current.push_str(&s.text);
                            if let Some(ref mut info) = current_source_info {
                                *info = info.combine(&s.source_info);
                            }
                            did_merge = true;
                        } else {
                            current_str = Some(s.text);
                            current_source_info = Some(s.source_info);
                        }
                    }
                    _ => {
                        if let Some(current) = current_str.take() {
                            result.push(Inline::Str(Str {
                                text: current,
                                source_info: current_source_info
                                    .take()
                                    .unwrap_or_else(empty_source_info),
                            }));
                        }
                        result.push(inline);
                    }
                }
            }
            if let Some(current) = current_str {
                result.push(Inline::Str(Str {
                    text: current,
                    source_info: current_source_info.unwrap_or_else(empty_source_info),
                }));
            }

            // Apply abbreviation coalescing after merging strings
            let (coalesced_result, did_coalesce) = coalesce_abbreviations(result);
            did_merge = did_merge || did_coalesce;

            if did_merge {
                FilterResult(coalesced_result, true)
            } else {
                Unchanged(coalesced_result)
            }
        }),
        &mut ctx,
    )
}

// =============================================================================
// Plan 7g Phase 3 — math-with-attr Span source_info hull
// =============================================================================

/// Compute the tight source_info for a `quarto-math-with-attribute` Span.
///
/// The Span wraps a `$...$  {#id}` or `$$...$$ {#id}` expression and should
/// carry a single tight `Original` range covering the whole expression,
/// including the structural `{` space and `}` delimiters.
///
/// The old code called `math.source_info.combine(&attr_source.combine_all())`
/// which created a non-contiguous `Concat` with a `' {'` gap (non-whitespace
/// → `ScatteredConcat` in the tiling auditor). The correct hull is
/// `[math_start .. attr_content_end + 1]` where `+1` accounts for `}`.
///
/// Falls back to `combine` when source infos don't resolve to the same file.
///
/// # Drift amplifier — an ordering constraint, not a bug
///
/// Same constraint as [`hull_source_infos`], which carries the full note
/// (provenance audit § 4): the flat `Original` built below freezes whatever
/// offsets `math_si` and `attr_inline_si` reported and discards their
/// provenance chains. Fix producers before this consumer, and verify a
/// producer's provenance fix upstream of this call. Building the hull from
/// `preimage_in` rather than the `map_offset(0)`/`map_offset(length())` pair
/// is off the accessor rule (findings § 1) and latent for the same reason;
/// migration: `bd-ostgyku0`, which should re-derive the `+ 1` below rather
/// than carry it across.
///
/// **The `+ 1` is a hardcoded assumption, not a measurement.** This site ends
/// the hull at `attr_end + 1` on the belief that the closing `}` is the very
/// next raw byte after the attribute content. Nothing here checks that. It
/// holds only while (a) `attr_end` is a *raw-source* coordinate — the
/// `preimage_in` hull of a `Concat` attr is an offset claim only
/// (`quarto-source-map-0.1.3/src/source_info.rs:410-457`), so a
/// non-verbatim attr chain can put `attr_end` somewhere `}` does not follow —
/// and (b) the grammar never admits anything between the last attribute and
/// the brace. Whitespace, a trailing separator, or a future attribute form
/// that allows either would make the hull end one byte short or one byte into
/// the next token, silently. If the closing delimiter's own span becomes
/// reachable here, prefer it to the arithmetic.
fn math_with_attr_span_source_info(
    math_si: &SourceInfo,
    attr_inline_si: &SourceInfo,
    attr_source: &quarto_pandoc_types::AttrSourceInfo,
) -> SourceInfo {
    let hull = math_si.root_file_id().and_then(|fid: FileId| {
        let math_start = math_si.preimage_in(fid)?.start;
        // Resolve the attr content's file-level end. For a simple Original
        // (single id/class) preimage_in returns the range directly. For a
        // non-contiguous Concat (multi-component attr), take the max piece end.
        let attr_end =
            attr_inline_si
                .preimage_in(fid)
                .map(|r| r.end)
                .or_else(|| match attr_inline_si {
                    SourceInfo::Concat { pieces } => pieces
                        .iter()
                        .filter_map(|p| p.source_info.preimage_in(fid).map(|r| r.end))
                        .max(),
                    _ => None,
                })?;
        // +1: the closing '}' sits immediately after the attr content.
        Some(SourceInfo::original(fid, math_start, attr_end + 1))
    });
    hull.unwrap_or_else(|| {
        attr_source
            .combine_all()
            .map_or_else(|| math_si.clone(), |a| math_si.combine(&a))
    })
}

#[cfg(test)]
mod did_coalesce_tests {
    //! Regression for the `did_coalesce` function-scope bug: the flag was
    //! declared outside the `while` loop and never reset, so every `Str`
    //! *after* the first abbreviation-coalesce took the
    //! `start_info.combine(&end_info)` branch — i.e. `combine(self, self)`
    //! for a Str that didn't actually coalesce — producing a doubled-self
    //! `Concat` with `start_offset()==0`, `end_offset()==2*len`,
    //! `preimage_in()==None`. That corrupts provenance (wire-format /
    //! substring-invariant violations, attribution drops) and, on the
    //! incremental-writer path, drove crashes / lossy fallbacks.
    use super::*;
    use quarto_pandoc_types::{Inline, Space, Str};
    use quarto_source_map::{FileId, SourceInfo};

    fn s(text: &str, start: usize, end: usize) -> Inline {
        Inline::Str(Str {
            text: text.to_string(),
            source_info: SourceInfo::original(FileId(0), start, end),
        })
    }
    fn sp(start: usize, end: usize) -> Inline {
        Inline::Space(Space {
            source_info: SourceInfo::original(FileId(0), start, end),
        })
    }

    #[test]
    fn non_coalesced_str_after_abbreviation_keeps_its_original_source_info() {
        // "Dr. Smith wrote" — "Dr." coalesces with "Smith" (intended);
        // "wrote" does NOT coalesce and must keep its Original[10..15].
        let input = vec![
            s("Dr.", 0, 3),
            sp(3, 4),
            s("Smith", 4, 9),
            sp(9, 10),
            s("wrote", 10, 15),
        ];
        let (out, did) = coalesce_abbreviations(input);
        assert!(did, "the Dr.+Smith coalesce should be reported");

        // Find the Str whose text is "wrote".
        let wrote = out
            .iter()
            .find_map(|i| match i {
                Inline::Str(st) if st.text == "wrote" => Some(&st.source_info),
                _ => None,
            })
            .expect("'wrote' Str present in output");

        // It must retain its real range, NOT a doubled-self Concat.
        assert_eq!(
            (wrote.start_offset(), wrote.end_offset()),
            (10, 15),
            "non-coalesced 'wrote' must keep Original[10..15]; got {:?} (doubled-Concat bug?)",
            wrote
        );
        assert_eq!(
            wrote.preimage_in(FileId(0)),
            Some(10..15),
            "non-coalesced 'wrote' must have a real preimage, not None"
        );
    }
}
