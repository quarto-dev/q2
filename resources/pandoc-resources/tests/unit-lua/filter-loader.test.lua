-- Unit tests for filters/modules/filter_loader.lua, filter_registry.lua and
-- default_groups.lua, and for the named steps of normalize.lua.
--
-- Run with `scripts/run-luaunit`.

-- Mocks for filter-runtime globals -------------------------------------------

PANDOC_SCRIPT_FILE = "filters/main.lua"

local env = {}
local real_getenv = os.getenv
os.getenv = function(name)
  if env[name] ~= nil then return env[name] end
  if name == "QUARTO_HOST_DUMP" then return nil end
  return real_getenv(name)
end

local lu = require('luaunit')

package.loaded["readqmd"] = {}
dofile("filters/common/pandoc.lua") -- combineFilters

function filterIf(_, filter) return { Pandoc = function() return filter end } end

-- normalize.lua requires these three modules and calls one global
local calls = {}
package.loaded["modules/authors"] = {
  processAuthorMeta = function(meta) table.insert(calls, "authors"); meta.authors_done = true; return meta end
}
package.loaded["modules/license"] = {
  processLicenseMeta = function(meta) table.insert(calls, "license"); return meta end
}
package.loaded["modules/astshortcode"] = {
  parse = function(meta) table.insert(calls, "shortcodes"); return meta end
}
function processCitationMeta(meta) table.insert(calls, "citation"); return meta end
package.loaded["modules/patterns"] = {}
package.loaded["modules/constants"] = {}
_quarto = {
  format = {
    isJatsOutput = function() return env.jats == true end,
    isDocxOutput = function() return env.docx == true end,
  },
  modules = {},
  ast = { vault = { _uuid = "vault" } },
}
quarto = { utils = { type = pandoc.utils.type, as_inlines = pandoc.utils.blocks_to_inlines } }

dofile("filters/normalize/normalize.lua")
dofile("filters/normalize/astpipeline.lua")

function param(_, default) return default end
function file_metadata() return { Meta = function() end } end
_quarto.host = dofile("filters/modules/host.lua")

local loader = dofile("filters/modules/filter_loader.lua")

-- Helpers ---------------------------------------------------------------------

local function contains(message, f)
  lu.assertErrorMsgContains('quarto-host-profile:', f)
  lu.assertErrorMsgContains(message, f)
end

-- a member whose Str handler appends its name to `log`
local function logger(name, log)
  return { name = name, make = function()
    return { Str = function(el) table.insert(log, name) end }
  end }
end

local function bundle(name, members)
  return { name = name, members = members, combine = combineFilters }
end

local function registry_with(segment, specs)
  local registry = loader.new_registry()
  for _, spec in ipairs(specs) do registry:add_default(spec, segment) end
  return registry
end

local function walk(filter)
  return pandoc.Pandoc({ pandoc.Para({ pandoc.Str("x") }) }):walk(filter)
end

local function names(list)
  local out = {}
  for _, v in ipairs(list) do table.insert(out, v.name) end
  return out
end

-- Member order and traversal -------------------------------------------------

TestMemberOrder = {}

function TestMemberOrder:test_interleaving_matches_the_combineFilters_literal()
  local log = {}
  local function doc()
    return pandoc.Pandoc({ pandoc.Para({ pandoc.Str("a"), pandoc.Str("b") }) })
  end
  local a, b = logger("a", log), logger("b", log)
  doc():walk(combineFilters({ a.make(), b.make() }))
  local before = log
  lu.assertEquals(before, { "a", "b", "a", "b" })

  log = {}
  a, b = logger("a", log), logger("b", log)
  local registry = registry_with("pre", { bundle("two", { a, b }) })
  local entries = registry:materialize_all(registry:resolve(registry:names("pre"), "pre"))
  lu.assertEquals(#entries, 1)
  lu.assertEquals(entries[1].name, "two")
  doc():walk(entries[1].filter)
  lu.assertEquals(log, before)
end

-- Dropping a member -----------------------------------------------------------

TestDropMember = {}

function TestDropMember:test_remaining_members_rebundle_into_one_traversal()
  local log = {}
  local registry = registry_with("init", {
    bundle("init-metadata-resource-refs", {
      logger("file_metadata", log),
      logger("resource_refs_image", log),
      logger("resource_refs_raw", log),
    })
  })
  local chosen = {
    "init-metadata-resource-refs/file_metadata",
    "init-metadata-resource-refs/resource_refs_raw",
  }
  local entries = registry:materialize_all(registry:resolve(chosen, "init"))
  lu.assertEquals(#entries, 1)
  lu.assertEquals(entries[1].name, "init-metadata-resource-refs")
  walk(entries[1].filter)
  lu.assertEquals(log, { "file_metadata", "resource_refs_raw" })
end

-- Errors ----------------------------------------------------------------------

TestErrors = {}

local function two_bundles()
  local log = {}
  return registry_with("pre", {
    bundle("b1", { logger("m1", log), logger("m2", log) }),
    { name = "single", make = function() return {} end },
    bundle("b2", { logger("m1", log) }),
  })
end

function TestErrors:test_unknown_name()
  contains("nope", function() two_bundles():resolve({ "nope" }, "pre") end)
end

function TestErrors:test_unknown_member()
  contains("b1/m9", function() two_bundles():resolve({ "b1/m9" }, "pre") end)
end

function TestErrors:test_duplicate_name()
  contains("single", function() two_bundles():resolve({ "single", "single" }, "pre") end)
end

function TestErrors:test_parent_named()
  contains("name its members", function() two_bundles():resolve({ "b1" }, "pre") end)
end

function TestErrors:test_name_of_another_segment()
  contains("single", function() two_bundles():resolve({ "single" }, "post") end)
end

function TestErrors:test_members_not_adjacent()
  contains("b1/m2", function() two_bundles():resolve({ "b1/m1", "single", "b1/m2" }, "pre") end)
end

function TestErrors:test_members_out_of_order()
  contains("b1/m1", function() two_bundles():resolve({ "b1/m2", "b1/m1" }, "pre") end)
end

function TestErrors:test_empty_member_list()
  contains("hollow", function() registry_with("pre", { bundle("hollow", {}) }) end)
end

function TestErrors:test_member_without_make()
  contains("b/m", function() registry_with("pre", { bundle("b", { { name = "m" } }) }) end)
end

function TestErrors:test_entry_without_make()
  contains("lonely", function() registry_with("pre", { { name = "lonely" } }) end)
end

function TestErrors:test_default_spec_with_filter_key()
  contains("built", function() registry_with("pre", { { name = "built", filter = {} } }) end)
  contains("built", function() registry_with("pre", { { name = "built", filters = {} } }) end)
  contains("b/m", function()
    registry_with("pre", { bundle("b", { { name = "m", filter = {} } }) })
  end)
end

function TestErrors:test_duplicate_registration()
  local make = function() return {} end
  contains("twice", function()
    registry_with("pre", { { name = "twice", make = make }, { name = "twice", make = make } })
  end)
end

function TestErrors:test_sealed_registry()
  local registry = two_bundles()
  registry.sealed = true
  contains("sealed", function()
    registry:add_default({ name = "late", make = function() return {} end }, "pre")
  end)
end

function TestErrors:test_profile_entry_may_hand_over_a_built_filter()
  local registry = loader.new_registry()
  local built = { Str = function() end }
  local entry = registry:materialize({ name = "shim", filter = built }, nil, "profile")
  lu.assertIs(entry.filter, built)
  contains("shim", function() registry:materialize({ name = "shim", filter = built }, nil, "default") end)
end

-- Entry shapes ----------------------------------------------------------------

TestShapes = {}

function TestShapes:test_plural_display_name_flags_and_traverser_pass_through()
  local registry = registry_with("layout", {
    { name = "many", plural = true, flags = { "has_x" }, traverser = "jog",
      make = function() return { {}, {} } end },
    { name = "again-unroll", display_name = "again", make = function() return {} end },
  })
  local entries = registry:materialize_all(registry:resolve(registry:names("layout"), "layout"))
  lu.assertEquals(entries[1].filters, { {}, {} })
  lu.assertNil(entries[1].filter)
  lu.assertEquals(entries[1].flags, { "has_x" })
  lu.assertEquals(entries[1].traverser, "jog")
  lu.assertEquals(entries[2].name, "again")
  lu.assertNil(entries[2].traverser)
end

function TestShapes:test_construction_order_is_not_running_order()
  local built = {}
  local function spec(name)
    return { name = name, make = function() table.insert(built, name); return {} end }
  end
  local groups = {}
  for _, segment in ipairs(loader.construction_order) do groups[segment] = { spec(segment) } end
  local list = loader.build({ groups = groups })
  lu.assertEquals(built, { "init", "normalize", "pre", "post", "finalize", "layout", "crossref" })
  lu.assertEquals(names(list), { "pre-ast", "init", "normalize", "post-ast", "pre-quarto",
    "pre", "crossref", "post-quarto", "pre-render", "layout", "post", "post-render",
    "pre-finalize", "finalize", "post-finalize" })
end

-- Default groups --------------------------------------------------------------

-- Building the specs calls no filter constructor, so none needs a stub.
local function default_registry()
  local registry = loader.new_registry()
  local groups = loader.default_groups()
  for _, segment in ipairs(loader.construction_order) do
    for _, spec in ipairs(groups[segment]) do registry:add_default(spec, segment) end
  end
  return registry
end

local BUNDLES = {
  ["init-metadata-resource-refs"] = { "file_metadata", "resource_refs_image", "resource_refs_raw" },
  ["normalize-combined-1"] = {
    "extract_latex_quartomarkdown_commands", "forward_cell_subcaps", "parse_extended_nodes",
    "code_filename", "normalize_fixup_data_uri_image_extension", "fenced_div_warning" },
  ["normalize"] = { "authors", "citation", "license", "subtitle-inlines", "jats-tags", "shortcodes" },
  ["normalize-combine-2"] = {
    "parse_md_in_html_rawblocks", "parse_floatreftargets", "parse_blockreftargets" },
  ["pre-combined-hidden"] = { "hidden", "content_hidden" },
  ["pre-combined-figures-theorems-etc"] = {
    "file_metadata", "index_book_file_targets", "book_numbering", "include_paths",
    "resource_files", "quarto_pre_figures", "quarto_pre_theorems",
    "docx_callout_and_table_fixup", "engine_escape", "line_numbers", "bootstrap_panel_input",
    "bootstrap_panel_layout", "bootstrap_panel_sidebar", "table_respecify_gt_css",
    "table_classes", "input_traits", "resolve_book_file_targets", "project_paths" },
  ["post-combined-cites-bibliography"] = { "indexCites", "bibliography" },
  ["post-figureCleanupCombined"] = {
    "latexDiv", "responsive", "quartoBook", "reveal", "tikz", "pdfImages", "delink",
    "figCleanup", "responsive_table" },
  ["finalize-combined"] = { "file_metadata", "mediabag_filter", "inject_vault_content_into_rawlatex" },
  ["crossref-combineFilters"] = {
    "file_metadata", "qmd", "sections", "crossref_figures", "equations", "crossref_theorems",
    "crossref_callouts" },
}

function TestDefaultNames()
  local registry = default_registry()
  local found = {}
  for _, row in ipairs(registry:rows(loader.construction_order)) do
    if row.kind == "member" then
      found[row.parent] = found[row.parent] or {}
      table.insert(found[row.parent], (row.name:gsub("^.-/", "")))
    end
    lu.assertEquals(row.origin, "default")
  end
  lu.assertEquals(found, BUNDLES)
end

-- normalize -------------------------------------------------------------------

TestNormalize = {}

function TestNormalize:setUp()
  calls = {}
  env.jats = false
end

function TestNormalize:test_step_names_and_order()
  lu.assertEquals(names(normalize_steps()), BUNDLES["normalize"])
end

function TestNormalize:test_no_argument_runs_every_step_in_order()
  local out = normalize_filter().Meta({ title = "t" })
  lu.assertEquals(calls, { "authors", "citation", "license", "shortcodes" })
  lu.assertTrue(out.authors_done)
end

function TestNormalize:test_jats_step_reads_the_original_meta()
  env.jats = true
  local meta = { categories = "cats" }
  -- an authors step that returns a new table, without `categories`
  local authors = package.loaded["modules/authors"]
  local saved = authors.processAuthorMeta
  authors.processAuthorMeta = function() return { categories = "rewritten" } end
  local out = normalize_filter().Meta(meta)
  authors.processAuthorMeta = saved
  lu.assertEquals(out.tags, "rewritten")
  out = normalize_filter().Meta({ keywords = "k" })
  lu.assertEquals(out.tags, "k")
end

function TestNormalize:test_dropping_steps()
  local kept = {}
  for _, step in ipairs(normalize_steps()) do
    if step.name ~= "citation" and step.name ~= "license" then table.insert(kept, step.make()) end
  end
  normalize_filter(kept).Meta({})
  lu.assertEquals(calls, { "authors", "shortcodes" })
end

-- Dump ------------------------------------------------------------------------

-- A file that does not exist yet, in a directory removed afterwards. Not
-- os.tmpname(), which overflows its buffer and crashes pandoc on Windows.
local function with_new_path(fn)
  return pandoc.system.with_temporary_directory("dump", function(dir)
    return fn(dir .. "/dump.json")
  end)
end

TestDump = {}

local function dump_groups()
  local groups = {}
  for _, segment in ipairs(loader.construction_order) do groups[segment] = {} end
  local make = function() return {} end
  groups.init = {
    { name = "a", make = make, flags = { "has_a" }, traverser = "jog" },
    bundle("b", { { name = "m", make = make } }),
  }
  groups.layout = { { name = "p-unroll", display_name = "p", plural = true, make = make } }
  return groups
end

function TestDump:tearDown()
  env.QUARTO_HOST_DUMP = nil
end

function TestDump:test_dump_lists_the_resolved_entries()
  with_new_path(function(path)
    env.QUARTO_HOST_DUMP = path
    local fresh = dofile("filters/modules/filter_loader.lua") -- reads the variable once
    fresh.build({ groups = dump_groups() })
    local f = assert(io.open(path), "dump file absent")
    local dump = pandoc.json.decode(f:read("a"), false)
    f:close()
    os.remove(path)
    lu.assertEquals(dump.format, FORMAT)
    lu.assertFalse(dump.has_profile)
    local listed = {}
    for _, row in ipairs(dump.list) do
      if row.kind == "entry" then table.insert(listed, row) end
    end
    lu.assertEquals(names(listed), { "a", "b", "p-unroll" })
    lu.assertEquals(dump.list[1].kind, "marker")
    lu.assertEquals(listed[1].flags, { "has_a" })
    lu.assertEquals(listed[1].traverser, "jog")
    lu.assertEquals(listed[2].members, { "b/m" })
    lu.assertEquals(listed[3].display_name, "p")
    lu.assertTrue(listed[3].plural)
    lu.assertFalse(listed[2].plural)
    lu.assertEquals(dump.registry[2], { name = "b/m", kind = "member", segment = "init", parent = "b", origin = "default" })
  end)
end

function TestDump:test_nothing_is_opened_when_unset_or_empty()
  for _, value in ipairs({ false, "" }) do
    env.QUARTO_HOST_DUMP = value or nil
    local fresh = dofile("filters/modules/filter_loader.lua")
    local real_open, opened = io.open, {}
    io.open = function(path, ...)
      table.insert(opened, path)
      return real_open(path, ...)
    end
    fresh.build({ groups = dump_groups() })
    io.open = real_open
    lu.assertEquals(opened, {})
  end
end

function TestDump:test_a_rejected_spec_writes_no_file()
  with_new_path(function(path)
    env.QUARTO_HOST_DUMP = path
    local fresh = dofile("filters/modules/filter_loader.lua")
    local groups = dump_groups()
    groups.post = { { name = "bad", filter = {} } }
    contains("bad", function() fresh.build({ groups = groups }) end)
    lu.assertNil(io.open(path))
  end)
end

-- Internal metadata -----------------------------------------------------------

-- Pandoc's docx writer turns a metadata key it has no core property for into a
-- custom document property, so Quarto's own keys are dropped after every user
-- filter has run.
TestDocxInternalMeta = {}

local function post_finalize_meta(meta)
  local groups = {}
  for _, segment in ipairs(loader.construction_order) do groups[segment] = {} end
  for _, entry in ipairs(loader.build({ groups = groups })) do
    if entry.name == "post-finalize" then
      return (entry.filter.Meta and entry.filter.Meta(meta)) or meta
    end
  end
  error("no post-finalize entry")
end

local function sample_meta()
  return { labels = "x", ["biblio-config"] = true, ["header-includes"] = "x",
           title = "T", authors = "A" }
end

function TestDocxInternalMeta:tearDown()
  env.docx = nil
end

function TestDocxInternalMeta:test_docx_drops_the_internal_keys_and_no_others()
  env.docx = true
  lu.assertEquals(post_finalize_meta(sample_meta()), { title = "T", authors = "A" })
end

function TestDocxInternalMeta:test_other_formats_keep_their_metadata()
  lu.assertEquals(post_finalize_meta(sample_meta()), sample_meta())
end

-- Bookmark names -------------------------------------------------------------

TestDocxBookmarksMarker = {}

local function post_finalize_id()
  local groups = {}
  for _, segment in ipairs(loader.construction_order) do groups[segment] = {} end
  local doc = pandoc.Pandoc({ pandoc.Para({ pandoc.Span("s", pandoc.Attr("fig-plot")) }) })
  for _, entry in ipairs(loader.build({ groups = groups })) do
    if entry.name == "post-finalize" then
      doc = entry.filter.Pandoc(doc) or doc
    end
  end
  return doc.blocks[1].content[1].identifier
end

function TestDocxBookmarksMarker:tearDown()
  env.docx = nil
end

function TestDocxBookmarksMarker:test_docx_ids_are_renamed()
  env.docx = true
  lu.assertEquals(post_finalize_id(), "fig_plot")
end

function TestDocxBookmarksMarker:test_other_formats_keep_their_ids()
  lu.assertEquals(post_finalize_id(), "fig-plot")
end

os.exit(lu.LuaUnit.run())
