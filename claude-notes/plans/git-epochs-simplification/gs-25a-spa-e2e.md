---
title: 'GS-25a: The preview SPA e2e suites follow the new behavior'
date: 2026-12-01
description: Updates the q2-preview-spa Playwright suites for the per-file decision (the same doc after a stash, reset, restore, or checkout --, a discarded decision with no flip, the discard notice in the editor embed, no notice after a commit) and asserts that a real hub's discard reaches the editor embed as a change that carries the discard marker, so the browser shows the single-file discard notice, and that a browser that loads the document afterward shows none.
status: done
depends-on: [gs-11, gs-19a, gs-19b, gs-24]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-25a"
files: ["q2-preview-spa/e2e/helpers/gitRepo.ts", "q2-preview-spa/e2e/git-epochs-viewer.spec.ts", "q2-preview-spa/e2e/helpers/editor.ts", "q2-preview-spa/e2e/embed-git-epochs.spec.ts", "hub-client/src/components/SwapNotices.tsx"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-11](gs-11-browser-discard-notice.md), [GS-19a](gs-19a-participation-rust.md), [GS-19b](gs-19b-gate-triggers-rust.md),
[GS-24](gs-24-fixtures-cleanup.md) (`depends-on: [gs-11, gs-19a, gs-19b, gs-24]`) · **Branch:** `gs/25a-spa-e2e`. **Split from the earlier GS-25** (decision AH): the
VS Code and demo suites are [GS-25b](gs-25b-vscode-demo-e2e.md), the real-binary scene is
[GS-25c](gs-25c-real-binary-scene.md).

## Goal

The per-file decision changes what a reset, a stash, and a commit do and say, so every suite that asserted the old
behavior changes with it. These suites run only in the e2e legs, so this plan runs the SPA ones.

The suites in this plan, `git-epochs-viewer.spec.ts` (S10, near line 137, waits for `reset` or `retired`) and
`embed-git-epochs.spec.ts` (S10, near line 227, waits for a `discarded` decision), go red when GS-6a lands and stay red until this plan fixes them: the epic's
"every plan leaves the suite green" holds for the unit and integration suites only. No push happens in between.

## Checklist

- [x] Re-grep before editing: `reset`, `retired`, `discarded`, `superseded`, and the decision kinds `flipped`,
  `seeded`, `moved-forward`, and `switched` across `q2-preview-spa/e2e`; list readers not named below in "Notes from
  the run". The decision-kind hits are `git-epochs-viewer.spec.ts` near lines 48 (`moved-forward`) and 63 (`flipped`),
  and `embed-git-epochs.spec.ts` near lines 62, 94, 161, 169 to 170, and 185, with a stale comment near line 163 (it
  says the decision is `seeded` because arrival fell to the step 5 fallback; step numbers are gone after GS-6a). Audit
  each against the decision table the way GS-25b audits the hub e2e: change the expectation where the per-file decision
  changes the row or the kind, and where one stays, add a comment saying which row it pins. S7 (embed spec near line
  185, which asserts no `flipped` after a save then commit) stays but names row 1.
- [x] **Git helpers.** `q2-preview-spa/e2e/helpers/gitRepo.ts` has `git(...args)` (near line 81), `resetHard`,
  `switch`, `switchCreate`, and `commitAll`, but no `stash`, `restore`, or `checkoutFile`. Call `repo.git('stash')`,
  `repo.git('restore', 'a.qmd')`, and `repo.git('checkout', '--', 'a.qmd')` directly; do not add wrappers for three
  one-line calls.
- [x] **Rebuild before running.** The e2e legs run against the embedded bundles, and a plain `cargo build` leaves them
  stale (`AGENTS.md`: the preview and `--ui editor` sections). GS-11 changes `hub-client/src`, which is embedded by
  `include_dir!`, so a stale build shows no browser notice and a legitimate run fails. Run, in this order,
  `cd hub-client && npm run build:wasm`, `cargo xtask build-q2-preview-spa`, `cargo xtask build-hub-client-embed`, and
  `cargo build --bin q2`, and record that in "Notes from the run".
- [x] `q2-preview-spa/e2e/git-epochs-viewer.spec.ts` (S10 at line 129; its `waitForDecision` at line 137) and
  `embed-git-epochs.spec.ts` (S10 at lines 215 to 229): the S10 reset tests. Text assertions after a stash or a reset
  also pass under the old retire behavior, so each test asserts what only the new behavior produces: **the pointer
  `files[path]` in the index keeps the same document id**; **the status route's decisions show `kind: "discarded"` with
  `row: "2"` and no `flipped` decision after it** (GS-8 already changed the embed spec's last assertion to wait for `d.kind === 'discarded'`, which needs no numeric
  count, so this plan adds the `row` and no-`flipped` checks to it; the viewer spec's `waitForDecision` list still names
  `reset` and `retired`, and this plan changes it to the new kinds); and the
  document text after the discard (the deletion), not only the text after the pop. Cover `git stash`, `git reset
  --hard`, `git restore`, and `git checkout -- file` (the last two reach row 2 through the gate's index trigger,
  decision S), each on a file that was first made dirty and synced, and a commit, after which the pointer is the same
  document and the decision is a relabel (`moved-forward`), not a discard.
- [x] **The read-only viewer is not a receiver of the discard marker (decision AR).** `git-epochs-viewer.spec.ts`
  asserts the same document, the `discarded` decision, and that the viewer's re-render shows the deletion; it asserts no
  notice, because the viewer mounts none. The notice assertions live in `embed-git-epochs.spec.ts`, the editor embed
  that `q2 preview --ui editor` serves (hub-client). **The discard reaches the browser as a change** (decision AX): the
  hub's row 2 merge commits with the change message `git:discarded` (GS-10), and the page's change handler reads it
  with `getChangesMetaSince` (GS-11). With the file open in each of the two guests (`guestsOnA`), after `git stash`,
  `git reset --hard`, `git restore`, and `git checkout -- file` each guest shows **`NOTICE_OWNER_DISCARDED_THIS_FILE`**
  in the page's `aria-live` region (`SwapNotices.tsx`), because exactly one file changed and it is the open one (the
  single-file form of GS-9); after a commit it shows none. Two more assertions pin the replay rule (decision AY): a
  third guest that loads `a.qmd` **after** the discard shows no notice (a fresh load announces nothing), and the two
  guests that had the file open show the notice once, not once per change in the burst. Assert the text by importing
  the constant from `@quarto/quarto-git-epochs` rather than copying the string. This is the second check against a
  real hub of the live sync from samod to automerge-repo that spike 3 did not run (GS-17b made the first, with a
  headless follower, and GS-25c repeats it on the real-binary scene). If it fails, stop and tell Gordon: the
  ephemeral-message fallback applies and GS-9, GS-10, GS-11, GS-17a, and GS-17b return to that design (its full spec is in
  git: `git show fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md`, the "Presence messages" and "Discard
  marker" sections). If it passes, record in "Notes from the run" that the marker arrived through samod sync.
- [x] `q2-preview-spa/e2e/helpers/editor.ts` (the `decisions` type of the status body, line 76:
  `{ kind, time_ms, files, step, discarded }[]`) takes GS-8's new shape (`time_ms`, `row`,
  `arrival`, no `step`, no numeric `discarded`); GS-8 already made the type change, so this plan only adds the
  assertions above on top of it.
- [x] `.github/workflows/q2-preview-spa-e2e.yml`: add `crates/quarto-git-epochs/**` to the pull-request path triggers
  (it lists `ts-packages/quarto-git-epochs/**` and `crates/quarto-hub/**` but not the Rust crate), and keep the workflow
  in step with `cargo xtask verify`.
- [x] Gate: run the e2e legs that apply (`cargo xtask verify --e2e` includes them, after the rebuild above) and record
  what ran and what did not. A leg that needs a display or Windows is flagged for GS-28.

## Out of scope

The VS Code e2e and demo (GS-25b), the real-binary scene (GS-25c), docs (GS-26), Windows (GS-28).

## Notes from the run

- **Re-grep result.** Decision-kind readers beyond those named: none outside the two specs. `reset`, `retired` and
  `superseded` appear nowhere else under `q2-preview-spa/e2e`.
- **Audit.** Viewer S1 and embed S1 pin the relabel (`moved-forward`, row 3: the text was synced, then committed);
  embed S7 pins row 1. Embed S6 changed: under jj the working copy is never a registered commit, so every arrival is
  `seeded` at row 5 and `flipped` never appears (the old test expected `flipped` first). Viewer S2 changed: the viewer
  hub is read-only, and a read-only arrival creates an unregistered document and records no decision, so the test now
  asserts no `flipped`.
- **Index pointer.** The status route does not carry `files[path]`, so the new helper
  `q2-preview-spa/e2e/helpers/indexPointers.ts` joins the hub as a throwaway memory-backed `quarto-sync-client` peer
  (index id from `GET /health`, socket `/ws`) and returns `path -> docId`. This adds `@quarto/quarto-sync-client` and
  `fake-indexeddb` to the SPA's `devDependencies` (two lines in `package-lock.json`, edited by hand because an
  offline `npm install` pruned the lockfile).
- **S10.** Embed: four discard variants (`git stash`, `git reset --hard`, `git restore a.qmd`,
  `git checkout -- a.qmd`), each on a file made dirty and synced first, assert the pointer is unchanged, the deletion
  shows in both guests, `discarded` decisions are all row `2` with no `flipped` after, `NOTICE_OWNER_DISCARDED_THIS_FILE`
  (imported from `@quarto/quarto-git-epochs`) in each guest's `discard-notice`, exactly one notice per guest after the
  burst, and none in a third guest that loads the file afterward. A commit variant asserts the relabel, the same
  pointer, and no notice. The viewer S10 asserts the same pointer, row 2, no `flipped`, the deletion, and no notice
  (decision AR). The notice text is matched with `toContainText` because the toast also holds its dismiss button.
- **The discard marker arrived through samod sync.** The notice reached both open guests in all four variants against
  the real hub, so the ephemeral-message fallback does not apply.
- **Rebuild.** In order: `cd hub-client && npm run build:wasm`, `cargo xtask build-q2-preview-spa`,
  `cargo xtask build-hub-client-embed`, `cargo build --bin q2`; all succeeded.
- **Gate.** `npx playwright test --project=chromium --project=firefox --project=embed git-epochs-viewer
  embed-git-epochs`: 33 tests; 32 passed on the full run and the one failure (firefox viewer S4, which this plan did
  not change) passed 3 of 3 on rerun alone, so it was load flakiness at six workers. Not run: the full
  `cargo xtask verify --e2e` (other e2e suites belong to GS-25b and GS-25c); nothing here needs a display or Windows.
- **Workflow.** `crates/quarto-git-epochs/**` added to the pull-request path triggers of
  `.github/workflows/q2-preview-spa-e2e.yml`.

## Clears

[GS-26](gs-26-docs.md) (`depends-on: [gs-25a, gs-25b, gs-25c]`) waits for this plan with GS-25b and GS-25c.
