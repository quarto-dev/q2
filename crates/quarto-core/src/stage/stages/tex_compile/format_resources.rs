/*
 * format_resources.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 5.1 of the format-extensions epic: an extension's `format-resources` on the TeX route.
 */

//! An extension's `.cls`, `.sty` and `.bst` files reach the TeX compile through the
//! `latex-input-paths` list (`TEXINPUTS` and `BSTINPUTS`), not through a copy (D47). The
//! directories come from the extension's own parsed bundle, never from merged metadata:
//! the preview server is a shared host, `TexPolicy::cap` replaces the document's
//! `latex-input-paths` there, and a document must not be able to put `/etc` on `TEXINPUTS`
//! through `format-resources`. The extension was installed by the project owner, so the
//! shared-host rule does not apply to it.

use std::path::PathBuf;

use tinytex::CompileRequest;

use crate::extension::Extension;
use crate::pandoc_target::PandocTarget;
use crate::tex_dispatch::TexRoute;

/// One entry of the selected format's `format-resources`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resource {
    /// The entry as the manifest lists it (the text the missing-file error shows).
    pub raw: String,
    /// The entry resolved against the extension directory.
    pub path: PathBuf,
}

/// What a render of the selected format does with `format-resources`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Applies {
    /// The compile applies them (route Ours and Typst; Typst copies in plan 6.2).
    Yes,
    /// Nothing compiles (the output stops at TeX source), so there is nothing to apply or warn about.
    NoCompile,
    /// The route cannot apply them: Q-16-17.
    Unapplied,
}

/// The entries of the selected extension format's `format-resources`.
///
/// The bundle is the one the format lookup picks (`formats[base+modifiers]`, else
/// `formats[base]`, plan 2.1). Globs were expanded when the extension was read; a list in which
/// nothing matched keeps its raw strings, which resolve to files that do not exist. Entries
/// that are not strings are skipped.
pub(crate) fn selected_resources(
    extensions: &[Extension],
    target_format: &str,
    is_book: bool,
) -> Vec<Resource> {
    use crate::metadata_layers::{ExtensionFormatLookup, extension_format_layer};

    let ExtensionFormatLookup::Found(bundle, ext_dir) =
        extension_format_layer(extensions, target_format, is_book)
    else {
        return Vec::new();
    };
    let Some(items) = bundle.get("format-resources").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| item.as_plain_text())
        .map(|raw| {
            let p = PathBuf::from(&raw);
            let path = if p.is_absolute() { p } else { ext_dir.join(p) };
            Resource { raw, path }
        })
        .collect()
}

/// The parent directory of each existing resource, once each, in listed order
/// (`input_paths` is not recursive).
pub(crate) fn input_dirs(resources: &[Resource]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for r in resources.iter().filter(|r| r.path.is_file()) {
        if let Some(parent) = r.path.parent()
            && !dirs.iter().any(|d| d == parent)
        {
            dirs.push(parent.to_path_buf());
        }
    }
    dirs
}

/// Append `dirs` to the request's input paths, skipping any already present. Called right after
/// `TexPolicy::cap`, so the extension's directories survive the shared-host replacement.
pub(crate) fn merge_input_dirs(mut request: CompileRequest, dirs: &[PathBuf]) -> CompileRequest {
    for d in dirs {
        if !request.input_paths.contains(d) {
            request.input_paths.push(d.clone());
        }
    }
    request
}

/// Whether the route the target selects applies `format-resources`.
///
/// Typst copies them (plan 6.2) and the TeX route Ours reads them through `latex-input-paths`.
/// The Pandoc-built TeX route compiles in Pandoc's own temporary directory, and the other
/// formats have no use for them: both warn (Q-16-17). A TeX format that stops at source
/// compiles nothing, so it is silent.
pub(crate) fn applies(target: Option<PandocTarget>) -> Applies {
    match target {
        Some(PandocTarget::Typst) => Applies::Yes,
        Some(PandocTarget::Tex(tex)) => match tex.dispatch.route {
            TexRoute::Ours => Applies::Yes,
            TexRoute::None => Applies::NoCompile,
            TexRoute::Pandoc => Applies::Unapplied,
        },
        Some(PandocTarget::Generic(_)) | None => Applies::Unapplied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension::types::{Contributes, ExtensionId};
    use crate::pandoc_target::TexTarget;
    use crate::stage::stages::tex_compile::{HostTexSettings, TexPolicy};
    use crate::tex_dispatch::{TexDispatch, TexRoute};
    use quarto_pandoc_types::ConfigValue;
    use quarto_source_map::SourceInfo;
    use std::collections::HashMap;
    use tinytex::Config;

    fn s(v: &str) -> ConfigValue {
        ConfigValue::new_string(v, SourceInfo::for_test())
    }

    /// An extension `acme` at `dir` whose `pdf` bundle lists `resources`.
    fn ext(dir: &std::path::Path, resources: &[&str]) -> Extension {
        let bundle = ConfigValue::new_map(
            vec![quarto_pandoc_types::config_value::ConfigMapEntry {
                key: "format-resources".into(),
                key_source: SourceInfo::for_test(),
                value: ConfigValue::new_array(
                    resources.iter().map(|r| s(r)).collect(),
                    SourceInfo::for_test(),
                ),
            }],
            SourceInfo::for_test(),
        );
        let mut formats = HashMap::new();
        formats.insert("pdf".to_string(), bundle);
        Extension {
            id: ExtensionId {
                name: "acme".into(),
                organization: None,
            },
            title: None,
            author: None,
            version: None,
            quarto_required: None,
            path: dir.to_path_buf(),
            contributes: Contributes {
                formats,
                ..Default::default()
            },
        }
    }

    fn tree() -> tempfile::TempDir {
        let t = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(t.path().join("tex/sub")).unwrap();
        std::fs::write(t.path().join("a.cls"), "").unwrap();
        std::fs::write(t.path().join("tex/b.sty"), "").unwrap();
        std::fs::write(t.path().join("tex/c.bst"), "").unwrap();
        std::fs::write(t.path().join("tex/sub/d.sty"), "").unwrap();
        t
    }

    #[test]
    fn dirs_are_the_parent_of_each_listed_file_once() {
        let t = tree();
        let e = ext(
            t.path(),
            &["a.cls", "tex/b.sty", "tex/c.bst", "tex/sub/d.sty"],
        );
        let r = selected_resources(&[e], "acme-pdf", false);
        assert_eq!(r.len(), 4);
        assert_eq!(
            input_dirs(&r),
            vec![
                t.path().to_path_buf(),
                t.path().join("tex"),
                t.path().join("tex/sub")
            ]
        );
    }

    #[test]
    fn a_format_the_extension_lacks_or_a_bare_format_lists_nothing() {
        let t = tree();
        let e = ext(t.path(), &["a.cls"]);
        assert!(selected_resources(&[e.clone()], "acme-html", false).is_empty());
        assert!(selected_resources(&[e], "pdf", false).is_empty());
    }

    #[test]
    fn missing_entries_keep_the_raw_string_and_add_no_directory() {
        let t = tree();
        let e = ext(t.path(), &["res/missing.cls"]);
        let r = selected_resources(&[e], "acme-pdf", false);
        assert_eq!(r[0].raw, "res/missing.cls");
        assert!(input_dirs(&r).is_empty());
    }

    fn request_with(paths: &[&str]) -> CompileRequest {
        let mut r = CompileRequest::default();
        r.input_paths = paths.iter().map(PathBuf::from).collect();
        r
    }

    #[test]
    fn merged_after_the_cap_under_both_policies() {
        let dirs = vec![PathBuf::from("/ext/acme")];
        // Permissive: the document's own paths stay, the extension's are appended.
        let (req, _) = TexPolicy::default().cap(request_with(&["/doc/dir"]), Config::default());
        let req = merge_input_dirs(req, &dirs);
        assert_eq!(
            req.input_paths,
            vec![PathBuf::from("/doc/dir"), PathBuf::from("/ext/acme")]
        );
        // Shared host: the cap replaces the document's paths (here `/etc`) with the host's
        // (none), and the extension's directory is still there afterward.
        let shared = TexPolicy::Shared(HostTexSettings::default());
        let (req, _) = shared.cap(request_with(&["/etc"]), Config::default());
        assert!(req.input_paths.is_empty());
        let req = merge_input_dirs(req, &dirs);
        assert_eq!(req.input_paths, vec![PathBuf::from("/ext/acme")]);
        // No duplicates.
        let req = merge_input_dirs(req, &dirs);
        assert_eq!(req.input_paths.len(), 1);
    }

    #[test]
    fn a_document_set_format_resources_is_not_a_source() {
        // The only source is the extension's own bundle: with no extension installed, nothing
        // is listed whatever the document's merged metadata holds.
        assert!(selected_resources(&[], "acme-pdf", false).is_empty());
    }

    fn tex(route: TexRoute) -> PandocTarget {
        let mut d = TexDispatch::resolve(
            crate::format::FormatIdentifier::Pdf,
            &crate::early::EarlySettings::default(),
        )
        .expect("dispatch");
        d.route = route;
        PandocTarget::Tex(TexTarget::new(d))
    }

    #[test]
    fn routes_that_apply_and_routes_that_warn() {
        assert_eq!(applies(Some(PandocTarget::Typst)), Applies::Yes);
        assert_eq!(applies(Some(tex(TexRoute::Ours))), Applies::Yes);
        assert_eq!(applies(Some(tex(TexRoute::Pandoc))), Applies::Unapplied);
        assert_eq!(applies(Some(tex(TexRoute::None))), Applies::NoCompile);
        assert_eq!(applies(None), Applies::Unapplied);
    }
}
