//! Theme configuration extraction from ConfigValue.
//!
//! Copyright (c) 2025 Posit, PBC
//!
//! This module provides types and functions for extracting theme configuration
//! from Quarto's configuration system (`ConfigValue`). It handles the mapping
//! from a format-flattened `theme` key to `ThemeSpec` arrays for compilation.
//!
//! After MetadataMergeStage, the merged config is format-flattened so `theme`
//! sits at the top level (not nested under `format.html`).
//!
//! # Configuration Formats
//!
//! The theme configuration after flattening:
//!
//! ```yaml
//! # Single theme (string)
//! theme: cosmo
//!
//! # Multiple themes (array)
//! theme:
//!   - cosmo
//!   - custom.scss
//!
//! # No theme (absent) - uses the default theme, `clay`
//! {}
//! ```

use std::path::{Path, PathBuf};

use quarto_brand::{BrandPath, BrandPathSegment, BrandRef, ResolvedBrand};
use quarto_pandoc_types::ConfigValue;
use quarto_source_map::SourceInfo;
use quarto_system_runtime::SystemRuntime;

use crate::brand_layer::brand_err;
use crate::error::SassError;
use crate::themes::{DEFAULT_THEME, ThemeSpec};

/// Extracted theme configuration from document/project metadata.
///
/// This type represents the parsed theme configuration ready for compilation.
/// It's extracted from `ConfigValue` via [`ThemeConfig::from_config_value()`].
///
/// # Example
///
/// ```rust,ignore
/// use quarto_sass::ThemeConfig;
/// use quarto_pandoc_types::ConfigValue;
///
/// // From merged project + document config
/// let config = ThemeConfig::from_config_value(&merged_config)?;
///
/// // Or use the default theme
/// let default_config = ThemeConfig::default_theme();
/// ```
#[derive(Debug, Clone, Default)]
pub struct ThemeConfig {
    /// Theme specifications (built-in names or file paths).
    ///
    /// Empty means plain Bootstrap (`quarto-1-default`).
    pub themes: Vec<ThemeSpec>,

    /// Source location of each entry in `themes`, parallel by index
    /// (`theme_locations[i]` locates `themes[i]`; consumers should
    /// index with `.get(i)` rather than assume equal length).
    ///
    /// Populated by [`ThemeConfig::from_config_value`] from the YAML
    /// values; `None` for entries without a source (programmatic
    /// construction, the auto-injected `brand` token). Kept as a
    /// parallel field — rather than inside [`ThemeSpec`] — so the
    /// spec stays a pure value type ([`Eq`], [`std::fmt::Display`],
    /// cache-key identity) unpolluted by provenance (bd-of20unsb).
    pub theme_locations: Vec<Option<SourceInfo>>,

    /// Whether to produce minified CSS.
    ///
    /// Defaults to `true` for consistency with TypeScript Quarto.
    pub minified: bool,

    /// Sentinel indicating the user asked to suppress the Bootstrap layer
    /// entirely via `theme: none`.
    ///
    /// This mirrors Quarto 1's `theme: none` behavior: callers should skip
    /// Bootstrap compilation and emit a minimal or empty CSS payload of
    /// their choosing. `themes` is always empty when this is `true`.
    pub suppress_bootstrap: bool,

    /// Whether to include the built-in title-block SCSS layer
    /// (`templates/title-block.scss`) in the compiled bundle.
    ///
    /// `true` by default; `false` when the document sets
    /// `title-block-style: plain | none | false` — Q1's
    /// `documentTitleScssLayer` behavior (bd-gx9cic8z P6). The
    /// document keeps its markup (for `plain`); only the styled look
    /// is dropped.
    pub title_block_layer: bool,

    /// Include the dashboard Sass layer and bslib's component SCSS
    /// (dashboard plan D4). `false` by default; set by the render
    /// pipeline for `format: dashboard`, never from document metadata.
    pub dashboard_layer: bool,

    /// Include the listing Sass layer (`quarto-listing.scss`). `true` by
    /// default; the render pipeline clears it for a dashboard outside a
    /// website, as Q1 compiles the listing bundle only into website pages
    /// (its `$card-cap-bg` default would otherwise darken every card).
    pub listing_layer: bool,

    /// Unresolved reference to a `_brand.yml` (path or inline block),
    /// or `None` if no brand was configured.
    ///
    /// Resolved into a typed [`quarto_brand::Brand`] via
    /// [`ThemeConfig::resolve`].
    pub brand_ref: Option<BrandRef>,

    /// The dark half of a `theme: {light: …, dark: …}` map, parsed and
    /// ready for a dark-variant compilation. `None` when the theme was
    /// not a map or the map had no `dark:` entry (a light-only map is
    /// an honored, if redundant, spelling of the plain form).
    ///
    /// The fields of [`ThemeConfig`] itself always describe the light
    /// variant; options that apply to the whole configuration
    /// (`minified`, `title_block_layer`, `brand_ref`) are not
    /// duplicated here.
    pub dark: Option<DarkThemeConfig>,

    /// Resolved syntax-highlight palette for THIS (light) variant,
    /// from the `highlight-style:` key (bd-0pic6 phase B). Adaptive
    /// names are resolved at parse time: a scalar `a11y` becomes
    /// `a11y-light` here and `a11y-dark` on [`DarkThemeConfig`]; for a
    /// single-variant config the palette follows the built-in themes'
    /// darkness (`theme: darkly` + `a11y` → `a11y-dark`). `None` →
    /// the default palette.
    pub highlight_style: Option<HighlightStyle>,

    /// The dark-resolved highlight palette held in reserve when NO
    /// dark variant exists at config-parse time (the scalar name
    /// resolved with `dark = true`, or the dropped `dark:` half of a
    /// `highlight-style:` pair). [`ThemeConfig::resolve_variants`]
    /// moves it onto a dark variant it synthesizes from unified-brand
    /// content, so `highlight-style: a11y` + a brand with `dark:`
    /// values still yields `a11y-dark` in the dark compile. Unused
    /// when a dark variant was declared in config (that variant got
    /// its palette directly in `parse_highlight_style`).
    pub deferred_dark_highlight: Option<HighlightStyle>,
}

/// The parsed `dark:` half of a `theme: {light: …, dark: …}` pair
/// (bd-0pic6 light/dark epic, phase A1).
///
/// Mirrors the variant-specific subset of [`ThemeConfig`]: its own
/// spec list, per-entry locations, and `none`-sentinel flag.
#[derive(Debug, Clone, Default)]
pub struct DarkThemeConfig {
    /// Theme specifications for the dark variant. Empty means default
    /// Bootstrap (no Bootswatch customization) — e.g. `{dark: none}`
    /// sets `suppress_bootstrap` instead.
    pub themes: Vec<ThemeSpec>,

    /// Source location of each entry in `themes`, parallel by index
    /// (same contract as [`ThemeConfig::theme_locations`]).
    pub theme_locations: Vec<Option<SourceInfo>>,

    /// The dark half used the `none` sentinel (`{…, dark: none}`):
    /// no Bootstrap output for the dark variant.
    pub suppress_bootstrap: bool,

    /// Whether dark is the *author-default* variant: true when the
    /// `dark:` key is written before `light:` in the map (or is the
    /// only key). This is Q1's key-order rule
    /// (`format-html-info.ts::darkModeDefaultMetadata`: the first key
    /// of the map decides). Drives the emitted stylesheet order and
    /// the toggle's initial state.
    pub is_default: bool,

    /// Location of the `dark:` key itself, for diagnostics that need
    /// to point at the dark half as a whole.
    pub key_location: Option<SourceInfo>,

    /// Resolved syntax-highlight palette for the dark variant (from
    /// `highlight-style:`, adaptive names already resolved — see
    /// [`ThemeConfig::highlight_style`]). `None` → the default
    /// palette.
    pub highlight_style: Option<HighlightStyle>,

    /// The dark variant's brand reference (bd-0pic6 phase C): the
    /// `dark:` half of a `brand: {light:, dark:}` pair, or a copy of
    /// the light brand when the brand has no dark half (Q1's
    /// per-layer fallback — a bundle with no dark opinion contributes
    /// its light layers to the dark compile).
    pub brand_ref: Option<BrandRef>,
}

/// A resolved syntax-highlight palette request for one variant
/// (bd-0pic6 phase B).
///
/// `name` is the palette identifier after adaptive resolution
/// (`a11y` → `a11y-light` / `a11y-dark` depending on the variant's
/// darkness). The name is NOT validated here — quarto-sass carries it
/// as data; the compile falls back to the default palette for unknown
/// names and `CompileThemeCssStage` emits the user-facing warning
/// (same division of labor as the theme diagnostics).
#[derive(Debug, Clone, PartialEq)]
pub struct HighlightStyle {
    pub name: String,
    /// Location of the YAML value that produced this name, for
    /// diagnostics.
    pub location: Option<SourceInfo>,
}

/// The fully resolved theme configuration: the config (with any
/// content-synthesized dark variant attached) plus each variant's
/// half of the split brand.
///
/// Produced by [`ThemeConfig::resolve_variants`] — the single place
/// brand I/O happens. The unified brand file is read and parsed
/// once, split into light/dark halves
/// ([`quarto_brand::UnifiedBrand::split`]), and each half handed to
/// its variant; when the brand *content* enables dark mode (some
/// value carries a `dark:` side — Q1's `enablesDarkMode`) and no dark
/// variant was declared in config, one is synthesized here
/// (bd-unified-brand-split-ep49amad).
#[derive(Debug, Clone)]
pub struct ResolvedVariants {
    /// The theme configuration, including a dark variant synthesized
    /// from unified-brand content when applicable. Use
    /// [`ThemeConfig::dark_variant`] on it to project the dark
    /// compile's config, exactly as with a config-declared pair.
    pub config: ThemeConfig,
    /// The light variant's brand (the split's light half), with the
    /// directory it was read from. `None` when no brand is configured
    /// (or `theme: none` suppressed it).
    pub light_brand: Option<ResolvedBrand>,
    /// The dark variant's brand (the split's dark half — of the same
    /// file when the dark variant shares the light `brand_ref`, or of
    /// its own file in the two-file `brand: {light:, dark:}` form).
    /// `None` when there is no dark variant or it has no brand.
    pub dark_brand: Option<ResolvedBrand>,
}

impl ThemeConfig {
    /// Create a new ThemeConfig with the given themes.
    pub fn new(themes: Vec<ThemeSpec>, minified: bool) -> Self {
        let theme_locations = vec![None; themes.len()];
        Self {
            themes,
            theme_locations,
            minified,
            suppress_bootstrap: false,
            title_block_layer: true,
            dashboard_layer: false,
            listing_layer: true,
            brand_ref: None,
            dark: None,
            highlight_style: None,
            deferred_dark_highlight: None,
        }
    }

    /// The configuration of a page that sets no `theme:`, the same as
    /// `theme: default` ([`DEFAULT_THEME`]).
    pub fn default_theme() -> Self {
        Self::new(vec![ThemeSpec::BuiltIn(DEFAULT_THEME)], true)
    }

    /// Plain Bootstrap with Quarto's customizations and no theme:
    /// `theme: quarto-1-default`, which was Quarto 1's default.
    pub fn default_bootstrap() -> Self {
        Self {
            themes: Vec::new(),
            theme_locations: Vec::new(),
            minified: true,
            suppress_bootstrap: false,
            title_block_layer: true,
            dashboard_layer: false,
            listing_layer: true,
            brand_ref: None,
            dark: None,
            highlight_style: None,
            deferred_dark_highlight: None,
        }
    }

    /// Extract theme config from a format-flattened ConfigValue.
    ///
    /// Expects `theme` at top level (as produced by MetadataMergeStage).
    /// Supports:
    /// - String: single theme name or path (e.g., `"cosmo"`, `"custom.scss"`)
    /// - Array: multiple themes to layer (e.g., `["cosmo", "custom.scss"]`)
    /// - Map with only `light:`/`dark:` keys (Q1's dual-theme form):
    ///   each half is parsed like a top-level theme value; the light
    ///   half fills the top-level fields, the dark half becomes
    ///   [`ThemeConfig::dark`] (with the key-order rule deciding
    ///   [`DarkThemeConfig::is_default`]).
    /// - Null/absent: the default theme ([`DEFAULT_THEME`])
    ///
    /// # Arguments
    ///
    /// * `config` - The format-flattened merged configuration (project + document)
    ///
    /// # Returns
    ///
    /// A `ThemeConfig` ready for compilation.
    ///
    /// # Errors
    ///
    /// Returns `SassError::InvalidThemeConfig` if the theme configuration
    /// has an unexpected structure (e.g., a map with keys other than
    /// `light`/`dark`).
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// use quarto_sass::ThemeConfig;
    ///
    /// let config = ThemeConfig::from_config_value(&merged_config)?;
    /// println!("Themes: {:?}", config.themes);
    /// println!("Minified: {}", config.minified);
    /// ```
    pub fn from_config_value(config: &ConfigValue) -> Result<Self, SassError> {
        // Look for top-level `theme` (format-flattened by MetadataMergeStage)
        let theme_value = config.get("theme");
        let brand_refs = extract_brand_refs(config.get("brand"))?;

        let mut result = match theme_value {
            None => Self::default_theme(),
            Some(value) => match light_dark_pair(value) {
                Some(pair) => {
                    // The pair form is top-level only: each half goes
                    // through the same value parsing as a plain
                    // `theme:` (string / array / null / `none`
                    // sentinel), where a nested map is invalid.
                    let mut cfg = match pair.light {
                        Some(light_value) => Self::from_theme_value(light_value)?,
                        // Only `dark:` configured → the default theme
                        // for the light variant.
                        None => Self::default_theme(),
                    };
                    cfg.dark = match pair.dark {
                        Some((dark_value, key_source)) => {
                            let dark_cfg = Self::from_theme_value(dark_value)?;
                            Some(DarkThemeConfig {
                                themes: dark_cfg.themes,
                                theme_locations: dark_cfg.theme_locations,
                                suppress_bootstrap: dark_cfg.suppress_bootstrap,
                                is_default: pair.dark_first,
                                key_location: Some(key_source),
                                highlight_style: None,
                                brand_ref: None,
                            })
                        }
                        None => None,
                    };
                    cfg
                }
                None => Self::from_theme_value(value)?,
            },
        };

        // `title-block-style: plain | none | false` drops the
        // title-block SCSS layer (Q1's `documentTitleScssLayer`
        // returns no layer for those values; bd-gx9cic8z P6). Markup
        // consequences live in quarto-core; this crate only controls
        // the layer's presence in the bundle.
        result.title_block_layer = title_block_layer_enabled(config);

        // `theme: none` is mutually exclusive with brand, per variant —
        // Q1 would produce no Bootstrap output anyway, so we mirror
        // that by dropping the brand_ref when *every* configured
        // variant suppresses Bootstrap. The user intent ("don't
        // generate Bootstrap CSS") wins.
        let all_variants_suppressed =
            result.suppress_bootstrap && result.dark.as_ref().is_none_or(|d| d.suppress_bootstrap);
        if all_variants_suppressed {
            return Ok(result);
        }

        // A dark brand ENABLES dark mode (Q1's `enablesDarkMode`):
        // when `brand: {…, dark: …}` exists without a dark theme
        // half, synthesize the dark variant from the light theme list
        // — it then flows through dual compilation, link emission,
        // and the toggle like a `theme:`-declared pair. Synthesis
        // happens BEFORE brand-token injection so each variant gets
        // its own marker. The author default falls back to the brand
        // map's key order (the theme map's order wins when both maps
        // exist, because a theme-declared pair sets `is_default`
        // above and this branch is skipped).
        if brand_refs.dark.is_some() && result.dark.is_none() && !result.suppress_bootstrap {
            result.dark = Some(DarkThemeConfig {
                themes: result.themes.clone(),
                theme_locations: result.theme_locations.clone(),
                suppress_bootstrap: false,
                is_default: brand_refs.dark_first,
                key_location: None,
                highlight_style: None,
                brand_ref: None,
            });
        }

        // Per-variant brand refs: the dark variant falls back to the
        // light brand when the brand has no dark half (Q1's per-layer
        // fallback). Auto-inject the position marker at the end of
        // each variant's list that doesn't already name it (and isn't
        // suppressed); naming `brand` in a variant that has no brand
        // is an error.
        let light_ref = brand_refs.light;
        let dark_ref = brand_refs.dark.or_else(|| light_ref.clone());

        let light_has_token = result.themes.iter().any(ThemeSpec::is_brand);
        match (&light_ref, light_has_token) {
            (Some(_), false) if !result.suppress_bootstrap => {
                result.themes.push(ThemeSpec::Brand);
                result.theme_locations.push(None);
            }
            (None, true) => {
                return Err(SassError::InvalidThemeConfig {
                    message: "`theme:` contains `brand` but no `_brand.yml` was configured \
                              via the `brand:` key"
                        .to_string(),
                    location: config.get("theme").map(|v| v.source_info.clone()),
                });
            }
            _ => {}
        }
        result.brand_ref = light_ref;

        if let Some(dark) = result.dark.as_mut() {
            let dark_has_token = dark.themes.iter().any(ThemeSpec::is_brand);
            match (&dark_ref, dark_has_token) {
                (Some(_), false) if !dark.suppress_bootstrap => {
                    dark.themes.push(ThemeSpec::Brand);
                    dark.theme_locations.push(None);
                }
                (None, true) => {
                    return Err(SassError::InvalidThemeConfig {
                        message: "`theme:` contains `brand` but no `_brand.yml` was configured \
                                  via the `brand:` key"
                            .to_string(),
                        location: config.get("theme").map(|v| v.source_info.clone()),
                    });
                }
                _ => {}
            }
            dark.brand_ref = dark_ref;
        }

        // `highlight-style:` (bd-0pic6 phase B) — after theme parsing
        // so adaptive-name resolution can consult the variants.
        parse_highlight_style(config, &mut result)?;

        Ok(result)
    }

    /// Parse a single theme *value* — the top-level `theme:` value, or
    /// the `light:` half of a `light:`/`dark:` pair. Handles null, the
    /// `none` sentinel, a string, and an array of strings; anything
    /// else (including a map — the pair form is recognized one level
    /// up, top-level only) is `SassError::InvalidThemeConfig`.
    fn from_theme_value(value: &ConfigValue) -> Result<Self, SassError> {
        if value.is_null() {
            return Ok(Self::default_theme());
        }
        if let Some(s) = config_value_as_text(value)
            && s.eq_ignore_ascii_case("none")
        {
            // `theme: none` sentinel: suppress Bootstrap entirely.
            return Ok(Self {
                themes: Vec::new(),
                theme_locations: Vec::new(),
                minified: true,
                suppress_bootstrap: true,
                title_block_layer: true,
                dashboard_layer: false,
                listing_layer: true,
                brand_ref: None,
                dark: None,
                highlight_style: None,
                deferred_dark_highlight: None,
            });
        }
        let located = extract_theme_specs(value)?;
        let (themes, theme_locations) = located
            .into_iter()
            .map(|(spec, loc)| (spec, Some(loc)))
            .unzip();
        Ok(Self {
            themes,
            theme_locations,
            minified: true,
            suppress_bootstrap: false,
            title_block_layer: true,
            dashboard_layer: false,
            listing_layer: true,
            brand_ref: None,
            dark: None,
            highlight_style: None,
            deferred_dark_highlight: None,
        })
    }

    /// Resolve every [`BrandRef`] in this config — the single place
    /// brand I/O happens — and attach any dark variant the brand
    /// *content* calls for.
    ///
    /// Each referenced brand is read once, parsed as a
    /// [`quarto_brand::UnifiedBrand`] (values may be plain strings or
    /// `{light:, dark:}` pairs), and split; the light variant gets
    /// the light half, the dark variant the dark half. When the split
    /// reports `enables_dark_mode` (Q1's `enablesDarkMode`: some value
    /// carries an explicit `dark:` side) and no dark variant was
    /// declared in config, a dark variant is synthesized from the
    /// light theme list — it then flows through dual compilation,
    /// link emission, and the toggle exactly like a `theme:`-declared
    /// pair (bd-unified-brand-split-ep49amad, GH #580).
    ///
    /// `resolve_path` turns a [`BrandRef::Path`] into the file to read
    /// ([`BrandPathResolver`]); historically a base directory relative paths in [`BrandRef::Path`]
    /// are resolved against (typically the project root). The
    /// `runtime` provides cross-platform file access — native
    /// `std::fs` on the CLI, the VFS on WASM.
    pub fn resolve_variants(
        mut self,
        runtime: &dyn SystemRuntime,
        resolve_path: &BrandPathResolver<'_>,
    ) -> Result<ResolvedVariants, SassError> {
        let light_split = match &self.brand_ref {
            None => None,
            Some(brand_ref) => Some(load_split_brand(brand_ref, runtime, resolve_path)?),
        };

        // Content-driven dark-mode enablement: synthesize the dark
        // variant the way the config-time path does for an explicit
        // `brand: {…, dark: …}` pair (`from_config_value`), cloning
        // the light theme list (brand token already injected there).
        // A unified brand has no ordering signal, so light stays the
        // author default. The highlight palette comes from the
        // reserve slot `parse_highlight_style` filled (`a11y` →
        // `a11y-dark`; a pair's `dark:` value verbatim).
        if let Some((split, _)) = &light_split
            && split.enables_dark_mode
            && self.dark.is_none()
            && !self.suppress_bootstrap
        {
            self.dark = Some(DarkThemeConfig {
                themes: self.themes.clone(),
                theme_locations: self.theme_locations.clone(),
                suppress_bootstrap: false,
                is_default: false,
                key_location: None,
                highlight_style: self.deferred_dark_highlight.clone(),
                brand_ref: self.brand_ref.clone(),
            });
        }

        let light_brand = light_split
            .as_ref()
            .map(|(split, file)| resolved_brand(split.light.clone(), file.clone()));

        let dark_brand = match self.dark.as_ref().and_then(|d| d.brand_ref.as_ref()) {
            None => None,
            Some(dark_ref) if Some(dark_ref) == self.brand_ref.as_ref() => {
                // Same file as the light variant (single-file brand,
                // or per-layer fallback): reuse the split — one read,
                // one parse.
                light_split
                    .as_ref()
                    .map(|(split, file)| resolved_brand(split.dark.clone(), file.clone()))
            }
            Some(dark_ref) => {
                // Two-file form: the dark variant's own file
                // contributes its dark half (for a plain single-mode
                // file the halves are identical).
                let (split, file) = load_split_brand(dark_ref, runtime, resolve_path)?;
                Some(resolved_brand(split.dark, file))
            }
        };

        Ok(ResolvedVariants {
            config: self,
            light_brand,
            dark_brand,
        })
    }

    /// Project the dark half into a standalone, light-shaped
    /// [`ThemeConfig`] so the entire pure compile pipeline
    /// (`process_theme_specs` → `assemble_theme_scss` →
    /// `compile_with_doc_vars`) can run unchanged for the dark
    /// variant. Whole-config options (`minified`,
    /// `title_block_layer`, `brand_ref`) carry over; the projection
    /// has no nested dark half of its own.
    ///
    /// One of Quarto's own themes becomes its dark version here, so
    /// `dark: clay` means `clay-dark`.
    ///
    /// Returns `None` when no dark half is configured.
    pub fn dark_variant(&self) -> Option<ThemeConfig> {
        self.dark.as_ref().map(|d| ThemeConfig {
            themes: d.themes.iter().map(ThemeSpec::for_dark_mode).collect(),
            theme_locations: d.theme_locations.clone(),
            minified: self.minified,
            suppress_bootstrap: d.suppress_bootstrap,
            title_block_layer: self.title_block_layer,
            dashboard_layer: self.dashboard_layer,
            listing_layer: self.listing_layer,
            brand_ref: d.brand_ref.clone(),
            dark: None,
            highlight_style: d.highlight_style.clone(),
            deferred_dark_highlight: None,
        })
    }

    /// Whether any configured variant ships Bootstrap. `theme: none`
    /// suppression is per-variant (`{light: none, dark: darkly}`
    /// still needs Bootstrap CSS + JS for the dark variant), so the
    /// Bootstrap-JS decision must consider both halves.
    pub fn ships_bootstrap(&self) -> bool {
        !self.suppress_bootstrap || self.dark.as_ref().is_some_and(|d| !d.suppress_bootstrap)
    }

    /// Check if this config specifies any themes.
    ///
    /// Returns `false` if the config uses the default Bootstrap theme
    /// (no Bootswatch or custom themes).
    pub fn has_themes(&self) -> bool {
        !self.themes.is_empty()
    }

    /// Get the theme specifications.
    pub fn theme_specs(&self) -> &[ThemeSpec] {
        &self.themes
    }
}

/// Resolve the `brand:` key of a config into a typed [`Brand`] plus the
/// directory it was read from.
///
/// This is the single entry point for "what brand does this config
/// name?", shared by every brand consumer so the reference-extraction
/// rules (path form, inline block, light/dark pair) are stated once.
/// Returns `Ok(None)` when no brand is configured.
///
/// `resolve_path` resolves a relative `brand:` path ([`BrandPathResolver`]) — historically the project
/// root.
///
/// Consumers differ in *which* config they ask about, and the difference
/// is meaningful: the theme path passes merged document metadata (a
/// document may brand itself in its frontmatter), while site-level
/// consumers such as the favicon fallback pass project metadata only.
pub fn resolve_brand(
    config: &ConfigValue,
    runtime: &dyn SystemRuntime,
    resolve_path: &BrandPathResolver<'_>,
) -> Result<Option<ResolvedBrand>, SassError> {
    // Single-variant consumers (reveal, favicon fallback) use the
    // LIGHT half; per-variant selection is the HTML dual-compile
    // path's concern (bd-0pic6 phase C). Logos pass through the split
    // intact, so logo consumers see the full light/dark logo pairs.
    let Some(brand_ref) = extract_brand_refs(config.get("brand"))?.light else {
        return Ok(None);
    };
    let (split, file) = load_split_brand(&brand_ref, runtime, resolve_path)?;
    Ok(Some(resolved_brand(split.light, file)))
}

/// Resolve the `brand:` key of a config into **both** halves of a
/// split brand — light and dark.
///
/// Unlike [`resolve_brand`] (single-variant consumers that render one
/// static mode and have no per-document way to pick a different one),
/// this is for consumers where the document itself selects a mode at
/// render time (Typst's `brand-mode` filter param, bd-67i2z57f) rather
/// than compiling a light/dark CSS pair the browser can toggle between.
///
/// Shares [`extract_brand_refs`] and [`load_split_brand`] with
/// [`ThemeConfig::resolve_variants`] but skips that function's
/// theme/highlight-style machinery entirely — there is no SCSS
/// dual-compile or Bootstrap-suppression question here, just "what is
/// the dark half of this brand". Per [`quarto_brand::SplitBrand`]'s
/// own contract, both halves always exist once a brand is configured
/// (an all-plain brand's halves are simply equal), so the dark half is
/// returned whenever the light half is.
///
/// `resolve_path` resolves a relative `brand:` path, as in [`resolve_brand`].
pub fn resolve_brand_variants(
    config: &ConfigValue,
    runtime: &dyn SystemRuntime,
    resolve_path: &BrandPathResolver<'_>,
) -> Result<(Option<ResolvedBrand>, Option<ResolvedBrand>), SassError> {
    let brand_refs = extract_brand_refs(config.get("brand"))?;
    Ok(
        match resolve_both_halves(brand_refs, runtime, resolve_path)? {
            Some(halves) => (Some(halves.light), Some(halves.dark)),
            None => (None, None),
        },
    )
}

/// A brand resolved for consumers that report *which modes the brand
/// defines*: code cells reading `format.render.brand` through
/// `QUARTO_EXECUTE_INFO` (bd-8fmuyh4d), and Lua's `quarto.brand` (GH #1737).
/// At least one mode is present.
#[derive(Debug, Clone)]
pub struct BrandModes {
    /// The light half. Absent only for `brand: {dark: ...}`.
    pub light: Option<ResolvedBrand>,
    /// The dark half, present only when the brand defines dark values:
    /// a `{light:, dark:}` pair with a `dark:` side, or the two-file
    /// `brand: {light:, dark:}` form.
    pub dark: Option<ResolvedBrand>,
}

/// Resolve the `brand:` key into the modes the brand defines.
///
/// Like [`resolve_brand_variants`], but each half is returned only when the
/// brand defines it. This differs from Quarto 1 in one way:
/// Quarto 1 also reports a dark half when the document's own metadata turns
/// dark mode on for a brand with no dark values. That half equals the light
/// half, so leaving it out loses no information.
///
/// `resolve_path` resolves a relative `brand:` path, as in [`resolve_brand`].
pub fn resolve_brand_modes(
    config: &ConfigValue,
    runtime: &dyn SystemRuntime,
    resolve_path: &BrandPathResolver<'_>,
) -> Result<Option<BrandModes>, SassError> {
    let brand_refs = extract_brand_refs(config.get("brand"))?;
    if let (None, Some(dark_ref)) = (&brand_refs.light, &brand_refs.dark) {
        let (split, file) = load_split_brand(dark_ref, runtime, resolve_path)?;
        return Ok(Some(BrandModes {
            light: None,
            dark: Some(resolved_brand(split.dark, file)),
        }));
    }
    Ok(
        resolve_both_halves(brand_refs, runtime, resolve_path)?.map(|halves| BrandModes {
            light: Some(halves.light),
            dark: halves.defines_dark.then_some(halves.dark),
        }),
    )
}

/// Both halves of a configured brand, and whether the brand defines dark
/// values (shared by [`resolve_brand_variants`] and [`resolve_brand_modes`]).
struct BrandHalves {
    light: ResolvedBrand,
    dark: ResolvedBrand,
    defines_dark: bool,
}

fn resolve_both_halves(
    brand_refs: BrandRefs,
    runtime: &dyn SystemRuntime,
    resolve_path: &BrandPathResolver<'_>,
) -> Result<Option<BrandHalves>, SassError> {
    let Some(light_ref) = brand_refs.light else {
        return Ok(None);
    };
    let (light_split, light_file) = load_split_brand(&light_ref, runtime, resolve_path)?;
    let light = resolved_brand(light_split.light.clone(), light_file.clone());

    // Two-file form (`brand: {light:, dark:}`) names its own dark
    // file; the single-file form (or a `dark:`-less two-file form)
    // falls back to the light file's own dark half.
    let dark_ref = brand_refs.dark.unwrap_or_else(|| light_ref.clone());
    let (dark, defines_dark) = if dark_ref == light_ref {
        (
            resolved_brand(light_split.dark, light_file),
            light_split.enables_dark_mode,
        )
    } else {
        let (dark_split, dark_file) = load_split_brand(&dark_ref, runtime, resolve_path)?;
        (resolved_brand(dark_split.dark, dark_file), true)
    };

    Ok(Some(BrandHalves {
        light,
        dark,
        defines_dark,
    }))
}

/// A [`ResolvedBrand`] for a half of a split brand: anchored at its
/// file when it came from one, directory-less for an inline block.
fn resolved_brand(brand: quarto_brand::Brand, file: Option<PathBuf>) -> ResolvedBrand {
    match file {
        Some(file) => ResolvedBrand::from_file(brand, file),
        None => ResolvedBrand::new(brand, None),
    }
}

/// Read and parse one [`BrandRef`] into a split brand plus the file
/// it was read from (`None` for inline blocks).
///
/// The parse form is [`quarto_brand::UnifiedBrand`] — color values may
/// be plain strings or `{light:, dark:}` pairs — which is immediately
/// split into single-mode halves. This is the only place a brand is
/// deserialized; every consumer works with a half of the split.
/// How a `brand:` path string becomes the file to read.
///
/// `quarto-sass` sees the `brand:` value after the metadata merge and
/// does not know which file declared it, so the caller supplies the
/// resolution: `quarto-core` resolves against the declaring file through
/// its config-path resolver (`quarto_core::config_paths`), and
/// [`brand_base_dir`] is the plain "join onto one directory" form for
/// callers that have no provenance (tests, project-level reads).
pub type BrandPathResolver<'a> = dyn Fn(&Path) -> PathBuf + 'a;

/// A [`BrandPathResolver`] that joins relative paths onto `dir` and keeps
/// absolute paths as written.
pub fn brand_base_dir(dir: &Path) -> impl Fn(&Path) -> PathBuf + '_ {
    move |path: &Path| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            dir.join(path)
        }
    }
}

fn load_split_brand(
    brand_ref: &BrandRef,
    runtime: &dyn SystemRuntime,
    resolve_path: &BrandPathResolver<'_>,
) -> Result<(quarto_brand::SplitBrand, Option<PathBuf>), SassError> {
    match brand_ref {
        BrandRef::Path(rel_path) => {
            let full_path = resolve_path(rel_path);
            let bytes = runtime.file_read(&full_path).map_err(|e| {
                SassError::Io(std::io::Error::other(format!(
                    "reading brand file {}: {e}",
                    full_path.display()
                )))
            })?;
            let yaml = std::str::from_utf8(&bytes).map_err(|e| SassError::InvalidThemeConfig {
                message: format!("brand file {} is not valid UTF-8: {e}", full_path.display()),
                location: None,
            })?;
            let brand = quarto_brand::UnifiedBrand::from_yaml_str(yaml).map_err(brand_err)?;
            brand.validate().map_err(|e| {
                brand_validation_err(
                    e,
                    |path| locate_in_brand_yaml(yaml, &full_path, path),
                    Some(full_path.clone()),
                )
            })?;
            Ok((brand.split(), Some(full_path)))
        }
        BrandRef::Inline(value) => {
            let brand: quarto_brand::UnifiedBrand = serde_yaml::from_value((**value).clone())
                .map_err(|e| SassError::InvalidThemeConfig {
                    message: format!("inline brand block: {e}"),
                    location: None,
                })?;
            brand
                .validate()
                .map_err(|e| brand_validation_err(e, |_| None, None))?;
            Ok((brand.split(), None))
        }
    }
}

/// Whether the title-block SCSS layer should be included, per the
/// `title-block-style` option: `plain`, `none`, and `false` drop it
/// (Q1's `documentTitleScssLayer`); anything else — including absent
/// and unrecognized values — keeps it. Mirrors quarto-core's
/// `TitleBlockStyle` parsing (this crate sits below quarto-core, so
/// the two readers are deliberately duplicated; both are covered by
/// the P6 test matrix).
fn title_block_layer_enabled(config: &ConfigValue) -> bool {
    let Some(value) = config.get("title-block-style") else {
        return true;
    };
    if let Some(b) = value.as_bool() {
        return b;
    }
    match config_value_as_text(value).as_deref() {
        Some(s) => !matches!(s.to_lowercase().as_str(), "plain" | "none" | "false"),
        None => true,
    }
}

/// Extract the text content from a ConfigValue, handling both Scalar strings
/// and PandocInlines (which occur when document frontmatter values are parsed
/// as markdown by pampa).
fn config_value_as_text(value: &ConfigValue) -> Option<String> {
    value
        .as_str()
        .map(|s| s.to_string())
        .or_else(|| value.as_plain_text())
}

/// The per-variant brand references extracted from the `brand:` key
/// (bd-0pic6 phase C).
struct BrandRefs {
    light: Option<BrandRef>,
    dark: Option<BrandRef>,
    /// Whether `dark:` is the brand map's first key (or its only
    /// key) — Q1's fallback author-default rule when the `theme:` map
    /// doesn't decide (`format-html-info.ts::darkModeDefaultMetadata`).
    dark_first: bool,
}

/// Extract the per-variant [`BrandRef`]s from the value at the
/// `brand:` key, if any.
///
/// - String → light [`BrandRef::Path`] (the dark variant falls back
///   to it at the call site).
/// - Map with only `light`/`dark` keys → each half extracted as its
///   own single-brand value (path or inline block).
/// - Any other map → an inline (light) brand block.
/// - Null / absent → neither.
fn extract_brand_refs(value: Option<&ConfigValue>) -> Result<BrandRefs, SassError> {
    let none = BrandRefs {
        light: None,
        dark: None,
        dark_first: false,
    };
    let Some(value) = value else { return Ok(none) };
    if value.is_null() {
        return Ok(none);
    }

    if let Some(entries) = value.as_map_entries() {
        let light = entries.iter().find(|e| e.key == "light");
        let dark = entries.iter().find(|e| e.key == "dark");
        let other = entries.iter().any(|e| e.key != "light" && e.key != "dark");
        if (light.is_some() || dark.is_some()) && !other {
            return Ok(BrandRefs {
                light: match light {
                    Some(entry) => Some(extract_single_brand_ref(&entry.value)?),
                    None => None,
                },
                dark: match dark {
                    Some(entry) => Some(extract_single_brand_ref(&entry.value)?),
                    None => None,
                },
                dark_first: entries.first().is_some_and(|e| e.key == "dark"),
            });
        }
    }

    Ok(BrandRefs {
        light: Some(extract_single_brand_ref(value)?),
        dark: None,
        dark_first: false,
    })
}

/// Extract one [`BrandRef`] from a single brand value (a path string
/// or an inline brand block) — the halves of a `{light:, dark:}` pair
/// and the plain single-brand form both go through here.
fn extract_single_brand_ref(value: &ConfigValue) -> Result<BrandRef, SassError> {
    // Path form.
    if let Some(s) = config_value_as_text(value) {
        return Ok(BrandRef::Path(PathBuf::from(s)));
    }

    // Inline brand block: convert the typed ConfigValue back to a
    // serde_yaml::Value so we can hand it to serde_yaml::from_value
    // in `resolve`.
    if value.as_map_entries().is_some() {
        let yaml_value = config_value_to_yaml_value(value)?;
        validate_inline_brand(&yaml_value, value)?;
        return Ok(BrandRef::Inline(Box::new(yaml_value)));
    }

    // Scalar(Yaml::Hash) — synthesized in tests, or produced when the
    // metadata merge stage passes through a hash without lifting it
    // into ConfigValueKind::Map. Treat as inline.
    if value.as_array().is_none()
        && let yaml_value = config_value_to_yaml_value(value)?
    {
        // Only accept if the yaml_value is a mapping; bail otherwise.
        if matches!(yaml_value, serde_yaml::Value::Mapping(_)) {
            validate_inline_brand(&yaml_value, value)?;
            return Ok(BrandRef::Inline(Box::new(yaml_value)));
        }
    }

    Err(SassError::InvalidThemeConfig {
        message: "`brand:` must be a path string or a brand block (map)".to_string(),
        location: Some(value.source_info.clone()),
    })
}

/// Validate an inline brand block at extraction time, while the
/// `ConfigValue` tree — and with it each node's `source_info` — is
/// still in scope, so an invalid weight is reported with a span at the
/// offending node (bd-5fseopxy). Shape errors are deliberately left to
/// load time (`load_split_brand`) so they are reported once, through
/// the same path as the file form.
fn validate_inline_brand(yaml: &serde_yaml::Value, value: &ConfigValue) -> Result<(), SassError> {
    let Ok(brand) = serde_yaml::from_value::<quarto_brand::UnifiedBrand>(yaml.clone()) else {
        return Ok(());
    };
    brand.validate().map_err(|e| {
        brand_validation_err(
            e,
            |path| {
                // A `Scalar(Yaml::Hash)` block has no per-node
                // ConfigValues to walk; fall back to the whole block.
                locate_in_config_value(value, path).or_else(|| Some(value.source_info.clone()))
            },
            None,
        )
    })
}

/// Map a `Brand::validate` failure to its `SassError`, attaching the
/// span `locate` finds for the reported YAML path and the file the brand
/// was read from (`None` for inline blocks).
fn brand_validation_err(
    e: quarto_brand::BrandError,
    locate: impl FnOnce(&BrandPath) -> Option<SourceInfo>,
    brand_file: Option<PathBuf>,
) -> SassError {
    match e {
        quarto_brand::BrandError::InvalidFontWeight {
            path,
            value,
            reason,
        } => {
            let location = locate(&path);
            SassError::InvalidBrandFontWeight {
                path: path.to_string(),
                value,
                reason,
                location,
                brand_file,
            }
        }
        other => brand_err(other),
    }
}

/// Find the node at `path` in a brand file by re-parsing its text with
/// quarto-yaml. The resulting span is keyed by
/// `quarto_yaml::file_id_for_filename(brand_file)` — the same hash the
/// diagnostic layer re-derives from the path to register the file — so
/// `brand_file` must be passed exactly as it will be reported.
///
/// `None` when the text does not re-parse or the path does not resolve
/// (the diagnostic then renders span-less; never a wrong span).
fn locate_in_brand_yaml(text: &str, brand_file: &Path, path: &BrandPath) -> Option<SourceInfo> {
    let root = quarto_yaml::parse_file(text, &brand_file.to_string_lossy()).ok()?;
    let mut node = &root;
    for seg in path.segments() {
        node = match seg {
            BrandPathSegment::Key(k) => node.get_hash_value(k)?,
            BrandPathSegment::Index(i) => node.get_array_item(*i)?,
        };
    }
    Some(node.source_info.clone())
}

/// Find the node at `path` in an inline brand block's `ConfigValue`
/// tree; each node already carries the span of where it was written.
fn locate_in_config_value(root: &ConfigValue, path: &BrandPath) -> Option<SourceInfo> {
    let mut node = root;
    for seg in path.segments() {
        node = match seg {
            BrandPathSegment::Key(k) => node.get(k)?,
            BrandPathSegment::Index(i) => node.as_array()?.get(*i)?,
        };
    }
    Some(node.source_info.clone())
}

/// Convert a `ConfigValue` to a `serde_yaml::Value`, walking the
/// typed structure directly.
///
/// We do **not** round-trip via `serde_yaml::to_string(config_value)`
/// because `ConfigValue`'s `Serialize` impl emits the typed wrapper
/// (variant tags + `source_info` / `merge_op` metadata). The output
/// here is just the underlying YAML shape — what an unannotated YAML
/// parser would have produced — so downstream `serde_yaml::from_value`
/// can deserialize it into the brand types.
fn config_value_to_yaml_value(value: &ConfigValue) -> Result<serde_yaml::Value, SassError> {
    use quarto_pandoc_types::ConfigValueKind;
    Ok(match &value.value {
        ConfigValueKind::Scalar { yaml, .. } => yaml_rust_to_serde(yaml),
        ConfigValueKind::Path(s) | ConfigValueKind::Glob(s) | ConfigValueKind::Expr(s) => {
            serde_yaml::Value::String(s.clone())
        }
        ConfigValueKind::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(config_value_to_yaml_value(item)?);
            }
            serde_yaml::Value::Sequence(out)
        }
        ConfigValueKind::Map(entries) => {
            let mut map = serde_yaml::Mapping::new();
            for entry in entries {
                map.insert(
                    serde_yaml::Value::String(entry.key.clone()),
                    config_value_to_yaml_value(&entry.value)?,
                );
            }
            serde_yaml::Value::Mapping(map)
        }
        ConfigValueKind::PandocInlines(_) => {
            // Only reachable via an explicit `!md` tag: untagged
            // strings under `brand:` stay `Scalar` thanks to the
            // brand-subtree annotation in pampa's `meta_annotations`
            // (bd-vk4olgv6). Honor the author's tag with the
            // plain-text projection rather than failing the render;
            // the merged metadata tree keeps the rich inlines for
            // metadata-level consumers.
            serde_yaml::Value::String(value.as_plain_text().unwrap_or_default())
        }
        ConfigValueKind::PandocBlocks(_) => {
            return Err(SassError::InvalidThemeConfig {
                message: "brand values must be plain YAML; multi-block `!md` markdown has no \
                          scalar projection — use single-paragraph markdown or a plain string"
                    .to_string(),
                location: Some(value.source_info.clone()),
            });
        }
    })
}

fn yaml_rust_to_serde(yaml: &yaml_rust2::Yaml) -> serde_yaml::Value {
    use yaml_rust2::Yaml;
    match yaml {
        // `serde_yaml::Number` doesn't have a fallible `from_f64`, so
        // we attempt the parse and fall back to a string for NaN/Inf.
        Yaml::Real(s) => match s.parse::<f64>() {
            Ok(f) if f.is_finite() => serde_yaml::Value::Number(f.into()),
            _ => serde_yaml::Value::String(s.clone()),
        },
        Yaml::Integer(i) => serde_yaml::Value::Number((*i).into()),
        Yaml::String(s) => serde_yaml::Value::String(s.clone()),
        Yaml::Boolean(b) => serde_yaml::Value::Bool(*b),
        Yaml::Array(items) => {
            serde_yaml::Value::Sequence(items.iter().map(yaml_rust_to_serde).collect())
        }
        Yaml::Hash(hash) => {
            let mut map = serde_yaml::Mapping::new();
            for (k, v) in hash {
                map.insert(yaml_rust_to_serde(k), yaml_rust_to_serde(v));
            }
            serde_yaml::Value::Mapping(map)
        }
        Yaml::Alias(_) | Yaml::BadValue => serde_yaml::Value::Null,
        Yaml::Null => serde_yaml::Value::Null,
    }
}

/// Adaptive highlight styles: bare names that resolve to a
/// variant-specific palette. Matches Quarto 1's `isAdaptiveTheme`
/// list (`src/quarto-core/text-highlighting.ts`); each name has a
/// vendored `<name>-light.theme` / `<name>-dark.theme` pair in
/// `resources/pandoc/highlight-styles/` (see that directory's README
/// for the keep-in-sync rule).
pub(crate) const ADAPTIVE_HIGHLIGHT_STYLES: &[&str] = &[
    "a11y",
    "arrow",
    "atom-one",
    "ayu",
    "breeze",
    "github",
    "gruvbox",
    "monochrome",
];

/// Resolve an adaptive highlight-style name for a variant's darkness;
/// non-adaptive names pass through unchanged (unknown ones fall back
/// to the default palette at compile time, with a stage-side warning).
pub fn resolve_adaptive_highlight(name: &str, dark: bool) -> String {
    if ADAPTIVE_HIGHLIGHT_STYLES.contains(&name) {
        format!("{name}-{}", if dark { "dark" } else { "light" })
    } else {
        name.to_string()
    }
}

/// Darkness of a variant judged by its built-in themes (any dark
/// Bootswatch theme ⇒ dark), falling back to `fallback` when the list
/// has no built-ins (custom-SCSS-only variants can't be judged
/// statically — Q1 greps the compiled CSS's darkness sentinel, which
/// isn't available before the compile this decision feeds).
fn builtin_darkness(themes: &[ThemeSpec], fallback: bool) -> bool {
    let mut saw_builtin = false;
    let mut any_dark = false;
    for spec in themes {
        if let ThemeSpec::BuiltIn(b) = spec {
            saw_builtin = true;
            any_dark |= b.is_dark();
        }
    }
    if saw_builtin { any_dark } else { fallback }
}

/// The syntax-highlight request of a reveal.js deck.
///
/// A deck has one theme, and whether that theme is dark is known only
/// once its SCSS compiles (a user `.scss` theme can set any
/// background). So a deck carries a palette for each case and the
/// compiled bundle picks one from the slide background, as Quarto 1's
/// deck theme does for its own dark-or-light choices.
///
/// With no `syntax-highlighting:` / `highlight-style:` key a deck gets
/// Quarto 1's default, the adaptive `arrow` pair. The HTML path keeps
/// q2's own `default` palette; this type is used by decks only.
#[derive(Debug, Clone, PartialEq)]
pub struct RevealHighlightStyle {
    /// Palette for a deck whose background is light.
    pub light: HighlightStyle,
    /// Palette for a deck whose background is dark.
    pub dark: HighlightStyle,
    /// Whether the palette's canvas color becomes the code block
    /// background. Quarto 1 does this for a single-variant palette
    /// named as a scalar (`highlight-style: monokai`) and not for an
    /// adaptive name or a `{light:, dark:}` map.
    pub canvas: bool,
}

/// Quarto 1's default highlight style, for decks.
const REVEAL_DEFAULT_HIGHLIGHT: &str = "arrow";

impl Default for RevealHighlightStyle {
    fn default() -> Self {
        Self::from_name(REVEAL_DEFAULT_HIGHLIGHT)
    }
}

impl RevealHighlightStyle {
    /// The request for a scalar style name: an adaptive name resolves
    /// to its light and dark halves, any other name serves both.
    pub fn from_name(name: &str) -> Self {
        Self::from_scalar(name, None)
    }

    fn from_scalar(name: &str, location: Option<SourceInfo>) -> Self {
        let light = resolve_adaptive_highlight(name, false);
        let dark = resolve_adaptive_highlight(name, true);
        let canvas = light == dark;
        Self {
            light: HighlightStyle {
                name: light,
                location: location.clone(),
            },
            dark: HighlightStyle {
                name: dark,
                location,
            },
            canvas,
        }
    }

    /// Read a deck's request from its merged metadata. The key
    /// precedence and value shapes are those of the HTML path
    /// (`syntax-highlighting:` first, then `highlight-style:`; a scalar
    /// or a `{light:, dark:}` map). A missing half of a map keeps the
    /// default palette for that half.
    pub fn from_config_value(config: &ConfigValue) -> Result<Self, SassError> {
        let Some((key, value)) = ["syntax-highlighting", "highlight-style"]
            .into_iter()
            .find_map(|key| config.get(key).map(|value| (key, value)))
        else {
            return Ok(Self::default());
        };
        if value.is_null() {
            return Ok(Self::default());
        }

        let half = |value: &ConfigValue, dark: bool| -> Result<HighlightStyle, SassError> {
            let Some(name) = config_value_as_text(value) else {
                return Err(SassError::InvalidThemeConfig {
                    message: format!("`{key}:` entries must be strings"),
                    location: Some(value.source_info.clone()),
                });
            };
            Ok(HighlightStyle {
                name: resolve_adaptive_highlight(&name, dark),
                location: Some(value.source_info.clone()),
            })
        };

        if let Some(pair) = light_dark_pair(value) {
            let mut style = Self::default();
            if let Some(light_value) = pair.light {
                style.light = half(light_value, false)?;
            }
            if let Some((dark_value, _key_source)) = pair.dark {
                style.dark = half(dark_value, true)?;
            }
            return Ok(style);
        }

        let Some(name) = config_value_as_text(value) else {
            return Err(SassError::InvalidThemeConfig {
                message: format!(
                    "`{key}:` must be a string or a map with only \
                     `light:`/`dark:` keys"
                ),
                location: Some(value.source_info.clone()),
            });
        };
        Ok(Self::from_scalar(&name, Some(value.source_info.clone())))
    }
}

/// Parse the `syntax-highlighting:` key — or its deprecated alias
/// `highlight-style:`, consulted only when the former is absent, as in
/// the Typst filter's `declared_style` (GH #1035) — (scalar or
/// `{light:, dark:}` map) into per-variant [`HighlightStyle`] entries
/// on `result` (bd-0pic6 phase B).
///
/// Adaptive-name resolution: with a theme pair, each half's ROLE
/// decides (the quarto-web shape darkens a cosmo base via custom
/// SCSS, so built-in darkness would mislead); for a single-variant
/// config the built-in themes decide (`theme: darkly` + `a11y` →
/// `a11y-dark`).
fn parse_highlight_style(config: &ConfigValue, result: &mut ThemeConfig) -> Result<(), SassError> {
    let Some((key, value)) = ["syntax-highlighting", "highlight-style"]
        .into_iter()
        .find_map(|key| config.get(key).map(|value| (key, value)))
    else {
        return Ok(());
    };
    if value.is_null() {
        return Ok(());
    }

    let has_pair = result.dark.is_some();
    let light_is_dark = if has_pair {
        false
    } else {
        builtin_darkness(&result.themes, false)
    };

    if let Some(pair) = light_dark_pair(value) {
        if let Some(light_value) = pair.light {
            let Some(name) = config_value_as_text(light_value) else {
                return Err(SassError::InvalidThemeConfig {
                    message: format!("`{key}:` entries must be strings"),
                    location: Some(light_value.source_info.clone()),
                });
            };
            result.highlight_style = Some(HighlightStyle {
                name: resolve_adaptive_highlight(&name, light_is_dark),
                location: Some(light_value.source_info.clone()),
            });
        }
        if let Some((dark_value, _key_source)) = pair.dark {
            let Some(name) = config_value_as_text(dark_value) else {
                return Err(SassError::InvalidThemeConfig {
                    message: format!("`{key}:` entries must be strings"),
                    location: Some(dark_value.source_info.clone()),
                });
            };
            // A dark highlight palette needs a dark theme variant to
            // ride on. Without one it is held in reserve: a dark
            // variant synthesized later from unified-brand content
            // (`resolve_variants`) picks it up from
            // `deferred_dark_highlight`.
            let hs = HighlightStyle {
                name: resolve_adaptive_highlight(&name, true),
                location: Some(dark_value.source_info.clone()),
            };
            if let Some(dark_half) = result.dark.as_mut() {
                dark_half.highlight_style = Some(hs);
            } else {
                result.deferred_dark_highlight = Some(hs);
            }
        }
        return Ok(());
    }

    let Some(name) = config_value_as_text(value) else {
        return Err(SassError::InvalidThemeConfig {
            message: format!(
                "`{key}:` must be a string or a map with only \
                 `light:`/`dark:` keys"
            ),
            location: Some(value.source_info.clone()),
        });
    };
    result.highlight_style = Some(HighlightStyle {
        name: resolve_adaptive_highlight(&name, light_is_dark),
        location: Some(value.source_info.clone()),
    });
    let dark_hs = HighlightStyle {
        name: resolve_adaptive_highlight(&name, true),
        location: Some(value.source_info.clone()),
    };
    if let Some(dark_half) = result.dark.as_mut() {
        dark_half.highlight_style = Some(dark_hs);
    } else {
        // Held in reserve for a dark variant synthesized from
        // unified-brand content (`resolve_variants`).
        result.deferred_dark_highlight = Some(dark_hs);
    }
    Ok(())
}

/// The recognized halves of a `theme: {light: …, dark: …}` map.
///
/// Produced by [`light_dark_pair`]; consumed by
/// [`ThemeConfig::from_config_value`]'s pair branch.
struct LightDarkPair<'a> {
    /// The `light:` entry's value, if present.
    light: Option<&'a ConfigValue>,
    /// The `dark:` entry's value and its key's location, if present.
    dark: Option<(&'a ConfigValue, SourceInfo)>,
    /// Whether `dark:` is the map's first key (or its only key) —
    /// Q1's key-order rule for the author-default variant
    /// (`format-html-info.ts::darkModeDefaultMetadata`). Meaningful
    /// only when `dark` is `Some`.
    dark_first: bool,
}

/// Detect Q1's dual-theme pair form: a **non-empty** map whose keys
/// are only `light`/`dark` (at least one present). Mirrors the shape
/// check `extract_brand_ref` applies to `brand:` maps. Returns `None`
/// for every other value — including an empty map or a map with extra
/// keys, which stay invalid-config errors downstream.
fn light_dark_pair(value: &ConfigValue) -> Option<LightDarkPair<'_>> {
    let entries = value.as_map_entries()?;
    if entries.is_empty() || entries.iter().any(|e| e.key != "light" && e.key != "dark") {
        return None;
    }
    Some(LightDarkPair {
        light: entries.iter().find(|e| e.key == "light").map(|e| &e.value),
        dark: entries
            .iter()
            .find(|e| e.key == "dark")
            .map(|e| (&e.value, e.key_source.clone())),
        dark_first: entries.first().is_some_and(|e| e.key == "dark"),
    })
}

/// Theme names that contribute no layer and are skipped by
/// [`extract_theme_specs`] (GH #1036):
///
/// - `quarto-1-default` — plain Bootstrap, which is what `default` and an
///   absent `theme:` meant in Quarto 1.
/// - `pandoc` — in Quarto 1, a Pandoc-style page without Bootstrap.
///   Quarto 2 does not implement that page yet (it needs a different
///   HTML pipeline), so the entry is ignored and the page gets plain
///   Bootstrap; [`ignored_pandoc_themes`] reports the entries so
///   quarto-core can warn (Q-14-12).
fn is_layerless_theme_name(s: &str) -> bool {
    s.eq_ignore_ascii_case("quarto-1-default") || is_pandoc_theme_name(s)
}

fn is_pandoc_theme_name(s: &str) -> bool {
    s.eq_ignore_ascii_case("pandoc")
}

/// Locations of every `pandoc` entry in the format-flattened `theme:`
/// value: the scalar, array items, and either half of a
/// `light:`/`dark:` pair. Those entries are ignored when the theme is
/// compiled (see [`is_layerless_theme_name`]); quarto-sass only
/// reports them, and `CompileThemeCssStage` turns each one into a
/// Q-14-12 warning (the same split as Q-14-5).
pub fn ignored_pandoc_themes(config: &ConfigValue) -> Vec<SourceInfo> {
    fn collect(value: &ConfigValue, out: &mut Vec<SourceInfo>) {
        if let Some(s) = config_value_as_text(value) {
            if is_pandoc_theme_name(&s) {
                out.push(value.source_info.clone());
            }
        } else if let Some(items) = value.as_array() {
            for item in items {
                if config_value_as_text(item).is_some_and(|s| is_pandoc_theme_name(&s)) {
                    out.push(item.source_info.clone());
                }
            }
        }
    }

    let mut out = Vec::new();
    let Some(value) = config.get("theme") else {
        return out;
    };
    match light_dark_pair(value) {
        Some(pair) => {
            if let Some(light) = pair.light {
                collect(light, &mut out);
            }
            if let Some((dark, _)) = pair.dark {
                collect(dark, &mut out);
            }
        }
        None => collect(value, &mut out),
    }
    out
}

/// Extract theme specifications from a ConfigValue.
///
/// Handles both string and array formats. Theme values from document
/// frontmatter may arrive as PandocInlines (parsed as markdown by pampa),
/// while values from `_quarto.yml` / `_metadata.yml` arrive as Scalar strings.
/// Both are handled transparently.
fn extract_theme_specs(value: &ConfigValue) -> Result<Vec<(ThemeSpec, SourceInfo)>, SassError> {
    // Handle string value (single theme) — covers both Scalar and PandocInlines
    if let Some(s) = config_value_as_text(value) {
        if is_layerless_theme_name(&s) {
            return Ok(Vec::new());
        }
        let spec = ThemeSpec::parse(&s).map_err(|e| e.with_location(value.source_info.clone()))?;
        return Ok(vec![(spec, value.source_info.clone())]);
    }

    // Handle array value (multiple themes)
    if let Some(items) = value.as_array() {
        let mut specs = Vec::with_capacity(items.len());
        for item in items {
            if let Some(s) = config_value_as_text(item) {
                if is_layerless_theme_name(&s) {
                    continue;
                }
                specs.push((
                    ThemeSpec::parse(&s).map_err(|e| e.with_location(item.source_info.clone()))?,
                    item.source_info.clone(),
                ));
            } else {
                return Err(SassError::InvalidThemeConfig {
                    message: "theme array must contain only strings".to_string(),
                    location: Some(value.source_info.clone()),
                });
            }
        }
        return Ok(specs);
    }

    // Neither string nor array - invalid. (The `light:`/`dark:` map
    // form is recognized before this function is reached; a map
    // arriving here has extra keys, is empty, or is nested inside a
    // pair's half.)
    Err(SassError::InvalidThemeConfig {
        message: "theme must be a string or array of strings, \
                  or a map with only `light:`/`dark:` keys"
            .to_string(),
        location: Some(value.source_info.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValueKind};
    use quarto_source_map::SourceInfo;
    use yaml_rust2::Yaml;

    /// Helper to create an empty config (no theme)
    fn empty_config() -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Map(vec![]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    // === ThemeConfig tests ===

    #[test]
    fn test_theme_config_default_bootstrap() {
        let config = ThemeConfig::default_bootstrap();
        assert!(config.themes.is_empty());
        assert!(config.minified);
        assert!(!config.has_themes());
        assert!(config.title_block_layer);
    }

    /// Helper: a config map with a single scalar entry.
    fn config_with_scalar(key: &str, value: Yaml) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Map(vec![ConfigMapEntry {
                key: key.to_string(),
                key_source: SourceInfo::for_test(),
                value: ConfigValue {
                    value: ConfigValueKind::scalar(value),
                    source_info: SourceInfo::for_test(),
                    merge_op: quarto_pandoc_types::MergeOp::Concat,
                },
            }]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    #[test]
    fn test_title_block_layer_flag_matrix() {
        // bd-gx9cic8z P6: plain / none / false drop the layer; the
        // default, unknown values (incl. Q1's unsupported
        // `manuscript`), and `true` keep it.
        let keep = |cfg: &ConfigValue| {
            ThemeConfig::from_config_value(cfg)
                .unwrap()
                .title_block_layer
        };
        assert!(keep(&empty_config()));
        for (val, expect) in [
            ("plain", false),
            ("none", false),
            ("default", true),
            ("manuscript", true),
        ] {
            assert_eq!(
                keep(&config_with_scalar(
                    "title-block-style",
                    Yaml::String(val.to_string())
                )),
                expect,
                "title-block-style: {val}"
            );
        }
        assert!(!keep(&config_with_scalar(
            "title-block-style",
            Yaml::Boolean(false)
        )));
        assert!(keep(&config_with_scalar(
            "title-block-style",
            Yaml::Boolean(true)
        )));
    }

    #[test]
    fn test_theme_config_new() {
        let themes = vec![
            ThemeSpec::parse("cosmo").unwrap(),
            ThemeSpec::parse("custom.scss").unwrap(),
        ];
        let config = ThemeConfig::new(themes, false);

        assert_eq!(config.themes.len(), 2);
        assert!(!config.minified);
        assert!(config.has_themes());
    }

    // === from_config_value tests ===

    #[test]
    fn test_from_config_value_string_builtin() {
        let config = flattened_config_with_theme_string("cosmo");
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_builtin());
        assert_eq!(
            theme_config.themes[0].as_builtin(),
            Some(crate::themes::BuiltInTheme::Cosmo)
        );
        assert!(theme_config.minified);
    }

    #[test]
    fn test_from_config_value_string_custom() {
        let config = flattened_config_with_theme_string("custom.scss");
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_custom());
        assert_eq!(
            theme_config.themes[0].as_custom().map(|p| p.to_str()),
            Some(Some("custom.scss"))
        );
    }

    #[test]
    fn test_from_config_value_array_single() {
        let config = flattened_config_with_theme_array(&["darkly"]);
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_builtin());
    }

    #[test]
    fn test_from_config_value_array_multiple() {
        let config = flattened_config_with_theme_array(&["cosmo", "custom.scss"]);
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes.len(), 2);
        assert!(theme_config.themes[0].is_builtin());
        assert!(theme_config.themes[1].is_custom());
    }

    #[test]
    fn test_from_config_value_empty_config() {
        let config = empty_config();
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes, vec![ThemeSpec::BuiltIn(DEFAULT_THEME)]);
    }

    #[test]
    fn test_from_config_value_null_theme() {
        let theme_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::Null),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let theme_config = ThemeConfig::from_config_value(&config).unwrap();
        assert_eq!(theme_config.themes, vec![ThemeSpec::BuiltIn(DEFAULT_THEME)]);
    }

    #[test]
    fn test_from_config_value_unknown_theme() {
        let config = flattened_config_with_theme_string("nonexistent");
        let result = ThemeConfig::from_config_value(&config);

        assert!(result.is_err());
        match result {
            Err(SassError::UnknownTheme { name, .. }) => assert_eq!(name, "nonexistent"),
            _ => panic!("Expected UnknownTheme error"),
        }
    }

    #[test]
    fn test_from_config_value_invalid_type() {
        // Create config with theme as a map (invalid)
        let theme_value = ConfigValue {
            value: ConfigValueKind::Map(vec![]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let result = ThemeConfig::from_config_value(&config);
        assert!(result.is_err());
        match result {
            Err(SassError::InvalidThemeConfig { message, .. }) => {
                assert!(message.contains("string or array"));
            }
            _ => panic!("Expected InvalidThemeConfig error"),
        }
    }

    #[test]
    fn test_from_config_value_array_with_non_string() {
        let items = vec![
            ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String("cosmo".to_string())),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
            ConfigValue {
                value: ConfigValueKind::scalar(Yaml::Integer(42)),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
        ];

        let theme_value = ConfigValue {
            value: ConfigValueKind::Array(items),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let result = ThemeConfig::from_config_value(&config);
        assert!(result.is_err());
        match result {
            Err(SassError::InvalidThemeConfig { message, .. }) => {
                assert!(message.contains("only strings"));
            }
            _ => panic!("Expected InvalidThemeConfig error"),
        }
    }

    // === theme_specs accessor test ===

    #[test]
    fn test_theme_specs() {
        let config = flattened_config_with_theme_array(&["cosmo", "flatly"]);
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        let specs = theme_config.theme_specs();
        assert_eq!(specs.len(), 2);
        assert!(specs[0].is_builtin());
        assert!(specs[1].is_builtin());
    }

    // === PandocInlines tests (document frontmatter parsed by pampa) ===

    #[test]
    fn test_from_config_value_pandoc_inlines_theme() {
        use quarto_pandoc_types::inline::{Inline, Str};

        // Simulate pampa parsing `theme: cosmo` as PandocInlines
        let str_node = Inline::Str(Str {
            text: "cosmo".to_string(),
            source_info: SourceInfo::for_test(),
        });
        let theme_value = ConfigValue::new_inlines(vec![str_node], SourceInfo::for_test());

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let theme_config = ThemeConfig::from_config_value(&config).unwrap();
        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_builtin());
        assert_eq!(
            theme_config.themes[0].as_builtin(),
            Some(crate::themes::BuiltInTheme::Cosmo)
        );
    }

    // === Flattened config helpers (post-MetadataMergeStage format) ===

    /// Helper to create a flattened config with theme at top level (string).
    /// This is the format produced by MetadataMergeStage: `{ theme: "darkly" }`
    fn flattened_config_with_theme_string(theme: &str) -> ConfigValue {
        let theme_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String(theme.to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Helper to create a flattened config with theme at top level (array).
    /// This is the format produced by MetadataMergeStage: `{ theme: ["cosmo", "custom.scss"] }`
    fn flattened_config_with_theme_array(themes: &[&str]) -> ConfigValue {
        let items: Vec<ConfigValue> = themes
            .iter()
            .map(|s| ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String(s.to_string())),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            })
            .collect();

        let theme_value = ConfigValue {
            value: ConfigValueKind::Array(items),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    // === Flattened config tests (post-MetadataMergeStage) ===

    #[test]
    fn test_from_flattened_config_single_theme() {
        let config = flattened_config_with_theme_string("darkly");
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_builtin());
        assert_eq!(
            theme_config.themes[0].as_builtin(),
            Some(crate::themes::BuiltInTheme::Darkly)
        );
        assert!(theme_config.minified);
    }

    #[test]
    fn test_from_flattened_config_array_theme() {
        let config = flattened_config_with_theme_array(&["cosmo", "custom.scss"]);
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes.len(), 2);
        assert!(theme_config.themes[0].is_builtin());
        assert_eq!(
            theme_config.themes[0].as_builtin(),
            Some(crate::themes::BuiltInTheme::Cosmo)
        );
        assert!(theme_config.themes[1].is_custom());
    }

    #[test]
    fn test_from_flattened_config_no_theme() {
        let config = empty_config();
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert_eq!(theme_config.themes, vec![ThemeSpec::BuiltIn(DEFAULT_THEME)]);
    }

    #[test]
    fn test_theme_none_sets_suppress_bootstrap_flag() {
        // `theme: none` is a Q1-compatible sentinel: it suppresses Bootstrap
        // entirely and asks the caller to emit a minimal CSS fallback (or
        // none at all). It must not be parsed as a BuiltInTheme.
        let config = flattened_config_with_theme_string("none");
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        assert!(theme_config.suppress_bootstrap);
        assert!(theme_config.themes.is_empty());
        assert!(!theme_config.has_themes());
    }

    #[test]
    fn test_theme_none_is_case_insensitive() {
        // YAML bare `None`, `NONE`, `None` should all map to the sentinel.
        for name in ["none", "None", "NONE"] {
            let config = flattened_config_with_theme_string(name);
            let theme_config = ThemeConfig::from_config_value(&config)
                .unwrap_or_else(|e| panic!("{name} should parse: {e:?}"));
            assert!(
                theme_config.suppress_bootstrap,
                "{name} should set suppress_bootstrap"
            );
        }
    }

    #[test]
    fn test_default_theme_config_does_not_suppress_bootstrap() {
        // A plain missing-theme config must NOT set suppress_bootstrap, so
        // the caller compiles the default Bootstrap+Quarto layer.
        let config = empty_config();
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();
        assert!(!theme_config.suppress_bootstrap);
    }

    #[test]
    fn test_from_flattened_config_null_theme() {
        let theme_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::Null),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let theme_config = ThemeConfig::from_config_value(&config).unwrap();
        assert_eq!(theme_config.themes, vec![ThemeSpec::BuiltIn(DEFAULT_THEME)]);
    }

    // === Source-location propagation tests (bd-pgczr) ===
    //
    // These guard that the SourceInfo carried by the offending
    // ConfigValue makes it onto SassError::InvalidThemeConfig.location,
    // which downstream uses to render an ariadne span pointing at the
    // offending key in _quarto.yml.

    /// `theme:` set to a map (the unsupported `light:/dark:` shape)
    /// must produce a SassError carrying the offending value's
    /// SourceInfo, not None.
    #[test]
    fn test_invalid_theme_map_carries_location() {
        // Distinctive offsets so we can assert the right source_info
        // propagated (not just any non-default value).
        let theme_source = SourceInfo::original(quarto_source_map::FileId(7), 100, 200);

        let theme_value = ConfigValue {
            value: ConfigValueKind::Map(vec![]),
            source_info: theme_source.clone(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        match ThemeConfig::from_config_value(&config) {
            Err(SassError::InvalidThemeConfig { message, location }) => {
                assert!(message.contains("string or array"));
                assert_eq!(
                    location.as_ref(),
                    Some(&theme_source),
                    "expected location to carry the offending value's source_info",
                );
            }
            other => panic!("expected InvalidThemeConfig error, got: {:?}", other),
        }
    }

    /// `theme: [<non-string>]` must produce a SassError carrying the
    /// offending *array's* SourceInfo.
    #[test]
    fn test_invalid_theme_array_carries_location() {
        let theme_source = SourceInfo::original(quarto_source_map::FileId(7), 300, 400);

        let items = vec![
            ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String("cosmo".to_string())),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
            ConfigValue {
                value: ConfigValueKind::scalar(Yaml::Integer(42)),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
        ];

        let theme_value = ConfigValue {
            value: ConfigValueKind::Array(items),
            source_info: theme_source.clone(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };

        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        match ThemeConfig::from_config_value(&config) {
            Err(SassError::InvalidThemeConfig { message, location }) => {
                assert!(message.contains("only strings"));
                assert_eq!(location.as_ref(), Some(&theme_source));
            }
            other => panic!("expected InvalidThemeConfig error, got: {:?}", other),
        }
    }

    // === Source-location propagation for UnknownTheme (bd-1pwy8) ===

    /// A `theme: <unknown name>` value (scalar) must surface a
    /// SassError::UnknownTheme carrying the offending value's
    /// SourceInfo. Without this, the diagnostic falls back to a
    /// span-less "SASS error" line at the CLI.
    #[test]
    fn test_unknown_theme_scalar_carries_location() {
        let theme_source = SourceInfo::original(quarto_source_map::FileId(7), 500, 510);

        let theme_value = ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String("nosuchtheme".to_string())),
            source_info: theme_source.clone(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };
        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        match ThemeConfig::from_config_value(&config) {
            Err(SassError::UnknownTheme { name, location }) => {
                assert_eq!(name, "nosuchtheme");
                assert_eq!(
                    location.as_ref(),
                    Some(&theme_source),
                    "expected scalar value's source_info to propagate",
                );
            }
            other => panic!("expected UnknownTheme error, got: {:?}", other),
        }
    }

    /// `theme: [<unknown>, cosmo]` — when an array item is an
    /// unknown built-in name, the *item's* source_info should
    /// propagate (not the array's), so the diagnostic points at
    /// the offending element.
    #[test]
    fn test_unknown_theme_in_array_carries_item_location() {
        let item_source = SourceInfo::original(quarto_source_map::FileId(7), 600, 610);

        let items = vec![
            ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String("nosuchtheme".to_string())),
                source_info: item_source.clone(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
            ConfigValue {
                value: ConfigValueKind::scalar(Yaml::String("cosmo".to_string())),
                source_info: SourceInfo::for_test(),
                merge_op: quarto_pandoc_types::MergeOp::Concat,
            },
        ];
        let theme_value = ConfigValue {
            value: ConfigValueKind::Array(items),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };
        let root_entry = ConfigMapEntry {
            key: "theme".to_string(),
            key_source: SourceInfo::for_test(),
            value: theme_value,
        };
        let config = ConfigValue {
            value: ConfigValueKind::Map(vec![root_entry]),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        };

        match ThemeConfig::from_config_value(&config) {
            Err(SassError::UnknownTheme { name, location }) => {
                assert_eq!(name, "nosuchtheme");
                assert_eq!(location.as_ref(), Some(&item_source));
            }
            other => panic!("expected UnknownTheme error, got: {:?}", other),
        }
    }

    // === Quarto 1's `default` / `pandoc` theme names (GH #1036) ===

    #[test]
    fn test_quarto_1_default_and_pandoc_themes_contribute_no_layer() {
        // `quarto-1-default` is plain Bootstrap; `pandoc` is ignored (with a
        // Q-14-12 warning from quarto-core). Either way the compile
        // sees no theme layer and Bootstrap stays on.
        for name in ["quarto-1-default", "Quarto-1-Default", "pandoc", "PANDOC"] {
            let config = ThemeConfig::from_config_value(&flattened_config_with_theme_string(name))
                .unwrap_or_else(|e| panic!("theme: {name} should parse, got {e:?}"));
            assert!(config.themes.is_empty(), "theme: {name}");
            assert!(config.theme_locations.is_empty(), "theme: {name}");
            assert!(!config.suppress_bootstrap, "theme: {name}");
        }
    }

    #[test]
    fn test_quarto_1_default_and_pandoc_skipped_in_arrays_and_pairs() {
        let config = ThemeConfig::from_config_value(&config_with_theme_value(array_value(&[
            "quarto-1-default",
            "custom.scss",
            "pandoc",
        ])))
        .unwrap();
        assert_eq!(
            config.themes,
            vec![ThemeSpec::Custom(PathBuf::from("custom.scss"))]
        );
        assert_eq!(config.theme_locations.len(), 1);

        let config = ThemeConfig::from_config_value(&config_with_theme_value(map_value(vec![
            map_entry("light", scalar_value("quarto-1-default")),
            map_entry("dark", scalar_value("darkly")),
        ])))
        .unwrap();
        assert!(config.themes.is_empty());
        let dark = config.dark.expect("dark variant");
        assert_eq!(
            dark.themes,
            vec![ThemeSpec::BuiltIn(crate::themes::BuiltInTheme::Darkly)]
        );
    }

    #[test]
    fn test_ignored_pandoc_themes_reports_each_entry() {
        let loc = |n| SourceInfo::original(quarto_source_map::FileId(3), n, n + 6);
        let at = |s: &str, n| ConfigValue {
            source_info: loc(n),
            ..scalar_value(s)
        };

        assert_eq!(
            ignored_pandoc_themes(&config_with_theme_value(at("pandoc", 10))),
            vec![loc(10)]
        );
        let array = ConfigValue {
            value: ConfigValueKind::Array(vec![at("cosmo", 20), at("pandoc", 30)]),
            ..scalar_value("")
        };
        assert_eq!(
            ignored_pandoc_themes(&config_with_theme_value(array)),
            vec![loc(30)]
        );
        let pair = map_value(vec![
            map_entry("light", at("pandoc", 40)),
            map_entry("dark", at("Pandoc", 50)),
        ]);
        assert_eq!(
            ignored_pandoc_themes(&config_with_theme_value(pair)),
            vec![loc(40), loc(50)]
        );

        assert!(
            ignored_pandoc_themes(&config_with_theme_value(scalar_value("default"))).is_empty()
        );
        assert!(ignored_pandoc_themes(&empty_config()).is_empty());
    }

    // === Light/dark theme map tests (bd-0pic6 epic, phase A1) ===
    //
    // Q1's `theme: {light: […], dark: […]}` map form. Both halves are
    // parsed: the light half fills the top-level fields, the dark half
    // becomes `ThemeConfig::dark` (specs, per-entry locations, `none`
    // sentinel, key-order `is_default`, and the `dark:` key's own
    // location for diagnostics). Maps with keys other than
    // `light`/`dark` stay Q-14-1 errors.

    /// Compact scalar ConfigValue builder for map-form tests.
    fn scalar_value(s: &str) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::scalar(Yaml::String(s.to_string())),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Compact string-array ConfigValue builder for map-form tests.
    fn array_value(items: &[&str]) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Array(items.iter().map(|s| scalar_value(s)).collect()),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Map entry with a default (for_test) key source.
    fn map_entry(key: &str, value: ConfigValue) -> ConfigMapEntry {
        ConfigMapEntry {
            key: key.to_string(),
            key_source: SourceInfo::for_test(),
            value,
        }
    }

    /// A map-kind ConfigValue from entries.
    fn map_value(entries: Vec<ConfigMapEntry>) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Map(entries),
            source_info: SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::MergeOp::Concat,
        }
    }

    /// Root config `{ theme: <value> }` (post-MetadataMergeStage shape).
    fn config_with_theme_value(theme_value: ConfigValue) -> ConfigValue {
        map_value(vec![map_entry("theme", theme_value)])
    }

    #[test]
    fn test_theme_map_light_dark_parses_both_halves() {
        // The canonical shape: both halves are lists. The light list
        // becomes the top-level specs; the dark list is parsed into
        // `ThemeConfig::dark` with per-entry locations and the dark
        // key's own location for diagnostics.
        let dark_key_source = SourceInfo::original(quarto_source_map::FileId(9), 40, 44);
        let theme_value = map_value(vec![
            map_entry("light", array_value(&["custom.scss", "cosmo"])),
            ConfigMapEntry {
                key: "dark".to_string(),
                key_source: dark_key_source.clone(),
                value: array_value(&["dark.scss"]),
            },
        ]);

        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert_eq!(theme_config.themes.len(), 2);
        assert!(theme_config.themes[0].is_custom());
        assert_eq!(
            theme_config.themes[0].as_custom().and_then(|p| p.to_str()),
            Some("custom.scss")
        );
        assert!(theme_config.themes[1].is_builtin());
        assert!(!theme_config.suppress_bootstrap);
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert_eq!(
            dark.key_location.as_ref(),
            Some(&dark_key_source),
            "dark.key_location should carry the dark entry's key source",
        );
        assert_eq!(dark.themes.len(), 1, "dark half spec list parsed");
        assert!(dark.themes[0].is_custom());
        assert_eq!(
            dark.themes[0].as_custom().and_then(|p| p.to_str()),
            Some("dark.scss")
        );
        assert_eq!(dark.theme_locations.len(), 1);
        assert!(dark.theme_locations[0].is_some());
        assert!(!dark.suppress_bootstrap);
        assert!(!dark.is_default, "light listed first ⇒ light is default");
    }

    #[test]
    fn test_theme_map_light_scalar_only_no_warning() {
        // D6: a light-only map is fully honored — nothing is ignored,
        // so nothing to warn about. Scalar form.
        let theme_value = map_value(vec![map_entry("light", scalar_value("cosmo"))]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_builtin());
        assert!(theme_config.dark.is_none());
    }

    #[test]
    fn test_theme_map_light_list_only_no_warning() {
        // D6, list form.
        let theme_value = map_value(vec![map_entry(
            "light",
            array_value(&["custom.scss", "cosmo"]),
        )]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert_eq!(theme_config.themes.len(), 2);
        assert!(theme_config.themes[0].is_custom());
        assert!(theme_config.themes[1].is_builtin());
        assert!(theme_config.dark.is_none());
    }

    #[test]
    fn test_theme_map_dark_only_defaults_light_and_is_default_dark() {
        // Only `dark:` configured → the light variant is the default
        // theme (NOT suppressed — the page still gets default
        // styling), the dark variant carries the spec, and dark is the
        // author default (it is the first — only — key).
        let theme_value = map_value(vec![map_entry("dark", scalar_value("darkly"))]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert_eq!(theme_config.themes, vec![ThemeSpec::BuiltIn(DEFAULT_THEME)]);
        assert!(!theme_config.suppress_bootstrap);
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert_eq!(dark.themes.len(), 1);
        assert!(dark.themes[0].is_builtin());
        assert!(dark.is_default, "dark-only map ⇒ dark is the default");
    }

    #[test]
    fn test_theme_map_dark_first_is_default() {
        // Q1's key-order rule: `{dark: …, light: …}` (dark written
        // first) makes dark the author-default variant.
        let theme_value = map_value(vec![
            map_entry("dark", scalar_value("darkly")),
            map_entry("light", scalar_value("cosmo")),
        ]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_builtin());
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert!(dark.is_default, "dark listed first ⇒ dark is default");
        assert_eq!(dark.themes.len(), 1);
        assert!(dark.themes[0].is_builtin());
    }

    #[test]
    fn test_theme_map_dark_none_suppresses_dark_bootstrap() {
        // The `none` sentinel is honored inside the dark half, per
        // variant: the light variant compiles normally, the dark
        // variant suppresses Bootstrap.
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("none")),
        ]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert!(!theme_config.suppress_bootstrap);
        assert_eq!(theme_config.themes.len(), 1);
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert!(dark.suppress_bootstrap);
        assert!(dark.themes.is_empty());
    }

    #[test]
    fn test_theme_map_light_none_dark_still_parsed() {
        // `{light: none, dark: darkly}`: suppression is per-variant.
        // The light half suppresses Bootstrap; the dark half still
        // carries its spec for the dark compile.
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("none")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert!(theme_config.suppress_bootstrap);
        assert!(theme_config.themes.is_empty());
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert!(!dark.suppress_bootstrap);
        assert_eq!(dark.themes.len(), 1);
        assert!(dark.themes[0].is_builtin());
    }

    #[test]
    fn test_theme_map_nested_map_in_dark_errors() {
        // The pair form is top-level only; a nested map inside `dark:`
        // is invalid, same as inside `light:`.
        let inner = map_value(vec![map_entry("dark", scalar_value("darkly"))]);
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", inner),
        ]);
        match ThemeConfig::from_config_value(&config_with_theme_value(theme_value)) {
            Err(SassError::InvalidThemeConfig { .. }) => {}
            other => panic!("expected InvalidThemeConfig error, got: {:?}", other),
        }
    }

    #[test]
    fn test_theme_map_unknown_dark_theme_errors() {
        // The dark half goes through the same spec parsing as the
        // light half — unknown names error rather than being ignored.
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("nosuchtheme")),
        ]);
        match ThemeConfig::from_config_value(&config_with_theme_value(theme_value)) {
            Err(SassError::UnknownTheme { name, .. }) => assert_eq!(name, "nosuchtheme"),
            other => panic!("expected UnknownTheme error, got: {:?}", other),
        }
    }

    #[test]
    fn test_theme_map_dark_pandoc_inlines_scalar() {
        // Frontmatter path: pampa parses `dark: darkly` as
        // PandocInlines. The dark half must go through the same text
        // extraction as the light half.
        use quarto_pandoc_types::inline::{Inline, Str};
        let str_node = Inline::Str(Str {
            text: "darkly".to_string(),
            source_info: SourceInfo::for_test(),
        });
        let dark_value = ConfigValue::new_inlines(vec![str_node], SourceInfo::for_test());
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", dark_value),
        ]);

        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert_eq!(dark.themes.len(), 1);
        assert!(dark.themes[0].is_builtin());
    }

    #[test]
    fn test_theme_map_dark_brand_token_without_brand_errors() {
        // Naming `brand` in the dark list without a `brand:` key is an
        // error, same as in the light list.
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", array_value(&["darkly", "brand"])),
        ]);
        match ThemeConfig::from_config_value(&config_with_theme_value(theme_value)) {
            Err(SassError::InvalidThemeConfig { message, .. }) => {
                assert!(message.contains("brand"), "message: {message}");
            }
            other => panic!("expected InvalidThemeConfig error, got: {:?}", other),
        }
    }

    #[test]
    fn test_theme_map_explicit_brand_token_position_in_dark() {
        // An explicit `brand` token in the dark list controls the
        // brand layers' position in the dark variant; the light list
        // (without a token) still gets the auto-injected marker at the
        // end.
        let theme_value = map_value(vec![
            map_entry("light", array_value(&["cosmo"])),
            map_entry("dark", array_value(&["brand", "darkly"])),
        ]);
        let config = map_value(vec![
            map_entry("theme", theme_value),
            map_entry("brand", scalar_value("_brand.yml")),
        ]);

        let theme_config = ThemeConfig::from_config_value(&config).unwrap();
        assert!(theme_config.brand_ref.is_some());
        assert_eq!(theme_config.themes.len(), 2);
        assert!(theme_config.themes[0].is_builtin());
        assert!(theme_config.themes[1].is_brand(), "auto-injected in light");
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert_eq!(dark.themes.len(), 2);
        assert!(dark.themes[0].is_brand(), "explicit token keeps position");
        assert!(dark.themes[1].is_builtin());
    }

    #[test]
    fn test_dark_variant_projects_standalone_config() {
        // `dark_variant()` projects the dark half into a standalone,
        // light-shaped ThemeConfig so the pure compile pipeline can
        // run unchanged for the dark variant.
        let theme_value = map_value(vec![
            map_entry("light", array_value(&["cosmo", "light.scss"])),
            map_entry("dark", array_value(&["darkly", "dark.scss"])),
        ]);
        let config = map_value(vec![
            map_entry("theme", theme_value),
            map_entry("brand", scalar_value("_brand.yml")),
        ]);
        let theme_config = ThemeConfig::from_config_value(&config).unwrap();

        let dark_cfg = theme_config
            .dark_variant()
            .expect("dark half present ⇒ dark variant config");
        // dark specs (incl. the auto-injected brand token) become the
        // top-level list of the projected config.
        assert_eq!(dark_cfg.themes.len(), 3);
        assert!(dark_cfg.themes[0].is_builtin());
        assert!(dark_cfg.themes[1].is_custom());
        assert!(dark_cfg.themes[2].is_brand());
        assert_eq!(dark_cfg.theme_locations.len(), 3);
        // Whole-config options carry over; the projection has no
        // nested dark half of its own.
        assert_eq!(dark_cfg.minified, theme_config.minified);
        assert_eq!(dark_cfg.title_block_layer, theme_config.title_block_layer);
        assert!(dark_cfg.brand_ref.is_some());
        assert!(dark_cfg.dark.is_none());
        assert!(!dark_cfg.suppress_bootstrap);

        // No dark half ⇒ no projection.
        let light_only =
            ThemeConfig::from_config_value(&config_with_theme_value(scalar_value("cosmo")))
                .unwrap();
        assert!(light_only.dark_variant().is_none());
    }

    #[test]
    fn test_dark_variant_carries_dark_none_suppression() {
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("none")),
        ]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();
        let dark_cfg = theme_config.dark_variant().unwrap();
        assert!(dark_cfg.suppress_bootstrap);
        assert!(dark_cfg.themes.is_empty());
    }

    #[test]
    fn test_ships_bootstrap_considers_both_variants() {
        // Bootstrap ships iff ANY variant ships it.
        let plain = ThemeConfig::from_config_value(&config_with_theme_value(scalar_value("cosmo")))
            .unwrap();
        assert!(plain.ships_bootstrap());

        let none =
            ThemeConfig::from_config_value(&config_with_theme_value(scalar_value("none"))).unwrap();
        assert!(!none.ships_bootstrap());

        // {light: none, dark: darkly}: the dark variant still needs
        // Bootstrap JS.
        let light_none_dark = map_value(vec![
            map_entry("light", scalar_value("none")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let cfg =
            ThemeConfig::from_config_value(&config_with_theme_value(light_none_dark)).unwrap();
        assert!(cfg.ships_bootstrap());

        // Both halves none → nothing ships.
        let both_none = map_value(vec![
            map_entry("light", scalar_value("none")),
            map_entry("dark", scalar_value("none")),
        ]);
        let cfg = ThemeConfig::from_config_value(&config_with_theme_value(both_none)).unwrap();
        assert!(!cfg.ships_bootstrap());
    }

    // === deck (revealjs) highlight-style tests ===

    fn reveal_names(config: &ConfigValue) -> (String, String, bool) {
        let style = RevealHighlightStyle::from_config_value(config).unwrap();
        (style.light.name, style.dark.name, style.canvas)
    }

    #[test]
    fn test_reveal_highlight_defaults_to_the_arrow_pair() {
        // Quarto 1 colors a deck with `arrow`, light or dark by the deck
        // theme, when the document names no style.
        let config = map_value(vec![map_entry("theme", scalar_value("dark"))]);
        assert_eq!(
            reveal_names(&config),
            ("arrow-light".to_string(), "arrow-dark".to_string(), false)
        );
        assert_eq!(RevealHighlightStyle::default().light.name, "arrow-light");
    }

    #[test]
    fn test_reveal_highlight_scalar_adaptive_and_single() {
        let adaptive = map_value(vec![map_entry("highlight-style", scalar_value("github"))]);
        assert_eq!(
            reveal_names(&adaptive),
            ("github-light".to_string(), "github-dark".to_string(), false)
        );
        // A single-variant palette colors both kinds of deck, and only
        // then does its canvas color reach the code block (as in Quarto 1).
        let single = map_value(vec![map_entry("highlight-style", scalar_value("monokai"))]);
        assert_eq!(
            reveal_names(&single),
            ("monokai".to_string(), "monokai".to_string(), true)
        );
    }

    #[test]
    fn test_reveal_highlight_map_and_key_precedence() {
        let pair = map_value(vec![map_entry(
            "highlight-style",
            map_value(vec![map_entry("dark", scalar_value("monokai"))]),
        )]);
        assert_eq!(
            reveal_names(&pair),
            ("arrow-light".to_string(), "monokai".to_string(), false)
        );
        let both = map_value(vec![
            map_entry("highlight-style", scalar_value("tango")),
            map_entry("syntax-highlighting", scalar_value("github")),
        ]);
        assert_eq!(reveal_names(&both).0, "github-light");
    }

    // === highlight-style tests (bd-0pic6 phase B) ===

    /// Root config `{ theme: <value>, highlight-style: <value> }`.
    fn config_with_theme_and_highlight(theme: ConfigValue, highlight: ConfigValue) -> ConfigValue {
        map_value(vec![
            map_entry("theme", theme),
            map_entry("highlight-style", highlight),
        ])
    }

    #[test]
    fn test_highlight_style_scalar_adaptive_resolves_per_variant() {
        // Q1's adaptive names: a scalar `a11y` resolves to the
        // variant-matching palette on each half of a theme pair.
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let cfg = ThemeConfig::from_config_value(&config_with_theme_and_highlight(
            theme,
            scalar_value("a11y"),
        ))
        .unwrap();

        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("a11y-light")
        );
        let dark = cfg.dark.as_ref().unwrap();
        assert_eq!(
            dark.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("a11y-dark")
        );
    }

    #[test]
    fn test_highlight_style_map_form_per_half() {
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let highlight = map_value(vec![
            map_entry("light", scalar_value("a11y")),
            map_entry("dark", scalar_value("othername")),
        ]);
        let cfg =
            ThemeConfig::from_config_value(&config_with_theme_and_highlight(theme, highlight))
                .unwrap();

        // The light half of the map resolves adaptively for the light
        // variant; the dark half's raw (non-adaptive) name is carried
        // as-is (unknown names fall back at compile time + warn).
        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("a11y-light")
        );
        assert_eq!(
            cfg.dark
                .as_ref()
                .unwrap()
                .highlight_style
                .as_ref()
                .map(|h| h.name.as_str()),
            Some("othername")
        );
    }

    #[test]
    fn test_highlight_style_map_form_github_arrow_pair() {
        // The Quarto 1 catalog's ordinary pairing (e.g. the Posit
        // Connect docs): both slots name adaptive palettes, each
        // resolving to its slot's variant file.
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let highlight = map_value(vec![
            map_entry("light", scalar_value("github")),
            map_entry("dark", scalar_value("arrow")),
        ]);
        let cfg =
            ThemeConfig::from_config_value(&config_with_theme_and_highlight(theme, highlight))
                .unwrap();
        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("github-light")
        );
        assert_eq!(
            cfg.dark
                .as_ref()
                .unwrap()
                .highlight_style
                .as_ref()
                .map(|h| h.name.as_str()),
            Some("arrow-dark")
        );
    }

    #[test]
    fn test_syntax_highlighting_key_is_read() {
        // GH #1035: `syntax-highlighting:` is Quarto 1's current name
        // (`highlight-style:` is the deprecated alias); both the scalar
        // and the map form must reach the palette.
        let cfg = ThemeConfig::from_config_value(&map_value(vec![
            map_entry("theme", scalar_value("cosmo")),
            map_entry("syntax-highlighting", scalar_value("github")),
        ]))
        .unwrap();
        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("github-light")
        );

        let cfg = ThemeConfig::from_config_value(&map_value(vec![
            map_entry(
                "theme",
                map_value(vec![
                    map_entry("light", scalar_value("cosmo")),
                    map_entry("dark", scalar_value("darkly")),
                ]),
            ),
            map_entry(
                "syntax-highlighting",
                map_value(vec![
                    map_entry("light", scalar_value("github")),
                    map_entry("dark", scalar_value("arrow")),
                ]),
            ),
        ]))
        .unwrap();
        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("github-light")
        );
        assert_eq!(
            cfg.dark
                .as_ref()
                .and_then(|d| d.highlight_style.as_ref())
                .map(|h| h.name.as_str()),
            Some("arrow-dark")
        );
    }

    #[test]
    fn test_syntax_highlighting_wins_over_highlight_style() {
        // Same precedence as the Typst filter (`declared_style`).
        let cfg = ThemeConfig::from_config_value(&map_value(vec![
            map_entry("theme", scalar_value("cosmo")),
            map_entry("highlight-style", scalar_value("tango")),
            map_entry("syntax-highlighting", scalar_value("github")),
        ]))
        .unwrap();
        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("github-light")
        );
    }

    #[test]
    fn test_syntax_highlighting_invalid_value_names_its_key() {
        let err = ThemeConfig::from_config_value(&map_value(vec![
            map_entry("theme", scalar_value("cosmo")),
            map_entry(
                "syntax-highlighting",
                map_value(vec![map_entry("other", scalar_value("x"))]),
            ),
        ]))
        .unwrap_err();
        let SassError::InvalidThemeConfig { message, .. } = err else {
            panic!("expected InvalidThemeConfig, got {err:?}");
        };
        assert!(message.contains("`syntax-highlighting:`"), "{message}");
    }

    #[test]
    fn test_highlight_style_single_dark_builtin_resolves_dark() {
        // No theme pair: the adaptive palette follows the built-in
        // theme's darkness (theme: darkly → a11y-dark), Q1's
        // sentinel-driven behavior approximated via
        // BuiltInTheme::is_dark.
        let cfg = ThemeConfig::from_config_value(&config_with_theme_and_highlight(
            scalar_value("darkly"),
            scalar_value("a11y"),
        ))
        .unwrap();
        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("a11y-dark")
        );
        assert!(cfg.dark.is_none());

        let cfg = ThemeConfig::from_config_value(&config_with_theme_and_highlight(
            scalar_value("cosmo"),
            scalar_value("a11y"),
        ))
        .unwrap();
        assert_eq!(
            cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("a11y-light")
        );
    }

    #[test]
    fn test_highlight_style_absent_is_none() {
        let cfg = ThemeConfig::from_config_value(&config_with_theme_value(scalar_value("cosmo")))
            .unwrap();
        assert!(cfg.highlight_style.is_none());
    }

    #[test]
    fn test_highlight_style_unknown_name_carried_with_location() {
        let cfg = ThemeConfig::from_config_value(&config_with_theme_and_highlight(
            scalar_value("cosmo"),
            scalar_value("nosuchstyle"),
        ))
        .unwrap();
        let hl = cfg.highlight_style.as_ref().expect("carried");
        assert_eq!(hl.name, "nosuchstyle");
        assert!(hl.location.is_some(), "location carried for diagnostics");
    }

    #[test]
    fn test_dark_variant_carries_highlight_style() {
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let cfg = ThemeConfig::from_config_value(&config_with_theme_and_highlight(
            theme,
            scalar_value("a11y"),
        ))
        .unwrap();
        let dark_cfg = cfg.dark_variant().unwrap();
        assert_eq!(
            dark_cfg.highlight_style.as_ref().map(|h| h.name.as_str()),
            Some("a11y-dark")
        );
    }

    // === brand light/dark seam tests (bd-0pic6 phase C) ===

    #[test]
    fn test_brand_pair_sets_per_variant_refs() {
        // `brand: {light: a.yml, dark: b.yml}` + a theme pair: each
        // variant carries its own BrandRef.
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let brand = map_value(vec![
            map_entry("light", scalar_value("brand-light.yml")),
            map_entry("dark", scalar_value("brand-dark.yml")),
        ]);
        let config = map_value(vec![map_entry("theme", theme), map_entry("brand", brand)]);
        let cfg = ThemeConfig::from_config_value(&config).unwrap();

        match cfg.brand_ref.as_ref() {
            Some(BrandRef::Path(p)) => assert_eq!(p.to_str(), Some("brand-light.yml")),
            other => panic!("light brand_ref: {:?}", other),
        }
        let dark = cfg.dark.as_ref().unwrap();
        match dark.brand_ref.as_ref() {
            Some(BrandRef::Path(p)) => assert_eq!(p.to_str(), Some("brand-dark.yml")),
            other => panic!("dark brand_ref: {:?}", other),
        }
        // Brand token auto-injected into both variants.
        assert!(cfg.themes.iter().any(ThemeSpec::is_brand));
        assert!(dark.themes.iter().any(ThemeSpec::is_brand));
    }

    #[test]
    fn test_single_brand_falls_back_to_light_for_dark_variant() {
        // A single `brand: a.yml` with a theme pair: the dark variant
        // uses the same brand (Q1's per-layer fallback — a bundle with
        // no dark opinion contributes its light layers to the dark
        // compile).
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let config = map_value(vec![
            map_entry("theme", theme),
            map_entry("brand", scalar_value("_brand.yml")),
        ]);
        let cfg = ThemeConfig::from_config_value(&config).unwrap();
        match cfg.dark.as_ref().unwrap().brand_ref.as_ref() {
            Some(BrandRef::Path(p)) => assert_eq!(p.to_str(), Some("_brand.yml")),
            other => panic!("dark brand_ref fallback: {:?}", other),
        }
    }

    #[test]
    fn test_brand_pair_synthesizes_dark_variant() {
        // A dark brand ENABLES dark mode even when `theme:` has no
        // dark half (Q1: `enablesDarkMode`): the dark variant is
        // synthesized from the light theme list + the dark brand.
        let config = map_value(vec![
            map_entry("theme", scalar_value("cosmo")),
            map_entry(
                "brand",
                map_value(vec![
                    map_entry("light", scalar_value("brand-light.yml")),
                    map_entry("dark", scalar_value("brand-dark.yml")),
                ]),
            ),
        ]);
        let cfg = ThemeConfig::from_config_value(&config).unwrap();

        let dark = cfg.dark.as_ref().expect("dark variant synthesized");
        // Same theme list as light (cosmo + auto-injected brand token).
        assert_eq!(dark.themes.len(), 2);
        assert!(dark.themes[0].is_builtin());
        assert!(dark.themes[1].is_brand());
        assert!(!dark.is_default, "light listed first in the brand map");
        match dark.brand_ref.as_ref() {
            Some(BrandRef::Path(p)) => assert_eq!(p.to_str(), Some("brand-dark.yml")),
            other => panic!("dark brand_ref: {:?}", other),
        }
    }

    #[test]
    fn test_brand_pair_dark_first_sets_default() {
        // Q1's fallback rule: when `theme:` doesn't decide the author
        // default, the `brand:` map's key order does.
        let config = map_value(vec![
            map_entry("theme", scalar_value("cosmo")),
            map_entry(
                "brand",
                map_value(vec![
                    map_entry("dark", scalar_value("brand-dark.yml")),
                    map_entry("light", scalar_value("brand-light.yml")),
                ]),
            ),
        ]);
        let cfg = ThemeConfig::from_config_value(&config).unwrap();
        assert!(cfg.dark.as_ref().unwrap().is_default);
    }

    #[test]
    fn test_theme_map_order_wins_over_brand_order() {
        // When BOTH maps exist, the theme map's key order decides the
        // author default (Q1 checks the theme map first).
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let brand = map_value(vec![
            map_entry("dark", scalar_value("brand-dark.yml")),
            map_entry("light", scalar_value("brand-light.yml")),
        ]);
        let config = map_value(vec![map_entry("theme", theme), map_entry("brand", brand)]);
        let cfg = ThemeConfig::from_config_value(&config).unwrap();
        assert!(
            !cfg.dark.as_ref().unwrap().is_default,
            "theme map wrote light first — brand order must not override"
        );
    }

    #[test]
    fn test_dark_only_brand_synthesizes_dark_default() {
        // `brand: {dark: b.yml}`: no light brand; the synthesized dark
        // variant carries the brand and is the author default (dark is
        // the map's first — only — key).
        let config = map_value(vec![
            map_entry("theme", scalar_value("cosmo")),
            map_entry(
                "brand",
                map_value(vec![map_entry("dark", scalar_value("brand-dark.yml"))]),
            ),
        ]);
        let cfg = ThemeConfig::from_config_value(&config).unwrap();

        assert!(cfg.brand_ref.is_none(), "light variant has no brand");
        assert!(
            !cfg.themes.iter().any(ThemeSpec::is_brand),
            "no token in the light list without a light brand"
        );
        let dark = cfg.dark.as_ref().expect("dark synthesized");
        assert!(dark.is_default);
        assert!(dark.brand_ref.is_some());
        assert!(dark.themes.iter().any(ThemeSpec::is_brand));
    }

    #[test]
    fn test_dark_variant_projection_carries_brand_ref() {
        let theme = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let brand = map_value(vec![
            map_entry("light", scalar_value("brand-light.yml")),
            map_entry("dark", scalar_value("brand-dark.yml")),
        ]);
        let config = map_value(vec![map_entry("theme", theme), map_entry("brand", brand)]);
        let cfg = ThemeConfig::from_config_value(&config).unwrap();
        let dark_cfg = cfg.dark_variant().unwrap();
        match dark_cfg.brand_ref.as_ref() {
            Some(BrandRef::Path(p)) => assert_eq!(p.to_str(), Some("brand-dark.yml")),
            other => panic!("projected dark brand_ref: {:?}", other),
        }
    }

    #[test]
    fn test_resolve_carries_dark_through() {
        // ThemeConfig::resolve must not drop the dark half — the
        // compile stage consumes the resolved form.
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
        ]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();
        let runtime = quarto_system_runtime::NativeRuntime::new();
        let resolved = theme_config
            .resolve_variants(&runtime, &brand_base_dir(Path::new(".")))
            .expect("resolve without brand does no I/O");
        let dark = resolved
            .config
            .dark
            .as_ref()
            .expect("dark half carried through");
        assert_eq!(dark.themes.len(), 1);
        assert!(dark.themes[0].is_builtin());
    }

    #[test]
    fn test_theme_map_extra_keys_still_errors() {
        // A map with keys beyond light/dark is not the pair form —
        // it stays a Q-14-1 invalid-config error.
        let theme_value = map_value(vec![
            map_entry("light", scalar_value("cosmo")),
            map_entry("dark", scalar_value("darkly")),
            map_entry("contrast", scalar_value("high")),
        ]);
        match ThemeConfig::from_config_value(&config_with_theme_value(theme_value)) {
            Err(SassError::InvalidThemeConfig { message, .. }) => {
                assert!(message.contains("string or array"), "message: {message}");
            }
            other => panic!("expected InvalidThemeConfig error, got: {:?}", other),
        }
    }

    #[test]
    fn test_theme_map_nested_map_in_light_errors() {
        // The pair form is top-level only; a nested map inside
        // `light:` is invalid.
        let inner = map_value(vec![map_entry("light", scalar_value("cosmo"))]);
        let theme_value = map_value(vec![map_entry("light", inner)]);
        match ThemeConfig::from_config_value(&config_with_theme_value(theme_value)) {
            Err(SassError::InvalidThemeConfig { .. }) => {}
            other => panic!("expected InvalidThemeConfig error, got: {:?}", other),
        }
    }

    #[test]
    fn test_theme_map_light_none_suppresses_bootstrap() {
        // The `none` sentinel is honored inside the light half, same
        // as `theme: none` at top level.
        let theme_value = map_value(vec![map_entry("light", scalar_value("none"))]);
        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();

        assert!(theme_config.suppress_bootstrap);
        assert!(theme_config.themes.is_empty());
    }

    #[test]
    fn test_theme_map_unknown_light_theme_errors() {
        // The light half goes through the same spec parsing as a
        // top-level theme value — unknown names still error.
        let theme_value = map_value(vec![map_entry("light", scalar_value("nosuchtheme"))]);
        match ThemeConfig::from_config_value(&config_with_theme_value(theme_value)) {
            Err(SassError::UnknownTheme { name, .. }) => assert_eq!(name, "nosuchtheme"),
            other => panic!("expected UnknownTheme error, got: {:?}", other),
        }
    }

    #[test]
    fn test_theme_map_with_brand_auto_injects_into_both_halves() {
        // brand auto-inject composes with the map form: the Brand
        // token is appended to each variant's spec list (Q1 splices
        // brand into light and dark independently).
        let theme_value = map_value(vec![
            map_entry("light", array_value(&["cosmo"])),
            map_entry("dark", array_value(&["darkly"])),
        ]);
        let config = map_value(vec![
            map_entry("theme", theme_value),
            map_entry("brand", scalar_value("_brand.yml")),
        ]);

        let theme_config = ThemeConfig::from_config_value(&config).unwrap();
        assert_eq!(theme_config.themes.len(), 2);
        assert!(theme_config.themes[0].is_builtin());
        assert!(theme_config.themes[1].is_brand());
        assert!(theme_config.brand_ref.is_some());
        let dark = theme_config.dark.as_ref().expect("dark half parsed");
        assert_eq!(dark.themes.len(), 2);
        assert!(dark.themes[0].is_builtin());
        assert!(dark.themes[1].is_brand(), "auto-injected in dark too");
    }

    #[test]
    fn test_theme_map_light_pandoc_inlines_scalar() {
        // Frontmatter path: pampa parses `light: cosmo` as
        // PandocInlines, not a YAML scalar. The light half must go
        // through the same text extraction as top-level themes.
        use quarto_pandoc_types::inline::{Inline, Str};
        let str_node = Inline::Str(Str {
            text: "cosmo".to_string(),
            source_info: SourceInfo::for_test(),
        });
        let light_value = ConfigValue::new_inlines(vec![str_node], SourceInfo::for_test());
        let theme_value = map_value(vec![map_entry("light", light_value)]);

        let theme_config =
            ThemeConfig::from_config_value(&config_with_theme_value(theme_value)).unwrap();
        assert_eq!(theme_config.themes.len(), 1);
        assert!(theme_config.themes[0].is_builtin());
    }

    // === `!md`-tagged leaves inside an inline brand block (bd-vk4olgv6) ===

    #[test]
    fn inline_brand_md_tagged_leaf_projects_to_plain_text() {
        use quarto_pandoc_types::inline::{Inline, Space, Str};

        // Simulate `brand.meta.name: !md "Acme Corp"`: the explicit
        // tag yields PandocInlines even though the brand-subtree
        // annotation keeps *untagged* values plain (GH #581). The
        // walker must not fail the render; the Brand copy receives
        // the plain-text projection while the merged metadata keeps
        // the rich inlines.
        let name_value = ConfigValue::new_inlines(
            vec![
                Inline::Str(Str {
                    text: "Acme".to_string(),
                    source_info: SourceInfo::for_test(),
                }),
                Inline::Space(Space {
                    source_info: SourceInfo::for_test(),
                }),
                Inline::Str(Str {
                    text: "Corp".to_string(),
                    source_info: SourceInfo::for_test(),
                }),
            ],
            SourceInfo::for_test(),
        );
        let brand_value = map_value(vec![
            map_entry("meta", map_value(vec![map_entry("name", name_value)])),
            map_entry(
                "color",
                map_value(vec![map_entry("background", scalar_value("#b22222"))]),
            ),
        ]);

        let brand_ref = extract_single_brand_ref(&brand_value)
            .expect("an !md-tagged leaf must not fail brand extraction");
        let BrandRef::Inline(yaml) = brand_ref else {
            panic!("expected an inline brand block");
        };
        assert_eq!(
            yaml["meta"]["name"],
            serde_yaml::Value::String("Acme Corp".to_string()),
            "inlines leaf must project to its plain text"
        );

        let brand: quarto_brand::UnifiedBrand =
            serde_yaml::from_value((*yaml).clone()).expect("projected block must deserialize");
        assert_eq!(
            brand.meta.and_then(|m| m.name).and_then(|n| match n {
                quarto_brand::BrandMetaName::Short(s) => Some(s),
                quarto_brand::BrandMetaName::Detailed { full, short } => full.or(short),
            }),
            Some("Acme Corp".to_string())
        );
    }
}
