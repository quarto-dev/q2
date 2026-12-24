-- Compile every .lua file named in the file list given as the first argument.
-- Run as `pandoc lua scripts/ci/check-lua-syntax.lua <list>`, which works on
-- every platform without a `luac`.
local failed = 0
for name in io.lines(arg[1]) do
  local ok, err = loadfile(name)
  if not ok then
    io.stderr:write(err, "\n")
    failed = failed + 1
  end
end
os.exit(failed == 0 and 0 or 1)
