#!/bin/bash
# usage: render_all.sh <tool-label> <dir> <cmd...>
label=$1; dir=$2; shift 2
cd "$dir" || exit 1
for f in j*.ipynb k*.qmd; do
  n=${f%.*}
  "$@" render "$f" --to html > "$n.log" 2>&1
  echo "$n exit=$?" >> render-summary.txt
done
echo ALLDONE >> render-summary.txt
