/**
 * GS-11: the browser receiver of the owner's `git:discarded` change message, on the document the editor shows.
 * Real Automerge documents; a remote change is `A.merge` of a fork that carries the message.
 */
import { describe, it, expect, vi } from 'vitest';
import * as A from '@automerge/automerge';
import { Repo } from '@automerge/automerge-repo';
import { NOTICE_OWNER_DISCARDED_THIS_FILE } from '@quarto/quarto-git-epochs';
import { createDiscardNoticeService } from './discardNotice';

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

const NOW_MS = 1_800_000_000_000;
const NOW_S = NOW_MS / 1000;

type D = { text: string };

function newHandle(repo: Repo, text = 'a') {
  return repo.create<D>({ text });
}

/** Merge into `handle` a remote change with `message` and `time` (Unix seconds). */
function remote(handle: ReturnType<typeof newHandle>, message: string | undefined, time = NOW_S, text = 'x') {
  const forked = A.change(A.clone(handle.doc()), { message, time }, (d: D) => {
    d.text = text + Math.random();
  });
  handle.update((d) => A.merge(d, forked));
}

function setup() {
  const { clock, advance } = fakeClock();
  const svc = createDiscardNoticeService({ clock, now: () => NOW_MS });
  const got: string[] = [];
  svc.onOwnerDiscarded((t) => got.push(t));
  const repo = new Repo();
  return { svc, got, repo, advance };
}

describe('discard notice service', () => {
  it('announces a marker that arrives on the bound handle once', async () => {
    const { svc, got, repo, advance } = setup();
    const h = newHandle(repo);
    svc.bind(h, h.documentId);
    await h.whenReady();
    await Promise.resolve();
    remote(h, 'git:discarded');
    advance(1000);
    expect(got).toEqual([NOTICE_OWNER_DISCARDED_THIS_FILE]);
  });

  it('announces nothing for a marker already in history on a fresh load', async () => {
    const { svc, got, repo, advance } = setup();
    const h = newHandle(repo);
    remote(h, 'git:discarded');
    svc.bind(h, h.documentId);
    await h.whenReady();
    await Promise.resolve();
    remote(h, undefined);
    advance(1000);
    expect(got).toEqual([]);
  });

  it('shows one notice for a burst of three markers merged at once', async () => {
    const { svc, got, repo, advance } = setup();
    const h = newHandle(repo);
    svc.bind(h, h.documentId);
    await h.whenReady();
    await Promise.resolve();
    let forked = A.clone(h.doc());
    for (let i = 0; i < 3; i++) {
      forked = A.change(forked, { message: 'git:discarded', time: NOW_S }, (d: D) => {
        d.text = `v${i}`;
      });
    }
    h.update((d) => A.merge(d, forked));
    advance(1000);
    expect(got).toHaveLength(1);
  });

  it('ignores a marker older than 24 hours and shows one with time 0', async () => {
    const { svc, got, repo, advance } = setup();
    const h = newHandle(repo);
    svc.bind(h, h.documentId);
    await h.whenReady();
    await Promise.resolve();
    remote(h, 'git:discarded', NOW_S - 25 * 3600);
    advance(1000);
    expect(got).toEqual([]);
    remote(h, 'git:discarded', 0);
    advance(1000);
    expect(got).toEqual([NOTICE_OWNER_DISCARDED_THIS_FILE]);
  });

  it('follows a flip: the old handle goes quiet, the new one announces, its history does not', async () => {
    const { svc, got, repo, advance } = setup();
    const oldH = newHandle(repo);
    const newH = newHandle(repo, 'b');
    remote(newH, 'git:discarded'); // already in the new handle's history
    svc.bind(oldH, oldH.documentId);
    await oldH.whenReady();
    await Promise.resolve();
    svc.bind(newH, newH.documentId);
    await newH.whenReady();
    await Promise.resolve();
    remote(oldH, 'git:discarded');
    advance(1000);
    expect(got).toEqual([]);
    remote(newH, 'git:discarded');
    advance(1000);
    expect(got).toEqual([NOTICE_OWNER_DISCARDED_THIS_FILE]);
  });

  it('compares the message strictly', async () => {
    const { svc, got, repo, advance } = setup();
    const h = newHandle(repo);
    svc.bind(h, h.documentId);
    await h.whenReady();
    await Promise.resolve();
    remote(h, undefined);
    remote(h, 'git:discarded ');
    remote(h, 'Git:Discarded');
    remote(h, 'git:other');
    advance(1000);
    expect(got).toEqual([]);
  });

  it('bind(null) unbinds, and the unsubscribe and dispose stop delivery', async () => {
    const { svc, got, repo, advance } = setup();
    const h = newHandle(repo);
    svc.bind(h, h.documentId);
    await h.whenReady();
    await Promise.resolve();
    svc.bind(null);
    remote(h, 'git:discarded');
    advance(1000);
    expect(got).toEqual([]);
    const cb = vi.fn();
    const off = svc.onOwnerDiscarded(cb);
    off();
    svc.bind(h, h.documentId);
    await h.whenReady();
    await Promise.resolve();
    remote(h, 'git:discarded');
    advance(1000);
    expect(cb).not.toHaveBeenCalled();
    svc.dispose();
  });
});
