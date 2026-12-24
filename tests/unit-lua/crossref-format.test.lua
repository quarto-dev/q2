-- Unit tests for filters/crossref/format.lua and filters/modules/callouts.lua.
--
-- Run with: scripts/run-luaunit --only crossref-format

-- Mocks for filter-runtime globals -------------------------------------------

local options = {}
function crossrefOption(name, default)
  if options[name] ~= nil then return options[name] end
  return default
end
function param(_name, default) return default end
function stringToInlines(s) return pandoc.Inlines({ pandoc.Str(s) }) end
local warnings = {}
function warn(msg) table.insert(warnings, msg) end
function fail(msg) error(msg) end
function nbspString() return pandoc.Str("\u{a0}") end
function tappend(t, values) for _, v in ipairs(values) do table.insert(t, v) end end
function tprepend(t, values) for i = #values, 1, -1 do table.insert(t, 1, values[i]) end end

function split(s, sep)
  local t = {}
  for p in s:gmatch("[^" .. sep .. "]+") do table.insert(t, p) end
  return t
end

crossref = { categories = { by_ref_type = {} }, maxHeading = 1 }
_quarto = {
  modules = { crossref_numbering = { crossref_present = function() return true end } },
}

local lu = require('luaunit')
dofile('filters/crossref/format.lua')

-- the section formatting itself is not under test
function sectionNumber(section, _maxLevel, prefix)
  return (prefix or tostring(section[1]))
end

-- Tests ----------------------------------------------------------------------

-- An appendix section reference before any appendix heading has been seen
-- has no `startAppendix` to count from.
TestAppendixGuard = {}

function TestAppendixGuard:setUp()
  options = {}
  crossref.startAppendix = nil
end

function TestAppendixGuard:testSectionReferenceWithoutStartAppendix()
  local result = refNumberOption("sec", { appendix = true, order = { section = { 2 } } })
  lu.assertEquals(pandoc.utils.stringify(result), "2")
end

function TestAppendixGuard:testSectionReferenceWithStartAppendixIsLettered()
  crossref.startAppendix = 2
  local result = refNumberOption("sec", { appendix = true, order = { section = { 3 } } })
  lu.assertEquals(pandoc.utils.stringify(result), "B")
end

-- A callout that reached title decoration without an `order`.
TestCalloutOrderGuard = {}

function TestCalloutOrderGuard:testMissingOrderAddsNoPrefix()
  warnings = {}
  function ensure_custom(node) return node end
  function refType(id) return id:match("^(%a+)-") end
  function is_valid_ref_type(_) return true end
  crossref.categories.by_ref_type.nte = { name = "Note", ref_type = "nte" }
  local callouts = require('modules/callouts')
  local callout = {
    type = "note",
    attr = { identifier = "nte-a" },
    title = pandoc.Plain({ pandoc.Str("Title") }),
  }
  local result = callouts.decorate_callout_title_with_crossref(callout)
  lu.assertEquals(pandoc.utils.stringify(result.title), "Title")
  lu.assertEquals(#warnings, 1)
end

-- A host that numbers a merged book itself sends the chapter component in
-- `order.chapter`; without it the Lua counters and options decide, as before.
TestChapterComponent = {}

local function number(order)
  return pandoc.utils.stringify(formatNumberOption("fig", order))
end

function TestChapterComponent:setUp()
  options = {}
  crossref.startAppendix = nil
  crossref.maxHeading = 1
end

function TestChapterComponent:testUnsetWithoutChaptersIsTheBareNumber()
  lu.assertEquals(number({ order = 3, section = { 9 } }), "3")
end

function TestChapterComponent:testUnsetWithChaptersTakesTheSection()
  options.chapters = true
  lu.assertEquals(number({ order = 3, section = { 9 } }), "9.3")
end

function TestChapterComponent:testChapterReplacesTheSection()
  lu.assertEquals(number({ order = 3, section = { 9 }, chapter = "2" }), "2.3")
  options.chapters = true
  lu.assertEquals(number({ order = 1, section = { 9 }, chapter = "A" }), "A.1")
end

function TestChapterComponent:testChapterPrefixesALetterStyle()
  options["fig-labels"] = stringToInlines("alpha a")
  lu.assertEquals(number({ order = 2, section = { 9 }, chapter = "3" }), "3.b")
end

os.exit(lu.LuaUnit.run())
