import * as A from '@automerge/automerge';
import { describe, expect, it } from 'vitest';
import {
  DISCARD_MAX_AGE_MS,
  createDiscardAggregator,
  discardMarkers,
  discardNotice,
  fresh,
} from './discarded.js';
import * as pkg from './index.js';
import { DISCARD_CHANGE_MESSAGE } from './vocabulary.js';

type D = { n: number };
const NOW = 1_800_000_000_000;
const sec = (ms: number) => Math.floor(ms / 1000);

function base(): A.Doc<D> {
  return A.from<D>({ n: 0 });
}
function mark(doc: A.Doc<D>, message: string | undefined, timeMs?: number): A.Doc<D> {
  return A.change(
    doc,
    { message, time: timeMs === undefined ? undefined : sec(timeMs) } as A.ChangeOptions<D>,
    (d) => {
      d.n += 1;
    },
  );
}

describe('vocabulary constant', () => {
  it('is git:discarded and exported by the index', () => {
    expect(DISCARD_CHANGE_MESSAGE).toBe('git:discarded');
    expect(pkg.DISCARD_CHANGE_MESSAGE).toBe('git:discarded');
    expect(pkg.discardMarkers).toBe(discardMarkers);
  });
});

describe('fresh', () => {
  it('uses a 24 hour cutoff and treats 0, null, undefined and the future as fresh', () => {
    expect(DISCARD_MAX_AGE_MS).toBe(86_400_000);
    expect(fresh(sec(NOW - 23 * 3600_000), NOW)).toBe(true);
    expect(fresh(sec(NOW - 25 * 3600_000), NOW)).toBe(false);
    expect(fresh(0, NOW)).toBe(true);
    expect(fresh(null, NOW)).toBe(true);
    expect(fresh(undefined, NOW)).toBe(true);
    expect(fresh(sec(NOW + 3600_000), NOW)).toBe(true);
  });
});

describe('discardMarkers', () => {
  it('finds a change whose message is exactly git:discarded', () => {
    const d0 = base();
    const d1 = mark(d0, DISCARD_CHANGE_MESSAGE, NOW);
    const r = discardMarkers(d1, A.getHeads(d0), NOW);
    expect(r.hashes).toHaveLength(1);
    expect(r.seen).toEqual(A.getHeads(d1));
  });

  it('ignores ordinary and near-miss messages', () => {
    const d0 = base();
    let d = A.change(d0, (x) => {
      x.n += 1;
    });
    d = mark(d, 'git:discarded-extra', NOW);
    d = mark(d, 'Git:Discarded', NOW);
    expect(discardMarkers(d, A.getHeads(d0), NOW).hashes).toEqual([]);
  });

  it('announces nothing on a fresh load', () => {
    const d1 = mark(base(), DISCARD_CHANGE_MESSAGE, NOW);
    const seen = A.getHeads(d1);
    const d2 = A.change(d1, (x) => {
      x.n += 1;
    });
    const r = discardMarkers(d2, seen, NOW);
    expect(r.hashes).toEqual([]);
    expect(r.seen).toEqual(A.getHeads(d2));
  });

  it('returns every marker of a replayed burst', () => {
    const d0 = base();
    const forks = [1, 2, 3].map(() => mark(A.clone(d0), DISCARD_CHANGE_MESSAGE, NOW));
    let merged = d0;
    for (const f of forks) merged = A.merge(merged, f);
    expect(discardMarkers(merged, A.getHeads(d0), NOW).hashes).toHaveLength(3);
  });

  it('leaves out a stale marker but keeps time 0 and missing time', () => {
    const d0 = base();
    const stale = mark(d0, DISCARD_CHANGE_MESSAGE, NOW - 25 * 3600_000);
    expect(discardMarkers(stale, A.getHeads(d0), NOW).hashes).toEqual([]);
    const young = mark(A.clone(d0), DISCARD_CHANGE_MESSAGE, NOW - 23 * 3600_000);
    expect(discardMarkers(young, A.getHeads(d0), NOW).hashes).toHaveLength(1);
    const zero = A.change(A.clone(d0), { message: DISCARD_CHANGE_MESSAGE, time: 0 }, (x) => {
      x.n += 1;
    });
    expect(discardMarkers(zero, A.getHeads(d0), NOW).hashes).toHaveLength(1);
  });

  it('does not announce history for heads the document lacks, and does not throw', () => {
    const doc = mark(base(), DISCARD_CHANGE_MESSAGE, NOW);
    const other = A.from<D>({ n: 99 });
    const r = discardMarkers(doc, A.getHeads(other), NOW);
    expect(r.hashes).toEqual([]);
    expect(r.seen).toEqual(A.getHeads(doc));
    const bad = discardMarkers(doc, ['not-a-hash'] as A.Heads, NOW);
    expect(bad.hashes).toEqual([]);
    expect(bad.seen).toEqual(A.getHeads(doc));
  });
});

function fakeClock() {
  let now = 0;
  let nextId = 1;
  const timers = new Map<number, { at: number; fn: () => void }>();
  return {
    clock: {
      setTimeout: ((fn: () => void, ms: number) => {
        const id = nextId++;
        timers.set(id, { at: now + ms, fn });
        return id;
      }) as unknown as typeof setTimeout,
      clearTimeout: ((id: number) => {
        timers.delete(id);
      }) as unknown as typeof clearTimeout,
    },
    advance(ms: number) {
      now += ms;
      for (const [id, t] of [...timers]) {
        if (t.at <= now) {
          timers.delete(id);
          t.fn();
        }
      }
    },
  };
}

describe('createDiscardAggregator', () => {
  function setup() {
    const fc = fakeClock();
    const batches: string[][] = [];
    const agg = createDiscardAggregator({
      onBatch: (b) => batches.push(b.documentIds),
      clock: fc.clock,
    });
    return { fc, batches, agg };
  }

  it('dedupes a repeated pair in one window and remembers it afterward', () => {
    const { fc, batches, agg } = setup();
    agg.note('d1', 'h1');
    agg.note('d1', 'h1');
    fc.advance(300);
    expect(batches).toEqual([['d1']]);
    agg.note('d1', 'h1');
    fc.advance(300);
    expect(batches).toHaveLength(1);
  });

  it('gives one document id for two hashes on one document', () => {
    const { fc, batches, agg } = setup();
    agg.note('d1', 'h1');
    agg.note('d1', 'h2');
    fc.advance(300);
    expect(batches).toEqual([['d1']]);
  });

  it('joins two documents in one window and splits across windows', () => {
    const { fc, batches, agg } = setup();
    agg.note('d1', 'h1');
    agg.note('d2', 'h2');
    fc.advance(300);
    expect(batches).toEqual([['d1', 'd2']]);
    agg.note('d3', 'h3');
    fc.advance(300);
    expect(batches).toEqual([['d1', 'd2'], ['d3']]);
  });

  it('restarts the quiet timer on each note', () => {
    const { fc, batches, agg } = setup();
    agg.note('d1', 'h1');
    fc.advance(200);
    agg.note('d2', 'h2');
    fc.advance(200);
    expect(batches).toEqual([]);
    fc.advance(100);
    expect(batches).toEqual([['d1', 'd2']]);
  });

  it('dispose with a pending timer calls nothing', () => {
    const { fc, batches, agg } = setup();
    agg.note('d1', 'h1');
    agg.dispose();
    fc.advance(1000);
    expect(batches).toEqual([]);
  });
});

describe('discardNotice', () => {
  it('chooses the text by count and open document', () => {
    expect(discardNotice(['a'], 'a')).toBe('The project owner discarded uncommitted changes to this file.');
    expect(discardNotice(['a'], 'b')).toBe('The project owner discarded uncommitted changes to 1 file.');
    expect(discardNotice(['a'])).toBe('The project owner discarded uncommitted changes to 1 file.');
    expect(discardNotice(['a', 'b', 'c'], 'a')).toBe(
      'The project owner discarded uncommitted changes to 3 files.',
    );
  });
});
