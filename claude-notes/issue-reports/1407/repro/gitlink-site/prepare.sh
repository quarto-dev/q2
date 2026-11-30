#!/bin/sh
# Copy the locally cloned quarto-gitlink (external-sources/ is gitignored)
# into _extensions/. With GITLINK_POLYFILL=1, prepend a stub
# pandoc.utils.references that knows only `knuth84`.
set -e
mkdir -p _extensions/gitlink
cp -R ../../../../../external-sources/quarto-gitlink/_extensions/gitlink/. _extensions/gitlink/
if [ "$GITLINK_POLYFILL" = 1 ]; then
  { printf 'pandoc.utils.references = pandoc.utils.references or function() return {{id="knuth84"}} end\n'
    cat _extensions/gitlink/gitlink.lua; } > _extensions/gitlink/gitlink.lua.tmp
  mv _extensions/gitlink/gitlink.lua.tmp _extensions/gitlink/gitlink.lua
fi
