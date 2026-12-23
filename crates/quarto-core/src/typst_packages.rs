/*
 * typst_packages.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.1 of the format-extensions epic: stage the Typst packages that extensions ship.
 */

//! Staging of an extension's own Typst packages, following Quarto 1's sequence
//! (`output-typst.ts`): collect the `typst/packages` directory of every extension visible to
//! the document, compute the needed set with `typst-gather`'s `analyze`, copy it into the
//! compile's package cache (extensions override the vendored packages), and copy everything
//! when `analyze` fails.
//!
//! The listing and ordering functions use only the [`SystemRuntime`], so the browser host
//! (plan 6.4) can reuse them; the staging functions copy with `std::fs` and are native-only.

use std::path::{Path, PathBuf};

use quarto_system_runtime::SystemRuntime;

use crate::extension::Extension;

/// The directory inside an extension that holds its Typst packages.
pub const EXTENSION_PACKAGES_SUBDIR: &str = "typst/packages";

/// One file of an extension's Typst packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionPackageFile {
    /// `<namespace>/<name>/<version>/<file...>`, with `/` separators on every platform.
    pub relative: String,
    /// The file's absolute location.
    pub source: PathBuf,
}

/// List every file under `<ext_dir>/typst/packages`, sorted by `relative`.
///
/// Only entries at depth `<namespace>/<name>/<version>/` and below count: a stray file at a
/// shallower level is not part of a package.
pub fn extension_package_files(
    ext_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Vec<ExtensionPackageFile> {
    let root = ext_dir.join(EXTENSION_PACKAGES_SUBDIR);
    let mut out = Vec::new();
    walk(&root, "", 0, runtime, &mut out);
    out.sort_by(|a, b| a.relative.cmp(&b.relative));
    out
}

fn walk(
    dir: &Path,
    rel: &str,
    depth: usize,
    runtime: &dyn SystemRuntime,
    out: &mut Vec<ExtensionPackageFile>,
) {
    let Ok(entries) = runtime.dir_list(dir) else {
        return;
    };
    for entry in entries {
        let Some(name) = entry.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let child_rel = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        if runtime.is_dir(&entry).unwrap_or(false) {
            walk(&entry, &child_rel, depth + 1, runtime, out);
        } else if depth >= 3 {
            out.push(ExtensionPackageFile {
                relative: child_rel,
                source: entry,
            });
        }
    }
}

/// The `_extensions` directory an extension was found in (the ancestor named `_extensions`),
/// or its parent directory for an extension outside one (a built-in root).
fn extensions_root(ext: &Extension) -> PathBuf {
    ext.path
        .ancestors()
        .skip(1)
        .find(|a| a.file_name().is_some_and(|n| n == "_extensions"))
        .map(Path::to_path_buf)
        .or_else(|| ext.path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| ext.path.clone())
}

/// Each visible extension's `typst/packages` directory that exists, in **copy order**: the
/// last directory in the list is the one whose copy of a package survives.
///
/// Quarto 1's farthest `_extensions` directory wins, and within one directory the later name
/// wins. `ctx.extensions` is farthest-first (`extension::discover`) but each directory's
/// entries come in listing order, so the directories are visited nearest-first and the
/// entries inside a directory sorted by name.
pub fn extension_package_roots(
    extensions: &[Extension],
    runtime: &dyn SystemRuntime,
) -> Vec<PathBuf> {
    // Group consecutive extensions that share a root, keeping the farthest-first group order.
    let mut groups: Vec<(PathBuf, Vec<&Extension>)> = Vec::new();
    for ext in extensions {
        let root = extensions_root(ext);
        match groups.last_mut() {
            Some((r, members)) if *r == root => members.push(ext),
            _ => groups.push((root, vec![ext])),
        }
    }
    let mut roots = Vec::new();
    for (_, mut members) in groups.into_iter().rev() {
        members.sort_by(|a, b| a.path.cmp(&b.path));
        for ext in members {
            let dir = ext.path.join(EXTENSION_PACKAGES_SUBDIR);
            if runtime.is_dir(&dir).unwrap_or(false) {
                roots.push(dir);
            }
        }
    }
    roots
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    /// A package identity: `(namespace, name, version)`.
    pub type PackageKey = (String, String, String);

    /// The `typst-gather` analysis configuration: scan the compiled document, resolve the
    /// transitive `@preview` dependencies through `sources`.
    pub fn build_analyze_config(typ_input: &Path, sources: &[PathBuf]) -> typst_gather::Config {
        typst_gather::Config {
            discover: vec![typ_input.to_path_buf()],
            package_cache: sources.to_vec(),
            ..Default::default()
        }
    }

    /// The set of packages the document needs, or the analysis error.
    pub fn analyze_needed(
        typ_input: &Path,
        sources: &[PathBuf],
    ) -> Result<BTreeSet<PackageKey>, String> {
        let result = typst_gather::analyze(&build_analyze_config(typ_input, sources))?;
        Ok(result
            .imports
            .into_iter()
            .map(|i| (i.namespace, i.name, i.version))
            .collect())
    }

    fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let dest = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy_tree(&entry.path(), &dest)?;
            } else {
                std::fs::copy(entry.path(), &dest)?;
            }
        }
        Ok(())
    }

    /// Copy the needed packages that each source holds into `cache`, with overwrite, in
    /// source order (a later source overrides an earlier one and the packages already in
    /// `cache`). A needed package no source holds is left alone: it is vendored already,
    /// or `typst-gather` downloads it afterwards. Returns what was copied.
    pub fn stage_selected_packages(
        sources: &[PathBuf],
        cache: &Path,
        needed: &BTreeSet<PackageKey>,
    ) -> std::io::Result<Vec<PackageKey>> {
        let mut staged = BTreeSet::new();
        for source in sources {
            for key @ (ns, name, version) in needed {
                let pkg = source.join(ns).join(name).join(version);
                if pkg.is_dir() {
                    copy_tree(&pkg, &cache.join(ns).join(name).join(version))?;
                    staged.insert(key.clone());
                }
            }
        }
        Ok(staged.into_iter().collect())
    }

    /// The fallback when analysis fails: copy every package of every source into `cache`.
    pub fn stage_all_packages(sources: &[PathBuf], cache: &Path) -> std::io::Result<()> {
        for source in sources {
            let Ok(namespaces) = std::fs::read_dir(source) else {
                continue;
            };
            for ns in namespaces.flatten() {
                for name in std::fs::read_dir(ns.path())?.flatten() {
                    for version in std::fs::read_dir(name.path())?.flatten() {
                        if version.path().is_dir() {
                            copy_tree(
                                &version.path(),
                                &cache
                                    .join(ns.file_name())
                                    .join(name.file_name())
                                    .join(version.file_name()),
                            )?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The names of the `local` packages in `cache` (the `@local` namespace), so the caller
    /// can tell `typst-gather` they are configured.
    pub fn staged_local_names(cache: &Path) -> std::collections::HashSet<String> {
        std::fs::read_dir(cache.join("local"))
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_system_runtime::NativeRuntime;
    use std::collections::BTreeSet;

    fn write(p: &Path, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    fn pkg(root: &Path, ns: &str, name: &str, ver: &str, lib: &str) {
        let d = root.join(ns).join(name).join(ver);
        write(&d.join("typst.toml"), "[package]\n");
        write(&d.join("lib.typ"), lib);
    }

    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn lists_only_files_at_package_depth_sorted() {
        let t = tempfile::tempdir().unwrap();
        let ext = t.path();
        let root = ext.join("typst/packages");
        write(&root.join("stray.txt"), "x");
        write(&root.join("preview/stray.txt"), "x");
        pkg(&root, "preview", "b", "1.0.0", "b");
        pkg(&root, "local", "a", "0.1.0", "a");
        write(&root.join("preview/b/1.0.0/sub/deep.typ"), "d");
        let files = extension_package_files(ext, &NativeRuntime::new());
        let rels: Vec<_> = files.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(
            rels,
            [
                "local/a/0.1.0/lib.typ",
                "local/a/0.1.0/typst.toml",
                "preview/b/1.0.0/lib.typ",
                "preview/b/1.0.0/sub/deep.typ",
                "preview/b/1.0.0/typst.toml",
            ]
        );
        assert!(files[0].source.is_absolute());
    }

    #[test]
    fn staging_copies_needed_package_into_cache() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        let cache = t.path().join("cache");
        pkg(&src, "preview", "zz", "0.0.1", "ZZ");
        pkg(&src, "preview", "other", "1.0.0", "OTHER");
        let needed = BTreeSet::from([("preview".into(), "zz".into(), "0.0.1".into())]);
        stage_selected_packages(&[src], &cache, &needed).unwrap();
        assert_eq!(read(&cache.join("preview/zz/0.0.1/lib.typ")), "ZZ");
        assert!(!cache.join("preview/other").exists(), "unneeded stays out");
    }

    #[test]
    fn analyze_follows_shipped_transitive_dependency() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        pkg(
            &src,
            "preview",
            "outer",
            "1.0.0",
            "#import \"@preview/inner:2.0.0\": x\n",
        );
        pkg(&src, "preview", "inner", "2.0.0", "#let x = 1\n");
        let doc = t.path().join("doc.typ");
        write(&doc, "#import \"@preview/outer:1.0.0\": *\n");
        let needed = analyze_needed(&doc, std::slice::from_ref(&src)).unwrap();
        assert!(needed.contains(&("preview".into(), "outer".into(), "1.0.0".into())));
        assert!(needed.contains(&("preview".into(), "inner".into(), "2.0.0".into())));
        let cache = t.path().join("cache");
        stage_selected_packages(&[src], &cache, &needed).unwrap();
        assert!(cache.join("preview/inner/2.0.0/lib.typ").is_file());
    }

    #[test]
    fn extension_package_overrides_vendored_of_same_name_and_version() {
        let t = tempfile::tempdir().unwrap();
        let cache = t.path().join("cache");
        pkg(&cache, "preview", "showybox", "2.0.4", "VENDORED");
        let src = t.path().join("src");
        pkg(&src, "preview", "showybox", "2.0.4", "EXTENSION");
        let needed = BTreeSet::from([("preview".into(), "showybox".into(), "2.0.4".into())]);
        stage_selected_packages(&[src], &cache, &needed).unwrap();
        assert_eq!(
            read(&cache.join("preview/showybox/2.0.4/lib.typ")),
            "EXTENSION"
        );
    }

    #[test]
    fn later_source_wins() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, cache) = (
            t.path().join("a"),
            t.path().join("b"),
            t.path().join("cache"),
        );
        pkg(&a, "preview", "p", "1.0.0", "A");
        pkg(&b, "preview", "p", "1.0.0", "B");
        let needed = BTreeSet::from([("preview".into(), "p".into(), "1.0.0".into())]);
        stage_selected_packages(&[a, b], &cache, &needed).unwrap();
        assert_eq!(read(&cache.join("preview/p/1.0.0/lib.typ")), "B");
    }

    #[test]
    fn analyze_error_for_preview_importing_local_then_copy_all_fallback() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        pkg(
            &src,
            "preview",
            "foo",
            "1.0.0",
            "#import \"@preview/baz:0.1.0\": *\n",
        );
        pkg(
            &src,
            "preview",
            "baz",
            "0.1.0",
            "#import \"@local/bar:0.1.0\": *\n",
        );
        pkg(&src, "preview", "unrelated", "3.0.0", "U");
        let doc = t.path().join("doc.typ");
        write(&doc, "#import \"@preview/foo:1.0.0\": *\n");
        let err = analyze_needed(&doc, std::slice::from_ref(&src)).unwrap_err();
        assert!(err.contains("cannot depend on local packages"), "{err}");
        let cache = t.path().join("cache");
        stage_all_packages(&[src], &cache).unwrap();
        for p in ["foo/1.0.0", "baz/0.1.0", "unrelated/3.0.0"] {
            assert!(
                cache.join("preview").join(p).join("lib.typ").is_file(),
                "{p}"
            );
        }
    }

    #[test]
    fn staged_local_names_lists_local_namespace() {
        let t = tempfile::tempdir().unwrap();
        pkg(t.path(), "local", "zzloc", "0.1.0", "L");
        assert_eq!(
            staged_local_names(t.path()),
            ["zzloc".to_string()].into_iter().collect()
        );
        assert!(staged_local_names(&t.path().join("none")).is_empty());
    }

    fn ext_at(path: PathBuf) -> Extension {
        Extension {
            id: crate::extension::ExtensionId {
                organization: None,
                name: path.file_name().unwrap().to_string_lossy().into_owned(),
            },
            title: None,
            author: None,
            version: None,
            quarto_required: None,
            path,
            contributes: Default::default(),
        }
    }

    /// Q1's farthest `_extensions` directory wins, and within one directory the later name
    /// wins: the last root in the list is the survivor.
    #[test]
    fn copy_order_makes_farthest_directory_then_later_name_win() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let far = root.join("_extensions");
        let near = root.join("sub/_extensions");
        for (dir, name) in [(&far, "aaa"), (&far, "mmm"), (&near, "zzz")] {
            pkg(
                &dir.join(name).join("typst/packages"),
                "preview",
                "p",
                "1.0.0",
                name,
            );
        }
        // ctx.extensions: farthest directory first, listing order inside (unsorted).
        let exts = vec![
            ext_at(far.join("mmm")),
            ext_at(far.join("aaa")),
            ext_at(near.join("zzz")),
        ];
        let roots = extension_package_roots(&exts, &NativeRuntime::new());
        let cache = t.path().join("cache");
        let needed = BTreeSet::from([("preview".into(), "p".into(), "1.0.0".into())]);
        stage_selected_packages(&roots, &cache, &needed).unwrap();
        assert_eq!(read(&cache.join("preview/p/1.0.0/lib.typ")), "mmm");
    }
}
