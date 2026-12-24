-- Unit tests for the Meta handler of filters/quarto-post/typst-brand-yaml.lua.
--
-- Run with: scripts/run-luaunit --only typst-brand-yaml

-- Mocks for filter-runtime globals -------------------------------------------

function param(_name, default) return default end

_quarto = {
  format = { isTypstOutput = function() return true end },
  modules = {
    brand = {
      get_color = function() return nil end,
      get_typography = function() return nil end,
    },
  },
  utils = { table = { sortedPairs = pairs } },
}

local lu = require('luaunit')
dofile('filters/quarto-post/typst-brand-yaml.lua')

local function run_meta(brand)
  for _, filter in ipairs({ render_typst_brand_yaml() }) do
    if filter.Meta then
      local meta = { brand = brand }
      filter.Meta(meta)
      return meta.brand
    end
  end
  error("no Meta handler")
end

-- Tests ----------------------------------------------------------------------

-- A host can hand over `brand: _brand.yml` as a plain string (MetaString)
-- instead of Inlines; either way it is replaced by a table to fill in.
TestBrandValue = {}

function TestBrandValue:testPlainStringBecomesATable()
  lu.assertEquals(pandoc.utils.type(run_meta("_brand.yml")), "table")
end

function TestBrandValue:testInlinesBecomeATable()
  lu.assertEquals(pandoc.utils.type(run_meta(pandoc.Inlines({ pandoc.Str("_brand.yml") }))), "table")
end

function TestBrandValue:testAbsentBecomesATable()
  lu.assertEquals(pandoc.utils.type(run_meta(nil)), "table")
end

function TestBrandValue:testBooleanIsStillRejected()
  lu.assertError(run_meta, true)
end

os.exit(lu.LuaUnit.run())
