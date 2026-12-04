/**
 * The vscode-free part of the two-way binding between one text buffer and one
 * Automerge text document (extracted from `Binding`, GE-8): the prefix and
 * suffix diff that turns a remote change into one replace, local edits
 * spliced into the doc, the echo guard, and the convergence pass.
 *
 * The editor side is a `BufferText`: VS Code implements it with a
 * `WorkspaceEdit`, tests with a string.
 */
import { splice, type DocHandle, type UrlHeads } from '@automerge/automerge-repo/slim';

export type TextDoc = { text: string };

export interface BufferText {
  getText(): string;
  /** Replace `[start, end)` (UTF-16 offsets) with `text`. May yield. */
  applyReplace(start: number, end: number, text: string): Promise<void>;
}

/** One content change of an editor event, against the pre-edit text. */
export interface TextChange {
  rangeOffset: number;
  rangeLength: number;
  text: string;
}

export interface Replace {
  start: number;
  end: number;
  text: string;
}

/** The one replace that turns `current` into `target`, or null if equal. */
export function computeReplace(current: string, target: string): Replace | null {
  if (current === target) return null;
  let prefix = 0;
  const max = Math.min(current.length, target.length);
  while (prefix < max && current[prefix] === target[prefix]) prefix++;
  let suffix = 0;
  while (suffix < max - prefix && current[current.length - 1 - suffix] === target[target.length - 1 - suffix]) suffix++;
  return { start: prefix, end: current.length - suffix, text: target.slice(prefix, target.length - suffix) };
}

/** `text` with one editor event's changes applied (offsets against `text`, descending); null if out of range. */
export function applyChanges(text: string, changes: readonly TextChange[]): string | null {
  let out = text;
  for (const c of changes) {
    if (c.rangeOffset < 0 || c.rangeOffset + c.rangeLength > out.length) return null;
    out = out.slice(0, c.rangeOffset) + c.text + out.slice(c.rangeOffset + c.rangeLength);
  }
  return out;
}

export class TextBindingCore {
  /** Set while we write remote changes into the buffer, so they aren't echoed back. */
  private applyingRemote = false;
  private readonly onChange = () => void this.applyRemote();
  /** Called after each remote apply (the VS Code layer redraws cursors). */
  afterApply: (() => void) | null = null;
  /**
   * The text this binding believes the buffer and the doc share (G27): the doc
   * text after the last remote apply or accepted local edit. A local edit is
   * accepted only when the buffer it left behind is this text with that edit
   * applied, i.e. when the pre-edit buffer was this text. Anything else (a
   * reload that arrives late, a buffer rewritten out from under us) must not
   * be spliced into the doc.
   */
  private mirror: string;
  /** The document heads at the moment `mirror` was read (captured in the same synchronous step as the text). */
  private mirrorHeads: UrlHeads;
  /**
   * True from `start()`, when a clean buffer's text differed from the document's, until the buffer is next brought to the
   * document (GS-28a). Such a buffer lags: it was opened on disk text older than the document (a collaborator's edit
   * arrived while the gate was closed, so the disk write waited) and the bind-time pull was skipped. The buffer differs
   * from the mirror, but nobody typed. `splice()` must not carry that difference into the document: it would delete
   * the document's newer text.
   */
  private lagging = false;
  /** True while the buffer holds unsaved text: a dirty buffer that differs from the document differs because of the user's typing, not because it lags. */
  isBufferDirty: (() => boolean) | null = null;
  /** Edits rejected by the mirror check (a diagnostic for tests and the log). */
  rejectedEdits = 0;
  /** Called for each accepted local edit batch, after it is spliced into the doc. */
  onLocalEditBatch: ((changes: readonly TextChange[]) => void) | null = null;
  /** While true the binding is suspended (the editor-only gate): local edits are dropped and the doc is not written into the buffer. */
  suspended: (() => boolean) | null = null;
  /** Derived inertness (GS-13c-2a): the file is detached or its buffer is stale. Asked at every edit, so a binding born for a dirty buffer is inert from `start()`. */
  inertHook: (() => boolean) | null = null;
  /** Called when a local edit event is dropped because the binding is inert: a revert of a stale buffer raises one (GS-13c-2b). */
  onInertEdit: (() => void) | null = null;

  constructor(
    readonly handle: DocHandle<TextDoc>,
    private readonly buffer: BufferText,
  ) {
    this.mirror = handle.doc()?.text ?? '';
    this.mirrorHeads = handle.heads();
  }

  private inertNow(): boolean {
    return this.inertHook?.() ?? false;
  }

  /** The text and heads this binding believes the buffer and the document share. */
  mirrorState(): { text: string; heads: UrlHeads } {
    return { text: this.mirror, heads: this.mirrorHeads };
  }

  get applying(): boolean {
    return this.applyingRemote;
  }

  start(): void {
    this.lagging = this.buffer.getText() !== this.mirror && !(this.isBufferDirty?.() ?? false);
    this.handle.on('change', this.onChange);
    void this.applyRemote(); // the buffer may lag the doc at bind time
  }

  dispose(): void {
    this.handle.off('change', this.onChange);
  }

  /** Local keystrokes -> Automerge splices. */
  onLocalEdit(changes: readonly TextChange[]): void {
    if (this.applyingRemote || changes.length === 0) return;
    if (this.inertNow()) {
      this.onInertEdit?.(); // dropped: the file is detached or its buffer is stale; a clean buffer may now be noticed
      return;
    }
    if (this.suspended?.()) return; // dropped: the gate is closed
    const expected = applyChanges(this.mirror, changes);
    if (expected === null || expected !== this.buffer.getText()) {
      this.rejectedEdits++;
      void this.applyRemote(); // reconcile the buffer to the doc by content
      return;
    }
    // An editor reports a single event's changes against the pre-edit text in
    // descending offset order, so applying them sequentially needs no
    // adjustment (the same contract hub-client relies on with Monaco).
    this.handle.change((doc) => {
      for (const c of changes) splice(doc, ['text'], c.rangeOffset, c.rangeLength, c.text);
    });
    this.lagging = false; // an accepted edit means the buffer was the mirror before it
    this.mirror = this.handle.doc()?.text ?? expected;
    this.mirrorHeads = this.handle.heads();
    this.onLocalEditBatch?.(changes);
  }

  /**
   * The re-pair's first step (GS-13c-2b): splice the difference between the mirror's text and the buffer's text into
   * the document at the mirror's heads, as for an ordinary local edit. Bypasses `suspended()`; does nothing while the
   * binding is inert or applying a remote change. The mirror is not advanced: `applyRemote` does that.
   */
  async splice(): Promise<void> {
    if (this.inertNow() || this.applyingRemote || this.lagging) return;
    const replace = computeReplace(this.mirror, this.buffer.getText());
    if (!replace) return;
    this.handle.changeAt(this.mirrorHeads, (doc) => {
      splice(doc, ['text'], replace.start, replace.end - replace.start, replace.text);
    });
  }

  /**
   * Set the mirror (text and heads) to the document's current state without touching the buffer (GS-15): an owner's
   * row 2 merged the disk into the document, so the document's text is now the state the next re-pair splices against.
   */
  resetMirror(): void {
    this.mirror = this.handle.doc()?.text ?? this.mirror;
    this.mirrorHeads = this.handle.heads();
  }

  /** Automerge changes -> buffer. One replace covering the changed span. */
  applyRemote(): Promise<void> {
    return this.pull(false);
  }

  /**
   * Bring the buffer to the document even while the gate is closed (GS-15, the decision's step 5): the decision runs
   * inside the closed gate, and its splice has just put the buffer's typing into the document. Still does nothing for
   * an inert binding.
   */
  resetToDoc(): Promise<void> {
    return this.pull(true);
  }

  private async pull(ignoreSuspended: boolean): Promise<void> {
    if (this.inertNow() || (!ignoreSuspended && this.suspended?.())) return; // never write the doc into a buffer that git is rewriting, or a detached one
    const target = this.handle.doc()?.text;
    if (target === undefined) return;
    const targetHeads = this.handle.heads(); // same synchronous step as `target`
    const replace = computeReplace(this.buffer.getText(), target);
    if (!replace) {
      this.lagging = false;
      this.mirror = target; // our own edit echoing back, or nothing new
      this.mirrorHeads = targetHeads;
      return;
    }

    this.applyingRemote = true;
    try {
      await this.buffer.applyReplace(replace.start, replace.end, replace.text);
    } finally {
      this.applyingRemote = false;
    }
    this.lagging = false;
    this.mirror = target;
    this.mirrorHeads = targetHeads;
    this.afterApply?.();
    // A keystroke that landed mid-apply was dropped by the guard above; if the
    // two sides now disagree, run again so the buffer converges on the doc.
    if (this.buffer.getText() !== (this.handle.doc()?.text ?? '')) void this.pull(ignoreSuspended);
  }
}
