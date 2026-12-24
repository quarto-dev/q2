-- Appends one mark per entry point to the paragraph that asks for marks, so the
-- rendered text shows the order in which the entry points ran.
local count = 0
return {
  Para = function(el)
    if el.content[1] and el.content[1].text == "Marks:" then
      count = count + 1
      el.content:insert(pandoc.Str(" mark" .. count .. "-" .. #el.content))
      return el
    end
  end
}
