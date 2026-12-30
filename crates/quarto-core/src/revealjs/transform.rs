/*
 * revealjs/transform.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * RevealSlidesTransform: build the reveal slide tree + title slide.
 */

//! The `RevealSlidesTransform` AST transform.
//!
//! For `format: revealjs` this transform *replaces* the generic
//! `TitleBlockTransform` + `SectionizeTransform` pair (Pandoc keeps reveal
//! slide-construction separate from its `--section-divs` machinery; so do we).
//! It:
//!
//! 1. reads `slide-level` from the merged metadata (default 2),
//! 2. builds the two-level reveal slide tree via [`build_reveal_slides`],
//! 3. prepends a `<section id="title-slide">` synthesized from the document
//!    metadata (title / subtitle / author / date), with the entries of
//!    `title-slide-attributes` as its attributes.

use hashlink::LinkedHashMap;
use quarto_pandoc_types::attr::AttrSourceInfo;
use quarto_pandoc_types::block::{Block, Div, Header, Paragraph};
use quarto_pandoc_types::inline::{Inline, Str};
use quarto_pandoc_types::pandoc::Pandoc;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind};
use quarto_source_map::{By, SourceInfo};
use yaml_rust2::Yaml;

use crate::Result;
use crate::render::RenderContext;
use crate::transform::{AstTransform, TransformPhase};

use super::footer_logo::resolve_config_asset;
use super::slides::{DEFAULT_SLIDE_LEVEL, build_reveal_slides};

/// Transform that constructs the reveal.js slide tree for `format: revealjs`.
pub struct RevealSlidesTransform;

impl RevealSlidesTransform {
    pub fn new() -> Self {
        Self
    }
}

impl Default for RevealSlidesTransform {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait(?Send)]
impl AstTransform for RevealSlidesTransform {
    fn name(&self) -> &str {
        "reveal-slides"
    }

    fn phase(&self) -> TransformPhase {
        TransformPhase::Normalization
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        let slide_level = slide_level_from_meta(&ast.meta);

        let title_slide = build_title_slide(&ast.meta, ctx);

        let blocks = std::mem::take(&mut ast.blocks);
        let mut slides = build_reveal_slides(blocks, slide_level);

        if let Some(title) = title_slide {
            slides.insert(0, title);
        }
        ast.blocks = slides;
        Ok(())
    }
}

/// Read `slide-level:` from the merged metadata. Values below 1 (and
/// unparseable ones) fall back to [`DEFAULT_SLIDE_LEVEL`]. Lenient:
/// accepts quoted and bare-scalar forms too (bd-yjsz6hdu).
fn slide_level_from_meta(meta: &quarto_pandoc_types::ConfigValue) -> usize {
    meta.get("slide-level")
        .and_then(|v| v.as_int_lenient())
        .filter(|n| *n >= 1)
        .map_or(DEFAULT_SLIDE_LEVEL, |n| n as usize)
}

/// A plain-text inline run.
fn str_inline(text: String) -> Inline {
    Inline::Str(Str {
        text,
        source_info: SourceInfo::generated(By::revealjs()),
    })
}

/// A classed paragraph for the title slide, rendered as
/// `<div class="…"><p>text</p></div>` (Paragraph carries no attr of its own).
fn classed_para(class: &str, text: String) -> Block {
    let para = Block::Paragraph(Paragraph {
        content: vec![str_inline(text)],
        source_info: SourceInfo::generated(By::revealjs()),
    });
    Block::Div(Box::new(Div {
        attr: (String::new(), vec![class.to_string()], LinkedHashMap::new()).into(),
        content: vec![para],
        source_info: SourceInfo::generated(By::revealjs()),
        attr_source: AttrSourceInfo::empty(),
    }))
}

/// Read a metadata field as plain text (joining array items with ", ").
fn meta_text(meta: &quarto_pandoc_types::ConfigValue, key: &str) -> Option<String> {
    let v = meta.get(key)?;
    if let Some(arr) = v.as_array() {
        let parts: Vec<String> = arr.iter().filter_map(|i| i.as_plain_text()).collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(", "))
        }
    } else {
        v.as_plain_text()
    }
}

/// Build the `<section id="title-slide">` from metadata, or `None` if there is
/// no title and no author to show.
fn build_title_slide(meta: &ConfigValue, ctx: &RenderContext) -> Option<Block> {
    let title = meta_text(meta, "title");
    let subtitle = meta_text(meta, "subtitle");
    let author = meta_text(meta, "author");
    let date = meta_text(meta, "date");

    if title.is_none() && author.is_none() {
        return None;
    }

    let mut content: Vec<Block> = Vec::new();
    if let Some(title) = title {
        content.push(Block::Header(Box::new(Header {
            level: 1,
            attr: (
                String::new(),
                vec!["title".to_string()],
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![str_inline(title)],
            source_info: SourceInfo::generated(By::revealjs()),
            attr_source: AttrSourceInfo::empty(),
        })));
    }
    if let Some(subtitle) = subtitle {
        content.push(classed_para("subtitle", subtitle));
    }
    if let Some(author) = author {
        content.push(classed_para("author", author));
    }
    if let Some(date) = date {
        content.push(classed_para("date", date));
    }

    // `center` keeps the title slide vertically centered even though
    // the deck defaults to `center: false` (top-aligned body slides).
    // reveal honors the per-slide `.center` class when the global
    // `center` config is off — this mirrors Quarto 1's approach
    // (format-reveal.ts: add `.center` to the title slide).
    let mut classes = vec![
        "section".to_string(),
        "title-slide".to_string(),
        "center".to_string(),
    ];
    let attrs = title_slide_attributes(meta, ctx, &mut classes);

    Some(Block::Div(Box::new(Div {
        attr: ("title-slide".to_string(), classes, attrs).into(),
        content,
        source_info: SourceInfo::generated(By::revealjs()),
        attr_source: AttrSourceInfo::empty(),
    })))
}

/// The `title-slide-attributes` entries that name files. As for `logo:`, a
/// relative path is relative to the file that sets it.
const TITLE_SLIDE_PATH_ATTRIBUTES: &[&str] = &[
    "data-background-image",
    "data-background-video",
    "data-background-iframe",
];

/// Read `title-slide-attributes` (GH #1833). `class` adds to `classes`, `id`
/// is ignored (the slide stays `#title-slide`), and every other scalar entry
/// becomes an attribute under the name it was given; the HTML writer adds no
/// `data-` prefix on this slide.
fn title_slide_attributes(
    meta: &ConfigValue,
    ctx: &RenderContext,
    classes: &mut Vec<String>,
) -> LinkedHashMap<String, String> {
    let mut attrs = LinkedHashMap::new();
    let entries = meta
        .get("title-slide-attributes")
        .and_then(|v| v.as_map_entries())
        .unwrap_or_default();
    for entry in entries {
        let Some(text) = attribute_text(&entry.value) else {
            continue;
        };
        match entry.key.as_str() {
            "id" => {}
            "class" => {
                for class in text.split_whitespace() {
                    if !classes.iter().any(|c| c == class) {
                        classes.push(class.to_string());
                    }
                }
            }
            key if TITLE_SLIDE_PATH_ATTRIBUTES.contains(&key) => {
                attrs.insert(
                    key.to_string(),
                    background_url(key, text, &entry.value, ctx),
                );
            }
            key => {
                attrs.insert(key.to_string(), text);
            }
        }
    }
    attrs
}

/// A metadata value as attribute text. Unlike `as_plain_text`, this keeps
/// numbers and booleans, as they are spelled in YAML; `null` is empty.
fn attribute_text(value: &ConfigValue) -> Option<String> {
    match &value.value {
        ConfigValueKind::Scalar { yaml, .. } => match yaml {
            Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
            Yaml::Integer(i) => Some(i.to_string()),
            Yaml::Boolean(b) => Some(b.to_string()),
            Yaml::Null => Some(String::new()),
            _ => None,
        },
        _ => value.as_plain_text(),
    }
}

/// The page-relative form of a background file path. A value set by a Lua
/// filter is written as it is. The files are copied to the output by
/// `ResourceCollectorTransform`, like those of any other slide.
fn background_url(key: &str, text: String, value: &ConfigValue, ctx: &RenderContext) -> String {
    if matches!(&value.source_info, SourceInfo::Generated(g) if g.by.is_kind("filter")) {
        return text;
    }
    let resolve = |value: &ConfigValue| resolve_config_asset(value, ctx).map(|asset| asset.src);
    // reveal.js takes several comma-separated video sources.
    if key == "data-background-video" && text.contains(',') {
        let sources: Vec<String> = text
            .split(',')
            .map(str::trim)
            .map(|source| {
                resolve(&ConfigValue::new_string(source, value.source_info.clone()))
                    .unwrap_or_default()
            })
            .collect();
        return sources.join(", ");
    }
    resolve(value).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::ConfigMapEntry;

    fn meta_with_slide_level(value: ConfigValue) -> ConfigValue {
        ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "slide-level".to_string(),
                key_source: SourceInfo::generated(By::revealjs()),
                value,
            }],
            SourceInfo::generated(By::revealjs()),
        )
    }

    #[test]
    fn slide_level_defaults_and_reads_unquoted_integer() {
        let empty = ConfigValue::new_map(vec![], SourceInfo::generated(By::revealjs()));
        assert_eq!(slide_level_from_meta(&empty), DEFAULT_SLIDE_LEVEL);

        let int = ConfigValue::new_scalar(
            yaml_rust2::Yaml::Integer(3),
            SourceInfo::generated(By::revealjs()),
        );
        assert_eq!(slide_level_from_meta(&meta_with_slide_level(int)), 3);
    }

    // bd-yjsz6hdu Phase 3: a quoted `slide-level: "3"` (or the
    // PandocInlines a bare front-matter scalar becomes) was missed by
    // the strict `as_int()` and silently fell back to the default.
    #[test]
    fn slide_level_accepts_quoted_integer() {
        let quoted = ConfigValue::new_string("3", SourceInfo::generated(By::revealjs()));
        assert_eq!(slide_level_from_meta(&meta_with_slide_level(quoted)), 3);
    }

    #[test]
    fn slide_level_below_one_falls_back_to_default() {
        let zero = ConfigValue::new_scalar(
            yaml_rust2::Yaml::Integer(0),
            SourceInfo::generated(By::revealjs()),
        );
        assert_eq!(
            slide_level_from_meta(&meta_with_slide_level(zero)),
            DEFAULT_SLIDE_LEVEL
        );
    }
}
