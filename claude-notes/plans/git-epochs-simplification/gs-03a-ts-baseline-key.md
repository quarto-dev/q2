---
title: 'GS-3a: TypeScript baseline key: baselineKey, the line-ending comparison, the ./baseline export, and the contentKey migration'
date: 2026-12-02
description: 'Adds baselineKey and diskEqSynced in a Node-only baseline.ts exported as ./baseline, reads the baseline-key and baseline fixtures, and migrates the old contentKey callers onto baselineKey, so the extension has one key function that the document kind (never a NUL sniff) parameterizes.'
status: done
depends-on: [gs-1]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-3a"
files: ["vscode-sync-experiment/vitest.config.ts", "vscode-sync-experiment/src/core/origination/dirty.ts", "ts-packages/quarto-git-epochs/README.md", "ts-packages/quarto-git-epochs/src/probe.ts", "vscode-sync-experiment/src/core/origination/select.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-1](gs-01-fixtures.md) ·
**Branch:** `gs/3a-ts-baseline-key`. **Split from the earlier GS-3** (decision BC): GS-3b holds the pure decision
functions, the record type, and the replay.

## Goal

One function names the extension's last-synced content: `baselineKey(bytes, binary)` (decision T, [the
contract](../../designs/git-epoch-registry-contract.md#last-synced-baseline)). This plan builds it in a Node-only entry
of `ts-packages/quarto-git-epochs`, pins it with the GS-1 fixtures, and moves every caller of the old `contentKey` onto
it, so that nothing keeps the NUL sniff that could disagree with the document kind. It touches no extension logic:
[GS-12a](gs-12a-extension-baseline.md) and later plans call `baselineKey`.

## Tests first

- [x] `src/baseline.test.ts`: reads `fixtures/decision-tables/baseline-key.json` (rows `{ id, kind, text?, hex?,
  expected }`) and asserts `baselineKey(bytes, kind === 'binary') === expected` for every row (the same text and the
  same text with CRLF give equal keys, and so does the same text with a lone CR, because `normalizeText` folds `\r\n` and
  a bare `\r` alike; an edit differs; a text file whose bytes contain a NUL is still keyed as text
  when `binary` is false; a binary file is its raw byte hash), and reads `decision-tables/baseline.json` (rows `{ id,
  kind, disk, checkpointHash, expected: { diskEqSynced } }`, `disk` as hex for a binary row) and asserts
  `diskEqSynced(bytes, checkpointHash, kind === 'binary')`. It fails because `src/baseline.ts` does not exist.
- [x] `src/probe.test.ts` (the `contentKey` block near lines 258 to 264) pins the old return value (normalized text,
  `'a\nb\n'`, and a NUL sniff). Replace the block with a test that the probe module no longer exports `contentKey`
  (`expect('contentKey' in await import('./probe.js')).toBe(false)`), and see it fail first.

## Checklist

- [x] `src/baseline.ts` (new; **Node-only**: `import { createHash } from 'node:crypto'`, and
  `normalizeText` from `./arrival.js`, as `probe.ts` imports them near lines 7 to 10; it hashes synchronously, and
  WebCrypto is async):

  ```ts
  /** `sha256:` and the hex digest of the CRLF-normalized UTF-8 text, or of the raw bytes when `binary`. Never sniffs. */
  export function baselineKey(bytes: Uint8Array, binary: boolean): string;

  /**
   * True when the checkpoint hash (`sha256:<hex>` of a text as read, or of the bytes for a binary file) equals the
   * hash of the disk, with line endings folded: raw, CRLF folded to LF, and LF expanded to CRLF. A binary file
   * compares raw bytes only. The TypeScript twin of the hub's `disk_eq_synced` (GS-2), which takes the same
   * `binary` flag (the hub's `kind`).
   */
  export function diskEqSynced(disk: Uint8Array, checkpointHash: string, binary: boolean): boolean;
  ```

  For a text key, decode the bytes as UTF-8, fold CRLF to LF with `normalizeText`, then hash the UTF-8 bytes of the
  result. `normalizeText` (arrival.ts near line 39) is `s.replace(/\r\n?/g, '\n')`, so a bare CR folds to LF as well; the
  `baseline-key.json` lone-CR row pins that. `binary` is a parameter that the caller takes from the document kind
  (`isBinaryExtension` in `quarto-automerge-schema`, or the `binary` flag of a `PublishFile`, `select.ts` near line 23;
  `TrackedFile` carries no such flag), and the function never inspects the bytes.
- [x] `package.json`: add a `./baseline` subpath to the `exports` map, beside `./probe` (the map has only `.` and
  `./probe`): `{ "types": "./src/baseline.ts", "source": "./src/baseline.ts", "import": "./dist/baseline.js" }`. The
  `tsconfig.json` already compiles `src/**/*` into `dist/`. Do **not** export `baselineKey` or `diskEqSynced` from
  `src/index.ts`: the root is browser-safe (no `node:` import) and is bundled from source by `hub-client` and
  `q2-preview-spa`. No build is needed for the extension's tests or bundle: vitest
  (`vscode-sync-experiment/vitest.config.ts` near lines 13 and 14) and esbuild (`esbuild.mjs` near line 45) resolve
  `@quarto/quarto-git-epochs/baseline` by its `source` condition, as they resolve `/probe` today, so `dist/baseline.js`
  matters only to a consumer that resolves the `import` condition (plain Node).
- [x] Remove `contentKey` from `src/probe.ts` (near line 34) and with it the `createHash` and `normalizeText` imports
  if nothing else in the file uses them (a grep of the file finds only that function). Migrate every caller:
  - `vscode-sync-experiment/src/core/origination/dirty.ts` (imports it near line 8, uses it near line 21): the
    comparison becomes `baselineKey(head, f.binary) === baselineKey(disk, f.binary)` for both text and binary
    (`f.binary` is a `PublishFile` field already in scope on the line, so the old `Buffer.equals` branch for binary goes), imported from
    `@quarto/quarto-git-epochs/baseline`.
  - `src/scenarios.test.ts` (imports it near line 13, and calls it near lines 35, 41, 80, 86, and 94): keep a
    `Set<string>` of the paths written by `writeBinary` steps and pass `binary = binaryPaths.has(path)`; blob bytes
    of a tracked path use the same set.
  - `src/probe.test.ts` (above).
  - `ts-packages/quarto-git-epochs/README.md` near line 26: the row for `probe` lists `createGitProbe` only, and a new
    row `baseline` (Node only: `baselineKey`, `diskEqSynced`; import from `@quarto/quarto-git-epochs/baseline`).
    [GS-26](gs-26-docs.md) adds the later exports.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs`, and the vitest suite and
  typecheck in `vscode-sync-experiment` (the `dirty.ts` change).

## Out of scope

Calling `baselineKey` for a baseline (GS-12a and later). The decision functions, the record type, and the replay (GS-3b).

## Notes from the run

- `baselineKey`/`diskEqSynced` live in `src/baseline.ts`, exported as `./baseline` and not from the browser-safe root.
  `diskEqSynced` for text checks the raw hash, the CRLF-folded hash, and the LF-expanded-to-CRLF hash.
- `contentKey` is gone from `probe.ts` (with its `node:crypto` and `normalizeText` imports). The old key was the
  normalized text itself; the new key is a hash, so `scenarios.test.ts` compares hashes (the `''` sentinel for a missing
  disk file still differs from any hash). `dirty.ts` now compares `baselineKey` for text and binary alike.
- Gate: `ts-packages/quarto-git-epochs`: vitest 260 passed, 2 skipped, typecheck ok. `vscode-sync-experiment`: vitest
  460 passed, 1 skipped, typecheck ok (including `e2e` and `demo`). The worktree needed `npm install` at the root first
  (stale `node_modules`, missing workspace links); the resulting `package-lock.json` churn was reverted.
- Not user-visible, so no end-to-end run beyond the fixture-driven tests and the real-repo scenario runner.
- Snapshots: none.

## Clears

[GS-3b](gs-03b-ts-pure-core.md) can start.
