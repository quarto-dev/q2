/*
 * stage/stages/tex_compile/output.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.5b of the TeX output epic: the opt-ins that decide which build files stay and where the
 * PDF goes.
 */

//! `keep-tex`, `latex-clean`, `latex-output-dir` and `--debug` for the Latex family, with Quarto
//! 1's meaning for each (`output-tex.ts`, `latexmk/pdf.ts` at `v1.12.3`):
//!
//! - `keep-tex: true` keeps `<stem>.tex` beside the source; otherwise it is deleted after the PDF
//!   is produced.
//! - `latex-clean: false` keeps the auxiliary files and the log. The default removes both after a
//!   successful build; a failed build keeps them (`Clean::OnSuccess`).
//! - `latex-output-dir` is the engine's `-output-directory`: the engine writes its auxiliary
//!   files and the PDF there. It is created when missing. When a path is requested for the PDF
//!   (`--output` or a project `output-dir`) the PDF is renamed there and the directory is removed
//!   if that leaves it empty; otherwise the PDF stays in it.
//! - `--debug` implies `latex-clean: false` and `keep-tex: true`. The CLI states that as a
//!   runtime metadata overlay (as Quarto 1 forces `keep-tex` into the merged format metadata),
//!   so this module sees only the two keys.
//!
//! q2 deletes no auxiliary file itself: the crate owns the file list and the cleaning (and never
//! removes a file that existed before the build). The only directory operations here are the
//! cross-directory rename of the PDF and the removal of an emptied `latex-output-dir`; no handle
//! into either is held across them.

use std::path::{Path, PathBuf};

use quarto_pandoc_types::ConfigValue;
use tinytex::{Clean, CompileRequest, KeepLog};

use crate::config_paths::{PathCtx, resolve_config_path};

/// The settings the opt-in keys carry, read from merged metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OptIns {
    /// `keep-tex`: keep `<stem>.tex` beside the source.
    pub keep_tex: bool,
    /// `latex-clean` (default true): remove the auxiliary files and the log after a success.
    pub clean: bool,
    /// `latex-output-dir`, resolved (an absolute path when the document's directory is).
    pub output_dir: Option<PathBuf>,
}

impl Default for OptIns {
    fn default() -> Self {
        Self {
            keep_tex: false,
            clean: true,
            output_dir: None,
        }
    }
}

impl OptIns {
    /// Read the three keys. `latex-output-dir` resolves against the file that declared it
    /// (`resolve_config_path`); `null` and the empty string mean unset, as in Quarto 1.
    pub(super) fn from_metadata(meta: &ConfigValue, path_ctx: &PathCtx<'_>) -> Self {
        let flag =
            |key: &str, default: bool| meta.get(key).and_then(|v| v.as_bool()).unwrap_or(default);
        let output_dir = meta
            .get("latex-output-dir")
            .filter(|v| v.as_plain_text().is_some_and(|t| !t.is_empty()))
            .and_then(|v| resolve_config_path(v, path_ctx))
            .and_then(|r| r.file());
        Self {
            keep_tex: flag("keep-tex", false),
            clean: flag("latex-clean", true),
            output_dir,
        }
    }

    /// Map the settings onto the crate's request.
    ///
    /// By default the auxiliary files and the log are removed after a success and left after a
    /// failure (Quarto 1, `pdf.ts:136-139`): `Clean::OnSuccess` with `KeepLog::OnFailure`. With
    /// `latex-clean: false` (or `--debug`) q2 states `Clean::Never` **and** `KeepLog::Always`,
    /// because the crate does not say what `Clean::Never` does to the log under
    /// `KeepLog::OnFailure`.
    ///
    /// The crate takes `output_dir` relative to the `.tex` directory, which is the engine's
    /// working directory. The path is passed the way the user would write it (`build`,
    /// `../build`), not absolute: `makeindex` and `bibtex` run under TeX's `openout_any = p` and
    /// refuse to write to an absolute path.
    pub(super) fn apply(&self, request: CompileRequest, tex_dir: &Path) -> CompileRequest {
        let request = if self.clean {
            request.clean(Clean::OnSuccess).keep_log(KeepLog::OnFailure)
        } else {
            request.clean(Clean::Never).keep_log(KeepLog::Always)
        };
        match &self.output_dir {
            Some(dir) => {
                let relative = pathdiff::diff_paths(dir, tex_dir).unwrap_or_else(|| dir.clone());
                request.output_dir(relative)
            }
            None => request,
        }
    }
}

/// Put the PDF where the user asked and remove the intermediate `.tex`; returns the PDF's final
/// path.
///
/// `compiled` is where the engine wrote the PDF (beside the source, or in `latex-output-dir`).
/// `requested` is the output path when `--output` or a project `output-dir` named one, `None`
/// when the user asked for nothing: then the PDF stays in `latex-output-dir` when one is set,
/// and moves to `default_final` (beside the source) when not.
pub(super) fn deliver(
    opt: &OptIns,
    compiled: &Path,
    requested: Option<&Path>,
    default_final: &Path,
    tex_path: &Path,
) -> std::io::Result<PathBuf> {
    let target = match (requested, &opt.output_dir) {
        (Some(path), _) => path,
        (None, Some(_)) => compiled,
        (None, None) => default_final,
    };
    move_into_place(compiled, target)?;
    if requested.is_some()
        && let Some(dir) = &opt.output_dir
    {
        // Quarto 1 removes the directory when it is empty and ignores the failure when not.
        let _ = std::fs::remove_dir(dir);
    }
    if !opt.keep_tex {
        let _ = std::fs::remove_file(tex_path);
    }
    Ok(target.to_path_buf())
}

/// Move the PDF to the requested path. A rename within one volume is atomic; across volumes it
/// is a copy and a delete.
pub(super) fn move_into_place(from: &Path, to: &Path) -> std::io::Result<()> {
    if from == to {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    std::fs::remove_file(from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::ConfigMapEntry;
    use quarto_source_map::{By, SourceInfo};
    use tempfile::TempDir;

    fn generated() -> SourceInfo {
        SourceInfo::generated(By::programmatic_config())
    }

    fn map(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        ConfigValue::new_map(
            entries
                .into_iter()
                .map(|(key, value)| ConfigMapEntry {
                    key: key.to_string(),
                    key_source: generated(),
                    value,
                })
                .collect(),
            generated(),
        )
    }

    fn read(meta: &ConfigValue, doc_dir: &Path) -> OptIns {
        let ctx = PathCtx {
            source_context: None,
            project_dir: doc_dir,
            document_dir: doc_dir,
        };
        OptIns::from_metadata(meta, &ctx)
    }

    #[test]
    fn no_keys_means_clean_on_success_and_the_log_on_failure() {
        let opt = read(&map(vec![]), Path::new("/doc"));
        assert_eq!(opt, OptIns::default());
        let request = opt.apply(CompileRequest::new(), Path::new("/doc"));
        assert_eq!(request.clean, Clean::OnSuccess);
        assert_eq!(request.keep_log, KeepLog::OnFailure);
        assert_eq!(request.output_dir, None);
    }

    #[test]
    fn latex_clean_false_states_never_and_always() {
        let meta = map(vec![(
            "latex-clean",
            ConfigValue::new_bool(false, generated()),
        )]);
        let request =
            read(&meta, Path::new("/doc")).apply(CompileRequest::new(), Path::new("/doc"));
        assert_eq!(request.clean, Clean::Never);
        assert_eq!(request.keep_log, KeepLog::Always);
    }

    #[test]
    fn keep_tex_reads_a_bool_and_defaults_to_false() {
        let meta = map(vec![("keep-tex", ConfigValue::new_bool(true, generated()))]);
        assert!(read(&meta, Path::new("/doc")).keep_tex);
        assert!(!read(&map(vec![]), Path::new("/doc")).keep_tex);
    }

    #[test]
    fn latex_output_dir_resolves_against_the_document_when_nothing_declares_it() {
        let meta = map(vec![(
            "latex-output-dir",
            ConfigValue::new_string("build", generated()),
        )]);
        let opt = read(&meta, Path::new("/doc"));
        assert_eq!(opt.output_dir, Some(PathBuf::from("/doc/build")));
        let request = opt.apply(CompileRequest::new(), Path::new("/doc"));
        assert_eq!(request.output_dir, Some(PathBuf::from("build")));
    }

    #[test]
    fn an_output_dir_outside_the_tex_directory_is_passed_with_parent_components() {
        let opt = OptIns {
            output_dir: Some(PathBuf::from("/project/build")),
            ..OptIns::default()
        };
        let request = opt.apply(CompileRequest::new(), Path::new("/project/sub"));
        assert_eq!(request.output_dir, Some(PathBuf::from("../build")));
    }

    #[test]
    fn a_null_or_empty_latex_output_dir_is_unset() {
        for value in [
            ConfigValue::new_scalar(yaml_rust2::Yaml::Null, generated()),
            ConfigValue::new_string("", generated()),
        ] {
            let meta = map(vec![("latex-output-dir", value)]);
            assert_eq!(read(&meta, Path::new("/doc")).output_dir, None);
        }
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }

    #[test]
    fn deliver_without_opt_ins_renames_to_the_default_and_removes_the_tex() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        touch(&d.join("doc-tex.pdf"));
        touch(&d.join("doc-tex.tex"));
        let got = deliver(
            &OptIns::default(),
            &d.join("doc-tex.pdf"),
            None,
            &d.join("doc.pdf"),
            &d.join("doc-tex.tex"),
        )
        .unwrap();
        assert_eq!(got, d.join("doc.pdf"));
        assert!(d.join("doc.pdf").exists());
        assert!(!d.join("doc-tex.pdf").exists());
        assert!(!d.join("doc-tex.tex").exists());
    }

    #[test]
    fn deliver_keeps_the_tex_under_keep_tex() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        touch(&d.join("doc.pdf"));
        touch(&d.join("doc.tex"));
        let opt = OptIns {
            keep_tex: true,
            ..OptIns::default()
        };
        deliver(
            &opt,
            &d.join("doc.pdf"),
            None,
            &d.join("doc.pdf"),
            &d.join("doc.tex"),
        )
        .unwrap();
        assert!(d.join("doc.tex").exists());
    }

    #[test]
    fn deliver_leaves_the_pdf_in_the_output_dir_when_no_output_is_requested() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        touch(&d.join("build/doc.pdf"));
        touch(&d.join("doc.tex"));
        let opt = OptIns {
            output_dir: Some(d.join("build")),
            ..OptIns::default()
        };
        let got = deliver(
            &opt,
            &d.join("build/doc.pdf"),
            None,
            &d.join("doc.pdf"),
            &d.join("doc.tex"),
        )
        .unwrap();
        assert_eq!(got, d.join("build/doc.pdf"));
        assert!(d.join("build/doc.pdf").exists());
        assert!(!d.join("doc.pdf").exists());
    }

    #[test]
    fn deliver_renames_to_a_requested_path_and_removes_the_emptied_output_dir() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        touch(&d.join("build/doc.pdf"));
        touch(&d.join("doc.tex"));
        let opt = OptIns {
            output_dir: Some(d.join("build")),
            ..OptIns::default()
        };
        let want = d.join("out/result.pdf");
        let got = deliver(
            &opt,
            &d.join("build/doc.pdf"),
            Some(&want),
            &d.join("doc.pdf"),
            &d.join("doc.tex"),
        )
        .unwrap();
        assert_eq!(got, want);
        assert!(want.exists());
        assert!(
            !d.join("build").exists(),
            "the emptied directory is removed"
        );
    }

    #[test]
    fn deliver_keeps_a_non_empty_output_dir() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        touch(&d.join("build/doc.pdf"));
        touch(&d.join("build/doc.aux"));
        touch(&d.join("doc.tex"));
        let opt = OptIns {
            output_dir: Some(d.join("build")),
            ..OptIns::default()
        };
        deliver(
            &opt,
            &d.join("build/doc.pdf"),
            Some(&d.join("result.pdf")),
            &d.join("doc.pdf"),
            &d.join("doc.tex"),
        )
        .unwrap();
        assert!(d.join("build/doc.aux").exists());
        assert!(d.join("result.pdf").exists());
    }
}
