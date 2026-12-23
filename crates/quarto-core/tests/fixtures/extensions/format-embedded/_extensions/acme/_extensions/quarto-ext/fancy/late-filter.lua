function Pandoc(doc)
  doc.blocks:insert(pandoc.Para({pandoc.Str("LATE-FILTER-RAN")}))
  return doc
end
