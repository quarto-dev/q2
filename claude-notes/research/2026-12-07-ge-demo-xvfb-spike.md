---
title: 'Xvfb spike for the git-epochs demo'
date: 2026-12-07
description: 'Answers to the nine questions of plan 5.2: do the demo stories run on Linux under Xvfb, what breaks, and the exact package and command list the demo image needs.'
---

Run on 2026-12-07 in a scratch `ubuntu:24.04` arm64 container (`ge-spike-52`) on colima (6 CPUs, 12 GiB), with the Linux `q2` from [plan 5.1](../plans/2026-12-06-ge-demo-bundle-epic/05.1-linux-q2-build.md), from [plan 5.2](../plans/2026-12-06-ge-demo-bundle-epic/05.2-xvfb-spike.md). Baseline: the [5.0 pre-study](2026-12-07-ge-demo-docker-prestudy.md).

## Verdict

**All three default stories pass `--fast` under Xvfb on linux-arm64**, at 1920x1200 and at 1440x900, with the fixes below. Two things stood in the way, and both are fixed: a Rust bug in the hub's file watcher (a feedback loop that exists only on Linux; fixed in `quarto-hub`, with the owner's go-ahead) and a missing system package (`r-cran-rmarkdown`). No demo code needed a change. Open items for 5.3 and 5.4 are listed at the end.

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

## Answers

| Q | Verdict | Evidence |
|---|---|---|
| 1 | pass | The demo's own launch (`launch.ts`: `--no-sandbox --disable-gpu`) reaches a window. `--shm-size=64m` (Docker's default) passes `hub-vscode-clone` and `vscode-share` (the second runs two VS Code windows); 2g also passes. No larger value is needed. VS Code needed GTK and friends, which Playwright's `--with-deps` does not install (below). |
| 2 | pass | With openbox and with no window manager, `xwininfo -root -tree` shows the Chromium windows at the layout's rectangles: editors 960x878 at +0+30 and +960+30, terminals 960x292 at +0+908 and +960+908. With openbox the terminal frames are 962x317 at -1+888 and 959+888: the frame around the same client rectangle. |
| 3 | pass | The VS Code window (the guest) is 960x878 at +960+30 with no window manager, the `guestEditor` rectangle of the `layout` event. With openbox its frame reads the same. |
| 4 | pass | `npm ci` builds `node-pty` from source (`build/Release/pty.node` exists; `python3`, `make`, `g++` installed). The terminal windows run `zsh` with a prompt (screenshots). `spawn-helper` is absent, as `terminal-server.ts` expects. |
| 5 | pass | The demo's own setup runs `rv sync` and `rv library` on noble with apt's R 4.3.3: 23 packages in `rv/library/4.3/aarch64/noble`. Cold timings are the 5.0 ones (12 s, 3 of 23 compiled from source, no extra library); warm here: 2 s for `rv sync`, 0.2 s for `uv sync`. **The R chunk needs `rmarkdown` in the system R library**, which the journal's `rproject.toml` does not list (`ggplot2`, `knitr`, `jsonlite`): without it `q2 render` of an R page stops with "Missing package: rmarkdown" and the `vscode-share` story times out at `provide-compute`. apt's `r-cran-rmarkdown` (2.25, with `--no-install-recommends`) fixes it. macOS shows the same warning in its hub log (the Mac's own R supplies the package). |
| 6 | pass, noVNC half untested | `vscode-share` passes `confirm-share` and the guest joins through the pasted command (Electron `clipboard` through `app.evaluate`, `pasteInput`). Pasting through noVNC's clipboard panel needs a human at the panel; 5.4's human check keeps it. |
| 7 | pass | The scroll scans and find fallbacks ran in all three stories. The measured wheel ratio per gesture on Linux was 1.26 to 1.31 (macOS: about 1.26), and the clamp measures it per gesture. |
| 8 | pass | Table below. |
| 9 | recorded | Paced `hub-browser`: 2m47s, no step timed out. The container's `memory.current` peaked at 5.2 GiB (page cache included; about 3.8 GiB with the windows idle) and the load average at 1.4 on six CPUs. |

### Q8: story timings

| Run | `hub-vscode-clone` | `hub-browser` | `vscode-share` | Total |
|---|---|---|---|---|
| 1920x1200, `--fast`, xvfb-run | 57 s | 54 s | 57 s | 2m49s |
| 1440x900, `--fast`, xvfb-run | 1m34s | 54 s | 58 s | 3m26s |
| 1920x1200, `--fast`, `--shm-size=64m`, two stories | 1m57s | not run | 54 s | 2m51s |
| macOS, plan 1.5 | 1m03s to 3m12s for the three | | | |

`hub-vscode-clone` is the first story of each run and varies the most (52 s to 1m57s); the other two are steady at 54 to 58 s. The cause was not investigated; it does not fail anything.

## The hub watcher bug (fixed here)

**Symptom.** The first run failed at `switch-feature` of `hub-vscode-clone`: the host editor never showed the feature text. The hub flipped branches 31 s after `git switch` (macOS: about 7 s), and the 30 s decision cap is exactly that wait.

**Evidence.** With `RUST_LOG=quarto_hub=debug`, an idle hub on the journal logged about 28 "File change detected" events a second, forever, each followed by "No changes detected, skipping sync". `inotifywait` on the directory showed the project's files quiet, so the events were reads. `notify` 8 puts `IN_OPEN` in the Linux inotify mask, and `notify-debouncer-mini` 0.7 passes every event as a path with no kind. The hub's sync reads each changed file, which makes the next event, which makes the next read. The git-epochs controller restarts its 1 s quiet window on each such event, never sees quiet, and waits for the cap. macOS FSEvents reports no reads, so macOS never loops.

**Fix** (`crates/quarto-hub/src/watch.rs`, `crates/quarto-git-epochs/src/controller.rs`, the owner's instruction was "fix it with a configurable quiet window"):

- The watcher drops read events at the source. This spike first fixed the loop by surfacing an event for a path only when its modification time and length had changed (test `test_watcher_ignores_reads_of_an_unchanged_file`). That version was replaced before it landed on the push branch by the lane B fix (`fix(hub): stop the file watcher reporting reads as changes on Linux`), which switches `quarto-hub` to `notify-debouncer-full` and ignores `EventKind::Access` events. The kind filter does not let the first read of a path through, cannot miss a write that leaves the modification time and length unchanged, and keeps no per-path state. Its test is `test_watcher_ignores_reads`, which failed on Linux before the change and passes after, and on macOS. The same fix made `quarto-preview`'s `git_status::a_held_decision_is_pending_and_a_switch_is_listed_afterwards` pass on Linux CI, where it had been failing.
- `ControllerOptions` has a new `quiet_window_ms` (default `QUIET_WINDOW_MS`, 1 s), tested by `the_quiet_window_is_configurable`. Nothing in the hub sets it yet. It does not fix the loop (no window length helps against a continuous stream); it is the knob that was asked for.
- Checks: `cargo nextest run -p quarto-hub` (603 passed), `-p quarto-git-epochs` (90 passed), clippy with `-D warnings` on both crates, and the watcher tests on Linux with `cargo test` in the builder container (nextest is not installed there). The Linux `q2` was rebuilt with `build-q2.sh` (commit `b837d044`) and every run above after the first used it.

## Screenshots

![Paced hub-browser under openbox at 1920x1200: two browser windows above two terminals, with the black 30-point strip at the top.](2026-12-07-ge-demo-xvfb-spike-images/paced-hub-browser-openbox-1920x1200.png)

![hub-vscode-clone with no window manager at 1920x1200: a browser editor on the left, VS Code on the right, two terminals below.](2026-12-07-ge-demo-xvfb-spike-images/hub-vscode-clone-no-wm-1920x1200.png)

Text in both is legible at full size. I judged no window overlap and no missing title bars.

## Remaining observations

- **Dead strip.** The 30-point `MENU_BAR` in `layout.ts` leaves a black band at the top of the Xvfb screen (visible in both screenshots). Cosmetic. A fix would change the layout scale on Linux (1200/1250 against 1170/1250) and the existing unit tests assert the macOS value on every platform, so I did not make it here. If wanted, 5.3's entrypoint can start Xvfb 30 pixels shorter instead, or Gordon can decide to take `MENU_BAR` out on Linux.
- **Window manager.** Both Chromium and VS Code draw their own title bars, so a screen with no window manager looks right (`hub-vscode-clone-no-wm-1920x1200.png`); openbox adds frames and title bars to the terminal windows (`paced-hub-browser-openbox-1920x1200.png`). D18's openbox stays; placement does not depend on it.
- **`xvfb-run` and Docker's PID 1.** `xvfb-run` waits for `SIGUSR1` from Xvfb, which a shell running as PID 1 ignores: the container hung forever with no Xvfb client. Run containers with `--init` (the image's entrypoint should start Xvfb itself, as 5.3 plans).
- **Locale.** `xwininfo` prints a UTF-8 conversion failure for window titles (`LANG` is unset). It affects only diagnostics. Set `LANG=C.UTF-8` in the image (not tested).

## The image's packages and commands

Everything below ran in this spike. Versions are those of the 5.0 pre-study unless stated.

**apt packages** (`--no-install-recommends`):

- Display and window manager: `xvfb xauth openbox`.
- Shell and tools the demo calls: `zsh lsof procps git curl ca-certificates xz-utils`.
- Native build of `node-pty`: `python3 make g++`.
- R: `r-base-core r-cran-rmarkdown` (R 4.3.3, rmarkdown 2.25).
- Electron (VS Code): `libgtk-3-0t64 libnss3 libasound2t64 libxss1 libxkbfile1 libsecret-1-0 libgbm1 libxshmfence1`. They were installed together and `ldd` on the VS Code binary was clean afterwards; the smallest subset was not worked out. Playwright's `--with-deps` below installs the Chromium side, not GTK.
- Viewer (5.4): `x11vnc novnc websockify iproute2`.
- Diagnostics only (leave out of the final image if size matters): `x11-utils imagemagick xterm inotify-tools rsync`.

**Node:** `curl -fsSL https://nodejs.org/dist/v24.11.1/node-v24.11.1-linux-arm64.tar.xz | tar -xJ -C /opt && mv /opt/node-v24.11.1-linux-arm64 /opt/node`, with `/opt/node/bin` first on `PATH`.

**`uv`:** `curl -LsSf https://astral.sh/uv/install.sh | UV_INSTALL_DIR=/usr/local/bin sh` (0.13.13).

**`rv`:** `curl -fsSL https://github.com/A2-ai/rv/releases/download/v0.23.3/rv-v0.23.3-aarch64-unknown-linux-gnu.tar.gz | tar -xz -C /usr/local/bin`.

**In the sources' copy:** `npm ci` at the repository root (a full `npm ci` is needed: `npm ci -w quarto-hub-vscode` alone does not link `@quarto/quarto-sync-client`, and the demo then fails with `ERR_MODULE_NOT_FOUND`; the full install took 1m45s and the tree is 753 MB of `node_modules`), `npm run build -w quarto-hub-vscode`, then `npx playwright install --with-deps chromium` (about 700 MB; 19 s). The first demo run downloads VS Code 1.101.2 (413 MB unpacked) into `vscode-sync-experiment/.vscode-test`; the image should run that step at build time (`demo/bundle/fetch-vscode.mjs`).

**Environment:** `Q2_BINARY=/q2/q2` (or wherever the image puts it), `SHELL=/bin/zsh`, `DISPLAY=:99`, and a `--display WxH` equal to the Xvfb screen. Start order: Xvfb (`-ac` makes diagnostics easy), then openbox, then the demo. `--shm-size` need not be raised.

## Open issues

| Issue | Owner |
|---|---|
| The 30-point dead strip at the top of the screen. | 5.3 (shorter Xvfb screen) or Gordon (drop `MENU_BAR` on Linux) |
| The apt `r-cran-rmarkdown` and the Electron libraries belong in the Dockerfile; the minimal Electron subset is unknown. | 5.3 |
| Pasting through noVNC's clipboard panel into the focused window. | 5.4 (human check) |
| `hub-vscode-clone` as the first story varies from 52 s to 1m57s; not investigated. | none yet |
| A journal that lists `rmarkdown` in `rproject.toml` would remove the system-R dependency on both platforms. The journal is the demo's fixture, so this is Gordon's call. | Gordon |
| `ControllerOptions.quiet_window_ms` has no caller yet. | Gordon |

## Cleanup

The scratch container `ge-spike-52` and the committed image `ge-spike-52-img` (5 GB) are removed at the end of the session.
