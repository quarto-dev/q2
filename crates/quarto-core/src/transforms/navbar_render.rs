/*
 * navbar_render.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! HTML rendering transform for the navbar.
//!
//! Reads the resolved structure from `navigation.navbar` (populated by
//! [`NavbarGenerateTransform`](super::NavbarGenerateTransform) or a user
//! override), rewrites `.qmd` hrefs to output hrefs via the
//! [`ProjectIndex`](crate::project::index::ProjectIndex), and emits
//! HTML via [`quarto_navigation::render_html::navbar_to_html`]. The
//! result lands at `rendered.navigation.navbar` for the template.
//!
//! The **brand fallback chain** (Phase 3 Decision 6) is applied here:
//! `navbar.title → website.title → document.title`. See
//! `brand_title_fallback` below.
//!
//! ## Skip conditions
//!
//! - `navbar: false` (affirmative disable).
//! - `rendered.navigation.navbar` already populated — user pre-rendered HTML.
//! - `navigation.navbar` absent — nothing to render.

use quarto_error_reporting::DiagnosticMessage;
use quarto_navigation::{Navbar, NavbarTitle, NavigationItem, render_html::navbar_to_html};
use quarto_pandoc_types::config_value::ConfigValue;
use quarto_pandoc_types::pandoc::Pandoc;
use quarto_source_map::{By, SourceInfo};

use crate::Result;
use crate::project::index::ProjectIndex;
use crate::render::RenderContext;
use crate::resource_resolver::ResourceResolverContext;
use crate::transform::{AstTransform, TransformPhase};
use crate::transforms::is_feature_disabled;
use crate::transforms::navigation_href::{
    NavSurface, resolve_href_for_html, resolve_root_relative_resource_href,
};

pub struct NavbarRenderTransform;

impl NavbarRenderTransform {
    pub fn new() -> Self {
        Self
    }
}

impl Default for NavbarRenderTransform {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait(?Send)]
impl AstTransform for NavbarRenderTransform {
    fn name(&self) -> &str {
        "navbar-render"
    }

    fn phase(&self) -> TransformPhase {
        TransformPhase::Navigation
    }

    async fn transform(&self, ast: &mut Pandoc, ctx: &mut RenderContext) -> Result<()> {
        if is_feature_disabled(&ast.meta, "navbar") {
            return Ok(());
        }

        if ast
            .meta
            .contains_path(&["rendered", "navigation", "navbar"])
        {
            return Ok(());
        }

        let Some(navbar_cv) = ast.meta.get_path(&["navigation", "navbar"]) else {
            return Ok(());
        };

        let mut navbar = Navbar::from_config_value(navbar_cv);

        // Rewrite .qmd → .html hrefs (including inside dropdown menus
        // and the brand's logo-href) when a ProjectIndex is attached.
        // Borrow diagnostics out of ctx so the helper can push without
        // a borrow cycle.
        let mut local_diags = std::mem::take(&mut ctx.diagnostics);
        rewrite_navigation_item_hrefs(
            &mut navbar.left,
            ctx.resource_resolver.as_ref(),
            ctx.project_index.as_deref(),
            &mut local_diags,
        );
        rewrite_navigation_item_hrefs(
            &mut navbar.right,
            ctx.resource_resolver.as_ref(),
            ctx.project_index.as_deref(),
            &mut local_diags,
        );
        // Tool links (`navbar.tools`, a book's repository, download and
        // share tools) resolve like any navbar link: a root-relative
        // download (`/Book.epub`) becomes page-relative, and an external
        // or share link passes through.
        for tool in navbar.tools.iter_mut() {
            for link in
                std::iter::once(&mut tool.href).chain(tool.menu.iter_mut().map(|m| &mut m.href))
            {
                if let Some(href) = link.as_mut() {
                    *href = resolve_href_for_html(
                        href,
                        ctx.resource_resolver.as_ref(),
                        ctx.project_index.as_deref(),
                        NavSurface::Navbar,
                        None,
                        &mut local_diags,
                    );
                }
            }
        }
        // Brand `logo-href` (bd-jgeu) — same treatment as ordinary
        // nav items so user-supplied .qmd / project-relative paths
        // resolve and relativize. Pass the source location through
        // for Q-13-2 diagnostics (bd-qor9a).
        if let Some(href) = navbar.logo_href.as_mut() {
            let location = Some(navbar.logo_href_source.clone());
            *href = resolve_href_for_html(
                href,
                ctx.resource_resolver.as_ref(),
                ctx.project_index.as_deref(),
                NavSurface::Navbar,
                location,
                &mut local_diags,
            );
        }
        // Brand `logo` (Case A of
        // bd-root-relative-paths-design-fc5pvkcv): a config-declared
        // static asset — project-root-relative after the generate
        // transform — relativized per page so it resolves at every
        // depth. Not an index lookup: the logo is a file, not a doc.
        if let Some(logo) = navbar.logo.as_mut() {
            for variant in [&mut logo.light, &mut logo.dark] {
                variant.path = resolve_root_relative_resource_href(
                    &variant.path,
                    ctx.resource_resolver.as_ref(),
                );
            }
        }
        // Navbar title markdown (Case C): Link/Image targets inside
        // the title's parsed markdown resolve like footer text
        // regions (inlines and `!md` blocks alike).
        if let NavbarTitle::Text(cv) = &mut navbar.title {
            crate::transforms::navigation_href::rewrite_config_text(
                cv,
                ctx.resource_resolver.as_ref(),
                ctx.project_index.as_deref(),
                &NavSurface::Navbar,
                &mut local_diags,
            );
        }
        ctx.diagnostics = local_diags;

        let fallback = brand_title_fallback(&ast.meta);
        // Page-relative URL of the site root directory; brand falls
        // back to this when no logo-href is set. Without a resolver
        // (single-doc / out-of-band) fall back to `./`.
        let home_url = ctx
            .resource_resolver
            .as_ref()
            .map_or_else(|| "./".to_string(), |r| r.page_url_for_site_root_dir());
        navbar.landmark_label = Some(crate::language::landmark_labels(&ast.meta).site);
        let html = navbar_to_html(&navbar, fallback.as_ref(), &home_url);

        ast.meta.insert_path(
            &["rendered", "navigation", "navbar"],
            ConfigValue::new_string(&html, SourceInfo::generated(By::programmatic_config())),
        );

        Ok(())
    }
}

/// Walk navbar items (including dropdown `menu` children), rewriting
/// each `href` from source-path to output-href via the shared
/// resolver. Items without an `href` (pure dropdowns) are skipped for
/// the lookup but still descended. The `resolver` arg makes the
/// emitted URLs page-relative (bd-swpy).
fn rewrite_navigation_item_hrefs(
    items: &mut [NavigationItem],
    resolver: Option<&ResourceResolverContext>,
    index: Option<&ProjectIndex>,
    diagnostics: &mut Vec<DiagnosticMessage>,
) {
    for item in items.iter_mut() {
        if let Some(href) = item.href.as_mut() {
            // bd-qor9a — pass the item's SourceInfo through so any
            // Q-13-2 diagnostic points back at the YAML scalar.
            let location = Some(item.href_source.clone());
            *href = resolve_href_for_html(
                href,
                resolver,
                index,
                NavSurface::Navbar,
                location,
                diagnostics,
            );
        }
        // An item's parsed-markdown `text:` carries Link/Image targets
        // that resolve like the navbar title's
        // (bd-page-footer-image-items-stmpikgo, defect 2).
        crate::transforms::navigation_href::rewrite_item_text(
            item,
            resolver,
            index,
            &NavSurface::Navbar,
            diagnostics,
        );
        if !item.menu.is_empty() {
            rewrite_navigation_item_hrefs(&mut item.menu, resolver, index, diagnostics);
        }
    }
}

/// Brand-title fallback chain, Phase 3 Decision 6:
/// `navbar.title (handled in navbar_to_html) → website.title → document.title`.
///
/// This helper produces the string the renderer uses when
/// `navbar.title == NavbarTitle::Default` — reading site-scoped
/// `website.title` first, then falling back to the document's own
/// `title`. `None` means the renderer has nothing to fall back to
/// (brand anchor will be suppressed if no logo either).
fn brand_title_fallback(meta: &ConfigValue) -> Option<ConfigValue> {
    if let Some(site_title) = meta.get_path(&["website", "title"])
        && is_renderable_title(site_title)
    {
        return Some(site_title.clone());
    }
    meta.get("title")
        .filter(|v| is_renderable_title(v))
        .cloned()
}

/// A title value the brand renderer can meaningfully display: textual
/// scalars and Pandoc content. Booleans etc. (`title: false`) fall
/// through to the next fallback, matching the previous
/// `as_plain_text()`-based gating.
fn is_renderable_title(value: &ConfigValue) -> bool {
    value.as_plain_text().is_some()
        || matches!(
            value.value,
            quarto_pandoc_types::config_value::ConfigValueKind::PandocBlocks(_)
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_profile::DocumentProfile;
    use crate::format::Format;
    use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
    use crate::render::BinaryDependencies;
    use quarto_navigation::{Navbar, NavbarTitle};
    use quarto_pandoc_types::ConfigMapEntry;
    use quarto_pandoc_types::config_value::ConfigValue;
    use quarto_source_map::SourceInfo;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn make_test_project() -> ProjectContext {
        ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![DocumentInfo::from_path("/project/doc.qmd")],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        }
    }

    fn config_map(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        let map_entries: Vec<ConfigMapEntry> = entries
            .into_iter()
            .map(|(k, v)| ConfigMapEntry {
                key: k.to_string(),
                key_source: SourceInfo::for_test(),
                value: v,
            })
            .collect();
        ConfigValue::new_map(map_entries, SourceInfo::for_test())
    }

    fn s(x: &str) -> ConfigValue {
        ConfigValue::new_string(x, SourceInfo::for_test())
    }

    fn b(x: bool) -> ConfigValue {
        ConfigValue::new_bool(x, SourceInfo::for_test())
    }

    fn profile(source: &str, output_href: &str, title: &str) -> DocumentProfile {
        DocumentProfile {
            source_path: PathBuf::from(source),
            output_href: output_href.to_string(),
            format_id: "html".to_string(),
            title: Some(crate::document_profile::text(title)),
            ..DocumentProfile::default()
        }
    }

    async fn run(meta: ConfigValue) -> (ConfigValue, Vec<DiagnosticMessage>) {
        run_with(meta, None).await
    }

    async fn run_with(
        meta: ConfigValue,
        index: Option<Arc<ProjectIndex>>,
    ) -> (ConfigValue, Vec<DiagnosticMessage>) {
        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        if let Some(idx) = index {
            ctx = ctx.with_project_index(idx);
        }
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        (ast.meta, ctx.diagnostics)
    }

    // --- Existing Phase 2 tests -----------------------------------

    #[tokio::test]
    async fn skips_when_navigation_navbar_missing() {
        let (out, _) = run(ConfigValue::default()).await;
        assert!(!out.contains_path(&["rendered", "navigation", "navbar"]));
    }

    #[tokio::test]
    async fn skips_when_navbar_false() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Ignored")),
            ..Navbar::with_defaults()
        };
        let mut meta = config_map(vec![("navbar", b(false))]);
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let (out, _) = run(meta).await;
        assert!(!out.contains_path(&["rendered", "navigation", "navbar"]));
    }

    #[tokio::test]
    async fn skips_when_prerendered() {
        let mut meta = ConfigValue::default();
        meta.insert_path(
            &["navigation", "navbar"],
            Navbar::with_defaults().to_config_value(),
        );
        meta.insert_path(
            &["rendered", "navigation", "navbar"],
            s("<nav>User-provided</nav>"),
        );
        let (out, _) = run(meta).await;
        let rendered = out.get_path(&["rendered", "navigation", "navbar"]).unwrap();
        assert_eq!(
            rendered.as_plain_text().as_deref(),
            Some("<nav>User-provided</nav>")
        );
    }

    #[tokio::test]
    async fn renders_navbar_html() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("My Site")),
            background: Some("primary".to_string()),
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let (out, _) = run(meta).await;
        let rendered = out.get_path(&["rendered", "navigation", "navbar"]).unwrap();
        let html = rendered.as_plain_text().unwrap();
        assert!(html.contains("<nav class=\"navbar navbar-expand-lg bg-primary\""));
        assert!(html.contains("My Site"));
    }

    #[tokio::test]
    async fn falls_back_to_document_title() {
        let mut meta = config_map(vec![("title", s("Doc Title"))]);
        meta.insert_path(
            &["navigation", "navbar"],
            Navbar::with_defaults().to_config_value(),
        );
        let (out, _) = run(meta).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("Doc Title"));
    }

    /// A `ConfigValue` holding parsed markdown inlines — the shape
    /// item `text:` takes after `ConfigMarkdownTransform`.
    fn inlines_cv(inlines: Vec<quarto_pandoc_types::inline::Inline>) -> ConfigValue {
        ConfigValue {
            value: quarto_pandoc_types::config_value::ConfigValueKind::PandocInlines(inlines),
            source_info: SourceInfo::for_test(),
            merge_op: Default::default(),
        }
    }

    fn nav_image(url: &str, alt: &str) -> quarto_pandoc_types::inline::Inline {
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        use quarto_pandoc_types::inline::{Image, Inline, Str};
        Inline::Image(Box::new(Image {
            attr: Default::default(),
            content: vec![Inline::Str(Str {
                text: alt.to_string(),
                source_info: SourceInfo::for_test(),
            })],
            target: (url.to_string(), String::new()),
            source_info: SourceInfo::for_test(),
            attr_source: AttrSourceInfo::empty(),
            target_source: TargetSourceInfo::empty(),
        }))
    }

    fn nav_link(url: &str, text: &str) -> quarto_pandoc_types::inline::Inline {
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        use quarto_pandoc_types::inline::{Inline, Link, Str};
        Inline::Link(Box::new(Link {
            attr: Default::default(),
            content: vec![Inline::Str(Str {
                text: text.to_string(),
                source_info: SourceInfo::for_test(),
            })],
            target: (url.to_string(), String::new()),
            source_info: SourceInfo::for_test(),
            attr_source: AttrSourceInfo::empty(),
            target_source: TargetSourceInfo::empty(),
        }))
    }

    /// Like `run_with`, but wires a website resolver pinned at a
    /// depth-1 page (`docs/api.html`) so page-relative resolution is
    /// observable.
    async fn run_at_depth(
        meta: ConfigValue,
        index: Option<Arc<ProjectIndex>>,
    ) -> (ConfigValue, Vec<DiagnosticMessage>) {
        use crate::resource_resolver::ResourceResolverContext;
        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/docs/api.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let resolver = ResourceResolverContext::website(
            "/project/_site",
            "/project/_site/docs/api.html",
            "site_libs",
            "api",
        );
        let mut ctx =
            RenderContext::new(&project, &doc, &format, &binaries).with_resource_resolver(resolver);
        if let Some(idx) = index {
            ctx = ctx.with_project_index(idx);
        }
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        (ast.meta, ctx.diagnostics)
    }

    /// Defect 2 of bd-page-footer-image-items-stmpikgo, navbar
    /// edition: a navbar item's `text:` markdown resolves like the
    /// navbar title's — Image targets relativize per page, `.qmd`
    /// links resolve through the index. Covers a top-level item and a
    /// dropdown `menu` child (rendered by the navbar, unlike footer
    /// menus).
    #[tokio::test]
    async fn navbar_render_item_text_inlines_resolve_at_depth() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                text: Some(inlines_cv(vec![
                    nav_image("/images/x.svg", "logo"),
                    nav_link("docs.qmd", "docs"),
                ])),
                menu: vec![NavigationItem {
                    text: Some(inlines_cv(vec![nav_image("images/y.svg", "nested")])),
                    ..NavigationItem::default()
                }],
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![profile(
            "docs.qmd",
            "docs.html",
            "Docs",
        )]));
        let (out, diags) = run_at_depth(meta, Some(index)).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(
            html.contains("src=\"../images/x.svg\""),
            "item-text image must relativize from the depth-1 page; got: {}",
            html
        );
        assert!(
            html.contains("href=\"../docs.html\""),
            "item-text .qmd link must resolve through the index; got: {}",
            html
        );
        assert!(
            html.contains("src=\"../images/y.svg\""),
            "menu-child item-text image must resolve too; got: {}",
            html
        );
        assert!(diags.is_empty(), "got diagnostics: {:?}", diags);
    }

    // --- Phase 3 href rewriting -----------------------------------

    /// Phase 3 test 28 — a leaf item `about.qmd` is rewritten to
    /// `about.html` in the rendered HTML.
    #[tokio::test]
    async fn navbar_render_rewrites_qmd_hrefs_to_output_href() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                href: Some("about.qmd".to_string()),
                text: Some(s("About")),
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![profile(
            "about.qmd",
            "about.html",
            "About",
        )]));
        let (out, diags) = run_with(meta, Some(index)).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("href=\"about.html\""), "html: {}", html);
        assert!(!html.contains("href=\"about.qmd\""));
        assert!(diags.is_empty());
    }

    /// Phase 3 test 29 — dropdown menu items get the same rewrite.
    #[tokio::test]
    async fn navbar_render_rewrites_dropdown_hrefs() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                text: Some(s("Docs")),
                menu: vec![NavigationItem {
                    href: Some("guide.qmd".to_string()),
                    text: Some(s("Guide")),
                    ..NavigationItem::default()
                }],
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![profile(
            "guide.qmd",
            "guide.html",
            "Guide",
        )]));
        let (out, _) = run_with(meta, Some(index)).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("href=\"guide.html\""), "html: {}", html);
    }

    /// Phase 3 test 30 — external URLs pass through the rewriter.
    #[tokio::test]
    async fn navbar_render_passes_external_urls_through() {
        let navbar = Navbar {
            right: vec![NavigationItem {
                icon: Some("github".to_string()),
                href: Some("https://github.com/foo".to_string()),
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![]));
        let (out, diags) = run_with(meta, Some(index)).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("href=\"https://github.com/foo\""));
        assert!(diags.is_empty());
    }

    /// Phase 3 test 31 — an unknown .qmd reference emits a structured
    /// Q-13-2 warning (bd-8d6rk migration).
    #[tokio::test]
    async fn navbar_render_emits_diagnostic_for_unknown_qmd() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                href: Some("missing.qmd".to_string()),
                text: Some(s("Missing")),
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![]));
        let (_, diags) = run_with(meta, Some(index)).await;
        assert_eq!(diags.len(), 1);
        let d = &diags[0];
        assert_eq!(d.code.as_deref(), Some("Q-13-2"));
        assert!(d.title.starts_with("Navbar"), "got title: {:?}", d.title);
        assert!(
            d.problem
                .as_ref()
                .is_some_and(|p| p.as_str().contains("missing.qmd")),
            "Q-13-2 problem must mention missing.qmd; got {:?}",
            d.problem
        );
    }

    /// Phase 3 test 32 — after rewriting, the `active` class is
    /// preserved on the rewritten link. The `active` bit survives
    /// ConfigValue roundtrip (NavigationItem roundtrips it) and the
    /// rewriter doesn't touch it.
    #[tokio::test]
    async fn navbar_render_preserves_active_class_on_rewritten_href() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                href: Some("about.qmd".to_string()),
                text: Some(s("About")),
                active: true,
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![profile(
            "about.qmd",
            "about.html",
            "About",
        )]));
        let (out, _) = run_with(meta, Some(index)).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("href=\"about.html\""));
        assert!(
            html.contains("class=\"nav-link active\""),
            "expected nav-link active after rewrite; got: {}",
            html
        );
    }

    // --- Phase 3 brand fallback chain -----------------------------

    /// Phase 3 test 33 — with a default navbar title and
    /// `website.title` set, the brand anchor uses the site title.
    #[tokio::test]
    async fn navbar_render_brand_uses_website_title_fallback() {
        let mut meta = ConfigValue::default();
        meta.insert_path(&["website", "title"], s("My Site"));
        meta.insert_path(
            &["navigation", "navbar"],
            Navbar::with_defaults().to_config_value(),
        );
        let (out, _) = run(meta).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("My Site"), "got: {}", html);
    }

    /// Phase 3 test 34 — explicit navbar title wins over site title.
    #[tokio::test]
    async fn navbar_render_brand_prefers_navbar_title_over_website_title() {
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Explicit Navbar Title")),
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["website", "title"], s("Site Title"));
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let (out, _) = run(meta).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("Explicit Navbar Title"));
        assert!(!html.contains("Site Title"));
    }

    /// Phase 3 test 35 — no `website.title`, default navbar title,
    /// top-level `title: ...` → brand uses the document's title. This
    /// is the single-doc behavior preserved from Phase 2.
    #[tokio::test]
    async fn navbar_render_brand_falls_back_to_document_title_when_no_website_title() {
        let mut meta = config_map(vec![("title", s("Doc Title"))]);
        meta.insert_path(
            &["navigation", "navbar"],
            Navbar::with_defaults().to_config_value(),
        );
        let (out, _) = run(meta).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("Doc Title"));
    }

    /// Phase 3 test 36 — standalone render (no ProjectIndex). A
    /// .qmd navbar href is emitted verbatim; no rewrite, no
    /// diagnostic. This is the revealjs/single-doc UX story.
    #[tokio::test]
    async fn navbar_render_no_index_passes_hrefs_through_unchanged() {
        let navbar = Navbar {
            left: vec![NavigationItem {
                href: Some("about.qmd".to_string()),
                text: Some(s("About")),
                ..NavigationItem::default()
            }],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let (out, diags) = run(meta).await;
        let html = out
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(html.contains("href=\"about.qmd\""), "got: {}", html);
        assert!(diags.is_empty(), "no diagnostic without index");
    }

    /// bd-swpy regression — depth-1 page with resolver attached.
    /// Navbar hrefs (left, right, dropdown menu items) must
    /// relativize to the current page. Without the fix, an `about.qmd`
    /// link from a page at `_site/tools/converter.html` rendered as
    /// `about.html` and 404'd.
    #[tokio::test]
    async fn navbar_render_relativizes_hrefs_via_resolver_at_depth_one() {
        use crate::resource_resolver::ResourceResolverContext;

        let navbar = Navbar {
            left: vec![
                NavigationItem {
                    href: Some("about.qmd".to_string()),
                    text: Some(s("About")),
                    ..NavigationItem::default()
                },
                NavigationItem {
                    text: Some(s("Tools")),
                    menu: vec![NavigationItem {
                        href: Some("tools/index.qmd".to_string()),
                        text: Some(s("Overview")),
                        ..NavigationItem::default()
                    }],
                    ..NavigationItem::default()
                },
            ],
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![
            profile("about.qmd", "about.html", "About"),
            profile("tools/index.qmd", "tools/index.html", "Tools"),
        ]));

        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/tools/converter.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let resolver = ResourceResolverContext::website(
            "/project/_site",
            "/project/_site/tools/converter.html",
            "site_libs",
            "converter",
        );
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries)
            .with_project_index(index)
            .with_resource_resolver(resolver);
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        let html = ast
            .meta
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        // Root-level target seen from depth-1 page → walk up one level.
        assert!(
            html.contains("href=\"../about.html\""),
            "expected ../about.html; got: {}",
            html
        );
        // Subdir target (sibling within the same dir) → just the leaf.
        assert!(
            html.contains("href=\"index.html\""),
            "expected index.html for sibling tools/index.qmd; got: {}",
            html
        );
        // Bare project-relative form must NOT appear.
        assert!(
            !html.contains("href=\"about.html\"") || html.contains("href=\"../about.html\""),
            "bare about.html should not be present without ../ prefix; got: {}",
            html
        );
    }

    /// bd-jgeu test 15 — when no `logo_href` is set, the brand
    /// anchor falls back to the page-relative URL of the site root
    /// directory. From a depth-1 page, this is `../`. Replaces the
    /// previous absolute `/` fallback (deployment-fragile).
    #[tokio::test]
    async fn navbar_render_brand_relativizes_home_link_at_depth_one() {
        use crate::resource_resolver::ResourceResolverContext;

        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());

        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/tools/converter.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let resolver = ResourceResolverContext::website(
            "/project/_site",
            "/project/_site/tools/converter.html",
            "site_libs",
            "converter",
        );
        let mut ctx =
            RenderContext::new(&project, &doc, &format, &binaries).with_resource_resolver(resolver);
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        let html = ast
            .meta
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(
            html.contains("<a class=\"navbar-brand\" href=\"../\">"),
            "brand should fall back to page-relative ../; got: {}",
            html
        );
        assert!(
            !html.contains("<a class=\"navbar-brand\" href=\"/\">"),
            "absolute / fallback must not appear; got: {}",
            html
        );
    }

    /// bd-jgeu test 16 — user-supplied `logo-href: about.qmd`
    /// gets the same .qmd → .html rewrite + page-relative URL
    /// treatment as ordinary nav items. From a depth-1 page,
    /// `about.qmd` resolves to `../about.html`.
    #[tokio::test]
    async fn navbar_render_brand_rewrites_user_logo_href_qmd() {
        use crate::resource_resolver::ResourceResolverContext;

        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            logo_href: Some("about.qmd".to_string()),
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let index = Arc::new(ProjectIndex::new(vec![profile(
            "about.qmd",
            "about.html",
            "About",
        )]));

        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/tools/converter.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let resolver = ResourceResolverContext::website(
            "/project/_site",
            "/project/_site/tools/converter.html",
            "site_libs",
            "converter",
        );
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries)
            .with_project_index(index)
            .with_resource_resolver(resolver);
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        let html = ast
            .meta
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(
            html.contains("<a class=\"navbar-brand\" href=\"../about.html\">"),
            "logo-href: about.qmd should resolve to ../about.html; got: {}",
            html
        );
        assert!(
            !html.contains("href=\"about.qmd\""),
            "raw .qmd href must not survive; got: {}",
            html
        );
    }

    /// bd-jgeu test 17 — external URLs in `logo-href` pass
    /// through unchanged.
    #[tokio::test]
    async fn navbar_render_brand_external_logo_href_passes_through() {
        use crate::resource_resolver::ResourceResolverContext;

        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            logo_href: Some("https://example.com/".to_string()),
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());

        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/tools/converter.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let resolver = ResourceResolverContext::website(
            "/project/_site",
            "/project/_site/tools/converter.html",
            "site_libs",
            "converter",
        );
        let mut ctx =
            RenderContext::new(&project, &doc, &format, &binaries).with_resource_resolver(resolver);
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        let html = ast
            .meta
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(
            html.contains("<a class=\"navbar-brand\" href=\"https://example.com/\">"),
            "external logo_href should pass through unchanged; got: {}",
            html
        );
    }

    // ---- Case A (bd-root-relative-paths-design-fc5pvkcv): brand logo ----

    async fn render_navbar_logo(logo: &str) -> String {
        use crate::resource_resolver::ResourceResolverContext;
        use quarto_navigation::{LogoVariant, NavbarLogo};
        use quarto_source_map::{By, SourceInfo};

        let variant = LogoVariant {
            path: logo.to_string(),
            alt: None,
            source: SourceInfo::generated(By::programmatic_config()),
        };
        let navbar = Navbar {
            title: NavbarTitle::Text(s("Site")),
            logo: Some(NavbarLogo {
                light: variant.clone(),
                dark: variant,
            }),
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/tools/converter.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let resolver = ResourceResolverContext::website(
            "/project/_site",
            "/project/_site/tools/converter.html",
            "site_libs",
            "converter",
        );
        let mut ctx =
            RenderContext::new(&project, &doc, &format, &binaries).with_resource_resolver(resolver);
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        ast.meta
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap()
    }

    /// The brand `logo` is a config-declared static asset —
    /// project-root-relative by convention, shared by pages at every
    /// depth — so it must relativize per page like `logo-href` does.
    /// From a depth-1 page, `images/logo.svg` emits as
    /// `../images/logo.svg`.
    #[tokio::test]
    async fn navbar_render_brand_logo_rebased_at_depth() {
        let html = render_navbar_logo("images/logo.svg").await;
        assert!(
            html.contains("<img src=\"../images/logo.svg\""),
            "logo must be page-relative from a depth-1 page; got: {}",
            html
        );
    }

    /// A leading `/` means the same thing (site-root-relative,
    /// decision 4) — identical output to the bare form.
    #[tokio::test]
    async fn navbar_render_brand_root_slash_logo_rebased_at_depth() {
        let html = render_navbar_logo("/images/logo.svg").await;
        assert!(
            html.contains("<img src=\"../images/logo.svg\""),
            "leading-/ logo must rebase identically; got: {}",
            html
        );
    }

    /// External logo URLs pass through unchanged.
    #[tokio::test]
    async fn navbar_render_brand_external_logo_passes_through() {
        let html = render_navbar_logo("https://cdn.example.com/logo.svg").await;
        assert!(
            html.contains("<img src=\"https://cdn.example.com/logo.svg\""),
            "external logo must pass through; got: {}",
            html
        );
    }

    /// Case C (bd-root-relative-paths-design-fc5pvkcv): a markdown
    /// image inside the navbar *title* — a config-declared
    /// PandocInlines region — resolves page-relative like footer text
    /// regions do.
    #[tokio::test]
    async fn navbar_render_title_image_resolves_page_relative() {
        use crate::resource_resolver::ResourceResolverContext;
        use quarto_pandoc_types::attr::{AttrSourceInfo, TargetSourceInfo};
        use quarto_pandoc_types::inline::{Image, Inline, Str};

        let title_cv = ConfigValue {
            value: quarto_pandoc_types::config_value::ConfigValueKind::PandocInlines(vec![
                Inline::Image(Box::new(Image {
                    attr: Default::default(),
                    content: vec![Inline::Str(Str {
                        text: "Brand".to_string(),
                        source_info: SourceInfo::for_test(),
                    })],
                    target: ("/images/brand.svg".to_string(), String::new()),
                    source_info: SourceInfo::for_test(),
                    attr_source: AttrSourceInfo::empty(),
                    target_source: TargetSourceInfo::empty(),
                })),
            ]),
            source_info: SourceInfo::for_test(),
            merge_op: Default::default(),
        };
        let navbar = Navbar {
            title: NavbarTitle::Text(title_cv),
            ..Navbar::with_defaults()
        };
        let mut meta = ConfigValue::default();
        meta.insert_path(&["navigation", "navbar"], navbar.to_config_value());
        let mut ast = Pandoc {
            meta,
            blocks: vec![],
        };
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/tools/converter.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let resolver = ResourceResolverContext::website(
            "/project/_site",
            "/project/_site/tools/converter.html",
            "site_libs",
            "converter",
        );
        let mut ctx =
            RenderContext::new(&project, &doc, &format, &binaries).with_resource_resolver(resolver);
        NavbarRenderTransform::new()
            .transform(&mut ast, &mut ctx)
            .await
            .unwrap();
        let html = ast
            .meta
            .get_path(&["rendered", "navigation", "navbar"])
            .unwrap()
            .as_plain_text()
            .unwrap();
        assert!(
            html.contains("<img src=\"../images/brand.svg\" alt=\"Brand\">"),
            "title image must resolve page-relative; got: {}",
            html
        );
    }
}
