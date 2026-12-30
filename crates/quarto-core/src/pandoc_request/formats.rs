//! The supported-format table and the project-aware format resolver
//! (design: D8). Rust owns both; the host only asks.
//!
//! Three classes (D8.4): the preview can render the format
//! ([`FormatClass::Preview`]), pandoc.wasm can produce it
//! ([`FormatClass::Download`]), or neither ([`FormatClass::Neither`], e.g.
//! `revealjs` is a preview, `latex`/`pdf` are neither).

use std::path::Path;

use quarto_system_runtime::SystemRuntime;
use serde::Serialize;

use crate::format::{Format, FormatIdentifier};
use crate::project::ProjectContext;
pub use crate::tex_dispatch::LATEX_PDF_KEY;

/// The key of the TeX source artifact: a `format: latex` document, and the "LaTeX source" menu row.
pub const LATEX_SOURCE_KEY: &str = "latex";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatClass {
    /// The preview renders it (html, revealjs and their extension variants).
    Preview,
    /// pandoc.wasm can produce it (the rows of [`PANDOC_FORMATS`]).
    Download,
    /// Neither; the host disables the control and names the format.
    Neither,
}

/// One row of the "Download as" table, in menu order.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct PandocFormatInfo {
    /// The key in a document's `format:` map, and what `render_pandoc_request`
    /// takes.
    pub key: &'static str,
    pub label: &'static str,
    /// The downloaded file's extension (no dot). Typst is source only.
    pub extension: &'static str,
    pub mime: &'static str,
    /// Whether `render_pandoc_request` (the browser path, pandoc.wasm) accepts it yet.
    pub available: bool,
    /// Produced by the native render route only (a host with a native TeX): the browser path
    /// refuses it (`available` stays false), the native download route accepts it, and the
    /// resolver classes it [`FormatClass::Download`] only for a host that says it has the native
    /// render (D32, D48). The browser-only host never does.
    pub native_only: bool,
    /// Accepted by `render_pandoc_request` but not offered: the host leaves
    /// it out of the menu, and the resolver classes it [`FormatClass::Neither`],
    /// until the work that finishes it lands. No row is hidden today (`pdf`
    /// was, until host H8).
    pub hidden: bool,
}

pub const PANDOC_FORMATS: &[PandocFormatInfo] = &[
    PandocFormatInfo {
        key: "docx",
        label: "Word (.docx)",
        extension: "docx",
        mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        available: true,
        hidden: false,
        native_only: false,
    },
    PandocFormatInfo {
        key: "odt",
        label: "OpenDocument (.odt)",
        extension: "odt",
        mime: "application/vnd.oasis.opendocument.text",
        available: true,
        hidden: false,
        native_only: false,
    },
    PandocFormatInfo {
        key: "pptx",
        label: "PowerPoint (.pptx)",
        extension: "pptx",
        mime: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        available: true,
        hidden: false,
        native_only: false,
    },
    PandocFormatInfo {
        key: "epub",
        label: "EPUB (.epub)",
        extension: "epub",
        mime: "application/epub+zip",
        available: true,
        hidden: false,
        native_only: false,
    },
    PandocFormatInfo {
        key: "typst",
        label: "Typst source (.typ)",
        extension: "typ",
        mime: "text/plain",
        available: true,
        hidden: false,
        native_only: false,
    },
    // The typst request plus `post: compile_typst` (R4); the host compiles
    // the `.typ` to a PDF (H8).
    PandocFormatInfo {
        key: TYPST_PDF_KEY,
        label: "PDF via Typst (.pdf)",
        extension: "pdf",
        mime: "application/pdf",
        available: true,
        hidden: false,
        native_only: false,
    },
    // The TeX source (`format: latex`, or a TeX format's source artifact). Only the native route
    // renders it, in place beside the source as `q2 render --to latex` does (D33, D44); the
    // browser path refuses it (`available: false`) and the embed shows it in a read-only view (D48).
    PandocFormatInfo {
        key: LATEX_SOURCE_KEY,
        label: "LaTeX source (.tex)",
        extension: "tex",
        mime: "text/plain",
        available: false,
        hidden: false,
        native_only: true,
    },
    // The TeX family's PDF artifact (`TexDispatch`'s `latex-pdf`). Only the native route builds
    // it: pandoc.wasm has no TeX, so the browser path refuses it (`available: false`).
    PandocFormatInfo {
        key: LATEX_PDF_KEY,
        label: "PDF via LaTeX (.pdf)",
        extension: "pdf",
        mime: "application/pdf",
        available: false,
        hidden: false,
        native_only: true,
    },
];

/// The internal key of the "typst compiled to PDF" artifact. Distinct from a document's `format: pdf` (LaTeX).
pub const TYPST_PDF_KEY: &str = "typst-pdf";

pub fn pandoc_format(key: &str) -> Option<&'static PandocFormatInfo> {
    PANDOC_FORMATS.iter().find(|f| f.key == key)
}

/// Which class a `format:` key belongs to, for a host without the native render (the
/// browser-only host): a native-only row is [`FormatClass::Neither`].
pub fn format_class(key: &str) -> FormatClass {
    format_class_for(key, false)
}

/// [`format_class`] for a host that says whether the native render route is available
/// (`native_render`, plan 8.5a): the `q2 preview` embed and viewer set it, so a native-only row
/// (`latex-pdf`) is a [`FormatClass::Download`] there and [`FormatClass::Neither`] elsewhere.
pub fn format_class_for(key: &str, native_render: bool) -> FormatClass {
    if let Some(f) = pandoc_format(key).filter(|f| !f.hidden) {
        return if f.native_only && !native_render {
            FormatClass::Neither
        } else {
            FormatClass::Download
        };
    }
    match Format::from_format_string(key) {
        Ok(f)
            if matches!(
                f.identifier,
                FormatIdentifier::Html | FormatIdentifier::Revealjs | FormatIdentifier::Dashboard
            ) =>
        {
            FormatClass::Preview
        }
        _ => FormatClass::Neither,
    }
}

/// Where a resolved format list came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatSource {
    Document,
    /// The document names none; the `_quarto.yml` `format:` applies.
    Project,
    /// Neither names one: `html`.
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedFormat {
    pub key: String,
    pub class: FormatClass,
    /// The literal file extension a `typst` source download takes when the
    /// document's `output-ext` is not `pdf` (Q1: `output-ext: typst` →
    /// `doc.typst`). `None` means the table row's extension applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// The document's own extension format (`acme-typst`) when `key` is the `typst-pdf` artifact
    /// built from it. The host sends it back as the request's declared format, so the route
    /// builds the extension's Typst format and not the bare `typst` (plan 6.3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedFormats {
    pub source: FormatSource,
    /// In declaration order; the first is the document's own format.
    pub formats: Vec<ResolvedFormat>,
    /// `None` outside a book project (serialized as `null`).
    pub book: Option<BookResolution>,
}

/// What the menu needs to know about a book before the first click (R9): the
/// host fetches the capture blobs for `chapters`, and offers "Download book"
/// when `chapter` is true.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BookResolution {
    /// The file-bearing chapters in book order, as sidecar keys
    /// ([`super::captures::sidecar_key`]: `/`-normalized, relative to the VFS
    /// project root; the keys of `capturesByPath`).
    pub chapters: Vec<String>,
    /// The document is one of `chapters`.
    pub chapter: bool,
}

/// Pure resolution through [`crate::format_resolution`]: Quarto 1's key-list
/// rule over the document's front matter, the `_metadata.yml` chain and the
/// project's `format:`; `html` when none declares one. The selected format
/// comes first, then the other declared keys in order.
///
/// `location` is the document's project and runtime, when it has them: the
/// project's `format:` is the project's formats, `_metadata.yml` and the
/// runtime layer (a scalar `format`) take part, and `output-ext` is read from
/// every metadata layer. Without one only the document's own front matter is
/// consulted. The request is for a chapter, the browser preview's scope.
/// `requested` is the session's `--to` (the live viewer's): it wins over the
/// document and the project (FR2), and is why the first key can name a format
/// no layer declares.
///
/// The `typst-pdf` and `latex-pdf` artifact keys mean "the document's own format as a PDF": the
/// first declared format, bare or an installed extension's (`<ext>-typst`, `<ext>-pdf`), so only
/// the first entry may claim one. A key naming an uninstalled extension claims neither.
///
/// The `typst-pdf` key is the internal "typst compiled to PDF" artifact, never
/// something a document may name: a `typst` document resolves to it (the
/// default `output-ext`) or to the `typst`-source key with its literal
/// extension (any other `output-ext`, as in Q1). A declared TeX format (`pdf`,
/// `latex`, `beamer`, `context`) resolves through [`crate::tex_dispatch::TexDispatch`] to
/// the artifact key `latex-pdf` (a PDF build) or the writer's source key (`output-ext` other
/// than `pdf`, `latex`, `context`); none is in the table ([`FormatClass::Neither`]).
pub fn resolve_formats(
    content: &str,
    location: Option<crate::early::DocumentLocation<'_>>,
    requested: Option<&str>,
) -> ResolvedFormats {
    resolve_formats_with(content, location, requested, false)
}

/// [`resolve_formats`] for a host that says whether the native render route is available
/// (`native_render`; see [`format_class_for`]).
pub fn resolve_formats_with(
    content: &str,
    location: Option<crate::early::DocumentLocation<'_>>,
    requested: Option<&str>,
    native_render: bool,
) -> ResolvedFormats {
    use crate::format_resolution::{
        FormatInputs, FormatResolution, ScopeRequest, format_keys_of, resolve_document_format,
        select_formats,
    };
    use crate::metadata_layers::LayerKind;

    let resolution: FormatResolution = match location {
        Some(l) => resolve_document_format(
            l.project,
            l.path,
            Some(content),
            &ScopeRequest::chapter(),
            requested,
            l.runtime,
        ),
        None => {
            let document_keys = crate::metadata_layers::document_layer_from_content(content)
                .get("format")
                .map(format_keys_of)
                .unwrap_or_default();
            select_formats(FormatInputs {
                document_keys: &document_keys,
                cli_to: requested,
                ..Default::default()
            })
            .into()
        }
    };
    let source = match resolution.source {
        Some(LayerKind::Document | LayerKind::Directory) => FormatSource::Document,
        Some(_) => FormatSource::Project,
        None => FormatSource::Default,
    };
    let selected = resolution.key.clone();
    // The document's extensions, discovered once and only if a format below needs early
    // resolution (plan 3.1a, G2): most keys (`html`, `revealjs`) never read them.
    let extensions = std::cell::OnceCell::new();
    let others = resolution.all_keys.iter().filter(|k| **k != selected);
    let keys: Vec<String> = std::iter::once(selected.clone())
        .chain(others.cloned())
        .collect();
    ResolvedFormats {
        source,
        formats: keys
            .into_iter()
            .enumerate()
            .map(|(i, declared)| {
                let resolved =
                    resolve_declared(&declared, content, location, native_render, &extensions);
                // `typst-pdf` and `latex-pdf` render the document's own (first) format. A later
                // extension format of that family would download the bare format's PDF, and a
                // bare format after an extension's would download the extension's, so neither
                // may claim the key.
                let is_extension_of_key = |key: &str, candidate: &str| {
                    let family = match key {
                        TYPST_PDF_KEY => FormatIdentifier::Typst,
                        LATEX_PDF_KEY => {
                            return is_extension_tex_family(candidate, location, &extensions);
                        }
                        _ => return false,
                    };
                    extension_format(candidate, || discovered_extensions(location, &extensions))
                        .is_some_and(|f| f.identifier == family)
                };
                let wrong_pdf = i > 0
                    && resolved.key != declared
                    && (is_extension_of_key(&resolved.key, &declared)
                        || is_extension_of_key(&resolved.key, &selected));
                if wrong_pdf {
                    return ResolvedFormat {
                        key: declared,
                        class: FormatClass::Neither,
                        extension: None,
                        declared: None,
                    };
                }
                resolved
            })
            .collect(),
        book: None,
    }
}

/// Whether `key` is an extension's TeX-family format (`<ext>-pdf`, `<ext>-beamer`, ...).
fn is_extension_tex_family(
    key: &str,
    location: Option<crate::early::DocumentLocation<'_>>,
    cell: &std::cell::OnceCell<Vec<crate::extension::Extension>>,
) -> bool {
    extension_format(key, || discovered_extensions(location, cell))
        .is_some_and(|f| crate::tex_dispatch::is_tex_family(f.identifier))
}

fn resolve_declared(
    declared: &str,
    content: &str,
    location: Option<crate::early::DocumentLocation<'_>>,
    native_render: bool,
    extensions: &std::cell::OnceCell<Vec<crate::extension::Extension>>,
) -> ResolvedFormat {
    let discovered = || discovered_extensions(location, extensions);
    // The artifact key is never a document's own format.
    if declared == TYPST_PDF_KEY {
        return ResolvedFormat {
            key: declared.to_string(),
            class: FormatClass::Neither,
            extension: None,
            declared: None,
        };
    }
    // An extension's Typst format (`<ext>-typst`) is the same artifact on every host: the browser
    // request carries the document's declared format, so the route builds the extension's
    // template and partials (plan 6.3).
    let is_extension_typst = extension_format(declared, discovered)
        .is_some_and(|f| f.identifier == FormatIdentifier::Typst);
    if declared == "typst" || is_extension_typst {
        let ext = crate::early::resolve(location, content, Some(declared), discovered()).output_ext;
        return if crate::output_ext::is_typst_compile_ext(ext.as_deref()) {
            ResolvedFormat {
                key: TYPST_PDF_KEY.to_string(),
                class: FormatClass::Download,
                extension: None,
                declared: is_extension_typst.then(|| declared.to_string()),
            }
        } else {
            ResolvedFormat {
                key: "typst".to_string(),
                class: FormatClass::Download,
                extension: ext,
                declared: is_extension_typst.then(|| declared.to_string()),
            }
        };
    }
    // A TeX-family format resolves through the dispatch (plan 2.2): the artifact key is
    // `latex-pdf` for a PDF build and the writer's source key otherwise. Only the native route
    // builds `latex-pdf` (a host with `native_render` classes it `Download`); no host builds the
    // source keys through this table, so those stay `Neither`.
    // An extension's TeX format (`<ext>-pdf`) is the same artifact to a host that renders
    // natively, as `<ext>-typst` is; the browser route has no extension templates.
    let tex_id = FormatIdentifier::try_from(declared).ok().or_else(|| {
        native_render
            .then(|| extension_format(declared, discovered))
            .flatten()
            .map(|f| f.identifier)
    });
    if let Some(id) = tex_id
        && crate::tex_dispatch::is_tex_family(id)
    {
        let early = crate::early::resolve(location, content, Some(declared), discovered());
        // An invalid combination keeps the declared key; the render reports the `tex` error.
        let key = crate::tex_dispatch::TexDispatch::resolve(id, &early)
            .map_or(declared, |d| d.artifact_key);
        // Only the PDF artifact renders the extension's format. An extension's `latex` source
        // key would render the bare format, so it is left as the unclassified key it was.
        if FormatIdentifier::try_from(declared).is_ok() || key == LATEX_PDF_KEY {
            return ResolvedFormat {
                key: key.to_string(),
                class: format_class_for(key, native_render),
                extension: None,
                declared: None,
            };
        }
    }
    ResolvedFormat {
        key: declared.to_string(),
        class: format_class(declared),
        extension: None,
        declared: None,
    }
}

/// The resolved [`Format`] of `key` when `key` names an extension's format (`<ext>-typst`,
/// `<ext>-pdf`, ...), or `None` for a built-in format and for an unrecognized key.
///
/// `discovered` yields the document's discovered extensions, and is called only when `key`
/// parses as an extension's format. `None` means nothing could be discovered (no location),
/// so the name alone decides. `Some` means the extension must be among them: a key naming an
/// uninstalled extension (`nosuch-typst`) is not an extension format, so it never claims the
/// `typst-pdf` or `latex-pdf` artifact (plan 3.3).
pub fn extension_format<'a>(
    key: &str,
    discovered: impl FnOnce() -> Option<&'a [crate::extension::Extension]>,
) -> Option<Format> {
    let format = Format::from_format_string(key).ok()?;
    let name = format.extension_name.as_deref()?;
    match discovered() {
        None => Some(format),
        Some(extensions) => extensions
            .iter()
            .any(|e| e.id.name == name)
            .then_some(format),
    }
}

/// The document's discovered extensions, discovered once into `cell` on first use. `None`
/// without a location (no project, so nothing to discover from).
fn discovered_extensions<'a>(
    location: Option<crate::early::DocumentLocation<'_>>,
    cell: &'a std::cell::OnceCell<Vec<crate::extension::Extension>>,
) -> Option<&'a [crate::extension::Extension]> {
    let l = location?;
    Some(
        cell.get_or_init(|| {
            crate::extension::discover_document_extensions(l.path, l.project, l.runtime).extensions
        })
        .as_slice(),
    )
}

/// [`resolve_formats`] for a document at `path`, with the surrounding
/// project (`_quarto.yml`) found through [`ProjectContext::discover`].
pub fn resolve_document_formats(
    path: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<ResolvedFormats, String> {
    let content = runtime
        .file_read_string(path)
        .map_err(|e| format!("Failed to read file: {e}"))?;
    let project = ProjectContext::discover(path, runtime)
        .map_err(|e| format!("Failed to discover project context: {e}"))?;
    Ok(resolve_document_formats_in(
        &project, path, &content, runtime, None,
    ))
}

/// [`resolve_document_formats`] over a project the caller already holds (a
/// cached discovery) and the document text to read (an editor buffer, which
/// wins over whatever the runtime holds for `path`).
pub fn resolve_document_formats_in(
    project: &ProjectContext,
    path: &Path,
    content: &str,
    runtime: &dyn SystemRuntime,
    requested: Option<&str>,
) -> ResolvedFormats {
    resolve_document_formats_in_with(project, path, content, runtime, requested, false)
}

/// [`resolve_document_formats_in`] for a host that says whether the native render route is
/// available (`native_render`; see [`format_class_for`]).
pub fn resolve_document_formats_in_with(
    project: &ProjectContext,
    path: &Path,
    content: &str,
    runtime: &dyn SystemRuntime,
    requested: Option<&str>,
    native_render: bool,
) -> ResolvedFormats {
    let mut resolved = resolve_formats_with(
        content,
        Some(crate::early::DocumentLocation {
            project,
            runtime,
            path,
        }),
        requested,
        native_render,
    );
    if project.project_kind() == crate::project::ProjectKind::Book {
        // Membership compares against the project's absolute file list, and the hub client asks with the
        // project-relative path it shows in its file tree.
        let active = runtime
            .canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf());
        resolved.book = Some(book_resolution(project, &active, runtime));
    }
    resolved
}

/// The format the live preview renders `key` with, or `None` when the preview
/// does not render it through the React pipeline (the full-DOM renderer, a
/// download or nothing takes it): `html` previews as `q2-preview`, `revealjs`
/// and the buildable `q2-*` pseudo-formats as themselves, `dashboard` as
/// `q2-dashboard`, `q2-html-render` is the
/// explicit opt-out. The Rust half of the hub-client's former `getQ2Format`.
pub fn preview_pseudo_format(key: &str) -> Option<String> {
    match key {
        "q2-html-render" => None,
        "html" => Some("q2-preview".to_string()),
        "emiljs" => Some("q2-emiljs".to_string()),
        "dashboard" => Some("q2-dashboard".to_string()),
        // A `q2-*` key previews as itself only when the pipeline can build
        // it (the gate `format_class` uses); a partial or misspelt key is
        // `None`, like any unknown key (bd-luoo7qgu).
        k if k.starts_with("q2-") && Format::from_format_string(k).is_ok() => Some(k.to_string()),
        "revealjs" => Some("revealjs".to_string()),
        _ => None,
    }
}

/// Computed without Pass 1 from the book's file list alone. A broken list
/// (`Q-5-34`, `Q-5-35`, `Q-5-36`) degrades to "not a chapter" rather than
/// failing the resolver; the export reports that error when a book download
/// is asked for.
fn book_resolution(
    project: &ProjectContext,
    path: &Path,
    runtime: &dyn SystemRuntime,
) -> BookResolution {
    let Ok(files) = crate::project::book::book_chapter_files(project, runtime) else {
        return BookResolution {
            chapters: Vec::new(),
            chapter: false,
        };
    };
    let chapters: Vec<String> = files
        .iter()
        .map(|f| super::captures::sidecar_key(runtime, &project.dir.join(f)))
        .collect();
    let chapter = crate::project::book::book_membership(project, path, runtime)
        .is_ok_and(|m| m.active_is_chapter);
    BookResolution { chapter, chapters }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_the_download_formats_in_menu_order_and_none_hidden() {
        let keys: Vec<_> = PANDOC_FORMATS.iter().map(|f| f.key).collect();
        assert_eq!(
            keys,
            [
                "docx",
                "odt",
                "pptx",
                "epub",
                "typst",
                "typst-pdf",
                "latex",
                "latex-pdf"
            ]
        );
        let hidden: Vec<_> = PANDOC_FORMATS
            .iter()
            .filter(|f| f.hidden)
            .map(|f| f.key)
            .collect();
        assert!(hidden.is_empty(), "{hidden:?}");
        assert!(PANDOC_FORMATS.iter().all(|f| !f.mime.is_empty()));
    }

    /// Plan 8.5a: `latex-pdf` is a row the native route produces and pandoc.wasm does not.
    #[test]
    fn the_latex_pdf_row_is_native_only_and_not_available() {
        let row = pandoc_format("latex-pdf").expect("row");
        assert_eq!(
            (row.label, row.extension, row.mime),
            ("PDF via LaTeX (.pdf)", "pdf", "application/pdf")
        );
        assert!(row.native_only && !row.available && !row.hidden);
        // The existing rows are unchanged: available, and none native-only.
        for f in PANDOC_FORMATS
            .iter()
            .filter(|f| f.key != "latex-pdf" && f.key != "latex")
        {
            assert!(f.available && !f.native_only, "{}", f.key);
        }
        let typst_pdf = pandoc_format("typst-pdf").unwrap();
        assert!(typst_pdf.available && !typst_pdf.native_only);
    }

    #[test]
    fn a_native_only_row_is_a_download_only_with_the_host_capability() {
        assert_eq!(format_class("latex-pdf"), FormatClass::Neither);
        assert_eq!(format_class_for("latex-pdf", false), FormatClass::Neither);
        assert_eq!(format_class_for("latex-pdf", true), FormatClass::Download);
        // The capability changes nothing else.
        for key in ["docx", "typst-pdf"] {
            assert_eq!(format_class_for(key, true), FormatClass::Download, "{key}");
        }
        for key in ["html", "revealjs"] {
            assert_eq!(format_class_for(key, true), FormatClass::Preview, "{key}");
        }
        for key in ["context", "no-such-format"] {
            assert_eq!(format_class_for(key, true), FormatClass::Neither, "{key}");
        }
    }

    /// Plan 8.9 (D48): the `latex` source row is native-only like `latex-pdf`.
    #[test]
    fn the_latex_source_row_is_native_only() {
        let row = pandoc_format("latex").expect("a latex row");
        assert!(row.native_only && !row.available && !row.hidden);
        assert_eq!((row.extension, row.label), ("tex", "LaTeX source (.tex)"));
        assert_eq!(format_class("latex"), FormatClass::Neither);
        assert_eq!(format_class_for("latex", false), FormatClass::Neither);
        assert_eq!(format_class_for("latex", true), FormatClass::Download);
    }

    #[test]
    fn the_resolver_classes_latex_pdf_by_capability() {
        let doc = "---\nformat: pdf\n---\n";
        let off = resolve_formats(doc, None, None);
        assert_eq!(
            (off.formats[0].key.as_str(), off.formats[0].class),
            ("latex-pdf", FormatClass::Neither)
        );
        let on = resolve_formats_with(doc, None, None, true);
        assert_eq!(
            (on.formats[0].key.as_str(), on.formats[0].class),
            ("latex-pdf", FormatClass::Download)
        );
        // A TeX source key is a download with the capability (plan 8.9) and `neither` without.
        let src = resolve_formats_with("---\nformat: latex\n---\n", None, None, true);
        assert_eq!(
            (src.formats[0].key.as_str(), src.formats[0].class),
            ("latex", FormatClass::Download)
        );
        let src = resolve_formats("---\nformat: latex\n---\n", None, None);
        assert_eq!(
            (src.formats[0].key.as_str(), src.formats[0].class),
            ("latex", FormatClass::Neither)
        );
        // Typst is unchanged.
        let typst = resolve_formats_with("---\nformat: typst\n---\n", None, None, true);
        assert_eq!(
            (typst.formats[0].key.as_str(), typst.formats[0].class),
            ("typst-pdf", FormatClass::Download)
        );
    }

    #[test]
    fn the_native_only_flag_is_serialized() {
        let json = serde_json::to_value(pandoc_format("latex-pdf").unwrap()).unwrap();
        assert_eq!(json["native_only"], true);
        let json = serde_json::to_value(pandoc_format("docx").unwrap()).unwrap();
        assert_eq!(json["native_only"], false);
    }

    #[test]
    fn classes_follow_d8() {
        for key in ["docx", "odt", "pptx", "epub", "typst", "typst-pdf"] {
            assert_eq!(format_class(key), FormatClass::Download, "{key}");
        }
        for key in ["html", "revealjs", "acm-html", "q2-preview", "dashboard"] {
            assert_eq!(format_class(key), FormatClass::Preview, "{key}");
        }
        for key in ["latex", "opendocument", "no-such-format", "my-docx"] {
            // `latex` is a native-only row: `neither` without the host capability (plan 8.9).
            assert_eq!(format_class(key), FormatClass::Neither, "{key}");
        }
    }

    #[test]
    fn the_preview_pseudo_format_follows_the_react_rule() {
        assert_eq!(preview_pseudo_format("html").as_deref(), Some("q2-preview"));
        assert_eq!(
            preview_pseudo_format("revealjs").as_deref(),
            Some("revealjs")
        );
        assert_eq!(
            preview_pseudo_format("q2-slides").as_deref(),
            Some("q2-slides")
        );
        assert_eq!(
            preview_pseudo_format("dashboard").as_deref(),
            Some("q2-dashboard")
        );
        // The buildable `q2-*` pseudo-formats preview as themselves.
        for key in [
            "q2-preview",
            "q2-debug",
            "q2-sandboxed-preview",
            "q2-slides",
            "q2-dashboard",
        ] {
            assert_eq!(preview_pseudo_format(key).as_deref(), Some(key), "{key}");
        }
        assert_eq!(preview_pseudo_format("q2-html-render"), None);
        // A `q2-*` key the pipeline cannot build — a partial key while
        // typing (`q2-s`) or a misspelling — is `None`, like any unknown
        // key (bd-luoo7qgu).
        for key in ["q2-s", "q2-bogus", "typst-pdf", "docx", "acm-html", "latex"] {
            assert_eq!(preview_pseudo_format(key), None, "{key}");
        }
    }

    fn keys(r: &ResolvedFormats) -> Vec<&str> {
        r.formats.iter().map(|f| f.key.as_str()).collect()
    }

    /// F8: the requested format (`q2 preview --to`) wins over the document's
    /// own `format:`, and over a document that names none.
    #[test]
    fn the_requested_format_wins_over_the_document() {
        let r = resolve_formats("---\nformat: html\n---\n", None, Some("typst"));
        assert_eq!(keys(&r)[0], "typst-pdf", "{r:?}");
        let r = resolve_formats("# no front matter\n", None, Some("typst"));
        assert_eq!(keys(&r)[0], "typst-pdf", "{r:?}");
        let r = resolve_formats("# no front matter\n", None, Some("revealjs"));
        assert_eq!(keys(&r)[0], "revealjs", "{r:?}");
        // Not asked: unchanged.
        let r = resolve_formats("---\nformat: html\n---\n", None, None);
        assert_eq!(keys(&r)[0], "html");
    }

    #[test]
    fn the_first_key_of_a_format_map_comes_first() {
        let r = resolve_formats(
            "---\nformat:\n  docx: default\n  html: default\n---\n",
            None,
            None,
        );
        assert_eq!(r.source, FormatSource::Document);
        assert_eq!(keys(&r), ["docx", "html"]);
        assert_eq!(r.formats[0].class, FormatClass::Download);
    }

    #[test]
    fn a_string_format_and_no_format() {
        let r = resolve_formats("---\nformat: pptx\n---\n", None, None);
        assert_eq!(keys(&r), ["pptx"]);
        let r = resolve_formats("# no front matter\n", None, None);
        assert_eq!(r.source, FormatSource::Default);
        assert_eq!(keys(&r), ["html"]);
    }

    #[test]
    fn an_unknown_format_is_neither() {
        let r = resolve_formats("---\nformat: nonsense\n---\n", None, None);
        assert_eq!(r.formats[0].class, FormatClass::Neither);
    }
}

#[cfg(test)]
mod output_ext_tests {
    use super::*;

    /// `<ext>-typst` previews as a PDF on every host: the browser route resolves the document's
    /// declared format, so the extension's template and partials apply (plan 6.3).
    #[test]
    fn an_extension_typst_format_is_a_pdf_for_every_host() {
        let doc = "---\nformat: acme-typst\n---\n";
        let native = resolve_formats_with(doc, None, None, true)
            .formats
            .remove(0);
        assert_eq!(
            (native.key.as_str(), native.class),
            (TYPST_PDF_KEY, FormatClass::Download)
        );
        let browser = first(doc);
        assert_eq!(
            (browser.key.as_str(), browser.class),
            (TYPST_PDF_KEY, FormatClass::Download)
        );
        assert_eq!(browser.declared.as_deref(), Some("acme-typst"));
        let other = resolve_formats_with("---\nformat: acme-html\n---\n", None, None, true)
            .formats
            .remove(0);
        assert_eq!(other.key, "acme-html");
    }

    /// The `typst-pdf` artifact renders the document's own (first) format, so only the first
    /// entry may claim it. A later `<ext>-typst` would download a plain-Typst PDF.
    #[test]
    fn a_later_extension_typst_format_is_not_a_pdf_download() {
        let doc = "---\nformat:\n  html: default\n  acme-typst: default\n---\n";
        let formats = resolve_formats_with(doc, None, None, true).formats;
        let acme = formats.iter().find(|f| f.key == "acme-typst");
        assert!(
            acme.is_some_and(|f| f.class == FormatClass::Neither),
            "the later extension entry must stay `Neither`: {formats:?}"
        );
        assert!(
            formats.iter().all(|f| f.key != TYPST_PDF_KEY),
            "{formats:?}"
        );
    }

    /// With an extension format first, `typst-pdf` is that format's PDF; a later plain
    /// `typst` must not also claim the key, or its download would return the extension PDF.
    #[test]
    fn a_plain_typst_after_an_extension_typst_does_not_claim_the_pdf_key() {
        let doc = "---\nformat:\n  acme-typst: default\n  typst: default\n---\n";
        let formats = resolve_formats_with(doc, None, None, true).formats;
        let claims = formats.iter().filter(|f| f.key == TYPST_PDF_KEY).count();
        assert_eq!(claims, 1, "{formats:?}");
        assert_eq!(formats[0].key, TYPST_PDF_KEY, "{formats:?}");
    }

    /// `<ext>-pdf` (an extension's LaTeX format) is the `latex-pdf` artifact to a native host, as
    /// `<ext>-typst` is `typst-pdf`; the browser route cannot build it.
    #[test]
    fn an_extension_pdf_format_is_a_pdf_for_a_native_host() {
        let doc = "---\nformat: acme-pdf\n---\n";
        let native = resolve_formats_with(doc, None, None, true)
            .formats
            .remove(0);
        assert_eq!(
            (native.key.as_str(), native.class),
            (LATEX_PDF_KEY, FormatClass::Download)
        );
        let browser = first(doc);
        assert_eq!(
            (browser.key.as_str(), browser.class),
            ("acme-pdf", FormatClass::Neither)
        );
    }

    /// `latex-pdf` renders the document's own (first) format, so a later `<ext>-pdf` or a plain
    /// `pdf` after an extension's cannot claim it (the `typst-pdf` rule, for the TeX family).
    #[test]
    fn only_the_first_format_may_claim_latex_pdf_when_an_extension_is_involved() {
        let later = "---\nformat:\n  html: default\n  acme-pdf: default\n---\n";
        let formats = resolve_formats_with(later, None, None, true).formats;
        assert!(
            formats
                .iter()
                .any(|f| f.key == "acme-pdf" && f.class == FormatClass::Neither),
            "{formats:?}"
        );
        assert!(
            formats.iter().all(|f| f.key != LATEX_PDF_KEY),
            "{formats:?}"
        );

        let plain_after = "---\nformat:\n  acme-pdf: default\n  pdf: default\n---\n";
        let formats = resolve_formats_with(plain_after, None, None, true).formats;
        let claims = formats.iter().filter(|f| f.key == LATEX_PDF_KEY).count();
        assert_eq!(claims, 1, "{formats:?}");
        assert_eq!(formats[0].key, LATEX_PDF_KEY, "{formats:?}");
    }

    /// Plan 3.3: "an extension format" is decided from the resolved `Format` and the discovered
    /// extensions, not from the name alone: the same string is an extension format when the
    /// extension is installed and is not when it is not.
    #[test]
    fn an_extension_format_needs_its_extension_to_be_discovered() {
        use crate::metadata_layers::test_runtime::MetaRuntime;
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::write(root.join("_quarto.yml"), "project:\n  type: default\n").unwrap();
        let ext = root.join("_extensions").join("acme");
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(
            ext.join("_extension.yml"),
            "title: Acme\ncontributes:\n  formats:\n    typst:\n      output-ext: pdf\n    pdf:\n      toc: false\n",
        )
        .unwrap();
        let runtime = MetaRuntime::new(None);
        let project = ProjectContext::discover(&root, &runtime).unwrap();
        let doc = root.join("doc.qmd");
        let resolve = |format: &str| {
            let content = format!("---\nformat: {format}\n---\n");
            std::fs::write(&doc, &content).unwrap();
            resolve_formats_with(
                &content,
                Some(crate::early::DocumentLocation {
                    project: &project,
                    runtime: &runtime,
                    path: &doc,
                }),
                None,
                true,
            )
            .formats
            .remove(0)
        };
        let installed = resolve("acme-typst");
        assert_eq!(
            (installed.key.as_str(), installed.class),
            (TYPST_PDF_KEY, FormatClass::Download)
        );
        let missing = resolve("nosuch-typst");
        assert_eq!(
            (missing.key.as_str(), missing.class),
            ("nosuch-typst", FormatClass::Neither)
        );
        let installed = resolve("acme-pdf");
        assert_eq!(installed.key, LATEX_PDF_KEY);
        let missing = resolve("nosuch-pdf");
        assert_eq!(
            (missing.key.as_str(), missing.class),
            ("nosuch-pdf", FormatClass::Neither)
        );
    }

    /// The query itself: with no discovery (no location) the name decides; with one, the
    /// extension must be among the discovered.
    #[test]
    fn the_extension_format_query_checks_discovered_extensions() {
        assert!(extension_format("acme-typst", || None).is_some());
        assert!(extension_format("typst", || None).is_none());
        assert!(extension_format("nonsense", || None).is_none());
        assert!(extension_format("acme-typst", || Some(&[])).is_none());
        let acme = crate::extension::Extension {
            id: crate::extension::ExtensionId::new("acme"),
            title: None,
            author: None,
            version: None,
            quarto_required: None,
            path: std::path::PathBuf::new(),
            contributes: Default::default(),
        };
        let f = extension_format("acme-typst", || Some(std::slice::from_ref(&acme))).unwrap();
        assert_eq!(f.extension_name.as_deref(), Some("acme"));
        assert_eq!(f.identifier, FormatIdentifier::Typst);
        assert!(extension_format("other-typst", || Some(std::slice::from_ref(&acme))).is_none());
    }

    fn first(content: &str) -> ResolvedFormat {
        resolve_formats(content, None, None).formats.remove(0)
    }

    #[test]
    fn typst_defaults_to_the_pdf_chain() {
        for doc in [
            "---\nformat: typst\n---\n",
            "---\nformat: typst\noutput-ext: pdf\n---\n",
        ] {
            let f = first(doc);
            assert_eq!(
                (f.key.as_str(), f.class),
                ("typst-pdf", FormatClass::Download)
            );
            assert_eq!(f.extension, None);
        }
    }

    #[test]
    fn typst_with_another_output_ext_is_the_source_download_with_that_extension() {
        for (doc, ext) in [
            ("---\nformat: typst\noutput-ext: typ\n---\n", "typ"),
            (
                "---\nformat:\n  typst:\n    output-ext: typst\n---\n",
                "typst",
            ),
        ] {
            let f = first(doc);
            assert_eq!((f.key.as_str(), f.class), ("typst", FormatClass::Download));
            assert_eq!(f.extension.as_deref(), Some(ext));
        }
    }

    /// Characterization (plan 1.1): with a project location the project's
    /// `output-ext` is seen; without one, the document's front matter only.
    #[test]
    fn project_output_ext_is_seen_only_with_a_location() {
        use crate::metadata_layers::test_runtime::MetaRuntime;
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::write(
            root.join("_quarto.yml"),
            "project:\n  type: default\noutput-ext: typ\n",
        )
        .unwrap();
        let doc = root.join("doc.qmd");
        let content = "---\nformat: typst\n---\n";
        std::fs::write(&doc, content).unwrap();
        let runtime = MetaRuntime::new(None);
        let project = ProjectContext::discover(&root, &runtime).unwrap();
        let with = resolve_formats(
            content,
            Some(crate::early::DocumentLocation {
                project: &project,
                runtime: &runtime,
                path: &doc,
            }),
            None,
        );
        assert_eq!(
            (
                with.formats[0].key.as_str(),
                with.formats[0].extension.as_deref()
            ),
            ("typst", Some("typ"))
        );
        let without = resolve_formats(content, None, None);
        assert_eq!(without.formats[0].key, "typst-pdf");
    }

    /// Plan 2.2: a declared TeX format resolves through `TexDispatch`: a PDF build is the
    /// artifact key `latex-pdf`, a build that stops at the source keeps the writer's key.
    /// The browser-only host cannot build any of them, so the class stays `Neither`.
    #[test]
    fn a_documents_own_pdf_format_is_neither() {
        let f = first("---\nformat: pdf\n---\n");
        assert_eq!(
            (f.key.as_str(), f.class),
            ("latex-pdf", FormatClass::Neither)
        );
    }

    #[test]
    fn declared_tex_formats_resolve_to_dispatch_keys() {
        for (yaml, key) in [
            ("format: pdf", "latex-pdf"),
            ("format: beamer", "latex-pdf"),
            ("format: latex", "latex"),
            ("format: context", "context"),
            ("format:\n  pdf:\n    output-ext: tex", "latex"),
            (
                "format:\n  pdf:\n    pdf-engine: context\n    output-ext: tex",
                "context",
            ),
            ("format:\n  beamer:\n    output-ext: tex", "beamer"),
            ("format:\n  pdf:\n    pdf-engine: context", "latex-pdf"),
            // An invalid combination keeps the declared key; the render reports the error.
            ("format:\n  beamer:\n    pdf-engine: context", "beamer"),
            ("format:\n  pdf:\n    pdf-engine: nonsense", "pdf"),
        ] {
            let f = first(&format!("---\n{yaml}\n---\n"));
            assert_eq!(
                (f.key.as_str(), f.class),
                (key, FormatClass::Neither),
                "{yaml}"
            );
            assert_eq!(f.extension, None, "{yaml}");
        }
    }

    /// The hub resolver and the dispatch are one function: over every (format, engine,
    /// `latex-auto-mk`, `output-ext`) combination the resolver's key is the dispatch's.
    #[test]
    fn hub_resolver_and_dispatch_agree() {
        use crate::tex_dispatch::TexDispatch;
        let formats = ["pdf", "latex", "beamer", "context"];
        let engines = [
            None,
            Some("xelatex"),
            Some("context"),
            Some("tectonic"),
            Some("nonsense"),
        ];
        let auto_mks = [None, Some(false), Some(true)];
        let exts = [None, Some("pdf"), Some("tex")];
        let mut checked = 0;
        for format in formats {
            for engine in engines {
                for auto_mk in auto_mks {
                    for ext in exts {
                        let mut body = String::new();
                        if let Some(e) = engine {
                            body.push_str(&format!("    pdf-engine: {e}\n"));
                        }
                        if let Some(a) = auto_mk {
                            body.push_str(&format!("    latex-auto-mk: {a}\n"));
                        }
                        if let Some(x) = ext {
                            body.push_str(&format!("    output-ext: {x}\n"));
                        }
                        let content = if body.is_empty() {
                            format!("---\nformat: {format}\n---\n")
                        } else {
                            format!("---\nformat:\n  {format}:\n{body}---\n")
                        };
                        let got = first(&content);
                        let id = FormatIdentifier::try_from(format).unwrap();
                        let early = crate::early::resolve(None, &content, Some(format), None);
                        let want = match TexDispatch::resolve(id, &early) {
                            Ok(d) => d.artifact_key,
                            Err(_) => format,
                        };
                        assert_eq!(got.key, want, "{content}");
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 4 * 5 * 3 * 3);
    }

    #[test]
    fn a_document_cannot_name_the_artifact_key() {
        let f = first("---\nformat: typst-pdf\n---\n");
        assert_eq!(
            (f.key.as_str(), f.class),
            ("typst-pdf", FormatClass::Neither)
        );
    }

    #[test]
    fn the_extension_is_not_serialized_when_absent() {
        let json = serde_json::to_string(&first("---\nformat: docx\n---\n")).unwrap();
        assert!(!json.contains("extension"), "{json}");
        let json =
            serde_json::to_string(&first("---\nformat: typst\noutput-ext: foo\n---\n")).unwrap();
        assert!(json.contains(r#""extension":"foo""#), "{json}");
    }
}
