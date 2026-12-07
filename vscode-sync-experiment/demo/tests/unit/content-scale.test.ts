import { describe, expect, it } from 'vitest';
import { isCompact, stripFontPx, terminalFontPx, terminalRows, vscodeSettings, vscodeZoomLevel } from '../../src/content-scale';
import { computeLayout, displayScale, visibleFrameFor } from '../../src/layout';
import { STRIP_LINES } from '../../src/terminal-page';

describe('content scale (plan 1.2)', () => {
  it('terminal font is 14 at scale 1, grows with the scale, and never drops below a floor', () => {
    expect(terminalFontPx(1)).toBe(14);
    expect(terminalFontPx(1.5)).toBeGreaterThan(terminalFontPx(1));
    expect(terminalFontPx(0.1)).toBeGreaterThanOrEqual(10);
    expect(terminalFontPx(0.1)).toBe(terminalFontPx(0.01));
    expect(Number.isInteger(terminalFontPx(0.83))).toBe(true);
  });

  it('strip font is 12 at scale 1, grows with the scale, and never drops below a floor', () => {
    expect(stripFontPx(1)).toBe(12);
    expect(stripFontPx(1.5)).toBeGreaterThan(stripFontPx(1));
    expect(stripFontPx(0.1)).toBeGreaterThanOrEqual(9);
    expect(stripFontPx(0.1)).toBe(stripFontPx(0.01));
  });

  it('VS Code zoom is 0 at scale 1 and above, negative below, in whole steps', () => {
    expect(vscodeZoomLevel(1)).toBe(0);
    expect(vscodeZoomLevel(1.4)).toBe(0);
    expect(vscodeZoomLevel(0.7)).toBeLessThan(0);
    for (const s of [0.3, 0.5, 0.7, 0.85, 0.95]) expect(Number.isInteger(vscodeZoomLevel(s))).toBe(true);
    expect(vscodeZoomLevel(0.5)).toBeLessThanOrEqual(vscodeZoomLevel(0.9));
  });

  it('at 1440 by 900 the terminal window shows at least 8 rows', () => {
    const frame = visibleFrameFor({ width: 1440, height: 900 });
    expect(frame.height).toBe(870);
    const scale = displayScale(frame);
    const layout = computeLayout(frame, { guestTerminal: true });
    const rows = terminalRows(layout.hostTerminal, terminalFontPx(scale), STRIP_LINES, stripFontPx(scale));
    expect(rows).toBeGreaterThanOrEqual(8);
  });

  it('terminalRows uses ceil(font * 1.2) rows and subtracts the strip', () => {
    const rect = { left: 0, top: 0, width: 700, height: 300 };
    const noStrip = terminalRows(rect, 14, 0, 12);
    const withStrip = terminalRows(rect, 14, 3, 12);
    expect(noStrip).toBeGreaterThan(withStrip);
    // row height ceil(14 * 1.2) = 17; 300 - 8 (padding) = 292; floor(292 / 17) = 17
    expect(noStrip).toBe(17);
  });

  it('vscodeSettings includes window.zoomLevel and keeps the existing keys at scale 1', () => {
    const s = vscodeSettings('host') as Record<string, unknown>;
    expect(s['window.zoomLevel']).toBe(0);
    expect(s['files.autoSave']).toBe('off');
    expect(s['editor.wordWrap']).toBe('on');
    expect(s['quartoHub.userName']).toBe('Myra');
    expect(vscodeSettings('guest', 1)['quartoHub.userName']).toBe('Maurice');
    expect((vscodeSettings('host', 0.7) as Record<string, unknown>)['window.zoomLevel']).toBeLessThan(0);
  });

  it('1440 by 900 is compact, 1920 by 1280 and 1680 by 1050 are not', () => {
    const scale = (w: number, h: number) => displayScale(visibleFrameFor({ width: w, height: h }));
    expect(isCompact(scale(1440, 900))).toBe(true);
    expect(isCompact(scale(1920, 1280))).toBe(false);
    expect(isCompact(scale(1680, 1050))).toBe(false);
  });
});
