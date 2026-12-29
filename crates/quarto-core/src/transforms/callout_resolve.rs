/*
 * callout_resolve.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Transform that resolves Callout CustomNodes to standard Pandoc AST.
 */

//! Callout resolution transform.
//!
//! This transform converts Callout CustomNodes back to standard Pandoc AST
//! (Div blocks with appropriate structure). This separation allows:
//!
//! 1. The HTML writer to remain generic (no knowledge of callout semantics)
//! 2. Different resolve transforms to produce different HTML structures
//! 3. A single source of HTML-writing behavior in the codebase
//!
//! ## Pipeline Order
//!
//! This transform should run AFTER `CalloutTransform`:
//! 1. `CalloutTransform`: Div with `.callout-*` → CustomNode("Callout")
//! 2. `CalloutResolveTransform`: CustomNode("Callout") → Div with HTML structure
//!
//! ## Output Structure
//!
//! The transform produces Div structures matching what TS Quarto's
//! `src/resources/filters/modules/callouts.lua` (`render_to_bootstrap_div`)
//! emits, so the bundled Bootstrap SCSS in
//! `resources/scss/bootstrap/_bootstrap-rules.scss` applies cleanly.
//!
//! **Titled callout** (user title OR appearance=default + injected display name):
//!
//! ```text
//! Div.callout.callout-style-{appearance}.callout-{type}.callout-titled[.no-icon][.callout-empty-content]
//!   Div.callout-header.d-flex.align-content-center[.collapsed]
//!     Div.callout-icon-container      (always; inner <i> gets `no-icon` co-class when icon=false)
//!       Plain[RawInline(html, "<i class=\"callout-icon[ no-icon]\"></i>")]
//!     Div.callout-title-container.flex-fill          (#callout-N-title when collapsible)
//!       Plain[title inlines...]
//!     Plain[<button class="callout-btn-toggle ...">...]   (when collapse=true|false)
//!   Div.callout-body-container.callout-body            (when no collapse)
//!     [content blocks...]
//!   OR
//!   Div.callout-collapse.collapse[.show]               (when collapse=true|false)
//!     Div.callout-body-container.callout-body
//!       [content blocks...]
//! ```
//!
//! The toggle is a `<button>`, unlike Quarto 1's `<div>`, so that a keyboard
//! can reach it (GH #1793). It stays a `<div>` in output that ships no
//! Bootstrap JS (reveal.js, `minimal`, `theme: none`), where nothing would
//! answer it.
//!
//! **Untitled callout** (appearance!=default + no user title):
//!
//! ```text
//! Div.callout.callout-style-{appearance}.callout-{type}[.no-icon][.callout-empty-content]
//!   Div.callout-body.d-flex
//!     Div.callout-icon-container      (always; inner <i> gets `no-icon` co-class when icon=false)
//!       Plain[RawInline(html, "<i class=\"callout-icon[ no-icon]\"></i>")]
//!     Div.callout-body-container
//!       [content blocks...]
//! ```

use hashlink::LinkedHashMap;
use quarto_pandoc_types::attr::{Attr, AttrSourceInfo};
use quarto_pandoc_types::block::{Block, Div, Plain};
use quarto_pandoc_types::custom::{CustomNode, Slot};
use quarto_pandoc_types::inline::{Inline, RawInline, Str};
use quarto_pandoc_types::pandoc::Pandoc;
use quarto_sass::ThemeConfig;
use quarto_source_map::{By, SourceInfo};
use serde_json::Value;

use crate::Result;
use crate::format::{is_minimal_html, is_revealjs_target};
use crate::language::LanguageTerms;
use crate::render::{ChapterSeed, RenderContext};
use crate::transform::{AstTransform, TransformPhase};
use crate::transforms::crossref_render::{crossref_chapters, format_crossref_number, plain_order};
use pampa::transforms::sectionize::absorb_section_wrapper;

/// Transform that resolves Callout CustomNodes to standard Pandoc Div structure.
///
/// This enables the HTML writer to remain generic while still producing
/// the expected callout HTML structure.
pub struct CalloutResolveTransform;

impl CalloutResolveTransform {
    /// Create a new callout resolve transform.
    pub fn new() -> Self {
        Self
    }
}

impl Default for CalloutResolveTransform {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait(?Send)]
impl AstTransform for CalloutResolveTransform {
    fn name(&self) -> &str {
        "callout-resolve"
    }

    /// Crossref phase, not Normalization: a crossref-eligible callout's
    /// title carries its number ("Note 1"), which only exists once
    /// `CrossrefIndexTransform` has written `plain_data.order`. Until
    /// then the callout stays a `Callout` CustomNode, exactly as it does
    /// for the whole q2-preview pipeline (which never runs this
    /// transform). GH #1020, bd-h14a4m83.
    fn phase(&self) -> TransformPhase {
        TransformPhase::Crossref
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        // Document-scoped counter for generating unique `callout-N-contents`
        // ids on collapsible callouts. Starts at 1 to match TS Quarto's
        // `calloutidx` (`src/resources/filters/modules/callouts.lua`).
        let mut counter = 1u32;
        // Localized default titles (`callout-<type>-title`, bd-llhlzd7p);
        // `None` when the LanguageResolveStage hasn't run (direct unit
        // tests) — the capitalize() fallback applies then.
        let terms = LanguageTerms::from_meta(&ast.meta);
        let env = ResolveEnv {
            terms: terms.as_ref(),
            chapters: crossref_chapters(&ast.meta),
            chapter_seed: ctx.chapter_seed.as_ref(),
            // Same condition as `BootstrapJsStage`, which the reveal
            // pipeline doesn't run.
            bootstrap_js: !is_revealjs_target(&ctx.format.target_format)
                && !is_minimal_html(&ast.meta)
                && ThemeConfig::from_config_value(&ast.meta).is_ok_and(|c| c.ships_bootstrap()),
        };
        resolve_blocks(&mut ast.blocks, &mut counter, &env);
        Ok(())
    }
}

/// Read-only, document-wide inputs to callout resolution.
struct ResolveEnv<'a> {
    terms: Option<&'a LanguageTerms>,
    /// `crossref.chapters` from document metadata.
    chapters: bool,
    /// Book chapters number crossref targets `{chapter}.{n}`; see
    /// `format_crossref_number`.
    chapter_seed: Option<&'a ChapterSeed>,
    /// Whether the page loads Bootstrap's JS, which drives the collapse
    /// toggle.
    bootstrap_js: bool,
}

/// Resolve CustomNodes in a vector of blocks.
fn resolve_blocks(blocks: &mut Vec<Block>, counter: &mut u32, env: &ResolveEnv) {
    for block in blocks.iter_mut() {
        resolve_block(block, counter, env);
    }
}

/// Resolve a single block, potentially converting CustomNode to Div.
fn resolve_block(block: &mut Block, counter: &mut u32, env: &ResolveEnv) {
    // First, recursively resolve any nested blocks
    match block {
        Block::BlockQuote(bq) => {
            resolve_blocks(&mut bq.content, counter, env);
        }
        Block::OrderedList(ol) => {
            for item in &mut ol.content {
                resolve_blocks(item, counter, env);
            }
        }
        Block::BulletList(bl) => {
            for item in &mut bl.content {
                resolve_blocks(item, counter, env);
            }
        }
        Block::DefinitionList(dl) => {
            for (_term, defs) in &mut dl.content {
                for def in defs {
                    resolve_blocks(def, counter, env);
                }
            }
        }
        Block::Figure(fig) => {
            resolve_blocks(&mut fig.content, counter, env);
        }
        Block::Div(div) => {
            resolve_blocks(&mut div.content, counter, env);
        }
        Block::Table(table) => {
            for body in &mut table.bodies {
                for row in &mut body.body {
                    for cell in &mut row.cells {
                        resolve_blocks(&mut cell.content, counter, env);
                    }
                }
            }
            for row in &mut table.head.rows {
                for cell in &mut row.cells {
                    resolve_blocks(&mut cell.content, counter, env);
                }
            }
            for row in &mut table.foot.rows {
                for cell in &mut row.cells {
                    resolve_blocks(&mut cell.content, counter, env);
                }
            }
        }
        Block::Custom(custom) => {
            // First resolve any nested blocks in slots
            for (_name, slot) in &mut custom.slots {
                match slot {
                    Slot::Block(b) => resolve_block(b, counter, env),
                    Slot::Blocks(bs) => resolve_blocks(bs, counter, env),
                    _ => {}
                }
            }

            // Then check if this is a Callout that should be resolved
            if custom.type_name == "Callout" {
                let resolved_div = resolve_callout(custom, counter, env);
                *block = Block::Div(Box::new(resolved_div));
            }
        }
        // Other block types don't contain nested blocks
        _ => {}
    }
}

/// Resolve a Callout CustomNode to a Div matching the TS Quarto /
/// Bootstrap HTML structure (see module doc-comment).
///
/// `counter` is bumped by 1 whenever a collapsible callout consumes
/// it for the `callout-N-contents` id.
fn resolve_callout(custom: &mut CustomNode, counter: &mut u32, env: &ResolveEnv) -> Div {
    let &ResolveEnv {
        terms,
        chapters,
        chapter_seed,
        bootstrap_js,
    } = env;

    // Extract callout properties from plain_data. Appearance is
    // already normalized at CalloutTransform time (minimal → simple +
    // icon=false), so the resolver only sees `default` or `simple`.
    // Owned copies up-front so the `&custom.plain_data` borrow is
    // released before `extract_content_blocks` takes `&mut custom`
    // below (NLL would handle this for a single short-lived borrow,
    // but `callout_type` / `appearance` are used after the mutating
    // call, so we clone now).
    let callout_type = extract_string(&custom.plain_data, "type")
        .unwrap_or("note")
        .to_string();
    let raw_appearance = extract_string(&custom.plain_data, "appearance")
        .unwrap_or("default")
        .to_string();
    let collapse = extract_bool(&custom.plain_data, "collapse").unwrap_or(false);
    let collapse_starts_collapsed =
        extract_bool(&custom.plain_data, "collapse_starts_collapsed").unwrap_or(false);
    let raw_icon = extract_bool(&custom.plain_data, "icon").unwrap_or(true);

    // Defense-in-depth normalization (`appearance="minimal"` →
    // `simple` + `icon=false`). CalloutTransform already does this
    // upstream, but the resolver also accepts CustomNodes synthesized
    // by other code (tests, eventual filter authors), so we
    // re-apply it here. Matches TS Quarto's `nameForCalloutStyle`.
    let (appearance, icon) = if raw_appearance == "minimal" {
        ("simple".to_string(), false)
    } else {
        (raw_appearance, raw_icon)
    };

    let source_info = custom.source_info.clone();

    // Pull title and content out of the custom node.
    let user_title = extract_user_title(custom);
    let content_blocks = extract_content_blocks(custom);
    let has_content = !content_blocks.is_empty();

    // Whether the callout is crossref-eligible (`CalloutTransform` writes
    // `ref_type` when `classify_cite_id` matches its id — see
    // `convert_div_to_callout` in `callout.rs`). Its title gets the
    // crossref prefix below, which announces the type to screen readers
    // on its own, so we skip the screen-reader-only span in that case to
    // avoid duplication. Mirror of `callouts.lua:202-205`'s
    // `needs_screen_reader_callout_type`.
    let is_crossref = custom.plain_data.get("ref_type").is_some();

    // Crossref title prefix ("Note 1"), per Q1's
    // `decorate_callout_title_with_crossref` (`callouts.lua:26-56`). Q1
    // applies it before the appearance check below, so a crossref callout
    // is always titled — even an untitled `simple` one. `None` when the
    // callout isn't crossref-eligible or the indexer gave it no number.
    let crossref_prefix = crossref_title_prefix(&custom.plain_data, terms, chapters, chapter_seed);

    // Default-title injection (per `callouts.lua:224-227`):
    // `appearance="default"` + empty title → inject the type's display name.
    // `appearance="simple"` keeps the empty title, taking the untitled path.
    //
    // Tracks whether the title came from the user (vs. our
    // default-injection) so we can decide later whether to prepend
    // the screen-reader-only type span.
    let generated_str = |text: String| {
        Inline::Str(Str {
            text,
            source_info: SourceInfo::generated(By::callout()),
        })
    };
    let user_title = user_title.filter(|t| !t.is_empty());
    let (title_inlines, title_is_user_supplied): (Option<Vec<Inline>>, bool) =
        match (user_title, crossref_prefix) {
            // "Note 1: " + title. Q1's `titlePrefix` joins kind and number
            // with a non-breaking space, then title-delim + a regular space
            // (same shape as `prefix_caption` in `crossref_render.rs`).
            (Some(t), Some(prefix)) => {
                let mut inlines = vec![generated_str(format!("{prefix}: "))];
                inlines.extend(t);
                (Some(inlines), true)
            }
            (Some(t), None) => (Some(t), true),
            (None, Some(prefix)) => (Some(vec![generated_str(prefix)]), false),
            (None, None) if appearance == "default" => (
                Some(vec![generated_str(callout_display_name(
                    &callout_type,
                    terms,
                ))]),
                false,
            ),
            _ => (None, false),
        };
    let is_titled = title_inlines.is_some();

    // Screen-reader-only type announcement (per `callouts.lua:271-275`):
    // titled callouts whose title is user-supplied AND that aren't
    // crossref-eligible get a leading `<span class="screen-reader-only">
    // {DisplayName}</span>` so screen readers hear "Note: <title>" or
    // similar. Default-injected titles already ARE the display name;
    // crossref prefixes already announce the type. Both cases skip.
    let title_inlines = match title_inlines {
        Some(mut inlines) if title_is_user_supplied && !is_crossref => {
            inlines.insert(
                0,
                Inline::Span(Box::new(quarto_pandoc_types::inline::Span {
                    attr: make_attr(&["screen-reader-only"]),
                    content: vec![Inline::Str(Str {
                        text: callout_display_name(&callout_type, terms),
                        source_info: SourceInfo::generated(By::callout()),
                    })],
                    source_info: SourceInfo::generated(By::callout()),
                    attr_source: AttrSourceInfo::empty(),
                })),
            );
            Some(inlines)
        }
        other => other,
    };

    // Outer div classes.
    let mut classes = vec![
        "callout".to_string(),
        format!("callout-style-{}", appearance),
        format!("callout-{}", callout_type),
    ];
    if !icon {
        classes.push("no-icon".to_string());
    }
    if is_titled {
        classes.push("callout-titled".to_string());
    }
    if !has_content {
        classes.push("callout-empty-content".to_string());
    }

    // Preserve original non-callout classes from the source attr.
    let (orig_id, orig_classes, orig_attrs) = &*custom.attr;
    for cls in orig_classes {
        if !cls.starts_with("callout") {
            classes.push(cls.clone());
        }
    }
    // `title=` is the callout's title option, already consumed into the
    // title slot; emitting it would add an HTML `title` tooltip to the
    // whole callout. Q1 drops it too (quarto-cli#15051, GH #1600).
    // The other options `CalloutTransform` reads into `plain_data`
    // (`appearance`, `icon`, `collapse`) are already expressed as classes
    // and structure above; Q1 emits none of them either (GH #1655).
    let mut outer_attrs = orig_attrs.clone();
    for key in ["title", "appearance", "icon", "collapse"] {
        outer_attrs.remove(key);
    }
    let outer_attr: Attr = (orig_id.clone(), classes, outer_attrs).into();

    // Reserve unique ids for the collapse wrapper. Q1-parity
    // naming (callouts.lua:281, 307, 310, 316-317):
    //   - `callout-N` is the wrapper's `id=` attribute AND what
    //     `aria-controls` points at.
    //   - `callout-N-contents` is a class on the same wrapper AND
    //     what the header's `bs-target=".callout-N-contents"` selects.
    // Only consumed when collapse is enabled.
    let collapse_ids = if collapse {
        let n = *counter;
        *counter += 1;
        Some(CollapseIds {
            wrapper_id: format!("callout-{}", n),
            title_id: format!("callout-{}-title", n),
            contents_class: format!("callout-{}-contents", n),
        })
    } else {
        None
    };

    // The body container is a wrapper built *after* sectionize, so each
    // place it becomes a Block goes through `absorb_section_wrapper`:
    // a body that is exactly one section (a heading plus its content)
    // merges into it — `<section id=… class="level4
    // callout-body-container callout-body">`, the DOM Q1 gets from
    // pandoc's `makeSections` running after its callout render.
    let body_inner_div = Div {
        attr: make_attr(&["callout-body-container"]),
        content: content_blocks,
        source_info: source_info.clone(),
        attr_source: AttrSourceInfo::empty(),
    };

    let outer_content = if is_titled {
        build_titled_content(
            &source_info,
            title_inlines.expect("is_titled => title_inlines is Some"),
            icon,
            collapse,
            collapse_starts_collapsed,
            collapse_ids.as_ref(),
            bootstrap_js,
            body_inner_div,
        )
    } else {
        build_untitled_content(&source_info, icon, body_inner_div)
    };

    Div {
        attr: outer_attr,
        content: outer_content,
        source_info,
        attr_source: AttrSourceInfo::empty(),
    }
}

struct CollapseIds {
    /// Wrapper's `id` attribute; also what header `aria-controls`
    /// points at. Shape: `callout-N`.
    wrapper_id: String,
    /// `id` of the title container, which names the toggle button.
    /// Shape: `callout-N-title`.
    title_id: String,
    /// CSS class on the same wrapper; also the bs-target class
    /// selector. Shape: `callout-N-contents`.
    contents_class: String,
}

/// Construct the children of the outer Div for the titled-callout path.
#[allow(clippy::too_many_arguments)]
fn build_titled_content(
    source_info: &SourceInfo,
    title_inlines: Vec<Inline>,
    icon: bool,
    collapse: bool,
    collapse_starts_collapsed: bool,
    collapse_ids: Option<&CollapseIds>,
    bootstrap_js: bool,
    body_inner_div: Div,
) -> Vec<Block> {
    let mut header_content = Vec::new();

    // Always emit the icon container (Q1-parity, callouts.lua:254-262);
    // when icon=false the inner `<i>` carries `no-icon` so CSS can hide it.
    header_content.push(Block::Div(Box::new(icon_container_div(source_info, icon))));

    // Title container.
    let mut title_attr = make_attr(&["callout-title-container", "flex-fill"]);
    if bootstrap_js && let Some(ids) = collapse_ids {
        title_attr.0 = ids.title_id.clone();
    }
    header_content.push(Block::Div(Box::new(Div {
        attr: title_attr,
        content: vec![Block::Plain(Plain {
            content: title_inlines,
            source_info: source_info.clone(),
        })],
        source_info: source_info.clone(),
        attr_source: AttrSourceInfo::empty(),
    })));

    // Header: classes + (when collapsible) Bootstrap toggle attrs.
    let mut header_classes: Vec<String> = vec![
        "callout-header".to_string(),
        "d-flex".to_string(),
        "align-content-center".to_string(),
    ];
    let mut header_attrs = LinkedHashMap::new();
    if collapse {
        let ids = collapse_ids.expect("collapse=true => collapse_ids is Some");
        if collapse_starts_collapsed {
            header_classes.push("collapsed".to_string());
        }
        header_attrs.insert("bs-toggle".to_string(), "collapse".to_string());
        // bs-target uses the `.callout-N-contents` class selector;
        // the toggle's aria-controls points at the wrapper's `id="callout-N"`.
        header_attrs.insert("bs-target".to_string(), format!(".{}", ids.contents_class));
        let expanded = if collapse_starts_collapsed {
            "false"
        } else {
            "true"
        };
        if !bootstrap_js {
            header_attrs.insert("aria-controls".to_string(), ids.wrapper_id.clone());
        }
        header_attrs.insert("aria-expanded".to_string(), expanded.to_string());

        // Trailing toggle. The header keeps its own toggle attrs so that a
        // click anywhere on it works (and the CSS keys off its
        // `aria-expanded`). A click on the button doesn't toggle twice:
        // Bootstrap's delegated handler acts on the innermost match only.
        const TOGGLE_CLASSES: &str =
            "callout-btn-toggle d-inline-block border-0 py-1 ps-1 pe-0 float-end";
        const TOGGLE_ICON: &str = "<i class=\"callout-toggle\"></i>";
        let toggle_html = if bootstrap_js {
            format!(
                "<button type=\"button\" class=\"{TOGGLE_CLASSES}{collapsed}\" \
                 data-bs-toggle=\"collapse\" data-bs-target=\".{contents}\" \
                 aria-controls=\"{wrapper}\" aria-expanded=\"{expanded}\" \
                 aria-labelledby=\"{title}\">{TOGGLE_ICON}</button>",
                collapsed = if collapse_starts_collapsed {
                    " collapsed"
                } else {
                    ""
                },
                contents = ids.contents_class,
                wrapper = ids.wrapper_id,
                title = ids.title_id,
            )
        } else {
            header_attrs.insert("aria-label".to_string(), "Toggle callout".to_string());
            format!("<div class=\"{TOGGLE_CLASSES}\">{TOGGLE_ICON}</div>")
        };
        header_content.push(Block::Plain(Plain {
            content: vec![Inline::RawInline(Box::new(RawInline {
                format: "html".to_string(),
                text: toggle_html,
                source_info: source_info.clone(),
            }))],
            source_info: source_info.clone(),
        }));
    }
    let header_div = Block::Div(Box::new(Div {
        attr: (String::new(), header_classes, header_attrs).into(),
        content: header_content,
        source_info: source_info.clone(),
        attr_source: AttrSourceInfo::empty(),
    }));

    // Body. With collapse, wrap the body-container in a
    // `.callout-collapse.collapse[.show]` div; without collapse, the
    // body-container itself takes the `callout-body` class.
    let body_block = if collapse {
        let ids = collapse_ids.expect("collapse=true => collapse_ids is Some");
        let mut collapse_classes = vec![
            // bs-target selector class, e.g. `callout-1-contents`.
            ids.contents_class.clone(),
            "callout-collapse".to_string(),
            "collapse".to_string(),
        ];
        if !collapse_starts_collapsed {
            collapse_classes.push("show".to_string());
        }
        // Body-container inside the collapse wrapper carries
        // `callout-body-container callout-body` (matches TS Quarto's
        // titled+collapse output).
        let mut body_with_class = body_inner_div;
        body_with_class.attr.1.push("callout-body".to_string());
        Block::Div(Box::new(Div {
            // Wrapper id is the clean `callout-N` (no -contents
            // suffix); aria-controls on the toggle points at this id.
            attr: (
                ids.wrapper_id.clone(),
                collapse_classes,
                LinkedHashMap::new(),
            )
                .into(),
            content: vec![absorb_section_wrapper(body_with_class)],
            source_info: source_info.clone(),
            attr_source: AttrSourceInfo::empty(),
        }))
    } else {
        let mut body_with_class = body_inner_div;
        body_with_class.attr.1.push("callout-body".to_string());
        absorb_section_wrapper(body_with_class)
    };

    vec![header_div, body_block]
}

/// Construct the children of the outer Div for the untitled-callout path.
///
/// Untitled callouts are flat: a single `<div class="callout-body d-flex">`
/// wrapping the icon container and the body-container.
fn build_untitled_content(source_info: &SourceInfo, icon: bool, body_inner_div: Div) -> Vec<Block> {
    // Always emit the icon container (Q1-parity); icon=false adds
    // the `no-icon` co-class to the inner `<i>`.
    let body_content = vec![
        Block::Div(Box::new(icon_container_div(source_info, icon))),
        absorb_section_wrapper(body_inner_div),
    ];

    let body_outer = Div {
        attr: make_attr(&["callout-body", "d-flex"]),
        content: body_content,
        source_info: source_info.clone(),
        attr_source: AttrSourceInfo::empty(),
    };
    vec![Block::Div(Box::new(body_outer))]
}

/// Build the icon container div. The container is ALWAYS emitted
/// (Q1-parity, `callouts.lua:254-262`); when `icon=false` the inner
/// `<i>` carries an additional `no-icon` co-class which CSS uses to
/// hide it visually. This keeps the DOM count of
/// `.callout-icon-container` stable across icon/no-icon callouts —
/// downstream tooling that walks the container can count callouts
/// reliably.
fn icon_container_div(source_info: &SourceInfo, icon: bool) -> Div {
    let i_class = if icon {
        "callout-icon"
    } else {
        "callout-icon no-icon"
    };
    Div {
        attr: make_attr(&["callout-icon-container"]),
        content: vec![Block::Plain(Plain {
            content: vec![Inline::RawInline(Box::new(RawInline {
                format: "html".to_string(),
                text: format!("<i class=\"{}\"></i>", i_class),
                source_info: source_info.clone(),
            }))],
            source_info: source_info.clone(),
        })],
        source_info: source_info.clone(),
        attr_source: AttrSourceInfo::empty(),
    }
}

/// Pull the user-supplied title inlines out of the CustomNode, if any.
/// Returns None when the title slot is absent or empty — that's the
/// signal for the resolver to decide between default-title injection
/// (appearance=default) and the untitled path (appearance=simple).
fn extract_user_title(custom: &CustomNode) -> Option<Vec<Inline>> {
    match custom.get_slot("title")? {
        Slot::Inlines(inlines) if !inlines.is_empty() => Some(inlines.clone()),
        Slot::Inline(inline) => Some(vec![inline.as_ref().clone()]),
        _ => None,
    }
}

/// Extract content blocks from the CustomNode.
fn extract_content_blocks(custom: &mut CustomNode) -> Vec<Block> {
    if let Some(content_slot) = custom.slots.remove("content") {
        match content_slot {
            Slot::Blocks(blocks) => blocks,
            Slot::Block(block) => vec![*block],
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    }
}

/// Create an Attr with the given classes.
fn make_attr(classes: &[&str]) -> Attr {
    (
        String::new(),
        classes.iter().map(|s| (*s).to_string()).collect(),
        LinkedHashMap::new(),
    )
        .into()
}

/// Extract a string value from JSON.
fn extract_string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(|v| v.as_str())
}

/// Extract a bool value from JSON.
fn extract_bool(value: &Value, key: &str) -> Option<bool> {
    value.get(key).and_then(|v| v.as_bool())
}

/// The display name for a callout type: the localized
/// `callout-<type>-title` term when available (bd-llhlzd7p), else the
/// capitalized type keyword (which is also how unknown/custom callout
/// types are titled).
/// The crossref title prefix of a numbered callout: `"{Kind}\u{a0}{n}"`
/// (e.g. "Note 1" with a non-breaking space), or `None` when the callout
/// isn't crossref-eligible or `CrossrefIndexTransform` gave it no
/// `plain_data.order` (e.g. a duplicate id).
///
/// Q1's `titlePrefix` (`crossref/format.lua`) takes the kind from the
/// `crossref-<type>-title` language term; the registry's `kind` (the
/// display name `CalloutTransform` recorded) is the fallback when no
/// language table is in play. The number goes through
/// `format_crossref_number`, so book chapters get `{chapter}.{n}` — the
/// same text the `@ref` link shows.
fn crossref_title_prefix(
    plain_data: &Value,
    terms: Option<&LanguageTerms>,
    chapters: bool,
    chapter_seed: Option<&ChapterSeed>,
) -> Option<String> {
    let ref_type = plain_data.get("ref_type")?.as_str()?;
    let order = plain_order(plain_data)?;
    let kind = terms
        .and_then(|t| t.crossref_title(ref_type))
        .or_else(|| plain_data.get("kind").and_then(|v| v.as_str()))?;
    Some(format!(
        "{kind}\u{a0}{}",
        format_crossref_number(&order, chapters, chapter_seed)
    ))
}

fn callout_display_name(callout_type: &str, terms: Option<&LanguageTerms>) -> String {
    terms
        .and_then(|t| t.get(&format!("callout-{callout_type}-title")))
        .map_or_else(|| capitalize(callout_type), |s| s.to_string())
}

/// Capitalize the first letter of a string.
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::attr::empty_attr;
    use quarto_pandoc_types::block::Paragraph;
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
    use quarto_source_map::{FileId, Location, Range};
    use serde_json::json;

    use crate::format::Format;
    use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
    use crate::render::BinaryDependencies;

    fn dummy_source_info() -> SourceInfo {
        SourceInfo::from_range(
            FileId(0),
            Range {
                start: Location {
                    offset: 0,
                    row: 0,
                    column: 0,
                },
                end: Location {
                    offset: 0,
                    row: 0,
                    column: 0,
                },
            },
        )
    }

    /// Resolve one callout as an HTML page that loads Bootstrap would.
    fn resolve_callout(
        custom: &mut CustomNode,
        counter: &mut u32,
        terms: Option<&LanguageTerms>,
        chapters: bool,
        chapter_seed: Option<&ChapterSeed>,
    ) -> Div {
        let env = ResolveEnv {
            terms,
            chapters,
            chapter_seed,
            bootstrap_js: true,
        };
        super::resolve_callout(custom, counter, &env)
    }

    fn make_test_project() -> ProjectContext {
        ProjectContext {
            dir: std::path::PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![DocumentInfo::from_path("/project/doc.qmd")],
            output_dir: std::path::PathBuf::from("/project"),

            ..Default::default()
        }
    }

    #[tokio::test]
    async fn test_transform_name() {
        let transform = CalloutResolveTransform::new();
        assert_eq!(transform.name(), "callout-resolve");
    }

    #[tokio::test]
    async fn test_resolve_simple_callout() {
        let mut custom = CustomNode::new("Callout", empty_attr(), dummy_source_info());
        custom.plain_data = json!({"type": "warning"});
        custom.set_slot(
            "content",
            Slot::Blocks(vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "Warning content".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })]),
        );

        let mut ast = Pandoc {
            meta: quarto_pandoc_types::ConfigValue::default(),
            blocks: vec![Block::Custom(Box::new(custom))],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        let transform = CalloutResolveTransform::new();
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Verify the CustomNode was converted to a Div
        assert_eq!(ast.blocks.len(), 1);
        match &ast.blocks[0] {
            Block::Div(div) => {
                let (_, classes, _) = &*div.attr;
                assert!(classes.contains(&"callout".to_string()));
                assert!(classes.contains(&"callout-warning".to_string()));

                // Should have header and body divs
                assert_eq!(div.content.len(), 2);

                // Check header structure
                match &div.content[0] {
                    Block::Div(header) => {
                        let (_, classes, _) = &*header.attr;
                        assert!(classes.contains(&"callout-header".to_string()));
                    }
                    _ => panic!("Expected header Div"),
                }

                // Check body structure
                match &div.content[1] {
                    Block::Div(body) => {
                        let (_, classes, _) = &*body.attr;
                        assert!(classes.contains(&"callout-body-container".to_string()));
                        assert!(classes.contains(&"callout-body".to_string()));
                    }
                    _ => panic!("Expected body Div"),
                }
            }
            _ => panic!("Expected Div block"),
        }
    }

    #[tokio::test]
    async fn test_resolve_callout_with_title() {
        let mut custom = CustomNode::new("Callout", empty_attr(), dummy_source_info());
        custom.plain_data = json!({"type": "tip"});
        custom.set_slot(
            "title",
            Slot::Inlines(vec![Inline::Str(Str {
                text: "Pro Tip".to_string(),
                source_info: dummy_source_info(),
            })]),
        );
        custom.set_slot(
            "content",
            Slot::Blocks(vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "Tip content".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })]),
        );

        let mut ast = Pandoc {
            meta: quarto_pandoc_types::ConfigValue::default(),
            blocks: vec![Block::Custom(Box::new(custom))],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        let transform = CalloutResolveTransform::new();
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Verify structure
        match &ast.blocks[0] {
            Block::Div(div) => {
                let (_, classes, _) = &*div.attr;
                assert!(classes.contains(&"callout-tip".to_string()));
            }
            _ => panic!("Expected Div"),
        }
    }

    #[tokio::test]
    async fn test_resolve_callout_default_title() {
        let mut custom = CustomNode::new("Callout", empty_attr(), dummy_source_info());
        custom.plain_data = json!({"type": "note"});
        // No title slot - should use default

        let resolved = resolve_callout(&mut custom, &mut 1, None, false, None);

        // Find the title container and check it has "Note"
        let header = &resolved.content[0];
        if let Block::Div(header_div) = header {
            // Find title container (second child if icon is present)
            for block in &header_div.content {
                if let Block::Div(div) = block {
                    let (_, classes, _) = &*div.attr;
                    if classes.contains(&"callout-title-container".to_string())
                        && let Block::Plain(plain) = &div.content[0]
                        && let Inline::Str(s) = &plain.content[0]
                    {
                        assert_eq!(s.text, "Note");
                        return;
                    }
                }
            }
        }
        panic!("Could not find default title");
    }

    #[tokio::test]
    async fn test_resolve_callout_no_icon() {
        let mut custom = CustomNode::new("Callout", empty_attr(), dummy_source_info());
        custom.plain_data = json!({"type": "warning", "icon": false});

        let resolved = resolve_callout(&mut custom, &mut 1, None, false, None);

        // Q1-parity: header always contains an icon container; the
        // `no-icon` marker lives on the outer div + the inner `<i>`.
        // See `test_canonical_icon_false_*` for the canonical-scheme
        // assertions; this test stays as a structural regression
        // guard for the titled-path layout (header = icon + title).
        let header_div = match &resolved.content[0] {
            Block::Div(d) => d,
            other => panic!("expected header Div, got {:?}", other),
        };
        assert_eq!(
            header_div.content.len(),
            2,
            "titled header has [icon container, title container]"
        );
        let icon_div = match &header_div.content[0] {
            Block::Div(d) => d,
            _ => panic!("expected icon container"),
        };
        assert!(
            icon_div
                .attr
                .1
                .contains(&"callout-icon-container".to_string()),
            "first child of header is the icon container"
        );
        let title_div = match &header_div.content[1] {
            Block::Div(d) => d,
            _ => panic!("expected title container"),
        };
        assert!(
            title_div
                .attr
                .1
                .contains(&"callout-title-container".to_string())
        );
    }

    #[tokio::test]
    async fn test_resolve_nested_callout() {
        // Callout inside a blockquote
        let mut custom = CustomNode::new("Callout", empty_attr(), dummy_source_info());
        custom.plain_data = json!({"type": "note"});

        let mut ast = Pandoc {
            meta: quarto_pandoc_types::ConfigValue::default(),
            blocks: vec![Block::BlockQuote(quarto_pandoc_types::block::BlockQuote {
                content: vec![Block::Custom(Box::new(custom))],
                source_info: dummy_source_info(),
            })],
        };

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);

        let transform = CalloutResolveTransform::new();
        transform.transform(&mut ast, &mut ctx).await.unwrap();

        // Verify the nested callout was resolved
        match &ast.blocks[0] {
            Block::BlockQuote(bq) => match &bq.content[0] {
                Block::Div(div) => {
                    let (_, classes, _) = &*div.attr;
                    assert!(classes.contains(&"callout-note".to_string()));
                }
                _ => panic!("Expected Div inside BlockQuote"),
            },
            _ => panic!("Expected BlockQuote"),
        }
    }

    #[tokio::test]
    async fn test_capitalize() {
        assert_eq!(capitalize("note"), "Note");
        assert_eq!(capitalize("warning"), "Warning");
        assert_eq!(capitalize(""), "");
        assert_eq!(capitalize("TIP"), "TIP");
    }

    // ====================================================================
    // Canonical-class tests (TS Quarto / Bootstrap scheme).
    //
    // These tests assert the class vocabulary that the bundled Bootstrap
    // SCSS (`resources/scss/bootstrap/_bootstrap-rules.scss`) keys off
    // of, matching what `src/resources/filters/modules/callouts.lua` in
    // TS Quarto emits (`render_to_bootstrap_div`). They are EXPECTED TO
    // FAIL against the pre-Phase-2 resolver — they encode the target
    // behaviour for the rewrite. See
    // `claude-notes/plans/2026-05-22-callout-class-vocabulary-fix.md`.
    // ====================================================================

    fn str_inline(text: &str) -> Inline {
        Inline::Str(Str {
            text: text.to_string(),
            source_info: dummy_source_info(),
        })
    }

    fn para(text: &str) -> Block {
        Block::Paragraph(Paragraph {
            content: vec![str_inline(text)],
            source_info: dummy_source_info(),
        })
    }

    /// Construct a Callout CustomNode. Passing `None` for `title` leaves
    /// the title slot unset (= user supplied no `## Title` header).
    ///
    /// `collapse=Some(true)` models the user writing `collapse="true"`
    /// (starts collapsed); `Some(false)` models `collapse="false"`
    /// (collapsible but starts expanded); `None` means no `collapse`
    /// attribute at all (not collapsible). This mirrors what
    /// `CalloutTransform` writes into `plain_data` for a real qmd
    /// callout.
    fn callout_node(
        callout_type: &str,
        appearance: Option<&str>,
        icon: Option<bool>,
        collapse: Option<bool>,
        title: Option<Vec<Inline>>,
        content: Vec<Block>,
    ) -> CustomNode {
        let mut data = serde_json::Map::new();
        data.insert("type".into(), json!(callout_type));
        if let Some(a) = appearance {
            data.insert("appearance".into(), json!(a));
        }
        if let Some(i) = icon {
            data.insert("icon".into(), json!(i));
        }
        if let Some(starts_collapsed) = collapse {
            data.insert("collapse".into(), json!(true));
            data.insert("collapse_starts_collapsed".into(), json!(starts_collapsed));
        }
        let mut custom = CustomNode::new("Callout", empty_attr(), dummy_source_info());
        custom.plain_data = Value::Object(data);
        if let Some(t) = title {
            custom.set_slot("title", Slot::Inlines(t));
        }
        custom.set_slot("content", Slot::Blocks(content));
        custom
    }

    fn outer_classes(div: &Div) -> Vec<String> {
        div.attr.1.clone()
    }

    fn assert_has_class(classes: &[String], expected: &str) {
        assert!(
            classes.iter().any(|c| c == expected),
            "expected class `{}` to be present; got {:?}",
            expected,
            classes
        );
    }

    fn assert_no_class(classes: &[String], unexpected: &str) {
        assert!(
            classes.iter().all(|c| c != unexpected),
            "expected class `{}` to be absent; got {:?}",
            unexpected,
            classes
        );
    }

    /// Walk the resolved Div tree and return true if any descendant Div
    /// (including the root) carries `class`.
    fn contains_class_anywhere(div: &Div, class: &str) -> bool {
        if div.attr.1.iter().any(|c| c == class) {
            return true;
        }
        for block in &div.content {
            if let Block::Div(d) = block
                && contains_class_anywhere(d, class)
            {
                return true;
            }
        }
        false
    }

    /// Pull the user-visible title text out of a titled-path resolved
    /// Div. Returns None for untitled callouts.
    fn extract_title_text(resolved: &Div) -> Option<String> {
        let header = match resolved.content.first()? {
            Block::Div(d) if d.attr.1.iter().any(|c| c == "callout-header") => d,
            _ => return None,
        };
        for block in &header.content {
            if let Block::Div(d) = block
                && d.attr.1.iter().any(|c| c == "callout-title-container")
                && let Some(Block::Plain(p)) = d.content.first()
            {
                let mut text = String::new();
                for inline in &p.content {
                    if let Inline::Str(s) = inline {
                        text.push_str(&s.text);
                    }
                }
                return Some(text);
            }
        }
        None
    }

    #[tokio::test]
    async fn test_canonical_default_with_user_title() {
        let mut node = callout_node(
            "warning",
            Some("default"),
            None,
            None,
            Some(vec![str_inline("Watch Out")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let classes = outer_classes(&resolved);
        assert_has_class(&classes, "callout");
        assert_has_class(&classes, "callout-style-default");
        assert_has_class(&classes, "callout-warning");
        assert_has_class(&classes, "callout-titled");
        assert_no_class(&classes, "no-icon");
        assert_no_class(&classes, "callout-empty-content");
        assert_no_class(&classes, "callout-appearance-default");
        assert_no_class(&classes, "callout-appearance-simple");
    }

    #[tokio::test]
    async fn test_canonical_default_no_title_injects_default() {
        let mut node = callout_node("tip", Some("default"), None, None, None, vec![para("Body")]);
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let classes = outer_classes(&resolved);
        assert_has_class(&classes, "callout-style-default");
        assert_has_class(&classes, "callout-titled");
        assert_eq!(
            extract_title_text(&resolved).as_deref(),
            Some("Tip"),
            "appearance=default with no user title should inject the type's display name"
        );
    }

    #[tokio::test]
    async fn test_canonical_simple_no_title_stays_untitled() {
        let mut node = callout_node("note", Some("simple"), None, None, None, vec![para("Body")]);
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let classes = outer_classes(&resolved);
        assert_has_class(&classes, "callout-style-simple");
        assert_no_class(&classes, "callout-titled");

        // Untitled path: outer has a single child, the body Div with
        // classes `callout-body d-flex` containing the icon container
        // and then the body-container.
        assert_eq!(
            resolved.content.len(),
            1,
            "untitled callout should have a single body child, no header div"
        );
        let body = match &resolved.content[0] {
            Block::Div(d) => d,
            other => panic!("expected body Div, got {:?}", other),
        };
        let body_classes = outer_classes(body);
        assert_has_class(&body_classes, "callout-body");
        assert_has_class(&body_classes, "d-flex");
        assert_no_class(&body_classes, "callout-header");

        // First child = icon container.
        let icon = match &body.content[0] {
            Block::Div(d) => d,
            other => panic!("expected icon container Div, got {:?}", other),
        };
        assert_has_class(&outer_classes(icon), "callout-icon-container");

        // Second child = body-container (NOT also `callout-body`).
        let container = match &body.content[1] {
            Block::Div(d) => d,
            other => panic!("expected body-container Div, got {:?}", other),
        };
        let container_classes = outer_classes(container);
        assert_has_class(&container_classes, "callout-body-container");
        assert_no_class(&container_classes, "callout-body");
    }

    #[tokio::test]
    async fn test_canonical_simple_with_user_title() {
        let mut node = callout_node(
            "important",
            Some("simple"),
            None,
            None,
            Some(vec![str_inline("Please Read")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let classes = outer_classes(&resolved);
        assert_has_class(&classes, "callout-style-simple");
        assert_has_class(&classes, "callout-titled");
        let header = match &resolved.content[0] {
            Block::Div(d) => d,
            other => panic!("expected header Div, got {:?}", other),
        };
        assert_has_class(&outer_classes(header), "callout-header");
    }

    #[tokio::test]
    async fn test_canonical_minimal_normalizes_to_simple_no_icon() {
        let mut node = callout_node(
            "caution",
            Some("minimal"),
            None,
            None,
            None,
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let classes = outer_classes(&resolved);
        assert_has_class(&classes, "callout-style-simple");
        assert_no_class(&classes, "callout-style-minimal");
        assert_has_class(&classes, "no-icon");
        // Q1-parity: minimal normalizes to no-icon, which still
        // emits the icon container but adds `no-icon` to the inner
        // `<i>` element (CSS hides it). See
        // `test_canonical_icon_false_marks_i_element_no_icon`.
        assert!(
            contains_class_anywhere(&resolved, "callout-icon-container"),
            "minimal appearance (= simple + no-icon) still emits the icon \
             container; CSS hides it via .callout.no-icon"
        );
    }

    /// TS Quarto parity (`callouts.lua:254-262`): even with
    /// `icon=false`, the `.callout-icon-container` div is STILL
    /// emitted; the inner `<i>` carries the additional `no-icon`
    /// class. CSS hides the icon visually via `.callout.no-icon`.
    /// Q1-parity matters because downstream tooling that walks
    /// `.callout-icon-container` would see different counts under
    /// the two schemes.
    #[tokio::test]
    async fn test_canonical_icon_false_emits_no_icon() {
        let mut node = callout_node(
            "warning",
            Some("default"),
            Some(false),
            None,
            Some(vec![str_inline("Heads Up")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        assert_has_class(&outer_classes(&resolved), "no-icon");
        assert!(
            contains_class_anywhere(&resolved, "callout-icon-container"),
            "icon=false must still emit the icon container (Q1-parity); \
             CSS hides it via .callout.no-icon. got: outer classes {:?}",
            outer_classes(&resolved)
        );
    }

    /// When `icon=false`, the inner `<i>` element gets `no-icon`
    /// as a co-class alongside `callout-icon`. Mirrors
    /// `callouts.lua:261` where `noicon = " no-icon"` is appended
    /// to the icon's class attribute.
    #[tokio::test]
    async fn test_canonical_icon_false_marks_i_element_no_icon() {
        let mut node = callout_node(
            "warning",
            Some("default"),
            Some(false),
            None,
            Some(vec![str_inline("Heads Up")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let raw_icon_html = collect_raw_html(&resolved);
        assert!(
            raw_icon_html.contains("callout-icon no-icon"),
            "icon=false must emit <i class=\"callout-icon no-icon\">; \
             got raw inline HTML: {:?}",
            raw_icon_html
        );
    }

    /// When `icon=true`, the inner `<i>` should NOT carry `no-icon`.
    #[tokio::test]
    async fn test_canonical_icon_true_emits_i_without_no_icon() {
        let mut node = callout_node(
            "warning",
            Some("default"),
            Some(true),
            None,
            Some(vec![str_inline("Heads Up")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let raw_icon_html = collect_raw_html(&resolved);
        assert!(
            raw_icon_html.contains("callout-icon"),
            "icon=true must still emit the <i class=\"callout-icon\"> element"
        );
        assert!(
            !raw_icon_html.contains("no-icon"),
            "icon=true must NOT add the no-icon class to <i>; got: {:?}",
            raw_icon_html
        );
    }

    /// Helper for the icon tests: walk all `RawInline` blocks in
    /// the resolved Div and concatenate their text. The `<i>` for
    /// the icon is emitted as a `RawInline` so this captures it.
    fn collect_raw_html(div: &Div) -> String {
        let mut out = String::new();
        collect_raw_html_into(div, &mut out);
        out
    }
    fn collect_raw_html_into(div: &Div, out: &mut String) {
        for block in &div.content {
            match block {
                Block::Div(d) => collect_raw_html_into(d, out),
                Block::Plain(p) => {
                    for inline in &p.content {
                        if let Inline::RawInline(r) = inline {
                            out.push_str(&r.text);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    #[tokio::test]
    async fn test_canonical_empty_content_class() {
        let mut node = callout_node(
            "note",
            Some("default"),
            None,
            None,
            Some(vec![str_inline("Heads Up")]),
            vec![],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        assert_has_class(&outer_classes(&resolved), "callout-empty-content");
    }

    #[tokio::test]
    async fn test_canonical_titled_header_has_utility_classes() {
        let mut node = callout_node(
            "tip",
            Some("default"),
            None,
            None,
            Some(vec![str_inline("Title")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let header = match &resolved.content[0] {
            Block::Div(d) => d,
            other => panic!("expected header Div, got {:?}", other),
        };
        let header_classes = outer_classes(header);
        assert_has_class(&header_classes, "callout-header");
        assert_has_class(&header_classes, "d-flex");
        assert_has_class(&header_classes, "align-content-center");
    }

    #[tokio::test]
    async fn test_canonical_collapse_true_emits_wrapper() {
        let mut node = callout_node(
            "note",
            Some("default"),
            None,
            Some(true),
            Some(vec![str_inline("T")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        // Expected structure: outer > [header, collapse-wrapper];
        // collapse-wrapper > body.
        assert_eq!(
            resolved.content.len(),
            2,
            "outer should have header + collapse wrapper as siblings"
        );
        let header = match &resolved.content[0] {
            Block::Div(d) => d,
            other => panic!("expected header Div, got {:?}", other),
        };
        let header_classes = outer_classes(header);
        assert_has_class(&header_classes, "callout-header");
        assert_has_class(&header_classes, "collapsed");
        let header_attrs = &header.attr.2;
        assert_eq!(
            header_attrs.get("aria-expanded").map(String::as_str),
            Some("false"),
            "collapsed callout header must have aria-expanded=\"false\""
        );
        let collapse = match &resolved.content[1] {
            Block::Div(d) => d,
            other => panic!("expected collapse wrapper Div, got {:?}", other),
        };
        let collapse_classes = outer_classes(collapse);
        assert_has_class(&collapse_classes, "callout-collapse");
        assert_has_class(&collapse_classes, "collapse");
        assert_no_class(&collapse_classes, "show");
        // Q1-parity id naming (callouts.lua:281-317): wrapper's id
        // is `callout-N` (the bare counter); its `callout-N-contents`
        // class is what `bs-target` references via the class
        // selector. aria-controls points at the id.
        assert_eq!(
            collapse.attr.0, "callout-1",
            "collapse wrapper id must be the clean `callout-N` (no -contents suffix)"
        );
        assert_has_class(&collapse_classes, "callout-1-contents");
        assert_eq!(
            header_attrs.get("bs-target").map(String::as_str),
            Some(".callout-1-contents"),
            "bs-target uses the `.callout-N-contents` class selector"
        );
    }

    #[tokio::test]
    async fn test_canonical_collapse_false_emits_show_class() {
        let mut node = callout_node(
            "note",
            Some("default"),
            None,
            Some(false),
            Some(vec![str_inline("T")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let header = match &resolved.content[0] {
            Block::Div(d) => d,
            other => panic!("expected header Div, got {:?}", other),
        };
        let header_attrs = &header.attr.2;
        assert_eq!(
            header_attrs.get("aria-expanded").map(String::as_str),
            Some("true"),
            "open collapse callout must have aria-expanded=\"true\""
        );
        assert_no_class(&outer_classes(header), "collapsed");
        let collapse = match &resolved.content[1] {
            Block::Div(d) => d,
            other => panic!("expected collapse wrapper Div, got {:?}", other),
        };
        let collapse_classes = outer_classes(collapse);
        assert_has_class(&collapse_classes, "callout-collapse");
        assert_has_class(&collapse_classes, "collapse");
        assert_has_class(&collapse_classes, "show");
    }

    /// Render a one-callout document for `format` and return the
    /// resolved callout, so the tests see the choice `transform` makes
    /// from the format and metadata.
    async fn resolve_collapsed_for(format: Format, meta: ConfigValue) -> Div {
        let node = callout_node(
            "tip",
            Some("default"),
            None,
            Some(true),
            Some(vec![str_inline("Hint")]),
            vec![para("Body")],
        );
        let mut ast = Pandoc {
            meta,
            blocks: vec![Block::Custom(Box::new(node))],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        CalloutResolveTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        match ast.blocks.remove(0) {
            Block::Div(div) => *div,
            other => panic!("expected callout Div, got {:?}", other),
        }
    }

    /// GH #1793: the toggle is a real `<button>`, so a keyboard can reach
    /// and activate it, and it is named after the callout's title.
    #[tokio::test]
    async fn test_collapsible_toggle_is_a_button_named_by_the_title() {
        let resolved = resolve_collapsed_for(Format::html(), ConfigValue::default()).await;
        let html = collect_raw_html(&resolved);
        let start = html.find("<button").expect("toggle should be a <button>");
        let button = &html[start..start + html[start..].find('>').unwrap()];
        for attr in [
            "type=\"button\"",
            "data-bs-toggle=\"collapse\"",
            "data-bs-target=\".callout-1-contents\"",
            "aria-controls=\"callout-1\"",
            "aria-expanded=\"false\"",
            "aria-labelledby=\"callout-1-title\"",
        ] {
            assert!(button.contains(attr), "missing {attr} in {button}");
        }

        let Block::Div(header) = &resolved.content[0] else {
            panic!("expected header Div");
        };
        // The header stays a mouse target, but the button is the control.
        assert!(header.attr.2.contains_key("bs-toggle"));
        assert!(!header.attr.2.contains_key("aria-label"));
        assert!(!header.attr.2.contains_key("aria-controls"));
        let title_id = header.content.iter().find_map(|b| match b {
            Block::Div(d) if d.attr.1.iter().any(|c| c == "callout-title-container") => {
                Some(d.attr.0.as_str())
            }
            _ => None,
        });
        assert_eq!(title_id, Some("callout-1-title"));
    }

    /// Without Bootstrap's JS nothing would answer the button, so it
    /// would only be a dead tab stop.
    #[tokio::test]
    async fn test_no_toggle_button_without_bootstrap_js() {
        let entry = |key: &str, value: ConfigValue| {
            ConfigValue::new_map(
                vec![ConfigMapEntry {
                    key: key.to_string(),
                    key_source: dummy_source_info(),
                    value,
                }],
                dummy_source_info(),
            )
        };
        let minimal = entry("minimal", ConfigValue::new_bool(true, dummy_source_info()));
        let no_theme = entry(
            "theme",
            ConfigValue::new_string("none", dummy_source_info()),
        );
        for (format, meta) in [
            (
                Format::from_format_string("revealjs").unwrap(),
                ConfigValue::default(),
            ),
            (Format::html(), minimal),
            (Format::html(), no_theme),
        ] {
            let html = collect_raw_html(&resolve_collapsed_for(format, meta).await);
            assert!(html.contains("callout-btn-toggle"));
            assert!(!html.contains("<button"), "got: {html}");
        }
    }

    #[tokio::test]
    async fn test_canonical_no_legacy_appearance_class() {
        for appearance in &["default", "simple"] {
            let mut node = callout_node(
                "note",
                Some(appearance),
                None,
                None,
                Some(vec![str_inline("T")]),
                vec![para("Body")],
            );
            let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
            let classes = outer_classes(&resolved);
            assert_no_class(&classes, "callout-appearance-default");
            assert_no_class(&classes, "callout-appearance-simple");
            assert_no_class(&classes, "callout-appearance-minimal");
        }
    }

    #[tokio::test]
    async fn test_canonical_user_id_preserved() {
        let mut node = callout_node(
            "tip",
            Some("default"),
            None,
            None,
            Some(vec![str_inline("T")]),
            vec![para("Body")],
        );
        node.attr.0 = "mywarn".to_string();
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        assert_eq!(
            resolved.attr.0, "mywarn",
            "user-supplied id must survive resolution"
        );
    }

    #[tokio::test]
    async fn test_canonical_all_types_emit_type_class() {
        for t in &["note", "warning", "tip", "important", "caution"] {
            let mut node = callout_node(
                t,
                Some("default"),
                None,
                None,
                Some(vec![str_inline("T")]),
                vec![para("Body")],
            );
            let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
            assert_has_class(&outer_classes(&resolved), &format!("callout-{}", t));
        }
    }

    /// TS Quarto (`callouts.lua:271-275`) prepends a `<span
    /// class="screen-reader-only">{DisplayName}</span>` to the title
    /// inlines of titled callouts that aren't crossref-eligible.
    /// Without it, screen readers only hear the visible title and
    /// miss the callout type ("Note", "Warning", …). Q1 parity →
    /// accessibility.
    #[tokio::test]
    async fn test_canonical_titled_user_title_gets_screen_reader_span() {
        let mut node = callout_node(
            "warning",
            Some("default"),
            None,
            None,
            Some(vec![str_inline("Watch Out")]),
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let header = match &resolved.content[0] {
            Block::Div(d) => d,
            other => panic!("expected header Div, got {:?}", other),
        };
        let title_container = header
            .content
            .iter()
            .find_map(|b| match b {
                Block::Div(d) if d.attr.1.iter().any(|c| c == "callout-title-container") => Some(d),
                _ => None,
            })
            .expect("title-container Div");
        let title_inlines = match &title_container.content[0] {
            Block::Plain(p) => &p.content,
            other => panic!("expected Plain inside title-container, got {:?}", other),
        };
        // First inline must be a Span with class `screen-reader-only`
        // containing the type's display name ("Warning"). The user's
        // "Watch Out" text follows it.
        let sr_span = match title_inlines.first() {
            Some(Inline::Span(s)) => s,
            other => panic!(
                "expected leading screen-reader Span; got {:?}; full inlines: {:?}",
                other, title_inlines
            ),
        };
        assert!(
            sr_span.attr.1.iter().any(|c| c == "screen-reader-only"),
            "Span at start of title must carry `screen-reader-only` class; got {:?}",
            sr_span.attr.1
        );
        let sr_text: String = sr_span
            .content
            .iter()
            .filter_map(|i| match i {
                Inline::Str(s) => Some(s.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            sr_text, "Warning",
            "screen-reader span must contain the type's display name"
        );
    }

    /// Default-injected titles ARE the display name, so the
    /// screen-reader span would duplicate it. TS Quarto suppresses
    /// the span in this case (`callouts.lua:226`).
    #[tokio::test]
    async fn test_canonical_default_injected_title_skips_screen_reader_span() {
        let mut node = callout_node(
            "tip",
            Some("default"),
            None,
            None,
            None, // no user title → default-inject "Tip"
            vec![para("Body")],
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let header = match &resolved.content[0] {
            Block::Div(d) => d,
            _ => panic!("expected header Div"),
        };
        let title_container = header
            .content
            .iter()
            .find_map(|b| match b {
                Block::Div(d) if d.attr.1.iter().any(|c| c == "callout-title-container") => Some(d),
                _ => None,
            })
            .unwrap();
        let title_inlines = match &title_container.content[0] {
            Block::Plain(p) => &p.content,
            _ => panic!(),
        };
        for inline in title_inlines {
            if let Inline::Span(s) = inline
                && s.attr.1.iter().any(|c| c == "screen-reader-only")
            {
                panic!(
                    "default-injected title must not carry a screen-reader span; got {:?}",
                    title_inlines
                );
            }
        }
    }

    /// Crossref-eligible callouts already carry a crossref-rendered
    /// prefix in their title (e.g. "Tip 1: ..."), which announces
    /// the type to screen readers. TS Quarto suppresses the
    /// screen-reader span in that case (`callouts.lua:194-197`).
    /// Detected by the presence of `ref_type` in `plain_data`
    /// (written by `CalloutTransform` at `callout.rs:236-241`).
    #[tokio::test]
    async fn test_canonical_crossref_callout_skips_screen_reader_span() {
        let mut node = callout_node(
            "tip",
            Some("default"),
            None,
            None,
            Some(vec![str_inline("Custom Title")]),
            vec![para("Body")],
        );
        if let Value::Object(ref mut obj) = node.plain_data {
            obj.insert("ref_type".into(), json!("tip"));
            obj.insert("kind".into(), json!("Tip"));
            obj.insert("identifier".into(), json!("tip-foo"));
        }
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        let header = match &resolved.content[0] {
            Block::Div(d) => d,
            _ => panic!("expected header Div"),
        };
        let title_container = header
            .content
            .iter()
            .find_map(|b| match b {
                Block::Div(d) if d.attr.1.iter().any(|c| c == "callout-title-container") => Some(d),
                _ => None,
            })
            .unwrap();
        let title_inlines = match &title_container.content[0] {
            Block::Plain(p) => &p.content,
            _ => panic!(),
        };
        for inline in title_inlines {
            if let Inline::Span(s) = inline
                && s.attr.1.iter().any(|c| c == "screen-reader-only")
            {
                panic!(
                    "crossref-eligible callouts must not carry a screen-reader span (the \
                     crossref prefix announces the type); got {:?}",
                    title_inlines
                );
            }
        }
    }

    // --- Crossref title prefix (GH #1020, bd-h14a4m83) -------------------
    //
    // Q1's `decorate_callout_title_with_crossref` (`callouts.lua:26-56`)
    // prepends "{Kind} {n}" (untitled) or "{Kind} {n}: " (titled) to the
    // title of every crossref-eligible callout, whatever its appearance.

    /// A callout node carrying the crossref triple plus the
    /// `plain_data.order` that `CrossrefIndexTransform` writes.
    fn crossref_callout_node(
        callout_type: &str,
        ref_type: &str,
        kind: &str,
        appearance: Option<&str>,
        title: Option<Vec<Inline>>,
        order: Option<u32>,
    ) -> CustomNode {
        let mut node = callout_node(
            callout_type,
            appearance,
            None,
            None,
            title,
            vec![para("Body")],
        );
        let id = format!("{ref_type}-x");
        node.attr.0 = id.clone();
        if let Value::Object(ref mut obj) = node.plain_data {
            obj.insert("ref_type".into(), json!(ref_type));
            obj.insert("kind".into(), json!(kind));
            obj.insert("identifier".into(), json!(id));
            if let Some(n) = order {
                obj.insert("order".into(), json!({ "section": [], "order": n }));
            }
        }
        node
    }

    #[tokio::test]
    async fn test_crossref_untitled_default_gets_numbered_title() {
        let mut node = crossref_callout_node("note", "nte", "Note", None, None, Some(1));
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        assert_eq!(
            extract_title_text(&resolved).as_deref(),
            Some("Note\u{a0}1")
        );
    }

    #[tokio::test]
    async fn test_crossref_titled_gets_prefix_and_delimiter() {
        let mut node = crossref_callout_node(
            "warning",
            "wrn",
            "Warning",
            Some("default"),
            Some(vec![str_inline("Careful")]),
            Some(2),
        );
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        assert_eq!(
            extract_title_text(&resolved).as_deref(),
            Some("Warning\u{a0}2: Careful")
        );
    }

    /// Q1 decorates the title before the appearance check, so an untitled
    /// `simple` crossref callout is titled ("Tip 1") rather than untitled.
    #[tokio::test]
    async fn test_crossref_untitled_simple_becomes_titled() {
        let mut node = crossref_callout_node("tip", "tip", "Tip", Some("simple"), None, Some(1));
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        assert_has_class(&outer_classes(&resolved), "callout-titled");
        assert_eq!(extract_title_text(&resolved).as_deref(), Some("Tip\u{a0}1"));
    }

    /// Book chapters number crossref targets `{chapter}.{n}`, the same as
    /// the reference text (`format_crossref_number`).
    #[tokio::test]
    async fn test_crossref_title_uses_chapter_seed() {
        let mut node = crossref_callout_node("note", "nte", "Note", None, None, Some(3));
        let seed = crate::render::ChapterSeed {
            chapter_number: 2,
            is_appendix: false,
        };
        let resolved = resolve_callout(&mut node, &mut 1, None, false, Some(&seed));
        assert_eq!(
            extract_title_text(&resolved).as_deref(),
            Some("Note\u{a0}2.3")
        );
    }

    /// Chapters mode without a seed: the callout title shows the live
    /// chapter from the entry's section path, like the reference text.
    #[tokio::test]
    async fn test_crossref_title_uses_live_chapter_in_chapters_mode() {
        let mut node = crossref_callout_node("note", "nte", "Note", None, None, Some(1));
        node.plain_data["order"]["section"] = serde_json::json!([2]);
        let resolved = resolve_callout(&mut node, &mut 1, None, true, None);
        assert_eq!(
            extract_title_text(&resolved).as_deref(),
            Some("Note\u{a0}2.1")
        );
    }

    /// Without an `order` (the indexer skipped the target, e.g. a
    /// duplicate id) there is no number to show; keep the plain
    /// default title rather than inventing one.
    #[tokio::test]
    async fn test_crossref_without_order_keeps_default_title() {
        let mut node = crossref_callout_node("note", "nte", "Note", None, None, None);
        let resolved = resolve_callout(&mut node, &mut 1, None, false, None);
        assert_eq!(extract_title_text(&resolved).as_deref(), Some("Note"));
    }
}
