function Pandoc(doc)
  for _, ref in ipairs(pandoc.utils.references(doc)) do
    if ref.id == "knuth84" then
      for k, v in pairs(ref) do io.stderr:write(k .. " : " .. pandoc.utils.type(v) .. " = " .. (type(v)=="string" and v or pandoc.utils.stringify(v)) .. "\n") end
      io.stderr:write("author[1] type " .. pandoc.utils.type(ref.author[1]) .. " family=" .. pandoc.utils.type(ref.author[1].family) .. "\n")
      io.stderr:write("issued type " .. pandoc.utils.type(ref.issued) .. "\n")
    end
  end
end
