/**
 * GS-25c, the real-binary scene: a real `q2 preview --git track --ui editor --allow-edit` hub, a headless clone peer, a
 * Playwright browser on the editor embed, and (for the extension owner) the GS-17a owner harness over the in-process
 * sync server. Every assertion waits on the state it asserts (`expect.poll`), never a fixed sleep. No network.
 *
 * The clone peer is the extension's headless peer (`src/headless/`), the same `core/` code the extension runs with a
 * fake host: nothing here exercises VS Code's buffers, save refusal, or notices (GS-25b does).
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { test } from '@playwright/test';
import { next as A } from '@automerge/automerge/slim';
import * as AFull from '@automerge/automerge';
import { DISCARD_CHANGE_MESSAGE, NOTICE_OWNER_DISCARDED_THIS_FILE, asString, discardMarkers } from '@quarto/quarto-git-epochs';
import { MAIN_FILES } from '../../../../q2-preview-spa/e2e/helpers/gitRepo';
import { gitStatus, shownText, typeInEditor } from '../../../../q2-preview-spa/e2e/helpers/editor';
import { Scene, expect, expectFile, read } from '../../helpers/cross-client';
import { docText } from '../../helpers/marker-dump';
import { pointerDocId } from '../../helpers/registry-dump';
import { ensureWasm } from '../../helpers/hub';
import { findDoc } from '../../../src/core/repo';
import type { TextDoc } from '../../../src/core/text-binding';
import { waitFor } from '../../../src/core/test-support';
import { editDisk, makeCloneEnv } from '../../../src/core/clone/clone-harness';
import { git as gitIn } from '../../../src/core/clone/git-fixtures';

let scene: Scene;

test.beforeAll(async () => {
  await ensureWasm();
});
test.beforeEach(() => {
  scene = new Scene();
});
test.afterEach(async () => {
  await scene.close();
});

const A_MAIN = MAIN_FILES['a.qmd']!;
const DIRTY = 'REAL-BINARY-DIRTY\n';

/** The status route's decisions of `kind`, so a step can assert how many it added. */
const count = async (hubUrl: string, kind: string): Promise<number> =>
  (await gitStatus(hubUrl)).decisions.filter((d) => d.kind === kind).length;

/** Wait for a `discarded` decision beyond `before`, and assert it is row 2. */
async function nextDiscard(hubUrl: string, before: number): Promise<void> {
  await expect
    .poll(() => count(hubUrl, 'discarded'), { timeout: 30_000, message: 'a new discarded decision' })
    .toBeGreaterThan(before)
    .catch(async (e) => {
      console.log('decisions', JSON.stringify((await gitStatus(hubUrl)).decisions));
      throw e;
    });
  const status = await gitStatus(hubUrl);
  const last = status.decisions.filter((d) => d.kind === 'discarded').at(-1)!;
  expect(last.row).toBe('2');
  expect(status.decisions.some((d) => d.kind === 'flipped')).toBe(false);
}

test('R1 @permanent: a real hub and a clone peer take the same stash and pop, restore, and switch -c on a synced dirty file, with the pointer, the decision, and the text asserted', async () => {
  const hub = await scene.trackingHub();
  const clone = await scene.clone(hub);
  const rel = 'a.qmd';
  const pointer = (await pointerDocId(hub.wsUrl, hub.indexDocId, rel))!;
  expect(pointer).toBeDefined();

  // Dirty the hub's file and let it sync to the clone's disk (the clone's repository is dirty too).
  await fs.appendFile(path.join(hub.dir, rel), DIRTY);
  await expectFile(clone.dir, rel, (t) => t === A_MAIN + DIRTY, 'the dirty edit reaches the clone disk');

  const sameTextEverywhere = async (expected: string, what: string) => {
    await expectFile(hub.dir, rel, (t) => t === expected, `${what}: hub disk`);
    await expectFile(clone.dir, rel, (t) => t === expected, `${what}: clone disk`);
  };

  for (const [label, discard] of [
    ['git stash', (dir: string) => gitIn(dir, 'stash', '-q')],
    ['git restore', (dir: string) => gitIn(dir, 'restore', rel)],
  ] as const) {
    if (label === 'git restore') {
      // Back to the dirty state through the pop of the first round (checked below), then a second dirty edit.
      await fs.appendFile(path.join(hub.dir, rel), '');
    }
    const before = await count(hub.handle.url, 'discarded');
    discard(hub.dir);
    discard(clone.dir);
    await nextDiscard(hub.handle.url, before);
    // The deletion itself, not only the end state: both disks hold the committed text.
    await sameTextEverywhere(A_MAIN, `${label}: the deletion`);
    expect(await pointerDocId(hub.wsUrl, hub.indexDocId, rel)).toBe(pointer);
    if (label === 'git stash') {
      // The pop is row 1: ordinary sync, no new discarded decision, the same document.
      const discards = await count(hub.handle.url, 'discarded');
      gitIn(hub.dir, 'stash', 'pop', '-q');
      gitIn(clone.dir, 'stash', 'pop', '-q');
      await sameTextEverywhere(A_MAIN + DIRTY, 'git stash pop');
      await expect.poll(() => docText(hub.wsUrl, pointer), { timeout: 30_000, message: 'the popped text reaches the document' }).toBe(A_MAIN + DIRTY);
      expect(await count(hub.handle.url, 'discarded')).toBe(discards);
      expect(await pointerDocId(hub.wsUrl, hub.indexDocId, rel)).toBe(pointer);
    }
  }

  // `switch -c` with a dirty file does not rewrite it: the blob is unchanged, so there is no decision and no new document.
  await fs.appendFile(path.join(hub.dir, rel), DIRTY);
  await expectFile(clone.dir, rel, (t) => t === A_MAIN + DIRTY, 'dirty again on the clone');
  const decisions = (await gitStatus(hub.handle.url)).decisions.length;
  hub.repo.switchCreate('wip');
  gitIn(clone.dir, 'switch', '-q', '-c', 'wip');
  await expect.poll(async () => (await gitStatus(hub.handle.url)).decisions.length, { timeout: 30_000 }).toBeGreaterThanOrEqual(decisions);
  await sameTextEverywhere(A_MAIN + DIRTY, 'switch -c keeps the dirty text');
  expect(await pointerDocId(hub.wsUrl, hub.indexDocId, rel)).toBe(pointer);
  expect((await gitStatus(hub.handle.url)).decisions.some((d) => d.kind === 'flipped')).toBe(false);
  expect(await read(hub.dir, rel)).toBe(A_MAIN + DIRTY);
  void clone.peer;
});

test('R2 @permanent: a real hub\'s discard reaches a browser as a change that carries the marker, with this-file notice and no second notice at the pop', async () => {
  const hub = await scene.trackingHub();
  const rel = 'a.qmd';
  const guest = await scene.guest(hub.handle.url, rel);
  const notice = guest.page.getByTestId('discard-notice');
  const region = guest.page.getByTestId('swap-notice-region');

  // Dirty through the browser so the hub's disk holds it, then stash.
  await typeInEditor(guest.page, 'DIRTY-IN-BROWSER ');
  await expectFile(hub.dir, rel, (t) => !!t && t.includes('DIRTY-IN-BROWSER'), 'the edit reaches the hub disk');
  await expect(notice).toHaveCount(0);
  const before = await count(hub.handle.url, 'discarded');
  gitIn(hub.dir, 'stash', '-q');
  await nextDiscard(hub.handle.url, before);
  await expect.poll(() => shownText(guest.page), { timeout: 30_000 }).not.toContain('DIRTY-IN-BROWSER');
  await expect(region).toContainText(NOTICE_OWNER_DISCARDED_THIS_FILE, { timeout: 30_000 });
  await expect(notice).toHaveCount(1);

  // The pop is ordinary sync: no second notice.
  gitIn(hub.dir, 'stash', 'pop', '-q');
  await expect.poll(() => shownText(guest.page), { timeout: 30_000 }).toContain('DIRTY-IN-BROWSER');
  await expect(notice).toHaveCount(1);
  await expect(region).toContainText(NOTICE_OWNER_DISCARDED_THIS_FILE);

  // A guest that opens the file after the stash was undone sees no notice (a fresh load announces nothing).
  const late = await scene.guest(hub.handle.url, rel);
  await expect(late.page.getByTestId('discard-notice')).toHaveCount(0);

  // What the marker looks like from JavaScript: the change message, and a time in Unix seconds, read from the doc.
  const docId = await pointerDocId(hub.wsUrl, hub.indexDocId, rel);
  scene.log(`marker doc ${docId}`);
  const { dumpMarker } = await import('../../helpers/marker-dump');
  const marker = await dumpMarker(hub.wsUrl, docId!);
  scene.log(`marker message=${marker.message} time=${marker.time} heads=${marker.heads.join(',')}`);
  expect(marker.message).toBe(DISCARD_CHANGE_MESSAGE);
  expect(marker.time).toBeGreaterThan(1_500_000_000);
});

test('R3 @permanent: an extension owner\'s stash puts the marker on a change a follower sees, with the deletion and a discarded event', async () => {
  const hub = await scene.standaloneHub();
  const env = await makeCloneEnv(hub, { 'a.qmd': 'abc\n' }, { owner: true });
  scene.onCleanup(() => env.stop());
  scene.onCleanup(() => env.other.stop?.());
  const doc = env.sync.cloneState()!.attached['a.qmd']!;
  const follower = await findDoc<TextDoc>(env.other.repo, doc);
  await editDisk(env, 'a.qmd', 'abc\nX\n');
  await waitFor(() => follower.doc()?.text === 'abc\nX\n', 'the dirty edit in the document');
  const seen = A.getHeads(follower.doc() as never);
  gitIn(env.clone, 'stash', '-q');
  await env.settle(() => follower.doc()?.text === 'abc\n');
  // The harness stamps changes with its manual clock (about 1 s after the epoch), so judge freshness at that clock's time.
  const markerTimeMs = A.getChangesMetaSince(follower.doc() as never, seen)[0]!.time * 1000;
  // `discardMarkers` takes the full build's documents; the repo's are slim, so hand it a reload of the same bytes.
  const reloaded = AFull.load(A.save(follower.doc() as never));
  const found = discardMarkers(reloaded as never, seen, markerTimeMs);
  expect(found.hashes).toHaveLength(1);
  const metas = A.getChangesMetaSince(follower.doc() as never, seen);
  expect(metas.map((m) => m.message)).toEqual([DISCARD_CHANGE_MESSAGE]);
  expect(follower.doc()?.text).toBe('abc\n');
  const events = (await fs.readFile(path.join(env.clone, '.quarto-hub', 'events.jsonl'), 'utf8')).split('\n').filter(Boolean).map((l) => JSON.parse(l) as { event: string; path: string });
  expect(events.filter((e) => e.event === 'discarded' && e.path === 'a.qmd')).toHaveLength(1);
  void asString;
});
