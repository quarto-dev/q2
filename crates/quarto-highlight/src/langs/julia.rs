use tree_sitter_highlight::HighlightConfiguration;

use crate::error::HighlightError;
use crate::langs::build_for;

const HIGHLIGHTS: &str = quarto_resources::HIGHLIGHTS_JULIA_HIGHLIGHTS_SCM;

pub(crate) fn build() -> Result<(HighlightConfiguration, Vec<String>), HighlightError> {
    build_for(
        tree_sitter_julia::LANGUAGE.into(),
        "julia",
        HIGHLIGHTS,
        "",
        "",
    )
}
