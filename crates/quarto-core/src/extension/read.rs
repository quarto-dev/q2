/*
 * extension/read.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Parse _extension.yml files into Extension structs.
 */

//! Parser for `_extension.yml` files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use quarto_config::MergedConfig;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind};
use quarto_system_runtime::SystemRuntime;

use super::types::{
    ClaimKind, Contributes, EngineContribution, Extension, ExtensionFilter, ExtensionId, FileClaim,
    KernelEquivalence, ProcessorSpec, StaticLanguageClaim,
};
use crate::error::Result;

/// Read and parse an `_extension.yml` file.
///
/// All relative paths in the extension are resolved to absolute paths
/// relative to the extension directory (parent of the `_extension.yml` file).
///
/// When `organization` is `Some`, it is used directly as the extension's
/// org (the scanner already determined this from directory structure).
/// When `None`, the organization is derived from the path heuristic
/// (checking for `_extensions/org/name/` layout).
pub fn read_extension(extension_file: &Path, runtime: &dyn SystemRuntime) -> Result<Extension> {
    read_extension_with_org(extension_file, None, runtime)
}

/// Read an extension with an explicit organization override.
pub fn read_extension_with_org(
    extension_file: &Path,
    organization: Option<&str>,
    runtime: &dyn SystemRuntime,
) -> Result<Extension> {
    let content = runtime.file_read_string(extension_file).map_err(|e| {
        crate::error::QuartoError::Other(format!(
            "Failed to read {}: {}",
            extension_file.display(),
            e
        ))
    })?;

    let ext_dir = extension_file.parent().ok_or_else(|| {
        crate::error::QuartoError::Other("Extension file has no parent directory".to_string())
    })?;

    // Use explicit org if provided, otherwise derive from directory structure.
    let (ext_name, ext_org) = if let Some(org) = organization {
        let name = ext_dir.file_name().map_or_else(
            || "unknown".to_string(),
            |n| n.to_string_lossy().to_string(),
        );
        (name, Some(org.to_string()))
    } else {
        derive_extension_id(ext_dir)
    };

    let filename = extension_file.display().to_string();
    // Discovery reports this as prose inside a Q-16-1 warning, so the
    // position goes into the text (bd-x30aq7ae).
    let yaml = quarto_yaml::parse_file(&content, &filename).map_err(|e| {
        crate::error::QuartoError::Other(format!(
            "Failed to parse {}: {}",
            extension_file.display(),
            pampa::utils::yaml_syntax_error::describe_yaml_error(&content, e)
        ))
    })?;

    let mut diagnostics = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
    let config = pampa::pandoc::yaml_to_config_value(
        yaml,
        quarto_config::InterpretationContext::ProjectConfig,
        &mut diagnostics,
    );

    // Optional metadata fields (Q1-compat: no named field is required —
    // bd-8b0af414). `as_plain_text` rather than `as_str` so values that
    // parse as PandocInlines still come through.
    let title = config.get("title").and_then(|v| v.as_plain_text());
    let author = config.get("author").and_then(|v| v.as_plain_text());

    let version = config.get("version").and_then(|v| v.as_plain_text());
    let quarto_required = config
        .get("quarto-required")
        .and_then(|v| v.as_plain_text());

    // `quarto-required`: refuse an extension whose range excludes this
    // Quarto. The Err becomes a Q-16-1 warning at discovery (Q1 wording,
    // `extension.ts`; prerelease-inclusive, unlike Q1).
    if let Some(range) = &quarto_required {
        let current = quarto_util::version::cli_version();
        let ok = quarto_util::quarto_required::satisfies(range, current)
            .map_err(|e| crate::error::QuartoError::Other(e.reason))?;
        if !ok {
            return Err(crate::error::QuartoError::Other(format!(
                "The extension {} is incompatible with this quarto version.\n\
                 Extension requires: {}\nQuarto version: {}",
                title.as_deref().unwrap_or(&ext_name),
                range,
                current
            )));
        }
    }

    // Extract contributes
    let contributes_cv = config.get("contributes").ok_or_else(|| {
        crate::error::QuartoError::Other(format!(
            "{}: missing required 'contributes' field",
            extension_file.display()
        ))
    })?;

    let contributes = parse_contributes(contributes_cv, ext_dir, extension_file, runtime)?;

    Ok(Extension {
        id: if let Some(org) = ext_org {
            ExtensionId::with_organization(ext_name, org)
        } else {
            ExtensionId::new(ext_name)
        },
        title,
        author,
        version,
        quarto_required,
        path: ext_dir.to_path_buf(),
        contributes,
    })
}

/// Derive extension name and organization from the directory path.
///
/// `_extensions/org/name/` → (name, Some(org))
/// `_extensions/name/` → (name, None)
fn derive_extension_id(ext_dir: &Path) -> (String, Option<String>) {
    let name = ext_dir.file_name().map_or_else(
        || "unknown".to_string(),
        |n| n.to_string_lossy().to_string(),
    );

    // Check if parent's parent is named "_extensions" (organized layout)
    let org = ext_dir.parent().and_then(|parent| {
        let grandparent = parent.parent()?;
        if grandparent.file_name()?.to_str()? == "_extensions" {
            Some(parent.file_name()?.to_string_lossy().to_string())
        } else {
            None
        }
    });

    (name, org)
}

/// Parse the `contributes` section of an `_extension.yml`.
///
/// `extension_file` is the absolute path to the `_extension.yml` itself
/// (distinct from `ext_dir`, its parent directory) — threaded down to
/// `parse_external_engine` so each `EngineContribution::External` carries
/// its provenance (Plan 6 Phase 5).
fn parse_contributes(
    contributes: &ConfigValue,
    ext_dir: &Path,
    extension_file: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<Contributes> {
    let mut result = Contributes::default();

    // Parse formats with "common" key merging
    // `formats` wins over the singular `format` (Q1 accepts both; they are
    // not merged).
    if let Some(formats_cv) = contributes
        .get("formats")
        .or_else(|| contributes.get("format"))
    {
        result.formats = parse_formats(formats_cv, ext_dir, runtime)?;
    }

    // Parse filters
    if let Some(filters_cv) = contributes.get("filters") {
        result.filters = parse_filters(filters_cv, ext_dir);
    }

    // Parse shortcodes
    if let Some(shortcodes_cv) = contributes.get("shortcodes") {
        result.shortcodes = parse_shortcodes(shortcodes_cv, ext_dir);
    }

    // Store raw metadata and project contributions
    result.metadata = contributes.get("metadata").cloned();
    result.project = contributes.get("project").cloned();

    // Parse engines
    if let Some(engines_cv) = contributes.get("engines") {
        result.engines = parse_engines(engines_cv, ext_dir, extension_file)?;
    }

    // `modules: true` (or a list of module names, kept for documentation
    // only): the extension ships modules for `require` (bd-76ogq4ew).
    if let Some(modules_cv) = contributes.get("modules") {
        result.modules = modules_cv.as_bool().unwrap_or(false)
            || modules_cv.as_array().is_some_and(|a| !a.is_empty());
    }

    // Reveal.js plugins are recorded, not applied (#1614).
    if let Some(items) = contributes
        .get("revealjs-plugins")
        .and_then(|v| v.as_array())
    {
        result.revealjs_plugins = items.to_vec();
    }

    // Validate that contributes has at least one sub-field (engines,
    // modules and revealjs-plugins count too)
    if result.formats.is_empty()
        && result.filters.is_empty()
        && result.shortcodes.is_empty()
        && result.metadata.is_none()
        && result.project.is_none()
        && result.engines.is_empty()
        && !result.modules
        && result.revealjs_plugins.is_empty()
    {
        return Err(crate::error::QuartoError::Other(
            "Extension 'contributes' must have at least one of: formats, filters, shortcodes, metadata, project, engines, modules, revealjs-plugins".to_string(),
        ));
    }

    Ok(result)
}

/// Parse formats with "common" key merging.
///
/// The `common` key's values serve as defaults for all other format keys.
fn parse_formats(
    formats_cv: &ConfigValue,
    ext_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<HashMap<String, ConfigValue>> {
    let mut result = HashMap::new();

    let ConfigValueKind::Map(entries) = &formats_cv.value else {
        return Ok(result);
    };

    // Extract common key if present
    let common = entries.iter().find(|e| e.key == "common").map(|e| &e.value);

    // Process each non-common format
    for entry in entries {
        if entry.key == "common" {
            continue;
        }

        // `html: default` means "no settings of its own": an empty map, so
        // `common` still merges in.
        let own_value = if entry.value.as_plain_text().as_deref() == Some("default")
            && !matches!(entry.value.value, ConfigValueKind::Map(_))
        {
            ConfigValue::new_map(Vec::new(), entry.value.source_info.clone())
        } else {
            entry.value.clone()
        };

        let mut merged_value = if let Some(common_cv) = common {
            // Merge: common is lower priority, format-specific is higher
            let layers: Vec<&ConfigValue> = vec![common_cv, &own_value];
            let merged = MergedConfig::new(layers);
            merged.materialize().unwrap_or_else(|_| own_value.clone())
        } else {
            own_value
        };

        expand_format_resources_globs(&mut merged_value, ext_dir, runtime);

        // Embedded extensions: names in `filters`, `shortcodes` and
        // `revealjs-plugins` expand at read time, as in Quarto 1.
        expand_embedded_names(&mut merged_value, ext_dir, runtime)?;

        // Convert known path-valued keys to ConfigValueKind::Path so that
        // adjust_paths_to_document_dir() will rebase them during metadata merge.
        mark_path_valued_keys(&mut merged_value);

        // Existence-driven marking for keys whose strings may be either
        // bundled files or something else (builtin theme names, doc-relative
        // references) — the filesystem disambiguates (bd-of20unsb).
        super::paths::mark_bundled_format_assets(&mut merged_value, ext_dir, runtime);

        result.insert(entry.key.clone(), merged_value);
    }

    Ok(result)
}

/// Expand `format-resources` entries as globs against the extension
/// directory, in sorted order (Q1 `extension.ts`).
///
/// An entry with no glob metacharacters is kept as written. When no entry
/// of the list matches anything, the raw strings stay (so the use-time
/// missing-file error can name them); otherwise an entry that matches
/// nothing is dropped silently, as in Q1.
fn expand_format_resources_globs(
    format_config: &mut ConfigValue,
    ext_dir: &Path,
    runtime: &dyn SystemRuntime,
) {
    use crate::glob::{GlobOptions, GlobPattern, expand, has_metacharacters};

    let ConfigValueKind::Map(entries) = &mut format_config.value else {
        return;
    };
    let Some(entry) = entries.iter_mut().find(|e| e.key == "format-resources") else {
        return;
    };
    let ConfigValueKind::Array(items) = &mut entry.value.value else {
        return;
    };

    let mut expanded: Vec<ConfigValue> = Vec::new();
    let mut any_match = false;
    for item in items.iter() {
        let Some(raw) = item.as_plain_text() else {
            expanded.push(item.clone());
            continue;
        };
        if !has_metacharacters(&raw) {
            if super::paths::bundled_file_exists(&raw, ext_dir, runtime) {
                any_match = true;
            }
            expanded.push(item.clone());
            continue;
        }
        let options = GlobOptions {
            directory_rule: false,
            ..GlobOptions::default()
        };
        let found =
            expand(&[GlobPattern::positive(raw)], ext_dir, runtime, &options).unwrap_or_default();
        for abs in found {
            let Ok(rel) = abs.strip_prefix(ext_dir) else {
                continue;
            };
            any_match = true;
            let mut cv = item.clone();
            cv.value = ConfigValueKind::Path(crate::glob::path_to_forward_slashes(rel));
            expanded.push(cv);
        }
    }
    if any_match {
        *items = expanded;
    }
}

/// Expand names of embedded extensions (`<ext_dir>/_extensions/`) in a
/// format's `filters`, `shortcodes` and `revealjs-plugins`.
///
/// Counterpart of Quarto 1's read-time expansion (`extension.ts`). Only
/// string entries are looked up as extension names; a map entry is only
/// path-checked. A string that is neither an embedded name nor an
/// existing file under `ext_dir` fails the outer extension's load.
/// An embedded extension contributes its top-level `filters` (with their
/// own `at`) or `shortcodes`, as paths relative to `ext_dir`.
fn expand_embedded_names(
    format_config: &mut ConfigValue,
    ext_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<()> {
    let ConfigValueKind::Map(entries) = &mut format_config.value else {
        return Ok(());
    };
    // The nested scan is lazy: most extensions embed nothing.
    let mut embedded: Option<Vec<Extension>> = None;
    for entry in entries.iter_mut() {
        let (noun, reserved): (&str, &[&str]) = match entry.key.as_str() {
            "filters" => ("filter", FILTER_RESERVED_NAMES),
            "shortcodes" => ("shortcode", &[]),
            "revealjs-plugins" => ("revealjs-plugin", &[]),
            _ => continue,
        };
        let key = entry.key.clone();
        let ConfigValueKind::Array(items) = &mut entry.value.value else {
            continue;
        };
        let mut out: Vec<ConfigValue> = Vec::with_capacity(items.len());
        for item in items.drain(..) {
            let si = item.source_info.clone();
            match &item.value {
                ConfigValueKind::Scalar { yaml, .. } => {
                    let Some(name) = yaml.as_str() else {
                        out.push(item);
                        continue;
                    };
                    if reserved.contains(&name) {
                        out.push(item);
                        continue;
                    }
                    let found = embedded
                        .get_or_insert_with(|| {
                            super::discover::read_extensions_dir(
                                &ext_dir.join("_extensions"),
                                runtime,
                            )
                            .0
                        })
                        .iter()
                        .find(|e| {
                            super::discover::find_extension(name, std::slice::from_ref(*e))
                                .is_some()
                        })
                        .cloned();
                    if let Some(emb) = found {
                        match key.as_str() {
                            "filters" => {
                                for f in &emb.contributes.filters {
                                    out.push(embedded_filter_item(f, ext_dir, &si));
                                }
                            }
                            "shortcodes" => {
                                for p in &emb.contributes.shortcodes {
                                    out.push(ConfigValue::new_string(
                                        ext_relative(p, ext_dir),
                                        si.clone(),
                                    ));
                                }
                            }
                            // Applying a plugin is out of scope; the name resolves.
                            _ => out.push(item),
                        }
                    } else if super::paths::bundled_file_exists(name, ext_dir, runtime) {
                        out.push(item);
                    } else {
                        return Err(crate::error::QuartoError::Other(format!(
                            "Failed to resolve referenced {noun} {name} - path does not exist."
                        )));
                    }
                }
                ConfigValueKind::Map(_) if key == "filters" => {
                    if let Some(name) = item.get("path").and_then(|v| v.as_plain_text())
                        && !reserved.contains(&name.as_str())
                        && !super::paths::bundled_file_exists(&name, ext_dir, runtime)
                    {
                        return Err(crate::error::QuartoError::Other(format!(
                            "Failed to resolve referenced {noun} {name} - path does not exist.\n\
                             If {name} is an embedded extension, only a plain string entry names \
                             one; install embedded extensions with `q2 add --embed`."
                        )));
                    }
                    out.push(item);
                }
                _ => out.push(item),
            }
        }
        *items = out;
    }
    Ok(())
}

/// `p` relative to `ext_dir`, with forward slashes. Format config paths stay
/// extension-relative until the project rebase: a leading `/` there means the
/// project root, so an absolute path would be re-rooted.
fn ext_relative(p: &Path, ext_dir: &Path) -> String {
    let rel = p.strip_prefix(ext_dir).unwrap_or(p);
    crate::glob::path_to_forward_slashes(rel)
}

/// A filter entry for an embedded extension's filter: a bare path string,
/// or `{path, at}` when the filter declares an entry point.
fn embedded_filter_item(
    f: &ExtensionFilter,
    ext_dir: &Path,
    si: &quarto_source_map::SourceInfo,
) -> ConfigValue {
    let path = ConfigValue::new_string(ext_relative(&f.path, ext_dir), si.clone());
    let Some(at) = &f.at else { return path };
    let entry = |k: &str, v: ConfigValue| quarto_pandoc_types::ConfigMapEntry {
        key: k.to_string(),
        key_source: si.clone(),
        value: v,
    };
    ConfigValue::new_map(
        vec![
            entry("path", path),
            entry("at", ConfigValue::new_string(at.clone(), si.clone())),
        ],
        si.clone(),
    )
}

/// Keys in extension format config whose values are file paths relative to
/// the extension directory.
pub(crate) const PATH_VALUED_KEYS: &[&str] = &["template", "template-partials", "shortcodes"];

/// Reserved filter names that should NOT be marked as Path.
/// These are special identifiers, not file paths.
const FILTER_RESERVED_NAMES: &[&str] = &["citeproc", "quarto"];

/// Convert scalar string values for known path-valued keys to
/// `ConfigValueKind::Path`. For array-valued keys (like `template-partials`),
/// each element is converted.
fn mark_path_valued_keys(format_config: &mut ConfigValue) {
    let ConfigValueKind::Map(entries) = &mut format_config.value else {
        return;
    };
    for entry in entries.iter_mut() {
        // Handle filters separately: array of strings and maps with reserved name exclusion
        if entry.key == "filters" {
            if let ConfigValueKind::Array(items) = &mut entry.value.value {
                for item in items.iter_mut() {
                    match &mut item.value {
                        // String form: mark as Path unless reserved
                        ConfigValueKind::Scalar { yaml, .. } => {
                            if let Some(s) = yaml.as_str()
                                && !FILTER_RESERVED_NAMES.contains(&s)
                            {
                                item.value = ConfigValueKind::Path(s.to_string());
                            }
                        }
                        // Map form: {path: "filter.lua", at: "post-render"}
                        // Always mark the path sub-key
                        ConfigValueKind::Map(map_entries) => {
                            if let Some(path_entry) =
                                map_entries.iter_mut().find(|e| e.key == "path")
                                && let ConfigValueKind::Scalar { yaml, .. } =
                                    &path_entry.value.value
                                && let Some(s) = yaml.as_str()
                            {
                                path_entry.value.value = ConfigValueKind::Path(s.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
            continue;
        }

        if !PATH_VALUED_KEYS.contains(&entry.key.as_str()) {
            continue;
        }
        match &mut entry.value.value {
            ConfigValueKind::Scalar { yaml, .. } => {
                if let Some(s) = yaml.as_str() {
                    entry.value.value = ConfigValueKind::Path(s.to_string());
                }
            }
            ConfigValueKind::Array(items) => {
                for item in items.iter_mut() {
                    if let ConfigValueKind::Scalar { yaml, .. } = &item.value
                        && let Some(s) = yaml.as_str()
                    {
                        item.value = ConfigValueKind::Path(s.to_string());
                    }
                }
            }
            _ => {}
        }
    }
}

/// Parse filters from the contributes section.
fn parse_filters(filters_cv: &ConfigValue, ext_dir: &Path) -> Vec<ExtensionFilter> {
    let ConfigValueKind::Array(items) = &filters_cv.value else {
        return vec![];
    };

    items
        .iter()
        .filter_map(|item| {
            match &item.value {
                // Simple string form: "filter.lua"
                ConfigValueKind::Scalar { .. } => {
                    let path_str = item.as_str()?;
                    Some(ExtensionFilter {
                        path: ext_dir.join(path_str),
                        at: None,
                    })
                }
                // Map form: { path: "filter.lua", at: "post-render" }
                ConfigValueKind::Map(_) => {
                    let path_str = item.get("path")?.as_str()?;
                    let at = item
                        .get("at")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    Some(ExtensionFilter {
                        path: ext_dir.join(path_str),
                        at,
                    })
                }
                _ => None,
            }
        })
        .collect()
}

/// Parse the `contributes.engines` array.
///
/// Each element is either:
/// - A bare string → `EngineContribution::Reorder { name }`.
/// - A map with a `path` key → `EngineContribution::External { .. }`.
fn parse_engines(
    engines_cv: &ConfigValue,
    ext_dir: &Path,
    extension_file: &Path,
) -> Result<Vec<EngineContribution>> {
    let ConfigValueKind::Array(items) = &engines_cv.value else {
        return Ok(vec![]);
    };

    let mut result = Vec::new();
    for item in items {
        match &item.value {
            ConfigValueKind::Scalar { .. } | ConfigValueKind::PandocInlines(_) => {
                // Bare string → Reorder hint
                if let Some(name) = item.as_str().map(|s| s.to_string()) {
                    result.push(EngineContribution::Reorder { name });
                }
            }
            ConfigValueKind::Map(_) => {
                let contribution = parse_external_engine(item, ext_dir, extension_file)?;
                result.push(contribution);
            }
            _ => {}
        }
    }
    Ok(result)
}

/// Parse one object element of `contributes.engines` into an `External` contribution.
fn parse_external_engine(
    item: &ConfigValue,
    ext_dir: &Path,
    extension_file: &Path,
) -> Result<EngineContribution> {
    // `path` is required
    let path_str = item.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
        crate::error::QuartoError::Other(
            "Engine entry is missing required 'path' field".to_string(),
        )
    })?;

    // Validate: path must end in a lowercase `.js` extension
    let raw_path = std::path::Path::new(path_str);
    let ext_lower = raw_path
        .extension()
        .map(|e| e.to_string_lossy().into_owned());

    if ext_lower.as_deref() != Some("js") {
        let ext_name = ext_dir.file_name().map_or_else(
            || "unknown".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        // Best-effort: replace extension with .js
        let expected_js_path = raw_path.with_extension("js").to_string_lossy().into_owned();
        return Err(crate::error::QuartoError::Other(format!(
            "Engine extension '{}' has 'path: {}'; only pre-built lowercase '.js' bundles are \
            loadable. Run 'q2 call build-ts-extension' to produce {} and update _extension.yml.",
            ext_name, path_str, expected_js_path,
        )));
    }

    let resolved_path = ext_dir.join(path_str);

    // Optional: `name`
    let name = item
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Optional: `claims` — None if absent, Some(map) if present (including empty)
    let claims = item.get("claims").map(parse_claims_map);

    // Optional: `file-extensions` — None if absent, Some(vec) if present.
    // Each element is normalized to undotted lowercase at parse time (change B).
    let file_extensions = item.get("file-extensions").map(parse_normalized_ext_list);

    // Optional: `claims-files` — None if absent, Some(vec) if present. Accepts
    // bare-string shorthand AND `{extension: ...}` mapping form (change A);
    // each element's extension is normalized to undotted lowercase (change B).
    // A malformed/unknown `processor:` is a hard parse error (Plan 7b), never
    // a silent drop.
    let claims_files = item
        .get("claims-files")
        .map(parse_file_claims)
        .transpose()?;

    // Optional: `kernel-equivalence` — `true` (any plain language), `false` (none), or a
    // list of language tokens. Absent = undeclared.
    let kernel_equivalence =
        item.get("kernel-equivalence")
            .and_then(|v| match (v.as_bool(), v.as_array()) {
                (Some(true), _) => Some(KernelEquivalence::Any),
                (Some(false), _) => Some(KernelEquivalence::Languages(Vec::new())),
                (_, Some(items)) => Some(KernelEquivalence::Languages(
                    items
                        .iter()
                        .filter_map(|i| i.as_str().map(str::to_string))
                        .collect(),
                )),
                _ => None,
            });

    Ok(EngineContribution::External {
        path: resolved_path,
        extension_yml_path: extension_file.to_path_buf(),
        name,
        claims,
        file_extensions,
        claims_files,
        kernel_equivalence,
    })
}

/// Parse a `claims` map value into a `HashMap<String, Vec<StaticLanguageClaim>>`
/// (4c0 Vec-per-language form).
///
/// Returns an empty map for `claims: {}` and `claims: []`. The top-level value
/// may be:
/// - a YAML **sequence of strings** (shorthand) → each string `lang` gets a
///   1-element Vec of a default-priority Primary claim (mirrors §3.2's `true`
///   normalization, applied at the top level instead of per-language);
///   non-string elements are skipped;
/// - a per-language **map**, where a language key's value may be:
///   - a YAML sequence of claim objects → each element parsed via
///     `parse_static_language_claim`, collected into the Vec (elements that
///     parse to `None`, e.g. `false`/null, are dropped);
///   - a scalar/bool/int/single-object value (pre-4c0 shape) → parsed via the
///     same single-claim path and wrapped as a 1-element Vec (back-compat).
///
/// A key whose value produces zero claims (an empty sequence, or a
/// scalar/object that parses to `None`) is omitted from the map entirely —
/// matching the pre-4c0 "false/null → skip" behavior.
pub(crate) fn parse_claims_map(cv: &ConfigValue) -> HashMap<String, Vec<StaticLanguageClaim>> {
    if let ConfigValueKind::Array(items) = &cv.value {
        let mut map = HashMap::new();
        for item in items {
            // `as_plain_text()`, not `as_str()`: a bare YAML string in
            // document-frontmatter interpretation context is
            // `ConfigValueKind::PandocInlines`, not `Scalar(String)` (the
            // `metadata-as-str` lint's exact concern) — Plan 6 Phase 3 calls
            // this parser on merged document metadata, not just
            // `_extension.yml`, which never produces `PandocInlines` here.
            if let Some(lang) = item.as_plain_text() {
                map.insert(
                    lang.to_lowercase(),
                    vec![StaticLanguageClaim {
                        kind: ClaimKind::Primary,
                        priority: None,
                        when_class: None,
                    }],
                );
            }
        }
        return map;
    }
    let ConfigValueKind::Map(entries) = &cv.value else {
        return HashMap::new();
    };
    let mut map = HashMap::new();
    for entry in entries {
        let claims = parse_static_language_claims(&entry.key, &entry.value);
        if !claims.is_empty() {
            // F5 (julia epic Step 3): normalize to lowercase, mirroring
            // `normalize_ext`'s file-extensions precedent. Dynamic claiming
            // lowercases the language (`claimsLanguage: (language) =>
            // language.toLowerCase() === "julia"`); without this, a
            // `{Julia}` cell claims dynamically but silently misses static
            // (zero-load) resolution. See `lookup_static_claim`'s matching
            // lowercase lookup.
            map.insert(entry.key.to_lowercase(), claims);
        }
    }
    map
}

/// Parse one `claims` map entry's value into a `Vec<StaticLanguageClaim>`.
///
/// A YAML sequence parses each element via `parse_static_language_claim` and
/// collects the `Some` results (order-preserving; dropped `None` elements do
/// not shift the rest). Any other shape (scalar/object) delegates to the
/// single-claim parser and wraps a `Some` result as a 1-element Vec.
pub(crate) fn parse_static_language_claims(
    key: &str,
    cv: &ConfigValue,
) -> Vec<StaticLanguageClaim> {
    if let ConfigValueKind::Array(items) = &cv.value {
        return items
            .iter()
            .filter_map(|item| parse_static_language_claim(key, item))
            .collect();
    }
    parse_static_language_claim(key, cv).into_iter().collect()
}

/// Parse one entry in the `claims` map.
///
/// Rules (§3.2 of engine-resolution.md):
/// - `true`  → Primary, priority: None
/// - integer → Primary, priority: Some(n)
/// - `false` / null → skip (no entry)
/// - bare string `primary`/`interop`/`fallback` → that kind, priority: None
///   (concise sugar for `{ kind: <string> }`); any other string → skip
/// - object (key == "fallback") → `{ priority?: int }` with kind Fallback
/// - object (other key) → `{ kind: primary|interop|fallback, priority?: int, whenClass?: str }`
pub(crate) fn parse_static_language_claim(
    key: &str,
    cv: &ConfigValue,
) -> Option<StaticLanguageClaim> {
    match &cv.value {
        // false or null → skip
        ConfigValueKind::Scalar {
            yaml: yaml_rust2::Yaml::Boolean(false) | yaml_rust2::Yaml::Null,
            ..
        } => None,
        // true → Primary, use default priority
        ConfigValueKind::Scalar {
            yaml: yaml_rust2::Yaml::Boolean(true),
            ..
        } => Some(StaticLanguageClaim {
            kind: ClaimKind::Primary,
            priority: None,
            when_class: None,
        }),
        // integer → Primary with explicit priority
        ConfigValueKind::Scalar {
            yaml: yaml_rust2::Yaml::Integer(n),
            ..
        } => Some(StaticLanguageClaim {
            kind: ClaimKind::Primary,
            priority: Some(*n as i32),
            when_class: None,
        }),
        // bare kind string → that kind, default priority (sugar for `{ kind: <string> }`)
        ConfigValueKind::Scalar {
            yaml: yaml_rust2::Yaml::String(s),
            ..
        } => {
            let kind = match s.as_str() {
                "primary" => ClaimKind::Primary,
                "interop" => ClaimKind::Interop,
                "fallback" => ClaimKind::Fallback,
                _ => return None,
            };
            Some(StaticLanguageClaim {
                kind,
                priority: None,
                when_class: None,
            })
        }
        // object
        ConfigValueKind::Map(_) => {
            if key == "fallback" {
                // fallback key: object form is `{ priority?: int }`, kind is implicit Fallback
                let priority = cv
                    .get("priority")
                    .and_then(|v| v.as_int_lenient())
                    .map(|n| n as i32);
                Some(StaticLanguageClaim {
                    kind: ClaimKind::Fallback,
                    priority,
                    when_class: None,
                })
            } else {
                // regular claim: { kind: primary|interop|fallback, priority?: int, whenClass?: str }
                let kind_str = cv.get("kind")?.as_str()?;
                let kind = match kind_str {
                    "primary" => ClaimKind::Primary,
                    "interop" => ClaimKind::Interop,
                    "fallback" => ClaimKind::Fallback,
                    _ => return None,
                };
                let priority = cv
                    .get("priority")
                    .and_then(|v| v.as_int_lenient())
                    .map(|n| n as i32);
                let when_class = cv
                    .get("whenClass")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                Some(StaticLanguageClaim {
                    kind,
                    priority,
                    when_class,
                })
            }
        }
        _ => None,
    }
}

/// Normalize a declared extension to the canonical Rust-side form: strip a
/// single leading `.` if present, then lowercase. `".ECHO"` -> `"echo"`,
/// `"Echo"` -> `"echo"`, `""` -> `""`.
///
/// Extensions are undotted everywhere on the Rust side (change C); the wire
/// adapter (`to_wire_ext` in `engine/ts_engine.rs`) re-dots only at the
/// Rust -> TS seam.
fn normalize_ext(raw: &str) -> String {
    let stripped = raw.strip_prefix('.').unwrap_or(raw);
    stripped.to_lowercase()
}

/// Parse a YAML array of strings into a `Vec<String>`, normalizing each
/// element via `normalize_ext` (undotted, lowercase).
///
/// Non-string elements are silently skipped.
fn parse_normalized_ext_list(cv: &ConfigValue) -> Vec<String> {
    let ConfigValueKind::Array(items) = &cv.value else {
        return vec![];
    };
    items
        .iter()
        .filter_map(|item| item.as_str().map(normalize_ext))
        .collect()
}

/// Parse a `claims-files` array into `Vec<FileClaim>`.
///
/// Each element is either:
/// - a **scalar** string (`.echo`) -> `FileClaim { extension: normalize_ext(...), processor: None }`
/// - a **mapping** `{extension: ".echo", processor?: ...}` -> same, reading the
///   `extension` key, plus an optional `processor:` (Plan 7b)
///
/// A mapping missing `extension` is silently skipped, mirroring
/// `parse_normalized_ext_list`'s non-string-skip behavior. A **malformed or
/// unknown `processor:`** is a hard parse error — never a silent drop, since
/// silently dropping it would mean the extension quietly loses its native
/// conversion path.
fn parse_file_claims(cv: &ConfigValue) -> Result<Vec<FileClaim>> {
    let ConfigValueKind::Array(items) = &cv.value else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    for item in items {
        match &item.value {
            ConfigValueKind::Scalar { .. } | ConfigValueKind::PandocInlines(_) => {
                if let Some(s) = item.as_str() {
                    out.push(FileClaim {
                        extension: normalize_ext(s),
                        processor: None,
                    });
                }
            }
            ConfigValueKind::Map(_) => {
                let Some(ext) = item.get("extension").and_then(|v| v.as_str()) else {
                    continue;
                };
                let processor = item
                    .get("processor")
                    .map(parse_processor_spec)
                    .transpose()?;
                out.push(FileClaim {
                    extension: normalize_ext(ext),
                    processor,
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Parse a `processor:` value (Plan 7b) into a validated `ProcessorSpec`.
///
/// Accepts a bare name (`processor: spin`) or a map (`processor: { name:
/// percent, language: julia, comment?: "#" }`). `percent` has no valid bare
/// form (`language` is required); `comment` defaults to `"#"` when absent.
/// An unknown name, or `percent` missing `language`, is a hard error.
fn parse_processor_spec(cv: &ConfigValue) -> Result<ProcessorSpec> {
    match &cv.value {
        ConfigValueKind::Scalar {
            yaml: yaml_rust2::Yaml::String(s),
            ..
        } => match s.as_str() {
            "spin" => Ok(ProcessorSpec::Spin),
            "ipynb" => Ok(ProcessorSpec::Ipynb),
            "percent" => Err(crate::error::QuartoError::Other(
                "processor 'percent' requires a 'language' parameter — use \
                 '{ name: percent, language: <lang> }', not the bare name 'percent'"
                    .to_string(),
            )),
            other => Err(crate::error::QuartoError::Other(format!(
                "unknown content processor '{other}' in claims-files entry \
                 (known processors: percent, spin, ipynb)"
            ))),
        },
        ConfigValueKind::Map(_) => {
            let name = cv.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
                crate::error::QuartoError::Other(
                    "processor entry is missing required 'name' field".to_string(),
                )
            })?;
            match name {
                "spin" => Ok(ProcessorSpec::Spin),
                "ipynb" => Ok(ProcessorSpec::Ipynb),
                "percent" => {
                    let language =
                        cv.get("language").and_then(|v| v.as_str()).ok_or_else(|| {
                            crate::error::QuartoError::Other(
                                "processor 'percent' requires a 'language' field".to_string(),
                            )
                        })?;
                    let comment = cv
                        .get("comment")
                        .and_then(|v| v.as_str())
                        .unwrap_or("#")
                        .to_string();
                    Ok(ProcessorSpec::Percent {
                        language: language.to_string(),
                        comment,
                    })
                }
                other => Err(crate::error::QuartoError::Other(format!(
                    "unknown content processor '{other}' in claims-files entry \
                     (known processors: percent, spin, ipynb)"
                ))),
            }
        }
        _ => Err(crate::error::QuartoError::Other(
            "processor entry must be a string name or a map with a 'name' field".to_string(),
        )),
    }
}

/// Parse shortcodes from the contributes section.
fn parse_shortcodes(shortcodes_cv: &ConfigValue, ext_dir: &Path) -> Vec<PathBuf> {
    let ConfigValueKind::Array(items) = &shortcodes_cv.value else {
        return vec![];
    };

    items
        .iter()
        .filter_map(|item| {
            let path_str = item.as_str()?;
            Some(ext_dir.join(path_str))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn make_runtime() -> quarto_system_runtime::NativeRuntime {
        quarto_system_runtime::NativeRuntime::new()
    }

    fn write_extension(dir: &Path, yaml: &str) -> std::path::PathBuf {
        fs::create_dir_all(dir).unwrap();
        let file = dir.join("_extension.yml");
        fs::write(&file, yaml).unwrap();
        file
    }

    #[test]
    fn test_read_extension_yaml_syntax_error_names_the_position() {
        // bd-x30aq7ae: quarto-yaml >= 0.4.0 keeps the position out of the
        // message; discovery shows this as prose, so it must be spelled out.
        // The unclosed flow sequence fails at the `:` of `author:`.
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(&ext_dir, "title: x\ncontributes: [a\nauthor: b\n");
        let err = read_extension(&file, &make_runtime())
            .unwrap_err()
            .to_string();
        assert!(err.contains("(line 3, column 7)"), "{err}");
    }

    #[test]
    fn test_read_q1_compat_manifest_without_title_author() {
        // Q1 requires no named fields in _extension.yml; real extensions
        // (julia-engine, marimo) omit title/author. Only `contributes` is
        // structurally required (bd-8b0af414).
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/bare-ext");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  shortcodes:
    - bare.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.id.name, "bare-ext");
        assert_eq!(ext.title, None);
        assert_eq!(ext.author, None);
        assert_eq!(ext.contributes.shortcodes.len(), 1);
    }

    #[test]
    fn test_read_minimal_extension() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Test Extension
author: Test Author
contributes:
  shortcodes:
    - hello.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.id.name, "test-ext");
        assert_eq!(ext.id.organization, None);
        assert_eq!(ext.title.as_deref(), Some("Test Extension"));
        assert_eq!(ext.author.as_deref(), Some("Test Author"));
        assert!(ext.version.is_none());
        assert_eq!(ext.contributes.shortcodes.len(), 1);
        assert_eq!(ext.contributes.shortcodes[0], ext_dir.join("hello.lua"));
    }

    /// bd-76ogq4ew phase 3: an extension that ships only Lua or lmd modules
    /// for `require("<name>/module")` declares `contributes: modules: true`
    /// (or lists them) and passes the "contributes something" check.
    #[test]
    fn test_read_extension_with_only_modules() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/badges");
        let file = write_extension(
            &ext_dir,
            r#"
title: Badges
contributes:
  modules: true
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();
        assert_eq!(ext.id.name, "badges");
        assert!(ext.contributes.modules);

        let listed = write_extension(
            &tmp.path().join("_extensions/listed"),
            r#"
title: Listed
contributes:
  modules: [init, ui/pill]
"#,
        );
        assert!(
            read_extension(&listed, &runtime)
                .unwrap()
                .contributes
                .modules
        );

        let off = write_extension(
            &tmp.path().join("_extensions/off"),
            r#"
title: Off
contributes:
  modules: false
"#,
        );
        let err = read_extension(&off, &runtime).unwrap_err().to_string();
        assert!(err.contains("at least one of"), "{err}");
    }

    #[test]
    fn test_read_extension_with_formats_and_common() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Format Extension
author: Author
contributes:
  formats:
    common:
      toc: true
      number-sections: true
    html:
      theme: cosmo
    pdf:
      documentclass: article
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        // HTML should have toc + number-sections + theme
        let html_meta = &ext.contributes.formats["html"];
        assert_eq!(html_meta.get("toc").unwrap().as_bool(), Some(true));
        assert_eq!(
            html_meta.get("number-sections").unwrap().as_bool(),
            Some(true)
        );
        assert_eq!(html_meta.get("theme").unwrap().as_str(), Some("cosmo"));

        // PDF should have toc + number-sections + documentclass
        let pdf_meta = &ext.contributes.formats["pdf"];
        assert_eq!(pdf_meta.get("toc").unwrap().as_bool(), Some(true));
        assert_eq!(
            pdf_meta.get("number-sections").unwrap().as_bool(),
            Some(true)
        );
        assert_eq!(
            pdf_meta.get("documentclass").unwrap().as_str(),
            Some("article")
        );

        // common key should not be present
        assert!(!ext.contributes.formats.contains_key("common"));
    }

    #[test]
    fn test_format_specific_overrides_common() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Override Test
author: Author
contributes:
  formats:
    common:
      toc: true
    html:
      toc: false
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        assert_eq!(html_meta.get("toc").unwrap().as_bool(), Some(false));
    }

    #[test]
    fn test_read_extension_with_filters() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Filter Extension
author: Author
contributes:
  filters:
    - filter.lua
    - path: other.lua
      at: post-render
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.contributes.filters.len(), 2);
        assert_eq!(ext.contributes.filters[0].path, ext_dir.join("filter.lua"));
        assert!(ext.contributes.filters[0].at.is_none());
        assert_eq!(ext.contributes.filters[1].path, ext_dir.join("other.lua"));
        assert_eq!(
            ext.contributes.filters[1].at.as_deref(),
            Some("post-render")
        );
    }

    /// Q1 does not require `title` (`schema/extension.yml` has no top-level
    /// `required:` marker; `readExtension` reads it leniently and falls back to
    /// `extension.title || extension.id.name`). A manifest omitting `title` must
    /// therefore load, with the title defaulting to the extension's id name.
    ///
    /// Named revert (H-title, read.rs ~L82): restoring the `.ok_or_else(...)?`
    /// requiredness makes this `.unwrap()` panic (missing-title error). The
    /// `== "test-ext"` discriminator also reddens under a lazy
    /// `unwrap_or_default()` (empty string ≠ id name), pinning the id-name default.
    #[test]
    fn test_read_extension_missing_title() {
        // Q1-compat intake (bd-8b0af414): missing title is NOT an error;
        // it just loads with title: None.
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
author: Author
contributes:
  shortcodes:
    - hello.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();
        assert_eq!(ext.title, None);
        assert_eq!(ext.author.as_deref(), Some("Author"));
    }

    /// Q1 does not require `author` (no schema `required:`; a real shipped Q1
    /// extension — julia-engine — has none). A manifest omitting `author` must
    /// load, with `author` left `None`.
    ///
    /// Named revert (H-author, read.rs ~L93): restoring `.ok_or_else(...)?`
    /// requiredness makes this `.unwrap()` panic (missing-author error). `title`
    /// is present here, so H-title's revert does not affect this test (clean
    /// isolation of the author relaxation).
    #[test]
    fn test_read_extension_author_optional() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Author-less Extension
contributes:
  shortcodes:
    - hello.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.title.as_deref(), Some("Author-less Extension"));
        assert!(ext.author.is_none(), "author should be None when omitted");
        // Contribution is actually carried.
        assert_eq!(ext.contributes.shortcodes.len(), 1);
    }

    /// Reproduces the exact confirmed failure shape: a Q1 engine extension
    /// (modeled on julia-engine) — `title` + `version` + `quarto-required` +
    /// `contributes.engines`, and **no `author`**. Before the relaxation this
    /// was rejected outright and the engine never registered; now it must load.
    ///
    /// Named revert (H-author): restoring author requiredness reddens this.
    #[test]
    fn test_read_extension_q1_engine_shape() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/julia-engine");
        let file = write_extension(
            &ext_dir,
            r#"
title: Julia Engine
version: 0.5.0
quarto-required: ">=1.4.0"
contributes:
  engines:
    - path: julia-engine.js
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.title.as_deref(), Some("Julia Engine"));
        assert!(ext.author.is_none(), "author should be None when omitted");
        assert_eq!(ext.version.as_deref(), Some("0.5.0"));
        assert_eq!(ext.contributes.engines.len(), 1);
    }

    #[test]
    fn test_read_extension_missing_contributes() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: No Contributes
author: Author
"#,
        );

        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).unwrap_err();
        assert!(
            err.to_string().contains("contributes"),
            "Error should mention 'contributes': {}",
            err
        );
    }

    #[test]
    fn test_read_extension_empty_contributes() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Empty Contributes
author: Author
contributes:
  formats:
"#,
        );

        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).unwrap_err();
        assert!(
            err.to_string().contains("at least one"),
            "Error should mention at least one sub-field: {}",
            err
        );
    }

    #[test]
    fn test_organized_extension_id() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/quarto-journals/acm");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM
author: Quarto
contributes:
  formats:
    pdf:
      documentclass: acmart
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.id.name, "acm");
        assert_eq!(ext.id.organization.as_deref(), Some("quarto-journals"));
    }

    #[test]
    fn test_extension_with_version_and_quarto_required() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Versioned Extension
author: Author
version: 1.2.3
quarto-required: ">= 1.4.0"
contributes:
  shortcodes:
    - hello.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.version.as_deref(), Some("1.2.3"));
        assert_eq!(ext.quarto_required.as_deref(), Some(">= 1.4.0"));
    }

    #[test]
    fn test_template_converted_to_path_kind() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/acm");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM Format
author: Author
contributes:
  formats:
    html:
      template: template.html
      toc: true
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];

        // template should be ConfigValueKind::Path, not Scalar
        let template_cv = html_meta.get("template").unwrap();
        assert!(
            matches!(&template_cv.value, ConfigValueKind::Path(s) if s == "template.html"),
            "expected Path(\"template.html\"), got {:?}",
            template_cv.value
        );

        // toc should remain unchanged (boolean, not converted)
        assert_eq!(html_meta.get("toc").unwrap().as_bool(), Some(true));
    }

    #[test]
    fn test_template_partials_converted_to_path_kind() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/acm");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM Format
author: Author
contributes:
  formats:
    html:
      template-partials:
        - title-block.html
        - header.html
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let partials = html_meta.get("template-partials").unwrap();
        let items = partials.as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(
            matches!(&items[0].value, ConfigValueKind::Path(s) if s == "title-block.html"),
            "expected Path(\"title-block.html\"), got {:?}",
            items[0].value
        );
        assert!(
            matches!(&items[1].value, ConfigValueKind::Path(s) if s == "header.html"),
            "expected Path(\"header.html\"), got {:?}",
            items[1].value
        );
    }

    #[test]
    fn test_format_filter_string_marked_as_path() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/acm");
        write_asset(&ext_dir, "filter.lua");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM Format
author: Author
contributes:
  formats:
    html:
      filters:
        - filter.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let filters = html_meta.get("filters").unwrap();
        let items = filters.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert!(
            matches!(&items[0].value, ConfigValueKind::Path(s) if s == "filter.lua"),
            "expected Path(\"filter.lua\"), got {:?}",
            items[0].value
        );
    }

    #[test]
    fn test_format_filter_map_path_marked() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/acm");
        write_asset(&ext_dir, "f.lua");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM Format
author: Author
contributes:
  formats:
    html:
      filters:
        - path: f.lua
          at: post-render
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let filters = html_meta.get("filters").unwrap();
        let items = filters.as_array().unwrap();
        assert_eq!(items.len(), 1);
        // The path sub-key value should be marked as Path
        let path_val = items[0].get("path").unwrap();
        assert!(
            matches!(&path_val.value, ConfigValueKind::Path(s) if s == "f.lua"),
            "expected Path(\"f.lua\"), got {:?}",
            path_val.value
        );
        // The at sub-key should remain unchanged
        let at_val = items[0].get("at").unwrap();
        assert_eq!(at_val.as_str(), Some("post-render"));
    }

    #[test]
    fn test_format_filter_citeproc_not_marked() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/acm");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM Format
author: Author
contributes:
  formats:
    html:
      filters:
        - citeproc
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let filters = html_meta.get("filters").unwrap();
        let items = filters.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert!(
            matches!(&items[0].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for citeproc, got {:?}",
            items[0].value
        );
    }

    #[test]
    fn test_format_filter_quarto_not_marked() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/acm");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM Format
author: Author
contributes:
  formats:
    html:
      filters:
        - quarto
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let filters = html_meta.get("filters").unwrap();
        let items = filters.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert!(
            matches!(&items[0].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for quarto, got {:?}",
            items[0].value
        );
    }

    #[test]
    fn test_format_filter_mixed_entries() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/acm");
        write_asset(&ext_dir, "pre.lua");
        write_asset(&ext_dir, "post.lua");
        let file = write_extension(
            &ext_dir,
            r#"
title: ACM Format
author: Author
contributes:
  formats:
    html:
      filters:
        - pre.lua
        - citeproc
        - quarto
        - path: post.lua
          at: post-render
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let filters = html_meta.get("filters").unwrap();
        let items = filters.as_array().unwrap();
        assert_eq!(items.len(), 4);

        // pre.lua → Path
        assert!(
            matches!(&items[0].value, ConfigValueKind::Path(s) if s == "pre.lua"),
            "expected Path(\"pre.lua\"), got {:?}",
            items[0].value
        );
        // citeproc → Scalar (not marked)
        assert!(
            matches!(&items[1].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for citeproc, got {:?}",
            items[1].value
        );
        // quarto → Scalar (not marked)
        assert!(
            matches!(&items[2].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for quarto, got {:?}",
            items[2].value
        );
        // post.lua map → path sub-key marked as Path
        let path_val = items[3].get("path").unwrap();
        assert!(
            matches!(&path_val.value, ConfigValueKind::Path(s) if s == "post.lua"),
            "expected Path(\"post.lua\"), got {:?}",
            path_val.value
        );
    }

    #[test]
    fn test_non_path_metadata_unaffected_by_path_conversion() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test");
        let file = write_extension(
            &ext_dir,
            r#"
title: Test
author: Author
contributes:
  formats:
    html:
      toc: true
      theme: cosmo
      number-sections: true
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        assert_eq!(html_meta.get("toc").unwrap().as_bool(), Some(true));
        assert_eq!(html_meta.get("theme").unwrap().as_str(), Some("cosmo"));
        assert_eq!(
            html_meta.get("number-sections").unwrap().as_bool(),
            Some(true)
        );
    }

    #[test]
    fn test_format_shortcode_paths_marked() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test");
        write_asset(&ext_dir, "handler.lua");
        let file = write_extension(
            &ext_dir,
            r#"
title: Test
author: Author
contributes:
  formats:
    html:
      shortcodes:
        - handler.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let shortcodes = html_meta.get("shortcodes").unwrap();
        let items = shortcodes.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert!(
            matches!(&items[0].value, ConfigValueKind::Path(s) if s == "handler.lua"),
            "expected Path(\"handler.lua\"), got {:?}",
            items[0].value
        );
    }

    #[test]
    fn test_format_shortcode_multiple_paths_marked() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test");
        write_asset(&ext_dir, "hello.lua");
        write_asset(&ext_dir, "goodbye.lua");
        write_asset(&ext_dir, "utils/helper.lua");
        let file = write_extension(
            &ext_dir,
            r#"
title: Test
author: Author
contributes:
  formats:
    html:
      shortcodes:
        - hello.lua
        - goodbye.lua
        - utils/helper.lua
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let shortcodes = html_meta.get("shortcodes").unwrap();
        let items = shortcodes.as_array().unwrap();
        assert_eq!(items.len(), 3);
        for (i, expected) in ["hello.lua", "goodbye.lua", "utils/helper.lua"]
            .iter()
            .enumerate()
        {
            assert!(
                matches!(&items[i].value, ConfigValueKind::Path(s) if s == *expected),
                "expected Path(\"{}\"), got {:?}",
                expected,
                items[i].value
            );
        }
    }

    // --- bd-of20unsb: existence-driven Path marking for bundled ---
    // --- format assets (theme / css / include-* / format-resources) ---

    /// Create an asset file at `rel` under the extension dir, so the
    /// existence-driven marking classifies the string as a bundled file.
    fn write_asset(ext_dir: &Path, rel: &str) {
        let p = ext_dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "/* asset */\n").unwrap();
    }

    #[test]
    fn test_theme_bundled_scss_marked_as_path_builtin_stays_scalar() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/fancyfmt");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  formats:
    html:
      theme: [cosmo, fmt-theme.scss]
"#,
        );
        write_asset(&ext_dir, "fmt-theme.scss");

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let items = html_meta.get("theme").unwrap().as_array().unwrap();
        assert_eq!(items.len(), 2);
        // Built-in theme name: no such file under the extension dir,
        // so it must stay Scalar (the theme stage resolves it by name).
        assert!(
            matches!(&items[0].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for builtin name `cosmo`, got {:?}",
            items[0].value
        );
        // Bundled file: exists next to _extension.yml, so it must be
        // marked Path (ext-dir-relative) for the merge-time rebase.
        assert!(
            matches!(&items[1].value, ConfigValueKind::Path(s) if s == "fmt-theme.scss"),
            "expected Path(\"fmt-theme.scss\"), got {:?}",
            items[1].value
        );
    }

    #[test]
    fn test_theme_scalar_bundled_file_marked_as_path() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/fancyfmt");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  formats:
    html:
      theme: fmt-theme.scss
"#,
        );
        write_asset(&ext_dir, "fmt-theme.scss");

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let theme = html_meta.get("theme").unwrap();
        assert!(
            matches!(&theme.value, ConfigValueKind::Path(s) if s == "fmt-theme.scss"),
            "expected Path(\"fmt-theme.scss\"), got {:?}",
            theme.value
        );
    }

    #[test]
    fn test_theme_missing_file_stays_scalar() {
        // A `.scss` string with no matching bundled file is NOT the
        // extension's to claim — it stays Scalar and resolves (or
        // hard-errors) downstream relative to the document.
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/fancyfmt");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  formats:
    html:
      theme: [missing.scss]
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let items = html_meta.get("theme").unwrap().as_array().unwrap();
        assert!(
            matches!(&items[0].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for missing.scss (no bundled file), got {:?}",
            items[0].value
        );
    }

    #[test]
    fn test_theme_nested_map_leaves_marked() {
        // The light/dark map form: pattern exhaustion at `theme` marks
        // every string leaf underneath, existence-driven per leaf.
        // (Consumption of light/dark maps is bd-o76p01wb; marking now
        // means that fix composes with this one.)
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/fancyfmt");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  formats:
    html:
      theme:
        light: [flatly, fmt-light.scss]
        dark: fmt-dark.scss
"#,
        );
        write_asset(&ext_dir, "fmt-light.scss");
        write_asset(&ext_dir, "fmt-dark.scss");

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let theme = html_meta.get("theme").unwrap();
        let light = theme.get("light").unwrap().as_array().unwrap();
        assert!(
            matches!(&light[0].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for builtin `flatly`, got {:?}",
            light[0].value
        );
        assert!(
            matches!(&light[1].value, ConfigValueKind::Path(s) if s == "fmt-light.scss"),
            "expected Path(\"fmt-light.scss\"), got {:?}",
            light[1].value
        );
        let dark = theme.get("dark").unwrap();
        assert!(
            matches!(&dark.value, ConfigValueKind::Path(s) if s == "fmt-dark.scss"),
            "expected Path(\"fmt-dark.scss\"), got {:?}",
            dark.value
        );
    }

    #[test]
    fn test_css_bundled_file_marked_missing_stays_scalar() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/fancyfmt");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  formats:
    html:
      css: [fmt-style.css, not-bundled.css]
"#,
        );
        write_asset(&ext_dir, "fmt-style.css");

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let items = html_meta.get("css").unwrap().as_array().unwrap();
        assert!(
            matches!(&items[0].value, ConfigValueKind::Path(s) if s == "fmt-style.css"),
            "expected Path(\"fmt-style.css\"), got {:?}",
            items[0].value
        );
        assert!(
            matches!(&items[1].value, ConfigValueKind::Scalar { .. }),
            "expected Scalar for not-bundled.css, got {:?}",
            items[1].value
        );
    }

    #[test]
    fn test_include_keys_bundled_files_marked() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/fancyfmt");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  formats:
    html:
      include-in-header: header.html
      include-before-body: [before.html]
      include-after-body: after.html
"#,
        );
        write_asset(&ext_dir, "header.html");
        write_asset(&ext_dir, "before.html");
        write_asset(&ext_dir, "after.html");

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        for (key, expected) in [
            ("include-in-header", "header.html"),
            ("include-after-body", "after.html"),
        ] {
            let v = html_meta.get(key).unwrap();
            assert!(
                matches!(&v.value, ConfigValueKind::Path(s) if s == expected),
                "{}: expected Path(\"{}\"), got {:?}",
                key,
                expected,
                v.value
            );
        }
        let before = html_meta
            .get("include-before-body")
            .unwrap()
            .as_array()
            .unwrap();
        assert!(
            matches!(&before[0].value, ConfigValueKind::Path(s) if s == "before.html"),
            "expected Path(\"before.html\"), got {:?}",
            before[0].value
        );
    }

    #[test]
    fn test_format_resources_bundled_subdir_file_marked() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/fancyfmt");
        let file = write_extension(
            &ext_dir,
            r#"
contributes:
  formats:
    html:
      format-resources: [fonts/fancy.woff2]
"#,
        );
        write_asset(&ext_dir, "fonts/fancy.woff2");

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        let items = html_meta
            .get("format-resources")
            .unwrap()
            .as_array()
            .unwrap();
        assert!(
            matches!(&items[0].value, ConfigValueKind::Path(s) if s == "fonts/fancy.woff2"),
            "expected Path(\"fonts/fancy.woff2\"), got {:?}",
            items[0].value
        );
    }

    #[test]
    fn test_shortcode_marking_doesnt_affect_other_keys() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test");
        write_asset(&ext_dir, "handler.lua");
        let file = write_extension(
            &ext_dir,
            r#"
title: Test
author: Author
contributes:
  formats:
    html:
      shortcodes:
        - handler.lua
      toc: true
      theme: cosmo
"#,
        );

        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        let html_meta = &ext.contributes.formats["html"];
        // shortcodes should be marked
        let shortcodes = html_meta.get("shortcodes").unwrap();
        let items = shortcodes.as_array().unwrap();
        assert!(matches!(&items[0].value, ConfigValueKind::Path(_)));
        // other keys should be unchanged
        assert_eq!(html_meta.get("toc").unwrap().as_bool(), Some(true));
        assert_eq!(html_meta.get("theme").unwrap().as_str(), Some("cosmo"));
    }

    // --- Engine parsing tests (P1-8, P1-9, happy path, None vs Some(empty), shorthand) ---

    /// P1-8: a `.ts` path is rejected with an actionable message naming
    /// `q2 call build-ts-extension`. (RED if the .js validation is removed.)
    #[test]
    fn test_engine_ts_path_rejected() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: src/engine.ts
"#,
        );
        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).unwrap_err();
        assert!(
            err.to_string().contains("call build-ts-extension"),
            "Error should mention 'call build-ts-extension': {}",
            err
        );
    }

    /// P1-9a: uppercase `.JS` extension is rejected. (Shares P1-8 revert hunk.)
    #[test]
    fn test_engine_uppercase_js_rejected() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: bundle.JS
"#,
        );
        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).unwrap_err();
        assert!(
            err.to_string().contains("call build-ts-extension"),
            "Error should mention 'call build-ts-extension': {}",
            err
        );
    }

    /// P1-9b: `.mjs` extension is rejected. (Shares P1-8 revert hunk.)
    #[test]
    fn test_engine_mjs_path_rejected() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: bundle.mjs
"#,
        );
        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).unwrap_err();
        assert!(
            err.to_string().contains("call build-ts-extension"),
            "Error should mention 'call build-ts-extension': {}",
            err
        );
    }

    /// RFU-2: `kernel-equivalence:` is `true` (any language), a list of tokens, `false`
    /// (none), or absent (undeclared).
    #[test]
    fn test_engine_kernel_equivalence_parse() {
        let parse = |decl: &str| {
            let tmp = TempDir::new().unwrap();
            let ext_dir = tmp.path().join("_extensions/my-ext");
            let file = write_extension(
                &ext_dir,
                &format!(
                    "title: E\ncontributes:\n  engines:\n    - path: engine.js\n      name: e\n{decl}"
                ),
            );
            let ext = read_extension(&file, &make_runtime()).unwrap();
            match &ext.contributes.engines[0] {
                EngineContribution::External {
                    kernel_equivalence, ..
                } => kernel_equivalence.clone(),
                _ => panic!("expected External"),
            }
        };
        assert_eq!(parse(""), None);
        assert_eq!(
            parse("      kernel-equivalence: true\n"),
            Some(KernelEquivalence::Any)
        );
        assert_eq!(
            parse("      kernel-equivalence: [julia, r]\n"),
            Some(KernelEquivalence::Languages(vec![
                "julia".into(),
                "r".into()
            ]))
        );
        assert_eq!(
            parse("      kernel-equivalence: false\n"),
            Some(KernelEquivalence::Languages(vec![]))
        );
    }

    /// Happy parse: full External engine + a bare Reorder string alongside it.
    #[test]
    fn test_engine_external_happy_parse() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      name: echo
      claims:
        echo:
          kind: primary
          priority: 1
      file-extensions:
        - ".echo"
      claims-files:
        - ".echo"
    - jupyter
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.contributes.engines.len(), 2);

        match &ext.contributes.engines[0] {
            EngineContribution::External {
                path,
                extension_yml_path,
                name,
                claims,
                file_extensions,
                claims_files,
                ..
            } => {
                assert!(path.is_absolute(), "path should be absolute");
                assert!(
                    path.to_string_lossy().ends_with(".js"),
                    "path should end with .js"
                );
                assert_eq!(
                    extension_yml_path, &file,
                    "extension_yml_path must be the _extension.yml this engine was parsed from"
                );
                assert_eq!(name.as_deref(), Some("echo"));
                let claims = claims.as_ref().unwrap();
                let echo_claims = claims.get("echo").unwrap();
                assert_eq!(
                    echo_claims.len(),
                    1,
                    "single object claim value must parse to a 1-element Vec"
                );
                let echo_claim = &echo_claims[0];
                assert_eq!(echo_claim.kind, ClaimKind::Primary);
                assert_eq!(echo_claim.priority, Some(1));
                assert!(echo_claim.when_class.is_none());
                assert_eq!(
                    file_extensions.as_deref(),
                    Some(&["echo".to_string()][..]),
                    "file-extensions must normalize to undotted lowercase at parse time"
                );
                assert_eq!(
                    claims_files.as_deref(),
                    Some(
                        &[FileClaim {
                            extension: "echo".to_string(),
                            processor: None,
                        }][..]
                    ),
                    "claims-files bare-string shorthand must normalize to undotted lowercase"
                );
            }
            other => panic!("expected External, got {:?}", other),
        }

        match &ext.contributes.engines[1] {
            EngineContribution::Reorder { name } => assert_eq!(name, "jupyter"),
            other => panic!("expected Reorder, got {:?}", other),
        }
    }

    /// T9 (1c.2 Task 1, changes A+B): `claims-files` parses BOTH the
    /// bare-string shorthand (`.Echo`) AND the `{extension: ...}` mapping
    /// form, and BOTH axes (`file-extensions`, `claims-files`) normalize to
    /// undotted lowercase at parse time.
    ///
    /// REDs (manually verified — see task report):
    /// 1. Revert `normalize_ext` to a no-op (identity fn) → stored values are
    ///    `".ECHO"` / `".Echo"`, which != `"echo"` → assertions fail.
    /// 2. Revert the `ConfigValueKind::Map` arm out of `parse_file_claims`
    ///    (drop scalar-or-mapping accept) → the object-form element parses to
    ///    `None` and is dropped → `claims.len()` is 1, not 2 → assertion fails.
    #[test]
    fn t9_claims_files_bare_and_object_forms_normalize_undotted_lowercase() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      file-extensions:
        - ".ECHO"
      claims-files:
        - ".Echo"
        - extension: ".Echo"
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External {
                file_extensions,
                claims_files,
                ..
            } => {
                assert_eq!(
                    file_extensions.as_deref(),
                    Some(&["echo".to_string()][..]),
                    "file-extensions must normalize undotted lowercase"
                );
                let claims = claims_files.as_ref().expect("claims-files must be Some");
                assert_eq!(
                    claims.len(),
                    2,
                    "both bare-string and object-map forms must parse to one entry each; got {:?}",
                    claims
                );
                assert_eq!(
                    claims[0],
                    FileClaim {
                        extension: "echo".to_string(),
                        processor: None,
                    },
                    "bare-string form must normalize undotted lowercase"
                );
                assert_eq!(
                    claims[1],
                    FileClaim {
                        extension: "echo".to_string(),
                        processor: None,
                    },
                    "object-map form must normalize undotted lowercase"
                );
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    // --- T-schema (Plan 7b Phase 1): `processor:` on `claims-files`. ---

    /// Bare-name `processor: spin` parses to `ProcessorSpec::Spin`.
    #[test]
    fn t_schema_processor_bare_spin() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims-files:
        - extension: ".R"
          processor: spin
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();
        match &ext.contributes.engines[0] {
            EngineContribution::External { claims_files, .. } => {
                let claims = claims_files.as_ref().unwrap();
                assert_eq!(claims.len(), 1);
                assert_eq!(claims[0].extension, "r");
                assert_eq!(claims[0].processor, Some(ProcessorSpec::Spin));
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Bare-name `processor: ipynb` parses to `ProcessorSpec::Ipynb`
    /// (Plan 7c Phase 2 registry wiring).
    #[test]
    fn t_schema_processor_bare_ipynb() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims-files:
        - extension: ".ipynb"
          processor: ipynb
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();
        match &ext.contributes.engines[0] {
            EngineContribution::External { claims_files, .. } => {
                let claims = claims_files.as_ref().unwrap();
                assert_eq!(claims.len(), 1);
                assert_eq!(claims[0].extension, "ipynb");
                assert_eq!(claims[0].processor, Some(ProcessorSpec::Ipynb));
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Map-form `processor: { name: percent, language: julia }` parses with
    /// `comment` defaulted to `"#"`.
    #[test]
    fn t_schema_processor_map_percent_comment_defaults_hash() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims-files:
        - extension: ".jl"
          processor: { name: percent, language: julia }
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();
        match &ext.contributes.engines[0] {
            EngineContribution::External { claims_files, .. } => {
                let claims = claims_files.as_ref().unwrap();
                assert_eq!(claims[0].extension, "jl");
                assert_eq!(
                    claims[0].processor,
                    Some(ProcessorSpec::Percent {
                        language: "julia".to_string(),
                        comment: "#".to_string(),
                    })
                );
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// An explicit `comment:` overrides the `"#"` default (e.g. `q`'s `/`).
    #[test]
    fn t_schema_processor_map_percent_explicit_comment() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims-files:
        - extension: ".q"
          processor: { name: percent, language: q, comment: "/" }
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();
        match &ext.contributes.engines[0] {
            EngineContribution::External { claims_files, .. } => {
                let claims = claims_files.as_ref().unwrap();
                assert_eq!(
                    claims[0].processor,
                    Some(ProcessorSpec::Percent {
                        language: "q".to_string(),
                        comment: "/".to_string(),
                    })
                );
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// An unknown processor name is a loud parse error, never a silent drop.
    #[test]
    fn t_schema_processor_unknown_name_is_parse_error() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims-files:
        - extension: ".foo"
          processor: bogus
"#,
        );
        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).expect_err("unknown processor must error");
        let msg = err.to_string();
        assert!(
            msg.contains("bogus"),
            "error should name the unknown processor: {msg}"
        );
    }

    /// A bare `processor: percent` (missing the required `language`) is a
    /// loud parse error — percent has no valid bare form.
    #[test]
    fn t_schema_processor_bare_percent_missing_language_is_parse_error() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims-files:
        - extension: ".py"
          processor: percent
"#,
        );
        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).expect_err("bare percent must error");
        assert!(
            err.to_string().contains("language"),
            "error should mention the missing 'language' param: {err}"
        );
    }

    /// A map-form `processor: { name: percent }` (missing `language`) is
    /// also a loud parse error.
    #[test]
    fn t_schema_processor_map_percent_missing_language_is_parse_error() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims-files:
        - extension: ".py"
          processor: { name: percent }
"#,
        );
        let runtime = make_runtime();
        let err = read_extension(&file, &runtime).expect_err("percent without language must error");
        assert!(
            err.to_string().contains("language"),
            "error should mention the missing 'language' param: {err}"
        );
    }

    /// Field-absent → `None`; present-but-empty → `Some(empty)`.
    #[test]
    fn test_engine_claims_present_but_empty_is_some() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims: {}
      file-extensions: []
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External {
                claims,
                file_extensions,
                ..
            } => {
                assert!(
                    claims.is_some(),
                    "present-but-empty claims should be Some(empty), not None"
                );
                assert!(claims.as_ref().unwrap().is_empty());
                assert!(
                    file_extensions.is_some(),
                    "present-but-empty file-extensions should be Some(empty), not None"
                );
                assert!(file_extensions.as_ref().unwrap().is_empty());
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Absent `claims` and `file-extensions` fields → `None`.
    #[test]
    fn test_engine_absent_optional_fields_are_none() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External {
                name,
                claims,
                file_extensions,
                claims_files,
                ..
            } => {
                assert!(name.is_none(), "absent name should be None");
                assert!(claims.is_none(), "absent claims should be None");
                assert!(
                    file_extensions.is_none(),
                    "absent file-extensions should be None"
                );
                assert!(claims_files.is_none(), "absent claims-files should be None");
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Shorthand claim values: `true` → Primary(None), number → Primary(Some(n)),
    /// bd-yjsz6hdu Phase 3: a quoted `priority: "2"` arrives as a
    /// string scalar, which the strict `as_int()` missed — the
    /// priority silently dropped to `None`.
    #[test]
    fn test_engine_claim_priority_accepts_quoted_integer() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims:
        sql:
          kind: interop
          priority: "2"
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();
        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let sql = &claims.as_ref().unwrap().get("sql").unwrap()[0];
                assert_eq!(sql.kind, ClaimKind::Interop);
                assert_eq!(sql.priority, Some(2));
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// `fallback: { priority: 0 }` → Fallback entry. Each still parses to a
    /// 1-element Vec (4c0 back-compat for the scalar/single-object shape).
    #[test]
    fn test_engine_claims_shorthand_forms() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims:
        echo: true
        fast: 3
        fallback:
          priority: 0
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();

                let echo_claims = claims.get("echo").unwrap();
                assert_eq!(
                    echo_claims.len(),
                    1,
                    "scalar `true` must parse to a 1-element Vec"
                );
                assert_eq!(echo_claims[0].kind, ClaimKind::Primary);
                assert_eq!(echo_claims[0].priority, None);

                let fast_claims = claims.get("fast").unwrap();
                assert_eq!(
                    fast_claims.len(),
                    1,
                    "scalar integer must parse to a 1-element Vec"
                );
                assert_eq!(fast_claims[0].kind, ClaimKind::Primary);
                assert_eq!(fast_claims[0].priority, Some(3));

                let fallback_claims = claims.get("fallback").unwrap();
                assert_eq!(
                    fallback_claims.len(),
                    1,
                    "single fallback object must parse to a 1-element Vec"
                );
                assert_eq!(fallback_claims[0].kind, ClaimKind::Fallback);
                assert_eq!(fallback_claims[0].priority, Some(0));
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// SC2: a YAML **sequence** value for a `claims` key parses to a
    /// multi-element Vec — one `StaticLanguageClaim` per sequence element,
    /// preserving each element's kind/priority/whenClass (the marimo
    /// bare-`{sql}` shape: a whenClass-conditioned primary claim alongside
    /// an unconditional interop claim, both under the `sql` key).
    #[test]
    fn sc2_engine_claims_sequence_form_parses_multi_element_vec() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims:
        sql:
          - kind: primary
            priority: 2
            whenClass: marimo
          - kind: interop
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();
                let sql = claims.get("sql").unwrap();
                assert_eq!(
                    sql.len(),
                    2,
                    "a 2-element YAML sequence must parse to a 2-element Vec"
                );
                assert_eq!(sql[0].kind, ClaimKind::Primary);
                assert_eq!(sql[0].priority, Some(2));
                assert_eq!(sql[0].when_class.as_deref(), Some("marimo"));
                assert_eq!(sql[1].kind, ClaimKind::Interop);
                assert_eq!(sql[1].priority, None);
                assert!(sql[1].when_class.is_none());
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Top-level `claims: [r, sql]` shorthand: each language string maps to a
    /// 1-element Vec of a default-priority Primary claim (mirrors §3.2's
    /// `true` normalization, applied at the top level instead of per-language).
    #[test]
    fn parse_claims_list_shorthand_primary_default() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims: [r, sql]
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();
                assert_eq!(claims.len(), 2, "both languages must be present");

                let r_claims = claims.get("r").unwrap();
                assert_eq!(r_claims.len(), 1);
                assert_eq!(r_claims[0].kind, ClaimKind::Primary);
                assert_eq!(r_claims[0].priority, None);
                assert!(r_claims[0].when_class.is_none());

                let sql_claims = claims.get("sql").unwrap();
                assert_eq!(sql_claims.len(), 1);
                assert_eq!(sql_claims[0].kind, ClaimKind::Primary);
                assert_eq!(sql_claims[0].priority, None);
                assert!(sql_claims[0].when_class.is_none());
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// A non-string element in the top-level list shorthand is skipped
    /// (same lenient behavior the map parser uses for unparseable entries);
    /// the remaining string element still parses.
    #[test]
    fn parse_claims_list_shorthand_skips_non_string() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims: [r, 3]
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();
                assert_eq!(claims.len(), 1, "the non-string entry must be skipped");
                assert!(claims.get("r").is_some());
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// The top-level string-list shorthand must NOT be confused with 4c0's
    /// *per-language* claim-object sequence: `claims: {sql: [...]}` still
    /// dispatches through `parse_static_language_claims` exactly as before.
    #[test]
    fn parse_claims_list_shorthand_distinct_from_4c0_form() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims:
        sql:
          - kind: primary
          - kind: interop
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();
                let sql = claims.get("sql").unwrap();
                assert_eq!(
                    sql.len(),
                    2,
                    "per-language claim-object sequence must still be a 2-element Vec"
                );
                assert_eq!(sql[0].kind, ClaimKind::Primary);
                assert_eq!(sql[1].kind, ClaimKind::Interop);
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Both an empty map (`{}`) and an empty list (`[]`) for `claims` parse
    /// to an empty map — no error, no panic. Present-but-empty stays
    /// distinguishable from absent at the caller (`Some(empty)`), which
    /// `test_engine_claims_present_but_empty_is_some` already covers for the
    /// `{}` shape; this test adds the `[]` shape.
    #[test]
    fn parse_claims_empty_table_yields_empty_map() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims: []
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                assert!(
                    claims.is_some(),
                    "present-but-empty claims should be Some(empty), not None"
                );
                assert!(claims.as_ref().unwrap().is_empty());
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Per-language MAP-VALUE claim sugar: a bare kind string (`{r: primary}`)
    /// is concise sugar for `{r: {kind: primary}}` — same three kinds as the
    /// object form's `kind` field, default priority/when_class. Do not
    /// confuse this with the *top-level* list shorthand (`claims: [r]`,
    /// tested above) — that's sugar one level up; this is sugar for a single
    /// per-language map entry's value. An unrecognized bare string (`banana`)
    /// stays lenient and is dropped, same as any other unparseable claim
    /// value.
    #[test]
    fn parse_claims_map_bare_kind_string() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims:
        r: primary
        s: interop
        f: fallback
        x: banana
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();

                let r_claims = claims.get("r").unwrap();
                assert_eq!(r_claims.len(), 1);
                assert_eq!(r_claims[0].kind, ClaimKind::Primary);
                assert_eq!(r_claims[0].priority, None);
                assert!(r_claims[0].when_class.is_none());

                let s_claims = claims.get("s").unwrap();
                assert_eq!(s_claims.len(), 1);
                assert_eq!(s_claims[0].kind, ClaimKind::Interop);
                assert_eq!(s_claims[0].priority, None);
                assert!(s_claims[0].when_class.is_none());

                let f_claims = claims.get("f").unwrap();
                assert_eq!(f_claims.len(), 1);
                assert_eq!(f_claims[0].kind, ClaimKind::Fallback);
                assert_eq!(f_claims[0].priority, None);
                assert!(f_claims[0].when_class.is_none());

                assert!(
                    claims.get("x").is_none(),
                    "unrecognized bare kind string must be dropped, not panic"
                );
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// F5 (julia epic Step 3): dynamic claiming lowercases the language
    /// (`claimsLanguage: (language) => language.toLowerCase() === "julia"`),
    /// so a `{Julia}` cell claims dynamically -- but static claim keys were
    /// never normalized, so the same cell would silently miss the pass-1
    /// static resolution `claims:` exists to provide. Mirrors how
    /// `file-extensions` already normalizes (undotted, lowercase) at parse
    /// via `normalize_ext` -- claim keys get the same treatment here, both
    /// for the per-language map form and the top-level list-shorthand form.
    #[test]
    fn parse_claims_map_lowercases_language_keys() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims:
        Julia: primary
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();
                assert!(
                    claims.get("julia").is_some(),
                    "map-form claim key 'Julia' should be normalized to lowercase 'julia'"
                );
                assert!(
                    claims.get("Julia").is_none(),
                    "the original-case key should not survive as a separate entry"
                );
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// F5, list-shorthand form (`claims: [Julia]`, sugar for
    /// `claims: {Julia: primary}`): same normalization requirement as the
    /// map form above.
    #[test]
    fn parse_claims_map_lowercases_list_shorthand_language() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Extension
author: Author
contributes:
  engines:
    - path: engine.js
      claims: [Julia]
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        match &ext.contributes.engines[0] {
            EngineContribution::External { claims, .. } => {
                let claims = claims.as_ref().unwrap();
                assert!(
                    claims.get("julia").is_some(),
                    "list-shorthand claim 'Julia' should be normalized to lowercase 'julia'"
                );
            }
            other => panic!("expected External, got {:?}", other),
        }
    }

    /// Regression (found while wiring Plan 6 Phase 3's claim-table reader,
    /// which calls `parse_claims_map` on merged DOCUMENT metadata, not just
    /// `_extension.yml`): the top-level list-shorthand branch used
    /// `item.as_str()`, which returns `None` for `ConfigValueKind::PandocInlines`
    /// — the shape a bare YAML string takes in document-frontmatter
    /// interpretation context (the `metadata-as-str` lint's exact concern).
    /// `_extension.yml`'s own interpretation context never produces
    /// `PandocInlines`, so this silently never fired for the ORIGINAL caller
    /// — only for Phase 3's new document-metadata call site. Constructs the
    /// `PandocInlines` shape directly (bypassing the YAML pipeline) to
    /// isolate the parser from the interpretation-context question.
    ///
    /// Revert binding: `item.as_str()` → `item.as_plain_text()` in the
    /// array branch — reverting it makes both languages vanish (RED).
    #[test]
    fn parse_claims_list_shorthand_accepts_pandoc_inlines() {
        use quarto_pandoc_types::{Inline, Str};
        use quarto_source_map::SourceInfo;

        fn inline_str(s: &str) -> ConfigValue {
            ConfigValue::new_inlines(
                vec![Inline::Str(Str {
                    text: s.to_string(),
                    source_info: SourceInfo::for_test(),
                })],
                SourceInfo::for_test(),
            )
        }

        let claims_value = ConfigValue::new_array(
            vec![inline_str("r"), inline_str("sql")],
            SourceInfo::for_test(),
        );

        let claims = parse_claims_map(&claims_value);

        assert_eq!(
            claims.len(),
            2,
            "both PandocInlines-shaped language names must parse; got: {:?}",
            claims
        );
        assert_eq!(claims["r"][0].kind, ClaimKind::Primary);
        assert_eq!(claims["sql"][0].kind, ClaimKind::Primary);
    }

    /// An extension that contributes ONLY engines (no formats/filters/etc.) is valid.
    /// (RED if the `&& result.engines.is_empty()` conjunct is missing.)
    #[test]
    fn test_engines_only_extension_is_valid() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/my-ext");
        let file = write_extension(
            &ext_dir,
            r#"
title: Engine Only Extension
author: Author
contributes:
  engines:
    - path: engine.js
"#,
        );
        let runtime = make_runtime();
        let ext = read_extension(&file, &runtime).unwrap();

        assert_eq!(ext.contributes.engines.len(), 1);
        assert!(ext.contributes.formats.is_empty());
        assert!(ext.contributes.filters.is_empty());
        assert!(ext.contributes.shortcodes.is_empty());
        assert!(ext.contributes.metadata.is_none());
        assert!(ext.contributes.project.is_none());
    }
}
