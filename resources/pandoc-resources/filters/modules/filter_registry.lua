-- filter_registry.lua
--
-- Every entry of the filter list, and every member of a bundle, registered by
-- name. A spec is
--
--   { name, display_name?, make, plural?, flags?, traverser?, print_ast? }
--
-- or, for a bundle, `members` and `combine` in place of `make`. A member is
-- `{ name, make }` and its registry name is `<bundle>/<member>`. `make()`
-- returns the filter table (for a plural entry, the list of sub-filters). A host
-- profile's entry may hand over `filter` or `filters` instead of `make`.
-- `combine` turns the list of member filters into one filter.
--
-- Data about an entry lives here, never on a handler table: combineFilters
-- treats every key of a handler table as a handler.

local function new_registry(fail_)
  local registry = { sealed = false }
  local specs = {}    -- entry name -> spec, for entries and bundles
  local members = {}  -- "<bundle>/<member>" -> { spec, member, index }
  local origins = {}  -- spec -> "default" or "profile"
  local segment_of = {}
  local segments = {} -- segment -> ordered list of specs

  local function check_make(name, value)
    if value.filter ~= nil or value.filters ~= nil then
      fail_("'" .. name .. "' carries a built filter; give make() instead")
    end
    if type(value.make) ~= "function" then
      fail_("'" .. name .. "' has no make()")
    end
  end

  local function check_free(name)
    if specs[name] ~= nil or members[name] ~= nil then
      fail_("'" .. name .. "' is registered twice")
    end
  end

  function registry:add_default(spec, segment)
    if self.sealed then
      fail_("the registry is sealed; '" .. tostring(spec.name) .. "' cannot be added")
    end
    local name = spec.name
    if type(name) ~= "string" or name == "" then
      fail_("a spec in segment '" .. segment .. "' has no name")
    end
    check_free(name)
    if spec.members ~= nil then
      if spec.filter ~= nil or spec.filters ~= nil then
        fail_("'" .. name .. "' carries a built filter; give members and combine instead")
      end
      if #spec.members == 0 then
        fail_("bundle '" .. name .. "' has no members")
      end
      if type(spec.combine) ~= "function" then
        fail_("bundle '" .. name .. "' has no combine()")
      end
      for index, member in ipairs(spec.members) do
        local full = name .. "/" .. tostring(member.name)
        if type(member.name) ~= "string" or member.name == "" then
          fail_("member " .. index .. " of bundle '" .. name .. "' has no name")
        end
        check_free(full)
        check_make(full, member)
        members[full] = { spec = spec, member = member, index = index }
      end
    else
      check_make(name, spec)
    end
    specs[name] = spec
    origins[spec] = "default"
    segment_of[spec] = segment
    segments[segment] = segments[segment] or {}
    table.insert(segments[segment], spec)
  end

  function registry:assert_open()
    if self.sealed then
      fail_("the registry is sealed; register() has returned")
    end
  end

  -- An entry that a host profile registers. Unlike a default spec, it may hand
  -- over a built `filter` or `filters`. It cannot be a bundle.
  function registry:add_profile(spec, segment)
    self:assert_open()
    local name = type(spec) == "table" and spec.name
    if type(name) ~= "string" or name == "" then
      fail_("a profile entry has no name")
    end
    check_free(name)
    if spec.members ~= nil then
      fail_("'" .. name .. "' has members; a profile cannot register a bundle")
    end
    if spec.make == nil and spec.filter == nil and spec.filters == nil then
      fail_("'" .. name .. "' has no make(), filter or filters")
    end
    specs[name] = spec
    origins[spec] = "profile"
    segment_of[spec] = segment
    segments[segment] = segments[segment] or {}
    table.insert(segments[segment], spec)
  end

  -- The registry names of a segment in order: entries, and the members of its
  -- bundles. A bundle's own name is not one of them.
  function registry:names(segment)
    local out = {}
    for _, spec in ipairs(segments[segment] or {}) do
      if spec.members then
        for _, member in ipairs(spec.members) do
          table.insert(out, spec.name .. "/" .. member.name)
        end
      else
        table.insert(out, spec.name)
      end
    end
    return out
  end

  function registry:rows(order)
    local rows = pandoc.List({})
    for _, segment in ipairs(order) do
      for _, spec in ipairs(segments[segment] or {}) do
        if spec.members then
          for _, member in ipairs(spec.members) do
            rows:insert({ name = spec.name .. "/" .. member.name, kind = "member",
              segment = segment, parent = spec.name, origin = origins[spec] })
          end
        else
          rows:insert({ name = spec.name, kind = "entry", segment = segment,
            origin = origins[spec] })
        end
      end
    end
    return rows
  end

  -- Turns a list of registry names into items `{ spec, members? }`.
  -- Consecutive members of one bundle become one item, so they keep their
  -- single traversal. A name list may drop members but not reorder or split a
  -- bundle.
  function registry:resolve(names, segment)
    local items, seen, emitted = {}, {}, {}
    local current
    for _, name in ipairs(names) do
      if seen[name] then
        fail_("'" .. name .. "' is named twice")
      end
      seen[name] = true
      local m = members[name]
      local spec = m and m.spec or specs[name]
      if spec == nil then
        fail_("unknown name '" .. name .. "'")
      end
      if m == nil and spec.members then
        fail_("'" .. name .. "' is a bundle; name its members")
      end
      if segment_of[spec] ~= segment then
        fail_("'" .. name .. "' belongs to segment '" .. segment_of[spec]
          .. "', not '" .. segment .. "'")
      end
      if m == nil then
        current = nil
        table.insert(items, { spec = spec })
      elseif current and current.spec == spec then
        if m.index < current.last then
          fail_("'" .. name .. "' is out of the order of its bundle")
        end
        current.last = m.index
        table.insert(current.members, m.member)
      else
        if emitted[spec] then
          fail_("'" .. name .. "' is not adjacent to the other members of its bundle")
        end
        emitted[spec] = true
        current = { spec = spec, members = { m.member }, last = m.index }
        table.insert(items, current)
      end
    end
    return items
  end

  -- `chosen` is the list of member specs of a bundle (nil for all of them).
  function registry:materialize(spec, chosen, origin)
    local function build(value, label)
      if value.make then
        return value.make()
      elseif origin == "profile" then
        return value.filter or value.filters
      end
      fail_("'" .. label .. "' has no make()")
    end
    local built
    if spec.members then
      local filters = {}
      for _, member in ipairs(chosen or spec.members) do
        table.insert(filters, build(member, spec.name .. "/" .. tostring(member.name)))
      end
      built = spec.combine(filters)
    else
      built = build(spec, spec.name)
    end
    local entry = {
      name = spec.display_name or spec.name,
      flags = spec.flags,
      traverser = spec.traverser,
      print_ast = spec.print_ast,
    }
    if spec.plural or (not spec.make and spec.filters) then
      entry.filters = built
    else
      entry.filter = built
    end
    return entry
  end

  function registry:materialize_all(items)
    local entries = {}
    for _, item in ipairs(items) do
      table.insert(entries, self:materialize(item.spec, item.members, origins[item.spec]))
    end
    return entries
  end

  return registry
end

return new_registry
