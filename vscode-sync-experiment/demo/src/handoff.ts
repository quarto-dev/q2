/**
 * The handoff key (plan 6.1): `Ctrl-]` (0x1d) typed in the demo's host terminal leaves a running story at the next step
 * boundary and keeps every window for free play. The key is the one the terminal page sends for Ctrl-] (xterm.js sends
 * 0x1d), and the one the noVNC toolbar's Ctrl toggle plus `]` produces.
 *
 * Only keystrokes a page sends reach `onInput`; the demo's own typing (`TerminalServer.type`/`write`) never does, so
 * the story cannot hand itself over.
 */

export const HANDOFF_KEY = '\x1d';

export interface Handoff {
  /** Feed the terminal page's input; returns true when the data was the handoff key (do not forward it to the shell). */
  onInput(data: string): boolean;
  /** Has the key been pressed? Stays true. */
  requested(): boolean;
  /** Resolves when the key has been pressed (at once if it already was). */
  wait(): Promise<void>;
  /** Resolves on the next input that is not the handoff key: the `--pace key` advance. */
  waitKey(): Promise<void>;
  /** The story is over: the key is ordinary input again. */
  end(): void;
}

export function createHandoff(): Handoff {
  let active = true;
  let asked = false;
  const handoffWaiters: (() => void)[] = [];
  const keyWaiters: (() => void)[] = [];
  return {
    onInput(data) {
      if (!active) return false;
      if (data === HANDOFF_KEY) {
        asked = true;
        handoffWaiters.splice(0).forEach((f) => f());
        return true;
      }
      keyWaiters.splice(0).forEach((f) => f());
      return false;
    },
    requested: () => asked,
    wait: () => (asked ? Promise.resolve() : new Promise<void>((r) => handoffWaiters.push(r))),
    waitKey: () => new Promise<void>((r) => keyWaiters.push(r)),
    end() {
      active = false;
    },
  };
}
