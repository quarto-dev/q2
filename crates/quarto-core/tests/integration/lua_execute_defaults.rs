/*
 * tests/integration/lua_execute_defaults.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1742: resolved execute options in `doc.meta.execute`.
 */

//! A Lua filter reads the execute options from `doc.meta.execute`. Options
//! nobody set hold the default the engines use for the format, so a filter
//! doesn't have to repeat those rules. Options without a default stay `nil`.
//!
//! Renders through `render_document_to_file`, the entry point `q2 render`
//! uses, with a real filter file on disk.

use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

/// Writes `[name=value]` for each option into the document.
const FILTER: &str = r#"function Pandoc(doc)
  local names = {
    'echo', 'eval', 'output', 'warning', 'include', 'error', 'enabled',
    'fig-width', 'fig-height', 'fig-dpi', 'fig-format',
    'df-print', 'keep-md', 'cache', 'freeze', 'fig-asp',
  }
  for _, name in ipairs(names) do
    local value = doc.meta.execute[name]
    if value ~= nil and type(value) ~= 'boolean' and type(value) ~= 'number' then
      value = pandoc.utils.stringify(value)
    end
    doc.blocks:insert(pandoc.Para(pandoc.Str('[' .. name .. '=' .. tostring(value) .. ']')))
  end
  return doc
end
"#;

fn render(format: &str, front_matter: &str) -> String {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    std::fs::write(dir.join("probe.lua"), FILTER).unwrap();
    let input = dir.join("test.qmd");
    std::fs::write(
        &input,
        format!("---\ntitle: Lua\n{front_matter}---\n\nText.\n"),
    )
    .unwrap();

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let result = render_document_to_file(
        &input,
        format,
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .expect("render must succeed");
    std::fs::read_to_string(&result.output_path).unwrap()
}

#[track_caller]
fn assert_options(output: &str, expected: &[&str]) {
    for option in expected {
        assert!(
            output.contains(&format!("[{option}]")),
            "expected [{option}] in:\n{output}"
        );
    }
}

#[test]
fn filter_sees_defaults_and_author_values() {
    let html = render(
        "html",
        "execute:\n  echo: false\n  fig-width: 4\nfilters: [probe.lua]\n",
    );
    assert_options(
        &html,
        &[
            "echo=false",
            "eval=true",
            "output=true",
            "warning=true",
            "include=true",
            "error=false",
            "fig-width=4",
            "fig-height=5",
            "fig-dpi=96",
            "fig-format=png",
            "df-print=default",
            "keep-md=false",
        ],
    );
}

#[test]
fn filter_sees_defaults_without_an_execute_key() {
    let html = render("html", "filters: [probe.lua]\n");
    assert_options(&html, &["echo=true", "eval=true", "fig-width=7"]);
}

/// The maintainer's decision on #1742: no value is made up for an option
/// that has no fixed default.
#[test]
fn options_without_a_default_stay_nil() {
    let html = render("html", "filters: [probe.lua]\n");
    assert_options(
        &html,
        &["cache=nil", "freeze=nil", "fig-asp=nil", "enabled=nil"],
    );
}

#[test]
fn filter_sees_the_defaults_of_the_format() {
    let html = render("revealjs", "filters: [probe.lua]\n");
    assert_options(
        &html,
        &["echo=false", "warning=false", "eval=true", "fig-width=10"],
    );
}

#[test]
fn author_values_win_over_the_defaults_of_the_format() {
    let html = render("revealjs", "execute:\n  echo: true\nfilters: [probe.lua]\n");
    assert_options(&html, &["echo=true", "warning=false"]);
}

#[test]
fn a_filter_after_quarto_sees_them_too() {
    let html = render("html", "filters: [quarto, probe.lua]\n");
    assert_options(&html, &["echo=true", "fig-height=5", "cache=nil"]);
}
