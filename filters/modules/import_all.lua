-- import_all.lua
-- imports all modules into _quarto.modules

_quarto.modules = {
  astshortcode = require("modules/astshortcode"),
  authors = require("modules/authors"),
  brand = require("modules/brand/brand"),
  callouts = require("modules/callouts"),
  classpredicates = require("modules/classpredicates"),
  constants = require("modules/constants"),
  crossref_numbering = require("modules/crossref_numbering"),
  dashboard = require("modules/dashboard"),
  filenames = require("modules/filenames"),
  filters = require("modules/filters"),
  jog = require("modules/jog"),
  license = require("modules/license"),
  lightbox = require("modules/lightbox"),
  mediabag = require("modules/mediabag"),
  openxml = require("modules/openxml"),
  path = require("modules/path"),
  patterns = require("modules/patterns"),
  scope = require("modules/scope"),
  string = require("modules/string"),
  tablecolwidths = require("modules/tablecolwidths"),
  theorems = require("modules/theorems"),
  typst = require("modules/typst"),
  listtable = require("modules/listtable"),
  definitionlist = require("modules/definitionlist"),
  tableutils = require("modules/tableutils"),
}

quarto.brand = _quarto.modules.brand

-- The host accessor and the filter loader, from an explicit path rather than
-- require. The standalone filters that import this file sit one directory below
-- filters/.
do
  local dir = PANDOC_SCRIPT_FILE:match("(.*[/\\])") or "./"
  local modules_dir = dir .. "modules/"
  local chunk, err = loadfile(modules_dir .. "host.lua")
  if not chunk then
    modules_dir = dir .. "../modules/"
    chunk = loadfile(modules_dir .. "host.lua")
  end
  assert(chunk, err)
  _quarto.host = chunk()
  chunk = assert(loadfile(modules_dir .. "filter_loader.lua"))
  quarto_filter_loader = chunk(modules_dir)
end
