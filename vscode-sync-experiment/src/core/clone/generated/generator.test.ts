/** GS-18c: the generator is deterministic, valid, settles between decisions, and maps every step to a model event. */
import { describe, expect, it } from 'vitest';
import { generate, NO_MODEL_EVENT, SETUP_LENGTH, toModelEvents } from './generate';
import { stepKind } from '../scenario-runner';
import seeds from './seeds.json';

/** GS-1's step kinds (`fixtures.test.ts` in the git-epochs package). */
const KINDS = ['git', 'write', 'remove', 'writeBinary', 'docEdit', 'sync', 'peerRegister', 'peerRelabel', 'fsEvent', 'restart', 'kill', 'bufferOpen', 'bufferType', 'bufferSave', 'bufferClose', 'bufferRevert', 'bufferOverwrite'];
const all = [...seeds.seeds, ...Array.from({ length: 60 }, (_, i) => 1000 + i)];

describe('generate', () => {
  it('is deterministic: one seed, one scenario, byte for byte', () => {
    for (const s of [1, 2, 3, 99]) {
      expect(JSON.stringify(generate(s, { length: 14 }))).toBe(JSON.stringify(generate(s, { length: 14 })));
    }
    expect(JSON.stringify(generate(1))).not.toBe(JSON.stringify(generate(2)));
  });

  it('emits valid scenarios: one kind per step, a kind from the vocabulary, a setup that ends at the setup count', () => {
    for (const s of all) {
      const sc = generate(s, { files: 2, length: 16 });
      expect(sc.peers).toContain('clone');
      expect(sc.setup).toBe(SETUP_LENGTH);
      for (const st of sc.steps) expect(KINDS, `seed ${s}`).toContain(stepKind(st));
      expect(sc.steps.slice(0, SETUP_LENGTH).every((st) => ['git', 'write'].includes(stepKind(st)))).toBe(true);
    }
  });

  it('puts a settle or an ordinary sync between two decisions', () => {
    const trigger = (st: object) => {
      const g = (st as { git?: string[] }).git;
      return !!(('kill' in st) || ('restart' in st) || (g && (['commit', 'switch', 'reset'].includes(g[0]!) || (g[0] === 'stash' && g[1] !== 'pop') || (g[0] === 'checkout' && false))));
    };
    for (const s of all) {
      const body = generate(s, { files: 2, length: 24 }).steps.slice(SETUP_LENGTH);
      let pending = false;
      for (const st of body) {
        if ('sync' in st) pending = false;
        else if (trigger(st)) {
          expect(pending, `seed ${s}: two decisions with no sync between`).toBe(false);
          pending = true;
        }
      }
    }
  });

  it('maps every step kind it emits to a model event, or the kind is on the listed set', () => {
    const emitted = new Set<string>();
    for (const s of all) for (const st of generate(s, { files: 2, length: 24 }).steps.slice(SETUP_LENGTH)) {
      const k = stepKind(st);
      emitted.add(k);
      const ev = toModelEvents(st);
      const label = k === 'git' ? `git:${(st as { git: string[] }).git[0]}` : k;
      if (ev === 'none') expect(NO_MODEL_EVENT as readonly string[], `step kind ${label} has no model event`).toContain(label);
      else expect(ev.length).toBeGreaterThan(0);
    }
    for (const k of ['git', 'write', 'docEdit', 'sync', 'bufferType', 'kill']) expect([...emitted], `the generator never emits ${k}`).toContain(k);
  });
});
