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

use super::dialect::{DialectWriter, MainSource};
use super::sidecar::{Piece, Segment, Span};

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
const DEFAULTS_ALIASES: &[&str] = &["footer", "logo", "logo-alt", "slide-number"];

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
    "class",
];

#[derive(Debug, Clone)]
pub struct DeckOptions {
    /// Headings at this level or above start a slide; 0 means none do.
    pub slide_level: usize,
    /// The deck's themes, resolved by [`resolve_themes`], to write in
    /// place of the metadata's `theme`. `None` writes the metadata's value.
    pub themes: Option<Vec<Theme>>,
    /// What the document's brand contributes ([`super::brand`]). The
    /// document's own `style:`, `fonts:` and logo win over it.
    pub brand: Option<super::brand::BrandOverlay>,
}

impl Default for DeckOptions {
    fn default() -> Self {
        Self {
            slide_level: 2,
            themes: None,
            brand: None,
        }
    }
}

/// One entry of the deck's `theme:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// As written in the intermediate: a bundled theme's name, or a local
    /// file's path relative to the document. `None` for a Sass file, which
    /// emil.js cannot read: Quarto compiles it and gives the build the CSS.
    pub written: Option<String>,
    /// As given to the build: the name, or the file's absolute path. The
    /// build does not run in the document's directory.
    pub build: String,
}

impl Theme {
    /// Whether this is a Sass file for Quarto to compile.
    pub fn is_scss(&self) -> bool {
        self.written.is_none()
    }
}

/// Whether a `theme:` entry names a file, by emil.js's rule: it starts with
/// `.` or `/`, or ends in `.css`. Anything else is a bundled theme's name or
/// a package. Quarto adds `.scss`.
fn is_local_theme(entry: &str) -> bool {
    entry.starts_with('.')
        || entry.starts_with('/')
        || entry.ends_with(".css")
        || entry.ends_with(".scss")
}

/// Resolve the metadata's `theme:` entries. A local file is looked for
/// relative to the document, then relative to the project: Quarto's metadata
/// merge rewrites document-relative paths in some keys to project-relative
/// ones, and a `theme:` in `_quarto.yml` is project-relative to begin with.
///
/// Returns `None` when the document sets no theme.
pub fn resolve_themes(
    meta: &ConfigValue,
    document_dir: &std::path::Path,
    project_dir: &std::path::Path,
    exists: &dyn Fn(&std::path::Path) -> bool,
) -> Option<Vec<Theme>> {
    let value = meta.get("theme")?.to_plain_json();
    let entries: Vec<String> = match value {
        serde_json::Value::String(s) => vec![s],
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => return None,
    };
    let themes = entries
        .into_iter()
        .map(|entry| {
            if !is_local_theme(&entry) {
                return Theme {
                    written: Some(entry.clone()),
                    build: entry,
                };
            }
            let candidates = [document_dir.join(&entry), project_dir.join(&entry)];
            let found = candidates
                .iter()
                .find(|p| exists(p))
                .unwrap_or(&candidates[0]);
            let relative =
                pathdiff::diff_paths(found, document_dir).unwrap_or_else(|| found.clone());
            let mut written = quarto_util::to_forward_slashes(&relative);
            if !is_local_theme(&written) {
                written = format!("./{written}");
            }
            Theme {
                written: (!entry.ends_with(".scss")).then_some(written),
                build: found.to_string_lossy().into_owned(),
            }
        })
        .collect();
    Some(themes)
}

impl DeckOptions {
    /// Read `slide-level` from the merged metadata. The default is 2, as for
    /// `format: revealjs`.
    pub fn from_meta(meta: &ConfigValue) -> Self {
        let slide_level = meta
            .get("slide-level")
            .and_then(|v| v.as_int_lenient())
            .map_or(2, |n| n.clamp(0, 6) as usize);
        Self {
            slide_level,
            themes: None,
            brand: None,
        }
    }
}

/// The intermediate file and what was noticed while writing it.
#[derive(Debug)]
pub struct Intermediate {
    pub markdown: String,
    pub slide_count: usize,
    pub diagnostics: Vec<DiagnosticMessage>,
    /// Where each range of `markdown` came from; they tile it
    /// ([`super::sidecar`]).
    pub segments: Vec<Segment>,
}

/// One slide before writing: its options (YAML text, no fences) and blocks.
struct Slide<'a> {
    options: Option<String>,
    /// Where the options block is in the main file.
    options_src: Option<Span>,
    /// What starts the slide in the main file: the rule, or the empty range
    /// in front of its heading.
    break_src: Option<Span>,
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
    write_deck_mapped(ast, options, source_text, None)
}

/// [`write_deck`] with verbatim copying: blocks of the file `main_file`
/// whose source text is already right for emil.js are copied from it, and
/// the segments say so (see [`super::dialect`]'s module docs).
pub fn write_deck_mapped(
    ast: &Pandoc,
    options: &DeckOptions,
    source_text: &dyn Fn(usize) -> Option<String>,
    main_file: Option<usize>,
) -> Intermediate {
    let mut writer = DialectWriter::new();
    let mut diagnostics = Vec::new();

    let main_text = main_file.and_then(source_text);
    let main = match (main_file, main_text.as_deref()) {
        (Some(file_id), Some(text)) => Some(MainSource { file_id, text }),
        _ => None,
    };
    let main = main.as_ref();

    let slides = split_slides(&ast.blocks, options, source_text, main, &mut diagnostics);

    let mut out = Piece::default();
    let document = document_block(
        &ast.meta,
        options.themes.as_deref(),
        options.brand.as_ref(),
        &mut diagnostics,
    );
    let first_has_options = slides.first().is_some_and(|s| s.options.is_some());
    let document = match document {
        Some(yaml) => Some(format!("---\n{yaml}\n---")),
        // A fence at the very top is always the document's. Slide 1's own
        // block needs a document block above it, and emil.js's `serialize`
        // drops an empty one, so write the one key every deck may have.
        None if first_has_options => Some("---\nlang: en\n---".to_string()),
        None => None,
    };
    if let Some(text) = document {
        let src = main.map(|m| front_matter_range(m.text));
        out.push(Piece::derived(&text, "document-config", src));
    }

    let mut slide_count = 0;
    for slide in &slides {
        let number = slide_count + 1;
        let mut piece = Piece::default();
        if let Some(yaml) = &slide.options {
            piece.push(Piece::derived(
                &format!("---\n{yaml}\n---"),
                "slide-config",
                slide.options_src,
            ));
            piece.locate(number, None);
        }
        for (index, block) in slide.blocks.iter().enumerate() {
            let mut block_piece = writer.write_block_mapped(block, main);
            if block_piece.is_empty() {
                continue;
            }
            block_piece.locate(number, Some(index));
            if !piece.is_empty() {
                piece.push_glue("\n\n");
            }
            piece.push(block_piece);
        }
        if piece.is_empty() {
            continue;
        }
        if slide_count > 0 {
            out.push_glue("\n\n");
            let mut slide_break = Piece::derived(SLIDE_BREAK, "slide-break", slide.break_src);
            slide_break.locate(number, None);
            out.push(slide_break);
        }
        if !out.is_empty() {
            out.push_glue("\n\n");
        }
        out.push(piece);
        slide_count += 1;
    }
    out.push_glue("\n");

    diagnostics.append(&mut writer.diagnostics);
    Intermediate {
        markdown: out.text,
        slide_count,
        diagnostics,
        segments: out.segments,
    }
}

/// The range of `text` its front matter takes: from the start through the
/// closing fence line. Empty when the file has none.
fn front_matter_range(text: &str) -> Span {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return Span(0, 0);
    };
    if first.trim_end() != "---" {
        return Span(0, 0);
    }
    let mut at = first.len();
    for line in lines {
        let fence = line.trim_end();
        if fence == "---" || fence == "..." {
            return Span(0, at + fence.len());
        }
        at += line.len();
    }
    Span(0, 0)
}

/// Split top-level blocks into slides and lift each slide's options.
fn split_slides<'a>(
    blocks: &'a [Block],
    options: &DeckOptions,
    source_text: &dyn Fn(usize) -> Option<String>,
    main: Option<&MainSource>,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Vec<Slide<'a>> {
    let mut groups: Vec<Vec<&'a Block>> = vec![Vec::new()];
    // What starts each group in the main file.
    let mut breaks: Vec<Option<Span>> = vec![None];
    for block in blocks {
        match block {
            Block::HorizontalRule(hr) => {
                groups.push(Vec::new());
                breaks.push(main.and_then(|m| m.range(&hr.source_info)));
            }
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
                    breaks.push(
                        main.and_then(|m| m.range(&h.source_info))
                            .map(|span| Span(span.0, span.0)),
                    );
                }
                groups.last_mut().expect("at least one group").push(block);
            }
            _ => groups.last_mut().expect("at least one group").push(block),
        }
    }

    let mut slides = Vec::new();
    for (group, break_src) in groups.into_iter().zip(breaks) {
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
        let mut options_src = None;
        let mut rest: Vec<&Block> = Vec::with_capacity(group.len());
        for (i, block) in group.iter().enumerate() {
            let in_position = i == 0 || (i == 1 && starts_with_heading);
            if in_position
                && slide_options.is_none()
                && let Some(yaml) = slide_options_text(block, source_text)
            {
                if !yaml.trim().is_empty() {
                    slide_options = Some(yaml);
                    options_src = main.and_then(|m| {
                        m.range(block.source_info())
                            .map(|span| with_fences(m.text, span))
                    });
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
            options_src,
            break_src,
            blocks: rest,
        });
    }
    slides
}

/// `span` widened to take in the `---` lines around it, when it is the
/// inside of a metadata block. The reader records a metadata block's range
/// without its fences, and the block as a whole is what a slide's options
/// came from.
fn with_fences(text: &str, span: Span) -> Span {
    let is_fence = |line: &str| {
        let line = line.trim_end();
        line == "---" || line == "..."
    };
    if text[span.0..span.1].lines().next().is_some_and(is_fence) {
        return span;
    }
    let before = text[..span.0].trim_end_matches([' ', '\t']);
    let Some(before) = before.strip_suffix('\n') else {
        return span;
    };
    let open_start = before.rfind('\n').map_or(0, |i| i + 1);
    if !is_fence(&before[open_start..]) {
        return span;
    }
    let after = &text[span.1..];
    let Some(rest) = after
        .strip_prefix('\n')
        .or_else(|| after.strip_prefix("\r\n"))
    else {
        return span;
    };
    let close = rest.lines().next().unwrap_or("");
    if !is_fence(close) {
        return span;
    }
    let close_end = span.1 + (after.len() - rest.len()) + close.trim_end().len();
    Span(open_start, close_end)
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
fn document_block(
    meta: &ConfigValue,
    themes: Option<&[Theme]>,
    brand: Option<&super::brand::BrandOverlay>,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Option<String> {
    let mut mapping = serde_yaml::Mapping::new();
    for key in DOCUMENT_KEYS {
        if *key == "theme"
            && let Some(themes) = themes
        {
            let written: Vec<serde_json::Value> = themes
                .iter()
                .filter_map(|t| t.written.clone().map(serde_json::Value::String))
                .collect();
            match written.as_slice() {
                [] => {}
                [one] => insert_json(&mut mapping, key, one.clone()),
                _ => insert_json(&mut mapping, key, serde_json::Value::Array(written)),
            }
            continue;
        }
        if let Some(value) = meta.get(key) {
            let json = value.to_plain_json();
            if !json.is_null() {
                insert_json(&mut mapping, key, json);
            }
        }
    }

    let key = |name: &str| serde_yaml::Value::String(name.to_string());

    // The brand's tokens go under the document's own `style:`, and its
    // fonts ahead of the document's: what the document says wins.
    if let Some(brand) = brand {
        let mut style = match mapping.get(key("style")) {
            Some(serde_yaml::Value::Mapping(m)) => m.clone(),
            _ => serde_yaml::Mapping::new(),
        };
        let mut merged = serde_yaml::Mapping::new();
        for (name, value) in &brand.style {
            if !style.contains_key(key(name)) {
                insert_json(&mut merged, name, value.clone());
            }
        }
        for (k, v) in std::mem::take(&mut style) {
            merged.insert(k, v);
        }
        if !merged.is_empty() {
            mapping.insert(key("style"), serde_yaml::Value::Mapping(merged));
        }

        if !brand.fonts.is_empty() {
            let mut fonts: Vec<serde_yaml::Value> = brand
                .fonts
                .iter()
                .filter_map(|f| serde_yaml::to_value(f).ok())
                .collect();
            if let Some(serde_yaml::Value::Sequence(own)) = mapping.get(key("fonts")) {
                fonts.extend(own.iter().cloned());
            }
            mapping.insert(key("fonts"), serde_yaml::Value::Sequence(fonts));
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
    // The brand's logo, unless the document has one. `logo: false` at
    // document level is how a document declines it.
    if let Some(brand) = brand
        && let Some(logo) = &brand.logo
        && !defaults.contains_key(key("logo"))
        && meta.get("logo").is_none()
    {
        defaults.insert(key("logo"), serde_yaml::Value::String(logo.clone()));
        if let Some(alt) = &brand.logo_alt
            && !defaults.contains_key(key("logo-alt"))
        {
            defaults.insert(key("logo-alt"), serde_yaml::Value::String(alt.clone()));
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
    fn local_theme_is_written_document_relative_and_built_absolute() {
        use std::path::{Path, PathBuf};
        let (m, _, _) = pampa::readers::qmd::read(
            b"---\ntheme: [dark, talks/custom.css, brand.scss]\n---\n",
            false,
            "m.qmd",
            &mut std::io::sink(),
            true,
            None,
        )
        .unwrap();
        let project = Path::new("/p");
        let document_dir = project.join("talks");
        let file: PathBuf = project.join("talks").join("custom.css");
        let themes = resolve_themes(&m.meta, &document_dir, project, &|p| p == file).unwrap();
        assert_eq!(
            themes,
            vec![
                Theme {
                    written: Some("dark".into()),
                    build: "dark".into()
                },
                Theme {
                    written: Some("custom.css".into()),
                    build: file.to_string_lossy().into_owned()
                },
                // Sass is not written: emil.js cannot read it.
                Theme {
                    written: None,
                    build: document_dir
                        .join("brand.scss")
                        .to_string_lossy()
                        .into_owned()
                },
            ]
        );
        assert!(themes[2].is_scss());
    }

    #[test]
    fn brand_fills_in_under_the_documents_own_settings() {
        use serde_json::json;
        let (mut pandoc, _, _) = pampa::readers::qmd::read(
            b"---\ntitle: T\nstyle:\n  accent: \"#ff0000\"\n---\n\n## One\n",
            false,
            "t.qmd",
            &mut std::io::sink(),
            true,
            None,
        )
        .unwrap();
        let _ = &mut pandoc;
        let options = DeckOptions {
            brand: Some(crate::emiljs::brand::BrandOverlay {
                style: vec![
                    ("bg".into(), json!("#fdfcf7")),
                    ("accent".into(), json!("#1d3557")),
                ],
                fonts: vec![json!({"family": "Open Sans", "provider": "google"})],
                logo: Some("logo.svg".into()),
                logo_alt: Some("Acme".into()),
            }),
            ..DeckOptions::default()
        };
        let out = write_deck(&pandoc, &options, &|_| None);
        assert_eq!(
            out.markdown,
            "---\ntitle: T\nstyle:\n  bg: '#fdfcf7'\n  accent: '#ff0000'\nfonts:\n- family: Open \
             Sans\n  provider: google\ndefaults:\n  logo: logo.svg\n  logo-alt: \
             Acme\n---\n\n## One\n"
        );
    }

    /// The documents the sidecar's invariants are checked on.
    const CORPUS: &[(&str, &str)] = &[
        (
            "prose",
            include_str!("../../tests/integration/fixtures/emiljs/prose.qmd"),
        ),
        (
            "layout",
            include_str!("../../tests/integration/fixtures/emiljs/layout.qmd"),
        ),
        (
            "smoke/basic",
            include_str!("../../../quarto/tests/smoke-all/emiljs/basic.qmd"),
        ),
        (
            "smoke/columns-callouts",
            include_str!("../../../quarto/tests/smoke-all/emiljs/columns-callouts.qmd"),
        ),
        (
            "smoke/slide-options",
            include_str!("../../../quarto/tests/smoke-all/emiljs/slide-options.qmd"),
        ),
        (
            "smoke/crossrefs",
            include_str!("../../../quarto/tests/smoke-all/emiljs/crossrefs.qmd"),
        ),
    ];

    fn mapped_deck(qmd: &str) -> (Intermediate, crate::emiljs::sidecar::Sidecar) {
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
        let sidecar = crate::emiljs::sidecar::Sidecar::new(
            "deck.qmd",
            qmd,
            "deck-emiljs.md",
            &out.markdown,
            out.segments.clone(),
        );
        (out, sidecar)
    }

    /// Over the corpus: the segments tile the deck, every verbatim segment
    /// holds its source's bytes, the hashes match, and the sidecar survives
    /// JSON. The share of each deck that is a copy of its source is printed
    /// (`cargo nextest run --no-capture` shows it).
    #[test]
    fn sidecar_invariants_hold_over_the_corpus() {
        use crate::emiljs::sidecar::{SegmentKind, Sidecar};
        for (name, qmd) in CORPUS {
            let (out, sidecar) = mapped_deck(qmd);
            sidecar
                .check(qmd, &out.markdown)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let back = Sidecar::from_json(&sidecar.to_json()).expect("json");
            assert_eq!(back, sidecar, "{name}");

            // Every part of a slide says which slide it is, and slides
            // count up from 1 without gaps.
            let mut last = 0;
            for segment in &sidecar.segments {
                if let Some(slide) = segment.slide {
                    assert!(slide == last || slide == last + 1, "{name}: slide {slide}");
                    last = slide;
                }
            }
            assert_eq!(last, out.slide_count, "{name}");
            // One break between each two slides.
            let breaks = sidecar
                .segments
                .iter()
                .filter(|s| {
                    s.kind == SegmentKind::Derived && s.lens.as_deref() == Some("slide-break")
                })
                .count();
            assert_eq!(breaks, out.slide_count.saturating_sub(1), "{name}");
            eprintln!(
                "emiljs verbatim share: {name}: {:.0}% of {} bytes",
                sidecar.verbatim_share() * 100.0,
                out.markdown.len()
            );
        }
    }

    #[test]
    fn a_prose_deck_is_mostly_a_copy_of_its_source() {
        let (_, qmd) = CORPUS[0];
        let (out, sidecar) = mapped_deck(qmd);
        // Every block of every slide is a copy; what is left is the
        // document block, the slide breaks and the blank lines.
        use crate::emiljs::sidecar::SegmentKind;
        for segment in sidecar.segments.iter().filter(|s| s.block.is_some()) {
            assert!(
                matches!(segment.kind, SegmentKind::Verbatim | SegmentKind::Glue),
                "{segment:?}: {:?}",
                &out.markdown[segment.out.0..segment.out.1]
            );
        }
        assert!(
            sidecar.verbatim_share() > 0.8,
            "{}",
            sidecar.verbatim_share()
        );
        // The author's spelling survives.
        assert!(out.markdown.contains("Some _emphasis_, some **strength**"));
        assert!(out.markdown.contains("- one\n- two\n  - nested\n- three"));
    }

    #[test]
    fn slide_structure_points_at_its_source() {
        let (_, qmd) = CORPUS[1];
        let (out, sidecar) = mapped_deck(qmd);
        let find = |lens: &str| -> Vec<(String, String)> {
            sidecar
                .segments
                .iter()
                .filter(|s| s.lens.as_deref() == Some(lens))
                .map(|s| {
                    let src = s.src.expect("source");
                    (
                        out.markdown[s.out.0..s.out.1].to_string(),
                        qmd[src.0..src.1].to_string(),
                    )
                })
                .collect()
        };
        // The document block comes from the front matter.
        let doc = find("document-config");
        assert_eq!(doc.len(), 1);
        assert!(doc[0].1.starts_with("---\ntitle: \"Layout\""));
        assert!(doc[0].1.ends_with("\n---"));
        // A slide's options come from its metadata block.
        let config = find("slide-config");
        assert_eq!(config[0].0, "---\nvariant: section\n---");
        assert_eq!(config[0].1, "---\n_scope: lexical\nvariant: section\n---");
        // A break made by a heading has an empty source right before it; one
        // made by a rule has the rule.
        let breaks = find("slide-break");
        assert_eq!(
            breaks.iter().map(|b| b.1.as_str()).collect::<Vec<_>>(),
            ["", "---", ""]
        );
        let placed = sidecar
            .segments
            .iter()
            .find(|s| s.lens.as_deref() == Some("slide-break"))
            .and_then(|s| s.src)
            .unwrap();
        assert!(qmd[placed.0..].starts_with("## Placed"));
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
