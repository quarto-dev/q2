/*
 * revealjs/assemble.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Assemble the final standalone reveal.js HTML document.
 */

//! Assemble a standalone reveal.js HTML document from a rendered slide body.
//!
//! The body (already a sequence of `<section>` slides produced by
//! [`RevealSlidesTransform`] + the HTML writer) is wrapped in the reveal
//! scaffold (`.reveal > .slides`). reveal.js core CSS/JS and the configured
//! theme are **inlined** (via `include_str!` of the vendored
//! `resources/revealjs/` copy) so the output is a single self-contained file
//! and `q2` stays a single binary. The `Reveal.initialize({…})` config is
//! built from the merged metadata (`format.revealjs.*`, already flattened to
//! top level by `MetadataMergeStage`).
//!
//! Tier-1 scope: linked (non-inlined) assets, additional themes, and plugins
//! are later phases of the revealjs epic.

use std::borrow::Cow;

use quarto_pandoc_types::ConfigValue;

use crate::artifact::{Artifact, ArtifactScope, ArtifactStore};
use crate::template::LinkedResource;

/// Vendored reveal.js 6 assets (see `resources/revealjs/README.md`).
const REVEAL_RESET_CSS: &str = quarto_resources::REVEALJS_RESET_CSS;
const REVEAL_CSS: &str = quarto_resources::REVEALJS_REVEAL_CSS;
const REVEAL_JS: &str = quarto_resources::REVEALJS_REVEAL_JS;
const THEME_WHITE_CSS: &str = quarto_resources::REVEALJS_THEME_WHITE_CSS;
/// Quarto's reveal layer (columns, …) — shared with the preview, which imports
/// the same file. Keep render/preview in sync by editing only the one file.
const QUARTO_REVEAL_CSS: &str = quarto_resources::REVEALJS_QUARTO_REVEAL_CSS;
/// Quarto 1's line-highlight reveal plugin (`code-line-numbers="1,3"` and
/// stepped `"|1|2-3"`), vendored unchanged; see `resources/revealjs/README.md`.
const LINE_HIGHLIGHT_JS: &str = quarto_resources::REVEALJS_PLUGINS_LINE_HIGHLIGHT_LINE_HIGHLIGHT_JS;
const CODE_ANNOTATIONS_JS: &str = quarto_resources::JS_CODE_ANNOTATIONS_CODE_ANNOTATIONS_JS;
const LINE_HIGHLIGHT_CSS: &str =
    quarto_resources::REVEALJS_PLUGINS_LINE_HIGHLIGHT_LINE_HIGHLIGHT_CSS;

/// Default reveal theme when `theme:` is absent. The reveal theme *resolver*
/// (`crate::revealjs::theme`) defaults to this; `white` aliases to it.
pub const DEFAULT_THEME: &str = "default";

/// The vendored stock reveal theme CSS (`white.css`), used as the theme-slot
/// fallback when Quarto's reveal-theme SCSS compilation fails so a deck still
/// renders. Exposed so the `q2 preview` path can deliver the same fallback
/// through its `css:theme:` transport (see `CompileThemeCssStage`'s reveal
/// branch).
pub fn stock_reveal_theme_css() -> &'static str {
    THEME_WHITE_CSS
}

/// Kind of a vendored reveal asset (decides the `css:` / `js:` artifact key
/// prefix and the emitted tag).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevealAssetKind {
    Css,
    Js,
}

/// One vendored reveal asset to register as a **linkable** artifact
/// (bd-jij5gge2). The byte content is `include_str!`-embedded in the binary
/// (so `q2` stays a single binary); the artifact machinery extracts it to the
/// shared lib dir (`site_libs/revealjs/…` once per website) and the scaffold
/// links it — instead of inlining ~700 KB into every deck.
pub struct RevealAsset {
    /// Artifact-key suffix. Numeric prefix encodes the **CSS cascade order**
    /// (`collect_artifact_urls` emits in sorted-key order): reset → reveal →
    /// theme → quarto overrides. Theme keys also carry the resolved theme name
    /// so different themes get distinct (deduped-per-theme) artifacts.
    pub key_suffix: String,
    /// Output filename under the `revealjs/` lib dir.
    pub filename: String,
    /// Asset content: `Borrowed` for the vendored static assets (reset, core
    /// reveal CSS/JS, quarto-reveal overrides); `Owned` for the theme slot when
    /// it carries a freshly-compiled Quarto reveal theme.
    pub content: Cow<'static, str>,
    /// MIME type for the artifact.
    pub content_type: &'static str,
    pub kind: RevealAssetKind,
}

/// The ordered set of vendored assets a deck needs, for the configured theme.
///
/// Consumed by `RevealAssetsStage`, which registers each as a `Project`-scoped
/// `Artifact` (key `css:revealjs:<suffix>` / `js:revealjs:<suffix>`, path
/// `revealjs/<filename>`) so they flow through the same `site_libs` flush +
/// dedup as `format: html`'s bootstrap/theme deps.
///
/// `compiled_theme_css` supplies the **theme slot** (`3-theme-<fingerprint>`):
/// `Some(css)` uses a freshly-compiled Quarto reveal theme (the normal path);
/// `None` falls back to the vendored stock reveal theme CSS — used if
/// reveal-theme compilation fails so a deck still renders.
///
/// The theme slot's key/filename carry a **content fingerprint** of the theme
/// CSS (like `format: html`'s `css:theme:<hash>`). This makes per-deck themes in
/// a website work correctly: identical themes dedup to one shared file; distinct
/// themes get distinct files and each deck links its own (collected per-document
/// from that deck's `StageContext.artifacts`). The `3-theme-` prefix keeps the
/// CSS cascade order (between `2-reveal` and `4-quarto-reveal`).
pub fn reveal_assets(compiled_theme_css: Option<&str>) -> Vec<RevealAsset> {
    let theme_content: Cow<'static, str> = match compiled_theme_css {
        Some(css) => Cow::Owned(css.to_string()),
        None => Cow::Borrowed(THEME_WHITE_CSS),
    };
    let fingerprint = crate::stage::stages::theme_fingerprint(&theme_content);
    #[allow(unused_mut)] // mutated only on native (clipboard assets); WASM leaves it as-is
    let mut assets = vec![
        RevealAsset {
            key_suffix: "1-reset".to_string(),
            filename: "reset.css".to_string(),
            content: Cow::Borrowed(REVEAL_RESET_CSS),
            content_type: "text/css",
            kind: RevealAssetKind::Css,
        },
        RevealAsset {
            key_suffix: "2-reveal".to_string(),
            filename: "reveal.css".to_string(),
            content: Cow::Borrowed(REVEAL_CSS),
            content_type: "text/css",
            kind: RevealAssetKind::Css,
        },
        RevealAsset {
            key_suffix: format!("3-theme-{fingerprint}"),
            filename: format!("theme-{fingerprint}.css"),
            content: theme_content,
            content_type: "text/css",
            kind: RevealAssetKind::Css,
        },
        RevealAsset {
            key_suffix: "4-quarto-reveal".to_string(),
            filename: "quarto-reveal.css".to_string(),
            content: Cow::Borrowed(QUARTO_REVEAL_CSS),
            content_type: "text/css",
            kind: RevealAssetKind::Css,
        },
        // After the quarto overrides, as in Quarto 1 (plugin stylesheets
        // load last).
        RevealAsset {
            key_suffix: "5-line-highlight".to_string(),
            filename: "line-highlight.css".to_string(),
            content: Cow::Borrowed(LINE_HIGHLIGHT_CSS),
            content_type: "text/css",
            kind: RevealAssetKind::Css,
        },
        // Defines `window.QuartoLineHighlight`; the init script passes it
        // to `Reveal.initialize` as a plugin. Script keys load in sorted
        // order, so this runs before `reveal`, which is fine: it only
        // defines the factory.
        RevealAsset {
            key_suffix: "line-highlight".to_string(),
            filename: "line-highlight.js".to_string(),
            content: Cow::Borrowed(LINE_HIGHLIGHT_JS),
            content_type: "application/javascript",
            kind: RevealAssetKind::Js,
        },
        // Code annotation runtime (click a number to highlight its
        // lines). Self-contained; without Bootstrap it shows `hover` /
        // `select` annotations as a list under the code.
        RevealAsset {
            key_suffix: "code-annotations".to_string(),
            filename: "code-annotations.js".to_string(),
            content: Cow::Borrowed(CODE_ANNOTATIONS_JS),
            content_type: "application/javascript",
            kind: RevealAssetKind::Js,
        },
        RevealAsset {
            key_suffix: "reveal".to_string(),
            filename: "reveal.js".to_string(),
            content: Cow::Borrowed(REVEAL_JS),
            content_type: "application/javascript",
            kind: RevealAssetKind::Js,
        },
    ];

    // Code-copy clipboard support (bd-lg6t6qfy). Native-only — copy is
    // functional in `q2 render` but inert in the WASM preview / hub-client
    // iframe (parity with plain-HTML preview, where clipboard-js is likewise
    // excluded from the WASM pipeline; an iframe-safe init is a follow-up).
    // Sorted keys load clipboard → code-copy-init before reveal core; the init
    // checks `window.ClipboardJS` (set by the library) and degrades gracefully
    // when `window.bootstrap` is absent (copy works, no tooltip — the icon
    // still flashes to the checkmark via copy-code.scss). UTF-8 conversion of
    // the embedded bytes is infallible for these vendored ASCII/JS sources.
    #[cfg(not(target_arch = "wasm32"))]
    {
        use crate::stage::stages::{CLIPBOARD_JS, CODE_COPY_INIT_JS};
        assets.push(RevealAsset {
            key_suffix: "clipboard".to_string(),
            filename: "clipboard.min.js".to_string(),
            content: Cow::Borrowed(
                std::str::from_utf8(CLIPBOARD_JS).expect("clipboard.min.js is valid UTF-8"),
            ),
            content_type: "application/javascript",
            kind: RevealAssetKind::Js,
        });
        assets.push(RevealAsset {
            key_suffix: "code-copy-init".to_string(),
            filename: "code-copy-init.js".to_string(),
            content: Cow::Borrowed(
                std::str::from_utf8(CODE_COPY_INIT_JS).expect("code-copy-init.js is valid UTF-8"),
            ),
            content_type: "application/javascript",
            kind: RevealAssetKind::Js,
        });
    }

    assets
}

/// Register the deck's vendored assets as `Project`-scoped artifacts so the
/// existing `site_libs` flush + dedup machinery shares one copy across all
/// decks on a website (bd-jij5gge2). Keys are `css:revealjs:<suffix>` /
/// `js:revealjs:<suffix>` (the `apply_template` reveal branch collects exactly
/// these); paths are `revealjs/<filename>` under the resolved lib dir.
///
/// Called from `CompileThemeCssStage`'s reveal branch — the pipeline point that
/// already establishes a document's CSS-framework artifacts (and where the
/// Bootstrap theme path is skipped for reveal).
///
/// `compiled_theme_css` is the freshly-compiled Quarto reveal theme for the
/// theme slot; pass `None` to fall back to the vendored stock theme CSS (see
/// [`reveal_assets`]).
pub fn register_reveal_assets(artifacts: &mut ArtifactStore, compiled_theme_css: Option<&str>) {
    for asset in reveal_assets(compiled_theme_css) {
        let prefix = match asset.kind {
            RevealAssetKind::Css => "css",
            RevealAssetKind::Js => "js",
        };
        let key = format!("{prefix}:revealjs:{}", asset.key_suffix);
        let path = std::path::PathBuf::from(format!("revealjs/{}", asset.filename));
        artifacts.store(
            key,
            Artifact::from_string(asset.content, asset.content_type)
                .with_path(path)
                .with_scope(ArtifactScope::Project),
        );
    }
}

/// Minimal HTML-text escape for the `<title>` element.
fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Build the `Reveal.initialize(...)` config object from merged metadata.
///
/// Maps Quarto/Pandoc option names to reveal.js config keys (camelCase) and
/// seeds Quarto 1's **opinionated default block** (`format-reveal.ts:343-361`),
/// which differs from reveal's own defaults in user-visible ways: no slide
/// transition, top-aligned slides (`center:false`), a 1050×700 deck with a 0.1
/// margin, linear navigation, edge controls, no controls tutorial. Each option
/// is overridable from front-matter (kebab-case keys, e.g. `controls-layout`).
fn reveal_config_json(meta: &ConfigValue) -> String {
    let mut map = serde_json::Map::new();

    fn bool_opt(meta: &ConfigValue, key: &str) -> Option<bool> {
        meta.get(key).and_then(|v| v.as_bool())
    }
    // YAML scalars in metadata are often parsed as `PandocInlines`, which
    // `as_str()` misses; `as_plain_text()` also extracts text from inlines.
    fn str_opt(meta: &ConfigValue, key: &str) -> Option<String> {
        meta.get(key).and_then(|v| v.as_plain_text())
    }
    // Lenient accessors (bd-yjsz6hdu): every scalar form a user can
    // write — unquoted numbers included; `as_f64_lenient` is what
    // handles an unquoted `margin: 0.2` (`Yaml::Real`), which the old
    // hand-rolled reader here missed.
    fn int_opt(meta: &ConfigValue, key: &str) -> Option<i64> {
        meta.get(key).and_then(|v| v.as_int_lenient())
    }
    fn float_opt(meta: &ConfigValue, key: &str) -> Option<f64> {
        meta.get(key).and_then(|v| v.as_f64_lenient())
    }

    // Booleans — Quarto-1 opinionated defaults. `center: false` top-aligns
    // slides (reveal's own default is true); the title slide is re-centered via
    // a per-slide `.center` class (see `build_title_slide`).
    for (key, reveal_key, default) in [
        ("controls", "controls", true),
        ("progress", "progress", true),
        ("center", "center", false),
        ("hash", "hash", true),
        ("history", "history", true),
        ("controls-tutorial", "controlsTutorial", false),
        ("hash-one-based-index", "hashOneBasedIndex", false),
        ("fragment-in-url", "fragmentInURL", false),
        ("pdf-separate-fragments", "pdfSeparateFragments", false),
    ] {
        let value = bool_opt(meta, key).unwrap_or(default);
        map.insert(reveal_key.to_string(), serde_json::Value::Bool(value));
    }

    // Strings — Quarto-1 opinionated defaults (no transition, edge controls).
    let navigation_mode = str_opt(meta, "navigation-mode").unwrap_or_else(|| "linear".to_string());
    for (key, reveal_key, default) in [
        ("transition", "transition", "none"),
        ("background-transition", "backgroundTransition", "none"),
        ("controls-layout", "controlsLayout", "edges"),
    ] {
        let value = str_opt(meta, key).unwrap_or_else(|| default.to_string());
        map.insert(reveal_key.to_string(), serde_json::Value::String(value));
    }
    map.insert(
        "navigationMode".to_string(),
        serde_json::Value::String(navigation_mode.clone()),
    );
    if let Some(speed) = str_opt(meta, "transition-speed") {
        map.insert(
            "transitionSpeed".to_string(),
            serde_json::Value::String(speed),
        );
    }

    // Deck dimensions + margin — Quarto-1 opinionated defaults (1050×700, 0.1).
    // width/height accept an int or a percentage string (e.g. "100%").
    for (key, reveal_key, default) in [("width", "width", 1050), ("height", "height", 700)] {
        let value = int_opt(meta, key).map(serde_json::Value::from).or_else(|| {
            str_opt(meta, key)
                .filter(|s| s.ends_with('%'))
                .map(serde_json::Value::String)
        });
        map.insert(
            reveal_key.to_string(),
            value.unwrap_or_else(|| serde_json::Value::from(default)),
        );
    }
    map.insert(
        "margin".to_string(),
        serde_json::Value::from(float_opt(meta, "margin").unwrap_or(0.1)),
    );

    // slide-number: Quarto 1 rewrites `true` → "c/t" (linear navigation) or
    // "h.v" (vertical), and passes a format string through. Default: off.
    if let Some(v) = meta.get("slide-number") {
        if let Some(b) = v.as_bool() {
            if b {
                let vertical = matches!(navigation_mode.as_str(), "default" | "grid");
                let fmt = if vertical { "h.v" } else { "c/t" };
                map.insert(
                    "slideNumber".to_string(),
                    serde_json::Value::String(fmt.to_string()),
                );
            } else {
                map.insert("slideNumber".to_string(), serde_json::Value::Bool(false));
            }
        } else if let Some(s) = v.as_plain_text() {
            map.insert("slideNumber".to_string(), serde_json::Value::String(s));
        }
    }

    serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .unwrap_or_else(|_| "{}".to_string())
}

/// Collect the deck-level footer + logo markup to place as **direct children of
/// `.reveal`** (outside `.slides`).
///
/// The markup is *pre-rendered* by [`RevealFooterLogoTransform`](super::RevealFooterLogoTransform)
/// into the `rendered.reveal.footer` / `rendered.reveal.logo` metadata slots
/// (footer routed through the format-agnostic `FooterGenerateTransform`; logo
/// from `logo:`). The scaffold only *places* it: footer/logo must be direct
/// children of `.reveal`, outside `.slides`, because reveal.js applies CSS
/// `transform` to `.slides`/`<section>`, under which a `position: fixed` element
/// resolves against the transformed ancestor rather than the viewport. Quarto 1
/// relocates the markup at runtime with its quarto-support reveal *plugin*;
/// Quarto 2 ships no plugin, so we place the single deck-level elements
/// statically here.
///
/// Returns `(markup, has_logo)`. `markup` is empty when neither slot is set;
/// `has_logo` drives the `.reveal.has-logo` class (slide-number repositioning).
fn footer_logo_html(meta: &ConfigValue) -> (String, bool) {
    let logo = meta
        .get_path(&["rendered", "reveal", "logo"])
        .and_then(|v| v.as_str());
    let footer = meta
        .get_path(&["rendered", "reveal", "footer"])
        .and_then(|v| v.as_str());

    // Logo first, then footer (matches Quarto 1's after-body order).
    let parts: Vec<&str> = [logo, footer].into_iter().flatten().collect();
    (parts.join("\n"), logo.is_some())
}

/// Assemble the reveal.js HTML document, **linking** its CSS/JS assets.
///
/// * `body` — the rendered slide sections (the inner HTML of `.slides`).
/// * `meta` — merged, format-flattened document metadata.
/// * `css` — the deck's stylesheets, already in cascade order, with
///   context-resolved hrefs (the caller collects them from the artifact store
///   via the resource resolver, so they are correct for single-doc / website /
///   preview).
/// * `head_scripts` — scripts loaded in `<head>`: those of the HTML
///   dependencies registered by filters, shortcodes and engines.
/// * `js_urls` — context-resolved `<script src>` URLs (reveal.js core, in load
///   order; loaded before the per-document `Reveal.initialize`).
///
/// The vendored bytes are **not** inlined — they live once in the shared lib
/// dir and are referenced here (bd-jij5gge2). Only `Reveal.initialize(config)`,
/// which is per-document, stays inline.
pub fn render_revealjs_document(
    body: &str,
    meta: &ConfigValue,
    css: &[LinkedResource],
    head_scripts: &[LinkedResource],
    js_urls: &[String],
) -> String {
    // `<title>` is `pagetitle` (plain text; `MetadataNormalizeTransform`
    // derives it from `title`, and in a website `WebsiteTitlePrefixTransform`
    // adds the site title), falling back to `title`, as Pandoc's reveal.js
    // template does.
    let title = meta
        .get("pagetitle")
        .and_then(|v| v.as_plain_text())
        .or_else(|| meta.get("title").and_then(|v| v.as_plain_text()))
        .unwrap_or_default();
    // Document language for `<html lang>`; previously hardcoded "en"
    // (bd-llhlzd7p). Falls back to "en" when unset, matching the html
    // template's default-less behavior for reveal (the scaffold always
    // emits the attribute).
    let lang = meta
        .get("lang")
        .and_then(|v| v.as_plain_text())
        .unwrap_or_else(|| "en".to_string());
    let lang = attr_escape(&lang);
    // Text direction (`dir: rtl`), written on `<html>` only when set, as
    // Quarto 1 and Pandoc's reveal.js template do (GH #1219).
    let dir_attr = meta
        .get("dir")
        .and_then(|v| v.as_plain_text())
        .map(|dir| format!(r#" dir="{}""#, attr_escape(&dir)))
        .unwrap_or_default();
    let config = reveal_config_json(meta);

    // Deck-level footer/logo live OUTSIDE `.slides` (see `footer_logo_html`).
    let (footer_logo, has_logo) = footer_logo_html(meta);
    let reveal_class = if has_logo {
        "reveal has-logo"
    } else {
        "reveal"
    };
    // Emit on its own line only when present, so an empty deck stays clean.
    let footer_logo_block = if footer_logo.is_empty() {
        String::new()
    } else {
        format!("\n{footer_logo}")
    };

    let links = css
        .iter()
        .map(|sheet| {
            format!(
                r#"<link rel="stylesheet" href="{}"{}>"#,
                attr_escape(&sheet.url),
                sheet.attribs_html()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    // Between the math block and the header includes, as in the HTML template.
    let head_scripts_block = head_scripts
        .iter()
        .map(|script| {
            format!(
                "\n<script src=\"{}\"{}></script>",
                attr_escape(&script.url),
                script.attribs_html()
            )
        })
        .collect::<String>();
    let scripts = js_urls
        .iter()
        .map(|url| format!(r#"<script src="{}"></script>"#, attr_escape(url)))
        .collect::<Vec<_>>()
        .join("\n");

    // Canonical include slots (bd-5m4ga0s1). The Bootstrap HTML
    // template consumes `rendered.includes.{header,before-body,after-body}`
    // via `$header-includes$` / `$include-before$` / `$include-after$`; the
    // reveal scaffold bypasses doctemplate, so wire the same slots in
    // here. This is what carries the authored `include-in-header` /
    // `include-before-body` / `include-after-body` keys, filters'
    // `quarto.doc.include_text`, and Finalization-transform injections
    // (mermaid CDN loader, attribution viewer) into reveal decks.
    // `before-body` goes right after `<body>`, outside `.reveal`, as in
    // Quarto 1 (GH #1753).
    let header_includes_block = includes_block(meta, "header");
    // Math engine (MathJax / KaTeX) config + loader markup, written to
    // `meta.math` by `MathJsStage` when the deck contains math. The HTML
    // templates print it through `$math$`; the scaffold bypasses them, so it
    // prints the slot itself. Placed after the stylesheets and before the
    // header includes, as in Quarto 1's reveal template.
    let math_block = meta
        .get("math")
        .and_then(|v| v.as_plain_text())
        .filter(|m| !m.is_empty())
        .map(|m| format!("\n{m}"))
        .unwrap_or_default();
    let before_body_block = includes_block(meta, "before-body");
    let after_body_block = includes_block(meta, "after-body");

    // The init call keeps the literal shape `Reveal.initialize({{…}})`:
    // Quarto Hub's printable-deck export rewrites it by string
    // (`revealPrintMode.ts`). The line-highlight plugin is therefore
    // registered beforehand; reveal queues `registerPlugin` calls made
    // before `initialize`.
    format!(
        r#"<!DOCTYPE html>
<html lang="{lang}"{dir_attr}>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{title}</title>
{links}{math_block}{head_scripts_block}{header_includes_block}
</head>
<body>{before_body_block}
<div class="{reveal_class}">
<div class="slides">
{body}
</div>{footer_logo_block}
</div>
{scripts}
<script>
if (window.QuartoLineHighlight) Reveal.registerPlugin(window.QuartoLineHighlight);
Reveal.initialize({config});
</script>{after_body_block}
</body>
</html>
"#,
        title = escape_html(&title),
        reveal_class = reveal_class,
        links = links,
        math_block = math_block,
        head_scripts_block = head_scripts_block,
        header_includes_block = header_includes_block,
        before_body_block = before_body_block,
        body = body,
        footer_logo_block = footer_logo_block,
        scripts = scripts,
        config = config,
        after_body_block = after_body_block,
    )
}

/// Join the `rendered.includes.<slot>` string entries into a block
/// ready for interpolation: empty string when the slot is absent or
/// empty, otherwise `\n`-prefixed so it lands on its own line without
/// leaving a blank one when unused (same shape as `footer_logo_block`).
fn includes_block(meta: &ConfigValue, slot: &str) -> String {
    let entries: Vec<&str> = meta
        .get_path(&["rendered", "includes", slot])
        .and_then(|v| v.as_array())
        .map(|items| items.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    if entries.is_empty() {
        String::new()
    } else {
        format!("\n{}", entries.join("\n"))
    }
}

/// Escape a string for use inside a double-quoted HTML attribute value.
fn attr_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
    use quarto_source_map::{By, SourceInfo};

    fn meta(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        ConfigValue::new_map(
            entries
                .into_iter()
                .map(|(k, v)| ConfigMapEntry {
                    key: k.to_string(),
                    key_source: SourceInfo::generated(By::revealjs()),
                    value: v,
                })
                .collect(),
            SourceInfo::generated(By::revealjs()),
        )
    }

    fn s(v: &str) -> ConfigValue {
        ConfigValue::new_string(v, SourceInfo::generated(By::revealjs()))
    }
    fn b(v: bool) -> ConfigValue {
        ConfigValue::new_bool(v, SourceInfo::generated(By::revealjs()))
    }

    // bd-yjsz6hdu: `margin: 0.2` in YAML arrives as
    // `Scalar(Yaml::Real("0.2"))` — which neither `as_int()` nor
    // `as_plain_text()` covers — so the value silently fell back to
    // the 0.1 default.
    #[test]
    fn margin_accepts_unquoted_float() {
        let real = ConfigValue::new_scalar(
            yaml_rust2::Yaml::Real("0.2".to_string()),
            SourceInfo::generated(By::revealjs()),
        );
        let m = meta(vec![("margin", real)]);
        let v: serde_json::Value = serde_json::from_str(&reveal_config_json(&m)).unwrap();
        assert_eq!(v["margin"], serde_json::json!(0.2));
    }

    // Guards: the integer and quoted-string forms worked before
    // bd-yjsz6hdu and must keep working after the accessor migration.
    #[test]
    fn margin_accepts_unquoted_integer_and_quoted_string() {
        let int = ConfigValue::new_scalar(
            yaml_rust2::Yaml::Integer(1),
            SourceInfo::generated(By::revealjs()),
        );
        let m = meta(vec![("margin", int)]);
        let v: serde_json::Value = serde_json::from_str(&reveal_config_json(&m)).unwrap();
        assert_eq!(v["margin"], serde_json::json!(1.0));

        let m = meta(vec![("margin", s("0.3"))]);
        let v: serde_json::Value = serde_json::from_str(&reveal_config_json(&m)).unwrap();
        assert_eq!(v["margin"], serde_json::json!(0.3));
    }

    #[test]
    fn config_defaults_match_quarto1() {
        let m = meta(vec![("title", s("T"))]);
        let cfg = reveal_config_json(&m);
        let v: serde_json::Value = serde_json::from_str(&cfg).unwrap();
        assert_eq!(v["controls"], serde_json::json!(true));
        assert_eq!(v["progress"], serde_json::json!(true));
        // Quarto 1 defaults center:false — body slides top-align vertically
        // (reveal's own default is true; the title slide is re-centered via a
        // per-slide `.center` class, see build_title_slide).
        assert_eq!(v["center"], serde_json::json!(false));
        assert_eq!(v["hash"], serde_json::json!(true));
        // Quarto 1's opinionated block: no transition, 1050x700 / margin 0.1,
        // linear navigation, edge controls, no controls tutorial.
        assert_eq!(v["transition"], serde_json::json!("none"));
        assert_eq!(v["backgroundTransition"], serde_json::json!("none"));
        assert_eq!(v["width"], serde_json::json!(1050));
        assert_eq!(v["height"], serde_json::json!(700));
        assert_eq!(v["margin"], serde_json::json!(0.1));
        assert_eq!(v["navigationMode"], serde_json::json!("linear"));
        assert_eq!(v["controlsLayout"], serde_json::json!("edges"));
        assert_eq!(v["controlsTutorial"], serde_json::json!(false));
        assert_eq!(v["history"], serde_json::json!(true));
        assert_eq!(v["fragmentInURL"], serde_json::json!(false));
        assert_eq!(v["pdfSeparateFragments"], serde_json::json!(false));
    }

    #[test]
    fn config_maps_quarto_keys_to_reveal_keys() {
        let m = meta(vec![("transition", s("fade")), ("slide-number", b(true))]);
        let cfg = reveal_config_json(&m);
        let compact: String = cfg.chars().filter(|c| !c.is_whitespace()).collect();
        // Front-matter overrides the opinionated default.
        assert!(compact.contains("\"transition\":\"fade\""));
        // slide-number: true → Quarto's "c/t" format (linear navigation default).
        assert!(compact.contains("\"slideNumber\":\"c/t\""));
    }

    #[test]
    fn config_slide_number_vertical_navigation_uses_h_dot_v() {
        let m = meta(vec![
            ("slide-number", b(true)),
            ("navigation-mode", s("grid")),
        ]);
        let cfg = reveal_config_json(&m);
        let compact: String = cfg.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(compact.contains("\"slideNumber\":\"h.v\""));
        assert!(compact.contains("\"navigationMode\":\"grid\""));
    }

    #[test]
    fn config_front_matter_overrides_opinionated_defaults() {
        let m = meta(vec![
            ("transition", s("slide")),
            ("controls-layout", s("bottom-right")),
            ("history", b(false)),
        ]);
        let cfg = reveal_config_json(&m);
        let v: serde_json::Value = serde_json::from_str(&cfg).unwrap();
        assert_eq!(v["transition"], serde_json::json!("slide"));
        assert_eq!(v["controlsLayout"], serde_json::json!("bottom-right"));
        assert_eq!(v["history"], serde_json::json!(false));
    }

    /// CSS/JS URLs as the stage + resolver would hand them to the
    /// assembler (already context-resolved, e.g. website `site_libs/…`).
    fn sample_css() -> Vec<LinkedResource> {
        vec![
            LinkedResource::plain("site_libs/revealjs/reset.css"),
            LinkedResource::plain("site_libs/revealjs/reveal.css"),
            LinkedResource::plain("site_libs/revealjs/theme-white.css"),
            LinkedResource::plain("site_libs/revealjs/quarto-reveal.css"),
        ]
    }
    fn sample_js() -> Vec<String> {
        vec!["site_libs/revealjs/reveal.js".to_string()]
    }

    /// Build a meta map carrying `rendered.includes.{header,after-body}`
    /// lists, the canonical include slots populated by
    /// `IncludeResolveStage` and appended to by Finalization transforms
    /// (mermaid-render, attribution-viewer, …).
    fn meta_with_includes(header: Vec<&str>, after_body: Vec<&str>) -> ConfigValue {
        let arr = |items: Vec<&str>| {
            ConfigValue::new_array(
                items.into_iter().map(s).collect(),
                SourceInfo::generated(By::revealjs()),
            )
        };
        meta(vec![
            ("title", s("T")),
            (
                "rendered",
                meta(vec![(
                    "includes",
                    meta(vec![
                        ("header", arr(header)),
                        ("after-body", arr(after_body)),
                    ]),
                )]),
            ),
        ])
    }

    /// `rendered.includes.header` entries land inside `<head>`,
    /// mirroring the Bootstrap HTML template's `$header-includes$`
    /// slot. Reveal decks previously dropped all includes (the
    /// scaffold bypasses the doctemplate path) — bd-5m4ga0s1 wires the
    /// two slots in.
    #[test]
    fn includes_header_lands_in_head() {
        let m = meta_with_includes(vec![r#"<meta name="probe" content="x">"#], vec![]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        let head_end = html.find("</head>").expect("scaffold has </head>");
        let pos = html
            .find(r#"<meta name="probe" content="x">"#)
            .expect("header include must be emitted");
        assert!(
            pos < head_end,
            "header include must appear inside <head>; found at {pos}, </head> at {head_end}"
        );
    }

    /// `rendered.includes.after-body` entries land after the
    /// `Reveal.initialize` script and before `</body>`, mirroring the
    /// HTML template's `$include-after$` slot. Order matters: an
    /// after-body script (e.g. the mermaid CDN loader) must not run
    /// before the deck scaffold exists.
    #[test]
    fn includes_after_body_lands_before_body_close() {
        let m = meta_with_includes(vec![], vec!["<script>window.__probe = 1;</script>"]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        let pos = html
            .find("<script>window.__probe = 1;</script>")
            .expect("after-body include must be emitted");
        let init_pos = html
            .find("Reveal.initialize")
            .expect("scaffold has Reveal.initialize");
        let body_end = html.find("</body>").expect("scaffold has </body>");
        assert!(
            init_pos < pos && pos < body_end,
            "after-body include must sit between Reveal.initialize ({init_pos}) and </body> ({body_end}); found at {pos}"
        );
    }

    /// Both slots at once: header and after-body each reach their own
    /// side of the document.
    #[test]
    fn includes_both_slots_render() {
        let m = meta_with_includes(
            vec![r#"<link rel="probe" href="p.css">"#],
            vec!["<script>1</script>"],
        );
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        let head_end = html.find("</head>").unwrap();
        assert!(html.find(r#"<link rel="probe" href="p.css">"#).unwrap() < head_end);
        assert!(html.find("<script>1</script>").unwrap() > head_end);
    }

    /// `rendered.includes.before-body` entries land right after `<body>`, in
    /// order and before the `.reveal` element, as in Quarto 1 (GH #1753).
    #[test]
    fn includes_before_body_lands_right_after_body_open() {
        let entries = ConfigValue::new_array(
            vec![s("<p>one</p>"), s("<p>two</p>")],
            SourceInfo::generated(By::revealjs()),
        );
        let m = meta(vec![(
            "rendered",
            meta(vec![("includes", meta(vec![("before-body", entries)]))]),
        )]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        assert!(
            html.contains("<body>\n<p>one</p>\n<p>two</p>\n<div class=\"reveal\">"),
            "before-body includes must sit between <body> and .reveal:\n{html}"
        );
    }

    /// No `rendered.includes` in meta: scaffold renders as before,
    /// with no stray blank sections.
    #[test]
    fn includes_absent_is_clean() {
        let m = meta(vec![("title", s("T"))]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        assert!(html.contains("<title>T</title>"));
        assert!(!html.contains("\n\n\n"), "no triple blank lines expected");
    }

    /// bd-ibqkf9ry: `q2 render` embeds the **vendored** `resources/revealjs/`
    /// copy (via `include_str!`, the constants below); `q2 preview` renders via
    /// `@revealjs/react`, which peer-depends on the **npm** `reveal.js` package
    /// (`node_modules/reveal.js/dist`). These MUST be the same bytes or the two
    /// pipelines drift on reveal version/CSS. This test compares the embedded
    /// constants to the npm dist and fails if the vendored copy is stale —
    /// re-sync `resources/revealjs/` from `node_modules/reveal.js/dist/` (see
    /// `resources/revealjs/README.md`). Line endings are normalized before the
    /// compare, so a Windows checkout (`core.autocrlf` rewriting the committed-LF
    /// files to CRLF) does not false-positive on EOL — only real content drift
    /// fails. Skips when node_modules is absent (fresh checkout before `npm install`).
    #[test]
    fn vendored_reveal_assets_match_npm_package() {
        let npm_dist = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../node_modules/reveal.js/dist"
        );
        if !std::path::Path::new(npm_dist).exists() {
            eprintln!(
                "skipping reveal vendoring check: {npm_dist} absent (run `npm install` from repo root)"
            );
            return;
        }
        // Compare content only, with line endings normalized. These assets are
        // served verbatim, but CRLF vs LF is irrelevant to every browser, and a
        // Windows checkout (core.autocrlf) rewrites the committed-LF vendored
        // files to CRLF on disk — a byte-exact compare against the always-LF npm
        // copy would then false-positive on line endings alone. This test's job
        // is to catch *content* drift (a reveal.js version bump), not EOL noise.
        let norm = |s: &str| s.replace("\r\n", "\n");
        let check = |embedded: &str, rel: &str| {
            let path = format!("{npm_dist}/{rel}");
            let npm =
                std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {path}: {e}"));
            assert_eq!(
                norm(embedded),
                norm(&npm),
                "vendored resources/revealjs/{rel} has drifted from \
                 node_modules/reveal.js/dist/{rel} — re-sync the vendored copy \
                 (q2 render and q2 preview must use identical reveal assets)"
            );
        };
        check(REVEAL_RESET_CSS, "reset.css");
        check(REVEAL_CSS, "reveal.css");
        check(REVEAL_JS, "reveal.js");
        check(THEME_WHITE_CSS, "theme/white.css");
    }

    #[test]
    fn register_reveal_assets_stores_linkable_project_artifacts() {
        use crate::artifact::{ArtifactScope, ArtifactStore};
        use std::path::Path;

        let mut store = ArtifactStore::new();
        // None → stock vendored theme CSS in the theme slot (the fallback path).
        register_reveal_assets(&mut store, None);

        // The theme slot is keyed by a content fingerprint of the stock theme.
        let theme_fp = crate::stage::stages::theme_fingerprint(THEME_WHITE_CSS);
        let theme_key = format!("css:revealjs:3-theme-{theme_fp}");

        // CSS artifacts, keyed so sorted order == cascade order
        // (1-reset < 2-reveal < 3-theme-<fp> < 4-quarto-reveal).
        let mut css: Vec<&str> = store
            .get_by_prefix("css:revealjs:")
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        css.sort_unstable();
        assert_eq!(
            css,
            vec![
                "css:revealjs:1-reset",
                "css:revealjs:2-reveal",
                theme_key.as_str(),
                "css:revealjs:4-quarto-reveal",
                "css:revealjs:5-line-highlight",
            ]
        );

        // JS artifacts: reveal core + the code-copy clipboard library and its
        // init handler (bd-lg6t6qfy). Sorted keys load clipboard → init →
        // reveal; init checks `window.ClipboardJS`, set by the library just
        // before it.
        let mut js: Vec<&str> = store
            .get_by_prefix("js:revealjs:")
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        js.sort_unstable();
        assert_eq!(
            js,
            vec![
                "js:revealjs:clipboard",
                "js:revealjs:code-annotations",
                "js:revealjs:code-copy-init",
                "js:revealjs:line-highlight",
                "js:revealjs:reveal",
            ]
        );

        // reveal.css: Project-scoped, clean lib path, exact embedded bytes.
        let reveal = store.get("css:revealjs:2-reveal").unwrap();
        assert_eq!(reveal.scope, ArtifactScope::Project);
        assert_eq!(
            reveal.path.as_deref(),
            Some(Path::new("revealjs/reveal.css"))
        );
        assert_eq!(reveal.as_str(), Some(REVEAL_CSS));

        // theme artifact: fingerprinted path + the (fallback stock) theme bytes.
        let theme = store.get(&theme_key).unwrap();
        assert_eq!(
            theme.path.as_deref(),
            Some(Path::new(&*format!("revealjs/theme-{theme_fp}.css")))
        );
        assert_eq!(theme.as_str(), Some(THEME_WHITE_CSS));

        // reveal.js artifact.
        let core = store.get("js:revealjs:reveal").unwrap();
        assert_eq!(core.scope, ArtifactScope::Project);
        assert_eq!(core.path.as_deref(), Some(Path::new("revealjs/reveal.js")));
        assert_eq!(core.as_str(), Some(REVEAL_JS));

        // clipboard library + init handler: Project-scoped, clean lib paths,
        // exact embedded bytes (the same assets ClipboardJsStage ships for HTML).
        let clip = store.get("js:revealjs:clipboard").unwrap();
        assert_eq!(clip.scope, ArtifactScope::Project);
        assert_eq!(
            clip.path.as_deref(),
            Some(Path::new("revealjs/clipboard.min.js"))
        );
        assert_eq!(
            clip.as_str(),
            Some(std::str::from_utf8(crate::stage::stages::CLIPBOARD_JS).unwrap())
        );

        let init = store.get("js:revealjs:code-copy-init").unwrap();
        assert_eq!(init.scope, ArtifactScope::Project);
        assert_eq!(
            init.path.as_deref(),
            Some(Path::new("revealjs/code-copy-init.js"))
        );
        assert_eq!(
            init.as_str(),
            Some(std::str::from_utf8(crate::stage::stages::CODE_COPY_INIT_JS).unwrap())
        );
    }

    /// Distinct theme CSS → distinct fingerprinted keys (so per-deck themes in a
    /// website don't collide); identical theme CSS → identical key (dedups).
    #[test]
    fn register_reveal_assets_keys_theme_by_content_fingerprint() {
        use crate::artifact::ArtifactStore;

        let mut a = ArtifactStore::new();
        register_reveal_assets(&mut a, Some(".reveal{color:red}"));
        let mut b = ArtifactStore::new();
        register_reveal_assets(&mut b, Some(".reveal{color:blue}"));
        let mut b2 = ArtifactStore::new();
        register_reveal_assets(&mut b2, Some(".reveal{color:blue}"));

        let theme_key = |s: &ArtifactStore| {
            s.get_by_prefix("css:revealjs:3-theme-")
                .into_iter()
                .map(|(k, _)| k.to_string())
                .next()
                .unwrap()
        };
        assert_ne!(
            theme_key(&a),
            theme_key(&b),
            "different CSS → different keys"
        );
        assert_eq!(
            theme_key(&b),
            theme_key(&b2),
            "identical CSS → identical key (dedup)"
        );
    }

    /// A metadata map carrying a pre-rendered `rendered.reveal.<key>` slot, as
    /// `RevealFooterLogoTransform` would have populated it.
    fn meta_with_slot(slot: &str, html: &str) -> ConfigValue {
        let mut m = meta(vec![("title", s("T"))]);
        m.insert_path(&["rendered", "reveal", slot], s(html));
        m
    }

    /// The index where `.slides` closes — everything the deck-level footer/logo
    /// places must come *after* this (outside `.slides`) but before `.reveal`
    /// closes, so reveal's slide transforms don't break their fixed positioning.
    fn slides_close_idx(html: &str) -> usize {
        let slides_open = html.find(r#"<div class="slides">"#).expect("slides open");
        // the first `</div>` after the slides open closes `.slides`
        slides_open + html[slides_open..].find("</div>").expect("slides close")
    }

    #[test]
    fn footer_slot_placed_outside_slides() {
        let m = meta_with_slot(
            "footer",
            r#"<div class="footer footer-default">© 2026</div>"#,
        );
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        let footer_at = html
            .find(r#"<div class="footer footer-default">"#)
            .expect("footer placed");
        assert!(
            footer_at > slides_close_idx(&html),
            "footer must be placed after `.slides` closes (outside it)"
        );
    }

    #[test]
    fn logo_slot_placed_outside_slides_and_marks_reveal() {
        let m = meta_with_slot("logo", r#"<img class="slide-logo" src="logo.png">"#);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        let logo_at = html.find(r#"class="slide-logo""#).expect("logo placed");
        assert!(
            logo_at > slides_close_idx(&html),
            "logo must be placed after `.slides` closes (outside it)"
        );
        // `.reveal` gains `has-logo` so slide-number repositioning kicks in.
        assert!(
            html.contains(r#"<div class="reveal has-logo">"#),
            "reveal element should carry `has-logo` when the logo slot is set"
        );
    }

    #[test]
    fn no_slots_emits_no_markup_and_no_has_logo() {
        let m = meta(vec![("title", s("T"))]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        assert!(!html.contains("slide-logo"), "no logo markup expected");
        assert!(
            !html.contains("footer-default"),
            "no footer markup expected"
        );
        assert!(
            html.contains(r#"<div class="reveal">"#),
            "reveal element has no has-logo class without a logo slot"
        );
    }

    #[test]
    fn document_has_scaffold_and_init() {
        let m = meta(vec![("title", s("My Talk"))]);
        let html = render_revealjs_document(
            "<section><h2>S</h2></section>",
            &m,
            &sample_css(),
            &[],
            &sample_js(),
        );
        assert!(html.contains("class=\"reveal\""));
        assert!(html.contains("class=\"slides\""));
        assert!(html.contains("Reveal.initialize"));
        assert!(html.contains("<title>My Talk</title>"));
    }

    /// Viewport zoom limits (`maximum-scale`, `user-scalable=no`) stop readers
    /// from pinch-zooming a slide in browsers that honor them (#1695).
    #[test]
    fn viewport_leaves_pinch_zoom_enabled() {
        let html = render_revealjs_document("", &meta(vec![]), &[], &[], &[]);
        let viewports: Vec<&str> = html
            .lines()
            .filter(|l| l.contains("name=\"viewport\""))
            .collect();
        assert_eq!(
            viewports,
            [r#"<meta name="viewport" content="width=device-width, initial-scale=1.0">"#]
        );
    }

    #[test]
    fn title_element_prefers_pagetitle() {
        let m = meta(vec![("title", s("Deck")), ("pagetitle", s("Site – Deck"))]);
        let html = render_revealjs_document("", &m, &[], &[], &[]);
        assert!(html.contains("<title>Site – Deck</title>"), "{html}");
    }

    /// `meta.math` (filled by `MathJsStage` with the engine's config and
    /// loader markup) lands in `<head>` exactly once, after the deck
    /// stylesheets and before the reveal.js script, which is where Quarto 1's
    /// reveal template prints `$math$`. The HTML templates print the same
    /// slot; the reveal scaffold bypasses them, so without this a deck loaded
    /// no math engine and `\(…\)` stayed raw.
    #[test]
    fn math_slot_lands_in_head_after_stylesheets() {
        let probe = "<script>window.MathJax = {};</script>\n<script defer src=\"mj.js\"></script>";
        let m = meta(vec![("title", s("T")), ("math", s(probe))]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        assert_eq!(
            html.matches(probe).count(),
            1,
            "math slot printed once; got:\n{html}"
        );
        let at = |needle: &str| html.find(needle).expect(needle);
        assert!(
            at(r#"href="site_libs/revealjs/quarto-reveal.css""#) < at(probe),
            "math slot must follow the stylesheets"
        );
        assert!(at(probe) < at("</head>"), "math slot must be inside <head>");
        assert!(
            at(probe) < at(r#"src="site_libs/revealjs/reveal.js""#),
            "math slot must precede the reveal.js script"
        );
    }

    /// The math slot precedes `rendered.includes.header`, matching Quarto 1's
    /// template (`$math$` then `$header-includes$`), so an include can adjust
    /// the engine configuration it sets.
    #[test]
    fn math_slot_precedes_header_includes() {
        let mut m = meta_with_includes(vec![r#"<meta name="probe" content="x">"#], vec![]);
        m.insert_path(&["math"], s("<script>/*math*/</script>"));
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        let math = html
            .find("<script>/*math*/</script>")
            .expect("math slot emitted");
        let include = html
            .find(r#"<meta name="probe" content="x">"#)
            .expect("header include emitted");
        assert!(math < include, "math slot must come before header includes");
    }

    /// No `meta.math` (a deck without math): the scaffold is unchanged.
    #[test]
    fn math_slot_absent_adds_nothing() {
        let m = meta(vec![("title", s("T"))]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());
        let head = &html[..html.find("</head>").unwrap()];
        assert!(
            head.trim_end().ends_with(
                r#"<link rel="stylesheet" href="site_libs/revealjs/quarto-reveal.css">"#
            ),
            "without math the last thing in <head> is the last stylesheet; head:\n{head}"
        );
    }

    /// bd-jij5gge2: the assembler must **link** vendored assets, not
    /// inline them — so a website with N decks shares one copy under
    /// `site_libs/revealjs/…` instead of duplicating ~700 KB per deck.
    #[test]
    fn links_assets_instead_of_inlining() {
        let m = meta(vec![("title", s("T"))]);
        let html =
            render_revealjs_document("<section></section>", &m, &sample_css(), &[], &sample_js());

        // Linked, not inlined.
        assert!(
            html.contains(r#"<link rel="stylesheet" href="site_libs/revealjs/reveal.css">"#),
            "expected a <link> to reveal.css; got:\n{html}"
        );
        assert!(
            html.contains(r#"<script src="site_libs/revealjs/reveal.js"></script>"#),
            "expected a <script src> for reveal.js"
        );

        // The vendored core bytes must NOT appear inline anywhere.
        assert!(!html.contains(REVEAL_JS), "reveal.js must not be inlined");
        assert!(!html.contains(REVEAL_CSS), "reveal.css must not be inlined");
        assert!(
            !html.contains(QUARTO_REVEAL_CSS),
            "quarto-reveal.css must not be inlined"
        );
        assert!(
            !html.contains(THEME_WHITE_CSS),
            "theme css must not be inlined"
        );

        // Per-document config stays inline (it is not a shared asset).
        assert!(html.contains("Reveal.initialize"));

        // CSS cascade order is preserved from the input slice
        // (reset → reveal → theme → quarto overrides).
        let at = |needle: &str| html.find(needle).expect(needle);
        assert!(
            at(r#"href="site_libs/revealjs/reset.css""#)
                < at(r#"href="site_libs/revealjs/reveal.css""#)
        );
        assert!(
            at(r#"href="site_libs/revealjs/reveal.css""#)
                < at(r#"href="site_libs/revealjs/theme-white.css""#)
        );
        assert!(
            at(r#"href="site_libs/revealjs/theme-white.css""#)
                < at(r#"href="site_libs/revealjs/quarto-reveal.css""#)
        );

        // reveal.js <script src> must come before the inline initialize().
        assert!(at(r#"src="site_libs/revealjs/reveal.js""#) < at("Reveal.initialize"));
    }
}
