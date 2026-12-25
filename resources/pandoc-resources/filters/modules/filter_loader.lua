-- filter_loader.lua
--
-- Builds the filter list from the registry and the declarative bundles. A host
-- may compose the list with a profile, `quarto-host-profile.lua` beside this
-- file; without one the list is Quarto's own. See CONTRACT.md.
--
-- This module, the profile and the modules they load are read from an explicit
-- path, never with require: package.path reaches directories the user
-- controls. `...` is the modules directory; the default is the one beside the
-- running script.

local modules_dir = ... or
  ((PANDOC_SCRIPT_FILE:match("(.*[/\\])") or "./") .. "modules/")

-- `error` is redefined by the filters and does not raise.
local function fail_(msg)
  assert(false, "quarto-host-profile: " .. msg)
end

local function load_module(name)
  local chunk, err = loadfile(modules_dir .. name)
  if not chunk then
    fail_("cannot load " .. name .. ": " .. tostring(err))
  end
  local module = chunk()
  if module == nil then
    fail_(name .. " returned nothing")
  end
  return module
end

local contract = load_module("profile_contract.lua")
local new_registry = load_module("filter_registry.lua")
local default_groups = load_module("default_groups.lua")

local PROFILE = "quarto-host-profile.lua"

-- When set, `build` writes the resolved list and the registry there as JSON.
local dump_path = os.getenv("QUARTO_HOST_DUMP")

local loader = {
  construction_order = contract.construction_order,
  default_groups = default_groups,
}

function loader.new_registry()
  return new_registry(fail_)
end

local function set_of(list)
  local out = {}
  for _, value in ipairs(list) do out[value] = true end
  return out
end

local function check_keys(value, allowed, where)
  local known = set_of(allowed)
  for key in pairs(value) do
    if not known[key] then
      fail_("unknown key '" .. tostring(key) .. "'" .. where
        .. " (the profile is ahead of this repo's schema; in q2 run cargo xtask"
        .. " pull-pandoc-resources pull --from <the repo's URL> --ref <newer v* tag>)")
    end
  end
end

local function check_excluded(excluded)
  local statuses, required = set_of(contract.excluded_statuses), set_of(contract.required)
  for name, row in pairs(excluded) do
    if type(row) ~= "table" then
      fail_("excluded['" .. tostring(name) .. "'] is not a table")
    end
    check_keys(row, contract.excluded_keys, " in excluded['" .. tostring(name) .. "']")
    if required[name] then
      fail_("'" .. name .. "' is required; it cannot be excluded")
    end
    if not statuses[row.status] then
      fail_("excluded['" .. name .. "'] has status '" .. tostring(row.status) .. "'")
    end
    if row.formats ~= nil and row.when ~= nil then
      fail_("excluded['" .. name .. "'] has both formats and when")
    end
  end
end

local function check_profile(profile)
  if profile.api_version ~= contract.api_version then
    fail_("api_version " .. tostring(profile.api_version) .. " does not match this repo's "
      .. contract.api_version
      .. "; this indicates a Quarto build inconsistency; please report")
  end
  check_keys(profile, contract.profile_keys, "")
  if type(profile.assembly) ~= "function" then
    fail_("the profile has no assembly function")
  end
  if profile.register ~= nil and type(profile.register) ~= "function" then
    fail_("register is not a function")
  end
  check_excluded(profile.excluded or {})
  for name, value in pairs(profile.modes or {}) do
    local mode = contract.modes[name]
    if not mode then
      fail_("unknown mode '" .. tostring(name) .. "'")
    end
    if not set_of(mode.values)[value] then
      fail_("mode '" .. name .. "' cannot be '" .. tostring(value) .. "'")
    end
  end
  for name, value in pairs(profile.services or {}) do
    if not contract.services[name] then
      fail_("unknown service '" .. tostring(name) .. "'")
    end
    if type(value) ~= "function" then
      fail_("service '" .. name .. "' is not a function")
    end
  end
end

-- The profile is present when `modules/` lists its name, compared without
-- case so that a name that only a case-insensitive file system would open
-- fails instead of being ignored. Once present, every failure is an error.
local function load_profile()
  local present = false
  for _, file in ipairs(pandoc.system.list_directory(modules_dir)) do
    present = present or file:lower() == PROFILE
  end
  if not present then return nil end
  local chunk, err = loadfile(modules_dir .. PROFILE)
  if not chunk then
    fail_("cannot load " .. PROFILE .. ": " .. tostring(err))
  end
  local ok, profile = pcall(chunk)
  if not ok then
    fail_(PROFILE .. " failed: " .. tostring(profile))
  end
  if type(profile) ~= "table" then
    fail_(PROFILE .. " did not return a table")
  end
  check_profile(profile)
  if quarto and quarto.log and quarto.log.info then
    quarto.log.info("quarto-host-profile: loaded " .. modules_dir .. PROFILE
      .. " (api_version " .. profile.api_version .. ")")
  end
  return profile
end

-- What `register` receives: it can add to the shim segment and nothing else.
local function facade(registry)
  return {
    add_entry = function(spec)
      registry:add_profile(spec, "shim")
    end,
    add_segment = function(segment, specs)
      registry:assert_open()
      if segment ~= "shim" then
        fail_("add_segment('" .. tostring(segment) .. "'): only the 'shim' segment can be added")
      end
      for _, spec in ipairs(specs) do
        registry:add_profile(spec, segment)
      end
    end,
  }
end

-- The segment names of the running order.
local function segments()
  local out = {}
  for _, part in ipairs(contract.running_order) do
    if type(part) == "string" then table.insert(out, part) end
  end
  return out
end

-- The construction order with the shim segment, which only a profile fills.
local function build_order()
  local out = {}
  for _, segment in ipairs(contract.construction_order) do
    table.insert(out, segment)
    if segment == "init" then table.insert(out, "shim") end
  end
  return out
end

-- The profile's assembly, checked: a list of names per segment.
local function assemble(profile, modes)
  local mode = {}
  for k, v in pairs(modes) do mode[k] = v end
  local assembly = profile.assembly({
    mode = mode, format = _quarto.format, FORMAT = FORMAT, param = param,
  })
  if type(assembly) ~= "table" then
    fail_("assembly did not return a table")
  end
  local known = set_of(segments())
  for segment, names in pairs(assembly) do
    if not known[segment] then
      fail_("unknown segment '" .. tostring(segment) .. "'")
    end
    if type(names) ~= "table" then
      fail_("segment '" .. segment .. "' of the assembly is not a list")
    end
  end
  return assembly
end

-- Every required name is in the resolved list, and in Quarto's default order.
local function check_required(resolved)
  local position, n = {}, 0
  for _, segment in ipairs(segments()) do
    for _, item in ipairs(resolved[segment] or {}) do
      n = n + 1
      position[item.spec.name] = n
    end
  end
  local last = 0
  for _, name in ipairs(contract.required) do
    if not position[name] then
      fail_("required entry '" .. name .. "' is not in the assembly")
    end
    if position[name] < last then
      fail_("required entry '" .. name .. "' is out of the order of the default list")
    end
    last = position[name]
  end
end

local function write_dump(profile, modes, registry, resolved)
  local json = pandoc.json
  local list = pandoc.List({})
  local function row(name, display_name, kind, spec, plural, members)
    list:insert({
      name = name,
      display_name = display_name,
      kind = kind,
      members = members,
      traverser = spec.traverser or json.null,
      flags = pandoc.List(spec.flags or {}),
      plural = plural,
    })
  end
  for _, part in ipairs(contract.running_order) do
    if type(part) ~= "string" then
      row(part.marker, part.marker, "marker", {}, false)
    else
      for _, item in ipairs(resolved[part] or {}) do
        local spec, members = item.spec, nil
        if item.members then
          members = pandoc.List({})
          for _, member in ipairs(item.members) do
            members:insert(spec.name .. "/" .. member.name)
          end
        end
        row(spec.name, spec.display_name or spec.name, "entry", spec,
          spec.plural == true or (not spec.make and spec.filters ~= nil), members)
      end
    end
  end
  local out = assert(io.open(dump_path, "w"))
  out:write(json.encode({
    format = FORMAT,
    has_profile = profile ~= nil,
    modes = modes,
    required = pandoc.List(contract.required),
    excluded = profile and profile.excluded or {},
    registry = registry:rows(build_order()),
    list = list,
  }))
  out:close()
end

-- Pandoc's docx writer turns every metadata key it doesn't map to a core
-- property into a custom document property, so the keys Quarto and these
-- filters set for their own use are dropped before it runs. The drop is the
-- post-finalize entry point's own filter, which runs after every user filter
-- injected there, so nothing later re-adds them.
local docx_internal_meta = {
  "biblio-config", "format", "header-includes", "include-after",
  "include-before", "labels", "listing-item", "pagetitle", "quarto",
  "quarto-template-params", "rendered",
}

-- What the entry points that are also filters do.
local marker_filters = {
  -- follows the book's file markers between passes
  ["post-quarto"] = function() return file_metadata() end,
  ["post-finalize"] = function()
    return {
      -- Pandoc = function(doc)
      --   quarto_prof.stop()
      -- end
      Meta = function(meta)
        if _quarto.format.isDocxOutput() then
          for _, key in ipairs(docx_internal_meta) do
            meta[key] = nil
          end
          return meta
        end
      end,
      -- after every user filter, so they all see the original ids
      Pandoc = function(doc)
        if _quarto.format.isDocxOutput() then
          return require("modules/docxbookmarks")(doc)
        end
      end
    }
  end,
}

-- The filter list in running order. `opts.groups` replaces the default groups,
-- for tests.
function loader.build(opts)
  local profile = load_profile()
  local modes = _quarto.host.default_modes()
  for name, value in pairs(profile and profile.modes or {}) do
    modes[name] = value
  end
  -- before any constructor runs: some of them read a mode
  _quarto.host.configure(modes, profile and profile.services or {})

  local groups = opts and opts.groups or default_groups()
  local registry = loader.new_registry()
  for _, segment in ipairs(contract.construction_order) do
    for _, spec in ipairs(groups[segment] or {}) do
      registry:add_default(spec, segment)
    end
  end
  if profile and profile.register then
    profile.register(facade(registry))
  end
  registry.sealed = true

  -- the names to run, by segment
  local assembly
  if profile then
    assembly = assemble(profile, modes)
  else
    assembly = {}
    for _, segment in ipairs(contract.construction_order) do
      assembly[segment] = registry:names(segment)
    end
  end

  local resolved = {}
  for _, segment in ipairs(build_order()) do
    if assembly[segment] then
      resolved[segment] = registry:resolve(assembly[segment], segment)
    end
  end
  if profile then
    check_required(resolved)
  end

  -- Without a profile every segment is built, and crossref is left out of the
  -- list unless Quarto numbers; a profile builds only what it names.
  local runs = {}
  for segment in pairs(resolved) do runs[segment] = true end
  if not profile and modes.crossref_numbering ~= "internal" then
    runs.crossref = nil
  end

  if dump_path and dump_path ~= "" then
    local listed = {}
    for segment in pairs(runs) do listed[segment] = resolved[segment] end
    write_dump(profile, modes, registry, listed)
  end

  local built = {}
  for _, segment in ipairs(build_order()) do
    if resolved[segment] then
      built[segment] = registry:materialize_all(resolved[segment])
    end
  end

  local list = {}
  for _, part in ipairs(contract.running_order) do
    if type(part) ~= "string" then
      local make = marker_filters[part.marker]
      table.insert(list, { name = part.marker, filter = make and make() or {} })
    elseif runs[part] then
      for _, entry in ipairs(built[part]) do table.insert(list, entry) end
    end
  end
  return list
end

-- Validates and builds one list of specs, outside any assembly.
function loader.materialize_specs(specs)
  local registry = loader.new_registry()
  for _, spec in ipairs(specs) do
    registry:add_default(spec, "specs")
  end
  registry.sealed = true
  return registry:materialize_all(registry:resolve(registry:names("specs"), "specs"))
end

return loader
