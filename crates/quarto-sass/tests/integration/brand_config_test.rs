//! Tests for `_brand.yml` integration into `ThemeSpec` and
//! `ThemeConfig`. Phase 5 of the brand-yml plan.

use std::path::PathBuf;

use quarto_pandoc_types::{ConfigMapEntry, ConfigValue, ConfigValueKind, MergeOp};
use quarto_sass::{ThemeConfig, ThemeSpec};
use quarto_source_map::SourceInfo;
use yaml_rust2::Yaml;

// ── ThemeSpec ───────────────────────────────────────────────────────

#[test]
fn theme_spec_parses_brand_token() {
    let spec = ThemeSpec::parse("brand").expect("parse brand");
    assert!(spec.is_brand(), "spec = {spec:?}");
}

#[test]
fn theme_spec_brand_scss_still_parses_as_custom_path() {
    // A file named `brand.scss` should be treated as a custom path,
    // not as the brand marker. The extension takes precedence.
    let spec = ThemeSpec::parse("brand.scss").expect("parse");
    assert!(spec.is_custom());
    assert!(!spec.is_brand());
}

#[test]
fn theme_spec_brand_is_neither_builtin_nor_custom() {
    let spec = ThemeSpec::parse("brand").expect("parse brand");
    assert!(!spec.is_builtin());
    assert!(!spec.is_custom());
    assert!(spec.is_brand());
}

// ── ThemeConfig with bare `brand:` key (no theme array) ─────────────

fn flattened_config(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
    let map_entries = entries
        .into_iter()
        .map(|(k, v)| ConfigMapEntry {
            key: k.to_string(),
            key_source: SourceInfo::for_test(),
            value: v,
        })
        .collect();
    ConfigValue {
        value: ConfigValueKind::Map(map_entries),
        source_info: SourceInfo::for_test(),
        merge_op: MergeOp::Concat,
    }
}

fn scalar_string(s: &str) -> ConfigValue {
    ConfigValue {
        value: ConfigValueKind::scalar(Yaml::String(s.to_string())),
        source_info: SourceInfo::for_test(),
        merge_op: MergeOp::Concat,
    }
}

fn array_strings(items: &[&str]) -> ConfigValue {
    ConfigValue {
        value: ConfigValueKind::Array(items.iter().map(|s| scalar_string(s)).collect()),
        source_info: SourceInfo::for_test(),
        merge_op: MergeOp::Concat,
    }
}

#[test]
fn brand_key_as_string_path_produces_brand_ref() {
    let config = flattened_config(vec![("brand", scalar_string("_brand.yml"))]);
    let theme_config = ThemeConfig::from_config_value(&config).expect("from_config_value");
    let brand_ref = theme_config
        .brand_ref
        .as_ref()
        .expect("brand_ref should be Some");
    match brand_ref {
        quarto_brand::BrandRef::Path(p) => assert_eq!(p, &PathBuf::from("_brand.yml")),
        _ => panic!("expected Path variant"),
    }
}

#[test]
fn brand_key_alone_auto_injects_brand_into_theme_list() {
    let config = flattened_config(vec![("brand", scalar_string("_brand.yml"))]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    // The brand goes on top of the default theme.
    assert_eq!(
        theme_config.themes,
        [
            ThemeSpec::BuiltIn(quarto_sass::DEFAULT_THEME),
            ThemeSpec::Brand
        ]
    );
}

#[test]
fn brand_token_in_theme_array_with_brand_key() {
    let config = flattened_config(vec![
        ("theme", array_strings(&["cosmo", "brand", "custom.scss"])),
        ("brand", scalar_string("_brand.yml")),
    ]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    assert_eq!(theme_config.themes.len(), 3);
    assert!(theme_config.themes[0].is_builtin());
    assert!(theme_config.themes[1].is_brand());
    assert!(theme_config.themes[2].is_custom());
    assert!(theme_config.brand_ref.is_some());
}

#[test]
fn brand_token_in_theme_array_without_brand_key_errors() {
    // `theme: [..., brand, ...]` but no `brand:` configured — the user
    // named a thing that doesn't exist.
    let config = flattened_config(vec![("theme", array_strings(&["cosmo", "brand"]))]);
    let err = ThemeConfig::from_config_value(&config).expect_err("should error");
    let msg = err.to_string();
    assert!(
        msg.to_lowercase().contains("brand"),
        "error should mention brand: {msg}"
    );
}

#[test]
fn brand_key_with_existing_brand_token_no_double_inject() {
    let config = flattened_config(vec![
        ("theme", array_strings(&["brand"])),
        ("brand", scalar_string("_brand.yml")),
    ]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    assert_eq!(theme_config.themes.len(), 1);
    assert!(theme_config.themes[0].is_brand());
}

// ── inline brand block ──────────────────────────────────────────────

#[test]
fn brand_key_as_inline_map_produces_inline_ref() {
    use yaml_rust2::Yaml;
    let mut color_map = yaml_rust2::yaml::Hash::new();
    color_map.insert(Yaml::String("primary".into()), Yaml::String("#abc".into()));
    let mut brand_map = yaml_rust2::yaml::Hash::new();
    brand_map.insert(Yaml::String("color".into()), Yaml::Hash(color_map));

    let brand_value = ConfigValue {
        value: ConfigValueKind::scalar(Yaml::Hash(brand_map)),
        source_info: SourceInfo::for_test(),
        merge_op: MergeOp::Concat,
    };

    let config = flattened_config(vec![("brand", brand_value)]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    let brand_ref = theme_config
        .brand_ref
        .as_ref()
        .expect("brand_ref should be Some");
    assert!(matches!(brand_ref, quarto_brand::BrandRef::Inline(_)));
}

// ── ThemeConfig::resolve ────────────────────────────────────────────

#[test]
fn resolve_no_brand_produces_resolved_with_brand_none() {
    let config = flattened_config(vec![("theme", scalar_string("cosmo"))]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    let resolved = theme_config
        .resolve_variants(
            &quarto_system_runtime::NativeRuntime::new(),
            &quarto_sass::brand_base_dir(std::path::Path::new("/tmp")),
        )
        .expect("resolve");
    assert!(resolved.light_brand.is_none());
    assert_eq!(resolved.config.themes.len(), 1);
}

#[test]
fn resolve_inline_brand_parses_typed_brand() {
    use yaml_rust2::Yaml;
    let mut color_map = yaml_rust2::yaml::Hash::new();
    color_map.insert(Yaml::String("primary".into()), Yaml::String("#abc".into()));
    let mut brand_map = yaml_rust2::yaml::Hash::new();
    brand_map.insert(Yaml::String("color".into()), Yaml::Hash(color_map));

    let brand_value = ConfigValue {
        value: ConfigValueKind::scalar(Yaml::Hash(brand_map)),
        source_info: SourceInfo::for_test(),
        merge_op: MergeOp::Concat,
    };

    let config = flattened_config(vec![("brand", brand_value)]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    let resolved = theme_config
        .resolve_variants(
            &quarto_system_runtime::NativeRuntime::new(),
            &quarto_sass::brand_base_dir(std::path::Path::new("/tmp")),
        )
        .expect("resolve");
    let brand = resolved.light_brand.expect("resolved brand").brand;
    let color = brand.color.expect("color");
    assert_eq!(color.primary.as_deref(), Some("#abc"));
}

#[test]
fn resolve_path_brand_reads_from_runtime() {
    // Write a brand fixture to a tempdir and resolve against it.
    let dir = tempfile::tempdir().expect("tempdir");
    let brand_path = dir.path().join("_brand.yml");
    std::fs::write(&brand_path, "color:\n  primary: \"#def\"\n").unwrap();

    let config = flattened_config(vec![("brand", scalar_string("_brand.yml"))]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    let resolved = theme_config
        .resolve_variants(
            &quarto_system_runtime::NativeRuntime::new(),
            &quarto_sass::brand_base_dir(dir.path()),
        )
        .expect("resolve");
    let brand = resolved.light_brand.expect("brand").brand;
    let color = brand.color.expect("color");
    assert_eq!(color.primary.as_deref(), Some("#def"));
}

// ── font weight validation + location (bd-5fseopxy) ─────────────────
//
// An invalid weight in a brand is a hard error carrying a source span
// that points at the offending YAML scalar: into `_brand.yml` for the
// path form (quarto-yaml re-parse keyed by `file_id_for_filename`),
// into the declaring config for the inline form (the `ConfigValue`
// node's own `source_info`).

#[test]
fn brand_file_invalid_weight_fails_resolution_with_span_into_brand_file() {
    let temp = tempfile::TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let contents = "typography:\n\
                    \x20 fonts:\n\
                    \x20   - family: EB Garamond\n\
                    \x20     source: google\n\
                    \x20     weight: 700..400\n";
    let brand_path = dir.join("_brand.yml");
    std::fs::write(&brand_path, contents).unwrap();

    let config = flattened_config(vec![("brand", scalar_string("_brand.yml"))]);
    let theme_config = ThemeConfig::from_config_value(&config).expect("shape is fine");
    let err = theme_config
        .resolve_variants(
            &quarto_system_runtime::NativeRuntime::new(),
            &quarto_sass::brand_base_dir(&dir),
        )
        .expect_err("reversed range must fail resolution");

    let quarto_sass::SassError::InvalidBrandFontWeight {
        path,
        value,
        location,
        brand_file,
        ..
    } = err
    else {
        panic!("expected InvalidBrandFontWeight, got {err:?}");
    };
    assert_eq!(path, "typography.fonts[0].weight");
    assert_eq!(value, "700..400");
    assert_eq!(brand_file.as_deref(), Some(brand_path.as_path()));

    let location = location.expect("path form must carry a location");
    let expected_fid = quarto_yaml::file_id_for_filename(&brand_path.to_string_lossy());
    assert_eq!(
        location.root_file_id(),
        Some(expected_fid),
        "span must be keyed by the brand file's filename hash so \
         bind_config_source can register it"
    );
    let start = contents.find("700..400").unwrap();
    assert_eq!(
        (location.start_offset(), location.end_offset()),
        (start, start + "700..400".len()),
        "span must cover exactly the weight scalar"
    );
}

#[test]
fn inline_brand_invalid_weight_fails_with_span_at_weight_node() {
    // Build the inline block as a typed ConfigValue tree with a
    // distinctive SourceInfo on the `weight` scalar, the way the
    // metadata merge produces it from `_quarto.yml`.
    let fid = quarto_source_map::FileId(41);
    let weight_loc = SourceInfo::original(fid, 120, 128);
    let entry = |k: &str, v: ConfigValue| ConfigMapEntry {
        key: k.to_string(),
        key_source: SourceInfo::original(fid, 0, 1),
        value: v,
    };
    let font = ConfigValue::new_map(
        vec![
            entry(
                "family",
                ConfigValue::new_string("EB Garamond", SourceInfo::original(fid, 60, 71)),
            ),
            entry(
                "source",
                ConfigValue::new_string("google", SourceInfo::original(fid, 90, 96)),
            ),
            entry(
                "weight",
                ConfigValue::new_string("700..400", weight_loc.clone()),
            ),
        ],
        SourceInfo::original(fid, 50, 130),
    );
    let fonts = ConfigValue::new_array(vec![font], SourceInfo::original(fid, 40, 130));
    let typography = ConfigValue::new_map(
        vec![entry("fonts", fonts)],
        SourceInfo::original(fid, 30, 130),
    );
    let brand = ConfigValue::new_map(
        vec![entry("typography", typography)],
        SourceInfo::original(fid, 20, 130),
    );
    let config = flattened_config(vec![("brand", brand)]);

    let err = ThemeConfig::from_config_value(&config)
        .expect_err("inline brand with a reversed range must fail");
    let quarto_sass::SassError::InvalidBrandFontWeight {
        path,
        value,
        location,
        brand_file,
        ..
    } = err
    else {
        panic!("expected InvalidBrandFontWeight, got {err:?}");
    };
    assert_eq!(path, "typography.fonts[0].weight");
    assert_eq!(value, "700..400");
    assert_eq!(brand_file, None, "inline blocks have no brand file");
    assert_eq!(location.as_ref(), Some(&weight_loc));
}

#[test]
fn brand_file_valid_range_resolves() {
    // Control: the same shape with a valid range resolves and the
    // typed brand carries the range.
    let temp = tempfile::TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    std::fs::write(
        dir.join("_brand.yml"),
        "typography:\n  fonts:\n    - family: EB Garamond\n      source: google\n      weight: 400..700\n",
    )
    .unwrap();
    let config = flattened_config(vec![("brand", scalar_string("_brand.yml"))]);
    let theme_config = ThemeConfig::from_config_value(&config).unwrap();
    let resolved = theme_config
        .resolve_variants(
            &quarto_system_runtime::NativeRuntime::new(),
            &quarto_sass::brand_base_dir(&dir),
        )
        .expect("valid range resolves");
    let brand = &resolved.light_brand.expect("brand").brand;
    match &brand.fonts()[0] {
        quarto_brand::BrandFont::Google(g) => assert!(matches!(
            g.weight.as_ref(),
            Some(quarto_brand::BrandFontWeight::Range(r)) if r.min == 400 && r.max == 700
        )),
        other => panic!("{other:?}"),
    }
}
