/*
 * emiljs/reverse.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! The reverse pass: an edit of the intermediate, carried back to the qmd.
//!
//! emil.js's editor changes the deck's Markdown (the intermediate). Given
//! the qmd, the sidecar that describes how the old intermediate came from
//! it, and the old and new intermediate, [`reverse`] returns the edits to
//! make to the qmd so that rendering it again gives the new intermediate,
//! or a [`Rejection`] that says why it cannot.
//!
//! ## How
//!
//! 1. **Units.** The sidecar's segments are grouped into the units an editor
//!    moves around: the document block, each slide break, each slide's
//!    options block, and each top-level block of a slide. A unit knows its
//!    lines in the old intermediate and its range in the qmd.
//! 2. **Diff.** The old and new intermediate are compared line by line. A
//!    change inside one unit is an edit *of* that unit. Any other change
//!    removes whole units and puts a run of new lines in their place.
//! 3. **Moves.** A run is cut into chunks (slide breaks, options blocks,
//!    blocks). A chunk whose text is that of a removed unit is that unit,
//!    moved: it keeps its qmd source, whatever that is (a code cell, a
//!    callout). Other chunks are new text.
//! 4. **Edits of a unit** go through its segments. A change inside a
//!    `verbatim` segment is the same change at the same offset of the qmd.
//!    A change of a div's opening line (`div-open`) is applied to the
//!    attributes of the qmd's line. A change inside text Quarto wrote
//!    (`written`, `opaque`) is refused: there is no qmd text it corresponds
//!    to.
//! 5. **Rebuild.** The qmd is put together again from the units in their new
//!    order: each unit's own source text, the original text between two
//!    units that are still neighbors, a blank line elsewhere. A deck that
//!    did not change gives back the qmd byte for byte.
//! 6. **Slide structure** is qmd's, not emil.js's: a heading at the slide
//!    level starts a slide by itself, so a break before one needs no text,
//!    and a break before anything else is a `---` rule. A slide's options go
//!    after its heading, with `_scope: lexical` (quarto-dev/q2#1830).
//!
//! The result is the difference between the qmd and the rebuilt text, as
//! small edits, so that a collaborative document changes only where the
//! deck did.

use std::ops::Range;

use quarto_pandoc_types::block::Block;

use super::dialect::is_verbatim;
use super::sidecar::{Segment, SegmentKind, Sidecar, Span};

/// Replace `start..end` (bytes of the qmd) with `text`. A list of edits is
/// in ascending order, without overlaps, all against the original text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Why an edit of the deck cannot be made in the qmd.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// What is wrong, for the person who made the edit.
    pub message: String,
    /// What to do about it, when there is something.
    pub hint: Option<String>,
}

impl Rejection {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hint: None,
        }
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " {hint}")?;
        }
        Ok(())
    }
}

/// `text` with `edits` made.
pub fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for edit in edits {
        out.push_str(&text[at..edit.start]);
        out.push_str(&edit.text);
        at = edit.end;
    }
    out.push_str(&text[at..]);
    out
}

/// The edits to `qmd` that turn the deck `old_md` into `new_md`.
///
/// `sidecar` must be the one written with `old_md` from `qmd`; a sidecar for
/// other texts is refused.
pub fn reverse(
    qmd: &str,
    sidecar: &Sidecar,
    old_md: &str,
    new_md: &str,
) -> Result<Vec<TextEdit>, Rejection> {
    sidecar.check(qmd, old_md).map_err(|e| {
        Rejection::new(format!("The deck is out of date with the document ({e})."))
            .hint("Render the document again.")
    })?;
    if old_md == new_md {
        return Ok(Vec::new());
    }
    check_fences(old_md, new_md)?;
    let rebuilt = rebuild(qmd, sidecar, old_md, new_md)?;
    Ok(text_edits(qmd, &rebuilt))
}

/// A deck whose fences were all closed must stay that way. An editor that
/// leaves a div or a code block open has not made the edit the person
/// meant, and the document would be left open in the same place.
fn check_fences(old_md: &str, new_md: &str) -> Result<(), Rejection> {
    let closed = |md: &str| {
        let mut fences = Fences::default();
        md.lines().for_each(|line| fences.feed(line));
        fences.top_level()
    };
    if closed(old_md) && !closed(new_md) {
        return Err(Rejection::new(
            "The edit leaves a fenced div or a code block that is never closed.",
        )
        .hint("Make this change in the document."));
    }
    Ok(())
}

/// [`reverse`] for a caller in JavaScript: everything in and out is text,
/// and the edits are in UTF-16 code units, which is how JavaScript strings
/// and the editors built on them count.
///
/// Returns JSON. An edit Quarto can place:
/// `{ "success": true, "qmd": "<the new document>", "edits": [{ "start", "end", "text" }] }`.
/// One it cannot: `{ "success": false, "error": "<why>", "hint": "<what to do>" }`,
/// where `hint` may be absent.
pub fn reverse_json(qmd: &str, sidecar_json: &str, old_md: &str, new_md: &str) -> String {
    let outcome = Sidecar::from_json(sidecar_json)
        .map_err(|e| Rejection::new(format!("The deck's source map could not be read ({e}).")))
        .and_then(|sidecar| reverse(qmd, &sidecar, old_md, new_md));
    let value = match outcome {
        Ok(edits) => {
            let utf16: Vec<serde_json::Value> = edits
                .iter()
                .map(|edit| {
                    serde_json::json!({
                        "start": utf16_offset(qmd, edit.start),
                        "end": utf16_offset(qmd, edit.end),
                        "text": edit.text,
                    })
                })
                .collect();
            serde_json::json!({
                "success": true,
                "qmd": apply_edits(qmd, &edits),
                "edits": utf16,
            })
        }
        Err(rejection) => {
            let mut value = serde_json::json!({ "success": false, "error": rejection.message });
            if let Some(hint) = rejection.hint {
                value["hint"] = serde_json::Value::String(hint);
            }
            value
        }
    };
    value.to_string()
}

/// The UTF-16 offset of byte `offset` of `text`.
fn utf16_offset(text: &str, offset: usize) -> usize {
    text[..offset].encode_utf16().count()
}

// ── Lines ───────────────────────────────────────────────────────────

/// A text as lines. A line does not include its line end.
struct Lines<'a> {
    text: &'a str,
    /// Start of each line, then the length of the text.
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        // A text that ends in a line end has no line after it.
        if starts.last() == Some(&text.len()) && !text.is_empty() {
            starts.pop();
        }
        starts.push(text.len());
        Self { text, starts }
    }

    fn len(&self) -> usize {
        self.starts.len() - 1
    }

    fn line(&self, i: usize) -> &'a str {
        let end = self.starts[i + 1];
        self.text[self.starts[i]..end].trim_end_matches(['\n', '\r'])
    }

    fn all(&self) -> Vec<&'a str> {
        (0..self.len()).map(|i| self.line(i)).collect()
    }

    /// The line that holds byte `at`.
    fn line_of(&self, at: usize) -> usize {
        match self.starts[..self.len()].binary_search(&at) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }
}

/// Lines `a0..a1` of the old text are replaced by lines `b0..b1` of the new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Hunk {
    a0: usize,
    a1: usize,
    b0: usize,
    b1: usize,
}

/// The differences between two lists of lines, in order.
fn diff_lines(a: &[&str], b: &[&str]) -> Vec<Hunk> {
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len() - prefix
        && suffix < b.len() - prefix
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let (am, bm) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    if am.is_empty() && bm.is_empty() {
        return Vec::new();
    }
    let whole = Hunk {
        a0: prefix,
        a1: prefix + am.len(),
        b0: prefix,
        b1: prefix + bm.len(),
    };
    // The table is quadratic. Past this size, one hunk says less but costs
    // nothing; decks are far below it.
    if am.is_empty() || bm.is_empty() || am.len().saturating_mul(bm.len()) > 16_000_000 {
        return vec![whole];
    }
    // Longest common subsequence, from the ends.
    let (n, m) = (am.len(), bm.len());
    let mut table = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[at(i, j)] = if am[i] == bm[j] {
                table[at(i + 1, j + 1)] + 1
            } else {
                table[at(i + 1, j)].max(table[at(i, j + 1)])
            };
        }
    }
    let mut hunks = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut open: Option<(usize, usize)> = None;
    while i < n || j < m {
        if i < n && j < m && am[i] == bm[j] {
            if let Some((i0, j0)) = open.take() {
                hunks.push(Hunk {
                    a0: prefix + i0,
                    a1: prefix + i,
                    b0: prefix + j0,
                    b1: prefix + j,
                });
            }
            i += 1;
            j += 1;
            continue;
        }
        open.get_or_insert((i, j));
        if j >= m || (i < n && table[at(i + 1, j)] >= table[at(i, j + 1)]) {
            i += 1;
        } else {
            j += 1;
        }
    }
    if let Some((i0, j0)) = open {
        hunks.push(Hunk {
            a0: prefix + i0,
            a1: prefix + n,
            b0: prefix + j0,
            b1: prefix + m,
        });
    }
    hunks
}

/// The difference between `old` and `new` as edits of `old`: by line, then
/// each change narrowed to the characters that differ.
fn text_edits(old: &str, new: &str) -> Vec<TextEdit> {
    let (a, b) = (Lines::new(old), Lines::new(new));
    let mut edits = Vec::new();
    for hunk in diff_lines(&a.all(), &b.all()) {
        let (mut start, mut end) = (a.starts[hunk.a0], a.starts[hunk.a1]);
        let mut text = &new[b.starts[hunk.b0]..b.starts[hunk.b1]];
        let old_text = &old[start..end];
        let prefix = common_prefix(old_text, text);
        start += prefix;
        text = &text[prefix..];
        let suffix = common_suffix(&old[start..end], text);
        end -= suffix;
        text = &text[..text.len() - suffix];
        if start != end || !text.is_empty() {
            edits.push(TextEdit {
                start,
                end,
                text: text.to_string(),
            });
        }
    }
    edits
}

fn common_prefix(a: &str, b: &str) -> usize {
    let mut n = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    while !a.is_char_boundary(n) || !b.is_char_boundary(n) {
        n -= 1;
    }
    n
}

fn common_suffix(a: &str, b: &str) -> usize {
    let mut n = a
        .bytes()
        .rev()
        .zip(b.bytes().rev())
        .take_while(|(x, y)| x == y)
        .count();
    while !a.is_char_boundary(a.len() - n) || !b.is_char_boundary(b.len() - n) {
        n -= 1;
    }
    n
}

// ── Units ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    DocConfig,
    Break,
    Config,
    Block,
}

/// What an editor moves, deletes or changes as one thing.
#[derive(Debug, Clone)]
struct Unit {
    kind: Kind,
    /// Its range in the old intermediate (whole lines, no final line end).
    out: Span,
    /// Its lines in the old intermediate.
    lines: Range<usize>,
    /// Its range in the qmd. `None` for a block with no place in the qmd.
    src: Option<Span>,
    /// Its segments, glue between them included.
    segments: Range<usize>,
    /// The unit shares the source of the unit before it: one code cell made
    /// both. They move together or not at all.
    tied: bool,
}

fn unit_kind(segment: &Segment) -> Kind {
    match segment.lens.as_deref() {
        Some("document-config") => Kind::DocConfig,
        Some("slide-break") => Kind::Break,
        Some("slide-config") => Kind::Config,
        _ => Kind::Block,
    }
}

fn units_of(sidecar: &Sidecar, old: &Lines, qmd: &str) -> Vec<Unit> {
    let mut units: Vec<Unit> = Vec::new();
    let mut last_key: Option<(Option<usize>, Option<usize>)> = None;
    for (index, segment) in sidecar.segments.iter().enumerate() {
        if segment.kind == SegmentKind::Glue {
            continue;
        }
        let kind = unit_kind(segment);
        let key = (segment.slide, segment.block);
        let same = kind == Kind::Block
            && last_key == Some(key)
            && units.last().is_some_and(|u| u.kind == Kind::Block);
        if same {
            let unit = units.last_mut().expect("a unit");
            unit.out.1 = segment.out.1;
            unit.segments.end = index + 1;
            if let Some(src) = segment.src {
                unit.src = Some(match unit.src {
                    Some(have) => Span(have.0.min(src.0), have.1.max(src.1)),
                    None => src,
                });
            }
        } else {
            units.push(Unit {
                kind,
                out: segment.out,
                lines: 0..0,
                src: segment.src,
                segments: index..index + 1,
                tied: false,
            });
        }
        last_key = (kind == Kind::Block).then_some(key);
    }
    for unit in &mut units {
        unit.lines = old.line_of(unit.out.0)..old.line_of(unit.out.1 - 1) + 1;
    }

    // Blocks with no source of their own (the echo and the output of a code
    // cell) come from whatever lies between their neighbors in the qmd. The
    // first of such a run stands for that text; the rest are tied to it.
    let mut i = 0;
    while i < units.len() {
        if units[i].kind != Kind::Block || units[i].src.is_some() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < units.len() && units[j].kind == Kind::Block && units[j].src.is_none() {
            j += 1;
        }
        let before = units[..i]
            .iter()
            .rev()
            .find_map(|u| u.src.filter(|s| !s.is_empty()))
            .map_or(0, |s| s.1);
        let after = units[j..]
            .iter()
            .find_map(|u| u.src)
            .map_or(qmd.len(), |s| s.0);
        if before <= after {
            let gap = &qmd[before..after];
            let body = gap.trim();
            if !body.is_empty() {
                let start = before + (gap.len() - gap.trim_start().len());
                units[i].src = Some(Span(start, start + body.len()));
                for unit in &mut units[i + 1..j] {
                    unit.tied = true;
                }
            }
        }
        i = j;
    }
    units
}

// ── Chunks of new text ──────────────────────────────────────────────

/// A piece of a run of new lines.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Chunk {
    kind: Kind,
    text: String,
}

/// Fence bookkeeping as emil.js's `preparse` does it: a `:::` line closes
/// the innermost open div when it has at least as many colons as the line
/// that opened it, and opens a new one otherwise.
#[derive(Default)]
struct Fences {
    code: bool,
    divs: Vec<usize>,
}

impl Fences {
    fn feed(&mut self, line: &str) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            self.code = !self.code;
            return;
        }
        if self.code {
            return;
        }
        let colons = trimmed.chars().take_while(|c| *c == ':').count();
        if colons >= 3 {
            match self.divs.last() {
                Some(top) if colons >= *top => {
                    self.divs.pop();
                }
                _ => self.divs.push(colons),
            }
        }
    }

    fn top_level(&self) -> bool {
        !self.code && self.divs.is_empty()
    }
}

fn is_break_line(line: &str) -> bool {
    let line = line.trim_end();
    line.len() >= 3 && line.chars().all(|c| c == '*')
}

fn is_yaml_fence(line: &str) -> bool {
    let line = line.trim_end();
    line.len() >= 3 && line.chars().all(|c| c == '-')
}

/// Cut lines into slide breaks, options blocks and blocks. Blocks end at a
/// blank line outside any fence.
fn chunks_of(lines: &[&str]) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut fences = Fences::default();
    let flush = |current: &mut Vec<&str>, chunks: &mut Vec<Chunk>| {
        if !current.is_empty() {
            chunks.push(Chunk {
                kind: Kind::Block,
                text: current.join("\n"),
            });
            current.clear();
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if fences.top_level() && current.is_empty() {
            if is_break_line(line) {
                chunks.push(Chunk {
                    kind: Kind::Break,
                    text: line.trim_end().to_string(),
                });
                i += 1;
                continue;
            }
            // A YAML fence where a block would start is an options block.
            if is_yaml_fence(line)
                && let Some(close) = (i + 1..lines.len()).find(|j| is_yaml_fence(lines[*j]))
            {
                chunks.push(Chunk {
                    kind: Kind::Config,
                    text: lines[i..=close].join("\n"),
                });
                i = close + 1;
                continue;
            }
        }
        if line.trim().is_empty() && fences.top_level() {
            flush(&mut current, &mut chunks);
        } else {
            fences.feed(line);
            current.push(line);
        }
        i += 1;
    }
    flush(&mut current, &mut chunks);
    chunks
}

// ── The new sequence ────────────────────────────────────────────────

/// One thing in the deck after the edit, in order.
#[derive(Debug, Clone)]
enum Item {
    /// A unit of the old deck, with new source text when it was edited.
    Old { unit: usize, core: Option<String> },
    /// Text the edit added.
    New { kind: Kind, text: String },
    /// Source text that shows nothing in the deck and stood before a unit
    /// that is gone. It stays where it was.
    Hidden(String),
}

/// The text of the qmd after the edit.
fn rebuild(qmd: &str, sidecar: &Sidecar, old_md: &str, new_md: &str) -> Result<String, Rejection> {
    let old = Lines::new(old_md);
    let new = Lines::new(new_md);
    let units = units_of(sidecar, &old, qmd);
    let hunks = diff_lines(&old.all(), &new.all());

    // Which units each hunk touches. A hunk inside one unit edits it; any
    // other hunk grows to whole units, which are then removed, and its new
    // lines become a run in their place.
    let mut inner: Vec<Vec<Hunk>> = vec![Vec::new(); units.len()];
    let mut removed = vec![false; units.len()];
    // (index of the unit the run stands before, its lines)
    let mut runs: Vec<(usize, Vec<&str>)> = Vec::new();
    // The units each run's hunk took out, run by run.
    let mut run_removed: Vec<Vec<usize>> = Vec::new();
    for hunk in &hunks {
        let inside = units.iter().position(|u| {
            let whole = hunk.a0 == u.lines.start && hunk.a1 == u.lines.end;
            let within = u.lines.start <= hunk.a0 && hunk.a1 <= u.lines.end;
            let at_start = hunk.a0 == hunk.a1 && hunk.a0 == u.lines.start;
            let at_end = hunk.a0 == hunk.a1 && hunk.a0 == u.lines.end;
            if at_start || at_end {
                // New lines right against a unit, with no blank line, are
                // more of it when it is a copy of the source: a list item
                // added, a line typed under a paragraph. Fence lines are
                // not: they wrap the unit.
                let lines: Vec<&str> = (hunk.b0..hunk.b1).map(|i| new.line(i)).collect();
                let fences = lines.iter().all(|l| is_div_fence(l));
                let touching = if at_end { lines.first() } else { lines.last() };
                let touching = touching.is_some_and(|l| !l.trim().is_empty());
                let edge = if at_end {
                    sidecar.segments[u.segments.clone()].last()
                } else {
                    sidecar.segments[u.segments.clone()].first()
                };
                let copied = edge.is_some_and(|s| s.kind == SegmentKind::Verbatim);
                return u.kind == Kind::Block && touching && !fences && copied;
            }
            within && !whole
        });
        if let Some(index) = inside {
            inner[index].push(*hunk);
            continue;
        }
        let touched: Vec<usize> = units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.lines.start < hunk.a1 && hunk.a0 < u.lines.end)
            .map(|(i, _)| i)
            .collect();
        let (mut a0, mut a1) = (hunk.a0, hunk.a1);
        for index in &touched {
            a0 = a0.min(units[*index].lines.start);
            a1 = a1.max(units[*index].lines.end);
            removed[*index] = true;
        }
        let mut lines: Vec<&str> = (a0..hunk.a0).map(|i| old.line(i)).collect();
        lines.extend((hunk.b0..hunk.b1).map(|i| new.line(i)));
        lines.extend((hunk.a1..a1).map(|i| old.line(i)));
        let before = units
            .iter()
            .position(|u| u.lines.start >= a1)
            .unwrap_or(units.len());
        runs.push((before, lines));
        run_removed.push(touched);
    }
    // A unit that a wider hunk removed loses the edits that were inside it:
    // they are part of the run's text already? No: hunks do not overlap, so
    // a unit has inner hunks or is removed, never both.
    for (index, was_removed) in removed.iter().enumerate() {
        if *was_removed && !inner[index].is_empty() {
            return Err(Rejection::new(
                "The edit changes a block and replaces it at the same time.",
            ));
        }
    }

    // Runs become items; a chunk that is a removed unit's text is that unit.
    let unit_text = |u: &Unit| &old_md[u.out.0..u.out.1];
    let unit_chunks: Vec<Vec<Chunk>> = units
        .iter()
        .map(|u| chunks_of(&unit_text(u).lines().collect::<Vec<_>>()))
        .collect();
    let mut moved = vec![false; units.len()];
    let mut run_items: Vec<(usize, Vec<Item>)> = Vec::new();
    for (before, lines) in &runs {
        let chunks = chunks_of(lines);
        let mut items = Vec::new();
        let mut i = 0;
        while i < chunks.len() {
            let found = (0..units.len()).find(|u| {
                removed[*u]
                    && !moved[*u]
                    && !unit_chunks[*u].is_empty()
                    && chunks[i..].starts_with(&unit_chunks[*u])
            });
            match found {
                Some(unit) => {
                    moved[unit] = true;
                    items.push(Item::Old { unit, core: None });
                    i += unit_chunks[unit].len();
                }
                None => {
                    items.push(Item::New {
                        kind: chunks[i].kind,
                        text: chunks[i].text.clone(),
                    });
                    i += 1;
                }
            }
        }
        run_items.push((*before, items));
    }

    // A block Quarto rewrote, or made, has no text of its own to change. It
    // can go, and it can move. But when it is gone and new text stands in
    // its place, the block was edited: one line of it is all of it, and the
    // diff cannot tell. Carrying that back would replace the author's
    // source (a paragraph and its footnote, say) with what the deck showed.
    for ((_, items), taken) in run_items.iter().zip(&run_removed) {
        let adds_text = items.iter().any(|item| {
            matches!(
                item,
                Item::New {
                    kind: Kind::Block,
                    ..
                }
            )
        });
        if !adds_text {
            continue;
        }
        for &unit in taken {
            if moved[unit] || units[unit].kind != Kind::Block {
                continue;
            }
            let rewritten = sidecar.segments[units[unit].segments.clone()]
                .iter()
                .find(|s| s.kind == SegmentKind::Opaque || s.lens.as_deref() == Some("written"));
            if let Some(segment) = rewritten {
                return Err(not_editable(segment));
            }
        }
    }

    // Edited units get their new source text.
    let mut cores: Vec<Option<String>> = vec![None; units.len()];
    for (index, unit_hunks) in inner.iter().enumerate() {
        if !unit_hunks.is_empty() {
            cores[index] = Some(edited_core(
                qmd,
                sidecar,
                &units[index],
                unit_hunks,
                &old,
                &new,
            )?);
        }
    }

    // Source text between two units that shows nothing in the deck.
    let sourced: Vec<usize> = (0..units.len())
        .filter(|i| units[*i].src.is_some_and(|s| !s.is_empty()))
        .collect();
    let mut order = sourced.clone();
    order.sort_by_key(|i| units[*i].src.map(|s| s.0));
    let mut previous: Vec<Option<usize>> = vec![None; units.len()];
    let mut hidden: Vec<String> = vec![String::new(); units.len()];
    for pair in order.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        previous[b] = Some(a);
        let (end, start) = (units[a].src.expect("src").1, units[b].src.expect("src").0);
        if end <= start {
            hidden[b] = qmd[end..start].trim().to_string();
        }
    }

    // The deck after the edit, in order.
    let mut items: Vec<Item> = Vec::new();
    let mut run_iter = run_items.into_iter().peekable();
    for index in 0..=units.len() {
        while let Some((_, run)) = run_iter.next_if(|(before, _)| *before == index) {
            items.extend(run);
        }
        if index == units.len() {
            break;
        }
        if removed[index] {
            if !hidden[index].is_empty() {
                items.push(Item::Hidden(hidden[index].clone()));
            }
            if !moved[index] {
                check_removable(&units[index])?;
            }
            continue;
        }
        items.push(Item::Old {
            unit: index,
            core: cores[index].take(),
        });
    }
    check_ties(&units, &items)?;

    let level = sidecar.slide_level;
    let text_of = |item: &Item| -> Option<String> {
        match item {
            Item::Old { core: Some(c), .. } => Some(c.clone()),
            Item::Old { unit, core: None } => units[*unit]
                .src
                .filter(|s| !s.is_empty())
                .map(|s| qmd[s.0..s.1].to_string()),
            Item::New { text, .. } => Some(text.clone()),
            Item::Hidden(text) => Some(text.clone()),
        }
    };
    let kind_of = |item: &Item| match item {
        Item::Old { unit, .. } => Some(units[*unit].kind),
        Item::New { kind, .. } => Some(*kind),
        Item::Hidden(_) => None,
    };

    // In qmd a slide's options follow its heading; in the deck they lead.
    let mut i = 0;
    while i + 1 < items.len() {
        let config_first = kind_of(&items[i]) == Some(Kind::Config)
            && kind_of(&items[i + 1]) == Some(Kind::Block)
            && text_of(&items[i + 1]).is_some_and(|t| is_slide_heading(&t, level));
        if config_first {
            items.swap(i, i + 1);
            i += 2;
        } else {
            i += 1;
        }
    }

    // Put the qmd together.
    let first = order.first().map(|i| units[*i].src.expect("src").0);
    let last = order.last().map(|i| units[*i].src.expect("src").1);
    let (Some(first), Some(last)) = (first, last) else {
        return Err(Rejection::new(
            "Nothing in this deck comes from the document's own text.",
        ));
    };
    let mut out = String::from(&qmd[..first]);
    let mut emitted_any = false;
    let mut previous_old: Option<usize> = None;
    // Whether the last block written ends a slide's content so far: used to
    // tell a heading in the middle of a slide.
    let mut after_break = true;
    let mut seen_content = false;
    for (position, item) in items.iter().enumerate() {
        let kind = kind_of(item);
        // What follows a break decides how it is written.
        let next_block_is_heading = || {
            items[position + 1..]
                .iter()
                .find(|next| kind_of(next) == Some(Kind::Block) && text_of(next).is_some())
                .and_then(text_of)
                .is_some_and(|t| is_slide_heading(&t, level))
        };
        let text: Option<String> = match item {
            Item::New {
                kind: Kind::Break, ..
            } => (!next_block_is_heading()).then(|| "---".to_string()),
            Item::New {
                kind: Kind::Config,
                text,
            } => Some(qmd_options_block(text, true)),
            Item::New {
                kind: Kind::DocConfig,
                ..
            } => None,
            Item::New {
                kind: Kind::Block,
                text,
            } => Some(new_block_text(text)?),
            Item::Old { unit, core: None }
                if units[*unit].kind == Kind::Break
                    && units[*unit].src.is_none_or(|s| s.is_empty()) =>
            {
                // A break a heading made. It needs text only when no
                // heading follows it any more.
                (!next_block_is_heading()).then(|| "---".to_string())
            }
            other => text_of(other),
        };
        match kind {
            Some(Kind::Break) => after_break = true,
            Some(Kind::Block) => {
                if let Some(t) = &text {
                    if is_slide_heading(t, level) && seen_content && !after_break {
                        return Err(Rejection::new(format!(
                            "A level {} heading starts a new slide in the document, but the \
                             deck has one in the middle of a slide.",
                            heading_level(t)
                        ))
                        .hint("Use a deeper heading, or put a slide break before it."));
                    }
                    seen_content = true;
                    after_break = false;
                }
            }
            _ => {}
        }
        let Some(text) = text else {
            continue;
        };
        // What goes between this and what was written before it: the
        // document's own text when the two were neighbors there, a blank
        // line otherwise.
        let this_old = match item {
            Item::Old { unit, .. } if units[*unit].src.is_some_and(|s| !s.is_empty()) => {
                Some(*unit)
            }
            _ => None,
        };
        if emitted_any {
            let neighbors = match (previous_old, this_old) {
                (Some(a), Some(b)) => previous[b] == Some(a),
                _ => false,
            };
            if let (true, Some(a), Some(b)) = (neighbors, previous_old, this_old) {
                let (end, start) = (units[a].src.expect("src").1, units[b].src.expect("src").0);
                out.push_str(&qmd[end..start]);
            } else {
                out.push_str("\n\n");
                if let Some(b) = this_old
                    && !hidden[b].is_empty()
                {
                    out.push_str(&hidden[b]);
                    out.push_str("\n\n");
                }
            }
        }
        out.push_str(&text);
        emitted_any = true;
        previous_old = this_old;
    }
    if emitted_any && previous_old != order.last().copied() && !qmd[last..].starts_with('\n') {
        out.push('\n');
    }
    out.push_str(&qmd[last..]);
    Ok(out)
}

/// A unit that is gone from the deck must have source text to remove.
fn check_removable(unit: &Unit) -> Result<(), Rejection> {
    match unit.kind {
        Kind::DocConfig => Err(Rejection::new(
            "The deck's options cannot be removed from the deck.",
        )
        .hint("Change them in the document's front matter.")),
        Kind::Block if unit.src.is_none() => Err(Rejection::new(
            "This block was made by Quarto, not written in the document, so it cannot be removed \
             from the deck.",
        )),
        _ => Ok(()),
    }
}

/// Units that share one piece of source stay together, in order.
fn check_ties(units: &[Unit], items: &[Item]) -> Result<(), Rejection> {
    let positions: Vec<Option<usize>> = (0..units.len())
        .map(|u| {
            items
                .iter()
                .position(|item| matches!(item, Item::Old { unit, .. } if *unit == u))
        })
        .collect();
    for (index, unit) in units.iter().enumerate() {
        if !unit.tied {
            continue;
        }
        let together = match (positions[index - 1], positions[index]) {
            (Some(a), Some(b)) => b == a + 1,
            (None, None) => true,
            _ => false,
        };
        if !together {
            return Err(Rejection::new(
                "These blocks come from one code cell and cannot be separated in the deck.",
            )
            .hint("Move or wrap them together, or change the cell in the document."));
        }
    }
    Ok(())
}

fn heading_level(text: &str) -> usize {
    text.chars().take_while(|c| *c == '#').count()
}

/// Whether `text` is a heading that starts a slide in qmd.
fn is_slide_heading(text: &str, slide_level: usize) -> bool {
    let level = heading_level(text);
    level >= 1 && level <= slide_level && text[level..].starts_with([' ', '\t'])
}

/// A slide's options as qmd writes them. `block` is the deck's fenced block.
fn qmd_options_block(block: &str, scoped: bool) -> String {
    let mut lines: Vec<&str> = block.lines().collect();
    if lines.first().is_some_and(|l| is_yaml_fence(l)) {
        lines.remove(0);
    }
    if lines.last().is_some_and(|l| is_yaml_fence(l)) {
        lines.pop();
    }
    let scope = if scoped { "_scope: lexical\n" } else { "" };
    format!("---\n{scope}{}\n---", lines.join("\n"))
}

// ── New text ────────────────────────────────────────────────────────

fn is_div_fence(line: &str) -> bool {
    line.trim_start().starts_with(":::")
}

/// New deck text as qmd. The two dialects agree on nearly everything, so
/// this mostly checks: the text must mean in qmd what it means to emil.js.
fn new_block_text(text: &str) -> Result<String, Rejection> {
    let converted: Vec<String> = text.lines().map(qmd_fence_line).collect();
    let converted = converted.join("\n");
    // Fence lines alone are the two halves of a wrapper put around blocks
    // that were already there. Each is not a block by itself.
    if converted.lines().all(is_div_fence) {
        return Ok(converted);
    }
    check_new_text(&converted)?;
    Ok(converted)
}

/// A div's opening line as qmd spells it: a `.column` or `.row` size is a
/// percentage there and a bare number in emil.js.
fn qmd_fence_line(line: &str) -> String {
    if !is_div_fence(line) {
        return line.to_string();
    }
    let Some(mut attr) = FenceAttr::parse(line) else {
        return line.to_string();
    };
    if attr.sizes_are_percent() {
        attr.add_percent();
        return attr.write();
    }
    line.to_string()
}

/// Whether Quarto reads `text` as emil.js does. Each block must be one the
/// forward pass would copy unchanged, or one of the few it rewrites without
/// changing what it says.
fn check_new_text(text: &str) -> Result<(), Rejection> {
    let refuse = |what: &str| {
        Rejection::new(format!(
            "The new text has {what}, which Quarto and emil.js read differently."
        ))
        .hint("Make this change in the document.")
    };
    // With its line end, as the reader wants it. Ranges are into this text.
    let text = &format!("{text}\n");
    let Ok((parsed, _, _)) = pampa::readers::qmd::read(
        text.as_bytes(),
        false,
        "<deck>",
        &mut std::io::sink(),
        true,
        None,
    ) else {
        return Err(refuse("Markdown that Quarto cannot parse"));
    };
    fn check(block: &Block, text: &str) -> Result<(), &'static str> {
        let slice = block
            .source_info()
            .resolve_byte_range()
            .and_then(|(_, start, end)| text.get(start..end))
            .map(str::trim);
        if let Some(slice) = slice
            && is_verbatim(block, slice)
        {
            return Ok(());
        }
        match block {
            Block::CodeBlock(_) | Block::Table(_) => Ok(()),
            Block::RawBlock(raw) if raw.format == "html" => Ok(()),
            Block::Div(div) => div.content.iter().try_for_each(|b| check(b, text)),
            Block::Figure(_) => Err("a figure"),
            Block::HorizontalRule(_) => Err("a rule"),
            Block::BlockMetadata(_) => Err("a metadata block"),
            _ => Err("text"),
        }
    }
    for block in &parsed.blocks {
        check(block, text).map_err(refuse)?;
    }
    Ok(())
}

// ── Edits inside a unit ─────────────────────────────────────────────

/// The new source text of `unit`, given the hunks that fall inside it.
fn edited_core(
    qmd: &str,
    sidecar: &Sidecar,
    unit: &Unit,
    hunks: &[Hunk],
    old: &Lines,
    new: &Lines,
) -> Result<String, Rejection> {
    // The unit's new text in the deck.
    let new_text = {
        let mut lines: Vec<&str> = Vec::new();
        let mut at = unit.lines.start;
        for hunk in hunks {
            lines.extend((at..hunk.a0).map(|i| old.line(i)));
            lines.extend((hunk.b0..hunk.b1).map(|i| new.line(i)));
            at = hunk.a1;
        }
        lines.extend((at..unit.lines.end).map(|i| old.line(i)));
        lines.join("\n")
    };
    match unit.kind {
        Kind::Config => {
            let scoped = unit
                .src
                .is_none_or(|s| qmd[s.0..s.1].lines().any(|l| l.starts_with("_scope")));
            return Ok(qmd_options_block(&new_text, scoped));
        }
        Kind::DocConfig => {
            let Some(src) = unit.src.filter(|s| !s.is_empty()) else {
                return Err(Rejection::new(
                    "The document has no front matter to hold the deck's options.",
                ));
            };
            let old_text = old.text[unit.out.0..unit.out.1].to_string();
            return edit_front_matter(&qmd[src.0..src.1], &old_text, &new_text);
        }
        Kind::Break => {
            return Err(Rejection::new("A slide break cannot be edited."));
        }
        Kind::Block => {}
    }
    let Some(src) = unit.src else {
        return Err(Rejection::new(
            "This block was made by Quarto, not written in the document, so it cannot be edited \
             in the deck.",
        ));
    };
    let segments = &sidecar.segments[unit.segments.clone()];
    // Edits of the qmd, as (range, text), all inside `src`.
    let mut edits: Vec<TextEdit> = Vec::new();
    // Verbatim segments that changed: their new text is checked below.
    let mut changed: Vec<usize> = Vec::new();
    let real: Vec<&Segment> = segments
        .iter()
        .filter(|s| s.kind != SegmentKind::Glue)
        .collect();
    let line_start = |line: usize| old.starts[line];
    let line_end = |line: usize| old.starts[line] + old.line(line).len();
    for hunk in hunks {
        let new_lines: Vec<&str> = (hunk.b0..hunk.b1).map(|i| new.line(i)).collect();

        // Lines put in, none taken out.
        if hunk.a0 == hunk.a1 {
            let at = if hunk.a0 >= unit.lines.end {
                unit.out.1 + 1
            } else {
                line_start(hunk.a0)
            };
            // In the middle of a copied part: the same lines, same place.
            if let Some(segment) = real.iter().find(|s| s.out.0 < at && at <= s.out.1) {
                let (SegmentKind::Verbatim, Some(src)) = (segment.kind, segment.src) else {
                    return Err(not_editable(segment));
                };
                let offset = src.0 + (at - segment.out.0);
                edits.push(TextEdit {
                    start: offset,
                    end: offset,
                    text: format!("{}\n", new_lines.join("\n")),
                });
                changed.push(index_of(segments, segment));
                continue;
            }
            // Right under a copied part, with no blank line: more of it.
            let leads = new_lines.first().is_some_and(|l| !l.trim().is_empty());
            let trails = new_lines.last().is_some_and(|l| !l.trim().is_empty());
            if leads
                && let Some(segment) = real.iter().find(|s| s.out.1 + 1 == at)
                && let (SegmentKind::Verbatim, Some(src)) = (segment.kind, segment.src)
            {
                edits.push(TextEdit {
                    start: src.1,
                    end: src.1,
                    text: format!("\n{}", new_lines.join("\n")),
                });
                changed.push(index_of(segments, segment));
                continue;
            }
            // Right above one.
            if trails
                && let Some(segment) = real.iter().find(|s| s.out.0 == at)
                && let (SegmentKind::Verbatim, Some(src)) = (segment.kind, segment.src)
            {
                edits.push(TextEdit {
                    start: src.0,
                    end: src.0,
                    text: format!("{}\n", new_lines.join("\n")),
                });
                changed.push(index_of(segments, segment));
                continue;
            }
            // Between the unit's parts: new text after the part before it.
            let joined = new_lines.join("\n");
            let added = joined.trim();
            if added.is_empty() {
                continue;
            }
            let before = real.iter().rev().find(|s| s.out.1 < at && s.src.is_some());
            let Some(before) = before else {
                return Err(Rejection::new(
                    "There is no place in the document for this new text.",
                ));
            };
            let offset = before.src.expect("src").1;
            let added = new_block_text(added)?;
            let text = if before.lens.as_deref() == Some("div-open") {
                format!("\n{added}\n")
            } else {
                format!("\n\n{added}")
            };
            edits.push(TextEdit {
                start: offset,
                end: offset,
                text,
            });
            continue;
        }

        // Lines taken out, with or without others in their place.
        let (a, b) = (line_start(hunk.a0), line_end(hunk.a1 - 1));
        let touched: Vec<&Segment> = real
            .iter()
            .filter(|s| s.out.0 < b && a < s.out.1)
            .copied()
            .collect();
        let Some(first) = touched.first().copied() else {
            // Only blank lines went.
            if new_lines.iter().all(|l| l.trim().is_empty()) {
                continue;
            }
            return Err(Rejection::new(
                "There is no place in the document for this new text.",
            ));
        };
        let partial = touched.len() == 1
            && first.out.0 <= a
            && b <= first.out.1
            && !(a == first.out.0 && b == first.out.1);
        let whole_line_part = touched.len() == 1
            && a == first.out.0
            && b == first.out.1
            && matches!(first.lens.as_deref(), Some("div-open" | "div-close"));
        if partial {
            // Some lines of one part.
            let (SegmentKind::Verbatim, Some(src)) = (first.kind, first.src) else {
                return Err(not_editable(first));
            };
            let (mut from, mut to) = (a, b);
            let text = new_lines.join("\n");
            if new_lines.is_empty() {
                // Take a line end with the lines.
                if to < first.out.1 {
                    to += 1;
                } else {
                    from -= 1;
                }
            }
            edits.push(TextEdit {
                start: src.0 + (from - first.out.0),
                end: src.0 + (to - first.out.0),
                text,
            });
            changed.push(index_of(segments, first));
            continue;
        }
        if whole_line_part && !new_lines.is_empty() {
            // A fence line, changed.
            let Some(src) = first.src else {
                return Err(not_editable(first));
            };
            if first.lens.as_deref() == Some("div-close") {
                let fence = new_lines[0].trim();
                if new_lines.len() == 1 && fence.len() >= 3 && fence.chars().all(|c| c == ':') {
                    // Only the fence's length changed. qmd does not care.
                    continue;
                }
                return Err(not_editable(first));
            }
            let old_line = &old.text[first.out.0..first.out.1];
            let mut replacement = invert_div_open(old_line, new_lines[0], &qmd[src.0..src.1])?;
            if new_lines.len() > 1 {
                let added = new_block_text(new_lines[1..].join("\n").trim())?;
                replacement.push('\n');
                replacement.push_str(&added);
                replacement.push('\n');
            }
            edits.push(TextEdit {
                start: src.0,
                end: src.1,
                text: replacement,
            });
            continue;
        }
        // Whole parts, replaced or removed.
        let whole = touched.iter().all(|s| a <= s.out.0 && s.out.1 <= b);
        let opens = touched
            .iter()
            .filter(|s| s.lens.as_deref() == Some("div-open"))
            .count();
        let closes = touched
            .iter()
            .filter(|s| s.lens.as_deref() == Some("div-close"))
            .count();
        let sources: Option<Vec<Span>> = touched.iter().map(|s| s.src).collect();
        let (true, Some(sources)) = (whole && opens == closes, sources) else {
            return Err(not_editable(first));
        };
        let start = sources.iter().map(|s| s.0).min().expect("a part");
        let end = sources.iter().map(|s| s.1).max().expect("a part");
        let joined = new_lines.join("\n");
        let added = joined.trim();
        if !added.is_empty() {
            edits.push(TextEdit {
                start,
                end,
                text: new_block_text(added)?,
            });
            continue;
        }
        // Removed: take the blank line before it as well, or the one after
        // it when it was the first thing in its div.
        let head = &qmd[src.0..start];
        let after_open = head.trim_end().lines().last().is_some_and(is_div_fence);
        if after_open {
            let tail = &qmd[end..src.1];
            let next = tail.len() - tail.trim_start().len();
            edits.push(TextEdit {
                start,
                end: end + next,
                text: String::new(),
            });
        } else {
            edits.push(TextEdit {
                start: start - (head.len() - head.trim_end().len()),
                end,
                text: String::new(),
            });
        }
    }
    edits.sort_by_key(|e| (e.start, e.end));
    for pair in edits.windows(2) {
        if pair[1].start < pair[0].end {
            return Err(Rejection::new(
                "Two changes to the same place of this block cannot be told apart.",
            ));
        }
    }
    // Each changed copy must still read the same in both dialects.
    for index in changed {
        let s = segments[index].src.expect("src");
        let local: Vec<TextEdit> = edits
            .iter()
            .filter(|e| s.0 <= e.start && e.end <= s.1)
            .map(|e| TextEdit {
                start: e.start - s.0,
                end: e.end - s.0,
                text: e.text.clone(),
            })
            .collect();
        let text = apply_edits(&qmd[s.0..s.1], &local);
        if !text.trim().is_empty() {
            check_new_text(text.trim())?;
        }
    }
    let local: Vec<TextEdit> = edits
        .into_iter()
        .map(|e| TextEdit {
            start: e.start - src.0,
            end: e.end - src.0,
            text: e.text,
        })
        .collect();
    Ok(apply_edits(&qmd[src.0..src.1], &local))
}

/// The place of `segment` in `segments`, which holds it.
fn index_of(segments: &[Segment], segment: &Segment) -> usize {
    segments
        .iter()
        .position(|s| s.out == segment.out)
        .expect("a segment of this unit")
}

fn not_editable(segment: &Segment) -> Rejection {
    let what = match (segment.kind, segment.lens.as_deref()) {
        (SegmentKind::Opaque, _) => "This block was made by Quarto when it ran the document",
        (_, Some("written")) => {
            "Quarto rewrote this block for emil.js (a footnote, a table, a figure)"
        }
        _ => "This part of the deck has no text of its own in the document",
    };
    Rejection::new(format!("{what}, so it cannot be edited in the deck."))
        .hint("Change it in the document. It can still be moved or removed here.")
}

// ── Div attributes ──────────────────────────────────────────────────

/// A div's opening line: its colons and its attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FenceAttr {
    indent: String,
    colons: usize,
    id: Option<String>,
    classes: Vec<String>,
    /// Key, value, and whether the value was quoted.
    pairs: Vec<(String, String, bool)>,
}

impl FenceAttr {
    /// `::: {#id .class key=value}`, or `::: name`. `None` when the line is
    /// not a fence this reader understands.
    fn parse(line: &str) -> Option<Self> {
        let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
        let rest = &line[indent.len()..];
        let colons = rest.chars().take_while(|c| *c == ':').count();
        if colons < 3 {
            return None;
        }
        let rest = rest[colons..].trim();
        let mut attr = Self {
            indent,
            colons,
            id: None,
            classes: Vec::new(),
            pairs: Vec::new(),
        };
        if rest.is_empty() {
            return Some(attr);
        }
        let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) else {
            // `::: name` is a class. Trailing colons are decoration.
            let name = rest.trim_end_matches(':').trim();
            if name.is_empty() || name.contains(char::is_whitespace) {
                return None;
            }
            attr.classes.push(name.to_string());
            return Some(attr);
        };
        let mut chars = inner.chars().peekable();
        loop {
            while chars.next_if(|c| c.is_whitespace()).is_some() {}
            let Some(first) = chars.peek().copied() else {
                break;
            };
            let mut token = String::new();
            let mut value: Option<(String, bool)> = None;
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                if c == '=' && first != '#' && first != '.' {
                    let quote = chars.next_if(|c| *c == '"' || *c == '\'');
                    let mut text = String::new();
                    match quote {
                        Some(q) => {
                            for c in chars.by_ref() {
                                if c == q {
                                    break;
                                }
                                text.push(c);
                            }
                        }
                        None => {
                            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                                text.push(c);
                            }
                        }
                    }
                    value = Some((text, quote.is_some()));
                    break;
                }
                token.push(c);
            }
            match (first, value) {
                (_, Some((text, quoted))) => attr.pairs.push((token, text, quoted)),
                ('#', None) => attr.id = Some(token[1..].to_string()),
                ('.', None) => attr.classes.push(token[1..].to_string()),
                _ => return None,
            }
        }
        Some(attr)
    }

    fn write(&self) -> String {
        let mut tokens: Vec<String> = Vec::new();
        if let Some(id) = &self.id {
            tokens.push(format!("#{id}"));
        }
        tokens.extend(self.classes.iter().map(|c| format!(".{c}")));
        for (key, value, quoted) in &self.pairs {
            let simple = !value.is_empty()
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
            if *quoted || !simple {
                tokens.push(format!("{key}=\"{}\"", value.replace('"', "&quot;")));
            } else {
                tokens.push(format!("{key}={value}"));
            }
        }
        let fence = ":".repeat(self.colons);
        if tokens.is_empty() {
            format!("{}{fence}", self.indent)
        } else {
            format!("{}{fence} {{{}}}", self.indent, tokens.join(" "))
        }
    }

    /// Whether `width` and `height` are percentages in qmd for this div.
    fn sizes_are_percent(&self) -> bool {
        self.classes.iter().any(|c| c == "column" || c == "row")
    }

    fn add_percent(&mut self) {
        for (key, value, quoted) in &mut self.pairs {
            if key == "width" && !value.is_empty() && value.parse::<f64>().is_ok() {
                value.push('%');
                *quoted = true;
            }
        }
    }
}

/// The qmd's opening line after the deck's went from `old_out` to `new_out`.
/// Only what changed in the deck changes in the qmd: the rest of the qmd's
/// line (attributes Quarto keeps to itself, its fence length) stays.
fn invert_div_open(old_out: &str, new_out: &str, src_line: &str) -> Result<String, Rejection> {
    let unreadable =
        || Rejection::new("This block's opening line is not one Quarto can change for you.");
    let old = FenceAttr::parse(old_out).ok_or_else(unreadable)?;
    let new = FenceAttr::parse(new_out).ok_or_else(|| {
        Rejection::new("A block's opening line was replaced by something else.")
            .hint("Change it in the document.")
    })?;
    let mut src = FenceAttr::parse(src_line).ok_or_else(unreadable)?;
    if old.id != new.id {
        src.id = new.id.clone();
    }
    for class in &old.classes {
        if !new.classes.contains(class) {
            src.classes.retain(|c| c != class);
        }
    }
    for class in &new.classes {
        if !old.classes.contains(class) && !src.classes.contains(class) {
            src.classes.push(class.clone());
        }
    }
    let percent = src.sizes_are_percent();
    let to_src = |key: &str, value: &str| {
        if percent && key == "width" && value.parse::<f64>().is_ok() {
            format!("{value}%")
        } else {
            value.to_string()
        }
    };
    for (key, _, _) in &old.pairs {
        if !new.pairs.iter().any(|(k, _, _)| k == key) {
            src.pairs.retain(|(k, _, _)| k != key);
        }
    }
    for (key, value, _) in &new.pairs {
        let before = old.pairs.iter().find(|(k, _, _)| k == key);
        if before.is_some_and(|(_, v, _)| v == value) {
            continue;
        }
        let value = to_src(key, value);
        match src.pairs.iter_mut().find(|(k, _, _)| k == key) {
            Some(pair) => pair.1 = value,
            None => {
                let quoted = value.ends_with('%');
                src.pairs.push((key.clone(), value, quoted));
            }
        }
    }
    Ok(src.write())
}

// ── Front matter ────────────────────────────────────────────────────

/// The document's front matter after the deck's document block went from
/// `old_block` to `new_block`. Only a key with a plain value that sits on
/// its own line of the front matter can be carried back: the deck's block
/// is put together from several places (the `format` options, shorthands,
/// the brand), and the rest have no single line to change.
fn edit_front_matter(
    front_matter: &str,
    old_block: &str,
    new_block: &str,
) -> Result<String, Rejection> {
    let refuse = |key: &str| {
        Rejection::new(format!(
            "The deck's `{key}` option cannot be changed from the deck."
        ))
        .hint("Change it in the document's front matter.")
    };
    let parse = |block: &str| -> Option<serde_yaml::Mapping> {
        let inner: Vec<&str> = block.lines().filter(|l| !is_yaml_fence(l)).collect();
        serde_yaml::from_str(&inner.join("\n")).ok()
    };
    let (Some(old), Some(new)) = (parse(old_block), parse(new_block)) else {
        return Err(Rejection::new("The deck's options are not valid YAML."));
    };
    let scalar = |value: &serde_yaml::Value| -> Option<String> {
        match value {
            serde_yaml::Value::String(_)
            | serde_yaml::Value::Number(_)
            | serde_yaml::Value::Bool(_) => {
                Some(serde_yaml::to_string(value).ok()?.trim_end().to_string())
            }
            _ => None,
        }
    };
    let mut lines: Vec<String> = front_matter.lines().map(str::to_string).collect();
    let find = |lines: &[String], key: &str| -> Result<usize, Rejection> {
        let matches: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                l.trim_start()
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with(':'))
            })
            .map(|(i, _)| i)
            .collect();
        match matches.as_slice() {
            [one] => Ok(*one),
            _ => Err(refuse(key)),
        }
    };
    let keys: Vec<&serde_yaml::Value> = old.keys().chain(new.keys()).collect();
    let mut done: Vec<&serde_yaml::Value> = Vec::new();
    for key in keys {
        if done.contains(&key) {
            continue;
        }
        done.push(key);
        let name = key.as_str().unwrap_or_default();
        match (old.get(key), new.get(key)) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) => {
                let (Some(_), Some(value)) = (scalar(a), scalar(b)) else {
                    return Err(refuse(name));
                };
                let index = find(&lines, name)?;
                let line = &lines[index];
                let indent = &line[..line.len() - line.trim_start().len()];
                lines[index] = format!("{indent}{name}: {value}");
            }
            (None, Some(b)) => {
                let Some(value) = scalar(b) else {
                    return Err(refuse(name));
                };
                // Beside the deck's other options when the document nests
                // them under `format: emiljs:`, at the top level otherwise.
                let nested = lines
                    .iter()
                    .position(|l| l.trim_end() == "  emiljs:")
                    .filter(|i| *i > 0 && lines[*i - 1].trim_end() == "format:");
                let close = lines.len() - 1;
                match nested {
                    Some(at) => lines.insert(at + 1, format!("    {name}: {value}")),
                    None => lines.insert(close, format!("{name}: {value}")),
                }
            }
            (Some(a), None) => {
                if scalar(a).is_none() {
                    return Err(refuse(name));
                }
                let index = find(&lines, name)?;
                lines.remove(index);
            }
            (None, None) => {}
        }
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emiljs::deck::{DeckOptions, write_deck_mapped};

    /// The forward pass on `qmd`, as far as a document with no code needs
    /// it: parse, write the deck, make the sidecar.
    fn forward(qmd: &str) -> (String, Sidecar) {
        let (pandoc, _, _) = pampa::readers::qmd::read(
            qmd.as_bytes(),
            false,
            "deck.qmd",
            &mut std::io::sink(),
            true,
            None,
        )
        .expect("parse");
        let options = DeckOptions::from_meta(&pandoc.meta);
        let text = qmd.to_string();
        let source = move |id: usize| (id == 0).then(|| text.clone());
        let out = write_deck_mapped(&pandoc, &options, &source, Some(0));
        let mut sidecar = Sidecar::new(
            "deck.qmd",
            qmd,
            "deck-emiljs.md",
            &out.markdown,
            out.segments,
        );
        sidecar.slide_level = options.slide_level;
        (out.markdown, sidecar)
    }

    /// Make `edit` to the deck of `qmd` and return the qmd after the reverse
    /// pass. Checks PutGet on the way: rendering the new qmd gives the
    /// edited deck.
    fn round_trip(qmd: &str, edit: impl Fn(&str) -> String) -> String {
        let (old_md, sidecar) = forward(qmd);
        let new_md = edit(&old_md);
        assert_ne!(old_md, new_md, "the edit changed nothing:\n{old_md}");
        let edits = reverse(qmd, &sidecar, &old_md, &new_md)
            .unwrap_or_else(|r| panic!("rejected: {r}\n--- deck\n{new_md}"));
        let new_qmd = apply_edits(qmd, &edits);
        let (again, _) = forward(&new_qmd);
        assert_eq!(
            again, new_md,
            "PutGet: the new document does not give the edited deck\n--- qmd\n{new_qmd}"
        );
        new_qmd
    }

    fn rejected(qmd: &str, edit: impl Fn(&str) -> String) -> Rejection {
        let (old_md, sidecar) = forward(qmd);
        let new_md = edit(&old_md);
        reverse(qmd, &sidecar, &old_md, &new_md).expect_err("the edit should be refused")
    }

    const DECK: &str = "---\ntitle: T\ntheme: dark\n---\n\n## One\n\nFirst _paragraph_.\n\n- a\n- b\n\n## Two\n\n---\n_scope: lexical\nvariant: section\n---\n\n::: {.columns}\n::: {.column width=\"40%\"}\nLeft\n:::\n::: {.column width=\"60%\"}\nRight\n:::\n:::\n\n---\n\nNo heading here.\n\n::: {.callout-note}\nA note.\n:::\n";

    #[test]
    fn an_unchanged_deck_changes_nothing() {
        // GetPut.
        for qmd in [
            DECK,
            include_str!("../../tests/integration/fixtures/emiljs/prose.qmd"),
            include_str!("../../tests/integration/fixtures/emiljs/layout.qmd"),
        ] {
            let (md, sidecar) = forward(qmd);
            assert_eq!(reverse(qmd, &sidecar, &md, &md), Ok(Vec::new()));
            // And through the rebuild, which the shortcut above skips.
            assert_eq!(rebuild(qmd, &sidecar, &md, &md).as_deref(), Ok(qmd));
        }
    }

    #[test]
    fn a_stale_sidecar_is_refused() {
        let (md, sidecar) = forward(DECK);
        let other = DECK.replace("First", "Other");
        let r = reverse(&other, &sidecar, &md, &md).unwrap_err();
        assert!(r.message.contains("out of date"), "{r}");
    }

    #[test]
    fn text_edit_in_a_paragraph_is_the_same_edit_in_the_qmd() {
        let qmd = round_trip(DECK, |md| {
            md.replace("First _paragraph_.", "First _sentence_, edited.")
        });
        assert_eq!(
            qmd,
            DECK.replace("First _paragraph_.", "First _sentence_, edited.")
        );
        // The edit is as small as the change.
        let (md, sidecar) = forward(DECK);
        let edits = reverse(
            DECK,
            &sidecar,
            &md,
            &md.replace("_paragraph_.", "_sentence_."),
        )
        .unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(&DECK[edits[0].start..edits[0].end], "paragraph");
        assert_eq!(edits[0].text, "sentence");
    }

    #[test]
    fn list_item_added() {
        let qmd = round_trip(DECK, |md| md.replace("- a\n- b", "- a\n- b\n- c"));
        assert!(qmd.contains("- a\n- b\n- c\n\n## Two"), "{qmd}");
    }

    #[test]
    fn block_removed_and_block_added() {
        let qmd = round_trip(DECK, |md| md.replace("- a\n- b\n\n", ""));
        assert!(!qmd.contains("- a"), "{qmd}");
        assert!(qmd.contains("First _paragraph_.\n\n## Two"), "{qmd}");

        let qmd = round_trip(DECK, |md| {
            md.replace("- a\n- b", "- a\n- b\n\nA new paragraph.")
        });
        assert!(
            qmd.contains("- a\n- b\n\nA new paragraph.\n\n## Two"),
            "{qmd}"
        );
    }

    #[test]
    fn blocks_swapped_within_a_slide() {
        let qmd = round_trip(DECK, |md| {
            md.replace(
                "First _paragraph_.\n\n- a\n- b",
                "- a\n- b\n\nFirst _paragraph_.",
            )
        });
        assert!(
            qmd.contains("## One\n\n- a\n- b\n\nFirst _paragraph_.\n\n## Two"),
            "{qmd}"
        );
    }

    #[test]
    fn position_added_to_a_block_wraps_it_in_the_qmd() {
        let qmd = round_trip(DECK, |md| {
            md.replace(
                "First _paragraph_.",
                "::: {left=10 top=20 width=40}\nFirst _paragraph_.\n:::",
            )
        });
        assert!(
            qmd.contains("::: {left=10 top=20 width=40}\n\nFirst _paragraph_.\n\n:::"),
            "{qmd}"
        );
    }

    #[test]
    fn position_changed_on_a_copied_div() {
        let source = "## S\n\n::: {left=10 top=30 width=45}\nGet in bed.\n:::\n";
        let qmd = round_trip(source, |md| md.replace("left=10 top=30", "left=25 top=35"));
        assert_eq!(qmd, source.replace("left=10 top=30", "left=25 top=35"));
    }

    #[test]
    fn attribute_changed_on_a_rewritten_fence() {
        // The deck has `width=40`; the qmd keeps its own spelling.
        let qmd = round_trip(DECK, |md| {
            md.replace("{.column width=40}", "{.column width=30}")
        });
        assert_eq!(qmd, DECK.replace("width=\"40%\"", "width=\"30%\""));

        let qmd = round_trip(DECK, |md| {
            // In the order the forward pass writes attributes (by key), so
            // that the deck comes back exactly. Another order comes back
            // reordered, which emil.js reads the same.
            md.replace("{.column width=60}", "{.column .wide top=5 width=60}")
        });
        assert!(
            qmd.contains("::: {.column .wide width=\"60%\" top=5}"),
            "{qmd}"
        );
    }

    #[test]
    fn text_edited_inside_a_column() {
        let qmd = round_trip(DECK, |md| md.replace("\nLeft\n", "\nLeft side\n"));
        assert_eq!(qmd, DECK.replace("\nLeft\n", "\nLeft side\n"));
    }

    #[test]
    fn slides_swapped_keep_their_source() {
        // Slide 3 (after a rule, with a callout Quarto rewrote) goes first.
        let (old_md, _) = forward(DECK);
        let third = old_md
            .split("\n\n***\n\n")
            .nth(2)
            .unwrap()
            .trim_end()
            .to_string();
        let qmd = round_trip(DECK, |md| {
            let parts: Vec<&str> = md.trim_end().split("\n\n***\n\n").collect();
            let doc_end = parts[0].find("## One").unwrap();
            let (doc, first) = parts[0].split_at(doc_end);
            format!(
                "{doc}{}\n\n***\n\n{first}\n\n***\n\n{}\n",
                parts[2], parts[1]
            )
        });
        assert!(third.contains("::: {.callout-note}"));
        // The callout moved with its slide.
        let callout = qmd
            .find("::: {.callout-note}\nA note.\n:::")
            .expect("callout");
        assert!(callout < qmd.find("## One").unwrap(), "{qmd}");
    }

    #[test]
    fn slide_removed() {
        let qmd = round_trip(DECK, |md| {
            let parts: Vec<&str> = md.trim_end().split("\n\n***\n\n").collect();
            format!("{}\n\n***\n\n{}\n", parts[0], parts[2])
        });
        assert!(!qmd.contains("## Two"), "{qmd}");
        assert!(!qmd.contains("variant: section"), "{qmd}");
        assert!(qmd.contains("- a\n- b\n\n---\n\nNo heading here."), "{qmd}");
    }

    #[test]
    fn slide_added_with_and_without_a_heading() {
        let qmd = round_trip(DECK, |md| {
            md.replace(
                "\n\n***\n\n---\nvariant",
                "\n\n***\n\n## New\n\nFresh.\n\n***\n\n---\nvariant",
            )
        });
        // A heading starts the slide; no rule is written.
        assert!(
            qmd.contains("- a\n- b\n\n## New\n\nFresh.\n\n## Two"),
            "{qmd}"
        );

        let qmd = round_trip(DECK, |md| {
            md.replace(
                "\n\n***\n\n---\nvariant",
                "\n\n***\n\nNo title.\n\n***\n\n---\nvariant",
            )
        });
        assert!(
            qmd.contains("- a\n- b\n\n---\n\nNo title.\n\n## Two"),
            "{qmd}"
        );
    }

    #[test]
    fn slide_options_changed_added_and_removed() {
        let qmd = round_trip(DECK, |md| md.replace("variant: section", "variant: title"));
        assert_eq!(qmd, DECK.replace("variant: section", "variant: title"));

        // Added to a slide with a heading: they go after the heading.
        let qmd = round_trip(DECK, |md| {
            md.replace("## One", "---\nvariant: title\n---\n\n## One")
        });
        assert!(
            qmd.contains("## One\n\n---\n_scope: lexical\nvariant: title\n---\n\nFirst"),
            "{qmd}"
        );

        let qmd = round_trip(DECK, |md| md.replace("---\nvariant: section\n---\n\n", ""));
        assert!(qmd.contains("## Two\n\n::: {.columns}"), "{qmd}");
    }

    #[test]
    fn document_option_changed() {
        let qmd = round_trip(DECK, |md| md.replace("theme: dark", "theme: nord"));
        assert_eq!(qmd, DECK.replace("theme: dark", "theme: nord"));
    }

    #[test]
    fn edits_quarto_cannot_place_are_refused() {
        // In a paragraph Quarto rewrote: its footnote is not in the deck.
        let r = rejected("## S\n\nText^[A note.] here.\n", |md| {
            md.replace("Text here.", "Changed here.")
        });
        assert!(r.message.contains("rewrote this block"), "{r}");
        // A slide-level heading in the middle of a slide.
        let r = rejected(DECK, |md| md.replace("- a\n- b", "- a\n- b\n\n## Stray"));
        assert!(r.message.contains("starts a new slide"), "{r}");
        // A footnote, which emil.js does not have.
        let r = rejected(DECK, |md| {
            md.replace("- a\n- b", "- a\n- b\n\nText^[note].")
        });
        assert!(r.message.contains("read differently"), "{r}");
        // Merging two slides when the second starts with a heading.
        let r = rejected(DECK, |md| {
            md.replace(
                "\n\n***\n\n---\nvariant: section\n---\n\n## Two",
                "\n\n## Two",
            )
        });
        assert!(r.message.contains("starts a new slide"), "{r}");
    }

    #[test]
    fn new_text_is_checked_against_both_dialects() {
        for ok in [
            "A new paragraph.",
            "- a\n- b\n- c",
            "## New\n\nFresh _text_.",
            "::: {left=10 top=20 width=40}\nBody\n:::",
            "```python\nprint(1)\n```",
        ] {
            check_new_text(ok).unwrap_or_else(|r| panic!("{ok:?}: {r}"));
        }
        // A callout is spelled the same way in both.
        check_new_text("::: {.callout-note}\nBody\n:::").unwrap();
        for bad in ["Text^[note].", "![A figure](pic.png){#fig-a}"] {
            assert!(check_new_text(bad).is_err(), "{bad:?}");
        }
    }

    /// Edits made mechanically to every unit of every fixture: remove it,
    /// swap it with the next one, move it to the end of the deck, add a
    /// word to it. Each is either refused with a reason or satisfies PutGet
    /// (rendering the new document gives the edited deck). Nothing panics,
    /// and most are accepted.
    #[test]
    fn generated_edits_round_trip_or_are_refused() {
        let fixtures = [
            ("deck", DECK),
            (
                "prose",
                include_str!("../../tests/integration/fixtures/emiljs/prose.qmd"),
            ),
            (
                "layout",
                include_str!("../../tests/integration/fixtures/emiljs/layout.qmd"),
            ),
        ];
        let (mut accepted, mut refused) = (0, 0);
        for (name, qmd) in fixtures {
            let (old_md, sidecar) = forward(qmd);
            let lines = Lines::new(&old_md);
            let units = units_of(&sidecar, &lines, qmd);
            let blocks: Vec<&Unit> = units.iter().filter(|u| u.kind == Kind::Block).collect();
            let text = |u: &Unit| old_md[u.out.0..u.out.1].to_string();
            let mut edits: Vec<(String, String)> = Vec::new();
            for (i, unit) in blocks.iter().enumerate() {
                // Remove, with the blank line before it.
                let mut removed = old_md.clone();
                removed.replace_range(unit.out.0 - 2..unit.out.1, "");
                edits.push((format!("remove block {i}"), removed));
                // Add a word at the end of its first line.
                let first_line_end = unit.out.0 + text(unit).lines().next().unwrap_or("").len();
                let mut typed = old_md.clone();
                typed.insert_str(first_line_end, " more");
                edits.push((format!("type in block {i}"), typed));
                // Swap with the next block.
                if let Some(next) = blocks.get(i + 1) {
                    let mut swapped = old_md[..unit.out.0].to_string();
                    swapped.push_str(&text(next));
                    swapped.push_str(&old_md[unit.out.1..next.out.0]);
                    swapped.push_str(&text(unit));
                    swapped.push_str(&old_md[next.out.1..]);
                    edits.push((format!("swap blocks {i} and {}", i + 1), swapped));
                }
                // Move to the end of the deck.
                if i + 1 < blocks.len() {
                    let mut moved = old_md.clone();
                    moved.replace_range(unit.out.0 - 2..unit.out.1, "");
                    let moved = format!("{}\n\n{}\n", moved.trim_end(), text(unit));
                    edits.push((format!("move block {i} to the end"), moved));
                }
                // Wrap in a positioned div.
                let mut wrapped = old_md.clone();
                wrapped.insert_str(unit.out.1, "\n::::::");
                wrapped.insert_str(unit.out.0, ":::::: {left=5 top=5 width=50}\n");
                edits.push((format!("wrap block {i}"), wrapped));
            }
            for (what, new_md) in edits {
                match reverse(qmd, &sidecar, &old_md, &new_md) {
                    Ok(text_edits) => {
                        let new_qmd = apply_edits(qmd, &text_edits);
                        let (again, _) = forward(&new_qmd);
                        // Up to the length of div fences, which the
                        // forward pass chooses itself.
                        let fences = |md: &str| -> String {
                            md.lines()
                                .map(|l| {
                                    let colons = l.chars().take_while(|c| *c == ':').count();
                                    if colons >= 3 {
                                        format!(":::{}\n", &l[colons..])
                                    } else {
                                        format!("{l}\n")
                                    }
                                })
                                .collect()
                        };
                        assert_eq!(
                            fences(&again),
                            fences(&new_md),
                            "{name}: {what}: PutGet\n--- qmd\n{new_qmd}"
                        );
                        accepted += 1;
                    }
                    Err(rejection) => {
                        assert!(!rejection.message.is_empty(), "{name}: {what}");
                        refused += 1;
                    }
                }
            }
        }
        eprintln!("emiljs reverse: {accepted} generated edits accepted, {refused} refused");
        assert!(accepted > refused, "{accepted} accepted, {refused} refused");
    }

    /// The JavaScript entry point counts in UTF-16 code units: `é` is two
    /// bytes and one unit, `😀` four bytes and two units.
    #[test]
    fn json_edits_are_in_utf16_units() {
        let qmd = "---\ntitle: T\n---\n\n## Café 😀\n\nUn _petit_ déjeuner.\n\n## Two\n\nFin.\n";
        let (old_md, sidecar) = forward(qmd);
        let new_md = old_md.replace("Fin.", "La fin.");
        let out: serde_json::Value =
            serde_json::from_str(&reverse_json(qmd, &sidecar.to_json(), &old_md, &new_md)).unwrap();
        assert_eq!(out["success"], true, "{out}");
        let new_qmd = out["qmd"].as_str().unwrap();
        assert!(new_qmd.ends_with("\n\nLa fin.\n"), "{new_qmd}");
        // Applying the edits the way JavaScript would gives the same text.
        let mut units: Vec<u16> = qmd.encode_utf16().collect();
        for edit in out["edits"].as_array().unwrap().iter().rev() {
            let (start, end) = (
                edit["start"].as_u64().unwrap() as usize,
                edit["end"].as_u64().unwrap() as usize,
            );
            units.splice(start..end, edit["text"].as_str().unwrap().encode_utf16());
        }
        assert_eq!(String::from_utf16(&units).unwrap(), new_qmd);
        // And the offsets are not the byte offsets.
        let start = out["edits"][0]["start"].as_u64().unwrap() as usize;
        assert!(start < qmd.find("Fin.").unwrap(), "{out}");
    }

    /// emil.js's editor, at the commit Quarto vendors, writes the opening
    /// fence twice when the text of a div with a generated child (a callout
    /// and its title) is edited. This is its output, and it is refused.
    #[test]
    fn an_edit_that_leaves_a_fence_open_is_refused() {
        let r = rejected(DECK, |md| {
            md.replace(
                "::: {.callout-note}\nA note.",
                "::: {.callout-note}\n::: {.callout-note}\nA changed note.",
            )
        });
        assert!(r.message.contains("never closed"), "{r}");
        let r = rejected(DECK, |md| md.replace("- a\n- b", "```r\n1 + 1"));
        assert!(r.message.contains("never closed"), "{r}");
        // The same edit, made well, is carried back.
        let qmd = round_trip(DECK, |md| md.replace("A note.", "A changed note."));
        assert_eq!(qmd, DECK.replace("A note.", "A changed note."));
    }

    #[test]
    fn json_refusals_carry_the_reason() {
        let footnote = "## S\n\nText^[A note.] here.\n";
        let (old_md, sidecar) = forward(footnote);
        let new_md = old_md.replace("Text here.", "Changed here.");
        let out: serde_json::Value = serde_json::from_str(&reverse_json(
            footnote,
            &sidecar.to_json(),
            &old_md,
            &new_md,
        ))
        .unwrap();
        assert_eq!(out["success"], false);
        assert!(out["error"].as_str().unwrap().contains("rewrote"), "{out}");
        assert!(
            out["hint"].as_str().unwrap().contains("in the document"),
            "{out}"
        );

        let (old_md, sidecar) = forward(DECK);
        let new_md = old_md.replace("A note.", "A changed note.");

        // A document that has moved on since the deck was written.
        let stale = DECK.replace("First", "Second");
        let out: serde_json::Value =
            serde_json::from_str(&reverse_json(&stale, &sidecar.to_json(), &old_md, &new_md))
                .unwrap();
        assert_eq!(out["success"], false);
        assert!(
            out["error"].as_str().unwrap().contains("out of date"),
            "{out}"
        );

        let out: serde_json::Value =
            serde_json::from_str(&reverse_json(DECK, "not json", &old_md, &new_md)).unwrap();
        assert_eq!(out["success"], false);
    }

    #[test]
    fn fence_attributes_parse_and_write() {
        let attr = FenceAttr::parse("::: {#x .column width=\"40%\" data-a=b}").unwrap();
        assert_eq!(attr.id.as_deref(), Some("x"));
        assert_eq!(attr.classes, ["column"]);
        assert_eq!(attr.write(), "::: {#x .column width=\"40%\" data-a=b}");
        assert_eq!(FenceAttr::parse("::: notes").unwrap().classes, ["notes"]);
        assert_eq!(FenceAttr::parse(":::: ").unwrap().write(), "::::");
        assert!(FenceAttr::parse("text").is_none());
    }

    #[test]
    fn line_diff_finds_separate_changes() {
        let a = ["a", "b", "c", "d", "e"];
        let b = ["a", "B", "c", "e", "f"];
        assert_eq!(
            diff_lines(&a, &b),
            vec![
                Hunk {
                    a0: 1,
                    a1: 2,
                    b0: 1,
                    b1: 2
                },
                Hunk {
                    a0: 3,
                    a1: 4,
                    b0: 3,
                    b1: 3
                },
                Hunk {
                    a0: 5,
                    a1: 5,
                    b0: 4,
                    b1: 5
                },
            ]
        );
        assert!(diff_lines(&a, &a).is_empty());
    }
}
