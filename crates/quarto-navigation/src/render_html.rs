/*
 * render_html.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! HTML emission for resolved navigation structures.
//!
//! The main entry points:
//!
//! - [`navbar_to_html`] emits a `<nav class="navbar ...">` element.
//! - [`page_footer_to_html`] emits a `<footer class="footer">` element.
//! - [`announcement_to_html`] emits the `<div id="quarto-announcement">`
//!   banner.
//!
//! All produce complete elements ready to paste into the document template.
//! Class names mirror Quarto 1's Bootstrap 5 conventions so existing themes
//! and CSS continue to work without changes.
//!
//! Text fields accept any [`ConfigValue`] shape. When the config holds
//! `PandocInlines` (the default in document-metadata context), markdown
//! formatting — emphasis, strong, links, code — is rendered through a small
//! inline walker. Literal strings are HTML-escaped.

use quarto_pandoc_types::config_value::{ConfigValue, ConfigValueKind};
use quarto_pandoc_types::inline::{Inline, Inlines};
use quarto_source_map::{By, SourceInfo};

use crate::announcement::Announcement;
use crate::breakpoint::{Breakpoint, range_classes};
use crate::footer::{FooterBorder, FooterRegion, PageFooter};
use crate::item::{NavigationItem, is_blank_text};
use crate::navbar::{LogoVariant, Navbar, NavbarTitle};
use crate::page_nav::PageNavigation;
use crate::sidebar::{Crumb, Sidebar, SidebarEntry, SidebarStyle, SidebarTitle, SidebarTool};

/// Render a complete navbar element.
///
/// `document_title_fallback` supplies the text used when the navbar's
/// `title` is [`NavbarTitle::Default`] and no explicit title was provided.
/// Callers typically pass the document's `title` metadata field; if no
/// fallback is available, pass `None` and the `<a class="navbar-brand">`
/// element is omitted entirely.
///
/// `home_url` is the page-relative URL the brand falls back to when
/// `navbar.logo_href` is unset (the website root directory). Callers
/// compute it via `ResourceResolverContext::page_url_for_site_root_dir`;
/// pass `"./"` in unit tests / single-doc fallbacks. See bd-jgeu.
pub fn navbar_to_html(
    navbar: &Navbar,
    document_title_fallback: Option<&ConfigValue>,
    home_url: &str,
) -> String {
    let mut html = String::new();

    let expand_class = format!("navbar-expand-{}", navbar.collapse_below.as_str());
    let mut nav_classes = vec!["navbar", &expand_class];
    let bg_class = navbar
        .background
        .as_deref()
        .filter(|s| is_named_bootstrap_color(s))
        .map(|s| format!("bg-{}", s));
    if let Some(ref c) = bg_class {
        nav_classes.push(c);
    }

    let theme_attr = theme_for_background(navbar.background.as_deref());
    let mut inline_style = String::new();
    if let Some(bg) = navbar.background.as_deref()
        && !is_named_bootstrap_color(bg)
    {
        inline_style.push_str(&format!("background-color: {}; ", bg));
    }
    if let Some(fg) = navbar.foreground.as_deref() {
        inline_style.push_str(&format!("color: {}; ", fg));
    }

    html.push_str("<nav class=\"");
    html.push_str(&nav_classes.join(" "));
    html.push('"');
    if let Some(t) = theme_attr {
        html.push_str(&format!(" data-bs-theme=\"{}\"", t));
    }
    // Landmark name (Q1 `nav-before-body.ejs:22`; bd-erecx4j8).
    html.push_str(&format!(
        " aria-label=\"{}\"",
        escape_attr(
            navbar
                .landmark_label
                .as_deref()
                .unwrap_or(DEFAULT_NAVIGATION_SITE_LABEL)
        )
    ));
    if !inline_style.is_empty() {
        html.push_str(&format!(" style=\"{}\"", escape_attr(inline_style.trim())));
    }
    html.push_str(">\n");

    // `navbar-container` is a Q1 hook class (quarto-nav.scss sizes it
    // and user CSS keys on it); `container-fluid` supplies Bootstrap's
    // gutter padding.
    html.push_str("  <div class=\"navbar-container container-fluid\">\n");

    // Brand (title + logo).
    if let Some(brand_html) = render_brand(navbar, document_title_fallback, home_url) {
        html.push_str("    ");
        html.push_str(&brand_html);
        html.push('\n');
    }

    // Search box (Quarto 1 `nav-before-body.ejs`, after quarto-cli#14754):
    // emitted after the collapse (and the tools inside it), outside the
    // collapse, so it stays reachable on narrow viewports and keyboard
    // focus reaches the nav links before search (GH #1601).
    // `quarto-search.js` mounts the widget into this element; `title` is
    // the localized `search-label`.
    let search_box = (navbar.search == Some(true)).then(|| {
        format!(
            "    <div id=\"quarto-search\" class=\"\" title=\"{}\"></div>\n",
            escape_attr(navbar.search_label.as_deref().unwrap_or("Search"))
        )
    });

    // Collapse toggle, only if collapse is enabled.
    if navbar.collapse {
        let toggler_classes = match navbar.toggle_position {
            crate::navbar::TogglePosition::Left => "navbar-toggler",
            crate::navbar::TogglePosition::Right => "navbar-toggler ms-auto",
        };
        // `onclick` freezes headroom while the collapse menu is open, so
        // the header can't scroll away from under it (Q1 `navtoggle.ejs:3`,
        // bd-ersobfbt). Guarded: inert when headroom.min.js isn't shipped.
        html.push_str(&format!(
            "    <button class=\"{}\" type=\"button\" data-bs-toggle=\"collapse\" \
             data-bs-target=\"#navbarCollapse\" aria-controls=\"navbarCollapse\" \
             aria-expanded=\"false\" aria-label=\"Toggle navigation\" \
             onclick=\"if (window.quartoToggleHeadroom) {{ window.quartoToggleHeadroom(); }}\">\n      \
             <span class=\"navbar-toggler-icon\"></span>\n    </button>\n",
            toggler_classes
        ));
    }

    // Collapsible content: left nav, right nav.
    html.push_str("    <div class=\"collapse navbar-collapse\" id=\"navbarCollapse\">\n");
    if !navbar.left.is_empty() {
        html.push_str("      <ul class=\"navbar-nav me-auto\">\n");
        for item in &navbar.left {
            html.push_str(&render_navbar_item(item, 4, false));
        }
        html.push_str("      </ul>\n");
    } else {
        // Spacer to keep right-aligned items aligned when no left items exist.
        html.push_str("      <div class=\"me-auto\"></div>\n");
    }

    if !navbar.right.is_empty() {
        html.push_str("      <ul class=\"navbar-nav ms-auto\">\n");
        for item in &navbar.right {
            html.push_str(&render_navbar_item(item, 4, true));
        }
        html.push_str("      </ul>\n");
    }

    // Navbar tools slot (Q1's `quarto-navbar-tools`). Today it holds
    // only the dark-mode toggle, emitted when the format has a dark
    // theme variant (bd-0pic6 A4); general `tools:` support folds in
    // here later (bd-fod3 / bd-ld-toggle-into-tools-hpae7m9r). Markup
    // mirrors Q1's `navdarktoggle.ejs`: the `.alternate` class (synced
    // by the color-mode runtime) drives the on/off icon via CSS.
    //
    // It is a `<button role="switch">`, not Q1's former `<a href="">`
    // (quarto-cli #14739, bd-kwgtllvn): a link role made Space inert and
    // the state never reached assistive tech. The runtime keeps
    // `aria-checked` in sync; it starts `false` like Q1's template. Both
    // `title` (hover tooltip) and `aria-label` carry the label, as in Q1.
    //
    // `navbar.tools` come first, then the toggle, as in Q1's
    // `navtools.ejs`. More than two entries get `tools-wide`.
    if navbar.dark_mode_toggle || !navbar.tools.is_empty() {
        let count = navbar.tools.len() + usize::from(navbar.dark_mode_toggle);
        let wide = if count > 2 { " tools-wide" } else { "" };
        html.push_str(&format!(
            "      <div class=\"quarto-navbar-tools{wide}\">\n"
        ));
        html.push_str(&tool_items_html(&navbar.tools, "quarto-navbar-tools-item"));
        if navbar.dark_mode_toggle {
            let label = escape_attr(
                navbar
                    .dark_toggle_label
                    .as_deref()
                    .unwrap_or(DEFAULT_TOGGLE_DARK_MODE_LABEL),
            );
            html.push_str(&format!(
                "        <button type=\"button\" role=\"switch\" aria-checked=\"false\" \
                 class=\"quarto-color-scheme-toggle quarto-navigation-tool px-1\" \
                 onclick=\"window.quartoToggleColorScheme(); return false;\" \
                 title=\"{label}\" aria-label=\"{label}\"><i class=\"bi\"></i></button>\n",
            ));
        }
        html.push_str("      </div>\n");
    }
    html.push_str("    </div>\n");
    if let Some(ref search_box) = search_box {
        html.push_str(search_box);
    }

    html.push_str("  </div>\n");
    html.push_str("</nav>\n");

    html
}

/// Render a complete page-footer element.
pub fn page_footer_to_html(footer: &PageFooter) -> String {
    let mut html = String::new();

    let mut style = String::new();
    if let Some(ref bg) = footer.background {
        style.push_str(&format!("background-color: {}; ", bg));
    }
    if let Some(ref fg) = footer.foreground {
        style.push_str(&format!("color: {}; ", fg));
    }
    match &footer.border {
        FooterBorder::Default | FooterBorder::Enabled => {}
        FooterBorder::Disabled => style.push_str("border-top: none; "),
        FooterBorder::Color(c) => style.push_str(&format!("border-top-color: {}; ", c)),
    }

    html.push_str("<footer class=\"footer\"");
    if !style.is_empty() {
        html.push_str(&format!(" style=\"{}\"", escape_attr(style.trim())));
    }
    html.push_str(">\n");
    // Wrap in `.container-fluid` so plain HTML pages inherit Bootstrap's
    // gutter padding. Quarto 1's footer implicitly relied on a surrounding
    // website container for this; Q2's standalone documents need it here
    // so the three-region flex layout doesn't sit flush against the
    // viewport edges.
    html.push_str("  <div class=\"container-fluid\">\n");
    html.push_str("    <div class=\"nav-footer\">\n");

    render_footer_region(&mut html, "nav-footer-left", &footer.left, None);
    render_footer_region(
        &mut html,
        "nav-footer-center",
        &footer.center,
        footer.center_append.as_deref(),
    );
    render_footer_region(&mut html, "nav-footer-right", &footer.right, None);

    html.push_str("    </div>\n");
    html.push_str("  </div>\n");
    html.push_str("</footer>\n");

    html
}

/// Render the announcement banner (bd-website-announcement-w1gtpzki).
///
/// Quarto 1's markup (`nav-before-body.ejs`), with the same id and
/// classes so Q1 themes and `quarto-nav.js` hooks apply unchanged:
///
/// ```html
/// <div id="quarto-announcement" data-announcement-id="…"
///      class="alert alert-<type> hidden">
///   <i class="bi bi-<icon> quarto-announcement-icon" aria-hidden="true"></i>
///   <div class="quarto-announcement-content">…</div>
///   <button type="button" class="quarto-announcement-action"
///           aria-label="…"><i class="bi bi-x-lg" aria-hidden="true"></i></button>
/// </div>
/// ```
///
/// Two deliberate differences from Q1: the close control is a focusable,
/// labelled `<button>` wrapping the icon (Q1 uses a bare `<i>`), and
/// `data-announcement-remember="false"` marks a banner whose dismissal
/// `quarto-nav.js` must not persist. The banner starts `hidden`;
/// `quarto-nav.js` reveals it unless a remembered dismissal applies.
///
/// `close_label` is the localized accessible name of the close button.
/// Callers rewrite hrefs inside `content` before calling, as for the
/// footer.
pub fn announcement_to_html(announcement: &Announcement, close_label: &str) -> String {
    let mut html = format!(
        "<div id=\"quarto-announcement\" data-announcement-id=\"{}\"",
        escape_attr(&announcement.id)
    );
    if !announcement.remember_dismissal {
        html.push_str(" data-announcement-remember=\"false\"");
    }
    html.push_str(&format!(
        " class=\"alert alert-{} hidden\">",
        announcement.kind.as_str()
    ));
    if let Some(ref icon) = announcement.icon {
        html.push_str(&format!(
            "<i class=\"bi bi-{} quarto-announcement-icon\" aria-hidden=\"true\"></i>",
            escape_attr(icon)
        ));
    }
    html.push_str("<div class=\"quarto-announcement-content\">");
    html.push_str(&render_announcement_content(&announcement.content));
    html.push_str("</div>");
    if announcement.dismissable {
        html.push_str(&format!(
            "<button type=\"button\" class=\"quarto-announcement-action\" aria-label=\"{}\">\
             <i class=\"bi bi-x-lg\" aria-hidden=\"true\"></i></button>",
            escape_attr(close_label)
        ));
    }
    html.push_str("</div>");
    html
}

/// Announcement content: inlines render inline (a one-line banner, the
/// common case); blocks render one `<p>` per text-bearing block, which
/// matches Q1's rendered-markdown output and the SCSS that zeroes the
/// paragraph margins. Unlike the footer's [`render_text`], separate
/// paragraphs stay separate.
fn render_announcement_content(cv: &ConfigValue) -> String {
    let ConfigValueKind::PandocBlocks(blocks) = &cv.value else {
        return render_text(cv);
    };
    let mut out = String::new();
    for block in blocks {
        let mut inner = String::new();
        push_blocks_text(&mut inner, std::slice::from_ref(block));
        if !inner.is_empty() {
            out.push_str("<p>");
            out.push_str(&inner);
            out.push_str("</p>");
        }
    }
    out
}

/// Render a complete sidebar element.
///
/// Emits `<nav id="quarto-sidebar" class="sidebar sidebar-…">…</nav>`
/// using Bootstrap 5-compatible class names that match Quarto 1's
/// vocabulary so Q1 CSS (`resources/scss/`) styles the result without
/// modification.
///
/// The caller is responsible for having rewritten `.qmd`-valued hrefs
/// to their format-specific output hrefs before calling this function
/// — see `SidebarRenderTransform` in `quarto-core`. This keeps
/// `quarto-navigation` format-agnostic (see
/// `claude-notes/plans/2026-04-24-websites-phase-2.md` §Decision 7/8).
///
/// `home_url` is the page-relative URL the sidebar title's anchor
/// links to (the website root directory). Callers compute it via
/// `ResourceResolverContext::page_url_for_site_root_dir`; pass `"./"`
/// in unit tests / single-doc fallbacks. See bd-jgeu.
///
/// Phase 2 emits structurally-correct collapse markup (`data-bs-*`
/// attributes, `aria-expanded`), but the actual JS glue lives in
/// Phase 5 (`site_libs/`); until then the chevrons are inert.
/// Render a breadcrumb trail — Q1's `.quarto-page-breadcrumbs` markup
/// (bd-breadcrumbs-missing-1vpuqh34):
///
/// ```html
/// <nav class="quarto-page-breadcrumbs …" aria-label="Breadcrumbs">
///   <ol class="breadcrumb">
///     <li class="breadcrumb-item"><a href="…">Text</a></li>
///     …
///   </ol>
/// </nav>
/// ```
///
/// `extra_classes` tags the placement variant — the title-block
/// instance carries `quarto-title-breadcrumbs d-none d-lg-block`; the
/// (future) secondary-nav instance carries none. Crumbs without text
/// are skipped (Q1's `item.text || item.icon` filter, minus icons —
/// q2 crumbs have no icon field yet); crumbs without an href render
/// as unlinked text. Pure and resolver-free like its siblings —
/// callers resolve crumb hrefs before rendering.
pub fn breadcrumbs_to_html(crumbs: &[Crumb], extra_classes: &[&str], label: &str) -> String {
    let mut classes = String::from("quarto-page-breadcrumbs");
    for cls in extra_classes {
        classes.push(' ');
        classes.push_str(cls);
    }
    let mut html = format!(
        "<nav class=\"{}\" aria-label=\"{}\"><ol class=\"breadcrumb\">",
        classes,
        escape_attr(label)
    );
    for crumb in crumbs {
        let Some(text_cv) = &crumb.text else {
            continue;
        };
        let text = render_text(text_cv);
        html.push_str("<li class=\"breadcrumb-item\">");
        match &crumb.href {
            Some(href) => {
                html.push_str("<a href=\"");
                html.push_str(&escape_attr(href));
                html.push_str("\">");
                html.push_str(&text);
                html.push_str("</a>");
            }
            None => html.push_str(&text),
        }
        html.push_str("</li>");
    }
    html.push_str("</ol></nav>");
    html
}

/// What the narrow-viewport bar shows between the sidebar toggle and
/// the right edge — Q1's two `nav-before-body.ejs` branches.
pub enum SecondaryNavContent<'a> {
    /// `bread-crumbs` enabled: already-rendered `nav.quarto-page-breadcrumbs`
    /// markup. The mobile instance takes **no** extra classes (the
    /// title-block instance is the one carrying `quarto-title-breadcrumbs
    /// d-none d-lg-block`).
    Breadcrumbs(&'a str),
    /// `bread-crumbs: false`: the page title, collapsed into the bar.
    CollapsedTitle(&'a ConfigValue),
}

/// Render `nav.quarto-secondary-nav` — the whole narrow-viewport
/// navigation bar (bd-26bf3j1y). Hidden at `lg`+ by SCSS.
///
/// Ported from Q1 `nav-before-body.ejs:64-93`, checked against the
/// rendered output of a Q1 site rather than the template alone. The
/// differences recorded when it was ported, and their status (a third —
/// no `quartoToggleHeadroom` onclick hooks — was closed by bd-ersobfbt,
/// which ships headroom):
///
/// - **No search button.** Q1's calls `window.quartoOpenSearch()`
///   unguarded; q2 has no search yet (bd-6cme), so the button would
///   throw on click.
/// - *(Resolved, bd-3bg8h1rx.)* The click-anywhere `a.flex-grow-1`
///   carries no `role` and no `aria-*`, as in Q1 since quarto-cli
///   #14826. It is a pointer convenience, not a focusable control
///   (no `href`); `role="navigation"` made it an unnamed landmark,
///   and the duplicated `aria-controls`/`aria-label` described a
///   control that the button beside it already is.
///
/// The toggle targets `.quarto-sidebar-collapse-item`, which
/// [`sidebar_to_html`] puts on `nav#quarto-sidebar` and on the glass
/// pane beside it. Both halves must ship together — a toggle pointed at
/// markup that doesn't exist is why this work was split out of
/// bd-breadcrumbs-missing-1vpuqh34 in the first place.
pub fn secondary_nav_to_html(
    content: SecondaryNavContent<'_>,
    toggle_label: &str,
    search_label: Option<&str>,
    landmark_label: &str,
) -> String {
    let label = escape_attr(toggle_label);
    // Shared by the button and the click-anywhere link: both open the
    // same Bootstrap collapse target, and both freeze headroom while the
    // sidebar drawer is open so the header can't slide away from under
    // it (Q1 `nav-before-body.ejs:66-84`, bd-ersobfbt). The `onclick` is
    // guarded — inert when headroom.min.js isn't shipped (`pinned:`).
    // Only the button is the accessible control, so only it carries
    // the `aria-*` attributes (Q1 #14826, bd-3bg8h1rx).
    let collapse_attrs = "data-bs-toggle=\"collapse\" \
         data-bs-target=\".quarto-sidebar-collapse-item\" \
         onclick=\"if (window.quartoToggleHeadroom) { window.quartoToggleHeadroom(); }\"";
    let button_aria =
        format!("aria-controls=\"quarto-sidebar\" aria-expanded=\"false\" aria-label=\"{label}\"");

    // Landmark name (Q1 `nav-before-body.ejs:64`; bd-erecx4j8).
    let mut html = format!(
        "<nav class=\"quarto-secondary-nav\" aria-label=\"{}\">\n",
        escape_attr(landmark_label)
    );
    html.push_str("  <div class=\"container-fluid d-flex\">\n");
    html.push_str(&format!(
        "    <button type=\"button\" class=\"quarto-btn-toggle btn\" role=\"button\" \
         {collapse_attrs} {button_aria}>\n      \
         <i class=\"bi bi-layout-text-sidebar-reverse\"></i>\n    </button>\n"
    ));

    match content {
        SecondaryNavContent::Breadcrumbs(breadcrumbs_html) => {
            html.push_str("    ");
            html.push_str(breadcrumbs_html);
            html.push('\n');
            // Q1 follows the trail with a full-width link so tapping
            // the empty space in the bar also opens the sidebar.
            html.push_str(&format!(
                "    <a class=\"flex-grow-1\" {collapse_attrs}></a>\n"
            ));
        }
        SecondaryNavContent::CollapsedTitle(title) => {
            html.push_str(&format!(
                "    <a class=\"flex-grow-1 no-decor\" {collapse_attrs}>\n      \
                 <h1 class=\"quarto-secondary-nav-title\">{}</h1>\n    </a>\n",
                render_text(title)
            ));
        }
    }

    // Q1 `nav-before-body.ejs:83-87`: when the sidebar carries the
    // search box, the collapsed bar gets a button that opens it
    // (`window.quartoOpenSearch`, defined by `quarto-search.js`).
    // Guarded like the headroom hooks above: the hub-client preview
    // renders this chrome without the search scripts, where an
    // unguarded call would throw on click.
    if let Some(search_label) = search_label {
        html.push_str(&format!(
            "    <button type=\"button\" class=\"btn quarto-search-button\" aria-label=\"{}\" \
             onclick=\"if (window.quartoOpenSearch) {{ window.quartoOpenSearch(); }}\">\n      \
             <i class=\"bi bi-search\"></i>\n    </button>\n",
            escape_attr(search_label)
        ));
    }

    html.push_str("  </div>\n");
    html.push_str("</nav>\n");
    html
}

/// Render a sidebar **as if the page has no navbar**.
///
/// This convenience wrapper hardcodes
/// [`SidebarRenderOptions::has_navbar`]` = false`, which is not a
/// neutral default: it is the branch that *emits* the sidebar's own
/// `sidebar-header`/`sidebar-title` block. The gate lives at the
/// `SidebarTitle::Text(..) && !opts.has_navbar` condition in
/// [`sidebar_to_html_with_options`] — read the comment there (and its
/// FORWARD NOTE about a future `logo` field) before relying on this.
///
/// **Production code rendering a page sidebar must not call this.** Call
/// [`sidebar_to_html_with_options`] with the real `has_navbar`, obtained
/// from `page_has_navbar` in quarto-core's `transforms::config`, so the
/// title is suppressed on navbar pages for Q1 parity
/// (bd-sidebar-title-with-navbar-82wxow6m).
///
/// As of that change this wrapper has **no production callers** — every
/// caller is a test in this file that wants the navbar-free rendering.
pub fn sidebar_to_html(sidebar: &Sidebar, home_url: &str) -> String {
    sidebar_to_html_with_options(
        sidebar,
        &SidebarRenderOptions {
            home_url,
            appended_html: None,
            has_navbar: false,
            search: None,
            toggle_section_label: DEFAULT_TOGGLE_SECTION_LABEL,
            landmark_labels: &LandmarkLabels::default(),
        },
    )
}

/// Page-context options for [`sidebar_to_html_with_options`].
///
/// The Rust twin of the param bag `nav-before-body.ejs` hands to Q1's
/// `sidebar.ejs` partial (`{ sidebar, sidebarStyle, navbar, toc,
/// language, draftMode }`) — page context the sidebar renderer needs
/// beyond the `Sidebar` data itself is passed as named fields here
/// rather than accumulating positional parameters.
pub struct SidebarRenderOptions<'a> {
    /// Page-relative URL of the site root, used for the sidebar
    /// title's home link.
    pub home_url: &'a str,
    /// Extra HTML fragment appended inside the `nav#quarto-sidebar`
    /// element, after the menu — the seam for `toc-location: left`
    /// (bd-e2kpwy7n): quarto-core's `SidebarRenderTransform` passes
    /// the rendered `nav#TOC` block here so it lands after the nav
    /// items, matching Q1's `sidebar.ejs` merge order (items first,
    /// TOC target last).
    pub appended_html: Option<&'a str>,
    /// Whether the page also renders a navbar. When true, the
    /// sidebar's own title is suppressed — Q1's `sidebar.ejs:51` gates
    /// the title block on `!navbar`
    /// (bd-sidebar-title-with-navbar-82wxow6m). See the comment at the
    /// gate for why, and for what changes if `Sidebar` ever gains a
    /// `logo` field.
    pub has_navbar: bool,
    /// The search box to render in the sidebar, when search lives
    /// there (bd-6cme). `None` emits nothing.
    pub search: Option<SidebarSearch<'a>>,
    /// Localized `toggle-section` term. A linked section's chevron
    /// button is named `"{toggle_section_label}: {section text}"`
    /// (Q1 `sidebaritem.ejs`, bd-3bg8h1rx). Callers without a language
    /// table pass [`DEFAULT_TOGGLE_SECTION_LABEL`].
    pub toggle_section_label: &'a str,
    /// Localized landmark names. The sidebar is named
    /// [`LandmarkLabels::sidebar`] of `has_navbar` (bd-erecx4j8).
    pub landmark_labels: &'a LandmarkLabels,
}

/// English `navigation-site-label` term, the fallback for
/// [`Navbar::landmark_label`].
pub const DEFAULT_NAVIGATION_SITE_LABEL: &str = "Site";

/// English `toggle-dark-mode` term (`resources/language/_language.yml`),
/// the fallback for [`Navbar::dark_toggle_label`].
pub const DEFAULT_TOGGLE_DARK_MODE_LABEL: &str = "Toggle dark mode";

/// English `toggle-section` term (`resources/language/_language.yml`),
/// the fallback for [`SidebarRenderOptions::toggle_section_label`].
pub const DEFAULT_TOGGLE_SECTION_LABEL: &str = "Toggle section";

/// Accessible names for a page's `<nav>` landmarks: Quarto 1's
/// `navigation-*-label` language terms (quarto-cli #14813,
/// bd-erecx4j8, GH #1297).
///
/// A page carries several navigation landmarks: the navbar, the
/// narrow-viewport toolbar, the breadcrumbs, the sidebar and the
/// prev/next strip. Without names, a screen reader announces each one
/// as just "navigation", and axe's `landmark-unique` rule fails. Each
/// emitter takes its own label; quarto-core resolves the whole set
/// from the document's language table (`language::landmark_labels`).
/// [`Default`] is the English catalog (`resources/language/_language.yml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandmarkLabels {
    /// `navigation-site-label`: the navbar, or the sidebar of a page
    /// without a navbar.
    pub site: String,
    /// `navigation-section-label`: the sidebar of a page that also
    /// has a navbar.
    pub section: String,
    /// `navigation-toolbar-label`: `nav.quarto-secondary-nav`.
    pub toolbar: String,
    /// `navigation-page-label`: `nav.page-navigation`.
    pub page: String,
    /// `navigation-breadcrumbs-label`: `nav.quarto-page-breadcrumbs`.
    pub breadcrumbs: String,
}

impl LandmarkLabels {
    /// The sidebar's label. With a navbar, the navbar is the site's
    /// navigation and the sidebar navigates one section of it; without
    /// one, the sidebar is the site navigation. Quarto 1 `sidebar.ejs:1`:
    /// `navbar ? navigation-section-label : navigation-site-label`.
    pub fn sidebar(&self, has_navbar: bool) -> &str {
        if has_navbar {
            &self.section
        } else {
            &self.site
        }
    }
}

impl Default for LandmarkLabels {
    fn default() -> Self {
        Self {
            site: DEFAULT_NAVIGATION_SITE_LABEL.to_string(),
            section: "Section".to_string(),
            toolbar: "Toolbar".to_string(),
            page: "Page".to_string(),
            breadcrumbs: "Breadcrumbs".to_string(),
        }
    }
}

/// How the sidebar's search box renders (Quarto 1 `sidebar.ejs:68-75`
/// and `navtools.ejs:54-56`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarSearch<'a> {
    /// `true`: the overlay icon button among the sidebar tools;
    /// `false`: the inline textbox in a `.sidebar-search` wrapper.
    pub overlay: bool,
    /// Localized `search-label`, the box's `title`.
    pub label: &'a str,
}

/// [`sidebar_to_html`] with page context passed via [`SidebarRenderOptions`].
/// The sidebar's `tools:` as HTML: one icon link per tool, or an icon
/// button opening a dropdown for a tool with a `menu`. Port of Q1's
/// `navtools.ejs` (the `tools` loop). Empty when there are no tools.
///
/// More than two tools get `tools-wide`, which Q1 uses to let the row
/// drop under the title.
fn sidebar_tools_html(tools: &[SidebarTool]) -> String {
    if tools.is_empty() {
        return String::new();
    }
    let wide = if tools.len() > 2 { " tools-wide" } else { "" };
    let mut html = format!("\n      <div class=\"sidebar-tools-main{wide}\">\n");
    html.push_str(&tool_items_html(tools, "sidebar-tools-main-item"));
    html.push_str("      </div>\n    ");
    html
}

/// The links and dropdowns of a `tools:` list, shared by the sidebar and
/// the navbar. `menu_item_class` is the class Q1 gives a dropdown entry
/// (`sidebar-tools-main-item` or `quarto-navbar-tools-item`).
///
/// A menu's trigger is a `<button>` here (Q1 uses `<a href=""
/// role="link">`): it opens a menu and goes nowhere.
fn tool_items_html(tools: &[SidebarTool], menu_item_class: &str) -> String {
    let icon = |tool: &SidebarTool, extra: &str| match tool.icon.as_deref() {
        Some(name) if !name.is_empty() => format!(
            "<i class=\"bi bi-{}{extra}\" aria-hidden=\"true\"></i>",
            escape_attr(name)
        ),
        _ => String::new(),
    };
    let link_attrs = |tool: &SidebarTool| {
        let mut attrs = String::new();
        if let Some(target) = &tool.target {
            attrs.push_str(&format!(" target=\"{}\"", escape_attr(target)));
        }
        if let Some(rel) = &tool.rel {
            attrs.push_str(&format!(" rel=\"{}\"", escape_attr(rel)));
        }
        attrs
    };

    let mut html = String::new();
    let mut dropdowns = 0;
    for tool in tools {
        let label = escape_attr(&tool.text);
        if tool.menu.is_empty() {
            html.push_str(&format!(
                "        <a href=\"{}\" title=\"{label}\" aria-label=\"{label}\" \
                 class=\"quarto-navigation-tool px-1\"{}>{}</a>\n",
                escape_attr(tool.href.as_deref().unwrap_or("")),
                link_attrs(tool),
                icon(tool, "")
            ));
            continue;
        }
        let id = format!("quarto-navigation-tool-dropdown-{dropdowns}");
        dropdowns += 1;
        html.push_str(&format!(
            "        <div class=\"dropdown\">\n          \
             <button type=\"button\" id=\"{id}\" title=\"{label}\" aria-label=\"{label}\" \
             class=\"quarto-navigation-tool dropdown-toggle px-1\" \
             data-bs-toggle=\"dropdown\" aria-expanded=\"false\">{}</button>\n          \
             <ul class=\"dropdown-menu\" aria-labelledby=\"{id}\">\n",
            icon(tool, "")
        ));
        for item in &tool.menu {
            html.push_str(&format!(
                "            <li><a class=\"dropdown-item {menu_item_class}\" \
                 href=\"{}\"{}>{}{}</a></li>\n",
                escape_attr(item.href.as_deref().unwrap_or("")),
                link_attrs(item),
                icon(item, " pe-1"),
                escape_html(&item.text)
            ));
        }
        html.push_str("          </ul>\n        </div>\n");
    }
    html
}

pub fn sidebar_to_html_with_options(sidebar: &Sidebar, opts: &SidebarRenderOptions) -> String {
    let home_url = opts.home_url;
    let appended_html = opts.appended_html;
    let mut html = String::new();

    let style_class = match sidebar.style {
        SidebarStyle::Docked => "sidebar-docked",
        SidebarStyle::Floating => "sidebar-floating",
    };

    // `collapse collapse-horizontal quarto-sidebar-collapse-item` make
    // this a Bootstrap collapse target for the narrow-viewport toggle in
    // `secondary_nav_to_html` (bd-26bf3j1y); `overflow-auto` lets a long
    // menu scroll inside the drawer. Class order follows Q1's
    // `sidebar.ejs:1`.
    //
    // NOTE: `collapse` alone would hide the sidebar at EVERY width —
    // Bootstrap ships `.collapse:not(.show) { display: none }`. What
    // keeps it visible on desktop is the `media-breakpoint-up(lg)`
    // `#quarto-sidebar` display override in `_bootstrap-rules.scss`.
    // The two must stay together; `test_sidebar_stays_visible_at_lg_
    // despite_collapse_class` in quarto-sass guards the pairing,
    // because no markup assertion can see it.
    //
    // Named, not roled: the sidebar is site navigation, not a table of
    // contents, so it carries no `doc-toc` role (that belongs to
    // `nav#TOC` alone, bd-eczdzfqo). Its name depends on the navbar,
    // as in Q1 `sidebar.ejs:1` (bd-erecx4j8).
    html.push_str(&format!(
        "<nav id=\"quarto-sidebar\" class=\"sidebar collapse collapse-horizontal \
         quarto-sidebar-collapse-item sidebar-navigation {} overflow-auto\" \
         aria-label=\"{}\">\n",
        style_class,
        escape_attr(opts.landmark_labels.sidebar(opts.has_navbar))
    ));

    // Title header — emitted only when the title resolved to a concrete
    // value (`Text`) AND the page has no navbar. `Default` reaching the
    // renderer means the resolver had nothing to substitute (no
    // `website.title`); `Hidden` is an explicit `title: false`. Either
    // way, no header. The Bootstrap utility classes match Q1's
    // spacing/alignment for visual parity; they live here, not in the
    // data model, so we can swap them out when SCSS evolves. Subtitle is
    // parsed but not rendered yet.
    //
    // The `!opts.has_navbar` half is Q1's `sidebar.ejs:51` gate, dropped
    // when the markup was ported (bd-sidebar-title-with-navbar-82wxow6m).
    // The rationale is **navbar-item duplication**, not string
    // duplication: a sidebar whose section has a navbar item sees that
    // item render *active* on every page the sidebar covers
    // (`navbar_generate.rs` `mark_active` → `nav-link active` below), so
    // the navbar already tells the reader which section they are in and
    // a banner atop the sidebar merely restates it. The markup confirms
    // the intent — the element is an `<a href="/">` home link, and the
    // title defaults to `website.title`: it is site/section branding for
    // when no navbar carries it, not a heading for the sidebar's
    // contents. Verified against Q1 as a matrix: the suppression holds
    // even when the sidebar title and the site title are different
    // strings, and even when the navbar carries no brand text at all —
    // so this must NOT be narrowed into an equality check. Only the
    // sidebar's own `title:` is affected; `- section:` labels inside
    // `contents:` render normally.
    //
    // FORWARD NOTE: Q1 actually has *two* gates — an outer wrapper on
    // `sidebar.logo || (sidebar.title && !navbar)` and an inner title
    // block on `!navbar && sidebar.title`. They collapse into this one
    // only because `Sidebar` has no `logo` field. When a `logo` lands,
    // split them back apart so a logo still emits `sidebar-header`
    // (plus `sidebar-header-stacked` when both are configured) under a
    // navbar, while the title stays suppressed.
    if let SidebarTitle::Text(ref title_cv) = sidebar.title
        && !opts.has_navbar
    {
        html.push_str("  <div class=\"sidebar-header pt-lg-2 mt-2 text-left\">\n");
        // The tools sit inside the title element, after the home link
        // (Q1 `sidebar.ejs`, `toolsLocation === "title"`).
        html.push_str(&format!(
            "    <div class=\"sidebar-title mb-0 py-0\"><a href=\"{}\">{}</a>{}</div>\n",
            escape_attr(home_url),
            render_text(title_cv),
            sidebar_tools_html(&sidebar.tools)
        ));
        html.push_str("  </div>\n");
    } else {
        // No title to sit beside (a navbar is present, or the title is
        // off): the tools take a line of their own above the search box.
        html.push_str(&sidebar_tools_html(&sidebar.tools));
    }

    // Search box (bd-6cme). Textbox: Q1 `sidebar.ejs:68-75`. Overlay:
    // Q1 renders it among the sidebar tools (`navtools.ejs:54-56`);
    // q2 has no sidebar `tools:` yet, so the tools container holds
    // just the search tool.
    if let Some(search) = opts.search {
        let label = escape_attr(search.label);
        if search.overlay {
            html.push_str(&format!(
                "  <div class=\"sidebar-tools-main\">\n    <div id=\"quarto-search\" \
                 class=\"quarto-navigation-tool px-1\" title=\"{label}\"></div>\n  </div>\n"
            ));
        } else {
            html.push_str(&format!(
                "  <div class=\"mt-2 flex-shrink-0 align-items-center\">\n    \
                 <div class=\"sidebar-search\">\n      \
                 <div id=\"quarto-search\" class=\"\" title=\"{label}\"></div>\n    \
                 </div>\n  </div>\n"
            ));
        }
    }

    if !sidebar.contents.is_empty() {
        html.push_str("  <div class=\"sidebar-menu-container\">\n");
        html.push_str("    <ul class=\"list-unstyled mt-1\">\n");
        for (idx, entry) in sidebar.contents.iter().enumerate() {
            render_sidebar_entry(
                &mut html,
                entry,
                1,
                &[idx],
                &SectionRenderCtx {
                    collapse_level: sidebar.collapse_level,
                    toggle_section_label: opts.toggle_section_label,
                },
            );
        }
        html.push_str("    </ul>\n");
        html.push_str("  </div>\n");
    }

    if let Some(extra) = appended_html {
        html.push_str(extra);
    }
    html.push_str("</nav>\n");
    // Click-catching glass pane, a SIBLING of the sidebar (Q1
    // `sidebar.ejs:100`). It shares the collapse-item class, so tapping
    // the dimmed area outside an open drawer closes it — the only way
    // out on a phone besides the toggle. SCSS gives it a z-index and a
    // tint only below `lg`; at `lg`+ it is `display: none`.
    html.push_str(
        "<div id=\"quarto-sidebar-glass\" class=\"quarto-sidebar-collapse-item\" \
         data-bs-toggle=\"collapse\" data-bs-target=\".quarto-sidebar-collapse-item\"></div>\n",
    );
    html
}

/// Render the prev/next page-navigation strip.
///
/// Emits `<nav class="page-navigation">` containing two `<div>`
/// wrappers (`nav-page-previous`, `nav-page-next`). Each wrapper holds
/// an `<a class="pagination-link">` only when the corresponding side
/// is `Some(_)`. The `<div>` is always emitted so the CSS layout
/// retains its two-column symmetry — matches Q1's
/// `nav-after-body-postamble.ejs`.
///
/// Hrefs are taken verbatim. Callers (e.g. `PageNavRenderTransform` in
/// `quarto-core`) are responsible for rewriting `.qmd` source paths to
/// format-specific output hrefs before calling this function.
///
/// `aria-label` defaults to the item's plain-text `text`; falls back
/// to the `href` if the text is missing or empty.
pub fn page_navigation_to_html(page_nav: &PageNavigation, label: &str) -> String {
    let mut html = String::new();
    // Landmark name (Q1 `nav-after-body-postamble.ejs:4`; bd-erecx4j8).
    html.push_str(&format!(
        "<nav class=\"page-navigation\" aria-label=\"{}\">\n",
        escape_attr(label)
    ));
    render_page_nav_side(&mut html, "previous", page_nav.prev.as_ref());
    render_page_nav_side(&mut html, "next", page_nav.next.as_ref());
    html.push_str("</nav>\n");
    html
}

/// Render the repository-action links as Q1's `.toc-actions` block.
///
/// `extra_classes` are appended to the wrapper's class list — the
/// footer copy carries `d-sm-block d-md-none` so it is the
/// small-screen fallback for the TOC copy.
///
/// Link text is emitted **unescaped**: it comes from the language
/// terms, and Q1 assigns it via `a.innerHTML`. q2's own
/// `toc_block_html` interpolates the `toc-title` term the same way.
/// URLs and classes are escaped.
///
/// Returns an empty string for an empty link list, so callers can
/// store the result unconditionally and gate on emptiness.
pub fn repo_actions_to_html(
    links: &[crate::repo_actions::RepoActionLink],
    extra_classes: &[&str],
    link_target: Option<&str>,
    link_rel: Option<&str>,
) -> String {
    if links.is_empty() {
        return String::new();
    }

    let mut class = String::from("toc-actions");
    for extra in extra_classes {
        class.push(' ');
        class.push_str(extra);
    }

    let mut html = format!("<div class=\"{}\"><ul>", escape_attr(&class));
    for link in links {
        html.push_str("<li><a href=\"");
        html.push_str(&escape_attr(&link.url));
        html.push('"');
        if let Some(target) = link_target {
            html.push_str(&format!(" target=\"{}\"", escape_attr(target)));
        }
        if let Some(rel) = link_rel {
            html.push_str(&format!(" rel=\"{}\"", escape_attr(rel)));
        }
        html.push_str(" class=\"toc-action\"><i class=\"bi ");
        match link.icon.as_deref() {
            Some(icon) => html.push_str(&format!("bi-{icon}")),
            None => html.push_str("empty"),
        }
        html.push_str("\"></i>");
        html.push_str(&link.text);
        html.push_str("</a></li>");
    }
    html.push_str("</ul></div>");
    html
}

fn render_page_nav_side(html: &mut String, side: &str, item: Option<&NavigationItem>) {
    html.push_str(&format!("  <div class=\"nav-page nav-page-{}\">\n", side));
    if let Some(item) = item {
        let href = item.href.as_deref().unwrap_or("");
        let text_html = item
            .text
            .as_ref()
            .map(render_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| escape_html(href));
        let aria_source = item
            .text
            .as_ref()
            .and_then(|cv| cv.as_plain_text())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| href.to_string());
        html.push_str(&format!(
            "    <a href=\"{}\" class=\"pagination-link\" aria-label=\"{}\">\n",
            escape_attr(href),
            escape_attr(&aria_source)
        ));
        if side == "previous" {
            html.push_str("      <i class=\"bi bi-arrow-left-short\"></i>\n");
            html.push_str(&format!(
                "      <span class=\"nav-page-text\">{}</span>\n",
                text_html
            ));
        } else {
            html.push_str(&format!(
                "      <span class=\"nav-page-text\">{}</span>\n",
                text_html
            ));
            html.push_str("      <i class=\"bi bi-arrow-right-short\"></i>\n");
        }
        html.push_str("    </a>\n");
    }
    html.push_str("  </div>\n");
}

// --- Private helpers ---------------------------------------------------------

/// Render the navbar brand in Q1's `navbrand.ejs` shape
/// (bd-navbar-logo-unstyled-gbzd8vcu): a `.navbar-brand-container`
/// div wrapping a `.navbar-brand.navbar-brand-logo` anchor for the
/// logo and a separate `.navbar-brand` anchor with a `.navbar-title`
/// span — the hooks Q1-documented user CSS keys on. Both anchors use
/// `logo_href || home_url` (Q2 keeps the relative fallback instead of
/// Q1's absolute `/index.html` — bd-root-relative-paths-design).
///
/// Deliberate deviation from Q1: a single logo (identical normalized
/// halves) emits ONE unclassed `<img class="navbar-logo">` where Q1
/// duplicates it as `light-content` + `dark-content`; distinct
/// variants emit the classed pair, toggled by `_light-dark.scss`'s
/// `body.quarto-light`/`body.quarto-dark` rules.
fn render_brand(navbar: &Navbar, fallback: Option<&ConfigValue>, home_url: &str) -> Option<String> {
    let href = escape_attr(navbar.logo_href.as_deref().unwrap_or(home_url));

    let logo_anchor = navbar.logo.as_ref().map(|logo| {
        let img = |variant: &LogoVariant, class: &str| {
            format!(
                "<img src=\"{}\" alt=\"{}\" class=\"{}\">",
                escape_attr(&variant.path),
                variant.alt.as_deref().map(escape_attr).unwrap_or_default(),
                class
            )
        };
        let imgs = if logo.is_single() {
            img(&logo.light, "navbar-logo")
        } else {
            format!(
                "{}{}",
                img(&logo.light, "navbar-logo light-content"),
                img(&logo.dark, "navbar-logo dark-content")
            )
        };
        format!(
            "<a href=\"{}\" class=\"navbar-brand navbar-brand-logo\">{}</a>",
            href, imgs
        )
    });

    let title_anchor = match &navbar.title {
        NavbarTitle::Hidden => None,
        NavbarTitle::Text(cv) => Some(render_text(cv)),
        // The fallback (`website.title` → document `title`) is a
        // ConfigValue so PandocInlines-shaped titles — the common form
        // once ConfigMarkdownTransform has run — render as inlines
        // (raw HTML honored) instead of being flattened and escaped.
        NavbarTitle::Default => fallback.map(render_text),
    }
    .map(|title_html| {
        format!(
            "<a class=\"navbar-brand\" href=\"{}\"><span class=\"navbar-title\">{}</span></a>",
            href, title_html
        )
    });

    // Nothing to show? Skip brand entirely.
    if logo_anchor.is_none() && title_anchor.is_none() {
        return None;
    }

    let mut inner = String::new();
    if let Some(l) = logo_anchor {
        inner.push_str(&l);
    }
    if let Some(t) = title_anchor {
        inner.push_str(&t);
    }

    Some(format!(
        "<div class=\"navbar-brand-container mx-auto\">{}</div>",
        inner
    ))
}

/// `align_end` adds Bootstrap's `dropdown-menu-end` to dropdown menus, as Q1
/// does for the right navbar section, so they don't overflow the page edge.
fn render_navbar_item(item: &NavigationItem, indent: usize, align_end: bool) -> String {
    let pad = " ".repeat(indent);

    // Dropdown submenu: item has a menu and (typically) no direct href.
    if !item.menu.is_empty() {
        let text = navbar_text(item, MENU_TEXT);
        let label = text
            .as_ref()
            .map(|t| t.html.clone())
            .or_else(|| item.icon.as_deref().map(render_icon))
            .unwrap_or_default();
        let aria = navbar_aria_fallback(item, text.as_ref())
            .map(|a| format!(" {}", a))
            .unwrap_or_default();
        let mut out = String::new();
        out.push_str(&format!("{}<li class=\"nav-item dropdown\">\n", pad));
        out.push_str(&format!(
            "{}  <a class=\"nav-link dropdown-toggle\" href=\"#\" role=\"button\" \
             data-bs-toggle=\"dropdown\" aria-expanded=\"false\"{}>{}</a>\n",
            pad, aria, label
        ));
        let menu_class = if align_end {
            "dropdown-menu dropdown-menu-end"
        } else {
            "dropdown-menu"
        };
        out.push_str(&format!("{}  <ul class=\"{}\">\n", pad, menu_class));
        for sub in &item.menu {
            out.push_str(&render_dropdown_item(sub, indent + 4));
        }
        out.push_str(&format!("{}  </ul>\n", pad));
        out.push_str(&format!("{}</li>\n", pad));
        return out;
    }

    // Plain link.
    let mut anchor_attrs = navbar_link_attrs(item);
    let label = render_navbar_label(item, MENU_TEXT);

    let href = item.href.as_deref().unwrap_or("#");
    // Q1 parity: the active link also carries `aria-current="page"`
    // (GH #1064).
    let class = if item.active {
        "class=\"nav-link active\" aria-current=\"page\""
    } else {
        "class=\"nav-link\""
    };
    anchor_attrs.insert(0, format!("href=\"{}\"", escape_attr(href)));
    anchor_attrs.insert(1, class.to_string());

    format!(
        "{}<li class=\"nav-item\"><a {}>{}</a></li>\n",
        pad,
        anchor_attrs.join(" "),
        label
    )
}

fn render_dropdown_item(item: &NavigationItem, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let mut attrs = navbar_link_attrs(item);
    let label = render_navbar_label(item, DROPDOWN_TEXT);
    let href = item.href.as_deref().unwrap_or("#");
    let class = if item.active {
        "class=\"dropdown-item active\""
    } else {
        "class=\"dropdown-item\""
    };
    attrs.insert(0, format!("href=\"{}\"", escape_attr(href)));
    attrs.insert(1, class.to_string());
    format!("{}<li><a {}>{}</a></li>\n", pad, attrs.join(" "), label)
}

/// A navbar item's rendered text, plus whether some viewport range
/// shows no text at all (a blank variant).
struct NavbarText {
    html: String,
    has_blank_range: bool,
}

/// Text span class for navbar links and dropdown toggles.
const MENU_TEXT: &str = "menu-text";
/// Text span class for dropdown menu entries.
const DROPDOWN_TEXT: &str = "dropdown-text";

/// Render a navbar item's text. As in Q1, scalar text is wrapped in a
/// `<span class="{span_class}">` (`menu-text` for links and toggles,
/// `dropdown-text` for dropdown entries; GH #1372). With breakpoint
/// variants (bd-navbar-responsive-text-am98rw95), each distinct run of
/// variants becomes such a span carrying Bootstrap display utilities
/// that show it only within its breakpoint range; the lowest variant
/// also covers every narrower width. Blank ranges emit no span.
/// Adjacent variants that render identically merge, and a single
/// remaining run renders exactly like scalar text. `None` when there is
/// no text to show.
fn navbar_text(item: &NavigationItem, span_class: &str) -> Option<NavbarText> {
    if item.text_variants.is_empty() {
        return item.text.as_ref().map(|cv| NavbarText {
            html: format!("<span class=\"{}\">{}</span>", span_class, render_text(cv)),
            has_blank_range: false,
        });
    }

    // (start breakpoint, html); blank variants render as "".
    let mut runs: Vec<(Breakpoint, String)> = Vec::new();
    for (bp, cv) in &item.text_variants {
        let html = if is_blank_text(cv) {
            String::new()
        } else {
            render_text(cv)
        };
        if runs.last().is_some_and(|(_, prev)| *prev == html) {
            continue;
        }
        runs.push((*bp, html));
    }

    let has_blank_range = runs.iter().any(|(_, html)| html.is_empty());
    if runs.len() == 1 {
        let html = runs.pop().map(|(_, html)| html).unwrap_or_default();
        return (!html.is_empty()).then(|| NavbarText {
            html: format!("<span class=\"{}\">{}</span>", span_class, html),
            has_blank_range: false,
        });
    }

    let mut html = String::new();
    for (i, (bp, run_html)) in runs.iter().enumerate() {
        if run_html.is_empty() {
            continue;
        }
        let from = if i == 0 { Breakpoint::Xs } else { *bp };
        let until = runs.get(i + 1).map(|(next, _)| *next);
        let mut classes = vec![span_class.to_string()];
        classes.extend(range_classes(from, until));
        html.push_str(&format!(
            "<span class=\"{}\">{}</span>",
            classes.join(" "),
            run_html
        ));
    }
    Some(NavbarText {
        html,
        has_blank_range,
    })
}

/// `aria-label` to add when some viewport range shows no text and the
/// author gave none: the canonical (widest) text, so the link keeps an
/// accessible name at every width. Hidden variants are `display: none`
/// and therefore already absent from the accessibility tree.
fn navbar_aria_fallback(item: &NavigationItem, text: Option<&NavbarText>) -> Option<String> {
    if item.aria_label.is_some() || !text.is_some_and(|t| t.has_blank_range) {
        return None;
    }
    let label = item.text.as_ref()?.as_plain_text()?;
    let label = label.trim();
    (!label.is_empty()).then(|| format!("aria-label=\"{}\"", escape_attr(label)))
}

/// [`link_attrs`] plus the navbar's responsive-text `aria-label`
/// fallback.
fn navbar_link_attrs(item: &NavigationItem) -> Vec<String> {
    let mut attrs = link_attrs(item);
    if let Some(aria) = navbar_aria_fallback(item, navbar_text(item, MENU_TEXT).as_ref()) {
        attrs.insert(0, aria);
    }
    attrs
}

/// Icon plus text for a navbar link or dropdown entry.
fn render_navbar_label(item: &NavigationItem, span_class: &str) -> String {
    let mut parts = Vec::new();
    if let Some(ref icon) = item.icon {
        parts.push(render_icon(icon));
    }
    if let Some(text) = navbar_text(item, span_class) {
        parts.push(text.html);
    }
    parts.join(" ")
}

fn render_item_label(item: &NavigationItem) -> String {
    let mut parts = Vec::new();
    if let Some(ref icon) = item.icon {
        parts.push(render_icon(icon));
    }
    if let Some(ref text_cv) = item.text {
        parts.push(render_text(text_cv));
    }
    if parts.is_empty() {
        // Fall back to a bare space so the anchor has some content.
        return String::new();
    }
    parts.join(" ")
}

fn render_icon(icon: &str) -> String {
    format!("<i class=\"bi bi-{}\"></i>", escape_attr(icon))
}

/// Sidebar-wide settings every nested section render needs.
struct SectionRenderCtx<'a> {
    collapse_level: u32,
    toggle_section_label: &'a str,
}

/// Render one sidebar entry. `path` is the 0-based tree-path used to
/// derive stable section anchors for the Bootstrap collapse targets.
fn render_sidebar_entry(
    html: &mut String,
    entry: &SidebarEntry,
    depth: u32,
    path: &[usize],
    ctx: &SectionRenderCtx,
) {
    match entry {
        SidebarEntry::Link { item } => {
            render_sidebar_leaf(html, item, item.active, depth);
        }
        SidebarEntry::Section {
            text,
            href,
            href_source: _,
            id,
            contents,
            expanded,
            active,
        } => {
            render_sidebar_section(
                html,
                text.as_ref(),
                href.as_deref(),
                id.as_deref(),
                contents,
                *expanded,
                *active,
                depth,
                path,
                ctx,
            );
        }
        SidebarEntry::Separator => {
            html.push_str("      <li class=\"px-0\"><hr class=\"sidebar-divider\"></li>\n");
        }
        SidebarEntry::Heading(text) => {
            html.push_str(&format!(
                "      <li class=\"sidebar-item\"><span class=\"menu-text\">{}</span></li>\n",
                render_text(text)
            ));
        }
        SidebarEntry::Auto(_) => {
            // Auto entries should have been expanded by the Generate
            // step. If one survived to Render it's a bug upstream;
            // skip it silently rather than emit bogus HTML.
        }
    }
}

fn render_sidebar_leaf(html: &mut String, item: &NavigationItem, active: bool, _depth: u32) {
    let mut link_classes = String::from("sidebar-item-text sidebar-link");
    if active {
        link_classes.push_str(" active");
    }
    let label = render_sidebar_item_label(item);
    let href = item.href.as_deref().unwrap_or("#");
    let mut extra_attrs = Vec::new();
    if let Some(ref label) = item.aria_label {
        extra_attrs.push(format!("aria-label=\"{}\"", escape_attr(label)));
    }
    if let Some(ref rel) = item.rel {
        extra_attrs.push(format!("rel=\"{}\"", escape_attr(rel)));
    }
    if let Some(ref target) = item.target {
        extra_attrs.push(format!("target=\"{}\"", escape_attr(target)));
    }
    let extras = if extra_attrs.is_empty() {
        String::new()
    } else {
        format!(" {}", extra_attrs.join(" "))
    };
    html.push_str("      <li class=\"sidebar-item\">\n");
    html.push_str("        <div class=\"sidebar-item-container\">\n");
    html.push_str(&format!(
        "          <a href=\"{}\" class=\"{}\"{}>{}</a>\n",
        escape_attr(href),
        link_classes,
        extras,
        label
    ));
    html.push_str("        </div>\n");
    html.push_str("      </li>\n");
}

/// Render a collapsible sidebar section (Q1 `sidebaritem.ejs`, as of
/// quarto-cli #14826 / bd-3bg8h1rx).
///
/// The disclosure control is always a `<button>`, so it is reachable by
/// keyboard and exposes the button role:
///
/// - **With `href`**: the header stays an `<a>` link, and a separate
///   chevron `<button>` beside it is named
///   `"{toggle-section}: {plain text}"` (the visible chevron says
///   nothing).
/// - **Without `href`**: one `<button>` holds both the label and the
///   chevron — a single tab stop, named by its visible text.
///
/// Either way the label `<span>` carries `{id}-label`, which names the
/// disclosed `<ul>` via `aria-labelledby`.
#[allow(clippy::too_many_arguments)]
fn render_sidebar_section(
    html: &mut String,
    text: Option<&ConfigValue>,
    href: Option<&str>,
    explicit_id: Option<&str>,
    contents: &[SidebarEntry],
    expanded: bool,
    active: bool,
    depth: u32,
    path: &[usize],
    ctx: &SectionRenderCtx,
) {
    let section_id = explicit_id.map_or_else(|| default_section_id(path), |s| s.to_string());
    let section_id_attr = escape_attr(&section_id);
    let label = text.map(render_text).unwrap_or_default();
    let label_span =
        format!("<span class=\"menu-text\" id=\"{section_id_attr}-label\">{label}</span>");
    // A section is collapsed by default when its depth is at or below
    // the user's `collapse-level`, unless `expanded: true` was set
    // (either by YAML or by the active-state expander).
    let is_collapsed = !expanded && depth >= ctx.collapse_level;
    let collapsed_class = if is_collapsed { " collapsed" } else { "" };
    // Shared by both button forms: Bootstrap's collapse plugin keeps
    // `aria-expanded` in sync, which also drives the chevron rotation
    // in `_bootstrap-rules.scss`.
    let disclosure_attrs = format!(
        "data-bs-toggle=\"collapse\" data-bs-target=\"#{section_id_attr}\" \
         aria-controls=\"{section_id_attr}\" aria-expanded=\"{}\"",
        if is_collapsed { "false" } else { "true" }
    );

    html.push_str("      <li class=\"sidebar-item sidebar-item-section\">\n");
    html.push_str("        <div class=\"sidebar-item-container\">\n");

    if let Some(href) = href {
        // `active` marks the section's own page as current
        // (bd-gtpwby98); only a linked header can be the current page.
        let active_class = if active { " active" } else { "" };
        html.push_str(&format!(
            "          <a href=\"{}\" class=\"sidebar-item-text sidebar-link{}\">{}</a>\n",
            escape_attr(href),
            active_class,
            label_span
        ));
        // Attributes don't parse markup: name the button with the
        // plain text of a formatted title (Q1 `item.plainText`).
        let plain = text.and_then(|t| t.as_plain_text()).unwrap_or_default();
        html.push_str(&format!(
            "          <button type=\"button\" class=\"sidebar-item-toggle text-start{}\" \
             {} aria-label=\"{}: {}\">\n",
            collapsed_class,
            disclosure_attrs,
            escape_attr(ctx.toggle_section_label),
            escape_attr(&plain)
        ));
        html.push_str(
            "            <i class=\"bi bi-chevron-right ms-2\" aria-hidden=\"true\"></i>\n",
        );
        html.push_str("          </button>\n");
    } else {
        html.push_str(&format!(
            "          <button type=\"button\" class=\"sidebar-item-text sidebar-item-toggle \
             sidebar-link text-start{}\" {}>{}<i class=\"bi bi-chevron-right\" \
             aria-hidden=\"true\"></i></button>\n",
            collapsed_class, disclosure_attrs, label_span
        ));
    }
    html.push_str("        </div>\n");

    // Children.
    let show_class = if is_collapsed { "" } else { " show" };
    html.push_str(&format!(
        "        <ul id=\"{section_id_attr}\" aria-labelledby=\"{section_id_attr}-label\" \
         class=\"collapse list-unstyled sidebar-section depth{}{}\">\n",
        depth, show_class
    ));
    for (child_idx, child) in contents.iter().enumerate() {
        let mut child_path = path.to_vec();
        child_path.push(child_idx);
        render_sidebar_entry(html, child, depth + 1, &child_path, ctx);
    }
    html.push_str("        </ul>\n");
    html.push_str("      </li>\n");
}

fn render_sidebar_item_label(item: &NavigationItem) -> String {
    let mut parts = Vec::new();
    if let Some(ref icon) = item.icon {
        parts.push(render_icon(icon));
    }
    if let Some(ref text_cv) = item.text {
        parts.push(format!(
            "<span class=\"menu-text\">{}</span>",
            render_text(text_cv)
        ));
    } else if let Some(ref href) = item.href {
        // Fall back to the href when no text is given (rare). Q1
        // shows the filename stem; we show the raw href for
        // simplicity. Users who care write `text:`.
        parts.push(format!(
            "<span class=\"menu-text\">{}</span>",
            escape_html(href)
        ));
    }
    parts.join(" ")
}

/// Stable anchor id for a nameless section. Uses the tree path so the
/// same section in the same sidebar always maps to the same id.
fn default_section_id(path: &[usize]) -> String {
    let mut s = String::from("quarto-sidebar-section");
    for p in path {
        s.push('-');
        s.push_str(&p.to_string());
    }
    s
}

fn link_attrs(item: &NavigationItem) -> Vec<String> {
    let mut attrs = Vec::new();
    if let Some(ref label) = item.aria_label {
        attrs.push(format!("aria-label=\"{}\"", escape_attr(label)));
    }
    if let Some(ref rel) = item.rel {
        attrs.push(format!("rel=\"{}\"", escape_attr(rel)));
    }
    if let Some(ref target) = item.target {
        attrs.push(format!("target=\"{}\"", escape_attr(target)));
    }
    attrs
}

fn render_footer_region(
    html: &mut String,
    class: &str,
    region: &FooterRegion,
    append: Option<&str>,
) {
    let inner = match region {
        FooterRegion::Empty => String::new(),
        FooterRegion::Text(cv) => render_text(cv),
        FooterRegion::Items(items) => {
            // Quarto 1's class list. `.footer-items` is what the footer SCSS
            // targets for inline-flex alignment within a region. No `.nav`:
            // it sets `flex-wrap: wrap`, which splits e.g. a logo and a
            // copyright line onto separate lines (GH #1066).
            let mut s = String::from("\n      <ul class=\"footer-items list-unstyled\">\n");
            for item in items {
                s.push_str(&render_footer_item(item, 8));
            }
            s.push_str("      </ul>\n    ");
            s
        }
    };
    html.push_str(&format!(
        "    <div class=\"{}\">{}{}</div>\n",
        class,
        inner,
        append.unwrap_or("")
    ));
}

fn render_footer_item(item: &NavigationItem, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let label = render_item_label(item);

    // No href: emit the label directly in the `<li>`, with no wrapping
    // anchor (bd-page-footer-items-f4th80mj, defect 5). Q1 does the same,
    // and the sidebar already takes this shape for `SidebarEntry::Heading`.
    //
    // This is not cosmetic: item `text:` is markdown now, so a label
    // carrying its own `<a>` — the common cookie-preferences pattern —
    // would otherwise land *inside* this anchor and produce nested
    // anchors, which is invalid HTML.
    let Some(href) = item.href.as_deref() else {
        return format!("{}<li class=\"nav-item\">{}</li>\n", pad, label);
    };

    let mut attrs = link_attrs(item);
    attrs.insert(0, format!("href=\"{}\"", escape_attr(href)));
    attrs.insert(1, "class=\"nav-link\"".to_string());
    format!(
        "{}<li class=\"nav-item\"><a {}>{}</a></li>\n",
        pad,
        attrs.join(" "),
        label
    )
}

/// Render a `ConfigValue` that holds either a literal string or Pandoc
/// inlines. Literal strings are HTML-escaped; inlines are walked.
fn render_text(cv: &ConfigValue) -> String {
    match &cv.value {
        ConfigValueKind::PandocInlines(inlines) => inlines_to_html(inlines),
        ConfigValueKind::PandocBlocks(blocks) => {
            // Footers written as `!md "multi-paragraph"` arrive as blocks.
            // For our single-line regions, concatenate block text as HTML.
            let mut out = String::new();
            push_blocks_text(&mut out, blocks);
            out
        }
        _ => cv
            .as_plain_text()
            .map(|s| escape_html(&s))
            .unwrap_or_default(),
    }
}

/// Concatenate the inline HTML of a block sequence for single-line
/// nav regions. Inline-bearing blocks contribute their inlines; a
/// `Figure` contributes its *content* — the image — and drops the
/// caption, because a figcaption has no place in a one-line footer
/// (bd-page-footer-image-items-stmpikgo, Phase 3; an `!md` lone image
/// parses to a persisted Figure). Other block shapes are skipped.
fn push_blocks_text(out: &mut String, blocks: &[quarto_pandoc_types::block::Block]) {
    use quarto_pandoc_types::block::Block;
    for block in blocks {
        if let Block::Figure(figure) = block {
            push_blocks_text(out, &figure.content);
        } else if let Some(inlines) = block_inlines(block) {
            out.push_str(&inlines_to_html(inlines));
        }
    }
}

fn block_inlines(block: &quarto_pandoc_types::block::Block) -> Option<&Inlines> {
    use quarto_pandoc_types::block::Block;
    match block {
        Block::Plain(p) => Some(&p.content),
        Block::Paragraph(p) => Some(&p.content),
        Block::Header(h) => Some(&h.content),
        _ => None,
    }
}

fn inlines_to_html(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        push_inline(&mut out, inline);
    }
    out
}

/// Emit an `Attr`'s id/class/kv attributes, each preceded by a space.
/// `suppress_title_kv` skips a `title` kv when the caller already
/// emitted the target's title — the target title wins (pandoc parity)
/// and the element never carries a duplicate `title=` attribute.
fn push_attr_html(
    out: &mut String,
    attr: &quarto_pandoc_types::attr::Attr,
    suppress_title_kv: bool,
) {
    let (id, classes, kvs) = &**attr;
    if !id.is_empty() {
        out.push_str(" id=\"");
        out.push_str(&escape_attr(id));
        out.push('"');
    }
    if !classes.is_empty() {
        out.push_str(" class=\"");
        out.push_str(&escape_attr(&classes.join(" ")));
        out.push('"');
    }
    for (k, v) in kvs {
        if suppress_title_kv && k == "title" {
            continue;
        }
        out.push(' ');
        out.push_str(&escape_attr(k));
        out.push_str("=\"");
        out.push_str(&escape_attr(v));
        out.push('"');
    }
}

fn push_inline(out: &mut String, inline: &Inline) {
    match inline {
        Inline::Str(s) => out.push_str(&escape_html(&s.text)),
        Inline::Space(_) | Inline::SoftBreak(_) => out.push(' '),
        Inline::LineBreak(_) => out.push_str("<br>"),
        Inline::Emph(e) => {
            out.push_str("<em>");
            out.push_str(&inlines_to_html(&e.content));
            out.push_str("</em>");
        }
        Inline::Strong(s) => {
            out.push_str("<strong>");
            out.push_str(&inlines_to_html(&s.content));
            out.push_str("</strong>");
        }
        Inline::Strikeout(s) => {
            out.push_str("<del>");
            out.push_str(&inlines_to_html(&s.content));
            out.push_str("</del>");
        }
        Inline::Underline(u) => {
            out.push_str("<u>");
            out.push_str(&inlines_to_html(&u.content));
            out.push_str("</u>");
        }
        Inline::Superscript(s) => {
            out.push_str("<sup>");
            out.push_str(&inlines_to_html(&s.content));
            out.push_str("</sup>");
        }
        Inline::Subscript(s) => {
            out.push_str("<sub>");
            out.push_str(&inlines_to_html(&s.content));
            out.push_str("</sub>");
        }
        Inline::SmallCaps(s) => {
            out.push_str("<span class=\"smallcaps\">");
            out.push_str(&inlines_to_html(&s.content));
            out.push_str("</span>");
        }
        Inline::Code(c) => {
            out.push_str("<code");
            push_attr_html(out, &c.attr, false);
            out.push('>');
            out.push_str(&escape_html(&c.text));
            out.push_str("</code>");
        }
        Inline::Link(l) => {
            let (url, title) = &l.target;
            out.push_str("<a href=\"");
            out.push_str(&escape_attr(url));
            out.push('"');
            if !title.is_empty() {
                out.push_str(" title=\"");
                out.push_str(&escape_attr(title));
                out.push('"');
            }
            push_attr_html(out, &l.attr, !title.is_empty());
            out.push('>');
            out.push_str(&inlines_to_html(&l.content));
            out.push_str("</a>");
        }
        Inline::Span(s) => {
            // Attr-less spans stay unwrapped — nav surfaces render
            // minimal markup. An attributed span keeps its wrapper: the
            // id/class may be what page JS or CSS hooks on (e.g. the
            // Connect docs' cookie-preferences footer control).
            if quarto_pandoc_types::attr::is_empty_attr(&s.attr) {
                out.push_str(&inlines_to_html(&s.content));
            } else {
                out.push_str("<span");
                push_attr_html(out, &s.attr, false);
                out.push('>');
                out.push_str(&inlines_to_html(&s.content));
                out.push_str("</span>");
            }
        }
        Inline::Quoted(q) => {
            use quarto_pandoc_types::inline::QuoteType;
            let (open, close) = match q.quote_type {
                QuoteType::SingleQuote => ("\u{2018}", "\u{2019}"),
                QuoteType::DoubleQuote => ("\u{201C}", "\u{201D}"),
            };
            out.push_str(open);
            out.push_str(&inlines_to_html(&q.content));
            out.push_str(close);
        }
        Inline::RawInline(r) => {
            // Honor raw HTML verbatim; everything else is dropped.
            if r.format.eq_ignore_ascii_case("html") {
                out.push_str(&r.text);
            }
        }
        // Markdown images are first-class in nav/footer text regions
        // (bd-root-relative-paths-design-fc5pvkcv, Case C): without
        // this arm they flattened to alt text, which pushed authors
        // into raw `<img>`{=html} — the one form whose paths cannot
        // be rebased. The src is emitted verbatim; page-relative
        // resolution happens upstream in quarto-core's render
        // transforms, keeping this module resolver-free.
        Inline::Image(img) => {
            out.push_str("<img src=\"");
            out.push_str(&escape_attr(&img.target.0));
            out.push_str("\" alt=\"");
            out.push_str(&escape_attr(
                &inlines_plain_text(&img.content).unwrap_or_default(),
            ));
            out.push('"');
            if !img.target.1.is_empty() {
                out.push_str(" title=\"");
                out.push_str(&escape_attr(&img.target.1));
                out.push('"');
            }
            push_attr_html(out, &img.attr, !img.target.1.is_empty());
            out.push('>');
        }
        // An unresolved shortcode reaching the renderer means it was
        // never visited by ShortcodeResolveTransform's metadata walk
        // (resolved ones are Str/error-marker nodes by now). Render the
        // body-text-policy marker instead of silently dropping it.
        Inline::Shortcode(sc) => {
            out.push_str("<strong>");
            out.push_str(&escape_html(&format!("?{}", sc.name)));
            out.push_str("</strong>");
        }
        // The remaining variants (Cite, Math, Note, NoteReference,
        // Attr, Insert, Delete, Highlight, EditComment, Custom)
        // are not expected in navbar/footer text. Fall back to plain text.
        other => {
            if let Some(content) = inline_plain_fallback(other) {
                out.push_str(&escape_html(&content));
            }
        }
    }
}

fn inline_plain_fallback(inline: &Inline) -> Option<String> {
    // Best-effort flattening for unsupported inline kinds.
    inlines_plain_text(std::slice::from_ref(inline))
}

/// Flatten inlines to their plain text (used for `<img alt>` and the
/// unsupported-inline fallback).
fn inlines_plain_text(inlines: &[Inline]) -> Option<String> {
    use quarto_pandoc_types::config_value::ConfigValue;
    use quarto_pandoc_types::config_value::ConfigValueKind;
    let cv = ConfigValue {
        value: ConfigValueKind::PandocInlines(inlines.to_vec()),
        source_info: SourceInfo::generated(By::programmatic_config()),
        merge_op: Default::default(),
    };
    cv.as_plain_text()
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    escape_html(s)
}

fn is_named_bootstrap_color(s: &str) -> bool {
    matches!(
        s,
        "primary"
            | "secondary"
            | "success"
            | "danger"
            | "warning"
            | "info"
            | "light"
            | "dark"
            | "body"
            | "muted"
            | "white"
            | "black"
            | "transparent"
    )
}

fn theme_for_background(bg: Option<&str>) -> Option<&'static str> {
    match bg? {
        "light" | "white" | "body" | "transparent" => Some("light"),
        "dark" | "primary" | "secondary" | "success" | "danger" | "warning" | "info" | "black" => {
            Some("dark")
        }
        // Named color we don't recognise → let theme defaults apply.
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::footer::{FooterRegion, PageFooter};
    use crate::item::NavigationItem;
    use crate::navbar::{CollapseBelow, LogoVariant, Navbar, NavbarLogo, TogglePosition};
    use quarto_pandoc_types::ConfigMapEntry;
    use quarto_pandoc_types::config_value::ConfigValue;
    use quarto_pandoc_types::inline::{Inline, Str, Strong};
    use quarto_source_map::SourceInfo;

    fn s(x: &str) -> ConfigValue {
        ConfigValue::new_string(x, SourceInfo::for_test())
    }

    fn str_inline(text: &str) -> Inline {
        Inline::Str(Str {
            text: text.to_string(),
            source_info: SourceInfo::for_test(),
        })
    }

    /// `render_text` on `PandocBlocks` renders a `Figure`'s image
    /// (bd-page-footer-image-items-stmpikgo, Phase 3): an `!md` lone
    /// image parses to a persisted Figure, and nav regions are
    /// single-line inline contexts, so the figure contributes its
    /// image — the caption stays out of the footer.
    #[test]
    fn render_text_blocks_renders_figure_image() {
        use quarto_pandoc_types::Caption;
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        use quarto_pandoc_types::block::{Block, Figure, Plain};
        use quarto_pandoc_types::config_value::ConfigValueKind;
        use quarto_pandoc_types::inline::Image;

        let image = Inline::Image(Box::new(Image {
            attr: Default::default(),
            content: vec![str_inline("cap")],
            target: ("images/logo.svg".to_string(), String::new()),
            source_info: SourceInfo::for_test(),
            attr_source: AttrSourceInfo::empty(),
            target_source: TargetSourceInfo::empty(),
        }));
        let cv = ConfigValue {
            value: ConfigValueKind::PandocBlocks(vec![Block::Figure(Box::new(Figure {
                attr: Default::default(),
                caption: Caption {
                    short: None,
                    long: Some(vec![Block::Plain(Plain {
                        content: vec![str_inline("cap")],
                        source_info: SourceInfo::for_test(),
                    })]),
                    source_info: SourceInfo::for_test(),
                },
                content: vec![Block::Plain(Plain {
                    content: vec![image],
                    source_info: SourceInfo::for_test(),
                })],
                source_info: SourceInfo::for_test(),
                attr_source: AttrSourceInfo::empty(),
            }))]),
            source_info: SourceInfo::for_test(),
            merge_op: Default::default(),
        };
        let html = render_text(&cv);
        assert_eq!(
            html, "<img src=\"images/logo.svg\" alt=\"cap\">",
            "exactly the figure's image — no figcaption text, no wrapper"
        );
    }

    fn test_attr(
        id: &str,
        classes: &[&str],
        kvs: &[(&str, &str)],
    ) -> quarto_pandoc_types::attr::Attr {
        (
            id.to_string(),
            classes.iter().map(|c| c.to_string()).collect(),
            kvs.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
            .into()
    }

    fn link_inline(
        attr: quarto_pandoc_types::attr::Attr,
        url: &str,
        target_title: &str,
        text: &str,
    ) -> Inline {
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        use quarto_pandoc_types::inline::Link;
        Inline::Link(Box::new(Link {
            attr,
            content: vec![str_inline(text)],
            target: (url.to_string(), target_title.to_string()),
            source_info: SourceInfo::for_test(),
            attr_source: AttrSourceInfo::empty(),
            target_source: TargetSourceInfo::empty(),
        }))
    }

    /// A link's id/class/kv attributes reach the emitted `<a>`
    /// (bd-footer-link-attrs-dropped-1axx82op): the Connect docs'
    /// cookie-preferences control depends on `#open_preferences_center`
    /// surviving into the footer HTML.
    #[test]
    fn link_attrs_survive_to_anchor() {
        let html = inlines_to_html(&[link_inline(
            test_attr(
                "open_prefs",
                &["flink", "x"],
                &[("data-x", "1"), ("title", "KV")],
            ),
            "https://example.com/",
            "",
            "prefs",
        )]);
        assert_eq!(
            html,
            "<a href=\"https://example.com/\" id=\"open_prefs\" class=\"flink x\" data-x=\"1\" title=\"KV\">prefs</a>"
        );
    }

    /// Target title wins over a `title` kv attr — the kv is suppressed
    /// so the anchor never carries a duplicate `title=` (pandoc parity;
    /// see bd-nkk2z7on for the body writer's variant of this).
    #[test]
    fn link_target_title_suppresses_title_kv() {
        let html = inlines_to_html(&[link_inline(
            test_attr("", &[], &[("title", "KV")]),
            "u",
            "TT",
            "l",
        )]);
        assert_eq!(html, "<a href=\"u\" title=\"TT\">l</a>");
    }

    /// An attributed span keeps its wrapper and attributes; an
    /// attr-less span stays unwrapped (nav surfaces render minimal
    /// markup — bd-footer-link-attrs-dropped-1axx82op).
    #[test]
    fn attributed_span_keeps_wrapper_attrless_span_unwrapped() {
        use quarto_pandoc_types::attr::AttrSourceInfo;
        use quarto_pandoc_types::inline::Span;
        let attributed = inlines_to_html(&[Inline::Span(Box::new(Span {
            attr: test_attr("spid", &["scls"], &[]),
            content: vec![str_inline("sp")],
            source_info: SourceInfo::for_test(),
            attr_source: AttrSourceInfo::empty(),
        }))]);
        assert_eq!(attributed, "<span id=\"spid\" class=\"scls\">sp</span>");

        let attrless = inlines_to_html(&[Inline::Span(Box::new(Span {
            attr: Default::default(),
            content: vec![str_inline("plain")],
            source_info: SourceInfo::for_test(),
            attr_source: AttrSourceInfo::empty(),
        }))]);
        assert_eq!(attrless, "plain");
    }

    /// Inline code keeps its attributes; attr-less code is unchanged.
    #[test]
    fn code_attrs_survive_to_code_tag() {
        use quarto_pandoc_types::attr::AttrSourceInfo;
        use quarto_pandoc_types::inline::Code;
        let code = |attr| {
            Inline::Code(Box::new(Code {
                attr,
                text: "x".to_string(),
                source_info: SourceInfo::for_test(),
                attr_source: AttrSourceInfo::empty(),
            }))
        };
        assert_eq!(
            inlines_to_html(&[code(test_attr("", &["numberLines"], &[]))]),
            "<code class=\"numberLines\">x</code>"
        );
        assert_eq!(
            inlines_to_html(&[code(Default::default())]),
            "<code>x</code>"
        );
    }

    #[test]
    fn navbar_with_title_and_left_items() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("My Site")),
            background: Some("primary".to_string()),
            left: vec![NavigationItem {
                href: Some("index.qmd".to_string()),
                text: Some(s("Home")),
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("<nav class=\"navbar navbar-expand-lg bg-primary\""));
        assert!(html.contains("data-bs-theme=\"dark\""));
        // Brand href falls back to the supplied home_url when no logo_href.
        assert!(html.contains(
            "<a class=\"navbar-brand\" href=\"./\"><span class=\"navbar-title\">My Site</span></a>"
        ));
        assert!(html.contains("href=\"index.qmd\""));
        assert!(html.contains("Home"));
    }

    #[test]
    fn navbar_falls_back_to_document_title() {
        let navbar = Navbar::with_defaults();
        let html = navbar_to_html(&navbar, Some(&s("Doc Title")), "./");
        assert!(html.contains("Doc Title"));
        assert!(html.contains("navbar-brand"));
    }

    #[test]
    fn navbar_hidden_title_has_no_brand_text() {
        let navbar = Navbar {
            title: NavbarTitle::Hidden,
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, Some(&s("Doc Title")), "./");
        assert!(!html.contains("Doc Title"));
        assert!(!html.contains("navbar-brand"));
    }

    /// bd-jgeu test 9 — `home_url` is the brand's anchor when no
    /// `logo_href` is set. From a depth-1 page the caller passes
    /// `"../"` and the brand should reflect that.
    #[test]
    fn navbar_render_brand_uses_home_url_when_no_logo_href() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "../");
        assert!(
            html.contains("<a class=\"navbar-brand\" href=\"../\">"),
            "brand should fall back to home_url ../; html: {}",
            html
        );
        assert!(
            !html.contains("href=\"/\""),
            "the absolute / fallback should not appear; html: {}",
            html
        );
    }

    /// bd-jgeu test 10 — explicit `logo_href` wins over `home_url`.
    /// User-supplied values take precedence; the resolver-derived
    /// home_url is only the fallback.
    #[test]
    fn navbar_render_brand_prefers_explicit_logo_href_over_home_url() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            logo_href: Some("about.html".to_string()),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "../");
        assert!(
            html.contains("<a class=\"navbar-brand\" href=\"about.html\">"),
            "explicit logo_href wins; html: {}",
            html
        );
        assert!(
            !html.contains("href=\"../\""),
            "home_url must not be used when logo_href is set; html: {}",
            html
        );
    }

    // === Brand structure (bd-navbar-logo-unstyled-gbzd8vcu) =============
    //
    // Q1's `navbrand.ejs` shape: a `.navbar-brand-container` div
    // wrapping a `.navbar-brand.navbar-brand-logo` anchor (the logo
    // img(s)) and a separate `.navbar-brand` title anchor with a
    // `.navbar-title` span. User CSS documented against Q1 keys on
    // these hooks. Q2 deviation (deliberate): a single logo emits ONE
    // unclassed img where Q1 duplicates it as light-content +
    // dark-content; behavior is identical because the pair is
    // normalized (see NavbarLogo::is_single).

    fn logo_variant(path: &str, alt: Option<&str>) -> LogoVariant {
        LogoVariant {
            path: path.to_string(),
            alt: alt.map(str::to_string),
            source: SourceInfo::for_test(),
        }
    }

    fn single_logo(path: &str, alt: Option<&str>) -> NavbarLogo {
        let v = logo_variant(path, alt);
        NavbarLogo {
            light: v.clone(),
            dark: v,
        }
    }

    #[test]
    fn brand_emits_container_with_logo_and_title_anchors() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("My Site")),
            logo: Some(single_logo("logo.svg", Some("Site logo"))),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            html.contains("<div class=\"navbar-brand-container mx-auto\">"),
            "brand must be wrapped in the Q1 container; html: {}",
            html
        );
        assert!(
            html.contains(
                "<a href=\"./\" class=\"navbar-brand navbar-brand-logo\">\
                 <img src=\"logo.svg\" alt=\"Site logo\" class=\"navbar-logo\"></a>"
            ),
            "logo must live in its own navbar-brand-logo anchor; html: {}",
            html
        );
        assert!(
            html.contains(
                "<a class=\"navbar-brand\" href=\"./\">\
                 <span class=\"navbar-title\">My Site</span></a>"
            ),
            "title must live in a separate anchor with a navbar-title span; html: {}",
            html
        );
    }

    #[test]
    fn brand_distinct_variants_emit_light_and_dark_imgs() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            logo: Some(NavbarLogo {
                light: logo_variant("l.svg", Some("Light")),
                dark: logo_variant("d.svg", Some("Dark")),
            }),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            html.contains("<img src=\"l.svg\" alt=\"Light\" class=\"navbar-logo light-content\">"),
            "light variant img with light-content class; html: {}",
            html
        );
        assert!(
            html.contains("<img src=\"d.svg\" alt=\"Dark\" class=\"navbar-logo dark-content\">"),
            "dark variant img with dark-content class; html: {}",
            html
        );
    }

    #[test]
    fn brand_single_logo_img_has_no_variant_class() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            logo: Some(single_logo("logo.svg", None)),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            html.contains("<img src=\"logo.svg\" alt=\"\" class=\"navbar-logo\">"),
            "single logo emits one unclassed img; html: {}",
            html
        );
        assert!(
            !html.contains("light-content") && !html.contains("dark-content"),
            "no variant classes for a single logo; html: {}",
            html
        );
    }

    #[test]
    fn brand_logo_only_omits_title_anchor() {
        let navbar = Navbar {
            title: NavbarTitle::Hidden,
            logo: Some(single_logo("logo.svg", None)),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("<div class=\"navbar-brand-container mx-auto\">"));
        assert!(html.contains("navbar-brand navbar-brand-logo"));
        assert!(
            !html.contains("navbar-title"),
            "no title anchor when the title is hidden; html: {}",
            html
        );
    }

    #[test]
    fn brand_title_only_omits_logo_anchor() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("<div class=\"navbar-brand-container mx-auto\">"));
        assert!(html.contains("<span class=\"navbar-title\">Site</span>"));
        assert!(
            !html.contains("navbar-brand-logo"),
            "no logo anchor without a logo; html: {}",
            html
        );
    }

    #[test]
    fn brand_both_anchors_share_the_logo_href() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            logo: Some(single_logo("logo.svg", None)),
            logo_href: Some("about.html".to_string()),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "../");
        assert!(
            html.contains("<a href=\"about.html\" class=\"navbar-brand navbar-brand-logo\">"),
            "logo anchor uses logo_href; html: {}",
            html
        );
        assert!(
            html.contains("<a class=\"navbar-brand\" href=\"about.html\">"),
            "title anchor uses the same logo_href; html: {}",
            html
        );
        assert!(!html.contains("href=\"../\""), "home_url must not leak in");
    }

    #[test]
    fn navbar_wrapper_carries_navbar_container_class() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            html.contains("<div class=\"navbar-container container-fluid\">"),
            "the navbar wrapper div must carry Q1's navbar-container class; html: {}",
            html
        );
    }

    /// bd-jgeu test 11 — defensive: arbitrary characters in
    /// `home_url` must be HTML-attribute-escaped on emission.
    #[test]
    fn navbar_render_brand_home_url_is_attribute_escaped() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "../with\"&here/");
        assert!(
            html.contains("href=\"../with&quot;&amp;here/\""),
            "home_url must be attribute-escaped; html: {}",
            html
        );
    }

    #[test]
    fn navbar_dropdown_menu() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            left: vec![NavigationItem {
                text: Some(s("Docs")),
                menu: vec![
                    NavigationItem {
                        href: Some("start.qmd".to_string()),
                        text: Some(s("Getting Started")),
                        ..NavigationItem::default()
                    },
                    NavigationItem {
                        href: Some("ref.qmd".to_string()),
                        text: Some(s("Reference")),
                        ..NavigationItem::default()
                    },
                ],
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("nav-item dropdown"));
        assert!(html.contains("dropdown-menu"));
        assert!(html.contains("dropdown-item"));
        assert!(html.contains("href=\"start.qmd\""));
        assert!(html.contains("Getting Started"));
    }

    #[test]
    fn navbar_right_dropdown_menu_is_end_aligned() {
        let menu_item = |text: &str| NavigationItem {
            text: Some(s(text)),
            menu: vec![NavigationItem {
                href: Some("a.qmd".to_string()),
                text: Some(s("A")),
                ..NavigationItem::default()
            }],
            ..NavigationItem::default()
        };
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            left: vec![menu_item("Docs")],
            right: vec![menu_item("Help")],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert_eq!(
            html.matches("<ul class=\"dropdown-menu dropdown-menu-end\">")
                .count(),
            1
        );
        assert_eq!(html.matches("<ul class=\"dropdown-menu\">").count(), 1);
        let end = html.find("dropdown-menu-end").unwrap();
        assert!(end > html.find("navbar-nav ms-auto").unwrap());
    }

    #[test]
    fn navbar_search_follows_collapse_and_tools_when_collapsing() {
        // Tab order matches visual order: the nav links and tools come
        // before search (Q1 quarto-cli#14754, GH #1601).
        let navbar = Navbar {
            search: Some(true),
            left: vec![NavigationItem {
                href: Some("a.qmd".to_string()),
                ..NavigationItem::default()
            }],
            tools: vec![tool("github", "GitHub", "https://example.com")],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        let box_pos = html
            .find("<div id=\"quarto-search\" class=\"\" title=\"Search\"></div>")
            .expect("search box present");
        let toggler_pos = html.find("navbar-toggler").expect("toggler present");
        let collapse_pos = html
            .find("id=\"navbarCollapse\"")
            .expect("collapse present");
        let tools_pos = html.find("quarto-navbar-tools").expect("tools present");
        assert!(toggler_pos < collapse_pos, "got: {html}");
        assert!(collapse_pos < tools_pos, "got: {html}");
        assert!(tools_pos < box_pos, "box follows the tools; got: {html}");
        // The box stays outside the collapse: the collapse div has closed
        // and only the container/nav closers follow the box.
        assert!(
            html[box_pos..].starts_with(
                "<div id=\"quarto-search\" class=\"\" title=\"Search\"></div>\n  </div>\n</nav>"
            ),
            "box sits right after the collapse, outside it; got: {html}"
        );
        assert!(!html.contains("<div class=\"quarto-search\""));
    }

    #[test]
    fn navbar_search_follows_menu_without_collapse_and_uses_label() {
        let navbar = Navbar {
            search: Some(true),
            search_label: Some("Buscar".to_string()),
            collapse: false,
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        let box_pos = html
            .find("id=\"quarto-search\"")
            .expect("search box present");
        let collapse_pos = html.find("navbar-collapse").unwrap();
        assert!(box_pos > collapse_pos, "box follows the menu; got: {html}");
        assert!(html.contains("title=\"Buscar\""));
    }

    // --- Color-scheme toggle (bd-kwgtllvn, Q1 #14739) ----------------

    /// The navbar dark-mode toggle is a switch, not a link: `<a
    /// href="">` had a link role (Space did nothing) and conveyed its
    /// state only through an icon swap. `aria-checked` starts `false`;
    /// the color-mode runtime syncs it on load and on every toggle.
    #[test]
    fn navbar_dark_toggle_is_a_labelled_switch() {
        let navbar = Navbar {
            dark_mode_toggle: true,
            dark_toggle_label: Some("Basculer le mode sombre".to_string()),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            html.contains(
                "<button type=\"button\" role=\"switch\" aria-checked=\"false\" \
                 class=\"quarto-color-scheme-toggle quarto-navigation-tool px-1\" \
                 onclick=\"window.quartoToggleColorScheme(); return false;\" \
                 title=\"Basculer le mode sombre\" aria-label=\"Basculer le mode sombre\">\
                 <i class=\"bi\"></i></button>"
            ),
            "toggle must be a localized switch button; got: {html}"
        );
        assert!(
            !html.contains("<a href=\"\" class=\"quarto-color-scheme-toggle"),
            "toggle must not be a link; got: {html}"
        );
    }

    /// Without a resolved term (standalone renders) the label falls back
    /// to the English default, and a localized label is attribute-escaped.
    #[test]
    fn navbar_dark_toggle_label_defaults_and_escapes() {
        let html = navbar_to_html(
            &Navbar {
                dark_mode_toggle: true,
                ..Navbar::with_defaults()
            },
            None,
            "./",
        );
        assert!(
            html.contains("title=\"Toggle dark mode\" aria-label=\"Toggle dark mode\""),
            "English fallback expected; got: {html}"
        );

        let html = navbar_to_html(
            &Navbar {
                dark_mode_toggle: true,
                dark_toggle_label: Some("Mode \"sombre\"".to_string()),
                ..Navbar::with_defaults()
            },
            None,
            "./",
        );
        assert!(
            html.contains("aria-label=\"Mode &quot;sombre&quot;\""),
            "label must be attribute-escaped; got: {html}"
        );
    }

    #[test]
    fn navbar_search_unset_or_false_emits_nothing() {
        for search in [None, Some(false)] {
            let navbar = Navbar {
                search,
                ..Navbar::with_defaults()
            };
            let html = navbar_to_html(&navbar, None, "./");
            assert!(!html.contains("quarto-search"), "{search:?}: {html}");
        }
    }

    // bd-navbar-responsive-text-am98rw95 — breakpoint-keyed text.

    /// A navbar item parsed from `text: {k: v, …}`, so the tests exercise
    /// the same parse → canonical-text path as real config.
    fn responsive_item(href: Option<&str>, variants: &[(&str, &str)]) -> NavigationItem {
        let info = SourceInfo::for_test();
        let text = ConfigValue::new_map(
            variants
                .iter()
                .map(|(k, v)| ConfigMapEntry {
                    key: k.to_string(),
                    key_source: info.clone(),
                    value: s(v),
                })
                .collect(),
            info.clone(),
        );
        let mut entries = vec![ConfigMapEntry {
            key: "text".to_string(),
            key_source: info.clone(),
            value: text,
        }];
        if let Some(href) = href {
            entries.push(ConfigMapEntry {
                key: "href".to_string(),
                key_source: info.clone(),
                value: s(href),
            });
        }
        NavigationItem::from_config_value(&ConfigValue::new_map(entries, info)).unwrap()
    }

    fn render_left(item: NavigationItem) -> String {
        let navbar = Navbar {
            left: vec![item],
            ..Navbar::with_defaults()
        };
        navbar_to_html(&navbar, None, "./")
    }

    #[test]
    fn navbar_responsive_text_emits_one_span_per_range() {
        let html = render_left(responsive_item(
            Some("docs.html"),
            &[
                ("xs", "Documentation"),
                ("lg", "Docs"),
                ("xl", "Documentation"),
            ],
        ));
        assert!(
            html.contains(
                "<a href=\"docs.html\" class=\"nav-link\">\
                 <span class=\"menu-text d-lg-none\">Documentation</span>\
                 <span class=\"menu-text d-none d-lg-inline d-xl-none\">Docs</span>\
                 <span class=\"menu-text d-none d-xl-inline\">Documentation</span></a>"
            ),
            "{html}"
        );
        // No blank range, so no synthesized aria-label on the link.
        assert!(!html.contains("aria-label=\"Documentation\""), "{html}");
    }

    #[test]
    fn navbar_responsive_lowest_variant_covers_narrow_widths() {
        let html = render_left(responsive_item(
            Some("ref.html"),
            &[("lg", "API"), ("xxl", "API Reference")],
        ));
        assert!(
            html.contains("<span class=\"menu-text d-xxl-none\">API</span>"),
            "{html}"
        );
        assert!(
            html.contains("<span class=\"menu-text d-none d-xxl-inline\">API Reference</span>"),
            "{html}"
        );
    }

    #[test]
    fn navbar_responsive_single_run_renders_like_scalar_text() {
        let responsive = render_left(responsive_item(
            Some("a.html"),
            &[("md", "About"), ("xl", "About")],
        ));
        let scalar = render_left(NavigationItem {
            href: Some("a.html".to_string()),
            text: Some(s("About")),
            ..NavigationItem::default()
        });
        assert_eq!(responsive, scalar);
    }

    #[test]
    fn navbar_responsive_blank_range_omits_span_and_adds_aria_label() {
        let mut item = responsive_item(
            Some("https://github.com/"),
            &[("xs", "GitHub"), ("lg", ""), ("xxl", "GitHub")],
        );
        item.icon = Some("github".to_string());
        let html = render_left(item);
        assert!(
            html.contains(
                "<a href=\"https://github.com/\" class=\"nav-link\" aria-label=\"GitHub\">\
                 <i class=\"bi bi-github\"></i> \
                 <span class=\"menu-text d-lg-none\">GitHub</span>\
                 <span class=\"menu-text d-none d-xxl-inline\">GitHub</span></a>"
            ),
            "{html}"
        );
    }

    #[test]
    fn navbar_responsive_authored_aria_label_wins() {
        let mut item = responsive_item(Some("g.html"), &[("xs", "GitHub"), ("lg", "")]);
        item.aria_label = Some("Source code".to_string());
        let html = render_left(item);
        assert!(html.contains("aria-label=\"Source code\""), "{html}");
        assert!(!html.contains("aria-label=\"GitHub\""), "{html}");
    }

    #[test]
    fn navbar_responsive_dropdown_toggle_and_menu_items() {
        let mut parent = responsive_item(None, &[("xs", "Resources"), ("lg", "")]);
        parent.icon = Some("book".to_string());
        parent.menu = vec![responsive_item(
            Some("guide.html"),
            &[("xs", "Guide"), ("xl", "User Guide")],
        )];
        let html = render_left(parent);
        assert!(
            html.contains(
                "data-bs-toggle=\"dropdown\" aria-expanded=\"false\" aria-label=\"Resources\">\
                 <span class=\"menu-text d-lg-none\">Resources</span></a>"
            ),
            "{html}"
        );
        assert!(
            html.contains(
                "class=\"dropdown-item\"><span class=\"dropdown-text d-xl-none\">Guide</span>\
                 <span class=\"dropdown-text d-none d-xl-inline\">User Guide</span></a>"
            ),
            "{html}"
        );
    }

    #[test]
    fn navbar_scalar_text_wraps_in_menu_text_span() {
        // GH #1372: Q1 wraps every navbar link's text in a `menu-text`
        // span, after any icon.
        let html = render_left(NavigationItem {
            href: Some("guide.html".to_string()),
            text: Some(s("Guide")),
            ..NavigationItem::default()
        });
        assert!(
            html.contains(
                "<a href=\"guide.html\" class=\"nav-link\">\
                 <span class=\"menu-text\">Guide</span></a>"
            ),
            "{html}"
        );

        let html = render_left(NavigationItem {
            href: Some("https://github.com".to_string()),
            icon: Some("github".to_string()),
            text: Some(s("Code")),
            ..NavigationItem::default()
        });
        assert!(
            html.contains(
                "<a href=\"https://github.com\" class=\"nav-link\">\
                 <i class=\"bi bi-github\"></i> <span class=\"menu-text\">Code</span></a>"
            ),
            "{html}"
        );
    }

    #[test]
    fn navbar_icon_only_link_has_no_text_span() {
        let html = render_left(NavigationItem {
            href: Some("https://github.com".to_string()),
            icon: Some("github".to_string()),
            ..NavigationItem::default()
        });
        assert!(
            html.contains("class=\"nav-link\"><i class=\"bi bi-github\"></i></a>"),
            "{html}"
        );
        assert!(!html.contains("menu-text"), "{html}");
    }

    #[test]
    fn navbar_dropdown_toggle_uses_menu_text_and_items_use_dropdown_text() {
        let html = render_left(NavigationItem {
            text: Some(s("More")),
            menu: vec![NavigationItem {
                href: Some("guide.html".to_string()),
                text: Some(s("Guide again")),
                ..NavigationItem::default()
            }],
            ..NavigationItem::default()
        });
        assert!(
            html.contains(
                "data-bs-toggle=\"dropdown\" aria-expanded=\"false\">\
                 <span class=\"menu-text\">More</span></a>"
            ),
            "{html}"
        );
        assert!(
            html.contains(
                "<a href=\"guide.html\" class=\"dropdown-item\">\
                 <span class=\"dropdown-text\">Guide again</span></a>"
            ),
            "{html}"
        );
    }

    #[test]
    fn footer_items_render_canonical_text_only() {
        let footer = PageFooter {
            center: FooterRegion::Items(vec![responsive_item(
                Some("docs.html"),
                &[("xs", "Docs"), ("xl", "Documentation")],
            )]),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(html.contains(">Documentation</a>"), "{html}");
        assert!(!html.contains("menu-text"), "{html}");
    }

    #[test]
    fn navbar_icon_and_aria() {
        let navbar = Navbar {
            right: vec![NavigationItem {
                icon: Some("github".to_string()),
                href: Some("https://github.com/".to_string()),
                aria_label: Some("GitHub repository".to_string()),
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("<i class=\"bi bi-github\"></i>"));
        assert!(html.contains("aria-label=\"GitHub repository\""));
        assert!(html.contains("href=\"https://github.com/\""));
    }

    #[test]
    fn navbar_collapse_below_is_reflected_in_class() {
        let navbar = Navbar {
            collapse_below: CollapseBelow::Xl,
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("navbar-expand-xl"));
    }

    #[test]
    fn navbar_toggle_position_right() {
        let navbar = Navbar {
            toggle_position: TogglePosition::Right,
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("navbar-toggler ms-auto"));
    }

    #[test]
    fn navbar_escapes_text_fields() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("A & B <script>")),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("A &amp; B &lt;script&gt;"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn navbar_renders_markdown_title() {
        // `title: "A **bold** Title"` parsed in document context arrives as
        // PandocInlines; the renderer walks them into proper HTML markup.
        let inlines = vec![
            str_inline("A"),
            Inline::Space(quarto_pandoc_types::inline::Space {
                source_info: SourceInfo::for_test(),
            }),
            Inline::Strong(Strong {
                content: vec![str_inline("bold")],
                source_info: SourceInfo::for_test(),
            }),
            Inline::Space(quarto_pandoc_types::inline::Space {
                source_info: SourceInfo::for_test(),
            }),
            str_inline("Title"),
        ];
        let navbar = Navbar {
            title: NavbarTitle::Text(ConfigValue::new_inlines(inlines, SourceInfo::for_test())),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("A <strong>bold</strong> Title"));
    }

    #[test]
    fn footer_empty_regions_emit_placeholders() {
        let footer = PageFooter::default();
        let html = page_footer_to_html(&footer);
        assert!(html.contains("<footer class=\"footer\">"));
        assert!(html.contains("<div class=\"nav-footer-left\"></div>"));
        assert!(html.contains("<div class=\"nav-footer-center\"></div>"));
        assert!(html.contains("<div class=\"nav-footer-right\"></div>"));
    }

    #[test]
    fn footer_wraps_body_in_container_fluid() {
        // `.container-fluid` gives the three-region flex layout Bootstrap's
        // standard gutter padding, so plain HTML pages (which have no
        // website container around the footer) get sensible spacing.
        let footer = PageFooter {
            center: FooterRegion::Text(s("©")),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(
            html.contains("<div class=\"container-fluid\">"),
            "footer should wrap body in .container-fluid: {}",
            html
        );
        // Nesting order: footer > container-fluid > nav-footer.
        let footer_pos = html.find("<footer").unwrap();
        let container_pos = html.find("<div class=\"container-fluid\">").unwrap();
        let nav_pos = html.find("<div class=\"nav-footer\">").unwrap();
        assert!(
            footer_pos < container_pos && container_pos < nav_pos,
            "unexpected nesting order: {}",
            html
        );
    }

    #[test]
    fn navbar_wraps_body_in_container_fluid() {
        // Sanity-check the navbar's existing container wrapper; same
        // rationale as the footer, and guards against regressions.
        // The wrapper also carries Q1's `navbar-container` hook class
        // (bd-navbar-logo-unstyled-gbzd8vcu).
        let navbar = Navbar::with_defaults();
        let html = navbar_to_html(&navbar, Some(&s("Doc")), "./");
        assert!(
            html.contains("<div class=\"navbar-container container-fluid\">"),
            "navbar should wrap body in .navbar-container.container-fluid: {}",
            html
        );
    }

    #[test]
    fn footer_string_region_renders_text() {
        let footer = PageFooter {
            center: FooterRegion::Text(s("Copyright 2026")),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(
            html.contains("<div class=\"nav-footer-center\">Copyright 2026</div>"),
            "unexpected HTML: {}",
            html
        );
    }

    #[test]
    fn footer_markdown_string_renders_inline_markup() {
        let inlines = vec![
            str_inline("©"),
            Inline::Space(quarto_pandoc_types::inline::Space {
                source_info: SourceInfo::for_test(),
            }),
            Inline::Strong(Strong {
                content: vec![str_inline("Acme")],
                source_info: SourceInfo::for_test(),
            }),
        ];
        let footer = PageFooter {
            left: FooterRegion::Text(ConfigValue::new_inlines(inlines, SourceInfo::for_test())),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(
            html.contains("<strong>Acme</strong>"),
            "expected strong tag, got: {}",
            html
        );
    }

    #[test]
    fn footer_items_render_as_unstyled_list() {
        let footer = PageFooter {
            right: FooterRegion::Items(vec![
                NavigationItem {
                    icon: Some("github".to_string()),
                    href: Some("https://github.com/".to_string()),
                    ..NavigationItem::default()
                },
                NavigationItem {
                    text: Some(s("Privacy")),
                    href: Some("/privacy".to_string()),
                    ..NavigationItem::default()
                },
            ]),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(html.contains("<ul class=\"footer-items list-unstyled\">"));
        // `.nav` sets `flex-wrap: wrap`, which splits a region onto several
        // lines; Quarto 1 does not use it here (GH #1066).
        assert!(!html.contains("class=\"nav footer-items"));
        assert!(html.contains("bi-github"));
        assert!(html.contains("href=\"/privacy\""));
        assert!(html.contains(">Privacy</a>"));
    }

    #[test]
    fn footer_background_and_border() {
        let footer = PageFooter {
            center: FooterRegion::Text(s("x")),
            background: Some("#222".to_string()),
            foreground: Some("#fff".to_string()),
            border: FooterBorder::Disabled,
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(html.contains("background-color: #222"));
        assert!(html.contains("color: #fff"));
        assert!(html.contains("border-top: none"));
    }

    #[test]
    fn center_append_lands_inside_the_center_region() {
        let footer = PageFooter {
            center_append: Some("<div class=\"toc-actions\">X</div>".to_string()),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(
            html.contains(
                "<div class=\"nav-footer-center\"><div class=\"toc-actions\">X</div></div>"
            )
        );
    }

    #[test]
    fn center_append_follows_existing_center_text() {
        let footer = PageFooter {
            center: FooterRegion::Text(ConfigValue::new_string(
                "Positron 1.0",
                quarto_source_map::SourceInfo::for_test(),
            )),
            center_append: Some("<div class=\"toc-actions\">X</div>".to_string()),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        let center = html
            .split("<div class=\"nav-footer-center\">")
            .nth(1)
            .expect("center region");
        let text_at = center.find("Positron 1.0").expect("existing text");
        let actions_at = center.find("toc-actions").expect("appended actions");
        assert!(
            text_at < actions_at,
            "actions must follow the configured text"
        );
    }

    #[test]
    fn center_append_absent_leaves_output_unchanged() {
        let footer = PageFooter::default();
        let html = page_footer_to_html(&footer);
        assert!(html.contains("<div class=\"nav-footer-center\"></div>"));
    }

    // --- href-less footer items (bd-page-footer-items-f4th80mj) -----

    /// Defect 5 — an item with `text:` but no `href:` renders its label
    /// directly in the `<li>`, with no wrapping anchor. Mirrors Q1 and
    /// the sidebar's existing `SidebarEntry::Heading` precedent.
    #[test]
    fn footer_item_without_href_renders_without_anchor() {
        let footer = PageFooter {
            left: FooterRegion::Items(vec![NavigationItem {
                text: Some(s("Just text")),
                ..NavigationItem::default()
            }]),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(
            html.contains("Just text"),
            "label should be present; html: {}",
            html
        );
        assert!(
            !html.contains("href=\"#\""),
            "href-less footer item must not be wrapped in <a href=\"#\">; html: {}",
            html
        );
        assert!(
            !html.contains("<a "),
            "href-less footer item must emit no anchor at all; html: {}",
            html
        );
    }

    /// Defect 5, the case that forces it to land with defect 1: item
    /// text carrying its own `<a>` must not end up nested inside a
    /// wrapping anchor (invalid HTML). This is the cookie-preferences
    /// pattern from the Posit Connect docs.
    #[test]
    fn footer_item_with_own_anchor_does_not_nest_anchors() {
        use quarto_pandoc_types::inline::RawInline;
        let raw = |t: &str| {
            Inline::RawInline(Box::new(RawInline {
                format: "html".to_string(),
                text: t.to_string(),
                source_info: SourceInfo::for_test(),
            }))
        };
        let text = ConfigValue::new_inlines(
            vec![
                raw("<a href=\"#\" id=\"open_preferences_center\">"),
                str_inline("Cookie Preferences"),
                raw("</a>"),
            ],
            SourceInfo::for_test(),
        );
        let footer = PageFooter {
            right: FooterRegion::Items(vec![NavigationItem {
                text: Some(text),
                ..NavigationItem::default()
            }]),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert_eq!(
            html.matches("<a ").count(),
            1,
            "exactly one anchor (the author's own) should survive; html: {}",
            html
        );
    }

    /// An item that *does* have an href keeps its anchor.
    #[test]
    fn footer_item_with_href_still_renders_anchor() {
        let footer = PageFooter {
            left: FooterRegion::Items(vec![NavigationItem {
                href: Some("https://example.com".to_string()),
                text: Some(s("Support")),
                ..NavigationItem::default()
            }]),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(
            html.contains("<a href=\"https://example.com\""),
            "item with href keeps its anchor; html: {}",
            html
        );
    }

    #[test]
    fn footer_escapes_literal_text() {
        let footer = PageFooter {
            center: FooterRegion::Text(s("A & B")),
            ..PageFooter::default()
        };
        let html = page_footer_to_html(&footer);
        assert!(html.contains("A &amp; B"));
    }

    #[test]
    fn inlines_to_html_link_and_code() {
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        let inlines = vec![
            Inline::Link(Box::new(quarto_pandoc_types::inline::Link {
                attr: (String::new(), vec![], Default::default()).into(),
                content: vec![str_inline("site")],
                target: ("https://example.com".to_string(), String::new()),
                source_info: SourceInfo::for_test(),
                attr_source: AttrSourceInfo::empty(),
                target_source: TargetSourceInfo::empty(),
            })),
            Inline::Space(quarto_pandoc_types::inline::Space {
                source_info: SourceInfo::for_test(),
            }),
            Inline::Code(Box::new(quarto_pandoc_types::inline::Code {
                attr: (String::new(), vec![], Default::default()).into(),
                text: "x & y".to_string(),
                source_info: SourceInfo::for_test(),
                attr_source: AttrSourceInfo::empty(),
            })),
        ];
        let out = inlines_to_html(&inlines);
        assert!(out.contains("<a href=\"https://example.com\">site</a>"));
        assert!(out.contains("<code>x &amp; y</code>"));
    }

    /// Case C incentive removal
    /// (bd-root-relative-paths-design-fc5pvkcv): a markdown image in a
    /// nav/footer text region renders as a real `<img>` — src, alt
    /// (flattened content), title, and attributes all carried through —
    /// instead of flattening to its alt text, which is what pushed
    /// authors into raw `<img>`{=html}. The src is emitted verbatim:
    /// page-relative resolution happens upstream in quarto-core.
    #[test]
    fn inlines_to_html_image_renders_img_tag() {
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        let mut attr: quarto_pandoc_types::attr::Attr = Default::default();
        attr.0 = "brand-img".to_string();
        attr.1.push("footer-logo".to_string());
        attr.2.insert("width".to_string(), "32".to_string());
        let inlines = vec![Inline::Image(Box::new(
            quarto_pandoc_types::inline::Image {
                attr,
                content: vec![str_inline("Posit logo")],
                target: ("../../images/logo.svg".to_string(), "The title".to_string()),
                source_info: SourceInfo::for_test(),
                attr_source: AttrSourceInfo::empty(),
                target_source: TargetSourceInfo::empty(),
            },
        ))];
        let out = inlines_to_html(&inlines);
        assert_eq!(
            out,
            "<img src=\"../../images/logo.svg\" alt=\"Posit logo\" \
             title=\"The title\" id=\"brand-img\" class=\"footer-logo\" \
             width=\"32\">"
        );
    }

    /// Attribute-less image: only src and alt, and everything is
    /// escaped.
    #[test]
    fn inlines_to_html_image_minimal_and_escaped() {
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        let inlines = vec![Inline::Image(Box::new(
            quarto_pandoc_types::inline::Image {
                attr: Default::default(),
                content: vec![str_inline("a & b")],
                target: ("x\"y.svg".to_string(), String::new()),
                source_info: SourceInfo::for_test(),
                attr_source: AttrSourceInfo::empty(),
                target_source: TargetSourceInfo::empty(),
            },
        ))];
        let out = inlines_to_html(&inlines);
        assert_eq!(out, "<img src=\"x&quot;y.svg\" alt=\"a &amp; b\">");
    }

    // --- Navbar active-item rendering (Phase 3) -------------------------

    /// Phase 3 test 9 — a leaf item with `active: true` gets the
    /// `active` class on its `nav-link` anchor.
    #[test]
    fn navbar_render_emits_active_class_on_leaf() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                href: Some("about.qmd".to_string()),
                text: Some(s("About")),
                active: true,
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            html.contains("class=\"nav-link active\" aria-current=\"page\""),
            "expected nav-link active class and aria-current; got: {}",
            html
        );
    }

    /// Phase 3 test 10 — an inactive leaf has no `active` substring
    /// in its class attribute.
    #[test]
    fn navbar_render_no_active_class_when_inactive() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                href: Some("about.qmd".to_string()),
                text: Some(s("About")),
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(html.contains("class=\"nav-link\""));
        assert!(
            !html.contains("nav-link active"),
            "inactive item should not carry active class; got: {}",
            html
        );
        assert!(!html.contains("aria-current"));
    }

    /// Phase 3 test 11 — active propagates into dropdown leaves:
    /// a menu item whose `active: true` emits `dropdown-item active`.
    #[test]
    fn navbar_render_active_propagates_into_dropdown_leaves() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                text: Some(s("Docs")),
                menu: vec![
                    NavigationItem {
                        href: Some("start.qmd".to_string()),
                        text: Some(s("Getting Started")),
                        ..NavigationItem::default()
                    },
                    NavigationItem {
                        href: Some("advanced.qmd".to_string()),
                        text: Some(s("Advanced")),
                        active: true,
                        ..NavigationItem::default()
                    },
                ],
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            html.contains("class=\"dropdown-item active\""),
            "expected dropdown-item active for advanced leaf; got: {}",
            html
        );
        // The inactive dropdown sibling keeps the plain class.
        assert!(html.contains("class=\"dropdown-item\""));
    }

    // --- Sidebar rendering tests (Phase 2) ------------------------------

    use crate::sidebar::{Sidebar, SidebarEntry, SidebarStyle, SidebarTitle};

    fn link(href: &str, text: &str) -> SidebarEntry {
        SidebarEntry::Link {
            item: NavigationItem {
                href: Some(href.to_string()),
                text: Some(s(text)),
                ..NavigationItem::default()
            },
        }
    }

    fn active_link(href: &str, text: &str) -> SidebarEntry {
        SidebarEntry::Link {
            item: NavigationItem {
                href: Some(href.to_string()),
                text: Some(s(text)),
                active: true,
                ..NavigationItem::default()
            },
        }
    }

    /// Test 8 — a two-entry manual sidebar emits matching Q1 class
    /// vocabulary.
    #[test]
    fn sidebar_render_minimal_manual() {
        let sb = Sidebar {
            contents: vec![link("index.html", "Home"), link("about.html", "About")],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(html.contains("<nav id=\"quarto-sidebar\""));
        // bd-26bf3j1y added the Bootstrap-collapse classes so the
        // narrow-viewport toggle has a target.
        assert!(html.contains(
            "class=\"sidebar collapse collapse-horizontal quarto-sidebar-collapse-item \
             sidebar-navigation sidebar-floating overflow-auto\""
        ));
        assert!(html.contains("<div class=\"sidebar-menu-container\">"));
        assert!(html.contains("<ul class=\"list-unstyled mt-1\">"));
        assert!(html.contains("class=\"sidebar-item\""));
        assert!(html.contains("class=\"sidebar-item-container\""));
        assert!(html.contains("class=\"sidebar-item-text sidebar-link\""));
        assert!(html.contains("href=\"index.html\""));
        assert!(html.contains(">Home<"));
        assert!(html.contains("href=\"about.html\""));
    }

    /// Test 9 — a collapsed section has `aria-expanded="false"` and
    /// no `show` class on the `<ul>`.
    #[test]
    fn sidebar_render_nested_section_collapsed() {
        let sb = Sidebar {
            collapse_level: 1,
            contents: vec![SidebarEntry::Section {
                text: Some(s("Docs")),
                href: None,
                href_source: SourceInfo::for_test(),
                id: None,
                contents: vec![link("start.html", "Start")],
                expanded: false,
                active: false,
            }],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(html.contains("sidebar-item-section"));
        assert!(html.contains("aria-expanded=\"false\""));
        assert!(
            !html.contains("class=\"collapse list-unstyled sidebar-section depth1 show\""),
            "collapsed section should not have 'show' on ul; html: {}",
            html
        );
        assert!(html.contains("class=\"collapse list-unstyled sidebar-section depth1\""));
    }

    /// Test 10 — an expanded section has `aria-expanded="true"` and
    /// `show` on the `<ul>`.
    #[test]
    fn sidebar_render_nested_section_expanded() {
        let sb = Sidebar {
            collapse_level: 1,
            contents: vec![SidebarEntry::Section {
                text: Some(s("Docs")),
                href: None,
                href_source: SourceInfo::for_test(),
                id: None,
                contents: vec![link("start.html", "Start")],
                expanded: true,
                active: false,
            }],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(html.contains("aria-expanded=\"true\""));
        assert!(html.contains("class=\"collapse list-unstyled sidebar-section depth1 show\""));
    }

    /// bd-gtpwby98 — an active section header (the current page is the
    /// section's own `href`) carries `active` on its header anchor; an
    /// inactive one does not.
    #[test]
    fn sidebar_render_active_section_header() {
        let section = |href: &str, active: bool| SidebarEntry::Section {
            text: Some(s("Groups")),
            href: Some(href.to_string()),
            href_source: SourceInfo::for_test(),
            id: None,
            contents: vec![link("a.html", "A")],
            expanded: true,
            active,
        };
        let sb = Sidebar {
            contents: vec![section("groups.html", true), section("other.html", false)],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(
            html.contains("href=\"groups.html\" class=\"sidebar-item-text sidebar-link active\""),
            "active section header should have active class; html: {}",
            html
        );
        assert!(
            html.contains("href=\"other.html\" class=\"sidebar-item-text sidebar-link\""),
            "inactive section header should render without active class; html: {}",
            html
        );
        assert_eq!(html.matches("sidebar-link active").count(), 1);
    }

    /// Test 11 — active leaf has the `active` class on its anchor.
    #[test]
    fn sidebar_render_active_leaf() {
        let sb = Sidebar {
            contents: vec![
                link("index.html", "Home"),
                active_link("about.html", "About"),
            ],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        // The active leaf must have the `active` class.
        assert!(
            html.contains("href=\"about.html\" class=\"sidebar-item-text sidebar-link active\""),
            "active link should have active class; html: {}",
            html
        );
        // The non-active leaf must not.
        assert!(
            html.contains("href=\"index.html\" class=\"sidebar-item-text sidebar-link\""),
            "non-active link should render without active class; html: {}",
            html
        );
        assert!(
            !html.contains("href=\"index.html\" class=\"sidebar-item-text sidebar-link active\""),
            "non-active link must not carry active class; html: {}",
            html
        );
    }

    /// Test 12 — separator renders as `<hr class="sidebar-divider">`.
    #[test]
    fn sidebar_render_separator() {
        let sb = Sidebar {
            contents: vec![
                link("a.html", "A"),
                SidebarEntry::Separator,
                link("b.html", "B"),
            ],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(html.contains("<hr class=\"sidebar-divider\">"));
    }

    /// Test 13 — heading (text-only) renders as plain text without
    /// an anchor.
    #[test]
    fn sidebar_render_heading_plain_text() {
        let sb = Sidebar {
            contents: vec![SidebarEntry::Heading(s("Label"))],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(
            html.contains("<span class=\"menu-text\">Label</span>"),
            "heading should render as menu-text span; html: {}",
            html
        );
        // Heading must not be wrapped in an anchor.
        // Find the index of "Label" and check the surrounding area.
        let label_idx = html.find("Label").unwrap();
        let pre = &html[..label_idx];
        // The last `<` before "Label" must be the `<span>`, not an `<a>`.
        let last_tag_open = pre.rfind('<').unwrap();
        let last_tag_slice = &pre[last_tag_open..];
        assert!(
            last_tag_slice.starts_with("<span"),
            "heading should not be wrapped in <a>; got: {}",
            last_tag_slice
        );
    }

    /// `style: docked` is reflected in the class list.
    #[test]
    fn sidebar_render_style_docked_reflected_in_class() {
        let sb = Sidebar {
            style: SidebarStyle::Docked,
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(html.contains("sidebar-docked"));
        assert!(!html.contains("sidebar-floating"));
    }

    /// Section with an `href:` renders a real link in the header row
    /// (no `data-bs-toggle` on the header anchor), with the toggle
    /// chevron separately handling collapse.
    #[test]
    fn sidebar_render_section_with_href_renders_link_header() {
        let sb = Sidebar {
            contents: vec![SidebarEntry::Section {
                text: Some(s("Guides")),
                href: Some("guides/index.html".to_string()),
                href_source: SourceInfo::for_test(),
                id: None,
                contents: vec![link("guides/a.html", "A")],
                expanded: true,
                active: false,
            }],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        // Header anchor points at the href and is NOT a toggle.
        assert!(
            html.contains("href=\"guides/index.html\" class=\"sidebar-item-text sidebar-link\"")
        );
        // The chevron/toggle anchor is still present for the children.
        assert!(html.contains("sidebar-item-toggle"));
    }

    // --- Section disclosure controls (bd-3bg8h1rx, Q1 #14826) ----------

    fn section(text: &str, href: Option<&str>, expanded: bool) -> SidebarEntry {
        SidebarEntry::Section {
            text: Some(s(text)),
            href: href.map(str::to_string),
            href_source: SourceInfo::for_test(),
            id: None,
            contents: vec![link("child.html", "Child")],
            expanded,
            active: false,
        }
    }

    fn render_sections(contents: Vec<SidebarEntry>, toggle_section_label: &str) -> String {
        let sb = Sidebar {
            collapse_level: 1,
            contents,
            ..Sidebar::with_defaults()
        };
        sidebar_to_html_with_options(
            &sb,
            &SidebarRenderOptions {
                home_url: "./",
                appended_html: None,
                has_navbar: false,
                search: None,
                toggle_section_label,
                landmark_labels: &LandmarkLabels::default(),
            },
        )
    }

    fn tool(icon: &str, text: &str, href: &str) -> SidebarTool {
        SidebarTool {
            icon: Some(icon.to_string()),
            text: text.to_string(),
            href: Some(href.to_string()),
            ..Default::default()
        }
    }

    /// bd-fod3: `tools:` render inside the sidebar title, after the home
    /// link: an icon link per tool, and an icon button with a dropdown
    /// for a tool that has a menu. Three tools get `tools-wide`.
    #[test]
    fn sidebar_tools_render_beside_the_title() {
        let mut sb = Sidebar::with_defaults();
        sb.title = SidebarTitle::Text(ConfigValue::new_string("My Book", SourceInfo::for_test()));
        sb.tools = vec![
            tool("github", "Source Code", "https://github.com/example/book"),
            tool("journal", "Download ePub", "My-Book.epub"),
            SidebarTool {
                icon: Some("share".to_string()),
                text: "Share".to_string(),
                menu: vec![tool(
                    "twitter",
                    "Twitter",
                    "https://twitter.com/intent/tweet?url=|url|",
                )],
                ..Default::default()
            },
        ];
        let html = sidebar_to_html(&sb, "./");

        let title = html.find("sidebar-title").unwrap();
        let tools = html.find("sidebar-tools-main tools-wide").unwrap();
        let menu = html.find("sidebar-menu-container").unwrap_or(html.len());
        assert!(
            title < tools && tools < menu,
            "tools sit in the title header: {html}"
        );
        assert!(
            html.contains(
                "<a href=\"https://github.com/example/book\" title=\"Source Code\" \
                 aria-label=\"Source Code\" class=\"quarto-navigation-tool px-1\">\
                 <i class=\"bi bi-github\" aria-hidden=\"true\"></i></a>"
            ),
            "{html}"
        );
        assert!(
            html.contains("href=\"My-Book.epub\" title=\"Download ePub\""),
            "{html}"
        );
        assert!(
            html.contains(
                "<button type=\"button\" id=\"quarto-navigation-tool-dropdown-0\" \
                 title=\"Share\" aria-label=\"Share\" \
                 class=\"quarto-navigation-tool dropdown-toggle px-1\" \
                 data-bs-toggle=\"dropdown\" aria-expanded=\"false\">"
            ),
            "{html}"
        );
        assert!(
            html.contains(
                "<li><a class=\"dropdown-item sidebar-tools-main-item\" \
                 href=\"https://twitter.com/intent/tweet?url=|url|\">\
                 <i class=\"bi bi-twitter pe-1\" aria-hidden=\"true\"></i>Twitter</a></li>"
            ),
            "{html}"
        );
    }

    /// No tools, no tools container: existing sidebars are unchanged.
    #[test]
    fn sidebar_without_tools_has_no_tools_container() {
        let mut sb = Sidebar::with_defaults();
        sb.title = SidebarTitle::Text(ConfigValue::new_string("Site", SourceInfo::for_test()));
        let html = sidebar_to_html(&sb, "./");
        assert!(!html.contains("sidebar-tools-main"), "{html}");
        assert!(
            html.contains("<div class=\"sidebar-title mb-0 py-0\"><a href=\"./\">Site</a></div>"),
            "{html}"
        );
    }

    /// A linked section keeps its `<a>` header and gets a separate
    /// `<button>` chevron named after the section (Q1 `sidebaritem.ejs`).
    #[test]
    fn sidebar_section_with_href_toggle_is_named_button() {
        let html = render_sections(
            vec![section("Groups", Some("groups.html"), true)],
            DEFAULT_TOGGLE_SECTION_LABEL,
        );
        assert!(
            html.contains(
                "<a href=\"groups.html\" class=\"sidebar-item-text sidebar-link\">\
                 <span class=\"menu-text\" id=\"quarto-sidebar-section-0-label\">Groups</span></a>"
            ),
            "header link must wrap a labelled menu-text span; got: {html}"
        );
        assert!(
            html.contains(
                "<button type=\"button\" class=\"sidebar-item-toggle text-start\" \
                 data-bs-toggle=\"collapse\" data-bs-target=\"#quarto-sidebar-section-0\" \
                 aria-controls=\"quarto-sidebar-section-0\" aria-expanded=\"true\" \
                 aria-label=\"Toggle section: Groups\">"
            ),
            "chevron must be a named button controlling the section; got: {html}"
        );
        assert!(
            html.contains("<i class=\"bi bi-chevron-right ms-2\" aria-hidden=\"true\"></i>"),
            "chevron icon must be hidden from assistive tech; got: {html}"
        );
    }

    /// An unlinked section is ONE button holding the label and the
    /// chevron, so it is a single tab stop; its visible text names it.
    #[test]
    fn sidebar_section_without_href_is_single_button() {
        let html = render_sections(
            vec![section("Groups", None, false)],
            DEFAULT_TOGGLE_SECTION_LABEL,
        );
        assert!(
            html.contains(
                "<button type=\"button\" class=\"sidebar-item-text sidebar-item-toggle \
                 sidebar-link text-start collapsed\" data-bs-toggle=\"collapse\" \
                 data-bs-target=\"#quarto-sidebar-section-0\" \
                 aria-controls=\"quarto-sidebar-section-0\" aria-expanded=\"false\">\
                 <span class=\"menu-text\" id=\"quarto-sidebar-section-0-label\">Groups</span>\
                 <i class=\"bi bi-chevron-right\" aria-hidden=\"true\"></i></button>"
            ),
            "unlinked section must render one label+chevron button; got: {html}"
        );
        assert_eq!(
            html.matches("sidebar-item-toggle").count(),
            1,
            "no separate chevron control for an unlinked section; got: {html}"
        );
    }

    /// Every disclosed list is named by its own section label, and no
    /// sidebar control is an `<a>` or a navigation landmark.
    #[test]
    fn sidebar_section_lists_are_labelled_and_no_anchor_toggles() {
        let html = render_sections(
            vec![
                section("Linked", Some("l.html"), true),
                section("Plain", None, true),
            ],
            DEFAULT_TOGGLE_SECTION_LABEL,
        );
        for id in ["quarto-sidebar-section-0", "quarto-sidebar-section-1"] {
            assert!(
                html.contains(&format!("<ul id=\"{id}\" aria-labelledby=\"{id}-label\"")),
                "list {id} must be labelled by its section; got: {html}"
            );
        }
        assert!(
            !html.contains("role=\"navigation\""),
            "toggles are not landmarks; got: {html}"
        );
        assert!(
            !html.contains("<a class="),
            "no href-less anchors may remain in the sidebar; got: {html}"
        );
    }

    /// Formatted section titles feed the aria-label as plain text (Q1
    /// uses `item.plainText`): attributes don't parse markup.
    #[test]
    fn sidebar_section_toggle_label_uses_plain_text() {
        let text = ConfigValue::new_inlines(
            vec![Inline::Strong(Strong {
                content: vec![str_inline("Bold")],
                source_info: SourceInfo::for_test(),
            })],
            SourceInfo::for_test(),
        );
        let html = render_sections(
            vec![SidebarEntry::Section {
                text: Some(text),
                href: Some("b.html".to_string()),
                href_source: SourceInfo::for_test(),
                id: None,
                contents: vec![link("child.html", "Child")],
                expanded: true,
                active: false,
            }],
            DEFAULT_TOGGLE_SECTION_LABEL,
        );
        assert!(
            html.contains("aria-label=\"Toggle section: Bold\""),
            "aria-label must be plain text; got: {html}"
        );
        assert!(
            html.contains("<strong>Bold</strong>"),
            "visible label keeps its formatting; got: {html}"
        );
    }

    /// The `toggle-section` term is localized and attribute-escaped.
    #[test]
    fn sidebar_section_toggle_label_is_localized() {
        let html = render_sections(
            vec![section("Gruppen", Some("g.html"), true)],
            "Abschnitt \"umschalten\"",
        );
        assert!(
            html.contains("aria-label=\"Abschnitt &quot;umschalten&quot;: Gruppen\""),
            "localized, escaped toggle label expected; got: {html}"
        );
    }

    /// Active-state ancestor expansion is rendered correctly: an
    /// expanded section shows its children even if collapse-level
    /// would normally hide them.
    #[test]
    fn sidebar_render_active_ancestor_section_is_expanded() {
        let sb = Sidebar {
            collapse_level: 1,
            contents: vec![SidebarEntry::Section {
                text: Some(s("Docs")),
                href: None,
                href_source: SourceInfo::for_test(),
                id: None,
                contents: vec![active_link("guide.html", "Guide")],
                expanded: true, // set by active-state expansion
                active: false,
            }],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(html.contains("sidebar-section depth1 show"));
        assert!(html.contains("sidebar-link active"));
    }

    /// Separators emitted in the correct list position (between items).
    #[test]
    fn sidebar_render_separator_between_items_matches_q1_shape() {
        let sb = Sidebar {
            contents: vec![
                link("a.html", "A"),
                SidebarEntry::Separator,
                link("b.html", "B"),
            ],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        let a_pos = html.find(">A<").unwrap();
        let sep_pos = html.find("sidebar-divider").unwrap();
        let b_pos = html.find(">B<").unwrap();
        assert!(a_pos < sep_pos && sep_pos < b_pos);
    }

    /// Auto entries that slip through to Render (a bug upstream) are
    /// silently dropped rather than crashing.
    #[test]
    fn sidebar_render_auto_is_dropped_if_not_expanded() {
        use crate::sidebar::AutoSpec;
        let sb = Sidebar {
            contents: vec![
                link("a.html", "A"),
                SidebarEntry::Auto(AutoSpec::All),
                link("b.html", "B"),
            ],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        // Still contains the real links.
        assert!(html.contains(">A<"));
        assert!(html.contains(">B<"));
        // No auto artifact leaks out. This used to assert
        // `!html.contains("auto")`, which stopped meaning anything once
        // bd-26bf3j1y put `overflow-auto` on the nav — and was always a
        // loose proxy, since it would have been tripped by any entry
        // whose text happened to contain "auto". Counting the rendered
        // items tests the actual property: the `Auto` entry contributed
        // no item, so exactly the two real links are present.
        assert_eq!(
            html.matches("class=\"sidebar-item\"").count(),
            2,
            "expected exactly the two manual links; got: {html}"
        );
    }

    // --- SidebarTitle rendering (sidebar-default-title) -----------------
    //
    // The header is emitted only on `Text(...)`. `Default` and `Hidden`
    // both produce no header — `Default` reaches the renderer only when
    // resolution couldn't find a website.title (transform's job, not
    // ours). The header wraps the title in a home link `<a href="./">…</a>`
    // and applies Bootstrap utility classes (`pt-lg-2 mt-2 text-left`,
    // `mb-0 py-0`) at render time so the data model stays utility-class
    // free.

    #[test]
    fn sidebar_render_default_title_emits_no_header() {
        let sb = Sidebar {
            title: SidebarTitle::Default,
            contents: vec![link("a.html", "A")],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(
            !html.contains("sidebar-header"),
            "Default title should produce no sidebar-header; html: {}",
            html
        );
        assert!(!html.contains("sidebar-title"));
    }

    #[test]
    fn sidebar_render_hidden_title_emits_no_header() {
        let sb = Sidebar {
            title: SidebarTitle::Hidden,
            contents: vec![link("a.html", "A")],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(
            !html.contains("sidebar-header"),
            "Hidden title should produce no sidebar-header; html: {}",
            html
        );
        assert!(!html.contains("sidebar-title"));
    }

    /// bd-sidebar-title-with-navbar-82wxow6m: a page with a navbar
    /// renders no sidebar title. Q1's `sidebar.ejs:51` gates the title
    /// block on `!navbar`; q2 ported the markup without the condition.
    /// A/B partner of `sidebar_render_text_title_without_navbar_emits_header`.
    #[test]
    fn sidebar_render_text_title_with_navbar_emits_no_header() {
        let sb = Sidebar {
            title: SidebarTitle::Text(s("Guides")),
            contents: vec![link("a.html", "A")],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html_with_options(
            &sb,
            &SidebarRenderOptions {
                home_url: "./",
                appended_html: None,
                has_navbar: true,
                search: None,
                toggle_section_label: DEFAULT_TOGGLE_SECTION_LABEL,
                landmark_labels: &LandmarkLabels::default(),
            },
        );
        assert!(
            !html.contains("sidebar-header"),
            "a navbar must suppress the sidebar-header wrapper; html: {}",
            html
        );
        assert!(
            !html.contains("sidebar-title"),
            "a navbar must suppress the sidebar title; html: {}",
            html
        );
        // The sidebar's contents are untouched — only the banner goes.
        assert!(
            html.contains(">A<"),
            "sidebar contents must survive; html: {}",
            html
        );
    }

    /// The A/B partner of the test above: the same sidebar with no
    /// navbar on the page still renders its title, which is the
    /// ordinary case for books and sidebar-only doc sites.
    #[test]
    fn sidebar_render_text_title_without_navbar_emits_header() {
        let sb = Sidebar {
            title: SidebarTitle::Text(s("Guides")),
            contents: vec![link("a.html", "A")],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html_with_options(
            &sb,
            &SidebarRenderOptions {
                home_url: "./",
                appended_html: None,
                has_navbar: false,
                search: None,
                toggle_section_label: DEFAULT_TOGGLE_SECTION_LABEL,
                landmark_labels: &LandmarkLabels::default(),
            },
        );
        assert!(
            html.contains("<div class=\"sidebar-header pt-lg-2 mt-2 text-left\">"),
            "no navbar: expected the sidebar-header wrapper; html: {}",
            html
        );
        assert!(
            html.contains("<div class=\"sidebar-title mb-0 py-0\"><a href=\"./\">Guides</a></div>"),
            "no navbar: expected the title in a home link; html: {}",
            html
        );
    }

    #[test]
    fn sidebar_render_text_title_emits_header_with_link() {
        let sb = Sidebar {
            title: SidebarTitle::Text(s("Site")),
            contents: vec![link("a.html", "A")],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(
            html.contains("<div class=\"sidebar-header pt-lg-2 mt-2 text-left\">"),
            "expected header wrapper with utility classes; html: {}",
            html
        );
        assert!(
            html.contains("<div class=\"sidebar-title mb-0 py-0\">"),
            "expected title wrapper with utility classes; html: {}",
            html
        );
        assert!(
            html.contains("<a href=\"./\">Site</a>"),
            "expected title wrapped in home link; html: {}",
            html
        );
    }

    #[test]
    fn sidebar_render_text_title_escapes_text() {
        let sb = Sidebar {
            title: SidebarTitle::Text(s("A & <B>")),
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(
            html.contains("<a href=\"./\">A &amp; &lt;B&gt;</a>"),
            "title text should be HTML-escaped inside the anchor; html: {}",
            html
        );
        assert!(!html.contains("<a href=\"./\">A & <B>"));
    }

    #[test]
    fn sidebar_render_text_title_supports_inline_markup() {
        // `title: "**bold** site"` parsed in document context arrives as
        // PandocInlines; render_text already walks them. The link wrap
        // must keep the inline markup intact.
        let inlines = vec![
            Inline::Strong(Strong {
                content: vec![str_inline("bold")],
                source_info: SourceInfo::for_test(),
            }),
            Inline::Space(quarto_pandoc_types::inline::Space {
                source_info: SourceInfo::for_test(),
            }),
            str_inline("site"),
        ];
        let sb = Sidebar {
            title: SidebarTitle::Text(ConfigValue::new_inlines(inlines, SourceInfo::for_test())),
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "./");
        assert!(
            html.contains("<a href=\"./\"><strong>bold</strong> site</a>"),
            "inline markup should survive through the anchor; html: {}",
            html
        );
    }

    /// bd-jgeu test 6 — the `home_url` argument is what the sidebar
    /// title's anchor uses. From a depth-1 page, the caller passes
    /// `"../"` and the anchor should reflect that.
    #[test]
    fn sidebar_render_title_home_link_uses_provided_home_url() {
        let sb = Sidebar {
            title: SidebarTitle::Text(s("Site")),
            contents: vec![link("a.html", "A")],
            ..Sidebar::with_defaults()
        };
        let html = sidebar_to_html(&sb, "../");
        assert!(
            html.contains("<a href=\"../\">Site</a>"),
            "title link should use the supplied home_url ../; html: {}",
            html
        );
        assert!(
            !html.contains("href=\"./\""),
            "the hardcoded ./ fallback should not appear; html: {}",
            html
        );
    }

    /// bd-jgeu test 7 — defensive: arbitrary characters in `home_url`
    /// must be HTML-attribute-escaped on emission.
    #[test]
    fn sidebar_render_title_home_url_is_attribute_escaped() {
        let sb = Sidebar {
            title: SidebarTitle::Text(s("Site")),
            contents: vec![link("a.html", "A")],
            ..Sidebar::with_defaults()
        };
        // Pass a value containing `"` and `&` to confirm escaping.
        let html = sidebar_to_html(&sb, "../with\"&here/");
        assert!(
            html.contains("href=\"../with&quot;&amp;here/\""),
            "home_url must be attribute-escaped; html: {}",
            html
        );
    }

    // --- Phase 4: page-navigation rendering -------------------------------

    fn item(href: &str, text: &str) -> NavigationItem {
        NavigationItem {
            href: Some(href.to_string()),
            text: Some(s(text)),
            ..NavigationItem::default()
        }
    }

    /// Test 13 — both sides filled: output contains both wrappers and
    /// both `pagination-link` anchors.
    #[test]
    fn page_nav_html_emits_prev_and_next_divs() {
        let pn = PageNavigation {
            prev: Some(item("a.html", "A")),
            next: Some(item("c.html", "C")),
        };
        let html = page_navigation_to_html(&pn, "Page");
        assert!(html.contains("<nav class=\"page-navigation\" aria-label=\"Page\">"));
        assert!(html.contains("<div class=\"nav-page nav-page-previous\">"));
        assert!(html.contains("<div class=\"nav-page nav-page-next\">"));
        let anchor_count = html.matches("class=\"pagination-link\"").count();
        assert_eq!(
            anchor_count, 2,
            "two pagination-link anchors; got HTML:\n{}",
            html
        );
        assert!(html.contains("href=\"a.html\""));
        assert!(html.contains("href=\"c.html\""));
    }

    /// Test 14 — `prev: None, next: Some(_)`: previous wrapper exists
    /// but contains no anchor.
    #[test]
    fn page_nav_html_empty_prev_wrapper_when_missing() {
        let pn = PageNavigation {
            prev: None,
            next: Some(item("c.html", "C")),
        };
        let html = page_navigation_to_html(&pn, "Page");
        // The wrapper is present (CSS layout depends on the symmetry).
        assert!(html.contains("<div class=\"nav-page nav-page-previous\">"));
        // But there's no anchor inside it — only one `<a>` total.
        assert_eq!(html.matches("<a ").count(), 1);
        // And the next side has its anchor.
        assert!(html.contains("href=\"c.html\""));
    }

    /// Test 15 — item text appears in the `aria-label` attribute.
    #[test]
    fn page_nav_html_uses_text_in_aria_label() {
        let pn = PageNavigation {
            prev: None,
            next: Some(item("about.html", "About")),
        };
        let html = page_navigation_to_html(&pn, "Page");
        assert!(
            html.contains("aria-label=\"About\""),
            "expected aria-label='About'; HTML:\n{}",
            html
        );
    }

    /// Test 16 — text containing HTML metacharacters is escaped both
    /// in the visible span and in the aria-label / href attributes.
    #[test]
    fn page_nav_html_escapes_text_and_attributes() {
        let pn = PageNavigation {
            prev: None,
            next: Some(item("foo&bar.html", "A & <B>")),
        };
        let html = page_navigation_to_html(&pn, "Page");
        // Href is attribute-escaped.
        assert!(html.contains("href=\"foo&amp;bar.html\""));
        // aria-label likewise.
        assert!(html.contains("aria-label=\"A &amp; &lt;B&gt;\""));
        // Visible text is HTML-escaped.
        assert!(html.contains("A &amp; &lt;B&gt;"));
        // Make sure no raw < or > leak into the visible span text.
        assert!(!html.contains(">A & <B<"));
    }

    /// Test 17 — when `text` is missing, the visible span falls back
    /// to the href.
    #[test]
    fn page_nav_html_falls_back_to_href_when_text_missing() {
        let pn = PageNavigation {
            prev: None,
            next: Some(NavigationItem {
                href: Some("a.qmd".to_string()),
                text: None,
                ..NavigationItem::default()
            }),
        };
        let html = page_navigation_to_html(&pn, "Page");
        assert!(
            html.contains("<span class=\"nav-page-text\">a.qmd</span>"),
            "expected fallback to href; HTML:\n{}",
            html
        );
    }

    /// Test 18 — Q1-matching Bootstrap icon classes.
    #[test]
    fn page_nav_html_emits_q1_bootstrap_icons() {
        let pn = PageNavigation {
            prev: Some(item("a.html", "A")),
            next: Some(item("c.html", "C")),
        };
        let html = page_navigation_to_html(&pn, "Page");
        assert!(html.contains("<i class=\"bi bi-arrow-left-short\"></i>"));
        assert!(html.contains("<i class=\"bi bi-arrow-right-short\"></i>"));
        // Order: left-arrow appears in the previous block, right-arrow in next.
        let prev_block = html
            .split("nav-page-previous")
            .nth(1)
            .and_then(|s| s.split("nav-page-next").next())
            .unwrap_or("");
        assert!(prev_block.contains("bi-arrow-left-short"));
        assert!(!prev_block.contains("bi-arrow-right-short"));
    }

    // ---- breadcrumbs_to_html (bd-breadcrumbs-missing-1vpuqh34) ----

    /// Full markup shape, Q1 parity: nav.quarto-page-breadcrumbs with
    /// extra classes, aria-label, ol.breadcrumb, li.breadcrumb-item,
    /// linked crumbs.
    #[test]
    fn breadcrumbs_markup_shape() {
        let crumbs = vec![
            Crumb {
                text: Some(s("Guide")),
                href: Some("../intro.html".to_string()),
            },
            Crumb {
                text: Some(s("Deep")),
                href: Some("deep.html".to_string()),
            },
        ];
        let html = breadcrumbs_to_html(
            &crumbs,
            &["quarto-title-breadcrumbs", "d-none", "d-lg-block"],
            "Breadcrumbs",
        );
        assert_eq!(
            html,
            "<nav class=\"quarto-page-breadcrumbs quarto-title-breadcrumbs d-none d-lg-block\" \
             aria-label=\"Breadcrumbs\"><ol class=\"breadcrumb\">\
             <li class=\"breadcrumb-item\"><a href=\"../intro.html\">Guide</a></li>\
             <li class=\"breadcrumb-item\"><a href=\"deep.html\">Deep</a></li>\
             </ol></nav>"
        );
    }

    /// Crumb without href renders unlinked; crumb without text is
    /// skipped entirely (Q1's text filter).
    #[test]
    fn breadcrumbs_unlinked_and_textless_crumbs() {
        let crumbs = vec![
            Crumb {
                text: Some(s("No Link")),
                href: None,
            },
            Crumb {
                text: None,
                href: Some("skipped.html".to_string()),
            },
        ];
        let html = breadcrumbs_to_html(&crumbs, &[], "Breadcrumbs");
        assert!(
            html.contains("<li class=\"breadcrumb-item\">No Link</li>"),
            "unlinked crumb renders as bare text; got: {}",
            html
        );
        assert!(!html.contains("skipped.html"), "textless crumb skipped");
        assert!(html.starts_with("<nav class=\"quarto-page-breadcrumbs\""));
    }

    /// Text and href are escaped.
    #[test]
    fn breadcrumbs_escapes_text_and_href() {
        let crumbs = vec![Crumb {
            text: Some(s("A & B")),
            href: Some("x.html?a=1&b=2".to_string()),
        }];
        let html = breadcrumbs_to_html(&crumbs, &[], "Breadcrumbs");
        assert!(html.contains("A &amp; B"), "text escaped; got {}", html);
        assert!(
            html.contains("x.html?a=1&amp;b=2"),
            "href escaped; got {}",
            html
        );
    }

    // --- repo_actions_to_html (bd-repo-actions-missing-99ezd2fe) --------

    fn action(text: &str, url: &str, icon: Option<&str>) -> crate::repo_actions::RepoActionLink {
        crate::repo_actions::RepoActionLink {
            text: text.to_string(),
            url: url.to_string(),
            icon: icon.map(str::to_string),
        }
    }

    #[test]
    fn repo_actions_html_matches_q1_shape() {
        let links = vec![
            action(
                "Edit this page",
                "https://github.com/e/d/edit/main/index.qmd",
                Some("github"),
            ),
            action(
                "View source",
                "https://github.com/e/d/blob/main/index.qmd",
                None,
            ),
        ];
        let html = repo_actions_to_html(&links, &[], None, None);
        assert_eq!(
            html,
            "<div class=\"toc-actions\"><ul>\
             <li><a href=\"https://github.com/e/d/edit/main/index.qmd\" class=\"toc-action\">\
             <i class=\"bi bi-github\"></i>Edit this page</a></li>\
             <li><a href=\"https://github.com/e/d/blob/main/index.qmd\" class=\"toc-action\">\
             <i class=\"bi empty\"></i>View source</a></li>\
             </ul></div>"
        );
    }

    #[test]
    fn repo_actions_html_applies_extra_classes() {
        let links = vec![action("Edit this page", "https://x/e", Some("github"))];
        let html = repo_actions_to_html(&links, &["d-sm-block", "d-md-none"], None, None);
        assert!(html.starts_with("<div class=\"toc-actions d-sm-block d-md-none\">"));
    }

    #[test]
    fn repo_actions_html_emits_target_and_rel() {
        let links = vec![action("Edit this page", "https://x/e", None)];
        let html = repo_actions_to_html(&links, &[], Some("_blank"), Some("noopener"));
        assert!(html.contains(
            "href=\"https://x/e\" target=\"_blank\" rel=\"noopener\" class=\"toc-action\""
        ));
    }

    #[test]
    fn repo_actions_html_escapes_the_url() {
        let links = vec![action("Edit", "https://x/a\"b", None)];
        let html = repo_actions_to_html(&links, &[], None, None);
        assert!(
            html.contains("href=\"https://x/a&quot;b\""),
            "the escaped form must actually appear in the href"
        );
        assert!(!html.contains("a\"b"), "quote must be escaped in the href");
    }

    #[test]
    fn repo_actions_html_is_empty_for_no_links() {
        assert_eq!(repo_actions_to_html(&[], &["d-md-none"], None, None), "");
    }
}

#[cfg(test)]
mod secondary_nav_tests {
    use super::*;
    use crate::sidebar::{Sidebar, SidebarStyle};
    use quarto_pandoc_types::config_value::ConfigValue;
    use quarto_pandoc_types::inline::{Inline, Str, Strong};
    use quarto_source_map::SourceInfo;

    fn s(x: &str) -> ConfigValue {
        ConfigValue::new_string(x, SourceInfo::for_test())
    }

    fn str_inline(text: &str) -> Inline {
        Inline::Str(Str {
            text: text.to_string(),
            source_info: SourceInfo::for_test(),
        })
    }

    /// The toggle button is the only way to open the sidebar on a
    /// phone; every one of these attributes is load-bearing for
    /// Bootstrap's collapse plugin or for assistive tech. Verbatim
    /// from Q1 `nav-before-body.ejs:66-71`, confirmed against
    /// rendered Connect output.
    #[test]
    fn secondary_nav_toggle_button_wiring() {
        let html = secondary_nav_to_html(
            SecondaryNavContent::Breadcrumbs("<nav class=\"quarto-page-breadcrumbs\"></nav>"),
            "Toggle sidebar navigation",
            None,
            "Toolbar",
        );

        assert!(
            html.starts_with("<nav class=\"quarto-secondary-nav\" aria-label=\"Toolbar\">"),
            "container must be nav.quarto-secondary-nav; got: {html}"
        );
        assert!(
            html.contains("<div class=\"container-fluid d-flex\">"),
            "Q1 wraps the row in .container-fluid.d-flex; got: {html}"
        );
        for needle in [
            "type=\"button\"",
            "class=\"quarto-btn-toggle btn\"",
            "data-bs-toggle=\"collapse\"",
            "data-bs-target=\".quarto-sidebar-collapse-item\"",
            "aria-controls=\"quarto-sidebar\"",
            "aria-expanded=\"false\"",
            "aria-label=\"Toggle sidebar navigation\"",
            "<i class=\"bi bi-layout-text-sidebar-reverse\"></i>",
        ] {
            assert!(
                html.contains(needle),
                "toggle button missing {needle:?}; got: {html}"
            );
        }
    }

    /// The aria-label is localized (Q1's `language['toggle-sidebar']`),
    /// so it must be attribute-escaped rather than interpolated raw.
    #[test]
    fn secondary_nav_toggle_label_is_escaped() {
        let html = secondary_nav_to_html(
            SecondaryNavContent::Breadcrumbs("<nav></nav>"),
            "Basculer \"la barre\"",
            None,
            "Toolbar",
        );
        assert!(
            html.contains("aria-label=\"Basculer &quot;la barre&quot;\""),
            "aria-label must be attribute-escaped; got: {html}"
        );
    }

    /// The mobile breadcrumb instance carries NO extra classes — the
    /// title-block instance is the one that gets
    /// `quarto-title-breadcrumbs d-none d-lg-block`. Emitting those
    /// here would hide the trail at exactly the widths it exists for.
    #[test]
    fn secondary_nav_breadcrumb_instance_has_no_extra_classes() {
        let crumbs = vec![
            Crumb {
                text: Some(s("Guide")),
                href: Some("guide/intro.html".to_string()),
            },
            Crumb {
                text: Some(s("Deep")),
                href: Some("guide/deep.html".to_string()),
            },
        ];
        let breadcrumbs = breadcrumbs_to_html(&crumbs, &[], "Breadcrumbs");
        let html = secondary_nav_to_html(
            SecondaryNavContent::Breadcrumbs(&breadcrumbs),
            "Toggle sidebar navigation",
            None,
            "Toolbar",
        );

        assert!(
            html.contains("<nav class=\"quarto-page-breadcrumbs\" aria-label=\"Breadcrumbs\">"),
            "mobile instance takes no extra classes; got: {html}"
        );
        assert!(
            !html.contains("quarto-title-breadcrumbs"),
            "title-block class must not leak into the mobile instance; got: {html}"
        );
        assert!(
            !html.contains("d-lg-block"),
            "the mobile instance must not be desktop-only; got: {html}"
        );
        assert!(
            html.contains("<a class=\"flex-grow-1\""),
            "Q1 follows the trail with a flex-grow-1 toggle link; got: {html}"
        );
    }

    /// bd-3bg8h1rx (Q1 #14826): the click-anywhere `a.flex-grow-1` is
    /// not a landmark and not a named control — only the real toggle
    /// button carries the role/aria attributes.
    #[test]
    fn secondary_nav_flex_link_carries_no_role_or_aria() {
        let title = s("Page");
        for content in [
            SecondaryNavContent::Breadcrumbs("<nav></nav>"),
            SecondaryNavContent::CollapsedTitle(&title),
        ] {
            let html = secondary_nav_to_html(content, "Toggle sidebar navigation", None, "Toolbar");
            assert!(
                !html.contains("role=\"navigation\""),
                "flex-grow link must not be a navigation landmark; got: {html}"
            );
            let link_start = html.find("<a class=\"flex-grow-1").expect("flex-grow link");
            let link_tag = &html[link_start..link_start + html[link_start..].find('>').unwrap()];
            for attr in ["aria-controls", "aria-expanded", "aria-label", "role="] {
                assert!(
                    !link_tag.contains(attr),
                    "flex-grow link must not carry {attr}; got: {link_tag}"
                );
            }
            assert!(
                link_tag.contains("data-bs-target=\".quarto-sidebar-collapse-item\""),
                "flex-grow link still toggles the sidebar; got: {link_tag}"
            );
            assert_eq!(
                html.matches("aria-controls=\"quarto-sidebar\"").count(),
                1,
                "only the button names what it controls; got: {html}"
            );
        }
    }

    /// `bread-crumbs: false` swaps the trail for Q1's collapsed page
    /// title inside an `a.flex-grow-1.no-decor`.
    #[test]
    fn secondary_nav_no_breadcrumbs_emits_collapsed_title() {
        let title = s("Server Installation");
        let html = secondary_nav_to_html(
            SecondaryNavContent::CollapsedTitle(&title),
            "Toggle sidebar navigation",
            None,
            "Toolbar",
        );

        assert!(
            html.contains("<a class=\"flex-grow-1 no-decor\""),
            "collapsed-title branch uses the no-decor link; got: {html}"
        );
        assert!(
            html.contains("<h1 class=\"quarto-secondary-nav-title\">Server Installation</h1>"),
            "collapsed title must carry the page title; got: {html}"
        );
        assert!(
            !html.contains("quarto-page-breadcrumbs"),
            "no breadcrumbs in this branch; got: {html}"
        );
    }

    /// A markdown title must survive as inline HTML, matching how the
    /// sidebar title is rendered.
    #[test]
    fn secondary_nav_collapsed_title_renders_markdown() {
        let title = ConfigValue::new_inlines(
            vec![Inline::Strong(Strong {
                content: vec![str_inline("Bold")],
                source_info: SourceInfo::for_test(),
            })],
            SourceInfo::for_test(),
        );
        let html = secondary_nav_to_html(
            SecondaryNavContent::CollapsedTitle(&title),
            "Toggle sidebar navigation",
            None,
            "Toolbar",
        );
        assert!(
            html.contains("<h1 class=\"quarto-secondary-nav-title\"><strong>Bold</strong></h1>"),
            "markdown title must render as inline HTML; got: {html}"
        );
    }

    /// No sidebar search box, no button (bd-6cme).
    #[test]
    fn secondary_nav_omits_search_button_without_sidebar_search() {
        let html = secondary_nav_to_html(
            SecondaryNavContent::Breadcrumbs("<nav></nav>"),
            "Toggle sidebar navigation",
            None,
            "Toolbar",
        );
        assert!(!html.contains("quarto-search-button"), "got: {html}");
        assert!(!html.contains("quartoOpenSearch"), "got: {html}");
    }

    /// With the search box in the sidebar, the collapsed bar gets Q1's
    /// search button calling `window.quartoOpenSearch()` (bd-6cme).
    #[test]
    fn secondary_nav_emits_search_button_for_sidebar_search() {
        let html = secondary_nav_to_html(
            SecondaryNavContent::Breadcrumbs("<nav></nav>"),
            "Toggle sidebar navigation",
            Some("Search"),
            "Toolbar",
        );
        assert!(
            html.contains(
                "<button type=\"button\" class=\"btn quarto-search-button\" aria-label=\"Search\" \
                 onclick=\"if (window.quartoOpenSearch) { window.quartoOpenSearch(); }\">"
            ),
            "got: {html}"
        );
        assert!(html.contains("<i class=\"bi bi-search\"></i>"));
    }

    /// bd-ersobfbt: the sidebar-toggle affordances freeze headroom while
    /// the collapse is open, so the header can't slide away from under an
    /// open menu. Q1 emits the same guarded inline hook on the toggle
    /// button and the full-width link (`nav-before-body.ejs:66-84`); the
    /// guard means the markup stays inert when headroom.min.js isn't
    /// shipped (`pinned: true`).
    const HEADROOM_ONCLICK: &str =
        "onclick=\"if (window.quartoToggleHeadroom) { window.quartoToggleHeadroom(); }\"";

    #[test]
    fn secondary_nav_carries_headroom_hooks() {
        let breadcrumbs = secondary_nav_to_html(
            SecondaryNavContent::Breadcrumbs("<nav></nav>"),
            "Toggle sidebar navigation",
            None,
            "Toolbar",
        );
        assert_eq!(
            breadcrumbs.matches(HEADROOM_ONCLICK).count(),
            2,
            "toggle button AND flex-grow link must both freeze headroom; got: {breadcrumbs}"
        );

        let title = ConfigValue::new_string("My Page", SourceInfo::for_test());
        let collapsed = secondary_nav_to_html(
            SecondaryNavContent::CollapsedTitle(&title),
            "Toggle sidebar navigation",
            None,
            "Toolbar",
        );
        assert_eq!(
            collapsed.matches(HEADROOM_ONCLICK).count(),
            2,
            "toggle button AND title link must both freeze headroom; got: {collapsed}"
        );
    }

    /// bd-ersobfbt: Q1's navbar hamburger carries the same guarded hook
    /// (`navtoggle.ejs:3`) — an open navbar menu must pin the header too.
    #[test]
    fn navbar_toggler_carries_headroom_hook() {
        let navbar = Navbar::with_defaults(); // collapse: true per Q1 semantics
        let html = navbar_to_html(&navbar, None, "index.html");
        let toggler_start = html.find("navbar-toggler").expect("toggler rendered");
        let toggler_tag_end = html[toggler_start..]
            .find('>')
            .map(|i| i + toggler_start)
            .unwrap();
        assert!(
            html[..toggler_tag_end].contains("quartoToggleHeadroom"),
            "navbar toggler must carry the guarded headroom hook; got: {html}"
        );
    }

    /// The toggle targets `.quarto-sidebar-collapse-item`, so the
    /// sidebar has to carry that class — plus Bootstrap's own
    /// `collapse collapse-horizontal` and Q1's `overflow-auto`.
    /// Q1 `sidebar.ejs:1`.
    #[test]
    fn sidebar_html_carries_collapse_classes() {
        let sidebar = Sidebar {
            style: SidebarStyle::Floating,
            ..Default::default()
        };
        let html = sidebar_to_html(&sidebar, "index.html");

        let open_tag = html
            .split_once('>')
            .map(|(t, _)| t.to_string())
            .unwrap_or_default();
        for cls in [
            "collapse",
            "collapse-horizontal",
            "quarto-sidebar-collapse-item",
            "overflow-auto",
            "sidebar-navigation",
        ] {
            assert!(
                open_tag.contains(cls),
                "nav#quarto-sidebar must carry {cls:?}; got: {open_tag}"
            );
        }
    }

    /// Q1 emits a click-catching glass pane as a SIBLING of the
    /// sidebar (`sidebar.ejs:100`); it shares the collapse-item class
    /// so tapping outside closes the drawer.
    #[test]
    fn sidebar_glass_pane_is_emitted_after_the_nav() {
        let sidebar = Sidebar {
            style: SidebarStyle::Floating,
            ..Default::default()
        };
        let html = sidebar_to_html(&sidebar, "index.html");

        assert!(
            html.contains(
                "<div id=\"quarto-sidebar-glass\" class=\"quarto-sidebar-collapse-item\" \
                 data-bs-toggle=\"collapse\" data-bs-target=\".quarto-sidebar-collapse-item\"></div>"
            ),
            "expected the Q1 glass pane; got: {html}"
        );
        let nav_close = html.find("</nav>").expect("sidebar nav closes");
        let glass = html.find("quarto-sidebar-glass").expect("glass present");
        assert!(
            glass > nav_close,
            "glass must be a sibling AFTER the nav, not a child; got: {html}"
        );
    }
}

#[cfg(test)]
mod announcement_tests {
    use super::*;
    use crate::announcement::{AnnouncementPosition, AnnouncementType};
    use quarto_pandoc_types::block::{Block, Paragraph};
    use quarto_pandoc_types::inline::{Str, Strong};

    fn str_inline(text: &str) -> Inline {
        Inline::Str(Str {
            text: text.to_string(),
            source_info: SourceInfo::for_test(),
        })
    }

    fn announcement(content: ConfigValue) -> Announcement {
        Announcement {
            id: "abc123".to_string(),
            content,
            dismissable: true,
            remember_dismissal: true,
            kind: AnnouncementType::Primary,
            position: AnnouncementPosition::AboveNavbar,
            icon: None,
        }
    }

    fn s(x: &str) -> ConfigValue {
        ConfigValue::new_string(x, SourceInfo::for_test())
    }

    #[test]
    fn default_markup_matches_q1_with_button_close() {
        let html = announcement_to_html(&announcement(s("Hello")), "Close announcement");
        assert_eq!(
            html,
            "<div id=\"quarto-announcement\" data-announcement-id=\"abc123\" \
             class=\"alert alert-primary hidden\">\
             <div class=\"quarto-announcement-content\">Hello</div>\
             <button type=\"button\" class=\"quarto-announcement-action\" \
             aria-label=\"Close announcement\"><i class=\"bi bi-x-lg\" aria-hidden=\"true\"></i>\
             </button></div>"
        );
    }

    #[test]
    fn icon_type_and_no_dismiss() {
        let mut a = announcement(s("Hi"));
        a.icon = Some("info-circle".to_string());
        a.kind = AnnouncementType::Warning;
        a.dismissable = false;
        let html = announcement_to_html(&a, "Close");
        assert!(html.contains("class=\"alert alert-warning hidden\""));
        assert!(html.contains(
            "<i class=\"bi bi-info-circle quarto-announcement-icon\" aria-hidden=\"true\"></i>\
             <div class=\"quarto-announcement-content\">"
        ));
        assert!(!html.contains("<button"));
    }

    #[test]
    fn remember_false_adds_data_attribute() {
        let mut a = announcement(s("Hi"));
        a.remember_dismissal = false;
        let html = announcement_to_html(&a, "Close");
        assert!(html.contains(
            "data-announcement-id=\"abc123\" data-announcement-remember=\"false\" class="
        ));
    }

    #[test]
    fn plain_string_content_is_escaped_and_label_is_escaped() {
        let html = announcement_to_html(&announcement(s("A <b> & C")), "Say \"bye\"");
        assert!(html.contains(">A &lt;b&gt; &amp; C</div>"));
        assert!(html.contains("aria-label=\"Say &quot;bye&quot;\""));
    }

    #[test]
    fn inline_markdown_renders_inline() {
        let inlines = vec![
            str_inline("Not "),
            Inline::Strong(Strong {
                content: vec![str_inline("reviewed")],
                source_info: SourceInfo::for_test(),
            }),
        ];
        let cv = ConfigValue::new_inlines(inlines, SourceInfo::for_test());
        let html = announcement_to_html(&announcement(cv), "Close");
        assert!(html.contains(
            "<div class=\"quarto-announcement-content\">Not <strong>reviewed</strong></div>"
        ));
    }

    #[test]
    fn blocks_render_one_paragraph_each() {
        let para = |t: &str| {
            Block::Paragraph(Paragraph {
                content: vec![str_inline(t)],
                source_info: SourceInfo::for_test(),
            })
        };
        let cv = ConfigValue {
            value: ConfigValueKind::PandocBlocks(vec![para("One"), para("Two")]),
            source_info: SourceInfo::for_test(),
            merge_op: Default::default(),
        };
        let html = announcement_to_html(&announcement(cv), "Close");
        assert!(
            html.contains("<div class=\"quarto-announcement-content\"><p>One</p><p>Two</p></div>")
        );
    }
}

/// Every `<nav>` landmark carries a distinct, localized accessible
/// name, and only the in-page TOC is a `doc-toc` (bd-erecx4j8,
/// bd-eczdzfqo, GH #1297). Expected markup is Quarto 1's
/// (`nav-before-body.ejs`, `sidebar.ejs`, `nav-after-body-postamble.ejs`,
/// `website-navigation.ts` `makeBreadCrumbs`).
#[cfg(test)]
mod landmark_tests {
    use super::*;
    use crate::page_nav::PageNavigation;

    fn s(x: &str) -> ConfigValue {
        ConfigValue::new_string(x, SourceInfo::for_test())
    }

    /// The opening `<nav …>` tag of `html`.
    fn nav_open_tag(html: &str) -> &str {
        let start = html.find("<nav").expect("a <nav> element");
        let end = start + html[start..].find('>').expect("tag end");
        &html[start..=end]
    }

    fn french() -> LandmarkLabels {
        LandmarkLabels {
            site: "Site web".to_string(),
            section: "Section".to_string(),
            toolbar: "Barre d'outils".to_string(),
            page: "Page".to_string(),
            breadcrumbs: "Fil d'Ariane".to_string(),
        }
    }

    #[test]
    fn default_labels_are_the_english_catalog() {
        let l = LandmarkLabels::default();
        assert_eq!(
            (
                l.site.as_str(),
                l.section.as_str(),
                l.toolbar.as_str(),
                l.page.as_str(),
                l.breadcrumbs.as_str()
            ),
            ("Site", "Section", "Toolbar", "Page", "Breadcrumbs")
        );
    }

    #[test]
    fn navbar_is_named_site_by_default() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("My Site")),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            nav_open_tag(&html).contains(" aria-label=\"Site\""),
            "got: {}",
            nav_open_tag(&html)
        );
    }

    #[test]
    fn navbar_landmark_label_is_localized_and_escaped() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("My Site")),
            landmark_label: Some("Site \"web\"".to_string()),
            ..Navbar::with_defaults()
        };
        let html = navbar_to_html(&navbar, None, "./");
        assert!(
            nav_open_tag(&html).contains(" aria-label=\"Site &quot;web&quot;\""),
            "got: {}",
            nav_open_tag(&html)
        );
    }

    #[test]
    fn secondary_nav_is_named_toolbar() {
        let html = secondary_nav_to_html(
            SecondaryNavContent::Breadcrumbs("<nav></nav>"),
            "Toggle sidebar navigation",
            None,
            "Barre d'outils",
        );
        assert_eq!(
            nav_open_tag(&html),
            "<nav class=\"quarto-secondary-nav\" aria-label=\"Barre d&#x27;outils\">"
        );
    }

    #[test]
    fn breadcrumbs_are_named_breadcrumbs() {
        let html = breadcrumbs_to_html(&[], &[], &french().breadcrumbs);
        assert_eq!(
            nav_open_tag(&html),
            "<nav class=\"quarto-page-breadcrumbs\" aria-label=\"Fil d&#x27;Ariane\">"
        );
    }

    #[test]
    fn page_navigation_is_named_page() {
        let html = page_navigation_to_html(&PageNavigation::default(), "Seite \"x\"");
        assert_eq!(
            nav_open_tag(&html),
            "<nav class=\"page-navigation\" aria-label=\"Seite &quot;x&quot;\">"
        );
    }

    fn sidebar_html(has_navbar: bool, labels: &LandmarkLabels) -> String {
        sidebar_to_html_with_options(
            &Sidebar::with_defaults(),
            &SidebarRenderOptions {
                home_url: "./",
                appended_html: None,
                has_navbar,
                search: None,
                toggle_section_label: DEFAULT_TOGGLE_SECTION_LABEL,
                landmark_labels: labels,
            },
        )
    }

    /// The sidebar is the site navigation when there is no navbar, and
    /// one section of the site when there is (Q1 `sidebar.ejs:1`).
    #[test]
    fn sidebar_label_follows_navbar_presence() {
        let labels = LandmarkLabels::default();
        let with = sidebar_html(true, &labels);
        let without = sidebar_html(false, &labels);
        assert!(
            nav_open_tag(&with).contains(" aria-label=\"Section\""),
            "with navbar: {}",
            nav_open_tag(&with)
        );
        assert!(
            nav_open_tag(&without).contains(" aria-label=\"Site\""),
            "without navbar: {}",
            nav_open_tag(&without)
        );
        let fr = french();
        assert!(nav_open_tag(&sidebar_html(false, &fr)).contains(" aria-label=\"Site web\""));
    }

    /// The sidebar is site navigation, not a table of contents. Only
    /// `nav#TOC` may carry `role="doc-toc"` (bd-eczdzfqo).
    #[test]
    fn sidebar_is_not_a_doc_toc() {
        for has_navbar in [true, false] {
            let html = sidebar_html(has_navbar, &LandmarkLabels::default());
            assert!(
                !nav_open_tag(&html).contains("role="),
                "sidebar must carry no ARIA role; got: {}",
                nav_open_tag(&html)
            );
        }
    }
}
