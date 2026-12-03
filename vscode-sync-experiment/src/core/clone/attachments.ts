/**
 * One `Attachment` per synced file, built by one `attach()` (decision AU; design note
 * `claude-notes/designs/git-epochs-one-attachment-reconcile.md` sections 1.1 and 1.2). Replaces the extension's parallel
 * per-file containers. Every mutator persists through the `RecordQueue` and awaits it before returning (decision AI),
 * except `attach` with `deferPersist`, which queues the write and leaves the await to the caller's one `flush()`.
 * vscode-free.
 */
import type { DocHandle, UrlHeads } from '@automerge/automerge-repo/slim';
import { isTextDocument } from '@quarto/quarto-automerge-schema';
import type { RecordEntry } from '@quarto/quarto-git-epochs';
import type { FileDoc } from '../create-folder';
import { diskBaselineKey, docKeyAt, docValueKey, hasHeads } from './baseline';
import { resolvePending } from './recovery';
import type { DiskContent } from './clone-sync';
import type { RecordSink } from './record';

export type Heads = UrlHeads;
export interface Pair {
  key: string;
  heads: UrlHeads;
}

export interface Attachment {
  /** Null only in state `detached` (decision BQ). */
  doc: string | null;
  blob: string | null;
  gen: number | null;
  state: 'attached' | 'detached' | 'removed';
  baseline: Pair | null;
  pending: Pair | null;
  // memory only from here down
  /** Absent exactly when `doc` is null. */
  handle?: DocHandle<FileDoc>;
  baselineText?: string;
  bufferStale: boolean;
  noticed: boolean;
  suspect: boolean;
  /** Git, or this peer's own reconcile/attach/restore, rewrote the file while no buffer was bound. */
  diskRewritten: boolean;
}

/** The slice of `CloneHost` the store needs. */
export interface AttachHost {
  /** The doc now tracked for `rel`, if any. */
  handleOf(rel: string): DocHandle<FileDoc> | undefined;
  /** Tell the others on the file's current doc that this peer is leaving it for another (G25). */
  sendMoved(rel: string): void;
  untrack(rel: string): void;
  /** Track `handle` for `rel` and bind an open buffer to it (inert from birth when the attachment says so). */
  track(rel: string, handle: DocHandle<FileDoc>): void;
  readDisk(rel: string): Promise<DiskContent | null>;
  markBufferStale(rel: string): void;
  noteDiskRewritten(rel: string): void;
  hasBuffer(rel: string): boolean;
  isDeciding(): boolean;
}

/** The one intent write (decision AV). */
export type IntentWriter = {
  writeDoc(rel: string, doc: FileDoc): Promise<void>;
  noteDiskRewritten(rel: string): void;
};

/** Test seam, GS-12d. */
export interface WriteHooks {
  beforeDiskWrite?(rel: string): Promise<void>;
  afterDiskWrite?(rel: string): Promise<void>;
}

const diskKey = diskBaselineKey;

/** The disk event is this peer's own write: its key is the baseline's or the pending write's. Derived, nothing remembered. */
export function isOwnWrite(a: Attachment, key: string): boolean {
  return key === a.baseline?.key || key === a.pending?.key;
}
const docText = (doc: FileDoc | undefined): string | undefined => (doc && isTextDocument(doc) ? doc.text : undefined);

export class Attachments {
  private readonly map = new Map<string, Attachment>();

  constructor(
    private readonly host: AttachHost,
    private readonly records: RecordSink,
    private readonly writer: IntentWriter,
    private readonly writeHooks?: WriteHooks,
    /** `baselines: false` (a mirror, decision BV): `setBaseline` records nothing and `baseline` stays null. Default true. */
    private readonly o: { baselines: boolean } = { baselines: true },
  ) {}

  get(rel: string): Attachment | undefined {
    return this.map.get(rel);
  }

  paths(): string[] {
    return [...this.map.keys()];
  }

  private async persist(): Promise<void> {
    await this.records.request();
  }

  async attach(
    rel: string,
    handle: DocHandle<FileDoc>,
    a: { blob: string | null; gen: number | null; write: boolean; deferPersist?: boolean },
  ): Promise<void> {
    // (1) the new attachment is in the map first, so every flag below lands on the live object
    const att: Attachment = {
      doc: handle.documentId,
      blob: a.blob,
      gen: a.gen,
      state: 'attached',
      baseline: null,
      pending: null,
      handle,
      bufferStale: false,
      noticed: false,
      suspect: false,
      diskRewritten: false,
    };
    this.map.set(rel, att);
    // (2)
    if ((this.host.isDeciding() || a.write) && !this.host.hasBuffer(rel)) this.host.noteDiskRewritten(rel);
    this.host.markBufferStale(rel);
    // (3) the host swaps only when the document differs from the one it tracks
    this.follow(rel, handle);
    // (4)
    if (a.write) await this.writeWithIntent(rel, handle);
    // (5)
    const disk = await this.host.readDisk(rel);
    if (this.o.baselines && disk && diskKey(disk) === docValueKey(handle.doc())) this.applyBaseline(att, diskKey(disk), handle.heads(), docText(handle.doc()));
    else att.baseline = null;
    // (6)
    att.state = 'attached';
    att.noticed = false;
    att.suspect = false; // an attach seeds a fresh baseline from the disk
    if (a.deferPersist) void this.records.request();
    else await this.persist();
  }

  /** Make `rel` follow `handle`: when it differs from the tracked doc, a moved message on the old one, untrack, track. */
  private follow(rel: string, handle: DocHandle<FileDoc>): void {
    if (this.host.handleOf(rel)?.documentId === handle.documentId) return;
    this.host.sendMoved(rel);
    this.host.untrack(rel);
    this.host.track(rel, handle);
  }

  /**
   * Rebuild an attachment from a version 2 record entry (GS-12d, decisions AP and BJ). Runs in `attach()`'s order: the
   * attachment is in the map first, then `follow` (the track path, which also binds an open buffer). The
   * baseline is checked before use (a failed check sets it to null), `pending` is resolved against the disk by
   * `resolvePending`, and `suspect` is `!clean` or the resolution's. Persists nothing: the startup persists once.
   */
  async restore(
    rel: string,
    entry: RecordEntry,
    handle: DocHandle<FileDoc> | null,
    o: { diskKey: string | null; clean: boolean },
  ): Promise<void> {
    if (!handle) {
      // decision BQ: a detached entry with nothing shared to attach to: no load, no track, no binding, no baseline
      this.map.set(rel, {
        doc: null,
        blob: entry.blob,
        gen: null,
        state: 'detached',
        baseline: null,
        pending: null,
        bufferStale: false,
        noticed: false,
        suspect: false,
        diskRewritten: false,
      });
      return;
    }
    const att: Attachment = {
      doc: entry.doc,
      blob: entry.blob,
      gen: entry.gen,
      state: entry.state,
      baseline: null,
      pending: null,
      handle,
      bufferStale: false,
      noticed: false,
      suspect: false,
      diskRewritten: false,
    };
    this.map.set(rel, att);
    this.follow(rel, handle);
    const usable = (p: Pair): boolean => docKeyAt(handle, p.heads) === p.key;
    const asPair = (p: { key: string; heads: string[] }): Pair => ({ key: p.key, heads: p.heads as unknown as UrlHeads });
    const fromEntry = entry.baseline ? asPair(entry.baseline) : null;
    const baseline = fromEntry && usable(fromEntry) ? fromEntry : null;
    const resolved = resolvePending(
      { baseline, pending: entry.pending ? asPair(entry.pending) : null },
      o.diskKey,
      usable,
    );
    att.baseline = resolved.baseline;
    att.suspect = !o.clean || resolved.suspect;
  }

  /**
   * The one implementation of the intent write (decision AV): persist `pending = (key(doc text), heads)` (awaited), run
   * the test hook, re-check (decision BO: `recheck` returns false when the gate closed or the disk changed, so the
   * write is dropped), write the document, mark the disk rewritten when no buffer is open, then `setBaseline`. The two
   * hook calls sit outside the try, so a hook that never resolves (a kill) or throws leaves `pending` persisted.
   * Returns false when the re-check dropped the write. A write that throws clears `pending` (persisted) and rethrows.
   */
  async writeWithIntent(rel: string, handle: DocHandle<FileDoc>, o?: { recheck?: () => Promise<boolean> }): Promise<boolean> {
    const att = this.map.get(rel);
    if (!att) throw new Error(`writeWithIntent: no attachment for ${rel}`);
    const doc = handle.doc();
    const key = docValueKey(doc);
    if (!doc || key === null) return true;
    const heads = handle.heads();
    att.pending = { key, heads };
    await this.persist();
    await this.writeHooks?.beforeDiskWrite?.(rel);
    if (o?.recheck && !(await o.recheck())) {
      att.pending = null;
      await this.persist();
      return false;
    }
    try {
      await this.writer.writeDoc(rel, doc);
    } catch (err) {
      att.pending = null;
      await this.persist();
      throw err;
    }
    if (!this.host.hasBuffer(rel)) this.writer.noteDiskRewritten(rel);
    await this.writeHooks?.afterDiskWrite?.(rel);
    await this.setBaseline(rel, key, heads, docText(doc));
    return true;
  }

  async detach(rel: string): Promise<void> {
    const a = this.map.get(rel);
    if (!a) return;
    a.state = 'detached';
    a.gen = null;
    a.baseline = null;
    a.suspect = false;
    await this.persist();
  }

  /** Decision BQ: `rel` decided at `blob` with nothing shared to attach to. Replaces any existing attachment whole. */
  async detachNoDoc(rel: string, blob: string): Promise<void> {
    this.map.set(rel, {
      doc: null,
      blob,
      gen: null,
      state: 'detached',
      baseline: null,
      pending: null,
      bufferStale: false,
      noticed: false,
      suspect: false,
      diskRewritten: false,
    });
    await this.persist();
  }

  async relabeled(rel: string, blob: string, gen: number | null): Promise<void> {
    const a = this.map.get(rel);
    if (!a) return;
    a.blob = blob;
    a.gen = gen;
    await this.persist();
  }

  async markRemoved(rel: string): Promise<void> {
    const a = this.map.get(rel);
    if (!a) return;
    a.state = 'removed';
    await this.persist();
  }

  private applyBaseline(a: Attachment, key: string, heads: UrlHeads, rawText?: string): void {
    const handle = a.handle;
    if (!handle) throw new Error('setBaseline: no document');
    if (!hasHeads(handle, heads)) throw new Error('setBaseline: heads are not in the document history');
    const current = JSON.stringify(handle.heads()) === JSON.stringify(heads);
    if (current || process.env.QUARTO_HUB_DEBUG) {
      if (docKeyAt(handle, heads) !== key) throw new Error('setBaseline: the document at those heads does not hash to the key');
    }
    a.baseline = { key, heads };
    a.baselineText = rawText ?? (current ? docText(handle.doc()) : undefined);
    a.pending = null;
  }

  /** A no-op (no record write) when key and heads equal the current baseline and `pending` is null. */
  async setBaseline(rel: string, key: string, heads: UrlHeads, rawText?: string): Promise<void> {
    const a = this.map.get(rel);
    if (!a) return;
    if (!this.o.baselines) {
      a.pending = null; // the write completed; a mirror keeps no baseline
      return;
    }
    if (a.pending === null && a.baseline && a.baseline.key === key && JSON.stringify(a.baseline.heads) === JSON.stringify(heads)) return;
    this.applyBaseline(a, key, heads, rawText);
    await this.persist();
  }

  /** The baseline is gone (decision BI: a bound buffer unbound while the disk differs from it). */
  async clearBaseline(rel: string): Promise<void> {
    const a = this.map.get(rel);
    if (!a) return;
    a.baseline = null;
    a.baselineText = undefined;
    await this.persist();
  }

  /** The disk equals the document at its current heads: `setBaseline`. */
  async pairIfEqual(rel: string): Promise<boolean> {
    const a = this.map.get(rel);
    if (!a?.handle) return false;
    const disk = await this.host.readDisk(rel);
    const key = docValueKey(a.handle.doc());
    if (!disk || key === null || diskKey(disk) !== key) return false;
    await this.setBaseline(rel, key, a.handle.heads(), docText(a.handle.doc()));
    return true;
  }

  toRecord(): Record<string, RecordEntry> {
    const out: Record<string, RecordEntry> = {};
    for (const [rel, a] of this.map) {
      out[rel] = {
        doc: a.doc,
        blob: a.blob,
        gen: a.gen,
        state: a.state,
        baseline: a.baseline ? { key: a.baseline.key, heads: [...a.baseline.heads] } : null,
        pending: a.pending ? { key: a.pending.key, heads: [...a.pending.heads] } : null,
      };
    }
    return out;
  }
}
