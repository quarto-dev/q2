---
title: 'Research stub: running Quarto 1 tests against the shared filters'
date: 2026-11-19
description: 'Records the recipe, found working once on 2026-10-05, for running Quarto 1 smoke tests against q2''s vendored filters in a scratch quarto-cli checkout, and the questions about what counts as Q1 staying green.'
status: draft  # Stub. The recipe was run once; it has not been rerun for this epic.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Used by:** [04 replay oracle](04-replay-oracle.md), [07 Q1 adoption](07-q1-adoption.md)

## Why

The epic's rule is that Q1's behavior must not change. The strongest evidence is Q1's own tests
running against the shared tree. The user's decision (2026-10-05): try a few Q1 tests now; they
work; it should be easy to verify that the final Q1 assembly leaves all tests green in Q1.

## Recipe (worked on 2026-10-05; not rerun on 2026-11-19)

Q1's tests use `QUARTO_SHARE_PATH=$QUARTO_ROOT/src/resources`, so overlaying the vendored tree in a
scratch checkout works.

1. From `external-sources/quarto-cli`, make a scratch worktree at the tag: `git worktree add
   --detach <scratch>/q1-1.11.3 v1.11.3`. (The main checkout was on the dev branch and dirty. The
   tag used was `v1.11.3` for the check; q2's pin is now `v1.11.6`, so use the pinned tag when
   re-running.)
2. Link the gitignored build artifacts (deno, pandoc, `deno_cache`): `ln -s
   external-sources/quarto-cli/package/dist <scratch>/q1-1.11.3/package/dist`.
3. Overlay the filters: `rsync -a --delete resources/pandoc-filters/filters/
   <scratch>/q1-1.11.3/src/resources/filters/`, and the same for `pandoc/datadir/` into
   `src/resources/pandoc/datadir/`.
4. Run a test: `cd <scratch>/q1-1.11.3/tests && QUARTO_TESTS_NO_CONFIG=1 ./run-tests.sh
   docs/smoke-all/<path>.qmd`.

Observed on 2026-10-05: a docx crossref smoke test
(`docs/smoke-all/crossrefs/callout/docx-callout-xref-1.qmd`) passed in about one second with the
spike's `main.lua`. A warning about a missing `.venv/bin/activate` is harmless. Clean up with
`git worktree remove` from `external-sources/quarto-cli`. A separate worktree at
`/Users/gordon/src/quarto-cli-v1.11.3` exists on this machine and belongs to the user, not to
this recipe.

(An earlier version of this recipe lived only in the assistant's per-machine memory; it is
recorded here because it is project knowledge.)

## What Q1 has

- Smoke tests: `tests/docs/smoke-all/**/*.qmd`, run through `tests/run-tests.sh <path>`.
- luaunit tests: `tests/unit-lua/*.test.lua` (`luaunit.lua`, `mediabag`, `path`,
  `quarto-version-repr`, `typst-css`), listed explicitly in `LUA_TESTS` in
  `tests/smoke/lua-unit/lua-unit.test.ts`; they `require` filters and modules and mock the runtime
  globals they need.
- The CI `test-bundle` job builds and smoke-tests the packaged distribution (the only place the
  200-local limit shows).

## Questions

- Which Q1 tests define "Q1 stays green" for this epic: the whole suite (slow), a named subset, or
  only tests that touch the Lua filters?
- Are the format-specific smoke tests (docx, typst, pptx, epub, odt) runnable here without R or
  Python engines? A survey of `smoke-all` for engine-free documents was planned and not done.
- If Q1's tests cannot be the oracle, the fallback from 2026-10-05: run Q1's own pipeline over the
  same `.qmd` files with the default list versus the registry-order list and require identical
  output.
- Should the shared repo carry a script that does the overlay, so the recipe is executable
  documentation?
- Cost and flakiness: how long does a subset take, and what does it need installed?

## Review findings (2026-11-20)

Evidence: verified means read or run.

- **Fixture sharing with the subfloat draft plan.** The draft plan\'s Phase 0 oracle (render with Q1
  and q2, compare structure and numbers, skip without R, Python or Julia) and this stub\'s oracle
  (Q1\'s own tests against the shared Lua) have different comparison rules. Share the `.qmd` fixtures
  and the scratch-checkout overlay recipe; keep the comparison modes separate; tag each fixture with
  its engine requirement. The draft plan\'s first item, finding how existing tests run Q1 as an
  oracle, is answered by this note\'s recipe. See the
  [subfloat note](research-subfloat-numbering-gap.md).
- **The recipe ran against v1.11.3**, not q2\'s pin v1.11.6, and ran once (one docx crossref smoke
  test, 2026-10-05). It has not been rerun.
- **luaunit runs without a Q1 build** (verified): `pandoc lua` 3.13 with
  `LUA_PATH = tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;` ran the three listed
  files, with 2, 3 and 54 tests, all passing. This is the cheapest part of "Q1 stays green" and the
  natural CI candidate for the new repo.
- **A cheap bundle check without Deno** (verified in the scratchpad): concatenate the `-- [import]`
  blocks as `buildFilter` does and run `luac -p`. It reproduces the 200-local overflow in q2\'s
  patched `main.lua` and shows Q1 v1.11.6 at 175.
- **CI facts for the question of what the new repo runs:** q2\'s CI runs `cargo xtask lint`,
  clippy and nextest (the filter-exercising tests are `pandoc_transport`, 24 tests, `pandoc_goldens`,
  6, and `pandoc_shim`, 51), and no luaunit. Q1\'s smoke tests need a quarto-cli checkout, Deno,
  `tests/run-tests.sh`, a built dev quarto and probably R, Python or TeX for some documents; Q1\'s
  `test-bundle` job needs a full package build and its cost was not measured. A q2 golden replay
  (plan 04) uses 6 MB of recordings (1.9 MB of it the share tree), `quarto-pandoc-recording` and
  native pandoc 3.13, and would live in q2, so a shared-repo PR would need a cross-repo trigger.
- **Candidate CI for the new repo, as facts** (the choice stays the user\'s): luaunit (pandoc 3.13
  only, seconds; needs `tests/unit-lua` and a luaunit `LICENSE` brought in); the plan 03
  registry-classification lint (`pandoc lua`, no Q1 dependency, needs the registry to exist); the
  `luac -p` bundle check; Q1 smoke subset (heavy); q2 golden replay (lives in q2).

### TeX pass (2026-11-20)

The TeX branch already contains a Q1-parity oracle on `.tex` output: the 51-document Q1 LaTeX smoke
tier at `crates/quarto/tests/smoke-all/tex/q1/` (a `manifest.toml` with 51 fixtures) and the
`tex_goldens` snapshots. This recipe should reuse those fixtures for the TeX family instead of
building a second corpus. The TeX CI installs pinned TinyTeX, tectonic and `rsvg-convert` and runs
under `QUARTO_REQUIRE_TEX=1`; nothing there runs against the Lua filters alone, so a shared-repo
luaunit job would not duplicate it (both only install pandoc 3.13).
