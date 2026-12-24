//! The mutation check (QPR plan 4b): the identity oracle is only worth what it
//! can see. Each mutation removes a filter entry, or changes a line inside
//! one, in a scratch copy of the live share tree, and requires the named
//! recordings to differ from the baseline. A corpus that stays green under one
//! of these is blind there.
//!
//! `QPR_MUTATION_REPORT=1` replays the whole corpus per mutation and prints
//! what each one reaches.

#![cfg(unix)]

use std::path::Path;

use quarto_core::pandoc_filters::PANDOC_PIN;

use crate::pandoc_replay_identity::{pandoc_is_pinned, run_identity_over, stage_live};

enum Edit {
    /// Drop the entry from the assembled filter list.
    Remove(&'static str),
    /// Replace every occurrence of `from` in a share-tree file.
    Replace {
        file: &'static str,
        from: &'static str,
        to: &'static str,
    },
}

struct Mutation {
    name: &'static str,
    edit: Edit,
    /// Recordings that must differ.
    fails: &'static [&'static str],
}

const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "flags",
        edit: Edit::Remove("flags"),
        fails: &["annotations-docx", "features-typst"],
    },
    Mutation {
        name: "pre-table-captions",
        edit: Edit::Remove("pre-table-captions"),
        fails: &[
            "floats-docx",
            "floats-pptx",
            "floats-epub",
            "floats-latex",
            "floats-beamer",
        ],
    },
    Mutation {
        name: "pre-code-annotations",
        edit: Edit::Remove("pre-code-annotations"),
        fails: &[
            "annotations-docx",
            "annotations-pptx",
            "annotations-epub",
            "annotations-typst",
            "annotations-latex",
            "annotations-beamer",
            "q1-code-annotations-latex",
        ],
    },
    Mutation {
        name: "post-render-typst-fixups",
        edit: Edit::Remove("post-render-typst-fixups"),
        fails: &["features-typst"],
    },
    Mutation {
        name: "post-render-docx-fixups",
        edit: Edit::Remove("post-render-docx-fixups"),
        fails: &["callout-table-docx", "features-docx"],
    },
    Mutation {
        name: "pre-contents-shortcode-filter",
        edit: Edit::Remove("pre-contents-shortcode-filter"),
        fails: &[
            "synthetic-contents-shortcode-docx",
            "synthetic-contents-shortcode-typst",
        ],
    },
    Mutation {
        name: "pre-combined-hidden",
        edit: Edit::Remove("pre-combined-hidden"),
        fails: &[
            "synthetic-combined-hidden-docx",
            "synthetic-combined-hidden-typst",
        ],
    },
    Mutation {
        name: "strip-notes-from-hidden",
        edit: Edit::Remove("strip-notes-from-hidden"),
        fails: &["features-docx", "features-typst"],
    },
    Mutation {
        name: "post-landscape-div",
        edit: Edit::Remove("post-landscape-div"),
        fails: &["features-docx", "features-latex"],
    },
    Mutation {
        name: "post-cell-cleanup",
        edit: Edit::Remove("post-cell-cleanup"),
        fails: &["features-typst"],
    },
    Mutation {
        name: "post-choose-cell_renderings",
        edit: Edit::Remove("post-choose-cell_renderings"),
        fails: &["features-docx"],
    },
    Mutation {
        name: "layout-panels",
        edit: Edit::Remove("layout-panels"),
        fails: &["features-docx", "floats-typst"],
    },
    Mutation {
        name: "post-render-pandoc3-figure",
        edit: Edit::Remove("post-render-pandoc3-figure"),
        fails: &["features-latex", "alt-caption-typst"],
    },
    Mutation {
        name: "astpipeline-process-tables",
        edit: Edit::Remove("astpipeline-process-tables"),
        fails: &["features-docx", "raw-html-typst-typst"],
    },
    Mutation {
        name: "crossref-preprocess-floats",
        edit: Edit::Remove("crossref-preprocess-floats"),
        fails: &["floats-docx", "floats-latex", "floats-beamer"],
    },
    Mutation {
        name: "layout-columns",
        edit: Edit::Remove("layout-columns"),
        fails: &["margin-table-latex", "margin-table-typst"],
    },
    Mutation {
        name: "layout-cites",
        edit: Edit::Remove("layout-cites"),
        fails: &[
            "margin-cites-latex",
            "margin-cites-beamer",
            "q1-margin-citations-latex",
        ],
    },
    Mutation {
        name: "post-render-latex",
        edit: Edit::Remove("post-render-latex"),
        fails: &[
            "callouts-latex",
            "callouts-beamer",
            "numbered-callouts-latex",
            "numbered-callouts-fr-latex",
        ],
    },
    Mutation {
        name: "post-render-typst-css-to-props",
        edit: Edit::Remove("post-render-typst-css-to-props"),
        fails: &["raw-html-typst-typst"],
    },
    Mutation {
        name: "post-render-gfm-fixups",
        edit: Edit::Remove("post-render-gfm-fixups"),
        fails: &["callout-table-gfm", "features-gfm"],
    },
    Mutation {
        name: "layout-meta-inject-latex-packages",
        edit: Edit::Remove("layout-meta-inject-latex-packages"),
        fails: &["callouts-latex", "callouts-beamer"],
    },
    // Decision 102: the docx fig-alt fold-back.
    Mutation {
        name: "docx-image-caption",
        edit: Edit::Replace {
            file: "filters/quarto-post/docx.lua",
            from: "image.caption = pandoc.Inlines{pandoc.Str(alt)}",
            to: "",
        },
        fails: &["callout-table-docx", "features-docx"],
    },
    // The docx callout and the table that draws it: title paragraph spacing
    // and the icon cell's paragraph spacing.
    Mutation {
        name: "docx-callout-title-spacing",
        edit: Edit::Replace {
            file: "filters/quarto-post/docx.lua",
            from: r#"openXmlPara(pandoc.Para(title), 'w:before="16" w:after="16"')"#,
            to: r#"openXmlPara(pandoc.Para(title), 'w:before="0" w:after="0"')"#,
        },
        fails: &["callouts-docx"],
    },
    Mutation {
        name: "docx-callout-icon-cell-spacing",
        edit: Edit::Replace {
            file: "filters/quarto-post/docx.lua",
            from: r#"<w:spacing w:before="0" w:after="0" />\n<w:textAlignment"#,
            to: r#"<w:spacing w:before="8" w:after="8" />\n<w:textAlignment"#,
        },
        fails: &["callouts-docx", "callout-table-docx"],
    },
    // Without the profile's `when` exclusion a single-file book anchors a
    // chapter's image twice.
    Mutation {
        name: "single-file-book-exclusion",
        edit: Edit::Replace {
            file: "filters/modules/quarto-host-excluded.lua",
            from: r#"["init-metadata-resource-refs/resource_refs_image"]"#,
            to: r#"["unused"]"#,
        },
        fails: &["book-epub", "book-latex", "book-typst"],
    },
    Mutation {
        name: "latex-callout-tcolorbox",
        edit: Edit::Replace {
            file: "filters/quarto-post/latex.lua",
            from: "\\begin{tcolorbox}[enhanced jigsaw, ",
            to: "\\begin{tcolorbox}[enhanced, ",
        },
        fails: &["callouts-latex", "callouts-beamer"],
    },
];

fn apply(share: &Path, edit: &Edit) {
    match edit {
        Edit::Remove(entry) => {
            let path = share.join("filters/main.lua");
            let text = std::fs::read_to_string(&path).unwrap();
            let anchor = "local result = run_as_extended_ast({";
            assert_eq!(text.matches(anchor).count(), 1, "mutation anchor moved");
            let drop = format!(
                "local removed = 0\n\
                 for i = #quarto_filter_list, 1, -1 do\n\
                 \x20 if quarto_filter_list[i].name == {entry:?} then\n\
                 \x20   table.remove(quarto_filter_list, i)\n\
                 \x20   removed = removed + 1\n\
                 \x20 end\n\
                 end\n\
                 assert(removed > 0, \"no filter entry \" .. {entry:?})\n"
            );
            std::fs::write(&path, text.replace(anchor, &format!("{drop}{anchor}"))).unwrap();
        }
        Edit::Replace { file, from, to } => {
            let path = share.join(file);
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains(from), "{file}: mutation anchor moved");
            std::fs::write(&path, text.replace(from, to)).unwrap();
        }
    }
}

#[test]
fn every_mutation_is_seen_by_the_corpus() {
    if !pandoc_is_pinned() {
        eprintln!("SKIPPED: pandoc {PANDOC_PIN} is not on PATH");
        return;
    }
    let report = std::env::var_os("QPR_MUTATION_REPORT").is_some();
    let mut blind = Vec::new();
    for mutation in MUTATIONS {
        let scratch = tempfile::tempdir().unwrap();
        let (share, templates) = stage_live(scratch.path());
        apply(&share, &mutation.edit);
        let outcomes = run_identity_over(&share, &templates, &|_| Vec::new(), &|name| {
            report || mutation.fails.contains(&name)
        });
        let seen: Vec<&str> = outcomes
            .iter()
            .filter(|o| !o.failures.is_empty())
            .map(|o| o.name.as_str())
            .collect();
        if report {
            println!(
                "{}: {} of {}: {seen:?}",
                mutation.name,
                seen.len(),
                outcomes.len()
            );
        }
        for name in mutation.fails {
            if !seen.contains(name) {
                blind.push(format!("{}: {name} did not differ", mutation.name));
            }
        }
    }
    assert!(blind.is_empty(), "{}", blind.join("\n"));
}
