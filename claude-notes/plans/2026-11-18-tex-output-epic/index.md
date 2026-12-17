---
title: 'TeX output epic: plans'
date: 2026-11-18
description: 'The individual plans of the TeX output epic, by block, with their dependencies.'
status: done  # index of 73 plans, all landed on feature/tex-output (plan 10.4 closeout, 2026-11-20)
---

The plans of the [TeX output epic](../2026-09-23-pandoc-hybrid-latex.md). The epic holds the decisions, the architecture, the dependency index and the notes for plan authors; each plan below holds its own checklist (tests first), scope, details and acceptance. The plans are run by three lane agents with no orchestrator, as the [worker protocol](worker-protocol.md) describes. Every dependency is a whole completed plan. Plans 1.6, 1.7 and 2.2 share hot files: run them in that order. So do plans 8.5b, 8.6, 8.7 and 8.9, which edit the same panes.

## Block 1: Foundations (early resolution and per-format targets)

| Plan | Title | Depends on |
|---|---|---|
| [1.1](01.1-early-metadata-core.md) | Early metadata core | nothing. |
| [1.2](01.2-port-format-selection.md) | Port format selection and book scope | [1.1](01.1-early-metadata-core.md). |
| [1.3](01.3-port-record-sources.md) | Port record sources | [1.1](01.1-early-metadata-core.md). |
| [1.4](01.4-pandoc-target-writer-and-args.md) | `PandocTarget`: writer, arguments and per-format rules | nothing. |
| [1.5](01.5-pandoc-target-prepare-hooks.md) | `PandocTarget`: `prepare()` hooks and prestep | [1.4](01.4-pandoc-target-writer-and-args.md). |
| [1.6](01.6-attach-target-one-constructor.md) | Attach the target through one constructor | [1.1](01.1-early-metadata-core.md), [1.5](01.5-pandoc-target-prepare-hooks.md), [1.2](01.2-port-format-selection.md). |
| [1.7](01.7-requested-artifact-option.md) | Requested-artifact option | [1.1](01.1-early-metadata-core.md). |

## Block 2: TeX vocabulary (error subsystem, dispatch, identifiers)

| Plan | Title | Depends on |
|---|---|---|
| [2.1](02.1-tex-error-subsystem.md) | The `tex` error subsystem | nothing. |
| [2.2](02.2-engine-dispatch-and-identifiers.md) | Engine dispatch, formats and the hub key | [1.1](01.1-early-metadata-core.md), [1.2](01.2-port-format-selection.md), [1.4](01.4-pandoc-target-writer-and-args.md), [2.1](02.1-tex-error-subsystem.md). |

## Block 3: Templates and the `latex` writer

| Plan | Title | Depends on |
|---|---|---|
| [3.1](03.1-vendor-latex-template-tree.md) | Vendor the latex template tree | nothing. |
| [3.2](03.2-to-latex-thin-slice.md) | `--to latex`, thin slice | [1.6](01.6-attach-target-one-constructor.md), [2.2](02.2-engine-dispatch-and-identifiers.md), [6.3a](06.3a-fixture-corpus-layout.md). |
| [3.3](03.3-tex-format-defaults-and-params.md) | TeX format defaults and params | [3.2](03.2-to-latex-thin-slice.md). |
| [3.4](03.4-template-staging-override-by-name.md) | Template staging (override-by-name) | [3.2](03.2-to-latex-thin-slice.md), [3.1](03.1-vendor-latex-template-tree.md). |
| [3.5](03.5-koma-defaults-scrbook-heading-shift.md) | KOMA defaults, `scrbook` and heading shift | [3.4](03.4-template-staging-override-by-name.md), [3.3](03.3-tex-format-defaults-and-params.md). |
| [3.6](03.6-pdf-standard-normalization.md) | `pdf-standard` normalization | [3.2](03.2-to-latex-thin-slice.md), [3.4](03.4-template-staging-override-by-name.md), [3.3](03.3-tex-format-defaults-and-params.md). |
| [3.7](03.7-citation-handling-tex-family.md) | Citation handling for the TeX family | [3.3](03.3-tex-format-defaults-and-params.md), [1.5](01.5-pandoc-target-prepare-hooks.md). |
| [3.8](03.8-typst-gated-seams.md) | Typst-gated seams for the TeX family | [3.2](03.2-to-latex-thin-slice.md), [2.2](02.2-engine-dispatch-and-identifiers.md), [3.7](03.7-citation-handling-tex-family.md). |

## Block 4: The `.tex` fixup stage

| Plan | Title | Depends on |
|---|---|---|
| [4.1](04.1-fixup-framework.md) | Fixup framework | [3.2](03.2-to-latex-thin-slice.md), [6.3a](06.3a-fixture-corpus-layout.md), [6.3b](06.3b-fixture-corpus-documents.md). |
| [4.2](04.2-fixup-floats-crossrefs.md) | Floats and crossrefs | [4.1](04.1-fixup-framework.md), [6.3a](06.3a-fixture-corpus-layout.md), [6.3b](06.3b-fixture-corpus-documents.md). |
| [4.3](04.3-fixup-bibliography-citations.md) | Bibliography and citations | [4.1](04.1-fixup-framework.md), [3.7](03.7-citation-handling-tex-family.md), [6.3a](06.3a-fixture-corpus-layout.md), [6.3b](06.3b-fixture-corpus-documents.md). |
| [4.4](04.4-fixup-margin-sidenotes-captions.md) | Margin, sidenote and caption handling | [4.1](04.1-fixup-framework.md), [6.3a](06.3a-fixture-corpus-layout.md), [6.3b](06.3b-fixture-corpus-documents.md), [3.3](03.3-tex-format-defaults-and-params.md). |
| [4.5](04.5-fixup-code-annotations.md) | Code annotations | [4.1](04.1-fixup-framework.md), [6.3a](06.3a-fixture-corpus-layout.md), [6.3b](06.3b-fixture-corpus-documents.md), [3.3](03.3-tex-format-defaults-and-params.md). |
| [4.6](04.6-port-latex-source-smoke-tier.md) | Port the LaTeX-source smoke tier | [6.12](06.12-smoke-all-latex-predicates-and-tex-gate.md), [4.1](04.1-fixup-framework.md), [4.2](04.2-fixup-floats-crossrefs.md), [4.3](04.3-fixup-bibliography-citations.md), [4.4](04.4-fixup-margin-sidenotes-captions.md), [4.5](04.5-fixup-code-annotations.md), [3.7](03.7-citation-handling-tex-family.md), [3.5](03.5-koma-defaults-scrbook-heading-shift.md). |

## Block 5: The `tinytex-rs` crate and CLI

| Plan | Title | Depends on |
|---|---|---|
| [5.1](05.1-crate-repository-bootstrap.md) | Repository bootstrap (M0) | Gordon creating `posit-dev/tinytex-rs` (a human step; public, or private with access for the agents). |
| [5.2](05.2-crate-log-module.md) | The `log` module (M1) | [5.1](05.1-crate-repository-bootstrap.md). |
| [5.3a](05.3a-crate-exec-config-detect.md) | Execution, configuration and detection (M2, first half) | [5.1](05.1-crate-repository-bootstrap.md), [5.2](05.2-crate-log-module.md). |
| [5.3b](05.3b-crate-tlmgr-and-lock.md) | `tlmgr` and the install lock (M2, second half) | [5.1](05.1-crate-repository-bootstrap.md), [5.3a](05.3a-crate-exec-config-detect.md), [5.2](05.2-crate-log-module.md). |
| [5.4a](05.4a-crate-compile-types-and-loop.md) | The `compile` module: types and the rerun loop (M3, first half) | [5.2](05.2-crate-log-module.md), [5.3a](05.3a-crate-exec-config-detect.md), [5.3b](05.3b-crate-tlmgr-and-lock.md). |
| [5.4b](05.4b-crate-compile-outputs-and-engines.md) | The `compile` module: outputs, engines and real-TeX tests (M3, second half) | [5.4a](05.4a-crate-compile-types-and-loop.md). |
| [5.5](05.5-crate-docs-first-tag.md) | Documentation and first tagged revision (M4) | [5.4b](05.4b-crate-compile-outputs-and-engines.md). |
| [5.6](05.6-tinytex-cli.md) | The `tinytex` command-line interface (M6) | [5.5](05.5-crate-docs-first-tag.md), [6.8b](06.8b-tex-warnings.md) (scheduled after the q2 compile plans have exercised the API). |

## Block 6: Test infrastructure and the compile stage

| Plan | Title | Depends on |
|---|---|---|
| [6.1](06.1-tex-in-ci-and-dev-tooling.md) | TeX in CI and dev tooling | nothing. |
| [6.2](06.2-context-in-ci.md) | ConTeXt in CI | [6.1](06.1-tex-in-ci-and-dev-tooling.md). |
| [6.3a](06.3a-fixture-corpus-layout.md) | TeX fixture corpus: layout and rules | nothing (schedule it early: the fixup plans consume its layout). |
| [6.3b](06.3b-fixture-corpus-documents.md) | TeX fixture corpus: initial documents | [6.3a](06.3a-fixture-corpus-layout.md), [3.2](03.2-to-latex-thin-slice.md), [6.1](06.1-tex-in-ci-and-dev-tooling.md), [3.7](03.7-citation-handling-tex-family.md), [3.3](03.3-tex-format-defaults-and-params.md). |
| [6.4](06.4-tinytexbindir-and-discovery.md) | `TinyTexBinDir` and discovery | [6.5a](06.5a-tex-compile-stage-success-path.md) (which pins the crate and discovers the engines). |
| [6.5a](06.5a-tex-compile-stage-success-path.md) | `TexCompileStage`, success path; `Pdf` admitted | [2.2](02.2-engine-dispatch-and-identifiers.md), [3.2](03.2-to-latex-thin-slice.md), [3.7](03.7-citation-handling-tex-family.md), [3.8](03.8-typst-gated-seams.md), [4.1](04.1-fixup-framework.md), [5.5](05.5-crate-docs-first-tag.md), [6.1](06.1-tex-in-ci-and-dev-tooling.md). |
| [6.5b](06.5b-output-opt-ins.md) | Output opt-ins (`keep-tex`, `latex-output-dir`, `latex-clean`, `--debug`) | [6.5a](06.5a-tex-compile-stage-success-path.md). |
| [6.6](06.6-tex-config-mapping.md) | Configuration mapping | [3.3](03.3-tex-format-defaults-and-params.md), [3.7](03.7-citation-handling-tex-family.md), [6.5a](06.5a-tex-compile-stage-success-path.md), [6.5b](06.5b-output-opt-ins.md). |
| [6.7](06.7-exec-adapter-locking-progress.md) | The `Exec` adapter, locking and progress | [6.5a](06.5a-tex-compile-stage-success-path.md). |
| [6.8a](06.8a-tex-diagnostics.md) | Diagnostics: codes and failures | [6.5b](06.5b-output-opt-ins.md), [2.1](02.1-tex-error-subsystem.md), [6.7](06.7-exec-adapter-locking-progress.md). |
| [6.8b](06.8b-tex-warnings.md) | Diagnostics: success warnings | [6.8a](06.8a-tex-diagnostics.md). |
| [6.9](06.9-pandoc-built-route.md) | The Pandoc-built route | [6.5a](06.5a-tex-compile-stage-success-path.md), [6.6](06.6-tex-config-mapping.md), [6.7](06.7-exec-adapter-locking-progress.md), [6.8a](06.8a-tex-diagnostics.md). |
| [6.10](06.10-tectonic-and-no-tlmgr.md) | Tectonic and engines without `tlmgr` | [6.6](06.6-tex-config-mapping.md), [3.4](03.4-template-staging-override-by-name.md), [3.5](03.5-koma-defaults-scrbook-heading-shift.md), [6.8a](06.8a-tex-diagnostics.md). |
| [6.11](06.11-tex-in-e2e-workflows.md) | TeX in the e2e workflows | [6.1](06.1-tex-in-ci-and-dev-tooling.md), [6.5a](06.5a-tex-compile-stage-success-path.md). |
| [6.12](06.12-smoke-all-latex-predicates-and-tex-gate.md) | Smoke-all LaTeX predicates and the TeX gate | [3.2](03.2-to-latex-thin-slice.md), [6.1](06.1-tex-in-ci-and-dev-tooling.md), [6.3a](06.3a-fixture-corpus-layout.md). |

## Block 7: Beamer, ConTeXt and end-to-end verification

| Plan | Title | Depends on |
|---|---|---|
| [7.1](07.1-vendor-beamer-template-tree.md) | Vendor the beamer template tree | [3.1](03.1-vendor-latex-template-tree.md). |
| [7.2](07.2-beamer.md) | Beamer | [3.3](03.3-tex-format-defaults-and-params.md), [3.5](03.5-koma-defaults-scrbook-heading-shift.md), [6.5a](06.5a-tex-compile-stage-success-path.md), [7.1](07.1-vendor-beamer-template-tree.md). |
| [7.3](07.3-context.md) | ConTeXt | [6.5a](06.5a-tex-compile-stage-success-path.md), [6.2](06.2-context-in-ci.md), [7.2](07.2-beamer.md), [6.5b](06.5b-output-opt-ins.md), [6.7](06.7-exec-adapter-locking-progress.md). |
| [7.4](07.4-end-to-end-fixture-matrix.md) | End-to-end fixture matrix | [3.5](03.5-koma-defaults-scrbook-heading-shift.md), [4.2](04.2-fixup-floats-crossrefs.md), [4.3](04.3-fixup-bibliography-citations.md), [4.4](04.4-fixup-margin-sidenotes-captions.md), [4.5](04.5-fixup-code-annotations.md), [6.3b](06.3b-fixture-corpus-documents.md), [6.6](06.6-tex-config-mapping.md), [6.8a](06.8a-tex-diagnostics.md), [6.9](06.9-pandoc-built-route.md), [6.10](06.10-tectonic-and-no-tlmgr.md), [6.11](06.11-tex-in-e2e-workflows.md), [7.2](07.2-beamer.md), [7.3](07.3-context.md), [6.8b](06.8b-tex-warnings.md), [7.5](07.5-port-pdf-text-smoke-tier.md). |
| [7.5](07.5-port-pdf-text-smoke-tier.md) | Port the PDF-text smoke tier | [6.5a](06.5a-tex-compile-stage-success-path.md), [6.6](06.6-tex-config-mapping.md), [6.12](06.12-smoke-all-latex-predicates-and-tex-gate.md), [3.6](03.6-pdf-standard-normalization.md), [6.8b](06.8b-tex-warnings.md). |

## Block 8: Preview

| Plan | Title | Depends on |
|---|---|---|
| [8.1](08.1-latex-pdf-route.md) | The `latex-pdf` route | [1.7](01.7-requested-artifact-option.md), [2.2](02.2-engine-dispatch-and-identifiers.md), [3.8](03.8-typst-gated-seams.md), [6.5a](06.5a-tex-compile-stage-success-path.md), [6.7](06.7-exec-adapter-locking-progress.md). |
| [8.2](08.2-preview-in-place-and-watchers.md) | Preview builds in place: watch policy and build files | [8.1](08.1-latex-pdf-route.md). |
| [8.3](08.3-progress-endpoint.md) | Progress endpoint | [8.1](08.1-latex-pdf-route.md), [6.7](06.7-exec-adapter-locking-progress.md). |
| [8.4](08.4-shared-session-policy.md) | Shared-session policy | [6.6](06.6-tex-config-mapping.md), [6.7](06.7-exec-adapter-locking-progress.md), [6.8a](06.8a-tex-diagnostics.md), [8.1](08.1-latex-pdf-route.md), [8.3](08.3-progress-endpoint.md). |
| [8.5a](08.5a-host-capability-for-latex-pdf.md) | Host capability for `latex-pdf` | [8.1](08.1-latex-pdf-route.md). |
| [8.5b](08.5b-hub-client-router-rule.md) | Hub-client router rule and strings | [8.5a](08.5a-host-capability-for-latex-pdf.md). |
| [8.6](08.6-hub-client-diagnostics-pane.md) | Hub-client diagnostics pane | [6.8a](06.8a-tex-diagnostics.md), [8.1](08.1-latex-pdf-route.md). |
| [8.7](08.7-hub-client-progress-ui.md) | Hub-client progress UI | [8.3](08.3-progress-endpoint.md). |
| [8.8](08.8-preview-modes-verification.md) | Preview modes verification | [6.11](06.11-tex-in-e2e-workflows.md), [8.2](08.2-preview-in-place-and-watchers.md), [8.3](08.3-progress-endpoint.md), [8.4](08.4-shared-session-policy.md), [8.5b](08.5b-hub-client-router-rule.md), [8.6](08.6-hub-client-diagnostics-pane.md), [8.7](08.7-hub-client-progress-ui.md), [8.9](08.9-download-as-and-tex-view.md). |
| [8.9](08.9-download-as-and-tex-view.md) | "Download as" and the `.tex` source view | [8.1](08.1-latex-pdf-route.md), [8.5b](08.5b-hub-client-router-rule.md). |

## Block 9: The knitr LaTeX lift

| Plan | Title | Depends on |
|---|---|---|
| [9.1](09.1-consolidate-latex-target-predicate.md) | Consolidate the LaTeX-target classification | nothing. |
| [9.2](09.2-presenter-latex-defaults.md) | The presenter for LaTeX targets | [9.1](09.1-consolidate-latex-target-predicate.md). |
| [9.3](09.3-r-capture-latex-targets.md) | knitr capture for LaTeX targets | [9.1](09.1-consolidate-latex-target-predicate.md). |
| [9.4](09.4-flip-latex-targets.md) | Flip the knitr targets | [9.2](09.2-presenter-latex-defaults.md), [9.3](09.3-r-capture-latex-targets.md). |
| [9.5](09.5-knitr-docs-and-context-route.md) | knitr documentation for LaTeX targets and the ConTeXt route | [9.4](09.4-flip-latex-targets.md). |
| [9.6](09.6-knitr-to-pdf-end-to-end.md) | knitr and Jupyter to PDF end to end | [9.4](09.4-flip-latex-targets.md), [9.7](09.7-jupyter-kernel-setup-latex.md), [6.6](06.6-tex-config-mapping.md), [6.3a](06.3a-fixture-corpus-layout.md). |
| [9.7](09.7-jupyter-kernel-setup-latex.md) | Jupyter kernel setup for LaTeX targets | [9.2](09.2-presenter-latex-defaults.md). |
| [9.8](09.8-julia-latex-targets.md) | Julia on the LaTeX targets | [9.4](09.4-flip-latex-targets.md), [3.2](03.2-to-latex-thin-slice.md), [6.5a](06.5a-tex-compile-stage-success-path.md), [7.2](07.2-beamer.md), [7.3](07.3-context.md). |

## Block 10: Documentation and closeout

| Plan | Title | Depends on |
|---|---|---|
| [10.1](10.1-user-docs-for-formats.md) | User documentation for the formats | [3.5](03.5-koma-defaults-scrbook-heading-shift.md), [3.6](03.6-pdf-standard-normalization.md), [6.6](06.6-tex-config-mapping.md), [6.9](06.9-pandoc-built-route.md), [7.2](07.2-beamer.md), [7.3](07.3-context.md), [8.8](08.8-preview-modes-verification.md), [9.5](09.5-knitr-docs-and-context-route.md), [6.8b](06.8b-tex-warnings.md). |
| [10.2](10.2-tex-installation-guide.md) | TeX installation guide | [6.4](06.4-tinytexbindir-and-discovery.md), [6.5a](06.5a-tex-compile-stage-success-path.md), [6.8a](06.8a-tex-diagnostics.md). |
| [10.3](10.3-differences-from-quarto-1.md) | Differences from Quarto 1 | [2.2](02.2-engine-dispatch-and-identifiers.md), [3.5](03.5-koma-defaults-scrbook-heading-shift.md), [3.7](03.7-citation-handling-tex-family.md), [6.6](06.6-tex-config-mapping.md), [6.9](06.9-pandoc-built-route.md), [6.10](06.10-tectonic-and-no-tlmgr.md), [8.4](08.4-shared-session-policy.md), [6.8b](06.8b-tex-warnings.md). |
| [10.4](10.4-closeout.md) | Closeout | everything. |
