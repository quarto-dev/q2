/*
 * typst_format_resources.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.2 of the format-extensions epic: copy an extension's `format-resources` beside the
 * generated `.typ` for the duration of the compile.
 */

//! Typst resolves `read("res.txt")` relative to the `.typ`, so a Typst extension's
//! `format-resources` must sit beside it while `typst compile` runs. Quarto 1 copies them into
//! the input directory and leaves them; q2 compiles the `.typ` in the output directory, copies
//! there, never overwrites an existing file, and removes what it created.
//!
//! Typst only (decided 2026-12-21): the TeX routes and other formats warn and do not copy.

use std::path::{Path, PathBuf};

use crate::extension::Extension;

/// One file to copy: the extension's file and where it goes beside the `.typ`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCopy {
    pub src: PathBuf,
    /// Path relative to the destination directory (the extension-relative layout).
    pub relative: PathBuf,
    pub dest: PathBuf,
}

/// The extension's `format-resources` files for one of its formats, as absolute paths.
///
/// The bundle keeps the entries as ext-dir-relative path values (globs already expanded at
/// read time); an absolute entry is kept as is. Entries that are not files in the bundle
/// (for example a glob that matched nothing and stayed raw) are dropped.
pub fn extension_format_resources(ext: &Extension, format_key: &str) -> Vec<PathBuf> {
    let Some(items) = ext
        .contributes
        .formats
        .get(format_key)
        .and_then(|f| f.get("format-resources"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| item.as_plain_text())
        .map(|s| {
            let p = PathBuf::from(&s);
            if p.is_absolute() { p } else { ext.path.join(p) }
        })
        .filter(|p| p.is_file())
        .collect()
}

/// Plan the copies: each resource keeps its path relative to `ext_path`, so `res/a.txt` lands
/// at `<dest_dir>/res/a.txt` (Quarto 1 copies flat, to `<dir>/a.txt`). A resource outside
/// `ext_path` is skipped.
pub fn plan_format_resource_copies(
    ext_path: &Path,
    abs_resources: &[PathBuf],
    dest_dir: &Path,
) -> Vec<PlannedCopy> {
    abs_resources
        .iter()
        .filter_map(|src| {
            let rel = src.strip_prefix(ext_path).ok()?;
            Some(PlannedCopy {
                src: src.clone(),
                relative: rel.to_path_buf(),
                dest: dest_dir.join(rel),
            })
        })
        .collect()
}

/// Copies made for one compile. Dropping removes every file and directory this value
/// created and nothing else.
#[derive(Debug, Default)]
pub struct StagedCopies {
    pub created: Vec<PathBuf>,
    /// Destinations that already held a different file: not overwritten, not removed.
    pub conflicts: Vec<PathBuf>,
    created_dirs: Vec<PathBuf>,
}

impl StagedCopies {
    /// Copy each planned file whose destination does not exist. An identical existing file
    /// is left alone silently; a different one is recorded in `conflicts`.
    pub fn stage(plan: &[PlannedCopy]) -> std::io::Result<Self> {
        let mut staged = StagedCopies::default();
        for item in plan {
            if item.dest.exists() {
                let same =
                    item.dest.is_file() && std::fs::read(&item.dest)? == std::fs::read(&item.src)?;
                if !same {
                    staged.conflicts.push(item.dest.clone());
                }
                continue;
            }
            if let Some(parent) = item.dest.parent() {
                // Record each directory this call creates, outermost first.
                let mut missing = Vec::new();
                let mut cur = parent;
                while !cur.exists() {
                    missing.push(cur.to_path_buf());
                    match cur.parent() {
                        Some(p) => cur = p,
                        None => break,
                    }
                }
                std::fs::create_dir_all(parent)?;
                staged.created_dirs.extend(missing.into_iter().rev());
            }
            std::fs::copy(&item.src, &item.dest)?;
            staged.created.push(item.dest.clone());
        }
        Ok(staged)
    }

    /// Leave the created copies in place (`keep-typ`).
    pub fn keep(mut self) {
        self.created.clear();
        self.created_dirs.clear();
    }
}

impl Drop for StagedCopies {
    fn drop(&mut self) {
        for f in &self.created {
            let _ = std::fs::remove_file(f);
        }
        // Innermost first; `remove_dir` fails on a directory that still has content.
        for d in self.created_dirs.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
}

/// Run `f` with the copies staged; remove them afterward (also on a panic) unless
/// `keep_on_success` and `f` returned `Ok`.
pub fn with_staged_copies<T, E>(
    plan: &[PlannedCopy],
    keep_on_success: bool,
    f: impl FnOnce(&StagedCopies) -> Result<T, E>,
) -> std::io::Result<Result<T, E>> {
    let staged = StagedCopies::stage(plan)?;
    let result = f(&staged);
    if keep_on_success && result.is_ok() {
        staged.keep();
    }
    Ok(result)
}
