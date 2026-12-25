//! Staging of the vendored TeX template tree into a Pandoc request (plan 3.4).
//!
//! Pandoc resolves `$partial()$` relative to the directory of the `--template` file, so staging
//! Quarto's `template.tex` and its partials side by side makes the Quarto partials override
//! Pandoc's built-ins **by name** (this is how the `common.latex` tweak takes effect). User
//! `template-partials` entries are copied into the same directory last, so they win by basename
//! over the Quarto partials, and a user `template` replaces `template.tex`. This follows Quarto 1's
//! `src/command/render/template.ts` (`readPartials` and `stageTemplate`).
//!
//! Everything is request data: the files are returned as `(path, bytes)` pairs and user files are
//! read through the [`SystemRuntime`], so nothing here touches `std::fs` and the same code runs in
//! the browser (VFS).
//!
//! Typst has its own staging, `typst_template_files` in `stage/stages/pandoc_write.rs`. The two
//! differ on purpose in one way: a missing non-glob partial is an error here (Quarto 1's
//! behavior), where Typst skips it silently.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use quarto_pandoc_types::ConfigValue;
use quarto_system_runtime::{PathKind, SystemRuntime};

use crate::config_paths::{PathCtx, ResolvedConfigPath, resolve_config_path};
use crate::pandoc_filters::template_files;
use crate::stage::PipelineError;

/// The metadata key that lists user partials.
const PARTIALS_KEY: &str = "template-partials";
/// The metadata key that names a user template.
const TEMPLATE_KEY: &str = "template";

/// A staged template: the path to hand to `--template` and the files that make up the directory.
#[derive(Debug)]
pub struct StagedTemplate {
    /// The path of the staged template file.
    pub template: PathBuf,
    /// Every file of the staging directory, as `(path, bytes)`.
    pub files: Vec<(PathBuf, Vec<u8>)>,
}

/// Whether the document supplies its own template or template partials.
///
/// This is the one condition that turns Quarto's defaults for the template off: plan 3.5's KOMA
/// defaulting keys on it, because a user template (or a user partial that may replace the code that
/// reads those defaults) owns the preamble. It is true when `template` is set, or when
/// `template-partials` holds at least one entry.
pub fn has_custom_template(meta: &ConfigValue) -> bool {
    if meta.get(TEMPLATE_KEY).is_some() {
        return true;
    }
    match meta.get(PARTIALS_KEY) {
        Some(v) => v.as_array().is_none_or(|items| !items.is_empty()),
        None => false,
    }
}

/// Stage `vendored` (a flat tree whose main file is `main_template`) into
/// `<temp_root>/<dir_name>/`, then the user's partials and template over it.
///
/// `stage` is the pipeline stage name for errors.
pub fn stage_template(
    stage: &str,
    vendored: &include_dir::Dir<'static>,
    main_template: &str,
    dir_name: &str,
    temp_root: &Path,
    path_ctx: &PathCtx<'_>,
    meta: &ConfigValue,
    runtime: &dyn SystemRuntime,
) -> Result<StagedTemplate, PipelineError> {
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for file in template_files(vendored) {
        entries.insert(
            file.path().to_string_lossy().replace('\\', "/"),
            file.contents().to_vec(),
        );
    }

    // `stageTemplate` copies the format's template first, then the user's partials by basename;
    // the user's `template` replaces the main template.
    for partial in read_partials(stage, meta, path_ctx, runtime)? {
        let Some(file_name) = partial.file_name() else {
            continue;
        };
        let bytes = runtime.file_read(&partial).map_err(|e| {
            PipelineError::stage_error(
                stage,
                format!("failed to read template partial {}: {e}", partial.display()),
            )
        })?;
        entries.insert(file_name.to_string_lossy().into_owned(), bytes);
    }
    if let Some(value) = meta.get(TEMPLATE_KEY) {
        let path = match resolve_config_path(value, path_ctx) {
            Some(ResolvedConfigPath::File(path)) => path,
            Some(ResolvedConfigPath::External(url)) => {
                return Err(PipelineError::stage_error(
                    stage,
                    format!("template {url} is a URL; a template must be a local file"),
                ));
            }
            None => {
                return Err(PipelineError::stage_error(
                    stage,
                    "template must be a path to a file".to_string(),
                ));
            }
        };
        let bytes = runtime.file_read(&path).map_err(|e| {
            PipelineError::stage_error(
                stage,
                format!("failed to read template {}: {e}", path.display()),
            )
        })?;
        entries.insert(main_template.to_string(), bytes);
    }

    let dir = temp_root.join(dir_name);
    let template = dir.join(main_template);
    let files = entries
        .into_iter()
        .map(|(name, bytes)| (dir.join(name), bytes))
        .collect();
    Ok(StagedTemplate { template, files })
}

/// The user's partial files, in order: `readPartials` of Quarto 1. A string value is a one-entry
/// list, each entry resolves against the file that declared it, a glob entry expands to the files
/// it matches (possibly none), and a non-glob entry that is not a file is an error.
fn read_partials(
    stage: &str,
    meta: &ConfigValue,
    path_ctx: &PathCtx<'_>,
    runtime: &dyn SystemRuntime,
) -> Result<Vec<PathBuf>, PipelineError> {
    let Some(value) = meta.get(PARTIALS_KEY) else {
        return Ok(Vec::new());
    };
    let entries: &[ConfigValue] = match value.as_array() {
        Some(items) => items,
        None => std::slice::from_ref(value),
    };
    let mut out = Vec::new();
    for entry in entries {
        let Some(ResolvedConfigPath::File(path)) = resolve_config_path(entry, path_ctx) else {
            continue;
        };
        let raw = entry
            .as_plain_text()
            .unwrap_or_else(|| path.display().to_string());
        if is_glob(&raw) {
            out.extend(expand_glob(&path, runtime));
        } else if runtime
            .path_exists(&path, Some(PathKind::File))
            .unwrap_or(false)
        {
            out.push(path);
        } else {
            return Err(PipelineError::stage_error(
                stage,
                format!(
                    "Template partial {raw} was not found. Please confirm that the path to the file is correct."
                ),
            ));
        }
    }
    Ok(out)
}

/// Whether a path text contains glob syntax (`*`, `?` or a `[` class).
fn is_glob(text: &str) -> bool {
    text.contains(['*', '?', '['])
}

/// Expand `pattern` (an absolute path whose components may be globs) to the files it matches, in
/// sorted order. Each component is matched on its own against a directory listing, so `*` never
/// crosses a separator and a leading dot must be written; `**` is not supported and matches one
/// level like `*`.
fn expand_glob(pattern: &Path, runtime: &dyn SystemRuntime) -> Vec<PathBuf> {
    let options = glob::MatchOptions {
        case_sensitive: true,
        require_literal_separator: true,
        require_literal_leading_dot: true,
    };
    let mut candidates = vec![PathBuf::new()];
    for component in pattern.components() {
        let Component::Normal(name) = component else {
            for c in &mut candidates {
                c.push(component.as_os_str());
            }
            continue;
        };
        let text = name.to_string_lossy();
        if !is_glob(&text) {
            for c in &mut candidates {
                c.push(name);
            }
            continue;
        }
        let Ok(matcher) = glob::Pattern::new(&text) else {
            return Vec::new();
        };
        let mut next = Vec::new();
        for dir in &candidates {
            let Ok(mut listing) = runtime.dir_list(dir) else {
                continue;
            };
            listing.sort();
            next.extend(listing.into_iter().filter(|p| {
                p.file_name()
                    .is_some_and(|n| matcher.matches_with(&n.to_string_lossy(), options))
            }));
        }
        candidates = next;
    }
    candidates
        .into_iter()
        .filter(|p| {
            runtime
                .path_exists(p, Some(PathKind::File))
                .unwrap_or(false)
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

    #[test]
    fn glob_syntax_is_detected() {
        assert!(is_glob("parts/*.tex"));
        assert!(is_glob("part?.tex"));
        assert!(is_glob("part[12].tex"));
        assert!(!is_glob("parts/before-title.tex"));
    }

    /// The one condition plan 3.5 reads: a user `template`, or any `template-partials` entry.
    #[test]
    fn custom_template_condition() {
        assert!(!has_custom_template(&meta_from_yaml("title: T\n")));
        assert!(has_custom_template(&meta_from_yaml("template: my.tex\n")));
        assert!(has_custom_template(&meta_from_yaml(
            "template-partials: [a.tex]\n"
        )));
        assert!(has_custom_template(&meta_from_yaml(
            "template-partials: a.tex\n"
        )));
        assert!(!has_custom_template(&meta_from_yaml(
            "template-partials: []\n"
        )));
    }

    #[test]
    fn reference_copies_are_not_staged() {
        let runtime = quarto_system_runtime::NativeRuntime::new();
        let dir = tempfile::tempdir().unwrap();
        for vendored in [
            crate::pandoc_filters::LATEX_TEMPLATE_DIR,
            crate::pandoc_filters::BEAMER_TEMPLATE_DIR,
        ] {
            let staged = stage_template(
                "test",
                vendored,
                "template.tex",
                "pandoc-tex-template",
                dir.path(),
                &PathCtx {
                    source_context: None,
                    project_dir: dir.path(),
                    document_dir: dir.path(),
                },
                &meta_from_yaml("title: T\n"),
                &runtime,
            )
            .unwrap();
            let names: Vec<_> = staged
                .files
                .iter()
                .filter_map(|(path, _)| path.file_name()?.to_str())
                .collect();
            assert!(names.contains(&"template.tex"));
            for reference in crate::pandoc_filters::TEMPLATE_REFERENCE_COPIES {
                assert!(!names.contains(reference), "{reference} staged");
            }
        }
    }
}
