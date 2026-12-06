import { describe, expect, it } from 'vitest';
import { setupCommands, missingToolAdvice, type Which } from '../../src/setup';

describe('setup (DM10)', () => {
  it('lists the rv sync, rv library, and uv sync invocations with their directories', () => {
    expect(setupCommands({ root: '/r', journal: '/r/journal' })).toEqual([
      { cmd: 'rv', args: ['sync'], cwd: '/r' },
      { cmd: 'rv', args: ['library'], cwd: '/r' },
      { cmd: 'uv', args: ['sync'], cwd: '/r/journal' },
    ]);
  });

  it('prints exact install advice for each missing tool, none when all are present', () => {
    const all: Which = () => true;
    expect(missingToolAdvice(all, '/any/path')).toEqual([]);
    const none: Which = () => false;
    const advice = missingToolAdvice(none, '/x/q2').join('\n');
    expect(advice).toContain('brew install --cask r');
    expect(advice).toContain('rv');
    expect(advice).toContain('brew install uv');
    expect(advice).toContain('cargo build --bin q2');
    const onlyUv: Which = (t) => t !== 'uv';
    expect(missingToolAdvice(onlyUv, '/x/q2')).toHaveLength(1);
  });

  it('names the q2 file and Q2_BINARY when q2 is missing, without blaming PATH', () => {
    const onlyQ2Missing: Which = (t) => t !== 'q2';
    const advice = missingToolAdvice(onlyQ2Missing, '/opt/demo/q2');
    expect(advice).toHaveLength(1);
    expect(advice[0]).toContain('/opt/demo/q2');
    expect(advice[0]).toContain('Q2_BINARY');
    expect(advice[0]).toContain('cargo build --bin q2');
    expect(advice[0]).not.toContain('PATH');
  });

  it('gives no q2 line when q2 is present, for any path', () => {
    expect(missingToolAdvice(() => true, '/any/path')).toEqual([]);
  });
});
