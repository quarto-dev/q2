/*
 * transforms/mod.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Essential AST transforms for the render pipeline.
 */

//! Essential AST transforms for the render pipeline.
//!
//! This module contains the core transforms used in the Quarto render pipeline:
//!
//! - [`AppendixStructureTransform`] - Consolidates appendix content into single container
//! - [`CalloutTransform`] - Converts callout Divs to CustomNodes
//! - [`CalloutResolveTransform`] - Resolves Callout CustomNodes to standard Div structure
//! - [`ComponentsResolveTransform`] - Binds `components:` declarations to elements and ships the client runtime
//! - [`EditorialMarksOoxmlTransform`] - Renders editorial marks to Word and PowerPoint (docx, pptx)
//! - [`EditorialMarksTypstTransform`] - Renders editorial marks as calls to Typst template functions
//! - [`FooterGenerateTransform`] - Resolves `page-footer:` YAML into `navigation.footer`
//! - [`FooterRenderTransform`] - Renders `navigation.footer` to HTML
//! - [`AnnouncementGenerateTransform`] - Resolves `website.announcement` into `navigation.announcement`
//! - [`AnnouncementRenderTransform`] - Renders `navigation.announcement` to HTML
//! - [`FootnotesTransform`] - Resolves footnote refs/defs into native `Inline::Note`s
//! - [`FootnotesResolveTransform`] - Resolves `Inline::Note`s into HTML footnote chrome
//! - [`MetadataNormalizeTransform`] - Normalizes document metadata (adds pagetitle, etc.)
//! - [`NavbarGenerateTransform`] - Resolves `navbar:` YAML into `navigation.navbar`
//! - [`NavbarRenderTransform`] - Renders `navigation.navbar` to HTML
//! - [`LinkResourceDiscoveryTransform`] - Publishes local files that Markdown links point at
//! - [`ResourceCollectorTransform`] - Collects resource dependencies (images, etc.)
//! - [`SectionizeTransform`] - Wraps headers in section Divs (analogous to Pandoc's --section-divs)
//! - [`ShortcodeResolveTransform`] - Resolves shortcodes to their content
//! - [`TitleBlockTransform`] - Adds title header from metadata if not present
//! - [`TocGenerateTransform`] - Generates TOC from document headings
//! - [`TocRenderTransform`] - Renders TOC metadata to HTML
//!
//! These transforms implement [`AstTransform`](crate::transform::AstTransform) and
//! can be added to a [`TransformPipeline`](crate::transform::TransformPipeline).

/// `RawBlock` format tag [`FootnotesTransform`] uses to mark the first block
/// of a resolved named-reference `Inline::Note`'s content with the original
/// `[^id]` string, so [`FootnotesResolveTransform`] can dedupe repeated
/// references to the same id into one shared footnote entry — matching the
/// pre-split transform's `resolve_reference` dedup — without a
/// `RenderContext` sideband: the id rides inside the `Inline::Note` AST node
/// itself, the one thing the two halves are allowed to communicate through.
///
/// Not a real pandoc writer format, so any writer that doesn't recognize it
/// (every one, by construction) drops it silently — the same convention
/// `ExampleEmbedRenderTransform`'s `RawBlock("html", ...)` iframe relies on
/// for non-HTML profiles (see `claude-notes/designs/pandoc-hybrid-architecture.md`
/// line ~588). Under `Pandoc(_)` profiles, where `FootnotesResolveTransform`
/// never runs to strip it, this RawBlock survives into the `Note`'s content
/// fed to pandoc's own writer and is silently dropped there — the visible
/// docx/pptx output is unaffected; only inline `^[...]` notes (which carry no
/// id and are never deduped) skip this marker entirely.
pub(crate) const FOOTNOTE_REF_ID_MARKER_FORMAT: &str = "quarto-internal-footnote-ref-id";

mod about_page_diagnostics;
mod anchor_sections;
mod announcement_generate;
mod announcement_render;
pub(crate) mod appendix;
mod attribution_generate;
mod attribution_render;
mod attribution_viewer;
mod authors_normalize;
mod book_chapter_title;
mod book_cover_image;
mod book_page_meta;
mod brace_diagram_cell_diagnostics;
mod breadcrumbs_render;
mod callout;
mod callout_resolve;
mod categories_sidebar;
mod cell_renderings;
mod code_annotations;
mod code_block_generate;
mod code_block_render;
mod code_tools;
mod components_resolve;
mod conditional_content;
mod config;
mod config_markdown;
pub(crate) mod cross_chapter_crossref_resolve;
mod crossref_index;
pub(crate) mod crossref_render;
pub(crate) mod crossref_resolve;
pub(crate) mod date_normalize;
mod docx_heading_numbers;
mod draft_alert;
mod editorial_marks_ooxml;
mod editorial_marks_typst;
mod equation_label;
mod example_embed;
mod float_ref_target;
mod footer_generate;
mod footer_render;
mod footnotes;
mod footnotes_resolve;
mod format_css;
mod graphviz;
mod heading_id;
mod layout_panel;
mod lightbox;
mod link_external;
mod link_resource_discovery;
mod link_rewrite;
pub(crate) mod listing_generate;
mod listing_render;
pub mod llms;
mod mermaid;
mod metadata_normalize;
mod navbar_generate;
mod navbar_render;
pub(crate) mod navigation_active;
mod navigation_drafts;
mod navigation_enrich;
pub(crate) mod navigation_href;
mod page_nav_generate;
mod page_nav_render;
mod panel_tabset;
mod panel_tabset_resolve;
mod proof;
mod reference_link_diagnostics;
mod repo_actions_render;
mod resource_collector;
mod responsive_image;
// Shared mutable walk over body images (bd-3qych45b), used by
// `image_alt_normalize`, `responsive_image`, `hephaestus`, and the Pandoc
// cut's `pandoc_filters::image_alt_encode`.
pub(crate) mod image_walk;
// `width=60%` → `style`, `750px` → `750` on HTML images
// (bd-html-image-dims-t5ogxjxd).
mod image_dimensions;
// `fig-alt` / `alt` → the image's alt inlines (bd-ykjwiqcc, GH #877).
pub(crate) mod image_alt_normalize;
// hephaestus `.hep` → SVG (bd-3qych45b). Native-only: the crate links
// hephaestus's SVG backend, which the WASM preview replaces with the
// npm `hephaestus-svg-wasm` client — see the module docs.
#[cfg(not(target_arch = "wasm32"))]
mod hephaestus;
mod html_columns;
mod secondary_nav_render;
// Fixed-header JS shipping (bd-ersobfbt). Native-only: the preview
// excludes ApplyTemplateStage (no <script> emission) and injects the
// same vendored files itself in entry.tsx — see the module docs.
#[cfg(not(target_arch = "wasm32"))]
mod quarto_nav_js;
mod search_ui;
mod sectionize;
mod shortcode_resolve;
mod shortcode_text;
pub(crate) mod sidebar_auto;
mod sidebar_generate;
mod sidebar_render;
mod table_bootstrap_class;
mod theorem;
mod title_banner;
pub(crate) mod title_block;
mod toc_generate;
mod toc_js;
mod toc_location;
mod toc_render;
pub(crate) use toc_render::{html_escape, render_toc_label, strip_links_and_notes};
mod website_bootstrap_icons;
mod website_canonical_url;
mod website_favicon;
mod website_social_meta;
mod website_title_prefix;

pub use about_page_diagnostics::AboutPageDiagnosticsTransform;
pub use anchor_sections::AnchorSectionsTransform;
pub use announcement_generate::AnnouncementGenerateTransform;
pub use announcement_render::AnnouncementRenderTransform;
pub use appendix::AppendixStructureTransform;
pub use attribution_generate::AttributionGenerateTransform;
pub use attribution_render::AttributionRenderTransform;
pub(crate) use attribution_render::query_attribution;
pub use attribution_viewer::AttributionViewerTransform;
pub use authors_normalize::{AuthorsNormalizeTransform, normalize_authors_meta};
pub use book_chapter_title::{BookChapterTitleTransform, LiftedChapterTitle};
pub use book_cover_image::BookCoverImageTransform;
pub use book_page_meta::{BookHomeMetaTransform, BookPageMetaTransform};
pub use brace_diagram_cell_diagnostics::BraceDiagramCellDiagnosticsTransform;
pub use breadcrumbs_render::BreadcrumbsRenderTransform;
pub use callout::CalloutTransform;
pub use callout_resolve::CalloutResolveTransform;
pub use categories_sidebar::CategoriesSidebarTransform;
pub use cell_renderings::CellRenderingsTransform;
pub use code_block_generate::{
    CodeBlockDecoration, CodeBlockDecorationKey, CodeBlockGenerateTransform, CopyMode, FoldMode,
    resolve_default_copy_mode,
};
pub use code_block_render::CodeBlockRenderTransform;
pub use components_resolve::ComponentsResolveTransform;
pub use conditional_content::ConditionalContentTransform;
pub use config::{
    AppendixStyle, HEADER_CONTENT_KEYS, ReferenceLocation, TitleBlockStyle, is_feature_disabled,
    page_has_header, page_has_navbar, resolve_website_bool,
};
pub use config_markdown::{ConfigMarkdownTransform, apply_markdown_config_paths};
pub use crossref_index::CrossrefIndexTransform;
pub use crossref_render::CrossrefRenderTransform;
pub use crossref_resolve::CrossrefResolveTransform;
pub use date_normalize::normalize_dates;
pub use docx_heading_numbers::DocxHeadingNumbersTransform;
pub use draft_alert::DraftAlertTransform;
pub use editorial_marks_ooxml::EditorialMarksOoxmlTransform;
pub use editorial_marks_typst::EditorialMarksTypstTransform;
pub use equation_label::EquationLabelTransform;
pub use example_embed::{ExampleEmbedRenderTransform, ExampleEmbedTransform};
pub use float_ref_target::FloatRefTargetSugarTransform;
pub use footer_generate::FooterGenerateTransform;
pub use footer_render::FooterRenderTransform;
pub use footnotes::FootnotesTransform;
pub use footnotes_resolve::FootnotesResolveTransform;
pub use format_css::FormatCssTransform;
pub(crate) use format_css::user_css_urls;
pub(crate) use graphviz::LAYOUT_ENGINES as GRAPHVIZ_LAYOUT_ENGINES;
pub use graphviz::{GRAPHVIZ_VERSION, GraphvizRenderTransform, VIZ_VERSION};
pub use heading_id::{HeadingIdTransform, rederive_stale_heading_ids};
#[cfg(not(target_arch = "wasm32"))]
pub use hephaestus::HephaestusRenderTransform;
pub use html_columns::HtmlColumnsTransform;
pub use image_alt_normalize::ImageAltNormalizeTransform;
pub use layout_panel::LayoutPanelTransform;
pub use lightbox::LightboxTransform;
// Only `hephaestus-render` (native-only, see above) calls it.
pub use image_dimensions::ImageDimensionsTransform;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use lightbox::sync_lightbox_hrefs;
pub use link_external::LinkExternalTransform;
pub use link_resource_discovery::{LinkResourceDiscoveryTransform, RESOURCE_DISCOVERY_KEY};
pub use link_rewrite::LinkRewriteTransform;
pub use listing_generate::ListingGenerateTransform;
pub use listing_render::ListingRenderTransform;
pub use llms::LlmsCaptureTransform;
pub use mermaid::{MERMAID_VERSION, MermaidRenderTransform};
pub use metadata_normalize::MetadataNormalizeTransform;
pub(crate) use metadata_normalize::{blocks_to_plain_text, inlines_to_plain_text};
pub use navbar_generate::NavbarGenerateTransform;
pub use navbar_render::NavbarRenderTransform;
pub use page_nav_generate::PageNavGenerateTransform;
pub use page_nav_render::PageNavRenderTransform;
pub use panel_tabset::PanelTabsetTransform;
pub use panel_tabset_resolve::PanelTabsetResolveTransform;
pub use proof::ProofSugarTransform;
#[cfg(not(target_arch = "wasm32"))]
pub use quarto_nav_js::QuartoNavJsTransform;
pub use reference_link_diagnostics::ReferenceLinkDiagnosticsTransform;
pub use repo_actions_render::RepoActionsRenderTransform;
pub use resource_collector::{ResourceCollectorTransform, collect_referenced_asset_urls};
pub use responsive_image::ResponsiveImageTransform;
pub use search_ui::SearchUiTransform;
pub use secondary_nav_render::SecondaryNavRenderTransform;
pub use sectionize::SectionizeTransform;
pub(crate) use shortcode_resolve::code_shortcode_opt_out;
pub use shortcode_resolve::{ShortcodeResolveTransform, extract_shortcode_paths};
pub(crate) use shortcode_text::{TextSegment, parse_text_shortcodes};
pub use sidebar_generate::SidebarGenerateTransform;
pub use sidebar_render::SidebarRenderTransform;
pub use table_bootstrap_class::{TableBootstrapClassTransform, TableFloatClassForwardTransform};
pub use theorem::TheoremSugarTransform;
pub use title_banner::TitleBannerTransform;
pub use title_block::TitleBlockTransform;
pub use toc_generate::TocGenerateTransform;
pub use toc_js::{TOC_COMPONENT_KEY, TOC_JS_KEY, TOC_JS_REL_PATH, TocJsTransform};
pub use toc_location::TocLocationTransform;
pub use toc_render::TocRenderTransform;
pub use website_bootstrap_icons::WebsiteBootstrapIconsTransform;
pub use website_canonical_url::WebsiteCanonicalUrlTransform;
pub use website_favicon::WebsiteFaviconTransform;
pub use website_social_meta::WebsiteSocialMetaTransform;
pub use website_title_prefix::WebsiteTitlePrefixTransform;

/// Whether `raw` is the `<pre>` that `mermaid-render` or `graphviz-render`
/// put in place of a diagram code block. Those transforms run before the
/// dashboard one, which must still treat the diagram as card content.
pub(crate) fn is_rendered_diagram(raw: &quarto_pandoc_types::block::RawBlock) -> bool {
    mermaid::is_mermaid_pre(raw) || graphviz::is_graphviz_pre(raw)
}

/// Append an HTML literal to the canonical `rendered.includes.<slot>`
/// list (`slot` is `"header"`, `"before-body"`, or `"after-body"`) —
/// the location populated by
/// [`IncludeResolveStage`](crate::stage::IncludeResolveStage) and read
/// by the HTML template (`$header-includes$` / `$include-after$`) and
/// the reveal scaffold
/// ([`render_revealjs_document`](crate::revealjs::render_revealjs_document)).
///
/// `sentinel` must be a substring embedded in `payload` (typically an
/// HTML comment); if any existing entry already contains it, the
/// append is skipped, making transform re-runs idempotent. Shared by
/// [`AttributionViewerTransform`] and [`MermaidRenderTransform`].
pub(crate) fn append_with_sentinel(
    meta: &mut quarto_pandoc_types::ConfigValue,
    slot: &str,
    sentinel: &str,
    payload: String,
) {
    use quarto_pandoc_types::ConfigValue;
    use quarto_pandoc_types::config_value::ConfigValueKind;

    if !matches!(&meta.value, ConfigValueKind::Map(_)) {
        return;
    }
    let source_info = meta.source_info.clone();

    if !meta.contains_path(&["rendered", "includes", slot]) {
        meta.insert_path(
            &["rendered", "includes", slot],
            ConfigValue::new_array(vec![], source_info.clone()),
        );
    }

    let Some(target) = meta.get_path_mut(&["rendered", "includes", slot]) else {
        return;
    };
    let ConfigValueKind::Array(items) = &mut target.value else {
        return;
    };
    if items
        .iter()
        .any(|item| item.as_str().is_some_and(|s| s.contains(sentinel)))
    {
        return;
    }
    items.push(ConfigValue::new_string(payload, source_info));
}
