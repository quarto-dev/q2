-- A host may leave the Lua shortcode pass (`pre-shortcodes-filter`) out of its
-- assembly. `process_shortcodes` is still called by the code folding and the
-- llms-txt filters, so it must build the pass when nothing has.
--
-- Run with `scripts/run-luaunit`.

local lu = require("luaunit")
-- lpegshortcode
package.path = "pandoc/datadir/?.lua;" .. package.path

-- Mocks for filter-runtime globals -------------------------------------------

_quarto = {
  ast = {
    add_handler = function() end,
    walk = function(content, filter) return content:walk(filter) end,
  },
  format = { isHtmlOutput = function() return true end,
             isMarkdownWithHtmlOutput = function() return false end },
}
quarto_global_state = {}
function handlerForShortcode() return nil end
function tappend(t, t2) for _, v in ipairs(t2) do table.insert(t, v) end end
function string_to_quarto_ast_inlines(text)
  return pandoc.utils.blocks_to_inlines(pandoc.read(text, "markdown").blocks)
end
function trim(s) return (s:gsub("^%s+", ""):gsub("%s+$", "")) end
function attribute(el, name, default) return el.attributes[name] or default end
function param(_, default) return default end

dofile("filters/customnodes/shortcodes.lua")
dofile("filters/quarto-post/foldcode.lua")

TestLazyShortcodes = {}

-- the path foldcode.lua takes when a code block has a folding summary
function TestLazyShortcodes:test_code_folding_runs_without_the_shortcode_entry()
  local block = pandoc.CodeBlock("x <- 1", pandoc.Attr("", { "cell-code" },
    { ["code-fold"] = "true", ["code-summary"] = "Show *code*" }))
  local div, folded = render_folded_block(block)
  lu.assertTrue(folded)
  lu.assertStrContains(pandoc.utils.stringify(div.content[1]), "Show code")
end

-- the path llms-conditional-content.lua takes, on blocks
function TestLazyShortcodes:test_process_shortcodes_builds_the_filter_itself()
  local blocks = pandoc.Blocks({ pandoc.Para({ pandoc.Str("a") }) })
  lu.assertEquals(process_shortcodes(blocks)[1].content[1].text, "a")
end

os.exit(lu.LuaUnit.run())
