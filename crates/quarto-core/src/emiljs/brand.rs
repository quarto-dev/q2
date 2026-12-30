/*
 * emiljs/brand.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! `_brand.yml` for an emil.js deck.
//!
//! emil.js themes are CSS driven by a small set of tokens (`--emiljs-bg`,
//! `--emiljs-accent`, …) that a deck overrides under `style:`. A brand's
//! colors and typography map onto those tokens, its fonts onto the deck's
//! `fonts:` list, and its logo onto `defaults.logo`. No Sass is involved:
//! the brand becomes part of the deck's document block, so it also applies
//! where the deck is drawn without a build (the live preview).
//!
//! | Brand                                   | Deck                          |
//! |-----------------------------------------|-------------------------------|
//! | `color.background`, `color.foreground`  | `style.bg`, `style.fg`        |
//! | `color.primary`                         | `style.accent`                |
//! | `typography.link.color`, else `color.link`, else `color.primary` | `style.link` |
//! | `typography.headings.color`             | `style.header-color`          |
//! | `typography.monospace-block.background-color` (or `monospace`) | `style.code-bg` |
//! | `typography.base.family`                | `style.font-family`           |
//! | `typography.headings.family`            | `style.header-font-family`    |
//! | `typography.monospace.family`           | `style.mono-font-family`      |
//! | `typography.base.line-height`           | `style.line-height`           |
//! | `typography.headings.weight`            | `style.header-weight`         |
//! | `typography.fonts` (`google`, `.woff2` files) | `fonts`                 |
//! | `logo.medium`, else `logo.small`        | `defaults.logo`, `logo-alt`   |
//!
//! Whatever the document sets itself wins over the brand. The brand's light
//! half is used: an emil.js deck has one color scheme, chosen by its theme.
//!
//! Not mapped: font sizes (emil.js sizes text relative to the slide, a
//! brand's `1rem` means something else), `bunny` and `system` fonts, and font
//! files that are not `.woff2`, which emil.js does not load.

use std::path::Path;

use quarto_brand::{BrandFont, BrandFontWeight, BrandLogoResource, ResolvedBrand};
use serde_json::{Map, Value, json};

/// What a brand contributes to a deck's document block.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct BrandOverlay {
    /// Tokens for `style:`, in a fixed order.
    pub style: Vec<(String, Value)>,
    /// Entries for `fonts:`.
    pub fonts: Vec<Value>,
    /// `defaults.logo`, relative to the document.
    pub logo: Option<String>,
    /// `defaults.logo-alt`.
    pub logo_alt: Option<String>,
}

impl BrandOverlay {
    pub fn is_empty(&self) -> bool {
        self.style.is_empty() && self.fonts.is_empty() && self.logo.is_none()
    }

    /// The local files the overlay refers to, relative to the document: the
    /// logo and the font files. The deck needs them beside its output.
    pub fn local_files(&self) -> Vec<&str> {
        let fonts = self
            .fonts
            .iter()
            .filter_map(|font| font.get("src").and_then(Value::as_str));
        self.logo
            .as_deref()
            .into_iter()
            .chain(fonts)
            .filter(|path| !quarto_util::is_external_url(path))
            .collect()
    }
}

/// A CSS font family value: quoted when it has a space, with a generic
/// fallback so a font that fails to load does not fall to the browser's
/// default serif.
fn family_value(family: &str, fallback: &str) -> String {
    let family = family.trim();
    if family.contains(',') {
        return family.to_string();
    }
    let quoted = if family.contains(' ') && !family.starts_with('"') {
        format!("\"{family}\"")
    } else {
        family.to_string()
    };
    format!("{quoted}, {fallback}")
}

fn weight_value(weight: &BrandFontWeight) -> Option<Value> {
    match weight {
        BrandFontWeight::Number(n) => Some(json!(n)),
        BrandFontWeight::Name(name) => Some(json!(name)),
        _ => None,
    }
}

/// Numeric weights of a font declaration, for a provider entry.
fn weights_list(weight: Option<&BrandFontWeight>) -> Option<Vec<u32>> {
    match weight? {
        BrandFontWeight::Number(n) => Some(vec![*n]),
        BrandFontWeight::List(atoms) => {
            let numbers: Vec<u32> = atoms
                .iter()
                .filter_map(|a| match a {
                    quarto_brand::BrandFontWeightAtom::Number(n) => Some(*n),
                    _ => None,
                })
                .collect();
            (!numbers.is_empty()).then_some(numbers)
        }
        _ => None,
    }
}

/// `path`, a file named by the brand, as a path relative to `document_dir`.
fn document_relative(brand: &ResolvedBrand, path: &str, document_dir: &Path) -> String {
    if quarto_util::is_external_url(path) {
        return path.to_string();
    }
    let absolute = match &brand.dir {
        Some(dir) => dir.join(path),
        None => document_dir.join(path),
    };
    let relative = pathdiff::diff_paths(&absolute, document_dir).unwrap_or(absolute);
    quarto_util::to_forward_slashes(&relative)
}

/// Map `brand` onto a deck. `document_dir` is where the deck's relative
/// paths resolve.
pub fn brand_overlay(brand: &ResolvedBrand, document_dir: &Path) -> BrandOverlay {
    let b = &brand.brand;
    let mut overlay = BrandOverlay::default();
    let mut token = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            overlay.style.push((name.to_string(), value));
        }
    };
    let color = |name: Option<&String>| name.map(|n| json!(b.resolve_color_quiet(n)));

    let colors = b.color.as_ref();
    token("bg", color(colors.and_then(|c| c.background.as_ref())));
    token("fg", color(colors.and_then(|c| c.foreground.as_ref())));
    token("accent", color(colors.and_then(|c| c.primary.as_ref())));
    let link = b
        .font_slot("link")
        .and_then(|l| l.color.as_ref())
        .or_else(|| colors.and_then(|c| c.link.as_ref()))
        .or_else(|| colors.and_then(|c| c.primary.as_ref()));
    token("link", color(link));
    token(
        "header-color",
        color(b.font_slot("headings").and_then(|h| h.color.as_ref())),
    );
    let code_bg = b
        .font_slot("monospace-block")
        .and_then(|m| m.background_color.as_ref())
        .or_else(|| {
            b.font_slot("monospace")
                .and_then(|m| m.background_color.as_ref())
        });
    token("code-bg", color(code_bg));

    let family = |slot: &str, fallback: &str| {
        b.font_slot(slot)
            .and_then(|s| s.family.as_ref())
            .map(|f| json!(family_value(f, fallback)))
    };
    token("font-family", family("base", "sans-serif"));
    token("header-font-family", family("headings", "sans-serif"));
    token("mono-font-family", family("monospace", "monospace"));
    token(
        "line-height",
        b.font_slot("base")
            .and_then(|s| s.line_height.as_ref())
            .and_then(|v| serde_json::to_value(v).ok())
            .filter(|v| v.is_number() || v.is_string()),
    );
    token(
        "header-weight",
        b.font_slot("headings")
            .and_then(|s| s.weight.as_ref())
            .and_then(weight_value),
    );

    for font in b.fonts() {
        match font {
            BrandFont::Google(google) => {
                let mut entry = Map::new();
                entry.insert("family".into(), json!(google.family));
                entry.insert("provider".into(), json!("google"));
                if let Some(weights) = weights_list(google.weight.as_ref()) {
                    entry.insert("weights".into(), json!(weights));
                }
                overlay.fonts.push(Value::Object(entry));
            }
            BrandFont::File(file) => {
                for source in &file.files {
                    if !source.path().to_ascii_lowercase().ends_with(".woff2") {
                        continue;
                    }
                    let mut entry = Map::new();
                    entry.insert("family".into(), json!(file.family));
                    entry.insert(
                        "src".into(),
                        json!(document_relative(brand, source.path(), document_dir)),
                    );
                    if let Some(BrandFontWeight::Number(n)) = source.weight() {
                        entry.insert("weight".into(), json!(n));
                    }
                    overlay.fonts.push(Value::Object(entry));
                }
            }
            BrandFont::Bunny(_) | BrandFont::System(_) => {}
        }
    }

    let logo = ["medium", "small"].iter().find_map(|size| {
        let entry = b.logo(size)?;
        Some(b.resolve_named_logo(entry.single()?))
    });
    match logo {
        Some(BrandLogoResource::Path(path)) => {
            overlay.logo = Some(document_relative(brand, path, document_dir));
        }
        Some(BrandLogoResource::Explicit(explicit)) => {
            overlay.logo = Some(document_relative(brand, &explicit.path, document_dir));
            overlay.logo_alt = explicit.alt.clone();
        }
        None => {}
    }

    overlay
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn overlay(yaml: &str) -> BrandOverlay {
        let unified = quarto_brand::UnifiedBrand::from_yaml_str(yaml).expect("brand parses");
        let project = PathBuf::from("/p");
        let resolved = ResolvedBrand::new(unified.split().light, Some(project.clone()));
        brand_overlay(&resolved, &project.join("talks"))
    }

    fn style(o: &BrandOverlay, name: &str) -> Option<Value> {
        o.style
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    }

    #[test]
    fn colors_resolve_through_the_palette() {
        let o = overlay(
            "color:\n  palette:\n    navy: \"#1d3557\"\n    paper: \"#fdfcf7\"\n  background: \
             paper\n  foreground: \"#111111\"\n  primary: navy\n",
        );
        assert_eq!(style(&o, "bg"), Some(json!("#fdfcf7")));
        assert_eq!(style(&o, "fg"), Some(json!("#111111")));
        assert_eq!(style(&o, "accent"), Some(json!("#1d3557")));
        // Links follow the primary color unless the brand says otherwise.
        assert_eq!(style(&o, "link"), Some(json!("#1d3557")));
        assert_eq!(style(&o, "header-color"), None);
    }

    #[test]
    fn typography_maps_to_font_tokens_and_fonts() {
        let o = overlay(
            "typography:\n  fonts:\n    - family: Open Sans\n      source: google\n      weight: \
             [400, 700]\n    - family: Brand Mono\n      source: file\n      files:\n        - \
             fonts/mono.woff2\n        - fonts/mono.ttf\n  base:\n    family: Open Sans\n    \
             line-height: 1.5\n  headings:\n    family: Open Sans\n    weight: 700\n    color: \
             \"#222222\"\n  monospace:\n    family: Brand Mono\n",
        );
        assert_eq!(
            style(&o, "font-family"),
            Some(json!("\"Open Sans\", sans-serif"))
        );
        assert_eq!(
            style(&o, "mono-font-family"),
            Some(json!("\"Brand Mono\", monospace"))
        );
        assert_eq!(style(&o, "line-height"), Some(json!(1.5)));
        assert_eq!(style(&o, "header-weight"), Some(json!(700)));
        assert_eq!(style(&o, "header-color"), Some(json!("#222222")));
        assert_eq!(
            o.fonts,
            vec![
                json!({"family": "Open Sans", "provider": "google", "weights": [400, 700]}),
                // Relative to the document (in /p/talks), and only the woff2.
                json!({"family": "Brand Mono", "src": "../fonts/mono.woff2"}),
            ]
        );
    }

    #[test]
    fn logo_is_document_relative() {
        let o = overlay("logo:\n  medium:\n    path: images/logo.svg\n    alt: Acme\n");
        assert_eq!(o.logo.as_deref(), Some("../images/logo.svg"));
        assert_eq!(o.logo_alt.as_deref(), Some("Acme"));
    }

    #[test]
    fn local_files_are_the_logo_and_font_files() {
        let o = overlay(
            "logo:\n  medium: images/logo.svg\ntypography:\n  fonts:\n    - family: A\n      \
             source: google\n    - family: B\n      source: file\n      files:\n        - \
             fonts/b.woff2\n",
        );
        assert_eq!(o.local_files(), ["../images/logo.svg", "../fonts/b.woff2"]);
        let remote = overlay("logo:\n  medium: https://example.com/logo.svg\n");
        assert!(remote.local_files().is_empty());
    }

    #[test]
    fn empty_brand_contributes_nothing() {
        assert!(overlay("meta:\n  name: Acme\n").is_empty());
    }
}
