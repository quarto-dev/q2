---
title: '07a-0 - Null-seam rehearsal and the Q1 params blobs'
date: 2026-12-01
description: 'Runs the local Quarto 1 proof of concept with no seam as soon as the repo exists, captures the four Quarto 1 params blobs, writes the capture script and the differential harness, and commits them to the repo''s main.'
status: draft
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** a scratch quarto-cli root (never pushed), and `quarto-pandoc-resources` (the blobs, `scripts/capture-q1-params` and `scripts/q1-differential`, committed to the repo\'s `main`), and q2 (appends its run ids to `09-evidence/` on the development branch)

**Starts when done:** [01a repo seed](01a-repo-seed.md)
**Blocks:** [01c](01c-identity-job.md), [05](05-bundle-splitting.md), [09](09-gates-and-first-push.md)
**Done when:** the null-seam rehearsal (steps 1, 2, 6 and 8 below, a real `prepare-dist` and `validate-bundle`, the 200-local measurement and the files-added variant) has its result recorded in this plan; the four blobs pass the done-conditions below; and `scripts/ci/q1-params-<format>.b64` (four files), `scripts/capture-q1-params`, `scripts/q1-dump-default-list`, `scripts/pandoc-capture.sh` and `scripts/q1-differential` are committed to the repo's `main`, `scripts/q1-differential-allowlist.txt` is committed (empty), and the decision 117 revert rehearsal is recorded (its item waits on plan 01b's `make-manifest` and `verify-q1-subtrees`, and plan 01b's `RELEASING.md` rollback commands wait on the rehearsal; decision 117). Record the repo SHA they landed on and the Q1 commit, Deno, pandoc and `git-filter-repo` versions used (epic decision 61).

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 40: The Q1 differential runs at the end of each of plans 05, 03b and 08c.
- 59: The repo ships a Q1-side subtree check.
- 61: Gate evidence is bound to commits.
- 67: The Q1 params blobs are captured in 07a-0, not in plan 00.
- 70: The repo carries a recapture script and a guard against a stale blob.
- 72: The release manifest is a `manifest.json` asset.
- 117: Plan 07a-0 rehearses the Q1 revert.
- 129: `scripts/q1-differential` takes `--q1-patch <name>`.
- 130: The differential allow-list takes only row 11.
- 137: Plan 07a-0 and 07a-1 housekeeping.
- 142: A red differential has a fixed triage.

## Overview

This plan is the first half of the local Quarto 1 proof of concept (the second half is
[07a-1](07a1-q1-proof-of-concept.md), which is the gate before the repo\'s first push). The harness is
otherwise built last, after weeks of seam work, and its recipe was verified only for typst and docx at Q1\'s
head with Deno 2.7.14 (pin 2.9.8), while Q1 is mid-migration off Deno. So, as soon as plan 01a has produced
the repo, this plan runs the proof\'s steps 1, 2, 6 and 8 with **no seam** (six subtrees at the byte-identical
base commit), plus a real `prepare-dist` and `validate-bundle`, which also measures the 200-local budget with
Q1\'s real `buildFilter` instead of the replica.

This plan commits the blobs, the capture script and the differential harness to the repo\'s `main` (decisions 67 and 70); plan 01c
wires the identity job and goes green only after this plan.

**Inputs.** Deno at the version Q1\'s `configuration` names (v2.9.8), network for the Deno, npm and tool downloads, pandoc 3.13 on
`PATH`, `git-filter-repo` 2.47.0 (`uv tool install git-filter-repo==2.47.0`, since `pipx` is not installed on the planning
machine; the repo\'s split asserts that build), about 1 GB of disk, and a full clone of Q1 (the `external-sources/` checkout is
full and current, so a local clone of it works). The Q1 commit is the one plan 00 recorded (`cda410214`).

## What the rehearsal found

The rehearsal costs about a day, most of it writing the harness and the differential: a scratch run took under 3 minutes of
compute (Q1\'s own `pull-git-subtree` added the six rows in 11 s under Deno 2.9.8; `prepare-dist` 25.6 s; `validate-bundle` 4.4 s;
typst, docx, html, revealjs and JATS renders 1 to 2.5 s each) and showed the real `prepare-dist` and `validate-bundle` green with
a null seam and the replica of `buildFilter` agreeing with the real one (175 and 107).

Two traps it found: the first run of Q1\'s wrapper in a root whose `package/dist/config/deno-version` does not equal
`configuration`\'s `DENO` re-runs `configure` and downloads Deno and tools (393 MB); and `prepare-dist` deletes
`package/dist/config` ("Cleaning config"), so a root used for both rendering and packaging loses `dev-config` afterward (rewrite
it, or use separate roots; CI\'s `test-bundle.yml` also runs `mv src/quarto.ts src/quarto1.ts` before `quarto check`). A third
trap: a root without `package/dist/config/dev-config` makes Q1\'s TypeScript call `reconfigureQuarto`
(`src/core/devconfig.ts:140-151`), which runs `configure.sh`, and `configure.sh` repoints the user\'s `~/bin/quarto` symlink (it
has happened). The harness writes both `deno-version` and `dev-config` (and copies the wrapper) before the first run, and never
runs `configure.sh`. Q1\'s own smoke runner, `tests/run-tests.sh`, is not usable here: before any test it configures R (needs
`rig`), Python (needs `uv`), Julia (installs and precompiles into `~/.julia`) and TinyTeX (stops at an update prompt), so the
harness renders a deterministic sample of `tests/docs/smoke-all` with the dev wrapper instead.

**A scratch run covered the whole shape of the proof at Q1\'s head** (`cda410214`, a full `git archive`; a seam rebased onto head
with rows 5, 9, 10, 11 and 14). The six subtrees added through Q1\'s own tool are byte-identical at the null-seam tag; a second
run prints "No new commits to merge" six times; a seam release pulls only the two trees it touches. The differential over 56
fixtures (typst, docx, latex, html, epub, pptx, gfm, revealjs, JATS, asciidoc, a dashboard, a book in five formats and a
filter-and-shortcode extension) is identical in 58 of 59 comparisons, the one difference being row 11 (allow-listed); 99 of 103
outputs of 101 engine-free `smoke-all` documents are identical and the other 4 differ only in random temp names and a mermaid
timestamp. Without the `format-typst.ts` line every Typst render fails with exit 97. `prepare-dist` (34.8 s), `quarto check` and
`validate-bundle` pass, and the packaged renders equal the dev-mode ones. Two things it found are now in plans 03b and 08c: the
default list of the earlier seam had lost two head entries, and row 14\'s guard on its own lines changes every Q1 Typst output.
These are rehearsal results; the gate is the run in [07a-1](07a1-q1-proof-of-concept.md), after plans 08b and 08c. The rehearsal
leaves behind the differential harness (`scripts/q1-differential`) that plans 05, 03b and 08c re-run at their end (decision 40).
The rehearsal\'s real result goes in this plan.

## The steps this plan runs (with no seam)

These four are the steps of the proof that need no seam. Steps 3, 4, 5 and 7 are in
[07a-1](07a1-q1-proof-of-concept.md).

On a fresh, full clone of quarto-cli (a clone of the local checkout `external-sources/quarto-cli` is full and current, so it needs
no network; the pin stays `cda410214`), at the commit plan 00 recorded, on a branch that is never pushed:

**Step 1.** Add six rows to `pull-git-subtree`\'s `SUBTREES` (prefix = the Q1 path; remote = the local repo clone; branch or tag =
the split ref), `git rm -r` each of the six directories, commit the rows and the removals (`git subtree add` requires a clean
tree), and run the tool once per row name (it takes exactly one name per invocation; verified) so each is added as a subtree.
Without names the tool also processes the two existing rows (`julia-engine`, `orange-book`), which fail in a `git archive` scratch
for lack of subtree history (verified). The split refs come from the repo\'s `scripts/split-trees --out <dir>` (plan 01a; the same
script the publish job in plan 01b runs, asserting the pinned `git-filter-repo` build by build id), because no
`split/<release>/<tree>` tag exists before the first publish; the branches it creates are the refs the rows name.
**Step 2. Byte identity.** At a repo commit equal to Q1\'s trees (the base commit, before any seam), the diff of `src/resources` and
`tests/unit-lua` against Q1\'s head is empty.
**Step 6. Smoke subset, differential.** A before and after render in a real Q1 dev
build, using the head recipe in "What was verified about Q1\'s tool and the local proof" below (plan 08a\'s evidence recipe cites
it): docx, typst, pptx, callouts, crossrefs, books and TeX, **plus html, revealjs, dashboard, JATS and asciidoc samples** (the
seams reach members that only run in those formats: `bootstrap_panel_*`, `line_numbers`, `responsive`, `reveal` and the
`finalize-*` bundles, and the key order across `combineFilters` keys can change in a rebuild; Q1 uses HTML most; take them from
Q1\'s engine-free smoke documents, rendered by the harness\'s sampler, not `tests/run-tests.sh`), byte-compared with
`SOURCE_DATE_EPOCH` (epub normalized; docx and pptx need the share root at the same absolute path or normalized, because callout
icons put it into `descr`), every difference on the allow-list. `scripts/q1-differential` names its normalizers (random
temporary-directory names and the mermaid timestamp, the 4 of 103 rehearsal outputs that differed for those reasons alone) and its
sample rule (a fixed list of fixture paths, one per line, relative to the repo root, in `scripts/q1-differential-fixtures.txt`, not a random draw; a fixture document that Q1 does not ship is committed under `scripts/ci/fixtures/` and listed from there), so the gate is a command with a pass or
fail, not a judgment. It takes `--q1-root` and prints the Deno, pandoc and Q1 commit ids as the first lines of its report, so a
gate run is attributable.
**Step 8. Tool behavior.** A second run of the pull tool with nothing new prints "No new commits to merge" for every row; a change in one
tree pulls only that row.

At the null seam the allow-list is empty, so step 6 must show no differences except the random temporary-directory
names and the mermaid timestamp that the normalizers handle.

## What was verified about Q1\'s tool and the local proof

Run in scratch repos with a bash port of `pullSubtree()` (same git calls, same order; the real `cmd.ts` imports cliffy from
deno.land and needs Q1\'s import map and a network cache, and its git calls are unchanged between the pin and `07cd4e352`, which
differ only by a `Deno.*` to `deno_ral` import swap (checked)). Six `git subtree add`s at the real prefixes gave six trees
byte-identical to `git archive cda410214`, and `diff -r` was empty for each.

- A second run of a release prints "No new commits" for all six rows; a one-tree change pulls one row; a pdf-plus-beamer change
  pulls two (four commits, as stated in [07a-1](07a1-q1-proof-of-concept.md), "Direction"). `git fetch` of annotated, lightweight,
  unqualified and `refs/tags/...` names all work, including multi-slash names. A split from a fresh clone gives the same commit id
  as one in place, and an unchanged tree gets the **same** commit for two releases, so a recorded `git-subtree-split` sha can
  belong to several releases. The release consistency check therefore reads: there exists a release R such that every prefix\'s
  recorded sha equals that release\'s split tag for the tree (`git ls-remote origin 'refs/tags/split/*'` supplies the data in one
  call; the tags are `split/<release>/<tree>`, set in plan 01b).
- Quirks of the tool at head: after an add it sets `lastSplit = FETCH_HEAD^` (the tip\'s parent), so it
  runs one extra no-op pull (harmless); if the fetched tip is a **root** commit, `rev-parse FETCH_HEAD^`
  fails and the row is reported failed after the add was committed, so every split tip must have a parent
  (true for the real filter-repo history, where every tree has many commits; a one-commit scratch history
  hit it); a pull to an **older** tag than the last split is silently skipped, so a rollback is by hand;
  `git subtree pull` takes no `-m`.
- A row bumped to a split of the same release made with another `git-filter-repo` build pulls with no error, though
  `findLastSplit`\'s commit is not an ancestor of the new tip: the tool never checks ancestry, and a squash pull applies only the
  tree difference, so no split history is duplicated. The pdf row gained an empty squash-and-merge pair; the beamer row, whose
  2.45.0 tree lacks 20 files, deleted them with no conflict and exit 0 (spike item 7, verified). Plan 01b\'s tree assertion at
  publish and its re-split guard prevent this. The release-consistency check above flags the mixed state only because the re-split
  carried another tag name; a wrong tree published under the release\'s own name would pass it. On the Q1 side, the repo\'s
  `scripts/verify-q1-subtrees` (decision 59) covers these traps after a pull: it compares each prefix\'s tree id with the
  release\'s `manifest.json` asset (decision 72; a wrong tree, a partial pull), requires all six rows from one release, and
  refuses a rollback that the pull tool skips silently. `CONTRACT.md`\'s Q1 pull runbook carries the written rules (merge commits
  only: never squash-merge or rebase the pull\'s PR; the tool\'s own `--squash` pull is expected).
- `findLastSplit` reads trailers from the commit bodies, so a PR **squash-merge** that drops them makes
  the tool try `subtree add` again. Q1\'s history uses merge commits for subtree updates today, so it
  works, but it is a standing constraint for 07b (alongside "do not rebase").
- **Q1 smoke recipe at Q1\'s head works** (about 1 s per render; setup costs 1.7 s for `git archive cda410214 src configuration
  version.txt`, 74 MB): copy (not symlink) the dev tree\'s `package/dist/bin/quarto` wrapper into a fake root so `QUARTO_ROOT` is
  the fake root; symlink the dev tree\'s `package/dist/bin/deno_cache` and `tools`; write `package/dist/config/deno-version`
  (`v2.9.8`) and `package/dist/config/dev-config` (the md5s of the wrapper and of `src/import_map.json`, from head\'s
  `configuration`) so Q1 does not try to run `configure.sh`; set `QUARTO_NO_TYPECHECK=1`, `QUARTO_PANDOC=<pandoc 3.13>` and
  `SOURCE_DATE_EPOCH`. The recipe as first verified depended on the dev tree\'s older `deno_cache` and Deno 2.7.14 with
  `deno-version` holding the text `v2.9.8`; with a partial archive (`src` only) and a `deno_cache` that Q1\'s own `configure`
  created under 2.9.8 it fails (`npm package not found in cache: "acorn", --cached-only`, verified). With a full-repo archive and
  a fresh `configure` it works. The harness uses the second (full archive, fresh `configure`), because only it works on another
  machine; the inputs it needs are listed in the Overview above. `quarto render --to typst` and `--to docx` succeeded at head\'s
  TypeScript and filters (Deno 2.7.14 rather than the pinned 2.9.8; head\'s remote imports were all in the dev tree\'s
  `deno_cache`). A second fake root whose `src/resources/filters` came from the subtree-built scratch repo rendered the same
  `.typ` (identical md5), so a before/after differential is meaningful. Plan 08a\'s "Environment recipe" gets this head variant.

## Test specification (first)

- [ ] **Subtree byte identity at the base commit** (step 2): the six subtrees added through Q1\'s own tool
  equal `git archive` of the Q1 commit, path by path.
- [ ] `prepare-dist`, `quarto check` (after `mv src/quarto.ts src/quarto1.ts`, as `test-bundle.yml` does) and
  `validate-bundle` pass locally at the null seam (the branch is never pushed, so no Actions job runs). The same
  commands run again with the seams in [07a-1](07a1-q1-proof-of-concept.md).
- [ ] **Blob done-conditions** (below): each of the four blobs passes (a), (b) and (c) before it is committed.
- [ ] **Differential at the null seam:** `scripts/q1-differential` reports no difference beyond its named
  normalizers.

## Checklist

- [ ] 07a-0, right after plan 01a: steps 1, 2, 6 and 8 with no seam, a real `prepare-dist` and `validate-bundle`, and the
  200-local measurement; record the result in this plan. Name the scratch Q1 root here, outside the scratchpad directory (a reboot can clear that one), for example `~/src/quarto-cli-qpr-scratch` (decision 137).
- [ ] **Write and commit the dumper `scripts/q1-dump-default-list`** (decision 67): it runs Q1\'s `main.lua` with a dumper inserted before the call `inject_user_filters_at_entry_points(` (anchored on that call) and emits the `list` array of plan 05\'s dump schema for a format; this plan needs it for the done-condition (a) above, and plan 01c\'s identity job reuses it. Commit it to the repo\'s `main` before the blobs.
- [ ] **Capture the Q1 params blobs** (decision 67; moved from plan 00): from the Q1 dev tree 07a-0 prepares (a fake root built
  from `git archive cda410214`, a full archive, with the wrapper copied, `deno-version` and `dev-config` written,
  `QUARTO_NO_TYPECHECK=1` and `QUARTO_PANDOC` set to `scripts/pandoc-capture.sh` with `PANDOC_CAPTURE_REAL` naming pandoc 3.13, as
  the traps above describe; never the checkout\'s own `package/dist`, whose working tree is an older commit with Deno v2.7.14; a
  wrong version downloads 393 MB and a missing dev config runs `configure.sh`, which repoints `~/bin/quarto`, so follow the traps
  above), render a one-line document per format (typst, html, docx, latex) with `QUARTO_PANDOC` pointed at q2\'s
  `scripts/pandoc-capture.sh` (the first capture uses q2\'s wrapper; the next item vendors it into the repo as
  `scripts/capture-q1-params`, which then performs this capture for every later recapture), read `QUARTO_FILTER_PARAMS` from the
  captured `env.txt`, scrub the path-valued keys (`quarto-cli-path`, `quarto-environment.paths.TinyTexBinDir` and any other
  absolute path) because the file lands in a public repo, and commit the four base64 files to the repo\'s `main` as
  `scripts/ci/q1-params-<format>.b64`. Done when, for each format, (a) the identity dump of Q1\'s own `main.lua` with the blob
  lists the same 94 entries as the head list, (b) `grep -F` for `$HOME`, `/Users/`, `/private/` and `/tmp/` (the macOS paths; on Linux add `/home/` and the CI workspace path) finds nothing in the
  decoded JSON, and (c) the scrubbed blob produces the same dump as the unscrubbed one. A decoded, non-empty dump is not enough:
  it is satisfied by a blob that lacks the conditional keys. Name the document that produces each format\'s keys (the typst and
  latex keys need a document that sets them).
- [ ] **`scripts/capture-q1-params <format> --q1-root`** (decision 70): the repo carries the recapture tooling, so a
  Q1 import that adds a `param()` read does not depend on prose in this plan. The script builds the fake root from a
  full `git archive` of the pin (wrapper copied, `deno-version` and `dev-config` written, `QUARTO_NO_TYPECHECK=1`),
  captures with a vendored copy of the 91-line capture wrapper that q2 keeps as `scripts/pandoc-capture.sh` (POSIX sh; the repo carries its own copy at `scripts/pandoc-capture.sh`), scrubs the path-valued keys, and verifies the result against the done-conditions
  (a), (b) and (c). Commit it to the repo\'s `main`. Plan 01c wires the dry-run guard that calls for it.
- [ ] Create `scripts/q1-differential-allowlist.txt` (empty; one entry per line, `<fixture-path>`, a tab, `<output-file-or-glob>`, a tab and `<reason>`, parsed by `scripts/q1-differential`; decision 130), and make `scripts/q1-differential` exit non-zero for any difference not listed there. Plan 08a adds row 11; no other plan adds an entry (decision 130). **When the differential is red**, in this order (decision 142): (1) a seam difference is a bug, so fix the seam and re-run; (2) a nondeterministic difference needs a normalizer, which is a harness change and needs the user's approval before it is added; (3) a difference that is wanted (a deliberate output change) is never added to this list by a worker, because widening the allow-list is a new ruling by the user.
- [ ] The files-added variant (a dummy module and a dummy Typst partial) and its result. Put a dummy module under
  `filters/modules/` and a dummy Typst partial (named in a `definitions.typ` reference, as row 14 does) into the subtrees, then
  render typst, html and docx. Q1 copies `modules/` wholesale (`prepare-dist.ts`), so the module must be harmless, while the
  partial must fail without the `format-typst.ts` list line; this finds any other place where Q1 enumerates files the repo adds
  (found only by hand, for row 14). Run at Q1\'s head, html and docx render with the dummy module, Typst fails with exit 97 on the
  dummy partial, and `typst-gather` (5 skipped, 0 failed) and `tools/copy-typst-partials.ts` (it names two files) tolerate added
  files, so the `format-typst.ts` list is the only place that breaks (verified).
- [ ] Build the differential harness and commit it to the repo\'s `main` as `scripts/q1-differential` (decision 67;
  it takes `--q1-root` and `--q1-patch <name>` (applies a named patch to the \'after\' tree; the first name is `format-typst-partials`, row 14\'s one-line `format-typst.ts` addition, which plan 07a-1 step 7 reuses; decision 129), and prints the Deno, pandoc and Q1 commit ids as the first lines of its report); plans 05,
  03b and 08c each re-run it at their end (decision 40) and record the result in their own notes.
- [ ] Commit the blobs, `scripts/capture-q1-params`, `scripts/q1-dump-default-list`, `scripts/pandoc-capture.sh` and `scripts/q1-differential` to the repo\'s `main`, after running the path-leak grep (done-condition (b)) on the staged diff, because the commit becomes public history; record
  the repo SHA. Plan 01c, and so Gate 2, needs this (decision 67): plan 01c\'s identity job reads these files.
- [ ] Push this plan\'s commits to the staging repo under permission row 2 of plan 09 before plan 01c runs, and record the staging repo SHA, with the push command, under `## Row 2` in `09-evidence/permissions.md` (plan 09).
- [ ] **Rehearse the Q1 revert (decision 117).** This item waits for plan 01b\'s `make-manifest` and `verify-q1-subtrees` items, and plan 01b\'s runbook item waits for this item\'s result: an order between items that adds no edge to the plan graph (decision 117). In the scratch Q1, undo the six-row adoption after the null-seam pull, once by reverting the merge and once by pulling an older tag, run `scripts/verify-q1-subtrees` after each against local manifests built with `scripts/make-manifest` (no release exists yet), and record which one leaves the trailers and the tool in a working state; plan 01b\'s Q1 pull runbook states that procedure with its exact commands. If neither leaves a working state, stop and ask the user: a rollback that resets the Q1 branch is the user's decision after the rehearsal (decision 117), and the runbook does not offer it until then.
- [ ] Record the real result of the rehearsal in this plan (counts, timings, the 200-local figures from the real
  `buildFilter`).

## Open design questions

None. Which of the two recipes the harness uses (a fresh `configure` with a full archive) and who commits the blobs (this plan)
are settled (decisions 67 and 70).
