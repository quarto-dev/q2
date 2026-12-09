/*
 * dependency.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Shared helpers for storing HTML dependencies as artifacts and
 * pushing text includes onto PandocIncludes.
 */

//! HTML dependency and text include processing.
//!
//! These helpers are shared between shortcode resolution (Phase 3)
//! and user filter execution (Phase 4). They convert Lua-extracted
//! `HtmlDependency` and `TextInclude` values into pipeline artifacts
//! and `PandocIncludes` entries.

use std::path::{Component, Path, PathBuf};

use pampa::lua::{
    DependencyFile, HtmlDependency, IncludeLocation, TextInclude,
    is_valid_dependency_attribute_name, is_valid_dependency_file_name,
};
use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_system_runtime::SystemRuntime;
use quarto_util::path::normalize_lexically;
use quarto_util::to_forward_slashes;

use crate::artifact::{Artifact, ArtifactScope, ArtifactStore};
use crate::stage::PandocIncludes;

/// Store HTML dependencies as artifacts.
///
/// For each dependency, reads its stylesheet, script and resource files via
/// the runtime and stores them as `css:{name}[:{version}]:{file}`,
/// `js:{name}[:{version}]:{file}` and `res:{name}[:{version}]:{file}`
/// artifacts, at `libs/{name}[/{version}]/{file}` relative to the scope
/// root. `{file}` is the output path chosen by [`output_path`]: the
/// file's layout relative to the registering filter, unless an explicit
/// `name` or a missing `base_dir` says otherwise (issue #1412).
///
/// # Versioning (bd-add-html-dependency-version-5tnub5ds)
///
/// A dependency that declares a `version` nests one level deeper —
/// `libs/{name}/{version}/{filename}` — and carries the version in its
/// artifact key. **Both halves matter**: without the version in the key, two
/// renders that produce different versions of one dependency collapse onto a
/// single artifact and the older render's assets are clobbered. That is the
/// requirement `freeze` will depend on, which is the only reason this crate
/// honors `version` at all — see
/// `claude-notes/plans/2026-08-14-add-html-dependency-version.md`.
///
/// Dependencies without a `version` keep the flat `libs/{name}/{filename}`
/// layout unchanged. Note that this is Quarto 1's layout for *built-in*
/// dependencies; Quarto 1 puts Lua-registered ones under
/// `quarto-contrib/{name}-{version}/`, which q2 deliberately does not mirror
/// (q2 has no notion of "external" dependencies, and makes no longevity
/// promise about `_site` internals).
///
/// Phase 5: extension dependencies are tagged
/// [`ArtifactScope::Project`] — under a website project they
/// land at `_site/site_libs/libs/{name}/{filename}` once,
/// deduplicated across all pages that reference the same
/// extension. Single-doc renders treat Project scope identically
/// to Page scope (resolved via the per-page resource directory),
/// preserving pre-Phase-5 byte-identical behavior.
///
/// ## Two distinct deduplication layers
///
/// **Layer 1 — cross-page project dedup** (`ArtifactScope::Project`):
/// The artifact store's `merge_into_project` deduplicates artifacts
/// that are shared across pages in a website project. When two pages
/// register the same extension (same `name`, same file bytes), the
/// second registration is silently skipped. A byte mismatch at the
/// same artifact key is a hard error surfaced by `merge_into_project`.
/// This layer operates at artifact-store merge time, *not* here.
///
/// **Layer 2 — name-collision first-wins guard** (this function):
/// Prevents two *different* engines (or two calls within a single
/// document's multi-engine sequence) from registering conflicting
/// content under the same dependency `name` — which would silently
/// overwrite the earlier registration in `libs/{name}/`. Detection
/// uses the artifact store as the "seen" record: if any
/// `css:{name}:*`, `js:{name}:*` or `res:{name}:*` artifacts are already
/// present, this is not the first registration.
///
/// - **Not present** (first registration): store all files normally.
/// - **Present with identical content for all files** (benign
///   cross-page re-registration — same engine, same extension,
///   different pages): skip silently, no warning.
/// - **Present with different content for any file** (name
///   collision — two distinct extensions used the same `name`):
///   drop the later registration entirely and push exactly one
///   [`DiagnosticMessage::warning`] naming the dependency `name`.
///
/// The warning string contains the dependency `name` so users can
/// track down which extensions are in conflict. Q1 deduplicates by
/// name only — content-blind, first-wins, always silent
/// (`pandoc-dependencies-html.ts:228-237`). q2 adds a content-equality
/// check because the artifact store is a name-keyed on-disk sink where
/// a silent overwrite would corrupt output: q2 warns on a name
/// collision with *differing* content, and skips identical
/// re-registration silently.
pub fn store_html_dependencies(
    deps: Vec<HtmlDependency>,
    artifacts: &mut ArtifactStore,
    runtime: &dyn SystemRuntime,
    diagnostics: &mut Vec<DiagnosticMessage>,
) {
    for dep in deps {
        // `name` for unversioned deps, `name:version` / `name/version` when a
        // version is declared. Empty for unversioned so existing keys and
        // paths are byte-identical to what they were before versioning.
        let key_qualifier = dep
            .version
            .as_deref()
            .map_or_else(String::new, |v| format!(":{v}"));
        let path_qualifier = dep
            .version
            .as_deref()
            .map_or_else(String::new, |v| format!("/{v}"));

        let mut plan = plan_dependency_files(&dep, &key_qualifier, &path_qualifier);
        // Issue #1412, Part B: the local files the stylesheets refer to.
        // Their warnings are only reported for a first registration, like
        // every other diagnostic about the dependency's files.
        let reference_warnings =
            plan_stylesheet_references(&dep, &key_qualifier, &path_qualifier, &mut plan, runtime);

        // Layer 2 — name-collision first-wins guard.
        //
        // Check whether this dep name was already registered by looking for
        // any of its artifact kinds under `{kind}:{name}[:{version}]:` in the
        // store. We use `get_by_prefix` rather than a separate "seen" set
        // so the store itself is the single source of truth, and the guard
        // works across multiple `store_html_dependencies` calls (i.e. across
        // the multi-engine loop in `EngineExecutionStage`).
        //
        // The prefix is **version-qualified**: two different versions of one
        // dependency are distinct artifacts by design (that is the whole point
        // of bd-add-html-dependency-version-5tnub5ds — `freeze` needs the old
        // version to survive), so they must not read as a name collision.
        let is_first_registration = FileKind::ALL.iter().all(|kind| {
            artifacts
                .get_by_prefix(&format!(
                    "{}:{}{}:",
                    kind.key_prefix(),
                    dep.name,
                    key_qualifier
                ))
                .is_empty()
        });

        if !is_first_registration {
            // This dep name is already in the store. The incoming files are
            // either byte-for-byte identical (benign cross-page
            // re-registration: skip silently; Layer 1 handles dedup at merge
            // time) or not (name collision: drop the later registration
            // entirely, first-wins, and emit one warning). A file missing
            // from the store, or unreadable, counts as different.
            let is_identical = plan.iter().all(|file| {
                match (artifacts.get(&file.key), runtime.file_read(&file.source)) {
                    (Some(stored), Ok(incoming)) => stored.content == incoming,
                    _ => false,
                }
            });
            if !is_identical {
                diagnostics.push(DiagnosticMessage::warning(format!(
                    "HTML dependency '{}' was registered with different content by a later \
                     engine or extension; the first registration wins and the later one is \
                     dropped. Check that only one extension uses the dependency name '{}'.",
                    dep.name, dep.name
                )));
            }
            continue;
        }

        // First registration: store all files.
        diagnostics.extend(reference_warnings);
        for file in &plan {
            match runtime.file_read(&file.source) {
                Ok(content) => {
                    artifacts.store(
                        &file.key,
                        Artifact::from_bytes(content, file.kind.content_type())
                            .with_path(&file.rel_path)
                            .with_scope(ArtifactScope::Project)
                            .with_link_attribs(file.attribs.iter().cloned()),
                    );
                }
                Err(e) => {
                    diagnostics.push(DiagnosticMessage::warning(format!(
                        "Failed to read {} '{}': {}",
                        file.kind.noun(),
                        file.source.display(),
                        e
                    )));
                }
            }
        }
    }
}

/// The kinds of file a dependency carries. The key prefix decides how a
/// file is used downstream: `css:` artifacts become `<link>` tags and `js:`
/// artifacts `<script>` tags (`collect_artifact_urls` in
/// `stage/stages/apply_template.rs`); `res:` artifacts are only copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Stylesheet,
    Script,
    /// A `resources` entry (issue #1412): copied, never linked or loaded.
    Resource,
}

impl FileKind {
    const ALL: [FileKind; 3] = [FileKind::Stylesheet, FileKind::Script, FileKind::Resource];

    fn key_prefix(self) -> &'static str {
        match self {
            FileKind::Stylesheet => "css",
            FileKind::Script => "js",
            FileKind::Resource => "res",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            FileKind::Stylesheet => "text/css",
            FileKind::Script => "text/javascript",
            // Nothing downstream dispatches on a resource's content type.
            FileKind::Resource => "application/octet-stream",
        }
    }

    /// For diagnostics.
    fn noun(self) -> &'static str {
        match self {
            FileKind::Stylesheet => "stylesheet",
            FileKind::Script => "script",
            FileKind::Resource => "resource",
        }
    }

    /// Output name used when a source path has no file name at all.
    fn fallback_name(self) -> &'static str {
        match self {
            FileKind::Stylesheet => "style.css",
            FileKind::Script => "script.js",
            FileKind::Resource => "resource",
        }
    }
}

/// One dependency file, with where it is read from and where it goes.
#[derive(Debug)]
struct PlannedFile {
    kind: FileKind,
    source: PathBuf,
    /// `{kind}:{name}[:{version}]:{output path}`.
    key: String,
    /// `libs/{name}[/{version}]/{output path}`, forward slashes.
    rel_path: String,
    /// Extra attributes for the `<script>` / `<link>` tag (issue #1507).
    /// Always empty for resources, which get no tag.
    attribs: Vec<(String, String)>,
}

fn plan_dependency_files(
    dep: &HtmlDependency,
    key_qualifier: &str,
    path_qualifier: &str,
) -> Vec<PlannedFile> {
    let groups = [
        (FileKind::Stylesheet, &dep.stylesheets),
        (FileKind::Script, &dep.scripts),
        (FileKind::Resource, &dep.resources),
    ];
    groups
        .into_iter()
        .flat_map(|(kind, files)| files.iter().map(move |file| (kind, file)))
        .map(|(kind, file)| {
            let output = output_path(file, dep.base_dir.as_deref(), kind);
            PlannedFile {
                kind,
                source: file.path.clone(),
                key: format!(
                    "{}:{}{}:{}",
                    kind.key_prefix(),
                    dep.name,
                    key_qualifier,
                    output
                ),
                rel_path: format!("libs/{}{}/{}", dep.name, path_qualifier, output),
                attribs: tag_attribs(file, kind),
            }
        })
        .collect()
}

/// The attributes a dependency file's tag carries. Names that are not
/// valid attribute names (only reachable through a hand-written engine
/// capture; Lua rejects them at registration) are dropped, since they are
/// written into the tag unescaped.
fn tag_attribs(file: &DependencyFile, kind: FileKind) -> Vec<(String, String)> {
    if kind == FileKind::Resource {
        return Vec::new();
    }
    file.attribs
        .iter()
        .filter(|(name, _)| is_valid_dependency_attribute_name(name))
        .cloned()
        .collect()
}

/// A dependency file's output path relative to the dependency directory
/// (issue #1412, decision D5), forward slashes, in order of preference:
///
/// 1. the explicit `name` sub-field of a `{name, path}` entry
///    (bd-mcy2316m), when it is a valid in-directory relative path;
/// 2. the file's path relative to `base_dir` (the registering filter's
///    directory), after lexical normalization, when it lies inside it —
///    so `css/player.css` and `fonts/x.woff2` keep their relative
///    positions and the stylesheet's `url(../fonts/x.woff2)` still
///    resolves;
/// 3. the file's base name (the original flat layout; always the case for
///    engine dependencies, which carry no `base_dir`).
fn output_path(file: &DependencyFile, base_dir: Option<&Path>, kind: FileKind) -> String {
    if let Some(name) = file
        .name
        .as_deref()
        .filter(|n| is_valid_dependency_file_name(n))
    {
        return to_forward_slashes(&normalize_lexically(Path::new(name)));
    }
    if let Some(base) = base_dir {
        let source = normalize_lexically(&file.path);
        if let Ok(rel) = source.strip_prefix(normalize_lexically(base))
            && !rel.as_os_str().is_empty()
            && rel.components().all(|c| matches!(c, Component::Normal(_)))
        {
            return to_forward_slashes(rel);
        }
    }
    file.path.file_name().map_or_else(
        || kind.fallback_name().to_string(),
        |f| f.to_string_lossy().to_string(),
    )
}

/// Add the local files `dep`'s stylesheets refer to, with `url()` or
/// `@import`, to `plan` as resources at the same relative position from
/// the stored stylesheet (issue #1412, Part B), and return the warnings
/// for references that cannot be honored.
///
/// The stylesheet bytes are never rewritten. A reference works unchanged
/// exactly when its target, resolved from the stylesheet's *output*
/// location, stays inside the dependency directory; one that would climb
/// out of it is reported (Q-11-8) and not copied. Imported local
/// stylesheets are planned and scanned in turn; a visited set stops
/// cycles. Missing targets are reported (Q-11-8), except that the targets
/// of one `@font-face` rule's `src` are a fallback list and are reported
/// only when none of them is usable (decision D2).
fn plan_stylesheet_references(
    dep: &HtmlDependency,
    key_qualifier: &str,
    path_qualifier: &str,
    plan: &mut Vec<PlannedFile>,
    runtime: &dyn SystemRuntime,
) -> Vec<DiagnosticMessage> {
    let mut warnings = Vec::new();
    // Lookup only, never iterated: order cannot leak into output.
    let mut visited: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut queue: std::collections::VecDeque<(PathBuf, PathBuf)> = dep
        .stylesheets
        .iter()
        .map(|file| {
            (
                file.path.clone(),
                PathBuf::from(output_path(
                    file,
                    dep.base_dir.as_deref(),
                    FileKind::Stylesheet,
                )),
            )
        })
        .collect();

    while let Some((source, output)) = queue.pop_front() {
        if !visited.insert(normalize_lexically(&source)) {
            continue;
        }
        // An unreadable stylesheet is reported when it is stored.
        let Ok(css) = runtime.file_read_string(&source) else {
            continue;
        };
        let source_dir = source.parent().unwrap_or(Path::new(""));
        let output_dir = output.parent().unwrap_or(Path::new(""));

        // Font-face rule index → (any usable target?, unusable targets).
        let mut font_faces: Vec<(usize, bool, Vec<String>)> = Vec::new();
        for reference in crate::css_refs::local_references(&css) {
            let target_source = normalize_lexically(&source_dir.join(&reference.target));
            let target_output = normalize_lexically(&output_dir.join(&reference.target));
            let exists = runtime
                .path_exists(&target_source, Some(quarto_system_runtime::PathKind::File))
                .unwrap_or(false);
            let escapes = !target_output
                .components()
                .all(|c| matches!(c, Component::Normal(_)));
            let usable = exists && !escapes;

            if let Some(rule) = reference.font_face {
                let entry = match font_faces.iter().position(|(r, _, _)| *r == rule) {
                    Some(i) => &mut font_faces[i],
                    None => {
                        font_faces.push((rule, false, Vec::new()));
                        font_faces.last_mut().expect("just pushed")
                    }
                };
                if usable {
                    entry.1 = true;
                } else {
                    entry.2.push(reference.target.clone());
                }
            } else if !exists {
                warnings.push(reference_warning(
                    dep,
                    &source,
                    &format!(
                        "refers to `{}`, which does not exist, so the browser will not find it",
                        reference.target
                    ),
                ));
            } else if escapes {
                warnings.push(reference_warning(
                    dep,
                    &source,
                    &format!(
                        "refers to `{}`, which lies outside the dependency's folder, so it \
                         is not copied and the browser will not find it",
                        reference.target
                    ),
                ));
            }

            if !usable {
                continue;
            }
            let output_rel = to_forward_slashes(&target_output);
            let rel_path = format!("libs/{}{}/{}", dep.name, path_qualifier, output_rel);
            if !plan.iter().any(|planned| planned.rel_path == rel_path) {
                plan.push(PlannedFile {
                    kind: FileKind::Resource,
                    source: target_source.clone(),
                    key: format!(
                        "{}:{}{}:{}",
                        FileKind::Resource.key_prefix(),
                        dep.name,
                        key_qualifier,
                        output_rel
                    ),
                    rel_path,
                    attribs: Vec::new(),
                });
            }
            if reference.is_import {
                queue.push_back((target_source, target_output));
            }
        }

        for (_, any_usable, unusable) in font_faces {
            if any_usable {
                continue;
            }
            let listed = unusable
                .iter()
                .map(|t| format!("`{t}`"))
                .collect::<Vec<_>>()
                .join(", ");
            warnings.push(reference_warning(
                dep,
                &source,
                &format!(
                    "declares an `@font-face` rule none of whose files can be copied \
                     ({listed}): each one is missing or lies outside the dependency's \
                     folder, so the browser cannot load the font"
                ),
            ));
        }
    }
    warnings
}

fn reference_warning(dep: &HtmlDependency, stylesheet: &Path, what: &str) -> DiagnosticMessage {
    let stylesheet_name = stylesheet.file_name().map_or_else(
        || stylesheet.display().to_string(),
        |f| f.to_string_lossy().to_string(),
    );
    DiagnosticMessageBuilder::warning("HTML dependency stylesheet reference not copied")
        .with_code("Q-11-8")
        .problem(format!(
            "The stylesheet `{stylesheet_name}` of HTML dependency `{}` {what}. \
             (Stylesheet: `{}`.)",
            dep.name,
            stylesheet.display()
        ))
        .add_hint(
            "Ship the file inside the folder of the filter that registers the dependency, \
             at the path the stylesheet uses, or fix the reference.",
        )
        .build()
}

/// Push text includes onto PandocIncludes.
pub fn push_text_includes(includes: Vec<TextInclude>, pandoc_includes: &mut PandocIncludes) {
    for include in includes {
        match include.location {
            IncludeLocation::InHeader => pandoc_includes.header_includes.push(include.content),
            IncludeLocation::BeforeBody => pandoc_includes.include_before.push(include.content),
            IncludeLocation::AfterBody => pandoc_includes.include_after.push(include.content),
        }
    }
}

// ============================================================================
// Tests (Row 13 of Test Seam Spec)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use pampa::lua::DependencyFile;
    use quarto_system_runtime::NativeRuntime;
    use std::path::{Path, PathBuf};

    // -----------------------------------------------------------------------
    // Row 13 — name-collision guard: first-wins, one warning, content check.
    //
    // Two HtmlDependency values share the name "jquery" but carry *different*
    // stylesheet bytes.  After one call to `store_html_dependencies` with
    // both deps:
    //   * Exactly ONE warning is emitted.
    //   * The warning message names "jquery".
    //   * The stored artifact bytes equal the FIRST dep's content, not the
    //     second's (vacuity: we assert which content won, not just "one
    //     survived").
    // -----------------------------------------------------------------------
    #[test]
    fn test_name_collision_first_wins_one_warning() {
        // Write two real CSS files with distinct content into a temp dir.
        let tmp = tempfile::tempdir().expect("temp dir");
        let css_v1 = tmp.path().join("v1").join("jquery.css");
        let css_v2 = tmp.path().join("v2").join("jquery.css");
        std::fs::create_dir_all(css_v1.parent().unwrap()).unwrap();
        std::fs::create_dir_all(css_v2.parent().unwrap()).unwrap();

        let content_v1 = b"/* jquery v1 */".to_vec();
        let content_v2 = b"/* jquery v2 - different! */".to_vec();
        assert_ne!(content_v1, content_v2, "test setup: contents must differ");

        std::fs::write(&css_v1, &content_v1).unwrap();
        std::fs::write(&css_v2, &content_v2).unwrap();

        let runtime = NativeRuntime::new();

        let dep_first = HtmlDependency {
            name: "jquery".to_string(),
            version: None,
            stylesheets: vec![(css_v1.clone()).into()],
            scripts: vec![],
            ..Default::default()
        };
        let dep_second = HtmlDependency {
            name: "jquery".to_string(),
            version: None,
            stylesheets: vec![(css_v2.clone()).into()],
            scripts: vec![],
            ..Default::default()
        };

        let mut store = ArtifactStore::new();
        let mut diagnostics: Vec<DiagnosticMessage> = Vec::new();

        store_html_dependencies(
            vec![dep_first, dep_second],
            &mut store,
            &runtime,
            &mut diagnostics,
        );

        // Exactly one warning for the name collision.
        assert_eq!(
            diagnostics.len(),
            1,
            "expected exactly one warning; got: {:#?}",
            diagnostics
        );

        // Warning must name the dependency.
        let warning_text = format!("{:?}", diagnostics[0]);
        assert!(
            warning_text.contains("jquery"),
            "warning must name 'jquery'; got: {}",
            warning_text
        );

        // The FIRST registration's content must be stored, not the second's.
        // (Vacuity: content_v1 != content_v2, so this is a real constraint.)
        let stored = store
            .get("css:jquery:jquery.css")
            .expect("artifact must be present after first registration");
        assert_eq!(
            stored.content, content_v1,
            "first registration's bytes must win; second registration must be dropped"
        );
        assert_ne!(
            stored.content, content_v2,
            "second registration's bytes must NOT be stored"
        );
    }

    // -----------------------------------------------------------------------
    // Companion to Row 13: two registrations of the SAME content produce ZERO
    // warnings (benign cross-page re-registration path).
    // -----------------------------------------------------------------------
    #[test]
    fn test_same_content_no_warning() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let css_path = tmp.path().join("jquery.css");
        let content = b"/* jquery */".to_vec();
        std::fs::write(&css_path, &content).unwrap();

        let runtime = NativeRuntime::new();

        let dep1 = HtmlDependency {
            name: "jquery".to_string(),
            version: None,
            stylesheets: vec![(css_path.clone()).into()],
            scripts: vec![],
            ..Default::default()
        };
        let dep2 = HtmlDependency {
            name: "jquery".to_string(),
            version: None,
            stylesheets: vec![(css_path.clone()).into()],
            scripts: vec![],
            ..Default::default()
        };

        let mut store = ArtifactStore::new();
        let mut diagnostics: Vec<DiagnosticMessage> = Vec::new();

        store_html_dependencies(vec![dep1, dep2], &mut store, &runtime, &mut diagnostics);

        assert_eq!(
            diagnostics.len(),
            0,
            "same-content re-registration must produce zero warnings; got: {:#?}",
            diagnostics
        );

        // Still exactly one artifact in the store.
        assert_eq!(store.get_by_prefix("css:jquery:").len(), 1);
        assert_eq!(store.get("css:jquery:jquery.css").unwrap().content, content);
    }

    /// Write `files` into a fresh temp dir and return it plus the absolute
    /// paths, so `store_html_dependencies` can read them through the real
    /// native runtime rather than a mock.
    fn fixture(files: &[(&str, &str)]) -> (tempfile::TempDir, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let paths = files
            .iter()
            .map(|(name, contents)| {
                let path = dir.path().join(name);
                std::fs::write(&path, contents).unwrap();
                path
            })
            .collect();
        (dir, paths)
    }

    fn store(deps: Vec<HtmlDependency>) -> (ArtifactStore, Vec<DiagnosticMessage>) {
        let runtime = quarto_system_runtime::NativeRuntime::new();
        let mut artifacts = ArtifactStore::new();
        let mut diagnostics = Vec::new();
        store_html_dependencies(deps, &mut artifacts, &runtime, &mut diagnostics);
        (artifacts, diagnostics)
    }

    /// The artifact's relative path, as a forward-slashed string.
    fn path_of(artifacts: &ArtifactStore, key: &str) -> String {
        artifacts
            .get(key)
            .unwrap_or_else(|| {
                panic!(
                    "no artifact at key {key:?}; keys present: {:?}",
                    artifacts.keys().collect::<Vec<_>>()
                )
            })
            .path
            .as_ref()
            .expect("dependency artifacts always carry a path")
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// An unversioned dependency keeps the pre-existing `libs/{name}/`
    /// layout — unchanged by bd-add-html-dependency-version-5tnub5ds.
    #[test]
    fn unversioned_dependency_keeps_flat_libs_path() {
        let (_dir, paths) = fixture(&[("dep.js", "console.log(1)")]);
        let (artifacts, diagnostics) = store(vec![HtmlDependency {
            name: "plain".to_string(),
            version: None,
            stylesheets: vec![],
            scripts: paths.into_iter().map(Into::into).collect(),
            ..Default::default()
        }]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(path_of(&artifacts, "js:plain:dep.js"), "libs/plain/dep.js");
    }

    /// A versioned dependency nests under the version.
    #[test]
    fn versioned_dependency_nests_under_version() {
        let (_dir, paths) = fixture(&[("dep.js", "console.log(1)")]);
        let (artifacts, diagnostics) = store(vec![HtmlDependency {
            name: "versioned".to_string(),
            version: Some("1.0.0".to_string()),
            stylesheets: vec![],
            scripts: paths.into_iter().map(Into::into).collect(),
            ..Default::default()
        }]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            path_of(&artifacts, "js:versioned:1.0.0:dep.js"),
            "libs/versioned/1.0.0/dep.js"
        );
    }

    /// The `freeze` requirement: two renders that produce different versions
    /// of one dependency must not collapse onto a single artifact, or the
    /// older frozen page loses its assets. Here both registrations arrive in
    /// one store, which is the strongest form of the same check.
    #[test]
    fn two_versions_of_one_dependency_produce_two_artifacts() {
        let (_dir, old) = fixture(&[("dep.js", "OLD")]);
        let (_dir2, new) = fixture(&[("dep.js", "NEW")]);
        let (artifacts, diagnostics) = store(vec![
            HtmlDependency {
                name: "lib".to_string(),
                version: Some("1.0.0".to_string()),
                stylesheets: vec![],
                scripts: old.into_iter().map(Into::into).collect(),
                ..Default::default()
            },
            HtmlDependency {
                name: "lib".to_string(),
                version: Some("2.0.0".to_string()),
                stylesheets: vec![],
                scripts: new.into_iter().map(Into::into).collect(),
                ..Default::default()
            },
        ]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(artifacts.len(), 2, "versions must not collapse");
        assert_eq!(
            path_of(&artifacts, "js:lib:1.0.0:dep.js"),
            "libs/lib/1.0.0/dep.js"
        );
        assert_eq!(
            path_of(&artifacts, "js:lib:2.0.0:dep.js"),
            "libs/lib/2.0.0/dep.js"
        );
        assert_eq!(
            artifacts.get("js:lib:1.0.0:dep.js").unwrap().content,
            b"OLD"
        );
        assert_eq!(
            artifacts.get("js:lib:2.0.0:dep.js").unwrap().content,
            b"NEW"
        );
    }

    #[test]
    fn versioned_stylesheets_nest_too() {
        let (_dir, paths) = fixture(&[("dep.css", "body{}")]);
        let (artifacts, _) = store(vec![HtmlDependency {
            name: "styled".to_string(),
            version: Some("0.3.1".to_string()),
            stylesheets: paths.into_iter().map(Into::into).collect(),
            scripts: vec![],
            ..Default::default()
        }]);

        assert_eq!(
            path_of(&artifacts, "css:styled:0.3.1:dep.css"),
            "libs/styled/0.3.1/dep.css"
        );
    }

    // ---------------------------------------------------------------------
    // Output layout (issue #1412, decision D5) and the `name` sub-field
    // (bd-mcy2316m).
    // ---------------------------------------------------------------------

    /// Write `contents` at `rel` under `root`, creating parent directories,
    /// and return the absolute path.
    fn write(root: &Path, rel: &str, contents: &str) -> PathBuf {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    /// A file inside the registering filter's directory keeps its layout
    /// relative to it, so the stylesheet's relative references still work.
    #[test]
    fn file_under_base_dir_keeps_its_relative_layout() {
        let dir = tempfile::tempdir().unwrap();
        let css = write(dir.path(), "css/player.css", "body{}");
        let (artifacts, diagnostics) = store(vec![HtmlDependency {
            name: "player".to_string(),
            version: Some("1.0.0".to_string()),
            stylesheets: vec![css.into()],
            base_dir: Some(dir.path().to_path_buf()),
            ..Default::default()
        }]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            path_of(&artifacts, "css:player:1.0.0:css/player.css"),
            "libs/player/1.0.0/css/player.css"
        );
    }

    /// `.`/`..` in the source spelling do not leak into the output path.
    #[test]
    fn file_under_base_dir_is_normalized_lexically() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "css/a.css", "a{}");
        let spelled = dir.path().join("js/../css/./a.css");
        std::fs::create_dir_all(dir.path().join("js")).unwrap();
        let (artifacts, _) = store(vec![HtmlDependency {
            name: "d".to_string(),
            stylesheets: vec![spelled.into()],
            base_dir: Some(dir.path().to_path_buf()),
            ..Default::default()
        }]);

        assert_eq!(path_of(&artifacts, "css:d:css/a.css"), "libs/d/css/a.css");
    }

    /// A file outside the registering filter's directory has no layout to
    /// keep, and is stored by base name as before.
    #[test]
    fn file_outside_base_dir_is_stored_flat() {
        let dir = tempfile::tempdir().unwrap();
        let shared = write(dir.path(), "shared/x.css", "x{}");
        let (artifacts, _) = store(vec![HtmlDependency {
            name: "d".to_string(),
            stylesheets: vec![shared.into()],
            base_dir: Some(dir.path().join("ext")),
            ..Default::default()
        }]);

        assert_eq!(path_of(&artifacts, "css:d:x.css"), "libs/d/x.css");
    }

    /// An explicit `name` is the output path, overriding the layout.
    #[test]
    fn explicit_name_is_the_output_path() {
        let dir = tempfile::tempdir().unwrap();
        let src = write(dir.path(), "src/zoom.js", "zoom()");
        let (artifacts, diagnostics) = store(vec![HtmlDependency {
            name: "zoom".to_string(),
            scripts: vec![DependencyFile::new(src).with_name("dist/zoom.min.js")],
            base_dir: Some(dir.path().to_path_buf()),
            ..Default::default()
        }]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            path_of(&artifacts, "js:zoom:dist/zoom.min.js"),
            "libs/zoom/dist/zoom.min.js"
        );
        assert_eq!(
            artifacts.get("js:zoom:dist/zoom.min.js").unwrap().content,
            b"zoom()"
        );
    }

    /// An invalid `name` (only reachable through a hand-written engine
    /// capture; Lua rejects it at registration) never escapes the
    /// dependency directory: it is ignored.
    #[test]
    fn invalid_explicit_name_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let src = write(dir.path(), "zoom.js", "zoom()");
        let (artifacts, _) = store(vec![HtmlDependency {
            name: "zoom".to_string(),
            scripts: vec![DependencyFile::new(src).with_name("../escape.js")],
            ..Default::default()
        }]);

        assert_eq!(path_of(&artifacts, "js:zoom:zoom.js"), "libs/zoom/zoom.js");
    }

    /// `attribs` of a script or stylesheet entry go on its tag (issue
    /// #1507), e.g. `type="module"`; invalid names are dropped.
    #[test]
    fn attribs_are_attached_to_script_and_stylesheet_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let js = write(dir.path(), "demo.js", "import.meta");
        let css = write(dir.path(), "demo.css", "a{}");
        let (artifacts, diagnostics) = store(vec![HtmlDependency {
            name: "demo".to_string(),
            scripts: vec![
                DependencyFile::new(js).with_attribs([("type", "module"), ("bad name", "x")]),
            ],
            stylesheets: vec![DependencyFile::new(css).with_attribs([("media", "print")])],
            ..Default::default()
        }]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            artifacts.get("js:demo:demo.js").unwrap().link_attribs,
            vec![("type".to_string(), "module".to_string())]
        );
        assert_eq!(
            artifacts.get("css:demo:demo.css").unwrap().link_attribs,
            vec![("media".to_string(), "print".to_string())]
        );
    }

    // ---------------------------------------------------------------------
    // `resources` (issue #1412, Part A)
    // ---------------------------------------------------------------------

    /// Resources are copied into the dependency directory with the same
    /// layout rules as stylesheets, but under a `res:` key: they are not
    /// linked or loaded.
    #[test]
    fn resources_are_copied_but_not_linked() {
        let dir = tempfile::tempdir().unwrap();
        let css = write(dir.path(), "player.css", "body{}");
        let notes = write(dir.path(), "notes.txt", "notes");
        let font = write(dir.path(), "fonts/Mono.woff2", "font");
        let (artifacts, diagnostics) = store(vec![HtmlDependency {
            name: "player".to_string(),
            version: Some("1.0.0".to_string()),
            stylesheets: vec![css.into()],
            resources: vec![notes.into(), font.into()],
            base_dir: Some(dir.path().to_path_buf()),
            ..Default::default()
        }]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            path_of(&artifacts, "res:player:1.0.0:notes.txt"),
            "libs/player/1.0.0/notes.txt"
        );
        assert_eq!(
            path_of(&artifacts, "res:player:1.0.0:fonts/Mono.woff2"),
            "libs/player/1.0.0/fonts/Mono.woff2"
        );
        let notes_artifact = artifacts.get("res:player:1.0.0:notes.txt").unwrap();
        assert_eq!(notes_artifact.content, b"notes");
        assert_eq!(notes_artifact.scope, ArtifactScope::Project);
        // Only the stylesheet is linked.
        let linked: Vec<_> = artifacts
            .get_by_prefix("css:")
            .into_iter()
            .chain(artifacts.get_by_prefix("js:"))
            .map(|(k, _)| k.to_string())
            .collect();
        assert_eq!(linked, vec!["css:player:1.0.0:player.css".to_string()]);
    }

    fn resources_only(name: &str, path: PathBuf) -> HtmlDependency {
        HtmlDependency {
            name: name.to_string(),
            resources: vec![path.into()],
            ..Default::default()
        }
    }

    /// A dependency with only resources (legal in Quarto 1) is seen by the
    /// collision guard: re-registering it with the same bytes is silent.
    #[test]
    fn resources_only_dependency_reregistration_is_silent() {
        let (_dir, paths) = fixture(&[("data.json", "{}")]);
        let (artifacts, diagnostics) = store(vec![
            resources_only("data", paths[0].clone()),
            resources_only("data", paths[0].clone()),
        ]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(artifacts.len(), 1);
    }

    /// ... and re-registering it with different bytes is a collision: one
    /// warning, first wins.
    #[test]
    fn resources_only_dependency_collision_warns_and_keeps_first() {
        let (_dir, first) = fixture(&[("data.json", "FIRST")]);
        let (_dir2, second) = fixture(&[("data.json", "SECOND")]);
        let (artifacts, diagnostics) = store(vec![
            resources_only("data", first[0].clone()),
            resources_only("data", second[0].clone()),
        ]);

        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert!(format!("{:?}", diagnostics[0]).contains("'data'"));
        assert_eq!(
            artifacts.get("res:data:data.json").unwrap().content,
            b"FIRST"
        );
    }

    // ---------------------------------------------------------------------
    // Stylesheet reference scan (issue #1412, Part B)
    // ---------------------------------------------------------------------

    /// One dependency with `player.css` as its stylesheet, registered from
    /// `base`.
    fn styled(base: &Path, css: &str) -> HtmlDependency {
        HtmlDependency {
            name: "player".to_string(),
            stylesheets: vec![base.join(css).into()],
            base_dir: Some(base.to_path_buf()),
            ..Default::default()
        }
    }

    fn codes(diagnostics: &[DiagnosticMessage]) -> Vec<Option<String>> {
        diagnostics.iter().map(|d| d.code.clone()).collect()
    }

    #[test]
    fn scan_copies_a_sibling_url_target_and_keeps_the_stylesheet_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let css = "@font-face { font-family: M; src: url(Mono.woff2) format('woff2'); }";
        write(dir.path(), "player.css", css);
        write(dir.path(), "Mono.woff2", "font");
        let (artifacts, diagnostics) = store(vec![styled(dir.path(), "player.css")]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            path_of(&artifacts, "res:player:Mono.woff2"),
            "libs/player/Mono.woff2"
        );
        assert_eq!(
            artifacts.get("res:player:Mono.woff2").unwrap().content,
            b"font"
        );
        assert_eq!(
            artifacts.get("css:player:player.css").unwrap().content,
            css.as_bytes()
        );
    }

    #[test]
    fn scan_copies_nested_and_parent_relative_targets() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "css/player.css",
            "a { background: url(img/bg.png); } b { background: url('../fonts/x.woff2'); }",
        );
        write(dir.path(), "css/img/bg.png", "png");
        write(dir.path(), "fonts/x.woff2", "woff2");
        let (artifacts, diagnostics) = store(vec![styled(dir.path(), "css/player.css")]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            path_of(&artifacts, "res:player:css/img/bg.png"),
            "libs/player/css/img/bg.png"
        );
        assert_eq!(
            path_of(&artifacts, "res:player:fonts/x.woff2"),
            "libs/player/fonts/x.woff2"
        );
    }

    #[test]
    fn scan_warns_about_a_missing_target() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "player.css",
            "a { background: url(missing.png); }",
        );
        let (artifacts, diagnostics) = store(vec![styled(dir.path(), "player.css")]);

        assert_eq!(codes(&diagnostics), vec![Some("Q-11-8".to_string())]);
        let text = format!("{:?}", diagnostics[0]);
        assert!(text.contains("missing.png"), "{text}");
        assert!(text.contains("player.css"), "{text}");
        assert!(artifacts.get_by_prefix("res:").is_empty());
    }

    #[test]
    fn scan_warns_and_skips_a_target_outside_the_dependency_directory() {
        let dir = tempfile::tempdir().unwrap();
        let ext = dir.path().join("ext");
        write(&ext, "player.css", "a { background: url(../outside.png); }");
        write(dir.path(), "outside.png", "png");
        let (artifacts, diagnostics) = store(vec![styled(&ext, "player.css")]);

        assert_eq!(codes(&diagnostics), vec![Some("Q-11-8".to_string())]);
        let text = format!("{:?}", diagnostics[0]);
        assert!(text.contains("../outside.png"), "{text}");
        assert!(artifacts.get_by_prefix("res:").is_empty());
    }

    /// Decision D2: the targets of one `@font-face` `src` are a fallback
    /// list. A rule with at least one existing target is fine; a rule with
    /// none gets one warning naming all of them.
    #[test]
    fn font_face_fallbacks_warn_only_when_none_exists() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "player.css",
            r#"
            @font-face { font-family: A; src: url(a.eot); src: url(a.eot?#iefix), url(a.woff2); }
            @font-face { font-family: B; src: url(b.woff2), url(b.woff); }
            "#,
        );
        write(dir.path(), "a.woff2", "a");
        let (artifacts, diagnostics) = store(vec![styled(dir.path(), "player.css")]);

        assert_eq!(codes(&diagnostics), vec![Some("Q-11-8".to_string())]);
        let text = format!("{:?}", diagnostics[0]);
        assert!(
            text.contains("b.woff2") && text.contains("b.woff"),
            "{text}"
        );
        assert!(!text.contains("a.eot"), "{text}");
        assert_eq!(artifacts.get("res:player:a.woff2").unwrap().content, b"a");
    }

    #[test]
    fn scan_follows_imports_and_stops_on_cycles() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "player.css", "@import 'parts/base.css';");
        write(
            dir.path(),
            "parts/base.css",
            "@import '../player.css'; a { background: url(bg.png); }",
        );
        write(dir.path(), "parts/bg.png", "png");
        let (artifacts, diagnostics) = store(vec![styled(dir.path(), "player.css")]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            path_of(&artifacts, "res:player:parts/base.css"),
            "libs/player/parts/base.css"
        );
        assert_eq!(
            path_of(&artifacts, "res:player:parts/bg.png"),
            "libs/player/parts/bg.png"
        );
        // The cycle back to player.css does not store it a second time.
        assert_eq!(
            artifacts.len(),
            3,
            "{:?}",
            artifacts.keys().collect::<Vec<_>>()
        );
    }

    /// A file listed in `resources` and referenced by the stylesheet is
    /// stored once, without a warning.
    #[test]
    fn a_referenced_resource_is_stored_once() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "player.css", "a { background: url(bg.png); }");
        let png = write(dir.path(), "bg.png", "png");
        let mut dep = styled(dir.path(), "player.css");
        dep.resources = vec![png.into()];
        let (artifacts, diagnostics) = store(vec![dep]);

        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(artifacts.len(), 2);
    }

    /// Referenced files take part in the collision guard: the same
    /// stylesheet with a different font is a collision.
    #[test]
    fn referenced_files_take_part_in_the_collision_guard() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        for (dir, font) in [(&first, "FIRST"), (&second, "SECOND")] {
            write(dir.path(), "player.css", "a { src: url(f.woff2); }");
            write(dir.path(), "f.woff2", font);
        }
        let (artifacts, diagnostics) = store(vec![
            styled(first.path(), "player.css"),
            styled(second.path(), "player.css"),
        ]);

        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(
            artifacts.get("res:player:f.woff2").unwrap().content,
            b"FIRST"
        );
    }

    /// A benign re-registration reports a missing target only once.
    #[test]
    fn a_missing_target_is_reported_once_per_registration() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "player.css",
            "a { background: url(missing.png); }",
        );
        let (_, diagnostics) = store(vec![
            styled(dir.path(), "player.css"),
            styled(dir.path(), "player.css"),
        ]);

        assert_eq!(codes(&diagnostics), vec![Some("Q-11-8".to_string())]);
    }
}
