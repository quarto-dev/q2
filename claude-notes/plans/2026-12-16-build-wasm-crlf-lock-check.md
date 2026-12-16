---
title: 'build-wasm.js skips the wasm-bindgen version check on a CRLF Cargo.lock (bd-zjjlbcnv)'
date: 2026-12-16
description: 'The lock-version regex in build-wasm.js only matches LF, so on a Windows CRLF checkout the wasm-bindgen CLI check is silently skipped and a mismatched CLI only fails about 13 minutes later; accept CRLF and make an unreadable version fatal.'
status: draft  # Investigation — pending design alignment with user; do not implement before the go-ahead
braid:
  strand: bd-zjjlbcnv
---

**Worktree:** `.worktrees/bd-zjjlbcnv-build-wasmjs-skips-wasm` (branch `braid/bd-zjjlbcnv-build-wasmjs-skips-wasm`, based on `main` @ `22ef9e49a`)
**Do not start implementation until the user gives the go-ahead.**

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
- Phase 2 — Verify end to end. The strand's proof command (mismatched CLI, exit before `Step 1/3`) also passes on an LF lock today, so it does not exercise this bug. Require all of: a CRLF lock (`git ls-files --eol` shows `w/crlf`), a mismatched `wasm-bindgen` on `PATH`, `Q2_WASM_PREBUILT` unset, then `npm run build:wasm` from `hub-client` must print the version-mismatch error and exit nonzero before `Step 1/3`. Also run it before the fix, up to the `Warning: could not read wasm-bindgen version from Cargo.lock` line, to see the check skipped; stop it there (the late schema failure takes about 13 minutes and needs a real older CLI, since the script runs `wasm-bindgen --target web` only after compiling). Then check the two new hard-error cases: a missing lock and a lock whose text has no `wasm-bindgen` entry (a scratch copy of the crate directory is enough) must each exit nonzero before compilation, with the lock path and filesystem error for the first and the parser guidance for the second.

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
- The proof needs a mismatched `wasm-bindgen` on `PATH`. The installed CLI is now `0.2.114`, equal to the lock (checked 2026-12-16), so a mismatch must be created: installing an older CLI touches the global cargo bin, while a stub `wasm-bindgen` earlier on `PATH` printing another version would not (not tried). A stub is enough only for checking that the fixed preflight rejects the mismatch before compilation; it cannot reproduce the late schema failure.
