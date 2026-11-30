-- post-quarto: replace the knuth84 Cite (a known key) with a marker,
-- to observe (in the written output) whether the filter ran.
function Cite(c)
  if c.citations[1].id == "knuth84" then return pandoc.Str("POSTQUARTO-RAN") end
end
