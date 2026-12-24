//! Watches the embedded trees, so that a new file in one of them re-embeds it.
//! `include_dir!` tracks edited and deleted files only.

use std::path::Path;

fn main() {
    for dir in [
        "formats",
        "pandoc-resources/filters",
        "pandoc-resources/formats/beamer/pandoc",
        "pandoc-resources/formats/pdf/pandoc",
        "pandoc-resources/formats/typst/pandoc/quarto",
        "pandoc-resources/pandoc/datadir",
        "scss/quarto-themes",
        "theme-fonts",
        "typst-packages",
    ] {
        quarto_build_support::watch_dir(Path::new(dir));
    }
}
