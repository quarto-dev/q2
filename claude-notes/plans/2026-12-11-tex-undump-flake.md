---
title: 'CI: TeX ''Could not undump'' flake in tex_matrix tests (bd-s6t07e2s)'
date: 2026-12-11
description: 'The format-load flake: the shared sandbox formats were rewritten in place while other tests compiled, most likely by on-demand package installs, which PR #1511 removed from PR runs.'
status: done  # closed as fixed by #1511; follow-ups in the issues listed under Outcome
braid:
  strand: bd-s6t07e2s
---

**Worktree:** `.worktrees/bd-s6t07e2s-ci-tex-could-not` (branch `braid/bd-s6t07e2s-ci-tex-could-not`, based on `main` @ `4dcf250e3`)

## Outcome

Decided 2026-12-11: closed as fixed by #1511, with no nextest retries. Follow-ups:

- [posit-dev/tinytex-rs#10](https://github.com/posit-dev/tinytex-rs/issues/10):
  a format rebuild during an auto-install breaks concurrent compiles on the
  same tree (the upstream hazard).
- [rstudio/tinytex#530](https://github.com/rstudio/tinytex/issues/530): add
  `selnolig`, `luatexbase` and `ctablestack` to the TinyTeX bundle (needed by
  a default Quarto PDF that sets `lang`).
- [quarto-dev/q2#1578](https://github.com/quarto-dev/q2/issues/1578): split
  the TeX tests by purpose (`.tex` regression on PRs, full LaTeX integration
  on a schedule, crate behaviour in tinytex-rs), and start CI from a bigger
  TinyTeX bundle.

The guard that keeps the package list from drifting stays part (A) of
bd-5ao4abw6.

## Triage verdict

**Overtaken** (the verdict when the investigation ended). Measured: in the
failing jobs, the shared sandbox's `.fmt` files changed during the run, with
new sizes and whole-second mtimes in the seconds around each failure.
Inferred: one `fmtutil --all` pass rewrote them in place while the failing
test was loading one of them, and an on-demand package install ran that pass;
no job log names the command or the format that failed to load (see
Hypotheses). PR #1511 (merged 2026-12-09 21:22 UTC) put the packages the
tests used to install into the cached tree, and a network gate that skips the
deliberate install fixtures on PR runs; together they leave PR runs installing
nothing mid-run, and the error has not recurred since.

Every claim below is marked **measured** (log line, source line or command
output) or **unverified**.

## Issue context

Bug, P2, filed 2026-12-10 from the run classification (bd-ux5d5s3r). It
reported `Could not undump 1 4-byte item(s)` in
`tex_matrix::margin_citations_build_under_each_cite_method` and
`tex_matrix::svg_converts_with_rsvg_and_leaves_no_file_beside_the_source`,
and inferred a race on shared format files from fresh `.fmt` mtimes. The
strand proposed `retries = 1` as a stopgap.

## Dependency graph

- **parent**: bd-ijnnztu0 (CI speed epic).
- **discovered-from**: bd-ux5d5s3r (classification of failed PR runs,
  2026-12-07..10). Its 2026-12-11 comment counts 6 undump jobs on 5 branches.
- **related, not linked**: bd-5ao4abw6 (phase 2 of the mirror relief). Its
  part (A) already includes "a CI check that nothing else auto-installs
  outside tex_mutates_tree", which is the durable guard for this bug.

## Evidence

### The six failing jobs (measured)

All six are on the `ubuntu-latest` leg, all PR runs, and all restored the
same TinyTeX cache key `tinytex-Linux-X64-v2026.12-acba0f9f…` (the
pre-#1511 package list, 33 packages; main has 61).

| Run (attempt) | Job | Failing test | Failure (UTC) |
|---|---|---|---|
| 47967543890 (1) | 147145027115 | `svg_converts_with_rsvg…` (+ `smoke_all` fixture `tex/new/pdf-crossref-numbers-latex.qmd`) | 2026-12-08 02:31:47 |
| 48167486504 (1) | 147836169939 | `margin_citations…` | 2026-12-08 22:27:16 |
| 48169691445 (1) | 147843989479 | `margin_citations…` | 2026-12-08 22:29:56 |
| 48193296081 (1) | 147927291826 | `margin_citations…` | 2026-12-09 00:56:33 |
| 48386178282 (1) | 148597179522 | `svg_converts_with_rsvg…` | 2026-12-09 19:51:49 |
| 48386178282 (2) | 148644029147 | `margin_citations…` | 2026-12-09 20:58:06 |

The macOS job of 48167486504 failed for another reason (no undump line).

### What the engine read (measured)

Every failing compile read its formats from the sandbox copy that CI makes
for the whole test step (`TINYTEX_DIR=/home/runner/work/_temp/tinytex-sandbox.*`,
step "Copy TinyTeX for the package-mutating tests" in `test-suite.yml`).
So every TeX test of the run shares one tree, not only the mutating ones.

The q2 diagnostic (`format_file_report` in
`crates/quarto-core/src/stage/stages/tex_compile/diagnostics.rs`) listed the
formats at the moment of failure. Two kinds of mtime appear:

- `.NNN` millisecond times, from the sandbox copy before the tests (for
  example 21:59:01.531 in job 147836169939);
- whole-second times in the seconds right before the failure. Job
  147836169939: `pdftex.fmt` 22:27:10, `luatex.fmt` 22:27:11, `etex.fmt`
  22:27:12, `lualatex.fmt` 22:27:16, failure logged 22:27:16. Job 148597179522:
  19:51:40 to 19:51:49, failure 19:51:49. Same pattern in the other jobs with
  the listing.

The "Format files that changed during the run" diff of job 147836169939 shows
**all 12 formats** with mtimes between 22:27:10 and 22:27:25 (consistent with
one `fmtutil --all` pass, an inference), and several grew: `etex.fmt` 127329 → 177770 bytes,
`pdftex.fmt` 127538 → 177952, `pdflatex.fmt` 2271140 → 2321312. Job
147843989479's error names the corruption directly:
`Could not undump 1 4-byte item(s): <fd:3>: invalid stored block lengths`
(a truncated compressed stream).

### Why a reader sees a half-written format (measured from source)

`fmtutil.pl` installs a built format with
`TeXLive::TLUtils::copy("-f", $fmtfile, $destfile)`. `TLUtils::copy` opens
the destination with `open (OUT, ">$outfile")` (truncating it), writes it in
`sysread`/`syswrite` blocks, then sets `utime` from a `lstat` of the source.
That is an in-place rewrite, not a rename: an engine that opens the file
during the copy reads a truncated format. Perl's `lstat` returns whole
seconds, which is the whole-second mtime signature above. (Read in the local
TinyTeX's `texmf-dist/scripts/texlive/fmtutil.pl` and
`tlpkg/TeXLive/TLUtils.pm`, Windows TinyTeX; same Perl scripts on Linux,
unverified that the CI copy is byte-identical.)

### What runs fmtutil during a test run (measured from source, trigger inferred)

q2 auto-installs by default on a writable tree
(`config_map.rs`: `latex-auto-install` defaults to `install_writable`), and
`QUARTO_NO_NETWORK` does not gate it. In tinytex-rs v0.2.1 (`src/tlmgr.rs`,
`install_locked`), a request that mixes missing and present packages first
runs `tlmgr update --self --all`, then `fmtutil --sys --all`; the
`update --self` retry after a failed install runs `fmtutil` too
(`run_fmtutil` defaults to true). Installs, updates and format rebuilds take
a two-layer lock (`src/lock.rs`): an in-process mutex, then an advisory file
lock on `<root>/.tinytex-rs.lock`, so cooperating installers are serialized
across processes. Compiles take neither layer, so an engine reading the
formats can still overlap a rebuild.

Before #1511 the tree lacked 28 packages that non-mutating tests needed. The
E1 census in `claude-notes/plans/2026-12-08-tex-ci-mirror-relief.md` lists
them (including `babel-english` and `hyphen-english`) and the installers:
six `tex_matrix` tests (`margin_citations…` among them), 44 `smoke_all`
fixtures under `tex/`, and `tex_goldens::knitr::jupyter_pdf`. The census observed
these installs on one fresh tree. That pre-#1511 PR runs made the same
installs concurrently, and that they ran `fmtutil --all` over the shared tree
(it depends on the tinytex-rs install path taken), is **inferred**.

Which test ran the `fmtutil` in each failing job is **unverified**: passing
tests' output is captured. Two candidates overlap all six failures:
`smoke_all::smoke_all` (failure 60 to 130 s after it started, every time) and
`tex_matrix::pdf_standard_environment_variable_reaches_the_tex` (running
across every failure: e.g. 02:31:30–02:32:13 vs failure 02:31:48). The
format growth fits the `update --all` (newer LaTeX than the pinned bundle) or
a hyphenation install (unverified which).

### Hypotheses

- (a) Formats rewritten under a reader: **likely, not proven**. Measured:
  in the five jobs with a listing, formats carry whole-second mtimes from the
  seconds around the failure, and in job 147836169939 all 12 have mtimes from
  22:27:10 to 22:27:25 (failure at 22:27:16), several with new sizes; the
  TeX Live copy truncates and rewrites in place. Limits: the listing is taken
  after the engine failed, the mtime is the format's build time (copied from
  the source by `utime`), not the end of its copy, and the log does not name
  the format that failed (in that job `lualatex.fmt` already had its final
  size at the failure). So a copy that finished before the engine opened the
  format would leave the same listing. Inferred: one `fmtutil --all` pass
  overlapped the failing read, and an on-demand install ran it, from the
  census of installing tests and the tinytex-rs install path. No job log ties
  an install or rebuild command to it.
- (b) A corrupt or truncated `.fmt` restored from the TinyTeX cache:
  **unlikely**. The formats were rewritten during the run, the same cache key
  restored on passing runs (e.g. 48189914606), and the sandbox copy's own times are minutes
  before.
- (c) Disk space or runner issue: **unsupported** by the logs. Same failure
  mode, same window, on four runners; no disk error in the logs (I didn't
  read `df` for every job).
- (d) `tex_mutates_tree` tests mutating the tree: **refuted** for these
  failures. No `tex_mutates_tree` test completed before any of the six
  failures. They are also exclusive (`threads-required = "num-cpus"`).

### After #1511 (measured)

- 68 test-suite runs created since 2026-12-09 21:30 UTC, at the time of the
  query: 67 completed (57 success, 8 cancelled, 2 failed) and 1 in progress.
  `Could not undump` appears in neither failure.
- Those failed jobs (148708747600 PR; 149230712484 and 149230712508
  dispatch) all restored the new key `…-89465e50`. Their "changed during
  the run" diffs add only luaotfload cache files: **no `.fmt` changed**.
- Since #1564 (merged 2026-12-10 16:40) PR runs leave `tex_mutates_tree` out
  entirely (`NETWORK_ONLY_TESTS` in `test-suite.yml`), so on PR runs nothing
  should install. Scheduled runs still run them, exclusively.

## Can it still happen?

- **PR runs**: only if a non-mutating test needs a package missing from
  `.github/tinytex-packages.txt`. Today nothing catches that drift; the
  install would go to CTAN and race again. Inference, not observed.
- **Scheduled runs**: the mutating tests run `fmtutil` while exclusive, so
  no reader overlaps. Two residual paths, both **unverified**: a TeX test
  killed by the 10-minute nextest timeout could leave an orphaned
  `tlmgr`/`fmtutil` running into the next tests, and a mutating test that
  fails after removing `fontawesome5` leaves the tree without it, so a later
  callout test reinstalls it concurrently.

## Notes for the drift guard (bd-5ao4abw6, part A)

Not decided here; recorded for whoever builds the guard.

- A cheap signal: make the "Report the TeX format files" step run on every
  non-Windows run, and fail a run that leaves `tex_mutates_tree` out
  (`NETWORK_TESTS != '1'`) when any `.fmt` entry under `texmf-var/web2c`
  (recursive, so `pdftex/pdflatex.fmt` counts) changed during the test step.
  `scripts/list-tex-formats.py` already lists them, and its Lua font-cache
  entries should not fail the check. The before/after listing already exists.
- A wider signal: compare `tlmgr info --list --only-installed` before and
  after, run with the sandbox's `tlmgr` under `TINYTEX_DIR` (the workflow does
  not put it on `PATH`, so a bare `tlmgr` inspects the original tree). It
  catches every change to the installed package inventory, not only those that
  rebuild formats.
- No `retries = 1`: a retry would hide the next drift instead of naming it.
- The two residual scheduled-run paths above were not filed as strands.

## Risks / tradeoffs

- The specific installing test per job is not identified; the conclusion
  rests on format changes observed around every failure, on the census, and
  on the errors stopping once #1511 removed the installs. A CI probe could name it, but the trigger no longer occurs on PR
  runs, so a probe would observe nothing.
- `fmtutil`'s in-place copy is upstream TeX Live behaviour; q2 cannot make it
  atomic. The defence is to keep installs off the shared tree while other
  tests read it.
