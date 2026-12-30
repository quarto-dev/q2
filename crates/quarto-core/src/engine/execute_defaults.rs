/*
 * engine/execute_defaults.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The default values of the execute options.
 */

//! The default values of the execute options, for every target.
//!
//! knitr's `ExecuteConfig` and `QUARTO_EXECUTE_INFO` are native-only, but Lua
//! filters read the same defaults from `doc.meta.execute` in the browser too
//! (GH #1742), so the values live here.

use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
use quarto_source_map::{By, SourceInfo};
use yaml_rust2::Yaml;

/// Q1's base execute-visibility defaults (`format/formats-shared.ts`),
/// filled in for keys the document did not set (as the Node host's
/// `applyExecuteDefaults` does).
pub(crate) const EXECUTE_VISIBILITY_DEFAULTS: [(&str, bool); 6] = [
    ("eval", true),
    ("echo", true),
    ("output", true),
    ("warning", true),
    ("include", true),
    ("error", false),
];

/// Default figure size in inches.
pub(crate) const DEFAULT_FIG_WIDTH: u32 = 7;
pub(crate) const DEFAULT_FIG_HEIGHT: u32 = 5;
pub(crate) const DEFAULT_FIG_DPI: u32 = 96;
pub(crate) const DEFAULT_DF_PRINT: &str = "default";

/// The default figure format for a pandoc writer.
pub(crate) fn default_fig_format(writer: &str) -> &'static str {
    if writer == "typst" { "svg" } else { "png" }
}

/// Fill the options `meta.execute` leaves unset with their resolved defaults:
/// first `format_defaults`, then the values every format shares.
///
/// The document's own values stay as they are. An option without a fixed
/// default (`cache`, `freeze`, `fig-asp`, `enabled`, …) stays absent; what it
/// means is up to the reader (decided on GH #1742).
///
/// `execute: false` becomes `{enabled: false}` plus the defaults, as in Q1's
/// `metadataAsFormat`. Any other non-map value is left alone.
pub(crate) fn fill_execute_defaults(
    meta: &mut ConfigValue,
    writer: &str,
    format_defaults: Vec<(&'static str, Yaml)>,
) {
    let mut execute = match meta.get("execute") {
        Some(value) if value.is_map() => value.clone(),
        Some(value) if value.as_bool().is_some() => ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "enabled".to_string(),
                key_source: value.source_info.clone(),
                value: value.clone(),
            }],
            value.source_info.clone(),
        ),
        Some(value) if !value.is_null() => return,
        _ => ConfigValue::new_map(vec![], generated()),
    };

    for (key, value) in format_defaults {
        // Engines read an explicit null as "not the format's default"
        // (`merge_execute_scope`), so only an absent key gets it.
        if !execute.contains_key(key) {
            execute.insert_path(
                &[key],
                ConfigValue::new_scalar(integral(value), generated()),
            );
        }
    }

    let shared = EXECUTE_VISIBILITY_DEFAULTS
        .into_iter()
        .map(|(key, value)| (key, Yaml::Boolean(value)))
        .chain([
            ("fig-width", Yaml::Integer(DEFAULT_FIG_WIDTH.into())),
            ("fig-height", Yaml::Integer(DEFAULT_FIG_HEIGHT.into())),
            ("fig-dpi", Yaml::Integer(DEFAULT_FIG_DPI.into())),
            (
                "fig-format",
                Yaml::String(default_fig_format(writer).to_string()),
            ),
            ("df-print", Yaml::String(DEFAULT_DF_PRINT.to_string())),
            ("keep-md", Yaml::Boolean(false)),
        ]);
    for (key, value) in shared {
        if execute.get(key).is_none_or(ConfigValue::is_null) {
            execute.insert_path(&[key], ConfigValue::new_scalar(value, generated()));
        }
    }

    meta.insert_path(&["execute"], execute);
}

fn generated() -> SourceInfo {
    SourceInfo::generated(By::programmatic_config())
}

/// A whole-number real as an integer, so that Lua prints `5`, not `5.0`.
fn integral(value: Yaml) -> Yaml {
    match &value {
        Yaml::Real(text) => text.parse::<i64>().map_or(value, Yaml::Integer),
        _ => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(yaml: &str, format_defaults: Vec<(&'static str, Yaml)>) -> ConfigValue {
        let parsed = quarto_yaml::parse(yaml).expect("test YAML parses");
        let (mut meta, _) = crate::cell_options::options_to_config(parsed);
        fill_execute_defaults(&mut meta, "html", format_defaults);
        meta.get("execute").expect("execute is present").clone()
    }

    #[test]
    fn a_boolean_execute_becomes_enabled() {
        let execute = filled("execute: false", vec![]);
        assert_eq!(execute.get("enabled").unwrap().as_bool(), Some(false));
        assert_eq!(execute.get("echo").unwrap().as_bool(), Some(true));
    }

    #[test]
    fn a_null_option_gets_the_shared_default() {
        let execute = filled(
            "execute:\n  echo: null",
            vec![
                ("echo", Yaml::Boolean(false)),
                ("warning", Yaml::Boolean(false)),
            ],
        );
        assert_eq!(execute.get("echo").unwrap().as_bool(), Some(true));
        assert_eq!(execute.get("warning").unwrap().as_bool(), Some(false));
    }

    #[test]
    fn whole_number_format_defaults_are_integers() {
        let execute = filled(
            "title: x",
            vec![
                ("fig-width", Yaml::Real("11".to_string())),
                ("fig-height", Yaml::Real("5.5".to_string())),
            ],
        );
        assert_eq!(execute.get("fig-width").unwrap().as_int(), Some(11));
        assert_eq!(
            execute.get("fig-height").unwrap().as_yaml(),
            Some(&Yaml::Real("5.5".to_string()))
        );
    }

    #[test]
    fn an_execute_value_of_another_type_is_left_alone() {
        let execute = filled("execute: [1]", vec![]);
        assert!(execute.is_array());
    }
}
