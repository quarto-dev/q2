/**
 * What the host does with an edit made in an emil.js deck: write the
 * document's new text, or refuse and say why. The reverse pass itself is
 * tested in Rust (crates/quarto-core/src/emiljs/reverse.rs) and against the
 * real wasm in hub-client (src/components/render/emilDeckEdit.wasm.test.ts).
 */
import { describe, it, expect, vi } from 'vitest';
import { resolveEmilDeckEdit, STALE_DOCUMENT_MESSAGE } from './emilDeckEdit';

const edit = { sidecar: '{}', oldMarkdown: 'old', newMarkdown: 'new' };
const accept = (qmd: string) => vi.fn(() => ({ success: true as const, qmd, edits: [] }));

describe('resolveEmilDeckEdit', () => {
  it('writes what the reverse pass answers, computed against the render snapshot', () => {
    const reverse = accept('NEW');
    const outcome = resolveEmilDeckEdit({
      edit,
      liveContent: 'doc',
      renderedContent: 'doc',
      lastWrite: null,
      reverse,
    });
    expect(outcome).toEqual({ kind: 'write', qmd: 'NEW' });
    expect(reverse).toHaveBeenCalledWith('doc', '{}', 'old', 'new');
  });

  it('refuses when someone else changed the document since the render', () => {
    const reverse = accept('NEW');
    const outcome = resolveEmilDeckEdit({
      edit,
      liveContent: 'doc, changed by a collaborator',
      renderedContent: 'doc',
      lastWrite: null,
      reverse,
    });
    expect(outcome).toEqual({ kind: 'refuse', message: STALE_DOCUMENT_MESSAGE });
    // Nothing was computed, so nothing can be written by mistake.
    expect(reverse).not.toHaveBeenCalled();
  });

  it('accepts a second gesture made before the re-render of the first arrived', () => {
    // The document is what the first gesture wrote; the deck on screen, and
    // so the render snapshot, are still from before it.
    const reverse = accept('doc + first + second');
    const outcome = resolveEmilDeckEdit({
      edit,
      liveContent: 'doc + first',
      renderedContent: 'doc',
      lastWrite: 'doc + first',
      reverse,
    });
    expect(outcome).toEqual({ kind: 'write', qmd: 'doc + first + second' });
    expect(reverse).toHaveBeenCalledWith('doc', '{}', 'old', 'new');
  });

  it('passes on the reason for an edit that has no place in the document', () => {
    const outcome = resolveEmilDeckEdit({
      edit,
      liveContent: 'doc',
      renderedContent: 'doc',
      lastWrite: null,
      reverse: () => ({ success: false, error: 'Quarto rewrote this block.', hint: 'Change it in the document.' }),
    });
    expect(outcome).toEqual({
      kind: 'refuse',
      message: 'Quarto rewrote this block. Change it in the document.',
    });
  });

  it('refuses, and does not throw, when the reverse pass fails', () => {
    const outcome = resolveEmilDeckEdit({
      edit,
      liveContent: 'doc',
      renderedContent: 'doc',
      lastWrite: null,
      reverse: () => {
        throw new Error('WASM not initialized');
      },
    });
    expect(outcome).toEqual({ kind: 'refuse', message: 'Edit could not be applied: WASM not initialized' });
  });
});
