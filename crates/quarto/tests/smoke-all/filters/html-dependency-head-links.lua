-- Registers a dependency with `links` and `head` (issue #1744). Each link
-- should be written as a <link> tag in <head>, and `head` as is.
function Pandoc(doc)
  quarto.doc.add_html_dependency({
    name = "demo",
    version = "1.0.0",
    links = { { rel = "alternate", href = "feed.xml", type = "application/rss+xml" } },
    head = '<script>window.demoOption = "on";</script>',
  })
  return doc
end
