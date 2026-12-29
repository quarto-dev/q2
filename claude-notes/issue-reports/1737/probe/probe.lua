local function show(v)
  if type(v) ~= 'table' then return tostring(v) end
  local ks = {} for k in pairs(v) do ks[#ks+1]=k end table.sort(ks)
  local o = {} for _,k in ipairs(ks) do o[#o+1]=k..'='..show(v[k]) end
  return '{'..table.concat(o,'; ')..'}'
end
function Pandoc(doc)
  local b = quarto.brand
  local out = {}
  local function p(l, f, ...) local ok, v = pcall(f, ...) out[#out+1] = l..' => '..(ok and show(v) or 'ERR '..tostring(v)) end
  for _,m in ipairs{'light','dark'} do
    p(m..' has_mode', b.has_mode, m)
    for _,c in ipairs{'primary','secondary','tertiary','info','success','background','nope'} do
      p(m..' css '..c, b.get_color_css, m, c); p(m..' color '..c, b.get_color, m, c)
    end
    for _,t in ipairs{'base','headings','link','monospace','monospace-inline','monospace-block','nope'} do p(m..' typ '..t, b.get_typography, m, t) end
    for _,l in ipairs{'small','large','icon'} do p(m..' logo '..l, b.get_logo, m, l) end
  end
  p('bad mode', b.has_mode, 'x')
  local f = io.open('out-'..FORMAT..'.txt','w') f:write(table.concat(out,'\n')..'\n') f:close()
end
