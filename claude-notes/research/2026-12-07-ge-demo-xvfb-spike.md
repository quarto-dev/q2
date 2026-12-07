---
title: 'Xvfb spike for the git-epochs demo'
date: 2026-12-07
description: 'Answers to the nine questions of plan 5.2: do the demo stories run on Linux under Xvfb, what breaks, and the exact package and command list the demo image needs.'
---

Run on 2026-12-07 in a scratch `ubuntu:24.04` arm64 container (`ge-spike-52`) on colima (6 CPUs, 12 GiB), with the Linux `q2` from [plan 5.1](../plans/2026-12-06-ge-demo-bundle-epic/05.1-linux-q2-build.md), from [plan 5.2](../plans/2026-12-06-ge-demo-bundle-epic/05.2-xvfb-spike.md). Baseline: the [5.0 pre-study](2026-12-07-ge-demo-docker-prestudy.md).

## Verdict

(filled in at the end)

## Questions and pass criteria

Written before anything was run. Each question ends as pass, fail, or fixed, with evidence. A question that 5.0 answered with a bare launch and that the demo code does not change gets a one-line confirmation.

| Q | Question | Pass criterion |
|---|---|---|
| 1 | Does VS Code 1.101.2 (linux-arm64, from `downloadAndUnzipVSCode`) start under Xvfb with the flags in `launch.ts` (`--no-sandbox`, `--disable-gpu`), and what `--shm-size` does it need? | the demo's own VS Code launch reaches a window; the smallest passing `--shm-size` is recorded |
| 2 | Do headed Chromium popups get the layout's rectangles through `Browser.setWindowBounds`, with openbox and without a window manager? | read-back bounds equal the layout's rectangles, both ways |
| 3 | Does `BrowserWindow.setBounds` place the VS Code windows the same way? | the `layout` events show the requested and the read-back rectangles equal |
| 4 | Does `node-pty` build, and do the terminal windows work? | `pty.node` exists after `npm ci`; the terminal window shows a shell prompt |
| 5 | What does `rv sync` need on Linux (R 4.3 from where, which libraries, how long), and does `uv sync` work for the journal? | both complete through the demo's own setup code; timings recorded |
| 6 | Does the clipboard path (Join session, the pasted command of `vscode-share`) work? | the `vscode-share` story passes its join step; the noVNC panel half is listed as untested if it cannot be run here |
| 7 | Do the key chords and the find fallback from plans 1.2 and 1.5 work with Linux Chromium and Electron wheel behavior? | the stories' scroll and find steps pass; the `scroll` events show the measured ratio |
| 8 | Do the three default stories pass `--fast`, and how long does each take compared with macOS (plan 1.5: 1m03s to 3m12s)? | three `pass` lines; durations recorded |
| 9 | What does one paced run cost in wall time, memory, and CPU with software rendering? | `hub-browser` paced: wall time, peak memory from `docker stats`, and any step that times out |
