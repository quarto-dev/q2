/**
 * Content sizes that scale with the display (plan 1.2). Pure functions with no imports from `demo.ts`, which pulls in
 * playwright and the pty server at import time. `scale` is `displayScale(frame)` from `layout.ts`: 1 on the 1920 by
 * 1250 reference frame, below 1 on smaller displays.
 */
import type { Rect } from './layout';

/** xterm's font size at scale 1, and the least it goes to: below this the text is not legible in a half-width window. */
const TERMINAL_FONT = 14;
const TERMINAL_FONT_FLOOR = 11;

/** The strip's font size at scale 1, and its floor. */
const STRIP_FONT = 12;
const STRIP_FONT_FLOOR = 10;

/** Vertical padding of `#term` (4 px top and bottom) and of `#strip` (3 px each side plus a 1 px border). */
const TERM_PADDING = 8;
const STRIP_PADDING = 7;

/**
 * Below this display scale (about 1500 by 940 and smaller) a half-width browser window is too narrow for editor and
 * preview side by side, so the demo shows one at a time (`Demo.showView`).
 */
export const COMPACT_SCALE = 0.75;

/** True when the display is small enough that the browser editors show only one pane at a time. */
export const isCompact = (scale: number): boolean => scale < COMPACT_SCALE;

/** xterm font size in px. */
export function terminalFontPx(scale: number): number {
  return Math.max(TERMINAL_FONT_FLOOR, Math.round(TERMINAL_FONT * scale));
}

/** The strip's font size in px. */
export function stripFontPx(scale: number): number {
  return Math.max(STRIP_FONT_FLOOR, Math.round(STRIP_FONT * scale));
}

/**
 * VS Code's `window.zoomLevel`: 0 at scale 1 and above; one whole step (about 20 percent smaller) once the display is
 * clearly smaller, two on very small ones. VS Code accepts any number, but whole steps are the ones its UI offers.
 */
export function vscodeZoomLevel(scale: number): number {
  if (scale >= 0.85) return 0;
  return scale >= 0.5 ? -1 : -2;
}

/** How many rows xterm fits in a terminal window of `rect` with a strip of `stripLines` lines (xterm rounds row height up). */
export function terminalRows(rect: Rect, fontPx: number, stripLines: number, stripPx: number): number {
  const rowH = Math.ceil(fontPx * 1.2);
  const strip = stripLines > 0 ? stripLines * 1.35 * stripPx + STRIP_PADDING : 0;
  return Math.max(0, Math.floor((rect.height - TERM_PADDING - strip) / rowH));
}

const VSCODE_SETTINGS = {
  'files.autoSave': 'off',
  'editor.acceptSuggestionOnEnter': 'off',
  'editor.quickSuggestions': { other: false, comments: false, strings: false },
  'editor.suggestOnTriggerCharacters': false,
  'editor.wordBasedSuggestions': 'off',
  'editor.inlineSuggest.enabled': false,
  'editor.wordWrap': 'on',
};

/** Who sits at each side in every preset: cursors and the status show these names, never a random or machine name. */
export const PERSON ={ host: 'Myra', guest: 'Maurice' } as const;

/**
 * VS Code's user settings for one side's window: the shared ones (see the notes in `demo.ts` history: auto save stays
 * off, completion is off because the demo types at a human pace, word wrap is on because the journal's lines are wider
 * than a half-screen editor), `quartoHub.userName` for the cursor label, and the zoom for the display.
 */
export const vscodeSettings = (who: 'host' | 'guest', scale = 1) => ({
  ...VSCODE_SETTINGS,
  'window.zoomLevel': vscodeZoomLevel(scale),
  'quartoHub.userName': PERSON[who],
});
