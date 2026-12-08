//! KOMA-script defaulting, the `scrbook` rule, the heading shift and the `classoption`
//! de-duplication of the LaTeX output (plan 3.5; `format-pdf.ts:160-326`,
//! `pandoc.ts:1456-1491`).
//!
//! Every function here is pure over the resolved metadata (and, for the shift, the block list), so
//! the order in which [`super::tex::prepare_ast`] calls them is the contract: the shift reads
//! `number-sections` as the user set it, **before** the `scrbook` rule turns it on.

use quarto_pandoc_types::{Block, ConfigValue, Inline, Str};
use quarto_source_map::{By, SourceInfo};

use super::tex_template::has_custom_template;
use crate::stage::stages::has_level_one_heading;
use crate::tex_dispatch::{CapLoc, caption_locations};

/// The classes Quarto keeps KOMA defaulting on for. Quarto 1's list reads `srcbook`, a typo
/// (D8); this one reads `scrbook`, so a `scrbook` document now receives the defaults. List the
/// divergence on the differences page (plan 10.3).
const KOMA_CLASSES: &[&str] = &["scrbook", "scrreprt", "scrreport", "scrartcl", "scrarticle"];

fn generated() -> SourceInfo {
    SourceInfo::generated(By::unknown())
}

/// A text value shaped as the YAML reader shapes a bare string: inlines, which Pandoc exposes to
/// Lua as `MetaInlines`. The layout filter reads `papersize[1].text`, which fails on a plain
/// `MetaString`.
fn text_value(text: impl Into<String>) -> ConfigValue {
    ConfigValue::new_inlines(
        vec![Inline::Str(Str {
            text: text.into(),
            source_info: generated(),
        })],
        generated(),
    )
}

/// `--shift-heading-level-by` for a TeX document, or `None` (`format-pdf.ts:299-311`).
///
/// `Some(-1)` when the resolved blocks hold no level-1 heading, `number-sections` is on **as the
/// user set it** (call this before [`force_scrbook_numbering`]), and neither `top-level-division`
/// nor `shift-heading-level-by` is set. Quarto 1 scans the source markdown; this scans the
/// resolved AST, so a heading that `results: asis` code output produced counts. A key set on
/// the command line reaches the merged metadata before this point, so metadata is the one place
/// to look.
pub fn heading_shift(blocks: &[Block], meta: &ConfigValue) -> Option<i64> {
    let numbered = meta.get("number-sections").and_then(|v| v.as_bool()) == Some(true);
    if numbered
        && !has_level_one_heading(blocks)
        && meta.get("top-level-division").is_none()
        && meta.get("shift-heading-level-by").is_none()
    {
        Some(-1)
    } else {
        None
    }
}

/// `documentclass: scrbook` turns `number-sections` on unless the user set it to `false`
/// (`format-pdf.ts:319-326`, quarto-cli#2369).
pub fn force_scrbook_numbering(meta: &mut ConfigValue) {
    let scrbook = meta
        .get("documentclass")
        .and_then(|v| v.as_plain_text())
        .as_deref()
        == Some("scrbook");
    let off = meta.get("number-sections").and_then(|v| v.as_bool()) == Some(false);
    if scrbook && !off {
        meta.insert_path(
            &["number-sections"],
            ConfigValue::new_bool(true, generated()),
        );
    }
}

/// Apply the KOMA defaults (`format-pdf.ts:160-260`) and return the `\KOMAoption` header include
/// they add, or `None` when they do not apply: a custom `template` or `template-partials`, or a
/// `documentclass` outside [`KOMA_CLASSES`], turns them off.
///
/// The defaults merge under the user's metadata as Quarto 1's `mergeConfigs` does: scalars the
/// user set win, and `classoption` concatenates (defaults first). A default option is dropped only
/// when the user's `classoption` is an array that already sets the same `name=`; a string value
/// does not suppress it.
pub fn apply_koma_defaults(meta: &mut ConfigValue) -> Option<String> {
    let class = meta.get("documentclass").and_then(|v| v.as_plain_text());
    if has_custom_template(meta) || class.as_deref().is_some_and(|c| !KOMA_CLASSES.contains(&c)) {
        return None;
    }

    let locations = caption_locations(meta);
    let mut captions = vec![if locations.table == CapLoc::Top {
        "tableheading"
    } else {
        "tablesignature"
    }];
    if locations.figure == CapLoc::Top {
        captions.push("figureheading");
    }

    let mut defaults = vec!["DIV=11".to_string()];
    if meta.get("lang").and_then(|v| v.as_plain_text()).as_deref() != Some("de") {
        defaults.push("numbers=noendperiod".to_string());
    }
    let user_items: Vec<String> = match meta.get("classoption") {
        Some(v) => match v.as_array() {
            Some(items) => items.iter().filter_map(|i| i.as_plain_text()).collect(),
            None => v.as_plain_text().into_iter().collect(),
        },
        None => Vec::new(),
    };
    let user_is_array = meta.get("classoption").is_some_and(|v| v.is_array());
    let mut options: Vec<String> = defaults
        .into_iter()
        .filter(|option| {
            let name = option.split('=').next().unwrap_or(option);
            !(user_is_array
                && user_items
                    .iter()
                    .any(|u| u.starts_with(&format!("{name}="))))
        })
        .collect();
    options.extend(user_items);
    let items = options.into_iter().map(text_value).collect();
    meta.insert_path(&["classoption"], ConfigValue::new_array(items, generated()));

    if class.is_none() {
        meta.insert_path(&["documentclass"], text_value("scrartcl"));
    }
    if meta.get("papersize").is_none() {
        meta.insert_path(&["papersize"], text_value("letter"));
    }
    Some(format!(
        "\\KOMAoption{{captions}}{{{}}}",
        captions.join(",")
    ))
}

/// Keep the last occurrence of each `classoption` name (the part before `=`), in order
/// (`cleanupPandocMetadata`, `pandoc.ts:1456-1491`). Applies only to an array.
pub fn dedupe_classoption(meta: &mut ConfigValue) {
    let Some(items) = meta.get("classoption").and_then(|v| v.as_array()) else {
        return;
    };
    let texts: Vec<String> = items.iter().filter_map(|i| i.as_plain_text()).collect();
    let name = |o: &str| o.split('=').next().unwrap_or(o).to_string();
    let mut seen = std::collections::HashSet::new();
    let mut kept: Vec<String> = texts
        .iter()
        .rev()
        .filter(|o| seen.insert(name(o)))
        .cloned()
        .collect();
    kept.reverse();
    let items = kept.into_iter().map(text_value).collect();
    meta.insert_path(&["classoption"], ConfigValue::new_array(items, generated()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::{Header, Inline, Str};

    fn meta(yaml: &str) -> ConfigValue {
        let parsed = quarto_yaml::parse(yaml).unwrap();
        let mut diagnostics = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
        pampa::pandoc::yaml_to_config_value(
            parsed,
            quarto_config::InterpretationContext::DocumentMetadata,
            &mut diagnostics,
        )
    }

    fn text(m: &ConfigValue, key: &str) -> Option<String> {
        m.get(key).and_then(|v| v.as_plain_text())
    }

    fn class_options(m: &ConfigValue) -> Vec<String> {
        m.get("classoption")
            .and_then(|v| v.as_array())
            .map(|items| items.iter().filter_map(|v| v.as_plain_text()).collect())
            .unwrap_or_default()
    }

    fn header(level: usize) -> Block {
        Block::Header(Box::new(Header {
            level,
            attr: Default::default(),
            content: vec![Inline::Str(Str {
                text: "H".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
            attr_source: Default::default(),
        }))
    }

    // ---- KOMA defaults -----------------------------------------------------------------

    #[test]
    fn defaults_apply_to_a_plain_document() {
        let mut m = meta("title: T\n");
        let include = apply_koma_defaults(&mut m).expect("koma applies");
        assert_eq!(text(&m, "documentclass").as_deref(), Some("scrartcl"));
        assert_eq!(text(&m, "papersize").as_deref(), Some("letter"));
        assert_eq!(class_options(&m), ["DIV=11", "numbers=noendperiod"]);
        assert_eq!(include, "\\KOMAoption{captions}{tableheading}");
    }

    #[test]
    fn german_drops_numbers_noendperiod() {
        let mut m = meta("lang: de\n");
        apply_koma_defaults(&mut m).expect("koma applies");
        assert_eq!(class_options(&m), ["DIV=11"]);
        // Only the exact value `de` does: `de-AT` keeps the default.
        let mut m = meta("lang: de-AT\n");
        apply_koma_defaults(&mut m).expect("koma applies");
        assert_eq!(class_options(&m), ["DIV=11", "numbers=noendperiod"]);
    }

    #[test]
    fn caption_options_follow_the_locations() {
        let mut m = meta("cap-location: bottom\n");
        let include = apply_koma_defaults(&mut m).unwrap();
        assert_eq!(include, "\\KOMAoption{captions}{tablesignature}");
        let mut m = meta("fig-cap-location: top\n");
        let include = apply_koma_defaults(&mut m).unwrap();
        assert_eq!(
            include,
            "\\KOMAoption{captions}{tableheading,figureheading}"
        );
        let mut m = meta("tbl-cap-location: bottom\nfig-cap-location: top\n");
        let include = apply_koma_defaults(&mut m).unwrap();
        assert_eq!(
            include,
            "\\KOMAoption{captions}{tablesignature,figureheading}"
        );
    }

    #[test]
    fn a_custom_template_or_partials_turn_koma_off() {
        for yaml in ["template: my.tex\n", "template-partials:\n  - a.tex\n"] {
            let mut m = meta(yaml);
            assert_eq!(apply_koma_defaults(&mut m), None, "{yaml}");
            assert!(m.get("documentclass").is_none(), "{yaml}");
            assert!(m.get("classoption").is_none(), "{yaml}");
        }
    }

    #[test]
    fn a_foreign_documentclass_turns_koma_off() {
        for class in ["article", "book", "report", "memoir"] {
            let mut m = meta(&format!("documentclass: {class}\n"));
            assert_eq!(apply_koma_defaults(&mut m), None, "{class}");
            assert_eq!(text(&m, "documentclass").as_deref(), Some(class));
            assert!(m.get("papersize").is_none(), "{class}");
        }
    }

    /// D8: `scrbook` is in the opt-out list (Quarto 1 spelled it `srcbook`), so a `scrbook`
    /// document keeps KOMA and now receives the defaults Quarto 1 gave it nothing of.
    #[test]
    fn koma_classes_keep_their_class_and_get_the_defaults() {
        for class in ["scrbook", "scrreprt", "scrreport", "scrartcl", "scrarticle"] {
            let mut m = meta(&format!("documentclass: {class}\n"));
            assert!(apply_koma_defaults(&mut m).is_some(), "{class}");
            assert_eq!(text(&m, "documentclass").as_deref(), Some(class));
            assert_eq!(text(&m, "papersize").as_deref(), Some("letter"));
        }
    }

    #[test]
    fn a_users_papersize_wins() {
        let mut m = meta("papersize: a4\n");
        apply_koma_defaults(&mut m).unwrap();
        assert_eq!(text(&m, "papersize").as_deref(), Some("a4"));
    }

    #[test]
    fn a_classoption_array_drops_defaults_that_set_the_same_key() {
        let mut m = meta("classoption:\n  - DIV=14\n  - oneside\n");
        apply_koma_defaults(&mut m).unwrap();
        assert_eq!(
            class_options(&m),
            ["numbers=noendperiod", "DIV=14", "oneside"]
        );
    }

    /// Quarto 1 filters the defaults only against an array.
    #[test]
    fn a_classoption_string_does_not_suppress_the_defaults() {
        let mut m = meta("classoption: DIV=14\n");
        apply_koma_defaults(&mut m).unwrap();
        assert_eq!(
            class_options(&m),
            ["DIV=11", "numbers=noendperiod", "DIV=14"]
        );
    }

    // ---- classoption de-duplication ------------------------------------------------------

    #[test]
    fn dedupe_keeps_the_last_occurrence_of_each_name() {
        let mut m = meta("classoption:\n  - DIV=11\n  - twocolumn\n  - DIV=14\n  - twocolumn\n");
        dedupe_classoption(&mut m);
        assert_eq!(class_options(&m), ["DIV=14", "twocolumn"]);
    }

    #[test]
    fn dedupe_leaves_a_string_and_a_missing_key_alone() {
        let mut m = meta("classoption: twocolumn\n");
        dedupe_classoption(&mut m);
        assert_eq!(text(&m, "classoption").as_deref(), Some("twocolumn"));
        let mut m = meta("title: T\n");
        dedupe_classoption(&mut m);
        assert!(m.get("classoption").is_none());
    }

    // ---- heading shift -----------------------------------------------------------------

    #[test]
    fn shift_applies_with_no_level_one_and_number_sections_on() {
        let m = meta("number-sections: true\n");
        assert_eq!(heading_shift(&[header(2)], &m), Some(-1));
    }

    #[test]
    fn shift_needs_number_sections() {
        assert_eq!(heading_shift(&[header(2)], &meta("title: T\n")), None);
        assert_eq!(
            heading_shift(&[header(2)], &meta("number-sections: false\n")),
            None
        );
    }

    #[test]
    fn shift_is_off_with_a_level_one_heading() {
        let m = meta("number-sections: true\n");
        assert_eq!(heading_shift(&[header(2), header(1)], &m), None);
    }

    #[test]
    fn shift_is_off_when_the_user_chose_a_level_option() {
        for yaml in [
            "number-sections: true\ntop-level-division: chapter\n",
            "number-sections: true\nshift-heading-level-by: 1\n",
        ] {
            assert_eq!(heading_shift(&[header(2)], &meta(yaml)), None, "{yaml}");
        }
    }

    /// A heading that code output spliced in (`results: asis`) is in the AST, so it counts;
    /// Quarto 1 read the source markdown and missed it.
    #[test]
    fn shift_counts_a_heading_nested_in_the_resolved_ast() {
        use quarto_pandoc_types::Div;
        let nested = Block::Div(Box::new(Div {
            attr: Default::default(),
            content: vec![header(1)],
            source_info: quarto_source_map::SourceInfo::for_test(),
            attr_source: Default::default(),
        }));
        let m = meta("number-sections: true\n");
        assert_eq!(heading_shift(&[header(2), nested], &m), None);
    }

    /// The shift is decided on the user's `number-sections`, before the `scrbook` rule runs.
    #[test]
    fn scrbook_does_not_cause_a_shift_and_then_forces_numbering() {
        let mut m = meta("documentclass: scrbook\n");
        assert_eq!(heading_shift(&[header(2)], &m), None);
        force_scrbook_numbering(&mut m);
        assert_eq!(
            m.get("number-sections").and_then(|v| v.as_bool()),
            Some(true)
        );
    }

    // ---- scrbook -------------------------------------------------------------------------

    #[test]
    fn scrbook_numbering_respects_an_explicit_false() {
        let mut m = meta("documentclass: scrbook\nnumber-sections: false\n");
        force_scrbook_numbering(&mut m);
        assert_eq!(
            m.get("number-sections").and_then(|v| v.as_bool()),
            Some(false)
        );
    }

    #[test]
    fn scrbook_numbering_only_for_scrbook() {
        let mut m = meta("documentclass: scrartcl\n");
        force_scrbook_numbering(&mut m);
        assert!(m.get("number-sections").is_none());
    }
}
