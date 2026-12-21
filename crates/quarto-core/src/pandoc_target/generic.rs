//! The table-driven [`GenericTarget`]s: pandoc writers that need no
//! format-specific code, only a writer name and a fixed argument list.
//! (Decision D40: roughly 35 trivial writers share one table instead of
//! one module each.)

use crate::format::FormatIdentifier;

/// A pandoc writer with no format-specific logic.
#[derive(Debug, PartialEq, Eq)]
pub struct GenericTarget {
    /// The identifier this row serves.
    pub id: FormatIdentifier,
    /// The pandoc writer name passed as `-t`. It is never the output
    /// extension: gfm and commonmark write `.md`, opendocument and the
    /// docbooks write `.xml`, and a fall-through to the extension would
    /// select the wrong pandoc writer or none at all.
    pub writer: &'static str,
    /// Extra pandoc flags beyond the shared `-f json -t <writer> -o <out>`.
    pub args: &'static [&'static str],
}

const NONE: &[&str] = &[];
/// Q1's `plaintextFormat` family (and `rtfFormat`) render standalone.
/// `--default-image-extension` is not repeated here: decision D2 gives it a
/// single sink in `format_defaults::build_forwarded_args`.
const STANDALONE: &[&str] = &["--standalone"];
/// Q1's `createHtmlPresentationFormat`: the decks rely on their own CSS and
/// JS for layout, and pandoc's soft wrapping would corrupt attribute-heavy
/// slide markup.
const STANDALONE_NOWRAP: &[&str] = &["--standalone", "--wrap", "none"];

/// Every table-driven target.
pub static GENERIC_TARGETS: &[GenericTarget] = &[
    GenericTarget {
        id: FormatIdentifier::Docx,
        writer: "docx",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Pptx,
        writer: "pptx",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Epub,
        writer: "epub",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Gfm,
        writer: "gfm",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::CommonMark,
        writer: "commonmark",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Odt,
        writer: "odt",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Opendocument,
        writer: "opendocument",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Rtf,
        writer: "rtf",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Fb2,
        writer: "fb2",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Plain,
        writer: "plain",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Rst,
        writer: "rst",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Org,
        writer: "org",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Muse,
        writer: "muse",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Ms,
        writer: "ms",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Man,
        writer: "man",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Texinfo,
        writer: "texinfo",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Tei,
        writer: "tei",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Zimwiki,
        writer: "zimwiki",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Dokuwiki,
        writer: "dokuwiki",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Haddock,
        writer: "haddock",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Json,
        writer: "json",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Native,
        writer: "native",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Icml,
        writer: "icml",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Jira,
        writer: "jira",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Mediawiki,
        writer: "mediawiki",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Xwiki,
        writer: "xwiki",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Textile,
        writer: "textile",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Docbook,
        writer: "docbook",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Docbook4,
        writer: "docbook4",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Docbook5,
        writer: "docbook5",
        args: STANDALONE,
    },
    GenericTarget {
        id: FormatIdentifier::Markdown,
        writer: "markdown",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::MarkdownStrict,
        writer: "markdown_strict",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::MarkdownPhpExtra,
        writer: "markdown_phpextra",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::MarkdownGithub,
        writer: "markdown_github",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::MarkdownMmd,
        writer: "markdown_mmd",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Markua,
        writer: "markua",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::CommonmarkX,
        writer: "commonmark_x",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Djot,
        writer: "djot",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::T2t,
        writer: "t2t",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Xml,
        writer: "xml",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Ansi,
        writer: "ansi",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Vimdoc,
        writer: "vimdoc",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Bbcode,
        writer: "bbcode",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::BbcodeSteam,
        writer: "bbcode_steam",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::BbcodePhpbb,
        writer: "bbcode_phpbb",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::BbcodeFluxbb,
        writer: "bbcode_fluxbb",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::BbcodeHubzilla,
        writer: "bbcode_hubzilla",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::BbcodeXenforo,
        writer: "bbcode_xenforo",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::Chunkedhtml,
        writer: "chunkedhtml",
        args: NONE,
    },
    GenericTarget {
        id: FormatIdentifier::S5,
        writer: "s5",
        args: STANDALONE_NOWRAP,
    },
    GenericTarget {
        id: FormatIdentifier::Dzslides,
        writer: "dzslides",
        args: STANDALONE_NOWRAP,
    },
    GenericTarget {
        id: FormatIdentifier::Slidy,
        writer: "slidy",
        args: STANDALONE_NOWRAP,
    },
    GenericTarget {
        id: FormatIdentifier::Slideous,
        writer: "slideous",
        args: STANDALONE_NOWRAP,
    },
];

/// Look up the row for `id`.
pub fn lookup(id: FormatIdentifier) -> Option<&'static GenericTarget> {
    GENERIC_TARGETS.iter().find(|t| t.id == id)
}

impl GenericTarget {
    /// The raw block format in which this writer keeps the folded `rendered.includes.*`, or
    /// `None` when the writer prints none of `header-includes`, `include-before` and
    /// `include-after` (so folding would only add metadata keys, as in `json` output).
    ///
    /// A pandoc writer keeps a metadata raw block only when its format matches the writer's
    /// own, as in Quarto 1's `addInclude`: `html` for the HTML-based writers, the writer's
    /// name otherwise, except `docbook` for the DocBook versions. The rows that pass no
    /// `--standalone` never apply a template, so they have no raw format either.
    pub fn include_raw_format(&self) -> Option<&'static str> {
        match self.writer {
            "s5" | "dzslides" | "slidy" | "slideous" => Some("html"),
            "docbook" | "docbook4" | "docbook5" => Some("docbook"),
            "rst" => Some("rst"),
            "org" => Some("org"),
            "muse" => Some("muse"),
            "plain" => Some("plain"),
            "rtf" => Some("rtf"),
            "ms" => Some("ms"),
            "man" => Some("man"),
            "texinfo" => Some("texinfo"),
            "mediawiki" => Some("mediawiki"),
            "dokuwiki" => Some("dokuwiki"),
            "zimwiki" => Some("zimwiki"),
            "xwiki" => Some("xwiki"),
            "textile" => Some("textile"),
            "jira" => Some("jira"),
            "tei" => Some("tei"),
            _ => None,
        }
    }
}

#[cfg(test)]
mod include_raw_format_tests {
    use super::*;

    /// A writer that folds includes needs a template, which pandoc applies only with
    /// `--standalone`.
    #[test]
    fn every_folding_row_is_standalone() {
        for target in GENERIC_TARGETS {
            if target.include_raw_format().is_some() {
                assert!(
                    target.args.contains(&"--standalone"),
                    "{}: folds includes but passes no --standalone",
                    target.writer
                );
            }
        }
    }
}
