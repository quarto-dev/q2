//! Rust pre-empts some shapes the Quarto 1 filters handle, so the corpus
//! reaches those filters only through synthetic recordings (QPR plan 4b,
//! "Fixture classes"). These tests keep the shapes pre-empted: if one reaches
//! the pandoc input, the filter entry it names is no longer dead for q2.

use std::path::Path;
use std::sync::Arc;

use quarto_core::format::Format;
use quarto_core::pandoc_request::{PandocRequest, PrepareOptions, constants};
use quarto_core::pipeline::{build_pandoc_pipeline_stages, run_pipeline};
use quarto_core::project::{DocumentInfo, ProjectContext};
use quarto_core::render::{BinaryDependencies, RenderContext};
use quarto_core::stage::stages::PandocPrepareStage;
use serde_json::Value;

/// The pandoc input JSON and the diagnostic codes of preparing `qmd` for docx.
fn prepared_input(qmd: &[u8]) -> (Value, Vec<String>) {
    let project_dir = Path::new("/nonexistent/proj");
    let input = project_dir.join("doc.qmd");
    let project = ProjectContext {
        dir: project_dir.to_path_buf(),
        is_single_file: true,
        files: vec![DocumentInfo::from_path(&input)],
        output_dir: project_dir.to_path_buf(),
        ..Default::default()
    };
    let format = Format::resolve("docx", &quarto_core::early::EarlySettings::default()).unwrap();
    let doc = DocumentInfo::from_path(&input)
        .with_output(project_dir.join(format!("doc.{}", format.output_extension)));
    let binaries = BinaryDependencies::new();
    let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
    ctx.prepare_options = Some(PrepareOptions {
        temp_root: constants().share_root.clone().into(),
        source_date_epoch: Some(1_700_000_000),
        collect_resources: false,
        typst_available_fonts: None,
        post: quarto_core::pandoc_request::RequestPost::None,
    });
    let mut stages = build_pandoc_pipeline_stages(format.identifier);
    stages.pop();
    stages.push(Box::new(PandocPrepareStage::new()));
    let runtime = Arc::new(quarto_system_runtime::NativeRuntime::new());
    let source_name = input.to_string_lossy();
    let (_, diagnostics) =
        pollster::block_on(run_pipeline(qmd, &source_name, &mut ctx, runtime, stages))
            .expect("pipeline runs");
    let request: PandocRequest = ctx.pandoc_request.take().expect("a request");
    let file = request
        .files
        .iter()
        .find(|f| f.path.ends_with("pandoc-input.json"))
        .expect("the input JSON");
    let json = serde_json::from_slice(&file.bytes).unwrap();
    let codes = diagnostics.iter().filter_map(|d| d.code.clone()).collect();
    (json, codes)
}

/// Every `{"t": ..., "c": ...}` node below `value`.
fn nodes<'a>(value: &'a Value, out: &mut Vec<(&'a str, &'a Value)>) {
    match value {
        Value::Object(map) => {
            if let Some(tag) = map.get("t").and_then(Value::as_str) {
                out.push((tag, map.get("c").unwrap_or(&Value::Null)));
            }
            map.values().for_each(|v| nodes(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| nodes(v, out)),
        _ => {}
    }
}

/// The `(id, classes)` of a `Div`, `Span` or `CodeBlock`.
fn attr(content: &Value) -> (String, Vec<String>) {
    let attr = &content[0];
    let id = attr[0].as_str().unwrap_or("").to_string();
    let classes = attr[1]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str().map(str::to_string))
        .collect();
    (id, classes)
}

const DOC: &[u8] = br#"---
title: Shapes
---

{{< meta title >}}

{{< contents nowhere >}}

::: {.content-hidden when-format="docx"}
Hidden div.
:::

::: {.content-visible when-format="docx"}
Visible div.
:::

A [hidden span]{.content-hidden when-format="docx"} and a [shown one]{.content-visible when-format="docx"}.

```{.python .content-visible when-format="docx"}
x = 1
```

::: {#thm-a}
A theorem.
:::

::: {#lem-b}
A lemma.
:::

::: {#cor-c}
A corollary.
:::

::: {#prp-d}
A proposition.
:::

::: {#cnj-e}
A conjecture.
:::

::: {#def-f}
A definition.
:::

::: {#exm-g}
An example.
:::

::: {#exr-h}
An exercise.
:::
"#;

#[test]
fn a_contents_shortcode_warns_and_leaves_no_quarto_internal_raw() {
    let (json, codes) = prepared_input(DOC);
    assert!(codes.iter().any(|c| c == "Q-16-3"), "{codes:?}");
    let mut all = Vec::new();
    nodes(&json["blocks"], &mut all);
    let internal: Vec<_> = all
        .iter()
        .filter(|(t, c)| *t == "RawInline" && c[0] == "quarto-internal")
        .collect();
    assert!(internal.is_empty(), "{internal:?}");
}

#[test]
fn no_conditional_theorem_or_shortcode_shape_reaches_pandoc() {
    let (json, _) = prepared_input(DOC);
    let mut all = Vec::new();
    nodes(&json["blocks"], &mut all);
    const THEOREM_PREFIXES: &[&str] = &[
        "thm-", "lem-", "cor-", "prp-", "cnj-", "def-", "exm-", "exr-",
    ];
    let mut survivors = Vec::new();
    for (tag, content) in all {
        match tag {
            "Div" | "Span" | "CodeBlock" => {
                let (id, classes) = attr(content);
                if classes
                    .iter()
                    .any(|c| c == "content-hidden" || c == "content-visible")
                {
                    survivors.push(format!("{tag} .{classes:?}"));
                }
                // A theorem reaches the filters as a custom node, which is
                // what `crossref-preprocessTheorems` never sees as a Div.
                if tag == "Div"
                    && THEOREM_PREFIXES.iter().any(|p| id.starts_with(p))
                    && !classes.iter().any(|c| c == "__quarto_custom_node")
                {
                    survivors.push(format!("Div #{id}"));
                }
                if tag == "Span" && classes.iter().any(|c| c == "quarto-shortcode__") {
                    survivors.push(format!("Span {classes:?}"));
                }
            }
            "Str" if content.as_str().is_some_and(|s| s.contains("{{<")) => {
                survivors.push(format!("Str {content}"));
            }
            _ => {}
        }
    }
    assert!(survivors.is_empty(), "{survivors:?}");
}
