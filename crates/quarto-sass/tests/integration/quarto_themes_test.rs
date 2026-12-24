//! Quarto's own built-in themes: clay, moss, tide and plum.
//!
//! These compile through the same entry point as a render, with one extra
//! layer that writes the resolved SCSS variables into the CSS, so that the
//! tests check the colors a page gets and not the text of the theme files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
use quarto_sass::{
    BuiltInTheme, HighlightStyle, SassLayer, ThemeConfig, ThemeContext, ThemeSpec,
    compile_with_doc_vars,
};
use quarto_source_map::SourceInfo;

const THEMES: [&str; 4] = ["clay", "moss", "tide", "plum"];

fn all_variants() -> Vec<String> {
    THEMES
        .iter()
        .flat_map(|t| [t.to_string(), format!("{t}-dark")])
        .collect()
}

fn text(s: &str) -> ConfigValue {
    ConfigValue::new_string(s, SourceInfo::for_test())
}

fn map(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
    ConfigValue::new_map(
        entries
            .into_iter()
            .map(|(key, value)| ConfigMapEntry {
                key: key.to_string(),
                key_source: SourceInfo::for_test(),
                value,
            })
            .collect(),
        SourceInfo::for_test(),
    )
}

/// Compile `config`, with the value of each SCSS variable in `vars` written
/// to a custom property `--probe-<name>`.
fn compile_config(config: &ThemeConfig, dir: &Path, vars: &[&str]) -> String {
    let props: String = vars
        .iter()
        .map(|v| format!("  --probe-{v}: #{{${v}}};\n"))
        .collect();
    let probe = SassLayer {
        rules: format!(".probe {{\n  --probe-end: 1;\n{props}}}\n"),
        ..Default::default()
    };
    let context = ThemeContext::native(dir.to_path_buf());
    compile_with_doc_vars(config, &context, &probe)
        .unwrap_or_else(|e| panic!("{:?} should compile: {e}", config.themes))
        .css
}

fn compile(specs: &[&str], vars: &[&str]) -> String {
    let specs = specs.iter().map(|s| ThemeSpec::parse(s).unwrap()).collect();
    compile_config(&ThemeConfig::new(specs, true), Path::new("/doc"), vars)
}

fn probes(css: &str) -> BTreeMap<String, String> {
    css.match_indices("--probe-")
        .map(|(i, _)| {
            let decl = css[i + 8..].split([';', '}']).next().unwrap();
            let (name, value) = decl.split_once(':').unwrap();
            (name.to_string(), value.trim().to_string())
        })
        .collect()
}

/// WCAG 2 contrast ratio of two opaque hex colors.
fn contrast(a: &str, b: &str) -> f64 {
    fn luminance(color: &str) -> f64 {
        let hex = match color {
            "white" => "ffffff".to_string(),
            "black" => "000000".to_string(),
            _ => color
                .strip_prefix('#')
                .unwrap_or_else(|| panic!("not a hex color: {color}"))
                .to_string(),
        };
        let hex = if hex.len() == 3 {
            hex.chars().flat_map(|c| [c, c]).collect()
        } else {
            hex
        };
        let channel = |i: usize| {
            let c = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn names_parse_and_round_trip() {
    for name in all_variants() {
        let spec = ThemeSpec::parse(&name).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(spec.to_string(), name);
        let theme = spec.as_builtin().unwrap();
        assert_eq!(theme.is_dark(), name.ends_with("-dark"), "{name}");
        assert!(BuiltInTheme::all().contains(&theme), "{name} is in all()");
    }
}

/// The text and background variables that appear together on a page.
fn text_pairs() -> Vec<(String, String)> {
    const CALLOUTS: [&str; 5] = ["note", "tip", "warning", "caution", "important"];
    const CODE: [&str; 6] = [
        "comment", "string", "keyword", "function", "constant", "type",
    ];

    let mut pairs: Vec<(String, String)> = [
        ("body-color", "body-bg"),
        ("body-color", "ui-soft-bg"),
        ("body-color", "ui-code-bg"),
        ("ui-muted", "body-bg"),
        ("ui-muted", "ui-code-bg"),
        ("link-color", "body-bg"),
        ("link-color", "ui-soft-bg"),
        ("navbar-fg", "navbar-bg"),
        ("navbar-hl", "navbar-bg"),
        ("title-banner-color", "title-banner-bg"),
    ]
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .to_vec();
    for callout in CALLOUTS {
        let panel = format!("callout-panel-{callout}");
        pairs.push((format!("callout-color-{callout}"), panel.clone()));
        pairs.push(("callout-link-color".to_string(), panel.clone()));
        pairs.push(("body-color".to_string(), panel));
    }
    for token in CODE {
        pairs.push((format!("code-{token}"), "ui-code-bg".to_string()));
        // Code inside a callout sits on the page color.
        pairs.push((format!("code-{token}"), "body-bg".to_string()));
    }
    pairs
}

/// The pairs of [`text_pairs`] under 4.5:1, for a list of `theme:` entries.
fn unreadable_pairs(specs: &[&str], dir: &Path) -> Vec<String> {
    let pairs = text_pairs();
    let mut vars: Vec<&str> = pairs
        .iter()
        .flat_map(|(a, b)| [a.as_str(), b.as_str()])
        .collect();
    vars.sort_unstable();
    vars.dedup();

    let parsed = specs.iter().map(|s| ThemeSpec::parse(s).unwrap()).collect();
    let values = probes(&compile_config(&ThemeConfig::new(parsed, true), dir, &vars));
    pairs
        .iter()
        .filter_map(|(fg, bg)| {
            let ratio = contrast(&values[fg], &values[bg]);
            (ratio < 4.5).then(|| {
                let (fg_value, bg_value) = (&values[fg], &values[bg]);
                format!("{specs:?}: ${fg} {fg_value} on ${bg} {bg_value} is {ratio:.2}:1")
            })
        })
        .collect()
}

#[test]
fn text_meets_wcag_aa_in_every_theme() {
    let failures: Vec<String> = all_variants()
        .iter()
        .flat_map(|name| unreadable_pairs(&[name], Path::new("/doc")))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A brand or a user's SCSS can set the page colors to anything, such as a
/// dark page on a light theme. The rest of the palette has to follow.
#[test]
fn text_stays_readable_on_other_page_colors() {
    let dir = tempfile::tempdir().unwrap();
    let pages = [
        (
            "navy",
            "$body-bg: #10132a; $body-color: #e8eaff; $primary: #9fb0ff;",
        ),
        ("black", "$body-bg: #000000; $body-color: #ffffff;"),
        (
            "blue",
            "$body-bg: #f3f6ff; $body-color: #1b1f3b; $primary: #3344cc;",
        ),
        ("white", "$body-bg: #ffffff; $body-color: #111111;"),
    ];
    let mut failures = Vec::new();
    for (page, defaults) in pages {
        let file = format!("{page}.scss");
        std::fs::write(
            dir.path().join(&file),
            format!("/*-- scss:defaults --*/\n{defaults}\n"),
        )
        .unwrap();
        for name in all_variants() {
            failures.extend(unreadable_pairs(&[&name, &file], dir.path()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_primary_color_replaces_the_accent_and_the_links() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("p.scss"),
        "/*-- scss:defaults --*/\n$primary: #3344cc;\n",
    )
    .unwrap();
    let vars = [
        "ui-accent",
        "link-color",
        "callout-link-color",
        "ui-soft-bg",
    ];
    let specs = ["clay", "p.scss"].map(|s| ThemeSpec::parse(s).unwrap());
    let css = compile_config(&ThemeConfig::new(specs.to_vec(), true), dir.path(), &vars);
    let values = probes(&css);
    for name in &vars[..3] {
        assert_eq!(values[*name], "#34c", "{name}");
    }
    // The page colors are still the theme's, and so is the rest.
    assert_eq!(values["ui-soft-bg"], "#f5f3f0");
}

#[test]
fn a_dark_slot_gets_the_dark_version() {
    let pair = map(vec![(
        "theme",
        map(vec![("light", text("clay")), ("dark", text("clay"))]),
    )]);
    let config = ThemeConfig::from_config_value(&pair).unwrap();
    assert_eq!(config.themes, vec![ThemeSpec::parse("clay").unwrap()]);
    let dark = config.dark_variant().unwrap();
    assert_eq!(dark.themes, vec![ThemeSpec::parse("clay-dark").unwrap()]);

    // Bootswatch themes have one version, so nothing changes for them.
    let pair = map(vec![(
        "theme",
        map(vec![("light", text("cosmo")), ("dark", text("cosmo"))]),
    )]);
    let config = ThemeConfig::from_config_value(&pair).unwrap();
    assert_eq!(
        config.dark_variant().unwrap().themes,
        vec![ThemeSpec::parse("cosmo").unwrap()]
    );
}

#[test]
fn theme_heading_sizes_win_over_the_customization_layer() {
    // Quarto's customization layer sets $h1-font-size to 2rem.
    for name in all_variants() {
        let values = probes(&compile(&[&name], &["h1-font-size", "font-size-root"]));
        assert_ne!(values["h1-font-size"], "2rem", "{name}");
        // What the theme leaves alone still comes from that layer.
        assert_eq!(values["font-size-root"], "17px", "{name}");
    }
}

#[test]
fn user_scss_after_the_theme_wins() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("mine.scss"),
        "/*-- scss:defaults --*/\n$primary: #0b5fa5 !default;\n$h1-font-size: 3.21rem !default;\n$text-muted: #515254;\n",
    )
    .unwrap();
    let specs = ["clay", "mine.scss"]
        .iter()
        .map(|s| ThemeSpec::parse(s).unwrap())
        .collect();
    let css = compile_config(
        &ThemeConfig::new(specs, true),
        dir.path(),
        &["link-color", "h1-font-size", "text-muted"],
    );
    let values = probes(&css);
    assert_eq!(values["link-color"], "#0b5fa5");
    assert_eq!(values["h1-font-size"], "3.21rem");
    assert_eq!(values["text-muted"], "#515254");
}

#[test]
fn the_muted_color_reaches_bootstrap() {
    // Quarto's listing layer sets $text-muted to #6c757d ahead of any theme.
    for name in all_variants() {
        let values = probes(&compile(&[&name], &["text-muted", "ui-muted"]));
        assert_eq!(values["text-muted"], values["ui-muted"], "{name}");
    }
}

#[test]
fn a_chosen_code_palette_replaces_the_theme_one() {
    let mut config = ThemeConfig::new(vec![ThemeSpec::parse("clay").unwrap()], true);
    let own = compile_config(&config, Path::new("/doc"), &["code-keyword"]);
    let keyword = probes(&own)["code-keyword"].clone();
    let rule = format!("color:{keyword}");
    assert!(own.contains(&rule), "the theme's palette is the default");

    config.highlight_style = Some(HighlightStyle {
        name: "github-light".to_string(),
        location: None,
    });
    let github = compile_config(&config, Path::new("/doc"), &["code-block-bg"]);
    assert!(!github.contains(&rule), "clay's keyword color must be gone");
    assert!(github.contains("#d73a49"), "github's keyword color");
    assert_eq!(probes(&github)["code-block-bg"], "#fff");
}

/// The font files a compiled theme refers to.
fn referenced_fonts(css: &str) -> Vec<String> {
    let mut names: Vec<String> = css
        .match_indices("fonts/")
        .map(|(i, _)| {
            css[i + 6..]
                .split(['"', '\'', ')'])
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

#[test]
fn every_font_a_theme_refers_to_ships_with_it() {
    for name in all_variants() {
        let theme: BuiltInTheme = name.parse().unwrap();
        let css = compile(&[&name], &[]);
        let mut shipped: Vec<String> = theme
            .font_files()
            .into_iter()
            .map(|f| f.name.to_string())
            .filter(|n| n.ends_with(".woff2"))
            .collect();
        shipped.sort();
        assert!(!shipped.is_empty(), "{name} has fonts");
        assert_eq!(referenced_fonts(&css), shipped, "{name}");
        assert!(
            !css.contains("fonts.googleapis.com"),
            "{name} must not load fonts from the network"
        );
        // The Open Font License travels with the fonts.
        assert!(
            theme
                .font_files()
                .iter()
                .any(|f| f.name.ends_with("-LICENSE.txt"))
        );
    }
    let cosmo: BuiltInTheme = "cosmo".parse().unwrap();
    assert!(cosmo.font_files().is_empty());
}

#[test]
fn themes_can_be_layered_on_a_missing_document_dir() {
    // Built-in themes read nothing from disk.
    let context = ThemeContext::native(PathBuf::from("/does/not/exist"));
    let config = ThemeConfig::new(vec![ThemeSpec::parse("plum").unwrap()], true);
    let out = compile_with_doc_vars(&config, &context, &SassLayer::default()).unwrap();
    assert!(
        out.loaded_files
            .iter()
            .all(|f| f.starts_with("/__quarto_resources__"))
    );
}

// === The default theme ===

fn themes_for(theme: Option<ConfigValue>) -> (Vec<ThemeSpec>, Option<Vec<ThemeSpec>>) {
    let entries = theme.map(|t| ("theme", t)).into_iter().collect::<Vec<_>>();
    let config = ThemeConfig::from_config_value(&map(entries)).unwrap();
    let dark = config.dark_variant().map(|d| d.themes);
    (config.themes, dark)
}

#[test]
fn clay_is_the_default_theme() {
    let clay = vec![ThemeSpec::BuiltIn(BuiltInTheme::Clay)];
    let clay_dark = vec![ThemeSpec::BuiltIn(BuiltInTheme::ClayDark)];

    assert_eq!(themes_for(None), (clay.clone(), None));
    for name in ["default", "Default", "clay"] {
        assert_eq!(themes_for(Some(text(name))), (clay.clone(), None), "{name}");
    }
    let pair = map(vec![("light", text("default")), ("dark", text("default"))]);
    assert_eq!(themes_for(Some(pair)), (clay.clone(), Some(clay_dark)));
    // A pair without a light half gets the default there.
    let darkly = vec![ThemeSpec::BuiltIn(BuiltInTheme::Darkly)];
    let dark_only = map(vec![("dark", text("darkly"))]);
    assert_eq!(themes_for(Some(dark_only)), (clay, Some(darkly)));
}

#[test]
fn quarto_1_default_is_plain_bootstrap() {
    for name in ["quarto-1-default", "Quarto-1-Default"] {
        assert_eq!(themes_for(Some(text(name))), (vec![], None), "{name}");
    }
    let pair = map(vec![
        ("light", text("quarto-1-default")),
        ("dark", text("darkly")),
    ]);
    assert_eq!(themes_for(Some(pair)).0, vec![]);
}

#[test]
fn a_brand_alone_goes_on_top_of_the_default_theme() {
    let brand = map(vec![("color", map(vec![("primary", text("#123456"))]))]);
    let config = ThemeConfig::from_config_value(&map(vec![("brand", brand)])).unwrap();
    assert_eq!(
        config.themes,
        vec![ThemeSpec::BuiltIn(BuiltInTheme::Clay), ThemeSpec::Brand]
    );
}

#[test]
fn custom_scss_alone_still_starts_from_bootstrap() {
    let (themes, _) = themes_for(Some(text("custom.scss")));
    assert_eq!(themes, vec![ThemeSpec::Custom("custom.scss".into())]);
}
