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
- **parent-child** bd-eehxwr29 (open epic, "Enforce preserve line-ending policy across q2"): a reader that assumes LF, which is the epic's bug class. Its Layer 0 LF pin (`.gitattributes`, bd-mv2ggmr5) is not in place for this lock file (`git ls-files --eol`: `i/lf w/crlf attr/`).
- No `blocks` or `related` edges.

## What the code looks like today

Reproduced at HEAD with Node against the worktree's CRLF lock file:

```text
crlf: true
old regex (\n):     null
new regex (\r?\n):  0.2.114
```

`hub-client/scripts/build-wasm.js:99` is the only reader; `checkWasmBindgenVersion()` (line 113) downgrades `null` to `console.warn` and returns. `crates/xtask/src/dev_setup.rs:41` documents the same lock-pinning requirement but does not parse the lock with a regex (not checked further).

## Proposed phases (draft)

- Phase 0 — Test plan: a regression test for the version parse against an LF and a CRLF lock fixture (needs the function exported or the parse moved to a testable module; see question 2).
- Phase 1 — Change the regex to `\r?\n` and, per question 1, make `null` a hard error.
- Phase 2 — Verify by the strand's proof command: with a mismatched `wasm-bindgen-cli`, `npm run build:wasm` from `hub-client` exits before `Step 1/3`.

## Open design questions for the user

1. **Unreadable version.** Should `lockedWasmBindgenVersion() === null` become a hard error (exit 1 with the install hint unavailable), or stay a warning once the CRLF case is fixed? The strand suggests a hard error; the cost is that a future lock format change blocks the build until the script is updated.
2. **Test shape.** `build-wasm.js` has no test seam today. Do we extract the parse into a small exported function with a vitest unit test, or accept the manual proof command as the only check?
3. **Layer 0.** Should this strand also pin `Cargo.lock` to `eol=lf` in `.gitattributes`, or leave that to bd-mv2ggmr5? Pinning alone would not protect existing CRLF checkouts without a renormalize, so the regex fix is needed either way.

## Risks / tradeoffs (draft)

- The pre-flight `cargo xtask verify --skip-hub-build` was not run: workspace-wide verification is ask-first on this machine, and the change is confined to a Node script.
- Re-running the proof command needs a mismatched `wasm-bindgen-cli` installed, which touches the global cargo bin; check the installed version first.
