/**
 * Which hub project the demos open. Kept apart from `hubProject.ts` so the
 * gallery page can read and change it without loading the preview runtime.
 *
 * The project's index doc id is remembered in localStorage; the gallery's
 * hub project widget (`HubProjectWidget.tsx`) changes it. Each demo is a
 * page of its own, so reading it once at module load is enough.
 */

import { isValidAutomergeUrl } from '@automerge/automerge-repo';

// This page's own origin, which the dev server proxies to the hub
// (vite.config.ts). The hub refuses a WebSocket whose Origin differs from
// its Host, and its session cookie is only sent same-site, so the demos
// cannot connect to a hub on another origin directly.
export const SYNC_SERVER_URL = `${window.location.origin.replace(/^http/, 'ws')}/ws`;

/** The project the demos open until another one is chosen. */
export const DEFAULT_INDEX_DOC_ID = 'automerge:2t9ZYdN85oy3ubaoEUrJB6rcpEYc';

/** The file the single-file demos open; a project made by the widget has one. */
export const FILE_PATH = 'a.qmd';

const INDEX_DOC_ID_KEY = 'q2-demo-hub-project-id';

/** `id` as an `automerge:` URL, or null when it is not a document id. */
export function toIndexDocUrl(id: string): string | null {
  const url = `automerge:${id.trim().replace(/^automerge:/, '')}`;
  return isValidAutomergeUrl(url) ? url : null;
}

function rememberedIndexDocId(): string {
  const stored = localStorage.getItem(INDEX_DOC_ID_KEY);
  return (stored === null ? null : toIndexDocUrl(stored)) ?? DEFAULT_INDEX_DOC_ID;
}

/** The project's index doc, as of this page load. */
export const INDEX_DOC_ID = rememberedIndexDocId();

/** Choose the project the demos open from their next page load on. */
export function setIndexDocId(url: string): void {
  if (url === DEFAULT_INDEX_DOC_ID) localStorage.removeItem(INDEX_DOC_ID_KEY);
  else localStorage.setItem(INDEX_DOC_ID_KEY, url);
}
