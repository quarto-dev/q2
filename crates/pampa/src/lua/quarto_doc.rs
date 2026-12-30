/*
 * lua/quarto_doc.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Implements the `quarto.doc` Lua namespace:
 * - quarto.doc.is_format(fmt) / quarto.doc.isFormat(fmt)
 * - quarto.doc.has_bootstrap()  / quarto.doc.hasBootstrap()
 * - quarto.doc.add_html_dependency(dep) / quarto.doc.addHtmlDependency(dep)
 * - quarto.doc.attach_to_dependency(name, file) / quarto.doc.attachToDependency(name, file)
 * - quarto.doc.include_text(location, text) / quarto.doc.includeText(location, text)
 *
 * Also provides extraction functions to read back collected dependencies
 * and text includes from the Lua state after execution.
 */

use std::path::PathBuf;

use mlua::{Lua, Result, Table, Value};
use quarto_pandoc_types::config_value::{ConfigValue, ConfigValueKind};

use super::quarto_api::current_script_dir;

// =========================================================================
// Public types for extraction
// =========================================================================

/// An HTML dependency registered by an extension via `quarto.doc.add_html_dependency`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HtmlDependency {
    pub name: String,
    /// Optional version, as declared by `quarto.doc.add_html_dependency`.
    ///
    /// Carried into the artifact path and key so two renders that produce
    /// different versions of one dependency do not collapse onto the same
    /// asset — the requirement `freeze` will depend on. See
    /// `claude-notes/plans/2026-08-14-add-html-dependency-version.md`.
    pub version: Option<String>,
    pub stylesheets: Vec<DependencyFile>,
    pub scripts: Vec<DependencyFile>,
    /// Files copied into the dependency directory without being linked or
    /// loaded, such as fonts or data a script fetches (issue #1412).
    /// `#[serde(default)]` keeps stored engine captures that pre-date the
    /// field deserializing.
    #[serde(default)]
    pub resources: Vec<DependencyFile>,
    /// Directory of the filter that registered the dependency. Dependency
    /// files inside it keep their layout relative to it in the output, so
    /// a stylesheet's relative `url()` references keep working (issue
    /// #1412, decision D5 in
    /// `claude-notes/plans/2026-11-30-html-dependency-resources.md`).
    /// `None` for dependencies registered without a known script
    /// directory, and for engine dependencies: their files are copied flat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_dir: Option<PathBuf>,
}

/// A file added with `quarto.doc.attach_to_dependency`, for the `resources`
/// of the dependency called `dependency`. See [`merge_dependency_attachments`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyAttachment {
    pub dependency: String,
    pub file: DependencyFile,
}

/// One file of an [`HtmlDependency`].
///
/// Serialized as a plain path string when `name` is `None` and `attribs`
/// is empty, which is the form stored engine captures already use, and as
/// `{path, name?, attribs?}` otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyFile {
    /// Absolute (or runtime-resolvable) path of the source file.
    pub path: PathBuf,
    /// Output path relative to the dependency directory, from the `name`
    /// sub-field of a `{name, path}` entry (bd-mcy2316m). A relative path
    /// with no `..` component; validated at registration.
    pub name: Option<String>,
    /// Extra HTML attributes for the `<script>` / `<link>` tag, from the
    /// `attribs` sub-field of a `{path, attribs}` entry (issue #1507), e.g.
    /// `type="module"`. Sorted by name so the output is deterministic;
    /// names are validated at registration. Unused for `resources`.
    pub attribs: Vec<(String, String)>,
}

impl DependencyFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            name: None,
            attribs: Vec::new(),
        }
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set the tag attributes, sorted by name (a later duplicate wins).
    pub fn with_attribs(
        mut self,
        attribs: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    ) -> Self {
        let sorted: std::collections::BTreeMap<String, String> = attribs
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        self.attribs = sorted.into_iter().collect();
        self
    }
}

impl From<PathBuf> for DependencyFile {
    fn from(path: PathBuf) -> Self {
        Self::new(path)
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum DependencyFileRepr {
    Path(PathBuf),
    Table {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        attribs: std::collections::BTreeMap<String, String>,
    },
}

impl serde::Serialize for DependencyFile {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        if self.name.is_none() && self.attribs.is_empty() {
            DependencyFileRepr::Path(self.path.clone())
        } else {
            DependencyFileRepr::Table {
                path: self.path.clone(),
                name: self.name.clone(),
                attribs: self.attribs.iter().cloned().collect(),
            }
        }
        .serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for DependencyFile {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(match DependencyFileRepr::deserialize(d)? {
            DependencyFileRepr::Path(path) => Self::new(path),
            DependencyFileRepr::Table {
                path,
                name,
                attribs,
            } => Self {
                path,
                name,
                attribs: attribs.into_iter().collect(),
            },
        })
    }
}

/// Whether `name` is usable as an HTML attribute name on a dependency's
/// `<script>` / `<link>` tag: non-empty, with no whitespace, control
/// characters, quotes, `>`, `/`, or `=` (the HTML spec's exclusions), so
/// it can be written into the tag unescaped.
pub fn is_valid_dependency_attribute_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| {
            !c.is_whitespace() && !c.is_control() && !matches!(c, '"' | '\'' | '>' | '/' | '=')
        })
}

/// Whether `name` is usable as an output path inside a dependency
/// directory: non-empty, relative, and never climbing out with `..`.
pub fn is_valid_dependency_file_name(name: &str) -> bool {
    use std::path::Component;
    // `/abs` is not `is_absolute()` on Windows (no drive), so check the
    // leading separator explicitly as well.
    !name.is_empty()
        && !name.starts_with('/')
        && !name.starts_with('\\')
        && std::path::Path::new(name)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// A text include registered by an extension via `quarto.doc.include_text`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextInclude {
    pub location: IncludeLocation,
    pub content: String,
}

/// Where to inject text in the output document.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum IncludeLocation {
    InHeader,
    BeforeBody,
    AfterBody,
}

// =========================================================================
// Known fields for add_html_dependency validation
// =========================================================================

/// Fields we support.
const SUPPORTED_FIELDS: &[&str] = &[
    "name",
    "version",
    "scripts",
    "stylesheets",
    "resources",
    "meta",
    "links",
    "head",
];

/// Fields that TS Quarto supports but we don't yet.
const UNSUPPORTED_FIELDS: &[&str] = &["serviceworkers"];

/// Escape a string for use inside a double-quoted HTML attribute value.
fn escape_html_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Render a dependency's `meta` table as `<meta name content>` tags, one per
/// entry, as Quarto 1 does. Keys are sorted because Lua table iteration order
/// is not stable, and the output should be.
fn dep_meta_tags(dep: &Table) -> Result<Vec<String>> {
    let meta: Option<Table> = dep.get("meta")?;
    let Some(meta) = meta else {
        return Ok(Vec::new());
    };
    let mut entries: Vec<(String, String)> = Vec::new();
    for pair in meta.pairs::<String, String>() {
        entries.push(pair?);
    }
    entries.sort();
    Ok(entries
        .into_iter()
        .map(|(name, content)| {
            format!(
                "<meta name=\"{}\" content=\"{}\">",
                escape_html_attr(&name),
                escape_html_attr(&content)
            )
        })
        .collect())
}

/// Render a dependency's `links` array as `<link>` tags, in order. As in
/// Quarto 1, each entry needs a `rel` and an `href`, and may have a `type`.
/// `href` is a URL, not a file to copy, so it is written as given.
fn dep_link_tags(dep: &Table) -> Result<Vec<String>> {
    let links = match dep.get::<Value>("links")? {
        Value::Nil => return Ok(Vec::new()),
        Value::Table(links) if links.raw_len() > 0 || links.is_empty() => links,
        _ => {
            return Err(mlua::Error::runtime(
                "add_html_dependency: links must be an array",
            ));
        }
    };
    let mut tags = Vec::new();
    for link in links.sequence_values::<Value>() {
        let (rel, href, link_type) = match link? {
            Value::Table(link) => (
                link.get::<Option<String>>("rel")?,
                link.get::<Option<String>>("href")?,
                link.get::<Option<String>>("type")?,
            ),
            _ => (None, None, None),
        };
        let (Some(rel), Some(href)) = (rel, href) else {
            return Err(mlua::Error::runtime(
                "add_html_dependency: each link must be a table containing both rel and href",
            ));
        };
        let type_attr = link_type
            .map(|t| format!(" type=\"{}\"", escape_html_attr(&t)))
            .unwrap_or_default();
        tags.push(format!(
            "<link rel=\"{}\" href=\"{}\"{}>",
            escape_html_attr(&rel),
            escape_html_attr(&href),
            type_attr
        ));
    }
    Ok(tags)
}

// =========================================================================
// Format alias matching (matching TS Quarto's _format.lua)
// =========================================================================

/// Check if FORMAT matches a query using TS Quarto's alias-based matching.
/// `format` is the current FORMAT global value, `query` is what the extension asked for.
/// Public: quarto-core's conditional-content transform reuses this for
/// `when-format` / `unless-format` (bd-fu16z22k) so Lua's
/// `quarto.doc.is_format` and the attribute syntax can never disagree.
/// [`is_format_match`], also true when `query` names the base format
/// (Q1's `format-identifier.base-format`, e.g. `"dashboard"` while `FORMAT`
/// is `"html"`). Shared by `quarto.doc.is_format` and `when-format` so they
/// agree.
pub fn is_format_match_with_base(format: &str, base_format: Option<&str>, query: &str) -> bool {
    is_format_match(format, query) || base_format.is_some_and(|base| base == query)
}

/// Lua registry key holding the host's base format (see
/// [`crate::lua_options::HostContext::base_format`]).
pub(crate) const BASE_FORMAT_REGISTRY_KEY: &str = "quarto.base_format";

pub fn is_format_match(format: &str, query: &str) -> bool {
    // Exact match
    if format == query {
        return true;
    }

    match query {
        "html" => is_html_output(format),
        "html:js" => is_html_output(format) && !is_epub_output(format),
        "latex" | "pdf" => is_latex_output(format),
        "epub" => is_epub_output(format),
        "markdown" => is_markdown_output(format),
        "asciidoc" | "asciidoctor" => is_asciidoc_output(format),
        _ => false,
    }
}

fn is_html_output(format: &str) -> bool {
    matches!(
        format,
        "html"
            | "html4"
            | "html5"
            | "epub"
            | "epub2"
            | "epub3"
            | "revealjs"
            | "s5"
            | "slidy"
            | "slideous"
            | "dzslides"
    )
}

fn is_epub_output(format: &str) -> bool {
    format.starts_with("epub")
}

fn is_latex_output(format: &str) -> bool {
    matches!(format, "latex" | "beamer" | "pdf")
}

fn is_markdown_output(format: &str) -> bool {
    matches!(
        format,
        "markdown" | "markdown_github" | "gfm" | "commonmark" | "commonmark_x" | "markua"
    )
}

fn is_asciidoc_output(format: &str) -> bool {
    matches!(format, "asciidoc" | "asciidoctor")
}

// =========================================================================
// Path resolution for dependencies
// =========================================================================

/// Resolve a dependency file path against the current script directory.
fn resolve_dep_path(lua: &Lua, path: &str) -> Result<PathBuf> {
    let p = std::path::Path::new(path);
    if p.is_absolute() {
        return Ok(PathBuf::from(path));
    }
    let script_dir = current_script_dir(lua)?;
    if script_dir.is_empty() {
        return Ok(super::process_view::resolve_path(lua, path));
    }
    Ok(PathBuf::from(&script_dir).join(path))
}

/// Normalize a dependency file entry: either a bare string or a {name, path} table.
/// The path is resolved against the registering script's directory.
fn normalize_dep_file(lua: &Lua, value: &Value) -> Result<DependencyFile> {
    match value {
        Value::String(s) => Ok(DependencyFile::new(resolve_dep_path(lua, &s.to_str()?)?)),
        Value::Table(t) => {
            let path: String = t.get("path")?;
            let mut file = DependencyFile::new(resolve_dep_path(lua, &path)?);
            if let Some(attribs) = t.get::<Option<Table>>("attribs")? {
                let mut pairs = Vec::new();
                for pair in attribs.pairs::<String, String>() {
                    let (key, value) = pair?;
                    if !is_valid_dependency_attribute_name(&key) {
                        return Err(mlua::Error::runtime(format!(
                            "add_html_dependency: 'attribs' of the entry for '{path}' has an \
                             invalid attribute name '{key}'"
                        )));
                    }
                    pairs.push((key, value));
                }
                file = file.with_attribs(pairs);
            }
            match t.get::<Option<String>>("name")? {
                None => Ok(file),
                Some(name) if is_valid_dependency_file_name(&name) => Ok(file.with_name(name)),
                Some(name) => Err(mlua::Error::runtime(format!(
                    "add_html_dependency: 'name' of the entry for '{path}' must be a relative \
                     path inside the dependency directory, got '{name}'"
                ))),
            }
        }
        _ => Err(mlua::Error::runtime(
            "dependency file entry must be a string or table with 'path' field",
        )),
    }
}

/// Store a dependency file as a Lua table `{path = ..., name = ..., attribs = ...}`.
fn dep_file_to_lua(lua: &Lua, file: &DependencyFile) -> Result<Table> {
    let t = lua.create_table()?;
    t.set("path", file.path.to_string_lossy().to_string())?;
    t.set("name", file.name.clone())?;
    if !file.attribs.is_empty() {
        let attribs = lua.create_table()?;
        for (k, v) in &file.attribs {
            attribs.set(k.as_str(), v.as_str())?;
        }
        t.set("attribs", attribs)?;
    }
    Ok(t)
}

fn dep_file_from_lua(t: &Table) -> Result<DependencyFile> {
    let path: String = t.get("path")?;
    let mut file = DependencyFile::new(PathBuf::from(path));
    if let Some(attribs) = t.get::<Option<Table>>("attribs")? {
        file = file.with_attribs(
            attribs
                .pairs::<String, String>()
                .collect::<Result<Vec<_>>>()?,
        );
    }
    Ok(match t.get::<Option<String>>("name")? {
        Some(name) => file.with_name(name),
        None => file,
    })
}

fn dep_files_to_lua(lua: &Lua, files: &[DependencyFile]) -> Result<Table> {
    let t = lua.create_table()?;
    for (i, file) in files.iter().enumerate() {
        t.set(i + 1, dep_file_to_lua(lua, file)?)?;
    }
    Ok(t)
}

fn dep_files_from_lua(entry: &Table, field: &str) -> Result<Vec<DependencyFile>> {
    let Some(t) = entry.get::<Option<Table>>(field)? else {
        return Ok(Vec::new());
    };
    (1..=t.raw_len())
        .map(|i| dep_file_from_lua(&t.get::<Table>(i)?))
        .collect()
}

/// Read an optional array of dependency files from a table field.
fn read_dep_files(lua: &Lua, dep: &Table, field: &str) -> Result<Vec<DependencyFile>> {
    let value: Value = dep.get(field)?;
    match value {
        Value::Nil => Ok(Vec::new()),
        Value::Table(arr) => {
            let mut paths = Vec::new();
            for i in 1..=arr.raw_len() {
                let entry: Value = arr.get(i)?;
                paths.push(normalize_dep_file(lua, &entry)?);
            }
            Ok(paths)
        }
        _ => Err(mlua::Error::runtime(format!(
            "add_html_dependency: '{}' must be an array",
            field
        ))),
    }
}

// =========================================================================
// Registration
// =========================================================================

/// Register the `quarto.doc` namespace on the existing `quarto` global.
///
/// Must be called after `register_quarto_api()` (which creates the `quarto` global
/// with json/log/utils sub-namespaces).
pub fn register_quarto_doc(lua: &Lua) -> Result<()> {
    let quarto: Table = lua.globals().get("quarto")?;
    let doc = lua.create_table()?;

    // Internal storage tables
    doc.set("_dependencies", lua.create_table()?)?;
    // Files added with `attach_to_dependency`, as `{dep = name, file = {path, name}}`.
    // Merged into the named dependency's `resources` after the filters run.
    doc.set("_attachments", lua.create_table()?)?;
    doc.set("_text_includes", lua.create_table()?)?;
    // bd-o8pr Phase 3: Lua-filter-declared resources. Filters call
    // `quarto.doc.add_resource(path)` and entries are drained back
    // out via `extract_resources(&lua)` after each filter pass.
    doc.set("_resources", lua.create_table()?)?;
    // Plan 5.4: files registered with `quarto.doc.add_format_resource(path)`.
    doc.set("_format_resources", lua.create_table()?)?;

    // quarto.doc.is_format(fmt) — alias-based format matching
    let is_format_fn = lua.create_function(|lua, fmt: String| {
        let format: String = lua.globals().get("FORMAT")?;
        let base: Option<String> = lua.named_registry_value(BASE_FORMAT_REGISTRY_KEY)?;
        Ok(is_format_match_with_base(&format, base.as_deref(), &fmt))
    })?;
    doc.set("is_format", is_format_fn.clone())?;
    doc.set("isFormat", is_format_fn)?;

    // quarto.doc.has_bootstrap() — true for HTML (not epub)
    doc.set(
        "has_bootstrap",
        lua.create_function(|lua, ()| {
            let format: String = lua.globals().get("FORMAT")?;
            Ok(is_html_output(&format) && !is_epub_output(&format))
        })?,
    )?;
    let has_bootstrap_fn: mlua::Function = doc.get("has_bootstrap")?;
    doc.set("hasBootstrap", has_bootstrap_fn)?;

    // quarto.doc.add_html_dependency(dep)
    doc.set(
        "add_html_dependency",
        lua.create_function(|lua, dep: Table| {
            // Validate name
            let name: String = dep.get::<Value>("name").and_then(|v| match v {
                Value::String(s) => Ok(s.to_str()?.to_string()),
                _ => Err(mlua::Error::runtime(
                    "HTML dependencies must include a name",
                )),
            })?;

            let version: Option<String> = dep.get("version")?;

            // Reject unknown fields. This runs on EVERY call, including one
            // whose name is already registered: a misspelled field is a bug in
            // the extension regardless of whether this particular call would
            // have registered anything. Only the *warning* below may be
            // deferred past the dedup early-return
            // (bd-add-html-dependency-version-5tnub5ds).
            for pair in dep.pairs::<String, Value>() {
                let (key, _) = pair?;
                if !SUPPORTED_FIELDS.contains(&key.as_str())
                    && !UNSUPPORTED_FIELDS.contains(&key.as_str())
                {
                    return Err(mlua::Error::runtime(format!(
                        "add_html_dependency: unknown field '{}'",
                        key
                    )));
                }
            }

            let quarto: Table = lua.globals().get("quarto")?;
            let warn_fn: mlua::Function = quarto.get("warn")?;
            let doc_table: Table = quarto.get("doc")?;
            let deps: Table = doc_table.get("_dependencies")?;

            // Deduplicate by name — deliberately NOT by (name, version).
            // Extensions are written to call this once per matching element,
            // so the repeat call is the normal case and must stay silent.
            // Registering the same name at a *different* version within one
            // document would inject two copies of one library into a single
            // page, which is a mistake worth reporting; cross-render
            // coexistence (what `freeze` needs) is handled downstream by the
            // versioned artifact key, not here.
            for i in 1..=deps.raw_len() {
                let existing: Table = deps.get(i)?;
                let existing_name: String = existing.get("name")?;
                if existing_name == name {
                    let existing_version: Option<String> = existing.get("version")?;
                    if existing_version != version {
                        let describe = |v: &Option<String>| match v {
                            Some(v) => format!("version '{}'", v),
                            None => "no version".to_string(),
                        };
                        warn_fn.call::<()>(format!(
                            "add_html_dependency: dependency '{}' is already registered with {}; \
                             ignoring this registration with {}. Only the first registration in a \
                             document is used.",
                            name,
                            describe(&existing_version),
                            describe(&version)
                        ))?;
                    }
                    return Ok(()); // Already registered
                }
            }

            // Warn about fields we don't implement yet. After the dedup
            // early-return, so this fires once per distinct dependency rather
            // than once per call.
            for pair in dep.pairs::<String, Value>() {
                let (key, _) = pair?;
                if UNSUPPORTED_FIELDS.contains(&key.as_str()) {
                    warn_fn.call::<()>(format!(
                        "add_html_dependency: field '{}' is not yet supported and will be ignored",
                        key
                    ))?;
                }
            }

            // `meta` and `links` entries become tags in the head, and `head`
            // is written there as is, once per distinct dependency (this is
            // after the dedup early-return). They go through the text
            // includes, so they come after the scripts of all dependencies;
            // Quarto 1 writes `head` before the scripts of a later dependency
            // (issue #1744). The in-header includes also reach LaTeX and
            // Typst output, where an HTML tag is an error, so only HTML
            // formats get them.
            let mut head_tags = dep_meta_tags(&dep)?;
            head_tags.extend(dep_link_tags(&dep)?);
            head_tags.extend(dep.get::<Option<String>>("head")?);
            let format: String = lua.globals().get("FORMAT")?;
            if is_html_output(&format) {
                let includes: Table = doc_table.get("_text_includes")?;
                for tag in head_tags {
                    let include = lua.create_table()?;
                    include.set("location", "in-header")?;
                    include.set("text", tag)?;
                    includes.set(includes.raw_len() + 1, include)?;
                }
            }

            // Read and resolve file paths
            let stylesheets = read_dep_files(lua, &dep, "stylesheets")?;
            let scripts = read_dep_files(lua, &dep, "scripts")?;
            let resources = read_dep_files(lua, &dep, "resources")?;
            let script_dir = current_script_dir(lua)?;

            // Store as a Lua table
            let entry = lua.create_table()?;
            entry.set("name", name)?;
            entry.set("version", version)?;
            entry.set("stylesheets", dep_files_to_lua(lua, &stylesheets)?)?;
            entry.set("scripts", dep_files_to_lua(lua, &scripts)?)?;
            entry.set("resources", dep_files_to_lua(lua, &resources)?)?;
            if !script_dir.is_empty() {
                entry.set("base_dir", script_dir)?;
            }

            let len = deps.raw_len();
            deps.set(len + 1, entry)?;

            Ok(())
        })?,
    )?;
    let add_dep_fn: mlua::Function = doc.get("add_html_dependency")?;
    doc.set("addHtmlDependency", add_dep_fn)?;

    // quarto.doc.attach_to_dependency(name, pathOrFileObj)
    //
    // Add a file to the `resources` of the dependency called `name`. The file
    // is a path or a `{path = ..., name = ...}` table, resolved like the
    // entries of `add_html_dependency`. As in Quarto 1, attachments are matched
    // to dependencies when the filters finish, so the call may come before the
    // dependency is registered, and another filter of the same list may
    // register it (GH #1720). An attachment is dropped when neither happens.
    doc.set(
        "attach_to_dependency",
        lua.create_function(|lua, (name, file): (String, Value)| {
            let file = normalize_dep_file(lua, &file)?;
            let quarto: Table = lua.globals().get("quarto")?;
            let doc_table: Table = quarto.get("doc")?;
            let attachments: Table = doc_table.get("_attachments")?;
            let entry = lua.create_table()?;
            entry.set("dep", name)?;
            entry.set("file", dep_file_to_lua(lua, &file)?)?;
            attachments.set(attachments.raw_len() + 1, entry)?;
            Ok(())
        })?,
    )?;
    let attach_fn: mlua::Function = doc.get("attach_to_dependency")?;
    doc.set("attachToDependency", attach_fn)?;

    // quarto.doc.include_text(location, text)
    doc.set(
        "include_text",
        lua.create_function(|lua, (location, text): (String, String)| {
            match location.as_str() {
                "in-header" | "before-body" | "after-body" => {}
                _ => {
                    return Err(mlua::Error::runtime(format!(
                        "include_text: invalid location '{}', must be 'in-header', 'before-body', or 'after-body'",
                        location
                    )));
                }
            }

            let quarto: Table = lua.globals().get("quarto")?;
            let doc_table: Table = quarto.get("doc")?;
            let includes: Table = doc_table.get("_text_includes")?;

            let entry = lua.create_table()?;
            entry.set("location", location)?;
            entry.set("text", text)?;

            let len = includes.raw_len();
            includes.set(len + 1, entry)?;

            Ok(())
        })?,
    )?;
    let include_text_fn: mlua::Function = doc.get("include_text")?;
    doc.set("includeText", include_text_fn)?;

    // quarto.doc.add_resource(path) — bd-o8pr Phase 3.
    //
    // Append `path` to the per-document resource report. A relative path
    // is resolved against the calling script's directory, as Quarto 1
    // does (`resolvePathExt` in init.lua; bd-2ly17i0d). Without a known
    // script directory it is left as is, and resolved against the
    // document downstream. The orchestrator drains the report after the
    // filter pass and copies the file into the output dir, at its
    // project-relative path.
    //
    // Calls are append-only by design: there is no remove_resource.
    // A filter that mutates `meta.resources` to remove an entry is
    // still defended against by the additivity-defense in the
    // ResourceReportStage (re-reads meta.resources, unions with the
    // profile snapshot).
    doc.set(
        "add_resource",
        lua.create_function(|lua, path: String| {
            if path.is_empty() {
                return Err(mlua::Error::runtime(
                    "add_resource: path must be a non-empty string",
                ));
            }
            let quarto: Table = lua.globals().get("quarto")?;
            let doc_table: Table = quarto.get("doc")?;
            let resources: Table = doc_table.get("_resources")?;
            let script_dir = current_script_dir(lua)?;
            let resolved = if script_dir.is_empty() || std::path::Path::new(&path).is_absolute() {
                path
            } else {
                PathBuf::from(&script_dir)
                    .join(&path)
                    .to_string_lossy()
                    .to_string()
            };
            let len = resources.raw_len();
            resources.set(len + 1, resolved)?;
            Ok(())
        })?,
    )?;
    let add_resource_fn: mlua::Function = doc.get("add_resource")?;
    doc.set("addResource", add_resource_fn)?;

    // quarto.doc.add_format_resource(path) — plan 5.4.
    //
    // Q1 carries the file beside the rendered source. Here the host puts the
    // file's directory on the TeX search path (plan 5.1's mechanism); other
    // routes warn (Q-16-17). A relative path resolves against the calling
    // script, as in Q1 (`resolvePathExt`).
    doc.set(
        "add_format_resource",
        lua.create_function(|lua, path: String| {
            if path.is_empty() {
                return Err(mlua::Error::runtime(
                    "add_format_resource: path must be a non-empty string",
                ));
            }
            let resolved = resolve_dep_path(lua, &path)?;
            let quarto: Table = lua.globals().get("quarto")?;
            let doc_table: Table = quarto.get("doc")?;
            let list: Table = doc_table.get("_format_resources")?;
            list.set(list.raw_len() + 1, resolved.to_string_lossy().to_string())?;
            Ok(())
        })?,
    )?;
    let f: mlua::Function = doc.get("add_format_resource")?;
    doc.set("addFormatResource", f)?;

    // quarto.doc.include_file(location, path) — plan 5.4.
    //
    // Reads the file now (relative to the calling script) and records its
    // contents as a text include at `location`.
    doc.set(
        "include_file",
        lua.create_function(|lua, (location, path): (String, String)| {
            let loc = match location.as_str() {
                "in-header" | "before-body" | "after-body" => location.clone(),
                _ => {
                    return Err(mlua::Error::runtime(format!(
                        "include_file: invalid location '{}', must be 'in-header', 'before-body', or 'after-body'",
                        location
                    )));
                }
            };
            let resolved = resolve_dep_path(lua, &path)?;
            let text = std::fs::read_to_string(&resolved).map_err(|e| {
                mlua::Error::runtime(format!(
                    "include_file: cannot read '{}': {}",
                    resolved.display(),
                    e
                ))
            })?;
            let quarto: Table = lua.globals().get("quarto")?;
            let doc_table: Table = quarto.get("doc")?;
            let includes: Table = doc_table.get("_text_includes")?;
            let entry = lua.create_table()?;
            entry.set("location", loc)?;
            entry.set("text", text)?;
            includes.set(includes.raw_len() + 1, entry)?;
            Ok(())
        })?,
    )?;
    let f: mlua::Function = doc.get("include_file")?;
    doc.set("includeFile", f)?;

    quarto.set("doc", doc)?;
    Ok(())
}

/// Set `quarto.doc.language` from `meta`: the resolved language terms as a
/// plain table of strings (`quarto.doc.language['toc-title-document']`), as
/// Quarto 1 provides (GH #1569).
///
/// quarto-core's LanguageResolveStage injects the table at
/// `meta.quarto.language` before any Lua runs. Without it (pampa run on its
/// own) the field is an empty table, like Q1's `param("language", {})`
/// default. Does nothing when `quarto.doc` is not registered.
pub fn set_doc_language(lua: &Lua, meta: &ConfigValue) -> Result<()> {
    let quarto: Table = lua.globals().get("quarto")?;
    let Some(doc) = quarto.get::<Option<Table>>("doc")? else {
        return Ok(());
    };
    let language = lua.create_table()?;
    if let Some(ConfigValueKind::Map(entries)) = meta
        .get("quarto")
        .and_then(|q| q.get("language"))
        .map(|l| &l.value)
    {
        for entry in entries {
            if let Some(text) = entry.value.as_plain_text() {
                language.set(entry.key.as_str(), text)?;
            }
        }
    }
    doc.set("language", language)
}

// =========================================================================
// Extraction functions
// =========================================================================

/// Extract HTML dependencies collected during Lua execution, with the files
/// attached to them in the same Lua state.
pub fn extract_html_dependencies(lua: &Lua) -> Result<Vec<HtmlDependency>> {
    let quarto: Table = lua.globals().get("quarto")?;
    let doc: Table = quarto.get("doc")?;
    let deps: Table = doc.get("_dependencies")?;

    let mut result = Vec::new();
    for i in 1..=deps.raw_len() {
        let entry: Table = deps.get(i)?;
        let name: String = entry.get("name")?;
        let version: Option<String> = entry.get("version")?;

        let base_dir: Option<String> = entry.get("base_dir")?;

        result.push(HtmlDependency {
            name,
            version,
            stylesheets: dep_files_from_lua(&entry, "stylesheets")?,
            scripts: dep_files_from_lua(&entry, "scripts")?,
            resources: dep_files_from_lua(&entry, "resources")?,
            base_dir: base_dir.map(PathBuf::from),
        });
    }

    merge_dependency_attachments(&mut result, &extract_dependency_attachments(lua)?);
    Ok(result)
}

/// Extract the files passed to `quarto.doc.attach_to_dependency` during Lua
/// execution, whether or not this Lua state registered their dependency.
pub fn extract_dependency_attachments(lua: &Lua) -> Result<Vec<DependencyAttachment>> {
    let quarto: Table = lua.globals().get("quarto")?;
    let doc: Table = quarto.get("doc")?;
    let attachments: Table = doc.get("_attachments")?;

    let mut result = Vec::new();
    for i in 1..=attachments.raw_len() {
        let entry: Table = attachments.get(i)?;
        result.push(DependencyAttachment {
            dependency: entry.get("dep")?,
            file: dep_file_from_lua(&entry.get::<Table>("file")?)?,
        });
    }
    Ok(result)
}

/// Add each attachment to the `resources` of the dependencies with its name.
///
/// Files a dependency already has are skipped: extensions such as shinylive
/// attach the same file once per code block, and the attachments of one filter
/// are merged again with those of the other filters in its list.
pub fn merge_dependency_attachments(
    deps: &mut [HtmlDependency],
    attachments: &[DependencyAttachment],
) {
    for dep in deps {
        for attachment in attachments {
            if attachment.dependency == dep.name && !dep.resources.contains(&attachment.file) {
                dep.resources.push(attachment.file.clone());
            }
        }
    }
}

/// Extract resource paths collected during Lua execution
/// (`bd-o8pr` Phase 3).
///
/// Returns the paths the filter passed to `quarto.doc.add_resource(...)`,
/// already joined to the calling script's directory when one was known.
/// Resolution against the project root happens upstream in
/// `quarto_core::project_resources::resolve_reported_resources`.
pub fn extract_resources(lua: &Lua) -> Result<Vec<PathBuf>> {
    let quarto: Table = lua.globals().get("quarto")?;
    let doc: Table = quarto.get("doc")?;
    let resources: Table = doc.get("_resources")?;

    let mut result = Vec::new();
    for i in 1..=resources.raw_len() {
        let path: String = resources.get(i)?;
        result.push(PathBuf::from(path));
    }
    Ok(result)
}

/// Paths the filter passed to `quarto.doc.add_format_resource(...)` (plan 5.4), resolved
/// against the calling script's directory when one was known.
pub fn extract_format_resources(lua: &Lua) -> Result<Vec<PathBuf>> {
    let quarto: Table = lua.globals().get("quarto")?;
    let doc: Table = quarto.get("doc")?;
    let list: Table = doc.get("_format_resources")?;
    let mut result = Vec::new();
    for i in 1..=list.raw_len() {
        let path: String = list.get(i)?;
        result.push(PathBuf::from(path));
    }
    Ok(result)
}

/// Extract text includes collected during Lua execution.
pub fn extract_text_includes(lua: &Lua) -> Result<Vec<TextInclude>> {
    let quarto: Table = lua.globals().get("quarto")?;
    let doc: Table = quarto.get("doc")?;
    let includes: Table = doc.get("_text_includes")?;

    let mut result = Vec::new();
    for i in 1..=includes.raw_len() {
        let entry: Table = includes.get(i)?;
        let location_str: String = entry.get("location")?;
        let content: String = entry.get("text")?;

        let location = match location_str.as_str() {
            "in-header" => IncludeLocation::InHeader,
            "before-body" => IncludeLocation::BeforeBody,
            "after-body" => IncludeLocation::AfterBody,
            _ => {
                return Err(mlua::Error::runtime(format!(
                    "invalid include location: {}",
                    location_str
                )));
            }
        };

        result.push(TextInclude { location, content });
    }

    Ok(result)
}

// =========================================================================
// Tests
// =========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lua::constructors::register_pandoc_namespace;
    use crate::lua::mediabag::create_shared_mediabag;
    use crate::lua::quarto_api::{push_script_dir, register_quarto_api};
    use std::sync::Arc;

    fn create_test_lua() -> Lua {
        let lua = Lua::new();
        let runtime = Arc::new(quarto_system_runtime::NativeRuntime::new());
        register_pandoc_namespace(&lua, runtime, create_shared_mediabag()).unwrap();
        register_quarto_api(&lua).unwrap();
        register_quarto_doc(&lua).unwrap();
        lua
    }

    fn create_test_lua_with_format(format: &str) -> Lua {
        let lua = create_test_lua();
        lua.globals().set("FORMAT", format).unwrap();
        lua
    }

    /// Messages accumulated in `quarto._diagnostics` by `quarto.warn` /
    /// `quarto.error`. Used to assert *how many times* a diagnostic fired,
    /// which is the whole point of
    /// `bd-add-html-dependency-version-5tnub5ds`.
    fn diagnostic_messages(lua: &Lua) -> Vec<String> {
        let quarto: Table = lua.globals().get("quarto").unwrap();
        let diagnostics: Table = quarto.get("_diagnostics").unwrap();
        (1..=diagnostics.raw_len())
            .map(|i| {
                let entry: Table = diagnostics.get(i).unwrap();
                entry.get::<String>("message").unwrap()
            })
            .collect()
    }

    // =====================================================================
    // is_format tests
    // =====================================================================

    #[test]
    fn test_is_format_match_with_base() {
        assert!(is_format_match_with_base(
            "html",
            Some("dashboard"),
            "dashboard"
        ));
        assert!(is_format_match_with_base("html", Some("dashboard"), "html"));
        assert!(is_format_match_with_base(
            "html",
            Some("dashboard"),
            "html:js"
        ));
        assert!(!is_format_match_with_base(
            "html",
            Some("dashboard"),
            "revealjs"
        ));
        assert!(!is_format_match_with_base("html", None, "dashboard"));
        assert!(!is_format_match_with_base(
            "html",
            Some("html"),
            "dashboard"
        ));
    }

    #[test]
    fn test_is_format_exact_match() {
        let lua = create_test_lua_with_format("html");
        let result: bool = lua
            .load(r#"return quarto.doc.is_format("html")"#)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn test_is_format_html_matches_html5() {
        let lua = create_test_lua_with_format("html5");
        let result: bool = lua
            .load(r#"return quarto.doc.is_format("html")"#)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn test_is_format_html_js_true_for_html() {
        let lua = create_test_lua_with_format("html");
        let result: bool = lua
            .load(r#"return quarto.doc.is_format("html:js")"#)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn test_is_format_html_js_false_for_epub3() {
        let lua = create_test_lua_with_format("epub3");
        let result: bool = lua
            .load(r#"return quarto.doc.is_format("html:js")"#)
            .eval()
            .unwrap();
        assert!(!result);
    }

    #[test]
    fn test_is_format_latex_matches_pdf() {
        let lua = create_test_lua_with_format("pdf");
        let result: bool = lua
            .load(r#"return quarto.doc.is_format("latex")"#)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn test_is_format_unknown_returns_false() {
        let lua = create_test_lua_with_format("html");
        let result: bool = lua
            .load(r#"return quarto.doc.is_format("unknown")"#)
            .eval()
            .unwrap();
        assert!(!result);
    }

    #[test]
    fn test_is_format_alias_works() {
        let lua = create_test_lua_with_format("html");
        let result: bool = lua
            .load(r#"return quarto.doc.isFormat("html")"#)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn test_is_format_reads_format_at_call_time() {
        let lua = create_test_lua_with_format("html");
        let result1: bool = lua
            .load(r#"return quarto.doc.is_format("html")"#)
            .eval()
            .unwrap();
        assert!(result1);

        // Change FORMAT
        lua.globals().set("FORMAT", "latex").unwrap();
        let result2: bool = lua
            .load(r#"return quarto.doc.is_format("html")"#)
            .eval()
            .unwrap();
        assert!(!result2);

        let result3: bool = lua
            .load(r#"return quarto.doc.is_format("latex")"#)
            .eval()
            .unwrap();
        assert!(result3);
    }

    // =====================================================================
    // has_bootstrap tests
    // =====================================================================

    #[test]
    fn test_has_bootstrap_true_for_html() {
        let lua = create_test_lua_with_format("html");
        let result: bool = lua
            .load(r#"return quarto.doc.has_bootstrap()"#)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn test_has_bootstrap_false_for_latex() {
        let lua = create_test_lua_with_format("latex");
        let result: bool = lua
            .load(r#"return quarto.doc.has_bootstrap()"#)
            .eval()
            .unwrap();
        assert!(!result);
    }

    #[test]
    fn test_has_bootstrap_false_for_epub() {
        let lua = create_test_lua_with_format("epub3");
        let result: bool = lua
            .load(r#"return quarto.doc.has_bootstrap()"#)
            .eval()
            .unwrap();
        assert!(!result);
    }

    // =====================================================================
    // add_html_dependency tests
    // =====================================================================

    #[test]
    fn test_add_html_dependency_stores_and_deduplicates() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            quarto.doc.add_html_dependency({name = "test-dep", stylesheets = {"a.css"}})
            quarto.doc.add_html_dependency({name = "test-dep", stylesheets = {"b.css"}})
            quarto.doc.add_html_dependency({name = "other-dep", scripts = {"c.js"}})
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].name, "test-dep");
        assert_eq!(deps[0].stylesheets.len(), 1); // Not 2 — deduplicated
        assert_eq!(deps[1].name, "other-dep");
    }

    #[test]
    fn test_add_html_dependency_string_and_table_entries() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(
            r#"
            quarto.doc.add_html_dependency({
                name = "mixed",
                stylesheets = {"style.css", {name = "other.css", path = "other.css"}},
            })
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].stylesheets.len(), 2);
        assert_eq!(
            deps[0].stylesheets[0],
            DependencyFile::new(PathBuf::from("/ext").join("style.css"))
        );
        assert_eq!(
            deps[0].stylesheets[1],
            DependencyFile::new(PathBuf::from("/ext").join("other.css")).with_name("other.css")
        );
    }

    // bd-mcy2316m: the `name` sub-field of a table entry is the output path
    // of the copied file, relative to the dependency directory (Q1 parity).
    #[test]
    fn test_add_html_dependency_table_entry_name_is_kept() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(
            r#"
            quarto.doc.add_html_dependency({
                name = "zoom",
                scripts = {{name = "zoom.min.js", path = "src/zoom.js"}},
            })
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(
            deps[0].scripts,
            vec![
                DependencyFile::new(PathBuf::from("/ext").join("src/zoom.js"))
                    .with_name("zoom.min.js")
            ]
        );
    }

    // Issue #1507: `attribs` of a table entry are kept, sorted by name, and
    // survive the round trip through the Lua-side registry.
    #[test]
    fn test_add_html_dependency_table_entry_attribs_are_kept() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(
            r#"
            quarto.doc.add_html_dependency({
                name = "demo",
                scripts = {{path = "demo.js", attribs = {type = "module", defer = "defer"}}},
                stylesheets = {{path = "demo.css", attribs = {media = "print"}}},
            })
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(
            deps[0].scripts,
            vec![
                DependencyFile::new(PathBuf::from("/ext").join("demo.js"))
                    .with_attribs([("defer", "defer"), ("type", "module")])
            ]
        );
        assert_eq!(
            deps[0].scripts[0].attribs,
            vec![
                ("defer".to_string(), "defer".to_string()),
                ("type".to_string(), "module".to_string())
            ]
        );
        assert_eq!(
            deps[0].stylesheets[0].attribs,
            vec![("media".to_string(), "print".to_string())]
        );
    }

    #[test]
    fn test_add_html_dependency_attribs_names_are_validated() {
        for bad in ["", "a b", "x\\\"y", "a>b", "a=b"] {
            let lua = create_test_lua_with_format("html");
            let err = lua
                .load(format!(
                    r#"quarto.doc.add_html_dependency({{
                        name = "demo",
                        scripts = {{{{path = "demo.js", attribs = {{["{bad}"] = "v"}}}}}},
                    }})"#
                ))
                .exec()
                .expect_err(&format!("attribute name {bad:?} must be rejected"));
            assert!(
                err.to_string().contains("'attribs'"),
                "error for {bad:?} should mention 'attribs': {err}"
            );
        }
    }

    #[test]
    fn test_add_html_dependency_name_must_stay_inside_dependency_dir() {
        for bad in ["../escape.js", "/abs/escape.js", "a/../../escape.js", ""] {
            let lua = create_test_lua_with_format("html");
            let err = lua
                .load(format!(
                    r#"quarto.doc.add_html_dependency({{
                        name = "zoom",
                        scripts = {{{{name = "{bad}", path = "zoom.js"}}}},
                    }})"#
                ))
                .exec()
                .expect_err(&format!("name {bad:?} must be rejected"));
            assert!(
                err.to_string().contains("'name'"),
                "error for {bad:?} should mention 'name': {err}"
            );
        }
    }

    // D5: the registering filter's directory is recorded, so the output
    // layout can mirror the extension's own layout.
    #[test]
    fn test_add_html_dependency_records_script_dir_as_base_dir() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/my/extension").unwrap();
        lua.load(r#"quarto.doc.add_html_dependency({name = "dep", stylesheets = {"css/a.css"}})"#)
            .exec()
            .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps[0].base_dir, Some(PathBuf::from("/my/extension")));
    }

    #[test]
    fn test_add_html_dependency_without_script_dir_has_no_base_dir() {
        let lua = create_test_lua_with_format("html");
        lua.load(r#"quarto.doc.add_html_dependency({name = "dep", stylesheets = {"a.css"}})"#)
            .exec()
            .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps[0].base_dir, None);
    }

    // Stored engine captures carry dependency files as plain strings; they
    // must keep deserializing, and a file without an explicit name must keep
    // serializing in that form.
    #[test]
    fn test_dependency_file_serde_accepts_and_emits_plain_strings() {
        let plain: DependencyFile = serde_json::from_str(r#""libs/a.js""#).unwrap();
        assert_eq!(plain, DependencyFile::new(PathBuf::from("libs/a.js")));
        assert_eq!(serde_json::to_string(&plain).unwrap(), r#""libs/a.js""#);

        let named = DependencyFile::new(PathBuf::from("src/a.js")).with_name("a.min.js");
        let json = serde_json::to_string(&named).unwrap();
        assert_eq!(json, r#"{"path":"src/a.js","name":"a.min.js"}"#);
        assert_eq!(
            serde_json::from_str::<DependencyFile>(&json).unwrap(),
            named
        );

        let attributed =
            DependencyFile::new(PathBuf::from("a.js")).with_attribs([("type", "module")]);
        let json = serde_json::to_string(&attributed).unwrap();
        assert_eq!(json, r#"{"path":"a.js","attribs":{"type":"module"}}"#);
        assert_eq!(
            serde_json::from_str::<DependencyFile>(&json).unwrap(),
            attributed
        );

        // A dependency serialized before `resources` / `base_dir` existed.
        let old: HtmlDependency = serde_json::from_str(
            r#"{"name":"d","version":null,"stylesheets":["a.css"],"scripts":[]}"#,
        )
        .unwrap();
        assert_eq!(old.resources, vec![]);
        assert_eq!(old.base_dir, None);
    }

    #[test]
    fn test_add_html_dependency_resolves_relative_paths() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/my/extension").unwrap();
        lua.load(
            r#"
            quarto.doc.add_html_dependency({
                name = "dep",
                stylesheets = {"style.css"},
                scripts = {"script.js"},
            })
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        let ext = PathBuf::from("/my/extension");
        assert_eq!(deps[0].stylesheets[0].path, ext.join("style.css"));
        assert_eq!(deps[0].scripts[0].path, ext.join("script.js"));
    }

    #[test]
    fn test_add_html_dependency_warns_unsupported_fields() {
        let lua = create_test_lua_with_format("html");
        // This should not error, just warn
        lua.load(
            r#"
            quarto.doc.add_html_dependency({
                name = "dep",
                stylesheets = {"style.css"},
                serviceworkers = {"sw.js"},
            })
            "#,
        )
        .exec()
        .unwrap();

        // Verify the dep was still stored
        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps.len(), 1);
    }

    #[test]
    fn test_add_html_dependency_errors_unknown_fields() {
        let lua = create_test_lua_with_format("html");
        let result = lua
            .load(
                r#"
            quarto.doc.add_html_dependency({
                name = "dep",
                stylesheets = {"style.css"},
                totally_bogus = true,
            })
            "#,
            )
            .exec();

        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("unknown field"), "Error was: {}", err);
    }

    // ---------------------------------------------------------------------
    // bd-add-html-dependency-version-5tnub5ds
    //
    // Extensions are written to call add_html_dependency unconditionally for
    // every matching element — that is the documented idiom, and the dedup
    // by name is what makes it safe. The unsupported-field warning must
    // therefore fire once per *distinct dependency*, not once per *call*.
    // ---------------------------------------------------------------------

    #[test]
    fn test_add_html_dependency_warns_unsupported_field_once_per_dependency() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            for _ = 1, 3 do
                quarto.doc.add_html_dependency({
                    name = "dep",
                    stylesheets = {"style.css"},
                    serviceworkers = {"sw.js"},
                })
            end
            "#,
        )
        .exec()
        .unwrap();

        // Three calls, one distinct dependency, one warning.
        let warnings = diagnostic_messages(&lua);
        assert_eq!(
            warnings.len(),
            1,
            "expected exactly one warning for one distinct dependency, got: {warnings:?}"
        );
        assert!(
            warnings[0].contains("'serviceworkers'"),
            "was: {}",
            warnings[0]
        );
        assert_eq!(extract_html_dependencies(&lua).unwrap().len(), 1);
    }

    // Issue #1506: `meta` entries become `<meta name content>` tags in the
    // head, sorted by name, HTML-escaped, once per distinct dependency, and
    // without a "not yet supported" warning.
    #[test]
    fn test_add_html_dependency_meta_becomes_header_meta_tags() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            for _ = 1, 2 do
                quarto.doc.add_html_dependency({
                    name = "demo",
                    scripts = {"demo.js"},
                    meta = {
                        ["demo:z"] = "last",
                        ["demo:base-dir"] = "assets",
                        ["demo:quote"] = 'a "b" & <c>',
                    },
                })
            end
            "#,
        )
        .exec()
        .unwrap();

        assert!(
            diagnostic_messages(&lua).is_empty(),
            "expected no warnings, got: {:?}",
            diagnostic_messages(&lua)
        );
        let includes = extract_text_includes(&lua).unwrap();
        let contents: Vec<&str> = includes.iter().map(|i| i.content.as_str()).collect();
        assert_eq!(
            contents,
            vec![
                r#"<meta name="demo:base-dir" content="assets">"#,
                r#"<meta name="demo:quote" content="a &quot;b&quot; &amp; &lt;c&gt;">"#,
                r#"<meta name="demo:z" content="last">"#,
            ]
        );
        assert!(
            includes
                .iter()
                .all(|i| i.location == IncludeLocation::InHeader)
        );
        assert_eq!(extract_html_dependencies(&lua).unwrap().len(), 1);
    }

    // Issue #1744: `links` entries become `<link>` tags and `head` is written
    // as is, once per distinct dependency, after the `meta` tags, and without
    // a "not yet supported" warning.
    #[test]
    fn test_add_html_dependency_links_and_head_become_header_includes() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            for _ = 1, 2 do
                quarto.doc.add_html_dependency({
                    name = "demo",
                    head = '<script>window.demoOption = "on";</script>',
                    links = {
                        {rel = "preload", href = "https://example.com/x?a=1&b=2"},
                        {rel = "alternate", href = "feed.xml", type = "application/rss+xml"},
                    },
                    meta = {demo = "on"},
                })
            end
            "#,
        )
        .exec()
        .unwrap();

        assert_eq!(diagnostic_messages(&lua), Vec::<String>::new());
        let includes = extract_text_includes(&lua).unwrap();
        let contents: Vec<&str> = includes.iter().map(|i| i.content.as_str()).collect();
        assert_eq!(
            contents,
            vec![
                r#"<meta name="demo" content="on">"#,
                r#"<link rel="preload" href="https://example.com/x?a=1&amp;b=2">"#,
                r#"<link rel="alternate" href="feed.xml" type="application/rss+xml">"#,
                r#"<script>window.demoOption = "on";</script>"#,
            ]
        );
        assert!(
            includes
                .iter()
                .all(|i| i.location == IncludeLocation::InHeader)
        );
    }

    // Quarto 1 rejects a link without `rel` or `href`, and a `links` value
    // that is not an array.
    #[test]
    fn test_add_html_dependency_rejects_invalid_links() {
        for (links, expected) in [
            (r#"{{rel = "preload"}}"#, "both rel and href"),
            (r#"{{href = "x.css"}}"#, "both rel and href"),
            (r#"{"x.css"}"#, "both rel and href"),
            (
                r#"{rel = "preload", href = "x.css"}"#,
                "links must be an array",
            ),
            (r#""x.css""#, "links must be an array"),
        ] {
            let lua = create_test_lua_with_format("html");
            let err = lua
                .load(format!(
                    r#"quarto.doc.add_html_dependency({{name = "demo", links = {links}}})"#
                ))
                .exec()
                .unwrap_err()
                .to_string();
            assert!(err.contains(expected), "links = {links}: {err}");
        }
    }

    // The in-header includes also reach LaTeX and Typst output, where an HTML
    // tag is a syntax error, so only HTML formats get a dependency's tags.
    #[test]
    fn test_add_html_dependency_head_tags_only_for_html_formats() {
        for (format, expected) in [("html", 3), ("revealjs", 3), ("latex", 0), ("typst", 0)] {
            let lua = create_test_lua_with_format(format);
            lua.load(
                r#"
                quarto.doc.add_html_dependency({
                    name = "demo",
                    head = "<style></style>",
                    links = {{rel = "preload", href = "x.css"}},
                    meta = {demo = "on"},
                })
                "#,
            )
            .exec()
            .unwrap();
            let includes = extract_text_includes(&lua).unwrap();
            assert_eq!(includes.len(), expected, "format: {format}");
        }
    }

    // Issue #1412: `resources` is supported. Files are resolved like
    // stylesheets and scripts, and no "not yet supported" warning fires.
    #[test]
    fn test_add_html_dependency_resources_are_extracted_without_warning() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(
            r#"
            quarto.doc.add_html_dependency({
                name = "player",
                stylesheets = {"player.css"},
                resources = {"notes.txt", {path = "fonts/Mono.woff2", name = "Mono.woff2"}},
            })
            "#,
        )
        .exec()
        .unwrap();

        assert_eq!(diagnostic_messages(&lua), Vec::<String>::new());
        let deps = extract_html_dependencies(&lua).unwrap();
        let ext = PathBuf::from("/ext");
        assert_eq!(
            deps[0].resources,
            vec![
                DependencyFile::new(ext.join("notes.txt")),
                DependencyFile::new(ext.join("fonts/Mono.woff2")).with_name("Mono.woff2"),
            ]
        );
    }

    #[test]
    fn test_add_html_dependency_resources_must_be_an_array() {
        let lua = create_test_lua_with_format("html");
        let err = lua
            .load(r#"quarto.doc.add_html_dependency({name = "d", resources = "notes.txt"})"#)
            .exec()
            .expect_err("a string 'resources' must be rejected");
        assert!(
            err.to_string().contains("'resources' must be an array"),
            "{err}"
        );
    }

    // Issue #1504: `attach_to_dependency` adds files to the `resources` of
    // the named dependency, before or after it is registered, once each.
    #[test]
    fn test_attach_to_dependency_adds_resources() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(
            r#"
            quarto.doc.attach_to_dependency("demo", "early.json")
            quarto.doc.add_html_dependency({name = "demo", scripts = {"demo.js"}})
            quarto.doc.attach_to_dependency("demo", "data.json")
            quarto.doc.attachToDependency("demo", {path = "pkgs/a.whl", name = "a.whl"})
            quarto.doc.attach_to_dependency("demo", "data.json")
            quarto.doc.attach_to_dependency("other", "lost.json")
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps.len(), 1);
        let ext = PathBuf::from("/ext");
        assert_eq!(
            deps[0].scripts,
            vec![DependencyFile::new(ext.join("demo.js"))]
        );
        assert_eq!(
            deps[0].resources,
            vec![
                DependencyFile::new(ext.join("early.json")),
                DependencyFile::new(ext.join("data.json")),
                DependencyFile::new(ext.join("pkgs/a.whl")).with_name("a.whl"),
            ]
        );
    }

    #[test]
    fn test_attach_to_dependency_keeps_declared_resources_first() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(
            r#"
            quarto.doc.add_html_dependency({name = "demo", resources = {"a.txt"}})
            quarto.doc.attach_to_dependency("demo", "a.txt")
            quarto.doc.attach_to_dependency("demo", "b.txt")
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        let ext = PathBuf::from("/ext");
        assert_eq!(
            deps[0].resources,
            vec![
                DependencyFile::new(ext.join("a.txt")),
                DependencyFile::new(ext.join("b.txt")),
            ]
        );
    }

    // bd-2ly17i0d: `add_resource` paths are relative to the calling
    // script, as in Quarto 1 (`resolvePathExt` in init.lua).
    #[test]
    fn test_add_resource_resolves_against_the_script_directory() {
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(r#"quarto.doc.add_resource("data/x.csv")"#)
            .exec()
            .unwrap();

        assert_eq!(
            extract_resources(&lua).unwrap(),
            vec![PathBuf::from("/ext").join("data/x.csv")]
        );
    }

    /// Without a known script directory there is nothing to resolve
    /// against; the path is left for the document-relative resolution
    /// downstream.
    #[test]
    fn test_add_resource_without_script_dir_keeps_the_raw_path() {
        let lua = create_test_lua_with_format("html");
        lua.load(r#"quarto.doc.add_resource("data/x.csv")"#)
            .exec()
            .unwrap();

        assert_eq!(
            extract_resources(&lua).unwrap(),
            vec![PathBuf::from("data/x.csv")]
        );
    }

    /// The field loop does double duty: it warns on unsupported fields *and*
    /// hard-errors on unknown ones. Only the warning may move after the dedup
    /// early-return — a typo must keep erroring on every call, including one
    /// whose name is already registered.
    #[test]
    fn test_add_html_dependency_errors_unknown_field_on_repeat_call() {
        let lua = create_test_lua_with_format("html");
        lua.load(r#"quarto.doc.add_html_dependency({name = "dep", scripts = {"a.js"}})"#)
            .exec()
            .unwrap();

        let result = lua
            .load(
                r#"
                quarto.doc.add_html_dependency({
                    name = "dep",
                    scripts = {"a.js"},
                    totally_bogus = true,
                })
                "#,
            )
            .exec();

        assert!(
            result.is_err(),
            "an unknown field must error even when the dependency name is already registered"
        );
        let err = result.unwrap_err().to_string();
        assert!(err.contains("unknown field"), "Error was: {}", err);
    }

    #[test]
    fn test_add_html_dependency_version_does_not_warn() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            quarto.doc.add_html_dependency({
                name = "dep",
                version = "1.0.0",
                scripts = {"dep.js"},
            })
            "#,
        )
        .exec()
        .unwrap();

        assert_eq!(
            diagnostic_messages(&lua),
            Vec::<String>::new(),
            "'version' is supported; it must not warn"
        );
    }

    #[test]
    fn test_add_html_dependency_version_is_extracted() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            quarto.doc.add_html_dependency({name = "versioned", version = "1.0.0", scripts = {"a.js"}})
            quarto.doc.add_html_dependency({name = "plain", scripts = {"b.js"}})
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].version.as_deref(), Some("1.0.0"));
        assert_eq!(deps[1].version, None);
    }

    /// Within one document, registering the same name at a different version
    /// is first-wins (as in Quarto 1) *and* warns — injecting two versions of
    /// one library into a single page is a bug, not a feature. Cross-*render*
    /// coexistence, which is what `freeze` needs, is handled downstream by the
    /// versioned artifact key, not here.
    #[test]
    fn test_add_html_dependency_same_name_different_version_warns_and_keeps_first() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            quarto.doc.add_html_dependency({name = "dep", version = "1.0.0", scripts = {"a.js"}})
            quarto.doc.add_html_dependency({name = "dep", version = "2.0.0", scripts = {"b.js"}})
            "#,
        )
        .exec()
        .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps.len(), 1, "first registration wins");
        assert_eq!(deps[0].version.as_deref(), Some("1.0.0"));

        let warnings = diagnostic_messages(&lua);
        assert_eq!(
            warnings.len(),
            1,
            "a version conflict within one document should warn, got: {warnings:?}"
        );
        assert!(
            warnings[0].contains("dep") && warnings[0].contains("2.0.0"),
            "warning should name the dependency and the rejected version, was: {}",
            warnings[0]
        );
    }

    /// The same name at the *same* version is the ordinary
    /// call-once-per-element idiom, and must stay silent.
    #[test]
    fn test_add_html_dependency_same_name_same_version_is_silent() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            quarto.doc.add_html_dependency({name = "dep", version = "1.0.0", scripts = {"a.js"}})
            quarto.doc.add_html_dependency({name = "dep", version = "1.0.0", scripts = {"a.js"}})
            "#,
        )
        .exec()
        .unwrap();

        assert_eq!(extract_html_dependencies(&lua).unwrap().len(), 1);
        assert_eq!(diagnostic_messages(&lua), Vec::<String>::new());
    }

    #[test]
    fn test_add_html_dependency_camel_case_alias() {
        let lua = create_test_lua_with_format("html");
        lua.load(r#"quarto.doc.addHtmlDependency({name = "dep", stylesheets = {"a.css"}})"#)
            .exec()
            .unwrap();

        let deps = extract_html_dependencies(&lua).unwrap();
        assert_eq!(deps.len(), 1);
    }

    // =====================================================================
    // include_text tests
    // =====================================================================

    #[test]
    fn test_include_text_stores_correctly() {
        let lua = create_test_lua_with_format("html");
        lua.load(
            r#"
            quarto.doc.include_text("in-header", "<meta name='test'>")
            quarto.doc.include_text("before-body", "<div>before</div>")
            quarto.doc.include_text("after-body", "<div>after</div>")
            "#,
        )
        .exec()
        .unwrap();

        let includes = extract_text_includes(&lua).unwrap();
        assert_eq!(includes.len(), 3);
        assert_eq!(includes[0].location, IncludeLocation::InHeader);
        assert_eq!(includes[0].content, "<meta name='test'>");
        assert_eq!(includes[1].location, IncludeLocation::BeforeBody);
        assert_eq!(includes[2].location, IncludeLocation::AfterBody);
    }

    #[test]
    fn test_include_text_rejects_invalid_location() {
        let lua = create_test_lua_with_format("html");
        let result = lua
            .load(r#"quarto.doc.include_text("invalid-location", "text")"#)
            .exec();
        assert!(result.is_err());
    }

    #[test]
    fn test_include_text_camel_case_alias() {
        let lua = create_test_lua_with_format("html");
        lua.load(r#"quarto.doc.includeText("in-header", "<style></style>")"#)
            .exec()
            .unwrap();

        let includes = extract_text_includes(&lua).unwrap();
        assert_eq!(includes.len(), 1);
    }

    // =====================================================================
    // add_format_resource / include_file (plan 5.4)
    // =====================================================================

    /// Q1 (`init.lua`): `add_format_resource(path)` resolves against the calling script.
    #[test]
    fn test_add_format_resource_resolves_against_the_script_directory() {
        let lua = create_test_lua_with_format("pdf");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(r#"quarto.doc.add_format_resource("res.cls")"#)
            .exec()
            .unwrap();
        assert_eq!(
            extract_format_resources(&lua).unwrap(),
            vec![PathBuf::from("/ext").join("res.cls")]
        );
        // Not confused with `add_resource`.
        assert!(extract_resources(&lua).unwrap().is_empty());
    }

    #[test]
    fn test_add_format_resource_camel_case_alias_and_empty_path() {
        let lua = create_test_lua_with_format("pdf");
        push_script_dir(&lua, "/ext").unwrap();
        lua.load(r#"quarto.doc.addFormatResource("a.sty")"#)
            .exec()
            .unwrap();
        assert_eq!(extract_format_resources(&lua).unwrap().len(), 1);
        assert!(
            lua.load(r#"quarto.doc.add_format_resource("")"#)
                .exec()
                .is_err()
        );
    }

    /// `include_file` reads the file (relative to the script) into a text include.
    #[test]
    fn test_include_file_reads_the_file_as_a_text_include() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("h.html"), "<meta name='f'>").unwrap();
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, dir.path().to_str().unwrap()).unwrap();
        lua.load(r#"quarto.doc.include_file("in-header", "h.html")"#)
            .exec()
            .unwrap();
        lua.load(r#"quarto.doc.includeFile("after-body", "h.html")"#)
            .exec()
            .unwrap();
        let includes = extract_text_includes(&lua).unwrap();
        assert_eq!(includes.len(), 2);
        assert_eq!(includes[0].content, "<meta name='f'>");
        assert_eq!(includes[0].location, IncludeLocation::InHeader);
        assert_eq!(includes[1].location, IncludeLocation::AfterBody);
    }

    #[test]
    fn test_include_file_rejects_bad_location_and_missing_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let lua = create_test_lua_with_format("html");
        push_script_dir(&lua, dir.path().to_str().unwrap()).unwrap();
        assert!(
            lua.load(r#"quarto.doc.include_file("nowhere", "h.html")"#)
                .exec()
                .is_err()
        );
        let err = lua
            .load(r#"quarto.doc.include_file("in-header", "missing.html")"#)
            .exec()
            .unwrap_err();
        assert!(err.to_string().contains("missing.html"), "{err}");
    }

    // =====================================================================
    // Extraction tests
    // =====================================================================

    #[test]
    fn test_extract_empty() {
        let lua = create_test_lua_with_format("html");
        let deps = extract_html_dependencies(&lua).unwrap();
        assert!(deps.is_empty());
        let includes = extract_text_includes(&lua).unwrap();
        assert!(includes.is_empty());
    }

    // =====================================================================
    // quarto.doc.language (GH #1569)
    // =====================================================================

    /// Metadata whose `quarto.language` holds `terms`, the shape
    /// quarto-core's LanguageResolveStage injects.
    fn meta_with_language(terms: &[(&str, &str)]) -> ConfigValue {
        use quarto_pandoc_types::config_value::ConfigMapEntry;
        let src = quarto_source_map::SourceInfo::for_test;
        let entry = |key: &str, value: ConfigValue| ConfigMapEntry {
            key: key.to_string(),
            key_source: src(),
            value,
        };
        let language = ConfigValue::new_map(
            terms
                .iter()
                .map(|(k, v)| entry(k, ConfigValue::new_string(*v, src())))
                .collect(),
            src(),
        );
        let quarto = ConfigValue::new_map(vec![entry("language", language)], src());
        ConfigValue::new_map(vec![entry("quarto", quarto)], src())
    }

    #[test]
    fn test_doc_language_holds_resolved_terms_as_strings() {
        let lua = create_test_lua();
        let meta = meta_with_language(&[
            ("toc-title-document", "Table des matières"),
            ("section-title-appendices", "Annexes"),
        ]);
        crate::lua::metadata::register_quarto_metadata(&lua, &meta).unwrap();
        let (toc, appendices, ty): (String, String, String) = lua
            .load(
                "local l = quarto.doc.language
                 return l['toc-title-document'], l['section-title-appendices'],
                        type(l['toc-title-document'])",
            )
            .eval()
            .unwrap();
        assert_eq!(toc, "Table des matières");
        assert_eq!(appendices, "Annexes");
        assert_eq!(ty, "string");
    }

    /// Without a resolved table (pampa run outside quarto-core) the field
    /// is an empty table, as Q1's `param("language", {})` default, so
    /// indexing it gives nil rather than an error.
    #[test]
    fn test_doc_language_is_empty_table_without_resolved_terms() {
        let lua = create_test_lua();
        let meta = ConfigValue::new_map(vec![], quarto_source_map::SourceInfo::for_test());
        crate::lua::metadata::register_quarto_metadata(&lua, &meta).unwrap();
        let v: Option<String> = lua
            .load("return quarto.doc.language['toc-title-document']")
            .eval()
            .unwrap();
        assert_eq!(v, None);
    }
}
