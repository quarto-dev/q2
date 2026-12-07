import { describe, expect, it } from 'vitest';
import { createHandoff, HANDOFF_KEY } from '../../src/handoff';

describe('handoff key (plan 6.1)', () => {
  it('the key is Ctrl-] (0x1d)', () => {
    expect(HANDOFF_KEY).toBe('\x1d');
  });

  it('consumes the key, so it is not forwarded to the shell, and marks the handoff', () => {
    const h = createHandoff();
    expect(h.requested()).toBe(false);
    expect(h.onInput('\x1d')).toBe(true);
    expect(h.requested()).toBe(true);
  });

  it('the handoff key never counts as the advance key', async () => {
    const h = createHandoff();
    let advanced = false;
    void h.waitKey().then(() => (advanced = true));
    h.onInput('\x1d');
    await new Promise((r) => setTimeout(r, 10));
    expect(advanced).toBe(false);
  });

  it('any other input advances a waiting key pace and is forwarded', async () => {
    const h = createHandoff();
    let advanced = false;
    void h.waitKey().then(() => (advanced = true));
    expect(h.onInput(' ')).toBe(false);
    await new Promise((r) => setTimeout(r, 10));
    expect(advanced).toBe(true);
    expect(h.requested()).toBe(false);
  });

  it('wait() resolves when the key is pressed, also when it was pressed earlier', async () => {
    const h = createHandoff();
    const later = h.wait();
    h.onInput('\x1d');
    await later;
    await h.wait();
  });

  it('only the bare key counts: pasted text that contains it is ordinary input', () => {
    const h = createHandoff();
    expect(h.onInput('a\x1db')).toBe(false);
    expect(h.requested()).toBe(false);
  });

  it('after end() the key is ordinary input again', () => {
    const h = createHandoff();
    h.end();
    expect(h.onInput('\x1d')).toBe(false);
    expect(h.requested()).toBe(false);
  });
});
