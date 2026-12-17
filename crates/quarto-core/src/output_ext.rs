/*
 * output_ext.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The typst `output-ext` recipe selector.
 */

//! `output-ext` for typst.
//!
//! Q1 treats `output-ext` as a free string. For `typst` the default (`pdf`)
//! means "pandoc, then `typst compile`"; any other value is taken literally
//! and means "stop after pandoc, write `<stem>.<value>`".
//!
//! The lookup itself lives in [`crate::early`] (the `OUTPUT_EXT` field over
//! the ordered metadata layers); this module keeps the typst recipe
//! constants. Consumers stay typst-only until a later plan opts a format in.

/// The value of `output-ext` that selects the compile recipe for typst.
pub const TYPST_COMPILE_EXT: &str = "pdf";

/// Whether `ext` selects the typst compile recipe. `None` is the default (`pdf`).
pub fn is_typst_compile_ext(ext: Option<&str>) -> bool {
    ext.is_none_or(|e| e == TYPST_COMPILE_EXT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::early::{DocumentLocation, resolve as early_resolve};
    use crate::metadata_layers::test_runtime::MetaRuntime;
    use crate::project::ProjectContext;
    use serde_json::json;
    use std::path::Path;
    use tempfile::TempDir;

    fn write(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    /// Resolve for `doc` (a document at `<root>/sub/doc.qmd` with `content`
    /// as its source) in the project that `files` write under a temp root.
    fn resolve(
        files: &[(&str, &str)],
        content: &str,
        runtime_metadata: Option<serde_json::Value>,
    ) -> Option<String> {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for (name, body) in files {
            write(&root.join(name), body);
        }
        let doc = root.join("sub/doc.qmd");
        write(&doc, content);
        let runtime = MetaRuntime::new(runtime_metadata);
        let project = ProjectContext::discover_with_profile(&root, &runtime, None).unwrap();
        early_resolve(
            Some(DocumentLocation {
                project: &project,
                runtime: &runtime,
                path: &doc,
            }),
            content,
            Some("typst"),
            None,
        )
        .output_ext
    }

    const PROJECT: &str = "project:\n  type: default\n";

    #[test]
    fn none_when_unset() {
        assert_eq!(
            resolve(
                &[("_quarto.yml", PROJECT)],
                "---\nformat: typst\n---\n",
                None
            ),
            None
        );
        assert_eq!(
            resolve(&[("_quarto.yml", PROJECT)], "no front matter", None),
            None
        );
    }

    #[test]
    fn document_per_format_beats_document_top_level() {
        let doc = "---\noutput-ext: a\nformat:\n  typst:\n    output-ext: b\n---\n";
        assert_eq!(
            resolve(&[("_quarto.yml", PROJECT)], doc, None).as_deref(),
            Some("b")
        );
    }

    #[test]
    fn document_top_level_applies() {
        let doc = "---\noutput-ext: typ\nformat: typst\n---\n";
        assert_eq!(
            resolve(&[("_quarto.yml", PROJECT)], doc, None).as_deref(),
            Some("typ")
        );
    }

    #[test]
    fn document_beats_project() {
        let project = "project:\n  type: default\noutput-ext: proj-top\nformat:\n  typst:\n    output-ext: proj-fmt\n";
        let doc = "---\noutput-ext: doc\n---\n";
        assert_eq!(
            resolve(&[("_quarto.yml", project)], doc, None).as_deref(),
            Some("doc")
        );
    }

    #[test]
    fn project_per_format_beats_project_top_level() {
        let project = "project:\n  type: default\noutput-ext: proj-top\nformat:\n  typst:\n    output-ext: proj-fmt\n";
        assert_eq!(
            resolve(&[("_quarto.yml", project)], "", None).as_deref(),
            Some("proj-fmt")
        );
    }

    #[test]
    fn project_top_level_applies_to_any_format() {
        let project = "project:\n  type: default\noutput-ext: proj-top\n";
        assert_eq!(
            resolve(&[("_quarto.yml", project)], "", None).as_deref(),
            Some("proj-top")
        );
    }

    #[test]
    fn project_per_format_ignored_for_other_formats() {
        let project = "project:\n  type: default\nformat:\n  html:\n    output-ext: proj-fmt\n";
        assert_eq!(resolve(&[("_quarto.yml", project)], "", None), None);
    }

    #[test]
    fn non_string_values_fall_through_to_lower_layers() {
        let project = "project:\n  type: default\noutput-ext: proj-top\n";
        let doc = "---\noutput-ext: 5\nformat:\n  typst:\n    output-ext: [a]\n---\n";
        assert_eq!(
            resolve(&[("_quarto.yml", project)], doc, None).as_deref(),
            Some("proj-top")
        );
        assert_eq!(resolve(&[("_quarto.yml", PROJECT)], doc, None), None);
    }

    #[test]
    fn empty_string_is_ignored() {
        assert_eq!(
            resolve(
                &[("_quarto.yml", PROJECT)],
                "---\noutput-ext: ''\n---\n",
                None
            ),
            None
        );
    }

    #[test]
    fn directory_metadata_is_seen_between_project_and_document() {
        let project = "project:\n  type: default\noutput-ext: proj\n";
        let files = [
            ("_quarto.yml", project),
            ("sub/_metadata.yml", "output-ext: dir\n"),
        ];
        assert_eq!(resolve(&files, "", None).as_deref(), Some("dir"));
        assert_eq!(
            resolve(&files, "---\noutput-ext: doc\n---\n", None).as_deref(),
            Some("doc")
        );
    }

    #[test]
    fn deeper_directory_beats_shallower() {
        let files = [
            ("_quarto.yml", PROJECT),
            ("_metadata.yml", "output-ext: shallow\n"),
            ("sub/_metadata.yml", "output-ext: deep\n"),
        ];
        assert_eq!(resolve(&files, "", None).as_deref(), Some("deep"));
    }

    #[test]
    fn runtime_metadata_beats_everything() {
        let files = [
            ("_quarto.yml", PROJECT),
            ("sub/_metadata.yml", "output-ext: dir\n"),
        ];
        let doc = "---\noutput-ext: doc\n---\n";
        assert_eq!(
            resolve(&files, doc, Some(json!({"output-ext": "rt"}))).as_deref(),
            Some("rt")
        );
        assert_eq!(
            resolve(
                &files,
                doc,
                Some(json!({"format": {"typst": {"output-ext": "rt-fmt"}}}))
            )
            .as_deref(),
            Some("rt-fmt")
        );
    }

    #[test]
    fn document_only_lookup_reads_front_matter() {
        assert_eq!(
            early_resolve(
                None,
                "---\nformat:\n  typst:\n    output-ext: b\n---\n",
                Some("typst"),
                None
            )
            .output_ext
            .as_deref(),
            Some("b")
        );
        assert_eq!(
            early_resolve(None, "# no front matter", Some("typst"), None).output_ext,
            None
        );
    }

    #[test]
    fn compile_ext_is_pdf_or_unset() {
        assert!(is_typst_compile_ext(None));
        assert!(is_typst_compile_ext(Some("pdf")));
        assert!(!is_typst_compile_ext(Some("typ")));
        assert!(!is_typst_compile_ext(Some("foo")));
    }
}
