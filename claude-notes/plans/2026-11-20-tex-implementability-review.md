---
title: 'TeX output plans: implementability review (second review)'
date: 2026-11-20
description: 'Record of the second review of the TeX output epic: what five independent reviewers found, what was verified, what Gordon decided, and where each change landed in the plans.'
status: complete  # folded into the epic as Rev 11
---

Record of the second review of the [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [plans](2026-11-18-tex-output-epic/index.md). The first review (2026-11-19) checked sequencing, fidelity to Quarto 1 and R, the code, and users and operators. This one asked whether an engineer or agent could pick up each plan cold and build it, and whether the whole design holds together.

## Method

Five read-only reviewers, each told the settled decisions so as not to re-report them:

- four Sonnet reviewers, each on a different subset of the plans: foundations and knitr; templates, citations and fixups; the crate, CI, the compile stage, beamer and ConTeXt; diagnostics, the Pandoc route, tectonic, e2e, preview, hub-client and docs;
- one Opus reviewer for the design as a whole.

Every claim that changed a plan was checked against the code, the Quarto 1 sources at v1.11.6, the R package, or a small experiment, before it was applied. Findings that the reviewers could not support, or that a later decision overtook, were not applied.

## Design decisions

| Question | Decision | Decided by |
|---|---|---|
| Where does the TeX build run? | In the document's directory, with all artifacts there, as Quarto 1 does, in `q2 render` and in preview. The separate `.quarto/tex-build/` directory, `build.sh` and the crate working-directory field are dropped. | Gordon |
| Where does preview's final PDF go? | Its normal output location, as in Quarto 1's preview. | Gordon |
| Preview deadline | One budget for the whole compile, 600 seconds, set by the host with `QUARTO_PREVIEW_TEX_TIMEOUT` (whole seconds, `0` means none, invalid stops startup). Typst and Pandoc keep 120 seconds. `q2 render` has none. | Gordon |
| Installs and a superseding edit | `tlmgr` operations that change the installation are not killed by a supersede; the deadline still applies. | Gordon |
| Parallel TeX builds | None for now: one TeX build at a time, project render and preview (D52). | Gordon |
| Remote images | No Rust prefetch. Quarto 1's vendored Lua filter handles them. | Gordon |
| `q2 preview --static` | Supports TeX PDFs and follows `q2 render` behavior. | Gordon |
| `-M` with `--ui editor` | Accepted for the host-policy keys only; strand `bd-y9t3phy4` for the rest. | Gordon |
| `pdf-engine` in shared sessions | Not restricted; guest `latexmk` with `--allow-edit` documented. | Gordon |
| Guest builds writing into the host's project | Accepted and documented. | Gordon |
| Startup message for shared TeX previews | A `note:`, not a warning. | Gordon |
| A hand-written `<stem>.tex` and `format: [latex, pdf]` | Quarto 1 parity; strand `bd-mfwe9mp4` for doing better when several formats can render in one invocation. | Gordon |
| Engine option flags after `--` | Append to the document's values, as in Quarto 1. Repeated `-M` of one key still replaces (`bd-k8ui7n5m`); the array form is the escape hatch. | Gordon |
| Where the target lives | `pandoc_target: Option<PandocTarget>` on `Format`. | Gordon |
| `AGENTS.md` and the fixup stage | Plan 4.1 adds a sentence naming `TexFixupStage` as the sanctioned exception to the "no DOM postprocessor" rule. | Gordon |
| Plan dependencies around the compile stage | Two edges added (6.8a and 7.3 on 6.7); the stage is a directory of modules, one per plan. | Gordon |
| Plan splits | 5.3 into 5.3a and 5.3b; 8.5 into 8.5a and 8.5b. | Gordon |
| Plans 6.5b and 8.2 | 6.5b stays as a smaller plan (the output opt-ins); 8.2 becomes the preview-in-place plan. | lead, on the default |

## Experiments

- **kpathsea and `./` or `../`** (Opus reviewer, rerun by the lead): with `TEXINPUTS` pointing at the document directory and the working directory elsewhere, `figs/f.png` resolves, `./figs/f.png` and `../logo.png` do not.
- **`bibtex` and `makeindex` with `-output-directory`** (lead, local TinyTeX): `pdflatex` writes into an output directory outside the working directory; `bibtex` and `makeindex` refuse under TeX Live's default `openout_any = p`, with or without a dot in the directory name, and `TEXMFOUTPUT` does not help. They work when the output directory is inside the working directory or with `openout_any=a`. `biber`, `lualatex`, `xelatex` and `context` were not tested.
- **Remote images** (lead, from Pandoc's source and a run): `pandoc -o x.tex` leaves the URL; Pandoc's PDF path downloads it. Quarto 1 compensates in `quarto-post/pdf-images.lua`, which q2 vendors. Not run end to end; plans 6.5a and 6.11 carry the check.

## Findings that changed the plans

The reviewers' reports were the source; this table groups what was verified and applied. The plan files hold the detail.

| Area | What was wrong or missing | Where fixed |
|---|---|---|
| Early metadata | One `null` rule claimed, but three readers disagree; the `EarlyMetadata` API was not specified; the no-project caller was missing | 1.1, 1.2, 1.3 |
| `PandocTarget` extraction | The `-citations` writer suffix branch was missing; the citation check "mutates blocks" bullet contradicted the code; hook inputs undefined | 1.5, 1.6 |
| Margin and annotation keys | `citation-location`, `reference-location` and `code-annotations` never reach Lua for the TeX family; Pandoc rejects `--reference-location margin` for LaTeX | 3.3, 3.7, 4.3 to 4.5 |
| Citeproc in margin mode | A second place suppresses citeproc | 3.7 |
| Typst-gated seams | Prefetch stage is not in a native stage list; `source_mirroring_resolver` is a fifth typst-keyed seam | 3.8 |
| Templates | Quarto's `template.tex` becoming the active template was never said | 3.4 |
| Fixup processors | Code annotation processors misdescribed; per-line contract, order dependencies and a non-terminating loop not stated; fixtures that never trigger a processor | 4.1 to 4.5, 6.3b |
| Crate | Missing hyphenation and module reruns in the compile loop; undefined defaults and types; no `Cancelled` variant | 5.2 to 5.4, design note |
| Compile stage | Per-child deadlines instead of one budget; no code for the "not yet implemented" error; ConTeXt plan used an adapter it did not depend on | 6.5a, 6.7, 7.3 |
| CI | Cache mutation, nextest test group, disk space, historic mirror pin, tectonic never installed, fail-versus-skip rule | 6.1, 6.2, 6.10 |
| Diagnostics | Code 10 needs `CompileError::Cancelled` from the adapter | 6.8a |
| Preview and hub-client | Hardcoded `TYPST_PDF_KEY` sites unnamed; one flag cannot say both "embed" and "browser-only host"; status endpoint unspecified; success warnings never reach the pane; `--static` refuses PDFs | 8.1, 8.3, 8.5a, 8.5b, 8.6 |
| Docs | Three existing pages become false; `migrating-markdown` is the wrong home for the differences page; the closeout was not executable | 10.1, 10.3, 10.4 |
| Knitr | The R-side work may already exist in the vendored R; one source for the target list unspecified; docs section cited does not exist | 9.1 to 9.6 |

## Not applied

- Reviewer findings that the build-in-place decision overtook: `BIBINPUTS` as a crate input, `build.sh` and the record of commands that ran, the retained-directory map, and the build-directory working-directory problem.
- Opus' suggestion to defer the `tinytex` CLI (5.6): D1 puts it in scope.
- Opus' suggestion to put the target on the contexts instead of `Format`: decided against.

## Strands

- Filed: `bd-y9t3phy4` (`-M` with `--ui editor` for every key), `bd-mfwe9mp4` (several formats of one document in one invocation), `bd-u457m5l4` (simplify the array-valued `-M` docs).
- Commented: `bd-k8ui7n5m` (the append decision and the array examples), `bd-6gs0u0n1` (preview builds in place), `bd-53ghs702` (the `bibtex` and `makeindex` experiment).

## Open

- Parallel TeX builds are deferred; no strand is filed.
- `biber`, `lualatex`, `xelatex` and `context` were not tested for the output-directory finding. It no longer constrains the design, since builds run in place, but it matters to anyone using `latex-output-dir` outside the document directory.
