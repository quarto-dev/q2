---
title: 'Epic: a macOS bundle of the git-epochs demo and playground: plans'
date: 2026-12-06
description: 'The individual plans of the git-epochs demo bundle epic, by block, with their dependencies.'
status: draft
---

The plans of the [git-epochs demo bundle epic](../2026-12-06-ge-demo-bundle.md). The epic holds the decisions (D1 to D20)
and the architecture; each plan below holds its own checklist (tests first), scope, details, and acceptance. Every
dependency is a whole completed plan.

Status vocabulary (each plan's `status` front matter): `draft` (not started), `in-progress`, `done`. Plan 4.3 sets
them when it reconciles blocks 1 to 4; plan 5.5 reconciled block 5, and plans 5.0 to 5.5 are `done`.

Hot files. Plans 1.1, 1.2, 1.3 and 3.3 all edit `vscode-sync-experiment/demo/src/demo.ts`, and 1.1 and 1.3 also edit
`demo/README.md`. Of these only 1.2 after 1.1 is a dependency; the others are ordered by `/epic-lanes chains`
(suggested order: 1.3, 1.1, 1.2, then 3.3, whose edit is a single call to `resetRunState`). Plans 2.1, 2.2 and 2.3 all
edit `crates/xtask/src/build_ge_demo_bundle.rs`, and their dependencies order them. Plans 3.1, 3.2 and 3.3 all edit
`vscode-sync-experiment/demo/bundle/run-demo.sh` and its test harness, and again their dependencies order them. Plans 4.1
and 4.2 both edit the acceptance note, and their dependency orders them. Plan 2.1 creates the stub script and README
that blocks 3 and 4 replace, and plan 2.2 creates `demo/bundle/fetch-vscode.mjs`, which plan 3.2 runs.

Block 5 hot files. Plan 5.0 edits only its research note. Plan 5.2 edits `demo/src/demo.ts` (and `layout.ts`, `terminal-server.ts`, `e2e/helpers/launch.ts`) for
small Linux-only fixes (D19), so `epic.toml` puts it last in the `demo-ts` chain; plans 5.3 and 5.4 may make small
fixes in `demo.ts` too, and their dependencies order them after 5.2. Plans 5.3 and 5.5 both edit
`crates/xtask/src/build_ge_demo_image.rs`, and plans 5.3 and 5.4 both edit `demo/image/entrypoint.sh`, its test
harness and the Dockerfile; dependencies order each pair. Plan 5.5 edits the bundle README that plan 4.3 writes, so it
depends on 4.3, and it adds to the acceptance note, the epic document and this index, which 4.3 reconciles. Plan 5.3
refactors the staging in `build_ge_demo_bundle.rs` (plans 2.1 to 2.3 are done) and must leave the macOS bundle's output
unchanged.

## Block 1: the demo adapts to the display

| Plan | Title | Depends on |
|---|---|---|
| [1.1](01.1-layout-scales-with-display.md) | The layout scales with the display | nothing. |
| [1.2](01.2-content-adapts-to-small-windows.md) | Content adapts to small windows | [1.1](01.1-layout-scales-with-display.md). |
| [1.3](01.3-q2-binary-preflight.md) | The q2 preflight names the real problem | nothing. |
| [1.4](01.4-network-dependency-spike.md) | Network dependency spike | nothing. |
| [1.5](01.5-browser-editor-scroll.md) | Browser editors find the row on a second account | [1.2](01.2-content-adapts-to-small-windows.md), [4.2](04.2-small-display-run.md). |

## Block 2: the bundle build

| Plan | Title | Depends on |
|---|---|---|
| [2.1](02.1-bundle-thin-slice.md) | The bundle, thin slice | nothing. |
| [2.2](02.2-pruned-install.md) | A pruned tree that installs | [2.1](02.1-bundle-thin-slice.md). |
| [2.3](02.3-checksum-signature-release-notes.md) | Checksum and release notes | [2.1](02.1-bundle-thin-slice.md). |

## Block 3: run-demo.sh

| Plan | Title | Depends on |
|---|---|---|
| [3.1](03.1-check-mode.md) | run-demo.sh --check | [1.1](01.1-layout-scales-with-display.md), [2.1](02.1-bundle-thin-slice.md). |
| [3.2](03.2-bootstrap.md) | run-demo.sh --bootstrap | [2.2](02.2-pruned-install.md), [3.1](03.1-check-mode.md). |
| [3.3](03.3-launcher.md) | run-demo.sh runs the stories and the playground | [1.3](01.3-q2-binary-preflight.md), [3.2](03.2-bootstrap.md). |

## Block 4: verification and handoff

| Plan | Title | Depends on |
|---|---|---|
| [4.1](04.1-clean-account-run.md) | Run the bundle on a second macOS account | [2.3](02.3-checksum-signature-release-notes.md), [3.3](03.3-launcher.md). |
| [4.2](04.2-small-display-run.md) | Run on a reduced display | [1.2](01.2-content-adapts-to-small-windows.md), [4.1](04.1-clean-account-run.md). |
| [4.3](04.3-closeout.md) | Colleague README, paced run, and closeout | [1.4](01.4-network-dependency-spike.md), [4.2](04.2-small-display-run.md). |

## Block 5: the Docker image

Built and accepted except for two owner steps. An arm64 image `ge-demo:<commit>` builds with `cargo xtask build-ge-demo-image --save`, saves to a 1.29 GiB tarball with a checksum and release notes, and passes all three stories from a freshly loaded image (G1 and G2). Gordon still runs G3 and G4 (a paced run and the playground in his browser) and the uploads, and pushes the registry image `ghcr.io/quarto-dev/git-epochs-demo` himself; the xtask prints those commands. An x86 image stays deferred (D17).

| Plan | Title | Depends on |
|---|---|---|
| [5.0](05.0-docker-prestudy.md) | Docker pre-study | nothing. |
| [5.1](05.1-linux-q2-build.md) | Linux q2 build | nothing. |
| [5.2](05.2-xvfb-spike.md) | Xvfb spike | [5.0](05.0-docker-prestudy.md), [5.1](05.1-linux-q2-build.md). |
| [5.3](05.3-linux-image.md) | Linux image | [5.2](05.2-xvfb-spike.md). |
| [5.4](05.4-novnc-view.md) | noVNC view | [5.3](05.3-linux-image.md). |
| [5.5](05.5-image-tarball-docs.md) | Image tarball, documentation, and acceptance | [4.3](04.3-closeout.md), [5.4](05.4-novnc-view.md). |

Block 5 starts as soon as the colima VM is resized, without waiting for plan 4.3 (the Docker work needs the finished
demo code, which plan 1.5 delivered, not 4.3's README). Only plan 5.5 waits for 4.3, because both write the bundle
README. Plans 5.0 and 5.1 start together: 5.0 answers, in scratch containers, the questions that need no `q2` (apt
versions, noVNC, VS Code and Chromium on arm64 under Xvfb, `node-pty`, `rv sync`), and 5.1 starts the slow Linux build. The
spike (5.2) needs both, the note and the binary, because the stories start real hubs. After 5.2 the chain is linear.
