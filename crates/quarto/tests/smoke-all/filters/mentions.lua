-- A quarto-gitlink-shaped filter (issue #1407): a citation whose id is
-- not one of the document's references becomes a link to a profile.
local reference_ids = {}

return {
  {
    Pandoc = function(doc)
      for _, ref in ipairs(pandoc.utils.references(doc)) do
        reference_ids[ref.id] = true
      end
    end,
  },
  {
    Cite = function(cite)
      local id = cite.citations[1].id
      if #cite.citations == 1 and not reference_ids[id] then
        return pandoc.Link("@" .. id, "https://example.org/" .. id, "", { class = "mention" })
      end
    end,
  },
}
