local function W(s) io.stderr:write(s); local fh=io.open("/private/tmp/claude-502/s/119755859786/scratchpad/a2/t/out.txt","a"); fh:write(s); fh:close() end
local stage = os.getenv("STAGE") or "?"
local function dump(float, label)
  local function f(k) local v = float[k]; if v == nil then return "nil" end
    if type(v)=="table" or type(v)=="userdata" then
      local ok,s = pcall(function() return pandoc.utils.stringify(v) end)
      if k=="order" then return string.format("{section=%s, order=%s}", tostring(v.section and #v.section or v.section), tostring(v.order)) end
      return "<"..type(v)..":"..(ok and s or "?")..">" end
    return tostring(v) end
  W(string.format("[%s] %s id=%s t=%s parent_id=%s order=%s has_subfloats=%s is_subfloat=%s subfloat=%s type=%s\n  caption_long=%s caption_short=%s classes=%s attr=%s\n",
    stage, label, f("identifier"), f("t"), f("parent_id"), f("order"), f("has_subfloats"), f("is_subfloat"), f("subfloat"), f("type"), f("caption_long"), f("caption_short"), f("classes"), f("attr")))
end
return {
  { FloatRefTarget = function(fl) dump(fl, "FloatRefTarget") end },
  { Div = function(d) if d.identifier ~= "" then W(string.format("[%s] Div id=%s classes=%s custom=%s\n", stage, d.identifier, table.concat(d.classes,","), tostring(d.attributes.__quarto_custom_type))) end end },
}
