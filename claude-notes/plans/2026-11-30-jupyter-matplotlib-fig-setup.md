---
title: 'Jupyter: set matplotlib figure options in the Python kernel (bd-bfxl9mvb)'
date: 2026-11-30
description: 'The Jupyter Python setup request now runs Quarto 1 matplotlib setup, so fig-width, fig-height, fig-dpi and fig-format reach matplotlib.'
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in PR #1420 (python_matplotlib_setup in crates/quarto-core/src/engine/execute_info.rs + tests)
braid:
  strand: bd-bfxl9mvb
---

Issue: <https://github.com/quarto-dev/q2/issues/1411>

## Overview

**Before.** The per-document setup request q2 runs in a Jupyter kernel
(`jupyter_setup_code`, `crates/quarto-core/src/engine/execute_info.rs`) only
updated `os.environ` with the `QUARTO_*` variables. matplotlib doesn't read
them, so it kept its defaults (6.4 x 4.8 in at 100 dpi, plain png) and ignored
`fig-width`, `fig-height`, `fig-dpi` and `fig-format`.

**After.** For a Python kernel the setup request also runs Quarto 1's
matplotlib block (`share/jupyter/lang/python/setup.py`): `figure.figsize`,
`figure.dpi`, `savefig.dpi = "figure"`, and `set_matplotlib_formats(fig-format)`
(from `matplotlib_inline`, falling back to `IPython.display`), all inside a
`try` so a kernel without matplotlib is unaffected.

The setup needs the raw options: `QUARTO_FIG_*` reports `retina` as `png` at
twice the dpi. So `prepare_execute_env` (`stage/stages/engine_execution.rs`)
also returns its `FigOptions`, which reach the Jupyter engine through the new
`ExecutionContext::fig_options` (`engine/context.rs`) and are passed to
`jupyter_setup_code` in `engine/jupyter/text_execute.rs`. The presenter
already reads an image's displayed width and height from the output metadata,
so retina figures show at the figure's size without other changes.

## Work items

- [x] `jupyter_setup_code` takes `Option<&FigOptions>`; the Python branch appends the matplotlib setup.
- [x] `ExecutionContext::fig_options`, set by `EngineExecutionStage` from `prepare_execute_env`.
- [x] The Jupyter text executor passes it to the setup request.
- [x] Unit tests on the generated code (Python with figure options; R and Julia unaffected).
- [x] Checked the generated Python by hand in an IPython shell with matplotlib 3.11 (rcParams set, retina formatter registered, namespace clean, failure path silent).
