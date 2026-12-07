import { describe, expect, it } from 'vitest';
import { formatScrollFailure, scanStep, scrollDelta, wheelBursts } from '../../src/scroll';

// A pane 800 px tall starting at y = 100, rows 20 px high.
const pane = { y: 100, height: 800 };
const row = (y: number) => ({ y, height: 20 });

describe('scrollDelta: how far to wheel to bring a row into view (0 means leave the editor alone)', () => {
  it('leaves a row alone while the text it leads into still fits below it (twelve rows of room)', () => {
    expect(scrollDelta(row(300), pane)).toBe(0);
    expect(scrollDelta(row(130), pane)).toBe(0);
    expect(scrollDelta(row(100), pane)).toBe(0);
    expect(scrollDelta(row(660), pane)).toBe(0); // 660 + 12 rows of 20 px = 900, the bottom of the pane
  });

  it('scrolls down when the row is below the pane, or so low that the text after it would be cut off', () => {
    expect(scrollDelta(row(1500), pane)).toBeGreaterThan(0);
    expect(scrollDelta(row(880), pane)).toBeGreaterThan(0);
    expect(scrollDelta(row(700), pane)).toBeGreaterThan(0);
  });

  it('scrolls up when the row is above the pane', () => {
    expect(scrollDelta(row(-400), pane)).toBeLessThan(0);
    expect(scrollDelta(row(60), pane)).toBeLessThan(0);
  });

  it('aims the row at about a fifth of the way down the pane', () => {
    const d = scrollDelta(row(1500), pane);
    expect(1500 - d).toBeCloseTo(100 + 800 * 0.2, 0);
  });

  it('works in a short pane too: near the top there is room, lower down it scrolls', () => {
    const short = { y: 100, height: 300 }; // twelve 20 px rows need 240 px
    expect(scrollDelta(row(110), short)).toBe(0);
    expect(scrollDelta(row(250), short)).toBeGreaterThan(0);
  });

  it('does nothing when the row is not rendered, so there is nothing to measure', () => {
    expect(scrollDelta(null, pane)).toBe(0);
  });

  it('converges: after scrolling by the delta the same row needs no further move', () => {
    for (const y of [1500, 880, 700, 60, -400, 5000]) {
      const d = scrollDelta(row(y), pane);
      expect(scrollDelta(row(y - d), pane)).toBe(0);
    }
  });
});

describe('wheelBursts: a long scroll as one quick burst of small wheel events', () => {
  it('splits a distance into steps no larger than the limit, summing to the distance', () => {
    const steps = wheelBursts(683);
    expect(steps.every((x) => Math.abs(x) <= 40)).toBe(true);
    expect(steps.reduce((a, b) => a + b, 0)).toBe(683);
  });

  it('keeps the sign, so scrolling up is a burst of negative steps', () => {
    const steps = wheelBursts(-130);
    expect(steps.every((x) => x < 0)).toBe(true);
    expect(steps.reduce((a, b) => a + b, 0)).toBe(-130);
  });

  it('is empty for no distance', () => {
    expect(wheelBursts(0)).toEqual([]);
  });
});

describe('scanStep: the distance of one scan gesture, never more than one pane', () => {
  it('uses 0.8 of the pane when the gesture scrolls what was asked', () => {
    expect(scanStep(700, 1)).toBe(560);
  });

  it('shrinks the request when one gesture scrolls farther than asked, so the real distance stays within a pane', () => {
    for (const ratio of [1, 1.5, 3, 10]) {
      const step = scanStep(700, ratio);
      expect(step * ratio).toBeLessThanOrEqual(700);
      expect(step).toBeGreaterThan(0);
    }
  });

  it('never exceeds the pane height whatever the gesture scrolls, and keeps a minimum of 1', () => {
    for (const ratio of [0, -2, Number.NaN, 0.01, 1000]) {
      const step = scanStep(700, ratio);
      expect(step).toBeGreaterThanOrEqual(1);
      if (ratio > 0.01 && ratio <= 700) expect(step * ratio).toBeLessThanOrEqual(700);
    }
    expect(scanStep(0, 1)).toBeGreaterThanOrEqual(1);
  });
});

describe('formatScrollFailure: what the editor showed when a scan found no row', () => {
  const report = formatScrollFailure({
    who: 'host',
    needle: 'humidity.',
    rows: ['Abstract', 'We study the effect of '.padEnd(200, 'x'), 'References'],
    pane: { y: 10, height: 700 },
    offsets: [0, 559, 1118],
  });

  it('names the needle, the editor and the pane box', () => {
    expect(report).toContain('"humidity."');
    expect(report).toContain('host');
    expect(report).toContain('700');
  });

  it('counts the rendered rows and shows the first and last 80 characters of them', () => {
    expect(report).toContain('rows rendered: 3');
    expect(report).toContain('Abstract');
    expect(report).toContain('References');
    expect(report).not.toContain('x'.repeat(100));
  });

  it('lists the scroll offsets, and copes with no rows and no pane', () => {
    expect(report).toContain('0, 559, 1118');
    const empty = formatScrollFailure({ who: 'guest', needle: 'n', rows: [], pane: null, offsets: [] });
    expect(empty).toContain('rows rendered: 0');
    expect(empty).toContain('pane: unknown');
  });
});
