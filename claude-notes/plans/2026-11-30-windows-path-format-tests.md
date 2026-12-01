---
title: 'Windows: path-format test failures (bd-pbkgxxqo)'
date: 2026-11-30
description: 'Triage of the 45 Windows path-format test failures from the first Windows baseline run, sorted into three mechanisms with a test-side or product-side fix each.'
status: active  # Epic: work split into child strands, see Work split
braid:
  strand: bd-pbkgxxqo
---

**Worktree:** `.worktrees/bd-pbkgxxqo-windows-path-format-test` (branch `braid/bd-pbkgxxqo-windows-path-format-test`, based on `main` @ `b538d9f61`)

## Triage verdict

**Designed and split.** Every failure the strand lists is in the CI log, plus 14 it did not name; they reduce to three mechanisms. The fix side for each was decided on 2026-11-30 (see Decisions), and the work is split into six child strands of this epic, one PR each (see Work split).

## Issue context

Strand bd-pbkgxxqo (bug, P2, labels `ci` `windows`, filed 2026-11-27) was split from the Windows baseline strand. It lists "about 30" tests that compare or build paths with the wrong separator or prefix, and points at `.claude/rules/cross-platform.md` for the per-test decision: a path in a wire format must use `/` (fix the product with `quarto_util::to_forward_slashes`), a native path in a local diagnostic may keep `\` (fix the test).

Re-reading the job log (run 45647838335, job 139323577507, head `f92c962`, 43 commits behind this branch's base) gives **45** failures in scope, listed in `2026-11-30-windows-path-format-tests-investigation/ci-failing-tests.txt` with their panic messages in `ci-panics.txt`. The 14 the strand missed are `pandoc_request_books` x8, `pandoc_request_prepare` x4 and `pandoc_request_execute` x2; no sibling strand covers them.

## Dependency graph

- **discovered-from**: bd-23owal55, the Windows baseline (204 failures), split by cause into this strand, bd-3t30x2qc (harness environment) and bd-n2d7pki4 (lsp file URIs). The baseline itself hangs off the parity umbrella bd-hyam7mf9 (GH #1351), whose exit criterion is the Windows axis green on main with nothing skipped or gated.
- **blocks / related**: none. bd-3t30x2qc overlaps on argv quoting (see question 5) and bd-78k5isrz on the `RUNNER~1` temp path.

## What the code looks like today

Every file and test in the strand still exists. Locally (Windows 11, branch base `b538d9f61`):

- `cargo nextest run -p quarto-system-runtime -E 'test(sandbox::tests::) | test(vfs::tests::)'`: the 3 CI failures reproduce (`a_dot_dot_cannot_escape_the_allow_list`, `can_read_is_allow_minus_deny`, `test_vfs_clear_preserving_prefix`); 23 others pass.
- `quarto-core` lib tests (glob, metadata_layers, preview_out, params, format_defaults): see the Local run log section at the end.

### Mechanism A: tests canonicalize with std, the product with dunce (about 27 tests)

`quarto_system_runtime::canonical::canonicalize` (`dunce`, since #759/#760, 2026-10-02) returns the plain `C:\…` form; `NativeRuntime::canonicalize` delegates to it. The failing tests build their expected root with `std::fs::canonicalize` or `Path::canonicalize`, which return `\\?\C:\…`. Either the two spellings are compared directly (metadata_layers, route_tests, website_social_meta, filter_paths), or `strip_prefix` of one by the other fails (`StripPrefixError` in pandoc_request_projects and pandoc_request_extension_filters, absolute instead of relative chapter keys in pandoc_request_books), or `to_forward_slashes` turns the verbatim form into `//?/D:/…` (pandoc_request_projects).

The product is right here; the tests are wrong. Call sites: `metadata_layers.rs:441,571`, `preview_out.rs:178-247`, `tests/integration/{metadata_layers,website_social_meta,filter_paths,pandoc_request_projects,pandoc_request_extension_filters,pandoc_request_books}.rs`, `quarto-preview/src/route_tests.rs:46,280`.

To confirm per test: `website_social_meta::site_two_…` fails with "Resource copy failed" rather than a comparison, and `preview_out` messages also show a mixed `.quarto/preview-out\<uuid>` spelling, which is harmless for the OS but may matter to a string comparison.

### Mechanism B: Unix-shaped paths in in-memory fixtures (13 tests)

These tests use literal `/proj/...` paths, which on Windows have a root but no prefix, so `is_absolute()` is false and `join`/`push` insert `\`.

- **glob::expand x7**: test-side. `expand` already forward-slashes before matching (`glob/expand.rs:83`); the test's `MemoryRuntime` builds directory prefixes with `format!("{}/", path)`, which never matches the `/proj\data` that `Path::join` produces.
- **sandbox x2**: probably product-side. `SecurityPolicy::can_read` runs the path through `quarto_util::normalize_lexically` (re-spells it with `\`), then `PathPattern::matches` compares strings against the pattern as written. A pattern and a path spelled with different separators never match. Callers: `pampa/src/lua/quarto_api.rs:2275,2573`.
- **vfs x1**: `VirtualFileSystem::normalize_path` treats non-absolute paths as project-relative; `/__quarto_resources__/…` is not absolute on Windows. The VFS models wasm32 paths. It compiles natively, but its production caller is the wasm hub-client (`wasm-quarto-hub-client/src/lib.rs`, through `quarto_core::flush_artifacts_to_vfs`); native callers are tests and `perf-harness`.
- **pandoc_filters::params x1**: test-side; `results-file` is a virtual `/__q2_tmp__/…` path and the test asserts `Path::is_absolute`.
- **format_defaults x1**: `--reference-doc` comes out as `\doc\custom.docx` from a virtual root `/doc`; it depends on whether this argv is native (fine) or part of a portable request.

### Mechanism C: 8.3 short-name TEMP on the runner (6 tests)

The runner's `TEMP` is `C:\Users\RUNNER~1\…` while canonical paths say `runneradmin`. `pandoc_request_prepare` x4 leaves `mediabag-dir` and `results-file` native instead of virtual (`/__q2_doc__/…`, `/__q2_tmp__/…`), so a prefix match between the short and long forms fails. `pandoc_request_execute` x2 additionally logs each argument wrapped in literal quotes. Real users may hit this too: an 8.3 `TEMP` is commonly reported for user names longer than 8 characters or with a space (unverified). It does **not** reproduce on this machine (`TEMP=C:\Users\chris\AppData\Local\Temp`); a local repro needs an 8.3 alias (`fsutil 8dot3name query C:`, then point `TEMP` at a short-named directory).

### Not in scope

- `quarto-preview import_route::every_fixture_reads_to_the_recorded_json_and_status`: the qmd from a docx import differs from `expected.qmd`, not a path comparison.
- `engine_error_policy::knitr_document_execute_error_true_allows_plain_cell_error`: "Missing package: rmarkdown", the R provisioning group of bd-23owal55.

## Decisions (2026-11-30)

- One PR per unit of work, each tracked by a child strand of this epic; no single PR for the 45 failures.
- Mechanism A is test-side: the tests switch to `quarto_system_runtime::canonical::canonicalize`.
- A clippy `disallowed-methods` guard against `std::fs::canonicalize` / `Path::canonicalize` is wanted, but as separate work after A: the workspace has about 380 direct calls in about 187 files (257 under `tests/`, 117 in `src/`, 5 in xtask; `rg "fs::canonicalize\(|\.canonicalize\(\)"` at `b538d9f61`), and product sites may be real bugs.
- Sandbox matching is fixed in the product (component-wise comparison).
- `VirtualFileSystem` treats a rooted, drive-less path as absolute on every target.
- 8.3 `TEMP`: a product fix is preferred over pinning `TEMP` in CI, once the mechanism is confirmed. Whether the `pandoc_request_execute` argv quotes belong here or with bd-3t30x2qc is settled in that strand.

## Work split

| Strand | Work | Fix side |
|---|---|---|
| bd-1d09k1lf | Mechanism A: about 27 tests switch to the canonical helper | Test |
| bd-jhz2pw4k | Route the remaining direct canonicalize calls, then the clippy guard (blocked by bd-1d09k1lf) | Product and test |
| bd-y9d8wss3 | Sandbox `PathPattern` component-wise matching | Product |
| bd-ilue4z3m | VFS rooted paths absolute on every target | Product |
| bd-53wp33wh | glob mock, params, format_defaults fixtures | Test (format_defaults to classify) |
| bd-7lh9rj6h | 8.3 short-name `TEMP` in request virtualization: confirm, then fix | Product, after investigation |

Each strand carries its failing tests and repro command. After the last one, dispatch `test-suite.yml` with `runners=["windows-latest"]` and diff the failure list against the baseline before closing this epic.

## Risks / tradeoffs

- Mechanism C cannot be verified on this machine without an 8.3 alias; the CI dispatch is the backstop.
- The sandbox change touches a security policy; it needs tests for both spellings and the existing `..` escape cases.
- The counts are from a run 43 commits behind the base; each child strand re-runs its failing tests before fixing.

## Local run log

2026-11-30, Windows 11, base `b538d9f61`, `TEMP` long-form:

```bash
cargo nextest run -p quarto-core --lib --no-fail-fast -E 'test(glob::expand::) | test(metadata_layers::) | test(preview_out::) | test(pandoc_filters::params::tests::test_top_level_literals) | test(format_defaults::tests::test_reference_doc_path_forwarded)'
```

32 run, 15 failed, 17 passed. The 15 are exactly the CI set for these modules: glob::expand x7, metadata_layers x4, preview_out x2, params x1, format_defaults x1. With the 3 `quarto-system-runtime` failures, 18 of 18 lib-level failures reproduce here. Integration tests (mechanisms A and C) were not run locally yet.
