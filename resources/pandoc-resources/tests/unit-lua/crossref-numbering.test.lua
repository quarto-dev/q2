-- The `crossref_numbering` mode, as the shared renderers read it: whether
-- numbers are presented (`crossref_present`), and whether these filters assign
-- them (`assign_crossref_numbers`).
--
-- Run with `scripts/run-luaunit`.

local lu = require("luaunit")

local params = {}
function param(name, default)
  if params[name] == nil then return default end
  return params[name]
end

_quarto = {}
_quarto.host = dofile("filters/modules/host.lua")
local numbering = dofile("filters/modules/crossref_numbering.lua")

TestCrossrefNumbering = {}

function TestCrossrefNumbering:setUp()
  params = {}
  _quarto.host.configure({}, {})
end

-- quarto-cli sets no mode, so both predicates equal its `enable-crossref` check
function TestCrossrefNumbering:test_without_a_mode_both_follow_enable_crossref()
  for _, case in ipairs({ { nil, true }, { true, true }, { false, false } }) do
    params["enable-crossref"] = case[1]
    lu.assertEquals(numbering.crossref_present(), case[2])
    lu.assertEquals(numbering.assign_crossref_numbers(), case[2])
  end
end

-- a host's mode decides, whatever `enable-crossref` says
function TestCrossrefNumbering:test_truth_table_of_a_set_mode()
  local expected = {
    off = { present = false, assign = false },
    external = { present = true, assign = false },
    internal = { present = true, assign = true },
  }
  for mode, want in pairs(expected) do
    for _, enable in ipairs({ "unset", true, false }) do
      params["enable-crossref"] = nil
      if enable ~= "unset" then params["enable-crossref"] = enable end
      _quarto.host.configure({ crossref_numbering = mode }, {})
      local at = mode .. ", enable-crossref " .. tostring(enable)
      lu.assertEquals(numbering.crossref_present(), want.present, at)
      lu.assertEquals(numbering.assign_crossref_numbers(), want.assign, at)
    end
  end
end

os.exit(lu.LuaUnit.run())
