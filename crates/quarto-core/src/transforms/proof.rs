/*
 * transforms/proof.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Sugar transform for proof blocks.
 */

//! Sugar transform that canonicalizes proof-like blocks: proofs, remarks
//! and solutions.
//!
//! As in Q1 (`quarto-pre/parseblockreftargets.lua`, `customnodes/proof.lua`),
//! the three share one `CustomNode("Proof")` whose `plain_data.type` is
//! `"proof"`, `"remark"` or `"solution"`. A Div is proof-like when
//!
//! 1. its id's prefix is a proof-like ref-type the registry knows (`rem-`,
//!    `sol-`), or
//! 2. it has a `.proof`, `.remark` or `.solution` class.
//!
//! The id wins over the class (`#rem-x .solution` is a remark), as in Q1.
//! The type's class is removed; the renderers add it back.
//!
//! Only blocks matched by id are numbered: they carry the crossref triple
//! (`ref_type`, `kind`, `identifier`) so the indexer gives them an `order`
//! and `@rem-x` resolves. A class-only block, or one whose id has no
//! proof-like prefix, carries no `ref_type`; it renders unnumbered
//! ("*Remark.*"), and its id still flows through as `attr.identifier`, so
//! deep links work.
//!
//! This sugar must run before `FloatRefTargetSugarTransform`: a `rem-`/`sol-`
//! id is a registered ref-type, and the float sugar would otherwise claim the
//! Div as a float, which the Lua filters cannot render (bd-igafiaxw).

use quarto_pandoc_types::attr::{Attr, AttrSourceInfo};
use quarto_pandoc_types::block::{Block, Blocks, Div};
use quarto_pandoc_types::custom::{CustomNode, Slot};
use quarto_pandoc_types::inline::Inlines;
use quarto_pandoc_types::pandoc::Pandoc;
use quarto_source_map::{By, SourceInfo};
use serde_json::json;

use crate::Result;
use crate::crossref::{PROOF, RefTypeRegistry};
use crate::render::RenderContext;
use crate::transform::{AstTransform, TransformPhase};

/// Sugar transform that converts `Div(.proof)` into
/// `CustomNode("Proof")`.
pub struct ProofSugarTransform;

impl ProofSugarTransform {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ProofSugarTransform {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait(?Send)]
impl AstTransform for ProofSugarTransform {
    fn name(&self) -> &str {
        "proof-sugar"
    }

    fn phase(&self) -> TransformPhase {
        TransformPhase::Normalization
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        // Without a registry (direct unit tests) only classes are matched.
        transform_blocks(&mut ast.blocks, ctx.ref_type_registry.as_ref());
        Ok(())
    }
}

/// Q1's `proof_types`: the class / `type` value, and its English label
/// (the fallback for the `environment-<type>-title` term).
pub(crate) const PROOF_TYPES: &[(&str, &str)] = &[
    ("proof", "Proof"),
    ("remark", "Remark"),
    ("solution", "Solution"),
];

/// Proof-like ref-type prefixes and the `type` each one selects (Q1's
/// `prf`/`rem`/`sol` categories). `prf` is not in q2's built-in registry,
/// so a `prf-` id only matches once it is registered.
const PROOF_REF_TYPES: &[(&str, &str)] =
    &[("prf", "proof"), ("rem", "remark"), ("sol", "solution")];

/// How a Div was recognized as proof-like.
struct ProofMatch {
    /// `"proof"`, `"remark"` or `"solution"`.
    proof_type: &'static str,
    /// The registry entry of the id's ref-type, when the id selected the
    /// type. Only these blocks are numbered.
    numbered: Option<(String, String)>,
}

fn transform_blocks(blocks: &mut Blocks, registry: Option<&RefTypeRegistry>) {
    for block in blocks.iter_mut() {
        transform_block(block, registry);
    }
}

fn transform_block(block: &mut Block, registry: Option<&RefTypeRegistry>) {
    // Recurse first so proofs nested inside other containers are handled.
    match block {
        Block::BlockQuote(bq) => transform_blocks(&mut bq.content, registry),
        Block::OrderedList(ol) => {
            for item in &mut ol.content {
                transform_blocks(item, registry);
            }
        }
        Block::BulletList(bl) => {
            for item in &mut bl.content {
                transform_blocks(item, registry);
            }
        }
        Block::DefinitionList(dl) => {
            for (_term, defs) in &mut dl.content {
                for def in defs {
                    transform_blocks(def, registry);
                }
            }
        }
        Block::Figure(fig) => transform_blocks(&mut fig.content, registry),
        Block::Div(div) => transform_blocks(&mut div.content, registry),
        Block::Custom(node) => {
            for (_name, slot) in node.slots.iter_mut() {
                match slot {
                    Slot::Block(b) => transform_block(b, registry),
                    Slot::Blocks(bs) => transform_blocks(bs, registry),
                    _ => {}
                }
            }
        }
        _ => {}
    }

    // Convert this node.
    if let Block::Div(div) = block
        && let Some(m) = match_proof(&div.attr, registry)
    {
        let converted = convert_div(
            std::mem::replace(
                div,
                Div {
                    attr: empty_attr(),
                    content: Vec::new(),
                    source_info: div.source_info.clone(),
                    attr_source: AttrSourceInfo::empty(),
                },
            ),
            m,
        );
        *block = Block::Custom(Box::new(converted));
    }
}

/// Q1's `is_proof_div` + `parse_proof_div` type rule: the id's ref-type
/// first, then the class.
fn match_proof(attr: &Attr, registry: Option<&RefTypeRegistry>) -> Option<ProofMatch> {
    if let Some(def) = registry.and_then(|r| r.classify_cite_id(&attr.0))
        && let Some((_, proof_type)) = PROOF_REF_TYPES
            .iter()
            .find(|(ref_type, _)| *ref_type == def.ref_type)
    {
        return Some(ProofMatch {
            proof_type,
            numbered: Some((def.ref_type.clone(), def.kind.clone())),
        });
    }
    attr.1.iter().find_map(|class| {
        PROOF_TYPES
            .iter()
            .find(|(name, _)| name == class)
            .map(|(name, _)| ProofMatch {
                proof_type: name,
                numbered: None,
            })
    })
}

fn empty_attr() -> Attr {
    use hashlink::LinkedHashMap;
    (String::new(), Vec::new(), LinkedHashMap::new()).into()
}

fn convert_div(mut div: Div, m: ProofMatch) -> CustomNode {
    // Extract title: `name=` attribute, then first Header. Same rule as
    // theorem sugar.
    let title: Option<Inlines> = extract_name_attr(&mut div.attr, &div.attr_source)
        .or_else(|| extract_first_header_title(&mut div.content));

    // Strip every proof-like class so a later class-keyed filter (Q1's
    // `is_proof_div` in the Lua pipeline) doesn't match the node again
    // (same pattern as theorem sugar). Q1 strips them too.
    div.attr
        .1
        .retain(|c| !PROOF_TYPES.iter().any(|(name, _)| name == c));

    let identifier = div.attr.0.clone();
    let mut node = CustomNode::new(PROOF, div.attr, div.source_info);
    // `type` mirrors Q1's `proof.lua` constructor field, which
    // `proof_types[proof_tbl.type:lower()]` indexes unconditionally — a
    // missing `type` crashes the Lua renderer.
    node.plain_data = match m.numbered {
        // The crossref triple makes the indexer number the block and the
        // resolver find it. `kind` is the registry's (localized) name.
        Some((ref_type, kind)) => json!({
            "ref_type": ref_type,
            "kind": kind,
            "identifier": identifier,
            "type": m.proof_type,
        }),
        // No `ref_type`: the indexer and resolver skip the block.
        None => json!({
            "kind": english_label(m.proof_type),
            "type": m.proof_type,
        }),
    };
    node.slots
        .insert("content".into(), Slot::Blocks(div.content));
    if let Some(inlines) = title
        && !inlines.is_empty()
    {
        node.slots.insert("title".into(), Slot::Inlines(inlines));
    }
    node
}

/// The English label of a proof type, e.g. `"Remark"`.
pub(crate) fn english_label(proof_type: &str) -> &'static str {
    PROOF_TYPES
        .iter()
        .find(|(name, _)| *name == proof_type)
        .map_or("Proof", |(_, label)| label)
}

/// Read and remove the `name` attribute from `attr`. See
/// `crate::transforms::theorem::extract_name_attr` for the
/// positional-alignment rationale (this is the parallel implementation
/// for `.proof` Divs).
fn extract_name_attr(attr: &mut Attr, attr_source: &AttrSourceInfo) -> Option<Inlines> {
    let (_id, _classes, kvs) = &mut **attr;

    let name_idx = kvs.keys().position(|k| k == "name")?;

    // See `theorem::extract_name_attr` — empty attr_source signals
    // "no provenance available" (common in tests); only assert on
    // populated-but-misaligned input.
    debug_assert!(
        attr_source.attributes.is_empty() || kvs.len() == attr_source.attributes.len(),
        "AttrSourceInfo.attributes is out of sync with Attr.2 (bd-3aolj / bd-1e6a5): kvs={}, attr_source={}",
        kvs.len(),
        attr_source.attributes.len(),
    );
    let value_source = if kvs.len() == attr_source.attributes.len() {
        attr_source.attributes[name_idx].1.clone()
    } else {
        None
    };

    let name = kvs.remove("name")?;
    if name.is_empty() {
        return None;
    }
    Some(vec![quarto_pandoc_types::inline::Inline::Str(
        quarto_pandoc_types::inline::Str {
            text: name,
            source_info: value_source
                .unwrap_or_else(|| SourceInfo::generated(By::programmatic_config())),
        },
    )])
}

fn extract_first_header_title(content: &mut Blocks) -> Option<Inlines> {
    if let Some(Block::Header(_)) = content.first() {
        let first = content.remove(0);
        if let Block::Header(header) = first {
            return Some(header.content);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crossref::crossref_target_view;
    use hashlink::LinkedHashMap;
    use quarto_pandoc_types::block::Paragraph;
    use quarto_pandoc_types::inline::{Inline, Str};
    use quarto_source_map::{FileId, SourceInfo};

    fn si() -> SourceInfo {
        SourceInfo::original(FileId(0), 0, 0)
    }

    fn attr(id: &str, classes: &[&str]) -> Attr {
        (
            id.to_string(),
            classes.iter().map(|s| s.to_string()).collect(),
            LinkedHashMap::new(),
        )
            .into()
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

    fn run(mut blocks: Vec<Block>) -> Vec<Block> {
        transform_blocks(&mut blocks, None);
        blocks
    }

    fn run_with_registry(mut blocks: Vec<Block>) -> Vec<Block> {
        let registry = RefTypeRegistry::builtin();
        transform_blocks(&mut blocks, Some(&registry));
        blocks
    }

    fn div(id: &str, classes: &[&str]) -> Block {
        Block::Div(Box::new(Div {
            attr: attr(id, classes),
            content: vec![para("body")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn custom(block: &Block) -> &CustomNode {
        let Block::Custom(node) = block else {
            panic!("expected custom node, got {block:?}");
        };
        node
    }

    /// bd-igafiaxw: `.remark` / `.solution` classes become Proof nodes of
    /// that type, unnumbered, with the class stripped.
    #[test]
    fn remark_and_solution_classes_become_unnumbered_proofs() {
        for (class, label) in [("remark", "Remark"), ("solution", "Solution")] {
            let out = run_with_registry(vec![div("", &[class, "keep"])]);
            let node = custom(&out[0]);
            assert_eq!(node.type_name, PROOF);
            assert_eq!(node.plain_data["type"], class);
            assert_eq!(node.plain_data["kind"], label);
            assert!(node.plain_data.get("ref_type").is_none());
            assert_eq!(node.attr.1, vec!["keep".to_string()]);
        }
    }

    /// bd-igafiaxw: a `rem-`/`sol-` id makes the block a numbered Proof,
    /// with or without the class; the id's type wins over the class.
    #[test]
    fn rem_and_sol_ids_become_numbered_proofs() {
        for (id, classes, ty, ref_type) in [
            ("rem-a", &["remark"][..], "remark", "rem"),
            ("rem-b", &[][..], "remark", "rem"),
            ("sol-c", &[][..], "solution", "sol"),
            ("rem-d", &["solution"][..], "remark", "rem"),
        ] {
            let out = run_with_registry(vec![div(id, classes)]);
            let node = custom(&out[0]);
            assert_eq!(node.plain_data["type"], ty, "{id}");
            let view = crossref_target_view(&out[0]).expect("numbered target");
            assert_eq!(view.ref_type, ref_type);
            assert_eq!(view.identifier, id);
            assert!(node.attr.1.is_empty(), "{id}: classes {:?}", node.attr.1);
        }
    }

    /// A proof-like class with an id whose prefix is not proof-like keeps
    /// the id but is not numbered.
    #[test]
    fn remark_with_plain_id_is_unnumbered() {
        let out = run_with_registry(vec![div("my-remark", &["remark"])]);
        let node = custom(&out[0]);
        assert_eq!(node.attr.0, "my-remark");
        assert!(crossref_target_view(&out[0]).is_none());
    }

    /// Without a registry a `rem-` id alone is not recognized.
    #[test]
    fn rem_id_without_registry_untouched() {
        let d = div("rem-a", &[]);
        assert_eq!(run(vec![d.clone()]), vec![d]);
    }

    #[test]
    fn div_proof_becomes_proof_custom_node() {
        let div = Block::Div(Box::new(Div {
            attr: attr("", &["proof"]),
            content: vec![para("Proof body.")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run(vec![div]);
        let Block::Custom(node) = &out[0] else {
            panic!("expected custom node");
        };
        assert_eq!(node.type_name, PROOF);
        // No ref_type — proofs aren't indexed.
        assert!(node.plain_data.get("ref_type").is_none());
        // `.proof` class stripped.
        assert!(!node.attr.1.iter().any(|c| c == "proof"));
    }

    #[test]
    fn proof_not_recognized_as_crossref_target() {
        let div = Block::Div(Box::new(Div {
            attr: attr("my-proof", &["proof"]),
            content: vec![para("body")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run(vec![div]);
        // Even with an id, a Proof doesn't carry `plain_data.ref_type`,
        // so `crossref_target_view` returns None — the indexer and
        // resolver skip it.
        assert!(crossref_target_view(&out[0]).is_none());
    }

    #[test]
    fn proof_with_name_attribute_captures_title() {
        let mut kvs = LinkedHashMap::new();
        kvs.insert("name".into(), "Custom proof title".into());
        let div = Block::Div(Box::new(Div {
            attr: (String::new(), vec!["proof".into()], kvs).into(),
            content: vec![para("body")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run(vec![div]);
        let Block::Custom(node) = &out[0] else {
            panic!()
        };
        let Some(Slot::Inlines(title)) = node.slots.get("title") else {
            panic!()
        };
        match &title[0] {
            Inline::Str(s) => assert_eq!(s.text, "Custom proof title"),
            _ => panic!(),
        }
    }

    #[test]
    fn div_without_proof_class_untouched() {
        let div = Block::Div(Box::new(Div {
            attr: attr("", &["not-a-proof"]),
            content: vec![para("body")],
            source_info: si(),
            attr_source: AttrSourceInfo::empty(),
        }));
        let out = run(vec![div.clone()]);
        assert_eq!(out, vec![div]);
    }
}
