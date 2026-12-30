/*
 * extension/discover.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Extension discovery from _extensions/ directories.
 */

//! Extension discovery from `_extensions/` directories.

use std::path::{Path, PathBuf};

use quarto_system_runtime::{PathKind, SystemRuntime};

use super::read::{read_extension, read_extension_with_org};
use super::types::Extension;
use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

/// Discover all extensions available for a document.
///
/// Searches `_extensions/` directories in the project hierarchy,
/// walking from the input file's directory up to the project root.
///
/// `builtin_extension_roots` are scanned **first, in order** (lowest
/// priority) — e.g. the regular built-in extensions dir followed by any
/// vendored extension-subtree payloads. User extensions discovered later
/// appear later in the vec, and `find_extension()` returns the last match —
/// so user extensions override built-ins with the same name, regardless of
/// which builtin root contributed them.
pub fn discover_extensions(
    input: &Path,
    project_dir: Option<&Path>,
    builtin_extension_roots: &[&Path],
    runtime: &dyn SystemRuntime,
) -> (Vec<Extension>, Vec<DiagnosticMessage>) {
    let found =
        discover_extensions_with_failures(input, project_dir, builtin_extension_roots, runtime);
    (found.extensions, found.diagnostics)
}

/// An extension directory whose manifest failed to load (Q-16-1).
///
/// Names the extension the way a `format:` value would: `name`, with the
/// `organization` when the directory layout is `<org>/<name>/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedExtension {
    pub organization: Option<String>,
    pub name: String,
    pub manifest: PathBuf,
}

impl FailedExtension {
    /// Whether a name as written after parsing a format (`acme` or
    /// `org/acme`) refers to this extension, by [`find_extension`]'s rule.
    pub fn matches(&self, name: &str) -> bool {
        match name.split_once('/') {
            Some((org, n)) => self.name == n && self.organization.as_deref() == Some(org),
            None => self.name == name,
        }
    }
}

/// What [`discover_extensions_with_failures`] found.
#[derive(Debug, Default, Clone)]
pub struct DiscoveredExtensions {
    pub extensions: Vec<Extension>,
    pub diagnostics: Vec<DiagnosticMessage>,
    /// Extensions whose manifest failed to load; one Q-16-1 diagnostic each.
    pub failed: Vec<FailedExtension>,
}

/// [`discover_extensions`] plus the list of extensions that failed to load,
/// so a render that names one can say "installed but failed to load"
/// instead of "not installed".
pub fn discover_extensions_with_failures(
    input: &Path,
    project_dir: Option<&Path>,
    builtin_extension_roots: &[&Path],
    runtime: &dyn SystemRuntime,
) -> DiscoveredExtensions {
    let mut extensions = Vec::new();
    let mut diagnostics = Vec::new();
    let mut failed = Vec::new();
    let mut dirs_to_search = Vec::new();

    // Built-in extensions first (lowest priority), each root in order.
    for builtin_dir in builtin_extension_roots {
        if runtime
            .path_exists(builtin_dir, Some(PathKind::Directory))
            .unwrap_or(false)
        {
            scan_extensions_dir(
                builtin_dir,
                runtime,
                &mut extensions,
                &mut diagnostics,
                &mut failed,
            );
        }
    }

    let start_dir = input.parent().unwrap_or(input);

    if let Some(proj_dir) = project_dir {
        // Walk from input directory up to project root
        let mut current = start_dir.to_path_buf();
        loop {
            dirs_to_search.push(current.join("_extensions"));
            if current == proj_dir {
                break;
            }
            match current.parent() {
                Some(parent) if parent != current => current = parent.to_path_buf(),
                _ => break,
            }
        }
        // Reverse so project-level extensions come first (lower priority)
        dirs_to_search.reverse();
    } else {
        // Single-file mode: only check input's directory
        dirs_to_search.push(start_dir.join("_extensions"));
    }

    for ext_dir in &dirs_to_search {
        if !runtime
            .path_exists(ext_dir, Some(PathKind::Directory))
            .unwrap_or(false)
        {
            continue;
        }

        scan_extensions_dir(
            ext_dir,
            runtime,
            &mut extensions,
            &mut diagnostics,
            &mut failed,
        );
    }

    DiscoveredExtensions {
        extensions,
        diagnostics,
        failed,
    }
}

/// Discover extensions visible at **project-config** time (bd-ad7i1pc6).
///
/// Project-scoped counterpart to [`discover_extensions`]: scans the
/// embedded built-in extensions (lowest priority, when provided) and
/// the **project root's** `_extensions/` only. Per-directory
/// `_extensions/` in subdirectories are deliberately not consulted —
/// this discovery feeds project-level concerns (resolving a custom
/// `project.type` via `contributes.project`, and merging
/// `contributes.metadata.project`), which must not vary per document.
///
/// Runs during `ProjectContext::parse_config`, i.e. *before* the
/// per-document discovery in `StageContext::new`; the two are
/// independent (per-document discovery re-scans and additionally sees
/// subdirectory extensions).
///
/// Same ordering contract as [`discover_extensions`]: built-ins first,
/// user extensions later, so [`find_extension`]'s last-match-wins gives
/// user extensions priority.
pub fn discover_project_extensions(
    project_dir: &Path,
    builtin_extension_roots: &[&Path],
    runtime: &dyn SystemRuntime,
) -> (Vec<Extension>, Vec<DiagnosticMessage>) {
    let mut extensions = Vec::new();
    let mut diagnostics = Vec::new();

    for builtin_dir in builtin_extension_roots {
        if runtime
            .path_exists(builtin_dir, Some(PathKind::Directory))
            .unwrap_or(false)
        {
            scan_extensions_dir(
                builtin_dir,
                runtime,
                &mut extensions,
                &mut diagnostics,
                &mut Vec::new(),
            );
        }
    }

    let ext_dir = project_dir.join("_extensions");
    if runtime
        .path_exists(&ext_dir, Some(PathKind::Directory))
        .unwrap_or(false)
    {
        scan_extensions_dir(
            &ext_dir,
            runtime,
            &mut extensions,
            &mut diagnostics,
            &mut Vec::new(),
        );
    }

    (extensions, diagnostics)
}

/// Read every extension in one `_extensions/` directory.
///
/// Counterpart of Quarto 1's `readExtensions(dir)`: both layouts are
/// recognized (`<dir>/<name>/` and `<dir>/<org>/<name>/`), and a
/// manifest that fails to load becomes a Q-16-1 diagnostic rather than
/// an error. `q2 add` uses this on a staged source and on the install
/// target; render-time discovery goes through [`discover_extensions`].
pub fn read_extensions_dir(
    ext_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> (Vec<Extension>, Vec<DiagnosticMessage>) {
    let mut extensions = Vec::new();
    let mut diagnostics = Vec::new();
    scan_extensions_dir(
        ext_dir,
        runtime,
        &mut extensions,
        &mut diagnostics,
        &mut Vec::new(),
    );
    (extensions, diagnostics)
}

/// Scan all entries in an extensions directory.
fn scan_extensions_dir(
    ext_dir: &Path,
    runtime: &dyn SystemRuntime,
    extensions: &mut Vec<Extension>,
    diagnostics: &mut Vec<DiagnosticMessage>,
    failed: &mut Vec<FailedExtension>,
) {
    let entries = match runtime.dir_list(ext_dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };

    for entry in entries {
        scan_extension_entry(&entry, runtime, extensions, diagnostics, failed);
    }
}

/// Scan a single entry in an `_extensions/` directory.
///
/// Could be an unorganized extension (has `_extension.yml` directly)
/// or an organization directory (contains named extension subdirs).
fn scan_extension_entry(
    entry: &Path,
    runtime: &dyn SystemRuntime,
    extensions: &mut Vec<Extension>,
    diagnostics: &mut Vec<DiagnosticMessage>,
    failed: &mut Vec<FailedExtension>,
) {
    let ext_file = entry.join("_extension.yml");

    // Check for direct _extension.yml (unorganized extension)
    if runtime
        .path_exists(&ext_file, Some(PathKind::File))
        .unwrap_or(false)
    {
        match read_extension(&ext_file, runtime) {
            Ok(ext) => extensions.push(ext),
            Err(e) => {
                diagnostics.push(extension_not_loaded_diagnostic(&ext_file, &e));
                failed.push(FailedExtension {
                    organization: None,
                    name: entry
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    manifest: ext_file.clone(),
                });
            }
        }
        return;
    }

    // Check subdirectories (organized: org/name/)
    // The entry directory name is the organization.
    let org_name = entry.file_name().map(|n| n.to_string_lossy().to_string());
    let sub_entries = match runtime.dir_list(entry) {
        Ok(entries) => entries,
        Err(_) => return,
    };

    for sub_entry in sub_entries {
        let sub_ext_file = sub_entry.join("_extension.yml");
        if runtime
            .path_exists(&sub_ext_file, Some(PathKind::File))
            .unwrap_or(false)
        {
            match read_extension_with_org(&sub_ext_file, org_name.as_deref(), runtime) {
                Ok(ext) => extensions.push(ext),
                Err(e) => {
                    diagnostics.push(extension_not_loaded_diagnostic(&sub_ext_file, &e));
                    failed.push(FailedExtension {
                        organization: org_name.clone(),
                        name: sub_entry
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default(),
                        manifest: sub_ext_file.clone(),
                    });
                }
            }
        }
    }
}

/// Build the Q-16-1 diagnostic for a manifest that could not be loaded.
///
/// Surfacing this at discovery time (instead of a bare log line) is what
/// prevents the failure from being misattributed later as an unknown
/// shortcode in the user's document (bd-nzdm1wry).
fn extension_not_loaded_diagnostic(
    ext_file: &Path,
    err: &crate::error::QuartoError,
) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning("Extension not loaded")
        .with_code("Q-16-1")
        .problem(format!(
            "The extension manifest `{}` could not be loaded: {}",
            ext_file.display(),
            err
        ))
        .add_hint(
            "Shortcodes, filters, and formats contributed by this extension will be unavailable.",
        )
        .build()
}

/// Find a specific extension by name among discovered extensions.
///
/// Returns the **last** match so that user extensions (appended after
/// built-ins) take priority. This matches TS Quarto's "later overwrites
/// earlier" semantics in `loadExtensions()`.
///
/// If `name` contains `/`, split into `org/name` and match both.
/// Otherwise, match by name only (any organization).
pub fn find_extension<'a>(name: &str, extensions: &'a [Extension]) -> Option<&'a Extension> {
    if let Some((org, ext_name)) = name.split_once('/') {
        extensions
            .iter()
            .rfind(|e| e.id.name == ext_name && e.id.organization.as_deref() == Some(org))
    } else {
        extensions.iter().rfind(|e| e.id.name == name)
    }
}

/// A format string that names a custom-writer format of an installed extension (plan 3.4).
///
/// Quarto 1 lets an extension contribute a format whose key ends in `.lua` (`pub.lua`), which
/// renders through Pandoc's custom writer. The string is `<ext>-<key>`; `<ext>` may contain
/// `-`, so each extension is tried by name rather than by splitting. Returns the extension
/// name and the format key. q2 has no custom writers, so callers report Q-16-19.
pub fn custom_writer_format(format: &str, extensions: &[Extension]) -> Option<(String, String)> {
    extensions.iter().find_map(|ext| {
        let rest = format
            .strip_prefix(ext.id.name.as_str())?
            .strip_prefix('-')?;
        ext.contributes
            .formats
            .keys()
            .any(|k| k.ends_with(".lua") && k == rest)
            .then(|| (ext.id.name.clone(), rest.to_string()))
    })
}

/// Parse a format string into extension name and base format.
///
/// Examples:
/// - "html" -> (None, "html")
/// - "acm-html" -> (Some("acm"), "html")
/// - "my-journal-pdf" -> (Some("my-journal"), "pdf")
///
/// Quarto 1's grammar (`parseFormatString`, `pandoc-formats.ts`) also lets a name carry
/// `+`/`-` tokens after the base: `latex-smart`, `pdf+smart-raw_html`, `latex+without`. A
/// token naming a Pandoc extension is a **variant** and goes to Pandoc with the writer; any
/// other token is a **modifier** (`+without`, `+draft`) that only distinguishes the format.
/// This descriptor is the one parse of that grammar.
pub struct FormatDescriptor {
    pub extension_name: Option<String>,
    pub base_format: String,
    /// The Pandoc-extension tokens in order, signed and concatenated (`+smart-raw_html`).
    pub variants: String,
    /// The other tokens in order, signed and concatenated (`+without`).
    pub modifiers: String,
    /// Every token as written after the base (`+smart+draft`); empty when there are none.
    pub suffix: String,
}

const KNOWN_BASE_FORMATS: &[&str] = &[
    "html",
    "pdf",
    // TeX output epic plan 2.2: the TeX identifiers spell like the other bases, so
    // `acm-latex` reads as extension `acm` of `latex`.
    "latex",
    "beamer",
    "context",
    "docx",
    "pptx",
    "epub",
    "typst",
    "revealjs",
    "dashboard",
    "emiljs",
    "gfm",
    "commonmark",
    // Long-tail Phase 2 (Tier A)
    "odt",
    "opendocument",
    "rtf",
    "fb2",
    "plain",
    "rst",
    "org",
    "muse",
    "ms",
    "man",
    "texinfo",
    "tei",
    "zimwiki",
    "dokuwiki",
    "haddock",
    "json",
    "native",
    "icml",
    "jira",
    "mediawiki",
    "xwiki",
    "textile",
    "docbook",
    "docbook4",
    "docbook5",
    // Long-tail Phase 3 (Tier B) — the markdown family. The suffixed
    // flavors use pandoc's underscore spelling (`markdown_strict`, not
    // `markdown-strict`), so `parse_format_descriptor`'s last-hyphen split
    // treats each whole string as the base format rather than an
    // extension-prefixed variant.
    "markdown",
    "markdown_strict",
    "markdown_phpextra",
    "markdown_github",
    "markdown_mmd",
    "markua",
    "commonmark_x",
    // Long-tail Phase 4 (Tier C). The underscore bbcode flavors use
    // pandoc's underscore spelling, so the last-hyphen split treats each
    // whole string as the base (`acm-bbcode_steam` → base
    // `bbcode_steam`).
    "djot",
    "t2t",
    "xml",
    "ansi",
    "vimdoc",
    "bbcode",
    "bbcode_steam",
    "bbcode_phpbb",
    "bbcode_fluxbb",
    "bbcode_hubzilla",
    "bbcode_xenforo",
    "chunkedhtml",
    // Long-tail Phase 5 (Tier D) — the JS slide family.
    "s5",
    "dzslides",
    "slidy",
    "slideous",
];

pub fn parse_format_descriptor(format: &str) -> FormatDescriptor {
    // Quarto 1 tries the whole string first: a built-in base followed by `+`/`-` tokens.
    let first_end = format.find(['+', '-']).unwrap_or(format.len());
    let first = &format[..first_end];
    // Unless the string ends in a known base after a `-` (`revealjs-html` is the extension
    // `revealjs` of `html`, the reading the extension-style parse below gives it).
    let ends_in_base = format
        .rsplit_once('-')
        .is_some_and(|(_, last)| KNOWN_BASE_FORMATS.contains(&last));
    if KNOWN_BASE_FORMATS.contains(&first)
        && !ends_in_base
        && let Some(desc) = with_tokens(None, first, &format[first_end..])
    {
        return desc;
    }

    // Otherwise the base is the known element after the last `-` of the part before any
    // `+`, and the prefix is the extension name (`acm-pdf+smart`).
    let head_end = format.find('+').unwrap_or(format.len());
    let (head, tail) = format.split_at(head_end);
    if let Some(pos) = head.rfind('-') {
        let suffix = &head[pos + 1..];
        let prefix = &head[..pos];
        if KNOWN_BASE_FORMATS.contains(&suffix)
            && !prefix.is_empty()
            && let Some(desc) = with_tokens(Some(prefix.to_string()), suffix, tail)
        {
            return desc;
        }
    }

    FormatDescriptor {
        extension_name: None,
        base_format: format.to_string(),
        variants: String::new(),
        modifiers: String::new(),
        suffix: String::new(),
    }
}

/// Merge Pandoc variant strings the way Quarto 1's `mergePandocVariant` does: parse each
/// into signed extensions in order and let a later sign override an earlier one for the same
/// extension (`+smart` then `-smart` gives `-smart`). Tokens that are not signed extension
/// names are ignored.
pub fn merge_variants(parts: &[&str]) -> String {
    let mut merged: Vec<(String, char)> = Vec::new();
    for part in parts {
        let mut rest = *part;
        while let Some(sign) = rest.chars().next().filter(|c| matches!(c, '+' | '-')) {
            let body = &rest[1..];
            let end = body.find(['+', '-']).unwrap_or(body.len());
            let name = &body[..end];
            if !name.is_empty() {
                match merged.iter_mut().find(|(n, _)| n == name) {
                    Some(entry) => entry.1 = sign,
                    None => merged.push((name.to_string(), sign)),
                }
            }
            rest = &body[end..];
        }
    }
    merged.iter().map(|(n, s)| format!("{s}{n}")).collect()
}

/// `format` without its variant and modifier tokens (`latex-smart` and `latex+without` give
/// `latex`). A name with an extension prefix (`acm-pdf+smart`) or no parsed tokens comes back
/// unchanged: callers that classify a format by its bare name use this, and they never
/// treated an extension-style name as its base.
pub fn without_format_tokens(format: &str) -> &str {
    let desc = parse_format_descriptor(format);
    if desc.extension_name.is_none() && !desc.suffix.is_empty() {
        &format[..format.len() - desc.suffix.len()]
    } else {
        format
    }
}

/// Split `tokens` (`+smart-raw_html+without`) into Pandoc variants and modifiers.
/// `None` when a token has no name (`html-`, `html+`): the string is not a format name.
fn with_tokens(
    extension_name: Option<String>,
    base: &str,
    tokens: &str,
) -> Option<FormatDescriptor> {
    let mut variants = String::new();
    let mut modifiers = String::new();
    let mut rest = tokens;
    while let Some(sign) = rest.chars().next().filter(|c| matches!(c, '+' | '-')) {
        let body = &rest[1..];
        let end = body.find(['+', '-']).unwrap_or(body.len());
        let name = &body[..end];
        let token = &rest[..1 + end];
        if crate::pandoc_extensions::is_pandoc_extension(name) {
            variants.push(sign);
            variants.push_str(name);
        } else if name.is_empty() {
            return None;
        } else {
            modifiers.push_str(token);
        }
        rest = &body[end..];
    }
    Some(FormatDescriptor {
        extension_name,
        base_format: base.to_string(),
        variants,
        modifiers,
        suffix: tokens.to_string(),
    })
}

/// The bundled extension Q1 auto-loads for a Typst **book** target with no
/// explicit format extension named (`render-contexts.ts`
/// `readExtensionFormat`, quarto-dev/quarto-cli): `orange-book`.
///
/// Q2 mirrors that single zero-config outcome (book-projects epic P2;
/// `claude-notes/designs/book-projects-architecture.md` §5) — hard-coded to
/// the `book` + `typst` pairing, not a general extension-dispatch
/// mechanism. The extension itself is vendored under
/// `resources/extensions/`, so the ordinary built-in discovery path finds
/// it with no new infrastructure.
pub const TYPST_BOOK_DEFAULT_EXTENSION: &str = "orange-book";

/// Apply the Typst-book default extension to a parsed format descriptor: a
/// book project targeting bare `typst` (no explicit extension prefix)
/// resolves to [`TYPST_BOOK_DEFAULT_EXTENSION`]; everything else passes
/// through unchanged.
pub fn with_typst_book_default(mut desc: FormatDescriptor, is_book: bool) -> FormatDescriptor {
    if is_book && desc.extension_name.is_none() && desc.base_format == "typst" {
        desc.extension_name = Some(TYPST_BOOK_DEFAULT_EXTENSION.to_string());
    }
    desc
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn make_runtime() -> quarto_system_runtime::NativeRuntime {
        quarto_system_runtime::NativeRuntime::new()
    }

    fn write_extension(dir: &Path, yaml: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("_extension.yml"), yaml).unwrap();
    }

    // === Discovery tests ===

    #[test]
    fn test_discover_simple_extension() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/test-ext");
        write_extension(
            &ext_dir,
            r#"
title: Test
author: Author
contributes:
  formats:
    html:
      toc: true
"#,
        );

        let runtime = make_runtime();
        let input = tmp.path().join("test.qmd");
        let (extensions, _diags) = discover_extensions(&input, None, &[], &runtime);

        assert_eq!(extensions.len(), 1);
        assert_eq!(extensions[0].id.name, "test-ext");
    }

    #[test]
    fn test_discover_organized_extension() {
        let tmp = TempDir::new().unwrap();
        let ext_dir = tmp.path().join("_extensions/org/ext");
        write_extension(
            &ext_dir,
            r#"
title: Org Extension
author: Author
contributes:
  shortcodes:
    - hello.lua
"#,
        );

        let runtime = make_runtime();
        let input = tmp.path().join("test.qmd");
        let (extensions, _diags) = discover_extensions(&input, None, &[], &runtime);

        assert_eq!(extensions.len(), 1);
        assert_eq!(extensions[0].id.name, "ext");
        assert_eq!(extensions[0].id.organization.as_deref(), Some("org"));
    }

    #[test]
    fn test_discover_multiple_levels() {
        let tmp = TempDir::new().unwrap();
        let project_dir = tmp.path();

        // Project-level extension
        write_extension(
            &project_dir.join("_extensions/proj-ext"),
            r#"
title: Project Extension
author: Author
contributes:
  formats:
    html:
      toc: true
"#,
        );

        // Subdirectory-level extension
        let sub_dir = project_dir.join("subdir");
        fs::create_dir_all(&sub_dir).unwrap();
        write_extension(
            &sub_dir.join("_extensions/sub-ext"),
            r#"
title: Subdir Extension
author: Author
contributes:
  formats:
    html:
      theme: cosmo
"#,
        );

        let runtime = make_runtime();
        let input = sub_dir.join("test.qmd");
        let (extensions, _diags) = discover_extensions(&input, Some(project_dir), &[], &runtime);

        assert_eq!(extensions.len(), 2);
        // Project-level should come first (lower priority)
        assert_eq!(extensions[0].id.name, "proj-ext");
        assert_eq!(extensions[1].id.name, "sub-ext");
    }

    #[test]
    fn test_discover_empty_extensions_dir() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir_all(tmp.path().join("_extensions")).unwrap();

        let runtime = make_runtime();
        let input = tmp.path().join("test.qmd");
        let (extensions, _diags) = discover_extensions(&input, None, &[], &runtime);

        assert!(extensions.is_empty());
    }

    #[test]
    fn test_discover_no_extensions_dir() {
        let tmp = TempDir::new().unwrap();

        let runtime = make_runtime();
        let input = tmp.path().join("test.qmd");
        let (extensions, _diags) = discover_extensions(&input, None, &[], &runtime);

        assert!(extensions.is_empty());
    }

    #[test]
    fn test_discover_invalid_extension_skipped() {
        let tmp = TempDir::new().unwrap();

        // Valid extension
        write_extension(
            &tmp.path().join("_extensions/good-ext"),
            r#"
title: Good
author: Author
contributes:
  shortcodes:
    - hello.lua
"#,
        );

        // Invalid extension: unparseable YAML. (Missing title/author is NOT
        // invalid — Q1-compat intake, bd-8b0af414.)
        write_extension(
            &tmp.path().join("_extensions/bad-ext"),
            "contributes: [unclosed\n  nonsense: {{{{",
        );

        let runtime = make_runtime();
        let input = tmp.path().join("test.qmd");
        let (extensions, diags) = discover_extensions(&input, None, &[], &runtime);

        // Only the valid extension should be discovered, and the broken one
        // must surface as a Q-16-1 diagnostic naming its manifest file
        // (bd-nzdm1wry), not vanish into a log line.
        assert_eq!(extensions.len(), 1);
        assert_eq!(extensions[0].id.name, "good-ext");
        assert_eq!(diags.len(), 1);
        let rendered = format!("{:?}", diags[0]);
        assert!(rendered.contains("Q-16-1"), "diagnostic: {rendered}");
        assert!(rendered.contains("bad-ext"), "diagnostic: {rendered}");
    }

    // === discover_project_extensions tests (bd-ad7i1pc6 Phase 2) ===

    #[test]
    fn project_discovery_finds_root_extensions_org_and_orgless() {
        let tmp = TempDir::new().unwrap();
        write_extension(
            &tmp.path().join("_extensions/plain-ext"),
            "contributes:\n  shortcodes:\n    - hello.lua\n",
        );
        write_extension(
            &tmp.path().join("_extensions/acme/fancy"),
            "contributes:\n  project:\n    project:\n      type: website\n",
        );

        let runtime = make_runtime();
        let (extensions, diags) = discover_project_extensions(tmp.path(), &[], &runtime);

        assert_eq!(diags.len(), 0, "diags: {diags:?}");
        assert_eq!(extensions.len(), 2);
        let mut ids: Vec<(Option<&str>, &str)> = extensions
            .iter()
            .map(|e| (e.id.organization.as_deref(), e.id.name.as_str()))
            .collect();
        ids.sort();
        assert_eq!(ids, vec![(None, "plain-ext"), (Some("acme"), "fancy")]);
    }

    #[test]
    fn project_discovery_ignores_subdirectory_extensions() {
        // Project-scoped discovery feeds project-level concerns
        // (`contributes.project` / `contributes.metadata.project`),
        // which must not vary per document — so `_extensions/` dirs in
        // subdirectories are deliberately not consulted, unlike the
        // per-document walk in `discover_extensions`.
        let tmp = TempDir::new().unwrap();
        write_extension(
            &tmp.path().join("_extensions/root-ext"),
            "contributes:\n  shortcodes:\n    - a.lua\n",
        );
        write_extension(
            &tmp.path().join("subdir/_extensions/sub-ext"),
            "contributes:\n  shortcodes:\n    - b.lua\n",
        );

        let runtime = make_runtime();
        let (extensions, _diags) = discover_project_extensions(tmp.path(), &[], &runtime);

        assert_eq!(extensions.len(), 1);
        assert_eq!(extensions[0].id.name, "root-ext");
    }

    #[test]
    fn project_discovery_scans_builtins_first() {
        // Built-ins come first in the vec (lowest priority), so a user
        // extension with the same name wins under last-match-wins.
        let builtin_tmp = TempDir::new().unwrap();
        write_extension(
            &builtin_tmp.path().join("quarto/lipsum"),
            "contributes:\n  shortcodes:\n    - lipsum.lua\n",
        );
        let tmp = TempDir::new().unwrap();
        write_extension(
            &tmp.path().join("_extensions/lipsum"),
            "contributes:\n  shortcodes:\n    - lipsum.lua\n",
        );

        let runtime = make_runtime();
        let (extensions, _diags) =
            discover_project_extensions(tmp.path(), &[builtin_tmp.path()], &runtime);

        assert_eq!(extensions.len(), 2);
        assert_eq!(extensions[0].id.organization.as_deref(), Some("quarto"));
        assert_eq!(extensions[0].id.name, "lipsum");
        assert_eq!(extensions[1].id.organization, None);
        assert_eq!(extensions[1].id.name, "lipsum");
        assert_eq!(
            find_extension("lipsum", &extensions)
                .unwrap()
                .id
                .organization,
            None,
            "user extension must win over the built-in"
        );
    }

    #[test]
    fn project_discovery_reports_broken_manifests() {
        let tmp = TempDir::new().unwrap();
        write_extension(
            &tmp.path().join("_extensions/bad-ext"),
            "contributes: [unclosed\n  nonsense: {{{{",
        );

        let runtime = make_runtime();
        let (extensions, diags) = discover_project_extensions(tmp.path(), &[], &runtime);

        assert!(extensions.is_empty());
        assert_eq!(diags.len(), 1);
        let rendered = format!("{:?}", diags[0]);
        assert!(rendered.contains("Q-16-1"), "diagnostic: {rendered}");
    }

    // === find_extension tests ===

    #[test]
    fn test_find_extension_by_name() {
        let ext = Extension {
            id: super::super::types::ExtensionId::new("lightbox"),
            title: Some("Lightbox".to_string()),
            author: Some("Author".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/ext"),
            contributes: Default::default(),
        };
        let extensions = vec![ext];

        assert!(find_extension("lightbox", &extensions).is_some());
        assert!(find_extension("other", &extensions).is_none());
    }

    #[test]
    fn test_find_extension_by_org_name() {
        let ext = Extension {
            id: super::super::types::ExtensionId::with_organization("acm", "quarto-journals"),
            title: Some("ACM".to_string()),
            author: Some("Author".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/ext"),
            contributes: Default::default(),
        };
        let extensions = vec![ext];

        assert!(find_extension("quarto-journals/acm", &extensions).is_some());
        assert!(find_extension("acm", &extensions).is_some()); // name-only match
        assert!(find_extension("other-org/acm", &extensions).is_none());
    }

    #[test]
    fn test_find_extension_returns_last_match() {
        // Built-in (first in vec) should be overridden by user (last in vec)
        let builtin = Extension {
            id: super::super::types::ExtensionId::with_organization("lipsum", "quarto"),
            title: Some("Lipsum Built-in".to_string()),
            author: Some("Built-in Author".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/builtin/quarto/lipsum"),
            contributes: Default::default(),
        };
        let user = Extension {
            id: super::super::types::ExtensionId::new("lipsum"),
            title: Some("Lipsum User".to_string()),
            author: Some("User Author".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/user/lipsum"),
            contributes: Default::default(),
        };
        let extensions = vec![builtin, user];

        // Name-only lookup: should find user (last match)
        let found = find_extension("lipsum", &extensions).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lipsum User"));
    }

    #[test]
    fn test_find_extension_org_name_returns_last_match() {
        let builtin = Extension {
            id: super::super::types::ExtensionId::with_organization("lipsum", "quarto"),
            title: Some("Lipsum Built-in".to_string()),
            author: Some("Built-in Author".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/builtin/quarto/lipsum"),
            contributes: Default::default(),
        };
        let user = Extension {
            id: super::super::types::ExtensionId::with_organization("lipsum", "quarto"),
            title: Some("Lipsum User Override".to_string()),
            author: Some("User Author".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/user/quarto/lipsum"),
            contributes: Default::default(),
        };
        let extensions = vec![builtin, user];

        // Org/name lookup: should find user (last match)
        let found = find_extension("quarto/lipsum", &extensions).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lipsum User Override"));
    }

    // === Built-in extension discovery tests ===

    #[test]
    fn test_discover_builtin_extensions() {
        let tmp = TempDir::new().unwrap();
        let builtin_dir = tmp.path().join("builtin");
        // Create org/name structure matching resources/extensions/
        write_extension(
            &builtin_dir.join("quarto/lipsum"),
            r#"
title: Lipsum
author: Charles Teague
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        let runtime = make_runtime();
        let input_dir = tmp.path().join("project");
        fs::create_dir_all(&input_dir).unwrap();
        let input = input_dir.join("test.qmd");

        let (extensions, _diags) = discover_extensions(&input, None, &[&builtin_dir], &runtime);

        assert_eq!(extensions.len(), 1);
        assert_eq!(extensions[0].id.name, "lipsum");
        assert_eq!(extensions[0].id.organization.as_deref(), Some("quarto"));
    }

    #[test]
    fn test_user_extension_overrides_builtin() {
        let tmp = TempDir::new().unwrap();

        // Built-in extension
        let builtin_dir = tmp.path().join("builtin");
        write_extension(
            &builtin_dir.join("quarto/lipsum"),
            r#"
title: Lipsum Built-in
author: Charles Teague
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        // User extension (unorganized, same name)
        let project_dir = tmp.path().join("project");
        write_extension(
            &project_dir.join("_extensions/lipsum"),
            r#"
title: Lipsum User
author: User
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        let runtime = make_runtime();
        let input = project_dir.join("test.qmd");

        let (extensions, _diags) = discover_extensions(&input, None, &[&builtin_dir], &runtime);

        // Both should be discovered
        assert_eq!(extensions.len(), 2);
        // Built-in first, user second
        assert_eq!(extensions[0].title.as_deref(), Some("Lipsum Built-in"));
        assert_eq!(extensions[1].title.as_deref(), Some("Lipsum User"));

        // find_extension should return user (last match)
        let found = find_extension("lipsum", &extensions).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lipsum User"));
    }

    #[test]
    fn test_user_org_extension_overrides_builtin() {
        let tmp = TempDir::new().unwrap();

        // Built-in extension
        let builtin_dir = tmp.path().join("builtin");
        write_extension(
            &builtin_dir.join("quarto/lipsum"),
            r#"
title: Lipsum Built-in
author: Charles Teague
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        // User extension with org (quarto/lipsum)
        let project_dir = tmp.path().join("project");
        write_extension(
            &project_dir.join("_extensions/quarto/lipsum"),
            r#"
title: Lipsum User Org
author: User
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        let runtime = make_runtime();
        let input = project_dir.join("test.qmd");

        let (extensions, _diags) = discover_extensions(&input, None, &[&builtin_dir], &runtime);

        assert_eq!(extensions.len(), 2);

        // find_extension with org/name should return user (last match)
        let found = find_extension("quarto/lipsum", &extensions).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lipsum User Org"));

        // find_extension with bare name should also return user
        let found = find_extension("lipsum", &extensions).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lipsum User Org"));
    }

    // === Multi-root builtin discovery tests (extension-subtree infra) ===

    #[test]
    fn test_multiple_builtin_roots_scanned_in_order_before_user() {
        let tmp = TempDir::new().unwrap();

        // First builtin root (e.g. the regular builtin extensions dir).
        let builtin_a = tmp.path().join("builtin-a");
        write_extension(
            &builtin_a.join("alpha"),
            r#"
title: Alpha
author: A
contributes:
  shortcodes:
    - alpha.lua
"#,
        );

        // Second builtin root (e.g. a vendored extension-subtree payload).
        let builtin_b = tmp.path().join("builtin-b");
        write_extension(
            &builtin_b.join("beta"),
            r#"
title: Beta
author: B
contributes:
  shortcodes:
    - beta.lua
"#,
        );

        // User extension.
        let project_dir = tmp.path().join("project");
        write_extension(
            &project_dir.join("_extensions/gamma"),
            r#"
title: Gamma
author: C
contributes:
  shortcodes:
    - gamma.lua
"#,
        );

        let runtime = make_runtime();
        let input = project_dir.join("test.qmd");
        let (extensions, _diags) =
            discover_extensions(&input, None, &[&builtin_a, &builtin_b], &runtime);

        // Both builtin roots scanned, in order, before the user extension.
        assert_eq!(extensions.len(), 3);
        assert_eq!(extensions[0].title.as_deref(), Some("Alpha"));
        assert_eq!(extensions[1].title.as_deref(), Some("Beta"));
        assert_eq!(extensions[2].title.as_deref(), Some("Gamma"));
    }

    #[test]
    fn test_user_extension_overrides_subtree_bundled_extension() {
        let tmp = TempDir::new().unwrap();

        // Regular builtin root.
        let builtin_dir = tmp.path().join("builtin");
        write_extension(
            &builtin_dir.join("lipsum"),
            r#"
title: Lipsum Built-in
author: Charles Teague
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        // Subtree-bundled root, same extension name.
        let subtree_dir = tmp.path().join("subtree");
        write_extension(
            &subtree_dir.join("lipsum"),
            r#"
title: Lipsum Subtree
author: Vendor
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        // User extension, same name again.
        let project_dir = tmp.path().join("project");
        write_extension(
            &project_dir.join("_extensions/lipsum"),
            r#"
title: Lipsum User
author: User
contributes:
  shortcodes:
    - lipsum.lua
"#,
        );

        let runtime = make_runtime();
        let input = project_dir.join("test.qmd");
        let (extensions, _diags) =
            discover_extensions(&input, None, &[&builtin_dir, &subtree_dir], &runtime);

        assert_eq!(extensions.len(), 3);
        // Last-match-wins holds across the new root boundary: the user
        // extension overrides the subtree-bundled one, which in turn was
        // scanned after (and would override) the regular builtin.
        let found = find_extension("lipsum", &extensions).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lipsum User"));
    }

    // === Format descriptor tests ===

    #[test]
    fn test_parse_format_descriptor_plain() {
        let desc = parse_format_descriptor("html");
        assert!(desc.extension_name.is_none());
        assert_eq!(desc.base_format, "html");
    }

    #[test]
    fn test_parse_format_descriptor_extension_html() {
        let desc = parse_format_descriptor("acm-pdf");
        assert_eq!(desc.extension_name.as_deref(), Some("acm"));
        assert_eq!(desc.base_format, "pdf");
    }

    #[test]
    fn test_parse_format_descriptor_multi_hyphen() {
        let desc = parse_format_descriptor("my-cool-journal-html");
        assert_eq!(desc.extension_name.as_deref(), Some("my-cool-journal"));
        assert_eq!(desc.base_format, "html");
    }

    #[test]
    fn test_parse_format_descriptor_unknown_format() {
        let desc = parse_format_descriptor("unknown");
        assert!(desc.extension_name.is_none());
        assert_eq!(desc.base_format, "unknown");
    }

    /// Plan 3.5: Quarto 1's grammar `base[+|-token]*` (`parseFormatString`). A token that is a
    /// Pandoc extension is a variant (passed to Pandoc); any other token is a modifier (not).
    #[test]
    fn parse_variants_and_modifiers() {
        // (input, base, extension, variants, modifiers, suffix)
        for (input, base, ext, variants, modifiers, suffix) in [
            ("latex", "latex", None, "", "", ""),
            ("latex-smart", "latex", None, "-smart", "", "-smart"),
            ("latex+smart", "latex", None, "+smart", "", "+smart"),
            ("latex+without", "latex", None, "", "+without", "+without"),
            ("beamer-smart", "beamer", None, "-smart", "", "-smart"),
            ("pdf+smart", "pdf", None, "+smart", "", "+smart"),
            ("html+smart", "html", None, "+smart", "", "+smart"),
            (
                "pdf+smart+draft-raw_html",
                "pdf",
                None,
                "+smart-raw_html",
                "+draft",
                "+smart+draft-raw_html",
            ),
            ("gfm-raw_html", "gfm", None, "-raw_html", "", "-raw_html"),
            // A token that is not a Pandoc extension is a modifier, as in Quarto 1.
            ("html-md", "html", None, "", "-md", "-md"),
            (
                "markdown-strict",
                "markdown",
                None,
                "",
                "-strict",
                "-strict",
            ),
            // Extension-style names keep their meaning, with or without a suffix.
            ("acm-pdf", "pdf", Some("acm"), "", "", ""),
            ("acm-pdf+smart", "pdf", Some("acm"), "+smart", "", "+smart"),
            ("my-journal-pdf", "pdf", Some("my-journal"), "", "", ""),
            ("acm-html", "html", Some("acm"), "", "", ""),
            // Ends in a known base: an extension of that base, not a modifier of the first.
            ("revealjs-html", "html", Some("revealjs"), "", "", ""),
        ] {
            let d = parse_format_descriptor(input);
            assert_eq!(d.base_format, base, "base of {input}");
            assert_eq!(d.extension_name.as_deref(), ext, "extension of {input}");
            assert_eq!(d.variants, variants, "variants of {input}");
            assert_eq!(d.modifiers, modifiers, "modifiers of {input}");
            assert_eq!(d.suffix, suffix, "suffix of {input}");
        }
    }

    #[test]
    fn merge_variants_lets_later_signs_win() {
        assert_eq!(merge_variants(&["", ""]), "");
        assert_eq!(merge_variants(&["-smart", ""]), "-smart");
        assert_eq!(merge_variants(&["", "-smart"]), "-smart");
        assert_eq!(merge_variants(&["+smart+emoji", "-smart"]), "-smart+emoji");
        assert_eq!(merge_variants(&["-smart", "+smart"]), "+smart");
    }

    #[test]
    fn without_format_tokens_strips_only_plain_names() {
        assert_eq!(without_format_tokens("latex-smart"), "latex");
        assert_eq!(without_format_tokens("latex+without"), "latex");
        assert_eq!(without_format_tokens("pdf+smart-raw_html"), "pdf");
        assert_eq!(without_format_tokens("acm-pdf+smart"), "acm-pdf+smart");
        assert_eq!(without_format_tokens("acm-pdf"), "acm-pdf");
        assert_eq!(without_format_tokens("q2-slides"), "q2-slides");
    }

    #[test]
    fn parse_leaves_pseudo_and_unknown_names_whole() {
        for input in [
            "q2-slides",
            "q2-preview",
            "foo-bar",
            "acm-latex-nonsense",
            "html-",
            "html+",
            "-html",
        ] {
            let d = parse_format_descriptor(input);
            assert_eq!(d.base_format, input, "{input}");
            assert!(d.extension_name.is_none(), "{input}");
            assert_eq!(d.suffix, "", "{input}");
        }
    }

    #[test]
    fn test_parse_format_descriptor_unknown_suffix() {
        // "bar" is not a known base format, so the whole string is the format
        let desc = parse_format_descriptor("foo-bar");
        assert!(desc.extension_name.is_none());
        assert_eq!(desc.base_format, "foo-bar");
    }

    #[test]
    fn test_parse_format_descriptor_all_base_formats() {
        for base in KNOWN_BASE_FORMATS {
            let input = format!("ext-{}", base);
            let desc = parse_format_descriptor(&input);
            assert_eq!(
                desc.extension_name.as_deref(),
                Some("ext"),
                "Failed for {}",
                base
            );
            assert_eq!(desc.base_format, *base, "Failed for {}", base);
        }
    }

    /// `pptx` must be a recognized base format so `acm-pptx`-style
    /// descriptors resolve to the pptx base (long-tail Phase 1 wrinkle 5:
    /// pptx was missing from the list, so `acm-pptx` read as extension
    /// `acm-pptx` with base `html`).
    #[test]
    fn test_parse_format_descriptor_pptx() {
        let desc = parse_format_descriptor("acm-pptx");
        assert_eq!(desc.extension_name.as_deref(), Some("acm"));
        assert_eq!(desc.base_format, "pptx");

        let bare = parse_format_descriptor("pptx");
        assert_eq!(bare.extension_name, None);
        assert_eq!(bare.base_format, "pptx");
    }

    /// Long-tail Phase 2: Tier A bases must resolve in extension-style
    /// descriptors (`acm-odt` → base `odt`, not extension `acm-odt` with
    /// base `html`), and `zimwiki` — whose output extension (`zim`)
    /// differs from its name — must still be recognized as a bare base.
    /// Runtime-red until the names join `KNOWN_BASE_FORMATS`.
    #[test]
    fn test_parse_format_descriptor_tier_a_bases() {
        for (input, expected_base) in [
            ("acm-odt", "odt"),
            ("acm-docbook", "docbook"),
            ("acm-rst", "rst"),
            ("journal-xwiki", "xwiki"),
        ] {
            let desc = parse_format_descriptor(input);
            assert_eq!(
                desc.base_format, expected_base,
                "base format for descriptor {input}"
            );
            assert_eq!(
                desc.extension_name.as_deref(),
                Some(input.split('-').next().unwrap()),
                "extension name for descriptor {input}"
            );
        }

        let bare = parse_format_descriptor("zimwiki");
        assert_eq!(bare.extension_name, None);
        assert_eq!(bare.base_format, "zimwiki");
    }

    /// Long-tail Phase 4: Tier C bases must resolve in extension-style
    /// descriptors too — including an underscore flavor (`bbcode_steam`)
    /// riding the last-hyphen split, and `chunkedhtml`/`xml` whose names
    /// are not output extensions. Runtime-red until the names join
    /// `KNOWN_BASE_FORMATS`.
    #[test]
    fn test_parse_format_descriptor_tier_c_bases() {
        for (input, expected_base) in [
            ("acm-djot", "djot"),
            ("acm-chunkedhtml", "chunkedhtml"),
            ("acm-xml", "xml"),
            ("acm-ansi", "ansi"),
            ("acm-bbcode_steam", "bbcode_steam"),
            ("journal-vimdoc", "vimdoc"),
        ] {
            let desc = parse_format_descriptor(input);
            assert_eq!(
                desc.base_format, expected_base,
                "base format for descriptor {input}"
            );
            assert_eq!(
                desc.extension_name.as_deref(),
                Some(input.split('-').next().unwrap()),
                "extension name for descriptor {input}"
            );
        }

        for bare_name in ["ansi", "vimdoc", "bbcode_xenforo"] {
            let bare = parse_format_descriptor(bare_name);
            assert_eq!(bare.extension_name, None, "bare {bare_name}");
            assert_eq!(bare.base_format, bare_name, "bare {bare_name}");
        }
    }

    /// Long-tail Phase 5 (Tier D): the JS slide bases participate in
    /// extension-descriptor parsing the same way (`acm-slidy` → base
    /// `slidy`), and the bare names stay bare.
    #[test]
    fn test_parse_format_descriptor_tier_d_bases() {
        for (input, expected_base) in [
            ("acm-s5", "s5"),
            ("acm-dzslides", "dzslides"),
            ("acm-slidy", "slidy"),
            ("journal-slideous", "slideous"),
        ] {
            let desc = parse_format_descriptor(input);
            assert_eq!(
                desc.base_format, expected_base,
                "base format for descriptor {input}"
            );
            assert_eq!(
                desc.extension_name.as_deref(),
                Some(input.split('-').next().unwrap()),
                "extension name for descriptor {input}"
            );
        }

        for bare_name in ["s5", "dzslides", "slidy", "slideous"] {
            let bare = parse_format_descriptor(bare_name);
            assert_eq!(bare.extension_name, None, "bare {bare_name}");
            assert_eq!(bare.base_format, bare_name, "bare {bare_name}");
        }
    }

    // === Typst-book default extension tests (book-projects P2) ===

    #[test]
    fn test_typst_book_default_applies_for_book_typst() {
        let desc = with_typst_book_default(parse_format_descriptor("typst"), true);
        assert_eq!(
            desc.extension_name.as_deref(),
            Some(TYPST_BOOK_DEFAULT_EXTENSION)
        );
        assert_eq!(desc.base_format, "typst");
    }

    #[test]
    fn test_typst_book_default_respects_explicit_extension() {
        // A book project that names its own Typst extension keeps it.
        let desc = with_typst_book_default(parse_format_descriptor("acm-typst"), true);
        assert_eq!(desc.extension_name.as_deref(), Some("acm"));
        assert_eq!(desc.base_format, "typst");
    }

    #[test]
    fn test_typst_book_default_ignores_other_formats() {
        // The default is hard-coded to the book + typst pairing only.
        for format in ["html", "pdf", "epub", "docx"] {
            let desc = with_typst_book_default(parse_format_descriptor(format), true);
            assert!(
                desc.extension_name.is_none(),
                "book + {} must not gain a default extension",
                format
            );
        }
    }

    #[test]
    fn test_typst_book_default_ignores_non_book() {
        let desc = with_typst_book_default(parse_format_descriptor("typst"), false);
        assert!(desc.extension_name.is_none());
        assert_eq!(desc.base_format, "typst");
    }
}
