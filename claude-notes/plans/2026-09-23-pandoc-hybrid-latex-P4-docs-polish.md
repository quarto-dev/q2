# P4 — Docs & polish

> **Superseded (2026-11-20, plan 10.4).** The [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [73 plans](2026-11-18-tex-output-epic/index.md) replace this plan, and all of them have landed. The epic's "Accounting of the earlier plans" maps every item below to the plan that carried it. This file is kept so that existing links stay valid; do not work from it.

**Date:** 2026-09-23 (split out from the single-doc plan, 2026-09-24; reworked 2026-09-30)
**Epic:** [`2026-09-23-pandoc-hybrid-latex.md`](2026-09-23-pandoc-hybrid-latex.md)
**Depends on:** [P1](2026-09-23-pandoc-hybrid-latex-P1-latex-writer.md),
[P2](2026-09-23-pandoc-hybrid-latex-P2-tinytex-rs-crate.md), and
[P3](2026-09-23-pandoc-hybrid-latex-P3-compile-stage-wiring.md) — all need to be
working before docs describe them and the workspace-wide verify gate is meaningful.

Beamer is its own sibling plan, not a phase of this epic (epic Decision 4); its seed
sketch is [`2026-09-24-pandoc-hybrid-latex-beamer-followon.md`](2026-09-24-pandoc-hybrid-latex-beamer-followon.md),
and beamer's own docs land with that plan, not here. The crate's own README and rustdoc
are part of P2 (milestone M4), in the `posit-dev/tinytex-rs` repository.

## Status

Not started.

## Checklist

- [ ] `docs/` pages for `latex`/`pdf` (usage-focused, per the repo's `docs/`
      convention; beamer docs land with the beamer plan — epic Decision 4).
- [ ] A docs section on getting a TeX distribution. `q2 install tinytex` is not
      available (strand `bd-6s1fi9c7`; the epic scopes out wiring it), so explain the
      supported setups: an
      existing TeX Live on `PATH`, TinyTeX installed by other means in its
      platform-standard directory (`~/Library/TinyTeX`, `~/.TinyTeX`, `%APPDATA%/TinyTeX`),
      and the per-tool `QUARTO_PDFLATEX`/`QUARTO_XELATEX`/`QUARTO_LUALATEX`/`QUARTO_LATEXMK`
      overrides. P3's "no TeX installation detected" message points here.
- [ ] Audit the Q1-cited upstream Pandoc bugs in the vendored latex Lua against the
      epic's pinned pandoc floor (3.13 on `main` as of 2026-11-17; the writer-hybrid epic's P4 originally set 3.10); drop any
      workaround already fixed upstream rather than porting dead code.
- [ ] Full workspace verification: `cargo xtask verify` (full, since this touches
      `quarto-core`) before any push.
