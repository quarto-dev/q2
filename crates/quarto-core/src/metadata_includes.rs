/*
 * metadata_includes.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * `metadata-files` / `metadata-file` includes as metadata layers (plan 3.2, bd-spb7mobo).
 */

//! Expands `metadata-files` (an array of paths) and `metadata-file` (one path) into layers.
//!
//! [`expand_includes`] runs over the layers [`crate::metadata_layers::collect_metadata_layers`]
//! has built. For each layer that names include files it inserts one layer per readable file
//! immediately below the declaring layer, with the declaring layer's own [`LayerKind`], and
//! removes the two keys from the declaring layer. Because the merge stage and early resolution
//! both consume that collector, both see the includes.
//!
//! The rules (Quarto 1: `config/metadata.ts` `includedMetadata`, with one deliberate change):
//!
//! - `metadata-file` is read first, then each `metadata-files` entry in order; a later file
//!   beats an earlier one.
//! - A file that does not exist or cannot be parsed is skipped (Quarto 1 skips a missing file).
//! - An included file's own `metadata-files` is not followed.
//! - **Precedence.** The declaring layer's own values beat its includes: the contract Quarto 1
//!   documents. (Its code lets the include win over the document's front matter.)
//! - A relative path resolves against the directory of the file that declared it, a leading `/`
//!   against the project root (`claude-notes/designs/path-resolution-model.md`). Quarto 1
//!   resolves every path against the document's directory.
//!
//! The runtime layer (`-M`) is never expanded. A project profile's `metadata-files` is
//! resolved too: profiles are merged into the project layer before this runs, which fixes the
//! asymmetry Quarto 1 documents instead of copying it (`bd-spb7mobo`).

use std::path::{Path, PathBuf};

use quarto_pandoc_types::ConfigValue;
use quarto_system_runtime::SystemRuntime;

use crate::config_paths::{PathCtx, ResolvedConfigPath, resolve_config_path};
use crate::metadata_layers::{LayerKind, MetadataLayer};
use crate::project::{ProjectContext, adjust_paths_to_project_root};

/// The key naming one include file.
pub const METADATA_FILE: &str = "metadata-file";
/// The key naming a list of include files.
pub const METADATA_FILES: &str = "metadata-files";

/// Expand the includes of every layer except the runtime layer.
pub fn expand_includes(
    layers: Vec<MetadataLayer>,
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
) -> Vec<MetadataLayer> {
    let mut out = Vec::with_capacity(layers.len());
    for mut layer in layers {
        if layer.kind != LayerKind::Runtime {
            let included = include_layers(&layer, project, runtime);
            if layer.config.contains_key(METADATA_FILE) || layer.config.contains_key(METADATA_FILES)
            {
                layer.config.remove(METADATA_FILE);
                layer.config.remove(METADATA_FILES);
            }
            out.extend(included);
        }
        out.push(layer);
    }
    out
}

/// The include layers a layer names, lowest precedence first.
fn include_layers(
    layer: &MetadataLayer,
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
) -> Vec<MetadataLayer> {
    let mut named: Vec<&ConfigValue> = Vec::new();
    if let Some(one) = layer.config.get(METADATA_FILE) {
        named.push(one);
    }
    if let Some(list) = layer.config.get(METADATA_FILES) {
        match list.as_array() {
            Some(items) => named.extend(items),
            // A lone string is a one-element list.
            None => named.push(list),
        }
    }
    let ctx = PathCtx {
        source_context: None,
        project_dir: &project.dir,
        document_dir: &layer.base_dir,
    };
    named
        .into_iter()
        .filter_map(|value| {
            let ResolvedConfigPath::File(path) = resolve_config_path(value, &ctx)? else {
                return None;
            };
            read_include(&path, layer, project, runtime)
        })
        .collect()
}

/// Read one include file as a layer of `declaring`'s kind, `None` when it is missing or unreadable.
fn read_include(
    path: &Path,
    declaring: &MetadataLayer,
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
) -> Option<MetadataLayer> {
    use pampa::pandoc::yaml_to_config_value;
    use pampa::utils::diagnostic_collector::DiagnosticCollector;
    use quarto_config::InterpretationContext;

    let content = runtime.file_read_string(path).ok()?;
    let filename = path.to_string_lossy().to_string();
    let yaml = quarto_yaml::parse_file(&content, &filename).ok()?;
    // Front matter reads string scalars as Markdown; every other layer is a config file.
    let context = if declaring.kind == LayerKind::Document {
        InterpretationContext::DocumentMetadata
    } else {
        InterpretationContext::ProjectConfig
    };
    let mut diagnostics = DiagnosticCollector::new();
    let mut config = yaml_to_config_value(yaml, context, &mut diagnostics);
    // Not followed: an included file's own includes.
    config.remove(METADATA_FILE);
    config.remove(METADATA_FILES);
    let base_dir: PathBuf = path
        .parent()
        .map_or_else(|| declaring.base_dir.clone(), Path::to_path_buf);
    // A directory layer's explicit `!path` values are stored in project-root form on arrival
    // (the merge stage does not adjust them again); the other kinds adjust themselves from
    // `base_dir`, as for their declaring layer.
    if declaring.kind == LayerKind::Directory {
        adjust_paths_to_project_root(&mut config, &base_dir, &project.dir);
    }
    Some(MetadataLayer {
        kind: declaring.kind,
        source: Some(path.to_path_buf()),
        config,
        base_dir,
    })
}
