//! `quarto.brand` in Lua filters and shortcodes, per format and per position
//! relative to `quarto` (GH #1737). `claude-notes/issue-reports/1737/probe`
//! holds the same calls recorded under Quarto 1.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

const BRAND: &str = r##"
color:
  palette:
    brick: "#b22222"
    hue: "hsl(120deg 50% 50%)"
  primary: brick
  success: hue
  info: red
  background: {light: "#fff", dark: "#111"}
typography:
  base: {family: Open Sans, size: 16px, line-height: 1.5}
  headings: {family: Rubik, color: primary, weight: 600}
  link: {color: "#0066cc", decoration: underline}
  monospace: {family: Fira Code, size: 0.9rem}
logo:
  images: {icon: {path: icon.png, alt: Icon}}
  small: icon
"##;

/// Writes one `label=value` line per call to OUT.
const PROBE: &str = r#"
local function show(v)
  if type(v) ~= 'table' then return tostring(v) end
  local keys = {}
  for k in pairs(v) do keys[#keys + 1] = k end
  table.sort(keys)
  local out = {}
  for _, k in ipairs(keys) do out[#out + 1] = k .. ':' .. show(v[k]) end
  return table.concat(out, ',')
end
local function probe()
  local b = quarto.brand
  local f = assert(io.open([[OUT]], 'w'))
  local function line(label, v) f:write(label, '=', show(v), '\n') end
  for _, mode in ipairs { 'light', 'dark' } do
    line(mode, b.has_mode(mode))
    for _, c in ipairs { 'primary', 'success', 'info', 'background', 'nope' } do
      line(mode .. '.css.' .. c, b.get_color_css(mode, c))
      line(mode .. '.color.' .. c, b.get_color(mode, c))
    end
    for _, t in ipairs { 'base', 'headings', 'link', 'monospace-block' } do
      line(mode .. '.typography.' .. t, b.get_typography(mode, t))
    end
    line(mode .. '.logo.small', b.get_logo(mode, 'small'))
    line(mode .. '.logo.icon', b.get_logo(mode, 'icon'))
  end
  f:close()
end
"#;

struct Project {
    _temp: TempDir,
    dir: PathBuf,
}

impl Project {
    fn new() -> Self {
        let temp = TempDir::new().unwrap();
        let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
        let project = Self { _temp: temp, dir };
        let probe = PROBE.replace("OUT", &project.dir.join("probe.txt").to_string_lossy());
        project.write("_brand.yml", BRAND);
        project.write("icon.png", "");
        project.write(
            "filter.lua",
            &format!("{probe}\nfunction Pandoc(doc) probe() end\n"),
        );
        project.write(
            "shortcode.lua",
            &format!("{probe}\nreturn {{ probe = function() probe() return 'x' end }}\n"),
        );
        project
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.dir.join(name), text).unwrap();
    }

    fn try_render(&self, front: &str, body: &str, format: &str) -> Result<(), String> {
        let input = self.dir.join("doc.qmd");
        std::fs::write(&input, format!("---\n{front}---\n\n{body}\n")).unwrap();
        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        render_document_to_file(
            &input,
            format,
            &RenderToFileOptions::default(),
            None,
            runtime,
            None,
            None,
            None,
        )
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
    }

    /// Renders and returns what the probe saw.
    fn probe(&self, front: &str, body: &str, format: &str) -> BTreeMap<String, String> {
        self.try_render(front, body, format)
            .unwrap_or_else(|e| panic!("render failed: {e}"));
        parse_probe(&self.dir.join("probe.txt"))
    }
}

fn parse_probe(path: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(path)
        .expect("the probe ran")
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn check(seen: &BTreeMap<String, String>, expected: &[(&str, &str)]) {
    for (label, value) in expected {
        assert_eq!(
            seen.get(*label).map(String::as_str),
            Some(*value),
            "{label}"
        );
    }
}

/// CSS throughout: nothing in Typst syntax, unlike Quarto 1.
const CSS_VALUES: &[(&str, &str)] = &[
    ("light", "true"),
    ("dark", "true"),
    ("light.css.primary", "#b22222"),
    ("light.color.primary", "#b22222"),
    ("light.color.success", "hsl(120deg 50% 50%)"),
    ("light.color.info", "red"),
    ("light.color.background", "#fff"),
    ("dark.color.background", "#111"),
    ("light.css.nope", "nil"),
    ("light.color.nope", "nil"),
    (
        "light.typography.base",
        "family:Open Sans,line-height:1.5,size:16px",
    ),
    (
        "light.typography.headings",
        "color:#b22222,family:Rubik,weight:600",
    ),
    (
        "light.typography.link",
        "color:#0066cc,decoration:underline",
    ),
    (
        "light.typography.monospace-block",
        "family:Fira Code,size:0.9rem",
    ),
    ("light.logo.small", "alt:Icon,path:icon.png"),
    ("light.logo.icon", "alt:Icon,path:icon.png"),
];

#[test]
fn an_html_filter_sees_css_values() {
    let p = Project::new();
    check(
        &p.probe("brand: _brand.yml\nfilters: [filter.lua]\n", "Hi.", "html"),
        CSS_VALUES,
    );
}

#[test]
fn a_shortcode_sees_the_same_values() {
    let p = Project::new();
    check(
        &p.probe(
            "brand: _brand.yml\nshortcodes: [shortcode.lua]\n",
            "{{< probe >}}",
            "html",
        ),
        CSS_VALUES,
    );
}

#[test]
fn an_lmd_cell_sees_the_brand() {
    let p = Project::new();
    p.try_render(
        "brand: _brand.yml\n",
        "Color: `{lmd} quarto.brand.get_color('light', 'primary')`",
        "html",
    )
    .unwrap();
    let html = std::fs::read_to_string(p.dir.join("doc.html")).unwrap();
    assert!(html.contains("Color: #b22222"), "{html}");
}

#[test]
fn a_typst_filter_before_quarto_sees_typst_values() {
    let p = Project::new();
    // The compile fails after the filter ran: Quarto 1's Typst brand code,
    // which writes the document's own colors, does not support `hsl()`.
    let _ = p.try_render("brand: _brand.yml\nfilters: [filter.lua]\n", "Hi.", "typst");
    check(
        &parse_probe(&p.dir.join("probe.txt")),
        &[
            ("light.css.success", "hsl(120deg 50% 50%)"),
            ("light.color.primary", "rgb(\"#b22222\")"),
            ("light.color.success", "rgb(\"#40bf40\")"),
            ("light.color.info", "rgb(\"#ff0000\")"),
            (
                "light.typography.base",
                "family:Open Sans,line-height:1.5,size:12pt",
            ),
            (
                "light.typography.headings",
                "color:rgb(\"#b22222\"),family:Rubik,weight:600",
            ),
            (
                "light.typography.link",
                "color:rgb(\"#0066cc\"),decoration:underline",
            ),
            (
                "light.typography.monospace-block",
                "family:Fira Code,size:10.8pt",
            ),
        ],
    );
}

/// Inside Pandoc the functions are Quarto 1's own, over the `brand` param.
#[test]
fn filters_after_quarto_see_the_brand_in_docx_and_latex() {
    for format in ["docx", "latex"] {
        let p = Project::new();
        check(
            &p.probe(
                "brand: _brand.yml\nfilters: [quarto, filter.lua]\n",
                "Hi.",
                format,
            ),
            &[
                ("light", "true"),
                ("dark", "true"),
                ("light.css.primary", "#b22222"),
                ("light.color.primary", "#b22222"),
                ("dark.color.background", "#111"),
                ("light.logo.small", "alt:Icon,path:icon.png"),
            ],
        );
    }
}

#[test]
fn without_a_brand_the_functions_return_nothing() {
    let p = Project::new();
    let seen = p.probe("filters: [filter.lua]\n", "Hi.", "html");
    for (label, value) in &seen {
        let expected = if label == "light" || label == "dark" {
            "false"
        } else {
            "nil"
        };
        assert_eq!(value, expected, "{label}");
    }
}

/// The brand file's own problem is reported, not a script failing on nil.
#[test]
fn a_brand_that_does_not_load_is_the_reported_error() {
    for (filters, format) in [("[filter.lua]", "html"), ("[quarto, filter.lua]", "docx")] {
        let p = Project::new();
        let err = p
            .try_render(
                &format!("brand: missing.yml\nfilters: {filters}\n"),
                "Hi.",
                format,
            )
            .unwrap_err();
        assert!(err.contains("missing.yml"), "{format}: {err}");
        assert!(!p.dir.join("probe.txt").exists(), "{format}: Lua ran");
    }
}
