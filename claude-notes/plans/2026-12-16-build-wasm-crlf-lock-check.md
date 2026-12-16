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

- Phase 0 — Test plan: a regression test for the version parse against an LF and a CRLF lock fixture (needs the function exported or the parse moved to a testable module; see question 2).
- Phase 1 — Change the regex to `\r?\n` and, per question 1, make `null` a hard error.
- Phase 2 — Verify by the strand's proof command: with a mismatched `wasm-bindgen-cli`, `npm run build:wasm` from `hub-client` exits before `Step 1/3`.

## Open design questions for the user

1. **Unreadable version.** Should `lockedWasmBindgenVersion() === null` become a hard error (exit 1 with the install hint unavailable), or stay a warning once the CRLF case is fixed? The strand suggests a hard error; the cost is that a future lock format change blocks the build until the script is updated.
2. **Test shape.** `build-wasm.js` has no test seam and vitest only collects `src/**`. Do we extract the parse into a small module with a unit test (this needs a vitest include change, and then the `ci-test-suite-unwired` lint may apply), or accept the manual proof command as the only check?
3. **LF pin for `Cargo.lock`.** bd-mv2ggmr5 is closed and covered only pampa, so no open strand pins this file. Should this strand add `crates/wasm-quarto-hub-client/Cargo.lock text eol=lf` (and the root `Cargo.lock`, which the CI awk reads) to `.gitattributes`? Existing CRLF checkouts would need a delete-and-recheckout to pick it up (a plain `git checkout` skips them, per the bd-mv2ggmr5 notes), so the regex fix is needed either way.
4. **Same-function defect.** `installed.includes(expected)` (line ~128) is a substring test: a lock at `0.2.11` would accept an installed `0.2.114`. Fix it here (compare the parsed version token exactly) or file it separately?
5. **CI awk readers.** Make the six workflow awk lines CRLF-tolerant here, or leave them since CI runs Linux by default?

## Risks / tradeoffs (draft)

- The pre-flight `cargo xtask verify --skip-hub-build` was not run: workspace-wide verification is ask-first on this machine, and the change is confined to a Node script.
- Re-running the proof command needs a mismatched `wasm-bindgen-cli` installed, which touches the global cargo bin; check the installed version first.
