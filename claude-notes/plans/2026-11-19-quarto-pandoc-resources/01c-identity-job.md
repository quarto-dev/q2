---
title: '01c - Q1 default-list identity job and the params guard'
date: 2026-12-01
description: 'Wires the repo''s Q1 default-list identity job against the four captured Q1 params blobs, and adds the dry-run guard that fails when a Lua param() read has no value in the blobs, so a gated entry cannot pass silently on a stale blob.'
status: done
id: "1c"
depends-on: ["1b", "7.1"]
files:
  # in the quarto-pandoc-resources repo; the path of identity.sh is assumed
  - .github/workflows/ci.yml
  - .github/workflows/import-dry-run.yml
  - scripts/ci/identity.sh
  - scripts/scan-param-keys
  - scripts/ci/q1-params-allowlist.txt
  # in q2
  - claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/permissions.md
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-dev/quarto-pandoc-resources` (private staging repo first), and q2 (appends its run ids to `09-evidence/` on the development branch)

**Starts when done:** [01b](01b-repo-machinery.md), [07.1](07.1-null-seam-rehearsal.md)
**Blocks:** [03a](03a-seam-shared-repo.md), [07.2](07.2-q1-proof-of-concept.md), [08a](08a-upstream-fixes.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [1b](01b-repo-machinery.md): the repo workflows and the luaunit runner in the staging repo.
- [7.1](07.1-null-seam-rehearsal.md): the four Q1 params blobs and `scripts/capture-q1-params`.

## Done when

the identity job runs in the staging repo against the four blobs that plan 07.1 committed, on every PR, every `import/*` PR and the weekly dry run; its Q1 side dumps Q1\'s own `main.lua` list at the pin (94 entries at head) for typst, html, docx and latex; its comparison against the seamed loader is wired and fails with the expected message ("no loader") if this plan lands before plans 05 and 03a, and plan 03a\'s checklist records the green run once they have landed (decision 67; this plan is done on the "no loader" failure); the `param()` guard is wired and its mutation tests pass; and the plan records the repo SHA and the run ids (decision 61). Gate 2 needs this plan (plan 09).

Dependents rely on: plan [3a](03a-seam-shared-repo.md), the repo identity job and the Q1 params blobs; plan [7.2](07.2-q1-proof-of-concept.md), the identity job and the Q1 params blobs; plan [8a](08a-upstream-fixes.md), the repo identity job; plan [9](09-gates-and-first-push.md), the identity job run, which Gate 2 needs.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 46: The Q1 default-list identity check compares against a list generated from Q1 itself.
- 54: The registry rejects `filter` and `filters` on a default-group spec.
- 61: Gate evidence is bound to commits.
- 67: The Q1 params blobs are captured in 07.1, not in plan 00.
- 70: The repo carries a recapture script and a guard against a stale blob.
- 103: Permission rows 0 to 2b are given in the plans that produce them; plan 09 records them.
- 134: The lock file holds `{api_version, schema_sha256}`.

## Overview

Plan 01b built the repo\'s machinery. One job there depends on data that only a real Q1 render produces: the default-list identity
job compares the resolved list with no profile against the list Q1\'s own `main.lua` builds, and it needs a `QUARTO_FILTER_PARAMS`
blob per format. Plan 07.1 captures those blobs and commits them (with `scripts/capture-q1-params` and `scripts/q1-differential`)
to the repo\'s `main` (decision 67). This plan wires the job and the guard that keeps the blobs honest (decision 70).

Why this is its own plan: the identity job needs the blobs that 07.1 captures, and 07.1 starts after plan 01a (it needs the repo
seed, not the CI). Plan 01b and plan 07.1 therefore run in either order after 01a, and this plan starts when both are done. The two
plans are independent of each other (decision 117 moved the revert rehearsal, which needed both, to plan 07.3).

## Test specification (first)

- [x] **Q1 default-list identity (decision 46).** The resolved list with no profile equals the list Q1\'s own `main.lua` builds at
  the commit `PINS.toml` pins, generated on each run, never hand-recorded: the job checks out Q1 at a given ref (a blobless clone
  is 26 MB, 3 s), runs its `main.lua` with the dumper (`scripts/q1-dump-default-list`, written and committed by plan 07.1, which
  needs it to check the blobs) inserted before the call `inject_user_filters_at_entry_points(` (anchored on that call, not on a
  comment; it emits the `list` array of plan 05\'s dump schema), runs the seamed loader with no profile, and compares name, order,
  `traverser`, `flags` and plural shape for typst, html, docx and latex. The Q1 ref is an argument, `--q1-ref`: the pin from
  `PINS.toml` on a PR, and the import\'s `--to` commit in the weekly dry run, where the patches are applied in a worktree kept
  with `--keep-worktree`. Both runs need a `QUARTO_FILTER_PARAMS` blob captured from a real Q1 render (checked in as
  `scripts/ci/q1-params-<format>.b64`, one per format, captured by plan 07.1 at the frozen pin, decision 67; the spike
  died at `main.lua:832` on sparse hand-made params, and q2\'s recordings carry q2\'s params, not Q1\'s). It runs on every PR, on
  every `import/*` PR and in the weekly dry run. A prototype (`identity.sh`, typst only, reading one blob
  `scripts/ci/q1-params.b64`; its sibling dumped four formats) found 94 entries identical at head, and failed with the diff when
  `pre-citation-title` was removed and when the pin lagged the content. The job must be rewritten to read the four per-format
  blobs. It compares the list, not how an entry is built: an entry merged in Q1\'s `filter = <call>` shape dumps the same as
  Q1\'s, so the check catches that only through decision 54\'s registry rejection, which makes the dump empty. The job captures
  each run\'s stderr and prints it when a dump is empty, so the failure names the entry (the prototype discarded stderr), and the
  failure message ends with the next step: `entry '<name>' is in Q1's list but absent from the seamed loader's dump; if it was
  merged in the old filter = shape, rewrite it with make`. The output side of the claim still needs a Q1 binary; plan 07.2 proves
  it.
- [x] **Stale-blob guard (decision 70).** The identity job\'s two sides read the same blob, so a stale blob leaves the lists in
  agreement and a gated entry passes silently; the import report\'s `param()` key diff only says that a key was added in Lua, not
  whether the blob carries a value for it. Q1\'s open PR 14170 adds a TypeScript-supplied param, which is exactly this case. The
  weekly dry-run job and the identity job on `import/*` PRs fail when **the set of `param("...")` keys read by the Lua in the six
  trees, minus the set of keys in the decoded blob for that format, is non-empty and a key is not in an explicit allowlist** (a
  design detail of this plan: `scripts/ci/q1-params-allowlist.txt`, one key per line with a reason, for a key that is legitimately
  absent from a one-line document\'s blob). The extraction of `param("...")` keys is this plan's `scripts/scan-param-keys`, which
  plan 03a's `scripts/gen-host-lock` reuses (it resolves `k*` constant reads, so it finds 75 keys where a literal grep finds 68;
  decision 134), not the import report\'s literal grep. Expect the first run to list every `param(k, default)` key that the
  one-line blobs lack: the allowlist then needs one reasoned line per such key before the job can go green, and the plan records
  the count. A key is compared by its top-level name (a design detail of this plan), since `param(name)` reads one top-level key
  of the blob (inferred; check against `filters/modules/` at implementation and say otherwise here). The failure message names the
  key and says to recapture with `scripts/capture-q1-params <format> --q1-root <q1 checkout>` (plan 07.1). Mutation tests: add a
  `param("new-key")` read in a Lua file and expect red; add the key to the allowlist and expect green; remove a key from a blob
  and expect red; a key present in a blob but read nowhere is allowed.

## Checklist

- [x] Read the identity job\'s four blobs from `scripts/ci/q1-params-<format>.b64` (rewrite the prototype\'s single-blob `identity.sh`), with its Q1 side (reusing plan 07.1\'s `scripts/q1-dump-default-list`) and its seamed-loader side, per the test specification above; the job\'s stderr capture and empty-dump message included.
- [x] Wire the job for every PR, every `import/*` PR and the weekly dry run (`--q1-ref`: the pin from `PINS.toml`; the import\'s `--to` in the dry run, with `--keep-worktree`).
- [x] Expected-red record (this plan owns `identity.sh` and the CI job, decision 67): until plans 05 and 03a land the loader, the seamed-loader side fails with the recorded message (no loader); record that message here as the job\'s done-condition. Plan 03a\'s checklist turns the comparison green and re-records.
- [x] Add the stale-blob guard with its allowlist file, and write the mutation tests above. Whoever imports a Q1 commit that adds a `param()` read recaptures the blob with `scripts/capture-q1-params` (the guard\'s failure message says so).
- [ ] (plan 08a's, when it lands the q2 patches that add `param()` reads) Re-derive the key counts (68 literal, 75 resolved at Q1\'s head) when plan 08a lands the q2 patches that add `param()` reads (row 18, `quarto-post/latex.lua`, reads `language` and a `callout-<type>-title` key); the allowlist and the guard\'s mutation tests use the count at the commit under test, not the head figure. Q1 already reads concatenated keys such as `crossref-<type>-title`, so `scripts/scan-param-keys` must resolve them either way.
- [x] Confirm that `scripts/q1-differential` and `scripts/capture-q1-params` (both committed by plan 07.1) are in the repo and are invoked by the guard\'s failure message and by `q1-differential-scheduled.yml` (plan 01b, disabled).
- [ ] Push this plan\'s commits to the staging repo under permission row 2 of plan 09 (decision 103), run the job and the guard once there, and record the run ids and the repo SHA in this plan and in the evidence directory `claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/` (plan 09; the push itself goes under `## Row 2` in `09-evidence/permissions.md`); note the commit in the epic (decision 61).

## Progress

Everything but the staging push is done on `main` of the shared repo (`~/src/quarto-pandoc-resources`, local tip
`bb8eb5e7e913669ec5541d20b3714861009771e2`, one commit on top of plan 1b's `6a4d6a9f0`). The push, the staging runs and their
run ids are the owner's step (permission row 2); see "Deferred to the owner".

- `scripts/check-identity` is the identity job (`scripts/ci/identity.sh` wraps it with the guard). Q1 side: `git archive` of
  `src/resources` at `--q1-ref` (default: the `PINS.toml` pin), then plan 07.1's `scripts/q1-dump-default-list` with the format's
  blob. Repo side: pandoc with the repo's `main.lua`, the blob and `QUARTO_HOST_DUMP`. It compares name, order, `traverser`,
  `flags`, `plural`, `kind` and `display_name`, and prints the message of the specification for an entry missing from the
  repo's dump, with the loader's stderr when the dump is empty.
- `ci.yml`: the `identity` job (still expected red) runs `check-identity`; the guard is a step of the green `lua` job, so an
  expected-red job cannot hide it. `import-dry-run.yml` runs the guard and the identity check on the kept worktree at the
  import's `--to` commit (guard failure is code 4, "recapture"; an identity failure is code 1 once the loader exists).
- **Expected red (the done-condition).** With no loader, each format fails with
  `FAIL identity <format>: no loader: filters/modules/filter_loader.lua does not exist (plans 05 and 03a land it); Q1's list at 4550edb47 has 94 entries`
  (observed locally for all four formats; Q1's list is 94 entries at the pin, as the prototype found). Plan 03a turns it green.
- **Key counts** (`scripts/scan-param-keys` at v1.12.4, six trees): 89 keys read, 83 literal and 6 globs
  (`*-align`, `callout-*-title`, `crossref-*-prefix`, `crossref-*-title`, `environment-*-title`, `icon-*`). The plan's 68 and 75 were
  head figures from an earlier commit and from `filters/` alone; this tree also has `pandoc/datadir/init.lua`, which reads
  `project-output-dir`, `quarto_profile` and others. Plan 08a re-derives the count when it lands its `param()` reads.
- **First guard run, empty allowlist:** 199 failures: 48 keys absent from all four blobs and five absent from some. The
  allowlist has 51 rows, grouped by reason (an option the one-line document does not set; a project key; an
  execution-engine or notebook key; a debugging switch; and five format-specific keys). The format-specific rows are
  checked against the blobs: `page-width` and the five `icon-*` keys are in the docx blob only.
- **Mutation tests** (`scripts/tests/test_identity_guard.py`, 20 tests, first run red for the missing scripts): a new
  `param("new-key")` read is red and names the recapture command; allowlisting it is green; removing a key from one blob is red
  for that format only; a blob key read nowhere is green; an allowlist row without a reason is rejected; a glob key matches a
  blob key. The comparison is tested with a removed `pre-citation-title`, an extra entry, a changed flag, traverser and plural
  shape, and a reorder.

## Evidence

All on 2026-12-23 in the shared repo; output inspected.

- `python3 -m unittest discover -s scripts/tests`: 123 tests, OK (about three minutes).
- `scripts/check-param-keys`: `param keys: ok (89 keys read)`.
- `bash scripts/ci/identity.sh --repo "$PWD"`: the guard passed; `check-identity` printed the four "no loader" lines above.
- `scripts/check-trees`: ok. `scripts/check-history`: `seeded history: ok`. `actionlint .github/workflows/*.yml` reported nothing. No workflow has run on GitHub yet.

## Decided

- The key scanner treats a local assigned before the read, and a function parameter (through the arguments of its callers), as
  indirection to resolve, and reports anything else as `unresolved`, which fails the guard (`includes` and `attr_key` needed this).
- A glob key counts as present when any blob key matches it. Allowlist rows carry a format list (`*` for all) as well as a reason.
- The identity job and the guard are separate steps: the guard is not expected red, the identity job is.
- The identity script is Python (`scripts/check-identity`) with the plan's `scripts/ci/identity.sh` as a thin wrapper, so the
  comparison is unit-testable.

## Deferred to the owner

Permission row 2 of plan 09: push plan 1c's commit to staging, run the workflows once, and record the run ids, the staging SHA
and the logs (see `09-evidence/` and `## Row 2` of `permissions.md`). Expected: `lua` (with the new guard step), `scripts`,
`history`, `windows` and `required` green; `identity`, `contract` and `windows-loader` red as expected; the dry run green or
code 4.

```bash
cd ~/src/quarto-pandoc-resources
git push staging main:main
gh workflow run import-dry-run.yml -R gordonwoodhull/quarto-pandoc-resources
```
