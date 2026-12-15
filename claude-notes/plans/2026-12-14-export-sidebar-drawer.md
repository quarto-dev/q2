---
title: 'Export the responsive sidebar drawer for embed hosts'
date: 2026-12-14
description: 'Implements GitHub issue 1577 by exporting the sidebar drawer and hook, naming the hook result, and giving the generic drawer styles a component-owned home.'
status: done
braid:
  strand: bd-2cs9yl1v
---

## Overview

GitHub issue [#1577](https://github.com/quarto-dev/q2/issues/1577) identifies the remaining private imports needed by a host that composes its own editor through `hub-client/src/embed/index.ts`: `SidebarDrawer` and `useSidebarDrawer()`. The hook result also needs a public name because it is the component's `drawer` prop.

The change is additive. Export the two APIs and a `SidebarDrawerController` type, move the generic drawer/scrim rules into a stylesheet imported by `SidebarDrawer`, and document the small amount of layout the host still owns. Do not add a wrapper component or change the existing `ProjectEditor` DOM: neither can remove the need for an ancestor container, and both would add compatibility risk without improving the public contract.

The unrelated untracked file `claude-notes/plans/2026-12-12-preview-share-session-lifecycle.md` must remain untouched.

## Current contracts and design decisions

- `useSidebarDrawer(containerRef?)` measures the referenced element with `ResizeObserver` and switches at 900px. Without a ref it uses the viewport media query. Preserve both forms and all state, Escape, Tab-trap, `inert`, and focus-return behavior.
- `SidebarDrawer` currently accepts `ReturnType<typeof useSidebarDrawer>` and renders the drawer plus scrim. Replace that inline type with the named controller type; keep the component's runtime props and markup unchanged.
- The generic `.sidebar-drawer`, `.hidden`, `.open`, and `.drawer-scrim` rules move from `components/Editor.css` to `components/SidebarDrawer.css`, imported by `SidebarDrawer.tsx`. Keep their selectors, named `project-editor` container query, tokens, transitions, and breakpoint unchanged.
- The `.sidebar-drawer .project-column` override and the `.editor-columns`, `.project-column`, and `.document-column` rules stay in `Editor.css`. They describe ProjectEditor's shell and children, not the generic drawer primitive.
- A standalone host still supplies the layout contract: put `.qh-scope` and `container: project-editor / inline-size` on the same border/padding-free element passed to the hook, give the drawer and scrim a positioned ancestor, and style its own sidebar/document columns. Document this beside the public exports with a minimal composition example. A container on the drawer itself cannot satisfy queries targeting that same drawer.
- Existing private imports continue to work. No new package, wrapper, renamed container, Connect change, WASM change, or preview embed rebuild is in scope.

## Work checklist

### Phase 0: tracking and baseline

- [x] When implementation begins, file a P2 feature strand referencing GitHub #1577 and relating it to the completed embed epic bd-h1dewfsa, add the strand id to this plan's front matter, set the plan `status: in-progress`, and point `claude-notes/plans/CURRENT.md` at this plan.
- [x] Mark the new strand `in_progress`; link the issue and plan in its description or a comment.
- [x] Run `npm install` from the repository root and confirm the existing focused tests pass before editing: `npm test -w hub-client -- src/hooks/useSidebarDrawer.test.tsx src/embed/ProjectEditor.test.tsx src/embed/styleIsolation.test.ts`. Baseline: 3 files, 18 tests passed.

### Phase 1: failing public API and style-ownership tests

- [x] Add `hub-client/src/embed/SidebarDrawer.test-d.ts`, following `ProjectDocument.test-d.ts`. Import `SidebarDrawer` and `useSidebarDrawer` as values and `SidebarDrawerController` with `import type`, all only from `./index`; assert that the hook result and `ComponentProps<typeof SidebarDrawer>['drawer']` are mutually assignable to the named controller type.
- [x] Run `npm run typecheck -w hub-client` and record the expected failure: the three public exports do not yet exist. Observed TS2305 for all three exports.
- [x] Parameterize the existing stylesheet walker in `hub-client/src/embed/styleIsolation.test.ts` to accept an entry file, retaining the embed-entry behavior for its current tests. Add a walk rooted at `components/SidebarDrawer.tsx` and require the generic closed/static, hidden, open/off-canvas, and scrim rules to be reachable from the component itself. This is the ownership guard: the shared `embed-host.tsx` bundle still imports `ProjectEditor` and `Editor.css` for other modes, so its browser fixture cannot prove stylesheet ownership.
- [x] Run that test on the unmodified component and record the expected failure: `SidebarDrawer.tsx` currently imports no stylesheet. Observed `expected [] to include .../SidebarDrawer.css`.
- [x] Add a standalone `mode=drawer` host to `hub-client/src/embed-host.tsx` that imports the drawer APIs through `./embed`, renders neither `ProjectEditor` nor `ProjectProvider`, and starts in a 600px-wide box on a wide viewport. Branch before the existing `indexDocId`/`ProjectProvider` render gate, and remove the host style probes for drawer mode as well as for connected modes so they do not pollute layout measurements. Use a native toggle wired to the public controller, the documented named container on the measured element, and a positioned drawer/scrim ancestor. Keep the existing no-query style-isolation page unchanged.
- [x] Add one combined drawer scenario to `hub-client/e2e/embed-host-drawer.harness.spec.ts`. Through `/embed-host.html?mode=drawer`, assert that the closed drawer is off-canvas and inert; opening shows the drawer and a scrim bounded by the host's positioned wrapper and moves focus inside; and Escape closes and restores toggle focus. With the drawer closed, resize the measured host 600→1000→600px and assert static/drawer modes and no horizontal overflow; do not let the hook's intentionally persistent `open` state make the expectation ambiguous. Keep the existing hook and full-editor tests for unique ids, nested dialogs, Tab trapping, and other drawer behavior rather than duplicating them. Write this spec during the red phase but defer its expensive build-and-browser run until after implementation; the API and component-rooted stylesheet tests provide the independent red checks.

### Phase 2: implementation

- [x] In `hub-client/src/hooks/useSidebarDrawer.ts`, declare an independent `SidebarDrawerController` shape with the existing ids, booleans, actions, refs, and keyboard handler; annotate `useSidebarDrawer(...): SidebarDrawerController`. Do not define the alias as `ReturnType<typeof useSidebarDrawer>` while annotating that hook with the alias, which would make the types circular. Update its stylesheet-location documentation without changing behavior.
- [x] In `hub-client/src/components/SidebarDrawer.tsx`, import `SidebarDrawerController` as a type and use it for the `drawer` prop. Do not introduce a second public props type unless a concrete consumer needs it.
- [x] Add `SidebarDrawer.css` and move only the generic drawer/scrim rules into it from `Editor.css`, preserving selector text, specificity, and relative order verbatim; import it from `SidebarDrawer.tsx`, which `ProjectEditor` already imports before `Editor.css`. Leave ProjectEditor-specific column and document rules in place and preserve the existing production DOM and computed styles.
- [x] Export `SidebarDrawer` and `useSidebarDrawer` beside `SplitFrame` under “Layout pieces with no tie to the project” in `hub-client/src/embed/index.ts`, and export `SidebarDrawerController` explicitly with `export type`.
- [x] Add the concise host-composition contract and example beside those exports: measured element equals named inline-size container, no horizontal padding or border there, positioned drawer/scrim ancestor, `.qh-scope`, and host-owned column/document layout.
- [x] Run the new type, style-isolation, and browser tests and confirm they now pass. Run the existing full-editor drawer tests to catch a CSS move that changes specificity, ordering, or static/off-canvas layout. The final responsive browser run passed all 12 selected scenarios.

### Phase 3: verification and delivery

- [x] Run the focused checks (typecheck clean; 3 test files / 19 tests passed; both lints clean):

  ```sh
  npm run typecheck -w hub-client
  npm test -w hub-client -- src/hooks/useSidebarDrawer.test.tsx src/embed/ProjectEditor.test.tsx src/embed/styleIsolation.test.ts
  npm run lint:embed-contracts -w hub-client
  npm run lint:css -w hub-client
  ```

- [x] Build the production test client once and exercise the full public embed host against a real hub in Chromium, targeting the existing complete-composition contract rather than unrelated tests. The selected test passed:

  ```sh
  npm run test:e2e -w hub-client -- e2e/embed-host.spec.ts --grep "self-connecting embed host supports" --project=chromium --workers=1
  ```

- [x] Reuse that command's `VITE_E2E=1` build for the responsive/host contracts instead of rebuilding through `test:harness`. The grep retains the new standalone scenario, the existing full-editor drawer tests, the narrow-container regression, and all three no-query style-isolation tests. The final run passed all 12 selected tests:

  ```sh
  npm exec --workspace=hub-client -- playwright test --config playwright.harness.config.ts --project=chromium --workers=1 e2e/embed-host-drawer.harness.spec.ts e2e/embed-host-style.harness.spec.ts e2e/project-composition-container.harness.spec.ts e2e/viewport-matrix.harness.spec.ts --grep "drawer|ProjectEditor responds|embed "
  ```

- [x] Inspect the actual narrow standalone host and the full-editor host in Chromium, including screenshots at static and drawer widths, and record the invocations, inspected output, and observed drawer/focus behavior in this plan. Do not claim completion from unit tests alone.
  - Served the same production bundle with `VITE_HUB_SERVER=http://localhost:3031 npm run preview -w hub-client -- --port 5174`, then ran `npm exec -- tsx "$PA_SCRATCH_DIR/drawer-visual/visual.ts"`; the script started a real hub and completed all browser assertions.
  - Inspected `standalone-{600-closed,600-open,1000-static}.png` and `full-{1280-static,800-closed,800-open}.png` in that scratch directory. The standalone drawer was absent off-canvas when closed, overlayed a wrapper-bounded scrim when open, and became a static sidebar column at 1000px. The connected full editor retained its static layout at 1280px and drawer/scrim layout at 800px.
  - Opening moved focus to the standalone drawer action and into the full editor drawer; Escape closed both and restored focus to their toggles. The scripted checks and screenshots were inspected directly.
- [x] Run the required hub-client completion gates: `npm run test:ci -w hub-client`, `npm run build:all -w hub-client`, and `npm run build -w component-playground`. All passed; the final WASM leg reported 48 files / 517 tests, and both production builds completed.
- [x] Run `cargo xtask lint` and `cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-14-export-sidebar-drawer.md`; if the partial-listing issue appears, render the full `claude-notes` site strictly instead. No Rust tests or snapshot changes are expected for this TypeScript/CSS-only work. Lint passed for 1,891 files; the strict render completed without requiring the full-site fallback.
- [x] Read `claude-notes/instructions/review.md` and complete the pre-commit checklist. Commit the implementation with a short single-line message, then make the required second commit adding a succinct `hub-client/changelog.md` entry under 2026-12-14 with the first commit's hash. Mention any snapshot changes explicitly; none are anticipated.
- [ ] Set this plan's `status: done`, close the strand with the verification summary, and prepare a brief Tidyverse-style PR description linking `Fixes #1577`. Do not push or open the PR without explicit user confirmation.

## Acceptance criteria

- A host can import the component, hook, and named controller type solely from `hub-client/src/embed` and pass the hook result directly to both the header/toggle wiring and `SidebarDrawer`.
- The generic drawer visuals travel with `SidebarDrawer`; a future change cannot silently move them back behind `ProjectEditor` without failing the component-rooted style test.
- The standalone production-built host behaves correctly at container widths on both sides of 900px, including scrim positioning, `inert`, keyboard focus, and overflow, while the existing full editor remains visually and behaviorally unchanged.
- The remaining host-owned container and column responsibilities are explicit at the public export site, and the required tests, production build, browser checks, changelog, and tracking updates are complete.
