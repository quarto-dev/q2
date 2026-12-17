---
title: '`q2 call test --json`: per-assertion results, and deduping Quarto 1 port issues against strands (bd-dzurtrew)'
date: 2026-12-09
description: 'Adds a JSON report to `q2 call test` with one result per assertion, and a related-strand search to the triage skill.'
status: done
braid:
  strand: bd-dzurtrew
  priority: P2
---

## Intent

quarto-cli is building an agent skill that checks each quarto-cli change for
q2 impact: does q2 have the same code path or the same bug, and what does q2
need (nothing, a re-vendor, a port, an issue). One step runs the smoke-all
documents a quarto-cli PR added through `q2 call test` with the q2 nightly,
and a script, not an agent, turns the results into a verdict. In outline (the
exact rules, their precedence and how formats combine belong to the quarto-cli
skill, not to this report):

- **handled**: q2 behaved as the test expects on a check for something
  *present* (a positive pattern on a successful render, or a `shouldError`
  render that failed as expected);
- **gap**: q2 rendered the document and a supported assertion failed;
- **unclear**: q2 failed to render unexpectedly, the document uses assertion
  kinds q2 does not know, a format was skipped, or every check is for
  something *absent*.

This report's job is to carry enough facts per assertion for those rules to be
applied mechanically. `q2 call test` cannot support that today. It prints only failures and a
per-file count, so a script cannot tell a meaningful pass from one where every
check is negative (`issue-15430.qmd` passes even if q2 renders nothing useful),
cannot always tell a render failure from an assertion failure, and an assertion
kind q2 does not know fails the whole file as a `setup` error before any known
assertion runs (`spec.rs`, `Unknown assertion type`). Without per-assertion
results the skill sends every passing document to an agent, one agent run per
PR.

The second part serves the same skill: when it finds a gap it files a q2 GitHub
issue, deduped against q2's GitHub issues only. A gap that an existing strand
already covers can therefore still be filed; it is reconciled, not prevented:
q2's `/triage` finds the strand, concludes "duplicate of bd-XXXX", and, with
the approval of the person running it, comments on the issue with a link to
the strand and closes it. An occasional duplicate issue closed at triage is
the accepted cost of keeping the skein's credentials inside q2.

## Goals

- `q2 call test --json <report> <files>` writes one JSON document with one
  result per assertion: file, format, assertion kind, status, message, how many
  positive and negative checks the assertion holds, and whether the render
  itself failed.
- An assertion kind q2 does not know is reported as `unsupported` in that
  report, and the file's known assertions still run. A missing Quarto 1
  assertion kind is a q2 gap in its own right, so the file still counts as
  failed (bd-8jt0kss5 tracks implementing the kinds).
- `/triage` searches braid for strands related to an incoming issue before
  investigating it.
- A short proposal to the q2 team on labelling and citing issues ported from
  Quarto 1.

## Non-goals

- Implementing the missing assertion kinds (`ensureDocxXpath`,
  `ensureHtmlElementContents`, `ensureJatsXpath`, `ensureLlmsMd*`,
  `ensureHtmlElementCount`, `ensureSnapshotMatches`, ...).
- Per-pattern results (one record per regex or selector).
- Changing the text output, exit code or strictness of `q2 call test` without
  `--json`, or of q2's own smoke-all suite.
- Creating the label or changing `/nightly-issue-sweep`: proposals only.
- Making the braid skein reachable from quarto-cli CI.

## Anti-goals

- q2's smoke-all suite tolerating a misspelled assertion kind. Its strict parse
  catches typos in q2's own fixtures and must stay.
- A JSON shape that needs the text output to interpret it: the report stands
  alone.
- A report a document's own output can corrupt. A user Lua filter's `print`
  goes to q2's stdout (nothing in `crates/pampa/src/lua` redirects it), and
  Quarto 1 test filters do print, so the report goes to a file.

## Approaches

Considered for the report:

- **A. One record per assertion, with polarity counts (chosen).** The runner
  keeps a result for every assertion it evaluates, passes included; the
  existing text output and `TestSummary` derive from those results. Each
  assertion type reports its positive and negative check counts, known at
  parse time. The skill's rule becomes a filter: a passed assertion with
  `positive > 0`, on a successful render or, for `shouldError`, on the
  failed render it expects.
- **B. One record per pattern.** More precise for mixed assertions, but every
  assertion's `verify` would need rewriting, and the failure message already
  names the failing pattern. Rejected for the cost.
- **A separate JSON-only loop in `call/test.rs`.** Duplicates the runner and
  drifts from it. Rejected.

Considered for unknown assertion kinds:

- **(a) Tolerated on request (chosen).** The spec parser takes an option that
  turns an unknown kind into an `Unsupported` entry instead of an error;
  `--json` enables it. Everything else stays strict.
- **(b) Tolerated everywhere.** Simpler, but a typo in a q2 fixture would stop
  testing silently. Rejected (anti-goal).

Considered for deduping port issues against strands (the quarto-cli skill
needs this from CI, where the skein's doc_id is not available; the doc_id is a
read/write bearer token):

- **The committed `.braid/snapshot.jsonl`.** Public and secret-free, but it is
  refreshed only when someone commits it: on 2026-12-09 the copy on `main` was
  3 days and 38 strands behind the live skein (3,147 vs 3,185), and the missing
  strands are the newest, the likeliest to match a fresh quarto-cli change.
  Rejected unless something keeps it current.
- **The doc_id as a quarto-cli workflow secret.** Always current, but it puts
  write access to q2's whole tracker in a second repository's CI for a
  read-only need. Rejected.
- **Dedupe on the q2 side (chosen).** quarto-cli dedupes against q2's GitHub
  issues only (plus live braid when run locally from a q2 checkout). q2's
  `/triage`, which has braid access, checks every incoming issue against
  existing strands; a match is its existing "duplicate of bd-XXXX" outcome.

## Design

### Command

`q2 call test [--json <report>] <file>...`. `CallCommands::Test` passes raw
trailing args to `commands::call::test::execute`; `--json <report>` is
recognized there, the rest are paths. Without `--json`, behavior is unchanged.

With `--json <report>`, the JSON document is written to `<report>` after all
files ran. There is no stdout mode: stdout carries the text output as today
(so a person watching sees the usual progress) and whatever a document's
filters print. The exit code is the same as without `--json` (non-zero when a
file failed), so callers read the report either way.

The existing preflight stays in both modes: a path that does not exist stops
the command before anything runs, with the current error and a non-zero exit,
and no report is written. The caller lists the files it passes, so a missing
one is a caller bug, not a result. So that a report left by an earlier run is
never read as this one's, an existing file at `<report>` is removed before
the preflight; a missing or unparsable report means the command failed. A
usage error with no files to test is not a run and leaves that file alone.

A file inside a Quarto project runs with that project's context, as in q2's
smoke-all harness: the report path discovers the project
(`ProjectContext::discover`) and shares one `ProjectRenderCache`, so a
`_quarto.render-project: true` document is checked against the whole-project
render (50 quarto-cli smoke-all documents set it). The text path without
`--json` keeps rendering each file alone.

### Report shape

```json
{
  "version": 1,
  "files": [
    {
      "path": "tests/docs/smoke-all/2026/11/30/issue-15430.qmd",
      "status": "passed",
      "reason": null,
      "specs": [
        {
          "format": "html",
          "status": "passed",
          "reason": null,
          "render": { "ok": true, "error": null },
          "failures": [],
          "assertions": [
            { "kind": "noErrors", "status": "passed", "positive": 0, "negative": 0, "implicit": false, "message": null },
            { "kind": "ensureHtmlElements", "status": "passed", "positive": 0, "negative": 1, "implicit": false, "message": null }
          ]
        }
      ]
    }
  ],
  "summary": { "passed": 1, "failed": 0, "skipped": 0, "expected_failures": 0 }
}
```

- `path` is the path as given on the command line.
- File `status`: `passed`, `failed`, `skipped`, `expected-failure`, or `error`.
  `error` means the file could not be set up for testing: its path did not
  resolve, it could not be read (not UTF-8, a directory), project discovery
  failed, or its test metadata could not be parsed (invalid YAML, a malformed
  value of a known kind, `ensureLatexFileRegexMatches` without `keep-tex`).
  An `error` file counts as failed in `summary`, and the remaining files
  still run. These stay errors as in text mode; `reason` holds the message and
  `specs` is empty. An `error` file never yields an assertion result, so a
  consumer cannot mistake a broken fixture for a q2 gap. File status mirrors
  `TestResult`, so `summary` counts agree with the text output.
- Spec `status`: `passed`, `failed`, `skipped` (`reason` says why), or
  `expected-failure` (`expect-fail` tag).
- `render` is `null` when the spec never rendered (skipped, or failed before
  rendering); otherwise `ok` is false when the render failed and `error` holds
  its message. On a failed render that was not expected, every known assertion
  is `not-run`. Under `shouldError` the render is expected to fail and
  assertions run as today.
- `failures`: the spec-level failures the runner records outside assertion
  evaluation, each `{ "kind", "message" }` with kind `render`,
  `render-project`, `tex-gate` (no TeX engine under `QUARTO_REQUIRE_TEX=1`) or
  `expect-fail` (a tagged spec that unexpectedly passed). The text output's
  failure lines derive from these plus the failed assertions.
- Assertion `status`: `passed`, `failed`, `not-run`, or `unsupported`
  (unknown kind; `message` says the kind is not implemented in q2).
  `unsupported` is reported in every case, including when the spec is skipped
  or its render failed.

Precedence, matching text mode, where an unknown kind fails the file at parse
(`runner.rs` parses the specs before any skip check):

1. A spec with an `unsupported` assertion is `failed`, and so is its file,
   whatever else happened: even if the document or the spec would be skipped,
   and even under `expect-fail`. The other fields still record what happened
   (`reason` gives the skip, known assertions are `not-run` if nothing ran).
   Consumers tell a harness gap from a behavior gap by assertion status:
   `unsupported` means q2's harness lacks the check, `failed` means q2
   behaved differently.
2. Otherwise skips keep their current rules: `_quarto.tests.run.ci: false`
   under `CI` or `GITHUB_ACTIONS`, `requires`, `requires_js`, and the TeX gate
   without `QUARTO_REQUIRE_TEX` give `skipped` with the reason. The TeX gate
   under `QUARTO_REQUIRE_TEX=1` is a `failed` spec with a `tex-gate` failure,
   not a skip. A consumer treats `skipped` as not decided. (A `ci: false`
   document did not run in Quarto 1's CI either.)
3. Otherwise `expect-fail` applies as today, then the assertion results.
- `positive` / `negative`: how many checks of each polarity the assertion
  holds. `implicit: true` marks the default `noErrorsOrWarnings` the runner
  adds when a spec has no error assertion.
- `version` lets consumers detect a future breaking change.

Polarity per kind:

| Kind | positive | negative |
|---|---|---|
| `ensureHtmlElements`, `ensureFileRegexMatches`, `ensureTypstFileRegexMatches`, `ensureLatexFileRegexMatches`, `ensurePdfRegexMatches`, `ensureCssRegexMatches` | patterns in the first list | patterns in the second list |
| `ensurePdfTextPositions` | relations in the first list, plus every subject-only entry (no `relation`) in either list, since it only requires its subject to be found | relations in the second list |
| `ensurePdfMetadata` | one per non-empty field set (`title`, `author`, `creator`), plus one per non-empty `keywords` entry; an empty expectation matches anything and counts 0 | 0 |
| `printsMessage` | 1 | 0, or 1 and 0 swapped under `negate: true` |
| `fileExists`, `folderExists` | 1 | 0 |
| `pathDoesNotExist` | 0 | 1 |
| `shouldError` | 1 | 0 |
| `noErrors`, `noErrorsOrWarnings` | 0 | 0 |
| unsupported | 0 | 0 |

`noErrors` counts as neither: a render without errors says nothing about
whether the feature under test works. `shouldError` counts as positive: an
error where Quarto 1 errors is the behavior under test. The consumer applies
its own rule on top of these counts.

### Runner changes (`crates/quarto-test`)

- The `Assertion` trait gains a polarity method returning the two counts.
- `run_format_tests` returns a result per assertion (passed, failed with
  message, not-run) plus the spec-level failures, instead of only failures.
  The existing `FailureDetail` list derives from both, so `TestResult`,
  `TestSummary`, the text output and the smoke-all harness keep their
  behavior. A unit test pins that derivation for each spec-level failure kind.
- `parse_test_specs` takes a parse option (default strict). In tolerant mode
  an unknown kind becomes an unsupported entry in the spec, reported and never
  run. It does not change `check_warnings`: an unknown kind is not an error
  assertion, so the implicit `noErrorsOrWarnings` still applies.
- A new entry point (for example `run_test_files_report(paths, options)`)
  returns the per-file, per-spec, per-assertion report; `run_test_files` stays
  for the text path.

### Acceptance

Run with a `q2` built from the branch, on the quarto-cli files as they are:

- `tests/docs/smoke-all/2026/11/30/issue-15430.qmd`: render ok, every
  assertion passed, and no passed assertion has `positive > 0`.
- `tests/docs/smoke-all/2026/12/07/callout-typeless.qmd`: one spec per format
  (html, latex, docx, typst). The document's Lua filter calls
  `quarto.Callout()`, which q2's user-filter Lua does not provide, so the
  expected result is a failed render with `not-run` assertions in some or all
  formats; the run records which, and the report must make render failure and
  assertion failure distinguishable.
- A document using an unknown kind (for example `ensureHtmlElementCount`)
  reports it `unsupported` while its known assertions run, and the file is
  `failed`.
- A document whose Lua filter calls `print` still yields a report that parses.
- Without `--json`, output on these files is unchanged.

Unit tests cover polarity per kind, tolerant versus strict parsing, and the
report built from synthetic outcomes.

### Acceptance results

Run on 2026-12-09 with `target/debug/q2.exe` built at `bb0c450d0`, from
quarto-cli `tests/docs/smoke-all` at `9230683b1`, plus a scratch
`unknown-kind.qmd` (`ensureFileRegexMatches` on `Hello` and the unknown kind
`ensureSomethingNew`):

```sh
q2 call test --json r.json 2026/11/30/issue-15430.qmd \
  2026/12/07/callout-typeless.qmd unknown-kind.qmd
```

Exit 1; summary `{"passed":1,"failed":2,"skipped":0,"expected_failures":0}`.
The report was read with `jq`:

- `issue-15430.qmd`: `passed`; html render ok; `noErrors` passed (0/0),
  `ensureHtmlElements` passed with `positive: 0`, `negative: 1`.
- `callout-typeless.qmd`: `failed`; all four specs (html, latex, docx, typst)
  have `render.ok: false` with the Lua error "attempt to call a nil value
  (field 'Callout')", and every assertion is `not-run`
  (`ensureTypstFileRegexMatches` carries `positive: 2`). Render failure and
  assertion failure are distinguishable. The missing constructor is filed as
  bd-oszu8d7x.
- `unknown-kind.qmd`: `failed`; render ok, `ensureFileRegexMatches` passed
  (`positive: 1`), the implicit `noErrorsOrWarnings` passed,
  `ensureSomethingNew` is `unsupported`.
- quarto-cli `git status` stayed clean after the runs.
- A Lua filter calling `print` is covered by the integration test
  `lua_print_does_not_corrupt_the_report`: the marker reaches stdout and the
  report still parses.

Stdout with `--json` matches stdout without it, except for the unknown kind:
the report path parses tolerantly, so it prints
`html [ensureSomethingNew]: assertion kind 'ensureSomethingNew' is not implemented in q2`
where the strict text path prints `N/A [setup]: parsing test spec for format 'html'`.

Without `--json`, the branch was compared with the installed nightly
(`2.0.51-nightly.20261208`), not a build of `main`. The only difference is
the latex spec of `callout-typeless.qmd`: the nightly reports
`Unknown format: latex`, the branch reports the Lua error. LaTeX format
support reached `main` after that nightly (for example `258a0ef7e`,
`336e2db23`), so the difference does not come from this branch. No build of `main` was
compared, and `text_output_is_unchanged_without_json` only checks the summary
line of one passing file.

### `/triage`: search related strands

A step in `.claude/skills/triage/SKILL.md`, before investigation: search braid
for strands related to the issue, by issue number and by topic (feature area,
key terms, cited `quarto-dev/quarto-cli#N`), and read any close match. A strand
that already covers the issue leads to the skill's "Duplicate" outcome,
which gains a closing step: propose a GitHub comment linking the strand,
and on the user's approval post it and close the issue. Today the skill only mentions `braid search <N>` for the issue
number, and `/nightly-issue-sweep` skips an issue only when a strand cites its
number (`select_candidates.py`, `strand_refs`).

## Cross-repo proposal (for the q2 team to decide)

- **A label for gaps found from Quarto 1 changes**, proposal `from-quarto-1`,
  applied by the quarto-cli skill to the q2 issues it files. It is distinct from
  `feature-port`, which tags port PRs picked up by a review process. Whether
  `/nightly-issue-sweep` should pick these issues up is the team's call; the
  skill keeps the label name configurable.
- **Port issues and strands cite `quarto-dev/quarto-cli#N`** (manual ones
  too), and skill-filed issues carry a marker `<!-- quarto-cli-pr: N -->`, so
  dedupe is a text search.
- **The same related-strand check in `/nightly-issue-sweep`**: today it skips
  an issue only when a strand cites its number. Left to its maintainers.
- **Why not a secret or the snapshot**: see Approaches. A scheduled q2 job that
  keeps `.braid/snapshot.jsonl` current would make CI-side strand dedupe
  possible later without sharing the doc_id.

## Left to the builder

- How `--json <report>` is parsed among the raw args, and whether a `--`
  separator is needed for paths starting with `-`.
- The exact Rust types and serde derivations for the report.
- Where the `/triage` step sits in the skill's numbered steps.

Settled when the plan was written (each a builder's call, open to review):

- `--json <report>` may appear anywhere among the arguments and takes the
  next one as its value; every other argument is a path. No `--` separator:
  a path starting with `-` is not a case the caller has.
- `unsupported` entries come after the known assertions of their spec,
  implicit one included, in YAML order.
- When a `render-project` render fails, the first spec carries the
  `render-project` failure (as today) and the other specs are `skipped` with
  reason `not run: the project render failed`.
- `ensurePdfMetadata` counts one positive per non-empty field it sets (`title`,
  `author`, `creator`) plus one per non-empty `keywords` entry.
- The parse option is a new function, `parse_test_specs_with(metadata, path,
  ParseMode)`; `parse_test_specs` stays the strict form for its existing
  callers.

## Implementation plan

**Goal:** the Design above, built test-first, in one PR on
`braid/bd-dzurtrew-call-test-json`.

**Architecture:** the per-assertion results are produced where the runner
already evaluates assertions (`run_format_tests`) and travel up with each
spec's outcome; the existing `FailureDetail` list, `TestResult` and
`TestSummary` are derived from them, so text mode keeps its behavior. The
report types live in a new `crates/quarto-test/src/report.rs` with serde
derives; the CLI writes them with `serde_json`.

### Global constraints

- Without `--json`, the stdout text, the exit code and the strict parse of
  `q2 call test` and of the smoke-all harness are unchanged.
- Report keys and statuses are exactly those of § Report shape: statuses in
  kebab-case (`expected-failure`, `not-run`), absent values as `null`,
  `"version": 1`.
- Paths in the report are the arguments as given, unchanged.
- Integration tests go in `tests/integration/<name>.rs`, registered in
  `tests/integration/main.rs` (`.claude/rules/integration-tests.md`).
- No `#[cfg]` gating; test helpers portable (`.claude/rules/cross-platform.md`).
- New behavior with no prior failure gets contract tests written first; a
  compile error on a missing symbol is not counted as a RED. Task 3 opens
  with a characterization test that passes on the current code and must
  keep passing. Task 5's CLI tests split into baseline checks that pass on
  the current binary (text output, missing path) and contract checks that
  fail on it, each asserting the intended diagnosis so the current
  `File not found: --json` cannot satisfy them.

### Review focus

Inputs the spec implies that the acceptance runs do not exercise, each pinned
by a test in the task that owns it:

1. An unknown kind in a document that would be skipped (`requires_js: true`):
   the file is `failed`, not `skipped` (Task 4).
2. An unknown kind next to a malformed known kind: the file is `error`;
   tolerance covers unknown kinds only (Task 2, Task 4).
3. A document with no `_quarto.tests`: file `skipped`, `specs` empty, reason
   `no test specifications found` (Task 4).
4. A report path whose directory does not exist: non-zero exit, an error
   naming the path, no partial file (Task 5).
5. `--json` as the last argument with no value: usage error before anything
   runs (Task 5).

### Task 1: polarity per assertion kind

**Files:** modify `crates/quarto-test/src/assertions/mod.rs` and each
assertion module; `crates/quarto-test/src/lib.rs` (export); tests in
`crates/quarto-test/src/spec.rs` (`mod tests`).

**Produces:** `pub struct Polarity { pub positive: usize, pub negative: usize }`
(`Debug, Clone, Copy, PartialEq, Eq`) in `assertions/mod.rs`, and a required
trait method `fn polarity(&self) -> Polarity` on `Assertion` (no default: each
kind decides). Values: the polarity table in § Report shape.

- [x] Write `polarity_counts_follow_the_kind_table`: parse one YAML spec
  holding every supported kind (two positive and one negative pattern for the
  regex kinds and `ensureHtmlElements`, `printsMessage` with and without
  `negate: true`, `ensurePdfMetadata` with `title: ""` and two `keywords`, an
  `ensurePdfTextPositions` with one relation per list plus a subject-only
  entry in the second) and assert each
  assertion's `(name(), polarity())`, e.g. `("ensureHtmlElements", 2, 1)`,
  `("printsMessage", 0, 1)` under `negate`, `("ensurePdfMetadata", 2, 0)`,
  `("shouldError", 1, 0)`, `("noErrors", 0, 0)`, `("pathDoesNotExist", 0, 1)`.
  Add `NoErrorsOrWarnings::new().polarity() == Polarity { positive: 0, negative: 0 }`.
- [x] Implement `polarity` for every kind.
- [x] `cargo nextest run -p quarto-test -E 'test(polarity)'` passes.
- [x] Commit: `quarto-test: count each assertion's positive and negative checks (bd-dzurtrew)`.

### Task 2: tolerant parse of unknown kinds

**Files:** modify `crates/quarto-test/src/spec.rs`, `crates/quarto-test/src/runner.rs:1398` (test helper `spec()` gains the field).

**Produces:** `pub enum ParseMode { Strict, Tolerant }`;
`pub fn parse_test_specs_with(metadata: &Value, input_path: &Path, mode: ParseMode) -> Result<(Option<RunConfig>, Vec<TestSpec>)>`,
with `parse_test_specs` calling it with `Strict`; `TestSpec` field
`pub unsupported: Vec<String>` (the unknown YAML keys, in order).

- [x] Write `tolerant_parse_records_unknown_kinds_and_keeps_known_ones`: a spec
  with `ensureHtmlElementCount`, `ensureFileRegexMatches` and `noErrors` gives
  `unsupported == ["ensureHtmlElementCount"]`, two assertions, `check_warnings == false`.
- [x] Write `tolerant_parse_keeps_the_implicit_default`: a spec with only
  `ensureDocxXpath` gives `check_warnings == true`, no assertions.
- [x] Write `tolerant_parse_still_rejects_a_malformed_known_kind`: an unknown
  kind plus `folderExists: 3` errors with `folderExists must be a string path`.
- [x] Write `strict_parse_still_rejects_unknown_kinds`: the first spec under
  `Strict` errors with `Unknown assertion type: 'ensureHtmlElementCount'`
  (extend the existing test if one already covers it).
- [x] Implement: the `other =>` arm pushes to `unsupported` under `Tolerant`.
- [x] `cargo nextest run -p quarto-test -E 'test(parse)'` passes.
- [x] Commit: `quarto-test: parse unknown assertion kinds as unsupported on request (bd-dzurtrew)`.

### Task 3: per-assertion results from `run_format_tests`

**Files:** create `crates/quarto-test/src/report.rs`; modify
`crates/quarto-test/src/runner.rs` (`run_format_tests`, its caller at :373),
`lib.rs` (`mod report;`).

**Produces** (in `report.rs`, all `Debug, Clone, PartialEq, Serialize`, enums
`#[serde(rename_all = "kebab-case")]`):
`AssertionStatus { Passed, Failed, NotRun, Unsupported }`;
`AssertionReport { kind: String, status: AssertionStatus, positive: usize, negative: usize, implicit: bool, message: Option<String> }`;
`SpecFailure { kind: String, message: String }`;
`RenderReport { ok: bool, error: Option<String> }`;
`pub(crate) struct SpecRun { render: RenderReport, failures: Vec<SpecFailure>, assertions: Vec<AssertionReport> }`
with `fn failure_details(&self, format: &str) -> Vec<FailureDetail>`
(spec-level failures, then failed assertions, in evaluation order).
`run_format_tests` returns `Result<SpecRun>`; the caller passes
`run.failure_details(..)` to `judge_spec` as before.

- [x] Write the characterization test `a_failed_render_fails_once_as_render`:
  a tempdir document whose Lua filter calls `error("boom")`, with an
  `ensureFileRegexMatches` spec; `run_test_file` gives `TestResult::Fail` with
  exactly one detail, assertion `render`. Run it on the unchanged code: it
  passes (it pins today's behavior through the refactor).
- [x] Write `spec_run_records_passes_and_the_implicit_default`: a document
  that renders, spec `ensureFileRegexMatches: [["<p>"], []]`; the `SpecRun` has
  `render.ok`, and assertions `[ensureFileRegexMatches passed 1/0 implicit false, noErrorsOrWarnings passed 0/0 implicit true]`.
- [x] Write `a_failed_render_marks_every_assertion_not_run`: the `boom`
  document; `failures == [render]`, every assertion `not-run`, the implicit one included.
- [x] Implement; the early return on a failed render keeps its current
  output-cleanup behavior.
- [x] `cargo nextest run -p quarto-test` passes (the whole crate: the existing
  gate, expect-fail and project tests guard the derivation).
- [x] Commit: `quarto-test: keep a result for every assertion a spec evaluates (bd-dzurtrew)`.

### Task 4: file and spec reports, unsupported precedence

**Files:** modify `crates/quarto-test/src/report.rs`, `runner.rs`
(`run_test_file_inner`, `run_test_files`), `lib.rs` (exports);
`crates/quarto-test/Cargo.toml` (`serde_json` as a dev-dependency).

**Consumes:** Task 2's `ParseMode`, `TestSpec.unsupported`; Task 3's types.

**Produces:** in `report.rs`: `FileStatus { Passed, Failed, Skipped, ExpectedFailure, Error }`,
`SpecStatus { Passed, Failed, Skipped, ExpectedFailure }`,
`SpecReport { format, status, reason: Option<String>, render: Option<RenderReport>, failures, assertions }`,
`FileReport { path: String, status, reason: Option<String>, specs: Vec<SpecReport> }`,
`ReportSummary { passed, failed, skipped, expected_failures }`,
`Report { version: u32, files: Vec<FileReport>, summary: ReportSummary }`;
a pure `pub(crate) fn spec_report(spec: &TestSpec, run: Option<&SpecRun>, outcome: &SpecOutcome) -> SpecReport`.
In `runner.rs`: `run_test_file_inner` returns a `FileRun { result: TestResult, specs: Vec<SpecReport> }`
(the public `run_test_file*` functions return `.result`), and
`pub fn run_test_files_report(paths: &[PathBuf]) -> (TestSummary, Report)`
(tolerant parse, project context per § Command). `run_test_files` keeps its
signature and its per-file standalone renders, sharing what it can of the loop
with strict parsing. An unsupported kind adds one `FailureDetail { format,
assertion: <kind>, message }` to the file's `TestResult::Fail`, after
`expect-fail` is judged, so the summary and exit code fail even when every
known assertion passed.

- [x] Write `spec_report` tests from synthetic inputs: a tex-gate failure
  (`render: None`, `failures == [tex-gate]`, assertions `not-run`); an
  `expect-fail` spec that unexpectedly passed (`failed`, `failures ==
  [expect-fail]`); a skipped spec (`skipped`, reason kept, `render: None`); an
  expected failure (`expected-failure`, reason = the tag); an unsupported kind
  appended last with status `unsupported` and message
  `assertion kind 'ensureDocxXpath' is not implemented in q2`.
- [x] Write document tests through `run_test_files_report`:
  `unknown_kind_fails_the_file_but_known_assertions_run` (every known
  assertion passes, yet file `failed`, `summary.failed == 1`);
  `should_error_passes_on_the_expected_failed_render` (a filter calling
  `error("boom")`, `shouldError` plus `printsMessage` at `ERROR` for `boom`:
  `render.ok == false`, both assertions `passed`);
  `render_project_document_uses_the_project_render` (a tempdir book with
  only `index.qmd` and `format: pptx`, which the project render rejects
  with Q-5-33; the `render-project: true` document's pptx spec carries a
  `render-project` failure and its html spec is skipped);
  `unreadable_file_is_an_error_and_the_next_file_runs` (a non-UTF-8 `.qmd`
  before a passing one);
  `unknown_kind_wins_over_requires_js_skip` (file `failed`, spec reason says
  why it was skipped, known assertions `not-run`);
  `unknown_kind_wins_over_expect_fail`;
  `malformed_known_kind_is_an_error_file` (status `error`, reason set, `specs` empty);
  `document_without_tests_is_skipped_with_no_specs`;
  `summary_counts_agree_with_the_text_summary` (the returned `TestSummary` and
  `Report.summary` match on a mix of the above).
- [x] Write `report_serializes_to_the_documented_shape`: a synthetic `Report`
  compared with `serde_json::json!` of the § Report shape example.
- [x] Implement; precedence as in § Report shape, applied after the specs ran
  or were skipped, so the early returns also produce spec reports.
- [x] `cargo nextest run -p quarto-test` passes.
- [x] Commit: `quarto-test: build a per-file, per-spec, per-assertion test report (bd-dzurtrew)`.

### Task 5: `q2 call test --json <report>`

**Files:** modify `crates/quarto/src/commands/call/test.rs` (argument scan,
usage text, report write); create
`crates/quarto/tests/integration/call_test_cli.rs`, register it in
`tests/integration/main.rs`.

**Consumes:** `quarto_test::run_test_files_report`, `Report` (Serialize).

The report is written with `serde_json::to_string_pretty` after all files ran,
before the exit code is decided; a failed write is an error naming the path.
The parent directory is not created.

- [x] Write the CLI tests against `env!("CARGO_BIN_EXE_q2")` and tempdir
  documents: `json_report_is_written_and_parses` (status, render, assertion
  counts); `unknown_kind_is_unsupported_and_the_exit_code_fails`;
  `lua_print_does_not_corrupt_the_report` (a filter that prints `{"x":` to
  stdout); `missing_path_removes_a_stale_report` (a report file from an
  earlier run is gone, exit non-zero, `File not found: <path>`);
  `json_without_a_value_is_a_usage_error` (message names `--json`);
  `report_in_a_missing_directory_fails` (message names the report path);
  `text_output_is_unchanged_without_json` (stdout holds
  `Results: 1 passed, 0 failed, 0 skipped`).
- [x] Run them on the current code: `text_output_is_unchanged_without_json`
  passes; every test that passes `--json` fails, the binary reading `--json`
  as a path (`File not found: --json`). That includes
  `missing_path_removes_a_stale_report`, whose `nope.qmd` message is never
  reached on the baseline.
- [x] Implement.
- [x] `cargo nextest run -p quarto -E 'test(call_test_cli)'` passes.
- [x] `cargo clippy -p quarto-test -p quarto --all-targets -- -D warnings` is clean.
- [x] Commit: `call test: write a JSON report with --json <report> (bd-dzurtrew)`.

### Task 6: acceptance runs

- [x] `cargo build --bin q2`, then run `q2 call test --json <scratch>/r.json`
  on the two quarto-cli documents and on an unknown-kind document; check each
  expectation of § Acceptance against the report.
- [x] Run the same files without `--json` on the branch and on the 2026-12-08
  nightly: one difference, the LaTeX support the nightly lacks (see
  § Acceptance results).
- [ ] The same comparison against a build of `main`.
- [x] Record the invocations and report excerpts in a § Acceptance results
  section of this note; commit.

### Task 7: `/triage` related-strand step (needs the go for this file)

- [x] Add the step to `.claude/skills/triage/SKILL.md` as in § `/triage`;
  show the diff before committing.
- [x] Commit: `triage: search related strands before investigating (bd-dzurtrew)`.

### Task 8: finish

- [x] Ask before one `cargo build --workspace` (the only Windows compile check
  before CI). Decided instead: after the push, dispatch `test-suite.yml` with
  `windows-latest` in `runners`.
- [ ] Dispatch that `test-suite.yml` run on the pushed branch and record its
  result.
- [x] Set this note's `status: done`; `q2 render --strict` on it reports
  nothing for this note (rendering one file of the site still reports Q-12-13
  for other notes' listing previews; CI renders the whole site).
- [x] Draft the PR (title `call test: per-assertion JSON report (bd-dzurtrew)`,
  body opening `Closes bd-dzurtrew.` and the plan path); approval before
  pushing and before `gh pr create`.

### Dev workflow

- Push: `git push -u origin HEAD:feature/bd-dzurtrew-call-test-json`, then
  `git ls-remote origin feature/bd-dzurtrew-call-test-json` matches `HEAD`.
- The strand stays `in_progress` until the PR merges; comment progress with
  `braid comment bd-dzurtrew "..."`. bd-8jt0kss5 tracks the missing kinds.
- Found during the work and filed: bd-oszu8d7x (`quarto.Callout()` missing
  for Lua filters), bd-mcldvvxl (TeX leftover cleanup beside non-PDF
  outputs), bd-2zv2m88c (lone-output fallback and project render cache keyed
  by root).
