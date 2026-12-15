---
title: 'Windows: path-format test failures (bd-pbkgxxqo)'
date: 2026-11-30
description: 'Triage of the 45 Windows path-format test failures from the first Windows baseline run, sorted into three mechanisms with a test-side or product-side fix each.'
status: in-progress  # verified 2026-12-15 against main 8a1eeafc2: #1441 (bd-1d09k1lf) and #1528 (bd-ilue4z3m) merged; open children remain: bd-53wp33wh, bd-7lh9rj6h, bd-evl9rad7, bd-fxorfb9r, bd-i67sz7b0, bd-jhz2pw4k, bd-n2d7pki4, bd-y9d8wss3; full Windows baseline run still needed
braid:
  strand: bd-pbkgxxqo
---

**Worktree:** `.worktrees/bd-pbkgxxqo-windows-path-format-test` (branch `braid/bd-pbkgxxqo-windows-path-format-test`, based on `main` @ `b538d9f61`)

## Triage verdict

**Designed and split.** Every failure the strand lists is in the CI log, plus 14 it did not name; 44 of them reduce to three mechanisms, and one (`website_social_meta::site_two_…`) is a resource-copy failure of unknown cause. The fix side for each was decided on 2026-11-30 and revised on 2026-12-01 after a review (see Decisions); the work is split into seven child strands of this epic, one PR each (see Work split).

## Issue context

Strand bd-pbkgxxqo (bug, P2, labels `ci` `windows`, filed 2026-11-27) was split from the Windows baseline strand. It lists "about 30" tests that compare or build paths with the wrong separator or prefix, and points at `.claude/rules/cross-platform.md` for the per-test decision: a path in a wire format must use `/` (fix the product with `quarto_util::to_forward_slashes`), a native path in a local diagnostic may keep `\` (fix the test).

Re-reading the job log (run 45647838335, job 139323577507, head `f92c962`, 43 commits behind this branch's base) gives **45** failures in scope, listed in `2026-11-30-windows-path-format-tests-investigation/ci-failing-tests.txt` with their panic messages in `ci-panics.txt`. The 14 the strand missed are `pandoc_request_books` x8, `pandoc_request_prepare` x4 and `pandoc_request_execute` x2; no sibling strand covers them.

## Dependency graph

- **discovered-from**: bd-23owal55, the Windows baseline (204 failures), split by cause into this strand, bd-3t30x2qc (harness environment) and bd-n2d7pki4 (lsp file URIs). The baseline itself hangs off the parity umbrella bd-hyam7mf9 (GH #1351), whose exit criterion is the Windows axis green on main with nothing skipped or gated.
- **blocks / related**: none. bd-3t30x2qc overlaps on the CI-only argv quoting of the execute tests (see Decisions and bd-7lh9rj6h).

## What the code looks like today

Every file and test in the strand still exists. Locally (Windows 11, branch base `b538d9f61`):

- `cargo nextest run -p quarto-system-runtime -E 'test(sandbox::tests::) | test(vfs::tests::)'`: the 3 CI failures reproduce (`a_dot_dot_cannot_escape_the_allow_list`, `can_read_is_allow_minus_deny`, `test_vfs_clear_preserving_prefix`); 23 others pass.
- `quarto-core` lib tests (glob, metadata_layers, preview_out, params, format_defaults): see the Local run log section at the end.

### Mechanism A: tests canonicalize with std, the product with dunce (26 tests)

`quarto_system_runtime::canonical::canonicalize` (`dunce`, since #759/#760, 2026-10-02) returns the plain `C:\…` form; `NativeRuntime::canonicalize` delegates to it. The failing tests build their expected root with `std::fs::canonicalize` or `Path::canonicalize`, which return `\\?\C:\…`. Either the two spellings are compared directly (metadata_layers, route_tests, website_social_meta, filter_paths), or `strip_prefix` of one by the other fails (`StripPrefixError` in pandoc_request_projects and pandoc_request_extension_filters, absolute instead of relative chapter keys in pandoc_request_books), or `to_forward_slashes` turns the verbatim form into `//?/D:/…` (pandoc_request_projects).

The product is right here; the tests are wrong. Call sites: `metadata_layers.rs:441,571`, `preview_out.rs:178-247`, `tests/integration/{metadata_layers,website_social_meta,filter_paths,pandoc_request_projects,pandoc_request_extension_filters,pandoc_request_books}.rs`, `quarto-preview/src/route_tests.rs:46,280`.

To confirm per test: `preview_out` messages also show a mixed `.quarto/preview-out\<uuid>` spelling, which is harmless for the OS but may matter to a string comparison.

### Unclassified: `website_social_meta::site_two_matches_quarto_1_with_recorded_divergences` (1 test)

Not a path comparison. It fails before any expected-path lookup, in pass 2 of the project render, with `Q-5-7 Resource copy failed`. In CI it was copying `site.png` into `_site/`; the saved excerpt (`ci-panics.txt`) is cut off before the OS error. Locally, with a long-form `TEMP` (see Local run log), it fails copying `other.png` with a sharing violation ("the process cannot access the file because it is being used by another process", os error 32 by its text). That the CI failure is the same sharing violation is unverified. The cause is still unknown (unverified guesses: two documents copying the same resource concurrently, or a handle still open on the file). It is tracked in bd-i67sz7b0, separately from mechanism A, and stays a separate line in the verification dispatch.

### Mechanism B: Unix-shaped paths in in-memory fixtures (12 tests)

These tests use literal `/proj/...` paths, which on Windows have a root but no prefix, so `is_absolute()` is false and `join`/`push` insert `\`.

- **glob::expand x7**: test-side. `expand` already forward-slashes before matching (`glob/expand.rs:83`); the test's `MemoryRuntime` builds directory prefixes with `format!("{}/", path)`, which never matches the `/proj\data` that `Path::join` produces.
- **sandbox x2**: test-side. `SecurityPolicy::can_read` runs the path through `quarto_util::normalize_lexically` (re-spells it with `\`), then `PathPattern::matches` compares strings against the pattern as written. The mismatch needs a pattern spelled with `/`, which only the tests' literal `/proj` fixtures supply: `SecurityPolicy::untrusted(root)` built from a native root gives `C:\proj/`, whose trimmed prefix matches the normalized path. `SandboxedRuntime` has no production caller (its uses in `quarto-system-runtime` and `pampa/src/lua/quarto_api.rs:2275,2573` are all tests, which build native roots). A component-wise matcher stays unjustified until a supported policy input reproduces a mismatch.
- **vfs x1**: the test finds the resource before the clear and loses it after. The failure site is `VirtualFileSystem::clear_preserving_prefix` (`vfs.rs:322`), which compares `path.to_string_lossy()` against the literal prefix `/__quarto_resources__/`. Stored keys go through `normalize_path`/`normalize_components`, which re-spell them with `\` on Windows whether or not the rooted path counts as absolute, so the string prefix never matches and the resources are dropped. Lookups (`is_file`) compare `PathBuf`s by component and are unaffected. Besides the wasm hub-client (`wasm-quarto-hub-client/src/lib.rs`, through `quarto_core::flush_artifacts_to_vfs`), the VFS backs the native LSP through `VfsBaseLayer` (`quarto-core/src/session_runtime/layers.rs`, used by `quarto-lsp-project`); other native callers are tests and `perf-harness`.
- **pandoc_filters::params x1**: test-side; `results-file` is a virtual `/__q2_tmp__/…` path and the test asserts `Path::is_absolute`.
- **format_defaults x1**: test-side. The test reads the typed `PandocArg` through its display form, before request serialization. `PandocWriteStage` sends every argument through `PandocArg::to_request_string` (`pandoc_write.rs:1489`), which `/`-normalizes paths, so the request already carries `/doc/custom.docx`. The test should compare the typed path with path equality (keeping the project-root resolution check) or assert `to_request_string()`.

### Mechanism C: request-format paths vs native paths in the pandoc request tests (6 tests)

Not an 8.3 short-name `TEMP` issue: all 6 fail on this machine with a long-form `TEMP` (`C:\Users\chris\AppData\Local\Temp`, see Local run log). The `RUNNER~1` spelling in the CI log is incidental.

- **pandoc_request_prepare x4**: a recording-comparison issue in the test. `QUARTO_FILTER_PARAMS` is built with native paths (`mediabag-dir`, `results-file` as `C:\…\tmp\pandoc-results.json`), and these are correct for the native pandoc run. `to_recording_roots` (`pandoc_request_prepare.rs:342`) replaces the request's `/`-spelled roots (`share_root`, `doc_dir`) as plain substrings of the encoded JSON, so the `\`-spelled values never match and stay native. The fix decodes the params first and normalizes the path-valued fields before substituting the recording roots, without changing the native paths passed to pandoc.
- **pandoc_request_execute x2**: the executor deliberately converts drive-qualified arguments and the share path to native separators, while the assertions expect the request's `/` form. The Windows batch fake also differs from the unix one: it does not log `SDE:` (both tests check `SDE:unset` / `SDE:123` right after the failing assertion), and in CI it logged each argument wrapped in literal quotes (not seen locally). The fix updates the fake to log argument values unquoted and report `SOURCE_DATE_EPOCH`, and compares the captured paths against the native execution contract.

### Not in scope

- `quarto-preview import_route::every_fixture_reads_to_the_recorded_json_and_status`: the qmd from a docx import differs from `expected.qmd`, not a path comparison.
- `engine_error_policy::knitr_document_execute_error_true_allows_plain_cell_error`: "Missing package: rmarkdown", the R provisioning group of bd-23owal55.

## Decisions (2026-11-30)

- One PR per unit of work, each tracked by a child strand of this epic; no single PR for the 45 failures.
- Mechanism A is test-side: the tests switch to `quarto_system_runtime::canonical::canonicalize`.
- A clippy `disallowed-methods` guard against `std::fs::canonicalize` / `Path::canonicalize` is wanted, but as separate work after A: the workspace has about 380 direct calls in about 187 files (257 under `tests/`, 117 in `src/`, 5 in xtask; `rg "fs::canonicalize\(|\.canonicalize\(\)"` at `b538d9f61`), and product sites may be real bugs.
- Sandbox: test-side. The fixtures build their policy from a native root; the matcher is unchanged until a supported policy input reproduces a mismatch. (Revised 2026-12-01 from a product-side component-wise matcher, once the mismatch was traced to the literal fixtures.)
- `VirtualFileSystem`: `clear_preserving_prefix` compares by path components (`Path::starts_with`) instead of by string. (Revised 2026-12-01: the earlier "rooted, drive-less path is absolute on every target" change does not fix the failure and is dropped.)
- Mechanism C is test-side: the prepare tests normalize decoded params before substituting recording roots, and the execute tests compare against the native execution contract with a fake that logs like the unix one. (Revised 2026-12-01: the 8.3 `TEMP` hypothesis was disproved by a local long-form `TEMP` run.) Whether the CI-only argv quotes belong here or with bd-3t30x2qc is settled in that strand.

## Work split

| Strand | Work | Fix side |
|---|---|---|
| bd-1d09k1lf | Mechanism A: the 26 baseline failures switch to the canonical helper (landed, #1441) | Test |
| bd-jhz2pw4k | Route the remaining direct canonicalize calls, then the clippy guard (unblocked once bd-1d09k1lf landed) | Product and test |
| bd-y9d8wss3 | Sandbox fixtures built from a native root | Test |
| bd-ilue4z3m | VFS `clear_preserving_prefix` compares by path components (fixed, 17/17 `vfs::` tests pass on Windows) | Product |
| bd-53wp33wh | glob mock, params, format_defaults assertions | Test |
| bd-7lh9rj6h | Mechanism C: prepare recording comparison, execute fake and assertions | Test |
| bd-i67sz7b0 | `website_social_meta` site_two: resource-copy failure (sharing violation seen locally only), cause unknown | To investigate |

Each strand carries its failing tests and repro command. After the last one, dispatch `test-suite.yml` with `runners=["windows-latest"]` and diff the failure list against the baseline before closing this epic.

## Risks / tradeoffs

- The VFS change affects only resource-preserving clears: its one production caller is `WasmRuntime::clear_user_files` (`wasm.rs:401`, from the wasm hub-client); the native LSP's `VfsBaseLayer` does not call it. Its tests check that clearing keeps the resource subtree and removes project files on Windows, and that a string-prefix sibling such as `/__quarto_resources__x` is removed on every platform.
- The counts are from a run 43 commits behind the base; each child strand re-runs its failing tests before fixing.

## Local run log

2026-11-30, Windows 11, base `b538d9f61`, `TEMP` long-form:

```bash
cargo nextest run -p quarto-core --lib --no-fail-fast -E 'test(glob::expand::) | test(metadata_layers::) | test(preview_out::) | test(pandoc_filters::params::tests::test_top_level_literals) | test(format_defaults::tests::test_reference_doc_path_forwarded)'
```

32 run, 15 failed, 17 passed. The 15 are exactly the CI set for these modules: glob::expand x7, metadata_layers x4, preview_out x2, params x1, format_defaults x1. With the 3 `quarto-system-runtime` failures, 18 of 18 lib-level failures reproduce here.

2026-12-01, same machine and `TEMP`:

```bash
cargo nextest run -p quarto-core --test integration --no-fail-fast -E 'test(pandoc_request_prepare::) | test(pandoc_request_execute::) | test(website_social_meta::site_two)'
```

20 run, 7 failed, 13 passed. The 7 are the 6 mechanism C tests and `website_social_meta::site_two_…`, all in the CI set, so none needs an 8.3 `TEMP`. Excerpts: prepare's params keep `"results-file": "C:\\Users\\chris\\AppData\\Local\\Temp\\.tmp…\\tmp\\pandoc-results.json"`; execute's logged argv has `C:\…\pandoc-share\pandoc\datadir` against an expected `C:/…/pandoc-share/pandoc/datadir`, with no quotes; site_two fails with `Q-5-7` copying `other.png` (sharing violation).
