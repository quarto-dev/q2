-- Logs which Cite ids reach a filter at this position.
function Cite(c)
  for _, cit in ipairs(c.citations) do quarto.log.output("Cite seen: " .. cit.id) end
end
