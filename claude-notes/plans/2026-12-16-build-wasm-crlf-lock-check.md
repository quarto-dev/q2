---
title: 'build-wasm.js skips the wasm-bindgen version check on a CRLF Cargo.lock (bd-zjjlbcnv)'
date: 2026-12-16
description: 'The lock-version regex in build-wasm.js only matches LF, so on a Windows CRLF checkout the wasm-bindgen CLI check is silently skipped and a mismatched CLI only fails about 13 minutes later; accept CRLF and make an unreadable version fatal.'
status: in-progress  # done once the PR's TS Test Suite passes
braid:
  strand: bd-zjjlbcnv
---

**Worktree:** `.worktrees/bd-zjjlbcnv-build-wasmjs-skips-wasm` (branch `braid/bd-zjjlbcnv-build-wasmjs-skips-wasm`, based on `main` @ `22ef9e49a`)

## Outcome

Implemented as specified below: extraction in `f52ecc7c1`, CRLF-aware parse and hard errors in `69037aa32`, changelog in `0792da259`. Verified 2026-12-16: `npx vitest run src/services/wasmBindgenLock.test.ts` (4 passed), `npx tsc -b` and `npm run lint` clean, and the step 5 scratch run with a CRLF lock (0 bare LF) set to `0.2.999` exits 1 with the version-mismatch error before `Step 1/3`. The same scratch with the lock deleted exits 1 with the read error and path; with a lock without a `wasm-bindgen` package, exits 1 with the parser guidance; with the real CRLF lock, prints no warning and reaches `Step 1/3`. Remaining gate: the PR's TS Test Suite (`npm run build:all`).

## Triage verdict

**Ready to design.** The defect is reproduced at HEAD and the fix is one regex plus a small policy choice (warning vs hard error).

## Issue context

Priority 2 bug, filed 2026-12-16. `lockedWasmBindgenVersion()` in `hub-client/scripts/build-wasm.js` matches `name = "wasm-bindgen"\nversion = "…"` against `crates/wasm-quarto-hub-client/Cargo.lock`. On a Windows checkout with `core.autocrlf=true` the file has CRLF endings, the match fails, and `checkWasmBindgenVersion()` only warns and returns. The ~13 minute wasm32 release build then fails at the wasm-bindgen step on a schema mismatch (CLI 0.2.108, lock 0.2.114).

## Dependency graph

- **discovered-from** bd-e1x239z5 (in progress): found while rebuilding the WASM for that strand's E2E work.
- **discovered-from** detail (bd-e1x239z5, read in full): a hub-client E2E fix whose next step is `npm run build:wasm` on Windows for the App.test.tsx work; that rebuild is where the stale-CLI failure was hit. It does not depend on this fix.
- **parent-child** bd-eehxwr29 (open epic, "Enforce preserve line-ending policy across q2"): a reader that assumes LF is the epic's bug class. bd-mv2ggmr5 (closed, PR #353) pinned only pampa fixtures and snapshots, so `Cargo.lock` is still unpinned (`git ls-files --eol`: `i/lf w/crlf attr/`). The epic design (`claude-notes/designs/byte-offset-invariant.md`, on branch `docs/line-ending-handling-analysis`, not on `main`) scopes the invariant to source bytes and puts served build artifacts out of scope; a build script reading a lock file is tooling, so tolerating CRLF in the reader is the right class of fix, not a preserve-policy question.
- No `blocks` or `related` edges.

## What the code looks like today

Reproduced at HEAD with Node against the worktree's CRLF lock file:

```text
crlf: true
old regex (\n):     null
new regex (\r?\n):  0.2.114
```

`hub-client/scripts/build-wasm.js:99` is the local preflight reader; `checkWasmBindgenVersion()` (line 113) downgrades `null` to `console.warn` and returns. It runs at line 156, after the `Q2_WASM_PREBUILT=1` early return (lines 144-153), so the prebuilt path never checks. Other readers of the lock:

- `crates/xtask/src/dev_setup.rs:40-47` does not read the lock: it hardcodes `required_version: Some("0.2.114")`. CRLF does not affect it, but it can drift from the lock (out of scope here).
- Six CI workflows (`build-local-editor`, `hub-client-e2e`, `q2-preview-spa-e2e`, `release-pipeline`, `ts-test-suite`, `vscode-extension-e2e`; `build-local-editor` reads the WASM-crate lock, the other five the root `Cargo.lock`) read the version with `awk '/^name = "wasm-bindgen"$/{getline; …}' Cargo.lock`. Run in Git Bash on this machine against the CRLF lock, that exact awk line prints `0.2.114`, the same as on an LF copy, so it is not affected here (MSYS awk reads the file in text mode; the behavior of a Windows runner's awk was not checked). On the default Linux and macOS runners the checkout is LF (not checked for the Windows runners).

The script has no test today, and it cannot be imported by one: line 211 calls `buildWasm()` at module scope, so an import would start a build. `hub-client/vitest.config.ts` collects only `src/**/*.test.ts(x)`, but existing tests under `src/` already import scripts from outside it (`hub-client/src/pandoc/pruneEmbedDist.test.ts:5` imports `../../../scripts/prune-embed-dist.mjs`), so no config change is needed.

## Proposed phases (draft)

- Phase 0 — Test plan: extract the parse into a side-effect-free `.mjs` module next to `build-wasm.js` (no shebang, and no call at import time), and write a unit test under `hub-client/src/` on synthetic LF and CRLF lock text, plus text with no `wasm-bindgen` entry (null). Confirm the CRLF case fails first.
- Phase 1 — Change the regex to `\r?\n` (chosen over splitting into lines: same behavior, smaller diff) and make a null version a hard error. Implementation starts only on Chris's go-ahead.
- Phase 2 — Verify end to end with a scratch copy of the script tree (see "Implementation spec", step 5). The strand's original proof (mismatched CLI, exit before `Step 1/3`) also passes on an LF lock today, so it does not exercise this bug.

## Implementation spec

Everything an implementer needs; follow it in order. Work in this worktree, on this branch. Do not push.

1. **Extract (behavior-preserving).** Create `hub-client/scripts/wasm-bindgen-lock.mjs` (no shebang, no top-level side effects) exporting `parseLockedWasmBindgenVersion(lockText)`: it returns the version string of the `wasm-bindgen` package or `null`, using the current LF-only pattern `/name = "wasm-bindgen"\nversion = "([^"]+)"/`. In `build-wasm.js`, import it and make `lockedWasmBindgenVersion()` read the file and call it. Commit this alone ("refactor"); no behavior change yet.
2. **RED.** Add `hub-client/src/services/wasmBindgenLock.test.ts`, importing `'../../scripts/wasm-bindgen-lock.mjs'` (the same route as `hub-client/src/pandoc/pruneEmbedDist.test.ts`). Cases, using synthetic lock text:
   - LF text with a `wasm-bindgen-macro` package before the `wasm-bindgen` one returns the `wasm-bindgen` version;
   - the same text with every `\n` turned into `\r\n` returns the same version (this fails at this step on the assertion, `null` instead of the version);
   - text with no `wasm-bindgen` package returns `null`; empty text returns `null`;
   - the real `crates/wasm-quarto-hub-client/Cargo.lock`, read from disk, returns a string matching `/^\d+\.\d+\.\d+$/` (it fails on a CRLF checkout today).
   Run it from `hub-client/` with `npx vitest run src/services/wasmBindgenLock.test.ts` (after `npm install` from the repo root; never from `hub-client/`) and confirm the CRLF case fails on the value assertion, not on an import or setup error.
3. **Fix.** Change the pattern to `/name = "wasm-bindgen"\r?\nversion = "([^"]+)"/`. Rerun the test: all cases pass.
4. **Hard error in `build-wasm.js`.** In `lockedWasmBindgenVersion()`, remove the bare `catch` that returns `null`. In `checkWasmBindgenVersion()` (called after the `Q2_WASM_PREBUILT=1` early return; leave that order alone):
   - on a read failure, `console.error` the lock path and `err.message`, then `process.exit(1)`;
   - on a `null` parse, `console.error` that no wasm-bindgen version was found in the lock and that the lock format may have changed, naming `hub-client/scripts/wasm-bindgen-lock.mjs` as the parser to update, then `process.exit(1)`;
   - the existing "not found" and "mismatch" branches stay as they are. Keep messages in the style of the existing `Error:` lines.
5. **Prove end to end** with a scratch directory outside the repo (for example the session scratchpad), whose layout mirrors the repo: `<S>/hub-client/scripts/` holds copies of `build-wasm.js` and `wasm-bindgen-lock.mjs`, and `<S>/crates/wasm-quarto-hub-client/Cargo.lock` is a copy of the real lock. `build-wasm.js` finds its lock relative to its own location, so nothing in the repo changes. Write the scratch lock with Node, not `sed` (MSYS tools rewrite line endings): read, normalize to LF, set the `wasm-bindgen` version to `0.2.999`, replace every `\n` with `\r\n`, write, then count bare LF to confirm zero. Unset `Q2_WASM_PREBUILT`, run `node --no-warnings <S>/hub-client/scripts/build-wasm.js`, and expect: the version-mismatch error (installed `0.2.114`, required `0.2.999`), exit code 1, and no `Building wasm-quarto-hub-client` line. Then repeat with the scratch lock deleted (expect the read-failure error with the path) and with a lock that has no `wasm-bindgen` package (expect the parser guidance). Before step 3, run the same CRLF scratch to see the old behavior (the `Warning: could not read` line, then `Step 1/3`).
6. **Gates.** From `hub-client/`: `npm run lint` and `npm run typecheck`; add a `wasm-bindgen-lock.d.mts` next to the module (modelled on `scripts/prune-embed-dist.d.mts`) only if one of them fails on the new import. `cargo xtask lint` is not needed (no Rust or workflow change). In place of a local `npm run build:all` (ask-first on Windows, and run by CI), run the parts this change can affect: `npx tsc -b` from `hub-client/` (the strict half of `npm run build`), and the step 5 scratch setup with an unmodified copy of the real lock, which must print no warning and reach `Step 1/3` (the success path of the check). The work is not done until the PR's TS Test Suite (`ts-test-suite.yml`, which runs `npm run build:all`) passes on the implementation commits.
7. **Not in scope.** No workflow or `.gitattributes` edits (one exception, found in review: `wasm-bindgen-lock.mjs` joins `build-wasm.js` in the WASM cache key of `.github/actions/hub-client-wasm/restore/action.yml`, as `dev-docs/wasm.md` requires for build inputs; otherwise a parser-only edit restores a cached WASM, sets `Q2_WASM_PREBUILT=1`, and CI never runs the preflight), no change to `crates/xtask/src/dev_setup.rs`, no change to the substring `installed.includes(expected)` comparison (bd-9zhyoueu, bd-ygxlwvh3).
8. **Changelog.** `AGENTS.md` requires a `hub-client/changelog.md` entry for commits that change `hub-client/`, and the changelog already records `build:wasm` behavior (`f3d5906b6`). Add one entry for the step 3-4 commit, in a follow-up commit carrying its hash; the step 1 extraction is a refactor and gets none.

## Decisions (2026-12-16)

Settled with Chris after an advisor review of the options:

1. **Unreadable version: hard error.** A null version means the lock could not be read or its text has no match for the parser. `cd2817e17` added the warning together with the check and gave no reason for it. The bare `catch` at `build-wasm.js:101-103` returns null for every read error (for example permission denied), so the error must separate the cases: on a read failure, report the lock path and the filesystem error; on readable text with no match, tell the reader to check the lock or update the parser (there is no version to put in an install hint).
2. **Test: extract a pure function and unit-test it.** Move the lock-text-to-version parse into a small module, test it on synthetic LF and CRLF strings (the CRLF case fails at HEAD, so it is a real RED test), and put the test under `hub-client/src/` importing the module, as `pruneEmbedDist.test.ts` does, so `vitest.config.ts` stays unchanged and `npm run test` (already wired into CI) runs it. Root `.gitattributes` pins only `scripts/**/*.mjs` to LF (`git check-attr eol` on `hub-client/scripts/x.mjs` reports `unspecified`), and Vite's shebang strip fails on a CRLF line (see `scriptsLineEndings.test.ts`), so the new module carries no shebang.
3. **LF pin and CI awk readers: out of this PR.** No workflow edits. The awk readers work on a CRLF lock locally (see above), so the `.gitattributes` pin filed as bd-4kjyeoun had no demonstrated need and was closed.
4. **Substring version check and hardcoded `0.2.114` in `dev_setup.rs`: filed separately** as bd-9zhyoueu and bd-ygxlwvh3 (both discovered-from this strand).

## Is a CRLF lock file the problem?

No. Cargo accepts a CRLF `Cargo.lock`. `src/ops/lockfile.rs:221-225` in rust-lang/cargo compares the existing and the new lock with `orig.lines().eq(current.lines())`, which ignores the CR, so a CRLF lock that is logically unchanged is left alone. DeepWiki adds that a rewrite always emits LF (unverified against source) and that `Cargo.lock text eol=lf` is a conventional Git setting but not a Cargo requirement (no Cargo documentation found to cite). A CRLF lock is therefore a valid checkout state, and the defect is `build-wasm.js` assuming LF. An LF pin would not be the fix.

## Risks / tradeoffs (draft)

- The pre-flight `cargo xtask verify --skip-hub-build` was not run: workspace-wide verification is ask-first on this machine, and the change is confined to a Node script.
- The end-to-end proof uses a scratch copy of the script tree whose lock claims a version other than the installed CLI (`0.2.114`, checked 2026-12-16), so no CLI is installed or stubbed and no tracked file changes. Tried on the unfixed script on 2026-12-16 with a true CRLF scratch lock: it printed `Warning: could not read wasm-bindgen version from Cargo.lock` and went on to `Step 1/3`, which failed within seconds on the missing `Cargo.toml` of the scratch crate. A stub `wasm-bindgen` on `PATH` was not tried: Node's `spawnSync` without a shell may not run a `.cmd` file on Windows (unverified). The late schema failure (about 13 minutes, needs a real older CLI) is not reproduced.
