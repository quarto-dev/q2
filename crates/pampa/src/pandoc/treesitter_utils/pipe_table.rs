/*
 * pipe_table.rs
 *
 * Functions for processing pipe table-related nodes in the tree-sitter AST.
 *
 * Copyright (c) 2025 Posit, PBC
 */

use crate::pandoc::ast_context::ASTContext;
use crate::pandoc::attr::empty_attr;
use crate::pandoc::block::{Block, Plain};
use crate::pandoc::caption::Caption;
use crate::pandoc::inline::{Inline, InlineAttr, Inlines};
use crate::pandoc::location::{node_source_info_with_context, range_to_source_info_with_context};
use crate::pandoc::table::{
    Alignment, Cell, ColSpec, ColWidth, Row, Table, TableBody, TableFoot, TableHead,
};
use crate::utils::diagnostic_collector::DiagnosticCollector;
use hashlink::LinkedHashMap;
use quarto_error_reporting::DiagnosticMessageBuilder;
use quarto_source_map::SourceInfo;
use std::ops::Range;

use super::pandocnativeintermediate::PandocNativeIntermediate;
use super::postprocess::trim_inlines;

pub fn process_pipe_table_delimiter_cell(
    children: Vec<(String, PandocNativeIntermediate)>,
    _context: &ASTContext,
) -> PandocNativeIntermediate {
    let mut has_starter_colon = false;
    let mut has_ending_colon = false;
    for (node, _) in children {
        if node == "pipe_table_align_right" {
            has_ending_colon = true;
        } else if node == "pipe_table_align_left" {
            has_starter_colon = true;
        } else if node == "-" {
            // Skip dash nodes
        } else {
            panic!("Unexpected node in pipe_table_delimiter_cell: {}", node);
        }
    }
    PandocNativeIntermediate::IntermediatePipeTableDelimiterCell(
        match (has_starter_colon, has_ending_colon) {
            (true, true) => Alignment::Center,
            (true, false) => Alignment::Left,
            (false, true) => Alignment::Right,
            (false, false) => Alignment::Default,
        },
    )
}

pub fn process_pipe_table_header_or_row(
    node: &tree_sitter::Node,
    children: Vec<(String, PandocNativeIntermediate)>,
    context: &ASTContext,
) -> PandocNativeIntermediate {
    let mut row = Row {
        attr: empty_attr(),
        cells: Vec::new(),
        source_info: node_source_info_with_context(node, context),
        attr_source: crate::pandoc::attr::AttrSourceInfo::empty(),
    };
    for (node, child) in children {
        if node == "|" {
            // This is a marker node, we don't need to do anything with it
            continue;
        } else if node == "pipe_table_cell" {
            if let PandocNativeIntermediate::IntermediateCell(cell) = child {
                row.cells.push(cell);
            } else {
                panic!("Expected Cell in pipe_table_row, got {:?}", child);
            }
        } else {
            panic!(
                "Expected pipe_table_cell in pipe_table_row, got {:?} {:?}",
                node, child
            );
        }
    }
    PandocNativeIntermediate::IntermediateRow(row)
}

pub fn process_pipe_table_delimiter_row(
    children: Vec<(String, PandocNativeIntermediate)>,
    _context: &ASTContext,
) -> PandocNativeIntermediate {
    // This is a row of delimiters, we don't need to do anything with it
    // but we need to return an empty row
    PandocNativeIntermediate::IntermediatePipeTableDelimiterRow(
        children
            .into_iter()
            .filter(|(node, _)| node != "|") // skip the marker nodes
            .map(|(node, child)| match child {
                PandocNativeIntermediate::IntermediatePipeTableDelimiterCell(alignment) => {
                    alignment
                }
                _ => panic!(
                    "Unexpected node in pipe_table_delimiter_row: {} {:?}",
                    node, child
                ),
            })
            .collect(),
    )
}

pub fn process_pipe_table_cell(
    node: &tree_sitter::Node,
    children: Vec<(String, PandocNativeIntermediate)>,
    context: &ASTContext,
) -> PandocNativeIntermediate {
    let mut plain_content: Inlines = Vec::new();
    let mut table_cell = Cell {
        alignment: Alignment::Default,
        col_span: 1,
        row_span: 1,
        attr: (String::new(), vec![], LinkedHashMap::new()).into(),
        content: vec![],
        source_info: node_source_info_with_context(node, context),
        attr_source: crate::pandoc::attr::AttrSourceInfo::empty(),
    };
    for (_node, child) in children {
        match child {
            PandocNativeIntermediate::IntermediateInline(inline) => {
                plain_content.push(inline);
            }
            PandocNativeIntermediate::IntermediateInlines(inlines) => {
                plain_content.extend(inlines);
            }
            PandocNativeIntermediate::IntermediateAttr(attr, attr_source, attr_si) => {
                plain_content.push(Inline::Attr(Box::new(InlineAttr::new(
                    attr,
                    attr_source,
                    attr_si,
                ))));
            }
            _ => {
                // Skip other intermediate types (e.g., markers)
            }
        }
    }

    // Trim leading and trailing spaces from cell content to match Pandoc behavior
    plain_content = trim_inlines(plain_content).0;

    table_cell.content.push(Block::Plain(Plain {
        content: plain_content,
        source_info: node_source_info_with_context(node, context),
    }));
    PandocNativeIntermediate::IntermediateCell(table_cell)
}

/// Pandoc's pipe-table width rule: when any line of the table (header,
/// delimiter row, or body row; not the caption) is longer than `--columns`
/// (72 characters), column widths are proportional to the lengths of the
/// delimiter row's cells (the text between pipes, colons and whitespace
/// included). Otherwise the widths stay default.
const PIPE_TABLE_COLUMNS: usize = 72;

fn pipe_table_col_widths(node: &tree_sitter::Node, input_bytes: &[u8]) -> Option<Vec<f64>> {
    let mut cursor = node.walk();
    let mut delimiter: Option<String> = None;
    let mut too_long = false;
    for child in node.children(&mut cursor) {
        if !matches!(
            child.kind(),
            "pipe_table_header" | "pipe_table_delimiter_row" | "pipe_table_row"
        ) {
            continue;
        }
        let text = child.utf8_text(input_bytes).ok()?;
        for line in text.lines() {
            if line.trim_end_matches('\r').chars().count() > PIPE_TABLE_COLUMNS {
                too_long = true;
            }
        }
        if child.kind() == "pipe_table_delimiter_row" {
            delimiter = Some(text.to_string());
        }
    }
    if !too_long {
        return None;
    }
    let line = delimiter?;
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    let lens: Vec<usize> = line.split('|').map(|c| c.chars().count()).collect();
    let total: usize = lens.iter().sum();
    if total == 0 {
        return None;
    }
    Some(lens.iter().map(|&l| l as f64 / total as f64).collect())
}

pub fn process_pipe_table(
    node: &tree_sitter::Node,
    children: Vec<(String, PandocNativeIntermediate)>,
    input_bytes: &[u8],
    context: &ASTContext,
) -> PandocNativeIntermediate {
    let mut attr = empty_attr();
    let mut attr_source = crate::pandoc::attr::AttrSourceInfo::empty();
    let mut header: Option<Row> = None;
    let mut colspec: Vec<ColSpec> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    let mut caption_inlines: Option<Inlines> = None;
    let mut caption_source_info: Option<quarto_source_map::SourceInfo> = None;
    for (node, child) in children {
        if node == "block_continuation" {
            continue; // skip block continuation nodes
        }
        if node == "pipe_table_header" {
            if let PandocNativeIntermediate::IntermediateRow(row) = child {
                header = Some(row);
            } else {
                panic!("Expected Row in pipe_table_header, got {:?}", child);
            }
        } else if node == "pipe_table_delimiter_row" {
            match child {
                PandocNativeIntermediate::IntermediatePipeTableDelimiterRow(row) => {
                    for alignment in row {
                        colspec.push((alignment, ColWidth::Default));
                    }
                }
                _ => panic!(
                    "Expected PipeTableDelimiterRow in pipe_table_delimiter_row, got {:?}",
                    child
                ),
            }
        } else if node == "pipe_table_row" {
            if let PandocNativeIntermediate::IntermediateRow(row) = child {
                rows.push(row);
            } else {
                panic!("Expected Row in pipe_table_row, got {:?}", child);
            }
        } else if node == "caption" {
            match child {
                PandocNativeIntermediate::IntermediateBlock(Block::CaptionBlock(caption_block)) => {
                    let mut inlines = caption_block.content;
                    // Store the caption's source info to extend the table's range
                    caption_source_info = Some(caption_block.source_info.clone());

                    // Extract Inline::Attr if present at the end (for soft-break captions)
                    if let Some(crate::pandoc::inline::Inline::Attr(inline_attr)) = inlines.last() {
                        attr = inline_attr.attr.clone();
                        attr_source = inline_attr.attr_source.clone();
                        inlines.pop();

                        // Trim trailing space before the attribute
                        inlines = trim_inlines(inlines).0;
                    }

                    caption_inlines = Some(inlines);
                }
                _ => panic!("Expected CaptionBlock in caption, got {:?}", child),
            }
        } else {
            panic!("Unexpected node in pipe_table: {}", node);
        }
    }

    if let Some(widths) = pipe_table_col_widths(node, input_bytes)
        && widths.len() == colspec.len()
    {
        for (spec, w) in colspec.iter_mut().zip(widths) {
            spec.1 = ColWidth::Percentage(w);
        }
    }

    // A cell's `{...}` attribute block is kept only where it can be a
    // caption written directly under the table (`:Caption {.striped}`, no
    // blank line): a final single-cell row starting with `:`. The postprocess
    // caption fixup lifts it onto the table (bd-hfghrqvh). Anywhere else it
    // is dropped, as it always was.
    let starts_with_colon = |cell: &Cell| match cell.content.first() {
        Some(Block::Plain(p)) => {
            matches!(p.content.first(), Some(Inline::Str(s)) if s.text.starts_with(':'))
        }
        _ => false,
    };
    let caption_row = rows.len().checked_sub(1).filter(|&last| {
        let cells = &rows[last].cells;
        cells.len() == 1 && starts_with_colon(&cells[0])
    });
    let strip_attrs = |row: &mut Row| {
        for cell in row.cells.iter_mut() {
            for block in cell.content.iter_mut() {
                if let Block::Plain(p) = block
                    && p.content.iter().any(|i| matches!(i, Inline::Attr(_)))
                {
                    p.content.retain(|i| !matches!(i, Inline::Attr(_)));
                    // Re-trim: the space before a dropped attribute is now trailing.
                    p.content = trim_inlines(std::mem::take(&mut p.content)).0;
                }
            }
        }
    };
    if let Some(h) = header.as_mut() {
        strip_attrs(h);
    }
    for (i, row) in rows.iter_mut().enumerate() {
        if Some(i) != caption_row {
            strip_attrs(row);
        }
    }

    // Check if header row has all empty cells
    let header_is_empty = header.as_ref().is_some_and(|h| {
        h.cells.iter().all(|cell| {
            cell.content.iter().all(|block| {
                if let Block::Plain(plain) = block {
                    plain.content.is_empty()
                } else {
                    false
                }
            })
        })
    });

    // If header is empty, discard it and use empty thead
    let (thead_rows, body_rows) = if header_is_empty {
        (vec![], rows)
    } else {
        (vec![header.unwrap()], rows)
    };

    // Construct caption from caption_inlines if present
    // Per design decision: use empty range at end of table for absent caption
    let caption = if let Some(inlines) = caption_inlines {
        Caption {
            short: None,
            long: Some(vec![Block::Plain(Plain {
                content: inlines,
                source_info: node_source_info_with_context(node, context),
            })]),
            source_info: node_source_info_with_context(node, context),
        }
    } else {
        // Empty caption: use zero-length range at end of table
        Caption {
            short: None,
            long: None,
            source_info: node_source_info_with_context(node, context),
        }
    };

    // Calculate the table's source_info: if there's a caption, extend to
    // include it via the same-file, preimage-based hull (bd-t3enk8gq). The
    // previous manual construction paired raw offsets (parent-relative for
    // Substrings) with root_file_id().unwrap_or(FileId(0)), fabricating a
    // mis-anchored Original under a parent_source_info context.
    let table_source_info = if let Some(ref cap_info) = caption_source_info {
        let table_start = node_source_info_with_context(node, context);
        super::postprocess::hull_source_infos(&table_start, cap_info)
    } else {
        node_source_info_with_context(node, context)
    };

    PandocNativeIntermediate::IntermediateBlock(Block::Table(Box::new(Table {
        attr,
        caption,
        colspec,
        head: TableHead {
            attr: empty_attr(),
            rows: thead_rows,
            source_info: node_source_info_with_context(node, context),
            attr_source: crate::pandoc::attr::AttrSourceInfo::empty(),
        },
        bodies: vec![TableBody {
            attr: empty_attr(),
            rowhead_columns: 0,
            head: vec![],
            body: body_rows,
            source_info: node_source_info_with_context(node, context),
            attr_source: crate::pandoc::attr::AttrSourceInfo::empty(),
        }],
        foot: TableFoot {
            attr: empty_attr(),
            rows: vec![],
            source_info: node_source_info_with_context(node, context),
            attr_source: crate::pandoc::attr::AttrSourceInfo::empty(),
        },
        source_info: table_source_info,
        attr_source,
    })))
}

/// Error code for a pipe table whose header and delimiter rows have different
/// numbers of cells.
const CELL_COUNT_MISMATCH: &str = "Q-2-68";

/// Report a paragraph that is really a badly-formed pipe table: its first line
/// is a header row and its second a delimiter row with a different number of
/// cells.
///
/// The scanner starts a table only when the two counts agree
/// (`pipe_table_header_ahead` in `scanner.c`), and the grammar can't compare
/// them, so the block reaches us as an ordinary paragraph (GH #1464).
pub fn check_pipe_table_cell_counts(
    paragraph: &tree_sitter::Node,
    input_bytes: &[u8],
    context: &ASTContext,
    error_collector: &mut DiagnosticCollector,
) {
    let Some((header, delimiter)) = first_two_lines(paragraph, input_bytes) else {
        return;
    };
    let Ok(input) = std::str::from_utf8(input_bytes) else {
        return;
    };
    let (Some(header_cells), Some(delimiter_cells)) = (
        count_header_cells(&input[header.clone()]),
        count_delimiter_cells(&input[delimiter.clone()]),
    ) else {
        return;
    };
    if header_cells == delimiter_cells {
        return;
    }

    let source_info = |range: Range<usize>| {
        let start = quarto_source_map::utils::offset_to_location(input, range.start)?;
        let end = quarto_source_map::utils::offset_to_location(input, range.end)?;
        Some(range_to_source_info_with_context(
            &quarto_source_map::Range { start, end },
            context,
        ))
    };
    let (Some(header_info), Some(delimiter_info)) = (source_info(header), source_info(delimiter))
    else {
        return;
    };

    let cells = |count: usize| format!("{count} cell{}", if count == 1 { "" } else { "s" });
    let mut builder =
        DiagnosticMessageBuilder::error("Pipe table header and delimiter rows do not match")
            .with_code(CELL_COUNT_MISMATCH)
            .with_location(header_info)
            .problem(format!(
                "The header row has {}, but the delimiter row has {delimiter_cells}. \
                 Both rows must have the same number of cells.",
                cells(header_cells)
            ))
            .add_detail_at(
                format!("This delimiter row has {}.", cells(delimiter_cells)),
                delimiter_info,
            );
    if header_cells > delimiter_cells {
        builder = builder.add_hint(
            "Every `|` separates cells, even inside a code span. To write a literal `|` in text, escape it as `\\|`.",
        );
    }
    error_collector.add(builder.build());
}

/// Whether `block` was reported by [`check_pipe_table_cell_counts`].
pub fn has_cell_count_mismatch(block: &SourceInfo, error_collector: &DiagnosticCollector) -> bool {
    let block = block.start_offset()..block.end_offset();
    error_collector.diagnostics().iter().any(|diagnostic| {
        diagnostic.code.as_deref() == Some(CELL_COUNT_MISMATCH)
            && diagnostic
                .location
                .as_ref()
                .is_some_and(|location| block.contains(&location.start_offset()))
    })
}

/// The byte ranges of a paragraph's first two lines, without surrounding
/// whitespace or container prefixes (which the line-break nodes absorb).
///
/// `None` if there is only one line, or if an inline such as a multi-line code
/// span crosses the first line ending.
fn first_two_lines(
    paragraph: &tree_sitter::Node,
    input_bytes: &[u8],
) -> Option<(Range<usize>, Range<usize>)> {
    let is_break = |node: &tree_sitter::Node| {
        matches!(
            node.kind(),
            "pandoc_soft_break" | "pandoc_line_break" | "block_continuation"
        )
    };
    let mut cursor = paragraph.walk();
    let mut children = paragraph
        .children(&mut cursor)
        .skip_while(|node| node.kind() == "block_continuation");

    let first_break = children.find(is_break)?;
    let header = paragraph.start_byte()..first_break.start_byte();

    let mut delimiter_start = first_break.end_byte();
    let mut delimiter_end = paragraph.end_byte();
    for node in children {
        if !is_break(&node) {
            continue;
        }
        if node.start_byte() > delimiter_start {
            delimiter_end = node.start_byte();
            break;
        }
        delimiter_start = node.end_byte();
    }

    let trim = |range: Range<usize>| {
        let bytes = &input_bytes[range.clone()];
        let start = range.start + (bytes.len() - bytes.trim_ascii_start().len());
        start..start + bytes.trim_ascii().len()
    };
    Some((trim(header), trim(delimiter_start..delimiter_end)))
}

/// Count the cells of a header row as the scanner does: an unescaped `|`
/// separates cells wherever it is, and the outer pipes are optional.
///
/// `None` if `line` spans several lines or has no unescaped `|`.
fn count_header_cells(line: &str) -> Option<usize> {
    if line.contains(['\n', '\r']) {
        return None;
    }
    let mut pipes = 0;
    let mut ends_with_pipe = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        ends_with_pipe = c == '|';
        if c == '|' {
            pipes += 1;
        } else if c == '\\' {
            chars.next_if(char::is_ascii_punctuation);
        }
    }
    if pipes == 0 {
        return None;
    }
    let outer = usize::from(line.starts_with('|')) + usize::from(ends_with_pipe);
    Some((pipes + 1usize).saturating_sub(outer).max(1))
}

/// Count the cells of a delimiter row such as `|:--|--:|`.
///
/// `None` if `line` isn't one. A row without a `|` doesn't count: `---` alone
/// is a thematic break.
fn count_delimiter_cells(line: &str) -> Option<usize> {
    if !line.contains('|') {
        return None;
    }
    let inner = line.strip_prefix('|').unwrap_or(line);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let is_delimiter_cell = |cell: &str| {
        let cell = cell.trim();
        let cell = cell.strip_prefix(':').unwrap_or(cell);
        let cell = cell.strip_suffix(':').unwrap_or(cell);
        !cell.is_empty() && cell.bytes().all(|b| b == b'-')
    };
    let mut count = 0;
    for cell in inner.split('|') {
        if !is_delimiter_cell(cell) {
            return None;
        }
        count += 1;
    }
    Some(count)
}
