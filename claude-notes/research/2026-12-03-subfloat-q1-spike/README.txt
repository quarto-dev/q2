Scripts for the Q1 spike in ../2026-12-03-subfloat-q1-measurements.qmd. Plain scripts, not tests.

  python3 -I make_fixtures.py <dir>            write 11 notebooks (j*) and 6 knitr documents (k*) into <dir>
  ./render_all.sh <label> <copy-of-dir> <cmd>  render every fixture with <cmd> (a quarto or q2 binary)
  python3 -I compare.py <root>                 <root>/q1 and <root>/q2 hold the two renders; prints ids, captions, refs

Quarto 1 used: the 1.11.9 bundled in Positron (Contents/Resources/app/quarto/bin/quarto). q2: 0.47.0 on PATH.
Notebook fixtures carry stored outputs only, so no kernel runs. The knitr documents run R.
