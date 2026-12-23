-- docx-bookmarks.lua
-- Copyright (C) 2026 Posit Software, PBC
--
-- QUARTO2-PATCH (GH #1649): readable bookmark names in docx output.
--
-- Pandoc's docx writer (`toBookmarkName`, since 3.12) names a bookmark `_`
-- plus the id, but only when the id has nothing but letters, digits and `_`
-- and the name fits Word's 40 characters. Any other id becomes a SHA-1 hash,
-- and every Quarto cross-reference id contains a `-`. Replacing what Word
-- doesn't allow with `_` turns `fig-plot` into the bookmark `_fig_plot`.
--
-- An id keeps Pandoc's hash when its name would be too long, or when another
-- id in the document wants the same name.

local max_length = 39 -- Word's 40, minus the `_` Pandoc adds

-- Non-ASCII characters are left alone: Pandoc keeps the letters and digits
-- among them, and hashes an id with any other character.
local function readable_name(id)
  local name = id:gsub("[^A-Za-z0-9_\128-\255]", "_")
  local length = utf8.len(name)
  return length and length <= max_length and name or id
end

-- A filter that sets the id of every element the docx writer bookmarks to
-- `fn(id)`. The vault is the filter engine's own Div, removed by id after the
-- last filter, so its id must stay.
local function map_ids(fn)
  local function map_id(el)
    if el.identifier ~= "" and el.identifier ~= _quarto.ast.vault._uuid then
      el.identifier = fn(el.identifier)
      return el
    end
  end
  return {
    CodeBlock = map_id,
    Div = map_id,
    Figure = map_id,
    Header = map_id,
    Image = map_id,
    Span = map_id,
    Table = map_id,
  }
end

function docx_bookmarks()
  if not _quarto.format.isDocxOutput() then
    return {}
  end
  return {
    Pandoc = function(doc)
      -- The ids that want each name. Word compares names without case.
      local claims = {}
      doc:walk(map_ids(function(id)
        local key = pandoc.text.lower(readable_name(id))
        claims[key] = claims[key] or {}
        claims[key][id] = true
        return id
      end))

      local names = {}
      for _, ids in pairs(claims) do
        local id = next(ids)
        if next(ids, id) == nil then
          names[id] = readable_name(id)
        end
      end

      local rename = map_ids(function(id) return names[id] or id end)
      rename.Link = function(link)
        local name = names[link.target:match("^#(.+)$")]
        if name then
          link.target = "#" .. name
          return link
        end
      end
      return doc:walk(rename)
    end,
  }
end
