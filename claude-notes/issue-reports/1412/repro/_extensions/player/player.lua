function Pandoc(doc)
  quarto.doc.add_html_dependency({
    name = "player",
    version = "1.0.0",
    stylesheets = { "player.css" },
    resources = { "notes.txt" },
  })
  return doc
end
