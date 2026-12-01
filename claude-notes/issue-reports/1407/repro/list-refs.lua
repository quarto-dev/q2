-- Minimal version of what quarto-gitlink's get_references pass does.
function Pandoc(doc)
  if pandoc.utils.references == nil then
    quarto.log.output("pandoc.utils.references is nil")
    return doc
  end
  for _, ref in ipairs(pandoc.utils.references(doc)) do
    quarto.log.output("ref: " .. ref.id .. " type=" .. tostring(ref.type)
      .. " title=" .. pandoc.utils.stringify(ref.title or ""))
  end
  return doc
end
