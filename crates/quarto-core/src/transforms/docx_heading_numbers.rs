/*
 * docx_heading_numbers.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * AST transform: section numbers and appendix text in docx headings.
 */

//! Prepend section numbers to docx headings, as Quarto 1's `sections.lua`
//! does.
//!
//! q2 keeps `number-sections` out of Pandoc's defaults, so Pandoc's docx
//! writer numbers nothing. `CrossrefIndexTransform` stamps the visible
//! section number on each numbered heading as a `number` attribute (for
//! docx as well as HTML) and marks headings of an appendix chapter with
//! [`APPENDIX_ATTR`]. This transform, for docx only, turns those stamps
//! into text and removes them:
//!
//! - level 1: `1. Title`
//! - deeper levels: `1.1 Title`
//! - level 1 of an appendix chapter: `Appendix A — Title`
//! - deeper levels of an appendix chapter: `A.1 Title`
//!
//! The appendix wording is shared with the HTML headings and the HTML
//! book chapter title through [`appendix_prefix`]: the title is
//! `crossref.appendix-title` if set, else the localized `apx` term, else
//! `Appendix`; the delimiter is `crossref.appendix-delim` if set, else
//! ` —`. Both options keep their inline markup, as in Quarto 1.

use quarto_pandoc_types::ConfigValue;
use quarto_pandoc_types::block::Block;
use quarto_pandoc_types::config_value::ConfigValueKind;
use quarto_pandoc_types::inline::{Inline, Inlines, Space, Str};
use quarto_pandoc_types::pandoc::Pandoc;
use quarto_source_map::SourceInfo;

use crate::Result;
use crate::format::FormatIdentifier;
use crate::language::LanguageTerms;
use crate::render::RenderContext;
use crate::transform::{AstTransform, TransformPhase};

/// The attribute `CrossrefIndexTransform` stamps (next to `number`) on a
/// numbered heading of an appendix chapter, for docx.
pub(crate) const APPENDIX_ATTR: &str = "quarto-appendix-heading";

/// AST transform: see the module docs.
#[derive(Debug, Default)]
pub struct DocxHeadingNumbersTransform;

impl DocxHeadingNumbersTransform {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait::async_trait(?Send)]
impl AstTransform for DocxHeadingNumbersTransform {
    fn name(&self) -> &str {
        "docx-heading-numbers"
    }

    fn phase(&self) -> TransformPhase {
        TransformPhase::Finalization
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        if ctx.format.identifier != FormatIdentifier::Docx {
            return Ok(());
        }
        number_headings(ast);
        Ok(())
    }
}

fn number_headings(ast: &mut Pandoc) {
    let terms = LanguageTerms::from_meta(&ast.meta);
    let meta = ast.meta.clone();
    crate::ast_walk::for_each_block_list_mut(&mut ast.blocks, &mut |list| {
        for block in list.iter_mut() {
            if let Block::Header(h) = block {
                number_header(h, &meta, terms.as_ref());
            }
        }
    });
}

fn number_header(
    h: &mut quarto_pandoc_types::block::Header,
    meta: &ConfigValue,
    terms: Option<&LanguageTerms>,
) {
    let appendix = h.attr.2.remove(APPENDIX_ATTR).is_some();
    let Some(number) = h.attr.2.remove("number") else {
        return;
    };
    let si = h.source_info.clone();
    let mut prefix: Inlines = if appendix && h.level == 1 {
        let number = Inline::Str(Str {
            text: number,
            source_info: si.clone(),
        });
        appendix_prefix(meta, terms, number, &si)
    } else {
        let text = if h.level == 1 {
            format!("{number}.")
        } else {
            number
        };
        vec![
            Inline::Str(Str {
                text,
                source_info: si.clone(),
            }),
            Inline::Space(Space { source_info: si }),
        ]
    };
    prefix.append(&mut h.content);
    h.content = prefix;
}

/// `[title.., Space, number, delim.., Space]`: the text that precedes the
/// title of an appendix chapter heading (see the module docs for where
/// each part comes from).
pub(crate) fn appendix_prefix(
    meta: &ConfigValue,
    terms: Option<&LanguageTerms>,
    number: Inline,
    si: &SourceInfo,
) -> Inlines {
    let space = || {
        Inline::Space(Space {
            source_info: si.clone(),
        })
    };
    let mut out = crossref_option(meta, "appendix-title", si).unwrap_or_else(|| {
        let word = terms
            .and_then(|t| t.crossref_prefix("apx"))
            .unwrap_or("Appendix");
        words(word, si)
    });
    out.push(space());
    out.push(number);
    out.extend(
        crossref_option(meta, "appendix-delim", si).unwrap_or_else(|| {
            vec![Inline::Str(Str {
                text: " —".to_string(),
                source_info: si.clone(),
            })]
        }),
    );
    out.push(space());
    out
}

/// `crossref.<key>` as inlines: the parsed markdown when there is some,
/// else its plain text. `None` when the option is unset or empty.
fn crossref_option(meta: &ConfigValue, key: &str, si: &SourceInfo) -> Option<Inlines> {
    let value = meta.get("crossref")?.get(key)?;
    match &value.value {
        ConfigValueKind::PandocInlines(inlines) => Some(inlines.clone()),
        _ => {
            let text = value.as_plain_text()?;
            Some(words(&text, si)).filter(|i| !i.is_empty())
        }
    }
}

/// `text` as `Str` words separated by `Space`.
fn words(text: &str, si: &SourceInfo) -> Inlines {
    let mut out = Vec::new();
    for (i, word) in text.split_whitespace().enumerate() {
        if i > 0 {
            out.push(Inline::Space(Space {
                source_info: si.clone(),
            }));
        }
        out.push(Inline::Str(Str {
            text: word.to_string(),
            source_info: si.clone(),
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::attr::AttrSourceInfo;
    use quarto_pandoc_types::block::Header;
    use quarto_pandoc_types::config_value::ConfigMapEntry;
    use quarto_pandoc_types::inline::Emph;

    fn si() -> SourceInfo {
        SourceInfo::for_test()
    }

    fn str_inline(s: &str) -> Inline {
        Inline::Str(Str {
            text: s.to_string(),
            source_info: si(),
        })
    }

    fn header(level: usize, number: &str, appendix: bool, title: &str) -> Block {
        let mut kvs = hashlink::LinkedHashMap::new();
        kvs.insert("number".to_string(), number.to_string());
        if appendix {
            kvs.insert(APPENDIX_ATTR.to_string(), "true".to_string());
        }
        Block::Header(Box::new(Header {
            level,
            attr: (String::new(), Vec::new(), kvs).into(),
            content: vec![str_inline(title)],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn entry(key: &str, value: ConfigValue) -> ConfigMapEntry {
        ConfigMapEntry {
            key: key.to_string(),
            key_source: si(),
            value,
        }
    }

    fn crossref_meta(options: Vec<(&str, ConfigValue)>) -> ConfigValue {
        let crossref = ConfigValue::new_map(
            options.into_iter().map(|(k, v)| entry(k, v)).collect(),
            si(),
        );
        ConfigValue::new_map(vec![entry("crossref", crossref)], si())
    }

    fn plain(inlines: &Inlines) -> String {
        ConfigValue::new_inlines(inlines.clone(), si())
            .as_plain_text()
            .unwrap_or_default()
    }

    fn run(meta: ConfigValue, blocks: Vec<Block>) -> Pandoc {
        let mut ast = Pandoc { meta, blocks };
        number_headings(&mut ast);
        ast
    }

    fn texts(ast: &Pandoc) -> Vec<String> {
        ast.blocks
            .iter()
            .map(|b| match b {
                Block::Header(h) => plain(&h.content),
                _ => panic!("not a header"),
            })
            .collect()
    }

    #[test]
    fn plain_shapes_and_attributes_are_removed() {
        let ast = run(
            ConfigValue::default(),
            vec![header(1, "1", false, "One"), header(2, "1.1", false, "Sub")],
        );
        assert_eq!(texts(&ast), ["1. One", "1.1 Sub"]);
        for b in &ast.blocks {
            let Block::Header(h) = b else { panic!() };
            assert!(
                h.attr.2.is_empty(),
                "stamps must not remain: {:?}",
                h.attr.2
            );
        }
    }

    #[test]
    fn appendix_shapes() {
        let ast = run(
            ConfigValue::default(),
            vec![
                header(1, "A", true, "App One"),
                header(2, "A.1", true, "App sub"),
            ],
        );
        assert_eq!(texts(&ast), ["Appendix A — App One", "A.1 App sub"]);
    }

    #[test]
    fn custom_title_and_delimiter() {
        let meta = crossref_meta(vec![
            ("appendix-title", ConfigValue::new_string("Annex", si())),
            ("appendix-delim", ConfigValue::new_string(":", si())),
        ]);
        let ast = run(meta, vec![header(1, "A", true, "App One")]);
        assert_eq!(texts(&ast), ["Annex A: App One"]);
    }

    #[test]
    fn title_markup_is_kept() {
        let emph = Inline::Emph(Emph {
            content: vec![str_inline("Annex")],
            source_info: si(),
        });
        let meta = crossref_meta(vec![(
            "appendix-title",
            ConfigValue::new_inlines(vec![emph], si()),
        )]);
        let ast = run(meta, vec![header(1, "A", true, "App One")]);
        let Block::Header(h) = &ast.blocks[0] else {
            panic!()
        };
        assert!(matches!(h.content[0], Inline::Emph(_)), "{:?}", h.content);
        assert_eq!(texts(&ast), ["Annex A — App One"]);
    }

    #[test]
    fn localized_apx_term_beats_english_default() {
        let language = ConfigValue::new_map(
            vec![entry(
                "crossref-apx-prefix",
                ConfigValue::new_string("Anhang", si()),
            )],
            si(),
        );
        let quarto = ConfigValue::new_map(vec![entry("language", language)], si());
        let meta = ConfigValue::new_map(vec![entry("quarto", quarto)], si());
        let ast = run(meta, vec![header(1, "A", true, "App One")]);
        assert_eq!(texts(&ast), ["Anhang A — App One"]);
    }
}
