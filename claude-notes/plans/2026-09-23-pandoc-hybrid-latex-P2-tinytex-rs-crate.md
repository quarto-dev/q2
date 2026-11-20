# P2 — the `tinytex-rs` crate (standalone repository, no q2 dependency)

> **Superseded (2026-11-20, plan 10.4).** The [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [73 plans](2026-11-18-tex-output-epic/index.md) replace this plan, and all of them have landed. The epic's "Accounting of the earlier plans" maps every item below to the plan that carried it. This file is kept so that existing links stay valid; do not work from it.

**Date:** 2026-09-23 (split from the combined "P2 — pdf compile" doc, 2026-09-24; reworked
2026-09-30 for the standalone repository and the merged API design)
**Epic:** [`2026-09-23-pandoc-hybrid-latex.md`](2026-09-23-pandoc-hybrid-latex.md) — read
it first for scope, the settled Decisions, and the review findings (B3 and B4 shape this
doc's checklist).
**Design (authoritative for this phase):**
[`../designs/2026-09-30-tinytex-rs-api.md`](../designs/2026-09-30-tinytex-rs-api.md) — the
public API, the feature inventory (what Quarto 1 and q2 need), and the merge strategy
between the two existing implementations. This plan is the work breakdown; that note is the
contract.
**Research:** [`../research/2026-09-23-latex-pdf-pandoc-q1-inventory.md`](../research/2026-09-23-latex-pdf-pandoc-q1-inventory.md)
(Part 4 has the Q1 compile-leg detail and the tinytex-vs-Q1 comparison).
**Depends on:** nothing in q2. **This phase has no dependency on `quarto-core`,
`quarto-pandoc-types`, or any q2 pipeline machinery**, and the code does not live in the q2
repository: it is built, tested, and reviewed in **`posit-dev/tinytex-rs`**, in parallel
with P1. P3 consumes the finished crate.

## Scope

Build a general-purpose Rust library, with a command-line binary over it, that does what
both existing implementations do: detect a TeX Live/TinyTeX installation, drive `tlmgr`,
and run a compile **driver** that recovers from missing packages by parsing the `.log`.
(The design note's terminology section defines *engine*, *driver*, `latexmk` and
*emulation*; this plan uses them the same way.) The library's compile contract is one
serializable `CompileRequest`, and the `tinytex` binary is a thin layer that parses flags
into it, so the CLI and the API do exactly the same thing. The algorithm and install/tlmgr
behavior are derived from the R package `tinytex` on `main`
(`external-sources/tinytex`; read canonical files with
`git -C external-sources/tinytex show main:R/latex.R`, since the working tree may sit on a
feature branch), with the Quarto-only layers from Quarto 1's TypeScript added where the
design note's merge tables say so. Quarto 1's TS is **not** ported wholesale: it is a port of
the R package that has absorbed some later R fixes and gained Quarto-specific handling, and
the design note records, row by row, which behavior comes from which side.

Out of scope for this phase (see the design note for each):
- The `install` module (install/update/uninstall TinyTeX, repository probing, downloads).
  It is designed in the API but built later (M5), tracked by strand `bd-6s1fi9c7`, as the
  epic's scope-out of a TeX-distribution installer stands.
- DVI/XDV output, relocation of an installation, R's texmf tree.
- Real-`latexmk` command-line compatibility. There is no standard driver interface (design
  §1), so the `tinytex` CLI is a new interface, not a drop-in `latexmk`.
- Cancelling an in-flight compile.

## Status

Not started. The standalone repository has not been created yet. Revised 2026-11-17: the
`tinytex` CLI became a deliverable (M6) and the compile contract became `CompileRequest`
(M3).

**Open question carried to M3.** Quarto 1's `latex-auto-mk: false` and its `--no-auto-mk`
flag turn the rerun loop off. P3 lists `latex-auto-mk` among the keys it maps, but the
design's API has no field for it. Decide whether it is `runs(1, 1)`, a `CompileRequest`
field, or handled by q2 skipping the compile stage.

## Checklist

*M0 — repository bootstrap (Gordon creates `posit-dev/tinytex-rs`):*
- [ ] Repository with MIT license and an attribution notice for code and test fixtures
      derived from `rstudio/tinytex` and `quarto-cli` (both MIT).
- [ ] CI matrix on Linux, macOS, and Windows. Gate any `std::os::unix` /
      `std::os::windows` use properly; keep test-helper `cfg` gates aligned with their
      callers (Windows is not in q2's CI, so dead-code warnings under `-D warnings` are
      easy to miss).
- [ ] Copy the design note into the repository as `docs/design.md`; stub README.
- [ ] Tightly scoped `Cargo.toml` `description`, minimal dependencies, no q2 crates.
      Blocking core; no async runtime dependency.
- [ ] Conventions from design §9.4, cheap to apply from the start and costly to retrofit:
      derive `Serialize`/`Deserialize` on every public option, request, result, event, and
      error type; give errors stable string codes; give `Observer` events enough data, and a
      `Display` text, for a host to render its own messages.

*M1 — `log` module (pure functions, no IO):*
- [ ] Port the log-parsing matchers as the **union** of both implementations (design §3.1):
      `missing_packages`, `latex_error` with structured `Hint`s, `needs_rerun`,
      `missing_hyphenation`, `missing_modules` (glossaries/datetime2/polyglossia/babel),
      `latex_warnings`, `accessibility`, `index_error` (Q1's `findIndexError`). Keep
      Quarto-only matchers (luaotfload fallback,
      accessibility, `marginnote`, Ghostscript) in clearly labeled units.
- [ ] Error extraction: one block per `!` line, each ending at a blank line (R's
      approach), rather than one greedy span. Include multi-error logs among the fixtures
      and check that the output is bounded and readable compared with Q1's single span
      from the first `!` to "Here is how much".
- [ ] Hermetic tests seeded from the union of both corpora
      (`tinytex/tests/test-cran/test-latex.R`;
      `quarto-cli/tests/unit/latexmk/parse-error.test.ts` with `expl3-aborted.log`;
      `fmtutil-handler.test.ts`). **Copy fixture text into the crate's own test files**
      with attribution; never read `external-sources/` at test time. This module is the
      highest-value, most reusable part of the crate and gets the most thorough tests.

*M2 — `exec`, `config`, `detect`, `tlmgr`:*
- [ ] `Exec`/`CommandSpec`/`Observer`, `Config::from_env()`.
- [ ] Detection per design §3.2: `find_tinytex` is **filesystem-only** (q2 calls it on every
      render to fill the `TinyTexBinDir` Lua param); `find` adds `tlmgr` on `PATH` and macOS
      `/Library/TeX/texbin`; `is_tinytex` by name, `.tinytex` marker, or `fmtutil.cnf`;
      `installed_version` from the `version` file; `TINYTEX_DIR` override; Windows
      non-ASCII `APPDATA` falling back to `ProgramData`.
- [ ] `Distribution::command()`: PATH prepended, `TEXLIVE_PREFER_OWN=1`, and the Windows
      temp-script `cmd /c` indirection for `tlmgr`/`fmtutil` (the `runscript.tlu` 8.3-path
      workaround both upstreams carry).
- [ ] `Config` includes R's options (`tlmgr_path`, `usermode`, `delete_tlpdb`, `verbose`;
      design §9.4); `Distribution::is_writable`.
- [ ] `Tlmgr`: `version`, `search_file` (with the shortcut list `fandol`, `latex-lab`,
      `colorprofiles`), `info`, `repository`, `packages_for_log`/`install_for_log`,
      `is_installed`, batch `install` (update first only if a package is
      already installed; verify after; one retry after `update --self`), lazy `update`
      with `UpdateOutcome::TexLiveTooOld` and the skip-`fmtutil` rule, `remove`, `path`
      (macOS `/etc/paths.d` route), `set_repository`, `fmtutil` returning a non-fatal
      `FmtutilWarning`, and the `run` escape hatch.
- [ ] Mocked-`Exec` tests asserting the recorded `CommandSpec` sequences (install retry,
      lazy update, `TexLiveTooOld`, Windows wrapping).

*M3 — `compile` module:*
- [ ] `CompileRequest` (the serializable contract, with chained setters), `Compiler::new` and
      `Compiler::compile(tex, &request, …)` per the design's API. `Compiled` and
      `CompileError` derive `Serialize`; `CompileError` variants carry stable string codes.
      The loop: initial engine run → parse
      log → `tlmgr` install and retry (deduplicated against the last attempt) → index pass
      if a `.idx` exists (re-run the engine first) → bibliography pass (`Bib::Infer` /
      `Bibtex` / `Biber` / `Skip`; `.blg` failures run through the same package matcher) →
      recompile until stable within `runs(min, max)` → cleanup (only files this run
      created; stale log removed first).
- [ ] `Engine::Tectonic` short-circuits the whole loop (direct call, then check the PDF);
      `Engine::Latexmk` runs `latexmk` as the per-pass engine with
      `-interaction=batchmode -halt-on-error`, `-pdf` unless a `-pdf*` variant was given,
      and `-quiet`.
- [ ] Missing engine/bib/index commands located via `tlmgr search` (with the
      `texindy`→`xindy` mapping) when auto-install is on.
- [ ] `ToolPaths` overrides; `input_paths` → `TEXINPUTS` **and** `BSTINPUTS`
      (semicolon-joined, trailing separator); `output_dir`; `pdf_file`.
- [ ] Success means exit code 0 **and** the output file exists. `CompileError::Latex`
      carries the parsed summary, hints, log path, and the engine's stdout, stderr, and exit
      code. Reaching the maximum run count is reported in `Diagnostics`, not as an error.
- [ ] The Windows `.bib`-strip fixup in `.aux` uses R's condition (no `tlmgr` available on
      Windows); do not reproduce Quarto 1's never-true guard.
- [ ] Mocked-`Exec` tests for the loop; integration tests against a real TeX distribution
      that skip gracefully when none is present (precedent: the pampa tests that skip on a
      missing `pandoc`), plus a CI job with TinyTeX installed that exercises auto-install.
- [ ] Verify against a real `tlmgr` (design §7): batch install with one unknown package;
      whether setting `max_print_line` in the engine's environment avoids wrapped log lines
      on a system TeX Live; `Prefer::System` semantics.

*M6 — the `tinytex` command-line interface (design §5.1; not needed by P3, built after M4):*
- [ ] One package with the library and a `[[bin]] name = "tinytex"` behind a `cli` feature
      (`required-features`); `serde` stays a normal dependency, `clap` stays out of the
      default features so q2's dependency does not pull it in.
- [ ] Commands `compile`, `detect`, `tlmgr`, `log`, each calling the library function the
      design's table names; no behavior exists only in the CLI.
- [ ] `compile` flags per the design's table: Quarto 1's names (`--pdf-engine`,
      `--pdf-engine-opt`, `--bib-engine`, `--index-engine[-opt]`, `--min`, `--max`,
      `--output-dir`, `--no-clean`, `--no-auto-install`, `--tlmgr-opt`), `latexmk`-style
      aliases (`-outdir`, `-pdf`, `-xelatex`, `-lualatex`), and `--request`,
      `--print-request`, `--json`, `--events json`. `--bib-engine` takes the program, not
      Quarto 1's citation method.
- [ ] Parity tests: for each flag, the parsed request equals the one built through the
      library's setters (via `--print-request`); a JSON request round-trips through
      `--request`; a coverage test walks the `clap` definition and fails on a flag with no
      request field.
- [ ] Exit codes and the shape of `--json` error output, with the stable error codes.
- [ ] README section on the CLI, written for readers who have never heard of Quarto.

*M4 — documentation and first revision:*
- [ ] README documenting the crate as a standalone LaTeX-compile library, independent of
      Quarto — a reader landing on the repository should not need to know what Quarto is —
      plus rustdoc for the public API.
- [ ] Tag or record the revision P3 will pin.

## Details / design notes

### Why this phase is bigger than "wire up a subprocess"

Every other pandoc-hybrid format's tail is either nothing (docx/pptx/epub — Pandoc writes
the final bytes) or a single-shot compiler invocation (typst). LaTeX's tail is a
**stateful, iterative process** whose entire value is *not failing on a missing package*:
the log-parsing and auto-install loop is the feature, and no Rust implementation exists to
lean on (unlike `typst-gather` for typst's package staging). Building it from two
well-tested upstreams is real, non-trivial work, closer to `quarto-ooxml-extract` or a small
independent library than to a wiring task, and it needs neither P1 nor P3 to start.

### Why the crate boundary matters beyond reuse

The boundary is also a **testability** win. The log-parsing set can be unit-tested against
literal `.log` text with no subprocess, no LaTeX installation, and no q2 types in the
dependency graph, and the `tlmgr` and compile flows are testable through a mocked `Exec`.
That is the fast, hermetic testing this repo prefers, and it would be hard to achieve if the
parsing were entangled with `PipelineStage`/`StageContext` from the start.
