//! Pandoc extension names, for telling a format-string variant (`latex-smart`) from a
//! modifier (`latex+without`). Mirrors `kPandocExtensions` in Quarto 1's
//! `src/core/pandoc/format-extension.ts` (generated there by `update-pandoc.ts`), unsigned.

/// Every Pandoc extension name, sorted.
pub const PANDOC_EXTENSIONS: &[&str] = &[
    "abbreviations",
    "alerts",
    "all_symbols_escapable",
    "amuse",
    "angle_brackets_escapable",
    "ascii_identifiers",
    "attributes",
    "auto_identifiers",
    "autolink_bare_uris",
    "backtick_code_blocks",
    "blank_before_blockquote",
    "blank_before_header",
    "bracketed_spans",
    "citations",
    "definition_lists",
    "east_asian_line_breaks",
    "element_citations",
    "emoji",
    "empty_paragraphs",
    "epub_html_exts",
    "escaped_line_breaks",
    "example_lists",
    "fancy_lists",
    "fenced_code_attributes",
    "fenced_code_blocks",
    "fenced_divs",
    "footnotes",
    "four_space_rule",
    "gfm_auto_identifiers",
    "grid_tables",
    "gutenberg",
    "hard_line_breaks",
    "header_attributes",
    "ignore_line_breaks",
    "implicit_figures",
    "implicit_header_references",
    "inline_code_attributes",
    "inline_notes",
    "intraword_underscores",
    "latex_macros",
    "line_blocks",
    "link_attributes",
    "lists_without_preceding_blankline",
    "literate_haskell",
    "mark",
    "markdown_attribute",
    "markdown_in_html_blocks",
    "mmd_header_identifiers",
    "mmd_link_attributes",
    "mmd_title_block",
    "multiline_tables",
    "native_divs",
    "native_numbering",
    "native_spans",
    "ntb",
    "old_dashes",
    "pandoc_title_block",
    "pipe_tables",
    "raw_attribute",
    "raw_html",
    "raw_markdown",
    "raw_tex",
    "rebase_relative_paths",
    "short_subsuperscripts",
    "shortcut_reference_links",
    "simple_tables",
    "smart",
    "smart_quotes",
    "sourcepos",
    "space_in_atx_header",
    "spaced_reference_links",
    "special_strings",
    "startnum",
    "strikeout",
    "styles",
    "subscript",
    "superscript",
    "table_attributes",
    "table_captions",
    "tagging",
    "task_lists",
    "tex_math_dollars",
    "tex_math_double_backslash",
    "tex_math_gfm",
    "tex_math_single_backslash",
    "wikilinks_title_after_pipe",
    "wikilinks_title_before_pipe",
    "xrefs_name",
    "xrefs_number",
    "yaml_metadata_block",
];

/// Whether `name` (no sign) is a Pandoc extension.
pub fn is_pandoc_extension(name: &str) -> bool {
    PANDOC_EXTENSIONS.binary_search(&name).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sorted_and_unique() {
        assert!(PANDOC_EXTENSIONS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn recognizes_extensions_only() {
        assert!(is_pandoc_extension("smart"));
        assert!(is_pandoc_extension("raw_html"));
        assert!(!is_pandoc_extension("without"));
        assert!(!is_pandoc_extension("draft"));
    }
}
