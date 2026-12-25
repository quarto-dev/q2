-- crossref_numbering.lua
-- Copyright (C) 2026 Posit Software, PBC
--
-- Two questions the crossref filters keep apart, read from the host's
-- `crossref_numbering` mode (CONTRACT.md):
--   - crossref_present(): are captions and references decorated with numbers,
--     whether these filters assign them or the host does?
--   - assign_crossref_numbers(): do these filters compute the numbers, build
--     the index and resolve `@ref`?
--
-- Without a host profile the mode follows `enable-crossref`, so both are true
-- or both false.

local function crossref_present()
  return _quarto.host.mode("crossref_numbering") ~= "off"
end

local function assign_crossref_numbers()
  return _quarto.host.mode("crossref_numbering") == "internal"
end

return {
  crossref_present = crossref_present,
  assign_crossref_numbers = assign_crossref_numbers,
}
