function Pandoc(doc)
  local colour = quarto.brand.get_color_css('light', 'primary')
  doc.blocks:insert(pandoc.Para('PRIMARY=' .. tostring(colour)))
  return doc
end
