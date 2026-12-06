import { describe, expect, it } from 'vitest';
import {
  computeLayout,
  displayScale,
  displayWarning,
  fallbackScreen,
  layoutEventDetails,
  MIN_DISPLAY,
  parseDisplay,
  parseScreenJson,
  viewportFor,
  visibleFrameFor,
} from '../../src/layout';

describe('layout (DM5)', () => {
  it('the main monitor frame starts below the menu bar', () => {
    expect(visibleFrameFor({ width: 1920, height: 1280 })).toEqual({ left: 0, top: 30, width: 1920, height: 1250 });
  });

  it('with a guest terminal: two columns, editor and terminal split 3:1 in each', () => {
    const l = computeLayout({ left: 0, top: 30, width: 1920, height: 1250 }, { guestTerminal: true });
    expect(l.hostEditor).toEqual({ left: 0, top: 30, width: 960, height: 938 });
    expect(l.hostTerminal).toEqual({ left: 0, top: 968, width: 960, height: 312 });
    expect(l.guestEditor).toEqual({ left: 960, top: 30, width: 960, height: 938 });
    expect(l.guestTerminal).toEqual({ left: 960, top: 968, width: 960, height: 312 });
  });

  it('without a guest terminal the guest editor takes the whole right column', () => {
    const l = computeLayout({ left: 0, top: 30, width: 1920, height: 1250 }, { guestTerminal: false });
    expect(l.guestEditor).toEqual({ left: 960, top: 30, width: 960, height: 1250 });
    expect(l.guestTerminal).toBeUndefined();
  });

  it('honors a screen that is not at the origin (--screen)', () => {
    const l = computeLayout({ left: 1920, top: 0, width: 1000, height: 800 }, { guestTerminal: false });
    expect(l.hostEditor).toEqual({ left: 1920, top: 0, width: 500, height: 600 });
    expect(l.hostTerminal).toEqual({ left: 1920, top: 600, width: 500, height: 200 });
    expect(l.guestEditor).toEqual({ left: 2420, top: 0, width: 500, height: 800 });
  });
});

describe('layout scales with the display (plan 1.1)', () => {
  const frames = [
    { name: '1920x1250 (regression guard)', frame: { left: 0, top: 30, width: 1920, height: 1250 } },
    { name: '1440x870', frame: { left: 0, top: 30, width: 1440, height: 870 } },
    { name: '3840x2160', frame: { left: 0, top: 30, width: 3840, height: 2130 } },
  ];
  for (const { name, frame } of frames) {
    it(`at ${name}: two equal columns, the editor takes 75 percent of the height`, () => {
      const l = computeLayout(frame, { guestTerminal: true });
      expect(l.hostEditor.width).toBe(Math.floor(frame.width / 2));
      expect(l.guestEditor.width).toBe(l.hostEditor.width);
      expect(l.hostEditor.height).toBe(Math.round(frame.height * 0.75));
      expect(l.hostEditor.height + l.hostTerminal.height).toBe(frame.height);
      expect(l.guestTerminal).toBeDefined();
    });
  }

  it('MIN_DISPLAY is 1440 by 900', () => {
    expect(MIN_DISPLAY).toEqual({ width: 1440, height: 900 });
  });

  it('parseDisplay accepts WxH, an uppercase X and spaces', () => {
    expect(parseDisplay('1440x900')).toEqual({ width: 1440, height: 900 });
    expect(parseDisplay('1440X900')).toEqual({ width: 1440, height: 900 });
    expect(parseDisplay(' 1440 x 900 ')).toEqual({ width: 1440, height: 900 });
  });

  it.each(['0x900', '-1440x900', '1440x', '1440', 'axb', '', '1440x0', '1440x900x2'])('parseDisplay rejects %j with a clear message', (bad) => {
    expect(() => parseDisplay(bad)).toThrow(/--display .*WxH/);
  });

  it('displayWarning is null at or above the floor and names both sizes below it', () => {
    expect(displayWarning({ width: 1440, height: 900 })).toBeNull();
    expect(displayWarning({ width: 1920, height: 1080 })).toBeNull();
    for (const d of [{ width: 1366, height: 768 }, { width: 1440, height: 899 }, { width: 1439, height: 900 }]) {
      const w = displayWarning(d)!;
      expect(w).toContain(`${d.width} by ${d.height}`);
      expect(w).toContain('1440 by 900');
      expect(w.split('\n')).toHaveLength(1);
    }
  });

  it('visibleFrameFor takes the 30-point menu bar off the top', () => {
    expect(visibleFrameFor({ width: 1440, height: 900 })).toEqual({ left: 0, top: 30, width: 1440, height: 870 });
    // A 1440 by 900 display meets the floor although its visible frame is shorter than 900.
    expect(displayWarning({ width: 1440, height: 900 })).toBeNull();
  });

  it('displayScale is the smaller of width over 1920 and height over 1250', () => {
    expect(displayScale({ left: 0, top: 30, width: 1920, height: 1250 })).toBe(1);
    expect(displayScale({ left: 0, top: 30, width: 3840, height: 2500 })).toBe(2);
    expect(displayScale({ left: 0, top: 30, width: 1440, height: 870 })).toBeCloseTo(0.696, 3);
    expect(displayScale({ left: 0, top: 30, width: 960, height: 2500 })).toBe(0.5);
  });

  it('the headless viewport of an editor equals its layout rectangle, for both presets', () => {
    const frame = { left: 0, top: 30, width: 1440, height: 870 };
    for (const guestTerminal of [true, false]) {
      const l = computeLayout(frame, { guestTerminal });
      for (const r of [l.hostEditor, l.guestEditor]) expect(viewportFor(r)).toEqual({ width: r.width, height: r.height });
    }
  });

  describe('screen lookup', () => {
    const out = (count: number) =>
      JSON.stringify({ count, frame: { left: 0, top: 30, width: 1440, height: 870 }, display: { width: 1440, height: 900 } });

    it('parseScreenJson returns the screen info', () => {
      expect(parseScreenJson(out(2), 1)).toEqual({
        frame: { left: 0, top: 30, width: 1440, height: 870 },
        display: { width: 1440, height: 900 },
        count: 2,
        fallback: false,
      });
    });

    it('parseScreenJson throws a clear error when the index is out of range', () => {
      expect(() => parseScreenJson(out(1), 1)).toThrow(/--screen 1.*1 screen/);
    });

    it('fallbackScreen is the 1920 by 1250 frame, marked as a fallback', () => {
      const f = fallbackScreen();
      expect(f.frame).toEqual({ left: 0, top: 30, width: 1920, height: 1250 });
      expect(f.fallback).toBe(true);
    });
  });

  it('layoutEventDetails reports the screen, display, frame, scale and every rectangle', () => {
    const screen = parseScreenJson(
      JSON.stringify({ count: 1, frame: { left: 0, top: 30, width: 1440, height: 870 }, display: { width: 1440, height: 900 } }),
      0,
    );
    const layout = computeLayout(screen.frame, { guestTerminal: false });
    const d = layoutEventDetails(screen, 0, layout, displayScale(screen.frame));
    expect(d).toMatchObject({ screen: 0, display: { width: 1440, height: 900 }, visibleFrame: screen.frame, hostEditor: layout.hostEditor, hostTerminal: layout.hostTerminal, guestEditor: layout.guestEditor });
    expect(d.scale).toBeCloseTo(0.696, 3);
  });
});
