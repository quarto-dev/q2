---
title: 'Positron: loadOutputsFromFile, the second notebooks API'
date: 2026-12-03
description: 'Promote the fork-only `_positronQuarto.pushOutputsFromFile` command to a public `positron.notebooks.loadOutputsFromFile(notebookUri, file)` that works whether or not an editor shows the document. One commit holds the whole method: the live path, the cache-only path, and the output stash merge. Records the settled design, the spikes that decide the stash fallback, the state of the first API (getOutputCache), and the fork environment, so a new session can resume.'
status: Phases A to C done; the commit is d3cec043bd on feature/notebooks-output-cache-api (not pushed); T5 fixed; schema tied to the cache version; Phase D (push, PR, fork deletion) waits for Gordon
---

**Related:** [RIU-6, the Positron command demo](2026-11-02-riu-06-positron-command-demo.md) and
[RFU-7, the Positron fork work](2026-11-08-rfu-7-positron-fork.md) (both done; they built the fork-only push
command and the demo extension this plan builds on).

## Overview

The demo extension `q2-records-demo` needs two hooks into Positron:

1. **Where the output cache lives.** Done as `positron.notebooks.getOutputCache()`; see the state section.
2. **Updating the cache.** Today this is the internal command `_positronQuarto.pushOutputsFromFile(path)`, which
   exists only in Gordon's Positron fork and requires an active editor. This plan turns it into a public method.

```ts
interface LoadOutputsResult {
  readonly matched: number; // cells whose outputs were applied
  readonly skipped: number; // cells with no content-hash match (their code changed) or not valid
  readonly live: boolean;   // true when an open editor redrew; false when only the cache changed
}

positron.notebooks.loadOutputsFromFile(notebookUri: string, file: vscode.Uri): Thenable<LoadOutputsResult>;
```

The input file is in Positron's own cache format (nbformat 4 with a `quarto_content_hash` per cell), the format
`getOutputCache()` already documents with `schema: 1` and that `q2 convert --to positron-ipynb` writes. Matching by
content hash stays inside Positron. The caller handles no output types and no cell indexes.

This is the real API that the Quarto 2 extension will build on, so the closed-document and background-tab cases are
requirements, not extras.

## Decisions (settled 2026-12-03)

- **The method works without an editor.** A push often arrives asynchronously, from a preview that renders or from
  new results, after the user has changed tabs. An editor that shows the document gets a live redraw; every other
  case persists to the cache, so the outputs appear when the document next opens. One method covers both, and the
  caller never chooses. The final API never throws for a missing editor.
- **One commit on the pull request branch (decided 2026-12-03, after the spikes).** The stash merge has to run after
  a live push too (S4), so the cache-only path and the live path share the contribution method, and there is no
  longer a useful boundary between a first and a second commit. The earlier two-commit split (A for an open editor,
  B for the cache-only path) is dropped. The commit is a sequence of phases below, but lands as one.
- **Merge by content hash when persisting.** Pushed cells replace their own cache entries. Cached cells that the
  pushed file does not mention keep their outputs.
- **Result shape:** `{ matched, skipped, live }`. For a closed document, `matched` counts the cells written and
  `skipped` counts the cells that fail validation. Real match counts for a closed document need its text through
  the text-model service; that is deferred.
- **Output stash: merge, and warn when that is not possible.** See the stash section. Dropping the whole stash entry
  is a fallback that the spikes may force; it is not the first choice.
- **Quarto documents only.** A URI that is not a Quarto or R Markdown document throws an error that names the cause.
  A real `.ipynb` would mean editing the notebook model, which is a different feature.
- **Branch name: keep `feature/notebooks-output-cache-api`.** "Output cache API" covers both methods, and keeping it
  avoids a new remote branch on `posit-dev/positron`.
- **No upstream issue first.** Positron has no written policy that requires one (checked `CONTRIBUTING.md`,
  `.github/CONTRIBUTING.md`, the pull request template, the workflows, and `CODEOWNERS`), and a maintainer said to
  file the pull request. The description raises the open questions, including the cache-only path and the stash merge, and says the API has no
  in-tree caller beyond the fork's demo.
- **The pull request description stays focused on `getOutputCache`** until the `loadOutputsFromFile` commit lands on the
  branch; then update it to cover both methods.
- Smaller choices, all confirmed:
  - Find the editor by `getModel()?.uri.toString()` and require a `QuartoOutputContribution`. An embedded editor
    without one (peek, diff side) counts as no editor.
  - Parse the URI string with `URI.parse` before use, because the cache file name is a hash of `uri.toString()`.
  - Do not special-case cells with identical code in the cache-only path. `saveOutput` deletes an earlier entry with
    the same hash and a different id; note this in a comment.
  - In the cache-only path, pass the pushed cell's `label` and `source` to `saveOutput`. (The live path computes
    `source` from the text model.)
  - A changed cell is skipped only on a live push. A closed document gets the cell written, and the load drops it
    when its hash no longer matches.
  - The Quarto check on the cache-only path is the file extension (`.qmd` and `.rmd`, case-insensitive). The live
    path is covered by the contribution. Drop the check if upstream objects.
  - The stash warning goes to the log only; the result stays `{ matched, skipped, live }`.

## Design

### Live path

1. `URI.parse(notebookUri)`.
2. Find the editor: `ICodeEditorService.listCodeEditors()`, first editor whose model URI string equals the URI
   string and that has a `QuartoOutputContribution` (the lookup `QuartoNotebook._outputContribution` already uses).
   With the same document in two editors, take the first. The cache is per document, so both show the outputs after
   a reload; only one redraws live. Document this in the API comment.
3. Read `file` through `IFileService`, so any scheme the workbench can read works. Parse it with
   `cache.parseIpynb(uri, text)`; an invalid file throws and names the cause.
4. `contribution.pushCells(cells)`, then `cache.flushCache(uri)`, because the write is debounced and a caller may run
   `q2 preview` straight away.
5. Merge the pushed cells into the stash of every other code editor's contribution (below), so a second group that
   has the document in a background tab does not restore stale outputs (S4).

### Cache-only path

When no editor with a contribution shows the URI:

1. Reject a URI whose extension is not `.qmd` or `.rmd`.
2. Read and parse the file as above.
3. Call one new method on the cache service (name it `mergeCells(documentUri, cells)`) that does the whole
   sequence, so the main thread does not orchestrate it and one vitest covers it:
   `loadCache(uri)`, then for each pushed cell `clearCellOutputs(uri, cellId)`, then `saveOutput(...)` for each
   output with the pushed `label` and `source`, then `flushCache(uri)`.
4. Merge the pushed cells into any output stash for the URI on every code editor's contribution (below), and return
   `live: false`.

Add `parseIpynb` to the `IQuartoOutputCacheService` interface. The main thread uses the interface, and the fork's
command casts to the concrete class today.

### The output stash

Positron has two stores of outputs, and they are separate:

- **The cache** is `QuartoOutputCacheService`: an in-memory map per document, written to disk as an `.ipynb` about a
  second after a change, keyed by document URI, and it survives sessions. It strips the data explorer and object
  explorer MIME items, because those need a live runtime connection.
- **The stash** is `_stashedOutputsByUri` in `QuartoOutputContribution`: a private, in-memory map per editor widget,
  never written to disk. The editor widget is reused across tabs. On `onDidChangeModel` the contribution copies the
  previous document's outputs into the stash (`outputsByCell`, `contentHashByCellId`, `executionInfoByCell`). It
  keeps the data explorer items so an inline data explorer can reconnect to its live comm after a switch back.

`_loadCachedOutputs` checks the stash first, and when a stash has any cells it restores from the stash only and
returns, never reading the cache. So a push that updates only the cache is hidden from a document that has a stash,
which happens when that document is open in a tab that was switched away from. The stash is also stale the other
way: it can later overwrite the pushed outputs.

**The fix is to merge (settled after the spikes).** A new method on the contribution, `applyPushToStash(uri, cells)`,
acts only when that contribution holds a stash for the URI. For each pushed cell, it replaces the outputs of the
stash cell with the same content hash (found through `contentHashByCellId`, so no text model is needed). **A pushed
cell with no hash match is inserted under its own pushed `cellId` and `contentHash`**, because a cell that had no
output before the switch has no hash in the stash (S7). The caller invokes it on every code editor's contribution
after every push, live or cache-only. The only warning case is an invalid pushed cell (empty `cellId` or
`contentHash`); log it.

**Dropping only the pushed cells from the stash does not work.** A restore with a nonempty stash never reads the
cache, so those cells would show nothing.

**Fallback ladder, decided by the spikes:**

1. Merge into the stash (the plan).
2. Drop the whole stash entry for the URI, so the restore reads the fresh cache. The cost is that data explorer items
   in that document's other cells do not reconnect after a switch until they re-run.
3. Cache only, with no stash code, if the stash turns out not to matter in practice.

### Findings from reading the code

- `saveOutput` on a never-loaded document creates an empty in-memory entry, and the next write replaces the file, so
  the entries for cells the push did not mention are lost. `loadCache` also returns early when memory holds cells,
  so the disk entries never come back. The cache-only path must call `loadCache(uri)` first.
- `saveOutput` appends to an existing cell entry, so the cache-only path must call `clearCellOutputs(uri, cellId)`
  for each pushed cell before saving. It removes an older entry with the same hash and a different id only when it
  creates a new entry, which is why the clear comes first.
- The cache file name is a hash of `uri.toString()`, so the exact string form of the URI matters.

## State when this plan was written

**First API, done and pushed.**

| Item | Value |
|---|---|
| PR worktree | `/Users/gordon/src/positron-records-api-pr` |
| Branch | `feature/notebooks-output-cache-api` (kept; no rename) |
| Commit | `3670f66900`, one commit on upstream `main` at `17fff13f9f` (nothing upstream is missing from it) |
| Remotes | pushed to `posit-dev/positron` (remote `upstream`, verified with `git ls-remote`); a copy also sits on Gordon's personal fork (remote `origin`), see below |
| Pull request | **not created**; the title and body are drafted below |

The commit adds `positron.notebooks.getOutputCache()` returning `{ uri, schema }`, with the `file` scheme for a local
extension host and the user-data scheme for a remote one, plus the extension host and main thread plumbing,
`IQuartoOutputCacheService.cacheDirectory`, and two vitests. A second method, `getOutputCacheFile`, was built and
then removed because nothing called it.

**The demo fork.**

| Item | Value |
|---|---|
| Worktree | `/Users/gordon/src/positron-riu6-a` |
| Branch | `q2/preview-and-show-outputs`, rebased onto upstream `d31d2b158a` on 2026-12-03 (backup branch `q2/preview-and-show-outputs-pre-rebase`) |
| Commits for the first API | `ce60ee8fb2` (API), `40bec2163d` (demo reads the directory through the API), `46b91de88d` (scheme fix), `551e7dfbd3` (remove `getOutputCacheFile`) |
| Uncommitted | Gordon's edit to `extensions/q2-records-demo/demo/4-r-outputs.qmd`, and the `ai-lib` and `extensions/positron-r/ark` submodule pointers (stale checkouts, not mine) |

**Personal fork to delete.** `gordonwoodhull/positron` is a GitHub fork Gordon did not know he had. Nothing of his is
only there: his three spike branches are identical or behind his local copies, the rest are stale mirrors of
colleagues' branches, and it has no open pull requests, stars, or forks. Deleting it needs the `delete_repo` scope
(`gh auth refresh -s delete_repo`, then `gh repo delete gordonwoodhull/positron`) and Gordon's go-ahead. Afterward the
local `origin` remote in both worktrees points at a deleted repository.

## The existing code to promote

All in the fork; none of it is in upstream, so the commits have to carry the pieces they need. Find the fork's
commits with `git log --oneline -S pushCells` on the fork branch (hashes changed in the rebase).

- `quartoPushOutputs.ts` (fork-only file): the command. It reads the active editor, parses the file with
  `cache.parseIpynb(model.uri, text)`, gets `QuartoOutputContribution` from the editor, calls `pushCells`, then
  `cache.flushCache(uri)`.
- `QuartoOutputContribution.pushCells` in `quartoOutputManager.ts`: per cell,
  `findCellByContentHash(hash, preferIndex)`, skip when the cell already shows identical outputs (a live preview
  pushes every cell on every run, and redrawing resizes the editor), else clear, add to the view zone, and
  `saveOutput`.
- `QuartoOutputCacheService.parseIpynb` (renamed from the spike's `spikeParseIpynb`).
- Related fork commits: the looser matcher (prefer the pushed id's index, else the first hash match), the flush
  after a push, and the two that make `pushCells` compare outputs without their random ids.

New code, not in the fork: the lookup by URI, `mergeCells` on the cache service, `applyPushToStash` on the
contribution, `parseIpynb` on the service interface, the extension check, and the main-thread, ext host, protocol,
and `positron.d.ts` plumbing. Leave the demo and the old internal command out of the pull request branch.

## Spikes

These ran on 2026-12-03 in the fork with throwaway code, before Phase A, and decide the fallback ladder. None of
them is a pull request deliverable.

**How they ran.** All seven ran as Playwright tests in the fork (the command in "Fork environment") against a
launched Positron, not by reading code. The throwaway harness had four parts:

- a fork-internal command file (`_spike.inspect`, `_spike.pushCacheOnly`, `_spike.pushLive`,
  `_spike.applyPushToStash`, `_spike.dropStash`);
- a debug accessor on `QuartoOutputContribution` that reports its live outputs and stash;
- a relay command in the demo extension that runs an internal command with arguments from a JSON file;
- the test file itself.

`_spike.pushCacheOnly` is the plan's cache-only sequence (`loadCache`, then `clearCellOutputs` and `saveOutput`
per cell, then `flushCache`) with no editor lookup. `_spike.pushLive` is the live path's lookup: the first editor whose
model URI equals the URI and that has a contribution. The spike documents were small `.qmd` files with three
Python cells that each print one line, and the pushed files were hand-built Positron-cache `.ipynb` files with
distinct texts (`OLD-n`, `NEW-n`, `MERGED-n`). No kernel ran except in the data explorer check (S3). The code is
not committed; its patch is at
`/private/tmp/claude-502/-Users-gordon-src-q2--worktrees-workspace-6/4f2d75d6-c13a-4950-8bf9-9e6ee5e27a15/scratchpad/spike-harness.patch`
(it can vanish with a cleanup), and the fork is back to its earlier state.

- [x] **S1: Does a background tab expose an editor?** **No.** With the document open in a tab that was switched
  away from, in the same editor group, `listCodeEditors()` returned one editor, the group's widget, and its model
  was the document now showing. Nothing had the background document as its model. A push for a background tab
  therefore always takes the cache-only path, which is exactly the state that has a stash. A document is exposed
  only while some group shows it. In S4, group 1 showed the document and group 2 had it in a background tab; the
  list held group 1's editor for the document, and group 2's widget (showing a plain file) as a separate entry.
- [x] **S2: Does the stash hide a cache-only push?** **Yes.** I seeded the document with `OLD-1` to `OLD-3` by a
  live push, switched to a plain tab, and pushed `NEW-1` and `NEW-3` to the cache only. The cache then held
  `NEW-1`, `OLD-2`, and `NEW-3`. After switching back, the editor's state and the page showed
  `OLD-1, OLD-2, OLD-3`, so both pushed cells were hidden. The stash code is needed, which rules out rung 3.
  Control: without the seed (no outputs, so no stash is made), the same push showed `NEW-1, NEW-3` after the
  switch, because the restore read the cache.
- [x] **S3: Does the stash merge work?** **Yes, with one change to the design, and the data explorer survives.**
  - Hash-only merge works for cells that had outputs. Repeating S2 with a merge by `contentHashByCellId` before
    the switch showed `MERGED-1, OLD-2, MERGED-3`. The cache matched.
  - **A hash-only merge misses a cell that had no output before the switch.** This is S7's case below.
  - Data explorer: a document with a cell that ran `pd.DataFrame` (real Python kernel) and a second cell whose
    output was pushed. With a merge (`NEW-1` into the stash, the explorer cell untouched), the page showed
    `NEW-1`, and the inline data explorer was visible with its grid ready after the switch. With the whole stash
    entry dropped (rung 2), the page showed `NEW-1` and the data frame as a plain text table, and the data
    explorer was not visible. So rung 2 costs the explorer, as the plan predicted, and the merge does not.
- [x] **S4: A second editor group.** **A live push leaves a stale stash in the other group, and merging into
  every contribution's stash fixes it.**
  - Setup: group 1 showed the document with a contribution; group 2 first showed the document, then a plain file,
    so group 2's widget held a stash for it. A live push (`NEW-1`, `NEW-3`) took the first editor, group 1's.
  - Without a merge: group 1 and the cache showed `NEW-1, OLD-2, NEW-3`. Group 2's stash still held `OLD-1` to
    `OLD-3`. Revealing the document in group 2 showed `OLD-1, OLD-2, OLD-3`, so the two groups disagreed. The
    reveal did not write the stale outputs back to the cache (the cache stayed `NEW`); I did not check later
    edits or runs in group 2.
  - With the merge applied to every code editor's contribution after the live push (the call returned a merge for
    group 2 and none for group 1, which has no stash), revealing it showed `NEW-1, OLD-2, NEW-3`, the same as
    group 1. So **the live path must also merge into other contributions' stashes**, not only the cache-only path.
- [x] **S5: A closed document.** **Works, and the `loadCache` guard is needed.**
  - With the guard: seed three cells, close, reload the window (so memory is empty and only the disk entries
    remain), then push cell 1 only. The cache held `OLD-2, OLD-3, NEW-1`, and opening the document showed the same.
  - Without the guard (the same steps, with no `loadCache` before the writes): the cache held only `NEW-1`, and
    the document showed `NEW-1`. The disk entries for cells 2 and 3 were gone, so the failure the plan read from
    the code is real.
  - Without a reload, `loadCache` returns the in-memory entry and the push works either way; the guard matters
    after a window start.
- [x] **S6: Window reload.** **Works.** I pushed cell 1 to a closed document in the same session, reloaded the
  window, and opened the document: `OLD-2, OLD-3, NEW-1`. The write reached disk because `flushCache` is awaited.
  (S5 also covered the reverse order, a push after a reload.)
- [x] **S7: What "cannot merge" means.** The stash states seen:

  | State | Seen in | What happened |
  |---|---|---|
  | No stash for the URI | S2 control, S5, S6 | Nothing to do. The restore reads the cache. |
  | Stash, every pushed cell has a hash match | S2, S3, S4 | Merge works. |
  | Stash, a pushed cell has no hash match | new run, called S7 | The pushed cell is a cell that had no output before the switch, so the stash has no hash for it. A hash-only merge returned `merged: 0, noMatch: 1`, and after the switch the page showed `OLD-1, OLD-2` while the cache held `NEW-3`. |

  So a hash-only merge is incomplete, and "cannot merge" is not rare: it is the normal case when a document is
  partly run. I tested the repair: when a pushed cell matches no stash cell, insert it into the stash under its
  own `cellId` and `contentHash` from the pushed file. The page then showed `OLD-1, OLD-2, NEW-3`, matching the
  cache. The restore uses the stash's cell ids as they are and does not check them against the document, so a
  stale id (the document was edited while the tab was away) would at worst draw an output with no matching cell;
  I did not test that, because it is the existing stash behavior. With that repair, no state needs a warning. **The
  warning condition is then: a stash exists for the URI and a pushed cell has an empty `cellId` or `contentHash`
  (an invalid cell).** Such a cell is also what makes `skipped` nonzero on the cache-only path.

**Not tested:** remote or web hosts, untitled documents, R and Julia documents (the stash is language-neutral by
the code), edits to the document while its tab was away and then a push, a later run in the stale group of S4, and
a push into a stash of a document whose editor is open in three or more groups.

**Which fallback rung the answers support.** Rung 1, merge into the stash, with two changes to the original design,
both accepted by Gordon on 2026-12-03. First, an unmatched pushed cell is inserted into the stash under its pushed
`cellId` and `contentHash` instead of only matched by hash through `contentHashByCellId`; the hash-only merge fails
the common partly-run case (S7), and a restore from a nonempty stash never reads the cache. Second,
`applyPushToStash` runs on every code editor's contribution after a live push too, not only after a cache-only push
(S4). Because of the second change, the stash code is needed by the live path, so the two-commit split is dropped
and the method lands as one commit. Rung 2 is a workable fallback but loses the inline data explorer (S3). Rung 3 is
ruled out (S2). The Design and Checklist sections are updated to match.

## Checklist

Tests first, in each phase: write the vitests listed in Phase A and Phase B, and watch them fail, before
the implementation. The two phases land as a single commit. Run vitests with the pinned Node (see the environment section).

**Phase 0: spikes**

- [x] S1 to S7 above, with the answers recorded in this plan (2026-12-03).

**Phase A: the live path** (done, commit `d3cec043bd`)

- [x] Vitests in `mainThreadNotebookFeatures.vitest.ts` (or a new file beside it):
  - an editor with a contribution shows the URI: `pushCells` runs, the result has `live: true`, the cache is
    flushed;
  - an embedded editor on the same model without a contribution is not used, and the call throws and names the
    cause when no editor qualifies;
  - the file is read through the file service, not a hard-coded `file` path;
  - an invalid file throws and names the cause;
  - a URI string with an encoded character resolves to the same document as the editor's model.
- [x] `positron.d.ts`: `LoadOutputsResult` and `loadOutputsFromFile`, with doc comments covering the live and
  cache-only behavior (written for the final API), the split-editor note, and that the file is Positron's cache
  format (`schema` 1).
- [x] Protocol, ext host, `extHost.positron.api.impl.ts`, and main thread, following the pattern of `getOutputCache`
  in commit `3670f66900`.
- [x] Port `pushCells` and `parseIpynb` from the fork; add `parseIpynb` to `IQuartoOutputCacheService`.
- [x] Add `applyPushToStash` to the contribution (hash match, insert when unmatched) and call it on every code
  editor's contribution after the live push. Vitests: a stash with a hash match gets the pushed outputs; a pushed
  cell with no match is inserted; a contribution with no stash for the URI is left alone.
- [x] Run the repo's lint and the unit tests.

**Phase B: the cache-only path** (done, same commit)

- [x] Vitests for `mergeCells` on the cache service:
  - a never-loaded document keeps the disk entries of cells the push does not mention;
  - a pushed cell replaces its entry, with no duplicated outputs;
  - `label` and `source` of the pushed cell are saved;
  - the cache file is on disk when the method returns.
- [x] Vitests for the main thread: no editor shows the URI, so the cache-only path runs, the result has
  `live: false`, and nothing throws; a URI with another extension is rejected and the error names the cause.
- [x] Implement `mergeCells` and the extension check, and replace the no-editor throw with the cache-only path,
  which also calls the stash merge.
- [x] Run the repo's lint and the unit tests; make the single commit.

**Phase C: verify end to end (Playwright, in the fork with the demo)** (done 2026-12-03; T5 fixed by pushing to every editor)

The PR commit is cherry-picked onto the fork branch `q2/load-outputs-e2e` (off `q2/preview-and-show-outputs`, which is
untouched), with the demo switched to the new method in a separate fork commit. Scenario (a) ran through the real path:
`q2.renderAndPush` runs `q2 convert` and calls `loadOutputsFromFile` (the old internal command is removed from the
fork). Scenarios (b) to (d) and the stress cases ran through a throwaway relay command in the demo extension that calls
the API with hand-built cache files, so each case runs in seconds without q2. The relay and the test file are saved
outside both repositories as `stress-harness.patch` in the session scratchpad (they can vanish with a cleanup).

- [x] (a) The document is open and active. `Python - outputs q2 produced appear in the open document` passes (1 of 1).
- [x] (b) The document is open in a background tab while the push arrives (T1): `live: false`, the tab shows the merged
  outputs when it returns, and the cache file matches.
- [x] (c) The document is closed; the outputs appear when it opens (T2, after a window reload): cells the push omits
  keep their outputs.
- [x] (d) On a live push, a cell whose code changed is skipped and the others still apply (T3): `matched 2, skipped 1`.

**Stress cases** (13 in the last run, all passing after the fixes):

- T4 two groups, the second group showing another file: revealing the document in group 2 shows the new outputs.
- **T5 the same document visible in two groups at once: found a visible disagreement and fixed it.** With "take the
  first editor", the second group kept the old outputs. Gordon decided to push to every editor that shows the document;
  both groups now show the new outputs (the unit tests changed to match).
- T6 the document was edited while its tab was away: the edited cell shows nothing, and the pushed output for its old
  code is not drawn against the new code.
- T7 tab churn while the load is in flight (three rounds of six tab switches): final screen and cache agree.
- T8 identical code in two cells: the push goes to the cell at the pushed index.
- **T9 twenty concurrent loads: found a bug and fixed it.** The screen showed the last push while the cache file held
  the first, because concurrent writes finish out of order. Loads of one document now run one at a time (per-URI queue
  in `$loadOutputsFromFile`, with vitests). After the fix the screen and the file agree.
- T10 the document closed while the load is in flight (delays 0, 5, and 20 ms): no error, and the outputs appear on reopen.
- T11 an untitled Quarto document (no extension) is accepted when an editor shows it.
- T12 a non-Quarto URI, a missing file, a non-JSON file, and a JSON file that is not a cache file are each rejected with
  an error that names the cause, and nothing changes.
- T13 a pushed cell with no outputs clears that cell and leaves the others.

Test traps found on the way (not product bugs): view zones below the viewport report no bounding box, so assertions
compare sets of output texts and not positions; and Positron lends cached outputs to a document that has none when its
cell hashes match another document's (`findCacheByContentHash`), so test documents need unique code.

**Still not tested:** remote and web hosts, R and Julia documents, a document renamed or moved after a push, a later run
in the stale group, three or more groups, and large outputs.

**Phase D: the pull request**

- [ ] Update the title and description to cover both methods (the draft below covers `getOutputCache` only). Put
  the open questions about the cache-only path and the stash merge in the description.
- [ ] Run the repo's lint and the unit tests on the PR branch; the pre-commit hook needs the environment below.
- [ ] Push to `upstream` as `feature/notebooks-output-cache-api` (the branch already exists there; ask first, since
  it is outward-facing), and confirm with `git ls-remote`.
- [ ] Delete the personal fork (needs Gordon's go-ahead and the `delete_repo` scope).
- [ ] Reconcile this checklist with what landed, per the repository's plan-completion rule.

## Pull request draft (both methods)

Title: `Add notebooks.getOutputCache and loadOutputsFromFile for Quarto inline output`

`````markdown
Positron persists the inline outputs of Quarto and R Markdown documents as `.ipynb` files in a cache, and restores them when you reopen a document. In normal use, results flow from Positron to Quarto: an extension calls `getOutputCache()` to find the cache and reads the files. This PR adds that method. It also adds `loadOutputsFromFile`, which sends results the other way. The Quarto extension will call it from an opt-in command (name to be decided) that runs a document in a preview outside Positron, and the method hands the preview's results back so that Positron shows them as inline output.

```ts
// Where the cache lives.
interface OutputCache {
  readonly uri: vscode.Uri; // the directory, with one nbformat 4 .ipynb per document
  readonly schema: number;  // the layout version, currently 1
}
positron.notebooks.getOutputCache(): Thenable<OutputCache | undefined>;

// Load outputs into a document.
interface LoadOutputsResult {
  readonly matched: number; // cells whose outputs were applied
  readonly skipped: number; // cells not applied: changed code, running, or not valid
  readonly live: boolean;   // true when an open editor redrew; false when only the cache changed
}
positron.notebooks.loadOutputsFromFile(notebookUri: string, file: vscode.Uri): Thenable<LoadOutputsResult>;
```

The PR has two commits: the first adds `getOutputCache` and ties its `schema` to the cache version, and the second adds `loadOutputsFromFile`.

## getOutputCache

The cache service always writes under the default profile's global storage, so an extension cannot derive the directory from its own storage path, which is scoped to the current profile. `getOutputCache()` resolves to the directory and a layout version.

- A local extension host receives a `file` URI. A remote extension host receives the user-data scheme, because the directory lives on the workbench's machine and the host cannot read it by path. Callers check `uri.scheme` first.
- `schema` equals the `metadata.quarto_cache_version` that the cache service writes into every file, so a caller can refuse a layout it does not know.
- The cache service writes a file in place about one second after an output changes. A reader that watches the directory can see a partly written file and should retry when parsing fails.

## loadOutputsFromFile

The file is in the cache's own format: nbformat 4, with a `quarto_cache_version` equal to `schema`. Each cell carries a `quarto_content_hash` and a `quarto_cell_id` of the form `{index}-{first 8 characters of the hash}-{label, or "unlabeled"}`, which is the form the cache writes and the Quarto extension's exporter produces. Each cell in the file replaces the outputs of the document cell with the same content hash.

The method rejects a document that is not a `.qmd` or `.Rmd` file (an untitled Quarto document that an editor shows is accepted). It also rejects a file that is unreadable, is not in the cache format, or has another `quarto_cache_version`. Each error names its cause.

A preview delivers its results asynchronously, so they can arrive after a user has switched tabs, and they can belong to a document other than the one in the active editor. Loading them therefore works whether or not an editor shows the document, and the user notices nothing: an open editor redraws, and any other document picks the outputs up when it next opens. The caller does not choose between the two cases.

### Two stores of outputs

Positron keeps a document's outputs in two places, and a load updates both.

- **The cache** is the `.ipynb` file on disk that `getOutputCache()` locates. It survives restarts, and it strips data explorer items, which need a live connection.
- **The stash** is an in-memory copy that an editor keeps of a document it switched away from. When the document returns, Positron restores from the stash and never reads the cache. The stash keeps data explorer items, so an inline data explorer reconnects.

Both stores must change, or one of them hides the push: a cache-only push stays invisible in a background tab, and a live push leaves a second editor group's stash stale. After every push, the cells therefore merge into the stash of every code editor. A pushed cell replaces the stashed cell with the same ID, or the same hash and index. A cell with no match is inserted under its own ID. Dropping the stash entry instead is simpler, but it turned an inline data explorer into a plain text table in a test.

### What a load does

- **A document an editor shows** redraws in every editor that shows inline output for it (`live: true`); the sides of a diff editor do not count. A cell is skipped when its code changed or when it is queued or running.
- **A document no editor shows** merges into the cache (`live: false`) and appears when an editor next shows it. Cells the file does not mention keep their outputs.
- **Loads of one document run one at a time**, because concurrent loads wrote the cache file out of order.

### Limits

- Cells with identical code share one cache entry, so pushing one of them can replace the entry of another that the file does not mention. In an editor or a stash, they keep their own outputs.
- A document in a background tab shows its pushed outputs when the tab returns. Until then, `positron.notebooks.getCellOutputs` returns the outputs of its last run, because a push does not update the output manager that it reads for a document with no editor.

## Questions for reviewers

- Is `positron.notebooks` the right namespace for both methods?
- The stash merge reaches into `QuartoOutputContribution` through two new methods, `applyPushToStash` and `canShowOutputs`. Is there a better seam?
- Neither method has a caller in this repository. The demo extension that calls them lives in a fork. Is an API with no in-tree caller acceptable, or do you want one added?

### Release Notes

#### New Features

- N/A

#### Bug Fixes

- N/A

### Validation Steps

Run the unit tests (four files, 88 tests, 75 of them new):

    npx vitest --run \
      src/vs/workbench/api/test/browser/positron/mainThreadNotebookFeatures.vitest.ts \
      src/vs/workbench/api/test/browser/positron/mainThreadNotebookFeaturesSchema.vitest.ts \
      src/vs/workbench/contrib/positronQuarto/test/browser/quartoOutputManagerPush.vitest.ts \
      src/vs/workbench/contrib/positronQuarto/test/browser/quartoOutputCacheServiceMerge.vitest.ts

To check by hand, call both methods from an extension in a window opened with `--profile <name>`:

1. `await positron.notebooks.getOutputCache()` returns a `file` URI that ends in `globalStorage/quarto-inline-outputs`, and it is the same under every profile.
2. Open a `.qmd` file, then call `loadOutputsFromFile` with a cache-format file whose cells carry the hashes of the document's cells. The outputs appear and the result has `live: true`. Switch to another tab and call it again: the result has `live: false`, and the outputs show when you switch back.

Testing covered a local desktop extension host, with 15 end-to-end scenarios in a Playwright harness that is not part of this PR, among them a background tab, a closed document after a window reload, two editor groups, and a diff editor. Remote hosts, web hosts, Windows, R and Julia documents, and three or more editor groups are untested.
`````

The body was written with the reader-expectations methodology (Gopen and Swan) and the Google developer
documentation style guide.

State at 2026-12-03 (late):

- History: two commits on upstream `main` `44a884c19f` (rebased): `678acc91bc` (`getOutputCache`, including the
  `CACHE_VERSION` link for `schema`) and `d3cec043bd` (`loadOutputsFromFile`). Commit 1 passes its own tests (691), and the
  tip passes all 763.
- A blank-slate Opus review of the PR found nine problems; the fixes are in `d3cec043bd`: editors that cannot show
  outputs no longer count (diff sides, inline output off, other languages, which also fixes the non-Quarto check), a
  running or queued cell is skipped, a stale cache restore cannot draw after a tab goes away and back, and the stash
  merge no longer overwrites a cell with the same code at another index. Documented, not fixed: identical-code cells share a
  cache entry, and `getCellOutputs` for a background-tab document is stale. The cell-ID form is now documented in the d.ts.
  A review also found that commit 2's message was still the old text after the history rewrite (the replay ignored the
  edited message); it is now the final text.
- The end-to-end claim in the PR text (15 scenarios) is pending the rerun on the fixed code (agent running); confirm it
  before submitting.
- Upstream `main` is one commit ahead (`3a7ad5625b`, no file overlap, dry-run merge clean).
- The remote branch still holds the old first commit `3670f66900`, so the push needs
  `git push --force-with-lease=feature/notebooks-output-cache-api:3670f66900 origin feature/notebooks-output-cache-api`.
- The personal fork is deleted; `origin` is `posit-dev/positron` in every worktree, with no `upstream` remote. A bundle of
  the local demo branches is at `~/positron-demo-branches.bundle` (made before the latest rewrite; recreate it if you
  want the new tips in it).
- Not done: push, PR creation. Both need Gordon's go-ahead.

## Fork environment: what was repaired and how to run the e2e

The fork's runtime was assembled by hand before the rebase (`.build/` and about 140 `extensions/*/out` and
`node_modules` entries are symlinks into `/Users/gordon/src/positron-spike-s3`). The rebase pulled 315 upstream
commits, which broke it in three ways. All three are fixed in the fork worktree; the repairs are untracked.

- **Node.** Put `/Users/gordon/src/positron-node-24.22.1/node-v24.22.1-darwin-arm64/bin` first on `PATH`. The
  commit hook needs it too.
- **Kallichore.** The supervisor started a 0.1.74 `kcserver`, but the rebased `package.json` pins 0.1.78, and
  startup hung on "Starting…". `extensions/positron-supervisor/resources/kallichore` is now a real directory
  holding 0.1.78 (installed with `npm run install-kallichore`), replacing the symlink into the S3 tree, which is
  untouched. The supervisor's `out/` was recompiled (`npx tsc -p ./` in `extensions/positron-supervisor`).
- **After editing `src`:** `npm run -s transpile-client`. After editing the demo extension:
  `node_modules/.bin/tsc -p extensions/q2-records-demo/tsconfig.json`.
- **Python for the e2e.** The harness needs `POSITRON_PY_VER_SEL` to match exactly one interpreter, and the
  extension runs q2 with Positron's preferred Python. Two runs picked the wrong one (a hatch env without
  `ipykernel`, then `~/.virtualenvs/positron` without matplotlib). Use a venv whose Python version string nothing
  else has:

```bash
uv venv --python /Users/gordon/.local/share/uv/python/cpython-3.13.7-macos-aarch64-none/bin/python3.13 <dir>
uv pip install --python <dir>/bin/python ipykernel matplotlib pandas
```

- **The command** (from the fork root; `Q2_E2E_PATH` must be a q2 with `convert`, `/Users/gordon/src/q2/target/debug/q2`
  was 0.47.0 and worked):

```bash
export PATH=<dir>/bin:<node 24.22.1>/bin:$PATH
unset BUILD
env -u ELECTRON_RUN_AS_NODE -u ELECTRON_NO_ATTACH_CONSOLE \
  POSITRON_E2E_ASSISTANT_PATH=$PWD/extensions/q2-records-demo \
  Q2_E2E_PATH=/Users/gordon/src/q2/target/debug/q2 \
  POSITRON_PY_VER_SEL=3.13.7 POSITRON_PY_ALT_VER_SEL=3.13.7 \
  POSITRON_R_VER_SEL=4.3.2 POSITRON_R_ALT_VER_SEL=4.3.2 \
  npx playwright test test/e2e/tests/quarto/quarto-render-and-push.test.ts -g '<test name>' \
  --project e2e-electron --reporter=line
```

  Omitting the R variables fails the fixture ("Please set env vars"). The Julia tests also need
  `Q2_E2E_JULIA_PROJECT`, which was never set up this session.
- **Pre-commit hook in the PR worktree.** It needs `node_modules` and `build/node_modules`, which the PR worktree
  lacks. Both are symlinks to the fork's (untracked, ignored). Do not bypass the hook with `--no-verify`.

## Results so far (2026-12-03)

All with the first API and the demo reading the directory through it:

- Vitest: the `mainThreadNotebookFeatures` suite passes (15 of 15 on the PR branch), the demo extension's
  vitests pass.
- Playwright: command 2 then command 3 under a **non-default profile** passes. Command 3 under the default
  profile passes. Command 2 with plot, data frame, warning, and message passes with a matplotlib venv.
- The e2e found a real bug in the first draft of the API: the cache directory arrived as a `vscode-userdata:` URI,
  which an extension can't read by path. Fixed in `46b91de88d`.
- Open and not caused by the API: `q2.previewAndPush` ("editing the table cell leaves the other outputs in place",
  line 607) fails when Positron's preferred Python lacks matplotlib (reproduced with `q2 convert` by hand). A flaky
  "q2 that exits 2 is reported as too old" test passed on rerun. The three Julia tests did not run.

## Handoff

Resume at Phase 0, the spikes. Read this plan, then the fork's `quartoPushOutputs.ts`, `quartoOutputManager.ts`
(`pushCells`, `_stashedOutputsByUri`, `_loadCachedOutputs`), and `quartoOutputCacheService.ts` (`saveOutput`,
`loadCache`, `_performWrite`). Nothing in the plan is built. Do not push, rename remote branches, or delete the
personal fork without Gordon's approval. Gordon's preference for this work: bring design questions in plain text with
a default for each, and wait for the answers.
