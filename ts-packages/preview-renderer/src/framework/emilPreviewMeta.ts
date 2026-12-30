/**
 * What the preview pipeline leaves in a preview AST's metadata for an
 * emil.js deck (`format: emiljs`, pseudo-format `q2-emiljs`); see
 * `EmiljsPreviewStage` in crates/quarto-core/src/emiljs/stage.rs.
 *
 * Kept apart from the deck component so that hosts can read it without
 * loading emil.js.
 */

import { extractMetaString } from './meta';

/** The metadata key `EmiljsPreviewStage` writes (`PREVIEW_META_KEY`). */
export const EMILJS_PREVIEW_META_KEY = 'emiljs-preview';

/** The entries under the key, or `null` when the document is not a deck. */
export function emilPreviewEntries(meta: unknown): Record<string, unknown> | null {
    if (!meta || typeof meta !== 'object') return null;
    const entry = (meta as Record<string, unknown>)[EMILJS_PREVIEW_META_KEY] as
        | { t?: string; c?: Record<string, unknown> }
        | undefined;
    if (!entry || entry.t !== 'MetaMap' || !entry.c) return null;
    return entry.c;
}

/**
 * The 0-based line of the document each slide starts on (`slide-lines`);
 * `null` when the document is not an emil.js deck or has no source map.
 * Hosts use it to move the deck with the editor's cursor.
 */
export function emilSlideLines(meta: unknown): number[] | null {
    const written = extractMetaString(emilPreviewEntries(meta)?.['slide-lines']);
    if (!written) return null;
    const lines = written.split(',').map((n) => (/^\d+$/.test(n) ? Number.parseInt(n, 10) : NaN));
    return lines.every((n) => Number.isFinite(n)) ? lines : null;
}
