-- A quarto-gitlink-shaped post-quarto filter (bd-3ln6nhld): a citation
-- whose only id starts with `user-` becomes a link, the way gitlink turns
-- `@user` mentions into profile links.
function Cite(cite)
  local id = cite.citations[1].id
  if #cite.citations == 1 and id:match("^user%-") then
    return pandoc.Link("@" .. id, "https://example.org/" .. id)
  end
end
