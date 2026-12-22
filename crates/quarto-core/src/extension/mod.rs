/*
 * extension/mod.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Quarto extension discovery, parsing, and metadata contribution.
 */

//! Quarto extension support.
//!
//! Extensions are discovered from `_extensions/` directories in the project
//! hierarchy and parsed from `_extension.yml` files. They can contribute
//! format-specific metadata, filters, shortcodes, and other resources.
//!
//! Built-in extensions (e.g. `quarto/lipsum`) are embedded in the binary
//! and discovered before user extensions, but user extensions with the
//! same name take priority (last-match-wins in `find_extension`).

pub mod discover;
pub(crate) mod paths;
pub mod read;
pub mod types;

// Native-only: builds an extension's TS engine bundle by running the embedded
// rollup driver under Node (mirrors `engine::ts_process`'s native gate — unavailable
// on wasm32-unknown-unknown).
#[cfg(not(target_arch = "wasm32"))]
pub mod build;

pub use discover::{
    DiscoveredExtensions, FailedExtension, custom_writer_format, discover_extensions,
    discover_extensions_with_failures, discover_project_extensions, find_extension,
    read_extensions_dir,
};
pub use read::read_extension;
pub use types::{Contributes, Extension, ExtensionFilter, ExtensionId};

/// Locate the built-in extensions directory for the current platform.
///
/// - **Native**: the embedded `resources/extensions/` bundle, lazily
///   extracted to a temp directory on first access.
/// - **WASM**: the `/__quarto_resources__/extensions` VFS path, when the
///   host has populated it.
///
/// Returns `None` when built-ins are unavailable (extraction failed, or
/// the VFS path is absent); discovery then proceeds with user
/// extensions only.
pub fn builtin_extensions_path(
    _runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> Option<std::path::PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        BUILTIN_EXTENSIONS.path().ok().map(|p| p.to_path_buf())
    }

    #[cfg(target_arch = "wasm32")]
    {
        let vfs_path = std::path::PathBuf::from("/__quarto_resources__/extensions");
        if _runtime
            .path_exists(&vfs_path, Some(quarto_system_runtime::PathKind::Directory))
            .unwrap_or(false)
        {
            Some(vfs_path)
        } else {
            None
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod builtin {
    use include_dir::Dir;

    use crate::resources::ResourceBundle;

    /// Built-in extensions embedded at compile time from `resources/extensions/`.
    static BUILTIN_EXTENSIONS_DIR: &Dir = &quarto_resources::EXTENSIONS_DIR;

    /// Resource bundle for built-in extensions. Lazily extracted to a temp
    /// directory on first access via `.path()`.
    pub static BUILTIN_EXTENSIONS: ResourceBundle =
        ResourceBundle::new("builtin-extensions", BUILTIN_EXTENSIONS_DIR);

    /// `orange-book` (book-projects P2 item 80): the default Typst book
    /// extension, vendored under `resources/extension-subtrees/orange-book/`
    /// via `cargo xtask pull-extension-subtree orange-book`, pinned to
    /// upstream tag `0.2.0` (see that commit's `git-subtree-split` trailer
    /// for the exact hash). Only the subtree's own `_extensions/` payload is
    /// embedded, not the whole vendored repo (README/LICENSE/etc.).
    static ORANGE_BOOK_SUBTREE_DIR: &Dir =
        &quarto_resources::EXTENSION_SUBTREES_ORANGE_BOOK_EXTENSIONS_DIR;
    pub static ORANGE_BOOK_SUBTREE: ResourceBundle =
        ResourceBundle::new("orange-book-subtree", ORANGE_BOOK_SUBTREE_DIR);

    /// The julia engine's `_extensions/` payload, embedded from the vendored
    /// subtree (`resources/extension-subtrees/julia-engine/`, maintained by
    /// `cargo xtask pull-extension-subtree`). Scoped to `_extensions/` only —
    /// the rest of the vendored repo (tests, CI config) never enters the
    /// binary (extension-subtree-infrastructure plan, D1/D2).
    static JULIA_ENGINE_SUBTREE_DIR: &Dir =
        &quarto_resources::EXTENSION_SUBTREES_JULIA_ENGINE_EXTENSIONS_DIR;

    /// Resource bundle for the julia engine subtree payload.
    pub static JULIA_ENGINE_SUBTREE: ResourceBundle =
        ResourceBundle::new("extension-subtree-julia-engine", JULIA_ENGINE_SUBTREE_DIR);

    /// Per-subtree embedded payloads for vendored extension subtrees (see
    /// `cargo xtask pull-extension-subtree`). Each real subtree registers its
    /// own `include_dir!` + `ResourceBundle` here, scoped to that subtree's
    /// `_extensions/` payload (never the whole vendored repo — see the
    /// extension-subtree-infrastructure plan's D1).
    pub static EXTENSION_SUBTREE_PAYLOADS: &[&ResourceBundle] =
        &[&ORANGE_BOOK_SUBTREE, &JULIA_ENGINE_SUBTREE];
}

#[cfg(not(target_arch = "wasm32"))]
pub use builtin::BUILTIN_EXTENSIONS;

/// Names of the vendored extension subtrees whose `_extensions/` payloads
/// ship in q2, in registration order. Single source of truth shared by the
/// native payload statics above, the WASM roots below, and
/// `wasm-quarto-hub-client`'s `populate_extension_subtrees` (which embeds
/// each `<name>/_extensions/` dir into the VFS — per-subtree, never the whole
/// vendored repo).
pub const EXTENSION_SUBTREE_NAMES: &[&str] = &["orange-book", "julia-engine"];

/// Locate the builtin roots contributed by vendored extension subtrees (see
/// `cargo xtask pull-extension-subtree`), in registration order.
///
/// - **Dev/test seam**: `QUARTO_EXTENSION_SUBTREES_DIR` overrides everything
///   below with a single directory (pointed at a fixture in tests). Checked
///   before the embedded bundle, native-only — never read on WASM.
/// - **Native**: each registered per-subtree [`ResourceBundle`] in
///   [`builtin::EXTENSION_SUBTREE_PAYLOADS`], lazily extracted.
/// - **WASM**: each subtree's `/__quarto_resources__/extension-subtrees/<name>/_extensions`
///   VFS path, when the host has populated it (see `populate_extension_subtrees`
///   in `wasm-quarto-hub-client`).
pub fn builtin_extension_subtree_roots(
    _runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> Vec<std::path::PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Ok(dir) = std::env::var("QUARTO_EXTENSION_SUBTREES_DIR") {
            return vec![std::path::PathBuf::from(dir)];
        }
        builtin::EXTENSION_SUBTREE_PAYLOADS
            .iter()
            .filter_map(|bundle| bundle.path().ok().map(|p| p.to_path_buf()))
            .collect()
    }

    #[cfg(target_arch = "wasm32")]
    {
        // Same shape contract as native: each root is a subtree's
        // `_extensions/` dir (its children are the extensions). Populated by
        // `populate_extension_subtrees` in wasm-quarto-hub-client.
        EXTENSION_SUBTREE_NAMES
            .iter()
            .map(|name| {
                std::path::PathBuf::from(format!(
                    "{}/extension-subtrees/{}/_extensions",
                    quarto_sass::RESOURCE_PATH_PREFIX,
                    name
                ))
            })
            .filter(|p| {
                _runtime
                    .path_exists(p, Some(quarto_system_runtime::PathKind::Directory))
                    .unwrap_or(false)
            })
            .collect()
    }
}

/// All builtin extension roots, in scan order: the regular built-in
/// extensions dir first, then any vendored extension-subtree payloads.
/// Correct on every target (native and WASM) — the single helper every
/// discovery call site should use instead of calling
/// [`builtin_extensions_path`] directly, so a target-specific built-in
/// source is never accidentally left out at a given call site.
pub fn all_builtin_extension_roots(
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Some(path) = builtin_extensions_path(runtime) {
        roots.push(path);
    }
    roots.extend(builtin_extension_subtree_roots(runtime));
    roots
}

/// Discover the extensions a document sees: the built-in roots, then every `_extensions/`
/// directory from the document's own directory up to the project root (Q1's walk,
/// `extension.ts` `extensions()`), so an `_extensions/` in a document subdirectory is found
/// even though the project-level list (`ProjectContext.extensions`) misses it.
///
/// This is the one per-document discovery (plan 3.1a, G2): render entry points call it once
/// and hand the result to early resolution and to the pipeline
/// ([`crate::stage::StageContext::new_with_extensions`]).
///
/// The project's own discovery already reported its Q-16-1 diagnostics through
/// `config_diagnostics`; any diagnostic equal to one of those is dropped here, so a broken
/// manifest warns once per render instead of once per pass.
pub fn discover_document_extensions(
    input: &std::path::Path,
    project: &crate::project::ProjectContext,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) -> DiscoveredExtensions {
    let builtin_roots = all_builtin_extension_roots(runtime);
    let builtin_root_refs: Vec<&std::path::Path> =
        builtin_roots.iter().map(|p| p.as_path()).collect();
    let mut found = discover_extensions_with_failures(
        input,
        if project.is_single_file {
            None
        } else {
            Some(&project.dir)
        },
        &builtin_root_refs,
        runtime,
    );
    found
        .diagnostics
        .retain(|d| !project.config.config_diagnostics.contains(d));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_runtime() -> quarto_system_runtime::NativeRuntime {
        quarto_system_runtime::NativeRuntime::new()
    }

    #[test]
    fn builtin_extension_subtree_roots_honors_env_override() {
        let runtime = make_runtime();
        let tmp = tempfile::TempDir::new().unwrap();

        // Each nextest test runs in its own process, so mutating the
        // process environment here is safe (no cross-test race).
        unsafe {
            std::env::set_var("QUARTO_EXTENSION_SUBTREES_DIR", tmp.path());
        }
        let roots = builtin_extension_subtree_roots(&runtime);
        unsafe {
            std::env::remove_var("QUARTO_EXTENSION_SUBTREES_DIR");
        }

        assert_eq!(roots, vec![tmp.path().to_path_buf()]);
    }

    /// book-projects P2 item 80: `orange-book` is the first real registered
    /// subtree payload — confirms `EXTENSION_SUBTREE_PAYLOADS` resolves to
    /// a real, lazily-extracted directory containing exactly that
    /// extension's own `_extensions/orange-book/_extension.yml`, not the
    /// whole vendored repo (README.md/LICENSE/etc. from
    /// `resources/extension-subtrees/orange-book/` must not be embedded).
    #[test]
    fn builtin_extension_subtree_roots_includes_orange_book() {
        let runtime = make_runtime();
        assert!(
            std::env::var("QUARTO_EXTENSION_SUBTREES_DIR").is_err(),
            "test process should not have this env var set"
        );

        let roots = builtin_extension_subtree_roots(&runtime);
        let orange_book_root = roots
            .iter()
            .find(|r| r.join("orange-book/_extension.yml").is_file())
            .unwrap_or_else(|| panic!("no registered root contains orange-book: {roots:?}"));
        assert!(
            !orange_book_root.join("README.md").exists(),
            "only the _extensions/ payload should be embedded, not the whole \
             vendored repo: {}",
            orange_book_root.display()
        );
    }

    /// The julia-engine subtree payload is embedded and extracted by the real
    /// `ResourceBundle` leg (no env override) — the first exercise of that
    /// leg with a real payload.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn builtin_extension_subtree_roots_extracts_bundled_julia_payload() {
        let runtime = make_runtime();
        assert!(
            std::env::var("QUARTO_EXTENSION_SUBTREES_DIR").is_err(),
            "test process should not have this env var set"
        );

        let roots = builtin_extension_subtree_roots(&runtime);
        assert_eq!(
            roots.len(),
            2,
            "the orange-book and julia-engine subtree payloads should both be registered; got {roots:?}"
        );
        assert!(
            roots
                .iter()
                .any(|r| r.join("julia-engine/_extension.yml").is_file()),
            "one extracted payload root should contain julia-engine/_extension.yml \
             (roots scan a subtree's _extensions/ dir, so its children are extensions): {roots:?}"
        );
    }

    /// The bundled julia-engine extension is discovered with zero
    /// `_extensions/` install, and its static declarations (`name`,
    /// `claims`, `file-extensions`) parse and reach the claim-lookup path —
    /// pass-1 resolution with no engine load.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn bundled_julia_engine_discovered_with_static_declarations() {
        use crate::extension::types::{EngineContribution, lookup_static_claim};

        let runtime = make_runtime();
        assert!(
            std::env::var("QUARTO_EXTENSION_SUBTREES_DIR").is_err(),
            "test process should not have this env var set"
        );

        let roots = all_builtin_extension_roots(&runtime);
        let root_refs: Vec<&std::path::Path> = roots.iter().map(|p| p.as_path()).collect();

        let tmp = tempfile::TempDir::new().unwrap();
        let input = tmp.path().join("test.qmd");
        let (extensions, diags) =
            crate::extension::discover_extensions(&input, None, &root_refs, &runtime);
        assert!(
            diags.is_empty(),
            "discovery of bundled extensions should produce no diagnostics; got {diags:?}"
        );

        let julia = extensions
            .iter()
            .find(|e| e.id.name == "julia-engine")
            .expect("bundled julia-engine extension should be discovered with zero install");
        let (name, claims, file_extensions) = julia
            .contributes
            .engines
            .iter()
            .find_map(|e| match e {
                EngineContribution::External {
                    name,
                    claims,
                    file_extensions,
                    ..
                } => Some((name, claims, file_extensions)),
                _ => None,
            })
            .expect("julia-engine should contribute an external engine");

        assert_eq!(name.as_deref(), Some("julia"));
        let claims = claims
            .as_ref()
            .expect("bundled manifest should carry static claims");
        assert!(
            matches!(
                lookup_static_claim(claims, "julia", None),
                crate::engine::LanguageClaim::Primary(_)
            ),
            "lowercase julia should hit the static primary claim"
        );
        assert!(
            matches!(
                lookup_static_claim(claims, "Julia", None),
                crate::engine::LanguageClaim::Primary(_)
            ),
            "Julia should hit the static claim too (case-insensitive, epic Step 3)"
        );
        assert_eq!(
            file_extensions.as_deref(),
            Some(&["jl".to_string()][..]),
            "file-extensions should parse normalized (undotted, lowercase)"
        );
    }
}
