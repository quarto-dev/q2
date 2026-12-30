/*
 * emiljs/deck.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! Lowers a document to an emil.js deck: the *intermediate* Markdown file.
//!
//! The shape of a deck in emil.js's dialect:
//!
//! ```text
//! ---
//! title: Deck          <- document block: emil.js's own keys only
//! ---
//!
//! ---
//! variant: title       <- slide block: first thing in the slide
//! ---
//!
//! # First slide
//!
//! ***                  <- the only slide separator
//!
//! ## Second slide
//! ```
//!
//! The qmd side stays close to `format: revealjs`:
//!
//! - **A heading at or above `slide-level` starts a slide**, as does a
//!   top-level rule. The rule is [`crate::revealjs::slides`]'s, so
//!   `slide-level` means the same in both formats. `slide-level: 0` turns
//!   heading splitting off, which is Quarto 1's emiljs behavior.
//! - **A slide's options are a block-level metadata block** right after the
//!   slide's heading, or first in a slide that has none. Its YAML text is
//!   carried into the intermediate unchanged, minus `_scope: lexical`, and
//!   moved above the heading, where emil.js wants it.
//!
//!   The `_scope: lexical` line is required today: without it the qmd reader
//!   merges the block into the document metadata (quarto-dev/q2#1830).
//!   Quarto 1's spellings, an `emiljs` fence or a `{.yaml .slide}` fence as
//!   the first block of a slide, are read too.
//! - **There is no generated title slide.** emil.js has none, and Quarto 1's
//!   format drops `author`, `date` and the rest.

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::block::Block;
use quarto_pandoc_types::pandoc::Pandoc;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind};
use quarto_source_map::SourceInfo;

use super::dialect::DialectWriter;

/// The line emil.js splits slides on.
pub const SLIDE_BREAK: &str = "***";

/// Document keys emil.js accepts and Q2 passes through. emil.js rejects
/// unknown keys, so nothing else is written. The list is Quarto 1's
/// (`kEmiljsDocumentKeys`, `src/format/emiljs/format-emiljs.ts`) plus `lang`.
const DOCUMENT_KEYS: &[&str] = &[
    "title",
    "lang",
    "theme",
    "aspect",
    "dir",
    "writing-mode",
    "autoplay",
    "loop",
    "style",
    "fonts",
    "defaults",
    "vocabulary",
    "extensions",
    "callout-appearance",
    "callout-icon",
    "notes",
    "show-notes",
];

/// Reveal-style convenience keys, written under emil.js's `defaults:` unless
/// the document already sets the key there.
const DEFAULTS_ALIASES: &[&str] = &["footer", "logo", "slide-number"];

/// Slide keys that are a mistake at document level: the sign of a slide
/// options block that lost its `_scope: lexical` line and was merged into the
/// document metadata.
const SLIDE_ONLY_KEYS: &[&str] = &[
    "variant",
    "background",
    "background-position",
    "background-size",
    "background-video",
    "background-iframe",
    "layout-name",
    "hidden",
    "locked",
];

#[derive(Debug, Clone)]
pub struct DeckOptions {
    /// Headings at this level or above start a slide; 0 means none do.
    pub slide_level: usize,
}

impl Default for DeckOptions {
    fn default() -> Self {
        Self { slide_level: 2 }
    }
}

impl DeckOptions {
    /// Read `slide-level` from the merged metadata. The default is 2, as for
    /// `format: revealjs`.
    pub fn from_meta(meta: &ConfigValue) -> Self {
        let slide_level = meta
            .get("slide-level")
            .and_then(|v| v.as_int_lenient())
            .map_or(2, |n| n.clamp(0, 6) as usize);
        Self { slide_level }
    }
}

/// The intermediate file and what was noticed while writing it.
#[derive(Debug)]
pub struct Intermediate {
    pub markdown: String,
    pub slide_count: usize,
    pub diagnostics: Vec<DiagnosticMessage>,
}

/// One slide before writing: its options (YAML text, no fences) and blocks.
struct Slide<'a> {
    options: Option<String>,
    blocks: Vec<&'a Block>,
}

/// Write `ast` as an emil.js deck.
///
/// `source_text` returns the text of a source file by id. It is how a slide's
/// options keep the YAML the author wrote; when it returns `None` the options
/// are re-serialized from the parsed value.
pub fn write_deck(
    ast: &Pandoc,
    options: &DeckOptions,
    source_text: &dyn Fn(usize) -> Option<String>,
) -> Intermediate {
    let mut writer = DialectWriter::new();
    let mut diagnostics = Vec::new();

    let slides = split_slides(&ast.blocks, options, source_text, &mut diagnostics);

    let mut parts: Vec<String> = Vec::new();
    let document = document_block(&ast.meta, &mut diagnostics);
    let first_has_options = slides.first().is_some_and(|s| s.options.is_some());
    match document {
        Some(yaml) => parts.push(format!("---\n{yaml}\n---")),
        // A fence at the very top is always the document's. Slide 1's own
        // block needs a document block above it, and emil.js's `serialize`
        // drops an empty one, so write the one key every deck may have.
        None if first_has_options => parts.push("---\nlang: en\n---".to_string()),
        None => {}
    }

    let mut slide_texts: Vec<String> = Vec::new();
    for slide in &slides {
        let mut text = String::new();
        if let Some(yaml) = &slide.options {
            text.push_str(&format!("---\n{yaml}\n---"));
        }
        let owned: Vec<Block> = slide.blocks.iter().map(|b| (*b).clone()).collect();
        let body = writer.write_blocks(&owned);
        if !body.is_empty() {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(&body);
        }
        if !text.is_empty() {
            slide_texts.push(text);
        }
    }
    let slide_count = slide_texts.len();
    if !slide_texts.is_empty() {
        parts.push(slide_texts.join(&format!("\n\n{SLIDE_BREAK}\n\n")));
    }

    diagnostics.append(&mut writer.diagnostics);
    let mut markdown = parts.join("\n\n");
    markdown.push('\n');
    Intermediate {
        markdown,
        slide_count,
        diagnostics,
    }
}

/// Split top-level blocks into slides and lift each slide's options.
fn split_slides<'a>(
    blocks: &'a [Block],
    options: &DeckOptions,
    source_text: &dyn Fn(usize) -> Option<String>,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Vec<Slide<'a>> {
    let mut groups: Vec<Vec<&'a Block>> = vec![Vec::new()];
    for block in blocks {
        match block {
            Block::HorizontalRule(_) => groups.push(Vec::new()),
            Block::Header(h) if options.slide_level > 0 && h.level <= options.slide_level => {
                // A rule directly before a slide heading is one break, and a
                // slide that so far holds only its options block is the
                // heading's own slide (options written first, Quarto 1's
                // order).
                let current = groups.last().expect("at least one group");
                let only_options =
                    current.len() == 1 && slide_options_text(current[0], source_text).is_some();
                if !current.is_empty() && !only_options {
                    groups.push(Vec::new());
                }
                groups.last_mut().expect("at least one group").push(block);
            }
            _ => groups.last_mut().expect("at least one group").push(block),
        }
    }

    let mut slides = Vec::new();
    for group in groups {
        if group.is_empty() {
            continue;
        }
        // Options are the first block, or the block right after the heading
        // that opens the slide.
        let starts_with_heading = matches!(
            group[0],
            Block::Header(h) if options.slide_level > 0 && h.level <= options.slide_level
        );
        let mut slide_options = None;
        let mut rest: Vec<&Block> = Vec::with_capacity(group.len());
        for (i, block) in group.iter().enumerate() {
            let in_position = i == 0 || (i == 1 && starts_with_heading);
            if in_position
                && slide_options.is_none()
                && let Some(yaml) = slide_options_text(block, source_text)
            {
                if !yaml.trim().is_empty() {
                    slide_options = Some(yaml);
                }
                continue;
            }
            if !in_position && is_quarto1_options_fence(block) {
                diagnostics.push(
                    DiagnosticMessageBuilder::warning(
                        "Slide options block is not first in its slide",
                    )
                    .with_code("Q-30-3")
                    .with_location(block.source_info().clone())
                    .problem("This slide options block was left out of the deck.")
                    .add_hint(
                        "Slide options go right after the slide's heading, or first in a \
                             slide that has no heading.",
                    )
                    .build(),
                );
                continue;
            }
            rest.push(block);
        }
        slides.push(Slide {
            options: slide_options,
            blocks: rest,
        });
    }
    slides
}

/// Quarto 1's spellings of a slide options block: an `emiljs` fence, or a
/// fence with both `yaml` and `slide`.
fn is_quarto1_options_fence(block: &Block) -> bool {
    match block {
        Block::CodeBlock(cb) => {
            let classes = &cb.attr.1;
            classes.iter().any(|c| c == "emiljs")
                || (classes.iter().any(|c| c == "yaml") && classes.iter().any(|c| c == "slide"))
        }
        _ => false,
    }
}

/// The YAML text of `block` when it is a slide options block.
fn slide_options_text(
    block: &Block,
    source_text: &dyn Fn(usize) -> Option<String>,
) -> Option<String> {
    match block {
        Block::BlockMetadata(mb) => {
            let from_source = block_source(&mb.source_info, source_text)
                .map(|text| strip_scope(&yaml_body(&text)));
            Some(from_source.unwrap_or_else(|| serialize_options(&mb.meta)))
        }
        Block::CodeBlock(cb) if is_quarto1_options_fence(block) => {
            Some(cb.text.trim_end().to_string())
        }
        _ => None,
    }
}

/// The source text a node covers, when it is one contiguous range of one file.
fn block_source(
    info: &SourceInfo,
    source_text: &dyn Fn(usize) -> Option<String>,
) -> Option<String> {
    let (file_id, start, end) = info.resolve_byte_range()?;
    let text = source_text(file_id)?;
    text.get(start..end).map(str::to_string)
}

/// The YAML between the fences of a metadata block's source text. The range
/// a reader records may or may not include the `---` lines.
fn yaml_body(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let is_fence = |l: &str| {
        let t = l.trim_end();
        (t.len() >= 3 && t.chars().all(|c| c == '-')) || t == "..."
    };
    if lines.first().is_some_and(|l| is_fence(l)) {
        lines.remove(0);
    }
    if lines.last().is_some_and(|l| is_fence(l)) {
        lines.pop();
    }
    lines.join("\n")
}

/// Drop the top-level `_scope` line. It is Q2's marker for "keep this block
/// where it is" (quarto-dev/q2#1830), and emil.js rejects unknown slide keys.
fn strip_scope(yaml: &str) -> String {
    yaml.lines()
        .filter(|line| {
            let Some(rest) = line.strip_prefix("_scope") else {
                return true;
            };
            !rest.trim_start().starts_with(':')
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Options re-serialized from the parsed value, for a block whose source
/// text is not available (built by a filter, say).
fn serialize_options(meta: &ConfigValue) -> String {
    let mut mapping = serde_yaml::Mapping::new();
    if let ConfigValueKind::Map(entries) = &meta.value {
        for entry in entries {
            if entry.key == "_scope" {
                continue;
            }
            insert_json(&mut mapping, &entry.key, entry.value.to_plain_json());
        }
    }
    to_yaml(&mapping)
}

fn insert_json(mapping: &mut serde_yaml::Mapping, key: &str, value: serde_json::Value) {
    if let Ok(yaml) = serde_yaml::to_value(value) {
        mapping.insert(serde_yaml::Value::String(key.to_string()), yaml);
    }
}

fn to_yaml(mapping: &serde_yaml::Mapping) -> String {
    serde_yaml::to_string(mapping)
        .unwrap_or_default()
        .trim_end()
        .to_string()
}

/// The deck's document block, without fences, or `None` when the document
/// sets none of emil.js's keys.
fn document_block(meta: &ConfigValue, diagnostics: &mut Vec<DiagnosticMessage>) -> Option<String> {
    let mut mapping = serde_yaml::Mapping::new();
    for key in DOCUMENT_KEYS {
        if let Some(value) = meta.get(key) {
            let json = value.to_plain_json();
            if !json.is_null() {
                insert_json(&mut mapping, key, json);
            }
        }
    }

    // footer, logo and slide-number are per-slide keys in emil.js; at
    // document level they are defaults for every slide.
    let defaults_key = serde_yaml::Value::String("defaults".to_string());
    let mut defaults = match mapping.get(&defaults_key) {
        Some(serde_yaml::Value::Mapping(m)) => m.clone(),
        _ => serde_yaml::Mapping::new(),
    };
    for key in DEFAULTS_ALIASES {
        let yaml_key = serde_yaml::Value::String((*key).to_string());
        if defaults.contains_key(&yaml_key) {
            continue;
        }
        if let Some(value) = meta.get(key) {
            let json = value.to_plain_json();
            if !json.is_null() {
                insert_json(&mut defaults, key, json);
            }
        }
    }
    if !defaults.is_empty() {
        mapping.insert(defaults_key, serde_yaml::Value::Mapping(defaults));
    }

    for key in SLIDE_ONLY_KEYS {
        if let Some(value) = meta.get(key) {
            diagnostics.push(
                DiagnosticMessageBuilder::warning("Slide option set at document level")
                    .with_code("Q-30-6")
                    .with_location(value.source_info.clone())
                    .problem(format!(
                        "`{key}` is a slide option, but it reached the document metadata, so it \
                         was left out of the deck."
                    ))
                    .add_hint(
                        "A slide options block needs the line `_scope: lexical`. Without it the \
                         block is merged into the document metadata.",
                    )
                    .build(),
            );
        }
    }

    if mapping.is_empty() {
        None
    } else {
        Some(to_yaml(&mapping))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck_with(qmd: &str, meta_yaml: Option<&str>) -> Intermediate {
        let (mut pandoc, _ctx, _diags) = pampa::readers::qmd::read(
            qmd.as_bytes(),
            false,
            "t.qmd",
            &mut std::io::sink(),
            true,
            None,
        )
        .expect("parse");
        if let Some(yaml) = meta_yaml {
            let full = format!("---\n{yaml}\n---\n");
            let (m, _, _) = pampa::readers::qmd::read(
                full.as_bytes(),
                false,
                "m.qmd",
                &mut std::io::sink(),
                true,
                None,
            )
            .expect("parse meta");
            pandoc.meta = m.meta;
        }
        let options = DeckOptions::from_meta(&pandoc.meta);
        let source = qmd.to_string();
        write_deck(&pandoc, &options, &move |_| Some(source.clone()))
    }

    fn deck(qmd: &str) -> String {
        deck_with(qmd, None).markdown
    }

    #[test]
    fn headings_start_slides() {
        assert_eq!(
            deck("## One\n\nA\n\n## Two\n\nB\n"),
            "## One\n\nA\n\n***\n\n## Two\n\nB\n"
        );
    }

    #[test]
    fn deeper_headings_stay_in_the_slide() {
        assert_eq!(deck("## One\n\n### Sub\n\nA\n"), "## One\n\n### Sub\n\nA\n");
    }

    #[test]
    fn level_one_heading_is_its_own_slide() {
        assert_eq!(
            deck("# Part\n\n## One\n\nA\n"),
            "# Part\n\n***\n\n## One\n\nA\n"
        );
    }

    #[test]
    fn rule_starts_a_headingless_slide_and_adds_no_break_before_a_heading() {
        assert_eq!(
            deck("## One\n\nA\n\n***\n\nB\n\n***\n\n## Three\n"),
            "## One\n\nA\n\n***\n\nB\n\n***\n\n## Three\n"
        );
    }

    #[test]
    fn leading_trailing_and_doubled_rules_make_no_empty_slides() {
        let out = deck_with("***\n\nA\n\n***\n\n***\n\nB\n\n***\n", None);
        assert_eq!(out.markdown, "A\n\n***\n\nB\n");
        assert_eq!(out.slide_count, 2);
    }

    #[test]
    fn slide_level_zero_splits_only_on_rules() {
        let out = deck_with(
            "## One\n\n## Still one\n\n***\n\n## Two\n",
            Some("slide-level: 0"),
        );
        assert_eq!(out.markdown, "## One\n\n## Still one\n\n***\n\n## Two\n");
    }

    #[test]
    fn options_after_the_heading_move_above_it_without_scope() {
        let qmd = "## One\n\n---\n_scope: lexical\nvariant: title\nstyle:\n  bg: \"#222\"\n---\n\nBody\n\n## Two\n";
        assert_eq!(
            deck(qmd),
            "---\nlang: en\n---\n\n---\nvariant: title\nstyle:\n  bg: \"#222\"\n---\n\n## One\n\nBody\n\n***\n\n## Two\n"
        );
    }

    #[test]
    fn options_first_in_a_headingless_slide() {
        let qmd = "## One\n\n***\n\n---\n_scope: lexical\nclass: center\n---\n\nBody\n";
        assert_eq!(
            deck(qmd),
            "## One\n\n***\n\n---\nclass: center\n---\n\nBody\n"
        );
    }

    #[test]
    fn options_before_the_heading_belong_to_that_heading() {
        // Quarto 1's order: the options block is the slide's first block.
        let qmd = "## One\n\n***\n\n---\n_scope: lexical\nclass: center\n---\n\n## Two\n";
        assert_eq!(
            deck(qmd),
            "## One\n\n***\n\n---\nclass: center\n---\n\n## Two\n"
        );
    }

    #[test]
    fn quarto1_fences_are_read_as_options() {
        let qmd = "```emiljs\nvariant: title\n```\n\n# First\n\n***\n\n```{.yaml .slide}\nclass: center\n```\n\nSecond\n";
        assert_eq!(
            deck(qmd),
            "---\nlang: en\n---\n\n---\nvariant: title\n---\n\n# First\n\n***\n\n---\nclass: center\n---\n\nSecond\n"
        );
    }

    #[test]
    fn options_block_out_of_position_is_dropped_with_a_warning() {
        let out = deck_with(
            "## One\n\nBody\n\n---\n_scope: lexical\nclass: center\n---\n",
            None,
        );
        assert_eq!(out.markdown, "## One\n\nBody\n");
        assert_eq!(out.diagnostics.len(), 1);
        assert_eq!(out.diagnostics[0].code.as_deref(), Some("Q-30-3"));
    }

    #[test]
    fn document_block_has_only_emiljs_keys() {
        let out = deck_with(
            "## One\n",
            Some(
                "title: My deck\nauthor: Someone\ntheme: dark\nfooter: Foot\nslide-number: true\ntoc: true",
            ),
        );
        assert_eq!(
            out.markdown,
            "---\ntitle: My deck\ntheme: dark\ndefaults:\n  footer: Foot\n  slide-number: true\n---\n\n## One\n"
        );
    }

    #[test]
    fn slide_key_at_document_level_is_reported() {
        let out = deck_with("## One\n", Some("title: T\nvariant: title"));
        assert_eq!(out.markdown, "---\ntitle: T\n---\n\n## One\n");
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("Q-30-6"))
        );
    }
}
