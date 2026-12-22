//! The TeX-family [`FilterParamsContributor`] (plan 3.3): the keys Lua reads through `param()`
//! that `FilterParamsBuilder::build` does not copy from document metadata.

use quarto_pandoc_types::ConfigValue;
use serde_json::{Map, Value};

use super::params::FilterParamsContributor;

/// Carries the TeX-specific values to insert into the filter-params blob.
#[derive(Debug, Default, PartialEq)]
pub struct TexFilterParamsContributor {
    /// The engine name: `quarto.doc.pdf_engine()` reads it through `param()`
    /// (`init.lua`), and `font.lua` compares it with `lualatex`.
    pub pdf_engine: Option<String>,
    /// Only `margin` (Quarto 1's `extractColumnParams`, `filters.ts:414-440`): the other values
    /// are Pandoc's own.
    pub reference_location: Option<String>,
    pub citation_location: Option<String>,
    /// `text-highlighting`: true unless the resolved highlighting is `none` (`syntax-highlighting:`, then `highlight-style:`) (`layout.ts:37-38`); Lua
    /// reads it with `param('text-highlighting', false)`.
    pub text_highlighting: bool,
    /// `code-annotations` as written: a string (`none`, `hover`, ...) or `false`
    /// (`filters.ts:679`; `quarto-pre/code-annotation.lua` compares with `'none'` and `false`).
    pub code_annotations: Option<Value>,
    /// The derived citation method (`crate::cite_method`, Quarto 1's `citeMethod()`):
    /// `quarto.doc.cite_method()` reads it through `param()` (`init.lua`). `None` sends
    /// nothing; so does a `citeproc`/`cite-method` conflict, which the stages that consume the
    /// method report.
    pub cite_method: Option<String>,
    /// `number-sections` and `number-depth`, carried for `beamer` only (plan 7.2): Quarto 1's
    /// `sections.lua` prepends the section number to a beamer frame or block title when
    /// `param("number-sections")` is true (`numberSections()` is true for beamer and false for
    /// other LaTeX output, where Pandoc's `--number-sections` numbers the headings). The base
    /// blob pins both to inert defaults for the external-crossref profiles.
    pub section_numbering: Option<(bool, i64)>,
    /// Document-level `fig-pos` and `fig-env`, forwarded only when truthy (Quarto 1's
    /// `filters.ts:573-584`; `quarto-pre/figures.lua:5-23` copies them onto each float, and
    /// `fig-pos: false` sends nothing).
    pub fig_pos: Option<String>,
    pub fig_env: Option<String>,
}

impl TexFilterParamsContributor {
    /// Read the contributor's inputs from the document's merged metadata.
    pub fn from_meta(meta: &ConfigValue) -> Self {
        let text = |key: &str| meta.get(key).and_then(|v| v.as_plain_text());
        // A key is "truthy" as in JS: `false` and the empty string send nothing.
        let truthy = |key: &str| {
            let v = meta.get(key)?;
            if v.as_bool() == Some(false) {
                return None;
            }
            v.as_plain_text().filter(|s| !s.is_empty())
        };
        Self {
            fig_pos: truthy("fig-pos"),
            fig_env: truthy("fig-env"),
            pdf_engine: text("pdf-engine"),
            reference_location: text("reference-location").filter(|v| v == "margin"),
            citation_location: text("citation-location"),
            text_highlighting: !matches!(
                super::typst_highlight::highlight_choice(meta, false),
                super::typst_highlight::HighlightChoice::None
            ),
            cite_method: crate::cite_method::cite_method(meta, None)
                .ok()
                .flatten()
                .map(|m| m.as_str().to_string()),
            section_numbering: None,
            code_annotations: meta.get("code-annotations").and_then(|v| {
                v.as_bool()
                    .map(Value::Bool)
                    .or_else(|| v.as_plain_text().map(Value::String))
            }),
        }
    }
}

impl TexFilterParamsContributor {
    /// Also carry `number-sections` and `number-depth` (default 6) from `meta`: the `beamer`
    /// writer's section numbering is Lua's (see [`Self::section_numbering`]).
    pub fn with_section_numbering(mut self, meta: &ConfigValue) -> Self {
        let on = meta.get("number-sections").and_then(|v| v.as_bool()) == Some(true);
        let depth = meta
            .get("number-depth")
            .and_then(|v| v.as_int_lenient())
            .unwrap_or(6);
        self.section_numbering = Some((on, depth));
        self
    }
}

impl FilterParamsContributor for TexFilterParamsContributor {
    fn contribute(&self, blob: &mut Map<String, Value>) {
        if let Some(engine) = &self.pdf_engine {
            blob.insert("pdf-engine".to_string(), Value::String(engine.clone()));
        }
        if let Some(location) = &self.reference_location {
            blob.insert(
                "reference-location".to_string(),
                Value::String(location.clone()),
            );
        }
        if let Some(location) = &self.citation_location {
            blob.insert(
                "citation-location".to_string(),
                Value::String(location.clone()),
            );
        }
        blob.insert(
            "text-highlighting".to_string(),
            Value::Bool(self.text_highlighting),
        );
        if let Some((on, depth)) = self.section_numbering {
            blob.insert("number-sections".to_string(), Value::Bool(on));
            blob.insert("number-depth".to_string(), Value::from(depth));
        }
        if let Some(pos) = &self.fig_pos {
            blob.insert("fig-pos".to_string(), Value::String(pos.clone()));
        }
        if let Some(env) = &self.fig_env {
            blob.insert("fig-env".to_string(), Value::String(env.clone()));
        }
        if let Some(method) = &self.cite_method {
            blob.insert("cite-method".to_string(), Value::String(method.clone()));
        }
        if let Some(annotations) = &self.code_annotations {
            blob.insert("code-annotations".to_string(), annotations.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob_for(yaml: &str) -> Map<String, Value> {
        let parsed = quarto_yaml::parse(yaml).unwrap();
        let mut diagnostics = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
        let meta = pampa::pandoc::yaml_to_config_value(
            parsed,
            quarto_config::InterpretationContext::DocumentMetadata,
            &mut diagnostics,
        );
        let mut blob = Map::new();
        TexFilterParamsContributor::from_meta(&meta).contribute(&mut blob);
        blob
    }

    /// Plan 3.3: `text-highlighting` follows the one resolver, so `syntax-highlighting` wins
    /// over `highlight-style`, a `{light, dark}` pair is read, and only `none` turns it off.
    #[test]
    fn text_highlighting_follows_the_resolved_choice() {
        let on = |yaml: &str| blob_for(yaml)["text-highlighting"] == Value::Bool(true);
        assert!(on("title: T\n"));
        assert!(on("highlight-style: github\n"));
        assert!(on("syntax-highlighting: idiomatic\n"));
        assert!(!on("syntax-highlighting: none\n"));
        assert!(!on("highlight-style: none\n"));
        assert!(on("syntax-highlighting: github\nhighlight-style: none\n"));
        assert!(!on("syntax-highlighting: none\nhighlight-style: github\n"));
        assert!(!on("syntax-highlighting: {light: none, dark: none}\n"));
        assert!(on("syntax-highlighting: {light: github, dark: github}\n"));
    }

    /// Plan 7.2: only the beamer contributor carries the section numbering.
    #[test]
    fn section_numbering_reaches_the_blob_only_when_asked() {
        let meta = |yaml: &str| {
            let parsed = quarto_yaml::parse(yaml).unwrap();
            let mut d = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
            pampa::pandoc::yaml_to_config_value(
                parsed,
                quarto_config::InterpretationContext::DocumentMetadata,
                &mut d,
            )
        };
        let m = meta("number-sections: true\nnumber-depth: 2\n");
        let mut blob = Map::new();
        TexFilterParamsContributor::from_meta(&m).contribute(&mut blob);
        assert!(!blob.contains_key("number-sections"));
        TexFilterParamsContributor::from_meta(&m)
            .with_section_numbering(&m)
            .contribute(&mut blob);
        assert_eq!(blob["number-sections"], Value::Bool(true));
        assert_eq!(blob["number-depth"], Value::from(2));
        let m = meta("title: T\n");
        let mut blob = Map::new();
        TexFilterParamsContributor::from_meta(&m)
            .with_section_numbering(&m)
            .contribute(&mut blob);
        assert_eq!(blob["number-sections"], Value::Bool(false));
        assert_eq!(blob["number-depth"], Value::from(6));
    }

    #[test]
    fn pdf_engine_reaches_the_blob() {
        let blob = blob_for("pdf-engine: xelatex\n");
        assert_eq!(blob["pdf-engine"], Value::String("xelatex".into()));
        assert!(!blob_for("title: T\n").contains_key("pdf-engine"));
    }

    /// Plan 5.3: the blob carries the derived method (`citeMethod()`, `filters.ts` lines
    /// 813-850 at Quarto 1 99.9.9), not the key as written.
    #[test]
    fn cite_method_reaches_the_blob() {
        for method in ["natbib", "biblatex"] {
            let blob = blob_for(&format!("bibliography: r.bib\ncite-method: {method}\n"));
            assert_eq!(blob["cite-method"], Value::String(method.into()));
        }
        assert_eq!(
            blob_for("bibliography: r.bib\ncite-method: citeproc\n")["cite-method"],
            Value::String("citeproc".into())
        );
        assert!(!blob_for("title: T\n").contains_key("cite-method"));
    }

    /// Edge case 1 (plan 5.3): a bibliography and no `cite-method` gives `citeproc` (Q1);
    /// `citeproc: true` alone does too.
    #[test]
    fn a_bibliography_alone_gives_citeproc_in_the_blob() {
        assert_eq!(
            blob_for("bibliography: r.bib\n")["cite-method"],
            Value::String("citeproc".into())
        );
        assert_eq!(
            blob_for("citeproc: true\n")["cite-method"],
            Value::String("citeproc".into())
        );
        assert!(!blob_for("bibliography: r.bib\nciteproc: false\n").contains_key("cite-method"));
    }

    /// Edge case 2 (plan 5.3): `cite-method: natbib` with no bibliography gives none (Q1).
    #[test]
    fn natbib_without_a_bibliography_gives_no_method_in_the_blob() {
        assert!(!blob_for("cite-method: natbib\n").contains_key("cite-method"));
    }

    #[test]
    fn reference_location_is_carried_only_for_margin() {
        assert_eq!(
            blob_for("reference-location: margin\n")["reference-location"],
            Value::String("margin".into())
        );
        for value in ["block", "section", "document"] {
            assert!(
                !blob_for(&format!("reference-location: {value}\n"))
                    .contains_key("reference-location"),
                "{value}"
            );
        }
    }

    #[test]
    fn citation_location_and_code_annotations_reach_the_blob() {
        let blob = blob_for("citation-location: margin\ncode-annotations: none\n");
        assert_eq!(blob["citation-location"], Value::String("margin".into()));
        assert_eq!(blob["code-annotations"], Value::String("none".into()));
        let blob = blob_for("code-annotations: false\n");
        assert_eq!(blob["code-annotations"], Value::Bool(false));
        let blob = blob_for("title: T\n");
        assert!(!blob.contains_key("citation-location"));
        assert!(!blob.contains_key("code-annotations"));
    }

    #[test]
    fn text_highlighting_is_true_unless_the_style_is_none() {
        assert_eq!(
            blob_for("title: T\n")["text-highlighting"],
            Value::Bool(true)
        );
        assert_eq!(
            blob_for("highlight-style: github\n")["text-highlighting"],
            Value::Bool(true)
        );
        assert_eq!(
            blob_for("highlight-style: none\n")["text-highlighting"],
            Value::Bool(false)
        );
    }

    #[test]
    fn fig_pos_and_fig_env_reach_the_blob_only_when_truthy() {
        let blob = blob_for("fig-pos: htb\nfig-env: figure*\n");
        assert_eq!(blob["fig-pos"], Value::String("htb".into()));
        assert_eq!(blob["fig-env"], Value::String("figure*".into()));
        let blob = blob_for("fig-pos: false\n");
        assert!(!blob.contains_key("fig-pos"));
        assert!(!blob.contains_key("fig-env"));
        assert!(!blob_for("title: T\n").contains_key("fig-pos"));
    }
}
