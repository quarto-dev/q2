/** A row or a pane, in screen pixels (what Playwright's `boundingBox()` returns). */
export interface Box {
  y: number;
  height: number;
}

/**
 * Rows that must fit below a row for it to count as in view: the text it leads into. A narrow editor soft-wraps every
 * source line into several rows, so a paragraph a few lines long can take eight or nine; asking for only a row or two
 * of room cut the end of it off.
 */
const ROOM_ROWS = 12;
/** Where in the pane a row is aimed when it has to move: a fifth of the way down. */
const TARGET = 0.2;
/** The largest wheel event sent at once. Monaco moves the view by about this much per event however large the delta. */
const WHEEL_STEP = 40;

/**
 * How far to wheel an editor to bring `row` into view; 0 when it is already there, and also when it is not rendered
 * (Monaco draws only the rows in view, so there is nothing to measure). The demo scrolls only when it must: an editor that
 * jumps back and forth is distracting, and every jump is time on camera.
 */
export function scrollDelta(row: Box | null, pane: Box): number {
  if (!row) return 0;
  const room = row.height * ROOM_ROWS;
  if (row.y >= pane.y && row.y + room <= pane.y + pane.height) return 0;
  return Math.round(row.y - (pane.y + pane.height * TARGET));
}

/**
 * A distance as a burst of small wheel events. One large event moves the view by only a little (about 50 px), so a long
 * scroll took dozens of calls with a pause after each; a burst sent in quick succession is one gesture, as a hand on a
 * wheel makes it.
 */
export function wheelBursts(distance: number): number[] {
  const out: number[] = [];
  let left = Math.round(distance);
  while (left !== 0) {
    const step = Math.sign(left) * Math.min(WHEEL_STEP, Math.abs(left));
    out.push(step);
    left -= step;
  }
  return out;
}

/**
 * The distance to request for one scan gesture. `ratio` is how far one gesture actually scrolled the editor per pixel
 * requested, measured from the editor's scroll offset (1 when unmeasured). A browser Monaco can scroll several times what
 * was asked, which steps the scan over the row it is looking for; clamping the real distance to one pane means
 * consecutive views always overlap or touch.
 */
export function scanStep(paneHeight: number, ratio: number): number {
  const r = Number.isFinite(ratio) && ratio > 0 ? Math.max(ratio, 1) : 1;
  const pane = Math.max(1, paneHeight);
  const asked = Math.floor((pane * 0.8) / r);
  return Math.max(1, Math.min(asked, Math.floor(pane / r)));
}

export interface ScrollFailure {
  who: string;
  needle: string;
  /** The text of each row the editor had rendered when the scan gave up. */
  rows: string[];
  pane: Box | null;
  /** The editor's scroll offset after each scan gesture. */
  offsets: number[];
}

const EDGE = 80;

/** A report of what the editor showed when a scan found no row, so the next failure explains itself. */
export function formatScrollFailure(f: ScrollFailure): string {
  const joined = f.rows.join(' | ');
  const shown = joined.length <= EDGE * 2 ? joined : `${joined.slice(0, EDGE)} … ${joined.slice(-EDGE)}`;
  return [
    `scan for ${JSON.stringify(f.needle)} in the ${f.who} editor found no row`,
    `pane: ${f.pane ? `y=${f.pane.y}, height=${f.pane.height}` : 'unknown'}`,
    `rows rendered: ${f.rows.length}`,
    `rows (first and last ${EDGE} characters): ${shown}`,
    `scroll offsets after each gesture: ${f.offsets.join(', ') || 'none'}`,
  ].join('\n');
}
