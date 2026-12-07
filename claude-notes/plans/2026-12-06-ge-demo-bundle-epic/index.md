---
title: 'Epic: a macOS bundle of the git-epochs demo and playground: plans'
date: 2026-12-06
description: 'The individual plans of the git-epochs demo bundle epic, by block, with their dependencies.'
status: draft
---

The plans of the [git-epochs demo bundle epic](../2026-12-06-ge-demo-bundle.md). The epic holds the decisions (D1 to D14)
and the architecture; each plan below holds its own checklist (tests first), scope, details, and acceptance. Every
dependency is a whole completed plan.

Status vocabulary (each plan's `status` front matter): `draft` (not started), `in-progress`, `done`. Plan 4.3 sets
them when it reconciles the epic; block 5 stays `draft`.

Hot files. Plans 1.1, 1.2, 1.3 and 3.3 all edit `vscode-sync-experiment/demo/src/demo.ts`, and 1.1 and 1.3 also edit
`demo/README.md`. Of these only 1.2 after 1.1 is a dependency; the others are ordered by `/epic-lanes chains`
(suggested order: 1.3, 1.1, 1.2, then 3.3, whose edit is a single call to `resetRunState`). Plans 2.1, 2.2 and 2.3 all
edit `crates/xtask/src/build_ge_demo_bundle.rs`, and their dependencies order them. Plans 3.1, 3.2 and 3.3 all edit
`vscode-sync-experiment/demo/bundle/run-demo.sh` and its test harness, and again their dependencies order them. Plans 4.1
and 4.2 both edit the acceptance note, and their dependency orders them. Plan 2.1 creates the stub script and README
that blocks 3 and 4 replace, and plan 2.2 creates `demo/bundle/fetch-vscode.mjs`, which plan 3.2 runs.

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

## Block 5: stretch, Docker and Xvfb (outlines)

| Plan | Title | Depends on |
|---|---|---|
| [5.1](05.1-xvfb-spike.md) | Xvfb spike | [4.3](04.3-closeout.md). |
| [5.2](05.2-linux-image.md) | Linux image | [5.1](05.1-xvfb-spike.md). |
| [5.3](05.3-novnc-view.md) | noVNC view | [5.2](05.2-linux-image.md). |
| [5.4](05.4-docker-docs.md) | Docker documentation and release note | [5.3](05.3-novnc-view.md). |
