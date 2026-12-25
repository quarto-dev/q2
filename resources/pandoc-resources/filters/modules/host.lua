-- host.lua
--
-- What a filter may ask of its host, through `_quarto.host`: `mode(name)` and
-- `service(name)`. The names are those of profile_contract.lua. The loader
-- fills this from the host profile; a consumer that never loads the loader gets
-- the defaults. See CONTRACT.md.

-- the modes and services of the profile, once the loader has configured them
local modes, services = {}, {}

-- Quarto 1's default for `inline_css`: move the rules of the HTML's <style>
-- blocks onto the elements they match, with the `juice` package.
local function juice_inline_css(htmltext)
  return pandoc.system.with_temporary_directory('juice', function(tmpdir)
    -- replace any long data uris with uuids
    local data_uri_uuid = '273dae7e-3633-4385-9b0c-203d2d7a2d37'
    local data_uris = {}
    local data_uri_regex = 'data:image/[a-z]+;base64,[a-zA-Z0-9+/]+=*'
    htmltext = htmltext:gsub(data_uri_regex, function(data_uri)
      -- juice truncates around 15k characters; let's guard any over 2000 characters
      if #data_uri > 2000 then
        table.insert(data_uris, data_uri)
        return data_uri_uuid
      else
        return data_uri
      end
    end)
    local juice_in = pandoc.path.join({tmpdir, 'juice-in.html'})
    local jin = assert(io.open(juice_in, 'w'))
    jin:write(htmltext)
    jin:flush()
    local quarto_path = quarto.config.cli_path()
    local juice_script = pandoc.path.join({os.getenv('QUARTO_SHARE_PATH'), 'scripts', 'juice.ts'})
    local ok, content = pcall(pandoc.pipe, quarto_path, {'run', juice_script, juice_in}, '')
    if not ok then
      quarto.log.error('Running juice failed: ' .. tostring(content))
      return htmltext
    end
    local index = 1
    content = content:gsub(data_uri_uuid:gsub('-', '%%-'), function(_)
      local data_uri = data_uris[index]
      index = index + 1
      return data_uri
    end)
    return content
  end)
end

local default_services = {
  inline_css = juice_inline_css,
}

local host = {}

-- The modes without a profile, derived as Quarto 1 decides them.
function host.default_modes()
  return {
    crossref_numbering = param("enable-crossref", true) and "internal" or "off",
  }
end

function host.mode(name)
  local value = modes[name] or host.default_modes()[name]
  if value == nil then
    assert(false, "quarto-host-profile: unknown mode '" .. tostring(name) .. "'")
  end
  return value
end

function host.service(name)
  local value = services[name] or default_services[name]
  if value == nil then
    assert(false, "quarto-host-profile: unknown service '" .. tostring(name) .. "'")
  end
  return value
end

-- Called by the loader, with validated modes and services.
function host.configure(new_modes, new_services)
  modes, services = new_modes, new_services
end

return host
