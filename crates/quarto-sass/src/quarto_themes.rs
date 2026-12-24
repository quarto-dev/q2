//! Quarto's own built-in themes: clay, moss, tide and plum.
//!
//! Copyright (c) 2026 Posit, PBC
//!
//! Unlike a Bootswatch theme, which is one SCSS file, each of these is
//! several files of `resources/scss/quarto-themes/` merged into one layer:
//! a base with every rule, the theme's own values, and for a dark version
//! the dark values on top. They also come with fonts, which the render
//! pipeline publishes beside the compiled CSS ([`BuiltInTheme::font_files`]).
//!
//! The code palette is a separate layer ([`load_code_layer`]), because a page
//! that sets `syntax-highlighting:` must get that palette instead.

use std::path::Path;

use crate::error::SassError;
use crate::layer::{merge_layers, parse_layer};
use crate::resources::QUARTO_THEMES_RESOURCES;
use crate::themes::{BuiltInTheme, ThemeSpec};
use crate::types::SassLayer;

/// A font file that ships with a theme. The theme's CSS refers to it as
/// `fonts/<name>`, relative to itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeFontFile {
    pub name: &'static str,
    pub bytes: &'static [u8],
}

/// What one of Quarto's own themes is made of.
struct QuartoTheme {
    /// Stem of the theme's SCSS file.
    stem: &'static str,
    /// Whether this is the dark version.
    dark: bool,
    /// Directories of `resources/theme-fonts/`, each with a matching
    /// `fonts/_<family>.scss`.
    fonts: &'static [&'static str],
}

fn definition(theme: BuiltInTheme) -> Option<QuartoTheme> {
    const CLAY: &[&str] = &["newsreader", "libre-franklin", "ibm-plex-mono"];
    const MOSS: &[&str] = &["literata", "libre-franklin", "ibm-plex-mono"];
    const TIDE: &[&str] = &["ibm-plex-sans", "ibm-plex-mono"];
    const PLUM: &[&str] = &[
        "source-serif-4",
        "fraunces",
        "libre-franklin",
        "ibm-plex-mono",
    ];
    let (stem, dark, fonts) = match theme {
        BuiltInTheme::Clay => ("clay", false, CLAY),
        BuiltInTheme::ClayDark => ("clay", true, CLAY),
        BuiltInTheme::Moss => ("moss", false, MOSS),
        BuiltInTheme::MossDark => ("moss", true, MOSS),
        BuiltInTheme::Tide => ("tide", false, TIDE),
        BuiltInTheme::TideDark => ("tide", true, TIDE),
        BuiltInTheme::Plum => ("plum", false, PLUM),
        BuiltInTheme::PlumDark => ("plum", true, PLUM),
        _ => return None,
    };
    Some(QuartoTheme { stem, dark, fonts })
}

impl BuiltInTheme {
    /// Whether this is one of Quarto's own themes, not a Bootswatch one.
    pub fn is_quarto(&self) -> bool {
        definition(*self).is_some()
    }

    /// The theme to compile when this one is named for dark mode: the dark
    /// version of one of Quarto's own themes, otherwise the theme itself.
    pub fn for_dark_mode(self) -> BuiltInTheme {
        match self {
            BuiltInTheme::Clay => BuiltInTheme::ClayDark,
            BuiltInTheme::Moss => BuiltInTheme::MossDark,
            BuiltInTheme::Tide => BuiltInTheme::TideDark,
            BuiltInTheme::Plum => BuiltInTheme::PlumDark,
            other => other,
        }
    }

    /// The font files this theme's CSS refers to, with their licenses.
    /// Empty for Bootswatch themes. The order is stable.
    pub fn font_files(&self) -> Vec<ThemeFontFile> {
        let Some(theme) = definition(*self) else {
            return Vec::new();
        };
        theme
            .fonts
            .iter()
            .filter_map(|family| quarto_resources::THEME_FONTS_DIR.get_dir(family))
            .flat_map(|dir| dir.files())
            .filter_map(|file| {
                Some(ThemeFontFile {
                    name: file.path().file_name()?.to_str()?,
                    bytes: file.contents(),
                })
            })
            .collect()
    }
}

fn load(file: &str) -> Result<SassLayer, SassError> {
    let content = QUARTO_THEMES_RESOURCES
        .read_str(Path::new(file))
        .ok_or_else(|| SassError::ThemeNotFound(file.to_string()))?;
    parse_layer(content, Some(file))
}

/// The layer of one of Quarto's own themes, or `None` for a Bootswatch one.
///
/// Merging reverses the order of the defaults, so the files listed last
/// here compile first and win.
pub(crate) fn load_quarto_theme(theme: BuiltInTheme) -> Result<Option<SassLayer>, SassError> {
    let Some(theme) = definition(theme) else {
        return Ok(None);
    };
    let mut layers = Vec::new();
    for family in theme.fonts {
        layers.push(load(&format!("fonts/_{family}.scss"))?);
    }
    layers.push(load("_base.scss")?);
    layers.push(load(&format!("{}.scss", theme.stem))?);
    if theme.dark {
        layers.push(load("_dark.scss")?);
        layers.push(load(&format!("{}-dark.scss", theme.stem))?);
    }
    Ok(Some(merge_layers(&layers)))
}

/// The code palette of Quarto's own themes, when `themes` has one of them.
///
/// The caller leaves this out when the page chooses a palette.
pub(crate) fn load_code_layer(themes: &[ThemeSpec]) -> Result<Option<SassLayer>, SassError> {
    let uses_quarto_theme = themes
        .iter()
        .any(|spec| spec.as_builtin().is_some_and(|theme| theme.is_quarto()));
    if uses_quarto_theme {
        load("_code.scss").map(Some)
    } else {
        Ok(None)
    }
}
