function Pandoc(doc)
  quarto.log.output("meta.references present: " .. tostring(doc.meta.references ~= nil))
  return doc
end
