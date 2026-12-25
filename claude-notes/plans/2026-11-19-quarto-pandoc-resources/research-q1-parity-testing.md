---
title: 'Research: running Quarto 1 tests against the shared filters'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Records the recipe, found working once on 2026-10-05, for running Quarto 1 smoke tests against q2''s filters in a scratch quarto-cli checkout, the cheaper checks found since, and the oracles that already exist in q2, including the TeX tiers.'
status: draft  # Superseded by plan 07 (the fake-root recipe and its traps) for the Q1 recipe: this note symlinks `package/dist` and runs `tests/run-tests.sh`, both of which plan 07 shows do not work. Do not follow the recipe here.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Used by:** [04a replay mode](04a-replay-mode.md), [04b corpus](04b-corpus.md), [07.1](07.1-null-seam-rehearsal.md), [07.2](07.2-q1-proof-of-concept.md),
[01a repo seed](01a-repo-seed.md) (CI scope)

## Why

The epic\'s rule is that Q1\'s behavior must not change. The strongest evidence is Q1\'s own tests
running against the shared tree. The user\'s decision (2026-10-05): try a few Q1 tests now; they
work; it should be easy to verify that the final Q1 list leaves all tests green in Q1.

## Recipe (worked on 2026-10-05; not rerun)

Q1\'s tests use `QUARTO_SHARE_PATH=$QUARTO_ROOT/src/resources`, so overlaying the shared tree in a
scratch checkout works.

1. From `external-sources/quarto-cli`, make a scratch worktree at the tag: `git worktree add
   --detach <scratch>/q1-1.11.3 v1.11.3`. The check used `v1.11.3`; q2\'s pin is now `v1.11.6`, so
   use the pinned tag when re-running. (The main checkout was on the dev branch and dirty, and is
   now at `v1.11.5-1`, ahead 34, behind 264 of its origin.)
2. Link the gitignored build artifacts (deno, pandoc, `deno_cache`): `ln -s
   external-sources/quarto-cli/package/dist <scratch>/q1-1.11.3/package/dist`.
3. Overlay the filters: `rsync -a --delete resources/pandoc-filters/filters/
   <scratch>/q1-1.11.3/src/resources/filters/`, and the same for `pandoc/datadir/`.
4. Run a test: `cd <scratch>/q1-1.11.3/tests && QUARTO_TESTS_NO_CONFIG=1 ./run-tests.sh
   docs/smoke-all/<path>.qmd`.

Observed on 2026-10-05: a docx crossref smoke test
(`docs/smoke-all/crossrefs/callout/docx-callout-xref-1.qmd`) passed in about one second with the
spike\'s `main.lua`. A warning about a missing `.venv/bin/activate` is harmless. Clean up with
`git worktree remove` from `external-sources/quarto-cli`. A separate worktree at
`/Users/gordon/src/quarto-cli-v1.11.3` belongs to the user, not to this recipe. (An earlier version
of this recipe lived only in per-machine memory; it is recorded here because it is project
knowledge.)

## What Q1 has

- Smoke tests: `tests/docs/smoke-all/**/*.qmd`, run through `tests/run-tests.sh <path>`.
- luaunit tests: `tests/unit-lua/*.test.lua` (`luaunit.lua`, `mediabag`, `path`,
  `quarto-version-repr`, `typst-css`), listed explicitly in `LUA_TESTS` in
  `tests/smoke/lua-unit/lua-unit.test.ts` (three files; the fourth runs from its own `.test.ts`);
  they `require` filters and modules and mock the runtime globals they need.
- The CI `test-bundle` job builds and smoke-tests the packaged distribution (the only place the
  200-local limit shows); its cost was not measured. Q1\'s smoke buckets run on three operating
  systems from `.github/workflows/test-smokes.yml` (lines 500-583).

## Cheaper checks found since (verified)

- **luaunit runs without a Q1 build.** `pandoc lua` 3.13 with
  `LUA_PATH = tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;` ran the three listed
  files, with 2, 3 and 54 tests, all passing. This is the cheapest part of "Q1 stays green" and the
  natural CI candidate for the new repo.
- **A bundle check without Deno.** Concatenate the `-- [import]` blocks as `buildFilter` does and
  run `luac -p`. It reproduces the 200-local overflow in q2\'s patched `main.lua` and shows Q1
  v1.11.6 at 175.
- **The pandoc-pin check** (plan 01): the unmodified pandoc partials equal pandoc\'s own at each
  consumer\'s version.

## Oracles that already exist in q2

- **The recordings** (`crates/quarto-core/tests/fixtures/pandoc-recordings/`): frozen records of
  real native pandoc runs with byte-equal reference outputs; the identity mode in plan 04 replays
  them against the live share tree. They are an oracle for q2\'s own behavior, not for Q1.
- **The TeX oracle (on q2 main):** the Q1 LaTeX smoke tier at `crates/quarto/tests/smoke-all/tex/q1/`
  (a `manifest.toml` with 98 fixtures), the sibling manifests `tex/book/` and `tex/new/`, and the
  `tex_goldens` snapshots. Decision 165: the TeX family joins the oracle, so latex and beamer join the
  replay corpus, the census, leave-one-out and the Q1 differentials in addition to these. Reuse these
  fixtures for the TeX family instead of building a second corpus. TeX CI installs
  pinned TinyTeX, tectonic and `rsvg-convert` and runs under `QUARTO_REQUIRE_TEX=1`; nothing there
  runs against the Lua filters alone, so a shared-repo luaunit job would not duplicate it (both
  only install pandoc 3.13).
- q2 CI today runs `cargo xtask lint`, clippy and nextest; the filter-exercising integration tests
  are `pandoc_transport` (24 tests), `pandoc_goldens` (6) and `pandoc_shim` (53, plus `pandoc_shim_latex_crossref`), and no luaunit.

## Sharing fixtures with the subfloat draft plan

The draft plan\'s Phase 0 oracle (render with Q1 and q2, compare structure and numbers, skip without
R, Python or Julia) and this note\'s oracle (Q1\'s own tests against the shared Lua) have different
comparison rules. Share the `.qmd` fixtures and the scratch-checkout overlay recipe; keep the
comparison modes separate; tag each fixture with its engine requirement. The draft plan\'s first
item, finding how existing tests run Q1 as an oracle, is answered by this recipe
([subfloat note](research-subfloat-numbering-gap.md)).

## Candidate CI for the new repo, as facts

luaunit (pandoc 3.13 only, seconds; needs `tests/unit-lua` and luaunit\'s license text); the plan 03
registry-classification lint (`pandoc lua`, no Q1 dependency); the pandoc-pin check; the `luac -p`
bundle check; Q1 smoke subset (heavy: a quarto-cli checkout, Deno, `tests/run-tests.sh`, a built dev
Quarto, sometimes R, Python or TeX); a q2 golden replay (lives in q2, would need a cross-repo
trigger). **Settled (plan 01 and plan 07a):** the repo\'s CI runs luaunit, `luac -p`, the bundle check,
the classification and identity tests, the pin check and the contract guards; Q1 smoke tests and the
q2 replay run elsewhere (the local quarto-cli proof of concept, and q2\'s pull check).

## Questions

- **Which Q1 tests define "Q1 stays green"** for this epic: settled as luaunit (four files), the
  distribution build and `test-bundle`, and a before and after differential render of a smoke subset
  with an allow-list (plan 07a).
- **Are the format-specific smoke tests runnable here without R or Python engines?** Answered in plan
  08, "Evidence": about 1126 of 1487 `smoke-all` documents carry no engine marker (a heuristic count),
  and a differential recipe works in a real Q1 dev build (fake roots with `QUARTO_SHARE_PATH`; the
  scratch-worktree recipe above is superseded by it).
- **If Q1\'s tests cannot be the oracle,** the fallback from 2026-10-05 (run Q1\'s own pipeline over the
  same `.qmd` files with the default list versus the registry-order list and require identical output)
  is the differential method plan 07a uses.
- **Should the shared repo carry a script that does the overlay?** No: plan 07a\'s subtree adds replace
  the overlay in the proof of concept.
- **Cost and flakiness:** about 45 seconds for 20 Typst documents per variant in the row 11
  experiment; the full subset has not been measured.
