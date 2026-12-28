/*
 * lua/references.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * pandoc.utils.references(doc) (bd-5k0yprom, issue #1407) and
 * pandoc.utils.citeproc(doc) (bd-yrs6wgs6, issue #1740).
 */

//! `pandoc.utils.references(doc)`: the references a document cites, as
//! CSL tables, read with the same loaders and scope rule as Q2's citeproc
//! (see [`crate::citeproc_filter::document_references`]).
//!
//! Values follow what Pandoc 3.13 returns (probed in
//! `claude-notes/issue-reports/1407/triage.md`): the variables Pandoc keeps
//! as plain text (`id`, `type`, `DOI`, `ISBN`, `ISSN`, `PMCID`, `PMID`,
//! `URL`, `note`) are strings; numbers stay numbers; names are a
//! `pandoc.List` of tables of strings; dates are tables whose `date-parts`
//! is a `List` of `List`s of numbers; every other text variable is
//! `Inlines`, with CSL markup (`<i>`, `<b>`, ...) interpreted.
//!
//! Those names hold for CSL JSON, CSL YAML and inline `references:`.
//! Entries of a BibTeX file have `doi`, `isbn`, `issn` and `url` instead
//! (issue #1722).
//!
//! `pandoc.utils.citeproc(doc)`: the document with its citations and
//! bibliography rendered by Q2's citeproc.

use std::path::PathBuf;
use std::sync::Arc;

use mlua::{Error, Function, Lua, Result, Value};

use quarto_pandoc_types::inline::split_string_to_inlines;

use super::list::{create_inlines_table, create_list_table};
use super::pandoc_doc::{peek_pandoc_doc, push_pandoc_doc};
use super::runtime::SystemRuntime;
use crate::pandoc::{ASTContext, Inline};

/// The directory relative `bibliography` paths resolve against: the
/// project root the host passed (the same base Q2's citeproc uses, since
/// merged metadata holds project-root-relative paths). Without a host,
/// paths resolve against the working directory, as in Pandoc.
#[derive(Debug, Clone)]
pub(crate) struct ReferencesBaseDir(pub PathBuf);

fn references_base_dir(lua: &Lua) -> PathBuf {
    lua.app_data_ref::<ReferencesBaseDir>()
        .map(|dir| dir.0.clone())
        .unwrap_or_default()
}

/// CSL variables Pandoc returns as plain strings rather than `Inlines`.
const STRING_VARIABLES: &[&str] = &[
    "id", "type", "DOI", "ISBN", "ISSN", "PMCID", "PMID", "URL", "note",
];

/// The name Pandoc gives a CSL variable of a BibTeX entry.
fn bibtex_variable_name(name: &str) -> &str {
    match name {
        "DOI" => "doi",
        "ISBN" => "isbn",
        "ISSN" => "issn",
        "URL" => "url",
        other => other,
    }
}

pub(crate) fn create_references(lua: &Lua, runtime: Arc<dyn SystemRuntime>) -> Result<Function> {
    lua.create_function(move |lua, doc: Value| {
        let pandoc = peek_pandoc_doc(lua, doc)?;
        let base_dir = references_base_dir(lua);
        let references =
            crate::citeproc_filter::document_references(&pandoc, &base_dir, runtime.as_ref())
                .map_err(|e| Error::runtime(format!("pandoc.utils.references: {e}")))?;
        let values = references
            .iter()
            .map(|entry| {
                let json = serde_json::to_value(&entry.reference)
                    .map_err(|e| Error::runtime(format!("pandoc.utils.references: {e}")))?;
                reference_to_lua(lua, json, entry.from_bibtex)
            })
            .collect::<Result<Vec<_>>>()?;
        create_list_table(lua, values)
    })
}

/// `pandoc.utils.citeproc(doc)`: every `Cite` keeps its node and gets its
/// rendered text, and the bibliography follows in a `#refs` div, as in
/// Pandoc. Unknown citation keys warn through the host.
///
/// The result is an AST for the filter, not for one writer, so this asks for
/// the `native` target: that adds the `reference-section-title` heading, which
/// an `html` target leaves to the appendix.
pub(crate) fn create_citeproc(lua: &Lua, runtime: Arc<dyn SystemRuntime>) -> Result<Function> {
    lua.create_function(move |lua, doc: Value| {
        let (pandoc, _context, diagnostics, _manifest) =
            crate::citeproc_filter::apply_citeproc_filter_with(
                peek_pandoc_doc(lua, doc)?,
                ASTContext::anonymous(),
                "native",
                true,
                &references_base_dir(lua),
                runtime.as_ref(),
            )
            .map_err(|e| Error::runtime(format!("pandoc.utils.citeproc: {e}")))?;
        super::diagnostics::push_diagnostics(lua, diagnostics);
        push_pandoc_doc(lua, &pandoc)
    })
}

/// One reference: a plain table keyed by CSL variable.
fn reference_to_lua(lua: &Lua, json: serde_json::Value, from_bibtex: bool) -> Result<Value> {
    let serde_json::Value::Object(fields) = json else {
        return Err(Error::runtime(
            "pandoc.utils.references: reference is not an object",
        ));
    };
    let table = lua.create_table()?;
    for (key, value) in fields {
        let lua_value = match value {
            serde_json::Value::String(s) if STRING_VARIABLES.contains(&key.as_str()) => {
                Value::String(lua.create_string(&s)?)
            }
            serde_json::Value::String(s) => {
                let inlines = quarto_citeproc::output::parse_csl_rich_text(&s).to_inlines();
                create_inlines_table(lua, &split_strs(inlines))?
            }
            other => nested_to_lua(lua, other)?,
        };
        let name = if from_bibtex {
            bibtex_variable_name(&key)
        } else {
            &key
        };
        table.set(name, lua_value)?;
    }
    Ok(Value::Table(table))
}

/// Citeproc keeps spaces inside its `Str`s (`Str "A "`); Pandoc's
/// references split words into `Str`/`Space`, as `pandoc.Inlines("A b")`
/// does. Recurses into the containers CSL markup produces.
fn split_strs(inlines: Vec<Inline>) -> Vec<Inline> {
    let mut out = Vec::with_capacity(inlines.len());
    for inline in inlines {
        match inline {
            Inline::Str(s) => out.extend(split_string_to_inlines(&s.text)),
            Inline::Emph(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Emph(e));
            }
            Inline::Strong(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Strong(e));
            }
            Inline::SmallCaps(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::SmallCaps(e));
            }
            Inline::Superscript(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Superscript(e));
            }
            Inline::Subscript(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Subscript(e));
            }
            Inline::Underline(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Underline(e));
            }
            Inline::Span(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Span(e));
            }
            Inline::Quoted(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Quoted(e));
            }
            Inline::Link(mut e) => {
                e.content = split_strs(e.content);
                out.push(Inline::Link(e));
            }
            other => out.push(other),
        }
    }
    out
}

/// A value inside a variable (name parts, date parts): strings stay
/// strings, arrays are `pandoc.List`s.
fn nested_to_lua(lua: &Lua, json: serde_json::Value) -> Result<Value> {
    Ok(match json {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Boolean(b),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Number(n.as_f64().unwrap_or(f64::NAN)),
        },
        serde_json::Value::String(s) => Value::String(lua.create_string(&s)?),
        serde_json::Value::Array(items) => create_list_table(
            lua,
            items
                .into_iter()
                .map(|item| nested_to_lua(lua, item))
                .collect::<Result<Vec<_>>>()?,
        )?,
        serde_json::Value::Object(fields) => {
            let table = lua.create_table()?;
            for (key, value) in fields {
                table.set(key, nested_to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
    })
}
