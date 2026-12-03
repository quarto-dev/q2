/**
 * Test-only (GS-18c): the invariants of the generated scenarios, as pure functions of a plain `Snapshot`, so a test can
 * feed a hand-built violating snapshot (the checker must be able to fail). `snapshot(env, ...)` extracts one from the
 * clone harness. Unique tokens (`T4`, ...) mark every edit: a token is checked for count, never for position.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { next as A } from '@automerge/automerge/slim';
import { DISCARD_CHANGE_MESSAGE } from '@quarto/quarto-git-epochs';
import { findDoc } from '../../repo';
import type { TextDoc } from '../../text-binding';
import { abs, type CloneEnv } from '../clone-harness';
import { git } from '../git-fixtures';
import { docText } from '../scenario-runner';

export interface FileSnap {
  rel: string;
  /** The attachment's state; null when the file has no attachment. */
  state: 'attached' | 'detached' | 'removed' | null;
  /** The attached document's text, null when none. */
  doc: string | null;
  disk: string | null;
  /** The open buffer's text, null when there is none. */
  buffer: string | null;
  dirty: boolean;
  /** `JSON.stringify` of the attachment's baseline pair key, null when none. */
  baseline: string | null;
  /** The text git holds for the file: HEAD, the other branch, and the stash (token sources outside the document). */
  git: string[];
}

export interface Snapshot {
  files: FileSnap[];
  /** The text of every text document the harness knows (retired, other-branch, and relabeled ones included): a token there is not lost. */
  docs: string[];
  /** The notifier's messages. */
  notices: string[];
  /** Changes that carry `git:discarded`, over every document the harness knows. */
  discardMarkers: number;
  /** `discarded` lines in events.jsonl. */
  discardEvents: number;
  /** Paths the latest decision dropped. */
  dropped: string[];
  decisions: number;
  /** A stable string of the registry (invariant 4 compares it). */
  registry: string;
}

export interface Ctx {
  /** Every token a step added. */
  inserted: string[];
  /** Tokens the model says a discard removed (not a loss). */
  excused: string[];
  owner: boolean;
}

export interface Violation {
  invariant: number;
  message: string;
  /** Set for an excepted case that is printed and not asserted (invariant 6, decision BJ). */
  allowlisted?: string;
}

export const TOKEN = /T\d+/g;
export const tokensOf = (t: string | null): string[] => (t ? (t.match(TOKEN) ?? []) : []);
const fold = (t: string | null) => (t == null ? t : t.replace(/\r\n/g, '\n'));

const inv = (invariant: number, message: string): Violation => ({ invariant, message });

/** Invariants 1, 2, 3, 5, and 7 over a snapshot, with the previous settle's snapshot for the two that compare. */
export function check(s: Snapshot, prev: Snapshot | null, ctx: Ctx, which: readonly number[] = [1, 2, 3, 5, 7]): Violation[] {
  const out: Violation[] = [];
  const want = (n: number) => which.includes(n);

  if (want(1)) {
    for (const d of s.docs) {
      const toks = tokensOf(d);
      const dup = toks.find((t, i) => toks.indexOf(t) !== i);
      if (dup) out.push(inv(1, `token ${dup} appears twice in a document`));
    }
    const somewhere = new Set([...s.docs.flatMap(tokensOf), ...s.files.flatMap((f) => [...tokensOf(f.doc), ...tokensOf(f.disk), ...tokensOf(f.buffer), ...f.git.flatMap(tokensOf)])]);
    for (const t of ctx.inserted) if (!somewhere.has(t) && !ctx.excused.includes(t)) out.push(inv(1, `token ${t} was lost`));
  }

  if (want(2)) {
    for (const f of s.files) {
      if (f.state !== 'attached' || f.doc === null || f.dirty || (f.buffer === null && f.disk === null)) continue;
      // An unbound file: the disk follows the document. A bound file (an open buffer): once the buffer is clean it
      // equals the document, and the disk waits for the save.
      if (f.buffer === null) {
        if (fold(f.disk) !== fold(f.doc)) out.push(inv(2, `${f.rel}: disk ${JSON.stringify(f.disk)} differs from document ${JSON.stringify(f.doc)}`));
      } else if (fold(f.buffer) !== fold(f.doc)) out.push(inv(2, `${f.rel}: buffer ${JSON.stringify(f.buffer)} differs from document ${JSON.stringify(f.doc)}`));
    }
  }

  if (want(3)) {
    if (s.discardMarkers !== s.discardEvents) out.push(inv(3, `${s.discardMarkers} git:discarded changes but ${s.discardEvents} discarded events`));
    if (!ctx.owner && s.discardMarkers > 0) out.push(inv(3, `a clone peer produced ${s.discardMarkers} git:discarded changes`));
  }

  if (want(5) && prev) {
    for (const f of s.files) {
      const before = prev.files.find((p) => p.rel === f.rel);
      if (!before || before.disk === null) continue;
      const known = new Set([...before.git.flatMap(tokensOf), ...tokensOf(before.doc), ...tokensOf(before.buffer)]);
      for (const t of tokensOf(before.disk)) {
        if (known.has(t) || ctx.excused.includes(t)) continue;
        // uncommitted disk text that no document held: it must still be somewhere
        const now = new Set([...s.docs.flatMap(tokensOf), ...tokensOf(f.doc), ...tokensOf(f.disk), ...tokensOf(f.buffer), ...f.git.flatMap(tokensOf)]);
        if (!now.has(t)) out.push(inv(5, `${f.rel}: uncommitted disk text ${t} was overwritten`));
      }
    }
  }

  if (want(7) && prev) {
    for (const rel of prev.dropped) {
      const f = s.files.find((x) => x.rel === rel);
      const before = prev.files.find((x) => x.rel === rel);
      if (!f || !before || f.disk === null || s.decisions > prev.decisions) continue; // a decision ran, or the file is still absent
      const held = new Set([...tokensOf(before.doc), ...f.git.flatMap(tokensOf)]);
      for (const t of tokensOf(f.disk)) if (!held.has(t) && tokensOf(f.doc).includes(t)) out.push(inv(7, `${rel}: ordinary sync merged ${t} from a file a decision dropped`));
    }
  }
  return out;
}

/** Invariant 4: a second decision with no new events changes no text, baseline, or registry entry and shows no new notice. */
export function checkIdempotent(a: Snapshot, b: Snapshot): Violation[] {
  const out: Violation[] = [];
  for (const f of a.files) {
    const g = b.files.find((x) => x.rel === f.rel)!;
    if (f.doc !== g.doc || f.disk !== g.disk || f.baseline !== g.baseline || f.state !== g.state) out.push(inv(4, `${f.rel}: a second decision changed the document, the disk, the baseline, or the state`));
  }
  if (a.registry !== b.registry) out.push(inv(4, 'a second decision changed the registry'));
  if (b.notices.length !== a.notices.length) out.push(inv(4, `a second decision showed ${b.notices.length - a.notices.length} new notice(s)`));
  return out;
}

/**
 * Invariant 6 (part 2): killing at a kill point and restarting ends with the tokens of the no-kill run. Decision BJ's
 * accepted gap (a kill drops a store write the record already names, so the baseline became null) is excepted and printed.
 */
export function killEquivalent(plain: string[], killed: string[], bj: { before: string | null; after: string | null }[]): Violation[] {
  const a = [...plain].sort().join(',');
  const b = [...killed].sort().join(',');
  if (a === b) return [];
  const bjHit = bj.some((x) => x.before !== null && x.after === null);
  return [{ invariant: 6, message: `tokens after a kill and restart [${b}] differ from the no-kill run [${a}]`, ...(bjHit ? { allowlisted: 'bj' } : {}) }];
}

// ---- extraction ------------------------------------------------------------------------------------------------------

const tryGit = (cwd: string, ...a: string[]): string => {
  try {
    return git(cwd, ...a);
  } catch {
    return '';
  }
};

async function scanDocs(env: CloneEnv): Promise<{ markers: number; texts: string[] }> {
  let markers = 0;
  const texts: string[] = [];
  for (const id of Object.keys(env.other.repo.handles)) {
    const h = await findDoc<TextDoc>(env.other.repo, id).catch(() => undefined);
    const doc = h?.doc();
    if (!doc) continue;
    if (typeof doc.text === 'string') texts.push(doc.text);
    markers += A.getChangesMetaSince(doc as never, []).filter((c) => c.message === DISCARD_CHANGE_MESSAGE).length;
  }
  return { markers, texts };
}

export async function snapshot(env: CloneEnv, rels: string[]): Promise<Snapshot> {
  const files: FileSnap[] = [];
  for (const rel of rels) {
    const att = env.sync.attachmentOf(rel);
    const p = abs(env, rel);
    const gitTexts = [tryGit(env.clone, 'show', `HEAD:${rel}`), tryGit(env.clone, 'show', `origin/alt:${rel}`), tryGit(env.clone, 'show', `origin/main:${rel}`), tryGit(env.clone, 'show', `stash@{0}:${rel}`)];
    files.push({
      rel,
      state: att?.state ?? null,
      doc: att?.state === 'attached' || att?.state === 'detached' ? await docText(env, rel) : null,
      disk: await fs.readFile(p, 'utf8').catch(() => null),
      buffer: env.host.buffers.getText(p),
      dirty: env.host.buffers.isDirty(p),
      baseline: att?.baseline ? JSON.stringify(att.baseline.key) : null,
      git: gitTexts,
    });
  }
  const events = await fs.readFile(path.join(env.clone, '.quarto-hub', 'events.jsonl'), 'utf8').catch(() => '');
  const discardEvents = events.split('\n').filter((l) => l && JSON.parse(l).event === 'discarded').length;
  const scanned = await scanDocs(env);
  return {
    files,
    docs: scanned.texts,
    notices: env.host.notifier.messages.map((m) => JSON.stringify(m)),
    discardMarkers: scanned.markers,
    discardEvents,
    dropped: [...env.sync.lastDropped()],
    decisions: env.sync.cloneState()?.decisions ?? 0,
    registry: JSON.stringify(env.sync.registryView()),
  };
}
