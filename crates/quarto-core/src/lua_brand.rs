/*
 * lua_brand.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The document's brand for q2's own Lua environments (`quarto.brand`).
 */

//! Fills [`HostBrand`], the data behind `quarto.brand` in filters,
//! shortcodes and lmd cells (GH #1737).
//!
//! Quarto 1 converts brand values inside Lua, through its Typst CSS module
//! for every format, so an HTML filter reading `typography.link.color` gets
//! `rgb("#0066cc")`, Typst syntax. Here the conversion happens once, before
//! Lua runs, and only for Typst. Every other format sees the CSS value as
//! written.
//!
//! Filters after `quarto` on a Pandoc format run inside Pandoc with Quarto
//! 1's own `brand.lua` instead; they read the `brand` filter param
//! ([`crate::pandoc_filters::brand_param`]).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use pampa::lua_options::{HostBrand, HostBrandMode, HostBrandTypography};
use quarto_brand::{ResolvedBrand, typst_color, typst_length};
use quarto_pandoc_types::ConfigValue;
use quarto_sass::BrandModes;
use quarto_source_map::SourceContext;
use quarto_system_runtime::SystemRuntime;
use serde_json::Value;

use crate::config_paths::PathCtx;
use crate::format::{Format, FormatIdentifier};
use crate::pandoc_filters::brand_param::processed_data;
use crate::project::{DocumentInfo, ProjectContext};

/// The brand modes `meta` defines, with a relative `brand:` path resolved
/// against the file that declared it. `Ok(None)` without a brand.
pub fn document_brand_modes(
    meta: &ConfigValue,
    source_context: Option<&SourceContext>,
    project: &ProjectContext,
    document: &DocumentInfo,
    runtime: &dyn SystemRuntime,
) -> Result<Option<BrandModes>, quarto_sass::SassError> {
    let path_ctx = PathCtx::for_document(source_context, &project.dir, &document.input);
    let resolve_path = crate::config_paths::brand_path_resolver(meta, path_ctx);
    quarto_sass::resolve_brand_modes(meta, runtime, &resolve_path)
}

/// `modes` as `quarto.brand` serves them for `format`. Logo paths are
/// relative to `project_dir`, as in Quarto 1.
pub fn host_brand(modes: &BrandModes, project_dir: &Path, format: &Format) -> Arc<HostBrand> {
    let typst = format.identifier == FormatIdentifier::Typst;
    let mode = |brand: &Option<ResolvedBrand>, name: &str| {
        brand
            .as_ref()
            .map(|b| host_brand_mode(b, name, project_dir, typst))
    };
    Arc::new(HostBrand {
        light: mode(&modes.light, "light"),
        dark: mode(&modes.dark, "dark"),
    })
}

fn host_brand_mode(
    resolved: &ResolvedBrand,
    mode: &str,
    project_dir: &Path,
    typst: bool,
) -> HostBrandMode {
    let data = processed_data(resolved, mode, project_dir);
    let color_css: BTreeMap<String, String> = entries(&data["color"])
        .filter_map(|(name, css)| Some((name.clone(), css.as_str()?.to_string())))
        .collect();
    let color = color_css
        .iter()
        .map(|(name, css)| (name.clone(), output_color(css, typst)))
        .collect();

    let base_size = data["typography"]["base"]["size"].as_str();
    let typography = entries(&data["typography"])
        .map(|(slot, options)| {
            let mut out = HostBrandTypography {
                options: options.clone(),
                problems: Vec::new(),
            };
            for key in ["color", "background-color", "size"] {
                let Some(value) = options.get(key).and_then(Value::as_str) else {
                    continue;
                };
                let converted = if key == "size" {
                    output_length(value, base_size, typst)
                } else {
                    // A brand color name, or a CSS color of its own.
                    output_color(&resolved.brand.resolve_color_quiet(value), typst)
                };
                match converted {
                    Ok(v) => out.options[key] = Value::String(v),
                    Err(problem) => {
                        if let Some(map) = out.options.as_object_mut() {
                            map.remove(key);
                        }
                        out.problems.push(format!("`{slot}.{key}`: {problem}"));
                    }
                }
            }
            (slot.clone(), out)
        })
        .collect();

    // `get_logo` finds a size (`small`) or a named image; a size wins.
    let mut logo: BTreeMap<String, Value> = entries(&data["logo"]["images"])
        .map(|(name, image)| (name.clone(), image.clone()))
        .collect();
    for (name, image) in entries(&data["logo"]).filter(|(name, _)| *name != "images") {
        logo.insert(name.clone(), image.clone());
    }

    HostBrandMode {
        color_css,
        color,
        typography,
        logo,
    }
}

fn entries(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

fn output_color(css: &str, typst: bool) -> Result<String, String> {
    if !typst {
        return Ok(css.to_string());
    }
    typst_color(css).ok_or_else(|| format!("`{css}` is not a CSS color"))
}

fn output_length(css: &str, base_size: Option<&str>, typst: bool) -> Result<String, String> {
    if !typst {
        return Ok(css.to_string());
    }
    typst_length(css, base_size).ok_or_else(|| format!("`{css}` is not a length Typst supports"))
}
