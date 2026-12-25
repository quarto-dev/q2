-- Row 15 evidence: formatNumberOption equals Q1's when order.chapter is unset.
-- usage: pandoc lua row15-format-number-option.lua <q1 crossref/format.lua> <q2 crossref/format.lua>
local q1_path, q2_path = arg[1], arg[2]
local function load_variant(path)
  local cfg = { crossref = { maxHeading = 1, startAppendix = nil }, opts = {} }
  local env = setmetatable({
    crossref = cfg.crossref,
    crossrefOption = function(name, default)
      local v = cfg.opts[name]
      if v == nil then return default end
      return v
    end,
    stringToInlines = function(s) return pandoc.Inlines({ pandoc.Str(s) }) end,
    split = function(s, sep) local t = {} for p in s:gmatch("[^" .. sep .. "]+") do t[#t+1] = p end return t end,
    toRoman = function(n, lower) local r = "R" .. n; return lower and r:lower() or r end,
    tprepend = function(t, vals) for i = #vals, 1, -1 do table.insert(t, 1, vals[i]) end end,
    formatChapterIndex = function(i) return tostring(i) end,
  }, { __index = _G })
  local f = assert(io.open(path)); local src = f:read("a"); f:close()
  assert(load(src, path, "t", env))()
  return env, cfg
end
local q1, c1 = load_variant(q1_path)
local q2, c2 = load_variant(q2_path)

local function show(r) return pandoc.utils.stringify(r) end
local styles = { "arabic", "alpha a", "alpha A", "roman", "roman i", "custom" }
local n, bad = 0, 0
local function both(setter) setter(c1); setter(c2) end
for _, chapters in ipairs({ false, true }) do
 for _, alpha in ipairs({ false, true }) do
  for _, sa in ipairs({ "nil", 3 }) do
   for _, mh in ipairs({ 1, 2 }) do
    for _, sec in ipairs({ "nil", "z", "s1", "s3", "s5" }) do
     for _, style in ipairs(styles) do
      for num = 1, 4 do
        local function setter(c)
          c.opts.chapters = chapters
          c.opts["chapters-alpha"] = alpha
          c.opts["fig-labels"] = style == "custom" and pandoc.Inlines({pandoc.Str("A"), pandoc.Space(), pandoc.Str("B")}) or pandoc.Inlines({ pandoc.Str(style) })
          if style == "custom" then c.opts["fig-labels"] = { pandoc.Inlines{pandoc.Str("A")}, pandoc.Inlines{pandoc.Str("B")} } end
          if sa == "nil" then c.crossref.startAppendix = nil else c.crossref.startAppendix = sa end
          c.crossref.maxHeading = mh
        end
        both(setter)
        local section = ({ nil, z = {0}, s1 = {1}, s3 = {3}, s5 = {5} })[sec]
        local order = { order = num, section = section }
        local ok1, r1 = pcall(q1.formatNumberOption, "fig", order)
        local ok2, r2 = pcall(q2.formatNumberOption, "fig", { order = num, section = section })
        local s1 = ok1 and show(r1) or ("ERR " .. tostring(r1):gsub("^.-:%d+: ", ""))
        local s2 = ok2 and show(r2) or ("ERR " .. tostring(r2):gsub("^.-:%d+: ", ""))
        n = n + 1
        if s1:sub(1,3)=="ERR" then errs=(errs or 0)+1 end
        if s1 ~= s2 then bad = bad + 1; print("DIFF", chapters, alpha, sa, mh, sec, style, num, s1, s2) end
      end
     end
    end
   end
  end
 end
end
print("errors in Q1 side:", errs or 0)
print(("unset order.chapter: %d cases, %d differ"):format(n, bad))

-- informational: with order.chapter set, the patched function uses it
c2.opts.chapters = false; c2.opts["fig-labels"] = pandoc.Inlines{pandoc.Str("arabic")}
print("chapter='2', num=3 ->", show(q2.formatNumberOption("fig", { order = 3, section = {9}, chapter = "2" })))
print("chapter='A', num=1 ->", show(q2.formatNumberOption("fig", { order = 1, section = {9}, chapter = "A" })))
c1.opts.chapters = false; c1.opts["fig-labels"] = pandoc.Inlines{pandoc.Str("arabic")}
print("Q1 ignores order.chapter ->", show(q1.formatNumberOption("fig", { order = 3, section = {9}, chapter = "2" })))
os.exit(bad == 0 and 0 or 1)
