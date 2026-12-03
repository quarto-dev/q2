/**
 * The reference model of the git-epochs contract: an executable restatement of
 * claude-notes/designs/git-epoch-registry-contract.md as a small pure state machine over one or two files, the
 * subject peer (an extension owner or clone), and abstract other peers that act only through events.
 *
 * A divergence between this model and the extension (found by GS-18c's generated scenarios, the conformance test)
 * is a bug in one of them. The plan that finds it decides which, by reading the contract, and fixes that one in the
 * same change.
 *
 * Pure TypeScript: no git, no disk, no Automerge, no clock, no `node:` import. Every decision uses the real pure
 * functions of GS-3b (`decide`, `plainCommits`, `arrivalCase`, `startupInputs`). It does not call `relabel`, which
 * needs an Automerge document: the registry is a plain list and the generation rule of decision AD is restated here
 * (`relabelEntries`), held to the registry fixtures by the model's tests.
 *
 * Simplifications (each is out of scope, see the plan): text is a list of unique tokens joined by newlines (a
 * line-ending fold is GS-3a's); a document is a token list, not Automerge; there is no `retire`, no jj, no ReadOnly
 * policy, no hub peer; one branch pair (`head` and `alt`) stands for every checkout.
 */
import { arrivalCase, type ArrivalCaseOutput } from '../arrival.js';
import { decide, plainCommits, type DecideInput, type DecideOutput } from '../decide.js';
import { startupInputs, type RecordEntry, type RecordV2, type StartupFileInput } from '../startup.js';

export type Role = 'owner' | 'clone';

/** Rules that exist only as flags, so a test can switch each off and see the search find the old defect. */
export interface Rules {
  /** Decision BN: a detached file with an unchanged blob is not a candidate. */
  stayDetached: boolean;
  /** Decision BF: ordinary sync does not merge a file whose attachment blob differs from HEAD's (or that a decision dropped); it requests a decision. */
  staleBlobGuard: boolean;
  /** Decision BN: a relabel never applies to a detached file whose blob changed; the file arrives afresh. */
  noRelabelDetached: boolean;
}

export type Disk = string[] | 'absent' | 'unreadable';

export interface Att {
  state: 'attached' | 'detached' | 'removed';
  /** Null only in state `detached` (decision BQ). */
  doc: string | null;
  blob: number;
  gen: number;
  baseline: string[] | null;
  pending: boolean;
  bufferStale: boolean;
  suspect: boolean;
  diskRewritten: boolean;
  /** How many times the detach notice has been shown for this entry (capped at 2). */
  noticed: number;
  /** Whether the adopt notice has been shown for this `doc: null` entry. */
  adoptShown: boolean;
}

export interface FileState {
  disk: Disk;
  head: { v: number; t: string[] };
  /** The other branch's blob, swapped in by `switch`. */
  alt: { v: number; t: string[] };
  att: Att | null;
  buffer: 'none' | 'clean' | 'dirty';
  mirror: string[];
  /** A decision dropped this file (unreadable or absent); it is decided again and never merged meanwhile. */
  dropped: boolean;
  stash: string[] | null;
  /** The text an unreadable file still holds (permissions, a lock); `return` gives it back. */
  hidden: string[] | null;
}

export interface Entry {
  f: number;
  blob: number;
  doc: string;
  gen: number;
}
export type Registry = Entry[];

export type NoticeKind = 'discarded' | 'detached' | 'switched' | 'adopt';

export type ModelEvent =
  | { t: 'collab' | 'diskEdit' | 'unreadable' | 'absent' | 'return' | 'restore'; f: number }
  | { t: 'bufOpen' | 'bufType' | 'bufSave' | 'bufClose' | 'revert' | 'overwrite'; f: number }
  | { t: 'peerRegister' | 'peerRelabel' | 'peerHold'; f: number }
  | { t: 'commit' | 'switch' | 'stash' | 'stashPop' | 'resetHard' | 'kill' | 'restart' | 'settle' };

export interface ModelState {
  role: Role;
  rules: Rules;
  files: FileState[];
  docs: Record<string, string[]>;
  registry: Registry;
  /** Other peers attached to a document at a blob. */
  holds: { f: number; doc: string; blob: number }[];
  notices: Record<NoticeKind, number>;
  /** Reflog subjects since the last decision. */
  reflog: string[];
  requested: boolean;
  alive: boolean;
  restartPending: boolean;
  nextToken: number;
  nextBlob: number;
  nextDoc: number;
  inserted: string[];
  discarded: string[];
  /** Sticky flags for invariants 7 and 5. */
  mergedWhileDropped: boolean;
  relabeledHeld: boolean;
  overwrote: boolean;
  /** What the last decision pass saw, for the fixture-agreement tests. Not hashed. */
  trace: { decide: (DecideOutput | null)[]; arrival: ArrivalCaseOutput[] };
}

export const path = (f: number) => `f${f}.qmd`;
const eq = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((x, i) => x === b[i]);
const textOf = (d: Disk): string[] | null => (Array.isArray(d) ? d : null);
const join = (t: readonly string[]) => t.join('\n');

export function initialState(role: Role, rules: Rules): ModelState {
  const mk = (f: number, ht: string, at: string, hv: number, av: number, doc: string): FileState => ({
    disk: [ht],
    head: { v: hv, t: [ht] },
    alt: { v: av, t: [at] },
    att: {
      state: 'attached', doc, blob: hv, gen: 0, baseline: [ht], pending: false, bufferStale: false,
      suspect: false, diskRewritten: false, noticed: 0, adoptShown: false,
    },
    buffer: 'none',
    mirror: [],
    dropped: false,
    stash: null,
    hidden: null,
  });
  return {
    role,
    rules: { ...rules },
    files: [mk(0, 'T0', 'T1', 0, 1, 'D0'), mk(1, 'T2', 'T3', 2, 3, 'D1')],
    docs: { D0: ['T0'], D1: ['T2'] },
    registry: [
      { f: 0, blob: 0, doc: 'D0', gen: 0 },
      { f: 1, blob: 2, doc: 'D1', gen: 0 },
    ],
    holds: [],
    notices: { discarded: 0, detached: 0, switched: 0, adopt: 0 },
    reflog: [],
    requested: false,
    alive: true,
    restartPending: false,
    nextToken: 4,
    nextBlob: 4,
    nextDoc: 2,
    inserted: [],
    discarded: [],
    mergedWhileDropped: false,
    relabeledHeld: false,
    overwrote: false,
    trace: { decide: [], arrival: [] },
  };
}

export const clone = (s: ModelState): ModelState => structuredClone(s);
export function withDisk(s: ModelState, f: number, d: Disk): ModelState {
  const n = clone(s);
  n.files[f].disk = d;
  return n;
}
export function withDoc(s: ModelState, f: number, t: string[]): ModelState {
  const n = clone(s);
  n.docs[n.files[f].att!.doc!] = t;
  return n;
}
export function withRegistry(s: ModelState, r: Registry): ModelState {
  const n = clone(s);
  n.registry = r;
  return n;
}

/** Decision BU: the three-way token merge over baseline B, disk D, document M. */
export function merge3(B: readonly string[], D: readonly string[], M: readonly string[]): { doc: string[]; removed: string[] } {
  const removed = B.filter((t) => !D.includes(t) && M.includes(t));
  const doc = M.filter((t) => !removed.includes(t));
  for (const t of D) if (!B.includes(t) && !doc.includes(t)) doc.push(t);
  return { doc, removed };
}

// --- registry: the model's own generation rule (decision AD) ---

export function nextGeneration(reg: Registry, f: number): number {
  const gens = reg.filter((e) => e.f === f).map((e) => e.gen);
  return gens.length ? Math.max(...gens) + 1 : 0;
}

/** The canonical live entry at `(f, blob)`: lowest generation, ties broken by document id. */
export function canonical(reg: Registry, f: number, blob: number): Entry | null {
  const c = reg.filter((e) => e.f === f && e.blob === blob).sort((a, b) => a.gen - b.gen || a.doc.localeCompare(b.doc));
  return c[0] ?? null;
}

export function relabelEntries(reg: Registry, f: number, oldBlob: number, newBlob: number, doc: string): { entries: Registry; gen: number } {
  const own = reg.find((e) => e.f === f && e.blob === oldBlob && e.doc === doc);
  const atNew = reg.find((e) => e.f === f && e.blob === newBlob && e.doc === doc);
  const otherAtNew = reg.some((e) => e.f === f && e.blob === newBlob && e.doc !== doc);
  const gen = atNew ? atNew.gen : own && !otherAtNew ? own.gen : nextGeneration(reg, f);
  const entries = reg.filter((e) => !(own && e === own && oldBlob !== newBlob));
  if (!atNew) entries.push({ f, blob: newBlob, doc, gen });
  return { entries, gen };
}

// --- decision plumbing ---

function decideInputs(s: ModelState, f: number, plan: Record<string, StartupFileInput> | null): DecideInput | null {
  const file = s.files[f];
  const att = file.att!;
  const disk = textOf(file.disk)!;
  const startup = plan?.[path(f)];
  const blobChanged = startup ? startup.blobChanged : att.blob !== file.head.v;
  const synced = att.baseline ?? (att.doc !== null ? s.docs[att.doc] : file.head.t);
  const detachedClean = startup ? startup.stayDetached : att.state === 'detached' && !blobChanged;
  return {
    peer: 'extension',
    role: s.role,
    blobChanged,
    plainCommits: plainCommits(s.reflog),
    diskEqSynced: eq(disk, synced),
    diskEqBlob: eq(disk, file.head.t),
    stayDetached: s.rules.stayDetached && detachedClean,
  };
}

/** The per-file decision on a model state; the fixture-agreement tests drive it. */
export function decideFile(s: ModelState, f: number, plan: Record<string, StartupFileInput> | null = null): DecideOutput | null {
  const i = decideInputs(s, f, plan);
  const out = i ? decide(i) : null;
  s.trace.decide[f] = out;
  return out;
}

/** The model state the fixture row's flags describe; returns the row the decision takes. */
export function decisionFor(row: {
  role: Role; blobChanged: boolean; plainCommits: boolean; diskEqSynced: boolean; diskEqBlob: boolean; stayDetached: boolean;
}): DecideOutput | null {
  const s = initialState(row.role, { stayDetached: true, staleBlobGuard: true, noRelabelDetached: true });
  const file = s.files[0];
  file.att!.state = row.stayDetached ? 'detached' : 'attached';
  file.att!.blob = row.blobChanged ? file.head.v + 100 : file.head.v;
  file.head.t = ['H'];
  if (row.diskEqSynced && row.diskEqBlob) { file.att!.baseline = ['H']; file.disk = ['H']; }
  else if (row.diskEqSynced) { file.att!.baseline = ['S']; file.disk = ['S']; }
  else if (row.diskEqBlob) { file.att!.baseline = ['S']; file.disk = ['H']; }
  else { file.att!.baseline = ['S']; file.disk = ['X']; }
  s.reflog = row.plainCommits ? ['commit: m'] : ['checkout: moving'];
  return decideFile(s, 0);
}

/** What the model's arrival does for a file whose disk is the single token `disk` and whose canonical document is `[doc]`. */
export function arrivalFor(role: Role, disk: string, doc?: string): ArrivalCaseOutput {
  const s = initialState(role, { stayDetached: true, staleBlobGuard: true, noRelabelDetached: true });
  s.files[0].disk = [disk];
  s.registry = [];
  if (doc !== undefined) {
    s.docs.DX = [doc];
    s.registry.push({ f: 0, blob: s.files[0].head.v, doc: 'DX', gen: 0 });
  }
  arriveFile(s, 0);
  return s.trace.arrival[0];
}

/** The startup decision's per-file inputs from a fixture-style record. */
export function startupFor(
  record: { head: string; files: Record<string, { doc: string | null; blob: string | null; gen: number | null; state: RecordEntry['state']; baseline: { key: string; headsKnown: boolean } | null }> } | null,
  head: string,
  blobs: Record<string, string>,
): { recordedHead: string | null; files: Record<string, StartupFileInput> } {
  void head;
  const files: Record<string, RecordEntry> = {};
  const checks: Record<string, { headsKnown: boolean }> = {};
  for (const [p, e] of Object.entries(record?.files ?? {})) {
    files[p] = { doc: e.doc, blob: e.blob, gen: e.gen, state: e.state, baseline: e.baseline ? { key: e.baseline.key, heads: ['h'] } : null, pending: null };
    checks[p] = { headsKnown: e.baseline?.headsKnown ?? false };
  }
  const rec: RecordV2 | null = record ? { head: record.head, clean: true, files } : null;
  return startupInputs(rec, blobs, checks);
}

function buildRecord(s: ModelState): { record: RecordV2; blobs: Record<string, string>; checks: Record<string, { headsKnown: boolean }> } {
  const files: Record<string, RecordEntry> = {};
  const blobs: Record<string, string> = {};
  const checks: Record<string, { headsKnown: boolean }> = {};
  s.files.forEach((file, f) => {
    blobs[path(f)] = `b${file.head.v}`;
    if (!file.att) return;
    const a = file.att;
    files[path(f)] = {
      doc: a.doc, blob: `b${a.blob}`, gen: a.gen, state: a.state,
      baseline: a.baseline ? { key: 'k', heads: ['h'] } : null, pending: null,
    };
    checks[path(f)] = { headsKnown: a.baseline !== null };
  });
  return { record: { head: 'h', clean: true, files }, blobs, checks };
}

// --- effects ---

const bump = (n: number) => Math.min(2, n + 1);
function notice(s: ModelState, k: NoticeKind): void {
  s.notices[k] = bump(s.notices[k]);
}

function fresh(s: ModelState): string {
  const t = `T${s.nextToken++}`;
  s.inserted.push(t);
  return t;
}

/** Merge the disk into the document (three-way at the baseline) and write the document back. Returns the removed tokens. */
function mergeDisk(s: ModelState, f: number): string[] {
  const file = s.files[f];
  const att = file.att!;
  const D = textOf(file.disk);
  if (att.state !== 'attached' || att.doc === null || !D || file.buffer === 'dirty') return [];
  const M = s.docs[att.doc];
  const r = merge3(att.baseline ?? M, D, M);
  s.docs[att.doc] = r.doc;
  // A token the disk deleted since the baseline leaves the document (decision BU): a deletion, not a loss.
  for (const t of r.removed) if (!s.discarded.includes(t)) s.discarded.push(t);
  for (const t of D) if (!r.doc.includes(t) && !file.head.t.includes(t) && !s.discarded.includes(t) && !(att.baseline ?? M).includes(t)) s.overwrote = true;
  file.disk = [...r.doc];
  att.baseline = [...r.doc];
  if (file.buffer !== 'none') { file.mirror = [...r.doc]; file.buffer = 'clean'; }
  return r.removed;
}

function attachTo(s: ModelState, f: number, doc: string, gen: number): void {
  const file = s.files[f];
  const old = file.att!;
  file.att = { ...old, state: 'attached', doc, blob: file.head.v, gen, baseline: [...s.docs[doc]], pending: false };
  file.buffer = 'none';
  file.dropped = false;
}

function createFromDisk(s: ModelState, f: number): void {
  const file = s.files[f];
  const id = `D${s.nextDoc++}`;
  s.docs[id] = [...textOf(file.disk)!];
  const gen = nextGeneration(s.registry, f);
  s.registry.push({ f, blob: file.head.v, doc: id, gen });
  attachTo(s, f, id, gen);
}

function detach(s: ModelState, f: number): void {
  const file = s.files[f];
  const c = canonical(s.registry, f, file.head.v);
  const old = file.att!;
  file.att = { ...old, state: 'detached', doc: c ? c.doc : null, blob: file.head.v, gen: c ? c.gen : old.gen, baseline: null, noticed: bump(old.noticed), adoptShown: false };
  file.buffer = 'none';
  file.dropped = false;
  notice(s, 'detached');
}

/** Arrival (decision X): create, attach silently, or join. Reads the registry and the disk. */
export function arriveFile(s: ModelState, f: number): void {
  const file = s.files[f];
  const D = textOf(file.disk)!;
  const c = canonical(s.registry, f, file.head.v);
  const out = arrivalCase({ peer: 'extension', role: s.role, kind: 'text', disk: join(D), doc: c ? join(s.docs[c.doc]) : undefined, attached: 'none' });
  s.trace.arrival[f] = out;
  if (out.action === 'create-from-disk') createFromDisk(s, f);
  else if (out.action === 'attach-silently') attachTo(s, f, c!.doc, c!.gen);
  else if (out.action === 'join-with-notice') {
    attachTo(s, f, c!.doc, c!.gen);
    // The join merges the disk at the blob (the text the disk was last known to agree with); the caller's merge does it.
    file.att!.baseline = [...file.head.t];
    notice(s, 'switched');
  }
}

function relabelFile(s: ModelState, f: number): void {
  const file = s.files[f];
  const att = file.att!;
  if (att.doc === null) { att.blob = file.head.v; return; }
  const held = s.holds.some((h) => h.f === f && h.doc === att.doc && h.blob === att.blob);
  if (held) {
    // Another peer holds the document at its old blob: fork it, never move it out from under them.
    const id = `D${s.nextDoc++}`;
    s.docs[id] = [...s.docs[att.doc]];
    const gen = nextGeneration(s.registry, f);
    s.registry.push({ f, blob: file.head.v, doc: id, gen });
    att.doc = id; att.gen = gen; att.blob = file.head.v; file.buffer = 'none';
    return;
  }
  const r = relabelEntries(s.registry, f, att.blob, file.head.v, att.doc);
  s.registry = r.entries;
  att.gen = r.gen;
  att.blob = file.head.v;
}

function applyRow(s: ModelState, f: number, out: DecideOutput): void {
  const file = s.files[f];
  const att = file.att!;
  switch (out.action) {
    case 'ordinary-sync': {
      const removed = mergeDisk(s, f);
      if (out.event === 'discarded' && removed.length) {
        notice(s, 'discarded');
      }
      return;
    }
    case 'detach-notice':
      att.state = 'detached'; att.noticed = bump(att.noticed); notice(s, 'detached');
      return;
    case 'relabel': {
      if (att.state === 'detached' && att.blob !== file.head.v && s.rules.noRelabelDetached) { arriveFile(s, f); break; }
      const c = canonical(s.registry, f, file.head.v);
      if (out.arriveIfCanonicalElsewhere && c && c.doc !== att.doc) arriveFile(s, f);
      else relabelFile(s, f);
      break;
    }
    case 'arrive':
      arriveFile(s, f);
      break;
    case 'create-flip-seeded':
      createFromDisk(s, f);
      break;
    case 'detach-ask':
      detach(s, f);
      return;
  }
  mergeDisk(s, f);
}

/** The registry gained the key for a `doc: null` entry: show the adopt notice once. Runs at every settle (a sidecar sync). */
function adoptCheck(s: ModelState): void {
  s.files.forEach((file, f) => {
    const att = file.att;
    if (att && att.state === 'detached' && att.doc === null && !att.adoptShown && att.blob === file.head.v && canonical(s.registry, f, att.blob)) {
      att.adoptShown = true;
      notice(s, 'adopt');
    }
  });
}

function decisionPass(s: ModelState): void {
  const plan = s.restartPending ? (() => { const b = buildRecord(s); return startupInputs(b.record, b.blobs, b.checks).files; })() : null;
  s.files.forEach((file, f) => {
    const att = file.att;
    if (!att || att.state === 'removed') return;
    const blobChanged = plan ? plan[path(f)].blobChanged : att.blob !== file.head.v;
    if (textOf(file.disk) === null) {
      if (blobChanged || s.restartPending || file.dropped) file.dropped = true;
      return;
    }
    const out = decideFile(s, f, plan);
    file.dropped = false;
    if (out) applyRow(s, f, out);
  });
  s.reflog = [];
  s.restartPending = false;
  s.requested = false;
}

function syncPass(s: ModelState): void {
  s.files.forEach((file, f) => {
    const att = file.att;
    if (!att || att.state !== 'attached' || att.doc === null || textOf(file.disk) === null) return;
    if (file.buffer === 'dirty') { att.bufferStale = true; return; }
    const stale = att.blob !== file.head.v || file.dropped;
    if (stale && s.rules.staleBlobGuard) { s.requested = true; return; }
    if (stale && file.dropped) s.mergedWhileDropped = true;
    mergeDisk(s, f);
  });
}

/** Advance the gate until quiet: ordinary sync, and at most one decision run (a macro-event). */
export function settle(s0: ModelState): ModelState {
  const s = clone(s0);
  if (!s.alive) return s;
  adoptCheck(s);
  if (!s.requested) syncPass(s);
  if (s.requested) {
    decisionPass(s);
    syncPass(s); // the gate reopens: ordinary sync resumes until quiet
  }
  return s;
}

// --- events ---

export function canStep(s: ModelState, e: ModelEvent): boolean {
  const file = 'f' in e ? s.files[e.f] : undefined;
  const text = file ? textOf(file.disk) : null;
  const att = file?.att ?? null;
  const live = !!att && att.state === 'attached' && att.doc !== null;
  const dirtyFiles = s.files.filter((x) => { const d = textOf(x.disk); return d && !eq(d, x.head.t); });
  switch (e.t) {
    case 'collab': return live;
    case 'diskEdit': return !!text;
    // A sparse-checkout removal (`absent`) needs a clean file: git refuses to remove a dirty one.
    case 'unreadable': return !!text;
    case 'absent': return !!text && eq(text, file!.head.t);
    case 'return': return file!.disk === 'absent' || file!.disk === 'unreadable';
    case 'bufOpen': return live && file!.buffer === 'none' && !!text;
    case 'bufType': return live && file!.buffer !== 'none';
    case 'bufSave': return live && file!.buffer === 'dirty' && !!text;
    case 'bufClose': return file!.buffer !== 'none';
    case 'revert': return live && file!.buffer === 'dirty';
    case 'overwrite': return live && file!.buffer === 'dirty' && !!text;
    case 'commit': return dirtyFiles.length > 0;
    case 'switch': return s.files.every((x) => { const d = textOf(x.disk); return !d || eq(d, x.head.t) || eq(x.head.t, x.alt.t); });
    case 'stash': return dirtyFiles.length > 0 && s.files.every((x) => x.stash === null);
    case 'stashPop': return s.files.some((x) => x.stash !== null && textOf(x.disk) !== null && eq(textOf(x.disk)!, x.head.t));
    case 'restore': return !!text && !eq(text, file!.head.t);
    case 'resetHard': return dirtyFiles.length > 0;
    case 'kill': return s.alive;
    case 'restart': return !s.alive;
    case 'settle': return s.alive;
    case 'peerRegister': return !!att && !s.registry.some((x) => x.f === e.f && x.blob === file!.head.v && x.doc !== att.doc) && s.registry.length < 8;
    case 'peerRelabel': return !!att && s.registry.some((x) => x.f === e.f && x.doc !== att.doc && x.blob !== file!.head.v && !s.holds.some((h) => h.doc === x.doc));
    case 'peerHold': return live && !s.holds.some((h) => h.f === e.f && h.doc === att!.doc && h.blob === att!.blob);
  }
}

/** Git throws away the disk text that no document holds: the user chose that, so it is not a loss. */
function gitDiscards(s: ModelState, file: FileState): void {
  const all = new Set(Object.values(s.docs).flat());
  for (const t of textOf(file.disk) ?? []) if (!all.has(t) && !s.discarded.includes(t)) s.discarded.push(t);
}

export function step(s0: ModelState, e: ModelEvent): ModelState {
  if (e.t === 'settle') return settle(s0);
  const s = clone(s0);
  const file = 'f' in e ? s.files[e.f] : undefined;
  const att = file?.att ?? null;
  switch (e.t) {
    case 'collab': s.docs[att!.doc!].push(fresh(s)); break;
    case 'diskEdit': (file!.disk as string[]).push(fresh(s)); break;
    case 'unreadable': file!.hidden = file!.disk as string[]; file!.disk = 'unreadable'; break;
    case 'absent': file!.disk = 'absent'; break;
    case 'return': file!.disk = file!.hidden ? file!.hidden : [...file!.head.t]; file!.hidden = null; break;
    case 'bufOpen': file!.buffer = 'clean'; file!.mirror = [...s.docs[att!.doc!]]; break;
    case 'bufType': {
      s.docs[att!.doc!].push(fresh(s));
      file!.mirror = [...s.docs[att!.doc!]];
      file!.buffer = 'dirty';
      break;
    }
    case 'bufSave': file!.buffer = 'clean'; mergeDisk(s, e.f); file!.buffer = 'clean'; att!.bufferStale = false; break;
    case 'bufClose': file!.buffer = 'none'; break;
    case 'revert': file!.buffer = 'clean'; file!.mirror = [...s.docs[att!.doc!]]; att!.bufferStale = false; break;
    case 'overwrite': {
      const M = s.docs[att!.doc!];
      for (const t of textOf(file!.disk)!) if (!M.includes(t) && !s.discarded.includes(t)) s.discarded.push(t);
      file!.disk = [...M];
      att!.baseline = [...M];
      file!.buffer = 'clean'; file!.mirror = [...M]; att!.bufferStale = false;
      break;
    }
    case 'commit': {
      for (const x of s.files) {
        const d = textOf(x.disk);
        if (d && !eq(d, x.head.t)) x.head = { v: s.nextBlob++, t: [...d] };
      }
      s.reflog.push('commit: m'); s.requested = true;
      break;
    }
    case 'switch': {
      for (const x of s.files) {
        const d = textOf(x.disk);
        const wasClean = d && eq(d, x.head.t);
        [x.head, x.alt] = [x.alt, x.head];
        if (wasClean) x.disk = [...x.head.t];
      }
      s.reflog.push('checkout: moving from a to b'); s.requested = true;
      break;
    }
    case 'stash': {
      for (const x of s.files) {
        const d = textOf(x.disk);
        if (d && !eq(d, x.head.t)) { x.stash = [...d]; x.disk = [...x.head.t]; }
      }
      s.reflog.push('reset: moving to HEAD'); s.requested = true;
      break;
    }
    case 'stashPop': {
      for (const x of s.files) {
        const d = textOf(x.disk);
        if (x.stash && d && eq(d, x.head.t)) { x.disk = x.stash; x.stash = null; }
      }
      break;
    }
    case 'restore': gitDiscards(s, file!); file!.disk = [...file!.head.t]; s.requested = true; break;
    case 'resetHard': {
      for (const x of s.files) if (textOf(x.disk)) { gitDiscards(s, x); x.disk = [...x.head.t]; }
      s.reflog.push('reset: moving to HEAD'); s.requested = true;
      break;
    }
    case 'kill': {
      s.alive = false; s.requested = false;
      for (const x of s.files) { x.buffer = 'none'; x.dropped = false; }
      break;
    }
    case 'restart': s.alive = true; s.requested = true; s.restartPending = true; break;
    case 'peerRegister': {
      const id = `D${s.nextDoc++}`;
      s.docs[id] = [...file!.head.t];
      s.registry.push({ f: e.f, blob: file!.head.v, doc: id, gen: nextGeneration(s.registry, e.f) });
      break;
    }
    case 'peerRelabel': {
      const x = s.registry.find((y) => y.f === e.f && y.doc !== att!.doc && y.blob !== file!.head.v)!;
      s.registry = relabelEntries(s.registry, e.f, x.blob, file!.head.v, x.doc).entries;
      break;
    }
    case 'peerHold': s.holds.push({ f: e.f, doc: att!.doc!, blob: att!.blob }); break;
  }
  return s;
}

export function run(s: ModelState, events: ModelEvent[]): ModelState {
  let cur = s;
  for (const e of events) {
    if (!canStep(cur, e)) throw new Error(`event not enabled: ${JSON.stringify(e)}`);
    cur = step(cur, e);
  }
  return cur;
}
