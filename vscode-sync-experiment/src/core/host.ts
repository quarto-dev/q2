/**
 * What the sync core needs from its host (GE-8). The VS Code extension and
 * the headless peer each supply one; the core imports nothing from `vscode`.
 *
 * Deviation from the plan's first sketch: the buffer host *binds* a buffer
 * to a doc (`bind`) instead of exposing `applyReplace`/`onEdit`, because the
 * VS Code binding also owns presence and cursor decorations, which are not
 * the core's business. The text logic itself (diff, splice, echo guard,
 * convergence pass) is shared: `TextBindingCore`.
 */
import type { DocHandle, UrlHeads } from '@automerge/automerge-repo/slim';
import type { Identity } from './presence';
import type { TextDoc } from './text-binding';

/** An `OutputChannel` satisfies this. */
export interface Logger {
  appendLine(line: string): void;
}

/** Disk change events; every path is absolute. */
export interface FileWatcher {
  onChange(cb: (absPath: string) => void): void;
  onCreate(cb: (absPath: string) => void): void;
  onDelete(cb: (absPath: string) => void): void;
  dispose(): void;
}

export interface BufferBinding {
  dispose(): void;
  /** Tell the others on this doc that this peer is leaving it because of a version switch (G25). */
  sendMoved?(): void;
  /** Bring the buffer to the doc's text now (used when a suspended binding resumes). */
  reconcile?(): Promise<void>;
  /** Splice the buffer's difference from the mirror into the document at the mirror's heads (the re-pair, GS-13c-2b). */
  splice?(): Promise<void>;
  /** Bring the buffer to the doc's text even while the gate is closed, and reset the mirror to it (the decision's step 5, GS-15). */
  reset?(): Promise<void>;
  /** Set the mirror to the document's current text and heads, leaving the buffer alone (an owner's row 2 merged the disk, GS-15). */
  resetMirror?(): void;
  /** A detached file (G27): drop local edits and skip remote changes, keeping the handle. */
  setInert?(inert: boolean): void;
  /** The text and heads this binding believes the buffer and the document share (the mirror). */
  mirrorState?(): { text: string; heads: UrlHeads };
}

/** What the sync core asks of a binding it asks the host to create. */
export interface BindHooks {
  /** An accepted local edit batch (the follower counts those that land in a retired doc). */
  onLocalEdit?(): void;
  /** True while the binding must neither send local edits nor write the doc into the buffer (the editor-only gate). */
  suspended?(): boolean;
  /** True while the binding must neither send local edits nor write the doc into the buffer: the file is detached or the buffer is stale (GS-13c-2a). */
  inert?(): boolean;
  /** A local edit event reached an inert binding (a revert of a stale buffer is one): the buffer may be clean now (GS-13c-2b). */
  onInertEdit?(): void;
  /** A peer left this doc for a new version; `name` is that peer's presence name when known (G25). */
  onMoved?(name: string | undefined): void;
}

/** The editor buffers the host has open. A headless host has none. */
export interface BufferHost {
  /** Text of the open buffer for `absPath`, or null when it is not open. */
  getText(absPath: string): string | null;
  /** True when the open buffer has unsaved changes. */
  isDirty(absPath: string): boolean;
  /** Absolute paths of every open buffer. */
  openPaths(): string[];
  onOpen(cb: (absPath: string) => void): void;
  onClose(cb: (absPath: string) => void): void;
  /** A buffer was saved and its disk write finished. Reported only for a clean buffer (`!document.isDirty`). */
  onSave(cb: (absPath: string) => void): void;
  /**
   * Bind the open buffer to `handle` (two-way text sync, plus whatever the
   * host adds, such as cursors). Null when the host cannot bind it.
   */
  bind(absPath: string, handle: DocHandle<TextDoc>, identity: Identity, hooks?: BindHooks): BufferBinding | null;
  /**
   * Discard the buffer's unsaved text and reload it from the disk (the experimental `autoRevertDiscardedBuffers`
   * setting, GS-13c-2c). A real host shows the editor first, because the revert command acts on the active editor.
   * The revert's change event reaches the binding as an ordinary local edit.
   */
  revertBuffer(absPath: string): Promise<void>;
  dispose(): void;
}

export interface Notifier {
  info(message: string, ...actions: string[]): Promise<string | undefined>;
  warn(message: string, ...actions: string[]): Promise<string | undefined>;
  error(message: string, ...actions: string[]): Promise<string | undefined>;
  /** A transient status line; `timeoutMs` omitted keeps it until replaced. */
  status(text: string | null, timeoutMs?: number): void;
}

export interface SyncHost {
  log: Logger;
  watcher: FileWatcher;
  buffers: BufferHost;
  notifier: Notifier;
}
