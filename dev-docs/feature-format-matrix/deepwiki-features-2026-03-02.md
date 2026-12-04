# DeepWiki extract (2026-03-02): general-purpose Quarto 1 features implemented for LaTeX, evaluated for Typst
Source: https://deepwiki.com/search/please-enumerate-all-generalpu_1af56d55-a659-4fb7-9baf-f20dddb4c075
Caveats: DeepWiki's answer about Quarto 1 source (quarto-cli). The follow-up question ("what about lot and lof? anything else you might have missed?") returned no answer text in the extract. Typst statuses are DeepWiki's claims about Q1, not q2.
Format: n. feature | Q1 LaTeX mechanism | Q1 Typst status (DeepWiki)
1. Cross-refs: floats/figures/tables/listings | FloatRefTarget -> figure/table/codelisting envs + \label | full
2. Equation cross-refs | equation env + \label | full
3. Theorems (thm,lem,cor,prp,cnj,def,exm,exr,alg) | amsthm-style envs | full (theorion pkg, 4 styles)
4. Proofs, remarks, solutions | proof/remark/solution envs | partial (generic fallback)
5. Callouts (note,warning,important,tip,caution; appearance default/simple; crossref-able callouts) | tcolorbox + counters | full
6. Margin content (.column-margin, .aside) | marginnote/sidenotes | full (marginalia)
6b. reference-location: margin (footnotes -> sidenotes) | \footnote -> \sidenote post-proc | full
7. Full-width/wide content (column-screen, column-page, *-inset, body-outset) | figure*/table* | full (wideblock)
8. Margin figures and margin tables | marginfigure/margintable | full
9. Caption location (cap-location, fig-cap-loc, tbl-cap-loc; margin -> sidecaption) | KOMA options | full
10. Panel layouts (multi-column figure/table grids, subcaptions) | minipage + \subcaption | full (grid)
11. Margin citations (citation-location: margin; citeproc/biblatex/natbib) | bibentry/marginfix/biblatex | full
12. Landscape pages | pdflscape | full (page flipped)
13. Code annotations (circled numbers) | TikZ post-processor | partial
14. Code filename (filename attr) | DecoratedCodeBlock -> codelisting + caption | not implemented
15. Panel tabsets | flattened to level-4 headings | fallback with warning
16. Section numbering (number-sections, number-depth) | Pandoc native | full
17. Heading level auto-shift (shift-heading-level-by) | -1 when number-sections and no H1 | full
18. Code block border/background (code-block-border-left, code-block-bg) | tcolorbox + Shaded redefinition | not mapped
19. ANSI colors in code output | \textcolor{QuartoInternalColorN} | not implemented
20. Figure alignment (fig-align) | center/hfill raw | full
21. Figure caption footnote extraction | captionFootnoteLineProcessor | not implemented
22. Longtable counter fix | post-processor decrement | n/a
23. Side-by-side table sidenote handling | tableSidenoteProcessor | n/a
24. PDF standard conformance (pdf-standard: PDF/A, PDF/UA, PDF/X; pdf-version) | pdfstandard variables | not implemented
25. KOMA-Script document class defaults (scrartcl, DIV=11, numbers=noendperiod, KOMAoption) | format-pdf.ts | n/a
26. Brand YAML integration | colors via metaInjectLatex (limited) | richer
27. CSS property translation for table cells/spans | n/a | Typst-only
Not listed by DeepWiki but raised by the user as likely misses: list of figures / list of tables (lof, lot).
Architecture note: Q1 LaTeX features rely on .tex post-processing (pdfLatexPostProcessor); Typst is Lua-filter-only.
