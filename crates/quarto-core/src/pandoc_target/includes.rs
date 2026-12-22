//! Include folding shared by the pandoc-hybrid targets that print `header-includes`,
//! `include-before` and `include-after` from the template (the TeX family and Typst).
//!
//! `IncludeResolveStage` resolves `include-in-header` / `include-before-body` /
//! `include-after-body` into `rendered.includes.*` for every format; these helpers put that
//! content back where the writer's template reads it.

use quarto_pandoc_types::{Block, ConfigValue, RawBlock};
use quarto_source_map::{By, SourceInfo};

fn generated() -> SourceInfo {
    SourceInfo::generated(By::unknown())
}

/// Put every header include in the metadata's `header-includes`, in this order: the format's
/// defaults, the engine's, then the document's own (`rendered.includes.header`, which
/// `IncludeResolveStage` built from `include-in-header` and `header-includes`).
///
/// They travel as metadata and not as an `--include-in-header` file because Pandoc drops the
/// metadata `header-includes` when that option is given, and the Lua filters append the preamble
/// code of callouts, floats and margins to that metadata key (`ensureIncludes`): a file would
/// delete all of it. The authored `header-includes` value is replaced by the folded list, so it
/// prints once. `raw_format` is the raw block format the writer keeps: `latex` for the LaTeX and
/// beamer writers, `context` for ConTeXt (whose writer drops `{=latex}` blocks).
pub(super) fn fold_header_includes(
    meta: &mut ConfigValue,
    defaults: Vec<String>,
    engine_includes: &[String],
    raw_format: &str,
) {
    let mut texts = defaults;
    texts.extend(engine_includes.iter().cloned());
    if let Some(items) = meta
        .get_path(&["rendered", "includes", "header"])
        .and_then(|v| v.as_array())
    {
        texts.extend(items.iter().filter_map(|v| v.as_plain_text()));
    }
    texts.retain(|t| !t.trim().is_empty());
    meta.remove("header-includes");
    if texts.is_empty() {
        return;
    }
    let items = texts
        .into_iter()
        .map(|text| {
            ConfigValue::new_blocks(
                vec![Block::RawBlock(Box::new(RawBlock {
                    format: raw_format.to_string(),
                    text,
                    source_info: generated(),
                }))],
                generated(),
            )
        })
        .collect();
    meta.insert_path(
        &["header-includes"],
        ConfigValue::new_array(items, generated()),
    );
}

/// Put the body includes in the metadata's `include-before` and `include-after`, which Pandoc's
/// LaTeX, beamer and ConTeXt templates print after the title block and before `\end{document}`.
///
/// The text comes from `rendered.includes.{before-body,after-body}`, where `IncludeResolveStage`
/// already read each file (or took each `text:`), so it is content and not a path: nothing is
/// resolved here. The engine's includes go first, then the document's. The authored
/// `include-before` and `include-after` values are replaced by the folded list (the inline fold
/// stage already moved them into the slots), so they print once. Pandoc drops the template
/// variables for `--include-before-body` the same way it drops `--include-in-header`, so these
/// travel as metadata raw blocks, like [`fold_header_includes`].
pub(super) fn fold_body_includes(
    meta: &mut ConfigValue,
    engine_before: &[String],
    engine_after: &[String],
    raw_format: &str,
) {
    for (key, slot, engine) in [
        ("include-before", "before-body", engine_before),
        ("include-after", "after-body", engine_after),
    ] {
        let mut texts: Vec<String> = engine.to_vec();
        if let Some(items) = meta
            .get_path(&["rendered", "includes", slot])
            .and_then(|v| v.as_array())
        {
            texts.extend(items.iter().filter_map(|v| v.as_plain_text()));
        }
        texts.retain(|t| !t.trim().is_empty());
        meta.remove(key);
        if texts.is_empty() {
            continue;
        }
        let items = texts
            .into_iter()
            .map(|text| {
                ConfigValue::new_blocks(
                    vec![Block::RawBlock(Box::new(RawBlock {
                        format: raw_format.to_string(),
                        text,
                        source_info: generated(),
                    }))],
                    generated(),
                )
            })
            .collect();
        meta.insert_path(&[key], ConfigValue::new_array(items, generated()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_from_yaml(yaml: &str) -> ConfigValue {
        let parsed = quarto_yaml::parse(yaml).unwrap();
        let mut diagnostics = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
        pampa::pandoc::yaml_to_config_value(
            parsed,
            quarto_config::InterpretationContext::DocumentMetadata,
            &mut diagnostics,
        )
    }

    fn raw_texts(meta: &ConfigValue, key: &str) -> Vec<String> {
        meta.get(key)
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| match &v.value {
                        quarto_pandoc_types::ConfigValueKind::PandocBlocks(blocks) => {
                            match blocks.first() {
                                Some(Block::RawBlock(raw)) => Some(raw.text.clone()),
                                _ => None,
                            }
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Plan 3.4: the resolved before-body and after-body slots reach the Pandoc `include-before`
    /// and `include-after` variables, verbatim and in order, with the engine's first.
    #[test]
    fn body_includes_fold_into_include_before_and_after() {
        let mut meta = meta_from_yaml(
            "title: T\ninclude-before: authored\ninclude-after: authored\nrendered:\n  includes:\n    before-body:\n      - !str |\n        \\BEFORE_ONE 50% done\n      - !str |\n        \\BEFORE_TWO\n    after-body:\n      - !str |\n        \\AFTER_ONE\n",
        );
        fold_body_includes(
            &mut meta,
            &["\\ENGINE_BEFORE".to_string()],
            &["\\ENGINE_AFTER".to_string()],
            "latex",
        );
        let before = raw_texts(&meta, "include-before");
        assert_eq!(before.len(), 3, "{before:?}");
        assert_eq!(before[0], "\\ENGINE_BEFORE");
        assert!(before[1].contains("\\BEFORE_ONE 50% done"), "{before:?}");
        assert!(before[2].contains("\\BEFORE_TWO"), "{before:?}");
        let after = raw_texts(&meta, "include-after");
        assert_eq!(after.len(), 2, "{after:?}");
        assert_eq!(after[0], "\\ENGINE_AFTER");
        assert!(after[1].contains("\\AFTER_ONE"), "{after:?}");
    }

    /// The authored `include-before` / `include-after` values are replaced, so nothing prints
    /// twice, and with no includes the keys are gone.
    #[test]
    fn body_includes_replace_the_authored_keys() {
        let mut meta = meta_from_yaml("include-before: authored\ninclude-after: authored\n");
        fold_body_includes(&mut meta, &[], &[], "latex");
        assert!(meta.get("include-before").is_none());
        assert!(meta.get("include-after").is_none());
    }
}
