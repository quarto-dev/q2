---
title: 'Compose hub-client from playground components'
date: 2026-12-09
description: 'Promotes the embedding components into hub-client''s production component layer and reduces the app to a thin composition layer; the playground stays a demo.'
status: done
braid:
  strand: bd-h1dewfsa
---

## Overview

Promote `hub-client/src/embed` from a prototype consumed only by the component playground into the production component layer for hub-client. The production project editor and the playground must compose the same providers and bound components, with no parallel implementations of selection, replay, file actions, document/preview coordination, or layout.

The end state is a thin application shell inside the existing `hub-client` package, not a new workspace package. `Workspace` retains application policy—authentication, project catalogs, invites, routing, connection lifecycle, execution, and durability—and injects those host concerns into reusable project components. The reusable components remain available through `hub-client/src/embed/index.ts`, and the demos in `q2-demos/component-playground` keep consuming them.

Use TDD throughout. Characterization tests come before refactoring; tests for each generalized component contract come before its implementation. Migrate in independently mergeable phases rather than replacing `Editor.tsx` in one step. Every phase ends green: a test that must fail first is written in the phase that makes it pass, never in an earlier one.

At every phase boundary that changes `hub-client`, use the repository's required two-commit workflow: commit the implementation, then update `hub-client/changelog.md` with that commit's hash in a second commit. Do not defer a phase's changelog entry to Phase 6.

### Production components, demo playground

The plan draws one boundary, and every phase respects it.

**Every component is productionized.** All thirty audited components, and every component this plan adds, are production components of `hub-client`: no prototype status, a stable exported API, tests, design-system and accessibility compliance, and gallery coverage where presentational. This holds whether or not the hub-client application itself renders the component. `ProjectConnectionStatus`, for example, has no consumer in the application but is still a supported, tested part of the embed surface.

**The playground stays a demo.** `q2-demos/component-playground`, including its Connect-layout page (`embed3`, `ConnectDemo`) and its window desktop page (`desktop`, `DesktopDemo`), is a demo of what a host can build. It is not a product surface and not test infrastructure:

- Nothing in it is promoted. The window manager, the Connect page layout, the canvas, the demo gallery, and the hub connection widgets stay in `q2-demos`, and `hub-client` never imports from `q2-demos`. If production needs behavior that a demo has, it is written in `hub-client` under test, not moved.
- It takes on no production obligations: no test suites, no CI gate, no design-system, gallery, or changelog duties. The package has no test scripts today and gets none.
- It is kept working. When a phase changes an API that a demo uses, the demo is updated in that phase; `npm run build -w component-playground` and a manual look are the check.
- It is not the test bed for the embed API. Host-contract tests run against host fixtures that `hub-client` owns.
- A demo may showcase a new component, but none is required to.

## Current finding

The playground audit counted each icon as a component and excluded hooks, types, constants, playground-local helpers, tests, and dev harnesses. Production usage means an import/render site in hub-client's application, not merely an export.

| Category | Count | Result |
| --- | ---: | --- |
| Production-used non-icon components | 8 | `DocumentEditor`, `FileTree`, `PreviewRouter`, `Q2DebugIframe`, `SyncStatusBadge`, `ThemeProvider`, `Toast`, `ViewToggleControl` |
| Production-used icons | 10 | `CommentsShowIcon`, `FileTextIcon`, `GearIcon`, `ImageFileIcon`, `PanelLeftIcon`, `PeopleIcon`, `PreviewIcon`, `PrintIcon`, `QmdFileIcon`, `SwitchIcon` |
| Embedding API or playground only | 11 | `SplitFrame` and ten `Project*` components |
| No hub-client consumer outside its definition | 1 | `QuartoFolderIcon` |
| Total | 30 | 18 of 30 (60%) production-used; 12 of 30 (40%) without a production consumer |

The principal cause is duplicated implementation rather than lack of reusable UI:

- `Workspace.tsx` and `embed/useProjectConnection.ts` both own project connection state and register the runtime's global sync handlers.
- `Editor.tsx` and `ProjectProvider.tsx` both own current-file, Monaco, content, presence, and replay state.
- `Editor.tsx` and `useFileActions.tsx` both implement file mutations and dialogs, with different feature coverage.
- `Editor.tsx` duplicates `SplitFrame` pointer and fraction behavior.
- The bound preview, outline, history, and document parts omit production callbacks and state, so adopting them directly would regress behavior.

## Can each unused component be used?

Ten of the twelve get a production consumer. One is adoptable without architectural changes, nine require the provider or component generalizations below, and two deliberately remain host-only.

| Component | Verdict | Production use and required work |
| --- | --- | --- |
| `ProjectSettings` | Yes, now | Replace the direct `SettingsTab` wiring in `Editor`. It already renders the same component and synchronizes the same persisted scroll-sync preference; it has no provider dependency. |
| `QuartoFolderIcon` | No production consumer | Not added to the project header. `ProjectTopBar` already identifies the project with a "Project" kicker and the project name, so a decorative folder icon adds no information, and raising the usage count is not a reason to add UI. It stays a production icon in `icons.tsx`, available to hosts, as a documented exception. |
| `SplitFrame` | Yes, after parity work | Replace Editor's fraction state, divider pointer handlers, and pane markup. Slots stay presence-only: a `null` slot is not rendered, which already covers split, plain-text, and fullscreen (see "Split layout states"). Add pane and divider class hooks that preserve the production selectors, including `.pane-divider`. Give the divider a keyboard path (see "Split divider keyboard contract"); both current implementations are pointer-only. |
| `ProjectProvider` | Yes, as the foundation | Add a controlled connection/selection contract while preserving the current self-connecting host API, which the playground demos use. Centralize default selection, route-aware opening, editor registration, replay, and shared document/preview state. Never mount its self-connection effect alongside Workspace's connection effect. |
| `ProjectDocument` | Yes, after provider generalization | Replace direct `DocumentEditor` wiring for normal source editing. Compose provider and host `onMount`, content, and presence callbacks instead of allowing prop overrides to disable provider registration. Preserve branches, diagnostic markers, focus, slide cursor mapping, drag/drop, readiness, and replay behavior. |
| `ProjectFileToolbar` | Yes, after unified file actions | Use it inside a new bound `ProjectFileSidebar`. Bring document import, replay guards, conflicts, and drop behavior into the shared action layer rather than overriding every handler from Editor. |
| `ProjectFileTree` | Yes, after unified file actions | Use it inside `ProjectFileSidebar`. Preserve route/replay-aware selection, binary guards, local-file reclamation, share/open-tab adapters, rename/delete fallback, imports, and drop behavior. The delete confirmation moves out of `FileTree` into the action layer. |
| `ProjectHistory` | Yes, after preview-session generalization | Replace direct `ReplayDrawer` wiring. Supply attribution, comments, preview-editing, generating/disabled state, and verbose status through the shared project session while retaining `statusSlot`. |
| `ProjectOutline` | Yes, after preview/document generalization | Replace direct `OutlinePanel` wiring. Bind intelligence only to text files, accept slide thumbnails, and retain symbol navigation through the registered Monaco instance. |
| `ProjectPreview` | Yes, after substantial generalization | Replace direct `PreviewRouter` wiring for files with previews. Implement the currently missing diagnostics, new-file, mode, WASM, AST, slide, attribution, scroll-registration, focus-registration, and anchor callbacks; track editor focus correctly. |
| `ProjectSyncStatus` | Yes, small generalization | Use it for project and document badges once the provider exists. Forward `verbose` and `dotPosition`, and keep host capability checks so local-editor mode does not render sync UI. |
| `ProjectConnectionStatus` | No direct production consumer | Keep it as a convenience for external hosts with their own dialog chrome. Production already renders the same `ConnectionStatusPanel` through `SyncStatusBadge` and `ConnectionStatusDialog`; making that generic dialog depend on project context would reverse the dependency. Add contract coverage but do not force adoption. |

The target is that every original playground component either has a production consumer or is a documented host-only exception. The exceptions are `ProjectConnectionStatus` and `QuartoFolderIcon`. An exception is still a production component, held to the same bar; it only lacks a consumer in the hub-client application.

## Target architecture

### Ownership rules

1. **One connection owner.** Workspace owns application connection lifecycle and its runtime policies. A controlled `ProjectProvider` receives the resulting connection snapshot and never registers sync handlers or connects/disconnects in this mode. The self-connecting host mode, which the playground demos use, continues to use `useProjectConnection`.
2. **One document-session owner.** `ProjectProvider` owns selected file, content mirror, Monaco registration/focus/readiness, replay, and shared preview state. Internal hooks may separate selection, preview state, and replay presentation. Components read the session through context slices split by how often each changes (see "Project session slices"), not through one context value.
3. **Controlled and uncontrolled selection.** Hub mode accepts `filePath` and navigation callbacks, including `replace` and anchor intent. Host mode retains `initialFile` and local `openFile`. All tree, preview-link, search, create/import, rename/delete, and browser-navigation paths use the same selection policy.
4. **One file-action owner.** A single `FileActionsProvider` owns action queues and dialogs for the tree, toolbar, preview links, editor drops, and window drops. The provider renders its own dialogs, once, so a host cannot forget them or render them twice. Its confirmations and failure messages are in-app UI, never `window.confirm` or `alert` (see "File action confirmation and failure feedback").
5. **Host policy is injected.** Replace new reusable-component dependencies on `isLocalEditor()` and hub URL construction with capabilities/adapters for collaboration, presence, sync status, sharing, execution, printing, import, content operations, navigation, and local reclamation. Defaults preserve standalone host behavior.
6. **Presentation is composed, not duplicated.** `ProjectEditor` owns sidebar/fullscreen state and split layout, while the extracted panes and chrome consume the shared providers. Existing public selectors and accessibility contracts remain stable.
7. **Selective embedding is a public contract.** `ProjectEditor`, `ProjectSidebar`, and the other high-level compositions are optional conveniences, never prerequisites for using their children. Hosts can mount a subset of bound parts, replace chrome, or omit the sidebar entirely without mounting or importing the full editor composition.

### Proposed component tree

```text
Workspace
├─ ProjectsHome | ProjectSelector | InviteLanding
└─ controlled ProjectProvider
   └─ ProjectEditor
      └─ FileActionsProvider (renders FileActionDialogs)
         ├─ ProjectHeader
         │  └─ ProjectTopBar + ShareDialog
         ├─ ProjectSidebar
         │  ├─ ProjectFileSidebar
         │  │  ├─ ProjectFileToolbar
         │  │  └─ ProjectFileTree
         │  ├─ ProjectOutline
         │  ├─ existing ProjectTab / StatusTab / ProjectSettings / AboutTab
         │  └─ ProjectSyncStatus
         ├─ ProjectDocumentHeader
         │  └─ DocumentTopBar + download/print bindings
         ├─ ProjectContent
         │  ├─ existing empty / image / plain-text views
         │  └─ SplitFrame
         │     ├─ ProjectDocumentPane
         │     │  ├─ existing branch/diff UI
         │     │  └─ ProjectDocument
         │     └─ ProjectPreviewPane
         │        ├─ existing execution/fullscreen chrome
         │        └─ ProjectPreview
         └─ ProjectHistory + ProjectSyncStatus
```

### Selective embedding

An embedder can bypass every high-level composition and mount only the parts it needs. For example, a document-only host needs no sidebar, file actions, header, history, or status components:

```tsx
<ThemeProvider>
  <ProjectProvider {...connectionOptions}>
    <ProjectDocument />
    <ProjectPreview />
  </ProjectProvider>
</ThemeProvider>
```

`ThemeProvider` is the only additional root provider required by theme-consuming parts; no application-shell provider is needed. A host that already supplies the same theme context can use its existing provider.

For a custom sidebar, `ProjectSidebar` is a generic section container rather than a fixed switchboard. `ProjectEditor` declares the full standard section set through the same public primitives; another host can declare only its chosen sections and order:

```tsx
<ProjectSidebar>
  <ProjectSidebarSection id="files" title="Files">
    <ProjectFileTree />
  </ProjectSidebarSection>
  <ProjectSidebarSection id="settings" title="Settings">
    <ProjectSettings />
  </ProjectSidebarSection>
</ProjectSidebar>
```

Hosts using file-mutation parts wrap them in `FileActionsProvider`, which renders its dialogs itself; hosts using only document/preview parts do not need that provider (see "Provider dependencies and part states"). `ProjectFileSidebar` is likewise optional: a host can include `ProjectFileTree` without `ProjectFileToolbar`. The same applies to the richer document and preview panes versus bare `ProjectDocument` and `ProjectPreview`.

Do not add a `showFiles`/`showOutline`/`showSettings`-style boolean prop matrix. Composition controls presence, section content, ordering, and host-provided chrome, while omitted components remain unmounted.

### Split divider keyboard contract

The divider in `SplitFrame` and in `Editor.tsx` is a `role="separator"` with pointer handlers only: it cannot take focus, reports no value, and ignores the keyboard. `hub-client/design-system.md` requires a keyboard path for every pointer affordance. Production has the split-preset buttons as a fallback, but a host that mounts `SplitFrame` alone has none. `SplitFrame` therefore implements the ARIA Authoring Practices window-splitter pattern, and production inherits it when Editor adopts the component:

- The divider is a tab stop (`tabIndex={0}`) and shows the `--focus-ring` token on `:focus-visible`.
- It reports the left slot's share in percent for all three ARIA values: `aria-valuenow` is the fraction multiplied by 100 and rounded to a whole percent, while `aria-valuemin` and `aria-valuemax` are `SPLIT_MIN * 100` and `SPLIT_MAX * 100` (15 and 85). It names the left pane with `aria-controls`; that pane's id comes from `useId`, so two frames on one page cannot collide.
- Left and Right Arrow move the split by five percentage points, snapped to a whole percent; Home and End move it to the minimum and maximum. Seven presses from the middle reach either limit, which are also the `ViewToggleControl` presets, so the preset buttons highlight. Keyboard moves use the same clamp as dragging, apply at once without the preset animation, and fire `onFractionChange`.
- The divider consumes the keys it handles (`preventDefault` and `stopPropagation`) and passes every other key through. The generic slide renderer listens for Left and Right Arrow on `window`, so an arrow that escaped the divider would resize the split and change the slide at once.
- Pointer cancellation, lost pointer capture, and unmounting during a drag all clear the dragging state and iframe shielding. Cancellation never leaves the frame permanently non-interactive.
- Both the initial `defaultFraction` and every imperative `setFraction` call clamp to the same range; both are unclamped today, so either can currently push a pane to zero width. The three presets (0.15, 0.5, 0.85) are already inside the range.
- `SplitFrame` keeps its current API: uncontrolled, with `defaultFraction`, `onFractionChange`, and the animated `setFraction` handle. A controlled `fraction` prop is not added. The composition mirrors the latest fraction in a ref outside conditionally mounted content, updates it through `onFractionChange`, and supplies it as `defaultFraction` when the frame remounts, preserving the user's split across empty, image, plain-text, and source/preview transitions.
- The divider is absent, and so is the tab stop, whenever a slot is absent.

This adds one tab stop and a focus ring to the production editor. It is an intentional accessibility addition, not a like-for-like refactor.

### Split layout states

`SplitFrame` does not gain a "hidden but mounted" slot state. Production never hides a mounted Monaco, so presence alone models every real layout:

| Layout | Left slot | Right slot |
| --- | --- | --- |
| Split (`.qmd`/`.md`) | document pane | preview pane |
| Plain text | document pane | `null` |
| Fullscreen preview | `null` | preview pane |

Fullscreen preview unmounts the editor pane today (`Editor.tsx` renders it only when not fullscreen), and it keeps doing so. A hidden live editor would need `inert`, a focus hand-off, and a re-layout on show, and it would keep broadcasting the user's cursor and taking scroll-sync updates while invisible. An absent editor has none of those failure modes. What unmounting loses, the cursor and scroll position, is restored by the editor view state contract below.

**Retire the strip view modes.** The `markup` and `preview` view modes (one pane shrunk to a summary strip) are unreachable: nothing calls `setViewMode`, `goLeft`, or `goRight`, so the only way in is a stale `qh-view-mode` value in localStorage, and a user who has one cannot leave. Remove them instead of porting them into `SplitFrame`:

- Delete `ViewModeContext` (provider, hook, and the `qh-view-mode` key, cleared once on load) and its mounts in `Workspace`, `DevHarness`, and the Editor characterization test.
- Delete the `view-mode-markup`/`view-mode-preview` CSS, the `view-mode-*` class on `.editor-main`, `MarkdownSummary` and its overlay, and the `editor-shell-markup`/`editor-shell-preview` harness pages with their `viewport-matrix.harness.spec.ts` rows.
- `ViewToggleControl` stays: it sets split-fraction presets and never read the view mode.

**Fullscreen focus.** Entering fullscreen unmounts the header and the editor, either of which may hold focus, and `Editor.tsx` has no focus handling for it, so focus falls to `document.body`. A deck then ignores the arrow keys: `format: revealjs` renders inside the preview frame (`Q2PreviewIframe`, or the sandboxed frame in the local editor), and reveal reads keys from the frame's own document. Fullscreen is how a deck is presented, so the keyboard must drive the preview as soon as fullscreen opens:

- On entry, focus moves into the preview. When the preview renders in a frame, the frame takes focus, so the preview's own keys work at once: reveal's navigation (arrows, Space, fragments, overview) for a deck, and scrolling for a document.
- When the preview has no frame, focus moves to the exit button. In the ordinary hub, generic `q2-slides` is this case: its renderer listens for Left and Right Arrow on `window`, so the arrows work from there, and it does not use Space or Enter, which activate the button. Hosted local-editor `q2-slides` uses the sandboxed frame instead and follows the framed-preview path above; capability detection must be frame-driven, not format-driven.
- The preview registers a focus function the way it registers its scroll functions, and reports whether a frame took focus. The pane that owns the fullscreen chrome calls it: `Editor` in Phase 1, `ProjectPreviewPane` afterwards.
- Keys are not forwarded from the host page. The cursor-to-slide bridge carries only the horizontal slide index, so forwarding through it would skip fragments and vertical slides; focus in the frame gives reveal's full keyboard for no extra protocol.
- The preview is not remounted by entering or leaving fullscreen. A remount would reload the frame and lose the current slide.
- The exit button stays the tab stop before the preview, so Shift+Tab from the frame reaches it.
- On exit, focus returns to the header's fullscreen button, which remounts with the header.
- No Escape shortcut is added: reveal uses Escape for its overview, and the preview's own editing and menus use it too.

### Editor view state contract

`DocumentEditor` keys its Monaco instance by file path and branch, so every file switch, branch switch, and fullscreen round-trip creates a new instance. Nothing calls `saveViewState`, so each one resets the cursor, selection, scroll position, and folding. The document session fixes this for all three cases:

- The session owner keeps one Monaco view state per instance key (file path plus branch). The map lives in a ref, not in the context value, so saving never re-renders consumers. It is session-only: not persisted, and cleared when the project changes.
- State is saved from the live instance before it is disposed, as part of the identity-aware editor registration, and restored when an instance with the same key mounts.
- An explicit navigation target wins over a restore: a search match, a preview anchor or click-to-editor scroll, an outline symbol, a slide cursor mapping, or a route anchor. The restore must also survive Monaco resetting scroll when it takes a new document.
- No state is saved during replay, since the instance then shows a past version. Deleting a file drops its entry; renaming moves it. A saved state that no longer fits the content, after remote edits while unmounted, restores to the nearest valid position without throwing.
- The contract is tested at two levels, because hub-client's unit suites mock `@monaco-editor/react`. The session's bookkeeping (which key is saved, restored, dropped, or moved, and that replay saves nothing) is unit-tested against a fake editor. Everything that depends on Monaco itself (the restored cursor, scroll, and folding; surviving Monaco's scroll reset; a state that no longer fits; the single scroll-sync update) is a browser test in `e2e/`.
- A restore that moves the editor scroll drives the preview through scroll sync once, without a feedback jump.
- Undo history is out of scope: it belongs to the Monaco model, which is still recreated per mount.

Returning to a file at the previous position instead of the top is an intentional, user-visible behavior change.

### Project session slices

Today `ProjectProvider` publishes one unmemoized context value that includes `content`, so every `useProject()` consumer re-renders on every keystroke. This is not a regression against production: `Editor.tsx` holds `content` in `useState`, Workspace replaces the `fileContents` map on every content update, and no hub-client component uses `React.memo`, so the whole editor tree already re-renders per keystroke. The reason to fix it in this plan is that Phase 6 makes the context shape public API, and splitting it afterwards would break hosts.

The session is split into memoized slices by change frequency, each with a narrow hook:

| Slice | Hook | Contents | Changes on |
| --- | --- | --- | --- |
| Files | `useProjectFiles` | project, files, folders, identities, captures, binary versions, online state, error | file operations, connection events |
| Selection | `useProjectSelection` | current file, open/navigate, editor instance and readiness | file switch, editor registration/readiness change, editor mount or unmount |
| Content | `useProjectContent` | live `content`, `fileContents` | every live edit; not replay scrubbing |
| Presence | `useProjectPresence` | remote users | peer cursor moves |
| Replay | `useProjectReplay` | replay state and controls | each scrub step |
| Preview status | `useProjectPreviewStatus` | format, preview mode, WASM status, outstanding comment count, attribution-generating flag | a format, mode, WASM status, comment-count, or attribution-generating change |
| Preview output | `useProjectPreviewOutput` | diagnostics, comments, AST, current slide | each render, each slide move |
| Registration | internal | setters and refs | never |

The split only pays off together with these rules:

- **Narrow hooks in bound parts.** Every bound part and extracted pane reads only the slices it needs. `useProject()` remains as the union of the public slices for hosts and is documented as re-rendering on any change; no component under `hub-client/src/embed` uses it.
- **Memo boundaries.** In controlled mode Workspace owns `fileContents`, re-renders on every edit, and recreates the `ProjectEditor` element, which would cascade through the subtree regardless of context. The bound parts and `ProjectEditor` are wrapped in `React.memo`, and the host-adapter object Workspace passes is referentially stable.
- **Stable file actions.** `useFileActions` reads `fileContents` and `editor`, and rebuilds `actions` whenever `files` changes, so the file tree would still re-render per edit through the actions context. `FileActionsProvider` publishes actions with a stable identity that read volatile data through refs, and builds the search index only while the search dialog is open.
- **Preview status apart from preview output.** The preview renders after every edit, so its AST and diagnostics change per keystroke, while the format, the mode, and the comment count that the document header and the history bar read almost never do. They are separate slices so that chrome does not re-render with every render. The status slice holds only primitives, and the provider keeps the previous value when a render reports an equal one.
- **Replay output apart from live content.** Historical document content belongs to the replay slice. A scrub updates preview-output consumers when the historical render changes their discrete results, but never writes historical text into the live content slice or `fileContents`; live content remains ready for replay exit.
- **No per-frame React state.** Scroll position and scroll-sync callbacks stay in refs and registrations, as they are today. Only discrete preview results (the status and output slices above) are state.
- **No raw internals in the public type.** `internals` leaves `ProjectContextValue`. The bound parts use the registration slice directly. A host that mounts its own editor, as the playground's `desktop` demo does through `internals` today, gets `useProjectEditorRegistration` over the same slice.

A selector store (`useSyncExternalStore` with `useProject(selector)`) is deliberately not used. Controlled mode receives the connection as props, so a store would need an effect that mirrors props into it and lags a render; replay is owned by a hook; and a selector API would change every call site. Revisit only if the connection lifecycle moves out of React state.

### File action confirmation and failure feedback

The file-action code uses native dialogs and hides most failures. `useFileActions` and its `Editor.tsx` copy call `window.confirm` to delete a folder and `alert` for a failed rename and a folder-move conflict; `FileTree` itself calls `window.confirm` to delete a file; create, upload, and delete failures reach only `console.error`. `hub-client/design-system.md` routes every dialog through `ModalDialog`, and native dialogs are unsafe in an embeddable API: `ProjectsHome.tsx` already records that embedded browsers can throw on `prompt()` and auto-accept `confirm()`, which here means an unconfirmed delete. Phase 3 unifies the actions, so it replaces both habits instead of porting them.

**Confirmation.**

- A shared `ConfirmDialog` on `ModalDialog` carries a title that names the target, a body, a `danger` confirm button, a pending state while the action runs, and an inline error if it fails. It follows the confirmation pattern that `ProjectsHome` holds as inline state today.
- `FileActionsProvider` queues it for deleting a file and deleting a folder, and the provider renders it.
- `FileTree` stops confirming and only calls `onDeleteFile`, so a host that uses the unbound `FileTree` no longer inherits `window.confirm`.
- Delete stays confirm-guarded. Undo is not added, since nothing restores a deleted file today.

**Failure feedback.** An error appears where the user started the action:

- An action started in a dialog (new file, new folder, upload, move or place, confirm delete) keeps the dialog open and shows `.qh-error.inline`, as `PlaceFileDialog` already does for conflicts. The actions return or throw to the dialog instead of logging.
- An action started without a dialog (inline rename, drag-move, a drop from outside the browser, a folder-move conflict) raises a dismissible error notification with `role="alert"`. The three notification tiers have no error variant, and the two-second toast is wrong for errors, so this is a design-system addition: it extends the dismissible persistent tier and is recorded in `design-system.md` and the gallery.
- The error notification reuses the persistent tier's surface and position: the bottom inline-end corner, stacked above the update prompt when both show, newest nearest the corner. Each carries its message as text beside an error icon, a labelled dismiss button, and no timeout; focus does not move, since `role="alert"` announces it. A repeat of a message already showing raises a count on that notification instead of adding another. The provider renders the notifications; the component is internal.
- Files skipped during a drop produce one aggregated notification, not a `console.warn` per file.
- Local-editor delete goes through an async reclaim that can fail silently today; its failure shows in the confirm dialog's inline error.

**Scope.** This covers `useFileActions`, the `FileTree` delete confirmation, the `Editor.tsx` copies that Phase 3 deletes, and `ProjectTab`. `ProjectTab` is in scope because `ProjectEditor` composes it into the standard sidebar, so a host that mounts `ProjectEditor` would inherit its two `alert()` calls (no preview to capture, and a failed screenshot). Both become the inline error that the tab already shows for a failed export. After that, nothing reachable from the embed entry calls a native dialog. The native dialogs in `ProjectSelector` and `ProjectsHome` (import results) belong to the application shell, which no host embeds; they are left alone and filed as a follow-up strand. Hosts get no `confirm`/`notify` adapters: the in-app defaults work in any host, and an adapter would be public API with no consumer.

Replacing native dialogs with in-app ones, and showing failures that were silent, is an intentional UI change.

### Provider dependencies and part states

Selective embedding only works if a part behaves predictably when mounted alone, so the dependencies and the non-ready states are part of the contract.

**Providers.**

- `FileActionsProvider` always renders its dialogs; there is no opt-out, and `FileActionDialogs` is internal. The provider has no element of its own, so in a selective host its dialogs can sit outside every part root. `ModalDialog` picks its portal target from its own position in the tree and falls back to `body`, so each dialog root and notification root carries `.qh-scope` itself (see "Embed stylesheet contract"). Where the provider sits then changes neither how a dialog looks nor whether it appears.
- A bound part that cannot work without a provider (`ProjectFileTree` or `ProjectFileToolbar` without `FileActionsProvider`, a project-session consumer without `ProjectProvider`, or a theme consumer without `ThemeProvider`) throws an error that names the missing provider. "Mounted alone" means mounted with only its required providers, not with every optional provider.
- Independent and generic parts do not acquire project-provider requirements. In particular, `ProjectSettings` keeps its provider-free API and renders normally without `ProjectProvider`; it has no connection placeholders. Generic containers and primitives follow the same rule.
- A part that merely loses a capability hides the affordance; it never renders a control that does nothing. `ProjectPreview` without `FileActionsProvider` offers no "create this file" action: unresolved project links render as non-interactive text rather than no-op anchors. With the provider, those links open the create dialog as production does today. A part without a host capability (sharing, execution, printing) omits that control.

**Non-ready states.** Today `ProjectPreview` returns `null` with no file, and the other parts depend on the surrounding Editor chrome to explain what is happening. Each bound project-session part defines what it renders in every state; independent and generic parts do not gain these states:

| State | When | What a bound part renders |
| --- | --- | --- |
| Connecting | no project yet, no error | A labelled loading placeholder that fills the part's box. |
| Connection error | the project could not be opened | The same quiet placeholder. The message is shown once, by `ProjectEditor` or by the host from `useProjectFiles().error`, not once per part. |
| Nothing to show | empty project, or a file the part does not handle | A labelled empty placeholder. `ProjectDocument` never mounts Monaco without a file (an unbacked buffer loses edits, GH #957); `ProjectPreview` renders the placeholder instead of `null`. |
| Render failure | a part throws while rendering | The existing `ErrorBoundary` around each bound part shows a fallback with retry, so one part cannot blank the host page. |

One internal `PartPlaceholder` component renders them all: centered text from `strings`, tokens only, `role="status"` while connecting, and no state signalled by color alone. A host that wants different content reads the slice hooks and renders its own in place of the part. Inside `ProjectEditor`, `ProjectContent` still chooses the empty, image, and plain-text views, so production does not change.

### Sidebar section contract

`ProjectSidebarSection` generalizes the sections that `SidebarTabs` hard-codes today:

- The header is a `button` with `aria-expanded` and `aria-controls`; the content is a `region` labelled by the header. Header actions sit beside the button, never inside it.
- Element ids come from `useId`, not from the section `id`. `SidebarTabs` derives them from the section id today, so two sidebars on one page would collide.
- Expansion is uncontrolled through `defaultExpanded` and controlled through `expanded` and `onExpandedChange`.
- Collapsed content is unmounted, as today, so a collapsed outline or file tree does no work.
- The chevron is decorative and hidden from assistive technology; today it is read as text.
- The `disabled` state of `SidebarTabs` is kept.

### Container-based responsive layout

The editor's responsive layout is keyed to the viewport: `Editor.css` uses `@media` breakpoints at 900px, 700px, and 480px, `TopBars.css` and `SidebarTabs.css` each add one at 480px, `useSidebarDrawer` reads `useMediaQuery('(max-width: 900px)')`, the drawer is sized in `vw`, and `.editor-container` is `height: 100vh`. A `ProjectEditor` placed in a narrow box on a wide screen would therefore keep its wide layout. An embeddable composition must respond to its own box:

- The `ProjectEditor` root is a named size container (`container-type: inline-size`), and the composition's breakpoints become `@container` rules that query it by name, at the same thresholds. This covers the `Editor.css` rules and the sidebar's width floor in `SidebarTabs.css`, which depends on the width of the whole composition, not of the sidebar.
- The document bar's wrap rule in `TopBars.css` depends on the bar's own width, and a host can mount `ProjectDocumentHeader` without `ProjectEditor`. The header's root is therefore a container of its own, and the rule queries that one. In production the document column spans the viewport below 900px, so the bar wraps at the same widths as today.
- Containers are queried by name because they nest: an unnamed query inside the header would answer to the header, not to the composition.
- The drawer hook measures the root's width with a `ResizeObserver` instead of the viewport.
- Viewport widths inside the composition become container units.
- The root fills the box its host gives it (`height: 100%`) instead of the viewport. An inline-size container has no height unit to convert `100vh` to, so the viewport height moves to the application shell, which gives `ProjectEditor` a full-viewport box.

In production the editor fills the viewport, so the thresholds behave as they do now. Size containment makes the root the containing block for its fixed-position descendants (the toast, the error notification, the fullscreen exit button), so each of those is checked. These are browser tests: jsdom has no container queries.

### Embed stylesheet contract

`embed/index.ts` imports `index.css`, whose element rules restyle the host page: `:root` font, color, and background; `a` color; `body` margin and minimum size; `#root`; and `button` font and cursor. It also imports `ui.css`, which today has unscoped generic dialog classes and a universal reduced-motion rule. Importing the embed entry must not restyle host elements through base rules or class-name collisions; only the explicitly documented global effects below may escape the scope:

- The element and document-level rules move to an app-shell stylesheet that only the application entries import.
- Scope the generic dialog-internal selectors (`.dialog-header`, `.close-btn`, `.dialog-content`, and `.dialog-actions`) under `.qh-dialog`, and audit the embed's other styles for unscoped generic class selectors before calling isolation complete.
- Base typography and text color that the parts rely on move to one scope class, `.qh-scope`, set on the root element of every bound part and composition. Nested scopes are harmless.
- `.qh-scope` also carries the editor's dark-mode token ramp, which `theme.css` scopes to `.editor-container` today. Without this, a part in a standalone host renders with the page-scale ramp in dark mode. `ProjectEditor` keeps `.editor-container` as a stable selector alongside it.
- Surfaces that render outside a part root carry the scope themselves: the `ModalDialog` root and the error-notification root each have the `.qh-scope` class. `ModalDialog` still portals to the nearest scoped surface, now including `.qh-scope`, but a dialog that falls back to `body` is styled the same, because the class is on the dialog and not only on an ancestor it may not have.
- The global effects that remain are explicit, documented exceptions in the embed entry: design tokens on `:root`, the theme class that `ThemeProvider` sets, and the reduced-motion and forced-colors rules in `ui.css`. They stay global on purpose: dialogs, menus, and tooltips render outside any part root and need the tokens. The universal reduced-motion rule changes host animation and transition timing by design; this is an accepted accessibility exception, not an undocumented style leak.

### Design-system coverage

`hub-client/design-system.md` requires a new component to appear on `#/dev/gallery` in its states, under the axe baseline; the playground does not replace that.

- Every presentational component from the thirty-component audit has gallery coverage by the phase that adopts or productionizes it, and every new presentational component goes on the gallery page in the phase that adds it. This explicitly includes `ProjectFileSidebar` in Phase 3, the part placeholders and `ProjectConnectionStatus` in Phase 4, and `ProjectEditor`, `ProjectHeader`, `ProjectSidebar`/`ProjectSidebarSection`, `ProjectDocumentHeader`, `ProjectContent`, `ProjectDocumentPane`, and `ProjectPreviewPane` in Phase 5, as well as the Phase 1 `SplitFrame` divider and Phase 3 `ConfirmDialog` and error notification.
- The `#/dev/editor-shell*` harness pages rebuild the editor layout from copied `Editor.tsx` markup. In Phase 5 they render the real `ProjectEditor` over a controlled `ProjectProvider` fixture, so the axe and viewport baselines test what ships.

### Workspace shell

`Workspace` should ultimately select routes and pass a controlled connection plus a small host-adapter object. Extract its open/select/create/disconnect/sync lifecycle into `useWorkspaceProjectLifecycle`; auth, collections, invites, and runtime setup remain application-shell concerns. Do not rewrite `ProjectsHome` as part of this plan.

### Additional reusable components and internal modules

| Addition | Responsibility |
| --- | --- |
| `ProjectEditor` | High-level reusable composition replacing the monolithic Editor layout; owns layout state but not hub connection policy. |
| `ProjectHeader` | Bound project chrome and share dialog state; receives URL/share adapters. |
| `ProjectSidebar` | Provide an optional generic section container; `ProjectEditor` supplies the full standard sections, while hosts can supply a subset or replace it entirely. |
| `ProjectSidebarSection` | Declare one accessible, collapsible sidebar section with host-selected content and optional header actions. |
| `ProjectFileSidebar` | Preserve `.file-sidebar-shell` layout while composing `ProjectFileToolbar` and `ProjectFileTree`; hosts can instead use either child independently. |
| `ProjectDocumentHeader` | Bind current file, preview mode/format, downloads, print, sidebar, split presets, and fullscreen to `DocumentTopBar`. |
| `ProjectContent` | Select empty, image, plain-text, or split source/preview content without mounting inappropriate editors or previews. |
| `ProjectDocumentPane` | Own branch bar, compare view, editor drop surface, and `ProjectDocument`. |
| `ProjectPreviewPane` | Own execution status, fullscreen chrome, and `ProjectPreview`. |
| `FileActionsProvider` | Share complete file operations and one dialog queue across all action entry points, and render the dialogs and error notifications itself. `FileActionDialogs` is an internal component, not exported. |
| `ConfirmDialog` | Shared destructive-action confirmation on `ModalDialog`, with pending state and inline error; used by the file-action queue and exported beside `ModalDialog`. |
| Error notification | Internal. Dismissible `role="alert"` variant of the persistent notification tier, in that tier's corner, for file-action failures that have no dialog to report in. |
| Internal selection/editor/preview/replay hooks | Divide implementation behind the session slices; include identity-safe editor registration and one replay presentation controller. |
| Session slice hooks | `useProjectFiles`, `useProjectSelection`, `useProjectContent`, `useProjectPresence`, `useProjectReplay`, `useProjectPreviewStatus`, `useProjectPreviewOutput`, and `useProjectEditorRegistration`: non-overlapping public reads of the session, each re-rendering only on its own slice. |
| `useWorkspaceProjectLifecycle` | Move project open/select/create/disconnect/sync orchestration out of the Workspace render body while preserving runtime-specific adapters. |

Export reusable public components through `embed/index.ts` and add each presentational one to the gallery (see "Design-system coverage"). The playground demos may showcase them but are not required to. Internal hooks need not become public API merely to reduce file size.

## Decisions

These were open during review and are now settled. Each was chosen for usability, simplicity, composability, and robustness; the simplest option won unless it cost one of the other three.

| Question | Decision | Reason |
| --- | --- | --- |
| Must every component be rendered by the hub-client app? | No. Every component is production-grade; `ProjectConnectionStatus` and `QuartoFolderIcon` have no consumer in the app. | Composability: forcing `ProjectConnectionStatus` into the generic dialog would make it depend on project context. Simplicity: the header already names the project, so the icon would be decoration added for a count. |
| `SplitFrame` slot model | Presence-only; no hidden-but-mounted state. | Robustness: an absent editor has no focus, layout, or presence side effects. View-state restore covers what unmounting loses. |
| `SplitFrame` API | Keep the uncontrolled API with the animated `setFraction` handle; clamp both `defaultFraction` and `setFraction`. | Simplicity: one way to set the split, and the demos already use it. Robustness: no caller can collapse a pane to zero through either input. |
| Divider keyboard step | Five percentage points, snapped to whole percent; Home and End go to the limits. | Usability: seven presses span half the range and land exactly on the presets. |
| Fullscreen entry focus | Into the preview: the preview frame when there is one, else the exit button. No key forwarding and no Escape shortcut. | Usability: a `revealjs` deck answers the arrow keys as soon as fullscreen opens, and the exit button is one Shift+Tab away. Simplicity: reveal handles its own keys, fragments included, with no host-to-frame key protocol. Robustness: Escape already belongs to reveal's overview and to preview editing and menus. |
| Strip view modes | Retired, with `ViewModeContext`. | Simplicity: unreachable code is not ported into a public component. |
| Session state shape | Memoized context slices with narrow hooks; `useProject()` stays as a host convenience and is linted out of `src/embed`. | Composability: a host subscribes to what it reads. Simplicity: no store, and controlled props flow straight into context. |
| Slice hook names | `useProjectFiles`, `useProjectSelection`, `useProjectContent`, `useProjectPresence`, `useProjectReplay`, `useProjectPreviewStatus`, `useProjectPreviewOutput`, `useProjectEditorRegistration`. | Usability: each name says what it returns, and none collides with an existing hook. |
| File-action dialogs | Always rendered by `FileActionsProvider`; no opt-out and no exported `FileActionDialogs`. | Robustness: a host cannot forget or duplicate them. Simplicity: dialogs portal, so placement needs no API. |
| Confirmation and errors | In-app `ConfirmDialog`; errors inline in the originating dialog, else a persistent corner notification. No host adapters, no undo. `no-alert` covers all of `hub-client/src`, with `ProjectTab` fixed and only the application shell excepted. | Usability: failures are visible where the action began. Robustness: native dialogs can be auto-accepted in embedded browsers. Simplicity: no public API without a consumer. |
| Missing provider or capability | A bound part missing a required provider throws a named error; a missing capability hides its control. `ProjectSettings` and generic/independent parts remain provider-free. | Robustness: integration failures are loud without imposing project state on independent UI, and no control does nothing. |
| Part placeholders | One internal `PartPlaceholder`; the connection error is shown once, not per part. | Simplicity: one component and one message. Composability: a host can render its own from the slice hooks. |
| Sidebar section state | Uncontrolled by default with a controlled option; session-only; collapsed content unmounted. | Usability: matches today's sidebar. Composability: a host can drive expansion. |
| Responsive basis | The `ProjectEditor` root's own box: named container queries at today's thresholds, and a root that fills its host's height. `ProjectDocumentHeader` is a container of its own. | Composability: the composition, and a header mounted alone, lay out correctly in any host box. Usability: production is unchanged. |
| Embed styles | One scope class, `.qh-scope`, for typography and the editor token ramp, carried by part roots and by dialog and notification roots themselves; generic dialog selectors are scoped under `.qh-dialog`; tokens, theme class, and reduced-motion rule are documented global exceptions. | Robustness: the embed entry causes no undocumented host style changes or generic-class collisions, and parts look the same in a host as in production. Simplicity: no token renaming or per-part theming. |
| Where host-contract tests live | hub-client harness pages plus one test-only `embed-host.html` entry. | Robustness: the stylesheet contract needs a page without the app's own styles. The playground stays a demo. |

## Phased checklist

### Phase 0 — Characterization and contract baseline

Every test added in this phase passes on the current code, so the phase ends green. Tests for behavior that does not exist yet are written, failing, in the phase that implements it.

- [x] Create a braid epic with phase child strands for this plan before implementation. Record the epic id as `braid.strand` in this file's front matter, set `status: in-progress`, and point `claude-notes/plans/CURRENT.md` at this file.
- [x] Extend `Editor.characterization.test.tsx` and `App.test.tsx` before refactoring to pin route replace/history/anchor behavior, browser back/forward, replay navigation guards, import/drop queues, connection teardown, late-arriving files, and local reclamation failures.
- [x] Add selection characterization tests that pin both current default orders: Editor's `index.qmd` → any `.qmd` → `index.md` → any `.md` → first file, and the provider's `index.qmd` → any `.qmd` → first file, which has no Markdown step. Cover explicit initial selection, missing/deleted files, and late file arrival. Put the provider cases in a passing `src/embed/ProjectProvider.test.tsx` unit suite so the strict unit `src/embed` filter below executes at least one suite from this phase onward.
- [x] Add document/preview characterization coverage for empty projects, images, plain text, diagnostics markers/banners, comments, attribution, slides/thumbnails, branches/compare, replay Monaco/VFS restoration, preview rewriting, and scroll registration.
- [x] Add `SplitFrame` characterization tests for fractions, preset animation, pointer clamping, null slots (no divider when a slot is absent), iframe pointer shielding, and existing cleanup. Add an Editor characterization case proving the current split fraction survives empty, image, plain-text, and source/preview transitions so adoption cannot silently reset it.
- [x] Pin the current fullscreen behavior: the editor pane unmounts on entry and remounts on exit, the preview stays mounted through both, and where focus lands each way.
- [x] Pin the current view-state behavior: cursor, selection, scroll, and folding reset on file switch, branch switch, and fullscreen exit. This is a browser test in `e2e/`, since the unit suites mock Monaco.
- [x] Add file-action characterization tests for create/open, rename current file, delete/fallback, folder moves/conflicts, uploads, imports, editor/window drops, search selection after Monaco remount, and local reclamation. Record which of these currently use `window.confirm` or `alert` and which fail silently, as the baseline that Phase 3 replaces.
- [x] Add a passing `src/embed/ProjectProvider.integration.test.tsx` characterization suite for the current provider host contract, and set `passWithNoTests: false` in both `vitest.config.ts` and `vitest.integration.config.ts`. Keep separate unit and integration `src/embed` filters in the verification matrix so each must execute at least one suite and fails if its filter later becomes empty.
- [x] Run the current hub-client unit/integration suites and the production build to establish a green baseline. Record the existing playground usage inventory in the implementation plan/strand.
- [x] Record that the full `npm run lint -w hub-client` baseline is not currently green and file a follow-up strand for those pre-existing violations. Full lint is not a gate for this plan; Phases 2–3 add a targeted contract-lint gate instead of requiring unrelated lint cleanup.

#### Phase 0 verification

- `npm run test:ci -w hub-client`: 195 unit files with 2,165 tests, 30 integration files with 275 tests, and 48 WASM files with 514 tests passed.
- `npm run build:all -w hub-client`: production build and `check:sw-precache` passed.
- `npm run test:e2e -w hub-client -- e2e/editor-view-state.spec.ts`: six tests passed across Chromium and Firefox, pinning view-state reset on file switch, branch switch, and fullscreen exit.
- `npm run test:e2e -w hub-client -- e2e/search.spec.ts`: two tests passed across Chromium and Firefox, including Monaco selection geometry after search opens a remounted editor.
- `npm run typecheck -w hub-client`: passed.
- An isolated `q2 render --strict` of this plan passed. Rendering through the surrounding notes website also attempted its listing previews and failed on 74 existing `Q-12-13` fallback warnings in unrelated HTML files, with no diagnostic against this plan.
- Targeted ESLint over the changed test/config files: zero errors and one pre-existing `useAutomergeSync` dependency warning in `Editor.characterization.test.tsx`.
- `npm run lint -w hub-client`: the known baseline remains red with 194 errors and 15 warnings; follow-up strand `bd-qx296blv` owns that unrelated cleanup.

#### Phase 0 behavior inventory

The playground's current usage is:

| Demo or page | Hub-client API usage |
| --- | --- |
| `embed` (`EmbedDemo`) | Self-connecting `ProjectProvider`; file toolbar/tree, outline, document, preview, and sync-status parts; `SplitFrame`; `ViewToggleControl`; `ThemeProvider`; `useProject`; `usePreference`; host link adapters |
| `embed3` (`ConnectDemo`) | The same provider and document/file/outline/status parts plus `ProjectHistory`, `ProjectSettings`, `openPrintableDocument`, `Toast`, comments/attribution adapters, and a fullscreen null left slot |
| `desktop` (`DesktopDemo`) | `ProjectProvider`; multiple raw `DocumentEditor` instances; `ProjectPreview`; `ProjectConnectionStatus`; `ProjectSettings`; `ProjectSyncStatus`; `SyncStatusBadge`; `useProject`, including `internals` for active-editor registration; `ThemeProvider`/`useTheme`; icons including `QuartoFolderIcon` |
| Gallery and other playground pages | `QuartoFolderIcon` in the gallery; direct `DocumentEditor`, `PreviewRouter`, `Q2DebugIframe`, `FileTree`, Monaco/intelligence/presence hooks, and runtime services in the canvas and standalone demos |

The file-action feedback baseline that Phase 3 replaces is:

| Action | Current confirmation and failure feedback |
| --- | --- |
| Create file or folder | No native dialog; creation failures use `console.error` only |
| Delete file | `window.confirm` in `FileTree`; delete and local-reclamation failures use `console.error` only, with fallback only after success |
| Delete folder | `window.confirm` in Editor and `useFileActions`; failures use `console.error` only |
| Rename or move file | Failures use both `console.error` and `alert` |
| Move folder | Destination conflicts use `alert`; folder-marker failures use `console.error` only |
| Upload asset | Failures use `console.error` only |
| Sidebar, editor, and window drops | Skipped files use `console.warn`; dropped-folder creation failures use `console.error`; malformed internal editor-drop data is silently caught |
| Import | Pre-validation failures log to the console; conversion and commit outcomes use the import report/rescue UI |

### Phase 1 — Adopt independent primitives

- [x] Write preference synchronization and render tests for `ProjectSettings`, then replace Editor's direct `SettingsTab` wiring with it.
- [x] Write a test that a stale `qh-view-mode` value of `markup` or `preview` still yields the normal split layout. Once it fails as expected, retire the strip view modes: delete `ViewModeContext` and its mounts, the `view-mode-*` classes and CSS, `MarkdownSummary`, and the two strip harness pages with their viewport-matrix rows. Clear the `qh-view-mode` key on load, and remove the leftover `qh-view-mode` seed from `e2e/q2-preview-click-to-editor-scroll.spec.ts`.
- [x] Write failing `SplitFrame` tests for pane and divider class hooks, clamped `defaultFraction` initialization, and a clamped `setFraction`, then generalize the component: add the class hooks needed by the production styles, keep slots presence-only, clamp both inputs, and preserve preset feedback and existing drag semantics.
- [x] Write failing divider keyboard tests: the tab stop; percent-valued `aria-valuenow`/`aria-valuemin`/`aria-valuemax` with exact 15/50/85 cases; `useId`-backed `aria-controls` ids that remain unique with two frames on one page; Arrow resizing in five-point steps, including a step from a non-whole dragged fraction that rounds the target to a whole percent; Home/End clamping; `onFractionChange` on keyboard moves; and a handled key not reaching a `window` keydown listener. Then implement the split divider keyboard contract in `SplitFrame`, with the focus ring styled from tokens. Add `SplitFrame` to the `#/dev/gallery` page with its divider focus state.
- [x] Write failing `pointercancel`, lost-pointer-capture, and unmount-during-drag tests proving dragging state and iframe shielding are cleared, then implement that cleanup.
- [x] Replace Editor's divider/fraction implementation with `SplitFrame`, passing `null` for the absent slot in plain-text and fullscreen layouts. Use the class hooks to preserve `.pane-divider` and the other stable layout selectors, mirror the latest fraction outside conditionally mounted content so remounts preserve it, and keep the preview mounted across the fullscreen toggle.
- [x] Write failing tests for the fullscreen focus contract, replacing the Phase 0 focus assertions while retaining its mount/unmount pins, then implement it. On entry, focus moves into the preview frame for a framed preview (including `revealjs`, `q2-preview`, and hosted local-editor `q2-slides`) and to the exit button for an unframed one (hub `q2-slides`). Left and Right Arrow change slides at once in both deck formats, and reveal steps through fragments. Shift+Tab from the frame reaches the exit button. The preview is not remounted. On exit, focus returns to the header's fullscreen button. The frame cases are browser tests in `e2e/` and `e2e-local-editor/` (the sandboxed frame), including explicit proof that hosted local-editor `q2-slides` takes frame focus, since jsdom does not move focus into a frame.
- [x] Run focused split/layout tests plus existing `files-header`, accessibility, and responsive harness browser tests. In a real browser, tab to the divider and resize the split from the keyboard, enter and leave fullscreen from the keyboard, and present a `revealjs` deck in fullscreen with the arrow keys; record the intentional tab-stop and focus changes.

#### Phase 1 verification

- `npm run test:ci -w hub-client`: all unit, integration, and WASM suites passed; the integration and WASM totals were 30 files with 275 tests and 48 files with 514 tests.
- `npm run build:all -w hub-client`: production build and `check:sw-precache` passed. `npm run build -w component-playground` also passed without demo source changes.
- `npm exec --workspace=hub-client -- playwright test e2e/fullscreen-preview-focus.spec.ts`: six tests passed across Chromium and Firefox. The browser drove framed and unframed fullscreen entry and exit, Shift+Tab back to the exit button, header focus restoration, reveal fragments and horizontal slides, and hub `q2-slides` arrow navigation.
- `Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run build:editor-profiles -w hub-client` followed by the same environment with `npm run test:e2e:local-editor -w hub-client -- e2e-local-editor/fullscreen-preview-focus.chromium.spec.ts`: the profile builds and browser test passed, explicitly proving that hosted local-editor `q2-slides` takes sandbox-frame focus and navigates with the arrow keys.
- `npm exec --workspace=hub-client -- playwright test --config playwright.harness.config.ts --project=chromium e2e/gallery-states-a11y.harness.spec.ts e2e/baseline-a11y.harness.spec.ts e2e/viewport-matrix.harness.spec.ts`: 123 tests passed. The gallery check observed the focused divider's visible outline and its `aria-valuenow` changing from 50 to 55 with ArrowRight.
- `npm exec --workspace=hub-client -- playwright test e2e/files-header.spec.ts e2e/accessibility.spec.ts`: ten existing regression tests passed across Chromium and Firefox.
- The intentional accessibility changes were inspected in real browsers: the divider is a new tab stop with a token-styled focus ring, fullscreen entry focuses the preview (or the exit button when unframed), and exiting restores the header button. The preview remains mounted throughout the fullscreen transition.

### Phase 2 — Introduce the controlled project session

- [x] Write failing tests proving controlled mode performs no connect/disconnect or `setSyncHandlers` registration, while self-connecting host mode retains its current connection behavior.
- [x] Refactor `ProjectProvider` into a controlled session core with a self-connecting outer path for hosts. Use a discriminated props contract or separate internal components so hooks never conditionally activate two connection owners.
- [x] Write failing provider tests for the Markdown fallback (`index.md` → any `.md`, ahead of the first file) and for controlled selection; they replace the Phase 0 pin of the provider's old order. Then unify default-file selection and implement controlled/uncontrolled opening with route replace/history/anchor intent, binary/image guards, deletion fallback, and one replay policy.
- [x] Write failing identity-aware Monaco registration and callback-composition tests: stale cleanup must not clear a newer editor, readiness must derive from the registered instance, and host callbacks must compose without disabling provider updates.
- [x] Implement identity-aware Monaco registration and callback composition to make those tests pass.
- [x] Write failing tests for the editor view state contract, at the two levels it names. Unit tests against a fake editor: the key saved and restored on file switch, branch switch, and fullscreen exit; nothing saved during replay; entries dropped on delete and moved on rename. Browser tests in `e2e/`, replacing the Phase 0 pin: the restored cursor, scroll, and folding; explicit navigation targets win; a state that no longer fits the content; and one scroll-sync update per restore.
- [x] Implement view-state save and restore in the session owner, saving from the live instance inside the identity-aware registration. Keep the map in a ref outside the context value.
- [x] Write failing render-count contract tests for the session slices: typing in `ProjectDocument` re-renders no consumer of the files, selection, presence, or replay slices; a peer cursor move re-renders only presence consumers; a replay scrub step re-renders replay consumers and any preview-output consumers whose discrete rendered results change, but no files, selection, presence, live-content, or unchanged preview-status consumers; a render that changes the AST or diagnostics but not the format, mode, or comment count re-renders no preview-status consumer.
- [x] Split the provider value into the memoized slices with their narrow hooks, keep `useProject()` as the union for hosts, and migrate the existing bound parts and `useFileActions` to the narrow hooks. Add a standalone `lint:embed-contracts` script and ESLint config with a rule that forbids `useProject()` under `hub-client/src/embed`. The config covers `hub-client/src` but enables only the contract rules owned by this plan, so the pre-existing full-lint failures neither block nor hide these rules.
- [x] Wire `npm run lint:embed-contracts -w hub-client` into `.github/workflows/ts-test-suite.yml` and the fail-fast lint leg of `cargo xtask verify` in the same change, so this rule and the Phase 3 `no-alert` rule gate CI rather than only the manual verification matrix.
- [x] Replace `internals` with the internal registration slice and the public `useProjectEditorRegistration` hook; update the playground's `desktop` demo to the hook in this phase, then run `npm run build -w component-playground` and manually inspect that page.
- [x] Move shared preview state into the two preview slices, using internal hooks as needed: format, mode, WASM status, comment count, and the attribution-generating flag into preview status; diagnostics, comments, AST, and the current slide into preview output. Keep the previous status value when a render reports an equal one. Scroll position and scroll-sync callbacks stay in refs and registrations, never React state. Keep one WASM/render path through `PreviewRouter`.
- [x] Mount the controlled provider around the existing Editor and migrate Editor's duplicated selection/editor/replay/preview state while temporarily retaining its layout JSX.
- [x] Verify exactly one sync-handler owner and one replay controller through `App.test.tsx`, provider tests, and hub reconnect/session-loss tests.

#### Phase 2 verification

- `npm run test:ci -w hub-client`: 198 unit files with 2,216 tests, 30 integration files with 276 tests, and 48 WASM files with 514 tests passed. This includes the controlled connection, selection, callback composition, view-state bookkeeping, slice render-count, App lifecycle, and reconnect/session-loss coverage.
- `npm run build:all -w hub-client` and `npm run build -w component-playground`: production builds and `check:sw-precache` passed. `npm run typecheck -w hub-client` and `npm run lint:embed-contracts -w hub-client` also passed.
- `npm exec --workspace=hub-client -- playwright test e2e/editor-view-state.spec.ts --workers=1`: all 12 tests passed in Chromium and Firefox with no retries. The run restored cursor, selection, scroll, and folding after file, branch, and fullscreen transitions; proved search precedence and shortened-content clamping; and observed exactly one source-location scroll-sync lookup per restore.
- `npm run local-dev -w component-playground` plus a headless Chromium driver against `http://127.0.0.1:8080/desktop.html`: two editors were edited alternately and closed in both active orders. The preview followed the remaining editor with no page errors, and the inspected screenshot showed Beta's current content. This caught and fixed a stale editor callback that had overwritten the active session mirror. The servers were stopped afterwards.
- `cargo nextest run -p xtask`: 345 tests passed. `cargo clippy -p xtask --all-targets -- -D warnings`, `cargo xtask lint` (1,884 files), `cargo fmt --check`, and a strict `q2 render` of this plan passed. No snapshot files changed.
- `cargo nextest run --workspace` was attempted but is not green in this checkout: it reached 6,704 passing tests before being interrupted, with two TeX integration failures caused by the local TeX Live 2025 installation lacking `marginfix.sty` and `latex-lab` while the default repository is TeX Live 2026. A global package-repository/package installation was not authorized, so this remains an environment failure rather than a clean full-workspace verification.

### Phase 3 — Unify file actions and adopt file parts

- [x] Write failing parity tests for the current embed action gaps: Pandoc import, import-on-drop, dropped-image insertion, window/editor drops, replay guards, and local reclamation.
- [x] Extend the render-count contract tests to the file parts: typing must not re-render `ProjectFileTree` or `ProjectFileToolbar`, and the search index must not be built while the search dialog is closed. They must fail on the current `useFileActions`.
- [x] Add a hub-client-owned file-action host fixture and a failing selective-host contract test that mounts a controlled `ProjectProvider` under `ThemeProvider`, then `FileActionsProvider` with `ProjectFileToolbar` as its only file-action part. Open a dialog and prove there is exactly one provider-owned dialog queue and notification root. Keep this fixture for the Phase 6 browser suites.
- [x] Promote `useFileActions` into `FileActionsProvider` with one dialog queue and host adapters for imports, navigation, content operations, sharing/opening URLs, and deletion/reclamation. Publish actions with a stable identity that read files, contents, and the editor through refs. The provider always renders its dialogs.
- [x] Port the complete Editor behavior into the shared action layer, except its native dialogs and console-only failures; remove duplicate Editor handlers and dialog state rather than wrapping both implementations.
- [x] Write failing tests for file-action confirmation and failure feedback, with `window.confirm` and `alert` stubbed to throw: delete file and delete folder confirm through `ConfirmDialog`; a failed create, upload, move, or delete shows an inline error and keeps its dialog open; a failed inline rename, drag-move, or drop and a folder-move conflict raise the error notification; skipped dropped files aggregate into one notification; a failed local reclaim shows in the confirm dialog.
- [x] Implement `ConfirmDialog` and the error notification, move the delete confirmation out of `FileTree`, and make the actions return or throw to their dialogs. Add both to `design-system.md` and the `#/dev/gallery` page with their states, so the axe baseline covers them.
- [x] Write failing tests, with `alert` stubbed to throw, that `ProjectTab` shows an inline error when there is no preview to capture and when the screenshot fails. Then replace its two `alert()` calls with the inline error it already uses for a failed export.
- [x] File a follow-up strand, linked to this epic, for the native dialogs left in `ProjectSelector` and `ProjectsHome`. Filed as `bd-hw7rs342`.
- [x] Enable ESLint `no-alert` in `lint:embed-contracts` for all of `hub-client/src`, not for a list of embed files, so that a component composed later cannot bring a native dialog with it. The only exceptions are per-line disables in `ProjectSelector.tsx` and `ProjectsHome.tsx`, each naming the follow-up strand. The rule does not cover `e2e/`.
- [x] Update the two tests that drive the replaced native dialogs, `Editor.characterization.test.tsx` (the `window.confirm` spy) and `e2e-local-editor/reclamation.chromium.spec.ts` (`page.once('dialog')`), to drive the in-app dialogs. Leave `e2e/q2-preview-edit-toggle.spec.ts` alone: its `confirm()` call is a deliberate probe that a popup opened from the preview escaped the sandbox, not a file-action dialog.
- [x] Write failing layout and composition tests for `ProjectFileSidebar`, then add it and adopt `ProjectFileToolbar` and `ProjectFileTree` in production while preserving shell layout, search, pending-match selection, conflict queues, and file menus. Add `ProjectFileSidebar` and any migrated file parts that lack coverage to the gallery in this phase.
- [x] Write failing presentation and capability tests proving `ProjectSyncStatus` forwards `verbose` and `dotPosition` and hides sync UI without the corresponding host capability, then generalize it and render it for project/document status.
- [x] Update every playground demo affected by the new provider requirement or changed file-part API in this phase, including wrapping file-mutation parts in `FileActionsProvider`. Run `npm run build -w component-playground` and manually inspect each changed page; do not defer these migrations to Phase 6.
- [x] Run file sidebar unit/integration/drop/live-update suites and real-browser import, search, navigation, and local durability/reclamation tests.

#### Phase 3 verification

- The new provider parity and feedback tests initially failed as a 25-test suite against the old hook. The final focused run passed all 25, and the Editor characterization suite passed all 62 tests. The selective-host fixture opened one New file dialog with one notification root and no file tree.
- `npm run test:ci -w hub-client`: 205 unit files with 2,260 tests, 30 integration files with 278 tests, and 48 WASM files with 514 tests passed.
- `npm run build:all -w hub-client` and `npm run build -w component-playground`: production builds and `check:sw-precache` passed. `npm run typecheck -w hub-client`, `npm run lint:embed-contracts -w hub-client`, and `npm run lint:css -w hub-client` also passed.
- `npm run test:e2e -w hub-client -- e2e/import-document.spec.ts e2e/search.spec.ts e2e/files-header.spec.ts e2e/accessibility.spec.ts`: 38 tests passed across Chromium and Firefox, exercising picked and dropped imports, mixed upload/import queues, editor and window drops, search selection, navigation, and accessibility.
- `npm run test:harness -w hub-client -- e2e/gallery-states-a11y.harness.spec.ts e2e/baseline-a11y.harness.spec.ts`: 80 tests passed. The new checks covered pending and failed confirmation dialogs and persistent error notifications in both themes; the baseline covered the controlled file sidebar.
- `Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run build:editor-profiles -w hub-client` followed by the same environment with `npm run test:e2e:local-editor -w hub-client -- e2e-local-editor/reclamation.chromium.spec.ts`: both profile builds and two browser tests passed. File deletion used the in-app confirmation and reclaimed unreferenced documents and branch records after reload.
- `npm run local-dev -w component-playground` plus a headless Chromium driver: after creating a project through the playground's New project control, both `embed.html` and `embed3.html` rendered the file tree and preview. Each opened exactly one New file dialog and one notification root, closed the dialog with Escape, and reported no page errors. Screenshots of both dialogs were inspected; the servers were stopped afterwards.
- `cargo xtask lint` passed on 1,884 files, `cargo fmt --check` and `git diff --check` passed, and `cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-09-compose-hub-client-from-playground-components.md` rendered without warnings against this plan. No Rust source or snapshot files changed; the full Cargo workspace suite was not rerun for this TypeScript-only phase.

### Phase 4 — Adopt document, preview, outline, and history parts

- [x] Add failing contract tests for every currently missing `ProjectPreview` callback and for anchor-preserving navigation, diagnostics clearing, editor focus, content rewrite with and without Monaco, and no-op callback removal. Cover unresolved project links in both `ReactPreview` and `Preview`: with `FileActionsProvider` they open the create dialog; without it they render as non-interactive text rather than anchors.
- [x] Add failing `ProjectDocument` callback-composition tests for mount, content, and presence, plus its branches, markers, slide cursor mapping, drop insertion, and replay behavior. Add failing `ProjectOutline` tests for text-only intelligence and slide thumbnails, and failing `ProjectHistory` tests for attribution, comments, preview-editing, generating/disabled state, and `statusSlot` before generalizing those parts.
- [x] Add a hub-client-owned selective-host fixture containing `ThemeProvider` and `ProjectProvider`, with `ProjectDocument` and `ProjectPreview` as its only project parts. Before generalizing those parts, write failing contract tests proving this host needs no `FileActionsProvider`, leaves omitted chrome unmounted, renders unresolved project links as non-interactive text instead of dead anchors, and shows no dead controls. Add the standalone render-count contract here: a part re-renders only when a slice it reads changes, even when its parent re-renders. Keep the fixture for Phase 6.
- [x] Write failing tests for the part-state contract: each bound project-session part mounted with only its required providers renders its labelled placeholder while connecting, on a connection error, and with nothing to show; `ProjectDocument` mounts no Monaco without a file; a part without a required provider throws an error naming it; a part without an optional provider or capability omits the affordance; a throw in one part leaves its siblings rendered. Control cases prove `ProjectSettings` and generic/independent parts render normally without `ProjectProvider` and do not gain connection placeholders.
- [x] Implement the part placeholders and per-part `ErrorBoundary` as each part is adopted, and add the placeholders to the gallery.
- [x] After the standalone render-count tests fail for the unmemoized part, wrap that part in `React.memo` as it is adopted and migrate it to only the slices it needs.
- [x] Generalize and adopt `ProjectDocument`; compose mount/content/presence callbacks and retain branches, markers, slide cursor mapping, drop insertion, and replay behavior.
- [x] Generalize and adopt `ProjectPreview`; route all production callbacks through the project session, implement provider-sensitive unresolved-link rendering in both preview paths, and keep image/plain-text files out of the preview path.
- [x] Extend and adopt `ProjectOutline` with text-only intelligence binding and slide thumbnails.
- [x] Extend and adopt `ProjectHistory` with attribution, comments, preview-editing, generating/disabled state, and `ProjectSyncStatus` in `statusSlot`.
- [x] Run diagnostics, replay, comments, attribution, branches, preview editing, slides, outline, and download/print tests before removing the old wiring.
- [x] Keep replay Monaco/VFS presentation in the single Phase 2 internal controller as the parts are adopted. After the preceding suites pass, delete the remaining old compatibility wiring and prove no duplicate provider/Editor effects remain.
- [x] Add direct `ProjectConnectionStatus` contract and gallery coverage for external-host chrome, but leave generic `ConnectionStatusDialog` independent of project context.
- [x] Update every playground demo affected by the generalized document, preview, outline, or history APIs in this phase. Run `npm run build -w component-playground` and manually inspect each changed page.

#### Phase 4 verification

- The new part and selective-host suites initially failed 36 tests, with 18 passing characterization cases. The final focused run passed all 55 tests, and `Editor.characterization.test.tsx` passed all 62 tests after adoption. A separate missing-artifact-link regression failed before the full-DOM creation fallback was added, then passed with the other nine iframe post-processor tests. Final audit regressions for branch-safe rewrites without Monaco, sandboxed-preview link-policy propagation, and removal of interactive attributes from converted links also failed before their fixes and passed afterwards.
- `npm run test:ci -w hub-client`: 210 unit files with 2,317 tests, 31 integration files with 284 tests, and 48 WASM files with 514 tests passed. The focused preview-renderer runs also passed 16 integration tests and four `Link` unit tests; both preview-renderer typechecks passed.
- `npm run build:all -w hub-client` and `npm run build -w component-playground`: production builds and `check:sw-precache` passed. `npm run typecheck -w hub-client`, `npm run lint:embed-contracts -w hub-client`, and `npm run lint:css -w hub-client` also passed.
- `npm run test:e2e -w hub-client -- e2e/branch-bar.spec.ts e2e/editor-view-state.spec.ts e2e/fullscreen-preview-focus.spec.ts e2e/q2-preview-edit-toggle.spec.ts e2e/q2-preview-render-components-comment.spec.ts e2e/pandoc-download.spec.ts e2e/files-header.spec.ts e2e/accessibility.spec.ts`: 56 tests passed across Chromium and Firefox, covering replay/view state, branch editing and attribution, comments, preview editing, framed and unframed slide navigation, downloads, and accessibility.
- `Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run build:editor-profiles -w hub-client` followed by the same environment with `npm run test:e2e:local-editor -w hub-client -- e2e-local-editor/fullscreen-preview-focus.chromium.spec.ts e2e-local-editor/reclamation.chromium.spec.ts`: both profile contracts passed and all three browser tests passed. The sandbox frame took focus and navigated in fullscreen, and file/project reclamation completed after reload. Sandboxed protocol tests separately proved both `allowCreateDocument` values reach `PreviewRoot`.
- `npm run test:harness -w hub-client -- e2e/gallery-states-a11y.harness.spec.ts e2e/baseline-a11y.harness.spec.ts e2e/download-as.harness.spec.ts`: 105 tests passed. The first run identified a keyboard-inaccessible scroll region in the new connection-status gallery example; making that region focusable and labelled fixed all four failures, and the rerun passed both gallery states and the existing baseline in both themes.
- `npm run local-dev -w component-playground` plus a headless Chromium driver created project `automerge:2WvNMjvXhw91F5LhMMKr3KKrWCsb` and opened `embed.html`, `embed3.html`, and `desktop.html`. All three rendered the editor and preview without page errors. On `embed3`, the host Authors button changed the history control to `Authors overlay on` and visibly enabled attribution in the preview. Screenshots of all three pages were inspected; the servers were stopped afterwards.
- `cargo xtask lint` passed on 1,884 files, `cargo fmt --check` and `git diff --check` passed, and `cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-09-compose-hub-client-from-playground-components.md` rendered without warnings against this plan. No Rust source or snapshot files changed; the full Cargo workspace suite was not rerun for this TypeScript-only phase.

### Phase 5 — Compose the thin project screen

- [x] Extend the Phase 0 characterization coverage of the monolithic Editor for header/sidebar/content/pane behavior, including host-capability matrices for authenticated hub, auth-disabled hub, preview embed, and hosted local editor. Then write failing public-contract tests for each extracted component and the complete `ProjectEditor` before implementing it.
- [x] Extend the hub-client-owned selective-host fixtures with a custom sidebar containing only file tree + settings and with the full composition. Write failing tests that omitted sections and chrome stay unmounted, section order/content are host-controlled, and a file-action dialog works when its provider sits outside every part root.
- [x] Write failing sidebar section contract tests against `SidebarTabs`: disclosure roles, `useId` ids with two sidebars on one page, controlled and uncontrolled expansion, unmounted collapsed content, and a hidden chevron.
- [x] Implement `ProjectHeader`, generic `ProjectSidebar`/`ProjectSidebarSection`, `ProjectDocumentHeader`, `ProjectContent`, `ProjectDocumentPane`, and `ProjectPreviewPane`; declare hub-client's full sidebar through the same section API exposed to hosts, export reusable pieces, and add their gallery coverage.
- [x] Compose `ProjectEditor` from the migrated parts and `SplitFrame`, preserving empty/image/plain-text behavior, the mirrored split fraction across those transitions, responsive drawer, fullscreen, execution chrome, dialogs, banners, selectors, and accessibility. Add the complete composition to the gallery under the axe baseline.
- [x] Write failing browser tests that `ProjectEditor` in a 600px-wide, 500px-tall box on a 1280×800 viewport shows the drawer layout and stays inside the box's height, and that a `ProjectDocumentHeader` mounted alone in a 400px-wide box wraps its bar. Then move the composition to container-based layout: named `@container` rules for `Editor.css`, `TopBars.css`, and `SidebarTabs.css`; a `ResizeObserver`-driven drawer hook; container units; and a root that fills its box, with the viewport height supplied by the application shell. Check the fixed-position descendants and re-run the viewport-matrix harness to confirm the full-viewport layout is unchanged.
- [x] Point the `#/dev/editor-shell*` harness pages at the real `ProjectEditor` over a controlled `ProjectProvider` fixture, and refresh the axe and viewport baselines.
- [x] Replace the Editor child inside Workspace's existing controlled `ProjectProvider` with the new, initially unmemoized `ProjectEditor` and a grouped host-adapter object; do not add a second provider. This makes the real production composition measurable before optimizing it.
- [x] Add a production-composition render-count test through `Workspace` and confirm it fails on unnecessary chrome renders: typing must re-render the document pane, the preview pane, and an expanded `ProjectOutline`, which is derived from the content, but not `ProjectHeader`, `ProjectDocumentHeader`, the `ProjectSidebar` container and its other sections, `ProjectFileTree`, or `ProjectHistory`. `SyncStatusBadge` is not counted: it subscribes to sync state itself and changes with every edit.
- [x] Wrap `ProjectEditor` in `React.memo` and make the grouped adapter object referentially stable so the preceding production render-count test passes.
- [x] Extract `useWorkspaceProjectLifecycle`, leaving Workspace responsible for route selection and application policy rather than document implementation details.
- [x] Delete the old monolithic Editor implementation and duplicate default-selection, split, replay, file-action, and preview wiring. Update the old test seams to target the equivalent public component contracts.
- [x] Update any playground demo affected by composition API changes in this phase, then run `npm run build -w component-playground` and manually inspect each changed page.

#### Phase 5 verification

- The new public component and selective-host suites initially failed at the missing composition modules, and the two `SidebarTabs` regressions failed on duplicate ids before the shared section primitive passed. The focused composition run now passes 86 tests, including all 67 renamed `WorkspaceProjectEditor.characterization.test.tsx` cases. The production render-count test failed on an unnecessary `ProjectHeader` render before the memo boundary and stable host adapters; it now passes with document, preview, and outline updates only. The three container browser contracts initially failed on viewport-driven layout and now pass.
- `npm run test:ci -w hub-client`: 213 unit files with 2,341 tests, 31 integration files with 284 tests, and 48 WASM files with 514 tests passed. This includes 41 App lifecycle tests and the production-composition render-count contract.
- `npm run build:all -w hub-client` and `npm run build -w component-playground`: production builds and `check:sw-precache` passed. `npm run typecheck -w hub-client`, `npm run lint:embed-contracts -w hub-client`, and `npm run lint:css -w hub-client` also passed.
- `npm run test:harness -w hub-client -- e2e/gallery-states-a11y.harness.spec.ts e2e/baseline-a11y.harness.spec.ts e2e/viewport-matrix.harness.spec.ts e2e/project-composition-container.harness.spec.ts --project=chromium --workers=1`: 132 checks passed. The two gallery baseline scans identified new contrast regressions in the document kicker and setting descriptions; token fixes replaced the opacity and muted color rather than changing the baseline. The affected rerun, `npm exec --workspace=hub-client -- playwright test --config playwright.harness.config.ts --project=chromium e2e/baseline-a11y.harness.spec.ts e2e/gallery-states-a11y.harness.spec.ts --grep gallery --workers=1`, passed all 16 checks in both themes. The real `ProjectEditor` harness passed every container, viewport, fullscreen, and interactive gallery check.
- `npm exec --workspace=hub-client -- playwright test e2e/branch-bar.spec.ts e2e/editor-view-state.spec.ts e2e/fullscreen-preview-focus.spec.ts e2e/import-document.spec.ts e2e/search.spec.ts e2e/files-header.spec.ts e2e/accessibility.spec.ts --workers=1`: 58 tests passed across Chromium and Firefox against the real hub, covering branch editing, view-state restoration, fullscreen focus and slides, picked and dropped imports, search, file chrome, and accessibility.
- `npm run local-dev -w component-playground` plus a headless Chromium driver created project `automerge:5wMWWLCVWqructaXn57Jzvs5nFT` and opened `embed.html`, `embed3.html`, and `desktop.html`. Every preview contained the rendered heading "Playground project" and paragraph "Created from the component playground." with no page errors. Screenshots of all three pages were inspected after that content arrived; the servers were stopped afterwards.
- `cargo xtask lint` passed on 1,884 files, `cargo fmt --check` and `git diff --check` passed, and `cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-09-compose-hub-client-from-playground-components.md` rendered without warnings against this plan. No Rust source or snapshot files changed; the full Cargo workspace suite was not rerun for this TypeScript-only phase.

### Phase 6 — Productionize the embed API and verify

- [x] Remove prototype status from the migrated embed API documentation, export all new public components and the session slice hooks from `embed/index.ts`, document `useProject()` as the convenience union that re-renders on any change, and ensure every new reusable component is production-used and covered by tests.
- [x] Complete the hub-client-owned host fixtures started in Phases 3–5: `#/dev/` harness pages over a controlled `ProjectProvider` fixture, and one test-only host entry, `embed-host.html`, added to the build inputs only under `VITE_E2E`, that imports nothing but `src/embed` for self-connecting mode and the stylesheet contract. They are not shipped in the production bundle.
- [x] Using the now-available isolated host entry, write failing host-fixture tests that importing the embed entry leaves the host page's computed `body`, `a`, and `button` styles unchanged in default media settings and does not restyle host elements carrying the collision probes `dialog-header`, `close-btn`, `dialog-content`, or `dialog-actions`. Add a reduced-motion case that pins the deliberately documented global exception. Then apply the embed stylesheet contract: move the element rules of `index.css` to an app-shell stylesheet, scope generic dialog-internal selectors under `.qh-dialog`, scope base typography and the editor token ramp to `.qh-scope`, put the class on the `ModalDialog` and error-notification roots and add it to `ModalDialog`'s portal targets, and document the remaining global effects in the embed entry.
- [x] Audit that every presentational component from the original thirty-component audit and every presentational component added by this plan is on the `#/dev/gallery` page in its states and passes the axe baseline.
- [x] Add real-browser host-contract suites to hub-client's own harness and e2e runs, against those fixtures, covering the full composition and two selective hosts: document + preview only, and a custom sidebar containing only file tree + settings. Assert that omitted sections and chrome stay unmounted, document-only use needs no `FileActionsProvider`, unresolved project links become non-interactive text, and no dead controls remain; a file-tree host gets its dialogs from the provider alone, each bound project-session part shows its placeholder while connecting, the full composition in a narrow host box uses the drawer layout, section order/content are host-controlled, and full-composition editing, file switching, create/search, split dragging, outline, history, and external `ProjectConnectionStatus` chrome still work. Re-run both the standalone-host and production-composition render-count contracts against the final embed surface.
- [x] Wire any new hub-client test script into the relevant CI workflow and the matching `cargo xtask verify` leg in the same change. The CI wiring lint checks only package-level coverage, so manually verify that each new test tier appears in both places; do not rely on that lint to prove tier-level wiring. The playground gets no test script and no CI gate.
- [x] Update the playground demos (`embed`, `embed3`, `desktop`, and any other page that uses a changed API) so each still builds and runs against the final embed surface. `DemoFrame.tsx` imports `hub-client/src/index.css` directly; once the element rules leave that file, import the app-shell stylesheet there so the demo pages keep their page-level styles. Check with `npm run build -w component-playground` and a manual look at each page. Move no demo code into `hub-client`.
- [x] Add a basic preview-embed browser smoke for boot, edit → preview, file navigation/back/reload, host/join propagation, and read-only versus `--allow-edit` behavior.
- [x] Add Phase 6's `hub-client/changelog.md` entry using the same required two-commit workflow applied at every earlier phase boundary; do not use this item to backfill entries that earlier phases omitted.
- [x] Run focused tests after every phase and the full verification matrix below before completion. Commit only at clean, reviewed phase boundaries, with each hub-client implementation commit followed by its changelog companion commit; do not push without explicit approval. The user approved completion with the documented local TeX Live exception below.
- [x] Record exact end-to-end invocations and inspected output in the implementation plan. Completion requires a real browser session, not unit tests alone.

#### Phase 6 verification

- The new stylesheet-isolation, gallery, host-contract, preview-embed, CI-wiring, and selection regressions all failed before their fixes. The final focused browser run passed 74 checks, including selective hosts, narrow containers, style-collision probes, keyboard confirmation, and real Firefox drag selection across soft breaks. The standalone-host and production-composition render-count contracts passed, as did the affected dialog and scope unit tests.
- `npm run test:ci -w hub-client`: 213 unit files with 2,346 tests, 31 integration files with 284 tests, and 48 WASM files with 514 tests passed. `npm run typecheck -w hub-client`, `npm run lint:embed-contracts -w hub-client`, `npm run lint:css -w hub-client`, `npm run build:all -w hub-client`, `npm run build:local-prod -w hub-client`, and `npm run build -w component-playground` passed. The playground gained no test script or CI gate.
- `npm run test:e2e:author-id -w hub-client`: all six authenticated mock-OIDC browser tests passed.
- `cargo xtask verify --e2e --skip-pypi-tests --skip-rust-tests`: custom and targeted lints, formatting, warning-denied Rust compilation and clippy, tree-sitter tests, TypeScript builds, hub-client unit/integration/WASM suites, production builds, 230 ordinary hub browser tests, 357 harness checks, trace-viewer tests, the q2-preview SPA suite, and the real preview-embed build/test ordering passed. The local-editor tier passed 28 of 29 tests; WebKit's smoke failed only because a Google Fonts request returned `no-response`. `Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run test:e2e:local-editor -w hub-client -- e2e-local-editor/smoke.cross-browser.spec.ts --project=webkit` then passed in 5.6 seconds with no code change, so all 29 local-editor contracts have passed.
- `cargo xtask build-hub-client-embed`, `cargo build --bin q2`, and `npm run test:e2e -w q2-preview-spa -- --project=embed`: the rebuilt binary passed all 19 embedded-editor browser tests, including the three new smokes. The browser inspected boot and edit-to-preview rendering, tree switching, in-preview link Back and reload, ephemeral editing without disk writes, `--allow-edit` disk persistence, and bidirectional host/guest edits.
- `npm run local-prod -w hub-client` plus `node "$PA_SCRATCH_DIR/inspect-local-prod.mjs"` drove the auth-disabled production build in two Chromium contexts. Host and invited guest both opened `other.qmd`, each user's edit appeared in both previews, and neither page reported an error. The host and guest screenshots were inspected, including the guest welcome banner; the servers were stopped afterwards.
- `npm run local-dev -w component-playground` plus `node "$PA_SCRATCH_DIR/inspect-playground.mjs"` opened all eight demo pages against a real local hub. The screenshots showed the expected editor, previews, file UI, and page-level styling on every page, including `embed.html`, `embed3.html`, and `desktop.html`, with no page errors; the servers were stopped afterwards.
- `cargo nextest run -p xtask && cargo clippy -p xtask --all-targets -- -D warnings`: all 348 xtask tests and strict clippy passed. `cargo xtask lint`, `cargo fmt --check`, `git diff --check`, and `cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-09-compose-hub-client-from-playground-components.md` also passed. No snapshot files changed.
- The default `python3 -I -m unittest discover -s packaging/pypi/tests` errors in `test_pip_installs_a_working_q2` when the temporary virtual environment's `ensurepip` aborts with `SIGABRT`; `/usr/bin/python3` is too old for the suite's `tarfile.extractall(filter=...)` call. The already-installed `/opt/homebrew/bin/python3 -I -m unittest discover -s packaging/pypi/tests` passed all 26 tests without changing the machine configuration.
- The remaining host-environment limitation is not claimed as green. `cargo nextest run --workspace` reached 6,704 passing tests and failed only `tex_matrix::margin_citations_build_under_each_cite_method` and `tex_matrix::pdf_standard_environment_variable_reaches_the_tex` on the known local TeX Live 2025/2026 mismatch. The run was interrupted during cancellation while only `smoke_all` remained, so the 15,421 unrun tests are not claimed as passing. An isolated scratch TeX tree fixed the direct margin cases but tagged PDF still failed on incompatible 2025 package versions. No global TeX configuration was changed. The user explicitly approved completion with this exception.

## Verification matrix

Preserve behavior in authenticated hub, auth-disabled local-prod hub, `q2 preview --ui editor`, and hosted local-editor modes. At minimum, exercise:

- Default selection and all navigation paths, including anchors, replace versus history, back/forward, create/import/rename/delete, and missing files.
- Empty projects, images, plain text, QMD/Markdown editing, presence, diagnostics, comments, attribution, slides/thumbnails, and scroll sync.
- Editor view state restored after file switch, branch switch, and fullscreen exit, with explicit navigation targets taking precedence; keyboard focus on entering and leaving fullscreen; arrow-key navigation of a `revealjs` deck in fullscreen, in the hub's preview frame and in the local editor's sandboxed frame; hub `q2-slides` focusing the exit button and hosted local-editor `q2-slides` focusing its sandboxed frame.
- Branches/compare, replay transport/scrub/restore, Monaco/VFS restoration, and history chrome.
- File create/upload/move/rename/delete, conflicts, search, document import, sidebar/editor/window drops, and local reclamation.
- In-app delete confirmation from the keyboard (focus trap, Escape, focus return), and a visible error for each file-action failure, including a failed local reclaim.
- Share/open-tab, print/download, execution, responsive sidebar, split presets/dragging/keyboard resizing, fullscreen, and all host capability gates.
- Parts mounted alone in each non-ready state, parts mounted without an optional provider, the full composition in a host box narrower and shorter than the viewport, and a file-action dialog opened from a provider that sits outside every part root, in dark mode.
- A host page whose own `body`, link, button, and generic-class collision-probe styles are unchanged by the embed entry in default media settings, plus a reduced-motion check that pins the documented global exception.
- Standalone host fixtures and the real embedded editor artifact, including two-browser synchronization and the standalone-host and production-composition render-count contracts.

Run the relevant commands from the repository root as phases reach their affected surfaces:

```bash
npm run typecheck -w hub-client
npm run lint:embed-contracts -w hub-client
npm run build -w component-playground
npm test -w hub-client -- src/App.test.tsx src/components/WorkspaceProjectEditor.characterization.test.tsx src/components/SplitFrame.test.tsx
npm test -w hub-client -- src/embed
npm run test:integration -w hub-client -- src/embed
npm run test:ci -w hub-client
npm run build:all -w hub-client
npm run build:local-prod -w hub-client
npm run test:e2e -w hub-client
npm run test:e2e:author-id -w hub-client
npm run test:harness -w hub-client
Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run build:editor-profiles -w hub-client
Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run test:e2e:local-editor -w hub-client
cargo xtask build-hub-client-embed
cargo build --bin q2
npm run test:e2e -w q2-preview-spa -- --project=embed
cargo xtask verify --e2e
```

For manual browser verification, rebuild the actual embedded artifacts before launching them. Inspect the host fixtures and a real `q2 preview --ui editor` session. Launch the auth-disabled local-prod configuration with `npm run local-prod -w hub-client` after its build and smoke edit, file navigation, reload, and two-browser synchronization; stop the servers afterwards. Inspect the authenticated mock-OIDC coverage from `test:e2e:author-id` rather than treating the ordinary auth-disabled E2E run as authenticated evidence. Separately, open the playground's `embed`, `embed3`, and `desktop` demos to confirm they still run; that is a demo check, not acceptance evidence. Record the exact commands, observed DOM/UI behavior, and any inspected rendered output in the completion report.

## Completion criteria

- The production editor composes the same provider and bound parts available to external hosts; there is no parallel Editor implementation.
- Every original playground component has a production consumer or is a documented host-only exception (`ProjectConnectionStatus` and `QuartoFolderIcon`). No component was added to production only to raise the count.
- Every newly added public reusable component is production-used, exported through the embed surface, tested, and on the gallery page where presentational.
- External hosts can use individual parts or a chosen subset of sidebar sections without mounting `ProjectEditor`; provider dependencies are explicit, and omitted UI stays unmounted.
- A bound part mounted with only its required providers has a defined state while connecting, on error, and with nothing to show; a missing required provider is a named error and a missing capability is a hidden affordance, never a dead control. `ProjectSettings` and generic/independent parts remain provider-free and have no connection placeholders.
- `ProjectEditor` lays out by its own box, in width and in height, a dialog looks the same wherever its provider sits, the embed entry causes no undocumented host style changes or generic-class collisions, and every presentational component from the original audit or added by this plan is on the gallery page under the axe baseline.
- Connection, selection, replay, file-action dialogs, preview state, and split behavior each have one implementation and one clear owner.
- The session is read through memoized slices: no component under `hub-client/src/embed` calls `useProject()`, `internals` is not part of the public context type, and the render-count contract tests pass in both a standalone host fixture and the production composition.
- Nothing reachable from the embed entry calls `window.confirm`, `alert`, or `prompt`, and the targeted `lint:embed-contracts` gate enforces `no-alert` across `hub-client/src` with the two application-shell exceptions. `FileTree` holds no confirmation of its own, and every file-action failure is shown to the user.
- `SplitFrame` slots are presence-only, the strip view modes and `ViewModeContext` are gone, and the editor returns to its previous cursor and scroll position after a file switch, branch switch, or fullscreen exit.
- The playground is still a demo: it gained no test suites or CI gate, `hub-client` imports nothing from `q2-demos`, no demo code moved into `hub-client`, and every demo page builds and runs against the final embed surface.
- Workspace contains application orchestration and adapters, not Monaco, replay, preview, file-action, or pane implementation details.
- All runtime modes and behavior-matrix tests pass, production builds succeed, and real-browser output has been inspected.

## Non-goals and risks

- Do not create a second component package or a parallel local-editor UI.
- Do not productionize the playground: no promotion of its Connect-layout or window desktop demos, no tests or CI gate for the package, and no use of it as the embed API's test bed.
- Do not move authentication, collections, invites, runtime repository policy, or project catalogs into generic project components.
- Do not force `ProjectConnectionStatus` into generic dialog chrome.
- Do not redesign the UI beyond the explicitly recorded changes and behavior-preserving layout changes. The recorded changes are the split divider's keyboard path, fullscreen focus handling, editor view-state restoration, removal of the unreachable strip view modes, in-app confirmation and failure feedback for file actions, and inline errors for the project tab's screenshot action.
- Do not add host `confirm`/`notify` adapters, add undo for deletes, or replace the native dialogs in the application shell (`ProjectSelector`, `ProjectsHome`).
- Do not clean up the pre-existing full-lint baseline as part of this plan. The Phase 0 follow-up strand owns that work; only the targeted embed-contract lint is gating here.
- Do not restore undo history across editor remounts, and do not persist view state across page reloads.
- Do not introduce a selector store or timing-based performance budgets; render-count contract tests are the guard.
- Avoid a big-bang replacement: competing global sync handlers, a view-state restore overriding an explicit navigation target, an unstable slice value or adapter object silently defeating the memo boundaries, stale editor cleanup, replay divergence, size containment moving a fixed-position descendant, a component that silently depended on a removed global element rule, and local-editor capability regressions are the primary migration risks.
