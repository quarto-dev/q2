function Pandoc(doc)
  doc.blocks:insert(pandoc.Para({pandoc.Str("EARLY-FILTER-RAN")}))
  return doc
end
