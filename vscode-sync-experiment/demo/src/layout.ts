/** Window rectangles for the demo (DM5). All values are screen points. */

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface Layout {
  hostEditor: Rect;
  hostTerminal: Rect;
  guestEditor: Rect;
  guestTerminal?: Rect;
}

/** A display size in points: the full screen size System Settings reports. */
export interface DisplaySize {
  width: number;
  height: number;
}

/** What the demo knows about the screen it places windows on. */
export interface ScreenInfo {
  frame: Rect;
  display: DisplaySize;
  count: number;
  /** True when `osascript` failed and `frame` is the built-in 1920 by 1250 guess. */
  fallback: boolean;
}

/** The smallest display the demo is tuned for (D10): below it the demo warns and still runs. */
export const MIN_DISPLAY = { width: 1440, height: 900 } as const;

/** The height the menu bar takes off the top of a display. */
const MENU_BAR = 30;

/** The visible frame is 1920 by 1250 on a 1920 by 1280 display: the reference that plan 1.2's constants are tuned against. */
const REFERENCE = { width: 1920, height: 1250 } as const;

/** Parse `--display WxH` (an uppercase X and spaces are fine). */
export function parseDisplay(text: string): DisplaySize {
  const m = /^\s*(\d+)\s*[xX]\s*(\d+)\s*$/.exec(text);
  const width = m ? Number(m[1]) : 0;
  const height = m ? Number(m[2]) : 0;
  if (!(width > 0 && height > 0)) throw new Error(`--display needs a size like 1440x900 (WxH, both positive), not '${text}'`);
  return { width, height };
}

/** One sentence when the display is below the floor, otherwise null. */
export function displayWarning(display: DisplaySize): string | null {
  if (display.width >= MIN_DISPLAY.width && display.height >= MIN_DISPLAY.height) return null;
  return `The display is ${display.width} by ${display.height}, below the ${MIN_DISPLAY.width} by ${MIN_DISPLAY.height} the demo is designed for; windows will be small and text may be cramped.`;
}

/** The visible frame of a display: the menu bar takes 30 points off the top (the Dock is not subtracted). */
export function visibleFrameFor(display: DisplaySize): Rect {
  return { left: 0, top: MENU_BAR, width: display.width, height: display.height - MENU_BAR };
}

/** How much larger or smaller than the reference frame this one is: the smaller of the two ratios. */
export function displayScale(frame: Rect): number {
  return Math.min(frame.width / REFERENCE.width, frame.height / REFERENCE.height);
}

/** The browser viewport of a window placed at `rect`. */
export function viewportFor(rect: Rect): { width: number; height: number } {
  return { width: rect.width, height: rect.height };
}

/** Parse the `osascript` output `{count, frame, display}` for screen `index`. */
export function parseScreenJson(stdout: string, index: number): ScreenInfo {
  const j = JSON.parse(stdout.trim()) as { count: number; frame: Rect; display: DisplaySize };
  if (index < 0 || index >= j.count) {
    throw new Error(`--screen ${index} is out of range: this machine has ${j.count} screen${j.count === 1 ? '' : 's'} (0 to ${j.count - 1})`);
  }
  return { frame: j.frame, display: j.display, count: j.count, fallback: false };
}

/** The guess used when the screen cannot be read. */
export function fallbackScreen(): ScreenInfo {
  return { frame: { left: 0, top: MENU_BAR, ...REFERENCE }, display: { width: REFERENCE.width, height: REFERENCE.height + MENU_BAR }, count: 1, fallback: true };
}

/** The details of the `layout` event. */
export function layoutEventDetails(screen: ScreenInfo, index: number, layout: Layout, scale: number) {
  return { screen: index, display: screen.display, visibleFrame: screen.frame, scale, ...layout };
}

/** Two equal columns; in each, editor and terminal split 3:1 (the editor rounds up). */
export function computeLayout(frame: Rect, opts: { guestTerminal: boolean }): Layout {
  const colW = Math.floor(frame.width / 2);
  const editorH = Math.round(frame.height * 0.75);
  const termH = frame.height - editorH;
  const hostEditor = { left: frame.left, top: frame.top, width: colW, height: editorH };
  const hostTerminal = { left: frame.left, top: frame.top + editorH, width: colW, height: termH };
  const rightLeft = frame.left + colW;
  if (!opts.guestTerminal) {
    return { hostEditor, hostTerminal, guestEditor: { left: rightLeft, top: frame.top, width: colW, height: frame.height } };
  }
  return {
    hostEditor,
    hostTerminal,
    guestEditor: { left: rightLeft, top: frame.top, width: colW, height: editorH },
    guestTerminal: { left: rightLeft, top: frame.top + editorH, width: colW, height: termH },
  };
}
