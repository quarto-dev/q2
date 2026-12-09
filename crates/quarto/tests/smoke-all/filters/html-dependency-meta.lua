-- Registers a dependency with a `meta` table (issue #1506). Each entry
-- should be written as a <meta name content> tag in <head>.
function Pandoc(doc)
  quarto.doc.add_html_dependency({
    name = "demo",
    version = "1.0.0",
    scripts = { "html-dependency-meta.js" },
    meta = { ["demo:base-dir"] = "assets" },
  })
  return doc
end
