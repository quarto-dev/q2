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
  /** Edits rejected by the mirror check (a diagnostic for tests and the log). */
  rejectedEdits = 0;
  /** Called for each accepted local edit batch, after it is spliced into the doc. */
  onLocalEditBatch: ((changes: readonly TextChange[]) => void) | null = null;
  /** While true the binding is suspended (the editor-only gate): local edits are dropped and the doc is not written into the buffer. */
  suspended: (() => boolean) | null = null;
  /**
   * A detached file (GE-10, G27): local edits are dropped and remote changes are not applied. The handle stays so the
   * file can be compared with the doc and re-attached.
   */
  inert = false;

  constructor(
    readonly handle: DocHandle<TextDoc>,
    private readonly buffer: BufferText,
  ) {
    this.mirror = handle.doc()?.text ?? '';
    this.mirrorHeads = handle.heads();
  }

  /** The text and heads this binding believes the buffer and the document share. */
  mirrorState(): { text: string; heads: UrlHeads } {
    return { text: this.mirror, heads: this.mirrorHeads };
  }

  get applying(): boolean {
    return this.applyingRemote;
  }

  start(): void {
    this.handle.on('change', this.onChange);
    void this.applyRemote(); // the buffer may lag the doc at bind time
  }

  dispose(): void {
    this.handle.off('change', this.onChange);
  }

  /** Local keystrokes -> Automerge splices. */
  onLocalEdit(changes: readonly TextChange[]): void {
    if (this.applyingRemote || changes.length === 0) return;
    if (this.inert || this.suspended?.()) return; // dropped: the file is detached or the gate is closed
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
    this.mirror = this.handle.doc()?.text ?? expected;
    this.mirrorHeads = this.handle.heads();
    this.onLocalEditBatch?.(changes);
  }

  /** Automerge changes -> buffer. One replace covering the changed span. */
  async applyRemote(): Promise<void> {
    if (this.inert || this.suspended?.()) return; // never write the doc into a buffer that git is rewriting, or a detached one
    const target = this.handle.doc()?.text;
    if (target === undefined) return;
    const targetHeads = this.handle.heads(); // same synchronous step as `target`
    const replace = computeReplace(this.buffer.getText(), target);
    if (!replace) {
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
    this.mirror = target;
    this.mirrorHeads = targetHeads;
    this.afterApply?.();
    // A keystroke that landed mid-apply was dropped by the guard above; if the
    // two sides now disagree, run again so the buffer converges on the doc.
    if (this.buffer.getText() !== (this.handle.doc()?.text ?? '')) void this.applyRemote();
  }
}
