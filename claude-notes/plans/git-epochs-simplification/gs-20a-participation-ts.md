---
title: 'GS-20a: Participation attributes in the TypeScript probe and the extension (R1)'
date: 2026-12-01
description: 'The TypeScript twin of GS-19a. Adds a filterAttributes probe call and uses it in the clone peer, origination, and the headless publisher, so files with a filter, ident, or working-tree-encoding attribute do not participate, without treating a file that only gained such an attribute as removed from git.'
status: done
depends-on: []
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-20a"
files: ["ts-packages/quarto-git-epochs/src/probe.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "ts-packages/quarto-git-epochs/src/probe-types.ts", "ts-packages/quarto-git-epochs/src/scenarios.test.ts", "ts-packages/quarto-git-epochs/src/probe.test.ts", "vscode-sync-experiment/src/core/origination/originate.test.ts", "vscode-sync-experiment/src/headless/publish-git.ts", "vscode-sync-experiment/src/core/origination/originate.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** nothing ·
**Branch:** `gs/20a-participation-ts`. **Split from the earlier GS-20** (decision AH): the gate triggers are [GS-20b](gs-20b-gate-triggers-ts.md).

## Goal

The same rule as [GS-19a](gs-19a-participation-rust.md) in `ts-packages/quarto-git-epochs/src/probe.ts`, the clone
peer's `participating()` in `clone-sync.ts`, origination's file selection, and the headless publisher. A clone peer
today detaches such a file at every checkout.

**The attribute rule** ([contract, Participation](../../designs/git-epoch-registry-contract.md#participation)): an
attribute counts as set when `git check-attr` reports any value other than `unspecified` or `unset`. `filter=lfs`,
`ident` (reported as `set`), and `working-tree-encoding=utf-16` exclude a file; `-filter` (reported as `unset`) and an
attribute that no pattern mentions do not.

**Signatures.** `GitProbe.lsTree(): Promise<TrackedFile[]>` (`probe-types.ts` near line 64) keeps returning **every**
tracked regular file, so its signature and its callers do not change: `core/clone/attach.ts` near line 110 (the shallow
identity check), `core/clone/clone-sync.ts` near line 277, `core/origination/select.ts` near line 103,
`headless/publish-git.ts` near line 32, and `scenarios.test.ts` near line 71. Participation is a separate call that the
callers that care make:

```ts
// GitProbe (probe-types.ts) and the NodeGitProbe implementation (probe.ts)
/** The subset of `paths` (project-relative, `/` separated) that carries a filter, ident, or working-tree-encoding attribute. */
filterAttributes(paths: string[]): Promise<Set<string>>;
```

`NodeGitProbe` is the only implementor of `GitProbe` (a grep finds no other), so no fake needs the method. The Rust twin
adds `TreeListing`, `ls_tree_listing`, and `Decision.tree_paths` (GS-19a); the shapes differ on purpose, because the
TypeScript `lsTree()` was never filtered.

## Tests first

- `probe.test.ts` (fails: no `filterAttributes`): a temp repo with a fake filter configured in the repository
  (`git config filter.fake.clean cat`), an `ident` file, and a `working-tree-encoding` file. Cover the outputs of the
  rule, the same cases as GS-19a's Rust test: a file with no matching attribute (`unspecified`, not marked), one with
  `-filter` (`unset`, not marked), one with `ident` (`set`, marked), one with a value (`filter=fake`, marked), and one
  with `working-tree-encoding=utf-16` (marked). An empty path list returns an empty set and starts no subprocess.
- `clone/clone-modes.test.ts` (new case, through `makeCloneEnv` with `prepare` writing `.gitattributes`
  `*.qmd filter=fake` and the filter config on a branch): a checkout across a version of a filtered file does not
  detach it (`cloneState().detached` stays empty) and it syncs as an ordinary file (the disk edit reaches the
  document). Fails today: the file takes the decision path and detaches.
- `origination/select.test.ts` and `originate.test.ts`, origination: `selectFiles` takes its files from
  `probe.lsTree()`, and `originate` registers every file that carries a `blob` at generation 0. A filtered or `ident`
  file is not a participating file, so it must not get a registry key, but it is still shared (it syncs as an ordinary
  file). Assert only this: the file is **published** (it is in `files` and in the index), its `PublishFile` has **no
  `blob`**, and the sidecar has **no key** for it. The startup record and a baseline for it are GS-17a's
  origination test: nothing in this plan's closure writes the record. Fails: `selectFiles` leaves `blob` on every file.
- `headless/publish-git.test.ts`: `publishGit` also registers tracked files with no attribute check
  (`publish-git.ts` near lines 32 to 52). A marked file gets a document and an index entry but no sidecar key.
- The removal trap (`clone/clone-modes.test.ts`): a commit adds `*.qmd filter=fake` to `.gitattributes`. `decide()`
  computes `removedNow` from `Object.keys(this.blobs)` minus the tree (near line 344), so every file would look removed
  from git and an owner would delete its pointer entries. Keep "excluded by attribute" separate from "removed from
  HEAD". Assert that no path is reported removed, no `markRemoved` runs, and no pointer entry is deleted (a
  `NOOP`-writer batch has an empty `removals`). It is a guard test: it is green on today's code (nothing is filtered
  yet) and goes red as soon as `participating()` filters without `tracked`. Run it that way: add the filtering to
  `participating()` first and see it fail, then add `tracked` and see it pass.

See each fail before the change.

## Checklist

- [x] `probe-types.ts` and `probe.ts`: add `filterAttributes(paths)`. One `git check-attr -z --stdin filter ident
  working-tree-encoding` call for the whole list (`run(args, input)` already takes stdin; the input is the paths joined
  with NUL, the output is `path NUL attribute NUL value NUL` triplets), applying the rule above to each reported value.
  Paths are relative to the probe's `cwd`, as `lsTree` returns them. Return the set of paths for which any attribute is
  set.
- [x] `core/clone/clone-sync.ts`, `participating()` (near line 275, which feeds `this.blobs`): it changes from
  `Promise<Record<string, string>>` to
  `Promise<{ blobs: Record<string, string>; tracked: Set<string> }>`. `tracked` is every tracked regular file that
  `isIgnored` does not exclude (the **unfiltered** tree); `blobs` is `tracked` minus the paths `filterAttributes`
  marks, with each path's HEAD blob. Its two callers change: `start()` (near line 227) and `decide()` (near line 333).
  `decide()` assigns `this.blobs = blobs` and computes `removedNow` as the paths in `this.blobs` that are absent from
  `tracked`. A path that becomes marked leaves `blobs` without being removed: it stops being decided and syncs as an
  ordinary file. [GS-13a](gs-13a-clone-decide.md) rewrites `decide()` later and must keep removals computed from the
  unfiltered tree; this plan's removal-trap test is what protects that rule, and GS-13a must not delete it.
- [x] `core/origination/select.ts` (near line 103): after `probe.lsTree()`, call
  `probe.filterAttributes(tracked.map((t) => t.path))` and leave `blob` off the `PublishFile` of a marked file
  (`rels` already allows a missing `blob`, as for a plain folder). `originate.ts` near line 117 already registers only
  files that carry a `blob`.
- [x] `headless/publish-git.ts` (near lines 32 to 52): call `probe.filterAttributes` on the tracked paths and skip
  `registry.register(...)` for a marked file; its document, its index entry, and its `docs[f.path]` entry stay.
- [x] `core/clone/attach.ts` near line 110 (`verifyIdentity`) keeps the unfiltered `lsTree()`: it compares tracked
  blobs with the registry's, and a marked file only lowers the overlap slightly.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs` and `vscode-sync-experiment`.
  The fake filter uses `cat`; flag it for GS-28 (it needs a Unix `cat` on `PATH`).

## Out of scope

The gate triggers (GS-20b), the Rust probe (GS-19a), and the origination startup record (GS-17a).

## Notes from the run

- Tests first: the probe tests failed with `filterAttributes is not a function`; the select, originate, and publish
  tests failed on the missing exclusion; the clone test failed with `a.qmd` detached; the removal trap went red with
  filtering on and `removedNow` computed from the filtered tree, then green with `tracked`.
- Decided: the clone test's fake filter uses a smudge that changes the content (`sed "s/^/S:/"`), because a `cat`
  filter leaves disk equal to the blob and the file never detaches. It also needs another peer's canonical doc on the
  new blob, as `detachedA` does. It needs Unix `sed` on `PATH` (Git for Windows provides it); the probe, select,
  originate, and publish tests use `cat`. Flag both for GS-28.
- Decided: `.gitattributes` is itself a tracked participating file, so the tests expect it in the sidecar.
- `verifyIdentity` in `attach.ts` keeps the unfiltered `lsTree()`, as planned; no change.
- Gate: `npx vitest run` and `npm run typecheck` pass in both packages (package: 425 passed, 4 skipped; extension:
  503 passed, 1 skipped). One unrelated flake in `join.test.ts` (ENOTEMPTY on temp-dir teardown) passed on rerun.
- No snapshot files changed.

## Clears

[GS-13a](gs-13a-clone-decide.md) waits for this plan (removals come from the unfiltered tree, and a filter-attribute
file never reaches `decide`). GS-25b waits for it together with GS-20b, GS-21, and GS-24.
