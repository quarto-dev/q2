//! `pdf-standard` for the TeX target (plan 3.6): Quarto 1's `normalizePdfStandardForLatex`
//! (`format-pdf.ts:1287-1389` at v1.11.6) and its wiring (`format-pdf.ts:328-356`).
//!
//! The merged `pdf-standard` value (or, when it is absent, the `QUARTO_PDF_STANDARD`
//! environment variable) becomes the `pdfstandard` template variable, a map with `standards`,
//! `version` and `tagging`, which the vendored `document-metadata.latex` turns into a
//! `\DocumentMetadata{...}` block. The subset LaTeX actually supports is recorded in
//! `pdf-standard-applied`. The typst path reads only the merged metadata and is not changed.

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::ConfigValue;
use quarto_source_map::{By, SourceInfo};

/// The result of normalizing a `pdf-standard` list for LaTeX.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Normalized {
    /// The PDF version: the first one set, explicit or inferred from an earlier standard.
    pub version: Option<String>,
    /// The supported standards, lowercased, without a `pdf/` or `pdf-` prefix.
    pub standards: Vec<String>,
    /// Whether a listed standard requires tagged PDF.
    pub needs_tagging: bool,
    /// Entries LaTeX does not support, as written (after numeric rendering).
    pub rejected: Vec<String>,
}

/// PDF standards LaTeX's `\DocumentMetadata` supports (`kLatexSupportedStandards`). PDF/A-1a is
/// not supported, only a-1b, and only ua-2 of the PDF/UA standards.
const SUPPORTED: &[&str] = &[
    "a-1b", "a-2a", "a-2b", "a-2u", "a-3a", "a-3b", "a-3u", "a-4", "a-4e", "a-4f", "x-4", "x-4p",
    "x-5g", "x-5n", "x-5pg", "x-6", "x-6n", "x-6p", "ua-2",
];

/// Standards that require tagged PDF (`kTaggingRequiredStandards`). Quarto 1's set also lists
/// `ua-1`, which is never supported (so never reaches this check); it is omitted here.
const TAGGING_REQUIRED: &[&str] = &["a-2a", "a-3a", "ua-2"];

/// The PDF version a standard needs when none is set (`kStandardRequiredVersion`). The other
/// supported standards work with PDF 2.0, the default of `\DocumentMetadata`.
fn required_version(standard: &str) -> Option<&'static str> {
    match standard {
        "a-1b" => Some("1.4"),
        "a-2a" | "a-2b" | "a-2u" | "a-3a" | "a-3b" | "a-3u" => Some("1.7"),
        _ => None,
    }
}

/// `kVersionPattern`: `1.4` to `1.7`, or `2.0`.
fn is_version(s: &str) -> bool {
    matches!(s, "1.4" | "1.5" | "1.6" | "1.7" | "2.0")
}

/// Normalize the entries (already rendered as strings) of a `pdf-standard` list.
pub fn normalize(raw: &[String]) -> Normalized {
    let mut out = Normalized::default();
    for entry in raw {
        let lower = entry.to_lowercase();
        let rest = lower.strip_prefix("pdf").unwrap_or(&lower);
        let normalized = if rest.len() != lower.len() {
            rest.strip_prefix(['/', '-']).unwrap_or(rest)
        } else {
            rest
        };
        if is_version(normalized) {
            if out.version.is_none() {
                out.version = Some(normalized.to_string());
            }
        } else if SUPPORTED.contains(&normalized) {
            out.standards.push(normalized.to_string());
            if TAGGING_REQUIRED.contains(&normalized) {
                out.needs_tagging = true;
            }
            if out.version.is_none() {
                out.version = required_version(normalized).map(str::to_string);
            }
        } else {
            out.rejected.push(entry.clone());
        }
    }
    out
}

/// One entry as Quarto 1 renders it: a YAML integer `2` is `"2.0"` and a float keeps its
/// shortest spelling (`1.4`); a string is used as written; anything else is skipped.
fn entry_text(value: &ConfigValue) -> Option<String> {
    use quarto_pandoc_types::ConfigValueKind;
    use yaml_rust2::Yaml;
    match &value.value {
        ConfigValueKind::Scalar {
            yaml: Yaml::Integer(i),
            ..
        } => Some(format!("{i}.0")),
        ConfigValueKind::Scalar {
            yaml: Yaml::Real(r),
            ..
        } => {
            let f: f64 = r.parse().ok()?;
            Some(if f.fract() == 0.0 {
                format!("{f:.1}")
            } else {
                f.to_string()
            })
        }
        _ => value.as_plain_text(),
    }
}

/// The raw `pdf-standard` entries: the merged metadata value when the key is set, else the
/// comma-separated `QUARTO_PDF_STANDARD` value (`env`), else nothing.
pub fn raw_entries(meta: &ConfigValue, env: Option<&str>) -> Vec<String> {
    if let Some(value) = meta.get("pdf-standard").filter(|v| !v.is_null()) {
        return match value.as_array() {
            Some(items) => items.iter().filter_map(entry_text).collect(),
            None => entry_text(value).into_iter().collect(),
        };
    }
    env.map(|v| {
        v.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    })
    .unwrap_or_default()
}

fn generated() -> SourceInfo {
    SourceInfo::generated(By::unknown())
}

fn string_array(items: &[String]) -> ConfigValue {
    ConfigValue::new_array(
        items
            .iter()
            .map(|s| ConfigValue::new_string(s.clone(), generated()))
            .collect(),
        generated(),
    )
}

/// Normalize `pdf-standard` and write `pdfstandard` (and `pdf-standard-applied`) into `meta`.
/// Returns the warning for entries LaTeX does not support.
pub fn apply(meta: &mut ConfigValue, env: Option<&str>) -> Vec<DiagnosticMessage> {
    let raw = raw_entries(meta, env);
    if raw.is_empty() {
        return Vec::new();
    }
    let n = normalize(&raw);
    // The map exists only when there are standards or a version (`format-pdf.ts:336`).
    if !n.standards.is_empty() || n.version.is_some() {
        if !n.standards.is_empty() {
            meta.insert_path(&["pdfstandard", "standards"], string_array(&n.standards));
        }
        if let Some(version) = &n.version {
            meta.insert_path(
                &["pdfstandard", "version"],
                ConfigValue::new_string(version.clone(), generated()),
            );
        }
        if n.needs_tagging {
            meta.insert_path(
                &["pdfstandard", "tagging"],
                ConfigValue::new_bool(true, generated()),
            );
        }
    }
    if !n.standards.is_empty() {
        meta.insert_path(&["pdf-standard-applied"], string_array(&n.standards));
    }
    if n.rejected.is_empty() {
        return Vec::new();
    }
    // One diagnostic per rejected standard, in the user's spelling, worded as Quarto 1 does.
    n.rejected
        .iter()
        .map(|s| {
            DiagnosticMessageBuilder::warning(format!(
                "PDF standard '{s}' is not supported by LaTeX and will be ignored"
            ))
            .build()
        })
        .collect()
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

    fn strs(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn norm(items: &[&str]) -> Normalized {
        normalize(&strs(items))
    }

    #[test]
    fn lowercases_and_strips_the_pdf_prefix() {
        for (raw, want) in [
            ("PDF/A-2b", "a-2b"),
            ("pdf-a-2b", "a-2b"),
            ("PDFa-2b", "a-2b"),
            ("A-2B", "a-2b"),
            ("a-2b", "a-2b"),
        ] {
            assert_eq!(norm(&[raw]).standards, strs(&[want]), "{raw}");
        }
    }

    #[test]
    fn explicit_versions_match_the_version_pattern() {
        for v in ["1.4", "1.5", "1.6", "1.7", "2.0"] {
            let n = norm(&[v]);
            assert_eq!(n.version.as_deref(), Some(v), "{v}");
            assert!(n.standards.is_empty(), "{v}");
            assert!(n.rejected.is_empty(), "{v}");
        }
        for v in ["1.3", "1.8", "2", "3.0", "1.40"] {
            let n = norm(&[v]);
            assert_eq!(n.version, None, "{v}");
            assert_eq!(n.rejected, strs(&[v]), "{v}");
        }
    }

    #[test]
    fn the_first_version_wins_whether_explicit_or_inferred() {
        // `format-pdf.ts:1357-1385`
        assert_eq!(norm(&["a-2b", "1.4"]).version.as_deref(), Some("1.7"));
        assert_eq!(norm(&["1.4", "a-2b"]).version.as_deref(), Some("1.4"));
        assert_eq!(norm(&["1.5", "2.0"]).version.as_deref(), Some("1.5"));
        assert_eq!(norm(&["a-1b", "a-2b"]).version.as_deref(), Some("1.4"));
    }

    #[test]
    fn the_supported_set_is_exactly_quarto_ones() {
        let supported = [
            "a-1b", "a-2a", "a-2b", "a-2u", "a-3a", "a-3b", "a-3u", "a-4", "a-4e", "a-4f", "x-4",
            "x-4p", "x-5g", "x-5n", "x-5pg", "x-6", "x-6n", "x-6p", "ua-2",
        ];
        for s in supported {
            let n = norm(&[s]);
            assert_eq!(n.standards, strs(&[s]), "{s}");
            assert!(n.rejected.is_empty(), "{s}");
        }
        // LaTeX does not support PDF/A-1a, and `ua-1` is never supported.
        for s in ["a-1a", "ua-1", "a-5", "x-1a", "nonsense"] {
            let n = norm(&[s]);
            assert!(n.standards.is_empty(), "{s}");
            assert_eq!(n.rejected, strs(&[s]), "{s}");
        }
    }

    #[test]
    fn the_version_is_inferred_from_the_standard() {
        let version = |s: &str| norm(&[s]).version;
        assert_eq!(version("a-1b").as_deref(), Some("1.4"));
        for s in ["a-2a", "a-2b", "a-2u", "a-3a", "a-3b", "a-3u"] {
            assert_eq!(version(s).as_deref(), Some("1.7"), "{s}");
        }
        // The others leave PDF 2.0, the default.
        for s in ["a-4", "a-4e", "a-4f", "x-4", "x-6p", "ua-2"] {
            assert_eq!(version(s), None, "{s}");
        }
    }

    #[test]
    fn tagging_is_needed_for_a_2a_a_3a_and_ua_2() {
        for s in ["a-2a", "a-3a", "ua-2"] {
            assert!(norm(&[s]).needs_tagging, "{s}");
        }
        for s in ["a-1b", "a-2b", "a-2u", "a-3b", "a-4", "x-4"] {
            assert!(!norm(&[s]).needs_tagging, "{s}");
        }
        // `ua-1` is in Quarto 1's tagging set but is never supported, so it never takes effect.
        assert!(!norm(&["ua-1"]).needs_tagging);
        assert!(norm(&["a-2b", "ua-2"]).needs_tagging);
    }

    #[test]
    fn an_unsupported_standard_is_dropped_and_reported() {
        let n = norm(&["a-2b", "bogus", "a-1a"]);
        assert_eq!(n.standards, strs(&["a-2b"]));
        assert_eq!(n.rejected, strs(&["bogus", "a-1a"]));
    }

    #[test]
    fn yaml_numbers_become_versions() {
        // `2` is the integer 2 in YAML: "2.0". `1.4` stays "1.4". A string "2" is not a version.
        let meta = meta_from_yaml("pdf-standard: [2, 1.4, 1.7]\n");
        assert_eq!(raw_entries(&meta, None), strs(&["2.0", "1.4", "1.7"]));
        let meta = meta_from_yaml("pdf-standard: 2.0\n");
        assert_eq!(raw_entries(&meta, None), strs(&["2.0"]));
        let meta = meta_from_yaml("pdf-standard: \"2\"\n");
        assert_eq!(raw_entries(&meta, None), strs(&["2"]));
    }

    #[test]
    fn a_scalar_and_a_list_are_both_accepted() {
        let meta = meta_from_yaml("pdf-standard: a-2b\n");
        assert_eq!(raw_entries(&meta, None), strs(&["a-2b"]));
        let meta = meta_from_yaml("pdf-standard: [a-2b, ua-2]\n");
        assert_eq!(raw_entries(&meta, None), strs(&["a-2b", "ua-2"]));
    }

    #[test]
    fn merged_metadata_wins_over_the_environment() {
        let meta = meta_from_yaml("pdf-standard: a-2b\n");
        assert_eq!(raw_entries(&meta, Some("ua-2")), strs(&["a-2b"]));
        // An explicitly empty list is still the metadata's value (Quarto 1's `??`).
        let meta = meta_from_yaml("pdf-standard: []\n");
        assert!(raw_entries(&meta, Some("ua-2")).is_empty());
    }

    #[test]
    fn the_environment_applies_alone_as_a_trimmed_comma_list() {
        let meta = meta_from_yaml("title: T\n");
        assert_eq!(
            raw_entries(&meta, Some(" a-2b , ua-2,, ")),
            strs(&["a-2b", "ua-2"])
        );
        assert!(raw_entries(&meta, None).is_empty());
        assert!(raw_entries(&meta, Some("")).is_empty());
    }

    fn list(meta: &ConfigValue, path: &[&str]) -> Vec<String> {
        meta.get_path(path)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_plain_text()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn apply_writes_the_variable_map_and_the_applied_subset() {
        let mut meta = meta_from_yaml("pdf-standard: [PDF/A-2a, ua-2, bogus]\n");
        let warnings = apply(&mut meta, None);
        assert_eq!(list(&meta, &["pdfstandard", "standards"]), ["a-2a", "ua-2"]);
        assert_eq!(
            meta.get_path(&["pdfstandard", "version"])
                .and_then(|v| v.as_plain_text())
                .as_deref(),
            Some("1.7")
        );
        assert_eq!(
            meta.get_path(&["pdfstandard", "tagging"])
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        // Only the supported subset is recorded, not the original list.
        assert_eq!(list(&meta, &["pdf-standard-applied"]), ["a-2a", "ua-2"]);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn apply_omits_unneeded_keys() {
        let mut meta = meta_from_yaml("pdf-standard: a-4\n");
        assert!(apply(&mut meta, None).is_empty());
        assert_eq!(list(&meta, &["pdfstandard", "standards"]), ["a-4"]);
        assert!(meta.get_path(&["pdfstandard", "version"]).is_none());
        assert!(meta.get_path(&["pdfstandard", "tagging"]).is_none());
    }

    /// A version alone is a map too (`standards.length > 0 || version`), but it is not
    /// recorded as applied (`format-pdf.ts:336-356`).
    #[test]
    fn a_version_alone_sets_the_map_but_not_the_applied_list() {
        let mut meta = meta_from_yaml("pdf-standard: 1.5\n");
        apply(&mut meta, None);
        assert_eq!(
            meta.get_path(&["pdfstandard", "version"])
                .and_then(|v| v.as_plain_text())
                .as_deref(),
            Some("1.5")
        );
        assert!(meta.get_path(&["pdfstandard", "standards"]).is_none());
        assert!(meta.get("pdf-standard-applied").is_none());
    }

    #[test]
    fn apply_sets_nothing_without_a_usable_standard() {
        for yaml in ["title: T\n", "pdf-standard: bogus\n", "pdf-standard: []\n"] {
            let mut meta = meta_from_yaml(yaml);
            apply(&mut meta, None);
            assert!(meta.get("pdfstandard").is_none(), "{yaml}");
            assert!(meta.get("pdf-standard-applied").is_none(), "{yaml}");
        }
    }

    #[test]
    fn the_warning_is_one_diagnostic_per_unsupported_standard() {
        let mut meta = meta_from_yaml("pdf-standard: [a-2b, a-1a, bogus]\n");
        let warnings = apply(&mut meta, None);
        let titles: Vec<&str> = warnings.iter().map(|w| w.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "PDF standard 'a-1a' is not supported by LaTeX and will be ignored",
                "PDF standard 'bogus' is not supported by LaTeX and will be ignored",
            ]
        );
        assert!(
            warnings.iter().all(|w| w.code.is_none()),
            "uncoded warnings, like typst's"
        );
    }

    #[test]
    fn the_environment_variable_reaches_the_variable_map() {
        let mut meta = meta_from_yaml("title: T\n");
        apply(&mut meta, Some("a-2b"));
        assert_eq!(list(&meta, &["pdfstandard", "standards"]), ["a-2b"]);
        assert_eq!(list(&meta, &["pdf-standard-applied"]), ["a-2b"]);
    }
}
