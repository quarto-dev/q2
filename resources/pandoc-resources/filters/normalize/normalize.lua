-- normalize.lua
-- Copyright (C) 2020-2023 Posit Software, PBC

-- required version
PANDOC_VERSION:must_be_at_least '2.13'

-- global state
authorsState = {}

-- [import]
function import(script)
  local path = PANDOC_SCRIPT_FILE:match("(.*[/\\])")
  dofile(path .. script)
end

-- [/import]

-- imported elements
local authors = require 'modules/authors'
local license = require 'modules/license'
local shortcode_ast = require 'modules/astshortcode'

-- Convert block-level metadata to inline for fields rendered inside <p> tags.
-- Multi-line YAML values produce MetaBlocks (Para), which nest <p> in <p> — invalid HTML5.
local function ensureMetaInlines(meta, field)
  local val = meta[field]
  if val ~= nil and quarto.utils.type(val) == "Blocks" then
    meta[field] = quarto.utils.as_inlines(val)
  end
end

-- The steps of the `normalize` entry, in order. Each step is
-- `function(normalized, meta)`, where `meta` is the metadata as it arrived.
function normalize_steps()
  local function step(name, fn)
    return { name = name, make = function() return fn end }
  end
  return {
    -- normalizes the author/affiliation metadata
    step("authors", function(normalized, meta)
      return authors.processAuthorMeta(meta) or meta
    end),
    -- normalizes the citation metadata
    step("citation", function(normalized)
      return processCitationMeta(normalized)
    end),
    -- normalizes the license metadata
    step("license", function(normalized)
      return license.processLicenseMeta(normalized)
    end),
    -- Convert block-level metadata to inline for fields rendered in <p> tags
    step("subtitle-inlines", function(normalized)
      ensureMetaInlines(normalized, "subtitle")
      return normalized
    end),
    -- for JATs, forward keywords or categories to tags
    step("jats-tags", function(normalized, meta)
      if _quarto.format.isJatsOutput() then
        if normalized.tags == nil then
          if normalized.keywords ~= nil then
            normalized.tags = normalized.keywords
          elseif meta.categories ~= nil then
            normalized.tags = normalized.categories
          end
        end
      end
      return normalized
    end),
    -- parses the shortcodes that might be in the metadata
    -- since they're not visible in the text that is available
    -- to qmd-reader.lua
    step("shortcodes", function(normalized)
      return shortcode_ast.parse(normalized)
    end),
  }
end

-- `steps` is a list of step functions; the default is every step.
function normalize_filter(steps)
  if steps == nil then
    steps = {}
    for _, step in ipairs(normalize_steps()) do
      table.insert(steps, step.make())
    end
  end
  return {
    Meta = function(meta)
      local normalized = meta
      for _, step in ipairs(steps) do
        normalized = step(normalized, meta)
      end
      return normalized
    end
  }
end

-- Runs `filter` only when the document asks for normalization.
function normalize_when_active(filter)
  return filterIf(
    function()
      if quarto_global_state.active_filters == nil then
        return false
      end
      return quarto_global_state.active_filters.normalization
    end,
    filter)
end
