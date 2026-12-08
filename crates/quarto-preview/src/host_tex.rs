/*
 * host_tex.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 8.4 of the TeX output epic (D34): the shared-session TeX policy.
 */

//! Which TeX settings a preview document may choose.
//!
//! With `--share`, a guest's document is compiled with TeX on the host's machine. The keys that
//! choose or configure executables ([`HOST_KEYS`]) are therefore honored only from the host's
//! `-M`, captured at startup like the host's record source list. Every other source of them (the
//! request's metadata, which a guest can forge, and the document, directory metadata and project
//! layers) is ignored, with a notice. A non-shared session keeps the ordinary layering; the
//! host's `-M` still reaches the render through the server, so the editor UI (which sends no
//! metadata) honors it too.

use std::path::PathBuf;
use std::sync::RwLock;

use quarto_core::metadata_layers::{
    DocumentLayer, LayerInputs, LayerKind, MetadataLayer, collect_metadata_layers,
};
use quarto_core::project::ProjectContext;
use quarto_core::stage::stages::{HostTexSettings, TexPolicy};
use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_system_runtime::SystemRuntime;
use serde_json::{Map, Value};

/// The metadata keys a shared host owns. `latex-makeindex*` is the key and its `-opt(s)` forms.
pub const HOST_KEYS: &[&str] = &[
    "pdf-engine-opt",
    "pdf-engine-opts",
    "latex-makeindex",
    "latex-makeindex-opt",
    "latex-makeindex-opts",
    "latex-tlmgr-opts",
    "latex-input-paths",
    "latex-auto-install",
];

/// Whether `key` is one of [`HOST_KEYS`].
pub fn is_host_key(key: &str) -> bool {
    HOST_KEYS.contains(&key)
}

/// The host's captured policy for the session.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HostTexPolicy {
    /// `--share` is on: lower layers are ignored and auto-install defaults to off.
    pub shared: bool,
    /// The host-key subset of the host's `-M`, top level and under `format.<name>.`.
    pub overlay: Option<Value>,
    /// The overlay as the values [`TexPolicy::cap`] applies.
    pub settings: HostTexSettings,
}

impl HostTexPolicy {
    /// Capture the host-key subset of the host's `-M` overlay.
    pub fn from_overlay(metadata: Option<&Value>, shared: bool) -> Self {
        let mut subset = Map::new();
        let mut formats = Map::new();
        if let Some(Value::Object(map)) = metadata {
            for (k, v) in map {
                if is_host_key(k) {
                    subset.insert(k.clone(), v.clone());
                }
            }
            if let Some(Value::Object(by_format)) = map.get("format") {
                for (name, v) in by_format {
                    let Value::Object(fmt) = v else { continue };
                    let kept: Map<String, Value> = fmt
                        .iter()
                        .filter(|(k, _)| is_host_key(k))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    if !kept.is_empty() {
                        formats.insert(name.clone(), Value::Object(kept));
                    }
                }
            }
        }
        let settings = settings_of(&subset, formats.values());
        if !formats.is_empty() {
            subset.insert("format".into(), Value::Object(formats));
        }
        Self {
            shared,
            overlay: (!subset.is_empty()).then_some(Value::Object(subset)),
            settings,
        }
    }

    /// The policy the compile stage applies.
    pub fn tex_policy(&self) -> TexPolicy {
        if self.shared {
            TexPolicy::shared(self.settings.clone())
        } else {
            TexPolicy::permissive()
        }
    }

    /// The request's metadata with every host key removed and the host's values set on top.
    pub fn apply(&self, metadata: Option<Value>) -> Option<Value> {
        let stripped = metadata.and_then(strip_host_keys);
        match (&self.overlay, stripped) {
            (None, s) => s,
            (Some(o), None) => Some(o.clone()),
            (Some(o), Some(mut s)) => {
                merge(&mut s, o);
                Some(s)
            }
        }
    }
}

fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get_mut(k) {
                    Some(existing) => merge(existing, v),
                    None => {
                        a.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// `metadata` without any host key, at the top level or under `format.<name>.`. A `format` entry
/// emptied by that disappears; `None` when nothing is left.
pub fn strip_host_keys(metadata: Value) -> Option<Value> {
    let Value::Object(mut map) = metadata else {
        return Some(metadata);
    };
    map.retain(|k, _| !is_host_key(k));
    if let Some(Value::Object(by_format)) = map.get_mut("format") {
        for v in by_format.values_mut() {
            if let Value::Object(fmt) = v {
                fmt.retain(|k, _| !is_host_key(k));
            }
        }
        by_format.retain(|_, v| !matches!(v, Value::Object(m) if m.is_empty()));
    }
    if matches!(map.get("format"), Some(Value::Object(m)) if m.is_empty()) {
        map.remove("format");
    }
    Some(Value::Object(map))
}

fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(items) => items
            .iter()
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect(),
        Value::String(s) => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn settings_of<'a>(
    top: &'a Map<String, Value>,
    formats: impl Iterator<Item = &'a Value>,
) -> HostTexSettings {
    let mut layers: Vec<&Map<String, Value>> = vec![top];
    layers.extend(formats.filter_map(Value::as_object));
    let mut s = HostTexSettings::default();
    for layer in layers {
        let mut opts = strings(layer.get("pdf-engine-opts").unwrap_or(&Value::Null));
        opts.extend(strings(layer.get("pdf-engine-opt").unwrap_or(&Value::Null)));
        if layer.contains_key("pdf-engine-opts") || layer.contains_key("pdf-engine-opt") {
            s.pdf_engine_opts = Some(opts);
        }
        if let Some(v) = layer.get("latex-makeindex").and_then(Value::as_str) {
            s.latex_makeindex = Some(v.to_string());
        }
        let mi_key = ["latex-makeindex-opts", "latex-makeindex-opt"]
            .into_iter()
            .find(|k| layer.contains_key(*k));
        if let Some(k) = mi_key {
            s.latex_makeindex_opts = Some(strings(&layer[k]));
        }
        if let Some(v) = layer.get("latex-tlmgr-opts") {
            s.latex_tlmgr_opts = Some(strings(v));
        }
        if let Some(v) = layer.get("latex-input-paths") {
            s.latex_input_paths = Some(strings(v).into_iter().map(PathBuf::from).collect());
        }
        if let Some(v) = layer.get("latex-auto-install").and_then(Value::as_bool) {
            s.latex_auto_install = Some(v);
        }
    }
    s
}

static HOST_TEX_POLICY: RwLock<Option<HostTexPolicy>> = RwLock::new(None);

/// Set the session's policy: [`crate::run`] does so once, before the server binds.
pub fn set_host_tex_policy(policy: HostTexPolicy) {
    *HOST_TEX_POLICY.write().unwrap_or_else(|e| e.into_inner()) = Some(policy);
}

/// The session's policy; the permissive default until one is set.
pub fn host_tex_policy() -> HostTexPolicy {
    HOST_TEX_POLICY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// A notice for each host key a lower layer sets: that value is ignored in a shared session.
/// `format_names` are the format keys the render reads (`pdf`, `latex`, ...).
pub fn ignored_value_notices(
    project: &ProjectContext,
    document_path: &std::path::Path,
    content: Option<&str>,
    runtime: &dyn SystemRuntime,
) -> Vec<DiagnosticMessage> {
    let document_dir = document_path
        .parent()
        .map_or_else(|| project.dir.clone(), std::path::Path::to_path_buf);
    let text;
    let document = match content {
        Some(c) => DocumentLayer::Content(c),
        None => {
            text = runtime.file_read_string(document_path).unwrap_or_default();
            DocumentLayer::Content(&text)
        }
    };
    let layers = collect_metadata_layers(&LayerInputs {
        project,
        document_path,
        document_dir,
        document,
        extensions: None,
        target_format: None,
        is_book: false,
        runtime,
    });
    let mut notices = Vec::new();
    for layer in layers.iter().filter(|l| l.kind != LayerKind::Runtime) {
        for key in HOST_KEYS {
            let mut hit = layer.config.get(key).is_some();
            if let Some(formats) = layer.config.get("format")
                && let Some(map) = formats.as_map_entries()
            {
                hit |= map.iter().any(|e| e.value.get(key).is_some());
            }
            if hit {
                notices.push(notice(key, layer));
            }
        }
    }
    notices
}

fn layer_name(layer: &MetadataLayer) -> String {
    let file = layer
        .source
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let kind = match layer.kind {
        LayerKind::Document => "the document",
        LayerKind::Directory => "directory metadata",
        LayerKind::Project => "the project file",
        _ => "a configuration layer",
    };
    match file {
        Some(f) => format!("{kind} ({f})"),
        None => kind.to_string(),
    }
}

fn notice(key: &str, layer: &MetadataLayer) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning("TeX setting ignored in a shared preview")
        .problem(format!(
            "`{key}` set in {} is ignored: this preview is shared, so only the host's -M may \
             choose it.",
            layer_name(layer)
        ))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_overlay_keeps_only_host_keys() {
        let m = json!({"title": "x", "latex-auto-install": true,
            "format": {"pdf": {"toc": true, "pdf-engine-opts": ["-a"]}}});
        let p = HostTexPolicy::from_overlay(Some(&m), true);
        assert_eq!(
            p.overlay,
            Some(json!({"latex-auto-install": true,
                "format": {"pdf": {"pdf-engine-opts": ["-a"]}}}))
        );
        assert_eq!(p.settings.latex_auto_install, Some(true));
        assert_eq!(p.settings.pdf_engine_opts, Some(vec!["-a".to_string()]));
    }

    #[test]
    fn pdf_engine_is_not_a_host_key() {
        assert!(!is_host_key("pdf-engine"));
        assert!(!is_host_key("latex-output-dir"));
        assert!(!is_host_key("keep-tex"));
    }

    #[test]
    fn apply_strips_forgeries_and_sets_the_hosts_values() {
        let host = json!({"latex-auto-install": false});
        let p = HostTexPolicy::from_overlay(Some(&host), false);
        let sent = json!({"latex-auto-install": true, "title": "t"});
        assert_eq!(
            p.apply(Some(sent)),
            Some(json!({"latex-auto-install": false, "title": "t"}))
        );
    }
}
