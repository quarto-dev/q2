-- Unit tests for the host profile seam: discovery, the register facade and its
-- sealing, the assembly, modes, services, the required set and the dump
-- (CONTRACT.md).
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

local params = {}
function param(name, default)
  if params[name] == nil then return default end
  return params[name]
end

local logged = {}
quarto = { log = { info = function(msg) table.insert(logged, msg) end } }
_quarto = { format = { isTypstOutput = function() return false end }, modules = {} }

function file_metadata() return { Meta = function() end } end
function combineFilters(filters) return filters[1] or {} end

_quarto.host = dofile("filters/modules/host.lua")

-- Helpers ---------------------------------------------------------------------

local REAL = "filters/modules/"

local function read_file(path)
  local f = assert(io.open(path, "rb"))
  local text = f:read("a")
  f:close()
  return text
end

local function write_file(path, text)
  local f = assert(io.open(path, "wb"))
  f:write(text)
  f:close()
end

-- A copy of the loader's modules in a temporary directory, with a profile (or
-- not) beside them. `fn` gets the loader and the directory.
local function with_modules(files, fn)
  return pandoc.system.with_temporary_directory("host-profile", function(tmp)
    local dir = tmp .. "/"
    for _, name in ipairs({ "filter_loader.lua", "filter_registry.lua",
      "default_groups.lua", "profile_contract.lua" }) do
      write_file(dir .. name, read_file(REAL .. name))
    end
    for name, text in pairs(files) do write_file(dir .. name, text) end
    local loader = assert(loadfile(dir .. "filter_loader.lua"))(dir)
    return fn(loader, dir)
  end)
end

local built = {}

local function spec(name, extra)
  local s = { name = name, make = function()
    table.insert(built, name)
    return {}
  end }
  for k, v in pairs(extra or {}) do s[k] = v end
  return s
end

-- Fake default groups that hold the four required names.
local function groups()
  return {
    init = { spec("init-quarto-meta-init"), spec("init-quarto-custom-meta-init") },
    normalize = { spec("normalize-capture-reader-state"), spec("n") },
    pre = { spec("flags", { plural = true }), spec("p") },
    crossref = { spec("x") },
    post = { spec("q") },
    finalize = { spec("f") },
    layout = { spec("l") },
  }
end

local ASSEMBLY = [[
  return {
    init = { "init-quarto-meta-init", "init-quarto-custom-meta-init" },
    normalize = { "normalize-capture-reader-state", "n" },
    pre = { "flags", "p" },
    crossref = ctx.mode.crossref_numbering == "internal" and { "x" } or nil,
    layout = { "l" },
    post = { "q" },
    finalize = { "f" },
  }
]]

-- The source of a profile: a valid one, then `override` edits `P`.
local function profile(override)
  return "local P = { api_version = 1 }\n"
    .. "P.assembly = function(ctx)\n" .. ASSEMBLY .. "end\n"
    .. (override or "") .. "\nreturn P\n"
end

-- Build with a profile; returns the list and the loader's directory.
local function build(override, opts)
  return with_modules({ ["quarto-host-profile.lua"] = profile(override) }, function(loader)
    opts = opts or {}
    opts.groups = opts.groups or groups()
    return loader.build(opts)
  end)
end

local function names(list)
  local out = {}
  for _, v in ipairs(list) do table.insert(out, v.name) end
  return out
end

local function fails(message, f)
  lu.assertErrorMsgContains('quarto-host-profile:', f)
  lu.assertErrorMsgContains(message, f)
end

local DEFAULT_NAMES = {
  "pre-ast", "init-quarto-meta-init", "init-quarto-custom-meta-init",
  "normalize-capture-reader-state", "n", "post-ast", "pre-quarto", "flags", "p",
  "x", "post-quarto", "pre-render", "l", "q", "post-render", "pre-finalize", "f",
  "post-finalize",
}

local function reset()
  built, logged, params = {}, {}, {}
  env.QUARTO_HOST_DUMP = nil
end

-- Discovery -------------------------------------------------------------------

TestDiscovery = {}
TestDiscovery.setUp = reset

function TestDiscovery:test_without_a_profile_the_default_list_runs_and_nothing_is_logged()
  with_modules({}, function(loader)
    lu.assertEquals(names(loader.build({ groups = groups() })), DEFAULT_NAMES)
  end)
  lu.assertEquals(logged, {})
end

function TestDiscovery:test_a_profile_is_found_and_logged()
  lu.assertEquals(names(build()), DEFAULT_NAMES)
  lu.assertEquals(#logged, 1)
  lu.assertStrContains(logged[1], "quarto-host-profile.lua")
  lu.assertStrContains(logged[1], "api_version 1")
end

function TestDiscovery:test_a_name_that_differs_only_in_case_is_never_ignored()
  -- APFS and NTFS open it; a case-sensitive file system must fail, not skip it
  with_modules({ ["Quarto-Host-Profile.lua"] = profile() }, function(loader)
    local ok, result = pcall(loader.build, { groups = groups() })
    if ok then
      lu.assertEquals(#logged, 1)
    else
      lu.assertStrContains(result, "quarto-host-profile:")
    end
  end)
end

function TestDiscovery:test_a_profile_that_raises_is_an_error()
  fails("boom", function() build('assert(false, "boom")') end)
end

function TestDiscovery:test_a_profile_with_a_syntax_error_is_an_error()
  with_modules({ ["quarto-host-profile.lua"] = "return {" }, function(loader)
    fails("cannot load", function() loader.build({ groups = groups() }) end)
  end)
end

function TestDiscovery:test_a_profile_that_is_not_a_table_is_an_error()
  with_modules({ ["quarto-host-profile.lua"] = "return 1" }, function(loader)
    fails("did not return a table", function() loader.build({ groups = groups() }) end)
  end)
end

function TestDiscovery:test_a_profile_that_cannot_be_read_is_an_error()
  with_modules({}, function(loader, dir)
    pandoc.system.make_directory(dir .. "quarto-host-profile.lua")
    fails("quarto-host-profile.lua", function() loader.build({ groups = groups() }) end)
  end)
end

-- Schema ----------------------------------------------------------------------

TestSchema = {}
TestSchema.setUp = reset

local AHEAD = "the profile is ahead of this repo's schema"

function TestSchema:test_wrong_api_version()
  fails("api_version", function() build("P.api_version = 2") end)
  fails("this indicates a Quarto build inconsistency; please report",
    function() build("P.api_version = 2") end)
  fails("api_version", function() build("P.api_version = nil") end)
end

function TestSchema:test_unknown_profile_key()
  fails("unknown key 'wibble'", function() build("P.wibble = 1") end)
  fails(AHEAD, function() build("P.wibble = 1") end)
end

function TestSchema:test_unknown_excluded_field()
  local override = 'P.excluded = { p = { status = "inert", wibble = 1 } }'
  fails("unknown key 'wibble'", function() build(override) end)
  fails(AHEAD, function() build(override) end)
end

function TestSchema:test_excluded_status_and_required_names()
  fails("status", function() build('P.excluded = { p = { status = "gone" } }') end)
  fails("flags", function() build('P.excluded = { flags = { status = "inert" } }') end)
  fails("both", function()
    build('P.excluded = { p = { status = "inert", formats = { "typst" }, when = { param = "x" } } }')
  end)
end

function TestSchema:test_unknown_mode_and_bad_value()
  fails("unknown mode 'wibble'", function() build('P.modes = { wibble = "x" }') end)
  fails("crossref_numbering", function()
    build('P.modes = { crossref_numbering = "sometimes" }')
  end)
end

function TestSchema:test_unknown_service_and_non_function()
  fails("unknown service 'wibble'", function()
    build("P.services = { wibble = function() end }")
  end)
  fails("inline_css", function() build('P.services = { inline_css = "x" }') end)
end

function TestSchema:test_unknown_segment_and_non_list_segment()
  fails("unknown segment 'extra'", function()
    build("P.assembly = function() return { extra = {} } end")
  end)
  fails("list", function() build('P.assembly = function() return { pre = "p" } end') end)
end

function TestSchema:test_assembly_must_be_a_function()
  fails("assembly", function() build("P.assembly = nil") end)
end

-- Register facade --------------------------------------------------------------

TestRegister = {}
TestRegister.setUp = reset

local WITH_SHIM = [[
local shim = { Str = function() end }
P.register = function(host)
  host.add_entry({ name = "shim-a", filter = shim, traverser = "jog" })
  host.add_segment("shim", { { name = "shim-b", make = function() return {} end } })
end
local base = P.assembly
P.assembly = function(ctx)
  local a = base(ctx)
  a.shim = { "shim-a", "shim-b" }
  return a
end
]]

function TestRegister:test_shim_entries_run_between_init_and_normalize()
  local list = build(WITH_SHIM)
  lu.assertEquals({ names(list)[4], names(list)[5], names(list)[6] },
    { "shim-a", "shim-b", "normalize-capture-reader-state" })
  lu.assertEquals(list[4].traverser, "jog")
  lu.assertEquals(type(list[4].filter.Str), "function")
end

function TestRegister:test_add_segment_only_takes_the_shim_segment()
  for _, segment in ipairs({ "pre", "extra" }) do
    fails("'" .. segment .. "'", function()
      build('P.register = function(host) host.add_segment("' .. segment .. '", {}) end')
    end)
  end
end

function TestRegister:test_add_entry_rejects_a_bundle()
  fails("members", function()
    build('P.register = function(host) host.add_entry({ name = "b", members = {} }) end')
  end)
end

function TestRegister:test_add_entry_rejects_a_taken_name_and_an_empty_spec()
  fails("registered twice", function()
    build('P.register = function(host) host.add_entry({ name = "p", make = function() end }) end')
  end)
  fails("shim-x", function()
    build('P.register = function(host) host.add_entry({ name = "shim-x" }) end')
  end)
end

function TestRegister:test_a_facade_kept_past_register_is_sealed()
  with_modules({
    ["quarto-host-profile.lua"] = profile("P.register = function(host) KEPT = host end"),
  }, function(loader)
    loader.build({ groups = groups() })
  end)
  fails("sealed", function() KEPT.add_entry({ name = "late", make = function() end }) end)
  fails("sealed", function() KEPT.add_segment("shim", {}) end)
  KEPT = nil
end

function TestRegister:test_the_facade_holds_only_the_two_functions()
  build([[P.register = function(host)
    local keys = {}
    for k in pairs(host) do table.insert(keys, k) end
    table.sort(keys)
    SEEN = table.concat(keys, ",")
  end]])
  lu.assertEquals(SEEN, "add_entry,add_segment")
  SEEN = nil
end

-- Assembly ---------------------------------------------------------------------

TestAssembly = {}
TestAssembly.setUp = reset

function TestAssembly:test_markers_stay_when_segments_are_absent()
  local list = build([[P.assembly = function()
    return {
      init = { "init-quarto-meta-init", "init-quarto-custom-meta-init" },
      normalize = { "normalize-capture-reader-state" },
      pre = { "flags" },
    }
  end]])
  lu.assertEquals(names(list), {
    "pre-ast", "init-quarto-meta-init", "init-quarto-custom-meta-init",
    "normalize-capture-reader-state", "post-ast", "pre-quarto", "flags",
    "post-quarto", "pre-render", "post-render", "pre-finalize", "post-finalize" })
  lu.assertNotNil(list[8].filter.Meta) -- post-quarto is also a real filter
end

function TestAssembly:test_only_the_chosen_entries_are_constructed()
  build('local a = P.assembly P.assembly = function(ctx) local t = a(ctx) t.pre = { "flags" } t.post = nil return t end')
  lu.assertEquals(built, {
    "init-quarto-meta-init", "init-quarto-custom-meta-init",
    "normalize-capture-reader-state", "n", "flags", "f", "l", "x" })
end

function TestAssembly:test_ctx_holds_mode_format_and_param()
  params["a-param"] = "v"
  build([[local a = P.assembly P.assembly = function(ctx)
    CTX = { mode = ctx.mode.crossref_numbering, format = ctx.format,
      FORMAT = ctx.FORMAT, param = ctx.param("a-param"), extra = ctx.registry or ctx.groups }
    return a(ctx)
  end]])
  lu.assertEquals(CTX.mode, "internal")
  lu.assertIs(CTX.format, _quarto.format)
  lu.assertEquals(CTX.FORMAT, FORMAT)
  lu.assertEquals(CTX.param, "v")
  lu.assertNil(CTX.extra)
  CTX = nil
end

-- Modes and services -----------------------------------------------------------

TestHost = {}
TestHost.setUp = reset

function TestHost:test_without_a_loader_the_mode_derives_from_enable_crossref()
  local host = dofile("filters/modules/host.lua")
  lu.assertEquals(host.mode("crossref_numbering"), "internal")
  params["enable-crossref"] = false
  lu.assertEquals(host.mode("crossref_numbering"), "off")
end

function TestHost:test_the_no_profile_loader_derives_the_mode()
  params["enable-crossref"] = false
  with_modules({}, function(loader)
    local list = loader.build({ groups = groups() })
    lu.assertNil(table.concat(names(list), " "):find(" x "))
  end)
  lu.assertEquals(_quarto.host.mode("crossref_numbering"), "off")
end

function TestHost:test_a_profile_sets_the_mode_and_gates_crossref()
  local list = build('P.modes = { crossref_numbering = "external" }')
  lu.assertEquals(_quarto.host.mode("crossref_numbering"), "external")
  lu.assertNil(table.concat(names(list), " "):find(" x "))
end

function TestHost:test_modes_are_set_before_any_constructor_runs()
  local g = groups()
  g.init[1] = spec("init-quarto-meta-init", { make = function()
    AT_BUILD = _quarto.host.mode("crossref_numbering")
    return {}
  end })
  build('P.modes = { crossref_numbering = "external" }', { groups = g })
  lu.assertEquals(AT_BUILD, "external")
  AT_BUILD = nil
end

function TestHost:test_unknown_mode_and_service_names_fail()
  fails("wibble", function() _quarto.host.mode("wibble") end)
  fails("wibble", function() _quarto.host.service("wibble") end)
end

function TestHost:test_services_default_and_are_replaced_by_a_profile()
  with_modules({}, function(loader) loader.build({ groups = groups() }) end)
  local default = _quarto.host.service("inline_css")
  lu.assertEquals(type(default), "function")
  build('P.services = { inline_css = function(html) return "mine:" .. html end }')
  lu.assertEquals(_quarto.host.service("inline_css")("x"), "mine:x")
  with_modules({}, function(loader) loader.build({ groups = groups() }) end)
  lu.assertIs(_quarto.host.service("inline_css"), default)
end

function TestHost:test_the_default_inline_css_shells_out_to_juice()
  local calls = {}
  local real_pipe, real_env = pandoc.pipe, env.QUARTO_SHARE_PATH
  env.QUARTO_SHARE_PATH = "/share"
  quarto.config = { cli_path = function() return "quarto-cli" end }
  local uri = "data:image/png;base64," .. string.rep("A", 3000)
  pandoc.pipe = function(command, args, input)
    local f = assert(io.open(args[3], "r"))
    table.insert(calls, { command, args[1], args[2], f:read("a") })
    f:close()
    return "<p>" .. calls[1][4] .. "</p>"
  end
  local out = dofile("filters/modules/host.lua").service("inline_css")(uri)
  pandoc.pipe, env.QUARTO_SHARE_PATH, quarto.config = real_pipe, real_env, nil
  lu.assertEquals(calls[1][1], "quarto-cli")
  lu.assertEquals(calls[1][2], "run")
  lu.assertEquals(calls[1][3], pandoc.path.join({ "/share", "scripts", "juice.ts" }))
  lu.assertNil(calls[1][4]:find("base64")) -- long data URIs are held aside
  lu.assertEquals(out, "<p>" .. uri .. "</p>")
end

-- Required entries --------------------------------------------------------------

TestRequired = {}
TestRequired.setUp = reset

function TestRequired:test_a_missing_required_name_fails()
  fails("'flags'", function()
    build('local a = P.assembly P.assembly = function(ctx) local t = a(ctx) t.pre = { "p" } return t end')
  end)
end

function TestRequired:test_required_names_keep_their_order()
  fails("order", function()
    build([[local a = P.assembly P.assembly = function(ctx) local t = a(ctx)
      t.init = { "init-quarto-custom-meta-init", "init-quarto-meta-init" } return t end]])
  end)
end

function TestRequired:test_other_entries_may_move_around_them()
  lu.assertNotNil(build([[local a = P.assembly P.assembly = function(ctx) local t = a(ctx)
    t.pre = { "p", "flags" } return t end]]))
end

-- Dump --------------------------------------------------------------------------

TestDump = {}
TestDump.setUp = reset

-- A file that does not exist yet, in a directory removed afterwards. Not
-- os.tmpname(), which overflows its buffer and crashes pandoc on Windows.
local function with_new_path(fn)
  return pandoc.system.with_temporary_directory("dump", function(dir)
    return fn(dir .. "/dump.json")
  end)
end

local function dumped(override, files_only)
  return with_new_path(function(path)
    env.QUARTO_HOST_DUMP = path
    if files_only then
      with_modules({}, function(loader) loader.build({ groups = groups() }) end)
    else
      build(override)
    end
    env.QUARTO_HOST_DUMP = nil
    local text = read_file(path)
    return { pandoc.json.decode(text, false), text }
  end)
end

function TestDump:test_modes_required_and_excluded_without_a_profile()
  local dump, text = table.unpack(dumped(nil, true))
  lu.assertFalse(dump.has_profile)
  lu.assertEquals(dump.modes, { crossref_numbering = "internal" })
  lu.assertEquals(dump.required, { "init-quarto-meta-init", "init-quarto-custom-meta-init",
    "normalize-capture-reader-state", "flags" })
  lu.assertStrContains(text, '"excluded":{}')
end

function TestDump:test_a_profile_dump_holds_its_rows()
  local dump = dumped(WITH_SHIM .. [[
    P.modes = { crossref_numbering = "external" }
    P.excluded = { q = { status = "inert", reason = "r", formats = { "typst" } } }
  ]])[1]
  lu.assertTrue(dump.has_profile)
  lu.assertEquals(dump.modes, { crossref_numbering = "external" })
  lu.assertEquals(dump.excluded.q.formats, { "typst" })
  local origins = {}
  for _, row in ipairs(dump.registry) do origins[row.name] = row.origin .. "/" .. row.segment end
  lu.assertEquals(origins["shim-a"], "profile/shim")
  lu.assertEquals(origins["p"], "default/pre")
  lu.assertEquals(names(dump.list)[4], "shim-a")
  lu.assertEquals(dump.list[4].kind, "entry")
  lu.assertFalse(dump.list[4].plural)
  lu.assertEquals(dump.list[4].traverser, "jog")
end

-- Ordering ------------------------------------------------------------------------

TestOrdering = {}

local contract = dofile(REAL .. "profile_contract.lua")

-- The registry names of Quarto's default list, in running order. Building the
-- specs calls no filter constructor.
local function default_order()
  package.loaded["readqmd"] = {}
  for _, name in ipairs({ "authors", "license", "astshortcode", "patterns", "constants" }) do
    package.loaded["modules/" .. name] = {}
  end
  dofile("filters/common/pandoc.lua")
  dofile("filters/normalize/normalize.lua")
  dofile("filters/normalize/astpipeline.lua")
  local loader = assert(loadfile(REAL .. "filter_loader.lua"))(REAL)
  local defaults = loader.default_groups()
  local registry = loader.new_registry()
  for _, segment in ipairs(contract.construction_order) do
    for _, s in ipairs(defaults[segment]) do registry:add_default(s, segment) end
  end
  local order, flagged = {}, {}
  for _, segment in ipairs(contract.running_order) do
    if type(segment) ~= "string" then goto continue end
    for _, name in ipairs(registry:names(segment)) do table.insert(order, name) end
    for _, s in ipairs(defaults[segment] or {}) do
      if s.flags then table.insert(flagged, s.name) end
    end
    ::continue::
  end
  return order, flagged
end

local function position(order, name)
  for i, n in ipairs(order) do
    if n == name then return i end
  end
end

function TestOrdering:test_every_row_names_two_default_entries_in_order()
  local order = default_order()
  lu.assertTrue(#contract.ordering > 0)
  for _, row in ipairs(contract.ordering) do
    local label = row.before .. " before " .. row.after
    lu.assertNotNil(position(order, row.before), label)
    lu.assertNotNil(position(order, row.after), label)
    lu.assertTrue(position(order, row.before) < position(order, row.after), label)
    lu.assertNotNil(row.why, label)
  end
end

function TestOrdering:test_every_gated_entry_follows_flags()
  local _, flagged = default_order()
  local rows = {}
  for _, row in ipairs(contract.ordering) do
    if row.before == "flags" then rows[row.after] = true end
  end
  for _, name in ipairs(flagged) do
    -- a bundle's row names one of its members
    lu.assertTrue(rows[name] or rows[name .. "/hidden"] or false,
      "no ordering row puts flags before '" .. name .. "'")
  end
end

function TestOrdering:test_required_is_a_subsequence_of_the_default_list()
  local order = default_order()
  local last = 0
  for _, name in ipairs(contract.required) do
    local at = position(order, name)
    lu.assertNotNil(at, name)
    lu.assertTrue(at > last, name .. " is out of Quarto's default order")
    last = at
  end
end

os.exit(lu.LuaUnit.run())
