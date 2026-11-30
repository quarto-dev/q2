function Pandoc(doc)
  for _, ref in ipairs(pandoc.utils.references(doc)) do io.stderr:write("ref: " .. ref.id .. "\n") end
end
