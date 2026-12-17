// Query source: tree_sitter_r::HIGHLIGHTS_QUERY (pinned in Cargo.toml).
//
// That query tags `if`/`else` as `@conditional` and `for`/`while`/`repeat`
// as `@repeat`, the older bare names. Every other grammar here uses
// `@keyword.conditional` and `@keyword.repeat`, and both the render CSS and
// the editor legend key on the `keyword` root, so the bare names would leave
// R's loops and conditionals uncolored. Rename them when the query loads.
use tree_sitter_highlight::HighlightConfiguration;

use crate::error::HighlightError;
use crate::langs::build_for;

pub(crate) fn build() -> Result<(HighlightConfiguration, Vec<String>), HighlightError> {
    let query = tree_sitter_r::HIGHLIGHTS_QUERY
        .replace("@conditional", "@keyword.conditional")
        .replace("@repeat", "@keyword.repeat");
    build_for(tree_sitter_r::LANGUAGE.into(), "r", &query, "", "")
}
