//! Every file of `resources/` that is compiled into a Quarto binary.
//!
//! This crate's package root *is* the `resources/` directory. That is the
//! point of it: cargo records a file a crate embeds by a path relative to
//! the package when the file is inside the package, and by absolute path
//! when it is not. Embedding these files from `quarto-core` or
//! `quarto-sass` (with `include_str!("../../../resources/...")`) tied
//! those crates' build fingerprints to the location of the checkout, so a
//! build tree could not be reused from another checkout (bd-brei3r4s).
//!
//! Embed a `resources/` file by adding an item here and referring to it
//! from the crate that needs it, never by reaching into `resources/` from
//! another crate. Items are named after the path, so
//! `js/tabby/tabby.js` is [`JS_TABBY_TABBY_JS`], and a directory embedded
//! whole carries a `_DIR` suffix.
//!
//! Text files are `&str`; use `.as_bytes()` (it is `const`) where bytes
//! are wanted. Files that are not UTF-8 are `&[u8]`.
//!
//! The item list below is sorted by path.

use include_dir::{Dir, include_dir};

/// `resources/extension-subtrees/julia-engine/_extensions/`, embedded whole.
pub static EXTENSION_SUBTREES_JULIA_ENGINE_EXTENSIONS_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/extension-subtrees/julia-engine/_extensions");

/// `resources/extension-subtrees/orange-book/_extensions/`, embedded whole.
pub static EXTENSION_SUBTREES_ORANGE_BOOK_EXTENSIONS_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/extension-subtrees/orange-book/_extensions");

/// `resources/extensions/`, embedded whole.
pub static EXTENSIONS_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/extensions");

/// `resources/formats/`, embedded whole.
pub static FORMATS_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/formats");

/// `resources/formats/docx/`, embedded whole.
pub static FORMATS_DOCX_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/formats/docx");

/// `resources/language/`, embedded whole.
pub static LANGUAGE_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/language");

/// `resources/pandoc/highlight-styles/`, embedded whole.
pub static PANDOC_HIGHLIGHT_STYLES_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/pandoc/highlight-styles");

/// `resources/pandoc-resources/filters/`, embedded whole.
pub static PANDOC_RESOURCES_FILTERS_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/pandoc-resources/filters");

/// `resources/pandoc-resources/formats/beamer/pandoc/`, embedded whole.
pub static PANDOC_RESOURCES_FORMATS_BEAMER_PANDOC_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/pandoc-resources/formats/beamer/pandoc");

/// `resources/pandoc-resources/formats/pdf/pandoc/`, embedded whole.
pub static PANDOC_RESOURCES_FORMATS_PDF_PANDOC_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/pandoc-resources/formats/pdf/pandoc");

/// `resources/pandoc-resources/formats/typst/pandoc/quarto/`, embedded whole.
pub static PANDOC_RESOURCES_FORMATS_TYPST_PANDOC_QUARTO_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/pandoc-resources/formats/typst/pandoc/quarto");

/// `resources/pandoc-resources/pandoc/datadir/`, embedded whole.
pub static PANDOC_RESOURCES_PANDOC_DATADIR_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/pandoc-resources/pandoc/datadir");

/// `resources/scss/bootstrap/`, embedded whole.
pub static SCSS_BOOTSTRAP_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/scss/bootstrap");

/// `resources/scss/bootstrap/dist/sass-utils/`, embedded whole.
pub static SCSS_BOOTSTRAP_DIST_SASS_UTILS_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/scss/bootstrap/dist/sass-utils");

/// `resources/scss/bootstrap/dist/scss/`, embedded whole.
pub static SCSS_BOOTSTRAP_DIST_SCSS_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/scss/bootstrap/dist/scss");

/// `resources/scss/bootstrap/themes/`, embedded whole.
pub static SCSS_BOOTSTRAP_THEMES_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/scss/bootstrap/themes");

/// `resources/scss/bslib/`, embedded whole.
pub static SCSS_BSLIB_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/scss/bslib");

/// `resources/scss/dashboard/`, embedded whole.
pub static SCSS_DASHBOARD_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/scss/dashboard");

/// `resources/scss/html/templates/`, embedded whole.
pub static SCSS_HTML_TEMPLATES_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/scss/html/templates");

/// `resources/scss/quarto-themes/`, embedded whole.
pub static SCSS_QUARTO_THEMES_DIR: Dir<'static> =
    include_dir!("$CARGO_MANIFEST_DIR/scss/quarto-themes");

/// `resources/scss/revealjs/`, embedded whole.
pub static SCSS_REVEALJS_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/scss/revealjs");

/// `resources/theme-fonts/`, embedded whole.
pub static THEME_FONTS_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/theme-fonts");

/// `resources/typst-packages/`, embedded whole.
pub static TYPST_PACKAGES_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/typst-packages");

/// `resources/attribution/viewer.css`
pub const ATTRIBUTION_VIEWER_CSS: &str = include_str!("../attribution/viewer.css");

/// `resources/attribution/viewer.js`
pub const ATTRIBUTION_VIEWER_JS: &str = include_str!("../attribution/viewer.js");

/// `resources/bootstrap-icons/bootstrap-icons.css`
pub const BOOTSTRAP_ICONS_BOOTSTRAP_ICONS_CSS: &str =
    include_str!("../bootstrap-icons/bootstrap-icons.css");

/// `resources/bootstrap-icons/bootstrap-icons.woff`
pub const BOOTSTRAP_ICONS_BOOTSTRAP_ICONS_WOFF: &[u8] =
    include_bytes!("../bootstrap-icons/bootstrap-icons.woff");

/// `resources/emiljs/emiljs-build.mjs`: emil.js's embedded build. It runs
/// in a Node subprocess, so it is not compiled into WASM builds (3 MB).
#[cfg(not(target_arch = "wasm32"))]
pub const EMILJS_EMILJS_BUILD_MJS: &str = include_str!("../emiljs/emiljs-build.mjs");

/// `resources/emiljs/emiljs-build.mjs.sha256`
#[cfg(not(target_arch = "wasm32"))]
pub const EMILJS_EMILJS_BUILD_MJS_SHA256: &str = include_str!("../emiljs/emiljs-build.mjs.sha256");

/// `resources/emiljs/VERSION`
pub const EMILJS_VERSION: &str = include_str!("../emiljs/VERSION");

/// `resources/extension-build/esbuild.json`
pub const EXTENSION_BUILD_ESBUILD_JSON: &str = include_str!("../extension-build/esbuild.json");

/// `resources/graphviz/viz-global.js`
pub const GRAPHVIZ_VIZ_GLOBAL_JS: &str = include_str!("../graphviz/viz-global.js");

/// `resources/hephaestus/fonts/roboto-bold.ttf`
pub const HEPHAESTUS_FONTS_ROBOTO_BOLD_TTF: &[u8] =
    include_bytes!("../hephaestus/fonts/roboto-bold.ttf");

/// `resources/hephaestus/fonts/roboto-bolditalic.ttf`
pub const HEPHAESTUS_FONTS_ROBOTO_BOLDITALIC_TTF: &[u8] =
    include_bytes!("../hephaestus/fonts/roboto-bolditalic.ttf");

/// `resources/hephaestus/fonts/roboto-italic.ttf`
pub const HEPHAESTUS_FONTS_ROBOTO_ITALIC_TTF: &[u8] =
    include_bytes!("../hephaestus/fonts/roboto-italic.ttf");

/// `resources/hephaestus/fonts/roboto-regular.ttf`
pub const HEPHAESTUS_FONTS_ROBOTO_REGULAR_TTF: &[u8] =
    include_bytes!("../hephaestus/fonts/roboto-regular.ttf");

/// `resources/highlights/julia/highlights.scm`
pub const HIGHLIGHTS_JULIA_HIGHLIGHTS_SCM: &str =
    include_str!("../highlights/julia/highlights.scm");

/// `resources/js/anchor/anchor.min.js`
pub const JS_ANCHOR_ANCHOR_MIN_JS: &str = include_str!("../js/anchor/anchor.min.js");

/// `resources/js/bootstrap/bootstrap.bundle.min.js`
pub const JS_BOOTSTRAP_BOOTSTRAP_BUNDLE_MIN_JS: &str =
    include_str!("../js/bootstrap/bootstrap.bundle.min.js");

/// `resources/js/bslib/components.js`
pub const JS_BSLIB_COMPONENTS_JS: &str = include_str!("../js/bslib/components.js");

/// `resources/js/bslib/web-components.js`
pub const JS_BSLIB_WEB_COMPONENTS_JS: &str = include_str!("../js/bslib/web-components.js");

/// `resources/js/clipboard/clipboard.min.js`
pub const JS_CLIPBOARD_CLIPBOARD_MIN_JS: &str = include_str!("../js/clipboard/clipboard.min.js");

/// `resources/js/clipboard/code-copy-init.js`
pub const JS_CLIPBOARD_CODE_COPY_INIT_JS: &str = include_str!("../js/clipboard/code-copy-init.js");

/// `resources/js/code-annotations/code-annotations.js`
pub const JS_CODE_ANNOTATIONS_CODE_ANNOTATIONS_JS: &str =
    include_str!("../js/code-annotations/code-annotations.js");

/// `resources/js/dashboard/quarto-dashboard.js`
pub const JS_DASHBOARD_QUARTO_DASHBOARD_JS: &str =
    include_str!("../js/dashboard/quarto-dashboard.js");

/// `resources/js/dashboard/stickythead.js`
pub const JS_DASHBOARD_STICKYTHEAD_JS: &str = include_str!("../js/dashboard/stickythead.js");

/// `resources/js/glightbox/glightbox.min.css`
pub const JS_GLIGHTBOX_GLIGHTBOX_MIN_CSS: &str = include_str!("../js/glightbox/glightbox.min.css");

/// `resources/js/glightbox/glightbox.min.js`
pub const JS_GLIGHTBOX_GLIGHTBOX_MIN_JS: &str = include_str!("../js/glightbox/glightbox.min.js");

/// `resources/js/headroom/headroom.min.js`
pub const JS_HEADROOM_HEADROOM_MIN_JS: &str = include_str!("../js/headroom/headroom.min.js");

/// `resources/js/quarto-components/quarto-components.js`
pub const JS_QUARTO_COMPONENTS_QUARTO_COMPONENTS_JS: &str =
    include_str!("../js/quarto-components/quarto-components.js");

/// `resources/js/quarto-nav/quarto-nav.js`
pub const JS_QUARTO_NAV_QUARTO_NAV_JS: &str = include_str!("../js/quarto-nav/quarto-nav.js");

/// `resources/js/quarto-toc/quarto-toc.js`
pub const JS_QUARTO_TOC_QUARTO_TOC_JS: &str = include_str!("../js/quarto-toc/quarto-toc.js");

/// `resources/js/react/build-info.json`
pub const JS_REACT_BUILD_INFO_JSON: &str = include_str!("../js/react/build-info.json");

/// `resources/js/react/react-dom-client.js`
pub const JS_REACT_REACT_DOM_CLIENT_JS: &str = include_str!("../js/react/react-dom-client.js");

/// `resources/js/react/react-dom.js`
pub const JS_REACT_REACT_DOM_JS: &str = include_str!("../js/react/react-dom.js");

/// `resources/js/react/react-jsx-runtime.js`
pub const JS_REACT_REACT_JSX_RUNTIME_JS: &str = include_str!("../js/react/react-jsx-runtime.js");

/// `resources/js/react/react.js`
pub const JS_REACT_REACT_JS: &str = include_str!("../js/react/react.js");

/// `resources/js/tabby/tabby-init.js`
pub const JS_TABBY_TABBY_INIT_JS: &str = include_str!("../js/tabby/tabby-init.js");

/// `resources/js/tabby/tabby.js`
pub const JS_TABBY_TABBY_JS: &str = include_str!("../js/tabby/tabby.js");

/// `resources/js/tabsets/tabsets.js`
pub const JS_TABSETS_TABSETS_JS: &str = include_str!("../js/tabsets/tabsets.js");

/// `resources/listing/list.min.js`
pub const LISTING_LIST_MIN_JS: &str = include_str!("../listing/list.min.js");

/// `resources/listing/quarto-listing.js`
pub const LISTING_QUARTO_LISTING_JS: &str = include_str!("../listing/quarto-listing.js");

/// `resources/mermaid/mermaid.min.js`
pub const MERMAID_MERMAID_MIN_JS: &str = include_str!("../mermaid/mermaid.min.js");

/// `resources/pandoc-wasm.json`
pub const PANDOC_WASM_JSON: &str = include_str!("../pandoc-wasm.json");

/// `resources/revealjs/plugins/line-highlight/line-highlight.css`
pub const REVEALJS_PLUGINS_LINE_HIGHLIGHT_LINE_HIGHLIGHT_CSS: &str =
    include_str!("../revealjs/plugins/line-highlight/line-highlight.css");

/// `resources/revealjs/plugins/line-highlight/line-highlight.js`
pub const REVEALJS_PLUGINS_LINE_HIGHLIGHT_LINE_HIGHLIGHT_JS: &str =
    include_str!("../revealjs/plugins/line-highlight/line-highlight.js");

/// `resources/revealjs/quarto-reveal.css`
pub const REVEALJS_QUARTO_REVEAL_CSS: &str = include_str!("../revealjs/quarto-reveal.css");

/// `resources/revealjs/reset.css`
pub const REVEALJS_RESET_CSS: &str = include_str!("../revealjs/reset.css");

/// `resources/revealjs/reveal.css`
pub const REVEALJS_REVEAL_CSS: &str = include_str!("../revealjs/reveal.css");

/// `resources/revealjs/reveal.js`
pub const REVEALJS_REVEAL_JS: &str = include_str!("../revealjs/reveal.js");

/// `resources/revealjs/theme/white.css`
pub const REVEALJS_THEME_WHITE_CSS: &str = include_str!("../revealjs/theme/white.css");

/// `resources/scss/html/templates/highlight-default.scss`
pub const SCSS_HTML_TEMPLATES_HIGHLIGHT_DEFAULT_SCSS: &str =
    include_str!("../scss/html/templates/highlight-default.scss");

/// `resources/search/autocomplete-preset-algolia.umd.js`
pub const SEARCH_AUTOCOMPLETE_PRESET_ALGOLIA_UMD_JS: &str =
    include_str!("../search/autocomplete-preset-algolia.umd.js");

/// `resources/search/autocomplete.umd.js`
pub const SEARCH_AUTOCOMPLETE_UMD_JS: &str = include_str!("../search/autocomplete.umd.js");

/// `resources/search/quarto-search.js`
pub const SEARCH_QUARTO_SEARCH_JS: &str = include_str!("../search/quarto-search.js");

/// `resources/search/search-by-algolia.svg`
pub const SEARCH_SEARCH_BY_ALGOLIA_SVG: &str = include_str!("../search/search-by-algolia.svg");
