import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { resetRunState } from '../../src/run-state';

// A reused --root (plan 3.3's stable <bundle>/state/<preset>) must start each run clean without losing the expensive parts.
describe('resetRunState', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(path.join(tmpdir(), 'run-state-'));
    for (const d of ['data', 'data-hub', 'data-guest']) {
      mkdirSync(path.join(root, d), { recursive: true });
      writeFileSync(path.join(root, d, 'stale.bin'), 'old project id');
    }
    mkdirSync(path.join(root, 'logs'), { recursive: true });
    writeFileSync(path.join(root, 'logs', 'events.jsonl'), '{"kind":"invariant"}\n');
    mkdirSync(path.join(root, 'rv', 'library'), { recursive: true });
    writeFileSync(path.join(root, 'rv', 'library', 'pkg'), 'x');
    mkdirSync(path.join(root, 'journal', '.venv'), { recursive: true });
    writeFileSync(path.join(root, 'journal', '.venv', 'pyvenv.cfg'), 'x');
  });
  afterEach(() => rmSync(root, { recursive: true, force: true }));

  it('removes data-hub and data-guest and leaves an empty data directory', () => {
    resetRunState(root);
    expect(existsSync(path.join(root, 'data-hub'))).toBe(false);
    expect(existsSync(path.join(root, 'data-guest'))).toBe(false);
    expect(readdirSync(path.join(root, 'data'))).toEqual([]);
  });

  it('empties the event log and touches nothing else', () => {
    resetRunState(root);
    expect(readFileSync(path.join(root, 'logs', 'events.jsonl'), 'utf8')).toBe('');
    expect(readFileSync(path.join(root, 'rv', 'library', 'pkg'), 'utf8')).toBe('x');
    expect(existsSync(path.join(root, 'journal', '.venv', 'pyvenv.cfg'))).toBe(true);
  });

  it('works on a root that has never been used', () => {
    const fresh = path.join(root, 'fresh');
    mkdirSync(fresh);
    resetRunState(fresh);
    expect(readdirSync(path.join(fresh, 'data'))).toEqual([]);
    expect(readFileSync(path.join(fresh, 'logs', 'events.jsonl'), 'utf8')).toBe('');
  });
});
