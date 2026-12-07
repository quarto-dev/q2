---
title: 'Epic: a macOS bundle of the git-epochs demo and playground'
date: 2026-12-06
description: 'Ship the git-epochs demo and playground from feature/git-epochs as a downloadable macOS bundle that colleagues can check, bootstrap, and run, with a display-adaptive layout, and as an arm64 Docker image they watch and play in a browser tab.'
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
display it runs on. Some colleagues will not want to run a downloaded bundle on their own Mac, so the epic also
packages the demo as an arm64 Linux container image that runs the stories on a virtual display (Xvfb) and shows that
display in a browser tab (noVNC), with the playground usable through the tab (block 5). Block 5 was an outline until
the bundle was built; the macOS blocks went through without a hitch, with one behavior change (plan 1.5), and the
2026-12-07 review rewrote block 5 in detail with what they taught.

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
| D12 | **Push only at the end.** The next agent pushes the epic's branch when every plan has landed and Gordon approves the push (with the explicit refspec, verified by `git ls-remote`), then runs CI in the background. No step needs CI before then: the one exception D12 once allowed, an x86 check under `xvfb-run`, went away when D17 made block 5 arm64 only (revised 2026-12-07). The epic branch merges into `feature/git-epochs` as one change at the end. |
| D13 | **Block 5 (Docker and Xvfb) is planned in detail** (revised 2026-12-07; it was an outline until the bundle taught what is hard, and the review that rewrote it used those lessons). Development uses colima (below). Decisions D15 to D20 govern it. |
| D14 | **Acceptance.** All of: (1) all three stories pass with `--fast` from the unpacked bundle; (2) the same in a second macOS user account on Gordon's Mac, with no repository checkout (Homebrew and the Command Line Tools are shared with the first account); (3) the same on a reduced display, tested in that second account; (4) one paced `demo:all` run. The agent gives Gordon condensed copy-paste directions for the second account when plans 4.1 and 4.2 come up. |
| D15 | **The container's job: watch and play** (2026-12-07). One command starts a container; one browser tab shows the container's whole virtual screen as a picture, with all the demo's windows (terminals, browser editors, VS Code) laid out by the demo's own layout code. The tab carries mouse and keyboard back, so a colleague can watch the paced stories and use the playground. The windows are not tabs of the viewer's browser: they are separate Chromium and Electron windows on the virtual screen. |
| D16 | **Distribution: a `docker save` tarball** (2026-12-07). `cargo xtask build-ge-demo-image --save` writes `ge-demo-<commit>-linux-arm64.image.tar.gz` and its sha256, and the tarball is attached to the same GitHub release as the macOS bundle (D3: Gordon uploads). The Dockerfile is committed so anyone can rebuild. No registry. GitHub caps a release asset at 2 GiB, so the xtask fails early above 1.9 GiB; `--split` is the fallback. |
| D17 | **arm64 only; colima on macOS** (2026-12-07). The image is `linux/arm64`, matching D4 and the colima VM. Only colima on macOS is tested. The README names the open-source options for other hosts, Docker Engine or Podman on Linux and Docker Engine in WSL2 or Podman Desktop on Windows, and says that they are untested and that Docker Desktop is proprietary and licensed. Intel and x86_64 hosts are not supported (emulating arm64 is too slow for Electron); an x86 image, and the x86 CI run that D12 once allowed, are deferred. **Revised by [plan 6.3](2026-12-06-ge-demo-bundle-wishlist/6.3-x86-image-on-windows.md) (2026-12-07): the image is arm64 and x86_64.** A native `linux/amd64` build exists (`--arch x64`), built and tested on an x86_64 Windows machine through WSL2 with Docker Engine; colima on macOS remains the arm64 test. Emulation stays unsupported in both directions, and the x86 CI run stays deferred. |
| D18 | **A window manager, and a localhost-only viewer** (2026-12-07). The image runs openbox on the virtual screen, so the playground has title bars, focus, and movable windows. The noVNC port is published only as `-p 127.0.0.1:6080:6080` and x11vnc listens on loopback inside the container, with no password; the desktop has a shell, so the port must never be published on another interface. A remote or shared host would need a password and TLS, which is outside this epic. |
| D19 | **Block 5 may fix small Linux-only problems** (2026-12-07). Plans 5.2, 5.3 and 5.4 may fix a problem the Linux runs expose when the fix is Linux-only, behind a `process.platform` check or a pure helper that takes the platform, about 30 changed lines or fewer in one source file plus its test, with the failing test written first and no change to macOS behavior. Anything larger, and any change to the Rust workspace or hub-client, is recorded and brought to Gordon before work continues. Plan 1.5 is the precedent for why: a second environment found a bug in all three stories. |
| D20 | **Block 5 acceptance.** All of: (G1) all three stories pass `--fast` in the container; (G2) the same from an image freshly loaded from the saved tarball (the image removed and the builder cache pruned first); (G3) one paced run watched through the noVNC tab in Gordon's own browser and judged legible; (G4) the playground starts and accepts input in a terminal, a browser editor, and VS Code. G1 and G2 are the agent's; G3 and G4 are Gordon's. |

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

## Block 5: the Docker image

For colleagues who would rather run a container than a downloaded bundle (D15). The audience is on Apple Silicon Macs,
so an arm64 Linux image matches them (D17), and Gordon's colima VM (aarch64, Virtualization.Framework) builds and runs
it natively. The VM is configured for 2 CPUs and 2 GiB, which cannot build this workspace: resize it, for example
`colima stop && colima start --cpu 6 --memory 12 --disk 80`, before plans 5.0 and 5.1.

```text
host (macOS, colima)                     container ge-demo:<commit> (ubuntu 24.04, arm64, user demo)
  docker run --rm --init --shm-size=2g     tini (PID 1)
    -p 127.0.0.1:6080:6080 ...             entrypoint.sh
                                             Xvfb :99  ($DISPLAY_SIZE, default chosen in plan 5.4)
  browser tab                                openbox
    http://127.0.0.1:6080/vnc.html  <------  websockify + noVNC (0.0.0.0:6080 in the container)
                                             x11vnc (loopback only, no password)
                                             node demo launcher  --display $DISPLAY_SIZE
                                               VS Code (Electron), chromium windows, terminals
                                             /opt/ge-demo/repo, bin/q2, browsers/, cache/, state/
```

How the work divides. Plan 5.0 is a report-only pre-study: in scratch containers, with no `q2`, it answers the questions
that reading cannot settle (apt versions, noVNC's URL parameters and viewer detection, VS Code and Chromium on arm64 under
Xvfb, `node-pty`, `rv sync`, the clipboard, screen-size legibility) and leaves a candidate package list. Plan 5.1 builds the Linux `q2` (release, with the editor embed) in a builder container, because
the stories start `q2 preview --git track` hubs and the macOS binary cannot run there. Plan 5.2 is the spike: it runs
the stories under Xvfb in a scratch container with that binary, starting from 5.0's note, fixes small Linux-only problems (D19), and records the
exact package list. Plan 5.3 turns the list into the Dockerfile and entrypoint and adds `cargo xtask
build-ge-demo-image`, which reuses the bundle's staging so the image and the bundle hold the same pruned tree. Plan 5.4
adds the viewer (x11vnc and noVNC), the wait for a viewer before a paced run, the playground, and the default screen
size. Plan 5.5 writes the tarball, checksum, notes and README section, and runs the acceptance gate (D20).

What the macOS blocks taught that block 5 uses:

- **A second environment finds latent bugs.** Plan 1.5: all three stories failed on a second account, from a wheel
  gesture that scrolled 1.26 panes on macOS Chromium. Linux Chromium and Electron are a third environment, so D19 allows
  small fixes in block 5 instead of treating the spike as report-only.
- **Everything baked in removes the first-run network.** The bundle's first run downloads about 706 MB and the VS Code
  download ignores `HTTPS_PROXY` (plan 1.4). The image bakes the packages, browsers and VS Code in at build time, so the
  only run-time network is the iroh relays that `--share` stories contact.
- **Same-root reruns were flaky** (plan 1.4), so containers run with `--rm` and fresh state; only logs leave, through an
  optional `/out` mount.
- **The staging code must be shared.** The bundle's build hardcodes darwin (the name, the `node-pty` darwin prebuild
  check). Plan 5.3 refactors it by target so the image cannot drift from the bundle.
- **Linux-specific facts found by reading** (plan 5.2 checks each): `node-pty` has no Linux prebuilds and compiles from
  source; the journal wants R 4.3 and a source-only CRAN URL, so `rv sync` may compile packages; `screenFrame` reads the
  display through `osascript` (the entrypoint passes `--display` instead); VS Code windows are placed through
  `BrowserWindow.setBounds` and browser windows through CDP `Browser.setWindowBounds`.
- **Mac keyboards.** A Command key press arrives as the Super key in a Linux desktop; the colleague must use Control.
  The viewer page and the README say so.

The existing manual workflow `.github/workflows/vscode-extension-e2e.yml` already runs the extension flows under
`xvfb-run` on x86 `ubuntu-latest`. It does not run the demo stories and it is x86, so it is not evidence for the arm64
image; an x86 image or CI run is deferred (D17).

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
- **Image size against the release limit (block 5).** The image holds R, Chromium, VS Code and a Python environment. A
  gzipped `docker save` could approach GitHub's 2 GiB limit per release asset; plan 5.3 records the size, and plan 5.5
  fails early above 1.9 GiB, with `--split` as the fallback.
- **Software rendering and timing (block 5).** The container has no GPU, so VS Code and Chromium render in software.
  Paced timeouts were calibrated on macOS; plan 5.2 measures one paced run and records any step that times out.
- **R packages on Linux (block 5).** The journal's source-only CRAN URL may make `rv sync` compile packages. That cost
  belongs to image build time, never run time; plan 5.2 measures it.
- **A localhost-only viewer is a security boundary (block 5).** The desktop has a shell. The README's run command
  binds the port to `127.0.0.1` (D18), and a remote host would need a password and TLS.
- **Untested runtimes (block 5).** Only colima on macOS (arm64) and Docker Engine in WSL2 (x86_64, plan 6.3) are
  tested (D17); the README's list for Linux and the other Windows runtimes is a recommendation.

## Human-only steps

- Create the second macOS user account on this Mac, run the condensed directions there, and reduce its display for the small-display run (plans 4.1 and 4.2).
- Create the release on GitHub, upload the assets, and name the tag (plan 2.3 writes the commands; plan 4.3 lists the
  owner steps).
- Approve the push of the epic's branch at the end (the agent pushes and runs CI in the background, D12).
- Resize the colima VM before plans 5.0 and 5.1: `colima stop && colima start --cpu 6 --memory 12 --disk 80`.
- Block 5 acceptance (D20): watch one paced run through the noVNC tab, use the playground, choose the default screen
  size (plans 5.4 and 5.5), and upload the image tarball to the release (plan 5.5 prints the commands).

## Out of scope

- A `.app` wrapper, signing and notarization, Intel Macs, and Windows. Linux is in scope only as the container's guest
  (block 5).
- An x86 CI run (deferred: D17; the x86_64 image itself is plan 6.3's, a native build), publishing the image (the registry route exists as printed commands, `ghcr.io/quarto-dev/git-epochs-demo`, and the push is the owner's), and a viewer password or TLS (D16, D17, D18).
- Changes to what git epochs does. The demo's stories and the product behavior stay as on `feature/git-epochs`.
- An offline fallback for first-run downloads (D11).
