import { createTypist } from '../../src/typing';
import { afterEach, describe, expect, it } from 'vitest';
import WebSocket from 'ws';
import { mkdtempSync, realpathSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { startTerminalServer, type TerminalServer } from '../../src/terminal-server';

let servers: TerminalServer[] = [];
afterEach(async () => {
  await Promise.all(servers.map((s) => s.close()));
  servers = [];
});
const start = async (o: Partial<Parameters<typeof startTerminalServer>[0]> = {}) => {
  const cwd = realpathSync(mkdtempSync(path.join(tmpdir(), 'ge19-term-')));
  const s = await startTerminalServer({ cwd, env: { DEMO_MARK: 'yes' }, ...o });
  servers.push(s);
  return { s, cwd };
};
const connect = (url: string) =>
  new Promise<{ ws: WebSocket; out: () => string; msgs: any[] }>((resolve, reject) => {
    const ws = new WebSocket(url);
    let out = '';
    const msgs: any[] = [];
    ws.on('message', (d) => {
      const m = JSON.parse(String(d));
      msgs.push(m);
      if (m.type === 'output') out += m.data;
    });
    ws.on('open', () => resolve({ ws, out: () => out, msgs }));
    ws.on('error', reject);
    ws.on('unexpected-response', (_q, r) => reject(new Error(`status ${r.statusCode}`)));
  });
const until = async (f: () => boolean, ms = 8000) => {
  const t = Date.now();
  while (!f()) {
    if (Date.now() - t > ms) throw new Error('timeout');
    await new Promise((r) => setTimeout(r, 25));
  }
};

describe('terminal server (DM2)', () => {
  it('binds to loopback only', async () => {
    const { s } = await start();
    expect(s.host).toBe('127.0.0.1');
    expect(s.url).toMatch(/^ws:\/\/127\.0\.0\.1:\d+\/ws\?token=/);
  });

  it('refuses a connection without the token or with a wrong one', async () => {
    const { s } = await start();
    const bare = s.url.replace(/\?token=.*/, '');
    await expect(connect(bare)).rejects.toThrow(/401|status/);
    await expect(connect(bare + '?token=wrong')).rejects.toThrow(/401|status/);
  });

  it('spawns the shell in the given directory with the demo environment', async () => {
    const { s, cwd } = await start();
    const c = await connect(s.url);
    c.ws.send(JSON.stringify({ type: 'input', data: '(pwd -W 2>/dev/null || pwd); echo mark=$DEMO_MARK\r' }));
    await until(() => c.out().includes(`mark=yes`));
    // Git bash on Windows prints `C:/…` (pwd -W); normalize separators before comparing.
    expect(c.out().replace(/\\/g, '/')).toContain(cwd.replace(/\\/g, '/'));
    c.ws.close();
  });

  it('reports typed command lines', async () => {
    const { s } = await start();
    const lines: string[] = [];
    s.onCommand((l) => lines.push(l));
    const c = await connect(s.url);
    c.ws.send(JSON.stringify({ type: 'input', data: 'echo hi' }));
    c.ws.send(JSON.stringify({ type: 'input', data: '\r' }));
    await until(() => lines.length === 1);
    expect(lines).toEqual(['echo hi']);
    c.ws.close();
  });

  it('never writes a display message to the PTY', async () => {
    const { s } = await start();
    const c = await connect(s.url);
    s.display('\x1b[2;3mCAPTION-NEVER-IN-PTY\x1b[0m');
    c.ws.send(JSON.stringify({ type: 'input', data: 'echo after\r' }));
    await until(() => c.out().includes('after'));
    expect(c.msgs.some((m) => m.type === 'display' && m.data.includes('CAPTION-NEVER-IN-PTY'))).toBe(true);
    expect(c.out()).not.toContain('CAPTION-NEVER-IN-PTY');
    c.ws.close();
  });

  it('types a command the way the scripted driver does and returns when the shell is idle', async () => {
    const { s } = await start();
    const c = await connect(s.url);
    await s.type('echo typed-by-driver', { charDelayMs: 1 });
    await until(() => c.out().includes('typed-by-driver'));
    c.ws.close();
  });

  it('types with a given timing without changing the bytes or the reported line', async () => {
    const { s } = await start();
    const lines: string[] = [];
    s.onCommand((l) => lines.push(l));
    const c = await connect(s.url);
    const text = 'echo ' + 'timed'.repeat(7); // 40 characters: the default pace would take 1.4 s
    const started = Date.now();
    await s.type(text, { timing: { lead: 150, steps: [...text].map((c) => ({ wait: 0, text: c })), beforeEnter: 150 } });
    const took = Date.now() - started;
    expect(took).toBeGreaterThanOrEqual(295);
    expect(took).toBeLessThan(900);
    await until(() => c.out().includes('timedtimedtimed'));
    await until(() => lines.includes(text));
    c.ws.close();
  });

  it('reports the intended line when the plan has a typo and a paste in it', async () => {
    const { s } = await start();
    const lines: string[] = [];
    s.onCommand((l) => lines.push(l));
    const c = await connect(s.url);
    const text = 'echo corrected abcdefghijklmnopqrstuvwxyz0123456789';
    // typoRate 1 forces a slip in the first eligible word; the 36-character token is pasted.
    const typist = createTypist({ baseMs: 1, seed: 3, typoRate: 1 });
    const plan = typist.plan(text);
    expect(plan.steps.some((st) => st.backspace)).toBe(true);
    expect(plan.steps.some((st) => st.paste)).toBe(true);
    await s.type(text, { timing: { ...plan, lead: 0, beforeEnter: 0 } });
    await until(() => c.out().includes('abcdefghijklmnopqrstuvwxyz0123456789'));
    await until(() => lines.includes(text));
    c.ws.close();
  });
});

describe('terminal server input interception (plan 6.1)', () => {
  it('passes the page\'s keystrokes to onInput, and a handler that returns true keeps them from the shell', async () => {
    const { s } = await start({ shell: '/bin/cat' });
    const seen: string[] = [];
    s.onInput((data) => {
      seen.push(data);
      return data === '\x1d';
    });
    const c = await connect(s.url);
    c.ws.send(JSON.stringify({ type: 'input', data: 'ab' }));
    c.ws.send(JSON.stringify({ type: 'input', data: '\x1d' }));
    c.ws.send(JSON.stringify({ type: 'input', data: 'cd\r' }));
    await until(() => c.out().includes('cd'));
    expect(seen).toEqual(['ab', '\x1d', 'cd\r']);
    expect(c.out()).not.toContain('\x1d');
    expect(s.output()).not.toContain('\x1d');
  });

  it('the demo\'s own typing never reaches onInput', async () => {
    const { s } = await start({ shell: '/bin/cat' });
    const seen: string[] = [];
    s.onInput((data) => void seen.push(data));
    await s.type('hello', { charDelayMs: 0 });
    s.write('\x1d');
    expect(seen).toEqual([]);
  });
});
