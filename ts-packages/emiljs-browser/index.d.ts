/**
 * Types for the vendored browser build of emil.js (see README.md): the part
 * of `@emiljs/react`, `@emiljs/core` and `@emiljs/editor` that Quarto's
 * preview uses. Written by hand from emil.js's own declarations at the
 * vendored commit; widen it when the preview uses more.
 */
import type { JSX, ReactNode } from 'react';

/** A parsed deck. Opaque here: it goes from `<Deck onChange>` to `serialize`. */
export interface EmilDeckModel {
  readonly slides: readonly unknown[];
}

export type EmilMode = 'scroll' | 'deck' | 'print';

export interface DeckProps {
  /** Markdown in emil.js's dialect, or a parsed deck. A new value re-seeds the deck. */
  source: string | EmilDeckModel;
  /** Render mode; `scroll` (every slide, one after the other) by default. */
  mode?: EmilMode;
  /** Deck-mode runtime options (transition, autoplay, loop, ...). */
  options?: Record<string, unknown>;
  /** `false` (default) passes raw HTML through. `true` is not available in this build. */
  sanitize?: boolean;
  /** Called with the updated deck after a live edit. */
  onChange?: (deck: EmilDeckModel) => void;
  /** Rendered inside the deck's context, outside its `.emiljs` container. */
  children?: ReactNode;
}

export declare function Deck(props: DeckProps): JSX.Element;

export interface EmilDeckContext {
  deck: EmilDeckModel;
  /** The `.emiljs` root this `<Deck>` rendered, or `null` before first paint. */
  rootEl: HTMLElement | null;
  index: number;
  step: number;
  total: number;
  /** Go to the slide at `index`. */
  go(index: number): void;
  next(): void;
  prev(): void;
  /** Replace one slide's Markdown body. */
  editSlide(index: number, source: string): void;
  /** Merge a patch into one slide's options (`undefined` removes a key). */
  editSlideConfig(index: number, patch: Record<string, unknown>): void;
}

export declare function useEmilDeck(): EmilDeckContext;

export declare function parse(source: string): EmilDeckModel;
export declare function serialize(deck: EmilDeckModel): string;

/**
 * `@emiljs/editor`: the canvas editor's overlays and its text-editing
 * helpers. Untyped here; cast at the point of use.
 */
export declare const editor: Record<string, unknown>;
