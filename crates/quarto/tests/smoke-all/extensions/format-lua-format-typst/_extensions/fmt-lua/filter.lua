-- Quarto 1 sets FORMAT to the bare Pandoc writer name, so in the extension
-- format `fmt-lua-typst` this filter sees `typst`, and the common idiom
-- `FORMAT == 'typst'` matches (bd-an083eqw).
function Str(elem)
  if elem.text == "FORMAT-PLACEHOLDER" then
    if FORMAT == "typst" then
      return pandoc.Str("FORMAT-IS-TYPST")
    end
    return pandoc.Str("FORMAT-IS-" .. FORMAT)
  end
end
