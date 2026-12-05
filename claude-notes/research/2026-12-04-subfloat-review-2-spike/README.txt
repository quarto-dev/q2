Scratch material for claude-notes/research/2026-12-04-subfloat-plan-review-2.md. Not tests.

hand-written/        h1..h5: hand-written subfigure and subtable divs; p1, p2: image promotion cases.
                     Render each with `quarto render X.qmd --to html` and `q2 render X.qmd --to html` in separate
                     copies of the directory (a.png and b.png: any 1x1 PNG), then `python3 -I ex.py X.html`
                     prints float ids, captions and resolved reference text.
                     scan.py counts divs with an id that contain other fig-/tbl-/lst- ids (a rough blast-radius scan).
mixed-kind/          c1..c8: mixed-kind nesting cases (table in figure, figure in table, listing, theorem or
                     callout wrapper, custom float, three deep, id-less image, two tables in a tbl- div).
typst-latex-docx/    f1, t1, h1, h2, n1 and their make_fixtures.py, dx.py (docx text dumper), frt.lua.
user-filter/         dump.lua, dump2.lua, fig.qmd, w.lua, w.qmd: user-filter probes for float node fields.
agent-*.txt          the raw findings of the five sonnet sub-agents (read-only, hand-checked where the note says so).

Quarto 1 used: dev build 99.9.9 (356c17c1b) on PATH, and Positron's 1.11.9. q2: 0.47.0.
