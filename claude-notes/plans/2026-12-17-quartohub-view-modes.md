---
title: 'Semantic view modes for hub-client'
date: 2026-12-17
description: 'Separates semantic editor view modes from divider geometry for full-pane Markup and Preview.'
status: in-progress
---

## Overview

The document header currently represents Markup, Split, and Preview as editor-pane fractions: `0.85`, `0.5`, and `0.15`. `ProjectEditor` also derives the pressed button from the divider's current fraction. As a result, Markup and Preview leave a narrow second pane visible, and moving the divider can change which button appears selected or leave none selected.

Separate the semantic view mode from the numeric divider fraction. Markup and Preview will each show one full-width pane while keeping the other pane mounted. Split will remain selected for every divider position and will recenter the divider whenever the Split button is pressed.

A numeric endpoint design using `1` and `0` is not suitable: it couples button selection to divider geometry and cannot preserve Split as the selected mode after arbitrary divider movement.

## Behavioral contract

| Interaction | Required behavior |
| --- | --- |
| Initial state | Split is pressed; both panes and the divider are visible; the divider is at 50%. |
| Markup | Markup alone is pressed; the editor takes the full width; preview and divider are hidden; preview stays mounted. |
| Preview | Preview alone is pressed; preview takes the full width; editor and divider are hidden; editor stays mounted. |
| Split, including repeated Split clicks | Split alone is pressed; both panes and divider return; divider animates to 50%. |
| Divider drag or keyboard input | Preserve the existing 15–85% clamp and five-point keyboard steps. The fraction changes without changing the semantic mode; Split remains pressed, including at 15% and 85%. |
| Markup/Preview transitions | Do not move or reset the hidden divider. Only Split recenters it. |
| Empty, image, and plain-text files | Controls are disabled but the selected mode remains pressed. Single-pane layouts ignore the mode, so plain text always shows its editor. |
| Return to a source document | Restore the selected semantic mode. Existing mount behavior determines whether the numeric divider fraction is retained; mode is never derived from that fraction. |
| Hidden panes | Hidden panes cannot receive focus or keystrokes. A hidden preview continues supplying diagnostics, format, outline, Print, and Authors state. |
| Fullscreen preview | Fullscreen remains independent of Preview mode and retains its current mounting behavior. |

## Design

### Semantic mode and controller

Add a shared `ViewMode = 'markup' | 'split' | 'preview'` type and a public `useViewMode` controller hook following the existing `useSidebarDrawer` pattern.

The controller returns:

- `viewMode`: current semantic mode, initially `split`.
- `setViewMode(mode)`: updates the mode; only `split` also calls `splitFrameRef.current?.setFraction(0.5)`. Repeated Split selections must still recenter.
- `splitFrameRef`: stable ref for the associated `SplitFrame`.

The hook owns the invariant shared by the header and frame. It does not subscribe to divider movement or derive mode from `onFractionChange`.

### Public component API

Add semantic props through the existing component chain:

- `ViewToggleControl`: `viewMode`, `onViewModeChange`.
- `DocumentTopBar`: the same props, forwarded to the toggle.
- `ProjectDocumentHeader`: the same props, forwarded through `DocumentTopBar`.
- `ProjectContent`: `viewMode`, forwarded to `SplitFrame`.
- `SplitFrame`: `viewMode`, defaulting to `split`.

With semantic props, button callbacks emit `markup | split | preview`, and active state is direct equality with `viewMode`. Semantic props take precedence if a caller supplies both APIs.

Retain `fraction` / `onSelect`, `splitFraction` / `onSetSplit`, `SPLIT_PRESETS`, `defaultFraction`, `onFractionChange`, and `SplitFrameHandle.setFraction` for compatibility. Mark the older toggle and header props deprecated in favor of semantic mode. Their numeric values, callback behavior, and active-state tolerance remain unchanged.

Export `ViewMode`, `useViewMode`, and the controller type from `hub-client/src/embed/index.ts`.

### SplitFrame layout

`SplitFrame` applies Markup and Preview mode classes only when both slots are present. `SplitFrame.css` supplies the corresponding layout:

- Selected pane: `flex: 1 1 0%`, overriding inline fraction sizing.
- Other pane: zero flex and `visibility: hidden`, keeping it mounted and out of focus and keyboard navigation.
- Divider: `display: none` in Markup and Preview.
- Split and every single-slot layout: retain the existing fraction-driven layout.

Keep `SPLIT_MIN`, `SPLIT_MAX`, drag and keyboard handling, pointer capture, and animation behavior unchanged. Do not hide content by passing `null`, unmounting a pane, or adding endpoint fractions to the divider API.

### ProjectEditor and examples

`ProjectEditor` uses `useViewMode` for header and frame wiring. Its mirrored editor-pane fraction remains only as geometry for the existing empty/image remount behavior; it no longer controls toggle selection.

Migrate `q2-demos/component-playground/src/EmbedDemo.tsx`, `ConnectDemo.tsx`, and relevant hub-client development harnesses to the semantic API and controller. Direct `SplitFrame` examples without a semantic mode retain their current Split layout.

## Work items

### Phase 1: Add failing characterization tests

- [x] Add `ViewToggleControl.test.tsx` coverage for semantic callbacks, exactly one active/`aria-pressed` button per mode, selected state while disabled, and unchanged legacy numeric behavior.
- [x] Add `useViewMode` tests for initial Split state, stable refs, Markup/Preview making no `setFraction` call, and Split calling `setFraction(0.5)` even when already selected.
- [x] Extend `SplitFrame.test.tsx` to cover mode classes, mounted subtrees across transitions, unchanged numeric fractions during mode switches, restored Split layout, and single-slot behavior. Retain all existing drag, keyboard, clamp, pointer-capture, and animation tests.
- [x] Update `ProjectEditor.test.tsx` and `WorkspaceProjectEditor.characterization.test.tsx` for semantic header callbacks, stable Split selection at 15% and 85%, repeated Split recentering, unchanged hidden-divider fractions in Markup/Preview, and mode persistence across file layouts.
- [x] Add composed-editor coverage proving that a hidden preview continues sending located diagnostics to Monaco and unlocated diagnostics to the banner.
- [x] Add embed API/type and style-isolation coverage for the new exports, props, and scoped CSS, while preserving legacy numeric fixture coverage.
- [x] Run the new and updated tests before implementation and confirm that the semantic assertions fail for the expected reasons.

### Phase 2: Implement the semantic API and layout

- [x] Add the shared mode type and controller hook.
- [x] Add and forward semantic props through the toggle, top bar, document header, project content, and frame.
- [x] Implement mode-driven pane layout in `SplitFrame` and its stylesheet.
- [x] Export the new public API and mark legacy numeric toggle/header props deprecated.
- [x] Run the focused unit, characterization, type, and style-isolation tests until they pass.

### Phase 3: Adopt the behavior in the composed editor

- [x] Migrate `ProjectEditor` to the shared controller while retaining independent numeric geometry where currently required.
- [x] Migrate the component-playground and development harness examples to the semantic API.
- [x] Extend `e2e/embed-host.spec.ts` to verify full-width Markup/Preview, hidden dividers, hidden-pane focus and keystroke exclusion, Split selection after keyboard and pointer movement to both limits, repeated Split recentering, disabled/plain-text behavior, and mode restoration.
- [x] Retain `q2-preview-inline-edit.spec.ts` coverage for Preview mode before Monaco mounts.
- [x] Inspect the behavior in a real browser and record the invocation and observed result.

### Phase 4: Document and verify the change

- [x] Update embed and host documentation to prefer semantic mode and document precedence when both APIs are supplied.
- [ ] Add a succinct user-facing `hub-client/changelog.md` entry describing full-pane Markup/Preview and stable Split selection.
- [ ] Follow the repository's hash-based two-commit changelog workflow when committing.
- [x] Complete the verification matrix below.

### Lint repair

- [x] Export `DrawerHost` and scope the controller-related `react-hooks/refs` suppression; full hub-client ESLint passes.

## Verification matrix

Run focused tests first, then the broader checks from `hub-client` using the existing package scripts:

```sh
npx vitest run src/components/ViewToggleControl.test.tsx \
  src/components/SplitFrame.test.tsx \
  src/embed/ProjectEditor.test.tsx \
  src/components/WorkspaceProjectEditor.characterization.test.tsx \
  src/embed/styleIsolation.test.ts
npm run test:integration
npm run typecheck
npm run lint
npm run lint:embed-contracts
npm run lint:css
npm run preflight
npm run build:all
npm run test:e2e -- e2e/embed-host.spec.ts e2e/q2-preview-inline-edit.spec.ts
npm run test:wasm
```

### Browser verification

```sh
npm exec --workspace=hub-client -- playwright test e2e/embed-host.spec.ts e2e/q2-preview-inline-edit.spec.ts --workers=1
```

Observed `28 passed (1.5m)` across Chromium and Firefox. The semantic-mode scenario inspected full-width Markup and Preview panes, hidden dividers and focus exclusion, preserved fractions, stable Split selection at both limits, repeated recentering, and Preview-mode restoration after a plain-text file.

The affected drawer, composition, style, and viewport harnesses also passed all 60 Chromium cases, including the standalone `DrawerHost` check.

Also:

- Run the controller hook tests and any added embed API/type tests.
- Run the relevant composition, viewport, and accessibility harness tests.
- Typecheck and build component-playground with its existing scripts.
- Inspect full-pane visibility, divider restoration, pressed-button state, and hidden-pane focus behavior in a real browser; unit tests alone are insufficient.
- Run `npm run test:wasm` after the changelog edit because the changelog is rendered through the qmd pipeline.

## Acceptance criteria

- Markup and Preview each show one full-width pane and hide the divider without unmounting either pane.
- Split remains pressed at every divider position, and repeated Split selections always restore 50%.
- Markup and Preview never alter the hidden divider fraction.
- Hidden panes cannot receive focus or keystrokes, and hidden-preview diagnostics continue to work.
- Empty, image, plain-text, source, and fullscreen layouts retain the behavior specified above.
- Existing legacy numeric component consumers retain their current API behavior.
- All focused tests, integration tests, static checks, production builds, and targeted real-browser tests pass.
