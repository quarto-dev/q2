/*
 * treesitter.rs
 * Copyright (c) 2025 Posit, PBC
 */

use crate::pandoc::treesitter_utils;
use crate::pandoc::treesitter_utils::atx_heading::process_atx_heading;
use crate::pandoc::treesitter_utils::block_quote::process_block_quote;
use crate::pandoc::treesitter_utils::caption::process_caption;
use crate::pandoc::treesitter_utils::citation::process_citation;
use crate::pandoc::treesitter_utils::code_fence_content::process_code_fence_content;
use crate::pandoc::treesitter_utils::code_span_helpers::process_pandoc_code_span;
use crate::pandoc::treesitter_utils::commonmark_attribute::process_commonmark_attribute;
use crate::pandoc::treesitter_utils::document::process_document;
use crate::pandoc::treesitter_utils::editorial_div::process_editorial_div;
use crate::pandoc::treesitter_utils::editorial_marks::{
    process_delete, process_editcomment, process_highlight, process_insert,
};
use crate::pandoc::treesitter_utils::entity_reference::process_entity_reference;
use crate::pandoc::treesitter_utils::fenced_code_block::process_fenced_code_block;
use crate::pandoc::treesitter_utils::fenced_div_block::process_fenced_div_block;
use crate::pandoc::treesitter_utils::info_string::process_info_string;
use crate::pandoc::treesitter_utils::language_specifier::process_language_specifier;
use crate::pandoc::treesitter_utils::list_marker::process_list_marker;
use crate::pandoc::treesitter_utils::note_definition_fenced_block::process_note_definition_fenced_block;
use crate::pandoc::treesitter_utils::note_definition_para::process_note_definition_para;
use crate::pandoc::treesitter_utils::numeric_character_reference::process_numeric_character_reference;
use crate::pandoc::treesitter_utils::paragraph::process_paragraph;
use crate::pandoc::treesitter_utils::pipe_table::{
    check_pipe_table_cell_counts, process_pipe_table, process_pipe_table_cell,
    process_pipe_table_delimiter_cell, process_pipe_table_delimiter_row,
    process_pipe_table_header_or_row,
};
use crate::pandoc::treesitter_utils::postprocess::{merge_strs, postprocess};
use crate::pandoc::treesitter_utils::quote_helpers::process_quoted;
use crate::pandoc::treesitter_utils::section::process_section;
use crate::pandoc::treesitter_utils::shortcode::{
    process_shortcode, process_shortcode_naked_string, process_shortcode_number,
    process_shortcode_string, process_shortcode_string_arg,
};
use crate::pandoc::treesitter_utils::span_link_helpers::{
    ANGLE_BRACKET_URL_FIELD, decode_angle_bracket_destination, drop_trailing_soft_break,
    process_content_node, process_pandoc_image, process_pandoc_span, process_target,
};
use crate::pandoc::treesitter_utils::text_helpers::*;
use crate::pandoc::treesitter_utils::thematic_break::process_thematic_break;
use crate::pandoc::treesitter_utils::uri_autolink::process_uri_autolink;
use quarto_error_reporting::DiagnosticMessageBuilder;
use quarto_source_map::ProvenanceBuilder;

use crate::pandoc::ast_context::ASTContext;
use crate::pandoc::attr::AttrSourceInfo;
use crate::pandoc::block::{Block, Blocks, BulletList, OrderedList, Paragraph, Plain, RawBlock};
use crate::pandoc::inline::{
    Emph, Inline, InlineAttr, LineBreak, Link, Math, MathType, Note, NoteReference, QuoteType,
    RawInline, SoftBreak, Space, Str, Strikeout, Strong, Subscript, Superscript,
};
use crate::pandoc::list::{ListAttributes, ListNumberDelim, ListNumberStyle};
use crate::pandoc::location::{
    node_location, node_source_info_with_context, provenance_builder_with_context,
};
use crate::pandoc::pandoc::Pandoc;
use core::panic;
use once_cell::sync::Lazy;
use regex::Regex;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Number of times the shared whitespace-splitting regex (`\s+`) has been
/// compiled since process start. It must be **exactly 1** for the life of
/// the process, no matter how many tree-sitter nodes are visited.
///
/// Guards against re-introducing the per-node recompile bug (bd-2ercw),
/// where this regex was a function-local `Lazy<Regex>` and so was rebuilt
/// (and `\s+` recompiled) on every `native_visitor` call. A samply profile
/// of a 565-file website render attributed ~5% of all samples to the
/// regex NFA compiler under `native_visitor`. See
/// `claude-notes/plans/2026-06-01-render-perf-profiling.md`.
pub static WHITESPACE_RE_COMPILE_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Shared whitespace-splitting regex (`\s+`), compiled once for the whole
/// process. Hoisting this out of `native_visitor` (where it was a
/// function-local `Lazy<Regex>`) is the fix for bd-2ercw — see
/// [`WHITESPACE_RE_COMPILE_COUNT`].
static WHITESPACE_RE: Lazy<Regex> = Lazy::new(|| {
    WHITESPACE_RE_COMPILE_COUNT.fetch_add(1, Ordering::Relaxed);
    Regex::new(r"\s+").unwrap()
});

use crate::traversals::{DepthLimitExceeded, bottomup_traverse_concrete_tree_with_depth_limit};

use treesitter_utils::pandocnativeintermediate::PandocNativeIntermediate;

/// Parse anchor shorthand `<#identifier>` and return the identifier.
/// Returns None if the text doesn't match the pattern (empty id, contains whitespace or `>`).
fn parse_anchor_shorthand(text: &str) -> Option<&str> {
    let inner = text.strip_prefix("<#")?.strip_suffix('>')?;
    if inner.is_empty() || inner.contains(char::is_whitespace) || inner.contains('>') {
        return None;
    }
    Some(inner)
}

fn process_list(
    node: &tree_sitter::Node,
    children: Vec<(String, PandocNativeIntermediate)>,
    input_bytes: &[u8],
    context: &ASTContext,
) -> PandocNativeIntermediate {
    // CommonMark (https://spec.commonmark.org/0.31.2/#lists): a list is loose
    // if any two of its items are separated by a blank line, or if any item
    // directly contains two block-level elements with a blank line between
    // them; otherwise it is tight. Both clauses reduce to "is the source row
    // above this item / this block blank?" (`row_above_is_blank`): the row
    // above a block's first row is the previous block's last content row, a
    // blank line, or the list marker row. Blank lines inside a fenced code
    // block, a block quote or a sublist never sit directly above a sibling
    // block or item, so they do not count, as the spec requires (examples
    // 320-323).
    //
    // The grammar does not distinguish loose from tight; the blank lines
    // reach the tree as `block_continuation` tokens whose shape varies with
    // the surrounding blocks (bd-25ezfgs8), so the decision is made here on
    // the source rows, not on the token structure. Clause 2 is computed per
    // item by `process_list_item` (`list_item_has_blank_line_between_blocks`).
    let quote_depth = enclosing_block_quote_depth(node);
    let mut items_separated_by_blank = false;
    let mut seen_first_item = false;
    let child_count = u32::try_from(node.named_child_count()).unwrap();
    for i in 0..child_count {
        let child = node.named_child(i).unwrap();
        if child.kind() != "list_item" {
            continue;
        }
        if seen_first_item && row_above_is_blank(input_bytes, &child, quote_depth) {
            items_separated_by_blank = true;
            break;
        }
        seen_first_item = true;
    }

    let mut has_loose_item = items_separated_by_blank;
    let mut list_items: Vec<Blocks> = Vec::new();
    let mut is_ordered_list: Option<ListAttributes> = None;

    for (_, child) in children {
        // List markers are processed by native_visitor before reaching here,
        // so the children are IntermediateListItem values plus
        // block_continuation markers, which carry nothing.
        let PandocNativeIntermediate::IntermediateListItem(
            blocks,
            _range,
            ordered_list,
            item_has_blank_line_between_blocks,
        ) = child
        else {
            continue;
        };
        if is_ordered_list.is_none()
            && let attr @ Some(_) = ordered_list
        {
            is_ordered_list = attr
        }
        if item_has_blank_line_between_blocks {
            has_loose_item = true;
        }
        list_items.push(blocks);
    }

    let content = if has_loose_item {
        // the AST representation of a loose list is the same as what we've
        // been building, so just return it
        list_items
    } else {
        // In a tight list every Paragraph that is a direct child of an item
        // becomes a Plain (pandoc's commonmark reader and comrak agree), not
        // only the first one: `- a\n  # h\n  b` is Plain, Header, Plain.
        list_items
            .into_iter()
            .map(|blocks| {
                blocks
                    .into_iter()
                    .map(|block| match block {
                        Block::Paragraph(Paragraph {
                            content,
                            source_info,
                        }) => Block::Plain(Plain {
                            content,
                            source_info,
                        }),
                        other => other,
                    })
                    .collect()
            })
            .collect()
    };

    match is_ordered_list {
        Some(mut attr) => {
            // For example lists, use and update the global counter
            if attr.1 == ListNumberStyle::Example {
                let start_num = context.example_list_counter.get();
                attr.0 = start_num;
                // Increment counter by the number of items in this list
                context.example_list_counter.set(start_num + content.len());
            }
            PandocNativeIntermediate::IntermediateBlock(Block::OrderedList(Box::new(OrderedList {
                attr,
                content,
                source_info: node_source_info_with_context(node, context),
            })))
        }
        None => PandocNativeIntermediate::IntermediateBlock(Block::BulletList(BulletList {
            content,
            source_info: node_source_info_with_context(node, context),
        })),
    }
}

fn process_list_item(
    list_item_node: &tree_sitter::Node,
    children: Vec<(String, PandocNativeIntermediate)>,
    input_bytes: &[u8],
    context: &ASTContext,
) -> PandocNativeIntermediate {
    let mut list_attr: Option<ListAttributes> = None;
    let mut blocks: Vec<Block> = Vec::new();
    // GFM task-list marker (`[ ]` / `[x]`), captured with its source range so
    // the ballot-box Str below carries the exact bracket bytes — the
    // interactive-checkbox feature splices this range to toggle state.
    let mut task_marker: Option<(bool, quarto_source_map::Range)> = None;
    for (node, child) in children {
        if node == "block_continuation" {
            continue;
        }
        // Bullet-list markers carry no list-attribute payload (they map to
        // IntermediateUnknown); skip them by node name.
        if node == "list_marker_minus" || node == "list_marker_star" || node == "list_marker_plus" {
            continue;
        }
        if node == "task_list_marker_checked" || node == "task_list_marker_unchecked" {
            if let PandocNativeIntermediate::IntermediateUnknown(range) = child {
                task_marker = Some((node == "task_list_marker_checked", range));
            }
            continue;
        }
        if node == "list_marker_dot"
            || node == "list_marker_parenthesis"
            || node == "list_marker_example"
        {
            // this is an ordered list, so we need to set the flag
            let PandocNativeIntermediate::IntermediateOrderedListMarker(marker_number, _) = child
            else {
                panic!("Expected OrderedListMarker in list_item, got {:?}", child);
            };
            list_attr = Some((
                marker_number,
                match node.as_str() {
                    "list_marker_example" => ListNumberStyle::Example,
                    _ => ListNumberStyle::Decimal,
                },
                match node.as_str() {
                    "list_marker_parenthesis" => ListNumberDelim::OneParen,
                    "list_marker_dot" => ListNumberDelim::Period,
                    "list_marker_example" => ListNumberDelim::TwoParens,
                    _ => panic!("Unexpected list marker node: {}", node),
                },
            ));
            continue;
        }
        match child {
            PandocNativeIntermediate::IntermediateBlock(block) => blocks.push(block),
            // A list item may wrap its block content in a `section` node when
            // the item contains a heading (e.g. `* # Section 1`). Flatten the
            // section's blocks into the item, mirroring `process_section`.
            PandocNativeIntermediate::IntermediateSection(section) => blocks.extend(section),
            PandocNativeIntermediate::IntermediateMetadataString(text, range) => {
                // for now we assume it's metadata and emit it as a rawblock
                blocks.push(Block::RawBlock(Box::new(RawBlock {
                    format: "quarto_minus_metadata".to_string(),
                    text,
                    source_info: crate::pandoc::location::range_to_source_info_with_context(
                        &range, context,
                    ),
                })));
            }
            // Tokens with no AST-level meaning: tree-sitter ERROR nodes from
            // error recovery, fence delimiters, etc. all dispatch to
            // IntermediateUnknown (see the catch-all at the bottom of the
            // intermediate dispatcher). Safe to drop in a block container.
            PandocNativeIntermediate::IntermediateUnknown(_) => {}
            _ => panic!(
                "Unexpected intermediate in list_item child {:?}: {:?}",
                node, child
            ),
        }
    }
    // Prepend the task marker as Pandoc does: `Str "☐"`/`Str "☒"` + Space at
    // the head of the item's first Paragraph/Plain. The marker token's range
    // includes its required trailing whitespace char; split it so the Str
    // covers exactly the 3 bracket bytes and the Space covers the rest.
    if let Some((checked, range)) = task_marker {
        let bracket_end = quarto_source_map::Location {
            offset: range.start.offset + 3,
            row: range.start.row,
            column: range.start.column + 3,
        };
        let marker_source_info = crate::pandoc::location::range_to_source_info_with_context(
            &quarto_source_map::Range {
                start: range.start,
                end: bracket_end,
            },
            context,
        );
        let marker_str = Inline::Str(Str {
            text: if checked { "☒" } else { "☐" }.to_string(),
            source_info: marker_source_info.clone(),
        });
        let marker_space = Inline::Space(Space {
            source_info: crate::pandoc::location::range_to_source_info_with_context(
                &quarto_source_map::Range {
                    start: bracket_end,
                    end: range.end,
                },
                context,
            ),
        });
        match blocks.first_mut() {
            Some(Block::Paragraph(p)) => {
                p.content.splice(0..0, [marker_str, marker_space]);
            }
            Some(Block::Plain(p)) => {
                p.content.splice(0..0, [marker_str, marker_space]);
            }
            None => {
                // Empty task item (`- [ ] ` with nothing after the marker,
                // bd-2ydvebkc): Pandoc reads it as `Plain [Str "☐"]` — no
                // Space, since nothing follows. The Plain spans the bracket
                // bytes only, like the Str.
                blocks.push(Block::Plain(crate::pandoc::Plain {
                    content: vec![marker_str],
                    source_info: marker_source_info,
                }));
            }
            _ => {
                // The grammar only produces the marker before a paragraph;
                // if that invariant ever breaks, drop the marker rather
                // than panic.
            }
        }
    }
    let has_blank_line = list_item_has_blank_line_between_blocks(list_item_node, input_bytes);
    PandocNativeIntermediate::IntermediateListItem(
        blocks,
        node_location(list_item_node),
        list_attr,
        has_blank_line,
    )
}

/// Find the column at which interior lines of a `pandoc_display_math` node
/// "should" start — i.e. the cumulative block-continuation prefix width
/// imposed by all enclosing block-level containers (blockquotes, list
/// items, etc.). That width equals the start column of the nearest
/// enclosing `pandoc_paragraph` ancestor.
///
/// Walking the math node's own start column is *not* sufficient: when an
/// inline construct precedes `$$` on the opening line (e.g. `_$$`,
/// `[$$` for `quarto-math-with-attribute` Spans, `**$$`), the math
/// column overshoots the actual continuation prefix width and the strip
/// either mis-eats real content or fails to strip real prefix. The
/// paragraph's start column is constant across all interior lines of the
/// paragraph regardless of what precedes `$$` on the opening line, which
/// is what we want. This matches Pandoc's markdown reader behaviour.
///
/// Falls back to the math node's own column for the (theoretical) case
/// where no `pandoc_paragraph` ancestor is found. In practice display
/// math always sits inside a paragraph when it has multi-line body
/// content; single-line contexts like table cells / captions have no
/// interior lines to strip.
fn block_continuation_column(node: &tree_sitter::Node) -> usize {
    let mut current = *node;
    while let Some(parent) = current.parent() {
        if parent.kind() == "pandoc_paragraph" {
            return parent.start_position().column;
        }
        current = parent;
    }
    node.start_position().column
}

/// Strip the block-continuation prefix from each interior line of
/// display-math content (issue #181 / bd-q6ed; refined for bd-qpa2).
///
/// The grammar matches the math body as a single regex token, so any
/// continuation prefixes that enclosing blocks (blockquotes, list items,
/// etc.) would normally consume — `> ` per blockquote level, indentation
/// per list-item level — end up captured verbatim in the math text. The
/// qmd writer then re-prefixes every line on output, so the prefixes
/// double on round trip.
///
/// `start_col` is the cumulative block-continuation prefix width — i.e.
/// the column where math content should land on every interior line. It
/// is sourced from the enclosing `pandoc_paragraph` ancestor (see
/// `block_continuation_column`), not from the column of the opening `$$`
/// (which can be shifted by preceding inline constructs).
///
/// On every interior line of the math, the bytes at columns `0..start_col`
/// are the accumulated continuation prefix added by the chain of enclosing
/// blocks. We strip those bytes — but only if they look like continuation:
/// the only characters that ever appear in a continuation prefix are `>`,
/// space, and tab. Anything else means the line was matched via lazy
/// continuation (no explicit `> `), and we leave it alone rather than
/// chewing bytes off real content.
///
/// The first piece (between the opening `$$` and the first `\n`) is
/// content right after the delimiter, never a continuation line, and is
/// always left untouched.
///
/// Provenance: every kept byte is recorded on `builder` as `verbatim` and
/// every stripped gutter as a zero-length `replacement` (a deletion), so
/// `builder.finish()` yields a `SourceInfo` for the returned string whose
/// offsets map byte-for-byte into the source (`Math.text_source`,
/// bd-ieldbghj). `content_start` is the byte offset of `content[0]` in the
/// builder's coordinate space (the node offset of the byte after `$$`).
fn strip_continuation_prefix(
    content: &str,
    content_start: usize,
    start_col: usize,
    builder: &mut ProvenanceBuilder,
) -> String {
    if start_col == 0 {
        builder.verbatim(content_start..content_start + content.len());
        return content.to_string();
    }
    let mut result = String::with_capacity(content.len());
    let mut first = true;
    // Byte offset of `line`'s first byte, in the same coordinates as
    // `content_start`.
    let mut pos = content_start;
    for line in content.split('\n') {
        if first {
            result.push_str(line);
            builder.verbatim(pos..pos + line.len());
            first = false;
            pos += line.len() + 1;
            continue;
        }
        // The `\n` separator that `split` consumed sits at `pos - 1` and is
        // kept as-is.
        result.push('\n');
        builder.verbatim(pos - 1..pos);
        let line_bytes = line.as_bytes();
        let strip_n = std::cmp::min(start_col, line_bytes.len());
        let prefix_is_continuation = line_bytes[..strip_n]
            .iter()
            .all(|b| matches!(*b, b'>' | b' ' | b'\t'));
        if prefix_is_continuation {
            // The gutter is a deletion: source bytes with no content bytes.
            if strip_n > 0 {
                builder.replacement(pos..pos + strip_n, 0);
            }
            result.push_str(&line[strip_n..]);
            if strip_n < line.len() {
                builder.verbatim(pos + strip_n..pos + line.len());
            }
        } else {
            result.push_str(line);
            builder.verbatim(pos..pos + line.len());
        }
        pos += line.len() + 1;
    }
    result
}

/// Extract the body of a `pandoc_math` node, stripping delimiters and folding
/// each `pandoc_soft_break` child range down to a single literal `\n`.
///
/// The math node's byte range covers `$ ... $` and, for multi-line math
/// (bd-ilv8p), one or more `pandoc_soft_break` children whose ranges include
/// the line ending plus any enclosing block's continuation prefix (`> ` for
/// blockquotes, the indent for list items). Pandoc preserves the literal `\n`
/// in `Math InlineMath` text and strips the gutter, so we replace each
/// soft_break range with `\n` and append the text segments verbatim.
///
/// Returns the text together with its provenance (`Math.text_source`,
/// bd-ieldbghj): text segments are `verbatim` pieces; a soft break whose
/// source bytes are exactly `\n` is verbatim too, any other soft break (one
/// that swallowed a gutter, or a CRLF) is a `replacement` of its whole range
/// by the one `\n` it folds to, so that byte maps to the source line ending.
fn extract_inline_math_text(
    node: &tree_sitter::Node,
    input_bytes: &[u8],
    context: &ASTContext,
) -> (String, quarto_source_map::SourceInfo) {
    let start = node.start_byte();
    let end = node.end_byte();
    // Strip the opening / closing `$` (each is exactly 1 byte).
    let body_start = start + 1;
    let body_end = end - 1;
    debug_assert!(body_start <= body_end);

    let mut builder = provenance_builder_with_context(context, body_start);
    let mut text = String::new();
    let mut cursor = node.walk();
    if !cursor.goto_first_child() {
        // No structural children — single-line math.
        let bytes = &input_bytes[body_start..body_end];
        text.push_str(std::str::from_utf8(bytes).unwrap());
        builder.verbatim(body_start..body_end);
        return (text, builder.finish());
    }
    let mut byte_cursor = body_start;
    loop {
        let child = cursor.node();
        if child.kind() == "pandoc_soft_break" {
            // Append text from byte_cursor to child.start_byte, then `\n`.
            if child.start_byte() > byte_cursor {
                let bytes = &input_bytes[byte_cursor..child.start_byte()];
                text.push_str(std::str::from_utf8(bytes).unwrap());
                builder.verbatim(byte_cursor..child.start_byte());
            }
            text.push('\n');
            let break_range = child.start_byte()..child.end_byte();
            if &input_bytes[break_range.clone()] == b"\n" {
                builder.verbatim(break_range);
            } else {
                builder.replacement(break_range, 1);
            }
            byte_cursor = child.end_byte();
        }
        // Other kinds — including anonymous `$` delimiter tokens — are
        // outside the body range we care about. Skip them; trailing text
        // is recovered after the loop.
        if !cursor.goto_next_sibling() {
            break;
        }
    }
    // Append any trailing text up to the body end.
    if byte_cursor < body_end {
        let bytes = &input_bytes[byte_cursor..body_end];
        text.push_str(std::str::from_utf8(bytes).unwrap());
        builder.verbatim(byte_cursor..body_end);
    }
    (text, builder.finish())
}

/// Clause 2 of the CommonMark looseness rule for one item: is there a blank
/// line between two of the item's direct block children? Checks the source
/// row above every block after the first (`row_above_is_blank`); the first
/// block shares the marker's row or follows it directly. `section` wrappers
/// (an item that contains a heading) are flattened, as `process_list_item`
/// flattens them into the item's blocks.
fn list_item_has_blank_line_between_blocks(
    list_item_node: &tree_sitter::Node,
    input_bytes: &[u8],
) -> bool {
    let quote_depth = enclosing_block_quote_depth(list_item_node);
    let mut blocks = Vec::new();
    collect_list_item_blocks(list_item_node, &mut blocks);
    blocks
        .iter()
        .skip(1)
        .any(|block| row_above_is_blank(input_bytes, block, quote_depth))
}

/// The block-level children of a `list_item` node, in order, without the
/// marker and continuation tokens and with `section` wrappers flattened.
fn collect_list_item_blocks<'tree>(
    node: &tree_sitter::Node<'tree>,
    out: &mut Vec<tree_sitter::Node<'tree>>,
) {
    let child_count = u32::try_from(node.named_child_count()).unwrap();
    for i in 0..child_count {
        let child = node.named_child(i).unwrap();
        match child.kind() {
            "block_continuation"
            | "list_marker_minus"
            | "list_marker_star"
            | "list_marker_plus"
            | "list_marker_dot"
            | "list_marker_parenthesis"
            | "list_marker_example"
            | "task_list_marker_checked"
            | "task_list_marker_unchecked" => {}
            "section" => collect_list_item_blocks(&child, out),
            _ => out.push(child),
        }
    }
}

/// How many `pandoc_block_quote` nodes enclose `node`. Each one contributes a
/// `>` prefix that a blank line inside it still carries (`>` alone on a line
/// is a blank line of the quote's content, spec example 322).
fn enclosing_block_quote_depth(node: &tree_sitter::Node) -> usize {
    let mut depth = 0;
    let mut current = node.parent();
    while let Some(parent) = current {
        if parent.kind() == "pandoc_block_quote" {
            depth += 1;
        }
        current = parent.parent();
    }
    depth
}

/// Is the source row immediately above `node`'s first row a blank line, once
/// `quote_depth` enclosing block-quote prefixes are stripped?
///
/// A blank line is whitespace only (spaces, tabs, a stray `\r`), so an
/// indentation-only separator counts (bd-25ezfgs8, bd-i4xrcdqx). A `>`
/// belonging to an enclosing quote is stripped before the test; a `>` beyond
/// `quote_depth` is content (a block quote inside the item whose last line
/// is empty), and keeps the line non-blank.
fn row_above_is_blank(input_bytes: &[u8], node: &tree_sitter::Node, quote_depth: usize) -> bool {
    let start = node.start_position();
    if start.row == 0 {
        return false;
    }
    // tree-sitter columns are byte offsets, so this is the row's first byte
    // and the byte before it is the previous row's newline.
    let row_start = node.start_byte() - start.column;
    let Some(newline) = row_start.checked_sub(1) else {
        return false;
    };
    let prev_start = input_bytes[..newline]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1);
    is_blank_after_quote_prefixes(&input_bytes[prev_start..newline], quote_depth)
}

/// `line` is blank after skipping whitespace and up to `quote_depth` `>`
/// markers (each optionally surrounded by whitespace).
fn is_blank_after_quote_prefixes(line: &[u8], mut quote_depth: usize) -> bool {
    let mut i = 0;
    loop {
        while i < line.len() && matches!(line[i], b' ' | b'\t' | b'\r') {
            i += 1;
        }
        if quote_depth > 0 && i < line.len() && line[i] == b'>' {
            i += 1;
            quote_depth -= 1;
            continue;
        }
        break;
    }
    i == line.len()
}

// Standalone function to process intermediate inline elements into Inline objects
fn process_native_inline<T: Write>(
    node_name: String,
    child: PandocNativeIntermediate,
    whitespace_re: &Regex,
    inline_buf: &mut T,
    node_text_fn: impl Fn() -> String,
    node_source_info_fn: impl Fn() -> quarto_source_map::SourceInfo,
    context: &ASTContext,
) -> Inline {
    match child {
        PandocNativeIntermediate::IntermediateInline(inline) => inline,
        // Handle nested formatting elements that return multiple inlines
        // For example: strikeout nested inside subscript
        // We need to wrap them in a Span to return a single Inline
        PandocNativeIntermediate::IntermediateInlines(inlines) => {
            // If it's a single inline, just return it directly
            if inlines.len() == 1 {
                inlines.into_iter().next().unwrap()
            } else {
                // Multiple inlines need to be wrapped in a Span
                // This shouldn't normally happen in practice, but handle it gracefully
                use crate::pandoc::attr::{AttrSourceInfo, empty_attr};
                Inline::Span(Box::new(crate::pandoc::inline::Span {
                    attr: empty_attr(),
                    attr_source: AttrSourceInfo::new(None, Vec::new(), Vec::new()),
                    content: inlines,
                    source_info: node_source_info_fn(),
                }))
            }
        }
        PandocNativeIntermediate::IntermediateBaseText(text, range) => {
            if whitespace_re.find(&text).is_some() {
                Inline::Space(Space {
                    source_info: crate::pandoc::location::range_to_source_info_with_context(
                        &range, context,
                    ),
                })
            } else {
                Inline::Str(Str {
                    text: apply_smart_typography(text),
                    source_info: crate::pandoc::location::range_to_source_info_with_context(
                        &range, context,
                    ),
                })
            }
        }
        // as a special inline, we need to allow commonmark attributes
        // to show up in the document, so we can appropriately attach attributes
        // to headings and tables (through their captions) as needed
        //
        // see tests/cursed/002.qmd for why this cannot be parsed directly in
        // the block grammar.
        PandocNativeIntermediate::IntermediateAttr(attr, attr_source, source_info) => {
            Inline::Attr(Box::new(InlineAttr::new(attr, attr_source, source_info)))
        }
        PandocNativeIntermediate::IntermediateUnknown(range) => {
            writeln!(
                inline_buf,
                "Ignoring unexpected unknown node in native inline at ({}:{}): {:?}.",
                range.start.row + 1,
                range.start.column + 1,
                node_name
            )
            .unwrap();
            Inline::RawInline(Box::new(RawInline {
                format: "quarto-internal-leftover".to_string(),
                text: node_text_fn(),
                source_info: node_source_info_fn(),
            }))
        }
        other => {
            writeln!(
                inline_buf,
                "Ignoring unexpected unknown node in native_inline {:?}.",
                other
            )
            .unwrap();
            Inline::RawInline(Box::new(RawInline {
                format: "quarto-internal-leftover".to_string(),
                text: node_text_fn(),
                source_info: node_source_info_fn(),
            }))
        }
    }
}

/// Check before inline conversion drops standalone attributes (GH #1444, #1542).
/// On a span, link, image, code span, div or code block the specifier is a
/// child of that node, not of an inline container.
fn attribute_is_unattached(node: &tree_sitter::Node, empty: bool) -> bool {
    const INLINE_CONTAINERS: &[&str] = &[
        "pandoc_paragraph",
        "content", // span, link and image text; quotes; editorial marks
        "atx_heading",
        "caption",
        "pandoc_emph",
        "pandoc_strong",
        "pandoc_strikeout",
        "pandoc_superscript",
        "pandoc_subscript",
        "inline_note",
        "pipe_table_cell",
    ];
    let Some(parent) = node.parent() else {
        return false;
    };
    let parent_kind = parent.kind();
    if !INLINE_CONTAINERS.contains(&parent_kind) {
        return false;
    }

    let is_space = |n: &tree_sitter::Node| matches!(n.kind(), "pandoc_space" | "pandoc_soft_break");

    // `$x$ {}` / `$x${}`: postprocess wraps the math in a span.
    let mut prev = node.prev_sibling();
    // Preserve the accepted `*text*{.class}` syntax with no intervening space.
    if !empty && prev.is_some_and(|p| matches!(p.kind(), "pandoc_emph" | "pandoc_strong")) {
        return false;
    }
    if prev.as_ref().is_some_and(is_space) {
        prev = prev.and_then(|p| p.prev_sibling());
    }
    if prev.is_some_and(|p| matches!(p.kind(), "pandoc_math" | "pandoc_display_math")) {
        return false;
    }

    // Writers collect a trailing run of attributes on paragraphs and list
    // items (split_trailing_block_attr). Keep warning about literal {} there.
    let block_attrs = !empty && matches!(parent_kind, "pandoc_paragraph" | "pipe_table_cell");
    if block_attrs || matches!(parent_kind, "atx_heading" | "caption") {
        let mut next = node.next_sibling();
        while next.as_ref().is_some_and(|n| {
            is_space(n)
                || !n.is_named()
                || n.kind() == "block_continuation"
                || (block_attrs && n.kind() == "attribute_specifier")
        }) {
            next = next.and_then(|n| n.next_sibling());
        }
        if next.is_none() {
            return false;
        }
    }
    true
}

fn native_visitor<T: Write>(
    buf: &mut T,
    node: &tree_sitter::Node,
    children: Vec<(String, PandocNativeIntermediate)>,
    input_bytes: &[u8],
    context: &ASTContext,
    error_collector: &mut crate::utils::diagnostic_collector::DiagnosticCollector,
) -> PandocNativeIntermediate {
    // TODO What sounded like a good idea with two buffers
    // is becoming annoying now...
    let mut inline_buf = Vec::<u8>::new();
    let link_buf = Vec::<u8>::new();
    let image_buf = Vec::<u8>::new();

    let node_text = || node.utf8_text(input_bytes).unwrap().to_string();

    let node_source_info_fn = || node_source_info_with_context(node, context);
    let native_inline = |(node_name, child)| {
        process_native_inline(
            node_name,
            child,
            &WHITESPACE_RE,
            &mut inline_buf,
            node_text,
            node_source_info_fn,
            context,
        )
    };

    let result = match node.kind() {
        "fenced_div_note_id" => create_base_text_from_node_text(node, input_bytes),
        "document" => process_document(node, children, context),
        "metadata" => {
            // The grammar exposes the YAML between the `---` delimiters as
            // the `body` field (a `yaml` node), so the text and range come
            // straight from the parse — never re-derived from the node text,
            // which is how a `---` inside a value once truncated the
            // metadata (bd-mjo6ao32, GH #671). A `metadata` node without a
            // body only arises from error recovery; the parse error is
            // already reported, so treat it as an empty block.
            let (text, range) = match node.child_by_field_name("body") {
                Some(body) => (
                    body.utf8_text(input_bytes).unwrap().to_string(),
                    node_location(&body),
                ),
                None => (String::new(), node_location(node)),
            };
            PandocNativeIntermediate::IntermediateMetadataString(text, range)
        }
        "section" => process_section(node, children, context),
        "pandoc_paragraph" => {
            check_pipe_table_cell_counts(node, input_bytes, context, error_collector);
            process_paragraph(node, children, input_bytes, context)
        }
        "atx_heading" => process_atx_heading(node, children, context),
        "atx_h1_marker" | "atx_h2_marker" | "atx_h3_marker" | "atx_h4_marker" | "atx_h5_marker"
        | "atx_h6_marker" => {
            // Marker nodes - these are processed by the parent atx_heading node
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "task_list_marker_checked" | "task_list_marker_unchecked" => {
            // Task-list markers are consumed by the parent list_item
            // (process_list_item reads the checked state from the node name
            // and the range from this intermediate).
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "$" | "$$" => {
            // Math delimiters - these are processed by parent math nodes
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "-" | "pipe_table_align_left" | "pipe_table_align_right" => {
            // Pipe-table delimiter-row tokens: the anonymous dashes and the
            // aliased alignment colons of `pipe_table_delimiter_cell`.
            // `process_pipe_table_delimiter_cell` reads them by node name and
            // ignores the intermediate, so without an arm they fell through
            // to the catch-all below and each one wrote an "Unhandled node
            // kind" trace line (GH #847, bd-okfxemnj). The delimiter row is
            // the only place a bare `-` token reaches this visitor: list
            // markers and thematic breaks are named nodes, and hyphens in
            // text, link destinations, titles and autolinks are folded into
            // their parent's token (checked with `pampa -v` on the unfixed
            // tree; see the plan's investigation notes).
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "![" => {
            // Image opener, consumed by `process_pandoc_image` (which skips
            // every child it does not read by name). Same situation as the
            // delimiter-row tokens above.
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "pandoc_math" => {
            // Extract math content (text between $ delimiters).
            //
            // Node structure: '$' text_segment (pandoc_soft_break text_segment)* '$'
            // — the multi-line case (bd-ilv8p) puts pandoc_soft_break children
            // between text segments, with each break's byte range covering the
            // line ending plus any block-continuation gutter (e.g. `> ` for
            // blockquotes, the indent for list items). Pandoc preserves the
            // literal `\n` in the math text and strips the gutter, so we
            // collapse each pandoc_soft_break range to a single `\n`.
            let (text, text_source) = extract_inline_math_text(node, input_bytes, context);

            PandocNativeIntermediate::IntermediateInline(Inline::Math(Box::new(Math {
                math_type: MathType::InlineMath,
                text,
                source_info: node_source_info_with_context(node, context),
                text_source: Some(text_source),
            })))
        }
        "pandoc_display_math" => {
            // Extract display math content (text between $$ delimiters)
            // Node structure: '$$' content '$$'
            // Get the full text and strip the delimiters
            let full_text = node.utf8_text(input_bytes).unwrap();
            let content = &full_text[2..full_text.len() - 2]; // Strip leading and trailing $$

            // The grammar matches the math body as a single regex token, so any
            // block-continuation prefix that enclosing blocks (blockquotes,
            // list items, etc.) would normally consume is captured verbatim
            // on interior lines. Strip those prefix bytes column-wise so the
            // qmd writer doesn't double-prefix on round trip (issue #181 /
            // bd-q6ed). The strip width comes from the enclosing paragraph,
            // not the math node, so that inline constructs preceding `$$`
            // on the opening line (e.g. `_`, `[`, `**`) don't shift the
            // column away from the true continuation prefix width (bd-qpa2).
            let start_col = block_continuation_column(node);
            // `content` starts right after the opening `$$`.
            let content_start = node.start_byte() + 2;
            let mut builder = provenance_builder_with_context(context, content_start);
            let text = strip_continuation_prefix(content, content_start, start_col, &mut builder);

            PandocNativeIntermediate::IntermediateInline(Inline::Math(Box::new(Math {
                math_type: MathType::DisplayMath,
                text,
                source_info: node_source_info_with_context(node, context),
                text_source: Some(builder.finish()),
            })))
        }
        "pandoc_str" => {
            // Tree-sitter may include leading ASCII whitespace in the
            // pandoc_str node when it wraps the external `_pandoc_literal_str`
            // token (bd-j9cf for `<`, bd-star-as-str-qigl02pz for `*` `_`
            // `~` `^`): the block-level scanner consumes preceding
            // whitespace before dispatching into the character handlers,
            // so the chomped whitespace ends up inside the reported token
            // range. Split it back out into a leading Space inline so
            // siblings round-trip cleanly. Regular pandoc_str text never
            // has leading ASCII whitespace (PANDOC_REGEX_STR does not match
            // space at the start), so this split is a no-op for the common
            // case.
            //
            // Note: we deliberately do NOT trim *trailing* ASCII whitespace
            // here. Backslash-space escapes (`\<space>`) match the regex
            // `\\.` and produce a two-character pandoc_str whose trailing
            // byte is a real space — `process_backslash_escapes` then turns
            // the escape into a non-breaking space (U+00A0). Stripping the
            // trailing space would lose the escape's payload. See
            // crates/pampa/tests/test_treesitter_refactoring.rs
            // (`test_backslash_space_becomes_nbsp` and friends, bd-1aip).
            //
            // ASCII-only by intent: per Pandoc-compat policy in
            // claude-notes/plans/2026-04-30-unicode-whitespace-handling.md
            // (bd-rmx3, bd-8oe4), non-ASCII whitespace is content, not
            // whitespace, so it must not be peeled off into a Space node here.
            let raw_text = node.utf8_text(input_bytes).unwrap();
            let leading_ws = raw_text.len()
                - raw_text
                    .trim_start_matches(|c: char| c.is_ascii_whitespace())
                    .len();

            if leading_ws == 0 {
                let text = process_backslash_escapes(raw_text.to_string());
                PandocNativeIntermediate::IntermediateInline(Inline::Str(Str {
                    text: apply_smart_typography(text),
                    source_info: node_source_info_with_context(node, context),
                }))
            } else {
                let node_range = node_location(node);
                let mut result = Vec::new();

                let space_range = quarto_source_map::Range {
                    start: node_range.start,
                    end: quarto_source_map::Location {
                        offset: node_range.start.offset + leading_ws,
                        row: node_range.start.row,
                        column: node_range.start.column + leading_ws,
                    },
                };
                result.push(Inline::Space(Space {
                    source_info: crate::pandoc::location::range_to_source_info_with_context(
                        &space_range,
                        context,
                    ),
                }));

                let inner = &raw_text[leading_ws..];
                if !inner.is_empty() {
                    let text = process_backslash_escapes(inner.to_string());
                    let str_range = quarto_source_map::Range {
                        start: quarto_source_map::Location {
                            offset: node_range.start.offset + leading_ws,
                            row: node_range.start.row,
                            column: node_range.start.column + leading_ws,
                        },
                        end: node_range.end,
                    };
                    result.push(Inline::Str(Str {
                        text: apply_smart_typography(text),
                        source_info: crate::pandoc::location::range_to_source_info_with_context(
                            &str_range, context,
                        ),
                    }));
                }

                PandocNativeIntermediate::IntermediateInlines(result)
            }
        }
        "numeric_character_reference" => {
            process_numeric_character_reference(node, input_bytes, context)
        }
        "entity_reference" => process_entity_reference(node, input_bytes, context),
        "autolink" => process_uri_autolink(node, input_bytes, context, error_collector),
        "pandoc_space" => PandocNativeIntermediate::IntermediateInline(Inline::Space(Space {
            source_info: node_source_info_with_context(node, context),
        })),
        "pandoc_soft_break" => {
            // Check if this is a hard line break (2+ trailing spaces before newline)
            // The soft_break node contains the spaces (if any) + the newline
            let start_byte = node.start_byte();
            let end_byte = node.end_byte();

            // Count consecutive spaces from the start of the node
            let mut trailing_spaces = 0;
            for i in start_byte..end_byte {
                if input_bytes[i] == b' ' {
                    trailing_spaces += 1;
                } else {
                    break; // Stop at newline or other character
                }
            }

            // Hard line break requires 2+ trailing spaces
            if trailing_spaces >= 2 {
                PandocNativeIntermediate::IntermediateInline(Inline::LineBreak(LineBreak {
                    source_info: node_source_info_with_context(node, context),
                }))
            } else {
                PandocNativeIntermediate::IntermediateInline(Inline::SoftBreak(SoftBreak {
                    source_info: node_source_info_with_context(node, context),
                }))
            }
        }
        "pandoc_line_break" => {
            // Explicit backslash-newline line break
            PandocNativeIntermediate::IntermediateInline(Inline::LineBreak(LineBreak {
                source_info: node_source_info_with_context(node, context),
            }))
        }
        "emphasis_delimiter" => {
            // This is a marker node, we don't need to process it
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "pandoc_emph" => process_inline_with_delimiter_spaces(
            node,
            children,
            "emphasis_delimiter",
            input_bytes,
            context,
            native_inline,
            |inlines, source_info| {
                Inline::Emph(Emph {
                    content: inlines,
                    source_info,
                })
            },
        ),
        "strong_emphasis_delimiter" => {
            // This is a marker node, we don't need to process it
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "pandoc_strong" => process_inline_with_delimiter_spaces(
            node,
            children,
            "strong_emphasis_delimiter",
            input_bytes,
            context,
            native_inline,
            |inlines, source_info| {
                Inline::Strong(Strong {
                    content: inlines,
                    source_info,
                })
            },
        ),
        "strikeout_delimiter" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "pandoc_strikeout" => process_inline_with_delimiter_spaces(
            node,
            children,
            "strikeout_delimiter",
            input_bytes,
            context,
            native_inline,
            |inlines, source_info| {
                Inline::Strikeout(Strikeout {
                    content: inlines,
                    source_info,
                })
            },
        ),
        "superscript_delimiter" => {
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "pandoc_superscript" => process_inline_with_delimiter_spaces(
            node,
            children,
            "superscript_delimiter",
            input_bytes,
            context,
            native_inline,
            |inlines, source_info| {
                Inline::Superscript(Superscript {
                    content: inlines,
                    source_info,
                })
            },
        ),
        "subscript_delimiter" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "pandoc_subscript" => process_inline_with_delimiter_spaces(
            node,
            children,
            "subscript_delimiter",
            input_bytes,
            context,
            native_inline,
            |inlines, source_info| {
                Inline::Subscript(Subscript {
                    content: inlines,
                    source_info,
                })
            },
        ),
        // Editorial marks
        "insert_delimiter" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "insert" => process_insert(node, children, input_bytes, context),
        "delete_delimiter" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "delete" => process_delete(node, children, input_bytes, context),
        "highlight_delimiter" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "highlight" => process_highlight(node, children, input_bytes, context),
        "edit_comment_delimiter" => {
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "edit_comment" => process_editcomment(node, children, input_bytes, context),
        // Shortcode nodes
        "shortcode_delimiter" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "shortcode_name" => process_shortcode_string_arg(node, input_bytes, context),
        "shortcode_naked_string" => process_shortcode_naked_string(node, input_bytes, context),
        "shortcode_string" => {
            // Extract the quoted text by getting the full node text and stripping quotes
            // The grammar uses anonymous rules (_commonmark_*_quote_string) so there are
            // no named children - we must extract and strip quotes ourselves
            // extract_quoted_text returns only the decoded string. The
            // quote-inclusive node span is recomputed independently by
            // process_shortcode_string (paired with the decoded string in
            // the IntermediateShortcodeArg it returns); no consumer offsets
            // into that range — ShortcodeArg::String carries no SourceInfo
            // at all, so shortcode_resolve.rs's readers of it
            // (crates/quarto-core/src/transforms/shortcode_resolve.rs:135,
            // :171, :837, :848, :2236, :2269) only ever see the string.
            let extract_quoted_text = || {
                let full_text = node.utf8_text(input_bytes).unwrap();
                // Strip surrounding quotes and unescape internal escaped quotes
                // The grammar recognizes \" in double-quoted and \' in single-quoted strings
                if full_text.starts_with('"') && full_text.ends_with('"') {
                    let inner = &full_text[1..full_text.len() - 1];
                    inner.replace("\\\"", "\"")
                } else if full_text.starts_with('\'') && full_text.ends_with('\'') {
                    let inner = &full_text[1..full_text.len() - 1];
                    inner.replace("\\'", "'")
                } else {
                    full_text.to_string()
                }
            };
            process_shortcode_string(&extract_quoted_text, node, context)
        }
        "shortcode_number" => process_shortcode_number(node, input_bytes, context),
        "shortcode" | "shortcode_escaped" => {
            process_shortcode(node, children, input_bytes, context)
        }
        // Citation nodes
        "citation_delimiter" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "citation_id_author_in_text" => {
            let id = node.utf8_text(input_bytes).unwrap().to_string();
            let range = node_location(node);
            PandocNativeIntermediate::IntermediateBaseText(id, range)
        }
        "citation_id_suppress_author" => {
            let id = node.utf8_text(input_bytes).unwrap().to_string();
            let range = node_location(node);
            PandocNativeIntermediate::IntermediateBaseText(id, range)
        }
        "citation" => {
            let node_text = || node.utf8_text(input_bytes).unwrap().to_string();
            process_citation(node, node_text, children, context)
        }
        "code_span_delimiter" => {
            // Marker node, no processing needed
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "pandoc_code_span" => process_pandoc_code_span(node, children, input_bytes, context),
        // Inline note nodes
        "inline_note_delimiter" => {
            // Marker node, no processing needed
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "inline_note" => {
            // Collect inline content from children (excluding delimiters)
            let mut inlines: Vec<Inline> = Vec::new();
            for (node_name, child) in children {
                if node_name == "inline_note_delimiter" {
                    continue; // Skip delimiter markers
                }
                match child {
                    PandocNativeIntermediate::IntermediateInline(inline) => inlines.push(inline),
                    PandocNativeIntermediate::IntermediateInlines(mut inner_inlines) => {
                        inlines.append(&mut inner_inlines);
                    }
                    _ => {} // Ignore other types
                }
            }

            drop_trailing_soft_break(&mut inlines);

            // Wrap inlines in a Paragraph block, then wrap in Note inline
            PandocNativeIntermediate::IntermediateInline(Inline::Note(Note {
                content: vec![Block::Paragraph(Paragraph {
                    content: inlines,
                    source_info: node_source_info_with_context(node, context),
                })],
                source_info: node_source_info_with_context(node, context),
            }))
        }
        // Note reference node
        "inline_note_reference" => {
            // Extract the note reference text (e.g., " [^id]" or "[^id]")
            // Tree-sitter may include leading whitespace in the node
            let text = node.utf8_text(input_bytes).unwrap();

            // Check for leading whitespace before trimming.
            // ASCII-only by intent: per Pandoc-compat policy in
            // claude-notes/plans/2026-04-30-unicode-whitespace-handling.md
            // (bd-rmx3, bd-8oe4), non-ASCII whitespace is content, not
            // whitespace, so it must not be peeled off into a Space node here.
            let has_leading_space = text.starts_with(|c: char| c.is_ascii_whitespace());

            // Trim to extract the actual reference
            let trimmed = text.trim_ascii();

            // Verify format and extract ID
            if trimmed.starts_with("[^") && trimmed.ends_with(']') {
                let id = trimmed[2..trimmed.len() - 1].to_string();

                // Calculate the adjusted source range for the note reference
                // If there's leading space, the note ref should start after the space
                let space_len = text.len() - trimmed.len();
                let note_ref_start_byte = node.start_byte() + space_len;
                let note_ref_start_pos = node.start_position();

                let note_ref_range = quarto_source_map::Range {
                    start: quarto_source_map::Location {
                        offset: note_ref_start_byte,
                        row: note_ref_start_pos.row,
                        column: note_ref_start_pos.column + space_len,
                    },
                    end: quarto_source_map::Location {
                        offset: node.end_byte(),
                        row: node.end_position().row,
                        column: node.end_position().column,
                    },
                };

                let note_ref = Inline::NoteReference(NoteReference {
                    id,
                    source_info: crate::pandoc::location::range_to_source_info_with_context(
                        &note_ref_range,
                        context,
                    ),
                });

                // Build result with leading Space if needed to distinguish
                // "Hi [^ref]" from "Hi[^ref]"
                if has_leading_space {
                    // Calculate space range (from node start to note ref start)
                    let space_range = quarto_source_map::Range {
                        start: quarto_source_map::Location {
                            offset: node.start_byte(),
                            row: node.start_position().row,
                            column: node.start_position().column,
                        },
                        end: quarto_source_map::Location {
                            offset: note_ref_start_byte,
                            row: note_ref_start_pos.row,
                            column: note_ref_start_pos.column + space_len,
                        },
                    };
                    PandocNativeIntermediate::IntermediateInlines(vec![
                        Inline::Space(Space {
                            source_info: crate::pandoc::location::range_to_source_info_with_context(
                                &space_range,
                                context,
                            ),
                        }),
                        note_ref,
                    ])
                } else {
                    PandocNativeIntermediate::IntermediateInline(note_ref)
                }
            } else {
                // Shouldn't happen with tree-sitter grammar, but handle gracefully
                eprintln!(
                    "Warning: unexpected inline_note_reference format: '{}'",
                    trimmed
                );
                PandocNativeIntermediate::IntermediateUnknown(node_location(node))
            }
        }
        // Note definition nodes
        "ref_id_specifier" => {
            // Extract the ref ID specifier text (e.g., "[^id]:")
            let text = node.utf8_text(input_bytes).unwrap().to_string();
            PandocNativeIntermediate::IntermediateBaseText(text, node_location(node))
        }
        "inline_ref_def" => process_note_definition_para(node, children, context),
        // Quote-related nodes
        "single_quote" | "double_quote" => {
            // Delimiter nodes for quotes - marker only
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "pandoc_single_quote" => process_quoted(
            node,
            children,
            QuoteType::SingleQuote,
            "single_quote",
            input_bytes,
            context,
        ),
        "pandoc_double_quote" => process_quoted(
            node,
            children,
            QuoteType::DoubleQuote,
            "double_quote",
            input_bytes,
            context,
        ),
        "content" => process_content_node(node, children),
        // Attribute-related nodes
        "{" | "}" | "=" => {
            // Delimiter nodes for attributes - marker only
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "attribute_id" => {
            // Extract ID, strip leading '#'
            let text = node.utf8_text(input_bytes).unwrap();
            let id = if text.starts_with('#') {
                &text[1..]
            } else {
                text
            };
            PandocNativeIntermediate::IntermediateBaseText(id.to_string(), node_location(node))
        }
        "attribute_class" => {
            // Extract class, strip leading '.'
            let text = node.utf8_text(input_bytes).unwrap();
            let class = if text.starts_with('.') {
                &text[1..]
            } else {
                text
            };
            PandocNativeIntermediate::IntermediateBaseText(class.to_string(), node_location(node))
        }
        "key_value_key" => {
            // Extract key name and trim whitespace. The range must be trimmed in
            // lockstep: `key_value_key` is the external `KEY_SPECIFIER` token, and
            // the 2nd+ same-line pair in `{a=1 bb=2}` absorbs the separator, so the
            // raw node spans `" bb"` while the text is `"bb"` (bd-1d6io, §P1).
            let text = node.utf8_text(input_bytes).unwrap().trim().to_string();
            PandocNativeIntermediate::IntermediateBaseText(
                text,
                crate::pandoc::location::tight_node_location(node, input_bytes),
            )
        }
        "key_value_value" => {
            // Extract value, strip quotes if present. `extract_quoted_text`
            // also hands back the *content* provenance of the decoded
            // value, which is what downstream consumers offset into (the
            // raw node span includes the quotes and over-counts every
            // collapsed escape).
            let text = node.utf8_text(input_bytes).unwrap();
            let (value, content_source) =
                extract_quoted_text_with_context(text, context, node.start_byte());
            PandocNativeIntermediate::IntermediateDecodedText(value, content_source)
        }
        "key_value_specifier" => {
            // Collect key and value from children
            let mut key = String::new();
            let mut value = String::new();
            let mut key_range = node_location(node);
            // Fallback for a specifier with no `key_value_value` child:
            // the whole specifier node, rooted like every other span of this
            // parse (under `parent_source_info` when there is one).
            let mut value_source = crate::pandoc::location::range_to_source_info_with_context(
                &node_location(node),
                context,
            );

            for (node_name, child) in children {
                match node_name.as_str() {
                    "key_value_key" => {
                        if let PandocNativeIntermediate::IntermediateBaseText(text, range) = child {
                            key = text;
                            key_range = range;
                        }
                    }
                    "key_value_value" => {
                        if let PandocNativeIntermediate::IntermediateDecodedText(text, source) =
                            child
                        {
                            value = text;
                            value_source = source;
                        }
                    }
                    "=" => {} // Ignore delimiter
                    _ => {}
                }
            }

            PandocNativeIntermediate::IntermediateKeyValueSpec(vec![(
                key,
                value,
                key_range,
                value_source,
            )])
        }
        "commonmark_specifier" => {
            // Process commonmark attributes (id, classes, key-value pairs)
            let span = node_source_info_with_context(node, context);
            process_commonmark_attribute(children, context, span)
        }
        "unnumbered_specifier" => {
            // Process {-} syntax as "unnumbered" class
            use hashlink::LinkedHashMap;

            let attr = (
                String::new(),
                vec!["unnumbered".to_string()],
                LinkedHashMap::new(),
            );

            let span = node_source_info_with_context(node, context);
            let mut attr_source = AttrSourceInfo::empty();
            attr_source.classes.push(Some(span.clone()));

            PandocNativeIntermediate::IntermediateAttr(attr.into(), attr_source, span)
        }
        "attribute_specifier" => {
            // Filter out delimiter nodes and pass through the relevant child result
            // language_specifier can return IntermediateBaseText (simple {python})
            // or IntermediateAttr (with attributes like {python #id .class})
            for (node_name, child) in children {
                if node_name == "commonmark_specifier" {
                    if attribute_is_unattached(node, false) {
                        error_collector.add(
                            DiagnosticMessageBuilder::error("Unattached attribute")
                                .with_code("Q-2-66")
                                .with_location(node_source_info_with_context(node, context))
                                .problem("This attribute has nothing to attach to.")
                                .add_hint("To style text, use a span like `[text]{.class}`. To show the braces literally, escape them or use a code span.")
                                .build(),
                        );
                    }
                    return child; // Should be IntermediateAttr
                } else if node_name == "raw_specifier" {
                    return child; // Should be IntermediateRawFormat
                } else if node_name == "language_specifier" {
                    return child; // IntermediateBaseText or IntermediateAttr
                } else if node_name == "unnumbered_specifier" {
                    return child; // Should be IntermediateAttr with "unnumbered" class
                }
            }
            // If no commonmark_specifier or raw_specifier found, return empty attr
            if attribute_is_unattached(node, true) {
                error_collector.add(
                    DiagnosticMessageBuilder::warning("Empty attribute attached to nothing")
                        .with_code("Q-2-64")
                        .with_location(node_source_info_with_context(node, context))
                        .problem(
                            "This `{}` is an empty attribute that is not attached to any element, so it is removed from the output.",
                        )
                        .add_hint(
                            "To write literal braces, escape them as `\\{\\}` or put them in a code span.",
                        )
                        .build(),
                );
            }
            use hashlink::LinkedHashMap;
            PandocNativeIntermediate::IntermediateAttr(
                (String::new(), vec![], LinkedHashMap::new()).into(),
                AttrSourceInfo::empty(),
                node_source_info_with_context(node, context),
            )
        }
        // Link, span, and image-related nodes
        "[" | "]" | "](" | ")" => {
            // Delimiter nodes for links/spans/images - marker only
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "url" => {
            let text = node.utf8_text(input_bytes).unwrap();
            if node
                .parent()
                .and_then(|p| p.child_by_field_name(ANGLE_BRACKET_URL_FIELD))
                .is_some_and(|n| n.id() == node.id())
            {
                // `[x](<a b.png>)` (bd-angle-link-dest-qkqkegqo): decode as
                // Pandoc does, and narrow the range to the bracket contents.
                // The token cannot span lines, so column arithmetic is safe.
                let mut range = node_location(node);
                range.start.offset += 1;
                range.start.column += 1;
                range.end.offset -= 1;
                range.end.column -= 1;
                PandocNativeIntermediate::IntermediateBaseText(
                    decode_angle_bracket_destination(text),
                    range,
                )
            } else {
                // Bare URL: extract text directly
                PandocNativeIntermediate::IntermediateBaseText(
                    text.to_string(),
                    node_location(node),
                )
            }
        }
        "title" => {
            // Extract title text, strip quotes. As with `key_value_value`,
            // the span we keep is the decoded title's content provenance,
            // not the quote-inclusive raw node range.
            let text = node.utf8_text(input_bytes).unwrap();
            let (title, content_source) =
                extract_quoted_text_with_context(text, context, node.start_byte());
            PandocNativeIntermediate::IntermediateDecodedText(title, content_source)
        }
        "target" => process_target(children),
        "pandoc_span" => process_pandoc_span(node, children, context),
        "pandoc_image" => process_pandoc_image(node, children, context),
        "note_definition_fenced_block" => {
            process_note_definition_fenced_block(node, children, context)
        }
        "code_fence_content" => process_code_fence_content(node, children, input_bytes, context),
        "fenced_code_block_delimiter" => {
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "list_marker_parenthesis" | "list_marker_dot" | "list_marker_example" => {
            process_list_marker(node, input_bytes, context)
        }
        // These are marker nodes, we don't need to do anything with them
        "block_quote_marker" | "list_marker_minus" | "list_marker_star" | "list_marker_plus" => {
            PandocNativeIntermediate::IntermediateUnknown(node_location(node))
        }
        "pandoc_list" => process_list(node, children, input_bytes, context),
        "list_item" => process_list_item(node, children, input_bytes, context),
        "info_string" => process_info_string(node, input_bytes, context),
        "language_specifier" => process_language_specifier(node, children, input_bytes, context),
        "raw_specifier" => {
            // Extract raw format from raw_specifier node (e.g., "=html")
            let text = std::str::from_utf8(&input_bytes[node.byte_range()])
                .unwrap()
                .to_string();
            // Remove the leading '=' to get the format name
            let format = text.strip_prefix('=').unwrap_or(&text).to_string();
            let source_info = node_source_info_with_context(node, context);
            let range = crate::pandoc::location::source_info_to_qsm_range_or_fallback(
                &source_info,
                context,
            );
            PandocNativeIntermediate::IntermediateRawFormat(format, range)
        }
        "block_continuation" => PandocNativeIntermediate::IntermediateUnknown(node_location(node)),
        "pandoc_block_quote" => process_block_quote(node, children, context),
        "pandoc_horizontal_rule" => process_thematic_break(node, context),
        "pandoc_code_block" => {
            let result = process_fenced_code_block(node, children, context);

            // Q-2-36: reject knitr-style chunk headers like {r echo=FALSE}.
            // The grammar accepts the language token + space-separated kv form
            // structurally; we catch it here and emit a parse error. The
            // Pandoc class form {.r echo=FALSE} is intentionally still valid
            // and is excluded by the literal-braces check on classes[0].
            if let PandocNativeIntermediate::IntermediateBlock(Block::CodeBlock(ref cb)) = result {
                let (ref _id, ref classes, ref attrs) = *cb.attr;

                let has_only_braced_language =
                    classes.len() == 1 && classes[0].starts_with('{') && classes[0].ends_with('}');
                let has_key_value_attrs = !attrs.is_empty();

                if has_only_braced_language && has_key_value_attrs {
                    // Clip the highlight to just the header line. cb.source_info
                    // spans the whole fenced block; the offending shape is in
                    // line 1 (the fence + brace block).
                    let header_loc = if let quarto_source_map::SourceInfo::Original {
                        file_id,
                        start_offset,
                        ..
                    } = cb.source_info
                    {
                        let pivot = start_offset.min(input_bytes.len());
                        let line_end = input_bytes[pivot..]
                            .iter()
                            .position(|&b| b == b'\n' || b == b'\r')
                            .map_or(input_bytes.len(), |p| pivot + p);
                        quarto_source_map::SourceInfo::original(file_id, start_offset, line_end)
                    } else {
                        cb.source_info.clone()
                    };

                    let msg = DiagnosticMessageBuilder::error(
                        "Old-style knitr chunk options are not supported",
                    )
                    .with_code("Q-2-36")
                    .with_location(header_loc)
                    .problem("This code block uses knitr-style options in the header")
                    .add_info(
                        "Quarto Markdown reads chunk options from the body, not the header",
                    )
                    .add_hint(
                        "Move options into the body using `#| key: value`, or — if you only want a Pandoc class — write `{.r ...}` instead of `{r ...}`",
                    )
                    .build();
                    error_collector.add(msg);
                }
            }

            result
        }
        "pandoc_div" => process_fenced_div_block(node, children, context),
        "editorial_div" => process_editorial_div(node, children, context),
        "pipe_table_delimiter_cell" => process_pipe_table_delimiter_cell(children, context),
        "pipe_table_header" | "pipe_table_row" => {
            process_pipe_table_header_or_row(node, children, context)
        }
        "pipe_table_delimiter_row" => process_pipe_table_delimiter_row(children, context),
        "pipe_table_cell" => process_pipe_table_cell(node, children, context),
        "caption" => process_caption(node, children, context),
        "pipe_table" => process_pipe_table(node, children, input_bytes, context),
        "grid_table" => {
            use crate::pandoc::location::{SourceInfoOptions, node_source_info_with_options};

            let raw_text = node.utf8_text(input_bytes).unwrap();
            let input_str = std::str::from_utf8(input_bytes).unwrap_or("");

            // Layered Ariadne rendering:
            //   1. Multi-line main label spans the whole grid table to
            //      provide the `╭─▶ … ╰─` corner decoration and red
            //      highlighting on the table content.
            //   2. For every line *after* the opening border that has a
            //      block-quote prefix (`>`/`> >` etc.), a high-priority
            //      faded label covers just that prefix range. Ariadne
            //      picks the shortest covering label per column, so the
            //      faded label wins on prefix columns and overrides the
            //      multi-line label's red with the dim grey it uses for
            //      unlabelled text.
            //   3. For interior body lines (lines that aren't the open or
            //      close), an empty-message detail label spanning the
            //      table content forces Ariadne to display the line —
            //      otherwise the multi-line label's middle would be
            //      elided to a single `┆` row.
            let node_start = node.start_byte();
            let node_end = node.end_byte();
            let lines: Vec<&str> = raw_text.split('\n').collect();
            let nonempty_count = lines.iter().filter(|s| !s.is_empty()).count();

            let mut faded_prefixes: Vec<quarto_source_map::SourceInfo> = Vec::new();
            let mut interior_contents: Vec<quarto_source_map::SourceInfo> = Vec::new();

            let mut offset_in_node = 0usize;
            let mut nonempty_idx = 0usize;
            for line in &lines {
                let line_global_start = node_start + offset_in_node;
                offset_in_node += line.len() + 1;
                if line.is_empty() {
                    continue;
                }
                let is_first = nonempty_idx == 0;
                let is_last = nonempty_idx + 1 == nonempty_count;
                nonempty_idx += 1;

                let content_offset = line.find(['+', '|']).unwrap_or(line.len());

                // Faded label for the leading `>` prefix, but only when
                // the multi-line main label actually covers it. On the
                // opening line the main label starts at the first `+`,
                // so the prefix is already outside every label.
                if !is_first && content_offset > 0 {
                    let prefix_start = line_global_start;
                    let prefix_end = line_global_start + content_offset;
                    if prefix_start >= node_start
                        && prefix_end <= node_end
                        && let (Some(start_loc), Some(end_loc)) = (
                            quarto_source_map::utils::offset_to_location(input_str, prefix_start),
                            quarto_source_map::utils::offset_to_location(input_str, prefix_end),
                        )
                    {
                        faded_prefixes.push(
                            crate::pandoc::location::range_to_source_info_with_context(
                                &quarto_source_map::Range {
                                    start: start_loc,
                                    end: end_loc,
                                },
                                context,
                            ),
                        );
                    }
                }

                // Force interior lines to display by attaching a label.
                // The opening line has the multi-line label's start margin
                // and the closing line has its end margin, so neither
                // needs an extra label.
                if !is_first && !is_last {
                    let content_start = line_global_start + content_offset;
                    let content_end = line_global_start + line.len();
                    if let (Some(start_loc), Some(end_loc)) = (
                        quarto_source_map::utils::offset_to_location(input_str, content_start),
                        quarto_source_map::utils::offset_to_location(input_str, content_end),
                    ) {
                        interior_contents.push(
                            crate::pandoc::location::range_to_source_info_with_context(
                                &quarto_source_map::Range {
                                    start: start_loc,
                                    end: end_loc,
                                },
                                context,
                            ),
                        );
                    }
                }
            }

            let main_loc =
                node_source_info_with_options(node, context, &SourceInfoOptions::trim_all());

            let mut builder = DiagnosticMessageBuilder::error("Grid tables are not supported")
                .with_code("Q-2-39")
                .with_location(main_loc)
                .problem("Grid tables aren't supported. Use a list table instead.");
            for prefix_loc in &faded_prefixes {
                builder = builder.add_faded_at("", prefix_loc.clone());
            }
            for content_loc in &interior_contents {
                builder = builder.add_detail_at("", content_loc.clone());
            }
            let msg = builder.build();
            error_collector.add(msg);

            PandocNativeIntermediate::IntermediateBlock(Block::RawBlock(Box::new(RawBlock {
                format: "qmd-grid-table".to_string(),
                text: raw_text.to_string(),
                source_info: node_source_info_with_context(node, context),
            })))
        }
        "comment" => {
            // HTML comments (<!-- ... -->) are preserved as RawInline(html)
            // so they survive round-tripping through the AST and are not lost
            // during incremental writes. See bd-1066.
            //
            // We do NOT trim the text because the comment node's span may
            // include leading whitespace that the writer must reproduce to
            // maintain correct spacing (e.g., "Hello <!-- comment --> world"
            // — the space before <!-- is part of the comment node).
            let text = node.utf8_text(input_bytes).unwrap().to_string();
            PandocNativeIntermediate::IntermediateInline(Inline::RawInline(Box::new(RawInline {
                format: "html".to_string(),
                text,
                source_info: node_source_info_with_context(node, context),
            })))
        }
        "html_element" => {
            // Extract the text from the HTML element node
            // Tree-sitter may include leading/trailing whitespace, so we trim it
            let raw_text = node.utf8_text(input_bytes).unwrap();
            let text = raw_text.trim().to_string();

            // Check for anchor shorthand: <#identifier>
            // Desugars to [identifier](#identifier){.anchor}
            if let Some(anchor_id) = parse_anchor_shorthand(&text) {
                use hashlink::LinkedHashMap;

                // Tree-sitter may include leading/trailing whitespace in the
                // html_element node. Split those out as separate Space nodes,
                // mirroring the approach in uri_autolink.rs.
                let raw_text_str = raw_text;
                let leading_ws = raw_text_str.len() - raw_text_str.trim_start().len();
                let trailing_ws = raw_text_str.len() - raw_text_str.trim_end().len();

                let node_range = node_location(node);
                let mut result = Vec::new();

                if leading_ws > 0 {
                    let space_range = quarto_source_map::Range {
                        start: node_range.start,
                        end: quarto_source_map::Location {
                            offset: node_range.start.offset + leading_ws,
                            row: node_range.start.row,
                            column: node_range.start.column + leading_ws,
                        },
                    };
                    result.push(Inline::Space(Space {
                        source_info: crate::pandoc::location::range_to_source_info_with_context(
                            &space_range,
                            context,
                        ),
                    }));
                }

                let link_range = quarto_source_map::Range {
                    start: quarto_source_map::Location {
                        offset: node_range.start.offset + leading_ws,
                        row: node_range.start.row,
                        column: node_range.start.column + leading_ws,
                    },
                    end: quarto_source_map::Location {
                        offset: node_range.end.offset - trailing_ws,
                        row: node_range.end.row,
                        column: node_range.end.column - trailing_ws,
                    },
                };
                let source_info = crate::pandoc::location::range_to_source_info_with_context(
                    &link_range,
                    context,
                );

                result.push(Inline::Link(Box::new(Link {
                    attr: (
                        String::new(),
                        vec!["anchor".to_string()],
                        LinkedHashMap::new(),
                    )
                        .into(),
                    content: vec![Inline::Str(Str {
                        text: anchor_id.to_string(),
                        source_info: source_info.clone(),
                    })],
                    target: (format!("#{}", anchor_id), String::new()),
                    source_info,
                    // The `anchor` class is synthesized; a `None` placeholder
                    // keeps the sidecar aligned with attr.1 (bd-nq3ed2im).
                    attr_source: AttrSourceInfo::new(None, vec![None], Vec::new()),
                    target_source: crate::pandoc::attr::TargetSourceInfo::empty(),
                })));

                if trailing_ws > 0 {
                    let space_range = quarto_source_map::Range {
                        start: quarto_source_map::Location {
                            offset: node_range.end.offset - trailing_ws,
                            row: node_range.end.row,
                            column: node_range.end.column - trailing_ws,
                        },
                        end: node_range.end,
                    };
                    result.push(Inline::Space(Space {
                        source_info: crate::pandoc::location::range_to_source_info_with_context(
                            &space_range,
                            context,
                        ),
                    }));
                }

                PandocNativeIntermediate::IntermediateInlines(result)
            } else {
                // Get the source info with whitespace trimming for the warning
                use crate::pandoc::location::{SourceInfoOptions, node_source_info_with_options};
                let trimmed_source_info =
                    node_source_info_with_options(node, context, &SourceInfoOptions::trim_all());

                // Create a warning (not error) about the auto-conversion.
                //
                // Naked HTML is not a supported authoring form in qmd, so the
                // warning fires either way — but the accurate description and
                // the useful suggestion differ between a tag that opens a line
                // with a block-level name (which becomes a RawBlock; see
                // treesitter_utils/html_block.rs) and one sitting in running
                // text (which becomes a RawInline).
                let is_block =
                    crate::pandoc::treesitter_utils::html_block::starts_block_html(&text)
                        && crate::pandoc::treesitter_utils::html_block::at_line_start(
                            input_bytes,
                            node.start_byte(),
                        );
                let builder =
                    DiagnosticMessageBuilder::warning("HTML element converted to raw HTML")
                        .with_code("Q-2-9")
                        .with_location(trimmed_source_info.clone());
                let msg = if is_block {
                    builder
                        .add_info("This tag opens a line and names a block-level element, so it is passed through as a raw HTML block")
                        .add_hint("To be explicit, put it in a ```{=html} block — or write a Quarto div instead: ::: {.your-class}")
                        .build()
                } else {
                    builder
                        .add_info("HTML in markdown text is passed through unchanged, as a raw HTML inline")
                        .add_hint("To be explicit, use: `<element>`{=html}")
                        .build()
                };
                error_collector.add(msg);

                // Tree-sitter may include leading/trailing whitespace in the
                // html_element node (the closing delimiter of a preceding
                // pandoc_code_span, for example, never carries trailing
                // whitespace — see code_span_helpers.rs — so the gap goes
                // here). Split that whitespace out as adjacent Space inlines
                // so Code/RawInline siblings don't collide on round-trip.
                // Mirrors the anchor-shorthand branch above. See bd-nkx4.
                let leading_ws = raw_text.len() - raw_text.trim_start().len();
                let trailing_ws = raw_text.len() - raw_text.trim_end().len();
                let node_range = node_location(node);
                let mut result = Vec::new();

                if leading_ws > 0 {
                    let space_range = quarto_source_map::Range {
                        start: node_range.start,
                        end: quarto_source_map::Location {
                            offset: node_range.start.offset + leading_ws,
                            row: node_range.start.row,
                            column: node_range.start.column + leading_ws,
                        },
                    };
                    result.push(Inline::Space(Space {
                        source_info: crate::pandoc::location::range_to_source_info_with_context(
                            &space_range,
                            context,
                        ),
                    }));
                }

                result.push(Inline::RawInline(Box::new(RawInline {
                    format: "html".to_string(),
                    text,
                    source_info: trimmed_source_info,
                })));

                if trailing_ws > 0 {
                    let space_range = quarto_source_map::Range {
                        start: quarto_source_map::Location {
                            offset: node_range.end.offset - trailing_ws,
                            row: node_range.end.row,
                            column: node_range.end.column - trailing_ws,
                        },
                        end: node_range.end,
                    };
                    result.push(Inline::Space(Space {
                        source_info: crate::pandoc::location::range_to_source_info_with_context(
                            &space_range,
                            context,
                        ),
                    }));
                }

                PandocNativeIntermediate::IntermediateInlines(result)
            }
        }
        _ => {
            writeln!(
                buf,
                "[TOP-LEVEL MISSING NODE] Warning: Unhandled node kind: {}",
                node.kind()
            )
            .unwrap();
            let range = node_location(node);
            PandocNativeIntermediate::IntermediateUnknown(range)
        }
    };
    buf.write_all(&inline_buf).unwrap();
    buf.write_all(&link_buf).unwrap();
    buf.write_all(&image_buf).unwrap();
    result
}

/// Deepest concrete-syntax-tree node the reader accepts, counting the root
/// as 1.
///
/// Documents nested more deeply than this are rejected with a diagnostic.
/// The conversion walk itself is iterative, but much of what runs on the
/// resulting AST (filters, writers, `Drop`) recurses, and a fuzzer-style
/// input nested thousands of levels deep would overflow the stack there.
///
/// The value is 99 rather than 100 for continuity: the check used to be a
/// separate pass whose depth count started at 1 and then also counted the
/// root, and it rejected counts above 100. Keeping 99 here keeps exactly the
/// same set of documents accepted.
pub const MAX_CONCRETE_TREE_DEPTH: usize = 99;

pub fn treesitter_to_pandoc<T: Write>(
    buf: &mut T,
    tree: &tree_sitter_qmd::MarkdownTree,
    input_bytes: &[u8],
    context: &ASTContext,
    error_collector: &mut crate::utils::diagnostic_collector::DiagnosticCollector,
) -> Result<Pandoc, Vec<quarto_error_reporting::DiagnosticMessage>> {
    // The depth guard rides along with the conversion walk instead of being
    // a separate pass over the tree (bd-t7i6oanu). The walk stops before the
    // visitor sees any node past the limit.
    let result = match bottomup_traverse_concrete_tree_with_depth_limit(
        &mut tree.walk(),
        &mut |node, children, input_bytes, context| {
            native_visitor(buf, node, children, input_bytes, context, error_collector)
        },
        input_bytes,
        context,
        MAX_CONCRETE_TREE_DEPTH,
    ) {
        Ok(result) => result,
        Err(DepthLimitExceeded { max_depth }) => {
            let diagnostic = quarto_error_reporting::generic_error!(format!(
                "The input document is too deeply nested (more than {} levels).",
                max_depth
            ));
            return Err(vec![diagnostic]);
        }
    };
    let (_, PandocNativeIntermediate::IntermediatePandoc(pandoc)) = result else {
        // Top-level parse produced something other than a document
        // This happens when the entire input is malformed
        let diagnostic = quarto_error_reporting::generic_error!(
            "Failed to parse document: top-level parse error".to_string()
        );
        return Err(vec![diagnostic]);
    };
    let result = match postprocess(pandoc, input_bytes, error_collector) {
        Ok(doc) => doc,
        Err(()) => {
            // Postprocess found errors, return the diagnostics from the collector
            // We need to get the diagnostics out - let's use a temporary collector
            // Actually, we can't consume the collector here because it's borrowed
            // We need to get a copy of the diagnostics
            let diagnostics = error_collector.diagnostics().to_vec();
            return Err(diagnostics);
        }
    };
    let result = merge_strs(result);
    Ok(result)
}

#[cfg(test)]
mod list_looseness_tests {
    use super::is_blank_after_quote_prefixes;

    #[test]
    fn whitespace_only_lines_are_blank_at_any_depth() {
        for line in ["", " ", "\t", " \t ", "\r", "   \r"] {
            assert!(
                is_blank_after_quote_prefixes(line.as_bytes(), 0),
                "{line:?}"
            );
            assert!(
                is_blank_after_quote_prefixes(line.as_bytes(), 2),
                "{line:?}"
            );
        }
    }

    #[test]
    fn quote_prefixes_are_stripped_up_to_the_enclosing_depth() {
        // One enclosing quote: `>` alone is its blank line.
        assert!(is_blank_after_quote_prefixes(b">", 1));
        assert!(is_blank_after_quote_prefixes(b"> ", 1));
        assert!(is_blank_after_quote_prefixes(b"  >  \t", 1));
        // Two enclosing quotes.
        assert!(is_blank_after_quote_prefixes(b"> >", 2));
        assert!(is_blank_after_quote_prefixes(b">>", 2));
        // A `>` beyond the enclosing depth is content: a block quote inside
        // the item whose last line is empty (spec example 322).
        assert!(!is_blank_after_quote_prefixes(b"  >", 0));
        assert!(!is_blank_after_quote_prefixes(b"> >", 1));
    }

    #[test]
    fn text_is_never_blank() {
        assert!(!is_blank_after_quote_prefixes(b"- a", 0));
        assert!(!is_blank_after_quote_prefixes(b"> a", 1));
        assert!(!is_blank_after_quote_prefixes(b"  x", 3));
    }
}
