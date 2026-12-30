/*
 * template.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Template integration for HTML rendering.
 */

//! Template integration for document rendering.
//!
//! This module provides the integration layer between the quarto-doctemplate
//! engine and the Quarto render pipeline. It handles:
//!
//! - Default HTML template for standalone documents
//! - Conversion of Pandoc metadata to template values
//! - Rendering documents through the template engine
//!
//! ## Architecture
//!
//! The template system uses dependency injection: the rendered body content
//! is passed as a template variable, allowing the template to control the
//! overall document structure while the HTML writer controls content rendering.

use std::path::Path;

use quarto_doctemplate::{
    ChainedResolver, MemoryResolver, PartialResolver, Template, TemplateContext, TemplateValue,
};
use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind};
use quarto_system_runtime::SystemRuntime;

use crate::Result;
use crate::format::{Format, is_minimal_html};

// =============================================================================
// Runtime Resolver
// =============================================================================

/// Resolver that loads partials via `SystemRuntime`, enabling WASM VFS access.
///
/// Unlike `FileSystemResolver` (which uses `std::fs`), this resolver goes
/// through the runtime abstraction layer, so it works in both native and
/// WASM contexts.
pub struct RuntimeResolver<'a> {
    runtime: &'a dyn SystemRuntime,
}

impl<'a> RuntimeResolver<'a> {
    /// Create a new resolver backed by the given runtime.
    pub fn new(runtime: &'a dyn SystemRuntime) -> Self {
        Self { runtime }
    }
}

impl PartialResolver for RuntimeResolver<'_> {
    fn get_partial(&self, name: &str, base_path: &Path) -> Option<String> {
        let partial_path = quarto_doctemplate::resolve_partial_path(name, base_path);
        self.runtime.file_read_string(&partial_path).ok()
    }
}

// =============================================================================
// Template Definitions
// =============================================================================

/// Minimal HTML5 template for `minimal: true` or `theme: none/pandoc` documents.
///
/// This template produces plain HTML without Bootstrap structure. It matches
/// TypeScript Quarto's output for `minimal: true`.
///
/// Template variables:
/// - `$pagetitle$` / `$title$` - document title
/// - `$body$` - rendered body content
/// - `$css$` - CSS stylesheets (external files)
/// - `$lang$` - document language
/// - `$header-includes$` - additional header content
/// - `$math$` - math-engine init markup (config block + loader script).
///   Populated by [`crate::stage::stages::MathJsStage`] when the
///   document contains math; rendered immediately before
///   `$for(scripts)$` so the inline config block lands BEFORE the
///   loader (what MathJax expects).
/// A stylesheet or script reference destined for the template's
/// `$css$` / `$scripts$` list: a URL plus optional extra tag
/// attributes (bd-0pic6 A3 — the light/dark theme sheets carry
/// `class` / `id` / `data-mode`).
///
/// An attribute-free resource renders as a plain
/// `TemplateValue::String`, preserving byte-identical output and
/// compatibility with custom templates that write `$css$` directly.
/// An attributed resource renders as a `TemplateValue::Map` with the
/// URL under the given key (`href` / `src`) and the pre-rendered
/// attribute string under `attribs`; the built-in templates branch on
/// `$if(css.href)$` / `$if(scripts.src)$`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedResource {
    pub url: String,
    pub attribs: Vec<(String, String)>,
}

impl LinkedResource {
    /// An attribute-free resource (today's plain `<link>`/`<script>`).
    pub fn plain(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            attribs: Vec::new(),
        }
    }

    fn template_value(&self, url_key: &str) -> TemplateValue {
        if self.attribs.is_empty() {
            return TemplateValue::String(self.url.clone());
        }
        let mut map = std::collections::HashMap::new();
        map.insert(url_key.to_string(), TemplateValue::String(self.url.clone()));
        map.insert(
            "attribs".to_string(),
            TemplateValue::String(self.attribs_html()),
        );
        TemplateValue::Map(map)
    }

    /// The extra attributes as tag text, each with a leading space; empty
    /// when there are none.
    pub(crate) fn attribs_html(&self) -> String {
        let mut rendered = String::new();
        for (k, v) in &self.attribs {
            rendered.push(' ');
            rendered.push_str(k);
            rendered.push_str("=\"");
            rendered.push_str(&escape_html_attr(v));
            rendered.push('"');
        }
        rendered
    }
}

/// Minimal HTML-attribute-value escaping for [`LinkedResource`]
/// attributes (which are producer-controlled, but escaped anyway).
pub(crate) fn escape_html_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// Escape a string for HTML *text* context (not attributes).
pub(crate) fn escape_html_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

const MINIMAL_HTML_TEMPLATE: &str = r#"<!DOCTYPE html>
<html$if(lang)$ lang="$lang$"$endif$$if(dir)$ dir="$dir$"$endif$>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
$if(pagetitle)$
<title>$pagetitle$</title>
$endif$
$for(css)$
$if(css.href)$<link rel="stylesheet" href="$css.href$"$css.attribs$>$else$<link rel="stylesheet" href="$css$">$endif$
$endfor$
$if(math)$
$math$
$endif$
$for(scripts)$
$if(scripts.src)$<script src="$scripts.src$"$scripts.attribs$></script>$else$<script src="$scripts$"></script>$endif$
$endfor$
$for(header-includes)$
$header-includes$
$endfor$
</head>
<body>
$for(include-before)$
$include-before$
$endfor$
$body$
$for(include-after)$
$include-after$
$endfor$
</body>
</html>
"#;

/// Full HTML5 template with Bootstrap-compatible structure.
///
/// This template produces semantic HTML with:
/// - `<header id="title-block-header">` for document metadata
/// - `<main class="content">` wrapper for body content
/// - `<div id="quarto-content">` for layout structure
/// - Optional Table of Contents sidebar
///
/// The title block is emitted by the built-in `title-block` partial
/// (see [`TITLE_BLOCK_PARTIAL`] / [`TITLE_METADATA_PARTIAL`]), which a
/// document can override via `template-partials` with a file named
/// `title-block.html` (Q1 compatibility).
///
/// Template variables (in addition to minimal):
/// - `$title$` - document title (for title block)
/// - `$subtitle$` - document subtitle
/// - `$author$` - document author(s)
/// - `$by-author$` - normalized author list (written by
///   `AuthorsNormalizeTransform`; `$it.name.literal$` per entry)
/// - `$labels.*$` - title-block heading labels (same transform)
/// - `$rendered.has-title-block$` - whether any title-block content
///   exists (same transform); gates the `<header>` emission
/// - `$date$` - publication date
/// - `$abstract$` - document abstract (rendered as HTML blocks)
/// - `$body-classes$` - CSS classes for body element.
///   `render_with_compiled_template` accumulates: the structural base
///   from `rendered.navigation.body-classes` (written by
///   `SidebarRenderTransform`, e.g. `nav-sidebar docked`), then a
///   top-level `body-classes` supplied by the author or a filter
///   (added to the computed classes, not replacing them, as in Q1 —
///   GH #1218), then `fullcontent` when nothing occupies the right
///   margin, then
///   `nav-fixed` when a navbar is rendered, then the color-mode class.
///   `fullcontent` shrinks the right margin to near-nothing (to
///   `0.14*margin-width` per segment without a sidebar; to zero in the
///   docked/floating variants), so it is withheld whenever a TOC or
///   margin categories render there — and under `page-layout: full`,
///   where `$main-column$` is the remedy instead. Mirrors TS Quarto's
///   `format-html-bootstrap.ts` body-class logic.
/// - `$main-column$` - grid column class for `<main>` and the banner
///   title, set only under `page-layout: full`: one of `column-body`,
///   `column-page-right`, `column-page-left` or `column-page`,
///   chosen from whether the left sidebar and the right margin
///   actually carry content. Q2's port of Q1's `suggestColumn` /
///   `setMainColumn`; computed in `render_with_compiled_template` and
///   never author-settable. Unset on every other layout, where
///   `<main>` stays bare and `$body-classes$` carries the remedy.
/// - `$page-layout$` - page layout type (article, full, etc.)
/// - `$version$` - Quarto version for generator meta tag
/// - `$rendered.navigation.toc$` - Rendered TOC HTML (if toc: true)
/// - `$rendered.navigation.toc-title$` - TOC title, rendered to HTML
///   (if set). Pre-rendered rather than read from `navigation.toc.title`
///   because the title carries inline markup — see `toc_render`.
/// - `$rendered.navigation.toc-relocated$` / `toc-left` / `toc-body` -
///   TOC placement flags written by `TocLocationTransform`
///   (bd-e2kpwy7n). `toc-relocated` (any non-`right` placement)
///   suppresses the right-margin TOC while keeping the
///   categories-only margin shell; `toc-left` (standalone regime)
///   emits `div#quarto-sidebar-toc-left` and puts the `toc-left`
///   grid class on `#quarto-content`; `toc-body` emits the TOC
///   inside `<main>` between the title block and the body. The
///   website-left placement sets none of the template flags — there
///   the TOC arrives merged inside `$rendered.navigation.sidebar$`.
/// - `$rendered.navigation.navbar$` - Rendered navbar HTML (if navbar: set)
/// - `$rendered.navigation.sidebar$` - Rendered sidebar HTML (if website.sidebar: set)
/// - `$rendered.navigation.breadcrumbs$` - Rendered breadcrumb trail (consumed
///   by the title-block partial, not the page template — set only when a
///   sidebar trail with >1 crumbs exists and `bread-crumbs` isn't false)
/// - `$rendered.navigation.toc-actions$` - Rendered repo-actions links
///   ("Edit this page" / "View source" / "Report an issue") for the TOC
///   slot, written by `RepoActionsRenderTransform`. Consumed by
///   `TOC_BLOCK_PARTIAL` and its Rust twin `toc_block_html`.
/// - `$rendered.navigation.footer-actions$` - Rendered repo-actions links
///   for the page-footer slot, written by `RepoActionsRenderTransform`.
/// - `$rendered.navigation.page_navigation$` - Rendered prev/next page-nav strip
/// - `$rendered.navigation.footer$` - Rendered page-footer HTML (if page-footer: set)
/// The `<head>` shared by [`FULL_HTML_TEMPLATE`] and
/// [`DASHBOARD_HTML_TEMPLATE`] (meta tags, title, linked CSS and scripts,
/// math, header includes). A macro so both templates are built with
/// `concat!` from one literal.
macro_rules! html_head {
    () => {
        r#"<!DOCTYPE html>
<html$if(lang)$ lang="$lang$"$endif$$if(dir)$ dir="$dir$"$endif$>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
$if(color-scheme-meta)$
<meta name="color-scheme" content="$color-scheme-meta$">
$endif$
<meta name="generator" content="quarto-rust-$version$">
$for(author-meta)$
<meta name="author" content="$author-meta$">
$endfor$
$if(date-meta)$
<meta name="dcterms.date" content="$date-meta$">
$endif$
$if(keywords)$
<meta name="keywords" content="$for(keywords)$$it$$sep$, $endfor$">
$endif$
$if(description-meta)$
<meta name="description" content="$description-meta$">
$endif$
$if(canonical-url)$
<link rel="canonical" href="$canonical-url$">
$endif$
$if(pagetitle)$
<title>$pagetitle$</title>
$endif$
$for(css)$
$if(css.href)$<link rel="stylesheet" href="$css.href$"$css.attribs$>$else$<link rel="stylesheet" href="$css$">$endif$
$endfor$
$if(math)$
$math$
$endif$
$if(rendered.search.head)$
$rendered.search.head$
$endif$
$for(scripts)$
$if(scripts.src)$<script src="$scripts.src$"$scripts.attribs$></script>$else$<script src="$scripts$"></script>$endif$
$endfor$
$for(header-includes)$
$header-includes$
$endfor$
</head>
"#
    };
}

const FULL_HTML_TEMPLATE: &str = concat!(
    html_head!(),
    r#"<body class="$body-classes$">
$skip-link()$
$if(color-mode-script)$
$color-mode-script$
$endif$
$if(rendered.draft-alert-text)$
<div id="quarto-draft-alert" class="alert alert-warning"><i class="bi bi-pencil-square"></i>$rendered.draft-alert-text$</div>
$endif$
$if(rendered.search.head)$
<div id="quarto-search-results"></div>
$endif$
$if(rendered.navigation.navbar)$
$quarto-header()$
$elseif(rendered.navigation.secondary-nav)$
$quarto-header()$
$elseif(rendered.navigation.announcement-above)$
$quarto-header()$
$elseif(rendered.navigation.announcement-below)$
$quarto-header()$
$endif$
$for(include-before)$
$include-before$
$endfor$
$if(rendered.title-block-banner)$
$title-block()$
$endif$

<div id="quarto-content" class="quarto-container page-columns page-rows-contents page-layout-$page-layout$$if(rendered.navigation.toc-left)$ toc-left$endif$">
$if(rendered.navigation.sidebar)$
$rendered.navigation.sidebar$
$endif$
$if(rendered.navigation.toc-relocated)$
$if(rendered.navigation.toc-left)$
<div id="quarto-sidebar-toc-left" class="sidebar toc-left">
$toc-block()$
</div>
$endif$
$if(rendered.navigation.margin_categories)$
<div id="quarto-margin-sidebar" class="sidebar margin-sidebar">
$rendered.navigation.margin_categories$
</div>
$endif$
$else$
$if(rendered.navigation.toc)$
<div id="quarto-margin-sidebar" class="sidebar margin-sidebar">
$toc-block()$
$if(rendered.navigation.margin_categories)$
$rendered.navigation.margin_categories$
$endif$
</div>
$else$
$if(rendered.navigation.margin_categories)$
<div id="quarto-margin-sidebar" class="sidebar margin-sidebar">
$rendered.navigation.margin_categories$
</div>
$endif$
$endif$
$endif$

<main class="content$if(main-column)$ $main-column$$endif$$if(rendered.title-block-banner)$ quarto-banner-title-block$endif$" id="quarto-document-content" tabindex="-1">

$if(rendered.title-block-banner)$
$else$
$title-block()$
$endif$

$if(rendered.navigation.toc-body)$
$toc-block()$
$endif$
$body$

</main>
$if(page-navigation-html)$
$page-navigation-html$
$endif$
</div>
$for(include-after)$
$include-after$
$endfor$
$if(rendered.navigation.footer)$
$rendered.navigation.footer$
$endif$
</body>
</html>
"#
);

/// The dashboard page (`format: dashboard`): Q1's
/// `formats/dashboard/template.html` on Q2's shared head, plus the
/// container classes Q1's DOM postprocessor adds (`format-dashboard.ts:322-341`).
///
/// - `<body>` gets `quarto-dashboard`, and `dashboard-fill` unless
///   `scrolling: true`, ahead of the computed `$body-classes$`.
/// - The header is the `title-block` partial, which for dashboards is
///   [`DASHBOARD_TITLE_BLOCK_PARTIAL`] (overridable through
///   `template-partials`, as in Q1).
/// - The body sits in Q1's `div.page-layout-custom`, which also carries
///   the skip link's `#quarto-document-content` target with
///   `tabindex="-1"` and `role="main"` (Q1's `injectSkipLink` and
///   `format-dashboard.ts:337`).
/// - The closing script initializes bslib cards, as Q1's template does.
/// - In a website with a navbar, as in Q1: the site header wraps the
///   dashboard header (`dashboard-site-header`), the content area is the
///   site\'s `div#quarto-content.quarto-container.page-navbar` (which the
///   dashboard CSS styles) and the skip link targets it, and the site
///   footer follows.
///
/// Plan: `claude-notes/plans/2026-11-03-dashboard-format-port.md`, Phase 2.
pub const DASHBOARD_HTML_TEMPLATE: &str = concat!(
    html_head!(),
    r##"<body class="$if(scrolling)$quarto-dashboard$else$quarto-dashboard dashboard-fill$endif$ $body-classes$$if(rendered.dashboard.body-classes)$ $rendered.dashboard.body-classes$$endif$">
$if(rendered.navigation.navbar)$
<a id="quarto-skip-link" class="visually-hidden-focusable" href="#quarto-content">$skip-to-content-text$</a>
$else$
$skip-link()$
$endif$
$if(color-mode-script)$
$color-mode-script$
$endif$
$if(rendered.navigation.navbar)$
${dashboard-site-header()}
$elseif(rendered.navigation.announcement-above)$
${dashboard-site-header()}
$elseif(rendered.navigation.announcement-below)$
${dashboard-site-header()}
$else$
$title-block()$
$endif$
$for(include-before)$
$include-before$
$endfor$
<div class="$if(rendered.navigation.navbar)$quarto-container page-navbar $endif$page-layout-custom quarto-dashboard-content bslib-gap-spacing html-fill-container $if(scrolling)$dashboard-scrolling$else$bslib-page-fill$endif$ $if(rendered.dashboard.pages)$quarto-dashboard-pages$endif$$if(rendered.dashboard.content-classes)$ $rendered.dashboard.content-classes$$endif$" id="$if(rendered.navigation.navbar)$quarto-content$else$quarto-document-content$endif$" tabindex="-1" role="main">
$body$
</div>
$for(include-after)$
$include-after$
$endfor$
$if(rendered.navigation.footer)$
$rendered.navigation.footer$
$endif$
<script type="application/javascript">
window.document.addEventListener("DOMContentLoaded", function (_event) {
  if (window.bslib && window.bslib.Card) {
    window.bslib.Card.initializeAllCards();
  }
});
</script>
</body>
</html>
"##
);

/// A dashboard page in a website: the site\'s `#quarto-header` (its
/// announcement banner and navbar, as [`QUARTO_HEADER_PARTIAL`] writes
/// them) with the dashboard\'s own header inside it, after the site\'s
/// navbar (Q1 `processNavigation`, `format-dashboard-website.ts`, which
/// moves `#quarto-dashboard-header` into `#quarto-header`). A dashboard
/// page has no site sidebar or secondary nav (its layout is custom).
pub const DASHBOARD_SITE_HEADER_PARTIAL: &str = r#"<header id="quarto-header" class="headroom fixed-top">
$if(rendered.navigation.announcement-above)$
$rendered.navigation.announcement-above$
$endif$
$if(rendered.navigation.navbar)$
$rendered.navigation.navbar$
$endif$
$title-block()$
$if(rendered.navigation.announcement-below)$
$rendered.navigation.announcement-below$
$endif$
</header>"#;

/// A dashboard's header and navbar: Q1's `formats/dashboard/title-block.html`.
/// Registered as `title-block` in [`dashboard_html_partials`]. Unlike Q1,
/// the `navbar-container` closes here rather than inside `_nav-container`,
/// so the markup stays balanced when there is no title, subtitle or
/// author. With pages (`rendered.dashboard.pages`, written by
/// `DashboardTransform`) the toggler is shown and the page tabs follow the
/// brand block (Q1 `processPages`).
pub const DASHBOARD_TITLE_BLOCK_PARTIAL: &str = r##"<header id="quarto-dashboard-header">
<nav class="navbar navbar-expand-md slim" data-bs-theme="dark">
<div class="navbar-container container-fluid">
$if(rendered.dashboard.pages)$
<button class="navbar-toggler" type="button" data-bs-toggle="collapse" data-bs-target="#dashboard-collapse" aria-controls="dashboard-collapse" aria-expanded="false" aria-label="Toggle navigation">
<span class="navbar-toggler-icon"></span>
</button>
$else$
<button class="navbar-toggler hidden" type="button" data-bs-toggle="collapse" data-bs-target="#dashboard-collapse" aria-controls="dashboard-collapse" aria-expanded="false" aria-label="Toggle navigation">
<span class="navbar-toggler-icon"></span>
</button>
$endif$
$if(title)$
${_nav-container()}
$elseif(rendered.dashboard.logo)$
${_nav-container()}
$elseif(subtitle)$
${_nav-container()}
$elseif(by-author)$
${_nav-container()}
$endif$
$if(color-mode-script)$
<button class="quarto-color-scheme-toggle" type="button" role="switch" aria-checked="false" aria-label="$if(quarto.language.toggle-dark-mode)$$quarto.language.toggle-dark-mode$$else$Toggle dark mode$endif$" onclick="window.quartoToggleColorScheme(); return false;"><i class="bi"></i></button>
$endif$
$if(rendered.dashboard.pages)$
<div id="dashboard-collapse" class="navbar-collapse collapse"><ul class="navbar-nav navbar-nav-scroll me-auto" role="tablist">
$for(rendered.dashboard.pages)$
<li class="nav-item" role="presentation"><a id="tab-$it.id$" class="nav-link$if(it.active)$ active$endif$" data-bs-toggle="tab" role="tab" data-bs-target="#$it.id$" data-scrolling="$it.scrolling$" href="#$it.id$" aria-controls="$it.id$" aria-selected="$if(it.active)$true$else$false$endif$"><span class="nav-link-text">$it.text$</span></a></li>
$endfor$
</ul>
${_nav-buttons()}
</div>
$else$
${_nav-buttons()}
$endif$
</div>
</nav>
</header>
"##;

/// The navbar's brand block: Q1's `formats/dashboard/_nav-container.html`
/// (title, subtitle, authors). Authors come from the normalized
/// `by-author` list, comma-separated (Q1 #10334). The logo arrives with
/// Phase 7.
/// The dashboard\'s `nav-buttons` links (Q1 `processNavButtons`), from
/// `rendered.dashboard.nav-buttons`: inside the page collapse when there are
/// pages, else at the end of the navbar container.
pub const DASHBOARD_NAV_BUTTONS_PARTIAL: &str = r##"$if(rendered.dashboard.nav-buttons)$<div class="quarto-dashboard-links">
$for(rendered.dashboard.nav-buttons)$
<a class="quarto-dashboard-link" href="$it.href$"$if(it.rel)$ rel="$it.rel$"$endif$$if(it.title)$ title="$it.title$"$endif$$if(it.target)$ target="$it.target$"$endif$$if(it.aria-label)$ aria-label="$it.aria-label$"$endif$>$if(it.icon)$<i class="bi bi-$it.icon$"></i>$endif$$if(it.text)$<span class="quarto-dashboard-link-text">$it.text$</span>$endif$</a>
$endfor$
</div>$endif$
"##;

pub const DASHBOARD_NAV_CONTAINER_PARTIAL: &str = r##"<div class="navbar-brand-container">
$if(rendered.dashboard.logo)$
<a href="#"><img src="$rendered.dashboard.logo.light.path$" alt="$rendered.dashboard.logo.light.alt$" class="navbar-logo light-content d-inline-block"></a>
<a href="#"><img src="$rendered.dashboard.logo.dark.path$" alt="$rendered.dashboard.logo.dark.alt$" class="navbar-logo dark-content d-inline-block"></a>
$endif$
<div class="navbar-title">
$if(title)$<div class="navbar-title-text"><a href="#">$title$</a></div>$endif$
$if(subtitle)$<div class="navbar-subtitle">$subtitle$</div>$endif$
$if(by-author)$<div class="navbar-author">$for(by-author)$$it.name.literal$$sep$, $endfor$</div>$endif$
</div>
</div>
"##;

// =============================================================================
// Built-in template partials (title block)
// =============================================================================

/// Built-in `title-block` partial — the styled Quarto title block,
/// ported from Quarto 1's
/// `src/resources/formats/html/templates/title-block.html` (default
/// style; the banner variant lands with bd-364ol5lu).
///
/// Emitted only when `rendered.has-title-block` is set (written by
/// `AuthorsNormalizeTransform` when any title-block content exists),
/// so metadata-less documents produce no empty `<header>`.
///
/// P3 (bd-j6huijli) additions, both Q1-verbatim: the category chips
/// (gated on `quarto-template-params.title-block-categories`, written
/// by `AuthorsNormalizeTransform` unless the document sets
/// `title-block-categories: false`) and the `description` block. The
/// `hide-description` gate is ported with it; nothing in Q2 sets that
/// flag yet (Q1's book pipeline does, for chapter pages — design
/// decision Q11), so it is inert until a project pipeline needs it.
///
/// P5 (bd-364ol5lu): the partial branches internally on
/// `rendered.title-block-banner` (written by `TitleBannerTransform`)
/// instead of registering a separate `banner/title-block` partial —
/// in Q1 a user's `template-partials` file named `title-block.html`
/// shadows the built-in in *both* modes (Pandoc resolves partials by
/// basename; Q1's banner file is `banner/title-block.html`), and the
/// single Q2 name preserves exactly that override semantics. The
/// banner branch is Q1's `banner/title-block.html` verbatim:
/// title/subtitle/description/categories move *inside*
/// `div.quarto-title-banner > div.quarto-title.column-body`, the meta
/// grid stays below the banner, and there is no `hide-description`
/// gate (Q1 parity). The `page-columns page-full` classes on the
/// header and banner div are baked into the markup — Q1 gets them
/// from its generic bootstrap grid DOM postprocessor, which Q2
/// doesn't have. `quarto-template-params.banner-header-class` is
/// ported verbatim; its producer is `TocLocationTransform`, which
/// sets `toc-left` when `toc-location: left` meets a banner
/// (bd-e2kpwy7n).
///
/// P6 (bd-vkiwhcny): `title-block-style: none` renders Q1's fallback
/// — Pandoc's own plain title block
/// (`formats/html/pandoc/title-block.html`): a bare header with no
/// quarto classes, `h1.title`, `p.subtitle` without `lead`, one
/// `p.author` per author, `p.date`, and `div.abstract >
/// div.abstract-title`. Gated on `rendered.title-block-none` (written
/// by `AuthorsNormalizeTransform`); the fallback iterates the
/// normalized `by-author` names (Pandoc iterates raw `$author$`;
/// same output for every supported author shape) and uses
/// `$labels.abstract$` where Pandoc uses its own `$abstract-title$`
/// variable (same "Abstract" default, and the `abstract-title`
/// override keeps working — deviation documented here).
///
/// With `code-tools`, the title is wrapped in
/// `div.quarto-title-block > div` together with the button and menu from
/// `rendered.code-tools` (written by `transforms/code_tools.rs`), the
/// structure Q1's `codetools.ts` builds in its DOM pass.
///
/// A document can replace this partial by listing a file named
/// `title-block.html` under `template-partials` (Q1 compatibility).
pub const TITLE_BLOCK_PARTIAL: &str = r#"$if(rendered.has-title-block)$
$if(rendered.title-block-none)$
<header id="title-block-header">
$if(title)$$if(rendered.code-tools)$<div class="quarto-title-block"><div><h1 class="title$if(rendered.navigation.secondary-nav-collapsed-title)$ d-none d-lg-block$endif$">$title$</h1>$rendered.code-tools$</div></div>$else$<h1 class="title$if(rendered.navigation.secondary-nav-collapsed-title)$ d-none d-lg-block$endif$">$title$</h1>$endif$
$endif$
$if(subtitle)$
<p class="subtitle">$subtitle$</p>
$endif$
$for(by-author)$
<p class="author">$it.name.literal$</p>
$endfor$
$if(date)$
<p class="date">$date$</p>
$endif$
$if(abstract)$
<div class="abstract">
<div class="abstract-title">$labels.abstract$</div>
$abstract$
</div>
$endif$
</header>
$elseif(rendered.title-block-banner)$
<header id="title-block-header" class="quarto-title-block default page-columns page-full$if(quarto-template-params.banner-header-class)$ $quarto-template-params.banner-header-class$$endif$">
<div class="quarto-title-banner page-columns page-full">
<div class="quarto-title $if(main-column)$$main-column$$else$column-body$endif$">
$if(rendered.navigation.breadcrumbs)$
$rendered.navigation.breadcrumbs$
$endif$
$if(title)$
$if(rendered.code-tools)$<div class="quarto-title-block"><div><h1 class="title$if(rendered.navigation.secondary-nav-collapsed-title)$ d-none d-lg-block$endif$">$title$</h1>$rendered.code-tools$</div></div>$else$<h1 class="title$if(rendered.navigation.secondary-nav-collapsed-title)$ d-none d-lg-block$endif$">$title$</h1>$endif$
$endif$
$if(subtitle)$
<p class="subtitle lead">$subtitle$</p>
$endif$
$if(description)$
<div>
<div class="description">
$description$
</div>
</div>
$endif$
$if(categories)$
$if(quarto-template-params.title-block-categories)$
<div class="quarto-categories">
$for(categories)$
<div class="quarto-category">$it$</div>
$endfor$
</div>
$endif$
$endif$
</div>
</div>
$title-metadata()$
</header>
$else$
<header id="title-block-header" class="quarto-title-block default">
$if(rendered.navigation.breadcrumbs)$
$rendered.navigation.breadcrumbs$
$endif$
<div class="quarto-title">
$if(title)$
$if(rendered.code-tools)$<div class="quarto-title-block"><div><h1 class="title$if(rendered.navigation.secondary-nav-collapsed-title)$ d-none d-lg-block$endif$">$title$</h1>$rendered.code-tools$</div></div>$else$<h1 class="title$if(rendered.navigation.secondary-nav-collapsed-title)$ d-none d-lg-block$endif$">$title$</h1>$endif$
$endif$
$if(subtitle)$
<p class="subtitle lead">$subtitle$</p>
$endif$
$if(categories)$
$if(quarto-template-params.title-block-categories)$
<div class="quarto-categories">
$for(categories)$
<div class="quarto-category">$it$</div>
$endfor$
</div>
$endif$
$endif$
</div>
$if(hide-description)$
$elseif(description)$
<div>
<div class="description">
$description$
</div>
</div>
$endif$
$title-metadata()$
</header>
$endif$
$endif$"#;

/// Built-in `title-metadata` partial — the metadata grid below the
/// title, ported from Quarto 1's `title-metadata.html`.
///
/// When affiliations exist, authors render in the two-column
/// `.quarto-title-meta-author` grid (Authors/Affiliations headings)
/// and the plain `.quarto-title-meta` grid carries no authors cell
/// (Q1's `$if(by-affiliation)$` / `$elseif(by-author)$` split —
/// bd-ez0hiowa). P3 (bd-j6huijli) completes the grid with the
/// Modified and Doi cells (the doi linked to doi.org, Q1-verbatim)
/// and the trailing keywords block. (The description block lives in
/// [`TITLE_BLOCK_PARTIAL`], matching Q1's template split.)
///
/// Deviation from Q1's template text: Q1 gates the two-column grid on
/// `$if(by-affiliation/first)$`; doctemplate conditions don't take
/// pipes, and `AuthorsNormalizeTransform` only writes
/// `by-affiliation` when non-empty, so the plain variable test is
/// equivalent.
///
/// Like Q1, the `quarto-title-meta` grid div is emitted whenever the
/// title block renders, even if all its cells are empty.
pub const TITLE_METADATA_PARTIAL: &str = r#"$if(by-affiliation)$
<div class="quarto-title-meta-author">
<div class="quarto-title-meta-heading">$labels.authors$</div>
<div class="quarto-title-meta-heading">$labels.affiliations$</div>
$for(by-author)$
<div class="quarto-title-meta-contents">
<p class="author">$_title-meta-author()$</p>
</div>
<div class="quarto-title-meta-contents">
$for(by-author.affiliations)$
<p class="affiliation">$if(it.url)$<a href="$it.url$">$endif$$it.name$$if(it.url)$</a>$endif$</p>
$endfor$
</div>
$endfor$
</div>
$endif$
<div class="quarto-title-meta">
$if(by-affiliation)$
$elseif(by-author)$
<div>
<div class="quarto-title-meta-heading">$labels.authors$</div>
<div class="quarto-title-meta-contents">
$for(by-author)$
<p>$_title-meta-author()$</p>
$endfor$
</div>
</div>
$endif$
$if(date)$
<div>
<div class="quarto-title-meta-heading">$labels.published$</div>
<div class="quarto-title-meta-contents">
<p class="date">$date$</p>
</div>
</div>
$endif$
$if(date-modified)$
<div>
<div class="quarto-title-meta-heading">$labels.modified$</div>
<div class="quarto-title-meta-contents">
<p class="date-modified">$date-modified$</p>
</div>
</div>
$endif$
$if(doi)$
<div>
<div class="quarto-title-meta-heading">$labels.doi$</div>
<div class="quarto-title-meta-contents">
<p class="doi"><a href="https://doi.org/$doi$">$doi$</a></p>
</div>
</div>
$endif$
</div>
$if(abstract)$
<div>
<div class="abstract">
<div class="block-title">$labels.abstract$</div>
$abstract$
</div>
</div>
$endif$
$if(keywords)$
<div>
<div class="keywords">
<div class="block-title">$labels.keywords$</div>
<p>$for(keywords)$$it$$sep$, $endfor$</p>
</div>
</div>
$endif$"#;

/// Built-in `_title-meta-author` partial — one author's rendering
/// inside the title-block author lists, ported from Quarto 1's
/// `_title-meta-author.html`: the name (linked when the author has a
/// `url`), degrees after the name inside the link, an email icon
/// anchor (`quarto-title-author-email`), and an ORCID badge anchor
/// (`quarto-title-author-orcid`).
///
/// Deviations from Q1 (per design decision Q8): the ORCID badge is an
/// inline SVG (the ORCID glyph in brand green) instead of Q1's
/// base64 PNG `<img>`, and the email icon is an inline SVG of
/// Bootstrap Icons' `envelope` instead of the `bi bi-envelope` font
/// glyph (the icon font only ships with website projects). The
/// anchor class names — the extension/SCSS targets — are identical
/// to Q1's.
///
/// Evaluated inside `$for(by-author)$`, so `it` is one normalized
/// by-author entry.
pub const TITLE_META_AUTHOR_PARTIAL: &str = r##"$if(it.url)$<a href="$it.url$">$endif$$it.name.literal$$if(it.degrees)$, $for(it.degrees)$$it$$sep$, $endfor$$endif$$if(it.url)$</a>$endif$$if(it.email)$ <a href="mailto:$it.email$" class="quarto-title-author-email"><svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" fill="currentColor" class="bi bi-envelope" viewBox="0 0 16 16" aria-hidden="true" focusable="false"><path d="M0 4a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H2a2 2 0 0 1-2-2zm2-1a1 1 0 0 0-1 1v.217l7 4.2 7-4.2V4a1 1 0 0 0-1-1zm13 2.383-4.708 2.825L15 11.105zm-.034 6.876-5.64-3.471L8 9.583l-1.326-.795-5.64 3.47A1 1 0 0 0 2 13h12a1 1 0 0 0 .966-.741M1 11.105l4.708-2.897L1 5.383z"/></svg></a>$endif$$if(it.orcid)$ <a href="https://orcid.org/$it.orcid$" class="quarto-title-author-orcid" aria-label="ORCID profile for $it.name.literal$"><svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" fill="#A6CE39" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M12 0C5.372 0 0 5.372 0 12s5.372 12 12 12 12-5.372 12-12S18.628 0 12 0zM7.369 4.378c.525 0 .947.431.947.947s-.422.947-.947.947a.95.95 0 0 1-.947-.947c0-.525.422-.947.947-.947zm-.722 3.038h1.444v10.041H6.647V7.416zm3.562 0h3.9c3.712 0 5.344 2.653 5.344 5.025 0 2.578-2.016 5.025-5.325 5.025h-3.919V7.416zm1.444 1.303v7.444h2.297c3.272 0 4.022-2.484 4.022-3.722 0-2.016-1.284-3.722-4.097-3.722h-2.222z"/></svg></a>$endif$"##;

/// Built-in `toc-block` partial — the `nav#TOC` element (title +
/// entries), shared by the three template-emitted TOC placements
/// (right margin, standalone-left container, body — bd-e2kpwy7n) so
/// they cannot drift apart.
///
/// The website-left placement does NOT go through this partial: there
/// the TOC is merged into the `rendered.navigation.sidebar` fragment
/// by `SidebarRenderTransform`, whose Rust-side twin of this markup is
/// `toc_block_html` in `transforms/sidebar_render.rs` — keep the two
/// in sync.
///
/// `$rendered.navigation.toc-actions$` (the "Edit this page" / "View
/// source" / "Report an issue" links) is written by
/// `RepoActionsRenderTransform` and appears inside the nav, after the
/// TOC entries. It must be kept in sync with the Rust twin
/// (`toc_block_html`).
///
/// `$rendered.navigation.toc-component$` (written by `TocJsTransform` for
/// `toc-component:`, bd-toc-scrollspy-js-41e624d8) puts
/// `data-quarto-component` on the nav, so the bound-components runtime
/// mounts the author's TOC component over it; the preview's `TocSlot`
/// emits the same attribute.
///
/// When the title heading is emitted, the nav is named by it
/// (`aria-labelledby="toc-title"`, as in Q1's `toc.html`; GH #1297), so
/// screen readers announce the TOC landmark as e.g. "On this page".
pub const TOC_BLOCK_PARTIAL: &str = r#"<nav id="TOC" role="doc-toc" class="toc-active"$if(rendered.navigation.toc-component)$ data-quarto-component="$rendered.navigation.toc-component$"$endif$$if(rendered.navigation.toc-title)$ aria-labelledby="toc-title"$endif$>
$if(rendered.navigation.toc-title)$
<h2 id="toc-title">$rendered.navigation.toc-title$</h2>
$endif$
$rendered.navigation.toc$
$if(rendered.navigation.toc-actions)$
$rendered.navigation.toc-actions$
$endif$
</nav>
"#;

/// The site header: `<header id="quarto-header" class="headroom
/// fixed-top">` wrapping the navbar, the narrow-viewport secondary nav
/// (bd-26bf3j1y; fixed + scroll-away since bd-ersobfbt), and the
/// announcement banner, which sits before the navbar or after the
/// secondary nav depending on its `position` (Q1 order;
/// bd-website-announcement-w1gtpzki).
///
/// Q1's equivalent (`nav-before-body.ejs:13-15`) gates on
/// `nav.navbar || nav.sidebar || nav.announcement`. One deliberate
/// difference:
///
/// - **Gated on content, not on config.** q2 emits the wrapper when
///   there is a navbar, a secondary nav, or an announcement to put in
///   it (`transforms::HEADER_CONTENT_KEYS`; keep the call-site gate, that
///   list, and the preview's gate in sync). Q1's extra `nav.sidebar`
///   term covers the case of a sidebar whose secondary nav is
///   suppressed, which for q2 would produce an empty header with no
///   styling consumer.
///
/// The `headroom fixed-top` classes are unconditional, matching Q1
/// (even under `pinned: true`, which only omits headroom.min.js —
/// `headroom` is also headroom.js's `initial` class, so the markup is
/// correct with or without the script). Three things pair with
/// `fixed-top` and must never be separated from it (bd-ersobfbt):
/// the `nav-fixed` body class (composed in
/// [`render_with_compiled_template`] when a navbar is rendered), the
/// `body.nav-fixed { padding-top }` SCSS compensation, and the
/// `quarto-nav.js` offset machinery shipped by
/// `transforms/quarto_nav_js.rs`. A fixed header without the padding
/// overlaps content.
///
/// `.quarto-banner` in banner mode is Q1's
/// `format-html-title.ts:278-281` (which `classList.add`s onto the
/// existing classes, hence the trailing position); its only styling
/// consumer is `.quarto-banner nav.quarto-secondary-nav` (bd-xva3f8uy,
/// folded in here).
///
/// The partial holds only the markup; the "is there a header at all?"
/// gate lives at the **call site** in [`FULL_HTML_TEMPLATE`]. That split
/// is deliberate: the template language has no boolean `or`, so the
/// gate has to be an `$if$`/`$elseif$` chain somewhere, and
/// putting it around the call keeps the `<header>` markup
/// single-sourced. It also keeps the no-header case emitting *nothing* —
/// a bare `$quarto-header()$` line would leave a stray blank line in
/// every document that has no navbar.
pub const QUARTO_HEADER_PARTIAL: &str = r#"<header id="quarto-header" class="headroom fixed-top$if(rendered.title-block-banner)$ quarto-banner$endif$">
$if(rendered.navigation.announcement-above)$
$rendered.navigation.announcement-above$
$endif$
$if(rendered.navigation.navbar)$
$rendered.navigation.navbar$
$endif$
$if(rendered.navigation.secondary-nav)$
$rendered.navigation.secondary-nav$
$endif$
$if(rendered.navigation.announcement-below)$
$rendered.navigation.announcement-below$
$endif$
</header>"#;

/// The skip-to-content link (bd-rbd3jq4n; Quarto 1 #14685, WCAG 2.4.1
/// Bypass Blocks): the first element of `<body>`, visually hidden by
/// Bootstrap's `.visually-hidden-focusable` until a keyboard user tabs
/// to it, so they can jump past the navbar and sidebar.
///
/// It targets `#quarto-document-content`, the full template's `<main>`,
/// which carries `tabindex="-1"` so activating the link moves keyboard
/// focus, not just the scroll position. `$skip-to-content-text$` is the
/// localized `skip-to-content` term, computed and HTML-escaped by
/// [`render_with_compiled_template`]. Q1 injects the link in a DOM
/// postprocessor; q2 has no such stage, so the built-in template calls
/// this partial and a custom template opts in with `$skip-link()$`
/// (it then needs its own `id="quarto-document-content"` target).
pub const SKIP_LINK_PARTIAL: &str = r##"<a id="quarto-skip-link" class="visually-hidden-focusable" href="#quarto-document-content">$skip-to-content-text$</a>"##;

/// Resolver holding the built-in HTML template partials.
///
/// Each partial is registered under both its bare name
/// (`title-block`, the form the built-in template uses) and its
/// `.html`-suffixed alias (`title-block.html`, the form Q1-ported
/// custom templates use), so either call syntax resolves.
pub fn builtin_html_partials() -> MemoryResolver {
    let mut resolver = MemoryResolver::new();
    for (name, content) in [
        ("title-block", TITLE_BLOCK_PARTIAL),
        ("title-metadata", TITLE_METADATA_PARTIAL),
        ("_title-meta-author", TITLE_META_AUTHOR_PARTIAL),
        ("toc-block", TOC_BLOCK_PARTIAL),
        ("quarto-header", QUARTO_HEADER_PARTIAL),
        ("skip-link", SKIP_LINK_PARTIAL),
    ] {
        resolver.add(name, content);
        resolver.add(format!("{name}.html"), content);
    }
    // Pandoc's default HTML template partials (`$styles.html()$`,
    // `$styles.citations.html()$`). Custom templates ported from Pandoc or
    // Quarto 1 call these, so they must resolve here too (GH #1544).
    if let Some(bundle) = pampa::template::get_builtin_template("html") {
        for (name, content) in &bundle.partials {
            resolver.add(name.as_str(), content.as_str());
        }
    }
    resolver
}

/// The dashboard's own partials, which shadow the built-in ones of the same
/// name (`title-block`) and add `_nav-container`; chained ahead of
/// [`builtin_html_partials`] for a dashboard. Registered bare and with the
/// `.html` suffix, like the built-ins.
pub fn dashboard_html_partials() -> MemoryResolver {
    let mut resolver = MemoryResolver::new();
    for (name, content) in [
        ("title-block", DASHBOARD_TITLE_BLOCK_PARTIAL),
        ("_nav-container", DASHBOARD_NAV_CONTAINER_PARTIAL),
        ("_nav-buttons", DASHBOARD_NAV_BUTTONS_PARTIAL),
        ("dashboard-site-header", DASHBOARD_SITE_HEADER_PARTIAL),
    ] {
        resolver.add(name, content);
        resolver.add(format!("{name}.html"), content);
    }
    resolver
}

// =============================================================================
// Template Compilation
// =============================================================================

/// Compile the minimal HTML template.
pub fn minimal_html_template() -> Result<Template> {
    Template::compile(MINIMAL_HTML_TEMPLATE)
        .map_err(|e| crate::error::QuartoError::other(e.to_string()))
}

/// Compile the full HTML template (resolving built-in partials).
///
/// The template and its partials are compile-time constants, so the
/// result is compiled once per process and cloned per call: compiling
/// (a tree-sitter parse plus partial resolution) per document was ~5.7 %
/// of a website render (bd-wb9mp3lk).
pub fn full_html_template() -> Result<Template> {
    static COMPILED: std::sync::OnceLock<std::result::Result<Template, String>> =
        std::sync::OnceLock::new();
    COMPILED
        .get_or_init(|| {
            Template::compile_with_resolver(
                FULL_HTML_TEMPLATE,
                std::path::Path::new("<builtin>.html"),
                &builtin_html_partials(),
                0,
            )
            .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(crate::error::QuartoError::other)
}

/// Compile the dashboard template ([`DASHBOARD_HTML_TEMPLATE`]) with the
/// dashboard partials ahead of the built-in ones.
pub fn dashboard_html_template() -> Result<Template> {
    let partials = dashboard_html_partials();
    let builtins = builtin_html_partials();
    let chained = ChainedResolver::new(&partials, builtins);
    Template::compile_with_resolver(
        DASHBOARD_HTML_TEMPLATE,
        std::path::Path::new("<builtin>.html"),
        &chained,
        0,
    )
    .map_err(|e| crate::error::QuartoError::other(e.to_string()))
}

/// Compile the default HTML template (minimal template for backwards compatibility).
pub fn default_html_template() -> Result<Template> {
    minimal_html_template()
}

/// Select and compile the appropriate template based on whether minimal mode is active.
///
/// Returns the minimal template when `minimal` is true, otherwise returns the
/// full template with Bootstrap-compatible structure.
pub fn select_template(minimal: bool) -> Result<Template> {
    if minimal {
        minimal_html_template()
    } else {
        full_html_template()
    }
}

/// Render a document to HTML using the template engine.
///
/// # Arguments
/// * `body` - The rendered body content (HTML)
/// * `meta` - Document metadata from the Pandoc AST (as ConfigValue)
///
/// # Returns
/// The complete HTML document as a string, plus any diagnostics
/// (e.g. `Q-10-2 Undefined variable`) emitted by the doctemplate
/// evaluator.
pub fn render_with_template(
    body: &str,
    meta: &ConfigValue,
) -> Result<(String, Vec<DiagnosticMessage>)> {
    let template = default_html_template()?;

    // Build template context from metadata
    let mut ctx = TemplateContext::new();

    // Add body content
    ctx.insert("body", TemplateValue::String(body.to_string()));

    // Convert and add metadata
    add_metadata_to_context(meta, &mut ctx);

    // Render the template, collecting diagnostics from the evaluator.
    let (html, diagnostics) = template.render_with_diagnostics(&ctx);
    let html = html.map_err(|()| {
        crate::error::QuartoError::other(
            "Template evaluation failed (see diagnostics for details)".to_string(),
        )
    })?;
    Ok((html, diagnostics))
}

/// Render a document with a pre-compiled template.
///
/// This is the shared rendering core used by all template rendering paths.
/// It builds the template context (body, metadata, CSS, JS, includes, version,
/// page-layout) and renders with the given template. Full-template extras
/// (`version`, `page-layout`) are always injected — unused variables are
/// harmlessly ignored.
///
/// # Arguments
/// * `template` - A compiled template
/// * `body` - The rendered body content (HTML)
/// * `meta` - Document metadata from the Pandoc AST (as ConfigValue).
///   Include slots are read from `meta.rendered.includes.{header,
///   before-body, after-body}` — populated upstream by
///   [`IncludeResolveStage`](crate::stage::IncludeResolveStage). The
///   `header-includes` / `include-before` / `include-after` literals at the
///   top level are NOT read here; they are folded into `rendered.includes.*`
///   by [`IncludeInlineFoldStage`](crate::stage::IncludeInlineFoldStage)
///   after user filters run.
/// * `css_paths` - Paths to CSS files (relative to output HTML)
/// * `script_paths` - Paths to JS files (relative to output HTML)
///
/// # Returns
/// The complete HTML document as a string.
pub fn render_with_compiled_template(
    template: &Template,
    body: &str,
    meta: &ConfigValue,
    css_paths: &[LinkedResource],
    script_paths: &[LinkedResource],
) -> Result<(String, Vec<DiagnosticMessage>)> {
    let mut ctx = TemplateContext::new();
    ctx.insert("body", TemplateValue::String(body.to_string()));

    // Add metadata, excluding keys that are handled specially or shouldn't
    // leak into the template context as variables. The authored
    // `header-includes` / `include-before` / `include-after` keys (Pandoc
    // inline-content form) are also excluded here so they don't shadow the
    // resolved values. `IncludeInlineFoldStage` already folded them into
    // `rendered.includes.*`; reading them again here would double-count.
    add_metadata_to_context_except(
        meta,
        &mut ctx,
        &[
            "css",
            "template",
            "template-partials",
            "header-includes",
            "include-before",
            "include-after",
            // Computed below from `page-layout` + margin occupancy;
            // Q1 offers no author override, so a stray metadata key
            // must not reach `$main-column$`.
            "main-column",
            // Computed below from `rendered.navigation.page_navigation`.
            "page-navigation-html",
            // Computed below from the language terms, and escaped there.
            "skip-to-content-text",
        ],
    );

    // Pandoc and Quarto 1 default the document language to English when the
    // document does not set `lang` (pampa's template defaults do the same).
    // A Pandoc-style template that writes `lang="$lang$"` must not warn
    // Q-10-2 and emit `lang=""` (GH #1544).
    if ctx.get("lang").is_none() {
        ctx.insert("lang", TemplateValue::String("en".to_string()));
    }

    // Pandoc's default template gates the `styles.html` rules on
    // `document-css`; default it on so `$styles.html()$` in a custom
    // template emits the styles instead of an empty block, as Quarto 1 does.
    if ctx.get("document-css").is_none() {
        ctx.insert("document-css", TemplateValue::Bool(true));
    }

    // The skip-link label (see `SKIP_LINK_PARTIAL`). Escaped here because
    // doctemplate does not escape interpolations and term files are
    // user-editable via `language:`. The English literal matches Q1's
    // `format.language[kSkipToContent] || "Skip to main content"` and
    // covers callers that never ran `LanguageResolveStage`.
    let skip_text = crate::language::LanguageTerms::from_meta(meta)
        .and_then(|terms| terms.get("skip-to-content").map(str::to_string))
        .unwrap_or_else(|| "Skip to main content".to_string());
    ctx.insert(
        "skip-to-content-text",
        TemplateValue::String(escape_html_text(&skip_text)),
    );

    // Build combined CSS list: default resources first, then user-specified
    let mut css_list: Vec<TemplateValue> =
        css_paths.iter().map(|r| r.template_value("href")).collect();

    // Add any user-specified CSS from metadata
    if let Some(user_css) = extract_css_from_meta(meta) {
        css_list.extend(user_css);
    }

    ctx.insert("css", TemplateValue::List(css_list));

    // Build scripts list
    if !script_paths.is_empty() {
        let scripts_list: Vec<TemplateValue> = script_paths
            .iter()
            .map(|r| r.template_value("src"))
            .collect();
        ctx.insert("scripts", TemplateValue::List(scripts_list));
    }

    // Light/dark theme pair wiring (bd-0pic6 D1a + A4). When a dark
    // variant exists:
    //
    // - `color-scheme-meta` → `<meta name="color-scheme">` pre-CSS
    //   paint hint: the author-default scheme first;
    //   `respect-user-color-scheme: true` offers both so the UA picks
    //   per `prefers-color-scheme`.
    // - `color-mode-script` → the inline color-mode runtime, injected
    //   at the top of `<body>` so the initial variant selection
    //   happens synchronously before first paint (the FOUC hard
    //   constraint). Only the skip link precedes it, as in Q1: one
    //   inline element ahead of a synchronous inline script opens no
    //   paint window. Configured via data attributes.
    //
    // Only the full template references these variables; setting them
    // elsewhere is inert.
    //
    // The pair decision is read from `rendered.theme.dark-is-default`
    // — recorded by `CompileThemeCssStage`, the single source of
    // truth. That includes dark variants synthesized from
    // unified-brand *content* (bd-unified-brand-split-ep49amad),
    // which a pure config re-parse here cannot see. The config
    // re-derivation remains only as a fallback for callers that never
    // ran the theme stage (unit tests, direct template rendering).
    let recorded_dark_default = meta
        .get("rendered")
        .and_then(|v| v.get("theme"))
        .and_then(|v| v.get("dark-is-default"))
        .and_then(|v| v.as_bool());
    let derived_dark_default = || {
        quarto_sass::ThemeConfig::from_config_value(meta)
            .ok()
            .and_then(|c| c.dark.map(|d| d.is_default))
    };
    let dark_theme_default = if let Some(author_prefers_dark) =
        recorded_dark_default.or_else(derived_dark_default)
    {
        let respect = meta
            .get("respect-user-color-scheme")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let content = match (respect, author_prefers_dark) {
            (true, false) => "light dark",
            (true, true) => "dark light",
            (false, false) => "light",
            (false, true) => "dark",
        };
        ctx.insert(
            "color-scheme-meta",
            TemplateValue::String(content.to_string()),
        );
        ctx.insert(
            "color-mode-script",
            TemplateValue::String(format!(
                "<script id=\"quarto-color-mode\" data-author-prefers-dark=\"{author_prefers_dark}\" data-respect-user-color-scheme=\"{respect}\" data-toggle-label=\"{}\">{}</script>",
                // Names the runtime's floating fallback toggle
                // (bd-kwgtllvn); attribute-escaped like any term.
                escape_html_attr(&crate::language::toggle_dark_mode_label(meta)),
                COLOR_MODE_JS
            )),
        );
        Some(author_prefers_dark)
    } else {
        None
    };

    // Wire `rendered.includes.{header, before-body, after-body}` into the
    // Pandoc-native template variable names (kept stable per
    // claude-notes/plans/2026-05-04-includes-feature.md §Resolved questions
    // #2 — preserves portability of custom Pandoc templates).
    set_includes_list(&mut ctx, "header-includes", meta, "header");
    set_includes_list(&mut ctx, "include-before", meta, "before-body");
    set_includes_list(&mut ctx, "include-after", meta, "after-body");

    // Always inject full-template extras — custom templates may reference them,
    // and unused variables are harmlessly ignored.
    ctx.insert(
        "version",
        TemplateValue::String(quarto_util::cli_version().to_string()),
    );
    if ctx.get("page-layout").is_none() {
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
    }

    // Compute the body class as an accumulating list (bd-ersobfbt
    // refactored the old single-`String` replace into this compose).
    // The structural base:
    //
    //   - `rendered.navigation.body-classes` (written by
    //     `SidebarRenderTransform`, e.g. `"nav-sidebar floating"`) —
    //     promoted to the top-level template variable. See bd-mgoh.
    //   - no sidebar → empty base. The body falls through to the
    //     default (no-class) wide grid, whose right margin column is
    //     `minmax(0.3*mw, 0.58*mw)` and has room for a TOC.
    //
    // Onto the structural base, in order:
    //
    //   - the user-supplied top-level `body-classes` (metadata or a
    //     filter). It adds to the computed classes and never replaces
    //     them (GH #1218): Q1's template writes it on `<body>` and its
    //     postprocessors `classList.add` the layout classes on top, so
    //     the theme's `nav-fixed` / `fullcontent` / `quarto-light`
    //     selectors keep working on pages that add a class of their own.
    //   - `fullcontent` when nothing occupies the right margin
    //     (bd-no-toc-reserves-margin-column-s8nonx0w). How much it
    //     reclaims depends on the variant: without a sidebar,
    //     `page-columns-fullcontent-wide` shrinks margin-seg{1,2} to
    //     `0.14 * margin-width` each (~70px combined at the default
    //     250px); with one, `page-columns-{docked,floating}-fullcontent-wide`
    //     collapse `body-end body-end-outset page-end-inset page-end`
    //     to a single grid line, so the margin tracks go to zero. Either
    //     way it is what we want for a page with no TOC and would squash
    //     a TOC if one were present. It is orthogonal to the structural
    //     base — Q1 `classList.add`s it on top of the navigation
    //     postprocessor's classes, so a page in a sidebar gets
    //     `nav-sidebar docked … fullcontent`.
    //   - `nav-fixed` when a navbar is rendered (bd-ersobfbt): the
    //     header is `fixed-top`, and `body.nav-fixed { padding-top }`
    //     is the pre-JS anti-flash compensation for it. Same condition
    //     as Q1's postprocessor (`#quarto-header.fixed-top nav.navbar`,
    //     `website-navigation.ts:546-554`) — note a sidebar-only site
    //     (secondary nav, no navbar) deliberately gets NO `nav-fixed`.
    //     Mirrored by the preview in `PreviewDocument.tsx`; keep the
    //     two in sync.
    //   - the color-mode class (bd-mtzry) so theme-conditional CSS can
    //     key off `body.quarto-light` / `body.quarto-dark`. The baked
    //     class matches the AUTHOR default (Q1 bakes the same way);
    //     under `respect-user-color-scheme` the inline runtime may
    //     flip it before first paint.
    //
    // Mirrors TS Quarto's body-class logic in
    // `src/format/html/format-html-bootstrap.ts` plus the
    // `website-navigation.ts` postprocessor classes.
    // Which margins the page actually fills
    // (bd-no-toc-reserves-margin-column-s8nonx0w). Q1 answers this by
    // querying the rendered DOM (`format-html-bootstrap.ts`); Q2 has no
    // DOM pass, so the same facts come from the `rendered.navigation.*`
    // keys that gate the sidebars in the markup above.
    let has_toc = meta
        .get_path(&["rendered", "navigation", "toc"])
        .and_then(|v| v.as_plain_text())
        .is_some_and(|s| !s.is_empty());
    let has_margin_categories = meta
        .get_path(&["rendered", "navigation", "margin_categories"])
        .and_then(|v| v.as_plain_text())
        .is_some_and(|s| !s.is_empty());
    let toc_relocated = meta
        .get_path(&["rendered", "navigation", "toc-relocated"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let page_layout_full = meta
        .get("page-layout")
        .and_then(|v| v.as_plain_text())
        .is_some_and(|s| s == "full");

    // `page-layout: full` widens `<main>` across whichever margins are
    // free, via Q1's `suggestColumn` / `setMainColumn`
    // (`format-html-bootstrap.ts:1008-1019` and `:1959-1983`). The
    // preview's twin is `suggestMainColumn` in
    // `ts-packages/preview-renderer/src/q2-preview/mainColumn.ts`; keep
    // the two in sync. Unlike
    // the `fullcontent` decision below, this one follows where the TOC
    // is actually *rendered*: a relocated TOC (`toc-location: left` or
    // `body`) leaves the right margin free and so must not count as
    // right-margin content.
    //
    // Q1 also consults authored `.column-*` / `.margin-caption` /
    // `.margin-ref` elements in the body. Q2 has no margin-column
    // layout feature yet — nothing in the pipeline places content there
    // — so that input has no Q2 equivalent to read.
    //
    // The suggestion is applied to `<main>` and to the banner title
    // (`div.quarto-title`, TITLE_BLOCK_PARTIAL), which must track it:
    // `.page-columns > *` and `.page-columns .column-body` resolve to
    // the same `body-content-start / body-content-end` tracks
    // (`_bootstrap-rules.scss`), so an unmoved banner would fall out of
    // alignment with a moved `<main>` — visible on the default blog
    // scaffold, which is `page-layout: full` + `title-block-banner`.
    // Q1 keeps them together for the same reason: its `setMainColumn`
    // selector list includes `.quarto-title-banner .quarto-title`.
    //
    // Q1's `setMainColumn` selector list has six entries; here is how
    // each lands in Q2. Set explicitly: `main.content` (below) and
    // `.quarto-title-banner .quarto-title` (TITLE_BLOCK_PARTIAL).
    // `.page-navigation` (below): it follows `<main>` as a grid row of
    // its own, as in Q1, so it takes the column class itself.
    // Covered structurally, because Q2 emits it *inside* `<main>` and it
    // inherits its box: the non-banner title block with its
    // `.quarto-title-meta{,-author}` grids.
    // Not applicable: `div[class^=quarto-about-]` — Q2 has no about
    // pages. That leaves exactly one gap: in banner mode
    // `$title-metadata()$` renders inside `header#title-block-header`,
    // which sits outside `#quarto-content`, and carries no column class
    // in Q2 at all — so there is nothing to rewrite there today.
    //
    // Scope: `has_toc` means "the rendered TOC HTML is non-empty",
    // whereas Q1's `suggestColumn` asks `hasContents(kMarginSidebarId)`,
    // which is true for a `nav#TOC` element even with no entries. So a
    // `toc: true` page with no headings reads as right-margin-free here
    // and right-margin-used in Q1. That is the same deliberate
    // divergence the strand scopes out for `fullcontent` (the `404.html`
    // case, where Q2 is arguably the more correct of the two); this
    // extends it to the column suggestion.
    let mut main_column: Option<&str> = None;
    if page_layout_full {
        // `toc-left` is the *standalone* regime's flag
        // (`TocLocationTransform`); a website page with
        // `toc-location: left` gets `toc-in-sidebar` instead and the TOC
        // is merged into `rendered.navigation.sidebar` by
        // `SidebarRenderTransform` (which synthesizes a TOC-only
        // floating sidebar when no nav sidebar is configured). That case
        // is therefore already covered by the `sidebar` term below.
        let left_toc = has_toc
            && toc_relocated
            && meta
                .get_path(&["rendered", "navigation", "toc-left"])
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        let left_used = left_toc
            || meta
                .get_path(&["rendered", "navigation", "sidebar"])
                .and_then(|v| v.as_plain_text())
                .is_some_and(|s| !s.is_empty());
        // `#quarto-margin-sidebar` carries content only when the TOC
        // lands there, or when listing categories do.
        let right_used = has_margin_categories || (has_toc && !toc_relocated);
        let column = match (left_used, right_used) {
            (true, true) => "column-body",
            (true, false) => "column-page-right",
            (false, true) => "column-page-left",
            (false, false) => "column-page",
        };
        ctx.insert("main-column", TemplateValue::String(column.to_string()));
        main_column = Some(column);
    }

    // The prev/next strip is a sibling of `<main>` in `#quarto-content`,
    // as in Q1. `.page-columns .page-navigation` puts it in the grid row
    // under the content (`content-bottom / page-bottom`), so on a page
    // shorter than the window it sits at the bottom of the text column
    // and not right under the text. Under `page-layout: full` it follows
    // `<main>`'s column (Q1's `setMainColumn` lists `.page-navigation`).
    if let Some(nav) = meta
        .get_path(&["rendered", "navigation", "page_navigation"])
        .and_then(|v| v.as_plain_text())
        .filter(|s| !s.is_empty())
    {
        let nav = match main_column {
            Some(column) => nav.replacen(
                "<nav class=\"page-navigation\"",
                &format!("<nav class=\"page-navigation {column}\""),
                1,
            ),
            None => nav,
        };
        ctx.insert("page-navigation-html", TemplateValue::String(nav));
    }

    {
        let mut classes: Vec<String> = Vec::new();
        if let Some(base) = meta
            .get_path(&["rendered", "navigation", "body-classes"])
            .and_then(|v| v.as_plain_text())
            .filter(|s| !s.is_empty())
        {
            classes.push(base);
        }
        if let Some(user) = meta
            .get("body-classes")
            .and_then(|v| v.as_plain_text())
            .filter(|s| !s.is_empty())
        {
            classes.push(user);
        }
        // Q1: `!hasRightContent && !hasMarginContent && !hasToc`. Under
        // `page-layout: full` the main-column suggestion above is the
        // remedy instead — Q1 takes one route or the other, never both.
        //
        // A book page that asks for a TOC keeps the margin column even
        // when the chapter has no headings to list. Chapters with and
        // without headings then share one text column, so the page does
        // not jump sideways as the reader moves through the book. That is
        // Q1's behavior everywhere (its `hasToc` is true for an empty
        // `nav#TOC`); outside books Q2 keeps collapsing the column, the
        // divergence bd-no-toc-reserves-margin-column-s8nonx0w left in
        // place for pages such as `404.html`.
        let book_reserves_margin = !toc_relocated
            && meta
                .get("book")
                .is_some_and(|book| book.as_bool().is_none())
            && meta.get("toc").is_some_and(|toc| {
                toc.as_bool() == Some(true) || toc.as_plain_text().as_deref() == Some("auto")
            });
        if !has_toc && !has_margin_categories && !page_layout_full && !book_reserves_margin {
            classes.push("fullcontent".to_string());
        }
        let navbar_rendered = meta
            .get_path(&["rendered", "navigation", "navbar"])
            .and_then(|v| v.as_plain_text())
            .is_some_and(|s| !s.is_empty());
        if navbar_rendered {
            classes.push("nav-fixed".to_string());
        }
        // A class the author repeats (e.g. `body-classes: nav-fixed`)
        // appears once, at its first position.
        let mut seen = std::collections::HashSet::new();
        let joined = classes
            .iter()
            .flat_map(|c| c.split_whitespace())
            .filter(|tok| seen.insert(*tok))
            .collect::<Vec<_>>()
            .join(" ");
        let body_classes = append_color_mode_class(&joined, dark_theme_default.unwrap_or(false));
        ctx.insert("body-classes", TemplateValue::String(body_classes));
    }

    // Render with diagnostics so undefined-variable warnings (etc.)
    // surface to callers instead of being silently dropped (bd-xdnk).
    let (html, diagnostics) = template.render_with_diagnostics(&ctx);
    let html = html.map_err(|()| {
        crate::error::QuartoError::other(
            "Template evaluation failed (see diagnostics for details)".to_string(),
        )
    })?;
    Ok((html, diagnostics))
}

/// Set a template `$for(...)$`-style includes variable from the canonical
/// `meta.rendered.includes.<slot>` location.
///
/// `template_var` is the Pandoc-native template variable name (e.g.
/// `header-includes`). `slot` is the corresponding key under
/// `rendered.includes.*` (one of `"header"`, `"before-body"`,
/// `"after-body"`).
///
/// `IncludeResolveStage` writes flat string arrays at this location,
/// folding authored YAML keys, smart-include `{file:..}` / `{text:..}`
/// objects, and engine-contributed `PandocIncludes`. If the array is empty
/// or absent (resolve stage didn't run), the template variable is not set
/// — `$for(template_var)$` then produces no output.
/// The inline color-mode runtime (bd-0pic6 A4), embedded at build
/// time and injected into `<body>` via the `color-mode-script`
/// template variable when a dark theme variant exists.
const COLOR_MODE_JS: &str = include_str!("../resources/js/quarto-color-mode.js");

/// Append the active color-mode class (`quarto-light`, or
/// `quarto-dark` when the author-default variant is dark — Q1's
/// key-order rule) to a structural body-class string. Empty input →
/// the bare class; non-empty input → `"<structural> <class>"`.
/// Idempotent: a structural that already contains either color-mode
/// class is returned as-is.
///
/// bd-mtzry. The baked class reflects the AUTHOR default; the inline
/// color-mode runtime (A4) re-syncs it from the active stylesheet's
/// `data-mode` before first paint when a stored preference or
/// `respect-user-color-scheme` overrides the default.
fn append_color_mode_class(structural: &str, default_dark: bool) -> String {
    let class = if default_dark {
        "quarto-dark"
    } else {
        "quarto-light"
    };
    let already = structural
        .split_whitespace()
        .any(|tok| tok == "quarto-light" || tok == "quarto-dark");
    if already {
        structural.to_string()
    } else if structural.is_empty() {
        class.to_string()
    } else {
        format!("{structural} {class}")
    }
}

fn set_includes_list(
    ctx: &mut TemplateContext,
    template_var: &str,
    meta: &ConfigValue,
    slot: &str,
) {
    let Some(arr) = meta
        .get_path(&["rendered", "includes", slot])
        .and_then(|v| v.as_array())
    else {
        return;
    };
    if arr.is_empty() {
        return;
    }
    let list: Vec<TemplateValue> = arr
        .iter()
        .filter_map(|v| v.as_plain_text().map(TemplateValue::String))
        .collect();
    if !list.is_empty() {
        ctx.insert(template_var, TemplateValue::List(list));
    }
}

/// Render a document with external resources.
///
/// Uses the default (minimal) HTML template with the given CSS paths.
pub fn render_with_resources(
    body: &str,
    meta: &ConfigValue,
    css_paths: &[String],
) -> Result<(String, Vec<DiagnosticMessage>)> {
    let template = default_html_template()?;
    let css: Vec<LinkedResource> = css_paths.iter().map(LinkedResource::plain).collect();
    render_with_compiled_template(&template, body, meta, &css, &[])
}

/// Render a document with format-based template selection.
///
/// Selects the appropriate template (minimal or full) based on
/// the format configuration, and adds CSS resource paths to the context.
pub fn render_with_format(
    body: &str,
    meta: &ConfigValue,
    _format: &Format,
    css_paths: &[String],
) -> Result<(String, Vec<DiagnosticMessage>)> {
    let minimal = is_minimal_html(meta);
    let template = select_template(minimal)?;
    // This convenience API takes raw (untransformed) metadata, so run
    // the author/label normalization the pipeline's
    // AuthorsNormalizeTransform would otherwise provide — the full
    // template's title block consumes its derived fields
    // (`by-author`, `labels`, `rendered.has-title-block`,
    // `author-meta`).
    let mut meta = meta.clone();
    crate::transforms::normalize_authors_meta(&mut meta);
    let css: Vec<LinkedResource> = css_paths.iter().map(LinkedResource::plain).collect();
    render_with_compiled_template(&template, body, &meta, &css, &[])
}

/// Compile the appropriate built-in template (minimal or full) with a custom
/// partial resolver. Used when extension metadata provides `template-partials`
/// without a custom `template`.
///
/// The `source_context` is the document's `SourceContext`; partial files
/// loaded by the resolver are registered here so their FileIds resolve
/// back to source slices when diagnostics reference them (bd-xdnk).
pub fn compile_builtin_template_with_partials(
    meta: &ConfigValue,
    resolver: &impl PartialResolver,
    source_context: &mut quarto_source_map::SourceContext,
    dashboard: bool,
) -> Result<Template> {
    // User-supplied partials shadow the built-in ones (so a document
    // can override `title-block.html` Q1-style); built-ins resolve
    // anything the user didn't provide. A dashboard's own partials
    // (`title-block`, `_nav-container`) sit between the two.
    if dashboard {
        let dashboard_partials = dashboard_html_partials();
        let builtins = ChainedResolver::new(&dashboard_partials, builtin_html_partials());
        let chained = ChainedResolver::new(resolver, builtins);
        return Template::compile_with_resolver_and_context(
            DASHBOARD_HTML_TEMPLATE,
            std::path::Path::new("<builtin>.html"),
            &chained,
            0,
            source_context,
        )
        .map_err(|e| crate::error::QuartoError::other(e.to_string()));
    }
    let minimal = is_minimal_html(meta);
    let source = if minimal {
        MINIMAL_HTML_TEMPLATE
    } else {
        FULL_HTML_TEMPLATE
    };
    let chained = ChainedResolver::new(resolver, builtin_html_partials());
    Template::compile_with_resolver_and_context(
        source,
        std::path::Path::new("<builtin>.html"),
        &chained,
        0,
        source_context,
    )
    .map_err(|e| crate::error::QuartoError::other(e.to_string()))
}

/// Add metadata from the Pandoc AST to the template context, excluding specific keys.
fn add_metadata_to_context_except(meta: &ConfigValue, ctx: &mut TemplateContext, exclude: &[&str]) {
    if let ConfigValueKind::Map(entries) = &meta.value {
        for entry in entries {
            if !exclude.contains(&entry.key.as_str()) {
                let value = metadata_entry_to_template_value(&entry.key, &entry.value);
                ctx.insert(&entry.key, value);
            }
        }
    }
}

/// Extract CSS paths from document metadata.
fn extract_css_from_meta(meta: &ConfigValue) -> Option<Vec<TemplateValue>> {
    if let ConfigValueKind::Map(entries) = &meta.value {
        for entry in entries {
            if entry.key == "css" {
                // Try string first
                if let Some(s) = entry.value.as_str() {
                    return Some(vec![TemplateValue::String(s.to_string())]);
                }
                // Try inlines (YAML values like `css: custom.css` are often parsed as inlines)
                if let ConfigValueKind::PandocInlines(content) = &entry.value.value {
                    let text = inlines_to_text(content);
                    return Some(vec![TemplateValue::String(text)]);
                }
                // Try array
                if let ConfigValueKind::Array(items) = &entry.value.value {
                    return Some(items.iter().map(config_value_to_template_value).collect());
                }
                return Some(Vec::new());
            }
        }
    }
    None
}

/// Add metadata from the Pandoc AST to the template context.
fn add_metadata_to_context(meta: &ConfigValue, ctx: &mut TemplateContext) {
    if let ConfigValueKind::Map(entries) = &meta.value {
        for entry in entries {
            let value = metadata_entry_to_template_value(&entry.key, &entry.value);
            ctx.insert(&entry.key, value);
        }
    }
}

/// Title-block metadata fields whose inline/block Markdown is rendered to
/// HTML (rather than flattened to plain text) so that markup like code
/// spans and emphasis survives into the body title block.
///
/// `pagetitle` is deliberately *not* listed: it feeds the head `<title>`
/// element, where HTML tags are invalid. It is derived as plain text by
/// `derive_pagetitle` (pampa's `template::config_merge`) and must stay so.
/// Likewise `description-meta` (not listed): the head's
/// `<meta name="description">` consumes it, derived as plain text from
/// `description` by `MetadataNormalizeTransform` — the same
/// `description`/`description-meta` split Pandoc's HTML writer and
/// Q1's `html.template` use, which is what lets `description` itself
/// render rich in the title block.
///
/// `author`/`date` are out of scope for now (an author can be an object or
/// list, and also feeds `<meta>` attribute contexts that require plain
/// text); they continue to flatten via the generic conversion. See
/// strand bd-5706gcrq. (The *display* author list is separately
/// normalized into `by-author` by `AuthorsNormalizeTransform`.)
///
/// `abstract` is not listed here: it renders in *block* context (its
/// paragraphs become `<p>` elements, Q1 parity) via
/// [`titleblock_field_to_block_html`].
const RICH_TITLE_BLOCK_FIELDS: &[&str] = &["title", "subtitle", "description"];

/// Convert a metadata entry to a template value, honoring the rich
/// title-block allowlist. Allowlisted fields whose value is Pandoc
/// inlines/blocks are rendered to HTML; everything else (and every
/// non-allowlisted field) uses the generic plain-text conversion.
fn metadata_entry_to_template_value(key: &str, value: &ConfigValue) -> TemplateValue {
    if key == "abstract"
        && let Some(html) = titleblock_field_to_block_html(value)
    {
        return TemplateValue::String(html);
    }
    if RICH_TITLE_BLOCK_FIELDS.contains(&key)
        && let Some(html) = titleblock_field_to_html(value)
    {
        return TemplateValue::String(html);
    }
    // The head interpolates `description-meta` into `content="…"`
    // unescaped, so a `"` or `&` in the text must be escaped here (GH #1369).
    if key == "description-meta"
        && let TemplateValue::String(text) = config_value_to_template_value(value)
    {
        return TemplateValue::String(escape_html_attr(&text));
    }
    config_value_to_template_value(value)
}

/// Render a title-block field's Pandoc content to an HTML string.
///
/// Returns `None` for non-Pandoc values (scalars, arrays, maps, …) so the
/// caller falls back to the generic conversion. Uses the HTML writer's
/// default config, which emits no source-location annotations — the head
/// title block in the CLI render path is unannotated, and preview-path
/// annotations are tracked separately (bd-z37euevy).
fn titleblock_field_to_html(value: &ConfigValue) -> Option<String> {
    match &value.value {
        ConfigValueKind::PandocInlines(inlines) => {
            let mut out: Vec<u8> = Vec::new();
            pampa::writers::html::write_inlines_to(inlines, &mut out).ok()?;
            Some(String::from_utf8_lossy(&out).into_owned())
        }
        ConfigValueKind::PandocBlocks(blocks) => {
            let mut out: Vec<u8> = Vec::new();
            pampa::writers::html::write_blocks_to(blocks, &mut out).ok()?;
            Some(String::from_utf8_lossy(&out).into_owned())
        }
        _ => None,
    }
}

/// Render a title-block field's Pandoc content to HTML in **block**
/// context: paragraphs become `<p>` elements (Q1 title-block parity
/// for `abstract`). Inline content and scalar strings are wrapped in
/// a synthetic paragraph first.
fn titleblock_field_to_block_html(value: &ConfigValue) -> Option<String> {
    use quarto_pandoc_types::block::{Block, Paragraph};
    use quarto_pandoc_types::inline::{Inline, Str};

    let write = |blocks: &[Block]| -> Option<String> {
        let mut out: Vec<u8> = Vec::new();
        pampa::writers::html::write_blocks_to(blocks, &mut out).ok()?;
        Some(String::from_utf8_lossy(&out).into_owned())
    };

    match &value.value {
        ConfigValueKind::PandocBlocks(blocks) => write(blocks),
        ConfigValueKind::PandocInlines(inlines) => {
            let para = Block::Paragraph(Paragraph {
                content: inlines.clone(),
                source_info: value.source_info.clone(),
            });
            write(&[para])
        }
        _ => {
            let text = value.as_str()?;
            let para = Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: text.to_string(),
                    source_info: value.source_info.clone(),
                })],
                source_info: value.source_info.clone(),
            });
            write(&[para])
        }
    }
}

/// Convert a ConfigValue to a TemplateValue.
fn config_value_to_template_value(meta: &ConfigValue) -> TemplateValue {
    // Try string-like values first (handles Scalar(String), Path, Glob, Expr)
    if let Some(s) = meta.as_str() {
        return TemplateValue::String(s.to_string());
    }

    // Try boolean
    if let Some(b) = meta.as_bool() {
        return TemplateValue::Bool(b);
    }

    // Try integer
    if let Some(i) = meta.as_int() {
        return TemplateValue::String(i.to_string());
    }

    // Check for null
    if meta.is_null() {
        return TemplateValue::Null;
    }

    // Handle other variants
    match &meta.value {
        ConfigValueKind::PandocInlines(content) => {
            // Convert inlines to plain text for template use
            let text = inlines_to_text(content);
            TemplateValue::String(text)
        }
        ConfigValueKind::PandocBlocks(content) => {
            // Convert blocks to plain text for template use
            let text = blocks_to_text(content);
            TemplateValue::String(text)
        }
        ConfigValueKind::Array(items) => {
            let list_items: Vec<TemplateValue> =
                items.iter().map(config_value_to_template_value).collect();
            TemplateValue::List(list_items)
        }
        ConfigValueKind::Map(entries) => {
            let mut map = std::collections::HashMap::new();
            for entry in entries {
                let value = config_value_to_template_value(&entry.value);
                map.insert(entry.key.clone(), value);
            }
            TemplateValue::Map(map)
        }
        // Scalar variants already handled above (string, bool, int, null)
        // Path, Glob, Expr already handled by as_str()
        _ => TemplateValue::Null,
    }
}

/// Convert inlines to plain text.
fn inlines_to_text(inlines: &[quarto_pandoc_types::inline::Inline]) -> String {
    use quarto_pandoc_types::inline::{Inline, QuoteType};

    let mut result = String::new();
    for inline in inlines {
        match inline {
            Inline::Str(s) => result.push_str(&s.text),
            Inline::Space(_) => result.push(' '),
            Inline::SoftBreak(_) => result.push(' '),
            Inline::LineBreak(_) => result.push('\n'),
            Inline::Emph(e) => result.push_str(&inlines_to_text(&e.content)),
            Inline::Strong(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Underline(u) => result.push_str(&inlines_to_text(&u.content)),
            Inline::Strikeout(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Superscript(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Subscript(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::SmallCaps(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Quoted(q) => {
                // Curly quotes, as Pandoc's `stringify` writes them: a
                // straight `"` would end a `content="…"` attribute.
                let (open, close) = match q.quote_type {
                    QuoteType::SingleQuote => ('\u{2018}', '\u{2019}'),
                    QuoteType::DoubleQuote => ('\u{201C}', '\u{201D}'),
                };
                result.push(open);
                result.push_str(&inlines_to_text(&q.content));
                result.push(close);
            }
            Inline::Code(c) => result.push_str(&c.text),
            Inline::Math(m) => result.push_str(&m.text),
            Inline::Link(l) => result.push_str(&inlines_to_text(&l.content)),
            Inline::Image(i) => result.push_str(&inlines_to_text(&i.content)),
            Inline::Span(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Cite(c) => result.push_str(&inlines_to_text(&c.content)),
            Inline::Note(n) => result.push_str(&blocks_to_text(&n.content)),
            _ => {}
        }
    }
    result
}

/// Convert blocks to plain text.
fn blocks_to_text(blocks: &[quarto_pandoc_types::block::Block]) -> String {
    use quarto_pandoc_types::block::Block;

    let mut result = String::new();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            result.push('\n');
        }
        match block {
            Block::Plain(p) => result.push_str(&inlines_to_text(&p.content)),
            Block::Paragraph(p) => result.push_str(&inlines_to_text(&p.content)),
            Block::Header(h) => result.push_str(&inlines_to_text(&h.content)),
            Block::CodeBlock(c) => result.push_str(&c.text),
            Block::BlockQuote(b) => result.push_str(&blocks_to_text(&b.content)),
            Block::Div(d) => result.push_str(&blocks_to_text(&d.content)),
            Block::LineBlock(l) => {
                for line in &l.content {
                    result.push_str(&inlines_to_text(line));
                    result.push('\n');
                }
            }
            Block::OrderedList(o) => {
                for item in &o.content {
                    result.push_str(&blocks_to_text(item));
                    result.push('\n');
                }
            }
            Block::BulletList(b) => {
                for item in &b.content {
                    result.push_str(&blocks_to_text(item));
                    result.push('\n');
                }
            }
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::ConfigMapEntry;
    use quarto_pandoc_types::attr::{AttrSourceInfo, empty_attr};
    use quarto_pandoc_types::block::*;
    use quarto_pandoc_types::inline::*;
    use quarto_pandoc_types::{ListNumberDelim, ListNumberStyle};
    use quarto_source_map::{FileId, Location, Range, SourceInfo};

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

    #[test]
    fn test_default_template_compiles() {
        let result = default_html_template();
        assert!(result.is_ok());
    }

    #[test]
    fn test_render_simple_document() {
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "pagetitle".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_string("Test Document", dummy_source_info()),
            }],
            dummy_source_info(),
        );

        let body = "<p>Hello, World!</p>";
        let result = render_with_template(body, &meta);

        assert!(result.is_ok());
        let (html, _diags) = result.unwrap();
        assert!(html.contains("<title>Test Document</title>"));
        assert!(html.contains("<p>Hello, World!</p>"));
        assert!(html.contains("<!DOCTYPE html>"));
    }

    #[test]
    fn test_render_with_css() {
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "pagetitle".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("Test", dummy_source_info()),
                },
                ConfigMapEntry {
                    key: "css".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_array(
                        vec![
                            ConfigValue::new_string("style1.css", dummy_source_info()),
                            ConfigValue::new_string("style2.css", dummy_source_info()),
                        ],
                        dummy_source_info(),
                    ),
                },
            ],
            dummy_source_info(),
        );

        let body = "<p>Content</p>";
        let result = render_with_template(body, &meta);

        assert!(result.is_ok());
        let (html, _diags) = result.unwrap();
        assert!(html.contains(r#"<link rel="stylesheet" href="style1.css">"#));
        assert!(html.contains(r#"<link rel="stylesheet" href="style2.css">"#));
    }

    #[test]
    fn test_render_with_resources() {
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "pagetitle".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_string("Test", dummy_source_info()),
            }],
            dummy_source_info(),
        );

        let css_paths = vec!["lib/styles.css".to_string(), "lib/theme.css".to_string()];
        let result = render_with_resources("<p>Body</p>", &meta, &css_paths);

        assert!(result.is_ok());
        let (html, _diags) = result.unwrap();
        assert!(html.contains(r#"href="lib/styles.css"#));
        assert!(html.contains(r#"href="lib/theme.css"#));
    }

    #[test]
    fn test_render_with_resources_combines_css() {
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "pagetitle".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("Test", dummy_source_info()),
                },
                ConfigMapEntry {
                    key: "css".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("user.css", dummy_source_info()),
                },
            ],
            dummy_source_info(),
        );

        let css_paths = vec!["default.css".to_string()];
        let result = render_with_resources("<p>Body</p>", &meta, &css_paths);

        assert!(result.is_ok());
        let (html, _diags) = result.unwrap();
        // Both default and user CSS should be present
        assert!(html.contains("default.css"));
        assert!(html.contains("user.css"));
    }

    // === ConfigValue conversion tests ===

    #[test]
    fn test_config_value_conversion_string() {
        let meta = ConfigValue::new_string("test", dummy_source_info());
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::String("test".to_string()));
    }

    #[test]
    fn test_config_value_conversion_bool() {
        let meta = ConfigValue::new_bool(true, dummy_source_info());
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::Bool(true));
    }

    #[test]
    fn test_config_value_conversion_bool_false() {
        let meta = ConfigValue::new_bool(false, dummy_source_info());
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::Bool(false));
    }

    #[test]
    fn test_config_value_conversion_int() {
        // Test integer conversion via a map since ConfigValue doesn't expose direct int construction
        // The actual int handling is tested via the config_value_to_template_value function
        // when it encounters Scalar(Integer) in the AST
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "num".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_string("42", dummy_source_info()), // String representation
            }],
            dummy_source_info(),
        );
        let value = config_value_to_template_value(&meta);
        // Map conversion works
        match value {
            TemplateValue::Map(map) => {
                assert!(map.contains_key("num"));
            }
            _ => panic!("Expected Map"),
        }
    }

    #[test]
    fn test_config_value_conversion_null() {
        let meta = ConfigValue::null(dummy_source_info());
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::Null);
    }

    #[test]
    fn test_config_value_conversion_path() {
        let meta = ConfigValue::new_path("./data.csv".to_string(), dummy_source_info());
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::String("./data.csv".to_string()));
    }

    #[test]
    fn test_config_value_conversion_glob() {
        let meta = ConfigValue::new_glob("*.qmd".to_string(), dummy_source_info());
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::String("*.qmd".to_string()));
    }

    #[test]
    fn test_config_value_conversion_expr() {
        let meta = ConfigValue::new_expr("params$x".to_string(), dummy_source_info());
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::String("params$x".to_string()));
    }

    #[test]
    fn test_config_value_conversion_inlines() {
        let meta = ConfigValue::new_inlines(
            vec![
                Inline::Str(Str {
                    text: "Hello".to_string(),
                    source_info: dummy_source_info(),
                }),
                Inline::Space(Space {
                    source_info: dummy_source_info(),
                }),
                Inline::Str(Str {
                    text: "World".to_string(),
                    source_info: dummy_source_info(),
                }),
            ],
            dummy_source_info(),
        );
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::String("Hello World".to_string()));
    }

    #[test]
    fn test_config_value_conversion_blocks() {
        let meta = ConfigValue::new_blocks(
            vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "Test paragraph".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            dummy_source_info(),
        );
        let value = config_value_to_template_value(&meta);
        assert_eq!(value, TemplateValue::String("Test paragraph".to_string()));
    }

    #[test]
    fn test_config_value_conversion_list() {
        let meta = ConfigValue::new_array(
            vec![
                ConfigValue::new_string("a", dummy_source_info()),
                ConfigValue::new_string("b", dummy_source_info()),
            ],
            dummy_source_info(),
        );
        let value = config_value_to_template_value(&meta);
        match value {
            TemplateValue::List(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(items[0], TemplateValue::String("a".to_string()));
                assert_eq!(items[1], TemplateValue::String("b".to_string()));
            }
            _ => panic!("Expected List"),
        }
    }

    #[test]
    fn test_config_value_conversion_map() {
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "key1".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("value1", dummy_source_info()),
                },
                ConfigMapEntry {
                    key: "key2".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_bool(true, dummy_source_info()),
                },
            ],
            dummy_source_info(),
        );
        let value = config_value_to_template_value(&meta);
        match value {
            TemplateValue::Map(map) => {
                assert_eq!(map.len(), 2);
                assert_eq!(
                    map.get("key1"),
                    Some(&TemplateValue::String("value1".to_string()))
                );
                assert_eq!(map.get("key2"), Some(&TemplateValue::Bool(true)));
            }
            _ => panic!("Expected Map"),
        }
    }

    // === extract_css_from_meta tests ===

    #[test]
    fn test_extract_css_string() {
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "css".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_string("style.css", dummy_source_info()),
            }],
            dummy_source_info(),
        );
        let css = extract_css_from_meta(&meta);
        assert!(css.is_some());
        let css_list = css.unwrap();
        assert_eq!(css_list.len(), 1);
        assert_eq!(css_list[0], TemplateValue::String("style.css".to_string()));
    }

    #[test]
    fn test_extract_css_inlines() {
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "css".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_inlines(
                    vec![Inline::Str(Str {
                        text: "inline.css".to_string(),
                        source_info: dummy_source_info(),
                    })],
                    dummy_source_info(),
                ),
            }],
            dummy_source_info(),
        );
        let css = extract_css_from_meta(&meta);
        assert!(css.is_some());
        let css_list = css.unwrap();
        assert_eq!(css_list.len(), 1);
        assert_eq!(css_list[0], TemplateValue::String("inline.css".to_string()));
    }

    #[test]
    fn test_extract_css_array() {
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "css".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_array(
                    vec![
                        ConfigValue::new_string("a.css", dummy_source_info()),
                        ConfigValue::new_string("b.css", dummy_source_info()),
                    ],
                    dummy_source_info(),
                ),
            }],
            dummy_source_info(),
        );
        let css = extract_css_from_meta(&meta);
        assert!(css.is_some());
        let css_list = css.unwrap();
        assert_eq!(css_list.len(), 2);
    }

    #[test]
    fn test_extract_css_not_present() {
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "title".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_string("Test", dummy_source_info()),
            }],
            dummy_source_info(),
        );
        let css = extract_css_from_meta(&meta);
        assert!(css.is_none());
    }

    #[test]
    fn test_extract_css_null_value() {
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "css".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::null(dummy_source_info()),
            }],
            dummy_source_info(),
        );
        let css = extract_css_from_meta(&meta);
        // Returns empty vec for non-recognized css value
        assert!(css.is_some());
        assert!(css.unwrap().is_empty());
    }

    // === inlines_to_text tests ===

    #[test]
    fn test_inlines_to_text_soft_break() {
        let inlines = vec![
            Inline::Str(Str {
                text: "Line1".to_string(),
                source_info: dummy_source_info(),
            }),
            Inline::SoftBreak(SoftBreak {
                source_info: dummy_source_info(),
            }),
            Inline::Str(Str {
                text: "Line2".to_string(),
                source_info: dummy_source_info(),
            }),
        ];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "Line1 Line2");
    }

    #[test]
    fn test_inlines_to_text_line_break() {
        let inlines = vec![
            Inline::Str(Str {
                text: "Line1".to_string(),
                source_info: dummy_source_info(),
            }),
            Inline::LineBreak(LineBreak {
                source_info: dummy_source_info(),
            }),
            Inline::Str(Str {
                text: "Line2".to_string(),
                source_info: dummy_source_info(),
            }),
        ];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "Line1\nLine2");
    }

    #[test]
    fn test_inlines_to_text_emph() {
        let inlines = vec![Inline::Emph(Emph {
            content: vec![Inline::Str(Str {
                text: "emphasized".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "emphasized");
    }

    #[test]
    fn test_inlines_to_text_strong() {
        let inlines = vec![Inline::Strong(Strong {
            content: vec![Inline::Str(Str {
                text: "bold".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "bold");
    }

    #[test]
    fn test_inlines_to_text_underline() {
        let inlines = vec![Inline::Underline(Underline {
            content: vec![Inline::Str(Str {
                text: "underlined".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "underlined");
    }

    #[test]
    fn test_inlines_to_text_strikeout() {
        let inlines = vec![Inline::Strikeout(Strikeout {
            content: vec![Inline::Str(Str {
                text: "struck".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "struck");
    }

    #[test]
    fn test_inlines_to_text_superscript() {
        let inlines = vec![Inline::Superscript(Superscript {
            content: vec![Inline::Str(Str {
                text: "2".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "2");
    }

    #[test]
    fn test_inlines_to_text_subscript() {
        let inlines = vec![Inline::Subscript(Subscript {
            content: vec![Inline::Str(Str {
                text: "i".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "i");
    }

    #[test]
    fn test_inlines_to_text_smallcaps() {
        let inlines = vec![Inline::SmallCaps(SmallCaps {
            content: vec![Inline::Str(Str {
                text: "smallcaps".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "smallcaps");
    }

    #[test]
    fn test_inlines_to_text_quoted() {
        let inlines = vec![Inline::Quoted(Box::new(Quoted {
            quote_type: QuoteType::DoubleQuote,
            content: vec![Inline::Str(Str {
                text: "quoted".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        }))];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "\u{201C}quoted\u{201D}");
    }

    #[test]
    fn test_inlines_to_text_single_quoted() {
        let inlines = vec![Inline::Quoted(Box::new(Quoted {
            quote_type: QuoteType::SingleQuote,
            content: vec![Inline::Str(Str {
                text: "quoted".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        }))];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "\u{2018}quoted\u{2019}");
    }

    /// GH #1369: `description-meta` lands in `content="…"`, so a `"` or
    /// `&` in it must be attribute-escaped to keep the tag well formed.
    #[test]
    fn test_description_meta_is_attribute_escaped() {
        let value = ConfigValue::new_string("Uses \"x\" & <more>.", dummy_source_info());
        assert_eq!(
            metadata_entry_to_template_value("description-meta", &value),
            TemplateValue::String("Uses &quot;x&quot; &amp; &lt;more>.".to_string())
        );
        // Other plain-text fields keep the generic, unescaped conversion.
        assert_eq!(
            metadata_entry_to_template_value("keywords", &value),
            TemplateValue::String("Uses \"x\" & <more>.".to_string())
        );
    }

    #[test]
    fn test_inlines_to_text_code() {
        let inlines = vec![Inline::Code(Box::new(Code {
            attr: quarto_pandoc_types::attr::Attr::default(),
            text: "code()".to_string(),
            source_info: dummy_source_info(),
            attr_source: quarto_pandoc_types::attr::AttrSourceInfo::empty(),
        }))];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "code()");
    }

    #[test]
    fn test_inlines_to_text_math() {
        let inlines = vec![Inline::Math(Box::new(Math {
            math_type: MathType::InlineMath,
            text: "x^2".to_string(),
            source_info: dummy_source_info(),
            text_source: None,
        }))];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "x^2");
    }

    #[test]
    fn test_inlines_to_text_link() {
        let inlines = vec![Inline::Link(Box::new(Link {
            attr: quarto_pandoc_types::attr::Attr::default(),
            content: vec![Inline::Str(Str {
                text: "link text".to_string(),
                source_info: dummy_source_info(),
            })],
            target: ("https://example.com".to_string(), String::new()),
            source_info: dummy_source_info(),
            attr_source: quarto_pandoc_types::attr::AttrSourceInfo::empty(),
            target_source: quarto_pandoc_types::attr::TargetSourceInfo::empty(),
        }))];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "link text");
    }

    #[test]
    fn test_inlines_to_text_span() {
        let inlines = vec![Inline::Span(Box::new(Span {
            attr: quarto_pandoc_types::attr::Attr::default(),
            content: vec![Inline::Str(Str {
                text: "span content".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: quarto_pandoc_types::attr::AttrSourceInfo::empty(),
        }))];
        let text = inlines_to_text(&inlines);
        assert_eq!(text, "span content");
    }

    // === blocks_to_text tests ===

    #[test]
    fn test_blocks_to_text_plain() {
        let blocks = vec![Block::Plain(Plain {
            content: vec![Inline::Str(Str {
                text: "plain text".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = blocks_to_text(&blocks);
        assert_eq!(text, "plain text");
    }

    #[test]
    fn test_blocks_to_text_paragraph() {
        let blocks = vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "paragraph".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = blocks_to_text(&blocks);
        assert_eq!(text, "paragraph");
    }

    #[test]
    fn test_blocks_to_text_header() {
        let blocks = vec![Block::Header(Box::new(Header {
            level: 1,
            attr: quarto_pandoc_types::attr::Attr::default(),
            content: vec![Inline::Str(Str {
                text: "Heading".to_string(),
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: quarto_pandoc_types::attr::AttrSourceInfo::empty(),
        }))];
        let text = blocks_to_text(&blocks);
        assert_eq!(text, "Heading");
    }

    #[test]
    fn test_blocks_to_text_code_block() {
        let blocks = vec![Block::CodeBlock(Box::new(CodeBlock {
            attr: quarto_pandoc_types::attr::Attr::default(),
            text: "fn main() {}".to_string(),
            source_info: dummy_source_info(),
            attr_source: quarto_pandoc_types::attr::AttrSourceInfo::empty(),
        }))];
        let text = blocks_to_text(&blocks);
        assert_eq!(text, "fn main() {}");
    }

    #[test]
    fn test_blocks_to_text_blockquote() {
        let blocks = vec![Block::BlockQuote(BlockQuote {
            content: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "quoted".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
        })];
        let text = blocks_to_text(&blocks);
        assert_eq!(text, "quoted");
    }

    #[test]
    fn test_blocks_to_text_div() {
        let blocks = vec![Block::Div(Box::new(Div {
            attr: quarto_pandoc_types::attr::Attr::default(),
            content: vec![Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "div content".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })],
            source_info: dummy_source_info(),
            attr_source: quarto_pandoc_types::attr::AttrSourceInfo::empty(),
        }))];
        let text = blocks_to_text(&blocks);
        assert_eq!(text, "div content");
    }

    #[test]
    fn test_blocks_to_text_lineblock() {
        let blocks = vec![Block::LineBlock(LineBlock {
            content: vec![
                vec![Inline::Str(Str {
                    text: "Line 1".to_string(),
                    source_info: dummy_source_info(),
                })],
                vec![Inline::Str(Str {
                    text: "Line 2".to_string(),
                    source_info: dummy_source_info(),
                })],
            ],
            source_info: dummy_source_info(),
        })];
        let text = blocks_to_text(&blocks);
        assert!(text.contains("Line 1"));
        assert!(text.contains("Line 2"));
    }

    #[test]
    fn test_blocks_to_text_ordered_list() {
        let blocks = vec![Block::OrderedList(Box::new(OrderedList {
            attr: (1, ListNumberStyle::Default, ListNumberDelim::Default),
            content: vec![vec![Block::Plain(Plain {
                content: vec![Inline::Str(Str {
                    text: "Item 1".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })]],
            source_info: dummy_source_info(),
        }))];
        let text = blocks_to_text(&blocks);
        assert!(text.contains("Item 1"));
    }

    #[test]
    fn test_blocks_to_text_bullet_list() {
        let blocks = vec![Block::BulletList(BulletList {
            content: vec![vec![Block::Plain(Plain {
                content: vec![Inline::Str(Str {
                    text: "Bullet".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            })]],
            source_info: dummy_source_info(),
        })];
        let text = blocks_to_text(&blocks);
        assert!(text.contains("Bullet"));
    }

    #[test]
    fn test_blocks_to_text_multiple() {
        let blocks = vec![
            Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "Para 1".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            }),
            Block::Paragraph(Paragraph {
                content: vec![Inline::Str(Str {
                    text: "Para 2".to_string(),
                    source_info: dummy_source_info(),
                })],
                source_info: dummy_source_info(),
            }),
        ];
        let text = blocks_to_text(&blocks);
        assert!(text.contains("Para 1"));
        assert!(text.contains("Para 2"));
        // Should have newline between blocks
        assert!(text.contains('\n'));
    }

    // === Template compilation tests ===

    #[test]
    fn test_minimal_template_compiles() {
        let template = minimal_html_template();
        assert!(template.is_ok());
    }

    #[test]
    fn test_full_template_compiles() {
        let template = full_html_template();
        assert!(template.is_ok());
    }

    // === Template selection tests ===

    #[test]
    fn test_select_template_default_is_full() {
        let template = select_template(false).unwrap();

        // Render with minimal context to verify it's the full template
        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Hello</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        let html = template.render(&ctx).unwrap();

        // Full template has quarto-content and main wrapper
        assert!(html.contains("quarto-content"));
        assert!(html.contains("<main class=\"content\""));
    }

    #[test]
    fn test_select_template_minimal_true() {
        let template = select_template(true).unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Hello</p>".to_string()));
        let html = template.render(&ctx).unwrap();

        // Minimal template does NOT have quarto-content
        assert!(!html.contains("quarto-content"));
        assert!(!html.contains("<main class=\"content\""));
        // But does have body
        assert!(html.contains("<body>"));
        assert!(html.contains("<p>Hello</p>"));
    }

    #[test]
    fn test_select_template_not_minimal_uses_full() {
        let template = select_template(false).unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Hello</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        let html = template.render(&ctx).unwrap();

        // Full template
        assert!(html.contains("quarto-content"));
    }

    // === Full template structure tests ===

    #[test]
    fn test_full_template_title_block() {
        let template = full_html_template().unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert("title", TemplateValue::String("My Document".to_string()));
        ctx.insert("subtitle", TemplateValue::String("A Subtitle".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        // The title-block partial gates on the flag the pipeline's
        // AuthorsNormalizeTransform derives.
        let mut rendered = std::collections::HashMap::new();
        rendered.insert("has-title-block".to_string(), TemplateValue::Bool(true));
        ctx.insert("rendered", TemplateValue::Map(rendered));

        let html = template.render(&ctx).unwrap();

        assert!(html.contains("<header id=\"title-block-header\""));
        assert!(html.contains("<h1 class=\"title\">My Document</h1>"));
        assert!(html.contains("<p class=\"subtitle lead\">A Subtitle</p>"));
    }

    #[test]
    fn test_full_template_no_title_block_without_title() {
        let template = full_html_template().unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        // No title set

        let html = template.render(&ctx).unwrap();

        // No title block header without title
        assert!(!html.contains("<header id=\"title-block-header\""));
        // But still has quarto-content wrapper
        assert!(html.contains("quarto-content"));
    }

    #[test]
    fn test_full_template_metadata() {
        let template = full_html_template().unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        // The head's author tag iterates the normalized `author-meta`
        // list (one <meta> per author), not the raw `author` value.
        ctx.insert(
            "author-meta",
            TemplateValue::List(vec![TemplateValue::String("Jane Doe".to_string())]),
        );
        // The head's dcterms.date consumes the ISO `date-meta` derived
        // by normalize_dates (never the possibly-formatted
        // `date` itself — bd-13f821l5).
        ctx.insert("date-meta", TemplateValue::String("2024-01-15".to_string()));
        // Keywords arrive as a list (YAML `keywords: [rust, quarto]`);
        // the head meta joins them with ", ". The description meta
        // consumes the plain-text `description-meta` derived by
        // MetadataNormalizeTransform, never the (possibly rich)
        // `description` itself.
        ctx.insert(
            "keywords",
            TemplateValue::List(vec![
                TemplateValue::String("rust".to_string()),
                TemplateValue::String("quarto".to_string()),
            ]),
        );
        ctx.insert(
            "description-meta",
            TemplateValue::String("A sample document".to_string()),
        );
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));

        let html = template.render(&ctx).unwrap();

        assert!(html.contains("<meta name=\"author\" content=\"Jane Doe\">"));
        assert!(html.contains("<meta name=\"dcterms.date\" content=\"2024-01-15\">"));
        assert!(html.contains("<meta name=\"keywords\" content=\"rust, quarto\">"));
        assert!(html.contains("<meta name=\"description\" content=\"A sample document\">"));
    }

    #[test]
    fn test_full_template_generator_meta() {
        let template = full_html_template().unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert("version", TemplateValue::String("1.2.3".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));

        let html = template.render(&ctx).unwrap();

        assert!(html.contains("<meta name=\"generator\" content=\"quarto-rust-1.2.3\">"));
    }

    #[test]
    fn test_full_template_page_layout_class() {
        let template = full_html_template().unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("full".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));

        let html = template.render(&ctx).unwrap();

        assert!(html.contains("page-layout-full"));
    }

    #[test]
    fn test_full_template_body_classes() {
        let template = full_html_template().unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert(
            "body-classes",
            TemplateValue::String("my-class another-class".to_string()),
        );
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));

        let html = template.render(&ctx).unwrap();

        // body-classes is the full class list — no hardcoded `fullcontent` prefix.
        assert!(html.contains("<body class=\"my-class another-class\">"));
    }

    #[test]
    fn test_full_template_default_body_class_is_fullcontent() {
        // No sidebar, no TOC → `render_with_compiled_template` falls back to
        // `fullcontent`. That mixin lets the body content span more of the
        // page since there's nothing in the right margin to make room for.
        //
        // bd-mtzry: the color-mode class `quarto-light` is appended so
        // theme-conditional CSS can key off `body.quarto-light` (matches
        // Quarto 1's default body class).
        let template = full_html_template().unwrap();
        let meta = ConfigValue::null(dummy_source_info());

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<body class=\"fullcontent quarto-light\">"),
            "expected default body class `fullcontent quarto-light`; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// When a page has a TOC but no sidebar, the body must NOT get the
    /// `fullcontent` class — that mixin's margin segments are sized at
    /// `0.14 * margin-width` each, giving a ~70px TOC column that
    /// overflows horizontally. The default (no-class) layout
    /// (`page-columns-default-wide`) has a `minmax(0.3*mw, 0.58*mw)`
    /// margin-seg2 that leaves room for the TOC. Mirrors TS Quarto's
    /// `format-html-bootstrap.ts` body-class logic.
    #[test]
    fn test_full_template_toc_present_yields_empty_body_class() {
        let template = full_html_template().unwrap();

        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "toc"],
            ConfigValue::new_string("<nav id=\"TOC\"></nav>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        // bd-mtzry: even when the structural classes drop to empty,
        // `quarto-light` still appears so theme-conditional CSS keys
        // off `body.quarto-light` (matches Q1's default body class).
        assert!(
            html.contains("<body class=\"quarto-light\">"),
            "expected body class `quarto-light` when TOC present and no body-classes; got: {}",
            &html[..html.len().min(800)]
        );
        assert!(
            !html.contains("<body class=\"fullcontent"),
            "must NOT use `fullcontent` class when a TOC is rendered (margins too narrow); got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-mtzry: even when the caller supplies an explicit `body-classes`
    /// (e.g. via metadata or `SidebarRenderTransform`), the color-mode
    /// class is still appended. Quarto 1 always emits a `quarto-light` /
    /// `quarto-dark` class so theme-conditional CSS works regardless of
    /// the structural class. Today only `quarto-light` is emitted
    /// (light/dark theme support is tracked elsewhere).
    #[test]
    fn test_full_template_color_mode_class_appended_to_user_body_classes() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "body-classes"],
            ConfigValue::new_string("docked", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            // No TOC and no margin content, so the structural base also
            // picks up `fullcontent` since
            // bd-no-toc-reserves-margin-column-s8nonx0w.
            html.contains("<body class=\"docked fullcontent quarto-light\">"),
            "expected user body-classes + quarto-light; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-ersobfbt: when a navbar is rendered, the fixed header
    /// (`#quarto-header.fixed-top`) needs the `body.nav-fixed` padding
    /// compensation, so `nav-fixed` joins the body class list. Q1 sets
    /// it in a DOM postprocessor keyed on `#quarto-header.fixed-top
    /// nav.navbar` (`website-navigation.ts:546-554`); q2 keys on the
    /// same condition — a non-empty `rendered.navigation.navbar` — at
    /// the body-class compose point. Navbar-only page (no sidebar, no
    /// TOC): structural fallback is `fullcontent`, and `nav-fixed`
    /// appends after it, before the color-mode class.
    #[test]
    fn test_full_template_nav_fixed_appended_when_navbar_rendered() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "navbar"],
            ConfigValue::new_string("<nav class=\"navbar\">N</nav>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<body class=\"fullcontent nav-fixed quarto-light\">"),
            "navbar present must append nav-fixed to the structural class; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-ersobfbt: `nav-fixed` accumulates onto sidebar-produced body
    /// classes rather than replacing them (matching Q1's postprocessor,
    /// which classList.add's nav-sidebar, floating, then nav-fixed).
    ///
    /// This fixture renders no TOC and no margin content, so since
    /// bd-no-toc-reserves-margin-column-s8nonx0w it also picks up
    /// `fullcontent` — the class that used to be unreachable for any
    /// page in a sidebar.
    #[test]
    fn test_full_template_nav_fixed_composes_with_sidebar_body_classes() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "body-classes"],
            ConfigValue::new_string("nav-sidebar floating", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "navbar"],
            ConfigValue::new_string("<nav class=\"navbar\">N</nav>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains(
                "<body class=\"nav-sidebar floating fullcontent nav-fixed quarto-light\">"
            ),
            "nav-fixed must accumulate onto sidebar body classes; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 1: `fullcontent`
    /// and the sidebar-supplied structural classes are orthogonal.
    /// Q1 decides `fullcontent` purely on whether the right margin has
    /// content (`format-html-bootstrap.ts:1044-1071`) and `classList.add`s
    /// it on top of whatever the navigation postprocessor already put
    /// there, producing `nav-sidebar docked nav-fixed fullcontent`.
    /// Q2 used to `match` on `(from_meta, has_toc)`, so a page in a
    /// sidebar could never reach the `fullcontent` arm and kept ~150-200px
    /// of empty right margin reserved.
    #[test]
    fn test_full_template_fullcontent_composes_with_sidebar_body_classes() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "body-classes"],
            ConfigValue::new_string("nav-sidebar docked", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "navbar"],
            ConfigValue::new_string("<nav class=\"navbar\">N</nav>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<body class=\"nav-sidebar docked fullcontent nav-fixed quarto-light\">"),
            "a sidebar page with no TOC must still get `fullcontent`; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 1 (negative): a
    /// sidebar page that *does* render a TOC occupies the right margin,
    /// so `fullcontent` must stay off — the same rule that already held
    /// for sidebar-less pages.
    #[test]
    fn test_full_template_no_fullcontent_with_sidebar_and_toc() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "body-classes"],
            ConfigValue::new_string("nav-sidebar docked", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "toc"],
            ConfigValue::new_string("<ul><li>x</li></ul>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<body class=\"nav-sidebar docked quarto-light\">"),
            "a sidebar page with a TOC keeps the default wide-margin grid; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 1: the TOC is not
    /// the only thing that can occupy the right margin. Listing
    /// categories render into `#quarto-margin-sidebar` too, so a page
    /// with `toc: false` plus margin categories must not collapse the
    /// column out from under them. Q1's condition is
    /// `!hasRightContent && !hasMarginContent && !hasToc`.
    #[test]
    fn test_full_template_no_fullcontent_with_margin_categories() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "margin_categories"],
            ConfigValue::new_string(
                "<div class=\"quarto-listing-category\">C</div>",
                dummy_source_info(),
            ),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<body class=\"quarto-light\">"),
            "margin categories occupy the right margin, so no `fullcontent`; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 2: under
    /// `page-layout: full` the left sidebar is occupied and the right
    /// margin is not, so `<main>` spans from the content start to the
    /// page end (Q1's `suggestColumn` → `column-page-right`). The body
    /// keeps the default grid: Q1 applies one remedy or the other, never
    /// both.
    #[test]
    fn test_full_template_full_layout_main_column_page_right() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["page-layout"],
            ConfigValue::new_string("full", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "body-classes"],
            ConfigValue::new_string("nav-sidebar docked", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "sidebar"],
            ConfigValue::new_string("<nav id=\"quarto-sidebar\">S</nav>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content column-page-right\""),
            "full layout with an occupied left margin only → column-page-right; got: {}",
            &html[..html.len().min(2000)]
        );
        assert!(
            html.contains("<body class=\"nav-sidebar docked quarto-light\">"),
            "full layout takes the main-column remedy, not `fullcontent`; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 2: neither margin
    /// occupied → `<main>` spans the whole page.
    #[test]
    fn test_full_template_full_layout_main_column_page() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["page-layout"],
            ConfigValue::new_string("full", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content column-page\""),
            "full layout with both margins free → column-page; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 2: both margins
    /// occupied → `<main>` stays in the body column.
    #[test]
    fn test_full_template_full_layout_main_column_body() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["page-layout"],
            ConfigValue::new_string("full", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "sidebar"],
            ConfigValue::new_string("<nav id=\"quarto-sidebar\">S</nav>", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "toc"],
            ConfigValue::new_string("<ul><li>x</li></ul>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content column-body\""),
            "full layout with both margins occupied → column-body; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 2: right margin
    /// occupied and left free → `<main>` spans leftward.
    #[test]
    fn test_full_template_full_layout_main_column_page_left() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["page-layout"],
            ConfigValue::new_string("full", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "toc"],
            ConfigValue::new_string("<ul><li>x</li></ul>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content column-page-left\""),
            "full layout with an occupied right margin only → column-page-left; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 2: a relocated TOC
    /// (`toc-location: left`) leaves the right margin free and occupies
    /// the left one, so the column suggestion follows the *rendered*
    /// placement rather than the mere presence of a TOC.
    #[test]
    fn test_full_template_full_layout_main_column_with_left_toc() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["page-layout"],
            ConfigValue::new_string("full", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "toc"],
            ConfigValue::new_string("<ul><li>x</li></ul>", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "toc-relocated"],
            ConfigValue::new_bool(true, dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "toc-left"],
            ConfigValue::new_bool(true, dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content column-page-right\""),
            "a left-relocated TOC occupies the left margin only; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w GAP 2 (negative): the
    /// column suggestion is a `page-layout: full` feature. An article
    /// page keeps a bare `main.content` and reclaims the margin through
    /// `fullcontent` on the body instead.
    #[test]
    fn test_full_template_article_layout_sets_no_main_column() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "sidebar"],
            ConfigValue::new_string("<nav id=\"quarto-sidebar\">S</nav>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content\""),
            "article layout leaves `<main>` uncolumned; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w: the banner title must
    /// track `<main>`'s suggested column. `.page-columns > *` and
    /// `.page-columns .column-body` resolve to the same
    /// `body-content-start / body-content-end` tracks, so a banner left
    /// at `column-body` while `<main>` moves would be visibly
    /// misaligned — and the default blog scaffold
    /// (`quarto-project-create`'s `website/blog/index.qmd.template`) is
    /// exactly `page-layout: full` + `title-block-banner` + margin
    /// categories. Q1 keeps the pair together via `setMainColumn`'s
    /// `.quarto-title-banner .quarto-title` selector.
    #[test]
    fn test_full_template_banner_title_tracks_main_column() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["page-layout"],
            ConfigValue::new_string("full", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "has-title-block"],
            ConfigValue::new_bool(true, dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "title-block-banner"],
            ConfigValue::new_bool(true, dummy_source_info()),
        );
        // Listing categories occupy the right margin; the left is free.
        meta.insert_path(
            &["rendered", "navigation", "margin_categories"],
            ConfigValue::new_string(
                "<div class=\"quarto-listing-category\">C</div>",
                dummy_source_info(),
            ),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content column-page-left"),
            "right margin occupied, left free → column-page-left; got: {}",
            &html[..html.len().min(2000)]
        );
        assert!(
            html.contains("<div class=\"quarto-title column-page-left\">"),
            "banner title must carry the same column as `<main>`; got: {}",
            &html[..html.len().min(2000)]
        );
        assert!(
            !html.contains("<div class=\"quarto-title column-body\">"),
            "banner title must not stay at column-body under full layout; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w: on every other layout
    /// the banner keeps Q1's `column-body`, since `$main-column$` is
    /// unset and the `$else$` branch supplies the default.
    #[test]
    fn test_full_template_banner_title_column_body_on_article_layout() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "has-title-block"],
            ConfigValue::new_bool(true, dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "title-block-banner"],
            ConfigValue::new_bool(true, dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<div class=\"quarto-title column-body\">"),
            "article layout keeps the banner at column-body; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-no-toc-reserves-margin-column-s8nonx0w: `main-column` is
    /// computed, never author-settable — it is excluded from the
    /// metadata copied into the template context, so a stray front
    /// matter key cannot reach `$main-column$`. (Q1 offers no such
    /// override.)
    #[test]
    fn test_full_template_main_column_not_settable_from_metadata() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["main-column"],
            ConfigValue::new_string("column-screen", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<main class=\"content\""),
            "author metadata must not reach `$main-column$`; got: {}",
            &html[..html.len().min(2000)]
        );
    }

    /// bd-ersobfbt: a secondary-nav-only page (sidebar site with no
    /// navbar) gets the `#quarto-header` wrapper but NOT `nav-fixed` —
    /// Q1's postprocessor requires a `nav.navbar` descendant, so
    /// sidebar-only sites get no static padding pre-guess.
    #[test]
    fn test_full_template_no_nav_fixed_without_navbar() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["rendered", "navigation", "secondary-nav"],
            ConfigValue::new_string(
                "<nav class=\"quarto-secondary-nav\">S</nav>",
                dummy_source_info(),
            ),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<header id=\"quarto-header\""),
            "secondary nav alone still gets the header wrapper; got: {}",
            &html[..html.len().min(800)]
        );
        assert!(
            !html.contains("nav-fixed"),
            "no navbar → no nav-fixed body class; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// bd-website-announcement-w1gtpzki: an announcement alone opens the
    /// `#quarto-header` (Q1's `nav.announcement` gate term), at either
    /// position. Like the secondary-nav-only case, no navbar means no
    /// `nav-fixed` (Q1's postprocessor keys on `nav.navbar`).
    #[test]
    fn test_full_template_announcement_alone_opens_header() {
        let template = full_html_template().unwrap();
        for key in ["announcement-above", "announcement-below"] {
            let mut meta = ConfigValue::null(dummy_source_info());
            meta.insert_path(
                &["rendered", "navigation", key],
                ConfigValue::new_string(
                    "<div id=\"quarto-announcement\">A</div>",
                    dummy_source_info(),
                ),
            );

            let (html, _diags) =
                render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[])
                    .unwrap();

            assert!(
                html.contains("<header id=\"quarto-header\" class=\"headroom fixed-top\">\n<div id=\"quarto-announcement\">A</div>\n</header>"),
                "{key}: announcement alone gets the header wrapper; got: {}",
                &html[..html.len().min(1200)]
            );
            assert!(
                !html.contains("nav-fixed"),
                "{key}: no navbar → no nav-fixed"
            );
        }
    }

    /// bd-website-announcement-w1gtpzki: Q1 order inside the header —
    /// `above` before the navbar, `below` after the secondary nav.
    #[test]
    fn test_full_template_announcement_positions_around_navbar() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        for (key, html) in [
            ("navbar", "<nav class=\"navbar\">N</nav>"),
            (
                "secondary-nav",
                "<nav class=\"quarto-secondary-nav\">S</nav>",
            ),
            ("announcement-above", "<div>ABOVE</div>"),
            ("announcement-below", "<div>BELOW</div>"),
        ] {
            meta.insert_path(
                &["rendered", "navigation", key],
                ConfigValue::new_string(html, dummy_source_info()),
            );
        }

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        let pos = |needle: &str| {
            html.find(needle)
                .unwrap_or_else(|| panic!("{needle} missing in {html}"))
        };
        assert!(pos("<header id=\"quarto-header\"") < pos("ABOVE"));
        assert!(pos("ABOVE") < pos("<nav class=\"navbar\">"));
        assert!(pos("<nav class=\"quarto-secondary-nav\">") < pos("BELOW"));
        assert!(pos("BELOW") < pos("</header>"));
    }

    /// GH #1218: a user-supplied top-level `body-classes` is added to
    /// the computed layout classes, as in Q1, instead of replacing them:
    /// the theme's CSS and JS select on `nav-fixed`, `fullcontent` and
    /// `quarto-light`.
    #[test]
    fn test_full_template_user_body_classes_add_to_computed_classes() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["body-classes"],
            ConfigValue::new_string("my-page", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "navbar"],
            ConfigValue::new_string("<nav class=\"navbar\">N</nav>", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<body class=\"my-page fullcontent nav-fixed quarto-light\">"),
            "user body-classes must join the computed classes; got: {}",
            &html[..html.len().min(800)]
        );
    }

    /// GH #1218: the user classes sit after the sidebar's structural
    /// base, and a class the user repeats from the computed list is
    /// emitted once.
    #[test]
    fn test_full_template_user_body_classes_with_sidebar_dedup() {
        let template = full_html_template().unwrap();
        let mut meta = ConfigValue::null(dummy_source_info());
        meta.insert_path(
            &["body-classes"],
            ConfigValue::new_string("doc-reference fullcontent", dummy_source_info()),
        );
        meta.insert_path(
            &["rendered", "navigation", "body-classes"],
            ConfigValue::new_string("nav-sidebar docked", dummy_source_info()),
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>Content</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains(
                "<body class=\"nav-sidebar docked doc-reference fullcontent quarto-light\">"
            ),
            "expected sidebar base, then user classes, deduplicated; got: {}",
            &html[..html.len().min(800)]
        );
    }

    #[test]
    fn test_full_template_no_sidebar_wrapper() {
        // Sidebar HTML must appear as a direct child of #quarto-content,
        // not inside a `<div id="quarto-sidebar-container">` wrapper.
        // The SCSS rules in resources/scss target `#quarto-sidebar`
        // directly as a grid child; a wrapper would intercept the
        // grid placement.
        use std::collections::HashMap;

        let template = full_html_template().unwrap();

        let mut nav_map = HashMap::new();
        nav_map.insert(
            "sidebar".to_string(),
            TemplateValue::String(
                "<nav id=\"quarto-sidebar\" class=\"sidebar sidebar-navigation sidebar-floating\"><span>SIDEBAR_BODY</span></nav>"
                    .to_string(),
            ),
        );
        let mut rendered_map = HashMap::new();
        rendered_map.insert("navigation".to_string(), TemplateValue::Map(nav_map));

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        ctx.insert("rendered", TemplateValue::Map(rendered_map));

        let html = template.render(&ctx).unwrap();

        // Sidebar HTML rendered.
        assert!(
            html.contains("<nav id=\"quarto-sidebar\""),
            "expected sidebar HTML in output; got: {}",
            html
        );
        // No wrapper div.
        assert!(
            !html.contains("quarto-sidebar-container"),
            "wrapper div should be gone; got: {}",
            html
        );
        assert!(
            !html.contains("class=\"sidebar-column\""),
            "sidebar-column class should be gone; got: {}",
            html
        );

        // The sidebar must appear *between* `<div id="quarto-content"` and
        // `<main`. That confirms it's a direct grid child of #quarto-content,
        // not nested inside <main> or anywhere else.
        let content_idx = html
            .find("id=\"quarto-content\"")
            .expect("quarto-content div present");
        let sidebar_idx = html
            .find("<nav id=\"quarto-sidebar\"")
            .expect("sidebar nav present");
        let main_idx = html.find("<main").expect("main element present");
        assert!(
            content_idx < sidebar_idx && sidebar_idx < main_idx,
            "sidebar must sit between #quarto-content opening and <main>; \
             content_idx={}, sidebar_idx={}, main_idx={}",
            content_idx,
            sidebar_idx,
            main_idx
        );
    }

    #[test]
    fn test_full_template_quarto_container_class() {
        // For parity with Q1, #quarto-content carries `quarto-container`
        // alongside the page-columns / page-layout classes.
        let template = full_html_template().unwrap();

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));

        let html = template.render(&ctx).unwrap();

        // Match either order; grep for the substring as a class token.
        assert!(
            html.contains("id=\"quarto-content\" class=\"quarto-container ")
                || html.contains("class=\"quarto-container ") && html.contains("quarto-content"),
            "expected quarto-container class on #quarto-content; got: {}",
            &html[..html.len().min(800)]
        );
    }

    // === #quarto-header wrapper (bd-26bf3j1y, phase 1) ===

    /// Build a context with the given `rendered.navigation.*` string
    /// entries, plus the keys every full-template render needs.
    fn ctx_with_navigation(entries: &[(&str, &str)]) -> TemplateContext {
        use std::collections::HashMap;

        let mut nav_map = HashMap::new();
        for (k, v) in entries {
            nav_map.insert(k.to_string(), TemplateValue::String(v.to_string()));
        }
        let mut rendered_map = HashMap::new();
        rendered_map.insert("navigation".to_string(), TemplateValue::Map(nav_map));

        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Content</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        ctx.insert("rendered", TemplateValue::Map(rendered_map));
        ctx
    }

    /// Q1 nests the navbar and the narrow-viewport secondary nav inside
    /// a single `<header id="quarto-header">`, and its SCSS selects
    /// through that wrapper (`#quarto-header > nav` padding,
    /// `.quarto-banner nav.quarto-secondary-nav`). Both must land
    /// inside it, navbar first.
    #[test]
    fn test_quarto_header_wraps_navbar_and_secondary_nav() {
        let template = full_html_template().unwrap();
        let ctx = ctx_with_navigation(&[
            ("navbar", "<nav class=\"navbar\">NAVBAR_BODY</nav>"),
            (
                "secondary-nav",
                "<nav class=\"quarto-secondary-nav\">SECONDARY_BODY</nav>",
            ),
        ]);

        let html = template.render(&ctx).unwrap();

        let header_open = html
            .find("<header id=\"quarto-header\"")
            .expect("#quarto-header present");
        let header_close = html[header_open..]
            .find("</header>")
            .map(|i| i + header_open)
            .expect("#quarto-header closes");
        let navbar = html.find("NAVBAR_BODY").expect("navbar rendered");
        let secondary = html.find("SECONDARY_BODY").expect("secondary nav rendered");

        assert!(
            header_open < navbar && navbar < secondary && secondary < header_close,
            "navbar then secondary nav must both sit inside #quarto-header; \
             open={header_open} navbar={navbar} secondary={secondary} close={header_close}"
        );
        assert!(
            header_close < html.find("id=\"quarto-content\"").unwrap(),
            "#quarto-header must close before #quarto-content opens"
        );
    }

    /// Decision 2: the wrapper is STATIC. `headroom` and `fixed-top`
    /// (and the `body.nav-fixed` padding compensation that pairs with
    /// them) are deferred to bd-ersobfbt and must land together there —
    /// `fixed-top` without the padding overlaps content.
    #[test]
    fn test_quarto_header_carries_headroom_fixed_top() {
        // bd-ersobfbt: the header is fixed and scroll-away, Q1-parity.
        // `headroom` is also headroom.js's `initial` class, so the markup
        // is correct even before (or without) the script — Q1 emits these
        // classes unconditionally (`nav-before-body.ejs:15`), including
        // under `pinned: true` (which only omits headroom.min.js).
        //
        // PAIRING INVARIANT: `fixed-top` must never ship without the
        // `body.nav-fixed` padding compensation (see
        // `test_full_template_nav_fixed_appended_when_navbar_rendered` and
        // the quarto-sass compile test) — a fixed header with no body
        // padding overlaps content.
        let template = full_html_template().unwrap();
        let ctx = ctx_with_navigation(&[("navbar", "<nav class=\"navbar\">NAVBAR_BODY</nav>")]);

        let html = template.render(&ctx).unwrap();

        assert!(
            html.contains("<header id=\"quarto-header\" class=\"headroom fixed-top\">"),
            "header must carry the Q1 headroom/fixed-top classes; got: {html}"
        );
    }

    /// A page with neither navbar nor secondary nav gets no empty
    /// wrapper — Q1 gates the whole header on there being something to
    /// put in it.
    #[test]
    fn test_quarto_header_absent_without_nav() {
        let template = full_html_template().unwrap();
        let ctx = ctx_with_navigation(&[]);

        let html = template.render(&ctx).unwrap();

        assert!(
            !html.contains("quarto-header"),
            "no navbar and no secondary nav means no header wrapper; got: {html}"
        );
    }

    /// bd-xva3f8uy, folded in: Q1 adds `.quarto-banner` to
    /// `#quarto-header` in banner mode
    /// (`format-html-title.ts:278-281`). Its only styling consumer is
    /// the `.quarto-banner nav.quarto-secondary-nav` rule.
    #[test]
    fn test_quarto_header_banner_class_in_banner_mode() {
        let template = full_html_template().unwrap();

        let mut ctx = ctx_with_navigation(&[("navbar", "<nav class=\"navbar\">NAVBAR_BODY</nav>")]);
        let html_plain = template.render(&ctx).unwrap();
        assert!(
            !html_plain.contains("quarto-banner"),
            "no banner class outside banner mode; got: {html_plain}"
        );

        // Re-render with banner mode on.
        let TemplateValue::Map(mut rendered_map) = ctx.get("rendered").unwrap().clone() else {
            panic!("rendered must be a map");
        };
        rendered_map.insert("title-block-banner".to_string(), TemplateValue::Bool(true));
        ctx.insert("rendered", TemplateValue::Map(rendered_map));

        let html_banner = template.render(&ctx).unwrap();
        assert!(
            html_banner.contains(
                "<header id=\"quarto-header\" class=\"headroom fixed-top quarto-banner\">"
            ),
            "banner mode must decorate the header (after the headroom/fixed-top classes, \
             matching Q1's classList.add order); got: {html_banner}"
        );
    }

    /// Finding F1: Q1's `header > .quarto-title-block` selector never
    /// matches — the class always sits ON the `<header>`, so its
    /// parent is never a `header`. Across the Connect site, 0 of 350
    /// pages have `d-none` on the title block, including pages that DO
    /// render the secondary nav. Parity therefore means NOT hiding it.
    /// This pin exists so a future parity pass doesn't "fix" the
    /// absence by porting the dead branch.
    #[test]
    fn test_title_block_not_hidden_when_secondary_nav_present() {
        let template = full_html_template().unwrap();
        let mut ctx = ctx_with_navigation(&[(
            "secondary-nav",
            "<nav class=\"quarto-secondary-nav\">SECONDARY_BODY</nav>",
        )]);
        ctx.insert("title", TemplateValue::String("A Page".to_string()));
        ctx.insert("rendered.has-title-block", TemplateValue::Bool(true));

        let html = template.render(&ctx).unwrap();

        let Some(idx) = html.find("quarto-title-block") else {
            return; // no title block rendered in this context; nothing to pin
        };
        let tag_start = html[..idx].rfind('<').unwrap();
        let tag_end = idx + html[idx..].find('>').unwrap();
        let tag = &html[tag_start..=tag_end];
        assert!(
            !tag.contains("d-none"),
            "Q1 does not hide the title block (see plan finding F1); got: {tag}"
        );
    }

    // === render_with_format tests ===

    #[test]
    fn test_render_with_format_minimal() {
        use crate::format::Format;
        use quarto_pandoc_types::ConfigMapEntry;

        let format = Format::html();
        let meta = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "minimal".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_bool(true, dummy_source_info()),
            }],
            dummy_source_info(),
        );
        let css_paths = vec!["styles.css".to_string()];

        let (html, _diags) =
            render_with_format("<p>Hello</p>", &meta, &format, &css_paths).unwrap();

        // Should be minimal template
        assert!(!html.contains("quarto-content"));
        assert!(html.contains("<p>Hello</p>"));
        assert!(html.contains("styles.css"));
    }

    #[test]
    fn test_render_with_format_full() {
        use crate::format::Format;

        let format = Format::html(); // Default is full
        let meta = ConfigValue::null(dummy_source_info());
        let css_paths = vec!["styles.css".to_string()];

        let (html, _diags) =
            render_with_format("<p>Hello</p>", &meta, &format, &css_paths).unwrap();

        // Should be full template
        assert!(html.contains("quarto-content"));
        assert!(html.contains("<main class=\"content\""));
        assert!(html.contains("<p>Hello</p>"));
        // Should have version from env
        assert!(html.contains("quarto-rust-"));
        // Should have default page-layout
        assert!(html.contains("page-layout-article"));
    }

    #[test]
    fn test_render_with_format_full_with_metadata() {
        use crate::format::Format;

        let format = Format::html();
        let meta = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "title".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("My Title", dummy_source_info()),
                },
                ConfigMapEntry {
                    key: "author".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("Jane Doe", dummy_source_info()),
                },
            ],
            dummy_source_info(),
        );
        let css_paths = vec![];

        let (html, _diags) =
            render_with_format("<p>Content</p>", &meta, &format, &css_paths).unwrap();

        // Should have title block
        assert!(html.contains("<header id=\"title-block-header\""));
        assert!(html.contains("My Title"));
        // Should have author meta
        assert!(html.contains("<meta name=\"author\" content=\"Jane Doe\">"));
    }

    // === RuntimeResolver tests ===

    #[test]
    fn test_runtime_resolver_loads_partial() {
        use quarto_doctemplate::PartialResolver;
        use tempfile::TempDir;

        let tmp = TempDir::new().unwrap();
        let template_path = tmp.path().join("template.html");
        let partial_path = tmp.path().join("header.html");

        std::fs::write(&template_path, "$header()$").unwrap();
        std::fs::write(&partial_path, "<h1>Header Content</h1>").unwrap();

        let runtime = quarto_system_runtime::NativeRuntime::new();
        let resolver = RuntimeResolver::new(&runtime);

        let result = resolver.get_partial("header", &template_path);
        assert_eq!(result, Some("<h1>Header Content</h1>".to_string()));
    }

    #[test]
    fn test_runtime_resolver_returns_none_for_missing() {
        use quarto_doctemplate::PartialResolver;
        use tempfile::TempDir;

        let tmp = TempDir::new().unwrap();
        let template_path = tmp.path().join("template.html");
        std::fs::write(&template_path, "").unwrap();

        let runtime = quarto_system_runtime::NativeRuntime::new();
        let resolver = RuntimeResolver::new(&runtime);

        let result = resolver.get_partial("nonexistent", &template_path);
        assert!(result.is_none());
    }

    #[test]
    fn test_runtime_resolver_resolves_extension_from_base() {
        use quarto_doctemplate::PartialResolver;
        use tempfile::TempDir;

        let tmp = TempDir::new().unwrap();
        let template_path = tmp.path().join("template.html");
        // Partial without extension — should pick up .html from template
        let partial_path = tmp.path().join("footer.html");

        std::fs::write(&template_path, "").unwrap();
        std::fs::write(&partial_path, "<footer>The End</footer>").unwrap();

        let runtime = quarto_system_runtime::NativeRuntime::new();
        let resolver = RuntimeResolver::new(&runtime);

        // Request "footer" (no extension) — should resolve to footer.html
        let result = resolver.get_partial("footer", &template_path);
        assert_eq!(result, Some("<footer>The End</footer>".to_string()));
    }

    // =================================================================
    // Tests for scripts, header-includes, include-before, include-after
    // =================================================================

    /// Build a `meta` value with `rendered.includes.{header, before-body,
    /// after-body}` populated to the given lists. Used by the include-slot
    /// tests below to exercise the post-resolve template wiring.
    fn meta_with_rendered_includes(
        header: &[&str],
        before_body: &[&str],
        after_body: &[&str],
    ) -> ConfigValue {
        use quarto_pandoc_types::config_value::ConfigMapEntry;
        use quarto_source_map::SourceInfo;
        let si = SourceInfo::for_test;
        let to_array = |items: &[&str]| {
            ConfigValue::new_array(
                items
                    .iter()
                    .map(|s| ConfigValue::new_string(s.to_string(), si()))
                    .collect(),
                si(),
            )
        };
        let includes = ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "header".to_string(),
                    key_source: si(),
                    value: to_array(header),
                },
                ConfigMapEntry {
                    key: "before-body".to_string(),
                    key_source: si(),
                    value: to_array(before_body),
                },
                ConfigMapEntry {
                    key: "after-body".to_string(),
                    key_source: si(),
                    value: to_array(after_body),
                },
            ],
            si(),
        );
        let mut meta = ConfigValue::null(si());
        meta.insert_path(&["rendered", "includes"], includes);
        meta
    }

    #[test]
    fn test_template_renders_scripts() {
        let template = minimal_html_template().unwrap();
        let meta = ConfigValue::null(quarto_source_map::SourceInfo::for_test());

        let (html, _diags) = render_with_compiled_template(
            &template,
            "<p>body</p>",
            &meta,
            &[],
            &[LinkedResource::plain("libs/kbd/kbd.js")],
        )
        .unwrap();

        assert!(
            html.contains(r#"<script src="libs/kbd/kbd.js"></script>"#),
            "expected script tag, got: {}",
            html
        );
    }

    #[test]
    fn test_template_renders_header_includes() {
        let template = minimal_html_template().unwrap();
        let meta =
            meta_with_rendered_includes(&["<meta name=\"test\" content=\"value\">"], &[], &[]);

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>body</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<meta name=\"test\" content=\"value\">"),
            "expected header include, got: {}",
            html
        );
        // Should be in <head>
        let head_end = html.find("</head>").unwrap();
        let include_pos = html.find("<meta name=\"test\"").unwrap();
        assert!(include_pos < head_end, "header include should be in <head>");
    }

    #[test]
    fn test_template_renders_include_before_and_after() {
        let template = minimal_html_template().unwrap();
        let meta = meta_with_rendered_includes(
            &[],
            &["<div class=\"before\">BEFORE</div>"],
            &["<div class=\"after\">AFTER</div>"],
        );

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>body</p>", &meta, &[], &[]).unwrap();

        let before_pos = html.find("BEFORE").unwrap();
        let body_pos = html.find("<p>body</p>").unwrap();
        let after_pos = html.find("AFTER").unwrap();

        assert!(
            before_pos < body_pos,
            "include-before should appear before body"
        );
        assert!(
            after_pos > body_pos,
            "include-after should appear after body"
        );
    }

    fn nav_map(key: &str, html: &str) -> TemplateValue {
        use std::collections::HashMap;
        let mut navigation = HashMap::new();
        navigation.insert(key.to_string(), TemplateValue::String(html.to_string()));
        let mut rendered = HashMap::new();
        rendered.insert("navigation".to_string(), TemplateValue::Map(navigation));
        TemplateValue::Map(rendered)
    }

    #[test]
    fn test_full_template_renders_navbar_slot() {
        let template = full_html_template().unwrap();
        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Body</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        ctx.insert(
            "rendered",
            nav_map("navbar", "<nav class=\"navbar\">NAV</nav>"),
        );

        let html = template.render(&ctx).unwrap();

        let nav_pos = html.find("<nav class=\"navbar\">NAV</nav>").unwrap();
        let body_pos = html.find("<p>Body</p>").unwrap();
        assert!(
            nav_pos < body_pos,
            "navbar should appear before body: {}",
            html
        );
    }

    #[test]
    fn test_full_template_renders_footer_slot() {
        let template = full_html_template().unwrap();
        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Body</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));
        ctx.insert(
            "rendered",
            nav_map("footer", "<footer class=\"footer\">FOOT</footer>"),
        );

        let html = template.render(&ctx).unwrap();

        let body_pos = html.find("<p>Body</p>").unwrap();
        let footer_pos = html.find("<footer class=\"footer\">FOOT</footer>").unwrap();
        assert!(
            footer_pos > body_pos,
            "footer should appear after body: {}",
            html
        );
    }

    #[test]
    fn test_full_template_omits_navbar_and_footer_when_absent() {
        let template = full_html_template().unwrap();
        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String("<p>Body</p>".to_string()));
        ctx.insert("page-layout", TemplateValue::String("article".to_string()));
        ctx.insert("version", TemplateValue::String("0.1.0".to_string()));

        let html = template.render(&ctx).unwrap();

        assert!(!html.contains("<nav class=\"navbar\""));
        assert!(!html.contains("<footer class=\"footer\""));
    }

    #[test]
    fn test_template_empty_includes_produce_no_tags() {
        let template = minimal_html_template().unwrap();
        let meta = ConfigValue::null(quarto_source_map::SourceInfo::for_test());

        let (html, _diags) =
            render_with_compiled_template(&template, "<p>body</p>", &meta, &[], &[]).unwrap();

        assert!(
            !html.contains("<script"),
            "no script tags expected, got: {}",
            html
        );
        assert!(
            !html.contains("BEFORE"),
            "no include-before expected, got: {}",
            html
        );
        assert!(
            !html.contains("AFTER"),
            "no include-after expected, got: {}",
            html
        );
    }

    /// bd-xdnk: undefined-variable warnings from the doctemplate evaluator
    /// must surface in the returned diagnostics vec, not be silently dropped.
    #[test]
    fn test_undefined_variable_emits_diagnostic() {
        // Custom template with a reference to a variable the document
        // does not provide.
        let template_src = "<header>by $author-greeting$</header>$body$";
        let template =
            quarto_doctemplate::Template::compile(template_src).expect("template should compile");
        let meta = ConfigValue::null(quarto_source_map::SourceInfo::for_test());

        let (html, diagnostics) =
            render_with_compiled_template(&template, "<p>body</p>", &meta, &[], &[]).unwrap();

        assert!(
            html.contains("<p>body</p>"),
            "body should still render, got: {}",
            html
        );

        let undef = diagnostics.iter().find(|d| {
            d.code.as_deref() == Some("Q-10-2")
                && d.kind == quarto_error_reporting::DiagnosticKind::Warning
        });
        assert!(
            undef.is_some(),
            "expected Q-10-2 warning for undefined variable, got: {:?}",
            diagnostics
        );
    }

    // ─────────── L5 phase 7: margin sidebar with categories ───────────

    /// Render through the full HTML template (not the minimal one
    /// that `render_with_template` uses by default). The L5 phase 7
    /// tests need to exercise the `#quarto-margin-sidebar` region,
    /// which only lives in `FULL_HTML_TEMPLATE`.
    fn render_full(body: &str, meta: &ConfigValue) -> String {
        let template = full_html_template().expect("full template compiles");
        let mut ctx = TemplateContext::new();
        ctx.insert("body", TemplateValue::String(body.to_string()));
        // The full template's title block consumes derived metadata
        // (`by-author`, `labels`, `rendered.has-title-block`) that the
        // pipeline's AuthorsNormalizeTransform writes before the
        // template stage; apply the same normalization here.
        let mut meta = meta.clone();
        crate::transforms::normalize_authors_meta(&mut meta);
        add_metadata_to_context(&meta, &mut ctx);
        let (html, _diags) = template.render_with_diagnostics(&ctx);
        html.expect("template renders")
    }

    /// Build a meta with the requested combination of nested
    /// `rendered.navigation.toc` and `rendered.navigation.margin_categories`
    /// strings.
    fn meta_with_navigation(toc: Option<&str>, margin_categories: Option<&str>) -> ConfigValue {
        let mut nav_entries: Vec<ConfigMapEntry> = Vec::new();
        if let Some(toc_html) = toc {
            nav_entries.push(ConfigMapEntry {
                key: "toc".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_string(toc_html, dummy_source_info()),
            });
        }
        if let Some(cats_html) = margin_categories {
            nav_entries.push(ConfigMapEntry {
                key: "margin_categories".to_string(),
                key_source: dummy_source_info(),
                value: ConfigValue::new_string(cats_html, dummy_source_info()),
            });
        }
        let nav = ConfigValue::new_map(nav_entries, dummy_source_info());
        let rendered = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "navigation".to_string(),
                key_source: dummy_source_info(),
                value: nav,
            }],
            dummy_source_info(),
        );
        ConfigValue::new_map(
            vec![
                ConfigMapEntry {
                    key: "pagetitle".to_string(),
                    key_source: dummy_source_info(),
                    value: ConfigValue::new_string("Test", dummy_source_info()),
                },
                ConfigMapEntry {
                    key: "rendered".to_string(),
                    key_source: dummy_source_info(),
                    value: rendered,
                },
            ],
            dummy_source_info(),
        )
    }

    // L5 plan §"Tests" #34
    #[test]
    fn full_template_emits_margin_sidebar_with_only_toc() {
        let meta = meta_with_navigation(Some("<ul><li>toc-entry</li></ul>"), None);
        let html = render_full("<p>body</p>", &meta);
        assert!(
            html.contains(r#"<div id="quarto-margin-sidebar""#),
            "expected sidebar wrapper; got: {html}"
        );
        assert!(html.contains("<nav id=\"TOC\""));
        assert!(html.contains("toc-entry"));
        // No category container.
        assert!(!html.contains("quarto-listing-category"));
    }

    // L5 plan §"Tests" #35
    #[test]
    fn full_template_emits_margin_sidebar_with_only_categories() {
        let cat_html = r#"<h5 class="quarto-listing-category-title">Categories</h5>
<div class="quarto-listing-category category-default">
<div class="category" data-category="">All</div>
</div>"#;
        let meta = meta_with_navigation(None, Some(cat_html));
        let html = render_full("<p>body</p>", &meta);
        assert!(
            html.contains(r#"<div id="quarto-margin-sidebar""#),
            "sidebar wrapper expected; got: {html}"
        );
        // No TOC nav.
        assert!(!html.contains("<nav id=\"TOC\""));
        assert!(html.contains(r#"class="quarto-listing-category-title""#));
    }

    // L5 plan §"Tests" #36
    #[test]
    fn full_template_emits_margin_sidebar_with_both() {
        let cat_html = r#"<h5 class="quarto-listing-category-title">Categories</h5>"#;
        let meta = meta_with_navigation(Some("<ul><li>toc-entry</li></ul>"), Some(cat_html));
        let html = render_full("<p>body</p>", &meta);
        assert!(html.contains(r#"<div id="quarto-margin-sidebar""#));
        // Both inside the same sidebar container.
        let sidebar_open = html.find(r#"<div id="quarto-margin-sidebar""#).unwrap();
        let sidebar_close = html[sidebar_open..]
            .find("</div>\n\n<main")
            .map(|i| sidebar_open + i)
            .or_else(|| {
                html[sidebar_open..]
                    .find("</main>")
                    .map(|i| sidebar_open + i)
            })
            .unwrap_or(html.len());
        let sidebar_html = &html[sidebar_open..sidebar_close];
        assert!(
            sidebar_html.contains("<nav id=\"TOC\"") && sidebar_html.contains("Categories"),
            "expected both TOC and categories inside the same sidebar; got: {sidebar_html}"
        );
        // TOC must come before categories (TOC first per the
        // L5 sub-plan's template change).
        let toc_pos = sidebar_html.find("<nav id=\"TOC\"").unwrap();
        let cats_pos = sidebar_html.find("Categories").unwrap();
        assert!(
            toc_pos < cats_pos,
            "TOC must precede categories; got order: {sidebar_html}"
        );
    }

    /// bd-e2kpwy7n: a relocated TOC (`toc-location` left/body) must
    /// not render in the right margin, but margin categories keep
    /// their margin shell — the categories-only `$else$` shape.
    #[test]
    fn full_template_relocated_toc_keeps_categories_only_margin() {
        let cat_html = r#"<h5 class="quarto-listing-category-title">Categories</h5>"#;
        let mut meta = meta_with_navigation(Some("<ul><li>toc-entry</li></ul>"), Some(cat_html));
        meta.insert_path(
            &["rendered", "navigation", "toc-relocated"],
            ConfigValue::new_bool(true, dummy_source_info()),
        );
        let html = render_full("<p>body</p>", &meta);
        assert!(
            html.contains(r#"<div id="quarto-margin-sidebar""#),
            "categories keep their margin shell; got: {html}"
        );
        assert!(
            html.contains(r#"class="quarto-listing-category-title""#),
            "categories render in the margin; got: {html}"
        );
        assert!(
            !html.contains("<nav id=\"TOC\""),
            "a relocated TOC must not render in the margin (this test sets no \
             placement flag, mirroring the website-left case where the TOC \
             lives in the sidebar fragment); got: {html}"
        );
    }

    // L5 plan §"Tests" #37
    #[test]
    fn full_template_omits_margin_sidebar_when_neither_set() {
        let meta = meta_with_navigation(None, None);
        let html = render_full("<p>body</p>", &meta);
        assert!(
            !html.contains(r#"<div id="quarto-margin-sidebar""#),
            "sidebar must be absent when neither toc nor categories are set; got: {html}"
        );
    }

    #[test]
    fn toc_block_emits_repo_actions_inside_the_nav() {
        let mut meta = meta_with_navigation(Some("<ul><li>x</li></ul>"), None);
        meta.insert_path(
            &["rendered", "navigation", "toc-actions"],
            ConfigValue::new_string(
                "<div class=\"toc-actions\">ACTIONS</div>",
                dummy_source_info(),
            ),
        );
        let html = render_full("<p>body</p>", &meta);
        let nav_open = html.find("<nav id=\"TOC\"").expect("nav");
        let nav_close = html[nav_open..].find("</nav>").expect("nav close") + nav_open;
        let actions = html.find("ACTIONS").expect("actions");
        assert!(
            nav_open < actions && actions < nav_close,
            "the actions block must sit inside nav#TOC"
        );
    }

    /// `nav#TOC` is named by its heading when the heading is emitted
    /// (Q1 `toc.html`; GH #1297), and carries no dangling reference
    /// when it is not.
    #[test]
    fn toc_block_is_labelled_by_its_title() {
        let mut meta = meta_with_navigation(Some("<ul><li>x</li></ul>"), None);
        let untitled = render_full("<p>body</p>", &meta);
        assert!(
            untitled.contains("<nav id=\"TOC\" role=\"doc-toc\" class=\"toc-active\">"),
            "no title, no aria-labelledby; got: {untitled}"
        );
        meta.insert_path(
            &["rendered", "navigation", "toc-title"],
            ConfigValue::new_string("On this page", dummy_source_info()),
        );
        let titled = render_full("<p>body</p>", &meta);
        assert!(
            titled.contains(
                "<nav id=\"TOC\" role=\"doc-toc\" class=\"toc-active\" \
                 aria-labelledby=\"toc-title\">\n<h2 id=\"toc-title\">On this page</h2>"
            ),
            "got: {titled}"
        );
    }

    /// The conditional must not leave a stray block when unset.
    #[test]
    fn toc_block_omits_repo_actions_when_unset() {
        let meta = meta_with_navigation(Some("<ul><li>x</li></ul>"), None);
        let html = render_full("<p>body</p>", &meta);
        assert!(html.contains("<nav id=\"TOC\""));
        assert!(!html.contains("toc-actions"));
    }

    // === Rich-Markdown title-block fields (bd-5706gcrq) ===
    //
    // Inline-valued title-block metadata (title, subtitle, abstract) must
    // be rendered to HTML so code spans, emphasis, etc. survive into the
    // `<h1 class="title">` / `<p class="subtitle">` / abstract block.
    // Previously these were flattened to plain text by
    // `config_value_to_template_value`.

    /// A `Code` inline `\`text\``.
    fn code_inline(text: &str) -> Inline {
        Inline::Code(Box::new(Code {
            attr: empty_attr(),
            text: text.to_string(),
            source_info: dummy_source_info(),
            attr_source: AttrSourceInfo::empty(),
        }))
    }

    fn str_inline(text: &str) -> Inline {
        Inline::Str(Str {
            text: text.to_string(),
            source_info: dummy_source_info(),
        })
    }

    fn entry(key: &str, value: ConfigValue) -> ConfigMapEntry {
        ConfigMapEntry {
            key: key.to_string(),
            key_source: dummy_source_info(),
            value,
        }
    }

    /// Extract the inner text of `<h1 class="title">…</h1>` for assertions.
    fn h1_title(html: &str) -> String {
        let open = r#"<h1 class="title">"#;
        let start = html.find(open).expect("h1 title present") + open.len();
        let end = html[start..].find("</h1>").expect("h1 closes") + start;
        html[start..end].to_string()
    }

    #[test]
    fn title_code_span_renders_as_html_code_element() {
        // title: Multiformat branding with `_brand.yml`
        let title = ConfigValue::new_inlines(
            vec![
                str_inline("Multiformat branding with "),
                code_inline("_brand.yml"),
            ],
            dummy_source_info(),
        );
        let meta = ConfigValue::new_map(vec![entry("title", title)], dummy_source_info());
        let html = render_full("<p>body</p>", &meta);
        assert_eq!(
            h1_title(&html),
            "Multiformat branding with <code>_brand.yml</code>",
            "code span must render as a <code> element in the title h1"
        );
    }

    #[test]
    fn title_emphasis_renders_as_html_em_element() {
        // title: An *emphatic* title
        let title = ConfigValue::new_inlines(
            vec![
                str_inline("An "),
                Inline::Emph(Emph {
                    content: vec![str_inline("emphatic")],
                    source_info: dummy_source_info(),
                }),
                str_inline(" title"),
            ],
            dummy_source_info(),
        );
        let meta = ConfigValue::new_map(vec![entry("title", title)], dummy_source_info());
        let html = render_full("<p>body</p>", &meta);
        assert_eq!(h1_title(&html), "An <em>emphatic</em> title");
    }

    #[test]
    fn subtitle_inline_markup_renders_as_html() {
        let title = ConfigValue::new_inlines(vec![str_inline("Doc")], dummy_source_info());
        let subtitle = ConfigValue::new_inlines(
            vec![str_inline("about "), code_inline("things")],
            dummy_source_info(),
        );
        let meta = ConfigValue::new_map(
            vec![entry("title", title), entry("subtitle", subtitle)],
            dummy_source_info(),
        );
        let html = render_full("<p>body</p>", &meta);
        assert!(
            html.contains(r#"<p class="subtitle lead">about <code>things</code></p>"#),
            "subtitle code span must render as <code>; got: {html}"
        );
    }

    #[test]
    fn pagetitle_stays_plain_text_when_title_is_rich() {
        // The head <title> uses `pagetitle`, which must remain plain text
        // (HTML tags are invalid inside <title>). A rich `title` must not
        // bleed markup into the head element.
        let title = ConfigValue::new_inlines(
            vec![str_inline("Branding with "), code_inline("_brand.yml")],
            dummy_source_info(),
        );
        let meta = ConfigValue::new_map(
            vec![
                entry("title", title),
                entry(
                    "pagetitle",
                    ConfigValue::new_string("Branding with _brand.yml", dummy_source_info()),
                ),
            ],
            dummy_source_info(),
        );
        let html = render_full("<p>body</p>", &meta);
        assert!(
            html.contains("<title>Branding with _brand.yml</title>"),
            "head <title> must stay plain text; got: {html}"
        );
        assert!(
            !html.contains("<title>Branding with <code>"),
            "head <title> must not contain markup; got: {html}"
        );
    }

    #[test]
    fn non_titleblock_inline_field_is_not_htmlized() {
        // Only the allowlisted title-block fields are rendered to HTML.
        // Arbitrary inline-valued metadata (which may land in attribute
        // contexts) must keep flattening to plain text via the generic
        // conversion, so the generic converter is unchanged.
        let value = ConfigValue::new_inlines(
            vec![str_inline("plain "), code_inline("code")],
            dummy_source_info(),
        );
        assert_eq!(
            config_value_to_template_value(&value),
            TemplateValue::String("plain code".to_string()),
            "generic conversion must remain plain-text flattening"
        );
    }

    // ─────────── bd-rbd3jq4n: skip-to-content link ───────────

    /// Render through the full template the way `ApplyTemplateStage`
    /// does, so the computed `$skip-to-content-text$` variable is set.
    fn render_full_compiled(meta: &ConfigValue) -> String {
        let template = full_html_template().expect("full template compiles");
        let (html, _diags) =
            render_with_compiled_template(&template, "<p>body</p>", meta, &[], &[])
                .expect("template renders");
        html
    }

    /// `meta` carrying a resolved `quarto.language` table with one term,
    /// the shape `LanguageResolveStage` writes.
    fn meta_with_language_term(key: &str, value: &str) -> ConfigValue {
        let table = ConfigValue::new_map(
            vec![entry(
                key,
                ConfigValue::new_string(value, dummy_source_info()),
            )],
            dummy_source_info(),
        );
        let quarto = ConfigValue::new_map(vec![entry("language", table)], dummy_source_info());
        ConfigValue::new_map(vec![entry("quarto", quarto)], dummy_source_info())
    }

    /// The markup that follows `<body ...>`, with leading whitespace
    /// trimmed.
    fn after_body_open(html: &str) -> &str {
        let start = html.find("<body").expect("has <body");
        let end = html[start..].find('>').expect("<body closes") + start + 1;
        html[end..].trim_start()
    }

    #[test]
    fn skip_link_is_first_element_of_body() {
        let html = render_full_compiled(&ConfigValue::new_map(vec![], dummy_source_info()));
        assert!(
            after_body_open(&html).starts_with(
                r##"<a id="quarto-skip-link" class="visually-hidden-focusable" href="#quarto-document-content">Skip to main content</a>"##
            ),
            "skip link must be the first element of <body>; got: {html}"
        );
    }

    #[test]
    fn skip_link_target_main_is_focusable() {
        let html = render_full_compiled(&ConfigValue::new_map(vec![], dummy_source_info()));
        assert!(
            html.contains(r#"id="quarto-document-content" tabindex="-1">"#),
            "<main> must carry tabindex=-1 so the skip link moves focus; got: {html}"
        );
    }

    #[test]
    fn skip_link_precedes_color_mode_script() {
        // A recorded light/dark pair is what makes the template emit
        // the color-mode script.
        let theme = ConfigValue::new_map(
            vec![entry(
                "dark-is-default",
                ConfigValue::new_bool(false, dummy_source_info()),
            )],
            dummy_source_info(),
        );
        let rendered = ConfigValue::new_map(vec![entry("theme", theme)], dummy_source_info());
        let meta = ConfigValue::new_map(vec![entry("rendered", rendered)], dummy_source_info());
        let html = render_full_compiled(&meta);
        let link = html
            .find(r#"id="quarto-skip-link""#)
            .expect("skip link present");
        let script = html
            .find(r#"id="quarto-color-mode""#)
            .expect("color-mode script present");
        assert!(
            link < script,
            "skip link must come before the color-mode script"
        );
    }

    #[test]
    fn skip_link_text_is_localized_and_escaped() {
        let meta = meta_with_language_term("skip-to-content", "Aller au <contenu> & plus");
        let html = render_full_compiled(&meta);
        assert!(
            html.contains(
                r##"href="#quarto-document-content">Aller au &lt;contenu&gt; &amp; plus</a>"##
            ),
            "skip link text must come from the language term, HTML-escaped; got: {html}"
        );
    }

    #[test]
    fn skip_link_text_is_not_author_settable() {
        let meta = ConfigValue::new_map(
            vec![entry(
                "skip-to-content-text",
                ConfigValue::new_string("<b>injected</b>", dummy_source_info()),
            )],
            dummy_source_info(),
        );
        let html = render_full_compiled(&meta);
        assert!(
            !html.contains("injected"),
            "metadata must not reach $skip-to-content-text$"
        );
        assert!(html.contains(">Skip to main content</a>"));
    }

    // ─────────── GH #1219: `dir` on the root element ───────────

    /// Render `meta` through each built-in HTML template and return the
    /// `<html ...>` opening tag of each.
    fn html_open_tags(meta: &ConfigValue) -> Vec<String> {
        [
            minimal_html_template().expect("minimal template compiles"),
            full_html_template().expect("full template compiles"),
            dashboard_html_template().expect("dashboard template compiles"),
        ]
        .iter()
        .map(|template| {
            let (html, _diags) =
                render_with_compiled_template(template, "<p>body</p>", meta, &[], &[])
                    .expect("template renders");
            let start = html.find("<html").expect("has <html");
            let end = html[start..].find('>').expect("<html closes") + start + 1;
            html[start..end].to_string()
        })
        .collect()
    }

    #[test]
    fn html_templates_write_dir_on_root_element() {
        let meta = ConfigValue::new_map(
            vec![
                entry("lang", ConfigValue::new_string("ar", dummy_source_info())),
                entry("dir", ConfigValue::new_string("rtl", dummy_source_info())),
            ],
            dummy_source_info(),
        );
        for tag in html_open_tags(&meta) {
            assert_eq!(tag, r#"<html lang="ar" dir="rtl">"#);
        }
    }

    #[test]
    fn html_templates_default_lang_en_and_omit_dir_when_unset() {
        let meta = ConfigValue::new_map(vec![], dummy_source_info());
        for tag in html_open_tags(&meta) {
            assert_eq!(tag, r#"<html lang="en">"#);
        }
    }

    #[test]
    fn minimal_template_has_no_skip_link() {
        let template = minimal_html_template().expect("minimal template compiles");
        let (html, _diags) = render_with_compiled_template(
            &template,
            "<p>body</p>",
            &ConfigValue::new_map(vec![], dummy_source_info()),
            &[],
            &[],
        )
        .expect("template renders");
        assert!(!html.contains("quarto-skip-link"), "got: {html}");
    }

    /// Custom templates opt in with the built-in `skip-link` partial.
    #[test]
    fn custom_template_can_use_skip_link_partial() {
        for call in ["$skip-link()$", "$skip-link.html()$"] {
            let source = format!(
                "<body>\n{call}\n<main id=\"quarto-document-content\">$body$</main>\n</body>"
            );
            let template = Template::compile_with_resolver(
                &source,
                Path::new("custom.html"),
                &builtin_html_partials(),
                0,
            )
            .expect("custom template compiles");
            let meta = meta_with_language_term("skip-to-content", "Ir al contenido");
            let (html, _diags) =
                render_with_compiled_template(&template, "<p>body</p>", &meta, &[], &[])
                    .expect("template renders");
            assert!(
                html.contains(
                    r##"<a id="quarto-skip-link" class="visually-hidden-focusable" href="#quarto-document-content">Ir al contenido</a>"##
                ),
                "{call} must expand to the skip link; got: {html}"
            );
        }
    }
    /// GH #1544: a custom template ported from Pandoc's default template
    /// calls `$styles.html()$` and writes `$lang$`. It must compile against
    /// the built-in partials, default the language to English, and emit
    /// Pandoc's styles without a "Partial not found" diagnostic.
    #[test]
    fn custom_template_can_use_styles_partial_and_default_lang() {
        let source = concat!(
            "<!DOCTYPE html>\n",
            "<html lang=\"$lang$\">\n",
            "<head><style>\n$styles.html()$\n</style></head>\n",
            "<body>$body$</body>\n",
            "</html>\n"
        );
        let template = Template::compile_with_resolver(
            source,
            Path::new("custom.html"),
            &builtin_html_partials(),
            0,
        )
        .expect("custom template with $styles.html()$ compiles");
        let meta = ConfigValue::new_map(vec![], dummy_source_info());
        let (html, diags) =
            render_with_compiled_template(&template, "<p>body</p>", &meta, &[], &[])
                .expect("template renders");
        assert!(diags.is_empty(), "expected no diagnostics, got: {diags:?}");
        assert!(html.contains(r#"<html lang="en">"#), "got: {html}");
        assert!(
            html.contains("max-width: 36em"),
            "styles.html was not expanded; got: {html}"
        );
    }

    /// GH #1544: an explicit `lang` still wins over the English default.
    #[test]
    fn custom_template_keeps_explicit_lang() {
        let source = "<html lang=\"$lang$\"><body>$body$</body></html>";
        let template = Template::compile_with_resolver(
            source,
            Path::new("custom.html"),
            &builtin_html_partials(),
            0,
        )
        .expect("custom template compiles");
        let meta = ConfigValue::new_map(
            vec![entry(
                "lang",
                ConfigValue::new_string("fr", dummy_source_info()),
            )],
            dummy_source_info(),
        );
        let (html, diags) =
            render_with_compiled_template(&template, "<p>body</p>", &meta, &[], &[])
                .expect("template renders");
        assert!(diags.is_empty(), "expected no diagnostics, got: {diags:?}");
        assert!(html.contains(r#"<html lang="fr">"#), "got: {html}");
    }
}
