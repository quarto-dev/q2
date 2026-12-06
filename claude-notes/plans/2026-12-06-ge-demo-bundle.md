---
title: 'Epic: a macOS bundle of the git-epochs demo and playground'
date: 2026-12-06
description: 'Ship the git-epochs demo and playground from feature/git-epochs as a downloadable macOS bundle that colleagues can check, bootstrap, and run, with a display-adaptive layout, and outline a Docker and Xvfb stretch.'
status: draft
---

Plans: [index](2026-12-06-ge-demo-bundle-epic/index.md). Context: the demo is described in
[GE-19](git-epochs/ge-19-demo.md) and `vscode-sync-experiment/demo/README.md`; the branch it belongs to is described in
the [git epochs epic](2026-11-18-git-epochs-epic.md).

## Overview

Colleagues want to watch and try the git-epochs demo and playground. Today only Gordon can run them: the demo needs a
source checkout, a nightly Rust build with a WASM leg, Node 24, R, rv, uv, Playwright chromium and VS Code 1.101.2, and
it places windows for a 1920 by 1250 screen. This epic produces a macOS bundle that a colleague unpacks and starts with
one script. The script checks the machine, offers to install what is missing (asking first), and runs the three stories
(`hub-vscode-clone`, `hub-browser`, `vscode-share`) and the playground. The epic also makes the demo adapt to the
display it runs on, and it outlines a Docker and Xvfb stretch that is detailed only after the bundle teaches us what is
hard.

The bundle carries the tip of `feature/git-epochs` (`d04779997` when this epic was written; it is pushed, and the
branch is unmerged). The older tag `git-epochs-demo-2026-11-25` is not used: Gordon asked to distribute the latest
version of the demo and the functionality.

## Decisions

Settled with Gordon on 2026-12-06. Plans cite these labels.

| Label | Decision |
|---|---|
| D1 | **Script launch.** A colleague runs `./run-demo.sh [--fast] [--headless] [--presets ...] ...`. There is no `.app` wrapper; one can be added later. |
| D2 | **Bootstrap asks first, and there is a check-only mode.** `./run-demo.sh --check` changes nothing and reports what is present and what is missing, with the fix command. `./run-demo.sh --bootstrap` installs missing prerequisites and asks before each one. The script is bash, because Node may not be installed when it first runs. When stdin is not a terminal it never installs and falls back to `--check`; a `--yes` flag skips the prompts. |
| D3 | **Delivery.** A GitHub release asset (a pre-release or draft on `quarto-dev/q2`), with a sha256 only, for the sake of development (revised 2026-12-06; the repository's CI signing key is not used). The release notes carry optional directions for signing with a separate demo key. The bundle is not signed or notarized, so the README documents the quarantine workaround. Gordon creates the release (a push-class action). |
| D4 | **Targets.** Apple Silicon only, at the tip of `feature/git-epochs`. The manifest records the commit. A new tag is named when the release is cut, not now. |
| D5 | **Release-profile `q2`.** The bundle carries `target/release/q2` (the debug build is 260 MB). The demo already honors `Q2_BINARY`. |
| D6 | **A pruned source tree, installed on first run.** The bundle holds the demo, the extension `dist`, the `ts-packages` it imports, and the journal fixture. The bootstrap runs `npm ci` for that subset and fetches chromium and VS Code. |
| D7 | **Homebrew is assumed.** The bootstrap uses `brew` for Node 24, `uv` and R, and the rv install script. If `brew` is missing, it stops with instructions and does not install Homebrew. |
| D8 | **All state under the unpacked directory.** The VS Code cache (`.vscode-test`), the chromium install (`PLAYWRIGHT_BROWSERS_PATH`), `node_modules`, the package caches (`cache/`), the per-story run directories (`state/`), and any rv library or Python environment live inside the bundle directory. Deleting the directory removes them. Scratch runs stay under `/tmp/ge19-demo-*`. |
| D9 | **The bundle is built locally by `cargo xtask build-ge-demo-bundle`**, run by Gordon on his Mac. It stages the tree and writes the tarball, a sha256 and a manifest. No CI is involved. |
| D10 | **The demo adapts to the display.** Window rectangles keep today's proportions (two equal columns, editor and terminal split 3:1) and scale with the display. The floor is 1440 by 900 of the full display (a 13-inch MacBook's scaled size), not of the visible frame, which the menu bar and Dock make shorter. Below it the demo warns and still scales the same way. Above any size it just scales up. A `--display WxH` option simulates a display size. |
| D11 | **The network spike is report-only.** It records what the stories contact and download, and the result is documented. A fallback for a hard dependency is a separate item, outside this epic. |
| D12 | **Push only at the end.** The next agent pushes the epic's branch when every plan has landed and Gordon approves the push (with the explicit refspec, verified by `git ls-remote`), then runs CI in the background. The one exception is a block 5 step that needs CI (for an x86 check under `xvfb-run`). The epic branch merges into `feature/git-epochs` as one change at the end. |
| D13 | **Block 5 (Docker and Xvfb) is an outline.** Titles and one-line goals only. Details are written after the bundle teaches what is hard. Development uses colima (below). |
| D14 | **Acceptance.** All of: (1) all three stories pass with `--fast` from the unpacked bundle; (2) the same in a second macOS user account on Gordon's Mac, with no repository checkout (Homebrew and the Command Line Tools are shared with the first account); (3) the same on a reduced display, tested in that second account; (4) one paced `demo:all` run. The agent gives Gordon condensed copy-paste directions for the second account when plans 4.1 and 4.2 come up. |

## What the demo needs (facts, verified by reading)

- `demo.ts` resolves the binary as `process.env.Q2_BINARY ?? <repoRoot>/target/debug/q2` (`Q2_BINARY`) and prepends its
  directory to the terminals' `PATH`. Its preflight (`Demo.which`, `missingToolAdvice` in `demo/src/setup.ts`) checks R,
  rv, uv and that the binary file exists; the advice for a missing binary says "q2 is missing from PATH", which is
  misleading (plan 1.3).
- VS Code is resolved by `launchVscode` in `vscode-sync-experiment/e2e/helpers/launch.ts` through
  `downloadAndUnzipVSCode({ version: VSCODE_VERSION, cachePath: <extensionRoot>/.vscode-test })`. The version is 1.101.2
  unless `QUARTO_HUB_E2E_VSCODE_VERSION` is set.
- Window placement: `screenFrame(index)` in `demo.ts` reads the visible frame through `osascript` and falls back to a
  hard-coded 1920 by 1250 rectangle; `computeLayout(frame, opts)` in `demo/src/layout.ts` splits it; headless browser
  contexts use a fixed 960 by 938 viewport, and headed Chromium starts at `--window-size=960,600`. The terminal page
  fixes the xterm font at 14 px and the strip at 12 px.
- Ports are never hard-coded: `Demo.freePort()` and `listen(0)` choose them, and teardown finds processes by those
  ports with `lsof`. The `--share` hub command (`demo.ts`, `hubArgs`) passes no `--port`.
- The demo runs from TypeScript source through `tsx` with the `source` export condition (`demo/launch.mjs`), so it needs
  `node_modules`, including the native `node-pty` prebuild for the platform.
- The playground is the same launcher without `--play`; it needs a hub and browsers, and VS Code only in the presets
  that use it.

## Architecture of the bundle

```text
ge-demo-<commit>/
  run-demo.sh                 the check, bootstrap, and launch script (bash)
  MANIFEST.json               commit, build time, versions, file hashes
  README.md                   for colleagues
  bin/q2                      release build with the editor embed
  repo/                       the pruned source tree: package.json and lockfile subset,
                              vscode-sync-experiment (demo, extension dist, e2e helpers),
                              ts-packages the demo imports
  (created on first run)
  repo/node_modules/  repo/vscode-sync-experiment/.vscode-test/  browsers/
  cache/ (uv and rv package caches)  state/<preset>/ (rv library, venv, logs)  state/.lock
```

`cargo xtask build-ge-demo-bundle` produces `ge-demo-<commit>-darwin-arm64.tar.gz`, and its `.sha256`. It signs with minisign
only when given a demo key.

## Stretch: block 5, Docker and Xvfb

Outline only (D13). The audience is colleagues on Apple Silicon Macs, so an arm64 Linux image matches them. Gordon's
colima VM (aarch64, Virtualization.Framework) can build and run it, and no real Linux machine is needed, but the VM is
configured for 2 CPUs and 2 GiB, which is too small for a nightly Rust build with the WASM leg: resize it (for example
`colima stop && colima start --cpu 6 --memory 12`) before block 5. Electron under Xvfb in a container usually needs
`--no-sandbox` and a larger `--shm-size`. Colima cannot prove x86_64 behavior. The existing manual workflow
`.github/workflows/vscode-extension-e2e.yml` already runs the extension flows under `xvfb-run` on `ubuntu-latest` and
could cover that through a `workflow_dispatch` run (the one allowed use of CI before the final push, D12).

## Risks

- **Force-push.** The branch was force-pushed once (2026-11-30). The manifest records the commit so a bundle stays
  traceable if the branch moves.
- **Timing.** Paced runs were recorded against debug builds; the release build may change timings slightly (D5).
- **First-run network.** R packages, Python packages, chromium, and the VS Code download all need the network on a first
  run, and `--share` may contact iroh relay servers; plan 1.4 measures this.
- **Small displays.** A half-width VS Code window at 1440 points is narrow; plan 1.2 tunes zoom and font sizes by looking
  at real windows.
- **Gatekeeper.** An unsigned bundle downloaded with a browser is quarantined; the README documents `xattr -dr
  com.apple.quarantine <dir>`.

## Human-only steps

- Create the second macOS user account on this Mac, run the condensed directions there, and reduce its display for the small-display run (plans 4.1 and 4.2).
- Create the release on GitHub, upload the assets, and name the tag (plan 2.3 writes the commands; plan 4.3 lists the
  owner steps).
- Approve the push of the epic's branch at the end (the agent pushes and runs CI in the background, D12).
- Resize the colima VM before block 5.

## Out of scope

- A `.app` wrapper, signing and notarization, Intel Macs, Windows, and Linux outside block 5.
- Changes to what git epochs does. The demo's stories and the product behavior stay as on `feature/git-epochs`.
- An offline fallback for first-run downloads (D11).
