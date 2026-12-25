---
title: '06a - Census and interference screen'
date: 2026-12-01
description: 'Builds and runs the two measurements the pruning loop needs before it starts: a census of which registry entries run and change the document on the replay corpus, and a four-signal interference screen that lists where Lua filters redo or undo Rust''s earlier work.'
status: draft
id: "6a"
depends-on: ["4a", "5", "3b", "4b", "10"]
files: ["crates/quarto-core/src/pandoc_filters/image_alt_encode.rs"]
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2, for the verdicts it feeds to the ledger (they edit q2\'s profile), and the shared repo on a throwaway
branch, for the census probe inside the bundle\'s combine (decision 126). The probe is never landed. Durable pieces are re-landed
on the real branches.
**Starts when done:** [04a replay mode](04a-replay-mode.md), [05 bundle splitting](05-bundle-splitting.md),
[03b registry and profile seam, q2 side](03b-seam-q2-side.md), [04b corpus](04b-corpus.md) (it writes `corpus-manifest.json`, decision 135), [10 final assembly](10-final-assembly.md) (decision 94)
**Blocks:** [06b](06b-leave-one-out.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [4a](04a-replay-mode.md): replay mode to run the census over the recordings.
- [5](05-bundle-splitting.md): the declarative registry for member-level screening.
- [3b](03b-seam-q2-side.md): the profile and ledger seam on the q2 side.
- [4b](04b-corpus.md): the corpus and `corpus-manifest.json`.
- [10](10-final-assembly.md): the final assembly landed first, since pruning starts after it (decision 94).

## Future experiment

Decision 171: this plan is not part of the epic's completion. If it runs, it starts from `main` and lands in its own PR.

## Done when

the census has run over the committed recordings (and over every fixture that [04b](04b-corpus.md) added, including its latex and beamer recordings) and its
counts are recorded, the census wrapper passes its test specification, the four-signal interference screen has run at member level
(58 members in the earlier registry) and its calibration results are recorded below, and the flagged-entry list is handed to the
user\'s Tier 2 sessions. Evidence to record: the q2 commit SHA and the repo tip SHA the run used, the `corpus_id` of the recording
set, and the census counts.

Dependents rely on: plan [6b](06b-leave-one-out.md), the census counts and the flagged-entry list.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 37: Row 9 mechanism: split `resourceRefs()` into two members.
- 43: The census and signal 4 move from plan 04 to plan 06.
- 76: `removed` needs a run on a reachable fixture.
- 94: Plans 06a and 06b start after plan 10.
- 126: The census writes `census.jsonl`; the loop driver writes `reach`.
- 135: Plan 04b\'s cached smoke set is a breadth check only.
- 165: The TeX family (latex and beamer; pdf shares latex\'s pandoc leg) joins the oracle, so the census and the member-level screen run over its recordings.
- 164: Nothing that landed on q2 main is assumed Q1-safe; the screen\'s output feeds the ledger only, and a flagged q2-originated patch is reported to the user for plan 08a\'s analysis, never dismissed as safe.

## Overview

This is the first half of the pruning work. The second half, the leave-one-out loop that edits q2\'s profile
and writes the ledger, is [plan 06b](06b-leave-one-out.md). Neither half gates the repo\'s first push; the
loop runs after plan 03b because it edits only q2\'s profile, so it runs after plan 10 (decision 94).

### Goal

Find a near-minimum list of Q1\'s Lua filters for q2\'s profile such that q2\'s tests still run for
all non-HTML formats, the TeX family included (decision 165) (pandoc HTML output is excluded: q2 generates HTML itself and the
compatibility mode is not exposed), and Q1\'s own tests still run on Q1\'s default list. It does not
need to be a clean job; it is a spike. Its output is the outline of what q2 needs.

Because the list lives in q2\'s profile, pruning changes no shared file. That is one of the design\'s
benefits: the shared repo is not edited for q2\'s sake, and Q1 is untouched by construction.

### Rules of the unattended running that apply here

The full list is in [plan 06b](06b-leave-one-out.md). These apply to the census and the screen:

- Never edit Rust or Q1\'s default list; never push. Commit per accepted batch on the spike branch.
- If more trace data is needed, stop and land it as a separate foundational commit (epic rule).
- Tell any forked agent not to spawn sub-agents.
- Budget: the census takes about one minute and needs no agent (plan 06b, "Cost").

Dependency: the census needs plan 04a\'s trace commit (the request-manifest trace commit), so this plan cannot
start before that commit lands.

## Census and interference screen (decision 43)

The census and signal 4 live in this plan (decision 43). The census wraps every registry entry (plan 03a\'s registry) to hash the
document before and after it runs, optionally on top of `QUARTO_TRACE_FILTERS`, and records entries that never change it;
state-only entries (the init group) are not no-ops by this measure, and leave-one-out in plan 06b catches them. Signal 4 needs
plan 05\'s member names. The census method is the specification in plan 04a\'s "Trace additions"; the interference method and
signal 4 are specified in this plan, below; this plan builds and runs both and carries the checklist items, after plans 05 and 03b
and before the leave-one-out loop. Neither gates the push.

## Test specification (first)

- [ ] **Census no-op flag.** A synthetic entry that provably changes nothing is flagged a no-op; one that changes
  a node is not.
- [ ] **Census output and the bundle probe (decision 126).** On a synthetic bundle of two members where only the first runs, `census.jsonl` has one line per (entry, fixture, format) with the seven fields (`member` null), the bundle's line, and a line per member with `member` set and a per-member `ran` that is true for the first member and false for the second; a plain entry has no per-member lines.
- [ ] **Name mapping.** `normalize-combine-2` maps to itself (a suffix-strip regexp would mis-attribute it); a
  plural `filters=` entry maps `display_name .. "-" .. j`; the second occurrence of "manuscript filtering"
  maps to the second list element (the three rules under the census item below).
- [ ] **Calibration of the screen.** On `engine_escape`, authors-twice and the Para image handler: signal 2 flags
  `engine_escape` at member level (the member name of its bundle entry, `<bundle>/<member>`; record the name the first run
  flags), and signal 4 flags authors-twice and the Para handler (the Para handler needs
  the un-respelled `imx`-style fixture). Anything extra is a new review candidate.

## Definitions the ledger and the loop use (decision 76)

- **`reach`** means "the entry ran in a trace on a q2-reachable fixture" (values `q2`, `synthetic`, `none`; the column is defined in
  plan 03b\'s ledger schema, null at bootstrap, and plan 06b\'s loop driver fills it). It does not mean "removal changed output". If it did, an entry that runs and
  changes nothing would satisfy it vacuously.
- **Census columns** are "ran", "changed AST" and "changed output", separate. The `formats` column check in
  plan 06b ("valid per format only if the trace shows the entry self-gated") needs a column the census does not
  record: it records ran and changed, not whether an entry returned `{}` on a mismatch. Which column that check
  reads is open (see "Open design questions").
- A bundle is one traced element and gets one `ran`/`changed` value, but its members get a per-member `ran` from a probe the census wrapper places inside the bundle's combine (decision 126); only leave-one-out ([plan 06b](06b-leave-one-out.md)) evidences their `changed` effect.
- **Census output (decision 126).** One JSONL file, `census.jsonl` in the census out-dir, one object per entry, fixture and format, plus one per bundle member: `{entry, member, fixture, format, ran, changed_ast, changed_output}`. `member` is null on an entry's line; the three flags are boolean on an entry's line, and `changed_ast` and `changed_output` are null on a member's line (only leave-one-out evidences a member's effect). The census writes `06-evidence/census.jsonl` beside this plan (decision 126). The census does not write the ledger: plan 06b's loop driver derives each ledger `reach` by joining this file with plan 04b's fixture `class` (`q2` if the entry ran on a `q2-reachable` fixture, `synthetic` if it ran only on `synthetic` ones, `none` otherwise).

## Checklist

- [ ] **Census.** Wrap every registry entry (plan 03a\'s registry; plan 05\'s dump `list` carries `display_name` and `plural`) to
  hash the document before and after it runs, optionally on top of `QUARTO_TRACE_FILTERS`; record entries that never change it,
  with "ran", "changed AST" and "changed output" as separate columns. State-only entries (the init group) are not no-ops by this
  measure; leave-one-out catches them. Test: a synthetic entry that provably changes nothing is flagged a no-op; one that changes
  a node is not. The trace names are runtime display names, not registry names, so the wrapper maps them with three rules: match
  `display_name` exactly first, and only then `display_name .. "-" .. j` for entries with `plural = true` (a suffix-strip regexp
  mis-attributes the real names `normalize-combine-2`, `normalize-combined-1` and `finalize-combined-1`; test:
  `normalize-combine-2` maps to itself); the duplicate "manuscript filtering" (`main.lua:654` and `658`) shares one display name,
  so key on list position (the nth occurrence is the nth list element); and a bundle is one traced element, so its members get a
  per-member `ran` from the probe in the bundle's combine (decision 126) but no `changed` value (only leave-one-out evidences a
  member's effect). The census needs plan 04a\'s trace commit (the request-manifest trace commit of plan 04a), so this census
  depends on that commit; `pre-ast` (the vault artifact) and `quarto2-wire-shim` appear in the trace but are not ledger names (the
  shim entries are registry names with `origin = "profile"` in the dump, plan 05 "Schemas", and classification skips them). A thin
  `QUARTO_TRACE_FILTERS` census over the 24 baseline recordings reproduced plan 04a\'s counts at the branch baseline: 75 names ran and 18 changed the AST (18 s
  for 24 traced replays). Re-measure on the rebased tree and over the latex and beamer recordings, because the TeX family now runs through the shim\'s LaTeX routing and its counts are not in these numbers.
- [ ] **Interference screen**, four signals; signal 4 (member-level leave-one-out output diff) needs plan 05\'s
  member names. Calibrate on `engine_escape`, authors-twice and the Para image handler: it flags `engine_escape`
  by signal 2 (at member level, as above), and authors-twice and the Para handler by signal 4 (the Para handler needs the
  un-respelled `imx`-style fixture). Record the calibration results here.
- [ ] Run signal 4 at member level on the corpus of record (the committed recordings plus plan 04b\'s additions, latex and beamer included, so the shim\'s LaTeX branches are screened) and record the
  flagged candidates below. (The registry has 58 members at v1.11.6; re-count at the pinned head. An earlier by-hand run covered 35
  members on a 98-recording scratch corpus; it is not reproducible and nothing asserts it.)
- [ ] Hand the interference list, with each flagged entry\'s two goldens ("with" and "without"), to the user\'s Tier 2
  sessions; the screen only produces the list.

## Finding interference points (method; partly run)

A golden produced by the full Q1 list is wrong wherever a Lua filter interferes with Rust\'s earlier work
(double-wrapping, renumbering; the `engine_escape` and authors-twice cases are examples). A four-signal
screen per entry per corpus document needs no prior answer, using per-entry ASTs from the Lua trace and
per-stage Rust ASTs from the #1271 trace:

1. **Non-idempotence:** duplicate the entry in the replay list; a second-run change means it redoes work
   (the signature of "authors normalized twice").
2. **Leaf-content rewrite:** flag entries whose diff modifies the text of a leaf present verbatim in the
   AST Rust handed over (`Str`, `Code`, `CodeBlock`, `RawBlock`, `Meta` scalars) instead of wrapping or
   adding nodes, which catches `engine_escape` (pampa leaves doubled-brace text literal per Q-2-50 and
   the Lua rewrites it).
3. **Rust twin:** diff each Rust stage to get the node types and `Meta` keys it changes, and list Lua
   entries whose diffs touch the same ones.

Calibrate on `engine_escape`, authors-twice and the Para image handler. **Signals 1 and 2 flag only `engine_escape`** (verified by
running them by hand on the 24 recordings plus seven new ones, before plan 05 named members; that run found it only at bundle
level, through `pre-combined-figures-theorems-etc`, so re-run it at member level here). Duplicating `normalize` changes nothing on its second run, so
authors-twice is not caught by signal 1; the Para image handler wraps nodes instead of rewriting a leaf, so it is not caught by
signal 2. Signal 3 (a shared `Meta` key or node type) would catch both by reading, and a **member-level leave-one-out output
diff** catches both without the Rust trace; the screen gains it as **signal 4**. Signal 1 also has Lua-internal false positives
(`crossref-combineFilters` counters, `finalize-dependencies`, `post-render-html-fixups`, `post-render-typst-fixups`,
`pre-bibliography-formats`) and cannot test `normalize-capture-reader-state` (a duplicate makes pandoc fail). The Para image
handler is the `Para` handler in `quarto-pre/parsefiguredivs.lua:617` (via `discoverFigure` and `discoverLinkedFigure`, a member
of `normalize-combine-2`); it treats a paragraph holding only an image with alt text as an implicit figure captioned by the alt,
and it is dormant on normal q2 input because `image_alt_encode.rs` respells the alt as `fig-alt` first, so a calibration fixture
must bypass that respelling (edit the recorded input, as the `imx` fixture did). Anything extra the screen flags is a new review
candidate. For each flagged entry produce two goldens, "with" and "without", and record the verdict in the `side` column of the ledger (plan 03b defines it:
`rust`, `lua`, `undecided`, `rust-relies-on-lua`); for `side = rust` the expected output is the "without" golden. **Which side is right is
the user\'s decision per flagged entry**, in the separate sessions; the screen only produces the list.

## The screen has four signals

**Signal 4.** The interference screen gains a fourth signal: drop each bundle member in turn, replay the corpus and diff the
output. It needs no Rust trace and catches the two calibration targets that signals 1 and 2 miss. It ranks candidates; it does not
decide interference, because any entry that does needed work also changes output when removed. Its limits: the Para image handler
shows only on an un-respelled input, and at Q1\'s head the typst output is identical with and without `normalize`, so for authors
it shows only a docx `custom.xml` difference.



The screen has four signals (plan 04a\'s trace sections and the method above), so the interference list that fills `side` includes
the member-level leave-one-out diff. Run by hand (35 members, on a 98-recording scratch corpus, not the 24 committed recordings;
the earlier registry has 58 members, so rerun it when plan 05 lands), signal 4 flags three candidates beyond the calibration
targets, for the user\'s Tier 2 sessions: `docx_callout_and_table_fixup` (7 outputs: callouts, subfloat, cw, lp and synthetic
docx), `table_classes` (4: executed-cell `tbl-cap` fixtures and one `tbl-colwidths` fixture) and `line_numbers` (1: `t2-ln-typst`,
the same fixture `engine_escape` flags). It also shows that the author step\'s visible contribution is `biblio-config` (50 docx
and pptx `custom.xml` differences), while `labels` changes nothing because Rust supplies it, and that with Q1\'s head
`authors.lua` the author-normalization sub-step changes no output on that corpus. Many members show zero because the corpus has no
book fixture, which is a corpus gap, not inertness. The row 9 split (decision 37) adds the members
`init-metadata-resource-refs/resource_refs_image` (q2 drops it) and `init-metadata-resource-refs/resource_refs_raw` (q2 keeps it);
the ledger uses those names, and the book fixture of plan 04b is what makes them testable.

## Open design questions

Beyond the remaining Tier 2 and interference rulings, which are the user\'s, one question is open: the `formats` check in plan 06b
says a per-format removal is valid "only if the trace shows the entry self-gated", but the census columns (ran, changed AST,
changed output) do not record whether an entry returned `{}` on a mismatch (about 16 `post-render-*` constructors do). Decide
which column the check reads, or add a "self-gated" column to the census.
