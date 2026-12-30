/**
 * An edit made in an emil.js deck (`format: emiljs`), on its way back to the
 * document.
 *
 * The deck in the preview is emil.js's rendering of Markdown that Quarto
 * wrote from the document. emil.js's canvas editor changes that Markdown;
 * the preview posts the deck before and after, with the source map of the
 * render that wrote it (the `emiljs` channel of `PreviewNodeEditPayload`).
 * The reverse pass (`emiljsReverse`, in WASM) turns the three into the
 * document's new text, or says why the edit has no place in the document.
 *
 * This module decides what a host (Quarto Hub, the `q2 preview` app) does
 * with one such edit, apart from either host so that the decision can be
 * tested without a preview.
 */

import type { EmiljsReverseResult } from './wasmRenderer';

export interface EmilDeckEdit {
  sidecar: string;
  oldMarkdown: string;
  newMarkdown: string;
}

export type EmilDeckEditOutcome =
  /** Write `qmd` as the document's new text. */
  | { kind: 'write'; qmd: string }
  /** Do not write. Tell the person why, and put the deck back. */
  | { kind: 'refuse'; message: string };

export interface EmilDeckEditInput {
  edit: EmilDeckEdit;
  /** The document as it is now. */
  liveContent: string;
  /** The document the deck on screen was rendered from. */
  renderedContent: string;
  /** What this editor last wrote for a deck edit, if anything. */
  lastWrite: string | null;
  /** The reverse pass (`emiljsReverse`). May throw. */
  reverse: (qmd: string, sidecar: string, oldMd: string, newMd: string) => EmiljsReverseResult;
}

export const STALE_DOCUMENT_MESSAGE =
  'The document changed while the deck was being edited. Make the edit again.';

export function resolveEmilDeckEdit(input: EmilDeckEditInput): EmilDeckEditOutcome {
  const { edit, liveContent, renderedContent, lastWrite, reverse } = input;
  // The reverse pass answers with the whole new text of the render's
  // snapshot. Written over a document that has moved on, it would undo what
  // moved it. It may be written over the snapshot itself, or over what this
  // editor wrote from the same deck (a second gesture made before the
  // re-render arrived: the deck holds both gestures, so the new text does
  // too). Over anything else, the change is someone else's, and it stays.
  if (liveContent !== renderedContent && liveContent !== lastWrite) {
    return { kind: 'refuse', message: STALE_DOCUMENT_MESSAGE };
  }
  let result: EmiljsReverseResult;
  try {
    result = reverse(renderedContent, edit.sidecar, edit.oldMarkdown, edit.newMarkdown);
  } catch (err) {
    return {
      kind: 'refuse',
      message: `Edit could not be applied: ${err instanceof Error ? err.message : String(err)}`,
    };
  }
  if (!result.success) {
    return { kind: 'refuse', message: result.hint ? `${result.error} ${result.hint}` : result.error };
  }
  return { kind: 'write', qmd: result.qmd };
}
