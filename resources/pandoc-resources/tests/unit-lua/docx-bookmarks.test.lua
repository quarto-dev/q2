-- Unit tests for filters/modules/docxbookmarks.lua.
--
-- Run with `scripts/run-luaunit`.

local lu = require('luaunit')

local VAULT = "quarto-vault-uuid"
_quarto = { ast = { vault = { _uuid = VAULT } } }

local bookmarks = dofile("filters/modules/docxbookmarks.lua")

-- a document of one span per id, then one link to each, and the targets after
local function renamed(ids)
  local spans, links = pandoc.List({}), pandoc.List({})
  for _, id in ipairs(ids) do
    spans:insert(pandoc.Span("s", pandoc.Attr(id)))
    links:insert(pandoc.Link("l", "#" .. id))
  end
  local doc = bookmarks(pandoc.Pandoc({ pandoc.Para(spans), pandoc.Para(links) }))
  local out, targets = {}, {}
  for _, el in ipairs(doc.blocks[1].content) do table.insert(out, el.identifier) end
  for _, el in ipairs(doc.blocks[2].content) do table.insert(targets, el.target:sub(2)) end
  return out, targets
end

TestDocxBookmarks = {}

function TestDocxBookmarks:test_ids_and_their_links_become_readable()
  local ids, targets = renamed({ "fig-plot", "sec:a.b" })
  lu.assertEquals(ids, { "fig_plot", "sec_a_b" })
  lu.assertEquals(targets, ids)
end

function TestDocxBookmarks:test_colliding_names_keep_their_ids_without_case()
  local ids, targets = renamed({ "one-two", "one_two", "x-Case", "x-case", "other-id" })
  lu.assertEquals(ids, { "one-two", "one_two", "x-Case", "x-case", "other_id" })
  lu.assertEquals(targets, ids)
end

function TestDocxBookmarks:test_a_name_over_words_limit_keeps_its_id()
  local fits, long = "x-" .. string.rep("a", 37), "y-" .. string.rep("a", 38)
  lu.assertEquals(renamed({ fits, long }), { "x_" .. string.rep("a", 37), long })
end

function TestDocxBookmarks:test_the_vault_div_and_unknown_targets_are_left_alone()
  local doc = bookmarks(pandoc.Pandoc({
    pandoc.Div({}, pandoc.Attr(VAULT)),
    pandoc.Para({ pandoc.Link("l", "#not-here") }),
  }))
  lu.assertEquals(doc.blocks[1].identifier, VAULT)
  lu.assertEquals(doc.blocks[2].content[1].target, "#not-here")
end

function TestDocxBookmarks:test_links_in_metadata_follow()
  local doc = pandoc.Pandoc({ pandoc.Header(1, "H", pandoc.Attr("sec-intro")) },
    { abstract = pandoc.MetaInlines({ pandoc.Link("l", "#sec-intro") }) })
  lu.assertEquals(bookmarks(doc).meta.abstract[1].target, "#sec_intro")
end

os.exit(lu.LuaUnit.run())
