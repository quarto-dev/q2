---
title: "Remark and solution blocks"
date: 2026-12-16
status: done
description: "Sugar .remark/.solution and rem-/sol- divs into Proof nodes so they get Q1's labels and numbers, and stop crashing non-HTML renders."
---

Strand: bd-igafiaxw. Found while reviewing PR 1476 (GH 1473).

## Overview

`ProofSugarTransform` only knows `.proof`. As a result:

- `.remark` / `.solution` divs render in HTML as bare divs with no label.
- A div with a `rem-` or `sol-` id is claimed by `FloatRefTargetSugarTransform`
  as a *float*. References resolve ("Remark 1"), but the Lua filters crash on
  the float (no caption) for LaTeX, Typst and docx: `floatreftarget.lua:142:
  attempt to concatenate a nil value`. Reproduced on released 2.0.53.

Quarto 1 (`customnodes/proof.lua`, `quarto-pre/parseblockreftargets.lua`)
treats proof, remark and solution as one `Proof` node with a `type`:

- A div is a proof-like block if its id prefix names the `prf`, `rem` or
  `sol` category, or if it has a `.proof` / `.remark` / `.solution` class.
- The type comes from the id when the id has a crossref prefix, otherwise
  from the class. The class is removed.
- The title is the `name` attribute, or else the first header.
- HTML: `<div id class="proof remark"><p><span class="proof-title"><em>Remark
  1</em> (Name). </span>Body</p></div>`. The label word is
  `environment-<type>-title`; the number comes only with a crossref id. If the
  first block is not a non-empty paragraph, the span goes in a paragraph of
  its own.

## Decisions

- Match Q1's HTML shape for `.proof` too (`<em>Proof</em> (Name).` inside
  `span.proof-title`). q2 rendered `<em>Name.</em>`, which drops the word
  "Proof". No note recorded this divergence as deliberate.
- `prf-` ids are out of scope: `prf` is not in q2's `BUILTINS` registry.

## Findings during implementation

- docx: q2 runs the Lua chain with `crossref-numbering: external`, so Q1's
  index is never built and `proof.lua` found no number. The shim's
  `route_proof` now registers q2's order in `crossref.index.entries`.
- LaTeX: Q1 sets `crossref.using_theorems` when it parses the Div; the shim
  replaces that parse, so `route_proof` sets it (else `refremark` is
  undefined).
- Typst: references to a numbered remark fail ("cannot reference block"):
  the vendored `proof.lua` (v1.11.6) predates upstream's Typst proof
  rendering (quarto-cli #14312, v1.11.7). Filed separately; before this
  change the render crashed earlier anyway.
- HTML: a header inside a Div *with an id* is wrapped in a `<section>` before
  the sugar runs, so the title is lost (theorems too; pre-existing on 2.0.53).
  Filed separately.

## Work items

- [x] `proof.rs`: recognize remark/solution classes and rem/sol ids (registry);
      strip the type classes; set `type`; for rem/sol ids set
      `ref_type`/`kind`/`identifier` so the indexer numbers them
- [x] `crossref_render.rs` `render_proof`: Q1 shape, localized env title,
      number from `order`
- [x] Preview `Proof.tsx`: mirror the new shape
- [x] Check LaTeX / Typst / docx through the Lua route (numbered + unnumbered)
- [x] Tests: unit (sugar), render (HTML shape), integration (non-HTML no crash)
