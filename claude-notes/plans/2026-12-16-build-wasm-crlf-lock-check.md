---
title: 'build-wasm.js skips the wasm-bindgen version check on a CRLF Cargo.lock (bd-zjjlbcnv)'
date: 2026-12-16
description: 'The lock-version regex in build-wasm.js only matches LF, so on a Windows CRLF checkout the wasm-bindgen CLI check is silently skipped and the build fails 13 minutes later; accept CRLF and make an unreadable version fatal.'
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

`hub-client/scripts/build-wasm.js:99` is the only reader; `checkWasmBindgenVersion()` (line 113) downgrades `null` to `console.warn` and returns. Other readers of the lock:

- `crates/xtask/src/dev_setup.rs:40-47` does not read the lock: it hardcodes `required_version: Some("0.2.114")`. CRLF does not affect it, but it can drift from the lock (out of scope here).
- Six CI workflows (`build-local-editor`, `hub-client-e2e`, `q2-preview-spa-e2e`, `release-pipeline`, `ts-test-suite`, `vscode-extension-e2e`) read the version with `awk '/^name = "wasm-bindgen"$/{getline; …}' Cargo.lock`. The `$` anchor would also fail on a CRLF lock. Whether a Windows runner checks the lock out as CRLF was not checked (unverified). `hub-client-e2e`, `q2-preview-spa-e2e` and `test-suite` have an opt-in `windows-latest` dispatch input, so this is reachable only on a manual Windows dispatch.

The script has no test today: `hub-client/vitest.config.ts` includes only `src/**/*.test.ts(x)`, and `hub-client/scripts/` holds no tests.

## Proposed phases (draft)

- Phase 0 — Test plan: extract the parse into a small module and write a unit test on synthetic LF and CRLF lock text; widen `hub-client/vitest.config.ts` `include`. Confirm the CRLF case fails first.
- Phase 1 — Change the regex to `\r?\n` and make a null version a hard error.
- Phase 2 — Verify by the strand's proof command: with a mismatched `wasm-bindgen-cli`, `npm run build:wasm` from `hub-client` exits before `Step 1/3`.

## Decisions (2026-12-16)

Settled with Chris after an advisor review of the options:

1. **Unreadable version: hard error.** A null version means the lock is missing or its format changed. `cd2817e17` added the warning together with the check and gave no reason for it. The message tells the reader to check the lock or update the parser (there is no version to put in an install hint).
2. **Test: extract a pure function and unit-test it.** Move the lock-text-to-version parse into a small module, test it on synthetic LF and CRLF strings (the CRLF case fails at HEAD, so it is a real RED test), and widen the `include` in `hub-client/vitest.config.ts`. The `ci-test-suite-unwired` lint only checks npm packages with a `test` script (read its doc comment; not run), and `npm run test` is already wired into CI.
3. **LF pin and CI awk readers: out of this PR.** No workflow edits. The `.gitattributes` pin is filed as bd-4kjyeoun under the line-endings epic. No Windows CI breakage was verified; whether a Windows runner checks the lock out as CRLF is unverified.
4. **Substring version check and hardcoded `0.2.114` in `dev_setup.rs`: filed separately** as bd-9zhyoueu and bd-ygxlwvh3 (both discovered-from this strand).

## Is a CRLF lock file the problem?

No. Cargo accepts a CRLF `Cargo.lock`. `src/ops/lockfile.rs:221-225` in rust-lang/cargo compares the existing and the new lock with `orig.lines().eq(current.lines())`, which ignores the CR, so a CRLF lock that is logically unchanged is left alone. DeepWiki adds that a rewrite always emits LF (unverified against source) and that `Cargo.lock text eol=lf` is a conventional Git setting but not a Cargo requirement (no Cargo documentation found to cite). A CRLF lock is therefore a valid checkout state, and the defect is `build-wasm.js` assuming LF. The pin in bd-4kjyeoun is defense in depth, not the fix.

## Open points

- Whether the parse should accept `\r?\n` in the regex (smallest change, decided above) or split the text into lines first. Same behavior; the regex is the smaller diff.

## Risks / tradeoffs (draft)

- The pre-flight `cargo xtask verify --skip-hub-build` was not run: workspace-wide verification is ask-first on this machine, and the change is confined to a Node script.
- Re-running the proof command needs a mismatched `wasm-bindgen-cli` installed, which touches the global cargo bin; check the installed version first.
