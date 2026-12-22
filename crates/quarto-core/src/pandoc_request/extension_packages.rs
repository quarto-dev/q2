//! The Typst packages of the extension that owns the selected format, for the browser's PDF
//! compile (plan 6.4, decisions 9 and 10).
//!
//! `typst-gather` is native-only, so the browser cannot analyze which packages a document needs,
//! and the request is built before pandoc writes the `.typ`, so it cannot prune either. The
//! request therefore carries every file of the owning extension's `typst/packages` and nothing of
//! any other extension's: a few KB for the common journal templates. A document that imports a
//! package shipped by a different extension finds it missing in the browser (native renders are
//! not affected).

use quarto_system_runtime::SystemRuntime;

use super::types::{RequestFile, RequestPost};
use crate::extension::Extension;
use crate::format::Format;
use crate::typst_packages::extension_package_files;

/// The files to send, sorted by path; empty unless the request compiles Typst and `format` is an
/// extension format whose extension ships packages. When two visible extensions share the name,
/// the nearest one (the last in `extensions`, which is farthest-first) owns the format.
pub fn owning_extension_packages(
    format: &Format,
    post: RequestPost,
    extensions: &[Extension],
    runtime: &dyn SystemRuntime,
) -> Vec<RequestFile> {
    if post != RequestPost::CompileTypst {
        return Vec::new();
    }
    let Some(name) = format.extension_name.as_deref() else {
        return Vec::new();
    };
    let Some(owner) = extensions.iter().rev().find(|e| e.id.name == name) else {
        return Vec::new();
    };
    extension_package_files(&owner.path, runtime)
        .into_iter()
        .filter_map(|file| {
            runtime
                .file_read(&file.source)
                .ok()
                .map(|bytes| RequestFile {
                    path: file.relative,
                    bytes,
                })
        })
        .collect()
}
